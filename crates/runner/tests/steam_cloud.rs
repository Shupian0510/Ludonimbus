//! The launch wrapper as it is built, started as Steam starts a game that
//! Ludonimbus syncs instead of Steam Cloud, after another device played on:
//! what the user is asked while it can't be told whether Steam Cloud is still
//! off, and what each answer does. What a sync does then, whatever starts it,
//! is in crates/core/tests/steam_cloud.rs.
#![cfg(unix)]

use ludonimbus_core::config::{self, CloudConfig, HandheldMode, StoreMode};
use ludonimbus_core::games::{self, FoundChoice};
use ludonimbus_core::prompt::Request;
use ludonimbus_core::snapshot::Trigger;
use ludonimbus_core::sync::{self, Ctx, Outcome, Resolution};
use ludonimbus_core::{steam, steamcloud};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, MutexGuard};

const RUNNER: &str = env!("CARGO_BIN_EXE_ludonimbus-run");
const ACCOUNT: &str = "111111111";
const APPID: u32 = 1000;
const KEY: &str = "fake-game";

/// The game: it notes the save that it starts with, and saves what it was
/// started with. Meanwhile Steam writes `then.vdf`, when that is there.
const GAME: &str = r#"#!/bin/sh
cp "$SAVE" "$HERE/started-with"
if [ -e "$HERE/then.vdf" ]; then mv "$HERE/then.vdf" "$SHARED"; fi
printf %s "$1" > "$SAVE"
"#;

/// Stands in for the app, which shows what the wrapper asks: it keeps that, and
/// answers `$ANSWER`. Before the first answer it does what `meanwhile` says.
const APP: &str = r#"#!/bin/sh
cp "$2" "$HERE/shown/$(ls "$HERE/shown" | wc -l).json"
if [ -e "$HERE/meanwhile" ]; then mv "$HERE/meanwhile" "$HERE/done"; . "$HERE/done"; fi
printf '{"choice":"%s"}' "$ANSWER" > "$2.answer"
"#;

/// How Steam Cloud stands for the game, by Steam's file.
#[derive(Clone, Copy)]
enum SteamCloud {
    Off,
    On,
    /// It is written halfway.
    CantTell,
}

/// A device with a data folder and a Steam of its own, and the game added.
struct Pc {
    here: PathBuf,
}

