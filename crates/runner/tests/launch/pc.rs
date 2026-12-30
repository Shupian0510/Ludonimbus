//! A device, with a data folder and a Steam of its own, that starts its game
//! through the launch wrapper as it is built. Shell scripts stand in for the
//! game, and for the app, which shows what the wrapper asks.

use ludonimbus_core::cloud::v2;
use ludonimbus_core::config::{self, CloudConfig, HandheldMode};
use ludonimbus_core::games::{self, FoundChoice};
use ludonimbus_core::played::Sitting;
use ludonimbus_core::prompt::Request;
use ludonimbus_core::snapshot::{SnapshotSummary, Trigger};
use ludonimbus_core::sync::{self, Ctx, Outcome, Resolution};
use ludonimbus_core::{state, steam, steamcloud};
use std::ffi::OsStr;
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
if [ -e "$SAVE" ]; then cp "$SAVE" "$HERE/started-with"; else printf '(no save)' > "$HERE/started-with"; fi
if [ -e "$HERE/playing" ]; then mv "$HERE/playing" "$HERE/played"; . "$HERE/played"; fi
mkdir -p "$(dirname "$SAVE")"
printf %s "$1" > "$SAVE"
"#;
/// What it notes when there is none.
pub const NO_SAVE: &str = "(no save)";

