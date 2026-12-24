//! What the saves of a game that Steam Cloud keeps went on from.
//!
//! The saves of any other game change only when it is played or Ludonimbus
//! writes them: what is played goes on from what this device synced last.
//! Steam changes those of a game it keeps whenever it likes between two
//! sessions, and doesn't say so. There the last sync proves nothing, and a
//! version that names it may replace progress it never had (#367). Only what
//! was seen of the very session counts ([`Watched`]):
//!
//! - what the saves were as it began ([`note_start`]), when a version of the
//!   line holds exactly them, or what this device synced while it went on
//!   ([`super::note_synced`]);
//! - as long as a program watches it that saw it begin: the launch wrapper,
//!   the app or the background service. A session whose end nobody saw (the
//!   power went out, the device slept, the app was closed) may be long over,
//!   and Steam may have changed the saves since.
//!
//! When it ends, what the game left is noted once, as soon as the game has
//! finished writing ([`note_end`], [`note_end_soon`]): not at the next sync,
//! which may come after Steam's next change. From then on it is a fact about
//! two contents, "these went on from those", and holds while the saves are
//! what the game left: for a sync that is tried again later, one that waits
//! for the cloud, or one that another program does.
//!
//! Without all of that nobody can tell. The version made of such saves names
//! none it went on from and goes up beside the newest one, and the devices
//! that Ludonimbus syncs ask.

use super::{carry, local_of, log};
use crate::catchup;
use crate::cloud::decide::{self, Base, Local};
use crate::cloud::line::LineView;
use crate::config::GameEntry;
use crate::snapshot::LocalState;
use crate::state::{self, GameState, Watched};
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
/// finished its own sync by then. Only for a game whose saves Steam Cloud
/// keeps. No request.
pub fn note_start(game: &GameEntry, since: DateTime<Utc>) {
    if !game.backup_only() {
        return;
    }
    watching().insert(id(&game.key), Session { since, ended: false });
    // What was seen of an earlier session says nothing about this one, not
    // even when these saves can't be read.
    let began = Watched { since, before: None, after: None };
    let read = state::update_game(&game.key, |g| g.watched = Some(began)).and_then(|()| carry::local_here(None, game, None, false));
    let noted = read.and_then(|local| match local.is_empty() {
        true => Ok(()),
        false => state::update_game(&game.key, |g| note_before(g, since, &local.hash)),
    });
    if let Err(e) = noted {
        log(format!("{}: can't note what the saves are as the game starts: {e:#}", game.key));
    }
}

/// The saves were `hash` as the session began that began at `since`. Not when
/// they were synced while they were read: it goes on from that then.
fn note_before(g: &mut GameState, since: DateTime<Utc>, hash: &str) {
    if let Some(w) = g.watched.as_mut().filter(|w| w.since == since && w.before.is_none()) {
        w.before = Some(hash.to_string());
    }
}

/// The session of `game` that began at `since` has just ended, and the game
/// has finished writing: note what it left. Only for who saw it run until a
/// moment ago, without a gap (the device slept, the process looked away): in
/// one the game may have ended, and Steam brought something else. Call it
/// before the sync after playing.
pub fn note_end(game: &GameEntry, since: DateTime<Utc>) {
    if game.backup_only() {
        Ended::seen(game, since).note();
    }
}

/// [`note_end`] in the background, once the game had a moment to finish
/// writing. The syncs of this process wait for it ([`wait_for_note`]).
pub fn note_end_soon(game: &GameEntry, since: DateTime<Utc>) {
    if game.backup_only() {
        let ended = Ended::seen(game, since);
        std::thread::spawn(move || {
            // The device slept meanwhile: what is here now may be Steam's.
            if process::rest(FINISHES_WITHIN).is_zero() {
                ended.note();
            }
        });
    }
}

/// This process has looked at what runs: of the sessions it watches, `on`
/// still go on. Any other it lost sight of, unless it saw that one end: the
/// launch wrapper took it over, the game left the library, or there was a
/// gap. Nobody watched that one to its end then.
pub fn note_looked<'a>(on: impl Iterator<Item = (&'a str, DateTime<Utc>)>) {
    let on: Vec<(Id, DateTime<Utc>)> = on.map(|(key, since)| (id(key), since)).collect();
    let here = paths::data_dir();
    watching().retain(|id, s| id.0 != here || s.ended || on.iter().any(|(on, since)| on == id && *since == s.since));
}

/// A session whose end was seen, until what it left is noted, or can't be.
struct Ended {
    id: Id,
    game: GameEntry,
    since: DateTime<Utc>,
}

impl Ended {
    fn seen(game: &GameEntry, since: DateTime<Utc>) -> Ended {
        let id = id(&game.key);
        watching().insert(id.clone(), Session { since, ended: true });
        Ended { id, game: game.clone(), since }
    }

