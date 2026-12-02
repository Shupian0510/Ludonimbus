//! Majora's Mask between Zelda 64: Recompiled and Project64
//! (rules/games/zelda-majoras-mask.yaml, crates/core/src/convert/n64.rs): the
//! two are one game in the library; the recompilation's FlashRAM (one
//! `<game id>.bin`, the N64's byte order) goes into Project64's
//! `ZELDA MAJORA'S MASK.fla` with every 32-bit word reversed, and back,
//! where it takes the name of the recompilation's own save file. A
//! temporary data folder and cloud only.

use ludonimbus_core::config::{self, AppConfig, CloudConfig, GameEntry};
use ludonimbus_core::sync::{self, Ctx, Outcome};
use ludonimbus_core::{savelib, transfer};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

const FLASH: usize = 0x20000;

fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn add(g: GameEntry) -> GameEntry {
    config::update(|c| {
        c.games.push(g.clone());
        Ok(())
    })
    .unwrap();
    g
}

fn swap32(data: &[u8]) -> Vec<u8> {
    data.chunks(4).flat_map(|w| w.iter().rev().copied()).collect()
}

/// An erased FlashRAM with some progress at the start.
fn flash(seed: u8) -> Vec<u8> {
    let mut f = vec![0xFF; FLASH];
    for (i, b) in f.iter_mut().take(0x1000).enumerate() {
        *b = (i as u8).wrapping_mul(13).wrapping_add(seed);
    }
    f
}

fn newest(ctx: &Ctx, key: &str) -> String {
    let mut list = ctx.cloud().unwrap().list_snapshots(key).unwrap();
    list.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.id.cmp(&a.id)));
    list.into_iter().find(|s| s.trigger.is_mainline()).unwrap().id
}

#[test]
fn majoras_mask_between_the_recompilation_and_project64() {
    let tmp = tempfile::tempdir().unwrap();
    let cloud = tmp.path().join("cloud");
    fs::create_dir_all(&cloud).unwrap();
    std::env::set_var("LUDONIMBUS_HOME", tmp.path().join("home"));
    config::update(|c| {
        *c = AppConfig::default();
        c.device.id = "d-pc".into();
        c.device.name = "PC".into();
        c.cloud = CloudConfig::LocalFolder { path: cloud.clone() };
        Ok(())
    })
    .unwrap();

    // The recompilation's save, and Project64 with an older save of the game
    // (and another game's) in its shared Save folder.
    let local = tmp.path().join("Local");
    let recomp_saves = local.join("Zelda64Recompiled").join("saves");
    let progress = flash(7);
    write(&recomp_saves.join("mm.n64.us.1.0.bin"), &progress);
    let pj64 = tmp.path().join("Project64 3.0");
    let pj_saves = pj64.join("Save");
    write(&pj_saves.join("ZELDA MAJORA'S MASK.fla"), &swap32(&flash(99)));
    write(&pj_saves.join("SUPER MARIO 64.eep"), &[1; 0x200]);
    let recomp = add(GameEntry {
        key: "mm-recomp".into(),
        name: "The Legend of Zelda: Majora's Mask".into(),
        adapter: Some("zelda64recomp".into()),
        saves: vec!["{data}/Zelda64Recompiled/saves/**".into()],
        roots: BTreeMap::from([("data".to_string(), local.to_string_lossy().into_owned())]),
        auto_sync: true,
        ..Default::default()
    });
    let emulator = add(GameEntry {
        key: "mm-pj64".into(),
        name: "ZELDA MAJORA'S MASK".into(),
        adapter: Some("project64".into()),
        saves: vec!["{install}/Save/ZELDA MAJORA'S MASK.*".into()],
        roots: BTreeMap::from([("install".to_string(), pj64.to_string_lossy().into_owned())]),
        auto_sync: true,
        ..Default::default()
    });

    // One game in the library.
    let cfg = config::load().unwrap();
    assert_eq!((savelib::save_scope(&recomp), savelib::save_scope(&emulator)), ("zelda64recomp".to_string(), "n64".to_string()));
    let ctx = Ctx::load().unwrap();
    assert!(matches!(sync::backup_now(&ctx, &recomp, "").unwrap(), Outcome::Uploaded { .. }));
    assert!(matches!(sync::backup_now(&ctx, &emulator, "").unwrap(), Outcome::Uploaded { .. }));
    let listed = savelib::refresh(&cfg, ctx.cloud().unwrap()).unwrap();
    let fam = savelib::index(&cfg, &listed.games);
    assert_eq!(fam["mm-recomp"], fam["mm-pj64"], "one game");

    // Recompilation → Project64: converted, into the game's own .fla only.
    let ctx = Ctx::load().unwrap();
    let from = newest(&ctx, "mm-recomp");
    let plan = transfer::plan_version(&ctx, "mm-recomp", &from, "mm-pj64", None).unwrap();
    let conv = plan.conversion.clone().expect("a conversion");
    assert_eq!((conv.from.as_str(), conv.to.as_str(), conv.dropped.len()), ("N64Recomp", "Project64 / mupen64plus", 0));
    assert!(plan.blockers.is_empty(), "{:?}", plan.blockers);
    assert_eq!(plan.items.len(), 1);
    assert_eq!(Path::new(&plan.items[0].to), pj_saves.join("ZELDA MAJORA'S MASK.fla"));
    assert!(plan.items[0].replaces);
    assert!(matches!(transfer::apply(&ctx, "mm-recomp", &from, "mm-pj64", None).unwrap(), Outcome::Uploaded { .. }));
    assert_eq!(fs::read(pj_saves.join("ZELDA MAJORA'S MASK.fla")).unwrap(), swap32(&progress), "words reversed");
    assert_eq!(fs::read(pj_saves.join("SUPER MARIO 64.eep")).unwrap(), vec![1; 0x200], "another game's save stays");

    // Project64 → the recompilation: named after its own save file.
    write(&pj_saves.join("ZELDA MAJORA'S MASK.fla"), &swap32(&flash(42)));
    assert!(matches!(sync::backup_now(&ctx, &emulator, "").unwrap(), Outcome::Uploaded { .. }));
    let ctx = Ctx::load().unwrap();
    let from = newest(&ctx, "mm-pj64");
    let plan = transfer::plan_version(&ctx, "mm-pj64", &from, "mm-recomp", None).unwrap();
    assert_eq!(plan.conversion.as_ref().map(|c| c.to.as_str()), Some("N64Recomp"));
    assert_eq!(Path::new(&plan.items[0].to), recomp_saves.join("mm.n64.us.1.0.bin"));
    assert!(matches!(transfer::apply(&ctx, "mm-pj64", &from, "mm-recomp", None).unwrap(), Outcome::Uploaded { .. }));
    assert_eq!(fs::read(recomp_saves.join("mm.n64.us.1.0.bin")).unwrap(), flash(42));
}
