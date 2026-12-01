//! The save migration screen's engine (docs/archive/plan-migration.md) on an Unreal
//! game whose Steam version keeps one `.sav` per slot and whose Xbox app
//! version keeps one container per slot under other names: each file goes
//! to the slot with its save class, both ways; two slots of one class are
//! the user's pick; a slot the Xbox version doesn't have stays behind, and
//! one without any slot says to play it once; the Xbox app running stops
//! it, and what was written can be taken back. All synthetic: GVAS headers
//! and containers made here.

use ludonimbus_core::config::{self, AppConfig, CloudConfig, GameEntry};
use ludonimbus_core::slots::By;
use ludonimbus_core::sync::{self, Ctx, Outcome};
use ludonimbus_core::transfer::{self, Blocker, From, Keep, LeftWhy, Pick, Probe, Request};
use ludonimbus_core::{gvas, wgs};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

const PACKAGE: &str = "Example.UnrealGame_abc123xyz";
const XBOX_USER: &str = "000901F2A1B2C3D4_000000000000000000000000646E3F8B";
const MAIN: &str = "/Game/Blueprints/SaveGame/Game_SaveGame.Game_SaveGame_C";
const SHOTS: &str = "/Game/Blueprints/SaveGame/Game_SaveScreenshots.Game_SaveScreenshots_C";
const SETTINGS: &str = "/Game/Blueprints/SaveGame/Game_SaveSettings.Game_SaveSettings_C";

fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn device(tmp: &Path, cloud: &Path) {
    std::env::set_var("LUDONIMBUS_HOME", tmp.join("home"));
    let mut cfg = AppConfig::default();
    cfg.device.id = "d-a".into();
    cfg.device.name = "PC-a".into();
    cfg.cloud = CloudConfig::LocalFolder { path: cloud.to_path_buf() };
    config::update(|c| {
        *c = cfg.clone();
        Ok(())
    })
    .unwrap();
}

fn add(key: &str, root: &Path) -> GameEntry {
    let g = GameEntry {
        key: key.into(),
        name: "Unreal Game".into(),
        saves: vec!["{data}/**".into()],
        roots: BTreeMap::from([("data".to_string(), root.to_string_lossy().into_owned())]),
        auto_sync: true,
        ..Default::default()
    };
    config::update(|c| {
        c.games.retain(|x| x.key != g.key);
        c.games.push(g.clone());
        Ok(())
    })
    .unwrap();
    g
}

/// An Xbox app save folder with one container (one `Data` file) per slot.
fn xbox_saves(dir: &Path, slots: &[(&str, Vec<u8>)]) {
    if dir.exists() {
        fs::remove_dir_all(dir).unwrap();
    }
    let mut entries = Vec::new();
    for (i, (name, data)) in slots.iter().enumerate() {
        let guid = wgs::new_guid();
        let blob = wgs::new_guid();
        let folder = dir.join(wgs::hex(&guid));
        write(&folder.join(wgs::hex(&blob)), data);
        let m = wgs::Manifest { header: 4, files: vec![wgs::BlobRef { name: "Data".into(), cloud: blob, local: blob }] };
        write(&folder.join("container.1"), &wgs::write_manifest(&m).unwrap());
        entries.push(wgs::Entry {
            name: name.to_string(),
            name2: name.to_string(),
            etag: format!("\"0x8DEBCCC41BE96{i:02}\""),
            number: 1,
            state: 1,
            guid,
            filetime: 133_000_000_000_000_000,
            reserved: 0,
            size: data.len() as i64,
        });
    }
    let idx = wgs::Index {
        version: 14,
        display_name: String::new(),
        package: format!("{PACKAGE}!Game"),
        filetime: 133_000_000_000_000_000,
        flags: 3,
        root: String::new(),
        reserved: [0, 0, 0, 0x10, 0, 0, 0, 0],
        entries,
    };
    write(&dir.join(wgs::INDEX), &wgs::write_index(&idx));
}

fn slot(dir: &Path, name: &str) -> Vec<u8> {
    let (_, list) = wgs::read_dir(dir).unwrap();
    list.into_iter().find(|c| c.name == name).unwrap().files.remove(0).1
}

