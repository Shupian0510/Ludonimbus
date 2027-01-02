//! A game whose saves are the same files on PC and on the Switch (its rule:
//! [`RULE`], laid out like Stardew Valley's) shares one save line between
//! its PC version and its Switch version (an emulator here), with the
//! bindings the rule gives: by itself on the version's first sync
//! ([`on_by_default`]), or when the user turns it on for a version that has
//! synced before (docs/archive/plan-v2.md, section 6).
//! Stardew Valley itself doesn't: its farms are compressed on the Switch, so
//! its rule converts them on the way, and such a pair is never offered a
//! line ([`stardew_valley_is_not_offered`]); the user can turn it on after
//! one conversion by hand (`sync_convert.rs`).
//! Every device has its own data folder and save folders in a temporary
//! folder; the cloud is in memory. One test, because the data directory is
//! chosen through an environment variable.

use anyhow::Result;
use ludonimbus_core::bind::Bind;
use ludonimbus_core::cloud::library::{self, LibraryCache};
use ludonimbus_core::cloud::memory::Memory;
use ludonimbus_core::cloud::store::{Entry, Store};
use ludonimbus_core::cloud::v2::GameRecord;
use ludonimbus_core::cloud::{Cloud, CloudGame, Unavailable};
use ludonimbus_core::config::{self, AppConfig, CloudConfig, GameEntry};
use ludonimbus_core::join::{self, Fit};
use ludonimbus_core::snapshot::{self, Trigger};
use ludonimbus_core::switch::{self, SaveKind};
use ludonimbus_core::sync::{self, Ctx, Outcome, Resolution, Skip, Status};
use ludonimbus_core::{games, versions};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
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

/// A store in memory that writes down every request, and can be out of
/// reach.
#[derive(Clone, Default)]
struct Logged {
    inner: Arc<Memory>,
    log: Arc<Mutex<Vec<String>>>,
    down: Arc<AtomicBool>,
}

impl Logged {
    fn note(&self, what: &str, path: &str) -> Result<()> {
        self.log.lock().unwrap().push(format!("{what} {path}"));
        match self.down.load(Ordering::SeqCst) {
            true => Err(Unavailable("the test took it away".into()).into()),
            false => Ok(()),
        }
    }

