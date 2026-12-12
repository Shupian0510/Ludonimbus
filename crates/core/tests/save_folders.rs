//! The save folders a game's page shows, and another folder picked in the
//! place of one of them (`saveplaces`): what it means for the version this
//! device is at, for the line, and for the other devices.
//!
//! Everything is in a temporary folder; the data directory is chosen
//! through an environment variable, so the tests take turns.

use anyhow::Result;
use ludonimbus_core::bind::Bind;
use ludonimbus_core::cloud::memory::Memory;
use ludonimbus_core::cloud::store::{Entry, Store};
use ludonimbus_core::cloud::Cloud;
use ludonimbus_core::config::{self, AppConfig, CloudConfig, GameEntry};
use ludonimbus_core::placement;
use ludonimbus_core::saveplaces::{self, FixedBy, SaveFolder};
use ludonimbus_core::snapshot::Trigger;
use ludonimbus_core::sync::{self, Ctx, Outcome, Resolution, Status};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

static ENV: Mutex<()> = Mutex::new(());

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

struct Setup {
    tmp: tempfile::TempDir,
    store: Shared,
    _turn: MutexGuard<'static, ()>,
}

impl Setup {
    fn new() -> Setup {
        let turn = ENV.lock().unwrap_or_else(|e| e.into_inner());
        Setup { tmp: tempfile::tempdir().unwrap(), store: Shared::default(), _turn: turn }
    }

