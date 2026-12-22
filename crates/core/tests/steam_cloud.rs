//! Games installed through Steam (docs/archive/plan-v2.md, section 8): backup only,
//! taking over from Steam Cloud, handing back. Every device has a fake
//! Steam folder of its own in a temporary folder, and the cloud is in
//! memory. One test at a time ([`bench`]), because the data directory is
//! chosen through an environment variable.

mod fake_steam;
mod steam_choices;
mod unreadable;

use anyhow::Result;
use fake_steam::SteamRuns;
use ludonimbus_core::cloud::memory::Memory;
use ludonimbus_core::cloud::store::{Entry, Store};
use ludonimbus_core::cloud::{v2, Cloud, Unavailable};
use ludonimbus_core::config::{self, AppConfig, GameEntry, StoreMode};
use ludonimbus_core::games::{self, FoundChoice};
use ludonimbus_core::localapi::plugin::{self, AppReport};
use ludonimbus_core::lockfile::FileLock;
use ludonimbus_core::snapshot::{self, SnapshotSummary, Trigger};
use ludonimbus_core::steam::{self, WrapperHealth};
use ludonimbus_core::steamcloud::{self, CloudBack, Code, First, Leaving, NotOurs, Polled, Recheck, State, SteamHands, Syncs, Unsure, Use};
use ludonimbus_core::sync::{self, Ctx, Outcome, Resolution, Skip};
use ludonimbus_core::{paths, pause, state, vdf};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use unreadable::Unreadable;

const ACCOUNT: &str = "111111111";
/// The game the tests play.
const APPID: u32 = 1000;
const KEY: &str = "fake-game";
/// Installed too; nothing knows where it keeps its saves, and Steam has
/// noted no cloud sync of it: Steam Cloud doesn't keep it.
const OTHER: u32 = 2000;
/// Installed too; Ludusavi's manifest knows it, and Steam Cloud keeps it.
const KNOWN: u32 = 3000;

/// What the user had in the launch options, as Steam writes it in the file.
const USER_OPTIONS: &str = r#"-config "C:\My Games\fake.cfg""#;
const USER_OPTIONS_IN_FILE: &str = r#""-config \"C:\\My Games\\fake.cfg\"""#;

/// `localconfig.vdf` as Steam writes it; `SYNC` is the game's last sync
/// state. A block elsewhere is named like the game.
const LOCALCONFIG: &str = r#""UserLocalConfigStore"
{
	"friends"
	{
		"1000"
		{
			"name"		"someone"
		}
	}
	"Software"
	{
		"Valve"
		{
			"Steam"
			{
				"apps"
				{
					"1000"
					{
						"LastPlayed"		"1700000000"
						"Playtime"		"42"
						"LaunchOptions"		"-config \"C:\\My Games\\fake.cfg\""
						"cloud"
						{
							"last_sync_state"		"SYNC"
							"quota_bytes"		"1000000"
						}
						"autocloud"
						{
							"lastlaunch"		"1700000000"
							"lastexit"		"1700000100"
						}
					}
					"3000"
					{
						"cloud"
						{
							"last_sync_state"		"changesincloud"
						}
					}
				}
			}
		}
	}
}
"#;

/// The game's own Steam Cloud switch, off (in `sharedconfig.vdf`).
const GAME_OFF: &str = "\t\t\t\t\"apps\"\n\t\t\t\t{\n\t\t\t\t\t\"1000\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"CloudEnabled\"\t\t\"0\"\n\t\t\t\t\t}\n\t\t\t\t}\n";
/// The account's Steam Cloud switch, off.
const ALL_OFF: &str = "\t\t\t\t\"CloudEnabled\"\t\t\"0\"\n";

fn write(path: &Path, content: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

type Change = Box<dyn FnOnce() + Send>;
/// Whether a request is the one that is waited for.
type Moment = Box<dyn FnMut(&str) -> bool + Send>;

/// Among the requests: here the change was made.
const CHANGED: &str = "(changed)";
/// Among the requests: the one before failed.
const FAILED: &str = "(failed)";

/// How a request fails.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Failure {
    /// The connection is gone for a moment.
    Away,
    /// The cloud answers, with an error.
    Refused,
}

/// A store in memory that writes down every request.
#[derive(Clone, Default)]
struct Logged {
    inner: Arc<Memory>,
    log: Arc<Mutex<Vec<String>>>,
    /// Done once, while a request is under way.
    meanwhile: Arc<Mutex<Option<(Moment, Change)>>>,
    /// The request that fails, once.
    fails: Arc<Mutex<Option<(Moment, Failure)>>>,
}

impl Logged {
    fn note(&self, what: &str, path: &str) -> Result<()> {
        let request = format!("{what} {path}");
        ludonimbus_core::moment::before(Path::new(&request));
        let change = self.meanwhile.lock().unwrap().take_if(|(now, _)| now(&request));
        let failure = self.fails.lock().unwrap().take_if(|(now, _)| now(&request));
        self.log.lock().unwrap().push(request);
        if let Some((_, change)) = change {
            change();
            self.log.lock().unwrap().push(CHANGED.into());
        }
        let Some((_, failure)) = failure else { return Ok(()) };
        self.log.lock().unwrap().push(FAILED.into());
        Err(match failure {
            Failure::Away => Unavailable("gone for a moment".into()).into(),
            Failure::Refused => anyhow::anyhow!("500 Internal Server Error"),
        })
    }

    /// Do `change` during the request that is the `moment`.
    fn during(&self, moment: Moment, change: impl FnOnce() + Send + 'static) {
        *self.meanwhile.lock().unwrap() = Some((moment, Box::new(change)));
    }

    /// Do `change` while the next file is uploaded.
    fn during_upload(&self, change: impl FnOnce() + Send + 'static) {
        self.during(nth(1, |r| r.starts_with("upload ")), change);
    }

    /// Do `change` during the `n`th request from now on.
    fn during_request(&self, n: usize, change: impl FnOnce() + Send + 'static) {
        self.during(nth(n, |_| true), change);
    }

    /// The request that is the `moment` fails like this.
    fn fail(&self, moment: Moment, failure: Failure) {
        *self.fails.lock().unwrap() = Some((moment, failure));
    }

    /// The requests since the last call.
    fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.log.lock().unwrap())
    }
}

/// The `n`th request from now on that is one of `which`.
fn nth(mut n: usize, which: impl Fn(&str) -> bool + Send + 'static) -> Moment {
    Box::new(move |r| {
        n -= usize::from(which(r));
        n == 0
    })
}

impl Store for Logged {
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
        self.note("list", dir)?;
        self.inner.list(dir)
    }
    fn read(&self, path: &str) -> Result<Option<Vec<u8>>> {
        self.note("read", path)?;
        self.inner.read(path)
    }
    fn download(&self, path: &str, dest: &Path) -> Result<()> {
        self.note("download", path)?;
        self.inner.download(path, dest)
    }
    fn write(&self, path: &str, data: &[u8]) -> Result<()> {
        self.note("write", path)?;
        self.inner.write(path, data)
    }
    fn upload(&self, path: &str, src: &Path) -> Result<()> {
        self.note("upload", path)?;
        self.inner.upload(path, src)
    }
    fn remove(&self, path: &str) -> Result<()> {
        self.note("remove", path)?;
        self.inner.remove(path)
    }
    fn cache_scope(&self) -> Option<String> {
        Some("steam-cloud-test".to_string())
    }
}

/// Requests that change nothing in the cloud.
fn only_reads(requests: &[String]) -> bool {
    requests.iter().all(|r| r.starts_with("list ") || r.starts_with("read "))
}

/// The versions whose upload begins in these requests (each brings one pack,
/// unless the save is a large one).
fn uploads(requests: &[String]) -> usize {
    requests.iter().filter(|r| r.starts_with("upload ")).count()
}

/// The versions of the game that wait on this device, each whole.
fn queued() -> Vec<String> {
    let ids: Vec<String> = sync::pending_metas(KEY).into_iter().map(|m| m.id).collect();
    assert!(ids.iter().all(|id| !sync::pending_zips(KEY, id).is_empty()), "{ids:?}");
    ids
}

/// A Steam folder with three installed games and one account.
struct FakeSteam {
    root: PathBuf,
}

impl FakeSteam {
    fn new(dir: &Path) -> FakeSteam {
        let root = dir.join("Steam");
        fs::create_dir_all(root.join("config")).unwrap();
        for (appid, name) in [(APPID, "Fake Game"), (OTHER, "Other Game"), (KNOWN, "Known Game")] {
            let manifest = format!("\"AppState\"\n{{\n\t\"appid\"\t\t\"{appid}\"\n\t\"name\"\t\t\"{name}\"\n\t\"installdir\"\t\t\"{name}\"\n}}\n");
            write(&root.join("steamapps").join(format!("appmanifest_{appid}.acf")), &manifest);
            write(&root.join("steamapps").join("common").join(name).join(format!("{}.exe", name.replace(' ', ""))), "exe");
        }
        let steam = FakeSteam { root };
        steam.set_sync_state("changesincloud");
        steam
    }

    fn userdata(&self) -> PathBuf {
        self.root.join("userdata").join(ACCOUNT)
    }

    fn set_sync_state(&self, state: &str) {
        write(&steam::localconfig_path(&self.root, ACCOUNT), &LOCALCONFIG.replace("SYNC", state));
    }

    /// `localconfig.vdf` as it is now.
    fn local(&self) -> String {
        fs::read_to_string(steam::localconfig_path(&self.root, ACCOUNT)).unwrap()
    }

    /// `sharedconfig.vdf` with `lines` in its Steam block, as Steam writes
    /// it now: its time is the clock's, which a file system's lags behind
    /// by up to a tick.
    fn set_shared(&self, lines: &str) {
        let text = "\"UserRoamingConfigStore\"\n{\n\t\"Software\"\n\t{\n\t\t\"Valve\"\n\t\t{\n\t\t\t\"Steam\"\n\t\t\t{\nLINES\t\t\t}\n\t\t}\n\t}\n}\n";
        let path = steam::sharedconfig_path(&self.root, ACCOUNT);
        write(&path, &text.replace("LINES", lines));
        fs::File::options().write(true).open(&path).unwrap().set_modified(std::time::SystemTime::now()).unwrap();
    }

    /// `sharedconfig.vdf` as Steam wrote it `ago`: before the switch was
    /// turned, while Steam has run since.
    fn shared_written(&self, ago: Duration) {
        self.shared_written_at(std::time::SystemTime::now() - ago);
    }

    /// `sharedconfig.vdf` as Steam wrote it at `when`.
    fn shared_written_at(&self, when: std::time::SystemTime) {
        let path = steam::sharedconfig_path(&self.root, ACCOUNT);
        fs::File::options().write(true).open(&path).unwrap().set_modified(when).unwrap();
    }

    fn launch_options(&self) -> Option<String> {
        steam::launch_options(&self.root, ACCOUNT, APPID).unwrap()
    }

    /// A save of the game in Steam's cloud folder.
    fn save(&self, file: &str, content: &str) {
        write(&self.userdata().join(APPID.to_string()).join("remote").join(file), content);
    }

    fn read_save(&self, file: &str) -> Option<String> {
        fs::read_to_string(self.userdata().join(APPID.to_string()).join("remote").join(file)).ok()
    }
}

/// A device with a data folder and a Steam folder of its own.
struct Device {
    home: PathBuf,
    steam: FakeSteam,
    store: Logged,
}

impl Device {
    fn new(root: &Path, store: &Logged, name: &str) -> Device {
        let dev = Device { home: root.join(format!("home-{name}")), steam: FakeSteam::new(&root.join(format!("steam-{name}"))), store: store.clone() };
        fs::create_dir_all(&dev.home).unwrap();
        dev.activate();
        let mut cfg = AppConfig::default();
        cfg.device.name = name.to_string();
        cfg.language = "en".to_string();
        cfg.steam.root = Some(dev.steam.root.clone());
        cfg.steam.account = Some(ACCOUNT.to_string());
        config::update(|c| {
            *c = cfg.clone();
            Ok(())
        })
        .unwrap();
        dev
    }

    fn activate(&self) {
        std::env::set_var("LUDONIMBUS_HOME", &self.home);
    }

    fn cfg(&self) -> AppConfig {
        self.activate();
        config::load().unwrap()
    }

    /// This device, looking at the cloud anew.
    fn ctx(&self) -> Ctx {
        let cfg = self.cfg();
        let cloud = Cloud::new(Box::new(self.store.clone()), &cfg.device.id, &cfg.device.name);
        Ctx::with_cloud(cfg, cloud)
    }

    /// This device without a cloud.
    fn no_cloud(&self) -> Ctx {
        Ctx::from_config(self.cfg())
    }

    fn entry(&self) -> GameEntry {
        self.cfg().game(KEY).unwrap().clone()
    }

    fn mode(&self) -> StoreMode {
        self.entry().store.unwrap().mode
    }

    /// The game added as Steam installed it, its saves in Steam's own cloud
    /// folder.
    fn add(&self) -> GameEntry {
        let choice = FoundChoice { saves: vec![format!("{{steamuser}}/{APPID}/remote/**")], ..Default::default() };
        steamcloud::add(&self.cfg(), ACCOUNT, APPID, choice, false).unwrap()
    }

    fn sync_with(&self, resolution: Resolution) -> Outcome {
        let ctx = self.ctx();
        sync::sync(&ctx, &ctx.game(KEY).unwrap(), resolution, Trigger::Passive).unwrap()
    }

    fn sync(&self) -> Outcome {
        self.sync_with(Resolution::Auto)
    }

    /// A sync nobody chose, started by `trigger` (the launch wrapper's).
    fn sync_as(&self, trigger: Trigger) -> Outcome {
        let ctx = self.ctx();
        sync::sync(&ctx, &ctx.game(KEY).unwrap(), Resolution::Auto, trigger).unwrap()
    }

    /// The launch wrapper's sync of `key` before the game starts; `Err`: how
    /// the sync found that the game stands, when Ludonimbus doesn't sync it
    /// and nothing was done.
    fn before_launch(&self, key: &str) -> std::result::Result<Outcome, Recheck> {
        let ctx = self.ctx();
        let done = sync::sync(&ctx, &ctx.game(key).unwrap(), Resolution::Auto, Trigger::PreLaunch);
        done.map_err(|e| NotOurs::of(&e).unwrap_or_else(|| panic!("{key}: {e:#}")).stands)
    }

    fn versions(&self) -> Vec<SnapshotSummary> {
        self.ctx().cloud().unwrap().list_snapshots(KEY).unwrap()
    }

    fn files_of(&self, id: &str) -> Vec<String> {
        let mut files: Vec<String> = self.ctx().cloud().unwrap().get_meta(KEY, id).unwrap().files.into_iter().map(|f| f.path).collect();
        files.sort();
        files
    }

    /// How things are for the game, looked up without a request.
    fn things(&self) -> Things {
        self.activate();
        let version = |p: String| Some(p.strip_prefix("games/fake-game/saves/main/")?.strip_suffix(".json")?.to_string());
        let state = state::game(KEY);
        let at = state.last_synced_id.clone();
        let mut noted = serde_json::to_value(state).unwrap();
        // Where the game is in the cloud is looked up on the way.
        noted.as_object_mut().unwrap().retain(|what, _| what != "line" && what != "pending");
        let base = fs::read(self.home.join("lines").join(format!("{KEY}.base.json"))).ok();
        Things {
            in_the_cloud: self.store.inner.paths().into_iter().filter_map(version).filter(|id| v2::is_snapshot_id(id)).collect(),
            waiting: queued(),
            at,
            noted: (noted, base),
        }
    }

    fn take_over(&self, wrapper: bool) -> Result<GameEntry> {
        steamcloud::take_over(&self.ctx(), KEY, wrapper)
    }

    /// Taking over is refused: the error, after checking that nothing
    /// changed (Steam's file, the entry, the cloud).
    fn refused(&self, ctx: Ctx, wrapper: bool) -> String {
        let (local, entry, versions) = (self.steam.local(), self.entry(), self.versions().len());
        self.store.take();
        let err = format!("{:#}", steamcloud::take_over(&ctx, KEY, wrapper).unwrap_err());
        let requests = self.store.take();
        assert!(only_reads(&requests), "{err}: {requests:?}");
        assert_eq!(self.steam.local(), local, "{err}");
        let now = self.entry();
        assert_eq!((now.store, now.auto_sync), (entry.store, entry.auto_sync), "{err}");
        assert_eq!(self.versions().len(), versions, "{err}");
        err
    }
}

fn uploaded(outcome: Outcome) -> String {
    match outcome {
        Outcome::Uploaded { id } => id,
        other => panic!("expected an upload, got {other:?}"),
    }
}

/// The entry [`steamcloud::recheck`] gave back to Steam Cloud, backup only;
/// `None` while Steam Cloud is still off.
fn demoted(game: &GameEntry) -> Option<GameEntry> {
    let found = steamcloud::recheck(game);
    match found.stands {
        Recheck::Off => None,
        Recheck::On { noted: true } => Some(found.game),
        other => panic!("{}: {other:?}", game.key),
    }
}

fn head(dev: &Device) -> SnapshotSummary {
    sync::mainline_head(&dev.versions()).unwrap()
}

/// What the window is told of a game of Steam's: who syncs it, why that
/// can't be told, and what becomes of Steam Cloud when it leaves the library.
fn said_of(dev: &Device, key: &str) -> (Syncs, Option<Unsure>, Leaving) {
    let cfg = dev.cfg();
    let status = steamcloud::status(&cfg, cfg.game(key).unwrap()).unwrap();
    (status.shown.syncs, status.shown.unsure, status.leaving)
}

/// A temporary folder with the launch wrapper in it, for one test at a time:
/// the environment is the whole process's. On Linux it is in memory: the app
/// waits for the disk whenever it writes, and over all the cases gone through
/// here that takes as long again as the rest.
fn bench() -> (MutexGuard<'static, ()>, tempfile::TempDir, PathBuf) {
    static ONE: Mutex<()> = Mutex::new(());
    let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = tempfile::tempdir_in("/dev/shm").or_else(|_| tempfile::tempdir()).unwrap();
    let runner = tmp.path().join("bin").join("ludonimbus-run.exe");
    write(&runner, "exe");
    std::env::set_var("LUDONIMBUS_RUNNER", &runner);
    plugin::pretend_connected(ACCOUNT, None);
    (one, tmp, runner)
}

