//! End-to-end sync scenarios with two simulated devices sharing a local-folder
//! "cloud". One test at a time ([`HOME`]), because the data directory is
//! chosen through an environment variable.

use chrono::{Duration, Utc};
use ludonimbus_core::cloud::line::{load, LineCache, LineView};
use ludonimbus_core::cloud::retention::{plan, Policy, Reason};
use ludonimbus_core::cloud::v2::{self, Manifest};
use ludonimbus_core::config::{self, AppConfig, CloudConfig, GameEntry};
use ludonimbus_core::snapshot::Trigger;
use ludonimbus_core::sync::{self, Ctx, Outcome, Resolution, Status};
use ludonimbus_core::{games, state};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

/// Held by the test that runs: the data directory is the process's.
static HOME: Mutex<()> = Mutex::new(());

struct Device {
    home: PathBuf,
}

impl Device {
    fn activate(&self) {
        std::env::set_var("LUDONIMBUS_HOME", &self.home);
    }
}

fn setup_device(root: &Path, name: &str, cloud: &Path, game_dir: &Path) -> Device {
    let home = root.join(format!("home-{name}"));
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(game_dir).unwrap();
    fs::write(game_dir.join("game.exe"), b"exe").unwrap();
    let dev = Device { home };
    dev.activate();
    let mut cfg = AppConfig::default();
    cfg.device.name = name.to_string();
    cfg.cloud = CloudConfig::LocalFolder { path: cloud.to_path_buf() };
    cfg.games.push(GameEntry {
        key: "test-game".into(),
        name: "Test Game".into(),
        exe: Some(game_dir.join("game.exe")),
        saves: vec!["{install}/save/**".into()],
        exclude: vec!["{install}/save/cache/**".into()],
        auto_sync: true,
        ..Default::default()
    });
    config::update(|c| {
        *c = cfg.clone();
        Ok(())
    })
    .unwrap();
    dev
}

fn write_save(game_dir: &Path, slot: &str, content: &str) {
    let file = game_dir.join("save").join(slot);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, content).unwrap();
}

fn read_save(game_dir: &Path, slot: &str) -> String {
    fs::read_to_string(game_dir.join("save").join(slot)).unwrap_or_default()
}

fn run(trigger: Trigger) -> Outcome {
    let ctx = Ctx::load().unwrap();
    let game = ctx.game("test-game").unwrap();
    sync::sync(&ctx, &game, Resolution::Auto, trigger).unwrap()
}

fn status() -> Status {
    let ctx = Ctx::load().unwrap();
    let game = ctx.game("test-game").unwrap();
    sync::check(&ctx, &game).status
}

