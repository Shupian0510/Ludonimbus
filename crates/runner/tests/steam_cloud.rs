//! The launch wrapper as it is built, started as Steam starts a game whose
//! saves Ludonimbus took over from Steam Cloud, while another device plays
//! on: what the user is told, whether the newer save comes before the game
//! starts, and that the next start asks where they were told that it would.
//! What is said in every other state of such a game is held against what
//! happens in crates/core/tests/steam_cloud.rs, without this program.
#![cfg(unix)]

use ludonimbus_core::config::{self, CloudConfig, HandheldMode};
use ludonimbus_core::games::FoundChoice;
use ludonimbus_core::prompt::Request;
use ludonimbus_core::snapshot::Trigger;
use ludonimbus_core::sync::{self, Ctx, Outcome, Resolution};
use ludonimbus_core::{steam, steamcloud};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

const RUNNER: &str = env!("CARGO_BIN_EXE_ludonimbus-run");
const ACCOUNT: &str = "111111111";
const APPID: u32 = 1000;
const KEY: &str = "fake-game";

/// The game: it notes the save that it starts with, runs until it may end,
/// and saves what it was started with.
const GAME: &str = r#"#!/bin/sh
cp "$SAVE" "$HERE/started-with"
until [ -e "$HERE/quit" ]; do sleep 0.02; done
rm "$HERE/quit"
printf %s "$1" > "$SAVE"
"#;

/// Stands in for the app, which shows the wrapper's questions: it keeps what
/// it is asked. One about two saves is answered with the ones here.
const APP: &str = r#"#!/bin/sh
cp "$2" "$HERE/dialogs/$(ls "$HERE/dialogs" | wc -l).json"
printf '{"choice":"local"}' > "$2.answer"
"#;

/// How Steam Cloud stands for the game, by Steam's files, which nothing goes
/// before here: no plugin runs.
#[derive(Debug, Clone, Copy, PartialEq)]
enum SteamCloud {
    Off,
    On,
    /// The file can't be read.
    CantTell,
}

/// A device with a data folder and a Steam of its own, and the game added.
struct Pc {
    here: PathBuf,
}

