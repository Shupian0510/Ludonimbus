//! What the user chose for the library's collections (「收藏夹」), the same on
//! every device: which show in the library, which are in Steam, and what the
//! one that holds the whole library is called there (docs/ui-design.md,
//! docs/steam-plugin.md).
//!
//! Which games are in a collection is on their cards ([`crate::shelf`]). The
//! choices about the collections themselves are one small file at the
//! cloud's root, [`FILE`]. Every device reads it with the cloud's game list
//! and now and then in the background ([`learn`]), so a new device starts
//! with them. Each entry says when it was chosen and the newest counts
//! ([`merge`]). A device writes the file only right after reading it, with
//! its own newer entries put in ([`exchange`]): two devices that change
//! different collections keep both changes, and an entry that another device
//! wrote over at the same moment is put back at the next look. A collection
//! without an entry shows in the library and is in Steam.
//!
//! This device's copy is kept with the cloud's game list
//! ([`savelib::Cached::collections`]). The choice about the library's own
//! collection in Steam is in the configuration as well
//! ([`SteamCollections`]): without a cloud it is only there.

use crate::cloud::store::Store;
use crate::cloud::v2::Access;
use crate::cloud::{self, Cloud};
use crate::config::{self, AppConfig, SteamCollections};
use crate::savelib::{self, Cached};
use crate::sync::Ctx;
use crate::{logger, shelf, tr};
use anyhow::{bail, Result};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use ts_rs::TS;

/// The file, at the cloud's root.
pub const FILE: &str = "collections.json";
/// The library's own collection in Steam, where a collection is named by its
/// id: this, ★ Favorites (`favorite`) or one of the user's (`col:<name>`).
pub const LIBRARY: &str = "library";
/// How many of its earlier names a collection keeps.
const NAMES_KEPT: usize = 5;
/// The longest name of the library's own collection.
const LIBRARY_NAME_MAX: usize = 64;

fn log(msg: impl AsRef<str>) {
    logger::log("collections", msg);
}

fn not(b: &bool) -> bool {
    !b
}

/// What the user chose for one collection.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Choice {
    /// What it is called. Only the library's own says; the others are listed
    /// by their names.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// Not in Steam: the plugins take it out there, or leave it as it is when
    /// other games are in it, and don't sync it.
    #[serde(skip_serializing_if = "not")]
    pub steam_off: bool,
    /// Not shown in the library.
    #[serde(skip_serializing_if = "not")]
    pub hidden: bool,
    /// There with no game in it, too: made empty, or emptied here.
    #[serde(skip_serializing_if = "not")]
    pub kept: bool,
    /// Deleted in Ludonimbus: no game is in it any more, and what is left of
    /// it in Steam (it had other games) isn't taken for a new one.
    #[serde(skip_serializing_if = "not")]
    pub gone: bool,
    /// What it was called before, the last one first: where Steam still has
    /// it under one of these, it is renamed there.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub was: Vec<String>,
    /// When this was chosen, and on which device (its name).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub by: String,
    /// What a later version wrote.
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}

/// The file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Choices {
    /// The collection in Steam that holds every game of the library.
    pub library: Choice,
    /// ★ Favorites.
    pub favorite: Choice,
    /// The user's collections, by name.
    pub collections: BTreeMap<String, Choice>,
    /// What a later version wrote.
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}

impl Choices {
    /// The user's collection `name` isn't synced with Steam.
    pub fn steam_off(&self, name: &str) -> bool {
        self.collections.get(name).is_some_and(|c| c.steam_off)
    }

    /// The user's collection `name` was deleted here.
    pub fn gone(&self, name: &str) -> bool {
        self.collections.get(name).is_some_and(|c| c.gone)
    }
}

/// Both together: of each entry the one chosen last, `a`'s when neither is
/// newer.
pub fn merge(a: &Choices, b: &Choices) -> Choices {
    let newer = |a: &Choice, b: &Choice| if b.at > a.at { b.clone() } else { a.clone() };
    let mut out = a.clone();
    out.library = newer(&a.library, &b.library);
    out.favorite = newer(&a.favorite, &b.favorite);
    for (name, theirs) in &b.collections {
        let one = a.collections.get(name).map_or_else(|| theirs.clone(), |mine| newer(mine, theirs));
        out.collections.insert(name.clone(), one);
    }
    for (k, v) in &b.extra {
        out.extra.entry(k.clone()).or_insert_with(|| v.clone());
    }
    out
}

