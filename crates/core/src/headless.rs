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
//! - Games played without the launch wrapper (games Steam installed, mostly:
//!   Game Mode starts them itself): their sessions and the sync after each
//!   ([`Played`]), keeping Steam games Ludonimbus manages without it up to
//!   date ([`steamcloud::poll`]), and backing up the games Steam installs
//!   from now on when the user asked for that ([`steamcloud::backup_new`]).
//! - While syncing is paused ([`crate::pause`]) nothing goes to the cloud
//!   from here: no backlog, no screenshots; a terminated wrapper's session is
//!   recorded and its saves wait in the queue.
//!
//! It steps aside while the desktop app runs: the app writes its own
//! `agent.json` and its watcher does the same work.

use crate::catchup::Wrapper;
use crate::config::{AppConfig, GameEntry, StoreMode};
use crate::localapi::{self, Busy, Guard, Host};
use crate::playtime::{self, Via};
use crate::steamcloud::{self, Polled};
use crate::sync::{self, Ctx};
use crate::{catchup, config, logger, pause, process};
use chrono::{DateTime, Utc};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How often the uploads that wait are looked at.
const BACKLOG_EVERY: Duration = Duration::from_secs(3 * 60);
/// How often the running programs are looked at ([`Played`]).
const PLAYED_EVERY: Duration = Duration::from_secs(15);
/// How often Steam's games are looked at ([`steam_games`]).
const STEAM_EVERY: Duration = Duration::from_secs(10 * 60);

fn log(msg: impl AsRef<str>) {
    logger::log("agent", msg);
}

/// The local API's host without a window: the games this process syncs.
struct Headless {
    busy: Busy,
}

impl Host for Headless {
    fn begin(&self, key: &str) -> Option<Guard> {
        self.busy.begin(key)
    }

