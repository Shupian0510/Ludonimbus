//! Files of a save line that a device doesn't hold. A file that is not here
//! says nothing about whether it was deleted: the saves here are compared
//! with it along, and a version made here takes it over as it is.
//!
//! - Save locations are each device's own, so one device may keep fewer of
//!   a game's files than another: a restore leaves the others out, and the
//!   device is at that version all the same.
//! - A folder saves belong in isn't there (a drive that is out, a folder
//!   someone removed) or can't be read: they are missing here, which the
//!   game shows, and never uploaded as deleted. Only a file that isn't in a
//!   folder that is there was deleted.
//! - Saves that come back with a folder like that weren't played on from what
//!   was here meanwhile, and don't pass for it.
//! - A restore that was cut short may have put its files here all the same.
//! - What is saved where saves were gone begins anew. Whoever saw that they were says so,
//!   and nobody's saves make way for these without a question.
//!
//! The data directory is chosen through an environment variable, so the
//! tests take turns.

use anyhow::Result;
use ludonimbus_core::cloud::memory::Memory;
use ludonimbus_core::cloud::store::{Entry, Store};
use ludonimbus_core::cloud::{v2, Cloud, Unavailable};
use ludonimbus_core::config::{self, AppConfig, CloudConfig, GameEntry};
use ludonimbus_core::moment::{self, What};
use ludonimbus_core::played::Sitting;
use ludonimbus_core::snapshot::{Scanned, Trigger};
use ludonimbus_core::sync::{self, Ctx, Gate, Kept, Outcome, Phase, Resolution, Skip, Status, Terms, WhoChanged};
use ludonimbus_core::{games, pause, state};
use std::fs;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

static ENV: Mutex<()> = Mutex::new(());

fn take_turn() -> MutexGuard<'static, ()> {
    ENV.lock().unwrap_or_else(|e| e.into_inner())
}

const KEY: &str = "tale";
const BOTH: [&str; 2] = ["{install}/save/**", "{install}/profile/**"];
const SAVE: [&str; 1] = ["{install}/save/**"];

/// One cloud in memory for every device of a test. It can be out of reach.
#[derive(Clone, Default)]
struct Shared {
    inner: Arc<Memory>,
    down: Arc<AtomicBool>,
}

impl Shared {
    fn pass(&self) -> Result<()> {
        match self.down.load(Ordering::SeqCst) {
            true => Err(Unavailable("the test took it away".into()).into()),
            false => Ok(()),
        }
    }

    fn down(&self, down: bool) {
        self.down.store(down, Ordering::SeqCst);
    }

    /// Delete every file of that name, as a hand in the cloud folder does.
    fn remove_all(&self, name: &str) {
        for p in self.inner.paths().into_iter().filter(|p| p.ends_with(&format!("/{name}"))) {
            self.inner.remove(&p).unwrap();
        }
    }

    /// Version `id` is from a device whose clock is eight hours ahead.
    fn is_hours_ahead(&self, id: &str) {
        let at = |file: &str| format!("games/{KEY}/saves/main/{file}.json");
        let mut made: v2::Manifest = serde_json::from_slice(&self.inner.read(&at(id)).unwrap().unwrap()).unwrap();
        made.created_at += chrono::Duration::hours(8);
        self.inner.write(&at(id), &serde_json::to_vec(&made).unwrap()).unwrap();
        self.inner.remove(&at("index")).unwrap();
    }

    /// Version `id` is as 1.1.1 makes them: it holds only what it found, all in `folder`,
    /// and doesn't say what it looked for.
    fn is_of_1_1_1(&self, id: &str, folder: &str) {
        let at = |file: &str| format!("games/{KEY}/saves/main/{file}.json");
        let mut made: serde_json::Value = serde_json::from_slice(&self.inner.read(&at(id)).unwrap().unwrap()).unwrap();
        made["files"].as_array_mut().unwrap().retain(|f| f["path"].as_str().unwrap().starts_with(folder));
        assert!(made.as_object_mut().unwrap().remove("scanned").is_some());
        self.inner.write(&at(id), made.to_string().as_bytes()).unwrap();
        self.inner.remove(&at("index")).unwrap();
    }

    /// The ids of the versions marked as missing a pack.
    fn marks(&self) -> Vec<String> {
        self.inner.paths().iter().filter_map(|p| p.rsplit('/').next()?.strip_suffix(v2::MARK_SUFFIX).map(str::to_string)).collect()
    }
}

impl Store for Shared {
    fn kind(&self) -> &'static str {
        "memory"
    }
    fn label(&self) -> String {
        "memory".to_string()
    }
    fn check(&self) -> Result<()> {
        self.pass()
    }
    fn list(&self, dir: &str) -> Result<Vec<Entry>> {
        self.pass()?;
        self.inner.list(dir)
    }
    fn read(&self, path: &str) -> Result<Option<Vec<u8>>> {
        self.pass()?;
        self.inner.read(path)
    }
    fn download(&self, path: &str, dest: &Path) -> Result<()> {
        self.pass()?;
        self.inner.download(path, dest)
    }
    fn write(&self, path: &str, data: &[u8]) -> Result<()> {
        self.pass()?;
        self.inner.write(path, data)
    }
    fn upload(&self, path: &str, src: &Path) -> Result<()> {
        self.pass()?;
        self.inner.upload(path, src)
    }
    fn remove(&self, path: &str) -> Result<()> {
        self.pass()?;
        self.inner.remove(path)
    }
}

/// A device with the game, whose save locations are `saves` (below the
/// game's folder: `{install}/…`).
struct Device {
    home: PathBuf,
    game: PathBuf,
    store: Shared,
}

