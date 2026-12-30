//! Games installed through Steam (docs/archive/plan-v2.md, section 8): backup only,
//! taking over from Steam Cloud, handing back. Every device has a fake
//! Steam folder of its own in a temporary folder, and the cloud is in
//! memory. One test at a time ([`bench`]), because the data directory is
//! chosen through an environment variable.

mod unreadable;

use anyhow::Result;
use ludonimbus_core::cloud::memory::Memory;
use ludonimbus_core::cloud::store::{Entry, Store};
use ludonimbus_core::cloud::{v2, Cloud, Unavailable};
use ludonimbus_core::config::{self, AppConfig, GameEntry, StoreMode};
use ludonimbus_core::games::{self, FoundChoice};
use ludonimbus_core::localapi::plugin::AppReport;
use ludonimbus_core::lockfile::FileLock;
use ludonimbus_core::played::Sitting;
use ludonimbus_core::snapshot::{self, SnapshotSummary, Trigger};
use ludonimbus_core::steam::{self, WrapperHealth};
use ludonimbus_core::steamcloud::{self, Polled, State, SteamHands};
use ludonimbus_core::sync::{self, Ctx, Kept, Outcome, Resolution, Seen, Skip, Status, Terms, WhoChanged};
use ludonimbus_core::{catchup, moment, paths, pause, state, vdf};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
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
    /// Its listings don't tell whether a file changed: each is read every time.
    without_tags: Arc<AtomicBool>,
}

