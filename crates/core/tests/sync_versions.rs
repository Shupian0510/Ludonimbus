//! Which versions of a game sync with each other ([`versions`]): what is on
//! without asking, turning a version on and off, and the other devices
//! going along. One Switch game in Eden, in Ryujinx and on a Switch, and
//! one PC game of two stores, one of them with Steam Cloud.
//! Every device has its own data folder and save folders in a temporary
//! folder; the cloud is in memory. One test, because the data directory is
//! chosen through an environment variable.

mod unreadable;

use anyhow::Result;
use ludonimbus_core::cloud::library::{self, LibraryCache};
use ludonimbus_core::cloud::memory::Memory;
use ludonimbus_core::cloud::store::{Entry, Store};
use ludonimbus_core::cloud::v2::GameRecord;
use ludonimbus_core::cloud::Cloud;
use ludonimbus_core::config::{self, AppConfig, CloudConfig, GameEntry, StoreLink, StoreMode};
use ludonimbus_core::played::Sitting;
use ludonimbus_core::snapshot::Trigger;
use ludonimbus_core::state;
use ludonimbus_core::switch::{self, SaveKind};
use ludonimbus_core::sync::{self, Ctx, LineChoice, Outcome, Resolution, Skip, Status};
use ludonimbus_core::versions::{self, Block, SyncRow, With};
use ludonimbus_core::{games, paths, pause};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use unreadable::Unreadable;

const TITLE: u64 = 0x0100_0000_00CD_E000;
const NX: &str = "nxsave-0100000000cde000";
/// The Eden profile's UUID bytes 01..10.
const EDEN_USER: [u8; 16] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];

type Meanwhile = Box<dyn FnOnce() + Send>;

/// A store in memory that writes down every request, and lets something
/// happen once, at the first one that starts with a given text.
#[derive(Clone, Default)]
struct Logged {
    inner: Arc<Memory>,
    log: Arc<Mutex<Vec<String>>>,
    meanwhile: Arc<Mutex<Option<(String, Meanwhile)>>>,
}

impl Logged {
    fn note(&self, what: &str, path: &str) {
        let request = format!("{what} {path}");
        let now = {
            let mut next = self.meanwhile.lock().unwrap();
            let due = next.as_ref().is_some_and(|(at, _)| request.starts_with(at.as_str()));
            due.then(|| next.take()).flatten()
        };
        self.log.lock().unwrap().push(request);
        if let Some((_, happens)) = now {
            happens();
        }
    }

    fn meanwhile(&self, at: &str, happens: impl FnOnce() + Send + 'static) {
        *self.meanwhile.lock().unwrap() = Some((at.to_string(), Box::new(happens)));
    }

    /// The requests since the last call.
    fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.log.lock().unwrap())
    }

    fn records(&self) -> Vec<GameRecord> {
        library::load(self.inner.as_ref(), &mut LibraryCache::default()).unwrap().records
    }

    /// The lines of the one card there is.
    fn card(&self) -> GameRecord {
        let records = self.records();
        let cards: Vec<&GameRecord> = library::live(&records).collect();
        assert_eq!(cards.len(), 1, "{cards:?}");
        cards[0].clone()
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
        self.note("list", dir);
        self.inner.list(dir)
    }
    fn read(&self, path: &str) -> Result<Option<Vec<u8>>> {
        self.note("read", path);
        self.inner.read(path)
    }
    fn download(&self, path: &str, dest: &Path) -> Result<()> {
        self.note("download", path);
        self.inner.download(path, dest)
    }
    fn write(&self, path: &str, data: &[u8]) -> Result<()> {
        self.note("write", path);
        self.inner.write(path, data)
    }
    fn upload(&self, path: &str, src: &Path) -> Result<()> {
        self.note("upload", path);
        self.inner.upload(path, src)
    }
    fn remove(&self, path: &str) -> Result<()> {
        self.note("remove", path);
        self.inner.remove(path)
    }
    fn cache_scope(&self) -> Option<String> {
        Some("sync-versions-test".to_string())
    }
}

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

