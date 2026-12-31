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
use super::own::{self, Settled};
use super::publish::flush_while;
use super::queue::{listed, queued, stage_local, with_queue, Shot};
use super::savelines::tell_devices;
use super::session::{Question, Session};
use super::watched::{local_in, wait_for_note, AtStart};
use super::withheld::{allowed, Withheld};
use super::{holding, log, must_wait, offered, summary_of, Ctx, Outcome, Resolution, Seen, Skip, Status, StatusReport};
use crate::cloud::decide::{self, Action, Local, Own};
use crate::cloud::line::LineView;
use crate::cloud::lineage::There;
use crate::cloud::saves::Place;
use crate::cloud::{self, line, packs, v2};
use crate::config::{self, GameEntry};
use crate::snapshot::{self, LocalState, SnapshotSummary, Trigger};
use crate::state::{self, GameState, Watched};
use crate::vv::Vv;
use anyhow::{bail, Result};
use chrono::{DateTime, Utc};

/// When the cloud is unreachable: after playing, keep the new saves in the
/// queue so they are uploaded later, when `may` allows it ([`queue_here`]).
fn offline(ctx: &Ctx, game: &GameEntry, trigger: Trigger, err: anyhow::Error, may: &dyn Fn() -> Result<()>) -> Result<Outcome> {
    let message = format!("{err:#}");
    log(format!("{}: offline ({message})", game.key));
    let _ = state::update_game(&game.key, |g| g.last_error = Some(message.clone()));
    if matches!(trigger, Trigger::PreLaunch) {
        return Ok(Outcome::Offline { message });
    }
    queue_here(ctx, game, trigger, message, may)
}

