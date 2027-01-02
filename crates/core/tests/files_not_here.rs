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
//!
//! The data directory is chosen through an environment variable, so the
//! tests take turns.

use anyhow::{bail, Result};
use ludonimbus_core::cloud::memory::Memory;
use ludonimbus_core::cloud::store::{Entry, Store};
use ludonimbus_core::cloud::{v2, Cloud, CloudGame, Unavailable};
use ludonimbus_core::config::{self, AppConfig, CloudConfig, GameEntry};
use ludonimbus_core::snapshot::{Scanned, Trigger};
use ludonimbus_core::state;
use ludonimbus_core::sync::{self, Ctx, Outcome, Resolution, Skip, Status};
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

/// One cloud in memory for every device of a test. It can be out of reach,
/// full, or not give one of its files.
#[derive(Clone, Default)]
struct Shared {
    inner: Arc<Memory>,
    down: Arc<AtomicBool>,
    full: Arc<AtomicBool>,
    refused: Arc<Mutex<Option<String>>>,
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

    /// Another device marks `version` as missing `packs`.
    fn mark(&self, version: &str, packs: &[&str]) {
        let manifest = self.path_of(&format!("{version}.json"));
        let missing = packs.iter().map(|p| p.to_string()).collect();
        let mark = v2::Mark { missing, since: Some(chrono::Utc::now()), device_id: "another".into(), ..Default::default() };
        self.inner.put(&manifest.replace(".json", v2::MARK_SUFFIX), &serde_json::to_vec(&mark).unwrap());
    }

    /// The pack of `version` was put back without `file`, by a device that
    /// found it nowhere.
    fn put_back_without(&self, version: &str, file: &str) {
        let path = self.path_of(&format!("{version}.zip"));
        let mut had = zip::ZipArchive::new(std::io::Cursor::new(self.inner.peek(&path).unwrap())).unwrap();
        let mut has = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for i in 0..had.len() {
            let entry = had.by_index_raw(i).unwrap();
            if entry.name() != format!("files/{file}") {
                has.raw_copy_file(entry).unwrap();
            }
        }
        assert_eq!(has.finish().map(|z| self.inner.put(&path, z.get_ref())).ok(), Some(()));
    }

    /// The pack `version` says `file` is in, unless it is its own.
    fn pack_of(&self, version: &str, file: &str) -> Option<String> {
        let manifest: v2::Manifest = serde_json::from_slice(&self.inner.peek(&self.path_of(&format!("{version}.json"))).unwrap()).unwrap();
        manifest.files.into_iter().find(|f| f.path == file).unwrap().pack
    }