/// Give each entry of `after` that isn't as it was in `before` its time and
/// device: later than the one it replaces, whatever the clocks say.
fn stamp(before: &Choices, after: &mut Choices, by: &str, now: DateTime<Utc>) {
    let none = Choice::default();
    let mark = |old: &Choice, new: &mut Choice| {
        if old != new {
            new.at = Some(old.at.map_or(now, |t| now.max(t + Duration::milliseconds(1))));
            new.by = by.to_string();
        }
    };
    mark(&before.library, &mut after.library);
    mark(&before.favorite, &mut after.favorite);
    for (name, c) in &mut after.collections {
        mark(before.collections.get(name).unwrap_or(&none), c);
    }
}

// ---------------------------------------------------------------------------
// The file and this device's copy

fn read(store: &dyn Store) -> Result<Choices> {
    let Some(bytes) = store.read(FILE)? else { return Ok(Choices::default()) };
    Ok(serde_json::from_slice(&bytes).unwrap_or_else(|e| {
        // Cut off or edited by hand: what the devices have goes there again.
        log(format!("{FILE} can't be read: {e}"));
        Choices::default()
    }))
}

fn write(store: &dyn Store, c: &Choices) -> Result<()> {
    store.write(FILE, &serde_json::to_vec_pretty(c)?)
}

/// The choice about the library's own collection as the configuration has
/// it. One made before 1.2.0, when every device had its own, is older than
/// any that says when it was made.
fn of_library(s: &SteamCollections) -> Choice {
    if *s == SteamCollections::default() {
        return Choice::default();
    }
    Choice { name: s.name.clone(), steam_off: !s.enabled, at: s.at.or(Some(DateTime::UNIX_EPOCH)), ..Choice::default() }
}

fn to_library(c: &Choice) -> SteamCollections {
    let name = if c.name.is_empty() { SteamCollections::default().name } else { c.name.clone() };
    SteamCollections { enabled: !c.steam_off, name, at: c.at }
}

/// The choices as this device has them (no request).
pub fn here(cfg: &AppConfig) -> Choices {
    Choices { library: of_library(&cfg.steam_collections), ..savelib::cached(cfg).collections.unwrap_or_default() }
}

/// Keep `c` on this device. A choice about the library's own collection made
/// here in the meantime stays.
fn remember(cfg: &AppConfig, c: &Choices) -> Result<()> {
    savelib::remember_collections(cfg, c)?;
    let now = to_library(&c.library);
    let takes = |s: &SteamCollections| now.at.is_some() && now.at >= s.at && now != *s;
    if takes(&config::load()?.steam_collections) {
        config::update(|c| {
            if takes(&c.steam_collections) {
                c.steam_collections = now.clone();
            }
            Ok(())
        })?;
    }
    Ok(())
}

/// Read the file, put this device's newer entries and then `what` into it,
/// write it when that isn't what it says, and keep it on this device. Only
/// where this build may write to the cloud; elsewhere nothing is written.
fn exchange(cfg: &AppConfig, cloud: &Cloud, what: impl FnOnce(&mut Choices)) -> Result<Choices> {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let writes = cloud.access()? == Access::ReadWrite;
    let theirs = read(cloud.files())?;
    let mine = Choices { library: of_library(&config::load()?.steam_collections), ..here(cfg) };
    let before = merge(&theirs, &mine);
    let mut after = before.clone();
    what(&mut after);
    stamp(&before, &mut after, &cfg.device.name, Utc::now());
    if writes && after != theirs {
        write(cloud.files(), &after)?;
    }
    remember(cfg, &after)?;
    Ok(after)
}

/// Look at what is chosen now: what other devices changed counts here from
/// then on, and what this device has that the file doesn't goes there.
pub fn look(cfg: &AppConfig, cloud: &Cloud) -> Result<Choices> {
    exchange(cfg, cloud, |_| {})
}

