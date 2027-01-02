//! What the user does with the versions of a game, outside a sync: keep the
//! saves as they are now ([`backup_now`]), restore a version and make it the
//! newest ([`restore`], [`undo`]), change the saves from outside
//! ([`apply_external`]), keep and name a version, delete one into
//! 「最近删除」, put it back from there or delete it for good, and save one
//! as a zip.

use super::carry::with_carried;
use super::gate::Gate;
use super::housekeeping::{best_effort_housekeeping, ring, tell_base};
use super::lock::lock_game;
use super::publish::{flush, flush_while, ready_to_write, May};
use super::queue::{stage_local, Played, Shot};
use super::run::{backup_only, fresh};
use super::session::Session;
use super::watched::{local_in, steam_brings, wait_for_note};
use super::{local_of, note_replaced, Ctx, Outcome};
use crate::cloud;
use crate::cloud::decide::{self, Action};
use crate::cloud::line::LineView;
use crate::cloud::saves::{self, Place};
use crate::config::GameEntry;
use crate::snapshot::{self, SnapshotSummary, Trigger};
use crate::state;
use anyhow::{anyhow, bail, Result};
use chrono::Utc;

/// Keep the saves as they are now for good, under a name (a kept save).
///
/// When the cloud already has a version with this content, that one is
/// kept; not one marked as missing a pack, which can't be restored, so
/// keeping it would keep nothing. Otherwise a version is uploaded: the
/// newest of the line when the saves here are what the line would get next
/// anyway, and beside the history when not (the cloud has something newer,
/// or there is a conflict to settle), so that keeping a save never decides
/// anything for the user.
///
/// The saves of a game Steam Cloud keeps go up as they do by themselves
/// ([`backup_only`]): nothing is ever asked on this device, so for want of
/// what they went on from they become one more newest version, for the other
/// devices to ask about. Beside the history nobody would hear of them, and
/// the page would go on saying that they aren't backed up.
pub fn backup_now(ctx: &Ctx, game: &GameEntry, comment: &str) -> Result<Outcome> {
    back_up(ctx, game, comment, None)
}

/// [`backup_now`] as a step of something that needs the version in the cloud
/// and that the user may call off while it runs (a hand-over from Steam
/// Cloud, [`crate::steamcloud`]). Waiting for another sync of the game,
/// reading the cloud and packing large saves can take minutes, so `may` is
/// asked after each of them, for every version that goes up right before it
/// does. What it fails with ends this, and from then on nothing is sent. A
/// version already on its way is finished.
///
/// The version is in the cloud, or this fails and as a rule it was never
/// made: it doesn't wait for the cloud ([`Session::push_while`]).
///
/// After a hand-over this device asks by itself, so where there is something
/// to ask the version stays beside the history, whoever keeps the saves now.
pub fn backup_while(ctx: &Ctx, game: &GameEntry, comment: &str, may: &dyn Fn() -> Result<()>) -> Result<Outcome> {
    back_up(ctx, game, comment, Some(may))
}

