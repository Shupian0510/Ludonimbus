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

#[test]
fn versions_with_two_save_formats_sync_once_converted_by_hand() {
    std::env::set_var("LUDONIMBUS_LANG", "en");
    let tmp = tempfile::tempdir().unwrap();
    let at = |n: &str| tmp.path().join(n);
    the_switch_version_comes_to_the_pc(&at("1"));
    the_pc_comes_to_a_player_of_a_switch(&at("2"));
    different_progress_is_asked(&at("3"));
    other_devices_go_along(&at("4"));
    saves_that_cannot_be_converted(&at("5"));
    majoras_mask(&at("6"));
    shared_saves(&at("7"));
    conversions_only_the_history_knows(&at("8"));
    a_write_cut_short(&at("9"));
    save_folders_that_are_gone(&at("10"));
    saves_taken_where_they_are_now(&at("11"));
    files_that_no_version_keeps(&at("12"));
    a_pak_that_no_version_keeps(&at("13"));
    a_card_that_joined_an_older_one(&at("14"));
}

/// Eden's version syncs with the PC's on the PC's line. Off until saves were
/// converted by hand and the switch is turned, then both ways by itself, and
/// off again.
fn the_switch_version_comes_to_the_pc(root: &Path) {
    let drive = Drive::default();
    let pc = Device::new(root, &drive, "PC", "sdv", In::Pc);
    pc.play("Farm_1", "spring 1");
    pc.play("Farm_1", "spring 2");
    write(&pc.dir.join("Roaming/StardewValley/startup_preferences"), b"pc settings");
    let first = uploaded(pc.sync());

    // Eden is on another device, with nothing played: never on by itself,
    // not suggested, and the switch says what comes first.
    let nx = Device::new(root, &drive, "NX", "sdv-eden", In::Eden);
    assert!(matches!(nx.sync(), Outcome::NothingToSave));
    assert!(nx.entry().bind.is_empty() && nx.farm("Farm_1").is_none());
    {
        let ctx = nx.ctx();
        assert!(join::suggestion(&ctx, &ctx.game(&nx.key).unwrap()).unwrap().is_none());
    }
    assert_eq!(nx.switches(), [not_yet("pc")]);
    let why = refused(nx.turn("pc", true));
    assert!(why.contains("Save conversion"), "{why}");
    assert!(nx.entry().bind.is_empty() && nx.farm("Farm_1").is_none());
    assert!(drive.card().sync.is_empty() && drive.card().converted.is_empty());

    // Converted by hand: compressed, the PC's copies left behind, on Eden's
    // own line. That alone turns nothing on.
    uploaded(nx.convert_from("sdv").unwrap());
    assert_eq!(nx.farm("Farm_1").as_deref(), Some("spring 2"));
    assert!(nx.read("Farm_1/Farm_1_old").is_none());
    assert_ne!(nx.line(), pc.line());
    assert_eq!(nx.switches(), [off("pc")]);
    let card = drive.card();
    assert_eq!(card.converted.iter().map(|c| (c.from.as_str(), c.to.as_str(), c.by.as_str())).collect::<Vec<_>>(), [("pc", "switch", "NX")]);
    in_step(nx.sync());
    in_step(pc.sync());
    // Everybody may turn it on now.
    assert_eq!(pc.switches(), [off("emu:eden")]);

    // On: the same progress is nothing to ask about and nothing to upload,
    // though not a byte of the farm is the same.
    in_step(nx.turn("pc", true).unwrap());
    let entry = nx.entry();
    let codec = Codec::Convert { line: "stardew-pc".into(), own: "stardew-switch".into() };
    assert_eq!(entry.bind, vec![Bind { codec, ..Bind::some(PC, NX, "*/*") }]);
    assert_eq!(nx.line(), pc.line());
    assert_eq!(nx.status(), Status::Synced);
    assert_eq!(nx.switches(), [on("pc")]);
    assert_eq!(pc.switches(), [on("emu:eden")]);
    assert_eq!(nx.versions().len(), pc.versions().len());
    in_step(pc.sync());

    // The PC plays on: compressed for Eden.
    pc.play("Farm_1", "spring 3");
    let day3 = uploaded(pc.sync());
    assert_eq!(nx.status(), Status::CloudNewer);
    assert_eq!(pulled(nx.sync()), day3);
    assert_eq!(nx.farm("Farm_1").as_deref(), Some("spring 3"));
    assert_eq!(nx.read("Farm_1/SaveGameInfo").unwrap(), info_of("Farm_1"));
    assert!(nx.read("Farm_1/Farm_1_old").is_none() && nx.read("startup_preferences").is_none());
    in_step(nx.sync());
    assert_eq!(nx.status(), Status::Synced);

    // Eden plays on: plain on the line, with the PC's copies and its
    // settings as they were.
    nx.play("Farm_1", "spring 4");
    assert_eq!(nx.status(), Status::LocalChanged);
    let day4 = uploaded(nx.sync());
    assert_eq!(nx.files_of(&day4), pc.files_of(&day3));
    assert_eq!(pulled(pc.sync()), day4);
    assert_eq!(pc.farm("Farm_1").as_deref(), Some("spring 4"));
    assert_eq!(pc.read("Farm_1/Farm_1_old").unwrap(), xml("Farm_1", "spring 2"));
    assert_eq!(fs::read(pc.dir.join("Roaming/StardewValley/startup_preferences")).unwrap(), b"pc settings");
    in_step(pc.sync());
    in_step(nx.sync());

    // The same farm compressed another way is no progress.
    let save = nx.saves().join("Farm_1/Farm_1");
    let plain = unzlib(&fs::read(&save).unwrap());
    fs::write(&save, zlib(&plain, flate2::Compression::best())).unwrap();
    assert_eq!(nx.status(), Status::Synced);
    in_step(nx.sync());

    // A second farm in Eden, and one deleted on the PC with all it had.
    nx.play("Farm_2", "summer 1");
    let two = uploaded(nx.sync());
    assert_eq!(pulled(pc.sync()), two);
    assert_eq!(pc.farm("Farm_2").as_deref(), Some("summer 1"));
    assert_eq!(pc.read("Farm_1/Farm_1_old").unwrap(), xml("Farm_1", "spring 2"));
    fs::remove_dir_all(pc.saves().join("Farm_1")).unwrap();
    let one = uploaded(pc.sync());
    assert_eq!(pulled(nx.sync()), one);
    assert!(nx.farm("Farm_1").is_none() && nx.read("Farm_1/SaveGameInfo").is_none());
    assert_eq!(nx.farm("Farm_2").as_deref(), Some("summer 1"));
    // And the other way round.
    nx.play("Farm_3", "fall 1");
    uploaded(nx.sync());
    pulled(pc.sync());
    pc.play("Farm_3", "fall 2");
    uploaded(pc.sync());
    pulled(nx.sync());
    fs::remove_dir_all(nx.saves().join("Farm_3")).unwrap();
    let gone = uploaded(nx.sync());
    assert!(nx.files_of(&gone).iter().all(|f| !f.contains("Farm_3")), "{:?}", nx.files_of(&gone));
    assert_eq!(pulled(pc.sync()), gone);
    assert!(!pc.saves().join("Farm_3/Farm_3").exists() && !pc.saves().join("Farm_3/Farm_3_old").exists());

    // Back to an earlier version, and forth: converted like any other.
    let restored = {
        let ctx = nx.ctx();
        sync::restore(&ctx, &ctx.game(&nx.key).unwrap(), &first).unwrap()
    };
    uploaded(restored);
    assert_eq!(nx.farm("Farm_1").as_deref(), Some("spring 2"));
    assert!(nx.farm("Farm_2").is_none());
    pulled(pc.sync());
    assert_eq!((pc.farm("Farm_1").as_deref(), pc.farm("Farm_2")), (Some("spring 2"), None));
    let back = {
        let ctx = nx.ctx();
        sync::undo(&ctx, &ctx.game(&nx.key).unwrap()).unwrap()
    };
    uploaded(back);
    assert_eq!(nx.farm("Farm_2").as_deref(), Some("summer 1"));
    pulled(pc.sync());

    // Off: Eden goes back to its own line, with what it has, as it keeps it.
    uploaded(nx.turn("pc", false).unwrap());
    assert!(nx.entry().bind.is_empty());
    assert_ne!(nx.line(), pc.line());
    let own = sync::mainline_head(&nx.versions()).unwrap().id;
    assert_eq!(nx.files_of(&own), strings(&[&format!("{NX}/Farm_2/Farm_2"), &format!("{NX}/Farm_2/SaveGameInfo")]));
    nx.play("Farm_2", "summer 2");
    uploaded(nx.sync());
    in_step(pc.sync());
    assert_eq!(pc.farm("Farm_2").as_deref(), Some("summer 1"));
    assert_eq!(nx.switches(), [off("pc")]);
    assert!(!nx.home.join("converted").join(&nx.key).exists(), "nothing is kept for a conversion that is off");

    // On again, from the PC this time: it comes to Eden's line, which went
    // on from what the PC has, so there is nothing to ask.
    pulled(pc.turn("emu:eden", true).unwrap());
    let codec = Codec::Convert { line: "stardew-switch".into(), own: "stardew-pc".into() };
    assert_eq!(pc.entry().bind, vec![Bind { codec, ..Bind::some(NX, PC, "*/*") }]);
    assert_eq!((pc.line(), pc.farm("Farm_2").as_deref()), (nx.line(), Some("summer 2")));
    assert_eq!(fs::read(pc.dir.join("Roaming/StardewValley/startup_preferences")).unwrap(), b"pc settings");
    pc.play("Farm_2", "summer 3");
    let from_pc = uploaded(pc.sync());
    assert_eq!(pc.files_of(&from_pc), strings(&[&format!("{NX}/Farm_2/Farm_2"), &format!("{NX}/Farm_2/SaveGameInfo")]));
    assert_eq!(pulled(nx.sync()), from_pc);
    assert_eq!(nx.farm("Farm_2").as_deref(), Some("summer 3"));
    nx.play("Farm_2", "summer 4");
    uploaded(nx.sync());
    pulled(pc.sync());
    assert_eq!(pc.farm("Farm_2").as_deref(), Some("summer 4"));
    // The PC's copy of the save before is the PC's, and stays.
    assert_eq!(pc.read("Farm_2/Farm_2_old").unwrap(), xml("Farm_2", "summer 2"));
    in_step(pc.sync());
}

