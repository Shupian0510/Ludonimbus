//! Running one sync of a game ([`sync`], [`sync_with`]): the game as it is
//! settled now ([`fresh`]), one sync at a time, what waits in the queue
//! first, then the decision ([`decide::decide`]) and what this device makes
//! of it. A sync nobody chose ([`Resolution::Auto`]) also goes by the game
//! and by who started it: [`backup_only`], [`upload_only`],
//! [`not_into_containers`], [`not_too_new`], [`not_into_missing`]; a newer
//! version one of them holds back is said as such ([`Outcome::Skipped`]),
//! never as nothing to do. Files that are missing here while the others are
//! in step with the line are written back, or said, the same way
//! ([`with_missing`]). A side the user picked is done only while what
//! they saw still holds ([`changed_since`]). While syncing is paused on
//! this device nothing reaches the cloud ([`paused`]). After playing comes
//! the bookkeeping. And [`check`]: the same decision, with nothing changed.

use super::carry::{local_here, may_have_moved, scope_of_platform, too_new, with_carried};
use super::gate::{is_gave_up, Gate, GaveUp, Phase};
use super::housekeeping::{best_effort_housekeeping, clean_if_due, ring, tell_base};
use super::incomplete::repair_marked;
use super::lock::{lock_game, settle_owed};
use super::publish::flush_while;
use super::queue::{listed, queued, stage_local, with_queue, Shot};
use super::savelines::tell_devices;
use super::session::{Question, Session};
use super::watched::{local_in, note_gone, note_gone_at_launch, note_gone_seen, runs, steam_brings, wait_for_note};
use super::withheld::{allowed, Withheld};
use super::{holding, log, must_wait, offered, summary_of, Ctx, Outcome, Resolution, Seen, Skip, Status, StatusReport};
use crate::cloud::decide::{self, Action, Local};
use crate::cloud::line::LineView;
use crate::cloud::saves::Place;
use crate::cloud::{self, line, packs, v2};
use crate::config::{self, GameEntry};
use crate::snapshot::{self, LocalState, SnapshotSummary, Trigger};
use crate::state::{self, GameState, Watched};
use crate::vv::Vv;
use anyhow::{bail, Result};
use chrono::Utc;

/// When the cloud is unreachable: after playing, keep the new saves in the
/// queue so they are uploaded later, when `may` allows it ([`queue_here`]). Before a
/// launch only a look whether they are there, unless the game has started without waiting
/// for that (`gate`).
fn offline(ctx: &Ctx, game: &GameEntry, trigger: Trigger, err: anyhow::Error, gate: &Gate, may: &dyn Fn() -> Result<()>) -> Result<Outcome> {
    let message = format!("{err:#}");
    log(format!("{}: offline ({message})", game.key));
    let _ = state::update_game(&game.key, |g| g.last_error = Some(message.clone()));
    if matches!(trigger, Trigger::PreLaunch) {
        if !gate.given_up() {
            note_gone_at_launch(game);
        }
        return Ok(Outcome::Offline { message });
    }
    queue_here(ctx, game, trigger, message, may)
}

/// While syncing is paused on this device ([`crate::pause`]): nothing goes
/// to the cloud or comes from it. Before launch the game starts without a
/// sync; after playing and in the background the saves changed here wait in
/// the queue, as when the cloud can't be reached, and go up once syncing
/// goes on. What the user asked for that needs the cloud is refused.
fn paused(ctx: &Ctx, game: &GameEntry, trigger: Trigger, gate: &Gate, may: &dyn Fn() -> Result<()>) -> Result<Outcome> {
    let message = crate::pause::Paused.to_string();
    match trigger {
        Trigger::PreLaunch => {
            if !gate.given_up() {
                note_gone_at_launch(game);
            }
            log(format!("{}: syncing is paused; starting without a sync", game.key));
            Ok(Outcome::Offline { message })
        }
        Trigger::AutoExit | Trigger::Passive => {
            log(format!("{}: syncing is paused; the saves wait in the queue", game.key));
            queue_here(ctx, game, trigger, message, may)
        }
        _ => Err(crate::pause::Paused.into()),
    }
}

/// Keep the saves here as a version in the queue, built on what this device
/// synced last, when they changed since; `message` says why it isn't
/// uploaded now. Not those of a version that converts them and has nothing
/// to compare them with yet ([`crate::converted::ready`]): the next sync that
/// reaches the cloud takes them. `may` is asked once they are scanned, and
/// nothing is queued when it fails: until then another program may have held
/// the state file, and large saves take a while to read.
fn queue_here(ctx: &Ctx, game: &GameEntry, trigger: Trigger, message: String, may: &dyn Fn() -> Result<()>) -> Result<Outcome> {
    let local = local_here(None, game, None, false)?;
    may()?;
    note_gone(game, &local, || is_closed(game, trigger));
    let st = state::game(&game.key);
    let at = st.base();
    if local.is_empty() || at.as_ref().is_some_and(|at| at.content_hash == local.hash) || !crate::converted::ready(game) {
        return Ok(Outcome::Offline { message });
    }
    // On no version, with these saves waiting beside the history already
    // (they went there for want of a base, or wait as the copy kept in a
    // conflict): not queued once more.
    if at.is_none() && queued(&game.key)?.iter().any(|(m, _)| m.is_side() && m.content_hash == local.hash) {
        return Ok(Outcome::Offline { message });
    }
    // Built on what this device synced last, and complete: what it would
    // share files with may be gone by the time this is uploaded.
    let place = match &st.line {
        Some(l) => Place { game: l.game.clone(), line: l.line.clone(), folders: l.folders.clone(), dirs: l.dirs.clone() },
        None => Place::of_key(&game.key),
    };
    let shot = Shot { trigger: Some(trigger), ..Shot::unread(game, &st, &local) };
    let manifest = stage_local(ctx, game, &place, &LineView::default(), &local, &shot)?;
    Ok(Outcome::Queued { id: manifest.id, reason: message })
}

/// Whether `game` isn't running in a sync with this trigger: one before or after playing
/// is for a game that hasn't started yet, or has just ended.
fn is_closed(game: &GameEntry, trigger: Trigger) -> bool {
    matches!(trigger, Trigger::PreLaunch | Trigger::AutoExit) || !runs(game)
}

