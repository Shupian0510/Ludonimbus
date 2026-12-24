//! A device, with a data folder and a Steam of its own, that starts its game
//! through the launch wrapper as it is built. Shell scripts stand in for the
//! game, and for the app, which shows what the wrapper asks.

use ludonimbus_core::config::{self, CloudConfig, HandheldMode};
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

/// The game: it notes the save that it starts with, does what `playing` says,
/// and saves what it was started with.
const GAME: &str = r#"#!/bin/sh
cp "$SAVE" "$HERE/started-with"
if [ -e "$HERE/playing" ]; then mv "$HERE/playing" "$HERE/played"; . "$HERE/played"; fi
printf %s "$1" > "$SAVE"
"#;

/// The app: it keeps what it is to show, and whether the game had started by
/// then, does what `meanwhile` says, and gives the next of `$ANSWERS`.
const APP: &str = r#"#!/bin/sh
nth=$(ls "$HERE/shown" | wc -l)
cp "$2" "$HERE/shown/$nth.json"
[ -e "$HERE/started-with" ] || echo >> "$HERE/before"
if [ -e "$HERE/meanwhile" ]; then mv "$HERE/meanwhile" "$HERE/done"; . "$HERE/done"; fi
answer="$2.answer"
set -- $ANSWERS cancel cancel cancel cancel cancel
shift "$nth"
printf '{"choice":"%s"}' "$1" > "$answer"
"#;

/// Who keeps the saves of the game on a device.
#[derive(Clone, Copy, PartialEq)]
pub enum Kept {
    /// Steam Cloud; Ludonimbus only backs them up.
    BySteam,
    /// Ludonimbus, which syncs them.
    ByUs,
}

pub struct Pc {
    here: PathBuf,
}

impl Pc {
    fn new(here: PathBuf, cloud: &Path, kept: Kept) -> Pc {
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
        write(&steam::sharedconfig_path(&pc.steam(), ACCOUNT), &vdf("UserRoamingConfigStore", ""));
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
        if kept == Kept::ByUs {
            let off = r#""apps" { "1000" { "CloudEnabled" "0" } }"#;
            write(&steam::sharedconfig_path(&pc.steam(), ACCOUNT), &vdf("UserRoamingConfigStore", off));
            steamcloud::take_over(&Ctx::load().unwrap(), KEY, true).unwrap();
        }
        pc
    }

    /// This process is that device from now on.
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

    /// Somebody changes the save without Ludonimbus: Steam Cloud, where it
    /// keeps them.
    pub fn save(&self, text: &str) {
        write(&self.save_file(), text);
    }

    pub fn saved(&self) -> String {
        fs::read_to_string(self.save_file()).unwrap()
    }

    /// 「自动同步」 of the game, off: it is backed up by hand only.
    pub fn no_auto_sync(&self) {
        self.activate();
        games::update_game(KEY, |g| {
            g.auto_sync = false;
            Ok(())
        })
        .unwrap();
    }

    /// The user syncs in the app, or backs up where Steam Cloud keeps them.
    pub fn sync(&self) -> Outcome {
        self.activate();
        let ctx = Ctx::load().unwrap();
        sync::sync(&ctx, &ctx.game(KEY).unwrap(), Resolution::Auto, Trigger::SyncNow).unwrap()
    }

    /// The same, and that made a new version.
    pub fn uploads(&self) {
        let out = self.sync();
        assert!(matches!(out, Outcome::Uploaded { .. }), "{out:?}");
    }

    /// `script` runs while the user reads what they are asked first.
    pub fn while_they_choose(&self, script: &str) {
        fs::write(self.here.join("meanwhile"), script).unwrap();
    }

    /// `script` runs while the game does.
    pub fn while_it_plays(&self, script: &str) {
        fs::write(self.here.join("playing"), script).unwrap();
    }

    /// Steam starts the game. The user gives `answers`, one by one, and saves
    /// `text` while playing.
    pub fn launch(&self, answers: &[&str], text: &str) -> Launch {
        self.activate();
        let mut cmd = Command::new(RUNNER);
        cmd.args(["--game", KEY, "--"]).arg(self.here.join("game.sh")).arg(text);
        cmd.env("LUDONIMBUS_APP", self.here.join("app.sh")).env("ANSWERS", answers.join(" "));
        cmd.env("HERE", &self.here).env("HOME", &self.here).env("SAVE", self.save_file());
        // No window on the screen of who runs the tests.
        cmd.env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY").env_remove("DBUS_SESSION_BUS_ADDRESS");
        let ended = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().unwrap();
        assert!(ended.success(), "{ended}");
        let left = |name: &str| {
            let text = fs::read_to_string(self.here.join(name)).ok();
            let _ = fs::remove_file(self.here.join(name));
            text
        };
        Launch { started_with: left("started-with"), before: left("before").map_or(0, |b| b.lines().count()), shown: self.shown() }
    }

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
pub struct Launch {
    /// `None`: the game wasn't started.
    pub started_with: Option<String>,
    /// What the user was asked and told.
    pub shown: Vec<Request>,
    /// How many of them before the game started.
    pub before: usize,
}

/// One cloud, and the devices of a test. One test at a time: which device
/// this process is goes by its environment.
pub struct Cloud {
    tmp: tempfile::TempDir,
    _one: MutexGuard<'static, ()>,
}

impl Cloud {
    pub fn new() -> Cloud {
        static ONE: Mutex<()> = Mutex::new(());
        let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let cloud = Cloud { tmp: tempfile::tempdir().unwrap(), _one: one };
        fs::create_dir_all(cloud.folder()).unwrap();
        cloud
    }

    pub fn folder(&self) -> PathBuf {
        self.tmp.path().join("cloud")
    }

    /// A device named `name`, which has the game and "the first" as its save.
    pub fn pc(&self, name: &str, kept: Kept) -> Pc {
        Pc::new(self.tmp.path().join(name), &self.folder(), kept)
    }
}

fn vdf(of: &str, inner: &str) -> String {
    format!(r#""{of}" {{ "Software" {{ "Valve" {{ "Steam" {{ {inner} }} }} }} }}"#)
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}
