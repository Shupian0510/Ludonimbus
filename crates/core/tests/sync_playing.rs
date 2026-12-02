//! The saves of a game that is being played, uploaded as they are
//! (`sync::checkpoint`): another device has them before the game is quit. It
//! only reads the saves and only adds a version; what is left to decide waits
//! for the sync after the game, which is still owed. The versions of one
//! session but the last are let go at its end.
//!
//! One test, because the data directory is chosen through an environment
//! variable.

use ludonimbus_core::config::{self, AppConfig, CloudConfig, GameEntry, StoreLink, StoreMode};
use ludonimbus_core::played::Sitting;
use ludonimbus_core::playtime::{self, Via};
use ludonimbus_core::snapshot::Trigger;
use ludonimbus_core::sync::{self, Ctx, Kept, Outcome, Resolution, Status, Terms};
use ludonimbus_core::{catchup, checkpoints, paths, state};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Any save is done being written.
const NOW: Terms = Terms { quiet: Duration::ZERO, largest: u64::MAX };

struct Device {
    home: PathBuf,
    saves: PathBuf,
    cloud: PathBuf,
}

impl Device {
    fn new(root: &Path, cloud: &Path, name: &str, store: Option<StoreLink>) -> Device {
        let dev = Device { home: root.join(format!("home-{name}")), saves: root.join(format!("saves-{name}")), cloud: cloud.to_path_buf() };
        fs::create_dir_all(&dev.home).unwrap();
        fs::create_dir_all(&dev.saves).unwrap();
        dev.activate();
        let mut cfg = AppConfig::default();
        cfg.device.name = name.to_string();
        cfg.cloud = CloudConfig::LocalFolder { path: cloud.to_path_buf() };
        cfg.games.push(GameEntry {
            key: "tale".into(),
            name: "Tale".into(),
            saves: vec!["{data}/**".into()],
            roots: [("data".to_string(), dev.saves.to_string_lossy().into_owned())].into(),
            game: Some("tale".into()),
            auto_sync: true,
            store,
            ..Default::default()
        });
        config::update(|c| {
            *c = cfg.clone();
            Ok(())
        })
        .unwrap();
        dev
    }

    fn activate(&self) {
        std::env::set_var("LUDONIMBUS_HOME", &self.home);
    }

    fn ctx(&self) -> Ctx {
        self.activate();
        Ctx::load().unwrap()
    }

    /// The save, written a minute ago.
    fn write(&self, content: &str) {
        let file = self.saves.join("slot1.sav");
        fs::write(&file, content).unwrap();
        let before = SystemTime::now() - Duration::from_secs(60);
        fs::File::options().write(true).open(&file).unwrap().set_modified(before).unwrap();
    }

    fn read(&self) -> String {
        fs::read_to_string(self.saves.join("slot1.sav")).unwrap_or_default()
    }

    fn sync(&self, trigger: Trigger) -> Outcome {
        let ctx = self.ctx();
        sync::sync(&ctx, &ctx.game("tale").unwrap(), Resolution::Auto, trigger).unwrap()
    }

    fn checkpoint_by(&self, terms: Terms, sitting: Option<&Sitting>) -> Kept {
        let ctx = self.ctx();
        sync::checkpoint(&ctx, &ctx.game("tale").unwrap(), terms, sitting).unwrap().kept
    }

    fn checkpoint(&self) -> Kept {
        self.checkpoint_by(NOW, None)
    }

    fn status(&self) -> Status {
        let ctx = self.ctx();
        sync::check(&ctx, &ctx.game("tale").unwrap()).status
    }

    /// How many of the versions in the cloud were made after the game, and
    /// how many while it was played.
    fn made(&self) -> (usize, usize) {
        let ctx = self.ctx();
        let all = ctx.cloud().unwrap().list_snapshots("tale").unwrap();
        let of = |t: Trigger| all.iter().filter(|s| s.trigger == t).count();
        (of(Trigger::AutoExit), of(Trigger::Playing))
    }

    fn reach(&self, cloud: &Path) {
        self.activate();
        config::update(|c| {
            c.cloud = CloudConfig::LocalFolder { path: cloud.to_path_buf() };
            Ok(())
        })
        .unwrap();
    }
}

fn uploaded(o: Outcome) {
    assert!(matches!(o, Outcome::Uploaded { .. }), "expected an upload, got {o:?}");
}

