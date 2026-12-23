//! What the saves of a game that Steam Cloud keeps went on from.
//!
//! Ludonimbus syncs any other game itself: what is played goes on from what
//! this device synced last. Steam changes the saves of a game it keeps
//! whenever it likes between two sessions, so there that proves nothing, and
//! a version that names it may take the place of progress it doesn't have
//! (#367). Only what was seen of the very session counts:
//!
//! - what the saves were as it began ([`note_start`]), when a version of the
//!   line holds exactly them, or
//! - what this device uploaded since ([`super::mark_synced`]).
//!
//! It counts for that session alone, and only on the word of whoever watched
//! it all the way: the launch wrapper, or the background that saw the game
//! start ([`note_end`]). A session whose end nobody saw (the power went out,
//! the app was closed) may be long over, and Steam may have changed the
//! saves since. Once it has ended, what is known is a fact about two
//! contents, "these went on from those", and holds as long as the saves are
//! what they were at the end: for a sync that is tried again later, or one
//! that another process does.
//!
//! Without any of it nobody can tell, and the version says so: it names none
//! it went on from. The other devices then ask.

use super::{carry, local_of, log};
use crate::catchup;
use crate::cloud::decide::{Base, Local};
use crate::cloud::line::LineView;
use crate::cloud::v2::IndexEntry;
use crate::config::GameEntry;
use crate::snapshot::LocalState;
use crate::state::{self, GameState, Watched};
use anyhow::Result;
use chrono::{DateTime, Utc};
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// The sessions this process watches, by game: since when, and when they
/// ended.
static WATCHING: Mutex<BTreeMap<String, (DateTime<Utc>, Option<Instant>)>> = Mutex::new(BTreeMap::new());

/// So long after the end the saves still are what the game left, and not
/// what Steam brought for the next session.
const JUST_ENDED: Duration = Duration::from_secs(5 * 60);

fn watching() -> MutexGuard<'static, BTreeMap<String, (DateTime<Utc>, Option<Instant>)>> {
    WATCHING.lock().unwrap_or_else(|e| e.into_inner())
}

/// This process sees a game run since `since`, and goes on watching it: note
/// what its saves are. Best before the game writes any; later is no worse
/// than not at all, as nobody but the game changes them meanwhile. Steam has
/// finished its own sync by then. For a game whose saves Steam Cloud keeps;
/// nothing for any other. No request.
pub fn note_start(game: &GameEntry, since: DateTime<Utc>) {
    if !game.backup_only() {
        return;
    }
    watching().insert(game.key.clone(), (since, None));
    // What was seen of an earlier session says nothing about this one, not
    // even when these saves can't be read.
    let began = Watched { since, saves: None, left: None };
    let seen = state::update_game(&game.key, |g| g.watched = Some(began)).and_then(|_| carry::local_here(None, game, None, false));
    let noted = seen.and_then(|local| {
        state::update_game(&game.key, |g| {
            // Not over what was uploaded while they were read.
            if let Some(w) = g.watched.as_mut().filter(|w| w.since == since && w.saves.is_none() && !local.is_empty()) {
                w.saves = Some(local.hash.clone());
            }
        })
    });
    if let Err(e) = noted {
        log(format!("{}: can't note what the saves are as the game starts: {e:#}", game.key));
    }
}

/// The session of `key` that began at `since` has just ended. Only for who
/// saw it run until a moment ago, without a gap (the device slept, the
/// process looked away): in one the game may have ended, and Steam brought
/// something else. Call it before the sync after playing.
pub fn note_end(key: &str, since: DateTime<Utc>) {
    watching().insert(key.to_string(), (since, Some(Instant::now())));
}

/// This process has looked at what runs: of the sessions it watches, `on`
/// still go on. Any other it lost sight of, unless it said that it ended
/// ([`note_end`]): the launch wrapper took it over, the game left the
/// library, or there was a gap. Nobody watched that one to its end then.
pub fn note_looked<'a>(on: impl Iterator<Item = (&'a str, DateTime<Utc>)>) {
    let on: Vec<(&str, DateTime<Utc>)> = on.collect();
    watching().retain(|key, (since, ended)| ended.is_some() || on.contains(&(key.as_str(), *since)));
}

/// What the saves here, `now`, went on from: the content of it. `None` when
/// nobody can tell. Writes nothing: the page asks too.
fn went_on_from(game: &GameEntry, st: &GameState, now: &str) -> Option<String> {
    let seen = st.watched.as_ref()?;
    let here = watching().get(&game.key).copied().filter(|(since, _)| *since == seen.since);
    let known = match (&seen.left, here) {
        // What it left is noted once: anything else here later isn't from it.
        (Some(left), _) => left == now,
        (None, Some((_, Some(ended)))) => ended.elapsed() < JUST_ENDED,
        (None, Some((_, None))) => true,
        (None, None) => catchup::wrapper_watches(&game.key, seen.since),
    };
    seen.saves.clone().filter(|_| known)
}

