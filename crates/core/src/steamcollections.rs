//! The library's collections in Steam (docs/steam-plugin.md, 「收藏夹」;
//! local API 8): ★ Favorites (`favorite`) with Steam's own favourites, each
//! collection of the user's (`col:<name>`, [`crate::shelf`]) with Steam's
//! collection of the same name, and one collection in Steam that holds every
//! game of the library ([`SteamCollections::name`], 「Ludonimbus」 at first).
//!
//! Only the games of the library that are in Steam count: Steam's own games
//! Steam installed ([`crate::config::StoreLink`]) and the shortcuts
//! ([`crate::config::SteamLink`]), by their app ids in the account's
//! Steam; and only the ones with a card in the cloud can be on ★ Favorites
//! or in a collection (the tags are on the card). Steam's collections are
//! otherwise left alone.
//!
//! The Steam plugin keeps what it last synced, in Steam's own storage. Every
//! few seconds it reads Steam's collections and sends what changed there
//! since ([`Diff`]: games added to or taken out of a collection, a
//! collection renamed, the library's collection renamed or deleted); the
//! first time, everything Steam has (so nothing is ever taken away on a
//! first sync). The app applies that to the cards' tags in the cloud
//! ([`apply`]) and answers with how Steam should be now ([`want`]); the
//! plugin then changes in Steam only what differs. A change made on both
//! sides at once goes Steam's way.

use crate::config::{self, AppConfig};
use crate::sync::Ctx;
use crate::{savelib, shelf};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, TryLockError};
use std::time::{Duration, Instant};

pub use crate::config::SteamCollections;

/// What changed in Steam since the plugin last synced (or, the first time,
/// everything Steam has). A tag is `favorite` or `col:<name>`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Diff {
    /// Games put into a collection (`[tag, appid]`).
    pub add: Vec<(String, u32)>,
    /// Games taken out of one (a collection deleted in Steam: all of its).
    pub remove: Vec<(String, u32)>,
    /// Collections renamed in Steam (`[col:old, col:new]`).
    pub rename: Vec<(String, String)>,
    /// The library's collection is called this in Steam now.
    pub name: Option<String>,
    /// The library's collection was deleted in Steam: syncing it stops.
    pub deleted: bool,
}

impl Diff {
    pub fn is_empty(&self) -> bool {
        self.add.is_empty() && self.remove.is_empty() && self.rename.is_empty() && self.name.is_none() && !self.deleted
    }
}

/// How Steam should be, for the games of the library in it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Want {
    pub enabled: bool,
    /// The library's collection's name.
    pub name: String,
    /// Every game of the library in this account's Steam: the library's
    /// collection holds these.
    pub apps: Vec<u32>,
    /// The ones with a card in the cloud: only they can be on ★ Favorites or
    /// in a collection, so the plugin leaves the others' alone until they
    /// have one.
    pub cards: Vec<u32>,
    /// The ones on ★ Favorites.
    pub favorite: Vec<u32>,
    /// Each collection of the user's, by name, with its games.
    pub collections: BTreeMap<String, Vec<u32>>,
}

/// The games of the library in `account`'s Steam, by app id: the keys of
/// the library entries for each.
pub fn library_apps(cfg: &AppConfig, account: &str) -> BTreeMap<u32, Vec<String>> {
    let mut out: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    for g in &cfg.games {
        let appid =
            g.store.as_ref().filter(|l| l.account == account).map(|l| l.appid).or_else(|| g.steam.as_ref().filter(|l| l.account == account).map(|l| l.appid));
        if let Some(a) = appid.filter(|a| *a > 0) {
            out.entry(a).or_default().push(g.key.clone());
        }
    }
    out
}

/// How Steam should be for `account`, from the cards and their tags as the
/// copy of the cloud's list on this device has them (no request).
pub fn want(cfg: &AppConfig, account: &str) -> Want {
    let cached = savelib::cached(cfg);
    let cards: BTreeSet<String> = cached.games.iter().map(|g| g.key.clone()).chain(cached.tags.keys().cloned()).collect();
    want_from(cfg, account, &cards, &cached.tags)
}

/// [`want`] from the cloud's cards (`cards`, by record id) and their tags
/// (`by_record`, [`savelib::Cached::tags`]).
pub fn want_from(cfg: &AppConfig, account: &str, cards: &BTreeSet<String>, by_record: &BTreeMap<String, Vec<String>>) -> Want {
    let apps = library_apps(cfg, account);
    let mut carded = BTreeSet::new();
    let mut favorite = BTreeSet::new();
    let mut collections: BTreeMap<String, BTreeSet<u32>> = BTreeMap::new();
    for (appid, keys) in &apps {
        for key in keys {
            if cards.contains(&shelf::record_of(cfg, key)) {
                carded.insert(*appid);
            }
            for tag in shelf::of(cfg, by_record, key) {
                if tag == shelf::FAVORITE {
                    favorite.insert(*appid);
                } else if let Some(name) = tag.strip_prefix(shelf::COLLECTION) {
                    collections.entry(name.to_string()).or_default().insert(*appid);
                }
            }
        }
    }
    Want {
        enabled: cfg.steam_collections.enabled,
        name: cfg.steam_collections.name.clone(),
        apps: apps.keys().copied().collect(),
        cards: carded.into_iter().collect(),
        favorite: favorite.into_iter().collect(),
        collections: collections.into_iter().map(|(n, s)| (n, s.into_iter().collect())).collect(),
    }
}

/// A tag the plugin may send: ★ Favorites or a collection's.
fn tag_ok(tag: &str) -> bool {
    tag == shelf::FAVORITE || (tag.starts_with(shelf::COLLECTION) && shelf::valid(tag))
}