/// What tells the texts apart that the user is shown.
pub const NONE_HERE: &str = "This PC has no saves of \"Fake Game\"; the cloud does.";
pub const NOTHING_NEW: &str = "The cloud has several saves of \"Fake Game\" that differ, and there is no new progress on this PC.";
pub const BOTH_CHANGED: &str = "Both this PC and the cloud have new changes to the saves of \"Fake Game\".";
pub const CANT_TELL: &str = "Nobody can tell whether one of these went on from the other.";
pub const BEGUN_ANEW: &str = "You chose \"Play without saves\" at an earlier launch.";
pub const FAILED: &str = "Syncing saves before launch failed";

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
    pub fn activate(&self) {
        std::env::set_var("LUDONIMBUS_HOME", self.here.join("data"));
        std::env::set_var("LUDONIMBUS_RUNNER", RUNNER);
    }

    /// Everything of this device: `data` in it is Ludonimbus' own.
    pub fn folder(&self) -> &Path {
        &self.here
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

    /// The saves here are gone, or were never here.
    pub fn has_no_saves(&self) {
        fs::remove_file(self.save_file()).unwrap();
    }

    /// What it knew of its syncs is gone, not its saves.
    pub fn forgets(&self) {
        fs::remove_file(self.here.join("data/state.json")).unwrap();
    }

    /// It waits for the cloud for a second only, and then starts the game: for
    /// a launch without the cloud.
    pub fn waits_a_second(&self) {
        self.activate();
        config::update(|c| {
            c.launch_wait_secs = 1;
            Ok(())
        })
        .unwrap();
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

    /// Played on from what the cloud has, seen from start to end, and uploaded.
    pub fn plays(&self, text: &str) {
        self.sync();
        let (game, since) = (config::load().unwrap().game(KEY).unwrap().clone(), chrono::Utc::now());
        sync::note_start(&game, since);
        self.save(text);
        sync::note_end(&game, &Sitting::new(since));
        self.uploads();
    }

    /// The user restores the newest version that has just `text` in it.
    pub fn goes_back_to(&self, text: &str) {
        self.restores(self.versions().iter().rfind(|v| v.total_size == text.len() as u64).unwrap(), text);
    }

    /// The same of the oldest version with it: those are a copy of that then.
    pub fn goes_back_to_the_oldest(&self, text: &str) {
        self.restores(self.versions().iter().find(|v| v.total_size == text.len() as u64).unwrap(), text);
    }

    fn restores(&self, version: &SnapshotSummary, text: &str) {
        let ctx = Ctx::load().unwrap();
        sync::restore(&ctx, &ctx.game(KEY).unwrap(), &version.id).unwrap();
        assert_eq!(self.saved(), text);
    }

    /// Whether it is at the newest version, as far as it knows.
    pub fn is_at_the_newest(&self) -> bool {
        let newest: Vec<String> = self.versions().into_iter().filter(|v| v.head).map(|v| v.id).collect();
        state::game(KEY).last_synced_id.is_some_and(|id| newest == [id])
    }

    fn versions(&self) -> Vec<SnapshotSummary> {
        self.activate();
        Ctx::load().unwrap().cloud().unwrap().list_snapshots(KEY).unwrap()
    }

    /// The devices that made the newest versions, by name.
    pub fn newest(&self) -> Vec<String> {
        let mut by: Vec<String> = self.versions().into_iter().filter(|v| v.head).map(|v| v.device_name).collect();
        by.sort();
        by
    }

    /// Its clock is an hour ahead, and so is the time of what it uploaded.
    pub fn clock_is_ahead(&self, cloud: &Cloud) {
        let name = self.here.file_name().unwrap().to_string_lossy();
        let own: Vec<_> = self.versions().into_iter().filter(|v| v.device_name == name).collect();
        let line = Ctx::load().unwrap().cloud().unwrap().line_path(KEY).unwrap().unwrap();
        for v in own {
            let [was, is] = [v.created_at, v.created_at + chrono::Duration::hours(1)].map(|time| serde_json::to_string(&time).unwrap());
            for file in [v2::manifest_path(&line, &v.id), v2::index_path(&line)] {
                let file = cloud.folder().join(file);
                let text = fs::read_to_string(&file).unwrap();
                assert!(text.contains(&was), "{was} in {text}");
                fs::write(&file, text.replace(&was, &is)).unwrap();
            }
        }
    }

    /// Whether the newest version says that a program saw it being played.
    pub fn says_it_was_played(&self, cloud: &Cloud) -> bool {
        let newest = self.versions().into_iter().find(|v| v.head).unwrap();
        let line = Ctx::load().unwrap().cloud().unwrap().line_path(KEY).unwrap().unwrap();
        let version = fs::read(cloud.folder().join(v2::manifest_path(&line, &newest.id))).unwrap();
        let version: serde_json::Value = serde_json::from_slice(&version).unwrap();
        version["info"]["played"] == true
    }

    /// Whether the cloud has a version this device made with just `text` in it.
    pub fn kept(&self, text: &str) -> bool {
        let name = self.here.file_name().unwrap().to_string_lossy();
        self.versions().iter().any(|v| v.device_name == name && v.total_size == text.len() as u64)
    }

    /// Whether the cloud has one with it, whoever made that.
    pub fn has_version_with(&self, text: &str) -> bool {
        self.versions().iter().any(|v| v.total_size == text.len() as u64)
    }

    /// `script` runs while the user reads what they are asked first.
    pub fn while_they_choose(&self, script: &str) {
        fs::write(self.here.join("meanwhile"), script).unwrap();
    }

    /// `script` runs while the game does.
    pub fn while_it_plays(&self, script: &str) {
        fs::write(self.here.join("playing"), script).unwrap();
    }

    /// While it does, `other` plays too, from the start to the end, and saves
    /// `text`.
    pub fn while_it_plays_so_does(&self, other: &Pc, text: &str) {
        let quoted = |word: &OsStr| format!("'{}'", word.to_string_lossy());
        let cmd = other.command(&[], text);
        let envs = cmd.get_envs().filter_map(|(name, value)| Some(format!("{}={}", name.to_string_lossy(), quoted(value?))));
        let words = [cmd.get_program()].into_iter().chain(cmd.get_args()).map(quoted);
        self.while_it_plays(&envs.chain(words).collect::<Vec<_>>().join(" "));
    }

    /// The command Steam starts it with.
    fn command(&self, answers: &[&str], text: &str) -> Command {
        let mut cmd = Command::new(RUNNER);
        cmd.args(["--game", KEY, "--"]).arg(self.here.join("game.sh")).arg(text);
        cmd.env("LUDONIMBUS_HOME", self.here.join("data")).env("LUDONIMBUS_RUNNER", RUNNER);
        cmd.env("LUDONIMBUS_APP", self.here.join("app.sh")).env("ANSWERS", answers.join(" "));
        cmd.env("HERE", &self.here).env("HOME", &self.here).env("SAVE", self.save_file());
        // No window on the screen of who runs the tests.
        cmd.env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY").env_remove("DBUS_SESSION_BUS_ADDRESS");
        cmd
    }

    /// Steam starts the game. The user gives `answers`, one by one, and saves
    /// `text` while playing.
    pub fn launch(&self, answers: &[&str], text: &str) -> Launch {
        self.activate();
        let ended = self.command(answers, text).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().unwrap();
        // Shown when the test fails.
        println!("{}", fs::read_to_string(self.here.join("data/logs/runner.log")).unwrap_or_default());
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

impl Launch {
    /// Which of the texts each of them was, and whose version it was about.
    pub fn told(&self) -> Vec<(&str, &str)> {
        self.shown.iter().map(|r| (which(r), r.compare.as_ref().map_or("", |c| c.there.device.as_str()))).collect()
    }
}

/// The one of the texts above that `shown` has.
pub fn which(shown: &Request) -> &'static str {
    let texts = [NONE_HERE, NOTHING_NEW, BOTH_CHANGED, BEGUN_ANEW, CANT_TELL, FAILED];
    let all: Vec<_> = texts.into_iter().filter(|t| shown.text.contains(t)).collect();
    let [one] = all[..] else { panic!("{all:?} in {}: {}", shown.title, shown.text) };
    one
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

    /// It can't be reached from now on, until this script brings it back.
    pub fn goes_away(&self) -> String {
        let (folder, away) = (self.folder(), self.folder().with_extension("away"));
        fs::rename(&folder, &away).unwrap();
        format!("mv '{}' '{}'", away.display(), folder.display())
    }

    /// A device named `name`, which has the game and "the first" as its save.
    pub fn pc(&self, name: &str, kept: Kept) -> Pc {
        Pc::new(self.tmp.path().join(name), &self.folder(), kept)
    }
}

fn vdf(of: &str, inner: &str) -> String {
    format!(r#""{of}" {{ "Software" {{ "Valve" {{ "Steam" {{ {inner} }} }} }} }}"#)
}

pub fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}
