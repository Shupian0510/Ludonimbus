//! The queue: versions of this device that wait for the cloud
//! (`pending/<game>/`), each complete on this device, and how a new version
//! gets there ([`stage_local`] for the saves here, [`queue_files`] for files
//! handed to this device). A device counts as synced to a version from the
//! moment it is in the queue, so the line it decides by is the cloud's with
//! the queue on top ([`with_queue`]). Uploading what waits is the next part,
//! `publish`.

use super::watched::{base_unread, left_unseen, note_beside, seen_before, Seen};
use super::{base_vv, log, note_synced, platform, remember_base, there_before, Ctx, COMMENT};
use crate::cloud::decide;
use crate::cloud::known::Known;
use crate::cloud::line::LineView;
use crate::cloud::lineage::{There, STEAM};
use crate::cloud::saves::{self, Draft, Place};
use crate::cloud::v2::{self, FileRef, IndexEntry, Manifest, Origin};
use crate::cloud::{self, library, line, packs, OpenLine};
use crate::config::{self, GameEntry};
use crate::moment;
use crate::paths;
use crate::snapshot::{self, LocalState, SnapshotMeta, Trigger};
use crate::state::{self, GameState};
use crate::vv::{self, Vv};
use anyhow::{bail, Result};
use chrono::Utc;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub(super) fn queue_dir(key: &str) -> PathBuf {
    paths::pending_dir().join(key)
}

/// Marks a version in the queue made while this device was at no version of
/// the line and couldn't read the line (the cloud was away, or syncing
/// paused: [`Shot::blind`]), and each one made on top of such a one: a game
/// added to the library again, or whose state was lost, and played before it
/// synced. Its vector counts on from what this device remembers, not from
/// the line, so it says nothing about where the saves stand there. A count
/// the line has already makes them look older than versions they may well
/// be newer than; a higher one makes them look newer than this device's
/// earlier versions, which they may know nothing of (another start). Where
/// such a version goes is decided once the line is at hand
/// ([`settle_queued`]); the mark is for the queue only and never goes up.
const NO_BASE: &str = "noBase";

/// What this device knew of the saves a version was made of, besides what they
/// were seen to go on from ([`Manifest::saw`]). It is for this device to settle
/// where the version goes, however long it waits, and never goes up:
///
/// - [`decide::Local::slept`]. Its value is [`GameState::past`] as it was made;
/// - [`decide::Local::there`].
const SLEPT: &str = "slept";
const THERE: &str = "there";

/// A version 0.6 left in the queue, as a manifest of layout 2. Its zip is
/// the snapshot's own pack as it is; the vector is given when it is
/// uploaded ([`settle_queued`]).
fn from_06(meta: SnapshotMeta) -> Manifest {
    let mut extra = v2::Extra::new();
    if !meta.roots.is_empty() {
        extra.insert(snapshot::ROOTS.to_string(), serde_json::json!(meta.roots));
    }
    if !meta.comment.trim().is_empty() {
        extra.insert(COMMENT.to_string(), meta.comment.clone().into());
    }
    Manifest {
        v: v2::LAYOUT,
        id: meta.id,
        game: meta.game,
        line: library::MAIN_LINE.to_string(),
        vv: Vv::new(),
        parent: meta.parent,
        device_id: meta.device_id,
        device_name: meta.device_name,
        platform: String::new(),
        created_at: meta.created_at,
        trigger: meta.trigger.as_str().to_string(),
        side: !meta.trigger.is_mainline(),
        content_hash: meta.content_hash,
        total_size: meta.total_size,
        files: meta
            .files
            .into_iter()
            .map(|f| FileRef { path: f.path, size: f.size, hash: f.hash, mtime: f.mtime, pack: None, extra: v2::Extra::new() })
            .collect(),
        game_version: meta.game_version,
        installed_version: meta.installed_version,
        info: None,
        origin: None,
        requires: Vec::new(),
        app_version: meta.app_version,
        extra,
    }
}

/// The versions of `key` waiting on this device for the cloud, oldest
/// first. The flag says the file in the queue is one 0.6 wrote.
///
/// Read whole: a version whose file is there and can't be read right now
/// (another program has it open, as a virus scanner may for a moment) ends
/// what decides or sends by the queue with an error, and it is tried again
/// later. Left out, it would be as if it had never waited: the version this
/// device is at by the state, or the one the next was made on, unknown to the
/// decision, which could then take the saves here for older than the
/// cloud's, or send a version with no base as the newest. A file gone
/// meanwhile (another process of this device uploaded it) doesn't wait any
/// more. One that reads but is no version doesn't count, as ever: 0.6 wrote
/// a manifest in more than one step, and the files of one cut short are no
/// version (from 1.0 on a manifest is written in one step).
pub(super) fn queued(key: &str) -> Result<Vec<(Manifest, bool)>> {
    read_queue(key, true)
}

/// [`queued`] as far as it can be read now, for showing what waits: a
/// version that can't be read now is shown once it can.
pub(super) fn listed(key: &str) -> Vec<(Manifest, bool)> {
    read_queue(key, false).unwrap_or_default()
}

/// Whether versions of `key` wait for the cloud on this device, for deciding
/// by it: an error while one of them can't be read ([`queued`]).
pub(crate) fn anything_waits(key: &str) -> Result<bool> {
    Ok(!queued(key)?.is_empty())
}

/// The version `id` of the queue of `key`, read as [`queued`] reads them;
/// `None` when it doesn't wait.
pub(super) fn queued_one(key: &str, id: &str) -> Result<Option<(Manifest, bool)>> {
    // An id that comes from outside becomes part of a path: it must be one.
    if !v2::is_snapshot_id(id) {
        return Ok(None);
    }
    Ok(read_waiting(&queue_dir(key).join(format!("{id}.json")), true)?.filter(|(m, _)| m.id == id))
}

fn read_queue(key: &str, whole: bool) -> Result<Vec<(Manifest, bool)>> {
    let dir = queue_dir(key);
    let rd = match moment::read_dir(&dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound || !whole => return Ok(Vec::new()),
        Err(e) => return Err(unreadable(&dir, e)),
    };
    let mut out = Vec::new();
    for e in rd {
        let p = match e {
            Ok(e) => e.path(),
            Err(e) if whole => return Err(unreadable(&dir, e)),
            Err(_) => continue,
        };
        if p.extension().is_none_or(|x| x != "json") {
            continue;
        }
        match read_waiting(&p, whole) {
            Ok(Some(version)) => out.push(version),
            Ok(None) => {}
            Err(e) if whole => return Err(e),
            Err(_) => {}
        }
    }
    out.sort_by(|a, b| a.0.created_at.cmp(&b.0.created_at).then_with(|| a.0.id.cmp(&b.0.id)));
    Ok(out)
}

/// The version whose manifest is the file `p` of the queue: `None` when
/// the file is gone or is no version ([`queued`]). `whole`: a file that
/// can't be read is waited for a moment ([`crate::util::read_retrying`]),
/// then an error; otherwise it is left out.
fn read_waiting(p: &Path, whole: bool) -> Result<Option<(Manifest, bool)>> {
    let read = match whole {
        true => crate::util::read_retrying(p),
        false => moment::read(p),
    };
    let bytes = match read {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound || !whole => return Ok(None),
        Err(e) => return Err(unreadable(p, e)),
    };
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) else { return Ok(None) };
    if value.get("v").and_then(|v| v.as_u64()) == Some(u64::from(v2::LAYOUT)) {
        return Ok(serde_json::from_value::<Manifest>(value).ok().map(|m| (m, false)));
    }
    Ok(serde_json::from_value::<SnapshotMeta>(value).ok().map(|meta| (from_06(meta), true)))
}

fn unreadable(path: &Path, e: std::io::Error) -> anyhow::Error {
    anyhow::Error::new(e).context(crate::tr!(
        "等待上传的版本现在读不了（{}），这个游戏先不同步，稍后再试",
        "A version waiting for upload can't be read right now ({}); this game isn't synced until it can be",
        path.display()
    ))
}

/// Versions of `key` waiting on this device for the cloud, oldest first.
pub fn pending_metas(key: &str) -> Vec<SnapshotMeta> {
    listed(key).iter().map(|(m, _)| SnapshotMeta::of(m, key, None)).collect()
}

/// The zips that hold the files of a version waiting in the queue (each
/// file as `files/<path>` in one of them). Empty when the version isn't
/// waiting.
pub fn pending_zips(key: &str, id: &str) -> Vec<PathBuf> {
    let Some((m, _)) = listed(key).into_iter().find(|(m, _)| m.id == id) else { return Vec::new() };
    let dir = queue_dir(key);
    let zips: Vec<PathBuf> = m.packs().iter().map(|p| dir.join(format!("{p}.zip"))).collect();
    if zips.iter().all(|z| z.is_file()) {
        zips
    } else {
        Vec::new()
    }
}

/// The snapshots the versions of `key` waiting on this device take files
/// from (the ones they were built on): the device record names them, so
/// that the cloud keeps them for this device until those versions are
/// uploaded ([`cloud::DeviceInstall::borrows`]).
pub fn queued_bases(key: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (m, _) in listed(key) {
        if let Some(parent) = m.parent.as_ref().filter(|_| packs::borrows(&m)) {
            if !out.contains(parent) {
                out.push(parent.clone());
            }
        }
    }
    out
}

/// The zips on this device that may hold the content of a pack that is gone
/// from the cloud: what waits in the queue, and the copies in local-backups.
pub(super) fn repair_zips(key: &str) -> Vec<PathBuf> {
    let zips = |dir: PathBuf| -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> =
            moment::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "zip")).collect();
        // The newest first: the likeliest to hold what a recent version had.
        out.sort();
        out.reverse();
        out
    };
    let mut out = zips(queue_dir(key));
    out.extend(zips(paths::local_backups_dir().join(key)));
    out
}

/// The games with versions waiting for the cloud.
pub fn pending_keys() -> Vec<String> {
    moment::read_dir(paths::pending_dir())
        .map(|rd| rd.flatten().filter(|e| e.path().is_dir()).filter_map(|e| e.file_name().into_string().ok()).collect())
        .unwrap_or_default()
}

/// Add snapshots to a view of their line, as reading the line again would
/// show them.
pub(super) fn add_to_view(view: &mut LineView, entries: impl IntoIterator<Item = IndexEntry>) {
    let mut all: Vec<(IndexEntry, usize)> = view.snapshots.drain(..).zip(view.places.drain(..)).collect();
    for e in entries {
        if !all.iter().any(|(s, _)| s.id == e.id) {
            all.push((e, 0));
        }
    }
    all.sort_by(|a, b| a.0.created_at.cmp(&b.0.created_at).then_with(|| a.0.id.cmp(&b.0.id)));
    let (snapshots, places): (Vec<IndexEntry>, Vec<usize>) = all.into_iter().unzip();
    let heads = line::heads_of(&snapshots);
    view.snapshots = snapshots;
    view.places = places;
    view.heads = heads;
}