#[test]
fn uploaded_while_it_is_played() {
    let tmp = tempfile::tempdir().unwrap();
    before_it_is_quit(&tmp.path().join("one"));
    only_the_last_of_a_session_stays(&tmp.path().join("two"));
    beside_steam_cloud(&tmp.path().join("three"));
    a_cloud_nobody_used_and_one_of_0_6(&tmp.path().join("four"));
}

/// The first game of a new cloud can be uploaded while it runs; a cloud that
/// has to be upgraded first waits until it has ended.
fn a_cloud_nobody_used_and_one_of_0_6(root: &Path) {
    let cloud = root.join("cloud");
    fs::create_dir_all(&cloud).unwrap();
    let a = Device::new(root, &cloud, "Deck", None);
    a.write("v1");
    assert_eq!(a.checkpoint(), Kept::Uploaded);
    assert_eq!(a.made(), (0, 1));
    // The other devices know the game from then on.
    assert_eq!(a.ctx().cloud().unwrap().library().unwrap().records.len(), 1);

    let old = root.join("cloud-of-0.6");
    fs::create_dir_all(old.join("games").join("celeste").join("snapshots")).unwrap();
    let b = Device::new(root, &old, "PC", None);
    b.write("v1");
    assert_eq!(b.checkpoint(), Kept::Later);
    uploaded(b.sync(Trigger::AutoExit));
    b.write("v2");
    assert_eq!(b.checkpoint(), Kept::Uploaded);
}

fn before_it_is_quit(root: &Path) {
    let cloud = root.join("cloud");
    fs::create_dir_all(&cloud).unwrap();
    let a = Device::new(root, &cloud, "Deck", None);
    let b = Device::new(root, &cloud, "PC", None);
    // No saves yet, then the ones the game has already synced.
    assert_eq!(a.checkpoint(), Kept::Unchanged);
    a.write("v1");
    uploaded(a.sync(Trigger::AutoExit));
    assert_eq!(a.checkpoint(), Kept::Unchanged);
    assert!(matches!(b.sync(Trigger::PreLaunch), Outcome::Pulled { .. }));

    // The game runs, and saved: the other device has it. The sync after the
    // game is still to come.
    a.activate();
    sync::owe_passive("tale").unwrap();
    a.write("v2");
    // It may still be writing; or it is too much for now.
    assert_eq!(a.checkpoint_by(Terms { quiet: Duration::from_secs(3600), ..NOW }, None), Kept::Writing);
    assert_eq!(a.checkpoint_by(Terms { largest: 1, ..NOW }, None), Kept::Later);
    assert_eq!(a.made(), (1, 0));
    // Played for an hour before, and for 20 minutes now, the device asleep
    // for eight hours in between.
    let ctx = a.ctx();
    let game = ctx.game("tale").unwrap();
    let now = chrono::Utc::now();
    let start = now - chrono::Duration::days(1);
    assert!(playtime::record(&ctx.cfg, &game, start, start + chrono::Duration::hours(1), Via::Direct).unwrap());
    let sitting = Sitting { since: now - chrono::Duration::minutes(8 * 60 + 20), asleep: chrono::Duration::hours(8) };
    assert_eq!(a.checkpoint_by(NOW, Some(&sitting)), Kept::Uploaded);
    let all = a.ctx().cloud().unwrap().list_snapshots("tale").unwrap();
    let played = all.iter().find(|s| s.trigger == Trigger::Playing).and_then(|s| s.playtime).unwrap();
    assert!((80 * 60..82 * 60).contains(&played), "{played}s");
    assert!(sync::is_owed("tale"));
    assert_eq!(a.checkpoint(), Kept::Unchanged);
    assert_eq!(b.status(), Status::CloudNewer);
    assert!(matches!(b.sync(Trigger::PreLaunch), Outcome::Pulled { .. }));
    assert_eq!(b.read(), "v2");

    // The other device played on meanwhile: nothing is decided here while
    // the game runs, and nothing written into its saves.
    b.write("v3 on the PC");
    uploaded(b.sync(Trigger::AutoExit));
    assert_eq!(a.checkpoint(), Kept::Unchanged, "the saves here didn't change");
    a.write("v3 on the Deck");
    assert_eq!(a.checkpoint(), Kept::Held);
    assert_eq!(a.read(), "v3 on the Deck");
    assert!(a.ctx().cloud().is_ok() && state::game("tale").conflict.is_none());
    // After the game it is a conflict for the user, as ever.
    assert!(matches!(sync::finish_owed(&a.ctx(), "tale").unwrap(), Some(Outcome::Conflict { .. })));
    assert!(!sync::is_owed("tale"));
    let ctx = a.ctx();
    uploaded(sync::sync(&ctx, &ctx.game("tale").unwrap(), Resolution::UseLocal(None), Trigger::SyncNow).unwrap());

    // The cloud can't be reached: nothing waits for it, the next look tries
    // again.
    let nowhere = root.join("not-a-folder");
    fs::write(&nowhere, b"x").unwrap();
    a.write("v4");
    a.reach(&nowhere);
    assert_eq!(a.checkpoint(), Kept::Offline);
    assert!(state::game("tale").pending.is_empty() && sync::pending_metas("tale").is_empty());
    a.reach(&a.cloud);
    ludonimbus_core::pause::pause().unwrap();
    assert_eq!(a.checkpoint(), Kept::Offline);
    ludonimbus_core::pause::resume().unwrap();
    assert_eq!(a.checkpoint(), Kept::Uploaded);

    // Its launch wrapper's own syncs come first.
    let marker = paths::running_dir().join("tale.json");
    let mid_game = || checkpoints::mid_game(&Ctx::load().unwrap().game("tale").unwrap());
    assert!(mid_game());
    for (phase, expected) in [("preLaunch", false), ("playing", true), ("uploading", false)] {
        catchup::write_marker(&marker, phase, None).unwrap();
        assert_eq!(mid_game(), expected, "{phase}");
    }
    fs::remove_file(&marker).unwrap();
    // The user asks: as soon as it isn't writing.
    a.write("v5");
    let ctx = a.ctx();
    assert_eq!(checkpoints::now(&ctx, &ctx.game("tale").unwrap(), None).unwrap(), Kept::Uploaded);
    assert_eq!(checkpoints::now(&ctx, &ctx.game("tale").unwrap(), None).unwrap(), Kept::Unchanged);
}