impl Pc {
    fn new(here: PathBuf, cloud: &Path) -> Pc {
        let pc = Pc { here };
        fs::create_dir_all(pc.here.join("data")).unwrap();
        fs::create_dir_all(pc.here.join("dialogs")).unwrap();
        pc.activate();
        for (name, script) in [("game.sh", GAME), ("app.sh", APP)] {
            fs::write(pc.here.join(name), script).unwrap();
            fs::set_permissions(pc.here.join(name), fs::Permissions::from_mode(0o755)).unwrap();
        }
        let library = pc.steam().join("steamapps");
        write(&library.join("appmanifest_1000.acf"), r#""AppState" { "appid" "1000" "name" "Fake Game" "installdir" "Fake Game" }"#);
        write(&library.join("common").join("Fake Game").join("FakeGame.exe"), "exe");
        let synced = r#""apps" { "1000" { "cloud" { "last_sync_state" "synchronized" } } }"#;
        write(&steam::localconfig_path(&pc.steam(), ACCOUNT), &pc.vdf("UserLocalConfigStore", synced));
        config::update(|c| {
            c.language = "en".into();
            c.steam.root = Some(pc.steam());
            c.steam.account = Some(ACCOUNT.into());
            c.cloud = CloudConfig::LocalFolder { path: cloud.to_path_buf() };
            c.device.name = pc.here.file_name().unwrap().to_string_lossy().into();
            // Every question goes to the app.
            c.handheld = HandheldMode::On;
            Ok(())
        })
        .unwrap();
        pc.steam_cloud(SteamCloud::On);
        pc.save("the first");
        let choice = FoundChoice { saves: vec![format!("{{steamuser}}/{APPID}/remote/**")], ..FoundChoice::default() };
        steamcloud::add(&config::load().unwrap(), ACCOUNT, APPID, choice, false).unwrap();
        pc
    }

    fn activate(&self) {
        std::env::set_var("LUDONIMBUS_HOME", self.here.join("data"));
        std::env::set_var("LUDONIMBUS_RUNNER", RUNNER);
    }

    fn steam(&self) -> PathBuf {
        self.here.join("Steam")
    }

    fn vdf(&self, of: &str, inner: &str) -> String {
        format!(r#""{of}" {{ "Software" {{ "Valve" {{ "Steam" {{ {inner} }} }} }} }}"#)
    }

    fn save_file(&self) -> PathBuf {
        self.steam().join("userdata").join(ACCOUNT).join(APPID.to_string()).join("remote").join("slot1.sav")
    }

    fn save(&self, text: &str) {
        write(&self.save_file(), text);
    }

    /// Steam, closed, wrote its files.
    fn steam_cloud(&self, how: SteamCloud) {
        let text = match how {
            SteamCloud::Off => self.vdf("UserRoamingConfigStore", r#""apps" { "1000" { "CloudEnabled" "0" } }"#),
            SteamCloud::On => self.vdf("UserRoamingConfigStore", ""),
            SteamCloud::CantTell => r#""UserRoamingConfigStore" { "Softw"#.into(),
        };
        write(&steam::sharedconfig_path(&self.steam(), ACCOUNT), &text);
    }

    /// Ludonimbus syncs the game from now on, through the wrapper.
    fn take_over(&self) {
        self.activate();
        self.steam_cloud(SteamCloud::Off);
        steamcloud::take_over(&Ctx::load().unwrap(), KEY, true).unwrap();
        self.sync();
    }

    fn sync(&self) -> Outcome {
        self.activate();
        let ctx = Ctx::load().unwrap();
        sync::sync(&ctx, &ctx.game(KEY).unwrap(), Resolution::Auto, Trigger::Passive).unwrap()
    }

    /// Played here, and uploaded.
    fn plays(&self, text: &str) {
        self.sync();
        self.save(text);
        let out = self.sync();
        assert!(matches!(out, Outcome::Uploaded { .. }), "{out:?}");
    }

    /// Steam starts the game, and it is played: the user saves `text`, and
    /// `meanwhile` happens.
    fn launch(&self, text: &str, meanwhile: impl FnOnce()) -> Launch {
        self.activate();
        let mut cmd = Command::new(RUNNER);
        cmd.args(["--game", KEY, "--"]).arg(self.here.join("game.sh")).arg(text);
        cmd.env("LUDONIMBUS_APP", self.here.join("app.sh")).env("HERE", &self.here).env("SAVE", self.save_file()).env("HOME", &self.here);
        // No window on the screen of who runs the tests.
        cmd.env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY").env_remove("DBUS_SESSION_BUS_ADDRESS");
        let mut runner = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        let started_with = self.here.join("started-with");
        let start = Instant::now();
        while fs::read(&started_with).unwrap_or_default().is_empty() {
            assert!(start.elapsed() < Duration::from_secs(60) && runner.try_wait().unwrap().is_none(), "the game didn't start");
            std::thread::sleep(Duration::from_millis(20));
        }
        let before = self.dialogs();
        meanwhile();
        fs::write(self.here.join("quit"), "").unwrap();
        assert!(runner.wait().unwrap().success());
        let launch = Launch { before, started_with: fs::read_to_string(&started_with).unwrap(), after: self.dialogs() };
        fs::remove_file(started_with).unwrap();
        launch
    }

    /// What the user was shown since the last time.
    fn dialogs(&self) -> Vec<Request> {
        let folder = self.here.join("dialogs");
        let shown = (0..).map_while(|n| {
            let file = folder.join(format!("{n}.json"));
            let text = fs::read(&file).ok()?;
            Some((file, serde_json::from_slice(&text).unwrap()))
        });
        let (files, shown): (Vec<PathBuf>, Vec<Request>) = shown.unzip();
        files.iter().for_each(|f| fs::remove_file(f).unwrap());
        shown
    }
}

/// What came of a launch.
struct Launch {
    /// Shown before the game started, and after it ended.
    before: Vec<Request>,
    after: Vec<Request>,
    started_with: String,
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// What tells the texts apart that the user is shown.
const ONLY_BACKED_UP: &str = "This time its saves are only backed up and nothing is pulled from the cloud";
const ON_AGAIN: &str = "Steam Cloud is on again";
const NEXT_START_ASKS: &str = "You'll be asked which one to use the next time you start the game";
const IN_LUDONIMBUS: &str = "Choose which one to use in Ludonimbus";
const ASKS: &str = "Choose which one to use this time";
const NOTHING: [&str; 0] = [];

fn told(shown: &[Request]) -> Vec<&str> {
    let known = [ONLY_BACKED_UP, ON_AGAIN, NEXT_START_ASKS, IN_LUDONIMBUS, ASKS];
    shown.iter().map(|r| known.into_iter().find(|k| r.text.contains(k)).unwrap_or_else(|| panic!("{}: {}", r.title, r.text))).collect()
}

/// Two devices with the game: the one it is started on, where Ludonimbus
/// syncs it, and another that played on since.
struct Devices {
    here: Pc,
    deck: Pc,
    /// One test at a time: which device this process is goes by its
    /// environment.
    _one: MutexGuard<'static, ()>,
    _tmp: tempfile::TempDir,
}

impl Devices {
    fn new() -> Devices {
        static ONE: Mutex<()> = Mutex::new(());
        let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::tempdir().unwrap();
        let cloud = tmp.path().join("cloud");
        fs::create_dir_all(&cloud).unwrap();
        let here = Pc::new(tmp.path().join("here"), &cloud);
        here.take_over();
        let deck = Pc::new(tmp.path().join("deck"), &cloud);
        let both = Devices { here, deck, _one: one, _tmp: tmp };
        both.deck_plays("newer, from the deck");
        both
    }

    fn deck_plays(&self, text: &str) {
        self.deck.plays(text);
        self.here.activate();
    }
}

/// Steam Cloud is known to be off: the newer save comes before the game
/// starts. Played on both at once, the next start is said to ask, and does.
#[test]
fn synced_before_it_starts_while_steam_cloud_is_off() {
    let both = Devices::new();
    let first = both.here.launch("played here", || both.deck_plays("the deck played on"));
    assert_eq!((told(&first.before), first.started_with.as_str()), (vec![], "newer, from the deck"));
    assert_eq!(told(&first.after), [NEXT_START_ASKS]);
    let second = both.here.launch("played on here", || ());
    assert_eq!((told(&second.before), second.started_with.as_str()), (vec![ASKS], "played here"));
    assert_eq!(told(&second.after), NOTHING);
}

/// While it can't be told whether Steam Cloud is still off, nothing comes
/// before the game starts, and that is said each time. Nor is the user asked
/// at the next start: they are sent to Ludonimbus to choose, once.
#[test]
fn only_uploaded_while_it_cant_be_told_whether_steam_cloud_is_off() {
    let both = Devices::new();
    both.here.steam_cloud(SteamCloud::CantTell);
    let first = both.here.launch("played here", || ());
    assert_eq!((told(&first.before), first.started_with.as_str()), (vec![ONLY_BACKED_UP], "the first"));
    assert_eq!(told(&first.after), [IN_LUDONIMBUS]);
    let second = both.here.launch("played on here", || ());
    assert_eq!((told(&second.before), second.started_with.as_str()), (vec![ONLY_BACKED_UP], "played here"));
    assert_eq!(told(&second.after), NOTHING, "told of the same save already");
    // The deck's next one is news again.
    let third = both.here.launch("played once more here", || both.deck_plays("the deck played on"));
    assert_eq!((told(&third.before), told(&third.after)), (vec![ONLY_BACKED_UP], vec![IN_LUDONIMBUS]));
}

/// Steam Cloud on again: said once, and from then on the game is only backed
/// up. Steam Cloud knows what is newest then: nothing to choose.
#[test]
fn only_backed_up_once_steam_cloud_is_on_again() {
    let both = Devices::new();
    both.here.steam_cloud(SteamCloud::On);
    let first = both.here.launch("played here", || ());
    assert_eq!((told(&first.before), first.started_with.as_str(), told(&first.after)), (vec![ON_AGAIN], "the first", vec![]));
    assert!(config::load().unwrap().game(KEY).unwrap().backup_only());
    let second = both.here.launch("played on here", || ());
    assert_eq!((told(&second.before), second.started_with.as_str(), told(&second.after)), (vec![], "played here", vec![]));
}

/// The game's auto-sync turned off, while it runs or before it starts: no
/// start asks then, so none is said to.
#[test]
fn the_start_asks_nothing_of_a_game_that_isnt_synced_now() {
    let both = Devices::new();
    let first = both.here.launch("played here", || {
        both.deck_plays("the deck played on");
        config::update(|c| {
            c.game_mut(KEY).unwrap().auto_sync = false;
            Ok(())
        })
        .unwrap();
    });
    assert_eq!((told(&first.before), first.started_with.as_str()), (vec![], "newer, from the deck"));
    assert_eq!(told(&first.after), [IN_LUDONIMBUS]);
    for how in [SteamCloud::Off, SteamCloud::CantTell] {
        both.here.steam_cloud(how);
        let then = both.here.launch("played here", || ());
        assert_eq!((told(&then.before), then.started_with.as_str(), told(&then.after)), (vec![], "played here", vec![]), "{how:?}");
    }
}