/// A Switch only knows its player's line: the PC comes there, whichever way
/// saves were converted.
fn the_pc_comes_to_a_player_of_a_switch(root: &Path) {
    let drive = Drive::default();
    let title = format!("nx-{STARDEW:016x}");
    let ann = Device::new(root, &drive, "Ann's Switch", &title, In::Console);
    ann.play("Farm_1", "winter 1");
    uploaded(ann.sync());
    let pc = Device::new(root, &drive, "PC", "sdv", In::Pc);
    assert!(matches!(pc.sync(), Outcome::NothingToSave));
    assert_eq!(pc.switches(), [not_yet("console:switch")]);

    // The player's saves are there to convert from, on no game's own line.
    let of = format!("{title}~switch-ann");
    {
        let ctx = pc.ctx();
        let there = players::list(&ctx).unwrap();
        let said: Vec<_> = there.iter().map(|p| (p.key.as_str(), p.family.as_str(), p.instead_of.as_deref(), p.format.kind.as_deref())).collect();
        assert_eq!(said, [(of.as_str(), "sdv", Some(title.as_str()), Some("switch"))]);
        assert!(ctx.cloud().unwrap().list_snapshots(&title).unwrap().is_empty());
        assert!(players::def(ctx.cloud().unwrap(), "sdv").unwrap().is_none());
    }
    uploaded(pc.convert_from(&of).unwrap());
    assert_eq!(pc.farm("Farm_1").as_deref(), Some("winter 1"));
    assert_eq!(pc.switches(), [off("console:switch")]);
    in_step(pc.turn("console:switch", true).unwrap());
    assert_eq!(pc.line(), ann.line());
    assert!(pc.line().ends_with("switch-ann"), "{}", pc.line());

    pc.play("Farm_1", "winter 2");
    let from_pc = uploaded(pc.sync());
    assert_eq!(pulled(ann.sync()), from_pc);
    assert_eq!(ann.farm("Farm_1").as_deref(), Some("winter 2"));
    // What the Switch gets is what its game writes, and nothing beside it.
    assert_eq!(pc.files_of(&from_pc), strings(&[&format!("{NX}/Farm_1/Farm_1"), &format!("{NX}/Farm_1/SaveGameInfo")]));
    ann.play("Farm_1", "winter 3");
    uploaded(ann.sync());
    pulled(pc.sync());
    assert_eq!(pc.farm("Farm_1").as_deref(), Some("winter 3"));
    assert_eq!(pc.read("Farm_1/Farm_1_old").unwrap(), xml("Farm_1", "winter 1"));

    // Off from the PC, and the Switch goes on undisturbed.
    uploaded(pc.turn("console:switch", false).unwrap());
    assert_ne!(pc.line(), ann.line());
    in_step(ann.sync());
}

