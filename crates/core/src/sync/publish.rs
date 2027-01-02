//! Uploading what waits in the queue ([`flush`]). A version leaves the
//! queue once its manifest and every pack it names are in the cloud
//! ([`publish_queued`]). One that borrows a pack another device cleaned up
//! while it waited is made whole first, from wherever the content still is;
//! one that can never be complete any more is set aside on this device
//! ([`set_aside`]), so that it doesn't hold up the versions after it.

use std::cell::Cell;

use super::gate::Gate;
use super::incomplete::set_aside;
use super::lock::lock_game;
use super::queue::{
    add_to_view, ahead_of_its_base, as_it_goes_up, as_it_waits, as_it_went_up, back_from, left_since, mark_built_on, queue_dir, queued, queued_one,
    repair_zips, settle_in_turn, settle_queued, unqueue,
};
use super::watched::steam_brings;
use super::{log, BASE_DAYS, COMMENT};
use crate::cloud::line::LineView;
use crate::cloud::saves::{self, Place};
use crate::cloud::v2::{IndexEntry, Manifest, Pin};
use crate::cloud::{library, line, packs, Cloud, CloudGame, OpenLine};
use crate::config::{self, GameEntry};
use crate::snapshot::{self, SnapshotMeta, Trigger};
use crate::state::{self, GameState};
use crate::{paths, util};
use anyhow::Result;
use chrono::{Duration, Utc};
use std::path::Path;

/// The save files of a game on this device, for putting back a pack that a
/// waiting version borrows and another device cleaned up while it waited
/// ([`saves::publish`]). Read when a version first needs them, then kept
/// for the rest of the queue.
struct FilesHere<'a> {
    key: &'a str,
    game: Option<&'a GameEntry>,
    /// `None` until read; `Some(None)` when there is nothing to go by: the
    /// game isn't on this device, its saves can't be scanned right now, or
    /// none are found (a drive that isn't there, a game installed anew).
    read: Option<Option<Vec<packs::LocalFile>>>,
}

impl<'a> FilesHere<'a> {
    fn new(key: &'a str, game: Option<&'a GameEntry>) -> Self {
        FilesHere { key, game, read: None }
    }

    /// Files scanned a moment ago.
    fn scanned(key: &'a str, game: Option<&'a GameEntry>, files: Vec<packs::LocalFile>) -> Self {
        FilesHere { key, game, read: Some((!files.is_empty()).then_some(files)) }
    }

    fn get(&mut self) -> Option<&[packs::LocalFile]> {
        if self.read.is_none() {
            let game = match self.game {
                Some(g) => Some(g.clone()),
                None => config::load().ok().and_then(|c| c.game(self.key).cloned()),
            };
            let files = game.and_then(|g| match snapshot::local_state(&g) {
                Ok(local) => Some(local.pack_files()).filter(|f| !f.is_empty()),
                Err(e) => {
                    log(format!("{}: the saves here can't be read to check what waits for the cloud: {e:#}", self.key));
                    None
                }
            });
            self.read = Some(files);
        }
        self.read.as_ref().and_then(|f| f.as_deref())
    }

    /// Whether the saves here were read and are what the error says lacks:
    /// a borrowed pack that is gone, with its content not on this device
    /// either. Uploading the version again can't help then.
    fn lost(&self, e: &anyhow::Error) -> bool {
        packs::missing_pack(e).is_some() && matches!(self.read, Some(Some(_)))
    }
}

/// Whether a waiting version that borrows packs may find one gone: it was
/// made longer ago than the cloud keeps what it builds on for this device
/// ([`BASE_DAYS`]; the device synced its base before it made the version),
/// or the version it was built on is no longer in the line, or is marked as
/// missing a pack.
fn waited_too_long(m: &Manifest, view: &LineView) -> bool {
    let base = m.parent.as_deref().and_then(|p| view.get(p));
    Utc::now() - m.created_at > Duration::days(BASE_DAYS) || base.is_none_or(IndexEntry::is_incomplete)
}

