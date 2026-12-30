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
//!
//! One game can have two cards, one of them deleted, and become one later.
//! It is deleted only when both were ([`library::deletions`]), 30 days after
//! the later day.

use crate::cloud::library;
use crate::cloud::store::{join, Store};
use crate::cloud::v2::{self, Access, GameRecord};
use crate::cloud::TRASH_DAYS;
use crate::sync::Ctx;
use crate::{savelib, shelf, tr};
use anyhow::{bail, Result};
use chrono::{DateTime, Duration, Utc};
use std::collections::{BTreeMap, BTreeSet};

/// What [`purge`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purged {
    /// Gone for good (or gone already).
    Gone,
    /// A device uploaded to it after it was deleted: it is back in the
    /// library, nothing was deleted.
    Back,
    /// It isn't deleted (put back meanwhile, or the same game as one in
    /// use): nothing to do.
    NotDeleted,
}

/// Delete the games `keys` (games only the cloud has) into 「最近删除」.
/// Refused for a game this device manages: 「不再管理」 comes first. A card is
/// deleted with every game on it, so it is refused too while the library
/// shows one of them that isn't among `keys`.
pub fn delete(ctx: &Ctx, keys: &[String], now: DateTime<Utc>) -> Result<()> {
    let cloud = ctx.cloud()?;
    cloud.writable_at_once()?;
    cloud.forget_records();
    // The cards, and which one each game is on.
    let mut cards: BTreeMap<String, GameRecord> = BTreeMap::new();
    let mut on: BTreeMap<String, String> = BTreeMap::new();
    for key in keys {
        if let Some(card) = cloud.card(key)? {
            on.insert(shelf::record_of(&ctx.cfg, key), card.id.clone());
            cards.insert(card.id.clone(), card);
        }
    }
    if cards.is_empty() {
        return Err(shelf::no_card());
    }
    let on_them = |key: &str| Ok::<bool, anyhow::Error>(cloud.card(key)?.is_some_and(|card| cards.contains_key(&card.id)));
    for g in &ctx.cfg.games {
        if on_them(&g.key)? {
            bail!(tr!(
                "「{}」在这台电脑上由 Ludonimbus 管理：先「不再管理」，再删除",
                "{} is managed on this PC: stop managing it first, then delete it",
                g.name
            ));
        }
    }
    let copy = savelib::cached(&ctx.cfg);
    let shown = |key: &str| shelf::deleted_at(&shelf::of(&ctx.cfg, &copy.tags, key)).is_none();
    for g in copy.games.iter().filter(|g| !keys.contains(&g.key) && shown(&g.key)) {
        if on_them(&g.key)? {
            bail!(tr!(
                "「{}」和要删除的游戏在云端是同一张卡片：两个都选上才能删除",
                "{} and the game you are deleting are one card in the cloud: select both to delete them",
                g.name
            ));
        }
    }

    // What became part of a card is deleted with it and says so itself: then
    // no clock has a say in whether that was before ([`library::deletions`]).
    // Each gets a moment of its own: two that become one card later are known
    // to have been deleted both.
    let library = cloud.library()?;
    let parts = cards.values().flat_map(|card| library::merged_in(&library.records, card));
    let mut tags: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (n, record) in parts.chain(cards.values()).enumerate() {
        let mut record = record.clone();
        shelf::undelete(&mut record.tags);
        record.tags.push(shelf::deleted_tag(now + Duration::milliseconds(n as i64)));
        // The very card the user saw: should it become part of another at
        // this moment, only it is deleted.
        let saved = library::save(cloud.files(), &record, cloud.device_id(), Utc::now())?;
        tags.insert(saved.id, saved.tags);
    }
    cloud.forget_records();
    on.extend(cards.keys().map(|id| (id.clone(), id.clone())));
    savelib::remember_tags(&ctx.cfg, &on.into_iter().map(|(id, card)| (id, tags[&card].clone())).collect());
    Ok(())
}

/// Put the games `keys` back from 「最近删除」.
pub fn restore(ctx: &Ctx, keys: &[String]) -> Result<()> {
    shelf::clear(ctx, keys, shelf::DELETED)?;
    Ok(())
}

/// Delete the game `key` for good: the files in its folders (those no other
/// card reads), then the records merged into it, then its own. Whether it is
/// deleted is looked at again first, with every card that became part of it.
/// A version newer than the deletion means a device still has the game: the
/// card is put back instead ([`Purged::Back`]).
pub fn purge(ctx: &Ctx, key: &str) -> Result<Purged> {
    let cloud = ctx.cloud()?;
    if cloud.access()? != Access::ReadWrite {
        bail!(tr!("云端还是旧版本的格式，升级完成后才能删除游戏", "The cloud still has the older layout; games can be deleted once it is upgraded"));
    }
    let store = cloud.files();
    cloud.forget_records();
    let Some(record) = shelf::current(cloud, &shelf::record_of(&ctx.cfg, key))? else {
        savelib::forget_games(&ctx.cfg, &[key.to_string()]);
        return Ok(Purged::Gone);
    };
    let all = cloud.library()?;
    let days = library::deletions(&all.records, &record);
    let Some(at) = days.iter().map(|(_, at)| *at).max() else { return Ok(Purged::NotDeleted) };
    // A card that became part of this one may say that the game is in use.
    if let Some(id) = record.folders.iter().find(|id| all.is_unreadable(id)) {
        bail!(tr!("云端的游戏记录 {id} 读不懂", "Can't understand the game record {id} in the cloud"));
    }
    if uploaded_since(store, &days)? {
        shelf::clear(ctx, std::slice::from_ref(&record.id), shelf::DELETED)?;
        crate::logger::log("app", format!("{}: uploaded to after it was deleted, put back instead of purged", record.id));
        return Ok(Purged::Back);
    }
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
    for merged in library::merged_in(&all.records, &record) {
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

/// A version made after its card was deleted: a device uploaded to it since.
/// `days` are those of the card and of the ones that became part of it
/// ([`library::deletions`]); the folder of a line counts from the day of the
/// one it came with. Versions are named by their ULID, which says when it was
/// made.
fn uploaded_since(store: &dyn Store, days: &[(&GameRecord, DateTime<Utc>)]) -> Result<bool> {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    // What became part of a card comes after it, and its lines are on both.
    for (record, at) in days.iter().rev() {
        for dir in record.lines.iter().flat_map(|line| std::iter::once(&line.path).chain(&line.also)) {
            if !seen.insert(dir) {
                continue;
            }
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