/// [`look`] for a device that has a cloud; without one there is nothing to
/// look at.
pub fn look_again(ctx: &Ctx) -> Result<()> {
    match ctx.cloud() {
        Ok(cloud) => look(&ctx.cfg, cloud).map(drop),
        Err(e) if cloud::is_not_configured(&e) => Ok(()),
        Err(e) => Err(e),
    }
}

/// Change the choices in the cloud.
fn change(ctx: &Ctx, what: impl FnOnce(&mut Choices)) -> Result<Choices> {
    let cloud = ctx.cloud()?;
    cloud.writable_at_once()?;
    exchange(&ctx.cfg, cloud, what)
}

/// Change the choice about the library's own collection in Steam: without
/// a cloud, or while it can't be reached, on this device, and in the cloud
/// at the next look.
fn change_library(ctx: &Ctx, what: impl Fn(&mut Choice)) -> Result<()> {
    let Err(e) = change(ctx, |c| what(&mut c.library)) else { return Ok(()) };
    if !cloud::is_not_configured(&e) {
        log(format!("the library's collection in Steam is set on this device only for now: {e:#}"));
    }
    change_library_here(what)
}

/// [`change_library`] on this device alone.
fn change_library_here(what: impl Fn(&mut Choice)) -> Result<()> {
    config::update(|cfg| {
        let before = Choices { library: of_library(&cfg.steam_collections), ..Choices::default() };
        let mut after = before.clone();
        what(&mut after.library);
        stamp(&before, &mut after, &cfg.device.name, Utc::now());
        cfg.steam_collections = to_library(&after.library);
        Ok(())
    })
}

/// How old this device's copy of the cloud's game list may get before the
/// background fetches all of it.
const LIST_FRESH_HOURS: i64 = 24;

/// Learn in the background what other devices chose and which games they put
/// into collections: the cards' tags and the choices, or the whole list
/// where this device has none or an old one (its window is never opened: a
/// Steam Deck in Game Mode). Whether anything changed.
pub fn learn(ctx: &Ctx) -> Result<bool> {
    let cloud = ctx.cloud()?;
    let copy = savelib::cached(&ctx.cfg);
    let library = config::load()?.steam_collections;
    if copy.fetched_at.is_none_or(|t| Utc::now() - t > Duration::hours(LIST_FRESH_HOURS)) {
        savelib::refresh(&ctx.cfg, cloud)?;
    } else {
        savelib::remember_all_tags(&ctx.cfg, cloud.record_tags()?, &copy.tags)?;
        look(&ctx.cfg, cloud)?;
    }
    let now = savelib::cached(&ctx.cfg);
    Ok(now.tags != copy.tags || now.collections != copy.collections || config::load()?.steam_collections != library)
}