/// Both played on since: the user says which progress to continue, and what
/// the other side has no place for stays.
fn different_progress_is_asked(root: &Path) {
    let drive = Drive::default();
    let pc = Device::new(root, &drive, "PC", "sdv", In::Pc);
    pc.play("Farm_1", "spring 1");
    pc.play("Farm_1", "spring 2");
    uploaded(pc.sync());
    let nx = Device::new(root, &drive, "NX", "sdv-eden", In::Eden);
    uploaded(nx.convert_from("sdv").unwrap());
    nx.play("Farm_1", "spring 9");
    uploaded(nx.sync());
    pc.play("Farm_1", "spring 5");
    uploaded(pc.sync());

    // Nothing is written anywhere before that.
    asked(nx.turn("pc", true).unwrap());
    assert_eq!(nx.status(), Status::Conflict);
    assert_eq!((nx.farm("Farm_1").as_deref(), pc.farm("Farm_1").as_deref()), (Some("spring 9"), Some("spring 5")));
    asked(nx.sync());
    in_step(pc.sync());
    // This device's: the PC gets it, with its own copies as they were.
    uploaded(nx.sync_as(Resolution::UseLocal(None)));
    pulled(pc.sync());
    assert_eq!(pc.farm("Farm_1").as_deref(), Some("spring 9"));
    assert_eq!(pc.read("Farm_1/Farm_1_old").unwrap(), xml("Farm_1", "spring 2"));
    in_step(nx.sync());

    // While the cloud is out of reach progress waits here, converted.
    drive.set_away(true);
    nx.play("Farm_1", "spring 10");
    let waits = nx.sync();
    assert!(matches!(waits, Outcome::Queued { .. }), "{waits:?}");
    drive.set_away(false);
    uploaded_or_same(nx.sync());
    pulled(pc.sync());
    assert_eq!(pc.farm("Farm_1").as_deref(), Some("spring 10"));

    // Played on both again: a conflict like any other. The cloud's, this
    // time; what was here is in the history and can be gone back to.
    pc.play("Farm_1", "spring 11");
    uploaded(pc.sync());
    nx.play("Farm_1", "spring 12");
    asked(nx.sync());
    pulled(nx.sync_as(Resolution::UseCloud(None)));
    assert_eq!(nx.farm("Farm_1").as_deref(), Some("spring 11"));
    nx.activate();
    let before = sync::undoable(&nx.key).expect("undoable").back;
    let ctx = nx.ctx();
    uploaded(sync::restore(&ctx, &ctx.game(&nx.key).unwrap(), &before).unwrap());
    assert_eq!(nx.farm("Farm_1").as_deref(), Some("spring 12"));
}

#[track_caller]
fn uploaded_or_same(outcome: Outcome) {
    assert!(matches!(outcome, Outcome::Uploaded { .. } | Outcome::UpToDate), "{outcome:?}");
}

/// The switch is the game's: another device with the version goes along at
/// its next sync, converting there, and a new one starts there.
fn other_devices_go_along(root: &Path) {
    let drive = Drive::default();
    let pc = Device::new(root, &drive, "PC", "sdv", In::Pc);
    pc.play("Farm_1", "spring 1");
    uploaded(pc.sync());
    let e1 = Device::new(root, &drive, "E1", "sdv-eden", In::Eden);
    uploaded(e1.convert_from("sdv").unwrap());
    let e2 = Device::new(root, &drive, "E2", "sdv-e2", In::Eden);
    pulled(e2.sync());
    assert_eq!((e2.line(), e2.farm("Farm_1").as_deref()), (e1.line(), Some("spring 1")));
    // Converted on E1, as the card says on every device.
    assert_eq!(e2.switches(), [off("pc")]);

    in_step(e1.turn("pc", true).unwrap());
    pc.play("Farm_1", "spring 2");
    uploaded(pc.sync());
    // E2 was as far as E1: it takes what the PC's line has, unasked.
    pulled(e2.later());
    in_step(e2.sync());
    assert_eq!((e2.line(), e2.farm("Farm_1").as_deref()), (pc.line(), Some("spring 2")));
    assert!(e2.entry().bind.iter().all(|b| matches!(b.codec, Codec::Convert { .. })));
    assert_eq!(e2.switches(), [on("pc")]);

    // E3 never had the game: its first sync brings it.
    let e3 = Device::new(root, &drive, "E3", "sdv-e3", In::Eden);
    assert_eq!(e3.switches(), [on("pc")]);
    pulled(e3.sync());
    assert_eq!((e3.line(), e3.farm("Farm_1").as_deref()), (pc.line(), Some("spring 2")));
    e3.play("Farm_1", "spring 3");
    uploaded(e3.sync());
    for d in [&pc, &e1, &e2] {
        pulled(d.sync());
        assert_eq!(d.farm("Farm_1").as_deref(), Some("spring 3"));
    }

    // Off for everyone, from E2.
    uploaded_or_pulled(e2.turn("pc", false).unwrap());
    for d in [&e1, &e3] {
        d.later();
        d.sync();
        assert_eq!(d.line(), e2.line());
        assert!(d.entry().bind.is_empty());
        assert_eq!(d.farm("Farm_1").as_deref(), Some("spring 3"));
    }
    assert_ne!(e1.line(), pc.line());
    in_step(pc.sync());
}