/// Make a waiting version fit the line it is about to join. Nobody has seen
/// it yet, so it may still change. Returns whether it did. `device` is this
/// device.
///
/// - It is labelled with the game and line as they are now (the cloud may
///   have been upgraded since it was made).
/// - A version made with no base ([`NO_BASE`], [`counted_blind`]) goes beside
///   the history when the line has no place for it ([`placed`]): its vector
///   can't be compared with those of the line, and the user hasn't chosen
///   between its saves and the line's. Nothing of it is lost: it is in the
///   cloud like any version beside the history, and this device, which was
///   at it, is at none of the line's versions after that
///   ([`super::publish`]): the next sync compares the saves here with the
///   line as a first sync does, and asks whose to keep when they differ.
///   The same goes for one that names none it went on from while its saves are
///   those of an older version of the line ([`is_an_older_one`]).
/// - A version without a vector (0.6 made it, or the line couldn't be read
///   when it was made) gets one: built on its parent.
/// - A version whose vector lacks its parent's changes gets them. That is a
///   version made offline by a device that came from 0.6 and didn't know
///   the vector of the 0.6 snapshot it was at.
/// - What it knows ([`Info::knows`](crate::cloud::v2::Info::knows)) is
///   completed ([`know_the_line`]).
///
/// `went_up`: [`GameState::went_up`]. `left`: [`left_since`].
pub(super) fn settle_queued(m: &mut Manifest, place: &Place, view: &LineView, device: &str, went_up: u64, left: Left) -> bool {
    let before = m.clone();
    m.game = place.game.clone();
    m.line = place.line.clone();
    let is_older = is_an_older_one(m, view, device);
    find_what_it_saw(m, view, left);
    let no_base = m.extra.remove(NO_BASE).is_some() || counted_blind(m, view, device);
    if !m.is_side() && (is_older || no_base && !placed(m, view)) {
        m.side = true;
        m.vv = Vv::new();
        m.set_knows(None);
        m.set_before(None, false);
    }
    let parent = m.parent.as_deref().and_then(|p| view.get(p)).map(|s| s.vv.clone()).filter(|vv| !vv.is_empty());
    if m.is_side() {
        if m.vv.is_empty() {
            m.vv = parent.unwrap_or_default();
        }
    } else if m.vv.is_empty() {
        let floor = vv::max_count(view.snapshots.iter().map(|s| &s.vv), &m.device_id);
        m.vv = Vv::next(parent.iter(), &m.device_id, floor);
    } else if let Some(parent) = parent {
        if !m.vv.contains(&parent) {
            m.vv.join(&parent);
        }
    }
    if !m.is_side() {
        know_the_line(m, view, if m.device_id == device { went_up } else { 0 }, left);
    }
    *m != before
}

/// The saves of `m`, a version that waits, when they went on from `base`: as
/// [`super::watched::local_in`] says it of the saves here.
fn as_local(m: &Manifest, base: Option<decide::Base>) -> decide::Local {
    let watched = base.as_ref().is_some_and(|b| m.saw() == Some(b.content_hash.as_str()));
    let there = what_there_was(m, THERE).unwrap_or_default();
    decide::Local { content_hash: Some(m.content_hash.clone()), base, watched, slept: m.extra.contains_key(SLEPT), there, ..decide::Local::default() }
}

/// What there was, by the note `when` ([`SLEPT`]) of a version that waits.
fn what_there_was(m: &Manifest, when: &str) -> Option<There> {
    m.extra.get(when).and_then(|v| serde_json::from_value(v.clone()).ok())
}

/// `m` names none it went on from, but says what its saves were seen to go
/// on from ([`Manifest::saw`]): the version of the line that has exactly that,
/// now that there is one, is the one it went on from. Not found by the time it
/// goes up, that goes up too, for a later version to go by.
///
/// Not when what this device has by now may have been put back by hand, or given
/// up for that very version (`left`, [`left_since`]): it would go over that one
/// with `m`. All that waits is one chain. `m` becomes one more newest version then,
/// next to that one, and somebody chooses.
fn find_what_it_saw(m: &mut Manifest, view: &LineView, left: Left) {
    let saw = m.saw().filter(|_| m.parent.is_none());
    let past = what_there_was(m, SLEPT).unwrap_or_default();
    let Some(s) = saw.and_then(|hash| decide::seen_as(hash, &as_local(m, None), &past, view)) else { return };
    let base = decide::Base::of(s, view);
    let given_up = |later: &decide::Local| {
        let others = later.content_hash.as_ref() != Some(&s.content_hash);
        others && (view.had_before(later, &base) || view.may_be_passed_over(s, &base, later))
    };
    if !left(m, &given_up) {
        m.parent = Some(s.id.clone());
    }
}

/// `m` as it goes up. That its saves were seen to go on from the version it
/// names ([`Manifest::saw`]) is for this device to settle where it goes
/// ([`know_the_line`]), as often as it is tried. Nor does it say what they were
/// seen to go on from where the device slept since: nobody else could look
/// whether Steam Cloud may have put in others.
pub(super) fn as_it_goes_up(m: &Manifest) -> Manifest {
    let mut m = m.clone();
    if m.parent.is_some() || m.extra.contains_key(SLEPT) {
        m.set_saw(None);
    }
    for only_here in [SLEPT, THERE] {
        m.extra.remove(only_here);
    }
    m
}

/// What `m` knows, with the line at hand, as it may not have been when it was
/// made: also what the version it went on from has in it by the line's own
/// word, and all of this device's up to itself where it has the last of those
/// that went up. Another device may have made the one it went on from current
/// again meanwhile, or two have: `m` takes the place of those copies too, by
/// the same rule as the saves here at any sync ([`decide::went_on_from`], with
/// what was noted when it was made, [`as_local`]), so that it makes no
/// difference to have waited.
///
/// Not when this device is somewhere else by now, and nobody saw how it got
/// there or that may have been given up for one of those copies (`left`,
/// [`left_since`]): that goes over whatever `m` goes over.
///
/// And how its saves came to be: whether a program saw them played on from the
/// one it names ([`v2::Info::played`]), and what of all it takes the place of
/// there was before them ([`v2::Info::before`]). That isn't what the user gave up
/// for them, and nothing where nobody can tell how old they are.
fn know_the_line(m: &mut Manifest, view: &LineView, went_up: u64, left: Left) {
    let Some(mut knows) = m.knows().cloned() else { return };
    let others = view.snapshots.iter().filter(|s| s.id != m.id).map(|s| &s.vv);
    let last = vv::max_count(others, &m.device_id).max(went_up);
    let n = m.vv.get(&m.device_id);
    // Of one that names none nobody can tell, and the name alone says that. The
    // one it names may be gone.
    let (mut there, mut played) = (Vv::new(), false);
    if let Some(on) = m.parent.as_deref().and_then(|p| view.get(p)) {
        let base = decide::Base::of(on, view);
        knows.join(&base.knows);
        let these = as_local(m, Some(base));
        let mut over = decide::went_on_from(&these, view).map(|h| decide::one_head(&h.id, view)).unwrap_or_default();
        let copies: Vec<&IndexEntry> = over.iter().copied().filter(|h| h.id != on.id).collect();
        // Later saves that go up on top of `m` have to go on from there, too.
        // With the very saves of that one they bring nothing else in its place.
        let given_up = |later: &decide::Local| {
            let others = later.content_hash.as_ref() != Some(&on.content_hash);
            let over_it = |h: &&IndexEntry| these.base.as_ref().is_some_and(|base| view.may_be_passed_over(h, base, later));
            let put_back = these.base.as_ref().is_some_and(|base| view.had_before(later, base));
            (others && put_back) || copies.iter().any(over_it)
        };
        if !copies.is_empty() && left(m, &given_up) {
            over.retain(|h| h.id == on.id);
        }
        there = on.vv.clone();
        for newest in over {
            m.vv.join(&newest.vv);
            there.join(&newest.vv);
            knows.join(&view.known(&newest.id));
        }
        there = there.and(&m.device_id, n - 1);
        // That is so where a program saw them played here: a copy of them can go
        // up first, from where Steam Cloud brought it. But Steam may as well have
        // put that one here while the device slept. Else they are as old as the
        // line's that are the same. And nobody knows how old others are: from a file
        // or another line, copied in by hand, or brought by Steam Cloud.
        let same = view.others_with(&m.content_hash, &m.id);
        let from_there = these.slept && !same.is_empty();
        let new_here = these.base.as_ref().is_some_and(|base| view.were_played(&these, base)) && !from_there && Trigger::parse(&m.trigger) != Trigger::Restore;
        if !new_here {
            there = same.iter().fold(Vv::new(), |mut all, s| {
                all.join(&view.there_before(s));
                all
            });
        }
        // What Steam put here may also be as old as a version nobody has any more.
        played = new_here && !these.slept;
    }
    let all_there = m.vv.iter().all(|(device, last)| there.get(device) >= if device == m.device_id { last - 1 } else { last });
    m.set_before((m.parent.is_some() && !all_there).then_some(there), played);
    m.set_knows(Some(knows.go_on(&m.device_id, n, last)));
}

/// [`left_since`] of a waiting version, for what the second one says.
pub(super) type Left<'a> = &'a dyn Fn(&Manifest, &dyn Fn(&decide::Local) -> bool) -> bool;

/// Whether this device left the waiting version `m` of `key` in a way that
/// keeps `m` from going over a copy of what it went on from. A later one of
/// the queue, or the saves here now ([`left_unseen`]), are on top of it, or on
/// top of one that is, and
///
/// - only because that is likely: nobody saw it;
/// - or its progress may have been `given_up` for that copy, as it got to
///   another device without Ludonimbus.
///
/// Reads both, so it is for who has to know. What can't be read now counts as
/// that.
pub(super) fn left_since(key: &str, game: Option<&GameEntry>, m: &Manifest, given_up: &dyn Fn(&decide::Local) -> bool) -> bool {
    let Ok(queue) = queued(key) else { return true };
    let made: Vec<String> = queue.iter().map(|(m, _)| m.content_hash.clone()).collect();
    let given_up = |later: &decide::Local| given_up(&decide::Local { made: made.clone(), ..later.clone() });
    let mut left: Vec<String> = left_unseen(key, game, &given_up).into_iter().collect();
    // From the last one back, as each comes after the one it is on.
    for (next, _) in queue.iter().rev().filter(|(next, _)| !next.is_side()) {
        let Some((on, _)) = queue.iter().find(|(on, _)| Some(&on.id) == next.parent.as_ref()) else { continue };
        let same = next.content_hash == on.content_hash;
        let seen = same || next.saw() == Some(on.content_hash.as_str());
        if !seen || left.contains(&next.id) || (!same && given_up(&as_local(next, None))) {
            left.push(on.id.clone());
        }
    }
    left.contains(&m.id)
}

