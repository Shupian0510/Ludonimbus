//! Writes what a device keeps of its own after Ludonimbus 1.1.1 has been
//! used on it for a while, with the 1.1.1 code: the input of the tests of
//! what a later version makes of it (`tests/device_upgrade.rs`). Works in
//! the folder named by `LN_SAMPLE_ROOT` (a short neutral path, because
//! absolute paths end up in the configuration and the snapshots).

use ludonimbus_core::config::{
    self, AppConfig, ArtGame, CloudConfig, GameEntry, HandheldMode, OriginalShortcut, PlaytimeFix, PlaytimeLink, Retention, ScreenshotMode, SteamCollections,
    SteamLink, StoreLink, StoreMode,
};
use ludonimbus_core::snapshot::Trigger;
use ludonimbus_core::state;
use ludonimbus_core::sync::{self, Ctx, Outcome, Resolution};
use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

const VERSION: &str = "1.1.1";

fn activate(home: &Path) {
    std::env::set_var("LUDONIMBUS_HOME", home);
}

fn device(root: &Path, name: &str, games: Vec<GameEntry>) -> PathBuf {
    let home = root.join(format!("home-{name}"));
    fs::create_dir_all(&home).unwrap();
    activate(&home);
    let mut cfg = AppConfig::default();
    cfg.device.name = name.to_string();
    cfg.cloud = CloudConfig::LocalFolder { path: root.join("cloud") };
    cfg.games = games;
    config::update(|c| {
        *c = cfg.clone();
        Ok(())
    })
    .unwrap();
    home
}

fn game(key: &str, name: &str, dir: &Path, exe: &str) -> GameEntry {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join(exe), b"exe").unwrap();
    GameEntry { key: key.into(), name: name.into(), exe: Some(dir.join(exe)), saves: vec!["{install}/save/**".into()], auto_sync: true, ..Default::default() }
}

fn write(dir: &Path, rel: &str, content: &str) {
    let file = dir.join(rel);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, content).unwrap();
}

fn ctx_game(key: &str) -> (Ctx, GameEntry) {
    let ctx = Ctx::load().unwrap();
    let game = ctx.game(key).unwrap();
    // Snapshots a few milliseconds apart sort the same way everywhere.
    std::thread::sleep(std::time::Duration::from_millis(20));
    (ctx, game)
}

fn run(key: &str, trigger: Trigger) -> Outcome {
    let (ctx, game) = ctx_game(key);
    sync::sync(&ctx, &game, Resolution::Auto, trigger).unwrap()
}

fn uploaded(o: Outcome) -> String {
    match o {
        Outcome::Uploaded { id } => id,
        other => panic!("expected an upload, got {other:?}"),
    }
}

fn queued(o: Outcome) -> String {
    match o {
        Outcome::Queued { id, .. } => id,
        other => panic!("expected a version in the queue, got {other:?}"),
    }
}

/// The text of every file under `files/` in the zips that hold a version.
fn zip_files(zips: &[PathBuf]) -> BTreeMap<String, String> {
    let mut files = BTreeMap::new();
    for zip in zips {
        let mut archive = zip::ZipArchive::new(fs::File::open(zip).unwrap()).unwrap();
        for i in 0..archive.len() {
            let mut e = archive.by_index(i).unwrap();
            let Some(path) = e.name().strip_prefix("files/").map(str::to_string) else { continue };
            let mut text = String::new();
            e.read_to_string(&mut text).unwrap();
            files.insert(path, text);
        }
    }
    files
}

/// Every file under `dir` with its text, by its path relative to `dir`.
fn texts(dir: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for e in walkdir::WalkDir::new(dir).into_iter().flatten().filter(|e| e.file_type().is_file()) {
        let rel = e.path().strip_prefix(dir).unwrap().to_string_lossy().replace('\\', "/");
        out.insert(rel, fs::read_to_string(e.path()).unwrap_or_default());
    }
    out
}

