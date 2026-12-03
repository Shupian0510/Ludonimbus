//! When the saves of a game that is being played are uploaded
//! ([`sync::checkpoint`]): a while after the game last wrote them, not more
//! often than their size warrants, and at once before the device goes to
//! sleep ([`before_sleep`]).
//!
//! Looking whether they changed costs a few file times ([`Marks`]); finding
//! the saves anew may run Ludusavi, so that happens only for an upload, and
//! now and then for saves in new places.

use crate::config::{AppConfig, GameEntry};
use crate::localapi::Guard;
use crate::played::{Playing, Sitting};
use crate::sync::{self, Change, Checkpoint, Ctx, Kept, Marks, Terms};
use crate::{catchup, logger, paths, pause};
use anyhow::Result;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

fn log(msg: impl AsRef<str>) {
    logger::log("checkpoints", msg);
}

/// How often the games being played are looked at.
const LOOK_EVERY: Duration = Duration::from_secs(30);
/// A game that just started is left alone this long.
const START: Duration = Duration::from_secs(60);
/// No save was written for this long: the game is done writing.
const QUIET: Duration = Duration::from_secs(15);
/// The same, when it is to be done now: the user asks, or the device goes to
/// sleep.
const QUIET_NOW: Duration = Duration::from_secs(2);
/// How long it is tried then.
const NOW_FOR: Duration = Duration::from_secs(12);
/// The cloud wasn't reached, or something else went wrong: again after this.
const RETRY: Duration = Duration::from_secs(2 * 60);
/// Saves found nowhere yet, or with something new beside their folders, are
/// looked for again after this.
const FIND_AGAIN: Duration = Duration::from_secs(5 * 60);
/// Saves in places that aren't looked at are found after this at the latest.
const FIND_ALL: Duration = Duration::from_secs(20 * 60);
/// Saves larger than this wait until the game has ended.
const LARGEST: u64 = 256 * 1024 * 1024;
/// A game that has been writing its saves again and again for this long:
/// [`QUIET_NOW`] will do.
const RESTLESS: Duration = Duration::from_secs(10 * 60);

/// Whether the saves of a running game are read by themselves here. Not on
/// Windows: a game can't replace a file another program has open there.
pub fn supported() -> bool {
    !cfg!(windows)
}

/// How far apart two uploads of saves of this size are: five minutes, one
/// more for every 4 MB, half an hour at most.
fn gap(size: u64) -> Duration {
    Duration::from_secs(60 * (5 + size / (4 * 1024 * 1024)).min(30))
}

/// A game being played, and what is known of its saves.
struct Watched {
    /// Not looked at before this.
    next: Instant,
    /// What the saves look like, as last found.
    marks: Marks,
    /// What they looked like when the cloud had them (or nothing was to be
    /// done about them).
    kept: Marks,
    /// Since when they have looked different.
    changed: Option<Instant>,
    found: Option<Instant>,
    uploaded: Option<Instant>,
}

/// The games being played, followed from round to round.
#[derive(Default)]
pub struct Checkpoints {
    games: HashMap<String, Watched>,
}

impl Checkpoints {
    /// A look at the games being played (`playing`) at the time `now`;
    /// `keep` uploads one's saves. What it did with the ones that were due.
    pub fn round(&mut self, playing: &[GameEntry], now: Instant, keep: &mut dyn FnMut(&GameEntry, Terms) -> Result<Checkpoint>) -> Vec<(String, Result<Kept>)> {
        self.games.retain(|k, _| playing.iter().any(|g| g.key == *k));
        let mut out = Vec::new();
        for g in playing {
            let new = || Watched { next: now + START, marks: Marks::default(), kept: Marks::default(), changed: None, found: None, uploaded: None };
            let w = self.games.entry(g.key.clone()).or_insert_with(new);
            let Some(quiet) = w.due(now) else { continue };
            let result = keep(g, Terms { quiet, largest: LARGEST });
            w.note(&result, now);
            out.push((g.key.clone(), result.map(|c| c.kept)));
        }
        out
    }
}

impl Watched {
    /// Something may be to be uploaded now, once the saves are as quiet as this.
    fn due(&mut self, now: Instant) -> Option<Duration> {
        if now < self.next {
            return None;
        }
        let Some(found) = self.found else { return Some(QUIET) };
        if self.marks.is_empty() {
            return (now - found >= FIND_AGAIN).then_some(QUIET);
        }
        let looks = self.marks.again();
        let again = match looks.since(&self.kept) {
            Change::Nothing => Some(FIND_ALL),
            Change::Around => Some(FIND_AGAIN),
            Change::Saves => None,
        };
        if let Some(after) = again {
            self.changed = None;
            return (now - found >= after).then_some(QUIET);
        }
        let since = *self.changed.get_or_insert(now);
        let quiet = if now - since >= RESTLESS { QUIET_NOW } else { QUIET };
        let soon = self.uploaded.is_some_and(|t| now - t < gap(looks.size()));
        (!soon && looks.size() <= LARGEST && looks.quiet(quiet, SystemTime::now())).then_some(quiet)
    }