/// Sync one game. `trigger` labels a snapshot uploaded by this call.
pub fn sync(ctx: &Ctx, game: &GameEntry, resolution: Resolution, trigger: Trigger) -> Result<Outcome> {
    sync_with(ctx, game, resolution, trigger, &Gate::default())
}

/// [`sync`], for a caller that may stop waiting for it ([`Gate`]). Another
/// sync of the game on this device is waited for first ([`lock_game`]),
/// and that wait can be given up too.
pub fn sync_with(ctx: &Ctx, game: &GameEntry, resolution: Resolution, trigger: Trigger, gate: &Gate) -> Result<Outcome> {
    run(ctx, game, resolution, trigger, gate, How::Whole)
}

/// [`sync_with`] once more before a launch, after the user chose between two
/// versions: there may be more to choose from. The game stays on its line for
/// this session, also when it was set to sync on another one ([`follow`]): what
/// is newest there may not be what the user has just chosen. It goes there
/// after playing.
pub fn sync_again(ctx: &Ctx, game: &GameEntry, gate: &Gate) -> Result<Outcome> {
    run(ctx, game, Resolution::Auto, Trigger::PreLaunch, gate, How::Stays)
}

/// A sync that writes nothing into the game's saves, which the user asked
/// for ("全部同步" in the app): saves changed here are uploaded; a newer
/// version of the line stays in the cloud, and the game shows that the
/// cloud has newer saves ([`check`]); saves that went another way than the
/// cloud's are a conflict the user settles. What to take is chosen after,
/// game by game. A game the settings don't allow this for any more by the
/// time it is its turn is left as it is ([`Withheld`], as the error).
pub fn upload(ctx: &Ctx, game: &GameEntry) -> Result<Outcome> {
    run(ctx, game, Resolution::Auto, Trigger::SyncNow, &Gate::default(), How::Uploads)
}

/// Whether Ludonimbus writes a newer version of the game's own line into
/// its saves without asking (docs/archive/plan-positioning.md, section 2): a game
/// started through Steam, by the launch wrapper before it starts (a game
/// added to Steam, a game Steam installed that Ludonimbus manages), or in
/// the background while it isn't running (one Ludonimbus manages without
/// the wrapper). Any other game only uploads by itself; it shows that the
/// cloud has newer saves, and the user takes them, unless the user turned
/// on online auto-sync for its line ([`super::auto`]). A game whose saves
/// Steam Cloud keeps is Steam's to bring up to date.
pub fn pulls_by_itself(game: &GameEntry) -> bool {
    game.auto_sync
        && (game.steam.as_ref().is_some_and(|s| s.enabled)
            || game.store.as_ref().is_some_and(|s| s.mode == config::StoreMode::Managed)
            || super::auto::on(game))
}

/// What a sync leaves out.
#[derive(Clone, Copy, PartialEq, Eq)]
enum How {
    /// Nothing.
    Whole,
    /// It writes nothing into the game's saves ([`upload`]).
    Uploads,
    /// It doesn't go to another line ([`sync_again`]).
    Stays,
}

fn run(ctx: &Ctx, game: &GameEntry, resolution: Resolution, trigger: Trigger, gate: &Gate, how: How) -> Result<Outcome> {
    let upload = how == How::Uploads;
    gate.set_phase(Phase::Checking);
    let result = gate.check().and_then(|_| {
        let _lock = lock_game(&game.key, gate)?;
        let mut outcome = sync_or_again(ctx, game, &resolution, trigger, gate, upload)?;
        // Another device set this version to sync on another line: that is
        // where it goes on, once nothing is left to settle on this one.
        let goes_on = resolution == Resolution::Auto && how != How::Stays && (!upload || allowed(ctx, &game.key).is_ok());
        if goes_on && follow(ctx, game, &outcome, trigger, gate) {
            match sync_or_again(ctx, game, &resolution, trigger, gate, upload) {
                // Held back since: what was done on the line it left stands.
                Err(e) if Withheld::of(&e).is_some() => log(format!("{}: not synced on the line it went to: {e:#}", game.key)),
                there => {
                    let there = there?;
                    // Who is on which line is said once it is there: a line only
                    // counts as followed from its first sync on.
                    if trigger != Trigger::PreLaunch {
                        tell_devices(ctx, ctx.cloud()?);
                    }
                    if !matches!(there, Outcome::UpToDate) {
                        outcome = there;
                    }
                }
            }
        }
        // A sync after playing that was owed is done by any sync that ends.
        if outcome.is_final() {
            settle_owed(&game.key);
        }
        Ok(outcome)
    });
    gate.set_phase(Phase::Done);
    match result {
        Err(e) if is_gave_up(&e) => {
            log(format!("{}: not waited for, stopped", game.key));
            Ok(Outcome::Offline { message: GaveUp.to_string() })
        }
        other => other,
    }
}

/// [`crate::versions::follow`]. What keeps it from going there (the cloud
/// can't be reached any more) doesn't concern the sync that is done: the
/// next one tries again.
fn follow(ctx: &Ctx, game: &GameEntry, done: &Outcome, trigger: Trigger, gate: &Gate) -> bool {
    if gate.given_up() {
        return false;
    }
    // The cards were read for something else a moment ago: what they say now.
    if let Some(cloud) = ctx.cloud().ok().filter(|c| c.library_at_hand()) {
        if let Err(e) = crate::versions::notice(cloud, game) {
            log(format!("{}: looking at the game's card failed: {e:#}", game.key));
        }
    }
    crate::versions::follow(ctx, game, done, trigger == Trigger::PreLaunch).unwrap_or_else(|e| {
        log(format!("{}: going to the line set for it failed: {e:#}", game.key));
        false
    })
}

/// The game as it is settled now. Which record it belongs to, which of its
/// lines it follows and through which folders it reads that line
/// ([`GameEntry::record`], [`GameEntry::line`], [`GameEntry::bind`]) may
/// have changed since `game` was read: by an
/// earlier sync in this process (the launch wrapper reads the game once,
/// before the first), or by another process. Scanning or writing saves with
/// what was true before would put one version's files into the line of
/// another, so everything that does either starts here. The configuration
/// on this device is what counts. So it does for whether Steam Cloud keeps
/// the saves of a game Steam installed ([`GameEntry::store`]): Steam Cloud
/// may have been found on again since ([`crate::steamcloud::recheck`]). And a
/// save folder each install names itself is the one this install has now
/// ([`crate::join::at_its_folder`]).
pub(crate) fn fresh(ctx: &Ctx, game: &GameEntry) -> GameEntry {
    let now = config::load().ok().and_then(|c| c.game(&game.key).cloned());
    let Some(now) = now else { return game.clone() };
    let game = crate::join::at_its_folder(GameEntry {
        record: now.record,
        line: now.line,
        bind: now.bind,
        folders_here: now.folders_here,
        declined: now.declined,
        store: now.store,
        ..game.clone()
    });
    if let Ok(cloud) = ctx.cloud() {
        cloud.know(&game);
        cloud.follow(&game.key, &cloud::wanted_line(&ctx.cfg, &game, Some(&state::game(&game.key))));
    }
    game
}

