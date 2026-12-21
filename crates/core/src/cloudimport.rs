//! Bringing games the cloud has onto this device, several at once: the
//! library's list of games found here, a grey card's 「导入」, the first-run
//! guide (docs/ui-design.md, section 3).
//!
//! All of them are added first. That asks nothing of the cloud (its list of
//! games is on this device already), so the library has them at once. Then
//! the saves of each are looked at and taken, a few games at a time over one
//! connection to the cloud, and whoever waits is told how far each one is
//! ([`Step`]).
//!
//! Only saves that can simply be replaced are written: none here, or an
//! older version of the line ([`takeable`]). A game with other progress here
//! is added and left for its page to compare ([`Step::Compare`]), and so is
//! nothing written for a game whose saves Steam Cloud keeps.

use crate::cloud::CloudGame;
use crate::config::GameEntry;
use crate::discover::Found;
use crate::sync::{self, Ctx, Gate, Outcome, Phase, Resolution, Seen, Status, StatusReport};
use crate::{games, logger, savelib, state, wrapped};
use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Mutex;
use ts_rs::TS;

/// How many games' saves are looked at and taken at the same time.
const AT_ONCE: usize = 3;

/// A game to bring here.
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(rename = "ImportItem")]
pub struct Item {
    /// Its key in the cloud.
    pub key: String,
    /// The game of this device it is ([`Found`], the scan's). `None`: only
    /// its saves are here, or come here.
    pub found: Option<Found>,
    /// The program the user picked for it.
    pub exe: Option<PathBuf>,
}

/// How far a game is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
#[ts(rename = "ImportStep")]
pub enum Step {
    /// In the library now; its turn comes.
    Waiting,
    /// Its saves here and in the cloud are compared.
    Checking,
    /// `done` of `total` bytes of the cloud's saves.
    Downloading { done: u64, total: u64 },
    /// They are written where the game keeps them.
    Applying,
    /// The end: the cloud's saves are here.
    Taken,
    /// The end: the saves here were the cloud's already.
    Same,
    /// The end: the saves here are newer; they go up by themselves.
    Ahead,
    /// The end: other progress here too. Its page shows both.
    Compare,
    /// The end: added, and there were no saves to take.
    Added,
    /// The end: it wasn't added, or its saves weren't taken.
    Failed { message: String },
}

impl Step {
    pub fn is_end(&self) -> bool {
        !matches!(self, Step::Waiting | Step::Checking | Step::Downloading { .. } | Step::Applying)
    }
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "ImportProgress")]
pub struct Progress {
    /// The game's key in the cloud.
    pub key: String,
    /// Its key in the library, once it was added.
    pub added: Option<String>,
    pub step: Step,
}

/// Takes the cloud's saves of a game (`Resolution::UseCloud`), when nothing
/// is in the way (the game runs, it is being synced): the app's own guards.
pub type Take<'a> = &'a (dyn Fn(&Ctx, &GameEntry, Resolution, &Gate) -> Result<Outcome> + Sync);

/// Whether the cloud's saves can simply replace the ones here: none here, or
/// an older version of the line, and nothing says not to.
pub fn takeable(r: &StatusReport) -> bool {
    matches!(r.status, Status::CanRestore | Status::CloudNewer | Status::SavesMissing) && r.too_new.is_none()
}

