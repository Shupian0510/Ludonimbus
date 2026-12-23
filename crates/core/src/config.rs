//! User configuration stored at `%APPDATA%\Ludonimbus\config.json`.
//!
//! **A configuration that is lost comes back.** Everything the user set up is
//! in this one file: which cloud, every game and where it is, this device's
//! id. So each time it is written with something to lose in it, a copy is
//! kept beside it (`config.last.json`). A `config.json` that is gone, isn't
//! valid, or was replaced by an empty one is put back from that copy the
//! next time it is read ([`load`]): no sign-in to repeat, no library to
//! add again, and the device stays the same device to its cloud.

use crate::{lockfile::FileLock, paths, util};
use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppConfig {
    pub version: u32,
    pub device: DeviceConfig,
    pub cloud: CloudConfig,
    pub steam: SteamConfig,
    pub retention: Retention,
    /// Seconds to wait for the cloud before treating it as offline.
    pub network_timeout_secs: u64,
    pub games: Vec<GameEntry>,
    /// The cloud used before the last switch, until its data has been copied
    /// to the new one (or the user declined).
    pub previous_cloud: Option<CloudConfig>,
    /// Interface language: "system" (Windows display language), "zh-CN" or "en".
    pub language: String,
    /// First-run guide. Stays on this PC.
    pub onboarding: Onboarding,
    /// Steam screenshots of linked games in the cloud.
    pub screenshots: ScreenshotMode,
    /// Handheld mode: the launch wrapper asks its questions in a full-screen
    /// window instead of system dialogs, and "Off" also keeps Ludonimbus
    /// from opening in the handheld view by itself (see [`crate::handheld`]).
    pub handheld: HandheldMode,
    /// The Switch client's connection over the local network (see
    /// [`crate::nxlan`]). Off unless the user turns it on.
    pub nx_lan: bool,
    /// Games on this device keep their saves to themselves unless told
    /// otherwise: a game that hasn't synced here yet gets a save line of its
    /// own instead of joining the one its other devices share
    /// (docs/archive/plan-v2.md, section 7).
    pub independent_saves: bool,
    /// A version of a game that is new to this device syncs by itself with
    /// another version that keeps the same save files, as the app's rules
    /// say: the Switch and its emulators, a game on two platforms
    /// ([`crate::versions`]). On unless turned off; for one game the switches
    /// on its page decide.
    pub cross_sync: bool,
    /// Before playing, how long the launch wrapper waits for the cloud at
    /// most; then the game starts with the saves on this device. A newer
    /// version that is being downloaded by then is waited for, unless the
    /// user says not to (docs/archive/plan-v2.md, section 5.5).
    pub launch_wait_secs: u64,
    /// After playing, how long the launch wrapper waits for the upload; the
    /// rest is done in the background.
    pub exit_wait_secs: u64,
    /// After playing, always wait until the upload is done (for someone who
    /// turns the device off right after).
    pub wait_for_upload: bool,
    /// While the app is in the tray, a system notification when a game that
    /// isn't brought up to date by itself gets newer saves in the cloud
    /// (docs/archive/plan-positioning.md, section 6). On unless turned off.
    pub cloud_newer_notifications: bool,
    /// Games Steam installs from now on are backed up by themselves
    /// ([`crate::steamcloud::backup_new`]): Steam Cloud keeps syncing them,
    /// Ludonimbus keeps a history.
    pub steam_auto_backup: bool,
    /// Newer game rules are downloaded once a day, without a release
    /// ([`crate::rulepack`]). On unless turned off.
    pub rule_updates: bool,
    /// Upload the saves of a game while it is played, too
    /// ([`crate::checkpoints`]): the background service on Linux, for a
    /// handheld that is put to sleep with the game open.
    pub backup_while_playing: bool,
    /// Starting with the computer was turned on by default once on this
    /// device (the app's `autostart.rs`). Whether it is on is the system's
    /// own setting; this only keeps the default from coming back after the
    /// user turned it off.
    pub autostart_applied: bool,
    /// Folders a game platform's games are in that its own records don't
    /// name, by platform ([`crate::stores::PLATFORMS`], never Steam): picked
    /// by the user, or found on a drive by "find again"
    /// ([`crate::stores::find_dirs`]). The games there are read as that
    /// platform's ([`crate::stores::chosen_games`]). Stays on this PC.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub platform_dirs: BTreeMap<String, Vec<PathBuf>>,
    /// The library's own collection in Steam, through the Steam plugin
    /// ([`crate::steamcollections`]): this device's copy of what is chosen
    /// for it on all of them ([`crate::collections`]).
    pub steam_collections: SteamCollections,
}