    fn is_busy(&self, key: &str) -> bool {
        self.busy.is_busy(key)
    }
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
    let procs = process::process_names();
    let free = |key: &str| {
        let up = cfg.game(key).is_some_and(|g| catchup::watch_names(g).iter().any(|n| procs.contains(&n.to_lowercase())));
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

/// Games being played without the launch wrapper, as the tray app's watcher
/// follows them. The sync after playing is owed from the moment the game is
/// seen ([`sync::owe_passive`]): Game Mode, and DroidDeck's session, may end
/// this process together with the game, and the next one then does it.
#[derive(Default)]
struct Played {
    /// Since when; `None`: it starts through the wrapper, which does all of this.
    up: HashMap<String, Option<DateTime<Utc>>>,
}

/// What one look at the running games found.
#[derive(Default)]
struct Look {
    started: Vec<String>,
    ended: Vec<(String, DateTime<Utc>)>,
}

impl Played {
    fn look(&mut self, games: &[GameEntry], up: impl Fn(&GameEntry) -> bool, wrapper: impl Fn(&str) -> Wrapper) -> Look {
        let mut out = Look::default();
        for g in games {
            let wrapped = matches!(wrapper(&g.key), Wrapper::Running);
            if wrapped {
                self.up.insert(g.key.clone(), None);
            } else if up(g) {
                if !self.up.contains_key(&g.key) {
                    self.up.insert(g.key.clone(), Some(Utc::now()));
                    out.started.push(g.key.clone());
                }
            } else if let Some(Some(since)) = self.up.remove(&g.key) {
                out.ended.push((g.key.clone(), since));
            }
        }
        self.up.retain(|k, _| games.iter().any(|g| g.key == *k));
        out
    }

    /// Looks at the running programs and does what is due. `true` when a
    /// game ended whose sync is owed now.
    fn tick(&mut self, cfg: &AppConfig) -> bool {
        if cfg.games.is_empty() {
            return false;
        }
        let procs = process::process_names();
        let running = |g: &GameEntry| catchup::watch_names(g).iter().any(|n| procs.contains(n));
        let look = self.look(&cfg.games, running, catchup::wrapper);
        for key in &look.started {
            log(format!("{key}: started without the launch wrapper"));
            if cfg.game(key).is_some_and(|g| g.auto_sync) {
                if let Err(e) = sync::owe_passive(key) {
                    log(format!("{key}: can't note the sync for later ({e:#})"));
                }
            }
        }
        for (key, since) in &look.ended {
            log(format!("{key}: ended, after {}s", (Utc::now() - *since).num_seconds()));
            if let Some(g) = cfg.game(key) {
                if let Err(e) = playtime::record(cfg, g, *since, Utc::now(), Via::Direct) {
                    log(format!("{key}: playtime: {e:#}"));
                }
            }
        }
        look.ended.iter().any(|(k, _)| sync::is_owed(k))
    }
}

/// Steam's games, as the tray app keeps them: the ones installed since are
/// added when the user asked for that, and a newer version in the cloud is
/// taken for the ones Ludonimbus manages without the launch wrapper.
fn steam_games(busy: &Busy, cfg: &AppConfig) {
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
            Ok(Polled::Demoted(_)) => log(format!("{}: Steam Cloud is on again; backup only from now on", g.key)),
            Ok(Polled::Synced(out)) => log(format!("{}: background sync (no wrapper) {out:?}", g.key)),
            Err(e) => log(format!("{}: background sync (no wrapper) failed: {e:#}", g.key)),
        }
    }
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
        // SAFETY: only this process's own priority.
        unsafe { libc::nice(10) };
    }
    let busy = Busy::default();
    let server = match localapi::start(Headless { busy: busy.clone() }) {
        Ok(s) => s,
        Err(e) => {
            log(format!("{e:#}"));
            std::process::exit(1);
        }
    };
    log(format!("local API listening on 127.0.0.1:{}", server.port()));
    // As the desktop app does at start: save locations from Ludusavi's
    // database for the games it finds the saves of, so restores here are
    // checked against them too.
    std::thread::spawn(|| {
        if let Err(e) = crate::games::refresh_ludusavi_saves(None) {
            log(format!("the save locations from Ludusavi's database were not updated: {e:#}"));
        }
    });

    let me = std::process::id();
    let mut last_shots = Instant::now() - Duration::from_secs(25 * 60);
    let mut nx: Option<crate::nxlan::Server> = None;
    let mut next_backlog = Instant::now() + Duration::from_secs(20);
    let backlog_running = Arc::new(AtomicBool::new(false));
    let mut played = Played::default();
    let mut next_look = Instant::now();
    let mut next_steam = Instant::now() + Duration::from_secs(90);
    let steam_running = Arc::new(AtomicBool::new(false));
    let mut was_paused = pause::is_paused();
    loop {
        if let Some(p) = parent.filter(|p| !std::path::Path::new(&format!("/proc/{p}")).exists()) {
            log(format!("stopping: process {p}, which started it, is gone"));
            return;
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
                catchup::stale_runners(&cfg, None, &|m| log(m));
                if Instant::now() >= next_look {
                    next_look = Instant::now() + PLAYED_EVERY;
                    if played.tick(&cfg) {
                        // Once the game has written its saves.
                        next_backlog = next_backlog.min(Instant::now() + Duration::from_secs(5));
                    }
                }
                if Instant::now() >= next_steam && !steam_running.swap(true, Ordering::SeqCst) {
                    next_steam = Instant::now() + STEAM_EVERY;
                    let (busy, running, cfg) = (busy.clone(), steam_running.clone(), cfg.clone());
                    std::thread::spawn(move || {
                        steam_games(&busy, &cfg);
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
        std::thread::sleep(Duration::from_secs(5));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_games_played_without_the_wrapper() {
        let game = |key: &str| GameEntry { key: key.into(), ..Default::default() };
        let games = vec![game("steam"), game("wrapped")];
        let mut p = Played::default();
        let none = |_: &str| Wrapper::None;
        let wrapped = |k: &str| if k == "wrapped" { Wrapper::Running } else { Wrapper::None };

        assert!(p.look(&games, |_| false, none).started.is_empty());
        // Both run; one through the wrapper, which does its own syncs.
        let l = p.look(&games, |_| true, wrapped);
        assert_eq!((l.started.as_slice(), l.ended.len()), (["steam".to_string()].as_slice(), 0));
        // Still running: said once.
        assert!(p.look(&games, |_| true, wrapped).started.is_empty());
        // The wrapper is gone before the game's last process.
        assert!(p.look(&games, |_| true, none).started.is_empty());
        let l = p.look(&games, |_| false, none);
        assert_eq!(l.ended.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(), vec!["steam"]);
        assert!(p.look(&games, |_| false, none).ended.is_empty());
        // Let go of while it ran: nothing is owed for it.
        p.look(&games, |_| true, none);
        assert!(p.look(&[], |_| false, none).ended.is_empty());
        assert!(p.up.is_empty());
    }
}
