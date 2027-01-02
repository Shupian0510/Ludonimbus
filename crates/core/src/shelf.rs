//! The collection's shelves (docs/archive/plan-v2.md, section 10.5): how the user
//! sorts the game library. Games marked as favourites (「收藏」), the user's
//! own collections like Steam's (「收藏夹」: `col:<name>`), the user's own
//! order of the library (`ord:<key>`, a fractional index: moving one game
//! writes one card); and, from before 1.0, games pinned to the top
//! (「置顶」, replaced by the order and no longer offered), games the user
//! finished and games put away ("archived": kept as a record of saves, play
//! time and achievements in the cloud, gone from the library).
//!
//! A shelf is a tag on the game's card, its record in the cloud
//! ([`crate::cloud::v2::GameRecord::tags`]), so every device sees it. The
//! tags are read with the cloud's game list ([`crate::savelib::refresh`])
//! and kept on this device with it: showing them costs no request. Setting
//! one reads the record and writes it (two requests), only when the user
//! asks.

use crate::cloud::v2::GameRecord;
use crate::cloud::{library, Cloud};
use crate::config::AppConfig;
use crate::sync::Ctx;
use crate::{savelib, tr};
use anyhow::{anyhow, bail, Result};
use chrono::{DateTime, SecondsFormat, Utc};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

/// The game was played to the end.
pub const FINISHED: &str = "finished";
/// The game is put away: on the collection's shelf, not in the library.
pub const ARCHIVED: &str = "archived";
/// A favourite of the user's (「收藏」): the library can show only these.
pub const FAVORITE: &str = "favorite";
/// Pinned to the top of the library (「置顶」), above the rest of its section.
pub const PINNED: &str = "pinned";
/// Every fixed shelf there is.
pub const SHELVES: [&str; 4] = [FAVORITE, PINNED, FINISHED, ARCHIVED];
/// A collection of the user's (「收藏夹」): `col:<its name>`.
pub const COLLECTION: &str = "col:";
/// The game's place in the user's own order of the library: `ord:<key>`,
/// keys compared as strings ([0-9A-Za-z]). A card has one.
pub const ORDER: &str = "ord:";
/// Deleted by the user (「最近删除」): `del:<when, RFC 3339>`. The card is in
/// no library any more and goes for good [`crate::cloud::TRASH_DAYS`] later
/// ([`crate::cloudtrash`]), unless it is put back first. A card has one, and
/// those of the cards that became part of it when they were deleted too
/// ([`library::deletions`]).
pub const DELETED: &str = "del:";

/// The tags a card has at most one of: a new one replaces the one before.
const ONE_EACH: [&str; 2] = [ORDER, DELETED];

/// A tag [`set`] takes: a fixed shelf, a collection with a name of 1–40
/// characters (no control characters), an order key, or when it was deleted.
pub fn valid(tag: &str) -> bool {
    if SHELVES.contains(&tag) {
        return true;
    }
    if let Some(name) = tag.strip_prefix(COLLECTION) {
        let n = name.chars().count();
        return (1..=40).contains(&n) && name.trim() == name && !name.chars().any(char::is_control);
    }
    if let Some(key) = tag.strip_prefix(ORDER) {
        return (1..=64).contains(&key.len()) && key.chars().all(|c| c.is_ascii_alphanumeric());
    }
    if let Some(at) = tag.strip_prefix(DELETED) {
        return chrono::DateTime::parse_from_rfc3339(at).is_ok();
    }
    false
}

/// When the card with these tags was deleted (「最近删除」), if it was: the
/// last time, where it is made of several.
pub fn deleted_at(tags: &[String]) -> Option<DateTime<Utc>> {
    deletions(tags).max()
}

/// Every time these tags say the card, or one that became part of it, was
/// deleted.
pub(crate) fn deletions(tags: &[String]) -> impl Iterator<Item = DateTime<Utc>> + '_ {
    tags.iter().filter_map(|t| DateTime::parse_from_rfc3339(t.strip_prefix(DELETED)?).ok()).map(|at| at.with_timezone(&Utc))
}

/// The tag of a card deleted at `at`. To the millisecond, as versions are
/// named: one made just before the deletion is no reason to bring the game
/// back.
pub(crate) fn deleted_tag(at: DateTime<Utc>) -> String {
    format!("{DELETED}{}", at.to_rfc3339_opts(SecondsFormat::Millis, true))
}

/// Take what says that the card is deleted off its tags.
pub(crate) fn undelete(tags: &mut Vec<String>) {
    tags.retain(|t| !t.starts_with(DELETED));
}

/// The record a game of this device belongs to: the card it joined, else
/// its own (same id as the game).
pub fn record_of(cfg: &AppConfig, key: &str) -> String {
    cfg.game(key).and_then(|g| g.record.clone()).unwrap_or_else(|| key.to_string())
}

