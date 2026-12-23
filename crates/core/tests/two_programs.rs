//! Two programs of one device that save at the same time (the window and the
//! launch wrapper, the window and its own background work), and one that is
//! ended between two of its writes: what the user set stays, and saves that
//! wait for the cloud are there once, whole.
//!
//! The second program is this test program started again
//! ([`second_program`]). Nothing in the app waits for a test: the moments
//! come from the locks the app itself takes. A program that ended before its
//! last write is also made by putting the state back as it was before it
//! ([`the_last_write_is_missing`]). Everything is in a temporary folder, and
//! the cloud is a folder in it.

mod unreadable;

use anyhow::Result;
use ludonimbus_core::cloud::local::LocalFolder;
use ludonimbus_core::cloud::store::{Entry, Store};
use ludonimbus_core::cloud::{Cloud, CloudGame};
use ludonimbus_core::config::{self, AppConfig, CloudConfig, GameEntry, PlaytimeFix};
use ludonimbus_core::lockfile::FileLock;
use ludonimbus_core::snapshot::{SnapshotSummary, Trigger};
use ludonimbus_core::sync::{self, Ctx, Foreign, LineChoice, Outcome, Resolution};
use ludonimbus_core::vv::Vv;
use ludonimbus_core::{games, paths, pause, savelib, state, steam};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use unreadable::Unreadable;

const KEY: &str = "test-game";
/// What the second program does, and the folder the two meet in.
const STEP: &str = "LUDONIMBUS_TEST_STEP";
const MEET: &str = "LUDONIMBUS_TEST_MEET";