/// The game's other save lines besides `here`, each read. Packs belong to
/// the game, so a pack put back has to be whole for the snapshots of every
/// line. Only on the rare ways that put packs back: one listing per line,
/// and its index.
pub(super) fn other_lines_of(cloud: &Cloud, here: &Place) -> Result<Vec<(Place, LineView)>> {
    let library = cloud.library()?;
    let Some(record) = library::resolve(&library.records, &here.game) else { return Ok(Vec::new()) };
    let mut out = Vec::new();
    for l in &record.lines {
        let place = Place::of(record, l);
        if place.dir() == here.dir() {
            continue;
        }
        let view = cloud.peek(&place)?;
        out.push((place, view));
    }
    Ok(out)
}

/// Where this device is at `m`, which it counts as synced to since it was made: as it is now.
fn counts_as_at(g: &mut GameState, m: &Manifest) {
    if g.last_synced_id.as_deref() == Some(m.id.as_str()) {
        g.last_synced_vv = m.vv.clone();
        g.last_synced_knows = m.knows().cloned().unwrap_or_default();
    }
}

/// Upload one waiting version and make it part of its line. It stays in the
/// queue ([`unqueue`]).
///
/// It is part of the line once its manifest is in the cloud and every pack
/// it names is there too ([`saves::publish`]). A version whose manifest got
/// into the cloud earlier while it is still waiting here (an upload that
/// broke off after the manifest, or one whose packs couldn't be checked) is
/// published again: that ends in the same state and checks the packs, so it
/// never leaves the queue with a pack missing.
///
/// A version that borrows packs and waited longer than the cloud keeps what
/// it builds on for this device ([`BASE_DAYS`]), or whose base left the line
/// or is marked as missing a pack, is made whole before it goes up
/// ([`saves::repair_queued`]): what it takes from a pack that is gone is
/// taken from another pack that has it, or packed anew from wherever it
/// still is. A pack found gone after the manifest was written (another
/// device cleaned it up in that moment) is put back whole from the same
/// places ([`saves::put_back`]) and the version published again. Content
/// found nowhere is a [`packs::MissingPack`].
///
/// A version made with no base goes beside the history when the line has
/// no place for it ([`settle_queued`]), and so do the ones made on it
/// (`aside`: the versions of the queue that went there so far; one that goes
/// up before them, [`ahead_of_its_base`]). This device is then where it was
/// before it made them ([`back_from`]): the state says so before the version
/// goes up.
///
/// Whatever breaks off before its manifest is in the cloud, `m` waits as it was
/// made, and the next try fits it to the line as that is then ([`as_it_waits`]).
/// Once it went up, `m` is what it went up as.
///
/// `may` is asked once all of that is ready, right before the version goes
/// up ([`flush_while`]). `dir` is where it waits: the queue, but for one
/// made aside ([`publish_aside`]).
#[allow(clippy::too_many_arguments)]
fn publish_queued(
    cloud: &Cloud,
    line: &mut OpenLine,
    m: &mut Manifest,
    from_06: bool,
    dir: &Path,
    here: &mut FilesHere,
    may: May,
    shown: &Cell<bool>,
    aside: &mut Vec<String>,
) -> Result<()> {
    let key = line.key.clone();
    let seen = line.view.get(&m.id).cloned();
    let mut fit = seen.as_ref().map_or_else(|| m.clone(), |there| as_it_went_up(m, there));
    if seen.is_none() {
        ahead_of_its_base(&key, &mut fit, &line.view, cloud.device_id())?;
        let went_up = state::game(&key).went_up();
        let brings = steam_brings(cloud, line);
        let left = |m: &Manifest, chosen: bool| left_since(&key, here.game, m, chosen, &line.view, &brings);
        settle_in_turn(&mut fit, aside, |m| settle_queued(m, &line.place, &line.view, cloud.device_id(), went_up, &left, &brings));
        let waits = as_it_waits(m, &fit);
        if waits != *m || from_06 {
            // Those made on it follow it beside the history: marked before
            // it is, so that a program that ends in between still finds
            // them so.
            if !m.is_side() && waits.is_side() {
                mark_built_on(&key, &waits)?;
            }
            *m = waits;
            util::atomic_write(&dir.join(format!("{}.json", m.id)), &serde_json::to_vec(m)?)?;
            if !m.is_side() {
                let _ = state::update_game(&key, |g| counts_as_at(g, m));
            }
        }
    }
    // The device was at it, and it went beside the history: from now on the
    // device is where it was before. Before anything goes up, and before `may`,
    // as the state may have to wait for another program. Should that fail,
    // nothing goes up.
    if m.is_side() && state::game(&key).last_synced_id.as_deref() == Some(m.id.as_str()) {
        state::update_game(&key, |g| {
            if g.last_synced_id.as_deref() == Some(m.id.as_str()) {
                back_from(g, m);
            }
        })?;
        log(format!("{key}: {} went beside the history; the saves here go on from none of the line's versions", m.id));
    }
    let borrows = packs::borrows(m);
    if borrows && seen.is_none() && !saves::was_shown(dir, &m.id) && waited_too_long(&fit, &line.view) {
        let local = here.get().unwrap_or_default().to_vec();
        let zips = repair_zips(&key);
        let others = other_lines_of(cloud, &line.place)?;
        let mut lines: Vec<(&Place, &LineView)> = vec![(&line.place, &line.view)];
        lines.extend(others.iter().map(|(p, v)| (p, v)));
        let sources = saves::Sources { local: &local, zips: &zips };
        if let Some(whole) = saves::repair_queued(cloud.files(), &lines, &line.place, &fit, sources, dir, &paths::staging_dir())? {
            log(format!("{key}: {} took files from packs that are gone; it takes them from elsewhere now", m.id));
            fit = whole;
            *m = as_it_waits(m, &fit);
            util::atomic_write(&dir.join(format!("{}.json", m.id)), &serde_json::to_vec(m)?)?;
        }
    }
    let files = match borrows {
        true => here.get().unwrap_or_default().to_vec(),
        false => Vec::new(),
    };
    let up = &as_it_goes_up(&fit);
    may()?;
    match saves::publish_noting(cloud.files(), &line.place, &mut line.cache, up, dir, &files, cloud.device_id(), shown) {
        Ok(()) => {}
        Err(e) if packs::missing_pack(&e).is_some() => {
            // The manifest was in the cloud for a moment, and stays as it is:
            // the packs are put back whole.
            let zips = repair_zips(&key);
            let others = other_lines_of(cloud, &line.place)?;
            let mut lines: Vec<(&Place, &LineView)> = vec![(&line.place, &line.view)];
            lines.extend(others.iter().map(|(p, v)| (p, v)));
            let sources = saves::Sources { local: &files, zips: &zips };
            match saves::put_back(cloud.files(), &lines, &line.place, up, None, sources, &paths::staging_dir(), cloud.device_id(), Utc::now())? {
                saves::Repair::Lost(_) => return Err(e),
                // Not asked again: the manifest is in the cloud by now, and
                // a version whose manifest may be there is always finished.
                _ => saves::publish(cloud.files(), &line.place, &mut line.cache, up, dir, &files, cloud.device_id())?,
            }
        }
        Err(e) => return Err(e),
    }
    *m = fit;
    // A backup made by hand is a kept save from the start.
    if m.trigger == Trigger::Manual.as_str() && seen.as_ref().is_none_or(|s| s.pin.is_none()) {
        let name = m.extra.get(COMMENT).and_then(|v| v.as_str()).unwrap_or_default().to_string();
        let pin = Pin { name, created_at: Some(m.created_at), device_id: m.device_id.clone(), ..Pin::default() };
        line::write_pin(cloud.files(), line.place.dir(), &m.id, &pin)?;
    }
    add_to_view(&mut line.view, [up.summary()]);
    if !m.is_side() {
        state::update_game(&key, |g| {
            if m.device_id == cloud.device_id() {
                g.note_went_up(m.vv.get(&m.device_id));
            }
            counts_as_at(g, m);
        })?;
    }
    log(format!("{key}: uploaded {} ({})", m.id, m.trigger));
    // A Switch that reaches the cloud itself may take this version (an
    // emulator's, another platform's through a rule): its outbox is worked
    // out again on the next run.
    crate::consoles::mark_changed();
    Ok(())
}