impl Logged {
    fn note(&self, what: &str, path: &str) -> Result<()> {
        let request = format!("{what} {path}");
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
        (!self.without_tags.load(Ordering::Relaxed)).then(|| "steam-cloud-test".to_string())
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

    /// `sharedconfig.vdf` with `lines` in its Steam block.
    fn set_shared(&self, lines: &str) {
        let text = "\"UserRoamingConfigStore\"\n{\n\t\"Software\"\n\t{\n\t\t\"Valve\"\n\t\t{\n\t\t\t\"Steam\"\n\t\t\t{\nLINES\t\t\t}\n\t\t}\n\t}\n}\n";
        write(&steam::sharedconfig_path(&self.root, ACCOUNT), &text.replace("LINES", lines));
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

    /// Played until its save is `text`, seen from the start to the end.
    fn played(&self, text: &str) {
        self.played_asleep_for(text, Duration::ZERO);
    }

    /// The same, and the device slept for so long in the middle of it.
    fn played_asleep_for(&self, text: &str, asleep: Duration) {
        let mut sitting = Sitting::new(chrono::Utc::now());
        let at_start = sync::note_start(&self.entry(), sitting.since);
        sync::note_there(&self.ctx(), &self.entry(), at_start, &Default::default()).unwrap();
        self.steam.save("slot1.sav", text);
        sitting.slept(asleep);
        sync::note_end(&self.entry(), &sitting);
    }

    /// The same, and synced after.
    fn play(&self, text: &str) -> Outcome {
        self.played(text);
        self.sync()
    }

    /// What `sync` makes while syncing is paused: a version that waits.
    fn waits(&self, sync: impl FnOnce(&Device) -> Outcome) -> String {
        self.activate();
        pause::pause().unwrap();
        let outcome = sync(self);
        pause::resume().unwrap();
        match outcome {
            Outcome::Queued { id, .. } => id,
            other => panic!("expected it to wait, got {other:?}"),
        }
    }

    /// A sync nobody chose, started by `trigger` (the launch wrapper's).
    fn sync_as(&self, trigger: Trigger) -> Outcome {
        let ctx = self.ctx();
        sync::sync(&ctx, &ctx.game(KEY).unwrap(), Resolution::Auto, trigger).unwrap()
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
        // Where the game is in the cloud is looked up on the way, and what
        // the last session left is noted.
        noted.as_object_mut().unwrap().retain(|what, _| !["line", "pending", "watched"].contains(&what.as_str()));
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

fn head(dev: &Device) -> SnapshotSummary {
    sync::mainline_head(&dev.versions()).unwrap()
}

/// A temporary folder with the launch wrapper in it, for one test at a time:
/// the environment is the whole process's.
fn bench() -> (MutexGuard<'static, ()>, tempfile::TempDir, PathBuf) {
    static ONE: Mutex<()> = Mutex::new(());
    let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = tempfile::tempdir().unwrap();
    let runner = tmp.path().join("bin").join("ludonimbus-run.exe");
    write(&runner, "exe");
    std::env::set_var("LUDONIMBUS_RUNNER", &runner);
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
    what_was_seen(root);
    what_is_still_on_its_way(&root.join("on its way"));
    what_was_cleaned_up_since(&root.join("cleaned up"));
    what_was_given_up_for_a_version_of_1_1_1(&root.join("1.1.1"));
    what_steam_did_before_it_was_taken_over(&root.join("before it was taken over"));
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
        Ok(self.now())
    }
    fn set_cloud(&self, _account: &str, _appid: u32, on: bool) -> Result<AppReport> {
        self.called(format!("cloud {on}"))?;
        self.now.lock().unwrap().app_enabled = on;
        Ok(self.now())
    }
    fn set_launch_options(&self, _account: &str, _appid: u32, options: &str) -> Result<AppReport> {
        self.called(format!("options {options}"))?;
        if self.options_fail {
            anyhow::bail!("Steam didn't take them");
        }
        self.now.lock().unwrap().launch_options = Some(options.to_string());
        Ok(self.now())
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
    let removed: fn() = || games::remove(KEY).unwrap();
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
            assert!(matches!(d.play(progress), Outcome::Queued { .. }));
        }
        pause::resume().unwrap();
    }
    if before != Before::BackedUp {
        d.played("now");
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
    let (_one, tmp, _runner) = bench();
    for off in [false, true] {
        let (d, hands) = about_to_hand_over(tmp.path(), &format!("L-{off}"), Before::New, Way::File);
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
    d.played("later");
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

/// A pack of a version that has to wait can't be put in the queue (here
/// something is in the way of its name there). Its manifest doesn't go there
/// either: otherwise this device would be at a version that can never be
/// sent. The next sync, while syncing is paused, puts the saves here in the
/// queue.
#[test]
fn a_version_whose_pack_cannot_wait_leaves_no_manifest() {
    let (_one, tmp, _runner) = bench();
    for (n, way) in [Way::Plugin { wrapper: true }, Way::File].into_iter().enumerate() {
        let (d, hands) = about_to_hand_over(tmp.path(), &format!("Z-{n}"), Before::PlayedOn, way);
        let (then, saves) = (d.things(), snapshot::local_state(&d.entry()).unwrap().hash);
        let (staging, queue) = (paths::staging_dir(), paths::pending_dir().join(KEY));
        let manifest = |r: &str| r.strip_prefix("write games/fake-game/saves/main/").and_then(|r| r.strip_suffix(".json")).is_some_and(v2::is_snapshot_id);
        // Where the pack of the version being made would go.
        let in_the_way: Arc<Mutex<Option<PathBuf>>> = Default::default();
        let put = in_the_way.clone();
        d.store.during(nth(1, manifest), move || {
            let pack = kept_here(".zip").into_iter().find(|p| p.starts_with(&staging)).unwrap();
            let there = queue.join(pack.file_name().unwrap());
            fs::create_dir_all(&there).unwrap();
            *put.lock().unwrap() = Some(there);
        });
        d.store.fail(nth(1, manifest), Failure::Away);
        assert!(hand_over(&d.ctx(), &hands, way).is_err(), "{way:?}");
        fs::remove_dir(in_the_way.lock().unwrap().take().unwrap()).unwrap();
        let now = d.things();
        assert_eq!((&now.at, now.waiting.len()), (&then.at, 0), "{way:?}");
        pause::pause().unwrap();
        let out = d.sync_as(Trigger::Passive);
        pause::resume().unwrap();
        assert!(matches!(out, Outcome::Queued { .. }), "{way:?}: {out:?}");
        assert_eq!(sync::pending_metas(KEY).into_iter().map(|m| m.content_hash).collect::<Vec<_>>(), [saves], "{way:?}");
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

/// A version can't be sent, so its count is given back. Not when another
/// program noted a higher one meanwhile: that one has been given to other
/// saves, and taking it back would give it a second time.
#[test]
fn a_higher_count_noted_meanwhile_is_not_taken_back() {
    let (_one, tmp, _runner) = bench();
    for (n, way) in [Way::Plugin { wrapper: true }, Way::File].into_iter().enumerate() {
        for meanwhile in [false, true] {
            let (d, hands) = about_to_hand_over(tmp.path(), &format!("H-{n}-{meanwhile}"), Before::PlayedOn, way);
            let before = state::game(KEY).counter;
            // Its own count is noted by then: the other program counts on from it.
            d.store.during_upload(move || state::update_game(KEY, |g| g.counter += u64::from(meanwhile)).unwrap());
            d.store.fail(nth(1, |r| r.starts_with("upload ")), Failure::Refused);
            assert!(hand_over(&d.ctx(), &hands, way).is_err(), "{way:?}");
            let wanted = if meanwhile { before + 2 } else { before };
            assert_eq!(state::game(KEY).counter, wanted, "{way:?}, noted meanwhile: {meanwhile}");
        }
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
            *r.lock().unwrap() = Some(std::thread::spawn(|| games::remove(KEY)));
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
        *REMOVING.lock().unwrap() = Some(std::thread::spawn(|| games::remove(KEY)));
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
        *REMOVING.lock().unwrap() = Some(std::thread::spawn(|| games::remove(KEY)));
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
    // The plugin is gone once it has turned the switch off.
    let gone = FakeHands { meanwhile: Mutex::new(Some(("cloud false", || {}))), then_gone: true, ..FakeHands::new(false) };
    let err = format!("{:#}", steamcloud::take_over_through(&d.ctx(), KEY, true, &gone).unwrap_err());
    assert!(err.contains("Steam Cloud couldn't be turned on again") && err.contains("wrapper"), "{err}");
    assert_eq!(gone.calls(), ["read", "cloud false"]);
    std::env::set_var("LUDONIMBUS_RUNNER", &runner);
    // A plugin that sets launch options: Steam doesn't take them, and the
    // plugin is gone after that.
    let refused = FakeHands { options_fail: true, meanwhile: Mutex::new(Some(("options", || {}))), then_gone: true, ..FakeHands::new(true) };
    let err = format!("{:#}", steamcloud::take_over_through(&d.ctx(), KEY, true, &refused).unwrap_err());
    assert!(err.contains("Steam Cloud couldn't be turned on again") && err.contains("didn't take them"), "{err}");
    let wrapped = format!("options {}", steam::wrapper_options(&runner, KEY, USER_OPTIONS));
    assert_eq!(refused.calls(), ["read", "cloud false", wrapped.as_str()]);
    assert!(as_it_is() == before, "the game or Steam's file changed");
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
        (apps[0].key.as_deref(), apps[0].state, apps[0].sync_state.as_deref(), apps[0].cloud_enabled),
        (Some(KEY), State::Backup, Some("changesincloud"), true)
    );
    assert_eq!((apps[1].key.as_deref(), apps[1].state), (None, State::Steam));
    // `{steamuser}` is this device's Steam folder.
    assert_eq!(snapshot::local_state(&entry).unwrap().roots.get("steamuser"), Some(&a.steam.userdata()));

    a.steam.save("slot1.sav", "a1");
    let first = uploaded(a.sync());
    assert_eq!(a.files_of(&first), ["steamuser/1000/remote/slot1.sav"]);

    // B: Steam in another place, the same account. Its saves differ from
    // the cloud's, and nobody knows what they went on from: uploaded beside
    // A's, as one more newest version, without a question; none of its
    // files changes.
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

    // A's saves still are a newest version too: nothing to do, nothing
    // fetched, and the page says they are in the cloud.
    store.take();
    assert!(matches!(a.sync(), Outcome::UpToDate));
    assert_eq!(sync::check(&a.ctx(), &a.entry()).status, sync::Status::Synced);
    assert!(store.take().iter().all(|r| !r.starts_with("download ")));
    assert_eq!(a.steam.read_save("slot1.sav").as_deref(), Some("a1"));
    assert_eq!(a.steam.read_save("slot2.sav"), None);
    // Until the user asks for the cloud's.
    assert!(matches!(a.sync_with(Resolution::UseCloud(None)), Outcome::Pulled { ref id, .. } if *id == from_b));
    assert_eq!((a.steam.read_save("slot1.sav").as_deref(), a.steam.read_save("slot2.sav").as_deref()), (Some("b1"), Some("b2")));

    // B plays on, and is watched as it does: from what A's user chose, which has
    // B's own saves. Steam Cloud brings the same saves to A, which then counts as
    // synced to B's version without a transfer.
    let chosen = head(&b);
    assert_eq!((chosen.content_hash.clone(), chosen.device_name.as_str()), (b.versions().into_iter().find(|v| v.id == from_b).unwrap().content_hash, "A"));
    let next = uploaded(b.play("b1-next"));
    assert_eq!(b.versions().iter().find(|v| v.id == next).unwrap().parent, Some(chosen.id));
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

/// S, a device Ludonimbus syncs, and K, one whose saves Steam keeps, and may
/// change between two sessions.
fn synced_and_kept(root: &Path, store: &Logged) -> (Device, Device) {
    let s = synced(root, store, "Synced");
    let k = Device::new(root, store, "Kept");
    k.add();
    (s, k)
}

/// A device that Ludonimbus syncs the game on.
fn synced(root: &Path, store: &Logged, name: &str) -> Device {
    let d = Device::new(root, store, name);
    d.add();
    config::update(|c| {
        c.game_mut(KEY).unwrap().store.as_mut().unwrap().mode = StoreMode::Managed;
        Ok(())
    })
    .unwrap();
    d.steam.set_shared(GAME_OFF);
    d
}

/// A version of a game Steam Cloud keeps names the one it went on from only
/// where somebody saw it.
fn what_was_seen(root: &Path) {
    let store = Logged::default();
    let (s, k) = synced_and_kept(root, &store);
    let on = |id: &str| k.versions().into_iter().find(|v| v.id == id).unwrap().parent;
    // What S says of K's version `id`: it takes it as it starts the game, or
    // the user is asked, with it as the cloud's.
    let taken = |id: &str| match s.sync_as(Trigger::PreLaunch) {
        Outcome::Pulled { id: got, .. } => assert_eq!(got, id),
        other => panic!("expected a pull, got {other:?}"),
    };
    let asked = |id: &str| {
        match s.sync_as(Trigger::PreLaunch) {
            Outcome::Conflict { cloud, .. } => assert_eq!(cloud.id, id),
            other => panic!("expected a question, got {other:?}"),
        }
        // The user keeps S's.
        uploaded(s.sync_with(Resolution::UseLocal(None)))
    };

    // The version S's saves were first in, however often its user kept them in
    // a question since: that is the one they go on from elsewhere.
    let of_s = || {
        s.activate();
        let hash = state::game(KEY).last_synced_hash.unwrap();
        s.versions().into_iter().filter(|v| v.content_hash == hash).map(|v| v.id).min()
    };

    s.steam.save("slot1.sav", "s1");
    let s1 = uploaded(s.sync());

    // Steam brought S's saves to K, and K was seen to start with them.
    k.steam.save("slot1.sav", "s1");
    let k1 = uploaded(k.play("k1"));
    assert_eq!(on(&k1), Some(s1.clone()));
    taken(&k1);

    // S plays on. Steam doesn't bring that to K but puts back what K had
    // before: what K synced last says nothing, and nobody watched.
    s.steam.save("slot1.sav", "s2");
    let s2 = uploaded(s.sync());
    k.steam.save("slot1.sav", "s2");
    assert!(matches!(k.sync(), Outcome::UpToDate));
    k.steam.save("slot1.sav", "k1 again");
    let unseen = uploaded(k.sync());
    assert_eq!(on(&unseen), None);
    asked(&unseen);
    k.steam.save("slot1.sav", "k1 once more");
    let waited = k.waits(Device::sync);
    assert!(matches!(k.sync(), Outcome::UpToDate));
    assert_eq!(on(&waited), None, "made without the cloud");
    let s3 = asked(&waited);

    // Seen to start with saves the cloud has none of: the same.
    k.steam.save("slot1.sav", "Steam's own");
    let unknown = uploaded(k.play("on from Steam's own"));
    assert_eq!(on(&unknown), None);
    let s4 = asked(&unknown);

    // Seen to start with an older version of S's: it goes on from that one,
    // not from the newest.
    k.steam.save("slot1.sav", "s1");
    let older = uploaded(k.play("on from s1"));
    assert_eq!(on(&older), Some(s1.clone()));
    let s5 = asked(&older);
    assert!(s2 != s3 && s3 != s4 && s4 != s5);
    // Uploaded while it is played, too.
    k.steam.save("slot1.sav", "s1");
    sync::note_start(&k.entry(), chrono::Utc::now());
    k.steam.save("slot1.sav", "on from s1 again");
    let done_writing = Terms { quiet: Duration::ZERO, largest: u64::MAX };
    assert_eq!(sync::checkpoint(&k.ctx(), &k.entry(), done_writing, None).unwrap().kept, Kept::Uploaded);
    let half = head(&k).id;
    assert_eq!(on(&half), Some(s1));
    asked(&half);

    // A session whose end nobody saw says nothing of what is here later.
    k.steam.save("slot1.sav", "s2");
    let since = chrono::Utc::now();
    sync::note_start(&k.entry(), since);
    state::update_game(KEY, |g| g.watched.as_mut().unwrap().since = since - chrono::Duration::hours(1)).unwrap();
    k.steam.save("slot1.sav", "long after");
    let later = uploaded(k.sync());
    assert_eq!(on(&later), None);
    asked(&later);

    // Nor does one the process that watched it lost sight of.
    k.steam.save("slot1.sav", "s2");
    let since = chrono::Utc::now();
    sync::note_start(&k.entry(), since);
    k.steam.save("slot1.sav", "lost sight of");
    sync::note_looked(std::iter::empty());
    let lost = uploaded(k.sync());
    assert_eq!(on(&lost), None);
    asked(&lost);

    // Nor do saves that were put here while it is played: the game goes on
    // with those it has loaded.
    k.steam.save("slot1.sav", "s2");
    let since = chrono::Utc::now();
    sync::note_start(&k.entry(), since);
    sync::restore(&k.ctx(), &k.entry(), &older).unwrap();
    k.steam.save("slot1.sav", "what it had loaded");
    sync::note_end(&k.entry(), &Sitting::new(since));
    let later = uploaded(k.sync());
    assert_eq!(on(&later), None);
    asked(&later);

    // What a session left is noted as it ends, before the cloud is asked.
    // It holds for as long as the saves are that, and not for others.
    let no_cloud = |d: &Device| {
        let ctx = d.no_cloud();
        assert!(matches!(sync::sync(&ctx, &d.entry(), Resolution::Auto, Trigger::Passive).unwrap(), Outcome::NoCloud));
    };
    for steam_changes_them in [false, true] {
        // S's newest, as Steam brings it.
        k.steam.save("slot1.sav", &s.steam.read_save("slot1.sav").unwrap());
        let from = of_s();
        let since = chrono::Utc::now();
        sync::note_start(&k.entry(), since);
        k.steam.save("slot1.sav", &format!("left {steam_changes_them}"));
        sync::note_end(&k.entry(), &Sitting::new(since));
        no_cloud(&k);
        if steam_changes_them {
            k.steam.save("slot1.sav", "Steam's again");
            let later = uploaded(k.sync());
            assert_eq!(on(&later), None);
            asked(&later);
        } else {
            let later = uploaded(k.sync());
            assert_eq!(on(&later), from);
            taken(&later);
        }
    }

    // The background gives the game a moment to finish writing, and whoever
    // makes a version waits for that.
    let mut noted = String::new();
    for by_hand in [false, true] {
        k.steam.save("slot1.sav", &s.steam.read_save("slot1.sav").unwrap());
        let from = of_s();
        let since = chrono::Utc::now();
        sync::note_start(&k.entry(), since);
        k.steam.save("slot1.sav", "almost done");
        sync::note_end_soon(&k.entry(), &Sitting::new(since));
        sync::note_looked(std::iter::empty());
        std::thread::sleep(Duration::from_millis(100));
        k.steam.save("slot1.sav", &format!("noted in the background, by hand {by_hand}"));
        noted = uploaded(if by_hand { sync::backup_now(&k.ctx(), &k.entry(), "by hand").unwrap() } else { k.sync() });
        assert_eq!(on(&noted), from);
        taken(&noted);
    }

    // A game that the launch wrapper started is uploaded by the background
    // while it is played: that goes by the wrapper's marker.
    let since = chrono::Utc::now();
    sync::note_start(&k.entry(), since);
    sync::note_looked(std::iter::empty());
    let marker = catchup::marker_file(KEY);
    catchup::write_marker(&marker, "playing", Some(&Sitting::new(since))).unwrap();
    k.steam.save("slot1.sav", "the wrapper watches");
    let while_playing = uploaded(k.sync());
    assert_eq!(on(&while_playing), Some(noted));
    fs::remove_file(&marker).unwrap();

    // What is noted first counts: Steam's next change isn't what the game
    // left, whoever sees its end later.
    let since = chrono::Utc::now();
    sync::note_start(&k.entry(), since);
    k.steam.save("slot1.sav", "what the game left");
    sync::note_end(&k.entry(), &Sitting::new(since));
    k.steam.save("slot1.sav", "Steam's once more");
    sync::note_end(&k.entry(), &Sitting::new(since));
    let later = uploaded(k.sync());
    assert_eq!(on(&later), None);
    asked(&later);

    // Nothing was played yet: K is at what Steam brought, and that is noted
    // here, whatever becomes of the session.
    k.steam.save("slot1.sav", &s.steam.read_save("slot1.sav").unwrap());
    s.activate();
    let newest = state::game(KEY).last_synced_id;
    sync::note_start(&k.entry(), chrono::Utc::now());
    assert!(matches!(k.sync(), Outcome::UpToDate));
    assert_eq!(state::game(KEY).last_synced_id, newest);
    sync::note_looked(std::iter::empty());

    // A backup by hand is no different: it is backed up, and S asks.
    k.steam.save("slot1.sav", "nobody saw this one");
    let by_hand = uploaded(sync::backup_now(&k.ctx(), &k.entry(), "by hand").unwrap());
    assert_eq!(on(&by_hand), None);
    assert_eq!(sync::check(&k.ctx(), &k.entry()).status, sync::Status::Synced);
    assert_eq!(head(&k).id, by_hand);
    asked(&by_hand);

    // What this device uploaded while the game is played counts for the
    // rest of that session.
    let since = chrono::Utc::now();
    sync::note_start(&k.entry(), since);
    k.steam.save("slot1.sav", "half way");
    let half = uploaded(k.sync());
    k.steam.save("slot1.sav", "to the end");
    sync::note_end(&k.entry(), &Sitting::new(since));
    let end = uploaded(k.sync());
    assert_eq!(on(&end), Some(half));

    // S's saves are gone. The one it was at is still a newest one, and so is
    // K's: the user is shown one after the other, first the one that goes when
    // the next is made here.
    s.activate();
    let last = state::game(KEY).last_synced_id.unwrap();
    fs::remove_file(s.steam.userdata().join(APPID.to_string()).join("remote").join("slot1.sav")).unwrap();
    assert!(matches!(s.sync_as(Trigger::PreLaunch), Outcome::Conflict { local_files: 0, cloud, .. } if cloud.id == last));
    assert!(matches!(s.sync_with(Resolution::UseCloud(None)), Outcome::Pulled { id, .. } if id == last));
    assert!(matches!(s.sync_as(Trigger::PreLaunch), Outcome::Conflict { local_files: 1, cloud, .. } if cloud.id == end));
}

/// Steam is often faster than the other device's upload: K goes on from
/// saves of S that aren't in the cloud yet. K's version says what they were.
/// Once S's is there while K's still waits, K's went on from it.
fn what_is_still_on_its_way(root: &Path) {
    let store = Logged::default();
    let (s, k) = synced_and_kept(root, &store);
    s.steam.save("slot1.sav", "s1");
    uploaded(s.sync());
    let waits = |d: &Device, text: &str| d.waits(|d| d.play(text));
    let manifest =
        |id: &str| -> serde_json::Value { serde_json::from_slice(&store.inner.read(&format!("games/{KEY}/saves/main/{id}.json")).unwrap().unwrap()).unwrap() };
    let from_steam = |text: &str| k.steam.save("slot1.sav", text);

    let s2 = waits(&s, "s2");
    from_steam("s2");
    let k3 = waits(&k, "k3");
    assert!(matches!(s.sync(), Outcome::UpToDate));
    assert!(matches!(k.sync(), Outcome::UpToDate));
    let m = manifest(&k3);
    assert_eq!((m["parent"].as_str(), m["info"].get("saw")), (Some(s2.as_str()), None), "{m}");
    k.activate();
    let noted = serde_json::to_value(state::game(KEY).last_synced_knows).unwrap();
    assert_eq!(noted, m["info"]["knows"], "S's too, for when that one is cleaned up");
    assert!(matches!(s.sync_as(Trigger::PreLaunch), Outcome::Pulled { id, .. } if id == k3));

    // K's goes up first: nobody can connect the two afterwards, and S asks.
    let s4 = waits(&s, "s4");
    from_steam("s4");
    let k5 = uploaded(k.play("k5"));
    assert!(matches!(s.sync(), Outcome::Conflict { cloud, .. } if cloud.id == k5));
    let (k5, s4) = (manifest(&k5), manifest(&s4));
    assert_eq!((k5.get("parent"), &k5["info"]["saw"]), (None, &s4["contentHash"]), "{k5}");
}

/// K's newest version is cleaned up once S has it, and Steam puts older saves
/// back on K. What is played on those doesn't have it in it. Nothing in the
/// cloud tells that there was one: K counted it.
fn what_was_cleaned_up_since(root: &Path) {
    let store = Logged::default();
    let (s, k) = synced_and_kept(root, &store);
    uploaded(k.play("k1"));
    let k2 = uploaded(k.play("k2"));
    assert!(matches!(s.sync(), Outcome::Pulled { id, .. } if id == k2));
    store.inner.remove(&format!("games/{KEY}/saves/main/{k2}.json")).unwrap();
    k.steam.save("slot1.sav", "k1");
    let k3 = uploaded(k.play("on from k1"));
    assert!(matches!(s.sync_as(Trigger::PreLaunch), Outcome::Conflict { cloud, .. } if cloud.id == k3));
    assert_eq!(s.steam.read_save("slot1.sav").as_deref(), Some("k2"));
}

/// K runs 1.1.1. It puts its version on top of the newest one, whatever its
/// saves are, and doesn't say what is in it. The user of S gives up S's for
/// it. What is played on there has both sides in it then: T, which is still
/// at S's old version, isn't asked the same again.
///
/// S and T are told that it is for K's older one, whether or not K was updated
/// since. K itself, set up anew by now, isn't.
fn what_was_given_up_for_a_version_of_1_1_1(root: &Path) {
    let store = Logged::default();
    let (s, k) = synced_and_kept(root, &store);
    let t = synced(root, &store, "Third");
    let anew = synced(&root.join("anew"), &store, "Kept");
    s.steam.save("slot1.sav", "s1");
    let s1 = uploaded(s.sync());
    for d in [&t, &anew] {
        assert!(matches!(d.sync(), Outcome::Pulled { id, .. } if id == s1));
    }
    k.steam.save("slot1.sav", "k1");
    let k1 = uploaded(k.sync());
    let line = |file: &str| format!("games/{KEY}/saves/main/{file}.json");
    let read = |id: &str| -> serde_json::Value { serde_json::from_slice(&store.inner.read(&line(id)).unwrap().unwrap()).unwrap() };
    let mut made = read(&k1);
    made.as_object_mut().unwrap().remove("info");
    made["parent"] = s1.as_str().into();
    made["vv"].as_object_mut().unwrap().extend(read(&s1)["vv"].as_object().unwrap().clone());
    store.inner.write(&line(&k1), made.to_string().as_bytes()).unwrap();
    store.inner.remove(&line("index")).unwrap();

    let to_update = |d: &Device| {
        let Outcome::Conflict { cloud, older_app, .. } = d.sync_as(Trigger::PreLaunch) else { panic!("not asked") };
        let page = sync::check(&d.ctx(), &d.entry());
        assert_eq!((&cloud.id, page.status, &page.older_app), (&k1, sync::Status::Conflict, &older_app));
        older_app
    };
    assert_eq!([&s, &t, &anew].map(to_update), [Some("Kept".to_string()), Some("Kept".to_string()), None]);
    assert!(matches!(s.sync_with(Resolution::UseCloud(None)), Outcome::Pulled { id, .. } if id == k1));
    s.steam.save("slot1.sav", "s2");
    let s2 = uploaded(s.sync());
    assert!(matches!(t.sync_as(Trigger::PreLaunch), Outcome::Pulled { id, .. } if id == s2));
}

/// K is taken over from Steam while its saves aren't what it synced last:
/// that they went on from there is as little known afterwards as before.
fn what_steam_did_before_it_was_taken_over(root: &Path) {
    for steam_changes_them in [false, true] {
        let store = Logged::default();
        let (s, k) = synced_and_kept(&root.join(format!("changes them {steam_changes_them}")), &store);
        k.steam.save("slot1.sav", "k1");
        uploaded(k.sync());
        let k2 = uploaded(k.play("k2"));
        assert!(matches!(s.sync_as(Trigger::PreLaunch), Outcome::Pulled { id, .. } if id == k2));
        if steam_changes_them {
            k.steam.save("slot1.sav", "k1");
        }
        k.steam.set_sync_state("synchronized");
        k.steam.set_shared(GAME_OFF);
        k.take_over(false).unwrap();
        assert_eq!(k.versions().len(), 2, "what is here is a version already");
        k.steam.save("slot1.sav", "played on");
        let after = k.sync();
        match steam_changes_them {
            false => assert!(matches!(s.sync_as(Trigger::PreLaunch), Outcome::Pulled { id, .. } if id == uploaded(after))),
            true => {
                assert!(matches!(after, Outcome::Conflict { cloud, .. } if cloud.id == k2));
                assert!(matches!(s.sync_as(Trigger::PreLaunch), Outcome::UpToDate));
                // The user keeps K's: what is played next goes on from that.
                uploaded(k.sync_with(Resolution::UseLocal(None)));
                k.steam.save("slot1.sav", "and on");
                let on = uploaded(k.sync());
                assert!(matches!(s.sync_as(Trigger::PreLaunch), Outcome::Pulled { id, .. } if id == on));
            }
        }
    }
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
    assert_eq!((status.mode, status.synchronized, status.cloud_enabled, status.global_enabled), (State::Managed, true, false, true));
    assert_eq!(status.wrapper, Some(WrapperHealth::Ok));

    // Managed, the game syncs both ways like any other: the wrapper takes a
    // newer version before the game starts. A sync in the background (the
    // game was started without Steam) leaves it in the cloud.
    let u = Device::new(root, &store, "U");
    u.add();
    // Steam brought T's saves here, and the user plays on from them.
    u.steam.save("slot1.sav", "t1");
    let from_u = uploaded(u.play("u1"));
    assert!(matches!(t.sync(), Outcome::Skipped { why: Skip::NotByItself, ref cloud } if cloud.id == from_u));
    assert_eq!(t.steam.read_save("slot1.sav").as_deref(), Some("t1"));
    assert!(matches!(t.sync_as(Trigger::PreLaunch), Outcome::Pulled { ref id, .. } if *id == from_u));
    assert_eq!(t.steam.read_save("slot1.sav").as_deref(), Some("u1"));

    // Steam Cloud is turned on again in Steam. The next sync goes back to
    // backup only by itself and writes nothing; the wrapper stays.
    t.steam.set_shared("");
    uploaded(u.play("u2"));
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
    assert_eq!(steamcloud::recheck(&t.cfg(), &t.entry()).unwrap().map(|e| e.store.unwrap().mode), None);
    t.steam.set_shared("");
    let demoted = steamcloud::recheck(&t.cfg(), &t.entry()).unwrap().expect("Steam Cloud reads on");
    assert_eq!(demoted.store.clone().unwrap().mode, StoreMode::Backup);
    assert_eq!(t.mode(), StoreMode::Backup);
    assert!(steamcloud::recheck(&t.cfg(), &t.entry()).unwrap().is_none());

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
    let latest = uploaded(u.play("u3"));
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
    // Both went on: nothing is written, and what waits for the user is found
    // once, to be told.
    t.steam.save("slot1.sav", "mine");
    let theirs = uploaded(u.play("u4"));
    match steamcloud::poll(&t.ctx(), &t.entry()).unwrap() {
        Polled::Synced(Outcome::Conflict { cloud, .. }) => assert_eq!(cloud.id, theirs),
        other => panic!("expected a question, got {other:?}"),
    }
    assert_eq!(state::game(KEY).conflict.map(|c| c.cloud_id), Some(theirs));
    assert!(matches!(steamcloud::poll(&t.ctx(), &t.entry()).unwrap(), Polled::Nothing));
    assert_eq!(t.steam.read_save("slot1.sav").as_deref(), Some("mine"));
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
    assert_eq!((status.mode, status.cloud_used, status.sync_state.as_deref()), (State::Managed, false, None));
    let app = steamcloud::apps(&n.cfg()).into_iter().find(|a| a.appid == OTHER).unwrap();
    assert_eq!((app.state, app.cloud_used), (State::Managed, false));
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
    assert!(steamcloud::recheck(&n.cfg(), &entry).unwrap().is_none());
    // Steam notes a cloud sync of it (the game got Steam Cloud): backup only
    // from the next look on.
    let path: Vec<&str> = ["UserLocalConfigStore", "Software", "Valve", "Steam", "apps", "2000", "cloud", "last_sync_state"].to_vec();
    let noted = vdf::set_text_value(&n.steam.local(), &path, Some("synchronized")).unwrap();
    write(&steam::localconfig_path(&n.steam.root, ACCOUNT), &noted);
    let demoted = steamcloud::recheck(&n.cfg(), &entry).unwrap().expect("backup only again");
    assert_eq!(demoted.store.unwrap().mode, StoreMode::Backup);
    // Handed back: no launch options again, as before the wrapper.
    steamcloud::hand_back(&n.ctx(), &key).unwrap();
    assert_eq!(steam::launch_options(&n.steam.root, ACCOUNT, OTHER).unwrap(), None);
}

/// A device where Steam installed another game, which keeps its saves in a
/// folder of its own, with `save` as the one it has: the device, the game's
/// key and the save.
fn with_another_game(root: &Path, store: &Logged, name: &str, only_backed_up: bool, save: Option<&str>) -> (Device, String, PathBuf) {
    let d = Device::new(root, store, name);
    let file = d.steam.root.join("steamapps").join("common").join("Other Game").join("save").join("slot1.sav");
    if let Some(save) = save {
        write(&file, save);
    }
    let choice = FoundChoice { saves: vec!["{install}/save/**".to_string()], ..Default::default() };
    let game = steamcloud::add(&d.cfg(), ACCOUNT, OTHER, choice, only_backed_up).unwrap();
    assert_eq!(game.backup_only(), only_backed_up);
    (d, game.key, file)
}

/// A has come far in the game. B, which only backs it up, still has an old
/// save, and nobody can tell what that went on from. It goes up beside A's,
/// also when that takes another try, and replaces nothing before the user
/// has seen both. What they pick on A is what B gets once it is synced.
#[test]
fn an_old_save_on_a_device_that_only_backs_up_replaces_nothing() {
    let (_one, tmp, _) = bench();
    for breaks_off in [false, true] {
        let root = tmp.path().join(format!("breaks off {breaks_off}"));
        let store = Logged::default();
        let add = |name: &str, only_backed_up: bool, level: &str| with_another_game(&root, &store, name, only_backed_up, Some(level));
        let sync_with = |d: &Device, key: &str, resolution: Resolution| {
            let ctx = d.ctx();
            sync::sync(&ctx, &ctx.game(key).unwrap(), resolution, Trigger::Passive).unwrap()
        };
        let sync = |d: &Device, key: &str| sync_with(d, key, Resolution::Auto);
        // The versions of the game, whether each is a newest one, and what waits on `d`.
        let line = |d: &Device, key: &str| {
            let versions = d.ctx().cloud().unwrap().list_snapshots(key).unwrap();
            let mut all: Vec<(String, bool)> = versions.into_iter().map(|v| (v.id, v.head)).collect();
            all.sort();
            (all, sync::pending_metas(key).len())
        };

        let (a, key, far) = add("A", false, "level 90");
        let of_a = uploaded(sync(&a, &key));
        let (b, _, old) = add("B", true, "level 1");
        if breaks_off {
            store.fail(nth(1, |r| r.starts_with("upload ")), Failure::Away);
        }
        let of_b = match sync(&b, &key) {
            Outcome::Uploaded { id } if !breaks_off => id,
            Outcome::Queued { id, .. } if breaks_off => id,
            other => panic!("{other:?}"),
        };
        if breaks_off {
            assert_eq!(line(&b, &key), (vec![(of_a.clone(), true)], 1));
            assert!(matches!(sync(&b, &key), Outcome::UpToDate));
        }
        let both = (vec![(of_a.clone(), true), (of_b.clone(), true)], 0);
        assert_eq!(line(&b, &key), both);

        // Whenever each of them looks again.
        for _ in 0..2 {
            assert!(matches!(sync(&a, &key), Outcome::Conflict { cloud, older_app: None, .. } if cloud.id == of_b));
            assert!(matches!(sync(&b, &key), Outcome::UpToDate));
            assert_eq!((fs::read_to_string(&far).unwrap().as_str(), fs::read_to_string(&old).unwrap().as_str()), ("level 90", "level 1"));
            assert_eq!((line(&a, &key), line(&b, &key)), (both.clone(), both.clone()));
        }

        // A third one with other saves. The user keeps A's over those: what B
        // has wasn't shown, stays a newest version and is asked about next.
        // C says that both of them are newer than what it has.
        let (c, _, _) = add("C", true, "level 5");
        let of_c = uploaded(sync(&c, &key));
        assert!(matches!(sync(&a, &key), Outcome::Conflict { cloud, .. } if cloud.id == of_c));
        let first = uploaded(sync_with(&a, &key, Resolution::UseLocal(None)));
        let all = |newest: &[&String]| [&of_a, &of_b, &of_c, &first].map(|id| (id.clone(), newest.contains(&id))).to_vec();
        assert_eq!(line(&a, &key), (all(&[&of_b, &first]), 0));
        assert!(matches!(sync(&b, &key), Outcome::UpToDate));
        assert!(matches!(sync(&c, &key), Outcome::Skipped { why: Skip::SteamCloud, cloud } if cloud.id == first));
        assert!(matches!(sync(&a, &key), Outcome::Conflict { cloud, .. } if cloud.id == of_b));

        // The user keeps A's again. Nothing is written on B until it is synced.
        let kept = uploaded(sync_with(&a, &key, Resolution::UseLocal(None)));
        assert!(matches!(sync(&b, &key), Outcome::Skipped { why: Skip::SteamCloud, cloud } if cloud.id == kept));
        assert_eq!(fs::read_to_string(&old).unwrap(), "level 1");
        config::update(|c| {
            c.game_mut(&key).unwrap().store.as_mut().unwrap().mode = StoreMode::Managed;
            Ok(())
        })
        .unwrap();
        assert!(matches!(sync(&b, &key), Outcome::Pulled { id, .. } if id == kept));
        assert_eq!(fs::read_to_string(&old).unwrap(), "level 90");
        assert!(matches!(sync(&a, &key), Outcome::UpToDate));
        let mut line_now = all(&[]);
        line_now.push((kept, true));
        assert_eq!(line(&a, &key), (line_now, 0));
    }
}

/// A is synced and B only backs up. Both played, and nobody chose yet: the
/// cloud has two newest versions. A third device is asked as well, though
/// nothing was played there: it says that, not that both changed, and with no
/// saves at all that there are none. So does A once its own are gone; what it
/// saved last is offered first. When the user starts anew instead, what they
/// play goes on from nothing and replaces nothing.
#[test]
fn only_the_clouds_versions_went_apart() {
    let (_one, tmp, _) = bench();
    let store = Logged::default();
    let add = |name: &str, only_backed_up: bool, level: Option<&str>| with_another_game(tmp.path(), &store, name, only_backed_up, level);
    let (a, key, of_a) = add("A", false, Some("level 90"));
    let sync_with = |d: &Device, resolution: Resolution, trigger: Trigger| {
        let ctx = d.ctx();
        sync::sync(&ctx, &ctx.game(&key).unwrap(), resolution, trigger).unwrap()
    };
    // What the user is asked, wherever: the cloud's version, how many files
    // there are here, and who is said to have changed them.
    let asked = |d: &Device| {
        let page = sync::check(&d.ctx(), d.cfg().game(&key).unwrap());
        let Outcome::Conflict { cloud, local_files, local_hash, who_changed, .. } = sync_with(d, Resolution::Auto, Trigger::PreLaunch) else {
            panic!("not asked");
        };
        assert_eq!((page.status, page.who_changed, page.local_files), (Status::Conflict, Some(who_changed), local_files));
        assert_eq!(page.head.unwrap().id, cloud.id);
        assert_eq!(state::game(&key).conflict.unwrap().who_changed, who_changed);
        (Seen { cloud: cloud.id, local: local_hash }, local_files, who_changed)
    };
    let newest = |d: &Device| {
        let versions = d.ctx().cloud().unwrap().list_snapshots(&key).unwrap();
        versions.into_iter().filter(|v| v.head).map(|v| v.id).collect::<Vec<_>>()
    };

    let far = uploaded(sync_with(&a, Resolution::Auto, Trigger::SyncNow));
    let (b, _, _) = add("B", true, Some("level 50"));
    let beside = uploaded(sync_with(&b, Resolution::Auto, Trigger::SyncNow));
    let (c, _, of_c) = add("C", false, None);
    assert_eq!(newest(&c), [far.clone(), beside.clone()]);

    let (shown, files, who) = asked(&c);
    assert_eq!((&shown.cloud, files, who), (&beside, 0, WhoChanged::Cloud));
    assert!(matches!(sync_with(&c, Resolution::UseCloud(Some(shown)), Trigger::PreLaunch), Outcome::Pulled { id, .. } if id == beside));
    let (shown, files, who) = asked(&c);
    assert_eq!((&shown.cloud, files, who), (&far, 1, WhoChanged::Cloud), "what it took is no progress of its own");
    write(&of_c, "level 51");
    assert_eq!(asked(&c).2, WhoChanged::Both, "played on");

    // A made one of the two. They never were the same, so nobody can say that
    // both changed.
    let (shown, files, who) = asked(&a);
    assert_eq!((&shown.cloud, files, who), (&beside, 1, WhoChanged::Unknown));
    fs::remove_file(&of_a).unwrap();
    let (shown, files, who) = asked(&a);
    assert_eq!((&shown.cloud, files, who), (&far, 0, WhoChanged::Cloud));
    // Kept beside the two until the user has chosen: the next question is
    // about what they left in the cloud, and says that they did.
    sync::play_without(&key).unwrap();
    write(&of_a, "level 1");
    let Outcome::Conflict { cloud, who_changed, .. } = sync_with(&a, Resolution::Auto, Trigger::AutoExit) else { panic!("not asked") };
    assert_eq!((&cloud.id, who_changed), (&far, WhoChanged::Anew));
    assert_eq!(newest(&a), [far, beside]);
    let versions = a.ctx().cloud().unwrap().list_snapshots(&key).unwrap();
    assert!(versions.iter().any(|v| v.side && v.trigger == Trigger::ConflictKeep), "{versions:?}");
}

/// The page of a game that is only backed up here shows one of the cloud's
/// newest versions: the one that goes on from these saves, or is them. What
/// the user chooses there is done, though the other devices would be asked
/// about another one. So it is with files that are missing here: they are
/// written back, or given up.
#[test]
fn what_the_page_shows_can_be_chosen() {
    let (_one, tmp, _) = bench();
    let store = Logged::default();
    // The game keeps saves in a folder of its own too.
    let profile = |name: &str| tmp.path().join(format!("profile {name}"));
    let [a, b, c] = ["A", "B", "C"].map(|name| {
        let d = Device::new(tmp.path(), &store, name);
        d.add();
        write(&profile(name).join("profile.dat"), "the profile");
        games::update_game(KEY, |g| {
            g.saves.push("{profile}/**".into());
            g.roots.insert("profile".into(), profile(name).to_string_lossy().into_owned());
            Ok(())
        })
        .unwrap();
        d
    });
    let page = |d: &Device| {
        let page = sync::check(&d.ctx(), &d.entry());
        (page.status, Seen { cloud: page.head.unwrap().id, local: page.local_hash.unwrap() })
    };
    let newest = |d: &Device| d.versions().into_iter().filter(|v| v.head).map(|v| v.id).collect::<Vec<_>>();

    // B goes on from what A has, C from nothing that is in the cloud.
    a.activate();
    uploaded(a.play("a1"));
    b.activate();
    b.steam.save("slot1.sav", "a1");
    let on = uploaded(b.play("b2"));
    c.activate();
    c.steam.save("slot1.sav", "c3");
    let beside = uploaded(c.sync());
    a.activate();
    assert_eq!(newest(&a), [on.clone(), beside.clone()]);
    let (status, shown) = page(&a);
    assert_eq!((status, &shown.cloud), (Status::CloudNewer, &on));
    assert!(matches!(a.sync_with(Resolution::UseCloud(Some(shown))), Outcome::Pulled { id, .. } if id == on));
    assert_eq!((a.steam.read_save("slot1.sav").unwrap().as_str(), page(&a).0), ("b2", Status::Synced));

    // One of the folders is gone.
    let missing = || {
        fs::remove_dir_all(profile("A")).unwrap();
        let (status, shown) = page(&a);
        assert_eq!((status, &shown.cloud), (Status::SavesMissing, &on));
        Some(shown)
    };
    assert!(matches!(a.sync_with(Resolution::UseCloud(missing())), Outcome::Pulled { id, .. } if id == on));
    assert!(profile("A").join("profile.dat").is_file());
    assert_eq!(page(&a).0, Status::Synced);
    let without = uploaded(a.sync_with(Resolution::UseLocal(missing())));
    assert_eq!((page(&a).0, a.files_of(&without).len()), (Status::Synced, 1));
    assert_eq!(newest(&a), [beside, without.clone()]);

    // Chosen without saying which: what the page shows, and where that is what
    // is here already, the other one.
    c.activate();
    c.steam.save("slot1.sav", "c5");
    let beside = uploaded(c.sync());
    b.activate();
    assert_eq!((newest(&b), page(&b).1.cloud), (vec![without.clone(), beside], without.clone()));
    assert!(matches!(b.sync_with(Resolution::UseCloud(None)), Outcome::Pulled { id, .. } if id == without));
    let last = uploaded(b.sync_with(Resolution::UseLocal(None)));
    assert_eq!(newest(&b), [last]);
}

/// Tower and Laptop leave the saves to Steam, Handheld to Ludonimbus. Tower is
/// played, which a program sees, and Steam brings that to Laptop before it is in
/// the cloud. Laptop's version of it can't say whose it is. Handheld's user
/// doesn't want it and keeps level 1: a copy of that is the newest version then.
/// Tower did go on from level 1, but it is what was given up for the copy, or
/// was before it was played on. So Handheld isn't given it unasked, however
/// Tower's gets into the cloud.
#[test]
fn what_steam_spread_and_was_given_up_isnt_brought_back() {
    let (_one, tmp, _) = bench();
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Tower {
        /// Uploads after the session, as ever.
        InStep,
        /// The version made after it has to wait.
        Waits,
        /// So does the one with level 1, the first that Tower ever made: it was
        /// started once and quit again.
        BothWait,
        /// Only that one: what was played on it is here and nowhere else.
        TheFirstWaits,
        /// The cloud goes away as Tower uploads, once it has read there what
        /// Laptop made. That was in the cloud before Tower's, but not before it
        /// was played.
        WaitsHavingReadIt,
    }
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Laptop {
        /// Uploads what Steam brought.
        AsItCame,
        /// Is played on with it, and nobody sees that.
        PlayedOn,
        /// The same, seen: from saves that no version has.
        Seen,
    }
    let ways = [Tower::InStep, Tower::Waits, Tower::BothWait, Tower::TheFirstWaits, Tower::WaitsHavingReadIt];
    let all = [Laptop::AsItCame, Laptop::PlayedOn, Laptop::Seen].into_iter().flat_map(|l| ways.map(|t| (l, t)));
    // There is nothing to upload where the cloud has these very saves.
    for (then, way) in all.filter(|way| *way != (Laptop::AsItCame, Tower::WaitsHavingReadIt)) {
        println!("--- {then:?}, Tower {way:?}");
        let (root, store) = (tmp.path().join(format!("{then:?} {way:?}")), Logged::default());
        let hand = synced(&root, &store, "Handheld");
        hand.steam.save("slot1.sav", "level 1");
        uploaded(hand.sync());
        let [tower, laptop] = ["Tower", "Laptop"].map(|name| {
            let d = Device::new(&root, &store, name);
            d.add();
            d.steam.save("slot1.sav", "level 1");
            if name == "Tower" && matches!(way, Tower::BothWait | Tower::TheFirstWaits) {
                d.waits(|d| d.play("level 1"));
            } else {
                assert!(matches!(d.sync(), Outcome::UpToDate));
            }
            d
        });
        if matches!(way, Tower::Waits | Tower::BothWait) {
            tower.waits(|t| t.play("level 2"));
        } else {
            tower.activate();
            tower.played("level 2");
        }
        laptop.steam.save("slot1.sav", "level 2");
        let of_laptop = match then {
            Laptop::AsItCame => laptop.sync(),
            Laptop::PlayedOn => {
                laptop.steam.save("slot1.sav", "level 2 and a bit");
                laptop.sync()
            }
            Laptop::Seen => {
                laptop.activate();
                laptop.play("level 2 and a bit")
            }
        };
        let of_laptop = uploaded(of_laptop);
        if way == Tower::WaitsHavingReadIt {
            store.fail(nth(1, |r| r.starts_with("upload ")), Failure::Away);
            assert!(matches!(tower.sync(), Outcome::Queued { .. }));
        }

        let asked = |by: &str| match hand.sync_as(Trigger::PreLaunch) {
            Outcome::Conflict { cloud, .. } if cloud.device_name == by => cloud.id,
            other => panic!("expected a question about the saves of {by}, got {other:?}"),
        };
        assert_eq!(asked("Laptop"), of_laptop);
        uploaded(hand.sync_with(Resolution::UseLocal(None)));
        let of_tower = tower.sync();
        assert_eq!(queued(), Vec::<String>::new());
        if then == Laptop::AsItCame && matches!(way, Tower::InStep | Tower::TheFirstWaits) {
            // The cloud has these saves already, as the one given up, and newer
            // ones, which are left there. What is played on them isn't.
            let left = matches!(&of_tower, Outcome::Skipped { why: Skip::SteamCloud, cloud } if cloud.device_name == "Handheld");
            assert!(left && matches!(hand.sync_as(Trigger::PreLaunch), Outcome::UpToDate), "{of_tower:?}");
            tower.activate();
            uploaded(tower.play("level 3"));
        }
        asked("Tower");
        assert_eq!(hand.steam.read_save("slot1.sav").as_deref(), Some("level 1"));

        // They keep level 1 once more, and that is it.
        uploaded(hand.sync_with(Resolution::UseLocal(None)));
        for d in [&tower, &laptop] {
            assert!(matches!(d.sync(), Outcome::Skipped { why: Skip::SteamCloud, .. }));
        }
        assert!(matches!(hand.sync_as(Trigger::PreLaunch), Outcome::UpToDate));
    }
}

/// Level 2 gets from One, where it isn't uploaded yet, to Two, which leaves its
/// saves to Steam and is played on. Steam brings that to Three, where it is
/// played on once more, and uploaded. One's user is asked about Three's and keeps
/// level 2: the first version that has it is the one that took the place of
/// Three's. What was played on from there on Two is in what was given up for it,
/// so it doesn't replace level 2 unasked, though it did go on from it. Without
/// Three's it does.
#[test]
fn what_steam_spread_isnt_brought_back_over_the_saves_it_went_on_from() {
    let (_one, tmp, _) = bench();
    for (given_up, waits) in [(true, false), (true, true), (false, false), (false, true)] {
        println!("--- One's user gave Three's up {given_up}, Two's waits {waits}");
        let (root, store) = (tmp.path().join(format!("{given_up} {waits}")), Logged::default());
        let one = synced(&root, &store, "One");
        one.steam.save("slot1.sav", "level 1");
        uploaded(one.sync());
        let [two, three] = ["Two", "Three"].map(|name| {
            let d = Device::new(&root, &store, name);
            d.add();
            d.steam.save("slot1.sav", "level 1");
            assert!(matches!(d.sync(), Outcome::UpToDate));
            d
        });
        one.activate();
        one.played("level 2");
        two.steam.save("slot1.sav", "level 2");
        if waits {
            two.waits(|d| d.play("level 3"));
        } else {
            two.activate();
            two.played("level 3");
        }
        if given_up {
            three.steam.save("slot1.sav", "level 3 and a bit");
            uploaded(three.sync());
            assert!(matches!(one.sync(), Outcome::Conflict { cloud, .. } if cloud.device_name == "Three"));
        }
        uploaded(one.sync_with(if given_up { Resolution::UseLocal(None) } else { Resolution::Auto }));

        let out = two.sync();
        assert!(matches!(out, Outcome::Uploaded { .. } | Outcome::UpToDate), "{out:?}");
        assert_eq!(queued(), Vec::<String>::new());
        let level = match one.sync_as(Trigger::PreLaunch) {
            Outcome::Conflict { cloud, .. } if given_up && cloud.device_name == "Two" => "level 2",
            Outcome::Pulled { .. } if !given_up => "level 3",
            other => panic!("{other:?}"),
        };
        assert_eq!(one.steam.read_save("slot1.sav").as_deref(), Some(level));
    }
}

/// Steam brings what was played on Two to Three, which uploads it, and One's
/// user keeps the older saves they had. They do so once more after somebody
/// played on Three, which was seen there. Two isn't heard of until then, and only
/// the second version of what they kept is still there. What was given up for
/// the first was given up for these saves: Two's doesn't replace them unasked.
#[test]
fn what_was_given_up_for_the_same_saves_before_isnt_brought_back() {
    let (_one, tmp, _) = bench();
    for (kept_twice, waits) in [(false, false), (true, false), (true, true)] {
        println!("--- kept twice {kept_twice}, Two's waits {waits}");
        let (root, store) = (tmp.path().join(format!("{kept_twice} {waits}")), Logged::default());
        let one = synced(&root, &store, "One");
        one.steam.save("slot1.sav", "level 1");
        uploaded(one.sync());
        let [two, three] = ["Two", "Three"].map(|name| {
            let d = Device::new(&root, &store, name);
            d.add();
            d.steam.save("slot1.sav", "level 1");
            assert!(matches!(d.sync(), Outcome::UpToDate));
            d
        });
        // Nobody has level 2 in the cloud when it gets to Two.
        one.activate();
        one.played("level 2");
        two.steam.save("slot1.sav", "level 2");
        two.activate();
        two.played("level 3");
        if waits {
            two.waits(Device::sync);
        }
        let mut kept = Vec::new();
        for again in [false, true].into_iter().filter(|again| kept_twice || !again) {
            if again {
                uploaded(three.play("level 4"));
            } else {
                three.steam.save("slot1.sav", "level 3 and a bit");
                uploaded(three.sync());
            }
            assert!(matches!(one.sync(), Outcome::Conflict { cloud, .. } if cloud.device_name == "Three"));
            kept.push(uploaded(one.sync_with(Resolution::UseLocal(None))));
        }
        let newest = kept.pop().unwrap();
        for old in kept {
            sync::delete_snapshot(&one.ctx(), &one.entry(), &old).unwrap();
        }
        assert_eq!(head(&one).id, newest);

        let out = two.sync();
        assert!(matches!(out, Outcome::Uploaded { .. } | Outcome::UpToDate) && queued().is_empty(), "{out:?}");
        let Outcome::Conflict { cloud, .. } = one.sync_as(Trigger::PreLaunch) else { panic!("brought back unasked") };
        assert_eq!((cloud.device_name.as_str(), one.steam.read_save("slot1.sav").as_deref()), ("Two", Some("level 2")));
    }
}

/// Two devices are played in turn, and each goes on with the other's saves. A
/// third one that Ludonimbus syncs has the newest every time: nobody is asked,
/// and nothing goes apart.
#[test]
fn played_in_turn() {
    let (_one, tmp, _) = bench();
    /// How the saves get to the other one.
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Comes {
        /// Steam brings them once they are in the cloud.
        WithSteam,
        /// Steam brings them while they still wait for it.
        WithSteamFirst,
        /// A memory card with them moves over. Ludonimbus syncs both devices.
        OnACard,
    }
    for (comes, asleep) in [Comes::WithSteam, Comes::WithSteamFirst, Comes::OnACard].into_iter().flat_map(|c| [(c, 0), (c, 3600)]) {
        println!("--- {comes:?}, asleep for {asleep} s");
        let (root, store) = (tmp.path().join(format!("{comes:?} {asleep}")), Logged::default());
        let third = synced(&root, &store, "Third");
        let two = ["One", "Two"].map(|name| match comes {
            Comes::OnACard => synced(&root, &store, name),
            Comes::WithSteam | Comes::WithSteamFirst => {
                let d = Device::new(&root, &store, name);
                d.add();
                d
            }
        });
        let third_has = |level: usize| {
            assert!(matches!(third.sync_as(Trigger::PreLaunch), Outcome::Pulled { .. }), "level {level}");
            assert_eq!(third.steam.read_save("slot1.sav"), Some(format!("level {level}")));
            assert_eq!(third.versions().iter().filter(|v| v.head).count(), 1);
        };
        for level in 1..=10 {
            let (d, other) = (&two[level % 2], &two[(level + 1) % 2]);
            d.activate();
            if comes == Comes::OnACard {
                assert!(matches!(d.sync_as(Trigger::PreLaunch), Outcome::NothingToSave | Outcome::UpToDate));
            }
            let save = format!("level {level}");
            let play = |d: &Device| {
                d.played_asleep_for(&save, Duration::from_secs(asleep));
                d.sync()
            };
            if comes == Comes::WithSteamFirst {
                d.waits(play);
                assert!(matches!(other.sync(), Outcome::UpToDate | Outcome::NothingToSave));
            } else {
                uploaded(play(d));
            }
            other.steam.save("slot1.sav", &save);
            match level - usize::from(comes == Comes::WithSteamFirst) {
                0 => {}
                there => third_has(there),
            }
        }
        if comes == Comes::WithSteamFirst {
            assert!(matches!(two[0].sync(), Outcome::UpToDate));
            third_has(10);
        }
    }
}

/// K slept in the middle of a session, and Steam may have brought the newest
/// version meanwhile, for the game to go on with. What K left still goes on from
/// what was there as it began, so nobody is asked for that alone. But that
/// version may be in it. Where a user has given it up for the saves that K went
/// on from, K doesn't bring it back unasked. While K is awake Steam brings
/// nothing into a session: it isn't in there then, as K knew of it before.
#[test]
fn a_device_that_slept_while_steams_saves_were_played() {
    let (_one, tmp, _) = bench();
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Goes {
        /// K's version goes up at once.
        AtOnce,
        /// It waits.
        Waits,
        /// Another one waits, of a session that K was awake for.
        AfterOneThatWaits,
    }
    for (slept, goes) in [false, true].into_iter().flat_map(|s| [Goes::AtOnce, Goes::Waits, Goes::AfterOneThatWaits].map(|g| (s, g))) {
        println!("--- slept {slept}, goes {goes:?}");
        let (root, store) = (tmp.path().join(format!("{slept} {goes:?}")), Logged::default());
        let asleep = Duration::from_secs(if slept { 3600 } else { 0 });
        let (s, k) = synced_and_kept(&root, &store);
        let t = synced(&root, &store, "Third");
        s.steam.save("slot1.sav", "level 1");
        let first = uploaded(s.sync());
        assert!(matches!(t.sync(), Outcome::Pulled { id, .. } if id == first));
        k.steam.save("slot1.sav", "level 1");
        assert!(matches!(k.sync(), Outcome::UpToDate));
        // K hears of this one, and Steam hasn't brought it yet.
        uploaded(t.play("level 2, on T"));
        assert!(matches!(k.sync(), Outcome::Skipped { why: Skip::SteamCloud, .. }));

        if goes != Goes::AtOnce {
            k.waits(|k| {
                k.played_asleep_for("level 3, on K", if goes == Goes::Waits { asleep } else { Duration::ZERO });
                k.sync()
            });
        }
        assert!(matches!(s.sync_as(Trigger::PreLaunch), Outcome::Pulled { .. }));
        uploaded(sync::restore(&s.ctx(), &s.entry(), &first).unwrap());
        k.activate();
        if goes != Goes::Waits {
            k.played_asleep_for("level 4, on K", asleep);
        }
        let synced = k.sync();
        assert_eq!(matches!(synced, Outcome::UpToDate), goes == Goes::Waits, "{synced:?}");
        assert_eq!(matches!(s.sync_as(Trigger::PreLaunch), Outcome::Conflict { .. }), slept);
    }
}

/// K's user gives up what another device played, and what was played on K after
/// that: level 1 is here again. To Steam it is what it brought there last, so it
/// may still put the other's in while K sleeps, though K had known of it before it
/// was played here. What K leaves then doesn't go over that choice unasked.
#[test]
fn a_device_that_sleeps_after_its_user_went_back() {
    let (_one, tmp, _) = bench();
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Back {
        Restored,
        /// What that makes current has to wait.
        RestoredLate,
        FromAFile,
        /// The user of S goes back, and K's takes that.
        TookTheClouds,
    }
    let ways = [Back::Restored, Back::RestoredLate, Back::FromAFile, Back::TookTheClouds];
    // Whether K is looked at between that and the next session.
    for (way, looked, slept) in ways.into_iter().flat_map(|way| [(true, true), (false, true), (true, false)].map(|(l, s)| (way, l, s))) {
        println!("--- {way:?}, looked at {looked}, slept {slept}");
        let (root, store) = (tmp.path().join(format!("{way:?} {looked} {slept}")), Logged::default());
        let (s, k) = synced_and_kept(&root, &store);
        let t = synced(&root, &store, "Third");
        s.steam.save("slot1.sav", "level 1");
        let first = uploaded(s.sync());
        assert!(matches!(t.sync(), Outcome::Pulled { .. }));
        k.steam.save("slot1.sav", "level 1");
        assert!(matches!(k.sync(), Outcome::UpToDate));
        uploaded(t.play("level 2, on T"));
        assert!(matches!(k.sync(), Outcome::Skipped { why: Skip::SteamCloud, .. }));
        k.activate();
        uploaded(k.play("level 2, on K"));

        let restore = |d: &Device| sync::restore(&d.ctx(), &d.entry(), &first).unwrap();
        match way {
            Back::Restored => drop(uploaded(restore(&k))),
            Back::RestoredLate => {
                store.fail(nth(1, |r| r.starts_with("upload ")), Failure::Away);
                assert!(matches!(restore(&k), Outcome::Queued { .. }));
            }
            Back::FromAFile => {
                let game = k.entry();
                let from_a_file = || {
                    k.steam.save("slot1.sav", "level 1");
                    Ok(())
                };
                uploaded(sync::apply_external(&k.ctx(), &game, "a file", None, from_a_file).unwrap());
            }
            Back::TookTheClouds => {
                uploaded(restore(&s));
                assert!(matches!(k.sync_with(Resolution::UseCloud(None)), Outcome::Pulled { .. }));
            }
        }
        assert_eq!(k.steam.read_save("slot1.sav").as_deref(), Some("level 1"));
        if looked {
            assert!(matches!(k.sync(), Outcome::UpToDate));
        }
        let asleep = Duration::from_secs(if slept { 3600 } else { 0 });
        k.activate();
        k.played_asleep_for("level 3", asleep);
        uploaded(k.sync());
        assert_eq!(matches!(s.sync_as(Trigger::PreLaunch), Outcome::Conflict { .. }), slept);
        // They are asked once: K has progress of its own again.
        if slept {
            assert!(matches!(s.sync_with(Resolution::UseCloud(None)), Outcome::Pulled { .. }));
            assert!(matches!(k.sync(), Outcome::UpToDate));
        }
        k.activate();
        k.played_asleep_for("level 4", asleep);
        uploaded(k.sync());
        assert!(matches!(s.sync_as(Trigger::PreLaunch), Outcome::Pulled { .. }));
    }
}

/// A device that is new to the game uploads in its first session, sleeps, and
/// goes on. What it leaves goes on from that upload, which nobody chose over
/// anything: nobody is asked. Nor when the session after that begins with it.
#[test]
fn a_new_device_that_uploads_and_then_sleeps() {
    let (_one, tmp, _) = bench();
    let store = Logged::default();
    let (s, k) = synced_and_kept(tmp.path(), &store);
    uploaded(s.play("level 1"));
    k.steam.save("slot1.sav", "level 1");
    k.activate();
    let mut sitting = Sitting::new(chrono::Utc::now());
    let at_start = sync::note_start(&k.entry(), sitting.since);
    sync::note_there(&k.ctx(), &k.entry(), at_start, &Default::default()).unwrap();
    k.steam.save("slot1.sav", "level 2");
    let done_writing = Terms { quiet: Duration::ZERO, largest: u64::MAX };
    assert_eq!(sync::checkpoint(&k.ctx(), &k.entry(), done_writing, None).unwrap().kept, Kept::Uploaded);
    k.steam.save("slot1.sav", "level 3");
    sitting.slept(Duration::from_secs(3600));
    sync::note_end(&k.entry(), &sitting);
    for level in [3, 4] {
        if level == 4 {
            k.activate();
            k.played_asleep_for("level 4", Duration::from_secs(3600));
        }
        uploaded(k.sync());
        assert!(matches!(s.sync_as(Trigger::PreLaunch), Outcome::Pulled { .. }), "level {level}");
    }
}

/// Up to which version of S's own K has noted what there is in the cloud.
fn heard_of(k: &Device, s: &Device) -> u64 {
    let of_s = s.cfg().device.id;
    k.activate();
    state::game(KEY).there.line.get(&of_s)
}

/// What S makes is noted for K, whose saves Steam Cloud keeps, between the syncs
/// too ([`sync::note_there`]). It only reads, and only where that is of use.
/// Nothing changes for K, but that it is at the version Steam has brought. Not
/// while it has progress that the cloud lacks.
#[test]
fn what_others_made_is_noted_between_the_syncs() {
    let (_one, tmp, _) = bench();
    let store = Logged::default();
    let (s, k) = synced_and_kept(tmp.path(), &store);
    // What `d` asks of the cloud as it looks, by the way or as a game starts.
    let asks = |d: &Device, starts: bool| {
        let (ctx, game) = (d.ctx(), d.entry());
        let at_start = starts.then(|| sync::note_start(&game, chrono::Utc::now())).flatten();
        store.take();
        sync::note_there(&ctx, &game, at_start, &Default::default()).unwrap();
        store.take()
    };
    let looks = |d: &Device| asks(d, false);
    let nothing: [&str; 0] = [];
    let set_auto = |auto: bool| {
        config::update(|c| {
            c.game_mut(KEY).unwrap().auto_sync = auto;
            Ok(())
        })
        .unwrap();
    };
    uploaded(s.play("level 1"));
    k.steam.save("slot1.sav", "level 1");
    assert_eq!(looks(&k), nothing, "the first sync looks at more");
    assert!(matches!(k.sync(), Outcome::UpToDate));
    let one_list = ["list games/fake-game/saves/main"];
    assert_eq!([looks(&k), asks(&k, true)], [one_list, one_list], "nothing is new");
    // K is at another version since, or was updated just now: nobody has looked yet
    // whether it was chosen over others. What it is at is nothing new.
    let looked = |forget: &dyn Fn(&mut state::GameState)| {
        k.activate();
        state::update_game(KEY, forget).unwrap();
        (looks(&k), state::game(KEY).there.over_news)
    };
    assert_eq!(looked(&|g| g.there.over_news = None), (one_list.map(String::from).to_vec(), Some(false)));
    assert_eq!(looked(&|g| g.there = Default::default()), (one_list.map(String::from).to_vec(), Some(false)));

    let second = uploaded(s.play("level 2"));
    assert_eq!(looks(&s), nothing, "Ludonimbus syncs it: that is noted as it starts");
    k.activate();
    set_auto(false);
    assert_eq!(looks(&k), nothing, "synced by hand");
    set_auto(true);
    pause::pause().unwrap();
    assert_eq!(looks(&k), nothing, "paused");
    pause::resume().unwrap();
    assert_eq!(heard_of(&k, &s), 1);

    let then = k.things();
    let news = looks(&k);
    assert!(only_reads(&news), "{news:?}");
    assert_eq!(heard_of(&k, &s), 2);
    let now = k.things();
    assert_eq!((&now.in_the_cloud, &now.waiting, &now.at), (&then.in_the_cloud, &then.waiting, &then.at));
    assert_eq!(k.steam.read_save("slot1.sav").as_deref(), Some("level 1"));

    // Steam brings it. That is seen as the game starts with it.
    k.steam.save("slot1.sav", "level 2");
    assert_eq!((looks(&k), k.things().at), (one_list.map(String::from).to_vec(), then.at));
    assert_eq!((asks(&k, true), k.things().at), (one_list.map(String::from).to_vec(), Some(second)));

    // Another device that Steam keeps in step played next to it. Nobody has chosen
    // yet, and Steam brings one of the two.
    let third = uploaded(s.play("level 3"));
    let other = Device::new(tmp.path(), &store, "Kept too");
    other.add();
    uploaded(other.play("a run of its own"));
    assert_eq!(s.versions().iter().filter(|v| v.head).count(), 2);
    k.steam.save("slot1.sav", "level 3");
    asks(&k, true);
    assert_eq!((k.things().at, heard_of(&k, &s)), (Some(third), 3));

    uploaded(s.sync_with(Resolution::UseLocal(None)));
    k.activate();
    k.steam.save("slot1.sav", "level 3, and a bit");
    looks(&k);
    assert_eq!(heard_of(&k, &s), 3);
    k.waits(Device::sync);
    assert_eq!(looks(&k), nothing, "something waits");
}

/// C's user had what nobody uploaded, gave it up for what S played, and deleted
/// what was kept of it. S brings the same saves once more, so K looks that up. Once
/// it is noted it isn't read again, and once it is gone for good K forgets it. One
/// that is still beside the history needs no looking up: deleting it broke off.
#[test]
fn what_was_deleted_beside_the_history_is_read_once() {
    let (_one, tmp, _) = bench();
    let store = Logged::default();
    store.without_tags.store(true, Ordering::Relaxed);
    let (s, k) = synced_and_kept(tmp.path(), &store);
    uploaded(s.play("level 1"));
    k.steam.save("slot1.sav", "level 1");
    assert!(matches!(k.sync(), Outcome::UpToDate));
    let (c, given_up) = gave_up(tmp.path(), &store, "level 2");
    let [kept, record] = ["", "trash/"].map(|folder| format!("games/{KEY}/saves/main/{folder}{given_up}.json"));
    let was_kept = store.inner.read(&kept).unwrap().unwrap();
    sync::delete_snapshot(&c.ctx(), &c.entry(), &given_up).unwrap();

    let looks = || {
        brings(&s, "level 1");
        let (ctx, game) = (k.ctx(), k.entry());
        store.take();
        sync::note_there(&ctx, &game, None, &Default::default()).unwrap();
        let read = store.take().iter().filter(|r| **r == format!("read {record}")).count();
        (read, state::game(KEY).there.was_beside(&given_up))
    };
    assert_eq!([looks(), looks()], [(1, true), (0, true)]);
    k.activate();
    state::update_game(KEY, |g| g.there = Default::default()).unwrap();
    store.inner.write(&kept, &was_kept).unwrap();
    assert_eq!(looks(), (0, true), "it is still there");
    store.inner.remove(&kept).unwrap();
    assert_eq!(looks(), (0, true));
    sync::purge_deleted(&c.ctx(), &c.entry(), &given_up).unwrap();
    assert_eq!(looks(), (0, false));
}

/// Steam brought S's level 2 to K, which goes on from it without the cloud. C has
/// what K played there, by hand, and its user gives that up for level 2 and deletes
/// what was kept of it. S brings level 2 once more: K's saves don't go over that
/// unasked, as they may be what C's user didn't want.
#[test]
fn what_was_played_from_what_steam_brought_may_be_given_up_and_deleted() {
    let (_one, tmp, _) = bench();
    for given_up in ["level 3", "another run"] {
        let (root, store) = (tmp.path().join(given_up), Logged::default());
        let (s, k) = synced_and_kept(&root, &store);
        uploaded(s.play("level 1"));
        k.steam.save("slot1.sav", "level 1");
        assert!(matches!(k.sync(), Outcome::UpToDate));
        uploaded(s.play("level 2"));

        k.steam.save("slot1.sav", "level 2");
        k.activate();
        let sitting = Sitting::new(chrono::Utc::now());
        sync::note_start(&k.entry(), sitting.since);
        k.steam.save("slot1.sav", "level 3");
        sync::note_end(&k.entry(), &sitting);

        let (c, given_up) = gave_up(&root, &store, given_up);
        sync::delete_snapshot(&c.ctx(), &c.entry(), &given_up).unwrap();
        brings(&s, "level 2");
        uploaded(k.sync());
        assert_eq!(s.versions().iter().filter(|v| v.head).count(), 2);
        assert!(matches!(s.sync_as(Trigger::PreLaunch), Outcome::Conflict { .. }));
    }
}

/// The user of a third device had `text` there, and took the newest version instead.
/// That device, and the version kept beside the history.
fn gave_up(root: &Path, store: &Logged, text: &str) -> (Device, String) {
    let c = synced(root, store, "Third");
    c.steam.save("slot1.sav", text);
    assert!(matches!(c.sync_as(Trigger::PreLaunch), Outcome::Conflict { .. }));
    assert!(matches!(c.sync_with(Resolution::UseCloud(None)), Outcome::Pulled { .. }));
    let given_up = c.versions().into_iter().find(|v| v.side).unwrap().id;
    (c, given_up)
}

/// The user of `d` brings `text` as a file.
fn brings(d: &Device, text: &str) {
    let change = || {
        d.steam.save("slot1.sav", text);
        Ok(())
    };
    uploaded(sync::apply_external(&d.ctx(), &d.entry(), "a file", None, change).unwrap());
}

/// Steam brought K a large save that S uploaded. What K plays on from it is sent
/// without what didn't change since.
#[test]
fn what_is_played_from_a_large_save_that_steam_brought() {
    let (_one, tmp, _) = bench();
    let store = Logged::default();
    let (s, k) = synced_and_kept(tmp.path(), &store);
    let world = "a world".repeat(3 * 1024 * 1024);
    for d in [&s, &k] {
        d.steam.save("world.sav", &world);
    }
    uploaded(s.play("level 1"));
    k.steam.save("slot1.sav", "level 1");
    assert!(matches!(k.sync(), Outcome::UpToDate));
    let of_k = uploaded(k.play("level 2"));
    let made = store.inner.read(&format!("games/{KEY}/saves/main/{of_k}.json")).unwrap().unwrap();
    let made: serde_json::Value = serde_json::from_slice(&made).unwrap();
    let from_elsewhere = |file: &serde_json::Value| (file["path"].as_str().unwrap().rsplit('/').next().unwrap().to_string(), file["in"].is_string());
    let mut files: Vec<(String, bool)> = made["files"].as_array().unwrap().iter().map(from_elsewhere).collect();
    files.sort();
    assert_eq!(files, [("slot1.sav".to_string(), false), ("world.sav".to_string(), true)]);
}

/// The same as a game starts, which may save, and be over, while the cloud still
/// answers. With what the saves were as it began that doesn't matter while it
/// runs. What it left is for the sync after playing.
#[test]
fn what_others_made_is_noted_as_a_game_starts() {
    let (_one, tmp, _) = bench();
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Meanwhile {
        Nothing,
        Saves,
        SavesAndEnds,
    }
    let all = [Meanwhile::Nothing, Meanwhile::Saves, Meanwhile::SavesAndEnds].into_iter().flat_map(|m| [(m, true), (m, false)]);
    for ((meanwhile, read), brought) in all.flat_map(|way| [(way, false), (way, true)]) {
        println!("--- meanwhile {meanwhile:?}, its saves were read {read}, Steam brought level 2 {brought}");
        let (root, store) = (tmp.path().join(format!("{meanwhile:?} {read} {brought}")), Logged::default());
        let (s, k) = synced_and_kept(&root, &store);
        uploaded(s.play("level 1"));
        k.steam.save("slot1.sav", "level 1");
        assert!(matches!(k.sync(), Outcome::UpToDate));
        let second = uploaded(s.play("level 2"));
        if brought {
            k.steam.save("slot1.sav", "level 2");
        }

        k.activate();
        let (sitting, game) = (Sitting::new(chrono::Utc::now()), k.entry());
        let at_start = sync::note_start(&game, sitting.since);
        let slot = k.steam.userdata().join(APPID.to_string()).join("remote").join("slot1.sav");
        let of_it = game.clone();
        store.during_request(1, move || {
            if meanwhile != Meanwhile::Nothing {
                write(&slot, "level 3");
            }
            if meanwhile == Meanwhile::SavesAndEnds {
                sync::note_end(&of_it, &sitting);
            }
        });
        sync::note_there(&k.ctx(), &game, at_start.filter(|_| read), &Default::default()).unwrap();
        let counts = match meanwhile {
            Meanwhile::Nothing => true,
            Meanwhile::Saves => read,
            Meanwhile::SavesAndEnds => false,
        };
        assert_eq!(heard_of(&k, &s), if counts { 2 } else { 1 });
        assert_eq!(k.things().at == Some(second), counts && brought);
    }
}

/// Another program sees the game start while this one looks at the cloud, and
/// Steam has just put other saves there. Whenever that is, those are what it goes
/// on from, and not what this program has read.
#[test]
fn a_game_starts_while_the_cloud_is_looked_at() {
    let (_one, tmp, _) = bench();
    let (mut at, mut came) = (0, 0);
    loop {
        let (root, store) = (tmp.path().join(at.to_string()), Logged::default());
        let (s, k) = synced_and_kept(&root, &store);
        uploaded(s.play("level 1"));
        k.steam.save("slot1.sav", "level 1");
        assert!(matches!(k.sync(), Outcome::UpToDate));
        uploaded(s.play("level 2"));
        k.steam.save("slot1.sav", "level 2");

        k.activate();
        let (ctx, game) = (k.ctx(), k.entry());
        let (moments, starts) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
        let (slot, locks) =
            (k.steam.userdata().join(APPID.to_string()).join("remote").join("slot1.sav"), ["config.lock", "state.lock"].map(|l| k.home.join(l)));
        let (nth, has_started, played) = (moments.clone(), starts.clone(), game.clone());
        let look = || sync::note_there(&ctx, &game, None, &Default::default());
        let starts_at = move |_, _: &Path| {
            let is_free = !locks.iter().any(|lock| FileLock::is_held(lock));
            if nth.fetch_add(1, Ordering::SeqCst) >= at && is_free && !has_started.swap(true, Ordering::SeqCst) {
                write(&slot, "level 2, and a bit");
                sync::note_start(&played, chrono::Utc::now());
            }
            Ok(())
        };
        moment::watch(starts_at, look).unwrap();
        if !starts.load(Ordering::SeqCst) {
            break;
        }
        came += 1;
        let here = snapshot::local_state(&game).unwrap().hash;
        assert_eq!(state::game(KEY).watched.and_then(|w| w.before), Some(here), "at moment {at} of {}", moments.load(Ordering::SeqCst));
        at += 1;
    }
    println!("{came} moments");
    assert!(came > 10, "{came}");
}

/// The page notes it as well. Not over what another program has noted while the
/// page still read, as that knows more, nor while K has progress of its own.
#[test]
fn what_others_made_is_noted_by_the_page() {
    let (_one, tmp, _) = bench();
    let store = Logged::default();
    let (s, k) = synced_and_kept(tmp.path(), &store);
    let (s, k) = (Arc::new(s), Arc::new(k));
    let opens = || {
        let ctx = k.ctx();
        sync::check(&ctx, &ctx.game(KEY).unwrap())
    };
    uploaded(s.play("level 1"));
    k.steam.save("slot1.sav", "level 1");
    assert!(matches!(k.sync(), Outcome::UpToDate));
    uploaded(s.play("level 2"));
    assert_eq!((opens().status, heard_of(&k, &s)), (Status::CloudNewer, 2));

    uploaded(s.play("level 3"));
    let noted = Arc::new(Mutex::new(None));
    let (other_s, other_k, notes) = (s.clone(), k.clone(), noted.clone());
    store.during(nth(1, |r| r.starts_with("read ")), move || {
        uploaded(other_s.play("level 4"));
        sync::note_there(&other_k.ctx(), &other_k.entry(), None, &Default::default()).unwrap();
        *notes.lock().unwrap() = Some(state::game(KEY).there);
    });
    opens();
    assert_eq!(heard_of(&k, &s), 4);
    assert_eq!(Some(state::game(KEY).there), noted.lock().unwrap().clone());

    uploaded(s.play("level 5"));
    k.steam.save("slot1.sav", "level 4, and a bit");
    opens();
    assert_eq!(heard_of(&k, &s), 4);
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
    assert!(steamcloud::recheck(&d.cfg(), &entry).unwrap().is_none());
    d.steam.set_shared("");
    let back = steamcloud::recheck(&d.cfg(), &entry).unwrap().expect("backup only again");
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
