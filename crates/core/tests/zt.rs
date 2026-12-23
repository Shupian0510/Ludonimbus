#![allow(dead_code, unused_imports)]
// A game whose saves are the same files on PC and on the Switch (its rule:
// [`RULE`], laid out like Stardew Valley's) shares one save line between
// its PC version and its Switch version (an emulator here), with the
// bindings the rule gives: by itself on the version's first sync
// ([`on_by_default`]), or when the user turns it on for a version that has
// synced before (docs/archive/plan-v2.md, section 6).
// Stardew Valley itself doesn't: its farms are compressed on the Switch, so
// its rule converts them on the way, and such a pair is never offered a
// line ([`stardew_valley_is_not_offered`]); the user can turn it on after
// one conversion by hand (`sync_convert.rs`).
// Every device has its own data folder and save folders in a temporary
// folder; the cloud is in memory. One test, because the data directory is
// chosen through an environment variable.

use anyhow::Result;
use ludonimbus_core::bind::Bind;
use ludonimbus_core::cloud::library::{self, LibraryCache};
use ludonimbus_core::cloud::memory::Memory;
use ludonimbus_core::cloud::store::{Entry, Store};
use ludonimbus_core::cloud::v2::GameRecord;
use ludonimbus_core::cloud::{Cloud, CloudGame};
use ludonimbus_core::config::{self, AppConfig, CloudConfig, GameEntry};
use ludonimbus_core::join::{self, Fit};
use ludonimbus_core::snapshot::{self, Trigger};
use ludonimbus_core::switch::{self, SaveKind};
use ludonimbus_core::sync::{self, Ctx, Outcome, Resolution, Skip, Status};
use ludonimbus_core::versions;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// The game's rule: Stardew Valley's layout (a folder per farm, its version
/// in `SaveGameInfo`), without its formats.
const RULE: &str = r#"id: test-farm
name: Test Farm
names:
  zh-CN: 测试农场
ids:
  - nx:0100000000ABC000
  - name:testfarm
lines:
  - id: main
    files: "*/*"
    platforms:
      pc: { saves: TestFarm/Saves }
      switch: { saves: "{nxsave}" }
    version: { file: "*/SaveGameInfo", xml: gameVersion, newerOnly: true }
"#;

const TITLE: u64 = 0x0100_0000_00AB_C000;
/// The Switch game's save data, as its versions write it.
const NX: &str = "nxsave-0100000000abc000";
const NX_DEVICE: &str = "nxdevice-0100000000abc000";
/// The rule's folder on PC, as the PC versions here write it.
const PC: &str = "data/TestFarm/Saves";
/// The Eden profile's UUID bytes 01..10.
const EDEN_USER: [u8; 16] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];

/// A store in memory that writes down every request.
#[derive(Clone, Default)]
struct Logged {
    inner: Arc<Memory>,
    log: Arc<Mutex<Vec<String>>>,
    away: Arc<std::sync::atomic::AtomicBool>,
    away_at: Arc<Mutex<Option<usize>>>,
}

impl Logged {
    fn note(&self, what: &str, path: &str) -> Result<()> {
        self.log.lock().unwrap().push(format!("{what} {path}"));
        let once = {
            let mut at = self.away_at.lock().unwrap();
            match *at {
                Some(0) => {
                    *at = None;
                    true
                }
                Some(n) => {
                    *at = Some(n - 1);
                    false
                }
                None => false,
            }
        };
        if once || self.away.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(ludonimbus_core::cloud::Unavailable("away".into()).into());
        }
        Ok(())
    }

    /// The requests since the last call.
    fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.log.lock().unwrap())
    }

    fn records(&self) -> Vec<GameRecord> {
        library::load(self.inner.as_ref(), &mut LibraryCache::default()).unwrap().records
    }

    fn record(&self, id: &str) -> GameRecord {
        library::get(&self.records(), id).cloned().unwrap_or_else(|| panic!("no record {id}"))
    }

    fn has_record(&self, id: &str) -> bool {
        library::get(&self.records(), id).is_some()
    }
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
        Some("sync-rule-test".to_string())
    }
}

fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

/// A farm's `SaveGameInfo`, saved by game version `version`.
fn info(version: &str, farm: &str) -> Vec<u8> {
    format!("<?xml version=\"1.0\" encoding=\"utf-8\"?><Farmer><name>{farm}</name><gameVersion>{version}</gameVersion></Farmer>").into_bytes()
}