/// The definition of the game `key`, for the record a game new to the
/// cloud gets.
fn definition(key: &str, game: Option<&GameEntry>) -> Option<CloudGame> {
    if let Some(g) = game {
        return Some(CloudGame::from(g));
    }
    let cfg = config::load().ok()?;
    if let Some(g) = cfg.game(key) {
        return Some(CloudGame::from(g));
    }
    crate::savelib::cached(&cfg).games.into_iter().find(|c| c.key == key)
}

/// Get the line ready for writing: the cloud is upgraded if it has to be,
/// the game gets its record if it has none, and the line is read again when
/// either changed what it looks like.
pub(super) fn ready_to_write(cloud: &Cloud, line: &mut OpenLine, game: Option<&GameEntry>) -> Result<()> {
    let upgraded = cloud.is_legacy()?;
    // Only asked about a game the cloud has no record of: its line was read
    // where 0.6 would have put it as well.
    let has_old = !line.view.snapshots.is_empty() || !line.view.unreadable.is_empty();
    let place = cloud.place_to_write(&line.key, definition(&line.key, game).as_ref(), has_old)?;
    if upgraded || place.dirs != line.place.dirs {
        *line = cloud.open_at(&line.key, place)?;
    } else {
        line.place = place;
    }
    Ok(())
}