fn back_up(ctx: &Ctx, game: &GameEntry, comment: &str, may: Option<May>) -> Result<Outcome> {
    let go_on = || may.map_or(Ok(()), |may| may());
    let _lock = lock_game(&game.key, &Gate::default())?;
    go_on()?;
    let game = &fresh(ctx, game);
    wait_for_note(game);
    let local = snapshot::local_state(game)?;
    if local.is_empty() {
        bail!(crate::tr!("没有找到「{}」的存档文件", "No save files of \"{}\" found", game.name));
    }
    let cloud = ctx.cloud()?;
    let mut s = match Session::open(ctx, cloud, game) {
        Ok(s) => s,
        Err(e) if may.is_none() && (cloud::is_unavailable(&e) || crate::pause::is_paused_error(&e)) => {
            // Not reachable, or syncing is paused: it waits in the queue,
            // built on what this device synced last.
            let local = with_carried(None, game, None, false, local)?;
            let st = state::game(&game.key);
            let place = match &st.line {
                Some(l) => Place { game: l.game.clone(), line: l.line.clone(), folders: l.folders.clone(), dirs: l.dirs.clone() },
                None => Place::of_key(&game.key),
            };
            // What was synced last is a version already, and stays the one this
            // device is at: with the cloud at hand it would only be kept.
            let shot = match st.base().filter(|b| b.content_hash == local.hash) {
                Some(b) => Shot { parent: Some(b.id), side: true, ..Shot::default() },
                None => Shot::unread(game, &st, &local),
            };
            let shot = Shot { trigger: Some(Trigger::Manual), comment: comment.to_string(), ..shot };
            let manifest = stage_local(ctx, game, &place, &LineView::default(), &local, &shot)?;
            return Ok(Outcome::Queued { id: manifest.id, reason: format!("{e:#}") });
        }
        Err(e) => return Err(e),
    };
    flush_while(cloud, &mut s.line, Some(game), None, &go_on)?;
    let local = with_carried(Some(cloud), game, Some((&s.line.place, &s.line.view)), true, local)?;
    let same = s.line.view.snapshots.iter().rev().find(|x| x.content_hash == local.hash && !x.is_incomplete()).map(|x| x.id.clone());
    let loc = local_in(game, &local, &state::game(&game.key), &s.line.view, &steam_brings(cloud, &s.line));
    let action = decide::decide(&loc, &s.line.view);
    let outcome = if let Some(id) = same {
        ready_to_write(cloud, &mut s.line, Some(game))?;
        go_on()?;
        saves::keep(cloud.files(), &s.line.place, &s.line.view, &id, comment, cloud.device_id(), Utc::now())?;
        // They are the newest version, and go on from that, as after any sync.
        if let Action::Adopt { id } = &action {
            if let Some(head) = s.line.view.get(id) {
                s.adopt(&local, head, &s.line.view)?;
            }
        }
        Outcome::Uploaded { id }
    } else {
        let action = match action {
            action if may.is_none() && game.backup_only() => backup_only(game, action, &loc, &s.line.view),
            action => action,
        };
        let shot = match action {
            Action::Push { bases, parent, knows } => Shot { bases, knows, parent, ..Shot::default() },
            _ => Shot { parent: loc.base.as_ref().map(|b| b.id.clone()), side: true, ..Shot::default() },
        };
        let shot = Shot { trigger: Some(Trigger::Manual), comment: comment.to_string(), ..shot };
        match may {
            Some(may) => s.push_while(&local, shot, may)?,
            None => s.push(&local, shot, false)?,
        }
    };
    best_effort_housekeeping(ctx, cloud, game);
    Ok(outcome)
}

/// Restore a specific snapshot and make it the newest version.
pub fn restore(ctx: &Ctx, game: &GameEntry, id: &str) -> Result<Outcome> {
    let _lock = lock_game(&game.key, &Gate::default())?;
    let game = &fresh(ctx, game);
    let cloud = ctx.cloud()?;
    let mut s = Session::open(ctx, cloud, game)?;
    flush(cloud, &mut s.line, Some(game), None)?;
    let local = s.local()?;
    let before = state::game(&game.key).last_synced_id;
    let pulled = s.pull(&local, id)?;
    // Make the restored content the head so the next sync keeps it.
    let outcome = s.make_current(id, Trigger::Restore, false)?.unwrap_or(pulled);
    tell_base(ctx, cloud, &game.key, before.as_deref(), &s.line.view, local.total_size);
    Ok(outcome)
}

/// What [`undo`] would take back: the last time saves of the cloud replaced
/// the ones here, while the device is still at what they were replaced with.
pub fn undoable(key: &str) -> Option<state::Replaced> {
    let st = state::game(key);
    st.replaced.filter(|r| st.last_synced_id.as_deref() == Some(r.now.as_str()))
}

/// Take back the last time saves of the cloud replaced the ones here (a
/// sync that brought another device's progress, "make current"): the saves
/// that were here are current again, as with [`restore`] of the version
/// that holds them. What is here now is kept the same way, so undoing can
/// itself be undone.
pub fn undo(ctx: &Ctx, game: &GameEntry) -> Result<Outcome> {
    let Some(r) = undoable(&game.key) else {
        bail!(crate::tr!("没有可以撤销的更改", "There is nothing to undo"));
    };
    restore(ctx, game, &r.back)
}

