//! Files of a save line that a device doesn't hold. Save locations are each
//! device's own, so one device may keep fewer of a game's files than
//! another: a restore leaves the others out. The device is at that version
//! all the same. Its saves are compared with those files along, and a
//! version it makes takes them over as they are: a file that is not here
//! says nothing about whether it was deleted.
//!
//! The data directory is chosen through an environment variable, so the
//! tests take turns.

use anyhow::Result;
use ludonimbus_core::cloud::memory::Memory;
use ludonimbus_core::cloud::store::{Entry, Store};
use ludonimbus_core::cloud::{v2, Cloud, Unavailable};
use ludonimbus_core::config::{self, AppConfig, CloudConfig, GameEntry};
use ludonimbus_core::snapshot::Trigger;
use ludonimbus_core::state;
use ludonimbus_core::sync::{self, Ctx, Outcome, Resolution, Status};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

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

    fn status(&self) -> Status {
        let ctx = self.ctx();
        sync::check(&ctx, &ctx.game(KEY).unwrap()).status
    }

    fn files_of(&self, id: &str) -> Vec<String> {
        let mut files: Vec<String> = self.ctx().cloud().unwrap().get_meta(KEY, id).unwrap().files.into_iter().map(|f| f.path).collect();
        files.sort();
        files
    }

    /// The folders version `id` says its device looked for saves in.
    fn scanned_of(&self, id: &str) -> Vec<String> {
        let mut scanned = self.ctx().cloud().unwrap().get_meta(KEY, id).unwrap().scanned.unwrap_or_default();
        scanned.sort();
        scanned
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
/// out, and what it uploads next still holds them.
#[test]
fn the_same_saves_as_another_version_are_that_version() {
    let _turn = take_turn();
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
    let third = uploaded(b.background());
    assert_eq!(b.files_of(&third), [PROFILE, SLOT]);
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
