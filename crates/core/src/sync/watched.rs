//! What the saves here went on from, by what was seen of the session that
//! made them.
//!
//! Nobody but the game and Ludonimbus changes the saves of most games, so
//! what is played goes on from what this device synced last. That is likely,
//! and good enough to put a new version on top of that one. It isn't where
//! more hangs on it, and only what was seen of the very session counts there
//! ([`Watched`]):
//!
//! - **A copy of what was synced last is the newest version.** The user of
//!   another device went back to those saves, or chose them between two. What
//!   is here takes the place of that copy unasked only when it is known to go
//!   on from the same saves ([`decide::goes_on_from_a_copy`]): they may have
//!   vanished here and the game begun anew, or others may have come (a memory
//!   card).
//! - **Steam Cloud keeps the saves.** Steam changes them whenever it likes
//!   between two sessions, and doesn't say so. The last sync proves nothing
//!   then, and a version that names it may replace progress it never had
//!   (#367).
//!
//! What was seen is:
//!
//! - what the saves were as the session began ([`note_start`]), or what this
//!   device synced while it went on ([`super::note_synced`]);
//! - as long as a program watches it that saw it begin, until that has noted
//!   what the game left: the launch wrapper, the app or the background
//!   service. A session whose end nobody saw (the power went out, the device
//!   slept, the app was closed) may be long over, and the saves may be others
//!   since. One in which the device slept, as a handheld does in nearly every
//!   one, and that went on after it was seen to its end all the same. But
//!   Steam Cloud can bring what was played on another device meanwhile
//!   (Dynamic Cloud Sync). So for a game whose saves it keeps here, and on
//!   another device too, such a session counts as one that nobody watched
//!   ([`Watched::slept`]). Without another device too, where the newest version
//!   is another version's of the game ([`steam_brings`]).
//!
//! When it ends, what the game left is noted once, as soon as the game has
//! finished writing ([`note_end`], [`note_end_soon`]): not at the next sync,
//! which may come after another change. From then on it is a fact about two
//! contents, "these went on from those", and holds while the saves are what
//! the game left: for a sync that is tried again later, or one that another
//! program does. A version that has to wait for the cloud takes it along
//! ([`Manifest::saw`]), so that it goes up as it would have at once.
//!
//! That saves were gone is noted as well, by everybody who reads them ([`note_gone`]): what
//! is saved then goes on from nothing.
//!
//! Without all of that nobody can tell. A version of a game that Steam Cloud
//! keeps names none it went on from then and goes up beside the newest one;
//! any other goes on top of what was synced last, as ever, and beside a copy
//! of that. The devices that Ludonimbus syncs ask.

use super::lock::sync_running;
use super::queue::made_anew;
use super::{carry, local_of, log};
use crate::catchup;
use crate::cloud::decide::{self, Base, Local};
use crate::cloud::line::LineView;
use crate::cloud::lineage::STEAM;
use crate::cloud::{Cloud, OpenLine};
use crate::config::{self, AppConfig, CloudConfig, GameEntry};
use crate::played::{self, Sitting};
use crate::snapshot::{self, LocalState, EMPTY_HASH};
use crate::state::{self, GameState, Watched};
use crate::{paths, process};
use anyhow::Result;
use chrono::{DateTime, Utc};
use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::Duration;

/// How long a game gets to finish writing after its end was seen, where
/// nobody can wait for its files (the launch wrapper does).
const FINISHES_WITHIN: Duration = Duration::from_secs(2);

/// A session that this process watches.
#[derive(Clone, Copy)]
struct Session {
    since: DateTime<Utc>,
    /// The device slept in the middle of it.
    slept: bool,
    /// Its end was seen, and what it left is being noted ([`Ended`]).
    ended: bool,
}

/// The sessions this process watches, by data folder and game.
static WATCHING: Mutex<BTreeMap<Id, Session>> = Mutex::new(BTreeMap::new());
/// What one of them left was noted.
static NOTED: Condvar = Condvar::new();

/// A data folder and a game.
type Id = (PathBuf, String);

fn watching() -> MutexGuard<'static, BTreeMap<Id, Session>> {
    WATCHING.lock().unwrap_or_else(|e| e.into_inner())
}

fn id(key: &str) -> Id {
    (paths::data_dir(), key.to_string())
}

// ------------------------------------------------------------ what is seen

