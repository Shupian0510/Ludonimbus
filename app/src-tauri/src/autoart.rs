//! Artwork picked automatically in the background
//! (`ludonimbus_core::autoart::sweep`, and `sweep_cloud` for the games only
//! the cloud has, such as a game a Switch backed up by itself): when the
//! app starts, after games are added, when a SteamGridDB key is saved,
//! after the cloud's list is fetched, and now and then while the library is
//! shown. Never in the way of adding a game; what fails is in the log. The
//! window shows the library again when a game's artwork changed.

use ludonimbus_core::{autoart, cloud, config, savelib, steamart};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

static APP: OnceLock<AppHandle> = OnceLock::new();
/// A round runs.
static RUNNING: AtomicBool = AtomicBool::new(false);
/// Asked again while a round ran: one more round.
static AGAIN: AtomicBool = AtomicBool::new(false);
static LAST: Mutex<Option<Instant>> = Mutex::new(None);
/// The library page asks at most this often.
const EVERY: Duration = Duration::from_secs(60);

pub fn init(app: AppHandle) {
    let _ = APP.set(app);
    kick();
}

/// Look for games that need artwork now: one round at a time, and one more
/// when asked during a round.
pub fn kick() {
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    AGAIN.store(true, Ordering::SeqCst);
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| loop {
        while AGAIN.swap(false, Ordering::SeqCst) {
            round();
        }
        RUNNING.store(false, Ordering::SeqCst);
        // Asked between the last look and now: go on, unless another
        // thread already does.
        if !AGAIN.load(Ordering::SeqCst) || RUNNING.swap(true, Ordering::SeqCst) {
            break;
        }
    });
}

/// [`kick`], at most once a minute (the library page asks often).
pub fn kick_now_and_then() {
    let due = LAST.lock().unwrap_or_else(|e| e.into_inner()).is_none_or(|t| t.elapsed() > EVERY);
    if due {
        kick();
    }
}

fn round() {
    let Ok(cfg) = config::load() else { return };
    let src = autoart::Live::new(&cfg);
    let mut changed = autoart::sweep(&cfg, || cloud::open(&cfg).ok().flatten(), &src, &steamart::Live);
    // The games only the cloud has, from this PC's copy of its list.
    let cached = savelib::cached(&cfg);
    if cached.games.iter().any(|c| cfg.game(&c.key).is_none()) {
        if let Ok(Some(c)) = cloud::open(&cfg) {
            let family = savelib::index(&cfg, &cached.games);
            changed.extend(autoart::sweep_cloud(&cfg, &c, &cached.games, &family, &src));
        }
    }
    if !changed.is_empty() {
        if let Some(app) = APP.get() {
            let _ = app.emit("library-changed", ());
        }
    }
}