/// The collection in Steam that holds every game of the library, kept by the
/// Steam plugin ([`crate::steamcollections`]). What is chosen for the other
/// collections (「收藏夹」) is in the cloud alone, like their games
/// ([`crate::collections`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SteamCollections {
    pub enabled: bool,
    /// What it is called (renamed in Steam, the new name comes back here).
    pub name: String,
    /// When this was chosen, on this device or another; `None` before 1.2.0.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<chrono::DateTime<chrono::Utc>>,
}

impl Default for SteamCollections {
    fn default() -> Self {
        SteamCollections { enabled: true, name: "Ludonimbus".into(), at: None }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum HandheldMode {
    /// When Steam starts the game from Big Picture / Game Mode, or the Xbox
    /// full screen experience is on.
    #[default]
    Auto,
    On,
    Off,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ScreenshotMode {
    /// Screenshots stay on this PC (they can take a lot of cloud space).
    #[default]
    Off,
    /// Upload screenshots taken on this PC.
    Upload,
    /// Upload, and download the other devices' into this PC's Steam.
    Sync,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
pub struct Onboarding {
    /// When the guide was finished or closed; `None` = not seen yet.
    pub done_at: Option<chrono::DateTime<chrono::Utc>>,
    /// What the user said they use Ludonimbus for (emulators, recomps, steamThirdParty, multiDevice).
    pub usage: Vec<String>,
}

/// The configuration's version. 2 since 1.0: a game may say which save line
/// it shares and through which folders. 3 since 1.2: a game's own save
/// locations replace those of Ludusavi's database ([`upgrade`]). Older
/// versions of Ludonimbus read a newer file as it is and leave out what they
/// don't know when they write it.
pub const VERSION: u32 = 3;

/// Bring a configuration an older version wrote up to this one. Before 3,
/// a scan of a game with a title in Ludusavi's database read only what
/// Ludusavi found, whatever save locations the user had added, and a
/// restore allowed both: such a game gets the [`crate::spec::LUDUSAVI`]
/// line at the top of its locations, so it keeps Ludusavi's and theirs, and
/// the user sees both and can take out either. Says which games changed.
///
/// A file goes on saying an older version until the first write ([`Files::write`]),
/// so this runs on every read until then and gives the same result each
/// time. An older Ludonimbus that writes the file again makes it older: a
/// game that has since dropped the line gets it back when this version
/// reads it, and keeps Ludusavi's locations rather than lose them.
fn upgrade(cfg: &mut AppConfig) -> Vec<String> {
    let mut changed = Vec::new();
    if cfg.version >= 3 {
        return changed;
    }
    for g in &mut cfg.games {
        if g.ludusavi_title.is_some() && !g.saves.is_empty() && !g.saves.iter().any(|s| crate::spec::is_ludusavi(s)) {
            g.saves.insert(0, crate::spec::LUDUSAVI.to_string());
            changed.push(g.key.clone());
        }
    }
    changed
}

/// [`upgrade`] a configuration just read, saying in the log once in a
/// while which games it changed (it runs on every read until the file is
/// written again).
fn read_upgraded(cfg: &mut AppConfig) {
    static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let changed = upgrade(cfg);
    if !changed.is_empty() && !SAID.swap(true, std::sync::atomic::Ordering::Relaxed) {
        crate::logger::log(
            "app",
            format!("these games keep the save locations of Ludusavi's database next to their own ({{ludusavi}}): {}", changed.join(", ")),
        );
    }
}

impl Default for AppConfig {
    fn default() -> Self {
        AppConfig {
            version: VERSION,
            device: DeviceConfig::generate(),
            cloud: CloudConfig::None,
            steam: SteamConfig::default(),
            retention: Retention::default(),
            network_timeout_secs: 8,
            games: Vec::new(),
            previous_cloud: None,
            language: "system".into(),
            onboarding: Onboarding::default(),
            screenshots: ScreenshotMode::Off,
            handheld: HandheldMode::Auto,
            nx_lan: false,
            independent_saves: false,
            cross_sync: true,
            launch_wait_secs: 10,
            exit_wait_secs: 10,
            wait_for_upload: false,
            cloud_newer_notifications: true,
            steam_auto_backup: false,
            rule_updates: true,
            backup_while_playing: true,
            autostart_applied: false,
            platform_dirs: BTreeMap::new(),
            steam_collections: SteamCollections::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceConfig {
    pub id: String,
    pub name: String,
}

impl Default for DeviceConfig {
    fn default() -> Self {
        Self::generate()
    }
}

impl DeviceConfig {
    pub fn generate() -> Self {
        // A known handheld goes by its model (a Steam Deck's host name is
        // "steamdeck" on every one), else the computer's name.
        let name = crate::handheld::device().or_else(host_name).unwrap_or_else(|| crate::tr!("我的电脑", "My PC"));
        DeviceConfig { id: format!("d-{}", ulid::Ulid::new().to_string().to_lowercase()), name }
    }
}

/// The computer's name: `COMPUTERNAME` on Windows; on Linux `HOSTNAME` (set
/// by interactive shells only) or `/etc/hostname`.
fn host_name() -> Option<String> {
    let env = |k: &str| std::env::var(k).ok();
    env("COMPUTERNAME")
        .or_else(|| env("HOSTNAME"))
        .or_else(|| if cfg!(unix) { std::fs::read_to_string("/etc/hostname").ok() } else { None })
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, TS)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum CloudConfig {
    #[default]
    None,
    /// Any folder: a NAS share, a USB drive, or a folder synced by
    /// Google Drive for desktop / OneDrive.
    LocalFolder { path: PathBuf },
    GoogleDrive {
        #[serde(default)]
        client_id: String,
        #[serde(default)]
        client_secret: String,
        #[serde(default = "default_drive_folder")]
        folder: String,
        #[serde(default)]
        account: Option<String>,
    },
    /// A WebDAV server: NAS, Nextcloud, Jianguoyun, OpenList / AList.
    /// The password is kept in the Windows Credential Manager.
    WebDav {
        url: String,
        #[serde(default)]
        username: String,
        #[serde(default = "default_drive_folder")]
        folder: String,
    },
    /// S3-compatible object storage (MinIO, Aliyun OSS, Tencent COS, R2…).
    /// The secret key is kept in the Windows Credential Manager.
    S3 {
        endpoint: String,
        #[serde(default)]
        region: String,
        bucket: String,
        #[serde(default = "default_drive_folder")]
        prefix: String,
        access_key_id: String,
        #[serde(default)]
        path_style: bool,
    },
    /// Baidu Netdisk through its open platform. Empty app fields use the
    /// app built into the release. The token is kept in the Windows
    /// Credential Manager.
    BaiduPan {
        #[serde(default)]
        app_key: String,
        #[serde(default)]
        secret_key: String,
        #[serde(default)]
        app_name: String,
        #[serde(default)]
        account: Option<String>,
    },
    /// Quark through the OpenList server Ludonimbus runs (see `openlist`).
    /// The sign-in lives in OpenList's own data folder.
    Quark {
        #[serde(default = "default_drive_folder")]
        folder: String,
    },
    /// Baidu Netdisk through the same OpenList server, signed in on
    /// OpenList's token page (its own Baidu app, so no app of one's own is
    /// needed); the tokens live in OpenList's data folder and are renewed
    /// through OpenList's token service.
    BaiduOpenList {
        #[serde(default = "default_drive_folder")]
        folder: String,
    },
}

/// Which kind of cloud a [`CloudConfig`] is: the `kind` it has in JSON
/// (and [`crate::cloud::kind_id`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum CloudKind {
    None,
    LocalFolder,
    GoogleDrive,
    WebDav,
    S3,
    BaiduPan,
    Quark,
    BaiduOpenList,
}

impl CloudConfig {
    pub fn kind(&self) -> CloudKind {
        match self {
            CloudConfig::None => CloudKind::None,
            CloudConfig::LocalFolder { .. } => CloudKind::LocalFolder,
            CloudConfig::GoogleDrive { .. } => CloudKind::GoogleDrive,
            CloudConfig::WebDav { .. } => CloudKind::WebDav,
            CloudConfig::S3 { .. } => CloudKind::S3,
            CloudConfig::BaiduPan { .. } => CloudKind::BaiduPan,
            CloudConfig::Quark { .. } => CloudKind::Quark,
            CloudConfig::BaiduOpenList { .. } => CloudKind::BaiduOpenList,
        }
    }
}

fn default_drive_folder() -> String {
    "Ludonimbus".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct SteamConfig {
    /// Steam install folder; auto-detected when empty.
    pub root: Option<PathBuf>,
    /// Steam account id (the folder name under `userdata`).
    pub account: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
pub struct Retention {
    /// Always keep this many newest automatic snapshots.
    pub keep_recent: usize,
    /// Additionally keep the newest snapshot of each day for this many days.
    pub keep_daily_days: i64,
}

impl Default for Retention {
    fn default() -> Self {
        Retention { keep_recent: 20, keep_daily_days: 30 }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct GameEntry {
    /// Stable id shared by all devices; also the cloud folder name.
    pub key: String,
    /// What the game is called on screen and in Steam: the user can change
    /// it any time, and nothing is matched by it once changed ([`Self::title`]).
    pub name: String,
    /// The name the game's sources know it by (its rule, the emulator's
    /// list, Ludusavi's database, the store), kept when the user renames it:
    /// versions, save locations and artwork are matched by it
    /// ([`crate::games::match_name`]). `None`: never renamed since 1.0, so
    /// `name` is that name still.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Built-in adapter providing the save rules (see `adapters/builtin.yaml`).
    pub adapter: Option<String>,
    /// Real game executable (what the Steam shortcut used to launch).
    pub exe: Option<PathBuf>,
    /// Original launch arguments.
    pub args: String,
    /// Working directory; defaults to the exe folder.
    pub work_dir: Option<PathBuf>,
    /// Game folder for `{install}`; defaults to the exe folder.
    pub install: Option<PathBuf>,
    /// Save patterns; when non-empty they replace the adapter's, and the
    /// locations of `ludusavi_title` in Ludusavi's database unless the
    /// [`crate::spec::LUDUSAVI`] line is among them ([`crate::spec::effective`]).
    pub saves: Vec<String>,
    pub exclude: Vec<String>,
    pub wait_for: Vec<String>,
    /// Extra named roots usable in patterns, e.g. `{"data": "{appdata}/Foo"}`.
    pub roots: BTreeMap<String, String>,
    /// The game's title in Ludusavi's database: what it is (other versions,
    /// artwork and its kind are matched by it), and where its saves are
    /// while it has no `saves` of its own, or keeps Ludusavi's with the
    /// [`crate::spec::LUDUSAVI`] line.
    pub ludusavi_title: Option<String>,
    /// The save locations of `ludusavi_title` in Ludusavi's database, as
    /// patterns like `saves` (worked out on this device from the database's
    /// rules, [`crate::games::ludusavi_saves`]). While they are the game's
    /// (see `ludusavi_title`), a scan still asks Ludusavi, and a restore
    /// writes only files under these, the user's own `saves`, or files a
    /// scan finds now. Shown in the game's settings as what an empty list
    /// means.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ludusavi_saves: Vec<String>,
    /// What `ludusavi_saves` were worked out from (Ludusavi's version and
    /// database, the title, the game's folders here), so they are worked
    /// out again once that changes. `None`: not yet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ludusavi_from: Option<String>,
    /// Upload when the game process exits instead of waiting for the
    /// launcher to close. `None` = the adapter's default.
    pub upload_on_game_exit: Option<bool>,
    pub steam: Option<SteamLink>,
    /// A game installed through Steam itself (not a non-Steam shortcut,
    /// that is [`GameEntry::steam`]): whether Steam Cloud or Ludonimbus
    /// keeps its saves (docs/archive/plan-v2.md, section 8; [`crate::steamcloud`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub store: Option<StoreLink>,
    #[serde(default = "yes")]
    pub auto_sync: bool,
    /// Library group chosen by the user (e.g. an emulator's name for a game
    /// added with its own save folders); `None` = the detected source, see
    /// [`crate::games::source`].
    pub source: Option<String>,
    /// Which game this is, set by the user: entries with the same value are
    /// versions of one game in the save library (`solo:…` = not the same as
    /// any other). `None` = worked out from [`crate::savelib::ids`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub game: Option<String>,
    /// The save line this version follows in the cloud: `main` is the one
    /// the game's devices share, any other a line of its own
    /// (docs/archive/plan-v2.md, section 7). `None`: nothing was chosen; it is the
    /// shared line, unless the device's default says otherwise the first
    /// time the game syncs ([`AppConfig::independent_saves`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    /// The game record in the connected cloud whose saves this version
    /// continues, once it turned out to be a version of a game the cloud
    /// has under another key (docs/archive/plan-v2.md, section 6). `None`: the
    /// record named like its key. Forgotten when another cloud is connected.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub record: Option<String>,
    /// Which folder of the save line it shares is which folder of this
    /// version, when it keeps the same saves elsewhere than the version the
    /// line began with ([`crate::bind`]). Empty: its files are the line's
    /// as they are. Goes with `record`, and is forgotten with it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bind: Vec<crate::bind::Bind>,
    /// Which folder of the game's own save line is which folder on this
    /// device, where the line holds them under other paths
    /// ([`crate::placement`]). Save locations belong to the device: another
    /// device may keep the same saves in quite another folder, and its
    /// versions name them by its paths. Worked out from the files, or what
    /// the user chose; only used while the game reads its line as it is
    /// (`bind` empty). Never sent to the cloud.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub folders_here: Vec<crate::bind::Bind>,
    /// Save lines of the game the user chose not to share with this
    /// version, by the files they hold ([`crate::cloud::v2::Line::def`]):
    /// not suggested again.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub declined: Vec<String>,
    /// The game platform that installed it on this device (one of
    /// [`crate::stores::PLATFORMS`] but Steam, whose games say so by
    /// [`GameEntry::store`]), when it was added from that platform's list or
    /// a scan learned it later. The Games page sorts games by it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub installed_by: Option<String>,
    /// The game on SteamGridDB the user took artwork from: the artwork
    /// picker searches for it, and automatic artwork comes from it
    /// ([`crate::autoart`]). Its name there is often English while the
    /// game's own name, the one Steam shows, is the user's language.
    /// `None`: found by the game's name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub art_game: Option<ArtGame>,
    /// The user's corrections to the game's playtime (the game page's
    /// playtime panel, [`crate::playfix`]): clocks not to count, titles to
    /// count that weren't matched. Carried in the cloud's card, so every
    /// device counts the same.
    #[serde(skip_serializing_if = "PlaytimeFix::is_empty")]
    pub playtime_fix: PlaytimeFix,
}

/// Corrections to a game's playtime ([`GameEntry::playtime_fix`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
pub struct PlaytimeFix {
    /// Clocks not counted, by their id: `source|scope|title`, the scope being
    /// the account a count is kept for, or `@<device id>` for a device's own
    /// ([`crate::playtime`]).
    pub excluded: Vec<String>,
    /// Titles of a platform counted for the game too.
    pub linked: Vec<PlaytimeLink>,
    /// When it was last changed: the newest of the devices' wins.
    pub at: Option<chrono::DateTime<chrono::Utc>>,
}

impl PlaytimeFix {
    pub fn is_empty(&self) -> bool {
        self.excluded.is_empty() && self.linked.is_empty() && self.at.is_none()
    }
}

/// A title of a platform the user counts for a game: a Steam app id, a
/// console title id or disc id, an Epic app name, an Xbox title id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PlaytimeLink {
    /// Who counts it: `steam`, `epic`, `xbox`, an emulator rule.
    pub source: String,
    pub title: String,
}

/// A game on SteamGridDB ([`GameEntry::art_game`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ArtGame {
    pub id: u64,
    pub name: String,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct SteamLink {
    pub account: String,
    pub appid: u32,
    /// Whether the shortcut currently launches through `ludonimbus-run`.
    pub enabled: bool,
    /// Shortcut fields before we wrapped it, restored on disable.
    pub original: Option<OriginalShortcut>,
    /// The shortcut was created by Ludonimbus ("Add to Steam"), so it may be
    /// deleted again when the game is removed.
    #[serde(default)]
    pub created: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct OriginalShortcut {
    pub exe: String,
    pub start_dir: String,
    pub launch_options: String,
    pub icon: String,
}

/// A game installed through Steam, in the library. Its three states: not
/// syncing by itself (`auto_sync` off) is Steam's; [`StoreMode::Backup`]
/// keeps versions of what Steam Cloud syncs; [`StoreMode::Managed`] syncs
/// it like any other game, with Steam Cloud off for it.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct StoreLink {
    /// The Steam account (the folder name under `userdata`).
    pub account: String,
    pub appid: u32,
    pub mode: StoreMode,
    /// The game's launch options in Steam go through the wrapper
    /// (`"<runner>" --game <key> -- %command%`). Stays set when the game
    /// goes back to backup only by itself: the wrapper does no harm there.
    pub wrapper: bool,
    /// The launch options before the wrapper was put in, given back on
    /// hand-back. `None`: there were none.
    pub original_options: Option<String>,
    /// 「同步」 was chosen for it inside Steam, and it waits: handed over once
    /// the game has ended and Steam Cloud is done with it
    /// ([`crate::steamcloud::finish_wanted`]).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub wants_sync: bool,
    /// Steam Cloud is off for the game for Ludonimbus's sake: it was taken
    /// over from Steam Cloud, or a hand-over had a Steam plugin turn the
    /// switch off and went no further (still backup only: nothing syncs it
    /// until the hand-over is done or the switch is on again). Noted before
    /// the switch is turned, and taken back when it reads on after that
    /// (Steam didn't take it); gone once the game is given back to Steam
    /// Cloud, once Steam turns the switch on again for Ludonimbus, or once
    /// it is found on later ([`crate::steamcloud::recheck`]).
    /// Steam Cloud goes on again when Ludonimbus lets go of the game
    /// ([`crate::steamcloud::cloud_back`]). Older versions didn't note it
    /// ([`crate::steamcloud::gives_cloud_back`]).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub cloud_turned_off: bool,
    /// When Steam itself (a Steam plugin) last said that the switch is off,
    /// as it turned it or took the game over. Steam writes its files when it
    /// closes: older than this, they can't tell how the switch is now
    /// ([`crate::steamcloud::Unsure::NotWritten`]). Stays when the game is
    /// given back without a plugin, as those files don't know that it was off,
    /// and when files written since say that it is on: that the game has a
    /// switch is known by it.
    /// `None` when Steam's files said it (taken over with Steam closed), and
    /// in what older versions left.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cloud_turned_off_at: Option<chrono::DateTime<chrono::Utc>>,
}

impl StoreLink {
    /// Steam Cloud isn't off (any more), for Ludonimbus's sake or as Steam
    /// said.
    pub fn cloud_not_off(&mut self) {
        self.cloud_turned_off = false;
        self.cloud_turned_off_at = None;
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StoreMode {
    /// Steam Cloud stays on; Ludonimbus stores versions and never writes
    /// into the game's saves by itself.
    #[default]
    Backup,
    /// Steam Cloud is off for the game; Ludonimbus pulls and uploads.
    Managed,
}

impl GameEntry {
    /// Forget what was settled about this game in the cloud that is
    /// connected: another cloud knows nothing of it.
    pub fn forget_cloud(&mut self) {
        self.record = None;
        self.bind.clear();
        self.declined.clear();
    }

    /// A game installed through Steam whose saves Steam Cloud keeps:
    /// Ludonimbus records their history and writes nothing into them by
    /// itself (docs/archive/plan-v2.md, section 8.2).
    pub fn backup_only(&self) -> bool {
        self.store.as_ref().is_some_and(|s| s.mode != StoreMode::Managed)
    }

    /// A game installed through Steam that is set to 「不备份」, whichever
    /// [`StoreMode`] it had before: Ludonimbus leaves it alone, so 「全部同步」
    /// does too. For any other game, auto-sync turned off only means that it
    /// doesn't sync by itself; the user still can.
    pub fn not_backed_up(&self) -> bool {
        self.store.is_some() && !self.auto_sync
    }
}

impl AppConfig {
    pub fn game(&self, key: &str) -> Option<&GameEntry> {
        self.games.iter().find(|g| g.key == key)
    }

    pub fn game_mut(&mut self, key: &str) -> Option<&mut GameEntry> {
        self.games.iter_mut().find(|g| g.key == key)
    }

    pub fn require_game(&self, key: &str) -> Result<&GameEntry> {
        self.game(key)
            .ok_or_else(|| anyhow!(crate::tr!("找不到游戏「{key}」，请先在 Ludonimbus 里添加", "Game \"{key}\" not found. Add it in Ludonimbus first")))
    }
}

/// The files of one operation, named once: what is read and what is
/// written are in the same folder, whatever happens to the data folder's
/// name in between (tests change it, see [`paths::is_test_program`]).
struct Files {
    config: PathBuf,
    /// The last configuration that had something to lose ([`Files::write`]).
    last: PathBuf,
    /// The copy of another device's configuration that `last` had before.
    before: PathBuf,
    lock: PathBuf,
}

/// What `config.json` is now.
enum Read {
    Missing,
    /// It isn't valid (the message says how).
    Malformed(anyhow::Error),
    There(AppConfig),
}

impl Files {
    fn here() -> Files {
        let config = paths::config_file();
        Files {
            last: config.with_file_name("config.last.json"),
            before: config.with_file_name("config.before.json"),
            lock: config.with_file_name("config.lock"),
            config,
        }
    }

    fn lock(&self) -> Result<FileLock> {
        FileLock::acquire(&self.lock, Duration::from_secs(10))
    }

    /// A file that can't be read (another program keeps it open) is an
    /// error: it isn't lost.
    fn read(&self) -> Result<Read> {
        crate::moment::before(&self.config);
        let bytes = match util::read_retrying(&self.config) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Read::Missing),
            Err(e) => {
                return Err(anyhow::Error::new(e).context(crate::tr!("无法读取配置文件 {}", "Can't read the configuration file {}", self.config.display())))
            }
        };
        Ok(match serde_json::from_str::<AppConfig>(&String::from_utf8_lossy(&bytes)) {
            Ok(mut cfg) => {
                read_upgraded(&mut cfg);
                // Every program reads the configuration first, so this keeps texts made
                // in Rust in the user's language (also after it changes in Settings).
                crate::i18n::set(&cfg.language);
                Read::There(cfg)
            }
            Err(e) => Read::Malformed(anyhow::Error::new(e).context(crate::tr!(
                "配置文件格式错误 {}",
                "The configuration file is malformed: {}",
                self.config.display()
            ))),
        })
    }

    /// The copy, when it holds something to put back.
    fn copy(&self) -> Option<AppConfig> {
        let mut cfg: AppConfig = serde_json::from_slice(&std::fs::read(&self.last).ok()?).ok()?;
        read_upgraded(&mut cfg);
        has_something(&cfg).then_some(cfg)
    }

    /// Read under the lock: `config.json`, put back from the copy if it was
    /// lost. `None`: there is none, and nothing to put back.
    fn read_whole(&self) -> Result<Option<AppConfig>> {
        match self.read()? {
            Read::There(cfg) if !is_empty(&cfg) => Ok(Some(cfg)),
            // An empty one is this device's own unless the copy is another's.
            Read::There(cfg) => Ok(Some(match self.copy().filter(|c| c.device.id != cfg.device.id) {
                Some(copy) => self.put_back(copy, "had been replaced by an empty one")?,
                None => cfg,
            })),
            Read::Missing => self.copy().map(|copy| self.put_back(copy, "was missing")).transpose(),
            Read::Malformed(e) => match self.copy() {
                Some(copy) => {
                    // What is in it stays, to look at.
                    std::fs::copy(&self.config, self.config.with_file_name("config.json.broken"))?;
                    Ok(Some(self.put_back(copy, &format!("wasn't valid ({e:#}; kept as config.json.broken)"))?))
                }
                None => Err(e),
            },
        }
    }

    fn put_back(&self, copy: AppConfig, why: &str) -> Result<AppConfig> {
        self.write(&copy)?;
        crate::i18n::set(&copy.language);
        crate::logger::log(
            "app",
            format!("config.json {why}: put back from config.last.json ({} games, cloud {})", copy.games.len(), crate::cloud::kind_id(&copy.cloud)),
        );
        Ok(copy)
    }

    fn write(&self, cfg: &AppConfig) -> Result<()> {
        keep_older(&self.config);
        let mut cfg = cfg.clone();
        cfg.version = VERSION;
        let bytes = serde_json::to_vec_pretty(&cfg)?;
        util::atomic_write(&self.config, &bytes)?;
        if has_something(&cfg) {
            // Another device's copy (one this configuration took the place
            // of without it being put back) isn't written over.
            if self.copy().is_some_and(|c| c.device.id != cfg.device.id) {
                let _ = std::fs::rename(&self.last, &self.before);
            }
            if let Err(e) = util::atomic_write(&self.last, &bytes) {
                crate::logger::log("app", format!("the copy of config.json wasn't written: {e:#}"));
            }
        } else if self.copy().is_some_and(|c| c.device.id == cfg.device.id) {
            // The user disconnected the cloud and removed the last game:
            // nothing of it stays behind.
            let _ = std::fs::remove_file(&self.last);
        }
        Ok(())
    }
}

/// Something the user would miss: a cloud, games.
fn has_something(cfg: &AppConfig) -> bool {
    cfg.cloud != CloudConfig::None || !cfg.games.is_empty()
}

/// A configuration nobody has used: no cloud, no game, the first-run guide
/// not seen.
fn is_empty(cfg: &AppConfig) -> bool {
    !has_something(cfg) && cfg.previous_cloud.is_none() && cfg.onboarding.done_at.is_none()
}

/// The first time this version changes a configuration an older one wrote,
/// that file is kept next to it as `config.v1.json`: what to put back when
/// going back to the older version (docs/archive/plan-v2.md, 12.4). Kept once, and
/// never changed afterwards.
fn keep_older(path: &std::path::Path) {
    let copy = path.with_file_name("config.v1.json");
    if copy.exists() {
        return;
    }
    let Ok(text) = std::fs::read_to_string(path) else { return };
    let older =
        serde_json::from_str::<serde_json::Value>(&text).ok().and_then(|v| v.get("version").and_then(|n| n.as_u64())).is_some_and(|n| n < u64::from(VERSION));
    if older {
        let _ = std::fs::write(copy, text);
    }
}

thread_local! {
    /// While set ([`scratch`]), [`load`] and [`update`] on this thread read
    /// and change this copy, and nothing is written.
    static SCRATCH: std::cell::RefCell<Option<AppConfig>> = const { std::cell::RefCell::new(None) };
}

/// Clears [`SCRATCH`] when [`scratch`] ends, also on an error or a panic.
struct ScratchGuard;

impl Drop for ScratchGuard {
    fn drop(&mut self) {
        SCRATCH.with(|s| s.borrow_mut().take());
    }
}

/// Run `f` against a copy of the configuration that is never written: what
/// it adds or changes exists only in the copy, which is returned with `f`'s
/// result. How the entry a game outside the library would be is worked out
/// by the same code that adds one ([`crate::installs::entry`]). Only this
/// thread sees the copy.
pub fn scratch<T>(f: impl FnOnce() -> Result<T>) -> Result<(T, AppConfig)> {
    if SCRATCH.with(|s| s.borrow().is_some()) {
        return Err(anyhow!("a scratch configuration is already in use on this thread"));
    }
    let start = load()?;
    SCRATCH.with(|s| *s.borrow_mut() = Some(start));
    let _guard = ScratchGuard;
    let out = f()?;
    let cfg = SCRATCH.with(|s| s.borrow().clone()).unwrap_or_default();
    Ok((out, cfg))
}

/// Load the configuration, creating (and persisting) defaults on first run so
/// the device id stays stable. One that was lost is put back (see the
/// module's notes).
pub fn load() -> Result<AppConfig> {
    if let Some(cfg) = SCRATCH.with(|s| s.borrow().clone()) {
        return Ok(cfg);
    }
    let files = Files::here();
    match files.read()? {
        // As it nearly always is; an empty one is, too, while there is no copy of another.
        Read::There(cfg) if !is_empty(&cfg) || !files.last.exists() => return Ok(cfg),
        _ => {}
    }
    let _guard = files.lock()?;
    if let Some(cfg) = files.read_whole()? {
        return Ok(cfg);
    }
    let cfg = AppConfig::default();
    files.write(&cfg)?;
    Ok(cfg)
}

/// Read-modify-write under the config lock (of the [`scratch`] copy while
/// there is one: nothing is written then).
pub fn update<T>(f: impl FnOnce(&mut AppConfig) -> Result<T>) -> Result<T> {
    if let Some(mut cfg) = SCRATCH.with(|s| s.borrow().clone()) {
        let out = f(&mut cfg)?;
        SCRATCH.with(|s| *s.borrow_mut() = Some(cfg));
        return Ok(out);
    }
    let files = Files::here();
    let _guard = files.lock()?;
    let mut cfg = files.read_whole()?.unwrap_or_default();
    let out = f(&mut cfg)?;
    files.write(&cfg)?;
    Ok(out)
}

/// The interface language of a device nobody has used yet ([`is_empty`]):
/// `lang` ("zh-CN" or "en"), unless the system says that one anyway. The
/// Decky plugin installs Ludonimbus with the language Steam is in: SteamOS
/// itself stays in English whatever the user picked in Steam.
pub fn first_language(lang: &str) -> Result<()> {
    if !matches!(lang, "zh-CN" | "en") || lang == crate::i18n::system().code() {
        return Ok(());
    }
    update(|c| {
        if is_empty(c) && c.language == AppConfig::default().language {
            c.language = lang.to_string();
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only where nobody chose anything yet, and only what the system
    /// doesn't say already.
    #[test]
    fn a_new_device_starts_in_the_language_steam_is_in() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", tmp.path());
        env.set("LUDONIMBUS_LANG", "en");
        first_language("en").unwrap();
        first_language("schinese").unwrap();
        assert!(!paths::config_file().exists(), "nothing to write down");
        first_language("zh-CN").unwrap();
        assert_eq!(load().unwrap().language, "zh-CN");
        // Chosen since, or in use: left alone.
        for used in [|c: &mut AppConfig| c.language = "en".into(), |c: &mut AppConfig| c.cloud = CloudConfig::LocalFolder { path: "cloud".into() }] {
            std::fs::remove_file(paths::config_file()).unwrap();
            let _ = std::fs::remove_file(paths::config_file().with_file_name("config.last.json"));
            update(|c| {
                used(c);
                Ok(())
            })
            .unwrap();
            let before = load().unwrap().language;
            first_language("zh-CN").unwrap();
            assert_eq!(load().unwrap().language, before);
        }
        crate::i18n::set("system");
    }

    #[test]
    fn a_cloud_kind_is_the_kind_its_config_has_in_json() {
        let s = String::new;
        let all = [
            CloudConfig::None,
            CloudConfig::LocalFolder { path: PathBuf::from("cloud") },
            CloudConfig::GoogleDrive { client_id: s(), client_secret: s(), folder: s(), account: None },
            CloudConfig::WebDav { url: s(), username: s(), folder: s() },
            CloudConfig::S3 { endpoint: s(), region: s(), bucket: s(), prefix: s(), access_key_id: s(), path_style: false },
            CloudConfig::BaiduPan { app_key: s(), secret_key: s(), app_name: s(), account: None },
            CloudConfig::Quark { folder: s() },
            CloudConfig::BaiduOpenList { folder: s() },
        ];
        for c in &all {
            let kind = serde_json::to_value(c.kind()).unwrap();
            assert_eq!(kind, serde_json::to_value(c).unwrap()["kind"]);
            assert_eq!(kind, crate::cloud::kind_id(c));
        }
    }
}