/// Whether `m`, a version of this device (`device`) that names none it went on
/// from, holds the very saves of a version of the line `view` that has newer
/// ones after it. They are that version, here since before this device synced
/// or put back by Steam, also when they were seen to go on from others
/// ([`Manifest::saw`]): as another newest one they would be asked about on
/// every device. Such a version was made without the line. Made with it at
/// hand, because the user wants these saves to be the newest again, it names
/// the one they are ([`decide::over`], [`decide::settle`]).
fn is_an_older_one(m: &Manifest, view: &LineView, device: &str) -> bool {
    if m.device_id != device || m.parent.is_some() {
        return false;
    }
    let view = view.usable();
    let same = decide::version_of(&m.content_hash, &view);
    same.is_some_and(|s| !view.head_entries().any(|h| h.id == s.id))
}

/// Whether `m`, made with no base ([`NO_BASE`]), has a place in the line
/// `view` all the same: it was made on a version that has one (an earlier
/// one of the queue that went up into the history), or the line has no
/// version that counts its device yet, so that nothing could be taken for
/// older or newer than it by mistake (a first version, or one beside those
/// of other devices: a fork, which is asked about as ever).
fn placed(m: &Manifest, view: &LineView) -> bool {
    match m.parent.as_deref().and_then(|p| view.get(p)) {
        Some(parent) => !parent.is_side(),
        None => !view.snapshots.iter().any(|s| !s.is_side() && s.vv.get(&m.device_id) > 0),
    }
}

/// A version of this device made with no base before such versions were
/// marked ([`NO_BASE`]; an older Ludonimbus queued it): without a parent,
/// and with a count the line has already ([`counts_as_far`]).
fn counted_blind(m: &Manifest, view: &LineView, device: &str) -> bool {
    m.parent.is_none() && counts_as_far(m, view, device)
}

/// Whether `m` is a version of this device (`device`) with a count the line
/// `view` has already. A version made with the line at hand never has one
/// (every count goes on from the highest in the line), so this one counted
/// from what the device remembered, which was nothing or less than the line
/// knows. With a higher count it can't be told from a first version of the
/// line.
fn counts_as_far(m: &Manifest, view: &LineView, device: &str) -> bool {
    let count = m.vv.get(device);
    m.device_id == device && count > 0 && count <= vv::max_count(view.snapshots.iter().map(|s| &s.vv), device)
}

/// [`settle_queued`] for each version of the queue in turn. One made on a
/// version that went beside the history for want of a base goes there too,
/// even when it isn't marked ([`counted_blind`] finds only the first).
/// `aside`: the versions that went there so far.
pub(super) fn settle_in_turn(m: &mut Manifest, aside: &mut Vec<String>, settle: impl FnOnce(&mut Manifest) -> bool) -> bool {
    let was_side = m.is_side();
    if !was_side && m.parent.as_ref().is_some_and(|p| aside.contains(p)) {
        m.extra.insert(NO_BASE.to_string(), true.into());
    }
    let changed = settle(m);
    if !was_side && m.is_side() {
        aside.push(m.id.clone());
    }
    changed
}

/// `m` goes up before the version it was made on, which still waits in the
/// queue (the game page sends one version alone): it gets the mark
/// ([`NO_BASE`]) when that one, or the one that one was made on and so on,
/// was made with no base, so that it goes where it would go after them
/// ([`settle_in_turn`]). An older Ludonimbus marked none of them; the first
/// is found by its count ([`counted_blind`]). One beside the history already
/// passes nothing on, as when they go up in turn: one kept in a conflict
/// never does, and one that went there for want of a base marked those made
/// on it before it did ([`mark_built_on`]).
///
/// The one it was made on (or one before that) may be gone, taken off the
/// queue without going up (the user dropped it, here or in an older
/// Ludonimbus): the one made on it is judged by its count then, as the first
/// is ([`counts_as_far`]). An error when the queue can't be read now
/// ([`queued`]).
pub(super) fn ahead_of_its_base(key: &str, m: &mut Manifest, view: &LineView, device: &str) -> Result<()> {
    if waits_for(&m.parent, view) {
        mark_if_on_no_base(&queued(key)?, m, view, device);
    }
    Ok(())
}

/// Whether the version `id` is still to come into the line `view`.
fn waits_for(id: &Option<String>, view: &LineView) -> bool {
    id.as_deref().is_some_and(|p| view.get(p).is_none())
}

/// [`ahead_of_its_base`] with the queue at hand.
fn mark_if_on_no_base(queue: &[(Manifest, bool)], m: &mut Manifest, view: &LineView, device: &str) {
    if !m.is_side() && !m.extra.contains_key(NO_BASE) && on_no_base(queue, m, view, device) {
        m.extra.insert(NO_BASE.to_string(), true.into());
    }
}

/// Whether `m` was made on a version with no base that is not in the line
/// `view` either ([`ahead_of_its_base`]).
fn on_no_base(queue: &[(Manifest, bool)], m: &Manifest, view: &LineView, device: &str) -> bool {
    let mut on = m;
    // Each version of the queue once at most, whatever the parents say.
    for _ in 0..=queue.len() {
        // In the line (or none): `on` has a place there as ever.
        if !waits_for(&on.parent, view) {
            return false;
        }
        match queue.iter().find(|(q, _)| on.parent.as_ref() == Some(&q.id)) {
            Some((made_on, _)) if made_on.is_side() => return false,
            Some((made_on, _)) if made_on.extra.contains_key(NO_BASE) || counted_blind(made_on, view, device) => return true,
            Some((made_on, _)) => on = made_on,
            None => return counts_as_far(on, view, device),
        }
    }
    false
}

/// `m`, about to go up, went beside the history for want of a base: the
/// versions in the queue made on it get the mark ([`NO_BASE`]) now, so that
/// they follow it there whenever they go up, also after a program that ends
/// in between.
pub(super) fn mark_built_on(key: &str, m: &Manifest) -> Result<()> {
    for (mut next, _) in queued(key)? {
        if next.parent.as_ref() == Some(&m.id) && !next.is_side() && !next.extra.contains_key(NO_BASE) {
            next.extra.insert(NO_BASE.to_string(), true.into());
            crate::util::atomic_write(&queue_dir(key).join(format!("{}.json", next.id)), &serde_json::to_vec(&next)?)?;
        }
    }
    Ok(())
}

/// The line as it will be once what waits in the queue is uploaded. This
/// device (`device`) is at one of those versions, so this is the line it
/// decides by. An error when a version of the queue can't be read now
/// ([`queued`]). `game`: the game `key` here, where the caller has it.
pub(super) fn with_queue(view: &LineView, place: &Place, key: &str, game: Option<&GameEntry>, device: &str) -> Result<LineView> {
    let queue = queued(key)?;
    let mut seen = view.clone();
    let went_up = state::game(key).went_up();
    let mut aside = Vec::new();
    for (m, _) in &queue {
        if seen.get(&m.id).is_none() {
            let mut m = m.clone();
            mark_if_on_no_base(&queue, &mut m, &seen, device);
            settle_in_turn(&mut m, &mut aside, |m| settle_queued(m, place, &seen, device, went_up, &|m, given_up| left_since(key, game, m, given_up)));
            add_to_view(&mut seen, [m.summary()]);
        }
    }
    Ok(seen)
}

/// The version "the cloud's" stands for when the user of `device` chooses
/// between it and the saves here: the last of the newest ones that isn't
/// those saves, nor the one they went on from ([`decide::mine`]), whatever
/// name it has there ([`decide::one_head`]). That is a newest one while
/// another device made one too, and shown as the cloud's it would hide that
/// other one (#378).
///
/// One this device made comes before the others: saves deleted here since, or
/// replaced by another newest one. Whatever the user picks, the next version
/// made here counts on from that one and goes over it, so later is too late
/// to show it.
pub(super) fn other_side(view: &LineView, local: &decide::Local, device: &str) -> Option<String> {
    let mine = decide::mine(local, view).map(|h| decide::one_head(&h.id, view)).unwrap_or_default();
    let differing = || view.head_entries().filter(|h| Some(h.content_hash.as_str()) != local.content_hash.as_deref());
    let others = || differing().filter(|h| !mine.iter().any(|m| m.id == h.id));
    let own = others().filter(|h| h.device_id == device).last();
    own.or_else(|| others().last()).or_else(|| differing().last()).or_else(|| view.head_entries().last()).map(|h| h.id.clone())
}

pub(super) fn unqueue(key: &str, m: &Manifest) -> Result<()> {
    saves::unstage(&queue_dir(key), m)?;
    state::update_game(key, |g| g.pending.retain(|x| x != &m.id))
}

fn waits(g: &mut GameState, id: &str) {
    if !g.pending.iter().any(|x| x == id) {
        g.pending.push(id.to_string());
    }
}

/// `m` as what this device is at.
fn at(m: &Manifest) -> decide::Base {
    decide::Base {
        id: m.id.clone(),
        vv: m.vv.clone(),
        content_hash: m.content_hash.clone(),
        by: m.device_id.clone(),
        knows: m.knows().cloned().unwrap_or_default(),
    }
}

/// `m`, in the queue by now, was made from the saves here: it waits, and
/// this device is at it. The last step of making a version ([`stage_local`]),
/// in one write of the state: a program that ends before it is found out by
/// the count ([`uncounted`]), and nobody ever sees half of it.
fn made_here(key: &str, m: &Manifest, left_out: &[String]) -> Result<()> {
    remember_base(key, Some(m));
    state::update_game(key, |g| {
        waits(g, &m.id);
        note_made(g, m, left_out);
    })
}

/// This device is at `m`, a version of its own.
///
/// If it was played here, and is no copy of the one this device was at, that is
/// when what there had been is noted, with `m` ([`GameState::past`]). Not what
/// the line has by now: `m` may go up late, and somebody have gone on from it
/// before that, whom Steam Cloud brought it. Nothing of that counts any more
/// when the user restored `m` or took it from elsewhere.
fn note_made(g: &mut GameState, m: &Manifest, left_out: &[String]) {
    let was_brought = Trigger::parse(&m.trigger) == Trigger::Restore;
    let was_played = m.platform == STEAM && !was_brought && g.last_synced_hash.as_ref() != Some(&m.content_hash);
    let past = was_played.then(|| {
        let there = there_before(g);
        There { line: there.line.and(&m.device_id, m.vv.get(&m.device_id)), beside: there.beside, ..There::default() }
    });
    let is_over_others = m.vv.iter().any(|(device, n)| device != m.device_id && n > g.last_synced_vv.get(device));
    // Made at no version, or on one that was: nobody has settled those yet. Whether
    // the line has a place for the first is told as it goes up.
    let unsettled = g.last_synced_id.is_some() && g.came.own.is_some() && !is_over_others;
    let came = (unsettled || m.extra.contains_key(NO_BASE)).then(|| g.came.made_into(&m.id));
    note_synced(g, &at(m), &m.device_name, &m.device_id, left_out);
    g.came = came.unwrap_or_default();
    if let Some(past) = past {
        g.past = past;
        g.there.over_news = (!is_over_others).then_some(false);
    } else if was_brought {
        g.past = There::default();
    }
}