/// Add `items` to the library and take their saves. `report` is told of
/// every step, on whichever thread it happens. Where each ended, in the
/// order they were given.
pub fn run(items: &[Item], take: Take, report: &(dyn Fn(Progress) + Sync)) -> Result<Vec<Progress>> {
    let mut ends: Vec<Option<Progress>> = vec![None; items.len()];
    let mut todo: VecDeque<(usize, String)> = VecDeque::new();
    let ctx = Ctx::load()?;
    let known = savelib::cached(&ctx.cfg).games;
    for (i, item) in items.iter().enumerate() {
        let added = definition(&ctx, &known, &item.key).and_then(|def| add(&def, item));
        let p = match &added {
            Ok(key) => Progress { key: item.key.clone(), added: Some(key.clone()), step: Step::Waiting },
            Err(e) => Progress { key: item.key.clone(), added: None, step: Step::Failed { message: format!("{e:#}") } },
        };
        report(p.clone());
        match added {
            Ok(key) => todo.push_back((i, key)),
            Err(e) => {
                logger::log("import", format!("{}: not added: {e:#}", item.key));
                ends[i] = Some(p);
            }
        }
    }
    // Once for all of them: the database is read once, Steam's file too.
    if let Err(e) = games::refresh_ludusavi_saves(None) {
        logger::log("import", format!("no save locations from Ludusavi's database yet: {e:#}"));
    }
    if let Err(e) = wrapped::relink(None) {
        logger::log("import", format!("linking Steam shortcuts failed: {e:#}"));
    }
    // One connection, and the games as they are in the library now.
    let ctx = Ctx::load()?;
    let queue = Mutex::new(todo);
    let done: Mutex<Vec<(usize, Progress)>> = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..AT_ONCE.min(items.len()) {
            s.spawn(|| loop {
                let next = queue.lock().unwrap_or_else(|e| e.into_inner()).pop_front();
                let Some((i, key)) = next else { return };
                let at = |step: Step| Progress { key: items[i].key.clone(), added: Some(key.clone()), step };
                let end = match ctx.game(&key).and_then(|g| saves_of(&ctx, &joined(&ctx, g)?, take, &|step| report(at(step)))) {
                    Ok(step) => at(step),
                    Err(e) => {
                        logger::log("import", format!("{key}: {e:#}"));
                        at(Step::Failed { message: format!("{e:#}") })
                    }
                };
                report(end.clone());
                done.lock().unwrap_or_else(|e| e.into_inner()).push((i, end));
            });
        }
    });
    for (i, p) in done.into_inner().unwrap_or_else(|e| e.into_inner()) {
        ends[i] = Some(p);
    }
    Ok(ends.into_iter().flatten().collect())
}

/// What the cloud says the game `key` is: from its list on this device
/// (`known`), else asked.
pub fn definition(ctx: &Ctx, known: &[CloudGame], key: &str) -> Result<CloudGame> {
    if let Some(g) = known.iter().find(|g| g.key == key) {
        return Ok(g.clone());
    }
    ctx.cloud()?.game_def(key)?.ok_or_else(|| anyhow!(crate::tr!("云端找不到这个游戏", "This game wasn't found in the cloud")))
}

/// Add the game; its key in the library.
fn add(def: &CloudGame, item: &Item) -> Result<String> {
    let g = match (&item.exe, &item.found) {
        (Some(exe), _) => games::add_from_cloud_entry(def, Some(exe.clone()))?,
        (None, Some(f)) => games::add_from_cloud_as(def, f)?,
        (None, None) => games::add_from_cloud_entry(def, None)?,
    };
    Ok(g.key)
}

/// The game as it is once it shares the line of another version, where its
/// first sync would begin with that (a recompilation and the Switch's saves
/// it was added for, [`crate::join::auto`]): what is looked at is that line
/// then, not one of its own with nothing on it.
fn joined(ctx: &Ctx, g: GameEntry) -> Result<GameEntry> {
    let Ok(cloud) = ctx.cloud() else { return Ok(g) };
    let _lock = sync::lock_game(&g.key, &Gate::default())?;
    Ok(crate::join::auto(&ctx.cfg, cloud, &g, &|| Ok(()))?.unwrap_or(g))
}

/// Look at a game's saves and take the cloud's when they can simply replace
/// the ones here. Where it ended.
fn saves_of(ctx: &Ctx, g: &GameEntry, take: Take, tell: &(dyn Fn(Step) + Sync)) -> Result<Step> {
    // Steam Cloud brings its progress; nothing is written into it.
    if g.backup_only() {
        return Ok(Step::Added);
    }
    // When a side changed since it was looked at, nothing was written: it is
    // looked at once more.
    match look_and_take(ctx, g, take, tell)? {
        Some(end) => Ok(end),
        None => Ok(look_and_take(ctx, g, take, tell)?.unwrap_or(Step::Compare)),
    }
}