/// [`sync_locked`]; for 「全部同步」 a second time, from the start, when a
/// save changed after it was scanned and before it was packed. The cloud may
/// be asked a few things in between, so that takes no more than bad timing,
/// and it is what the user would do by pressing again: the second time goes
/// by the saves as they are then, and asks the settings at every step as the
/// first did.
fn sync_or_again(ctx: &Ctx, game: &GameEntry, resolution: &Resolution, trigger: Trigger, gate: &Gate, upload: bool) -> Result<Outcome> {
    let go = || sync_locked(ctx, game, resolution.clone(), trigger, gate, upload);
    match go() {
        Err(e) if upload && packs::save_changed(&e) => {
            log(format!("{}: {e:#}; starting over", game.key));
            go()
        }
        done => done,
    }
}

fn sync_locked(ctx: &Ctx, game: &GameEntry, resolution: Resolution, trigger: Trigger, gate: &Gate, upload: bool) -> Result<Outcome> {
    // 「全部同步」 asks again before each step that sends saves or queues them.
    let still = || -> Result<()> {
        if upload {
            allowed(ctx, &game.key)?;
        }
        Ok(())
    };
    let wait = |game: &GameEntry, e: anyhow::Error| {
        still()?;
        offline(ctx, game, trigger, e, gate, &still)
    };
    still()?;
    // A game Steam installed is managed only while Steam Cloud stays off.
    let game = &crate::steamcloud::rechecked(&ctx.cfg, fresh(ctx, game));
    wait_for_note(game);
    if crate::pause::is_paused() {
        return match ctx.cloud() {
            Err(e) if cloud::is_not_configured(&e) => Ok(Outcome::NoCloud),
            _ => paused(ctx, game, trigger, gate, &still),
        };
    }
    let cloud = match ctx.cloud() {
        Ok(c) => c,
        Err(e) if cloud::is_not_configured(&e) => return Ok(Outcome::NoCloud),
        Err(e) => return wait(game, e),
    };
    // A game new to this device may share another version's line. Settled
    // before anything is scanned.
    let joined = crate::join::auto(&ctx.cfg, cloud, game);
    let game = joined.as_ref().unwrap_or(game);
    let launching = trigger == Trigger::PreLaunch;
    let line = match cloud.open(&game.key) {
        Ok(l) => l,
        Err(e) if cloud::is_unavailable(&e) => return wait(game, e),
        Err(e) => return Err(e),
    };
    // Saves here, first sync here: the line's folders this device keeps
    // elsewhere are settled before anything is scanned and compared.
    let placed = crate::placement::first_look(cloud, game, &line, true);
    let game = placed.as_ref().unwrap_or(game);
    // The line's saves may be in another install's folder than they were.
    let moved = crate::join::follow_folder(cloud, game, &line, true)?;
    let game = moved.as_ref().unwrap_or(game);
    let mut s = Session::over(ctx, cloud, game, line)?;
    s.gate = gate.clone();
    // Given up while the line was read: nothing more happens.
    gate.check()?;
    // What waits from earlier comes first: the decision below has to see it, and
    // only what is in the cloud can be asked about or be brought back. Before
    // playing it waits on when the cloud really needs upgrading first.
    let waits = !listed(&game.key).is_empty();
    if !(launching && waits && cloud.still_has_to_be_upgraded().unwrap_or(false)) {
        if waits {
            gate.set_phase(Phase::Uploading);
        }
        if let Err(e) = flush_while(cloud, &mut s.line, Some(game), None, &still) {
            if must_wait(&e) {
                return wait(game, e);
            }
            return Err(e);
        }
        gate.check()?;
        gate.set_phase(Phase::Checking);
    }
    // Nowhere to put the line's saves here: the game page asks where.
    if let Some(e) = crate::placement::nowhere(cloud, game, &s.line) {
        return Err(e);
    }
    // The save folder of this install isn't there, or there are several:
    // nothing here to compare with the line, and nowhere to write it. What
    // the user asked for says so; a game about to start makes the folder.
    if let Err(e) = crate::join::folder_ready(game) {
        let asked = resolution != Resolution::Auto || (trigger == Trigger::SyncNow && !upload);
        if asked || !crate::join::not_started(game) {
            return Err(e);
        }
        log(format!("{}: the game hasn't made its save folder here yet; nothing to sync", game.key));
        return Ok(Outcome::NothingToSave);
    }
    let last_session = state::game(&game.key).watched;
    let mut local = s.local()?;
    note_gone(game, &local, || is_closed(game, trigger));
    // A version of the line that misses a pack, which this device can make
    // whole: after playing, before deciding, so it counts again.
    if !launching {
        still()?;
        if let Err(e) = repair_marked(cloud, &mut s.line, &local) {
            if must_wait(&e) {
                return wait(game, e);
            }
            log(format!("{}: putting back what a version misses failed: {e:#}", game.key));
        }
        gate.check()?;
    }
    let st = state::game(&game.key);
    let before = st.last_synced_id.clone();
    let local_size = local.total_size;
    // What another version of the game left on the line doesn't count, and
    // an install of another version has nothing to do with it.
    let brings = steam_brings(cloud, &s.line);
    let look = crate::otherversion::look(
        &ctx.cfg,
        cloud,
        game,
        &s.line.place,
        with_queue(&s.line.view, &s.line.place, &game.key, Some(game), ctx.device().0, &brings)?,
        &local,
    );
    if let Some(why) = look.wrong {
        bail!(why);
    }
    let (seen, others) = (look.view, look.over);
    // An upload goes over it, so the line has one newest version again.
    let over = |mut bases: Vec<Vv>| {
        bases.extend(others.iter().cloned());
        bases
    };
    let mut loc = local_in(game, &local, &st, &seen, &brings);
    let mut action = holding(decide::decide(&loc, &seen), &loc, &seen);
    // The cloud's version a question would be about, as the page shows it.
    let about = offered(game.backup_only(), &action, &seen, &loc, ctx.device().0);
    // A side the user picked, from what they saw: only while that holds.
    if let Some(shown) = resolution.seen() {
        if let Some(changed) = changed_since(shown, matches!(resolution, Resolution::UseCloud(_)), &action, &seen, about.as_deref(), &local) {
            log(format!("{}: the choice was made for {} and saves {}; it is not so any more, nothing written", game.key, shown.cloud, shown.local));
            return Ok(changed);
        }
    }
    // The one a side picked without saying which is taken against: that too,
    // unless it is what is here, as a game that Steam Cloud keeps may show.
    let here = |id: &String| local.unseen.is_empty() && seen.get(id).is_some_and(|s| s.content_hash == local.hash);
    let unbound = about.clone().filter(|id| !here(id)).or_else(|| offered(false, &action, &seen, &loc, ctx.device().0));
    // 「用本机的」 where the files missing here are what differs, and what the
    // user was shown: the saves here are all there are then. With changes
    // here too the question was about those, and what is missing goes along.
    if matches!(resolution, Resolution::UseLocal(_)) && !local.unseen.is_empty() && missing_is_shown(status_of(game, &action, &loc, &seen)) {
        log(format!("{}: {} file(s) missing here were given up for the saves that are here", game.key, local.unseen.len()));
        local = local.all_there_is();
        loc = local_in(game, &local, &st, &seen, &brings);
        action = holding(decide::decide(&loc, &seen), &loc, &seen);
    }
    // A sync nobody chose writes a newer version only where the game
    // allows it by itself; the first rule that holds it back is the reason.
    let mut skipped: Option<(Skip, String)> = None;
    if resolution == Resolution::Auto {
        let pull = |a: &Action| match a {
            Action::Pull { id } => Some(id.clone()),
            // None of the newest ones is what is here.
            Action::Conflict { candidates, .. } if !candidates.iter().any(|id| seen.get(id).is_some_and(|s| s.content_hash == local.hash)) => {
                candidates.last().cloned()
            }
            _ => None,
        };
        let mut hold = |action: Action, why: Skip, rule: &dyn Fn(Action) -> Action| {
            let target = pull(&action);
            let after = rule(action);
            if let (Some(id), Action::Nothing) = (target, &after) {
                skipped.get_or_insert((why, id));
            }
            after
        };
        if missing_here(&local, &st) && !matches!(trigger, Trigger::PreLaunch | Trigger::SyncNow) {
            action = hold(action, Skip::SavesMissing, &|a| not_into_missing(&game.key, a));
        }
        if game.backup_only() {
            action = hold(action, Skip::SteamCloud, &|a| backup_only(game, a, &loc, &seen));
        }
        if upload || only_uploads(game, trigger) {
            action = hold(action, Skip::NotByItself, &|a| upload_only(&game.key, a));
        }
        if crate::bind::has_wgs(&game.bind) {
            action = hold(action, Skip::XboxContainers, &|a| not_into_containers(&game.key, a));
        }
        let version = pull(&action).and_then(|id| seen.get(&id)).and_then(|e| e.game_version.clone()).unwrap_or_default();
        action = hold(action, Skip::TooNew { version }, &|a| not_too_new(game, a, &seen, &local));
    }
    // Asked while this device still is at the version the files are missing
    // from.
    let missing_stay = resolution == Resolution::Auto && (stay_missing(game, trigger, upload) || may_have_moved(game, &local));

    // A line may need requests of its own before a version can go up: the
    // game's card in the cloud, or the whole cloud brought up to date. Here
    // they come before the settings are asked for the last time, the second
    // try after a failed one too, so that only the packing is left to do
    // between that and the upload. A save that changes meanwhile can't be
    // packed as it was scanned ([`sync_or_again`]).
    if upload && matches!(action, Action::Push { .. }) {
        s.prepare(&still)?;
    }
    still()?;
    let outcome = match (action, &resolution) {
        (Action::Nothing, _) => match skipped.and_then(|(why, id)| summary_of(&seen, &id).map(|cloud| (why, cloud))) {
            Some((why, cloud)) => Outcome::Skipped { why, cloud },
            None if local.is_empty() => Outcome::NothingToSave,
            None => Outcome::UpToDate,
        },
        (Action::Adopt { id }, _) => {
            if let Some(head) = seen.get(&id) {
                s.adopt(&local, head, &seen)?;
            }
            Outcome::UpToDate
        }
        (_, Resolution::UseCloud(shown)) => {
            let target = match shown {
                // Checked above: still the version the comparison is about.
                Some(shown) => Some(shown.cloud.clone()),
                // Unbound: what the comparison is about now. Not the version
                // the conflict noted: the saves here may have gone on since.
                None => unbound,
            };
            let Some(target) = target else {
                bail!(crate::tr!("云端还没有这个游戏的存档", "The cloud has no saves of this game yet"));
            };
            let pulled = s.pull(&local, &target)?;
            s.settle_on(&target, &loc, &seen, &others, launching)?;
            pulled
        }
        (_, Resolution::UseLocal(shown)) => {
            if local.is_empty() {
                bail!(crate::tr!("本地没有存档，不能以本地为准", "There are no local saves to keep"));
            }
            let shown = shown.as_ref().map(|s| s.cloud.clone()).or(unbound).unwrap_or_default();
            let Action::Push { bases, parent, knows } = decide::over(&loc, &seen, &shown) else { return Ok(Outcome::NothingToSave) };
            let comment = crate::tr!("冲突时选择保留本地存档", "Kept this PC's saves in a conflict");
            let local = s.over_shown(local.clone())?;
            s.push(&local, Shot { bases: over(bases), knows, parent, trigger: Some(Trigger::SyncNow), comment, ..Shot::default() }, launching)?
        }
        (Action::Pull { id }, Resolution::Auto) => s.pull_or_hold(&local, &id, &loc)?,
        (Action::Push { bases, parent, knows }, Resolution::Auto) => {
            s.push(&local, Shot { bases: over(bases), knows, parent, trigger: Some(trigger), ..Shot::default() }, launching)?
        }
        (Action::Conflict { candidates, local_is_candidate }, Resolution::Auto) => {
            let older_app = decide::older_app(&loc, &seen, ctx.device());
            let who_changed = decide::who_changed(&loc, &seen, ctx.device().0, about.as_deref().unwrap_or_default());
            s.conflict(&local, Question { about, candidates, local_is_candidate, older_app, who_changed }, trigger)?
        }
    };
    // Without this note the next answer goes by the clocks ([`Session::over_shown`]).
    let moved = matches!(outcome, Outcome::Uploaded { .. } | Outcome::Queued { .. } | Outcome::Pulled { .. });
    if moved && resolution != Resolution::Auto && seen.is_forked() {
        let mut answered = Vv::new();
        seen.head_entries().for_each(|h| answered.join(&h.vv));
        let _ = state::update_game(&game.key, |g| g.answered = answered);
    }
    let outcome = match local.unseen.is_empty() || matches!(resolution, Resolution::UseLocal(_)) {
        true => outcome,
        false => with_missing(&mut s, game, &local, outcome, missing_stay, &resolution, trigger)?,
    };
    let read = (!matches!(outcome, Outcome::Pulled { .. })).then_some(&local);
    note_in_step(&game.key, last_session, read);
    // The version this device builds on changed: for a large save the other
    // devices are told now, not hours later. After playing, an upload is
    // told at once whatever its size: the other devices' background looks at
    // this device's record to notice news (`auto::Doorbell`).
    if !gate.given_up() {
        if !launching && matches!(outcome, Outcome::Uploaded { .. }) {
            ring(ctx, cloud);
        } else {
            tell_base(ctx, cloud, &game.key, before.as_deref(), &s.line.view, local_size);
        }
    }
    // Keep launching fast: bookkeeping happens after playing, not before.
    // And after the saves: what this device tells the others about itself
    // (which version it is at) is then true, and a cloud nobody has used
    // yet gets its layout before anything else is written to it.
    if !launching {
        gate.set_phase(Phase::Uploading);
        best_effort_housekeeping(ctx, cloud, game);
        // An index that didn't cover the line is written again for the next
        // device (an upload has done that already).
        if s.line.view.needs_index && !matches!(outcome, Outcome::Uploaded { .. }) && cloud.access().is_ok_and(|a| a == v2::Access::ReadWrite) {
            let _ = line::write_index(cloud.files(), s.line.place.dir(), &s.line.cache, cloud.device_id());
        }
        // After a session some of which was uploaded while it was played,
        // also when its last save was: the ones in between are let go.
        if matches!(outcome, Outcome::Uploaded { .. }) || (st.made_playing && matches!(outcome, Outcome::UpToDate)) {
            clean_if_due(ctx, cloud, &game.key);
        }
        if let Err(e) = cloud.look_again(&game.key) {
            log(format!("{}: looking at the game's record failed: {e:#}", game.key));
        }
    }
    Ok(outcome)
}

