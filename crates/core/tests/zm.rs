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
    let line = other.open(line_of).unwrap();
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


// --------------------------------------- one id: converted, then turned on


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






// ------------------------------------------------------------- one id or two

/// The Xbox app's save containers of the game, as one user has them.
const WGS: &str = "Packages/Pub.Game_x/SystemAppData/wgs/000901FDEA947BAA_0000000000000000000000006E9EB5D6";

/// The versions a game can come in here.
#[derive(Clone, Copy, PartialEq, Debug)]
enum V {
    Steam,
    Epic,
    Gog,
    Hand,
    HandElsewhere,
    HandBeside,
    Xbox,
    Eden,
    Ryujinx,
    Console,
    NoRule,
    NoRuleBeside,
    Vita,
    Recomp,
    RecompByHand,
    N64,
}

fn name_of(v: V) -> &'static str {
    match v {
        V::Steam => "Steam 版",
        V::Epic => "Epic 版",
        V::Gog => "GOG 版",
        V::Hand => "手动添加的 PC 版",
        V::HandElsewhere => "手动添加的 PC 版，换了文件夹",
        V::HandBeside => "手动添加的 PC 版，存档在程序旁边",
        V::Xbox => "Xbox 应用版",
        V::Eden => "Eden",
        V::Ryujinx => "Ryujinx",
        V::Console => "Switch 主机",
        V::NoRule => "没有规则的模拟器",
        V::NoRuleBeside => "没有规则的模拟器，存档在程序旁边",
        V::Vita => "Vita3K",
        V::Recomp => "重编译版，按规则认出",
        V::RecompByHand => "重编译版，手动添加",
        V::N64 => "Project64",
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum G {
    /// Converted between the PC's and the Switch's by a rule.
    Converts,
    /// The same files on a PC and on a Switch by a rule.
    SameFiles,
    /// Nothing says how the versions go together.
    NoRule,
    /// A recompilation and an N64 emulator, converted by a rule.
    Majora,
}

struct D {
    p: Plain,
    g: G,
    v: V,
}

impl D {
    fn new(root: &Path, drive: &Drive, dev: &str, key: &str, g: G, v: V) -> D {
        let (name, folder, title) = match g {
            G::Converts => ("Stardew Valley", "StardewValley", STARDEW),
            G::SameFiles => ("Test Farm", "TestFarm", FARM_TITLE),
            G::NoRule => ("Hades", "Hades", 0x0100_535D_0094_8000),
            G::Majora => ("Zelda Majora's Mask", "Majora", 0x0100_AAAA_0094_8000),
        };
        let sub = if g == G::NoRule { "" } else { "/Saves" };
        let nx = || vec![format!("{{nxsave-{title:016x}}}/**"), format!("{{nxdevice-{title:016x}}}/**")];
        let pc = |exe: &str, d: &Path| {
            let exe = d.join(exe).join("game.exe");
            write(&exe, b"exe");
            GameEntry { exe: Some(exe), ..hand(key, name, d, "data", "Roaming", &format!("{{data}}/{folder}/**")) }
        };
        let recomp = |rule: bool, d: &Path| GameEntry {
            exe: Some({
                write(&d.join("Recomp/Zelda64Recompiled.exe"), b"exe");
                d.join("Recomp/Zelda64Recompiled.exe")
            }),
            adapter: rule.then(|| "zelda64recomp".to_string()),
            // As the app adds it by its rule: the rule's own places.
            saves: if rule { Vec::new() } else { vec!["{localappdata}/Zelda64Recompiled/saves/**".into()] },
            ..hand(key, name, d, "localappdata", "Local", "")
        };
        let at = match v {
            V::Steam | V::Epic | V::Gog | V::Hand => format!("Roaming/{folder}{sub}"),
            V::HandElsewhere => format!("Games/{folder}Data{sub}"),
            V::Xbox => format!("AppData/{WGS}"),
            V::NoRule => "Emu/saves".into(),
            V::NoRuleBeside => "Emu/Saves".into(),
            V::HandBeside => format!("My/{folder}/Saves"),
            V::Vita => "Vita3K/ux0/user/00/savedata/PCSB00245".into(),
            V::Recomp | V::RecompByHand => "Local/Zelda64Recompiled/saves".into(),
            V::N64 => "Project64/Save".into(),
            V::Console => "save".into(),
            V::Eden | V::Ryujinx => "emu".into(),
        };
        let mut p = Plain::new(root, drive, dev, &at, |d| match v {
            V::Steam => pc(&format!("Steam/steamapps/common/{folder}"), d),
            V::Epic => pc(&format!("Epic Games/{folder}"), d),
            V::Gog => pc(&format!("GOG Games/{folder}"), d),
            V::Hand => pc(&format!("My/{folder}"), d),
            V::HandElsewhere => GameEntry { exe: Some(d.join("My/game.exe")), ..hand(key, name, d, "games", "Games", &format!("{{games}}/{folder}Data/**")) },
            V::Xbox => {
                let content = d.join("XboxGames/Game/Content");
                write(&content.join("MicrosoftGame.config"), b"<Game/>");
                write(&content.join("appxmanifest.xml"), br#"<Package><Identity Name="Pub.Game"/></Package>"#);
                write(&content.join("gamelaunchhelper.exe"), b"exe");
                GameEntry { exe: Some(content.join("gamelaunchhelper.exe")), ..hand(key, name, d, "data", "AppData", &format!("{{data}}/{WGS}/**")) }
            }
            V::Eden => GameEntry { key: key.into(), name: name.into(), adapter: Some("eden".into()), exe: Some(eden(&d.join("emu"))), saves: nx(), ..Default::default() },
            V::Ryujinx => GameEntry {
                key: key.into(),
                name: name.into(),
                adapter: Some("ryujinx".into()),
                saves: nx(),
                roots: BTreeMap::from([(format!("nxsave-{title:016x}"), d.join("emu").to_string_lossy().into_owned())]),
                ..Default::default()
            },
            V::Console => GameEntry {
                key: key.into(),
                name: name.into(),
                saves: vec![format!("{{nxsave-{title:016x}}}/**")],
                roots: BTreeMap::from([(format!("nxsave-{title:016x}"), d.join("save").to_string_lossy().into_owned())]),
                line: Some("switch-ann".into()),
                ..Default::default()
            },
            V::NoRule => {
                write(&d.join("Emu/snes9x-x64.exe"), b"exe");
                GameEntry { exe: Some(d.join("Emu/snes9x-x64.exe")), ..hand(key, name, d, "home", "", "{home}/Emu/saves/**") }
            }
            V::NoRuleBeside => {
                write(&d.join("Emu/snes9x-x64.exe"), b"exe");
                GameEntry { exe: Some(d.join("Emu/snes9x-x64.exe")), ..hand(key, name, d, "install", "Emu", "{install}/Saves/**") }
            }
            V::HandBeside => {
                write(&d.join(format!("My/{folder}/game.exe")), b"exe");
                GameEntry { exe: Some(d.join(format!("My/{folder}/game.exe"))), ..hand(key, name, d, "install", &format!("My/{folder}"), "{install}/Saves/**") }
            }
            V::Vita => GameEntry { adapter: Some("vita3k".into()), ..hand(key, name, d, "install", "Vita3K", "{install}/ux0/user/00/savedata/PCSB00245/**") },
            V::Recomp => recomp(true, d),
            V::RecompByHand => recomp(false, d),
            V::N64 => GameEntry { adapter: Some("project64".into()), ..hand(key, name, d, "install", "Project64", "{install}/Save/ZELDA MAJORA'S MASK.*") },
        });
        if g == G::NoRule && matches!(v, V::Steam | V::Epic | V::Gog | V::Hand | V::HandElsewhere | V::HandBeside | V::Xbox) {
            p.change(|c| c.games[0].ludusavi_title = Some(name.into()));
        }
        if v == V::Eden {
            p.folder = switch::yuzu_save(&root.join(format!("dev-{dev}")).join("emu/user"), SaveKind::Account, title).unwrap();
            fs::create_dir_all(&p.folder).unwrap();
        }
        D { p, g, v }
    }
    fn nx(&self) -> bool {
        matches!(self.v, V::Eden | V::Ryujinx | V::Console | V::NoRule | V::NoRuleBeside)
    }
    /// Save as the game does.
    fn play(&self, slot: &str, text: &str) {
        // What was written to a wrong place can be in the way of the game's
        // own folder: the walk goes on as if the game had cleared it.
        let own = self.p.folder.join(slot);
        if own.is_file() {
            fs::remove_file(&own).unwrap();
        }
        match (self.g, self.v) {
            (_, V::Xbox) => {
                self.p.put("containers.index", "index");
                self.p.put("8F58138D093A4B709EC387DF9E00158C/container.4", "manifest");
                self.p.put("8F58138D093A4B709EC387DF9E00158C/CDC231AC8DB3414C8DA4E573C902540C", text);
            }
            (G::Converts, _) => {
                let data = xml(slot, text);
                let data = if self.nx() { zlib(&data, flate2::Compression::fast()) } else { data };
                write(&self.p.folder.join(slot).join(slot), &data);
                write(&self.p.folder.join(slot).join("SaveGameInfo"), &info_of(slot));
            }
            (G::SameFiles, _) => self.p.put(&format!("{slot}/{slot}"), text),
            (G::NoRule, V::Vita) => self.p.put("SDSLOT.DAT", text),
            (G::NoRule, V::NoRule | V::NoRuleBeside) => self.p.put("Mcd001.ps2", text),
            (G::NoRule, _) => self.p.put(&format!("{slot}.sav"), text),
            (G::Majora, V::N64) => self.p.put("ZELDA MAJORA'S MASK.fla", text),
            (G::Majora, V::NoRule) => self.p.put("Mcd001.n64", text),
            (G::Majora, _) => self.p.put("mm.n64.us.1.0.bin", text),
        }
    }
    /// What is in the device's folders by now, as the game there sees it:
    /// `own`, `other` (the other's progress, usable), `raw` (the other's,
    /// not usable here or in a place the game never looks).
    fn holds(&self, mine: &str, theirs: &str) -> String {
        let dir = self.p.home.parent().unwrap().join(self.p.home.file_name().unwrap().to_string_lossy().replace("home-", "dev-"));
        let mut found: Vec<&'static str> = Vec::new();
        fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
            for e in fs::read_dir(dir).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() { walk(&p, out) } else { out.push(p) }
            }
        }
        let mut files = Vec::new();
        walk(&dir, &mut files);
        for f in files {
            let Ok(b) = fs::read(&f) else { continue };
            let zipped = b.first() == Some(&0x78) && b.len() > 2 && !b.starts_with(b"<?xml");
            let text = if zipped { let mut out = Vec::new(); if flate2::read::ZlibDecoder::new(&b[..]).read_to_end(&mut out).is_err() { continue }; String::from_utf8_lossy(&out).into_owned() } else { String::from_utf8_lossy(&b).into_owned() };
            let at_home = f.starts_with(&self.p.folder);
            let right_form = self.g != G::Converts || self.v == V::Xbox || zipped == self.nx();
            let named = |slot: &str| f.file_name().is_some_and(|n| n.to_string_lossy().starts_with(slot));
            let right_place = match self.g {
                _ if self.v == V::Xbox => at_home,
                G::Converts | G::SameFiles => f.strip_prefix(&self.p.folder).is_ok_and(|r| r.components().count() == 2 && r.parent().unwrap() == Path::new(f.file_name().unwrap())),
                _ => at_home,
            };
            let right_name = match (self.g, self.v) {
                (_, V::Xbox) => named("CDC231AC8DB3414C8DA4E573C902540C"),
                (G::NoRule, V::Vita) => named("SDSLOT"),
                (G::NoRule, V::NoRule | V::NoRuleBeside) => named("Mcd001"),
                (G::NoRule, _) => named("Profile"),
                (G::Majora, V::N64) => named("ZELDA"),
                (G::Majora, V::NoRule) => named("Mcd001"),
                (G::Majora, _) => named("mm.n64"),
                _ => true,
            };
            if text.contains(mine) {
                found.push("自己的");
            } else if text.contains(theirs) {
                found.push(if at_home && right_form && right_place && right_name { "对方的，能用" } else { "【对方的，写错了】" });
            }
        }
        found.sort();
        found.dedup();
        if found.is_empty() { "没有存档".into() } else { found.join("＋") }
    }
    fn seen(&self) -> String {
        let ctx = self.p.ctx();
        match versions::row(&ctx, &ctx.game(&self.p.key).unwrap()) {
            Ok(r) => match r.versions.is_empty() {
                true => "看不到别的版本".into(),
                false => r.versions.iter().map(|v| if v.on { "一起同步".to_string() } else { match &v.block { None => "可以打开".into(), Some(Block::Convert) => "先转换一次".into(), Some(b) => format!("不能：{b:?}") } }).collect::<Vec<_>>().join("、"),
            },
            Err(e) => format!("报错：{e:#}").chars().take(40).collect(),
        }
    }
}

