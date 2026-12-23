//! Reading and writing the folder of one save line
//! (docs/archive/plan-v2.md, sections 3.4, 3.7 and 3.8).
//!
//! The folder holds one manifest per snapshot (`<id>.json`), a pin file for
//! each snapshot the user keeps (`<id>.pin.json`), a mark for each snapshot
//! found missing a pack (`<id>.incomplete.json`) and `index.json`. What
//! exists is decided by the folder listing alone; the index and the local
//! [`LineCache`] only save requests:
//!
//! | situation | requests |
//! |---|---|
//! | nothing new since the last read | 1 list |
//! | new snapshots, index up to date | 1 list + 1 read |
//! | a device that has never seen the line | 1 list + 1 read |
//! | index missing, damaged or behind | 1 list + 1 read per snapshot the index lacks |
//!
//! A line can live in several folders ([`load_all`]): the one it is written
//! to, plus folders that are only read (the 0.6 folder from before the
//! migration, a line that was merged into this one). Each of those costs one
//! more listing.

use super::decide::Base;
use super::store::Store;
use super::v2::{self, IndexEntry, LineIndex, Manifest, Mark, MarkRef, Pin, PinRef};
use crate::vv::{self, Vv};
use anyhow::Result;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// What a device remembers about a line between reads.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineCache {
    /// Tag of the `index.json` read last.
    #[serde(default)]
    pub index_tag: String,
    /// The same for the indexes of folders that are only read, by folder.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub also_index_tags: BTreeMap<String, String>,
    #[serde(default)]
    pub snapshots: BTreeMap<String, IndexEntry>,
    /// Versions that left the line (cleaned up, deleted) which one still in
    /// it went on from, that doesn't say itself what it knows
    /// ([`LineView::known`]): the way back goes over them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub gone: BTreeMap<String, IndexEntry>,
}

impl LineCache {
    /// Remember a snapshot this device just wrote, so that reading the line
    /// again doesn't fetch it.
    pub fn insert(&mut self, manifest: &Manifest) {
        self.snapshots.insert(manifest.id.clone(), manifest.summary());
    }
}

/// A save line as it is in the cloud right now.
#[derive(Debug, Clone, Default)]
pub struct LineView {
    /// Every snapshot, oldest first. Snapshots of the 0.6 layout carry the
    /// vector [`legacy_vv`] gives them (they have none in the cloud).
    pub snapshots: Vec<IndexEntry>,
    /// Positions in `snapshots` of the versions nothing else contains: one
    /// normally, several when the line has forked, none when it is empty.
    pub heads: Vec<usize>,
    /// The index in the cloud didn't cover the listing; write a new one.
    pub needs_index: bool,
    /// Manifests that exist but can't be understood.
    pub unreadable: Vec<String>,
    /// For each of `snapshots`, which of the folders given to [`load_all`]
    /// holds its manifest (always 0 for a line in one folder).
    pub places: Vec<usize>,
    /// Versions that aren't among `snapshots` (any more) and that others
    /// went on from: the ones that left the line ([`LineCache::gone`]), and
    /// those left out of this look at it.
    pub gone: BTreeMap<String, IndexEntry>,
}

/// The platform of a game Steam installed ([`crate::sync::platform`]): the
/// only one whose saves Steam Cloud may keep.
pub(super) const STEAM: &str = "pc:steam";

/// What a version went on from ([`LineView::way`]).
#[derive(Default)]
struct Way<'a> {
    ids: Vec<&'a str>,
    /// What the ones that say it know.
    known: Vv,
    /// Devices one of whose versions among them doesn't go on from all its
    /// device made before, or can't say so.
    broken: BTreeSet<&'a str>,
}

impl LineView {
    /// The newest version; `None` when the line is empty or has forked.
    pub fn head(&self) -> Option<&IndexEntry> {
        match self.heads.as_slice() {
            [i] => self.snapshots.get(*i),
            _ => None,
        }
    }