/// What was seen of a session that is over says nothing more once what it left is in
/// the cloud, or gone from here: it may still come back (Steam Cloud, a memory card).
/// `last_session`: what was noted before the saves here were read, as `local` (`None`:
/// they are what was just synced).
fn note_in_step(key: &str, last_session: Option<Watched>, local: Option<&LocalState>) {
    let Some(last_session) = last_session.filter(|w| w.after.is_some()) else { return };
    let is_at = |at: decide::Base| local.is_none_or(|local| local.unseen.is_empty() && at.content_hash == local.hash);
    let is_done = |g: &GameState| g.watched.as_ref() == Some(&last_session) && g.pending.is_empty() && g.base().is_some_and(is_at);
    if !is_done(&state::game(key)) {
        return;
    }
    let noted = state::update_game(key, |g| {
        if is_done(g) {
            g.watched = None;
        }
    });
    if let Err(e) = noted {
        log(format!("{key}: can't note that the last session is done with: {e:#}"));
    }
}

/// Whether a side the user picked was picked from what is still so
/// ([`Seen`]): the saves here are the ones compared, and the cloud's
/// version they were shown is still the one the comparison is about (`now`,
/// from [`offered`]), so taking it buries no newer progress they didn't see
/// and keeping the saves here goes over nothing they didn't see either. When
/// not, what the user is asked about next ([`Outcome::Changed`]); nothing
/// is written. Taking the cloud's version when the saves here already are
/// exactly it is not turned back: nothing is to be written.
fn changed_since(shown: &Seen, taking_cloud: bool, action: &Action, view: &LineView, now: Option<&str>, local: &LocalState) -> Option<Outcome> {
    if taking_cloud && matches!(action, Action::Nothing | Action::Adopt { .. }) && view.get(&shown.cloud).is_some_and(|e| e.content_hash == local.hash) {
        return None;
    }
    let local_changed = local.hash != shown.local;
    if !local_changed && now == Some(shown.cloud.as_str()) {
        return None;
    }
    Some(Outcome::Changed { cloud: now.and_then(|id| summary_of(view, id)), local: local_changed })
}

