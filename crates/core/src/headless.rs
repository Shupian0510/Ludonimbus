//! Ludonimbus without a window, for Steam Deck Game Mode and other screens
//! without a desktop (docs/archive/plan-platforms.md §2.1): what `ludonimbus-agent`
//! runs, and the app with `--agent` ([`crate::service::AGENT_ARG`]), which
//! is what the user service of an AppImage on its own starts. Run by
//! `systemd --user` (see [`crate::service`] and `scripts/install-linux.sh`).
//!
//! - The local API for the Decky plugin (and the Millennium plugin on a
//!   Linux desktop without the tray app): the same server as the app's,
//!   [`crate::localapi`]. Without a window it has no "open in Ludonimbus"
//!   and no game backups; achievements are read but not watched, so no
//!   unlock events come from here. See docs/steam-plugin.md.
//! - The tray app's background work: finishing the sessions of launch
//!   wrappers that were terminated, uploading screenshots, the Switch's LAN
//!   connection, and the uploads that wait ([`backlog`]): the syncs after
//!   playing a wrapper handed over, and the versions in the queue (made
//!   while the cloud couldn't be reached or syncing was paused), every few
//!   minutes and right after syncing goes on again.
//! - The saves of a game that is being played, uploaded a while after it
//!   saved and before the device sleeps ([`crate::checkpoints`]).
//! - The other devices' news ([`crate::news`]: online auto-sync, a game open
//!   here that another device moved on), and what the user is told inside
//!   Steam ([`crate::notices`]).
//! - Games played without the launch wrapper (games Steam installed, mostly:
//!   Game Mode starts them itself): their sessions and the sync after each
//!   ([`follow`]), by what the Steam plugin says Steam runs and by the
//!   running programs, keeping Steam games Ludonimbus manages without it up to
//!   date ([`steamcloud::poll`]), and backing up the games Steam installs
//!   from now on when the user asked for that ([`steamcloud::backup_new`]).
//! - While syncing is paused ([`crate::pause`]) nothing goes to the cloud
//!   from here: no backlog, no screenshots; a terminated wrapper's session is
//!   recorded and its saves wait in the queue.
//!
//! It steps aside while the desktop app runs: the app writes its own
//! `agent.json` and its watcher does the same work. In DroidDeck, where the
//! Decky plugin runs it, it goes on as the newer version once an update took
//! this one's place ([`crate::droiddeck`]).

use crate::catchup::Wrapper;
use crate::checkpoints;
use crate::config::{AppConfig, GameEntry, StoreMode};
use crate::localapi::plugin::Running;
use crate::localapi::{self, Busy, Guard, Host};
use crate::news::{self, Told};
use crate::notices::{self, Kind, Teller};
use crate::played::{Played, Playing, Signs, Sitting};
use crate::playtime;
use crate::state;
use crate::steamcloud::{self, Polled, Wanted};
use crate::sync::{self, Ctx, Kept};
use crate::{catchup, config, logger, pause, process, tr};
use chrono::Utc;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// How often the uploads that wait are looked at.
const BACKLOG_EVERY: Duration = Duration::from_secs(3 * 60);
/// How often the running programs are looked at ([`follow`]) while nobody
/// says what Steam runs, and while a plugin does: then only a game started
/// outside Steam is known by its programs.
const PROGRAMS_EVERY: Duration = Duration::from_secs(15);
const PROGRAMS_BESIDE_STEAM: Duration = Duration::from_secs(60);
/// How often this looks at anything.
const TICK: Duration = Duration::from_secs(5);
/// After the device slept: the network takes a moment to come back.
const AFTER_WAKING: Duration = Duration::from_secs(10);
/// A game that started is looked at this long after: its launch wrapper is
/// done by then, mostly.
const AFTER_START: Duration = Duration::from_secs(30);
/// How often Steam's games are looked at ([`steam_games`]).
const STEAM_EVERY: Duration = Duration::from_secs(10 * 60);

fn log(msg: impl AsRef<str>) {
    logger::log("agent", msg);
}

/// The local API's host without a window: the games this process syncs.
struct Headless {
    busy: Busy,
    played: Arc<Mutex<Played>>,
}

impl Host for Headless {
    fn begin(&self, key: &str) -> Option<Guard> {
        self.busy.begin(key)
    }

