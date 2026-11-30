//! Games deleted from the cloud (「最近删除」, docs/ui-design.md, the game
//! library): a game only the cloud has, with no version of it on this
//! device, can be deleted from the library. Its card gets the tag
//! `del:<when>` ([`shelf::DELETED`]): no device's library shows it any more,
//! and 「设置 → 常规与同步 → 最近删除」 lists it to put back. [`TRASH_DAYS`]
//! later it goes for good ([`purge`]): every file in its folders (saves,
//! packs, artwork, play time) and its record.
//!
//! A device that still has the game and uploads to it after it was deleted
//! brings it back: a purge that finds a version newer than the deletion puts
//! the card back instead of deleting it.

use crate::cloud::library;
use crate::cloud::store::{join, Store};
use crate::cloud::v2::{self, Access, GameRecord};
use crate::cloud::TRASH_DAYS;
use crate::sync::Ctx;
use crate::{savelib, shelf, tr};
use anyhow::{bail, Result};
use chrono::{DateTime, SecondsFormat, Utc};
use std::collections::BTreeSet;

/// What [`purge`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purged {
    /// Gone for good (or gone already).
    Gone,
    /// A device uploaded to it after it was deleted: it is back in the
    /// library, nothing was deleted.
    Back,
    /// It isn't deleted (put back meanwhile): nothing to do.
    NotDeleted,
}

/// Delete the games `keys` (games only the cloud has) into 「最近删除」.
/// Refused for a game this device manages: 「不再管理」 comes first.
pub fn delete(ctx: &Ctx, keys: &[String], now: DateTime<Utc>) -> Result<()> {
    let cards: BTreeSet<String> = keys.iter().map(|k| shelf::record_of(&ctx.cfg, k)).collect();
    if let Some(g) = ctx.cfg.games.iter().find(|g| cards.contains(&shelf::record_of(&ctx.cfg, &g.key))) {
        bail!(tr!("「{}」在这台电脑上由 Ludonimbus 管理：先「不再管理」，再删除", "{} is managed on this PC: stop managing it first, then delete it", g.name));
    }
    // To the millisecond, as versions are named: one made just before the
    // deletion is no reason to bring the game back.
    let tag = format!("{}{}", shelf::DELETED, now.to_rfc3339_opts(SecondsFormat::Millis, true));
    shelf::set(ctx, keys, &tag, true)?;
    Ok(())
}

/// Put the games `keys` back from 「最近删除」.
pub fn restore(ctx: &Ctx, keys: &[String]) -> Result<()> {
    shelf::clear(ctx, keys, shelf::DELETED)?;
    Ok(())
}

/// Delete the game `key` for good: the files in its folders (those no other
/// card reads), then the records merged into it, then its own. A version
/// newer than the deletion means a device still has the game: the card is
/// put back instead ([`Purged::Back`]).
pub fn purge(ctx: &Ctx, key: &str) -> Result<Purged> {
    let cloud = ctx.cloud()?;
    if cloud.access()? != Access::ReadWrite {
        bail!(tr!("云端还是旧版本的格式，升级完成后才能删除游戏", "The cloud still has the older layout; games can be deleted once it is upgraded"));
    }
    let store = cloud.files();
    let Some(record) = shelf::current(store, &shelf::record_of(&ctx.cfg, key))? else {
        savelib::forget_games(&ctx.cfg, &[key.to_string()]);
        return Ok(Purged::Gone);
    };
    let Some(at) = shelf::deleted_at(&record.tags) else { return Ok(Purged::NotDeleted) };
    if uploaded_since(store, &record, at)? {
        shelf::clear(ctx, std::slice::from_ref(&record.id), shelf::DELETED)?;
        crate::logger::log("app", format!("{}: uploaded to after it was deleted, put back instead of purged", record.id));
        return Ok(Purged::Back);
    }
    let all = cloud.library()?;
    let others: Vec<BTreeSet<String>> = library::live(&all.records).filter(|r| r.id != record.id).map(folders_of).collect();
    for folder in folders_of(&record) {
        // Read by another card too (it never should be): left alone.
        if others.iter().any(|o| o.contains(&folder)) {
            continue;
        }
        remove_tree(store, &folder)?;
    }
    // What lists the game goes last: an interruption leaves a deleted card
    // that the next purge finishes.
    for merged in all.records.iter().filter(|r| r.merged_into.as_deref() == Some(record.id.as_str())) {
        store.remove(&v2::game_record_path(&merged.id))?;
    }
    store.remove(&v2::game_record_path(&record.id))?;
    cloud.forget_records();
    savelib::forget_games(&ctx.cfg, &[record.id.clone(), key.to_string()]);
    crate::logger::log("app", format!("{}: deleted for good (deleted {at})", record.id));
    Ok(Purged::Gone)
}

/// Purge the games deleted [`TRASH_DAYS`] days or more before `now`, as the
/// copy of the cards' tags on this device has them. Says how many went; a
/// game that can't be purged now is tried again next time.
pub fn purge_expired(ctx: &Ctx, now: DateTime<Utc>) -> usize {
    let tags = savelib::cached(&ctx.cfg).tags;
    let due: Vec<String> =
        tags.iter().filter(|(_, t)| shelf::deleted_at(t).is_some_and(|at| (now - at).num_days() >= TRASH_DAYS)).map(|(id, _)| id.clone()).collect();
    let mut gone = 0;
    for id in due {
        match purge(ctx, &id) {
            Ok(Purged::Gone) => gone += 1,
            Ok(_) => {}
            Err(e) => crate::logger::log("app", format!("{id}: purging the deleted game failed: {e:#}")),
        }
    }
    gone
}

/// The folders of a card under `games/`: its own, and the ones its lines
/// read (a line merged in from elsewhere, the folder 0.6 left).
fn folders_of(record: &GameRecord) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = record.folders.iter().map(|f| join(&["games", f])).collect();
    for line in &record.lines {
        for path in std::iter::once(&line.path).chain(&line.also) {
            let mut parts = path.split('/');
            if let (Some("games"), Some(folder)) = (parts.next(), parts.next()) {
                out.insert(join(&["games", folder]));
            }
        }
    }
    out
}

/// A version of the card made after `at`: a device uploaded to it since.
/// Versions are named by their ULID, which says when it was made.
fn uploaded_since(store: &dyn Store, record: &GameRecord, at: DateTime<Utc>) -> Result<bool> {
    for line in &record.lines {
        for dir in std::iter::once(&line.path).chain(&line.also) {
            for e in store.list(dir)? {
                let Some(id) = e.name.strip_suffix(".json").filter(|id| !e.is_dir && v2::is_snapshot_id(id)) else { continue };
                if ulid::Ulid::from_string(id).is_ok_and(|u| u.timestamp_ms() as i64 > at.timestamp_millis()) {
                    return Ok(true);
                }
            }
        }
    }
    Ok(false)
}

/// Every file under `dir`. Folders stay (a store deletes files): with no
/// `game.json` left in it, no list shows the game again.
fn remove_tree(store: &dyn Store, dir: &str) -> Result<()> {
    for e in store.list(dir)? {
        let path = join(&[dir, &e.name]);
        if e.is_dir {
            remove_tree(store, &path)?;
        } else {
            store.remove(&path)?;
        }
    }
    Ok(())
}