/// Saves of the game are gone from this device: the scan finds none, while
/// this device synced a version of it before (only versions with files are
/// ever synced, so that one had some), or a folder that some of them belong
/// in isn't there or can't be read ([`LocalState::unseen`]). They were
/// deleted, or they are on a drive that isn't there now (a Steam Deck's SD
/// card). Nothing empty is ever uploaded ([`decide::settle`] has nothing to
/// push without saves), and a version made of the saves that are left takes
/// the others along unchanged; the game shows [`Status::SavesMissing`] and
/// the user takes them back (「取回」).
pub(super) fn missing_here(local: &LocalState, st: &state::GameState) -> bool {
    st.last_synced_id.is_some() && (local.is_empty() || !local.unseen.is_empty())
}

/// Whether a sync that nobody chose leaves the files missing here
/// ([`LocalState::unseen`]) to the user, for what holds back a newer version
/// too: nothing is written after playing or in the background
/// ([`not_into_missing`]), nor by 「全部同步」 ([`upload`]), nor into saves
/// Steam Cloud keeps or into the Xbox app's containers.
fn stay_missing(game: &GameEntry, trigger: Trigger, upload: bool) -> bool {
    !matches!(trigger, Trigger::PreLaunch | Trigger::SyncNow) || upload || game.backup_only() || crate::bind::has_wgs(&game.bind)
}

