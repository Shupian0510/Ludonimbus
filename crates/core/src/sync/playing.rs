//! The saves of a game that is being played, put into the cloud as they are
//! now ([`checkpoint`]). A handheld is put to sleep rather than the game
//! quit, and its progress is wanted on another device meanwhile; a sync
//! after playing would only come when the game is quit.
//!
//! It only reads the saves and only adds a version:
//!
//! - **Between two writes.** Nothing changed for a moment, and nothing
//!   changed while they were read ([`Marks`]): what is uploaded is a save the
//!   game finished writing. Each file is checked once more as it is packed.
//!   Saves that are converted on the way ([`crate::converted`]) and can't be
//!   read count as being written.
//! - **Nothing is decided.** Newer saves in the cloud, or ones that went
//!   another way, are left for the sync after the game (or the user).
//! - **Not while the cloud is away.** Nothing is put into the queue for it;
//!   the next look tries again, and the sync after the game has the last word.
//!   The sync after playing that is owed stays owed.
//! - **One version stays.** The ones made while playing are let go once a
//!   later version of this device follows ([`crate::cloud::retention`]), at
//!   the end of the session ([`super::housekeeping`]).

use super::carry::{local_here, with_carried};
use super::gate::Gate;
use super::housekeeping::{best_effort_housekeeping, ring};
use super::lock::{lock_game, sync_running};
use super::publish::flush;
use super::queue::{with_queue, Played, Shot};
use super::run::{fresh, note_in_step, steam_decided};
use super::session::Session;
use super::watched::local_in;
use super::{holding, log, must_wait, Ctx, Outcome};
use crate::cloud;
use crate::cloud::decide::{self, Action};
use crate::config::GameEntry;
use crate::played::Sitting;
use crate::snapshot::{self, LocalFile, LocalState, Trigger};
use crate::state;
use anyhow::Result;
use chrono::Utc;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

/// What [`checkpoint`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kept {
    /// The cloud has the saves as they are now.
    Uploaded,
    /// The cloud had them already, or there are none (or no cloud).
    Unchanged,
    /// The game is writing them, or another sync of it runs: later.
    Writing,
    /// The cloud has newer saves, or ones that went another way: after the game.
    Held,
    /// Too much for while a game runs (large saves, a cloud that has to be
    /// upgraded first): after the game.
    Later,
    /// The cloud can't be reached, or syncing is paused.
    Offline,
}

/// What the save files look like without reading them: their sizes and
/// times, and those of the folders they are in. Looking again costs next to
/// nothing, where finding the saves anew may run Ludusavi.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Marks {
    files: BTreeMap<PathBuf, Option<(u64, SystemTime)>>,
    /// A file that comes, goes or is replaced changes its folder.
    dirs: BTreeMap<PathBuf, Option<SystemTime>>,
    /// A folder that comes or goes changes the one above, as much else does
    /// that is none of the game's (`AppData/Roaming`).
    above: BTreeMap<PathBuf, Option<SystemTime>>,
}

/// What changed between two looks at the same saves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Nothing,
    /// Only a folder above theirs: perhaps something else.
    Around,
    Saves,
}

fn file_mark(p: &PathBuf) -> Option<(u64, SystemTime)> {
    let m = std::fs::metadata(p).ok()?;
    Some((m.len(), m.modified().ok()?))
}

fn dir_mark(p: &PathBuf) -> Option<SystemTime> {
    std::fs::metadata(p).ok()?.modified().ok()
}

impl Marks {
    /// The marks of the saves as a scan found them.
    pub fn of(files: &[LocalFile]) -> Marks {
        let mut out = Marks::default();
        for f in files {
            let mut up = f.abs.ancestors().skip(1).map(std::path::Path::to_path_buf);
            if let Some(dir) = up.next() {
                out.dirs.entry(dir).or_insert_with_key(dir_mark);
            }
            if let Some(dir) = up.next() {
                out.above.entry(dir).or_insert_with_key(dir_mark);
            }
            out.files.insert(f.abs.clone(), file_mark(&f.abs));
        }
        out
    }

    /// The same files and folders, looked at again.
    pub fn again(&self) -> Marks {
        let dirs = |of: &BTreeMap<PathBuf, Option<SystemTime>>| of.keys().map(|p| (p.clone(), dir_mark(p))).collect();
        Marks { files: self.files.keys().map(|p| (p.clone(), file_mark(p))).collect(), dirs: dirs(&self.dirs), above: dirs(&self.above) }
    }

