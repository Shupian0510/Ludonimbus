//! Versions that keep the same progress in two save formats sync with each
//! other once the user converted saves between them by hand and turned it on
//! ([`versions`], [`ludonimbus_core::transfer`]): every sync converts on the
//! side of the version that came to the other's line. Stardew Valley on a PC
//! (plain farms, with copies of the ones before), in Eden and on a Switch
//! (compressed farms), and Majora's Mask as a recompilation and in Project64.
//! Every device has its own data folder and save folders in a temporary
//! folder; the cloud is in memory. One test, because the data directory is
//! chosen through an environment variable.

use anyhow::Result;
use ludonimbus_core::bind::{Bind, Codec};
use ludonimbus_core::cloud::library::{self, LibraryCache};
use ludonimbus_core::cloud::memory::Memory;
use ludonimbus_core::cloud::store::{Entry, Store};
use ludonimbus_core::cloud::v2::{self, GameRecord, Origin};
use ludonimbus_core::cloud::{Cloud, Unavailable};
use ludonimbus_core::config::{self, AppConfig, CloudConfig, GameEntry};
use ludonimbus_core::join;
use ludonimbus_core::snapshot::{SnapshotSummary, Trigger};
use ludonimbus_core::switch::{self, SaveKind};
use ludonimbus_core::sync::{self, Ctx, Outcome, Resolution, Skip, Status};
use ludonimbus_core::transfer::LeftWhy;
use ludonimbus_core::versions::{self, Block, SyncRow};
use ludonimbus_core::{players, share, state, transfer};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

const STARDEW: u64 = 0x0100_E650_02BB_8000;
/// The Switch game's save data, and the folder of the PC's farms, as the
/// versions here write them.
const NX: &str = "nxsave-0100e65002bb8000";
const PC: &str = "data/StardewValley/Saves";
/// The Eden profile's UUID bytes 01..10.
const EDEN_USER: [u8; 16] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];

// ------------------------------------------------------------------ the cloud

/// A cloud in memory that can be out of reach.
#[derive(Clone, Default)]
struct Drive {
    inner: Arc<Memory>,
    away: Arc<AtomicBool>,
}

impl Drive {
    fn reach(&self) -> Result<()> {
        if self.away.load(Ordering::SeqCst) {
            return Err(Unavailable("out of reach".into()).into());
        }
        Ok(())
    }

    fn set_away(&self, away: bool) {
        self.away.store(away, Ordering::SeqCst);
    }

    /// The one card there is.
    fn card(&self) -> GameRecord {
        let records = library::load(self.inner.as_ref(), &mut LibraryCache::default()).unwrap().records;
        let cards: Vec<&GameRecord> = library::live(&records).collect();
        assert_eq!(cards.len(), 1, "{cards:?}");
        cards[0].clone()
    }

    /// The card without what it says of conversions: as one from before
    /// 1.2 is.
    fn forget_conversions(&self) {
        let mut card = self.card();
        card.converted.clear();
        card.rev += 1;
        self.inner.write(&v2::game_record_path(&card.id), &serde_json::to_vec(&card).unwrap()).unwrap();
    }
}

impl Store for Drive {
    fn kind(&self) -> &'static str {
        "memory"
    }
    fn label(&self) -> String {
        "memory".to_string()
    }
    fn check(&self) -> Result<()> {
        self.reach()
    }
    fn list(&self, dir: &str) -> Result<Vec<Entry>> {
        self.reach()?;
        self.inner.list(dir)
    }
    fn read(&self, path: &str) -> Result<Option<Vec<u8>>> {
        self.reach()?;
        self.inner.read(path)
    }
    fn download(&self, path: &str, dest: &Path) -> Result<()> {
        self.reach()?;
        self.inner.download(path, dest)
    }
    fn write(&self, path: &str, data: &[u8]) -> Result<()> {
        self.reach()?;
        self.inner.write(path, data)
    }
    fn upload(&self, path: &str, src: &Path) -> Result<()> {
        self.reach()?;
        self.inner.upload(path, src)
    }
    fn remove(&self, path: &str) -> Result<()> {
        self.reach()?;
        self.inner.remove(path)
    }
    fn cache_scope(&self) -> Option<String> {
        Some("sync-convert-test".to_string())
    }
}

// ---------------------------------------------------------------- the devices

fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

/// A portable Eden with one profile.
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

/// What a device has the game in.
#[derive(Clone, Copy, PartialEq)]
enum In {
    /// Stardew Valley on a PC, in Eden, and on the Switch itself (the
    /// player's saves are on the line `switch-ann`).
    Pc,
    Eden,
    Console,
    /// Majora's Mask: Zelda 64: Recompiled, and Project64.
    Recomp,
    Project64,
}

struct Device {
    home: PathBuf,
    dir: PathBuf,
    key: String,
    what: In,
    drive: Drive,
}

impl Device {
    fn new(root: &Path, drive: &Drive, name: &str, key: &str, what: In) -> Device {
        let dev = Device { home: root.join(format!("home-{name}")), dir: root.join(format!("dev-{name}")), key: key.to_string(), what, drive: drive.clone() };
        fs::create_dir_all(&dev.home).unwrap();
        fs::create_dir_all(&dev.dir).unwrap();
        dev.activate();
        let at = |dir: &str| dev.dir.join(dir).to_string_lossy().into_owned();
        let root = |name: &str, dir: &str| BTreeMap::from([(name.to_string(), at(dir))]);
        let entry = match what {
            In::Pc => {
                GameEntry { name: "Stardew Valley".into(), saves: vec!["{data}/StardewValley/**".into()], roots: root("data", "Roaming"), ..Default::default() }
            }
            In::Eden => GameEntry {
                name: "星露谷物语".into(),
                adapter: Some("eden".into()),
                exe: Some(eden(&dev.dir.join("emu"))),
                saves: vec![format!("{{nxsave-{STARDEW:016x}}}/**"), format!("{{nxdevice-{STARDEW:016x}}}/**")],
                ..Default::default()
            },
            In::Console => GameEntry {
                name: "Stardew Valley".into(),
                saves: vec![format!("{{nxsave-{STARDEW:016x}}}/**")],
                roots: root(NX, "save"),
                line: Some("switch-ann".into()),
                ..Default::default()
            },
            In::Recomp => GameEntry {
                name: "The Legend of Zelda: Majora's Mask".into(),
                adapter: Some("zelda64recomp".into()),
                saves: vec!["{data}/Zelda64Recompiled/saves/**".into()],
                roots: root("data", "Local"),
                ..Default::default()
            },
            In::Project64 => GameEntry {
                name: "ZELDA MAJORA'S MASK".into(),
                adapter: Some("project64".into()),
                saves: vec!["{install}/Save/ZELDA MAJORA'S MASK.*".into()],
                roots: root("install", "Project64"),
                ..Default::default()
            },
        };
        let mut cfg = AppConfig::default();
        cfg.device.name = name.to_string();
        cfg.cloud = CloudConfig::None;
        cfg.games.push(GameEntry { key: key.to_string(), auto_sync: true, ..entry });
        config::update(|c| {
            *c = cfg.clone();
            Ok(())
        })
        .unwrap();
        fs::create_dir_all(dev.saves()).unwrap();
        dev
    }

    fn activate(&self) {
        std::env::set_var("LUDONIMBUS_HOME", &self.home);
    }

    /// This device, looking at the cloud anew.
    fn ctx(&self) -> Ctx {
        self.activate();
        let cfg = config::load().unwrap();
        let cloud = Cloud::new(Box::new(self.drive.clone()), &cfg.device.id, &cfg.device.name);
        Ctx::with_cloud(cfg, cloud)
    }

    fn entry(&self) -> GameEntry {
        self.activate();
        config::load().unwrap().game(&self.key).unwrap().clone()
    }

    /// The folder the rule's saves are in.
    fn saves(&self) -> PathBuf {
        match self.what {
            In::Pc => self.dir.join("Roaming/StardewValley/Saves"),
            In::Eden => {
                self.activate();
                switch::yuzu_save(&self.dir.join("emu").join("user"), SaveKind::Account, STARDEW).unwrap()
            }
            In::Console => self.dir.join("save"),
            In::Recomp => self.dir.join("Local/Zelda64Recompiled/saves"),
            In::Project64 => self.dir.join("Project64/Save"),
        }
    }

    /// Save a farm as the game does: plain on a PC, which keeps the save
    /// before as `_old`, compressed on the Switch (and not to the very bytes
    /// Ludonimbus makes of it).
    fn play(&self, farm: &str, text: &str) {
        let dir = self.saves().join(farm);
        let (save, info) = (dir.join(farm), dir.join("SaveGameInfo"));
        let data = xml(farm, text);
        if self.what == In::Pc {
            for f in [&save, &info] {
                if f.is_file() {
                    fs::copy(f, format!("{}_old", f.display())).unwrap();
                }
            }
            write(&save, &data);
        } else {
            write(&save, &zlib(&data, flate2::Compression::fast()));
        }
        write(&info, &info_of(farm));
    }

    /// What is in a farm, whatever form it has here.
    fn farm(&self, farm: &str) -> Option<String> {
        let data = fs::read(self.saves().join(farm).join(farm)).ok()?;
        let plain = match self.what {
            In::Pc => {
                assert!(data.starts_with(b"<?xml"), "a PC's farm is plain");
                data
            }
            _ => unzlib(&data),
        };
        let text = String::from_utf8(plain).unwrap();
        Some(text.split("<day>").nth(1).unwrap().split("</day>").next().unwrap().to_string())
    }

    fn read(&self, rel: &str) -> Option<Vec<u8>> {
        fs::read(self.saves().join(rel)).ok()
    }