    pub fn head_entries(&self) -> impl Iterator<Item = &IndexEntry> + '_ {
        self.heads.iter().filter_map(|&i| self.snapshots.get(i))
    }

    pub fn is_forked(&self) -> bool {
        self.heads.len() > 1
    }

    pub fn get(&self, id: &str) -> Option<&IndexEntry> {
        self.snapshots.iter().find(|s| s.id == id)
    }

    /// Which folder (its position in the list given to [`load_all`]) holds
    /// the manifest of `id`.
    pub fn place(&self, id: &str) -> Option<usize> {
        let i = self.snapshots.iter().position(|s| s.id == id)?;
        self.places.get(i).copied()
    }

    /// The line as decisions see it: without the snapshots marked as
    /// missing a pack ([`v2::Mark`]). Such a snapshot is no newest version
    /// and nothing to pull while it is marked; the heads are worked out
    /// from the rest (docs/archive/plan-v2.md, section 5.1).
    pub fn usable(&self) -> LineView {
        if !self.snapshots.iter().any(IndexEntry::is_unusable) {
            return self.clone();
        }
        let (snapshots, places): (Vec<IndexEntry>, Vec<usize>) =
            self.snapshots.iter().cloned().zip(self.places.iter().copied().chain(std::iter::repeat(0))).filter(|(s, _)| !s.is_unusable()).unzip();
        let heads = heads_of(&snapshots);
        let mut gone = self.gone.clone();
        gone.extend(self.snapshots.iter().filter(|s| s.is_unusable()).map(|s| (s.id.clone(), s.clone())));
        LineView { snapshots, heads, needs_index: self.needs_index, unreadable: self.unreadable.clone(), places, gone }
    }

    /// The line without the version at `at`: what it was built on is the
    /// newest again.
    pub fn without(&self, at: usize) -> LineView {
        let mut v = self.clone();
        let left = v.snapshots.remove(at);
        if at < v.places.len() {
            v.places.remove(at);
        }
        v.heads = heads_of(&v.snapshots);
        v.gone.insert(left.id.clone(), left);
        v
    }

    /// The versions `id` went on from, one after the other (`id` first), and
    /// what those that say it know ([`Manifest::knows`]).
    ///
    /// Versions made before 1.1.2 say only which one they went on from
    /// (`parent`), and `vv` of theirs isn't believed: a Steam game whose
    /// saves Steam Cloud keeps was uploaded on top of every newest version,
    /// whether its saves had that progress or not. Two things aren't known
    /// of them:
    ///
    /// - A version of a Steam game may name another device's only because that
    ///   was the newest one then, and its device had none of its own to name:
    ///   its first one on the line, or the first after it lost its record
    ///   (it has made others since that the named one doesn't have).
    /// - A version on the way may have left the line (cleaned up, as every
    ///   upload made while playing is after the session). The way then goes on
    ///   at the version its device made before, when `vv` has nothing new of
    ///   any other device since that one: the saves only went on here. With
    ///   something new it ends: whether that was taken or only counted in
    ///   (by a device Steam Cloud keeps, or in a question that didn't show
    ///   it) nobody can look up any more.
    ///
    /// A version that says what it knows means it: where that lacks earlier
    /// ones of its own device, or no version is named that it went on from,
    /// those aren't in it as far as anyone can tell.
    fn way(&self, id: &str) -> Way<'_> {
        let mut out = Way::default();
        let mut at = self.entry(id);
        while let Some(s) = at.filter(|s| !out.ids.contains(&s.id.as_str())) {
            out.ids.push(s.id.as_str());
            if s.is_legacy() {
                // 0.6 went by time alone: each has all before it.
                if !s.foreign {
                    out.known.join(&s.vv);
                }
                break;
            }
            let (own, n) = s.own();
            // Another version's save lies on the way, and says nothing about
            // what these saves have.
            if let Some(knows) = s.knows.as_ref().filter(|_| !s.foreign) {
                out.known.join(knows);
            }
            if s.knows.as_ref().map_or(s.parent.is_none(), |k| k.get(own) < n) {
                out.broken.insert(own);
            }
            let Some(parent) = s.parent.as_deref() else { break };
            at = self.entry(parent);
            // A restored one says truly what it is a copy of.
            let steam = s.platform == STEAM && s.trigger != "restore";
            if s.knows.is_none() {
                let unproven = at.map_or(n <= 1, |p| p.device_id != s.device_id && (p.vv.get(own) == 0 || p.vv.get(own) + 1 < n));
                if steam && unproven {
                    break;
                }
            }
            if at.is_none() {
                out.ids.push(parent);
                if s.knows.is_none() {
                    let before = made_before(s, self.snapshots.iter().chain(self.gone.values()));
                    if s.vv.iter().any(|(d, n)| d != own && n > before.map_or(0, |b| b.vv.get(d))) {
                        break;
                    }
                    at = before;
                }
            }
        }
        out
    }

    /// `id`, in the line or gone from it.
    fn entry(&self, id: &str) -> Option<&IndexEntry> {
        self.get(id).or_else(|| self.gone.get(id))
    }

    /// What is really in version `id`, or was passed over for it by a user
    /// who saw both ([`Manifest::knows`]). `vv` says at least as much, and
    /// for some versions made before 1.1.2 more than is true.
    ///
    /// What another version of the game left on this line is in none of them
    /// ([`IndexEntry::foreign`]): a device before 1.1.2 put its saves on top of
    /// those without having taken them, or when it was asked about saves that
    /// weren't its own.
    pub fn known(&self, id: &str) -> Vv {
        self.known_in([id])
    }

    /// [`Self::known`] for saves that have all of `ids` in them, or that the
    /// user picked over them. A count says of each device "its versions up to
    /// this one", so it goes up to the first one that isn't among those `ids`
    /// went on from ([`Self::way`]). One that is gone counts as among them,
    /// except where a version of its device says that it doesn't go on from
    /// all before it.
    pub fn known_in<'a>(&'a self, ids: impl IntoIterator<Item = &'a str>) -> Vv {
        let mut all = Way::default();
        for id in ids {
            let way = self.way(id);
            all.ids.extend(way.ids);
            all.known.join(&way.known);
            all.broken.extend(way.broken);
        }
        let Way { ids, mut known, broken } = all;
        let line = self.snapshots.iter().chain(self.gone.values()).filter(|s| !s.is_side());
        let mut each: Vec<((&str, u64), bool)> = line.map(|s| (s.own(), !s.foreign && ids.contains(&s.id.as_str()))).collect();
        each.sort();
        let mut missing: BTreeSet<&str> = BTreeSet::new();
        for ((device, n), among) in each {
            if n <= known.get(device) || missing.contains(device) {
                continue;
            }
            match among && (n == known.get(device) + 1 || !broken.contains(device)) {
                true => known.raise(device, n),
                false => _ = missing.insert(device),
            }
        }
        known
    }

    /// Whether version `id` has what the saves at `base` went on from in it,
    /// or a user passed that over for it: only then may it replace them
    /// without a question.
    ///
    /// The same saves can be in the line under several names: a version made
    /// current again is a copy of an older one, made to take the place of
    /// others. `id` has them too when it has one of the other copies, and
    /// nothing that `base` was made to take the place of (all of its `vv`:
    /// what it is known to have passed over may be less).
    pub fn has(&self, id: &str, base: &Base) -> bool {
        let ids = self.way(id).ids;
        if ids.contains(&base.id.as_str()) {
            return true;
        }
        let known = self.known(id);
        let at = self.entry(&base.id);
        let covered = match (at, base.by.is_empty()) {
            (Some(s), _) => known.get(s.own().0) >= s.own().1,
            (None, false) => known.get(&base.by) >= base.vv.get(&base.by),
            // Nothing is known of it but its vector (none at all in a state
            // written by 0.6: then the cloud moved on, as 0.6 decides).
            (None, true) => known.contains(&base.vv),
        };
        if covered {
            return true;
        }
        let of_base = at.map_or(&base.vv, |s| &s.vv);
        self.snapshots.iter().filter(|s| !s.is_side() && s.id != base.id && s.content_hash == base.content_hash).any(|s| {
            let (own, n) = s.own();
            if !ids.contains(&s.id.as_str()) && known.get(own) < n {
                return false;
            }
            let (of_copy, known_copy) = (self.way(&s.id).ids, self.known(&s.id));
            let mut more = ids.iter().filter(|x| !of_copy.contains(x)).filter_map(|x| self.entry(x)).map(IndexEntry::own);
            !more.any(|(d, n)| of_base.get(d) >= n) && !of_base.iter().any(|(d, n)| n.min(known.get(d)) > known_copy.get(d))
        })
    }

    /// The newest version is marked as missing a pack (the last one when
    /// the line has forked).
    pub fn newest_is_incomplete(&self) -> bool {
        self.head_entries().last().is_some_and(IndexEntry::is_incomplete)
    }
}

