//! The library's collections in Steam (docs/steam-plugin.md, 「收藏夹」;
//! local API 8): ★ Favorites (`favorite`) with Steam's own favourites, each
//! collection of the user's (`col:<name>`, [`crate::shelf`]) with Steam's
//! collection of the same name, and one collection in Steam that holds every
//! game of the library ([`crate::config::SteamCollections::name`],
//! 「Ludonimbus」 at first). The user takes each of them out of Steam, or
//! renames it, on any device ([`crate::collections`]).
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
//!
//! Several devices sign in to one Steam account, and Steam brings a
//! collection that one of them deleted or renamed to the others. What that
//! means is for Ludonimbus to say, not for Steam: a collection taken out of
//! Steam on one device is missing in Steam on the others before they know
//! why, and must not lose its games for it. So before Steam's word changes
//! anything, what is chosen is looked up in the cloud once more ([`apply`]).

use crate::collections::{self, Choices};
use crate::config::{self, AppConfig};
use crate::savelib::{self, Cached};
use crate::shelf;
use crate::sync::Ctx;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, TryLockError};
use std::time::{Duration, Instant};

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
    /// Names of collections deleted in Steam (API 13): they go here too, also
    /// the ones that stay without a game. Their games are in `remove`.
    pub gone: Vec<String>,
    /// The library's collection is in Steam though it is off, and this plugin
    /// doesn't know it (API 13). It deletes it when the answer still says
    /// off: another device may have turned it on and made it a moment ago.
    pub stray: bool,
}

