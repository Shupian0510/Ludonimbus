//! 「全部同步」 and the games it must leave alone: a game Steam installed
//! whose backup is off (「不备份」) never gets to the cloud through it, nor
//! into the queue, whatever the settings said when it started. Turning off
//! auto-sync for any other game only means that it doesn't upload by itself.
//!
//! Started over the local API, as the Decky panel does, with both programs
//! that serve it (the desktop app has a window, `ludonimbus-agent` has none),
//! and game by game, as the desktop app does ([`sync::next_of`],
//! [`sync::upload`]). A temporary data folder, a made-up Steam folder and a
//! local folder or the memory as the cloud. Never real saves, Steam files or
//! cloud accounts.
//!
//! What changes in the middle of it is changed at a fixed point, never after
//! a wait: while the program is told that the first game is done
//! ([`Bench::stop_after`]), while the next game waits for its lock, by
//! another program while a sync waits for the state file
//! ([`second_program`]), or in the middle of one request to the cloud
//! ([`Watched::upload_while`]). The last is how each place that asks the
//! settings again has a test of its own. Single requests can fail there as
//! well ([`Watched::losing`]), and the settings change at another one.
//!
//! The batch itself (roadmap B2, [`batch`]): which games it goes through and
//! in which order, what it skips, what came of each game, one batch at a time
//! in a program and each game once across programs. The scenarios in
//! `fixtures/sync-all/scenarios.json` are run through the core and through
//! both programs that serve the API, with the same expectations
//! ([`shared_scenarios`]); the desktop app's commands are to run them too.
//!
//! The data directory is chosen through an environment variable, so the
//! tests take turns.

use anyhow::Result;
use chrono::Utc;
use ludonimbus_core::bind::Bind;
use ludonimbus_core::cloud::line::LineCache;
use ludonimbus_core::cloud::repo::Repo;
use ludonimbus_core::cloud::saves::{self, Place};
use ludonimbus_core::cloud::store::{Entry, Store};
use ludonimbus_core::cloud::{self, library, memory::Memory, v2, Cloud, CloudGame, CloudProvider};
use ludonimbus_core::config::{self, AppConfig, ArtGame, CloudConfig, GameEntry, Retention, SteamLink, StoreLink, StoreMode};
use ludonimbus_core::localapi::{self, Busy, Guard, Host, Options};
use ludonimbus_core::lockfile::FileLock;
use ludonimbus_core::snapshot::{self, Trigger};
use ludonimbus_core::state::{self, GameState};
use ludonimbus_core::sync::batch::{self, Done, Left, Report, Scope};
use ludonimbus_core::sync::{self, Ctx, Gate, Outcome, Resolution, Status, Withheld};
use ludonimbus_core::{games, paths, pause, shelf, steam};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};

const ACCOUNT: &str = "111111111";
/// Nothing here takes this long; a test that gets there has failed.
const TOO_LONG: Duration = Duration::from_secs(60);
/// What [`second_program`] does.
const STEP: &str = "LUDONIMBUS_TEST_STEP";

static ENV: Mutex<()> = Mutex::new(());

/// How a game is set up in the library.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    /// Added by the user.
    Own,
    /// Installed by Steam, Steam Cloud keeps its saves.
    Backup,
    /// Installed by Steam, Steam Cloud is off for it.
    Managed,
}

/// What the batch is told to do once a game is done.
type Hook = Box<dyn Fn(&str) + Send>;

/// The program that serves the API: the games the batch came to, and the ones
/// it says it has done something with, in order; the ones that failed, and
/// what each batch came to. The games it says are being played. `restless`:
/// whether the device keeps to itself changes each time it is asked that, as
/// if the user kept changing it while 「全部同步」 is under way.
#[derive(Default)]
struct Program {
    busy: Busy,
    window: bool,
    tried: Mutex<Vec<String>>,
    done: Mutex<Vec<String>>,
    failed: Mutex<Vec<String>>,
    reports: Mutex<Vec<Report>>,
    running: Mutex<HashSet<String>>,
    restless: AtomicBool,
    hook: Mutex<Option<Hook>>,
}

impl Program {
    fn begin(&self, key: &str) -> Option<Guard> {
        self.tried.lock().unwrap().push(key.to_string());
        self.busy.begin(key)
    }

    fn running(&self, key: &str) -> bool {
        if self.restless.load(Ordering::SeqCst) {
            change(|c| c.independent_saves = !c.independent_saves);
        }
        self.running.lock().unwrap().contains(key)
    }

    fn finished(&self, key: &str, result: &Result<Outcome>) {
        match result {
            Ok(_) => self.done.lock().unwrap().push(key.to_string()),
            Err(e) => self.failed.lock().unwrap().push(format!("{key}: {e:#}")),
        }
        if let Some(hook) = &*self.hook.lock().unwrap() {
            hook(key);
        }
    }
}

struct FakeHost(Arc<Program>);

impl Host for FakeHost {
    fn headless(&self) -> bool {
        !self.0.window
    }
    fn begin(&self, key: &str) -> Option<Guard> {
        self.0.begin(key)
    }
    fn is_busy(&self, key: &str) -> bool {
        self.0.busy.is_busy(key)
    }
    fn game_running(&self, g: &GameEntry) -> bool {
        self.0.running(&g.key)
    }
    fn finished(&self, g: &GameEntry, result: &Result<Outcome>) {
        self.0.finished(&g.key, result);
    }
    fn synced_all(&self, report: &Report) {
        self.0.reports.lock().unwrap().push(report.clone());
    }
}

/// The same program running a batch itself, as the desktop app's window is
/// to (roadmap B3).
struct Direct(Arc<Program>);

impl batch::Host for Direct {
    fn running(&self, g: &GameEntry) -> bool {
        self.0.running(&g.key)
    }
    fn begin(&self, key: &str) -> Option<batch::Guard> {
        self.0.begin(key)
    }
    fn finished(&self, g: &GameEntry, result: &Result<Outcome>) {
        self.0.finished(&g.key, result);
    }
}