/// While syncing is paused on this device ([`crate::pause`]): nothing goes
/// to the cloud or comes from it. Before launch the game starts without a
/// sync; after playing and in the background the saves changed here wait in
/// the queue, as when the cloud can't be reached, and go up once syncing
/// goes on. What the user asked for that needs the cloud is refused.
fn paused(ctx: &Ctx, game: &GameEntry, trigger: Trigger, may: &dyn Fn() -> Result<()>) -> Result<Outcome> {
    let message = crate::pause::Paused.to_string();
    match trigger {
        Trigger::PreLaunch => {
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
    let st = state::game(&game.key);
    if local.is_empty() || st.last_synced_hash.as_deref() == Some(local.hash.as_str()) || !crate::converted::ready(game) {
        return Ok(Outcome::Offline { message });
    }
    // At no version, with these saves waiting beside the history already
    // (they went there for want of a base, or wait as the copy kept in a
    // conflict): not queued once more.
    if st.last_synced_id.is_none() && queued(&game.key)?.iter().any(|(m, _)| m.is_side() && m.content_hash == local.hash) {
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
        offline(ctx, game, trigger, e, &still)
    };
    still()?;
    // A game Steam installed is managed only while Steam Cloud stays off.
    let game = &crate::steamcloud::rechecked(&ctx.cfg, fresh(ctx, game));
    wait_for_note(game);
    if crate::pause::is_paused() {
        return match ctx.cloud() {
            Err(e) if cloud::is_not_configured(&e) => Ok(Outcome::NoCloud),
            _ => paused(ctx, game, trigger, &still),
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
    // What there was before the saves here were read.
    let (there, last_session) = (s.line.view.there(), state::game(&game.key).watched);
    let mut local = s.local()?;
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
    let look = crate::otherversion::look(
        &ctx.cfg,
        cloud,
        game,
        &s.line.place,
        with_queue(&s.line.view, &s.line.place, &game.key, Some(game), ctx.device().0)?,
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
    let mut loc = local_in(ctx.device().0, game, &local, &st, &seen);
    let mut action = holding(decide::decide(&loc, &seen), &loc, &seen);
    // The cloud's version a question would be about, as the page shows it.
    let mut about = offered(game.backup_only(), &action, &seen, &loc, ctx.device().0);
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
        loc = local_in(ctx.device().0, game, &local, &st, &seen);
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
    // What is here goes for another version unasked only if nobody has to be
    // asked about it: looked at once more, whatever was decided above.
    if resolution == Resolution::Auto {
        let was = matches!(action, Action::Pull { .. });
        action = own::unasked(action, &loc, &seen);
        if was && matches!(action, Action::Conflict { .. }) {
            log(format!("{}: what is here is progress nobody has chosen about; it isn't replaced unasked", game.key));
            about = offered(game.backup_only(), &action, &seen, &loc, ctx.device().0);
        }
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
                s.adopt(&local, &loc, head, &seen)?;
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
            let pulled = s.pull(&local, &target, Settled::Chosen)?;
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
            let local = s.over_shown(local.clone(), &shown)?;
            s.push(&local, Shot { bases: over(bases), knows, parent, trigger: Some(Trigger::SyncNow), comment, ..Shot::default() }, launching)?
        }
        (Action::Pull { id }, Resolution::Auto) => s.pull_or_hold(&local, &id, &loc, &seen)?,
        (Action::Push { bases, parent, knows }, Resolution::Auto) => {
            s.push(&local, Shot { bases: over(bases), knows, parent, trigger: Some(trigger), ..Shot::default() }, launching)?
        }
        (Action::Conflict { candidates, local_is_candidate }, Resolution::Auto) => {
            // One of them is here already, and this device didn't know it is
            // at that one, nor did anybody see how it came here. What is played
            // before the user has chosen goes on from it.
            if let Some(mine) = decide::mine(&loc, &seen).filter(|_| loc.base.is_none() && matches!(loc.own, None | Some(Own::Unseen))) {
                s.adopt(&local, &loc, mine, &seen)?;
            }
            let older_app = decide::older_app(&loc, &seen, ctx.device());
            let who_changed = decide::who_changed(&loc, &seen, ctx.device().0, about.as_deref().unwrap_or_default());
            s.conflict(&local, Question { about, candidates, local_is_candidate, older_app, who_changed }, trigger)?
        }
    };
    let outcome = match local.unseen.is_empty() || matches!(resolution, Resolution::UseLocal(_)) {
        true => outcome,
        false => with_missing(&mut s, game, &local, outcome, missing_stay, &resolution, trigger)?,
    };
    let read = (!matches!(outcome, Outcome::Pulled { .. })).then_some(&local);
    note_in_step(ctx.device().0, &game.key, &s.line.view, there, last_session, read, &|_| true);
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

/// Whoever read the line, and then the saves here, notes what there was: in the
/// line it was `there` ([`LineView::there`]; `view` is the line by now), here
/// they were `local` (`None`: they are what was just synced), and of the session
/// before `last_session` was noted. When this device (`device`) is at what is
/// here now and nothing waits, no progress here is missing in the cloud, and none
/// of what there was can be what is played from here on
/// ([`state::GameState::there`]), nor what this device put beside the history
/// itself. What was seen of a session that is over says nothing more then: what
/// it left is in the cloud, or gone from here, and may still come back (Steam
/// Cloud, a memory card). Nor is there anything to choose any more where the line
/// has no other newest version ([`own::once_in_step`]).
///
/// Not when what is noted isn't as it has to be any more (`still`). Not noted,
/// the next comparison goes by what was noted before, and asks once more at
/// worst.
pub(super) fn note_in_step(
    device: &str,
    key: &str,
    view: &LineView,
    there: There,
    last_session: Option<Watched>,
    local: Option<&LocalState>,
    still: &dyn Fn(&GameState) -> bool,
) {
    let last_session = last_session.filter(|w| w.after.is_some());
    let is_over = |g: &GameState| last_session.is_some() && g.watched == last_session;
    let in_step = |g: &GameState| {
        let as_synced = local.is_none_or(|local| local.unseen.is_empty() && g.last_synced_hash.as_ref() == Some(&local.hash));
        g.last_synced_id.is_some() && as_synced && g.pending.is_empty() && still(g)
    };
    let there_for = |g: &GameState| {
        let mut there = there.clone();
        let own = view.snapshots.iter().filter(|s| s.is_side() && s.device_id == device).map(|s| s.id.clone());
        there.beside.get_or_insert_default().extend(own);
        if let Some(base) = g.base() {
            there.near = view.near(&base);
            there.over_news = view.is_over_news(&base, &g.past).or(g.there.over_news);
        }
        there.and_before(&g.there, view.deleted.as_ref());
        there
    };
    let usable = view.usable();
    let now = state::game(key);
    if !in_step(&now) || (now.there == there_for(&now) && now.came == own::once_in_step(&now, &usable) && !is_over(&now)) {
        return;
    }
    let noted = state::update_game(key, |g| {
        if in_step(g) {
            if is_over(g) {
                g.watched = None;
            }
            g.there = there_for(g);
            g.came = own::once_in_step(g, &usable);
        }
    });
    if let Err(e) = noted {
        log(format!("{key}: can't note what the line had: {e:#}"));
    }
}

/// So long after the saves here were read, what the line has counts as what there
/// was with them ([`note_in_step`]): nobody can have been given what is played
/// meanwhile, and have given it up.
const COUNTS_FOR: chrono::Duration = chrono::Duration::minutes(1);

/// Whether what the line has now counts as what there was with the saves that
/// were read at `read_at`, by the clock on the wall: the time a device slept
/// meanwhile is part of it, and a clock that was set back says nothing.
fn counts_with(read_at: DateTime<Utc>) -> bool {
    (chrono::Duration::zero()..COUNTS_FOR).contains(&(Utc::now() - read_at))
}

/// Note what the cloud has of a game whose saves Steam Cloud keeps, while no
/// progress is here that it lacks ([`note_in_step`]): as a session begins, with
/// what the saves were then (`at_start`), and when another device moved on
/// ([`crate::news`]). Nothing goes up or comes down, and nobody is asked. No
/// request for any other game: a sync before playing notes that.
///
/// The sync after playing isn't enough where two devices take turns. Steam
/// brings what the other one played without telling, and what is played on from
/// it here can't be told from what a user gave up elsewhere, for a version this
/// device never heard of ([`LineView::may_be_passed_over`]). The devices that
/// Ludonimbus syncs ask then, and the version made of the answer is another such
/// one for the next session: they would be asked after every one, for good.
///
/// What Steam brought may be a version of the line. Then this device is at that
/// one now ([`Session::adopt`]).
///
/// The game may save while the cloud still answers, and `at_start` counts
/// nevertheless, for a minute. After that the saves are read once more, and
/// nothing is noted when they are others by then.
pub fn note_there(ctx: &Ctx, game: &GameEntry, at_start: Option<AtStart>, gate: &Gate) -> Result<()> {
    let is_for = |game: &GameEntry| game.auto_sync && game.backup_only();
    if !is_for(game) || crate::pause::is_paused() {
        return Ok(());
    }
    let cloud = match ctx.cloud() {
        Err(e) if cloud::is_not_configured(&e) => return Ok(()),
        cloud => cloud?,
    };
    let _lock = lock_game(&game.key, gate)?;
    let game = &fresh(ctx, game);
    // The first sync looks at more than this. And what waits here is progress
    // the cloud lacks.
    let st = state::game(&game.key);
    if !is_for(game) || st.last_synced_id.is_none() || !st.pending.is_empty() {
        return Ok(());
    }
    let line = cloud.open(&game.key)?;
    gate.check()?;
    let (there, at_start) = (line.view.there(), at_start.filter(|saves| counts_with(saves.read_at)));
    // Nothing is new there, and the game began with what is noted already.
    if st.there.has_all(&there) && st.there.over_news.is_some() && st.watched.as_ref().is_none_or(|w| w.before == st.last_synced_hash) {
        return Ok(());
    }
    let s = Session::over(ctx, cloud, game, line)?;
    wait_for_note(game);
    let st = state::game(&game.key);
    let local = match at_start {
        // It is over already: the sync after playing reads what it left.
        Some(_) if st.watched.as_ref().is_none_or(|w| w.after.is_some()) => return Ok(()),
        Some(at_start) => s.compared(at_start.saves)?,
        None => s.local()?,
    };
    let seen = crate::otherversion::look(&ctx.cfg, cloud, game, &s.line.place, s.line.view.clone(), &local).view;
    let loc = local_in(ctx.device().0, game, &local, &st, &seen);
    let action = match decide::decide(&loc, &seen) {
        Action::Conflict { .. } => decide::beside(&loc, &seen.usable()),
        action => action,
    };
    if let Action::Adopt { id } = &action {
        if let Some(head) = seen.get(id) {
            // Not when a session began or ended since they were read.
            s.adopt_while(&local, &loc, head, &seen, &|g| g.watched == st.watched)?;
        }
    }
    note_in_step(ctx.device().0, &game.key, &s.line.view, there, st.watched, Some(&local), &|_| true);
    Ok(())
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
        Ok(0) if chosen && !uploaded => return s.pull(local, &at.id, Settled::Chosen),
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

/// Compare local and cloud without changing anything. What the cloud has is
/// noted, as by a sync, while no progress is here that it lacks
/// ([`note_in_step`]).
pub fn check(ctx: &Ctx, game: &GameEntry) -> StatusReport {
    let (st, read_at) = (state::game(&game.key), Utc::now());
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

    let cloud = match ctx.cloud() {
        Ok(c) => c,
        Err(e) if cloud::is_not_configured(&e) => {
            report.status = Status::NoCloud;
            return report;
        }
        Err(e) => {
            report.status = Status::Offline;
            report.message = Some(format!("{e:#}"));
            return report;
        }
    };
    let (line, view) = match cloud.open(&game.key).and_then(|l| Ok((with_queue(&l.view, &l.place, &game.key, Some(game), ctx.device().0)?, l))) {
        Ok((view, l)) => (l, view),
        Err(e) => {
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
    // As a sync sees the line: without what another version left on it.
    let look = crate::otherversion::look(&ctx.cfg, cloud, game, &line.place, view, &local);
    if look.wrong.is_some() {
        report.message = look.wrong;
        return report;
    }
    if placed.is_none() && counts_with(read_at) {
        // Not when anybody noted anything meanwhile: this holds no lock.
        let as_read = |g: &GameState| (&g.last_synced_id, &g.there) == (&st.last_synced_id, &st.there);
        note_in_step(ctx.device().0, &game.key, &line.view, line.view.there(), st.watched.clone(), Some(&local), &as_read);
    }
    let view = look.view;
    report.incomplete = view.newest_is_incomplete();
    let loc = local_in(ctx.device().0, game, &local, &st, &view);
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
    use super::super::{local_of, note_synced, play_without, savelines, Came};
    use super::*;
    use crate::cloud::known::Known;
    use crate::cloud::lineage;

    /// What there was can't be what is played from here on once everything here
    /// is in the cloud: nothing waits, nothing is missing, and the saves are those
    /// of the version this device is at. What was seen of a session that is over is
    /// done with then, too.
    #[test]
    fn a_device_in_step_notes_what_there_was() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = crate::paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", tmp.path());
        let session = |after: Option<&str>| Watched { since: Utc::now(), before: Some("a1".into()), kept: None, after: after.map(Into::into), slept: false };
        let over = session(Some("a2"));
        let was = There { line: Vv::next([], "d", 1), ..There::default() };
        let st = GameState {
            last_synced_id: Some("a2".into()),
            last_synced_hash: Some("a2".into()),
            there: was.clone(),
            watched: Some(over.clone()),
            ..GameState::default()
        };
        // d1 and a3 were put beside the history while it was synced, a3 by this
        // device.
        let view = lineage::tests::line(&["a1", "a2 on a1", "b1 on a1", "c1 on a1 like a1", "b2 beside", "d1 beside", "a3 beside"]);
        let there = view.there_at("b2");
        let beside = ["b2", "a3"].map(String::from).into();
        let mut now_there = There { near: view.near(&view.at("a2")), beside: Some(beside), over_news: Some(false), ..there.clone() };
        now_there.line.join(&was.line);
        assert!(!now_there.near.is_empty());
        // Whether it is noted, and whether what was seen is still there. `seen`
        // is what was as the saves were read.
        let noted_of = |st: &GameState, seen: &Watched, local: Option<&LocalState>, still: bool| {
            state::update_game("g", |g| *g = st.clone()).unwrap();
            note_in_step("a", "g", &view, there.clone(), Some(seen.clone()), local, &|_| still);
            let now = state::game("g");
            assert!(now.there == now_there || now.there == was, "{:?}", now.there);
            (now.there == now_there, now.watched == st.watched)
        };
        let after = |st: &GameState, local: &LocalState| noted_of(st, &over, Some(local), true);
        let here = |hash: &str| LocalState { hash: hash.into(), ..LocalState::default() };
        let (noted, not_yet) = ((true, false), (false, true));
        assert_eq!(after(&st, &here("a2")), noted);
        assert_eq!(noted_of(&st, &over, None, true), noted, "just synced");
        assert_eq!(noted_of(&st, &over, None, false), not_yet, "something was noted meanwhile");

        assert_eq!(after(&st, &here("played since")), not_yet);
        assert_eq!(after(&GameState { pending: vec!["a2".into()], ..st.clone() }, &here("a2")), not_yet);
        assert_eq!(after(&GameState { last_synced_id: None, ..st.clone() }, &here("a2")), not_yet);
        let some_missing = LocalState { unseen: vec!["saves/slot2".into()], ..here("a2") };
        assert_eq!(after(&st, &some_missing), not_yet);

        // One that goes on, and one that began since the saves were read.
        let goes_on = session(None);
        for (seen, watched) in [(&goes_on, goes_on.clone()), (&over, session(None)), (&over, session(Some("a2")))] {
            assert_eq!(noted_of(&GameState { watched: Some(watched), ..st.clone() }, seen, Some(&here("a2")), true), (true, true));
        }
    }

    /// Somebody chose the version this device is at over what came up after this
    /// device had progress of its own (`past`). That is noted with the rest, and
    /// stays so once the version is gone from the line.
    #[test]
    fn a_device_notes_that_its_version_was_chosen_over_news() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = crate::paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", tmp.path());
        let view = lineage::tests::line(&["a1", "b1 on a1", "c1 on a1 over b1 like a1 restored"]);
        let noted = |view: &LineView, past: There, was: Option<bool>| {
            let synced = GameState { last_synced_id: Some("c1".into()), last_synced_hash: Some("a1".into()), ..GameState::default() };
            state::update_game("g", |g| *g = GameState { past, there: There { over_news: was, ..There::default() }, ..synced.clone() }).unwrap();
            note_in_step("a", "g", view, view.there(), None, None, &|_| true);
            state::game("g").there.over_news
        };
        for was in [None, Some(false), Some(true)] {
            assert_eq!(["a1", "b1"].map(|past| noted(&view, view.there_at(past), was)), [Some(true), Some(false)]);
            assert_eq!(noted(&view.let_go(&["c1"]), There::default(), was), Some(true), "known to be deleted");
            assert_eq!(noted(&view.forget(&["c1"]), There::default(), was), was);
        }
        // What was noted of one version says nothing about the next.
        let next = || {
            state::update_game("g", |g| {
                note_synced(g, &view.at("b1"), "B", "a", &[], Came::default());
                g.there.over_news
            })
        };
        state::update_game("g", |g| g.there.over_news = Some(true)).unwrap();
        assert_eq!(next().unwrap(), None);
    }

    /// Of progress of this device's own nobody has to say any more whether it is to
    /// stay once it is in the line's only newest version: somebody did, wherever.
    #[test]
    fn a_device_notes_that_nothing_is_left_to_choose() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = crate::paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", tmp.path());
        let came = Came::begun().made_into("a2");
        let settled = |versions: &[&str]| {
            let view = lineage::tests::line(versions);
            let synced = GameState { last_synced_id: Some("a2".into()), last_synced_hash: Some("a2".into()), ..GameState::default() };
            let note = || note_in_step("a", "g", &view, view.there(), None, None, &|_| true);
            state::update_game("g", |g| *g = synced).unwrap();
            note();
            // All else is noted by now.
            state::update_game("g", |g| g.came = came.clone()).unwrap();
            note();
            let now = state::game("g").came;
            assert!(now == came || now == Came::default(), "{now:?}");
            now != came
        };
        assert!(!settled(&["b1", "a2"]) && !settled(&["b1", "a2", "b2 on b1"]));
        assert!(settled(&["b1", "a2 over b1"]) && settled(&["a2"]));
        assert!(settled(&["b1", "a2", "c1 on b1 like a2"]), "both newest ones are what is here");
        assert!(!settled(&["b1", "a2", "c1 on b1 like a2", "d1"]));
    }

    /// What the line has counts with saves that were read a moment before. Not when
    /// the device slept since, or when its clock was set back.
    #[test]
    fn what_the_line_has_counts_with_what_was_just_read() {
        let read = [0, 50, 70, 8 * 3600, -3600].map(|secs| counts_with(Utc::now() - chrono::Duration::seconds(secs)));
        assert_eq!(read, [true, true, false, false, false]);
    }

    /// A game that goes to another save line or folder, or that the user begins
    /// anew, has synced nothing here: nothing stays of what was noted of that, but
    /// that the saves here are progress of its own.
    #[test]
    fn a_game_that_starts_over_has_synced_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = crate::paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", tmp.path());
        let mut knows = Known::default();
        knows.add("b", 1, 1);
        let at = decide::Base { id: "b1".into(), vv: Vv::next([], "b", 0), content_hash: "b1".into(), by: "b".into(), knows };
        let noted = || {
            let g = serde_json::to_value(state::game("g")).unwrap();
            let of_that = |(name, value): (&String, &serde_json::Value)| {
                ((name.starts_with("lastSync") || ["there", "past", "watched", "wasSteams", "leftAt"].contains(&name.as_str())) && !value.is_null())
                    .then(|| name.clone())
            };
            g.as_object().unwrap().iter().filter_map(of_that).collect::<Vec<String>>()
        };
        for starts_over in [savelines::start_over as fn(&str) -> Result<()>, play_without] {
            state::update_game("g", |g| {
                note_synced(g, &at, "B", "a", &[], Came::default());
                g.watched = Some(Watched { since: Utc::now(), before: Some("b1".into()), kept: None, after: None, slept: false });
                g.was_steams = true;
                g.past = g.there.clone();
                g.left_at = Some(lineage::LeftAt { id: "a1".into(), there: g.there.clone() });
            })
            .unwrap();
            assert_eq!(noted().len(), 12, "{:?}", noted());
            starts_over("g").unwrap();
            assert!(noted().is_empty(), "{:?}", noted());
        }
        assert_eq!(state::game("g").came, Came::begun());
        savelines::start_over("g").unwrap();
        assert_eq!(state::game("g").came, Came::begun(), "also elsewhere");

        // What a program saw played since the last sync is in no version. The saves
        // aren't read for that once more.
        let game = GameEntry {
            key: "g".into(),
            saves: vec!["{data}/*.sav".into()],
            roots: [("data".to_string(), tmp.path().to_string_lossy().into_owned())].into(),
            ..Default::default()
        };
        config::update(|c| {
            c.games.push(game);
            Ok(())
        })
        .unwrap();
        for (left, own) in [(None, None), (Some("b1"), None), (Some(snapshot::EMPTY_HASH), None), (Some("played"), Some(decide::Own::Played))] {
            state::update_game("g", |g| {
                note_synced(g, &at, "B", "a", &[], Came::default());
                g.watched = Some(Watched { since: Utc::now(), before: None, kept: None, after: left.map(Into::into), slept: false });
            })
            .unwrap();
            savelines::start_over("g").unwrap();
            assert_eq!(state::game("g").came.own(), own, "{left:?}");
        }
        // At no version that was told as the session ended: this one changed nothing.
        let looked_at = Watched { since: Utc::now(), before: Some("b1".into()), kept: None, after: Some("b1".into()), slept: false };
        state::update_game("g", |g| *g = GameState { watched: Some(looked_at), ..GameState::default() }).unwrap();
        savelines::start_over("g").unwrap();
        assert_eq!(state::game("g").came, Came::default());
    }

    /// A device went back to the line it was on before, at the version it left that at,
    /// and nobody has chosen about its own progress: not even when that is what the
    /// version is.
    #[test]
    fn back_on_its_line_its_own_progress_stays_a_question() {
        let line = lineage::tests::line(&["a1"]);
        for (came, own) in [(Came::begun(), Some(decide::Own::Begun)), (Came::default(), None)] {
            let mut g = GameState { came, ..GameState::default() };
            savelines::back_at(&mut g, line.get("a1").unwrap(), &line, "a");
            let here = local_of(&LocalState { hash: "a1".into(), ..LocalState::default() }, &g);
            assert_eq!((g.last_synced_id.as_deref(), here.own, here.is_open()), (Some("a1"), own, own.is_some()));
        }
    }
}