/// A portable Eden with one profile: the Switch game's saves are in its
/// `user` folder.
fn eden(dir: &Path) -> PathBuf {
    let exe = dir.join("eden.exe");
    write(&exe, b"exe");
    let user = dir.join("user");
    let mut profiles = vec![0u8; 0x650];
    profiles[0x10..0x20].copy_from_slice(&EDEN_USER);
    profiles[0x20..0x30].copy_from_slice(&EDEN_USER);
    write(&user.join("nand/system/save/8000000000000010/su/avators/profiles.dat"), &profiles);
    write(&user.join("config/qt-config.ini"), b"[System]\ncurrent_user=0\n");
    exe
}

/// A game the devices have: the one [`RULE`] describes, or Stardew Valley.
struct Game {
    title: u64,
    /// Its farms are in `<folder>/Saves` on PC.
    folder: &'static str,
    pc_name: &'static str,
    switch_name: &'static str,
}

const FARM: Game = Game { title: TITLE, folder: "TestFarm", pc_name: "Test Farm", switch_name: "测试农场" };
const STARDEW: Game = Game { title: 0x0100_E650_02BB_8000, folder: "StardewValley", pc_name: "Stardew Valley", switch_name: "星露谷物语" };

/// A device with one of the games: its PC version (farms in
/// `<folder>/Saves`, settings beside them) or its Switch version in Eden.
struct Device {
    home: PathBuf,
    dir: PathBuf,
    key: String,
    store: Logged,
    switch: bool,
    game: &'static Game,
}

impl Device {
    fn new(root: &Path, store: &Logged, name: &str, key: &str, entry: impl FnOnce(&Path) -> GameEntry, switch: bool, game: &'static Game) -> Device {
        let dev =
            Device { home: root.join(format!("home-{name}")), dir: root.join(format!("dev-{name}")), key: key.to_string(), store: store.clone(), switch, game };
        fs::create_dir_all(&dev.home).unwrap();
        fs::create_dir_all(&dev.dir).unwrap();
        dev.activate();
        let mut cfg = AppConfig::default();
        cfg.device.name = name.to_string();
        cfg.cloud = CloudConfig::None;
        cfg.games.push(GameEntry { key: key.to_string(), auto_sync: true, ..entry(&dev.dir) });
        config::update(|c| {
            *c = cfg.clone();
            Ok(())
        })
        .unwrap();
        dev
    }

    /// The PC version, its saves found by the pattern `saves` below the
    /// root `data` (`{data}/TestFarm/**` as a rule would have it).
    fn pc_with(root: &Path, store: &Logged, name: &str, key: &str, saves: &str) -> Device {
        Device::pc_of(&FARM, root, store, name, key, saves)
    }

    fn pc_of(game: &'static Game, root: &Path, store: &Logged, name: &str, key: &str, saves: &str) -> Device {
        let saves = saves.to_string();
        Device::new(
            root,
            store,
            name,
            key,
            |dir| GameEntry {
                name: game.pc_name.into(),
                saves: vec![saves],
                roots: BTreeMap::from([("data".to_string(), dir.join("Roaming").to_string_lossy().into_owned())]),
                ..Default::default()
            },
            false,
            game,
        )
    }

    fn pc(root: &Path, store: &Logged, name: &str, key: &str) -> Device {
        Device::pc_with(root, store, name, key, "{data}/TestFarm/**")
    }

    /// The Switch version in Eden.
    fn switch(root: &Path, store: &Logged, name: &str, key: &str) -> Device {
        Device::switch_of(&FARM, root, store, name, key)
    }

    fn switch_of(game: &'static Game, root: &Path, store: &Logged, name: &str, key: &str) -> Device {
        Device::new(
            root,
            store,
            name,
            key,
            |dir| GameEntry {
                name: game.switch_name.into(),
                adapter: Some("eden".into()),
                exe: Some(eden(&dir.join("eden"))),
                saves: vec![format!("{{nxsave-{:016x}}}/**", game.title), format!("{{nxdevice-{:016x}}}/**", game.title)],
                ..Default::default()
            },
            true,
            game,
        )
    }

    fn activate(&self) {
        std::env::set_var("LUDONIMBUS_HOME", &self.home);
    }