/// Put the choices in the cloud `from` into the cloud `to`, each the one
/// made last ([`crate::cloud::migrate::copy_all`]).
pub fn copy(from: &dyn Store, to: &dyn Store) -> Result<()> {
    let (theirs, ours) = (read(to)?, read(from)?);
    let both = merge(&theirs, &ours);
    if both != theirs {
        write(to, &both)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Names

/// The tag of the user's collection `name`.
fn tag(name: &str) -> String {
    format!("{}{name}", shelf::COLLECTION)
}

/// Names as Steam compares them: `RPG` and `rpg` are one there.
fn fold(name: &str) -> String {
    name.trim().to_lowercase()
}

/// What the library's own collection in Steam is called or may be called: a
/// collection of that name is never one of the user's. Where it was turned
/// off on one device only (before 1.2.0), another device's was taken for
/// one, and every game of the library was put into it.
pub fn own_names(cfg: &AppConfig) -> Vec<String> {
    let mut out = vec![SteamCollections::default().name];
    if fold(&cfg.steam_collections.name) != fold(&out[0]) {
        out.push(cfg.steam_collections.name.clone());
    }
    out
}

/// Whether `name` is the library's own collection's ([`own_names`]).
pub fn is_own(cfg: &AppConfig, name: &str) -> bool {
    own_names(cfg).iter().any(|n| fold(n) == fold(name))
}

/// The user's collections: the ones a card says it is in, and the ones there
/// without a game. Games in 「最近删除」 don't count.
pub fn names(cfg: &AppConfig, copy: &Cached) -> BTreeSet<String> {
    let tagged = copy.tags.values().filter(|t| shelf::deleted_at(t).is_none()).flatten().filter_map(|t| t.strip_prefix(shelf::COLLECTION));
    let kept = copy.collections.iter().flat_map(|c| &c.collections).filter(|(_, c)| c.kept).map(|(n, _)| n.as_str());
    tagged.chain(kept).filter(|n| !is_own(cfg, n)).map(str::to_string).collect()
}

/// `name` can be a collection's: it isn't another one's (`except`: the one
/// being renamed) or the library's own.
fn check_free(cfg: &AppConfig, copy: &Cached, name: &str, except: Option<&str>) -> Result<()> {
    if !shelf::valid(&tag(name)) {
        bail!(tr!("收藏夹的名字要在 1 到 40 个字之间", "A collection's name has 1 to 40 characters"));
    }
    if is_own(cfg, name) {
        bail!(tr!(
            "「{name}」留给 Steam 里放整个游戏库的收藏夹，换个名字吧",
            "“{name}” is kept for the collection with your whole library in Steam. Pick another name"
        ));
    }
    if names(cfg, copy).iter().any(|n| fold(n) == fold(name) && Some(n.as_str()) != except) {
        bail!(taken(name));
    }
    Ok(())
}

fn taken(name: &str) -> String {
    tr!("已经有叫「{name}」的收藏夹了", "There is a collection called “{name}” already")
}

/// The name of the user's collection with the id `id`.
fn name_of(id: &str) -> Result<&str> {
    match id.strip_prefix(shelf::COLLECTION).filter(|_| shelf::valid(id)) {
        Some(name) => Ok(name),
        None => bail!("not a collection: {id:?}"),
    }
}

// ---------------------------------------------------------------------------
// What the library shows, and what the user does with it

/// One collection, as the library's menu and the settings show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CollectionView {
    /// What it is called (★ Favorites: empty, the interface names it).
    pub name: String,
    /// In Steam, wherever the Steam plugin runs.
    pub steam: bool,
    /// Not shown in the library.
    pub hidden: bool,
}

/// The library's collections and what is chosen for them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CollectionsView {
    /// The one in Steam that holds every game of the library.
    pub library: CollectionView,
    /// ★ Favorites.
    pub favorite: CollectionView,
    /// The user's own, also the ones with no game in them.
    pub list: Vec<CollectionView>,
}

/// The collections as this device knows them (no request).
pub fn view(cfg: &AppConfig, copy: &Cached) -> CollectionsView {
    let chosen = copy.collections.clone().unwrap_or_default();
    let one = |name: &str, c: Option<&Choice>| CollectionView {
        name: name.to_string(),
        steam: !c.is_some_and(|c| c.steam_off || c.gone),
        hidden: c.is_some_and(|c| c.hidden),
    };
    CollectionsView {
        library: CollectionView { name: cfg.steam_collections.name.clone(), steam: cfg.steam_collections.enabled, hidden: false },
        favorite: one("", Some(&chosen.favorite)),
        list: names(cfg, copy).iter().map(|n| one(n, chosen.collections.get(n))).collect(),
    }
}

/// Show the collection `id` in Steam, or in the library, or not (`None`:
/// as it is). Its games stay in it: shown again, it is as before.
pub fn show(ctx: &Ctx, id: &str, steam: Option<bool>, library: Option<bool>) -> Result<()> {
    let set = |c: &mut Choice| {
        if let Some(on) = steam {
            (c.steam_off, c.gone) = (!on, false);
        }
        if let Some(on) = library {
            c.hidden = !on;
        }
    };
    if id == LIBRARY {
        return change_library(ctx, set);
    }
    if id == shelf::FAVORITE {
        return change(ctx, |c| set(&mut c.favorite)).map(drop);
    }
    let name = name_of(id)?;
    change(ctx, |c| set(c.collections.entry(name.to_string()).or_default())).map(drop)
}

/// Make a collection with no game in it yet. One that was called the same
/// and is gone has no say in it.
pub fn create(ctx: &Ctx, name: &str) -> Result<()> {
    let name = name.trim();
    check_free(&ctx.cfg, &savelib::cached(&ctx.cfg), name, None)?;
    change(ctx, |c| {
        c.collections.insert(name.to_string(), Choice { kept: true, ..Choice::default() });
    })
    .map(drop)
}

