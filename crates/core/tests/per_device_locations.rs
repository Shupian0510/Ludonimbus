//! Where a game keeps its saves belongs to each device (issue 253, and the
//! owner's rule of 2026-12-05): the locations written on one device are
//! never sent to another. What syncs is the saves, and a device puts them
//! where its own locations are: by the same file names, into its one free
//! location, or where the user says on the game's page. A restore removes
//! only files the version's device would have found.
//!
//! The data directory is chosen through an environment variable, so the
//! tests take turns.

use anyhow::Result;
use ludonimbus_core::bind::Bind;
use ludonimbus_core::cloud::memory::Memory;
use ludonimbus_core::cloud::store::{Entry, Store};
use ludonimbus_core::cloud::Cloud;
use ludonimbus_core::config::{self, AppConfig, CloudConfig, GameEntry};
use ludonimbus_core::snapshot::{self, FileEntry, Restore, Scanned, SnapshotMeta, Trigger};
use ludonimbus_core::sync::{self, Ctx, Outcome, Resolution, Status};
use ludonimbus_core::{placement, state};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

static ENV: Mutex<()> = Mutex::new(());

fn take_turn() -> MutexGuard<'static, ()> {
    ENV.lock().unwrap_or_else(|e| e.into_inner())
}

const KEY: &str = "tale";

/// One cloud in memory for every device of a test.
#[derive(Clone, Default)]
struct Shared(Arc<Memory>);