    fn note(self) {
        let key = &self.game.key;
        // Worth nothing without what it went on from.
        let of_it = |w: &Watched| w.since == self.since && w.before.is_some() && w.after.is_none();
        if !state::game(key).watched.as_ref().is_some_and(of_it) {
            return;
        }
        let noted = carry::local_here(None, &self.game, None, false).and_then(|local| {
            state::update_game(key, |g| {
                if let Some(w) = g.watched.as_mut().filter(|w| of_it(w)) {
                    w.after = Some(local.hash.clone());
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

/// Ludonimbus takes the saves of `game` over from Steam Cloud. They go on
/// from what was synced last only when Steam didn't change them since.
pub(crate) fn taken_over(game: &GameEntry) -> Result<()> {
    if !game.backup_only() {
        return Ok(());
    }
    wait_for_note(game);
    let st = state::game(&game.key);
    let settled = match carry::local_here(None, game, None, false) {
        Ok(local) if !local.is_empty() => match went_on_from(game, &st, &local) {
            From::LastSync => true,
            From::Seen(hash) => st.last_synced_hash.as_ref() == Some(&hash),
            From::Unknown => false,
        },
        _ => false,
    };
    state::update_game(&game.key, |g| g.was_steams = !settled && g.last_synced_id.is_some())
}

// ---------------------------------------------------------- what it is for

/// What the saves here went on from, as far as this device can tell.
enum From {
    /// What it synced last: nobody but the game and Ludonimbus changed them
    /// since, or they are that still.
    LastSync,
    /// Saves with this content, seen during the session.
    Seen(String),
    /// Nobody can tell.
    Unknown,
}

/// What the saves here (`local`) went on from. Writes nothing: the page asks
/// too.
fn went_on_from(game: &GameEntry, st: &GameState, local: &LocalState) -> From {
    let steams = game.backup_only() || st.was_steams;
    let as_synced = local_of(local, st).base.is_some_and(|b| b.content_hash == local.hash);
    if !steams || local.is_empty() || as_synced {
        return From::LastSync;
    }
    let Some(seen) = &st.watched else { return From::Unknown };
    let known = match &seen.after {
        // Noted once: anything else that is here now isn't from the game.
        Some(after) => *after == local.hash,
        None => {
            let here = watching().get(&id(&game.key)).is_some_and(|s| s.since == seen.since && !s.ended);
            here || catchup::wrapper_watches(&game.key, seen.since)
        }
    };
    seen.before.clone().filter(|_| known).map_or(From::Unknown, From::Seen)
}

/// [`local_of`] for a sync of `game` with the line in `view`: its base is
/// what the saves here went on from.
pub(super) fn local_in(game: &GameEntry, local: &LocalState, st: &GameState, view: &LineView) -> Local {
    let mut loc = local_of(local, st);
    match went_on_from(game, st, local) {
        From::LastSync => {}
        // Nothing was played: they are what Steam brought. Which version that
        // is, is told by what is in them, and is still to be noted here.
        From::Seen(hash) if hash == local.hash => loc.base = None,
        From::Seen(hash) => {
            let last = loc.base.take().filter(|b| b.content_hash == hash);
            loc.base = last.or_else(|| decide::version_of(&hash, view).map(|s| Base::of(s, view)));
        }
        From::Unknown => loc.base = None,
    }
    // Exactly a newest version, and not what was synced last: somebody put
    // it here (a card that came back, files copied by hand). It didn't go on
    // from the other one, and which one it is, is told by what is in it.
    let put_here = |b: &Base| b.content_hash != local.hash && view.usable().head_entries().any(|h| h.content_hash == local.hash);
    if loc.base.as_ref().is_some_and(put_here) {
        loc.base = None;
    }
    loc
}

/// What the saves here went on from while the line can't be read, and what
/// was seen where that names no version this device knows (its content): for
/// a version that waits in the queue.
pub(super) fn base_unread(game: &GameEntry, st: &GameState, local: &LocalState) -> Option<Base> {
    match went_on_from(game, st, local) {
        // Not when they may be others by now ([`GameState::replacing`]): the
        // version would go over a copy of that one later.
        From::LastSync => st.base().filter(|b| !st.replacing || b.content_hash == local.hash),
        From::Seen(hash) => st.base().filter(|b| b.content_hash == hash),
        From::Unknown => None,
    }
}

/// The content the saves here were seen to go on from, where that had to be
/// seen.
pub(super) fn seen_before(game: &GameEntry, st: &GameState, local: &LocalState) -> Option<String> {
    match went_on_from(game, st, local) {
        From::Seen(hash) => Some(hash),
        From::LastSync | From::Unknown => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_synced_as_a_session_began_stays_what_it_goes_on_from() {
        let since = Utc::now();
        let noted = |watched: Option<Watched>| {
            let mut g = GameState { watched, ..GameState::default() };
            note_before(&mut g, since, "read");
            g.watched.and_then(|w| w.before).unwrap_or_default()
        };
        let began = |since| Watched { since, before: None, after: None };
        assert_eq!(noted(Some(began(since))), "read");
        assert_eq!(noted(Some(Watched { before: Some("synced".into()), ..began(since) })), "synced");
        // Another one began since, or they were replaced while it is played.
        assert_eq!(noted(Some(began(since + chrono::Duration::seconds(1)))), "");
        assert_eq!(noted(None), "");
    }
}