/// This process sees `game` run since `since`, and goes on watching it: note
/// what its saves are. Best before the game writes any; later is no worse
/// than not at all, as nobody but the game changes them meanwhile. Steam has
/// finished its own sync by then. No request.
pub fn note_start(game: &GameEntry, since: DateTime<Utc>) {
    if !asked_for(game) {
        return;
    }
    let noted = || {
        let was = state::game(&game.key);
        // What was seen of an earlier session says nothing about this one, not
        // even when these saves can't be read.
        began(&game.key, since, None)?;
        let local = carry::local_here(None, game, None, false)?;
        let gone = what_is_gone(game, &was, &local, || true);
        state::update_game(&game.key, |g| {
            if let Some(anew) = gone.and_then(|(anew, _)| anew).filter(|_| g.synced() == was.synced()) {
                (g.anew, g.apart) = (anew, false);
            }
            if !local.is_empty() || (g.anew && (!was.anew || were_gone(&was))) {
                note_before(g, since, &local);
            }
        })
    };
    noted().unwrap_or_else(|e: anyhow::Error| log(format!("{}: can't note what the saves are as the game starts: {e:#}", game.key)));
}

/// [`note_start`] right after a sync that read them: the saves are `saves`
/// ([`super::Outcome::saves_here`]), and nobody has to read them once more.
pub fn note_start_as(game: &GameEntry, since: DateTime<Utc>, saves: &str) {
    if !asked_for(game) {
        return;
    }
    if let Err(e) = began(&game.key, since, Some(saves.to_string())) {
        log(format!("{}: can't note what the saves are as the game starts: {e:#}", game.key));
    }
}

/// [`note_start`] in the background, for a game that wasn't started by whoever
/// calls this.
pub fn note_start_soon(_cfg: &AppConfig, game: &GameEntry, since: DateTime<Utc>) {
    let game = game.clone();
    std::thread::spawn(move || note_start(&game, since));
}

/// Whether anybody will ask what a session of `game` went on from: this device
/// synced it before, or can, or Steam Cloud keeps its saves.
fn asked_for(game: &GameEntry) -> bool {
    game.backup_only() || state::game(&game.key).last_synced_id.is_some() || config::load().is_ok_and(|cfg| cfg.cloud != CloudConfig::None)
}

/// The session that began at `since` is watched from here on. Its saves were
/// `before`, when that is known already. What was missing here still is, until
/// somebody looks.
fn began(key: &str, since: DateTime<Utc>, before: Option<String>) -> Result<()> {
    watching().insert(id(key), Session { since, slept: false, ended: false });
    state::update_game(key, |g| {
        let missing = g.watched.take().map(|w| w.missing).unwrap_or_default();
        g.watched = Some(Watched { since, before, missing, after: None, slept: false });
    })
}

/// The saves were `local` as the session began that began at `since`. When they
/// were synced while they were read, it goes on from that. Where some can't be
/// read nobody knows what it began with.
fn note_before(g: &mut GameState, since: DateTime<Utc>, local: &LocalState) {
    if let Some(w) = g.watched.as_mut().filter(|w| w.since == since && local.unread.is_empty()) {
        w.before.get_or_insert_with(|| local.hash.clone());
        w.missing = local.unseen.clone();
    }
}

/// The session `sitting` of `game` has just ended, and the game has finished
/// writing: note what it left. Only for who saw it run until a moment ago,
/// without a gap (the device slept, the process looked away): in one the game
/// may have ended, and something else come. Call it before the sync after
/// playing.
pub fn note_end(game: &GameEntry, sitting: &Sitting) {
    Ended::seen(game, sitting).note();
}

/// [`note_end`] in the background, once the game had a moment to finish
/// writing. The syncs of this process wait for it ([`wait_for_note`]).
pub fn note_end_soon(game: &GameEntry, sitting: &Sitting) {
    let ended = Ended::seen(game, sitting);
    std::thread::spawn(move || ended.note_after(|| process::rest(FINISHES_WITHIN)));
}

/// This process has looked at what runs: of the sessions it watches, `on`
/// still go on. Any other it lost sight of, unless it saw that one end: the
/// launch wrapper took it over, the game left the library, or there was a
/// gap. Nobody watched that one to its end then.
pub fn note_looked<'a>(on: impl Iterator<Item = (&'a str, Sitting)>) {
    let on: Vec<(Id, Sitting)> = on.map(|(key, sitting)| (id(key), sitting)).collect();
    let here = paths::data_dir();
    watching().retain(|id, s| {
        let goes_on = on.iter().find(|(on, sitting)| on == id && sitting.since == s.since);
        s.slept |= goes_on.is_some_and(|(_, sitting)| slept_in(sitting));
        id.0 != here || s.ended || goes_on.is_some()
    });
}

fn slept_in(sitting: &Sitting) -> bool {
    !sitting.asleep.is_zero()
}

/// A session whose end was seen, until what it left is noted, or can't be.
struct Ended {
    id: Id,
    game: GameEntry,
    since: DateTime<Utc>,
    slept: bool,
}

impl Ended {
    fn seen(game: &GameEntry, sitting: &Sitting) -> Ended {
        let (id, since, slept) = (id(&game.key), sitting.since, slept_in(sitting));
        watching().insert(id.clone(), Session { since, slept, ended: true });
        Ended { id, game: game.clone(), since, slept }
    }