/// The batch stands still until this is dropped.
struct Stopped(#[allow(dead_code)] Sender<()>);

/// One device with its cloud and the program that serves the API on it.
struct Bench {
    program: Arc<Program>,
    server: localapi::Server,
    tmp: tempfile::TempDir,
    before: Vec<(&'static str, Option<OsString>)>,
    _turn: MutexGuard<'static, ()>,
}

impl Drop for Bench {
    fn drop(&mut self) {
        // Nothing of it runs on in the next test's folder.
        self.program.hook.lock().unwrap_or_else(|e| e.into_inner()).take();
        let started = Instant::now();
        while localapi::syncing_all() && started.elapsed() < TOO_LONG {
            std::thread::sleep(Duration::from_millis(5));
        }
        for (name, value) in self.before.drain(..) {
            match value {
                Some(v) => std::env::set_var(name, v),
                None => std::env::remove_var(name),
            }
        }
    }
}

impl Bench {
    fn new(window: bool) -> Bench {
        let turn = ENV.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::tempdir().unwrap();
        // A file that can't run: the real Ludusavi may be beside the tests.
        let ludusavi = tmp.path().join("no-ludusavi");
        fs::write(&ludusavi, b"x").unwrap();
        let set = [("LUDONIMBUS_HOME", tmp.path().join("home")), ("LUDONIMBUS_LUDUSAVI", ludusavi)];
        let before = set.iter().map(|(name, _)| (*name, std::env::var_os(name))).collect();
        for (name, value) in set {
            std::env::set_var(name, value);
        }
        fs::create_dir_all(tmp.path().join("cloud")).unwrap();
        fs::create_dir_all(tmp.path().join("steam")).unwrap();
        let mut cfg = AppConfig::default();
        cfg.device.name = "PC-A".into();
        cfg.cloud = CloudConfig::LocalFolder { path: tmp.path().join("cloud") };
        // The real Steam folder is never read.
        cfg.steam.root = Some(tmp.path().join("steam"));
        config::update(|c| {
            *c = cfg.clone();
            Ok(())
        })
        .unwrap();
        let program = Arc::new(Program { window, ..Default::default() });
        let server = localapi::start_with(FakeHost(program.clone()), Options::default()).unwrap();
        Bench { program, server, tmp, before, _turn: turn }
    }

    fn cloud(&self) -> PathBuf {
        self.tmp.path().join("cloud")
    }

    fn save_file(&self, key: &str) -> PathBuf {
        self.tmp.path().join("games").join(key).join("save").join("slot1.sav")
    }

    fn write(&self, key: &str, content: &str) {
        fs::create_dir_all(self.save_file(key).parent().unwrap()).unwrap();
        fs::write(self.save_file(key), content).unwrap();
    }

    fn read(&self, key: &str) -> String {
        fs::read_to_string(self.save_file(key)).unwrap()
    }

    /// Put a game with saves into the library; `on`: its auto-sync.
    fn add(&self, key: &str, kind: Kind, on: bool) {
        let dir = self.tmp.path().join("games").join(key);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("game.exe"), b"exe").unwrap();
        self.write(key, &format!("{key} v1"));
        let appid = 1000 + config::load().unwrap().games.len() as u32;
        let mode = if kind == Kind::Managed { StoreMode::Managed } else { StoreMode::Backup };
        let game = GameEntry {
            key: key.into(),
            name: format!("Tale of {key}"),
            exe: Some(dir.join("game.exe")),
            saves: vec!["{install}/save/**".into()],
            store: (kind != Kind::Own).then(|| StoreLink { account: ACCOUNT.into(), appid, mode, ..Default::default() }),
            auto_sync: on,
            ..Default::default()
        };
        change(|c| c.games.push(game));
        // Steam Cloud's switch is off for the games Ludonimbus manages.
        let off: String = config::load()
            .unwrap()
            .games
            .iter()
            .filter_map(|g| g.store.as_ref().filter(|s| s.mode == StoreMode::Managed))
            .map(|s| format!("\"{}\" {{ \"CloudEnabled\" \"0\" }}\n", s.appid))
            .collect();
        let shared = steam::sharedconfig_path(&self.tmp.path().join("steam"), ACCOUNT);
        fs::create_dir_all(shared.parent().unwrap()).unwrap();
        let text = format!("\"UserRoamingConfigStore\" {{ \"Software\" {{ \"Valve\" {{ \"Steam\" {{ \"apps\" {{\n{off}}} }} }} }} }}\n");
        fs::write(shared, text).unwrap();
    }

    fn request(&self, method: &str, path: &str) -> (u16, Value) {
        request(&self.server, method, path)
    }

    /// 「全部同步」 of the panel: how many games it says it goes through.
    fn start(&self) -> u64 {
        let (status, v) = self.request("POST", "/v1/sync-all");
        assert_eq!((status, v["started"].as_bool()), (200, Some(true)), "{v}");
        v["games"].as_u64().unwrap()
    }

    /// Wait for the batch to end, and say which games it uploaded. None of
    /// them failed.
    fn ended(&self) -> Vec<String> {
        until("the batch ends", || !localapi::syncing_all());
        let failed = std::mem::take(&mut *self.program.failed.lock().unwrap());
        assert_eq!(failed, Vec::<String>::new(), "games that failed");
        std::mem::take(&mut *self.program.done.lock().unwrap())
    }

    /// Wait for the batch the API started to end, and say what came of it.
    fn report(&self) -> Report {
        until("the batch ends", || !localapi::syncing_all());
        self.program.failed.lock().unwrap().clear();
        self.program.done.lock().unwrap().clear();
        let mut reports = std::mem::take(&mut *self.program.reports.lock().unwrap());
        assert_eq!(reports.len(), 1, "one batch, one report");
        reports.remove(0)
    }

    /// Run a batch over `scope` in this program, as the window is to.
    fn run(&self, scope: &Scope) -> (batch::Plan, Report) {
        let plan = batch::plan(&config::load().unwrap(), scope);
        let running = batch::start().expect("no other batch runs");
        let report = running.run(Ctx::load().unwrap(), &plan, &Direct(self.program.clone()));
        (plan, report)
    }

    /// The cloud can't be reached until [`Bench::back`].
    fn away(&self) {
        fs::rename(self.cloud(), self.tmp.path().join("cloud-away")).unwrap();
    }

    fn back(&self) {
        fs::rename(self.tmp.path().join("cloud-away"), self.cloud()).unwrap();
    }

    /// Do `f` on another device.
    fn on_another_device<T>(&self, f: impl FnOnce() -> T) -> T {
        let here = std::env::var_os("LUDONIMBUS_HOME").unwrap();
        std::env::set_var("LUDONIMBUS_HOME", self.tmp.path().join("home-b"));
        let done = f();
        std::env::set_var("LUDONIMBUS_HOME", here);
        done
    }

    /// Another device that shares the cloud uploads `text` as the saves of
    /// `key`, on top of the newest version: it takes that one first.
    fn another_device_uploads(&self, key: &str, text: &str) {
        let here = std::env::var_os("LUDONIMBUS_HOME").unwrap();
        std::env::set_var("LUDONIMBUS_HOME", self.tmp.path().join("home-b"));
        let dir = self.tmp.path().join("games-b").join(key);
        let first = !dir.exists();
        fs::create_dir_all(dir.join("save")).unwrap();
        fs::write(dir.join("game.exe"), b"exe").unwrap();
        let cloud = self.cloud();
        change(|c| {
            c.device.name = "PC-B".into();
            c.cloud = CloudConfig::LocalFolder { path: cloud };
            if c.game(key).is_none() {
                let exe = Some(dir.join("game.exe"));
                c.games.push(GameEntry {
                    key: key.into(),
                    name: format!("Tale of {key}"),
                    exe,
                    saves: vec!["{install}/save/**".into()],
                    auto_sync: true,
                    ..Default::default()
                });
            }
        });
        let ctx = Ctx::load().unwrap();
        let game = ctx.game(key).unwrap();
        if first {
            let took = sync::sync(&ctx, &game, Resolution::UseCloud(None), Trigger::SyncNow);
            assert!(matches!(took, Ok(Outcome::Pulled { .. })), "{took:?}");
        }
        fs::write(dir.join("save").join("slot1.sav"), text).unwrap();
        let sent = sync::sync(&ctx, &game, Resolution::Auto, Trigger::SyncNow);
        assert!(matches!(sent, Ok(Outcome::Uploaded { .. })), "{sent:?}");
        std::env::set_var("LUDONIMBUS_HOME", here);
    }

    /// The games batches came to since the last call.
    fn tried(&self) -> Vec<String> {
        std::mem::take(&mut *self.program.tried.lock().unwrap())
    }

    fn sync_all(&self) -> Vec<String> {
        self.start();
        self.ended()
    }

    /// Start 「全部同步」 and let it stand still once `key` is done.
    fn stop_after(&self, key: &str) -> Stopped {
        let (reached, there): (Sender<()>, Receiver<()>) = channel();
        let (go, wait): (Sender<()>, Receiver<()>) = channel();
        let key = key.to_string();
        *self.program.hook.lock().unwrap() = Some(Box::new(move |done| {
            if done == key {
                let _ = reached.send(());
                // Ends with an error once the other side is dropped.
                let _ = wait.recv();
            }
        }));
        self.start();
        there.recv_timeout(TOO_LONG).expect("the batch gets there");
        Stopped(go)
    }

    /// The versions of a game in the cloud, as the panel lists them.
    fn history(&self, key: &str) -> Vec<String> {
        let (status, v) = self.request("GET", &format!("/v1/games/{key}/snapshots"));
        assert_eq!(status, 200, "{v}");
        v["snapshots"].as_array().unwrap().iter().map(|s| s["id"].as_str().unwrap().to_string()).collect()
    }

    /// What one version in the cloud holds.
    fn saved(&self, key: &str, id: &str) -> String {
        let zip = self.tmp.path().join("look.zip");
        let ctx = Ctx::load().unwrap();
        sync::export_snapshot(&ctx, &ctx.game(key).unwrap(), id, &zip).unwrap();
        let mut zip = zip::ZipArchive::new(fs::File::open(zip).unwrap()).unwrap();
        let name = zip.file_names().find(|n| n.ends_with("slot1.sav")).expect("the save is in it").to_string();
        let mut text = String::new();
        zip.by_name(&name).unwrap().read_to_string(&mut text).unwrap();
        text
    }

    /// Nothing about the game got anywhere: no version, nothing waiting,
    /// nothing noted, its saves as they were.
    fn untouched(&self, key: &str) {
        assert_eq!(self.history(key), Vec::<String>::new(), "{key}");
        assert_eq!(waiting(key), 0, "{key}");
        assert_eq!(self.read(key), format!("{key} v1"));
        let st = state::game(key);
        assert_eq!((st.last_synced_id, st.last_error, st.conflict.is_some()), (None, None, false), "{key}");
        let named = tree(&self.cloud()).into_keys().filter(|p| p.contains(key)).collect::<Vec<_>>();
        assert_eq!(named, Vec::<String>::new(), "{key}");
    }
}

/// A request to the API `server` serves.
fn request(server: &localapi::Server, method: &str, path: &str) -> (u16, Value) {
    let port = server.port();
    let mut tcp = TcpStream::connect(("127.0.0.1", port)).unwrap();
    tcp.set_read_timeout(Some(TOO_LONG)).unwrap();
    let token = server.info().token;
    let head = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\nContent-Length: 0\r\n\r\n");
    tcp.write_all(head.as_bytes()).unwrap();
    let mut answer = String::new();
    tcp.read_to_string(&mut answer).unwrap();
    let status = answer.split(' ').nth(1).unwrap().parse().unwrap();
    (status, serde_json::from_str(answer.split_once("\r\n\r\n").unwrap().1).unwrap())
}

fn until(what: &str, done: impl Fn() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(started.elapsed() < TOO_LONG, "waited too long: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn change(f: impl FnOnce(&mut AppConfig)) {
    config::update(|c| {
        f(c);
        Ok(())
    })
    .unwrap();
}

fn auto_sync(key: &str, on: bool) {
    change(|c| c.game_mut(key).unwrap().auto_sync = on);
}

/// The settings can't be read until this is dropped.
struct Garbled(Vec<(PathBuf, Vec<u8>)>);

impl Garbled {
    fn now() -> Garbled {
        let files = ["config.json", "config.last.json"].map(|n| paths::config_file().with_file_name(n));
        let whole = files.map(|f| (f.clone(), fs::read(&f).unwrap()));
        for (f, _) in &whole {
            fs::write(f, b"{ not a configuration").unwrap();
        }
        assert!(config::load().is_err());
        Garbled(whole.into())
    }
}

impl Drop for Garbled {
    fn drop(&mut self) {
        for (f, bytes) in &self.0 {
            fs::write(f, bytes).unwrap();
        }
    }
}

fn waiting(key: &str) -> usize {
    sync::pending_metas(key).len()
}

/// Every file below `dir` with its content and when it was written: writing
/// the same again shows too.
fn tree(dir: &Path) -> BTreeMap<String, (Vec<u8>, SystemTime)> {
    let mut out = BTreeMap::new();
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if e.path().is_dir() {
            out.extend(tree(&e.path()).into_iter().map(|(p, f)| (format!("{name}/{p}"), f)));
        } else {
            out.insert(name, (fs::read(e.path()).unwrap(), e.metadata().unwrap().modified().unwrap()));
        }
    }
    out
}

/// Never backed up, and backup is off: it stays out of the cloud.
#[test]
fn a_game_that_was_never_backed_up_stays_out_of_the_cloud() {
    for window in [true, false] {
        for kind in [Kind::Backup, Kind::Managed] {
            let b = Bench::new(window);
            b.add("off", kind, false);
            b.sync_all();
            b.untouched("off");
            assert_eq!(tree(&b.cloud()).len(), 0, "{kind:?}: nothing at all is written to the cloud");
        }
    }
}

/// Backed up once, then backup was turned off and the game was played on:
/// the cloud keeps the one version it has, and it can still be looked at.
#[test]
fn a_game_whose_backup_was_turned_off_keeps_the_version_it_has() {
    for window in [true, false] {
        for kind in [Kind::Backup, Kind::Managed] {
            let b = Bench::new(window);
            b.add("tale", kind, true);
            assert_eq!(b.sync_all(), ["tale"]);
            let first = b.history("tale");
            assert_eq!(first.len(), 1, "{kind:?}");
            let (cloud, noted) = (tree(&b.cloud()), state::game("tale"));

            auto_sync("tale", false);
            b.write("tale", "played on, and longer than before");
            b.sync_all();
            assert_eq!(b.history("tale"), first, "{kind:?}");
            assert!(tree(&b.cloud()) == cloud, "{kind:?}: the cloud was written to");
            assert_eq!(waiting("tale"), 0, "{kind:?}");
            assert_eq!(b.read("tale"), "played on, and longer than before");
            assert_eq!(b.saved("tale", &first[0]), "tale v1");
            let now = state::game("tale");
            assert_eq!((now.last_synced_id, now.last_sync_at, now.last_error), (noted.last_synced_id, noted.last_sync_at, None));

            // Turned on again, what was played since goes up.
            auto_sync("tale", true);
            assert_eq!(b.sync_all(), ["tale"]);
            assert_eq!(b.history("tale").len(), 2, "{kind:?}");
        }
    }
}

/// The rest of the library goes up as ever. An ordinary game whose auto-sync
/// is off is among them: the user asked for it.
#[test]
fn the_rest_of_the_library_still_goes_up() {
    for window in [true, false] {
        let b = Bench::new(window);
        b.add("a-off", Kind::Backup, false);
        b.add("own", Kind::Own, true);
        b.add("b-off", Kind::Managed, false);
        b.add("own-by-hand", Kind::Own, false);
        b.add("backup", Kind::Backup, true);
        b.add("managed", Kind::Managed, true);
        assert_eq!(b.start(), 4, "the games it goes through");
        assert_eq!(b.ended(), ["own", "own-by-hand", "backup", "managed"]);
        for key in ["own", "own-by-hand", "backup", "managed"] {
            let ids = b.history(key);
            assert_eq!(ids.len(), 1, "{key}");
            assert_eq!((b.saved(key, &ids[0]), waiting(key)), (format!("{key} v1"), 0), "{key}");
        }
        b.untouched("a-off");
        b.untouched("b-off");
    }
}

/// The cloud can't be reached: what may go up waits in the queue, a game
/// whose backup is off doesn't. What waited for it from before is not sent
/// either once the cloud is back.
#[test]
fn nothing_of_it_waits_for_the_cloud_and_nothing_that_waited_is_sent() {
    let b = Bench::new(false);
    b.add("own", Kind::Own, true);
    b.add("never", Kind::Backup, false);
    b.add("queued", Kind::Backup, true);
    let away = b.tmp.path().join("cloud-away");
    fs::rename(b.cloud(), &away).unwrap();
    b.sync_all();
    assert_eq!((waiting("own"), waiting("never"), waiting("queued")), (1, 0, 1));

    // Its backup is turned off while a version of it waits.
    auto_sync("queued", false);
    b.write("queued", "played on, and longer than before");
    let queue = tree(&paths::pending_dir().join("queued"));
    assert!(!queue.is_empty());
    b.sync_all();
    assert_eq!((waiting("never"), waiting("queued")), (0, 1));

    fs::rename(&away, b.cloud()).unwrap();
    assert_eq!(b.sync_all(), ["own"]);
    assert_eq!((b.history("own").len(), waiting("own")), (1, 0));
    assert_eq!((b.history("never").len(), b.history("queued").len()), (0, 0));
    assert!(tree(&paths::pending_dir().join("queued")) == queue, "what waits stays as it was");
}

/// What the user changes while 「全部同步」 is at the first game counts for
/// the ones after it.
#[test]
fn a_game_turned_off_or_removed_meanwhile_is_left_alone() {
    let turn_off: fn() = || auto_sync("next", false);
    let remove: fn() = || change(|c| c.games.retain(|g| g.key != "next"));
    for window in [true, false] {
        for (what, change_it) in [("turned off", turn_off), ("removed", remove)] {
            let b = Bench::new(window);
            b.add("first", Kind::Own, true);
            b.add("next", Kind::Backup, true);
            b.add("last", Kind::Own, true);
            let stopped = b.stop_after("first");
            change_it();
            drop(stopped);
            assert_eq!(b.ended(), ["first", "last"], "{what}");
            assert_eq!((b.history("first").len(), b.history("last").len()), (1, 1), "{what}");
            // In the library again, to ask the API about it.
            if what == "removed" {
                assert!(!state::load().games.contains_key("next"), "nothing noted for a game that isn't there");
                b.add("next", Kind::Backup, false);
            }
            b.untouched("next");
        }
    }
}

/// The last word counts once it is the game's turn and nothing else is at
/// it any more, not when the batch came to it.
#[test]
fn a_game_turned_off_while_it_waits_for_another_sync_is_left_alone() {
    let b = Bench::new(false);
    b.add("next", Kind::Backup, true);
    b.add("last", Kind::Own, true);
    let held = sync::lock_game("next", &Gate::default()).unwrap();
    b.start();
    let log = paths::logs_dir().join("sync.log");
    until("the batch waits for the game", || fs::read_to_string(&log).is_ok_and(|t| t.contains("next: waiting for another sync")));
    auto_sync("next", false);
    drop(held);
    assert_eq!(b.ended(), ["last"]);
    b.untouched("next");
    assert_eq!(b.history("last").len(), 1);
}

/// Another cloud is connected, or none: 「全部同步」 was for the one before.
/// The rest goes neither there any more nor to the new one.
#[test]
fn connecting_another_cloud_meanwhile_ends_it() {
    for window in [true, false] {
        for new in [true, false] {
            let b = Bench::new(window);
            for key in ["first", "next", "last"] {
                b.add(key, Kind::Own, true);
            }
            let stopped = b.stop_after("first");
            let other = b.tmp.path().join("other-cloud");
            fs::create_dir_all(&other).unwrap();
            match new {
                true => cloud::switch_to(CloudConfig::LocalFolder { path: other.clone() }, None).unwrap(),
                false => cloud::disconnect().unwrap(),
            }
            let left = tree(&b.cloud());
            drop(stopped);
            assert_eq!(b.ended(), ["first"]);
            // The settings are asked before the next game is marked as being synced.
            assert_eq!(b.tried(), ["first"], "it ends there");
            assert!(tree(&b.cloud()) == left, "the cloud that was left was written to");
            assert_eq!(tree(&other).len(), 0, "the new cloud was written to");
            assert_eq!((waiting("next"), waiting("last")), (0, 0));
            if new {
                // Asked for again, it goes to the new one.
                assert_eq!(b.sync_all(), ["first", "next", "last"]);
                assert_eq!((b.history("next").len(), b.history("last").len()), (1, 1));
                assert!(tree(&b.cloud()) == left);
            }
        }
    }
}

/// The settings can't be read any more: nobody knows what may be uploaded,
/// so nothing is.
#[test]
fn settings_that_cannot_be_read_end_it() {
    let b = Bench::new(false);
    b.add("first", Kind::Own, true);
    b.add("next", Kind::Backup, true);
    b.add("last", Kind::Own, true);
    let stopped = b.stop_after("first");
    let garbled = Garbled::now();
    let cloud = tree(&b.cloud());
    drop(stopped);
    assert_eq!(b.ended(), ["first"]);
    assert_eq!(b.tried(), ["first"], "it ends there");
    assert!(tree(&b.cloud()) == cloud, "the cloud was written to");
    assert_eq!((waiting("next"), waiting("last")), (0, 0));
    drop(garbled);
    assert_eq!(b.sync_all(), ["first", "next", "last"]);
}

/// With nothing to go through it ends all the same, says so to whoever waits
/// for changes, and can be started again.
#[test]
fn an_empty_batch_ends_too() {
    for window in [true, false] {
        let b = Bench::new(window);
        for with_a_game_that_is_off in [false, true] {
            if with_a_game_that_is_off {
                b.add("off", Kind::Backup, false);
            }
            let seen = b.request("GET", "/v1/changes?after=0").1["seq"].as_u64().unwrap();
            assert_eq!(b.start(), 0);
            let now = b.request("GET", &format!("/v1/changes?after={seen}&wait=20")).1["seq"].as_u64().unwrap();
            assert!(now > seen, "its end is a change");
            assert_eq!(b.ended(), Vec::<String>::new());
            assert_eq!(b.sync_all(), Vec::<String>::new(), "asked for again");
            assert_eq!(tree(&b.cloud()).len(), 0);
        }
    }
}

/// The desktop app asks for its games one by one: each one as it is settled
/// by then, and only in the cloud the user started it for.
#[test]
fn the_next_game_is_asked_for_as_it_is_settled_by_then() {
    let b = Bench::new(true);
    b.add("own", Kind::Own, false);
    b.add("off", Kind::Backup, false);
    b.add("meanwhile", Kind::Managed, true);
    let started_for = cloud::fingerprint(&config::load().unwrap().cloud);
    let next = |key: &str, to: Option<&str>| sync::next_of(key, to).map(|(_, g)| g.key);
    assert_eq!(next("own", Some(&started_for)), Ok("own".into()));
    assert_eq!(next("off", Some(&started_for)), Err(Withheld::NotBackedUp));
    assert_eq!(next("meanwhile", Some(&started_for)), Ok("meanwhile".into()));
    auto_sync("meanwhile", false);
    assert_eq!(next("meanwhile", Some(&started_for)), Err(Withheld::NotBackedUp));
    change(|c| c.games.retain(|g| g.key != "meanwhile"));
    assert_eq!(next("meanwhile", Some(&started_for)), Err(Withheld::Gone));
    let (ctx, own) = sync::next_of("own", Some(&started_for)).unwrap();
    assert!(matches!(sync::upload(&ctx, &own), Ok(Outcome::Uploaded { .. })));

    let garbled = Garbled::now();
    for to in [Some(started_for.as_str()), None] {
        let why = next("own", to).unwrap_err();
        assert!(matches!(why, Withheld::Unreadable(_)) && why.ends_it(), "{why}");
    }
    drop(garbled);

    let other = b.tmp.path().join("other-cloud");
    fs::create_dir_all(&other).unwrap();
    cloud::switch_to(CloudConfig::LocalFolder { path: other.clone() }, None).unwrap();
    assert_eq!(next("own", Some(&started_for)), Err(Withheld::OtherCloud));
    assert!(Withheld::OtherCloud.ends_it() && !Withheld::NotBackedUp.ends_it() && !Withheld::Gone.ends_it());
    // What the window uploads by itself goes to whichever is connected.
    assert_eq!(next("own", None), Ok("own".into()));
    // What was begun for the old one doesn't go on there either.
    assert_eq!(held(&sync::upload(&ctx, &own)), Withheld::OtherCloud);
    assert_eq!(tree(&other).len(), 0);
}

/// What happens in the middle of a request to the cloud.
type Meanwhile = Box<dyn FnOnce() + Send>;

/// A cloud in memory that writes down what it is asked, and lets something
/// happen once, at a request that starts with a given text: the first one, or
/// the one after so many of them. The requests in `fails` are chosen the same
/// way, and fail. While it is `away` every request does, and while it is
/// `broken` every request fails for good (the cloud refuses it).
#[derive(Clone, Default)]
struct Watched {
    inner: Arc<Memory>,
    requests: Arc<Mutex<Vec<String>>>,
    meanwhile: Arc<Mutex<Option<(String, usize, Meanwhile)>>>,
    fails: Arc<Mutex<Vec<(String, usize)>>>,
    away: Arc<AtomicBool>,
    broken: Arc<AtomicBool>,
    /// Every request after so many fails.
    gone_after: Arc<Mutex<Option<usize>>>,
}

impl Watched {
    fn asked(&self, what: &str, path: &str) -> Result<()> {
        let request = format!("{what} {path}");
        let now = {
            let mut next = self.meanwhile.lock().unwrap();
            let due = match next.as_mut() {
                Some((at, skip, _)) if request.starts_with(at.as_str()) => {
                    let due = *skip == 0;
                    *skip = skip.saturating_sub(1);
                    due
                }
                _ => false,
            };
            due.then(|| next.take()).flatten()
        };
        let lost = {
            let mut fails = self.fails.lock().unwrap();
            let before = fails.len();
            fails.retain_mut(|(at, skip)| {
                if request.starts_with(at.as_str()) {
                    let Some(left) = skip.checked_sub(1) else { return false };
                    *skip = left;
                }
                true
            });
            fails.len() < before
        };
        let gone = {
            let mut requests = self.requests.lock().unwrap();
            requests.push(request);
            self.gone_after.lock().unwrap().is_some_and(|n| requests.len() > n)
        };
        if let Some((_, _, happens)) = now {
            happens();
        }
        match lost || gone || self.away.load(Ordering::SeqCst) {
            true => Err(cloud::Unavailable("the cloud is away".into()).into()),
            false if self.broken.load(Ordering::SeqCst) => Err(anyhow::anyhow!("the cloud refuses it")),
            false => Ok(()),
        }
    }

    fn ctx(&self) -> Ctx {
        let cfg = config::load().unwrap();
        let cloud = Cloud::new(Box::new(self.clone()), &cfg.device.id, &cfg.device.name);
        Ctx::with_cloud(cfg, cloud)
    }

    /// One game of 「全部同步」, and what the cloud was asked for it.
    fn upload(&self, key: &str) -> (Result<Outcome>, Vec<String>) {
        let ctx = self.ctx();
        let game = ctx.game(key).unwrap();
        let result = sync::upload(&ctx, &game);
        self.fails.lock().unwrap().clear();
        (result, std::mem::take(&mut *self.requests.lock().unwrap()))
    }

    /// In the next upload one request fails, as when the connection drops for
    /// a moment: the one after the first `skip` that start with `at`.
    fn losing(&self, at: &str, skip: usize) -> &Watched {
        self.fails.lock().unwrap().push((at.to_string(), skip));
        self
    }

    /// [`Watched::upload`], and `happens` at the first request that starts
    /// with `at`.
    fn upload_while(&self, key: &str, at: &str, happens: impl FnOnce() + Send + 'static) -> (Result<Outcome>, Vec<String>) {
        let (result, requests, came) = self.upload_and(key, at, 0, happens);
        assert!(came, "never asked for {at:?}: {requests:?}");
        (result, requests)
    }

    /// [`Watched::upload_while`] at the one after the first `skip` of them,
    /// and whether there was one.
    fn upload_and(&self, key: &str, at: &str, skip: usize, happens: impl FnOnce() + Send + 'static) -> (Result<Outcome>, Vec<String>, bool) {
        *self.meanwhile.lock().unwrap() = Some((at.to_string(), skip, Box::new(happens)));
        let (result, requests) = self.upload(key);
        let came = self.meanwhile.lock().unwrap().take().is_none();
        (result, requests, came)
    }

    /// The cloud and this device as 0.6 left them, with one version of `key`
    /// that the user made by hand.
    fn left_by_06(&self, key: &str) {
        let (game, me) = (self.ctx().game(key).unwrap(), config::load().unwrap().device);
        let local = snapshot::local_state(&game).unwrap();
        let (meta, zip) = snapshot::build(&game, &local, Trigger::Manual, None, (&me.id, &me.name), "").unwrap();
        let repo = Repo::new(self.clone());
        repo.upload(&meta, &zip).unwrap();
        repo.put_game(&CloudGame::from(&game)).unwrap();
        self.requests.lock().unwrap().clear();
        state::update_game(key, |g| {
            g.last_synced_id = Some(meta.id.clone());
            g.last_synced_hash = Some(meta.content_hash.clone());
            g.last_sync_at = Some(meta.created_at);
            g.cloud_def_uploaded = true;
        })
        .unwrap();
    }

    /// The saves of `key` changed and can't be uploaded now: they wait.
    fn queue(&self, b: &Bench, key: &str, text: &str) {
        let before = waiting(key);
        b.write(key, text);
        self.away.store(true, Ordering::SeqCst);
        let (result, _) = self.upload(key);
        self.away.store(false, Ordering::SeqCst);
        assert!(matches!(result, Ok(Outcome::Queued { .. })), "{result:?}");
        assert_eq!(waiting(key), before + 1);
    }

    /// [`Watched::upload`] with the cloud going away at the first request
    /// that starts with `at`, and the game's backup turned off right then.
    fn upload_while_lost_and_off(&self, key: &'static str, at: &str) -> Result<Outcome> {
        let away = self.away.clone();
        let (result, _) = self.upload_while(key, at, move || {
            auto_sync(key, false);
            away.store(true, Ordering::SeqCst);
        });
        self.away.store(false, Ordering::SeqCst);
        result
    }

    /// `sync` with the cloud going away at its first request, while another
    /// program is at the state file. Noting that the cloud is away has to wait
    /// for that program, which does `step` before it lets go
    /// ([`second_program`]).
    fn lost_while_another_program(&self, step: &str, sync: impl FnOnce() -> Result<Outcome>) -> Result<Outcome> {
        let mut program = another_program(step);
        let (away, (tell, started)) = (self.away.clone(), channel());
        let happens = move || {
            tell.send(program.spawn().unwrap()).unwrap();
            let lock = paths::state_file().with_file_name("state.lock");
            until("the other program is at the state file", || FileLock::is_held(&lock));
            away.store(true, Ordering::SeqCst);
        };
        *self.meanwhile.lock().unwrap() = Some((String::new(), 0, Box::new(happens)));
        let result = sync();
        self.away.store(false, Ordering::SeqCst);
        assert!(started.try_recv().expect("the cloud is asked").wait().unwrap().success());
        result
    }

    /// The versions of a game, oldest first.
    fn versions(&self, key: &str) -> Vec<String> {
        self.versions_on(key, "main")
    }

    /// The ones on its save line `line`.
    fn versions_on(&self, key: &str, line: &str) -> Vec<String> {
        let dir = format!("games/{key}/saves/{line}/");
        let name = |p: String| p.strip_prefix(&dir)?.strip_suffix(".json").map(str::to_string);
        self.inner.paths().into_iter().filter_map(name).filter(|id| v2::is_snapshot_id(id)).collect()
    }

    /// The saves in the version this device is at, as the cloud has them.
    fn newest(&self, key: &str) -> String {
        let id = state::game(key).last_synced_id.unwrap();
        // In the folder of the game's card, which another device may have named.
        let game = config::load().unwrap().game(key).and_then(|g| g.record.clone()).unwrap_or(key.into());
        let pack = self.inner.peek(&format!("games/{game}/packs/{id}.zip")).unwrap();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(pack)).unwrap();
        let name = zip.file_names().find(|n| n.ends_with("slot1.sav")).unwrap().to_string();
        let mut text = String::new();
        zip.by_name(&name).unwrap().read_to_string(&mut text).unwrap();
        text
    }

    /// The content of a version is gone, and it is marked as such.
    fn lose(&self, key: &str, id: &str) {
        self.inner.remove(&format!("games/{key}/packs/{id}.zip")).unwrap();
        let device = config::load().unwrap().device.id;
        saves::mark(self.inner.as_ref(), &Place::of_key(key), &mut LineCache::default(), id, &[id.to_string()], &device, Utc::now()).unwrap();
        assert!(self.lost(key, id));
    }

    /// Its content is in the cloud.
    fn holds(&self, key: &str, id: &str) -> bool {
        self.inner.paths().contains(&format!("games/{key}/packs/{id}.zip"))
    }

    fn lost(&self, key: &str, id: &str) -> bool {
        self.inner.paths().contains(&format!("games/{key}/saves/main/{id}{}", v2::MARK_SUFFIX))
    }
}