    fn note(&mut self, result: &Result<Checkpoint>, now: Instant) {
        self.next = now;
        let Ok(c) = result else {
            self.next = now + RETRY;
            return;
        };
        match c.kept {
            Kept::Uploaded | Kept::Unchanged | Kept::Held | Kept::Later => {
                self.found = Some(now);
                self.marks = c.marks.clone();
                self.kept = c.marks.clone();
                self.changed = None;
                if c.kept == Kept::Uploaded {
                    self.uploaded = Some(now);
                }
            }
            // Written right now: looked at again in the next round.
            Kept::Writing => {
                if !c.marks.is_empty() {
                    self.found = Some(now);
                    self.marks = c.marks.clone();
                }
            }
            Kept::Offline => self.next = now + RETRY,
        }
    }
}

/// [`Checkpoints`] run from a program's loop, on a thread of its own.
#[derive(Default)]
pub struct Background {
    games: Arc<Mutex<Checkpoints>>,
    running: Arc<AtomicBool>,
    next: Option<Instant>,
}

impl Background {
    /// Called from the loop: `playing` are the games being played (looked at
    /// only when it is time for that). `begin` claims one; `done` is told
    /// what was done, or went wrong.
    pub fn tick(
        &mut self,
        cfg: &AppConfig,
        playing: impl Iterator<Item = (GameEntry, Sitting)>,
        begin: impl Fn(&str) -> Option<Guard> + Send + 'static,
        done: impl Fn(&str, &Result<Kept>) + Send + 'static,
    ) {
        if !supported() || self.next.is_some_and(|t| Instant::now() < t) {
            return;
        }
        self.next = Some(Instant::now() + LOOK_EVERY);
        let on = cfg.backup_while_playing && !pause::is_paused();
        let playing: Vec<(GameEntry, Sitting)> = playing.filter(|(g, _)| on && g.auto_sync && mid_game(g)).collect();
        if self.running.swap(true, Ordering::SeqCst) {
            return;
        }
        let (games, running, cfg) = (self.games.clone(), self.running.clone(), cfg.clone());
        let look = move || {
            let ctx = Ctx::from_config(cfg);
            let list: Vec<GameEntry> = playing.iter().map(|(g, _)| g.clone()).collect();
            let mut keep = |g: &GameEntry, terms: Terms| {
                // Synced by this program right now: in the next round.
                let Some(_guard) = begin(&g.key) else { return Ok(Checkpoint { kept: Kept::Writing, marks: Marks::default() }) };
                let sitting = playing.iter().find(|(p, _)| p.key == g.key).map(|(_, s)| s);
                sync::checkpoint(&ctx, g, terms, sitting)
            };
            let looked = games.lock().unwrap_or_else(|e| e.into_inner()).round(&list, Instant::now(), &mut keep);
            for (key, result) in looked {
                match &result {
                    Ok(Kept::Unchanged | Kept::Writing) => {}
                    Ok(kept) => log(format!("{key}: while it is played: {kept:?}")),
                    Err(e) => log(format!("{key}: while it is played: {e:#}")),
                }
                done(&key, &result);
            }
            running.store(false, Ordering::SeqCst);
        };
        if std::thread::Builder::new().name("checkpoints".into()).spawn(look).is_err() {
            self.running.store(false, Ordering::SeqCst);
        }
    }
}

/// Upload a game's saves as soon as it isn't writing them, for a user who
/// asks for it while the game runs.
pub fn now(ctx: &Ctx, g: &GameEntry, sitting: Option<&Sitting>) -> Result<Kept> {
    until(ctx, g, sitting, u64::MAX, Instant::now() + NOW_FOR)
}