/// Upload everything of this game that waits in the queue. `here` are the
/// save files on this device when the caller scanned them a moment ago
/// (they are read when needed otherwise). A version that can never be
/// complete is set aside ([`set_aside`]) and the rest go on.
pub(super) fn flush(cloud: &Cloud, line: &mut OpenLine, game: Option<&GameEntry>, here: Option<Vec<packs::LocalFile>>) -> Result<usize> {
    flush_while(cloud, line, game, here, &|| Ok(()))
}

/// Whether what is about to be sent may still go; an error when it may not.
pub(super) type May<'a> = &'a dyn Fn() -> Result<()>;

/// [`flush`] of a line the caller got ready for it a moment ago
/// ([`ready_to_write`]), which isn't done again here.
pub(super) fn flush_ready(cloud: &Cloud, line: &mut OpenLine, game: Option<&GameEntry>, here: Option<Vec<packs::LocalFile>>) -> Result<usize> {
    let waiting = queued(&line.key)?;
    publish_each(cloud, line, game, here, waiting, &|| Ok(()))
}

/// [`flush`] that asks `may` before anything is sent, and again before each
/// version: what it fails with ends it, and the versions left keep waiting.
pub(super) fn flush_while(cloud: &Cloud, line: &mut OpenLine, game: Option<&GameEntry>, here: Option<Vec<packs::LocalFile>>, may: May) -> Result<usize> {
    let waiting = queued(&line.key)?;
    if waiting.is_empty() {
        return Ok(0);
    }
    may()?;
    ready_to_write(cloud, line, game)?;
    publish_each(cloud, line, game, here, waiting, may)
}

/// Upload the versions `waiting` ([`queued`]) in their order, each once `may`
/// allows it, and take them off the queue.
fn publish_each(
    cloud: &Cloud,
    line: &mut OpenLine,
    game: Option<&GameEntry>,
    here: Option<Vec<packs::LocalFile>>,
    waiting: Vec<(Manifest, bool)>,
    may: &dyn Fn() -> Result<()>,
) -> Result<usize> {
    let key = line.key.clone();
    let mut here = match here {
        Some(files) => FilesHere::scanned(&key, game, files),
        None => FilesHere::new(&key, game),
    };
    let (n, dir) = (waiting.len(), queue_dir(&key));
    let mut aside = Vec::new();
    for (mut m, _) in waiting {
        // As it is by now: one before it that went beside the history says where
        // this one was made ([`mark_built_on`]). Or another process of this device
        // uploaded it meanwhile and took it off the queue.
        let sent = queued_one(&key, &m.id).and_then(|now| {
            let Some((now, old)) = now else { return Ok(()) };
            m = now;
            publish_queued(cloud, line, &mut m, old, &dir, &mut here, may, &Cell::new(false), &mut aside)
        });
        let done = match sent {
            Err(e) if here.lost(&e) => set_aside(line, &m, &e),
            other => other.and_then(|_| unqueue(&line.key, &m)),
        };
        if done.is_err() {
            line.remember();
        }
        done?;
    }
    line.remember();
    Ok(n)
}