fn only_the_last_of_a_session_stays(root: &Path) {
    let cloud = root.join("cloud");
    fs::create_dir_all(&cloud).unwrap();
    let a = Device::new(root, &cloud, "Deck", None);
    use Trigger::AutoExit;
    a.write("v1");
    uploaded(a.sync(AutoExit));
    for v in ["v2", "v3", "v4"] {
        a.write(v);
        assert_eq!(a.checkpoint(), Kept::Uploaded);
    }
    assert_eq!(a.made(), (1, 3));
    // Saved once more before it was quit: that one says how it ended.
    a.write("v5");
    uploaded(a.sync(AutoExit));
    assert_eq!(a.made(), (2, 0));

    // Quit right after the last one was uploaded: it stays.
    for v in ["v6", "v7"] {
        a.write(v);
        assert_eq!(a.checkpoint(), Kept::Uploaded);
    }
    assert!(matches!(a.sync(AutoExit), Outcome::UpToDate));
    assert_eq!(a.made(), (2, 1));
    // And is let go of once the next session was played.
    a.write("v8");
    assert_eq!(a.checkpoint(), Kept::Uploaded);
    a.write("v9");
    uploaded(a.sync(AutoExit));
    assert_eq!(a.made(), (3, 0));
    // A restore is still possible from every version that stayed.
    let ctx = a.ctx();
    let game = ctx.game("tale").unwrap();
    let all = ctx.cloud().unwrap().list_snapshots("tale").unwrap();
    for s in &all {
        sync::restore(&ctx, &game, &s.id).unwrap();
        assert!(["v1", "v5", "v9"].contains(&a.read().as_str()), "{}", a.read());
    }
}

/// A game whose saves Steam Cloud keeps: only a history is made, also while
/// it is played, and whatever another device made.
fn beside_steam_cloud(root: &Path) {
    let cloud = root.join("cloud");
    fs::create_dir_all(&cloud).unwrap();
    let store = |account: &str| Some(StoreLink { account: account.into(), appid: 4_000_000_001, mode: StoreMode::Backup, ..Default::default() });
    let a = Device::new(root, &cloud, "Deck", store("1"));
    let b = Device::new(root, &cloud, "PC", store("1"));
    a.write("v1");
    uploaded(a.sync(Trigger::AutoExit));
    b.write("v1");
    b.sync(Trigger::AutoExit);
    b.write("v2 on the PC");
    uploaded(b.sync(Trigger::AutoExit));
    // Steam Cloud brought other saves here: the ones that count.
    a.write("v2 on the Deck");
    assert_eq!(a.checkpoint(), Kept::Uploaded);
    assert_eq!(a.made().1, 1);
    assert!(state::game("tale").conflict.is_none());
}