    /// [`Ended::note`] once the game had its moment (`rest`, which says how long
    /// the device slept meanwhile). Not when it did: what is here then may be
    /// something else.
    fn note_after(self, rest: impl FnOnce() -> Duration) {
        if rest().is_zero() {
            self.note();
        }
    }

    fn note(self) {
        let key = &self.game.key;
        let is_this = |g: &GameState| g.watched.as_ref().is_some_and(|w| w.since == self.since && w.after.is_none());
        if !is_this(&state::game(key)) {
            return;
        }
        let noted = carry::local_here(None, &self.game, None, false).and_then(|local| {
            state::update_game(key, |g| {
                if let Some(w) = g.watched.as_mut().filter(|w| w.since == self.since && w.after.is_none()) {
                    w.after = Some(local.hash.clone());
                    w.slept = self.slept;
                }
            })
        });
        if let Err(e) = noted {
            log(format!("{key}: can't note what the game left: {e:#}"));
        }
    }
}

impl Drop for Ended {
    fn drop(&mut self) {
        let mut all = watching();
        // Not one that has begun since.
        if all.get(&self.id).is_some_and(|s| s.ended && s.since == self.since) {
            all.remove(&self.id);
        }
        drop(all);
        NOTED.notify_all();
    }
}

/// Wait until it is noted what the session of `game` that has just ended
/// left, where this process does that. For whoever is about to make
/// something of its saves.
pub(super) fn wait_for_note(game: &GameEntry) {
    let id = id(&game.key);
    let mut all = watching();
    while all.get(&id).is_some_and(|s| s.ended) {
        all = NOTED.wait(all).unwrap_or_else(|e| e.into_inner());
    }
}

/// Ludonimbus takes the saves of `game` over from Steam Cloud. Unless they are
/// what was synced last, they count as Steam's until they are synced ([`steams`]):
/// who keeps them from now on says nothing about what they went on from.
pub(crate) fn taken_over(game: &GameEntry) -> Result<()> {
    if !game.backup_only() {
        return Ok(());
    }
    wait_for_note(game);
    let st = state::game(&game.key);
    let as_synced = |local: LocalState| !local.is_empty() && matches!(went_on_from(game, &st, &local, &|| true), From::LastSync);
    let settled = carry::local_here(None, game, None, false).is_ok_and(as_synced);
    state::update_game(&game.key, |g| g.was_steams = !settled)
}

// ------------------------------------------------------- saves that are gone

/// The saves here were read as `local`. Where those this device synced last are gone,
/// what is saved here next begins anew ([`GameState::anew`]), and nobody can tell that any
/// more once it is there. So it is noted by everybody who reads them, and the user is asked
/// about what comes of it, also when the newest version is still the one they had.
///
/// - Only where they are gone for sure ([`snapshot::are_gone`]), and while the game is
///   `closed`: what it does to its saves while it runs is up to who plays it.
/// - Saves that are here again just as they were (a memory card) never were gone
///   ([`are_back`]).
/// - Where some of them are missing, the others are played on as ever. What is saved in
///   the place of those ([`Watched::missing`]) begins anew as well, whenever it is found.
///
/// Not where Steam Cloud keeps them. It may bring these back or others, and what nobody saw
/// counts as going on from nothing there as it is ([`steams`]).
pub(super) fn note_gone(game: &GameEntry, local: &LocalState, closed: impl Fn() -> bool) {
    let was = state::game(&game.key);
    let Some((anew, watched)) = what_is_gone(game, &was, local, closed) else { return };
    let noted = state::update_game(&game.key, |g| {
        // Not when they were synced, or a session began, since they were read.
        if g.synced() == was.synced() && g.watched == was.watched {
            g.watched = watched;
            if let Some(anew) = anew {
                (g.anew, g.apart) = (anew, false);
                // Nor is there anything to ask about saves that never were gone.
                g.conflict = g.conflict.take().filter(|_| anew);
            }
        }
    });
    if let Err(e) = noted {
        log(format!("{}: can't note which saves are gone: {e:#}", game.key));
    }
}

/// [`note_gone`] for who only looks at the saves, and doesn't keep anybody from changing
/// them: not while a sync does, or the game runs.
pub(super) fn note_gone_seen(game: &GameEntry, local: &LocalState) {
    note_gone(game, local, || !sync_running(&game.key) && !runs(game));
}

/// [`note_gone`] before a launch without the cloud, which reads no saves otherwise: nor
/// does this what is in them, where all of them are there.
pub(super) fn note_gone_at_launch(game: &GameEntry) {
    if state::game(&game.key).last_synced_id.is_none() {
        return;
    }
    let looked = snapshot::glance(game).and_then(|local| {
        if local.is_empty() || !snapshot::not_there(game, &local).is_empty() {
            note_gone(game, &carry::local_here(None, game, None, false)?, || true);
        }
        Ok(())
    });
    if let Err(e) = looked {
        log(format!("{}: can't look whether its saves are there as the game starts: {e:#}", game.key));
    }
}