/// Wait until `there` says so, for less than the locks of the app are
/// waited for.
fn until(what: &str, mut there: impl FnMut() -> bool) {
    let start = Instant::now();
    while !there() {
        assert!(start.elapsed() < Duration::from_secs(8), "waited too long until {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Tell the other program that this one has come so far.
fn say(what: &str) {
    fs::write(PathBuf::from(std::env::var_os(MEET).unwrap()).join(what), "").unwrap();
}

/// Wait for the other program to [`say`] so.
fn hear(what: &str) {
    let sign = PathBuf::from(std::env::var_os(MEET).unwrap()).join(what);
    until(what, || sign.exists());
}

/// How often something waited for the game while another had it: from the
/// moment it does, as [`sync::lock_game`] notes in the log.
fn waits_for_the_game() -> usize {
    let log = fs::read_to_string(paths::logs_dir().join("sync.log")).unwrap_or_default();
    log.matches(&format!("{KEY}: waiting for another sync")).count()
}

/// Another program of Ludonimbus on this device.
struct Program(Child);

impl Program {
    fn start(step: &str) -> Program {
        let exe = std::env::current_exe().unwrap();
        // It has the data folder and the meeting place from this one's
        // environment. What goes wrong in it is said on stderr.
        Program(Command::new(exe).args(["second_program", "--exact", "--nocapture"]).env(STEP, step).stdout(Stdio::null()).spawn().unwrap())
    }

    fn ends_well(mut self) {
        assert!(self.0.wait().unwrap().success());
    }

    /// Ended from outside, in the middle of whatever it does.
    fn end_now(mut self) {
        self.0.kill().unwrap();
        self.0.wait().unwrap();
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Not a test of its own: what [`Program::start`] runs.
#[test]
fn second_program() {
    let Ok(step) = std::env::var(STEP) else { return };
    match step.as_str() {
        "saves something else" => saves_something_else(),
        "after playing" => {
            sync_as(Trigger::AutoExit);
        }
        "goes to the shared line" => {
            use_line(LineChoice::Shared);
        }
        "goes to its own line" => {
            use_line(LineChoice::Independent { name: None });
        }
        "removes the game" => games::remove(KEY).unwrap(),
        other => panic!("{other}?"),
    }
}

/// A device with a game and a cloud, in a temporary folder.
struct Device {
    dir: tempfile::TempDir,
    _one: MutexGuard<'static, ()>,
}

impl Device {
    /// `alone`: new games keep a save line of this device's own.
    fn new(alone: bool) -> Device {
        // One test at a time: the environment is the whole process's.
        static ONE: Mutex<()> = Mutex::new(());
        let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let d = Device { dir: tempfile::tempdir().unwrap(), _one: one };
        for dir in [d.at("meet"), d.at("cloud")] {
            fs::create_dir_all(dir).unwrap();
        }
        std::env::set_var(MEET, d.at("meet"));
        d.set_up("home", "game", alone);
        d
    }

    /// A data folder with the game in it, for what follows.
    fn set_up(&self, home: &str, game: &str, alone: bool) {
        let exe = self.at(game).join("game.exe");
        for dir in [self.at(home), self.at(game)] {
            fs::create_dir_all(dir).unwrap();
        }
        fs::write(&exe, "exe").unwrap();
        std::env::set_var("LUDONIMBUS_HOME", self.at(home));
        config::update(|c| {
            *c = AppConfig::default();
            c.device.name = home.into();
            c.language = "en".into();
            c.cloud = CloudConfig::LocalFolder { path: self.at("cloud") };
            c.independent_saves = alone;
            c.games.push(GameEntry {
                key: KEY.into(),
                name: "Test Game".into(),
                exe: Some(exe),
                saves: vec!["{install}/save/**".into()],
                auto_sync: true,
                ..Default::default()
            });
            Ok(())
        })
        .unwrap();
    }

    /// Another device takes what the cloud has and plays on from there.
    fn another_device_plays(&self, progress: &str) {
        self.set_up("home of another", "game of another", false);
        sync_as(Trigger::SyncNow);
        let save = self.at("game of another").join("save").join("slot1.sav");
        assert!(save.is_file(), "it has the saves of the cloud");
        fs::write(save, progress).unwrap();
        assert!(matches!(sync_as(Trigger::AutoExit), Outcome::Uploaded { .. }));
        std::env::set_var("LUDONIMBUS_HOME", self.at("home"));
    }

    fn at(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn save(&self, file: &str) -> PathBuf {
        self.at("game").join("save").join(file)
    }

    fn play(&self, progress: &str) {
        fs::create_dir_all(self.at("game").join("save")).unwrap();
        fs::write(self.save("slot1.sav"), progress).unwrap();
    }

    fn cloud_goes_away(&self) {
        fs::rename(self.at("cloud"), self.at("cloud-away")).unwrap();
    }

    fn cloud_is_back(&self) {
        fs::rename(self.at("cloud-away"), self.at("cloud")).unwrap();
    }
}

fn sync_as(trigger: Trigger) -> Outcome {
    let ctx = Ctx::load().unwrap();
    let game = ctx.game(KEY).unwrap();
    sync::sync(&ctx, &game, Resolution::Auto, trigger).unwrap()
}

fn use_line(choice: LineChoice) -> Outcome {
    sync::use_line(&Ctx::load().unwrap(), &entry(), choice).unwrap()
}

/// What the background does with versions that wait.
fn upload_waiting() -> usize {
    sync::flush_pending(Ctx::load().unwrap().cloud().unwrap(), KEY).unwrap()
}

/// The versions that wait on this device, by what the queue's folder holds.
fn waiting() -> Vec<String> {
    sync::pending_metas(KEY).into_iter().map(|m| m.id).collect()
}

fn in_the_cloud() -> Vec<SnapshotSummary> {
    Ctx::load().unwrap().cloud().unwrap().list_snapshots(KEY).unwrap()
}

/// A Switch hands its progress over the local network, made from the version
/// `parent`: it waits here for the cloud. Returns the new version.
fn a_switch_hands_over(progress: &str, parent: Option<String>) -> String {
    let theirs = Foreign {
        key: KEY,
        files: &[("install/save/slot1.sav".into(), progress.into())],
        trigger: Trigger::SyncNow,
        parent,
        over_all: false,
        device: ("a-switch", "Switch"),
        platform: "console:switch",
        comment: "",
        game_version: None,
        origin: None,
    };
    sync::queue_files(&Ctx::load().unwrap().cloud().unwrap().open(KEY).unwrap(), &theirs).unwrap().id
}

/// The save in a waiting version, read from its zip.
fn save_in(id: &str) -> String {
    let zips = sync::pending_zips(KEY, id);
    assert_eq!(zips.len(), 1, "the files of {id} are all there");
    let mut zip = zip::ZipArchive::new(fs::File::open(&zips[0]).unwrap()).unwrap();
    let name = zip.file_names().find(|n| n.ends_with("slot1.sav")).unwrap().to_string();
    let mut out = String::new();
    // Reading to the end checks the file's checksum.
    zip.by_name(&name).unwrap().read_to_string(&mut out).unwrap();
    out
}

fn entry() -> GameEntry {
    config::load().unwrap().require_game(KEY).unwrap().clone()
}

/// The state is written last. `before`: as it was before the program made a
/// version, which it then ended in the middle of.
fn the_last_write_is_missing(before: state::GameState) {
    state::update_game(KEY, |g| *g = before).unwrap();
}

fn turn_backup_off() {
    games::update_game(KEY, |g| {
        g.auto_sync = false;
        Ok(())
    })
    .unwrap();
}

// ------------------------------------------------------- at the same time

/// The second program: it read the settings before the user changed them,
/// and saves others of its own after.
fn saves_something_else() {
    assert!(entry().auto_sync);
    let old = config::load().unwrap();
    say("knows the settings");
    hear("backup is off");
    assert!(old.game(KEY).unwrap().auto_sync, "what it knows is from before");
    config::update(|c| {
        say("in the middle of the settings");
        hear("go on with the settings");
        c.device.name = "Renamed".into();
        Ok(())
    })
    .unwrap();
    state::update_game(KEY, |g| {
        say("in the middle of the state");
        hear("go on with the state");
        g.cloud_def_uploaded = true;
    })
    .unwrap();
}

/// Two programs that change different settings, one of them from what it
/// read before the other's change, and each while the other is in the middle
/// of saving: every change is there afterwards, in both files.
#[test]
fn changes_of_two_programs_are_all_kept() {
    let _d = Device::new(false);
    let other = Program::start("saves something else");
    hear("knows the settings");
    turn_backup_off();
    state::update_game(KEY, |g| g.last_error = Some("noted here".into())).unwrap();
    say("backup is off");
    let more: [(&str, fn()); 2] = [
        ("settings", || {
            config::update(|c| {
                c.exit_wait_secs = 77;
                Ok(())
            })
            .unwrap()
        }),
        ("state", || state::update_game(KEY, |g| g.newer_dismissed = Some("a version".into())).unwrap()),
    ];
    for (file, save) in more {
        hear(&format!("in the middle of the {file}"));
        let here = std::thread::spawn(save);
        std::thread::sleep(Duration::from_millis(300));
        assert!(!here.is_finished(), "the {file} were written while the other program was changing them");
        say(&format!("go on with the {file}"));
        here.join().unwrap();
    }
    other.ends_well();
    let c = config::load().unwrap();
    assert_eq!((c.require_game(KEY).unwrap().auto_sync, c.device.name.as_str(), c.exit_wait_secs), (false, "Renamed", 77));
    let s = state::game(KEY);
    assert_eq!((s.last_error.as_deref(), s.cloud_def_uploaded, s.newer_dismissed.as_deref()), (Some("noted here"), true, Some("a version")));
}

// ------------------------------------------------ ended between two writes

/// The only version that waits, after the program that made it ended before
/// it was done: it is found, it is whole, and however often the sync is done
/// again, with the cloud away and once it is back, it stays one version and
/// goes up once.
fn stays_one(d: &Device, progress: &str) {
    let first = waiting();
    assert_eq!(first.len(), 1);
    assert_eq!(save_in(&first[0]), progress);
    for _ in 0..2 {
        sync_as(Trigger::SyncNow);
        assert_eq!(waiting(), first, "the same saves wait a second time");
    }
    assert_eq!(state::game(KEY).pending, first, "the game page says what waits");
    d.cloud_is_back();
    let before = in_the_cloud().len();
    assert_eq!(upload_waiting(), 1);
    for _ in 0..2 {
        assert_eq!(upload_waiting(), 0);
        assert!(matches!(sync_as(Trigger::SyncNow), Outcome::UpToDate));
    }
    let there = in_the_cloud();
    assert_eq!(there.len(), before + 1, "{there:#?}");
    assert!(there.iter().any(|s| s.id == first[0] && s.head));
    assert!(waiting().is_empty() && state::game(KEY).pending.is_empty());
}

/// The first version of a game, made while the cloud is away, is noted in
/// three places: the game's save line in the settings, the version in the
/// queue, and what waits in the state. The program ends before the third,
/// and the user turned backup off meanwhile.
#[test]
fn ended_before_the_state_was_written() {
    let d = Device::new(true);
    d.play("v1");
    d.cloud_goes_away();
    let lock = |file: PathBuf| FileLock::acquire(&file.with_extension("lock"), Duration::from_secs(5)).unwrap();
    let settings = lock(paths::config_file());
    let other = Program::start("after playing");
    until("it noted that the cloud is away", || state::game(KEY).last_error.is_some());
    let state_file = lock(paths::state_file());
    assert!(waiting().is_empty());
    drop(settings);
    until("the version is in the queue", || !waiting().is_empty());
    turn_backup_off();
    other.end_now();
    drop(state_file);

    let g = entry();
    assert!(!g.auto_sync, "backup stays off");
    assert!(g.line.is_some(), "and the line the other program noted stays too");
    stays_one(&d, "v1");
    assert!(!entry().auto_sync);
}

/// The same for a game with a version in the cloud before. `listed`: as a
/// program left it that wrote the state twice, first that the version waits,
/// then that the saves here are that version, and ended between the two.
#[test]
fn ended_after_a_version_before_this_one() {
    for listed in [false, true] {
        let d = Device::new(false);
        d.play("v1");
        assert!(matches!(sync_as(Trigger::AutoExit), Outcome::Uploaded { .. }));
        d.play("v2");
        d.cloud_goes_away();
        let before = state::game(KEY);
        let Outcome::Queued { id, .. } = sync_as(Trigger::AutoExit) else { panic!("it waits") };
        the_last_write_is_missing(state::GameState { pending: if listed { vec![id] } else { Vec::new() }, ..before });
        stays_one(&d, "v2");
    }
}

/// Played on after that: the version that waited goes up, and the saves made
/// since are the next one, without a question whose saves to keep.
#[test]
fn playing_on_after_that_asks_nothing() {
    let d = Device::new(false);
    d.play("v1");
    sync_as(Trigger::AutoExit);
    d.play("v2");
    d.cloud_goes_away();
    let before = state::game(KEY);
    sync_as(Trigger::AutoExit);
    the_last_write_is_missing(before);
    d.cloud_is_back();
    // The app starts again, and its background looks at what waits.
    assert_eq!(upload_waiting(), 1);
    d.play("v3");
    let out = sync_as(Trigger::AutoExit);
    assert!(matches!(out, Outcome::Uploaded { .. }), "{out:?}");
    let there = in_the_cloud();
    assert_eq!((there.len(), there.iter().filter(|s| s.head).count()), (3, 1), "{there:#?}");
}

/// Played on while the cloud is still away: the new saves wait as a version
/// of their own after the one that wasn't noted, not in its place.
#[test]
fn playing_on_without_the_cloud_is_another_version() {
    for version_before in [false, true] {
        let d = Device::new(false);
        if version_before {
            d.play("v0");
            sync_as(Trigger::AutoExit);
        }
        d.play("v1");
        d.cloud_goes_away();
        let before = state::game(KEY);
        sync_as(Trigger::AutoExit);
        the_last_write_is_missing(before);
        d.play("v2");
        sync_as(Trigger::AutoExit);
        let both = waiting();
        assert_eq!(both.iter().map(|id| save_in(id)).collect::<Vec<_>>(), ["v1", "v2"]);
        d.cloud_is_back();
        assert_eq!(upload_waiting(), 2);
        assert!(matches!(sync_as(Trigger::SyncNow), Outcome::UpToDate));
        let there = in_the_cloud();
        assert_eq!(there.iter().filter(|s| s.head).map(|s| s.id.as_str()).collect::<Vec<_>>(), [both[1].as_str()], "{there:#?}");
    }
}

/// A version went up, and the program ended while taking it out of the
/// queue: it goes up as the same one again, or, when only the state still
/// has it, the game page doesn't show it as waiting for ever.
#[test]
fn ended_while_a_version_left_the_queue() {
    let d = Device::new(false);
    d.play("v1");
    d.cloud_goes_away();
    let Outcome::Queued { id, .. } = sync_as(Trigger::AutoExit) else { panic!("it waits") };
    let queue = paths::pending_dir().join(KEY);
    let files: Vec<(PathBuf, Vec<u8>)> = fs::read_dir(&queue).unwrap().flatten().map(|e| (e.path(), fs::read(e.path()).unwrap())).collect();
    d.cloud_is_back();
    assert_eq!(upload_waiting(), 1);
    for still_there in [files, Vec::new()] {
        state::update_game(KEY, |g| g.pending = vec![id.clone()]).unwrap();
        for (file, content) in &still_there {
            fs::write(file, content).unwrap();
        }
        assert!(matches!(sync_as(Trigger::SyncNow), Outcome::UpToDate));
        assert!(waiting().is_empty() && state::game(KEY).pending.is_empty());
        assert_eq!(in_the_cloud().iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), [id.as_str()]);
    }
}

/// Run `step` in the second program, and end it between two of its writes:
/// the settings (written once `settings` says so) and the state (`state`),
/// whichever of them it writes first.
fn ended_between(step: &str, settings: impl Fn(&AppConfig) -> bool, state: impl Fn(&state::GameState) -> bool) {
    let lock = |file: PathBuf| FileLock::acquire(&file.with_extension("lock"), Duration::from_secs(5)).unwrap();
    let settings = || config::load().is_ok_and(|c| settings(&c));
    let state = || state(&state::game(KEY));
    let held = lock(paths::config_file());
    let other = Program::start(step);
    let start = Instant::now();
    while !state() && start.elapsed() < Duration::from_secs(6) {
        std::thread::sleep(Duration::from_millis(5));
    }
    if state() {
        other.end_now();
        drop(held);
        assert!(!settings());
        return;
    }
    // It waits for the settings with the state still to come.
    let state_file = lock(paths::state_file());
    drop(held);
    until("the settings are written", settings);
    other.end_now();
    drop(state_file);
    assert!(!state());
}

/// As 1.1 does on the way to another line: there this device counts its
/// versions from one again. What it has there then looks like a part of what
/// the line it left has.
fn counts_from_one() {
    state::update_game(KEY, |g| g.counter = 0).unwrap();
}

/// Played here, and synced. The saves there are after it.
fn play_on(d: &Device, progress: &[&str]) {
    for p in progress {
        d.play(p);
        assert!(matches!(sync_as(Trigger::AutoExit), Outcome::Uploaded { .. }));
    }
}

/// A device goes back from a save line of its own to the one the others are
/// on, where the saves are others: the user is asked whose to keep. Ended on
/// the way there, the saves here are not replaced without that question; nor
/// are those made after that while the cloud is away (`played_on`).
#[test]
fn ended_on_the_way_to_the_shared_line() {
    for played_on in [false, true] {
        let d = Device::new(false);
        play_on(&d, &["v1", "v2", "v3"]);
        counts_from_one();
        use_line(LineChoice::Independent { name: None });
        d.another_device_plays("theirs");
        play_on(&d, &["mine"]);

        let there = |c: &AppConfig| c.game(KEY).is_some_and(|g| g.line.as_deref() == Some("main"));
        ended_between("goes to the shared line", there, |g| g.last_synced_id.is_none());
        if played_on {
            d.cloud_goes_away();
            d.play("mine, later");
            assert!(matches!(sync_as(Trigger::AutoExit), Outcome::Queued { .. }));
            d.cloud_is_back();
        }
        let out = sync_as(Trigger::PreLaunch);
        let mine = if played_on { "mine, later" } else { "mine" };
        assert_eq!(fs::read_to_string(d.save("slot1.sav")).unwrap(), mine, "replaced without a question: {out:?}");
        assert!(matches!(use_line(LineChoice::Shared), Outcome::Conflict { .. }));
    }
}

/// The other way: the line of its own goes on with the saves that are here.
/// Ended on the way there, they are not replaced by those it left there.
#[test]
fn ended_on_the_way_to_its_own_line() {
    let d = Device::new(false);
    play_on(&d, &["v1"]);
    counts_from_one();
    use_line(LineChoice::Independent { name: None });
    play_on(&d, &["of its own 1", "of its own 2", "of its own 3"]);
    counts_from_one();
    assert!(matches!(use_line(LineChoice::Shared), Outcome::Conflict { .. }));
    sync::sync(&Ctx::load().unwrap(), &entry(), Resolution::UseLocal(None), Trigger::Manual).unwrap();
    play_on(&d, &["now"]);

    let there = |c: &AppConfig| c.game(KEY).is_some_and(|g| g.line.as_deref().is_some_and(|l| l.starts_with("solo-")));
    ended_between("goes to its own line", there, |g| g.last_synced_id.is_none());
    let now = || fs::read_to_string(d.save("slot1.sav")).unwrap();
    let out = sync_as(Trigger::PreLaunch);
    assert_eq!(now(), "now", "replaced without a question: {out:?}");
    use_line(LineChoice::Independent { name: None });
    assert_eq!(now(), "now");
    assert!(matches!(sync_as(Trigger::PreLaunch), Outcome::UpToDate));
}

/// A game is removed, and the program ends in the middle of it. Added again
/// later, with the saves of another start, it has synced nothing yet: the
/// user is asked, and those saves don't go over the ones in the cloud.
#[test]
fn ended_while_a_game_was_removed() {
    let d = Device::new(false);
    d.play("v1");
    sync_as(Trigger::AutoExit);
    let game = entry();
    ended_between("removes the game", |c| c.game(KEY).is_none(), |g| g.last_synced_id.is_none());
    if config::load().unwrap().game(KEY).is_some() {
        // Still there: it goes on as before, until it is removed again.
        assert!(matches!(sync_as(Trigger::PreLaunch), Outcome::UpToDate));
        games::remove(KEY).unwrap();
    }
    config::update(|c| {
        c.games.push(game);
        Ok(())
    })
    .unwrap();
    d.play("another start");
    let out = sync_as(Trigger::AutoExit);
    assert!(matches!(out, Outcome::Conflict { .. }), "{out:?}");
}

/// Files of the version before that are not among the saves here (a restore
/// left them out) went along into the version made. That is still known
/// after the program that made it ended: the next one has them too.
#[test]
fn files_that_are_not_here_still_go_along() {
    const ELSEWHERE: &str = "install/save/slot2.sav";
    let d = Device::new(false);
    d.play("v1");
    fs::write(d.save("slot2.sav"), "elsewhere").unwrap();
    let Outcome::Uploaded { id } = sync_as(Trigger::AutoExit) else { panic!("it goes up") };
    fs::remove_file(d.save("slot2.sav")).unwrap();
    state::update_game(KEY, |g| g.left_out = Some(state::LeftOut { of: id, paths: vec![ELSEWHERE.into()] })).unwrap();
    d.play("v2");
    d.cloud_goes_away();
    let before = state::game(KEY);
    sync_as(Trigger::AutoExit);
    the_last_write_is_missing(before);
    d.cloud_is_back();
    assert_eq!(upload_waiting(), 1);
    d.play("v3");
    let Outcome::Uploaded { id } = sync_as(Trigger::AutoExit) else { panic!("it goes up") };
    let newest = Ctx::load().unwrap().cloud().unwrap().get_meta(KEY, &id).unwrap();
    assert!(newest.files.iter().any(|f| f.path == ELSEWHERE), "{:?}", newest.files);
}

// ------------------------------------------- what is still the user's to say

/// The game was added anew, or started over in another folder, while a
/// version waits: the saves there are another start, not what came after that
/// version. The user is asked whose to keep, as ever.
#[test]
fn saves_of_another_start_are_asked_about() {
    for (anew, version_before) in [(true, false), (true, true), (false, false), (false, true)] {
        let d = Device::new(false);
        if version_before {
            d.play("v0");
            sync_as(Trigger::AutoExit);
        }
        d.play("v1");
        d.cloud_goes_away();
        assert!(matches!(sync_as(Trigger::AutoExit), Outcome::Queued { .. }));
        if anew {
            let game = entry();
            games::remove(KEY).unwrap();
            config::update(|c| {
                c.games.push(game);
                Ok(())
            })
            .unwrap();
        } else {
            state::update_game(KEY, |g| *g = state::GameState { pending: g.pending.clone(), ..Default::default() }).unwrap();
        }
        d.play("another start");
        d.cloud_is_back();
        assert_eq!(upload_waiting(), 1);
        let out = sync_as(Trigger::AutoExit);
        assert!(matches!(out, Outcome::Conflict { .. }), "added anew: {anew}, a version before: {version_before}: {out:?}");
    }
}

/// Another device went on from the same version meanwhile: whose saves to
/// keep is asked, however this device came to know that it is at its own.
#[test]
fn saves_of_another_device_are_asked_about() {
    let d = Device::new(false);
    d.play("v1");
    sync_as(Trigger::AutoExit);
    d.another_device_plays("theirs");
    d.play("v2");
    d.cloud_goes_away();
    let before = state::game(KEY);
    sync_as(Trigger::AutoExit);
    the_last_write_is_missing(before);
    d.cloud_is_back();
    let out = sync_as(Trigger::AutoExit);
    assert!(matches!(out, Outcome::Conflict { .. }), "{out:?}");
    assert_eq!(fs::read_to_string(d.save("slot1.sav")).unwrap(), "v2");
    assert_eq!(in_the_cloud().iter().filter(|s| s.head).count(), 2, "both are in the cloud");
}

/// What waits is listed for the game page also when it is no new progress of
/// this device: the saves of a conflict, kept beside the history until the
/// user has chosen, and files another device handed over (a Switch's, say).
#[test]
fn whatever_waits_is_listed() {
    let d = Device::new(false);
    d.play("v1");
    sync_as(Trigger::AutoExit);
    d.another_device_plays("theirs");
    d.play("v2");
    let (tell, told) = std::sync::mpsc::channel();
    let look = move || tell.send((waiting(), state::game(KEY).pending)).unwrap();
    let out = sync::sync(&d.with("upload", look), &entry(), Resolution::Auto, Trigger::AutoExit).unwrap();
    assert!(matches!(out, Outcome::Conflict { .. }), "{out:?}");
    let (there, listed) = told.try_recv().unwrap();
    assert_eq!((there.len(), &listed), (1, &there));

    let made = a_switch_hands_over("from a Switch", None);
    assert_eq!((waiting(), state::game(KEY).pending), (vec![made.clone()], vec![made]));
}

/// What a Switch played on from the version this device is at isn't this
/// device's, though it waits here: a sync takes it over. Were this device
/// noted as being at it, its own older saves would count as played since, and
/// go up over the Switch's progress without a question.
#[test]
fn handed_over_saves_are_not_made_here() {
    let d = Device::new(false);
    d.play("v1");
    let Outcome::Uploaded { id } = sync_as(Trigger::AutoExit) else { panic!("it goes up") };
    for progress in ["further", "further still"] {
        a_switch_hands_over(progress, Some(id.clone()));
    }
    let at = state::game(KEY).last_synced_id;
    assert_eq!(upload_waiting(), 2);
    assert_eq!((at, state::game(KEY).last_synced_id), (Some(id.clone()), Some(id)));
    sync_as(Trigger::SyncNow);
    let heads: Vec<String> = in_the_cloud().into_iter().filter(|s| s.head).map(|s| s.device_name).collect();
    assert_eq!(heads, ["Switch"], "the older saves here went over the Switch's");
}

/// Saves that wait already in a version that was never noted are that one
/// only while it follows what they were played on from. By now this device is
/// at another's version, which the waiting one knows nothing of: they become
/// a version that does, or they would stand beside it, and the user had to
/// choose between the two.
#[test]
fn saves_that_wait_follow_what_this_device_is_at() {
    let d = Device::new(false);
    d.play("mine");
    d.cloud_goes_away();
    let before = state::game(KEY);
    assert!(matches!(sync_as(Trigger::AutoExit), Outcome::Queued { .. }));
    the_last_write_is_missing(before);
    let theirs: Vv = serde_json::from_value(serde_json::json!({ "another": 3 })).unwrap();
    state::update_game(KEY, |g| {
        g.last_synced_id = Some("theirs".into());
        g.last_synced_hash = Some("theirs".into());
        g.last_synced_vv = theirs.clone();
    })
    .unwrap();
    let Outcome::Queued { id, .. } = sync_as(Trigger::AutoExit) else { panic!("it waits") };
    assert_eq!((waiting().len(), save_in(&id).as_str()), (2, "mine"));
    assert!(state::game(KEY).last_synced_vv.contains(&theirs), "it follows the other device's");
}

/// A backup made by hand is a version of its own, also of saves that wait
/// already.
#[test]
fn a_backup_by_hand_is_its_own() {
    let d = Device::new(false);
    d.play("v1");
    d.cloud_goes_away();
    let before = state::game(KEY);
    sync_as(Trigger::AutoExit);
    the_last_write_is_missing(before);
    let ctx = Ctx::load().unwrap();
    sync::backup_now(&ctx, &entry(), "before the boss").unwrap();
    let waiting = sync::pending_metas(KEY);
    assert_eq!((waiting.len(), waiting[1].comment.as_str()), (2, "before the boss"));
}

// ------------------------------------------------- while the cloud is read

type Change = Box<dyn FnOnce() + Send>;

/// The cloud's folder, with something that happens here while it is read
/// (`at`: "list") or written ("upload").
struct Meanwhile {
    cloud: LocalFolder,
    at: &'static str,
    change: Mutex<Option<Change>>,
}

impl Meanwhile {
    fn now(&self, at: &str) {
        if at != self.at {
            return;
        }
        let change = self.change.lock().unwrap().take();
        if let Some(change) = change {
            change();
        }
    }
}

impl Device {
    /// The device as it is now, for a sync in which `change` happens.
    fn with(&self, at: &'static str, change: impl FnOnce() + Send + 'static) -> Ctx {
        let store = Meanwhile { cloud: LocalFolder::new(self.at("cloud")), at, change: Mutex::new(Some(Box::new(change))) };
        let cfg = config::load().unwrap();
        let cloud = Cloud::new(Box::new(store), &cfg.device.id, &cfg.device.name);
        Ctx::with_cloud(cfg, cloud)
    }
}

impl Store for Meanwhile {
    fn kind(&self) -> &'static str {
        "test"
    }
    fn label(&self) -> String {
        String::new()
    }
    fn check(&self) -> Result<()> {
        self.cloud.check()
    }
    fn list(&self, dir: &str) -> Result<Vec<Entry>> {
        self.now("list");
        self.cloud.list(dir)
    }
    fn read(&self, path: &str) -> Result<Option<Vec<u8>>> {
        self.cloud.read(path)
    }
    fn download(&self, path: &str, dest: &Path) -> Result<()> {
        self.cloud.download(path, dest)
    }
    fn write(&self, path: &str, data: &[u8]) -> Result<()> {
        self.cloud.write(path, data)
    }
    fn upload(&self, path: &str, src: &Path) -> Result<()> {
        self.now("upload");
        self.cloud.upload(path, src)
    }
    fn remove(&self, path: &str) -> Result<()> {
        self.cloud.remove(path)
    }
}

/// The library is read from the cloud in the background, which takes a while
/// with a slow one. What another device set for a game is taken over where
/// this one has nothing; not over what the user sets here meanwhile.
#[test]
fn what_is_set_while_the_library_is_read_stays() {
    const OTHER: &str = "other-game";
    let d = Device::new(false);
    config::update(|c| {
        c.games.push(GameEntry { key: OTHER.into(), name: "Other Game".into(), ..Default::default() });
        Ok(())
    })
    .unwrap();
    let now = chrono::Utc::now();
    let fix = |whose: &str, at| PlaytimeFix { excluded: vec![whose.to_string()], at: Some(at), ..Default::default() };
    let ctx = Ctx::load().unwrap();
    for key in [KEY, OTHER] {
        let theirs = GameEntry {
            game: Some("theirs".into()),
            playtime_fix: fix("theirs", now - chrono::Duration::hours(1)),
            ..ctx.cfg.require_game(key).unwrap().clone()
        };
        ctx.cloud().unwrap().put_game(&CloudGame::from(&theirs)).unwrap();
    }

    // The settings as they are when the reading begins.
    let cfg = config::load().unwrap();
    let change = move || {
        games::update_game(KEY, |g| {
            g.game = Some("mine".into());
            g.playtime_fix = fix("mine", now);
            Ok(())
        })
        .unwrap();
    };
    savelib::refresh(&cfg, d.with("list", change).cloud().unwrap()).unwrap();

    let after = config::load().unwrap();
    let set = |key: &str| {
        let g = after.require_game(key).unwrap();
        (g.game.clone().unwrap_or_default(), g.playtime_fix.excluded.join(","))
    };
    assert_eq!(set(OTHER), ("theirs".into(), "theirs".into()), "nothing was set here: the other device's is taken over");
    assert_eq!(set(KEY), ("mine".into(), "mine".into()), "what the user just set stays");
}

// ------------------------------------------------- sent by another program

/// How often the version `id` went up from this device, as the log notes it.
fn went_up(id: &str) -> usize {
    let log = fs::read_to_string(paths::logs_dir().join("sync.log")).unwrap_or_default();
    log.matches(&format!("{KEY}: uploaded {id} ")).count()
}

/// Another program sends the version `id` that waits here, and takes it off
/// the queue.
fn sends(id: &str) -> Result<()> {
    let version = sync::pending_metas(KEY).into_iter().find(|m| m.id == id).unwrap();
    sync::upload_pending(Ctx::load()?.cloud()?, &version)?;
    sync::drop_pending(&version)
}

/// Two versions wait. While the first goes up, a program that doesn't wait
/// for the game (an older Ludonimbus) sends the second: it isn't sent
/// again, and that is no error.
#[test]
fn a_version_another_program_sent_is_passed_over() {
    let d = Device::new(false);
    play_on(&d, &["v1"]);
    let mine = d.plays_while(Away::Offline, &["v2", "v3"]);
    let second = mine[1].clone();
    // On this thread, which has the game already: it doesn't wait for it.
    let ctx = d.with("upload", move || sends(&second).unwrap());
    sync::flush_pending(ctx.cloud().unwrap(), KEY).unwrap();
    assert_eq!((went_up(&mine[0]), went_up(&mine[1])), (1, 1));
    assert_eq!((waiting(), heads()), (vec![], vec![mine[1].clone()]));
    assert!(matches!(sync_as(Trigger::AutoExit), Outcome::UpToDate));
}

/// A version is sent on its own (a conversion, a shared save) while another
/// program has the game and sends what waits, this version too. When its
/// turn comes there is nothing left to send, and that is no error.
#[test]
fn a_version_sent_while_waiting_for_the_game_is_passed_over() {
    let d = Device::new(false);
    play_on(&d, &["v1"]);
    let id = d.plays_while(Away::Offline, &["v2"]).remove(0);
    let (tell, done) = std::sync::mpsc::channel();
    let (one, waits) = (id.clone(), waits_for_the_game());
    let ctx = d.with("upload", move || {
        std::thread::spawn(move || tell.send(sends(&one).map_err(|e| format!("{e:#}"))));
        until("the other one waits for the game", || waits_for_the_game() > waits);
    });
    sync::flush_pending(ctx.cloud().unwrap(), KEY).unwrap();
    assert_eq!(done.recv_timeout(Duration::from_secs(8)).unwrap(), Ok(()));
    assert_eq!((went_up(&id), waiting(), heads()), (1, vec![], vec![id.clone()]));
}

// ------------------------------- added again, and played while the cloud is away

/// The game is taken out of the library (「不再管理」) and added again.
fn removed_and_added_again() {
    let game = entry();
    games::remove(KEY).unwrap();
    config::update(|c| {
        c.games.push(game);
        Ok(())
    })
    .unwrap();
}

/// Nothing is known any more of what this device synced, nor how far it
/// counted its versions: an older Ludonimbus took the game out of the
/// library and it was added again, or the state was lost.
fn forgot_everything() {
    state::update_game(KEY, |g| *g = state::GameState::default()).unwrap();
}

/// How the cloud is out of reach while the game is played.
#[derive(Debug, Clone, Copy)]
enum Away {
    Offline,
    /// Syncing paused on this device.
    Paused,
}

impl Device {
    fn goes(&self, away: Away) {
        match away {
            Away::Offline => self.cloud_goes_away(),
            Away::Paused => {
                pause::pause().unwrap();
            }
        }
    }

    fn is_back(&self, away: Away) {
        match away {
            Away::Offline => self.cloud_is_back(),
            Away::Paused => {
                pause::resume().unwrap();
            }
        }
    }

    /// Played while `away`: the saves wait. The version they wait in.
    fn plays_while(&self, away: Away, progress: &[&str]) -> Vec<String> {
        self.goes(away);
        let made = progress.iter().map(|p| self.made_away(p)).collect();
        self.is_back(away);
        made
    }

    /// Played after the cloud went away: the saves wait. Their version.
    fn made_away(&self, progress: &str) -> String {
        self.play(progress);
        let out = sync_as(Trigger::AutoExit);
        let Outcome::Queued { id, .. } = out else { panic!("it waits: {out:?}") };
        id
    }

    fn saves_here(&self) -> String {
        fs::read_to_string(self.save("slot1.sav")).unwrap()
    }

    /// The manifest of `id` as the cloud's folder has it.
    fn manifest_there(&self, id: &str) -> String {
        fn find(dir: &Path, name: &str) -> Option<PathBuf> {
            for e in fs::read_dir(dir).ok()?.flatten() {
                let path = e.path();
                let found = match path.is_dir() {
                    true => find(&path, name),
                    false => (e.file_name() == name).then_some(path),
                };
                if found.is_some() {
                    return found;
                }
            }
            None
        }
        let file = find(&self.at("cloud"), &format!("{id}.json")).unwrap_or_else(|| panic!("{id} is in the cloud"));
        fs::read_to_string(file).unwrap()
    }
}

/// The newest versions in the cloud.
fn heads() -> Vec<String> {
    in_the_cloud().into_iter().filter(|s| s.head).map(|s| s.id).collect()
}

fn version(id: &str) -> SnapshotSummary {
    in_the_cloud().into_iter().find(|s| s.id == id).unwrap_or_else(|| panic!("{id} is in the cloud"))
}

/// The manifest of the version `id` as it waits in the queue.
fn waiting_file(id: &str) -> PathBuf {
    paths::pending_dir().join(KEY).join(format!("{id}.json"))
}

fn waiting_manifest(id: &str) -> serde_json::Value {
    serde_json::from_slice(&fs::read(waiting_file(id)).unwrap()).unwrap()
}

/// The versions `ids` wait as an older Ludonimbus leaves them, which marked
/// none of those made with nothing to go by.
fn as_an_older_ludonimbus_left(ids: &[String]) {
    for id in ids {
        let mut m = waiting_manifest(id);
        assert!(m.as_object_mut().unwrap().remove("noBase").is_some(), "marked");
        fs::write(waiting_file(id), serde_json::to_vec(&m).unwrap()).unwrap();
    }
}

/// Two versions went up from here. The game is taken out of the library and
/// added again, and played while the cloud is away (#321): once it is back,
/// the new saves are not taken for an older version. The user is asked whose
/// saves to keep, and until then the saves here stay as they are. The new
/// ones are in the cloud by then, beside the history: nothing is lost
/// whichever the user keeps. So for every sync that comes first, with the
/// cloud away or syncing paused, and also when the count of this device's
/// versions was forgotten with everything else.
#[test]
fn played_without_the_cloud_after_being_added_again() {
    let forgets: [(&str, fn()); 2] = [("removed and added again", removed_and_added_again), ("forgot everything", forgot_everything)];
    for away in [Away::Offline, Away::Paused] {
        for (how, forget) in forgets {
            for first in [Trigger::AutoExit, Trigger::PreLaunch, Trigger::SyncNow, Trigger::Passive] {
                let case = format!("{how}, {away:?}, then {first:?}");
                let d = Device::new(false);
                play_on(&d, &["v1", "v2"]);
                let newest = heads();
                forget();
                let mine = d.plays_while(away, &["new progress"]).remove(0);
                if matches!((away, first), (Away::Offline, Trigger::AutoExit)) {
                    let card = sync::check(&Ctx::load().unwrap(), &entry());
                    assert_eq!(card.status, sync::Status::Conflict, "the game page says what the next sync does: {case}");
                }
                let out = sync_as(first);
                assert_eq!(d.saves_here(), "new progress", "replaced without a question ({case}): {out:?}");
                assert!(matches!(out, Outcome::Conflict { .. }), "{case}: {out:?}");
                assert_eq!(heads(), newest, "the newest version is still the same: {case}");
                assert!(version(&mine).side, "the new saves are beside the history: {case}");
                assert!(!d.manifest_there(&mine).contains("noBase"), "the mark is for the queue only: {case}");
                assert!(waiting().is_empty(), "{case}");
                let again = sync_as(Trigger::AutoExit);
                assert!(matches!(again, Outcome::Conflict { .. }), "still asked: {case}: {again:?}");
                assert_eq!((in_the_cloud().len(), d.saves_here().as_str()), (3, "new progress"), "{case}");
            }
        }
    }
}

/// Whose saves the user keeps after that, nothing is asked again, and the
/// other saves stay in the history.
#[test]
fn chosen_after_being_added_again() {
    for keep_mine in [true, false] {
        let d = Device::new(false);
        play_on(&d, &["v1", "v2"]);
        let theirs = heads();
        removed_and_added_again();
        let mine = d.plays_while(Away::Offline, &["new progress"]).remove(0);
        assert!(matches!(sync_as(Trigger::AutoExit), Outcome::Conflict { .. }));
        let choice = if keep_mine { Resolution::UseLocal(None) } else { Resolution::UseCloud(None) };
        sync::sync(&Ctx::load().unwrap(), &entry(), choice, Trigger::Manual).unwrap();
        assert_eq!(d.saves_here(), if keep_mine { "new progress" } else { "v2" });
        for trigger in [Trigger::PreLaunch, Trigger::AutoExit] {
            let out = sync_as(trigger);
            assert!(matches!(out, Outcome::UpToDate), "kept mine: {keep_mine}: {out:?}");
        }
        let newest = heads();
        assert_eq!(newest.len(), 1);
        match keep_mine {
            true => assert_eq!(version(&newest[0]).content_hash, version(&mine).content_hash),
            false => assert_eq!(newest, theirs),
        }
        assert!(version(&mine).side, "the saves played without the cloud stay in the history");
    }
}

/// Played on while the cloud is away before the user chose: the saves are
/// still asked about, now the newer ones, and still nothing goes over the
/// cloud's newest.
#[test]
fn played_on_before_choosing_after_being_added_again() {
    let d = Device::new(false);
    play_on(&d, &["v1", "v2"]);
    let newest = heads();
    removed_and_added_again();
    let mut mine = d.plays_while(Away::Offline, &["new progress"]);
    assert!(matches!(sync_as(Trigger::AutoExit), Outcome::Conflict { .. }));
    mine.extend(d.plays_while(Away::Offline, &["more progress"]));
    let out = sync_as(Trigger::AutoExit);
    assert!(matches!(out, Outcome::Conflict { .. }), "{out:?}");
    assert_eq!((heads(), d.saves_here()), (newest, "more progress".into()));
    assert!(mine.iter().all(|id| version(id).side));
}

/// Not played since it was added again: the saves are the cloud's newest,
/// and nothing is asked.
#[test]
fn added_again_with_the_saves_the_cloud_has() {
    let d = Device::new(false);
    play_on(&d, &["v1", "v2"]);
    let newest = heads();
    removed_and_added_again();
    d.plays_while(Away::Offline, &["v2"]);
    let out = sync_as(Trigger::AutoExit);
    assert!(matches!(out, Outcome::UpToDate), "{out:?}");
    assert_eq!((heads(), d.saves_here()), (newest, "v2".into()));
    assert!(matches!(sync_as(Trigger::AutoExit), Outcome::UpToDate));
}

/// Synced once after it was added again: what is played while the cloud is
/// away after that goes on from the version it has, as ever.
#[test]
fn added_again_and_synced_before() {
    let d = Device::new(false);
    play_on(&d, &["v1", "v2"]);
    removed_and_added_again();
    assert!(matches!(sync_as(Trigger::PreLaunch), Outcome::UpToDate));
    let mine = d.plays_while(Away::Offline, &["new progress"]);
    let out = sync_as(Trigger::AutoExit);
    assert!(matches!(out, Outcome::UpToDate), "{out:?}");
    assert_eq!(heads(), mine);
}

/// Another device played on meanwhile: its saves and these are asked about,
/// and both are in the cloud.
#[test]
fn added_again_while_another_device_played_on() {
    let d = Device::new(false);
    play_on(&d, &["v1", "v2"]);
    removed_and_added_again();
    d.another_device_plays("theirs");
    let theirs = heads();
    let mine = d.plays_while(Away::Offline, &["new progress"]).remove(0);
    let out = sync_as(Trigger::AutoExit);
    assert!(matches!(out, Outcome::Conflict { .. }), "{out:?}");
    assert_eq!((heads(), d.saves_here()), (theirs, "new progress".into()));
    assert!(version(&mine).side);
}

/// Played twice while the cloud is away: the second version is made on the
/// first, and goes beside the history with it, whichever goes up first and
/// whoever sends them (a sync, the background, the game page one by one).
/// The saves here are the second; they are asked about, once.
#[test]
fn played_twice_without_the_cloud_after_being_added_again() {
    for sent_by in ["a sync", "the background", "one by one, the newer first"] {
        let d = Device::new(false);
        play_on(&d, &["v1", "v2"]);
        let newest = heads();
        removed_and_added_again();
        let mine = d.plays_while(Away::Offline, &["new progress", "more progress"]);
        assert_eq!(waiting_manifest(&mine[1])["parent"], mine[0].as_str(), "{sent_by}");
        match sent_by {
            "the background" => assert_eq!(upload_waiting(), 2),
            "one by one, the newer first" => {
                let ctx = Ctx::load().unwrap();
                for id in [&mine[1], &mine[0]] {
                    let meta = sync::pending_metas(KEY).into_iter().find(|m| &m.id == id).unwrap();
                    sync::upload_pending(ctx.cloud().unwrap(), &meta).unwrap();
                    sync::drop_pending(&meta).unwrap();
                }
            }
            _ => {}
        }
        let out = sync_as(Trigger::AutoExit);
        assert!(matches!(out, Outcome::Conflict { .. }), "{sent_by}: {out:?}");
        assert_eq!((heads(), d.saves_here()), (newest.clone(), "more progress".into()), "{sent_by}");
        assert!(mine.iter().all(|id| version(id).side), "{sent_by}");
        sync::sync(&Ctx::load().unwrap(), &entry(), Resolution::UseLocal(None), Trigger::Manual).unwrap();
        assert!(matches!(sync_as(Trigger::AutoExit), Outcome::UpToDate), "{sent_by}");
        assert_eq!(version(&heads()[0]).content_hash, version(&mine[1]).content_hash, "{sent_by}");
    }
}

/// A version that waited from before the game was taken out of the library
/// goes up as what it was: the newest of what was played here before. The
/// saves played after it was added again are asked about against it. Also
/// when the program that made it ended before the state noted it (`noted`):
/// it is not taken for the version those saves went on from, as it is when
/// the game stayed in the library (`playing_on_without_the_cloud_is_another_version`).
#[test]
fn what_waited_from_before_it_was_removed() {
    for noted in [true, false] {
        let d = Device::new(false);
        play_on(&d, &["v1", "v2"]);
        d.cloud_goes_away();
        let state_before = state::game(KEY);
        let before = d.made_away("v3");
        if !noted {
            the_last_write_is_missing(state_before);
        }
        removed_and_added_again();
        let mine = d.made_away("new progress");
        d.cloud_is_back();
        let out = sync_as(Trigger::AutoExit);
        assert!(matches!(out, Outcome::Conflict { .. }), "noted: {noted}: {out:?}");
        assert_eq!((heads(), d.saves_here()), (vec![before], "new progress".into()), "noted: {noted}");
        assert!(version(&mine).side, "noted: {noted}");
    }
}

/// Backed up by hand while the cloud is away, after being added again: the
/// backup waits, and once the cloud is back it goes beside the history, kept
/// as a backup, and the user is asked.
#[test]
fn backed_up_by_hand_without_the_cloud_after_being_added_again() {
    let d = Device::new(false);
    play_on(&d, &["v1", "v2"]);
    let newest = heads();
    removed_and_added_again();
    d.play("new progress");
    d.cloud_goes_away();
    let out = sync::backup_now(&Ctx::load().unwrap(), &entry(), "by hand").unwrap();
    let Outcome::Queued { id, .. } = out else { panic!("it waits: {out:?}") };
    d.cloud_is_back();
    let out = sync_as(Trigger::AutoExit);
    assert!(matches!(out, Outcome::Conflict { .. }), "{out:?}");
    assert_eq!((heads(), d.saves_here()), (newest, "new progress".to_string()));
    assert!(version(&id).side);
}

/// Made by an older Ludonimbus, which didn't mark the versions it made with
/// nothing to go by: one that counts as far as the line has already is found
/// all the same, and so is one made on it, also when the game page sends one
/// alone first (`alone`), before the ones it was made on.
#[test]
fn played_without_the_cloud_with_an_older_ludonimbus() {
    for (versions, alone) in [(1, None), (2, None), (2, Some(0)), (2, Some(1)), (3, Some(2))] {
        let case = format!("{versions} version(s), sent alone first: {alone:?}");
        let d = Device::new(false);
        play_on(&d, &["v1", "v2"]);
        let newest = heads();
        forgot_everything();
        let progress = ["new progress", "more progress", "even more progress"];
        d.cloud_goes_away();
        let mine: Vec<String> = progress[..versions].iter().map(|p| d.made_away(p)).collect();
        for id in &mine {
            let mut m = waiting_manifest(id);
            assert!(m.as_object_mut().unwrap().remove("noBase").is_some(), "marked");
            fs::write(waiting_file(id), serde_json::to_vec(&m).unwrap()).unwrap();
        }
        d.cloud_is_back();
        if let Some(i) = alone {
            // From the game page, before anything else.
            let ctx = Ctx::load().unwrap();
            let meta = sync::pending_metas(KEY).into_iter().find(|m| m.id == mine[i]).unwrap();
            sync::upload_pending(ctx.cloud().unwrap(), &meta).unwrap();
            sync::drop_pending(&meta).unwrap();
            assert!(version(&mine[i]).side, "{case}");
            assert_eq!(heads(), newest, "{case}");
            assert_eq!(sync::check(&ctx, &entry()).status, sync::Status::Conflict, "the game page, {case}");
        }
        let out = sync_as(Trigger::AutoExit);
        assert!(matches!(out, Outcome::Conflict { .. }), "{case}: {out:?}");
        assert_eq!((heads(), d.saves_here()), (newest, progress[versions - 1].to_string()), "{case}");
        assert!(mine.iter().all(|id| version(id).side), "{case}");
    }
}

/// The game was added anew, or started over in another folder, while a
/// version waited, and the saves there are played while the cloud is away
/// too: they are another start, not what came after that version. The user
/// is asked, as when the cloud is there (`saves_of_another_start_are_asked_about`).
#[test]
fn another_start_played_without_the_cloud() {
    for (anew, version_before) in [(true, false), (true, true), (false, false), (false, true)] {
        let case = format!("added anew: {anew}, a version before: {version_before}");
        let d = Device::new(false);
        if version_before {
            play_on(&d, &["v0"]);
        }
        d.cloud_goes_away();
        let waited = d.made_away("v1");
        match anew {
            true => removed_and_added_again(),
            false => state::update_game(KEY, |g| *g = state::GameState { pending: g.pending.clone(), ..Default::default() }).unwrap(),
        }
        let mine = d.made_away("another start");
        d.cloud_is_back();
        let out = sync_as(Trigger::AutoExit);
        assert!(matches!(out, Outcome::Conflict { .. }), "{case}: {out:?}");
        assert_eq!((heads(), d.saves_here()), (vec![waited], "another start".into()), "{case}");
        assert!(version(&mine).side, "{case}");
    }
}

/// A restore of a version beside the history (or an undo to one) ended
/// after its saves were written here, before it became the newest version:
/// this device is at a version beside the history. Its saves, as they are or
/// played on, are asked about, not replaced by the newest version.
#[test]
fn at_a_version_beside_the_history_the_saves_are_asked_about() {
    for played_on in [false, true] {
        let d = Device::new(false);
        play_on(&d, &["v1", "v2"]);
        d.play("mine");
        d.another_device_plays("theirs");
        assert!(matches!(sync_as(Trigger::AutoExit), Outcome::Conflict { .. }));
        let kept = in_the_cloud().into_iter().find(|s| s.side).unwrap();
        sync::sync(&Ctx::load().unwrap(), &entry(), Resolution::UseCloud(None), Trigger::Manual).unwrap();
        // What the restore leaves once the saves of the version are here.
        let m: serde_json::Value = serde_json::from_str(&d.manifest_there(&kept.id)).unwrap();
        let vv: Vv = serde_json::from_value(m["vv"].clone()).unwrap_or_default();
        state::update_game(KEY, |g| {
            g.last_synced_id = Some(kept.id.clone());
            g.last_synced_hash = Some(kept.content_hash.clone());
            g.last_synced_vv = vv.clone();
            g.last_synced_device = Some(kept.device_name.clone());
        })
        .unwrap();
        let mine = if played_on { "mine, played on" } else { "mine" };
        d.play(mine);
        let newest = heads();
        assert_eq!(sync::check(&Ctx::load().unwrap(), &entry()).status, sync::Status::Conflict, "played on: {played_on}");
        let out = sync_as(Trigger::AutoExit);
        assert!(matches!(out, Outcome::Conflict { .. }), "played on: {played_on}: {out:?}");
        assert_eq!((heads(), d.saves_here()), (newest, mine.to_string()), "played on: {played_on}");
    }
}

// ----------- added again, played while the cloud is away: when things fail

/// The upload breaks off once the version went beside the history, and the
/// game is played on while the cloud is still away: no saves wait twice, and
/// once the cloud is back the user is asked, once, about the newest of them.
#[test]
fn the_upload_breaks_off_after_being_added_again() {
    for played_on in [false, true] {
        let d = Device::new(false);
        play_on(&d, &["v1", "v2"]);
        let newest = heads();
        removed_and_added_again();
        let mut mine = d.plays_while(Away::Offline, &["new progress"]);
        let (here, away) = (d.at("cloud"), d.at("cloud-away"));
        let ctx = d.with("upload", move || fs::rename(here, away).unwrap());
        let out = sync::sync(&ctx, &entry(), Resolution::Auto, Trigger::AutoExit).unwrap();
        assert!(matches!(out, Outcome::Offline { .. }), "{out:?}");
        assert_eq!(waiting(), mine, "the same saves wait once");
        assert_eq!(waiting_manifest(&mine[0])["side"], true);
        assert_eq!(state::game(KEY).last_synced_id, None, "this device is at no version of the line");
        if played_on {
            mine.push(d.made_away("more progress"));
        }
        d.cloud_is_back();
        let out = sync_as(Trigger::AutoExit);
        assert!(matches!(out, Outcome::Conflict { .. }), "{out:?}");
        let progress = if played_on { "more progress" } else { "new progress" };
        assert_eq!((heads(), d.saves_here()), (newest, progress.to_string()));
        assert!(mine.iter().all(|id| version(id).side));
        assert_eq!(in_the_cloud().len(), 2 + mine.len(), "{:#?}", in_the_cloud());
        assert!(waiting().is_empty());
    }
}

/// The state can't be written when the version goes beside the history
/// (another program keeps it longer than it is waited for): nothing goes up.
/// The next sync does it all, and asks.
#[test]
fn the_state_cant_be_written_after_being_added_again() {
    let d = Device::new(false);
    play_on(&d, &["v1", "v2"]);
    let newest = heads();
    removed_and_added_again();
    let mine = d.plays_while(Away::Offline, &["new progress"]).remove(0);
    // The game page looked at the cloud: where the line is, is known.
    let ctx = Ctx::load().unwrap();
    sync::check(&ctx, &entry());
    let held = FileLock::acquire(&paths::state_file().with_file_name("state.lock"), Duration::from_secs(5)).unwrap();
    let out = sync::sync(&ctx, &entry(), Resolution::Auto, Trigger::AutoExit);
    drop(held);
    assert!(!matches!(out, Ok(Outcome::Uploaded { .. } | Outcome::Pulled { .. })), "{out:?}");
    assert_eq!((in_the_cloud().len(), d.saves_here().as_str()), (2, "new progress"), "{out:?}");
    assert_eq!(waiting_manifest(&mine)["side"], true, "it got as far as that: {out:?}");
    assert_eq!(state::game(KEY).last_synced_id.as_deref(), Some(mine.as_str()));
    let out = sync_as(Trigger::AutoExit);
    assert!(matches!(out, Outcome::Conflict { .. }), "{out:?}");
    assert_eq!(heads(), newest);
    assert!(version(&mine).side);
}

/// 「全部同步」 waits for the state while the version goes beside the history,
/// and the game is taken out of the library meanwhile: nothing goes up. Added
/// again, its saves are asked about.
#[test]
fn removed_while_the_state_is_waited_for() {
    let d = Device::new(false);
    play_on(&d, &["v1", "v2"]);
    let newest = heads();
    removed_and_added_again();
    let mine = d.plays_while(Away::Offline, &["new progress"]).remove(0);
    let game = entry();
    // The game page looked at the cloud: where the line is, is known.
    sync::check(&Ctx::load().unwrap(), &game);
    let held = FileLock::acquire(&paths::state_file().with_file_name("state.lock"), Duration::from_secs(5)).unwrap();
    let queued = waiting_file(&mine);
    let meanwhile = std::thread::spawn(move || {
        until("it goes beside the history", || {
            fs::read(&queued).is_ok_and(|b| serde_json::from_slice::<serde_json::Value>(&b).is_ok_and(|m| m["side"] == true))
        });
        // The sync waits for the state now.
        std::thread::sleep(Duration::from_millis(300));
        config::update(|c| {
            c.games.retain(|g| g.key != KEY);
            Ok(())
        })
        .unwrap();
        drop(held);
    });
    let out = sync::upload(&Ctx::load().unwrap(), &game);
    meanwhile.join().unwrap();
    assert!(out.is_err(), "{out:?}");
    assert_eq!((in_the_cloud().len(), waiting()), (2, vec![mine.clone()]), "it went up after the game was removed");
    config::update(|c| {
        c.games.push(game);
        Ok(())
    })
    .unwrap();
    let out = sync_as(Trigger::AutoExit);
    assert!(matches!(out, Outcome::Conflict { .. }), "{out:?}");
    assert_eq!((heads(), d.saves_here()), (newest, "new progress".into()));
    assert!(version(&mine).side);
}

/// The program ended after the version waiting was written as one beside
/// the history, before the state said so; or after it went up, before it
/// left the queue. The next sync asks all the same, and nothing goes up
/// twice.
#[test]
fn ended_on_the_way_up_after_being_added_again() {
    for ended in ["before the state", "before the state, and played on", "before it left the queue"] {
        let d = Device::new(false);
        play_on(&d, &["v1", "v2"]);
        let newest = heads();
        removed_and_added_again();
        let mut mine = d.plays_while(Away::Offline, &["new progress"]);
        let mut progress = "new progress";
        match ended {
            "before the state" | "before the state, and played on" => {
                let mut m = waiting_manifest(&mine[0]);
                m.as_object_mut().unwrap().remove("noBase");
                m["side"] = true.into();
                m["vv"] = serde_json::json!({});
                fs::write(waiting_file(&mine[0]), serde_json::to_vec(&m).unwrap()).unwrap();
                if ended.ends_with("played on") {
                    progress = "more progress";
                    mine.extend(d.plays_while(Away::Offline, &[progress]));
                }
            }
            _ => {
                // The queue as it is while the version goes up.
                let files = std::sync::Arc::new(Mutex::new(Vec::new()));
                let (queue, seen) = (paths::pending_dir().join(KEY), files.clone());
                let read = move || *seen.lock().unwrap() = fs::read_dir(&queue).unwrap().flatten().map(|e| (e.path(), fs::read(e.path()).unwrap())).collect();
                let out = sync::sync(&d.with("upload", read), &entry(), Resolution::Auto, Trigger::AutoExit).unwrap();
                assert!(matches!(out, Outcome::Conflict { .. }), "{out:?}");
                let files: Vec<(PathBuf, Vec<u8>)> = files.lock().unwrap().clone();
                assert!(!files.is_empty());
                for (file, content) in &files {
                    fs::write(file, content).unwrap();
                }
                state::update_game(KEY, |g| g.pending = mine.clone()).unwrap();
            }
        }
        let out = sync_as(Trigger::AutoExit);
        assert!(matches!(out, Outcome::Conflict { .. }), "ended {ended}: {out:?}");
        assert_eq!((heads(), d.saves_here()), (newest, progress.into()), "ended {ended}");
        assert!(mine.iter().all(|id| version(id).side), "ended {ended}");
        assert_eq!(in_the_cloud().len(), 2 + mine.len(), "ended {ended}");
        assert!(waiting().is_empty() && state::game(KEY).last_synced_id.is_none(), "ended {ended}");
    }
}

/// The versions made on one that goes beside the history are marked before
/// it is (`mark_built_on`). When that can't be done (another program has
/// the manifest of the next one open, and doesn't let it be replaced),
/// nothing goes up and both wait as they were: had the first been put beside
/// the history already, the next one would go up as the newest version later.
/// Once the file is free, both go beside the history and the user is asked.
#[cfg(windows)]
#[test]
fn a_version_made_on_it_cant_be_marked() {
    use std::os::windows::fs::OpenOptionsExt;
    let d = Device::new(false);
    play_on(&d, &["v1", "v2"]);
    let newest = heads();
    forgot_everything();
    d.cloud_goes_away();
    let mine: Vec<String> = ["new progress", "more progress"].iter().map(|p| d.made_away(p)).collect();
    // As an older Ludonimbus leaves them: the next one is marked on the way.
    for id in &mine {
        let mut m = waiting_manifest(id);
        assert!(m.as_object_mut().unwrap().remove("noBase").is_some(), "marked");
        fs::write(waiting_file(id), serde_json::to_vec(&m).unwrap()).unwrap();
    }
    d.cloud_is_back();
    let before: Vec<Vec<u8>> = mine.iter().map(|id| fs::read(waiting_file(id)).unwrap()).collect();
    // FILE_SHARE_READ | FILE_SHARE_WRITE, not FILE_SHARE_DELETE.
    let held = fs::OpenOptions::new().read(true).share_mode(3).open(waiting_file(&mine[1])).unwrap();
    let out = sync::sync(&Ctx::load().unwrap(), &entry(), Resolution::Auto, Trigger::AutoExit);
    drop(held);
    assert!(!matches!(out, Ok(Outcome::Uploaded { .. } | Outcome::Pulled { .. })), "{out:?}");
    assert_eq!(in_the_cloud().len(), 2, "{out:?}");
    let after: Vec<Vec<u8>> = mine.iter().map(|id| fs::read(waiting_file(id)).unwrap()).collect();
    assert!(after == before, "both wait as they were: {out:?}");
    assert_eq!(state::game(KEY).last_synced_id.as_deref(), Some(mine[1].as_str()));
    let out = sync_as(Trigger::AutoExit);
    assert!(matches!(out, Outcome::Conflict { .. }), "{out:?}");
    assert_eq!((heads(), d.saves_here()), (newest, "more progress".to_string()));
    assert!(mine.iter().all(|id| version(id).side));
}

/// The game page uploads a waiting version while a sync has the game, and
/// the sync's program ends after the version went up, before it left the
/// queue: the page uploads it as the queue has it by then, beside the
/// history, not as it was before the sync placed it.
#[test]
fn uploaded_from_the_game_page_meanwhile() {
    let d = Device::new(false);
    play_on(&d, &["v1", "v2"]);
    let newest = heads();
    removed_and_added_again();
    let mine = d.plays_while(Away::Offline, &["new progress"]).remove(0);
    let meta = sync::pending_metas(KEY).into_iter().find(|m| m.id == mine).unwrap();
    let held = sync::lock_game(KEY, &sync::Gate::default()).unwrap();
    let waited = waits_for_the_game();
    let page = std::thread::spawn(move || sync::upload_pending(Ctx::load().unwrap().cloud().unwrap(), &meta));
    until("the page waits for the game", || waits_for_the_game() > waited);
    let files = std::sync::Arc::new(Mutex::new(Vec::new()));
    let (queue, seen) = (paths::pending_dir().join(KEY), files.clone());
    let read = move || *seen.lock().unwrap() = fs::read_dir(&queue).unwrap().flatten().map(|e| (e.path(), fs::read(e.path()).unwrap())).collect();
    let out = sync::sync(&d.with("upload", read), &entry(), Resolution::Auto, Trigger::AutoExit).unwrap();
    assert!(matches!(out, Outcome::Conflict { .. }), "{out:?}");
    for (file, content) in files.lock().unwrap().iter() {
        fs::write(file, content).unwrap();
    }
    drop(held);
    page.join().unwrap().unwrap();
    assert!(version(&mine).side, "{:#?}", in_the_cloud());
    assert_eq!((heads(), d.saves_here()), (newest, "new progress".into()));
}

/// A version that waits can't be read for a moment (another program has its
/// file open, as a virus scanner may): nothing is decided or sent without it,
/// and the game page says that something is wrong. Left out, the version
/// this device is at, or the one the next was made on, would be unknown to
/// the decision: the saves here were replaced by the cloud's, or went up as
/// the newest version. Once it can be read again, the user is asked as ever.
/// So for versions made by this Ludonimbus after the game was added again,
/// and by an older one that marked none of them; whichever of them can't be
/// read, sent by a sync or from the game page. With one version in the cloud
/// before, the next one the older Ludonimbus made counts further than the
/// line: only the one it was made on tells that it has no base.
#[test]
fn a_version_that_waits_cant_be_read() {
    let cases = [(false, 3, 2, 1), (true, 3, 2, 0), (false, 3, 1, 0), (true, 3, 2, 1), (true, 1, 2, 0)];
    // On Windows a held file is read again for 2 s before the read fails
    // (`util::read_retrying`), more than ten seconds a case: there the first
    // two run, one of each kind. The rest differ in which version waits, not
    // in how its file fails to be read.
    let cases = if cfg!(windows) { &cases[..2] } else { &cases[..] };
    for &(older, before, versions, unreadable) in cases {
        let case = format!("an older Ludonimbus: {older}, {before} in the cloud, {versions} waiting, number {unreadable} can't be read");
        let d = Device::new(false);
        play_on(&d, &["v1", "v2", "v3"][..before]);
        let newest = heads();
        match older {
            true => forgot_everything(),
            false => removed_and_added_again(),
        }
        let progress = ["new progress", "more progress"];
        let mine = d.plays_while(Away::Offline, &progress[..versions]);
        if older {
            as_an_older_ludonimbus_left(&mine);
        }
        let metas = sync::pending_metas(KEY);
        let ctx = Ctx::load().unwrap();
        let held = Unreadable::now(waiting_file(&mine[unreadable]));
        assert_eq!(sync::check(&ctx, &entry()).status, sync::Status::Error, "the game page: {case}");
        // The game page sends one that can be read, or the only one; nor is
        // the one that can't be read taken off the queue.
        let sent = sync::upload_pending(ctx.cloud().unwrap(), &metas[(unreadable + 1) % versions]);
        assert!(sent.is_err(), "{case}");
        assert!(sync::drop_pending(&metas[unreadable]).is_err(), "{case}");
        let out = sync::sync(&ctx, &entry(), Resolution::Auto, Trigger::AutoExit);
        assert!(out.is_err(), "{case}: {out:?}");
        assert_eq!((in_the_cloud().len(), d.saves_here()), (before, progress[versions - 1].to_string()), "{case}: {out:?}");
        assert_eq!(state::game(KEY).last_synced_id.as_ref(), mine.last(), "{case}");
        drop(held);
        assert_eq!(waiting(), mine, "{case}");
        let out = sync_as(Trigger::AutoExit);
        assert!(matches!(out, Outcome::Conflict { .. }), "{case}: {out:?}");
        assert_eq!((heads(), d.saves_here()), (newest, progress[versions - 1].to_string()), "{case}");
        assert!(mine.iter().all(|id| version(id).side), "{case}");
    }
}

/// An older Ludonimbus left two versions made with nothing to go by, and the
/// first was dropped (on the game page, here or in that Ludonimbus): the one
/// made on it is found all the same, by its count, whether a sync or the
/// game page sends it.
#[test]
fn the_version_it_was_made_on_was_dropped() {
    for from_page in [false, true] {
        let case = format!("from the game page: {from_page}");
        let d = Device::new(false);
        play_on(&d, &["v1", "v2", "v3"]);
        let newest = heads();
        forgot_everything();
        let mine = d.plays_while(Away::Offline, &["new progress", "more progress"]);
        as_an_older_ludonimbus_left(&mine);
        let metas = sync::pending_metas(KEY);
        sync::drop_pending(&metas[0]).unwrap();
        assert_eq!(waiting(), [mine[1].clone()], "{case}");
        let ctx = Ctx::load().unwrap();
        assert_eq!(sync::check(&ctx, &entry()).status, sync::Status::Conflict, "the game page: {case}");
        if from_page {
            sync::upload_pending(ctx.cloud().unwrap(), &metas[1]).unwrap();
            sync::drop_pending(&metas[1]).unwrap();
            assert!(version(&mine[1]).side, "{case}");
            assert_eq!(heads(), newest, "{case}");
        }
        let out = sync_as(Trigger::AutoExit);
        assert!(matches!(out, Outcome::Conflict { .. }), "{case}: {out:?}");
        assert_eq!((heads(), d.saves_here()), (newest, "more progress".to_string()), "{case}");
        assert!(version(&mine[1]).side, "{case}");
    }
}

/// The first version of an empty line waited (its upload broke off), went up
/// later, and the program ended before it left the queue. Two more were
/// played on from it while the cloud was away, and the game page sends the
/// newest first: they are this device's own, made in order, and nothing is
/// asked. Only versions that still wait for the line are looked past
/// (`ahead_of_its_base`), not one already in it.
#[test]
fn a_first_version_that_went_up_and_still_waits() {
    let d = Device::new(false);
    d.play("v1");
    let (here, away) = (d.at("cloud"), d.at("cloud-away"));
    let ctx = d.with("upload", move || fs::rename(here, away).unwrap());
    let out = sync::sync(&ctx, &entry(), Resolution::Auto, Trigger::AutoExit).unwrap();
    let Outcome::Queued { id: v1, .. } = out else { panic!("it waits: {out:?}") };
    d.cloud_is_back();
    let queue = paths::pending_dir().join(KEY);
    let files: Vec<(PathBuf, Vec<u8>)> = fs::read_dir(&queue).unwrap().flatten().map(|e| (e.path(), fs::read(e.path()).unwrap())).collect();
    assert_eq!(upload_waiting(), 1);
    // The program ended before it left the queue.
    for (file, content) in &files {
        fs::write(file, content).unwrap();
    }
    state::update_game(KEY, |g| g.pending = [v1.clone()].into()).unwrap();
    let mine = d.plays_while(Away::Offline, &["v2", "v3"]);
    let ctx = Ctx::load().unwrap();
    let meta = sync::pending_metas(KEY).into_iter().find(|m| m.id == mine[1]).unwrap();
    sync::upload_pending(ctx.cloud().unwrap(), &meta).unwrap();
    sync::drop_pending(&meta).unwrap();
    let out = sync_as(Trigger::AutoExit);
    assert!(matches!(out, Outcome::UpToDate), "{out:?}");
    assert_eq!((heads(), d.saves_here()), (Vec::from([mine[1].clone()]), "v3".to_string()));
    assert!([&v1, &mine[0], &mine[1]].iter().all(|id| !version(id).side));
}

/// The game is taken out of the library while the version that waits from
/// before can't be read, and the program that made it ended before the
/// state noted its count: nothing changes. Once it can be read, the game
/// goes, the count of what waited is kept (`StartOver`), and the saves
/// played after it is added again are asked about.
#[test]
fn removed_while_what_waits_cant_be_read() {
    let d = Device::new(false);
    play_on(&d, &["v1", "v2"]);
    d.cloud_goes_away();
    let state_before = state::game(KEY);
    let v3 = d.made_away("v3");
    the_last_write_is_missing(state_before);
    let held = Unreadable::now(waiting_file(&v3));
    assert!(games::remove(KEY).is_err());
    assert!(config::load().unwrap().games.iter().any(|g| g.key == KEY));
    assert_eq!(state::game(KEY).counter, 2);
    drop(held);
    removed_and_added_again();
    let mine = d.made_away("new progress");
    d.cloud_is_back();
    let out = sync_as(Trigger::AutoExit);
    assert!(matches!(out, Outcome::Conflict { .. }), "{out:?}");
    assert_eq!((heads(), d.saves_here()), (Vec::from([v3]), "new progress".to_string()));
    assert!(version(&mine).side);
}

/// The game is taken out of the library while another program syncs it,
/// which queues a version and ends before the state notes its count: the
/// removal waits for that program, so what it queued counts too
/// (`StartOver`). Without waiting, the removal would read the queue before
/// that version is in it, and the saves played after the game is added
/// again would be taken for what came after it.
#[test]
fn removed_while_another_program_syncs_it() {
    let d = Device::new(false);
    play_on(&d, &["v1", "v2"]);
    let game = entry();
    d.cloud_goes_away();
    let held = sync::lock_game(KEY, &sync::Gate::default()).unwrap();
    let waited = waits_for_the_game();
    let removing = std::thread::spawn(|| games::remove(KEY));
    until("the removal waits for the game", || waits_for_the_game() > waited || removing.is_finished());
    assert!(config::load().unwrap().game(KEY).is_some(), "the removal waits");
    let state_before = state::game(KEY);
    let v3 = d.made_away("v3");
    the_last_write_is_missing(state_before);
    drop(held);
    removing.join().unwrap().unwrap();
    assert_eq!(state::game(KEY).counter, 3);
    config::update(|c| {
        c.games.push(game);
        Ok(())
    })
    .unwrap();
    let mine = d.made_away("another start");
    d.cloud_is_back();
    let out = sync_as(Trigger::AutoExit);
    assert!(matches!(out, Outcome::Conflict { .. }), "{out:?}");
    assert_eq!((heads(), d.saves_here()), (Vec::from([v3]), "another start".to_string()));
    assert!(version(&mine).side);
}

/// Two versions are made without the cloud and the program ends before the
/// state notes either, then the game is taken out of the library. Taking
/// the game notes only the first (it goes on from where the state is,
/// [`sync::lock_game`]); the second counts only because the removal counts
/// what waits (`StartOver`). Without that, the count would be given out
/// again, and the saves played after the game is added again would be taken
/// for what came after the second.
#[test]
fn removed_after_two_versions_went_unnoted() {
    let d = Device::new(false);
    play_on(&d, &["v1", "v2"]);
    let game = entry();
    d.cloud_goes_away();
    let state_before = state::game(KEY);
    d.made_away("v3");
    let v4 = d.made_away("v4");
    the_last_write_is_missing(state_before);
    games::remove(KEY).unwrap();
    assert_eq!(state::game(KEY).counter, 4);
    config::update(|c| {
        c.games.push(game);
        Ok(())
    })
    .unwrap();
    let mine = d.made_away("another start");
    d.cloud_is_back();
    let out = sync_as(Trigger::AutoExit);
    assert!(matches!(out, Outcome::Conflict { .. }), "{out:?}");
    assert_eq!((heads(), d.saves_here()), (Vec::from([v4]), "another start".to_string()));
    assert!(version(&mine).side);
}

// ------------------------------------- in Steam, and taken out of the library

const ACCOUNT: &str = "42";

/// Steam on this device, with the launch wrapper Ludonimbus puts in its
/// shortcuts. With `shortcut`, the game is in Steam as a shortcut the user
/// made, added to the library from there ([`games::add_from_shortcut`]):
/// Steam starts it without syncing it first, so far. Steam's folder.
fn with_steam(d: &Device, shortcut: bool) -> PathBuf {
    let (root, runner) = (d.at("Steam"), d.at("bin").join("ludonimbus-run.exe"));
    fs::create_dir_all(root.join("userdata").join(ACCOUNT).join("config")).unwrap();
    fs::create_dir_all(runner.parent().unwrap()).unwrap();
    fs::write(&runner, "exe").unwrap();
    std::env::set_var("LUDONIMBUS_RUNNER", &runner);
    config::update(|c| {
        c.steam.root = Some(root.clone());
        Ok(())
    })
    .unwrap();
    if shortcut {
        let game = entry();
        let exe = game.exe.clone().unwrap();
        let sc = steam::NewShortcut {
            name: game.name.clone(),
            exe: exe.to_string_lossy().into_owned(),
            start_dir: exe.parent().unwrap().to_string_lossy().into_owned(),
            launch_options: "-windowed".into(),
            icon: String::new(),
        };
        let appid = steam::add_shortcut(&root, ACCOUNT, &sc).unwrap();
        config::update(|c| {
            c.games.retain(|g| g.key != KEY);
            Ok(())
        })
        .unwrap();
        let added = games::add_from_shortcut(ACCOUNT, appid, games::NewGame { key: Some(KEY.into()), saves: game.saves, ..Default::default() }).unwrap();
        assert!(added.steam.is_some_and(|l| !l.enabled && !l.created));
    }
    root
}

/// What has Steam sync the game before it starts: its shortcut goes through
/// the wrapper (「同步」 in Steam's panel, the switch in the window, the
/// command line), a shortcut is mended, or the game is added to Steam with
/// one that does.
const IN_STEAM: [&str; 3] = ["turns it on", "mends it", "adds it to Steam"];

fn in_steam(way: &str) -> Result<()> {
    match way {
        "turns it on" => games::steam_enable(KEY),
        "mends it" => games::steam_repair(KEY),
        "adds it to Steam" => games::add_to_steam(KEY, ACCOUNT).map(|_| ()),
        other => panic!("{other}?"),
    }
}

/// Steam's shortcuts as they are, unless Steam's file is being written.
fn shortcuts(root: &Path) -> Option<serde_json::Value> {
    steam::read_shortcuts(root, ACCOUNT).ok().map(|(_, list)| serde_json::to_value(list).unwrap())
}

/// The settings are written by whoever is at them, one at a time: until
/// this is dropped, by nobody.
fn hold_the_settings() -> FileLock {
    FileLock::acquire(&paths::config_file().with_file_name("config.lock"), Duration::from_secs(5)).unwrap()
}

/// Another program takes the game out of the library and has checked that
/// Steam doesn't start it through the wrapper; meanwhile Steam is to sync it
/// before it starts ([`IN_STEAM`]). That waits for the removal, finds the
/// game gone, and leaves Steam as it was. Not waiting, it changed Steam and
/// the removal took the game out after: started from Steam, the wrapper
/// can't find the game.
#[test]
fn turned_on_in_steam_while_it_is_removed() {
    for way in IN_STEAM {
        let d = Device::new(false);
        play_on(&d, &["v1"]);
        let root = with_steam(&d, way != "adds it to Steam");
        let before = shortcuts(&root);
        let settings = hold_the_settings();
        let removing = std::thread::spawn(|| games::remove(KEY));
        // Past its check, it forgets where the game synced to, and waits
        // for the settings to take the game out of them.
        until("the removal is past its check", || state::game(KEY).last_synced_id.is_none());
        let waited = waits_for_the_game();
        let turning = std::thread::spawn(move || in_steam(way));
        until("it waits for the removal, or has changed Steam", || waits_for_the_game() > waited || shortcuts(&root).is_some_and(|now| Some(now) != before));
        drop(settings);
        let (removed, turned) = (removing.join().unwrap(), turning.join().unwrap());
        assert!(removed.is_ok(), "{way}: {removed:?}");
        assert!(config::load().unwrap().game(KEY).is_none(), "{way}");
        assert!(turned.is_err(), "{way}");
        assert_eq!(shortcuts(&root), before, "{way}: Steam changed for a game gone from the library");
    }
}

/// The game is taken out of the library while Steam is made to sync it
/// before it starts ([`IN_STEAM`]), which has changed Steam and not yet
/// written the game's settings: the removal waits for that, finds the
/// shortcut going through the wrapper, and doesn't take the game out, as
/// for any game Steam starts that way. Not waiting, it took the game out
/// after its check, and Steam started a game gone from the library.
#[test]
fn removed_while_it_is_turned_on_in_steam() {
    for way in IN_STEAM {
        let d = Device::new(false);
        play_on(&d, &["v1"]);
        let root = with_steam(&d, way != "adds it to Steam");
        let before = shortcuts(&root);
        let settings = hold_the_settings();
        let turning = std::thread::spawn(move || in_steam(way));
        until("Steam changed", || shortcuts(&root).is_some_and(|now| Some(now) != before));
        let waited = waits_for_the_game();
        let removing = std::thread::spawn(|| games::remove(KEY));
        until("the removal waits, or is past its check", || waits_for_the_game() > waited || state::game(KEY).last_synced_id.is_none());
        drop(settings);
        let (turned, removed) = (turning.join().unwrap(), removing.join().unwrap());
        assert!(turned.is_ok(), "{way}: {turned:?}");
        let err = format!("{:#}", removed.expect_err(way));
        assert!(err.contains("Steam auto-sync"), "{way}: {err}");
        let link = entry().steam.unwrap();
        assert!(link.enabled, "{way}");
        let sc = steam::find_shortcut(&root, ACCOUNT, link.appid).unwrap().unwrap();
        assert_eq!(sc.wrapped_key().as_deref(), Some(KEY), "{way}");
    }
}