impl Store for Watched {
    fn kind(&self) -> &'static str {
        "memory"
    }
    fn label(&self) -> String {
        "memory".to_string()
    }
    fn check(&self) -> Result<()> {
        Ok(())
    }
    fn list(&self, dir: &str) -> Result<Vec<Entry>> {
        self.asked("list", dir)?;
        self.inner.list(dir)
    }
    fn read(&self, path: &str) -> Result<Option<Vec<u8>>> {
        self.asked("read", path)?;
        self.inner.read(path)
    }
    fn download(&self, path: &str, dest: &Path) -> Result<()> {
        self.asked("download", path)?;
        self.inner.download(path, dest)
    }
    fn write(&self, path: &str, data: &[u8]) -> Result<()> {
        self.asked("write", path)?;
        self.inner.write(path, data)
    }
    fn upload(&self, path: &str, src: &Path) -> Result<()> {
        self.asked("upload", path)?;
        self.inner.upload(path, src)
    }
    fn remove(&self, path: &str) -> Result<()> {
        self.asked("remove", path)?;
        self.inner.remove(path)
    }
}

/// This test program started again, to do `step` ([`second_program`]). It has
/// the data folder from this one's environment. What goes wrong in it is said
/// on stderr.
fn another_program(step: &str) -> Command {
    let mut program = Command::new(std::env::current_exe().unwrap());
    program.args(["second_program", "--exact", "--nocapture"]).env(STEP, step).stdout(Stdio::null());
    program
}

/// The user turns the backup of `key` off.
fn off(key: &'static str) -> impl FnOnce() + Send {
    move || auto_sync(key, false)
}

#[track_caller]
fn held(result: &Result<Outcome>) -> Withheld {
    let e = result.as_ref().expect_err("held back");
    Withheld::of(e).unwrap_or_else(|| panic!("failed for another reason: {e:#}")).clone()
}

/// Requests that change something in the cloud.
fn writes(requests: &[String]) -> Vec<&String> {
    requests.iter().filter(|r| ["write ", "upload ", "remove "].iter().any(|w| r.starts_with(w))).collect()
}

/// A game whose backup is off: the cloud isn't asked a thing about it.
#[test]
fn nothing_is_asked_of_the_cloud_for_a_game_that_is_off() {
    let b = Bench::new(true);
    let cloud = Watched::default();
    b.add("own", Kind::Own, false);
    b.add("off", Kind::Backup, false);
    let (result, requests) = cloud.upload("own");
    assert!(matches!(result, Ok(Outcome::Uploaded { .. })) && !writes(&requests).is_empty(), "{result:?}");
    let (result, requests) = cloud.upload("off");
    assert_eq!((held(&result), requests), (Withheld::NotBackedUp, Vec::new()));
    assert_eq!(waiting("off"), 0);
}

/// Turned off while its saves in the cloud are being looked at: nothing is
/// written there.
#[test]
fn turned_off_while_the_cloud_is_read_nothing_is_written() {
    let b = Bench::new(true);
    let cloud = Watched::default();
    b.add("tale", Kind::Backup, true);
    let (result, requests) = cloud.upload_while("tale", "", off("tale"));
    assert_eq!((held(&result), writes(&requests)), (Withheld::NotBackedUp, Vec::new()));
    b.untouched("tale");
}

/// Whichever request to the cloud it is turned off during, no upload begins
/// after that: not for a new game, whose card in the cloud comes first, nor
/// for one the cloud has, nor for a version that waited. Nothing more waits
/// than before, and what stayed here doesn't count as synced: turned on
/// again, it goes up.
#[test]
fn turned_off_at_any_request_no_upload_begins_after_it() {
    let uploaded = |r: &Result<Outcome>| matches!(r, Ok(Outcome::Uploaded { .. }));
    // In the cloud before, waiting before, and uploads when it stays on.
    for (has, waits, all) in [(0, 0, 1), (1, 0, 1), (0, 1usize, 2)] {
        let (mut held_back, mut finished) = (0, 0);
        for n in 0.. {
            let b = Bench::new(true);
            let cloud = Watched::default();
            b.add("tale", Kind::Backup, true);
            if has > 0 {
                assert!(uploaded(&cloud.upload("tale").0));
            }
            if waits > 0 {
                cloud.queue(&b, "tale", "played on, the first time");
            }
            b.write("tale", "played on for the second time");
            let synced = state::game("tale").last_synced_id;
            let (result, requests, came) = cloud.upload_and("tale", "", n, off("tale"));
            let sent: Vec<usize> = (0..requests.len()).filter(|i| requests[*i].starts_with("upload ")).collect();
            if !came {
                assert!(uploaded(&result) && sent.len() == all, "{result:?}: {requests:?}");
                break;
            }
            let at = format!("{has} there, {waits} waiting, turned off at {n}, {}", requests[n]);
            assert!(sent.iter().all(|i| *i <= n), "{at}: {requests:?}");
            assert_eq!((cloud.versions("tale").len(), waiting("tale")), (has + sent.len(), waits.saturating_sub(sent.len())), "{at}");
            if sent.len() == all {
                assert!(uploaded(&result), "{at}: {result:?}");
                finished += 1;
                continue;
            }
            assert_eq!((held(&result), state::game("tale").last_synced_id), (Withheld::NotBackedUp, synced), "{at}");
            auto_sync("tale", true);
            assert!(uploaded(&cloud.upload("tale").0), "{at}");
            assert_eq!((cloud.versions("tale").len(), waiting("tale")), (has + all, 0), "{at}");
            held_back += 1;
        }
        assert!(held_back > 0 && finished > 0, "{held_back} held back, {finished} finished");
    }
}

/// What the cloud has of a game whose saves changed here since.
#[derive(Debug, Clone, Copy, PartialEq)]
enum There {
    /// Nothing, nor of any other game.
    Nothing,
    /// The version before, synced days ago: its card is read again.
    DaysOld,
    /// The version before without its content, which is put right first.
    Lost,
    /// The version before as 0.6 wrote it: the cloud is brought up to date
    /// first.
    OldFormat,
    /// Nothing, and the version before waits here.
    Waiting,
    /// The version the saves here still are, without its content: it is put
    /// back from them.
    LostHere,
    /// Two versions, the first without its content, which nobody has any
    /// more: that one is let go.
    LostForGood,
    /// The version before, on one of the two cards the game has by now: they
    /// become one.
    TwoCards,
    /// Nothing, and this device keeps its saves to itself: its own line is
    /// noted here.
    OwnLine,
    /// The game under another id, from another device: it is noted here that
    /// it is that one.
    AnotherId,
    /// The saves here, from a device that has them in another folder: it is
    /// noted here which folder is which.
    AnotherFolder,
    /// The version before, and by now Steam Cloud is on for the game again:
    /// it is noted here that it is only backed up.
    SteamCloudAgain,
    /// More versions than the user keeps, on the day of the clean-up.
    Crowded,
}

/// This device looked at the cloud's layout and at the game's card days ago.
fn looked_days_ago() {
    let then = Some(Utc::now() - chrono::Duration::days(3));
    state::update(|s| {
        s.cloud.checked_at = then;
        s.games.get_mut("tale").unwrap().line.as_mut().unwrap().checked_at = then;
    })
    .unwrap();
}

fn played_on(there: There) -> (Bench, Watched) {
    let (b, cloud) = (Bench::new(true), Watched::default());
    b.add("tale", Kind::Backup, true);
    let uploads = |text: &str| {
        b.write("tale", text);
        let (result, _) = cloud.upload("tale");
        assert!(matches!(result, Ok(Outcome::Uploaded { .. })), "{there:?}: {result:?}");
    };
    match there {
        There::Nothing => {}
        There::OldFormat => cloud.left_by_06("tale"),
        There::Waiting => cloud.queue(&b, "tale", "played on, the first time"),
        There::DaysOld | There::Lost => uploads("tale v1"),
        There::LostHere => uploads("the saves here"),
        There::LostForGood => ["tale v1", "played on, the first time"].into_iter().for_each(uploads),
        There::TwoCards => {
            // Both say which game they are: one name isn't enough.
            change(|c| tale(c).game = Some("tale".into()));
            uploads("tale v1");
            let ids = library::load(cloud.inner.as_ref(), &mut Default::default()).unwrap().records.remove(0).ids;
            let other = library::new_record("Tale of tale", &ids, "main", "d-other", Utc::now());
            library::save(cloud.inner.as_ref(), &other, "d-other", Utc::now()).unwrap();
        }
        There::OwnLine => change(|c| c.independent_saves = true),
        There::AnotherId => {
            // Both say which game they are here too.
            b.add("other", Kind::Backup, true);
            change(|c| c.games.iter_mut().for_each(|g| g.game = Some("tale".into())));
            assert!(matches!(cloud.upload("other").0, Ok(Outcome::Uploaded { .. })));
            change(|c| c.games.retain(|g| g.key == "tale"));
        }
        There::AnotherFolder => {
            let there = b.tmp.path().join("games/tale/profile");
            fs::create_dir_all(&there).unwrap();
            fs::write(there.join("slot1.sav"), "the saves here").unwrap();
            change(|c| tale(c).saves = vec!["{install}/profile/**".into()]);
            assert!(matches!(cloud.upload("tale").0, Ok(Outcome::Uploaded { .. })));
            // This device hasn't synced it yet, and has them where it always had.
            fs::remove_dir_all(&there).unwrap();
            change(|c| tale(c).saves = vec!["{install}/save/**".into()]);
            state::update(|s| drop(s.games.remove("tale"))).unwrap();
        }
        There::SteamCloudAgain => {
            uploads("tale v1");
            change(|c| tale(c).store.as_mut().unwrap().mode = StoreMode::Managed);
            // Steam synced it here before, and has it nowhere as off.
            let appid = config::load().unwrap().game("tale").unwrap().store.as_ref().unwrap().appid;
            let files = b.tmp.path().join("steam/userdata").join(ACCOUNT).join(appid.to_string());
            fs::create_dir_all(&files).unwrap();
            fs::write(files.join("remotecache.vdf"), "").unwrap();
        }
        There::Crowded => {
            change(|c| c.retention = Retention { keep_recent: 1, keep_daily_days: 0 });
            ["tale v1", "played on, the first time", "played on for the second time"].into_iter().for_each(uploads);
            state::update_game("tale", |g| g.cleaned_at = Some(Utc::now() - chrono::Duration::days(2))).unwrap();
        }
    }
    if matches!(there, There::Lost | There::LostHere | There::LostForGood) {
        cloud.lose("tale", &cloud.versions("tale")[0]);
    }
    if matches!(there, There::DaysOld | There::TwoCards) {
        looked_days_ago();
    }
    b.write("tale", "the saves here");
    (b, cloud)
}

/// The game writes its saves, or they are cleared away, while 「全部同步」 is
/// at it: whichever request to the cloud that is during, the game hasn't
/// failed. What changed before its upload begins is in it, and saves that
/// are gone add no version. From then on it needs the saves here no more.
#[test]
fn saves_that_change_at_any_request_are_no_failure() {
    let (mut failed, mut tried) = (Vec::new(), 0);
    for there in [There::Nothing, There::DaysOld, There::Lost] {
        for gone in [false, true] {
            for n in 0.. {
                let (b, cloud) = played_on(there);
                let (save, synced) = (b.save_file("tale"), state::game("tale").last_synced_id);
                let (result, requests, _) = cloud.upload_and("tale", "", n, move || match gone {
                    true => fs::remove_file(save).unwrap(),
                    false => fs::write(save, "written by the game meanwhile").unwrap(),
                });
                let at = format!("{there:?}, {} at {n}, {}", if gone { "gone" } else { "written" }, requests[n]);
                tried += 1;
                let outcome = match result {
                    Ok(outcome) => outcome,
                    Err(e) => {
                        failed.push(format!("{at}: {e:#}"));
                        continue;
                    }
                };
                assert_eq!(waiting("tale"), 0, "{at}");
                let begun = requests.iter().position(|r| r.starts_with("upload "));
                let packed = begun == Some(n);
                match outcome {
                    Outcome::Uploaded { .. } => {
                        assert!(packed || !gone, "{at}: {requests:?}");
                        assert_eq!(cloud.newest("tale"), if packed { "the saves here" } else { "written by the game meanwhile" }, "{at}");
                    }
                    Outcome::NothingToSave | Outcome::Skipped { .. } => {
                        assert!(gone && begun.is_none(), "{at}: {requests:?}");
                        assert_eq!(state::game("tale").last_synced_id, synced, "{at}");
                    }
                    other => panic!("{at}: {other:?}"),
                }
                if packed {
                    break;
                }
            }
        }
    }
    assert!(failed.is_empty(), "failed at {} of {tried} moments: {failed:#?}", failed.len());
}