#[track_caller]
fn uploaded_or_pulled(outcome: Outcome) {
    assert!(matches!(outcome, Outcome::Uploaded { .. } | Outcome::Pulled { .. }), "{outcome:?}");
}

/// Saves that can't be converted are left as they are, here and in the
/// cloud, and nothing takes their place.
fn saves_that_cannot_be_converted(root: &Path) {
    let drive = Drive::default();
    let pc = Device::new(root, &drive, "PC", "sdv", In::Pc);
    pc.play("Farm_1", "spring 1");
    uploaded(pc.sync());
    let nx = Device::new(root, &drive, "NX", "sdv-eden", In::Eden);
    uploaded(nx.convert_from("sdv").unwrap());

    // A farm cut off in the middle: not turned on.
    let save = nx.saves().join("Farm_1/Farm_1");
    let whole = fs::read(&save).unwrap();
    let broken = whole[..whole.len() / 2].to_vec();
    fs::write(&save, &broken).unwrap();
    refused(nx.turn("pc", true));
    assert!(nx.entry().bind.is_empty());
    fs::write(&save, &whole).unwrap();
    in_step(nx.turn("pc", true).unwrap());

    // Broken later, whatever the line has by then: nothing is uploaded,
    // nothing written, also not by a conversion by hand.
    pc.play("Farm_1", "spring 2");
    uploaded(pc.sync());
    fs::write(&save, &broken).unwrap();
    let there = pc.versions().len();
    refused(nx.try_sync(Resolution::Auto));
    refused(nx.try_sync(Resolution::UseLocal(None)));
    refused(nx.convert_from("sdv"));
    assert_eq!(fs::read(&save).unwrap(), broken);
    assert_eq!(pc.versions().len(), there);
    // Whole again, as the game writes it next.
    fs::write(&save, &whole).unwrap();
    pulled(nx.sync());
    assert_eq!(nx.farm("Farm_1").as_deref(), Some("spring 2"));

    // What is kept to compare with is gone (a data folder that was cleaned
    // up), and the cloud is away: nothing is made of the saves until both
    // are there again.
    fs::remove_dir_all(nx.home.join("converted")).unwrap();
    drive.set_away(true);
    nx.play("Farm_1", "spring 3");
    let waits = nx.sync();
    assert!(matches!(waits, Outcome::Offline { .. }), "{waits:?}");
    drive.set_away(false);
    uploaded(nx.sync());
    pulled(pc.sync());
    assert_eq!(pc.farm("Farm_1").as_deref(), Some("spring 3"));
}

/// What an older Ludonimbus converted, and a Switch, is only in the history
/// of the line it went to. It counts like any other.
fn conversions_only_the_history_knows(root: &Path) {
    let drive = Drive::default();
    let pc = Device::new(root, &drive, "PC", "sdv", In::Pc);
    pc.play("Farm_1", "spring 1");
    let spring = uploaded(pc.sync());
    let nx = Device::new(root, &drive, "NX", "sdv-eden", In::Eden);
    uploaded(nx.convert_from("sdv").unwrap());
    drive.forget_conversions();
    nx.activate();
    state::update_game(&nx.key, |g| g.by_hand.clear()).unwrap();
    assert_eq!(pc.switches(), [off("emu:eden")]);
    assert_eq!(nx.switches(), [off("pc")]);
    nx.activate();
    assert_eq!(state::game(&nx.key).by_hand, ["pc"], "not looked for again");
    // Turned on, the card says it to everybody.
    assert!(drive.card().converted.is_empty());
    in_step(nx.turn("pc", true).unwrap());
    let card = drive.card();
    assert_eq!(card.converted.len(), 1);
    assert!(card.converted[0].is_between("switch", "pc"));

    // Ann's Switch took the PC's farm, converted by this PC on the way: its
    // upload says so, and that is all there is.
    let drive = Drive::default();
    let pc = Device::new(root, &drive, "PC2", "sdv", In::Pc);
    pc.play("Farm_1", "spring 1");
    let there = uploaded(pc.sync());
    assert_ne!(there, spring);
    let ann = Device::new(root, &drive, "Ann's other Switch", "sdv-ann", In::Console);
    ann.play("Farm_2", "winter 1");
    uploaded(ann.sync());
    assert_eq!(pc.switches(), [not_yet("console:switch")]);
    let card = drive.card();
    let of_pc = card.lines.iter().find(|l| l.format == "pc").unwrap().id.clone();
    let farm = |rel: &str| format!("{NX}/Farm_1/{rel}");
    ann.take(
        &[(farm("Farm_1"), zlib(&xml("Farm_1", "spring 1"), flate2::Compression::default())), (farm("SaveGameInfo"), info_of("Farm_1"))],
        Origin { game: card.id, line: of_pc, snapshot: there, how: "convert:stardew-valley".into(), extra: Default::default() },
    );
    assert_eq!(pc.switches(), [off("console:switch")]);
    // The two are at the same progress.
    in_step(pc.turn("console:switch", true).unwrap());
    assert_eq!(pc.line(), ann.line());
    pc.play("Farm_1", "spring 2");
    uploaded(pc.sync());
    pulled(ann.sync());
    assert_eq!(ann.farm("Farm_1").as_deref(), Some("spring 2"));
}

