//! Background watcher (runs while the app sits in the tray):
//! - backs up games that were started without the Steam wrapper, after they exit
//! - recovers when the wrapper was killed before it could upload (e.g. the user
//!   pressed "Stop" in Steam): its running marker is left behind, so we sync
//! - records the playtime of games started without the wrapper, and of
//!   sessions whose wrapper was terminated
//! - syncs Steam screenshots after a game stops, and every 30 minutes
//! - tells the UI when a game stops so statuses refresh
//! - notices `shortcuts.vdf` changes so the UI can flag broken shortcuts
//! - finishes the syncs after playing that a wrapper handed over, and
//!   uploads what waits in the queue (see [`Backlog`])
//! - keeps Steam games that Ludonimbus manages without the wrapper up to
//!   date while they aren't running (see [`Unwrapped`])
//! - on Linux, uploads the saves of a game while it is played
//!   ([`ludonimbus_core::checkpoints`])
//!
//! While syncing is paused ([`ludonimbus_core::pause`]) nothing goes to the
//! cloud from here: the backlog, screenshots and [`Unwrapped`] wait, and a
//! sync after a game keeps the saves in the queue. Once it goes on, the
//! backlog is looked at right away.

use chrono::{DateTime, Utc};
use ludonimbus_core::catchup::{self, Wrapper};
use ludonimbus_core::localapi;
use ludonimbus_core::news::{self, Told};
use ludonimbus_core::notices::{self, Teller};
use ludonimbus_core::played::Sitting;
use ludonimbus_core::playtime::{self, Via};
use ludonimbus_core::snapshot::Trigger;
use ludonimbus_core::steamcloud::{self, Polled};
use ludonimbus_core::sync::{self, Ctx, Outcome, Resolution};
use ludonimbus_core::{checkpoints, config, logger, paths, played, process, spec, steam};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use tauri::{AppHandle, Emitter};
use ts_rs::TS;

#[derive(Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SyncEvent {
    pub key: String,
    pub name: String,
    pub outcome: Option<sync::Outcome>,
    pub error: Option<String>,
}

/// Whether `ludonimbus-run` is currently handling this game (or its marker
/// is being written: see [`catchup::wrapper`]).
pub fn runner_active(key: &str) -> bool {
    catchup::wrapper(key) == Wrapper::Running
}

/// Whether the game is being played: through the launch wrapper, or started
/// any other way (directly, by an emulator, by the Xbox app, by Steam), as
/// core sees it ([`played::Playing`]).
pub fn game_running(g: &config::GameEntry) -> bool {
    played::now(g)
}

fn record_playtime(cfg: &config::AppConfig, g: &config::GameEntry, sitting: &Sitting, until: DateTime<Utc>, via: Via) {
    match playtime::record_sitting(cfg, g, sitting, until, via) {
        Ok(true) => {
            logger::log("watcher", format!("{}: recorded {}s of playtime", g.key, sitting.played(until).num_seconds()));
            // Without auto-sync no save sync follows to upload it.
            if !g.auto_sync {
                let (cfg, key) = (cfg.clone(), g.key.clone());
                std::thread::spawn(move || playtime::upload_quietly(&cfg, &key, |m| logger::log("watcher", m)));
            }
        }
        Ok(false) => {}
        Err(e) => logger::log("watcher", format!("{}: playtime: {e:#}", g.key)),
    }
}

