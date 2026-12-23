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
use ludonimbus_core::cloud::v2::{self, GameRecord};
use ludonimbus_core::cloud::Cloud;
use ludonimbus_core::config::{self, AppConfig, CloudConfig, GameEntry, StoreLink, StoreMode};
use ludonimbus_core::localapi::{Busy, Guard};
use ludonimbus_core::snapshot::Trigger;
use ludonimbus_core::state;
use ludonimbus_core::switch::{self, SaveKind};
use ludonimbus_core::sync::batch::{self, Done, Left, Scope};
use ludonimbus_core::sync::{self, Ctx, LineChoice, Outcome, Resolution, Skip, Status, Withheld};
use ludonimbus_core::versions::{self, Block, SyncRow, With};
use ludonimbus_core::{games, paths, pause};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use unreadable::Unreadable;

const TITLE: u64 = 0x0100_0000_00CD_E000;
const NX: &str = "nxsave-0100000000cde000";
/// The Eden profile's UUID bytes 01..10.
const EDEN_USER: [u8; 16] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];

type Meanwhile = Box<dyn FnOnce() + Send>;

/// A store in memory that writes down every request, and lets something
/// happen once, at the first one that starts with a given text, or at the one
/// after so many. While it is `refused` every request fails (the cloud says
/// no). `uncached`: the program keeps nothing it read of it, so that it is
/// asked again each time.
#[derive(Clone, Default)]
struct Logged {
    inner: Arc<Memory>,
    log: Arc<Mutex<Vec<String>>>,
    meanwhile: Arc<Mutex<Option<(String, usize, Meanwhile)>>>,
    refused: Arc<AtomicBool>,
    uncached: bool,
}

impl Logged {
    fn note(&self, what: &str, path: &str) -> Result<()> {
        let request = format!("{what} {path}");
        let now = {
            let mut next = self.meanwhile.lock().unwrap();
            let due = match next.as_mut() {
                Some((at, skip, _)) if request.starts_with(at.as_str()) => {
                    let due = *skip == 0;
                    *skip = skip.saturating_sub(1);
                    due
                }
                _ => false,
            };
            due.then(|| next.take()).flatten()
        };
        self.log.lock().unwrap().push(request);
        if let Some((_, _, happens)) = now {
            happens();
        }
        match self.refused.load(Ordering::SeqCst) {
            true => Err(anyhow::anyhow!("the cloud refuses it")),
            false => Ok(()),
        }
    }

    fn meanwhile(&self, at: &str, happens: impl FnOnce() + Send + 'static) {
        *self.meanwhile.lock().unwrap() = Some((at.to_string(), 0, Box::new(happens)));
    }