/// Saves that changed before they were packed are looked at once more, from
/// the start, and the settings are asked all over again with them: turned
/// off at any request from then on, no upload begins after that.
#[test]
fn turned_off_while_it_starts_over_no_upload_begins_after_it() {
    for n in 0.. {
        let (b, cloud) = played_on(There::Nothing);
        let (save, next) = (b.save_file("tale"), cloud.meanwhile.clone());
        let (result, requests, came) = cloud.upload_and("tale", "write library/", 0, move || {
            fs::write(save, "written by the game meanwhile").unwrap();
            *next.lock().unwrap() = Some((String::new(), n, Box::new(off("tale"))));
        });
        let sent: Vec<usize> = (0..requests.len()).filter(|i| requests[*i].starts_with("upload ")).collect();
        if !came {
            assert!(matches!(result, Ok(Outcome::Uploaded { .. })) && sent.len() == 1, "{result:?}: {requests:?}");
            assert_eq!(cloud.newest("tale"), "written by the game meanwhile");
            break;
        }
        let off_at = requests.iter().position(|r| r.starts_with("write library/")).unwrap() + 1 + n;
        let at = format!("turned off at {off_at}, {}", requests[off_at]);
        assert!(sent.iter().all(|i| *i <= off_at), "{at}: {requests:?}");
        assert_eq!((cloud.versions("tale").len(), waiting("tale")), (sent.len(), 0), "{at}");
        if sent.is_empty() {
            assert_eq!((held(&result), state::game("tale").last_synced_id), (Withheld::NotBackedUp, None), "{at}");
            auto_sync("tale", true);
            assert!(matches!(cloud.upload("tale").0, Ok(Outcome::Uploaded { .. })), "{at}");
        }
        assert_eq!(cloud.newest("tale"), "written by the game meanwhile", "{at}");
    }
}

/// What makes the cloud ready for a version that goes up, and a request of it
/// that is made again when it failed: a new cloud gets its layout, a game's
/// card is read again after a day, and what 0.6 wrote is brought up to date.
const MADE_READY: [(There, &str); 3] =
    [(There::Nothing, "write format.json"), (There::DaysOld, "read library/tale.json"), (There::OldFormat, "write format.json")];

/// What this device notes about a game: the version it is at with the manifest
/// of it, and what waits for the cloud, to the byte. Not where the cloud keeps
/// the game: it may learn that by looking.
fn noted(key: &str) -> (Value, Option<Vec<u8>>, BTreeMap<String, (Vec<u8>, SystemTime)>) {
    let st = GameState { line: None, ..state::game(key) };
    let manifest = fs::read(paths::data_dir().join("lines").join(format!("{key}.base.json"))).ok();
    (serde_json::to_value(st).unwrap(), manifest, tree(&paths::pending_dir().join(key)))
}

/// `sync` turns the game's backup off before an upload has begun: none begins
/// after that, nothing more waits than before, and what this device goes by
/// stays as it was. Turned on again, the saves go up. Returns what the cloud
/// was asked until it was held back.
#[track_caller]
fn stays_here(at: &str, there: There, sync: impl FnOnce(&Watched) -> (Result<Outcome>, Vec<String>)) -> Vec<String> {
    let (b, cloud) = played_on(there);
    let (before, has, waits) = (noted("tale"), cloud.versions("tale").len(), waiting("tale"));
    let (result, requests) = sync(&cloud);
    assert!(!requests.iter().any(|r| r.starts_with("upload ")), "{at}: {result:?}, {requests:?}");
    assert_eq!(result.as_ref().err().and_then(Withheld::of), Some(&Withheld::NotBackedUp), "{at}: {result:?}");
    assert!(noted("tale") == before && cloud.versions("tale").len() == has, "{at}: something changed");
    assert_eq!(b.read("tale"), "the saves here", "{at}");

    auto_sync("tale", true);
    assert!(matches!(cloud.upload("tale").0, Ok(Outcome::Uploaded { .. })), "{at}");
    assert_eq!((cloud.versions("tale").len(), waiting("tale"), cloud.newest("tale")), (has + waits + 1, 0, "the saves here".into()), "{at}");
    requests
}

/// A request fails while the cloud is made ready, and right before it is
/// carried out after all another program turns the backup off: the app's
/// settings are open while 「全部同步」 runs from the Decky panel.
#[test]
fn turned_off_by_another_program_while_the_cloud_is_made_ready_again_no_upload_begins() {
    for (there, request) in MADE_READY {
        stays_here(&format!("{there:?}"), there, |cloud| {
            let (result, requests, came) = cloud.losing(request, 0).upload_and("tale", request, 1, || {
                assert!(another_program("at once turns it off").status().unwrap().success());
            });
            assert!(came, "{there:?}: not asked again: {requests:?}");
            (result, requests)
        });
    }
}

/// Whichever request fails while the cloud is made ready, the second try goes
/// well: with the backup on nobody notices, and the saves go up in the same
/// sync. Turned off meanwhile they stay here, although nothing is in their way
/// any more; the latest moment for that is the last request before the upload.
/// Bringing what 0.6 wrote up to date takes many requests, and the ones that
/// write stand for all of them.
#[test]
fn turned_off_while_the_cloud_is_made_ready_again_no_upload_begins() {
    let begins = |requests: &[String]| requests.iter().position(|r| r.starts_with("upload "));
    for (there, _) in MADE_READY {
        let as_ever = {
            let (_b, cloud) = played_on(there);
            cloud.upload("tale").1
        };
        let mut again = 0;
        for (k, request) in as_ever.iter().enumerate().take(begins(&as_ever).unwrap()) {
            if there == There::OldFormat && !request.starts_with("write ") {
                continue;
            }
            let at = format!("{there:?}, {k} fails, {request}");
            let upload = {
                let (_b, cloud) = played_on(there);
                let has = cloud.versions("tale").len();
                let (result, requests) = cloud.losing("", k).upload("tale");
                let Some(upload) = begins(&requests) else {
                    // Nobody knows what the cloud has of the game: the saves wait.
                    assert!(matches!(result, Ok(Outcome::Queued { .. })), "{at}: {result:?}");
                    continue;
                };
                assert!(matches!(result, Ok(Outcome::Uploaded { .. })), "{at}: {result:?}");
                assert_eq!((cloud.versions("tale").len(), waiting("tale")), (has + 1, 0), "{at}");
                upload
            };
            stays_here(&at, there, |cloud| {
                let (result, requests, _) = cloud.losing("", k).upload_and("tale", "", upload - 1, off("tale"));
                (result, requests)
            });
            again += 1;
        }
        assert!(again >= 3, "{there:?}: {again}");
    }
}

/// The second try fails too. There is no third, not even once the cloud is
/// back: it would come after the settings were asked. With the backup on the
/// saves wait, and go up with the next sync. Turned off right then, they don't
/// even wait.
#[test]
fn turned_off_as_the_cloud_cannot_be_made_ready_nothing_waits() {
    let lost_twice = |cloud: &Watched, request: &str, on: bool| {
        let (result, requests, came) = cloud.losing(request, 0).losing(request, 1).upload_and("tale", request, 1, move || auto_sync("tale", on));
        assert!(came, "not asked again: {requests:?}");
        (result, requests)
    };
    for (there, request) in MADE_READY {
        {
            let (_b, cloud) = played_on(there);
            let has = cloud.versions("tale").len();
            let (result, requests) = lost_twice(&cloud, request, true);
            assert!(!requests.iter().any(|r| r.starts_with("upload ")), "{there:?}: {result:?}, {requests:?}");
            assert!(matches!(result, Ok(Outcome::Queued { .. })), "{there:?}: {result:?}");
            assert_eq!((waiting("tale"), cloud.versions("tale").len()), (1, has), "{there:?}");
            assert!(matches!(cloud.upload("tale").0, Ok(Outcome::UpToDate)), "{there:?}");
            assert_eq!((cloud.versions("tale").len(), waiting("tale"), cloud.newest("tale")), (has + 1, 0, "the saves here".into()), "{there:?}");
        }
        stays_here(&format!("{there:?}"), there, |cloud| lost_twice(cloud, request, false));
    }
}

/// Turned off at the very request that fails, there is no second try: nothing
/// more is written to the cloud, and what waited from before still waits. Only
/// the lock of an upgrade is taken away, so that no other device has to wait
/// for this one.
#[test]
fn turned_off_as_making_the_cloud_ready_fails_nothing_more_is_written() {
    for (there, request) in MADE_READY.into_iter().chain([(There::Waiting, "write format.json")]) {
        let requests = stays_here(&format!("{there:?}"), there, |cloud| cloud.losing(request, 0).upload_while("tale", request, off("tale")));
        let failed = requests.iter().position(|r| r == request).unwrap();
        let after = writes(&requests[failed + 1..]);
        assert!(after.iter().all(|r| *r == "remove upgrade.lock.json"), "{there:?}: {after:?}");
    }
}

/// Turned off just as the cloud turns out to be away: what changed here
/// doesn't wait for it either.
#[test]
fn turned_off_as_the_cloud_goes_away_nothing_waits() {
    let b = Bench::new(true);
    let cloud = Watched::default();
    b.add("tale", Kind::Backup, true);
    assert_eq!(held(&cloud.upload_while_lost_and_off("tale", "")), Withheld::NotBackedUp);
    b.untouched("tale");

    // The same while what waited from before is being sent.
    auto_sync("tale", true);
    cloud.queue(&b, "tale", "played on, the first time");
    b.write("tale", "played on for the second time");
    assert_eq!(held(&cloud.upload_while_lost_and_off("tale", "upload ")), Withheld::NotBackedUp);
    assert_eq!((waiting("tale"), cloud.versions("tale").len()), (1, 0), "what waited still waits, and nothing else");
}

/// Not a test of its own: what [`another_program`] runs. It lets go of the
/// state file once the sync that waits for it has found the cloud away and the
/// settings are changed; "at once" it changes them without any of that.
#[test]
fn second_program() {
    let Ok(step) = std::env::var(STEP) else { return };
    if step == "sync all" {
        let plan = batch::plan(&config::load().unwrap(), &Scope::Library);
        let report = batch::start().unwrap().run(Ctx::load().unwrap(), &plan, &Direct(Arc::default()));
        let said: Vec<String> = report.games.iter().map(|i| format!("{}={}", i.key, said(&i.done))).collect();
        return fs::write(paths::data_dir().join("second-program.txt"), said.join("\n")).unwrap();
    }
    let change_them = |step: &str| match step {
        "turns it off" => auto_sync("tale", false),
        "removes it" => change(|c| c.games.clear()),
        "connects another cloud" => change(|c| c.cloud = CloudConfig::LocalFolder { path: paths::data_dir().join("other-cloud") }),
        other => panic!("{other}?"),
    };
    if let Some(step) = step.strip_prefix("at once ") {
        return change_them(step);
    }
    let log = paths::logs_dir().join("sync.log");
    let found_away = || fs::read_to_string(&log).unwrap_or_default().matches("tale: offline").count();
    let before = found_away();
    state::update(|_| {
        until("the sync finds the cloud away", || found_away() > before);
        change_them(&step);
    })
    .unwrap();
}

/// The cloud can't be reached, and before the sync goes on from there it waits
/// for another program. What that one changed in the settings meanwhile counts:
/// the saves here aren't put in the queue. What waited before stays as it was,
/// and so does the version this device counts as synced.
#[test]
fn changed_by_another_program_as_the_cloud_goes_away_nothing_waits() {
    let steps = [("turns it off", Withheld::NotBackedUp), ("removes it", Withheld::Gone), ("connects another cloud", Withheld::OtherCloud)];
    for (step, why) in steps {
        // In the cloud before, waiting before.
        for (has, waits) in [(0, 0), (1, 0), (0, 1)] {
            let (b, cloud) = (Bench::new(true), Watched::default());
            b.add("tale", Kind::Backup, true);
            if has > 0 {
                assert!(matches!(cloud.upload("tale").0, Ok(Outcome::Uploaded { .. })));
            }
            if waits > 0 {
                cloud.queue(&b, "tale", "played on, the first time");
            }
            b.write("tale", "played on for the second time");
            let queue = paths::pending_dir().join("tale");
            let (synced, queued) = (state::game("tale").last_synced_id, tree(&queue));
            let sent = std::cell::RefCell::new(Vec::new());
            let result = cloud.lost_while_another_program(step, || {
                let (result, requests) = cloud.upload("tale");
                *sent.borrow_mut() = requests;
                result
            });
            let at = format!("{step}, {has} there, {waits} waiting");
            let uploads: Vec<String> = sent.take().into_iter().filter(|r| r.starts_with("upload ")).collect();
            assert!(uploads.is_empty(), "{at}: {uploads:?}");
            assert_eq!(waiting("tale"), waits, "{at}: {result:?}");
            assert!(tree(&queue) == queued, "{at}: what waits stays as it was");
            assert_eq!((held(&result), state::game("tale").last_synced_id), (why.clone(), synced), "{at}");
            assert_eq!((b.read("tale").as_str(), cloud.versions("tale").len()), ("played on for the second time", has), "{at}");
        }
    }
}

/// Right then an ordinary game whose auto-sync is turned off waits for the
/// cloud as ever, and so does a game the user syncs by itself.
#[test]
fn what_else_is_synced_as_the_cloud_goes_away_still_waits() {
    for (kind, by_itself) in [(Kind::Own, false), (Kind::Own, true), (Kind::Backup, true)] {
        let (b, cloud) = (Bench::new(true), Watched::default());
        b.add("tale", kind, true);
        let result = cloud.lost_while_another_program("turns it off", || {
            let ctx = cloud.ctx();
            let game = ctx.game("tale").unwrap();
            match by_itself {
                true => sync::sync(&ctx, &game, Resolution::Auto, Trigger::SyncNow),
                false => sync::upload(&ctx, &game),
            }
        });
        assert!(matches!(result, Ok(Outcome::Queued { .. })), "{kind:?}, by itself: {by_itself}: {result:?}");
        assert_eq!(waiting("tale"), 1, "{kind:?}, by itself: {by_itself}");
    }
}

/// What waited from before isn't sent any more once the game is off. Turned
/// off in the middle, the version that is being sent is finished and the ones
/// after it keep waiting.
#[test]
fn what_waits_is_asked_about_version_by_version() {
    let b = Bench::new(true);
    let cloud = Watched::default();
    b.add("tale", Kind::Backup, true);
    cloud.queue(&b, "tale", "played on, the first time");
    cloud.queue(&b, "tale", "played on for the second time");
    let queue = tree(&paths::pending_dir().join("tale"));
    let (result, requests) = cloud.upload_while("tale", "", off("tale"));
    assert_eq!((held(&result), writes(&requests)), (Withheld::NotBackedUp, Vec::new()));
    assert!(tree(&paths::pending_dir().join("tale")) == queue, "what waits stays as it was");

    auto_sync("tale", true);
    let (result, _) = cloud.upload_while("tale", "upload ", off("tale"));
    assert_eq!(held(&result), Withheld::NotBackedUp);
    assert_eq!((waiting("tale"), cloud.versions("tale").len()), (1, 1));

    // Turned on again, the rest goes up.
    auto_sync("tale", true);
    let (result, _) = cloud.upload("tale");
    assert!(matches!(result, Ok(Outcome::UpToDate)), "{result:?}");
    assert_eq!((waiting("tale"), cloud.versions("tale").len()), (0, 2));
}