/// The shelves of the game `key` (this device's or only in the cloud), from
/// the copy of the cloud's list kept on this device (`by_record`:
/// [`savelib::Cached::tags`]).
pub fn of(cfg: &AppConfig, by_record: &BTreeMap<String, Vec<String>>, key: &str) -> Vec<String> {
    by_record.get(&record_of(cfg, key)).cloned().unwrap_or_default()
}

/// Put the games `keys` (the versions of one game, or of several: a choice of
/// cards in the library) on the shelf `tag`, or take them off it. Each
/// distinct card is read and written once; a card another took over is
/// followed there; a game the cloud has no card of yet is left out. Returns the cards' tags now, by
/// record id, as the copy of the list on this device has them too.
pub fn set(ctx: &Ctx, keys: &[String], tag: &str, on: bool) -> Result<BTreeMap<String, Vec<String>>> {
    if !valid(tag) {
        bail!("unknown shelf {tag:?}");
    }
    change(ctx, keys, |tags| {
        tags.retain(|t| t != tag);
        // A card has one place in the order, one time it was deleted: the new
        // one replaces the one before.
        if let Some(one) = ONE_EACH.iter().find(|p| tag.starts_with(**p)) {
            tags.retain(|t| !t.starts_with(one));
        }
        if on {
            tags.push(tag.to_string());
        }
    })
}

/// Take every tag that starts with `prefix` off the games `keys` (a card
/// put back from 「最近删除」: [`DELETED`]). Like [`set`] otherwise.
pub fn clear(ctx: &Ctx, keys: &[String], prefix: &str) -> Result<BTreeMap<String, Vec<String>>> {
    change(ctx, keys, |tags| tags.retain(|t| !t.starts_with(prefix)))
}

/// Change the tags of the cards of `keys` with `what`: each distinct card
/// read and written once, a card another took over followed there, a game
/// the cloud has no card of left out.
fn change(ctx: &Ctx, keys: &[String], what: impl Fn(&mut Vec<String>)) -> Result<BTreeMap<String, Vec<String>>> {
    let cloud = ctx.cloud()?;
    cloud.writable_at_once()?;
    let store = cloud.files();
    let mut done: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for key in keys {
        let Some(mut record) = current(cloud, &record_of(&ctx.cfg, key))? else { continue };
        if done.contains_key(&record.id) {
            continue;
        }
        what(&mut record.tags);
        let saved = library::save(store, &record, cloud.device_id(), Utc::now())?;
        done.insert(saved.id.clone(), saved.tags.clone());
        // The keys that pointed at a merged card read the survivor's tags.
        if saved.id != record_of(&ctx.cfg, key) {
            done.insert(record_of(&ctx.cfg, key), saved.tags);
        }
    }
    if done.is_empty() {
        return Err(no_card());
    }
    cloud.forget_records();
    savelib::remember_tags(&ctx.cfg, &done);
    Ok(done)
}

/// The cloud has no card of the game.
pub(crate) fn no_card() -> anyhow::Error {
    anyhow!(tr!("这个游戏还没有上传过存档，云端没有它的记录", "This game hasn't uploaded any saves yet, so the cloud has no record of it"))
}

/// What [`edit`] did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Edited {
    /// Cards written.
    pub written: usize,
    /// It stopped at the deadline: some cards are left for another call.
    pub more: bool,
}

/// Several tags on and off several games at once (the Steam plugin's
/// collections, [`crate::steamcollections`]): each card is read once and
/// written once with every tag that changes on it, and only when one does.
/// `edits` are by game key: the tags to put on and the tags to take off
/// (fixed shelves and collections; order keys are ignored). Put on wins over
/// taken off: a card is one game, and two of its versions may disagree in
/// Steam. A game the cloud has no card of is left out. Stops at `deadline`
/// (a slow cloud). The cards read are kept in the copy of the list on this
/// device, written or not, even when a later one fails.
pub fn edit(ctx: &Ctx, edits: &BTreeMap<String, (Vec<String>, Vec<String>)>, deadline: Instant) -> Result<Edited> {
    let mut out = Edited::default();
    if edits.is_empty() {
        return Ok(out);
    }
    let cloud = ctx.cloud()?;
    cloud.writable_at_once()?;
    let store = cloud.files();
    let takes = |t: &&String| valid(t) && !ONE_EACH.iter().any(|p| t.starts_with(p));
    // The tags of every game of one card together.
    let mut by_record: BTreeMap<String, (BTreeSet<String>, BTreeSet<String>)> = BTreeMap::new();
    for (key, (on, off)) in edits {
        let e = by_record.entry(record_of(&ctx.cfg, key)).or_default();
        e.0.extend(on.iter().filter(takes).cloned());
        e.1.extend(off.iter().filter(takes).cloned());
    }
    let mut done: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let result = (|| -> Result<()> {
        // The cards as the cloud has them now (past merges), each once.
        type Card = (GameRecord, BTreeSet<String>, BTreeSet<String>, Vec<String>);
        let mut cards: BTreeMap<String, Card> = BTreeMap::new();
        for (id, (on, off)) in by_record {
            if Instant::now() >= deadline {
                out.more = true;
                return Ok(());
            }
            let Some(record) = current(cloud, &id)? else { continue };
            let card = cards.entry(record.id.clone()).or_insert_with(|| (record, BTreeSet::new(), BTreeSet::new(), Vec::new()));
            card.1.extend(on);
            card.2.extend(off);
            card.3.push(id);
        }
        for (_, (mut record, on, off, ids)) in cards {
            if Instant::now() >= deadline {
                out.more = true;
                return Ok(());
            }
            let before = record.tags.clone();
            record.tags.retain(|t| !off.contains(t) || on.contains(t));
            for t in &on {
                if !record.tags.contains(t) {
                    record.tags.push(t.clone());
                }
            }
            let (id, tags) = if record.tags == before {
                (record.id.clone(), record.tags)
            } else {
                let saved = library::save(store, &record, cloud.device_id(), Utc::now())?;
                out.written += 1;
                (saved.id, saved.tags)
            };
            // The ids that pointed at a merged card read the survivor's tags.
            for other in ids {
                done.insert(other, tags.clone());
            }
            done.insert(id, tags);
        }
        Ok(())
    })();
    if out.written > 0 {
        cloud.forget_records();
    }
    if !done.is_empty() {
        savelib::remember_tags(&ctx.cfg, &done);
    }
    result.map(|_| out)
}