impl Pc {
    fn new(here: PathBuf, cloud: &Path) -> Pc {
        let pc = Pc { here };
        for folder in ["data", "shown"] {
            fs::create_dir_all(pc.here.join(folder)).unwrap();
        }
        for (name, script) in [("game.sh", GAME), ("app.sh", APP)] {
            fs::write(pc.here.join(name), script).unwrap();
            fs::set_permissions(pc.here.join(name), fs::Permissions::from_mode(0o755)).unwrap();
        }
        pc.activate();
        let library = pc.steam().join("steamapps");
        write(&library.join("appmanifest_1000.acf"), r#""AppState" { "appid" "1000" "name" "Fake Game" "installdir" "Fake Game" }"#);
        write(&library.join("common").join("Fake Game").join("FakeGame.exe"), "exe");
        let synced = r#""apps" { "1000" { "cloud" { "last_sync_state" "synchronized" } } }"#;
        write(&steam::localconfig_path(&pc.steam(), ACCOUNT), &vdf("UserLocalConfigStore", synced));
        pc.steam_cloud(SteamCloud::On);
        pc.save("the first");
        config::update(|c| {
            c.language = "en".into();
            c.steam.root = Some(pc.steam());
            c.steam.account = Some(ACCOUNT.into());
            c.cloud = CloudConfig::LocalFolder { path: cloud.to_path_buf() };
            c.device.name = pc.here.file_name().unwrap().to_string_lossy().into();
            // Every question goes to the app, and a slow computer has time.
            c.handheld = HandheldMode::On;
            c.launch_wait_secs = 60;
            c.wait_for_upload = true;
            Ok(())
        })
        .unwrap();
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

    fn save_file(&self) -> PathBuf {
        self.steam().join("userdata").join(ACCOUNT).join(APPID.to_string()).join("remote").join("slot1.sav")
    }

    fn save(&self, text: &str) {
        write(&self.save_file(), text);
    }

    fn saves(&self) -> String {
        fs::read_to_string(self.save_file()).unwrap()
    }

    /// Steam wrote its file, as it does when it closes.
    fn steam_cloud(&self, how: SteamCloud) {
        write(&steam::sharedconfig_path(&self.steam(), ACCOUNT), &switches(how));
    }

    /// Ludonimbus syncs the game from now on, through the wrapper.
    fn take_over(&self) {
        self.steam_cloud(SteamCloud::Off);
        steamcloud::take_over(&Ctx::load().unwrap(), KEY, true).unwrap();
    }

    /// The game keeps saves in `folder` too, with a file in it.
    fn also_saves_in(&self, folder: &Path) {
        self.activate();
        write(&folder.join("profile.dat"), PROFILE);
        games::update_game(KEY, |g| {
            g.saves.push("{profile}/**".into());
            g.roots.insert("profile".into(), folder.to_string_lossy().into_owned());
            Ok(())
        })
        .unwrap();
    }

    fn mode(&self) -> StoreMode {
        self.activate();
        config::load().unwrap().game(KEY).unwrap().store.as_ref().unwrap().mode
    }

    /// Played on this device, and uploaded.
    fn plays(&self, text: &str) {
        self.activate();
        let ctx = Ctx::load().unwrap();
        let sync = || sync::sync(&ctx, &ctx.game(KEY).unwrap(), Resolution::Auto, Trigger::Passive).unwrap();
        sync();
        self.save(text);
        let out = sync();
        assert!(matches!(out, Outcome::Uploaded { .. }), "{out:?}");
    }

    /// The device and the save of the newest version other devices take.
    fn newest(&self) -> String {
        self.activate();
        let all = Ctx::load().unwrap().cloud().unwrap().list_snapshots(KEY).unwrap();
        all.into_iter().find(|v| v.head).unwrap().device_name
    }

    /// Whether the cloud has a version this device made with just `text` in it.
    fn kept(&self, text: &str) -> bool {
        self.activate();
        let ctx = Ctx::load().unwrap();
        let all = ctx.cloud().unwrap().list_snapshots(KEY).unwrap();
        let name = ctx.cfg.device.name.as_str();
        all.iter().any(|v| v.device_name == name && v.total_size == text.len() as u64)
    }

    /// `script` runs while the user chooses what they are asked first.
    fn meanwhile(&self, script: &str) {
        fs::write(self.here.join("meanwhile"), script).unwrap();
    }

    /// Steam starts the game, the user answers what they are asked with
    /// `answer`, and saves `text` while playing.
    fn launch(&self, answer: &str, text: &str) -> Launch {
        self.activate();
        let mut cmd = Command::new(RUNNER);
        cmd.args(["--game", KEY, "--"]).arg(self.here.join("game.sh")).arg(text);
        cmd.env("LUDONIMBUS_APP", self.here.join("app.sh")).env("ANSWER", answer).env("HERE", &self.here).env("HOME", &self.here);
        cmd.env("SAVE", self.save_file()).env("SHARED", steam::sharedconfig_path(&self.steam(), ACCOUNT));
        // No window on the screen of who runs the tests.
        cmd.env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY").env_remove("DBUS_SESSION_BUS_ADDRESS");
        let done = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().unwrap();
        assert!(done.success(), "{done}");
        let started_with = self.here.join("started-with");
        let launch = Launch { started_with: fs::read_to_string(&started_with).ok(), shown: self.shown() };
        let _ = fs::remove_file(started_with);
        launch
    }

    /// What the user was asked and told since the last time.
    fn shown(&self) -> Vec<Request> {
        let files = (0..).map(|n| self.here.join("shown").join(format!("{n}.json"))).take_while(|f| f.is_file());
        files
            .map(|f| {
                let asked = serde_json::from_slice(&fs::read(&f).unwrap()).unwrap();
                fs::remove_file(f).unwrap();
                asked
            })
            .collect()
    }
}

/// What came of a launch.
struct Launch {
    /// `None`: the game wasn't started.
    started_with: Option<String>,
    shown: Vec<Request>,
}

fn switches(how: SteamCloud) -> String {
    match how {
        SteamCloud::Off => vdf("UserRoamingConfigStore", r#""apps" { "1000" { "CloudEnabled" "0" } }"#),
        SteamCloud::On => vdf("UserRoamingConfigStore", ""),
        SteamCloud::CantTell => r#""UserRoamingConfigStore" { "Softw"#.into(),
    }
}

fn vdf(of: &str, inner: &str) -> String {
    format!(r#""{of}" {{ "Software" {{ "Valve" {{ "Steam" {{ {inner} }} }} }} }}"#)
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// What tells the texts apart that the user is shown.
const LEFT_THERE: &str = "It can't be told whether Steam Cloud is still off for this game (Steam's settings can't be read just now), so the cloud's saves weren't taken without asking";
const BOTH_CHANGED: &str = "Both this PC and the cloud have new changes to the saves of \"Fake Game\"";
const TWO_NOW: &str = "the ones from deck that stayed in the cloud before launch";
const ON_AGAIN: &str = "Steam Cloud is on again";
const FAILED: &str = "Syncing saves before launch failed";
const NOTHING: [&str; 0] = [];
/// What [`Pc::also_saves_in`] writes.
const PROFILE: &str = "the profile";
/// Said on top of a question that is asked again.
const CHANGED_MEANWHILE: &str = "The saves changed while you chose";

fn told(launch: &Launch) -> Vec<&str> {
    let known = [LEFT_THERE, BOTH_CHANGED, TWO_NOW, ON_AGAIN, FAILED];
    let which = |r: &Request| known.into_iter().find(|k| r.text.contains(k)).unwrap_or_else(|| panic!("{}: {}", r.title, r.text));
    launch.shown.iter().map(which).collect()
}

/// The device it is started on, where Ludonimbus syncs the game, after another
/// one, the deck, played on.
struct Devices {
    here: Pc,
    deck: Pc,
    /// One test at a time: which device this process is goes by its
    /// environment.
    _one: MutexGuard<'static, ()>,
    tmp: tempfile::TempDir,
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
        deck.plays("newer, from the deck");
        Devices { here, deck, _one: one, tmp }
    }

    /// The deck saves `text` and uploads it, which gets to the cloud while the
    /// user here chooses what they are asked first.
    fn meanwhile_the_deck_plays(&self, text: &str) {
        let [cloud, before, later] = ["cloud", "before", "later"].map(|name| self.tmp.path().join(name));
        assert!(Command::new("cp").arg("-R").args([&cloud, &before]).status().unwrap().success());
        self.deck.plays(text);
        fs::rename(&cloud, &later).unwrap();
        fs::rename(&before, &cloud).unwrap();
        self.here.meanwhile(&format!("cp -R '{}/.' '{}'", later.display(), cloud.display()));
    }
}

/// Newer saves come before the game starts as long as Steam Cloud is off, and
/// nothing is asked. While that can't be told they stay in the cloud, and the
/// user is asked before the game goes on from the older ones. With nothing newer
/// there is nothing to ask, and what is played goes up.
#[test]
fn asks_before_it_starts_without_the_newer_saves() {
    let devices = Devices::new();
    let run = devices.here.launch("cancel", "played here");
    assert_eq!((run.started_with.as_deref(), told(&run)), (Some("newer, from the deck"), vec![]));
    drop(devices);

    // Not started: all stays as it is.
    let devices = Devices::new();
    devices.here.steam_cloud(SteamCloud::CantTell);
    let run = devices.here.launch("cancel", "played here");
    assert_eq!((run.started_with.as_deref(), told(&run)), (None, vec![LEFT_THERE]));
    let asked = &run.shown[0];
    assert!(asked.text.contains("newer saves of \"Fake Game\"") && asked.text.contains("Cloud: saved by deck at "), "{}", asked.text);
    assert_eq!(asked.buttons.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(), ["cloud", "local", "cancel"]);
    let two = asked.compare.as_ref().unwrap();
    let here = two.here.as_ref().unwrap();
    assert_eq!((two.there.device.as_str(), two.there.size, two.there.newer), ("deck", Some("newer, from the deck".len() as u64), true));
    assert_eq!((here.device.as_str(), here.size, here.newer), ("here", Some("the first".len() as u64), false));
    assert!(!two.conflict && two.notes[0].contains(LEFT_THERE), "offered, and why it wasn't just taken: {two:?}");
    assert_eq!((devices.here.saves().as_str(), devices.here.newest().as_str()), ("the first", "deck"));

    // Taken: the game goes on from them.
    let run = devices.here.launch("cloud", "played here");
    assert_eq!((run.started_with.as_deref(), told(&run)), (Some("newer, from the deck"), vec![LEFT_THERE]));
    assert_eq!((devices.here.newest().as_str(), devices.here.mode()), ("here", StoreMode::Managed));

    let run = devices.here.launch("cancel", "played on here");
    assert_eq!((run.started_with.as_deref(), told(&run)), (Some("played here"), vec![]));
    assert_eq!(devices.here.newest(), "here");
}

/// Started with the saves here, there are two to choose from once it was
/// played: the user is told so, and asked at the next start.
#[test]
fn started_without_them_there_are_two_to_choose_from() {
    let devices = Devices::new();
    devices.here.steam_cloud(SteamCloud::CantTell);
    let run = devices.here.launch("local", "played here");
    assert_eq!((run.started_with.as_deref(), told(&run)), (Some("the first"), vec![LEFT_THERE, TWO_NOW]));
    assert_eq!((devices.here.newest().as_str(), devices.here.mode()), ("deck", StoreMode::Managed));

    let run = devices.here.launch("local", "played on here");
    assert_eq!((run.started_with.as_deref(), told(&run)), (Some("played here"), vec![BOTH_CHANGED]));
    assert_eq!(devices.here.newest(), "here");
}

/// What the user is asked about changes while they choose: nothing is written
/// then, and they are asked again with what is so now.
#[test]
fn asked_again_when_the_saves_change_meanwhile() {
    // The deck played on, and uploads just then.
    let devices = Devices::new();
    devices.here.steam_cloud(SteamCloud::CantTell);
    devices.meanwhile_the_deck_plays("newest, from the deck");
    let run = devices.here.launch("cloud", "played here");
    assert_eq!((run.started_with.as_deref(), told(&run)), (Some("newest, from the deck"), vec![LEFT_THERE, LEFT_THERE]));
    assert!(!run.shown[0].text.contains(CHANGED_MEANWHILE) && run.shown[1].text.contains(CHANGED_MEANWHILE));
    assert_eq!(run.shown[1].compare.as_ref().unwrap().there.size, Some("newest, from the deck".len() as u64), "what it is now");
    drop(devices);

    // The saves here changed: now there are two to choose from.
    let devices = Devices::new();
    devices.here.steam_cloud(SteamCloud::CantTell);
    devices.here.meanwhile(r#"printf %s "changed here" > "$SAVE""#);
    let run = devices.here.launch("cloud", "played here");
    assert_eq!((run.started_with.as_deref(), told(&run)), (Some("newer, from the deck"), vec![LEFT_THERE, BOTH_CHANGED]));
    assert!(run.shown[1].text.contains(CHANGED_MEANWHILE));
    assert!(devices.here.kept("changed here"), "the saves here are kept before others replace them");
}

/// The cloud can't be reached any more once the user chose its saves: they hear
/// that, and the game doesn't just start with the older ones.
#[test]
fn told_when_the_chosen_ones_cant_come() {
    let devices = Devices::new();
    devices.here.steam_cloud(SteamCloud::CantTell);
    let cloud = devices.tmp.path().join("cloud");
    devices.here.meanwhile(&format!("mv '{0}' '{0} away'", cloud.display()));
    let run = devices.here.launch("cloud", "played here");
    assert_eq!((run.started_with.as_deref(), told(&run)), (None, vec![LEFT_THERE, FAILED]));
    assert_eq!(devices.here.saves(), "the first");
}

/// No saves here (deleted, or a new device): the ones in the cloud are offered
/// all the same.
#[test]
fn asks_when_there_are_none_here() {
    let devices = Devices::new();
    devices.here.steam_cloud(SteamCloud::CantTell);
    fs::remove_file(devices.here.save_file()).unwrap();
    let run = devices.here.launch("cloud", "played here");
    assert_eq!((run.started_with.as_deref(), told(&run)), (Some("newer, from the deck"), vec![LEFT_THERE]));
    assert!(run.shown[0].text.contains("This PC: no saves"), "{}", run.shown[0].text);
    assert_eq!(run.shown[0].compare.as_ref().unwrap().here, None);
}

/// Some of the saves are missing here, with the folder they belong in: they come
/// back before the game starts as long as Steam Cloud is off. While that can't be
/// told the user is asked first, also when the saves here changed and went up: the
/// game would start without those files, and nobody would say so.
#[test]
fn asks_before_it_starts_without_some_files() {
    let devices = Devices::new();
    let (here, profile) = (&devices.here, devices.tmp.path().join("profile"));
    here.launch("cancel", "played here");
    here.also_saves_in(&profile);
    here.launch("cancel", "played here");
    let lost = || fs::remove_dir_all(&profile).unwrap();
    let back = || fs::read_to_string(profile.join("profile.dat")).ok();

    lost();
    let run = here.launch("cancel", "played here");
    assert_eq!((run.started_with.as_deref(), told(&run), back().as_deref()), (Some("played here"), vec![], Some(PROFILE)));

    // Not started: nothing is written.
    here.steam_cloud(SteamCloud::CantTell);
    lost();
    let run = here.launch("cancel", "played here");
    assert_eq!((run.started_with.as_deref(), told(&run), back()), (None, vec![LEFT_THERE], None));
    let asked = &run.shown[0];
    assert!(asked.text.contains("Some saves of \"Fake Game\" are missing here"), "{}", asked.text);
    let two = asked.compare.as_ref().unwrap();
    let now = two.here.as_ref().unwrap();
    assert_eq!((two.there.files, now.files), (Some(2), Some(1)));
    assert!(!two.there.newer && !now.newer && !two.conflict, "what is missing is offered, not a newer save: {two:?}");

    // Started without them: they stay in the cloud, and are asked about again.
    let run = here.launch("local", "played here");
    assert_eq!((run.started_with.as_deref(), told(&run), back()), (Some("played here"), vec![LEFT_THERE], None));

    // Written back, and nothing else is.
    let run = here.launch("cloud", "played here");
    assert_eq!((run.started_with.as_deref(), told(&run), back().as_deref()), (Some("played here"), vec![LEFT_THERE], Some(PROFILE)));
    lost();
    here.save("changed without it");
    let run = here.launch("cloud", "played on here");
    assert_eq!((run.started_with.as_deref(), told(&run), back().as_deref()), (Some("changed without it"), vec![LEFT_THERE], Some(PROFILE)));

    let run = here.launch("cancel", "played on here");
    assert_eq!((run.started_with.as_deref(), told(&run)), (Some("played on here"), vec![]));
    assert_eq!((here.newest().as_str(), here.mode()), ("here", StoreMode::Managed));
}

/// Steam Cloud on again, as a launch finds before the game or only after it: the
/// user is told that the game is backed up from now on, once.
#[test]
fn told_that_steam_cloud_is_on_again() {
    for before in [true, false] {
        let devices = Devices::new();
        let here = &devices.here;
        if before {
            here.steam_cloud(SteamCloud::On);
        } else {
            here.steam_cloud(SteamCloud::CantTell);
            write(&here.here.join("then.vdf"), &switches(SteamCloud::On));
        }
        let run = here.launch("local", "played here");
        let shown = if before { vec![ON_AGAIN] } else { vec![LEFT_THERE, ON_AGAIN] };
        assert_eq!((run.started_with.as_deref(), told(&run)), (Some("the first"), shown));
        assert_eq!(here.mode(), StoreMode::Backup);
        let run = here.launch("local", "played on here");
        assert_eq!((run.started_with.as_deref(), told(&run)), (Some("played here"), NOTHING.to_vec()));
    }
}
