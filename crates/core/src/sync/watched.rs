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
//!   on from the same saves ([`decide::went_on_from`]): they may have vanished
//!   here and the game begun anew, or others may have come (a memory card).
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
//!   (Dynamic Cloud Sync), so for a game whose saves it keeps that is noted
//!   ([`Watched::slept`]).
//!
//! When it ends, what the game left is noted once, as soon as the game has
//! finished writing ([`note_end`], [`note_end_soon`]): not at the next sync,
//! which may come after another change. From then on it is a fact about two
//! contents, "these went on from those", and holds while the saves are what
//! the game left: for a sync that is tried again later, or one that another
//! program does. A version that has to wait for the cloud takes it along
//! ([`Manifest::saw`]), so that it goes up as it would have at once.
//!
//! And what the cloud had while the saves here were nothing new ([`note_there`],
//! and every sync): what others put there later may stand for what is played
//! here, given up on another device ([`crate::cloud::lineage`]).
//!
//! On a device that is at no version (it never synced, its user hasn't answered
//! yet) what was seen says one thing more. Its saves go by what they equal, as
//! long as nobody knows where they are from. Those that a session left, other
//! than it found them, are progress of this device's own from then on
//! ([`Came::own`]). So are saves that are others than when the last session
//! began, whose end nobody saw.
//!
//! Without all of that nobody can tell. A version of a game that Steam Cloud
//! keeps names none it went on from then and goes up beside the newest one;
//! any other goes on top of what was synced last, as ever, and beside a copy
//! of that. The devices that Ludonimbus syncs ask.

use super::gate::Gate;
use super::run::note_there;
use super::{carry, local_of, log, Ctx};
use crate::catchup;
use crate::cloud::decide::{self, Base, Local};
use crate::cloud::line::LineView;
use crate::cloud::v2::Manifest;
use crate::config::{self, AppConfig, CloudConfig, GameEntry};
use crate::played::Sitting;
use crate::snapshot::{self, LocalState};
use crate::state::{self, Came, GameState, Watched};
use crate::{paths, process};
use anyhow::Result;
use chrono::{DateTime, Utc};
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

/// What the saves of a game were as a session began ([`note_start`]), for
/// [`note_there`].
pub struct AtStart {
    /// When they were about to be read, by the clock on the wall.
    pub(super) read_at: DateTime<Utc>,
    pub(super) saves: LocalState,
}