/// Upload `m`, a version of the saves `here` made aside in `dir`
/// ([`super::queue::make_aside`]), asking `may` right before it goes up.
/// The line is remembered with it once it is there. `shown` is set once its
/// manifest may be in the cloud ([`saves::publish_noting`]).
pub(super) fn publish_aside(
    cloud: &Cloud,
    line: &mut OpenLine,
    m: &mut Manifest,
    dir: &Path,
    here: Vec<packs::LocalFile>,
    may: May,
    shown: &Cell<bool>,
) -> Result<()> {
    let key = line.key.clone();
    // Nobody else uploads from that folder: a manifest gone from it (deleted
    // by another program) was never sent, and [`publish_queued`] would take
    // it for one sent already.
    if !dir.join(format!("{}.json", m.id)).is_file() {
        anyhow::bail!(crate::tr!("找不到刚做好的版本 {}", "The version {} just made can't be found", m.id));
    }
    let done = publish_queued(cloud, line, m, false, dir, &mut FilesHere::scanned(&key, None, here), may, shown, &mut Vec::new());
    line.remember();
    done
}

/// Upload one waiting version (nothing when another process did already).
/// It stays in the queue until [`drop_pending`]. The versions of the queue
/// it was made on, or that were made on it, are read when they decide where
/// it goes ([`ahead_of_its_base`], [`mark_built_on`]): one that can't be
/// read now ends it with an error ([`queued`]), and nothing goes up.
pub fn upload_pending(cloud: &Cloud, m: &SnapshotMeta) -> Result<()> {
    crate::pause::check()?;
    let key = m.game.as_str();
    if queued_one(key, &m.id)?.is_none() {
        return Ok(());
    }
    let _lock = lock_game(key, &Gate::default())?;
    // Read once nobody else uploads it: another process may have uploaded it
    // meanwhile, or made it fit the line on the way ([`settle_queued`]) and
    // ended before it left the queue. What went up is what the queue has.
    let Some((mut manifest, old)) = queued_one(key, &m.id)? else { return Ok(()) };
    let mut line = cloud.open(key)?;
    ready_to_write(cloud, &mut line, None)?;
    let done =
        publish_queued(cloud, &mut line, &mut manifest, old, &queue_dir(key), &mut FilesHere::new(key, None), &|| Ok(()), &Cell::new(false), &mut Vec::new());
    line.remember();
    done
}

/// Take a version off the queue without uploading it. An error, and nothing
/// changes, while its file can't be read ([`queued`]).
pub fn drop_pending(m: &SnapshotMeta) -> Result<()> {
    let key = m.game.as_str();
    match queued_one(key, &m.id)? {
        Some((manifest, _)) => unqueue(key, &manifest),
        None => state::update_game(key, |g| g.pending.retain(|x| x != &m.id)),
    }
}

/// Upload the versions of `key` that were made while the cloud couldn't be
/// reached (or while syncing was paused). Not while it is paused.
pub fn flush_pending(cloud: &Cloud, key: &str) -> Result<usize> {
    if queued(key)?.is_empty() {
        return Ok(0);
    }
    crate::pause::check()?;
    let _lock = lock_game(key, &Gate::default())?;
    let mut line = cloud.open(key)?;
    flush(cloud, &mut line, None, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud::local::LocalFolder;
    use crate::cloud::v2;

    /// A version made aside whose manifest is gone from its own folder was
    /// never sent (nobody else sends from there): that is an error, before
    /// anything is asked or goes up.
    #[test]
    fn a_version_made_aside_that_is_gone_is_an_error() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", tmp.path().join("home"));
        let [there, aside] = ["cloud", "aside"].map(|dir| tmp.path().join(dir));
        std::fs::create_dir_all(&there).unwrap();
        std::fs::create_dir_all(&aside).unwrap();
        let cloud = Cloud::new(Box::new(LocalFolder::new(there.clone())), "here", "Here");
        let mut line = cloud.open("g").unwrap();
        let mut m = Manifest { v: v2::LAYOUT, id: ulid::Ulid::new().to_string(), device_id: "here".into(), created_at: Utc::now(), ..Default::default() };
        let (asked, shown) = (Cell::new(false), Cell::new(false));
        let may = || {
            asked.set(true);
            Ok(())
        };
        assert!(publish_aside(&cloud, &mut line, &mut m, &aside, Vec::new(), &may, &shown).is_err());
        assert!(!asked.get() && !shown.get());
        assert_eq!(std::fs::read_dir(&there).unwrap().count(), 0);
    }
}
