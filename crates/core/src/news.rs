//! The other devices' news, in the background: online auto-sync
//! ([`crate::sync::auto`]), and which games another device moved on. Every few
//! minutes (by cloud: [`auto::every`]), one listing of `devices/` tells which
//! save lines another device moved on ([`Doorbell`]).
//!
//! - A game on such a line whose line has auto-sync on is synced: a newer
//!   version is written when it simply continues the saves here, once the
//!   game has been closed for two minutes. A conflict is left for the user
//!   and told, and so is a newer version while it can't be told whether Steam
//!   Cloud keeps the saves too ([`Skip::SteamCloudUnsure`]).
//! - Any other game on such a line that doesn't come by itself is checked, so
//!   that the user can be told its cloud has newer saves.
//! - A game whose version was set on another device to sync with another
//!   version ([`crate::versions`]) goes to that line, once it has been closed
//!   for two minutes.
//! - A game that is open here is checked and never written: it goes on from
//!   what it has in memory, so the user is told to start it again
//!   ([`crate::notices::newer_elsewhere`]). Also a while after it started,
//!   whatever was said before its launch, and when the device wakes.
//!
//! Run by the app's watcher and by the headless agent, each with its own way
//! of telling ([`Told`]). The agent is sparing: while no game is open and no
//! line has auto-sync on, it looks four times an hour.

use crate::checkpoints::mid_game;
use crate::config::{AppConfig, CloudConfig, GameEntry};
use crate::localapi::Guard;
use crate::snapshot::Trigger;
use crate::steamcloud::Look;
use crate::sync::auto::{self, Doorbell};
use crate::sync::{self, Ctx, Outcome, Resolution, Skip, StatusReport};
use crate::{collections, logger, pause, played, state, steam, versions};
use anyhow::Result;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

fn log(msg: impl AsRef<str>) {
    logger::log("news", msg);
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The first look after the program starts.
const FIRST: Duration = Duration::from_secs(10);
/// After a game (or the emulator it runs in) was last seen running, the
/// background waits this long before writing into its saves.
const QUIET: Duration = Duration::from_secs(2 * 60);
/// How often the cards are read again for the games' choices of online
/// auto-sync and the collections they are in (the records that changed only).
const LEARN: Duration = Duration::from_secs(15 * 60);
/// Every game with online auto-sync is looked at this often anyway, rung or
/// not: a device that couldn't rewrite its record is caught up with.
const FULL: Duration = Duration::from_secs(60 * 60);
/// How often a sparing program looks while nothing here needs it.
const IDLE: Duration = Duration::from_secs(15 * 60);
/// After the device woke the network takes a moment: tried again this soon,
/// so many times.
const AGAIN: Duration = Duration::from_secs(30);
const TRIES: u32 = 10;

/// What a round has to tell.
pub enum Told<'a> {
    /// The games' choices of online auto-sync changed, or the library's
    /// collections.
    Choices,
    /// What a sync in the background came to: online auto-sync, or going to
    /// the line set for the game on another device.
    Synced(&'a GameEntry, &'a Result<Outcome>),
    /// What a game on a line another device moved on is like now, whose newer
    /// version the user takes; `up`: it is open here.
    Checked { game: &'a GameEntry, report: &'a StatusReport, up: bool },
}

/// What a round goes by.
#[derive(Debug, Default)]
pub struct Round {
    /// The games open here.
    pub up: HashSet<String>,
    /// The games whose saves may be written: closed for a while, and not
    /// being synced.
    pub quiet: HashSet<String>,
    /// Look at the doorbell, and at what it says.
    pub regular: bool,
    /// Read the cards again for the games' choices of online auto-sync, the
    /// collections they are in and which versions sync with each other.
    pub learn: bool,
    /// Look at every game with online auto-sync.
    pub full: bool,
    /// Look at these open games whatever the doorbell says.
    pub asked: BTreeSet<String>,
}