/// What a sync does about the files missing here ([`LocalState::unseen`])
/// once the other saves are as the line has them (`done`).
///
/// - They are written back ([`Session::bring_back`]) when the user takes the
///   cloud's saves, and where a newer version would be written too, unless
///   they `stay` ([`stay_missing`], [`may_have_moved`]).
/// - Otherwise the sync says that they are missing, as it does when all are
///   ([`Skip::SavesMissing`]). So it does when they can't be written back
///   (their drive isn't there), which keeps no game from starting.
/// - When the user takes the cloud's saves and none can be written back, the
///   version is written whole: that says what is in the way, or that the
///   files have no place here any more ([`state::LeftOut`]).
///
/// A version that was just uploaded took them along unchanged, and is what
/// the sync says it did.
fn with_missing(
    s: &mut Session,
    game: &GameEntry,
    local: &LocalState,
    done: Outcome,
    stay: bool,
    resolution: &Resolution,
    trigger: Trigger,
) -> Result<Outcome> {
    let uploaded = match done {
        Outcome::UpToDate => false,
        Outcome::Uploaded { .. } => true,
        other => return Ok(other),
    };
    let key = &game.key;
    let Some(at) = state::game(key).last_synced_id.and_then(|id| summary_of(&s.line.view, &id)) else { return Ok(done) };
    let chosen = matches!(resolution, Resolution::UseCloud(_));
    let back = if stay { Ok(0) } else { s.bring_back(local) };
    match back {
        Ok(n) if n > 0 && !uploaded => return Ok(Outcome::Pulled { id: at.id, device: at.device_name, created_at: at.created_at }),
        Ok(0) if chosen && !uploaded => return s.pull(local, &at.id),
        Ok(0) => log(format!("{key}: {} file(s) of {} are missing here and stay so; the cloud has them", local.unseen.len(), at.id)),
        Ok(_) => {}
        Err(e) if !uploaded && (chosen || trigger == Trigger::SyncNow || is_gave_up(&e)) => return Err(e),
        Err(e) => log(format!("{key}: writing back what is missing here failed: {e:#}")),
    }
    Ok(if uploaded { done } else { Outcome::Skipped { why: Skip::SavesMissing, cloud: at } })
}

/// What a sync that nobody chose does when saves here are gone
/// ([`missing_here`]): nothing is written into the game's folder by itself
/// after playing or in the background, whoever keeps the game up to date.
/// The user takes them back (a sync they start does), and a game started
/// through Steam gets them before it starts, as it gets any newer version
/// (the launch wrapper's sync before launch).
fn not_into_missing(key: &str, action: Action) -> Action {
    match action {
        Action::Pull { id } => {
            log(format!("{key}: saves here are gone; {id} is written here only when the user takes it or the game starts through Steam"));
            Action::Nothing
        }
        other => other,
    }
}

/// What a sync that nobody chose for does with a game whose saves Steam
/// Cloud keeps ([`GameEntry::backup_only`], docs/archive/plan-v2.md, section 8.2):
/// Steam decides which saves are current, Ludonimbus keeps their history,
/// and writes nothing into the game's saves by itself.
///
/// - A newer version in the cloud is left there: Steam Cloud brings that
///   progress, and once the saves here are the same, [`Action::Adopt`]
///   marks them synced.
/// - Saves here that nobody can show to go on from the newest version are
///   uploaded as one more newest version beside it, without a question
///   ([`steam_decided`]).
///
/// What the user asks for (a version from the cloud, a restore) still is
/// done: that is not decided here.
pub(super) fn backup_only(game: &GameEntry, action: Action, local: &Local, view: &LineView) -> Action {
    match action {
        Action::Pull { id } => {
            log(format!("{}: {id} in the cloud is newer; Steam Cloud keeps this game's saves, so nothing is written", game.key));
            Action::Nothing
        }
        Action::Conflict { .. } => steam_decided(game, local, view),
        other => other,
    }
}

/// Where saves go that Steam Cloud keeps and that nobody can show to go on
/// from the line's newest version: beside it, as one more newest version
/// ([`decide::beside`]). Steam Cloud decided that they are current *here*;
/// that they hold what the other devices made nobody said (#367), nor does
/// Steam Cloud know the progress of another version of the game
/// ([`crate::versions`]). A device Ludonimbus syncs then asks.
pub(super) fn steam_decided(game: &GameEntry, local: &Local, view: &LineView) -> Action {
    let action = decide::beside(local, &view.usable());
    if matches!(action, Action::Push { .. }) {
        log(format!("{}: these saves don't show that they go on from the cloud's newest; Steam Cloud keeps them, so they go up beside it", game.key));
    }
    action
}

/// Whether a sync only uploads ([`upload_only`]): one in the background
/// ([`Trigger::Passive`]: the tray app after a game that ran outside the
/// launch wrapper, after a wrapper that was terminated, a sync after
/// playing it was owed), unless the game is one the background keeps up
/// to date itself, a Steam game Ludonimbus manages without the wrapper
/// (docs/archive/plan-v2.md, section 8.3). The launch wrapper's syncs before and
/// after playing, and what the user starts ("立即同步", a sync from the
/// Steam plugin), still take a newer version of the line: that is 「取回」.
fn only_uploads(game: &GameEntry, trigger: Trigger) -> bool {
    // Kept up in the background: a game Ludonimbus manages without the
    // wrapper, and one whose line has online auto-sync on.
    let kept_up = game.store.as_ref().is_some_and(|s| s.mode == config::StoreMode::Managed && !s.wrapper) || super::auto::on(game);
    trigger == Trigger::Passive && !kept_up
}

/// What a sync nobody chose does for a game that wasn't started through
/// Steam (docs/archive/plan-positioning.md, section 2): uploading only adds a
/// version to the cloud and is always done; writing into the game's saves
/// overwrites something, so it isn't done by itself ([`only_uploads`]).
///
/// - A newer version of the line is left in the cloud; the game shows that
///   the cloud has newer saves ([`check`]), the app tells the user, and the
///   user takes it (「取回」).
/// - Saves here that went another way than the cloud's are a conflict the
///   user settles, as ever: nothing is written for that either.
fn upload_only(key: &str, action: Action) -> Action {
    match action {
        Action::Pull { id } => {
            log(format!("{key}: {id} in the cloud is newer; it is written here when the user takes it"));
            Action::Nothing
        }
        other => other,
    }
}

