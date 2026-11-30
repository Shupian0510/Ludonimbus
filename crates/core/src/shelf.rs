//! The collection's shelves (docs/plan-v2.md, section 10.5): how the user
//! sorts the save library. Games marked as favourites (「收藏」), games
//! pinned to the top of the library (「置顶」); and, from before 1.0, games
//! the user finished and games put away ("archived": kept as a record of
//! saves, play time and achievements in the cloud, gone from the library).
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
/// Every shelf there is.
pub const SHELVES: [&str; 4] = [FAVORITE, PINNED, FINISHED, ARCHIVED];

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
    if !SHELVES.contains(&tag) {
        bail!("unknown shelf {tag:?}");
    }
    let cloud = ctx.cloud()?;
    if cloud.access()? != Access::ReadWrite {
        bail!(tr!("云端还是旧版本的格式，升级完成后才能收藏和置顶", "The cloud still has the older layout; favourites and pins work once it is upgraded"));
    }
    let store = cloud.files();
    let mut done: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for key in keys {
        // The card as the cloud has it now, past any that were merged.
        let mut id = record_of(&ctx.cfg, key);
        let mut record = None;
        for _ in 0..8 {
            let Some(r) = library::read(store, &id)? else { break };
            match r.merged_into.clone() {
                Some(next) if next != id => id = next,
                _ => {
                    record = Some(r);
                    break;
                }
            }
        }
        let Some(mut record) = record else { continue };
        if done.contains_key(&record.id) {
            continue;
        }
        record.tags.retain(|t| t != tag);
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