/// A portable Ryujinx whose default profile has the game as save 1.
fn ryujinx(dir: &Path) -> PathBuf {
    let exe = dir.join("Ryujinx.exe");
    write(&exe, b"exe");
    let emu = dir.join("portable");
    let mut idx = b"IMKV\0\0\0\0\x01\0\0\0IMEN\x40\0\0\0\x40\0\0\0".to_vec();
    let mut key = [0u8; 0x40];
    key[0..8].copy_from_slice(&TITLE.to_le_bytes());
    key[8..16].copy_from_slice(&1u64.to_le_bytes());
    key[0x20] = 1;
    let mut val = [0u8; 0x40];
    val[0..8].copy_from_slice(&1u64.to_le_bytes());
    val[0x18] = 1;
    idx.extend_from_slice(&key);
    idx.extend_from_slice(&val);
    for d in ["0", "1"] {
        write(&emu.join(format!("bis/system/save/8000000000000000/{d}/imkvdb.arc")), &idx);
        write(&emu.join(format!("bis/system/save/8000000000000000/{d}/lastPublishedId")), &1u64.to_le_bytes());
    }
    write(&emu.join("bis/user/save/0000000000000001/ExtraData0"), &[0u8; 0x200]);
    fs::create_dir_all(emu.join("bis/user/save/0000000000000001/0")).unwrap();
    write(&emu.join("system/Profiles.json"), br#"{"profiles":[],"last_opened":"00000000000000010000000000000000"}"#);
    exe
}

/// What a device has the game in.
#[derive(Clone, Copy, PartialEq)]
enum In {
    Eden,
    Ryujinx,
    /// The Switch itself, whose player's saves are on the line `switch-ann`.
    Console,
    /// The PC game of a store, installed where that store installs.
    Steam,
    Epic,
}

/// A device with the game in one program.
struct Device {
    home: PathBuf,
    dir: PathBuf,
    key: String,
    what: In,
    store: Logged,
}

impl Device {
    fn new(root: &Path, store: &Logged, name: &str, key: &str, what: In) -> Device {
        let dev = Device { home: root.join(format!("home-{name}")), dir: root.join(format!("dev-{name}")), key: key.to_string(), what, store: store.clone() };
        fs::create_dir_all(&dev.home).unwrap();
        fs::create_dir_all(&dev.dir).unwrap();
        dev.activate();
        let saves = vec![format!("{{nxsave-{TITLE:016x}}}/**"), format!("{{nxdevice-{TITLE:016x}}}/**")];
        let name_of = |s: &str| s.to_string();
        let entry = match what {
            In::Eden => {
                GameEntry { name: name_of("Sky Islands"), adapter: Some("eden".into()), exe: Some(eden(&dev.dir.join("emu"))), saves, ..Default::default() }
            }
            In::Ryujinx => GameEntry {
                name: name_of("Sky Islands"),
                adapter: Some("ryujinx".into()),
                exe: Some(ryujinx(&dev.dir.join("emu"))),
                saves,
                ..Default::default()
            },
            In::Console => GameEntry {
                name: name_of("Sky Islands"),
                saves: saves[..1].to_vec(),
                roots: BTreeMap::from([(NX.to_string(), dev.saves().to_string_lossy().into_owned())]),
                line: Some("switch-ann".into()),
                ..Default::default()
            },
            In::Steam | In::Epic => {
                let place = if what == In::Steam { "steamapps/common/Tale" } else { "Epic Games/Tale" };
                let dir = dev.dir.join(place);
                write(&dir.join("tale.exe"), b"exe");
                GameEntry {
                    name: name_of("Tale"),
                    game: Some("tale".into()),
                    exe: Some(dir.join("tale.exe")),
                    saves: vec!["{data}/Tale/**".into()],
                    roots: BTreeMap::from([("data".to_string(), dev.dir.join("data").to_string_lossy().into_owned())]),
                    ..Default::default()
                }
            }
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

    fn change(&self, f: impl Fn(&mut AppConfig)) {
        self.activate();
        config::update(|c| {
            f(c);
            Ok(())
        })
        .unwrap();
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

    fn saves(&self) -> PathBuf {
        match self.what {
            In::Eden => switch::yuzu_save(&self.dir.join("emu").join("user"), SaveKind::Account, TITLE).unwrap(),
            In::Ryujinx => self.dir.join("emu/portable/bis/user/save/0000000000000001/0"),
            In::Console => self.dir.join("save"),
            In::Steam | In::Epic => self.dir.join("data/Tale"),
        }
    }

    fn play(&self, text: &str) {
        self.activate();
        write(&self.saves().join("save.bin"), text.as_bytes());
    }

    fn read(&self) -> String {
        self.activate();
        fs::read_to_string(self.saves().join("save.bin")).unwrap_or_default()
    }

    fn sync_as(&self, resolution: Resolution, trigger: Trigger) -> Outcome {
        let ctx = self.ctx();
        sync::sync(&ctx, &ctx.game(&self.key).unwrap(), resolution, trigger).unwrap()
    }

    fn sync(&self) -> Outcome {
        self.sync_as(Resolution::Auto, Trigger::SyncNow)
    }

    fn launch(&self) -> Outcome {
        self.sync_as(Resolution::Auto, Trigger::PreLaunch)
    }

    /// Its turn in 「全部同步」.
    fn upload(&self) -> Outcome {
        let ctx = self.ctx();
        sync::upload(&ctx, &ctx.game(&self.key).unwrap()).unwrap()
    }

    /// The background reads the cards, as it does every quarter of an hour,
    /// and the game syncs.
    fn later(&self) -> Outcome {
        self.learn();
        self.sync()
    }

    fn learn(&self) {
        let ctx = self.ctx();
        versions::learn(&ctx.cfg, ctx.cloud().unwrap()).unwrap();
    }

    fn status(&self) -> Status {
        let ctx = self.ctx();
        sync::check(&ctx, &ctx.game(&self.key).unwrap()).status
    }

    fn row(&self) -> SyncRow {
        let ctx = self.ctx();
        versions::row(&ctx, &ctx.game(&self.key).unwrap()).unwrap()
    }

    /// The other versions, with whether each is on and the devices it has.
    fn switches(&self) -> Vec<(String, bool, Vec<String>)> {
        self.row().versions.into_iter().map(|v| (v.platform, v.on, v.devices.into_iter().map(|d| d.name).collect())).collect()
    }

    fn turn(&self, platform: &str, on: bool) -> Result<Outcome> {
        let ctx = self.ctx();
        let game = ctx.game(&self.key).unwrap();
        let row = versions::row(&ctx, &game).unwrap();
        let v = row.versions.iter().find(|v| v.platform == platform).unwrap_or_else(|| panic!("no {platform} in {row:?}"));
        versions::turn(&ctx, &game, &v.id, on)
    }

    /// The folder of the line the game follows.
    fn line(&self) -> String {
        self.activate();
        state::game(&self.key).line.map(|l| l.dir().to_string()).unwrap_or_default()
    }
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

fn on(platform: &str, devices: &[&str]) -> (String, bool, Vec<String>) {
    (platform.to_string(), true, devices.iter().map(|d| d.to_string()).collect())
}

fn off(platform: &str, devices: &[&str]) -> (String, bool, Vec<String>) {
    (platform.to_string(), false, devices.iter().map(|d| d.to_string()).collect())
}

#[test]
fn versions_sync_with_each_other() {
    let tmp = tempfile::tempdir().unwrap();
    emulators(&tmp.path().join("1"));
    a_player_of_a_switch(&tmp.path().join("2"));
    two_lines_and_the_setting(&tmp.path().join("3"));
    before_the_first_sync(&tmp.path().join("4"));
    stores(&tmp.path().join("5"));
    beside_steam_cloud(&tmp.path().join("6"));
    slept_beside_another_version(&tmp.path().join("6b"));
    one_name_for_two_versions(&tmp.path().join("7"));
    held_back_on_the_way(&tmp.path().join("8"));
    played_on_the_way(&tmp.path().join("9"));
    not_joined_while_a_version_waits(&tmp.path().join("10"));
    off_before_the_answer(&tmp.path().join("11"));
    chosen_there_since(&tmp.path().join("12"));
    off_for_the_first_time(&tmp.path().join("13"));
}

/// One title in two emulators: on by default, off and on again for every
/// device, and nothing asked twice.
fn emulators(root: &Path) {
    let store = Logged::default();
    let e1 = Device::new(root, &store, "E1", "sky", In::Eden);
    e1.play("day 1");
    uploaded(e1.sync());

    // Ryujinx on another PC, nothing played yet: it has the progress before
    // it starts, without a question and without a record of its own.
    let r1 = Device::new(root, &store, "R1", "sky-2", In::Ryujinx);
    pulled(r1.launch());
    assert_eq!(r1.read(), "day 1");
    assert!(!r1.entry().bind.is_empty());
    assert_eq!(store.records().len(), 1);
    r1.play("day 2");
    uploaded(r1.sync());
    pulled(e1.sync());
    assert_eq!(e1.read(), "day 2");

    // The next Ryujinx finds the folders on the line: the records are read
    // once, and nothing is written before the game starts.
    let r2 = Device::new(root, &store, "R2", "sky-3", In::Ryujinx);
    store.take();
    pulled(r2.launch());
    let requests = store.take();
    assert_eq!(requests.iter().filter(|r| *r == "list library").count(), 1, "{requests:?}");
    assert!(requests.iter().all(|r| !r.starts_with("write ")), "{requests:?}");
    r2.sync();

    // The row: the other emulator with its devices, on. The same version on
    // another device isn't a switch.
    assert_eq!(e1.switches(), [on("emu:ryujinx", &["R1", "R2"])]);
    assert_eq!((e1.row().with, e1.row().devices.len()), (With::Everyone, 0));
    assert_eq!(r1.switches(), [on("emu:eden", &["E1"])]);
    assert_eq!(r1.row().devices.iter().map(|d| (d.name.as_str(), d.on)).collect::<Vec<_>>(), [("R2", true)]);

    // Off, from Eden: Ryujinx goes back to a line of its own, on both PCs,
    // and continues there with what it has. The second has nothing to ask.
    in_step(e1.turn("emu:ryujinx", false).unwrap());
    assert_eq!(e1.switches(), [off("emu:ryujinx", &["R1", "R2"])]);
    assert_eq!(r1.switches(), [off("emu:eden", &["E1"])], "shown as set before it went there");
    uploaded(r1.later());
    assert!(r1.entry().bind.is_empty());
    in_step(r2.later());
    assert_eq!(r1.line(), r2.line());
    assert_ne!(r1.line(), e1.line());
    e1.play("eden 3");
    uploaded(e1.sync());
    in_step(r1.sync());
    r1.play("ryujinx 3");
    uploaded(r1.sync());
    in_step(e1.sync());
    pulled(r2.sync());
    // A new device with that version: where the version is.
    let r3 = Device::new(root, &store, "R3", "sky-4", In::Ryujinx);
    pulled(r3.launch());
    assert_eq!(r3.read(), "ryujinx 3");
    assert!(r3.entry().bind.is_empty());

    // Both went on. R2 played on as well, R3 has the last save.
    r2.play("ryujinx 4, not uploaded");
    // On again, from Ryujinx: the two differ, so it is asked, once, here.
    asked(r1.turn("emu:eden", true).unwrap());
    assert_eq!(r1.read(), "ryujinx 3");
    assert_eq!(r1.switches(), [on("emu:eden", &["E1"])]);
    pulled(r1.sync_as(Resolution::UseCloud(None), Trigger::SyncNow));
    assert_eq!(r1.read(), "eden 3");
    // R3 was no further: it takes what the line has, without a question.
    pulled(r3.later());
    assert_eq!(r3.read(), "eden 3");
    assert_eq!(r3.line(), e1.line());
    // R2 was: its save goes to the line it leaves, and it is asked.
    asked(r2.later());
    assert_eq!(r2.read(), "ryujinx 4, not uploaded");
    assert_eq!(r2.line(), e1.line());
    uploaded(r2.sync_as(Resolution::UseLocal(None), Trigger::SyncNow));
    pulled(e1.sync());
    pulled(r1.sync());

    // Off again: its own line has moved on (R2 uploaded there), so that one
    // is asked about.
    r1.play("ryujinx 5");
    uploaded(r1.sync());
    let out = r1.turn("emu:eden", false).unwrap();
    assert!(matches!(out, Outcome::Conflict { .. }), "{out:?}");
    uploaded(r1.sync_as(Resolution::UseLocal(None), Trigger::SyncNow));

    // On again: it comes to that line anew, and its save isn't the newest there, so
    // it is asked. Off with nobody else on its own line in between: it goes on there
    // from what it has, and nothing is asked.
    pulled(e1.sync());
    e1.play("eden 6");
    uploaded(e1.sync());
    asked(r1.turn("emu:eden", true).unwrap());
    assert_eq!(r1.read(), "ryujinx 5");
    pulled(r1.sync_as(Resolution::UseCloud(None), Trigger::SyncNow));
    assert_eq!(r1.read(), "eden 6");
    r1.play("ryujinx 7");
    uploaded(r1.sync());
    uploaded(r1.turn("emu:eden", false).unwrap());

    // A device that keeps the game to itself doesn't follow.
    uploaded_or_same({
        let ctx = r3.ctx();
        sync::use_line(&ctx, &ctx.game("sky-4").unwrap(), LineChoice::Independent { name: None }).unwrap()
    });
    let (row, alone) = (r3.row(), r3.line());
    assert_eq!(row.with, With::Nobody);
    assert!(row.devices.iter().all(|d| d.on), "those it would sync with: {row:?}");
    assert!(r3.turn("emu:eden", true).is_err(), "its own switch comes first");
    in_step(r3.later());
    assert_eq!(r3.line(), alone);
    let kept = r1.row().devices.into_iter().find(|d| d.name == "R3").unwrap();
    assert!(!kept.on, "{kept:?}");
    // R2 syncs with R3 only, on the line that one keeps to itself.
    let ctx = r2.ctx();
    sync::use_line(&ctx, &ctx.game("sky-3").unwrap(), LineChoice::Follow { line: kept.line.unwrap() }).unwrap();
    let row = r2.row();
    assert_eq!(row.with, With::Few);
    assert_eq!(row.devices.iter().map(|d| (d.name.as_str(), d.on)).collect::<Vec<_>>(), [("R1", false), ("R3", true)]);
    assert!(row.versions.iter().all(|v| !v.on), "{row:?}");
    assert!(!row.followed);
    assert_eq!(r2.line(), alone);
    // R3 says so too, and that R2 is the one that can leave.
    let row = r3.row();
    assert_eq!((row.with, row.followed), (With::Few, true));
    assert_eq!(row.devices.iter().map(|d| (d.name.as_str(), d.on)).collect::<Vec<_>>(), [("R1", false), ("R2", true)]);
    // With the others again: where its version is.
    let ctx = r3.ctx();
    let out = sync::use_line(&ctx, &ctx.game("sky-4").unwrap(), LineChoice::Shared).unwrap();
    assert!(matches!(out, Outcome::Conflict { .. } | Outcome::Pulled { .. }), "{out:?}");
    assert_eq!(r3.line(), r1.line());
    assert!(r3.entry().bind.is_empty());
    // Which leaves R2 alone on that line.
    let row = r2.row();
    assert_eq!((row.with, row.followed), (With::Nobody, false));
    assert!(row.devices.iter().all(|d| d.on), "{row:?}");
}

#[track_caller]
fn uploaded_or_same(outcome: Outcome) {
    assert!(matches!(outcome, Outcome::Uploaded { .. } | Outcome::UpToDate), "{outcome:?}");
}

/// The saves of a player of a Switch stay on that player's line; the
/// emulators come to it.
fn a_player_of_a_switch(root: &Path) {
    let store = Logged::default();
    let ann = Device::new(root, &store, "Ann's Switch", "sky", In::Console);
    ann.play("switch 1");
    uploaded(ann.sync());
    assert_eq!(ann.line(), "games/sky/saves/switch-ann");

    // Eden on a PC: on by default.
    let e1 = Device::new(root, &store, "E1", "sky-eden", In::Eden);
    pulled(e1.launch());
    assert_eq!(e1.read(), "switch 1");
    assert_eq!(e1.line(), ann.line());
    assert_eq!(e1.entry().line.as_deref(), Some("switch-ann"));
    e1.play("eden 2");
    uploaded(e1.sync());
    pulled(ann.sync());
    assert_eq!(e1.switches(), [on("console:switch", &["Ann's Switch"])]);

    // Off: Eden's own line. On again from there.
    uploaded(e1.turn("console:switch", false).unwrap());
    assert_ne!(e1.line(), ann.line());
    ann.play("switch 3");
    uploaded(ann.sync());
    in_step(e1.sync());
    e1.play("eden 3");
    uploaded(e1.sync());
    asked(e1.turn("console:switch", true).unwrap());
    pulled(e1.sync_as(Resolution::UseCloud(None), Trigger::SyncNow));
    assert_eq!(e1.read(), "switch 3");
    assert_eq!(e1.line(), ann.line());

    // Ryujinx kept apart since before: turned on from Eden, which stays with
    // the Switch, Ryujinx comes there.
    let r1 = Device::new(root, &store, "R1", "sky-ryujinx", In::Ryujinx);
    r1.change(|c| c.cross_sync = false);
    nothing(r1.launch());
    r1.play("ryujinx 1");
    uploaded(r1.sync());
    assert_eq!(e1.switches(), [on("console:switch", &["Ann's Switch"]), off("emu:ryujinx", &["R1"])]);
    in_step(e1.turn("emu:ryujinx", true).unwrap());
    assert_eq!(e1.line(), ann.line());
    asked(r1.later());
    assert_eq!(r1.read(), "ryujinx 1");
    assert_eq!(r1.line(), ann.line());
    pulled(r1.sync_as(Resolution::UseCloud(None), Trigger::SyncNow));
    assert_eq!(r1.switches(), [on("emu:eden", &["E1"]), on("console:switch", &["Ann's Switch"])]);

    // The Switch off, from Eden: the emulators stay together, without it.
    uploaded(e1.turn("console:switch", false).unwrap());
    in_step(r1.later());
    assert_eq!(r1.line(), e1.line());
    assert_ne!(r1.line(), ann.line());
    assert_eq!(r1.switches(), [on("emu:eden", &["E1"]), off("console:switch", &["Ann's Switch"])]);

    // On and off again, off from an Eden that came in between. It never was on the
    // line it goes back to, where somebody else's save is: it is asked, and so is
    // Ryujinx, which comes along.
    in_step(e1.turn("console:switch", true).unwrap());
    ann.play("switch 4");
    uploaded(ann.sync());
    let e2 = Device::new(root, &store, "E2", "sky-eden-2", In::Eden);
    pulled(e2.launch());
    pulled(r1.later());
    assert_eq!([&e2, &r1].map(|d| (d.read(), d.line())), [(); 2].map(|_| ("switch 4".to_string(), ann.line())));
    asked(e2.turn("console:switch", false).unwrap());
    asked(r1.later());
    assert_eq!([&e2, &r1].map(|d| d.read()), ["switch 4"; 2]);
    assert_eq!((r1.line(), r1.line() == ann.line()), (e2.line(), false));

    // Back on its own line Ryujinx is asked again: nobody has chosen yet whether what it
    // has is to stay.
    asked(r1.turn("emu:eden", false).unwrap());
    assert!(![ann.line(), e2.line()].contains(&r1.line()));
    assert_eq!(r1.read(), "switch 4");
}

#[track_caller]
fn nothing(outcome: Outcome) {
    assert!(matches!(outcome, Outcome::NothingToSave), "{outcome:?}");
}

/// With two lines to choose from a version gets one of its own, and so it
/// does where the setting is off.
fn two_lines_and_the_setting(root: &Path) {
    let store = Logged::default();
    let ann = Device::new(root, &store, "Ann's Switch", "sky", In::Console);
    ann.play("switch 1");
    uploaded(ann.sync());
    let e1 = Device::new(root, &store, "E1", "sky-eden", In::Eden);
    e1.change(|c| c.cross_sync = false);
    nothing(e1.launch());
    e1.play("eden 1");
    uploaded(e1.sync());
    let r1 = Device::new(root, &store, "R1", "sky-ryujinx", In::Ryujinx);
    nothing(r1.launch());
    r1.play("ryujinx 1");
    uploaded(r1.sync());
    let lines: Vec<String> = [&ann, &e1, &r1].map(|d| d.line()).to_vec();
    assert!(lines[0] != lines[1] && lines[1] != lines[2] && lines[0] != lines[2], "{lines:?}");
    assert_eq!(r1.switches().iter().map(|s| s.1).collect::<Vec<_>>(), [false, false]);
    assert!(store.card().sync.is_empty(), "nothing was chosen");
}

/// Turned off and on before the first sync here, and while syncing is paused.
fn before_the_first_sync(root: &Path) {
    let store = Logged::default();
    let e1 = Device::new(root, &store, "E1", "sky", In::Eden);
    e1.play("eden 1");
    uploaded(e1.sync());

    // The row says what the first sync will do. Off before it: the game
    // begins a line of its own, and so does the version on other devices.
    let r1 = Device::new(root, &store, "R1", "sky-2", In::Ryujinx);
    assert_eq!(r1.switches(), [on("emu:eden", &["E1"])]);
    pause::pause().unwrap();
    assert!(r1.turn("emu:eden", false).is_err());
    pause::resume().unwrap();
    assert_eq!(r1.switches(), [on("emu:eden", &["E1"])]);
    nothing(r1.turn("emu:eden", false).unwrap());
    assert_eq!(r1.switches(), [off("emu:eden", &["E1"])]);
    nothing(r1.launch());
    r1.play("ryujinx 1");
    uploaded(r1.sync());
    assert_ne!(r1.line(), e1.line());
    let r2 = Device::new(root, &store, "R2", "sky-3", In::Ryujinx);
    assert_eq!(r2.switches(), [off("emu:eden", &["E1"])]);
    assert_eq!(r2.row().devices.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["R1"]);
    pulled(r2.launch());
    assert_eq!(r2.read(), "ryujinx 1");

    // On before it: the progress there is, as at any first sync.
    let r3 = Device::new(root, &store, "R3", "sky-4", In::Ryujinx);
    pulled(r3.turn("emu:eden", true).unwrap());
    assert_eq!((r3.read(), r3.line()), ("eden 1".to_string(), e1.line()));
    // For the version everywhere. R3 had no saves to compare, so what R2 has
    // was never settled: it is asked there.
    asked(r2.later());
    assert_eq!((r2.read(), r2.line()), ("ryujinx 1".to_string(), e1.line()));
}

/// Another store's version: off until it is turned on, and off again with
/// what it has by then.
fn stores(root: &Path) {
    let store = Logged::default();
    let s1 = Device::new(root, &store, "S1", "tale", In::Steam);
    s1.play("steam 1");
    uploaded(s1.sync());
    let g1 = Device::new(root, &store, "G1", "tale-epic", In::Epic);
    nothing(g1.launch());
    g1.play("epic 1");
    uploaded(g1.sync());
    let s2 = Device::new(root, &store, "S2", "tale-s2", In::Steam);
    pulled(s2.launch());
    s2.sync();
    assert_eq!(s1.switches(), [off("pc:epic", &["G1"])]);

    // From Steam's page: Steam comes to Epic's line, on both PCs.
    asked(s1.turn("pc:epic", true).unwrap());
    uploaded(s1.sync_as(Resolution::UseLocal(None), Trigger::SyncNow));
    pulled(g1.sync());
    assert_eq!(g1.read(), "steam 1");
    in_step(s2.later());
    assert_eq!(s2.line(), g1.line());
    assert_eq!(g1.switches(), [on("pc:steam", &["S1", "S2"])]);

    // Off from Epic's page: Steam goes back, and goes on from here.
    g1.play("epic 2");
    uploaded(g1.sync());
    in_step(g1.turn("pc:steam", false).unwrap());
    uploaded(s2.later());
    assert_eq!(s2.read(), "epic 2");
    let out = s1.later();
    assert!(matches!(out, Outcome::Pulled { .. }), "{out:?}");
    assert_eq!((s1.read(), s1.line()), ("epic 2".to_string(), s2.line()));
    assert_ne!(s1.line(), g1.line());
    assert_eq!(s1.status(), Status::Synced);
    assert_eq!(store.card().sync.len(), 1);
}

/// While Steam Cloud keeps the saves of the version from Steam, nothing is
/// written into them: it doesn't sync with another version, and what is
/// uploaded of it never goes over that one's progress.
fn beside_steam_cloud(root: &Path) {
    let store = Logged::default();
    // Not kept by it: added as a program, which syncs as any game does (one
    // that was taken over needs a Steam that says so, tests/steam_cloud.rs).
    let kept = |d: &Device, by_steam: bool| {
        d.change(|c| {
            c.games[0].store = by_steam.then(|| StoreLink { account: "1".into(), appid: 4_000_000_009, mode: StoreMode::Backup, ..Default::default() })
        })
    };
    let block = |d: &Device| d.row().versions.into_iter().map(|v| v.block).collect::<Vec<_>>();
    let s1 = Device::new(root, &store, "S1", "tale", In::Steam);
    kept(&s1, true);
    s1.play("steam 1");
    uploaded(s1.sync());
    let g1 = Device::new(root, &store, "G1", "tale-epic", In::Epic);
    nothing(g1.launch());
    g1.play("epic 1");
    uploaded(g1.sync());
    assert_eq!((block(&s1), block(&g1)), (vec![Some(Block::SteamCloud)], vec![Some(Block::SteamCloud)]));
    assert!(s1.turn("pc:epic", true).is_err());
    assert!(g1.turn("pc:steam", true).is_err());
    assert_ne!(s1.line(), g1.line());

    // Ludonimbus syncs it: now the two can.
    kept(&s1, false);
    s1.play("steam 2");
    uploaded(s1.sync());
    assert_eq!((block(&s1), block(&g1)), (vec![None], vec![None]));
    asked(s1.turn("pc:epic", true).unwrap());
    uploaded(s1.sync_as(Resolution::UseLocal(None), Trigger::SyncNow));
    pulled(g1.sync());
    assert_eq!(g1.read(), "steam 2");

    // A PC where Steam Cloud has it doesn't go along: its version's own line.
    let s2 = Device::new(root, &store, "S2", "tale-s2", In::Steam);
    kept(&s2, true);
    s2.play("steam on S2");
    uploaded(s2.sync());
    assert_ne!(s2.line(), g1.line());
    uploaded_or_same(s2.later());
    assert_ne!(s2.line(), g1.line());

    // Given back to Steam Cloud while the two are on one line: what is
    // played on either side stays, and the side that can choose is asked.
    kept(&s1, true);
    g1.play("epic 3");
    uploaded(g1.sync());
    s1.play("steam 3");
    uploaded(s1.sync());
    in_step(s1.sync());
    s1.play("steam 4");
    uploaded(s1.sync());
    asked(g1.sync());
    assert_eq!(g1.read(), "epic 3");
    uploaded(g1.sync_as(Resolution::UseLocal(None), Trigger::SyncNow));
    assert!(matches!(s1.sync(), Outcome::Skipped { why: Skip::SteamCloud, .. }));
    assert_eq!(s1.read(), "steam 4");
    // Its switch is on still, and can be turned off.
    assert_eq!((s1.switches()[0].1, block(&s1)), (true, vec![None]));
    uploaded(s1.turn("pc:epic", false).unwrap());
    assert_ne!(s1.line(), g1.line());
    assert_eq!(block(&s1), [Some(Block::SteamCloud)]);
    in_step(g1.sync());
}

/// S1 was given back to Steam Cloud while it is on one line with Epic's version. The user
/// of that goes back to what S1 is at, which makes it the newest again, and S1 is played on
/// from there. No other device leaves its saves to Steam. Where S1 slept in the middle of
/// it, somebody is asked all the same: Steam knows nothing of what was chosen on G1.
fn slept_beside_another_version(root: &Path) {
    for (slept, waits) in [(true, false), (true, true), (false, false), (false, true)] {
        println!("--- slept {slept}, waits {waits}");
        let (root, store) = (root.join(format!("{slept} {waits}")), Logged::default());
        let s1 = Device::new(&root, &store, "S1", "tale", In::Steam);
        s1.play("1");
        uploaded(s1.sync());
        let g1 = Device::new(&root, &store, "G1", "tale-epic", In::Epic);
        g1.play("epic 1");
        uploaded(g1.sync());
        asked(s1.turn("pc:epic", true).unwrap());
        let first = uploaded(s1.sync_as(Resolution::UseLocal(None), Trigger::SyncNow));
        pulled(g1.sync());
        s1.change(|c| c.games[0].store = Some(StoreLink { account: "1".into(), appid: 4_000_000_009, mode: StoreMode::Backup, ..Default::default() }));
        g1.play("2");
        uploaded(g1.sync());
        uploaded(sync::restore(&g1.ctx(), &g1.entry(), &first).unwrap());

        let mut sitting = Sitting::new(chrono::Utc::now());
        s1.activate();
        sync::note_start(&s1.entry(), sitting.since);
        s1.play("3");
        sitting.slept(std::time::Duration::from_secs(if slept { 3600 } else { 0 }));
        sync::note_end(&s1.entry(), &sitting);
        if waits {
            pause::pause().unwrap();
            assert!(matches!(s1.sync_as(Resolution::Auto, Trigger::AutoExit), Outcome::Queued { .. }));
            pause::resume().unwrap();
            in_step(s1.sync());
        } else {
            uploaded(s1.sync());
        }
        if slept {
            asked(g1.launch());
            assert_eq!(g1.read(), "1");
            pulled(g1.sync_as(Resolution::UseCloud(None), Trigger::PreLaunch));
        } else {
            pulled(g1.launch());
        }
        assert_eq!(g1.read(), "3");
    }
}

/// Two devices named theirs the same before either saw the cloud: still two
/// versions, and each has a line of its own when that is wanted.
fn one_name_for_two_versions(root: &Path) {
    let store = Logged::default();
    let e1 = Device::new(root, &store, "E1", "sky", In::Eden);
    e1.play("eden 1");
    uploaded(e1.sync());
    let r1 = Device::new(root, &store, "R1", "sky", In::Ryujinx);
    pulled(r1.launch());
    assert!(!r1.entry().bind.is_empty());
    uploaded(r1.turn("emu:eden", false).unwrap());
    assert_ne!(r1.line(), e1.line());
    r1.play("ryujinx 2");
    uploaded(r1.sync());
    in_step(e1.sync());
    let r2 = Device::new(root, &store, "R2", "sky", In::Ryujinx);
    pulled(r2.launch());
    assert_eq!((r2.read(), r2.line()), ("ryujinx 2".to_string(), r1.line()));
    store.card();
}

/// 「全部同步」 goes on to the line another device set for the version, unless
/// it may not go on by then: here another cloud is connected while it is at
/// it. What it did on the line it was on stands, and the next one goes on.
fn held_back_on_the_way(root: &Path) {
    let store = Logged::default();
    let e1 = Device::new(root, &store, "E1", "sky", In::Eden);
    e1.play("day 1");
    uploaded(e1.sync());
    let r1 = Device::new(root, &store, "R1", "sky-2", In::Ryujinx);
    let r2 = Device::new(root, &store, "R2", "sky-3", In::Ryujinx);
    for r in [&r1, &r2] {
        pulled(r.launch());
        r.sync();
    }
    in_step(e1.turn("emu:ryujinx", false).unwrap());
    r1.learn();
    let shared = r1.line();
    let elsewhere = CloudConfig::LocalFolder { path: root.join("elsewhere") };
    let connect = move || {
        config::update(|c| {
            c.cloud = elsewhere.clone();
            Ok(())
        })
        .unwrap()
    };
    let uploads = |requests: &[String]| requests.iter().filter(|r| r.starts_with("upload ")).count();

    // Before it leaves the line: it stays there.
    r1.play("day 2");
    store.take();
    store.meanwhile("upload ", connect.clone());
    uploaded(r1.upload());
    let requests = store.take();
    assert_eq!(uploads(&requests), 1, "{requests:?}");
    assert_eq!((r1.line(), r1.entry().bind.is_empty()), (shared.clone(), false));
    r1.change(|c| c.cloud = CloudConfig::None);

    // While the line it goes to is made: it goes there without a version.
    store.take();
    store.meanwhile("write library/", connect.clone());
    in_step(r1.upload());
    let requests = store.take();
    assert_eq!(uploads(&requests), 0, "{requests:?}");
    assert_ne!(r1.line(), shared);
    r1.change(|c| c.cloud = CloudConfig::None);
    uploaded(r1.upload());

    // While the line it goes to is read: nothing is uploaded there.
    pulled(r2.later());
    assert_eq!(r2.line(), r1.line());
    in_step(r1.turn("emu:eden", true).unwrap());
    r2.learn();
    r2.play("day 3");
    store.take();
    store.meanwhile(&format!("list {shared}"), connect);
    uploaded(r2.upload());
    let requests = store.take();
    assert_eq!(uploads(&requests), 1, "{requests:?}");
    assert!(state::game("sky-3").conflict.is_none());
    r2.change(|c| c.cloud = CloudConfig::None);
    asked(r2.upload());
    assert_eq!(r2.read(), "day 3");
}

/// The game writes its saves while 「全部同步」 makes the line another device
/// set for the version: they go up there as they are by then.
fn played_on_the_way(root: &Path) {
    let store = Logged::default();
    let e1 = Device::new(root, &store, "E1", "sky", In::Eden);
    e1.play("day 1");
    uploaded(e1.sync());
    let r1 = Device::new(root, &store, "R1", "sky-2", In::Ryujinx);
    pulled(r1.launch());
    r1.sync();
    in_step(e1.turn("emu:ryujinx", false).unwrap());
    r1.learn();
    let shared = r1.line();
    let save = r1.saves().join("save.bin");
    store.meanwhile("write library/", move || write(&save, b"day 2"));
    uploaded(r1.upload());
    assert_ne!(r1.line(), shared);
    in_step(r1.upload());
    assert_eq!((r1.read(), e1.read()), ("day 2".to_string(), "day 1".to_string()));
}

/// A version that waits from before the game was taken out of the library
/// (syncing was paused then) keeps it on a line of its own once it is added
/// again: it doesn't share the other emulator's line by itself, as it
/// doesn't with anything waiting (`join::auto`). So also while the file of
/// that version can't be read for a moment: the sync stops then, before the
/// game goes to another line.
fn not_joined_while_a_version_waits(root: &Path) {
    let store = Logged::default();
    let e10 = Device::new(root, &store, "E10", "sky", In::Eden);
    e10.play("day 1");
    uploaded(e10.sync());
    let r10 = Device::new(root, &store, "R10", "sky-2", In::Ryujinx);
    r10.play("ryujinx day 1");
    pause::pause().unwrap();
    assert!(matches!(r10.sync_as(Resolution::Auto, Trigger::AutoExit), Outcome::Queued { .. }));
    pause::resume().unwrap();
    let entry = r10.entry();
    games::remove(&r10.key).unwrap();
    r10.change(|c| c.games.push(entry.clone()));
    let id = sync::pending_metas(&r10.key).remove(0).id;
    let held = Unreadable::now(paths::pending_dir().join(&r10.key).join(format!("{id}.json")));
    let ctx = r10.ctx();
    let out = sync::sync(&ctx, &ctx.game(&r10.key).unwrap(), Resolution::Auto, Trigger::SyncNow);
    let now = r10.entry();
    drop(held);
    assert!(out.is_err(), "{out:?}");
    assert!(now.bind.is_empty() && now.record.is_none(), "it went to the other emulator's line: {:?}", now.bind);
    assert!(matches!(r10.sync(), Outcome::UpToDate));
    assert!(r10.entry().bind.is_empty());
    assert_eq!(r10.read(), "ryujinx day 1");
}

/// R1 is back on Eden's line and took what that has. The newest version of the
/// line that Ryujinx had for itself is from before that, and R3 is still there.
/// R2 comes to it next.
fn back_on_one_line(root: &Path) -> (Device, Device, Device, Device) {
    let store = Logged::default();
    let e1 = Device::new(root, &store, "E1", "sky", In::Eden);
    e1.play("day 1");
    uploaded(e1.sync());
    let r1 = Device::new(root, &store, "R1", "sky-2", In::Ryujinx);
    pulled(r1.launch());
    r1.turn("emu:eden", false).unwrap();
    r1.play("ryujinx 2");
    uploaded(r1.sync());
    let r3 = Device::new(root, &store, "R3", "sky-4", In::Ryujinx);
    pulled(r3.launch());
    assert_eq!((r3.read(), r3.line()), ("ryujinx 2".to_string(), r1.line()));
    e1.play("eden 2");
    uploaded(e1.sync());
    asked(r1.turn("emu:eden", true).unwrap());
    pulled(r1.sync_as(Resolution::UseCloud(None), Trigger::SyncNow));
    assert_eq!(r1.line(), e1.line());
    let r2 = Device::new(root, &store, "R2", "sky-3", In::Ryujinx);
    (e1, r1, r2, r3)
}

/// Off on a device of which nothing says that what it has came after the newest
/// version of the line it goes back to: the user began the game anew there or only
/// played on, it first synced when the two were on, or somebody went on there since. So
/// they are asked there as well, and until they answer the other devices keep what they
/// have: R3, still on that line, and R4, on the line this one leaves. A version of the
/// line they leave, with nothing left to choose, goes up there without a question: R1 was
/// at the newest version there when the two were turned on.
fn off_before_the_answer(root: &Path) {
    let begun = ["begun anew", "begun anew, waits"];
    let on_r1 = ["took it", "played on", "took it, R3 played on"];
    for (n, before) in begun.into_iter().chain(on_r1).chain(["asked", "asked, played on", "came later"]).enumerate() {
        let root = root.join(n.to_string());
        let (_, r1, r2, r3) = back_on_one_line(&root);
        let r4 = Device::new(&root, &r1.store, "R4", "sky-5", In::Ryujinx);
        pulled(r4.launch());
        let here = if begun.contains(&before) {
            fs::remove_file(r1.saves().join("save.bin")).unwrap();
            r1.activate();
            sync::play_without(&r1.key).unwrap();
            r1.play(before);
            if before.ends_with("waits") {
                pause::pause().unwrap();
                assert!(matches!(r1.sync_as(Resolution::Auto, Trigger::AutoExit), Outcome::Queued { .. }));
                pause::resume().unwrap();
            }
            &r1
        } else if on_r1.contains(&before) {
            match before {
                "played on" => r1.play(before),
                "took it, R3 played on" => {
                    r3.play("ryujinx 3");
                    uploaded(r3.sync());
                }
                _ => {}
            }
            &r1
        } else {
            r2.play("from nowhere");
            asked(r2.sync());
            match before {
                "came later" => drop(pulled(r2.sync_as(Resolution::UseCloud(None), Trigger::SyncNow))),
                "asked, played on" => r2.play(before),
                _ => {}
            }
            &r2
        };
        let (has, there) = (here.read(), r3.read());
        let out = here.turn("emu:eden", false).unwrap();
        assert_eq!((here.line(), here.read()), (r3.line(), has.clone()), "{before}");
        if before == "took it" {
            assert!(matches!(out, Outcome::Uploaded { .. }), "{before}: {out:?}");
            // R4 was no further than R1 on the line they leave.
            assert!(matches!(r4.later(), Outcome::UpToDate | Outcome::Pulled { .. }), "{before}");
        } else {
            assert!(matches!(out, Outcome::Conflict { .. }), "{before}: {out:?}");
            in_step(r3.later());
            asked(r4.later());
            assert_eq!([&r3, &r4].map(|d| d.read()), [there, "eden 2".to_string()], "{before}");
            uploaded(here.sync_as(Resolution::UseLocal(None), Trigger::SyncNow));
        }
        pulled(r3.later());
        assert_eq!(r3.read(), has, "{before}");
    }
}

/// The version has no line of its own yet. One begins with what the device has that
/// turns the two off, and the others with that version come along: they were at an
/// older one of the line they all leave, so nothing is asked there.
fn off_for_the_first_time(root: &Path) {
    let store = Logged::default();
    let e1 = Device::new(root, &store, "E1", "sky", In::Eden);
    e1.play("day 1");
    uploaded(e1.sync());
    let (r1, r2) = (Device::new(root, &store, "R1", "sky-2", In::Ryujinx), Device::new(root, &store, "R2", "sky-3", In::Ryujinx));
    pulled(r1.launch());
    pulled(r2.launch());
    r1.play("ryujinx 2");
    uploaded(r1.turn("emu:eden", false).unwrap());
    pulled(r2.later());
    assert_eq!((r2.line(), r2.read()), (r1.line(), "ryujinx 2".to_string()));
    in_step(e1.later());
    assert_eq!(e1.read(), "day 1");
}

/// R2 turned the two off, was asked and took what the line has. That is the very version
/// R1 was at when it left the line, and nothing else is newest there: R1 goes on from it
/// when it comes back, and is not asked. What R2 took stays in the history.
fn chosen_there_since(root: &Path) {
    let (_, r1, r2, r3) = back_on_one_line(root);
    pulled(r2.launch());
    asked(r2.turn("emu:eden", false).unwrap());
    let newest = || {
        let all = r3.ctx().cloud().unwrap().list_snapshots(&r3.key).unwrap();
        all.into_iter().filter(|v| v.head).map(|v| v.id).collect::<Vec<_>>()
    };
    let left_at = newest();
    pulled(r2.sync_as(Resolution::UseCloud(None), Trigger::SyncNow));
    assert_eq!((newest(), left_at.len()), (left_at.clone(), 1), "nothing new came to the cloud");
    uploaded(r1.later());
    assert_eq!([&r1, &r2, &r3].map(|d| d.read()), ["eden 2", "ryujinx 2", "ryujinx 2"]);
    for other in [&r2, &r3] {
        pulled(other.sync());
        assert_eq!((other.line(), other.read()), (r1.line(), "eden 2".to_string()));
    }
    let there = r3.ctx().cloud().unwrap().list_snapshots(&r3.key).unwrap();
    assert!(there.iter().any(|v| v.id == left_at[0] && !v.head));
}