#[test]
#[ignore]
fn make_sample() {
    let root = PathBuf::from(std::env::var("LN_SAMPLE_ROOT").expect("set LN_SAMPLE_ROOT"));
    assert!(!root.join("cloud").exists(), "the folder already holds a sample");
    let cloud = root.join("cloud");
    let away = root.join("cloud-away");
    fs::create_dir_all(&cloud).unwrap();
    let a = root.join("pc-a");
    let b = root.join("pc-b");

    // PC-B is only there to play on its own: a conflict on PC-A.
    let home_b = device(&root, "PC-B", vec![game("duel-game", "Duel Game", &b.join("duel-game"), "duel.exe")]);

    // PC-A, the device the sample is about. Its games as the user set them
    // up; the settings that change how it syncs are changed at the end.
    let test = game("test-game", "My Test Game", &a.join("test-game"), "game.exe");
    let test = GameEntry {
        title: Some("Test Game".into()),
        args: "-windowed".into(),
        work_dir: Some(a.join("test-game").join("bin")),
        install: Some(a.join("test-game")),
        exclude: vec!["{install}/save/cache/**".into()],
        wait_for: vec!["launcher.exe".into()],
        roots: BTreeMap::from([("cfg".to_string(), "{install}/cfg".to_string())]),
        upload_on_game_exit: Some(true),
        source: Some("Indie".into()),
        installed_by: Some("gog".into()),
        art_game: Some(ArtGame { id: 5000001, name: "Test Game".into() }),
        playtime_fix: PlaytimeFix {
            excluded: vec!["epic|account-1|test".into()],
            linked: vec![PlaytimeLink { source: "steam".into(), title: "3000000002".into() }],
            at: Some("2026-12-01T09:00:00Z".parse().unwrap()),
        },
        declined: vec!["0123456789abcdef".into()],
        ..test
    };
    let duel = game("duel-game", "Duel Game", &a.join("duel-game"), "duel.exe");
    // A title in Ludusavi's database and a location of the user's own.
    let lud = GameEntry {
        ludusavi_title: Some("Ludusavi Game".into()),
        saves: vec!["{install}/mods/**".into()],
        ludusavi_saves: vec!["{home}/.local/share/LudusaviGame/**".into()],
        ludusavi_from: Some("sample".into()),
        ..game("ludusavi-game", "Ludusavi Game", &a.join("ludusavi-game"), "lg.exe")
    };
    let off_dir = a.join("off-game");
    let off = GameEntry {
        auto_sync: false,
        steam: Some(SteamLink {
            account: "10000001".into(),
            appid: 3000000001,
            enabled: true,
            original: Some(OriginalShortcut {
                exe: format!("\"{}\"", off_dir.join("off.exe").display()),
                start_dir: format!("\"{}\"", off_dir.display()),
                launch_options: "-nolog".into(),
                icon: String::new(),
            }),
            created: true,
        }),
        ..game("off-game", "Off Game", &off_dir, "off.exe")
    };
    // A game Steam installed, whose saves Steam Cloud keeps.
    let store = GameEntry {
        store: Some(StoreLink { account: "10000001".into(), appid: 3000000002, mode: StoreMode::Backup, ..Default::default() }),
        ..game("steam-game", "Steam Game", &a.join("steam-game"), "sg.exe")
    };
    let home_a = device(&root, "PC-A", vec![test, duel, lud, off, store]);

    // ---- duel-game: both devices played from the same version ----
    activate(&home_a);
    write(&a.join("duel-game"), "save/slot.sav", "d1");
    uploaded(run("duel-game", Trigger::AutoExit));
    activate(&home_b);
    let (ctx, game_b) = ctx_game("duel-game");
    assert!(matches!(sync::sync(&ctx, &game_b, Resolution::UseCloud(None), Trigger::Manual).unwrap(), Outcome::Pulled { .. }));
    write(&b.join("duel-game"), "save/slot.sav", "d2-b");
    uploaded(run("duel-game", Trigger::AutoExit));
    activate(&home_a);
    write(&a.join("duel-game"), "save/slot.sav", "d2-a");
    assert!(matches!(run("duel-game", Trigger::AutoExit), Outcome::Conflict { .. }));

    // ---- test-game: uploaded and kept, then played with the cloud away ----
    write(&a.join("test-game"), "save/slot1.sav", "t1");
    write(&a.join("test-game"), "save/cache/tmp.bin", "junk");
    let t1 = uploaded(run("test-game", Trigger::AutoExit));
    {
        let (ctx, game) = ctx_game("test-game");
        sync::set_snapshot_flags(&ctx, &game, &t1, Some(true), Some("keep this".into())).unwrap();
    }
    fs::rename(&cloud, &away).unwrap();
    write(&a.join("test-game"), "save/slot1.sav", "t2");
    queued(run("test-game", Trigger::AutoExit));
    write(&a.join("test-game"), "save/slot1.sav", "t3");
    write(&a.join("test-game"), "save/slot2.sav", "second");
    queued(run("test-game", Trigger::AutoExit));
    {
        let (ctx, game) = ctx_game("test-game");
        queued(sync::backup_now(&ctx, &game, "before the boss").unwrap());
    }
    fs::rename(&away, &cloud).unwrap();

    // ---- every setting 1.1.1 has, changed from its default ----
    config::update(|c| {
        c.steam.root = Some(root.join("steam"));
        c.steam.account = Some("10000001".into());
        c.retention = Retention { keep_recent: 7, keep_daily_days: 5 };
        c.network_timeout_secs = 20;
        c.previous_cloud = Some(CloudConfig::LocalFolder { path: root.join("old-cloud") });
        c.language = "en".into();
        c.onboarding.done_at = Some("2026-11-20T08:00:00Z".parse().unwrap());
        c.onboarding.usage = vec!["emulators".into(), "multiDevice".into()];
        c.screenshots = ScreenshotMode::Upload;
        c.handheld = HandheldMode::Off;
        c.nx_lan = true;
        c.independent_saves = true;
        c.launch_wait_secs = 25;
        c.exit_wait_secs = 3;
        c.wait_for_upload = true;
        c.cloud_newer_notifications = false;
        c.steam_auto_backup = true;
        c.rule_updates = false;
        c.backup_while_playing = false;
        c.autostart_applied = true;
        c.platform_dirs = BTreeMap::from([("epic".to_string(), vec![root.join("epic-games")])]);
        c.steam_collections = SteamCollections { enabled: false, name: "My Library".into() };
        Ok(())
    })
    .unwrap();

    // ---- what 1.1.1 itself says about it ----
    let cfg = config::load().unwrap();
    let st = state::load();
    let mut pending = BTreeMap::new();
    for key in ["test-game"] {
        let list: Vec<serde_json::Value> = sync::pending_metas(key)
            .iter()
            .map(|m| {
                serde_json::json!({
                    "id": m.id,
                    "parent": m.parent,
                    "trigger": m.trigger,
                    "comment": m.comment,
                    "contentHash": m.content_hash,
                    "files": zip_files(&sync::pending_zips(key, &m.id)),
                })
            })
            .collect();
        pending.insert(key, list);
    }
    let ctx = Ctx::load().unwrap();
    let cloud_side = ctx.cloud().unwrap();
    let mut versions = BTreeMap::new();
    for key in ["test-game", "duel-game"] {
        let list: Vec<serde_json::Value> = cloud_side
            .list_snapshots(key)
            .unwrap()
            .into_iter()
            .map(|s| {
                serde_json::json!({ "id": s.id, "trigger": s.trigger, "deviceName": s.device_name, "contentHash": s.content_hash, "comment": s.comment, "locked": s.locked })
            })
            .collect();
        versions.insert(key, list);
    }
    let mut saves = BTreeMap::new();
    for key in ["test-game", "duel-game"] {
        saves.insert(key, texts(&a.join(key).join("save")));
    }
    let expected = serde_json::json!({
        "version": VERSION,
        "root": root,
        "device": cfg.device,
        "pending": pending,
        "state": st.games.iter().map(|(k, g)| (k.clone(), serde_json::json!({
            "lastSyncedId": g.last_synced_id,
            "pending": g.pending,
            "conflict": g.conflict.as_ref().map(|c| &c.cloud_id),
        }))).collect::<BTreeMap<_, _>>(),
        "cloud": versions,
        "saves": saves,
    });
    fs::write(root.join("expected.json"), serde_json::to_vec_pretty(&expected).unwrap()).unwrap();
}