    fn is_busy(&self, key: &str) -> bool {
        self.busy.is_busy(key)
    }

    fn sitting(&self, key: &str) -> Option<Sitting> {
        catchup::runner_sitting(key).or_else(|| lock(&self.played).sitting(key))
    }
}

/// A lock whose data stays valid when a thread panicked while holding it.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Uploads that wait, as the tray app's watcher does them: finish the syncs
/// after playing that launch wrappers handed over, then upload the versions
/// in the queue. Never for a game that is being played or synced. `false`
/// when something couldn't be done (the cloud wasn't reached, mostly).
fn backlog(busy: &Busy, cfg: &AppConfig) -> bool {
    let ctx = Ctx::from_config(cfg.clone());
    let cloud = match ctx.cloud() {
        Ok(c) => c,
        Err(e) if crate::cloud::is_not_configured(&e) => return true,
        Err(e) => {
            log(format!("waiting uploads: no cloud ({e:#})"));
            return false;
        }
    };
    let playing = Playing::look();
    let free = |key: &str| {
        let up = cfg.game(key).is_some_and(|g| playing.without_wrapper(g));
        catchup::runner_phase(key).is_none() && !up && !busy.is_busy(key) && !sync::sync_running(key)
    };
    let mut ok = true;
    let owed: Vec<String> = sync::owed_keys().into_iter().filter(|k| free(k)).collect();
    for key in &owed {
        if pause::is_paused() {
            return ok;
        }
        let Some(_busy) = busy.begin(key) else { continue };
        match sync::finish_owed(&ctx, key) {
            Ok(None) => {}
            Ok(Some(out)) => {
                log(format!("{key}: post-exit (handed over) {out:?}"));
                if out.is_final() {
                    if let Some(g) = cfg.game(key) {
                        crate::achievements::after_exit(&ctx, g);
                    }
                } else {
                    ok = false;
                }
            }
            Err(e) => {
                log(format!("{key}: post-exit (handed over) failed: {e:#}"));
                // Why, for the panel and the notice.
                let _ = state::update_game(key, |s| s.last_error = Some(format!("{e:#}")));
                ok = false;
            }
        }
    }
    for key in sync::pending_keys().into_iter().filter(|k| free(k) && !owed.contains(k)) {
        if pause::is_paused() {
            return ok;
        }
        let Some(_busy) = busy.begin(&key) else { continue };
        match sync::flush_pending(cloud, &key) {
            Ok(0) => {}
            Ok(n) => log(format!("{key}: uploaded {n} waiting versions")),
            Err(e) => {
                log(format!("{key}: uploading waiting versions failed: {e:#}"));
                ok = false;
            }
        }
    }
    ok
}

/// Follows the games being played without the launch wrapper ([`Played`])
/// and does what is due. The sync after playing is owed from the moment a
/// game is seen ([`sync::owe_passive`]): Game Mode, and DroidDeck's session,
/// may end this process together with the game, and the next one then does
/// it. `programs`: look at the running programs too. `true` when a game
/// ended whose sync is owed now.
fn follow(played: &mut Played, cfg: &AppConfig, steam: &Running, programs: bool) -> bool {
    if cfg.games.is_empty() {
        return false;
    }
    let procs = if programs { process::process_names() } else { Vec::new() };
    let runs = |g: &GameEntry| catchup::watch_names(g).iter().any(|n| procs.contains(n));
    let signs =
        Signs { wrapper: &|key| catchup::wrapper(key) == Wrapper::Running, steam: &|g| steam.says(g), program: if programs { Some(&runs) } else { None } };
    let look = played.look(&cfg.games, Utc::now(), &signs);
    for key in &look.started {
        log(format!("{key}: started without the launch wrapper"));
        if cfg.game(key).is_some_and(|g| g.auto_sync) {
            if let Err(e) = sync::owe_passive(key) {
                log(format!("{key}: can't note the sync for later ({e:#})"));
            }
        }
        // What the saves are, before the game writes.
        if let (Some(g), Some(sitting)) = (cfg.game(key), played.sitting(key)) {
            sync::note_start_soon(cfg, g, sitting.since);
        }
    }
    for (g, sitting) in look.just_ended().filter_map(|(key, sitting)| Some((cfg.game(key)?, sitting))) {
        sync::note_end_soon(g, sitting);
    }
    for (key, sitting, via) in &look.ended {
        log(format!("{key}: ended, after {}s", sitting.played(Utc::now()).num_seconds()));
        if let Some(g) = cfg.game(key) {
            if let Err(e) = playtime::record_sitting(cfg, g, sitting, Utc::now(), *via) {
                log(format!("{key}: playtime: {e:#}"));
            }
        }
    }
    sync::note_looked(played.unwrapped());
    if !(look.started.is_empty() && look.ended.is_empty()) {
        localapi::changes::notify();
    }
    look.ended.iter().any(|(k, _, _)| sync::is_owed(k))
}