impl Store for Shared {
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
        self.0.list(dir)
    }
    fn read(&self, path: &str) -> Result<Option<Vec<u8>>> {
        self.0.read(path)
    }
    fn download(&self, path: &str, dest: &Path) -> Result<()> {
        self.0.download(path, dest)
    }
    fn write(&self, path: &str, data: &[u8]) -> Result<()> {
        self.0.write(path, data)
    }
    fn upload(&self, path: &str, src: &Path) -> Result<()> {
        self.0.upload(path, src)
    }
    fn remove(&self, path: &str) -> Result<()> {
        self.0.remove(path)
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
            // Picked from the cloud's list: its folders say nothing.
            record: Some(KEY.into()),
            name: "Tale".into(),
            exe: Some(dev.game.join("game.exe")),
            saves: strings(saves),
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

    fn entry(&self) -> GameEntry {
        self.activate();
        config::load().unwrap().game(KEY).unwrap().clone()
    }

    fn set_exclude(&self, exclude: &[&str]) {
        self.activate();
        config::update(|c| {
            c.game_mut(KEY).unwrap().exclude = strings(exclude);
            Ok(())
        })
        .unwrap();
    }

    fn meta(&self, id: &str) -> SnapshotMeta {
        self.ctx().cloud().unwrap().get_meta(KEY, id).unwrap()
    }

    fn write(&self, file: &str, content: &str) {
        let path = self.game.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn read(&self, file: &str) -> Option<String> {
        fs::read_to_string(self.game.join(file)).ok()
    }

    fn try_sync(&self, resolution: Resolution) -> Result<Outcome> {
        let ctx = self.ctx();
        sync::sync(&ctx, &ctx.game(KEY).unwrap(), resolution, Trigger::SyncNow)
    }

    fn sync(&self) -> Outcome {
        self.try_sync(Resolution::Auto).unwrap()
    }

    fn status(&self) -> Status {
        let ctx = self.ctx();
        sync::check(&ctx, &ctx.game(KEY).unwrap()).status
    }

    fn files_of(&self, id: &str) -> Vec<String> {
        let mut files: Vec<String> = self.meta(id).files.into_iter().map(|f| f.path).collect();
        files.sort();
        files
    }

    fn unplaced(&self) -> Option<state::Unplaced> {
        self.activate();
        state::game(KEY).unplaced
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

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// A starts the line with its saves in `save`.
fn first_device(root: &Path, store: &Shared, name: &str) -> (Device, String) {
    let a = Device::new(root, store, name, &["{install}/save/**"]);
    a.write("save/slot1.sav", "a1");
    a.write("save/slot2.sav", "a2");
    let first = uploaded(a.sync());
    assert_eq!(a.files_of(&first), ["install/save/slot1.sav", "install/save/slot2.sav"]);
    (a, first)
}

#[test]
fn each_device_keeps_the_saves_where_its_own_locations_are() {
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    found_by_name(&tmp.path().join("name"));
    asked_where(&tmp.path().join("asked"));
    no_location_here(&tmp.path().join("none"));
}

/// B keeps the game's saves in `profile` and has played it already: the
/// same file name says `profile` is the line's `save`. B notes that for
/// itself, writes the line's saves there, and uploads under the line's
/// paths; A never hears of `profile`.
fn found_by_name(root: &Path) {
    let store = Shared::default();
    let (a, first) = first_device(root, &store, "N-A");

    let b = Device::new(root, &store, "N-B", &["{install}/profile/**"]);
    b.write("profile/slot1.sav", "a1");
    b.write("profile/slot2.sav", "b2");
    // The page compares the same files as the same, before anything is noted.
    assert_eq!(b.status(), Status::Conflict);
    assert!(b.entry().folders_here.is_empty(), "a check notes nothing");
    b.write("profile/slot2.sav", "a2");
    assert_eq!(b.status(), Status::Synced, "the same saves in another folder");

    b.write("profile/slot2.sav", "b2");
    assert!(matches!(b.sync(), Outcome::Conflict { .. }));
    assert_eq!(b.entry().folders_here, vec![Bind::files("install/save", "install/profile")]);
    assert!(b.entry().saves == ["{install}/profile/**"], "its locations are as they were");

    assert_eq!(pulled(b.try_sync(Resolution::UseCloud(None)).unwrap()), first);
    assert_eq!(b.read("profile/slot2.sav").as_deref(), Some("a2"));
    assert!(!b.game.join("save").exists(), "nothing goes under the other device's folder");

    b.write("profile/slot3.sav", "b3");
    let second = uploaded(b.sync());
    assert_eq!(b.files_of(&second), ["install/save/slot1.sav", "install/save/slot2.sav", "install/save/slot3.sav"]);

    assert_eq!(pulled(a.sync()), second);
    assert_eq!(a.read("save/slot3.sav").as_deref(), Some("b3"));
    assert!(a.entry().folders_here.is_empty());
    assert!(!a.game.join("profile").exists());

    // B moves its saves elsewhere: the folder noted for `profile` goes.
    let mut moved = b.entry();
    moved.saves = strings(&["{install}/elsewhere/**"]);
    placement::tidy(&mut moved);
    assert!(moved.folders_here.is_empty());
    let mut kept = b.entry();
    kept.saves = strings(&["{install}/profile/**", "{install}/elsewhere/**"]);
    placement::tidy(&mut kept);
    assert_eq!(kept.folders_here, b.entry().folders_here);
}

/// B has two empty locations of its own: nothing says which is the line's
/// folder. Nothing is written; the game's page asks, and the folder the
/// user picks takes the saves from then on.
fn asked_where(root: &Path) {
    let store = Shared::default();
    let (a, first) = first_device(root, &store, "P-A");

    let b = Device::new(root, &store, "P-B", &["{install}/profile/**", "{install}/options/**"]);
    let e = b.try_sync(Resolution::Auto).unwrap_err();
    let asked = placement::place_needed(&e).unwrap_or_else(|| panic!("asks where the saves go: {e:#}"));
    assert_eq!((asked.folder.as_str(), asked.files), ("install/save", 2));
    let unplaced = b.unplaced().expect("the game page asks");
    assert_eq!((unplaced.folder.as_str(), unplaced.device.as_str(), unplaced.files), ("install/save", "P-A", 2));
    assert_eq!(unplaced.there.map(PathBuf::from), Some(a.game.join("save")));
    assert!(!b.game.join("save").exists() && !b.game.join("profile").exists(), "nothing was written");

    fs::create_dir_all(b.game.join("profile")).unwrap();
    b.activate();
    placement::place_here(KEY, &b.game.join("profile")).unwrap();
    let entry = b.entry();
    assert_eq!(entry.saves, ["{install}/profile/**", "{install}/options/**"], "a location already");
    assert_eq!(entry.folders_here, vec![Bind::files("install/save", "install/profile")]);
    assert!(b.unplaced().is_none());

    assert_eq!(pulled(b.sync()), first);
    assert_eq!(b.read("profile/slot1.sav").as_deref(), Some("a1"));
    assert_eq!(b.read("profile/slot2.sav").as_deref(), Some("a2"));
    assert!(matches!(b.sync(), Outcome::UpToDate));
}

/// The game came to B without a location (A's were A's alone): the
/// page asks at the first sync, and the folder picked becomes one.
fn no_location_here(root: &Path) {
    let store = Shared::default();
    let (_a, first) = first_device(root, &store, "Z-A");

    let b = Device::new(root, &store, "Z-B", &[]);
    let e = b.try_sync(Resolution::Auto).unwrap_err();
    assert!(placement::place_needed(&e).is_some(), "{e:#}");
    assert_eq!(b.unplaced().map(|u| (u.folder, u.files)), Some(("install/save".to_string(), 2)));

    fs::create_dir_all(b.game.join("Saved Games")).unwrap();
    b.activate();
    placement::place_here(KEY, &b.game.join("Saved Games")).unwrap();
    let entry = b.entry();
    assert_eq!(entry.saves, ["{install}/Saved Games/**"]);
    assert_eq!(entry.folders_here, vec![Bind::files("install/save", "install/Saved Games")]);

    assert_eq!(pulled(b.sync()), first);
    assert_eq!(b.read("Saved Games/slot1.sav").as_deref(), Some("a1"));
}

/// A version's files and a restore of them with `how`, for a game whose
/// folder is `install`.
struct Restorer {
    _tmp: tempfile::TempDir,
    install: PathBuf,
    versions: PathBuf,
    game: GameEntry,
    n: usize,
}

impl Restorer {
    fn new(saves: &[&str]) -> Restorer {
        let tmp = tempfile::tempdir().unwrap();
        std::env::set_var("LUDONIMBUS_HOME", tmp.path().join("data"));
        let install = tmp.path().join("game");
        fs::create_dir_all(&install).unwrap();
        fs::write(install.join("game.exe"), b"exe").unwrap();
        let game = GameEntry { key: KEY.into(), name: "Tale".into(), exe: Some(install.join("game.exe")), saves: strings(saves), ..Default::default() };
        config::update(|c| {
            c.games = vec![game.clone()];
            Ok(())
        })
        .unwrap();
        Restorer { versions: tmp.path().join("versions"), _tmp: tmp, install, game, n: 0 }
    }

    fn put(&self, file: &str, content: &str) {
        let p = self.install.join(file);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, content).unwrap();
    }

    fn read(&self, file: &str) -> Option<String> {
        fs::read_to_string(self.install.join(file)).ok()
    }

    /// The files the restore left out.
    fn restore(&mut self, files: &[(&str, &str)], how: &Restore) -> Result<Vec<String>> {
        self.n += 1;
        let dir = self.versions.join(self.n.to_string());
        let entries: Vec<FileEntry> = files
            .iter()
            .map(|(path, content)| {
                let p = path.split('/').fold(dir.clone(), |p, c| p.join(c));
                fs::create_dir_all(p.parent().unwrap()).unwrap();
                fs::write(&p, content).unwrap();
                FileEntry { path: path.to_string(), size: content.len() as u64, hash: blake3::hash(content.as_bytes()).to_hex().to_string(), mtime: 0 }
            })
            .collect();
        snapshot::apply_dir(&dir, &entries, how, &self.game)
    }
}

fn looked_for(saves: &[&str], exclude: &[&str]) -> Scanned {
    Scanned { saves: strings(saves), exclude: strings(exclude) }
}

#[test]
fn a_restore_removes_only_what_the_versions_device_looked_at() {
    let _turn = take_turn();
    let mut r = Restorer::new(&["{install}/save/**", "{install}/mods/**"]);
    r.put("save/slot1.sav", "old");
    r.put("save/stale.sav", "gone there");
    r.put("mods/settings.cfg", "mine");

    // From a device that looked only in `save`: what this one keeps in
    // `mods` was never its to remove (before, it went).
    let save_only = looked_for(&["install/save"], &[]);
    r.restore(&[("install/save/slot1.sav", "new")], &Restore { scanned: Some(&save_only), ..Default::default() }).unwrap();
    assert_eq!(r.read("save/slot1.sav").as_deref(), Some("new"));
    assert_eq!(r.read("save/stale.sav"), None, "it looked in `save` and had no such file");
    assert_eq!(r.read("mods/settings.cfg").as_deref(), Some("mine"));

    // From one that looked in `mods` too and found nothing there.
    let both = looked_for(&["install/mods", "install/save"], &[]);
    r.restore(&[("install/save/slot1.sav", "newer")], &Restore { scanned: Some(&both), ..Default::default() }).unwrap();
    assert_eq!(r.read("mods/settings.cfg"), None);
}

/// A version from before versions said what was looked for (1.1 and older):
/// the locations here that its files are in say it.
#[test]
fn a_version_that_doesnt_say_goes_by_the_locations_its_files_are_in() {
    let _turn = take_turn();
    // Some of them start in a folder that others are in.
    let mut r = Restorer::new(&["{install}/*.sav", "{install}/*.bak", "{install}/save/**", "{install}/save/quick/*.sav", "{install}/mods/**"]);
    let all = ["slot1.bak", "slot2.sav", "mods/settings.cfg", "save/slot2.sav", "save/quick/q.sav"];
    let mut after = |file: &str| -> Vec<&str> {
        all.iter().for_each(|f| r.put(f, "here"));
        r.restore(&[(file, "new")], &Restore::default()).unwrap();
        all.into_iter().filter(|f| r.read(f).is_some()).collect()
    };
    // Before, whatever was found below the folder one of them starts in went.
    assert_eq!(after("install/slot1.sav"), ["mods/settings.cfg", "save/slot2.sav", "save/quick/q.sav"]);
    assert_eq!(after("install/save/slot1.sav"), ["slot1.bak", "slot2.sav", "mods/settings.cfg"]);
}

/// Not all that is in a folder is looked for by a device that names the
/// files in it, or leaves some out. What looks like a wildcard in the name
/// of a folder is written so that it is none.
#[test]
fn a_restore_goes_by_the_wildcards_of_the_versions_device() {
    let _turn = take_turn();
    let mut r = Restorer::new(&["{install}/save/**", "{install}/[[]old[]]/**"]);
    let all = ["[old]/a.sav", "[old]/b.log", "save/cache/c.sav", "save/notes.txt", "save/stale.sav", "save/sub/deep.sav"];
    let left = |r: &Restorer| -> Vec<&str> { all.into_iter().filter(|f| r.read(f).is_some()).collect() };
    let mut after = |scanned: Option<&Scanned>| {
        all.iter().for_each(|f| r.put(f, "here"));
        r.restore(&[("install/save/slot1.sav", "new")], &Restore { scanned, ..Default::default() }).unwrap();
        left(&r)
    };
    assert_eq!(
        after(Some(&looked_for(&["install/save/*.SAV"], &[]))),
        ["[old]/a.sav", "[old]/b.log", "save/cache/c.sav", "save/notes.txt", "save/sub/deep.sav"]
    );
    assert_eq!(
        after(Some(&looked_for(&["install/[[]old[]]", "install/save"], &["install/**/*.log", "install/save/cache"]))),
        ["[old]/b.log", "save/cache/c.sav"]
    );
    // A wildcard this build can't read: nobody knows what it names.
    assert_eq!(after(Some(&looked_for(&["install/save"], &["install/{"]))), all);
    // It looked for nothing at all, or doesn't say.
    assert_eq!(after(Some(&looked_for(&[], &[]))), all);
    assert_eq!(after(None), ["[old]/a.sav", "[old]/b.log"]);
}

/// The same place by another name: a location is written with one folder of
/// the user's on one device, and with another one on the other.
#[test]
fn a_restore_goes_by_the_place_a_folder_is_in() {
    let _turn = take_turn();
    let mut r = Restorer::new(&["{install}/save/**"]);
    r.game.roots = [("home".to_string(), r.install.parent().unwrap().display().to_string())].into();
    r.put("save/stale.sav", "gone there");
    r.put("save/cache/c.sav", "mine");
    let there = looked_for(&["home/game/save"], &["home/game/save/cache"]);
    r.restore(&[("install/save/slot1.sav", "new")], &Restore { scanned: Some(&there), ..Default::default() }).unwrap();
    assert_eq!(r.read("save/stale.sav"), None);
    assert_eq!(r.read("save/cache/c.sav").as_deref(), Some("mine"));

    // Where a folder here stands for another one of the line's, it has no
    // other name: that device looked for other files there.
    r.game.folders_here = vec![Bind::files("drive-d/Tale", "install/save")];
    r.put("save/stale.sav", "mine, too");
    r.restore(&[("drive-d/Tale/slot1.sav", "newer")], &Restore { scanned: Some(&there), ..Default::default() }).unwrap();
    assert_eq!(r.read("save/slot1.sav").as_deref(), Some("newer"));
    assert_eq!(r.read("save/stale.sav").as_deref(), Some("mine, too"));
    let there = looked_for(&["drive-d/Tale"], &["drive-d/Tale/cache"]);
    r.restore(&[("drive-d/Tale/slot1.sav", "newest")], &Restore { scanned: Some(&there), ..Default::default() }).unwrap();
    assert_eq!(r.read("save/stale.sav"), None);
    assert_eq!(r.read("save/cache/c.sav").as_deref(), Some("mine"));
}

/// B keeps the line's `save` in `profile`, and leaves some of what is in it
/// out, after both had it. Its version says so by the line's paths.
#[test]
fn what_is_left_out_of_a_folder_here_is_left_alone_in_the_lines() {
    let _turn = take_turn();
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let (a, first) = first_device(tmp.path(), &store, "L-A");
    a.write("save/replays/r1.rep", "r1");
    let second = uploaded(a.sync());
    assert_eq!(a.meta(&second).scanned, Some(looked_for(&["install/save"], &[])));

    let b = Device::new(tmp.path(), &store, "L-B", &["{install}/profile/**"]);
    assert_eq!(pulled(b.sync()), second);
    assert_eq!(b.read("profile/replays/r1.rep").as_deref(), Some("r1"));
    b.set_exclude(&["{install}/**/*.rep", "{install}/profile/cache/**"]);
    b.write("profile/slot1.sav", "b1");
    fs::remove_file(b.game.join("profile/slot2.sav")).unwrap();
    let third = uploaded(b.sync());
    assert_eq!(b.files_of(&third), ["install/save/slot1.sav"]);
    assert_eq!(b.meta(&third).scanned, Some(looked_for(&["install/save"], &["install/**/*.rep", "install/save/**/*.rep", "install/save/cache"])));

    assert_eq!(pulled(a.sync()), third);
    assert_eq!(a.read("save/slot1.sav").as_deref(), Some("b1"));
    assert_eq!(a.read("save/slot2.sav"), None, "deleted on B");
    assert_eq!(a.read("save/replays/r1.rep").as_deref(), Some("r1"), "only left out on B");

    // A build in between wrote a list of folders: a version that doesn't say.
    let mut json = serde_json::to_value(a.meta(&first)).unwrap();
    assert_eq!(json["scanned"], serde_json::json!({ "saves": ["install/save"] }));
    json["scanned"] = serde_json::json!(["install/save"]);
    assert_eq!(serde_json::from_value::<SnapshotMeta>(json).unwrap().scanned, None);
}

/// A version of the game that shares another one's line looks for what its
/// bindings name of it, and leaves out what it leaves out, by that line's
/// paths.
#[test]
fn a_version_that_shares_a_line_looks_for_what_its_bindings_name() {
    let _turn = take_turn();
    let mut r = Restorer::new(&["{install}/save/**"]);
    r.game.bind = vec![Bind::some("appdata/Tale/saves", "install/save/user", "*.sav"), Bind::files("appdata/Tale/options", "install/save/options")];
    r.game.exclude = strings(&["{install}/save/user/auto*", "{install}/elsewhere/**"]);
    r.put("save/user/slot1.sav", "old");
    r.put("save/options/keys.cfg", "old");
    let here = snapshot::scanned(&r.game, &snapshot::local_state(&r.game).unwrap());
    assert_eq!(here, looked_for(&["appdata/Tale/options", "appdata/Tale/saves/*.sav"], &["appdata/Tale/saves/auto*"]));

    // A version of the line's own: its device looked for the saves, not the
    // options, and leaves the quick saves out.
    for f in ["save/user/quick.sav", "save/user/stale.sav"] {
        r.put(f, "here");
    }
    let there = looked_for(&["appdata/Tale/saves"], &["appdata/Tale/saves/quick*"]);
    r.restore(&[("appdata/Tale/saves/slot1.sav", "new")], &Restore { scanned: Some(&there), ..Default::default() }).unwrap();
    assert_eq!(r.read("save/user/slot1.sav").as_deref(), Some("new"));
    assert_eq!(r.read("save/user/stale.sav"), None);
    assert_eq!(r.read("save/user/quick.sav").as_deref(), Some("here"));
    assert_eq!(r.read("save/options/keys.cfg").as_deref(), Some("old"));
}

#[test]
fn a_restore_says_which_files_it_left_out() {
    let _turn = take_turn();
    // This device keeps the game's saves in `save` only.
    let mut r = Restorer::new(&["{install}/save/**"]);
    let left = r.restore(&[("install/save/slot1.sav", "a1"), ("install/profile/user.dat", "p1")], &Restore::default()).unwrap();
    assert_eq!(left, ["install/profile/user.dat"]);
    assert_eq!(r.read("save/slot1.sav").as_deref(), Some("a1"));
    assert!(!r.install.join("profile").exists());
    // Every file has a place: none is left out.
    assert!(r.restore(&[("install/save/slot1.sav", "a2")], &Restore::default()).unwrap().is_empty());
}

#[test]
fn a_version_from_another_folder_goes_into_the_one_free_location() {
    let _turn = take_turn();
    let mut r = Restorer::new(&["{install}/profile/**"]);
    fs::create_dir_all(r.install.join("profile")).unwrap();
    let files = [("drive-d/Games/Tale/Saves/slot1.sav", "a1"), ("drive-d/Games/Tale/Saves/sub/slot2.sav", "a2")];

    // An older version: used for this restore, noted nowhere.
    r.restore(&files, &Restore::default()).unwrap();
    assert_eq!(r.read("profile/slot1.sav").as_deref(), Some("a1"));
    assert_eq!(r.read("profile/sub/slot2.sav").as_deref(), Some("a2"));
    assert!(config::load().unwrap().game(KEY).unwrap().folders_here.is_empty());

    // The line's newest: noted, so this device's next version keeps the line's paths.
    r.restore(&files, &Restore { keep_places: true, ..Default::default() }).unwrap();
    let game = config::load().unwrap().game(KEY).unwrap().clone();
    assert_eq!(game.folders_here, vec![Bind::files("drive-d/Games/Tale/Saves", "install/profile")]);
    let mut paths: Vec<String> = snapshot::local_state(&game).unwrap().entries.into_iter().map(|f| f.path).collect();
    paths.sort();
    assert_eq!(paths, ["drive-d/Games/Tale/Saves/slot1.sav", "drive-d/Games/Tale/Saves/sub/slot2.sav"]);
}

#[test]
fn files_that_fit_no_folder_of_their_own_are_not_asked_about() {
    let _turn = take_turn();
    // Two free locations and files in two folders of the version's: no
    // one folder to ask about, so the restore says nothing here is theirs.
    let mut r = Restorer::new(&["{install}/a/**", "{install}/b/**"]);
    let e = r.restore(&[("drive-d/x/one.sav", "1"), ("drive-e/y/two.sav", "2")], &Restore::default()).unwrap_err();
    assert!(placement::place_needed(&e).is_none(), "{e:#}");
    assert!(!r.install.join("a").exists() && !r.install.join("b").exists());
}