    /// This device, looking at the cloud anew.
    fn ctx(&self) -> Ctx {
        self.activate();
        let cfg = config::load().unwrap();
        let cloud = Cloud::new(Box::new(self.store.clone()), &cfg.device.id, &cfg.device.name);
        Ctx::with_cloud(cfg, cloud)
    }

    fn entry(&self) -> GameEntry {
        self.activate();
        config::load().unwrap().game(&self.key).unwrap().clone()
    }

    /// The folder the rule's saves are in on this device.
    fn saves(&self) -> PathBuf {
        match self.switch {
            true => switch::yuzu_save(&self.dir.join("eden").join("user"), SaveKind::Account, self.game.title).unwrap(),
            false => self.dir.join("Roaming").join(self.game.folder).join("Saves"),
        }
    }

    /// Where the Switch version keeps its device save; the PC version's
    /// `<folder>` folder.
    fn other(&self) -> PathBuf {
        match self.switch {
            true => switch::yuzu_save(&self.dir.join("eden").join("user"), SaveKind::Device, self.game.title).unwrap(),
            false => self.dir.join("Roaming").join(self.game.folder),
        }
    }

    fn farm(&self, farm: &str, save: &str, version: &str) {
        write(&self.saves().join(farm).join(farm), save.as_bytes());
        write(&self.saves().join(farm).join("SaveGameInfo"), &info(version, farm));
    }

    fn read_farm(&self, farm: &str) -> Option<String> {
        fs::read_to_string(self.saves().join(farm).join(farm)).ok()
    }

    fn read(&self, path: &Path) -> Option<String> {
        fs::read_to_string(path).ok()
    }

    fn try_sync(&self, resolution: Resolution) -> Result<Outcome> {
        let ctx = self.ctx();
        sync::sync(&ctx, &ctx.game(&self.key).unwrap(), resolution, Trigger::SyncNow)
    }

    fn sync_with(&self, resolution: Resolution) -> Outcome {
        self.try_sync(resolution).unwrap()
    }

    fn sync(&self) -> Outcome {
        self.sync_with(Resolution::Auto)
    }

    fn check(&self) -> sync::StatusReport {
        let ctx = self.ctx();
        sync::check(&ctx, &ctx.game(&self.key).unwrap())
    }

    fn status(&self) -> Status {
        self.check().status
    }

    fn suggestion(&self) -> Option<join::Suggestion> {
        let ctx = self.ctx();
        join::suggestion(&ctx, &ctx.game(&self.key).unwrap()).unwrap()
    }

    fn accept(&self, s: &join::Suggestion) -> Outcome {
        let ctx = self.ctx();
        join::accept(&ctx, &ctx.game(&self.key).unwrap(), s).unwrap()
    }

    /// The paths of the files of version `id` on the line the game follows.
    fn files_of(&self, id: &str) -> Vec<String> {
        let mut files: Vec<String> = self.ctx().cloud().unwrap().get_meta(&self.key, id).unwrap().files.into_iter().map(|f| f.path).collect();
        files.sort();
        files
    }