/// One round. `false` when the cloud wasn't reached.
pub fn round(ctx: &Ctx, bell: &Mutex<Doorbell>, r: &Round, begin: &dyn Fn(&str) -> Option<Guard>, tell: &dyn Fn(Told)) -> bool {
    let Ok(cloud) = ctx.cloud() else { return false };
    if r.learn {
        let autos = auto::learn(ctx).map(|changed| !changed.is_empty()).unwrap_or_else(|e| {
            log(format!("reading the cards for online auto-sync failed: {e:#}"));
            false
        });
        // From the same reading: the collections, for Steam's (the plugin)
        // and for the window.
        let shelves = collections::learn(ctx).unwrap_or_else(|e| {
            log(format!("reading the library's collections failed: {e:#}"));
            false
        });
        if autos || shelves {
            tell(Told::Choices);
        }
        // The same reading of the records.
        if let Err(e) = versions::learn(&ctx.cfg, cloud) {
            log(format!("reading the cards for which versions sync failed: {e:#}"));
        }
    }
    let rung = match r.regular {
        true => match lock(bell).look(cloud.files(), &ctx.cfg.device.id) {
            Ok(rung) => rung,
            // Offline: the next round looks again.
            Err(_) => return false,
        },
        false => Some(BTreeSet::new()),
    };
    let mut reached = true;
    let mut steam = None;
    for g in &ctx.cfg.games {
        let st = state::game(&g.key);
        if r.learn && st.to_follow.is_some() && st.conflict.is_none() && g.auto_sync && r.quiet.contains(&g.key) && !r.up.contains(&g.key) {
            // Set to sync on another line, on another device: there it goes.
            // A newer version waiting there is taken as the game allows.
            if let Some(_guard) = begin(&g.key).filter(|_| !played::now(g)) {
                let result = sync::sync(ctx, g, Resolution::Auto, Trigger::Passive);
                match &result {
                    Ok(out) => log(format!("{}: set to sync on another line: {out:?}", g.key)),
                    Err(e) => log(format!("{}: set to sync on another line, which failed: {e:#}", g.key)),
                }
                tell_synced(ctx, g, &result, tell);
                continue;
            }
        }
        let Some(line) = st.line.as_ref() else { continue };
        // The first look: anything may have changed.
        let first = rung.is_none();
        let news = rung.as_ref().is_some_and(|r| r.contains(line.dir()));
        if r.up.contains(&g.key) {
            if (news || first || r.asked.contains(&g.key)) && g.auto_sync && !g.backup_only() {
                let report = sync::check(ctx, g);
                reached &= report.status != sync::Status::Offline;
                tell(Told::Checked { game: g, report: &report, up: true });
            }
        } else if auto::on(g) {
            // The first look and the hourly one cover every such game.
            if !(news || r.full || first) || !r.quiet.contains(&g.key) || st.conflict.is_some() {
                continue;
            }
            let Some(_guard) = begin(&g.key) else { continue };
            // Looked at once more: it may have been started since.
            if played::now(g) {
                continue;
            }
            let result = sync::sync(ctx, g, Resolution::Auto, Trigger::Passive);
            match &result {
                Ok(Outcome::UpToDate | Outcome::NothingToSave) => {}
                Ok(out) => log(format!("{}: online auto-sync {out:?}", g.key)),
                Err(e) => log(format!("{}: online auto-sync failed: {e:#}", g.key)),
            }
            tell_synced(ctx, g, &result, tell);
        } else if news && g.auto_sync && !g.backup_only() {
            // It comes by itself (before the game starts, or in the background).
            let steam = steam.get_or_insert_with(|| Look::at(steam::root(&ctx.cfg)));
            if !sync::pulls_by_itself(g, steam) {
                let report = sync::check(ctx, g);
                tell(Told::Checked { game: g, report: &report, up: false });
            }
        }
    }
    reached
}

/// Tell what a sync in the background came to, and what the game is like now
/// when a newer version stayed in the cloud that comes by itself otherwise:
/// nobody would hear of it before playing on from the older saves here.
fn tell_synced(ctx: &Ctx, g: &GameEntry, result: &Result<Outcome>, tell: &dyn Fn(Told)) {
    tell(Told::Synced(g, result));
    if let Ok(Outcome::Skipped { why: Skip::SteamCloudUnsure { .. }, .. }) = result {
        let report = sync::check(ctx, g);
        tell(Told::Checked { game: g, report: &report, up: false });
    }
}

/// Games to look at in the next round, and from when on.
#[derive(Clone, Default)]
pub struct Asker(Arc<Mutex<BTreeMap<String, Instant>>>);

impl Asker {
    /// Look at a game that is open here, `after` a while.
    pub fn ask(&self, key: &str, after: Duration) {
        lock(&self.0).insert(key.to_string(), Instant::now() + after);
    }