impl Diff {
    pub fn is_empty(&self) -> bool {
        self.add.is_empty() && self.remove.is_empty() && self.rename.is_empty() && self.name.is_none() && !self.deleted && self.gone.is_empty() && !self.stray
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
    /// Each collection of the user's, by name, with its games. One that
    /// stays without a game has none here; the plugin makes it in Steam with
    /// its first.
    pub collections: BTreeMap<String, Vec<u32>>,
    /// Names of the library's own collection: one in Steam called so is never
    /// one of the user's (API 13; the fields below too).
    pub own: Vec<String>,
    /// ★ Favorites isn't synced.
    pub favorite_off: bool,
    /// Collections that are not to be in Steam, with their games: one synced
    /// before is deleted there when every game in it is known here, and else
    /// stays as it is.
    pub off: BTreeMap<String, Vec<u32>>,
    /// Collections deleted in Ludonimbus: the same. A new one made in Steam
    /// with such a name is a new one here too.
    pub gone: Vec<String>,
    /// Collections renamed in Ludonimbus, the old name to the new one: where
    /// Steam still has the old one, it is that.
    pub renamed: BTreeMap<String, String>,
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

/// How Steam should be for `account`, from the cards, their tags and what is
/// chosen for the collections as the copy of the cloud's list on this device
/// has them (no request). `switches`: the plugin can leave single collections
/// out ([`crate::localapi::plugin::Caps::collection_switches`]). One that
/// can't goes on syncing them until it is updated: it would take the
/// library's games out of a collection that has others in it.
pub fn want(cfg: &AppConfig, account: &str, switches: bool) -> Want {
    want_from(cfg, account, &savelib::cached(cfg), switches)
}

/// [`want`] from a copy of the cloud's list.
pub fn want_from(cfg: &AppConfig, account: &str, copy: &Cached, switches: bool) -> Want {
    let cards: BTreeSet<&String> = copy.games.iter().map(|g| &g.key).chain(copy.tags.keys()).collect();
    let none = Choices::default();
    let chosen = copy.collections.as_ref().unwrap_or(&none);
    let apps = library_apps(cfg, account);
    let mut carded = BTreeSet::new();
    let mut favorite = BTreeSet::new();
    let there = collections::names(cfg, copy);
    let mut games: BTreeMap<&str, BTreeSet<u32>> = there.iter().map(|n| (n.as_str(), BTreeSet::new())).collect();
    for (appid, keys) in &apps {
        for key in keys {
            let record = shelf::record_of(cfg, key);
            if cards.contains(&&record) {
                carded.insert(*appid);
            }
            for tag in shelf::of(cfg, &copy.tags, key) {
                if tag == shelf::FAVORITE {
                    favorite.insert(*appid);
                } else if let Some(c) = tag.strip_prefix(shelf::COLLECTION).and_then(|n| games.get_mut(n)) {
                    c.insert(*appid);
                }
            }
        }
    }
    // Games are in it, but none that is in this Steam: not one of Steam's.
    let tagged: BTreeSet<&str> = copy.tags.values().flatten().filter_map(|t| t.strip_prefix(shelf::COLLECTION)).collect();
    let mut collections = BTreeMap::new();
    for (name, list) in &games {
        let out = chosen.gone(name) || (switches && chosen.steam_off(name));
        if !out && (!list.is_empty() || !tagged.contains(name)) {
            collections.insert(name.to_string(), list.iter().copied().collect());
        }
    }
    let (mut off, mut gone, mut renamed) = (BTreeMap::new(), BTreeSet::new(), BTreeMap::new());
    for (name, c) in &chosen.collections {
        if c.gone {
            gone.insert(name.clone());
        } else if let Some(list) = games.get(name.as_str()).filter(|_| c.steam_off) {
            off.insert(name.clone(), list.iter().copied().collect());
        }
    }
    // The names each one had before go with it, unless another has them now.
    let mut before: Vec<(&String, &collections::Choice)> =
        chosen.collections.iter().filter(|(name, c)| !c.was.is_empty() && (c.gone || there.contains(*name))).collect();
    before.sort_by_key(|(_, c)| c.at);
    for (name, c) in before {
        for old in c.was.iter().filter(|old| !there.contains(*old) && !collections::is_own(cfg, old)) {
            // The one renamed last is it.
            gone.remove(old);
            renamed.remove(old);
            if c.gone {
                gone.insert(old.clone());
            } else {
                renamed.insert(old.clone(), name.clone());
            }
        }
    }
    Want {
        enabled: cfg.steam_collections.enabled,
        name: cfg.steam_collections.name.clone(),
        apps: apps.keys().copied().collect(),
        cards: carded.into_iter().collect(),
        favorite: favorite.into_iter().collect(),
        collections,
        own: collections::own_names(cfg),
        favorite_off: chosen.favorite.steam_off,
        off,
        gone: gone.into_iter().collect(),
        renamed,
    }
}

/// A tag the plugin may send: ★ Favorites or a collection's.
fn tag_ok(tag: &str) -> bool {
    tag == shelf::FAVORITE || (tag.starts_with(shelf::COLLECTION) && shelf::valid(tag))
}

/// What of Steam's changes counts, as things are chosen: nothing about the
/// library's own collection under another tag, nor about one that isn't
/// synced. What was chosen for one that is no more says nothing about a new
/// one.
fn allowed(cfg: &AppConfig, copy: &Cached, diff: &Diff, switches: bool) -> Diff {
    let none = Choices::default();
    let chosen = copy.collections.as_ref().unwrap_or(&none);
    let there = collections::names(cfg, copy);
    let synced = |tag: &str| {
        let off = match tag.strip_prefix(shelf::COLLECTION) {
            Some(name) if collections::is_own(cfg, name) => return false,
            Some(name) => chosen.steam_off(name) && there.contains(name),
            None => chosen.favorite.steam_off,
        };
        tag_ok(tag) && !(switches && off)
    };
    let games = |list: &[(String, u32)]| list.iter().filter(|(t, _)| synced(t)).cloned().collect();
    Diff {
        add: games(&diff.add),
        remove: games(&diff.remove),
        rename: diff.rename.iter().filter(|(a, b)| a != b && a != shelf::FAVORITE && b != shelf::FAVORITE && synced(a) && synced(b)).cloned().collect(),
        gone: diff.gone.iter().filter(|n| synced(&format!("{}{n}", shelf::COLLECTION))).cloned().collect(),
        ..diff.clone()
    }
}

/// The library's collection has this new name in Steam, when it is one.
fn new_name(cfg: &AppConfig, diff: &Diff) -> Option<String> {
    let name = diff.name.as_deref()?.trim().chars().take(64).collect::<String>().trim().to_string();
    // One of the user's is called so: Steam gets the library's own name back.
    let taken = || collections::names(cfg, &savelib::cached(cfg)).iter().any(|n| n.to_lowercase() == name.to_lowercase());
    (!name.is_empty() && name != cfg.steam_collections.name && !taken()).then_some(name)
}

/// Whether something is left of what was chosen for the collection `name`,
/// though no card here says it.
fn leftover(cfg: &AppConfig, copy: &Cached, name: &str) -> bool {
    let chosen = copy.collections.as_ref().and_then(|c| c.collections.get(name));
    chosen.is_some_and(|c| c.steam_off || c.hidden) && !collections::names(cfg, copy).contains(name)
}

/// The collections deleted in Steam that would stay here without a game.
fn emptied(chosen: &Choices, diff: &Diff) -> BTreeSet<String> {
    diff.gone.iter().filter(|n| chosen.collections.get(*n).is_some_and(|c| c.kept)).cloned().collect()
}

/// Which tags go on and off which games for `diff`: only what the cards, as
/// this device has them, don't say already.
fn edits(cfg: &AppConfig, account: &str, diff: &Diff) -> BTreeMap<String, (Vec<String>, Vec<String>)> {
    let apps = library_apps(cfg, account);
    let tags = savelib::cached(cfg).tags;
    let mut out: BTreeMap<String, (Vec<String>, Vec<String>)> = BTreeMap::new();
    for (pairs, on) in [(&diff.add, true), (&diff.remove, false)] {
        for (tag, appid) in pairs {
            for key in apps.get(appid).into_iter().flatten() {
                if shelf::of(cfg, &tags, key).iter().any(|t| t == tag) == on {
                    continue;
                }
                let (put_on, take_off) = out.entry(key.clone()).or_default();
                let list = if on { put_on } else { take_off };
                list.push(tag.clone());
            }
        }
    }
    out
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
///
/// Nothing is asked of the cloud when this device already has it all. Else
/// what is chosen for the collections is read first: Steam may say what
/// another device did a moment ago.
pub fn apply(ctx: &Ctx, account: &str, diff: &Diff, switches: bool, budget: Duration) -> Result<Applied> {
    let _one = match APPLYING.try_lock() {
        Ok(g) => g,
        Err(TryLockError::Poisoned(p)) => p.into_inner(),
        Err(TryLockError::WouldBlock) => return Ok(Applied { changes: 0, more: true }),
    };
    let deadline = Instant::now() + budget;
    // What the plugin was told last.
    let told = collections::here(&ctx.cfg);
    let diff = allowed(&ctx.cfg, &savelib::cached(&ctx.cfg), diff, switches);
    let on_cards = !diff.rename.is_empty() || !emptied(&told, &diff).is_empty() || !edits(&ctx.cfg, account, &diff).is_empty();
    let on_library = new_name(&ctx.cfg, &diff).is_some() || (diff.deleted && ctx.cfg.steam_collections.enabled);
    if !on_cards && !on_library && !diff.stray {
        return Ok(Applied::default());
    }
    let looked = collections::look_again(ctx);
    let reached = looked.is_ok();
    if on_cards || diff.stray {
        looked?;
    }
    // New in Steam, and something is chosen for one called the same: another
    // device has it and this one hasn't heard of its games, or it is no more.
    let copy = savelib::cached(&ctx.cfg);
    if diff.add.iter().filter_map(|(t, _)| t.strip_prefix(shelf::COLLECTION)).any(|n| leftover(&ctx.cfg, &copy, n)) {
        collections::learn(ctx)?;
    }
    let cfg = config::load()?;
    let now = collections::here(&cfg);
    let mut diff = allowed(&cfg, &savelib::cached(&cfg), &diff, switches);
    // One that was just deleted on another device isn't new in Steam; the
    // plugin hears of it with the answer.
    let news = |t: &str| t.strip_prefix(shelf::COLLECTION).is_some_and(|n| now.gone(n) && !told.gone(n));
    diff.add.retain(|(t, _)| !news(t));
    diff.rename.retain(|(a, b)| !news(a) && !news(b));

    let mut out = Applied::default();
    for (from, to) in &diff.rename {
        if let (Some(from), Some(to)) = (from.strip_prefix(shelf::COLLECTION), to.strip_prefix(shelf::COLLECTION)) {
            let merges = collections::names(&cfg, &savelib::cached(&cfg)).contains(to);
            collections::rename_to(ctx, from, to, merges)?;
            out.changes += 1;
        }
    }
    // The cards' tags as this device has them now, the renames included.
    let edits = edits(&cfg, account, &diff);
    // Made again in Steam after it was deleted here, or was no more: a new one.
    let copy = savelib::cached(&cfg);
    let filled = edits.values().flat_map(|(on, _)| on).filter_map(|t| t.strip_prefix(shelf::COLLECTION));
    let again: BTreeSet<String> = filled.filter(|n| now.gone(n) || leftover(&cfg, &copy, n)).map(str::to_string).collect();
    if !again.is_empty() {
        collections::anew(ctx, &again)?;
    }
    let edited = shelf::edit(ctx, &edits, deadline)?;
    out.changes += edited.written;
    out.more = edited.more;
    let emptied = emptied(&now, &diff);
    if !emptied.is_empty() {
        collections::not_kept(ctx, &emptied)?;
        out.changes += 1;
    }
    let name = new_name(&cfg, &diff);
    let disable = diff.deleted && cfg.steam_collections.enabled;
    if name.is_some() || disable {
        collections::library_in_steam(ctx, name.as_deref(), disable, reached)?;
        out.changes += 1;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud::CloudGame;
    use crate::collections::Choice;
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

    /// A copy of the cloud's list: the cards and their tags, and what is
    /// chosen for the collections.
    fn copy(cards: &[(&str, &[&str])], chosen: &[(&str, Choice)]) -> Cached {
        Cached {
            games: cards.iter().map(|(k, _)| CloudGame::from(&GameEntry { key: k.to_string(), ..Default::default() })).collect(),
            tags: cards.iter().filter(|(_, t)| !t.is_empty()).map(|(k, t)| (k.to_string(), t.iter().map(|t| t.to_string()).collect())).collect(),
            collections: Some(Choices { collections: chosen.iter().map(|(n, c)| (n.to_string(), c.clone())).collect(), ..Choices::default() }),
            ..Cached::default()
        }
    }

    #[test]
    fn says_how_steam_should_be_from_the_cards_tags() {
        let copy =
            copy(&[("hades", &["favorite", "col:Roguelikes"]), ("zelda", &["col:Roguelikes", "ord:V", "col:N64"]), ("other-account", &["favorite"])], &[]);
        let w = want_from(&cfg(), "1", &copy, true);
        assert!(w.enabled);
        assert_eq!(w.name, "Ludonimbus");
        assert_eq!(w.apps, vec![1145360, 3220011223]);
        assert_eq!(w.cards, vec![1145360, 3220011223]);
        assert_eq!(w.favorite, vec![1145360]);
        assert_eq!(w.collections["Roguelikes"], vec![1145360, 3220011223]);
        assert_eq!(w.collections["N64"], vec![3220011223]);
        assert_eq!(w.collections.len(), 2, "order keys are no collection");
        assert_eq!((w.own, w.favorite_off, w.off.len() + w.gone.len() + w.renamed.len()), (vec!["Ludonimbus".to_string()], false, 0));
        // A game without a card in the cloud: in the library's collection, not on any other.
        let w = want_from(&cfg(), "1", &self::copy(&[("hades", &[])], &[]), true);
        assert_eq!((w.apps.len(), w.cards), (2, vec![1145360]));
    }

    #[test]
    fn a_collection_taken_out_of_steam_is_named_apart() {
        let off = Choice { steam_off: true, ..Choice::default() };
        let cards: &[(&str, &[&str])] = &[("hades", &["col:Roguelikes", "col:Action", "col:Ludonimbus"]), ("zelda", &["col:Roguelikes"])];
        let chosen = [
            ("Roguelikes", Choice { was: vec!["Rogue".into(), "Old".into()], ..off.clone() }),
            ("Action", Choice { was: vec!["Act".into(), "Old".into()], at: chrono::DateTime::from_timestamp(9, 0), ..Choice::default() }),
            // Renamed on two devices at once: no card says this name.
            ("Deeds", Choice { was: vec!["Act".into()], at: chrono::DateTime::from_timestamp(10, 0), ..Choice::default() }),
            ("Puzzle", Choice { gone: true, was: vec!["Puzzles".into()], ..Choice::default() }),
            ("Later", Choice { kept: true, ..Choice::default() }),
            // Chosen for one no card says any more.
            ("Before", off),
        ];
        let w = want_from(&cfg(), "1", &copy(cards, &chosen), true);
        // The library's own name is no collection of the user's, whatever the cards say.
        assert_eq!(w.collections, BTreeMap::from([("Action".to_string(), vec![1145360]), ("Later".to_string(), vec![])]));
        assert_eq!(w.off, BTreeMap::from([("Roguelikes".to_string(), vec![1145360, 3220011223])]));
        assert_eq!(w.gone, ["Puzzle", "Puzzles"]);
        // Two were called "Old": it is the one renamed last.
        let renamed = [("Act", "Action"), ("Old", "Action"), ("Rogue", "Roguelikes")];
        assert_eq!(w.renamed, renamed.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect());
        // A plugin that can't leave one out goes on with it; a deleted one is gone for it too.
        let w = want_from(&cfg(), "1", &copy(cards, &chosen), false);
        assert_eq!(w.collections.keys().collect::<Vec<_>>(), ["Action", "Later", "Roguelikes"]);
    }

    #[test]
    fn takes_only_favorites_and_collections_from_steam() {
        assert!(tag_ok("favorite") && tag_ok("col:RPG"));
        assert!(!tag_ok("ord:V") && !tag_ok("archived") && !tag_ok("col:"));
        assert!(Diff::default().is_empty());
        assert!(!Diff { deleted: true, ..Diff::default() }.is_empty());
        assert!(!Diff { stray: true, ..Diff::default() }.is_empty());

        let off = Choice { steam_off: true, ..Choice::default() };
        let mut copy = copy(&[("hades", &["col:RPG"])], &[("RPG", off.clone()), ("Before", off.clone())]);
        copy.collections.as_mut().unwrap().favorite = off;
        let all = |list: &[&str]| list.iter().map(|t| (t.to_string(), 1)).collect::<Vec<_>>();
        let diff = Diff {
            add: all(&["favorite", "col:RPG", "col:N64", "col:Before", "col:Ludonimbus", "ord:V"]),
            remove: all(&["favorite", "col:RPG", "col:N64"]),
            rename: vec![("col:N64".into(), "col:ludonimbus".into()), ("col:N64".into(), "col:64".into()), ("favorite".into(), "col:64".into())],
            gone: vec!["RPG".into(), "N64".into()],
            ..Diff::default()
        };
        let d = allowed(&cfg(), &copy, &diff, true);
        assert_eq!((d.add, d.remove, d.gone), (all(&["col:N64", "col:Before"]), all(&["col:N64"]), vec!["N64".to_string()]));
        assert!(leftover(&cfg(), &copy, "Before") && !leftover(&cfg(), &copy, "RPG") && !leftover(&cfg(), &copy, "N64"));
        assert_eq!(d.rename, [("col:N64".to_string(), "col:64".to_string())]);
        // From a plugin that goes on syncing them.
        let d = allowed(&cfg(), &copy, &diff, false);
        assert_eq!(d.add, all(&["favorite", "col:RPG", "col:N64", "col:Before"]));
    }
}