/// The positions of the versions nothing else contains among `snapshots`,
/// leaving out those on the side.
///
/// One that says it went on from another and from all that one counts
/// ([`Manifest::knows`]) is newer than it, whatever its own vector says: saves
/// that come from another line don't count in here what they went on from
/// there, so that a device before 1.1.2 asks before it takes them.
pub fn heads_of(snapshots: &[IndexEntry]) -> Vec<usize> {
    let main: Vec<(usize, &IndexEntry)> = snapshots.iter().enumerate().filter(|(_, s)| !s.is_side()).collect();
    let heads: Vec<(usize, &IndexEntry)> = vv::heads(&main, |(_, s)| &s.vv).into_iter().map(|k| main[k]).collect();
    let has = |b: &IndexEntry, a: &IndexEntry| b.knows.as_ref().is_some_and(|k| k.contains(&a.vv));
    let newer = |b: &IndexEntry, a: &IndexEntry| a.id != b.id && has(b, a) && !has(a, b);
    heads.iter().filter(|(_, a)| !heads.iter().any(|(_, b)| newer(b, a))).map(|(at, _)| *at).collect()
}

/// The vector a snapshot of the 0.6 layout in the folder `dir` counts as
/// having (it has none in the cloud):
/// `{legacy:<game key>: <when it was made, in milliseconds>}`.
///
/// That is the order 0.6 itself goes by, so the newest of a folder stays
/// the newest. And it is a number that never changes: a place in the list
/// would move when 0.6 cleans up an older snapshot, and what a device still
/// on 0.6 uploads afterwards could then get a number a newer version
/// already "contains" without ever having seen it.
///
/// Each folder counts for itself ([`vv::legacy_device`]): the snapshots of
/// two folders of 0.6 were never one history, so in a line that reads both
/// neither folder's newest contains the other's.
pub fn legacy_vv(dir: &str, created_at: DateTime<Utc>) -> Vv {
    let folder = v2::legacy_key(dir).unwrap_or(dir);
    Vv::legacy(folder, u64::try_from(created_at.timestamp_millis()).unwrap_or(0).max(1))
}