    fn down(&self, down: bool) {
        self.down.store(down, Ordering::SeqCst);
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

#[test]
fn a_game_with_the_same_files_shares_one_line_between_pc_and_switch() {
    ludonimbus_core::crosssaves::add_rule("test-farm.yaml", RULE);
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    pc_first(root);
    switch_first(root);
    on_by_default(root);
    added_again(root);
    from_06(root);
    stardew_valley_is_not_offered(root);
}

/// Stardew Valley's PC and Switch versions keep their farms in other forms
/// (compressed on the Switch): its rule converts them when they go across,
/// so neither version is offered the other's line or joins it by itself, and
/// each line keeps the farms as its game wrote them. That the two can sync
/// when the user wants it is tested in `sync_convert.rs`.
fn stardew_valley_is_not_offered(root: &Path) {
    let store = Logged::default();
    let p8 = Device::pc_of(&STARDEW, root, &store, "P8", "sdv", "{data}/StardewValley/**");
    p8.farm("Farm_1", "<SaveGame>pc farm</SaveGame>", "1.6.15");
    uploaded(p8.sync());
    let s8 = Device::switch_of(&STARDEW, root, &store, "S8", "sdv-eden");
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    std::io::Write::write_all(&mut z, b"<SaveGame>switch farm</SaveGame>").unwrap();
    let packed = z.finish().unwrap();
    write(&s8.saves().join("Farm_1").join("Farm_1"), &packed);
    write(&s8.saves().join("Farm_1").join("SaveGameInfo"), &info("1.6.9", "Farm_1"));
    uploaded(s8.sync());
    assert!(s8.suggestion().is_none(), "the PC version's line isn't offered");
    assert!(p8.suggestion().is_none(), "nor the Switch version's");
    assert!(matches!(p8.sync(), Outcome::UpToDate) && matches!(s8.sync(), Outcome::UpToDate));
    assert_eq!(p8.read_farm("Farm_1").as_deref(), Some("<SaveGame>pc farm</SaveGame>"));
    assert_eq!(fs::read(s8.saves().join("Farm_1").join("Farm_1")).unwrap(), packed);
}

/// A PC line whose newest version is one Ludonimbus 0.6 uploaded: its files
/// are in a zip beside its manifest, which no new version may point into.
/// The Switch version's first version fetches the PC's settings from there
/// and packs them anew.
fn from_06(root: &Path) {
    let store = Logged::default();
    let p7 = Device::pc(root, &store, "P7", "stardew");
    p7.farm("Farm_1", "<SaveGame>pc farm, 0.6</SaveGame>", "1.6.15");
    write(&p7.other().join("default_options"), b"pc settings, 0.6");
    // As 0.6 left it: the game's definition, and a snapshot with its zip.
    let entry = p7.entry();
    let local = snapshot::local_state(&entry).unwrap();
    let (meta, zip) = snapshot::build(&entry, &local, Trigger::AutoExit, None, ("d-06", "Old PC"), "").unwrap();
    store.inner.write("games/stardew/game.json", &serde_json::to_vec(&CloudGame::from(&entry)).unwrap()).unwrap();
    store.inner.write(&format!("games/stardew/snapshots/{}.json", meta.id), &serde_json::to_vec(&meta).unwrap()).unwrap();
    store.inner.upload(&format!("games/stardew/snapshots/{}.zip", meta.id), &zip).unwrap();
    assert!(matches!(p7.sync(), Outcome::UpToDate));

    // The Switch version had a line of its own (its first upload brought
    // the cloud to the new layout); it is offered the PC's.
    let s7 = Device::switch(root, &store, "S7", "stardew-eden");
    s7.farm("Farm_1", "<SaveGame>switch farm</SaveGame>", "1.6.15");
    uploaded(s7.sync());
    let s = s7.suggestion().expect("offered");
    assert_eq!((s.fit, s.binds.clone(), s.others), (Fit::Ready, vec![Bind::some(PC, NX, "*/*")], 1));
    assert!(matches!(s7.accept(&s), Outcome::Conflict { .. }));
    // The Switch's farm, over the PC's: the PC's settings come along.
    let from_switch = uploaded(s7.sync_with(Resolution::UseLocal(None)));
    assert!(s7.files_of(&from_switch).contains(&"data/TestFarm/default_options".to_string()));
    assert_eq!(pulled(p7.sync()), from_switch);
    assert_eq!(p7.read_farm("Farm_1").as_deref(), Some("<SaveGame>switch farm</SaveGame>"));
    assert_eq!(p7.read(&p7.other().join("default_options")).as_deref(), Some("pc settings, 0.6"));
    // From then on they go by reference to that version's pack.
    s7.farm("Farm_1", "<SaveGame>switch farm 2</SaveGame>", "1.6.15");
    store.take();
    let next = uploaded(s7.sync());
    assert!(store.take().iter().all(|r| !r.contains("/snapshots/")), "the 0.6 zip isn't fetched again");
    assert_eq!(pulled(p7.sync()), next);
    assert_eq!(p7.read(&p7.other().join("default_options")).as_deref(), Some("pc settings, 0.6"));
}

/// The PC version uploads first; the Switch version on another device gets
/// the rule's bindings, is asked once, and from then on both get each
/// other's progress, each in its own folder.
fn pc_first(root: &Path) {
    let store = Logged::default();

    // P1: the PC version. One farm, saved by 1.6.15, a file the game keeps
    // beside the farms and its settings above them.
    let p1 = Device::pc(root, &store, "P1", "stardew");
    p1.farm("Farm_1", "<SaveGame>pc farm</SaveGame>", "1.6.15");
    write(&p1.saves().join("steam_autocloud.vdf"), b"pc cloud");
    write(&p1.other().join("default_options"), b"pc settings");
    let first = uploaded(p1.sync());
    assert_eq!(
        p1.files_of(&first),
        strings(&[
            "data/TestFarm/Saves/Farm_1/Farm_1",
            "data/TestFarm/Saves/Farm_1/SaveGameInfo",
            "data/TestFarm/Saves/steam_autocloud.vdf",
            "data/TestFarm/default_options",
        ])
    );

    // S1: the Switch version in Eden on another device, played on its own:
    // another farm state (saved by an older game), the game's own settings
    // file in the save data and a device save.
    let s1 = Device::switch(root, &store, "S1", "stardew-eden");
    s1.farm("Farm_1", "<SaveGame>switch farm</SaveGame>", "1.6.9");
    write(&s1.saves().join("startup_preferences"), b"switch settings");
    write(&s1.other().join("device.bin"), b"switch device");

    // The rule's bindings: the rule's folder in the line, the save data
    // here, only the farms' files. Nothing was written to find that out.
    store.take();
    let s = s1.suggestion().expect("the PC version's line is offered");
    assert!(store.take().iter().all(|r| r.starts_with("list ") || r.starts_with("read ")));
    assert_eq!((s.record.as_str(), s.fit, s.confirmed), ("stardew", Fit::Ready, false));
    assert_eq!(s.binds, vec![Bind::some(PC, NX, "*/*")]);
    let name = ludonimbus_core::crosssaves::by_id("test-farm").unwrap().display_name();
    assert_eq!((s.rule.as_deref(), s.from.as_str(), s.device.as_str()), (Some(name), "PC", "P1"));
    assert_eq!(s.matched, 2);
    // The PC's settings and the file beside the farms are the PC's, not
    // files this version lacks; this version's own other files stay here.
    assert!(s.uncovered.is_empty());
    assert_eq!(s.others, 2);
    assert_eq!(s.outside, strings(&[&format!("{NX}/startup_preferences"), &format!("{NX_DEVICE}/device.bin")]));
    assert!(s1.entry().bind.is_empty());

    // Yes: the saves differ, so the one question is which to continue.
    assert!(matches!(s1.accept(&s), Outcome::Conflict { .. }));
    let entry = s1.entry();
    assert_eq!((entry.record.as_deref(), entry.bind.clone()), (Some("stardew"), vec![Bind::some(PC, NX, "*/*")]));
    assert_eq!(join::by_rule(&entry).map(|r| r.id.as_str()), Some("test-farm"));
    assert_eq!(s1.status(), Status::Conflict);
    assert_eq!(s1.read_farm("Farm_1").as_deref(), Some("<SaveGame>switch farm</SaveGame>"));
    // The line says how such versions take part in it, and it is asked no more.
    let line = store.record("stardew").lines.into_iter().find(|l| l.id == "main").unwrap();
    assert_eq!(line.binds.len(), 1);
    assert_eq!(line.binds[0].map, vec![Bind::some(PC, NX, "*/*")]);
    assert!(s1.suggestion().is_none());

    // The cloud's: the PC's farm arrives in the save data; the PC's other
    // files don't, and the Switch's own other files stay as they are.
    assert_eq!(pulled(s1.sync_with(Resolution::UseCloud(None))), first);
    assert_eq!(s1.read_farm("Farm_1").as_deref(), Some("<SaveGame>pc farm</SaveGame>"));
    assert_eq!(s1.read(&s1.saves().join("startup_preferences")).as_deref(), Some("switch settings"));
    assert_eq!(s1.read(&s1.other().join("device.bin")).as_deref(), Some("switch device"));
    assert!(!s1.saves().join("steam_autocloud.vdf").exists() && !s1.saves().join("default_options").exists());
    // What was here is kept beside the history, as a whole version of the
    // line (the PC's files carried along), and can be gone back to.
    let r = sync::undoable(&s1.key).expect("undoable");
    assert_eq!(r.now, first);
    assert_eq!(
        s1.files_of(&r.back),
        strings(&[
            "data/TestFarm/Saves/Farm_1/Farm_1",
            "data/TestFarm/Saves/Farm_1/SaveGameInfo",
            "data/TestFarm/Saves/steam_autocloud.vdf",
            "data/TestFarm/default_options",
        ])
    );
    // In sync, although the line's version has files this version doesn't.
    assert_eq!(s1.status(), Status::Synced);
    assert!(matches!(s1.sync(), Outcome::UpToDate));
    assert!(matches!(p1.sync(), Outcome::UpToDate));
    // Nothing to do costs what it costs any game.
    store.take();
    assert!(matches!(s1.sync(), Outcome::UpToDate));
    let quiet_switch = store.take();
    assert!(matches!(p1.sync(), Outcome::UpToDate));
    let quiet_pc = store.take();
    assert_eq!(quiet_switch.len(), quiet_pc.len(), "{quiet_switch:?} {quiet_pc:?}");

    // S1 plays on: its version holds its farm under the line's paths, and
    // the PC's files carried over from the version it was at, by reference.
    s1.farm("Farm_1", "<SaveGame>switch day 2</SaveGame>", "1.6.15");
    store.take();
    let from_switch = uploaded(s1.sync());
    let switch_upload = store.take();
    assert_eq!(switch_upload.iter().filter(|r| r.starts_with("upload ")).count(), 1, "{switch_upload:?}");
    assert_eq!(p1.files_of(&from_switch), p1.files_of(&first));
    assert_eq!(s1.newest().platform, "emu:eden");
    assert_eq!(s1.newest().game_version.as_deref(), Some("1.6.15"));

    // P1 gets it as its own files; its settings and the file beside the
    // farms are as they were.
    assert_eq!(pulled(p1.sync()), from_switch);
    assert_eq!(p1.read_farm("Farm_1").as_deref(), Some("<SaveGame>switch day 2</SaveGame>"));
    assert_eq!(p1.read(&p1.other().join("default_options")).as_deref(), Some("pc settings"));
    assert_eq!(p1.read(&p1.saves().join("steam_autocloud.vdf")).as_deref(), Some("pc cloud"));
    assert_eq!(p1.status(), Status::Synced);

    // And back: a new farm on PC, and the PC's settings change.
    p1.farm("Farm_2", "<SaveGame>second farm</SaveGame>", "1.6.15");
    write(&p1.other().join("default_options"), b"pc settings 2");
    store.take();
    let from_pc = uploaded(p1.sync());
    // What carrying the PC's files over costs: one listing of the packs, to
    // see that the ones it points into are still there.
    let pc_upload = store.take();
    assert_eq!(switch_upload.len(), pc_upload.len() + 1, "{switch_upload:?} {pc_upload:?}");
    assert!(switch_upload.contains(&"list games/stardew/packs".to_string()) && !pc_upload.contains(&"list games/stardew/packs".to_string()));
    assert_eq!(pulled(s1.sync()), from_pc);
    assert_eq!(s1.read_farm("Farm_2").as_deref(), Some("<SaveGame>second farm</SaveGame>"));
    assert_eq!(s1.read(&s1.saves().join("startup_preferences")).as_deref(), Some("switch settings"));
    assert!(!s1.saves().join("default_options").exists());
    assert_eq!(s1.status(), Status::Synced);
    // The Switch's next version carries the PC's new settings.
    s1.farm("Farm_2", "<SaveGame>second farm, switch</SaveGame>", "1.6.15");
    let again = uploaded(s1.sync());
    assert_eq!(pulled(p1.sync()), again);
    assert_eq!(p1.read(&p1.other().join("default_options")).as_deref(), Some("pc settings 2"));
    assert_eq!(p1.read_farm("Farm_2").as_deref(), Some("<SaveGame>second farm, switch</SaveGame>"));

    // S2: the same kind of version on a third device, nothing played yet.
    // The folders were confirmed once: it shares the line at its first
    // sync, without a question, a record or a folder of its own.
    let s2 = Device::switch(root, &store, "S2", "stardew-eden-2");
    store.take();
    assert_eq!(pulled(s2.sync()), again);
    let requests = store.take();
    assert_eq!(requests.iter().filter(|r| *r == "list library").count(), 1, "{requests:?}");
    assert!(requests.iter().all(|r| !r.starts_with("write library/")), "{requests:?}");
    assert_eq!(s2.entry().bind, vec![Bind::some(PC, NX, "*/*")]);
    assert_eq!(s2.read_farm("Farm_2").as_deref(), Some("<SaveGame>second farm, switch</SaveGame>"));
    assert!(!store.has_record("stardew-eden-2"));

    version_guard(&p1, &s1);
    leave_and_decline(root, &store, &s1);
}

/// A version written by a newer game on the other platform: not taken by a
/// sync nobody chose when the rule says an older game can't load it, taken
/// when chosen. Older and unknown versions go as ever.
fn version_guard(p1: &Device, s1: &Device) {
    // The Switch is at 1.6.9 again (its game is older), the PC at 1.6.16.
    s1.farm("Farm_1", "<SaveGame>switch, old game</SaveGame>", "1.6.9");
    s1.farm("Farm_2", "<SaveGame>second farm, old game</SaveGame>", "1.6.9");
    let older = uploaded(s1.sync());
    // Older than the PC's own: taken as ever.
    assert_eq!(pulled(p1.sync()), older);
    p1.farm("Farm_1", "<SaveGame>pc, new game</SaveGame>", "1.6.16");
    let newer = uploaded(p1.sync());
    assert_eq!(p1.newest().game_version.as_deref(), Some("1.6.16"));

    // Not by itself: nothing is written, the sync says which game version
    // saved it, the cloud shows as newer, and the check says so too.
    assert!(matches!(s1.sync(), Outcome::Skipped { why: Skip::TooNew { ref version }, ref cloud } if version == "1.6.16" && cloud.id == newer));
    assert_eq!(s1.read_farm("Farm_1").as_deref(), Some("<SaveGame>switch, old game</SaveGame>"));
    let report = s1.check();
    assert_eq!((report.status, report.too_new.as_deref()), (Status::CloudNewer, Some("1.6.16")));
    let ctx = s1.ctx();
    let game = ctx.game(&s1.key).unwrap();
    assert_eq!(sync::saves_version(&game).as_deref(), Some("1.6.9"));
    assert!(sync::too_new(&game, Some("1.6.9"), "pc:steam", Some("1.6.16")));
    assert!(!sync::too_new(&game, Some("1.6.9"), "console:switch", Some("1.6.16")), "the same platform's versions aren't compared");
    assert!(!sync::too_new(&game, None, "pc", Some("1.6.16")) && !sync::too_new(&game, Some("1.6.9"), "pc", None));
    // Chosen: taken.
    assert_eq!(pulled(s1.sync_with(Resolution::UseCloud(None))), newer);
    assert_eq!(s1.read_farm("Farm_1").as_deref(), Some("<SaveGame>pc, new game</SaveGame>"));
    assert_eq!(s1.status(), Status::Synced);

    // A version that doesn't say which game wrote it: taken as ever.
    fs::remove_file(p1.saves().join("Farm_1").join("SaveGameInfo")).unwrap();
    fs::remove_file(p1.saves().join("Farm_2").join("SaveGameInfo")).unwrap();
    let unknown = uploaded(p1.sync());
    assert_eq!(p1.newest().game_version, None);
    assert_eq!(pulled(s1.sync()), unknown);
    assert!(!s1.saves().join("Farm_1").join("SaveGameInfo").exists());
}

/// Taking a version back to its own line, and saying no.
fn leave_and_decline(root: &Path, store: &Logged, s1: &Device) {
    // S1 goes back to a line of its own version: the PC's line is not
    // offered again, and the files here are this version's own again.
    let ctx = s1.ctx();
    let outcome = join::leave(&ctx, &ctx.game(&s1.key).unwrap()).unwrap();
    let own = uploaded(outcome);
    let entry = s1.entry();
    assert!(entry.bind.is_empty() && entry.record.is_none() && entry.declined.len() == 1);
    assert!(s1.files_of(&own).iter().all(|f| f.starts_with(NX) || f.starts_with(NX_DEVICE)), "{:?}", s1.files_of(&own));
    assert!(s1.files_of(&own).contains(&format!("{NX}/startup_preferences")));
    assert!(s1.suggestion().is_none());
    assert!(matches!(s1.sync(), Outcome::UpToDate));

    // The line S1 has now is on the card too, and it is the Switch version's
    // on every device: S2 goes there with its next sync, without a question.
    assert_eq!(store.record("stardew").lines.len(), 2, "{:?}", store.record("stardew").lines);
    let s2 = Device { home: root.join("home-S2"), dir: root.join("dev-S2"), key: "stardew-eden-2".into(), store: store.clone(), switch: true, game: &FARM };
    let ctx = s2.ctx();
    versions::learn(&ctx.cfg, ctx.cloud().unwrap()).unwrap();
    assert_eq!(pulled(s2.sync()), own);
    assert!(s2.entry().bind.is_empty());
    assert_eq!(s2.read_farm("Farm_1"), s1.read_farm("Farm_1"));

    // A PC version that keeps its farms only, new to the cloud, is offered
    // the Switch version's line: the rule says the files are the same.
    let p5 = Device::pc_with(root, store, "P5", "stardew-p5", "{data}/TestFarm/Saves/**");
    p5.farm("Farm_9", "<SaveGame>p5</SaveGame>", "1.6.15");
    assert_eq!(p5.suggestion().map(|s| (s.record, s.fit, s.rule.is_some())), Some(("stardew-eden".to_string(), Fit::Ready, true)));
}

/// Syncing across the rule's platforms is on by default: a version that
/// syncs for the first time shares the other platform's line without being
/// asked. Different progress is a conflict, never written over. Turned off,
/// it stays off and can be turned on again.
fn on_by_default(root: &Path) {
    let store = Logged::default();

    // S20: the Switch version in Eden uploads first.
    let s20 = Device::switch(root, &store, "S20", "stardew-eden");
    s20.farm("Farm_1", "<SaveGame>farm</SaveGame>", "1.6.15");
    write(&s20.saves().join("startup_preferences"), b"switch settings");
    let first = uploaded(s20.sync());

    // P20: the PC version with the same farm. Nobody is asked: its first
    // sync shares the Switch version's line through the rule's bindings.
    let p20 = Device::pc(root, &store, "P20", "stardew");
    p20.farm("Farm_1", "<SaveGame>farm</SaveGame>", "1.6.15");
    write(&p20.other().join("default_options"), b"pc settings");
    assert!(matches!(p20.sync(), Outcome::UpToDate));
    let entry = p20.entry();
    assert_eq!(entry.bind, vec![Bind::some(NX, PC, "*/*")]);
    assert!(entry.record.is_some() && entry.declined.is_empty());
    assert!(!store.has_record("stardew"));
    assert_eq!(p20.status(), Status::Synced);

    // Progress goes both ways from here on.
    p20.farm("Farm_1", "<SaveGame>farm, pc day 2</SaveGame>", "1.6.15");
    let from_pc = uploaded(p20.sync());
    assert_ne!(from_pc, first);
    assert_eq!(pulled(s20.sync()), from_pc);
    assert_eq!(s20.read_farm("Farm_1").as_deref(), Some("<SaveGame>farm, pc day 2</SaveGame>"));
    assert_eq!(s20.read(&s20.saves().join("startup_preferences")).as_deref(), Some("switch settings"));

    // P21: another PC with other progress of its own. It shares the line too,
    // and the difference is the user's to settle: nothing is written.
    let p21 = Device::pc(root, &store, "P21", "stardew");
    p21.farm("Farm_1", "<SaveGame>another farm</SaveGame>", "1.6.15");
    assert!(matches!(p21.sync(), Outcome::Conflict { .. }));
    assert!(!p21.entry().bind.is_empty());
    assert_eq!(p21.read_farm("Farm_1").as_deref(), Some("<SaveGame>another farm</SaveGame>"));

    // Turned off on P20: a line of its own version, and it stays off.
    let ctx = p20.ctx();
    uploaded(join::leave(&ctx, &ctx.game(&p20.key).unwrap()).unwrap());
    let entry = p20.entry();
    assert!(entry.bind.is_empty() && entry.declined.len() == 1);
    assert!(p20.suggestion().is_none());
    assert!(matches!(p20.sync(), Outcome::UpToDate));
    assert!(p20.entry().bind.is_empty());

    // The switch is still there, and turns it on again.
    let ctx = p20.ctx();
    let game = ctx.game(&p20.key).unwrap();
    let row = versions::row(&ctx, &game).unwrap();
    let switches: Vec<_> = row.versions.iter().map(|v| (v.platform.as_str(), v.on, v.block)).collect();
    assert_eq!(switches, [("emu:eden", false, None)]);
    assert!(matches!(versions::turn(&ctx, &game, &row.versions[0].id, true).unwrap(), Outcome::UpToDate));
    let entry = p20.entry();
    assert!(!entry.bind.is_empty() && entry.declined.is_empty());
}

/// The PC version is taken out of the library and added again while the line
/// has two newest versions, its own and one the Switch version made since. Its
/// saves are the version it made, although the other one has newer files of the
/// Switch's: the user chooses between them and the Switch's, once.
fn added_again(root: &Path) {
    let store = Logged::default();
    let s30 = Device::switch(root, &store, "S30", "stardew-eden");
    s30.farm("Farm_1", "<SaveGame>farm</SaveGame>", "1.6.15");
    write(&s30.saves().join("startup_preferences"), b"switch settings");
    uploaded(s30.sync());
    let p30 = Device::pc(root, &store, "P30", "stardew");
    let added = p30.entry();
    p30.farm("Farm_1", "<SaveGame>farm</SaveGame>", "1.6.15");
    assert!(matches!(p30.sync(), Outcome::UpToDate));
    p30.farm("Farm_1", "<SaveGame>farm, pc day 2</SaveGame>", "1.6.15");
    let from_pc = uploaded(p30.sync());
    store.down(true);
    s30.farm("Farm_1", "<SaveGame>farm, switch day 2</SaveGame>", "1.6.15");
    write(&s30.saves().join("startup_preferences"), b"switch settings 2");
    assert!(matches!(s30.sync(), Outcome::Queued { .. }));
    store.down(false);
    assert!(matches!(s30.sync(), Outcome::Conflict { .. }));

    p30.activate();
    games::remove(&p30.key).unwrap();
    config::update(|c| {
        c.games.push(added.clone());
        Ok(())
    })
    .unwrap();
    match p30.sync() {
        Outcome::Conflict { cloud, .. } => assert_eq!((cloud.device_name.as_str(), cloud.id == from_pc), ("S30", false), "its own version against itself"),
        other => panic!("expected a question, got {other:?}"),
    }
    let page = p30.check();
    assert_eq!((page.status, page.head.unwrap().device_name.as_str()), (Status::Conflict, "S30"));
    let kept = uploaded(p30.sync_with(Resolution::UseLocal(None)));
    assert!(matches!(p30.sync(), Outcome::UpToDate), "asked once");
    assert_eq!(pulled(s30.sync()), kept);
    assert_eq!(s30.read_farm("Farm_1").as_deref(), Some("<SaveGame>farm, pc day 2</SaveGame>"));
}

/// The Switch version uploads first, with files that are no PC version's;
/// the PC version joins with the rule's bindings and carries those files
/// on in every version it uploads.
fn switch_first(root: &Path) {
    let store = Logged::default();

    // S3: the Switch version in Eden. A farm, the game's settings in the
    // save data (a file at its top, outside the farms) and a device save.
    let s3 = Device::switch(root, &store, "S3", "stardew-eden");
    s3.farm("Farm_1", "<SaveGame>farm</SaveGame>", "1.6.15");
    write(&s3.saves().join("startup_preferences"), b"switch settings");
    write(&s3.other().join("device.bin"), b"switch device");
    let first = uploaded(s3.sync());
    assert_eq!(
        s3.files_of(&first),
        strings(&[
            &format!("{NX}/Farm_1/Farm_1"),
            &format!("{NX}/Farm_1/SaveGameInfo"),
            &format!("{NX}/startup_preferences"),
            &format!("{NX_DEVICE}/device.bin")
        ])
    );

    // P3: the PC version, the same farm, and settings of its own.
    let p3 = Device::pc(root, &store, "P3", "stardew");
    p3.farm("Farm_1", "<SaveGame>farm</SaveGame>", "1.6.15");
    write(&p3.other().join("default_options"), b"pc settings");
    let s = p3.suggestion().expect("the Switch version's line is offered");
    assert_eq!((s.fit, s.binds.clone()), (Fit::Ready, vec![Bind::some(NX, PC, "*/*")]));
    assert_eq!((s.from.as_str(), s.others, s.matched), ("Switch", 2, 2));
    assert_eq!(s.outside, strings(&["data/TestFarm/default_options"]));
    // The same farm: the files the line has and this version doesn't are
    // the Switch's, so the saves are the same. Shared without a question.
    assert!(matches!(p3.accept(&s), Outcome::UpToDate));
    assert_eq!(p3.status(), Status::Synced);
    assert!(!store.has_record("stardew"));

    // P3 plays: its version carries the Switch's files on.
    p3.farm("Farm_1", "<SaveGame>farm, pc day 2</SaveGame>", "1.6.15");
    let from_pc = uploaded(p3.sync());
    assert_eq!(s3.files_of(&from_pc), s3.files_of(&first));
    let carried = s3.ctx().cloud().unwrap().get_meta(&s3.key, &from_pc).unwrap();
    assert!(!carried.files.iter().any(|f| f.path.contains("default_options")));
    // S3 gets it, and still has its settings and its device save.
    assert_eq!(pulled(s3.sync()), from_pc);
    assert_eq!(s3.read_farm("Farm_1").as_deref(), Some("<SaveGame>farm, pc day 2</SaveGame>"));
    assert_eq!(s3.read(&s3.saves().join("startup_preferences")).as_deref(), Some("switch settings"));
    assert_eq!(s3.read(&s3.other().join("device.bin")).as_deref(), Some("switch device"));
    assert!(!s3.saves().join("default_options").exists());

    // The Switch changes only its own settings: the PC version's saves are
    // the same as before, and the next version is taken without a question.
    write(&s3.saves().join("startup_preferences"), b"switch settings 2");
    let settings = uploaded(s3.sync());
    assert_eq!(p3.status(), Status::CloudNewer);
    assert_eq!(pulled(p3.sync()), settings);
    assert_eq!(p3.read(&p3.other().join("default_options")).as_deref(), Some("pc settings"));
    p3.farm("Farm_1", "<SaveGame>farm, pc day 3</SaveGame>", "1.6.15");
    let next = uploaded(p3.sync());
    assert_eq!(pulled(s3.sync()), next);
    assert_eq!(s3.read(&s3.saves().join("startup_preferences")).as_deref(), Some("switch settings 2"));
    assert_eq!(s3.read_farm("Farm_1").as_deref(), Some("<SaveGame>farm, pc day 3</SaveGame>"));

    // P4: the same kind of PC version on another device (the same key, as a
    // game added from the cloud has), with saves of its own already. It
    // shares the line at its first sync; which saves to continue is asked.
    let p4 = Device::pc(root, &store, "P4", "stardew");
    p4.farm("Farm_1", "<SaveGame>p4 farm</SaveGame>", "1.6.15");
    assert!(matches!(p4.sync(), Outcome::Conflict { .. }));
    assert_eq!(p4.entry().bind, vec![Bind::some(NX, PC, "*/*")]);
    assert_eq!(pulled(p4.sync_with(Resolution::UseCloud(None))), next);
    assert_eq!(p4.read_farm("Farm_1").as_deref(), Some("<SaveGame>farm, pc day 3</SaveGame>"));

    // P4's save location is about to be changed by hand: it keeps its saves
    // apart again, nothing here changes, nothing is declined, and the line
    // is offered again.
    let ctx = p4.ctx();
    assert!(join::forget(&ctx, &ctx.game("stardew").unwrap()).unwrap());
    let entry = p4.entry();
    assert!(entry.bind.is_empty() && entry.record.is_none() && entry.declined.is_empty(), "{entry:#?}");
    assert_eq!(p4.read_farm("Farm_1").as_deref(), Some("<SaveGame>farm, pc day 3</SaveGame>"));
    let s = p4.suggestion().unwrap();
    assert_eq!((s.fit, s.binds.clone()), (Fit::Ready, vec![Bind::some(NX, PC, "*/*")]));

    // A PC version that says no: not offered again, and it keeps a line of
    // its own (its own files, under its own paths).
    let p6 = Device::pc_with(root, &store, "P6", "stardew-p6", "{data}/TestFarm/Saves/**");
    p6.farm("Farm_1", "<SaveGame>p6</SaveGame>", "1.6.15");
    let s = p6.suggestion().expect("offered");
    assert_eq!(s.binds, vec![Bind::some(NX, PC, "*/*")]);
    p6.activate();
    join::decline(&p6.key, &s.def).unwrap();
    assert!(p6.suggestion().is_none_or(|o| o.def != s.def));
    let own = uploaded(p6.sync());
    assert_eq!(p6.files_of(&own), strings(&["data/TestFarm/Saves/Farm_1/Farm_1", "data/TestFarm/Saves/Farm_1/SaveGameInfo"]));
    assert!(p6.entry().bind.is_empty());
}