/// A version whose content is gone from the cloud is put right by the device
/// that made it. Not once the game is off, not even when it was turned off
/// while that device was finding out what is missing. Turned off after
/// anything of it was sent, it is finished, and the saves here don't go up
/// after it.
#[test]
fn turned_off_before_or_during_a_repair_nothing_follows() {
    let b = Bench::new(true);
    let cloud = Watched::default();
    b.add("tale", Kind::Backup, true);
    for text in ["tale v1", "played on, the first time"] {
        b.write("tale", text);
        assert!(matches!(cloud.upload("tale").0, Ok(Outcome::Uploaded { .. })));
    }
    let first = cloud.versions("tale")[0].clone();
    cloud.lose("tale", &first);

    // While what waited is being sent, which comes before the repair.
    cloud.queue(&b, "tale", "played on for the second time");
    b.write("tale", "and on, a third time, not uploaded");
    let (result, _) = cloud.upload_while("tale", "upload ", off("tale"));
    assert_eq!(held(&result), Withheld::NotBackedUp);
    assert_eq!((waiting("tale"), cloud.versions("tale").len()), (0, 3));
    assert!(cloud.lost("tale", &first), "the repair was made all the same");

    // While it is looked at.
    auto_sync("tale", true);
    let (result, requests) = cloud.upload_while("tale", &format!("read games/tale/saves/main/{first}.json"), off("tale"));
    assert_eq!((held(&result), writes(&requests)), (Withheld::NotBackedUp, Vec::new()));
    assert!(cloud.lost("tale", &first), "the repair was made all the same");
    assert_eq!((waiting("tale"), cloud.versions("tale").len()), (0, 3));

    // While it is repaired.
    auto_sync("tale", true);
    let (result, _) = cloud.upload_while("tale", "write ", off("tale"));
    assert_eq!(held(&result), Withheld::NotBackedUp);
    assert!(!cloud.lost("tale", &first), "the repair that was begun is finished");
    assert!(!cloud.versions("tale").iter().any(|id| id > &first && !cloud.holds("tale", id)), "every version left is whole");
    assert_eq!((waiting("tale"), cloud.versions("tale").len()), (0, 2), "the saves here stay here");

    auto_sync("tale", true);
    let (result, _) = cloud.upload("tale");
    assert!(matches!(result, Ok(Outcome::Uploaded { .. })), "{result:?}");
}

/// On a device that keeps its games to itself a new one gets a save line of
/// its own through 「全部同步」 too, and stays on it: the shared one, which other
/// devices follow, gets nothing.
#[test]
fn a_device_that_keeps_to_itself_uploads_to_a_line_of_its_own() {
    let b = Bench::new(true);
    let cloud = Watched::default();
    b.add("tale", Kind::Own, true);
    change(|c| c.independent_saves = true);
    let own = cloud::own_line_id(&config::load().unwrap().device.id, "tale");
    for (n, text) in ["tale v1", "played on, and longer than before"].into_iter().enumerate() {
        b.write("tale", text);
        let (result, _) = cloud.upload("tale");
        assert!(matches!(result, Ok(Outcome::Uploaded { .. })), "{result:?}");
        assert_eq!((cloud.versions_on("tale", &own).len(), cloud.versions("tale").len()), (n + 1, 0));
        assert_eq!(config::load().unwrap().game("tale").unwrap().line.as_ref(), Some(&own));
    }
}

/// Only 「全部同步」 asks the settings. A conversion syncs games that aren't
/// in the library, and they go their own way.
#[test]
fn a_sync_of_a_game_outside_the_library_goes_on() {
    let b = Bench::new(true);
    let cloud = Watched::default();
    b.add("tale", Kind::Own, true);
    let ctx = cloud.ctx();
    let game = ctx.game("tale").unwrap();
    change(|c| c.games.clear());
    let result = sync::sync(&ctx, &game, Resolution::Auto, Trigger::SyncNow);
    assert!(matches!(result, Ok(Outcome::Uploaded { .. })), "{result:?}");
    assert_eq!(cloud.versions("tale").len(), 1);
}

// ------------------------------------------------------------- the batch (B2)

/// What came of a game, in the words of the shared scenarios.
fn said(done: &Done) -> String {
    match done {
        Done::Uploaded { .. } => "uploaded".into(),
        Done::Unchanged => "unchanged".into(),
        Done::Queued { .. } => "queued".into(),
        Done::Choose => "choose".into(),
        Done::Failed(_) => "failed".into(),
        Done::Skipped(why) => format!("skipped:{}", why_said(why)),
    }
}

fn why_said(why: &Left) -> &'static str {
    match why {
        Left::NotHere => "notHere",
        Left::Itself => "itself",
        Left::NotBackedUp => "notBackedUp",
        Left::Running => "running",
        Left::Busy => "busy",
        Left::Paused => "paused",
        Left::OtherCloud => "otherCloud",
        Left::Unreadable(_) => "unreadable",
        Left::Changed => "changed",
    }
}

/// What came of each game it came to, in order.
fn results(report: &Report) -> Vec<(String, String)> {
    report.games.iter().map(|i| (i.key.clone(), said(&i.done))).collect()
}

fn scope_of(v: &Value) -> Scope {
    let keys = |v: &Value| v.as_array().unwrap().iter().map(|k| k.as_str().unwrap().to_string()).collect();
    if v["library"] == true {
        Scope::Library
    } else if let Some(picked) = v.get("picked") {
        Scope::Picked(keys(picked))
    } else {
        Scope::Source { name: v["source"]["name"].as_str().unwrap().into(), keys: keys(&v["source"]["keys"]) }
    }
}

/// A scenario of `fixtures/sync-all/scenarios.json` set up on a new bench:
/// the saves here then, by key, and what keeps the busy games busy.
fn set_up(b: &Bench, scenario: &Value) -> (BTreeMap<String, String>, Vec<Guard>) {
    let games: Vec<&Value> = scenario["games"].as_array().unwrap().iter().filter(|g| g["absent"] != true).collect();
    let key = |g: &Value| g["key"].as_str().unwrap().to_string();
    for g in &games {
        let kind = match g["kind"].as_str().unwrap_or("own") {
            "own" => Kind::Own,
            "backup" => Kind::Backup,
            "managed" => Kind::Managed,
            other => panic!("kind {other}?"),
        };
        b.add(&key(g), kind, true);
    }
    for g in &games {
        let k = key(g);
        let saves = g["saves"].as_str().unwrap();
        if saves == "new" {
            continue;
        }
        let ctx = Ctx::load().unwrap();
        let first = sync::upload(&ctx, &ctx.game(&k).unwrap());
        assert!(matches!(first, Ok(Outcome::Uploaded { .. })), "{k}: {first:?}");
        match saves {
            "synced" => {}
            "changed" => b.write(&k, &format!("{k} v2")),
            "newer" => b.another_device_uploads(&k, &format!("{k} from PC-B")),
            "both" => {
                b.another_device_uploads(&k, &format!("{k} from PC-B"));
                b.write(&k, &format!("{k} v2"));
            }
            "waiting" => {
                b.write(&k, &format!("{k} v2"));
                b.away();
                let ctx = Ctx::load().unwrap();
                let queued = sync::upload(&ctx, &ctx.game(&k).unwrap());
                b.back();
                assert!(matches!(queued, Ok(Outcome::Queued { .. })), "{k}: {queued:?}");
            }
            other => panic!("saves {other}?"),
        }
    }
    let mut busy = Vec::new();
    for g in &games {
        let k = key(g);
        if g["backup"] == false {
            auto_sync(&k, false);
        }
        if g["running"] == true {
            b.program.running.lock().unwrap().insert(k.clone());
        }
        if g["busy"] == true {
            busy.push(b.program.busy.begin(&k).unwrap());
        }
        if g["broken"] == true {
            let packs = b.cloud().join("games").join(&k).join("packs");
            fs::create_dir_all(packs.parent().unwrap()).unwrap();
            fs::write(packs, b"not a folder").unwrap();
        }
    }
    (games.iter().map(|g| (key(g), b.read(&key(g)))).collect(), busy)
}

/// What came of a scenario, `how` it ran: how many games it said it goes
/// through, the ones left out from the start and what came of the others.
fn as_expected(b: &Bench, scenario: &Value, how: &str, count: usize, left_out: &[(String, Left)], report: &Report, here: &BTreeMap<String, String>) {
    let name = format!("{} ({how})", scenario["name"].as_str().unwrap());
    assert_eq!(count as u64, scenario["count"].as_u64().unwrap(), "{name}: the games it goes through");
    assert_eq!(report.stopped, None, "{name}");
    let mut came: BTreeMap<String, String> = BTreeMap::new();
    for (key, done) in results(report) {
        assert!(came.insert(key.clone(), done).is_none(), "{name}: {key} twice");
    }
    // None of them uploads part of what waits: what went up is what it says
    // was uploaded.
    for i in &report.games {
        let up = match &i.done {
            Done::Uploaded { id } => Some(id),
            _ => None,
        };
        assert_eq!(i.uploaded.as_ref(), up, "{name}: {}: what went up", i.key);
    }
    for (key, why) in left_out {
        assert!(came.insert(key.clone(), format!("out:{}", why_said(why))).is_none(), "{name}: {key} left out and gone through");
    }
    for g in scenario["games"].as_array().unwrap() {
        let key = g["key"].as_str().unwrap();
        assert_eq!(came.remove(key).as_deref().unwrap_or("untouched"), g["expect"].as_str().unwrap(), "{name}: {key}");
        if g["absent"] == true {
            continue;
        }
        assert_eq!(b.history(key).len() as u64, g["versions"].as_u64().unwrap(), "{name}: {key}'s versions in the cloud");
        assert_eq!(waiting(key) as u64, g["waiting"].as_u64().unwrap_or(0), "{name}: {key}'s versions waiting here");
        assert_eq!(b.read(key), here[key], "{name}: {key}'s saves here");
    }
    assert_eq!(came, BTreeMap::new(), "{name}: games that aren't in it");
}

/// The shared scenarios, each set up from scratch for each way it runs: the
/// core's batch over every scope, and the API (the library is its only scope)
/// with a window and without one. The same results each time.
#[test]
fn shared_scenarios() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sync-all/scenarios.json");
    let all: Value = serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap();
    for scenario in all["scenarios"].as_array().unwrap() {
        let scope = scope_of(&scenario["scope"]);
        let mut ways = vec!["core"];
        if scope == Scope::Library {
            ways.extend(["API with a window", "API without a window"]);
        }
        for how in ways {
            let b = Bench::new(how != "API without a window");
            let (here, busy) = set_up(&b, scenario);
            let away = scenario["cloudAway"] == true;
            if away {
                b.away();
            }
            let (count, left_out, report) = match how {
                "core" => {
                    let (plan, report) = b.run(&scope);
                    (plan.len(), plan.left_out().to_vec(), report)
                }
                _ => {
                    let left_out = batch::plan(&config::load().unwrap(), &scope).left_out().to_vec();
                    let count = b.start() as usize;
                    (count, left_out, b.report())
                }
            };
            if away {
                b.back();
            }
            drop(busy);
            as_expected(&b, scenario, how, count, &left_out, &report, &here);
            assert!(b.program.busy.is_idle(), "every game it marked is let go");
        }
    }
}

/// Asked for again while one runs, through the API of either program that
/// serves it in this one, or by the window: refused. Once it is over it can
/// be asked for again.
#[test]
fn a_second_one_while_it_runs_is_refused() {
    for window in [true, false] {
        let b = Bench::new(window);
        b.add("first", Kind::Own, true);
        b.add("next", Kind::Own, true);
        let stopped = b.stop_after("first");
        let (status, v) = b.request("POST", "/v1/sync-all");
        assert_eq!(status, 409, "{v}");
        let other = localapi::start_with(FakeHost(Arc::new(Program { window: !window, ..Default::default() })), Options::default()).unwrap();
        let (status, v) = request(&other, "POST", "/v1/sync-all");
        assert_eq!(status, 409, "the other program in this one: {v}");
        assert!(batch::start().is_none(), "the window");
        assert!(localapi::syncing_all(), "refused, the one that runs still does");
        drop(stopped);
        assert_eq!(b.ended(), ["first", "next"]);
        assert_eq!(b.tried(), ["first", "next"], "each game once");
        assert_eq!((b.history("first").len(), b.history("next").len()), (1, 1));
        b.program.reports.lock().unwrap().clear();
        assert_eq!(b.start(), 2, "asked for again");
        assert_eq!(results(&b.report()), [("first".into(), "unchanged".into()), ("next".into(), "unchanged".into())]);
    }
}

/// Paused in the middle: no game is started after that, and it says where it
/// ended. Going on, the next one does the rest.
#[test]
fn pausing_ends_it_before_the_next_game() {
    for window in [true, false] {
        let b = Bench::new(window);
        for key in ["first", "next", "last"] {
            b.add(key, Kind::Own, true);
        }
        let stopped = b.stop_after("first");
        pause::pause().unwrap();
        drop(stopped);
        let report = b.report();
        assert_eq!(results(&report), [("first".into(), "uploaded".into())]);
        assert_eq!(report.stopped, Some(batch::Stopped { why: Left::Paused, left: 2 }));
        assert_eq!(b.tried(), ["first"]);
        b.untouched("next");
        b.untouched("last");
        assert_eq!(b.request("POST", "/v1/sync-all").0, 409, "refused while paused");
        pause::resume().unwrap();
        assert_eq!(b.sync_all(), ["first", "next", "last"]);
        assert_eq!((b.history("next").len(), b.history("last").len()), (1, 1));
    }
}

/// The launch wrapper starts the game right after its own sync, which the
/// batch waited for: it is asked again then, and left alone. The rest goes on.
#[test]
fn a_game_started_while_it_waited_is_left_alone() {
    for window in [true, false] {
        let b = Bench::new(window);
        b.add("next", Kind::Own, true);
        b.add("last", Kind::Own, true);
        let log = paths::logs_dir().join("sync.log");
        let waits = || fs::read_to_string(&log).unwrap_or_default().matches("next: waiting for another sync").count();
        let held = sync::lock_game("next", &Gate::default()).unwrap();
        let before = waits();
        b.start();
        until("the batch waits for the game", || waits() > before);
        b.program.running.lock().unwrap().insert("next".into());
        drop(held);
        let report = b.report();
        assert_eq!(results(&report), [("next".into(), "skipped:running".into()), ("last".into(), "uploaded".into())]);
        b.untouched("next");
        assert!(b.program.busy.is_idle() && !sync::sync_running("next"), "it let go of the game");
    }
}

/// A game whose upload fails ends only itself: the others go on, the panel
/// can say what went wrong, nothing of it is held, and the next batch uploads
/// it. The count it started with isn't how many went up.
#[test]
fn a_game_that_fails_is_let_go_and_goes_up_the_next_time() {
    for window in [true, false] {
        let b = Bench::new(window);
        for key in ["first", "broken", "last"] {
            b.add(key, Kind::Own, true);
        }
        let packs = b.cloud().join("games").join("broken").join("packs");
        fs::create_dir_all(packs.parent().unwrap()).unwrap();
        fs::write(&packs, b"not a folder").unwrap();
        assert_eq!(b.start(), 3);
        let report = b.report();
        assert_eq!(results(&report), [("first".into(), "uploaded".into()), ("broken".into(), "failed".into()), ("last".into(), "uploaded".into())]);
        assert!(b.program.busy.is_idle() && !sync::sync_running("broken"), "it let go of the game");
        assert!(state::game("broken").last_error.is_some(), "the panel says what went wrong");
        assert_eq!(b.history("broken").len(), 0);

        fs::remove_file(&packs).unwrap();
        b.start();
        let report = b.report();
        assert!(matches!(report.of("broken"), Some(Done::Uploaded { .. })), "{report:?}");
        assert_eq!((b.history("broken").len(), waiting("broken")), (1, 0));
        assert_eq!(state::game("broken").last_error, None);
    }
}

/// The game is looked at again once its version went up, and the cloud is
/// gone right then: it still counts as uploaded, and the look says the cloud
/// can't be reached.
#[test]
fn an_upload_that_went_through_stays_one_when_looking_again_fails() {
    // How many requests the upload of a new game takes.
    let upload = {
        let b = Bench::new(true);
        b.add("tale", Kind::Own, true);
        let (result, requests) = Watched::default().upload("tale");
        assert!(matches!(result, Ok(Outcome::Uploaded { .. })), "{result:?}");
        requests.len()
    };
    let b = Bench::new(true);
    b.add("tale", Kind::Own, true);
    let cloud = Watched::default();
    *cloud.gone_after.lock().unwrap() = Some(upload);
    let plan = batch::plan(&config::load().unwrap(), &Scope::Library);
    let report = batch::start().unwrap().run(cloud.ctx(), &plan, &Direct(b.program.clone()));
    assert!(matches!(report.of("tale"), Some(Done::Uploaded { .. })), "{report:?}");
    assert_eq!(cloud.versions("tale").len(), 1);
    let look = report.games[0].check.as_ref().unwrap();
    assert!(matches!(look.status, sync::Status::Offline | sync::Status::Error), "{look:?}");
}

/// The app in the tray and `ludonimbus-agent` each run one at the same time:
/// each game goes up once, by whichever comes to it first, and the other finds
/// nothing left to upload.
#[test]
fn two_programs_at_once_upload_each_game_once() {
    let b = Bench::new(false);
    let keys = ["first", "next", "last"];
    for key in keys {
        b.add(key, Kind::Own, true);
    }
    let log = paths::logs_dir().join("sync.log");
    let waits = || fs::read_to_string(&log).unwrap_or_default().matches("first: waiting for another sync").count();
    let held = sync::lock_game("first", &Gate::default()).unwrap();
    let before = waits();
    b.start();
    let mut other = another_program("sync all").spawn().unwrap();
    until("both wait for the first game", || waits() >= before + 2);
    drop(held);
    let report = b.report();
    assert!(other.wait().unwrap().success());
    let theirs = fs::read_to_string(paths::data_dir().join("second-program.txt")).unwrap();
    for key in keys {
        assert_eq!((b.history(key).len(), waiting(key)), (1, 0), "{key}");
        let mine = said(report.of(key).unwrap());
        let other = theirs.lines().find_map(|l| l.strip_prefix(&format!("{key}="))).unwrap();
        let mut both = [mine.as_str(), other];
        both.sort();
        assert_eq!(both, ["unchanged", "uploaded"], "{key}: one of them uploads it");
    }
}