#[test]
fn two_devices_full_flow() {
    let _home = HOME.lock().unwrap_or_else(PoisonError::into_inner);
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let cloud = root.join("cloud");
    fs::create_dir_all(&cloud).unwrap();
    let game_a = root.join("pc-a").join("fefw-recomp-0.2.6");
    let game_b = root.join("pc-b").join("Games").join("fefw");

    let b = setup_device(root, "PC-B", &cloud, &game_b);
    let a = setup_device(root, "PC-A", &cloud, &game_a);

    // 1. First upload from A; cache files are excluded.
    a.activate();
    write_save(&game_a, "slot1.sav", "v1");
    write_save(&game_a, "cache/tmp.bin", "junk");
    assert_eq!(status(), Status::NotUploaded);
    assert!(matches!(run(Trigger::AutoExit), Outcome::Uploaded { .. }));
    assert!(matches!(run(Trigger::PreLaunch), Outcome::UpToDate));
    assert_eq!(status(), Status::Synced);

    // 2. B has no saves (fresh install) → pulls, into a different folder.
    b.activate();
    assert_eq!(status(), Status::CanRestore);
    assert!(matches!(run(Trigger::PreLaunch), Outcome::Pulled { .. }));
    assert_eq!(read_save(&game_b, "slot1.sav"), "v1");
    assert!(!game_b.join("save/cache/tmp.bin").exists());

    // 3. B plays → uploads v2.
    write_save(&game_b, "slot1.sav", "v2");
    assert_eq!(status(), Status::LocalChanged);
    assert!(matches!(run(Trigger::AutoExit), Outcome::Uploaded { .. }));

    // 4. A launches → cloud newer → pulls v2 (cache file untouched by restore).
    a.activate();
    assert_eq!(status(), Status::CloudNewer);
    assert!(matches!(run(Trigger::PreLaunch), Outcome::Pulled { .. }));
    assert_eq!(read_save(&game_a, "slot1.sav"), "v2");

    // 5. Conflict: both change. B uploads first, then A exits.
    b.activate();
    write_save(&game_b, "slot1.sav", "v3-from-b");
    assert!(matches!(run(Trigger::AutoExit), Outcome::Uploaded { .. }));
    a.activate();
    write_save(&game_a, "slot1.sav", "v3-from-a");
    assert!(matches!(run(Trigger::AutoExit), Outcome::Conflict { .. }));
    assert_eq!(status(), Status::Conflict);
    {
        // A's saves were preserved in the cloud as a conflict-keep snapshot.
        let ctx = Ctx::load().unwrap();
        let list = ctx.cloud().unwrap().list_snapshots("test-game").unwrap();
        assert!(list.iter().any(|s| s.trigger == Trigger::ConflictKeep));
        // Choose the cloud version.
        let game = ctx.game("test-game").unwrap();
        assert!(matches!(sync::sync(&ctx, &game, Resolution::UseCloud(None), Trigger::Manual).unwrap(), Outcome::Pulled { .. }));
    }
    assert_eq!(read_save(&game_a, "slot1.sav"), "v3-from-b");
    assert_eq!(status(), Status::Synced);
    assert!(state::game("test-game").conflict.is_none());

    // 6. Emulator update into a new folder without saves → relocate → pull.
    let game_a2 = root.join("pc-a").join("fefw-recomp-0.2.7");
    fs::create_dir_all(&game_a2).unwrap();
    fs::write(game_a2.join("game.exe"), b"exe").unwrap();
    games::set_exe("test-game", &game_a2.join("game.exe")).unwrap();
    // A synced saves before, and none are where the game looks now.
    assert_eq!(status(), Status::SavesMissing);
    assert!(matches!(run(Trigger::PreLaunch), Outcome::Pulled { .. }));
    assert_eq!(read_save(&game_a2, "slot1.sav"), "v3-from-b");

    // 7. Restore the very first version; it becomes the newest.
    let first_id = {
        let ctx = Ctx::load().unwrap();
        let list = ctx.cloud().unwrap().list_snapshots("test-game").unwrap();
        list.iter().find(|s| s.device_name == "PC-A" && s.trigger == Trigger::AutoExit).unwrap().id.clone()
    };
    {
        let ctx = Ctx::load().unwrap();
        let game = ctx.game("test-game").unwrap();
        assert!(matches!(sync::restore(&ctx, &game, &first_id).unwrap(), Outcome::Uploaded { .. }));
    }
    assert_eq!(read_save(&game_a2, "slot1.sav"), "v1");
    assert!(matches!(run(Trigger::PreLaunch), Outcome::UpToDate));

    // 8. Offline: cloud folder disappears → after playing, the snapshot is queued.
    let cloud_moved = root.join("cloud-offline");
    fs::rename(&cloud, &cloud_moved).unwrap();
    write_save(&game_a2, "slot1.sav", "v4-offline");
    assert!(matches!(run(Trigger::AutoExit), Outcome::Queued { .. }));
    assert_eq!(state::game("test-game").pending.len(), 1);
    fs::rename(&cloud_moved, &cloud).unwrap();
    assert!(matches!(run(Trigger::PreLaunch), Outcome::UpToDate));
    assert!(state::game("test-game").pending.is_empty());
    b.activate();
    assert!(matches!(run(Trigger::PreLaunch), Outcome::Pulled { .. }));
    assert_eq!(read_save(&game_b, "slot1.sav"), "v4-offline");

    // 9. Keeping the saves as they are: the cloud has this content already
    // (B just pulled it), so that version is kept under the name; nothing
    // new is uploaded.
    config::update(|c| {
        c.retention.keep_recent = 2;
        c.retention.keep_daily_days = 0;
        Ok(())
    })
    .unwrap();
    let count = || Ctx::load().unwrap().cloud().unwrap().list_snapshots("test-game").unwrap().len();
    let before = count();
    let kept = {
        let ctx = Ctx::load().unwrap();
        let game = ctx.game("test-game").unwrap();
        let Outcome::Uploaded { id } = sync::backup_now(&ctx, &game, "before boss").unwrap() else { panic!("kept") };
        id
    };
    assert_eq!(count(), before);
    assert_eq!(status(), Status::Synced);

    // Changed saves kept by hand are a new version, the newest, and kept
    // from the start.
    write_save(&game_b, "slot1.sav", "v5-by-hand");
    let by_hand = {
        let ctx = Ctx::load().unwrap();
        let game = ctx.game("test-game").unwrap();
        let Outcome::Uploaded { id } = sync::backup_now(&ctx, &game, "by hand").unwrap() else { panic!("uploaded") };
        id
    };
    assert_eq!(count(), before + 1);
    assert_eq!(status(), Status::Synced);

    // Old automatic versions are let go about once a day; kept ones stay.
    for i in 0..4 {
        write_save(&game_b, "slot1.sav", &format!("v5-{i}"));
        assert!(matches!(run(Trigger::AutoExit), Outcome::Uploaded { .. }));
    }
    state::update_game("test-game", |g| g.cleaned_at = Some(chrono::Utc::now() - chrono::Duration::days(2))).unwrap();
    write_save(&game_b, "slot1.sav", "v6");
    assert!(matches!(run(Trigger::AutoExit), Outcome::Uploaded { .. }));
    let ctx = Ctx::load().unwrap();
    let list = ctx.cloud().unwrap().list_snapshots("test-game").unwrap();
    let named = |id: &str| list.iter().find(|s| s.id == id).map(|s| (s.locked, s.comment.clone(), s.trigger));
    assert_eq!(named(&kept), Some((true, "before boss".to_string(), Trigger::AutoExit)));
    assert_eq!(named(&by_hand), Some((true, "by hand".to_string(), Trigger::Manual)));
    // So does the version the other device said it was at when it last
    // wrote its record: what it uploads next may be built on it.
    let devices = ctx.cloud().unwrap().list_devices().unwrap();
    let of_a = devices.iter().find(|d| d.name == "PC-A").and_then(|d| d.installs.first()).and_then(|i| i.synced.clone()).expect("PC-A says where it is");
    assert!(list.iter().any(|s| s.id == of_a && !s.locked), "{list:#?}");
    // Besides the newest two automatic versions stay those given up today:
    // what restoring the first version replaced (7), with the version made
    // then, which says so, and A's saves in the conflict (5).
    let autos: Vec<(&str, Trigger)> = list.iter().filter(|s| !s.locked && s.id != of_a).map(|s| (s.device_name.as_str(), s.trigger)).collect();
    let given_up = [("PC-B", Trigger::AutoExit), ("PC-A", Trigger::ConflictKeep), ("PC-A", Trigger::Restore)];
    assert_eq!(autos, [&given_up[..], &[("PC-B", Trigger::AutoExit); 2]].concat(), "{list:#?}");
    assert!(list.last().is_some_and(|s| s.head && !s.locked));

    // A is still at the version it uploaded offline, which B kept: it pulls
    // the newest without being asked anything.
    a.activate();
    assert_eq!(status(), Status::CloudNewer);
    assert!(matches!(run(Trigger::PreLaunch), Outcome::Pulled { .. }));
    assert_eq!(read_save(&game_a2, "slot1.sav"), "v6");
}