    fn try_sync(&self, resolution: Resolution) -> Result<Outcome> {
        let ctx = self.ctx();
        sync::sync(&ctx, &ctx.game(&self.key).unwrap(), resolution, Trigger::SyncNow)
    }

    /// After the game was played.
    fn played(&self) -> Outcome {
        let ctx = self.ctx();
        sync::sync(&ctx, &ctx.game(&self.key).unwrap(), Resolution::Auto, Trigger::AutoExit).unwrap()
    }

    fn sync_as(&self, resolution: Resolution) -> Outcome {
        self.try_sync(resolution).unwrap()
    }

    fn sync(&self) -> Outcome {
        self.sync_as(Resolution::Auto)
    }

    /// The background reads the cards, as it does every quarter of an hour,
    /// and the game syncs.
    fn later(&self) -> Outcome {
        let ctx = self.ctx();
        versions::learn(&ctx.cfg, ctx.cloud().unwrap()).unwrap();
        self.sync()
    }

    fn status(&self) -> Status {
        let ctx = self.ctx();
        sync::check(&ctx, &ctx.game(&self.key).unwrap()).status
    }

    fn row(&self) -> SyncRow {
        let ctx = self.ctx();
        versions::row(&ctx, &ctx.game(&self.key).unwrap()).unwrap()
    }

    /// The other versions: what each runs in, whether it is on, whether its
    /// saves are converted, and why it can't be turned on.
    fn switches(&self) -> Vec<(String, bool, bool, Option<Block>)> {
        self.row().versions.into_iter().map(|v| (v.platform, v.on, v.converts, v.block)).collect()
    }

    fn turn(&self, platform: &str, on: bool) -> Result<Outcome> {
        let ctx = self.ctx();
        let game = ctx.game(&self.key).unwrap();
        let row = versions::row(&ctx, &game).unwrap();
        let v = row.versions.iter().find(|v| v.platform == platform).unwrap_or_else(|| panic!("no {platform} in {row:?}"));
        versions::turn(&ctx, &game, &v.id, on)
    }

    /// 「存档转换」: the newest version of the game `from` in the cloud, into
    /// this one.
    fn convert_from(&self, from: &str) -> Result<Outcome> {
        let ctx = self.ctx();
        let id = transfer::newest(&ctx, from)?.unwrap().id;
        transfer::apply(&ctx, from, &id, &self.key, None)
    }

    /// 「存档转换」 of one version of the game `from`: the files that stayed
    /// behind, and why.
    fn convert(&self, from: &str, id: &str) -> Vec<(String, LeftWhy)> {
        let report = transfer::run(&self.ctx(), &transfer::Request::version(from, id, &self.key, None), &transfer::Nothing);
        assert!(report.failed.is_none(), "{:?}", report.failed);
        report.left.into_iter().map(|l| (l.file, l.why)).collect()
    }

    fn versions(&self) -> Vec<SnapshotSummary> {
        self.ctx().cloud().unwrap().list_snapshots(&self.key).unwrap()
    }

    /// A version the user took onto the console in place of what was there,
    /// as it uploads it.
    fn take(&self, files: &[(String, Vec<u8>)], origin: Origin) {
        fs::remove_dir_all(self.saves()).unwrap();
        for (path, data) in files {
            write(&self.saves().join(path.strip_prefix(&format!("{NX}/")).unwrap()), data);
        }
        let ctx = self.ctx();
        let cloud = ctx.cloud().unwrap();
        let line = cloud.open(&self.key).unwrap();
        let version = sync::Foreign {
            key: &self.key,
            files,
            trigger: Trigger::Restore,
            parent: None,
            over_all: true,
            device: (&ctx.cfg.device.id, &ctx.cfg.device.name),
            platform: "console:switch",
            comment: "",
            game_version: None,
            origin: Some(origin),
        };
        let meta = sync::queue_files(&line, &version).unwrap();
        sync::upload_pending(cloud, &meta).unwrap();
        sync::drop_pending(&meta).unwrap();
        in_step(self.sync());
    }

    /// The paths of the files of version `id` on the line the game follows.
    fn files_of(&self, id: &str) -> Vec<String> {
        let mut files: Vec<String> = self.ctx().cloud().unwrap().get_meta(&self.key, id).unwrap().files.into_iter().map(|f| f.path).collect();
        files.sort();
        files
    }

    /// The folder of the line the game follows.
    fn line(&self) -> String {
        self.activate();
        state::game(&self.key).line.map(|l| l.dir().to_string()).unwrap_or_default()
    }
}

/// A farm's save, with the day it is at.
fn xml(farm: &str, day: &str) -> Vec<u8> {
    let rest = "<item><name>Parsnip</name><stack>1</stack></item>".repeat(200);
    format!("<?xml version=\"1.0\" encoding=\"utf-8\"?><SaveGame><farm>{farm}</farm><day>{day}</day>{rest}</SaveGame>").into_bytes()
}

fn info_of(farm: &str) -> Vec<u8> {
    format!("<?xml version=\"1.0\" encoding=\"utf-8\"?><Farmer><name>{farm}</name><gameVersion>1.6.15</gameVersion></Farmer>").into_bytes()
}

fn zlib(data: &[u8], level: flate2::Compression) -> Vec<u8> {
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), level);
    z.write_all(data).unwrap();
    z.finish().unwrap()
}

fn unzlib(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    flate2::read::ZlibDecoder::new(data).read_to_end(&mut out).unwrap();
    out
}

fn on(platform: &str) -> (String, bool, bool, Option<Block>) {
    (platform.to_string(), true, true, None)
}

fn off(platform: &str) -> (String, bool, bool, Option<Block>) {
    (platform.to_string(), false, true, None)
}

/// Saves have to be converted by hand first.
fn not_yet(platform: &str) -> (String, bool, bool, Option<Block>) {
    (platform.to_string(), false, true, Some(Block::Convert))
}

#[track_caller]
fn uploaded(outcome: Outcome) -> String {
    match outcome {
        Outcome::Uploaded { id } => id,
        other => panic!("expected an upload, got {other:?}"),
    }
}

#[track_caller]
fn pulled(outcome: Outcome) -> String {
    match outcome {
        Outcome::Pulled { id, .. } => id,
        other => panic!("expected a pull, got {other:?}"),
    }
}

#[track_caller]
fn in_step(outcome: Outcome) {
    assert!(matches!(outcome, Outcome::UpToDate), "{outcome:?}");
}

#[track_caller]
fn asked(outcome: Outcome) {
    assert!(matches!(outcome, Outcome::Conflict { .. }), "{outcome:?}");
}

#[track_caller]
fn refused(outcome: Result<Outcome>) -> String {
    match outcome {
        Err(e) => format!("{e:#}"),
        Ok(o) => panic!("expected a refusal, got {o:?}"),
    }
}

fn strings(items: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = items.iter().map(|s| s.to_string()).collect();
    out.sort();
    out
}

// ------------------------------------------------------------------ replays

/// The id the app gives a game with this name when it can't see the other
/// device's yet.
fn id(name: &str) -> String {
    ludonimbus_core::games::slugify(name)
}

fn short(o: &Result<Outcome>) -> String {
    match o {
        Ok(Outcome::Uploaded { .. }) => "上传".into(),
        Ok(Outcome::Pulled { .. }) => "取回并写入".into(),
        Ok(Outcome::UpToDate) => "已同步".into(),
        Ok(Outcome::Conflict { .. }) => "问用户选哪份".into(),
        Ok(Outcome::NothingToSave) => "没有存档可传".into(),
        Ok(other) => format!("{other:?}").chars().take(160).collect(),
        Err(e) => format!("报错：{e:#}"),
    }
}

/// What the file of a farm looks like: whose format it is in.
fn form(d: &Device, farm: &str) -> String {
    match fs::read(d.saves().join(farm).join(farm)) {
        Err(_) => "没有存档".into(),
        Ok(b) => {
            let (what, text) = if b.starts_with(b"<?xml") {
                ("PC 格式", String::from_utf8(b).unwrap())
            } else {
                ("Switch 格式", String::from_utf8(unzlib(&b)).unwrap())
            };
            let day = text.split("<day>").nth(1).unwrap().split("</day>").next().unwrap().to_string();
            let own = matches!((d.what, what), (In::Pc, "PC 格式") | (In::Eden | In::Console, "Switch 格式"));
            format!("{day}（{what}{}）", if own { "" } else { "，游戏读不了" })
        }
    }
}

fn cards(drive: &Drive) -> Vec<String> {
    let records = library::load(drive.inner.as_ref(), &mut LibraryCache::default()).unwrap().records;
    let mut out = Vec::new();
    for r in library::live(&records) {
        for l in &r.lines {
            let meta = l.kind.clone().unwrap_or_default();
            out.push(format!("卡片 {} 线 {} 格式 {} kind {} 绑定 {}", r.id, l.id, l.format, meta, l.binds.len()));
        }
    }
    out
}

fn see(d: &Device) -> String {
    let row = {
        let ctx = d.ctx();
        versions::row(&ctx, &ctx.game(&d.key).unwrap())
    };
    match row {
        Ok(r) => {
            let v: Vec<String> = r.versions.iter().map(|v| format!("{}（开 {}，要转换 {}，挡住 {:?}）", v.platform, v.on, v.converts, v.block)).collect();
            if v.is_empty() { "「同步」一行里没有别的版本".into() } else { format!("「同步」一行：{}", v.join("；")) }
        }
        Err(e) => format!("「同步」一行报错：{e:#}"),
    }
}