/// How long one [`apply`] may write: the plugins' backends wait 20 s for an
/// answer, and a slow cloud takes a second or more per card.
pub const BUDGET: Duration = Duration::from_secs(8);

/// What [`apply`] did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Applied {
    /// Cards written, collections renamed, the library's collection renamed
    /// or turned off.
    pub changes: usize,
    /// It stopped early (the budget ran out, or another sync was still
    /// writing): the plugin sends the rest again and changes nothing in Steam
    /// until it is all in.
    pub more: bool,
}

/// One sync writes at a time.
static APPLYING: Mutex<()> = Mutex::new(());

/// Put what changed in Steam onto the cards in the cloud, for the games of
/// the library in `account`'s Steam (other app ids are ignored). Only the
/// cards whose tags differ are written, each once: a first sync sends
/// everything Steam has, most of which the cards have already. Writes for at
/// most `budget`. An error (the cloud can't be reached) leaves the rest for
/// the plugin's next try.
pub fn apply(ctx: &Ctx, account: &str, diff: &Diff, budget: Duration) -> Result<Applied> {
    let _one = match APPLYING.try_lock() {
        Ok(g) => g,
        Err(TryLockError::Poisoned(p)) => p.into_inner(),
        Err(TryLockError::WouldBlock) => return Ok(Applied { changes: 0, more: true }),
    };
    let deadline = Instant::now() + budget;
    let apps = library_apps(&ctx.cfg, account);
    let mut out = Applied::default();
    for (from, to) in &diff.rename {
        if tag_ok(from) && tag_ok(to) && from != to && from.starts_with(shelf::COLLECTION) {
            shelf::retag(ctx, from, Some(to))?;
            out.changes += 1;
        }
    }
    // The cards' tags as this device has them now (the renames above
    // included): only what differs.
    let tags = savelib::cached(&ctx.cfg).tags;
    let mut edits: BTreeMap<String, (Vec<String>, Vec<String>)> = BTreeMap::new();
    for (pairs, on) in [(&diff.add, true), (&diff.remove, false)] {
        for (tag, appid) in pairs.iter() {
            if !tag_ok(tag) {
                continue;
            }
            for key in apps.get(appid).into_iter().flatten() {
                if shelf::of(&ctx.cfg, &tags, key).iter().any(|t| t == tag) == on {
                    continue;
                }
                let (put_on, take_off) = edits.entry(key.clone()).or_default();
                let list = if on { put_on } else { take_off };
                list.push(tag.clone());
            }
        }
    }
    let edited = shelf::edit(ctx, &edits, deadline)?;
    out.changes += edited.written;
    out.more = edited.more;
    let now = &ctx.cfg.steam_collections;
    let name = diff.name.as_deref().map(|n| n.trim().chars().take(64).collect::<String>()).filter(|n| !n.is_empty() && *n != now.name);
    let disable = diff.deleted && now.enabled;
    if name.is_some() || disable {
        config::update(|c| {
            if let Some(n) = &name {
                c.steam_collections.name = n.clone();
            }
            if disable {
                c.steam_collections.enabled = false;
            }
            Ok(())
        })?;
        out.changes += 1;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{GameEntry, SteamLink, StoreLink};

    fn cfg() -> AppConfig {
        let store = |key: &str, appid: u32, account: &str| GameEntry {
            key: key.into(),
            store: Some(StoreLink { account: account.into(), appid, ..StoreLink::default() }),
            ..Default::default()
        };
        let shortcut = |key: &str, appid: u32| GameEntry {
            key: key.into(),
            steam: Some(SteamLink { account: "1".into(), appid, enabled: true, original: None, created: false }),
            ..Default::default()
        };
        AppConfig {
            games: vec![
                store("hades", 1145360, "1"),
                store("other-account", 646570, "2"),
                shortcut("zelda", 3220011223),
                GameEntry { key: "not-in-steam".into(), ..Default::default() },
            ],
            ..Default::default()
        }
    }

    #[test]
    fn counts_only_the_games_in_the_accounts_steam() {
        let apps = library_apps(&cfg(), "1");
        assert_eq!(apps.keys().copied().collect::<Vec<_>>(), vec![1145360, 3220011223]);
        assert_eq!(apps[&3220011223], vec!["zelda".to_string()]);
    }

    #[test]
    fn says_how_steam_should_be_from_the_cards_tags() {
        let tags = BTreeMap::from([
            ("hades".to_string(), vec!["favorite".to_string(), "col:Roguelikes".to_string()]),
            ("zelda".to_string(), vec!["col:Roguelikes".to_string(), "ord:V".to_string(), "col:N64".to_string()]),
            ("other-account".to_string(), vec!["favorite".to_string()]),
        ]);
        // Zelda has no card in the cloud yet: in the library's collection, not on any other.
        let cards = BTreeSet::from(["hades".to_string(), "other-account".to_string()]);
        let w = want_from(&cfg(), "1", &cards, &tags);
        assert!(w.enabled);
        assert_eq!(w.name, "Ludonimbus");
        assert_eq!(w.apps, vec![1145360, 3220011223]);
        assert_eq!(w.cards, vec![1145360]);
        assert_eq!(w.favorite, vec![1145360]);
        assert_eq!(w.collections["Roguelikes"], vec![1145360, 3220011223]);
        assert_eq!(w.collections["N64"], vec![3220011223]);
        assert_eq!(w.collections.len(), 2, "order keys are no collection");
    }

    #[test]
    fn takes_only_favorites_and_collections_from_steam() {
        assert!(tag_ok("favorite") && tag_ok("col:RPG"));
        assert!(!tag_ok("ord:V") && !tag_ok("archived") && !tag_ok("col:"));
        assert!(Diff::default().is_empty());
        assert!(!Diff { deleted: true, ..Diff::default() }.is_empty());
    }
}