/// The id the app gives the second device's game when it is added after the
/// first device uploaded: whether that is the first one's.
fn id_when_later(root: &Path, g: G, a: V, b: V) -> bool {
    let drive = Drive::default();
    let name = match g { G::Converts => "Stardew Valley", G::SameFiles => "Test Farm", G::NoRule => "Hades", G::Majora => "Zelda Majora's Mask" };
    let key = id(name);
    let a = D::new(root, &drive, "A", &key, g, a);
    a.play("Profile1", "PROGRESS-OF-A");
    let _ = a.p.sync(Resolution::Auto, Trigger::SyncNow);
    let b = D::new(root, &drive, "B", "not-added-yet", g, b);
    std::env::set_var("LUDONIMBUS_HOME", &b.p.home);
    let mut cfg = config::load().unwrap();
    let entry = cfg.games.remove(0);
    cfg.cloud = CloudConfig::LocalFolder { path: "/cloud".into() };
    let cloud = Cloud::new(Box::new(drive.clone()), &cfg.device.id, &cfg.device.name);
    ludonimbus_core::savelib::refresh(&cfg, &cloud).unwrap();
    ludonimbus_core::games::free_key(&cfg, &key, &entry) == key
}

/// What the second device's first sync does, and where the two are then.
fn walk_pair(root: &Path, g: G, a: V, b: V, played: bool, one_id: bool) -> String {
    let drive = Drive::default();
    let name = match g { G::Converts => "Stardew Valley", G::SameFiles => "Test Farm", G::NoRule => "Hades", G::Majora => "Zelda Majora's Mask" };
    let key = id(name);
    let other = if one_id { key.clone() } else { format!("{key}-2") };
    let (a, b) = (D::new(root, &drive, "A", &key, g, a), D::new(root, &drive, "B", &other, g, b));
    a.play("Profile1", "PROGRESS-OF-A");
    if a.p.sync(Resolution::Auto, Trigger::SyncNow).is_err() {
        return "A 传不上去".into();
    }
    if played {
        b.play("Profile1", "PROGRESS-OF-B");
    }
    let o = b.p.sync(Resolution::Auto, Trigger::PreLaunch);
    let first = match &o {
        Ok(Outcome::Uploaded { .. }) => "上传".to_string(),
        Ok(Outcome::Pulled { .. }) => "取回".into(),
        Ok(Outcome::Conflict { .. }) => "问留哪份".into(),
        Ok(Outcome::UpToDate) => "已同步".into(),
        Ok(Outcome::NothingToSave) => "没有可传的".into(),
        Ok(o) => format!("{o:?}").chars().take(30).collect(),
        Err(e) => format!("报错（{}）", format!("{e:#}").chars().take(28).collect::<String>()),
    };
    let held = b.holds("PROGRESS-OF-B", "PROGRESS-OF-A");
    let mut after = String::new();
    if matches!(o, Ok(Outcome::Conflict { .. })) {
        let o = b.p.sync(Resolution::UseCloud(None), Trigger::SyncNow);
        after = format!("，选云端后{}{}", if o.is_err() { "报错，" } else { "" }, b.holds("PROGRESS-OF-B", "PROGRESS-OF-A"));
    }
    // Both once more, so that each knows of the other.
    b.play("Profile1", "PROGRESS-OF-B2");
    let _ = b.p.sync(Resolution::Auto, Trigger::SyncNow);
    let back = a.p.sync(Resolution::Auto, Trigger::PreLaunch);
    let shared = !a.p.line().is_empty() && a.p.line() == b.p.line();
    let _ = &back;
    let a_holds = a.holds("PROGRESS-OF-A", "PROGRESS-OF-B2");
    let _ = b.p.sync(Resolution::Auto, Trigger::SyncNow);
    format!("{}；后来的那台第一次同步：{first}，{held}{after}；它看到：{}；先来的那台再启动：{a_holds}", if shared { "同一条线" } else { "各用各的线" }, b.seen())
}