/// The device went off while a version was written here: what there is of it
/// is told from progress made here, and nothing is lost.
fn a_write_cut_short(root: &Path) {
    let drive = Drive::default();
    let pc = Device::new(root, &drive, "PC", "sdv", In::Pc);
    pc.play("Farm_1", "spring 1");
    pc.play("Farm_2", "fall 1");
    uploaded(pc.sync());
    let nx = Device::new(root, &drive, "NX", "sdv-eden", In::Eden);
    uploaded(nx.convert_from("sdv").unwrap());
    in_step(nx.turn("pc", true).unwrap());

    let (state, note) = (nx.home.join("state.json"), nx.home.join("converted/sdv-eden/line.json"));
    let read = || serde_json::from_slice::<Value>(&fs::read(&note).unwrap()).unwrap();
    let (state_before, before) = (fs::read(&state).unwrap(), read());
    let fall_1 = fs::read(nx.saves().join("Farm_2/Farm_2")).unwrap();
    pc.play("Farm_1", "spring 2");
    pc.play("Farm_2", "fall 2");
    let next = uploaded(pc.sync());
    assert_eq!(pulled(nx.sync()), next);
    let there = pc.versions().len();
    // What is noted before anything is written, and no more.
    let cut = || {
        let mut note_then = before.clone();
        note_then["stamp"] = json!("cut short");
        note_then["coming"] = read()["versions"][0].clone();
        fs::write(&note, note_then.to_string()).unwrap();
        fs::write(&state, &state_before).unwrap();
    };

    // All of it was written: this device is at that version.
    cut();
    in_step(nx.sync());
    assert_eq!((nx.status(), pc.versions().len()), (Status::Synced, there));
    assert!(read().get("coming").is_none());
    nx.play("Farm_1", "spring 3");
    let on_top = uploaded(nx.sync());
    assert_eq!(pulled(pc.sync()), on_top);

    // One farm was, the other wasn't: no progress to upload by itself.
    pc.play("Farm_1", "spring 4");
    pc.play("Farm_2", "fall 4");
    let (state_before, before) = (fs::read(&state).unwrap(), read());
    let next = uploaded(pc.sync());
    assert_eq!(pulled(nx.sync()), next);
    let mut note_then = before;
    note_then["stamp"] = json!("cut short");
    note_then["coming"] = read()["versions"][0].clone();
    fs::write(&note, note_then.to_string()).unwrap();
    fs::write(&state, &state_before).unwrap();
    fs::write(nx.saves().join("Farm_2/Farm_2"), &fall_1).unwrap();
    let there = pc.versions().len();
    asked(nx.sync());
    assert_eq!(pc.versions().len(), there);
    // After playing it is kept beside the history, as in any conflict.
    asked(nx.played());
    assert_eq!(nx.farm("Farm_2").as_deref(), Some("fall 1"));
    in_step(pc.sync());
    assert_eq!(pulled(nx.sync_as(Resolution::UseCloud(None))), next);
    assert_eq!((nx.farm("Farm_1").as_deref(), nx.farm("Farm_2").as_deref()), (Some("spring 4"), Some("fall 4")));
    in_step(nx.sync());
    assert_eq!(pc.farm("Farm_2").as_deref(), Some("fall 4"));
    in_step(pc.sync());
}

/// A save folder that isn't there (deleted, or its drive is out) says
/// nothing about the saves: they come back when the user asks.
fn save_folders_that_are_gone(root: &Path) {
    let drive = Drive::default();
    let pc = Device::new(root, &drive, "PC", "sdv", In::Pc);
    pc.play("Farm_1", "spring 1");
    uploaded(pc.sync());
    let nx = Device::new(root, &drive, "NX", "sdv-eden", In::Eden);
    uploaded(nx.convert_from("sdv").unwrap());
    in_step(nx.turn("pc", true).unwrap());
    nx.play("Farm_1", "spring 2");
    uploaded(nx.sync());
    pulled(pc.sync());

    let there = pc.versions().len();
    fs::remove_dir_all(nx.saves()).unwrap();
    assert_eq!(nx.status(), Status::SavesMissing);
    let left = nx.played();
    assert!(matches!(left, Outcome::Skipped { why: Skip::SavesMissing, .. }), "{left:?}");
    refused(nx.try_sync(Resolution::UseLocal(None)));
    assert_eq!((nx.farm("Farm_1"), pc.versions().len()), (None, there));
    pulled(nx.sync());
    assert_eq!(nx.farm("Farm_1").as_deref(), Some("spring 2"));
    assert_eq!((nx.status(), pc.versions().len()), (Status::Synced, there));

    // The same with the PC on Eden's line.
    pulled_or_same(pc_on_the_other_line(&pc, &nx));
    let there = nx.versions().len();
    fs::remove_dir_all(pc.saves()).unwrap();
    assert_eq!(pc.status(), Status::SavesMissing);
    let left = pc.played();
    assert!(matches!(left, Outcome::Skipped { why: Skip::SavesMissing, .. }), "{left:?}");
    pulled(pc.sync());
    assert_eq!(pc.farm("Farm_1").as_deref(), Some("spring 2"));
    assert_eq!((pc.status(), nx.versions().len()), (Status::Synced, there));

    // A save of one file: what it was called here is known.
    let drive = Drive::default();
    let bin = "mm.n64.us.1.0.bin";
    let emu = Device::new(root, &drive, "Emu", "mm-pj64", In::Project64);
    write(&emu.saves().join("ZELDA MAJORA'S MASK.fla"), &swap32(&flash(1)));
    uploaded(emu.sync());
    let recomp = Device::new(root, &drive, "Recomp", "mm-recomp", In::Recomp);
    write(&recomp.saves().join(bin), &flash(2));
    uploaded(recomp.sync());
    uploaded(recomp.convert_from("mm-pj64").unwrap());
    in_step(recomp.turn("emu:project64", true).unwrap());
    fs::remove_dir_all(recomp.saves()).unwrap();
    assert_eq!(recomp.status(), Status::SavesMissing);
    let left = recomp.played();
    assert!(matches!(left, Outcome::Skipped { why: Skip::SavesMissing, .. }), "{left:?}");
    pulled(recomp.sync());
    assert_eq!(recomp.read(bin).unwrap(), flash(1));
}