/// Steam's games, as the tray app keeps them: the ones installed since are
/// added when the user asked for that, and a newer version in the cloud is
/// taken for the ones Ludonimbus manages without the launch wrapper. Newer
/// game rules first: a game that can't be added yet may be in them.
fn steam_games(busy: &Busy, cfg: &AppConfig) {
    crate::rulepack::update_now_and_then(cfg);
    if steamcloud::backup_new(cfg).iter().any(|d| d.error.is_none()) {
        localapi::changes::notify();
    }
    if pause::is_paused() {
        return;
    }
    let ctx = Ctx::from_config(cfg.clone());
    for g in cfg.games.iter().filter(|g| g.auto_sync && g.store.as_ref().is_some_and(|s| s.mode == StoreMode::Managed && !s.wrapper)) {
        // Not one that was played and isn't synced yet: that comes first.
        if sync::is_owed(&g.key) || sync::sync_running(&g.key) {
            continue;
        }
        let Some(_busy) = busy.begin(&g.key) else { continue };
        match steamcloud::poll(&ctx, g) {
            Ok(Polled::Nothing) => {}
            Ok(Polled::Offline) => return,
            Ok(Polled::Demoted(_)) => {
                log(format!("{}: Steam Cloud is on again; backup only from now on", g.key));
                notices::push(
                    Kind::Store,
                    g,
                    tr!("Steam 云存档又打开了，之后只备份它的存档。", "Steam Cloud is on again; from now on its saves are only backed up."),
                );
            }
            Ok(Polled::Synced(out)) => log(format!("{}: background sync (no wrapper) {out:?}", g.key)),
            Err(e) => log(format!("{}: background sync (no wrapper) failed: {e:#}", g.key)),
        }
    }
}

/// What the rounds of [`news`] tell: the panels show it; a game that is open
/// here while another device moved on is said at once, where that is on
/// (`notices_on`).
fn hear(t: Told, notices_on: bool) {
    if let Told::Checked { game, report, up } = t {
        sync::note_check(&game.key, report);
        if let Some((id, text)) = notices::newer_elsewhere(game, report).filter(|_| up && notices_on) {
            if notices::once(format!("open:{}", game.key), &id) {
                log(format!("{}: {text}", game.key));
                notices::push(Kind::Newer, game, text);
            }
        }
    }
    localapi::changes::notify();
}

/// What names the process the service belongs to: it stops when that one is
/// gone (Decky's plugin starts it where there is no systemd).
pub const PARENT_ARG: &str = "--parent";

/// The process named by [`PARENT_ARG`] in the program's arguments.
pub fn parent_arg(args: impl Iterator<Item = String>) -> Option<u32> {
    let args: Vec<String> = args.collect();
    args.iter().position(|a| a == PARENT_ARG).and_then(|i| args.get(i + 1)?.parse().ok())
}