/// The versions beside the history, oldest first.
fn beside(ctx: &Ctx) -> Vec<String> {
    ctx.cloud().unwrap().list_snapshots("test-game").unwrap().into_iter().filter(|s| s.side).map(|s| s.id).collect()
}

/// The game's save line in the cloud.
const LINE: &str = "games/test-game/saves/main";

fn view(ctx: &Ctx) -> LineView {
    load(ctx.cloud().unwrap().files(), LINE, &mut LineCache::default()).unwrap()
}

/// What is in the cloud was changed by hand: what a device remembers of the
/// line, and the line's index, would still say how it was.
fn forget_the_line(dev: &Device) {
    Ctx::load().unwrap().cloud().unwrap().files().remove(&v2::index_path(LINE)).unwrap();
    fs::remove_dir_all(dev.home.join("lines")).unwrap();
}

/// As if version `id` had been made `days` ago.
fn age(dev: &Device, id: &str, days: i64) {
    let ctx = Ctx::load().unwrap();
    let files = ctx.cloud().unwrap().files();
    let path = v2::manifest_path(LINE, id);
    let mut m: Manifest = serde_json::from_slice(&files.read(&path).unwrap().unwrap()).unwrap();
    m.created_at = Utc::now() - Duration::days(days);
    files.write(&path, &serde_json::to_vec(&m).unwrap()).unwrap();
    forget_the_line(dev);
}