/// Whether the game runs, as far as this device can tell.
pub(super) fn runs(game: &GameEntry) -> bool {
    watching().get(&id(&game.key)).is_some_and(|s| !s.ended) || played::now(game)
}

/// What [`note_gone`] notes of a game in the state `was`, if anything is new: whether what
/// is saved here begins anew, where that changes, and what was seen ([`GameState::watched`]).
fn what_is_gone(game: &GameEntry, was: &GameState, local: &LocalState, closed: impl Fn() -> bool) -> Option<(Option<bool>, Option<Watched>)> {
    if was.last_synced_id.is_none() || steams(game, was) {
        return None;
    }
    let seen = was.watched.as_ref();
    let since = || seen.map_or_else(Utc::now, |w| w.since);
    if local.is_empty() {
        let is_new = !was.anew && snapshot::are_gone(game, local) && closed();
        let nothing = || Some(EMPTY_HASH.to_string());
        return is_new.then(|| (Some(true), Some(Watched { since: Utc::now(), before: nothing(), missing: Vec::new(), after: nothing(), slept: false })));
    }
    if was.anew {
        let goes_on = seen.filter(|w| w.after.is_none()).map(|w| Watched { before: Some(local.hash.clone()), ..w.clone() });
        return (were_gone(was) && are_back(was, local) && closed()).then_some((Some(false), goes_on));
    }
    if !local.unread.is_empty() {
        return None;
    }
    let missing = seen.map_or(&[][..], |w| &w.missing);
    let found: Vec<&String> = missing.iter().filter(|f| !local.unseen.contains(f)).collect();
    let anew = (!found.is_empty() && are_others(game, was, local, &found)).then_some(true);
    if *missing == local.unseen || !closed() {
        return anew.map(|_| (anew, was.watched.clone()));
    }
    let now = match seen {
        // Of a session that is over and whose start nobody saw there is nothing else to say.
        Some(w) if w.before.is_none() && w.after.is_some() && local.unseen.is_empty() => None,
        Some(w) => Some(Watched { missing: local.unseen.clone(), ..w.clone() }),
        None => Some(Watched { since: since(), before: None, missing: local.unseen.clone(), after: Some(local.hash.clone()), slept: false }),
    };
    Some((anew, now))
}

/// Whether what is saved here begins anew because the saves were gone, and not because its
/// user began so ([`super::play_without`]): the last session began with nothing, or nothing
/// was here when somebody looked last.
fn were_gone(st: &GameState) -> bool {
    st.anew && st.watched.as_ref().is_some_and(|w| w.before.as_deref() == Some(EMPTY_HASH))
}

/// Whether the saves here are those that were gone ([`were_gone`]), and none is missing
/// still: what this device synced last, or progress that nobody had seen yet, as all of them
/// are older than when they were seen to be gone. What is played from nothing is newer. A
/// memory card may keep times to two seconds only.
fn are_back(st: &GameState, local: &LocalState) -> bool {
    let gone_at = st.watched.as_ref().map_or(0, |w| w.since.timestamp()) - 2;
    let are_older = || local.unread.is_empty() && local.files.iter().all(|f| (1..gone_at).contains(&f.mtime));
    local.unseen.is_empty() && (st.last_synced_hash.as_ref() == Some(&local.hash) || are_older())
}

/// Whether there are other saves now in the place of the files `found`, which were missing
/// here: one of them isn't what this device synced last, or it isn't there and the folder it
/// belongs in has a new one. A folder that is back without them says that they were deleted.
fn are_others(game: &GameEntry, st: &GameState, local: &LocalState, found: &[&String]) -> bool {
    let Some(synced) = carry::known_base(&game.key, st) else { return true };
    let of_then: BTreeMap<String, &str> = synced.files.iter().map(|f| (f.path.to_lowercase(), f.hash.as_str())).collect();
    let now: BTreeMap<String, &str> = local.entries.iter().map(|e| (e.path.to_lowercase(), e.hash.as_str())).collect();
    let new: Vec<&str> = local.entries.iter().map(|e| e.path.as_str()).filter(|path| !of_then.contains_key(&path.to_lowercase())).collect();
    found.iter().any(|path| {
        let Some(then) = of_then.get(&path.to_lowercase()) else { return false };
        now.get(&path.to_lowercase()).map_or_else(|| snapshot::is_beside(game, path, &new), |now| now != then)
    })
}

// ---------------------------------------------------------- what it is for

/// What the saves here went on from, as far as this device can tell.
enum From {
    /// What it synced last: nobody but the game and Ludonimbus is thought to
    /// have changed them since, or they are that still.
    LastSync,
    /// Saves with this content, seen during the session.
    Seen(String),
    /// Nobody can tell.
    Unknown,
}