    /// What changed since `before`.
    pub fn since(&self, before: &Marks) -> Change {
        if self.files != before.files || self.dirs != before.dirs {
            Change::Saves
        } else if self.above != before.above {
            Change::Around
        } else {
            Change::Nothing
        }
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// How large the saves are together.
    pub fn size(&self) -> u64 {
        self.files.values().flatten().map(|(size, _)| *size).sum()
    }

    /// No save was written in the last `quiet`.
    pub fn quiet(&self, quiet: Duration, now: SystemTime) -> bool {
        // A time ahead of the clock says nothing about when it was written.
        self.files.values().flatten().all(|(_, at)| now.duration_since(*at).map_or(true, |ago| ago >= quiet))
    }

    /// No save changed since, and none was written in the last `quiet`.
    fn still(&self, quiet: Duration) -> bool {
        self.again().since(self) != Change::Saves && self.quiet(quiet, SystemTime::now())
    }
}

/// What [`checkpoint`] did, and what the saves it found look like.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkpoint {
    pub kept: Kept,
    pub marks: Marks,
}

/// What a checkpoint goes by.
#[derive(Debug, Clone, Copy)]
pub struct Terms {
    /// No save was written for this long: the game is done writing.
    pub quiet: Duration,
    /// Saves larger than this aren't uploaded.
    pub largest: u64,
}

/// Upload the saves of a game that is being played as a version of its line,
/// when they changed since this device synced and the game isn't writing
/// them. `sitting`: the game as it is being played, for the playtime the
/// version carries.
pub fn checkpoint(ctx: &Ctx, game: &GameEntry, terms: Terms, sitting: Option<&Sitting>) -> Result<Checkpoint> {
    let only = |kept| Ok(Checkpoint { kept, marks: Marks::default() });
    if crate::pause::is_paused() {
        return only(Kept::Offline);
    }
    // Whoever syncs it now does more than this.
    if sync_running(&game.key) {
        return only(Kept::Writing);
    }
    let _lock = lock_game(&game.key, &Gate::default())?;
    let game = &crate::steamcloud::rechecked(&ctx.cfg, fresh(ctx, game));
    // Here first: nothing is asked of the cloud while nothing changed. What
    // goes along with the saves here can't always be said without it (the
    // version this device is at wasn't kept): the saves alone then, which
    // count as changed, and the cloud says the rest below.
    let found = match local_here(None, game, None, false) {
        Ok(found) => found,
        Err(_) => match snapshot::local_state(game) {
            Err(_) if crate::bind::converts(&game.bind) => return only(Kept::Writing),
            found => found?,
        },
    };
    let marks = Marks::of(crate::converted::sources(game).as_deref().unwrap_or(&found.files));
    let kept = keep(ctx, game, terms, sitting, found, &marks)?;
    Ok(Checkpoint { kept, marks })
}