/// A conflict was left open for two days before the user picks the cloud's
/// saves: the ones here are beside the history already, and two of the 30
/// days that one stays are over. They are kept once more, for 30 days from
/// now on.
#[test]
fn saves_put_aside_a_while_ago_are_kept_anew_when_given_up() {
    let _home = HOME.lock().unwrap_or_else(PoisonError::into_inner);
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let cloud = root.join("cloud");
    fs::create_dir_all(&cloud).unwrap();
    let (game_a, game_b) = (root.join("pc-a"), root.join("pc-b"));
    let a = setup_device(root, "PC-A", &cloud, &game_a);
    write_save(&game_a, "slot1.sav", "v1");
    assert!(matches!(run(Trigger::AutoExit), Outcome::Uploaded { .. }));
    let _b = setup_device(root, "PC-B", &cloud, &game_b);
    assert!(matches!(run(Trigger::PreLaunch), Outcome::Pulled { .. }));
    write_save(&game_b, "slot1.sav", "from-b");
    let Outcome::Uploaded { id: of_b } = run(Trigger::AutoExit) else { panic!("B uploads") };

    a.activate();
    write_save(&game_a, "slot1.sav", "from-a");
    assert!(matches!(run(Trigger::AutoExit), Outcome::Conflict { .. }));
    let [before] = &beside(&Ctx::load().unwrap())[..] else { panic!("A's saves are put aside once") };
    age(&a, before, 2);

    let ctx = Ctx::load().unwrap();
    let game = ctx.game("test-game").unwrap();
    assert!(matches!(sync::sync(&ctx, &game, Resolution::UseCloud(None), Trigger::Manual).unwrap(), Outcome::Pulled { .. }));
    assert_eq!(read_save(&game_a, "slot1.sav"), "from-b");
    let list = ctx.cloud().unwrap().list_snapshots("test-game").unwrap();
    let [old, new] = &beside(&ctx)[..] else { panic!("one from two days ago and one from now: {list:#?}") };
    assert_eq!(old, before);
    let new_one = list.iter().find(|s| &s.id == new).unwrap();
    assert!(new_one.trigger == Trigger::PreRestore && Utc::now() - new_one.created_at < Duration::hours(1), "{new_one:#?}");
    assert_eq!((new_one.comment.as_str(), new_one.copied.as_str()), ("", ""), "the saves tab shows no copy of another version");
    // What B played is still the last of its day: the new one takes no place.
    let p = plan(&view(&ctx), &[], &Policy { keep_recent: 0, keep_daily_days: 30, device_days: 90 }, Utc::now());
    assert!(p.keep[&of_b].contains(&Reason::Daily), "{p:#?}");

    // Either can be restored.
    for id in [old, new] {
        sync::restore(&ctx, &game, id).unwrap();
        assert_eq!(read_save(&game_a, "slot1.sav"), "from-a");
        sync::restore(&ctx, &game, &of_b).unwrap();
        assert_eq!(read_save(&game_a, "slot1.sav"), "from-b");
    }
}

/// What A synced last was cleaned up while A was away. Whatever A then puts
/// in the place of B's newest saves, those were given up for it.
#[test]
fn what_is_replaced_counts_as_given_up_although_what_this_device_had_is_gone() {
    type Replaces = fn(&Ctx, &GameEntry, &Path, &str);
    let ways: [(&str, Replaces); 4] = [
        ("keeps its own", |ctx, game, _, _| {
            assert!(matches!(sync::sync(ctx, game, Resolution::UseLocal(None), Trigger::Manual).unwrap(), Outcome::Uploaded { .. }));
        }),
        ("restores an older one", |ctx, game, _, older| {
            sync::restore(ctx, game, older).unwrap();
        }),
        ("takes another line's", |ctx, game, _, _| {
            let other = sync::other_saves(ctx, game).unwrap();
            sync::take_from(ctx, game, &other[0].line, &other[0].snapshot.id).unwrap();
        }),
        ("converts another game's", |ctx, game, dir, _| {
            let change = || {
                write_save(dir, "slot1.sav", "converted");
                Ok(())
            };
            sync::apply_external(ctx, game, "", None, change).unwrap();
        }),
    ];
    let _home = HOME.lock().unwrap_or_else(PoisonError::into_inner);
    for (way, replaces) in ways {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let cloud = root.join("cloud");
        fs::create_dir_all(&cloud).unwrap();
        let (game_a, game_b) = (root.join("pc-a"), root.join("pc-b"));
        let a = setup_device(root, "PC-A", &cloud, &game_a);
        write_save(&game_a, "slot1.sav", "v1");
        let Outcome::Uploaded { id: had } = run(Trigger::AutoExit) else { panic!("A uploads") };
        let _b = setup_device(root, "PC-B", &cloud, &game_b);
        assert!(matches!(run(Trigger::PreLaunch), Outcome::Pulled { .. }));
        let [older, newest] = ["b1", "b2"].map(|save| {
            write_save(&game_b, "slot1.sav", save);
            let Outcome::Uploaded { id } = run(Trigger::AutoExit) else { panic!("B uploads") };
            id
        });
        // Another line, for A to take from.
        let ctx = Ctx::load().unwrap();
        sync::use_line(&ctx, &ctx.game("test-game").unwrap(), sync::LineChoice::Independent { name: None }).unwrap();

        a.activate();
        let ctx = Ctx::load().unwrap();
        ctx.cloud().unwrap().files().remove(&v2::manifest_path(LINE, &had)).unwrap();
        forget_the_line(&a);
        write_save(&game_a, "slot1.sav", "from-a");
        replaces(&ctx, &ctx.game("test-game").unwrap(), &game_a, &older);

        let p = plan(&view(&ctx), &[], &Policy { keep_recent: 0, keep_daily_days: 0, device_days: 90 }, Utc::now());
        assert!(p.keep.get(&newest).is_some_and(|why| why.contains(&Reason::GivenUp)), "{way}: {p:#?}");
    }
}