/// What the saves here (`local`) went on from. Writes nothing: the page asks
/// too. `brings`: [`steam_brings`].
fn went_on_from(game: &GameEntry, st: &GameState, local: &LocalState, brings: &dyn Fn() -> bool) -> From {
    let as_synced = local_of(local, st).base.is_some_and(|b| b.content_hash == local.hash);
    if !steams(game, st) || local.is_empty() || as_synced {
        return From::LastSync;
    }
    seen_from(game, st, local, brings).filter(|seen| !seen.slept).map_or(From::Unknown, |seen| From::Seen(seen.before))
}

/// Whether Steam Cloud keeps the saves here, or did when they were made.
fn steams(game: &GameEntry, st: &GameState) -> bool {
    game.backup_only() || st.was_steams
}

/// Whether a session of the game on `line` counts as one that nobody watched when this
/// device slept in the middle of it, where Steam Cloud keeps the saves ([`Seen::slept`]).
///
/// It does where another version of the game made the newest one there, or nobody can tell
/// which did: Steam knows nothing of what was chosen with that, and may put in just what
/// was given up for it. Else only where Steam may have brought another device's: one more
/// leaves its saves to Steam Cloud, by its record. A record of 1.1.1 or older doesn't say,
/// and counts as that; so does what can't be read now. Asks the cloud, once, and only who
/// needs to know.
pub(super) fn steam_brings<'a>(cloud: &'a Cloud, line: &OpenLine) -> impl Fn() -> bool + 'a {
    let (place, answer) = (line.place.clone(), OnceCell::new());
    let is_another_versions = line.view.usable().head_entries().any(|h| h.platform != STEAM);
    move || {
        *answer.get_or_init(|| {
            if is_another_versions {
                return true;
            }
            let Ok(devices) = cloud.list_devices() else { return true };
            let others = devices.iter().filter(|d| d.id != cloud.device_id()).flat_map(|d| &d.installs);
            let mut of_this = others.filter(|i| i.game == place.game || place.dirs.contains(&i.dir));
            of_this.any(|i| i.backup_only || (i.def.is_none() && ["", "pc:steam"].contains(&i.platform.as_str())))
        })
    }
}

/// What was seen of the session that left the saves here as they are, or that
/// still goes on ([`Manifest::saw`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Seen {
    /// What the saves were as it began.
    pub(super) before: String,
    /// [`Local::slept`].
    pub(super) slept: bool,
}

/// [`Seen`] of the saves here (`local`), where a program watched it. Of
/// whichever game.
///
/// Saves of which some were missing as it began count as what this device was at:
/// those go along with what is here ([`super::carry`]). Not once their folder is
/// back, as the game may have begun anew in it.
fn seen_from(game: &GameEntry, st: &GameState, local: &LocalState, brings: &dyn Fn() -> bool) -> Option<Seen> {
    let seen = st.watched.as_ref().filter(|w| w.missing.iter().all(|f| local.unseen.contains(f)))?;
    let slept = match &seen.after {
        // Noted once: anything else that is here now isn't from the game.
        Some(after) => (*after == local.hash).then_some(seen.slept),
        None => {
            let here = watching().get(&id(&game.key)).filter(|s| s.since == seen.since).map(|s| s.slept);
            let there = catchup::wrapper_watches(&game.key, seen.since).map(|sitting| slept_in(&sitting));
            here.max(there)
        }
    };
    Some(Seen { before: seen.before.clone()?, slept: slept? && steams(game, st) && brings() })
}

/// [`local_of`] for a sync of `game` with the line in `view`: its base is what the
/// saves here went on from, and whether that was seen. `brings`: [`steam_brings`].
pub(super) fn local_in(game: &GameEntry, local: &LocalState, st: &GameState, view: &LineView, brings: &dyn Fn() -> bool) -> Local {
    let mut loc = local_of(local, st);
    let was_at_one = loc.base.is_some();
    match went_on_from(game, st, local, brings) {
        From::LastSync => {}
        // Nothing was played: they are what Steam brought, or what was played
        // before and nobody saw.
        From::Seen(hash) if hash == local.hash => loc.base = None,
        From::Seen(hash) => {
            let last = loc.base.take().filter(|b| b.content_hash == hash);
            loc.base = last.or_else(|| decide::seen_as(&hash, &local.hash, view).map(|s| Base::of(s, view)));
        }
        From::Unknown => loc.base = None,
    }
    loc.anew &= loc.base.is_none();
    loc.anew |= made_anew(&game.key, st, view);
    loc.maybe_steams = was_at_one && loc.base.is_none() && !game.backup_only();
    let seen = seen_from(game, st, local, brings);
    loc.slept = seen.as_ref().is_some_and(|seen| seen.slept);
    loc.watched = !loc.slept && loc.base.as_ref().is_some_and(|b| seen.is_some_and(|seen| seen.before == b.content_hash));
    loc
}