/// Rename the collection `id`: on every card, with what was chosen for it;
/// the plugins rename it in Steam.
pub fn rename(ctx: &Ctx, id: &str, to: &str) -> Result<()> {
    let to = to.trim();
    let copy = savelib::cached(&ctx.cfg);
    if id == LIBRARY {
        if to.is_empty() || to.chars().count() > LIBRARY_NAME_MAX || to.chars().any(char::is_control) {
            bail!(tr!("收藏夹的名字要在 1 到 {} 个字之间", "A collection's name has 1 to {} characters", LIBRARY_NAME_MAX));
        }
        if names(&ctx.cfg, &copy).iter().any(|n| fold(n) == fold(to)) {
            bail!(taken(to));
        }
        return change_library(ctx, |c| c.name = to.to_string());
    }
    let from = name_of(id)?;
    if from == to {
        return Ok(());
    }
    // Renamed halfway before (the cloud went away): the rest of it.
    let halfway = copy.collections.as_ref().and_then(|c| c.collections.get(to)).is_some_and(|c| c.was.iter().any(|w| w == from));
    if !halfway {
        check_free(&ctx.cfg, &copy, to, Some(from))?;
    }
    rename_to(ctx, from, to, false)
}

/// What [`rename`] does, also for one renamed in Steam (`merges`: into one
/// that is there already, whose choices stay).
pub(crate) fn rename_to(ctx: &Ctx, from: &str, to: &str, merges: bool) -> Result<()> {
    change(ctx, |c| moved(c, from, to, merges))?;
    shelf::retag(ctx, &tag(from), Some(&tag(to)))?;
    Ok(())
}

/// What was chosen for `from` is `to`'s. `from` keeps it too for as long as
/// cards still say it, but isn't there without them.
fn moved(c: &mut Choices, from: &str, to: &str, merges: bool) {
    let old = c.collections.get(from).cloned().unwrap_or_default();
    let target = c.collections.get(to).cloned().unwrap_or_default();
    if target.was.iter().any(|w| w == from) {
        // Another device did it: what was chosen since stays.
        return;
    }
    let mut now = if merges { target } else { old.clone() };
    now.was = std::iter::once(from.to_string()).chain(now.was).chain(old.was.clone()).filter(|n| n != to).collect();
    let mut seen = BTreeSet::new();
    now.was.retain(|n| seen.insert(n.clone()));
    now.was.truncate(NAMES_KEPT);
    c.collections.insert(to.to_string(), now);
    if c.collections.contains_key(from) {
        c.collections.insert(from.to_string(), Choice { kept: false, was: Vec::new(), ..old });
    }
}

/// Delete the collection `id`: it comes off every card, and the plugins take
/// it out of Steam. One in Steam with other games in it stays there as it is,
/// and isn't taken for a new one. The games themselves stay.
pub fn delete(ctx: &Ctx, id: &str) -> Result<()> {
    let name = name_of(id)?;
    change(ctx, |c| {
        let was = c.collections.get(name).map(|c| c.was.clone()).unwrap_or_default();
        c.collections.insert(name.to_string(), Choice { gone: true, was, ..Choice::default() });
    })?;
    shelf::retag(ctx, id, None)?;
    Ok(())
}