fn all_files(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() { todo.push(p) } else { out.push(p.strip_prefix(dir).unwrap().display().to_string()) }
        }
    }
    out.sort();
    out
}

/// Where single files end up, for a few pairs under one id.
#[test]
fn zm_show() {
    ludonimbus_core::crosssaves::add_rule("test-farm.yaml", RULE_SAME);
    std::env::set_var("LUDONIMBUS_LANG", "zh");
    let tmp = tempfile::tempdir().unwrap();
    for (n, (g, a, b)) in [(G::Converts, V::Steam, V::HandElsewhere), (G::NoRule, V::Steam, V::HandElsewhere), (G::NoRule, V::Steam, V::NoRule), (G::NoRule, V::NoRule, V::Steam), (G::Converts, V::Steam, V::Xbox), (G::Converts, V::Hand, V::Xbox), (G::Converts, V::NoRule, V::NoRuleBeside), (G::Converts, V::NoRuleBeside, V::NoRule), (G::NoRule, V::NoRule, V::NoRuleBeside)].into_iter().enumerate() {
        let root = tmp.path().join(format!("s{n}"));
        let drive = Drive::default();
        let name = match g { G::Converts => "Stardew Valley", G::SameFiles => "Test Farm", G::NoRule => "Hades", G::Majora => "Zelda Majora's Mask" };
        let key = id(name);
        let (a, b) = (D::new(&root, &drive, "A", &key, g, a), D::new(&root, &drive, "B", &key, g, b));
        a.play("Profile1", "PROGRESS-OF-A");
        let _ = a.p.sync(Resolution::Auto, Trigger::SyncNow);
        println!("\n{g:?} {} / {}\n  A：{:?}", name_of(a.v), name_of(b.v), all_files(&root.join("dev-A")));
        println!("  B 第一次启动：{}\n  B：{:?}", short(&b.p.sync(Resolution::Auto, Trigger::PreLaunch)), all_files(&root.join("dev-B")));
    }
}