/// Read the line in `dir`, using and updating `cache`.
pub fn load(store: &dyn Store, dir: &str, cache: &mut LineCache) -> Result<LineView> {
    load_all(store, &[dir], cache)
}

/// The pins or the marks of a line's folders, by snapshot id: the tag each
/// file has in the listing, and the folder it is in.
type Files = BTreeMap<String, (String, usize)>;

/// Take what an index knows about the snapshots that exist.
fn merge_index(cache: &mut LineCache, index: LineIndex, ids: &BTreeMap<String, usize>, pins: &Files, marks: &Files) {
    for mut entry in index.snapshots {
        if !ids.contains_key(&entry.id) {
            // Cleaned up since the index was written.
            cache.gone.entry(entry.id.clone()).or_insert(entry);
            continue;
        }
        if entry.pin.as_ref().map(|p| &p.tag) != pins.get(&entry.id).map(|(tag, _)| tag) {
            entry.pin = None;
        }
        if entry.incomplete.as_ref().map(|m| &m.tag) != marks.get(&entry.id).map(|(tag, _)| tag) {
            entry.incomplete = None;
        }
        match cache.snapshots.get_mut(&entry.id) {
            Some(known) => {
                if known.pin.is_none() {
                    known.pin = entry.pin;
                }
                if known.incomplete.is_none() {
                    known.incomplete = entry.incomplete;
                }
            }
            None => {
                cache.snapshots.insert(entry.id.clone(), entry);
            }
        }
    }
}

