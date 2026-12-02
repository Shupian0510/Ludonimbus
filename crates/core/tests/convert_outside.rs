//! 「存档转换」 into a game outside the library: the saves are written, what
//! the game had is kept on this PC (not in the cloud) and can be put back;
//! and the scratch configuration that works out such a game's entry leaves
//! the real one as it was.

use ludonimbus_core::config::{self, AppConfig, CloudConfig, GameEntry};
use ludonimbus_core::sync::Ctx;
use ludonimbus_core::transfer::{self, From, Keep, Probe, Request};
use ludonimbus_core::{discover, installs, keephere};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn entry(key: &str, root: &Path) -> GameEntry {
    GameEntry {
        key: key.into(),
        name: "Example Game".into(),
        saves: vec!["{data}/**".into()],
        roots: BTreeMap::from([("data".to_string(), root.to_string_lossy().into_owned())]),
        auto_sync: true,
        ..Default::default()
    }
}

struct Idle;

impl Probe for Idle {
    fn processes(&self) -> Vec<String> {
        Vec::new()
    }
    fn wrapper(&self, _key: &str) -> bool {
        false
    }
    fn busy(&self, _key: &str) -> bool {
        false
    }
}

#[test]
fn converts_into_a_game_outside_the_library_and_takes_it_back() {
    let tmp = tempfile::tempdir().unwrap();
    std::env::set_var("LUDONIMBUS_HOME", tmp.path().join("home"));
    let cloud = tmp.path().join("cloud");
    let (src_dir, dst_dir) = (tmp.path().join("src"), tmp.path().join("dst"));
    write(&src_dir.join("Slot1.sav"), b"progress from the other store");
    write(&dst_dir.join("Slot1.sav"), b"what the Steam version had");
    let mut cfg = AppConfig::default();
    cfg.device.id = "d-a".into();
    cfg.device.name = "PC-a".into();
    cfg.cloud = CloudConfig::LocalFolder { path: cloud.clone() };
    cfg.games.push(entry("source", &src_dir));
    config::update(|c| {
        *c = cfg.clone();
        Ok(())
    })
    .unwrap();

    // The scratch copy: an entry added there is in the copy, never in the file.
    let (_, copy) = config::scratch(|| {
        config::update(|c| {
            c.games.push(entry("scratch-only", &dst_dir));
            Ok(())
        })
    })
    .unwrap();
    assert!(copy.game("scratch-only").is_some());
    assert!(config::load().unwrap().game("scratch-only").is_none());

    // A version outside the library, as `prepare` makes it: an entry of the context only.
    let outside = entry(&format!("{}steam:1", installs::OUTSIDE), &dst_dir);
    let ctx = Ctx::load().unwrap().with_game(outside.clone());
    let req = Request {
        from: From { key: "source".into(), snapshot: None, install: None, found: None },
        target: outside.key.clone(),
        target_install: None,
        target_found: None,
        base: None,
        picks: Vec::new(),
        new_slots: None,
    };

    let plan = transfer::plan(&ctx, &req, &Idle).unwrap();
    assert_eq!(plan.keep, Keep::Here, "its saves are kept on this PC");
    assert!(plan.blockers.is_empty(), "{:?}", plan.blockers);

    let report = transfer::run(&ctx, &req, &Idle);
    assert!(report.failed.is_none(), "{:?}", report.failed);
    let id = report.kept.clone().expect("what it had is kept");
    assert_eq!(fs::read(dst_dir.join("Slot1.sav")).unwrap(), b"progress from the other store");
    // Nothing went to the cloud for it, and it isn't in the library.
    assert!(!cloud.join("games").join(&outside.key).exists());
    assert!(config::load().unwrap().game(&outside.key).is_none());

    let kept = keephere::list();
    assert!(kept.iter().any(|k| k.id == id && !k.undone));
    assert_eq!(keephere::undo(&id).unwrap(), "Example Game");
    assert_eq!(fs::read(dst_dir.join("Slot1.sav")).unwrap(), b"what the Steam version had");
    assert!(keephere::list().iter().any(|k| k.id == id && k.undone));

    // A game the scan found that the library doesn't have (an emulator's
    // game, a Steam shortcut…): `prepare` makes its entry the way adding it
    // would, in the scratch copy, and the real configuration stays as it was.
    let found = discover::Found {
        id: "folder:example".into(),
        name: "Example Game".into(),
        source: "folder".into(),
        install: Some(dst_dir.to_string_lossy().into_owned()),
        saves: vec!["{install}/**".into()],
        ..Default::default()
    };
    let req = Request { target: String::new(), target_found: Some(found), ..req };
    let (ctx, req) = transfer::prepare(Ctx::load().unwrap(), &req).unwrap();
    assert_eq!(req.target, format!("{}folder:example", installs::OUTSIDE));
    assert_eq!(config::load().unwrap().games.len(), 1, "nothing was added");
    let report = transfer::run(&ctx, &req, &Idle);
    assert!(report.failed.is_none(), "{:?}", report.failed);
    assert!(report.kept.is_some(), "what it had is kept on this PC");
    assert_eq!(fs::read(dst_dir.join("Slot1.sav")).unwrap(), b"progress from the other store");
    assert_eq!(config::load().unwrap().games.len(), 1);
}