/// What the saves here went on from while the line can't be read, for a
/// version that waits in the queue. Nor then can anybody tell what Steam brought.
pub(super) fn base_unread(game: &GameEntry, st: &GameState, local: &LocalState) -> Option<Base> {
    match went_on_from(game, st, local, &|| true) {
        From::LastSync => st.base(),
        From::Seen(hash) => st.base().filter(|b| b.content_hash == hash),
        From::Unknown => None,
    }
}

/// The version this device is at, when the saves here (of `key`, which is
/// `game` where the caller has it) are others by now and only likely to go on
/// from it: nobody saw that they do. Or when they do, and the cloud `had` saves with
/// this content. Saves that can't be read now count as that. Reads them.
pub(super) fn left_unseen(key: &str, game: Option<&GameEntry>, had: &dyn Fn(&str) -> bool, brings: &dyn Fn() -> bool) -> Option<String> {
    let known = match game {
        Some(_) => None,
        None => config::load().ok()?.game(key).cloned(),
    };
    let game = game.or(known.as_ref())?;
    wait_for_note(game);
    let local = carry::local_here(None, game, None, false);
    let st = state::game(key);
    let base = st.base()?;
    let unseen = local.map_or(true, |local| {
        let at = Some(base.content_hash.as_str());
        let others = !local.is_empty() && at != Some(local.hash.as_str());
        let on_it = match went_on_from(game, &st, &local, brings) {
            From::LastSync => true,
            From::Seen(hash) => at == Some(hash.as_str()),
            From::Unknown => false,
        };
        let seen = || seen_from(game, &st, &local, brings).is_some_and(|seen| !seen.slept && Some(seen.before.as_str()) == at);
        others && on_it && (!seen() || had(&local.hash))
    });
    unseen.then_some(base.id)
}