/// Planned for one cloud and run once another is connected (the window
/// planned it before the user switched): nothing of it goes anywhere.
#[test]
fn a_batch_planned_for_another_cloud_does_nothing() {
    let b = Bench::new(true);
    b.add("tale", Kind::Own, true);
    let plan = batch::plan(&config::load().unwrap(), &Scope::Library);
    let other = b.tmp.path().join("other-cloud");
    fs::create_dir_all(&other).unwrap();
    cloud::switch_to(CloudConfig::LocalFolder { path: other.clone() }, None).unwrap();
    let report = batch::start().unwrap().run(Ctx::load().unwrap(), &plan, &Direct(b.program.clone()));
    assert_eq!(report.stopped, Some(batch::Stopped { why: Left::OtherCloud, left: 1 }));
    assert_eq!((results(&report), b.tried()), (Vec::new(), Vec::<String>::new()));
    assert_eq!((tree(&b.cloud()).len(), tree(&other).len()), (0, 0));
}

/// The versions of `key` that wait in the queue here, oldest first.
fn queued(key: &str) -> Vec<String> {
    sync::pending_metas(key).into_iter().map(|m| m.id).collect()
}

/// Two versions of a game wait in the queue, and the first has gone up when
/// the rest is held back: the user turned its backup off, or connected
/// another cloud. The report says what went up as well as why the rest
/// didn't; another cloud ends it after that game, not at it.
#[test]
fn what_went_up_before_the_rest_was_held_back_is_said() {
    for another_cloud in [false, true] {
        let b = Bench::new(true);
        let cloud = Watched::default();
        b.add("tale", Kind::Backup, true);
        b.add("next", Kind::Own, true);
        cloud.queue(&b, "tale", "played on, the first time");
        cloud.queue(&b, "tale", "played on for the second time");
        let waited = queued("tale");
        let second = paths::pending_dir().join("tale").join(format!("{}.json", waited[1]));
        let before = (fs::read(&second).unwrap(), fs::metadata(&second).unwrap().modified().unwrap());
        let other = b.tmp.path().join("other-cloud");
        fs::create_dir_all(&other).unwrap();
        // During the upload of the first one: it goes on, the next isn't sent.
        let happens: Meanwhile = match another_cloud {
            false => Box::new(off("tale")),
            true => Box::new(move || cloud::switch_to(CloudConfig::LocalFolder { path: other }, None).unwrap()),
        };
        *cloud.meanwhile.lock().unwrap() = Some(("upload ".into(), 0, happens));
        let plan = batch::plan(&config::load().unwrap(), &Scope::Library);
        let report = batch::start().unwrap().run(cloud.ctx(), &plan, &Direct(b.program.clone()));
        let (at, why) = match another_cloud {
            false => ("turned off", Left::NotBackedUp),
            true => ("another cloud", Left::OtherCloud),
        };
        assert_eq!((cloud.versions("tale"), queued("tale")), (vec![waited[0].clone()], vec![waited[1].clone()]), "{at}");
        // Not even touched: on Windows another program may hold it open.
        assert!(before == (fs::read(&second).unwrap(), fs::metadata(&second).unwrap().modified().unwrap()), "{at}: the next one was written");
        let tale = &report.games[0];
        assert_eq!((tale.key.as_str(), &tale.done, tale.uploaded.as_deref()), ("tale", &Done::Skipped(why), Some(waited[0].as_str())), "{at}");
        assert!(tale.check.is_none(), "{at}: the rest of it was left as it was");
        match another_cloud {
            false => {
                assert_eq!(report.stopped, None);
                assert!(matches!(report.of("next"), Some(Done::Uploaded { .. })), "{report:?}");
            }
            true => {
                assert_eq!(report.stopped, Some(batch::Stopped { why: Left::OtherCloud, left: 1 }));
                assert_eq!((report.games.len(), cloud.versions("next").len()), (1, 0));
            }
        }
        assert_eq!(*b.program.done.lock().unwrap(), if another_cloud { Vec::<String>::new() } else { vec!["next".to_string()] }, "{at}");
    }
}

/// Three versions of a game wait in the queue, and the cloud goes away, or
/// refuses what comes, once two of them have gone up: the game waits, or it
/// failed, and the last of what went up is said too.
#[test]
fn what_went_up_before_the_cloud_went_away_or_refused_the_rest_is_said() {
    for refused in [false, true] {
        let b = Bench::new(true);
        let cloud = Watched::default();
        b.add("tale", Kind::Backup, true);
        for time in ["first", "second", "third"] {
            cloud.queue(&b, "tale", &format!("played on for the {time} time"));
        }
        let waited = queued("tale");
        let (away, broken) = (cloud.away.clone(), cloud.broken.clone());
        // At the upload of the third one: the first two are through by then.
        let happens: Meanwhile = match refused {
            false => Box::new(move || away.store(true, Ordering::SeqCst)),
            true => Box::new(move || broken.store(true, Ordering::SeqCst)),
        };
        *cloud.meanwhile.lock().unwrap() = Some(("upload ".into(), 2, happens));
        let plan = batch::plan(&config::load().unwrap(), &Scope::Library);
        let report = batch::start().unwrap().run(cloud.ctx(), &plan, &Direct(b.program.clone()));
        cloud.away.store(false, Ordering::SeqCst);
        cloud.broken.store(false, Ordering::SeqCst);
        let at = if refused { "refused" } else { "away" };
        assert_eq!(cloud.versions("tale"), waited[..2], "{at}");
        assert_eq!(queued("tale")[0], waited[2], "{at}: the third still waits");
        let tale = report.of("tale").unwrap();
        match refused {
            false => assert!(matches!(tale, Done::Queued { .. }), "{at}: {tale:?}"),
            true => assert!(matches!(tale, Done::Failed(e) if e.contains("the cloud refuses it")), "{at}: {tale:?}"),
        }
        assert_eq!(report.games[0].uploaded.as_deref(), Some(waited[1].as_str()), "{at}");
    }
}

/// Two versions of a game wait; while the first goes up, the user turns its
/// backup off and the file of the second can't be read for a moment (here
/// it reads as no version at all). Only what went up is said to have: the
/// report says the first, and the second still waits.
#[test]
fn a_version_that_still_waits_is_never_said_to_have_gone_up() {
    let b = Bench::new(true);
    let cloud = Watched::default();
    b.add("tale", Kind::Backup, true);
    cloud.queue(&b, "tale", "played on, the first time");
    cloud.queue(&b, "tale", "played on for the second time");
    let waited = queued("tale");
    let second = paths::pending_dir().join("tale").join(format!("{}.json", waited[1]));
    let (bytes, garbled) = (fs::read(&second).unwrap(), second.clone());
    let happens: Meanwhile = Box::new(move || {
        auto_sync("tale", false);
        fs::write(garbled, b"{ not a version").unwrap();
    });
    *cloud.meanwhile.lock().unwrap() = Some(("upload ".into(), 0, happens));
    let plan = batch::plan(&config::load().unwrap(), &Scope::Library);
    let report = batch::start().unwrap().run(cloud.ctx(), &plan, &Direct(b.program.clone()));
    fs::write(&second, bytes).unwrap();
    assert_eq!((cloud.versions("tale"), queued("tale")), (vec![waited[0].clone()], vec![waited[1].clone()]));
    let tale = &report.games[0];
    assert_eq!((&tale.done, tale.uploaded.as_deref()), (&Done::Skipped(Left::NotBackedUp), Some(waited[0].as_str())));
}

/// While 「全部同步」 waits for another sync of a game, the user moves where
/// its saves are (to a folder with none yet), or this device starts keeping a
/// line of its own: the game goes by that once it is its turn. Nothing of the
/// old folder goes up, and a game never synced goes to this device's line.
#[test]
fn settings_changed_while_it_waits_for_a_game_hold_for_it() {
    for moved in [true, false] {
        let b = Bench::new(true);
        b.add("tale", Kind::Own, true);
        let log = paths::logs_dir().join("sync.log");
        let waits = || fs::read_to_string(&log).unwrap_or_default().matches("tale: waiting for another sync").count();
        let held = sync::lock_game("tale", &Gate::default()).unwrap();
        let before = waits();
        assert_eq!(b.start(), 1);
        until("the batch waits for the game", || waits() > before);
        moved_or_own(&b, moved)();
        drop(held);
        let report = b.report();
        let at = if moved { "moved" } else { "a line of its own" };
        let saves: Vec<String> = tree(&b.cloud()).into_keys().filter(|p| p.starts_with("games/tale/saves/")).collect();
        match moved {
            true => {
                assert_eq!(results(&report), [("tale".into(), "unchanged".into())], "{at}");
                assert_eq!(saves, Vec::<String>::new(), "{at}");
            }
            false => {
                assert_eq!(results(&report), [("tale".into(), "uploaded".into())], "{at}");
                let own = cloud::own_line_id(&config::load().unwrap().device.id, "tale");
                assert!(!saves.is_empty() && saves.iter().all(|p| p.starts_with(&format!("games/tale/saves/{own}/"))), "{at}: {saves:#?}");
            }
        }
        assert_eq!(b.read("tale"), "tale v1", "{at}");
    }
}

/// The device starts keeping its saves to itself once the first game is
/// done: the next game, never synced before, goes to this device's own line,
/// as a sync of it alone would then. Each game goes by the settings of its
/// turn, the device's own too.
#[test]
fn a_setting_of_the_device_changed_meanwhile_holds_for_the_next_game() {
    let b = Bench::new(true);
    b.add("first", Kind::Own, true);
    b.add("later", Kind::Own, true);
    *b.program.hook.lock().unwrap() = Some(Box::new(|done| {
        if done == "first" {
            change(|c| c.independent_saves = true);
        }
    }));
    let (_, report) = b.run(&Scope::Library);
    b.program.hook.lock().unwrap().take();
    assert_eq!(results(&report), [("first".into(), "uploaded".into()), ("later".into(), "uploaded".into())]);
    let own = cloud::own_line_id(&config::load().unwrap().device.id, "later");
    let saves = |key: &str| tree(&b.cloud()).into_keys().filter(|p| p.starts_with(&format!("games/{key}/saves/"))).collect::<Vec<_>>();
    let later = saves("later");
    assert!(!later.is_empty() && later.iter().all(|p| p.starts_with(&format!("games/later/saves/{own}/"))), "{later:#?}");
    assert!(saves("first").iter().all(|p| p.starts_with("games/first/saves/main/")), "{:#?}", saves("first"));
}

/// The user moves the saves of `tale` to a folder that holds none, or lets
/// this device keep the games it syncs for the first time to itself.
fn moved_or_own(b: &Bench, moved: bool) -> Meanwhile {
    let elsewhere = b.tmp.path().join("games/tale/elsewhere");
    Box::new(move || match moved {
        true => {
            fs::create_dir_all(&elsewhere).unwrap();
            change(|c| c.game_mut("tale").unwrap().saves = vec!["{install}/elsewhere/**".into()]);
        }
        false => change(|c| c.independent_saves = true),
    })
}

/// When the cloud is asked what 「全部同步」 needs to know of a game: at the
/// first request, before the saves here are scanned, and at the last one
/// before they are packed.
const ASKED: [(&str, usize); 2] = [("read format.json", 0), ("list games/tale/saves/main", 1)];

/// How many times 「全部同步」 went again from the start with `key` because
/// the settings had changed, by the part of its log line that is the same in
/// every language (why it went again is said in the user's).
fn went_again(key: &str) -> usize {
    let log = fs::read_to_string(paths::logs_dir().join("sync.log")).unwrap_or_default();
    log.lines().filter(|l| l.contains(&format!("] {key}: ")) && l.ends_with("; once more, as the settings are now")).count()
}

/// Where the saves of a game are, or the line this device puts it on,
/// changes while 「全部同步」 asks the cloud about the game ([`ASKED`]).
/// Nothing of the folder the user left goes up, nor anything to the line
/// they left: the game goes again from there, as the settings are then.
#[test]
fn settings_changed_as_the_cloud_is_asked_hold_for_it() {
    for (at, skip) in ASKED {
        for moved in [true, false] {
            let b = Bench::new(true);
            let cloud = Watched::default();
            b.add("tale", Kind::Own, true);
            *cloud.meanwhile.lock().unwrap() = Some((at.into(), skip, moved_or_own(&b, moved)));
            let plan = batch::plan(&config::load().unwrap(), &Scope::Library);
            let report = batch::start().unwrap().run(cloud.ctx(), &plan, &Direct(b.program.clone()));
            let case = format!("{at} ({skip}), {}", if moved { "moved" } else { "a line of its own" });
            assert!(cloud.meanwhile.lock().unwrap().is_none(), "{case}: never asked");
            let own = cloud::own_line_id(&config::load().unwrap().device.id, "tale");
            let (shared, mine) = (cloud.versions("tale"), cloud.versions_on("tale", &own));
            match moved {
                true => assert_eq!((results(&report), shared, mine), (vec![("tale".into(), "unchanged".into())], vec![], vec![]), "{case}"),
                false => {
                    assert_eq!((results(&report), shared, mine.len()), (vec![("tale".into(), "uploaded".into())], vec![], 1), "{case}");
                    assert_eq!(report.games[0].uploaded.as_ref(), Some(&mine[0]), "{case}");
                }
            }
            assert_eq!(b.read("tale"), "tale v1", "{case}");
        }
    }
}

/// The same, while 「全部同步」 goes a game at a time as the desktop app's
/// window does today ([`sync::next_of`], then [`sync::upload`]): the game
/// is left as it was, nothing of it goes up or waits, and the next time it
/// goes by the settings as they are then.
#[test]
fn settings_changed_as_the_cloud_is_asked_hold_for_it_a_game_at_a_time() {
    for (at, skip) in ASKED {
        for moved in [true, false] {
            let b = Bench::new(true);
            let cloud = Watched::default();
            b.add("tale", Kind::Own, true);
            let case = format!("{at} ({skip}), {}", if moved { "moved" } else { "a line of its own" });
            let (result, requests, came) = cloud.upload_and("tale", at, skip, moved_or_own(&b, moved));
            assert!(came, "{case}: never asked");
            assert_eq!(held(&result), Withheld::Changed, "{case}");
            assert!(!requests.iter().any(|r| r.starts_with("upload ")), "{case}: {requests:#?}");
            assert_eq!((waiting("tale"), cloud.inner.paths().iter().any(|p| p.contains("/saves/"))), (0, false), "{case}");
            let (again, _) = cloud.upload("tale");
            let own = cloud::own_line_id(&config::load().unwrap().device.id, "tale");
            let (shared, mine) = (cloud.versions("tale"), cloud.versions_on("tale", &own));
            match moved {
                true => assert!(matches!(again, Ok(Outcome::NothingToSave)) && shared.is_empty() && mine.is_empty(), "{case}: {again:?}"),
                false => assert!(matches!(again, Ok(Outcome::Uploaded { .. })) && shared.is_empty() && mine.len() == 1, "{case}: {again:?}"),
            }
        }
    }
}