/// Put the games `keys` on a shelf, or take them off ([`shelf::set`]). Into
/// a collection that isn't there (any more): a new one, whatever was chosen
/// for one called the same before. Its last game taken out: it stays, empty,
/// until it is deleted.
pub fn shelve(ctx: &Ctx, keys: &[String], tag: &str, on: bool) -> Result<()> {
    let Some(name) = tag.strip_prefix(shelf::COLLECTION) else {
        shelf::set(ctx, keys, tag, on)?;
        return Ok(());
    };
    if on {
        let copy = savelib::cached(&ctx.cfg);
        if !names(&ctx.cfg, &copy).contains(name) {
            check_free(&ctx.cfg, &copy, name, None)?;
            let chosen = copy.collections.as_ref().and_then(|c| c.collections.get(name));
            if chosen.is_some_and(|c| c.steam_off || c.hidden || c.gone) {
                anew(ctx, &BTreeSet::from([name.to_string()]))?;
            }
        }
        shelf::set(ctx, keys, tag, true)?;
        return Ok(());
    }
    shelf::set(ctx, keys, tag, false)?;
    let empty = !names(&ctx.cfg, &savelib::cached(&ctx.cfg)).contains(name);
    if empty && !is_own(&ctx.cfg, name) {
        // The games are out of it, whether this works or not.
        if let Err(e) = change(ctx, |c| c.collections.entry(name.to_string()).or_default().kept = true) {
            log(format!("keeping the empty collection {name:?} failed: {e:#}"));
        }
    }
    Ok(())
}

/// Nothing is chosen for these collections any more: they were gone, and
/// new ones are called the same.
pub(crate) fn anew(ctx: &Ctx, names: &BTreeSet<String>) -> Result<()> {
    change(ctx, |c| {
        for name in names {
            c.collections.insert(name.clone(), Choice::default());
        }
    })
    .map(drop)
}

/// These collections were deleted in Steam: they go here too once no game is
/// in them.
pub(crate) fn not_kept(ctx: &Ctx, names: &BTreeSet<String>) -> Result<()> {
    change(ctx, |c| {
        for name in names {
            if let Some(c) = c.collections.get_mut(name) {
                c.kept = false;
            }
        }
    })
    .map(drop)
}