/// Before anything is made of the saves of a game whose session, watched by
/// this process, has just ended: note what it left. That holds from then on,
/// also for a sync that waits for the cloud, or another process that goes on
/// from here (a launch wrapper hands over what takes too long).
pub(super) fn note_left(game: &GameEntry) {
    let ended = |w: &Watched| {
        let of_it = watching().get(&game.key).copied().filter(|(since, _)| *since == w.since);
        w.left.is_none() && of_it.is_some_and(|(_, ended)| ended.is_some_and(|t| t.elapsed() < JUST_ENDED))
    };
    if !game.backup_only() || !state::game(&game.key).watched.as_ref().is_some_and(ended) {
        return;
    }
    let noted = carry::local_here(None, game, None, false).and_then(|local| {
        state::update_game(&game.key, |g| {
            if let Some(w) = g.watched.as_mut().filter(|w| ended(w)) {
                w.left = Some(local.hash.clone());
            }
        })
    });
    if let Err(e) = noted {
        log(format!("{}: can't note what the game left: {e:#}", game.key));
    }
}

/// Ludonimbus takes the saves of `game` over from Steam Cloud. They go on
/// from what was synced last only when Steam didn't change them since.
pub(crate) fn taken_over(game: &GameEntry) -> Result<()> {
    if !game.backup_only() {
        return Ok(());
    }
    let st = state::game(&game.key);
    let last = st.last_synced_hash.as_deref();
    let here = carry::local_here(None, game, None, false).ok().filter(|l| !l.is_empty());
    let settled = here.is_some_and(|l| last == Some(l.hash.as_str()) || went_on_from(game, &st, &l.hash).as_deref() == last);
    state::update_game(&game.key, |g| g.was_steams = !settled && g.last_synced_id.is_some())
}

/// Whether Steam Cloud may have changed the saves since the last sync: it
/// keeps them, or did until a moment ago. What was synced last says nothing
/// then of what they went on from.
fn steams(game: &GameEntry, st: &GameState) -> bool {
    game.backup_only() || st.was_steams
}

/// [`local_of`] for a sync of `game` with the line in `view`.
pub(super) fn local_in(game: &GameEntry, local: &LocalState, st: &GameState, view: &LineView) -> Local {
    let mut loc = local_of(local, st);
    // Still what was synced last, whatever happened in between.
    let as_synced = |b: &Base| loc.content_hash.as_deref() == Some(b.content_hash.as_str());
    if !steams(game, st) || local.is_empty() || loc.base.as_ref().is_some_and(as_synced) {
        return loc;
    }
    let was = went_on_from(game, st, &local.hash);
    loc.base = was.as_deref().and_then(|was| loc.base.take().filter(|b| b.content_hash == was).or_else(|| version_of(was, view).map(|s| Base::of(s, view))));
    match &loc.base {
        Some(b) => log(format!("{}: these saves went on from {}", game.key, b.id)),
        None => log(format!("{}: nobody can tell what these saves went on from", game.key)),
    }
    loc
}

/// The version of the line that holds exactly the saves `hash`: a newest one
/// when one of them does.
pub(super) fn version_of<'a>(hash: &str, view: &'a LineView) -> Option<&'a IndexEntry> {
    let same = |s: &&IndexEntry| !s.is_side() && s.content_hash == hash;
    view.head_entries().find(same).or_else(|| view.snapshots.iter().rev().find(same))
}

/// [`local_in`] while the line can't be read: only what this device synced
/// last, where the saves here went on from that.
pub(super) fn base_unread(game: &GameEntry, st: &GameState, local: &LocalState) -> Option<Base> {
    let was = seen_before(game, st, local);
    st.base().filter(|b| was.is_none_or(|was| was.as_deref() == Some(b.content_hash.as_str())))
}

/// The content the saves here were seen to go on from. `None` where nothing
/// has to be seen: what was synced last says it. `Some(None)`: nobody saw.
pub(super) fn seen_before(game: &GameEntry, st: &GameState, local: &LocalState) -> Option<Option<String>> {
    let as_synced = st.last_synced_hash.as_deref() == Some(local.hash.as_str());
    (steams(game, st) && !as_synced).then(|| went_on_from(game, st, &local.hash))
}