/// What says where the saves of a game are on this device, one setting at a
/// time: the kind of game, how it is set up, what the user changes, and
/// whether its saves are somewhere else after that, where there are none.
/// `elsewhere` is a copy of the game's folder without saves. A change after
/// which a scan here finds the same files counts as well: the sync goes by
/// the settings it started with.
type WhereSavesAre = (&'static str, Kind, fn(&mut GameEntry), fn(&mut GameEntry, &Path), bool);

const WHERE_SAVES_ARE: [WhereSavesAre; 10] = [
    ("saves", Kind::Own, |_| {}, |g, _| g.saves = vec!["{install}/elsewhere/**".into()], true),
    ("exclude", Kind::Own, |_| {}, |g, _| g.exclude = vec!["{install}/save/**".into()], true),
    ("install", Kind::Own, |_| {}, |g, elsewhere| g.install = Some(elsewhere.into()), true),
    ("exe", Kind::Own, |_| {}, |g, elsewhere| g.exe = Some(elsewhere.join("game.exe")), true),
    (
        "roots",
        Kind::Own,
        |g| {
            g.saves = vec!["{data}/**".into()];
            g.roots.insert("data".into(), "{install}/save".into());
        },
        |g, _| {
            g.roots.insert("data".into(), "{install}/elsewhere".into());
        },
        true,
    ),
    // The game's own save locations go before those of a rule and of
    // Ludusavi's database.
    ("adapter", Kind::Own, |_| {}, |g, _| g.adapter = Some("soh".into()), false),
    ("ludusavi_title", Kind::Own, |_| {}, |g, _| g.ludusavi_title = Some("Tale".into()), false),
    // What they say where (`{steamuser}`, Proton's prefix) holds none of its
    // saves.
    ("store account", Kind::Backup, |_| {}, |g, _| g.store.as_mut().unwrap().account = "222222222".into(), false),
    ("store appid", Kind::Backup, |_| {}, |g, _| g.store.as_mut().unwrap().appid += 1, false),
    ("steam appid", Kind::Own, |g| g.steam = Some(SteamLink { appid: 3000, ..Default::default() }), |g, _| g.steam.as_mut().unwrap().appid = 3001, false),
];

/// Each of them, changed alone while 「全部同步」 asks the cloud about a game
/// ([`ASKED`]), keeps the sync from packing what it scanned by the settings
/// it started with. The desktop app's round leaves the game as it was for
/// this time, with nothing of it sent or waiting; the batch goes again once,
/// as the settings are then. Nothing of a folder the user left goes up.
#[test]
fn each_setting_of_where_the_saves_are_holds_when_changed_meanwhile() {
    let again = || went_again("tale");
    let found = |g: &GameEntry| snapshot::local_state(g).unwrap().entries.into_iter().map(|e| e.path).collect::<Vec<_>>();
    for (what, kind, first, then, moves) in WHERE_SAVES_ARE {
        for (at, skip) in ASKED {
            for batch_path in [false, true] {
                let case = format!("{what}, {at} ({skip}), {}", if batch_path { "batch" } else { "a game at a time" });
                let b = Bench::new(true);
                let cloud = Watched::default();
                b.add("tale", kind, true);
                change(|c| first(c.game_mut("tale").unwrap()));
                let elsewhere = b.tmp.path().join("games/tale-elsewhere");
                fs::create_dir_all(b.tmp.path().join("games/tale/elsewhere")).unwrap();
                fs::create_dir_all(&elsewhere).unwrap();
                fs::write(elsewhere.join("game.exe"), b"exe").unwrap();
                // The table says what it is.
                let game = config::load().unwrap().game("tale").cloned().unwrap();
                let mut changed = game.clone();
                then(&mut changed, &elsewhere);
                assert_eq!(found(&game).len(), 1, "{case}");
                assert_eq!(found(&changed), if moves { Vec::new() } else { found(&game) }, "{case}");
                let meanwhile: Meanwhile = Box::new(move || change(|c| then(c.game_mut("tale").unwrap(), &elsewhere)));
                let before = again();
                if batch_path {
                    *cloud.meanwhile.lock().unwrap() = Some((at.into(), skip, meanwhile));
                    let plan = batch::plan(&config::load().unwrap(), &Scope::Library);
                    let report = batch::start().unwrap().run(cloud.ctx(), &plan, &Direct(b.program.clone()));
                    assert!(cloud.meanwhile.lock().unwrap().is_none(), "{case}: never asked");
                    assert_eq!(again() - before, 1, "{case}");
                    let versions = cloud.versions("tale");
                    match moves {
                        true => {
                            assert_eq!(results(&report), [("tale".into(), "unchanged".into())], "{case}");
                            assert!(!cloud.inner.paths().iter().any(|p| p.contains("/saves/")), "{case}");
                        }
                        false => {
                            assert_eq!((results(&report), versions.len()), (vec![("tale".into(), "uploaded".into())], 1), "{case}");
                            assert_eq!(report.games[0].uploaded.as_ref(), Some(&versions[0]), "{case}");
                        }
                    }
                } else {
                    let (result, requests, came) = cloud.upload_and("tale", at, skip, meanwhile);
                    assert!(came, "{case}: never asked");
                    assert_eq!(held(&result), Withheld::Changed, "{case}");
                    assert!(!requests.iter().any(|r| r.starts_with("upload ")), "{case}: {requests:#?}");
                    assert_eq!((waiting("tale"), cloud.inner.paths().iter().any(|p| p.contains("/saves/"))), (0, false), "{case}");
                }
                assert_eq!(b.read("tale"), "tale v1", "{case}");
            }
        }
    }
}

/// The line this device would put a game on keeps changing each time
/// 「全部同步」 takes the game again: it goes again twice, then leaves it as
/// it was, with nothing of it in the cloud. The games after it go on. The user
/// wanted it uploaded, so the program is told, as of any error.
#[test]
fn settings_that_keep_changing_leave_a_game_as_it_was() {
    let b = Bench::new(true);
    let cloud = Watched::default();
    b.add("tale", Kind::Own, true);
    let before = went_again("tale");
    let plan = batch::plan(&config::load().unwrap(), &Scope::Library);
    b.program.restless.store(true, Ordering::SeqCst);
    let report = batch::start().unwrap().run(cloud.ctx(), &plan, &Direct(b.program.clone()));
    assert_eq!((results(&report), report.stopped, report.games[0].uploaded.clone()), (vec![("tale".into(), "skipped:changed".into())], None, None));
    assert_eq!(went_again("tale") - before, 2);
    assert_eq!(*b.program.failed.lock().unwrap(), [format!("tale: {}", Left::Changed)]);
    let requests = std::mem::take(&mut *cloud.requests.lock().unwrap());
    assert!(!requests.iter().any(|r| r.starts_with("upload ")), "{requests:#?}");
    assert!(!cloud.inner.paths().iter().any(|p| p.contains("/saves/")), "{:#?}", cloud.inner.paths());
    assert_eq!(b.read("tale"), "tale v1");
}

/// Pressed in the panel, which hears nothing of a game that was left alone:
/// this one is an error of the game there, until its saves are up.
#[test]
fn the_panel_says_whose_settings_kept_changing() {
    let b = Bench::new(false);
    b.add("tale", Kind::Own, true);
    let says = || b.request("GET", "/v1/games").1["games"][0]["lastError"].clone();
    b.program.restless.store(true, Ordering::SeqCst);
    assert_eq!(b.start(), 1);
    assert_eq!(results(&b.report()), [("tale".into(), "skipped:changed".into())]);
    b.program.restless.store(false, Ordering::SeqCst);
    assert_eq!(says(), Value::from(Left::Changed.to_string()));

    assert_eq!(b.start(), 1);
    assert_eq!(b.ended(), ["tale"]);
    assert_eq!(says(), Value::Null);
}

/// What the user changes of a game while it syncs, and has no part in which
/// files its saves are or where they go: the name it is shown by, its group in
/// the library, how it is started and how its end is told, whose artwork it
/// takes. However often that is, right before each time the settings are asked
/// about, its saves go up at the first go. The other devices are told how the
/// game is defined by then: what comes too late for that goes with the next
/// sync.
#[test]
fn what_has_no_part_in_a_sync_is_no_reason_to_stop_it() {
    let told = |b: &Bench| -> CloudGame { serde_json::from_slice(&fs::read(b.cloud().join("games/tale/game.json")).unwrap()).unwrap() };
    for batched in [true, false] {
        let b = Bench::new(true);
        b.add("tale", Kind::Own, true);
        let (times, before) = (Arc::new(AtomicUsize::new(0)), went_again("tale"));
        let changed = times.clone();
        let each = move |_| {
            let n = changed.fetch_add(1, Ordering::SeqCst);
            games::rename("tale", &format!("Another name {n}")).unwrap();
            change(|c| {
                let g = tale(c);
                g.source = Some(format!("Group {n}"));
                g.args = format!("--slot {n}");
                g.work_dir = Some(format!("somewhere-{n}").into());
                g.wait_for = vec![format!("tale-{n}.exe")];
                g.upload_on_game_exit = Some(n % 2 == 0);
                g.art_game = Some(ArtGame { id: n as u64, name: "Tale".into() });
                g.playtime_fix.excluded = vec![format!("steam|{n}|1")];
            });
        };
        let result = sync::before_asking(each, || match batched {
            true => format!("{:?}", b.run(&Scope::Library).1.games[0].done),
            false => format!("{:?}", sync::upload_next("tale", None, |_| Ok(()))),
        });
        assert!(result.contains("Uploaded"), "{result}");
        assert!(times.load(Ordering::SeqCst) > 10);
        assert_eq!((went_again("tale") - before, b.history("tale").len()), (0, 1));

        let now = || CloudGame::from(config::load().unwrap().game("tale").unwrap());
        assert_ne!(told(&b), now(), "changed after it was told");
        b.write("tale", "played on");
        assert!(matches!(sync::upload_next("tale", None, |_| Ok(())), Ok(Outcome::Uploaded { .. })));
        assert_eq!(told(&b), now());
    }
}

/// A version that waited in the queue goes up, and the user moves the saves
/// of the game to an empty folder right then: the game goes again from there,
/// as the settings are then, and what came of it still says what went up.
#[test]
fn what_went_up_before_the_settings_changed_is_said() {
    let b = Bench::new(true);
    let cloud = Watched::default();
    b.add("tale", Kind::Backup, true);
    cloud.queue(&b, "tale", "played on, the first time");
    let waited = queued("tale");
    *cloud.meanwhile.lock().unwrap() = Some(("upload ".into(), 0, moved_or_own(&b, true)));
    let plan = batch::plan(&config::load().unwrap(), &Scope::Library);
    let report = batch::start().unwrap().run(cloud.ctx(), &plan, &Direct(b.program.clone()));
    assert!(cloud.meanwhile.lock().unwrap().is_none(), "never uploaded");
    // The folder the saves are in now holds none: the cloud's are the
    // user's to take or not.
    let tale = &report.games[0];
    assert_eq!((&tale.done, tale.uploaded.as_ref()), (&Done::Choose, Some(&waited[0])));
    assert_eq!((cloud.versions("tale"), queued("tale")), (waited, Vec::<String>::new()));
}

/// The cloud can't be reached and the only version that waits in the queue
/// can't be read just then: the game is said to wait, with that version, as
/// the state counts it, not to have failed.
#[test]
fn what_waits_is_said_while_its_file_cant_be_read() {
    let b = Bench::new(true);
    let cloud = Watched::default();
    b.add("tale", Kind::Backup, true);
    cloud.queue(&b, "tale", "played on, the first time");
    let waited = queued("tale");
    let file = paths::pending_dir().join("tale").join(format!("{}.json", waited[0]));
    let bytes = fs::read(&file).unwrap();
    fs::write(&file, b"{ not a version").unwrap();
    cloud.away.store(true, Ordering::SeqCst);
    let plan = batch::plan(&config::load().unwrap(), &Scope::Library);
    let report = batch::start().unwrap().run(cloud.ctx(), &plan, &Direct(b.program.clone()));
    cloud.away.store(false, Ordering::SeqCst);
    fs::write(&file, bytes).unwrap();
    let tale = &report.games[0];
    assert!(matches!(&tale.done, Done::Queued { id, .. } if id == &waited[0]), "{:?}", tale.done);
    assert_eq!(tale.uploaded, None);
    assert_eq!(queued("tale"), waited);
}

/// Syncing is paused while 「全部同步」 waits for another sync of a game: it
/// ends at that game, which isn't counted as failed and gets no error to
/// show, and nothing of it or of the games after it goes anywhere.
#[test]
fn pausing_while_it_waits_for_a_game_ends_it_there() {
    for window in [true, false] {
        let b = Bench::new(window);
        b.add("first", Kind::Own, true);
        b.add("next", Kind::Own, true);
        let log = paths::logs_dir().join("sync.log");
        let waits = || fs::read_to_string(&log).unwrap_or_default().matches("first: waiting for another sync").count();
        let held = sync::lock_game("first", &Gate::default()).unwrap();
        let before = waits();
        assert_eq!(b.start(), 2);
        until("the batch waits for the first game", || waits() > before);
        pause::pause().unwrap();
        drop(held);
        until("the batch ends", || !localapi::syncing_all());
        let failed = std::mem::take(&mut *b.program.failed.lock().unwrap());
        let report = b.report();
        pause::resume().unwrap();
        assert_eq!(failed, Vec::<String>::new(), "window {window}");
        assert_eq!((results(&report), report.stopped), (Vec::new(), Some(batch::Stopped { why: Left::Paused, left: 2 })), "window {window}");
        b.untouched("first");
        b.untouched("next");
    }
}

fn tale(c: &mut AppConfig) -> &mut GameEntry {
    c.game_mut("tale").unwrap()
}

/// What the user may change of what the sync of a game goes by, and why
/// 「全部同步」 stops with it then.
type Changes = (&'static str, fn(&mut AppConfig), Withheld);

const CHANGES: [Changes; 13] = [
    ("where its saves are", |c| tale(c).saves = vec!["{install}/elsewhere/**".into()], Withheld::Changed),
    ("which of them don't sync", |c| tale(c).exclude = vec!["{install}/save/cache/**".into()], Withheld::Changed),
    ("its name", |c| tale(c).name = "Another tale".into(), Withheld::Changed),
    ("which game it is a version of", |c| tale(c).game = Some("another-tale".into()), Withheld::Changed),
    ("which versions it keeps apart from", |c| tale(c).declined = vec!["another-line".into()], Withheld::Changed),
    ("whether versions share saves", |c| c.cross_sync = !c.cross_sync, Withheld::Changed),
    ("whether this device keeps to itself", |c| c.independent_saves = !c.independent_saves, Withheld::Changed),
    ("how many old versions stay", |c| c.retention.keep_recent += 5, Withheld::Changed),
    ("where Steam is", |c| c.steam.root = Some("no-steam-here".into()), Withheld::Changed),
    ("whose saves in Steam", |c| c.steam.account = Some("222222222".into()), Withheld::Changed),
    ("which cloud", |c| c.cloud = CloudConfig::LocalFolder { path: "elsewhere".into() }, Withheld::OtherCloud),
    ("its backup", |c| tale(c).auto_sync = false, Withheld::NotBackedUp),
    ("whether it is in the library", |c| c.games.clear(), Withheld::Gone),
];

/// How many of the things 「全部同步」 writes into the cloud for a game
/// belong together, in the order they are written: called off on the way, it
/// finishes what it began of them and writes nothing after that.
const WHOLE: [(There, &[usize]); 8] = [
    // The layout, the game's card, the version with what tells the other
    // devices of it, what 0.6 knows the game by.
    (There::Nothing, &[1, 1, 4, 1]),
    (There::DaysOld, &[4]),
    // The whole upgrade, from locking the cloud to letting go of it.
    (There::OldFormat, &[6, 4]),
    // The version that waited is one of its own.
    (There::Waiting, &[1, 1, 3, 4, 1]),
    // The pack, and that it isn't missing any more.
    (There::LostHere, &[2]),
    (There::LostForGood, &[3, 4]),
    (There::TwoCards, &[2, 4]),
    // Each old version is let go of by itself.
    (There::Crowded, &[4, 1, 1, 1]),
];

/// What there is of the game in the cloud, but for the names that are new
/// each time, what waits here, and what the newest version holds.
fn stands(cloud: &Watched) -> (Vec<String>, usize, String) {
    let new = |part: &str| v2::is_snapshot_id(part.split('.').next().unwrap()) || ["d-", "tale-of-tale-", "solo-"].iter().any(|p| part.starts_with(p));
    let shape = |path: String| {
        path.split('/').map(|part| if new(part) { part.split_once('.').map_or("", |(_, kind)| kind) } else { part }).collect::<Vec<_>>().join("/")
    };
    let mut paths: Vec<String> = cloud.inner.paths().into_iter().map(shape).collect();
    paths.sort();
    (paths, waiting("tale"), cloud.newest("tale"))
}

/// Whatever the user changes of what the sync of a game goes by, and at
/// whichever request to the cloud that is: 「全部同步」 finishes what it began
/// ([`WHOLE`]) and writes nothing else, also where it had read everything for
/// the next write already. It says why it stopped, unless the saves here were
/// on their way by then. Once the user has it as it was, the next round
/// leaves the cloud as if they had never touched it: nothing was left half
/// done. Tried at each request that writes and at the one before it, the last
/// moment for each question, with one change after the other.
#[test]
fn a_setting_changed_at_any_request_leaves_only_what_was_begun() {
    let (mut tries, mut stopped) = (0, [0; CHANGES.len()]);
    for (there, whole) in WHOLE {
        let next_round = |b: &Bench, cloud: &Watched| {
            let mut result = cloud.upload("tale").0;
            if there == There::Crowded && result.is_ok() {
                // Old versions are let go of once there is a new one.
                state::update_game("tale", |g| g.cleaned_at = Some(Utc::now() - chrono::Duration::days(2))).unwrap();
                b.write("tale", "and on");
                result = cloud.upload("tale").0;
            }
            (result.map_err(|e| format!("{e:#}")).map(|_| ()), stands(cloud))
        };
        let (as_ever, stood) = {
            let (b, cloud) = played_on(there);
            let (result, requests) = cloud.upload("tale");
            assert!(result.is_ok(), "{there:?}: {result:?}");
            (requests, next_round(&b, &cloud))
        };
        let writes_at = |n: usize| as_ever.get(n).is_some_and(|r| !writes(std::slice::from_ref(r)).is_empty());
        assert_eq!(writes(&as_ever).len(), whole.iter().sum::<usize>(), "{there:?}: something new is written, or no more: {as_ever:#?}");
        // From here on the saves are up, or are what the cloud has.
        let last = if there == There::LostHere { "list games/tale/playtime" } else { "upload " };
        let settled = as_ever.iter().rposition(|r| r.starts_with(last)).unwrap();

        for n in (0..as_ever.len()).filter(|n| writes_at(*n) || writes_at(n + 1)) {
            let which = tries % CHANGES.len();
            tries += 1;
            let (what, set, why) = CHANGES[which].clone();
            let at = format!("{there:?}, {what} changed at {n}, {}", as_ever[n]);
            let (b, cloud) = played_on(there);
            let (before, here) = (config::load().unwrap(), noted("tale"));
            let (result, requests, came) = cloud.upload_and("tale", "", n, move || change(set));
            assert!(came, "{at}: {requests:#?}");
            let begun = writes(&requests[..=n]).len();
            let ends = whole.iter().fold(0, |ends, piece| if ends < begun { ends + piece } else { ends });
            assert_eq!(writes(&requests).len(), ends, "{at}: {requests:#?}");
            assert!(ends > 0 || noted("tale") == here, "{at}: noted here");
            match n >= settled {
                true => assert!(result.is_ok(), "{at}: {result:?}"),
                false => {
                    assert_eq!(held(&result), why, "{at}");
                    stopped[which] += 1;
                }
            }
            change(|c| *c = before);
            assert_eq!(next_round(&b, &cloud), stood, "{at}");
        }
    }
    assert!(stopped.iter().all(|n| *n > 0), "a change that never came in time: {stopped:?}");
}

/// From any request on the settings can't be read any more: nobody knows what
/// may be uploaded, so what was begun is finished, nothing else is written,
/// and it says so. Once they can be read again the next round uploads the
/// saves here.
#[test]
fn settings_that_cannot_be_read_meanwhile_stop_it() {
    let (mut stopped, mut finished) = (0, 0);
    for n in 0.. {
        let (_b, cloud) = played_on(There::DaysOld);
        let garbled = Arc::new(Mutex::new(None));
        let keep = garbled.clone();
        let (result, requests, came) = cloud.upload_and("tale", "", n, move || *keep.lock().unwrap() = Some(Garbled::now()));
        if !came {
            break;
        }
        let at = format!("at {n}, {}: {result:?}", requests[n]);
        // The version, with what tells the other devices of it, is one piece.
        match writes(&requests[..=n]).len() {
            0 => {
                assert!(matches!(held(&result), Withheld::Unreadable(_)), "{at}");
                assert_eq!(writes(&requests), Vec::<&String>::new(), "{at}");
                stopped += 1;
            }
            _ => {
                assert!(result.is_ok(), "{at}");
                assert_eq!(writes(&requests).len(), 4, "{at}: {requests:#?}");
                finished += 1;
            }
        }
        garbled.lock().unwrap().take();
        assert!(cloud.upload("tale").0.is_ok(), "{at}");
        assert_eq!((cloud.versions("tale").len(), waiting("tale")), (2, 0), "{at}");
    }
    assert!(stopped > 0 && finished > 0, "{stopped} stopped, {finished} finished");
}

/// The first upload to a cloud that 0.6 left upgrades all of it, and that is
/// finished whatever becomes of the game it was begun for. This device has to
/// know it then, also when nothing goes up after that. The backup of the game
/// is turned off, or its saves are moved to a folder that is empty yet, during
/// each request of that sync, and it stays so. Favorites work once the cloud is
/// upgraded, and what another device uploads of a game that has another id
/// there is seen here and taken: also when that device is the one to upgrade
/// the cloud, after this one had looked at it.
#[test]
fn a_cloud_that_was_upgraded_meanwhile_is_known_to_be() {
    let (mut before_it, mut after_it) = (0, 0);
    for n in 0.. {
        let (b, cloud) = played_on(There::OldFormat);
        let add_story = |key: &str| {
            b.add(key, Kind::Own, true);
            change(|c| c.game_mut(key).unwrap().game = Some("story".into()));
        };
        b.on_another_device(|| {
            change(|c| c.steam.root = Some(b.tmp.path().join("steam")));
            add_story("there");
            cloud.left_by_06("there");
        });
        add_story("here");
        fs::remove_file(b.save_file("here")).unwrap();
        let here = || cloud.ctx().game("here").unwrap();
        assert_eq!(sync::check(&cloud.ctx(), &here()).status, Status::Empty);

        let (what, set, _) = CHANGES[if n % 2 == 0 { 11 } else { 0 }].clone();
        let (result, requests, came) = cloud.upload_and("tale", "", n, move || change(set));
        if !came {
            break;
        }
        let at = format!("{what} changed at {n}, {}: {result:?}", requests[n]);
        let upgraded = cloud.inner.paths().contains(&v2::FORMAT_FILE.to_string());
        let favorite = shelf::set(&cloud.ctx(), &["tale".into()], shelf::FAVORITE, true);
        assert_eq!(favorite.is_ok(), upgraded, "{at}: {favorite:?}");

        b.on_another_device(|| {
            b.write("there", "played on there");
            assert!(matches!(cloud.upload("there").0, Ok(Outcome::Uploaded { .. })), "{at}");
        });
        assert_eq!(sync::check(&cloud.ctx(), &here()).status, Status::CanRestore, "{at}");
        let took = sync::sync(&cloud.ctx(), &here(), Resolution::Auto, Trigger::PreLaunch);
        assert!(matches!(took, Ok(Outcome::Pulled { .. })), "{at}: {took:?}");
        assert_eq!(b.read("here"), "played on there", "{at}");
        *if upgraded { &mut after_it } else { &mut before_it } += 1;
    }
    assert!(before_it > 0 && after_it > 10, "upgraded {after_it} times, not yet {before_it} times");
}

/// What there is in the cloud, what the settings say and this device notes of
/// its syncs, and what it keeps for them: all but where the game syncs
/// ([`place`]).
fn written(cloud: &Watched) -> (BTreeMap<String, Vec<u8>>, [Value; 2], impl PartialEq) {
    let there = cloud.inner.paths().into_iter().map(|p| (p.clone(), cloud.inner.peek(&p).unwrap())).collect();
    let mut settings = config::load().unwrap();
    for g in &mut settings.games {
        *g = GameEntry { record: None, line: None, bind: Vec::new(), folders_here: Vec::new(), ..g.clone() };
    }
    let mut syncs: Value = fs::read(paths::state_file()).map_or(Value::Null, |f| serde_json::from_slice(&f).unwrap());
    if let Some(g) = syncs.pointer_mut("/games/tale").and_then(Value::as_object_mut) {
        g.remove("line");
    }
    (there, [serde_json::to_value(settings).unwrap(), syncs], noted("tale"))
}

/// Where the game syncs, as this device has it: which one in the cloud it is,
/// whose line, through which folders, and where the cloud has that line.
fn place() -> [Value; 2] {
    let settings = config::load().unwrap();
    let game = settings.game("tale").map(|g| (&g.record, &g.line, &g.bind, &g.folders_here));
    [serde_json::to_value(game).unwrap(), serde_json::to_value(state::game("tale").line).unwrap()]
}

/// What the settings say of the game: which one in the cloud it is, whether
/// it has a line of its own, which folder here is which there, and whether
/// Steam Cloud keeps its saves.
fn says() -> (Option<String>, bool, Vec<Bind>, bool) {
    let g = config::load().unwrap().game("tale").unwrap().clone();
    (g.record.clone(), g.line.is_some(), g.folders_here.clone(), g.backup_only())
}

/// The user has until the settings are asked about, and some of those moments
/// are in between two files this device writes, with no request near. Changed
/// right before any of them, nothing is written after that; or it is in the
/// middle of something, and that is finished: the version that waited is up
/// and waits no more, the saves here are packed, noted and up. Only where a
/// game belongs that nothing was synced of here before is taken back, when its
/// first sync had settled that: the next one is its first again, and settles
/// it as the settings are then. Once with a version that waited and saves that
/// were played on since, and once with each thing an upload may note about the
/// game in the settings. The one that is left, that it shares another
/// version's line, is in `sync_versions.rs`.
#[test]
fn a_setting_changed_right_before_it_is_asked_about_comes_in_time() {
    let next_round = |cloud: &Watched| (cloud.upload("tale").0.map(|_| ()).map_err(|e| format!("{e:#}")), stands(cloud), says());
    let (mut asked_in_all, mut finished, mut anew) = (0, 0, 0);
    for there in [There::Waiting, There::OwnLine, There::AnotherId, There::AnotherFolder, There::SteamCloudAgain] {
        let stood = {
            let (_b, cloud) = played_on(there);
            let said = says();
            assert!(cloud.upload("tale").0.is_ok());
            assert_eq!(says() != said, there != There::Waiting, "{there:?}: {said:?}, now {:?}", says());
            next_round(&cloud)
        };

        for n in 0.. {
            let (what, set, _) = CHANGES[n % CHANGES.len()].clone();
            let (_b, cloud) = played_on(there);
            let (waited, began, then) = (queued("tale"), place(), Arc::new(Mutex::new(None)));
            let (tell, seen, mut asked) = (then.clone(), cloud.clone(), 0);
            let each = move |finishing| {
                if asked == n {
                    let before = config::load().unwrap();
                    change(set);
                    *tell.lock().unwrap() = Some((before, finishing, written(&seen), place()));
                }
                asked += 1;
            };
            let (result, requests) = sync::before_asking(each, || cloud.upload("tale"));
            let Some((before, finishing, then, settled)) = then.lock().unwrap().take() else { break };
            let at = format!("{there:?}, {what} changed before time {n}: {result:?}, {requests:#?}");
            assert!(finishing || written(&cloud) == then, "{at}: written after it");
            let called_off = matches!(result.as_ref().map_err(Withheld::of), Err(Some(Withheld::Changed | Withheld::NotBackedUp)));
            if called_off && there != There::Waiting {
                assert_eq!(place(), began, "{at}: not taken back");
                anew += usize::from(settled != began);
            } else if !finishing {
                assert_eq!(place(), settled, "{at}: where it syncs");
            }
            (asked_in_all, finished) = (asked_in_all + 1, finished + usize::from(finishing));
            let waits = queued("tale");
            assert_eq!(waits, state::game("tale").pending, "{at}");
            let up = cloud.versions("tale");
            assert!(waits.iter().all(|id| waited.contains(id) && !up.contains(id)), "{at}: {waits:?} wait, {up:?} are up");
            // The user sets it back. Where the game syncs isn't theirs to set.
            change(|c| {
                let now = std::mem::replace(c, before);
                if let (Some(now), Some(g)) = (now.game("tale").cloned(), c.game_mut("tale")) {
                    *g = GameEntry { record: now.record, line: now.line, bind: now.bind, folders_here: now.folders_here, ..g.clone() };
                }
            });
            assert_eq!(next_round(&cloud), stood, "{at}");
        }
    }
    assert!(finished > 20 && asked_in_all > finished + 40, "asked {asked_in_all} times, {finished} of them while something was finished");
    assert!(anew > 10, "taken back {anew} times");
}

/// The desktop app's window asks for the games one by one today
/// ([`sync::upload_next`]). A setting that changes meanwhile makes it go again
/// with that game as well, and as the settings are then: whether the device
/// keeps to itself changes each time the game was taken, once, twice, and
/// once too often. Then nothing of it is in the cloud.
#[test]
fn a_game_at_a_time_goes_again_too() {
    for changes in 1..=3 {
        let b = Bench::new(true);
        b.add("tale", Kind::Own, true);
        let (before, tries) = (went_again("tale"), std::cell::Cell::new(0));
        let result = sync::upload_next("tale", None, |g| {
            assert_eq!(g.key, "tale");
            tries.set(tries.get() + 1);
            if tries.get() <= changes {
                change(|c| c.independent_saves = !c.independent_saves);
            }
            Ok(())
        });
        assert_eq!((tries.get(), went_again("tale") - before), (3.min(changes + 1), 2.min(changes)), "{changes} change(s)");
        let own = cloud::own_line_id(&config::load().unwrap().device.id, "tale");
        let lines: Vec<String> =
            fs::read_dir(b.cloud().join("games/tale/saves")).map_or(Vec::new(), |d| d.map(|e| e.unwrap().file_name().into_string().unwrap()).collect());
        match changes {
            1 | 2 => {
                assert!(matches!(result, Ok(Outcome::Uploaded { .. })), "{result:?}");
                assert_eq!(lines, [if changes == 1 { own } else { "main".into() }]);
            }
            _ => assert_eq!((held(&result), lines), (Withheld::Changed, vec![])),
        }
    }
    // The program says no: the game is being played, or synced by it.
    let b = Bench::new(true);
    b.add("tale", Kind::Own, true);
    let result = sync::upload_next("tale", None, |_| -> Result<()> { anyhow::bail!("being played") });
    assert_eq!(result.unwrap_err().to_string(), "being played");
    assert_eq!(tree(&b.cloud()).len(), 0);
}

/// What a program holds while it syncs a game; this is done as it lets go.
struct Lets<F: Fn()>(F);

impl<F: Fn()> Drop for Lets<F> {
    fn drop(&mut self) {
        (self.0)();
    }
}

/// While the desktop app syncs a game like that, it holds the game until the
/// sync is over, so that the game isn't started or synced from elsewhere in
/// the app. Between two tries the user may have connected another cloud:
/// nothing goes there.
#[test]
fn a_game_at_a_time_is_held_and_stays_with_its_cloud() {
    let b = Bench::new(true);
    b.add("tale", Kind::Own, true);
    let (is_held, asked) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicUsize::new(0)));
    let (now, times) = (is_held.clone(), asked.clone());
    let each = move |_| {
        let n = times.fetch_add(1, Ordering::SeqCst);
        assert!(now.load(Ordering::SeqCst), "let go by time {n} the settings are asked about");
    };
    let hold = |_: &GameEntry| {
        is_held.store(true, Ordering::SeqCst);
        Ok(Lets(|| is_held.store(false, Ordering::SeqCst)))
    };
    let result = sync::before_asking(each, || sync::upload_next("tale", None, hold));
    assert!(matches!(result, Ok(Outcome::Uploaded { .. })), "{result:?}");
    assert!(asked.load(Ordering::SeqCst) > 10 && !is_held.load(Ordering::SeqCst));

    b.write("tale", "played on");
    let (cloud, other) = (tree(&b.cloud()), b.tmp.path().join("other-cloud"));
    fs::create_dir_all(&other).unwrap();
    let started_for = cloud::fingerprint(&config::load().unwrap().cloud);
    let result = sync::upload_next("tale", Some(&started_for), |_| {
        change(|c| c.independent_saves = !c.independent_saves);
        Ok(Lets(|| cloud::switch_to(CloudConfig::LocalFolder { path: other.clone() }, None).unwrap()))
    });
    assert_eq!(held(&result), Withheld::OtherCloud);
    assert!(tree(&b.cloud()) == cloud, "the cloud was written to");
    assert_eq!(tree(&other).len(), 0);
}