/// The library's own collection has another name, or is gone, in Steam.
/// `reached`: the cloud was, a moment ago (the plugin waits for this).
pub(crate) fn library_in_steam(ctx: &Ctx, name: Option<&str>, deleted: bool, reached: bool) -> Result<()> {
    let what = |c: &mut Choice| {
        if let Some(n) = name {
            c.name = n.to_string();
        }
        c.steam_off |= deleted;
    };
    if reached {
        change_library(ctx, what)
    } else {
        change_library_here(what)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(secs: i64) -> Option<DateTime<Utc>> {
        DateTime::from_timestamp(secs, 0)
    }

    fn choices(list: &[(&str, Choice)]) -> Choices {
        Choices { collections: list.iter().map(|(n, c)| (n.to_string(), c.clone())).collect(), ..Choices::default() }
    }

    #[test]
    fn the_newest_choice_for_each_collection_counts() {
        let off = |t| Choice { steam_off: true, at: at(t), ..Choice::default() };
        let on = |t| Choice { at: at(t), ..Choice::default() };
        let a = choices(&[("RPG", off(10)), ("N64", on(30)), ("A", off(1))]);
        let b = choices(&[("RPG", on(20)), ("N64", off(5)), ("B", off(1))]);
        let m = merge(&a, &b);
        assert_eq!(m.collections["RPG"], on(20));
        assert_eq!(m.collections["N64"], on(30));
        assert_eq!(m.collections.len(), 4, "each one's own stay");
        // The same whichever way round, and again.
        assert_eq!(merge(&b, &a), m);
        assert_eq!(merge(&m, &a), m);
        // Nothing chosen never beats something that was.
        assert!(merge(&Choices::default(), &Choices { library: off(0), ..Choices::default() }).library.steam_off);
    }

    #[test]
    fn a_change_is_later_than_what_it_replaces() {
        let before = choices(&[("RPG", Choice { steam_off: true, at: at(1_000), by: "Deck".into(), ..Choice::default() }), ("N64", Choice::default())]);
        let mut after = before.clone();
        after.collections.get_mut("RPG").unwrap().steam_off = false;
        // This device's clock is behind the other's.
        stamp(&before, &mut after, "Desk", at(500).unwrap());
        let rpg = &after.collections["RPG"];
        assert!(rpg.at > at(1_000));
        assert_eq!(rpg.by, "Desk");
        assert_eq!(after.collections["N64"], Choice::default(), "only what changed");
        assert_eq!(merge(&before, &after).collections["RPG"], *rpg);
    }

    #[test]
    fn a_renamed_collection_keeps_what_was_chosen() {
        let mut c = choices(&[("RPG", Choice { hidden: true, kept: true, was: vec!["角色扮演".into()], at: at(5), ..Choice::default() })]);
        moved(&mut c, "RPG", "动作", false);
        let now = &c.collections["动作"];
        assert!(now.hidden && now.kept);
        assert_eq!(now.was, ["RPG", "角色扮演"]);
        // Still said by a card while the others are being written; not there without one.
        assert!(c.collections["RPG"].hidden && !c.collections["RPG"].kept);
        // Another device hears of it and renames too: what was chosen since stays.
        c.collections.get_mut("动作").unwrap().hidden = false;
        moved(&mut c, "RPG", "动作", false);
        assert!(!c.collections["动作"].hidden);
        // Back to its first name.
        moved(&mut c, "动作", "RPG", false);
        assert_eq!(c.collections["RPG"].was, ["动作", "角色扮演"]);
        // Nothing chosen: nothing left behind under the old name.
        let mut c = Choices::default();
        moved(&mut c, "A", "B", false);
        assert_eq!(c.collections.keys().collect::<Vec<_>>(), ["B"]);
    }

    #[test]
    fn the_librarys_own_name_is_never_one_of_the_users() {
        let mut cfg = AppConfig::default();
        cfg.steam_collections.name = "My Games".into();
        assert!(is_own(&cfg, "ludonimbus") && is_own(&cfg, "my games") && !is_own(&cfg, "RPG"));
        let tags = |t: &[&str]| t.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let copy = Cached {
            tags: BTreeMap::from([
                ("hades".to_string(), tags(&["col:Ludonimbus", "col:RPG", "favorite"])),
                ("old".to_string(), tags(&["col:Trash", "del:2026-11-30T21:00:00Z"])),
            ]),
            collections: Some(choices(&[
                ("Empty", Choice { kept: true, steam_off: true, ..Choice::default() }),
                ("Deleted", Choice { gone: true, ..Choice::default() }),
            ])),
            ..Cached::default()
        };
        assert_eq!(names(&cfg, &copy).into_iter().collect::<Vec<_>>(), ["Empty", "RPG"]);
        let v = view(&cfg, &copy);
        assert_eq!((v.library.name.as_str(), v.library.steam), ("My Games", true));
        assert_eq!(v.list[0], CollectionView { name: "Empty".into(), steam: false, hidden: false });
        assert_eq!(v.list[1], CollectionView { name: "RPG".into(), steam: true, hidden: false });
        // Names that can't be taken: the library's, another one's in any case, none at all.
        for (name, except, ok) in [
            ("LUDONIMBUS", None, false),
            ("My games", None, false),
            ("rpg", None, false),
            ("rpg", Some("RPG"), true),
            ("", None, false),
            ("Deleted", None, true),
            ("Trash", None, true),
        ] {
            assert_eq!(check_free(&cfg, &copy, name, except).is_ok(), ok, "{name:?} {except:?}");
        }
    }

    #[test]
    fn a_choice_from_before_it_was_shared_is_the_oldest() {
        assert_eq!(of_library(&SteamCollections::default()), Choice::default());
        let mine = SteamCollections { enabled: false, ..SteamCollections::default() };
        let c = Choices { library: of_library(&mine), ..Choices::default() };
        // The cloud has none: this one goes there. Any other with a time counts before it.
        assert!(merge(&Choices::default(), &c).library.steam_off);
        let theirs = Choices { library: Choice { name: "Games".into(), at: at(1), ..Choice::default() }, ..Choices::default() };
        assert_eq!(to_library(&merge(&theirs, &c).library), SteamCollections { enabled: true, name: "Games".into(), at: at(1) });
    }

    #[test]
    fn a_later_versions_entries_stay() {
        let text = r#"{"library":{"steamOff":true,"at":"2026-12-12T00:00:00Z","color":"blue"},"order":["RPG"]}"#;
        let c: Choices = serde_json::from_str(text).unwrap();
        let again = serde_json::to_value(merge(&Choices::default(), &c)).unwrap();
        assert_eq!(again["library"]["color"], "blue");
        assert_eq!(again["order"][0], "RPG");
        assert_eq!(serde_json::to_string(&Choice::default()).unwrap(), "{}", "nothing chosen says nothing");
    }
}