/// One id for the PC's and the emulator's Stardew Valley.
#[test]
fn zq_one_id_convertible() {
    std::env::set_var("LUDONIMBUS_LANG", "zh");
    let tmp = tempfile::tempdir().unwrap();
    let key = id("Stardew Valley");
    for (n, (first, second, name)) in [(In::Pc, In::Eden, "PC 版先传，模拟器版后来"), (In::Eden, In::Pc, "模拟器版先传，PC 版后来")].into_iter().enumerate() {
        for played in [false, true] {
            println!("\n=== {name}，后来的那台{} ===", if played { "已经有自己的存档" } else { "还没有存档" });
            let root = tmp.path().join(format!("w{n}{played}"));
            let drive = Drive::default();
            let a = Device::new(&root, &drive, "A", &key, first);
            a.play("Farm_1", "A 春 1");
            println!("A 同步：{}", short(&a.try_sync(Resolution::Auto)));
            let b = Device::new(&root, &drive, "B", &key, second);
            if played {
                b.play("Farm_1", "B 春 9");
            }
            println!("B 打开游戏页：状态 {:?}；{}", b.status(), see(&b));
            // 先转换，不同步
            let o = b.try_sync(Resolution::Auto);
            println!("B 同步：{}；B 现在：{}", short(&o), form(&b, "Farm_1"));
            if matches!(o, Ok(Outcome::Conflict { .. })) {
                let o = b.try_sync(Resolution::UseCloud(None));
                println!("B 选云端那份：{}；B 现在：{}", short(&o), form(&b, "Farm_1"));
            }
            println!("B 再看：状态 {:?}；{}", b.status(), see(&b));
            b.play("Farm_2", "B 夏 1");
            println!("B 玩了 Farm_2 再同步：{}", short(&b.try_sync(Resolution::Auto)));
            println!("A 同步：{}；A 的 Farm_1：{}；A 的 Farm_2：{}", short(&a.try_sync(Resolution::Auto)), form(&a, "Farm_1"), form(&a, "Farm_2"));
            println!("云端：{}", cards(&drive).join("；"));
            println!("两台在同一条线：{}", a.line() == b.line());
        }
    }
}

/// The user converts by hand before anything else, with one id.
#[test]
fn zq_one_id_convert_first() {
    std::env::set_var("LUDONIMBUS_LANG", "zh");
    let tmp = tempfile::tempdir().unwrap();
    let key = id("Stardew Valley");
    for (n, (first, second, name)) in [(In::Pc, In::Eden, "PC 版先传，模拟器版后来"), (In::Eden, In::Pc, "模拟器版先传，PC 版后来")].into_iter().enumerate() {
        for played in [false, true] {
            println!("\n=== 先手动转换：{name}，后来的那台{} ===", if played { "已经有自己的存档" } else { "还没有存档" });
            let root = tmp.path().join(format!("c{n}{played}"));
            let drive = Drive::default();
            let a = Device::new(&root, &drive, "A", &key, first);
            a.play("Farm_1", "A 春 1");
            println!("A 同步：{}", short(&a.try_sync(Resolution::Auto)));
            let b = Device::new(&root, &drive, "B", &key, second);
            if played {
                b.play("Farm_2", "B 夏 9");
            }
            let o = b.convert_from(&key);
            println!("B 从 A 的版本转换：{}；B 的 Farm_1：{}", short(&o), form(&b, "Farm_1"));
            println!("B 再看：状态 {:?}；{}", b.status(), see(&b));
            println!("A 同步：{}；A 的 Farm_1：{}", short(&a.try_sync(Resolution::Auto)), form(&a, "Farm_1"));
            println!("云端：{}", cards(&drive).join("；"));
            println!("两台在同一条线：{}", a.line() == b.line());
        }
    }
}

// ------------------------------------------------ games with plain files

/// A device with one game whose saves are plain files in one folder.
struct Plain {
    home: PathBuf,
    key: String,
    drive: Drive,
    folder: PathBuf,
}

impl Plain {
    fn new(root: &Path, drive: &Drive, name: &str, folder: &str, make: impl FnOnce(&Path) -> GameEntry) -> Plain {
        let dir = root.join(format!("dev-{name}"));
        let p = Plain { home: root.join(format!("home-{name}")), key: String::new(), drive: drive.clone(), folder: dir.join(folder) };
        fs::create_dir_all(&p.home).unwrap();
        fs::create_dir_all(&p.folder).unwrap();
        std::env::set_var("LUDONIMBUS_HOME", &p.home);
        let entry = make(&dir);
        let mut cfg = AppConfig::default();
        cfg.device.name = name.to_string();
        cfg.cloud = CloudConfig::None;
        cfg.games.push(GameEntry { auto_sync: true, ..entry.clone() });
        config::update(|c| {
            *c = cfg.clone();
            Ok(())
        })
        .unwrap();
        Plain { key: entry.key, ..p }
    }
    fn ctx(&self) -> Ctx {
        std::env::set_var("LUDONIMBUS_HOME", &self.home);
        let cfg = config::load().unwrap();
        let cloud = Cloud::new(Box::new(self.drive.clone()), &cfg.device.id, &cfg.device.name);
        Ctx::with_cloud(cfg, cloud)
    }
    fn put(&self, file: &str, text: &str) {
        write(&self.folder.join(file), text.as_bytes());
    }
    fn sync(&self, r: Resolution, t: Trigger) -> Result<Outcome> {
        let ctx = self.ctx();
        sync::sync(&ctx, &ctx.game(&self.key).unwrap(), r, t)
    }
    fn go(&self) -> String {
        let o = self.sync(Resolution::Auto, Trigger::PreLaunch);
        let mut said = short(&o);
        if matches!(o, Ok(Outcome::Conflict { .. })) {
            let o = self.sync(Resolution::UseCloud(None), Trigger::SyncNow);
            said = format!("{said}，选云端：{}", short(&o));
        }
        said
    }
    fn status(&self) -> String {
        let ctx = self.ctx();
        format!("{:?}", sync::check(&ctx, &ctx.game(&self.key).unwrap()).status)
    }
    fn files(&self) -> Vec<String> {
        let mut out = Vec::new();
        fn walk(dir: &Path, base: &Path, out: &mut Vec<String>) {
            for e in fs::read_dir(dir).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, base, out);
                } else {
                    out.push(format!("{} = {}", p.strip_prefix(base).unwrap().display(), String::from_utf8_lossy(&fs::read(&p).unwrap())));
                }
            }
        }
        walk(&self.folder, &self.folder, &mut out);
        out.sort();
        out
    }
    fn row(&self) -> String {
        let ctx = self.ctx();
        match versions::row(&ctx, &ctx.game(&self.key).unwrap()) {
            Ok(r) => format!(
                "设备 {:?}；别的版本 {:?}",
                r.devices.iter().map(|d| format!("{}(开 {})", d.name, d.on)).collect::<Vec<_>>(),
                r.versions.iter().map(|v| format!("{}(开 {}，挡住 {:?})", v.platform, v.on, v.block)).collect::<Vec<_>>()
            ),
            Err(e) => format!("{e:#}"),
        }
    }
    fn line(&self) -> String {
        std::env::set_var("LUDONIMBUS_HOME", &self.home);
        state::game(&self.key).line.map(|l| l.dir().to_string()).unwrap_or_default()
    }
}

fn hand(key: &str, name: &str, dir: &Path, root: &str, at: &str, pattern: &str) -> GameEntry {
    GameEntry {
        key: key.into(),
        name: name.into(),
        saves: vec![pattern.into()],
        roots: BTreeMap::from([(root.to_string(), dir.join(at).to_string_lossy().into_owned())]),
        ..Default::default()
    }
}

/// A steam game: what `steamcloud::add_as` makes of it, with one folder.
fn steam(key: &str, name: &str, dir: &Path) -> GameEntry {
    let exe = dir.join("Steam/steamapps/common").join(name).join("game.exe");
    write(&exe, b"exe");
    GameEntry { exe: Some(exe), ..hand(key, name, dir, "data", "Roaming", "{data}/Capcom/RE4/**") }
}

/// The same id, both "pc" to the app: an emulator nobody has a rule for,
/// added by hand, and the Steam version.
#[test]
fn zq_unknown_emulator() {
    std::env::set_var("LUDONIMBUS_LANG", "zh");
    let tmp = tempfile::tempdir().unwrap();
    let name = "Resident Evil 4";
    let key = id(name);
    let mut n = 0;
    for emulator_first in [true, false] {
        for played in [false, true] {
            for same_name in [false, true] {
                n += 1;
                let root = tmp.path().join(format!("u{n}"));
                let drive = Drive::default();
                let emu = |dev: &str| Plain::new(&root, &drive, dev, "Emu/saves", |d| hand(&key, name, d, "home", "", "{home}/Emu/saves/**"));
                let pc = |dev: &str| Plain::new(&root, &drive, dev, "Roaming/Capcom/RE4", |d| steam(&key, name, d));
                let (a, b) = if emulator_first { (emu("A"), pc("B")) } else { (pc("A"), emu("B")) };
                let (fa, fb) = match (emulator_first, same_name) {
                    (_, true) => ("save.dat", "save.dat"),
                    (true, false) => ("Mcd001.ps2", "savegame00.sav"),
                    (false, false) => ("savegame00.sav", "Mcd001.ps2"),
                };
                a.put(fa, "A 的进度");
                let up = short(&a.sync(Resolution::Auto, Trigger::SyncNow));
                if played {
                    b.put(fb, "B 的进度");
                }
                println!(
                    "\n=== {}先传，后来的那台{}，两边的文件名{} ===",
                    if emulator_first { "手动添加的模拟器（没有规则）" } else { "Steam 版" },
                    if played { "有存档" } else { "没有存档" },
                    if same_name { "一样" } else { "不一样" }
                );
                println!("A {up}；B 看到 {}；B 启动前同步：{}", b.status(), b.go());
                println!("B 的存档文件夹：{:?}", b.files());
                println!("同一条线：{}；B 的「同步」一行：{}", a.line() == b.line(), b.row());
            }
        }
    }
}