/// Wait until `there` says so, for less than the locks of the app are
/// waited for.
fn until(what: &str, mut there: impl FnMut() -> bool) {
    let start = Instant::now();
    while !there() {
        assert!(start.elapsed() < Duration::from_secs(8), "waited too long until {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// How often something waited for the game while another had it: from the
/// moment it does, as [`sync::lock_game`] notes in the log.
fn waits_for_the_game() -> usize {
    let log = fs::read_to_string(paths::logs_dir().join("sync.log")).unwrap_or_default();
    log.matches(&format!("{KEY}: waiting for another sync")).count()
}

/// Set where this test program is started again as another program of
/// Ludonimbus on the same device ([`backup_off_elsewhere`]).
const ANOTHER: &str = "LUDONIMBUS_TEST_ANOTHER_PROGRAM";

/// Not a test of its own: what [`backup_off_elsewhere`] runs.
#[test]
fn another_program() {
    if std::env::var_os(ANOTHER).is_some() {
        backup_off();
    }
}

/// The user turns the game's backup off.
fn backup_off() {
    games::update_game(KEY, |g| {
        g.auto_sync = false;
        Ok(())
    })
    .unwrap();
}

/// The same in another program, which has ended when this returns.
fn backup_off_elsewhere() {
    let exe = std::env::current_exe().unwrap();
    let done = Command::new(exe).args(["another_program", "--exact", "--nocapture"]).env(ANOTHER, "1").stdout(Stdio::null()).status().unwrap();
    assert!(done.success() && !config::load().unwrap().game(KEY).unwrap().auto_sync);
}

#[test]
fn games_installed_through_steam() {
    let (_one, tmp, runner) = bench();
    let root = tmp.path();
    launch_options_change_alone(root);
    backup_only(root);
    taking_over(root, &runner);
    without_steam_cloud(root, &runner);
    batches(root);
    by_steams_notes(root);
    by_steams_settings(root);
    new_installs(root);
    through_steam(root, &runner);
    chosen_inside_steam(root, &runner);
    changed_while_handed_over(root);
}

/// "Back up games Steam installs from now on": the games installed when it
/// was turned on are left alone; one installed after is backed up by
/// itself, once, and never again after the user removed it.
fn new_installs(root: &Path) {
    let store = Logged::default();
    let d = Device::new(root, &store, "N");
    write(&d.home.join("ludusavi").join("manifest.yaml"), "Known Game:\n  steam:\n    id: 3000\nNew Game:\n  steam:\n    id: 4000\n");
    // Off: nothing happens.
    assert!(steamcloud::backup_new(&d.cfg()).is_empty());
    config::update(|c| {
        c.steam_auto_backup = true;
        Ok(())
    })
    .unwrap();
    steamcloud::mark_installed_seen(&d.cfg()).unwrap();
    assert!(steamcloud::backup_new(&d.cfg()).is_empty(), "the games there before are the user's to choose");
    // A game installed since: backed up by itself.
    let manifest = "\"AppState\"\n{\n\t\"appid\"\t\t\"4000\"\n\t\"name\"\t\t\"New Game\"\n\t\"installdir\"\t\t\"New Game\"\n}\n";
    write(&d.steam.root.join("steamapps").join("appmanifest_4000.acf"), manifest);
    write(&d.steam.root.join("steamapps").join("common").join("New Game").join("NewGame.exe"), "exe");
    let done = steamcloud::backup_new(&d.cfg());
    assert_eq!(done.len(), 1, "{done:?}");
    assert_eq!((done[0].appid, done[0].key.as_deref(), done[0].error.as_deref()), (4000, Some("new-game"), None));
    let entry = d.cfg().game("new-game").unwrap().clone();
    assert!(entry.auto_sync && entry.store.is_some());
    // Seen now: removed by the user, it isn't added again.
    config::update(|c| {
        c.games.retain(|g| g.key != "new-game");
        Ok(())
    })
    .unwrap();
    assert!(steamcloud::backup_new(&d.cfg()).is_empty());
}

/// Steam itself as a plugin sees it, in memory: what it says about the game,
/// changed as the plugin would change it.
struct FakeHands {
    now: Mutex<AppReport>,
    sets_options: bool,
    /// Setting launch options fails (Steam doesn't take them).
    options_fail: bool,
    calls: Mutex<Vec<String>>,
    /// Done once, during the first call that starts like this.
    meanwhile: Mutex<Option<(&'static str, fn())>>,
    /// The plugin is gone after that: every later call fails.
    then_gone: bool,
}

impl FakeHands {
    fn new(sets_options: bool) -> FakeHands {
        let now = AppReport {
            available: true,
            account_enabled: true,
            app_enabled: true,
            status: Some(3),
            launch_options: Some(USER_OPTIONS.to_string()),
            session: "fake".into(),
            at: chrono::Utc::now(),
        };
        FakeHands { now: Mutex::new(now), sets_options, options_fail: false, calls: Mutex::default(), meanwhile: Mutex::default(), then_gone: false }
    }

    fn now(&self) -> AppReport {
        self.now.lock().unwrap().clone()
    }

    /// What Steam says to a plugin that asks: how it is at that moment.
    fn answers(&self) -> AppReport {
        AppReport { at: chrono::Utc::now(), ..self.now() }
    }

    /// A switch is turned, and Steam says so from then on.
    fn turned(&self, switch: impl FnOnce(&mut AppReport)) {
        let mut now = self.now.lock().unwrap();
        switch(&mut now);
        now.at = chrono::Utc::now();
    }

    fn calls(&self) -> Vec<String> {
        std::mem::take(&mut *self.calls.lock().unwrap())
    }

    fn called(&self, call: String) -> Result<()> {
        let change = {
            let mut meanwhile = self.meanwhile.lock().unwrap();
            if self.then_gone && meanwhile.is_none() {
                anyhow::bail!("the plugin is gone");
            }
            meanwhile.take_if(|(at, _)| call.starts_with(*at))
        };
        self.calls.lock().unwrap().push(call);
        if let Some((_, change)) = change {
            change();
        }
        Ok(())
    }
}

impl SteamHands for FakeHands {
    fn sets_launch_options(&self) -> bool {
        self.sets_options
    }
    fn read(&self, _account: &str, _appid: u32) -> Result<AppReport> {
        self.called("read".into())?;
        Ok(self.answers())
    }
    fn set_cloud(&self, _account: &str, _appid: u32, on: bool) -> Result<AppReport> {
        self.called(format!("cloud {on}"))?;
        self.turned(|now| now.app_enabled = on);
        Ok(self.answers())
    }
    fn set_launch_options(&self, _account: &str, _appid: u32, options: &str) -> Result<AppReport> {
        self.called(format!("options {options}"))?;
        if self.options_fail {
            anyhow::bail!("Steam didn't take them");
        }
        self.now.lock().unwrap().launch_options = Some(options.to_string());
        Ok(self.answers())
    }
}

/// The same hands, for the background ([`steamcloud::finish_wanted`]).
struct Shared(Arc<FakeHands>);

impl SteamHands for Shared {
    fn sets_launch_options(&self) -> bool {
        self.0.sets_launch_options()
    }
    fn read(&self, a: &str, i: u32) -> Result<AppReport> {
        self.0.read(a, i)
    }
    fn set_cloud(&self, a: &str, i: u32, on: bool) -> Result<AppReport> {
        self.0.set_cloud(a, i, on)
    }
    fn set_launch_options(&self, a: &str, i: u32, o: &str) -> Result<AppReport> {
        self.0.set_launch_options(a, i, o)
    }
}

/// 「同步」 chosen for a game inside Steam: it waits until the game is free and
/// Steam Cloud is done with it, then it is taken over through the plugin; one
/// that keeps failing stays as it is, with the reason.
fn chosen_inside_steam(root: &Path, runner: &Path) {
    let store = Logged::default();
    let d = Device::new(root, &store, "W");
    d.add();
    d.steam.save("slot1.sav", "w1");
    d.steam.set_sync_state("synchronized");
    uploaded(d.sync());
    let tries = Mutex::new(steamcloud::Wanted::default());
    let free = |_: &str| Some(Box::new(()) as ludonimbus_core::localapi::Guard);
    let run = |hands: &Arc<FakeHands>, begin: &dyn Fn(&str) -> Option<ludonimbus_core::localapi::Guard>| {
        tries.lock().unwrap().at_once();
        let with = |_: &str| Some(Box::new(Shared(hands.clone())) as Box<dyn SteamHands>);
        steamcloud::finish_wanted(&d.ctx(), &tries, &with, begin)
    };
    let wants = || d.entry().store.unwrap().wants_sync;
    let hands = Arc::new(FakeHands::new(true));

    // Nothing was chosen: nothing happens.
    assert!(run(&hands, &free).is_empty() && hands.calls().is_empty());
    assert!(steamcloud::want_sync(KEY, true).unwrap().store.unwrap().wants_sync);
    // Written down, so it is done later whatever happens to this program.
    assert!(wants() && d.mode() == StoreMode::Backup);
    // Being synced, or no plugin: it waits.
    assert!(run(&hands, &|_| None).is_empty() && hands.calls().is_empty());
    assert!(steamcloud::finish_wanted(&d.ctx(), &tries, &|_| None, &free).is_empty());
    // Steam is still syncing it with Steam Cloud: as often as that takes.
    hands.now.lock().unwrap().status = Some(6);
    for _ in 0..8 {
        assert!(run(&hands, &free).is_empty());
    }
    assert!(wants() && d.mode() == StoreMode::Backup);
    // Not again at once by itself.
    let with = |_: &str| Some(Box::new(Shared(hands.clone())) as Box<dyn SteamHands>);
    hands.calls();
    assert!(steamcloud::finish_wanted(&d.ctx(), &tries, &with, &free).is_empty() && hands.calls().is_empty());
    // Done: handed over, with the wrapper in the launch options.
    hands.now.lock().unwrap().status = Some(3);
    let done = run(&hands, &free);
    assert!(done.len() == 1 && done[0].0 == KEY && done[0].1.is_ok(), "{done:?}");
    let link = d.entry().store.unwrap();
    assert_eq!((link.mode, link.wrapper, link.wants_sync), (StoreMode::Managed, true, false));
    assert_eq!(hands.now().launch_options.as_deref(), Some(steam::wrapper_options(runner, KEY, USER_OPTIONS).as_str()));
    assert!(run(&hands, &free).is_empty());
    // Chosen again: nothing left to do.
    assert!(!steamcloud::want_sync(KEY, true).unwrap().store.unwrap().wants_sync);
    steamcloud::hand_back_through(&d.ctx(), KEY, &*hands).unwrap();

    // Taken back before it was done.
    steamcloud::want_sync(KEY, true).unwrap();
    steamcloud::want_sync(KEY, false).unwrap();
    hands.calls();
    assert!(run(&hands, &free).is_empty() && hands.calls().is_empty());

    // Steam doesn't take the launch options: given up after a few tries, as it was.
    let failing = Arc::new(FakeHands { options_fail: true, ..FakeHands::new(true) });
    steamcloud::want_sync(KEY, true).unwrap();
    let mut given_up = Vec::new();
    for n in 1..=8 {
        given_up = run(&failing, &free);
        if !given_up.is_empty() {
            assert_eq!(n, 5);
            break;
        }
    }
    assert!(given_up.len() == 1 && given_up[0].1.is_err());
    assert!(!wants() && d.mode() == StoreMode::Backup && failing.now().app_enabled);
    let why = ludonimbus_core::state::game(KEY).last_error.unwrap();
    assert!(why.contains("Not switched to sync") && why.contains("didn't take them"), "{why}");
}

/// A game is handed over while the user changes their mind: they turn its
/// backup off, or take 「同步」 back. What they set stays, and Steam is as it
/// was before: Steam Cloud on, their own launch options. Otherwise nobody
/// keeps the saves, or the game syncs against their word. Nor do the saves go
/// to the cloud once more: what was to be kept before the hand-over is only
/// uploaded when that had begun by then.
fn changed_while_handed_over(root: &Path) {
    let store = Logged::default();
    let d = Device::new(root, &store, "V");
    d.add();
    d.steam.set_sync_state("synchronized");
    let backup_off: fn() = backup_off;
    let sync_taken_back: fn() = || {
        steamcloud::want_sync(KEY, false).unwrap();
    };
    let waiting = steamcloud::want_sync(KEY, true).unwrap();
    let again = || {
        config::update(|c| {
            *c.game_mut(KEY).unwrap() = waiting.clone();
            Ok(())
        })
        .unwrap()
    };
    let tries = Mutex::new(steamcloud::Wanted::default());
    let background = |ctx: &Ctx, hands: &Arc<FakeHands>| {
        let with = |_: &str| Some(Box::new(Shared(hands.clone())) as Box<dyn SteamHands>);
        let free = |_: &str| Some(Box::new(()) as ludonimbus_core::localapi::Guard);
        steamcloud::finish_wanted(ctx, &tries, &with, &free)
    };

    // In the background, at every moment of it: after it read the settings,
    // while the saves are uploaded, while Steam is changed. With and without
    // the wrapper.
    let mut wrong = Vec::new();
    let mut n = 0;
    for (what, change, set) in [("backup off", backup_off, (false, true)), ("sync taken back", sync_taken_back, (true, false))] {
        for (wrapper, at) in [true, false].iter().flat_map(|w| ["before", "read", "upload", "cloud false", "options "].map(|at| (*w, at))) {
            if !wrapper && at == "options " {
                continue;
            }
            n += 1;
            again();
            d.steam.save("slot1.sav", &format!("v{n}"));
            let ctx = d.ctx();
            let hands = Arc::new(FakeHands::new(wrapper));
            // Once by another program, as from the window while the tray app
            // hands the game over.
            let change: fn() = if (what, wrapper, at) == ("backup off", true, "read") { backup_off_elsewhere } else { change };
            let versions = d.versions().len();
            store.take();
            match at {
                "before" => change(),
                "upload" => store.during_upload(change),
                _ => *hands.meanwhile.lock().unwrap() = Some((at, change)),
            }
            let told = background(&ctx, &hands);
            let requests = store.take();
            let kept = usize::from(!matches!(at, "before" | "read"));
            let more = (d.versions().len() - versions, uploads(&requests), queued().len());
            if more != (kept, kept, 0) || (kept == 0 && !only_reads(&requests)) {
                wrong.push(format!("{what} at {at:?} (wrapper: {wrapper}): {} versions more in the cloud, {} uploads, {} wait", more.0, more.1, more.2));
            }
            let (calls, steam) = (hands.calls(), hands.now());
            let left_alone = matches!(at, "cloud false" | "options ") || calls.iter().all(|c| c == "read");
            let g = d.entry();
            let link = g.store.clone().unwrap();
            let is = (g.auto_sync, link.wants_sync, link.mode, link.wrapper, link.original_options.as_deref());
            let steam_is = (steam.app_enabled, steam.launch_options.as_deref());
            let right = is == (set.0, set.1, StoreMode::Backup, false, None) && steam_is == (true, Some(USER_OPTIONS)) && left_alone;
            let quiet = told.is_empty() && state::game(KEY).last_error.is_none() && background(&d.ctx(), &hands).is_empty() && hands.calls().is_empty();
            if !right || !quiet {
                wrong.push(format!(
                    "{what} at {at:?} (wrapper: {wrapper}): backup {}, {:?}, Steam Cloud {}, {:?}; {calls:?}",
                    is.0, is.2, steam_is.0, steam_is.1
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{} of {n}:\n{}", wrong.len(), wrong.join("\n"));
    // Chosen again later, it is handed over as ever.
    again();
    let hands = Arc::new(FakeHands::new(true));
    assert!(background(&d.ctx(), &hands)[0].1.is_ok() && d.mode() == StoreMode::Managed);

    // Another program was faster: nothing the user changed.
    again();
    let faster: fn() = || {
        config::update(|c| {
            let link = c.game_mut(KEY).unwrap().store.as_mut().unwrap();
            (link.mode, link.wants_sync) = (StoreMode::Managed, false);
            Ok(())
        })
        .unwrap()
    };
    let hands = Arc::new(FakeHands { meanwhile: Mutex::new(Some(("cloud false", faster))), ..FakeHands::new(true) });
    assert!(background(&d.ctx(), &hands)[0].1.is_ok() && !hands.now().app_enabled && d.entry().store.unwrap().wrapper);

    // Removed from the library meanwhile.
    again();
    let removed: fn() = || {
        games::remove(KEY).unwrap();
    };
    let hands = Arc::new(FakeHands { meanwhile: Mutex::new(Some(("options ", removed))), ..FakeHands::new(true) });
    assert!(background(&d.ctx(), &hands).is_empty() && d.cfg().game(KEY).is_none());
    assert_eq!((hands.now().app_enabled, hands.now().launch_options.as_deref()), (true, Some(USER_OPTIONS)));
    d.add();

    // The plugin goes before Steam is as it was: Steam Cloud stayed off, and
    // the user is told at once. The wrapper is noted, to be taken out later.
    again();
    let hands = Arc::new(FakeHands { meanwhile: Mutex::new(Some(("options ", backup_off))), then_gone: true, ..FakeHands::new(true) });
    let told = background(&d.ctx(), &hands);
    let why = state::game(KEY).last_error.unwrap();
    assert!(told.len() == 1 && told[0].1.is_err() && why.contains("turn on \"Keep game saves in the Steam Cloud\""), "{why}");
    let g = d.entry();
    let link = g.store.unwrap();
    assert_eq!((g.auto_sync, link.mode, link.wrapper, link.original_options.as_deref()), (false, StoreMode::Backup, true, Some(USER_OPTIONS)));

    // Chosen in the window, with a plugin that leaves the launch options to
    // Steam's file: Steam Cloud goes back on.
    let changed = |e: anyhow::Error| e.downcast::<steamcloud::ChangedMeanwhile>().unwrap().cloud_off;
    let left_to_steam = |original: &str| {
        let (g, local) = (d.entry(), d.steam.local());
        let link = g.store.unwrap();
        assert_eq!((g.auto_sync, link.mode, link.wrapper, local.as_str()), (false, StoreMode::Backup, false, original));
    };
    again();
    let original = d.steam.local();
    let hands = FakeHands { meanwhile: Mutex::new(Some(("cloud false", backup_off))), ..FakeHands::new(false) };
    assert!(!changed(steamcloud::take_over_through(&d.ctx(), KEY, true, &hands).unwrap_err()));
    assert_eq!(hands.calls(), ["read", "cloud false", "cloud true"]);
    left_to_steam(&original);

    // Without a plugin, all of them at once: by the time it is this one's
    // turn its backup is off.
    d.steam.set_shared(ALL_OFF);
    again();
    let ctx = d.ctx();
    backup_off();
    let done = steamcloud::take_over_all(&ctx, true).unwrap();
    assert!(done.len() == 1 && done[0].error.as_deref().is_some_and(|e| e.contains("changed meanwhile")), "{done:?}");
    left_to_steam(&original);
    // While the saves are uploaded: Steam's file isn't touched, not even to
    // be put back.
    again();
    d.steam.save("slot1.sav", "by hand");
    store.during_upload(backup_off);
    let written = || fs::metadata(steam::localconfig_path(&d.steam.root, ACCOUNT)).unwrap().modified().unwrap();
    let before = written();
    assert!(!changed(d.take_over(true).unwrap_err()));
    left_to_steam(&original);
    assert_eq!(written(), before);
    // While an upload fails, with the plugin that only has the switch: what
    // the user wants counts, and Steam Cloud goes back on.
    again();
    d.steam.save("slot1.sav", "by hand, not uploaded");
    store.during_upload(backup_off);
    store.fail(nth(1, |r| r.starts_with("upload ")), Failure::Away);
    let hands = FakeHands::new(false);
    assert!(!changed(steamcloud::take_over_through(&d.ctx(), KEY, true, &hands).unwrap_err()));
    assert_eq!((hands.calls(), queued().len()), (["read", "cloud false", "cloud true"].map(String::from).to_vec(), 0));
    left_to_steam(&original);
    // Once the launch options are set, before the settings say so: they go
    // back. The lock of the settings holds the hand-over up there.
    again();
    d.steam.save("slot1.sav", "by hand, again");
    let file = d.home.join("config.json");
    let local = steam::localconfig_path(&d.steam.root, ACCOUNT);
    store.during_upload(move || {
        let lock = FileLock::acquire(&file.with_extension("lock"), Duration::from_secs(5)).unwrap();
        std::thread::spawn(move || {
            let start = Instant::now();
            while !fs::read_to_string(&local).unwrap_or_default().contains("ludonimbus-run") {
                assert!(start.elapsed() < Duration::from_secs(8));
                std::thread::sleep(Duration::from_millis(5));
            }
            let mut c = config::load().unwrap();
            c.game_mut(KEY).unwrap().auto_sync = false;
            fs::write(&file, serde_json::to_vec(&c).unwrap()).unwrap();
            drop(lock);
        });
    });
    assert!(!changed(d.take_over(true).unwrap_err()));
    left_to_steam(&original);
}

/// How a game is before it is handed over, for the tests below.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Before {
    /// The cloud doesn't know the game yet.
    New,
    /// The saves changed since they were backed up.
    PlayedOn,
    /// The cloud has the saves as they are: that version is kept.
    BackedUp,
    /// Played on, and two versions from before that wait for the cloud.
    TwoWait,
}

/// How a game is handed over.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Way {
    /// Through Steam's plugin: in the background, from the panel in Steam.
    Plugin { wrapper: bool },
    /// In Steam's file, with Steam closed: the window without a plugin, the
    /// command line.
    File,
}

/// A device that is about to hand the game over, and its Steam.
fn about_to_hand_over(root: &Path, name: &str, before: Before, way: Way) -> (Device, FakeHands) {
    let store = Logged::default();
    let d = Device::new(root, &store, name);
    d.add();
    d.steam.set_sync_state("synchronized");
    d.steam.save("slot1.sav", "v1");
    if before != Before::New {
        uploaded(d.sync());
    }
    if before == Before::TwoWait {
        pause::pause().unwrap();
        for progress in ["v2", "v3"] {
            d.steam.save("slot1.sav", progress);
            assert!(matches!(d.sync(), Outcome::Queued { .. }));
        }
        pause::resume().unwrap();
    }
    if before != Before::BackedUp {
        d.steam.save("slot1.sav", "now");
    }
    if way == Way::File {
        d.steam.set_shared(ALL_OFF);
    }
    steamcloud::want_sync(KEY, true).unwrap();
    (d, FakeHands::new(way != Way::Plugin { wrapper: false }))
}

fn hand_over(ctx: &Ctx, hands: &FakeHands, way: Way) -> Result<GameEntry> {
    match way {
        Way::Plugin { wrapper } => steamcloud::take_over_through(ctx, KEY, wrapper, hands),
        Way::File => steamcloud::take_over(ctx, KEY, true),
    }
}

/// How things are for the game, apart from its entry and Steam.
#[derive(Debug, Clone, PartialEq)]
struct Things {
    /// The versions in the cloud, and the ones that wait on this device.
    in_the_cloud: Vec<String>,
    waiting: Vec<String>,
    /// The version this device is at, all that its state says about the
    /// game, and what it keeps of that version.
    at: Option<String>,
    noted: (serde_json::Value, Option<Vec<u8>>),
}

impl Things {
    /// How they are after a hand-over that sent these requests. A version
    /// whose upload got through is finished: it is in the cloud and waits no
    /// more. When something fails before its last step, it waits to be
    /// finished. Nothing else changes: not what waited before, and of a
    /// version that was only made for this and didn't get there, nothing is
    /// left.
    fn after(&self, requests: &[String]) -> Things {
        let failed = requests.iter().position(|r| r == FAILED).and_then(|at| requests[..at].iter().rposition(|r| r != CHANGED));
        let (mut now, mut last) = (self.clone(), None);
        for (n, r) in requests.iter().enumerate() {
            let upload = r.strip_prefix("upload games/fake-game/packs/").and_then(|r| r.strip_suffix(".zip"));
            match (upload, Some(n) == failed) {
                (Some(id), false) => {
                    now.waiting.retain(|w| w != id);
                    now.in_the_cloud.push(id.to_string());
                    last = Some(id);
                }
                (None, true) => {
                    now.waiting.extend(last.map(str::to_string));
                    now.in_the_cloud.retain(|id| *r != format!("write games/fake-game/saves/main/{id}.json"));
                }
                _ => {}
            }
        }
        // One that was there already, but for its last steps, was sent again.
        now.in_the_cloud.sort();
        now.in_the_cloud.dedup();
        now.waiting.sort();
        let made = now.in_the_cloud.iter().chain(&now.waiting).find(|id| !self.in_the_cloud.contains(id) && !self.waiting.contains(id));
        now.at = made.or(self.at.as_ref()).cloned();
        now
    }

    /// What isn't as `wanted` says.
    fn unlike(&self, wanted: &Things) -> Vec<String> {
        let mut says = Vec::new();
        if self.in_the_cloud != wanted.in_the_cloud {
            says.push(format!("{} versions in the cloud instead of {}", self.in_the_cloud.len(), wanted.in_the_cloud.len()));
        }
        if self.waiting != wanted.waiting {
            says.push(format!("{} versions wait instead of {}", self.waiting.len(), wanted.waiting.len()));
        }
        if self.at != wanted.at {
            says.push(format!("this device is at {:?} instead of {:?}", self.at, wanted.at));
        }
        says
    }
}

/// The user turned the game's backup off during a hand-over: what isn't as
/// they want it. `then` is how things were when that began, `requests` is
/// what it sent.
fn wrong_after(d: &Device, hands: &FakeHands, original: &str, then: &Things, requests: &[String], done: &Result<GameEntry>) -> Vec<String> {
    let mut says = Vec::new();
    if !done.as_ref().is_err_and(|e| e.is::<steamcloud::ChangedMeanwhile>()) {
        says.push(format!("{done:?}"));
    }
    // It is turned off while Steam is asked otherwise.
    let (until, after) = requests.split_at(requests.iter().position(|r| r == CHANGED).unwrap_or(0));
    if uploads(after) > 0 {
        says.push(format!("{} uploads began after it", uploads(after)));
    }
    let a_version = uploads(until) > 0 || until.last().is_some_and(|r| r.ends_with(".pin.json"));
    let a_record = until.iter().any(|r| r == "read format.json" || r == "list library");
    let finishes = |r: &String| a_version || (a_record && (r == "write format.json" || r.starts_with("write library/")));
    let marks = |r: &String| r == CHANGED || r == FAILED;
    let more: Vec<_> = after.iter().filter(|r| !marks(r) && !only_reads(std::slice::from_ref(r)) && !finishes(r)).collect();
    if !more.is_empty() {
        says.push(format!("written after it: {more:?}"));
    }
    let (now, wanted) = (d.things(), then.after(requests));
    says.extend(now.unlike(&wanted));
    if !a_version && now.noted != then.noted {
        says.push(format!("noted: {:?} instead of {:?}", now.noted, then.noted));
    }
    let (g, steam) = (d.entry(), hands.now());
    let link = g.store.unwrap();
    let as_before = (steam.app_enabled, steam.launch_options.as_deref(), d.steam.local() == original) == (true, Some(USER_OPTIONS), true);
    if (g.auto_sync, link.mode, link.wrapper) != (false, StoreMode::Backup, false) || !as_before {
        says.push("the game or Steam isn't as the user wants it".into());
    }
    says
}

/// Before a game is handed over its saves are kept in the cloud, which can
/// take minutes. The user turns backup off while Steam is asked, or during
/// any request of that: no upload begins after it, nothing more waits, and
/// what waited before still does, whole. What is on its way by then is
/// finished: a version, or the record of a game the cloud didn't know (no
/// saves).
#[test]
fn nothing_goes_up_once_backup_is_off() {
    const WRAPPER: Way = Way::Plugin { wrapper: true };
    let (_one, tmp, _runner) = bench();
    let (mut wrong, mut tried) = (Vec::new(), 0);
    for (before, way) in [
        (Before::New, WRAPPER),
        (Before::PlayedOn, WRAPPER),
        (Before::BackedUp, WRAPPER),
        (Before::TwoWait, WRAPPER),
        (Before::PlayedOn, Way::Plugin { wrapper: false }),
        (Before::PlayedOn, Way::File),
    ] {
        // 0 is while Steam is asked; its file is read at once.
        for n in usize::from(way == Way::File).. {
            let (d, hands) = about_to_hand_over(tmp.path(), &format!("{before:?}-{way:?}-{n}").replace([' ', ':', '{', '}'], ""), before, way);
            let (ctx, original, then) = (d.ctx(), d.steam.local(), d.things());
            d.store.take();
            match n {
                0 => *hands.meanwhile.lock().unwrap() = Some(("read", backup_off)),
                _ => d.store.during_request(n, backup_off),
            }
            let done = hand_over(&ctx, &hands, way);
            let requests = d.store.take();
            let during = requests.iter().position(|r| r == CHANGED).map_or("Steam is asked", |at| requests[at - 1].as_str());
            tried += 1;
            let says = wrong_after(&d, &hands, &original, &then, &requests, &done);
            if !says.is_empty() {
                wrong.push(format!("{before:?}, {way:?}, at {n} ({during}): {}", says.join("; ")));
            }
            // All of it is on its way; from there on the ways are the same.
            if during.ends_with(".pin.json") || (during.starts_with("upload ") && way != WRAPPER) {
                break;
            }
        }
    }
    assert!(wrong.is_empty(), "{} of {tried}:\n{}", wrong.len(), wrong.join("\n"));
}

/// A try to hand a game over: how things were when it began, what it sent
/// and how it ended.
type Try = (Things, Vec<String>, Result<GameEntry>);

/// Hand the game over, and again when that failed, as the background does:
/// until it worked, or the user turned backup off.
fn hand_over_again(d: &Device, hands: &FakeHands, way: Way) -> Vec<Try> {
    let mut tries: Vec<Try> = Vec::new();
    while tries.len() < 5 && d.entry().auto_sync && tries.last().is_none_or(|(_, _, done)| done.is_err()) {
        let (then, ctx) = (d.things(), d.ctx());
        let done = hand_over(&ctx, hands, way);
        tries.push((then, d.store.take(), done));
    }
    tries
}

/// The cloud doesn't know the game yet, and can't be got ready for it at
/// first. When that is tried again, the user turns backup off in another
/// program: nothing of the hand-over goes up or waits to, and this device is
/// at what it was at, whoever tried it again: the same hand-over, or the next
/// one in the background. Nor does anything wait until the cloud is ready, in
/// case the program ends there.
#[test]
fn turned_off_while_what_failed_is_tried_again() {
    let (_one, tmp, _runner) = bench();
    let mut wrong = Vec::new();
    for way in [Way::Plugin { wrapper: true }, Way::File] {
        for failure in [Failure::Refused, Failure::Away] {
            let (d, hands) = about_to_hand_over(tmp.path(), &format!("R-{}-{failure:?}", way == Way::File), Before::New, way);
            let (original, then) = (d.steam.local(), d.things());
            d.store.take();
            let ready = |r: &str| r == "write format.json";
            d.store.fail(nth(1, ready), failure);
            let waited = Arc::new(Mutex::new(None));
            let waits = waited.clone();
            d.store.during(nth(2, ready), move || {
                *waits.lock().unwrap() = Some(queued());
                backup_off_elsewhere();
            });
            let tries = hand_over_again(&d, &hands, way);
            let sent: Vec<&String> = tries.iter().flat_map(|(_, requests, _)| requests).collect();
            assert!(sent.iter().any(|r| *r == FAILED) && sent.iter().any(|r| *r == CHANGED), "{way:?}, {failure:?}: {sent:#?}");
            let (_, requests, done) = tries.last().unwrap();
            let mut says = wrong_after(&d, &hands, &original, &then, requests, done);
            if d.things() != then || sent.iter().any(|r| r.starts_with("upload ")) {
                says.push(format!("{sent:#?}"));
            }
            let waited = waited.lock().unwrap().take().unwrap();
            if !waited.is_empty() {
                says.push(format!("{waited:?} waited before the cloud was ready"));
            }
            if !says.is_empty() {
                wrong.push(format!("{way:?}, {failure:?}: {}", says.join("; ")));
            }
        }
    }
    assert!(wrong.is_empty(), "{} of 4:\n{}", wrong.len(), wrong.join("\n"));
}

/// When a request of a hand-over fails, what the user does about the game's
/// backup.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Then {
    /// It stays on.
    Stays,
    /// They turn it off during that request.
    AtOnce,
    /// They turn it off when it is tried again, during the last request
    /// before the next upload.
    Later,
}

/// The same with any request that fails. When backup stays on, the game is
/// handed over in the end and its saves are in the cloud once.
#[test]
fn nothing_goes_up_once_backup_is_off_after_a_failure() {
    const WRAPPER: Way = Way::Plugin { wrapper: true };
    let (_one, tmp, _runner) = bench();
    let (mut wrong, mut tried) = (Vec::new(), 0);
    for (before, way, failure, from, all) in [
        (Before::New, WRAPPER, Failure::Refused, 1, &[Then::Stays, Then::Later][..]),
        (Before::New, Way::File, Failure::Away, 1, &[Then::AtOnce]),
        (Before::BackedUp, WRAPPER, Failure::Refused, 1, &[Then::Stays, Then::AtOnce, Then::Later]),
        // The first of those that waited is in the cloud.
        (Before::TwoWait, WRAPPER, Failure::Away, 6, &[Then::Stays, Then::AtOnce]),
    ] {
        let run = |failing: Option<usize>, off: Option<usize>| {
            let name = format!("F-{before:?}-{}-{}-{}", way == Way::File, failing.unwrap_or_default(), off.unwrap_or_default());
            let (d, hands) = about_to_hand_over(tmp.path(), &name, before, way);
            let original = d.steam.local();
            d.store.take();
            if let Some(n) = failing {
                d.store.fail(nth(n, |_| true), failure);
            }
            if let Some(n) = off {
                d.store.during_request(n, backup_off);
            }
            let tries = hand_over_again(&d, &hands, way);
            (d, hands, original, tries)
        };
        let saves = |r: &str| r.starts_with("upload ") || r.ends_with(".pin.json");
        // After the last of these nothing more is done about the saves.
        let undisturbed = run(None, None).3.remove(0).1;
        let last = undisturbed.iter().rposition(|r| saves(r)).unwrap() + 1;
        for failing in from..=last {
            let what = format!("{before:?}, {way:?}, {} fails ({failure:?})", undisturbed[failing - 1]);
            // The requests with backup on, to find the last one before the
            // next upload.
            let mut sent: Vec<String> = Vec::new();
            for then in all {
                tried += 1;
                let off = match then {
                    Then::Stays => None,
                    Then::AtOnce => Some(failing),
                    Then::Later => (failing..sent.len()).find(|n| saves(&sent[*n])),
                };
                let (d, hands, original, tries) = run(Some(failing), off);
                let mut says = Vec::new();
                if *then == Then::Stays {
                    for (n, (then, requests, _)) in tries.iter().enumerate() {
                        let now = tries.get(n + 1).map_or_else(|| d.things(), |(next, _, _)| next.clone());
                        says.extend(now.unlike(&then.after(requests)).into_iter().map(|s| format!("try {}: {s}", n + 1)));
                    }
                    let (first, now, (_, _, done)) = (&tries[0].0, d.things(), tries.last().unwrap());
                    let in_the_end = first.in_the_cloud.len() + first.waiting.len() + usize::from(before != Before::BackedUp);
                    if done.is_err() || (now.in_the_cloud.len(), now.waiting.len()) != (in_the_end, 0) {
                        says.push(format!("{done:?}, {} versions in the cloud instead of {in_the_end}, {} wait", now.in_the_cloud.len(), now.waiting.len()));
                    }
                    sent = tries.into_iter().flat_map(|(_, requests, _)| requests).filter(|r| r != FAILED).collect();
                } else {
                    let (then, requests, done) = tries.last().unwrap();
                    says = wrong_after(&d, &hands, &original, then, requests, done);
                }
                if !says.is_empty() {
                    wrong.push(format!("{what}, backup off: {then:?} ({off:?}): {}", says.join("; ")));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{} of {tried}:\n{}", wrong.len(), wrong.join("\n"));
}

/// The upload of a large save breaks off after the first of its parts. While
/// backup stays on, that version waits, and the next try only sends the rest.
/// Once the user has turned backup off, nothing of it waits.
#[test]
fn a_large_save_goes_on_where_it_broke_off_while_backup_is_on() {
    let (_one, _tmp, _runner) = bench();
    // On the disk: memory set aside for files can be too small for these.
    let disk = tempfile::tempdir().unwrap();
    for off in [false, true] {
        let (d, hands) = about_to_hand_over(disk.path(), &format!("L-{off}"), Before::New, Way::File);
        for slot in ["slot2.sav", "slot3.sav"] {
            d.steam.save(slot, &slot.repeat(34 * 1024 * 1024 / slot.len()));
        }
        let then = d.things();
        let second = || nth(2, |r| r.starts_with("upload "));
        d.store.fail(second(), Failure::Away);
        if off {
            d.store.during(second(), backup_off);
        }
        let e = hand_over(&d.ctx(), &hands, Way::File).unwrap_err();
        assert_eq!(uploads(&d.store.take()), 2);
        if off {
            assert!(e.is::<steamcloud::ChangedMeanwhile>(), "{e:#}");
            assert_eq!(d.things(), then);
            continue;
        }
        assert!(e.to_string().starts_with("Before taking over, the saves as they are now have to be in the cloud"), "{e:#}");
        assert_eq!((d.things().in_the_cloud.len(), queued().len()), (0, 1));
        hand_over(&d.ctx(), &hands, Way::File).unwrap();
        assert_eq!(uploads(&d.store.take()), 1);
        assert_eq!((d.things().in_the_cloud.len(), queued().len()), (1, 0));
    }
}

/// Another sync of the game goes first, and the user turns backup off while
/// the hand-over waits for it: it doesn't go to the cloud any more.
#[test]
fn turned_off_while_a_hand_over_waits_its_turn() {
    let (_one, tmp, _runner) = bench();
    let (d, mut hands) = about_to_hand_over(tmp.path(), "W", Before::TwoWait, Way::Plugin { wrapper: true });
    // It begins while Steam's state is read: a game that is being synced
    // isn't handed over in the first place.
    hands.meanwhile = Mutex::new(Some(("read", || {
        let (tell, it_has_begun) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let lock = FileLock::acquire(&paths::locks_dir().join(format!("sync-{KEY}.lock")), Duration::from_secs(5)).unwrap();
            tell.send(()).unwrap();
            std::thread::sleep(Duration::from_millis(200));
            backup_off();
            drop(lock);
        });
        it_has_begun.recv().unwrap();
    })));
    let (ctx, waited) = (d.ctx(), queued());
    d.store.take();
    let e = hand_over(&ctx, &hands, Way::Plugin { wrapper: true }).unwrap_err();
    assert!(e.is::<steamcloud::ChangedMeanwhile>(), "{e:#}");
    // Whether the cloud can be reached is asked before.
    assert_eq!(d.store.take(), ["list games/fake-game/saves/main"]);
    assert_eq!((queued(), waited.len()), (waited, 2));
}

/// A backup that may be called off ends at whichever question that is said,
/// also the last one, once its files are packed: it isn't in the cloud,
/// nothing of it waits or lies about, and this device is at what it was at.
/// The same when syncing is paused: it doesn't wait for that to end.
#[test]
fn a_backup_is_called_off_at_any_question() {
    let (_one, tmp, _runner) = bench();
    // How often it is asked, and what it sends when nobody calls it off.
    for (before, paused, questions, all) in [(Before::TwoWait, false, 6, 3), (Before::BackedUp, false, 2, 0), (Before::PlayedOn, true, 1, 0)] {
        for n in 1..=questions + 1usize {
            let (d, _) = about_to_hand_over(tmp.path(), &format!("Q-{before:?}-{n}"), before, Way::File);
            let (ctx, game, then) = (d.ctx(), d.entry(), d.things());
            if paused {
                pause::pause().unwrap();
            }
            d.store.take();
            let asked = std::cell::Cell::new(0);
            let done = sync::backup_while(&ctx, &game, "kept", &|| {
                asked.set(asked.get() + 1);
                match asked.get() == n {
                    true => Err(anyhow::anyhow!("called off")),
                    false => Ok(()),
                }
            });
            let requests = d.store.take();
            pause::resume().unwrap();
            let (now, sent, kept) = (d.things(), uploads(&requests), requests.iter().any(|r| r.contains(".pin.json")));
            let said = format!("{before:?}, paused: {paused}, question {n} of {questions}: {done:?}, {requests:?}");
            assert_eq!(asked.get(), n.min(questions), "{said}");
            // From the third on it is about the versions that waited, one by
            // one, and then about its own.
            let (before_it, kept_it) = match (n > questions, paused) {
                (true, false) => (all, true),
                _ => (then.waiting.len().min(n.saturating_sub(3)), false),
            };
            match (n > questions, paused) {
                (true, false) => assert!(done.is_ok(), "{said}"),
                (true, true) => assert!(done.is_err_and(|e| pause::is_paused_error(&e)), "{said}"),
                _ => assert!(done.is_err_and(|e| e.to_string() == "called off"), "{said}"),
            }
            assert_eq!((sent, kept), (before_it, kept_it), "{said}");
            let mut wrong = now.unlike(&then.after(&requests));
            if sent == 0 && !kept && now != then {
                wrong.push(format!("noted: {:?} instead of {:?}", now.noted, then.noted));
            }
            assert!(wrong.is_empty(), "{said}: {}", wrong.join("; "));
            let files = fs::read_dir(paths::pending_dir().join(KEY)).into_iter().flatten().flatten().map(|f| f.file_name().into_string().unwrap());
            let others: Vec<String> = files.filter(|f| !now.waiting.iter().any(|id| f.starts_with(id.as_str()))).collect();
            assert!(others.is_empty(), "{said}: {others:?} lie about");
        }
    }
}

/// A backup the user makes by hand isn't asked about: with backup off it
/// goes up as ever, after the versions that wait.
#[test]
fn a_backup_by_hand_goes_up_with_backup_off() {
    let (_one, tmp, _runner) = bench();
    for (before, sent) in [(Before::New, 1), (Before::BackedUp, 0), (Before::TwoWait, 3)] {
        let (d, _) = about_to_hand_over(tmp.path(), &format!("H-{before:?}"), before, Way::File);
        backup_off();
        let (ctx, game, versions) = (d.ctx(), d.entry(), d.versions().len());
        d.store.take();
        let id = uploaded(sync::backup_now(&ctx, &game, "by hand").unwrap());
        assert_eq!(uploads(&d.store.take()), sent, "{before:?}");
        let now = d.versions();
        assert_eq!((now.len(), queued().len()), (versions + sent, 0), "{before:?}");
        let it = now.iter().find(|s| s.id == id).unwrap();
        assert_eq!(it.comment, "by hand", "{before:?}");
    }
}

/// Nor is it taken back: with backup off too, one that doesn't get through
/// waits on this device, which is at it, and goes up with the next one.
#[test]
fn a_backup_by_hand_waits_for_the_cloud() {
    let (_one, tmp, _runner) = bench();
    for (n, fails) in ["list games/", "upload ", "/index.json", ".pin.json"].into_iter().enumerate() {
        let (d, _) = about_to_hand_over(tmp.path(), &format!("W-{n}"), Before::PlayedOn, Way::File);
        backup_off();
        let (game, then) = (d.entry(), d.things());
        d.store.take();
        d.store.fail(nth(1, move |r| r.contains(fails)), Failure::Away);
        let done = sync::backup_now(&d.ctx(), &game, "by hand").unwrap();
        let Outcome::Queued { id, .. } = done else { panic!("{fails}: {done:?}") };
        let now = d.things();
        assert_eq!((&now.waiting, &now.at), (&vec![id.clone()], &Some(id.clone())), "{fails}");
        assert_eq!(uploaded(sync::backup_now(&d.ctx(), &game, "by hand, again").unwrap()), id, "{fails}");
        let now = d.versions();
        assert_eq!((now.len(), queued().len()), (then.in_the_cloud.len() + 1, 0), "{fails}");
        assert_eq!(now.iter().find(|s| s.id == id).unwrap().comment, "by hand, again", "{fails}");
    }
}

/// The files this device has of versions of the game that are being made
/// or wait, wherever they are: in the queue and in its working folders.
fn kept_here(ends: &str) -> Vec<PathBuf> {
    fn walk(dir: &Path, ends: &str, out: &mut Vec<PathBuf>) {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            match path.is_dir() {
                true => walk(&path, ends, out),
                false if name.strip_suffix(ends).is_some_and(v2::is_snapshot_id) => out.push(path),
                false => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(&paths::pending_dir().join(KEY), ends, &mut out);
    walk(&paths::staging_dir(), ends, &mut out);
    out
}

/// This device's count in each version it made of the game, in the cloud
/// or waiting here, smallest first. A count is never given twice: two
/// different saves would look like one change.
fn counts(d: &Device) -> Vec<u64> {
    let me = d.cfg().device.id;
    let mut manifests: Vec<Vec<u8>> = d
        .store
        .inner
        .paths()
        .into_iter()
        .filter(|p| p.strip_prefix("games/fake-game/saves/main/").and_then(|p| p.strip_suffix(".json")).is_some_and(v2::is_snapshot_id))
        .map(|p| d.store.inner.read(&p).unwrap().unwrap())
        .collect();
    let queue = paths::pending_dir().join(KEY);
    manifests.extend(queued().iter().map(|id| fs::read(queue.join(format!("{id}.json"))).unwrap()));
    let mut counts: Vec<u64> = manifests
        .iter()
        .map(|m| serde_json::from_slice::<v2::Manifest>(m).unwrap())
        .filter(|m| m.device_id == me && !m.is_side())
        .map(|m| m.vv.get(&me))
        .collect();
    counts.sort();
    counts
}

/// After `then`, nothing went up or waits that wasn't there or waiting
/// already, and this device is at what it was at.
fn nothing_new(then: &Things, now: &Things) -> Vec<String> {
    let known = |id: &String| then.in_the_cloud.contains(id) || then.waiting.contains(id);
    let mut says: Vec<String> = now.in_the_cloud.iter().chain(&now.waiting).filter(|id| !known(id)).map(|id| format!("{id} is new")).collect();
    if now.at != then.at {
        says.push(format!("this device is at {:?} instead of {:?}", now.at, then.at));
    }
    says
}

/// Then the user plays on and backs up by hand while syncing is paused, and
/// what waits goes up: no count of this device is given twice.
fn counted_once(d: &Device, said: &str) {
    d.steam.save("slot1.sav", "later");
    pause::pause().unwrap();
    assert!(matches!(sync::backup_now(&d.ctx(), &d.entry(), "by hand").unwrap(), Outcome::Queued { .. }), "{said}");
    pause::resume().unwrap();
    sync::flush_pending(d.ctx().cloud().unwrap(), KEY).unwrap();
    let counts = counts(d);
    let mut once = counts.clone();
    once.dedup();
    assert_eq!(counts, once, "{said}");
}

/// A backup called off once its version was made leaves nothing that the
/// background could send later, also when a file of that version can't be
/// removed at that moment (another program has it open, and lets it be read
/// and written but not deleted). Once the file is free again, the waiting
/// versions go up: only the ones that waited before.
#[cfg(windows)]
#[test]
fn a_backup_called_off_leaves_nothing_to_send() {
    use std::os::windows::fs::OpenOptionsExt;
    let (_one, tmp, _runner) = bench();
    for before in [Before::PlayedOn, Before::TwoWait] {
        let (d, _) = about_to_hand_over(tmp.path(), &format!("L-{before:?}"), before, Way::File);
        let (ctx, game, then) = (d.ctx(), d.entry(), d.things());
        let old = kept_here(".json");
        let held = std::cell::RefCell::new(Vec::new());
        let done = sync::backup_while(&ctx, &game, "kept", &|| {
            let made: Vec<PathBuf> = kept_here(".json").into_iter().filter(|p| !old.contains(p)).collect();
            if made.is_empty() {
                return Ok(());
            }
            // FILE_SHARE_READ | FILE_SHARE_WRITE, not FILE_SHARE_DELETE.
            held.borrow_mut().extend(made.iter().map(|p| fs::OpenOptions::new().read(true).share_mode(3).open(p).unwrap()));
            backup_off();
            Err(anyhow::anyhow!("called off"))
        });
        assert!(done.is_err_and(|e| e.to_string() == "called off"), "{before:?}");
        assert!(!held.borrow().is_empty(), "{before:?}");
        drop(held);
        sync::flush_pending(ctx.cloud().unwrap(), KEY).unwrap();
        let wrong = nothing_new(&then, &d.things());
        assert!(wrong.is_empty(), "{before:?}: {}", wrong.join("; "));
    }
}

/// A program that ends at any question of a backup (here: one that stops
/// there) leaves nothing of the version it was making for the background to
/// send later: only what waited before goes up.
#[test]
fn a_backup_ended_at_any_question_leaves_nothing_to_send() {
    let (_one, tmp, _runner) = bench();
    for before in [Before::PlayedOn, Before::TwoWait] {
        for n in 1.. {
            let (d, _) = about_to_hand_over(tmp.path(), &format!("E-{before:?}-{n}"), before, Way::File);
            let (ctx, game, then) = (d.ctx(), d.entry(), d.things());
            let asked = std::cell::Cell::new(0);
            let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                sync::backup_while(&ctx, &game, "kept", &|| {
                    asked.set(asked.get() + 1);
                    if asked.get() == n {
                        std::panic::panic_any("the program ends here");
                    }
                    Ok(())
                })
            }));
            if asked.get() < n {
                assert!(n > 1 && ended.is_ok_and(|done| done.is_ok()), "{before:?}, question {n}");
                break;
            }
            assert!(ended.is_err(), "{before:?}, question {n}");
            sync::flush_pending(ctx.cloud().unwrap(), KEY).unwrap();
            let wrong = nothing_new(&then, &d.things());
            assert!(wrong.is_empty(), "{before:?}, question {n}: {}", wrong.join("; "));
        }
    }
}

/// When the mark that says a version's manifest may be in the cloud can't
/// be written, the manifest doesn't go there either. Otherwise the version
/// could be in the cloud while this device takes back its count, and give
/// it again to other saves. Here the connection goes when the version is
/// kept (its last step), in both ways of handing over.
#[test]
fn a_version_never_goes_up_without_its_mark() {
    let (_one, tmp, _runner) = bench();
    for (n, way) in [Way::Plugin { wrapper: true }, Way::File].into_iter().enumerate() {
        let said = format!("{way:?}");
        let (d, hands) = about_to_hand_over(tmp.path(), &format!("M-{n}"), Before::PlayedOn, way);
        let (then, old) = (d.things(), kept_here(".zip"));
        d.store.during_upload(move || {
            for zip in kept_here(".zip").into_iter().filter(|z| !old.contains(z)) {
                fs::create_dir_all(zip.with_extension("shown")).unwrap();
            }
        });
        d.store.fail(nth(1, |r| r.contains(".pin.json")), Failure::Away);
        assert!(hand_over(&d.ctx(), &hands, way).is_err(), "{said}");
        let now = d.things();
        let made: Vec<&String> = now.in_the_cloud.iter().chain(&now.waiting).filter(|id| !then.in_the_cloud.contains(id)).collect();
        // Either it went up and waits to be finished, this device being at
        // it, or nothing of it is anywhere.
        match made.as_slice() {
            [] => assert_eq!(now, then, "{said}"),
            [id] => assert_eq!((&now.waiting, now.at.as_ref()), (&vec![(*id).clone()], Some(*id)), "{said}"),
            _ => panic!("{said}: {made:?}"),
        }
        // What was to fail and didn't get to it.
        *d.store.fails.lock().unwrap() = None;
        counted_once(&d, &said);
    }
}

/// The user turns backup off while the hand-over waits to note the count of
/// its version (another program has the state file meanwhile): nothing goes
/// up after that, nothing waits, and this device is where it was. Both ways
/// of handing over.
#[test]
fn turned_off_while_its_count_is_noted_nothing_goes_up() {
    let (_one, tmp, _runner) = bench();
    for (n, way) in [Way::Plugin { wrapper: true }, Way::File].into_iter().enumerate() {
        let (d, hands) = about_to_hand_over(tmp.path(), &format!("N-{n}"), Before::PlayedOn, way);
        let (then, old) = (d.things(), kept_here(".json"));
        // The other program has the state file from the time the game's line
        // is read for the version (the request before it is made) until
        // backup is off. The hand-over goes on once it has it: a program
        // that only looked for the version's folder could come after the
        // count was noted on a busy machine.
        let (started, other) = std::sync::mpsc::channel();
        d.store.during(nth(2, |r| r == "list games/fake-game/saves/main"), move || {
            let (has, holds) = std::sync::mpsc::channel();
            let program = std::thread::spawn(move || {
                state::update(|_| {
                    has.send(()).unwrap();
                    let start = Instant::now();
                    while kept_here(".json").iter().all(|p| old.contains(p)) {
                        assert!(start.elapsed() < Duration::from_secs(30));
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    std::thread::sleep(Duration::from_millis(450));
                    backup_off_elsewhere();
                })
                .unwrap();
            });
            holds.recv().unwrap();
            started.send(program).unwrap();
        });
        d.store.take();
        let done = hand_over(&d.ctx(), &hands, way);
        other.try_recv().expect("the line is read for the version").join().unwrap();
        let requests = d.store.take();
        assert!(done.as_ref().is_err_and(|e| e.is::<steamcloud::ChangedMeanwhile>()), "{way:?}: {done:?}");
        assert_eq!(uploads(&requests), 0, "{way:?}: {requests:?}");
        let wrong = d.things().unlike(&then);
        assert!(wrong.is_empty(), "{way:?}: {}", wrong.join("; "));
    }
}

/// A version that has to wait can't be put in the queue (here something is
/// in the way of the queue's folder), and its manifest never got to the
/// cloud. This device isn't at it: the next sync, while syncing is paused,
/// puts the saves here in the queue.
#[test]
fn a_version_that_cannot_wait_leaves_this_device_where_it_was() {
    let (_one, tmp, _runner) = bench();
    for (n, way) in [Way::Plugin { wrapper: true }, Way::File].into_iter().enumerate() {
        let (d, hands) = about_to_hand_over(tmp.path(), &format!("Q-{n}"), Before::PlayedOn, way);
        let then = d.things();
        let queue = paths::pending_dir().join(KEY);
        let blocked = queue.clone();
        d.store.during_upload(move || {
            let _ = fs::remove_dir_all(&blocked);
            fs::write(&blocked, b"in the way").unwrap();
        });
        let manifest = |r: &str| r.strip_prefix("write games/fake-game/saves/main/").and_then(|r| r.strip_suffix(".json")).is_some_and(v2::is_snapshot_id);
        d.store.fail(nth(1, manifest), Failure::Away);
        assert!(hand_over(&d.ctx(), &hands, way).is_err(), "{way:?}");
        fs::remove_file(&queue).unwrap();
        let now = d.things();
        assert_eq!((&now.at, &now.in_the_cloud, now.waiting.len()), (&then.at, &then.in_the_cloud, 0), "{way:?}");
        pause::pause().unwrap();
        let out = d.sync_as(Trigger::Passive);
        pause::resume().unwrap();
        assert!(matches!(out, Outcome::Queued { .. }), "{way:?}: {out:?}");
        assert_eq!(queued().len(), 1, "{way:?}");
    }
}

/// The mark that a version's manifest may be in the cloud is gone by the
/// time the upload fails (here it is moved away), though the manifest got
/// there: the count of that version is never given again.
#[test]
fn a_version_keeps_its_count_whatever_its_mark_says() {
    let (_one, tmp, _runner) = bench();
    for (n, way) in [Way::Plugin { wrapper: true }, Way::File].into_iter().enumerate() {
        let (d, hands) = about_to_hand_over(tmp.path(), &format!("K-{n}"), Before::PlayedOn, way);
        d.store.during(nth(1, |r| r.contains(".pin.json")), || {
            for mark in kept_here(".shown") {
                fs::rename(&mark, mark.with_extension("moved")).unwrap();
            }
        });
        d.store.fail(nth(1, |r| r.contains(".pin.json")), Failure::Away);
        assert!(hand_over(&d.ctx(), &hands, way).is_err(), "{way:?}");
        counted_once(&d, &format!("{way:?}"));
    }
}

/// The saves here are neither what this device synced last nor the cloud's
/// newest (another device uploaded meanwhile): the version kept before the
/// hand-over goes beside the history, and this device isn't at it. Before
/// the game starts the user is asked which saves to keep, and the saves here
/// stay as they are, both ways of handing over. The same when that version
/// has to wait to be finished.
#[test]
fn a_hand_over_beside_the_history_keeps_the_question() {
    let (_one, tmp, _runner) = bench();
    let mut wrong = Vec::new();
    for waits in [false, true] {
        for way in [Way::File, Way::Plugin { wrapper: true }] {
            let store = Logged::default();
            let tag = format!("{}{}", if way == Way::File { "F" } else { "P" }, u8::from(waits));
            let a = Device::new(tmp.path(), &store, &format!("SA{tag}"));
            a.add();
            a.steam.set_sync_state("synchronized");
            a.steam.save("slot1.sav", "v1");
            uploaded(a.sync());
            let b = Device::new(tmp.path(), &store, &format!("SB{tag}"));
            b.add();
            b.steam.save("slot1.sav", "b2");
            uploaded(b.sync());
            a.activate();
            a.steam.save("slot1.sav", "a3");
            if way == Way::File {
                a.steam.set_shared(ALL_OFF);
            }
            steamcloud::want_sync(KEY, true).unwrap();
            let (at, hands) = (state::game(KEY).last_synced_id, FakeHands::new(way != Way::Plugin { wrapper: false }));
            if waits {
                // Its manifest goes up, then the connection goes.
                store.fail(nth(1, |r| r.contains(".pin.json")), Failure::Away);
                assert!(hand_over(&a.ctx(), &hands, way).is_err(), "{way:?}");
                assert_eq!(queued().len(), 1, "{way:?}");
                sync::flush_pending(a.ctx().cloud().unwrap(), KEY).unwrap();
                hand_over(&a.ctx(), &hands, way).unwrap();
            } else {
                hand_over(&a.ctx(), &hands, way).unwrap();
            }
            let (now, conflict) = (state::game(KEY).last_synced_id, state::game(KEY).conflict);
            // Steam Cloud is off for the game by now, whichever way it was handed over.
            a.steam.set_shared(ALL_OFF);
            let out = a.sync_as(Trigger::PreLaunch);
            let saves = a.steam.read_save("slot1.sav");
            if saves.as_deref() != Some("a3") || !matches!(out, Outcome::Conflict { .. }) || now != at {
                wrong.push(format!(
                    "{way:?}, waits: {waits}: at {now:?} instead of {at:?} (conflict {:?}), then {out:?}, saves here {saves:?}",
                    conflict.is_some()
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A version whose manifest went up, and then the connection went: it waits
/// to be finished, with its count. Once it is through, a backup made while
/// syncing is paused doesn't get that count again.
#[test]
fn a_version_that_waits_keeps_its_count() {
    let (_one, tmp, _runner) = bench();
    for (n, way) in [Way::Plugin { wrapper: true }, Way::File].into_iter().enumerate() {
        let said = format!("{way:?}");
        let (d, hands) = about_to_hand_over(tmp.path(), &format!("W-{n}"), Before::PlayedOn, way);
        d.store.fail(nth(1, |r| r.contains(".pin.json")), Failure::Away);
        assert!(hand_over(&d.ctx(), &hands, way).is_err(), "{said}");
        assert_eq!(queued().len(), 1, "{said}");
        assert_eq!(sync::flush_pending(d.ctx().cloud().unwrap(), KEY).unwrap(), 1, "{said}");
        counted_once(&d, &said);
    }
}

/// A version that went up, after which this device couldn't write down that
/// it is at it: the count it was given isn't given again.
#[test]
fn a_version_that_went_up_keeps_its_count() {
    let (_one, tmp, _runner) = bench();
    let (d, _) = about_to_hand_over(tmp.path(), "K", Before::PlayedOn, Way::File);
    let (ctx, game) = (d.ctx(), d.entry());
    let (file, aside) = (paths::state_file(), paths::state_file().with_extension("aside"));
    let (f, a) = (file.clone(), aside.clone());
    // The last request: from then on the state can't be written.
    d.store.during(nth(1, |r| r.contains(".pin.json")), move || {
        fs::rename(&f, &a).unwrap();
        fs::create_dir(&f).unwrap();
    });
    let done = sync::backup_while(&ctx, &game, "kept", &|| Ok(()));
    fs::remove_dir(&file).unwrap();
    fs::rename(&aside, &file).unwrap();
    assert!(done.is_err());
    assert_eq!(d.versions().len(), 2);
    counted_once(&d, "state not written");
}

/// A game handed over with the wrapper is taken out of the library while a
/// version that waits for the cloud can't be read: nothing changes, Steam's
/// launch options neither. Given back first, they would leave the game in
/// the library without the wrapper: started from Steam, it would no longer
/// be synced before it runs, and nothing would sync it in the background
/// either (it has the wrapper, as far as Ludonimbus knows). Once the file
/// can be read, the game goes as ever.
#[test]
fn the_wrapper_stays_until_the_game_is_removed() {
    let (_one, tmp, _runner) = bench();
    let (d, hands) = about_to_hand_over(tmp.path(), "R", Before::New, Way::File);
    hand_over(&d.ctx(), &hands, Way::File).unwrap();
    pause::pause().unwrap();
    d.steam.save("slot1.sav", "played");
    let out = d.sync_as(Trigger::AutoExit);
    pause::resume().unwrap();
    assert!(matches!(out, Outcome::Queued { .. }), "{out:?}");
    let waiting = queued();
    let as_it_is = || (d.steam.local(), serde_json::to_value(d.entry()).unwrap(), serde_json::to_value(state::game(KEY)).unwrap());
    let before = as_it_is();
    assert_eq!(steamcloud::wrapper_word(&d.cfg(), &d.entry()), "ok");
    let held = Unreadable::now(paths::pending_dir().join(KEY).join(format!("{}.json", waiting[0])));
    let err = games::remove(KEY).unwrap_err();
    drop(held);
    assert!(format!("{err:#}").contains("can't be read"), "{err:#}");
    assert!(as_it_is() == before, "Steam's file, the game or its state changed: {err:#}");
    assert_eq!(steamcloud::wrapper_word(&d.cfg(), &d.entry()), "ok");
    assert_eq!(queued(), waiting);
    let counted = state::game(KEY).counter;
    games::remove(KEY).unwrap();
    assert!(d.cfg().game(KEY).is_none());
    assert_eq!(d.steam.launch_options().as_deref(), Some(USER_OPTIONS));
    assert_eq!(state::game(KEY).counter, counted);
}

/// The game is taken out of the library while it is handed over in Steam's
/// file and its saves go up (the hand-over has the game then): the removal
/// waits for the game and goes by its settings as they are once it has it.
/// Either the hand-over is done by then, and the removal gives the launch
/// options back, or the removal went first and the hand-over sees that.
/// Going by the settings read before it waited, it left the wrapper in the
/// launch options of a game no longer in the library: started from Steam,
/// the wrapper can't find it. Through the plugin the removal gives them back
/// through the account's plugin, which [`FakeHands`] isn't.
#[test]
fn removed_while_the_hand_over_keeps_the_saves() {
    let (_one, tmp, _runner) = bench();
    for round in 0..3 {
        let (d, hands) = about_to_hand_over(tmp.path(), &format!("O{round}"), Before::PlayedOn, Way::File);
        let removing: Arc<Mutex<Option<std::thread::JoinHandle<Result<()>>>>> = Default::default();
        let r = removing.clone();
        d.store.during_upload(move || {
            let waited = waits_for_the_game();
            *r.lock().unwrap() = Some(std::thread::spawn(|| games::remove(KEY).map(|_| ())));
            until("the removal waits for the game", || waits_for_the_game() > waited);
        });
        let handed = hand_over(&d.ctx(), &hands, Way::File);
        let removing = removing.lock().unwrap().take().expect("the saves went up");
        let removed = removing.join().unwrap();
        let said = format!("round {round}: hand-over {:?}, removal {removed:?}", handed.as_ref().map(|e| &e.store));
        assert!(removed.is_ok(), "{said}");
        assert!(handed.is_ok() || handed.as_ref().is_err_and(|e| e.is::<steamcloud::ChangedMeanwhile>()), "{said}");
        assert!(d.cfg().game(KEY).is_none(), "{said}");
        assert_eq!(d.steam.launch_options().as_deref(), Some(USER_OPTIONS), "{said}");
    }
}

/// The game is taken out of the library while the hand-over through the
/// plugin changes Steam: the removal waits for the hand-over, which has the
/// game from once the saves are kept until its entry is written. Not
/// waiting, a removal can read the settings before the entry is written and
/// take the game out after, leaving what the hand-over set in Steam
/// ([`removed_while_the_hand_over_keeps_the_saves`]). What the removal
/// gives back then goes through the account's plugin, which [`FakeHands`]
/// isn't.
#[test]
fn removed_while_the_hand_over_changes_steam() {
    static REMOVING: Mutex<Option<std::thread::JoinHandle<Result<()>>>> = Mutex::new(None);
    static WAITED: Mutex<Option<bool>> = Mutex::new(None);
    let (_one, tmp, _runner) = bench();
    let way = Way::Plugin { wrapper: true };
    let (d, mut hands) = about_to_hand_over(tmp.path(), "C", Before::PlayedOn, way);
    hands.meanwhile = Mutex::new(Some(("cloud false", || {
        let waited = waits_for_the_game();
        *REMOVING.lock().unwrap() = Some(std::thread::spawn(|| games::remove(KEY).map(|_| ())));
        let done = || REMOVING.lock().unwrap().as_ref().is_some_and(|r| r.is_finished());
        until("the removal waits for the game, or is done", || waits_for_the_game() > waited || done());
        *WAITED.lock().unwrap() = Some(config::load().unwrap().game(KEY).is_some());
    })));
    let handed = hand_over(&d.ctx(), &hands, way);
    let removed = REMOVING.lock().unwrap().take().expect("Steam Cloud was turned off").join().unwrap();
    assert_eq!(WAITED.lock().unwrap().take(), Some(true), "the removal waits for the hand-over");
    let entry = handed.unwrap();
    assert!(entry.store.is_some_and(|s| s.wrapper && s.mode == StoreMode::Managed));
    let wrapped = format!("options {}", steam::wrapper_options(&paths::runner_exe(), KEY, USER_OPTIONS));
    assert_eq!(hands.calls(), ["read", "cloud false", wrapped.as_str()]);
    removed.unwrap();
    assert!(d.cfg().game(KEY).is_none());
}

/// Steam's launch options can't be given back when the game is taken out of
/// the library (here Steam's file can't be read; with Steam running,
/// `STEAM_RUNNING:` stops it at the same step): an error, and the game, what
/// this device synced and what waits are as they were. Forgetting where the
/// game synced to first, the game would stay in the library having synced
/// nothing.
#[test]
fn removed_while_steams_file_cant_be_changed() {
    let (_one, tmp, _runner) = bench();
    let (d, hands) = about_to_hand_over(tmp.path(), "F", Before::PlayedOn, Way::File);
    hand_over(&d.ctx(), &hands, Way::File).unwrap();
    pause::pause().unwrap();
    d.steam.save("slot1.sav", "played");
    let out = d.sync_as(Trigger::AutoExit);
    pause::resume().unwrap();
    assert!(matches!(out, Outcome::Queued { .. }), "{out:?}");
    let as_it_is = || (serde_json::to_value(d.entry()).unwrap(), serde_json::to_value(state::game(KEY)).unwrap(), queued());
    let before = as_it_is();
    let file = steam::localconfig_path(&d.steam.root, ACCOUNT);
    let aside = file.with_extension("aside");
    fs::rename(&file, &aside).unwrap();
    fs::create_dir(&file).unwrap();
    let err = games::remove(KEY).unwrap_err();
    fs::remove_dir(&file).unwrap();
    fs::rename(&aside, &file).unwrap();
    assert!(as_it_is() == before, "changed although Steam's launch options weren't given back: {err:#}");
    games::remove(KEY).unwrap();
    assert!(d.cfg().game(KEY).is_none());
    assert_eq!(d.steam.launch_options().as_deref(), Some(USER_OPTIONS));
}

/// The game is taken out of the library as it is handed over through a
/// plugin that can't set launch options, which turns Steam Cloud off and
/// leaves the rest to Steam's file: the switch is turned off with the game
/// held, so the hand-over waits for the removal, sees it, and leaves Steam
/// as it was. Turned off before, the hand-over then found the game being
/// synced and stopped there, with Steam Cloud off for a game that is gone
/// from the library.
#[test]
fn removed_as_an_older_plugin_turns_steam_cloud_off() {
    static REMOVING: Mutex<Option<std::thread::JoinHandle<Result<()>>>> = Mutex::new(None);
    let (_one, tmp, _runner) = bench();
    let (d, _) = about_to_hand_over(tmp.path(), "L", Before::PlayedOn, Way::File);
    // Once Steam was asked how things are, the removal has the game: it has
    // forgotten where the game synced to, and waits to take it out of the
    // settings.
    let read = || {
        *REMOVING.lock().unwrap() = Some(std::thread::spawn(|| games::remove(KEY).map(|_| ())));
        until("the removal has the game", || state::game(KEY).last_synced_id.is_none());
    };
    let hands = Arc::new(FakeHands { meanwhile: Mutex::new(Some(("read", read as fn()))), ..FakeHands::new(false) });
    let settings = FileLock::acquire(&paths::config_file().with_file_name("config.lock"), Duration::from_secs(5)).unwrap();
    let waited = waits_for_the_game();
    let (ctx, through) = (d.ctx(), Shared(hands.clone()));
    let handing = std::thread::spawn(move || steamcloud::take_over_through(&ctx, KEY, true, &through));
    until("the hand-over waits for the removal, or has stopped", || handing.is_finished() || waits_for_the_game() > waited);
    drop(settings);
    let handed = handing.join().unwrap();
    REMOVING.lock().unwrap().take().expect("Steam was asked").join().unwrap().unwrap();
    assert!(d.cfg().game(KEY).is_none());
    let err = handed.unwrap_err();
    assert!(err.downcast_ref::<steamcloud::ChangedMeanwhile>().is_some_and(|c| !c.cloud_off), "{err:#}");
    assert_eq!(hands.calls(), ["read"], "{err:#}");
    assert!(hands.now().app_enabled);
    assert_eq!(d.steam.launch_options().as_deref(), Some(USER_OPTIONS));
}

/// Steam Cloud was turned off through a plugin for a hand-over that then
/// goes no further for something else than that Steam has to be closed
/// first: the plugin can't set launch options and leaves them to Steam's
/// file, and the wrapper program is gone; or Steam doesn't take the launch
/// options. Steam Cloud goes on again. When Steam doesn't take that either,
/// the error says that the switch is still off, and where to turn it on.
/// Left off without a word, nothing would keep the saves.
#[test]
fn steam_cloud_goes_on_again_when_the_hand_over_stops() {
    let (_one, tmp, runner) = bench();
    let (d, _) = about_to_hand_over(tmp.path(), "N", Before::PlayedOn, Way::File);
    let as_it_is = || (serde_json::to_value(d.entry()).unwrap(), d.steam.local());
    let before = as_it_is();
    std::env::set_var("LUDONIMBUS_RUNNER", tmp.path().join("gone").join("ludonimbus-run.exe"));
    let old = FakeHands::new(false);
    let err = format!("{:#}", steamcloud::take_over_through(&d.ctx(), KEY, true, &old).unwrap_err());
    assert!(err.contains("wrapper") && !err.contains("Steam Cloud"), "{err}");
    assert_eq!(old.calls(), ["read", "cloud false", "cloud true"]);
    assert!(old.now().app_enabled);
    assert!(as_it_is() == before, "Steam Cloud is on again: nothing to note");
    // The plugin is gone once it has turned the switch off: that is noted,
    // and the game is still backup only.
    let gone = FakeHands { meanwhile: Mutex::new(Some(("cloud false", || {}))), then_gone: true, ..FakeHands::new(false) };
    let err = format!("{:#}", steamcloud::take_over_through(&d.ctx(), KEY, true, &gone).unwrap_err());
    assert!(err.contains("Steam Cloud couldn't be turned on again") && err.contains("wrapper"), "{err}");
    assert_eq!(gone.calls(), ["read", "cloud false"]);
    let link = d.entry().store.unwrap();
    assert!(link.cloud_turned_off && link.mode == StoreMode::Backup, "{link:?}");
    std::env::set_var("LUDONIMBUS_RUNNER", &runner);
    // A plugin that sets launch options: Steam doesn't take them, and the
    // plugin is gone after that.
    let refused = FakeHands { options_fail: true, meanwhile: Mutex::new(Some(("options", || {}))), then_gone: true, ..FakeHands::new(true) };
    let err = format!("{:#}", steamcloud::take_over_through(&d.ctx(), KEY, true, &refused).unwrap_err());
    assert!(err.contains("Steam Cloud couldn't be turned on again") && err.contains("didn't take them"), "{err}");
    let wrapped = format!("options {}", steam::wrapper_options(&runner, KEY, USER_OPTIONS));
    assert_eq!(refused.calls(), ["read", "cloud false", wrapped.as_str()]);
    // Steam's file and the game as they were, but for that note (and when
    // Steam said the switch was off).
    let (entry, local) = as_it_is();
    assert_eq!(local, before.1, "Steam's file changed");
    let mut noted = before.0.clone();
    noted["store"]["cloudTurnedOff"] = true.into();
    assert!(entry["store"]["cloudTurnedOffAt"].is_string(), "{entry}");
    noted["store"]["cloudTurnedOffAt"] = entry["store"]["cloudTurnedOffAt"].clone();
    assert_eq!(entry, noted);
}

/// The same when the game is called like a code that leaves Steam Cloud off
/// until Steam is closed (`STEAM_RUNNING`), and changed meanwhile; or the
/// wrapper program is missing in a folder called so. Only the code in front
/// of an error counts, never a name or a path in its words.
#[test]
fn steam_cloud_goes_on_again_for_a_game_called_like_a_code() {
    let (_one, tmp, runner) = bench();
    for (n, name) in ["Hollow Knight", "STEAM_RUNNING", "STEAM_CLOUD_ON"].into_iter().enumerate() {
        let (d, _) = about_to_hand_over(tmp.path(), &format!("C{n}"), Before::PlayedOn, Way::File);
        games::update_game(KEY, |g| {
            g.name = name.to_string();
            Ok(())
        })
        .unwrap();
        // The user turns its backup off while Steam turns Steam Cloud off.
        let hands = FakeHands { meanwhile: Mutex::new(Some(("cloud false", backup_off))), ..FakeHands::new(false) };
        let err = steamcloud::take_over_through(&d.ctx(), KEY, true, &hands).unwrap_err();
        assert!(err.downcast_ref::<steamcloud::ChangedMeanwhile>().is_some_and(|c| !c.cloud_off), "{name}: {err:#}");
        assert_eq!(hands.calls(), ["read", "cloud false", "cloud true"], "{name}");
        assert!(hands.now().app_enabled, "{name}");

        let (d, _) = about_to_hand_over(tmp.path(), &format!("W{n}"), Before::PlayedOn, Way::File);
        std::env::set_var("LUDONIMBUS_RUNNER", tmp.path().join(name).join("ludonimbus-run.exe"));
        let hands = FakeHands::new(false);
        let err = format!("{:#}", steamcloud::take_over_through(&d.ctx(), KEY, true, &hands).unwrap_err());
        std::env::set_var("LUDONIMBUS_RUNNER", &runner);
        assert!(err.contains("wrapper") && err.contains(name) && !err.contains("Steam Cloud"), "{err}");
        assert_eq!(hands.calls(), ["read", "cloud false", "cloud true"], "{name}");
        assert!(hands.now().app_enabled, "{name}");
    }
}

/// How a plugin's turn of Steam Cloud goes, for the tests below.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Turning {
    /// Steam doesn't take it: the switch reads as before after.
    NotTaken,
    /// The plugin fails before Steam turns it.
    Failed,
    /// Steam turns it, and the plugin's answer is lost.
    AnswerLost,
    /// The plugin fails, and nothing can be read from it after that.
    Gone,
}

/// The fake plugin's hands, but for that turn: the one `to` on or off.
struct Turns {
    hands: Arc<FakeHands>,
    how: Turning,
    to: bool,
    gone: std::sync::atomic::AtomicBool,
}

impl SteamHands for Turns {
    fn sets_launch_options(&self) -> bool {
        self.hands.sets_launch_options()
    }
    fn read(&self, a: &str, i: u32) -> Result<AppReport> {
        if self.gone.load(std::sync::atomic::Ordering::SeqCst) {
            anyhow::bail!("the plugin is gone");
        }
        self.hands.read(a, i)
    }
    fn set_cloud(&self, a: &str, i: u32, on: bool) -> Result<AppReport> {
        if on != self.to {
            return self.hands.set_cloud(a, i, on);
        }
        match self.how {
            Turning::NotTaken => self.hands.read(a, i),
            Turning::Failed => anyhow::bail!("the plugin didn't answer"),
            Turning::AnswerLost => {
                self.hands.set_cloud(a, i, on)?;
                anyhow::bail!("the plugin didn't answer")
            }
            Turning::Gone => {
                self.gone.store(true, std::sync::atomic::Ordering::SeqCst);
                anyhow::bail!("the plugin is gone")
            }
        }
    }
    fn set_launch_options(&self, a: &str, i: u32, o: &str) -> Result<AppReport> {
        self.hands.set_launch_options(a, i, o)
    }
}

/// A hand-over through a plugin that didn't get Steam Cloud off notes
/// nothing: Steam didn't take the turn (the switch reads on after), or the
/// plugin failed before Steam turned it. Should the user turn the switch
/// off in Steam later, for the game that is still backup only, that is
/// theirs: the window doesn't say that the hand-over stopped halfway, and a
/// removal leaves the switch alone. Noted all the same when Steam turned it
/// off and the plugin's answer was lost (the window says so, and a removal
/// turns it on again), or when nothing can be read once the plugin failed:
/// the window says that it can't be told (Steam's files are from before),
/// and a removal reads the switch first then, and leaves it on.
#[test]
fn steam_cloud_that_wasnt_turned_off_isnt_noted() {
    let (_one, tmp, _runner) = bench();
    let way = Way::Plugin { wrapper: true };
    for how in [Turning::NotTaken, Turning::Failed, Turning::AnswerLost, Turning::Gone] {
        let (d, hands) = about_to_hand_over(tmp.path(), &format!("{how:?}"), Before::PlayedOn, way);
        let hands = Arc::new(hands);
        let turns = Turns { hands: hands.clone(), how, to: false, gone: Default::default() };
        steamcloud::take_over_through(&d.ctx(), KEY, true, &turns).unwrap_err();
        let link = d.entry().store.unwrap();
        let off = how == Turning::AnswerLost;
        assert_eq!((link.mode, hands.now().app_enabled), (StoreMode::Backup, !off), "{how:?}");
        assert_eq!(link.cloud_turned_off, matches!(how, Turning::AnswerLost | Turning::Gone), "{how:?}");
        if how != Turning::Gone {
            // Off from now on, and Steam's file says so: the user turned it
            // off in Steam, unless Steam did for the hand-over.
            hands.now.lock().unwrap().app_enabled = false;
            d.steam.set_shared(GAME_OFF);
        }
        let said = said_of(&d, KEY);
        hands.calls();
        let back = games::remove_with(KEY, &removal_hands(Some(&hands))).unwrap();
        let calls = hands.calls();
        match how {
            Turning::NotTaken | Turning::Failed => {
                assert_eq!((said, back, calls.len()), ((Syncs::Off, None, Leaving::StaysOff), CloudBack::AsItWas, 0), "{how:?}");
                assert!(!hands.now().app_enabled, "{how:?}");
            }
            Turning::AnswerLost => {
                assert_eq!((said, back), ((Syncs::Halfway, None, Leaving::TurnOn), CloudBack::On));
                assert_eq!(calls, ["read", "cloud true"]);
                assert!(hands.now().app_enabled);
            }
            Turning::Gone => {
                assert_eq!((said, back), ((Syncs::Halfway, Some(Unsure::NotWritten), Leaving::Look), CloudBack::AsItWas));
                assert_eq!(calls, ["read"]);
                assert!(hands.now().app_enabled);
            }
        }
    }
}

/// Steam writes its files as the plugin's turn begins, before the switch
/// is off: they say on. The hand-over then stops (Steam doesn't take the
/// launch options, and the plugin is gone), Steam Cloud off and noted, the
/// game backup only. Those files are from before the switch read off, so
/// they can't tell: the window says so, and a removal without the plugin
/// says to look in Steam. Going by when the switch was to be turned, they would count, and
/// the switch would be left off without a word.
#[test]
fn steams_files_written_during_the_turn_cant_tell() {
    let (_one, tmp, _runner) = bench();
    let (d, _) = about_to_hand_over(tmp.path(), "D", Before::PlayedOn, Way::Plugin { wrapper: true });
    fn steam_writes_its_files() {
        let root = config::load().unwrap().steam.root.unwrap();
        FakeSteam { root }.set_shared("");
    }
    let hands = FakeHands { options_fail: true, meanwhile: Mutex::new(Some(("cloud false", steam_writes_its_files))), then_gone: true, ..FakeHands::new(true) };
    let err = format!("{:#}", steamcloud::take_over_through(&d.ctx(), KEY, true, &hands).unwrap_err());
    assert!(err.contains("Steam Cloud couldn't be turned on again"), "{err}");
    assert!(!hands.now().app_enabled);
    let link = d.entry().store.unwrap();
    assert!(link.mode == StoreMode::Backup && link.cloud_turned_off, "{link:?}");
    assert_eq!(said_of(&d, KEY), (Syncs::Halfway, Some(Unsure::NotWritten), Leaving::Look));
    assert_eq!(games::remove_with(KEY, &removal_hands(None)).unwrap(), CloudBack::Off);
}

/// Steam's files say that the switch is off, and Steam wrote them since the
/// plugin turned it, but just now they can't be read: Steam holds the file
/// open as it writes it, or it is written halfway (the game's switch isn't
/// in it yet). With no plugin to say how the switch is, that can't be told,
/// as with files from before the turn: whatever syncs the game, it stays
/// managed, Steam Cloud off for its sake still noted, and when that was
/// said; a removal turns Steam Cloud on again through the plugin, or says
/// to look in Steam. Taken for on, as a file that says nothing is off, the
/// game would go back to backup only and the note with it, and Steam Cloud
/// would be left off without a word. The same for a game taken over with
/// Steam closed (Steam's files said off; no time noted), and for one an
/// older version took over (`old`: nothing noted, as every game of a user
/// who updates), whichever way.
#[test]
fn steams_files_that_cant_be_read_cant_tell() {
    let (_one, tmp, _runner) = bench();
    let plugin = Way::Plugin { wrapper: true };
    for (name, way, old, held, plugin_at_removal) in [
        ("H", plugin, false, true, true),
        ("HN", plugin, false, true, false),
        ("C", plugin, false, false, true),
        ("CN", plugin, false, false, false),
        ("F", Way::File, false, true, false),
        ("OH", plugin, true, true, true),
        ("OCN", plugin, true, false, false),
        ("OFH", Way::File, true, true, false),
        ("OFC", Way::File, true, false, false),
    ] {
        let (d, hands) = about_to_hand_over(tmp.path(), name, Before::PlayedOn, way);
        hand_over(&d.ctx(), &hands, way).unwrap();
        let hands = Arc::new(hands);
        if way == plugin {
            // Steam has written its files since: the switch is off.
            d.steam.set_shared(GAME_OFF);
        }
        if old {
            // As an older version wrote the entry.
            games::update_game(KEY, |g| {
                if let Some(s) = g.store.as_mut() {
                    (s.cloud_turned_off, s.cloud_turned_off_at) = (false, None);
                }
                Ok(())
            })
            .unwrap();
        }
        assert_eq!(steamcloud::recheck(&d.entry()).stands, Recheck::Off, "{name}");
        let taken = serde_json::to_value(d.entry()).unwrap();
        assert_eq!(taken["store"]["cloudTurnedOff"].as_bool(), (!old).then_some(true), "{name}: {taken}");
        assert_eq!(taken["store"]["mode"], "managed", "{name}: {taken}");
        let shared = steam::sharedconfig_path(&d.steam.root, ACCOUNT);
        let cant_tell = || {
            assert_eq!(steamcloud::recheck(&d.entry()).stands, Recheck::CantTell(Unsure::CantRead), "{name}");
            for trigger in [Trigger::Passive, Trigger::AutoExit, Trigger::SyncNow] {
                let out = d.sync_as(trigger);
                assert_eq!(serde_json::to_value(d.entry()).unwrap(), taken, "{name}: {trigger:?}: {out:?}");
            }
            assert_eq!(said_of(&d, KEY), (Syncs::UploadsOnly, Some(Unsure::CantRead), Leaving::Look), "{name}");
            (!plugin_at_removal).then(|| games::remove_with(KEY, &removal_hands(None)).unwrap())
        };
        let removed = if held {
            // As Steam may hold it while it writes it.
            let _held = Unreadable::now(shared.clone());
            cant_tell()
        } else {
            // Written halfway, up to the switch that is off (the game's, or
            // the account's in a take-over with Steam closed).
            let whole = fs::read_to_string(&shared).unwrap();
            fs::write(&shared, &whole[..whole.find("\"CloudEnabled\"").unwrap()]).unwrap();
            cant_tell()
        };
        let back = removed.unwrap_or_else(|| {
            hands.calls();
            let back = games::remove_with(KEY, &removal_hands(Some(&hands))).unwrap();
            assert_eq!(hands.calls(), ["read", "cloud true"], "{name}");
            back
        });
        assert_eq!(back, if plugin_at_removal { CloudBack::On } else { CloudBack::Off }, "{name}");
    }
}

/// While it can't be told whether Steam Cloud is still off (Steam's files
/// are from before the plugin turned it, and the plugin says nothing since),
/// saves missing here are left missing, also by the syncs that write them
/// back for a managed game: 「立即同步」, and the one before a launch, which
/// does nothing then. One place the game keeps saves in is gone here (a drive
/// that isn't there, or Steam took the folder away); 「立即同步」 says that they
/// are missing, and nothing is written into the saves. Once Steam has written
/// its files since and they say off, the game is managed as before, and they
/// come back.
#[test]
fn saves_missing_here_stay_missing_while_it_cant_tell() {
    let (_one, tmp, _runner) = bench();
    let way = Way::Plugin { wrapper: true };
    for (name, trigger) in [("MN", Trigger::SyncNow), ("MP", Trigger::PreLaunch)] {
        let (d, hands) = about_to_hand_over(tmp.path(), name, Before::PlayedOn, way);
        d.steam.set_shared("");
        d.steam.shared_written(Duration::from_secs(60));
        hand_over(&d.ctx(), &hands, way).unwrap();
        // A second place the game keeps saves in, uploaded with the rest.
        config::update(|c| {
            c.game_mut(KEY).unwrap().saves.push(format!("{{steamuser}}/{APPID}/extra/**"));
            Ok(())
        })
        .unwrap();
        let extra = d.steam.userdata().join(APPID.to_string()).join("extra");
        write(&extra.join("e.sav"), "e2");
        let up = d.sync();
        assert!(matches!(up, Outcome::Uploaded { .. }), "{name}: {up:?}");
        let cant_tell = Recheck::CantTell(Unsure::NotWritten);
        assert_eq!(steamcloud::recheck(&d.entry()).stands, cant_tell, "{name}");

        fs::remove_dir_all(&extra).unwrap();
        match trigger {
            Trigger::PreLaunch => assert_eq!(d.before_launch(KEY).unwrap_err(), cant_tell, "{name}"),
            _ => {
                let out = d.sync_as(trigger);
                assert!(matches!(out, Outcome::Skipped { why: Skip::SavesMissing, .. }), "{name}: {out:?}");
            }
        }
        assert!(!extra.exists(), "{name}: written back while it can't be told");
        assert_eq!(d.mode(), StoreMode::Managed, "{name}");

        // Steam has written its files since: the switch is off.
        d.steam.set_shared(GAME_OFF);
        let out = d.sync_as(trigger);
        assert_eq!(fs::read_to_string(extra.join("e.sav")).ok().as_deref(), Some("e2"), "{name}: {out:?}");
    }
}

/// Steam's hands for the removal: `hands`, or none.
fn removal_hands(hands: Option<&Arc<FakeHands>>) -> impl Fn(&str) -> Option<Box<dyn SteamHands>> {
    let hands = hands.cloned();
    move |_| hands.clone().map(|h| Box::new(Shared(h)) as Box<dyn SteamHands>)
}

/// Given back to Steam Cloud through a plugin that doesn't get the switch
/// on (Steam doesn't take the turn, the plugin fails before Steam turns it,
/// or the plugin is gone after it failed): nothing changes, and the error
/// says where to turn it on. The game is still synced by Ludonimbus, through
/// the wrapper as before, and Steam Cloud is still off for its sake; the
/// window stops there, and stopping its syncing stays refused. Given back
/// anyway, the window would go on to 「不备份」 and nobody would sync it.
/// When Steam turned it on and only the answer was lost, a read says so and
/// the game is given back. Turned on in Steam by the user, trying again
/// gives it back.
#[test]
fn given_back_through_a_plugin_only_once_steam_cloud_reads_on() {
    let (_one, tmp, runner) = bench();
    let way = Way::Plugin { wrapper: true };
    let wrapped = steam::wrapper_options(&runner, KEY, USER_OPTIONS);
    for how in [Turning::NotTaken, Turning::Failed, Turning::Gone, Turning::AnswerLost] {
        let (d, hands) = about_to_hand_over(tmp.path(), &format!("B{how:?}"), Before::PlayedOn, way);
        hand_over(&d.ctx(), &hands, way).unwrap();
        let hands = Arc::new(hands);
        hands.calls();
        let before = serde_json::to_value(d.entry()).unwrap();
        let turns = Turns { hands: hands.clone(), how, to: true, gone: Default::default() };
        let back = steamcloud::hand_back_through(&d.ctx(), KEY, &turns);
        let calls = hands.calls();
        if how == Turning::AnswerLost {
            let link = back.unwrap().store.unwrap();
            assert_eq!((link.mode, link.wrapper, link.cloud_turned_off, link.cloud_turned_off_at), (StoreMode::Backup, false, false, None));
            assert_eq!(calls, ["cloud true".to_string(), "read".into(), "read".into(), format!("options {USER_OPTIONS}")]);
            assert!(hands.now().app_enabled && hands.now().launch_options.as_deref() == Some(USER_OPTIONS));
            continue;
        }
        let err = format!("{:#}", back.unwrap_err());
        assert!(err.contains("Steam didn't turn Steam Cloud on") && err.contains("nothing was changed") && err.contains("Properties"), "{how:?}: {err}");
        assert_eq!(serde_json::to_value(d.entry()).unwrap(), before, "{how:?}");
        assert_eq!(steamcloud::state(&d.entry()), State::Managed);
        assert!(!hands.now().app_enabled, "{how:?}");
        assert_eq!(hands.now().launch_options.as_deref(), Some(wrapped.as_str()), "{how:?}: {calls:?}");
        assert!(steamcloud::may_stop_syncing(&d.cfg(), &d.entry()).is_err(), "{how:?}");
        // Turned on in Steam by the user, and tried again.
        hands.now.lock().unwrap().app_enabled = true;
        let link = steamcloud::hand_back_through(&d.ctx(), KEY, &*hands).unwrap().store.unwrap();
        assert_eq!((link.mode, link.wrapper, link.cloud_turned_off), (StoreMode::Backup, false, false), "{how:?}");
        assert_eq!(hands.now().launch_options.as_deref(), Some(USER_OPTIONS), "{how:?}");
    }
}

/// When Steam says the game has no Steam Cloud (`bCloudAvailable` false),
/// there is no switch to turn on: given back through a plugin, it goes
/// through whether Steam leaves the switch as it is or the plugin fails at
/// it. Backup only, the launch options the user's own, nothing noted. Taken
/// for a switch that didn't go on, such a game could never be given back.
#[test]
fn given_back_through_a_plugin_without_steam_cloud_to_turn_on() {
    let (_one, tmp, _runner) = bench();
    let way = Way::Plugin { wrapper: true };
    for how in [Turning::NotTaken, Turning::Failed] {
        let (d, hands) = about_to_hand_over(tmp.path(), &format!("V{how:?}"), Before::PlayedOn, way);
        hand_over(&d.ctx(), &hands, way).unwrap();
        let hands = Arc::new(hands);
        hands.now.lock().unwrap().available = false;
        let turns = Turns { hands: hands.clone(), how, to: true, gone: Default::default() };
        let link = steamcloud::hand_back_through(&d.ctx(), KEY, &turns).unwrap().store.unwrap();
        assert_eq!((link.mode, link.wrapper, link.cloud_turned_off, link.cloud_turned_off_at), (StoreMode::Backup, false, false, None), "{how:?}");
        assert_eq!(hands.now().launch_options.as_deref(), Some(USER_OPTIONS), "{how:?}");
        steamcloud::may_stop_syncing(&d.cfg(), &d.entry()).unwrap();
    }
}

/// A plugin turned Steam Cloud off for the hand-over (or said it was off
/// already), and says nothing since: it is gone while Steam runs on, or
/// Steam crashed. Steam's files are from before, and say the switch is on;
/// Steam writes them when it quits. They can't tell: the game stays managed,
/// Steam Cloud off for its sake noted, and meanwhile nothing is written into
/// the saves by itself. A newer version isn't pulled, not even before a
/// launch, nor in the background for a game without the wrapper, and saves
/// played on meanwhile are a conflict for the user, not settled as Steam
/// Cloud's. The window says that it can't be told and that saves are only
/// uploaded, and a removal turns Steam Cloud on again through the plugin, or
/// says to look in Steam. Taken back to backup only by these files, with the note gone, a
/// removal would leave it off without a word, and the saves here would go
/// over the other device's. Files Steam wrote since count as ever.
#[test]
fn steams_files_from_before_the_turn_cant_tell() {
    let (_one, tmp, _runner) = bench();
    for (name, wrapper, off_already, plugin_at_removal) in [("T", true, false, true), ("A", true, true, false), ("N", false, false, false)] {
        let way = Way::Plugin { wrapper };
        let (d, hands) = about_to_hand_over(tmp.path(), name, Before::PlayedOn, way);
        // As Steam wrote its files a while before: on.
        d.steam.set_shared("");
        d.steam.shared_written(Duration::from_secs(60));
        hands.now.lock().unwrap().app_enabled = !off_already;
        hand_over(&d.ctx(), &hands, way).unwrap();
        let hands = Arc::new(hands);
        let link = d.entry().store.unwrap();
        assert!(link.cloud_turned_off && link.cloud_turned_off_at.is_some(), "{name}: {link:?}");
        let taken = serde_json::to_value(d.entry()).unwrap();
        let u = Device::new(tmp.path(), &d.store, &format!("U{name}"));
        u.add();
        u.steam.save("slot1.sav", "u1");
        let from_u = uploaded(u.sync());

        let cant_tell = Recheck::CantTell(Unsure::NotWritten);
        assert_eq!(steamcloud::recheck(&d.entry()).stands, cant_tell, "{name}");
        if wrapper {
            assert_eq!(d.before_launch(KEY).unwrap_err(), cant_tell, "{name}");
            assert!(matches!(d.sync_as(Trigger::SyncNow), Outcome::Skipped { why: Skip::SteamCloudUnsure, ref cloud } if cloud.id == from_u), "{name}");
        } else {
            assert!(matches!(steamcloud::poll(&d.ctx(), &d.entry()).unwrap(), Polled::Nothing), "{name}");
        }
        assert_eq!(d.steam.read_save("slot1.sav").as_deref(), Some("now"), "{name}");
        d.steam.save("slot1.sav", "d2");
        assert!(matches!(d.sync(), Outcome::Conflict { ref cloud, .. } if cloud.id == from_u), "{name}");
        assert_eq!(d.steam.read_save("slot1.sav").as_deref(), Some("d2"), "{name}");
        assert_eq!(head(&d).id, from_u, "{name}: the other device's saves are still the newest");
        assert_eq!(serde_json::to_value(d.entry()).unwrap(), taken, "{name}: nothing written down");
        assert_eq!(said_of(&d, KEY), (Syncs::UploadsOnly, Some(Unsure::NotWritten), Leaving::Look), "{name}");

        hands.calls();
        let back = games::remove_with(KEY, &removal_hands(plugin_at_removal.then_some(&hands))).unwrap();
        if plugin_at_removal {
            assert_eq!((back, hands.calls()), (CloudBack::On, vec!["read".to_string(), "cloud true".into()]), "{name}");
        } else {
            assert_eq!(back, CloudBack::Off, "{name}");
        }
    }

    // Steam's files from before say that Steam Cloud is off for the whole
    // account (the user's switch), and nothing said otherwise since: Steam
    // Cloud is off for the game either way, and Ludonimbus syncs it. A
    // removal says that it is off for every game, and to turn on the game's
    // own switch too: that stays off once the user turns the account's on.
    let way = Way::Plugin { wrapper: false };
    let (d, hands) = about_to_hand_over(tmp.path(), "G", Before::PlayedOn, way);
    d.steam.set_shared(ALL_OFF);
    d.steam.shared_written(Duration::from_secs(60));
    hand_over(&d.ctx(), &hands, way).unwrap();
    assert_eq!(said_of(&d, KEY), (Syncs::Ludonimbus, None, Leaving::AllOff));
    assert_eq!(games::remove_with(KEY, &removal_hands(None)).unwrap(), CloudBack::AllOff);

    // Steam has written its files since: they count. Off, the game stays
    // managed; on (the user turned it on), it is backup only, nothing to
    // give back.
    let way = Way::Plugin { wrapper: true };
    let (d, hands) = about_to_hand_over(tmp.path(), "W", Before::PlayedOn, way);
    d.steam.set_shared("");
    d.steam.shared_written(Duration::from_secs(60));
    hand_over(&d.ctx(), &hands, way).unwrap();
    d.steam.set_shared(GAME_OFF);
    assert_eq!(steamcloud::recheck(&d.entry()).stands, Recheck::Off);
    // Written at the very moment the time was noted: that may still be
    // from before (a file system's time lags behind the clock), so it
    // can't tell. A second later it counts.
    d.steam.set_shared("");
    let at = d.entry().store.unwrap().cloud_turned_off_at.expect("the time it was turned off");
    d.steam.shared_written_at(at.into());
    assert_eq!(steamcloud::recheck(&d.entry()).stands, Recheck::CantTell(Unsure::NotWritten));
    d.steam.shared_written_at(std::time::SystemTime::from(at) + Duration::from_secs(1));
    let link = demoted(&d.entry()).expect("Steam Cloud reads on").store.unwrap();
    assert_eq!((link.mode, link.cloud_turned_off, link.cloud_turned_off_at), (StoreMode::Backup, false, Some(at)));
    assert_eq!((d.mode(), said_of(&d, KEY).0), (StoreMode::Backup, Syncs::SteamCloud));
}

/// A plugin that can't set launch options turns Steam Cloud off, and the
/// rest goes into Steam's file, which needs Steam closed. On a real machine
/// Steam runs then (the plugin runs inside it): the hand-over stops at the
/// code `STEAM_RUNNING`, the switch stays off for what comes once Steam is
/// closed, and that is noted (the game is still backup only). Once Steam is
/// closed it is done, through the wrapper. Handing back while Steam runs
/// turns Steam Cloud on and stops at the same code; done once it is closed.
/// Steam runs as a stand-in ([`SteamRuns`]). Turned on again at the first
/// stop, the switch would read on in Steam's file once Steam is closed,
/// and the hand-over would never get done.
#[test]
fn an_older_plugin_waits_for_steam_to_close() {
    let (_one, tmp, runner) = bench();
    // On the disk: a program isn't allowed to run from memory everywhere.
    let disk = tempfile::tempdir().unwrap();
    let (d, _) = about_to_hand_over(tmp.path(), "R", Before::PlayedOn, Way::File);
    // As Steam wrote it before the switch was turned: on.
    d.steam.set_shared("");
    let Some(steam_runs) = SteamRuns::start(&d.steam.root, disk.path()) else { return };
    let old = FakeHands::new(false);
    // The user says no to closing Steam, and tries again later.
    for calls in [&["read", "cloud false"][..], &["read"]] {
        let err = steamcloud::take_over_through(&d.ctx(), KEY, true, &old).unwrap_err();
        assert_eq!(Code::of(&err), Some(Code::SteamRunning), "{err:#}");
        assert_eq!(old.calls(), calls, "{err:#}");
        assert!(!old.now().app_enabled, "Steam Cloud stays off until Steam is closed");
        let link = d.entry().store.unwrap();
        assert!(link.mode == StoreMode::Backup && link.cloud_turned_off, "{link:?}");
    }
    drop(steam_runs);
    // Steam closed has written the switch down. What the window does then.
    d.steam.set_shared(GAME_OFF);
    let link = steamcloud::take_over(&d.ctx(), KEY, true).unwrap().store.unwrap();
    assert_eq!((link.mode, link.wrapper, link.cloud_turned_off), (StoreMode::Managed, true, true));
    assert_eq!(d.steam.launch_options(), Some(steam::wrapper_options(&runner, KEY, USER_OPTIONS)));

    let Some(steam_runs) = SteamRuns::start(&d.steam.root, disk.path()) else { return };
    let err = steamcloud::hand_back_through(&d.ctx(), KEY, &old).unwrap_err();
    assert_eq!(Code::of(&err), Some(Code::SteamRunning), "{err:#}");
    assert_eq!(old.calls(), ["cloud true"]);
    assert!(old.now().app_enabled);
    assert_eq!(d.mode(), StoreMode::Managed);
    drop(steam_runs);
    d.steam.set_shared("");
    let link = steamcloud::hand_back(&d.ctx(), KEY).unwrap().store.unwrap();
    assert_eq!((link.mode, link.wrapper, link.cloud_turned_off), (StoreMode::Backup, false, false));
    assert_eq!(d.steam.launch_options().as_deref(), Some(USER_OPTIONS));
}

/// The user gives a game back to Steam Cloud while Steam's file with its
/// launch options can't be read. That is done, and they go through the wrapper
/// for now. They are given back once they can be read and Ludonimbus lets go
/// of the game for good: it leaves the library, or Ludonimbus is uninstalled.
/// Neither is done before: without the launcher or the game's entry, Steam
/// couldn't start it any more.
#[test]
fn launch_options_that_cant_be_read_are_given_back_later() {
    let (_one, tmp, runner) = bench();
    // Through a plugin that sets launch options but doesn't say what they
    // are, one that does neither, and with Steam closed.
    for sets_options in [Some(true), Some(false), None] {
        for end in ["removed", "uninstalled", "synced again"] {
            let name = format!("{sets_options:?} {end}");
            let (d, hands) = about_to_hand_over(tmp.path(), &name, Before::PlayedOn, Way::File);
            d.take_over(true).unwrap();
            let wrapped = Some(steam::wrapper_options(&runner, KEY, USER_OPTIONS));
            assert_eq!(d.steam.launch_options(), wrapped, "{name}");
            let json = |g: &GameEntry| serde_json::to_value(g).unwrap();
            let taken = json(&d.entry());

            let held = Unreadable::now(steam::localconfig_path(&d.steam.root, ACCOUNT));
            let done = steamcloud::hand_back_all(&d.ctx());
            let refused = format!("{:#}", games::remove_with(KEY, &removal_hands(None)).unwrap_err());
            assert_eq!(done.iter().map(|d| d.error.as_deref()).collect::<Vec<_>>(), [Some(refused.as_str())], "{name}");
            assert!(refused.contains("have to be put back first") && refused.contains("can't be read just now"), "{name}: {refused}");
            assert_eq!(json(&d.entry()), taken, "{name}");

            let back = match sets_options {
                Some(sets_options) => {
                    let hands = FakeHands { sets_options, ..hands };
                    hands.turned(|now| (now.app_enabled, now.launch_options) = (false, None));
                    steamcloud::hand_back_through(&d.ctx(), KEY, &hands)
                }
                None => steamcloud::hand_back(&d.ctx(), KEY),
            };
            let link = back.unwrap().store.unwrap();
            assert_eq!((link.mode, link.wrapper, link.original_options.as_deref()), (StoreMode::Backup, true, Some(USER_OPTIONS)), "{name}");
            drop(held);
            assert_eq!(d.steam.launch_options(), wrapped, "{name}");

            match end {
                "removed" => assert_eq!(games::remove_with(KEY, &removal_hands(None)).unwrap(), CloudBack::AsItWas, "{name}"),
                "uninstalled" => assert!(steamcloud::hand_back_all(&d.ctx()).iter().all(|done| done.error.is_none()), "{name}"),
                _ => {
                    d.take_over(true).unwrap();
                    assert_eq!(d.steam.launch_options(), wrapped, "{name}");
                    steamcloud::hand_back(&d.ctx(), KEY).unwrap();
                }
            }
            assert_eq!(d.steam.launch_options().as_deref(), Some(USER_OPTIONS), "{name}");
        }
    }
}

/// An older plugin turned Steam Cloud off, and Steam's file says its last
/// sync of the game isn't complete (`STEAM_NOT_SYNCED`), though the plugin
/// said it was: no reason to wait for Steam to close. The hand-over goes no
/// further, and Steam Cloud goes on again, nothing noted.
#[test]
fn steam_cloud_goes_on_again_when_steam_isnt_done_syncing() {
    let (_one, tmp, _runner) = bench();
    let (d, _) = about_to_hand_over(tmp.path(), "S", Before::PlayedOn, Way::File);
    d.steam.set_shared("");
    d.steam.set_sync_state("changesincloud");
    let old = FakeHands::new(false);
    assert_eq!(old.now().synced(), Some(true));
    let err = steamcloud::take_over_through(&d.ctx(), KEY, true, &old).unwrap_err();
    assert_eq!(Code::of(&err), Some(Code::SteamNotSynced), "{err:#}");
    assert_eq!(old.calls(), ["read", "cloud false", "cloud true"]);
    assert!(old.now().app_enabled);
    let link = d.entry().store.unwrap();
    assert!(link.mode == StoreMode::Backup && !link.cloud_turned_off, "{link:?}");
}

/// The game leaves the library while a hand-over through an older plugin
/// waits for Steam to close (Steam Cloud off, the game backup only; here
/// Steam's file still says the switch is on, as Steam writes it only once
/// it is closed). The window's Steam page says so. Steam Cloud goes on
/// again through the plugin, and the removal says that. Left off, nothing
/// would keep the saves played from then on.
#[test]
fn removed_while_an_older_plugin_waits_for_steam_to_close() {
    let (_one, tmp, _runner) = bench();
    for with_plugin in [true, false] {
        let (d, _) = about_to_hand_over(tmp.path(), &format!("H{with_plugin}"), Before::PlayedOn, Way::File);
        d.steam.set_shared("");
        let old = Arc::new(FakeHands::new(false));
        let err = steamcloud::take_over_through(&d.ctx(), KEY, true, old.as_ref()).unwrap_err();
        assert_eq!(Code::of(&err), Some(Code::SteamCloudOn), "{err:#}");
        assert_eq!(old.calls(), ["read", "cloud false"]);
        // Steam has written the switch down (closed meanwhile, or as the
        // plugin says it now).
        d.steam.set_shared(GAME_OFF);
        assert_eq!((steamcloud::state(&d.entry()), said_of(&d, KEY).0), (State::Backup, Syncs::Halfway));
        let back = games::remove_with(KEY, &removal_hands(with_plugin.then_some(&old))).unwrap();
        assert!(d.cfg().game(KEY).is_none());
        assert_eq!(d.steam.launch_options().as_deref(), Some(USER_OPTIONS));
        if with_plugin {
            assert_eq!(back, CloudBack::On);
            assert_eq!(old.calls(), ["read", "cloud true"]);
            assert!(old.now().app_enabled);
        } else {
            assert_eq!(back, CloudBack::Off);
            assert!(old.calls().is_empty() && !old.now().app_enabled);
        }
    }
}

/// A game handed over leaves the library: Steam Cloud goes on again through
/// the plugin, as handing back turns it on, whichever way it was handed over
/// (through the plugin, or the user turned the switch off in Steam);
/// without a plugin it stays off, and the removal says so. Turned on again
/// in Steam since, it is left as it is: the switch is read first, as
/// turning it is a toggle. A game backup only (also one given back to
/// Steam Cloud through the plugin), or one Steam Cloud never kept, leaves
/// as ever: nothing is turned.
#[test]
fn removed_after_the_hand_over_steam_cloud_goes_on_again() {
    let (_one, tmp, _runner) = bench();
    // Through the plugin.
    let way = Way::Plugin { wrapper: true };
    let (d, hands) = about_to_hand_over(tmp.path(), "P", Before::PlayedOn, way);
    hand_over(&d.ctx(), &hands, way).unwrap();
    let hands = Arc::new(hands);
    hands.calls();
    assert!(steamcloud::gives_cloud_back(&d.cfg(), &d.entry()));
    assert_eq!(games::remove_with(KEY, &removal_hands(Some(&hands))).unwrap(), CloudBack::On);
    assert_eq!(hands.calls(), ["read", "cloud true"]);
    assert!(hands.now().app_enabled && d.cfg().game(KEY).is_none());

    // Turned on again in Steam since.
    let (d, hands) = about_to_hand_over(tmp.path(), "Q", Before::PlayedOn, way);
    hand_over(&d.ctx(), &hands, way).unwrap();
    let hands = Arc::new(hands);
    hands.calls();
    hands.now.lock().unwrap().app_enabled = true;
    assert_eq!(games::remove_with(KEY, &removal_hands(Some(&hands))).unwrap(), CloudBack::AsItWas);
    assert_eq!(hands.calls(), ["read"]);
    assert!(hands.now().app_enabled && d.cfg().game(KEY).is_none());

    // The user turned the game's switch off in Steam, with Steam closed.
    for with_plugin in [true, false] {
        let (d, _) = about_to_hand_over(tmp.path(), &format!("F{with_plugin}"), Before::PlayedOn, Way::File);
        d.steam.set_shared(GAME_OFF);
        assert!(d.take_over(true).unwrap().store.unwrap().cloud_turned_off);
        let shared = fs::read_to_string(steam::sharedconfig_path(&d.steam.root, ACCOUNT)).unwrap();
        let hands = Arc::new(FakeHands::new(false));
        hands.now.lock().unwrap().app_enabled = false;
        let back = games::remove_with(KEY, &removal_hands(with_plugin.then_some(&hands))).unwrap();
        assert!(d.cfg().game(KEY).is_none());
        assert_eq!(d.steam.launch_options().as_deref(), Some(USER_OPTIONS), "the launch options are given back as ever");
        assert_eq!(fs::read_to_string(steam::sharedconfig_path(&d.steam.root, ACCOUNT)).unwrap(), shared, "Steam's file isn't where the switch is turned");
        if with_plugin {
            assert_eq!((back, hands.calls()), (CloudBack::On, vec!["read".to_string(), "cloud true".into()]));
        } else {
            assert_eq!(back, CloudBack::Off);
        }
    }

    // Backup only: Steam Cloud is the user's.
    let (d, _) = about_to_hand_over(tmp.path(), "B", Before::PlayedOn, Way::Plugin { wrapper: true });
    let hands = Arc::new(FakeHands::new(true));
    hands.now.lock().unwrap().app_enabled = false;
    assert!(!steamcloud::gives_cloud_back(&d.cfg(), &d.entry()));
    assert_eq!(games::remove_with(KEY, &removal_hands(Some(&hands))).unwrap(), CloudBack::AsItWas);
    assert!(hands.calls().is_empty() && d.cfg().game(KEY).is_none());

    // Given back to Steam Cloud through the plugin: the user's again, also
    // once they turned it off in Steam.
    let (d, hands) = about_to_hand_over(tmp.path(), "G", Before::PlayedOn, way);
    hand_over(&d.ctx(), &hands, way).unwrap();
    let link = steamcloud::hand_back_through(&d.ctx(), KEY, &hands).unwrap().store.unwrap();
    assert_eq!((link.mode, link.cloud_turned_off), (StoreMode::Backup, false));
    let hands = Arc::new(hands);
    hands.calls();
    hands.now.lock().unwrap().app_enabled = false;
    d.steam.set_shared(GAME_OFF);
    assert_eq!(said_of(&d, KEY), (Syncs::Off, None, Leaving::StaysOff));
    assert_eq!(games::remove_with(KEY, &removal_hands(Some(&hands))).unwrap(), CloudBack::AsItWas);
    assert!(hands.calls().is_empty() && !hands.now().app_enabled);

    // Managed from the start: Steam Cloud never kept it.
    let store = Logged::default();
    let n = Device::new(tmp.path(), &store, "N");
    let choice = FoundChoice { saves: vec!["{install}/save/**".to_string()], ..Default::default() };
    let entry = steamcloud::add(&n.cfg(), ACCOUNT, OTHER, choice, false).unwrap();
    assert_eq!(steamcloud::state(&entry), State::Managed);
    let entry = steamcloud::take_over(&n.ctx(), &entry.key, true).unwrap();
    assert!(!steamcloud::gives_cloud_back(&n.cfg(), &entry));
    let hands = Arc::new(FakeHands::new(true));
    hands.now.lock().unwrap().app_enabled = false;
    assert_eq!(games::remove_with(&entry.key, &removal_hands(Some(&hands))).unwrap(), CloudBack::AsItWas);
    assert!(hands.calls().is_empty());
}

/// A game an older version took over has no note that Steam Cloud is off
/// for Ludonimbus's sake, as every game of a user who updates: Steam's files
/// saying that Steam Cloud keeps it on this device count for that. Its
/// syncing isn't simply stopped, and a removal turns it on again through the
/// plugin, or says to turn it on in Steam, as the window does beforehand.
#[test]
fn taken_over_by_an_older_version_steam_cloud_goes_on_again() {
    let (_one, tmp, _runner) = bench();
    let mut seen = Vec::new();
    for with_plugin in [true, false] {
        let (d, _) = about_to_hand_over(tmp.path(), &format!("O{with_plugin}"), Before::PlayedOn, Way::File);
        d.steam.set_shared(GAME_OFF);
        d.take_over(true).unwrap();
        // As an older version wrote the entry.
        games::update_game(KEY, |g| {
            if let Some(s) = g.store.as_mut() {
                s.cloud_turned_off = false;
            }
            Ok(())
        })
        .unwrap();
        let entry = d.entry();
        assert!(!serde_json::to_value(&entry).unwrap()["store"].as_object().unwrap().contains_key("cloudTurnedOff"));
        let hands = Arc::new(FakeHands::new(true));
        hands.now.lock().unwrap().app_enabled = false;
        seen.push((
            steamcloud::gives_cloud_back(&d.cfg(), &entry),
            steamcloud::may_stop_syncing(&d.cfg(), &entry).is_err(),
            said_of(&d, KEY).2,
            games::remove_with(KEY, &removal_hands(with_plugin.then_some(&hands))).unwrap(),
            hands.now().app_enabled,
        ));
    }
    assert_eq!(seen, [(true, true, Leaving::TurnOn, CloudBack::On, true), (true, true, Leaving::TurnOn, CloudBack::Off, false)]);
}

/// A game Ludonimbus syncs from the start, as Steam never synced it here
/// (its developer gave it Steam Cloud; the user turned its switch off): its
/// Steam Cloud isn't off for Ludonimbus's sake, and it leaves the library as
/// it is, also with a plugin connected. Also while Steam's files can't be
/// read just now (held open, or written halfway). Taken for on and for
/// "synced here", that made the game look like one an older version took
/// over, and the plugin turned Steam Cloud on against the user's own switch
/// (Steam could then ask which saves to keep, and older ones from its cloud
/// take the place of the ones here). Without the switch file it can't be
/// told whether Steam Cloud is on, and the settings say Steam never synced
/// the game here: nothing was turned for Ludonimbus. Without the settings,
/// whether it is off for Ludonimbus's sake can't be told: nothing is turned,
/// the window says so before, and the user is asked to look in Steam.
#[test]
fn steam_cloud_the_user_turned_off_stays_off() {
    let (_one, tmp, _runner) = bench();
    let ufs = r#""appinfo" { "ufs" { "quota" "1000" "maxnumfiles" "10" "savefiles" { "0" { "root" "gameinstall" "path" "Saves" "pattern" "*.dat" } } } }"#;
    let off = GAME_OFF.replace(&format!("\"{APPID}\""), &format!("\"{OTHER}\""));
    // The file that can't be read, held open (or written halfway), with a
    // plugin connected (or not), and whether it can be told.
    for (name, file, held, plugin, unsure) in [
        ("R", "", false, true, false),
        ("S", "shared", true, true, false),
        ("SC", "shared", false, true, false),
        ("L", "local", true, true, true),
        ("LC", "local", false, true, true),
        ("LN", "local", true, false, true),
    ] {
        let store = Logged::default();
        let d = Device::new(tmp.path(), &store, name);
        let dir = d.steam.root.join("appcache");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("appinfo.vdf"), ludonimbus_core::appinfo::write_for_tests(&[(OTHER, ufs)])).unwrap();
        d.steam.set_shared(&off);
        let entry = steamcloud::add(&d.cfg(), ACCOUNT, OTHER, FoundChoice::default(), false).unwrap();
        let link = entry.store.clone().unwrap();
        assert_eq!((link.mode, link.cloud_turned_off), (StoreMode::Managed, false), "{name}");
        let hands = Arc::new(FakeHands::new(false));
        hands.now.lock().unwrap().app_enabled = false;
        let path = match file {
            "shared" => Some(steam::sharedconfig_path(&d.steam.root, ACCOUNT)),
            "local" => Some(steam::localconfig_path(&d.steam.root, ACCOUNT)),
            _ => None,
        };
        let (status, back) = {
            let _held = path.clone().filter(|_| held).map(Unreadable::now);
            if let Some(path) = path.as_ref().filter(|_| !held) {
                let whole = fs::read_to_string(path).unwrap();
                let cut = whole.find("\"CloudEnabled\"").or_else(|| whole.find("\"apps\"")).unwrap();
                fs::write(path, &whole[..cut]).unwrap();
            }
            let status = steamcloud::status(&d.cfg(), &entry).unwrap();
            // Nor does stopping its syncing say that Steam Cloud is off for
            // Ludonimbus's sake: refused, as it may be, while that can't be
            // told; Steam never synced it here, it may be left.
            match steamcloud::may_stop_syncing(&d.cfg(), &entry) {
                Err(e) => assert!(unsure && format!("{e:#}").contains("can't be told just now"), "{name}: {e:#}"),
                Ok(()) => assert!(!unsure, "{name}"),
            }
            (status, games::remove_with(&entry.key, &removal_hands(plugin.then_some(&hands))).unwrap())
        };
        // Not told whose sake it is off for, the window gives it back first.
        assert_eq!((status.shown.now, status.shown.cloud_choices, status.first.none), (Use::Sync, unsure, unsure.then_some(First::GiveBack)), "{name}");
        let said = match file {
            "shared" => (Syncs::UploadsOnly, Some(Unsure::CantRead), Leaving::Look),
            "local" => (Syncs::Ludonimbus, None, Leaving::MaybeOurs),
            _ => (Syncs::Ludonimbus, None, Leaving::StaysOff),
        };
        assert_eq!((status.shown.syncs, status.shown.unsure, status.leaving), said, "{name}");
        let calls = hands.calls();
        assert!(!hands.now().app_enabled && !calls.contains(&"cloud true".to_string()), "{name}: turned on against the user's own switch: {calls:?}");
        assert_eq!(back, if unsure { CloudBack::Unsure } else { CloudBack::AsItWas }, "{name}");
    }
}

/// A game an older version took over (no note) leaves the library while
/// Steam's settings can't be read: that Steam synced it here, which says
/// Steam Cloud was turned off for Ludonimbus, is still known by the list of
/// its files in the cloud (`remotecache.vdf`), and Steam Cloud goes on
/// again through the plugin. Without that list it can't be told: the plugin
/// only reads the switch, and the user is asked to look.
#[test]
fn taken_over_by_an_older_version_while_steams_settings_cant_be_read() {
    let (_one, tmp, _runner) = bench();
    for (name, cache) in [("K", true), ("N", false)] {
        let (d, _) = about_to_hand_over(tmp.path(), &format!("Q{name}"), Before::PlayedOn, Way::File);
        d.steam.set_shared(GAME_OFF);
        d.take_over(false).unwrap();
        // As an older version wrote the entry.
        games::update_game(KEY, |g| {
            if let Some(s) = g.store.as_mut() {
                s.cloud_turned_off = false;
            }
            Ok(())
        })
        .unwrap();
        if cache {
            write(&d.steam.userdata().join(APPID.to_string()).join("remotecache.vdf"), &format!("\"{APPID}\"\n{{\n}}\n"));
        }
        let hands = Arc::new(FakeHands::new(true));
        hands.now.lock().unwrap().app_enabled = false;
        let (said, back) = {
            let _held = Unreadable::now(steam::localconfig_path(&d.steam.root, ACCOUNT));
            (said_of(&d, KEY).2, games::remove_with(KEY, &removal_hands(Some(&hands))).unwrap())
        };
        let calls = hands.calls();
        if cache {
            assert_eq!((said, back, calls), (Leaving::TurnOn, CloudBack::On, vec!["read".to_string(), "cloud true".into()]), "{name}");
        } else {
            assert_eq!((said, back, calls), (Leaving::MaybeOurs, CloudBack::Unsure, vec!["read".to_string()]), "{name}");
        }
    }
}

/// A game Steam Cloud keeps but hadn't synced on this device yet (no record
/// of its syncs in Steam's settings, no list of its files in the cloud),
/// set to 「同步」 through a plugin or Steam's files: Steam Cloud is off for
/// Ludonimbus's sake, though nothing shows that Steam ever synced it. The
/// window is told that it has Steam Cloud, which is off, and that the game
/// is given back to Steam Cloud before Ludonimbus lets go of it, by the rule
/// that refuses to stop syncing it: the game page and the list of Steam's
/// games offer 「备份」「不备份」, which give it back, and not only 「不管」,
/// which is refused (Codex on #346, P4). A hand-back that doesn't take
/// changes nothing, and Ludonimbus still syncs it; given back, it may stop.
#[test]
fn taken_over_before_steam_synced_it_here() {
    let (_one, tmp, _runner) = bench();
    let ufs = r#""appinfo" { "ufs" { "quota" "1000" "maxnumfiles" "10" "savefiles" { "0" { "root" "gameinstall" "path" "Saves" "pattern" "*.dat" } } } }"#;
    let off = GAME_OFF.replace(&format!("\"{APPID}\""), &format!("\"{OTHER}\""));
    for plugin in [false, true] {
        let store = Logged::default();
        let d = Device::new(tmp.path(), &store, if plugin { "Y" } else { "Z" });
        let dir = d.steam.root.join("appcache");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("appinfo.vdf"), ludonimbus_core::appinfo::write_for_tests(&[(OTHER, ufs)])).unwrap();
        d.steam.set_shared("");
        let key = steamcloud::add(&d.cfg(), ACCOUNT, OTHER, FoundChoice::default(), false).unwrap().key;
        let entry = || d.cfg().game(&key).unwrap().clone();
        assert_eq!(entry().store.unwrap().mode, StoreMode::Backup, "{plugin}: Steam Cloud keeps it");
        let hands = Arc::new(FakeHands::new(true));
        if plugin {
            steamcloud::take_over_through(&d.ctx(), &key, false, &Shared(hands.clone())).unwrap();
            assert!(!hands.now().app_enabled);
            // As Steam writes it once it closes.
            d.steam.set_shared(&off);
        } else {
            d.steam.set_shared(&off);
            steamcloud::take_over(&d.ctx(), &key, false).unwrap();
        }
        let link = entry().store.unwrap();
        assert_eq!((link.mode, link.cloud_turned_off), (StoreMode::Managed, true), "{plugin}");
        let given_back_first = |what: &str| {
            let status = steamcloud::status(&d.cfg(), &entry()).unwrap();
            let app = steamcloud::apps(&d.cfg()).into_iter().find(|a| a.appid == OTHER).unwrap();
            assert_eq!(app.shown, status.shown, "{plugin} {what}: the list says as the game page does");
            // It has Steam Cloud, which is off: never 「没有 Steam 云」. As
            // Steam's files say, unless what Steam said since counts.
            assert!(status.shown.cloud_choices && status.shown.cloud == steamcloud::Cloud::Off, "{plugin} {what}: {:?}", status.shown);
            (status.mode, status.first.none == Some(First::GiveBack), steamcloud::may_stop_syncing(&d.cfg(), &entry()).is_ok())
        };
        assert_eq!(given_back_first("taken over"), (State::Managed, true, false), "{plugin}");
        let refused = steamcloud::may_stop_syncing(&d.cfg(), &entry()).unwrap_err();
        assert!(format!("{refused:#}").contains("Back up or Don't back up"), "{plugin}: {refused:#}");
        if plugin {
            // Steam doesn't take the turn: nothing changes, and stopping
            // its syncing stays refused.
            let taken = serde_json::to_value(entry()).unwrap();
            let turns = Turns { hands: hands.clone(), how: Turning::NotTaken, to: true, gone: Default::default() };
            steamcloud::hand_back_through(&d.ctx(), &key, &turns).unwrap_err();
            assert_eq!(serde_json::to_value(entry()).unwrap(), taken);
            assert_eq!(given_back_first("not taken"), (State::Managed, true, false));
            steamcloud::hand_back_through(&d.ctx(), &key, &Shared(hands.clone())).unwrap();
            assert!(hands.now().app_enabled, "turned on again");
        } else {
            steamcloud::hand_back(&d.ctx(), &key).unwrap();
        }
        let link = entry().store.unwrap();
        assert_eq!((link.mode, link.cloud_turned_off), (StoreMode::Backup, false), "{plugin}");
        // Backup only: 「不备份」 is the window's next step, as it may be.
        assert_eq!(given_back_first("given back"), (State::Backup, false, true), "{plugin}");
        let none = games::update_game(&key, |g| {
            g.auto_sync = false;
            Ok(())
        })
        .unwrap();
        assert_eq!(steamcloud::state(&none), State::Steam, "{plugin}");
    }
}

/// A game an older version took over (no note) while none of Steam's files
/// that would tell can: its settings (`localconfig.vdf`) only halfway
/// written, the switches (`sharedconfig.vdf`) not readable, and Steam's
/// list of games (`appinfo.vdf`) without room for its saves. Whether Steam
/// Cloud is off, and for whose sake, can't be told: stopping sync is
/// refused for that, so the window says so as well, and the game leaves
/// the library as it is, the user asked to look. A plugin only reads.
#[test]
fn taken_over_by_an_older_version_while_none_of_steams_files_can_tell() {
    let (_one, tmp, _runner) = bench();
    for (name, plugin) in [("A", false), ("B", true)] {
        let (d, _) = about_to_hand_over(tmp.path(), &format!("V{name}"), Before::PlayedOn, Way::File);
        d.steam.set_shared(GAME_OFF);
        d.take_over(false).unwrap();
        // As an older version wrote the entry.
        games::update_game(KEY, |g| {
            if let Some(s) = g.store.as_mut() {
                s.cloud_turned_off = false;
            }
            Ok(())
        })
        .unwrap();
        let whole = d.steam.local();
        fs::write(steam::localconfig_path(&d.steam.root, ACCOUNT), &whole[..whole.find("\"apps\"").unwrap()]).unwrap();
        let hands = Arc::new(FakeHands::new(true));
        hands.now.lock().unwrap().app_enabled = false;
        let _held = Unreadable::now(steam::sharedconfig_path(&d.steam.root, ACCOUNT));
        let status = steamcloud::status(&d.cfg(), &d.entry()).unwrap();
        assert_eq!(said_of(&d, KEY), (Syncs::UploadsOnly, Some(Unsure::CantRead), Leaving::Look), "{name}");
        assert_eq!((status.shown.now, status.shown.cloud_choices, status.first.none), (Use::Sync, true, Some(First::GiveBack)), "{name}");
        let app = steamcloud::apps(&d.cfg()).into_iter().find(|a| a.key.as_deref() == Some(KEY)).unwrap();
        assert_eq!(app.shown, status.shown, "{name}: the list says as the game page does");
        assert!(steamcloud::may_stop_syncing(&d.cfg(), &d.entry()).is_err(), "{name}");
        let back = games::remove_with(KEY, &removal_hands(plugin.then_some(&hands))).unwrap();
        let calls = hands.calls();
        assert_eq!((back, calls.len()), (CloudBack::Unsure, usize::from(plugin)), "{name}: {calls:?}");
        assert!(!hands.now().app_enabled, "{name}");
    }
}

/// A game Steam Cloud doesn't keep, synced by Ludonimbus from the start,
/// while Steam's settings can't be read just now (Steam may hold them open
/// as it writes them, or they are written halfway). Taken to say that Steam
/// Cloud keeps the game, that made it backup only for good, as if Steam had
/// started syncing it, and nothing pulled its saves any more. It can't be
/// told now: the syncs leave the entry as it is (and pull nothing
/// meanwhile), the window says so, and once the settings can be read it is
/// managed as before.
#[test]
fn a_game_steam_cloud_doesnt_keep_stays_synced_while_steams_settings_cant_be_read() {
    let (_one, tmp, _runner) = bench();
    let store = Logged::default();
    let n = Device::new(tmp.path(), &store, "U");
    let choice = FoundChoice { saves: vec!["{install}/save/**".to_string()], ..Default::default() };
    let key = steamcloud::add(&n.cfg(), ACCOUNT, OTHER, choice, false).unwrap().key;
    let entry = || n.cfg().game(&key).unwrap().clone();
    assert_eq!(entry().store.unwrap().mode, StoreMode::Managed);
    write(&n.steam.root.join("steamapps").join("common").join("Other Game").join("save").join("slot1.sav"), "u1");
    let sync = |trigger| {
        let ctx = n.ctx();
        sync::sync(&ctx, &ctx.game(&key).unwrap(), Resolution::Auto, trigger).unwrap()
    };
    uploaded(sync(Trigger::Passive));
    assert_eq!(steamcloud::recheck(&entry()).stands, Recheck::Off);
    let taken = serde_json::to_value(entry()).unwrap();
    let local = steam::localconfig_path(&n.steam.root, ACCOUNT);
    let whole = fs::read_to_string(&local).unwrap();
    for halfway in [false, true] {
        let held = (!halfway).then(|| Unreadable::now(local.clone()));
        if halfway {
            fs::write(&local, &whole[..whole.find("\"apps\"").unwrap()]).unwrap();
        }
        assert_eq!(steamcloud::recheck(&entry()).stands, Recheck::CantTell(Unsure::CantRead), "{halfway}");
        for trigger in [Trigger::Passive, Trigger::AutoExit, Trigger::SyncNow] {
            let out = sync(trigger);
            assert_eq!(serde_json::to_value(entry()).unwrap(), taken, "{halfway}: {trigger:?}: {out:?}");
        }
        assert_eq!(said_of(&n, &key), (Syncs::UploadsOnly, Some(Unsure::CantRead), Leaving::Look), "{halfway}");
        drop(held);
        fs::write(&local, &whole).unwrap();
        assert_eq!(steamcloud::recheck(&entry()).stands, Recheck::Off);
        assert_eq!(serde_json::to_value(entry()).unwrap(), taken);
        assert_eq!(said_of(&n, &key), (Syncs::Ludonimbus, None, Leaving::AsItIs));
    }
    // Leaving the library while they can't be read, with a plugin: it reads
    // the switch, on, and nothing is turned.
    let hands = Arc::new(FakeHands::new(false));
    let _held = Unreadable::now(steam::localconfig_path(&n.steam.root, ACCOUNT));
    assert_eq!(games::remove_with(&key, &removal_hands(Some(&hands))).unwrap(), CloudBack::AsItWas);
    assert_eq!(hands.calls(), ["read"]);
}

/// `localconfig.vdf` without what Steam noted of the game's cloud syncs.
fn without_cloud_block(local: &str) -> String {
    let start = local.find("\"cloud\"").unwrap();
    let end = start + local[start..].find('}').unwrap() + 1;
    format!("{}{}", &local[..start], &local[end..])
}

/// Steam Cloud turned off for Ludonimbus (noted), and Steam's files say
/// that the switch is off, but nothing in them shows that Steam synced the
/// game: `localconfig.vdf` written halfway, before the games, or without
/// what Steam noted of the game's syncs, since the hand-over or from before
/// it (the plugin said that Steam Cloud keeps it). That was taken for a
/// game Steam Cloud doesn't keep: without a plugin the confirmation said
/// nothing, and a removal left Steam Cloud off without a word, nothing
/// syncing the game any more; the same when the switch couldn't be read
/// either. The note says that Steam Cloud kept it. Only a plugin that says
/// the game has no Steam Cloud rules that out.
#[test]
fn noted_off_while_steams_files_show_no_sync_of_the_game() {
    let (_one, tmp, _runner) = bench();
    let way = Way::Plugin { wrapper: false };
    for name in ["cut", "dropped", "never", "unreadable", "no cloud"] {
        let (d, hands) = about_to_hand_over(tmp.path(), &format!("O{name}"), Before::PlayedOn, way);
        let local = steam::localconfig_path(&d.steam.root, ACCOUNT);
        if name == "never" {
            fs::write(&local, without_cloud_block(&d.steam.local())).unwrap();
        }
        hand_over(&d.ctx(), &hands, way).unwrap();
        let link = d.entry().store.unwrap();
        assert!(link.mode == StoreMode::Managed && link.cloud_turned_off && !hands.now().app_enabled, "{name}: {link:?}");
        d.steam.set_shared(GAME_OFF);
        let whole = d.steam.local();
        match name {
            "cut" => fs::write(&local, &whole[..whole.find("\"apps\"").unwrap()]).unwrap(),
            _ => fs::write(&local, without_cloud_block(&whole)).unwrap(),
        }
        let unreadable = name == "unreadable";
        let _held = unreadable.then(|| Unreadable::now(steam::sharedconfig_path(&d.steam.root, ACCOUNT)));
        let status = steamcloud::status(&d.cfg(), &d.entry()).unwrap();
        let said = match unreadable {
            true => (Syncs::UploadsOnly, Some(Unsure::CantRead), Leaving::Look),
            false => (Syncs::Ludonimbus, None, Leaving::TurnOn),
        };
        assert_eq!(said_of(&d, KEY), said, "{name}");
        // Whatever Steam's files show of Steam Cloud's use, both the game
        // page and the list of Steam's games are told that it is given back
        // first, by the rule that refuses to stop syncing it.
        let app = steamcloud::apps(&d.cfg()).into_iter().find(|a| a.key.as_deref() == Some(KEY)).unwrap();
        assert_eq!((status.shown.now, status.shown.cloud_choices, status.first.none), (Use::Sync, true, Some(First::GiveBack)), "{name}");
        assert_eq!(app.shown, status.shown, "{name}");
        let refused = steamcloud::may_stop_syncing(&d.cfg(), &d.entry()).unwrap_err();
        assert!(format!("{refused:#}").contains("Back up or Don't back up"), "{name}: {refused:#}");
        if name == "no cloud" {
            let hands = Arc::new(hands);
            hands.now.lock().unwrap().available = false;
            hands.calls();
            assert_eq!(games::remove_with(KEY, &removal_hands(Some(&hands))).unwrap(), CloudBack::AsItWas);
            assert_eq!(hands.calls(), ["read"]);
        } else {
            assert_eq!(games::remove_with(KEY, &removal_hands(None)).unwrap(), CloudBack::Off, "{name}");
        }
    }
}

/// The window asks whether to stop managing a game an older version took
/// over (no note) while Steam's settings can't be read: whether Steam Cloud
/// is off for Ludonimbus's sake can't be told, and the confirmation says
/// so. By the time the user says yes, they can be read again: Steam synced
/// the game here, so it was turned off for Ludonimbus, and the plugin turns
/// it on again. The removal goes by what can be told then, not by what the
/// window said before; the confirmation says that it looks again (it said
/// that Steam Cloud wouldn't be turned on). Still unreadable, nothing is
/// turned ([`taken_over_by_an_older_version_while_steams_settings_cant_be_read`]).
#[test]
fn whose_sake_is_told_again_as_the_game_leaves() {
    let (_one, tmp, _runner) = bench();
    let (d, _) = about_to_hand_over(tmp.path(), "T", Before::PlayedOn, Way::File);
    d.steam.set_shared(GAME_OFF);
    d.take_over(false).unwrap();
    games::update_game(KEY, |g| {
        if let Some(s) = g.store.as_mut() {
            s.cloud_turned_off = false;
        }
        Ok(())
    })
    .unwrap();
    let hands = Arc::new(FakeHands::new(true));
    hands.now.lock().unwrap().app_enabled = false;
    let held = Unreadable::now(steam::localconfig_path(&d.steam.root, ACCOUNT));
    assert_eq!(said_of(&d, KEY).2, Leaving::MaybeOurs);
    drop(held);
    assert_eq!(games::remove_with(KEY, &removal_hands(Some(&hands))).unwrap(), CloudBack::On);
    assert_eq!(hands.calls(), ["read", "cloud true"]);
    assert!(hands.now().app_enabled);
}

/// Taken over, and then not synced by Ludonimbus (`auto_sync` off), as older
/// versions left a game when 「同步」 was stopped without giving it back to
/// Steam Cloud (#327): nobody syncs it, and the clients are told so
/// ([`State::Unsynced`]). Nothing is changed by itself, Steam's settings or
/// the entry; what the user chooses again goes as from 「同步」.
#[test]
fn nobody_syncs_a_game_taken_over_and_then_left() {
    let (_one, tmp, _runner) = bench();
    let (d, _) = about_to_hand_over(tmp.path(), "U", Before::PlayedOn, Way::File);
    d.take_over(true).unwrap();
    // The window gives it back first now; turned off as it is, it is refused.
    let refused = steamcloud::may_stop_syncing(&d.cfg(), &d.entry()).unwrap_err();
    assert!(format!("{refused:#}").contains("Steam Cloud"), "{refused:#}");
    let left = games::update_game(KEY, |g| {
        g.auto_sync = false;
        Ok(())
    })
    .unwrap();
    assert_eq!(steamcloud::state(&left), State::Unsynced);
    let status = steamcloud::status(&d.cfg(), &left).unwrap();
    assert_eq!((status.mode, status.shown.now, status.shown.syncs), (State::Unsynced, Use::Unsynced, Syncs::Stopped));
    let app = steamcloud::apps(&d.cfg()).into_iter().find(|a| a.key.as_deref() == Some(KEY)).unwrap();
    assert_eq!(app.state, State::Unsynced);
    assert!(steamcloud::gives_cloud_back(&d.cfg(), &left), "Steam Cloud is off for Ludonimbus's sake");
    // Nothing by itself: Steam Cloud still reads off, so the entry stays.
    let options = d.steam.launch_options();
    assert!(demoted(&left).is_none());
    let json = |g: &GameEntry| serde_json::to_value(g).unwrap();
    assert_eq!((json(&d.entry()), d.steam.launch_options()), (json(&left), options));

    // 「同步」 again: Ludonimbus syncs it, as before.
    let synced = games::update_game(KEY, |g| {
        g.auto_sync = true;
        Ok(())
    })
    .unwrap();
    assert_eq!(steamcloud::state(&synced), State::Managed);
    // 「备份」 or 「不备份」: given back to Steam Cloud first (then the window
    // turns auto_sync on for 「备份」).
    games::update_game(KEY, |g| {
        g.auto_sync = false;
        Ok(())
    })
    .unwrap();
    let back = steamcloud::hand_back(&d.ctx(), KEY).unwrap();
    assert_eq!(steamcloud::state(&back), State::Steam);
    steamcloud::may_stop_syncing(&d.cfg(), &back).unwrap();
    let link = back.store.unwrap();
    assert_eq!((link.mode, link.wrapper, link.cloud_turned_off), (StoreMode::Backup, false, false));
}

/// Taking over and handing back with a Steam plugin: Steam turns Steam Cloud
/// off and on and sets the launch options while it runs; Steam's files are
/// never edited. When the launch options don't take, Steam Cloud goes back
/// on. A plugin that can't set launch options turns the switch off and
/// leaves them to Steam's file.
fn through_steam(root: &Path, runner: &Path) {
    let store = Logged::default();
    let p = Device::new(root, &store, "P");
    p.add();
    p.steam.save("slot1.sav", "p1");
    let before = uploaded(p.sync());
    let original = p.steam.local();

    // Steam itself says it is still syncing: refused, nothing changed, even
    // though its files say the last sync was complete.
    p.steam.set_sync_state("synchronized");
    let hands = FakeHands::new(true);
    hands.now.lock().unwrap().status = Some(6);
    let err = format!("{:#}", steamcloud::take_over_through(&p.ctx(), KEY, true, &hands).unwrap_err());
    assert!(err.starts_with("STEAM_NOT_SYNCED:"), "{err}");
    assert_eq!(hands.calls(), ["read"]);
    // Steam says it is done, though its files say otherwise: Steam counts.
    p.steam.set_sync_state("changesincloud");
    hands.now.lock().unwrap().status = Some(3);

    // Launch options that don't take: Steam Cloud is turned on again, the
    // game stays backup only.
    let failing = FakeHands { options_fail: true, ..FakeHands::new(true) };
    assert!(steamcloud::take_over_through(&p.ctx(), KEY, true, &failing).is_err());
    let wrapped = steam::wrapper_options(runner, KEY, USER_OPTIONS);
    assert_eq!(failing.calls(), ["read".to_string(), "cloud false".into(), format!("options {wrapped}"), "cloud true".into()]);
    assert!(failing.now().app_enabled);
    assert_eq!(p.mode(), StoreMode::Backup);

    // Taken over: Steam Cloud off and the wrapper in the launch options,
    // in Steam, with the user's own options (as Steam has them) behind it.
    // The saves before are kept; Steam's files aren't touched.
    let entry = steamcloud::take_over_through(&p.ctx(), KEY, true, &hands).unwrap();
    let link = entry.store.clone().unwrap();
    assert_eq!((link.mode, link.wrapper, link.original_options.as_deref()), (StoreMode::Managed, true, Some(USER_OPTIONS)));
    assert_eq!(hands.calls(), ["read".to_string(), "cloud false".into(), format!("options {wrapped}")]);
    let now = hands.now();
    assert!(!now.on() && now.launch_options.as_deref() == Some(wrapped.as_str()));
    assert_eq!(p.steam.local(), original);
    let kept: Vec<SnapshotSummary> = p.versions().into_iter().filter(|v| v.locked).collect();
    assert!(kept.len() == 1 && kept[0].id == before, "{kept:?}");

    // Handed back: Steam Cloud on first, then the launch options as they were.
    let entry = steamcloud::hand_back_through(&p.ctx(), KEY, &hands).unwrap();
    let link = entry.store.unwrap();
    assert_eq!((link.mode, link.wrapper, link.original_options), (StoreMode::Backup, false, None));
    assert_eq!(hands.calls(), ["cloud true".to_string(), "read".into(), format!("options {USER_OPTIONS}")]);
    assert!(hands.now().on());
    assert_eq!(hands.now().launch_options.as_deref(), Some(USER_OPTIONS));

    // Without the wrapper the launch options are left alone.
    let entry = steamcloud::take_over_through(&p.ctx(), KEY, false, &hands).unwrap();
    assert_eq!((entry.store.as_ref().unwrap().mode, entry.store.as_ref().unwrap().wrapper), (StoreMode::Managed, false));
    assert_eq!(hands.calls(), ["read", "cloud false"]);
    steamcloud::hand_back_through(&p.ctx(), KEY, &hands).unwrap();
    assert_eq!(hands.calls(), ["cloud true"]);

    // A plugin that can't set launch options: the switch is turned off in
    // Steam, the launch options go into Steam's file (Steam closed, here a
    // fake folder), which then has to say the switch is off too.
    let old = FakeHands::new(false);
    p.steam.set_sync_state("synchronized");
    let err = format!("{:#}", steamcloud::take_over_through(&p.ctx(), KEY, true, &old).unwrap_err());
    assert!(err.starts_with("STEAM_CLOUD_ON:"), "{err}");
    assert_eq!(old.calls(), ["read", "cloud false"]);
    p.steam.set_shared(GAME_OFF);
    let entry = steamcloud::take_over_through(&p.ctx(), KEY, true, &old).unwrap();
    assert_eq!(entry.store.unwrap().mode, StoreMode::Managed);
    assert_eq!(old.calls(), ["read"], "off already: nothing turned");
    assert_eq!(p.steam.launch_options().as_deref(), Some(wrapped.as_str()));
    // Handing back turns it on in Steam and the options go back in the file.
    steamcloud::hand_back_through(&p.ctx(), KEY, &old).unwrap();
    assert_eq!(old.calls(), ["cloud true"]);
    assert_eq!(p.steam.launch_options().as_deref(), Some(USER_OPTIONS));
    assert_eq!(p.mode(), StoreMode::Backup);
}

/// Only the one value of Steam's file changes, and it goes back byte for
/// byte; a copy is kept before every change.
fn launch_options_change_alone(root: &Path) {
    let home = root.join("home-files");
    std::env::set_var("LUDONIMBUS_HOME", &home);
    for (i, eol) in ["\n", "\r\n"].into_iter().enumerate() {
        let steam = FakeSteam::new(&root.join(format!("steam-files-{i}")));
        let original = LOCALCONFIG.replace("SYNC", "synchronized").replace('\n', eol);
        write(&steam::localconfig_path(&steam.root, ACCOUNT), &original);
        let (r, a) = (steam.root.as_path(), ACCOUNT);
        assert_eq!(steam.launch_options().as_deref(), Some(USER_OPTIONS));
        let wrapped = steam::wrapper_options(Path::new(r"C:\Program Files\Ludonimbus\ludonimbus-run.exe"), "game", USER_OPTIONS);
        steam::can_set_launch_options(r, a, APPID).unwrap();
        steam::set_launch_options(r, a, APPID, Some(&wrapped)).unwrap();
        assert_eq!(steam.launch_options().as_deref(), Some(wrapped.as_str()));
        assert_eq!(steam.local(), original.replace(USER_OPTIONS_IN_FILE, &vdf::quote_text(&wrapped)));
        // Back: the file as Steam wrote it.
        steam::set_launch_options(r, a, APPID, Some(USER_OPTIONS)).unwrap();
        assert_eq!(steam.local(), original);
        // None at all removes the line, and a game without a block gets one.
        steam::set_launch_options(r, a, APPID, None).unwrap();
        assert_eq!(steam.launch_options(), None);
        assert_eq!(steam.local(), original.replace(&format!("\t\t\t\t\t\t\"LaunchOptions\"\t\t{USER_OPTIONS_IN_FILE}{eol}"), ""));
        steam::set_launch_options(r, a, OTHER, Some("-novid")).unwrap();
        assert_eq!(steam::launch_options(r, a, OTHER).unwrap().as_deref(), Some("-novid"));
        assert!(vdf::text_well_formed(&steam.local()));
    }
    // Every change kept a copy of the file before it.
    assert_eq!(fs::read_dir(home.join("steam-backups")).unwrap().count(), 8);
    // A file Ludonimbus doesn't understand is left alone.
    let steam = FakeSteam::new(&root.join("steam-files-bad"));
    let bad = "\"UserLocalConfigStore\" { \"Software\" {";
    write(&steam::localconfig_path(&steam.root, ACCOUNT), bad);
    assert!(steam::can_set_launch_options(&steam.root, ACCOUNT, APPID).is_err());
    assert!(steam::set_launch_options(&steam.root, ACCOUNT, APPID, Some("-x")).is_err());
    assert_eq!(steam.local(), bad);
    // An account Steam has no settings of.
    assert!(steam::set_launch_options(&steam.root, "222222222", APPID, Some("-x")).is_err());
}

/// Steam Cloud keeps the saves: devices store versions, and nothing is
/// written into a game's saves by itself.
fn backup_only(root: &Path) {
    let store = Logged::default();

    // A: the game is added as Steam installed it.
    let a = Device::new(root, &store, "A");
    let entry = a.add();
    let link = entry.store.clone().unwrap();
    assert_eq!(entry.key, KEY);
    assert_eq!((link.account.as_str(), link.appid, link.mode, link.wrapper), (ACCOUNT, APPID, StoreMode::Backup, false));
    assert!(entry.backup_only() && entry.auto_sync);
    assert!(entry.exe.as_ref().unwrap().ends_with("FakeGame.exe"));
    assert_eq!(entry.install.as_deref(), Some(a.steam.root.join("steamapps").join("common").join("Fake Game").as_path()));
    assert!(steamcloud::add(&a.cfg(), ACCOUNT, APPID, FoundChoice { saves: vec!["{steamuser}/x/**".into()], ..Default::default() }, false).is_err());
    let apps = steamcloud::apps(&a.cfg());
    assert_eq!(apps.iter().map(|x| x.appid).collect::<Vec<_>>(), [APPID, KNOWN, OTHER]);
    assert_eq!(
        (apps[0].key.as_deref(), apps[0].state, apps[0].sync_state.as_deref(), apps[0].shown.syncs),
        (Some(KEY), State::Backup, Some("changesincloud"), Syncs::SteamCloud)
    );
    assert_eq!((apps[1].key.as_deref(), apps[1].state), (None, State::Steam));
    // `{steamuser}` is this device's Steam folder.
    assert_eq!(snapshot::local_state(&entry).unwrap().roots.get("steamuser"), Some(&a.steam.userdata()));

    a.steam.save("slot1.sav", "a1");
    let first = uploaded(a.sync());
    assert_eq!(a.files_of(&first), ["steamuser/1000/remote/slot1.sav"]);

    // B: Steam in another place, the same account. Its saves differ from
    // the cloud's (Steam Cloud brought it further): uploaded on top without
    // a question, and none of its files changes.
    let b = Device::new(root, &store, "B");
    b.add();
    b.steam.save("slot1.sav", "b1");
    b.steam.save("slot2.sav", "b2");
    let roots = snapshot::local_state(&b.entry()).unwrap().roots;
    assert_eq!(roots.get("steamuser"), Some(&b.steam.userdata()));
    assert_ne!(b.steam.userdata(), a.steam.userdata());
    let from_b = uploaded(b.sync());
    assert_eq!(b.files_of(&from_b), ["steamuser/1000/remote/slot1.sav", "steamuser/1000/remote/slot2.sav"]);
    assert_eq!(head(&b).id, from_b);
    // The versions say they were made on the Steam version of the game.
    assert_eq!(head(&b).platform, "pc:steam");
    assert!(state::game(KEY).conflict.is_none());
    assert_eq!((b.steam.read_save("slot1.sav").as_deref(), b.steam.read_save("slot2.sav").as_deref()), (Some("b1"), Some("b2")));

    // A has older saves than the cloud: left as they are, nothing fetched,
    // and said as such (not "up to date").
    store.take();
    assert!(matches!(a.sync(), Outcome::Skipped { why: Skip::SteamCloud, ref cloud } if cloud.id == from_b));
    assert!(store.take().iter().all(|r| !r.starts_with("download ")));
    assert_eq!(a.steam.read_save("slot1.sav").as_deref(), Some("a1"));
    assert_eq!(a.steam.read_save("slot2.sav"), None);
    // Until the user asks for the cloud's.
    assert!(matches!(a.sync_with(Resolution::UseCloud(None)), Outcome::Pulled { ref id, .. } if *id == from_b));
    assert_eq!((a.steam.read_save("slot1.sav").as_deref(), a.steam.read_save("slot2.sav").as_deref()), (Some("b1"), Some("b2")));

    // B plays on; Steam Cloud brings the same saves to A, which then counts
    // as synced to B's version without a transfer.
    b.steam.save("slot1.sav", "b1-next");
    let next = uploaded(b.sync());
    a.steam.save("slot1.sav", "b1-next");
    let versions = a.versions().len();
    store.take();
    assert!(matches!(a.sync(), Outcome::UpToDate));
    assert!(store.take().iter().all(|r| !r.starts_with("download ")));
    assert_eq!(a.versions().len(), versions);
    assert_eq!(state::game(KEY).last_synced_id.as_deref(), Some(next.as_str()));

    // C has no saves yet: nothing is written into Steam's folder either.
    let c = Device::new(root, &store, "C");
    c.add();
    assert!(matches!(c.sync(), Outcome::Skipped { why: Skip::SteamCloud, .. }));
    assert!(!c.steam.userdata().join(APPID.to_string()).exists());
}

/// Taking a game over from Steam Cloud: refused until it is safe, with
/// nothing changed; then managed; back to backup only by itself when Steam
/// Cloud reads on again; handed back with Steam's file as it was.
fn taking_over(root: &Path, runner: &Path) {
    let store = Logged::default();
    let t = Device::new(root, &store, "T");
    t.add();
    t.steam.save("slot1.sav", "t1");
    let before = uploaded(t.sync());

    // Steam's last sync wasn't complete.
    assert!(t.refused(t.ctx(), true).starts_with("STEAM_NOT_SYNCED:"));
    // Complete, but Steam Cloud is still on.
    t.steam.set_sync_state("synchronized");
    let original = t.steam.local();
    let err = t.refused(t.ctx(), true);
    assert!(err.starts_with("STEAM_CLOUD_ON:") && err.contains("Properties"), "{err}");
    // Off for the game. Still refused: without the wrapper program, while
    // the game is played, without a cloud to keep the saves in.
    t.steam.set_shared(GAME_OFF);
    std::env::set_var("LUDONIMBUS_RUNNER", root.join("gone").join("ludonimbus-run.exe"));
    assert!(t.refused(t.ctx(), true).contains("wrapper"));
    std::env::set_var("LUDONIMBUS_RUNNER", runner);
    let marker = t.home.join("running").join(format!("{KEY}.json"));
    write(&marker, &serde_json::json!({ "pid": std::process::id(), "phase": "playing" }).to_string());
    assert!(t.refused(t.ctx(), true).contains("running"));
    fs::remove_file(&marker).unwrap();
    t.refused(t.no_cloud(), true);

    // Taken over: the saves as they were are kept (the cloud's newest
    // version has them already), the launch options go through the wrapper
    // with the user's own behind it, and nothing else in Steam's file moved.
    let entry = t.take_over(true).unwrap();
    let link = entry.store.clone().unwrap();
    assert_eq!((link.mode, link.wrapper, link.original_options.as_deref()), (StoreMode::Managed, true, Some(USER_OPTIONS)));
    assert!(entry.auto_sync && !entry.backup_only());
    let versions = t.versions();
    assert_eq!(versions.len(), 1);
    assert!(versions[0].id == before && versions[0].locked && versions[0].comment == "Before taking over from Steam Cloud", "{versions:?}");
    let wrapped = steam::wrapper_options(runner, KEY, USER_OPTIONS);
    assert_eq!(t.steam.launch_options().as_deref(), Some(wrapped.as_str()));
    let w = steam::parse_wrapped(&wrapped).unwrap();
    assert_eq!((w.key.as_str(), w.original.as_str()), (KEY, USER_OPTIONS));
    assert_eq!(t.steam.local(), original.replace(USER_OPTIONS_IN_FILE, &vdf::quote_text(&wrapped)));
    let status = steamcloud::status(&t.cfg(), &t.entry()).unwrap();
    assert_eq!((status.mode, status.shown.syncs, status.synced, status.account), (State::Managed, Syncs::Ludonimbus, Some(true), steamcloud::Cloud::On));
    // What the command line's JSON says of Steam's settings.
    let settings = &status.settings;
    assert_eq!((settings.synchronized, settings.cloud_used, settings.cloud_enabled, settings.global_enabled), (true, true, false, true));
    assert_eq!(status.wrapper, Some(WrapperHealth::Ok));

    // Managed, the game syncs both ways like any other: the wrapper takes a
    // newer version before the game starts. A sync in the background (the
    // game was started without Steam) leaves it in the cloud.
    let u = Device::new(root, &store, "U");
    u.add();
    u.steam.save("slot1.sav", "u1");
    let from_u = uploaded(u.sync());
    assert!(matches!(t.sync(), Outcome::Skipped { why: Skip::NotByItself, ref cloud } if cloud.id == from_u));
    assert_eq!(t.steam.read_save("slot1.sav").as_deref(), Some("t1"));
    assert!(matches!(t.sync_as(Trigger::PreLaunch), Outcome::Pulled { ref id, .. } if *id == from_u));
    assert_eq!(t.steam.read_save("slot1.sav").as_deref(), Some("u1"));

    // Steam Cloud is turned on again in Steam. The next sync goes back to
    // backup only by itself and writes nothing; the wrapper stays.
    t.steam.set_shared("");
    u.steam.save("slot1.sav", "u2");
    uploaded(u.sync());
    assert!(matches!(t.sync(), Outcome::Skipped { why: Skip::SteamCloud, .. }));
    assert_eq!(t.steam.read_save("slot1.sav").as_deref(), Some("u1"));
    assert_eq!(t.mode(), StoreMode::Backup);
    assert_eq!(t.steam.launch_options().as_deref(), Some(wrapped.as_str()));

    // Taken over again (the options aren't wrapped twice); the wrapper's
    // check before launching finds Steam Cloud on.
    t.steam.set_shared(GAME_OFF);
    t.steam.save("slot1.sav", "t2");
    t.take_over(true).unwrap();
    assert_eq!(t.steam.launch_options().as_deref(), Some(wrapped.as_str()));
    let kept = t.versions().into_iter().filter(|v| v.locked).count();
    assert_eq!(kept, 2, "the saves before taking over again are kept too");
    assert_eq!(demoted(&t.entry()).map(|e| e.store.unwrap().mode), None);
    assert!(t.entry().store.unwrap().cloud_turned_off, "taken over from Steam Cloud");
    t.steam.set_shared("");
    let back = demoted(&t.entry()).expect("Steam Cloud reads on");
    let link = back.store.clone().unwrap();
    assert_eq!((link.mode, link.cloud_turned_off), (StoreMode::Backup, false), "on again: nothing to give back");
    assert_eq!(t.mode(), StoreMode::Backup);
    assert!(demoted(&t.entry()).is_none());

    // Handed back: Steam's file exactly as it was.
    let entry = steamcloud::hand_back(&t.ctx(), KEY).unwrap();
    let link = entry.store.unwrap();
    assert_eq!((link.mode, link.wrapper, link.original_options), (StoreMode::Backup, false, None));
    assert_eq!(t.steam.local(), original);

    // Removing a game gives the launch options back too, also when what
    // the user had is only known from the wrapped options themselves.
    t.steam.set_shared(GAME_OFF);
    t.take_over(true).unwrap();
    config::update(|c| {
        c.game_mut(KEY).unwrap().store.as_mut().unwrap().original_options = None;
        Ok(())
    })
    .unwrap();
    games::remove(KEY).unwrap();
    assert!(t.cfg().game(KEY).is_none());
    assert_eq!(t.steam.local(), original);

    // Without the wrapper: the launch options stay, and the background keeps
    // the game up to date while it isn't running. Added anew, with the
    // saves Steam Cloud brought (the line's newest version).
    t.add();
    t.steam.save("slot1.sav", "u2");
    let entry = t.take_over(false).unwrap();
    let link = entry.store.unwrap();
    assert_eq!((link.mode, link.wrapper), (StoreMode::Managed, false));
    assert_eq!(t.steam.local(), original);
    u.steam.save("slot1.sav", "u3");
    let latest = uploaded(u.sync());
    match steamcloud::poll(&t.ctx(), &t.entry()).unwrap() {
        Polled::Synced(Outcome::Pulled { id, .. }) => assert_eq!(id, latest),
        other => panic!("expected a pull, got {other:?}"),
    }
    assert_eq!(t.steam.read_save("slot1.sav").as_deref(), Some("u3"));
    let ctx = t.ctx();
    store.take();
    assert!(matches!(steamcloud::poll(&ctx, &t.entry()).unwrap(), Polled::Nothing));
    let requests = store.take();
    assert!(only_reads(&requests) && requests.iter().filter(|r| r.starts_with("list ")).count() == 1, "{requests:?}");
    t.steam.set_shared("");
    assert!(matches!(steamcloud::poll(&t.ctx(), &t.entry()).unwrap(), Polled::Demoted(_)));
    assert_eq!(t.mode(), StoreMode::Backup);
}

/// A game Steam Cloud doesn't keep (Steam has noted no cloud sync of it) is
/// managed from the start: nothing to take over from, no switch to turn
/// off. When Steam starts syncing it, it is backup only like any other.
fn without_steam_cloud(root: &Path, runner: &Path) {
    let store = Logged::default();
    let n = Device::new(root, &store, "N");
    let choice = || FoundChoice { saves: vec!["{install}/save/**".to_string()], ..Default::default() };
    let entry = steamcloud::add(&n.cfg(), ACCOUNT, OTHER, choice(), false).unwrap();
    let key = entry.key.clone();
    assert_eq!(entry.store.as_ref().unwrap().mode, StoreMode::Managed);
    let status = steamcloud::status(&n.cfg(), &entry).unwrap();
    assert_eq!((status.mode, status.settings.cloud_used, status.settings.sync_state.as_deref()), (State::Managed, false, None));
    assert_eq!((status.shown.cloud_choices, status.first.none, status.shown.syncs), (false, None, Syncs::Ludonimbus), "nothing to give back");
    let app = steamcloud::apps(&n.cfg()).into_iter().find(|a| a.appid == OTHER).unwrap();
    assert_eq!((app.state, app.shown), (State::Managed, status.shown));
    // Left alone (「不管」): nobody syncs it either, and there is no Steam
    // Cloud to give it back to.
    steamcloud::may_stop_syncing(&n.cfg(), &entry).unwrap();
    let left = games::update_game(&key, |g| {
        g.auto_sync = false;
        Ok(())
    })
    .unwrap();
    assert_eq!(steamcloud::state(&left), State::Unsynced);
    assert!(!steamcloud::gives_cloud_back(&n.cfg(), &left));
    games::update_game(&key, |g| {
        g.auto_sync = true;
        Ok(())
    })
    .unwrap();
    // It syncs both ways like a game that isn't Steam's.
    let save = n.steam.root.join("steamapps").join("common").join("Other Game").join("save").join("slot1.sav");
    write(&save, "n1");
    let sync = |d: &Device| {
        let ctx = d.ctx();
        sync::sync(&ctx, &ctx.game(&key).unwrap(), Resolution::Auto, Trigger::Passive).unwrap()
    };
    let first = uploaded(sync(&n));
    let m = Device::new(root, &store, "M");
    steamcloud::add(&m.cfg(), ACCOUNT, OTHER, choice(), false).unwrap();
    match sync(&m) {
        Outcome::Pulled { id, .. } => assert_eq!(id, first),
        other => panic!("expected a pull, got {other:?}"),
    }
    let theirs = m.steam.root.join("steamapps").join("common").join("Other Game").join("save").join("slot1.sav");
    assert_eq!(fs::read_to_string(&theirs).unwrap(), "n1");
    // What something else knows counts: a scan that found its saves in
    // Steam's cloud folder adds it backup only.
    games::remove(&key).unwrap();
    let kept = steamcloud::add(&m.cfg(), ACCOUNT, OTHER, choice(), true).unwrap();
    assert_eq!(kept.store.unwrap().mode, StoreMode::Backup);

    // Through the wrapper, without a switch to turn off or a sync of
    // Steam's to wait for.
    n.activate();
    let entry = steamcloud::take_over(&n.ctx(), &key, true).unwrap();
    let link = entry.store.clone().unwrap();
    assert_eq!((link.mode, link.wrapper, link.original_options), (StoreMode::Managed, true, None));
    let options = steam::launch_options(&n.steam.root, ACCOUNT, OTHER).unwrap().unwrap();
    assert_eq!(steam::wrapper_health(Some(&options), &key, runner), WrapperHealth::Ok);
    assert!(demoted(&entry).is_none());
    // Steam notes a cloud sync of it (the game got Steam Cloud): backup only
    // from the next look on.
    let path: Vec<&str> = ["UserLocalConfigStore", "Software", "Valve", "Steam", "apps", "2000", "cloud", "last_sync_state"].to_vec();
    let noted = vdf::set_text_value(&n.steam.local(), &path, Some("synchronized")).unwrap();
    write(&steam::localconfig_path(&n.steam.root, ACCOUNT), &noted);
    let back = demoted(&entry).expect("backup only again");
    assert_eq!(back.store.unwrap().mode, StoreMode::Backup);
    // Handed back: no launch options again, as before the wrapper.
    steamcloud::hand_back(&n.ctx(), &key).unwrap();
    assert_eq!(steam::launch_options(&n.steam.root, ACCOUNT, OTHER).unwrap(), None);
}

/// Where the saves are when nothing else knows: the files Steam notes it
/// syncs for the game (`remotecache.vdf`), here in the game's folder (the
/// user folders are this PC's own). Ludusavi's database goes first unless
/// its rules name none of those folders (another edition's), and a noted
/// file that isn't where Steam's note says counts for nothing.
fn by_steams_notes(root: &Path) {
    let store = Logged::default();
    let d = Device::new(root, &store, "S");
    let note = |appid: u32, paths: &[&str]| {
        let body: String = paths.iter().map(|p| format!("\t\"{p}\"\n\t{{\n\t\t\"root\"\t\t\"1\"\n\t\t\"size\"\t\t\"2\"\n\t}}\n")).collect();
        write(&d.steam.userdata().join(appid.to_string()).join("remotecache.vdf"), &format!("\"{appid}\"\n{{\n\t\"ChangeNumber\"\t\t\"3\"\n{body}}}\n"));
    };
    let game_dir = |name: &str| d.steam.root.join("steamapps").join("common").join(name);

    // Nothing knows the game: Steam's notes say where, for the types of
    // files Steam syncs there (the log beside them isn't a save).
    note(APPID, &["Saves/slot1.sav", "Saves/slot2.sav"]);
    for f in ["slot1.sav", "slot2.sav", "Player.log"] {
        write(&game_dir("Fake Game").join("Saves").join(f), "s");
    }
    let entry = steamcloud::add(&d.cfg(), ACCOUNT, APPID, FoundChoice::default(), false).unwrap();
    assert_eq!((entry.saves.clone(), entry.ludusavi_title.clone()), (vec!["{install}/Saves/**/*.sav".to_string()], None));
    assert_eq!(entry.store.as_ref().unwrap().mode, StoreMode::Backup);
    let (files, _) = snapshot::scan_own(&entry).unwrap();
    let mut found: Vec<String> = files.into_iter().map(|f| f.logical).collect();
    found.sort();
    assert_eq!(found, ["install/Saves/slot1.sav", "install/Saves/slot2.sav"]);

    // Ludusavi's database knows the game, but its rules name another
    // edition's folder: Steam's notes go first.
    write(&d.home.join("ludusavi").join("manifest.yaml"), "Known Game:\n  files:\n    \"<base>/OtherEdition\": {}\n  steam:\n    id: 3000\n");
    note(KNOWN, &["Profile/p.dat"]);
    write(&game_dir("Known Game").join("Profile").join("p.dat"), "p");
    let known = steamcloud::add(&d.cfg(), ACCOUNT, KNOWN, FoundChoice::default(), false).unwrap();
    assert_eq!((known.saves.clone(), known.ludusavi_title.clone()), (vec!["{install}/Profile/**/*.dat".to_string()], None));
    // Its rules name the folder Steam syncs: the database, as before.
    games::remove(&known.key).unwrap();
    write(&d.home.join("ludusavi").join("manifest.yaml"), "Known Game:\n  files:\n    \"<base>/Profile\": {}\n  steam:\n    id: 3000\n");
    let known = steamcloud::add(&d.cfg(), ACCOUNT, KNOWN, FoundChoice::default(), false).unwrap();
    assert_eq!((known.saves.is_empty(), known.ludusavi_title.as_deref()), (true, Some("Known Game")));

    // A file Steam notes in the game's folder that is kept elsewhere (Steam
    // sends that folder somewhere else on this system): nothing to go by.
    note(OTHER, &["SF_SAVE_GAME0.sav"]);
    let err = format!("{:#}", steamcloud::add(&d.cfg(), ACCOUNT, OTHER, FoundChoice::default(), false).unwrap_err());
    assert!(err.contains("save location"), "{err}");
}

/// A game Steam never synced here, which nothing else knows (another
/// edition under an app id of its own: the Asian Trails of Cold Steel III):
/// where its developer told Steam Cloud to look.
fn by_steams_settings(root: &Path) {
    let store = Logged::default();
    let d = Device::new(root, &store, "SettingsOfSteam");
    let game_dir = |name: &str| d.steam.root.join("steamapps").join("common").join(name);
    let set_up = |apps: &[(u32, &str)]| {
        let dir = d.steam.root.join("appcache");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("appinfo.vdf"), ludonimbus_core::appinfo::write_for_tests(apps)).unwrap();
    };
    let ufs = |path: &str| {
        format!(
            r#""appinfo" {{ "ufs" {{ "quota" "1000" "maxnumfiles" "10" "savefiles" {{ "0" {{ "root" "gameinstall" "path" "{path}" "pattern" "*.dat" }} }} }} }}"#
        )
    };
    let add = |appid: u32| steamcloud::add(&d.cfg(), ACCOUNT, appid, FoundChoice::default(), false);

    // A rule for this very app goes before what the database and Steam
    // say, not before what the user chose.
    let rules = r#"
- { name: Fake, steam: [1000, 1001], saves: ["{install}/ByRule/**"], exclude: ["{install}/ByRule/*.log"] }
- { name: Known, steam: [3000], ludusavi: Some Title }
"#;
    let files = [("adapters/steam-games.yaml".to_string(), rules.to_string())].into();
    ludonimbus_core::rulepack::use_for_tests(ludonimbus_core::rulepack::Pack { version: 4_000_000_000, files });
    let ruled = add(APPID).unwrap();
    assert_eq!((ruled.saves.clone(), ruled.exclude.clone()), (vec!["{install}/ByRule/**".to_string()], vec!["{install}/ByRule/*.log".to_string()]));
    games::remove(&ruled.key).unwrap();
    let chosen = FoundChoice { saves: vec!["{install}/Mine/**".into()], ..Default::default() };
    let chosen = steamcloud::add(&d.cfg(), ACCOUNT, APPID, chosen, false).unwrap();
    assert_eq!((chosen.saves.clone(), chosen.exclude.is_empty()), (vec!["{install}/Mine/**".to_string()], true));
    games::remove(&chosen.key).unwrap();
    let titled = add(KNOWN).unwrap();
    assert_eq!((titled.saves.is_empty(), titled.ludusavi_title.as_deref()), (true, Some("Some Title")));
    games::remove(&titled.key).unwrap();
    ludonimbus_core::rulepack::use_for_tests(ludonimbus_core::rulepack::Pack { version: 4_000_000_001, files: Default::default() });

    // Nothing known: said so, for the user to point at the saves.
    let done = steamcloud::add_many(&d.cfg(), &[OTHER]);
    assert!(done[0].saves_unknown && done[0].key.is_none(), "{done:?}");
    let (other, saves) = (ufs("Saves"), ufs("Profile"));
    set_up(&[(OTHER, &other), (KNOWN, &saves)]);
    // Before it ever saved. Steam Cloud will keep it, so it is backed up only.
    let entry = add(OTHER).unwrap();
    assert_eq!((entry.saves.clone(), entry.ludusavi_title.clone()), (vec!["{install}/Saves/*.dat".to_string()], None));
    assert_eq!(entry.store.as_ref().unwrap().mode, StoreMode::Backup);
    write(&game_dir("Other Game").join("Saves").join("save000.dat"), "s");
    write(&game_dir("Other Game").join("Saves").join("debug.log"), "l");
    let (files, _) = snapshot::scan_own(&entry).unwrap();
    assert_eq!(files.into_iter().map(|f| f.logical).collect::<Vec<_>>(), ["install/Saves/save000.dat"]);

    // All of a folder: not the file Steam marks it with, which is there
    // before the game ever saved.
    let all = ufs("All").replace("*.dat", "*");
    set_up(&[(OTHER, &other), (KNOWN, &saves), (APPID, &all)]);
    write(&game_dir("Fake Game").join("All").join("steam_autocloud.vdf"), "m");
    let whole = add(APPID).unwrap();
    assert_eq!(whole.saves, ["{install}/All/**"]);
    assert!(snapshot::scan_own(&whole).unwrap().0.is_empty());
    write(&game_dir("Fake Game").join("All").join("a").join("slot"), "s");
    assert_eq!(snapshot::scan_own(&whole).unwrap().0.len(), 1);

    // With Steam Cloud off, Steam won't: synced like any other game, until
    // it is on again.
    games::remove(&entry.key).unwrap();
    d.steam.set_shared(ALL_OFF);
    let entry = add(OTHER).unwrap();
    assert_eq!(entry.store.as_ref().unwrap().mode, StoreMode::Managed);
    assert!(demoted(&entry).is_none());
    d.steam.set_shared("");
    let back = demoted(&entry).expect("backup only again");
    assert_eq!(back.store.unwrap().mode, StoreMode::Backup);

    // Ludusavi's database has the game by this app id: it goes first while
    // no file says otherwise, and no more once one does.
    let manifest = |steam: &str| format!("Known Game:\n  files:\n    \"<base>/OtherEdition\": {{}}\n{steam}");
    let database = |steam: &str| write(&d.home.join("ludusavi").join("manifest.yaml"), &manifest(steam));
    database("  steam:\n    id: 3000\n");
    let known = add(KNOWN).unwrap();
    assert_eq!((known.saves.is_empty(), known.ludusavi_title.as_deref()), (true, Some("Known Game")));
    games::remove(&known.key).unwrap();
    // It has it as another edition's: what is set up for this one goes first.
    database("  id:\n    steamExtra:\n      - 3000\n  steam:\n    id: 9999\n");
    let known = add(KNOWN).unwrap();
    assert_eq!((known.saves.clone(), known.ludusavi_title.clone()), (vec!["{install}/Profile/*.dat".to_string()], None));
    games::remove(&known.key).unwrap();
    // Unless the user chose the title.
    let choice = FoundChoice { ludusavi_title: Some("Known Game".into()), ..Default::default() };
    let known = steamcloud::add(&d.cfg(), ACCOUNT, KNOWN, choice, false).unwrap();
    assert_eq!((known.saves.is_empty(), known.ludusavi_title.as_deref()), (true, Some("Known Game")));
    games::remove(&known.key).unwrap();
    database("  steam:\n    id: 3000\n");
    write(&game_dir("Known Game").join("Profile").join("p.dat"), "p");
    let known = add(KNOWN).unwrap();
    assert_eq!((known.saves.clone(), known.ludusavi_title.clone()), (vec!["{install}/Profile/*.dat".to_string()], None));
}

/// All backup only; all taken over (only with Steam Cloud off for every
/// game); all handed back.
fn batches(root: &Path) {
    let store = Logged::default();
    let d = Device::new(root, &store, "D");
    write(&d.home.join("ludusavi").join("manifest.yaml"), "Known Game:\n  steam:\n    id: 3000\n");
    let done = steamcloud::backup_all(&d.cfg());
    let by = |appid: u32| done.iter().find(|x| x.appid == appid).unwrap_or_else(|| panic!("{appid}: {done:?}")).clone();
    assert_eq!(done.len(), 3);
    // Nothing knows where the other two keep their saves.
    for appid in [APPID, OTHER] {
        assert!(by(appid).key.is_none() && by(appid).error.as_deref().is_some_and(|e| e.contains("save location")), "{done:?}");
    }
    assert_eq!((by(KNOWN).key.as_deref(), by(KNOWN).error.as_deref()), (Some("known-game"), None));
    let known = d.cfg().game("known-game").unwrap().clone();
    assert_eq!((known.ludusavi_title.as_deref(), known.store.unwrap().mode), (Some("Known Game"), StoreMode::Backup));
    // Already in the library: not added again.
    assert!(steamcloud::backup_all(&d.cfg()).iter().all(|x| x.appid != KNOWN));

    d.add();
    d.steam.save("slot1.sav", "d1");
    d.steam.set_sync_state("synchronized");
    // The game's switch off is not enough for all at once.
    d.steam.set_shared(GAME_OFF);
    assert!(format!("{:#}", steamcloud::take_over_all(&d.ctx(), true).unwrap_err()).starts_with("STEAM_CLOUD_ON:"));
    assert_eq!(d.mode(), StoreMode::Backup);
    let original = d.steam.local();
    // The account's switch off: every game that is safe to take over is.
    d.steam.set_shared(ALL_OFF);
    let done = steamcloud::take_over_all(&d.ctx(), true).unwrap();
    let by = |appid: u32| done.iter().find(|x| x.appid == appid).unwrap_or_else(|| panic!("{appid}: {done:?}"));
    assert_eq!((by(APPID).key.as_deref(), by(APPID).error.as_deref()), (Some(KEY), None));
    assert!(by(KNOWN).error.as_deref().is_some_and(|e| e.starts_with("STEAM_NOT_SYNCED:")), "{done:?}");
    assert_eq!(d.mode(), StoreMode::Managed);
    assert_eq!(d.cfg().game("known-game").unwrap().store.as_ref().unwrap().mode, StoreMode::Backup);
    assert_ne!(d.steam.local(), original);

    let done = steamcloud::hand_back_all(&d.ctx());
    assert_eq!(done.len(), 1);
    assert!(done[0].error.is_none(), "{done:?}");
    assert_eq!(d.mode(), StoreMode::Backup);
    assert_eq!(d.steam.local(), original);
}
