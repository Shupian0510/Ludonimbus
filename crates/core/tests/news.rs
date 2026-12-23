//! The other devices' news in the background (`ludonimbus_core::news`): what a
//! round does with a game that is open here, one that comes by itself, and
//! one that doesn't; and what is told about it in Steam (`notices`).
//!
//! One test, because the data directory is chosen through an environment
//! variable.

use ludonimbus_core::config::{self, AppConfig, CloudConfig, GameEntry, StoreLink, StoreMode};
use ludonimbus_core::localapi::Busy;
use ludonimbus_core::news::{self, Round, Told};
use ludonimbus_core::notices::{self, Teller};
use ludonimbus_core::snapshot::Trigger;
use ludonimbus_core::sync::auto::{self, Doorbell};
use ludonimbus_core::sync::{self, Ctx, Outcome, Resolution, Status};
use ludonimbus_core::{games, steam};
use std::cell::RefCell;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

struct Device {
    home: PathBuf,
    saves: PathBuf,
    bell: Mutex<Doorbell>,
}

impl Device {
    fn new(root: &Path, cloud: &Path, name: &str) -> Device {
        let dev = Device { home: root.join(format!("home-{name}")), saves: root.join(format!("saves-{name}")), bell: Mutex::default() };
        fs::create_dir_all(&dev.home).unwrap();
        fs::create_dir_all(&dev.saves).unwrap();
        dev.activate();
        let mut cfg = AppConfig::default();
        cfg.device.id = format!("d-{}", name.to_lowercase());
        cfg.device.name = name.to_string();
        cfg.cloud = CloudConfig::LocalFolder { path: cloud.to_path_buf() };
        cfg.games.push(GameEntry {
            key: "tale".into(),
            name: "Tale".into(),
            saves: vec!["{data}/**".into()],
            roots: [("data".to_string(), dev.saves.to_string_lossy().into_owned())].into(),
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

    fn change(&self, f: impl FnOnce(&mut AppConfig)) {
        self.activate();
        config::update(|c| {
            f(c);
            Ok(())
        })
        .unwrap();
    }

    fn write(&self, content: &str) {
        fs::write(self.saves.join("slot1.sav"), content).unwrap();
    }

    fn read(&self) -> String {
        fs::read_to_string(self.saves.join("slot1.sav")).unwrap_or_default()
    }

    fn sync(&self, trigger: Trigger) -> Outcome {
        let ctx = self.ctx();
        sync::sync(&ctx, &ctx.game("tale").unwrap(), Resolution::Auto, trigger).unwrap()
    }

    /// Uploads `content` as the newest version.
    fn play(&self, content: &str) {
        self.sync(Trigger::PreLaunch);
        self.write(content);
        let out = self.sync(Trigger::AutoExit);
        assert!(matches!(out, Outcome::Uploaded { .. }), "{out:?}");
    }

    /// A round, and what it told: in words, and the notice it would be.
    fn round(&self, r: Round) -> (bool, Vec<String>, Option<(String, String)>) {
        let ctx = self.ctx();
        let busy = Busy::default();
        let said = RefCell::new(Vec::new());
        let notice = RefCell::new(None);
        let ok = news::round(&ctx, &self.bell, &r, &|k| busy.begin(k), &|t| match t {
            Told::Choices => said.borrow_mut().push("choices".to_string()),
            Told::Synced(g, result) => {
                let what = match result {
                    Ok(Outcome::Pulled { .. }) => "pulled",
                    Ok(Outcome::UpToDate) => "up to date",
                    Ok(Outcome::Conflict { .. }) => "conflict",
                    _ => "other",
                };
                said.borrow_mut().push(format!("{} {what}", g.key));
            }
            Told::Checked { game, report, up, comes } => {
                let how = match notices::waits_for_you(game, report, || comes) {
                    _ if up => " open",
                    Some(_) => ", for the user",
                    None => "",
                };
                said.borrow_mut().push(format!("{} {:?}{how}", game.key, report.status));
                *notice.borrow_mut() = notices::newer_elsewhere(report, comes);
            }
        });
        (ok, said.into_inner(), notice.into_inner())
    }
}

/// A Steam folder that knows the account `1`, and that Steam Cloud syncs the
/// game `4000000001`.
fn fake_steam(root: &Path) -> PathBuf {
    let steam = root.join("Steam");
    let app = r#""4000000001" { "cloud" { "last_sync_state" "synchronized" } }"#;
    let local = steam::localconfig_path(&steam, "1");
    fs::create_dir_all(local.parent().unwrap()).unwrap();
    fs::write(local, format!(r#""UserLocalConfigStore" {{ "Software" {{ "Valve" {{ "Steam" {{ "apps" {{ {app} }} }} }} }} }}"#)).unwrap();
    steam
}

/// The account's Steam Cloud switch for every game, turned off.
fn steam_cloud_off(steam: &Path) {
    let shared = steam::sharedconfig_path(steam, "1");
    fs::create_dir_all(shared.parent().unwrap()).unwrap();
    fs::write(shared, r#""UserRoamingConfigStore" { "Software" { "Valve" { "Steam" { "CloudEnabled" "0" } } } }"#).unwrap();
}

fn open() -> HashSet<String> {
    ["tale".to_string()].into()
}

fn regular(up: HashSet<String>) -> Round {
    let quiet = if up.is_empty() { open() } else { HashSet::new() };
    Round { up, quiet, regular: true, ..Default::default() }
}

#[test]
fn what_a_round_does_and_tells() {
    let tmp = tempfile::tempdir().unwrap();
    let cloud = tmp.path().join("cloud");
    fs::create_dir_all(&cloud).unwrap();
    let deck = Device::new(tmp.path(), &cloud, "Deck");
    let pc = Device::new(tmp.path(), &cloud, "PC");
    deck.play("v1");
    pc.sync(Trigger::PreLaunch);
    assert_eq!(pc.read(), "v1");

    // Open here: looked at first, whatever the doorbell says; then when it rings.
    let (ok, said, notice) = deck.round(regular(open()));
    assert_eq!((ok, said, notice), (true, vec!["tale Synced open".to_string()], None));
    assert_eq!(deck.round(regular(open())).1, Vec::<String>::new());
    pc.play("v2 on the PC");
    let (_, said, notice) = deck.round(regular(open()));
    assert_eq!(said, vec!["tale CloudNewer open"]);
    let (id, text) = notice.expect("something to tell");
    assert!(text.contains("PC") && !id.is_empty(), "{text}");
    assert_eq!(deck.read(), "v1", "nothing is written into a game that is open");
    assert_eq!(deck.round(regular(open())).1, Vec::<String>::new(), "said once");
    // What to do about it depends on whether it is taken before launch: it
    // is once Steam starts the game through the launch wrapper.
    let steam_dir = fake_steam(tmp.path());
    let [runner, exe] = ["ludonimbus-run.exe", "Tale.exe"].map(|name| tmp.path().join(name));
    [&runner, &exe].into_iter().for_each(|f| fs::write(f, "exe").unwrap());
    std::env::set_var("LUDONIMBUS_RUNNER", &runner);
    let asked = || Round { up: open(), asked: ["tale".to_string()].into(), ..Default::default() };
    deck.change(|c| {
        c.steam.root = Some(steam_dir.clone());
        c.game_mut("tale").unwrap().exe = Some(exe.clone());
    });
    games::add_to_steam("tale", "1").unwrap();
    let (_, said, notice) = deck.round(asked());
    assert_eq!(said, vec!["tale CloudNewer open"], "asked for, without the doorbell");
    let (same, other) = notice.unwrap();
    assert!(same == id && other != text, "{other}");
    // Its shortcut goes past the wrapper again: nothing takes it.
    games::steam_disable("tale").unwrap();
    assert_eq!(deck.round(asked()).2, Some((id, text.clone())));
    games::steam_enable("tale").unwrap();
    // It saved here too, meanwhile.
    deck.write("v2 on the Deck");
    let (_, said, notice) = deck.round(asked());
    assert_eq!(said, vec!["tale Conflict open"]);
    assert!(notice.unwrap().1 != text);
    deck.change(|c| c.game_mut("tale").unwrap().steam = None);

    // Closed: it doesn't come by itself, so it is only checked.
    deck.write("v1");
    pc.play("v3 on the PC");
    assert_eq!(deck.round(regular(HashSet::new())).1, vec!["tale CloudNewer, for the user"]);
    assert_eq!(deck.read(), "v1");
    // Online auto-sync on: it is brought here once the game has been closed
    // for a while, and silently.
    let ctx = pc.ctx();
    auto::set(&ctx, &ctx.game("tale").unwrap(), true).unwrap();
    let learning = Round { learn: true, quiet: HashSet::new(), regular: true, ..Default::default() };
    assert_eq!(deck.round(learning).1, vec!["choices"]);
    pc.play("v4 on the PC");
    let not_yet = Round { quiet: HashSet::new(), regular: true, ..Default::default() };
    assert_eq!(deck.round(not_yet).1, Vec::<String>::new());
    let (_, said, _) = deck.round(Round { full: true, ..regular(HashSet::new()) });
    assert_eq!(said, vec!["tale pulled"]);
    assert_eq!(deck.read(), "v4 on the PC");

    // Both played: the conflict is the user's, and told in Steam once.
    let mut teller = Teller::default();
    teller.begin();
    let cfg = deck.ctx().cfg;
    let mut last = 0;
    let mut told = |cfg: &AppConfig, up: &HashSet<String>| {
        teller.look(cfg, up);
        let all = notices_after(&mut last);
        all.into_iter().map(|(kind, key)| format!("{kind} {key}")).collect::<Vec<_>>()
    };
    assert_eq!(told(&cfg, &HashSet::new()), Vec::<String>::new());
    pc.play("v5 on the PC");
    deck.write("v5 on the Deck");
    let (_, said, _) = deck.round(regular(HashSet::new()));
    assert_eq!(said, vec!["tale conflict"]);
    assert_eq!(told(&cfg, &HashSet::new()), vec!["conflict tale"]);
    assert_eq!(told(&cfg, &HashSet::new()), Vec::<String>::new());

    // Steam Cloud syncs it: nothing is said.
    let ctx = deck.ctx();
    sync::sync(&ctx, &ctx.game("tale").unwrap(), Resolution::UseCloud(None), Trigger::SyncNow).unwrap();
    pc.play("v6 on the PC");
    deck.change(|c| {
        c.game_mut("tale").unwrap().store = Some(StoreLink { account: "1".into(), appid: 4_000_000_001, mode: StoreMode::Backup, ..Default::default() })
    });
    assert_eq!(deck.round(regular(open())).1, Vec::<String>::new());
    // Only it doesn't know what another version of the game saved, as the
    // PC's is: online auto-sync leaves that in the cloud, and the user is told.
    let (_, said, _) = deck.round(Round { full: true, ..regular(HashSet::new()) });
    assert_eq!(said, vec!["tale other", "tale CloudNewer, for the user"]);
    // Steam Cloud is off, so nobody does, and the user takes it.
    steam_cloud_off(&steam_dir);
    let (_, said, notice) = deck.round(asked());
    assert_eq!(said, vec!["tale CloudNewer open"]);
    assert!(notice.unwrap().1.contains("Ludonimbus"));
    deck.change(|c| c.game_mut("tale").unwrap().store = None);

    // The cloud isn't reached: to be tried again.
    let nowhere = tmp.path().join("not-a-folder");
    fs::write(&nowhere, b"x").unwrap();
    deck.change(|c| c.cloud = CloudConfig::LocalFolder { path: nowhere });
    assert!(!deck.round(regular(open())).0);
    let (ok, _, notice) = deck.round(asked());
    assert!(!ok && notice.is_none());
    assert_eq!(sync::check(&deck.ctx(), &deck.ctx().game("tale").unwrap()).status, Status::Offline);
}

/// The notices that came since, as a plugin's poll gets them.
fn notices_after(last: &mut u64) -> Vec<(String, String)> {
    let all = serde_json::to_value(notices::waiting(*last)).unwrap();
    all.as_array()
        .unwrap()
        .iter()
        .map(|n| {
            *last = n["seq"].as_u64().unwrap();
            (n["kind"].as_str().unwrap().to_string(), n["key"].as_str().unwrap().to_string())
        })
        .collect()
}
