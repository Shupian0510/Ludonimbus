//! The queue: versions of this device that wait for the cloud
//! (`pending/<game>/`), each complete on this device, and how a new version
//! gets there ([`stage_local`] for the saves here, [`queue_files`] for files
//! handed to this device). A device counts as synced to a version from the
//! moment it is in the queue, so the line it decides by is the cloud's with
//! the queue on top ([`with_queue`]). Uploading what waits is the next part,
//! `publish`.

use super::carry::known_base;
use super::watched::{base_unread, left_unseen, seen_before, Seen};
use super::{base_vv, log, note_synced, platform, remember_base, Ctx, COMMENT};
use crate::cloud::decide;
use crate::cloud::known::Known;
use crate::cloud::line::LineView;
use crate::cloud::saves::{self, Draft, Place};
use crate::cloud::v2::{self, FileRef, IndexEntry, Manifest, Origin};
use crate::cloud::{self, library, line, packs, OpenLine};
use crate::config::{self, GameEntry};
use crate::moment;
use crate::paths;
use crate::snapshot::{self, LocalState, SnapshotMeta, Trigger};
use crate::state::{self, GameState, Synced};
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

/// What the device had synced last as it made a version that may go beside the history,
/// this one or one that names none it went on from ([`Synced`]; nothing when it never
/// had): where it is again then ([`back_from`]). Never goes up either.
const WAS_AT: &str = "wasAt";