/// Eden goes back to its line, and the PC comes there.
fn pc_on_the_other_line(pc: &Device, nx: &Device) -> Outcome {
    uploaded_or_pulled(nx.turn("pc", false).unwrap());
    pc.turn("emu:eden", true).unwrap()
}

#[track_caller]
fn pulled_or_same(outcome: Outcome) {
    assert!(matches!(outcome, Outcome::Pulled { .. } | Outcome::UpToDate), "{outcome:?}");
}

/// 「存档转换」 with versions that sync with another in its format: into one
/// its saves go on to the other; one that is only in the cloud gives the
/// saves of the line it syncs on, and one of those it had before when the
/// user picks that.
fn saves_taken_where_they_are_now(root: &Path) {
    let drive = Drive::default();
    let pc = Device::new(root, &drive, "PC", "sdv", In::Pc);
    pc.play("Farm_1", "spring 1");
    uploaded(pc.sync());
    let nx = Device::new(root, &drive, "NX", "sdv-eden", In::Eden);
    uploaded(nx.convert_from("sdv").unwrap());
    in_step(nx.turn("pc", true).unwrap());
    nx.play("Farm_1", "spring 2");
    uploaded(nx.sync());
    pulled(pc.sync());

    // Ann's saves into Eden, as they are; the PC gets them plain.
    let ann = Device::new(root, &drive, "Ann's Switch", &format!("nx-{STARDEW:016x}"), In::Console);
    ann.play("Farm_5", "winter 1");
    uploaded(ann.sync());
    let key = players::list(&nx.ctx()).unwrap()[0].key.clone();
    uploaded(nx.convert_from(&key).unwrap());
    assert_eq!(nx.farm("Farm_5").as_deref(), Some("winter 1"));
    pulled(pc.sync());
    assert_eq!((pc.farm("Farm_5").as_deref(), pc.farm("Farm_1").as_deref()), (Some("winter 1"), Some("spring 2")));
    in_step(nx.sync());

    // On a PC that has neither: Eden's saves are on the PC's line by now.
    let other = Device::new(root, &drive, "Other", "sdv-other", In::Pc);
    let now = sync::mainline_head(&nx.versions()).unwrap().id;
    let before = {
        let ctx = other.ctx();
        let before = sync::mainline_head(&ctx.cloud().unwrap().list_snapshots("sdv-eden").unwrap()).unwrap().id;
        let newest = transfer::newest(&ctx, "sdv-eden").unwrap().unwrap().id;
        assert!(newest == now && newest != before, "{now} {newest} {before}");
        before
    };
    other.convert_from("sdv-eden").unwrap();
    assert_eq!((other.farm("Farm_1").as_deref(), other.farm("Farm_5").as_deref()), (Some("spring 2"), Some("winter 1")));
    // One of the list of its own saves, from before it was turned on.
    transfer::apply(&other.ctx(), "sdv-eden", &before, "sdv-other", None).unwrap();
    assert_eq!(other.farm("Farm_1").as_deref(), Some("spring 1"));
}

/// 「存档转换」 into a PC on Eden's line. The copies it has of its farms as
/// they were before have no place there, so nothing keeps them first: they
/// aren't replaced. Copies it doesn't have come along.
fn files_that_no_version_keeps(root: &Path) {
    let drive = Drive::default();
    let nx = Device::new(root, &drive, "NX", "sdv-eden", In::Eden);
    nx.play("Farm_1", "spring 1");
    uploaded(nx.sync());
    let pc = Device::new(root, &drive, "PC", "sdv", In::Pc);
    pc.convert_from("sdv-eden").unwrap();
    for day in ["summer 1", "summer 2"] {
        pc.play("Farm_1", day);
        pc.play("Farm_2", day);
    }
    let summer = uploaded(pc.sync());
    asked(pc.turn("emu:eden", true).unwrap());
    uploaded(pc.sync_as(Resolution::UseLocal(None)));

    let other = Device::new(root, &drive, "Other", "sdv-other", In::Pc);
    pulled(other.sync());
    assert_eq!(other.line(), nx.line());
    other.play("Farm_1", "fall 1");
    other.play("Farm_1", "fall 2");
    fs::remove_dir_all(other.saves().join("Farm_2")).unwrap();
    uploaded(other.sync());
    assert_eq!(other.convert("sdv", &summer), [(format!("{PC}/Farm_1/Farm_1_old"), LeftWhy::Unkept)]);
    let old = |farm: &str| String::from_utf8(other.read(&format!("{farm}/{farm}_old")).unwrap()).unwrap();
    assert_eq!((other.farm("Farm_1").as_deref(), other.farm("Farm_2").as_deref()), (Some("summer 2"), Some("summer 2")));
    assert!(old("Farm_1").contains("<day>fall 1</day>"), "in no version, so it stays");
    assert!(old("Farm_2").contains("<day>summer 1</day>"), "none was here");
    in_step(other.sync());
}

/// The same for an emulator's Controller Pak on the recompilation's line.
fn a_pak_that_no_version_keeps(root: &Path) {
    let drive = Drive::default();
    let (bin, fla, pak) = ("mm.n64.us.1.0.bin", "ZELDA MAJORA'S MASK.fla", "ZELDA MAJORA'S MASK.mpk");
    let emu = Device::new(root, &drive, "Emu", "mm-pj64", In::Project64);
    write(&emu.saves().join(fla), &swap32(&flash(1)));
    write(&emu.saves().join(pak), &[1; 0x8000]);
    let with_pak = uploaded(emu.sync());
    let pc = Device::new(root, &drive, "PC", "mm-recomp", In::Recomp);
    write(&pc.saves().join(bin), &flash(2));
    uploaded(pc.sync());
    uploaded(emu.convert_from("mm-recomp").unwrap());
    in_step(emu.turn("recomp:zelda64recomp", true).unwrap());

    let other = Device::new(root, &drive, "Other", "mm-other", In::Project64);
    write(&other.saves().join(fla), &swap32(&flash(3)));
    write(&other.saves().join(pak), &[3; 0x8000]);
    asked(other.sync());
    uploaded(other.sync_as(Resolution::UseLocal(None)));
    assert_eq!(other.line(), pc.line());
    assert_eq!(other.convert("mm-pj64", &with_pak), [(format!("install/Save/{pak}"), LeftWhy::Unkept)]);
    assert_eq!(other.read(fla).unwrap(), swap32(&flash(1)));
    assert_eq!(other.read(pak).unwrap(), vec![3; 0x8000], "in no version, so it stays");
    pulled(pc.sync());
    assert_eq!(pc.read(bin).unwrap(), flash(1));
}