/// Run the background service: forever (while the process `parent` is
/// there, when given), or with `once` only the sessions of terminated
/// launch wrappers and back. Call [`crate::paths::use_host_folders`] first.
pub fn run(once: bool, parent: Option<u32>) {
    log(format!("ludonimbus-agent {} starting", crate::APP_VERSION));
    #[cfg(unix)]
    if let Err(e) = crate::paths::install_runner() {
        log(format!("could not install the launch wrapper: {e}"));
    }
    if once {
        if let Ok(cfg) = config::load() {
            catchup::stale_runners(&cfg, None, &|m| log(m));
        }
        return;
    }
    // Started by Decky's plugin, beside games: syncing yields the CPU to them
    // (the service's unit says so for systemd).
    #[cfg(unix)]
    if parent.is_some() {
        // Not `nice`, which adds up when it starts itself over (below).
        // SAFETY: only this process's own priority.
        unsafe { libc::setpriority(libc::PRIO_PROCESS as _, 0, 10) };
    }
    let busy = Busy::default();
    let played = Arc::new(Mutex::new(Played::default()));
    let server = match localapi::start(Headless { busy: busy.clone(), played: played.clone() }) {
        Ok(s) => s,
        Err(e) => {
            log(format!("{e:#}"));
            std::process::exit(1);
        }
    };
    log(format!("local API listening on 127.0.0.1:{}", server.port()));
    // As the desktop app does at start: the games whose Steam shortcut goes
    // through Ludonimbus already and that don't say so, and save locations
    // from Ludusavi's database for the games it finds the saves of, so
    // restores here are checked against them too.
    std::thread::spawn(|| {
        if let Err(e) = crate::wrapped::relink(None) {
            log(format!("linking Steam shortcuts failed: {e:#}"));
        }
        if let Err(e) = crate::games::refresh_ludusavi_saves(None) {
            log(format!("the save locations from Ludusavi's database were not updated: {e:#}"));
        }
    });

    let me = std::process::id();
    let mut last_shots = Instant::now() - Duration::from_secs(25 * 60);
    let mut nx: Option<crate::nxlan::Server> = None;
    let mut next_backlog = Instant::now() + Duration::from_secs(20);
    let backlog_running = Arc::new(AtomicBool::new(false));
    let mut checkpoints = checkpoints::Background::default();
    let mut news = news::Background::new(true);
    let mut told = Teller::default();
    let mut next_programs = Instant::now();
    let mut next_steam = Instant::now() + Duration::from_secs(90);
    let steam_running = Arc::new(AtomicBool::new(false));
    let wanted = Arc::new(Mutex::new(Wanted::default()));
    let wanted_running = Arc::new(AtomicBool::new(false));
    let mut was_paused = pause::is_paused();
    let mut own = crate::droiddeck::Own::look();
    loop {
        if let Some(p) = parent.filter(|p| !std::path::Path::new(&format!("/proc/{p}")).exists()) {
            log(format!("stopping: process {p}, which started it, is gone"));
            return;
        }
        // DroidDeck: an update took this version's place. Not in the middle
        // of something, nor while a game is followed here.
        if let Some(o) = own.as_ref().filter(|o| o.replaced()) {
            let working = [&backlog_running, &steam_running, &wanted_running].iter().any(|r| r.load(Ordering::SeqCst));
            let playing = lock(&played).keys().next().is_some();
            if !working && !playing && busy.is_idle() && !crate::lockfile::held_by(&crate::paths::locks_dir(), me) {
                log("another version took this one's place: going on as that one");
                // It is this same process: it would take the file for its own.
                localapi::remove_agent_file();
                log(format!("that didn't start: {:#}", o.start_over()));
                own = None;
            }
        }
        // The desktop app runs: it does all of this itself.
        let owner = localapi::live_owner();
        let app_runs = owner.is_some_and(|p| p != me);
        if owner.is_none() {
            match server.publish() {
                Ok(()) => log("published the local API in agent.json"),
                Err(e) => log(format!("could not write agent.json: {e:#}")),
            }
        }
        // The Switch client's LAN connection: here while the app doesn't run.
        let nx_on = config::load().map(|c| c.nx_lan).unwrap_or(false);
        if nx_on && !app_runs {
            if nx.is_none() {
                match crate::nxlan::start(|m| logger::log("nx", m)) {
                    Ok(s) => nx = Some(s),
                    Err(e) => log(format!("Switch connection: {e:#}")),
                }
            }
        } else {
            nx = None;
        }
        let paused = pause::is_paused();
        if !app_runs {
            if let Ok(cfg) = config::load() {
                // What there was before is known; what is found from here on is news.
                told.begin();
                catchup::stale_runners(&cfg, None, &|m| log(m));
                let steam = Running::load();
                let programs = Instant::now() >= next_programs;
                if programs {
                    next_programs = Instant::now() + if steam.says_something() { PROGRAMS_BESIDE_STEAM } else { PROGRAMS_EVERY };
                }
                if follow(&mut lock(&played), &cfg, &steam, programs) {
                    // Once the game has written its saves.
                    next_backlog = next_backlog.min(Instant::now() + Duration::from_secs(5));
                }
                // Read only when it is time for a look.
                let playing = cfg.games.iter().filter_map(|g| Some((g.clone(), catchup::runner_sitting(&g.key).or_else(|| lock(&played).sitting(&g.key))?)));
                let (begin, asker) = (busy.clone(), news.asker());
                let done = move |key: &str, r: &anyhow::Result<Kept>| match r {
                    Ok(Kept::Uploaded) => localapi::changes::notify(),
                    // The cloud has something else: what, and is it told?
                    Ok(Kept::Held) => asker.ask(key, Duration::ZERO),
                    _ => {}
                };
                checkpoints.tick(&cfg, playing, move |key| begin.begin(key), done);
                // The other devices' news, and what to tell inside Steam.
                let up: HashSet<String> = lock(&played).keys().map(str::to_string).collect();
                for key in told.started(&up) {
                    news.asker().ask(&key, AFTER_START);
                }
                let begin = busy.clone();
                let notices_on = cfg.cloud_newer_notifications;
                news.tick(&cfg, &up, &|key| busy.is_busy(key) || sync::sync_running(key), move |key| begin.begin(key), move |t| hear(t, notices_on));
                if !paused {
                    told.look(&cfg, &up);
                }
                if Instant::now() >= next_steam && !steam_running.swap(true, Ordering::SeqCst) {
                    next_steam = Instant::now() + STEAM_EVERY;
                    let (busy, running, cfg) = (busy.clone(), steam_running.clone(), cfg.clone());
                    std::thread::spawn(move || {
                        steam_games(&busy, &cfg);
                        running.store(false, Ordering::SeqCst);
                    });
                }
                // Games 「同步」 was chosen for inside Steam, once they ended.
                let due = !paused && !lock(&wanted).due(&cfg).is_empty();
                if due && !wanted_running.swap(true, Ordering::SeqCst) {
                    let (busy, running, wanted, cfg) = (busy.clone(), wanted_running.clone(), wanted.clone(), cfg.clone());
                    std::thread::spawn(move || {
                        let ctx = Ctx::from_config(cfg);
                        for (key, result) in steamcloud::finish_wanted(&ctx, &wanted, &steamcloud::plugin_hands, &|key| busy.begin(key)) {
                            log(format!("{key}: switched to sync: {:?}", result.as_ref().map(|_| ()).map_err(|e| format!("{e:#}"))));
                            if let (Err(e), Some(g)) = (&result, ctx.cfg.game(&key)) {
                                notices::push(Kind::Store, g, tr!("没有改成同步：{}", "Not switched to sync: {}", steamcloud::plain(e)));
                            }
                            localapi::changes::notify();
                        }
                        running.store(false, Ordering::SeqCst);
                    });
                }
                if !paused && last_shots.elapsed() > Duration::from_secs(30 * 60) {
                    last_shots = Instant::now();
                    for g in cfg.games.iter().filter(|g| g.steam.is_some()) {
                        catchup::screenshots(&cfg, &g.key, &|m| log(m));
                    }
                }
                // What waits goes up right after syncing goes on again, and
                // every few minutes; one pass at a time, on its own thread.
                let resumed = was_paused && !paused;
                if !paused && (resumed || Instant::now() >= next_backlog) && !backlog_running.swap(true, Ordering::SeqCst) {
                    next_backlog = Instant::now() + BACKLOG_EVERY;
                    if resumed {
                        log("syncing goes on again: uploading what waits");
                    }
                    let (busy, running) = (busy.clone(), backlog_running.clone());
                    std::thread::spawn(move || {
                        if !backlog(&busy, &cfg) {
                            log("some waiting uploads are left for later");
                        }
                        running.store(false, Ordering::SeqCst);
                    });
                }
            }
        }
        was_paused = paused;
        let slept = process::rest(TICK);
        if !slept.is_zero() {
            log(format!("awake again after {}s", slept.as_secs()));
            lock(&played).slept(slept);
            // What waits goes up once the network is back; and what did the
            // other devices do meanwhile?
            next_backlog = next_backlog.min(Instant::now() + AFTER_WAKING);
            news.wake(AFTER_WAKING);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{CloudConfig, SteamLink, StoreLink};
    use crate::snapshot::Trigger;
    use crate::state::Watched;
    use crate::sync::{Outcome, Resolution};
    use chrono::DateTime;

    /// The device `name` in `tmp`, with one game that Steam starts without the
    /// launch wrapper, and the folder its saves are in. All share one cloud.
    /// `keeps`: it is a game of Steam's, and Steam Cloud keeps its saves.
    fn device(tmp: &std::path::Path, env: &mut crate::paths::TestEnv, name: &str, keeps: bool) -> (Ctx, std::path::PathBuf) {
        let (home, cloud) = (tmp.join(name), tmp.join("cloud"));
        let saves = home.join("saves");
        env.set("LUDONIMBUS_HOME", &home);
        for folder in [&saves, &cloud] {
            std::fs::create_dir_all(folder).unwrap();
        }
        config::update(|c| {
            c.cloud = CloudConfig::LocalFolder { path: cloud };
            c.games.push(GameEntry {
                key: "g".into(),
                name: "G".into(),
                saves: vec!["{data}/**".into()],
                roots: [("data".to_string(), saves.to_string_lossy().into_owned())].into(),
                auto_sync: true,
                store: keeps.then(|| StoreLink { account: "1".into(), appid: 7, ..Default::default() }),
                steam: (!keeps).then(|| SteamLink { account: "1".into(), appid: 7, ..Default::default() }),
                ..Default::default()
            });
            Ok(())
        })
        .unwrap();
        (Ctx::load().unwrap(), saves)
    }

    /// What is noted of the session that began at `since`, once `is_noted`.
    fn noted(since: DateTime<Utc>, is_noted: impl Fn(&Watched) -> bool) -> Watched {
        let began = Instant::now();
        loop {
            if let Some(w) = state::game("g").watched.filter(|w| w.since == since && is_noted(w)) {
                return w;
            }
            assert!(began.elapsed() < Duration::from_secs(20), "not noted what the saves were");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// When the device slept while a game was played.
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Slept {
        Never,
        InTheMiddle,
        UntilItWasOver,
    }

    /// Steam starts a game whose saves it keeps itself, without the launch
    /// wrapper. What they were then and what the game left is noted here, and
    /// the version made after it names the one before. Not when the end wasn't
    /// seen as it came: Steam may have brought other saves since. It may have
    /// brought some for the game to go on with where the device slept in the
    /// middle, so that is noted as well.
    #[test]
    fn what_a_session_went_on_from() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = crate::paths::TestEnv::new();
        let (ctx, saves) = device(tmp.path(), &mut env, "a", true);
        // The version the saves here become.
        let sync = || match sync::sync(&ctx, &ctx.game("g").unwrap(), Resolution::Auto, Trigger::Passive).unwrap() {
            Outcome::Uploaded { id } => id,
            other => panic!("expected an upload, got {other:?}"),
        };
        let named_by = |id: &str| {
            let file = tmp.path().join("cloud/games/g/saves/main").join(format!("{id}.json"));
            let version: serde_json::Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
            version["parent"].as_str().map(str::to_string)
        };
        let save = |text: &str| std::fs::write(saves.join("slot1.sav"), text).unwrap();
        save("1");
        let mut last = sync();

        let mut played = Played::default();
        for (text, slept) in [("2", Slept::Never), ("3", Slept::InTheMiddle), ("4", Slept::UntilItWasOver), ("5", Slept::Never)] {
            // A wrapper may come after the first look.
            for _ in 0..2 {
                follow(&mut played, &ctx.cfg, &Running::said("1", &[7]), false);
            }
            let since = played.sitting("g").unwrap().since;
            noted(since, |w| w.before.is_some());
            save(text);
            if slept != Slept::Never {
                played.slept(Duration::from_secs(1));
            }
            if slept == Slept::InTheMiddle {
                follow(&mut played, &ctx.cfg, &Running::said("1", &[7]), false);
            }
            follow(&mut played, &ctx.cfg, &Running::said("1", &[]), false);
            if slept != Slept::UntilItWasOver {
                assert_eq!(noted(since, |w| w.after.is_some()).slept, slept == Slept::InTheMiddle);
            }
            let made = sync();
            assert_eq!(named_by(&made), (slept != Slept::UntilItWasOver).then_some(last), "{slept:?}");
            last = made;
        }
    }

    /// The same is noted of a game that Ludonimbus syncs. Another device may
    /// make what this one synced last the newest version again while it is played
    /// here: only what was seen to go on from that takes its place unasked. It was
    /// too when this device slept in the middle of it, but not when the game wasn't
    /// there any more by the time it woke up.
    #[test]
    fn what_a_session_of_a_synced_game_went_on_from() {
        let sync = |ctx: &Ctx| sync::sync(ctx, &ctx.game("g").unwrap(), Resolution::Auto, Trigger::SyncNow).unwrap();
        for slept in [Slept::Never, Slept::InTheMiddle, Slept::UntilItWasOver] {
            let tmp = tempfile::tempdir().unwrap();
            let mut env = crate::paths::TestEnv::new();
            let (a, saves) = device(tmp.path(), &mut env, "a", false);
            std::fs::write(saves.join("slot1.sav"), "1").unwrap();
            assert!(matches!(sync(&a), Outcome::Uploaded { .. }));
            let mut played = Played::default();
            for _ in 0..2 {
                follow(&mut played, &a.cfg, &Running::said("1", &[7]), false);
            }
            noted(played.sitting("g").unwrap().since, |w| w.before.is_some());

            let (b, others) = device(tmp.path(), &mut env, "b", false);
            assert!(matches!(sync(&b), Outcome::Pulled { .. }));
            let from_a_file = || Ok(std::fs::write(others.join("slot1.sav"), "1")?);
            let brought = sync::apply_external(&b, &b.game("g").unwrap(), "a file", None, from_a_file).unwrap();
            let Outcome::Uploaded { id: again } = brought else { panic!("{brought:?}") };

            env.set("LUDONIMBUS_HOME", tmp.path().join("a"));
            std::fs::write(saves.join("slot1.sav"), "2").unwrap();
            if slept != Slept::Never {
                played.slept(Duration::from_secs(1));
            }
            if slept == Slept::InTheMiddle {
                follow(&mut played, &a.cfg, &Running::said("1", &[7]), false);
            }
            follow(&mut played, &a.cfg, &Running::said("1", &[]), false);
            match sync(&a) {
                Outcome::Uploaded { id } if slept != Slept::UntilItWasOver => {
                    let all = a.cloud().unwrap().list_snapshots("g").unwrap();
                    assert_eq!(all.into_iter().filter(|v| v.head).map(|v| v.id).collect::<Vec<_>>(), [id]);
                }
                Outcome::Conflict { cloud, .. } if slept == Slept::UntilItWasOver => assert_eq!(cloud.id, again),
                other => panic!("{slept:?}: {other:?}"),
            }
        }
    }

    /// Steam starts a game whose saves it keeps itself, and another device has
    /// moved on: that is noted as it starts, not only at the sync after it. What is
    /// played now is nothing anybody gave up before that.
    #[test]
    fn what_others_made_is_noted_as_steam_starts_a_game() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = crate::paths::TestEnv::new();
        let sync = |ctx: &Ctx| sync::sync(ctx, &ctx.game("g").unwrap(), Resolution::Auto, Trigger::SyncNow).unwrap();
        let (a, saves) = device(tmp.path(), &mut env, "a", true);
        std::fs::write(saves.join("slot1.sav"), "1").unwrap();
        assert!(matches!(sync(&a), Outcome::Uploaded { .. }));
        let (b, others) = device(tmp.path(), &mut env, "b", false);
        assert!(matches!(sync(&b), Outcome::Pulled { .. }));
        std::fs::write(others.join("slot1.sav"), "2").unwrap();
        assert!(matches!(sync(&b), Outcome::Uploaded { .. }));

        env.set("LUDONIMBUS_HOME", tmp.path().join("a"));
        let heard_of = || state::game("g").there.line.get(&b.cfg.device.id);
        assert_eq!(heard_of(), 0);
        let mut played = Played::default();
        for _ in 0..2 {
            follow(&mut played, &a.cfg, &Running::said("1", &[7]), false);
        }
        let began = Instant::now();
        while heard_of() == 0 {
            assert!(began.elapsed() < Duration::from_secs(20), "not noted what the cloud has");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