/// The card `id` as the cloud has it now, past any that were merged into
/// another, with its tags as they count ([`library::tags_of`]: the other
/// cards are only looked at when it says it is deleted).
pub(crate) fn current(cloud: &Cloud, id: &str) -> Result<Option<GameRecord>> {
    let mut id = id.to_string();
    for _ in 0..8 {
        let Some(mut r) = library::read(cloud.files(), &id)? else { return Ok(None) };
        match r.merged_into.clone() {
            Some(next) if next != id => id = next,
            _ => {
                if deleted_at(&r.tags).is_some() {
                    r.tags = library::tags_of(&cloud.library()?.records, &r);
                }
                return Ok(Some(r));
            }
        }
    }
    Ok(None)
}

/// Rename the collection `from` (a `col:` tag) to `to`, or (`None`) remove
/// it: the tag changes on every card that has it (the cards' tags read from
/// the cloud now, not the copy on this device: rare, and it must not miss
/// one). The games themselves stay. Returns the cards' tags now, by record
/// id.
pub fn retag(ctx: &Ctx, from: &str, to: Option<&str>) -> Result<BTreeMap<String, Vec<String>>> {
    if !from.starts_with(COLLECTION) || !valid(from) || to.is_some_and(|t| !t.starts_with(COLLECTION) || !valid(t)) {
        bail!("not a collection: {from:?} → {to:?}");
    }
    let cloud = ctx.cloud()?;
    cloud.writable_at_once()?;
    let store = cloud.files();
    let before = savelib::cached(&ctx.cfg).tags;
    let mut all = cloud.record_tags()?;
    let ids: Vec<String> = all.iter().filter(|(_, t)| t.iter().any(|x| x == from)).map(|(id, _)| id.clone()).collect();
    let mut done: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for id in ids {
        let Some(mut record) = current(cloud, &id)? else { continue };
        if done.contains_key(&record.id) {
            continue;
        }
        let had = record.tags.len();
        record.tags.retain(|t| t != from);
        if record.tags.len() == had {
            continue;
        }
        if let Some(t) = to.filter(|t| !record.tags.iter().any(|x| x == t)) {
            record.tags.push(t.to_string());
        }
        let saved = library::save(store, &record, cloud.device_id(), Utc::now())?;
        if saved.id != id {
            done.insert(id.clone(), saved.tags.clone());
        }
        done.insert(saved.id.clone(), saved.tags);
    }
    cloud.forget_records();
    // Every card's tags were read, so this device knows them all now: a card
    // another device took out of the collection meanwhile would be the only
    // one left in it here.
    for (id, tags) in &done {
        if tags.is_empty() {
            all.remove(id);
        } else {
            all.insert(id.clone(), tags.clone());
        }
    }
    savelib::remember_all_tags(&ctx.cfg, all, &before)?;
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_shelves_collections_and_order_keys() {
        assert!(valid(FAVORITE) && valid(PINNED));
        assert!(valid("col:正在玩") && valid("col:RPG"));
        assert!(!valid("col:") && !valid("col: padded ") && !valid("col:a\nb"));
        assert!(!valid(&format!("col:{}", "x".repeat(41))));
        assert!(valid("ord:V") && valid("ord:a0Z9"));
        assert!(!valid("ord:") && !valid("ord:a-b") && !valid("unknown"));
        assert!(valid("del:2026-11-30T21:00:00Z") && !valid("del:") && !valid("del:yesterday"));
        let at = deleted_at(&["col:RPG".to_string(), "del:2026-11-30T21:00:00+08:00".to_string()]).unwrap();
        assert_eq!(at.to_rfc3339(), "2026-11-30T13:00:00+00:00");
        assert!(deleted_at(&["favorite".to_string()]).is_none());
    }
}