/// Change a game's saves from outside a sync (the save library's "apply
/// to…"): keep the current saves in the cloud first (a pre-restore version),
/// run `change`, then upload the result as the newest version. Saves that
/// are converted for the line and can't be ([`crate::converted`]) can't be
/// kept there, so nothing takes their place.
pub fn apply_external(ctx: &Ctx, game: &GameEntry, comment: &str, copy_of: Option<CopyOf>, change: impl FnOnce() -> Result<()>) -> Result<Outcome> {
    let _lock = lock_game(&game.key, &Gate::default())?;
    let game = &fresh(ctx, game);
    let cloud = ctx.cloud()?;
    let mut s = Session::open(ctx, cloud, game)?;
    flush(cloud, &mut s.line, Some(game), None)?;
    let (back, had) = match s.local() {
        Ok(local) => s.put_away(&local)?,
        Err(e) if crate::bind::converts(&game.bind) => return Err(e),
        Err(_) => Default::default(),
    };
    change()?;
    let after = s.local()?;
    if after.is_empty() {
        bail!(crate::tr!("应用后没有找到「{}」的存档文件", "No save files of \"{}\" found after applying", game.name));
    }
    let loc = local_of(&after, &state::game(&game.key));
    let Action::Push { bases, parent, mut knows } = decide::settle(&loc, &s.line.view) else { return Ok(Outcome::NothingToSave) };
    knows.join(&had);
    let (origin, played, device) = match copy_of {
        Some(c) => (c.origin, Played::Was(c.playtime), c.device),
        None => (None, Played::Now, String::new()),
    };
    let shot = Shot { bases, knows, parent, trigger: Some(Trigger::Restore), comment: comment.to_string(), origin, played, ..Shot::default() };
    let outcome = s.push(&after, shot, false)?;
    // Taken back like any other time saves from elsewhere replaced these.
    if let Outcome::Uploaded { id } | Outcome::Queued { id, .. } = &outcome {
        note_replaced(&game.key, back, id, &device);
    }
    // The others learn of it as of any upload: it may be the first this
    // device has of the game.
    if matches!(outcome, Outcome::Uploaded { .. }) {
        ring(ctx, cloud);
    }
    best_effort_housekeeping(ctx, cloud, game);
    Ok(outcome)
}

/// The version of another game's line that saves [`apply_external`] writes
/// were made from: where it is (`origin`), how long the game had been
/// played then ([`crate::cloud::v2::PLAYTIME`]), and the device that made it.
/// Where the cloud couldn't say, the first two are `None`.
pub struct CopyOf {
    pub origin: Option<crate::cloud::v2::Origin>,
    pub playtime: Option<u64>,
    pub device: String,
}

/// Keep a version or stop keeping it (`locked`), and name it (`comment`).
/// A name given to a version that is not kept keeps it.
pub fn set_snapshot_flags(ctx: &Ctx, game: &GameEntry, id: &str, locked: Option<bool>, comment: Option<String>) -> Result<()> {
    let cloud = ctx.cloud()?;
    let mut line = cloud.open(&game.key)?;
    ready_to_write(cloud, &mut line, Some(game))?;
    flags_in(cloud, &line, id, locked, comment)
}

/// What went wrong with each version a batch couldn't change, by its id.
pub type Refused = Vec<(String, String)>;

/// [`set_snapshot_flags`] for several versions of a game at once (the saves
/// tab's 「选择」): keep them, each with the name it has, or stop keeping
/// them. The line is opened once. Returns the versions that couldn't be.
pub fn keep_snapshots(ctx: &Ctx, game: &GameEntry, ids: &[String], kept: bool) -> Result<Refused> {
    let cloud = ctx.cloud()?;
    let mut line = cloud.open(&game.key)?;
    ready_to_write(cloud, &mut line, Some(game))?;
    Ok(ids.iter().filter_map(|id| flags_in(cloud, &line, id, Some(kept), None).err().map(|e| (id.clone(), format!("{e:#}")))).collect())
}