/// The user moves a game's saves, turns its backup off or connects another
/// cloud once its version is up: at the last request of its sync, or while
/// 「全部同步」 looks at the game again. How it stands is said, and noted, by
/// the settings of then: of the folder its saves are in now, and not at all
/// when this isn't for the game any more.
#[test]
fn how_a_game_stands_afterwards_goes_by_the_settings_of_then() {
    type Then = (&'static str, fn(&mut AppConfig), Option<Status>);
    let changes: [Then; 3] = [
        ("moved", |c| tale(c).saves = vec!["{install}/elsewhere/**".into()], Some(Status::SavesMissing)),
        ("its backup off", |c| tale(c).auto_sync = false, None),
        ("another cloud", |c| c.cloud = CloudConfig::None, None),
    ];
    for looked_at in [false, true] {
        for (what, set, stands) in changes {
            let at = format!("{what}, {}", if looked_at { "while it is looked at" } else { "before" });
            let (b, cloud) = played_on(There::DaysOld);
            fs::create_dir_all(b.tmp.path().join("games/tale/elsewhere")).unwrap();
            let next = cloud.meanwhile.clone();
            let happens: Meanwhile = Box::new(move || change(set));
            let happens: Meanwhile = match looked_at {
                true => Box::new(move || *next.lock().unwrap() = Some((String::new(), 0, happens))),
                false => happens,
            };
            *cloud.meanwhile.lock().unwrap() = Some(("read games/tale/art/art.json".into(), 0, happens));
            let plan = batch::plan(&config::load().unwrap(), &Scope::Library);
            let report = batch::start().unwrap().run(cloud.ctx(), &plan, &Direct(b.program.clone()));
            assert!(cloud.meanwhile.lock().unwrap().is_none(), "{at}: never asked");
            let game = &report.games[0];
            assert!(matches!(game.done, Done::Uploaded { .. }), "{at}: {game:?}");
            assert_eq!(game.check.as_ref().map(|c| c.status), stands, "{at}");
            assert_eq!(state::game("tale").last_check, game.check.as_ref().map(|c| serde_json::to_value(c).unwrap()), "{at}");
        }
    }
}