    fn path_of(&self, name: &str) -> String {
        self.inner.paths().into_iter().find(|p| p.ends_with(&format!("/{name}"))).unwrap()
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
        if self.refused.lock().unwrap().as_ref().is_some_and(|name| path.ends_with(name.as_str())) {
            bail!("HTTP 403 for {path}");
        }
        self.inner.download(path, dest)
    }
    fn write(&self, path: &str, data: &[u8]) -> Result<()> {
        self.pass()?;
        self.inner.write(path, data)
    }
    fn upload(&self, path: &str, src: &Path) -> Result<()> {
        self.pass()?;
        if self.full.load(Ordering::SeqCst) {
            bail!("HTTP 507 for {path}");
        }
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

/// A mark on the version this device is at says that a pack is missing. It may
/// be another one, or be there all the same (whoever wrote the mark didn't
/// know every folder of the game, or it came back since). What a restore left
/// out here goes along as long as its pack is there.
#[test]
fn a_mark_alone_keeps_no_file_from_going_along() {
    let _turn = take_turn();
    for trigger in [Trigger::PreLaunch, Trigger::AutoExit] {
        for names in ["its pack", "another", "none"] {
            let tmp = tempfile::tempdir().unwrap();
            let store = Shared::default();
            let (a, b, first) = two_devices(tmp.path(), &store);
            store.mark(
                &first,
                match names {
                    "its pack" => vec![first.as_str()],
                    "another" => vec!["01J00000000000000000000000"],
                    _ => vec![],
                }
                .as_slice(),
            );

            b.write("save/slot1.sav", "b2");
            let second = uploaded(b.try_sync(Resolution::Auto, trigger).unwrap());
            assert_eq!(b.files_of(&second), [PROFILE, SLOT], "{trigger:?}, the mark names {names}");
            assert_eq!(b.left_out(), [PROFILE]);
            // Fetched and packed anew only where the mark is about its pack.
            let borrowed = (names == "another").then(|| first.clone());
            assert_eq!(store.pack_of(&second, PROFILE), borrowed, "{trigger:?}, the mark names {names}");
            // A device new to the game gets both, and the other one keeps them.
            let c = Device::new(tmp.path(), &store, "C", &BOTH);
            assert_eq!(pulled(c.sync()), second);
            assert_eq!(c.read("profile/user.dat").as_deref(), Some("p1"));
            assert_eq!(pulled(a.sync()), second);
            assert_eq!(a.read("profile/user.dat").as_deref(), Some("p1"));
        }
    }
}

/// The same for the files of a save folder that is gone here.
#[test]
fn a_mark_alone_gives_up_nothing_that_is_missing() {
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let (a, b, first) = two_alike(tmp.path(), &store);
    store.mark(&first, &[&first]);

    b.remove("profile");
    b.write("save/slot1.sav", "b2");
    let second = uploaded(b.background());
    assert_eq!(b.files_of(&second), [PROFILE, SLOT]);
    assert_eq!(b.scanned_of(&second), ["install/save"]);
    assert_eq!(b.status(), Status::SavesMissing);
    assert_eq!(pulled(a.sync()), second);
    // They are written back where the game keeps them.
    assert_eq!(pulled(b.before_launch()), second);
    assert_eq!(b.read("profile/user.dat").as_deref(), Some("p1"));
}

/// Nothing was played: the version this device is at is whole, files it has no
/// place for included, and its mark goes.
#[test]
fn a_device_that_keeps_fewer_files_takes_a_wrong_mark_away() {
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let (_a, b, first) = two_devices(tmp.path(), &store);
    store.mark(&first, &[&first]);

    assert!(matches!(b.try_sync(Resolution::Auto, Trigger::AutoExit).unwrap(), Outcome::UpToDate));
    assert!(store.marks().is_empty());
    assert_eq!(b.versions(), 1);
    assert_eq!(b.status(), Status::Synced);
}

/// A pack that was put back without one of its files is there, and only its
/// content says so. What it has goes along, and what it lacks doesn't: a
/// version that names it could never be fetched. A second copy, a damaged one,
/// takes nothing away from that.
#[test]
fn only_what_a_pack_lacks_is_given_up() {
    const WORLD: &str = "install/profile/world.dat";
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let a = Device::new(tmp.path(), &store, "A", &BOTH);
    a.write("save/slot1.sav", "a1");
    a.write("profile/user.dat", "p1");
    a.write("profile/world.dat", "w1");
    let first = uploaded(a.sync());
    let b = Device::new(tmp.path(), &store, "B", &SAVE);
    assert_eq!(pulled(b.sync()), first);
    assert_eq!(b.left_out(), [PROFILE, WORLD]);
    store.put_back_without(&first, PROFILE);
    store.mark(&first, &[&first]);
    let card = store.path_of("tale.json");
    let mut record: v2::GameRecord = serde_json::from_slice(&store.inner.peek(&card).unwrap()).unwrap();
    record.folders.push("tale-old".into());
    store.inner.put(&card, &serde_json::to_vec(&record).unwrap());
    store.inner.put(&v2::pack_path("tale-old", &first), b"half a pack");

    b.write("save/slot1.sav", "b2");
    let second = uploaded(b.try_sync(Resolution::Auto, Trigger::AutoExit).unwrap());
    assert_eq!(b.files_of(&second), [WORLD, SLOT]);
    assert_eq!(b.left_out(), [WORLD]);
    let c = Device::new(tmp.path(), &store, "C", &BOTH);
    assert_eq!(pulled(c.sync()), second);
    assert_eq!(c.read("profile/world.dat").as_deref(), Some("w1"));
    // A still has what is gone from the cloud, and brings it back.
    assert_eq!(pulled(a.sync()), second);
    assert_eq!(a.read("profile/user.dat").as_deref(), Some("p1"));
    let third = uploaded(a.background());
    assert_eq!(a.files_of(&third), [PROFILE, WORLD, SLOT]);
}

/// The file whose pack is gone has a place on this device by now, where it
/// never was. A version made here is without it, and doesn't say that it was
/// deleted: the other device may have the last copy.
#[test]
fn what_is_given_up_is_deleted_nowhere() {
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let (a, b, first) = two_devices(tmp.path(), &store);
    store.remove_all(&format!("{first}.zip"));
    store.mark(&first, &[&first]);

    b.set_saves(&BOTH);
    b.write("save/slot1.sav", "b2");
    let second = uploaded(b.try_sync(Resolution::Auto, Trigger::AutoExit).unwrap());
    assert_eq!(b.files_of(&second), [SLOT]);
    assert_eq!(b.looked_for(&second), Scanned { saves: vec!["install/profile".into(), "install/save".into()], exclude: vec![PROFILE.into()] });
    assert_eq!(pulled(a.sync()), second);
    assert_eq!(a.read("profile/user.dat").as_deref(), Some("p1"));
    let third = uploaded(a.background());
    assert_eq!(a.files_of(&third), [PROFILE, SLOT]);
    assert_eq!(pulled(b.sync()), third);
    assert_eq!(b.read("profile/user.dat").as_deref(), Some("p1"));
}

/// The version this device is at was let go: nobody could make it whole, or
/// the user deleted it. Its mark went with it, so its pack is looked into. The
/// file this device doesn't hold goes along when the pack has it; when it went
/// with the version, the saves here go on without it.
#[test]
fn what_went_with_a_version_let_go_is_given_up() {
    let _turn = take_turn();
    for (its_pack, has_it) in [("is there", true), ("was put back without it", false), ("is gone", false)] {
        let tmp = tempfile::tempdir().unwrap();
        let store = Shared::default();
        let (_a, b, first) = two_devices(tmp.path(), &store);
        store.remove_all(&format!("{first}.json"));
        match its_pack {
            "is there" => {}
            "is gone" => store.remove_all(&format!("{first}.zip")),
            _ => store.put_back_without(&first, PROFILE),
        }

        b.write("save/slot1.sav", "b2");
        let second = uploaded(b.try_sync(Resolution::Auto, Trigger::AutoExit).unwrap());
        assert_eq!(b.files_of(&second), if has_it { vec![PROFILE, SLOT] } else { vec![SLOT] }, "its pack {its_pack}");
        assert_eq!(b.left_out(), if has_it { vec![PROFILE] } else { vec![] });
        let c = Device::new(tmp.path(), &store, "C", &BOTH);
        assert_eq!(pulled(c.sync()), second);
        assert_eq!(c.read("save/slot1.sav").as_deref(), Some("b2"));
        assert_eq!(c.read("profile/user.dat").as_deref(), has_it.then_some("p1"));
    }
}

/// The version this device is at still waits here: it isn't among those of the
/// line, and nothing of it is gone for that.
#[test]
fn nothing_of_a_version_that_waits_here_is_given_up() {
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let (_a, b, first) = two_devices(tmp.path(), &store);
    // So the new version has the file in a pack of its own, not in the cloud
    // yet.
    store.mark(&first, &[&first]);
    store.full.store(true, Ordering::SeqCst);
    b.write("save/slot1.sav", "b2");
    assert!(b.try_sync(Resolution::Auto, Trigger::AutoExit).is_err());
    let second = b.at();
    assert_ne!(second, first);
    assert_eq!(b.status(), Status::Synced);
    store.full.store(false, Ordering::SeqCst);
    b.sync();
    assert_eq!(b.at(), second);
    assert_eq!(b.files_of(&second), [PROFILE, SLOT]);
}

/// The version this device is at is one of 0.6. Its files are in a zip beside
/// its manifest, which no new version may point into: marked, in the line no
/// longer, or neither, what this device has no place for is fetched from there
/// and packed anew. Without the zip it is gone.
#[test]
fn a_doubtful_version_of_0_6_gives_what_its_zip_has() {
    let _turn = take_turn();
    for (there, deleted) in [(true, false), (false, false), (true, true), (false, true)] {
        let tmp = tempfile::tempdir().unwrap();
        let store = Shared::default();
        let a = Device::new(tmp.path(), &store, "A", &BOTH);
        a.write("save/slot1.sav", "a1");
        a.write("profile/user.dat", "p1");
        let game = a.ctx().game(KEY).unwrap();
        let saves = ludonimbus_core::snapshot::local_state(&game).unwrap();
        let (old, zip) = ludonimbus_core::snapshot::build(&game, &saves, Trigger::AutoExit, None, ("d-06", "Old PC"), "").unwrap();
        store.inner.put(&format!("games/{KEY}/game.json"), &serde_json::to_vec(&CloudGame::from(&game)).unwrap());
        let beside = |ext: &str| format!("{}/{}.{ext}", v2::legacy_dir(KEY), old.id);
        store.inner.put(&beside("json"), &serde_json::to_vec(&old).unwrap());
        store.inner.upload(&beside("zip"), &zip).unwrap();
        let b = Device::new(tmp.path(), &store, "B", &SAVE);
        assert_eq!(pulled(b.sync()), old.id);
        assert_eq!(b.left_out(), [PROFILE]);

        let mark = v2::Mark { missing: vec![old.id.clone()], since: Some(chrono::Utc::now()), device_id: "another".into(), ..Default::default() };
        store.inner.put(&v2::mark_path(&v2::line_dir(KEY, "main"), &old.id), &serde_json::to_vec(&mark).unwrap());
        if !there {
            store.inner.remove(&beside("zip")).unwrap();
        }
        if deleted {
            store.inner.remove(&beside("json")).unwrap();
        }
        b.write("save/slot1.sav", "b2");
        let second = uploaded(b.try_sync(Resolution::Auto, Trigger::AutoExit).unwrap());
        let c = Device::new(tmp.path(), &store, "C", &BOTH);
        assert_eq!(pulled(c.sync()), second);
        assert_eq!(c.read("save/slot1.sav").as_deref(), Some("b2"));
        assert_eq!(c.read("profile/user.dat").as_deref(), there.then_some("p1"), "the zip is there: {there}, deleted: {deleted}");
        assert_eq!(b.left_out(), if there { vec![PROFILE] } else { vec![] });
    }
}

/// The pack a mark names is listed, and can't be fetched for now. What is in
/// it isn't known to be gone: the file goes along by reference, and is there
/// for everybody once the pack can be fetched again.
#[test]
fn a_pack_that_cannot_be_fetched_now_gives_nothing_up() {
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let (_a, b, first) = two_devices(tmp.path(), &store);
    store.mark(&first, &[&first]);

    *store.refused.lock().unwrap() = Some(format!("{first}.zip"));
    b.write("save/slot1.sav", "b2");
    let second = uploaded(b.try_sync(Resolution::Auto, Trigger::AutoExit).unwrap());
    assert_eq!(b.files_of(&second), [PROFILE, SLOT]);
    assert_eq!(b.left_out(), [PROFILE]);
    *store.refused.lock().unwrap() = None;
    let c = Device::new(tmp.path(), &store, "C", &BOTH);
    assert_eq!(pulled(c.sync()), second);
    assert_eq!(c.read("profile/user.dat").as_deref(), Some("p1"));
}

/// The version this device is at can't give the file it doesn't hold any more,
/// and the other device has made a newer one since. The user keeps the saves
/// here: the file goes along from the newer one, as it is by now. When that is
/// without it, this device still doesn't say that it was deleted.
#[test]
fn keeping_the_saves_here_takes_what_was_given_up_from_the_newest() {
    let _turn = take_turn();
    for newest_has_it in [true, false] {
        let tmp = tempfile::tempdir().unwrap();
        let store = Shared::default();
        let (a, b, first) = two_devices(tmp.path(), &store);
        a.write("save/slot1.sav", "a2");
        match newest_has_it {
            true => a.write("profile/user.dat", "p2"),
            false => fs::remove_file(a.game.join("profile/user.dat")).unwrap(),
        }
        let second = uploaded(a.sync());
        store.remove_all(&format!("{first}.zip"));
        store.mark(&first, &[&first]);

        // It has a place here by now, where it never was.
        b.set_saves(&BOTH);
        b.write("save/slot1.sav", "b2");
        assert!(matches!(b.sync(), Outcome::Conflict { .. }));
        let third = uploaded(b.keep());
        assert_ne!(second, third);
        let (files, without) = if newest_has_it { (vec![PROFILE, SLOT], vec![]) } else { (vec![SLOT], vec![PROFILE.to_string()]) };
        assert_eq!(b.files_of(&third), files);
        assert_eq!(b.looked_for(&third), Scanned { saves: vec!["install/profile".into(), "install/save".into()], exclude: without });
        let c = Device::new(tmp.path(), &store, "C", &BOTH);
        assert_eq!(pulled(c.sync()), third);
        assert_eq!((c.read("save/slot1.sav").as_deref(), c.read("profile/user.dat").as_deref()), (Some("b2"), newest_has_it.then_some("p2")));
    }
}

/// The user keeps the saves here while the line's newest version is marked:
/// the file this device doesn't hold goes along all the same, and the device
/// that changed it doesn't get an older one for it unasked.
#[test]
fn keeping_the_saves_here_goes_by_no_mark_either() {
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let (a, b, _first) = two_devices(tmp.path(), &store);
    a.write("save/slot1.sav", "a2");
    a.write("profile/user.dat", "p2");
    let second = uploaded(a.sync());
    b.write("save/slot1.sav", "b2");
    assert!(matches!(b.sync(), Outcome::Conflict { .. }));
    store.mark(&second, &[&second]);

    let third = uploaded(b.keep());
    assert_eq!(b.files_of(&third), [PROFILE, SLOT]);
    a.sync();
    assert_eq!(a.read("profile/user.dat").as_deref(), Some("p2"));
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