/// Two PC versions of a game with the same files under one id.
#[test]
fn zq_two_stores() {
    std::env::set_var("LUDONIMBUS_LANG", "zh");
    let tmp = tempfile::tempdir().unwrap();
    let name = "Hades";
    let key = id(name);
    for (n, (sa, sb)) in [("steam", "epic"), ("epic", "steam"), ("steam", "pc"), ("epic", "gog")].into_iter().enumerate() {
        let root = tmp.path().join(format!("s{n}"));
        let drive = Drive::default();
        let of = |dev: &str, store: &str| {
            Plain::new(&root, &drive, dev, "Roaming/Hades", |d| {
                let exe = match store {
                    "steam" => d.join("Steam/steamapps/common/Hades/Hades.exe"),
                    "epic" => d.join("Epic Games/Hades/Hades.exe"),
                    "gog" => d.join("GOG Games/Hades/Hades.exe"),
                    _ => d.join("Games/Hades/Hades.exe"),
                };
                write(&exe, b"exe");
                GameEntry { exe: Some(exe), ..hand(&key, name, d, "data", "Roaming", "{data}/Hades/**") }
            })
        };
        let (a, b) = (of("A", sa), of("B", sb));
        a.put("Profile1.sav", "A 1");
        let up = short(&a.sync(Resolution::Auto, Trigger::SyncNow));
        println!("\n=== 同一个编号：A 是 {sa}，B 是 {sb} ===");
        println!("A {up}；B 看到 {}；B 启动前同步：{}；B：{:?}", b.status(), b.go(), b.files());
        println!("同一条线：{}；B 的「同步」一行：{}", a.line() == b.line(), b.row());
    }
}

// ---------------------------------------------- lines mixed by 1.1.1 before

/// What 1.1.1 did: the saves of `d` go up to the line the record named like
/// its key has, as they are (its own paths), over everything there.
fn raw_upload(d: &Device, line_of: &str, farm: &str) -> String {
    let ctx = d.ctx();
    let cloud = ctx.cloud().unwrap();
    let dir = d.saves().join(farm);
    let base = match d.what {
        In::Pc => PC,
        _ => NX,
    };
    let files: Vec<(String, Vec<u8>)> = [farm, "SaveGameInfo"].iter().map(|f| (format!("{base}/{farm}/{f}"), fs::read(dir.join(f)).unwrap())).collect();
    // Another key of the same name on a device that only knows the cloud.
    let other = Cloud::new(Box::new(d.drive.clone()), "raw-device", "raw");
    let mut line = other.open(line_of).unwrap();
    // 1.1.1 writes no label.
            // (v2) Place has no format
    let head = sync::mainline_head(&cloud_versions(&other, line_of)).map(|h| h.id);
    let platform = sync::platform(&ctx.game(&d.key).unwrap());
    let meta = sync::queue_files(
        &line,
        &sync::Foreign {
            key: line_of,
            files: &files,
            trigger: Trigger::SyncNow,
            parent: head,
            over_all: true,
            device: (&ctx.cfg.device.id, &ctx.cfg.device.name),
            platform: &platform,
            comment: "",
            game_version: None,
            origin: None,
        },
    )
    .unwrap();
    sync::upload_pending(&other, &meta).unwrap();
    sync::drop_pending(&meta).unwrap();
    meta.id
}

fn cloud_versions(cloud: &Cloud, key: &str) -> Vec<SnapshotSummary> {
    cloud.list_snapshots(key).unwrap()
}

/// The line a PC and an emulator shared in 1.1.1: what each does with this
/// build.
#[test]
fn zq_mixed_line() {
    std::env::set_var("LUDONIMBUS_LANG", "zh");
    let tmp = tempfile::tempdir().unwrap();
    let key = id("Stardew Valley");
    for (n, (first, second, name)) in [(In::Pc, In::Eden, "线是 PC 版的，最新一份是模拟器版传的"), (In::Eden, In::Pc, "线是模拟器版的，最新一份是 PC 版传的")].into_iter().enumerate() {
        println!("\n=== 1.1.1 留下的：{name} ===");
        let root = tmp.path().join(format!("m{n}"));
        let drive = Drive::default();
        let a = Device::new(&root, &drive, "A", &key, first);
        a.play("Farm_1", "A 春 1");
        println!("A 同步：{}", short(&a.try_sync(Resolution::Auto)));
        let b = Device::new(&root, &drive, "B", &key, second);
        b.play("Farm_1", "B 春 9");
        let raw = raw_upload(&b, &key, "Farm_1");
        // B remembers that it synced there, as 1.1.1 does.
        {
            let other = Cloud::new(Box::new(drive.clone()), "raw-device", "raw");
            let line = other.open(&key).unwrap();
            let vv = line.view.get(&raw).unwrap().vv.clone();
            let place = line.place.clone();
            b.activate();
            state::update_game(&key, |g| {
                g.last_synced_id = Some(raw.clone());
                g.last_synced_vv = vv;
                g.line = Some(state::LineRef { game: place.game.clone(), line: place.line.clone(), folders: place.folders.clone(), dirs: place.dirs.clone(), checked_at: Some(chrono::Utc::now()), ..Default::default() });
            })
            .unwrap();
        }
        println!("（云端最新一份现在是 B 的原样上传）");
        println!("A 打开：状态 {:?}；{}", a.status(), see(&a));
        println!("A 启动前同步：{}；A 的 Farm_1：{}", short(&a.try_sync(Resolution::Auto)), form(&a, "Farm_1"));
        println!("B 打开：状态 {:?}；{}", b.status(), see(&b));
        println!("B 同步：{}；B 的 Farm_1：{}", short(&b.try_sync(Resolution::Auto)), form(&b, "Farm_1"));
        a.play("Farm_1", "A 春 2");
        println!("A 玩过再同步：{}；A 的 Farm_1：{}", short(&a.try_sync(Resolution::Auto)), form(&a, "Farm_1"));
        println!("B 再同步：{}；B 的 Farm_1：{}", short(&b.try_sync(Resolution::Auto)), form(&b, "Farm_1"));
        // Going back to the other's version by hand.
        let ctx = a.ctx();
        let o = sync::restore(&ctx, &ctx.game(&a.key).unwrap(), &raw);
        println!("A 点「恢复」B 的那一份：{}；A 的 Farm_1：{}", short(&o), form(&a, "Farm_1"));
        println!("云端：{}", cards(&drive).join("；"));
        println!("两台在同一条线：{}", a.line() == b.line());
    }
}

// --------------------------------------- one id: converted, then turned on

/// After the first syncs: the user converts by hand on one of the devices,
/// turns the switch on, and both play on.
#[test]
fn zq_one_id_then_together() {
    std::env::set_var("LUDONIMBUS_LANG", "zh");
    let tmp = tempfile::tempdir().unwrap();
    let key = id("Stardew Valley");
    let of = |d: &Device| match (d.line().split('/').nth(1).map(str::to_string).filter(|n| *n != key), d.what) {
        (Some(own), _) => own,
        (None, In::Pc) => format!("{key}--pc"),
        _ => format!("{key}--switch"),
    };
    let mut n = 0;
    for (first, second, name) in [(In::Pc, In::Eden, "PC 版先传"), (In::Eden, In::Pc, "模拟器版先传")] {
        for on_first in [true, false] {
            n += 1;
            println!("\n=== {name}；在{}上转换并打开 ===", if on_first { "先传的那台" } else { "后来的那台" });
            let root = tmp.path().join(format!("t{n}"));
            let drive = Drive::default();
            let a = Device::new(&root, &drive, "A", &key, first);
            a.play("Farm_1", "A 春 1");
            let b = Device::new(&root, &drive, "B", &key, second);
            b.play("Farm_2", "B 夏 1");
            println!("A 同步：{}；B 同步：{}；A 再同步：{}", short(&a.try_sync(Resolution::Auto)), short(&b.try_sync(Resolution::Auto)), short(&a.try_sync(Resolution::Auto)));
            let (me, other) = if on_first { (&a, &b) } else { (&b, &a) };
            println!("这台上的「同步」一行：{}", see(me));
            // The other version, as this device names it.
            let from = match on_first {
                true => of(other),
                false => of(other),
            };
            let o = me.convert_from(&from);
            println!("手动转换（来源 {from}）：{}；Farm_1：{}；Farm_2：{}", short(&o), form(me, "Farm_1"), form(me, "Farm_2"));
            println!("这台上的「同步」一行：{}", see(me));
            let platform = me.switches().first().map(|s| s.0.clone()).unwrap_or_default();
            let o = me.turn(&platform, true);
            println!("打开和 {platform} 的同步：{}；{}", short(&o), see(me));
            if matches!(o, Ok(Outcome::Conflict { .. })) {
                println!("  选本机的：{}", short(&me.try_sync(Resolution::UseLocal(None))));
            }
            println!("另一台启动前同步：{}；Farm_1：{}；Farm_2：{}", short(&other.later_try()), form(other, "Farm_1"), form(other, "Farm_2"));
            other.play("Farm_1", "接着玩 夏 5");
            println!("另一台玩过：{}；这台同步：{}；Farm_1：{}", short(&other.try_sync(Resolution::Auto)), short(&me.try_sync(Resolution::Auto)), form(me, "Farm_1"));
            me.play("Farm_1", "再接着玩 秋 2");
            println!("这台玩过：{}；另一台同步：{}；Farm_1：{}", short(&me.try_sync(Resolution::Auto)), short(&other.try_sync(Resolution::Auto)), form(other, "Farm_1"));
            println!("云端：{}", cards(&drive).join("；"));
            println!("两台在同一条线：{}", a.line() == b.line());
            // Off again.
            let o = me.turn(&platform, false);
            println!("关掉：{}；另一台：{}；同一条线：{}", short(&o), short(&other.later_try()), a.line() == b.line());
            println!("云端的游戏定义：{:?}", defs(&drive));
        }
    }
}