/// [`set_snapshot_flags`] in a line opened for writing.
fn flags_in(cloud: &cloud::Cloud, line: &cloud::OpenLine, id: &str, locked: Option<bool>, comment: Option<String>) -> Result<()> {
    let entry = line.view.get(id).cloned().ok_or_else(|| anyhow!(crate::tr!("找不到这个版本", "This version wasn't found")))?;
    let kept = entry.pin.is_some();
    if locked == Some(false) {
        if kept {
            saves::unkeep(cloud.files(), &line.place, id)?;
        }
        return Ok(());
    }
    let name = match (&comment, &entry.pin) {
        (Some(c), _) => c.clone(),
        (None, Some(pin)) => pin.name.clone(),
        (None, None) => entry.old_note().unwrap_or_default().to_string(),
    };
    let wanted = locked == Some(true) || comment.as_ref().is_some_and(|c| kept || !c.trim().is_empty());
    if wanted && (!kept || comment.is_some()) {
        saves::keep(cloud.files(), &line.place, &line.view, id, &name, cloud.device_id(), Utc::now())?;
    }
    Ok(())
}

pub fn delete_snapshot(ctx: &Ctx, game: &GameEntry, id: &str) -> Result<()> {
    let cloud = ctx.cloud()?;
    let mut line = cloud.open(&game.key)?;
    ready_to_write(cloud, &mut line, Some(game))?;
    // Into 「最近删除」, restorable for TRASH_DAYS days.
    saves::trash(cloud.files(), &line.place, &line.view, id, &ctx.cfg.device.name, Utc::now())
}

/// [`delete_snapshot`] for several versions of a game at once (the saves
/// tab's 「选择」), each into 「最近删除」. The line is opened once. A version
/// that can't go (the newest, a kept one) stays; returns those.
pub fn delete_snapshots(ctx: &Ctx, game: &GameEntry, ids: &[String]) -> Result<Refused> {
    let cloud = ctx.cloud()?;
    let mut line = cloud.open(&game.key)?;
    ready_to_write(cloud, &mut line, Some(game))?;
    let now = Utc::now();
    Ok(ids
        .iter()
        .filter_map(|id| saves::trash(cloud.files(), &line.place, &line.view, id, &ctx.cfg.device.name, now).err().map(|e| (id.clone(), format!("{e:#}"))))
        .collect())
}

/// Versions in 「最近删除」, newest deletion first.
pub fn deleted_snapshots(ctx: &Ctx, game: &GameEntry) -> Result<Vec<cloud::TrashedSnapshot>> {
    let cloud = ctx.cloud()?;
    let place = cloud.place(&game.key)?;
    Ok(saves::trashed(cloud.files(), &place)?
        .into_iter()
        .map(|t| cloud::TrashedSnapshot {
            snapshot: SnapshotSummary::of(&t.snapshot, false),
            deleted_at: t.deleted_at,
            deleted_by: t.deleted_by,
            reason: t.reason,
        })
        .collect())
}

/// Put a version from 「最近删除」 back into the history. An automatic one is
/// kept too, or retention could delete it again right away. Returns whether
/// it was.
pub fn restore_deleted(ctx: &Ctx, game: &GameEntry, id: &str) -> Result<bool> {
    let cloud = ctx.cloud()?;
    let mut line = cloud.open(&game.key)?;
    ready_to_write(cloud, &mut line, Some(game))?;
    saves::untrash(cloud.files(), &line.place, id)?;
    cloud.reopen(&mut line)?;
    let Some(entry) = line.view.get(id).cloned() else { return Ok(false) };
    if entry.pin.is_some() {
        return Ok(false);
    }
    let name = entry.old_note().unwrap_or_default().to_string();
    saves::keep(cloud.files(), &line.place, &line.view, id, &name, cloud.device_id(), Utc::now())?;
    Ok(true)
}

/// Delete a version in 「最近删除」 for good.
pub fn purge_deleted(ctx: &Ctx, game: &GameEntry, id: &str) -> Result<()> {
    let cloud = ctx.cloud()?;
    let mut line = cloud.open(&game.key)?;
    ready_to_write(cloud, &mut line, Some(game))?;
    saves::purge(cloud.files(), &line.place, id)
}

/// Save a snapshot zip to a user-chosen location.
pub fn export_snapshot(ctx: &Ctx, game: &GameEntry, id: &str, dest: &std::path::Path) -> Result<()> {
    ctx.cloud()?.download(&game.key, id, dest)
}