/// This process sees `game` run since `since`, and goes on watching it: note
/// what its saves are. Best before the game writes any; later is no worse
/// than not at all, as nobody but the game changes them meanwhile. Steam has
/// finished its own sync by then. No request.
pub fn note_start(game: &GameEntry, since: DateTime<Utc>) -> Option<AtStart> {
    if !asked_for(game) {
        return None;
    }
    let read_at = Utc::now();
    let read = || {
        // What was seen of an earlier session says nothing about this one, not
        // even when these saves can't be read.
        let last = began(&game.key, since, None)?;
        let saves = snapshot::local_state(game)?;
        let local = carry::with_carried(None, game, None, false, saves.clone())?;
        if !local.is_empty() {
            state::update_game(&game.key, |g| {
                g.came = came_of(g, last.as_ref(), &local.hash);
                note_before(g, since, &local.hash);
            })?;
        }
        Ok(AtStart { read_at, saves })
    };
    read().map_err(|e: anyhow::Error| log(format!("{}: can't note what the saves are as the game starts: {e:#}", game.key))).ok()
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
/// calls this, and then what the cloud has ([`note_there`]).
pub fn note_start_soon(cfg: &AppConfig, game: &GameEntry, since: DateTime<Utc>) {
    let (cfg, game) = (cfg.clone(), game.clone());
    std::thread::spawn(move || {
        let at_start = note_start(&game, since);
        if let Err(e) = note_there(&Ctx::from_config(cfg), &game, at_start, &Gate::default()) {
            log(format!("{}: can't note what the cloud has as the game starts: {e:#}", game.key));
        }
    });
}

/// Whether anybody will ask what a session of `game` went on from: this device
/// synced it before, or can, or Steam Cloud keeps its saves.
fn asked_for(game: &GameEntry) -> bool {
    game.backup_only() || state::game(&game.key).last_synced_id.is_some() || config::load().is_ok_and(|cfg| cfg.cloud != CloudConfig::None)
}

/// The session that began at `since` is watched from here on. Its saves were
/// `before`, when that is known already. What was noted of the one before it.
fn began(key: &str, since: DateTime<Utc>, before: Option<String>) -> Result<Option<Watched>> {
    watching().insert(id(key), Session { since, slept: false, ended: false });
    let mut last = None;
    state::update_game(key, |g| {
        last = g.watched.take();
        if let Some(here) = &before {
            g.came = came_of(g, last.as_ref(), here);
        }
        g.watched = Some(Watched { since, before, kept: None, after: None, slept: false });
    })?;
    Ok(last)
}

/// The saves were `hash` as the session began that began at `since`. Not when
/// they were synced while they were read: it goes on from that then.
fn note_before(g: &mut GameState, since: DateTime<Utc>, hash: &str) {
    if let Some(w) = g.watched.as_mut().filter(|w| w.since == since && w.before.is_none()) {
        w.before = Some(hash.to_string());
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
        // Worth nothing without what it went on from, except at no version.
        let of_it = |w: &Watched, at_none: bool| w.since == self.since && w.after.is_none() && (w.before.is_some() || at_none);
        let is_noted = |g: &GameState| g.watched.as_ref().is_some_and(|w| of_it(w, g.last_synced_id.is_none()));
        if !is_noted(&state::game(key)) {
            return;
        }
        let noted = carry::local_here(None, &self.game, None, false).and_then(|local| {
            state::update_game(key, |g| {
                if !is_noted(g) {
                    return;
                }
                g.came = came_of(g, g.watched.as_ref(), &local.hash);
                if let Some(w) = &mut g.watched {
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

/// This device put version `m` of the saves here beside the history. What was seen
/// up to now of the session that made them is told with that.
pub(super) fn note_beside(g: &mut GameState, m: &Manifest) {
    g.came = came_of(g, g.watched.as_ref(), &m.content_hash);
    g.came.keep(&m.id);
    let is_own = g.came.own.is_some();
    if let Some(w) = g.watched.as_mut().filter(|_| is_own) {
        w.kept = Some(m.content_hash.clone());
    }
}

/// What is known of the saves `here` after the session `seen` ([`GameState::came`]).
/// Those it didn't find so were played, whatever it found: other ones, none, or some
/// that couldn't be read. Also while it goes on, and when nobody saw how it ended:
/// the launch wrapper was killed, or the power went. Once it is noted what it left,
/// that has been told, as it has of what is beside the history by now
/// ([`note_beside`]).
fn came_of(g: &GameState, seen: Option<&Watched>, here: &str) -> Came {
    let mut came = g.came.clone();
    let is_new = |w: &Watched| w.after.is_none() && w.kept.as_ref().or(w.before.as_ref()).is_none_or(|told| told != here);
    if g.last_synced_id.is_none() && here != snapshot::EMPTY_HASH && seen.is_some_and(is_new) {
        came.played();
    }
    came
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
    let as_synced = |local: LocalState| !local.is_empty() && matches!(went_on_from(game, &st, &local), From::LastSync);
    let settled = carry::local_here(None, game, None, false).is_ok_and(as_synced);
    state::update_game(&game.key, |g| g.was_steams = !settled)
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
/// too.
fn went_on_from(game: &GameEntry, st: &GameState, local: &LocalState) -> From {
    let as_synced = local_of(local, st).base.is_some_and(|b| b.content_hash == local.hash);
    if !steams(game, st) || local.is_empty() || as_synced {
        return From::LastSync;
    }
    seen_from(game, st, local).map_or(From::Unknown, |seen| From::Seen(seen.before))
}

/// Whether Steam Cloud keeps the saves here, or did when they were made.
pub(super) fn steams(game: &GameEntry, st: &GameState) -> bool {
    game.backup_only() || st.was_steams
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
/// What was seen as a session began says nothing where Steam Cloud keeps the
/// saves, the device slept since, and it was at a version that was chosen over
/// what others played after this device did ([`There::over_news`]): Steam may
/// have put that very progress back meanwhile, for the game to go on with. Nor
/// where nobody has looked whether that is so. When it began with other saves
/// than this device was at, that is looked at once it is known which version
/// has them ([`decide::seen_as`]).
///
/// [`There::over_news`]: crate::cloud::lineage::There::over_news
fn seen_from(game: &GameEntry, st: &GameState, local: &LocalState) -> Option<Seen> {
    let seen = st.watched.as_ref()?;
    let slept = match &seen.after {
        // Noted once: anything else that is here now isn't from the game.
        Some(after) => (*after == local.hash).then_some(seen.slept),
        None => {
            let here = watching().get(&id(&game.key)).filter(|s| s.since == seen.since).map(|s| s.slept);
            let there = catchup::wrapper_watches(&game.key, seen.since).map(|sitting| slept_in(&sitting));
            here.max(there)
        }
    };
    let (before, slept) = (seen.before.clone()?, slept? && steams(game, st));
    let nobody_can_tell = slept && st.last_synced_hash.as_ref() == Some(&before) && st.there.over_news != Some(false);
    (!nobody_can_tell).then_some(Seen { before, slept })
}

/// [`local_of`] for a sync of `game` with the line in `view` on `device`: its base
/// is what the saves here went on from, and whether that was seen.
pub(super) fn local_in(device: &str, game: &GameEntry, local: &LocalState, st: &GameState, view: &LineView) -> Local {
    let mut loc = local_of(local, st);
    // A version of 0.6 has its vector only from the line.
    if let Some(s) = loc.base.as_ref().and_then(|b| view.get(&b.id)).filter(|_| loc.there.line.is_empty()) {
        loc.there.line = s.vv.clone();
    }
    let seen = seen_from(game, st, local);
    loc.slept = seen.as_ref().is_some_and(|seen| seen.slept);
    let was_at_one = loc.base.is_some();
    match went_on_from(game, st, local) {
        From::LastSync => {}
        // Nothing was played: they are what Steam brought, or what was played
        // before and nobody saw.
        From::Seen(hash) if hash == local.hash => loc.base = None,
        From::Seen(hash) => {
            let last = loc.base.take().filter(|b| b.content_hash == hash);
            loc.base = last.or_else(|| decide::seen_as(&hash, &loc, &st.past, view).map(|s| Base::of(s, view)));
        }
        From::Unknown => loc.base = None,
    }
    loc.maybe_steams = was_at_one && loc.base.is_none() && !game.backup_only();
    // Exactly a newest version, and not what was synced last: somebody put
    // it here (a card that came back, files copied by hand). It didn't go on
    // from the other one, and which one it is, is told by what is in it.
    let put_here = |b: &Base| b.content_hash != local.hash && view.usable().head_entries().any(|h| h.content_hash == local.hash);
    if loc.base.as_ref().is_some_and(put_here) {
        loc.base = None;
    }
    loc.watched = loc.base.as_ref().is_some_and(|b| seen.is_some_and(|seen| seen.before == b.content_hash));
    let came = came_of(st, st.watched.as_ref(), &local.hash);
    loc.own = came.own;
    loc.kept = match loc.own {
        Some(_) => came.kept.into_iter().filter(|id| view.get(id).is_some_and(|s| s.content_hash == local.hash)).collect(),
        None => view.kept_by(device, &local.hash),
    };
    loc
}

/// What the saves here went on from while the line can't be read, for a
/// version that waits in the queue.
pub(super) fn base_unread(game: &GameEntry, st: &GameState, local: &LocalState) -> Option<Base> {
    match went_on_from(game, st, local) {
        From::LastSync => st.base(),
        From::Seen(hash) => st.base().filter(|b| b.content_hash == hash),
        From::Unknown => None,
    }
}

/// The version this device is at, when the saves here (of `key`, which is
/// `game` where the caller has it) are others by now and only likely to go on
/// from it: nobody saw that they do. Or when they do, and may be what was
/// `given_up` elsewhere. Saves that can't be read now count as that. Reads
/// them.
pub(super) fn left_unseen(key: &str, game: Option<&GameEntry>, given_up: &dyn Fn(&Local) -> bool) -> Option<String> {
    let known = match game {
        Some(_) => None,
        None => config::load().ok()?.game(key).cloned(),
    };
    let game = game.or(known.as_ref())?;
    wait_for_note(game);
    let local = carry::local_here(None, game, None, false);
    let st = state::game(key);
    let unseen = local.map_or(true, |local| {
        let at = st.last_synced_hash.as_deref();
        let others = !local.is_empty() && at != Some(local.hash.as_str());
        let seen = seen_from(game, &st, &local);
        let on_it = match went_on_from(game, &st, &local) {
            From::LastSync => true,
            From::Seen(hash) => at == Some(hash.as_str()),
            From::Unknown => false,
        };
        let these = Local { slept: seen.as_ref().is_some_and(|seen| seen.slept), ..local_of(&local, &st) };
        others && on_it && (seen.is_none_or(|seen| Some(seen.before.as_str()) != at) || given_up(&these))
    });
    st.last_synced_id.filter(|_| unseen)
}

/// What the saves here were seen to go on from, for a version made of them.
/// One that names none it went on from, as this device never synced the game,
/// says so only where Steam Cloud keeps the saves.
pub(super) fn seen_before(game: &GameEntry, st: &GameState, local: &LocalState, names_one: bool) -> Option<Seen> {
    match went_on_from(game, st, local) {
        From::LastSync if !names_one => None,
        From::LastSync | From::Seen(_) => seen_from(game, st, local),
        From::Unknown => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::{sync, Outcome, Resolution};
    use super::*;
    use crate::cloud::decide::Own;
    use crate::cloud::lineage::{self, There};
    use crate::snapshot::Trigger;
    use std::time::Instant;

    #[test]
    fn what_was_synced_as_a_session_began_stays_what_it_goes_on_from() {
        let since = Utc::now();
        let noted = |watched: Option<Watched>| {
            let mut g = GameState { watched, ..GameState::default() };
            note_before(&mut g, since, "read");
            g.watched.and_then(|w| w.before).unwrap_or_default()
        };
        let began = |since| Watched { since, before: None, kept: None, after: None, slept: false };
        assert_eq!(noted(Some(began(since))), "read");
        assert_eq!(noted(Some(Watched { before: Some("synced".into()), ..began(since) })), "synced");
        // Another one began since, or they were replaced while it is played.
        assert_eq!(noted(Some(began(since + chrono::Duration::seconds(1)))), "");
        assert_eq!(noted(None), "");
    }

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

    /// The game is started again while the background still waits for the files
    /// of the session before: what that one left isn't where the new one ends.
    #[test]
    fn what_a_session_left_isnt_noted_of_the_next_one() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = paths::TestEnv::new();
        let (game, save) = kept_by_steam(&mut env, tmp.path());
        let first = Utc::now();
        let next = first + chrono::Duration::seconds(1);
        save("1");
        note_start(&game, first);
        save("2");
        let ended = Ended::seen(&game, &Sitting::new(first));
        note_start(&game, next);
        ended.note();
        let noted = state::game("g").watched.unwrap();
        assert_eq!((noted.since, noted.before, noted.after), (next, Some(here(&game).hash), None));

        // And that one is watched to its end.
        save("3");
        note_end(&game, &Sitting::new(next));
        assert_eq!(state::game("g").watched.unwrap().after, Some(here(&game).hash));
    }

    /// The device slept in the middle of a session that goes on. Whoever makes
    /// a version of the saves meanwhile has to know: the program that watches
    /// it, and any other one, by what the launch wrapper says.
    #[test]
    fn that_the_device_slept_is_known_while_the_game_runs() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = paths::TestEnv::new();
        let (game, save) = kept_by_steam(&mut env, tmp.path());
        let slept = || seen_from(&game, &state::game("g"), &here(&game)).map(|seen| seen.slept);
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

    /// The device sleeps while the background waits for the game to finish
    /// writing: Steam may have brought others by then, so the saves that are
    /// here aren't what the session left.
    #[test]
    fn what_is_here_once_the_device_slept_isnt_what_a_session_left() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = paths::TestEnv::new();
        let (game, save) = kept_by_steam(&mut env, tmp.path());
        let left = |slept: Duration| {
            let sitting = Sitting::new(Utc::now());
            save("1");
            note_start(&game, sitting.since);
            save("2");
            Ended::seen(&game, &sitting).note_after(|| slept);
            // Either way no sync waits for it any more.
            wait_for_note(&game);
            state::game("g").watched.unwrap().after
        };
        assert_eq!(left(Duration::ZERO), Some(here(&game).hash));
        assert_eq!(left(Duration::from_secs(8 * 3600)), None);
    }

    /// What the cloud has as a game starts counts with the saves it began with, as
    /// long as nobody can have been given what it writes meanwhile. When the cloud
    /// takes longer, the game has saved since and nothing is noted.
    #[test]
    fn what_the_cloud_has_counts_with_the_saves_a_game_began_with() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = paths::TestEnv::new();
        let (game, save) = kept_by_steam(&mut env, tmp.path());
        let game = GameEntry { auto_sync: true, ..game };
        let cloud = tmp.path().join("cloud");
        std::fs::create_dir(&cloud).unwrap();
        config::update(|c| {
            c.cloud = config::CloudConfig::LocalFolder { path: cloud };
            c.games.push(game.clone());
            Ok(())
        })
        .unwrap();
        let ctx = Ctx::load().unwrap();
        save("1");
        assert!(matches!(sync(&ctx, &game, Resolution::Auto, Trigger::Manual).unwrap(), Outcome::Uploaded { .. }));
        // This device has looked at nothing yet.
        let new = || {
            save("1");
            state::update_game("g", |g| g.there = There::default()).unwrap();
        };
        let noted = || state::game("g").there != There::default();
        for (seconds, counts) in [(0, true), (120, false)] {
            new();
            let at_start = note_start(&game, Utc::now()).unwrap();
            save("2");
            let read_at = at_start.read_at - chrono::Duration::seconds(seconds);
            note_there(&ctx, &game, Some(AtStart { read_at, ..at_start }), &Gate::default()).unwrap();
            assert_eq!(noted(), counts, "read {seconds} seconds ago");
        }

        // The background does both.
        new();
        note_start_soon(&ctx.cfg, &game, Utc::now());
        let until = Instant::now() + Duration::from_secs(20);
        while !noted() {
            assert!(Instant::now() < until, "nobody looked what the cloud has");
            std::thread::sleep(Duration::from_millis(20));
        }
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

    /// The device slept, and Steam may have put back meanwhile what a user gave up
    /// for the version it was at: nothing that was seen of the session says what
    /// its saves went on from, for whichever way they go up. Nor when nobody has
    /// looked whether that is so.
    #[test]
    fn nobody_can_tell_where_steam_may_have_put_back_what_was_given_up() {
        let line = lineage::tests::line(&["a1", "b1 on a1", "c1 on a1 over b1 like a1 restored"]);
        let (ours, steams) = (GameEntry::default(), GameEntry { store: Some(Default::default()), ..GameEntry::default() });
        let there = |over_news: Option<bool>| There { over_news, ..line.there_at("c1") };
        let known = |game: &GameEntry, slept: bool, there: There| {
            let seen = Watched { since: Utc::now(), before: Some("a1".into()), kept: None, after: Some("x".into()), slept };
            let st = GameState { watched: Some(seen), there, last_synced_hash: Some("a1".into()), ..at("c1") };
            let here = local_in("a", game, &saves("x"), &st, &line);
            let unread = base_unread(game, &st, &saves("x")).is_some();
            assert_eq!((here.base.is_some(), here.watched), (unread, seen_before(game, &st, &saves("x"), true).is_some()));
            (unread, here.watched, here.slept)
        };
        let (all, nothing) = ((true, true, true), (false, false, false));
        assert_eq!([Some(false), Some(true), None].map(|over_news| known(&steams, true, there(over_news))), [all, nothing, nothing]);
        assert_eq!(known(&steams, false, there(Some(true))), (true, true, false), "it was awake all the time");
        assert_eq!(known(&ours, true, there(Some(true))), (true, true, false), "Steam puts nothing there");
    }

    /// The same, of a session that began with saves Steam had brought before, or
    /// on a device that never synced: which version those are is told by the line,
    /// and then whether anything was given up for it since this device had
    /// progress of its own.
    #[test]
    fn the_line_tells_what_steam_may_have_put_back_when_it_had_brought_the_saves() {
        let line = lineage::tests::line(&["a1", "b1 on a1", "b2 on b1", "c1 on b1 over b2 like b1 restored"]);
        let game = GameEntry { store: Some(Default::default()), ..GameEntry::default() };
        let base = |st: &GameState, slept: bool, past: There| {
            let seen = Watched { since: Utc::now(), before: Some("b1".into()), kept: None, after: Some("x".into()), slept };
            // It heard of all there is, and nothing was given up for what it was at.
            let there = There { over_news: Some(false), ..line.there_at("c1") };
            local_in("a", &game, &saves("x"), &GameState { watched: Some(seen), there, past, ..st.clone() }, &line).base.map(|b| b.id)
        };
        for st in [at("a1"), GameState::default()] {
            assert_eq!(base(&st, false, There::default()).as_deref(), Some("b1"));
            assert_eq!(base(&st, true, line.there_at("b2")).as_deref(), Some("b1"));
            assert_eq!(base(&st, true, line.there_at("a1")), None);
        }
    }

    /// The saves here are others than what was synced last, and exactly another
    /// newest version: somebody put them here. They don't go on from what was
    /// synced last, which is one more newest version, and the user is asked
    /// about that one too.
    #[test]
    fn saves_that_are_another_newest_version_were_put_here() {
        let line = lineage::tests::line(&["a1", "a2 on a1", "b1 on a1", "c1 on a1"]);
        let of = |here: &str| local_in("a", &GameEntry::default(), &saves(here), &at("a2"), &line);
        let goes_on_from = |here: &str| of(here).base.map(|b| b.id);
        assert_eq!(["a2", "x", "a1", "b1"].map(goes_on_from), [Some("a2".into()), Some("a2".into()), Some("a2".into()), None]);
        let decide::Action::Push { bases, .. } = decide::over(&of("b1"), &line, "c1") else { panic!("nothing to upload") };
        assert_eq!(["a2", "b1", "c1"].map(|id| bases.iter().any(|vv| vv.contains(&line.at(id).vv))), [false, true, true]);
    }

    /// This device is at no version. Of saves nobody saw coming all there is to go by
    /// is what they equal. Those a session left, other than it found them, are progress
    /// of its own, also while it goes on.
    #[test]
    fn what_was_played_at_no_version_is_progress_of_its_own() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = paths::TestEnv::new();
        let (game, save) = kept_by_steam(&mut env, tmp.path());
        let line = lineage::tests::line(&["a1", "b1 on a1"]);
        let own = || local_in("a", &game, &here(&game), &state::game("g"), &line).own;
        let session = |st: GameState, found: Option<&str>, left: &str| {
            state::update_game("g", |g| *g = st).unwrap();
            let sitting = Sitting::new(Utc::now());
            match found {
                Some(found) => {
                    save(found);
                    note_start(&game, sitting.since);
                }
                // It couldn't be read as it began.
                None => drop(began("g", sitting.since, None).unwrap()),
            }
            save(left);
            let while_it_goes_on = own();
            note_end(&game, &sitting);
            assert_eq!(own(), while_it_goes_on);
            while_it_goes_on
        };
        let (at_none, begun) = (GameState::default, || GameState { came: Came::begun(), ..GameState::default() });
        assert_eq!(session(at_none(), Some("1"), "2"), Some(Own::Played));
        assert_eq!(session(at_none(), None, "2"), Some(Own::Played));
        assert_eq!(session(at_none(), Some("1"), "1"), None, "it was only looked at");
        assert_eq!((session(begun(), Some("1"), "1"), session(begun(), Some("1"), "2")), (Some(Own::Begun), Some(Own::Begun)));
        assert_eq!((session(at("a1"), Some("1"), "2"), session(at("a1"), None, "2")), (None, None));
        // Nobody saw how it ended. The next one begins with what it left.
        let next = |left: &str, as_read: bool| {
            note_looked(std::iter::empty());
            save(left);
            let between = own();
            let sitting = Sitting::new(Utc::now());
            match as_read {
                true => note_start_as(&game, sitting.since, &here(&game).hash),
                false => drop(note_start(&game, sitting.since)),
            }
            note_end(&game, &sitting);
            assert_eq!(own(), between);
            between
        };
        for (st, as_read, own) in [(at_none(), true, Some(Own::Played)), (at_none(), false, Some(Own::Played)), (at("a1"), true, None)] {
            assert_eq!(session(st, Some("1"), "1"), None);
            note_start(&game, Utc::now());
            assert_eq!(next("1", as_read), None);
            note_start(&game, Utc::now());
            assert_eq!((next("2", as_read), next("1", as_read)), (own, own), "until somebody chose");
        }
        // Somebody put others here once the game had ended: that is none of what it
        // left. Also when it left nothing, whatever it began with.
        assert_eq!(session(at_none(), Some("1"), "1"), None);
        save("3");
        assert_eq!(own(), None);
        for found in [None, Some("1")] {
            state::update_game("g", |g| *g = at_none()).unwrap();
            let sitting = Sitting::new(Utc::now());
            match found {
                Some(found) => save(found),
                None => std::fs::remove_file(tmp.path().join("slot1.sav")).unwrap(),
            }
            note_start(&game, sitting.since);
            let _ = std::fs::remove_file(tmp.path().join("slot1.sav"));
            note_end(&game, &sitting);
            save("3");
            assert_eq!(own(), None, "{found:?}");
        }
    }

    /// Saves that came along to another line as an older version of it are that while
    /// they stay the same, and nobody saw anything played since.
    #[test]
    fn saves_that_came_along_as_an_older_version() {
        let here = saves("b1");
        let base = |behind: &str, came: Came| {
            let st = GameState { behind: Some(behind.into()), came, ..GameState::default() };
            local_of(&here, &st).base.map(|b| (b.id, b.content_hash))
        };
        let as_here = snapshot::content_hash(&here.entries);
        let mut played = Came::default();
        played.played();
        assert_eq!(base(&as_here, Came::default()), Some((String::new(), "b1".into())));
        assert_eq!((base(&as_here, played), base("others", Came::default())), (None, None));
    }

    /// What this device puts beside the history is of the saves as they are then, also
    /// in the middle of a session, or after one that nobody saw end. What comes after
    /// that is none of it, not even when it looks the same.
    #[test]
    fn what_a_device_put_beside_is_of_the_saves_as_they_were() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = paths::TestEnv::new();
        let (game, save) = kept_by_steam(&mut env, tmp.path());
        let beside = |id: &str| {
            let m = Manifest { id: id.into(), content_hash: here(&game).hash, ..Manifest::default() };
            state::update_game("g", |g| note_beside(g, &m)).unwrap();
        };
        let kept = || state::game("g").came.kept.join(" ");
        let session = |left: &str, seen_to_its_end: bool| {
            let sitting = Sitting::new(Utc::now());
            note_start(&game, sitting.since);
            save(left);
            match seen_to_its_end {
                true => note_end(&game, &sitting),
                false => note_looked(std::iter::empty()),
            }
        };
        for seen in [true, false] {
            state::update_game("g", |g| *g = GameState::default()).unwrap();
            save("1");
            beside("a1");
            assert_eq!(kept(), "", "nobody knows where these are from");
            session("2", seen);
            beside("a2");
            assert_eq!(kept(), "a2", "{seen}");
            session("2", seen);
            session("2", seen);
            beside("a3");
            assert_eq!(kept(), "a2 a3", "{seen}");
            session("1", seen);
            session("2", true);
            assert_eq!(kept(), "", "{seen}: it was played to that once more");
        }
        // While one goes on.
        let sitting = Sitting::new(Utc::now());
        note_start(&game, sitting.since);
        save("3");
        beside("a4");
        note_end(&game, &sitting);
        assert_eq!(kept(), "a4", "nothing was played since");
        // At a version of the line there is nothing to keep apart.
        state::update_game("g", |g| *g = at("a1")).unwrap();
        session("5", false);
        let before = state::game("g");
        beside("a5");
        assert_eq!((state::game("g").came, state::game("g").watched), (before.came, before.watched));
    }

    /// Versions of its own count only for the saves they are of: what is played on
    /// from there is in none of them.
    #[test]
    fn versions_a_device_made_of_its_own_progress() {
        let line = lineage::tests::line(&["a1", "d1 beside", "d2 beside like d1", "d3 beside like a1"]);
        let kept =
            |here: &str, came: Came| local_in("d", &GameEntry::default(), &saves(here), &GameState { came, ..GameState::default() }, &line).kept.join(" ");
        let of_d = |ids: &[&str]| Came { kept: ids.iter().map(|id| id.to_string()).collect(), ..Came::begun() };
        assert_eq!((kept("d1", of_d(&["d1", "d9"])), kept("x", of_d(&["d1"]))), ("d1".into(), String::new()));
        assert_eq!((kept("a1", of_d(&["d1"])), kept("a1", Came::default())), (String::new(), "d3".into()));
    }

    /// Steam brought another device's version, and nothing was played yet: this
    /// device is at that one from now on.
    #[test]
    fn what_steam_brought_is_noted_before_it_is_played() {
        let line = lineage::tests::line(&["a1", "b1 on a1"]);
        let game = GameEntry { store: Some(Default::default()), ..GameEntry::default() };
        let seen = Watched { since: Utc::now(), before: Some("b1".into()), kept: None, after: Some("b1".into()), slept: false };
        let brought = local_in("a", &game, &saves("b1"), &GameState { watched: Some(seen), ..at("a1") }, &line);
        assert_eq!(decide::decide(&brought, &line), decide::Action::Adopt { id: "b1".into() });
    }

    /// Ludonimbus has just taken the saves over from Steam Cloud, and they aren't
    /// what was synced last. The user is asked once, also where a version of the
    /// line is exactly these, unless it was seen that they go on from one of its
    /// versions, or they are the newest.
    #[test]
    fn saves_that_steam_kept_are_asked_about_when_they_are_taken_over() {
        let line = lineage::tests::line(&["a1", "b2 on a1", "b3 on b2"]);
        let session =
            |before: &str, after: &str| Watched { since: Utc::now(), before: Some(before.into()), kept: None, after: Some(after.into()), slept: false };
        let of = |here: &str, watched: Option<Watched>, st: GameState| {
            let of = |game: GameEntry| local_in("a", &game, &saves(here), &GameState { watched: watched.clone(), ..st.clone() }, &line);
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
        // It is known what they went on from.
        for before in ["a1", "b2"] {
            assert_eq!(of("x", Some(session(before, "x")), was_steams()), (false, ask.clone()), "{before}");
        }
        // They are what was synced last, or nothing ever was.
        let never = || GameState { was_steams: true, ..GameState::default() };
        for st in [GameState { was_steams: true, ..at("b2") }, never()] {
            assert_eq!(of("b2", None, st), (false, decide::Action::Pull { id: "b3".into() }));
        }
        assert!(matches!(of("x", Some(session("b3", "x")), never()), (false, decide::Action::Push { .. })), "seen to go on from it");
    }

    /// What was seen of a session while Steam Cloud kept the saves counts as it did
    /// then when Ludonimbus has taken them over, until they are synced: also that the
    /// device slept, and Steam may have put in others.
    #[test]
    fn a_session_was_steams_when_the_saves_are_taken_over_after_it() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = paths::TestEnv::new();
        let (game, save) = kept_by_steam(&mut env, tmp.path());
        let ours = GameEntry { store: None, ..game.clone() };
        save("1");
        let synced = here(&game).hash;
        let there = There { over_news: Some(false), ..There::default() };
        let at_these = GameState { there, last_synced_hash: Some(synced.clone()), ..at("a1") };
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
            (st.was_steams, seen_from(&ours, &st, &here(&ours)).map(|seen| (seen.before == synced, seen.slept)))
        };
        let hour = Duration::from_secs(3600);
        for st in [&at_these, &GameState::default()] {
            assert_eq!(taken_over(st, "2", Duration::ZERO), (true, Some((true, false))), "{:?}", st.last_synced_id);
            assert_eq!(taken_over(st, "2", hour), (true, Some((true, true))), "{:?}", st.last_synced_id);
        }
        // Nothing is new here, whoever kept them.
        assert_eq!(taken_over(&at_these, "1", hour), (false, Some((true, false))));
    }

    /// Whoever wants to know whether the saves here were watched since the last
    /// sync waits until the game has finished writing them. When the device goes
    /// to sleep before that, nobody knows what it left.
    #[test]
    fn what_a_game_still_writes_isnt_what_it_left() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = paths::TestEnv::new();
        let (game, save) = kept_by_steam(&mut env, tmp.path());
        let ours = GameEntry { store: None, ..game.clone() };
        let of = |game: &GameEntry| left_unseen("g", Some(game), &|_| false);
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
        // Nobody saw where this came from. Only of a game that Steam keeps does
        // it then go on from nothing.
        save("3");
        assert_eq!([&game, &ours].map(of), [None, Some(synced)]);
    }

    /// Of a game that this device never synced, a version says what the session
    /// began with only where Steam Cloud keeps the saves: with the cloud at
    /// hand, too, nothing else is gone by there, while for any other game the
    /// user is asked the first time.
    #[test]
    fn a_first_version_says_what_it_began_with_where_steam_keeps_the_saves() {
        let seen = Watched { since: Utc::now(), before: Some("b1".into()), kept: None, after: Some("x".into()), slept: false };
        let never_synced = GameState { watched: Some(seen), ..GameState::default() };
        let began_with = |game: &GameEntry, st: &GameState| seen_before(game, st, &saves("x"), st.last_synced_id.is_some()).map(|s| s.before);
        let (ours, steams) = (GameEntry::default(), GameEntry { store: Some(Default::default()), ..GameEntry::default() });
        assert_eq!([&ours, &steams].map(|game| began_with(game, &never_synced)), [None, Some("b1".to_string())]);
        let synced = GameState { watched: never_synced.watched.clone(), ..at("a1") };
        assert_eq!(began_with(&ours, &synced), Some("b1".to_string()));
    }

    /// A device that comes from 0.6 has noted no more than which version it was
    /// at. What there was by then is told by the line: only what came later can
    /// be what was played here since.
    #[test]
    fn what_there_was_as_0_6_synced_last() {
        let line = lineage::tests::line(&["a1", "b1 on a1", "c1 on b1 like b1"]);
        let seen = Watched { since: Utc::now(), before: Some("b1".into()), kept: None, after: Some("x".into()), slept: false };
        let st = GameState { watched: Some(seen), ..at("b1") };
        let from_0_6 = local_in("a", &GameEntry::default(), &saves("x"), &st, &line);
        assert_eq!(from_0_6.there.line, line.at("b1").vv);
        assert_eq!(decide::went_on_from(&from_0_6, &line).map(|h| h.id.as_str()), Some("c1"));
        // What was noted counts.
        let noted = GameState { last_synced_vv: line.at("a1").vv, ..st };
        assert_eq!(local_in("a", &GameEntry::default(), &saves("x"), &noted, &line).there.line, line.at("a1").vv);
    }
}
