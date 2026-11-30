//! The collection's shelves (docs/plan-v2.md, section 10.5): how the user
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

use crate::cloud::library;
use crate::cloud::v2::Access;
use crate::config::AppConfig;
use crate::sync::Ctx;
use crate::{savelib, tr};
use anyhow::{bail, Result};
use chrono::Utc;
use std::collections::BTreeMap;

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

/// A tag [`set`] takes: a fixed shelf, a collection with a name of 1–40
/// characters (no control characters), or an order key.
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
    false
}

/// The record a game of this device belongs to: the card it joined, else
/// its own (same id as the game).
fn record_of(cfg: &AppConfig, key: &str) -> String {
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
    let cloud = ctx.cloud()?;
    if cloud.access()? != Access::ReadWrite {
        bail!(tr!("云端还是旧版本的格式，升级完成后才能收藏和置顶", "The cloud still has the older layout; favourites and pins work once it is upgraded"));
    }
    let store = cloud.files();
    let mut done: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for key in keys {
        let Some(mut record) = current(store, &record_of(&ctx.cfg, key))? else { continue };
        if done.contains_key(&record.id) {
            continue;
        }
        record.tags.retain(|t| t != tag);
        // A card has one place in the order: the new one replaces the one before.
        if tag.starts_with(ORDER) {
            record.tags.retain(|t| !t.starts_with(ORDER));
        }
        if on {
            record.tags.push(tag.to_string());
        }
        let saved = library::save(store, &record, cloud.device_id(), Utc::now())?;
        done.insert(saved.id.clone(), saved.tags.clone());
        // The keys that pointed at a merged card read the survivor's tags.
        if saved.id != record_of(&ctx.cfg, key) {
            done.insert(record_of(&ctx.cfg, key), saved.tags);
        }
    }
    if done.is_empty() {
        bail!(tr!("这个游戏还没有上传过存档，云端没有它的记录", "This game hasn't uploaded any saves yet, so the cloud has no record of it"));
    }
    cloud.forget_records();
    savelib::remember_tags(&ctx.cfg, &done);
    Ok(done)
}

/// The card `id` as the cloud has it now, past any that were merged into
/// another.
fn current(store: &dyn crate::cloud::store::Store, id: &str) -> Result<Option<crate::cloud::v2::GameRecord>> {
    let mut id = id.to_string();
    for _ in 0..8 {
        let Some(r) = library::read(store, &id)? else { return Ok(None) };
        match r.merged_into.clone() {
            Some(next) if next != id => id = next,
            _ => return Ok(Some(r)),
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
    if cloud.access()? != Access::ReadWrite {
        bail!(tr!("云端还是旧版本的格式，升级完成后才能整理收藏夹", "The cloud still has the older layout; collections work once it is upgraded"));
    }
    let store = cloud.files();
    let ids: Vec<String> = cloud.record_tags()?.into_iter().filter(|(_, t)| t.iter().any(|x| x == from)).map(|(id, _)| id).collect();
    let mut done: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for id in ids {
        let Some(mut record) = current(store, &id)? else { continue };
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
    savelib::remember_tags(&ctx.cfg, &done);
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
    }
}