/// What the saves here were seen to go on from, for a version made of them.
/// One that names none it went on from, as this device never synced the game,
/// says so only where Steam Cloud keeps the saves.
/// Whether another device's may have come while this one slept is left to who has
/// the line.
pub(super) fn seen_before(game: &GameEntry, st: &GameState, local: &LocalState, names_one: bool) -> Option<Seen> {
    match went_on_from(game, st, local, &|| true) {
        From::LastSync if !names_one => None,
        _ => seen_from(game, st, local, &|| true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud::lineage;
    use crate::snapshot;

    /// A game whose saves Steam Cloud keeps, in a data folder of its own, and
    /// what writes its save.
    fn kept_by_steam(env: &mut paths::TestEnv, folder: &std::path::Path) -> (GameEntry, impl Fn(&str)) {
        env.set("LUDONIMBUS_HOME", folder.join("home"));
        let game = GameEntry {
            key: "g".into(),
            saves: vec!["{data}/*.sav".into()],
            roots: [("data".to_string(), folder.to_string_lossy().into_owned())].into(),
            store: Some(config::StoreLink { account: "1".into(), appid: 7, ..Default::default() }),
            ..Default::default()
        };
        let file = folder.join("slot1.sav");
        (game, move |text: &str| std::fs::write(&file, text).unwrap())
    }

    fn here(game: &GameEntry) -> LocalState {
        carry::local_here(None, game, None, false).unwrap()
    }

    /// What a session began with, and what it left once the game has finished writing: of
    /// that session, and only while nobody can have put others there.
    #[test]
    fn what_a_session_began_with_and_left() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = paths::TestEnv::new();
        let (game, save) = kept_by_steam(&mut env, tmp.path());
        // What was synced as it began stays what it goes on from. What was read is noted of
        // no other one, nor where they were replaced while it is played.
        let since = Utc::now();
        let began = |since, before: Option<&str>| Some(Watched { since, before: before.map(Into::into), missing: Vec::new(), after: None, slept: false });
        let next = since + chrono::Duration::seconds(1);
        for (watched, before) in [(began(since, None), "read"), (began(since, Some("synced")), "synced"), (began(next, None), ""), (None, "")] {
            let mut g = GameState { watched, ..GameState::default() };
            note_before(&mut g, since, &LocalState { hash: "read".into(), ..LocalState::default() });
            assert_eq!(g.watched.and_then(|w| w.before).unwrap_or_default(), before);
        }

        // The game is started again while the background still waits for the files of the
        // session before: what that one left isn't where the new one ends.
        save("1");
        note_start(&game, since);
        save("2");
        let ended = Ended::seen(&game, &Sitting::new(since));
        note_start(&game, next);
        ended.note();
        let noted = state::game("g").watched.unwrap();
        assert_eq!((noted.since, noted.before, noted.after), (next, Some(here(&game).hash), None));
        save("3");
        note_end(&game, &Sitting::new(next));
        assert_eq!(state::game("g").watched.unwrap().after, Some(here(&game).hash));

        // The device sleeps while the background waits: Steam may have brought others by
        // then. Either way no sync waits for it any more.
        for (asleep, counts) in [(0, true), (8 * 3600, false)] {
            let sitting = Sitting::new(Utc::now());
            save("1");
            note_start(&game, sitting.since);
            save("2");
            Ended::seen(&game, &sitting).note_after(|| Duration::from_secs(asleep));
            wait_for_note(&game);
            assert_eq!(state::game("g").watched.unwrap().after, counts.then(|| here(&game).hash), "{asleep}");
        }

        // Whoever wants to know whether the saves here were watched since the last sync
        // waits for that. When the device goes to sleep before it, nobody knows.
        let ours = GameEntry { store: None, ..game.clone() };
        let of = |game: &GameEntry| left_unseen("g", Some(game), &|_| false, &|| true);
        save("1");
        let synced = here(&ours).hash;
        for finished in [true, false] {
            save("1");
            state::update_game("g", |g| *g = at(&synced)).unwrap();
            let sitting = Sitting::new(Utc::now());
            note_start(&ours, sitting.since);
            save("2");
            let ended = Ended::seen(&ours, &sitting);
            std::thread::scope(|s| {
                let asked = s.spawn(|| of(&ours));
                std::thread::sleep(Duration::from_millis(200));
                if finished {
                    ended.note();
                } else {
                    drop(ended);
                }
                assert_eq!(asked.join().unwrap(), (!finished).then(|| synced.clone()));
            });
        }
        // Nobody saw where this came from. Only of a game that Steam keeps does it then go
        // on from nothing.
        save("3");
        assert_eq!([&game, &ours].map(of), [None, Some(synced)]);
    }

    /// The device slept in the middle of a session that goes on. Whoever makes
    /// a version of the saves meanwhile has to know: the program that watches
    /// it, and any other one, by what the launch wrapper says.
    #[test]
    fn that_the_device_slept_is_known_while_the_game_runs() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = paths::TestEnv::new();
        let (game, save) = kept_by_steam(&mut env, tmp.path());
        let slept = || seen_from(&game, &state::game("g"), &here(&game), &|| true).map(|seen| seen.slept);
        let mut sitting = Sitting::new(Utc::now());
        save("1");
        note_start(&game, sitting.since);
        save("2");
        assert_eq!(slept(), Some(false));
        sitting.slept(Duration::from_secs(3600));
        note_looked([("g", sitting)].into_iter());
        assert_eq!(slept(), Some(true));

        // It isn't this program's any more.
        note_looked(std::iter::empty());
        assert_eq!(slept(), None);
        for asleep in [false, true] {
            let sitting = if asleep { sitting } else { Sitting::new(sitting.since) };
            catchup::write_marker(&catchup::marker_file("g"), "playing", Some(&sitting)).unwrap();
            assert_eq!(slept(), Some(asleep));
        }
        std::fs::remove_file(catchup::marker_file("g")).unwrap();

        // Nor does the page forget what was seen while the background waits for
        // the game to finish writing.
        let ended = Ended::seen(&game, &sitting);
        note_looked(std::iter::empty());
        assert_eq!(slept(), Some(true));
        ended.note();
        assert_eq!(slept(), Some(true));
        save("3");
        assert_eq!(slept(), None);
    }

    /// The saves with this content.
    fn saves(hash: &str) -> LocalState {
        let file = crate::snapshot::LocalFile { logical: "data/slot1.sav".into(), abs: PathBuf::new(), size: 1, mtime: 0 };
        LocalState { hash: hash.into(), files: vec![file], ..LocalState::default() }
    }

    /// A device that synced version `id` last.
    fn at(id: &str) -> GameState {
        GameState { last_synced_id: Some(id.into()), last_synced_hash: Some(id.into()), ..GameState::default() }
    }

    /// The saves came along to another line as an older version of it: they are that while
    /// they stay the same, unless the game was begun anew since.
    #[test]
    fn saves_that_came_along_from_another_line() {
        let older = saves("b1");
        let as_here = snapshot::content_hash(&older.entries);
        for (behind, anew, is_that) in [(&as_here[..], false, true), (&as_here, true, false), ("others", false, false)] {
            let st = GameState { behind: Some(behind.into()), anew, ..GameState::default() };
            assert_eq!(local_of(&older, &st).base.map(|b| (b.id, b.content_hash)), is_that.then(|| (String::new(), "b1".into())));
        }
    }

    /// Steam may have brought another device's saves while this one slept, where another
    /// one leaves the game to it. Then nobody saw what these went on from.
    #[test]
    fn a_session_in_which_steam_may_have_brought_others() {
        let line = lineage::tests::line(&["a1", "b1 on a1"]);
        let slept = Watched { since: Utc::now(), before: Some("b1".into()), missing: Vec::new(), after: Some("x".into()), slept: true };
        let st = GameState { watched: Some(slept), ..at("b1") };
        let steams = GameEntry { store: Some(Default::default()), ..GameEntry::default() };
        let of = |game: &GameEntry, brings: bool| {
            let local = local_in(game, &saves("x"), &st, &line, &|| brings);
            (local.base.is_some(), local.watched, local.slept)
        };
        assert_eq!([of(&steams, true), of(&steams, false)], [(false, false, true), (true, true, false)]);
        assert_eq!(of(&GameEntry::default(), true), (true, true, false), "Steam keeps none of these");
        // Without the line nobody can tell, and the version says so.
        assert!(base_unread(&steams, &st, &saves("x")).is_none());
        assert!(seen_before(&steams, &st, &saves("x"), false).unwrap().slept);
    }

    /// Ludonimbus has just taken the saves over from Steam Cloud, and they aren't
    /// what was synced last. The user is asked once, also where a version of the
    /// line is exactly these, unless it was seen that they go on from one of its
    /// versions, or they are the newest.
    #[test]
    fn saves_that_steam_kept_are_asked_about_when_they_are_taken_over() {
        let line = lineage::tests::line(&["a1", "b2 on a1", "b3 on b2"]);
        let session = |before: &str, after: &str| Watched {
            since: Utc::now(),
            before: Some(before.into()),
            missing: Vec::new(),
            after: Some(after.into()),
            slept: false,
        };
        let of = |here: &str, watched: Option<Watched>, st: GameState| {
            let of = |game: GameEntry| local_in(&game, &saves(here), &GameState { watched: watched.clone(), ..st.clone() }, &line, &|| true);
            let still_steams = of(GameEntry { store: Some(Default::default()), ..GameEntry::default() });
            assert!(!still_steams.maybe_steams, "nobody asks here as long as Steam keeps them");
            let ours = of(GameEntry::default());
            (ours.maybe_steams, decide::decide(&ours, &line))
        };
        let was_steams = || GameState { was_steams: true, ..at("a1") };
        let ask = decide::Action::Conflict { candidates: vec!["b3".into()], local_is_candidate: true };
        // Nobody saw a session, or only one after it that changed nothing, or one
        // that began with what nobody had seen.
        for watched in [None, Some(session("b2", "b2")), Some(session("x", "b2"))] {
            assert_eq!(of("b2", watched.clone(), was_steams()), (true, ask.clone()), "{watched:?}");
        }
        assert_eq!(of("b3", None, was_steams()), (true, decide::Action::Adopt { id: "b3".into() }));
        // It is known what they went on from: what was synced last, or the newest.
        assert_eq!(of("x", Some(session("a1", "x")), was_steams()), (false, ask.clone()));
        assert_eq!(of("x", Some(session("b2", "x")), was_steams()), (true, ask.clone()));
        // They are what was synced last, or nothing ever was.
        let never = || GameState { was_steams: true, ..GameState::default() };
        assert_eq!(of("b2", None, GameState { was_steams: true, ..at("b2") }), (false, decide::Action::Pull { id: "b3".into() }));
        assert_eq!(of("b2", None, never()), (false, ask.clone()));
        assert!(matches!(of("x", Some(session("b3", "x")), never()), (false, decide::Action::Push { .. })), "seen to go on from it");

        // What was seen of a session while Steam kept them counts as it did then, until they
        // are synced: also that the device slept, and Steam may have put in others.
        let tmp = tempfile::tempdir().unwrap();
        let mut env = paths::TestEnv::new();
        let (game, save) = kept_by_steam(&mut env, tmp.path());
        let ours = GameEntry { store: None, ..game.clone() };
        save("1");
        let synced = here(&game).hash;
        let at_these = GameState { last_synced_hash: Some(synced.clone()), ..at("a1") };
        let taken_over = |st: &GameState, left: &str, asleep: Duration| {
            save("1");
            state::update_game("g", |g| *g = st.clone()).unwrap();
            let mut sitting = Sitting::new(Utc::now());
            note_start(&game, sitting.since);
            save(left);
            sitting.slept(asleep);
            note_end(&game, &sitting);
            super::taken_over(&game).unwrap();
            let st = state::game("g");
            (st.was_steams, seen_from(&ours, &st, &here(&ours), &|| true).map(|seen| (seen.before == synced, seen.slept)))
        };
        let hour = Duration::from_secs(3600);
        for st in [&at_these, &GameState::default()] {
            assert_eq!(taken_over(st, "2", Duration::ZERO), (true, Some((true, false))), "{:?}", st.last_synced_id);
            assert_eq!(taken_over(st, "2", hour), (true, Some((true, true))), "{:?}", st.last_synced_id);
        }
        // Nothing is new here, whoever kept them.
        assert_eq!(taken_over(&at_these, "1", hour), (false, Some((true, false))));
    }
}