/// Read a line that lives in several folders. `dirs[0]` is the one the line
/// is written to (new manifests, pins, the index that covers everything);
/// the others are only read. A snapshot found in two folders counts where it
/// comes first.
pub fn load_all(store: &dyn Store, dirs: &[&str], cache: &mut LineCache) -> Result<LineView> {
    // What exists: the listings, nothing else.
    let mut ids: BTreeMap<String, usize> = BTreeMap::new();
    let mut pins: Files = BTreeMap::new();
    let mut marks: Files = BTreeMap::new();
    let mut index_tags: Vec<Option<String>> = Vec::with_capacity(dirs.len());
    for (place, dir) in dirs.iter().enumerate() {
        let mut index_tag = None;
        for e in store.list(dir)? {
            if e.is_dir {
                continue;
            }
            if e.name == v2::INDEX_FILE {
                index_tag = Some(e.tag);
            } else if let Some(id) = e.name.strip_suffix(v2::PIN_SUFFIX) {
                if v2::is_snapshot_id(id) {
                    pins.entry(id.to_string()).or_insert((e.tag, place));
                }
            } else if let Some(id) = e.name.strip_suffix(v2::MARK_SUFFIX) {
                if v2::is_snapshot_id(id) {
                    marks.entry(id.to_string()).or_insert((e.tag, place));
                }
            } else if let Some(id) = e.name.strip_suffix(".json") {
                if v2::is_snapshot_id(id) {
                    ids.entry(id.to_string()).or_insert(place);
                }
            }
        }
        index_tags.push(index_tag);
    }
    pins.retain(|id, _| ids.contains_key(id));
    marks.retain(|id, _| ids.contains_key(id));

    // Forget what is gone or has changed.
    let gone: Vec<String> = cache.snapshots.keys().filter(|id| !ids.contains_key(*id)).cloned().collect();
    for id in gone {
        if let Some(entry) = cache.snapshots.remove(&id) {
            cache.gone.insert(id, entry);
        }
    }
    for (id, entry) in cache.snapshots.iter_mut() {
        if entry.pin.as_ref().map(|p| &p.tag) != pins.get(id).map(|(tag, _)| tag) {
            entry.pin = None;
        }
        if entry.incomplete.as_ref().map(|m| &m.tag) != marks.get(id).map(|(tag, _)| tag) {
            entry.incomplete = None;
        }
    }
    cache.also_index_tags.retain(|dir, _| dirs.iter().skip(1).any(|d| d == dir));

    // The indexes, when they have changed and something is missing here. The
    // first folder's covers the whole line; the others' only help right after
    // a merge, before the first folder's index has caught up.
    let incomplete = |cache: &LineCache| {
        let lacks = |files: &Files, has: fn(&IndexEntry) -> bool| files.keys().any(|id| cache.snapshots.get(id).is_some_and(|e| !has(e)));
        ids.keys().any(|id| !cache.snapshots.contains_key(id)) || lacks(&pins, |e| e.pin.is_some()) || lacks(&marks, |e| e.incomplete.is_some())
    };
    let mut needs_index = index_tags.first().is_some_and(|t| t.is_none()) && !ids.is_empty();
    for (place, dir) in dirs.iter().enumerate() {
        let Some(tag) = &index_tags[place] else { continue };
        let known = if place == 0 { Some(&cache.index_tag) } else { cache.also_index_tags.get(*dir) };
        if known == Some(tag) || !incomplete(cache) {
            continue;
        }
        match read_index(store, dir)? {
            Some(index) => {
                let before = cache.snapshots.len();
                merge_index(cache, index, &ids, &pins, &marks);
                if place == 0 {
                    cache.index_tag = tag.clone();
                } else {
                    cache.also_index_tags.insert(dir.to_string(), tag.clone());
                    // The line's own index didn't have these.
                    needs_index |= cache.snapshots.len() > before;
                }
            }
            None if place == 0 => needs_index = true,
            None => {}
        }
    }

    // Whatever the indexes didn't have: straight from the manifests and pins.
    let mut unreadable = Vec::new();
    let missing: Vec<(&String, usize)> = ids.iter().filter(|(id, _)| !cache.snapshots.contains_key(*id)).map(|(id, place)| (id, *place)).collect();
    for (id, place) in missing {
        needs_index = true;
        // `None`: deleted since the listing was made.
        if let Some(bytes) = store.read(&v2::manifest_path(dirs[place], id))? {
            match serde_json::from_slice::<Manifest>(&bytes) {
                Ok(m) if m.id == *id => cache.insert(&m),
                _ => unreadable.push(id.clone()),
            }
        }
    }
    for (id, (tag, place)) in &pins {
        let Some(entry) = cache.snapshots.get_mut(id) else { continue };
        if entry.pin.is_some() {
            continue;
        }
        needs_index = true;
        entry.pin = store.read(&v2::pin_path(dirs[*place], id))?.map(|bytes| {
            // A pin that can't be understood still keeps its snapshot.
            let pin: Pin = serde_json::from_slice(&bytes).unwrap_or_default();
            PinRef { name: pin.name, tag: tag.clone() }
        });
    }
    for (id, (tag, place)) in &marks {
        let Some(entry) = cache.snapshots.get_mut(id) else { continue };
        if entry.incomplete.is_some() {
            continue;
        }
        needs_index = true;
        entry.incomplete = store.read(&v2::mark_path(dirs[*place], id))?.map(|bytes| {
            // A mark that can't be understood still holds its snapshot back.
            let mark: Mark = serde_json::from_slice(&bytes).unwrap_or_default();
            MarkRef { missing: mark.missing, since: mark.since, tag: tag.clone() }
        });
    }

    keep_the_way(cache);

    let mut snapshots: Vec<IndexEntry> = cache.snapshots.values().cloned().collect();
    snapshots.sort_by(|a, b| a.created_at.cmp(&b.created_at).then_with(|| a.id.cmp(&b.id)));
    for s in snapshots.iter_mut() {
        if s.vv.is_empty() && !s.is_side() {
            let place = ids.get(&s.id).copied().unwrap_or(0);
            s.vv = legacy_vv(dirs[place], s.created_at);
        }
    }
    let heads = heads_of(&snapshots);
    let places = snapshots.iter().map(|s| ids.get(&s.id).copied().unwrap_or(0)).collect();
    Ok(LineView { snapshots, heads, needs_index, unreadable, places, gone: cache.gone.clone() })
}