    /// A device with the game, its roots in folders of its own.
    fn device(&self, name: &str, saves: &[&str]) -> Device {
        let base = self.tmp.path().join(name);
        let dev = Device { data: base.join("data"), roots: base.join("roots"), store: self.store.clone() };
        fs::create_dir_all(&dev.data).unwrap();
        dev.file("install/game.exe", "exe");
        dev.activate();
        let mut cfg = AppConfig::default();
        cfg.device.name = name.to_string();
        cfg.cloud = CloudConfig::None;
        cfg.games.push(GameEntry {
            key: KEY.into(),
            name: "Tale".into(),
            exe: Some(dev.path("install/game.exe")),
            saves: strings(saves),
            roots: dev.root_paths(),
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
}

struct Device {
    data: PathBuf,
    roots: PathBuf,
    store: Shared,
}

impl Device {
    fn root_paths(&self) -> BTreeMap<String, String> {
        ["home", "appdata", "localappdata", "documents", "xdgconfig", "xdgdata"].iter().map(|r| (r.to_string(), self.path(r).display().to_string())).collect()
    }

    fn activate(&self) {
        std::env::set_var("LUDONIMBUS_HOME", &self.data);
    }

    fn path(&self, logical: &str) -> PathBuf {
        logical.split('/').fold(self.roots.clone(), |p, c| p.join(c))
    }

    fn file(&self, logical: &str, content: &str) {
        let p = self.path(logical);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, content).unwrap();
    }

    fn read(&self, logical: &str) -> Option<String> {
        fs::read_to_string(self.path(logical)).ok()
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

    fn edit(&self, f: impl FnOnce(&mut GameEntry)) {
        self.activate();
        ludonimbus_core::games::update_game(KEY, |g| {
            f(g);
            Ok(())
        })
        .unwrap();
    }

    fn try_sync(&self, how: Resolution) -> Result<Outcome> {
        let ctx = self.ctx();
        sync::sync(&ctx, &ctx.game(KEY).unwrap(), how, Trigger::SyncNow)
    }

    fn upload(&self) -> Vec<String> {
        let id = match self.try_sync(Resolution::Auto).unwrap() {
            Outcome::Uploaded { id } => id,
            other => panic!("expected an upload, got {other:?}"),
        };
        let mut files: Vec<String> = self.ctx().cloud().unwrap().get_meta(KEY, &id).unwrap().files.into_iter().map(|f| f.path).collect();
        files.sort();
        files
    }

    fn status(&self) -> Status {
        let ctx = self.ctx();
        sync::check(&ctx, &ctx.game(KEY).unwrap()).status
    }

    /// The folders the page shows: below the roots, whether there, files.
    fn shown(&self) -> Vec<(String, bool, usize)> {
        let name = |f: &SaveFolder| Path::new(&f.path).strip_prefix(&self.roots).unwrap().to_string_lossy().replace('\\', "/");
        saveplaces::folders(&self.entry()).folders.iter().map(|f| (name(f), f.exists, f.files)).collect()
    }

    fn change(&self, from: &str, to: &str) -> Result<Option<saveplaces::PlacesBefore>> {
        self.activate();
        saveplaces::change(KEY, Some(&self.path(from)), &self.path(to))
    }
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

fn row(path: &str, exists: bool, files: usize) -> (String, bool, usize) {
    (path.to_string(), exists, files)
}

#[test]
fn the_folders_are_the_ones_to_open() {
    let s = Setup::new();
    let d = s.device("A", &["{appdata}/Tale/saves/**", "{documents}/Tale/*/slot.sav", "{install}/options.ini", "{home}/Gone/**"]);
    d.file("appdata/Tale/saves/deep/a.sav", "a");
    d.file("appdata/Tale/saves/b.sav", "bb");
    d.file("documents/Tale/7656/slot.sav", "c");
    d.file("install/options.ini", "o");
    // The start of the location, not the deepest folder with files; the
    // account's folder; the folder a single file is in; and one that is gone.
    assert_eq!(d.shown(), [row("appdata/Tale/saves", true, 2), row("documents/Tale/7656", true, 1), row("install", true, 1), row("home/Gone", false, 0)]);
    assert_eq!(saveplaces::folders(&d.entry()).folders[0].size, 3);
    assert_eq!(saveplaces::to_open(&d.entry()), Some(d.path("appdata/Tale/saves")));
    assert!(!saveplaces::folders(&d.entry()).can_reset, "nothing else says where the saves are");
}

#[test]
fn the_same_saves_in_another_folder_keep_the_lines_paths() {
    let s = Setup::new();
    let a = s.device("A", &["{appdata}/Tale/**"]);
    a.file("appdata/Tale/slot1.sav", "1");
    a.file("appdata/Tale/slot2.sav", "2");
    let first = a.upload();

    a.file("documents/Moved/slot1.sav", "1");
    a.file("documents/Moved/slot2.sav", "2");
    let before = a.change("appdata/Tale", "documents/Moved").unwrap().unwrap();
    assert_eq!(a.entry().saves, ["{documents}/Moved/**"]);
    assert_eq!(a.entry().folders_here, [Bind::files("appdata/Tale", "documents/Moved")]);
    assert_eq!(a.status(), Status::Synced, "nothing to upload");
    a.file("documents/Moved/slot2.sav", "2 more");
    assert_eq!(a.upload(), first);

    // Moved once more: it still stands for the line's folder.
    a.file("home/Again/slot1.sav", "1");
    a.file("home/Again/slot2.sav", "2 more");
    a.change("documents/Moved", "home/Again").unwrap();
    assert_eq!(a.entry().folders_here, [Bind::files("appdata/Tale", "home/Again")]);
    assert_eq!(a.status(), Status::Synced);

    a.activate();
    saveplaces::put_back(KEY, before).unwrap();
    assert_eq!(a.entry().saves, ["{appdata}/Tale/**"]);
    assert!(a.entry().folders_here.is_empty());
    // The folder it is in already.
    assert!(a.change("appdata/Tale", "appdata/Tale").unwrap().is_none());
}

#[test]
fn an_empty_folder_takes_the_clouds_saves() {
    let s = Setup::new();
    let a = s.device("A", &["{appdata}/Tale/**"]);
    a.file("appdata/Tale/slot1.sav", "1");
    a.upload();
    fs::create_dir_all(a.path("documents/New")).unwrap();
    a.change("appdata/Tale", "documents/New").unwrap();
    assert_eq!(a.status(), Status::SavesMissing, "nothing is taken for deleted");
    assert_eq!(a.shown(), [row("documents/New", true, 0)]);
    assert!(matches!(a.try_sync(Resolution::UseCloud(None)).unwrap(), Outcome::Pulled { .. }));
    assert_eq!(a.read("documents/New/slot1.sav").as_deref(), Some("1"));
    assert_eq!(a.read("appdata/Tale/slot1.sav").as_deref(), Some("1"), "the folder before is left as it is");
}

/// The folder found was the wrong one (settings, not saves): the right one
/// goes by its own path, and the other device keeps its settings.
#[test]
fn the_wrong_folder_gives_way_without_harm_elsewhere() {
    let s = Setup::new();
    let a = s.device("A", &["{appdata}/Tale/**"]);
    a.file("appdata/Tale/settings.ini", "a");
    a.upload();
    let b = s.device("B", &["{appdata}/Tale/**"]);
    assert!(matches!(b.try_sync(Resolution::Auto).unwrap(), Outcome::Pulled { .. }));
    assert_eq!(b.read("appdata/Tale/settings.ini").as_deref(), Some("a"));

    a.file("documents/Tale/Saves/slot1.sav", "1");
    a.change("appdata/Tale", "documents/Tale/Saves").unwrap();
    assert!(a.entry().folders_here.is_empty());
    assert_eq!(a.upload(), ["documents/Tale/Saves/slot1.sav"]);

    // B's one location has other files in it: B asks, and removes nothing.
    let asked = b.try_sync(Resolution::Auto).unwrap_err();
    assert!(placement::place_needed(&asked).is_some(), "{asked:#}");
    assert_eq!(b.read("appdata/Tale/settings.ini").as_deref(), Some("a"));
}

#[test]
fn only_the_folder_meant_is_replaced() {
    let s = Setup::new();
    let d = s.device("A", &["{install}/data/*.sav", "{appdata}/Tale/**"]);
    d.file("install/data/a.sav", "a");
    d.file("install/data/world.pak", "no save");
    d.file("appdata/Tale/meta.dat", "m");
    d.file("documents/D/a.sav", "a");
    d.file("documents/D/readme.txt", "t");
    d.change("install/data", "documents/D").unwrap();
    // What was looked for there is looked for here.
    assert_eq!(d.entry().saves, ["{documents}/D/*.sav", "{appdata}/Tale/**"]);
    // A folder without any such file: everything in it.
    d.file("documents/E/a.save2", "a");
    d.change("documents/D", "documents/E").unwrap();
    assert_eq!(d.entry().saves, ["{documents}/E/**", "{appdata}/Tale/**"]);
    // Names with wildcard characters are names.
    d.file("documents/[X] Saves/a.sav", "a");
    d.change("documents/E", "documents/[X] Saves").unwrap();
    assert_eq!(d.shown(), [row("documents/[X] Saves", true, 1), row("appdata/Tale", true, 1)]);
    // One more, beside them.
    d.file("home/More/b.sav", "b");
    d.activate();
    saveplaces::change(KEY, None, &d.path("home/More")).unwrap();
    assert_eq!(d.shown().len(), 3);
}

#[test]
fn folders_that_are_no_save_folder_are_refused() {
    let s = Setup::new();
    let d = s.device("A", &["{appdata}/Tale/**"]);
    d.file("appdata/Tale/a.sav", "a");
    d.file("documents/other.txt", "t");
    let saves = d.entry().saves;
    assert!(d.change("appdata/Tale", "documents").is_err(), "everybody's documents");
    assert!(d.change("appdata/Tale", "").is_err(), "a folder above them");
    assert!(d.change("appdata/Tale", "install").is_err(), "the whole game");
    assert!(d.change("appdata/Tale", "home/Nowhere").is_err(), "not there");
    assert!(d.change("appdata/Other", "home").is_err());
    d.file("home/Ok/a.sav", "a");
    assert!(d.change("appdata/Other", "home/Ok").is_err(), "the page showed something else");
    assert_eq!(d.entry().saves, saves);

    d.edit(|g| g.bind = vec![Bind::files("appdata/Line", "appdata/Tale")]);
    assert_eq!(saveplaces::folders(&d.entry()).fixed_by, Some(FixedBy::Shared));
    assert!(d.change("appdata/Tale", "home/Ok").is_err());
}

/// What the user leaves out of a folder is left out of the one in its place.
#[test]
fn what_is_left_out_stays_left_out_in_the_new_folder() {
    let s = Setup::new();
    let a = s.device("A", &["{appdata}/Tale/**"]);
    a.edit(|g| g.exclude = strings(&["{appdata}/Tale/logs/**", "{appdata}/**/*.tmp", "{install}/x.ini"]));
    a.file("appdata/Tale/slot1.sav", "1");
    a.file("appdata/Tale/logs/a.log", "l");
    let first = a.upload();
    assert_eq!(first, ["appdata/Tale/slot1.sav"]);

    for f in ["slot1.sav", "logs/a.log", "deep/b.tmp"] {
        a.file(&format!("documents/Moved/{f}"), "1");
    }
    let before = a.change("appdata/Tale", "documents/Moved").unwrap().unwrap();
    assert_eq!(a.shown(), [row("documents/Moved", true, 1)]);
    assert_eq!(a.status(), Status::Synced);
    a.file("documents/Moved/slot1.sav", "1 more");
    assert_eq!(a.upload(), first);
    let count = a.entry().exclude.len();

    // One that names files in the new folder as it is isn't written again.
    a.file("appdata/Other/slot1.sav", "1 more");
    a.change("documents/Moved", "appdata/Other").unwrap();
    assert_eq!(a.entry().exclude.len(), count + 1, "{:?}", a.entry().exclude);

    a.activate();
    saveplaces::put_back(KEY, before).unwrap();
    assert_eq!(a.entry().exclude, ["{appdata}/Tale/logs/**", "{appdata}/**/*.tmp", "{install}/x.ini"]);
}

/// A location inside a folder that is one already: one folder to the user,
/// and another in its place takes the place of both. Beside a single file of
/// the game's folder, the saves' own folder stays a row of its own.
#[test]
fn a_folder_in_another_is_one_with_it() {
    let s = Setup::new();
    let d = s.device("A", &["{appdata}/Tale/games/*.sav", "{appdata}/Tale/**", "{install}/options.ini", "{install}/saves/**"]);
    d.file("appdata/Tale/games/a.sav", "a");
    d.file("appdata/Tale/settings.ini", "s");
    d.file("appdata/Tale/log.txt", "l");
    d.file("install/options.ini", "o");
    d.file("install/saves/1.sav", "1");
    let mut shown = d.shown();
    shown.sort();
    assert_eq!(shown, [row("appdata/Tale", true, 3), row("install", true, 1), row("install/saves", true, 1)]);
    d.file("documents/New/a.sav", "a");
    d.change("appdata/Tale", "documents/New").unwrap();
    assert_eq!(d.entry().saves, ["{documents}/New/**", "{install}/options.ini", "{install}/saves/**"]);
}

/// A stand-in for Ludusavi that reports `files` for any title.
fn ludusavi_finds(dir: &Path, files: &[PathBuf]) {
    let listed: Vec<String> = files.iter().map(|f| format!("\"{}\":{{}}", f.display().to_string().replace('\\', "/"))).collect();
    let json = format!("{{\"games\":{{\"Tale\":{{\"files\":{{{}}}}}}}}}", listed.join(","));
    #[cfg(windows)]
    let program = {
        let p = dir.join("ludusavi.cmd");
        fs::write(&p, format!("@echo {json}\r\n")).unwrap();
        p
    };
    #[cfg(unix)]
    let program = {
        use std::os::unix::fs::PermissionsExt;
        let p = dir.join("ludusavi");
        fs::write(&p, format!("#!/bin/sh\ncat <<'EOF'\n{json}\nEOF\n")).unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        p
    };
    std::env::set_var("LUDONIMBUS_LUDUSAVI", program);
}

#[test]
fn one_of_ludusavis_folders_is_replaced_and_the_others_stay() {
    let s = Setup::new();
    let d = s.device("A", &[]);
    d.edit(|g| g.ludusavi_title = Some("Tale".into()));
    d.file("appdata/Tale/settings.ini", "s");
    d.file("localappdata/Tale/meta.dat", "m");
    ludusavi_finds(s.tmp.path(), &[d.path("appdata/Tale/settings.ini"), d.path("localappdata/Tale/meta.dat")]);
    let mut shown = d.shown();
    shown.sort();
    assert_eq!(shown, [row("appdata/Tale", true, 1), row("localappdata/Tale", true, 1)]);

    d.file("documents/Real/settings.ini", "s");
    d.file("documents/Real/slot1.sav", "1");
    let before = d.change("appdata/Tale", "documents/Real").unwrap().unwrap();
    // All of the folder picked, not just the file Ludusavi knew by name.
    assert_eq!(d.entry().saves, ["{documents}/Real/**", "{localappdata}/Tale/meta.dat"]);
    assert_eq!(d.shown(), [row("documents/Real", true, 2), row("localappdata/Tale", true, 1)]);
    assert!(saveplaces::folders(&d.entry()).can_reset);

    d.activate();
    let mine = saveplaces::reset(KEY).unwrap();
    assert!(d.entry().saves.is_empty());
    saveplaces::put_back(KEY, mine).unwrap();
    assert_eq!(d.entry().saves.len(), 2);
    saveplaces::put_back(KEY, before).unwrap();
    assert!(d.entry().saves.is_empty());
    // Beside Ludusavi's: its line stays.
    saveplaces::change(KEY, None, &d.path("documents/Real")).unwrap();
    assert_eq!(d.entry().saves, ["{ludusavi}", "{documents}/Real/**"]);
}