impl Device {
    fn new(root: &Path, store: &Shared, name: &str, saves: &[&str]) -> Device {
        let dev = Device { home: root.join(format!("home-{name}")), game: root.join(format!("game-{name}")), store: store.clone() };
        fs::create_dir_all(&dev.home).unwrap();
        fs::create_dir_all(&dev.game).unwrap();
        fs::write(dev.game.join("game.exe"), b"exe").unwrap();
        dev.activate();
        let mut cfg = AppConfig::default();
        cfg.device.name = name.to_string();
        cfg.cloud = CloudConfig::None;
        cfg.games.push(GameEntry {
            key: KEY.into(),
            name: "Tale".into(),
            exe: Some(dev.game.join("game.exe")),
            saves: saves.iter().map(|s| s.to_string()).collect(),
            auto_sync: true,
            ..Default::default()
        });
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

    fn ctx(&self) -> Ctx {
        self.activate();
        let cfg = config::load().unwrap();
        let cloud = Cloud::new(Box::new(self.store.clone()), &cfg.device.id, &cfg.device.name);
        Ctx::with_cloud(cfg, cloud)
    }

    fn write(&self, file: &str, content: &str) {
        let path = self.game.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn read(&self, file: &str) -> Option<String> {
        fs::read_to_string(self.game.join(file)).ok()
    }

    fn try_sync(&self, resolution: Resolution, trigger: Trigger) -> Result<Outcome> {
        let ctx = self.ctx();
        sync::sync(&ctx, &ctx.game(KEY).unwrap(), resolution, trigger)
    }

    /// A sync the user starts: it takes a newer version of the line.
    fn sync(&self) -> Outcome {
        self.try_sync(Resolution::Auto, Trigger::SyncNow).unwrap()
    }

    /// A sync nobody chose anything for, as the background runs it after a
    /// game: it uploads, and leaves a newer version in the cloud.
    fn background(&self) -> Outcome {
        self.try_sync(Resolution::Auto, Trigger::Passive).unwrap()
    }

    /// The launch wrapper's, before the game starts through Steam.
    fn before_launch(&self) -> Outcome {
        self.try_sync(Resolution::Auto, Trigger::PreLaunch).unwrap()
    }

    /// The launch wrapper's after playing.
    fn after_playing(&self) -> Outcome {
        self.try_sync(Resolution::Auto, Trigger::AutoExit).unwrap()
    }

    /// A program watches the game run, which writes `saves` (file and content).
    fn plays(&self, saves: &[(&str, &str)]) {
        let (entry, since) = (self.ctx().game(KEY).unwrap(), chrono::Utc::now());
        sync::note_start(&entry, since);
        saves.iter().for_each(|(file, text)| self.write(file, text));
        sync::note_end(&entry, &Sitting::new(since));
    }

    /// The user doesn't wait for the saves that are being downloaded before the game starts.
    fn starts_without_waiting(&self) {
        let (ctx, gate) = (self.ctx(), Gate::new());
        let of = gate.clone();
        gate.watch(move |phase| {
            if matches!(phase, Phase::Downloading { .. }) {
                assert!(of.give_up());
            }
        });
        let done = sync::sync_with(&ctx, &ctx.game(KEY).unwrap(), Resolution::Auto, Trigger::PreLaunch, &gate).unwrap();
        assert!(matches!(done, Outcome::Offline { .. }));
    }

    /// Syncing is paused on this device while it does this.
    fn pauses<T>(&self, does: impl FnOnce() -> T) {
        self.activate();
        pause::pause().unwrap();
        does();
        pause::resume().unwrap();
    }

    /// 「取回」: the user takes the cloud's saves.
    fn take(&self) -> Result<Outcome> {
        self.try_sync(Resolution::UseCloud(None), Trigger::SyncNow)
    }

    /// 「用本机的」: the user keeps the saves here.
    fn keep(&self) -> Outcome {
        self.try_sync(Resolution::UseLocal(None), Trigger::SyncNow).unwrap()
    }

    fn remove(&self, folder: &str) {
        fs::remove_dir_all(self.game.join(folder)).unwrap();
    }

    /// The folders the app names as missing.
    fn missing(&self) -> Vec<PathBuf> {
        let ctx = self.ctx();
        sync::check(&ctx, &ctx.game(KEY).unwrap()).missing.into_iter().map(PathBuf::from).collect()
    }

    /// The version this device is at.
    fn at(&self) -> String {
        self.activate();
        state::game(KEY).last_synced_id.unwrap()
    }

    /// Forget the manifest of the version this device is at, as on a device
    /// that never made or took one (it found the same saves in the cloud).
    fn forget_base(&self) {
        fs::remove_file(self.home.join("lines").join(format!("{KEY}.base.json"))).unwrap();
    }

    fn status(&self) -> Status {
        let ctx = self.ctx();
        sync::check(&ctx, &ctx.game(KEY).unwrap()).status
    }

    fn files_of(&self, id: &str) -> Vec<String> {
        let mut files: Vec<String> = self.ctx().cloud().unwrap().get_meta(KEY, id).unwrap().files.into_iter().map(|f| f.path).collect();
        files.sort();
        files
    }

    /// What version `id` says its device looked for.
    fn looked_for(&self, id: &str) -> Scanned {
        self.ctx().cloud().unwrap().get_meta(KEY, id).unwrap().scanned.unwrap_or_default()
    }

    /// The same: where, and nothing left out.
    fn scanned_of(&self, id: &str) -> Vec<String> {
        let scanned = self.looked_for(id);
        assert!(scanned.exclude.is_empty(), "{:?}", scanned.exclude);
        scanned.saves
    }

    fn versions(&self) -> usize {
        self.ctx().cloud().unwrap().list_snapshots(KEY).unwrap().len()
    }

    /// The files of the version this device is at that it doesn't hold.
    fn left_out(&self) -> Vec<String> {
        self.activate();
        state::game(KEY).left_out_now().to_vec()
    }

    fn set_saves(&self, saves: &[&str]) {
        self.activate();
        config::update(|c| {
            c.game_mut(KEY).unwrap().saves = saves.iter().map(|s| s.to_string()).collect();
            Ok(())
        })
        .unwrap();
    }

    fn set_exclude(&self, exclude: &[&str]) {
        self.activate();
        config::update(|c| {
            c.game_mut(KEY).unwrap().exclude = exclude.iter().map(|s| s.to_string()).collect();
            Ok(())
        })
        .unwrap();
    }

    /// The user takes the game out of the library and adds it again, with
    /// its saves in `saves`.
    fn add_again(&self, saves: &[&str]) {
        self.activate();
        let entry = config::load().unwrap().game(KEY).unwrap().clone();
        games::remove(KEY).unwrap();
        config::update(|c| {
            c.games.push(GameEntry { folders_here: Vec::new(), ..entry });
            Ok(())
        })
        .unwrap();
        self.set_saves(saves);
    }
}

fn uploaded(outcome: Outcome) -> String {
    match outcome {
        Outcome::Uploaded { id } => id,
        other => panic!("expected an upload, got {other:?}"),
    }
}

fn pulled(outcome: Outcome) -> String {
    match outcome {
        Outcome::Pulled { id, .. } => id,
        other => panic!("expected a pull, got {other:?}"),
    }
}

const PROFILE: &str = "install/profile/user.dat";
const SLOT: &str = "install/save/slot1.sav";

/// A keeps the game's saves in `save` and `profile` and starts the line; B
/// keeps only `save` and takes A's version, as far as it has a place for it.
fn two_devices(root: &Path, store: &Shared) -> (Device, Device, String) {
    let a = Device::new(root, store, "A", &BOTH);
    a.write("save/slot1.sav", "a1");
    a.write("profile/user.dat", "p1");
    let first = uploaded(a.sync());
    assert_eq!(a.files_of(&first), [PROFILE, SLOT]);

    let b = Device::new(root, store, "B", &SAVE);
    assert_eq!(pulled(b.sync()), first);
    assert_eq!(b.read("save/slot1.sav").as_deref(), Some("a1"));
    assert!(!b.game.join("profile").exists(), "the file without a place here was left out");
    assert_eq!(b.left_out(), [PROFILE]);
    (a, b, first)
}

/// A device that keeps fewer of the game's files than another is in step
/// with it. Before, it was noted as synced with the whole version: its saves
/// counted as changed at once, it uploaded a version without the other
/// device's file, that device put it back with its next upload, and so on
/// with every sync on either side.
#[test]
fn a_device_that_keeps_fewer_files_stays_in_step() {
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let (a, b, _first) = two_devices(tmp.path(), &store);

    // Nothing was played on B: nothing changed, and nothing is uploaded.
    assert_eq!(b.status(), Status::Synced);
    assert!(matches!(b.background(), Outcome::UpToDate));
    assert!(matches!(b.sync(), Outcome::UpToDate));
    assert!(matches!(a.sync(), Outcome::UpToDate));
    assert_eq!(a.versions(), 1);

    // B is played. Its version holds A's other file as it was, and says
    // that B looked for saves in `save` only.
    b.write("save/slot1.sav", "b2");
    assert_eq!(b.status(), Status::LocalChanged);
    let second = uploaded(b.background());
    assert_eq!(b.files_of(&second), [PROFILE, SLOT]);
    assert_eq!(b.scanned_of(&second), ["install/save"]);
    assert_eq!(b.left_out(), [PROFILE]);
    assert_eq!(b.status(), Status::Synced);

    // A takes it: B's progress, with its own file as it was. In step at once.
    assert_eq!(pulled(a.sync()), second);
    assert_eq!(a.read("save/slot1.sav").as_deref(), Some("b2"));
    assert_eq!(a.read("profile/user.dat").as_deref(), Some("p1"));
    assert_eq!(a.status(), Status::Synced);
    assert!(matches!(a.background(), Outcome::UpToDate));

    // A changes the file B doesn't keep. B takes that version too, stays in
    // step, and what it uploads next holds A's newest.
    a.write("profile/user.dat", "p2");
    let third = uploaded(a.sync());
    assert_eq!(b.status(), Status::CloudNewer);
    assert_eq!(pulled(b.sync()), third);
    assert!(!b.game.join("profile").exists());
    assert!(matches!(b.background(), Outcome::UpToDate));
    b.write("save/slot1.sav", "b3");
    let fourth = uploaded(b.background());
    assert_eq!(pulled(a.sync()), fourth);
    assert_eq!(a.read("save/slot1.sav").as_deref(), Some("b3"));
    assert_eq!(a.read("profile/user.dat").as_deref(), Some("p2"));
    assert_eq!(a.versions(), 4, "one version each time someone played");
}

/// After a version taken in part, another device plays and uploads. The
/// device that wasn't played takes that version when asked to: before, its
/// saves counted as changed, and the sync stopped to ask which side to keep.
#[test]
fn a_version_taken_in_part_asks_no_question_later() {
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let (a, b, _first) = two_devices(tmp.path(), &store);

    a.write("save/slot1.sav", "a2");
    let second = uploaded(a.sync());
    assert_eq!(b.status(), Status::CloudNewer);
    // In the background it is left in the cloud, as for any game that
    // wasn't started through Steam; it is no conflict.
    assert!(matches!(b.background(), Outcome::Skipped { .. }));
    assert_eq!(pulled(b.sync()), second);
    assert_eq!(b.read("save/slot1.sav").as_deref(), Some("a2"));
    assert_eq!(b.left_out(), [PROFILE]);
}

/// Both devices played. The user keeps the saves of the device that holds
/// fewer files: those are its files. The file it doesn't hold stays as the
/// line has it now, not as it was in the version that device took last.
#[test]
fn keeping_the_saves_here_leaves_what_is_not_here_as_the_line_has_it() {
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let (a, b, _first) = two_devices(tmp.path(), &store);

    a.write("save/slot1.sav", "a2");
    a.write("profile/user.dat", "p2");
    let second = uploaded(a.sync());
    b.write("save/slot1.sav", "b2");
    assert!(matches!(b.sync(), Outcome::Conflict { .. }));

    let third = uploaded(b.try_sync(Resolution::UseLocal(None), Trigger::SyncNow).unwrap());
    assert_eq!(b.files_of(&third), [PROFILE, SLOT]);
    assert_eq!(b.left_out(), [PROFILE]);
    assert_eq!(pulled(a.sync()), third);
    assert_eq!(a.read("save/slot1.sav").as_deref(), Some("b2"));
    assert_eq!(a.read("profile/user.dat").as_deref(), Some("p2"), "A's own newer file, which B never held");
    assert_ne!(second, third);
}

/// The saves here are the same as a newer version's (the user copied them
/// over by hand): the device is at that version, with the same files left
/// out, and what it makes next still holds them, without the cloud too.
#[test]
fn the_same_saves_as_another_version_are_that_version() {
    let _turn = take_turn();
    for away in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let store = Shared::default();
        let (a, b, _first) = two_devices(tmp.path(), &store);

        a.write("save/slot1.sav", "a2");
        let second = uploaded(a.sync());
        b.write("save/slot1.sav", "a2");
        assert!(matches!(b.sync(), Outcome::UpToDate));
        b.activate();
        assert_eq!(state::game(KEY).last_synced_id.as_deref(), Some(second.as_str()));
        assert_eq!(b.left_out(), [PROFILE]);

        b.write("save/slot1.sav", "b3");
        store.down(away);
        let third = match b.background() {
            Outcome::Queued { id, .. } if away => id,
            other => uploaded(other),
        };
        store.down(false);
        b.background();
        assert_eq!(pulled(a.sync()), third);
        assert_eq!(b.files_of(&third), [PROFILE, SLOT]);
        assert_eq!(a.read("profile/user.dat").as_deref(), Some("p1"));
    }
}

/// The files a restore left out get a place later: the user adds a
/// location. They are still not here, which still says nothing. A version
/// made now holds them, and no other device loses them. Taking the version
/// again writes them; from then on they are this device's as well.
#[test]
fn a_location_added_later_deletes_nothing() {
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let (a, b, _first) = two_devices(tmp.path(), &store);

    b.set_saves(&BOTH);
    assert_eq!(b.status(), Status::Synced);
    b.write("save/slot1.sav", "b2");
    let second = uploaded(b.background());
    assert_eq!(b.files_of(&second), [PROFILE, SLOT]);
    assert_eq!(pulled(a.sync()), second);
    assert_eq!(a.read("profile/user.dat").as_deref(), Some("p1"), "nothing of A's was deleted");

    let ctx = b.ctx();
    sync::restore(&ctx, &ctx.game(KEY).unwrap(), &second).unwrap();
    assert_eq!(b.read("profile/user.dat").as_deref(), Some("p1"));
    assert!(b.left_out().is_empty());
    assert_eq!(b.status(), Status::Synced);

    // Now it is B's file too: removing it is a deletion like any other.
    fs::remove_file(b.game.join("profile/user.dat")).unwrap();
    let third = uploaded(b.background());
    assert_eq!(b.files_of(&third), [SLOT]);
    assert_eq!(pulled(a.sync()), third);
    assert_eq!(a.read("profile/user.dat"), None);
}

/// A file a restore left out that the game writes here later (it got a
/// location, and the game made its own) is this device's: its version holds
/// the file as it is here.
#[test]
fn a_file_written_here_later_is_this_devices() {
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let (a, b, _first) = two_devices(tmp.path(), &store);

    b.set_saves(&BOTH);
    b.write("profile/user.dat", "p-of-b");
    let second = uploaded(b.background());
    assert_eq!(b.files_of(&second), [PROFILE, SLOT]);
    assert!(b.left_out().is_empty());
    assert_eq!(pulled(a.sync()), second);
    assert_eq!(a.read("profile/user.dat").as_deref(), Some("p-of-b"));
}

/// Played while the cloud can't be reached: the version that waits in the
/// queue holds the files this device doesn't have, too, and goes up whole.
#[test]
fn a_version_made_offline_takes_them_over_too() {
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let (a, b, _first) = two_devices(tmp.path(), &store);

    store.down(true);
    // Nothing played: nothing waits.
    assert!(matches!(b.try_sync(Resolution::Auto, Trigger::AutoExit).unwrap(), Outcome::Offline { .. }));
    b.write("save/slot1.sav", "b2");
    let Outcome::Queued { id: second, .. } = b.try_sync(Resolution::Auto, Trigger::AutoExit).unwrap() else { panic!("it waits in the queue") };
    assert_eq!(b.left_out(), [PROFILE]);
    // Still nothing more to keep.
    assert!(matches!(b.try_sync(Resolution::Auto, Trigger::AutoExit).unwrap(), Outcome::Offline { .. }));

    store.down(false);
    assert!(matches!(b.sync(), Outcome::UpToDate));
    assert_eq!(b.files_of(&second), [PROFILE, SLOT]);
    assert_eq!(pulled(a.sync()), second);
    assert_eq!(a.read("save/slot1.sav").as_deref(), Some("b2"));
    assert_eq!(a.read("profile/user.dat").as_deref(), Some("p1"));
}

/// The version this device is at lost its pack in the cloud. The files a
/// restore left out here may be what is gone, and this device can't put
/// them back: a version it makes goes on without them rather than name
/// files nobody can fetch. The device that has them brings them back.
#[test]
fn nothing_is_taken_over_from_a_version_that_misses_a_pack() {
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let (a, b, first) = two_devices(tmp.path(), &store);

    // The pack is gone, and a device new to the game finds out.
    store.remove_all(&format!("{first}.zip"));
    let c = Device::new(tmp.path(), &store, "C", &BOTH);
    assert!(matches!(c.try_sync(Resolution::Auto, Trigger::PreLaunch).unwrap(), Outcome::NothingToSave));
    assert_eq!(store.marks(), std::slice::from_ref(&first));

    b.write("save/slot1.sav", "b2");
    let second = uploaded(b.try_sync(Resolution::Auto, Trigger::AutoExit).unwrap());
    assert_eq!(b.files_of(&second), [SLOT]);
    assert!(b.left_out().is_empty());
    assert!(sync::unsent(KEY).is_empty(), "it went up whole");

    // A has the file: it takes B's progress, keeps its own file (B never
    // looked there), and its next version holds both again.
    assert_eq!(pulled(a.sync()), second);
    assert_eq!(a.read("profile/user.dat").as_deref(), Some("p1"));
    let third = uploaded(a.background());
    assert_eq!(a.files_of(&third), [PROFILE, SLOT]);
    assert_eq!(pulled(b.sync()), third);
    assert_eq!(b.left_out(), [PROFILE]);
}

const REPLAY: &str = "install/save/replays/r1.rep";

/// A and B keep the same folder, with a replay in it, and are in step.
fn two_with_a_replay(root: &Path, store: &Shared) -> (Device, Device) {
    let a = Device::new(root, store, "A", &SAVE);
    a.write("save/slot1.sav", "a1");
    a.write("save/slot2.sav", "a2");
    a.write("save/replays/r1.rep", "r1");
    let first = uploaded(a.sync());
    let b = Device::new(root, store, "B", &SAVE);
    assert_eq!(pulled(b.sync()), first);
    assert_eq!(b.read("save/replays/r1.rep").as_deref(), Some("r1"));
    (a, b)
}

/// The user stops syncing some files on one device, after both synced
/// them. That device's versions no longer have them, which is no deletion:
/// before, the next device that took one removed its own.
#[test]
fn what_one_device_excludes_later_is_deleted_on_no_other() {
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let (a, b) = two_with_a_replay(tmp.path(), &store);

    a.set_exclude(&["{install}/save/replays/**"]);
    a.write("save/slot1.sav", "a1 later");
    fs::remove_file(a.game.join("save/slot2.sav")).unwrap();
    let second = uploaded(a.background());
    assert_eq!(a.files_of(&second), [SLOT]);

    assert_eq!(pulled(b.sync()), second);
    assert_eq!(b.read("save/slot1.sav").as_deref(), Some("a1 later"));
    assert_eq!(b.read("save/slot2.sav"), None, "deleted on A, in the same folder");
    assert_eq!(b.read("save/replays/r1.rep").as_deref(), Some("r1"), "only excluded on A");

    // B goes on syncing its replays. A takes that version without writing
    // them, keeps what it has, and is in step.
    b.write("save/replays/r2.rep", "r2");
    let third = uploaded(b.background());
    assert_eq!(b.files_of(&third), [REPLAY, "install/save/replays/r2.rep", SLOT]);
    assert_eq!(pulled(a.sync()), third);
    assert_eq!(a.read("save/replays/r1.rep").as_deref(), Some("r1"));
    assert_eq!(a.read("save/replays/r2.rep"), None);
    assert_eq!(a.status(), Status::Synced);

    // What A uploads from then on holds them as they are, and B is in step
    // with it. A replay B deletes is gone from the line; A's own file stays.
    a.write("save/slot1.sav", "a1 again");
    let fourth = uploaded(a.background());
    assert_eq!(a.files_of(&fourth), [REPLAY, "install/save/replays/r2.rep", SLOT]);
    assert_eq!(pulled(b.sync()), fourth);
    assert_eq!(b.status(), Status::Synced);
    fs::remove_file(b.game.join("save/replays/r1.rep")).unwrap();
    let fifth = uploaded(b.background());
    assert_eq!(pulled(a.sync()), fifth);
    assert_eq!(a.read("save/replays/r1.rep").as_deref(), Some("r1"));
    assert_eq!(a.status(), Status::Synced);
}

/// The same for a save location that takes in fewer files than it did.
#[test]
fn a_location_made_narrower_deletes_nothing_elsewhere() {
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let (a, b) = two_with_a_replay(tmp.path(), &store);

    a.set_saves(&["{install}/save/*.sav"]);
    a.write("save/slot1.sav", "a1 later");
    fs::remove_file(a.game.join("save/slot2.sav")).unwrap();
    let second = uploaded(a.background());
    assert_eq!(a.files_of(&second), [SLOT]);

    assert_eq!(pulled(b.sync()), second);
    assert_eq!(b.read("save/slot1.sav").as_deref(), Some("a1 later"));
    assert_eq!(b.read("save/slot2.sav"), None, "A still looks for these");
    assert_eq!(b.read("save/replays/r1.rep").as_deref(), Some("r1"));
}

fn missing(outcome: Outcome) -> String {
    match outcome {
        Outcome::Skipped { why: Skip::SavesMissing, cloud } => cloud.id,
        other => panic!("expected the missing saves to be said, got {other:?}"),
    }
}

/// A and B keep the game's saves in the same two folders, and are in step.
fn two_alike(root: &Path, store: &Shared) -> (Device, Device, String) {
    let a = Device::new(root, store, "A", &BOTH);
    a.write("save/slot1.sav", "a1");
    a.write("profile/user.dat", "p1");
    let first = uploaded(a.sync());
    let b = Device::new(root, store, "B", &BOTH);
    assert_eq!(pulled(b.sync()), first);
    assert_eq!(b.read("profile/user.dat").as_deref(), Some("p1"));
    (a, b, first)
}

/// One of the folders a game keeps its saves in is gone here, the other
/// isn't. Before, the sync in the background uploaded a version without the
/// saves in it that said the folder had been looked in, and the next device
/// that took that version removed its own.
#[test]
fn a_save_folder_that_is_gone_deletes_nothing() {
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let (a, b, first) = two_alike(tmp.path(), &store);

    a.remove("profile");
    assert_eq!(a.status(), Status::SavesMissing);
    assert_eq!(a.missing(), [a.game.join("profile")]);
    // In the background nothing is uploaded, and nothing is written back.
    assert_eq!(missing(a.background()), first);
    assert_eq!(missing(a.try_sync(Resolution::Auto, Trigger::AutoExit).unwrap()), first);
    assert_eq!(a.versions(), 1);
    assert!(!a.game.join("profile").exists());

    // What is played goes up, with the missing file as it was, and without
    // saying anything about the folder that isn't there.
    a.write("save/slot1.sav", "a2");
    assert_eq!(a.status(), Status::LocalChanged);
    let second = uploaded(a.background());
    assert_eq!(a.files_of(&second), [PROFILE, SLOT]);
    assert_eq!(a.scanned_of(&second), ["install/save"]);
    assert!(a.left_out().is_empty(), "it is missing, not left out");
    assert_eq!(a.status(), Status::SavesMissing);
    assert!(!a.game.join("profile").exists());

    assert_eq!(pulled(b.sync()), second);
    assert_eq!(b.read("save/slot1.sav").as_deref(), Some("a2"));
    assert_eq!(b.read("profile/user.dat").as_deref(), Some("p1"), "nothing of B's was deleted");
    assert_eq!(b.status(), Status::Synced);

    // The user takes it back. The other saves stay as they are.
    assert_eq!(pulled(a.take().unwrap()), second);
    assert_eq!(a.read("profile/user.dat").as_deref(), Some("p1"));
    assert_eq!(a.read("save/slot1.sav").as_deref(), Some("a2"));
    assert_eq!(a.status(), Status::Synced);
    assert!(a.missing().is_empty());
    assert!(matches!(a.background(), Outcome::UpToDate));
    assert_eq!(a.versions(), 2);
}

/// What is missing is written back where a newer version would be: by a
/// sync the user starts, and before the game starts through Steam, also when
/// that sync uploads something. Not by 「全部同步」.
#[test]
fn what_is_missing_is_written_back_where_a_newer_version_would_be() {
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let (a, _b, first) = two_alike(tmp.path(), &store);

    a.remove("profile");
    let ctx = a.ctx();
    assert_eq!(missing(sync::upload(&ctx, &ctx.game(KEY).unwrap()).unwrap()), first);
    assert!(!a.game.join("profile").exists());
    assert_eq!(pulled(a.sync()), first);
    assert_eq!(a.read("profile/user.dat").as_deref(), Some("p1"));
    assert_eq!(a.status(), Status::Synced);

    a.remove("profile");
    assert_eq!(pulled(a.before_launch()), first);
    assert_eq!(a.read("profile/user.dat").as_deref(), Some("p1"));

    a.remove("profile");
    a.write("save/slot1.sav", "a2");
    let second = uploaded(a.before_launch());
    assert_eq!(a.files_of(&second), [PROFILE, SLOT]);
    assert_eq!(a.read("profile/user.dat").as_deref(), Some("p1"));
    assert_eq!(a.read("save/slot1.sav").as_deref(), Some("a2"));
    assert_eq!(a.status(), Status::Synced);
    assert_eq!(a.versions(), 2);
}

/// A folder that is there says what was deleted: a file no longer in it, a
/// folder no longer in it, and a location that is one file.
#[test]
fn what_is_gone_from_a_folder_that_is_there_was_deleted() {
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let saves = ["{install}/save/**", "{install}/options.ini"];
    let a = Device::new(tmp.path(), &store, "A", &saves);
    a.write("save/slot1.sav", "a1");
    a.write("save/slot2/data.sav", "d1");
    a.write("options.ini", "o1");
    uploaded(a.sync());
    let b = Device::new(tmp.path(), &store, "B", &saves);
    pulled(b.sync());
    assert_eq!(b.read("save/slot2/data.sav").as_deref(), Some("d1"));

    a.remove("save/slot2");
    assert_eq!(a.status(), Status::LocalChanged);
    let second = uploaded(a.background());
    assert_eq!(a.files_of(&second), ["install/options.ini", SLOT]);
    assert_eq!(pulled(b.sync()), second);
    assert_eq!(b.read("save/slot2/data.sav"), None);

    fs::remove_file(a.game.join("options.ini")).unwrap();
    let third = uploaded(a.background());
    assert_eq!(a.files_of(&third), [SLOT]);
    assert_eq!(pulled(b.sync()), third);
    assert_eq!(b.read("options.ini"), None);
    assert_eq!((a.status(), b.status()), (Status::Synced, Status::Synced));
}

/// Told that some saves are missing here, the user keeps the saves here:
/// what is missing is given up, and that does go to the other devices.
#[test]
fn keeping_the_saves_here_gives_up_what_is_missing() {
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let (a, b, _first) = two_alike(tmp.path(), &store);

    a.remove("profile");
    assert_eq!(a.status(), Status::SavesMissing);
    let second = uploaded(a.keep());
    assert_eq!(a.files_of(&second), [SLOT]);
    assert_eq!(a.scanned_of(&second), ["install/profile", "install/save"]);
    assert_eq!(a.status(), Status::Synced);
    assert!(!a.game.join("profile").exists());

    assert_eq!(pulled(b.sync()), second);
    assert_eq!(b.read("profile/user.dat"), None);
    assert_eq!(b.read("save/slot1.sav").as_deref(), Some("a1"));
}

/// Both devices played, and a save folder is gone on one. The user keeps the
/// saves of that one in the conflict: the question was about the changes, so
/// what is missing stays as the line has it now, and is still missing. What
/// the other one put into that folder since was never here: the new version
/// doesn't have it, and doesn't say that it was deleted.
#[test]
fn a_conflict_gives_up_nothing_that_is_missing() {
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let (a, b, _first) = two_alike(tmp.path(), &store);

    b.write("save/slot1.sav", "b2");
    b.write("profile/user.dat", "p2");
    b.write("profile/new.dat", "n2");
    uploaded(b.sync());
    a.remove("profile");
    a.write("save/slot1.sav", "a2");
    assert!(matches!(a.sync(), Outcome::Conflict { .. }));
    assert_eq!(a.status(), Status::Conflict);

    let third = uploaded(a.keep());
    assert_eq!(a.files_of(&third), [PROFILE, SLOT]);
    assert_eq!(a.scanned_of(&third), ["install/save"]);
    assert_eq!(a.status(), Status::SavesMissing);
    assert_eq!(pulled(b.sync()), third);
    assert_eq!(b.read("save/slot1.sav").as_deref(), Some("a2"));
    assert_eq!(b.read("profile/user.dat").as_deref(), Some("p2"));
    assert_eq!(b.read("profile/new.dat").as_deref(), Some("n2"));
    assert_eq!(pulled(a.take().unwrap()), third);
    assert_eq!(a.read("profile/user.dat").as_deref(), Some("p2"));
}

/// A device that never synced the game has saves of its own in one of the
/// folders, and not the other folder. The user keeps them when asked: those
/// are the saves then, and nothing is missing here.
#[test]
fn what_was_never_here_is_not_missing() {
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let (a, _b, _first) = two_alike(tmp.path(), &store);

    let c = Device::new(tmp.path(), &store, "C", &BOTH);
    c.write("save/slot1.sav", "c1");
    assert!(matches!(c.sync(), Outcome::Conflict { .. }));
    assert!(c.missing().is_empty());
    let second = uploaded(c.keep());
    assert_eq!(c.files_of(&second), [SLOT]);
    assert_eq!(c.status(), Status::Synced);
    assert_eq!(pulled(a.sync()), second);
    assert_eq!(a.read("save/slot1.sav").as_deref(), Some("c1"));
    assert_eq!(a.read("profile/user.dat"), None);
}

/// The cloud went on while a save folder is gone here: in the background it
/// is left there, and the user gets the newer version whole.
#[test]
fn a_newer_version_brings_back_what_is_missing() {
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let (a, b, _first) = two_alike(tmp.path(), &store);

    b.write("profile/user.dat", "p2");
    let second = uploaded(b.sync());
    a.remove("profile");
    assert_eq!(a.status(), Status::SavesMissing);
    assert_eq!(missing(a.background()), second);
    assert!(!a.game.join("profile").exists());
    assert_eq!(pulled(a.before_launch()), second);
    assert_eq!(a.read("profile/user.dat").as_deref(), Some("p2"));
    assert_eq!(a.status(), Status::Synced);
}

/// Played while the cloud can't be reached, with a save folder gone: the
/// version that waits takes its saves along. When this device never kept the
/// list of files of the version it is at, the one that waits can't name
/// them; it says nothing about that folder, and no device loses them.
#[test]
fn what_is_missing_is_not_deleted_by_a_version_made_offline() {
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let (a, b, _first) = two_alike(tmp.path(), &store);

    a.remove("profile");
    store.down(true);
    assert!(matches!(a.try_sync(Resolution::Auto, Trigger::AutoExit).unwrap(), Outcome::Offline { .. }), "nothing to keep");
    a.write("save/slot1.sav", "a2");
    let Outcome::Queued { id: second, .. } = a.try_sync(Resolution::Auto, Trigger::AutoExit).unwrap() else { panic!("it waits in the queue") };
    store.down(false);
    assert_eq!(missing(a.background()), second);
    assert_eq!(a.files_of(&second), [PROFILE, SLOT]);

    a.forget_base();
    store.down(true);
    a.write("save/slot1.sav", "a3");
    let Outcome::Queued { id: third, .. } = a.try_sync(Resolution::Auto, Trigger::AutoExit).unwrap() else { panic!("it waits in the queue") };
    store.down(false);
    a.background();
    assert_eq!(a.files_of(&third), [SLOT]);
    assert_eq!(a.scanned_of(&third), ["install/save"]);
    assert_eq!(pulled(b.sync()), third);
    assert_eq!(b.read("save/slot1.sav").as_deref(), Some("a3"));
    assert_eq!(b.read("profile/user.dat").as_deref(), Some("p1"), "B keeps its own");
}

/// Without the list of files of the version this device is at, it is read
/// from the cloud as soon as a folder isn't there.
#[test]
fn what_was_in_a_folder_that_is_gone_is_looked_up() {
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let (a, _b, _first) = two_alike(tmp.path(), &store);

    a.forget_base();
    a.remove("profile");
    assert_eq!(a.status(), Status::SavesMissing);
    a.forget_base();
    a.write("save/slot1.sav", "a2");
    let second = uploaded(a.background());
    assert_eq!(a.files_of(&second), [PROFILE, SLOT]);
    assert_eq!(a.status(), Status::SavesMissing);
}

/// The saves that are here are the same as another device's newer version:
/// this device is at that version, with the same files missing.
#[test]
fn the_same_version_with_a_folder_gone_is_that_version() {
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let (a, b, _first) = two_alike(tmp.path(), &store);

    b.write("save/slot1.sav", "b2");
    let second = uploaded(b.sync());
    a.remove("profile");
    a.write("save/slot1.sav", "b2");
    assert_eq!(a.status(), Status::SavesMissing);
    assert_eq!(missing(a.background()), second);
    assert_eq!(a.at(), second);
    assert!(a.left_out().is_empty());

    store.down(true);
    a.write("save/slot1.sav", "a3");
    let Outcome::Queued { id: third, .. } = a.try_sync(Resolution::Auto, Trigger::AutoExit).unwrap() else { panic!("it waits in the queue") };
    store.down(false);
    assert_eq!(pulled(a.sync()), third);
    assert_eq!(a.files_of(&third), [PROFILE, SLOT]);
    assert_eq!(a.read("profile/user.dat").as_deref(), Some("p1"));
}

/// An update of the game moved its saves: the folder they were in is
/// removed, and each of them is new in another one. They are not missing,
/// and the other devices move them too.
#[test]
fn saves_the_game_moved_are_not_missing() {
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let (a, b, _first) = two_alike(tmp.path(), &store);

    a.remove("profile");
    a.write("save/user.dat", "p1 in its new place");
    assert_eq!(a.status(), Status::LocalChanged);
    let second = uploaded(a.background());
    assert_eq!(a.files_of(&second), [SLOT, "install/save/user.dat"]);
    assert_eq!(a.status(), Status::Synced);
    assert_eq!(pulled(b.sync()), second);
    assert_eq!(b.read("profile/user.dat"), None);
    assert_eq!(b.read("save/user.dat").as_deref(), Some("p1 in its new place"));
}

/// When only some of them turn up elsewhere, the others are missing. Nothing
/// is written back by itself: a game that moves its saves may take old ones
/// in the old folder for newer ones. The user can.
#[test]
fn saves_the_game_may_have_moved_are_not_written_back_by_themselves() {
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let a = Device::new(tmp.path(), &store, "A", &BOTH);
    a.write("save/slot1.sav", "a1");
    a.write("profile/user.dat", "p1");
    a.write("profile/keys.dat", "k1");
    uploaded(a.sync());

    a.remove("profile");
    a.write("save/user.dat", "p2");
    let second = uploaded(a.before_launch());
    assert_eq!(a.files_of(&second), ["install/profile/keys.dat", PROFILE, SLOT, "install/save/user.dat"]);
    assert!(!a.game.join("profile").exists());
    assert_eq!(a.status(), Status::SavesMissing);
    assert_eq!(pulled(a.take().unwrap()), second);
    assert_eq!(a.read("profile/keys.dat").as_deref(), Some("k1"));
    assert_eq!(a.read("save/user.dat").as_deref(), Some("p2"));
    assert_eq!(a.status(), Status::Synced);
}

/// The folder can't be made again (its drive isn't there; here a file is in
/// its place). The game starts without those saves, a sync says they are
/// missing, and the user who takes them back is told why they can't be.
/// Nothing is written then, and no folder is left behind empty: that would
/// say that the saves in it were deleted.
#[test]
fn a_folder_that_cant_be_made_again_keeps_no_game_from_starting() {
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let a = Device::new(tmp.path(), &store, "A", &["{install}/save/**", "{install}/profile/**", "{install}/extra/**"]);
    a.write("save/slot1.sav", "a1");
    a.write("profile/user.dat", "p1");
    a.write("extra/x.dat", "x1");
    let first = uploaded(a.sync());

    a.remove("extra");
    fs::write(a.game.join("extra"), "in the way").unwrap();
    assert_eq!(a.status(), Status::SavesMissing);
    assert_eq!(missing(a.before_launch()), first);
    assert_eq!(missing(a.sync()), first);
    let err = format!("{:#}", a.take().unwrap_err());
    assert!(err.contains("extra"), "{err}");

    // The version whole: the other folder isn't left behind empty.
    a.remove("profile");
    let ctx = a.ctx();
    sync::restore(&ctx, &ctx.game(KEY).unwrap(), &first).unwrap_err();
    assert!(!a.game.join("profile").exists());
    assert_eq!(a.read("save/slot1.sav").as_deref(), Some("a1"));
    // What can be written back is.
    assert_eq!(pulled(a.before_launch()), first);
    assert_eq!(a.read("profile/user.dat").as_deref(), Some("p1"));
    assert_eq!(a.status(), Status::SavesMissing);

    a.write("save/slot1.sav", "a2");
    let second = uploaded(a.background());
    assert_eq!(a.files_of(&second), ["install/extra/x.dat", PROFILE, SLOT]);
    fs::remove_file(a.game.join("extra")).unwrap();
    assert_eq!(pulled(a.sync()), second);
    assert_eq!(a.read("extra/x.dat").as_deref(), Some("x1"));
    assert_eq!(a.status(), Status::Synced);
}

/// The drive comes back with the saves on it, changed or not: they are what
/// is here, and nothing is missing any more.
#[test]
fn a_folder_that_comes_back_counts_as_it_is() {
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let (a, b, _first) = two_alike(tmp.path(), &store);

    let away = a.home.join("drive");
    fs::rename(a.game.join("profile"), &away).unwrap();
    a.write("save/slot1.sav", "a2");
    let second = uploaded(a.background());
    fs::rename(&away, a.game.join("profile")).unwrap();
    assert_eq!(a.status(), Status::Synced);
    assert!(matches!(a.background(), Outcome::UpToDate));

    a.write("profile/user.dat", "p2");
    let third = uploaded(a.background());
    assert_ne!(second, third);
    assert_eq!(pulled(b.sync()), third);
    assert_eq!(b.read("profile/user.dat").as_deref(), Some("p2"));
}

/// This device keeps one of the line's folders under another name
/// (`ludonimbus_core::placement`): its folder gone is the line's folder gone.
#[test]
fn a_folder_kept_elsewhere_that_is_gone_deletes_nothing() {
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let (a, _b, first) = two_alike(tmp.path(), &store);
    let c = Device::new(tmp.path(), &store, "C", &["{install}/save/**", "{install}/data/**"]);
    assert_eq!(pulled(c.sync()), first);
    assert_eq!(c.read("data/user.dat").as_deref(), Some("p1"));
    assert_eq!(c.status(), Status::Synced);

    c.remove("data");
    assert_eq!(c.status(), Status::SavesMissing);
    assert_eq!(c.missing(), [c.game.join("data")]);
    c.write("save/slot1.sav", "c2");
    let second = uploaded(c.background());
    assert_eq!(c.files_of(&second), [PROFILE, SLOT]);
    assert_eq!(c.scanned_of(&second), ["install/save"]);
    assert_eq!(pulled(a.sync()), second);
    assert_eq!(a.read("profile/user.dat").as_deref(), Some("p1"));
    assert_eq!(pulled(c.sync()), second);
    assert_eq!(c.read("data/user.dat").as_deref(), Some("p1"));
    assert_eq!(c.status(), Status::Synced);
}

/// The whole game folder moved away but for what the launcher left: both
/// save folders are gone, so every save is. As ever nothing is uploaded, and
/// the user gets them all back.
#[test]
fn all_folders_gone_is_every_save_gone() {
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let (a, _b, first) = two_alike(tmp.path(), &store);

    a.remove("save");
    a.remove("profile");
    assert_eq!(a.status(), Status::SavesMissing);
    assert_eq!(missing(a.background()), first);
    assert_eq!(a.versions(), 1);
    assert_eq!(pulled(a.take().unwrap()), first);
    assert_eq!(a.read("profile/user.dat").as_deref(), Some("p1"));
    assert_eq!(a.read("save/slot1.sav").as_deref(), Some("a1"));
}

/// The version this device is at lost its pack in the cloud, and a save
/// folder is gone here: a version made now goes on without those saves, and
/// doesn't say that they were deleted.
#[test]
fn a_folder_gone_from_a_version_that_misses_a_pack_deletes_nothing() {
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let (a, b, first) = two_alike(tmp.path(), &store);

    store.remove_all(&format!("{first}.zip"));
    let c = Device::new(tmp.path(), &store, "C", &BOTH);
    assert!(matches!(c.before_launch(), Outcome::NothingToSave));
    assert_eq!(store.marks(), std::slice::from_ref(&first));

    a.remove("profile");
    a.write("save/slot1.sav", "a2");
    let second = uploaded(a.background());
    assert_eq!(a.files_of(&second), [SLOT]);
    assert_eq!(a.scanned_of(&second), ["install/save"]);
    assert_eq!(pulled(b.sync()), second);
    assert_eq!(b.read("profile/user.dat").as_deref(), Some("p1"));
    let third = uploaded(b.background());
    assert_eq!(b.files_of(&third), [PROFILE, SLOT]);
}

/// A save folder that can't be read.
#[cfg(unix)]
#[test]
fn a_folder_that_cant_be_read_deletes_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let (a, b, first) = two_alike(tmp.path(), &store);