    /// `happens` at the request after the next `skip`, whichever it is.
    fn meanwhile_at(&self, skip: usize, happens: impl FnOnce() + Send + 'static) {
        *self.meanwhile.lock().unwrap() = Some((String::new(), skip, Box::new(happens)));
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
        (!self.uncached).then(|| "sync-versions-test".to_string())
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
    one_name_for_two_versions(&tmp.path().join("7"));
    held_back_on_the_way(&tmp.path().join("8"));
    played_on_the_way(&tmp.path().join("9"));
    not_joined_while_a_version_waits(&tmp.path().join("10"));
    what_went_up_on_the_way_is_said(&tmp.path().join("11"));
    settings_changed_as_a_version_would_join(&tmp.path().join("12"));
    settings_changed_at_any_request_as_a_version_would_join(&tmp.path().join("13"));
    settings_changed_as_a_version_goes_back_to_its_line(&tmp.path().join("14"));
    a_first_sync_that_was_called_off_settles_no_line(&tmp.path().join("15"));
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

    // On again: the save here is one that line already had, so the newest
    // one is simply taken. Off with nobody else on its own line in between:
    // it goes on there from what it has, and nothing is asked.
    pulled(e1.sync());
    e1.play("eden 6");
    uploaded(e1.sync());
    pulled(r1.turn("emu:eden", true).unwrap());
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

/// The program 「全部同步」 runs in, with no game being played.
struct Plain(Busy);

impl batch::Host for Plain {
    fn running(&self, _: &GameEntry) -> bool {
        false
    }
    fn begin(&self, key: &str) -> Option<Guard> {
        self.0.begin(key)
    }
}

/// 「全部同步」 uploads R1's new saves on the line it is on, then goes to the
/// line another device set for the version, and the sync there doesn't go
/// as it would: syncing was paused by then, the save folder is gone, the
/// cloud refuses that line, or R2 went there first with saves of its own
/// (the user chooses). The report says what went up on the line it left,
/// and how it ended on the other.
fn what_went_up_on_the_way_is_said(root: &Path) {
    for how in ["paused", "folder gone", "refused", "both changed"] {
        let root = root.join(how);
        let store = Logged::default();
        let e1 = Device::new(&root, &store, "E1", "sky", In::Eden);
        e1.play("day 1");
        uploaded(e1.sync());
        let r1 = Device::new(&root, &store, "R1", "sky-2", In::Ryujinx);
        let r2 = Device::new(&root, &store, "R2", "sky-3", In::Ryujinx);
        for r in [&r1, &r2] {
            pulled(r.launch());
            r.sync();
        }
        in_step(e1.turn("emu:ryujinx", false).unwrap());
        r1.learn();
        let shared = r1.line();
        if how == "both changed" {
            uploaded(r2.later());
            assert_ne!(r2.line(), shared);
            r2.play("day 2 on R2");
            uploaded(r2.sync());
        }
        r1.play("day 2");
        let (saves, again, refused) = (r1.saves(), store.clone(), store.refused.clone());
        store.take();
        // Once the upload on the line it leaves is under way: as it goes to
        // the other line, or as that line is read.
        let at = if how == "refused" { "list games/sky-2/saves/main" } else { "list library" };
        store.meanwhile("upload ", move || {
            again.meanwhile(at, move || match how {
                "paused" => drop(pause::pause().unwrap()),
                "folder gone" => fs::remove_dir_all(&saves).unwrap(),
                "refused" => refused.store(true, Ordering::SeqCst),
                _ => {}
            })
        });
        let ctx = r1.ctx();
        let plan = batch::plan(&ctx.cfg, &Scope::Library);
        let report = batch::start().unwrap().run(ctx, &plan, &Plain(Busy::default()));
        store.refused.store(false, Ordering::SeqCst);
        if how == "paused" {
            pause::resume().unwrap();
        }
        let requests = store.take();
        let ups: Vec<&String> = requests.iter().filter(|r| r.starts_with("upload ")).collect();
        assert_eq!((report.games.len(), &report.stopped), (1, &None), "{how}: {report:?}");
        let game = &report.games[0];
        // What went up is the one version it uploaded, there on the line it left.
        let id = game.uploaded.clone().unwrap_or_else(|| panic!("{how}: nothing said to have gone up: {game:?}"));
        assert!(ups.len() == 1 && ups[0].contains(&id), "{how}: {ups:?}");
        assert!(store.inner.paths().contains(&format!("{shared}/{id}.json")), "{how}");
        match how {
            "paused" => assert_eq!(game.done, Done::Skipped(Left::Paused)),
            "folder gone" => assert_eq!(game.done, Done::Uploaded { id: id.clone() }),
            "refused" => assert!(matches!(&game.done, Done::Failed(e) if e.contains("the cloud refuses it")), "{game:?}"),
            _ => {
                assert_eq!(game.done, Done::Choose);
                assert_eq!(r1.read(), "day 2", "nothing written into the saves here");
            }
        }
    }
}

/// A round of 「全部同步」 on `d`: the batch, or the desktop app's, which
/// uploads a game at a time. What came of the game; what held it back, if
/// something did.
fn sync_all(d: &Device, batch_path: bool) -> String {
    let ctx = d.ctx();
    match batch_path {
        true => {
            let plan = batch::plan(&ctx.cfg, &Scope::Library);
            let report = batch::start().unwrap().run(ctx, &plan, &Plain(Busy::default()));
            format!("{:?}", report.games.iter().map(|g| &g.done).collect::<Vec<_>>())
        }
        false => match sync::upload(&ctx, &ctx.game(&d.key).unwrap()) {
            Ok(outcome) => format!("{outcome:?}"),
            Err(e) => format!("{:?}", Withheld::of(&e).unwrap_or_else(|| panic!("{e:#}"))),
        },
    }
}

/// How many versions the line in the folder `dir` has.
fn versions_in(store: &Logged, dir: &str) -> usize {
    let dir = format!("{dir}/");
    store.inner.paths().iter().filter_map(|p| p.strip_prefix(&dir)?.strip_suffix(".json")).filter(|id| v2::is_snapshot_id(id)).count()
}

/// The Switch has its saves in the cloud, and Eden on a PC, new there, the
/// same ones: it would share the Switch's line from its first sync on. As
/// 「全部同步」 comes to Eden, the user lets this device keep the games new
/// to it to itself (`own`), or turns off sharing across versions: at the
/// first request, or as the Switch's line is read to see whether Eden's saves
/// fit it. Eden doesn't come to the Switch's line, in that round nor in the
/// next, when its new progress goes up: the batch goes again as the settings
/// are then, the desktop app's round leaves Eden for this time. Its versions
/// are where they are when the setting was changed before (`at` none), and
/// the Switch has nothing of them. So also where another device's Eden shares
/// the Switch's line already, and the user keeps the games new to this device
/// to itself: the bindings the line has for Eden are noted here only after
/// the settings are asked.
fn settings_changed_as_a_version_would_join(root: &Path) {
    let cases = [(true, false, true), (false, false, true), (true, false, false), (false, false, false), (true, true, true)];
    let read = ["read format.json", "read games/sky/saves/switch-ann/index.json"];
    for (own, joined_there, batch_path) in cases {
        // With the version's line noted already, nothing of the line is read
        // before this device notes it too.
        for at in [None, Some(read[0]), Some(read[1])].into_iter().take(if joined_there { 2 } else { 3 }) {
            let meanwhile = at.is_some();
            let case = format!(
                "{}{}, {}, {}",
                if own { "own line" } else { "not across versions" },
                if joined_there { " (another Eden there)" } else { "" },
                if batch_path { "batch" } else { "a game at a time" },
                at.unwrap_or("before")
            );
            let root = root.join(case.replace([' ', ',', '(', ')', '/', '.'], "-"));
            let store = Logged::default();
            let ann = Device::new(&root, &store, "Ann's Switch", "sky", In::Console);
            ann.play("day 1");
            uploaded(ann.sync());
            if joined_there {
                let e0 = Device::new(&root, &store, "E0", "sky-eden", In::Eden);
                pulled(e0.launch());
                assert_eq!(e0.line(), ann.line(), "{case}");
            }
            let e1 = Device::new(&root, &store, "E1", "sky-eden", In::Eden);
            e1.play("day 1");
            let set = move |c: &mut AppConfig| match own {
                true => c.independent_saves = true,
                false => c.cross_sync = false,
            };
            match at {
                None => e1.change(set),
                Some(at) => {
                    let home = e1.home.clone();
                    store.meanwhile(at, move || {
                        std::env::set_var("LUDONIMBUS_HOME", &home);
                        config::update(|c| {
                            set(c);
                            Ok(())
                        })
                        .unwrap();
                    });
                }
            }
            store.take();
            let first = sync_all(&e1, batch_path);
            assert!(store.meanwhile.lock().unwrap().is_none(), "{case}: never asked");
            let left = meanwhile && !batch_path;
            assert_eq!(first.contains("Changed"), left, "{case}: {first}");
            e1.play("day 2");
            let second = sync_all(&e1, batch_path);
            assert!(second.contains("Uploaded"), "{case}: {second}");
            let entry = e1.entry();
            assert!(entry.record.is_none() && entry.bind.is_empty(), "{case}: joined {entry:?}");
            match own {
                true => assert!(e1.line().starts_with("games/sky-eden/saves/solo-"), "{case}: {}", e1.line()),
                false => assert_eq!(e1.line(), "games/sky-eden/saves/main", "{case}"),
            }
            assert_eq!(versions_in(&store, &e1.line()), if left { 1 } else { 2 }, "{case}");
            assert_eq!(versions_in(&store, &ann.line()), 1, "{case}: {:?}", store.inner.paths());
            in_step(ann.sync());
            assert_eq!((ann.read(), e1.read()), ("day 1".to_string(), "day 2".to_string()), "{case}");
        }
    }
}

/// The same at every single request until Eden has joined, also where the
/// program reads the cards again each time (`uncached`): the last ones before
/// the Switch's card is written are the listing of the cards and the card
/// itself, read once more.
/// Turned off by then, nothing says anywhere that Eden shares the Switch's
/// line, and it goes its own way as if it had been off all along. Once the
/// card was sent with Eden on it, the two share the line: so it was when the
/// setting was asked last, and 「全部同步」 goes by the card when it goes again.
/// A device that keeps to itself goes by no card, and what it noted of the
/// line itself is taken back: there Eden goes its own way until its saves are
/// known to be what the line has, once that was listed again.
fn settings_changed_at_any_request_as_a_version_would_join(root: &Path) {
    for (own, uncached) in [(false, false), (false, true), (true, false)] {
        let mut before = 0;
        for n in 0.. {
            let case = format!("{}{} at {n}", if own { "own line" } else { "not across versions" }, if uncached { ", uncached" } else { "" });
            let root = root.join(case.replace([' ', ','], "-"));
            let store = Logged { uncached, ..Default::default() };
            let ann = Device::new(&root, &store, "Ann's Switch", "sky", In::Console);
            ann.play("day 1");
            uploaded(ann.sync());
            let e1 = Device::new(&root, &store, "E1", "sky-eden", In::Eden);
            e1.play("day 1");
            let home = e1.home.clone();
            store.meanwhile_at(n, move || {
                std::env::set_var("LUDONIMBUS_HOME", &home);
                config::update(|c| {
                    match own {
                        true => c.independent_saves = true,
                        false => c.cross_sync = false,
                    }
                    Ok(())
                })
                .unwrap();
            });
            store.take();
            let first = sync_all(&e1, true);
            let requests = store.take();
            assert!(store.meanwhile.lock().unwrap().is_none(), "{case}: it never joined: {first}, {requests:#?}");
            let case = format!("{case}, {}", requests[n]);
            let times = |r: &[String], what: &str| r.iter().filter(|r| *r == what).count();
            let card = |r: &[String]| times(r, "write library/sky.json") > 0;
            let sent = card(&requests[..=n]);
            let on_the_card = || store.records().iter().any(|r| r.lines.iter().any(|l| !l.binds.is_empty()));
            assert_eq!(on_the_card(), sent, "{case}: {requests:#?}");

            e1.play("day 2");
            assert!(sync_all(&e1, true).contains("Uploaded"), "{case}");
            let settled = match own {
                true => times(&requests[..n], "list games/sky/saves/switch-ann") == 2,
                false => card(&requests[..n]),
            };
            let together = if own { settled } else { sent };
            assert_eq!((e1.line() == ann.line(), on_the_card()), (together, sent), "{case}: {:?}", e1.entry());
            match together {
                true => drop(pulled(ann.sync())),
                false => in_step(ann.sync()),
            }
            let there = if together { (2, "day 2") } else { (1, "day 1") };
            assert_eq!((versions_in(&store, &ann.line()), ann.read().as_str()), there, "{case}");
            assert_eq!(e1.read(), "day 2", "{case}");
            before += usize::from(!sent);
            if settled {
                break;
            }
        }
        assert!(before > 3, "only {before} request(s) before the card was sent");
    }
}

/// Another device set this version to go back to the line of its own it had
/// left. Nobody went on there since, so what was played here goes up on top,
/// without a question. So it does when the user changes a setting the moment
/// this device noted that it is on that line: what it knows of its saves
/// there is noted all the same.
fn settings_changed_as_a_version_goes_back_to_its_line(root: &Path) {
    let store = Logged::default();
    let e1 = Device::new(root, &store, "E1", "sky", In::Eden);
    e1.play("day 1");
    uploaded(e1.sync());
    let r1 = Device::new(root, &store, "R1", "sky-2", In::Ryujinx);
    pulled(r1.launch());
    r1.sync();
    let shared = r1.line();
    in_step(e1.turn("emu:ryujinx", false).unwrap());
    r1.later();
    let own = r1.line();
    in_step(r1.turn("emu:eden", true).unwrap());
    assert!(own != shared && r1.line() == shared);
    in_step(e1.turn("emu:ryujinx", false).unwrap());
    r1.learn();
    r1.play("day 2");

    let (left, changed) = (r1.entry().record, Arc::new(AtomicBool::new(false)));
    let once = changed.clone();
    let each = move |_| {
        if config::load().unwrap().games[0].record != left && !once.swap(true, Ordering::SeqCst) {
            config::update(|c| {
                c.retention.keep_recent += 1;
                Ok(())
            })
            .unwrap();
        }
    };
    let first = sync::before_asking(each, || sync_all(&r1, true));
    assert!(changed.load(Ordering::SeqCst) && first.contains("Uploaded"), "{first}");
    assert_eq!((r1.line(), versions_in(&store, &own)), (own.clone(), 1), "stopped there");
    uploaded(r1.sync());
    assert_eq!((r1.line(), versions_in(&store, &own), r1.status()), (own.clone(), 2, Status::Synced));
}

/// A cloud as 1.1.1 left it: Ryujinx has a line of its own from before the
/// user connected it to Eden's, that line has the folders for it, and no card
/// says what the user chose. Every file in it, and where Eden's line is.
fn connected_in_1_1(root: &Path) -> (Vec<(String, Vec<u8>)>, String) {
    let store = Logged::default();
    let e1 = Device::new(root, &store, "E1", "sky", In::Eden);
    e1.play("day 1");
    uploaded(e1.sync());
    let r1 = Device::new(root, &store, "R1", "sky-2", In::Ryujinx);
    pulled(r1.launch());
    r1.sync();
    in_step(e1.turn("emu:ryujinx", false).unwrap());
    r1.later();
    assert_ne!(r1.line(), e1.line());
    in_step(r1.turn("emu:eden", true).unwrap());
    assert_eq!(r1.line(), e1.line());
    let file = |path: String| {
        let bytes = store.inner.peek(&path).unwrap();
        if !path.starts_with("library/") {
            return (path, bytes);
        }
        let mut card: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        card.as_object_mut().unwrap().remove("sync");
        (path, serde_json::to_vec(&card).unwrap())
    };
    (store.inner.paths().into_iter().map(file).collect(), e1.line())
}

/// Ryujinx on a device new to such a cloud shares Eden's line from its first
/// sync on, unless the device keeps to itself. The user changes a setting while
/// 「全部同步」 is at that first sync, right before any time the settings are
/// asked about, and leaves it so: which line it is on is settled in several
/// steps, and the setting may have no part in it. It ends as if they had
/// changed it before that sync, up to a point, and as if they had after it from
/// there on. Never does it stay halfway, on the line Ryujinx has left.
fn a_first_sync_that_was_called_off_settles_no_line(root: &Path) {
    type Set = (&'static str, bool, fn(&mut AppConfig));
    let sets: [Set; 4] = [
        ("how many old versions stay", false, |c| c.retention.keep_recent += 1),
        ("keeps to itself", false, |c| c.independent_saves = true),
        ("keeps to itself no more", true, |c| c.independent_saves = false),
        ("not across versions", false, |c| c.cross_sync = false),
    ];
    #[derive(Clone, Copy, PartialEq)]
    enum When {
        Before,
        /// Right before that time the settings are asked about.
        At(usize),
        After,
    }
    let (cloud, eden) = connected_in_1_1(&root.join("before"));
    // The desktop app's round differs in what it remembers of the cloud when it
    // goes again: nothing.
    let rounds = sets.into_iter().map(|s| (s, true)).chain(sets.into_iter().take(2).map(|s| (s, false)));
    for ((what, own, set), batch_path) in rounds {
        let case = format!("{what}, {}", if batch_path { "batch" } else { "a game at a time" });
        // Where it goes on after that, and whether the setting was changed.
        let mut runs = 0;
        let mut ends = |when: When| {
            runs += 1;
            let store = Logged::default();
            for (path, bytes) in &cloud {
                store.inner.write(path, bytes).unwrap();
            }
            let r3 = Device::new(&root.join(format!("{case} {runs}").replace([' ', ','], "-")), &store, "R3", "sky-5", In::Ryujinx);
            r3.play("day 1");
            r3.change(|c| c.independent_saves = own);
            if when == When::Before {
                r3.change(set);
            }
            let asked = Arc::new(Mutex::new(0));
            let times = asked.clone();
            let each = move |_| {
                let mut n = times.lock().unwrap();
                match when {
                    When::At(at) if at == *n => {
                        config::update(|c| {
                            set(c);
                            Ok(())
                        })
                        .unwrap();
                    }
                    // Should the program end right now, the next sync has
                    // all of what was settled to go by, or nothing.
                    When::After if !own => {
                        let entry = config::load().unwrap().games[0].clone();
                        assert_eq!(entry.record.is_some(), !entry.bind.is_empty(), "half of it noted by time {n}: {entry:?}");
                    }
                    _ => {}
                }
                *n += 1;
            };
            // The desktop app goes again as well, as the settings are then.
            let round = || (0..3).map(|_| sync_all(&r3, batch_path)).find(|said| said != "Changed");
            let first = sync::before_asking(each, round);
            if when == When::After {
                r3.change(set);
            }
            r3.play("day 2");
            assert!(sync_all(&r3, batch_path).contains("Uploaded"), "{case}: {first:?}");
            let came = !matches!(when, When::At(n) if n >= *asked.lock().unwrap());
            let (entry, line) = (r3.entry(), r3.line());
            let on_a_line_of_its_own = line.contains("/solo-");
            assert!(on_a_line_of_its_own || line == eden, "{case}: on {line}");
            let versions = [versions_in(&store, &eden), versions_in(&store, "games/sky-2/saves/main")];
            ((on_a_line_of_its_own, entry.record, entry.bind.is_empty(), versions), came)
        };
        let (before, after) = (ends(When::Before).0, ends(When::After).0);
        assert_eq!((before != after, before.3[1], after.3[1]), (what.starts_with("keeps"), 1, 1), "{case}: {before:?}, {after:?}");
        let (mut as_before, mut as_after) = (0, 0);
        for n in 0.. {
            let (end, came) = ends(When::At(n));
            if !came {
                break;
            }
            match end == before && as_after == 0 {
                true => as_before += 1,
                false => {
                    assert_eq!(end, after, "{case}, right before time {n}");
                    as_after += 1;
                }
            }
        }
        assert!(as_before > 6 && (before == after || as_after > 0), "{case}: {as_before} times as before, {as_after} times as after");
    }
}