/// The version of the queue the saves here went on from, while the state
/// says this device synced nothing (`st`): the last one made from them,
/// when the state never noted it ([`made_here`] notes its count and that it
/// waits in one write). The program that made it ended before that, and the
/// saves were played on from it. One the state noted once and forgot since
/// (the game was taken out of the library and added again, or started over)
/// is no such version: the saves here may be another start. Nor is one
/// beside the history.
fn unnoted<'a>(queue: &'a [(Manifest, bool)], device: &str, st: &GameState) -> Option<&'a Manifest> {
    let made_here = |m: &Manifest| m.device_id == device && m.extra.contains_key(snapshot::SCANNED);
    let unnoted = |m: &Manifest| !m.is_side() && m.vv.get(device) > st.counter && !st.pending.contains(&m.id);
    queue.iter().map(|(m, _)| m).rfind(|m| made_here(m)).filter(|m| unnoted(m))
}

/// A version in the queue made from the saves here that the state hasn't
/// counted ([`GameState::counter`]): the program that made it ended before
/// [`made_here`], or couldn't write the state. A game that started over
/// since looks the same, so this alone never says that the saves here go on
/// from it. One whose count was noted before it went up, and that went into
/// the queue after that ([`queue_aside`]), has the state's count and doesn't
/// wait by the state yet; every other one with that count does.
fn uncounted(m: &Manifest, st: &GameState) -> bool {
    let count = m.vv.get(&m.device_id);
    !m.is_side() && m.extra.contains_key(snapshot::SCANNED) && (count > st.counter || (count == st.counter && !st.pending.contains(&m.id)))
}

/// Bring the state of `key` up to its queue, after a program that ended in
/// the middle; for whoever has the game's lock ([`super::lock::lock_game`]).
/// A version comes into the queue, and leaves it, before the state says so,
/// so the queue is right:
///
/// - What isn't in it any more doesn't wait (the upload was done).
/// - A version the state hasn't counted ([`uncounted`]), built on the very
///   version this device is at by the state: this device is at that one.
///   Otherwise saves played since would look like a branch beside it, and
///   the user would have to choose between two saves of their own.
pub(super) fn catch_up(key: &str) -> Result<()> {
    let st = state::game(key);
    let dir = queue_dir(key);
    let gone = |id: &String| matches!(dir.join(format!("{id}.json")).try_exists(), Ok(false));
    if st.pending.iter().any(gone) {
        state::update_game(key, |g| g.pending.retain(|id| !gone(id)))?;
    }
    let next = |m: &Manifest| uncounted(m, &st) && m.parent.is_some() && m.parent == st.last_synced_id;
    if let Some(m) = queued(key)?.into_iter().map(|(m, _)| m).rfind(next) {
        // What went along without being among the saves here still isn't.
        let left_out: Vec<String> = st.left_out_now().iter().filter(|p| m.files.iter().any(|f| f.path == **p)).cloned().collect();
        made_here(key, &m, &left_out)?;
        log(format!("{key}: {} was made here and not noted; this device is at it", m.id));
    }
    Ok(())
}

/// `m`, made aside from the saves here ([`make_aside`]), went up: this
/// device is at it. Not at one beside the history, as with [`stage_local`]:
/// this device is still at what it was at, and still asks when the cloud
/// went on meanwhile.
pub(super) fn sent_from_here(key: &str, m: &Manifest, left_out: &[String]) -> Result<()> {
    if m.is_side() {
        return state::update_game(key, |g| note_beside(g, m));
    }
    remember_base(key, Some(m));
    state::update_game(key, |g| note_made(g, m, left_out))
}

/// `m`, made aside in `dir` ([`make_aside`]), waits after all: it goes into
/// the queue, its manifest last, and then this device is at it (it only
/// waits, when it is beside the history, as with [`stage_local`]). The files
/// come first, as for any version made here: should they not get there,
/// this device stays where it was, and its saves are what the next sync
/// makes a version of; should the state not be written, [`catch_up`] notes
/// the version (its count was noted before it began to go up).
pub(super) fn queue_aside(key: &str, dir: &Path, m: &Manifest, left_out: &[String]) -> Result<()> {
    let queue = queue_dir(key);
    let manifest = format!("{}.json", m.id);
    std::fs::create_dir_all(&queue)?;
    for e in moment::read_dir(dir)?.flatten() {
        if e.file_type()?.is_file() && e.file_name() != manifest.as_str() {
            moment::rename(e.path(), queue.join(e.file_name()))?;
        }
    }
    moment::rename(dir.join(&manifest), queue.join(&manifest))?;
    match m.is_side() {
        true => state::update_game(key, |g| {
            waits(g, &m.id);
            note_beside(g, m);
        }),
        false => made_here(key, m, left_out),
    }
}

/// What a new snapshot is, beyond its files.
#[derive(Default)]
pub(super) struct Shot {
    /// The vectors a mainline snapshot is built on ([`decide::next_vv`]).
    pub(super) bases: Vec<Vv>,
    /// What it has in it besides itself ([`decide::Action::Push`]).
    pub(super) knows: Known,
    pub(super) parent: Option<String>,
    pub(super) trigger: Option<Trigger>,
    /// Beside the history: never the newest version.
    pub(super) side: bool,
    pub(super) comment: String,
    pub(super) origin: Option<Origin>,
    /// The manifest to share unchanged files with (large saves).
    pub(super) base: Option<Manifest>,
    /// How long the game had been played when the saves were what they are.
    pub(super) played: Played,
    /// Made without the line at hand, by a device that has synced nothing
    /// ([`Shot::unread`]): marked as made with no base ([`NO_BASE`]), as is
    /// one made on a version made so.
    pub(super) blind: bool,
}

impl Shot {
    /// The saves here and nothing more: not by hand, no copy of another
    /// version, nothing said about it.
    fn plain(&self) -> bool {
        !self.side && self.trigger != Some(Trigger::Manual) && self.origin.is_none() && self.comment.is_empty()
    }

    /// The saves here, `local`, while the line can't be read (the cloud away,
    /// or syncing paused): built on what this device synced last. Where
    /// nobody can tell whether they went on from that ([`super::watched`]) on
    /// nothing; it isn't blind then, as this device's count is right.
    pub(super) fn unread(game: &GameEntry, st: &GameState, local: &LocalState) -> Shot {
        let blind = st.last_synced_id.is_none();
        match base_unread(game, st, local) {
            Some(base) => Shot { bases: vec![base.vv], knows: base.knows, parent: Some(base.id), blind, ..Shot::default() },
            None => Shot { blind, ..Shot::default() },
        }
    }
}

/// The playtime a new snapshot records ([`v2::PLAYTIME`]).
#[derive(Default)]
pub(super) enum Played {
    /// The saves here as they are now: the game's playtime now.
    #[default]
    Now,
    /// A copy of an older version: what that one recorded (`None`: it
    /// didn't say, and neither does the copy).
    Was(Option<u64>),
}

/// The game's playtime now, as this device knows it (its own files and its
/// copies of the others'): no request. `None` before any was recorded.
fn playtime_now(ctx: &Ctx, key: &str) -> Option<u64> {
    Some(crate::playtime::summary(&ctx.cfg, key).total_secs).filter(|s| *s > 0)
}

/// What this device noted of the saves here, for a version made of them.
#[derive(Default)]
struct Noted {
    /// [`Manifest::saw`].
    saw: Option<Seen>,
    /// [`SLEPT`], where it did.
    before: There,
    /// [`THERE`].
    there: There,
}

/// Put a snapshot of `files` into the queue of `key`: complete on this
/// device, not yet in the cloud. The caller notes it in the state.
/// `carried`: files it takes over from an earlier version without having
/// them ([`saves::draft_with`]). `scanned`: what the files were found by
/// ([`snapshot::SCANNED`]). `no_base`: made with no base ([`NO_BASE`]).
#[allow(clippy::too_many_arguments)]
fn enqueue(
    dir: &Path,
    place: &Place,
    draft: &Draft,
    files: &[packs::LocalFile],
    carried: &[FileRef],
    roots: &BTreeMap<String, String>,
    scanned: Option<&snapshot::Scanned>,
    comment: &str,
    noted: Noted,
    base: Option<&Manifest>,
    no_base: bool,
) -> Result<Manifest> {
    let mut manifest = saves::draft_with(place, draft, files, carried, base, &packs::Policy::default());
    if no_base {
        manifest.extra.insert(NO_BASE.to_string(), true.into());
    }
    if !roots.is_empty() {
        manifest.extra.insert(snapshot::ROOTS.to_string(), serde_json::json!(roots));
    }
    if let Some(scanned) = scanned {
        manifest.extra.insert(snapshot::SCANNED.to_string(), serde_json::json!(scanned));
    }
    if !comment.trim().is_empty() {
        manifest.extra.insert(COMMENT.to_string(), comment.into());
    }
    manifest.set_saw(noted.saw.as_ref().map(|saw| saw.before.as_str()));
    let slept = noted.saw.is_some_and(|saw| saw.slept).then_some(noted.before);
    let there = Some(noted.there).filter(|there| !there.is_unknown());
    for (when, there) in [(SLEPT, slept), (THERE, there)] {
        if let Some(there) = there {
            manifest.extra.insert(when.to_string(), serde_json::to_value(there)?);
        }
    }
    saves::stage(&manifest, files, dir)?;
    Ok(manifest)
}

/// A game that follows a line of this device's own because that is the
/// device's default ([`cloud::wanted_line`]) gets that written into its
/// entry before its first version is made: from then on the choice is the
/// game's, and the default no longer decides.
fn note_line(ctx: &Ctx, game: &GameEntry, st: &GameState) -> Result<()> {
    if game.line.is_some() {
        return Ok(());
    }
    let line = cloud::wanted_line(&ctx.cfg, game, Some(st));
    if line == library::MAIN_LINE {
        return Ok(());
    }
    config::update(|c| {
        if let Some(g) = c.games.iter_mut().find(|g| g.key == game.key) {
            if g.line.is_none() {
                g.line = Some(line.clone());
            }
        }
        Ok(())
    })
}

/// Queue a snapshot of this device's saves. Saves that wait already in a
/// version that wasn't noted ([`uncounted`]) are that one, not a second.
pub(super) fn stage_local(ctx: &Ctx, game: &GameEntry, place: &Place, view: &LineView, local: &LocalState, shot: &Shot) -> Result<Manifest> {
    let st = may_make(ctx, game, place, local)?;
    if shot.plain() {
        let same = |m: &Manifest| uncounted(m, &st) && m.content_hash == local.hash && shot.bases.iter().all(|b| m.vv.contains(b));
        if let Some(m) = queued(&game.key)?.into_iter().map(|(m, _)| m).rfind(same) {
            made_here(&game.key, &m, &local.left_out)?;
            return Ok(m);
        }
    }
    let manifest = make_in(ctx, game, place, view, local, shot, &st, &queue_dir(&game.key))?;
    match shot.side {
        true => state::update_game(&game.key, |g| {
            waits(g, &manifest.id);
            note_beside(g, &manifest);
            // Put there by this device: no news of another.
            g.there.beside.iter_mut().for_each(|there| there.extend([manifest.id.clone()]));
        })?,
        // What went along because it is not among the saves here still
        // isn't, in the version just made.
        false => made_here(&game.key, &manifest, &local.left_out)?,
    }
    Ok(manifest)
}