    let locked = a.game.join("profile");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read_dir(&locked).is_ok() {
        return; // Root reads everything.
    }
    let status = a.status();
    let held = a.before_launch();
    a.write("save/slot1.sav", "a2");
    let second = uploaded(a.background());
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();

    assert_eq!(status, Status::SavesMissing);
    assert_eq!(missing(held), first);
    assert_eq!(a.files_of(&second), [PROFILE, SLOT]);
    assert_eq!(a.scanned_of(&second), ["install/save"]);
    assert_eq!(a.read("profile/user.dat").as_deref(), Some("p1"));
    assert_eq!(a.status(), Status::Synced);
    assert_eq!(pulled(b.sync()), second);
    assert_eq!(b.read("profile/user.dat").as_deref(), Some("p1"));
}

/// The user restores an older version, and the program ends when its files are
/// in place, before that is noted. They restored it to go over the newest one,
/// so what they play on does, whether the cloud can be reached then or not, and
/// nobody is asked.
#[test]
fn a_restore_cut_short_goes_over_the_newest_all_the_same() {
    let _turn = take_turn();
    for offline in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let store = Shared::default();
        let (a, b, first) = two_alike(tmp.path(), &store);
        a.write("save/slot1.sav", "a2");
        let second = uploaded(a.sync());
        assert_eq!(pulled(b.sync()), second);

        let ctx = a.ctx();
        let slot = a.game.join("save/slot1.sav");
        // What was there is let go once every file is in place.
        let ends = move |what: What, _: &Path| match what == What::Remove && fs::read(&slot).is_ok_and(|text| text == b"a1") {
            true => resume_unwind(Box::new("the program ends")),
            false => Ok(()),
        };
        let restore = || sync::restore(&ctx, &ctx.game(KEY).unwrap(), &first);
        assert!(catch_unwind(AssertUnwindSafe(|| moment::watch(ends, restore))).is_err());
        assert_eq!((a.read("save/slot1.sav").as_deref(), a.at()), (Some("a1"), second));

        a.write("save/slot1.sav", "a1 played on");
        store.down(offline);
        assert_eq!(matches!(a.background(), Outcome::Queued { .. }), offline);
        store.down(false);
        assert!(matches!(a.background(), Outcome::UpToDate));
        assert_eq!(pulled(b.before_launch()), a.at());
        assert_eq!(b.read("save/slot1.sav").as_deref(), Some("a1 played on"));
    }
}