/// [`saves_of`], once. `None`: a side changed between the look and the take.
fn look_and_take(ctx: &Ctx, g: &GameEntry, take: Take, tell: &(dyn Fn(Step) + Sync)) -> Result<Option<Step>> {
    tell(Step::Checking);
    let mut check = sync::check(ctx, g);
    remember(&g.key, &check);
    if !takeable(&check) {
        return Ok(Some(match check.status {
            Status::Synced => Step::Same,
            Status::LocalChanged => Step::Ahead,
            Status::Conflict | Status::CloudNewer | Status::CanRestore | Status::SavesMissing => Step::Compare,
            Status::Offline | Status::Error => {
                Step::Failed { message: check.message.unwrap_or_else(|| crate::tr!("云端暂时无法访问", "The cloud can't be reached right now")) }
            }
            Status::Empty | Status::NotUploaded | Status::NoCloud => Step::Added,
        }));
    }
    // Bound to what was looked at: if either side changed since, nothing is written.
    let seen = check.head.as_ref().zip(check.local_hash.clone()).map(|(h, local)| Seen { cloud: h.id.clone(), local });
    let gate = Gate::new();
    let outcome = std::thread::scope(|s| {
        // The gate's watcher outlives this call's borrows: the phases cross over a channel.
        let (tx, rx) = std::sync::mpsc::channel::<Phase>();
        let tx = Mutex::new(tx);
        gate.watch(move |p| {
            let _ = tx.lock().unwrap_or_else(|e| e.into_inner()).send(p);
        });
        let teller = s.spawn(move || {
            for p in rx {
                match p {
                    Phase::Downloading { done, total } => tell(Step::Downloading { done, total }),
                    Phase::Applying => tell(Step::Applying),
                    Phase::Done => return,
                    _ => {}
                }
            }
        });
        let outcome = take(ctx, g, Resolution::UseCloud(seen), &gate);
        // The sync said so itself, unless it never began.
        gate.set_phase(Phase::Done);
        let _ = teller.join();
        outcome
    })?;
    Ok(Some(match outcome {
        Outcome::Changed { .. } => return Ok(None),
        Outcome::Pulled { id, .. } => {
            taken(&mut check, &id);
            remember(&g.key, &check);
            Step::Taken
        }
        Outcome::UpToDate => {
            if let Some(id) = check.head.as_ref().map(|h| h.id.clone()) {
                taken(&mut check, &id);
                remember(&g.key, &check);
            }
            Step::Same
        }
        Outcome::Conflict { .. } | Outcome::Skipped { .. } => Step::Compare,
        Outcome::NothingToSave => Step::Added,
        Outcome::Uploaded { .. } | Outcome::Queued { .. } => Step::Ahead,
        Outcome::NoCloud => Step::Failed { message: crate::tr!("还没有连接云盘", "No cloud connected yet") },
        Outcome::Offline { message } => Step::Failed { message },
    }))
}

/// The check as it is now that the saves here are the cloud's version `id`:
/// what another check would say, without asking the cloud again.
fn taken(check: &mut StatusReport, id: &str) {
    check.status = Status::Synced;
    check.last_synced_id = Some(id.to_string());
    check.last_sync_at = Some(chrono::Utc::now());
    check.checked_at = chrono::Utc::now();
    check.too_new = None;
    if let Some(h) = check.head.as_ref().filter(|h| h.id == id) {
        check.local_hash = Some(h.content_hash.clone());
        check.local_files = h.file_count;
        check.local_size = h.total_size;
    }
}

/// Keep a check with the game, so its card shows it at once.
fn remember(key: &str, check: &StatusReport) {
    let v = serde_json::to_value(check).ok();
    let _ = state::update_game(key, |g| g.last_check = v);
}