fn defs(drive: &Drive) -> Vec<String> {
    let cloud = Cloud::new(Box::new(drive.clone()), "look", "look");
    cloud.list_games().unwrap().into_iter().map(|g| format!("{} = {} / {}", g.key, g.adapter.unwrap_or_else(|| "无规则".into()), g.saves.first().cloned().unwrap_or_default())).collect()
}

impl Device {
    fn later_try(&self) -> Result<Outcome> {
        let ctx = self.ctx();
        versions::learn(&ctx.cfg, ctx.cloud().unwrap()).unwrap();
        self.try_sync(Resolution::Auto)
    }
}

// ------------------------------------------------------------- more cases

/// Stardew Valley's layout with the same files on both sides.
const RULE_SAME: &str = r#"id: test-farm
name: Test Farm
ids:
  - nx:0100000000ABC000
  - name:testfarm
lines:
  - id: main
    files: "*/*"
    platforms:
      pc: { saves: TestFarm/Saves }
      switch: { saves: "{nxsave}" }
"#;
const FARM_TITLE: u64 = 0x0100_0000_00AB_C000;

impl Plain {
    fn farm_pc(root: &Path, drive: &Drive, dev: &str, key: &str) -> Plain {
        Plain::new(root, drive, dev, "Roaming/TestFarm/Saves", |d| hand(key, "Test Farm", d, "data", "Roaming", "{data}/TestFarm/**"))
    }
    fn farm_eden(root: &Path, drive: &Drive, dev: &str, key: &str) -> Plain {
        let mut p = Plain::new(root, drive, dev, "emu", |d| GameEntry {
            key: key.into(),
            name: "Test Farm".into(),
            adapter: Some("eden".into()),
            exe: Some(eden(&d.join("emu"))),
            saves: vec![format!("{{nxsave-{FARM_TITLE:016x}}}/**"), format!("{{nxdevice-{FARM_TITLE:016x}}}/**")],
            ..Default::default()
        });
        p.folder = switch::yuzu_save(&root.join(format!("dev-{dev}")).join("emu/user"), SaveKind::Account, FARM_TITLE).unwrap();
        fs::create_dir_all(&p.folder).unwrap();
        p
    }
    fn say(&self) -> String {
        self.files().iter().map(|f| f.chars().take(60).collect::<String>()).collect::<Vec<_>>().join("，")
    }
    fn turn_first(&self, on: bool) -> String {
        let ctx = self.ctx();
        let game = ctx.game(&self.key).unwrap();
        let row = versions::row(&ctx, &game).unwrap();
        match row.versions.first() {
            Some(v) => short(&versions::turn(&ctx, &game, &v.id, on)),
            None => "没有别的版本可打开".into(),
        }
    }
    fn change(&self, f: impl FnOnce(&mut AppConfig)) {
        std::env::set_var("LUDONIMBUS_HOME", &self.home);
        config::update(|c| {
            f(c);
            Ok(())
        })
        .unwrap();
    }
}

/// One id, the same files on both sides by a rule: shared from the first
/// sync on, unless the user turned cross-version syncing off.
#[test]
fn zq_same_files_rule() {
    ludonimbus_core::crosssaves::add_rule("test-farm.yaml", RULE_SAME);
    std::env::set_var("LUDONIMBUS_LANG", "zh");
    let tmp = tempfile::tempdir().unwrap();
    let key = id("Test Farm");
    let mut n = 0;
    for cross in [true, false] {
        for pc_first in [true, false] {
            for played in [false, true] {
                n += 1;
                let root = tmp.path().join(format!("s{n}"));
                let drive = Drive::default();
                let make = |pc: bool, dev: &str| if pc { Plain::farm_pc(&root, &drive, dev, &key) } else { Plain::farm_eden(&root, &drive, dev, &key) };
                let (a, b) = (make(pc_first, "A"), make(!pc_first, "B"));
                for d in [&a, &b] {
                    d.change(|c| c.cross_sync = cross);
                }
                a.put("Farm_1/Farm_1", "A 的进度");
                let up = short(&a.sync(Resolution::Auto, Trigger::SyncNow));
                if played {
                    b.put("Farm_2/Farm_2", "B 的进度");
                }
                println!("\n=== 文件通用的规则；跨版本同步{}；{}先传；后来的那台{} ===", if cross { "开着" } else { "关掉" }, if pc_first { "PC 版" } else { "模拟器版" }, if played { "有存档" } else { "没有存档" });
                println!("A {up}；B 看到 {}；B 启动前同步：{}", b.status(), b.go());
                println!("B 的存档：{}；同一条线：{}；B 的「同步」一行：{}", b.say(), a.line() == b.line(), b.row());
                b.put("Farm_3/Farm_3", "B 接着玩");
                println!("B 玩过：{}；A 启动前同步：{}；A 的存档：{}", short(&b.sync(Resolution::Auto, Trigger::SyncNow)), a.go(), a.say());
                if !cross {
                    println!("B 打开：{}；A 启动前同步：{}；A 的存档：{}；同一条线：{}", b.turn_first(true), a.go(), a.say(), a.line() == b.line());
                }
                println!("云端：{}", cards(&drive).join("；"));
            }
        }
    }
}

fn swap32(data: &[u8]) -> Vec<u8> {
    data.chunks(4).flat_map(|w| w.iter().rev().copied()).collect()
}

fn flash(seed: u8) -> Vec<u8> {
    let mut f = vec![0xFF; 0x20000];
    for (i, b) in f.iter_mut().take(0x1000).enumerate() {
        *b = (i as u8).wrapping_mul(13).wrapping_add(seed);
    }
    f
}