/// Two devices that keep the saves in folders of different names each made
/// the first version while apart, so the line has two newest ones that name
/// their files differently. B took the game out of its library since and
/// added it again: its saves are the version it made, wherever they are now,
/// and the user chooses between them and A's, once.
#[test]
fn a_game_added_again_knows_its_own_version_by_the_folders_of_that_one() {
    let _turn = take_turn();
    let folders = [("profile", "{install}/profile/**"), ("moved", "{install}/moved/**")];
    for (now, takes) in folders.into_iter().flat_map(|now| [(now, false), (now, true)]) {
        let tmp = tempfile::tempdir().unwrap();
        let store = Shared::default();
        let a = Device::new(tmp.path(), &store, "A", &["{install}/save/**"]);
        let b = Device::new(tmp.path(), &store, "B", &["{install}/profile/**"]);
        b.write("profile/slot1.sav", "b1");
        let first = uploaded(b.sync());
        assert_eq!(b.files_of(&first), ["install/profile/slot1.sav"]);
        store.down(true);
        a.write("save/slot1.sav", "a1");
        assert!(matches!(a.background(), Outcome::Queued { .. }));
        store.down(false);
        assert!(matches!(a.background(), Outcome::Conflict { .. }));

        if now.0 != "profile" {
            fs::rename(b.game.join("profile"), b.game.join(now.0)).unwrap();
        }
        b.add_again(&[now.1]);
        let ctx = b.ctx();
        let page = sync::check(&ctx, &ctx.game(KEY).unwrap());
        let theirs = match b.before_launch() {
            Outcome::Conflict { cloud, .. } => cloud,
            other => panic!("expected a question, got {other:?}"),
        };
        assert_eq!((page.status, page.head.map(|h| h.id)), (Status::Conflict, Some(theirs.id.clone())), "{now:?}: the page asks the same");
        assert_eq!((theirs.device_name.as_str(), theirs.id != first), ("A", true), "{now:?}: its own version against itself");
        match takes {
            true => assert_eq!(pulled(b.take().unwrap()), theirs.id),
            false => drop(uploaded(b.keep())),
        }
        let chosen = Some(if takes { "a1" } else { "b1" });
        assert_eq!(b.read(&format!("{}/slot1.sav", now.0)).as_deref(), chosen);
        assert!(matches!(b.before_launch(), Outcome::UpToDate), "{now:?}: asked once");
        // A has what was chosen, in its own folder, and isn't asked either.
        let on_a = a.before_launch();
        match takes {
            true => assert!(matches!(on_a, Outcome::UpToDate), "{on_a:?}"),
            false => assert_eq!(pulled(on_a), b.at()),
        }
        assert_eq!(a.read("save/slot1.sav").as_deref(), chosen);
    }
}

