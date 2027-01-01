//! Pre-launch conflict against a queued snapshot on a brand-new cloud (#416).
//!
//! When the cloud has not yet been initialized, pre-launch skips flushing the
//! upload queue to keep launching fast, while still comparing local saves
//! against the view that includes queued snapshots. Recording the resulting
//! conflict must resolve the candidate summary from that combined view rather
//! than failing with "This version wasn't found in the cloud".

use ludonimbus_core::config::{self, AppConfig, CloudConfig, GameEntry};
use ludonimbus_core::games;
use ludonimbus_core::snapshot::Trigger;
use ludonimbus_core::sync::{self, Ctx, Outcome, Resolution};
use std::fs;
use std::path::Path;

fn write_save(game_dir: &Path, content: &str) {
    let file = game_dir.join("save").join("slot1.sav");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, content).unwrap();
}

fn read_save(game_dir: &Path) -> String {
    fs::read_to_string(game_dir.join("save").join("slot1.sav")).unwrap_or_default()
}

fn make_game(game_dir: &Path) -> GameEntry {
    GameEntry {
        key: "test-game".into(),
        name: "Test Game".into(),
        exe: Some(game_dir.join("game.exe")),
        saves: vec!["{install}/save/**".into()],
        auto_sync: true,
        ..Default::default()
    }
}

#[test]
fn pre_launch_conflict_with_queued_version_on_fresh_cloud() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let home = root.join("home");
    let cloud = root.join("cloud");
    let cloud_offline = root.join("cloud-offline");
    let game_dir = root.join("game");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&cloud).unwrap();
    fs::create_dir_all(&game_dir).unwrap();
    fs::write(game_dir.join("game.exe"), b"exe").unwrap();
    std::env::set_var("LUDONIMBUS_HOME", &home);

    let mut cfg = AppConfig::default();
    cfg.device.name = "PC-A".into();
    cfg.cloud = CloudConfig::LocalFolder { path: cloud.clone() };
    cfg.games.push(make_game(&game_dir));
    config::update(|c| {
        *c = cfg.clone();
        Ok(())
    })
    .unwrap();

    // 1. Go offline before the fresh cloud has any saves, play session 1, and queue it.
    fs::rename(&cloud, &cloud_offline).unwrap();
    write_save(&game_dir, "session-1");
    let queued_id = {
        let ctx = Ctx::load().unwrap();
        let game = ctx.game("test-game").unwrap();
        match sync::sync(&ctx, &game, Resolution::Auto, Trigger::AutoExit).unwrap() {
            Outcome::Queued { id, .. } => id,
            other => panic!("expected Queued, got {other:?}"),
        }
    };

    // 2. Remove the game from the library and add it back, then play session 2 offline.
    games::remove("test-game").unwrap();
    config::update(|c| {
        c.games.push(make_game(&game_dir));
        Ok(())
    })
    .unwrap();
    write_save(&game_dir, "session-2");

    // 3. Reconnect to the brand-new cloud and launch from Ludonimbus.
    fs::rename(&cloud_offline, &cloud).unwrap();
    let pre_launch = {
        let ctx = Ctx::load().unwrap();
        let game = ctx.game("test-game").unwrap();
        sync::sync(&ctx, &game, Resolution::Auto, Trigger::PreLaunch)
    };
    let Outcome::Conflict { cloud: shown, .. } = pre_launch.expect("pre-launch should report a conflict instead of failing") else {
        panic!("expected Outcome::Conflict");
    };
    assert_eq!(shown.id, queued_id);
    assert_eq!(shown.device_name, "PC-A");

    // 4. Choosing the queued version on the next sync uploads it first and restores session 1.
    let resolved = {
        let ctx = Ctx::load().unwrap();
        let game = ctx.game("test-game").unwrap();
        sync::sync(&ctx, &game, Resolution::UseCloud(None), Trigger::SyncNow).unwrap()
    };
    assert!(matches!(resolved, Outcome::Pulled { .. }));
    assert_eq!(read_save(&game_dir), "session-1");
}