/// Whatever two versions of a game are, what becomes of them must not depend
/// on whether two devices happened to give them one id.
#[test]
fn zm_one_id_or_two() {
    ludonimbus_core::crosssaves::add_rule("test-farm.yaml", RULE_SAME);
    std::env::set_var("LUDONIMBUS_LANG", "zh");
    let tmp = tempfile::tempdir().unwrap();
    let pcs = [V::Steam, V::Epic, V::Gog, V::Hand, V::HandElsewhere, V::HandBeside, V::Xbox, V::Eden, V::Ryujinx, V::Console, V::NoRule, V::NoRuleBeside];
    let mut sets: Vec<(G, Vec<V>)> = vec![(G::Converts, pcs.to_vec()), (G::SameFiles, pcs.to_vec())];
    let mut none = pcs.to_vec();
    none.push(V::Vita);
    sets.push((G::NoRule, none));
    sets.push((G::Majora, vec![V::Recomp, V::RecompByHand, V::N64, V::NoRule]));
    let (mut n, mut same, mut done) = (0, 0, 0);
    // ZM_PART=2/4: the second of four parts, each its own process.
    let part = std::env::var("ZM_PART").ok().and_then(|p| p.split_once('/').map(|(i, of)| (i.parse::<usize>().unwrap(), of.parse::<usize>().unwrap()))).unwrap_or((1, 1));
    for (g, vs) in sets {
        for &a in &vs {
            for &b in &vs {
                if (n / 2) % part.1 != part.0 - 1 {
                    n += 2;
                    continue;
                }
                let later = id_when_later(&tmp.path().join(format!("l{n}")), g, a, b);
                let _ = fs::remove_dir_all(tmp.path().join(format!("l{n}")));
                for played in [false, true] {
                    n += 1;
                    let one = walk_pair(&tmp.path().join(format!("o{n}")), g, a, b, played, true);
                    let two = walk_pair(&tmp.path().join(format!("t{n}")), g, a, b, played, false);
                    let _ = fs::remove_dir_all(tmp.path().join(format!("o{n}")));
                    let _ = fs::remove_dir_all(tmp.path().join(format!("t{n}")));
                    let equal = one == two;
                    same += usize::from(equal);
                    done += 1;
                    println!("#{n:04}\t{}\t{g:?}\t{}\t{}\t{}\t{one}\t{two}\t{}", if equal { "一样" } else { "不一样" }, name_of(a), name_of(b), if played { "有存档" } else { "没有存档" }, if later { "同一个编号" } else { "另一个编号" });
                }
            }
        }
    }
    println!("合计 {done} 组，编号相同和不同结果一样的 {same} 组");
}