/// [`stage_local`] into `dir`, a folder of its own, for a version that only
/// goes up while the user still wants it ([`super::session::Session::push_while`]):
/// it doesn't wait, and nothing notes it. Should anything end the program
/// before it is through, nothing of it is ever sent.
pub(super) fn make_aside(ctx: &Ctx, game: &GameEntry, place: &Place, view: &LineView, local: &LocalState, shot: &Shot, dir: &Path) -> Result<Manifest> {
    let st = may_make(ctx, game, place, local)?;
    make_in(ctx, game, place, view, local, shot, &st, dir)
}

/// Whether the saves here may become a version of the line at `place`; the
/// game's state then.
fn may_make(ctx: &Ctx, game: &GameEntry, place: &Place, local: &LocalState) -> Result<GameState> {
    // Another version's saves don't become a version of this line.
    if let Some(why) = crate::otherversion::into_line(game, crate::otherversion::kind_of_line(&ctx.cfg, place).as_deref(), local) {
        bail!(why);
    }
    // Nor do saves that are still to be converted.
    crate::converted::check_ready(game)?;
    let st = state::game(&game.key);
    note_line(ctx, game, &st)?;
    Ok(st)
}

/// A version of the saves here, staged in `dir`.
#[allow(clippy::too_many_arguments)]
fn make_in(ctx: &Ctx, game: &GameEntry, place: &Place, view: &LineView, local: &LocalState, shot: &Shot, st: &GameState, dir: &Path) -> Result<Manifest> {
    let device = ctx.device();
    let queue = queued(&game.key)?;
    // Made without the line, on nothing this device synced: the saves here
    // went on from a version made here that waits unnoted, if there is one.
    let went_on = match shot.blind && !shot.side && shot.parent.is_none() {
        true => unnoted(&queue, device.0, st),
        false => None,
    };
    let (bases, knows, parent) = match went_on {
        Some(m) => (vec![m.vv.clone()], m.knows().cloned().unwrap_or_default(), Some(m.id.clone())),
        None => (shot.bases.clone(), shot.knows.clone(), shot.parent.clone()),
    };
    // Made without the line and on nothing this device synced, or on a
    // version made so that still waits (it may have gone beside the history
    // already): where it stands in the line is decided once that is at hand.
    let no_base = !shot.side
        && match parent.as_deref() {
            None => shot.blind,
            Some(p) => queue.iter().any(|(m, _)| m.id == p && (m.is_side() || m.extra.contains_key(NO_BASE))),
        };
    let view = &with_queue(view, place, &game.key, Some(game), device.0)?;
    let vv = if shot.side { base_vv(st, view) } else { decide::next_vv(&bases, view, device.0, st.counter) };
    if !shot.side && parent.is_none() && st.last_synced_id.is_some() {
        log(format!("{}: nobody can tell what these saves went on from", game.key));
    }
    let draft = Draft {
        vv,
        knows: (!shot.side).then_some(knows),
        parent,
        side: shot.side,
        trigger: shot.trigger.unwrap_or(Trigger::SyncNow).as_str().to_string(),
        platform: platform(game),
        device_id: device.0.to_string(),
        device_name: device.1.to_string(),
        created_at: Utc::now(),
        game_version: crate::crosssaves::local_version(game, &local.files, &local.roots),
        installed_version: crate::gamebackup::version::installed(game),
        info: None,
        origin: shot.origin.clone(),
        playtime: match shot.played {
            Played::Now => playtime_now(ctx, &game.key),
            Played::Was(secs) => secs,
        },
    };
    let (scanned, roots) = (snapshot::scanned(game, local), local.used_roots());
    let noted = Noted { saw: seen_before(game, st, local, draft.parent.is_some()), before: st.past.clone(), there: there_before(st) };
    enqueue(dir, place, &draft, &local.pack_files(), &local.carried, &roots, Some(&scanned), &shot.comment, noted, shot.base.as_ref(), no_base)
}

/// Files that are not this device's saves (a Switch's, handed over the
/// local network; a save converted for a version that is only in the
/// cloud), to be made a version of the game `key`.
pub struct Foreign<'a> {
    pub key: &'a str,
    /// Canonical path and content of each file.
    pub files: &'a [(String, Vec<u8>)],
    pub trigger: Trigger,
    /// The version the files were made from.
    pub parent: Option<String>,
    /// On top of every newest version, not only of `parent`: the user chose
    /// these files over whatever the cloud has.
    pub over_all: bool,
    /// Id and name of the device the files are from.
    pub device: (&'a str, &'a str),
    pub platform: &'a str,
    pub comment: &'a str,
    pub game_version: Option<String>,
    pub origin: Option<Origin>,
}

/// Make a version from files handed to this device and put it in the queue
/// ([`upload_pending`](super::upload_pending) uploads it). `line` is the game's line as just read.
/// A version of a kind that never is the newest (`pre-restore`) goes beside
/// the history.
pub fn queue_files(line: &OpenLine, f: &Foreign) -> Result<SnapshotMeta> {
    queue_files_carrying(line, f, &[])
}