/// The Switch's card became part of an older one, whose folder Ludonimbus up
/// to 1.1.1 puts the packs into. The PC doesn't know of that folder yet, and
/// finds the version it has to compare its saves with all the same (#413).
fn a_card_that_joined_an_older_one(root: &Path) {
    let drive = Drive::default();
    let ann = Device::new(root, &drive, "Ann's Switch", &format!("nx-{STARDEW:016x}"), In::Console);
    ann.play("Farm_1", "winter 1");
    let id = uploaded(ann.sync());
    let pc = Device::new(root, &drive, "PC", "sdv", In::Pc);
    uploaded(pc.convert_from(&format!("nx-{STARDEW:016x}~switch-ann")).unwrap());
    in_step(pc.turn("console:switch", true).unwrap());

    let mut card = drive.card();
    let (from, to) = (v2::pack_path(&card.folders[0], &id), v2::pack_path("stardew-first", &id));
    card.folders.insert(0, "stardew-first".into());
    card.rev += 1;
    drive.inner.write(&v2::game_record_path(&card.id), &serde_json::to_vec(&card).unwrap()).unwrap();
    drive.inner.put(&to, &drive.inner.peek(&from).unwrap());
    drive.inner.remove(&from).unwrap();

    // The Switch compresses its saves in another way than Ludonimbus: only
    // the version itself shows that the PC has the same progress.
    let forgets = || {
        pc.activate();
        fs::remove_dir_all(pc.home.join("converted")).unwrap();
        state::update_game("sdv", |g| g.line.as_mut().unwrap().folders.retain(|f| f != "stardew-first")).unwrap();
    };
    forgets();
    in_step(pc.sync());

    // While nobody understands the card nobody can say where the version is.
    // It isn't noted as one there is nothing of.
    forgets();
    let card = v2::game_record_path(&card.id);
    let whole = drive.inner.peek(&card).unwrap();
    drive.inner.put(&card, b"{");
    assert!(refused(pc.try_sync(Resolution::Auto)).contains(&id));
    drive.inner.put(&card, &whole);
    in_step(pc.sync());

    // Before the first sync on the line that is one less to compare with:
    // the user is asked, and once the card is back there is nothing to ask.
    forgets();
    state::update_game("sdv", |g| g.last_synced_id = None).unwrap();
    drive.inner.put(&card, b"{");
    asked(pc.sync());
    drive.inner.put(&card, &whole);
    in_step(pc.sync());
}

const FLASH: usize = 0x20000;

fn swap32(data: &[u8]) -> Vec<u8> {
    data.chunks(4).flat_map(|w| w.iter().rev().copied()).collect()
}

/// The cartridge's memory with some progress at the start.
fn flash(seed: u8) -> Vec<u8> {
    let mut f = vec![0xFF; FLASH];
    for (i, b) in f.iter_mut().take(0x1000).enumerate() {
        *b = (i as u8).wrapping_mul(13).wrapping_add(seed);
    }
    f
}

/// One file by another name, its bytes in another order, and a Controller
/// Pak the recompilation has no place for.
fn majoras_mask(root: &Path) {
    let drive = Drive::default();
    let (bin, fla, pak) = ("mm.n64.us.1.0.bin", "ZELDA MAJORA'S MASK.fla", "ZELDA MAJORA'S MASK.mpk");
    let emu = Device::new(root, &drive, "Emu", "mm-pj64", In::Project64);
    write(&emu.saves().join(fla), &swap32(&flash(1)));
    write(&emu.saves().join(pak), &[7; 0x8000]);
    write(&emu.saves().join("SUPER MARIO 64.eep"), &[1; 0x200]);
    uploaded(emu.sync());
    let pc = Device::new(root, &drive, "PC", "mm-recomp", In::Recomp);
    // Never started: a converted save takes the name of its own, so the user
    // is told to make one first.
    let why = refused(pc.convert_from("mm-pj64"));
    assert!(why.contains("has no save yet: start this version once and save"), "{why}");
    assert_eq!(fs::read_dir(pc.saves()).unwrap().count(), 0);
    write(&pc.saves().join(bin), &flash(2));
    uploaded(pc.sync());
    assert_eq!(pc.switches(), [not_yet("emu:project64")]);

    // By hand, then on: the recompilation comes to the emulator's line.
    uploaded(pc.convert_from("mm-pj64").unwrap());
    assert_eq!(pc.read(bin).unwrap(), flash(1));
    in_step(pc.turn("emu:project64", true).unwrap());
    assert_eq!(pc.line(), emu.line());
    assert_eq!(pc.switches(), [on("emu:project64")]);

    write(&pc.saves().join(bin), &flash(3));
    let from_pc = uploaded(pc.sync());
    assert_eq!(pc.files_of(&from_pc), emu.files_of(&from_pc));
    assert_eq!(pulled(emu.sync()), from_pc);
    assert_eq!(emu.read(fla).unwrap(), swap32(&flash(3)));
    assert_eq!(emu.read(pak).unwrap(), vec![7; 0x8000], "the Controller Pak stays with it");
    assert_eq!(emu.read("SUPER MARIO 64.eep").unwrap(), vec![1; 0x200]);
    write(&emu.saves().join(fla), &swap32(&flash(4)));
    uploaded(emu.sync());
    pulled(pc.sync());
    assert_eq!(pc.read(bin).unwrap(), flash(4));
    assert_eq!(fs::read_dir(pc.saves()).unwrap().count(), 1, "one save, by its own name");
    in_step(pc.sync());
    // Only the Pak changed: no other progress here, and nothing to upload.
    write(&emu.saves().join(pak), &[8; 0x8000]);
    let paks = uploaded(emu.sync());
    assert_eq!(pulled(pc.sync()), paks);
    assert_eq!(pc.read(bin).unwrap(), flash(4));
    in_step(pc.sync());
    // The save was deleted there and the Pak is still there: nothing the
    // recompilation could take, so its save stays, and can go back.
    fs::remove_file(emu.saves().join(fla)).unwrap();
    uploaded(emu.sync());
    for choice in [Resolution::Auto, Resolution::UseCloud(None)] {
        let why = refused(pc.try_sync(choice));
        assert!(why.contains("only a Controller Pak"), "{why}");
        assert_eq!(pc.read(bin).unwrap(), flash(4));
    }
    let back = uploaded(pc.sync_as(Resolution::UseLocal(None)));
    assert_eq!(pulled(emu.sync()), back);
    assert_eq!(emu.read(fla).unwrap(), swap32(&flash(4)));
    assert_eq!(emu.read(pak).unwrap(), vec![8; 0x8000]);

    // The other way round: the emulator on the recompilation's line.
    uploaded(pc.turn("emu:project64", false).unwrap());
    in_step(emu.turn("recomp:zelda64recomp", true).unwrap());
    assert_eq!(emu.line(), pc.line());
    write(&emu.saves().join(fla), &swap32(&flash(5)));
    let from_emu = uploaded(emu.sync());
    assert_eq!(emu.files_of(&from_emu), strings(&[&format!("data/Zelda64Recompiled/saves/{bin}")]));
    assert_eq!(pulled(pc.sync()), from_emu);
    assert_eq!(pc.read(bin).unwrap(), flash(5));
    write(&pc.saves().join(bin), &flash(6));
    uploaded(pc.sync());
    pulled(emu.sync());
    assert_eq!(emu.read(fla).unwrap(), swap32(&flash(6)));
    assert_eq!(emu.read(pak).unwrap(), vec![8; 0x8000], "the Controller Pak stays");

    // A recompilation that was never started has no save to say what the
    // file is called.
    let new = Device::new(root, &drive, "New", "mm-new", In::Recomp);
    pulled(new.sync());
    assert_eq!(new.read(bin).unwrap(), flash(6), "its own line says it");
}