    /// The ones to look at now; one that isn't open here any more is let go,
    /// one whose wrapper still has to start it waits.
    fn due(&self, cfg: &AppConfig, up: &HashSet<String>, now: Instant) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        lock(&self.0).retain(|key, at| {
            let Some(g) = cfg.game(key).filter(|_| up.contains(key)) else { return *at > now };
            if *at > now || !mid_game(g) {
                return true;
            }
            out.insert(key.clone());
            false
        });
        out
    }
}

/// Rounds run from a program's loop, each on a thread of its own.
pub struct Background {
    /// Look less often while nothing here needs it.
    sparing: bool,
    not_before: Instant,
    last: Option<Instant>,
    learned: Option<Instant>,
    full: Option<Instant>,
    /// Rounds that may follow soon when the cloud isn't reached.
    tries: u32,
    /// When each game was last seen open.
    up_at: HashMap<String, Instant>,
    bell: Arc<Mutex<Doorbell>>,
    running: Arc<AtomicBool>,
    /// How the last round went.
    reached: Arc<Mutex<Option<bool>>>,
    asker: Asker,
}

impl Background {
    pub fn new(sparing: bool) -> Background {
        Background {
            sparing,
            not_before: Instant::now() + FIRST,
            last: None,
            learned: None,
            full: None,
            tries: TRIES,
            up_at: HashMap::new(),
            bell: Arc::new(Mutex::new(Doorbell::default())),
            running: Arc::new(AtomicBool::new(false)),
            reached: Arc::new(Mutex::new(None)),
            asker: Asker::default(),
        }
    }

    pub fn asker(&self) -> Asker {
        self.asker.clone()
    }

    /// Look soon instead of at the next round: the window came to the front,
    /// the device woke.
    pub fn wake(&mut self, after: Duration) {
        self.last = None;
        self.not_before = Instant::now() + after;
        self.tries = TRIES;
    }

    /// When the next regular round is due.
    fn due(&self, cfg: &AppConfig, up: &HashSet<String>, now: Instant) -> bool {
        let Some(last) = self.last else { return true };
        let every = auto::every(&cfg.cloud);
        let needed = !self.sparing || cfg.games.iter().any(|g| up.contains(&g.key) || auto::on(g));
        let every = match (needed, *lock(&self.reached)) {
            (_, Some(false)) if self.tries > 0 => AGAIN.min(every),
            (true, _) => every,
            (false, _) => IDLE.max(every),
        };
        now - last >= every
    }

    /// Called from the loop. `up`: the games open here; `busy`: the games
    /// being synced; `begin` claims one.
    pub fn tick(
        &mut self,
        cfg: &AppConfig,
        up: &HashSet<String>,
        busy: &dyn Fn(&str) -> bool,
        begin: impl Fn(&str) -> Option<Guard> + Send + 'static,
        tell: impl Fn(Told) + Send + 'static,
    ) {
        let now = Instant::now();
        for key in up {
            self.up_at.insert(key.clone(), now);
        }
        if self.running.load(Ordering::SeqCst) || now < self.not_before || pause::is_paused() || cfg.cloud == CloudConfig::None {
            return;
        }
        let regular = self.due(cfg, up, now);
        let asked = self.asker.due(cfg, up, now);
        if !regular && asked.is_empty() {
            return;
        }
        let again = |at: &mut Option<Instant>, every: Duration| {
            let due = regular && at.is_none_or(|t| now - t >= every);
            if due {
                *at = Some(now);
            }
            due
        };
        let (learn, full) = (again(&mut self.learned, LEARN), again(&mut self.full, FULL));
        if regular {
            self.last = Some(now);
            self.tries = self.tries.saturating_sub(1);
        }
        let quiet = cfg.games.iter().filter(|g| self.up_at.get(&g.key).is_none_or(|t| now - *t >= QUIET) && !busy(&g.key)).map(|g| g.key.clone()).collect();
        let r = Round { up: up.clone(), quiet, regular, learn, full, asked };
        let (cfg, bell, running, reached, asker) = (cfg.clone(), self.bell.clone(), self.running.clone(), self.reached.clone(), self.asker.clone());
        self.running.store(true, Ordering::SeqCst);
        std::thread::spawn(move || {
            let ok = round(&Ctx::from_config(cfg), &bell, &r, &begin, &tell);
            if !ok {
                r.asked.iter().for_each(|k| asker.ask(k, AGAIN));
            }
            *lock(&reached) = Some(ok);
            running.store(false, Ordering::SeqCst);
        });
    }
}