/// Majora's Mask under one id: the recompilation and Project64.
#[test]
fn zq_majora() {
    std::env::set_var("LUDONIMBUS_LANG", "zh");
    let tmp = tempfile::tempdir().unwrap();
    let key = "zelda-majoras-mask";
    let (bin, fla) = ("mm.n64.us.1.0.bin", "ZELDA MAJORA'S MASK.fla");
    let list = |d: &Device| {
        let mut v: Vec<String> = fs::read_dir(d.saves()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v.into_iter()
            .map(|f| {
                let data = fs::read(d.saves().join(&f)).unwrap();
                let what = (0..=9u8).find_map(|s| if data == flash(s) { Some(format!("进度{s}，重编译的格式")) } else if data == swap32(&flash(s)) { Some(format!("进度{s}，Project64 的格式")) } else { None });
                format!("{f} = {}", what.unwrap_or_else(|| "别的".into()))
            })
            .collect::<Vec<_>>()
            .join("，")
    };
    for (n, recomp_first) in [true, false].into_iter().enumerate() {
        let root = tmp.path().join(format!("z{n}"));
        let drive = Drive::default();
        let (wa, wb) = if recomp_first { (In::Recomp, In::Project64) } else { (In::Project64, In::Recomp) };
        let put = |d: &Device, seed: u8| match d.what {
            In::Recomp => write(&d.saves().join(bin), &flash(seed)),
            _ => write(&d.saves().join(fla), &swap32(&flash(seed))),
        };
        println!("\n=== 梅祖拉的假面，一个编号；{}先传 ===", if recomp_first { "重编译版" } else { "Project64" });
        let a = Device::new(&root, &drive, "A", key, wa);
        put(&a, 1);
        println!("A 同步：{}", short(&a.try_sync(Resolution::Auto)));
        let b = Device::new(&root, &drive, "B", key, wb);
        println!("B 还没有存档：状态 {:?}；{}；启动前同步：{}；存档：{}", b.status(), see(&b), short(&b.try_sync(Resolution::Auto)), list(&b));
        put(&b, 2);
        println!("B 玩过：{}；存档：{}；同一条线：{}", short(&b.try_sync(Resolution::Auto)), list(&b), a.line() == b.line());
        let from = if recomp_first { format!("{key}--zelda64recomp") } else { format!("{key}--n64") };
        println!("B 手动转换（来源 {from}）：{}；存档：{}", short(&b.convert_from(&from)), list(&b));
        if let Some(p) = b.switches().first().map(|s| s.0.clone()) {
            println!("B 打开和 {p} 的同步：{}；{}", short(&b.turn(&p, true)), see(&b));
        }
        put(&b, 3);
        println!("B 玩过：{}；A 启动前同步：{}；A 的存档：{}；同一条线：{}", short(&b.try_sync(Resolution::Auto)), short(&a.later_try()), list(&a), a.line() == b.line());
        println!("云端：{}", cards(&drive).join("；"));
        println!("定义：{:?}", defs(&drive));
    }
}

/// No rule says how the saves of these two go together.
#[test]
fn zq_no_rule() {
    std::env::set_var("LUDONIMBUS_LANG", "zh");
    let tmp = tempfile::tempdir().unwrap();
    let name = "Persona 4 Golden";
    let key = id(name);
    let mut n = 0;
    for pc_first in [true, false] {
        for played in [false, true] {
            n += 1;
            let root = tmp.path().join(format!("n{n}"));
            let drive = Drive::default();
            let pc = |dev: &str| Plain::new(&root, &drive, dev, "Roaming/Capcom/RE4", |d| steam(&key, name, d));
            let vita = |dev: &str| {
                Plain::new(&root, &drive, dev, "Vita3K/ux0/user/00/savedata/PCSB00245", |d| GameEntry {
                    adapter: Some("vita3k".into()),
                    ..hand(&key, name, d, "install", "Vita3K", "{install}/ux0/user/00/savedata/PCSB00245/**")
                })
            };
            let (a, b) = if pc_first { (pc("A"), vita("B")) } else { (vita("A"), pc("B")) };
            println!("\n=== 没有规则；{}先传；后来的那台{} ===", if pc_first { "PC 版" } else { "Vita3K" }, if played { "有存档" } else { "没有存档" });
            a.put(if pc_first { "data0001.bin" } else { "SDSLOT.DAT" }, "A 的进度");
            println!("A 同步：{}", short(&a.sync(Resolution::Auto, Trigger::SyncNow)));
            if played {
                b.put(if pc_first { "SDSLOT.DAT" } else { "data0001.bin" }, "B 的进度");
            }
            println!("B 看到 {}；B 启动前同步：{}；B 的存档：{}", b.status(), b.go(), b.say());
            println!("同一条线：{}；B 的「同步」一行：{}", a.line() == b.line(), b.row());
            b.put("later.bin", "B 接着玩");
            println!("B 玩过：{}；A 启动前同步：{}；A 的存档：{}", short(&b.sync(Resolution::Auto, Trigger::SyncNow)), a.go(), a.say());
            println!("云端：{}", cards(&drive).join("；"));
            println!("定义：{:?}", defs(&drive));
        }
    }
}

/// What this device noted of its line, without what a version that tells
/// versions apart adds to it (as 1.1.1 leaves it).
fn as_noted_by_111(home: &Path) {
    let file = home.join("state.json");
    let Ok(text) = fs::read_to_string(&file) else { return };
    let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
    for g in v["games"].as_object_mut().into_iter().flat_map(|g| g.values_mut()) {
        if let Some(l) = g["line"].as_object_mut() {
            l.remove("toldFor");
        }
    }
    fs::write(&file, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
}

/// The same program: added by hand on one device, by its rule on the other.
#[test]
fn zq_by_hand_and_by_rule() {
    std::env::set_var("LUDONIMBUS_LANG", "zh");
    let tmp = tempfile::tempdir().unwrap();
    let name = "The Legend of Zelda: Majora's Mask";
    let key = id(name);
    let mut n = 0;
    for hand_first in [true, false] {
        for upgraded in [false, true] {
            n += 1;
            let root = tmp.path().join(format!("h{n}"));
            let drive = Drive::default();
            let make = |by_rule: bool, dev: &str| {
                Plain::new(&root, &drive, dev, "Local/Zelda64Recompiled/saves", |d| GameEntry {
                    adapter: by_rule.then(|| "zelda64recomp".to_string()),
                    ..hand(&key, name, d, "localappdata", "Local", "{localappdata}/Zelda64Recompiled/saves/**")
                })
            };
            let (a, b) = (make(!hand_first, "A"), make(hand_first, "B"));
            println!("\n=== 同一个重编译版：{}先传；{} ===", if hand_first { "手动添加的" } else { "按规则认出的" }, if upgraded { "两台早就在同步，刚升级" } else { "第二台第一次同步" });
            a.put("mm.n64.us.1.0.bin", "A 的进度");
            println!("A 同步：{}；B 看到 {}；B 启动前同步：{}；B 的存档：{}", short(&a.sync(Resolution::Auto, Trigger::SyncNow)), b.status(), b.go(), b.say());
            if upgraded {
                as_noted_by_111(&a.home);
                as_noted_by_111(&b.home);
            }
            b.put("mm.n64.us.1.0.bin", "B 接着玩");
            println!("B 玩过：{}；A 启动前同步：{}；A 的存档：{}", short(&b.sync(Resolution::Auto, Trigger::SyncNow)), a.go(), a.say());
            a.put("mm.n64.us.1.0.bin", "A 再接着玩");
            println!("A 玩过：{}；B 启动前同步：{}；B 的存档：{}", short(&a.sync(Resolution::Auto, Trigger::SyncNow)), b.go(), b.say());
            println!("同一条线：{}；云端：{}", a.line() == b.line(), cards(&drive).join("；"));
        }
    }
}

/// A third device takes either version from the cloud's list; a device that
/// still has 1.1.1 keeps uploading its saves to the line of the other.
#[test]
fn zq_others() {
    std::env::set_var("LUDONIMBUS_LANG", "zh");
    let tmp = tempfile::tempdir().unwrap();
    let key = id("Stardew Valley");
    println!("\n=== 第三台设备从云端添加 ===");
    let root = tmp.path().join("o1");
    let drive = Drive::default();
    let a = Device::new(&root, &drive, "A", &key, In::Pc);
    a.play("Farm_1", "A 春 1");
    let b = Device::new(&root, &drive, "B", &key, In::Eden);
    b.play("Farm_2", "B 夏 1");
    println!("A：{}；B：{}", short(&a.try_sync(Resolution::Auto)), short(&b.try_sync(Resolution::Auto)));
    println!("云端列出的游戏：{:?}", defs(&drive));
    let c = Device::new(&root, &drive, "C", &format!("{key}--switch"), In::Eden);
    println!("C 添加模拟器版：{}；Farm_1：{}；Farm_2：{}；和 B 同一条线：{}", short(&c.try_sync(Resolution::Auto)), form(&c, "Farm_1"), form(&c, "Farm_2"), c.line() == b.line());
    let d = Device::new(&root, &drive, "D", &key, In::Pc);
    println!("D 添加 PC 版：{}；Farm_1：{}；Farm_2：{}；和 A 同一条线：{}", short(&d.try_sync(Resolution::Auto)), form(&d, "Farm_1"), form(&d, "Farm_2"), d.line() == a.line());
    c.play("Farm_2", "C 夏 2");
    println!("C 玩过：{}；B：{}；Farm_2：{}", short(&c.try_sync(Resolution::Auto)), short(&b.later_try()), form(&b, "Farm_2"));

    println!("\n=== 另一台还是 1.1.1，一直往这条线上传 ===");
    let root = tmp.path().join("o2");
    let drive = Drive::default();
    let a = Device::new(&root, &drive, "A", &key, In::Pc);
    a.play("Farm_1", "A 春 1");
    println!("A：{}", short(&a.try_sync(Resolution::Auto)));
    let old = Device::new(&root, &drive, "Old", &key, In::Eden);
    for day in 1..=3 {
        old.play("Farm_1", &format!("旧版 {day}"));
        raw_upload(&old, &key, "Farm_1");
        println!("旧版上传后 A：状态 {:?}；{}；Farm_1：{}", a.status(), short(&a.later_try()), form(&a, "Farm_1"));
        a.play("Farm_1", &format!("A 春 {}", day + 1));
        println!("A 玩过：{}；状态 {:?}；Farm_1：{}", short(&a.try_sync(Resolution::Auto)), a.status(), form(&a, "Farm_1"));
    }
    let e = Device::new(&root, &drive, "E", &key, In::Pc);
    raw_upload(&old, &key, "Farm_1");
    println!("新加的 PC（云端最新一份是旧版传的）：{}；Farm_1：{}", short(&e.try_sync(Resolution::Auto)), form(&e, "Farm_1"));
}

/// Both devices sync for the first time at once: B has looked at the cloud
/// (nothing there) before A's upload makes the record.
#[test]
fn zq_same_moment() {
    std::env::set_var("LUDONIMBUS_LANG", "zh");
    let tmp = tempfile::tempdir().unwrap();
    let key = id("Stardew Valley");
    for (n, (first, second, name)) in [(In::Pc, In::Eden, "PC 版抢先"), (In::Eden, In::Pc, "模拟器版抢先")].into_iter().enumerate() {
        println!("\n=== 两台同时第一次同步：{name} ===");
        let root = tmp.path().join(format!("r{n}"));
        let drive = Drive::default();
        let a = Device::new(&root, &drive, "A", &key, first);
        a.play("Farm_1", "A 春 1");
        let b = Device::new(&root, &drive, "B", &key, second);
        b.play("Farm_1", "B 春 9");
        let on_b = b.ctx();
        let game = on_b.game(&key).unwrap();
        println!("B 先看了一眼云端：{:?}", sync::check(&on_b, &game).status);
        println!("A 同步：{}", short(&a.try_sync(Resolution::Auto)));
        b.activate();
        println!("B 接着同步（还拿着刚才看到的）：{}", short(&sync::sync(&on_b, &game, Resolution::Auto, Trigger::SyncNow)));
        println!("A 启动前：{}；A 的 Farm_1：{}", short(&a.later_try()), form(&a, "Farm_1"));
        a.play("Farm_1", "A 春 2");
        println!("A 玩过：{}；B 启动前：{}；B 的 Farm_1：{}", short(&a.try_sync(Resolution::Auto)), short(&b.later_try()), form(&b, "Farm_1"));
        println!("同一条线：{}；云端：{}", a.line() == b.line(), cards(&drive).join("；"));
    }
}

/// Runs something right before one request goes to the drive.
struct Between {
    inner: Drive,
    at: String,
    act: std::sync::Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl Between {
    fn now(&self, what: String) {
        if what == self.at {
            let act = self.act.lock().unwrap().take();
            if let Some(act) = act {
                act();
            }
        }
    }
}

impl Store for Between {
    fn kind(&self) -> &'static str {
        self.inner.kind()
    }
    fn label(&self) -> String {
        self.inner.label()
    }
    fn check(&self) -> Result<()> {
        self.inner.check()
    }
    fn list(&self, dir: &str) -> Result<Vec<Entry>> {
        self.now(format!("list {dir}"));
        self.inner.list(dir)
    }
    fn read(&self, path: &str) -> Result<Option<Vec<u8>>> {
        self.now(format!("read {path}"));
        self.inner.read(path)
    }
    fn download(&self, path: &str, dest: &Path) -> Result<()> {
        self.inner.download(path, dest)
    }
    fn write(&self, path: &str, data: &[u8]) -> Result<()> {
        self.now(format!("write {path}"));
        self.inner.write(path, data)
    }
    fn upload(&self, path: &str, src: &Path) -> Result<()> {
        self.inner.upload(path, src)
    }
    fn remove(&self, path: &str) -> Result<()> {
        self.inner.remove(path)
    }
    fn cache_scope(&self) -> Option<String> {
        self.inner.cache_scope()
    }
}

/// The record comes from A between B's look and B's own write of it: before
/// B reads it to write (`read`), and after that (`write`, which goes over
/// A's).
#[test]
fn zq_race() {
    std::env::set_var("LUDONIMBUS_LANG", "zh");
    let tmp = tempfile::tempdir().unwrap();
    let key = id("Stardew Valley");
    let mut n = 0;
    for at in ["read", "write"] {
        for (first, second, name) in [(In::Pc, In::Eden, "A 是 PC 版"), (In::Eden, In::Pc, "A 是模拟器版")] {
            n += 1;
            println!("\n=== B 正要{}游戏记录时，A 的记录写进了云端；{name} ===", if at == "read" { "读" } else { "写" });
            let root = tmp.path().join(format!("w{n}"));
            let drive = Drive::default();
            let a = std::sync::Arc::new(Device::new(&root, &drive, "A", &key, first));
            a.play("Farm_1", "A 春 1");
            let b = Device::new(&root, &drive, "B", &key, second);
            b.play("Farm_1", "B 春 9");
            b.activate();
            let cfg = config::load().unwrap();
            let (home, a2) = (b.home.clone(), a.clone());
            let act: Box<dyn FnOnce() + Send> = Box::new(move || {
                println!("  （A 这时同步：{}）", short(&a2.try_sync(Resolution::Auto)));
                std::env::set_var("LUDONIMBUS_HOME", &home);
            });
            let between = Between { inner: drive.clone(), at: format!("{at} library/{key}.json"), act: std::sync::Mutex::new(Some(act)) };
            let cloud = Cloud::new(Box::new(between), &cfg.device.id, &cfg.device.name);
            let on_b = Ctx::with_cloud(cfg, cloud);
            let game = on_b.game(&key).unwrap();
            println!("B 同步：{}", short(&sync::sync(&on_b, &game, Resolution::Auto, Trigger::SyncNow)));
            println!("云端：{}", cards(&drive).join("；"));
            println!("A 启动前：{}；A 的 Farm_1：{}", short(&a.later_try()), form(&a, "Farm_1"));
            a.play("Farm_1", "A 春 2");
            println!("A 玩过：{}；B 启动前：{}；B 的 Farm_1：{}", short(&a.try_sync(Resolution::Auto)), short(&b.later_try()), form(&b, "Farm_1"));
            b.play("Farm_1", "B 夏 3");
            println!("B 玩过：{}；A 启动前：{}；A 的 Farm_1：{}", short(&b.try_sync(Resolution::Auto)), short(&a.later_try()), form(&a, "Farm_1"));
            println!("同一条线：{}；云端：{}", a.line() == b.line(), cards(&drive).join("；"));
            // Two days later each looks at the record again.
            for d in [&*a, &b] {
                d.activate();
                state::update_game(&key, |g| {
                    if let Some(l) = g.line.as_mut() {
                        l.checked_at = Some(chrono::Utc::now() - chrono::Duration::days(2));
                    }
                })
                .unwrap();
            }
            for (d, who) in [(&*a, "A"), (&b, "B"), (&*a, "A"), (&b, "B")] {
                d.play("Farm_1", &format!("{who} 两天后"));
                println!("  两天后 {who} 玩过：{}；Farm_1：{}", short(&d.try_sync(Resolution::Auto)), form(d, "Farm_1"));
            }
            println!("  A 启动前：{}；B 启动前：{}；同一条线：{}；云端：{}", short(&a.later_try()), short(&b.later_try()), a.line() == b.line(), cards(&drive).join("；"));
        }
    }
}

/// What 1.1.1 left where no rule says anything: the PC version's line with
/// a version Vita3K's folder went up as, and the other way round.
#[test]
fn zq_mixed_no_rule() {
    std::env::set_var("LUDONIMBUS_LANG", "zh");
    let tmp = tempfile::tempdir().unwrap();
    let name = "Persona 4 Golden";
    let key = id(name);
    for (n, pc_first) in [true, false].into_iter().enumerate() {
        let root = tmp.path().join(format!("q{n}"));
        let drive = Drive::default();
        let pc = |dev: &str| Plain::new(&root, &drive, dev, "Roaming/Capcom/RE4", |d| steam(&key, name, d));
        let vita = |dev: &str| {
            Plain::new(&root, &drive, dev, "Vita3K/ux0/user/00/savedata/PCSB00245", |d| GameEntry {
                adapter: Some("vita3k".into()),
                ..hand(&key, name, d, "install", "Vita3K", "{install}/ux0/user/00/savedata/PCSB00245/**")
            })
        };
        let (a, b) = if pc_first { (pc("A"), vita("B")) } else { (vita("A"), pc("B")) };
        println!("\n=== 没有规则，1.1.1 已经混在一条线上；线是{}的 ===", if pc_first { "PC 版" } else { "Vita3K" });
        a.put(if pc_first { "data0001.bin" } else { "SDSLOT.DAT" }, "A 的进度");
        println!("A 同步：{}", short(&a.sync(Resolution::Auto, Trigger::SyncNow)));
        b.put(if pc_first { "SDSLOT.DAT" } else { "data0001.bin" }, "B 的进度");
        // B's saves go up to A's line as they are.
        let ctx = b.ctx();
        let entry = ctx.game(&key).unwrap().clone();
        let at = if pc_first { "install/ux0/user/00/savedata/PCSB00245/SDSLOT.DAT" } else { "data/Capcom/RE4/data0001.bin" };
        let other = Cloud::new(Box::new(drive.clone()), "raw-device", "raw");
        let mut line = other.open(&key).unwrap();
                    // (v2) Place has no format
        let head = sync::mainline_head(&cloud_versions(&other, &key)).map(|h| h.id);
        let platform = sync::platform(&entry);
        let files = [(at.to_string(), "B 的进度".as_bytes().to_vec())];
        let meta = sync::queue_files(
            &line,
            &sync::Foreign { key: &key, files: &files, trigger: Trigger::SyncNow, parent: head, over_all: true, device: (&ctx.cfg.device.id, &ctx.cfg.device.name), platform: &platform, comment: "", game_version: None, origin: None },
        )
        .unwrap();
        sync::upload_pending(&other, &meta).unwrap();
        sync::drop_pending(&meta).unwrap();
        let place = line.place.clone();
        let vv = other.open(&key).unwrap().view.get(&meta.id).unwrap().vv.clone();
        state::update_game(&key, |g| {
            g.last_synced_id = Some(meta.id.clone());
            g.last_synced_vv = vv;
            g.line = Some(state::LineRef { game: place.game.clone(), line: place.line.clone(), folders: place.folders.clone(), dirs: place.dirs.clone(), checked_at: Some(chrono::Utc::now()), ..Default::default() });
        })
        .unwrap();
        println!("升级后 A 看到 {}；A 启动前：{}；A 的存档：{}", a.status(), a.go(), a.say());
        println!("升级后 B 看到 {}；B 启动前：{}；B 的存档：{}", b.status(), b.go(), b.say());
        a.put("a-later.bin", "A 接着玩");
        println!("A 玩过：{}；B 启动前：{}；B 的存档：{}", short(&a.sync(Resolution::Auto, Trigger::SyncNow)), b.go(), b.say());
        b.put("b-later.bin", "B 接着玩");
        println!("B 玩过：{}；A 启动前：{}；A 的存档：{}", short(&b.sync(Resolution::Auto, Trigger::SyncNow)), a.go(), a.say());
        println!("同一条线：{}；云端：{}", a.line() == b.line(), cards(&drive).join("；"));
    }
}

/// #256: the same version with its saves in another folder, on a line that
/// a version of another format shares through bindings. What that one
/// uploads is this line's, wherever this device keeps it.
#[test]
fn zq_other_folder_on_a_shared_line() {
    ludonimbus_core::crosssaves::add_rule("test-farm.yaml", RULE_SAME);
    std::env::set_var("LUDONIMBUS_LANG", "zh");
    let tmp = tempfile::tempdir().unwrap();
    let key = id("Test Farm");
    let root = tmp.path().join("f1");
    let drive = Drive::default();
    println!("\n=== PC 版、模拟器版按规则共用一条线；第三台是 PC 版，存档放在别的文件夹 ===");
    let a = Plain::farm_pc(&root, &drive, "A", &key);
    a.put("Farm_1/Farm_1", "A 的进度");
    println!("A：{}", short(&a.sync(Resolution::Auto, Trigger::SyncNow)));
    let b = Plain::farm_eden(&root, &drive, "B", &key);
    println!("B：{}；B 的存档：{}", b.go(), b.say());
    b.put("Farm_2/Farm_2", "B 接着玩");
    println!("B 玩过：{}", short(&b.sync(Resolution::Auto, Trigger::SyncNow)));
    let c = Plain::new(&root, &drive, "C", "MyGames/Farm/Saves", |d| hand(&key, "Test Farm", d, "home", "", "{home}/MyGames/Farm/**"));
    println!("C 看到 {}；C：{}；C 的存档：{}", c.status(), c.go(), c.say());
    println!("同一条线：{}", a.line() == c.line());
}

/// An emulator with a rule, whose memory cards all its games share: the
/// program added by hand is recognised (`adapters::detect`), and its saves
/// aren't a PC game's. Against the Steam version, under one id.
#[test]
fn zq_memory_cards() {
    std::env::set_var("LUDONIMBUS_LANG", "zh");
    let tmp = tempfile::tempdir().unwrap();
    let name = "Resident Evil 4";
    let key = id(name);
    println!("pcsx2-qt.exe 认成：{:?}", ludonimbus_core::adapters::detect(Path::new("/games/PCSX2/pcsx2-qt.exe")).map(|a| a.key.clone()));
    let mut n = 0;
    for emulator_first in [true, false] {
        for played in [false, true] {
            n += 1;
            let root = tmp.path().join(format!("m{n}"));
            let drive = Drive::default();
            let emu = |dev: &str| {
                Plain::new(&root, &drive, dev, "PCSX2/memcards", |d| {
                    let exe = d.join("PCSX2/pcsx2-qt.exe");
                    write(&exe, b"exe");
                    GameEntry { adapter: Some("pcsx2".into()), exe: Some(exe), roots: [("cards".to_string(), d.join("PCSX2/memcards").to_string_lossy().into_owned())].into(), ..hand(&key, name, d, "install", "PCSX2", "{cards}/**") }
                })
            };
            let pc = |dev: &str| Plain::new(&root, &drive, dev, "Roaming/Capcom/RE4", |d| steam(&key, name, d));
            let (a, b) = if emulator_first { (emu("A"), pc("B")) } else { (pc("A"), emu("B")) };
            let (fa, fb) = if emulator_first { ("Mcd001.ps2", "savegame00.sav") } else { ("savegame00.sav", "Mcd001.ps2") };
            a.put(fa, "A 的进度");
            let up = short(&a.sync(Resolution::Auto, Trigger::SyncNow));
            if played {
                b.put(fb, "B 的进度");
            }
            println!("\n=== {}先传，后来的那台{} ===", if emulator_first { "PCSX2（有规则）" } else { "Steam 版" }, if played { "有存档" } else { "没有存档" });
            println!("A {up}；B 看到 {}；B 启动前同步：{}", b.status(), b.go());
            println!("B 的存档文件夹：{:?}", b.files());
            println!("同一条线：{}；云端：{}", a.line() == b.line(), cards(&drive).join("；"));
        }
    }
}

/// The user says it isn't the same version (an emulator nobody has a rule
/// for, and the Steam version, under one id): a line of its own.
#[test]
fn zq_user_says_another() {
    std::env::set_var("LUDONIMBUS_LANG", "zh");
    let tmp = tempfile::tempdir().unwrap();
    let name = "Resident Evil 4";
    let key = id(name);
    for (n, played) in [false, true].into_iter().enumerate() {
        let root = tmp.path().join(format!("w{n}"));
        let drive = Drive::default();
        let a = Plain::new(&root, &drive, "A", "Emu/saves", |d| hand(&key, name, d, "home", "", "{home}/Emu/saves/**"));
        let b = Plain::new(&root, &drive, "B", "Roaming/Capcom/RE4", |d| steam(&key, name, d));
        a.put("game.srm", "A 的进度");
        println!("\n=== 用户说「不是同一个版本」；后来的那台{} ===", if played { "有存档" } else { "没有存档" });
        println!("A：{}", short(&a.sync(Resolution::Auto, Trigger::SyncNow)));
        if played {
            b.put("savegame00.sav", "B 的进度");
        }
        println!("B 看到 {}", b.status());
        // The answer: a record of its own.
        let ctx = b.ctx();
        let game = ctx.game(&key).unwrap().clone();
        let record = ctx.cloud().unwrap().begin(&game).unwrap();
        config::update(|c| {
            c.game_mut(&key).unwrap().record = Some(record.clone());
            Ok(())
        })
        .unwrap();
        state::update_game(&key, |g| {
            g.line = None;
            g.conflict = None;
            g.unplaced = None;
        })
        .unwrap();
        println!("B 启动前：{}；B 的存档：{}", b.go(), b.say());
        b.put("savegame01.sav", "B 接着玩");
        println!("B 玩过：{}；A 启动前：{}；A 的存档：{}", short(&b.sync(Resolution::Auto, Trigger::SyncNow)), a.go(), a.say());
        a.put("game2.srm", "A 接着玩");
        println!("A 玩过：{}；B 启动前：{}；B 的存档：{}", short(&a.sync(Resolution::Auto, Trigger::SyncNow)), b.go(), b.say());
        println!("同一条线：{}；云端：{}", a.line() == b.line(), cards(&drive).join("；"));
        println!("云端列出的游戏：{:?}", defs(&drive));
    }
}

/// Two versions with one format (the Steam version and an emulator nobody has
/// a rule for) sync for the first time at once: the record comes from A
/// between B's look and B's own write of it.
#[test]
fn zr_race_same_format() {
    std::env::set_var("LUDONIMBUS_LANG", "zh");
    let tmp = tempfile::tempdir().unwrap();
    let name = "Resident Evil 4";
    let key = id(name);
    let mut n = 0;
    for at in ["read", "write"] {
        for emulator_first in [false, true] {
            for same_name in [false, true] {
                n += 1;
                println!("\n=== B 正要{}游戏记录时，A 的记录写进了云端；A 是{}；两边的文件名{} ===", if at == "read" { "读" } else { "写" }, if emulator_first { "手动添加的模拟器" } else { "Steam 版" }, if same_name { "一样" } else { "不一样" });
                let root = tmp.path().join(format!("k{n}"));
                let drive = Drive::default();
                let emu = |dev: &str| Plain::new(&root, &drive, dev, "Emu/saves", |d| hand(&key, name, d, "home", "", "{home}/Emu/saves/**"));
                let pc = |dev: &str| Plain::new(&root, &drive, dev, "Roaming/Capcom/RE4", |d| steam(&key, name, d));
                let (a, b) = if emulator_first { (emu("A"), pc("B")) } else { (pc("A"), emu("B")) };
                let (fa, fb) = match (emulator_first, same_name) {
                    (_, true) => ("save.dat", "save.dat"),
                    (true, false) => ("Mcd001.ps2", "savegame00.sav"),
                    (false, false) => ("savegame00.sav", "Mcd001.ps2"),
                };
                let a = std::sync::Arc::new(a);
                a.put(fa, "A 1");
                b.put(fb, "B 1");
                std::env::set_var("LUDONIMBUS_HOME", &b.home);
                let cfg = config::load().unwrap();
                let (home, a2) = (b.home.clone(), a.clone());
                let act: Box<dyn FnOnce() + Send> = Box::new(move || {
                    println!("  （A 这时同步：{}）", short(&a2.sync(Resolution::Auto, Trigger::SyncNow)));
                    std::env::set_var("LUDONIMBUS_HOME", &home);
                });
                let between = Between { inner: drive.clone(), at: format!("{at} library/{key}.json"), act: std::sync::Mutex::new(Some(act)) };
                let cloud = Cloud::new(Box::new(between), &cfg.device.id, &cfg.device.name);
                let on_b = Ctx::with_cloud(cfg, cloud);
                let game = on_b.game(&key).unwrap();
                println!("B 同步：{}", short(&sync::sync(&on_b, &game, Resolution::Auto, Trigger::SyncNow)));
                println!("云端：{}", cards(&drive).join("；"));
                let go = |d: &Plain| short(&d.sync(Resolution::Auto, Trigger::PreLaunch));
                let after = |d: &Plain| short(&d.sync(Resolution::Auto, Trigger::AutoExit));
                println!("A 看到 {}；A 启动前：{}；A：{:?}", a.status(), go(&a), a.files());
                a.put(fa, "A 2");
                println!("A 玩过：{}；B 看到 {}；B 启动前：{}；B：{:?}", after(&a), b.status(), go(&b), b.files());
                b.put(fb, "B 2");
                println!("B 玩过：{}；A 看到 {}；A 启动前：{}；A：{:?}", after(&b), a.status(), go(&a), a.files());
                println!("同一条线：{}；云端：{}", a.line() == b.line(), cards(&drive).join("；"));
                for d in [&*a, &b] {
                    std::env::set_var("LUDONIMBUS_HOME", &d.home);
                    state::update_game(&key, |g| {
                        if let Some(l) = g.line.as_mut() {
                            l.checked_at = Some(chrono::Utc::now() - chrono::Duration::days(2));
                        }
                    })
                    .unwrap();
                }
                for (d, who, f) in [(&*a, "A", fa), (&b, "B", fb), (&*a, "A", fa), (&b, "B", fb)] {
                    println!("  两天后 {who} 启动前：{}", go(d));
                    d.put(f, &format!("{who} 两天后"));
                    println!("  两天后 {who} 玩过：{}；{:?}", after(d), d.files());
                }
                println!("  最后 A：{:?}；B：{:?}；同一条线：{}；云端：{}", a.files(), b.files(), a.line() == b.line(), cards(&drive).join("；"));
            }
        }
    }
}