/// Of the versions that left the line, only those a version still in it went
/// on from, directly or over others, are any use, and only while that one
/// doesn't say itself what it knows. Once every device is on 1.1.2 there are
/// none.
fn keep_the_way(cache: &mut LineCache) {
    cache.gone.retain(|id, _| !cache.snapshots.contains_key(id));
    if cache.gone.is_empty() {
        return;
    }
    let mut wanted: BTreeSet<String> = BTreeSet::new();
    let mut next: Vec<&IndexEntry> = cache.snapshots.values().filter(|s| !s.is_side()).collect();
    while let Some(s) = next.pop() {
        let Some(parent) = s.parent.as_deref().filter(|_| s.knows.is_none()) else { continue };
        // As the way goes ([`LineView::way`]).
        let up = match cache.gone.get(parent) {
            None if !cache.snapshots.contains_key(parent) => made_before(s, cache.snapshots.values().chain(cache.gone.values())),
            left => left,
        };
        next.extend(up.filter(|s| cache.gone.contains_key(&s.id) && wanted.insert(s.id.clone())));
    }
    cache.gone.retain(|id, _| wanted.contains(id));
}

/// The version its device made before `s`, of `all` of the line that are
/// known.
fn made_before<'a>(s: &IndexEntry, all: impl Iterator<Item = &'a IndexEntry>) -> Option<&'a IndexEntry> {
    let (own, n) = s.own();
    all.filter(|e| !e.is_side() && e.own().0 == own && e.own().1 < n).max_by_key(|e| e.own().1)
}

/// `None` when there is no index or it can't be understood: both mean "read
/// the manifests".
pub fn read_index(store: &dyn Store, dir: &str) -> Result<Option<LineIndex>> {
    Ok(store.read(&v2::index_path(dir))?.and_then(|bytes| serde_json::from_slice(&bytes).ok()))
}

/// Write the index from what `cache` knows (call after [`load`], and after
/// writing a manifest or a pin).
pub fn write_index(store: &dyn Store, dir: &str, cache: &LineCache, device_id: &str) -> Result<()> {
    let index = LineIndex {
        v: 1,
        updated_at: Some(Utc::now()),
        updated_by: device_id.to_string(),
        snapshots: cache.snapshots.values().cloned().collect(),
        extra: v2::Extra::new(),
    };
    store.write(&v2::index_path(dir), &serde_json::to_vec(&index)?)
}

pub fn read_manifest(store: &dyn Store, dir: &str, id: &str) -> Result<Option<Manifest>> {
    match store.read(&v2::manifest_path(dir, id))? {
        None => Ok(None),
        Some(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
    }
}

/// Writing the manifest is what makes a snapshot exist: its packs must be in
/// the cloud before this is called.
pub fn write_manifest(store: &dyn Store, dir: &str, manifest: &Manifest) -> Result<()> {
    store.write(&v2::manifest_path(dir, &manifest.id), &serde_json::to_vec(manifest)?)
}

pub fn write_pin(store: &dyn Store, dir: &str, id: &str, pin: &Pin) -> Result<()> {
    store.write(&v2::pin_path(dir, id), &serde_json::to_vec(pin)?)
}

pub fn remove_pin(store: &dyn Store, dir: &str, id: &str) -> Result<()> {
    store.remove(&v2::pin_path(dir, id))
}

pub fn write_mark(store: &dyn Store, dir: &str, id: &str, mark: &Mark) -> Result<()> {
    store.write(&v2::mark_path(dir, id), &serde_json::to_vec(mark)?)
}

pub fn remove_mark(store: &dyn Store, dir: &str, id: &str) -> Result<()> {
    store.remove(&v2::mark_path(dir, id))
}