/// Steam Cloud keeps the saves a version was made of, and the device slept in the
/// session that made them ([`decide::Local::slept`]). Nobody watched that, then: not every
/// device whose saves Steam may have brought has a record that says so. Only where nobody
/// gave up anything for the newest version, and no record says so either, does it go on
/// from that ([`find_what_it_saw`]). This is settled once the line is at hand, however long
/// the version waits, and anew at each try ([`as_it_waits`]). Never goes up.
const SLEPT: &str = "slept";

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
/// it yet, so it may still change. By the next try the line may be another:
/// what stays in the queue of this is [`as_it_waits`]. `device` is this device.
///
/// - It is labelled with the game and line as they are now (the cloud may
///   have been upgraded since it was made).
/// - A version made with no base ([`NO_BASE`], [`counted_blind`]) goes beside
///   the history when the line has no place for it ([`placed`]): its vector
///   can't be compared with those of the line, and the user hasn't chosen
///   between its saves and the line's. Nothing of it is lost: it is in the
///   cloud like any version beside the history, and this device, which was
///   at it, is where it was before ([`back_from`]): the next sync asks whose
///   saves to keep when those here differ from the line's.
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
/// `went_up`: [`GameState::went_up`]. `left`: [`left_since`]. `brings`:
/// [`steam_brings`](super::watched::steam_brings).
pub(super) fn settle_queued(m: &mut Manifest, place: &Place, view: &LineView, device: &str, went_up: u64, left: Left, brings: &dyn Fn() -> bool) {
    m.game = place.game.clone();
    m.line = place.line.clone();
    let is_older = is_an_older_one(m, view, device);
    find_what_it_saw(m, view, left, brings);
    let no_base = m.extra.remove(NO_BASE).is_some() || counted_blind(m, view, device);
    if !m.is_side() && (is_older || no_base && !placed(m, view)) {
        m.side = true;
        m.vv = Vv::new();
        m.set_knows(None);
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
}

/// `m` as it stays in the queue until it is in the cloud, where it would go up as `fit`
/// ([`settle_queued`]). That may break off, and by the next try Steam may have brought another
/// device's after all, or another version may be the newest. So what goes by the line of this
/// moment isn't written down, and is judged anew then: whether somebody watched ([`SLEPT`]),
/// whether it has a place without a base ([`NO_BASE`]), what it went on from where it names none,
/// and what it goes over. Two things are: that it goes beside the history, as this device is where
/// it was before from then on ([`back_from`]), and the vector of one that had none, as later ones
/// count on from it.
pub(super) fn as_it_waits(m: &Manifest, fit: &Manifest) -> Manifest {
    let mut waits = fit.clone();
    if !fit.is_side() {
        (waits.parent, waits.info) = (m.parent.clone(), m.info.clone());
        if !m.vv.is_empty() {
            waits.vv = m.vv.clone();
        }
    }
    let marks = if fit.is_side() { &[SLEPT][..] } else { &[SLEPT, NO_BASE] };
    waits.extra.extend(marks.iter().filter_map(|mark| Some((mark.to_string(), m.extra.get(*mark)?.clone()))));
    waits
}

/// The saves of `m`, a version that waits, when they went on from `base`: as
/// [`super::watched::local_in`] says it of the saves here.
fn as_local(m: &Manifest, base: Option<decide::Base>) -> decide::Local {
    let watched = base.as_ref().is_some_and(|b| m.saw() == Some(b.content_hash.as_str()));
    decide::Local { content_hash: Some(m.content_hash.clone()), base, watched, slept: m.extra.contains_key(SLEPT), ..decide::Local::default() }
}

/// `m` names none it went on from, but says what its saves were seen to go
/// on from ([`Manifest::saw`]): the newest version, where it is the only one and has
/// exactly that, is the one it went on from ([`decide::seen_as`]). Not found by the time
/// it goes up, that goes up too, for a later version to go by.
///
/// Not when what this device has by now may have been put back by hand, or given
/// up for that very version (`left`, [`left_since`]): it would go over that one
/// with `m`. All that waits is one chain. `m` becomes one more newest version then,
/// next to that one, and somebody chooses. Nor when the device slept ([`SLEPT`]) and
/// Steam may have brought others (`brings`), or just what was given up for that one
/// ([`may_be_on`]).
fn find_what_it_saw(m: &mut Manifest, view: &LineView, left: Left, brings: &dyn Fn() -> bool) {
    let saw = m.saw().filter(|_| m.parent.is_none());
    let Some(s) = saw.and_then(|hash| decide::seen_as(hash, &m.content_hash, view)) else { return };
    let chosen = !view.is_just_next(s);
    let goes_on = match m.extra.contains_key(SLEPT) {
        true => may_be_on(m, s, chosen, view) && !brings(),
        false => !left(m, chosen),
    };
    if goes_on {
        m.parent = Some(s.id.clone());
    }
}

/// Whether `m`, made in a session in which the device slept, may go on from `s`, the newest
/// version, by what the device was at before ([`WAS_AT`]): that very one; or its own, where
/// it had synced nothing; or one that Steam brought it, where nobody can have given up
/// anything for that (not `chosen`: [`LineView::is_just_next`]). Another device may have gone
/// back to the same saves meanwhile, over just what Steam brought into that session, and has
/// no record yet that says so. Not when what it was at isn't noted, can't be read, or is gone.
fn may_be_on(m: &Manifest, s: &IndexEntry, chosen: bool, view: &LineView) -> bool {
    let was = m.extra.get(WAS_AT).and_then(|was| serde_json::from_value::<Synced>(was.clone()).ok());
    was.is_some_and(|was| match was.id {
        Some(id) => id == s.id || !chosen && view.get(&id).is_some(),
        None => s.device_id == m.device_id,
    })
}

/// `m`, whose manifest is in the cloud by now, as that says it (`there`): it doesn't
/// change any more. An upload that broke off after that is only finished.
pub(super) fn as_it_went_up(m: &Manifest, there: &IndexEntry) -> Manifest {
    let mut m = Manifest { parent: there.parent.clone(), vv: there.vv.clone(), info: there.info.clone(), ..m.clone() };
    m.extra.remove(SLEPT);
    m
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
    for only_here in [SLEPT, WAS_AT, NO_BASE] {
        m.extra.remove(only_here);
    }
    m
}

/// Whether the user had begun the game `key` anew when the version was made that this
/// device (`st`) is at, or the first that waits, and nobody has chosen between that and
/// the others of the line `view`. The state says so no more ([`GameState::anew`]), until
/// that one goes beside the history ([`back_from`]). It is made with no base
/// ([`NO_BASE`]), and waits, or has a place in the line ([`placed`]) as one of several
/// newest ones: what is kept here of it says it then ([`known_base`]).
pub(super) fn made_anew(key: &str, st: &GameState, view: &LineView) -> bool {
    let no_base = |m: &Manifest| m.extra.contains_key(NO_BASE);
    let waits = listed(key).into_iter().map(|(m, _)| m).find(no_base);
    let is_one_of_several = || view.heads.len() > 1 && view.head_entries().any(|h| Some(&h.id) == st.last_synced_id.as_ref());
    let went_up = || known_base(key, st).filter(no_base);
    waits.or_else(|| is_one_of_several().then(went_up).flatten()).is_some_and(|m| was_at(&m).anew)
}

/// What the device that made `m` was at ([`WAS_AT`]).
fn was_at(m: &Manifest) -> Synced {
    m.extra.get(WAS_AT).and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default()
}

/// The same for a version made while the device was at `m`. `anew`: the user had begun
/// the game anew ([`GameState::anew`]) after `m` was made.
fn was_before(m: &Manifest, anew: bool) -> Synced {
    let was = was_at(m);
    Synced { anew: was.anew || anew, ..was }
}

/// What `m` knows, with the line at hand, as it may not have been when it was
/// made: also what the version it went on from has in it by the line's own
/// word, and all of this device's up to itself where it has the last of those
/// that went up. Another device may have made the one it went on from newest
/// again meanwhile: `m` takes the place of that copy too, by the same rule as the
/// saves here at any sync ([`decide::goes_on_from_a_copy`], with what was noted when
/// it was made, [`as_local`]), so that it makes no difference to have waited. Only where
/// the device slept it does ([`SLEPT`]).
///
/// Not when this device is somewhere else by now, and nobody saw how it got
/// there or the cloud had that before (`left`, [`left_since`]): that goes over
/// whatever `m` goes over.
fn know_the_line(m: &mut Manifest, view: &LineView, went_up: u64, left: Left) {
    let Some(mut knows) = m.knows().cloned() else { return };
    let others = view.snapshots.iter().filter(|s| s.id != m.id).map(|s| &s.vv);
    let last = vv::max_count(others, &m.device_id).max(went_up);
    let n = m.vv.get(&m.device_id);
    // Of one that names none nobody can tell, and the name alone says that. The
    // one it names may be gone.
    if let Some(on) = m.parent.as_deref().and_then(|p| view.get(p)) {
        let base = decide::Base::of(on, view);
        knows.join(&base.knows);
        let view = view.usable();
        if decide::goes_on_from_a_copy(&as_local(m, Some(base)), &view) && !left(m, true) {
            for copy in view.head_entries() {
                m.vv.join(&copy.vv);
                knows.join(&view.known(&copy.id));
            }
        }
    }
    m.set_knows(Some(knows.go_on(&m.device_id, n, last)));
}

/// [`left_since`] of a waiting version, and whether what it would go over is `chosen`.
pub(super) type Left<'a> = &'a dyn Fn(&Manifest, bool) -> bool;

/// Whether this device left the waiting version `m` of `key` in a way that
/// keeps `m` from going over a copy of what it went on from. A later one of
/// the queue, or the saves here now ([`left_unseen`]), are on top of it, or on
/// top of one that is, and nobody saw that, or the cloud (`view`) had those before
/// ([`LineView::ever_had`]; what waits here is not what the cloud had).
///
/// `chosen`: somebody may have given up others for what `m` would go over. Then a later one
/// in which the device slept counts as not seen, as it does for itself ([`SLEPT`]). It may
/// name none, and is on top of what the device was at then, or of the one before it.
///
/// Reads both, so it is for who has to know. What can't be read now counts as
/// that.
pub(super) fn left_since(key: &str, game: Option<&GameEntry>, m: &Manifest, chosen: bool, view: &LineView, brings: &dyn Fn() -> bool) -> bool {
    let Ok(queue) = queued(key) else { return true };
    let waiting: Vec<&str> = queue.iter().map(|(m, _)| m.id.as_str()).collect();
    let had = |content_hash: &str| view.ever_had_besides(content_hash, &waiting);
    let mut left: Vec<String> = left_unseen(key, game, &had, brings).into_iter().collect();
    // From the last one back, as each comes after the one it is on.
    for (i, (next, _)) in queue.iter().enumerate().rev().filter(|(_, (next, _))| !next.is_side()) {
        let slept = next.extra.contains_key(SLEPT);
        let before = || was_at(next).id.or_else(|| queue[..i].iter().rfind(|(on, _)| !on.is_side()).map(|(on, _)| on.id.clone()));
        let names = next.parent.clone().or_else(|| before().filter(|_| slept && chosen));
        let Some((on, _)) = queue.iter().find(|(on, _)| Some(&on.id) == names.as_ref()) else { continue };
        let same = next.content_hash == on.content_hash;
        let seen = next.saw() == Some(on.content_hash.as_str()) && !(slept && (chosen || brings()));
        if left.contains(&next.id) || (!same && (!seen || had(&next.content_hash))) {
            left.push(on.id.clone());
        }
    }
    left.contains(&m.id)
}

/// Whether `m`, a version of this device (`device`) that names none it went on
/// from, holds the very saves of a version of the line `view` that has newer
/// ones after it, or of one of several newest while another of those is this
/// device's own, which it would take the place of by its count. They are that
/// version, here since before this device synced or put back by Steam, also when
/// they were seen to go on from others ([`Manifest::saw`]), and no new one, as where
/// the line is at hand ([`decide::beside`]). Such a version was made without it. Made
/// with it, because the user wants these saves to be the newest again, it knows the
/// newest one they were chosen over ([`decide::over`], [`decide::settle`]).
fn is_an_older_one(m: &Manifest, view: &LineView, device: &str) -> bool {
    if m.device_id != device || m.parent.is_some() {
        return false;
    }
    let view = view.usable();
    let Some(same) = decide::version_of(&m.content_hash, &view) else { return false };
    let chosen_over = |h: &IndexEntry| m.knows().is_some_and(|knows| knows.has(h.own().0, h.own().1));
    let is_newest = view.head_entries().any(|h| h.id == same.id);
    let goes_over_own = || view.head_entries().any(|h| h.device_id == device && h.content_hash != m.content_hash);
    !view.head_entries().any(chosen_over) && (!is_newest || goes_over_own())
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
pub(super) fn settle_in_turn(m: &mut Manifest, aside: &mut Vec<String>, settle: impl FnOnce(&mut Manifest)) {
    let was_side = m.is_side();
    if !was_side && m.parent.as_ref().is_some_and(|p| aside.contains(p)) {
        m.extra.insert(NO_BASE.to_string(), true.into());
    }
    settle(m);
    if !was_side && m.is_side() {
        aside.push(m.id.clone());
    }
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
/// in between. And where `m` was made is where the device was before any of
/// them ([`WAS_AT`]).
pub(super) fn mark_built_on(key: &str, m: &Manifest) -> Result<()> {
    for (mut next, _) in queued(key)? {
        let is_on_it = next.parent.as_ref() == Some(&m.id) && !next.is_side() && !next.extra.contains_key(NO_BASE);
        if is_on_it || was_at(&next).id.as_ref() == Some(&m.id) {
            if is_on_it {
                next.extra.insert(NO_BASE.to_string(), true.into());
            }
            next.extra.insert(WAS_AT.to_string(), serde_json::to_value(was_before(m, was_at(&next).anew))?);
            crate::util::atomic_write(&queue_dir(key).join(format!("{}.json", next.id)), &serde_json::to_vec(&next)?)?;
        }
    }
    Ok(())
}

/// The line as it will be once what waits in the queue is uploaded. This
/// device (`device`) is at one of those versions, so this is the line it
/// decides by. An error when a version of the queue can't be read now
/// ([`queued`]). `game`: the game `key` here, where the caller has it. `brings`:
/// [`steam_brings`](super::watched::steam_brings).
pub(super) fn with_queue(view: &LineView, place: &Place, key: &str, game: Option<&GameEntry>, device: &str, brings: &dyn Fn() -> bool) -> Result<LineView> {
    let queue = queued(key)?;
    let mut seen = view.clone();
    let went_up = state::game(key).went_up();
    let mut aside = Vec::new();
    for (m, _) in &queue {
        if seen.get(&m.id).is_none() {
            let mut m = m.clone();
            mark_if_on_no_base(&queue, &mut m, &seen, device);
            let left = |m: &Manifest, chosen: bool| left_since(key, game, m, chosen, &seen, brings);
            settle_in_turn(&mut m, &mut aside, |m| settle_queued(m, place, &seen, device, went_up, &left, brings));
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
fn note_made(g: &mut GameState, m: &Manifest, left_out: &[String]) {
    note_synced(g, &at(m), &m.device_name, &m.device_id, left_out);
}

/// Version `m`, which this device is at, went beside the history for want of a base:
/// it is at what it was at before ([`WAS_AT`]), and the saves here don't go on from that
/// ([`GameState::apart`]), whether or not the user said so ([`GameState::anew`]). One that
/// was at none compares them with the line as on a first sync.
pub(super) fn back_from(g: &mut GameState, m: &Manifest) {
    let to = was_at(m);
    // What `m` took along from there isn't here either way.
    g.left_out = g.left_out.take().zip(to.id.clone()).map(|(l, of)| state::LeftOut { of, ..l });
    let begun = g.anew;
    g.set_synced(to);
    g.anew |= begun;
    g.apart = !g.anew && g.last_synced_id.is_some();
    g.watched = None;
    g.was_steams = false;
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
    let at = st.base();
    let next = |m: &Manifest| uncounted(m, &st) && at.as_ref().is_some_and(|at| m.parent.as_ref() == Some(&at.id));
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
        return Ok(());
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
        true => state::update_game(key, |g| waits(g, &m.id)),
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
        let blind = st.base().is_none();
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
    /// [`WAS_AT`], where that is asked for.
    was_at: Option<Synced>,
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
    if let Some(was_at) = noted.was_at {
        manifest.extra.insert(WAS_AT.to_string(), serde_json::to_value(was_at)?);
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
    if noted.saw.is_some_and(|saw| saw.slept) {
        manifest.extra.insert(SLEPT.to_string(), true.into());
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
        true => state::update_game(&game.key, |g| waits(g, &manifest.id))?,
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
    // One that goes beside the history, or is there, is none to be at.
    let goes_beside = |m: &Manifest| m.is_side() || m.extra.contains_key(NO_BASE);
    let beside = || queue.iter().find(|(m, _)| goes_beside(m) && Some(&m.id) == st.last_synced_id.as_ref());
    let was_at = (!shot.side && (no_base || parent.is_none())).then(|| beside().map_or_else(|| st.synced(), |(m, _)| was_before(m, st.anew)));
    let view = &with_queue(view, place, &game.key, Some(game), device.0, &|| true)?;
    let vv = if shot.side { base_vv(st, view) } else { decide::next_vv(&bases, view, device.0, st.counter) };
    if !shot.side && parent.is_none() && st.base().is_some() {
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
    let noted = Noted { saw: seen_before(game, st, local, draft.parent.is_some()), was_at };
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
        let view = with_queue(&line.view, &line.place, f.key, None, "", &|| true)?;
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
        // One whose manifest can't get into the queue (a folder has its name
        // there) isn't noted either: the saves here are still to be uploaded.
        let stuck = version(6);
        saves::stage(&stuck, &[], &dir).unwrap();
        std::fs::create_dir(queue_dir("g").join(format!("{}.json", stuck.id))).unwrap();
        assert!(queue_aside("g", &dir, &stuck, &[]).is_err());
        assert_eq!(said(&state::game("g")), said(&wanted));
    }

    /// What a version that waits says of what is in it, and what it takes the place of,
    /// is completed by the line it is about to join.
    #[test]
    fn what_waits_is_completed_by_the_line() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", tmp.path());
        let place = Place { game: "g".into(), line: "main".into(), folders: Vec::new(), dirs: Vec::new() };
        // The `n`th version of a, made on `on` when a knew that one and its own,
        // and what it says once `view` is at hand: what is in it, and what it
        // takes the place of.
        let made = |n: u64, on: &str, view: &LineView| {
            let base = view.at(on);
            let mut m = Manifest {
                id: format!("a{n}"),
                device_id: "a".into(),
                parent: Some(base.id),
                vv: Vv::next([&base.vv], "a", n - 1),
                content_hash: "x".into(),
                ..Manifest::default()
            };
            m.set_knows(Some(base.knows));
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
            settle_queued(&mut m, &place, view, "a", went_up, &|_, _| false, &|| true);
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
        // Not where this device left it since.
        let mut left = watched(3, "a1", &line);
        settle_queued(&mut left, &place, &line, "a", 2, &|_, _| true, &|| true);
        assert_eq!(over(&left, &line), "a1 a2");
        // Nor where the cloud had these saves.
        assert_eq!(settled(Manifest { content_hash: "a2".into(), ..watched(3, "a1", &line) }, &line, 2).1, "a1 a2");
        // So did c, at the same time.
        let line = lineage::tests::line(&["a1", "a2 on a1", "b1 on a1 over a2 like a1 restored", "c1 on a1 over a2 like a1 restored"]);
        assert_eq!(settled(watched(3, "a1", &line), &line, 2), said(r#"{"a":[[1,3]],"b":[[1,1]],"c":[[1,1]]}"#, "a1 a2 b1 c1"));
        // The session went on from other saves than those it names.
        let mut other = made(3, "a1", &line);
        other.set_saw(Some("a2"));
        assert_eq!(settled(other, &line, 2).1, "a1 a2");

        // Made without the line and on nothing: its count means nothing where
        // a has versions already. It goes beside them and says nothing.
        let mut m = Manifest { parent: None, ..made(3, "a2", &line) };
        m.extra.insert(NO_BASE.to_string(), true.into());
        settle_queued(&mut m, &place, &line, "a", 2, &|_, _| false, &|| true);
        assert_eq!((m.side, m.vv.is_empty(), m.info), (true, true, None));

        // Nobody can tell what it went on from, and the line has its very
        // saves: an older version is no newest one again. Beside a newest one
        // of them it stays another of its names, and other saves are a fork.
        let line = lineage::tests::line(&["b1", "b2 on b1"]);
        let first = |content: &str| {
            let mut m = Manifest { parent: None, vv: Vv::next([], "a", 0), content_hash: content.into(), ..made(1, "b2", &line) };
            m.set_knows(Some(Known::default()));
            m
        };
        let goes = |mut m: Manifest, view: &LineView| {
            settle_queued(&mut m, &place, view, "a", 0, &|_, _| false, &|| true);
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
        // The user keeps such saves over b2: made with the line at hand, it says so. A Switch's is one more newest version, as it was
        // told when it handed it over. And nobody can take b1 any more.
        let mut kept = first("b1");
        kept.set_knows(Some(line.known("b2")));
        let of_a_switch = Manifest { device_id: "nx-1".into(), vv: Vv::next([], "nx-1", 0), ..first("b1") };
        let mut lost = line.clone();
        lost.snapshots[0].incomplete = Some(Default::default());
        assert_eq!([goes(kept, &line), goes(of_a_switch, &line), goes(first("b1"), &lost)], [(false, true); 3]);

        // Made on what 1.1.1 noted: what is in that one is told by the line.
        let line = lineage::tests::line(&["old a1", "old b1 on a1", "old a2 on b1"]);
        let mut m = Manifest { info: None, ..made(3, "a2", &line) };
        m.set_knows(Some(Default::default()));
        assert_eq!(settled(m, &line, 2), said(r#"{"a":[[1,3]],"b":[[1,1]]}"#, "a1 b1 a2"));

        // It names none, but says what it was seen to go on from. That is the newest,
        // or nobody can tell.
        let found = |saw: &str, saves: &str, left: bool| {
            let mut m = Manifest { parent: None, content_hash: saves.into(), ..made(3, "a2", &line) };
            m.set_saw(Some(saw));
            settle_queued(&mut m, &place, &line, "a", 2, &|_, _| left, &|| true);
            m.parent.unwrap_or_default()
        };
        assert_eq!(found("a2", "x", false), "a2");
        assert_eq!([("b1", "x", false), ("a2", "b1", false), ("a2", "x", true)].map(|(saw, saves, left)| found(saw, saves, left)), [""; 3]);

        // Where the device slept: from the very one it was at, from its own where it had synced
        // none, and from one that Steam brought it where nobody gave up anything for that. Not
        // where what it was at isn't noted, can't be read or is gone, nor where Steam may have
        // brought others.
        let goes_on_in = |line: &LineView, was_at: Option<serde_json::Value>, brings: bool| {
            let newest = line.head_entries().last().unwrap();
            let mut m = Manifest { parent: None, ..made(9, &newest.id, line) };
            m.set_saw(Some(&newest.content_hash));
            m.extra.insert(SLEPT.to_string(), true.into());
            m.extra.extend(was_at.map(|was_at| (WAS_AT.to_string(), was_at)));
            settle_queued(&mut m, &place, line, "a", 2, &|_, _| true, &|| brings);
            m.parent.as_ref() == Some(&newest.id)
        };
        let goes_on = |line: &[&str], was_at, brings| {
            let mut line = lineage::tests::line(line);
            line.snapshots.iter_mut().zip(0..).for_each(|(s, after)| s.created_at += chrono::Duration::seconds(after));
            goes_on_in(&line, was_at, brings)
        };
        let at = |id: &str| Some(serde_json::json!({ "id": id }));
        let (next, back) = (["a1", "b1 on a1"], ["a1", "c1 on a1", "b1 on a1 over c1 like a1 restored"]);
        assert_eq!([at("b1"), at("a1")].map(|was| (goes_on(&next, was.clone(), false), goes_on(&next, was, true))), [(true, false); 2]);
        assert_eq!([at("b1"), at("a1"), at("gone")].map(|was| goes_on(&back, was, false)), [true, false, false]);
        let unknown = || [None, Some("?".into()), Some(serde_json::json!({ "id": 1 })), at("gone"), Some(serde_json::json!({}))];
        assert_eq!(unknown().map(|was| goes_on(&next, was, false)), [false; 5]);
        assert_eq!(unknown().map(|was| goes_on(&["b1", "a1 on b1"], was, false)), [false, false, false, false, true]);
        // Somebody kept it over another one, brought older saves back, put one aside for it, or
        // deleted the one after it. What was put aside or let go before it is no matter.
        let kept = ["a1", "c1 on a1", "b1 on a1 over c1"];
        for (line, goes_over) in
            [(kept, false), (["a1", "c1 on a1", "b1 on c1 like a1"], false), (["a1", "b1 on a1", "c1 beside"], false), (["a1", "c1 beside", "b1 on a1"], true)]
        {
            assert_eq!([at("b1"), at("a1")].map(|was| goes_on(&line, was, false)), [true, goes_over], "{line:?}");
        }
        let line = lineage::tests::line(&["a1", "b1 on a1", "b2 on b1", "c1 on b2"]);
        let deleted = LineView { trashed: vec![line.get("c1").unwrap().clone()], ..line.forget(&["c1"]) };
        for (line, goes_over) in [(line.let_go(&["c1"]), false), (deleted, false), (line.forget(&["c1"]), true), (line.forget(&["c1"]).let_go(&["b1"]), true)] {
            assert_eq!([at("b2"), at("a1")].map(|was| goes_on_in(&line, was, false)), [true, goes_over]);
        }

        // The upload broke off, and by the next try Steam may have brought others: it is judged
        // as if that had been the first. One that names none was made without the line, too.
        let line = lineage::tests::line(&["a1", "a2 on a1", "b1 on a1 over a2 like a1 restored"]);
        let fit = |m: &Manifest, brings: bool| {
            let mut m = m.clone();
            settle_queued(&mut m, &place, &line, "a", 2, &|_, _| false, &|| brings);
            m
        };
        let mut named = watched(3, "a1", &line);
        named.extra.insert(SLEPT.to_string(), true.into());
        // Where it slept it never goes over a copy of the one it names.
        assert_eq!([true, false].map(|brings| over(&fit(&named, brings), &line)), ["a1 a2"; 2]);
        let mut slept = Manifest { parent: None, ..named };
        slept.extra.insert(WAS_AT.to_string(), serde_json::json!({ "id": "b1" }));
        let mut blind = slept.clone();
        blind.extra.insert(NO_BASE.to_string(), true.into());
        for (m, first, then) in [(slept, "a1 a2 b1", "a1 a2"), (blind, "a1 a2 b1", "beside")] {
            let goes = |m: &Manifest| if m.side { "beside".to_string() } else { over(m, &line) };
            let waits = as_it_waits(&m, &fit(&m, false));
            assert_eq!([goes(&fit(&m, false)), goes(&fit(&waits, true)), goes(&fit(&waits, false))], [first, then, first]);
        }

        // What waits is one chain: a device left each version of it that has a later one
        // on top of which nobody saw that it goes on from there, or which the cloud had.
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
        // Which of the three were left, once the last is `last`, where the cloud had
        // these saves. `chosen`: somebody may have given up others for what they go over.
        let left_as = |chosen: bool, brings: bool, last: &dyn Fn(&mut Manifest), had: &[&str]| {
            let mut now = chain.clone();
            last(&mut now[2]);
            now.iter().for_each(|m| saves::stage(m, &[], &queue_dir("g")).unwrap());
            let version = |hash: &&str| IndexEntry { id: "other".into(), content_hash: hash.to_string(), ..IndexEntry::default() };
            // What waits may be in there already: that says nothing.
            let view = LineView { trashed: had.iter().map(version).collect(), snapshots: now.iter().map(Manifest::summary).collect(), ..LineView::default() };
            now.iter().filter(|m| left_since("g", None, m, chosen, &view, &|| brings)).map(|m| m.content_hash.clone()).collect::<Vec<_>>().join(" ")
        };
        let left_out = |last: &dyn Fn(&mut Manifest), had: &[&str]| left_as(true, true, last, had);
        let as_it_is = |_: &mut Manifest| {};
        assert_eq!(["", "x", "z", "y"].map(|had| left_out(&as_it_is, &[had])), ["", "", "x y", "x"]);
        // Nobody saw what the last goes on from, or it was something else. With the
        // very saves of the one before that is no matter.
        assert_eq!(left_out(&|m| m.set_saw(None), &[]), "x y");
        assert_eq!(left_out(&|m| m.set_saw(Some("w")), &[]), "x y");
        // The device slept: no matter what the last names, or what it was at. Where nobody gave
        // up anything, only if Steam may have brought others, and the last names one.
        for (parent, was_at, others) in [(chain[2].parent.clone(), None, "x y"), (None, chain[2].parent.clone(), ""), (None, None, "")] {
            let slept = |m: &mut Manifest| {
                m.parent = parent.clone();
                m.extra.insert(SLEPT.to_string(), true.into());
                m.extra.extend(was_at.clone().map(|id| (WAS_AT.to_string(), serde_json::json!({ "id": id }))));
            };
            let ways = [(true, false), (false, true), (false, false)];
            assert_eq!(ways.map(|(chosen, brings)| left_as(chosen, brings, &slept, &[])), ["x y", others, ""]);
        }
        let the_same = |m: &mut Manifest| {
            m.content_hash = "y".into();
            m.set_saw(None);
        };
        assert_eq!(left_out(&the_same, &[]), "");
        // What was put aside is on top of none.
        let aside = |m: &mut Manifest| {
            m.side = true;
            m.set_saw(None);
        };
        assert_eq!(left_out(&aside, &["z"]), "");
    }

    /// What this device noted of the saves is for itself to settle where the version goes,
    /// and nobody else reads it. One that names none says what it went on from, for a later
    /// version to go by, but not where the device slept: nobody else knows what came in then.
    #[test]
    fn what_goes_up_says_nothing_that_is_only_for_here() {
        let says = |parent: Option<&str>, slept: bool| {
            let mut m = Manifest { parent: parent.map(Into::into), ..Manifest::default() };
            m.set_saw(Some("s"));
            m.extra.insert(WAS_AT.to_string(), serde_json::json!({}));
            if slept {
                m.extra.insert(SLEPT.to_string(), true.into());
            }
            let up = as_it_goes_up(&m);
            assert!(up.extra.is_empty());
            up.saw().map(str::to_string)
        };
        assert_eq!([says(Some("a1"), false), says(None, true), says(None, false)], [None, None, Some("s".to_string())]);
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