/// The saves `found`, which look like `marks`, uploaded when there is
/// something to.
fn keep(ctx: &Ctx, game: &GameEntry, terms: Terms, sitting: Option<&Sitting>, found: LocalState, marks: &Marks) -> Result<Kept> {
    let st = state::game(&game.key);
    if found.is_empty() || st.last_synced_hash.as_deref() == Some(found.hash.as_str()) {
        return Ok(Kept::Unchanged);
    }
    if marks.size() > terms.largest {
        return Ok(Kept::Later);
    }
    if !marks.still(terms.quiet) {
        return Ok(Kept::Writing);
    }
    let cloud = match ctx.cloud() {
        Ok(c) => c,
        Err(e) if cloud::is_not_configured(&e) => return Ok(Kept::Unchanged),
        Err(_) => return Ok(Kept::Offline),
    };
    let joined = crate::join::auto(&ctx.cfg, cloud, game);
    let game = joined.as_ref().unwrap_or(game);
    let mut s = match Session::open(ctx, cloud, game) {
        Ok(s) => s,
        Err(e) if cloud::is_unavailable(&e) => return Ok(Kept::Offline),
        Err(e) => return Err(e),
    };
    let there = s.line.view.there();
    match cloud.has_to_be_upgraded() {
        Ok(false) => {}
        Ok(true) => return Ok(Kept::Later),
        Err(e) if cloud::is_unavailable(&e) => return Ok(Kept::Offline),
        Err(e) => return Err(e),
    }
    // What waits from earlier comes first: the decision below has to see it.
    if let Err(e) = flush(cloud, &mut s.line, Some(game), None) {
        return if must_wait(&e) { Ok(Kept::Offline) } else { Err(e) };
    }
    let local = match joined.is_some() {
        true => s.local()?,
        false => with_carried(Some(cloud), game, Some((&s.line.place, &s.line.view)), true, found)?,
    };
    let look = crate::otherversion::look(
        &ctx.cfg,
        cloud,
        game,
        &s.line.place,
        with_queue(&s.line.view, &s.line.place, &game.key, Some(game), ctx.device().0)?,
        &local,
    );
    if look.wrong.is_some() {
        return Ok(Kept::Held);
    }
    let seen = look.view;
    let loc = local_in(ctx.device().0, game, &local, &state::game(&game.key), &seen);
    let mut action = holding(decide::decide(&loc, &seen), &loc, &seen);
    // Steam Cloud decided that these saves are current here; that says
    // nothing about the other devices' ([`super::run`]).
    if game.backup_only() && matches!(action, Action::Conflict { .. }) {
        action = steam_decided(game, &loc, &seen);
    }
    let (bases, parent, knows) = match action {
        Action::Push { mut bases, parent, knows } => {
            bases.extend(look.over);
            (bases, parent, knows)
        }
        Action::Nothing | Action::Adopt { .. } => return Ok(Kept::Unchanged),
        Action::Pull { .. } | Action::Conflict { .. } => return Ok(Kept::Held),
    };
    // Read while nothing was written: what was read belongs together.
    if !marks.still(terms.quiet) {
        return Ok(Kept::Writing);
    }
    // This sitting isn't counted yet: it is when it has ended.
    let played = match sitting {
        Some(s) => {
            let now = u64::try_from(s.played(Utc::now()).num_seconds()).unwrap_or(0);
            Played::Was(Some(crate::playtime::summary(&ctx.cfg, &game.key).total_secs + now))
        }
        None => Played::Now,
    };
    let shot = Shot { bases, knows, parent, trigger: Some(Trigger::Playing), played, ..Shot::default() };
    match s.push(&local, shot, false)? {
        Outcome::Uploaded { id } => {
            log(format!("{}: uploaded {id} while it is being played", game.key));
            state::update_game(&game.key, |g| g.made_playing = true)?;
            // The saves were still as they went up once the line had been read.
            note_in_step(ctx.device().0, &game.key, &s.line.view, there, None, Some(&local), &|_| true);
            // The other devices notice news by this device's record.
            ring(ctx, cloud);
            if !st.cloud_def_uploaded {
                best_effort_housekeeping(ctx, cloud, game);
            }
            Ok(Kept::Uploaded)
        }
        // The connection was lost on the way: it waits in the queue.
        _ => Ok(Kept::Offline),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(p: &std::path::Path) -> LocalFile {
        LocalFile { logical: "save/x".into(), abs: p.to_path_buf(), size: 0, mtime: 0 }
    }

    #[test]
    fn marks_notice_what_changes() {
        let tmp = tempfile::tempdir().unwrap();
        let slot = tmp.path().join("saves").join("slot1");
        std::fs::create_dir_all(&slot).unwrap();
        let a = slot.join("a.sav");
        std::fs::write(&a, b"1").unwrap();
        let old = SystemTime::now() - Duration::from_secs(60);
        let set = |p: &std::path::Path, t: SystemTime| std::fs::File::options().write(true).open(p).unwrap().set_modified(t).unwrap();
        set(&a, old);
        let m = Marks::of(&[file(&a)]);
        assert!(!m.is_empty() && m.size() == 1);
        assert!(m.again() == m && m.still(Duration::from_secs(30)));
        // Written a moment ago: not quiet, whatever its size.
        assert!(!m.quiet(Duration::from_secs(120), SystemTime::now()));
        std::fs::write(&a, b"2").unwrap();
        let now = m.again();
        assert!(now != m && !now.quiet(Duration::from_secs(30), SystemTime::now()) && !now.still(Duration::from_secs(30)));
        // Time passes: quiet, but another save than before.
        set(&a, SystemTime::now() - Duration::from_secs(40));
        let m = Marks::of(&[file(&a)]);
        assert!(m.still(Duration::from_secs(30)));
        // A file beside it, a folder beside its folder, the file gone.
        let before = m.clone();
        std::thread::sleep(Duration::from_millis(30));
        std::fs::write(slot.join("b.sav"), b"x").unwrap();
        assert_ne!(m.again(), before);
        assert_eq!(m.again().since(&before), Change::Saves);
        let m = Marks::of(&[file(&a)]);
        std::thread::sleep(Duration::from_millis(30));
        std::fs::create_dir(tmp.path().join("saves").join("slot2")).unwrap();
        assert_eq!(m.again().since(&m), Change::Around);
        assert!(m.still(Duration::from_secs(30)), "the save itself is as it was");
        let m = Marks::of(&[file(&a)]);
        assert_eq!(m.again().since(&m), Change::Nothing);
        std::fs::remove_file(&a).unwrap();
        assert_ne!(m.again(), m);
        assert_eq!(m.again().size(), 0);
        // A clock set back: what lies ahead is no reason to wait.
        std::fs::write(&a, b"3").unwrap();
        set(&a, SystemTime::now() + Duration::from_secs(3600));
        assert!(Marks::of(&[file(&a)]).quiet(Duration::from_secs(30), SystemTime::now()));
        assert!(Marks::of(&[]).is_empty());
    }
}