/// [`queue_files`] for files of a version that shares another platform's
/// line through a rule: `carried` are that platform's files the version
/// takes over ([`carried_for`](super::carried_for)).
pub fn queue_files_carrying(line: &OpenLine, f: &Foreign, carried: &[FileRef]) -> Result<SnapshotMeta> {
    let work = paths::staging_dir().join(format!("files-{}", ulid::Ulid::new()));
    let result = (|| -> Result<Manifest> {
        let mut files = Vec::with_capacity(f.files.len());
        for (path, data) in f.files {
            let dest = snapshot::resolve_in(&work, path)?;
            if let Some(dir) = dest.parent() {
                std::fs::create_dir_all(dir)?;
            }
            moment::write(&dest, data)?;
            files.push(packs::LocalFile::from_disk(path.clone(), dest)?);
        }
        // Not this device's saves: none of its versions is told apart here.
        let view = with_queue(&line.view, &line.place, f.key, None, "")?;
        let side = !f.trigger.is_mainline();
        let parent = f.parent.as_deref().and_then(|p| view.get(p)).map(|s| s.vv.clone()).filter(|vv| !vv.is_empty());
        let vv = if side {
            parent.unwrap_or_default()
        } else {
            let bases: Vec<Vv> = match f.over_all {
                true => view.head_entries().map(|h| h.vv.clone()).collect(),
                false => parent.into_iter().collect(),
            };
            decide::next_vv(&bases, &view, f.device.0, 0)
        };
        let over = view.head_entries().filter(|h| f.over_all && !h.is_incomplete()).map(|h| h.id.as_str());
        let knows = view.known_from(None, f.parent.as_deref().into_iter().chain(over));
        let draft = Draft {
            vv,
            knows: (!side).then_some(knows),
            parent: f.parent.clone(),
            side,
            trigger: f.trigger.as_str().to_string(),
            platform: f.platform.to_string(),
            device_id: f.device.0.to_string(),
            device_name: f.device.1.to_string(),
            created_at: Utc::now(),
            game_version: f.game_version.clone(),
            installed_version: None,
            info: None,
            origin: f.origin.clone(),
            // Files from elsewhere: no playtime of this device says how far
            // they are.
            playtime: None,
        };
        let manifest = enqueue(&queue_dir(f.key), &line.place, &draft, &files, carried, &BTreeMap::new(), None, f.comment, Noted::default(), None, false)?;
        state::update_game(f.key, |g| waits(g, &manifest.id))?;
        Ok(manifest)
    })();
    let _ = moment::remove_dir_all(&work);
    Ok(SnapshotMeta::of(&result?, f.key, None))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud::lineage;
    use crate::state::Came;

    /// A version made aside waits nowhere and isn't noted. Once it went
    /// up this device is at it; when it waits after all, it is in the queue
    /// as one made here, with all its files.
    #[test]
    fn a_version_made_aside() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", tmp.path());
        let version = |count: u64| Manifest {
            v: v2::LAYOUT,
            id: ulid::Ulid::new().to_string(),
            vv: Vv::next([], "here", count - 1),
            device_id: "here".into(),
            created_at: Utc::now(),
            content_hash: format!("hash {count}"),
            ..Default::default()
        };
        let before = GameState { counter: 3, pending: vec!["waited".into()], ..Default::default() };
        state::update_game("g", |g| *g = before.clone()).unwrap();
        let said = |st: &GameState| serde_json::to_value(st).unwrap();

        let sent = version(4);
        sent_from_here("g", &sent, &[]).unwrap();
        let st = state::game("g");
        assert_eq!((st.last_synced_id.as_ref(), st.counter, &st.pending), (Some(&sent.id), 4, &before.pending));

        let waits = version(5);
        let dir = tmp.path().join("aside");
        saves::stage(&waits, &[], &dir).unwrap();
        std::fs::write(dir.join(format!("{}.shown", waits.id)), b"").unwrap();
        queue_aside("g", &dir, &waits, &["saves/other".into()]).unwrap();
        let st = state::game("g");
        assert_eq!((st.last_synced_id.as_ref(), st.counter, st.pending.len()), (Some(&waits.id), 5, 2));
        assert_eq!(queued("g").unwrap().into_iter().map(|(m, _)| m.id).collect::<Vec<_>>(), vec![waits.id.clone()]);
        assert!(saves::was_shown(&queue_dir("g"), &waits.id));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        assert_ne!(said(&st), said(&before));

        // One beside the history only waits, and this device stays where it was.
        let beside = Manifest { side: true, ..version(5) };
        sent_from_here("g", &beside, &[]).unwrap();
        assert_eq!(said(&state::game("g")), said(&st));
        saves::stage(&beside, &[], &dir).unwrap();
        queue_aside("g", &dir, &beside, &[]).unwrap();
        let mut wanted = st.clone();
        wanted.pending.push(beside.id.clone());
        assert_eq!(said(&state::game("g")), said(&wanted));
        assert_eq!(queued("g").unwrap().len(), 2);
        // At no version it knows by those which ones are of its own progress.
        state::update_game("g", |g| *g = GameState { came: Came::begun(), ..GameState::default() }).unwrap();
        let (sent, waits) = (Manifest { side: true, ..version(5) }, Manifest { side: true, ..version(5) });
        sent_from_here("g", &sent, &[]).unwrap();
        saves::stage(&waits, &[], &dir).unwrap();
        queue_aside("g", &dir, &waits, &[]).unwrap();
        assert_eq!(state::game("g").came.kept, [sent.id, waits.id]);
        state::update_game("g", |g| *g = wanted.clone()).unwrap();

        // One whose manifest can't get into the queue (a folder has its name
        // there) isn't noted either: the saves here are still to be uploaded.
        let stuck = version(6);
        saves::stage(&stuck, &[], &dir).unwrap();
        std::fs::create_dir(queue_dir("g").join(format!("{}.json", stuck.id))).unwrap();
        assert!(queue_aside("g", &dir, &stuck, &[]).is_err());
        assert_eq!(said(&state::game("g")), said(&wanted));
    }

    /// With each version of progress made here it is noted what there had been
    /// before that: what this device knew as it was played, not what the line has
    /// as it goes up. That is over once the user goes back to other saves.
    #[test]
    fn what_there_had_been_before_the_last_progress() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", tmp.path());
        let view = lineage::tests::line(&["a1", "e1 on a1 beside", "b1 on a1"]);
        let base = view.at("a1");
        let before = There { line: Vv::next([], "c", 0), ..There::default() };
        let was = GameState {
            last_synced_id: Some(base.id.clone()),
            last_synced_hash: Some(base.content_hash.clone()),
            last_synced_vv: base.vv.clone(),
            there: view.there_at("e1"),
            past: before.clone(),
            ..GameState::default()
        };
        let next = |over: &[&str]| Vv::next(over.iter().map(|id| &view.get(id).unwrap().vv).chain([&base.vv]), "c", 0);
        let played = Manifest { device_id: "c".into(), platform: STEAM.into(), content_hash: "c1".into(), vv: next(&[]), ..Manifest::default() };
        let noted = |m: Manifest| {
            state::update_game("g", |g| *g = was.clone()).unwrap();
            sent_from_here("g", &m, &[]).unwrap();
            let st = state::game("g");
            (st.past, st.there.over_news)
        };
        let past = There { line: base.vv.clone().and("c", 1), beside: was.there.beside.clone(), ..There::default() };
        assert_eq!(noted(played.clone()), (past.clone(), Some(false)));
        // The user chose it over b1: whether that was news is for the line.
        assert_eq!(noted(Manifest { vv: next(&["b1"]), ..played.clone() }), (past, None));
        // The saves were there already, or Steam Cloud can't keep them.
        let as_before = (before, None);
        assert_eq!(noted(Manifest { content_hash: base.content_hash.clone(), ..played.clone() }), as_before);
        assert_eq!(noted(Manifest { platform: "pc".into(), ..played.clone() }), as_before);
        // The user went back to these: Steam may have had them here last.
        let restored = Manifest { trigger: Trigger::Restore.as_str().into(), ..played };
        assert_eq!(noted(restored.clone()), (There::default(), None));
        assert_eq!(noted(Manifest { content_hash: base.content_hash.clone(), ..restored }), (There::default(), None));
    }

    /// Progress of this device's own is that until the user has chosen it over what
    /// others made, whatever versions are made of it. The first on a line has nobody
    /// to be chosen over.
    #[test]
    fn versions_of_progress_that_nobody_has_settled() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", tmp.path());
        let noted = |st: &GameState, others: u64, no_base: bool| {
            let mut m = Manifest { id: "d2".into(), device_id: "d".into(), vv: Vv::next([&Vv::legacy("b", others)], "d", 1), ..Manifest::default() };
            m.extra.extend(no_base.then(|| (NO_BASE.to_string(), true.into())));
            state::update_game("g", |g| *g = st.clone()).unwrap();
            sent_from_here("g", &m, &[]).unwrap();
            state::game("g").came
        };
        let begun = GameState { came: Came::begun(), ..GameState::default() };
        let settled = Came::default();
        assert_eq!((noted(&begun, 0, false), noted(&begun, 0, true)), (settled.clone(), Came::begun().made_into("d2")));
        let at_one = GameState { came: Came::begun().made_into("d1"), last_synced_id: Some("d1".into()), ..GameState::default() };
        assert_eq!((noted(&at_one, 0, false), noted(&at_one, 1, false)), (Came::begun().made_into("d2"), settled.clone()));
        let nobodys = GameState { came: settled.clone(), ..at_one };
        assert_eq!((noted(&nobodys, 0, false), noted(&nobodys, 1, false)), (settled.clone(), settled));
    }

    /// What a version that waits says of what is in it is completed by the
    /// line it is about to join.
    #[test]
    fn a_waiting_version_is_completed_by_the_line() {
        let place = Place { game: "g".into(), line: "main".into(), folders: Vec::new(), dirs: Vec::new() };
        // The `n`th version of a, made on `on` when a knew that one and its own,
        // and what it says once `view` is at hand: what is in it, and what it
        // takes the place of.
        let made = |n: u64, on: &str, view: &LineView| {
            let base = view.at(on);
            let mut m =
                Manifest { id: format!("a{n}"), device_id: "a".into(), parent: Some(base.id), vv: Vv::next([&base.vv], "a", n - 1), ..Manifest::default() };
            m.set_knows(Some(base.knows));
            let mut line = base.vv;
            line.join(&Vv::next([], "a", n.saturating_sub(2)));
            m.extra.insert(THERE.to_string(), serde_json::to_value(There { line, ..There::default() }).unwrap());
            m
        };
        // The same, of a session that a program watched from `on`'s saves on.
        let watched = |n: u64, on: &str, view: &LineView| {
            let mut m = made(n, on, view);
            m.set_saw(Some(&view.at(on).content_hash));
            m
        };
        let over = |m: &Manifest, view: &LineView| {
            let over: Vec<&str> = view.snapshots.iter().filter(|s| m.vv.contains(&s.vv)).map(|s| s.id.as_str()).collect();
            over.join(" ")
        };
        let settled = |mut m: Manifest, view: &LineView, went_up: u64| {
            settle_queued(&mut m, &place, view, "a", went_up, &|_, _| false);
            (serde_json::to_string(&m.knows()).unwrap(), over(&m, view))
        };
        let said = |knows: &str, over: &str| (knows.to_string(), over.to_string());

        let line = lineage::tests::line(&["a1", "a2 on a1", "b1 on a2"]);
        assert_eq!(settled(made(3, "b1", &line), &line, 2), said(r#"{"a":[[1,3]],"b":[[1,1]]}"#, "a1 a2 b1"));
        // The 3rd was made and put aside: the counts go on over it.
        assert_eq!(settled(made(4, "b1", &line), &line, 2), said(r#"{"a":[[1,4]],"b":[[1,1]]}"#, "a1 a2 b1"));
        // The 3rd went up, isn't in these saves and is gone from the line.
        assert_eq!(settled(made(4, "b1", &line), &line, 3), said(r#"{"a":[[1,2],[4,4]],"b":[[1,1]]}"#, "a1 a2 b1"));

        // b made a1 current again meanwhile, over a2. Seen to go on from a1, it
        // goes on from that as well. Else nobody can tell what became of a1
        // here before it was made, and it goes beside that.
        let line = lineage::tests::line(&["a1", "a2 on a1", "b1 on a1 over a2 like a1 restored"]);
        assert_eq!(settled(watched(3, "a1", &line), &line, 2), said(r#"{"a":[[1,3]],"b":[[1,1]]}"#, "a1 a2 b1"));
        assert_eq!(settled(made(3, "a1", &line), &line, 2), said(r#"{"a":[[1,1],[3,3]]}"#, "a1 a2"));
        // Not where what is on top of it by now was put back: a2's saves. To have
        // a1's again brings nothing else.
        for (on_top, goes_over) in [("a1", "a1 a2 b1"), ("a2", "a1 a2")] {
            let later = decide::Local { content_hash: Some(on_top.into()), there: line.there_at("a2"), ..decide::Local::default() };
            let mut m = watched(3, "a1", &line);
            settle_queued(&mut m, &place, &line, "a", 2, &|_, given_up| given_up(&later));
            assert_eq!(over(&m, &line), goes_over, "{on_top} on top");
        }
        // So did c, at the same time.
        let line = lineage::tests::line(&["a1", "a2 on a1", "b1 on a1 over a2 like a1 restored", "c1 on a1 over a2 like a1 restored"]);
        assert_eq!(settled(watched(3, "a1", &line), &line, 2), said(r#"{"a":[[1,3]],"b":[[1,1]],"c":[[1,1]]}"#, "a1 a2 b1 c1"));
        // Made on one of the two, it goes over the other by the same rule, as it
        // does when it goes up at once.
        assert_eq!(settled(watched(3, "b1", &line), &line, 2).1, "a1 a2 b1 c1");
        assert_eq!(settled(made(3, "b1", &line), &line, 2).1, "a1 a2 b1");

        // c chose a2, over its own. That one came up since, and may be what waits
        // here, under another name.
        let line = lineage::tests::line(&["a1", "a2 on a1", "c1 on a1", "c2 on a2 over c1 like a2"]);
        assert_eq!(settled(watched(3, "a2", &line), &line, 2).1, "a1 a2");
        // Nor does it go over c2 while it has a2's very saves still, where what
        // was played on them since, here or waiting as well, may be c1.
        let still_a2 = |there: There| {
            let mut m = Manifest { content_hash: "a2".into(), ..watched(3, "a2", &line) };
            let later = decide::Local { content_hash: Some("x".into()), there, ..decide::Local::default() };
            settle_queued(&mut m, &place, &line, "a", 2, &|_, given_up| given_up(&later));
            over(&m, &line)
        };
        assert_eq!(still_a2(line.there_at("a2")), "a1 a2");
        // It was there already when they were made.
        let mut knew = watched(3, "a2", &line);
        knew.extra.insert(THERE.to_string(), serde_json::to_value(line.there_at("c1")).unwrap());
        assert_eq!(settled(knew, &line, 2).1, "a1 a2 c1 c2");
        assert_eq!(still_a2(line.there_at("c1")), "a1 a2 c1 c2");
        // The session went on from other saves than those it names.
        let mut other = made(3, "a2", &line);
        other.set_saw(Some("a1"));
        assert_eq!(settled(other, &line, 2).1, "a1 a2");
        // It says so as long as it waits, however often it is tried, and not
        // to the others: they go by the version it names.
        let mut m = watched(3, "a2", &line);
        assert!(settle_queued(&mut m, &place, &line, "a", 2, &|_, _| false));
        assert_eq!((m.saw(), as_it_goes_up(&m).saw(), as_it_goes_up(&m).parent.as_deref()), (Some("a2"), None, Some("a2")));

        // d2's very saves wait here: they were copied in while the game was open,
        // before d uploaded them. Somebody saw d play them, so nobody did here, and
        // they don't go over b1, for which d1 was given up. A version that doesn't
        // say so may be a copy of these, unless it has something in it that wasn't
        // here: d1's saves.
        for (d1, d2, goes_over) in [("d1", "d2 on d1", "a1"), ("d1", "d2 on d1 unseen", "a1"), ("d1 like a1", "d2 on d1 unseen", "a1 d1 b1")] {
            let line = lineage::tests::line(&["a1", &format!("{d1} on a1"), "b1 on a1 over d1 like a1 restored", d2]);
            let mut copied = Manifest { content_hash: "d2".into(), ..watched(2, "a1", &line) };
            copied.extra.insert(THERE.to_string(), serde_json::to_value(line.there_at("d1")).unwrap());
            assert_eq!(settled(copied, &line, 1).1, goes_over);
        }

        // Made without the line and on nothing: its count means nothing where
        // a has versions already. It goes beside them and says nothing.
        // What it said while it waited, before a had made those, is gone.
        let mut m = Manifest { parent: None, ..made(3, "a2", &line) };
        m.set_before(Some(Vv::new()), true);
        m.extra.insert(NO_BASE.to_string(), true.into());
        assert!(settle_queued(&mut m, &place, &line, "a", 2, &|_, _| false));
        assert_eq!((m.side, m.vv.is_empty(), m.info), (true, true, None));

        // Nobody can tell what it went on from, and the line has its very
        // saves: an older version is no newest one again. Beside a newest one
        // of them it stays another of its names, and other saves are a fork.
        let line = lineage::tests::line(&["b1", "b2 on b1"]);
        let first = |content: &str| Manifest { parent: None, vv: Vv::next([], "a", 0), content_hash: content.into(), ..made(1, "b2", &line) };
        let goes = |mut m: Manifest, view: &LineView| {
            settle_queued(&mut m, &place, view, "a", 0, &|_, _| false);
            (m.side, m.knows().is_some())
        };
        let said_of = |content: &str| {
            let mut blind = first(content);
            blind.extra.insert(NO_BASE.to_string(), true.into());
            let mut watched = first(content);
            watched.set_saw(Some("b1"));
            [first(content), blind, watched].map(|m| goes(m, &line))
        };
        assert_eq!(said_of("b1"), [(true, false); 3]);
        assert_eq!(said_of("b2"), [(false, true); 3]);
        assert_eq!(said_of("other"), [(false, true); 3]);
        // The user keeps such saves: made with the line at hand, it names the
        // version they are. A Switch's is one more newest version, as it was
        // told when it handed it over. And nobody can take b1 any more.
        let kept = Manifest { parent: Some("b1".into()), ..first("b1") };
        let of_a_switch = Manifest { device_id: "nx-1".into(), vv: Vv::next([], "nx-1", 0), ..first("b1") };
        let mut lost = line.clone();
        lost.snapshots[0].incomplete = Some(Default::default());
        assert_eq!([goes(kept, &line), goes(of_a_switch, &line), goes(first("b1"), &lost)], [(false, true); 3]);

        // Made on what 1.1.1 noted: what is in that one is told by the line.
        let line = lineage::tests::line(&["old a1", "old b1 on a1", "old a2 on b1"]);
        let m = Manifest { info: None, ..made(3, "a2", &line) };
        assert_eq!(settled(m.clone(), &line, 2).0, "null", "nor does it say anything");
        let mut m = m;
        m.set_knows(Some(Default::default()));
        assert_eq!(settled(m, &line, 2), said(r#"{"a":[[1,3]],"b":[[1,1]]}"#, "a1 b1 a2"));

        // It names none, but says what it was seen to go on from.
        let mut m = Manifest { parent: None, ..made(3, "a2", &line) };
        m.set_saw(Some("b1"));
        let mut found = m.clone();
        assert!(settle_queued(&mut found, &place, &line, "a", 2, &|_, _| false));
        assert_eq!((found.parent.as_deref(), found.saw(), as_it_goes_up(&found).saw()), (Some("b1"), Some("b1"), None));
        m.set_saw(Some("not there"));
        settle_queued(&mut m, &place, &line, "a", 2, &|_, _| false);
        assert_eq!((m.parent.as_deref(), as_it_goes_up(&m).saw()), (None, Some("not there")));

        // The device slept in the middle, and b1 was chosen over c1: that may be what
        // these went on from. Not where c1 was there before what was played here last.
        let line = lineage::tests::line(&["a1", "c1 on a1", "b1 on a1 over c1"]);
        let slept = |past: There| {
            let mut m = Manifest { parent: None, ..made(2, "c1", &line) };
            m.set_saw(Some("b1"));
            m.extra.insert(SLEPT.to_string(), serde_json::to_value(past).unwrap());
            settle_queued(&mut m, &place, &line, "a", 1, &|_, _| false);
            m.parent
        };
        assert_eq!([slept(line.there_at("a1")), slept(line.there_at("c1"))], [None, Some("b1".to_string())]);

        // Nor does it go on from b1 where that wouldn't do for what is on top of it
        // by now: an older save that was put back, or one that may have been given up
        // for b1, as somebody put e1 beside the history since. b1's very saves bring
        // nothing else.
        let line = lineage::tests::line(&["a1", "b1 on a1", "a2 on b1", "e1 on b1 beside"]);
        for (saves, last, goes_on) in [("x", "e1", true), ("a1", "e1", false), ("x", "a2", false), ("b1", "a2", true)] {
            let mut m = Manifest { parent: None, ..made(3, "a2", &line) };
            m.set_saw(Some("b1"));
            let later = decide::Local { content_hash: Some(saves.into()), there: line.there_at(last), ..decide::Local::default() };
            settle_queued(&mut m, &place, &line, "a", 2, &|_, given_up| given_up(&later));
            assert_eq!(m.parent.is_some(), goes_on, "{saves} on top, {last} seen");
        }
    }

    /// What this device noted of the saves of a version it made is for itself to
    /// settle where that goes, and nobody else reads it.
    #[test]
    fn what_was_noted_of_a_version_stays_here() {
        let place = Place { game: "g".into(), line: "main".into(), folders: Vec::new(), dirs: Vec::new() };
        let view = lineage::tests::line(&["a1", "b1 on a1", "c1 on a1 over b1 like a1 restored"]);
        // Played on from a1, beside which b1 was newest then.
        let made = |slept: bool| {
            let base = view.at("a1");
            let mut m =
                Manifest { device_id: "a".into(), parent: Some(base.id), vv: Vv::next([&base.vv], "a", 1), content_hash: "x".into(), ..Manifest::default() };
            m.set_knows(Some(base.knows));
            m.set_saw(Some("a1"));
            m.extra.insert(THERE.to_string(), serde_json::to_value(view.there_with("a1", "b1")).unwrap());
            if slept {
                m.extra.insert(SLEPT.to_string(), serde_json::json!({}));
            }
            settle_queued(&mut m, &place, &view, "a", 1, &|_, _| false);
            m
        };
        let of_c = [false, true].map(|slept| made(slept).vv.get("c"));
        assert_eq!(of_c, [1, 0], "b1 may have come while the device slept");
        for m in [made(false), made(true)] {
            let up = as_it_goes_up(&m);
            assert!(!m.extra.is_empty() && m.saw().is_some() && up.extra.is_empty() && up.saw().is_none());
        }
        // One that names none says what it went on from, for a later version to go
        // by. Not where the device slept: nobody else knows what came in meanwhile.
        let up = [false, true].map(|slept| as_it_goes_up(&Manifest { parent: None, ..made(slept) }));
        assert_eq!([up[0].saw(), up[1].saw()], [Some("a1"), None]);
    }

    /// What a version takes the place of was there before its saves, but for
    /// what its user gave up for it. And it says whether a program saw them come
    /// to be.
    #[test]
    fn what_a_version_says_of_how_its_saves_came_to_be() {
        let place = Place { game: "g".into(), line: "main".into(), folders: Vec::new(), dirs: Vec::new() };
        // The version a makes next, over those of `over`, of what a program saw
        // played on from `on`.
        let next = |view: &LineView, on: &str, over: &[&str]| {
            let base = view.at(on);
            let vvs = over.iter().map(|id| &view.get(id).unwrap().vv).chain([&base.vv]);
            let vv = Vv::next(vvs, "a", 3);
            let mut m =
                Manifest { device_id: "a".into(), parent: Some(base.id), vv, content_hash: "x".into(), trigger: "auto-exit".into(), ..Manifest::default() };
            m.set_knows(Some(base.knows));
            m.set_saw(Some(&base.content_hash));
            m
        };
        let unseen = |mut m: Manifest| {
            m.set_saw(None);
            m
        };
        let info = |view: &LineView, mut m: Manifest| {
            settle_queued(&mut m, &place, view, "a", 3, &|_, _| false);
            m.info.unwrap()
        };
        let says = |view: &LineView, m: Manifest| {
            info(view, m).before.map(|before| before.iter().map(|(device, n)| format!("{device}{n}")).collect::<Vec<_>>().join(" "))
        };
        let played = |view: &LineView, m: Manifest| info(view, m).played;
        let some = |said: &str| Some(said.to_string());
        let view = &lineage::tests::line(&["a1", "a2 on a1", "b1 on a1", "a3 on a2", "c1 on a1"]);
        assert_eq!(says(view, next(view, "a3", &[])), None);
        // Chosen over b1. What was played here before was there before, too.
        assert_eq!(says(view, next(view, "a3", &["b1"])), some("a3"));
        assert_eq!(says(view, next(view, "a2", &["b1"])), some("a3"));
        assert!(played(view, next(view, "a3", &[])) && played(view, next(view, "a2", &["b1"])));
        // Kept in a question as it was: it is as old as a2.
        let kept = Manifest { content_hash: "a2".into(), ..next(view, "a2", &["b1"]) };
        assert_eq!((says(view, kept.clone()), played(view, kept)), (some("a2"), false));
        // Went back to a2 or b1.
        let restored = |of: &str, over: &[&str]| Manifest { content_hash: of.into(), trigger: "restore".into(), ..next(view, of, over) };
        assert_eq!([says(view, restored("a2", &["a3"])), says(view, restored("b1", &["a3"]))], [some("a2"), some("a1 b1")]);
        assert!(!played(view, restored("a2", &["a3"])));
        // Nobody saw them played, or not from a3 on, or they are from a file: they
        // may be older than all of these, from elsewhere. That isn't the same as to
        // say nothing.
        let mut from_a2 = next(view, "a3", &[]);
        from_a2.set_saw(Some("a2"));
        let of_a_file = Manifest { trigger: "restore".into(), ..next(view, "a3", &["b1"]) };
        for m in [unseen(next(view, "a3", &[])), unseen(next(view, "a3", &["b1"])), from_a2, of_a_file] {
            assert_eq!((says(view, m.clone()), played(view, m)), (some(""), false));
        }
        // But they are as old as the line says, where it has the same.
        assert_eq!(says(view, unseen(Manifest { content_hash: "a2".into(), ..next(view, "a3", &["b1"]) })), some("a2"));
        // So they are where a program watched the session: a2 is in the place of a3,
        // somebody put it back while the game was open. Also where a2 is cleaned up.
        let put_back = Manifest { content_hash: "a2".into(), ..next(view, "a3", &[]) };
        for view in [view.clone(), view.let_go(&["a2"])] {
            assert_eq!((says(&view, put_back.clone()), played(&view, put_back.clone())), (some("a2"), false));
        }
        // Or what lies beside the history, where somebody gave it up. How old that is
        // nobody knows.
        let with_side = &lineage::tests::line(&["a1", "a2 on a1", "a3 on a2", "e1 on a1 beside"]);
        let from_beside = Manifest { content_hash: "e1".into(), ..next(with_side, "a3", &[]) };
        assert_eq!((says(with_side, from_beside.clone()), played(with_side, from_beside)), (some(""), false));
        // Steam Cloud took them to b, and b's went up before these. Here they were
        // seen as they were new.
        let brought = &lineage::tests::line(&["a1", "a2 on a1", "a3 on a2", "b1"]);
        let first = Manifest { content_hash: "b1".into(), ..next(brought, "a3", &[]) };
        assert_eq!([says(brought, first.clone()), says(brought, unseen(first.clone()))], [None, some("")]);
        assert!(played(brought, first.clone()) && !played(brought, unseen(first.clone())));
        // The device slept in the middle of that session: Steam may have put b's
        // here. No others, so new ones were played here all the same, as far as the
        // line goes. It doesn't say so: they may be as old as one that nobody
        // remembers.
        let asleep = |mut m: Manifest| {
            m.extra.insert(SLEPT.to_string(), serde_json::json!({}));
            m
        };
        let slept = [asleep(first.clone()), asleep(next(brought, "a3", &[]))];
        assert_eq!(slept.map(|m| (says(brought, m.clone()), played(brought, m))), [(some(""), false), (None, false)]);
        // b1 was there already when a was last at a3 with nothing new: it was copied
        // in by hand. Not where that is noted from before b1.
        let noted = |mut m: Manifest, at: &str| {
            m.extra.insert(THERE.to_string(), serde_json::to_value(brought.there_at(at)).unwrap());
            m
        };
        assert_eq!(["a3", "b1"].map(|at| played(brought, noted(first.clone(), at))), [true, false]);
        // Nobody can tell where the one it names is gone, nor of one that names
        // none: its name says so.
        assert_eq!(says(&view.forget(&["a3"]), next(view, "a3", &[])), some(""));
        assert_eq!(says(view, Manifest { parent: None, ..unseen(next(view, "a3", &["b1"])) }), None);

        // The same saves once more: what was given up for them before that still
        // was. Also where they name another one (a memory card came back).
        let view = &lineage::tests::line(&["a1", "a2 on a1", "c1 on a1", "b1 on a2 over c1 like a2 restored", "c2 on b1"]);
        let again = |on: &str, over: &[&str]| Manifest { content_hash: "a2".into(), ..next(view, on, over) };
        assert_eq!([says(view, again("b1", &["c2"])), says(view, again("c2", &[]))], [some("a2"), some("a2")]);
        assert_eq!(says(&view.forget(&["a2"]), again("b1", &["c2"])), some("a2"));
        assert!(!played(view, again("c2", &[])));

        // b's came from Steam Cloud, c saw them played on a1 and here they were put
        // in by hand: all this one takes the place of was there before them, as c
        // says. It says that, and not that anybody saw them come to be here.
        let view = &lineage::tests::line(&["a3", "b1", "c1 on a3 like b1"]);
        let like_b1 = Manifest { content_hash: "b1".into(), ..next(view, "a3", &[]) };
        let by_hand = unseen(like_b1.clone());
        assert_eq!((says(view, by_hand.clone()), played(view, by_hand)), (None, false));
        // Nor does it where they were put in while the game was played here: c saw
        // them come to be, so they are from there. Also where c1 is cleaned up.
        for view in [view.clone(), view.let_go(&["c1"])] {
            assert!(!played(&view, like_b1.clone()));
        }
        assert!(played(&view.forget(&["c1"]), like_b1));

        // It was in the cloud for a moment, before all of it was, and left again. Since
        // then c uploaded the same saves, and was seen to play them on from a1. These
        // are from there, so they are as old as c says, whatever this one said then.
        let view = &lineage::tests::line(&["a1", "b1 on a1", "a2 on b1 like x", "c1 on a1 like x"]).let_go(&["a2"]);
        let again = Manifest { id: "a2".into(), ..next(view, "b1", &[]) };
        assert_eq!((says(view, again.clone()), played(view, again)), (some("a1 c1"), false));

        // Another device made a copy of what it went on from meanwhile, over c1.
        // It goes on from that as well, so the user gave nothing up for it.
        let view = &lineage::tests::line(&["a1", "a2 on a1", "a3 on a2", "c1 on a1", "b1 on a3 over c1 like a3 restored"]);
        let mut m = next(view, "a3", &[]);
        m.extra.insert(THERE.to_string(), serde_json::to_value(view.there_at("c1")).unwrap());
        let mut settled = m.clone();
        settle_queued(&mut settled, &place, view, "a", 3, &|_, _| false);
        assert!(settled.vv.contains(&view.get("b1").unwrap().vv));
        assert_eq!(says(view, m), None);
    }

    /// What waits is one chain: a device left each version of it that has a later
    /// one on top of which nobody saw that it goes on from there, or which may have
    /// been given up.
    #[test]
    fn what_waits_is_one_chain() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", tmp.path());
        let mut chain: Vec<Manifest> = Vec::new();
        for saves in ["x", "y", "z"] {
            let on = chain.last();
            let mut m = Manifest {
                v: v2::LAYOUT,
                id: ulid::Ulid::new().to_string(),
                device_id: "a".into(),
                created_at: Utc::now() + chrono::Duration::seconds(chain.len() as i64),
                parent: on.map(|on| on.id.clone()),
                content_hash: saves.into(),
                ..Manifest::default()
            };
            m.set_saw(on.map(|on| on.content_hash.as_str()));
            chain.push(m);
        }
        // Which of the three were left, once the last is `last`, where the saves of
        // these were given up.
        let left = |last: &dyn Fn(&mut Manifest), gave_up: &[&str]| {
            let mut now = chain.clone();
            last(&mut now[2]);
            now.iter().for_each(|m| saves::stage(m, &[], &queue_dir("g")).unwrap());
            let given_up = |later: &decide::Local| {
                assert_eq!(later.made, now.iter().map(|m| m.content_hash.clone()).collect::<Vec<_>>());
                gave_up.contains(&later.content_hash.as_deref().unwrap())
            };
            now.iter().filter(|m| left_since("g", None, m, &given_up)).map(|m| m.content_hash.clone()).collect::<Vec<_>>().join(" ")
        };
        let as_it_is = |_: &mut Manifest| {};
        assert_eq!(["", "x", "z", "y"].map(|gave_up| left(&as_it_is, &[gave_up])), ["", "", "x y", "x"]);
        // Nobody saw what the last goes on from, or it was something else. With the
        // very saves of the one before that is no matter.
        assert_eq!(left(&|m| m.set_saw(None), &[]), "x y");
        assert_eq!(left(&|m| m.set_saw(Some("w")), &[]), "x y");
        let the_same = |m: &mut Manifest| {
            m.content_hash = "y".into();
            m.set_saw(None);
        };
        assert_eq!(left(&the_same, &[]), "");
        // What was put aside is on top of none.
        let aside = |m: &mut Manifest| {
            m.side = true;
            m.set_saw(None);
        };
        assert_eq!(left(&aside, &["z"]), "");
    }

    /// The version made on this device is offered before the others, unless
    /// the saves here stand for it. None do once they are gone, and what is
    /// played without them goes over that one.
    #[test]
    fn which_of_the_newest_is_offered_first() {
        let line = lineage::tests::line(&["a1", "b1 on a1", "c1 on a1"]);
        let first = |at: Option<&str>, here: Option<&str>| {
            let local = decide::Local { content_hash: here.map(Into::into), base: at.map(|id| line.at(id)), ..Default::default() };
            other_side(&line, &local, "b").unwrap()
        };
        assert_eq!([first(Some("b1"), Some("b1")), first(Some("b1"), Some("x")), first(None, Some("b1"))], ["c1"; 3]);
        assert_eq!([first(Some("b1"), None), first(None, None), first(Some("a1"), Some("a1")), first(Some("c1"), Some("c1"))], ["b1"; 4]);
    }

    /// What decides by the queue reads it whole: a file it can't read now
    /// (a folder of the same name stands in for one another program has
    /// open) is an error there, while the list of what waits leaves it out.
    /// A file that reads but is no version (0.6 cut short in the middle of
    /// writing one) is none, as ever, and no queue is an empty one.
    #[test]
    fn what_can_be_read_of_the_queue() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", tmp.path());
        assert!(queued("g").unwrap().is_empty());
        let m = Manifest { v: v2::LAYOUT, id: ulid::Ulid::new().to_string(), device_id: "here".into(), created_at: Utc::now(), ..Default::default() };
        saves::stage(&m, &[], &queue_dir("g")).unwrap();
        let half = ulid::Ulid::new().to_string();
        std::fs::write(queue_dir("g").join(format!("{half}.json")), br#"{"id":""#).unwrap();
        let ids = |q: Vec<(Manifest, bool)>| q.into_iter().map(|(m, _)| m.id).collect::<Vec<_>>();
        assert_eq!(ids(queued("g").unwrap()), [m.id.as_str()]);
        assert!(queued_one("g", &half).unwrap().is_none());
        let held = ulid::Ulid::new().to_string();
        std::fs::create_dir(queue_dir("g").join(format!("{held}.json"))).unwrap();
        assert!(queued("g").is_err());
        assert!(queued_one("g", &held).is_err());
        assert_eq!(queued_one("g", &m.id).unwrap().map(|(q, _)| q.id), Some(m.id.clone()));
        assert!(queued_one("g", &ulid::Ulid::new().to_string()).unwrap().is_none());
        assert_eq!(ids(listed("g")), [m.id.as_str()]);
    }

    /// A version that waits after all is in the queue, but the program ended
    /// before the state said so. Its count was noted when it began to go
    /// up: the next program still finds out that this device is at it.
    #[test]
    fn a_version_moved_into_the_queue_is_caught_up() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", tmp.path());
        let mut m = Manifest {
            v: v2::LAYOUT,
            id: ulid::Ulid::new().to_string(),
            vv: Vv::next([], "here", 3),
            parent: Some("before".into()),
            device_id: "here".into(),
            created_at: Utc::now(),
            content_hash: "hash".into(),
            ..Default::default()
        };
        m.extra.insert(snapshot::SCANNED.to_string(), serde_json::json!({}));
        let st = GameState { counter: 4, last_synced_id: Some("before".into()), ..Default::default() };
        state::update_game("g", |g| *g = st.clone()).unwrap();
        saves::stage(&m, &[], &queue_dir("g")).unwrap();
        catch_up("g").unwrap();
        let now = state::game("g");
        assert_eq!((now.last_synced_id.as_ref(), now.counter, &now.pending), (Some(&m.id), 4, &vec![m.id.clone()]));

        // Once it waits and this device is at it, nothing more is caught up.
        // Nor when this device went back to the version before it since: the
        // user took that one back, and this one still waits.
        let back = GameState { last_synced_id: Some("before".into()), ..now.clone() };
        for as_it_is in [now, back] {
            state::update_game("g", |g| *g = as_it_is.clone()).unwrap();
            catch_up("g").unwrap();
            assert_eq!(serde_json::to_value(state::game("g")).unwrap(), serde_json::to_value(&as_it_is).unwrap());
        }
    }
}