/// A save shared by a version that converts is the one its game writes, and
/// one shared by such a version goes the way its own saves do.
fn shared_saves(root: &Path) {
    let drive = Drive::default();
    let pc = Device::new(root, &drive, "PC", "sdv", In::Pc);
    pc.play("Farm_1", "spring 1");
    uploaded(pc.sync());
    let nx = Device::new(root, &drive, "NX", "sdv-eden", In::Eden);
    uploaded(nx.convert_from("sdv").unwrap());
    in_step(nx.turn("pc", true).unwrap());
    nx.play("Farm_1", "spring 2");
    let day2 = uploaded(nx.sync());

    // Out of Eden: the Switch's files, compressed.
    let file = root.join("farm.zip");
    let ctx = nx.ctx();
    let shared = share::export(&ctx, &ctx.game(&nx.key).unwrap(), &day2, &file).unwrap();
    let paths: Vec<&str> = shared.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, [format!("{NX}/Farm_1/Farm_1"), format!("{NX}/Farm_1/SaveGameInfo")]);
    assert_eq!(shared.platform, "emu:eden");
    let mut zip = zip::ZipArchive::new(fs::File::open(&file).unwrap()).unwrap();
    let mut data = Vec::new();
    zip.by_name(&format!("files/{NX}/Farm_1/Farm_1")).unwrap().read_to_end(&mut data).unwrap();
    assert_eq!(unzlib(&data), xml("Farm_1", "spring 2"));

    // A friend with the Switch version alone takes it as it is.
    let theirs = Drive::default();
    let friend = Device::new(root, &theirs, "Friend", "sdv-friend", In::Eden);
    friend.play("Farm_5", "fall 1");
    uploaded(friend.sync());
    let ctx = friend.ctx();
    let got = share::import(&ctx, &ctx.game(&friend.key).unwrap(), &file).unwrap();
    assert_eq!(friend.files_of(&got.id), strings(&paths));

    // One from a friend, into a version that converts: as the line holds it,
    // beside the history, and current only when the user says so.
    friend.play("Farm_5", "fall 2");
    let fall = uploaded(friend.sync());
    let from_friend = root.join("friend.zip");
    let ctx = friend.ctx();
    share::export(&ctx, &ctx.game(&friend.key).unwrap(), &fall, &from_friend).unwrap();
    let ctx = nx.ctx();
    let got = share::import(&ctx, &ctx.game(&nx.key).unwrap(), &from_friend).unwrap();
    assert_eq!(nx.files_of(&got.id), strings(&[&format!("{PC}/Farm_5/Farm_5"), &format!("{PC}/Farm_5/SaveGameInfo")]));
    assert_eq!(nx.farm("Farm_1").as_deref(), Some("spring 2"));
    let ctx = nx.ctx();
    uploaded(sync::restore(&ctx, &ctx.game(&nx.key).unwrap(), &got.id).unwrap());
    assert_eq!((nx.farm("Farm_5").as_deref(), nx.farm("Farm_1")), (Some("fall 2"), None));
    pulled(pc.sync());
    assert_eq!(pc.farm("Farm_5").as_deref(), Some("fall 2"));

    // And one the PC shared: the line's own files, taken as they are.
    let ctx = pc.ctx();
    let now = sync::mainline_head(&pc.versions()).unwrap().id;
    let from_pc = root.join("pc.zip");
    share::export(&ctx, &ctx.game(&pc.key).unwrap(), &now, &from_pc).unwrap();
    let ctx = nx.ctx();
    let got = share::import(&ctx, &ctx.game(&nx.key).unwrap(), &from_pc).unwrap();
    assert!(nx.files_of(&got.id).iter().all(|f| f.starts_with(PC)), "{:?}", nx.files_of(&got.id));
}