/// Programs running, as the probe reports them.
struct Running(&'static [&'static str]);

impl Probe for Running {
    fn processes(&self) -> Vec<String> {
        self.0.iter().map(|p| p.to_lowercase()).collect()
    }
    fn wrapper(&self, _key: &str) -> bool {
        false
    }
    fn busy(&self, _key: &str) -> bool {
        false
    }
}

fn req(key: &str, snapshot: Option<&str>, target: &str, picks: Vec<Pick>) -> Request {
    Request {
        from: From { key: key.into(), snapshot: snapshot.map(String::from), install: None, found: None },
        target: target.into(),
        target_install: None,
        target_found: None,
        base: None,
        picks,
        new_slots: None,
    }
}

fn latest(ctx: &Ctx, key: &str) -> String {
    let mut list = ctx.cloud().unwrap().list_snapshots(key).unwrap();
    list.sort_by_key(|a| std::cmp::Reverse(a.created_at));
    list.into_iter().find(|s| s.trigger.is_mainline()).unwrap().id
}

#[test]
fn moves_unreal_saves_between_steam_and_xbox_by_save_class() {
    let tmp = tempfile::tempdir().unwrap();
    let cloud = tmp.path().join("cloud");
    fs::create_dir_all(&cloud).unwrap();
    device(tmp.path(), &cloud);

    // The Steam version: one file per slot, and Steam Cloud's marker.
    let steam_dir = tmp.path().join("Local").join("Game").join("Saved").join("SaveGames").join("76561190000000000");
    write(&steam_dir.join("DA_Main_RELEASE.sav"), &gvas::sample(MAIN, b"steam progress, chapter 5"));
    write(&steam_dir.join("DA_Screenshots.sav"), &gvas::sample(SHOTS, b"steam screenshots"));
    write(&steam_dir.join("DA_Settings_RELEASE.sav"), &gvas::sample(SETTINGS, b"steam settings"));
    write(&steam_dir.join("steam_autocloud.vdf"), b"\"steam_autocloud.vdf\"\n{\n}\n");
    let steam = add("game", &steam_dir);

    // The Xbox version: a container per slot, named its own way.
    let xbox_dir = tmp.path().join("Local").join("Packages").join(PACKAGE).join("SystemAppData").join("wgs").join(XBOX_USER);
    xbox_saves(
        &xbox_dir,
        &[
            ("DA_MS7", gvas::sample(MAIN, b"xbox progress, chapter 2")),
            ("DA_Screenshots", gvas::sample(SHOTS, b"xbox screenshots")),
            ("DA_Settings_PD_1", gvas::sample(SETTINGS, b"xbox settings")),
        ],
    );
    let xbox = add("game-xbox", &xbox_dir);
    let ctx = Ctx::load().unwrap();
    // The Xbox version's saves are kept in the cloud first.
    sync::backup_now(&ctx, &xbox, "").unwrap();
    let from_xbox = latest(&ctx, "game-xbox");

    // Steam (the saves on this PC now) → Xbox: each file to its class's slot.
    let to_xbox = req("game", None, "game-xbox", Vec::new());
    let plan = transfer::plan(&ctx, &to_xbox, &transfer::Nothing).unwrap();
    assert!(plan.to_xbox && plan.source.local);
    assert_eq!(plan.blockers, vec![]);
    assert_eq!(plan.keep, Keep::Cloud);
    let got: Vec<(&str, &str, By)> = plan.items.iter().map(|i| (i.from.as_str(), i.to.as_str(), i.by)).collect();
    assert_eq!(
        got,
        vec![
            ("DA_Main_RELEASE.sav", "DA_MS7", By::Class),
            ("DA_Screenshots.sav", "DA_Screenshots", By::Name),
            ("DA_Settings_RELEASE.sav", "DA_Settings_PD_1", By::Class)
        ]
    );
    assert_eq!(plan.items[0].class.as_deref(), Some("Game_SaveGame_C"));
    assert_eq!(plan.left.len(), 1);
    assert_eq!((plan.left[0].file.as_str(), plan.left[0].why), ("steam_autocloud.vdf", LeftWhy::StoreFile));
    assert_eq!(plan.slots.len(), 3);

    // The Xbox app running stops it, and nothing is written.
    let before = wgs::read_dir(&xbox_dir).unwrap();
    let plan = transfer::plan(&ctx, &to_xbox, &Running(&["XboxPcApp.exe"])).unwrap();
    assert_eq!(plan.blockers, vec![Blocker::XboxApp { process: transfer::XBOX_APP.into() }]);
    let r = transfer::run(&ctx, &to_xbox, &Running(&["XboxPcApp.exe"]));
    let f = r.failed.expect("stopped");
    assert!(f.unchanged && f.reason.contains("XboxPcApp.exe"), "{}", f.reason);
    assert_eq!(wgs::read_dir(&xbox_dir).unwrap(), before);

    // Closed: written into the containers, kept first, undoable.
    let r = transfer::run(&ctx, &to_xbox, &Running(&["explorer.exe"]));
    assert!(r.failed.is_none(), "{:?}", r.failed);
    assert!(matches!(r.outcome, Some(Outcome::Uploaded { .. })));
    assert_eq!(r.moved.len(), 3);
    assert!(r.undo);
    assert_eq!(slot(&xbox_dir, "DA_MS7"), gvas::sample(MAIN, b"steam progress, chapter 5"));
    assert_eq!(slot(&xbox_dir, "DA_Settings_PD_1"), gvas::sample(SETTINGS, b"steam settings"));
    let ctx = Ctx::load().unwrap();
    let xbox = config::load().unwrap().game("game-xbox").unwrap().clone();
    sync::undo(&ctx, &xbox).unwrap();
    assert_eq!(slot(&xbox_dir, "DA_MS7"), gvas::sample(MAIN, b"xbox progress, chapter 2"));

    // Xbox (a version in the cloud) → Steam: the containers' files go onto
    // Steam's files of the same class; nothing named after a container is added.
    let back = req("game-xbox", Some(&from_xbox), "game", Vec::new());
    let plan = transfer::plan(&ctx, &back, &transfer::Nothing).unwrap();
    assert!(plan.from_xbox && !plan.source.local);
    assert_eq!(plan.blockers, vec![]);
    let got: Vec<(&str, By)> = plan.items.iter().map(|i| (i.from.as_str(), i.by)).collect();
    assert_eq!(got, vec![("DA_MS7", By::Class), ("DA_Screenshots.sav", By::Name), ("DA_Settings_PD_1", By::Class)]);
    assert!(plan.items.iter().all(|i| i.replaces));
    let r = transfer::run(&ctx, &back, &transfer::Nothing);
    assert!(r.failed.is_none(), "{:?}", r.failed);
    assert_eq!(fs::read(steam_dir.join("DA_Main_RELEASE.sav")).unwrap(), gvas::sample(MAIN, b"xbox progress, chapter 2"));
    assert!(!steam_dir.join("DA_MS7").exists() && !steam_dir.join("DA_MS7.sav").exists());
    let _ = steam;

    // Two Xbox slots of one class: the user picks; until then it's blocked.
    xbox_saves(
        &xbox_dir,
        &[("DA_MS7", gvas::sample(MAIN, b"slot a")), ("DA_MS8", gvas::sample(MAIN, b"slot b")), ("DA_Settings_PD_1", gvas::sample(SETTINGS, b"xbox settings"))],
    );
    write(&steam_dir.join("DA_Main_RELEASE.sav"), &gvas::sample(MAIN, b"steam again"));
    let ctx = Ctx::load().unwrap();
    let plan = transfer::plan(&ctx, &to_xbox, &transfer::Nothing).unwrap();
    assert_eq!(plan.open.len(), 1);
    assert_eq!(plan.open[0].from, "DA_Main_RELEASE.sav");
    assert_eq!(plan.open[0].choices, vec!["DA_MS7 / Data".to_string(), "DA_MS8 / Data".to_string()]);
    assert!(plan.blockers.contains(&Blocker::Pick { count: 1 }));
    // No screenshots slot on this Xbox: that file stays behind.
    assert!(plan.left.iter().any(|l| l.file == "DA_Screenshots.sav" && l.why == LeftWhy::NoSlot));
    assert!(transfer::run(&ctx, &to_xbox, &transfer::Nothing).failed.is_some());
    let picked = req("game", None, "game-xbox", vec![Pick { from: "DA_Main_RELEASE.sav".into(), to: Some("DA_MS8 / Data".into()) }]);
    let plan = transfer::plan(&ctx, &picked, &transfer::Nothing).unwrap();
    assert_eq!(plan.blockers, vec![]);
    assert!(plan.items.iter().any(|i| i.to == "DA_MS8" && i.by == By::Picked));
    let r = transfer::run(&ctx, &picked, &transfer::Nothing);
    assert!(r.failed.is_none(), "{:?}", r.failed);
    assert_eq!(slot(&xbox_dir, "DA_MS8"), gvas::sample(MAIN, b"steam again"));
    assert_eq!(slot(&xbox_dir, "DA_MS7"), gvas::sample(MAIN, b"slot a"));
    // Left out by the user: stays behind.
    let skip = req("game", None, "game-xbox", vec![Pick { from: "DA_Main_RELEASE.sav".into(), to: None }]);
    let plan = transfer::plan(&ctx, &skip, &transfer::Nothing).unwrap();
    assert!(plan.left.iter().any(|l| l.file == "DA_Main_RELEASE.sav" && l.why == LeftWhy::Skipped));

    // A save the Xbox version has no slot for: offered for a new slot,
    // written only when asked (experimental), named like the others.
    xbox_saves(&xbox_dir, &[("DA_MS7", gvas::sample(MAIN, b"xbox main")), ("DA_Settings_PD_1", gvas::sample(SETTINGS, b"xbox settings"))]);
    write(&steam_dir.join("DA_Main_RELEASE.sav"), &gvas::sample(MAIN, b"steam main"));
    write(&steam_dir.join("DA_Screenshots.sav"), &gvas::sample(SHOTS, b"steam screenshots"));
    let ctx = Ctx::load().unwrap();
    let plan = transfer::plan(&ctx, &to_xbox, &transfer::Nothing).unwrap();
    assert_eq!(plan.new_slots, vec!["DA_Screenshots.sav".to_string()]);
    assert!(plan.left.iter().any(|l| l.file == "DA_Screenshots.sav" && l.why == LeftWhy::NoSlot));
    let fresh = Request { new_slots: Some(true), ..to_xbox.clone() };
    let plan = transfer::plan(&ctx, &fresh, &transfer::Nothing).unwrap();
    assert!(plan.items.iter().any(|i| i.from == "DA_Screenshots.sav" && i.by == By::New && !i.replaces), "{:?}", plan.items);
    assert!(plan.new_slots.is_empty());
    let r = transfer::run(&ctx, &fresh, &transfer::Nothing);
    assert!(r.failed.is_none(), "{:?}", r.failed);
    let (idx, _) = wgs::read_dir(&xbox_dir).unwrap();
    let made = idx.entries.iter().find(|e| e.name == "DA_Screenshots").expect("a new container named like its file");
    assert_eq!((made.state, made.etag.as_str()), (wgs::STATE_CREATED, ""));
    assert_eq!(slot(&xbox_dir, "DA_Screenshots"), gvas::sample(SHOTS, b"steam screenshots"));
    assert_eq!(slot(&xbox_dir, "DA_MS7"), gvas::sample(MAIN, b"steam main"));

    // An Xbox version that never saved: no slots, play it once.
    xbox_saves(&xbox_dir, &[]);
    let ctx = Ctx::load().unwrap();
    let plan = transfer::plan(&ctx, &to_xbox, &transfer::Nothing).unwrap();
    assert!(plan.blockers.iter().any(|b| matches!(b, Blocker::NoSlots { .. })), "{:?}", plan.blockers);
    assert!(plan.items.is_empty());
    let plan = transfer::plan(&ctx, &Request { new_slots: Some(true), ..to_xbox.clone() }, &transfer::Nothing).unwrap();
    assert!(plan.items.is_empty() && plan.new_slots.is_empty(), "nothing to name a new slot after");
}