/// B keeps only `save`; A and C keep both folders. C played while apart, before A, and left
/// `profile` as it was, or changed both its files, too (`both`); A played, and changed one of
/// them, or only deleted the other (`deletes`). B, asked about the two of them, one after the
/// other, keeps A's progress (`takes`) or its own: A's `profile` is the newest there is either
/// way, and nobody was asked about it. What D played first of all comes up after the first
/// question, and isn't newer for that.
///
/// So it is when B's clock is hours behind the others (`slow`) and B plays on while apart between
/// the questions, unless A uploaded another one meanwhile (`more`): that one is newer.
#[test]
fn what_is_not_here_stays_the_newest_however_many_are_asked_about() {
    let _turn = take_turn();
    let mut wrong = Vec::new();
    let in_time = (0..8).map(|n| (n & 1 > 0, n & 2 > 0, n & 4 > 0, false, false));
    let slow = (0..4).map(|n| (n & 1 > 0, false, false, true, n & 2 > 0));
    for (takes, both, deletes, slow, more) in in_time.chain(slow) {
        let tmp = tempfile::tempdir().unwrap();
        let store = Shared::default();
        let (a, b, _first) = two_devices(tmp.path(), &store);
        a.write("profile/mod.dat", "m1");
        uploaded(a.sync());
        pulled(b.sync());
        let (c, d) = (Device::new(tmp.path(), &store, "C", &BOTH), Device::new(tmp.path(), &store, "D", &BOTH));
        pulled(c.sync());
        pulled(d.sync());

        store.down(true);
        d.write("save/slot1.sav", "d2");
        assert!(matches!(d.background(), Outcome::Queued { .. }));
        c.write("save/slot1.sav", "c2");
        if both {
            c.write("profile/user.dat", "c's p2");
            c.write("profile/mod.dat", "c's m2");
        }
        assert!(matches!(c.background(), Outcome::Queued { .. }));
        store.down(false);
        a.write("save/slot1.sav", "a2");
        match deletes {
            true => fs::remove_file(a.game.join("profile/mod.dat")).unwrap(),
            false => a.write("profile/user.dat", "p2"),
        }
        uploaded(a.sync());
        assert!(matches!(c.background(), Outcome::Conflict { .. }));
        if slow {
            [a.at(), c.at()].iter().for_each(|id| store.is_hours_ahead(id));
        }
        b.write("save/slot1.sav", "b2");

        match takes {
            true => drop(pulled(b.take().unwrap())),
            false => drop(uploaded(b.keep())),
        }
        store.down(true);
        if slow {
            b.write("save/slot1.sav", "b3");
            assert!(matches!(b.background(), Outcome::Queued { .. }));
        }
        if more {
            a.write("save/slot1.sav", "a3");
            a.write("profile/user.dat", "p3");
            assert!(matches!(a.background(), Outcome::Queued { .. }));
        }
        store.down(false);
        assert!(matches!(d.background(), Outcome::Conflict { .. }));
        if more {
            assert!(matches!(a.background(), Outcome::Conflict { .. }));
            store.is_hours_ahead(&a.at());
        }
        for _ in 0..4 {
            if matches!(b.background(), Outcome::Conflict { .. }) {
                b.keep();
            }
        }
        let user = match (more, deletes) {
            (true, _) => "p3",
            (_, true) => "p1",
            _ => "p2",
        };
        let slot = match (slow, takes) {
            (true, _) => "b3",
            (_, true) => "a2",
            _ => "b2",
        };
        let right = (Some(slot.to_string()), Some(user.to_string()), (!deletes).then(|| "m1".to_string()));
        let e = Device::new(tmp.path(), &store, "E", &BOTH);
        // B's version doesn't say that a file it has no place for was deleted: C and D keep it (#423).
        for (name, d) in [("A", &a), ("E", &e), ("C", &c), ("D", &d)].into_iter().take(if deletes { 2 } else { 4 }) {
            d.sync();
            let has = (d.read("save/slot1.sav"), d.read("profile/user.dat"), d.read("profile/mod.dat"));
            if has != right {
                wrong.push(format!("takes A's first: {takes}, both changed it: {both}, A deleted: {deletes}, slow: {slow}, A's next: {more}: {name} has {has:?}, not {right:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Nobody is asked about what isn't here. All of a folder stays as the one device has it that
/// changed it last, which is A each time:
///
/// - B changed both files of `profile` while apart, and the folder is gone since. A changed one
///   of them after that. They are never one of A's and one of B's, also where the save
///   locations name them one by one.
/// - B keeps only `save`. A put an older file into `profile`, and the version B is at was
///   deleted in the history since. B changed nothing there.
/// - The drive with A's `profile` isn't there, and A has 1.1.1: its next version is without the
///   folder, and doesn't say that nobody looked for it. B, without `profile`, played since.
#[test]
fn what_is_not_here_stays_as_one_device_left_it() {
    let _turn = take_turn();
    const ONE_BY_ONE: [&str; 3] = ["{install}/save/**", "{install}/profile/user.dat", "{install}/profile/mod.dat"];
    let (slot, user, other) = ("save/slot1.sav", "profile/user.dat", "profile/mod.dat");
    let write = |d: &Device, files: &[&str], content: &str, minute: u64| {
        for file in files {
            d.write(file, content);
            let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000 + 60 * minute);
            fs::File::options().write(true).open(d.game.join(file)).unwrap().set_modified(at).unwrap();
        }
    };
    let mut wrong = Vec::new();
    let cases = [("a folder", &BOTH[..], &BOTH[..]), ("one by one", &ONE_BY_ONE, &ONE_BY_ONE), ("deleted", &BOTH, &SAVE), ("1.1.1", &BOTH, &SAVE)];
    for (case, on_a, on_b) in cases {
        let tmp = tempfile::tempdir().unwrap();
        let store = Shared::default();
        let a = Device::new(tmp.path(), &store, "A", on_a);
        write(&a, &[slot, user, other], "1", 5);
        let first = uploaded(a.sync());
        let b = Device::new(tmp.path(), &store, "B", on_b);
        pulled(b.sync());
        let mut had = None;
        if case == "1.1.1" {
            had = Some((a.read(user), a.read(other)));
            a.remove("profile");
            write(&a, &[slot], "a", 6);
            store.is_of_1_1_1(&uploaded(a.sync()), "install/save/");
            store.down(true);
            write(&b, &[slot], "b", 7);
            assert!(matches!(b.background(), Outcome::Queued { .. }));
            store.down(false);
        } else if case == "deleted" {
            write(&a, &[slot, other], "a", 3);
            uploaded(a.sync());
            let ctx = a.ctx();
            sync::delete_snapshot(&ctx, &ctx.game(KEY).unwrap(), &first).unwrap();
            write(&b, &[slot], "b", 6);
        } else {
            store.down(true);
            write(&b, &[slot, user, other], "b", 6);
            assert!(matches!(b.background(), Outcome::Queued { .. }));
            store.down(false);
            write(&a, &[slot, user], "a", 7);
            uploaded(a.sync());
            b.remove("profile");
        }
        let has = |d: &Device| (d.read(user), d.read(other));
        let had = had.unwrap_or_else(|| has(&a));
        assert!(matches!(b.background(), Outcome::Conflict { .. }));
        uploaded(b.keep());
        let d = Device::new(tmp.path(), &store, "D", on_a);
        for (name, d) in [("A", &a), ("D", &d)] {
            pulled(d.sync());
            if has(d) != had || d.read(slot).as_deref() != Some("b") {
                wrong.push(format!("{case}: {name} has {:?}, not {had:?}", has(d)));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Somebody kept one side over another before. That side doesn't go on from the other one, it
/// only lies on top of it. And a version from a device without the folder says nothing about
/// what is in there, it only took that along. So what isn't here never goes back to what it was
/// before a change:
///
/// - Two computers. B played, which changed both of its folders. A kept its own saves over that.
///   B played on offline, with its second folder gone (on a card), and keeps its own saves.
/// - Three. A changed `profile`, C kept its own saves over that. B has no place for `profile`,
///   was at the version of A, played offline, and keeps its own saves.
/// - The same, but B was online: what C has went along with its saves. Then A played on, and B
///   keeps its own saves once more.
/// - The same, but C took that from B, and played on with it, before A did.
/// - B has no place for it, A changed it, and the version both went on from is deleted. B keeps
///   its own saves, and nobody can tell then. A played on before it saw that, and B keeps its
///   own saves once more.
#[test]
fn what_is_not_here_never_goes_back_to_before_a_change() {
    let _turn = take_turn();
    for case in ["two", "three", "took along", "played on with it", "deleted"] {
        let tmp = tempfile::tempdir().unwrap();
        let store = Shared::default();
        let played = |d: &Device, slot: &str| d.write("save/slot1.sav", slot);
        let changed = |d: &Device, slot: &str| {
            played(d, slot);
            d.write("profile/user.dat", "new");
            uploaded(d.sync())
        };
        let offline = |d: &Device, slot: &str| {
            store.down(true);
            played(d, slot);
            d.background();
            store.down(false);
        };
        let keeps = |d: &Device| {
            while matches!(d.background(), Outcome::Conflict { .. }) {
                d.keep();
            }
        };

        let a = Device::new(tmp.path(), &store, "A", &BOTH);
        played(&a, "a1");
        a.write("profile/user.dat", "old");
        let first = uploaded(a.sync());
        let b = Device::new(tmp.path(), &store, "B", if case == "two" { &BOTH } else { &SAVE });
        let c = Device::new(tmp.path(), &store, "C", &BOTH);
        pulled(b.sync());
        pulled(c.sync());
        match case {
            "two" => {
                changed(&b, "b2");
                played(&a, "a3");
                keeps(&a);
                fs::rename(b.game.join("profile"), tmp.path().join("card")).unwrap();
                offline(&b, "b4");
            }
            "deleted" => {
                changed(&a, "a2");
                offline(&b, "b3");
                let ctx = a.ctx();
                sync::delete_snapshot(&ctx, &ctx.game(KEY).unwrap(), &first).unwrap();
                keeps(&b);
                offline(&a, "a4");
                a.background();
                played(&b, "b5");
            }
            _ => {
                changed(&a, "a2");
                pulled(b.sync());
                played(&c, "c3");
                keeps(&c);
                if case == "three" {
                    offline(&b, "b4");
                } else {
                    played(&b, "b4");
                    keeps(&b);
                    if case == "played on with it" {
                        pulled(c.take().unwrap());
                        played(&c, "c5");
                        uploaded(c.sync());
                    }
                    offline(&a, "a6");
                    a.background();
                }
            }
        }
        keeps(&b);
        pulled(a.take().unwrap());
        assert_eq!(a.read("profile/user.dat").as_deref(), Some("new"), "{case}");
    }
}

/// Offline and watched, this device writes `saves` where it is at.
fn played_offline(store: &Shared, on: &Device, saves: &str) {
    store.down(true);
    on.plays(&[("save/slot1.sav", saves)]);
    assert!(matches!(on.background(), Outcome::Queued { .. }));
    store.down(false);
}

/// What was played on from a version goes up over the same saves chosen elsewhere, without a
/// question. Not when D's other folder went along with the version H made of them: nobody asked
/// L's user about that one. Nor when what was played has been in the cloud and was given up there.
#[test]
fn only_the_very_version_chosen_is_gone_on_from() {
    let _turn = take_turn();
    for swapped in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let store = Shared::default();
        let (d, h, _first) = two_devices(tmp.path(), &store);
        h.write("save/slot1.sav", "h2");
        let h2 = uploaded(h.sync());
        let l = Device::new(tmp.path(), &store, "L", &BOTH);
        assert_eq!(pulled(l.sync()), h2);

        // H keeps one of the two save folders. Its user kept what is there over D's.
        store.down(true);
        d.write("save/slot1.sav", "d2");
        if swapped {
            d.write("profile/user.dat", "p2");
        }
        assert!(matches!(d.background(), Outcome::Queued { .. }));
        store.down(false);
        d.background();
        assert!(matches!(h.before_launch(), Outcome::Conflict { .. }));
        uploaded(h.keep());

        played_offline(&store, &l, "l3");
        let out = l.background();
        assert_eq!(matches!(out, Outcome::Conflict { .. }), swapped, "{out:?}");
    }
    for deleted in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let store = Shared::default();
        let (d, _, first) = two_devices(tmp.path(), &store);
        let l = Device::new(tmp.path(), &store, "L", &BOTH);
        assert_eq!(pulled(l.sync()), first);
        played_offline(&store, &l, "l2");

        // The same saves, brought to D by hand. Its user went back, and deleted them.
        d.write("save/slot1.sav", "l2");
        let unwanted = uploaded(d.sync());
        let (ctx, entry) = (d.ctx(), d.ctx().game(KEY).unwrap());
        uploaded(sync::restore(&ctx, &entry, &first).unwrap());
        if deleted {
            sync::delete_snapshot(&ctx, &entry, &unwanted).unwrap();
        }
        let out = l.background();
        assert!(matches!(out, Outcome::Conflict { .. }), "deleted={deleted}: {out:?}");
    }
}

/// B's saves are gone, or some of them, and somebody saw it. What the game saves then began
/// anew, and B's user is asked, although the newest version is the one B had. Not about saves
/// that came back as they were, were taken back or couldn't be read, nor when the game
/// itself deleted them.
#[test]
fn what_is_saved_where_saves_were_gone_is_asked_about() {
    let _turn = take_turn();
    const ALL: [&str; 2] = ["save", "profile"];
    let move_all =
        |b: &Device, from: &str, to: &str| ALL.iter().for_each(|f| fs::rename(b.game.join(format!("{from}{f}")), b.game.join(format!("{to}{f}"))).unwrap());
    // On a memory card that is taken out an hour after it was written to.
    let out = |b: &Device| {
        let then = std::time::SystemTime::now() - Duration::from_secs(3600);
        for file in ALL.iter().flat_map(|f| fs::read_dir(b.game.join(f)).unwrap()) {
            fs::File::options().write(true).open(file.unwrap().path()).unwrap().set_modified(then).unwrap();
        }
        move_all(b, "", "card ");
    };
    let back = |b: &Device| move_all(b, "card ", "");
    let new = |b: &Device| b.write("save/slot1.sav", "level 1");
    let offline = |b: &Device, f: &dyn Fn()| {
        b.store.down(true);
        f();
        b.store.down(false);
    };
    // What happens on B, and whether its user is asked after playing.
    type Row<'a> = (&'a str, bool, &'a dyn Fn(&Device));
    let rows: [Row; 22] = [
        ("a page is open", true, &|b| {
            out(b);
            b.status();
            new(b);
        }),
        ("a page is open and the cloud is away", true, &|b| {
            out(b);
            offline(b, &|| assert_eq!(b.status(), Status::Offline));
            new(b);
        }),
        ("the background looks", true, &|b| {
            out(b);
            missing(b.background());
            new(b);
        }),
        ("the background looks while the cloud is away", true, &|b| {
            out(b);
            offline(b, &|| drop(b.background()));
            new(b);
        }),
        ("the tray sees the game start", true, &|b| {
            out(b);
            b.plays(&[("save/slot1.sav", "level 1")]);
        }),
        ("the game starts while the cloud is away", true, &|b| {
            out(b);
            offline(b, &|| drop(b.before_launch()));
            new(b);
        }),
        ("the game starts while syncing is paused", true, &|b| {
            out(b);
            b.pauses(|| b.before_launch());
            new(b);
        }),
        ("the user starts the game while its saves are downloaded", true, &|b| {
            out(b);
            b.starts_without_waiting();
            b.plays(&[("save/slot1.sav", "level 1")]);
        }),
        ("the game left none", true, &|b| {
            out(b);
            b.plays(&[]);
            new(b);
        }),
        ("one of two folders, seen by a page", true, &|b| {
            b.remove("profile");
            b.status();
            b.write("profile/user.dat", "new");
        }),
        ("one of two folders, and it has another file by now", true, &|b| {
            b.remove("profile");
            b.status();
            b.write("profile/other.dat", "new");
        }),
        ("one of two folders, while the game is played", true, &|b| {
            b.remove("profile");
            let (entry, since) = (b.ctx().game(KEY).unwrap(), chrono::Utc::now());
            let here = sync::check(&b.ctx(), &entry).local_hash.unwrap();
            sync::note_start_as(&entry, since, &here);
            b.write("profile/user.dat", "new");
            let done_writing = Terms { quiet: Duration::ZERO, largest: u64::MAX };
            assert_ne!(sync::checkpoint(&b.ctx(), &entry, done_writing, None).unwrap().kept, Kept::Uploaded);
            sync::note_end(&entry, &Sitting::new(since));
        }),
        ("one of two folders, and what was played meanwhile went up", true, &|b| {
            b.remove("profile");
            b.write("save/slot1.sav", "a2");
            uploaded(b.after_playing());
            b.write("profile/user.dat", "new");
        }),
        ("they come back as they were", false, &|b| {
            out(b);
            b.status();
            offline(b, &|| b.plays(&[]));
            back(b);
            assert_eq!(b.status(), Status::Synced);
            b.write("save/slot1.sav", "a2");
        }),
        ("they come back with what nobody saw before", false, &|b| {
            b.write("save/slot1.sav", "a2");
            out(b);
            b.status();
            back(b);
            assert_eq!(b.status(), Status::LocalChanged);
        }),
        ("only one of two folders comes back", true, &|b| {
            out(b);
            b.status();
            fs::rename(b.game.join("card save"), b.game.join("save")).unwrap();
            b.status();
            b.write("profile/user.dat", "new");
        }),
        ("one of two folders comes back as it was", false, &|b| {
            fs::rename(b.game.join("profile"), b.game.join("card")).unwrap();
            b.status();
            fs::rename(b.game.join("card"), b.game.join("profile")).unwrap();
            b.plays(&[("profile/user.dat", "p2")]);
        }),
        ("one of two folders comes back with nothing in it", false, &|b| {
            b.remove("profile");
            b.status();
            fs::create_dir(b.game.join("profile")).unwrap();
            b.write("save/slot2.sav", "a2");
        }),
        ("they can't be read", false, &|b| {
            let held = |what: What, file: &Path| match what == What::Read && ALL.iter().any(|f| file.ends_with(f)) {
                true => Err(std::io::ErrorKind::PermissionDenied.into()),
                false => Ok(()),
            };
            moment::watch(held, || b.status());
            new(b);
        }),
        ("one of two folders can't be read", false, &|b| {
            let held = |what: What, file: &Path| match what == What::Read && file.ends_with("profile") {
                true => Err(std::io::ErrorKind::PermissionDenied.into()),
                false => Ok(()),
            };
            let (entry, since) = (b.ctx().game(KEY).unwrap(), chrono::Utc::now());
            moment::watch(held, || {
                b.status();
                sync::note_start(&entry, since);
            });
            b.write("profile/user.dat", "p2");
            sync::note_end(&entry, &Sitting::new(since));
        }),
        ("the user takes them back, or the launch does", false, &|b| {
            for back in [|b: &Device| b.take().unwrap(), Device::before_launch] {
                for gone in [&ALL[..], &ALL[1..]] {
                    gone.iter().for_each(|folder| b.remove(folder));
                    b.status();
                    pulled(back(b));
                }
            }
            b.write("save/slot1.sav", "a2");
            b.write("profile/user.dat", "p2");
        }),
        ("the game deletes them", false, &|b| {
            let (entry, since) = (b.ctx().game(KEY).unwrap(), chrono::Utc::now());
            sync::note_start(&entry, since);
            out(b);
            b.status();
            new(b);
            sync::note_end(&entry, &Sitting::new(since));
        }),
    ];
    for (case, asks, happens) in rows {
        let tmp = tempfile::tempdir().unwrap();
        let store = Shared::default();
        let (a, b, _first) = two_alike(tmp.path(), &store);
        happens(&b);
        let done = b.after_playing();
        if !asks {
            uploaded(done);
            continue;
        }
        let Outcome::Conflict { who_changed, .. } = done else { panic!("{case}: {done:?}") };
        assert_eq!(who_changed, WhoChanged::Anew, "{case}");
        a.before_launch();
        assert_ne!(a.read("save/slot1.sav").as_deref(), Some("level 1"), "{case}");
        assert_eq!(a.read("profile/user.dat").as_deref(), Some("p1"), "{case}");
    }
}

/// B's saves are gone, and it is played from the start while the cloud is away. Whoever
/// syncs first then, whether A's user backed up meanwhile, and whether 1.1.1 dropped what the
/// state said of it: both are asked, and A has its saves until its user chose.
#[test]
fn what_began_anew_offline_goes_over_nobodys_saves() {
    let _turn = take_turn();
    for case in 0..8 {
        let [backs_up, a_first, forgets] = [1, 2, 4].map(|bit| case & bit > 0);
        let tmp = tempfile::tempdir().unwrap();
        let store = Shared::default();
        let (a, b, _first) = two_alike(tmp.path(), &store);
        store.down(true);
        if backs_up {
            let ctx = a.ctx();
            assert!(matches!(sync::backup_now(&ctx, &ctx.game(KEY).unwrap(), "mine").unwrap(), Outcome::Queued { .. }));
        }
        b.remove("save");
        b.remove("profile");
        b.before_launch();
        b.plays(&[("save/slot1.sav", "level 1")]);
        assert!(matches!(b.after_playing(), Outcome::Queued { .. }));
        if forgets {
            b.activate();
            state::update_game(KEY, |g| (g.anew, g.apart, g.watched) = (false, false, None)).unwrap();
        }
        store.down(false);
        if a_first {
            a.before_launch();
        }
        let on_b = b.before_launch();
        assert!(matches!(on_b, Outcome::Conflict { who_changed: WhoChanged::Anew, .. }), "{case}: {on_b:?}");
        assert!(matches!(a.before_launch(), Outcome::Conflict { .. } | Outcome::UpToDate), "{case}");
        assert_eq!(a.read("save/slot1.sav").as_deref(), Some("a1"), "{case}");
        let e = Device::new(tmp.path(), &store, "E", &BOTH);
        e.before_launch();
        assert_ne!(e.read("save/slot1.sav").as_deref(), Some("level 1"), "{case}");
    }
}