/// One pair, step by step: the lines and what is on them.
#[test]
fn zm_steps() {
    ludonimbus_core::crosssaves::add_rule("test-farm.yaml", RULE_SAME);
    std::env::set_var("LUDONIMBUS_LANG", "zh");
    let tmp = tempfile::tempdir().unwrap();
    let drive = Drive::default();
    let key = id("Stardew Valley");
    let (a, b) = (D::new(tmp.path(), &drive, "A", &key, G::Converts, V::HandBeside), D::new(tmp.path(), &drive, "B", &key, G::Converts, V::NoRuleBeside));
    let show = |what: &str, r: String| {
        println!("== {what}: {r}\n   A on {:?}\n   B on {:?}", a.p.line(), b.p.line());
        for r in library::load(&drive, &mut LibraryCache::default()).unwrap().records {
            println!("   card {} {:?}", r.id, r.lines.iter().map(|l| (l.id.clone(), l.path.clone(), l.kind.clone(), l.extra.clone())).collect::<Vec<_>>());
        }
    };
    a.play("Profile1", "PROGRESS-OF-A");
    let r = format!("{:?}", a.p.sync(Resolution::Auto, Trigger::SyncNow));
    show("A first", r);
    b.play("Profile1", "PROGRESS-OF-B");
    let r = format!("{:?}", b.p.sync(Resolution::Auto, Trigger::SyncNow));
    show("B first", r);
    b.play("Profile1", "PROGRESS-OF-B2");
    let r = format!("{:?}", b.p.sync(Resolution::Auto, Trigger::SyncNow));
    show("B again", r);
    let r = format!("{:?}", a.p.sync(Resolution::Auto, Trigger::PreLaunch));
    show("A again", r);
}