/// What a sync that nobody chose for does with a version that keeps its
/// saves in the Xbox app's containers ([`crate::bind::Codec::Wgs`],
/// docs/archive/plan-v2.md, section 6): writing into them is experimental (the Xbox
/// app's own cloud sync may put its saves back), so it never happens by
/// itself.
///
/// - A newer version in the cloud is left there; the game shows that the
///   cloud has newer saves ([`check`]), and the user makes it current.
/// - Everything else as for any game: an upload goes ahead, and saves here
///   that went another way than the cloud's are a conflict the user settles.
///
/// What the user asks for (a version from the cloud, a restore, another
/// line's save) is written; that is not decided here.
fn not_into_containers(key: &str, action: Action) -> Action {
    match action {
        Action::Pull { id } => {
            log(format!("{key}: {id} in the cloud is newer; it goes into the Xbox app's containers only when the user says so"));
            Action::Nothing
        }
        other => other,
    }
}

/// What a sync nobody chose ([`Resolution::Auto`]) does with a version
/// written on another platform by a newer game than the one that wrote the
/// saves here, when the game's rule says an older game can't load it
/// ([`too_new`]): it is left in the cloud, as [`not_into_containers`] leaves
/// what would go into the Xbox app's containers. Nothing is written, the
/// game shows that the cloud has newer saves ([`check`]), and the user can
/// still make it current; the app says first that this game may not load
/// it. Versions whose game versions aren't known are pulled as ever.
fn not_too_new(game: &GameEntry, action: Action, view: &LineView, local: &LocalState) -> Action {
    let Action::Pull { id } = &action else { return action };
    let Some(target) = view.get(id) else { return action };
    let Some(rule) = crate::crosssaves::rule_for(game).filter(|r| r.newer_only) else { return action };
    if target.game_version.is_none() || scope_of_platform(&target.platform).is_none_or(|s| s == crate::savelib::save_scope(game)) {
        return action;
    }
    let here = crate::crosssaves::local_version(game, &local.files, &local.roots);
    if !crate::crosssaves::too_new(rule, target.game_version.as_deref(), here.as_deref()) {
        return action;
    }
    log(format!(
        "{}: {id} in the cloud was saved by {} {}, newer than the saves here ({}); taken only when the user says so",
        game.key,
        target.platform,
        target.game_version.as_deref().unwrap_or_default(),
        here.as_deref().unwrap_or_default()
    ));
    Action::Nothing
}

/// Compare local and cloud without changing anything. Only that saves are gone here is
/// noted ([`note_gone_seen`]), as nobody can tell once there are others.
pub fn check(ctx: &Ctx, game: &GameEntry) -> StatusReport {
    let st = state::game(&game.key);
    let mut report = StatusReport {
        status: Status::Error,
        message: None,
        local_files: 0,
        local_size: 0,
        local_hash: None,
        local_at: None,
        head: None,
        snapshot_count: 0,
        last_synced_id: st.last_synced_id.clone(),
        last_sync_at: st.last_sync_at,
        pending: st.pending.len(),
        checked_at: Utc::now(),
        older_app: None,
        who_changed: None,
        too_new: None,
        incomplete: false,
        missing: Vec::new(),
    };
    if let Some(e) = crate::join::several_folders(game) {
        report.message = Some(format!("{e:#}"));
        return report;
    }
    let local = match snapshot::local_state(game) {
        Ok(l) => l,
        Err(e) => {
            report.message = Some(format!("{e:#}"));
            return report;
        }
    };
    report.local_files = local.files.len();
    report.local_size = local.total_size;
    report.local_hash = Some(local.hash.clone());
    report.local_at = local.modified();
    // The same while the cloud isn't there to ask.
    let look_alone = |game: &GameEntry, local: &LocalState| {
        if let Ok(local) = with_carried(None, game, None, false, local.clone()) {
            note_gone_seen(game, &local);
        }
    };

    let cloud = match ctx.cloud() {
        Ok(c) => c,
        Err(e) if cloud::is_not_configured(&e) => {
            report.status = Status::NoCloud;
            return report;
        }
        Err(e) => {
            look_alone(game, &local);
            report.status = Status::Offline;
            report.message = Some(format!("{e:#}"));
            return report;
        }
    };
    let opened = cloud.open(&game.key).and_then(|l| {
        let brings = steam_brings(cloud, &l);
        let view = with_queue(&l.view, &l.place, &game.key, Some(game), ctx.device().0, &brings)?;
        Ok((view, l))
    });
    let (line, view) = match opened {
        Ok((view, l)) => (l, view),
        Err(e) => {
            look_alone(game, &local);
            report.status = if cloud::is_unavailable(&e) { Status::Offline } else { Status::Error };
            report.message = Some(format!("{e:#}"));
            return report;
        }
    };
    // Saves here that are the line's in other folders, as the first sync
    // will find them (nothing is noted by a check): compared as the same.
    // Not looked for when they are the line's newest as they are.
    let same = line.view.usable().head_entries().last().is_none_or(|h| h.content_hash == local.hash);
    let placed = match if same || local.files.is_empty() { None } else { crate::placement::first_look(cloud, game, &line, false) } {
        Some(g) => Some(g),
        None => match crate::join::follow_folder(cloud, game, &line, false) {
            Ok(moved) => moved,
            Err(e) => {
                report.message = Some(format!("{e:#}"));
                return report;
            }
        },
    };
    let (game, local) = match placed.as_ref().map(|g| (g, snapshot::local_state(g))) {
        Some((g, Ok(l))) => {
            report.local_files = l.files.len();
            report.local_size = l.total_size;
            report.local_at = l.modified();
            (g, l)
        }
        _ => (game, local),
    };
    // The files of the line that go with the saves here without being here.
    // Nothing is fetched for a check, except once what saves in another
    // format are compared with.
    let local = match with_carried(Some(cloud), game, Some((&line.place, &line.view)), false, local) {
        Ok(l) => l,
        Err(e) => {
            report.status = if cloud::is_unavailable(&e) { Status::Offline } else { Status::Error };
            report.message = Some(format!("{e:#}"));
            return report;
        }
    };
    report.local_files = local.files.len();
    report.local_size = local.total_size;
    report.local_hash = Some(local.hash.clone());
    report.missing = snapshot::missing_folders(game, &local).iter().map(|p| p.display().to_string()).collect();
    report.snapshot_count = view.snapshots.len();
    note_gone_seen(game, &local);
    let st = state::game(&game.key);
    // As a sync sees the line: without what another version left on it.
    let look = crate::otherversion::look(&ctx.cfg, cloud, game, &line.place, view, &local);
    if look.wrong.is_some() {
        report.message = look.wrong;
        return report;
    }
    let view = look.view;
    report.incomplete = view.newest_is_incomplete();
    let loc = local_in(game, &local, &st, &view, &steam_brings(cloud, &line));
    let action = holding(decide::decide(&loc, &view), &loc, &view);
    // The version the comparison is about: what the app shows as the
    // cloud's side and a choice made from it carries. Without a usable
    // one, the line's newest.
    report.head = offered(game.backup_only(), &action, &view, &loc, ctx.device().0)
        .and_then(|id| summary_of(&view, &id))
        .or_else(|| view.heads.last().and_then(|&i| view.snapshots.get(i)).map(|s| SnapshotSummary::of(s, true)));
    if let Some(head) = &report.head {
        // Only read when the rule says an older game can't load a newer save.
        let here = crate::crosssaves::rule_for(game).filter(|r| r.newer_only).and_then(|_| crate::crosssaves::local_version(game, &local.files, &local.roots));
        if too_new(game, here.as_deref(), &head.platform, head.game_version.as_deref()) {
            report.too_new = head.game_version.clone();
        }
    }
    report.status = status_of(game, &action, &loc, &view);
    if report.status == Status::Conflict {
        report.older_app = decide::older_app(&loc, &view, ctx.device());
        report.who_changed = Some(decide::who_changed(&loc, &view, ctx.device().0, report.head.as_ref().map_or("", |h| &h.id)));
    }
    if missing_is_shown(report.status) && missing_here(&local, &st) {
        report.status = Status::SavesMissing;
    }
    report
}

