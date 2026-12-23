//! Online auto-sync (`sync/auto.rs`): turned on for a save line from any
//! device on it, a game takes the other devices' newer versions in the
//! background, but only when they simply continue its saves. The others
//! notice an upload by one listing of `devices/`.
//!
//! One test, because the data directory is chosen through an environment
//! variable.

use ludonimbus_core::config::{self, AppConfig, CloudConfig, GameEntry};
use ludonimbus_core::snapshot::Trigger;
use ludonimbus_core::standing::{Comes, Standing};
use ludonimbus_core::state;
use ludonimbus_core::sync::auto::{self, Doorbell};
use ludonimbus_core::sync::{self, Ctx, Outcome, Resolution, Skip, Status};
use std::fs;
use std::path::{Path, PathBuf};

/// A device with one game installed in `install`.
struct Device {
    home: PathBuf,
    install: PathBuf,
    key: String,
}

impl Device {
    fn new(root: &Path, cloud: &Path, name: &str, install: PathBuf) -> Device {
        let home = root.join(format!("home-{name}"));
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&install).unwrap();
        fs::write(install.join("game.exe"), b"exe").unwrap();
        let dev = Device { home, install, key: "tale".to_string() };
        dev.activate();
        let mut cfg = AppConfig::default();
        cfg.device.id = format!("d-{}", name.to_lowercase());
        cfg.device.name = name.to_string();
        cfg.cloud = CloudConfig::LocalFolder { path: cloud.to_path_buf() };
        cfg.games.push(GameEntry {
            key: dev.key.clone(),
            name: "Tale".into(),
            exe: Some(dev.install.join("game.exe")),
            saves: vec!["{install}/save/**".into()],
            game: Some("tale".into()),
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

    fn activate(&self) {
        std::env::set_var("LUDONIMBUS_HOME", &self.home);
    }

    fn ctx(&self) -> Ctx {
        self.activate();
        Ctx::load().unwrap()
    }

    fn entry(&self) -> GameEntry {
        self.ctx().game(&self.key).unwrap()
    }

    /// How the other devices' newer saves are said to get here.
    fn comes(&self) -> Comes {
        Standing::load(&self.ctx().cfg).comes(&self.entry())
    }

    fn write(&self, content: &str) {
        let file = self.install.join("save").join("slot1.sav");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, content).unwrap();
    }

    fn read(&self) -> String {
        fs::read_to_string(self.install.join("save").join("slot1.sav")).unwrap_or_default()
    }

    fn sync(&self, trigger: Trigger) -> Outcome {
        let ctx = self.ctx();
        sync::sync(&ctx, &ctx.game(&self.key).unwrap(), Resolution::Auto, trigger).unwrap()
    }

    fn status(&self) -> Status {
        let ctx = self.ctx();
        sync::check(&ctx, &ctx.game(&self.key).unwrap()).status
    }

    fn set_auto(&self, on: bool) {
        let ctx = self.ctx();
        auto::set(&ctx, &ctx.game(&self.key).unwrap(), on).unwrap();
    }

    fn learn(&self) {
        let ctx = self.ctx();
        auto::learn(&ctx).unwrap();
    }

    fn line_dir(&self) -> String {
        self.activate();
        state::game(&self.key).line.expect("synced").dir().to_string()
    }
}

fn uploaded(o: Outcome) {
    assert!(matches!(o, Outcome::Uploaded { .. }), "expected an upload, got {o:?}");
}

fn pulled(o: Outcome) {
    assert!(matches!(o, Outcome::Pulled { .. }), "expected a pull, got {o:?}");
}

fn held(o: Outcome) {
    assert!(matches!(o, Outcome::Skipped { why: Skip::NotByItself, .. }), "expected the newer version left in the cloud, got {o:?}");
}

#[test]
fn online_auto_sync_takes_what_continues_the_saves_here() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let cloud = root.join("cloud");
    fs::create_dir_all(&cloud).unwrap();
    let a = Device::new(root, &cloud, "Desk", root.join("desk").join("Tale"));
    let b = Device::new(root, &cloud, "Deck", root.join("deck").join("Games").join("Tale"));

    a.write("v1");
    uploaded(a.sync(Trigger::AutoExit));
    pulled(b.sync(Trigger::PreLaunch));
    assert_eq!(b.read(), "v1");

    // The background of B watches the device records.
    let mut bell = Doorbell::default();
    let store_of = |d: &Device| d.ctx();
    assert_eq!(bell.look(store_of(&b).cloud().unwrap().files(), "d-deck").unwrap(), None, "the first look");

    // Off (the default): a background sync only uploads.
    a.write("v2");
    uploaded(a.sync(Trigger::AutoExit));
    let rung = bell.look(store_of(&b).cloud().unwrap().files(), "d-deck").unwrap().expect("a later look says what changed");
    assert!(rung.contains(&b.line_dir()), "the upload rang: {rung:?}");
    held(b.sync(Trigger::Passive));
    assert_eq!((b.read(), b.comes()), ("v1".into(), Comes::ByHand));

    // Turned on from B: the newer version continues B's saves, so it comes.
    b.set_auto(true);
    assert!(auto::on(&b.entry()));
    assert_eq!(b.comes(), Comes::InBackground);
    pulled(b.sync(Trigger::Passive));
    assert_eq!(b.read(), "v2");

    // A learns the choice from the card, and takes B's progress too.
    assert!(!auto::on(&a.entry()), "not known on A before it reads the cards");
    a.learn();
    assert!(auto::on(&a.entry()));
    b.write("v3");
    uploaded(b.sync(Trigger::Passive));
    pulled(a.sync(Trigger::Passive));
    assert_eq!(a.read(), "v3");

    // Both played: a conflict for the user, nothing written.
    a.write("a4");
    uploaded(a.sync(Trigger::AutoExit));
    b.write("b4");
    assert!(matches!(b.sync(Trigger::Passive), Outcome::Conflict { .. }));
    assert_eq!(b.read(), "b4");
    assert_eq!(b.status(), Status::Conflict);
    pulled(b.sync_as_cloud());
    assert_eq!(b.read(), "a4");

    // Manual on this device: nothing comes by itself here, whatever the card says.
    b.activate();
    config::update(|c| {
        c.game_mut("tale").unwrap().auto_sync = false;
        Ok(())
    })
    .unwrap();
    assert!(!auto::on(&b.entry()));
    b.activate();
    config::update(|c| {
        c.game_mut("tale").unwrap().auto_sync = true;
        Ok(())
    })
    .unwrap();

    // Turned off from A: B learns it, and a newer version waits again.
    a.set_auto(false);
    b.learn();
    assert!(!auto::on(&b.entry()));
    a.write("a5");
    uploaded(a.sync(Trigger::AutoExit));
    held(b.sync(Trigger::Passive));
    assert_eq!(b.read(), "a4");
}

impl Device {
    /// The user took the cloud's side of a conflict.
    fn sync_as_cloud(&self) -> Outcome {
        let ctx = self.ctx();
        sync::sync(&ctx, &ctx.game(&self.key).unwrap(), Resolution::UseCloud(None), Trigger::SyncNow).unwrap()
    }
}
