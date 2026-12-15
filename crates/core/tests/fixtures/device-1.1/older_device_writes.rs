//! What a device still on 1.1.1 does to what 1.2 adds to a game's record
//! in the cloud: the sync choices of the game page's 「同步」 row (`sync`)
//! and the saves converted by hand (`converted`). 1.1.1 doesn't know them;
//! when it writes the record again, for its own reasons, they must stay.
//! Run with the 1.1.1 code (see README.md), not compiled here.

use ludonimbus_core::config::{self, AppConfig, CloudConfig, GameEntry};
use ludonimbus_core::snapshot::Trigger;
use ludonimbus_core::sync::{self, Ctx, Outcome, Resolution};
use std::fs;
use std::path::Path;

const KEY: &str = "test-game";
const RECORD: &str = "library/test-game.json";

fn read(path: &Path) -> serde_json::Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn sync_now(trigger: Trigger) -> Outcome {
    let ctx = Ctx::load().unwrap();
    let game = ctx.game(KEY).unwrap();
    sync::sync(&ctx, &game, Resolution::Auto, trigger).unwrap()
}

#[test]
fn what_1_2_added_stays() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let (cloud, game) = (root.join("cloud"), root.join("game"));
    fs::create_dir_all(&cloud).unwrap();
    fs::create_dir_all(game.join("save")).unwrap();
    fs::write(game.join("game.exe"), b"exe").unwrap();
    std::env::set_var("LUDONIMBUS_HOME", root.join("home"));
    let mut cfg = AppConfig::default();
    cfg.device.name = "OLD-PC".into();
    cfg.cloud = CloudConfig::LocalFolder { path: cloud.clone() };
    cfg.games.push(GameEntry {
        key: KEY.into(),
        name: "Test Game".into(),
        exe: Some(game.join("game.exe")),
        saves: vec!["{install}/save/**".into()],
        auto_sync: true,
        ..Default::default()
    });
    config::update(|c| {
        *c = cfg.clone();
        Ok(())
    })
    .unwrap();
    fs::write(game.join("save/slot1.sav"), "v1").unwrap();
    let Outcome::Uploaded { id: v1 } = sync_now(Trigger::AutoExit) else { panic!("not uploaded") };

    // A device on 1.2 sets a sync choice and converts saves by hand: it
    // writes the record as every device does, as its next revision.
    let mut record = read(&cloud.join(RECORD));
    let line = record["lines"][0]["path"].as_str().unwrap().to_string();
    let added = serde_json::json!({
        "sync": [{ "def": "0000000000000000", "kind": "pc", "line": line, "from": { "path": line, "id": v1 }, "by": "NEW-PC", "at": "2026-12-01T00:00:00Z" }],
        "converted": [{ "from": "pc", "to": "nx", "by": "NEW-PC", "at": "2026-12-01T00:00:00Z" }],
    });
    for (k, v) in added.as_object().unwrap() {
        record[k] = v.clone();
    }
    record["rev"] = serde_json::json!(record["rev"].as_u64().unwrap() + 1);
    record["updatedAt"] = serde_json::json!(chrono::Utc::now());
    record["updatedBy"] = serde_json::json!("d-new-pc");
    fs::write(cloud.join(RECORD), serde_json::to_vec(&record).unwrap()).unwrap();

    // 1.1.1 writes the record again: a favourite, online auto-sync, an upload.
    let ctx = Ctx::load().unwrap();
    ludonimbus_core::shelf::set(&ctx, &[KEY.to_string()], ludonimbus_core::shelf::FAVORITE, true).unwrap();
    let ctx = Ctx::load().unwrap();
    sync::auto::set(&ctx, &ctx.game(KEY).unwrap(), true).unwrap();
    fs::write(game.join("save/slot1.sav"), "v2").unwrap();
    assert!(matches!(sync_now(Trigger::AutoExit), Outcome::Uploaded { .. }));

    let after = read(&cloud.join(RECORD));
    println!("{}", serde_json::to_string_pretty(&after).unwrap());
    assert!(after["rev"].as_u64().unwrap() > record["rev"].as_u64().unwrap(), "1.1.1 wrote the record");
    assert_eq!(after["tags"], serde_json::json!(["favorite"]));
    assert_eq!(after["lines"][0]["auto"]["on"], true);
    assert_eq!((&after["sync"], &after["converted"]), (&added["sync"], &added["converted"]), "what 1.2 added is still there");
}