/// How the page shows the saves of `game` ([`Local`]) against the line,
/// `action` being what [`decide::decide`] said.
fn status_of(game: &GameEntry, action: &Action, local: &Local, view: &LineView) -> Status {
    match game.backup_only() {
        true => decide::Status::of_steams(action, local, view),
        false => decide::Status::of(action, local, view),
    }
    .into()
}

/// Whether the page shows that saves are missing here, where some are
/// ([`Status::SavesMissing`]), instead of `status`: changes here are uploaded
/// first, and a conflict is settled first.
fn missing_is_shown(status: Status) -> bool {
    matches!(status, Status::CanRestore | Status::CloudNewer | Status::Synced)
}

#[cfg(test)]
mod tests {
    use super::super::{note_synced, play_without, savelines};
    use super::*;
    use crate::cloud::known::Known;
    use crate::cloud::lineage;

    fn session(before: &str, after: Option<&str>) -> Watched {
        Watched { since: Utc::now(), before: Some(before.into()), missing: Vec::new(), after: after.map(Into::into), slept: false }
    }

    /// What was seen of a session that is over is done with once everything here is in
    /// the cloud: nothing waits, nothing is missing, and the saves are those of the
    /// version this device is at.
    #[test]
    fn a_session_that_is_over_is_done_with_once_in_step() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = crate::paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", tmp.path());
        let (over, goes_on) = (session("a1", Some("a2")), session("a1", None));
        let st = GameState { last_synced_id: Some("a2".into()), last_synced_hash: Some("a2".into()), watched: Some(over.clone()), ..GameState::default() };
        // `seen` is what was noted as the saves were read.
        let done = |st: &GameState, seen: &Watched, local: Option<&LocalState>| {
            state::update_game("g", |g| *g = st.clone()).unwrap();
            note_in_step("g", Some(seen.clone()), local);
            state::game("g").watched.is_none()
        };
        let here = |hash: &str| LocalState { hash: hash.into(), ..LocalState::default() };
        assert!(done(&st, &over, Some(&here("a2"))) && done(&st, &over, None));
        assert!(!done(&st, &over, Some(&here("played since"))));
        assert!(!done(&st, &over, Some(&LocalState { unseen: vec!["saves/slot2".into()], ..here("a2") })));
        assert!(!done(&GameState { pending: vec!["a2".into()], ..st.clone() }, &over, Some(&here("a2"))));
        assert!(!done(&GameState { last_synced_id: None, ..st.clone() }, &over, Some(&here("a2"))));
        // One that goes on, and one that began since the saves were read.
        for (seen, now) in [(&goes_on, &goes_on), (&over, &goes_on)] {
            assert!(!done(&GameState { watched: Some(now.clone()), ..st.clone() }, seen, Some(&here("a2"))));
        }
    }

    /// A game that goes to another save line or folder has synced nothing there:
    /// nothing stays of what was noted. One that the user begins anew has synced what it has: only the saves here don't go
    /// on from that.
    #[test]
    fn what_stays_of_a_game_that_starts_over_or_begins_anew() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = crate::paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", tmp.path());
        let mut knows = Known::default();
        knows.add("b", 1, 1);
        let at = decide::Base { id: "b1".into(), vv: Vv::next([], "b", 0), content_hash: "b1".into(), by: "b".into(), knows };
        let noted = || {
            let g = serde_json::to_value(state::game("g")).unwrap();
            let of_that = |(name, value): (&String, &serde_json::Value)| {
                ((name.starts_with("lastSync") || ["watched", "wasSteams", "leftAt", "answered"].contains(&name.as_str())) && !value.is_null())
                    .then(|| name.clone())
            };
            g.as_object().unwrap().iter().filter_map(of_that).collect::<Vec<String>>()
        };
        for (starts_over, stays) in [(savelines::start_over as fn(&str) -> Result<()>, 0), (play_without, 8)] {
            state::update_game("g", |g| {
                note_synced(g, &at, "B", "a", &[]);
                g.watched = Some(session("b1", None));
                g.was_steams = true;
                g.left_at = Some(lineage::LeftAt { id: "a1".into() });
                g.answered = at.vv.clone();
            })
            .unwrap();
            assert_eq!(noted().len(), 11, "{:?}", noted());
            starts_over("g").unwrap();
            assert!(noted().len() == stays && noted().iter().all(|name| name.starts_with("lastSync") || name == "answered"), "{:?}", noted());
            assert!(state::game("g").base().is_none());
        }
        assert!(state::game("g").anew);
        savelines::start_over("g").unwrap();
        assert!(!state::game("g").anew);
    }
}