    fn newest(&self) -> ludonimbus_core::snapshot::SnapshotSummary {
        sync::mainline_head(&self.ctx().cloud().unwrap().list_snapshots(&self.key).unwrap()).unwrap()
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
    let mut out: Vec<String> = items.iter().map(|s| s.to_string()).collect();
    out.sort();
    out
}


use ludonimbus_core::cloud::v2;
use std::sync::atomic::Ordering;

/// (line folder, id, side, trigger, paths, farm text hash)
fn all_versions(store: &Logged) -> Vec<(String, String, bool, String, Vec<String>, String)> {
    let mut out = Vec::new();
    for p in store.inner.paths() {
        let Some(name) = p.strip_suffix(".json") else { continue };
        let Some((dir, id)) = name.rsplit_once('/') else { continue };
        if !v2::is_snapshot_id(id) || !dir.contains("/saves/") {
            continue;
        }
        let m: v2::Manifest = serde_json::from_slice(&store.inner.peek(&p).unwrap()).unwrap();
        let hash = m.files.iter().find(|f| f.path.ends_with("Farm_1/Farm_1")).map(|f| f.hash.clone()).unwrap_or_default();
        out.push((dir.to_string(), id.to_string(), m.is_side(), m.trigger.clone(), m.files.iter().map(|f| f.path.clone()).collect(), hash));
    }
    out
}

fn hash_of(text: &str) -> String {
    blake3::hash(text.as_bytes()).to_hex().to_string()
}

fn short(o: &Result<Outcome>) -> String {
    match o {
        Ok(o) => format!("{o:?}").split([' ', '{']).next().unwrap().to_string(),
        Err(e) => format!("Err({})", format!("{e:#}").chars().take(80).collect::<String>()),
    }
}

fn go(d: &Device, how: &str) -> Result<Outcome> {
    let ctx = d.ctx();
    let game = ctx.game(&d.key).unwrap();
    match how {
        "all" => sync::upload(&ctx, &game),
        "launch" => sync::sync(&ctx, &game, Resolution::Auto, Trigger::PreLaunch),
        "exit" => sync::sync(&ctx, &game, Resolution::Auto, Trigger::AutoExit),
        "now" => sync::sync(&ctx, &game, Resolution::Auto, Trigger::SyncNow),
        "manual" => sync::backup_now(&ctx, &game, "by hand"),
        _ => panic!(),
    }
}

fn line_of(d: &Device) -> String {
    d.ctx().cloud().unwrap().line_path(&d.key).unwrap().unwrap_or_else(|| "none".into())
}

fn farm(text: &str) -> String {
    format!("<SaveGame>{text}</SaveGame>")
}


/// The two versions have one key on both devices and don't share a line by themselves: where do the files go?
#[test]
fn zt_not_joined() {
    let tmp = tempfile::tempdir().unwrap();
    let mut table: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut n = 0;
    for rule in [false, true] {
        if rule {
            ludonimbus_core::crosssaves::add_rule("test-farm.yaml", RULE);
        }
        for how in ["cross off", "declined?", "solo", "as is"] {
            if how == "declined?" {
                continue;
            }
            for switch_is_first in [true, false] {
                for key in ["farm", "farm-2"] {
                    for looked in [false, true] {
                        for sessions in 0..=1 {
                            for back in ["launch", "exit", "all"] {
                                n += 1;
                                let root = tmp.path().join(format!("{n}"));
                                let store = Logged::default();
                                let (a, d) = if switch_is_first {
                                    (Device::switch(&root, &store, "A", "farm"), Device::pc(&root, &store, "D", key))
                                } else {
                                    (Device::pc(&root, &store, "A", "farm"), Device::switch(&root, &store, "D", key))
                                };
                                a.activate();
                                a.farm("Farm_1", &farm("a day 5"), "1.6.15");
                                write(&a.other().join(if switch_is_first { "device.bin" } else { "default_options" }), b"only a's");
                                uploaded(go(&a, "now").unwrap());
                                d.activate();
                                config::update(|c| {
                                    c.cross_sync = how != "cross off";
                                    c.independent_saves = how == "solo";
                                    Ok(())
                                })
                                .unwrap();
                                if looked {
                                    d.status();
                                }
                                let texts = &["d 1"][..sessions];
                                store.away.store(true, Ordering::SeqCst);
                                for t in texts {
                                    d.farm("Farm_1", &farm(t), "1.6.15");
                                    write(&d.other().join(if switch_is_first { "default_options" } else { "device.bin" }), b"only d's");
                                    let _ = go(&d, "exit");
                                }
                                store.away.store(false, Ordering::SeqCst);
                                if sessions == 0 {
                                    d.farm("Farm_1", &farm("d 1"), "1.6.15");
                                    write(&d.other().join(if switch_is_first { "default_options" } else { "device.bin" }), b"only d's");
                                }
                                let first = go(&d, back);
                                let second = go(&d, "exit");
                                let third = go(&d, "launch");
                                let (home, own) = (line_of(&a), line_of(&d));
                                let all = all_versions(&store);
                                let (mine, theirs) = if switch_is_first { (PC, NX) } else { (NX, PC) };
                                let wrong_shared = all.iter().any(|v| v.0 == home && v.4.iter().any(|p| p.starts_with(mine)));
                                let wrong_own = all.iter().any(|v| v.0 != home && v.4.iter().any(|p| p.starts_with(theirs)));
                                let of_a = short(&go(&a, "now"));
                                let row = format!(
                                    "rule={rule} {how} {} sessions={sessions}: {} / {} / {} | {}{}{} | A {of_a}",
                                    if key == "farm" { "one key" } else { "two keys" },
                                    short(&first),
                                    short(&second),
                                    short(&third),
                                    if home == own { "SHARED" } else { "OWN" },
                                    if wrong_shared { " WRONG FILES IN SHARED" } else { "" },
                                    if wrong_own { " WRONG FILES IN OWN" } else { "" },
                                );
                                table.entry(row).or_default().push(format!("{}{key}{}{back}", if switch_is_first { "S>" } else { "P>" }, if looked { " looked " } else { " " }));
                            }
                        }
                    }
                }
            }
        }
    }
    for (row, at) in table {
        println!("TABLE {} x {row}   {:?}", at.len(), &at[..at.len().min(6)]);
    }
}

fn tree(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    fn walk(at: &Path, base: &Path, out: &mut Vec<String>) {
        for e in fs::read_dir(at).into_iter().flatten().flatten() {
            match e.path().is_dir() {
                true => walk(&e.path(), base, out),
                false => out.push(format!("{} = {}", e.path().strip_prefix(base).unwrap().to_string_lossy(), String::from_utf8_lossy(&fs::read(e.path()).unwrap()).chars().take(24).collect::<String>())),
            }
        }
    }
    walk(dir, dir, &mut out);
    out.sort();
    out
}

const ONE: Game = Game { title: 0x0100_0000_0777_0000, folder: "Tale", pc_name: "Tale", switch_name: "Tale" };

/// Both devices have the game under one id before anything is in the cloud. One is the version in an
/// emulator, the other the PC's. What the user sees, picks and gets.
#[test]
fn zt_what_the_user_gets() {
    let tmp = tempfile::tempdir().unwrap();
    let mut n = 0;
    for (what, game, one_folder) in [("Stardew Valley", &STARDEW, false), ("a game with one folder", &ONE, true)] {
        for emulator_first in [true, false] {
            for pick in ["local", "cloud"] {
                n += 1;
                let root = tmp.path().join(format!("{n}"));
                let store = Logged::default();
                let emu = |name: &str| {
                    let d = Device::switch_of(game, &root, &store, name, "tale");
                    if one_folder {
                        d.activate();
                        config::update(|c| {
                            c.games[0].saves.truncate(1);
                            Ok(())
                        })
                        .unwrap();
                    }
                    d
                };
                let pc = |name: &str| Device::pc_of(game, &root, &store, name, "tale", if one_folder { "{data}/Tale/**" } else { "{data}/StardewValley/**" });
                let (a, b) = if emulator_first { (emu("A"), pc("B")) } else { (pc("A"), emu("B")) };
                let put = |d: &Device, text: &str| match one_folder {
                    true => {
                        let dir = if d.switch { d.saves() } else { d.other() };
                        write(&dir.join("slot1.dat"), format!("{} {text}", if d.switch { "NX" } else { "PC" }).as_bytes());
                    }
                    false => d.farm("Farm_1", &farm(text), "1.6.15"),
                };
                let see = |d: &Device| if d.switch || one_folder { tree(&if d.switch { d.saves() } else { d.other() }) } else { tree(&d.other()) };
                a.activate();
                put(&a, "a 1");
                let up = short(&go(&a, "now"));
                b.activate();
                put(&b, "b 1");
                let status = format!("{:?}", { b.activate(); let ctx = b.ctx(); let g = ctx.game("tale").unwrap(); sync::check(&ctx, &g).status });
                let first = go(&b, "launch");
                b.activate();
                let ctx = b.ctx();
                let g = ctx.game("tale").unwrap();
                let picked = match &first {
                    Ok(Outcome::Conflict { .. }) => short(&sync::sync(&ctx, &g, if pick == "local" { Resolution::UseLocal(None) } else { Resolution::UseCloud(None) }, Trigger::SyncNow)),
                    _ => "-".into(),
                };
                println!("USER {what} | {} first, B picks {pick}: A {up} | B sees {status}, launch {} , picks: {picked}", if emulator_first { "emulator" } else { "PC" }, short(&first));
                println!("USER    B has {:?}", see(&b));
                a.activate();
                let of_a = short(&go(&a, "launch"));
                println!("USER    A launch {of_a} has {:?}", see(&a));
                println!("USER    same line: {}", line_of(&a) == line_of(&b));
            }
        }
    }
}