static SCREENSHOTS_BUSY: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Upload / download Steam screenshots of the given games (all linked games
/// when `only` is `None`), skipping games that are running. One run at a time.
pub fn sync_screenshots(app: &AppHandle, only: Option<String>) -> Result<ludonimbus_core::screenshots::Report, String> {
    let _guard = SCREENSHOTS_BUSY.lock().unwrap_or_else(|e| e.into_inner());
    let cfg = config::load().map_err(|e| format!("{e:#}"))?;
    let mut total = ludonimbus_core::screenshots::Report::default();
    if cfg.screenshots == config::ScreenshotMode::Off || ludonimbus_core::pause::is_paused() {
        return Ok(total);
    }
    let cloud = match ludonimbus_core::cloud::open(&cfg) {
        Ok(Some(c)) => c,
        Ok(None) => return Ok(total),
        Err(e) => return Err(format!("{e:#}")),
    };
    let playing = played::Playing::look();
    let log = |m: String| logger::log("screenshots", m);
    let mut last_error = None;
    for g in cfg.games.iter().filter(|g| g.steam.is_some()) {
        if only.as_deref().is_some_and(|k| k != g.key) {
            continue;
        }
        if playing.of(g) {
            continue;
        }
        match ludonimbus_core::screenshots::sync(cloud.files(), &cfg, g, &log) {
            Ok(r) => {
                if r.uploaded + r.downloaded + r.failed > 0 {
                    log(format!("{}: screenshots {r:?}", g.key));
                }
                total.uploaded += r.uploaded;
                total.downloaded += r.downloaded;
                total.failed += r.failed;
            }
            Err(e) => {
                log(format!("{}: screenshot sync failed: {e:#}", g.key));
                last_error = Some(format!("{e:#}"));
            }
        }
    }
    if total.uploaded + total.downloaded > 0 {
        let _ = app.emit("screenshots-changed", only.clone());
    }
    match last_error {
        Some(e) if only.is_some() => Err(e),
        _ => Ok(total),
    }
}

fn sync_screenshots_later(app: &AppHandle, key: &str) {
    let (app, key) = (app.clone(), key.to_string());
    std::thread::spawn(move || {
        // Let the save upload go first.
        std::thread::sleep(Duration::from_secs(15));
        let _ = sync_screenshots(&app, Some(key));
    });
}

fn vdf_stamp(cfg: &config::AppConfig) -> Option<SystemTime> {
    let root = steam::root(cfg)?;
    cfg.games.iter().filter_map(|g| g.steam.as_ref()).filter_map(|l| std::fs::metadata(steam::shortcuts_path(&root, &l.account)).ok()?.modified().ok()).max()
}

/// Sync a game after it ran, on a thread of its own: a slow cloud never
/// holds up noticing other games start and stop, nor their playtime. One
/// sync of a game at a time: when this app syncs it already, this one is
/// noted as owed ([`sync::owe_passive`]) and done after that one
/// ([`Backlog`]). A sync in the background ([`Trigger::Passive`]) only
/// uploads, unless the background keeps the game up to date itself (a
/// Steam game Ludonimbus manages without the wrapper): a newer version in
/// the cloud stays there, the game's status says so, and a notification
/// tells the user while the app is in the tray ([`crate::notify`]).
fn background_sync(app: &AppHandle, cfg: &config::AppConfig, g: &config::GameEntry, why: &str) {
    let Some(busy) = crate::busy::begin(&g.key) else {
        logger::log("watcher", format!("{}: {why}, but a sync is already running; syncing after it", g.key));
        if let Err(e) = sync::owe_passive(&g.key) {
            logger::log("watcher", format!("{}: can't note the sync for later ({e:#})", g.key));
        }
        return;
    };
    logger::log("watcher", format!("{}: {why}, syncing", g.key));
    let (app, cfg, g) = (app.clone(), cfg.clone(), g.clone());
    std::thread::spawn(move || {
        let _busy = busy;
        // Give the game a moment to flush its saves.
        std::thread::sleep(Duration::from_secs(2));
        let ctx = Ctx::from_config(cfg);
        let result = sync::sync(&ctx, &g, Resolution::Auto, Trigger::Passive);
        logger::log("watcher", format!("{}: background sync {:?}", g.key, result.as_ref().map_err(|e| e.to_string())));
        if let Ok(out) = &result {
            crate::notify::after_sync(&app, ctx.cfg.cloud_newer_notifications, &g, out);
        }
        let _ = app.emit(
            "sync-finished",
            SyncEvent { key: g.key.clone(), name: g.name.clone(), outcome: result.as_ref().ok().cloned(), error: result.err().map(|e| format!("{e:#}")) },
        );
    });
}

/// After the device slept: the network takes a moment to come back.
const AFTER_WAKING: Duration = Duration::from_secs(10);
/// A game that started is looked at this long after: its launch wrapper is
/// done by then, mostly.
const AFTER_START: Duration = Duration::from_secs(30);

/// The first look at the backlog after the app starts.
const BACKLOG_FIRST: Duration = Duration::from_secs(10);
/// How often the backlog is looked at while the cloud answers.
const BACKLOG_EVERY: Duration = Duration::from_secs(60);
/// The longest pause while the cloud can't be reached.
const BACKLOG_MAX: Duration = Duration::from_secs(5 * 60);

/// Uploads that wait (docs/archive/plan-v2.md, section 5.5): syncs after playing a
/// launch wrapper handed over when it stopped waiting, and versions in the
/// queue. Looked at shortly after the app starts, then every so often, less
/// often while the cloud can't be reached; a sync handed over just now is
/// done right away. Never for a game that is running or being synced.
struct Backlog {
    next: Instant,
    pause: Duration,
    /// Handed-over syncs tried since the last regular look.
    tried: HashSet<String>,
    /// A pass runs on its own thread.
    running: Arc<AtomicBool>,
    /// How the last pass went: `true` when nothing failed.
    last: Arc<Mutex<Option<bool>>>,
    /// Syncing was paused at the last tick.
    was_paused: bool,
}

impl Backlog {
    fn new() -> Backlog {
        Backlog {
            next: Instant::now() + BACKLOG_FIRST,
            pause: BACKLOG_EVERY,
            tried: HashSet::new(),
            running: Arc::new(AtomicBool::new(false)),
            last: Arc::new(Mutex::new(None)),
            was_paused: false,
        }
    }

    /// Called every tick of the watcher.
    fn tick(&mut self, app: &AppHandle, cfg: &config::AppConfig, playing: &played::Playing) {
        if self.running.load(Ordering::SeqCst) {
            return;
        }
        if let Some(ok) = self.last.lock().ok().and_then(|mut l| l.take()) {
            self.pause = if ok { BACKLOG_EVERY } else { (self.pause * 2).clamp(BACKLOG_EVERY, BACKLOG_MAX) };
            self.next = Instant::now() + self.pause;
        }
        // Paused: nothing goes up. Once it goes on, what waits goes up now.
        if ludonimbus_core::pause::is_paused() {
            self.was_paused = true;
            return;
        }
        if std::mem::take(&mut self.was_paused) {
            logger::log("watcher", "syncing goes on again: uploading what waits");
            self.next = Instant::now();
            self.pause = BACKLOG_EVERY;
            self.tried.clear();
        }
        // Not while it is played or synced: the wrapper's own syncs come first.
        let free = |key: &str| {
            let up = cfg.game(key).is_some_and(|g| playing.without_wrapper(g));
            !runner_active(key) && !up && !crate::busy::is_busy(key) && !sync::sync_running(key)
        };
        let owed: Vec<String> = sync::owed_keys().into_iter().filter(|k| free(k)).collect();
        let regular = Instant::now() >= self.next;
        if !regular && owed.iter().all(|k| self.tried.contains(k)) {
            return;
        }
        let pending: Vec<String> = if regular { sync::pending_keys().into_iter().filter(|k| free(k) && !owed.contains(k)).collect() } else { Vec::new() };
        if regular {
            self.tried.clear();
            self.next = Instant::now() + self.pause;
        }
        self.tried.extend(owed.iter().cloned());
        if owed.is_empty() && pending.is_empty() {
            return;
        }
        self.running.store(true, Ordering::SeqCst);
        let (app, cfg, running, last) = (app.clone(), cfg.clone(), self.running.clone(), self.last.clone());
        std::thread::spawn(move || {
            let ok = backlog_pass(&app, &cfg, &owed, &pending);
            if let Ok(mut l) = last.lock() {
                *l = Some(ok);
            }
            running.store(false, Ordering::SeqCst);
        });
    }
}

/// Finish the handed-over syncs of `owed` and upload what waits for
/// `pending`. `false` when something couldn't be done (the cloud wasn't
/// reached, mostly). Only what changed is told to the UI: a cloud that
/// stays away doesn't show a message every few minutes.
fn backlog_pass(app: &AppHandle, cfg: &config::AppConfig, owed: &[String], pending: &[String]) -> bool {
    let ctx = Ctx::from_config(cfg.clone());
    let cloud = match ctx.cloud() {
        Ok(c) => c,
        Err(e) if ludonimbus_core::cloud::is_not_configured(&e) => return true,
        Err(e) => {
            logger::log("watcher", format!("waiting uploads: no cloud ({e:#})"));
            return false;
        }
    };
    let name = |key: &str| cfg.game(key).map(|g| g.name.clone()).unwrap_or_else(|| key.to_string());
    let mut ok = true;
    for key in owed {
        let Some(_busy) = crate::busy::begin(key) else { continue };
        match sync::finish_owed(&ctx, key) {
            Ok(None) => {}
            Ok(Some(out)) => {
                logger::log("watcher", format!("{key}: post-exit (handed over) {out:?}"));
                if out.is_final() {
                    // What the wrapper would have done after it.
                    if let Some(g) = cfg.game(key) {
                        ludonimbus_core::achievements::after_exit(&ctx, g);
                        crate::notify::after_sync(app, cfg.cloud_newer_notifications, g, &out);
                    }
                    let _ = app.emit("sync-finished", SyncEvent { key: key.clone(), name: name(key), outcome: Some(out), error: None });
                } else {
                    ok = false;
                }
            }
            Err(e) => {
                logger::log("watcher", format!("{key}: post-exit (handed over) failed: {e:#}"));
                ok = false;
            }
        }
    }
    let mut uploaded = false;
    for key in pending {
        let Some(_busy) = crate::busy::begin(key) else { continue };
        match sync::flush_pending(cloud, key) {
            Ok(0) => {}
            Ok(n) => {
                logger::log("watcher", format!("{key}: uploaded {n} waiting versions"));
                uploaded = true;
                let _ = app.emit("sync-finished", SyncEvent { key: key.clone(), name: name(key), outcome: None, error: None });
            }
            Err(e) => {
                logger::log("watcher", format!("{key}: uploading waiting versions failed: {e:#}"));
                ok = false;
            }
        }
    }
    // The other devices notice the new versions by this device's record
    // (`sync::auto::Doorbell`): rewritten once for all of them.
    if uploaded {
        let _ = cloud.put_device(&ludonimbus_core::cloud::device_info(&ctx.cfg));
    }
    ok
}

/// How often Steam games managed without the wrapper are looked at.
const UNWRAPPED_EVERY: Duration = Duration::from_secs(5 * 60);
/// The longest pause while the cloud can't be reached.
const UNWRAPPED_MAX: Duration = Duration::from_secs(30 * 60);
/// With many such games a look takes one request each: never more than
/// one a minute on average.
const UNWRAPPED_EACH: Duration = Duration::from_secs(60);

/// Steam games Ludonimbus manages that don't start through the wrapper
/// (docs/archive/plan-v2.md, section 8.3): nothing syncs before they are played, so
/// every few minutes, while one isn't running or being synced, a newer
/// version in the cloud is pulled ([`steamcloud::poll`], which checks that
/// Steam Cloud is still off first). One listing per game when there is
/// nothing to do; less often with many such games and while the cloud
/// can't be reached, as in [`Backlog`]. After the game, the usual sync of a
/// game that ran outside the wrapper.
struct Unwrapped {
    next: Instant,
    pause: Duration,
    /// The pause the number of games asks for at least.
    floor: Duration,
    running: Arc<AtomicBool>,
    last: Arc<Mutex<Option<bool>>>,
}

impl Unwrapped {
    fn new() -> Unwrapped {
        Unwrapped {
            next: Instant::now() + BACKLOG_FIRST,
            pause: UNWRAPPED_EVERY,
            floor: UNWRAPPED_EVERY,
            running: Arc::new(AtomicBool::new(false)),
            last: Arc::new(Mutex::new(None)),
        }
    }

    /// Called every tick of the watcher.
    fn tick(&mut self, app: &AppHandle, cfg: &config::AppConfig, playing: &played::Playing) {
        if self.running.load(Ordering::SeqCst) {
            return;
        }
        if let Some(ok) = self.last.lock().ok().and_then(|mut l| l.take()) {
            self.pause = if ok { UNWRAPPED_EVERY } else { (self.pause * 2).clamp(UNWRAPPED_EVERY, UNWRAPPED_MAX) };
            self.next = Instant::now() + self.pause.max(self.floor);
        }
        if Instant::now() < self.next || ludonimbus_core::pause::is_paused() {
            return;
        }
        self.next = Instant::now() + self.pause;
        let games: Vec<config::GameEntry> = cfg
            .games
            .iter()
            .filter(|g| g.auto_sync && g.store.as_ref().is_some_and(|s| s.mode == config::StoreMode::Managed && !s.wrapper))
            .filter(|g| !playing.of(g) && !crate::busy::is_busy(&g.key) && !sync::sync_running(&g.key))
            .cloned()
            .collect();
        if games.is_empty() {
            return;
        }
        self.floor = UNWRAPPED_EVERY.max(UNWRAPPED_EACH * games.len() as u32);
        self.next = Instant::now() + self.pause.max(self.floor);
        self.running.store(true, Ordering::SeqCst);
        let (app, cfg, running, last) = (app.clone(), cfg.clone(), self.running.clone(), self.last.clone());
        std::thread::spawn(move || {
            let ctx = Ctx::from_config(cfg);
            let mut ok = true;
            for g in &games {
                let Some(_busy) = crate::busy::begin(&g.key) else { continue };
                match steamcloud::poll(&ctx, g) {
                    Ok(Polled::Nothing) => {}
                    Ok(Polled::Offline) => ok = false,
                    Ok(Polled::Demoted(_)) => {
                        logger::log("watcher", format!("{}: Steam Cloud is on again; backup only from now on", g.key));
                        let _ = app.emit("library-changed", ());
                    }
                    Ok(Polled::Synced(out)) => {
                        logger::log("watcher", format!("{}: background sync (no wrapper) {out:?}", g.key));
                        if !out.is_final() {
                            ok = false;
                        }
                        crate::notify::after_sync(&app, ctx.cfg.cloud_newer_notifications, g, &out);
                        let _ = app.emit("sync-finished", SyncEvent { key: g.key.clone(), name: g.name.clone(), outcome: Some(out), error: None });
                    }
                    Err(e) => {
                        logger::log("watcher", format!("{}: background sync (no wrapper) failed: {e:#}", g.key));
                        ok = false;
                    }
                }
            }
            if let Ok(mut l) = last.lock() {
                *l = Some(ok);
            }
            running.store(false, Ordering::SeqCst);
        });
    }
}

/// Games 「同步」 was chosen for inside Steam: handed over once they have
/// ended ([`steamcloud::finish_wanted`]).
#[derive(Default)]
struct Wanted {
    tries: Arc<Mutex<steamcloud::Wanted>>,
    running: Arc<AtomicBool>,
}

impl Wanted {
    /// Called every tick of the watcher.
    fn tick(&self, app: &AppHandle, cfg: &config::AppConfig) {
        let due = !ludonimbus_core::pause::is_paused() && !self.tries.lock().unwrap_or_else(|e| e.into_inner()).due(cfg).is_empty();
        if !due || self.running.swap(true, Ordering::SeqCst) {
            return;
        }
        let (app, cfg, tries, running) = (app.clone(), cfg.clone(), self.tries.clone(), self.running.clone());
        std::thread::spawn(move || {
            let begin = |key: &str| crate::busy::begin(key).map(|g| Box::new(g) as localapi::Guard);
            for (key, result) in steamcloud::finish_wanted(&Ctx::from_config(cfg), &tries, &steamcloud::plugin_hands, &begin) {
                logger::log("watcher", format!("{key}: switched to sync: {:?}", result.map(|_| ()).map_err(|e| format!("{e:#}"))));
                let _ = app.emit("library-changed", ());
            }
            running.store(false, Ordering::SeqCst);
        });
    }
}

/// Look for news now instead of at the next round (the window came to the
/// front).
static AUTO_WAKE: AtomicBool = AtomicBool::new(false);

/// Ask the background to look for the other devices' news now.
pub fn wake_auto_pull() {
    AUTO_WAKE.store(true, Ordering::SeqCst);
}

/// What the rounds of [`news`] tell: the window and the tray
/// ([`crate::notify`]).
fn hear(app: &AppHandle, notify: bool, told: Told) {
    match told {
        Told::Choices => {
            let _ = app.emit("library-changed", ());
        }
        Told::Synced(g, Ok(out)) => {
            match out {
                Outcome::Pulled { device, .. } => crate::notify::auto_pulled(app, notify, g, device),
                _ => crate::notify::after_sync(app, notify, g, out),
            }
            if !matches!(out, Outcome::UpToDate | Outcome::NothingToSave) {
                let _ = app.emit("sync-finished", SyncEvent { key: g.key.clone(), name: g.name.clone(), outcome: Some(out.clone()), error: None });
            }
        }
        Told::Synced(_, Err(_)) => {}
        // Another device moved on: the tray says so (once per version).
        Told::Checked { game, report, up } => {
            sync::note_check(&game.key, report);
            if up {
                crate::notify::while_open(app, notify, game, report);
            } else {
                crate::notify::after_check(app, notify, game, report);
            }
        }
    }
}

pub fn spawn(app: AppHandle) {
    // Games Steam installed since: backed up by themselves when the user
    // asked for that (Settings → Steam); and games that got saves in an
    // emulator whose new games join by themselves (its panel in the
    // library); and the list of the games this device has, for the other
    // devices (`presence`). Shortly after start, then every ten minutes.
    // Only Steam's app manifests, the platforms' records and the emulators'
    // own folders are read.
    let steam_app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(90));
        loop {
            if let Ok(cfg) = config::load() {
                // Newer game rules first: a game may be in them.
                ludonimbus_core::rulepack::update_now_and_then(&cfg);
                let steam = steamcloud::backup_new(&cfg).iter().any(|d| d.error.is_none());
                let emulators = !ludonimbus_core::emulibrary::add_new_games(&cfg, &ludonimbus_core::emulibrary::Outside::here()).is_empty();
                if steam || emulators {
                    let _ = steam_app.emit("library-changed", ());
                }
            }
            // The Xbox account's games and play time: read again once an
            // hour while signed in; newly matched games get their
            // achievements linked.
            match ludonimbus_core::xboxlive::refresh_now_and_then() {
                Ok(true) => crate::commands::accounts::after_refresh(Ok(ludonimbus_core::xboxlive::cache()), &steam_app),
                Ok(false) => {}
                Err(e) => logger::log("watcher", format!("reading the Xbox account failed: {e:#}")),
            }
            // Epic's play time: the same, once an hour while signed in.
            match ludonimbus_core::epicaccount::refresh_now_and_then() {
                Ok(true) => crate::commands::accounts::read_play_time(&steam_app),
                Ok(false) => {}
                Err(e) => logger::log("watcher", format!("reading the Epic account failed: {e:#}")),
            }
            // Which games this device has, for the other devices: written
            // when it changed (at most every ten minutes) or a day passed.
            if let Ok(ctx) = Ctx::load() {
                if let Err(e) = ludonimbus_core::presence::refresh_own(&ctx) {
                    logger::log("watcher", format!("writing which games this device has failed: {e:#}"));
                }
            }
            std::thread::sleep(Duration::from_secs(10 * 60));
        }
    });
    // Screenshots: catch up shortly after start, then every 30 minutes.
    let shots_app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(60));
        loop {
            let _ = sync_screenshots(&shots_app, None);
            std::thread::sleep(Duration::from_secs(30 * 60));
        }
    });
    std::thread::spawn(move || {
        // Games currently running → whether the Steam wrapper was handling them.
        let mut running: HashMap<String, bool> = HashMap::new();
        // Since when games started outside the wrapper are played.
        let mut seen_at: HashMap<String, Sitting> = HashMap::new();
        // Those Steam said it runs: it counts their time too.
        let mut by_steam: HashSet<String> = HashSet::new();
        // Games whose real game process (`waitFor`) is up, for upload-on-game-exit.
        let mut game_procs: HashSet<String> = HashSet::new();
        let mut last_vdf: Option<SystemTime> = None;
        let wanted = Wanted::default();
        let mut backlog = Backlog::new();
        let mut unwrapped = Unwrapped::new();
        let mut news = news::Background::new(false);
        let mut tick: u64 = 0;
        let mut checkpoints = checkpoints::Background::default();
        let mut teller = Teller::default();
        loop {
            let slept = process::rest(Duration::from_secs(3));
            seen_at.values_mut().for_each(|s| s.slept(slept));
            tick += 1;
            let Ok(cfg) = config::load() else { continue };
            let playing = played::Playing::look();
            let mut changed = false;

            for g in &cfg.games {
                let runner = catchup::wrapper(&g.key);
                let game_up = playing.without_wrapper(g);
                let eff = spec::effective(g);
                let game_proc_up = eff.wait_for.iter().any(|n| playing.runs(n));
                let game_proc_ended = if game_proc_up {
                    game_procs.insert(g.key.clone());
                    false
                } else {
                    game_procs.remove(&g.key)
                };
                if runner == Wrapper::Running || game_up {
                    // Started outside Steam, launcher still open, game closed.
                    if game_proc_ended && eff.upload_on_game_exit && g.auto_sync && runner != Wrapper::Running && running.get(&g.key) == Some(&false) {
                        background_sync(&app, &cfg, g, "game process exited while the launcher is still open");
                        changed = true;
                    }
                    let started = !running.contains_key(&g.key);
                    let since = seen_at.entry(g.key.clone()).or_insert_with(|| Sitting::new(Utc::now())).since;
                    if playing.by_steam(g) {
                        by_steam.insert(g.key.clone());
                    }
                    let wrapped = running.entry(g.key.clone()).or_insert(false);
                    if runner == Wrapper::Running {
                        *wrapped = true;
                    }
                    if started {
                        changed = true;
                        if !*wrapped {
                            logger::log("watcher", format!("{}: started outside the Steam wrapper", g.key));
                            // What Steam Cloud brought, before the game writes.
                            let g = g.clone();
                            std::thread::spawn(move || sync::note_start(&g, since));
                        }
                    }
                    continue;
                }
                // Not running any more.
                let was = running.remove(&g.key);
                let first_seen = seen_at.remove(&g.key);
                let via = if by_steam.remove(&g.key) { Via::Steam } else { Via::Direct };
                // It ran at the last look, and that was a moment ago.
                let just_ended = was.is_some() && slept.is_zero();
                if let Wrapper::Gone { sitting, until } = runner {
                    changed = true;
                    // Claimed by renaming it first, as `catchup::stale_runners`
                    // does: a launch wrapper finishing the same session (it
                    // does when it finds no tray app) leaves it alone then.
                    // When another program has it, that one finishes it.
                    let marker = paths::running_dir().join(format!("{}.json", g.key));
                    let claimed = marker.with_extension("claimed");
                    if std::fs::rename(&marker, &claimed).is_err() {
                        continue;
                    }
                    if let Some(s) = sitting {
                        if just_ended {
                            sync::note_end_soon(g, s.since);
                        }
                        record_playtime(&cfg, g, &s, until, Via::Steam);
                    }
                    let _ = std::fs::remove_file(&claimed);
                    sync_screenshots_later(&app, &g.key);
                    if g.auto_sync {
                        background_sync(&app, &cfg, g, "the Steam wrapper was terminated before it finished");
                    }
                } else if let Some(wrapped) = was {
                    changed = true;
                    if let (false, Some(s)) = (wrapped, first_seen) {
                        if just_ended {
                            sync::note_end_soon(g, s.since);
                        }
                        record_playtime(&cfg, g, &s, Utc::now(), via);
                    }
                    if !wrapped && g.auto_sync {
                        background_sync(&app, &cfg, g, "game started outside the Steam wrapper has exited");
                    }
                    let _ = app.emit("game-stopped", g.key.clone());
                    sync_screenshots_later(&app, &g.key);
                }
            }

            let outside = |k: &String| running.get(k) == Some(&false);
            sync::note_looked(seen_at.iter().filter(|(k, _)| outside(k)).map(|(k, s)| (k.as_str(), s.since)));

            // Uploads while a game is played, where that is done (Linux).
            let up = cfg.games.iter().filter_map(|g| Some((g.clone(), catchup::runner_sitting(&g.key).or_else(|| seen_at.get(&g.key).copied())?)));
            let told = {
                let (app, asker) = (app.clone(), news.asker());
                move |key: &str, r: &anyhow::Result<sync::Kept>| match r {
                    Ok(sync::Kept::Uploaded) => {
                        let _ = app.emit("sync-finished", SyncEvent { key: key.to_string(), name: String::new(), outcome: None, error: None });
                    }
                    // The cloud has something else: what, and is it told?
                    Ok(sync::Kept::Held) => asker.ask(key, Duration::ZERO),
                    _ => {}
                }
            };
            checkpoints.tick(&cfg, up, |key| crate::busy::begin(key).map(|g| Box::new(g) as localapi::Guard), told);

            wanted.tick(&app, &cfg);
            backlog.tick(&app, &cfg, &playing);
            unwrapped.tick(&app, &cfg, &playing);
            if AUTO_WAKE.swap(false, Ordering::SeqCst) {
                news.wake(Duration::ZERO);
            } else if !slept.is_zero() {
                news.wake(AFTER_WAKING);
            }
            let open: HashSet<String> = cfg.games.iter().filter(|g| playing.of(g)).map(|g| g.key.clone()).collect();
            teller.begin();
            for key in teller.started(&open) {
                news.asker().ask(&key, AFTER_START);
            }
            let (hearing, notify) = (app.clone(), cfg.cloud_newer_notifications);
            news.tick(
                &cfg,
                &open,
                &|key| crate::busy::is_busy(key) || sync::sync_running(key),
                |key| crate::busy::begin(key).map(|g| Box::new(g) as localapi::Guard),
                move |t| hear(&hearing, notify, t),
            );
            // In Game Mode with the app open: what the agent would tell there.
            if cfg!(target_os = "linux") && notices::plugin_here() && !ludonimbus_core::pause::is_paused() {
                teller.look(&cfg, &open);
            }

            if tick.is_multiple_of(5) {
                let stamp = vdf_stamp(&cfg);
                if stamp != last_vdf {
                    if last_vdf.is_some() {
                        changed = true;
                    }
                    last_vdf = stamp;
                }
            }
            if changed {
                let _ = app.emit("library-changed", ());
            }
        }
    });
}