fn until(ctx: &Ctx, g: &GameEntry, sitting: Option<&Sitting>, largest: u64, end: Instant) -> Result<Kept> {
    loop {
        let kept = sync::checkpoint(ctx, g, Terms { quiet: QUIET_NOW, largest }, sitting)?.kept;
        if kept != Kept::Writing || Instant::now() >= end {
            return Ok(kept);
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// Keeps the device awake a moment longer, where systemd lets a program ask
/// for that (at most its `InhibitDelayMaxSec`, five seconds normally); until
/// dropped.
struct Awake(Option<std::process::Child>);

impl Awake {
    fn ask() -> Awake {
        if !std::path::Path::new("/run/systemd/system").is_dir() {
            return Awake(None);
        }
        let mut cmd = paths::host_command("systemd-inhibit");
        cmd.args(["--what=sleep", "--mode=delay", "--who=Ludonimbus", "--why=Uploading saves", "sleep", &NOW_FOR.as_secs().to_string()]);
        cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        Awake(cmd.spawn().ok())
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        if let Some(mut c) = self.0.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

/// The device is about to sleep: upload what the games being played saved
/// since the cloud last had it, as far as there is time (`begin` claims a
/// game, `sitting` says since when it is played). Where there isn't, the sync
/// after the game has it all.
pub fn before_sleep(ctx: &Ctx, begin: &dyn Fn(&str) -> Option<Guard>, sitting: &dyn Fn(&str) -> Option<Sitting>) -> Vec<(String, Result<Kept>)> {
    if !supported() || !ctx.cfg.backup_while_playing || pause::is_paused() {
        return Vec::new();
    }
    let playing = Playing::look();
    let games: Vec<&GameEntry> = ctx.cfg.games.iter().filter(|g| g.auto_sync && playing.of(g) && mid_game(g)).collect();
    if games.is_empty() {
        return Vec::new();
    }
    let _awake = Awake::ask();
    let end = Instant::now() + NOW_FOR;
    let mut out = Vec::new();
    for g in games {
        let Some(_guard) = begin(&g.key) else { continue };
        let result = until(ctx, g, sitting(&g.key).as_ref(), LARGEST, end);
        log(format!("{}: before sleep: {:?}", g.key, result.as_ref().map_err(|e| format!("{e:#}"))));
        out.push((g.key.clone(), result));
    }
    out
}

/// The game itself is being played: not its launch wrapper's syncs before
/// and after.
pub fn mid_game(g: &GameEntry) -> bool {
    catchup::runner_phase(&g.key).is_none_or(|p| p == "playing")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snapshot::LocalFile;
    use std::path::Path;

    fn marks(files: &[&Path]) -> Marks {
        let of = |p: &&Path| LocalFile { logical: "save/x".into(), abs: p.to_path_buf(), size: 0, mtime: 0 };
        Marks::of(&files.iter().map(of).collect::<Vec<_>>())
    }

    /// The save as it was written `ago` seconds ago.
    fn write(p: &Path, text: &str, ago: u64) {
        std::fs::write(p, text).unwrap();
        std::fs::File::options().write(true).open(p).unwrap().set_modified(SystemTime::now() - Duration::from_secs(ago)).unwrap();
    }

    #[test]
    fn uploads_a_while_after_the_game_saved() {
        let tmp = tempfile::tempdir().unwrap();
        // Two folders down: other tests make folders beside this one.
        let dir = tmp.path().join("Game");
        std::fs::create_dir(&dir).unwrap();
        let save = dir.join("save.dat");
        write(&save, "1", 600);
        let g = GameEntry { key: "g".into(), auto_sync: true, ..Default::default() };
        let mut c = Checkpoints::default();
        let t0 = Instant::now();
        let at = |secs: u64| t0 + Duration::from_secs(secs);
        // What keeping it does, and how often that was asked.
        let mut asked = 0;
        let mut round = |c: &mut Checkpoints, secs: u64, does: Kept| -> Option<Kept> {
            let files = [save.as_path()];
            let done = c.round(std::slice::from_ref(&g), at(secs), &mut |_, terms| {
                assert_eq!((terms.quiet, terms.largest), (QUIET, LARGEST));
                asked += 1;
                Ok(Checkpoint { kept: does, marks: marks(&files) })
            });
            done.into_iter().next().map(|(_, r)| r.unwrap())
        };
        // Just started: left alone; then looked at once, and nothing changed.
        assert_eq!(round(&mut c, 0, Kept::Uploaded), None);
        assert_eq!(round(&mut c, 30, Kept::Uploaded), None);
        assert_eq!(round(&mut c, 61, Kept::Unchanged), Some(Kept::Unchanged));
        assert_eq!(round(&mut c, 90, Kept::Uploaded), None);
        // Saved a moment ago: not yet. Then it is uploaded.
        write(&save, "2", 1);
        assert_eq!(round(&mut c, 120, Kept::Uploaded), None);
        write(&save, "2", 20);
        assert_eq!(round(&mut c, 150, Kept::Uploaded), Some(Kept::Uploaded));
        assert_eq!(round(&mut c, 180, Kept::Uploaded), None);
        // Saved again soon after: not more often than every five minutes.
        write(&save, "33", 20);
        assert_eq!(round(&mut c, 210, Kept::Uploaded), None);
        assert_eq!(round(&mut c, 449, Kept::Uploaded), None);
        assert_eq!(round(&mut c, 451, Kept::Offline), Some(Kept::Offline));
        // The cloud wasn't reached: again after a while.
        assert_eq!(round(&mut c, 481, Kept::Uploaded), None);
        assert_eq!(round(&mut c, 572, Kept::Held), Some(Kept::Held));
        // Held back: until the saves change again.
        assert_eq!(round(&mut c, 600, Kept::Uploaded), None);
        write(&save, "444", 20);
        assert_eq!(round(&mut c, 901, Kept::Writing), Some(Kept::Writing));
        assert_eq!(round(&mut c, 931, Kept::Uploaded), Some(Kept::Uploaded));
        // Nothing changes: the saves are found anew now and then.
        assert_eq!(round(&mut c, 931 + 1199, Kept::Unchanged), None);
        assert_eq!(round(&mut c, 931 + 1201, Kept::Unchanged), Some(Kept::Unchanged));
        assert_eq!(asked, 7);
        // Not played any more, and again: it starts over.
        c.round(&[], at(5000), &mut |_, _| unreachable!());
        assert!(c.games.is_empty());
    }

    #[test]
    fn a_game_that_saves_all_the_time() {
        let tmp = tempfile::tempdir().unwrap();
        let save = tmp.path().join("save.dat");
        write(&save, "1", 600);
        let g = GameEntry { key: "g".into(), auto_sync: true, ..Default::default() };
        let mut c = Checkpoints::default();
        let t0 = Instant::now();
        let files = [save.as_path()];
        let mut asked: Vec<(u64, Duration)> = Vec::new();
        for secs in (0..=1500).step_by(30) {
            // Written five seconds before every look.
            write(&save, &"x".repeat(secs as usize / 30 + 1), if secs < 90 { 600 } else { 5 });
            c.round(std::slice::from_ref(&g), t0 + Duration::from_secs(secs), &mut |_, terms| {
                asked.push((secs, terms.quiet));
                Ok(Checkpoint { kept: if secs < 90 { Kept::Unchanged } else { Kept::Uploaded }, marks: marks(&files) })
            });
        }
        // The first look; then a shorter pause will do after ten minutes, and
        // after each upload again.
        assert_eq!(asked, vec![(60, QUIET), (690, QUIET_NOW), (1320, QUIET_NOW)]);
    }

    #[test]
    fn something_else_changes_beside_the_saves() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("Game");
        std::fs::create_dir(&dir).unwrap();
        let save = dir.join("save.dat");
        write(&save, "1", 600);
        let g = GameEntry { key: "g".into(), auto_sync: true, ..Default::default() };
        let mut c = Checkpoints::default();
        let t0 = Instant::now();
        let mut asked: Vec<u64> = Vec::new();
        for secs in (0..=900).step_by(30) {
            // Another program keeps making files in the folder above.
            std::thread::sleep(Duration::from_millis(5));
            std::fs::write(tmp.path().join(format!("other-{secs}")), b"x").unwrap();
            c.round(std::slice::from_ref(&g), t0 + Duration::from_secs(secs), &mut |_, _| {
                asked.push(secs);
                Ok(Checkpoint { kept: Kept::Unchanged, marks: marks(&[save.as_path()]) })
            });
        }
        assert_eq!(asked, vec![60, 360, 660]);
    }

    #[test]
    fn large_saves_less_often() {
        assert_eq!(gap(0), Duration::from_secs(300));
        assert_eq!(gap(9 * 1024 * 1024), Duration::from_secs(420));
        assert_eq!(gap(LARGEST), Duration::from_secs(1800));
    }

    #[test]
    fn saves_that_are_nowhere_yet() {
        let g = GameEntry { key: "g".into(), auto_sync: true, ..Default::default() };
        let mut c = Checkpoints::default();
        let t0 = Instant::now();
        let mut asked = 0;
        for secs in [0, 61, 120, 300, 362, 400] {
            c.round(std::slice::from_ref(&g), t0 + Duration::from_secs(secs), &mut |_, _| {
                asked += 1;
                Ok(Checkpoint { kept: Kept::Unchanged, marks: Marks::default() })
            });
        }
        assert_eq!(asked, 2);
        // Something went wrong: not at every look.
        let mut c = Checkpoints::default();
        let mut failed = 0;
        for secs in [0, 61, 91, 121, 182] {
            c.round(std::slice::from_ref(&g), t0 + Duration::from_secs(secs), &mut |_, _| {
                failed += 1;
                anyhow::bail!("no")
            });
        }
        assert_eq!(failed, 2);
    }
}
