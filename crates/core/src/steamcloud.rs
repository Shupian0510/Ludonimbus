//! Games installed through Steam itself (docs/archive/plan-v2.md, section 8).
//!
//! Such a game is in the library in one of three states:
//!
//! | state | what Ludonimbus does |
//! |---|---|
//! | Steam's (the default; `auto_sync` off) | nothing |
//! | backup only ([`StoreMode::Backup`]) | Steam Cloud stays on. After the game a version of its saves is stored, and nothing is ever written into them by itself (the rule for [`GameEntry::backup_only`] in [`crate::sync`]) |
//! | managed ([`StoreMode::Managed`]) | the user turned Steam Cloud off for the game, and it syncs like any other: before playing through its launch options `"<runner>" --game <key> -- %command%`, or in the background for a game that can't start through the wrapper ([`poll`]) |
//!
//! How Steam Cloud stands with a game is worked out in one place ([`known`]):
//! on, off, none, or it can't be told just now ([`Cloud`]). What can't be read
//! isn't taken for one of the others where it could change the answer.
//!
//! A game Steam Cloud doesn't keep at all (it has none, or that is off and
//! Steam never synced it on this device, [`Known::keeps`]) is managed from the
//! moment it is added: there is nothing to take over from. Should Steam start
//! syncing it later, it goes back to backup only like any other.
//!
//! Without a Steam plugin Ludonimbus never flips a Steam Cloud switch: it
//! takes a game over only once Steam's files show the switch off and
//! Steam's last sync of the game complete ([`take_over`]). With a plugin
//! that can ([`crate::localapi::plugin`]), the user confirms once and Steam
//! itself turns the switch off, and sets the launch options while it runs
//! ([`take_over_through`], [`hand_back_through`]). Either way the game goes
//! back to backup only by itself as soon as Steam Cloud is on again
//! ([`recheck`]: before every sync of a managed game, before each launch,
//! and in the background). While that can't be told (Steam's folder isn't
//! there, its settings can't be read, or they are older than what Steam said
//! last), the game stays managed and is only uploaded: nothing is written into
//! its saves by itself ([`Recheck::CantTell`]). The user can still take a
//! version from the cloud, or choose anew.
//!
//! Steam's own cloud folder is `{steamuser}` in save paths
//! ([`crate::spec::steam_user_dir`]): each device finds it in its own Steam
//! folder.

use crate::appinfo::Silent;
use crate::config::{self, AppConfig, GameEntry, StoreLink, StoreMode};
use crate::games::{self, FoundChoice};
use crate::localapi::plugin::{self, AppReport, Caps, Heard};
use crate::snapshot::{self, Trigger};
use crate::steam::{self, AppCloud, CloudFiles, InstalledApp, Switches, WrapperHealth};
use crate::sync::{self, Ctx, Outcome, Resolution, Status, StatusReport};
use crate::{catchup, discover, logger, ludusavi, paths, played, state};
use anyhow::{anyhow, bail, Result};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};
use ts_rs::TS;

fn log(msg: impl AsRef<str>) {
    logger::log("steamcloud", msg);
}

/// Which of the three states a game installed through Steam is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "SteamCloudState")]
pub enum State {
    /// Steam Cloud keeps the saves and Ludonimbus does nothing.
    Steam,
    /// Steam Cloud keeps the saves; Ludonimbus stores versions of them.
    Backup,
    /// Ludonimbus keeps the saves; Steam Cloud is off for the game.
    Managed,
}

pub fn state(game: &GameEntry) -> State {
    match &game.store {
        Some(s) if s.mode == StoreMode::Managed => State::Managed,
        Some(_) if game.auto_sync => State::Backup,
        _ => State::Steam,
    }
}

fn store_link(game: &GameEntry) -> Result<&StoreLink> {
    game.store.as_ref().ok_or_else(|| anyhow!(crate::tr!("「{}」不是从 Steam 安装的游戏", "\"{}\" isn't a game installed through Steam", game.name)))
}

fn steam_root(cfg: &AppConfig) -> Result<PathBuf> {
    steam::root(cfg).ok_or_else(|| anyhow!(crate::tr!("没有找到 Steam", "Steam not found")))
}

/// Steam's folder and the account in use on this device.
pub fn steam_account(cfg: &AppConfig) -> Result<(PathBuf, String)> {
    let root = steam_root(cfg)?;
    let account = steam::default_account(cfg, &root).ok_or_else(|| anyhow!(crate::tr!("没有找到 Steam 账号", "No Steam account found")))?;
    Ok((root, account))
}

/// The library entry for the game `appid` of `account`.
fn entry_of<'a>(cfg: &'a AppConfig, account: &str, appid: u32) -> Option<&'a GameEntry> {
    cfg.games.iter().find(|g| g.store.as_ref().is_some_and(|s| s.appid == appid && s.account == account))
}

/// Why the game can't change hands now: it is being played or synced.
fn busy(game: &GameEntry) -> Option<String> {
    if catchup::runner_phase(&game.key).is_some() || played::now(game) {
        return Some(crate::tr!("游戏正在运行，退出游戏后再改", "The game is running; change this after you quit"));
    }
    if sync::sync_running(&game.key) {
        return Some(crate::tr!("正在同步，请稍候", "Syncing; please wait"));
    }
    None
}

// ----------------------------------------------- how Steam Cloud stands

/// Steam Cloud of a game Steam installed, as it stands now ([`known`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "SteamCloudNow")]
pub enum Cloud {
    /// The game has none.
    None,
    /// On: Steam syncs the game's saves.
    On,
    /// Off, by the game's own switch or the account's for every game.
    Off,
    /// It can't be told just now ([`Unsure`]).
    Unsure,
}

/// Why it can't be told how Steam Cloud stands with a game. When more than
/// one applies, the first is said.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "SteamCloudUnsure")]
pub enum Unsure {
    /// Steam isn't found on this device: its folder is gone, or its drive
    /// isn't connected.
    NoSteam,
    /// The Steam found has no settings of the account: it is another one than
    /// the game was synced with, or they are gone.
    NoAccount,
    /// What tells it can't be read whole just now: Steam's settings, as Steam
    /// may be writing them, or what a Steam plugin said of them.
    CantRead,
    /// Steam's settings don't say it yet: the file is gone, or older than what
    /// Steam itself said last, and that was something else. Steam writes it
    /// when it closes.
    NotWritten,
}

impl Unsure {
    /// In words, within a sentence.
    pub fn why(self) -> String {
        match self {
            Unsure::NoSteam => crate::tr!("这台设备上找不到 Steam", "Steam isn't found on this device"),
            Unsure::NoAccount => crate::tr!("找到的 Steam 里没有这个账号的设置", "the Steam found here has no settings of this account"),
            Unsure::CantRead => crate::tr!("这会儿读不出 Steam 的设置", "Steam's settings can't be read just now"),
            Unsure::NotWritten => {
                crate::tr!("Steam 的设置文件还没更新，它退出时才会写", "Steam's settings files aren't up to date; Steam writes them when it closes")
            }
        }
    }

    /// What the user does about it first, to take a game over: that waits
    /// until Steam Cloud is known to be off.
    fn first(self) -> String {
        match self {
            Unsure::NoSteam | Unsure::NoAccount => crate::tr!("请在设置里选对 Steam 的文件夹", "Choose the right Steam folder in Settings"),
            Unsure::CantRead => crate::tr!("请稍等一下", "Wait a moment"),
            Unsure::NotWritten => crate::tr!("请完全退出 Steam", "Quit Steam completely"),
        }
    }
}

/// What the library says of a game, where Steam's files leave something open
/// ([`by_files`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Library {
    /// The game isn't in it: nothing there says anything.
    NotAdded,
    /// Backup only ([`StoreMode::Backup`]), as a game is that Steam Cloud
    /// keeps, or may ([`mode_for`]).
    BackedUp,
    /// Managed ([`StoreMode::Managed`]): when that was set, Steam Cloud was off
    /// for the game, or it had none ([`take_over`], [`mode_for`]).
    Managed,
}

impl Library {
    fn says(link: &StoreLink) -> Library {
        match link.mode {
            StoreMode::Backup => Library::BackedUp,
            StoreMode::Managed => Library::Managed,
        }
    }
}

/// What is known now of Steam Cloud and one game ([`known`]).
#[derive(Debug, Clone, PartialEq)]
struct Known {
    cloud: Cloud,
    /// Why it can't be told, for [`Cloud::Unsure`].
    unsure: Option<Unsure>,
    /// Something that tells it is there and couldn't be read whole: it may be
    /// a moment later ([`settled`]).
    unread: bool,
    /// The game's own switch is on.
    own: Told,
    /// The account's switch for every game is on.
    account: Told,
    /// Steam synced the game with Steam Cloud on this device
    /// ([`AppCloud::synced_here`]).
    synced_here: Option<bool>,
    /// How Steam's last sync of the game went, as its files note it.
    sync_state: Option<String>,
    /// That left nothing behind on either side, as Steam says.
    synchronized: bool,
    /// The same, where taking the game over waits for it; `None`: it isn't
    /// waited for, Steam Cloud doesn't keep the game's saves.
    synced: Option<bool>,
}

impl Known {
    /// Steam Cloud keeps the game's saves on this device, or it may: such a
    /// game is added as backup only ([`mode_for`]), and taking it over waits
    /// for Steam's last sync of it. While it is off, that is a game Steam
    /// synced here before.
    fn keeps(&self) -> bool {
        match self.cloud {
            Cloud::None => false,
            Cloud::On | Cloud::Unsure => true,
            Cloud::Off => self.synced_here != Some(false),
        }
    }

    /// The same, while what a plugin said last can't be read: it goes before
    /// Steam's files, and may say something else than they do.
    fn unheard(self) -> Known {
        let why = self.unsure.map_or(Unsure::CantRead, |u| u.min(Unsure::CantRead));
        let synced = Some(self.synchronized);
        Known { cloud: Cloud::Unsure, unsure: Some(why), unread: true, own: Err(why), account: Err(why), synced, ..self }
    }
}

/// How Steam Cloud stands with a game. Everything that depends on it goes by
/// this: what a sync does ([`recheck`]), what taking over asks for, how a game
/// is added, and what the window shows.
///
/// - A plugin that still polls says how it is now (`heard`, live).
/// - Otherwise Steam's files do (`files`; `None`: Steam isn't found). Steam
///   writes the switches when it closes, so what a plugin that is gone said
///   last goes before them when they were written earlier. When the two say
///   something else, nothing tells whether the switch was turned again since:
///   it can't be told.
/// - The game has Steam Cloud when anything shows it: Steam synced it here or
///   keeps room for its saves, its own switch is off (Steam offers one only
///   then), or Steam said so. It has none when what tells it was read and
///   nothing does.
/// - What can't be read may say something else than the rest: it can't be told
///   then ([`by_files`] has one exception).
/// - A game that isn't in the library is synced from the start when Steam
///   Cloud doesn't keep its saves. A plugin's word alone isn't enough for that,
///   as it also says so when Steam has another name for what it reads: Steam's
///   files count instead when they show that it does, or may.
fn known(files: Option<&AppCloud>, library: Library, heard: Option<&Heard>) -> Known {
    let last = heard.map(|h| &h.report);
    let live = heard.filter(|h| h.live).map(|h| &h.report);
    let now = as_told(files, library, live, last);
    if library != Library::NotAdded || live.is_none() || now.keeps() {
        return now;
    }
    Some(as_told(files, library, None, last)).filter(Known::keeps).unwrap_or(now)
}

/// [`known`] by what a plugin that still polls says (`live`), else by Steam's
/// files and what a plugin said `last`.
fn as_told(files: Option<&AppCloud>, library: Library, live: Option<&AppReport>, last: Option<&AppReport>) -> Known {
    let (has, own, account) = match (live, files) {
        (Some(r), _) => (Ok(r.available), Ok(r.app_enabled), Ok(r.account_enabled)),
        (None, None) => (Err(Unsure::NoSteam), Err(Unsure::NoSteam), Err(Unsure::NoSteam)),
        (None, Some(files)) => by_files(files, library, last),
    };
    let (cloud, unsure) = match (has, own, account) {
        (Ok(false), _, _) => (Cloud::None, None),
        (_, Ok(false), _) | (_, _, Ok(false)) => (Cloud::Off, None),
        (Ok(true), Ok(true), Ok(true)) => (Cloud::On, None),
        _ => (Cloud::Unsure, [has.err(), own.err(), account.err()].into_iter().flatten().min()),
    };
    let says = live.filter(|r| r.available).and_then(AppReport::synced);
    let synchronized = says.unwrap_or_else(|| files.is_some_and(AppCloud::synchronized));
    let mut known = Known {
        cloud,
        unsure,
        unread: files.is_some_and(|f| f.switches == Switches::Unknown || f.synced_here.is_none() || f.room == Err(Silent::Unread)),
        own,
        account,
        synced_here: files.and_then(|f| f.synced_here),
        sync_state: files.and_then(|f| f.sync_state.clone()),
        synchronized,
        synced: None,
    };
    known.synced = (says.is_some() || known.keeps()).then_some(synchronized);
    known
}

/// Whether something is so, or why that can't be told.
type Told = Result<bool, Unsure>;

/// [`known`] by Steam's files: whether the game has Steam Cloud, its own
/// switch and the account's. `last`: what a plugin said last, which isn't how
/// it is now.
fn by_files(files: &AppCloud, library: Library, last: Option<&AppReport>) -> (Told, Told, Told) {
    // That a game has none is also said while Steam doesn't know it yet.
    let last = last.filter(|r| r.available);
    let shows = files.synced_here == Some(true) || files.room == Ok(true) || !files.enabled || last.is_some();
    // Something that may show it can't be read. For a game Ludonimbus manages
    // only Steam's own notes of its syncs count: it does so because the game
    // has no Steam Cloud, when nothing that can be read shows any, and a file
    // that can't be read doesn't keep it from that.
    let unseen = match library {
        Library::NotAdded => files.room == Err(Silent::Unread),
        Library::BackedUp => files.room == Err(Silent::Unread) || files.switches == Switches::Unknown,
        Library::Managed => false,
    };
    let has = match (shows, files.synced_here.is_none() || unseen) {
        (true, _) => Ok(true),
        (false, true) => Err(Unsure::CantRead),
        (false, false) => Ok(false),
    };
    // Without a file no switch is written down as off, so it is on: not when
    // nothing of the account is here at all, nor for a game set to sync, whose
    // switch was off then. That the file saying so is gone doesn't mean that it
    // was turned on again.
    let no_file = files.switches == Switches::NoFile;
    let own = match no_file && (files.no_account || library == Library::Managed) {
        true => Err(Unsure::NotWritten),
        false => switch(files.enabled, files.switches, last.map(|r| (r.app_enabled, r.at.into()))),
    };
    let account = match no_file && files.no_account {
        true => Err(Unsure::NotWritten),
        false => switch(files.global, files.switches, last.map(|r| (r.account_enabled, r.at.into()))),
    };
    // It is another Steam than the game was synced with, rather than one whose
    // files are about to be written.
    let why = |told: Told| told.map_err(|u| if files.no_account { Unsure::NoAccount } else { u });
    (why(has), why(own), why(account))
}

/// Whether a switch is on: by Steam's file, which has it `in_file` and was
/// read as `read`, and by what Steam itself said last (`said`: whether it was
/// on, and when). That counts until the file was written clearly after it (the
/// same moment doesn't do: a file system's clock lags behind by up to a tick).
fn switch(in_file: bool, read: Switches, said: Option<(bool, SystemTime)>) -> Told {
    let written_since = |at: SystemTime| matches!(read, Switches::Read(Some(written)) if written > at);
    let said = said.filter(|(_, at)| !written_since(*at)).map(|(on, _)| on);
    match read {
        // A file written halfway can still have it written down as off.
        Switches::Unknown if in_file || said == Some(true) => Err(Unsure::CantRead),
        _ if said.is_some_and(|on| on != in_file) => Err(Unsure::NotWritten),
        _ => Ok(in_file),
    }
}

/// How often what can't be read is read, and how long after each time.
const LOOKS: usize = 4;
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// A test program doesn't wait: nothing writes its files meanwhile.
fn before_looking_again() {
    if !paths::is_test_program() {
        std::thread::sleep(LOOK_AGAIN);
    }
}

/// What `look` finds once everything can be read, or the last time.
fn settled(mut look: impl FnMut() -> Known, mut wait: impl FnMut()) -> Known {
    let mut known = look();
    for _ in 1..LOOKS {
        if !known.unread {
            break;
        }
        wait();
        known = look();
    }
    known
}

/// How games stand with Steam, with one read of what tells it for any number
/// of them.
pub struct Look {
    root: Option<PathBuf>,
    reports: plugin::Reports,
    /// By account.
    files: HashMap<String, CloudFiles>,
    /// [`Look::by_the_files`].
    files_decide: bool,
    /// What can't be read is read again for a moment ([`settled`]).
    patient: bool,
}

impl Look {
    /// `root`: Steam's folder, when it is found ([`steam::root`]).
    pub fn at(root: Option<PathBuf>) -> Look {
        Look { root, reports: plugin::Reports::load(), files: HashMap::new(), files_decide: false, patient: true }
    }

    /// With the settings as they are now.
    pub fn here() -> Look {
        Look::at(config::load().ok().and_then(|cfg| steam::root(&cfg)))
    }

    /// Steam's files have to say it, as taking a game over without a plugin's
    /// hands asks for: what a plugin that still polls says is only what was
    /// said last. Steam may have closed since, and written them. And once a
    /// game is taken over its saves are written into, for which a plugin's
    /// word alone isn't enough ([`known`]).
    fn by_the_files(self) -> Look {
        Look { files_decide: true, ..self }
    }

    /// How Steam Cloud stands with a game Steam installed, and why it can't
    /// be told if so; `None` for any other game.
    pub fn stands(&mut self, game: &GameEntry) -> Option<(Cloud, Option<Unsure>)> {
        let known = self.known_of(game.store.as_ref()?);
        Some((known.cloud, known.unsure))
    }

    /// Why it can't be told whether Steam Cloud is still off for a game
    /// Ludonimbus manages; `None` when it can, and for any other game.
    pub fn unsure(&mut self, game: &GameEntry) -> Option<Unsure> {
        self.known_of(managed(game)?).unsure
    }

    /// [`known`] of a game in the library.
    fn known_of(&mut self, link: &StoreLink) -> Known {
        self.known(&link.account, link.appid, Library::says(link))
    }

    /// [`known`] of the game `appid` of `account`. Steam may be writing its
    /// files just then, as it does when a game starts: what can't be read is
    /// read again for a moment ([`settled`]).
    fn known(&mut self, account: &str, appid: u32, library: Library) -> Known {
        if !self.patient {
            return self.known_now(account, appid, library);
        }
        let mut again = false;
        let known = settled(
            || {
                if std::mem::replace(&mut again, true) {
                    self.files.remove(account);
                    if self.reports.unread() {
                        self.reports = plugin::Reports::load();
                    }
                }
                self.known_now(account, appid, library)
            },
            before_looking_again,
        );
        // That was the moment: the next of many games isn't waited for too.
        self.patient = !known.unread;
        known
    }

    fn known_now(&mut self, account: &str, appid: u32, library: Library) -> Known {
        let heard = self.heard(account, appid);
        let known = known(self.files_of(account).map(|f| f.app(appid)).as_ref(), library, heard.as_ref());
        match self.reports.unread() {
            true => known.unheard(),
            false => known,
        }
    }

    /// Steam's settings files of `account`.
    fn files_of(&mut self, account: &str) -> Option<&CloudFiles> {
        let root = self.root.as_deref()?;
        Some(self.files.entry(account.to_string()).or_insert_with(|| CloudFiles::read(root, account)))
    }

    /// What a plugin said last about the game.
    fn heard(&self, account: &str, appid: u32) -> Option<Heard> {
        let heard = self.reports.heard(account, appid)?;
        Some(Heard { live: heard.live && !self.files_decide, ..heard })
    }
}

/// Saves written into the game from elsewhere may have Steam ask which to keep:
/// Steam Cloud keeps them too, or it can't be told whether it does.
pub fn may_ask(cfg: &AppConfig, game: &GameEntry) -> bool {
    game.store.is_some() && (state(game) != State::Managed || Look::at(steam::root(cfg)).unsure(game).is_some())
}

/// The game as Steam installed it, when Ludonimbus manages it.
fn managed(game: &GameEntry) -> Option<&StoreLink> {
    game.store.as_ref().filter(|s| s.mode == StoreMode::Managed)
}

/// The game's launch options now: as a plugin that still polls read them,
/// else from Steam's file.
fn options_now(root: Option<&Path>, link: &StoreLink, report: Option<&AppReport>) -> Option<String> {
    match report.and_then(|r| r.launch_options.clone()) {
        Some(o) => Some(o).filter(|o| !o.trim().is_empty()),
        None => root.and_then(|r| steam::launch_options(r, &link.account, link.appid).ok().flatten()),
    }
}

/// Steam itself, live: what a Steam plugin can read and change in it while
/// it runs ([`plugin::Plugin`]; tests have a fake). Every change answers
/// with what Steam says afterwards.
pub trait SteamHands {
    /// The launch options can be set through it (otherwise in Steam's file,
    /// with Steam closed).
    fn sets_launch_options(&self) -> bool;
    fn read(&self, account: &str, appid: u32) -> Result<AppReport>;
    /// Turn the game's own Steam Cloud switch on or off.
    fn set_cloud(&self, account: &str, appid: u32, on: bool) -> Result<AppReport>;
    /// Set the game's launch options (`""`: none).
    fn set_launch_options(&self, account: &str, appid: u32, options: &str) -> Result<AppReport>;
}

// ------------------------------------------------------------- what's here

/// A game Steam installed on this device.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "SteamCloudApp")]
pub struct StoreApp {
    pub appid: u32,
    pub name: String,
    /// Its library entry, once it was added.
    pub key: Option<String>,
    pub state: State,
    /// How Steam's last cloud sync of it went (`synchronized`, …).
    pub sync_state: Option<String>,
    /// How Steam Cloud stands with it.
    pub cloud: Cloud,
    /// Steam Cloud keeps its saves on this device, or may: added, it is backed
    /// up; otherwise it is synced ([`add`]).
    pub cloud_used: bool,
    /// Why it can't be told just now whether Steam Cloud is on for it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub unsure: Option<Unsure>,
    /// Its library entry syncs or backs up by itself (not: by hand only).
    pub auto_sync: bool,
    /// Its icon as Steam keeps it ([`crate::steamlibcache`]), filled in by
    /// the app.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub icon: Option<String>,
}

/// The games Steam installed, without its own tools (Proton, runtimes…).
fn games_in(root: &Path) -> Vec<InstalledApp> {
    let mut apps = steam::installed_apps(root);
    apps.retain(|a| !a.is_tool());
    apps
}

/// The games Steam installed, for the account in use, by name.
pub fn apps(cfg: &AppConfig) -> Vec<StoreApp> {
    let Ok((root, account)) = steam_account(cfg) else { return Vec::new() };
    let games = games_in(&root);
    let mut look = Look::at(Some(root));
    let mut out: Vec<StoreApp> = games
        .into_iter()
        .map(|a| {
            let entry = entry_of(cfg, &account, a.appid);
            let library = entry.and_then(|g| g.store.as_ref()).map_or(Library::NotAdded, Library::says);
            let known = look.known(&account, a.appid, library);
            StoreApp {
                appid: a.appid,
                name: a.name,
                key: entry.map(|g| g.key.clone()),
                state: entry.map_or(State::Steam, state),
                cloud: known.cloud,
                cloud_used: known.keeps(),
                unsure: known.unsure,
                sync_state: known.sync_state,
                auto_sync: entry.is_some_and(|g| g.auto_sync),
                icon: None,
            }
        })
        .collect();
    out.sort_by_key(|a| a.name.to_lowercase());
    out
}

/// How a game Steam installed stands with Steam and Ludonimbus.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "SteamCloudStatus")]
pub struct StoreStatus {
    pub mode: State,
    pub sync_state: Option<String>,
    /// Steam's last cloud sync of the game left nothing behind.
    pub synchronized: bool,
    /// How Steam Cloud stands with it.
    pub cloud: Cloud,
    /// Its own Steam Cloud switch isn't known to be off.
    pub cloud_enabled: bool,
    /// Steam Cloud keeps its saves on this device, or may: taking it over
    /// waits for Steam's last sync of it. (Not: the game has none, or that is
    /// off and Steam never synced it here.)
    pub cloud_used: bool,
    /// The account's Steam Cloud switch isn't known to be off.
    pub global_enabled: bool,
    /// Why it can't be told just now how that switch is.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub global_unsure: Option<Unsure>,
    /// Why it can't be told just now whether Steam Cloud is on for it. A game
    /// Ludonimbus manages is only uploaded then ([`Recheck::CantTell`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub unsure: Option<Unsure>,
    pub steam_running: bool,
    /// Whether its launch options still go through the wrapper; `None` when
    /// they aren't meant to.
    pub wrapper: Option<WrapperHealth>,
    /// A Steam plugin connected to this program can change Steam's settings
    /// of the game: what it can do. `None` without one (or an older plugin).
    pub plugin: Option<Caps>,
}

pub fn status(cfg: &AppConfig, game: &GameEntry) -> Result<StoreStatus> {
    let link = store_link(game)?;
    let root = steam::root(cfg);
    let mut look = Look::at(root.clone());
    let known = look.known_of(link);
    let wrapper = link.wrapper.then(|| {
        let report = look.heard(&link.account, link.appid).filter(|h| h.live).map(|h| h.report);
        let options = options_now(root.as_deref(), link, report.as_ref());
        steam::wrapper_health(options.as_deref(), &game.key, &paths::runner_exe())
    });
    Ok(StoreStatus {
        mode: state(game),
        synchronized: known.synchronized,
        cloud: known.cloud,
        cloud_enabled: known.own != Ok(false),
        cloud_used: known.keeps(),
        global_enabled: known.account != Ok(false),
        global_unsure: known.account.err(),
        unsure: known.unsure,
        sync_state: known.sync_state,
        steam_running: steam::is_running(),
        wrapper,
        plugin: plugin::connected(&link.account),
    })
}

/// For the local API, in [`steam::Health`]'s words: whether the launch
/// options of a game Steam installed still go through the wrapper ("ok",
/// "missing", "changed", "runnerMoved"). "ok" when they aren't meant to.
pub fn wrapper_word(cfg: &AppConfig, game: &GameEntry) -> &'static str {
    let Some(link) = game.store.as_ref().filter(|l| l.wrapper) else { return "ok" };
    let options = options_now(steam::root(cfg).as_deref(), link, plugin::fresh(&link.account, link.appid).as_ref());
    match steam::wrapper_health(options.as_deref(), &game.key, &paths::runner_exe()) {
        steam::WrapperHealth::Ok => "ok",
        steam::WrapperHealth::Missing => "missing",
        steam::WrapperHealth::Changed => "changed",
        steam::WrapperHealth::RunnerMoved => "runnerMoved",
    }
}

// ------------------------------------------------------------------ adding

/// What a batch did for one game.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "SteamCloudDone")]
pub struct Done {
    pub appid: u32,
    /// Its library entry, when there is one.
    pub key: Option<String>,
    pub error: Option<String>,
    /// It wasn't added because nothing knows where its saves are: the user
    /// can say where ([`found`]).
    pub saves_unknown: bool,
}

impl Done {
    fn of(appid: u32, key: Option<String>, result: Result<GameEntry>) -> Done {
        match result {
            Ok(g) => Done { appid, key: Some(g.key), error: None, saves_unknown: false },
            Err(e) => Done { appid, key, error: Some(format!("{e:#}")), saves_unknown: e.is::<SavesUnknown>() },
        }
    }
}

/// Nothing knows where a game keeps its saves.
#[derive(Debug)]
struct SavesUnknown(String);

impl std::fmt::Display for SavesUnknown {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SavesUnknown {}

/// The Ludusavi titles of games Steam installed, by app id: by the ids in
/// Ludusavi's manifest first, then by name (one run of Ludusavi for all).
fn titles(apps: &[&InstalledApp]) -> HashMap<u32, String> {
    let ids: HashSet<u32> = apps.iter().map(|a| a.appid).collect();
    let mut out = ludusavi::titles_by_steam_id(&ids);
    let rest: Vec<&&InstalledApp> = apps.iter().filter(|a| !out.contains_key(&a.appid)).collect();
    let names: Vec<String> = rest.iter().map(|a| a.name.clone()).collect();
    if let Ok(found) = ludusavi::find_titles(&names) {
        for (a, t) in rest.iter().zip(found) {
            if let Some(t) = t {
                out.insert(a.appid, t);
            }
        }
    }
    out
}

fn not_installed(appid: u32) -> anyhow::Error {
    anyhow!(crate::tr!("Steam 里没有装这个游戏（{appid}）", "This game ({appid}) isn't installed in Steam"))
}

fn installed(root: &std::path::Path, appid: u32) -> Result<InstalledApp> {
    steam::installed_apps(root).into_iter().find(|a| a.appid == appid).ok_or_else(|| not_installed(appid))
}

/// Add the game `appid` that Steam installed for `account` to the library:
/// backup only when Steam Cloud keeps it (Steam's files say so, or the
/// caller knows, `kept_by_steam`: a scan found its saves in Steam's cloud
/// folder), managed otherwise. Where its saves are: what the user chose
/// (`choice.saves`), else a built-in rule that knows its program or its
/// app id ([`crate::steamrules`]), else Ludusavi's database (`choice.ludusavi_title`, else by its app id, then
/// by its name), else the folders Steam syncs for the game, as it notes
/// them or as its developer set them up ([`steam_saves`]). Those go before
/// Ludusavi's database when its rules name none of them (another edition of
/// the game, saving elsewhere). Fails when none of them knows.
pub fn add(cfg: &AppConfig, account: &str, appid: u32, choice: FoundChoice, kept_by_steam: bool) -> Result<GameEntry> {
    add_as(cfg, account, appid, choice, kept_by_steam, None).map(games::added)
}

/// [`add`] under the key its saves have in the cloud (`key`). Save locations
/// from Ludusavi's database aren't worked out yet ([`games::added`]).
pub fn add_as(cfg: &AppConfig, account: &str, appid: u32, choice: FoundChoice, kept_by_steam: bool, key: Option<&str>) -> Result<GameEntry> {
    let root = steam_root(cfg)?;
    let app = installed(&root, appid)?;
    let title = match &choice.ludusavi_title {
        Some(t) => Some(t.clone()),
        None if choice.saves.is_empty() => titles(&[&app]).remove(&appid),
        None => None,
    };
    let known = ludusavi::game_files(&title.iter().cloned().collect());
    let mode = mode_for(&mut Look::at(Some(root.clone())), account, appid, kept_by_steam);
    insert(&root, account, &app, title, choice, mode, &known, key)
}

/// The game `appid`, when Steam installed it here. `None` for Steam's own tools.
pub fn installed_game(cfg: &AppConfig, appid: u32) -> Option<InstalledApp> {
    installed(&steam_root(cfg).ok()?, appid).ok().filter(|a| !a.is_tool())
}

/// The game `appid` Steam installed ([`installed_game`]) as a result to add
/// like a scanned one, with its program and folder: to look for saves
/// nothing knows.
pub fn found(cfg: &AppConfig, appid: u32) -> Option<discover::Found> {
    let app = installed_game(cfg, appid)?;
    Some(discover::Found {
        id: format!("steam:{appid}"),
        match_key: discover::match_key(&app.name),
        source: "steam".into(),
        platform: Some("steam".into()),
        install_store: Some("steam".into()),
        exe: discover::pick_exe(&app.install_dir).map(|e| e.to_string_lossy().into_owned()),
        install: Some(app.install_dir.to_string_lossy().into_owned()),
        name: app.name,
        store_game: true,
        store_appid: Some(appid),
        ..Default::default()
    })
}

/// Where Steam Cloud keeps a game's files on this device, as Steam noted
/// them and as its developer set them up ([`crate::autocloud`]).
#[derive(Debug, Default)]
struct SteamSaves {
    /// Steam's own folder, when it noted files there, as a save pattern.
    own: Vec<String>,
    /// The folders of the files noted that Auto-Cloud syncs, as save
    /// patterns.
    noted: Vec<String>,
    /// Those files, as a scan names them (`home/Saved Games/…`).
    noted_files: Vec<String>,
    /// The folders set up for Auto-Cloud, as save patterns.
    declared: Vec<String>,
    /// A file each of those would hold, as a scan names it.
    declared_files: Vec<String>,
}

impl SteamSaves {
    /// Where the game saves, by what Steam says: Steam's own folder, and
    /// what is set up for Auto-Cloud (the same on every device). A file
    /// noted elsewhere counts too.
    fn patterns(&self) -> Vec<String> {
        let mut all = self.own.clone();
        all.extend(self.declared.iter().cloned());
        if !self.noted_files.iter().all(|f| snapshot::covers(&self.declared, f)) {
            all.extend(self.noted.iter().cloned());
        }
        ludusavi::tidy(all)
    }

    /// [`SteamSaves::patterns`], when they go before `title` (Ludusavi's
    /// title for the game `probe`, with its entry in the database), or there
    /// is none.
    ///
    /// Files that are here and that Auto-Cloud syncs prove where the game
    /// saves: a title whose rules name none of them is another edition's.
    /// Without any file yet, only a title the database has for another app
    /// id gives way, and not one the user chose (`chosen`).
    fn instead_of(&self, probe: &GameEntry, title: Option<(&str, Option<&ludusavi::GameFiles>)>, chosen: bool) -> Option<Vec<String>> {
        let patterns = self.patterns();
        if patterns.is_empty() {
            return None;
        }
        let Some((title, known)) = title else { return Some(patterns) };
        let mut here = self.noted_files.clone();
        if here.is_empty() && !self.declared.is_empty() {
            let probe = GameEntry { saves: self.declared.clone(), exclude: without_marker(&self.declared), ..probe.clone() };
            here = snapshot::scan_own(&probe).map(|(files, _)| files.into_iter().map(|f| f.logical).collect()).unwrap_or_default();
        }
        let names_any = |files: &[String]| ludusavi_names_any(probe, title, known, files);
        let another = match here.is_empty() {
            false => !names_any(&here),
            true => !chosen && known.is_none_or(|k| k.steam_id != probe.store.as_ref().map(|s| s.appid)) && !names_any(&self.declared_files),
        };
        another.then_some(patterns)
    }
}

/// The folders Steam Cloud syncs for the game `probe` (Steam installed it,
/// Steam's folder is `root`): Auto-Cloud's (Saved Games, Documents,
/// AppData, the game folder…) and Steam's own. Empty when Steam knows of
/// none.
fn steam_saves(root: &Path, probe: &GameEntry) -> SteamSaves {
    let Some(link) = &probe.store else { return SteamSaves::default() };
    let app_dir = root.join("userdata").join(&link.account).join(link.appid.to_string());
    // A Windows game under Proton writes into its prefix's user folders.
    let places = match crate::spec::proton_prefix(probe) {
        Some(pfx) => crate::savefind::hints::Places::windows(&pfx.join("drive_c").join("users").join("steamuser")),
        None => crate::savefind::hints::Places::here(),
    };
    let install = crate::spec::install_dir(probe);
    let Ok(roots) = crate::spec::resolve_roots(probe, &crate::spec::effective(probe)) else { return SteamSaves::default() };
    let (own, noted): (Vec<_>, Vec<_>) =
        crate::autocloud::folders(&app_dir, &places, install.as_deref()).into_iter().partition(|f| f.root == crate::autocloud::STEAM_FOLDER);
    let declared = crate::appinfo::cloud(root, link.appid).map(|c| crate::autocloud::declared(&c, &link.account, &places, install.as_deref()));
    let (declared, samples): (Vec<_>, Vec<_>) = declared.unwrap_or_default().into_iter().unzip();
    let patterns = |folders: &[crate::autocloud::Folder]| ludusavi::tidy(folders.iter().map(|f| crate::autocloud::pattern(f, &roots)).collect());
    SteamSaves {
        own: patterns(&own),
        noted: patterns(&noted),
        noted_files: crate::autocloud::files(&app_dir, &places, install.as_deref())
            .iter()
            .filter(|(root, _)| *root != crate::autocloud::STEAM_FOLDER)
            .map(|(_, f)| crate::spec::tokenize(f, &roots))
            .collect(),
        declared: patterns(&declared),
        declared_files: samples.iter().map(|f| crate::spec::tokenize(f, &roots)).collect(),
    }
}

/// What to leave out of `patterns` that take in all of a folder Auto-Cloud
/// syncs: the file Steam marks it with. It is there before the game ever
/// saved, and a device with nothing else has no saves.
fn without_marker(patterns: &[String]) -> Vec<String> {
    patterns.iter().filter(|p| p.ends_with("/**") && !p.starts_with("{steamuser}")).map(|p| format!("{p}/steam_autocloud.vdf")).collect()
}

/// Whether Ludusavi's rules for `title` (`files`: its entry in the
/// database) are for this edition of the game `probe`: they name the
/// folder of one of the files Auto-Cloud syncs for it (`steam`), or it
/// syncs none (a scan of Ludusavi's looks in Steam's own folder of every
/// Steam game, whatever its rules say).
fn ludusavi_names_any(probe: &GameEntry, title: &str, files: Option<&ludusavi::GameFiles>, steam: &[String]) -> bool {
    if steam.is_empty() {
        return true;
    }
    let Some(files) = files else { return false };
    let Ok(roots) = crate::spec::resolve_roots(probe, &crate::spec::effective(probe)) else { return true };
    let patterns = ludusavi::save_patterns(files, title, &ludusavi::Places::of(probe, roots, ludusavi::stores()));
    steam.iter().any(|f| snapshot::covers(&patterns, f))
}

/// The state a game Steam installed is added in: backup only when Steam
/// Cloud keeps its saves, or may ([`Known::keeps`]), or something else says
/// so (`kept_by_steam`). Otherwise there is nothing to take over from, and it
/// syncs like any game that isn't Steam's.
fn mode_for(look: &mut Look, account: &str, appid: u32, kept_by_steam: bool) -> StoreMode {
    if kept_by_steam || look.known(account, appid, Library::NotAdded).keeps() {
        StoreMode::Backup
    } else {
        StoreMode::Managed
    }
}

/// Make the library entry for a game Steam installed and put it in the
/// configuration (where its saves are: see [`add`]; `known` holds the
/// entries of Ludusavi's database for the titles). Its program is the one in
/// its folder that looks most like the game: the background knows it is
/// running by its name. `key`: the one its saves have in the cloud.
fn insert(
    root: &Path,
    account: &str,
    app: &InstalledApp,
    title: Option<String>,
    choice: FoundChoice,
    mode: StoreMode,
    known: &HashMap<String, ludusavi::GameFiles>,
    key: Option<&str>,
) -> Result<GameEntry> {
    let name = Some(choice.name.trim()).filter(|n| !n.is_empty()).map(str::to_string).unwrap_or_else(|| app.name.clone());
    let exe = choice.exe.clone().or_else(|| discover::pick_exe(&app.install_dir));
    let rec = exe.as_deref().filter(|_| choice.saves.is_empty()).and_then(|e| games::recognize(e, "", None));
    let mut saves = if choice.saves.is_empty() { rec.as_ref().map(games::Recognized::saves).unwrap_or_default() } else { choice.saves.clone() };
    let mut title = title.filter(|_| rec.is_none() && saves.is_empty());
    let mut exclude = Vec::new();
    // A rule for this very app, unless the user chose.
    let rule = crate::steamrules::of(app.appid).filter(|_| rec.is_none() && saves.is_empty() && choice.ludusavi_title.is_none());
    if let Some(r) = rule {
        (saves, exclude) = (r.saves.clone(), r.exclude.clone());
        title = r.ludusavi.clone().filter(|_| r.saves.is_empty());
    }
    if rule.is_none() && rec.is_none() && saves.is_empty() {
        let link = StoreLink { account: account.to_string(), appid: app.appid, mode, ..StoreLink::default() };
        let probe = GameEntry { exe: exe.clone(), install: Some(app.install_dir.clone()), store: Some(link), ..Default::default() };
        let by_steam = steam_saves(root, &probe).instead_of(&probe, title.as_deref().map(|t| (t, known.get(t))), choice.ludusavi_title.is_some());
        if let Some(patterns) = by_steam {
            if let Some(t) = title.take() {
                log(format!("{} ({}): Ludusavi's database names none of the folders Steam Cloud syncs for \"{t}\"; going by Steam's", app.appid, app.name));
            }
            log(format!("{} ({}): where Steam Cloud keeps its files: {}", app.appid, app.name, patterns.join(", ")));
            exclude = without_marker(&patterns);
            saves = patterns;
        }
    }
    if rec.is_none() && saves.is_empty() && title.is_none() {
        return Err(anyhow::Error::new(SavesUnknown(crate::tr!(
            "还不知道「{name}」的存档在哪里，请先指定存档位置",
            "It's not known yet where \"{name}\" keeps its saves. Choose the save location first"
        ))));
    }
    let adapter = rec.as_ref().map(|r| r.adapter);
    config::update(|cfg| {
        if let Some(g) = entry_of(cfg, account, app.appid) {
            bail!(crate::tr!("「{}」已经添加过了", "\"{}\" is already added", g.name));
        }
        if let Some(a) = adapter {
            games::check_emulator_overlap(cfg, a, &saves)?;
        }
        let mut entry = GameEntry {
            name: name.clone(),
            adapter: adapter.map(|a| a.key.clone()),
            exe: exe.clone(),
            // A rule says what `{install}` is; otherwise the game's folder.
            install: match &rec {
                Some(r) => r.install.clone(),
                None => Some(app.install_dir.clone()),
            },
            saves: saves.clone(),
            exclude: exclude.clone(),
            ludusavi_title: title.clone(),
            store: Some(StoreLink { account: account.to_string(), appid: app.appid, mode, ..StoreLink::default() }),
            auto_sync: true,
            ..Default::default()
        };
        let base = adapter.filter(|a| !a.is_emulator()).map(|a| a.key.clone()).unwrap_or_else(|| games::slugify(&name));
        entry.key = match key {
            Some(k) if cfg.game(k).is_none() => k.to_string(),
            Some(k) => bail!(crate::tr!("本机已经有一个 id 为 {k} 的游戏", "This PC already has a game with id {k}")),
            None => games::free_key(cfg, &base, &entry),
        };
        cfg.games.push(entry.clone());
        let how = if mode == StoreMode::Managed { "managed (Steam Cloud doesn't keep it)" } else { "backup only" };
        log(format!("{}: added the Steam game {} ({}), {how}", entry.key, app.appid, entry.name));
        Ok(entry)
    })
}

/// Add several games Steam installed for the account in use (as [`add`]
/// does), with one look at Ludusavi's database for all of them.
pub fn add_many(cfg: &AppConfig, appids: &[u32]) -> Vec<Done> {
    let (root, account) = match steam_account(cfg) {
        Ok(x) => x,
        Err(e) => return appids.iter().map(|&appid| Done { appid, key: None, error: Some(format!("{e:#}")), saves_unknown: false }).collect(),
    };
    let all = steam::installed_apps(&root);
    let wanted: Vec<&InstalledApp> = all.iter().filter(|a| appids.contains(&a.appid)).collect();
    let mut titles = titles(&wanted);
    let known = ludusavi::game_files(&titles.values().cloned().collect());
    let mut look = Look::at(Some(root.clone()));
    let done = appids
        .iter()
        .map(|&appid| {
            let mut mode = || mode_for(&mut look, &account, appid, false);
            let result = match all.iter().find(|a| a.appid == appid) {
                Some(app) => insert(&root, &account, app, titles.remove(&appid), FoundChoice::default(), mode(), &known, None),
                None => Err(not_installed(appid)),
            };
            Done::of(appid, None, result)
        })
        .collect();
    // The save locations of all of them, with one read of Ludusavi's database.
    if let Err(e) = games::refresh_ludusavi_saves(None) {
        log(format!("no save locations from Ludusavi's database yet: {e:#}"));
    }
    done
}

/// Every game Steam installed that isn't in the library yet ("all backup
/// only": nothing can go wrong with it; the ones Steam Cloud doesn't keep
/// are managed, as in [`add`]). The ones whose save location isn't known
/// are reported.
pub fn backup_all(cfg: &AppConfig) -> Vec<Done> {
    let Ok((root, account)) = steam_account(cfg) else { return Vec::new() };
    let new: Vec<u32> = games_in(&root).iter().filter(|a| entry_of(cfg, &account, a.appid).is_none()).map(|a| a.appid).collect();
    add_many(cfg, &new)
}

/// Remember the games Steam has installed now as seen: turning on backing
/// up new ones by themselves ([`backup_new`]) leaves these to the user.
pub fn mark_installed_seen(cfg: &AppConfig) -> Result<()> {
    let (root, _) = steam_account(cfg)?;
    let ids: Vec<u32> = steam::installed_apps(&root).iter().map(|a| a.appid).collect();
    state::update(|s| s.steam_seen.extend(ids))
}

/// The games to back up by themselves: installed, never seen before, and
/// not in the library.
fn fresh(installed: &[u32], seen: &std::collections::BTreeSet<u32>, added: impl Fn(u32) -> bool) -> Vec<u32> {
    installed.iter().copied().filter(|id| !seen.contains(id) && !added(*id)).collect()
}

/// With "back up games Steam installs from now on" on
/// ([`AppConfig::steam_auto_backup`]): add the games Steam installed since
/// the last look, backup only (as [`add_many`]), and remember them as seen,
/// added or not (one whose save location isn't known is left to the user).
/// Reads Steam's app manifests only; nothing when the setting is off.
pub fn backup_new(cfg: &AppConfig) -> Vec<Done> {
    if !cfg.steam_auto_backup {
        return Vec::new();
    }
    let Ok((root, account)) = steam_account(cfg) else { return Vec::new() };
    let installed: Vec<u32> = games_in(&root).iter().map(|a| a.appid).collect();
    let seen = state::load().steam_seen;
    let new = fresh(&installed, &seen, |id| entry_of(cfg, &account, id).is_some());
    if let Err(e) = state::update(|s| s.steam_seen.extend(installed.iter().copied())) {
        log(format!("can't remember the Steam games seen: {e:#}"));
    }
    if new.is_empty() {
        return Vec::new();
    }
    let done = add_many(cfg, &new);
    for d in &done {
        match &d.error {
            None => log(format!("{}: newly installed in Steam, backed up by itself", d.appid)),
            Some(e) => log(format!("{}: newly installed in Steam, not backed up: {e}", d.appid)),
        }
    }
    done
}

// ---------------------------------------------------------- taking over

/// What the kept version of the saves before a take-over is called.
fn before_take_over() -> String {
    crate::tr!("接管前", "Before taking over from Steam Cloud")
}

/// Step 4 of [`take_over`]: the saves as they are now are a kept version in
/// the cloud. One with the same content is kept instead of uploading again.
/// Fails unless the cloud has it; as a rule no version of them waits for the
/// cloud then ([`sync::backup_while`]). Once the user changed the game
/// ([`look_again`]) nothing more goes there: what was sent can't be taken
/// back. That is what this fails with then, also when something else went
/// wrong.
fn keep_before(ctx: &Ctx, game: &GameEntry) -> Result<()> {
    let kept = keep_now(ctx, game);
    look_again(game)?;
    kept
}

fn keep_now(ctx: &Ctx, game: &GameEntry) -> Result<()> {
    let local = snapshot::local_state(game)?;
    if local.is_empty() {
        log(format!("{}: no saves yet, nothing to keep before taking over", game.key));
        return Ok(());
    }
    // Reached, or nothing is changed.
    ctx.cloud()?.list_snapshots(&game.key)?;
    match sync::backup_while(ctx, game, &before_take_over(), &|| look_again(game)) {
        Ok(Outcome::Uploaded { id }) => {
            log(format!("{}: kept {id} before taking over", game.key));
            Ok(())
        }
        Ok(other) => bail!("{other:?}"),
        Err(e) if sync::must_wait(&e) || crate::pause::is_paused_error(&e) => bail!(crate::tr!(
            "接管前要先把现在的存档保存到云端，但现在连不上云盘：{e:#}",
            "Before taking over, the saves as they are now have to be in the cloud, and it can't be reached: {e:#}"
        )),
        Err(e) => Err(e),
    }
}

/// The user changed the game while it was being handed over: its backup was
/// turned off, 「同步」 was taken back, or it was removed. What they set
/// counts, and Steam is put back as it was before.
#[derive(Debug)]
pub struct ChangedMeanwhile {
    pub game: String,
    /// Steam Cloud had been turned off by then, and couldn't be turned on
    /// again: the user has to, or nothing keeps the saves.
    pub cloud_off: bool,
}

impl std::fmt::Display for ChangedMeanwhile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self.cloud_off {
            false => crate::tr!(
                "「{}」的设置在这期间改过，没有改成同步",
                "The settings of \"{}\" were changed meanwhile, so it wasn't switched to sync",
                self.game
            ),
            true => crate::tr!(
                "「{}」的设置在这期间改过，但 Steam 云存档没能重新打开。请在 Steam 里右键这个游戏 → 属性 → 通用，打开「在 Steam 云中保留游戏存档」",
                "The settings of \"{}\" were changed meanwhile, but Steam Cloud couldn't be turned on again. In Steam, right-click the game → Properties → General and turn on \"Keep game saves in the Steam Cloud\"",
                self.game
            ),
        };
        f.write_str(&text)
    }
}

impl std::error::Error for ChangedMeanwhile {}

impl ChangedMeanwhile {
    fn of(game: &GameEntry) -> anyhow::Error {
        ChangedMeanwhile { game: game.name.clone(), cloud_off: false }.into()
    }
}

/// Whether the user still wants a game handed over that is set up like this
/// `now`, and was like `then` when that began.
fn still_wanted(then: &GameEntry, now: &GameEntry) -> bool {
    let waits = |g: &GameEntry| g.store.as_ref().is_some_and(|s| s.wants_sync);
    // Another program that was faster handing it over took it off the list too.
    let managed = now.store.as_ref().is_some_and(|s| s.mode == StoreMode::Managed);
    (now.auto_sync || !then.auto_sync) && (waits(now) || !waits(then) || managed)
}

/// [`still_wanted`], by the settings as they are on disk: the hand-over
/// works with a copy of them, and keeping large saves takes minutes in which
/// nothing stops the user from changing the game.
fn look_again(then: &GameEntry) -> Result<()> {
    match config::load()?.game(&then.key) {
        Some(now) if still_wanted(then, now) => Ok(()),
        _ => Err(ChangedMeanwhile::of(then)),
    }
}

/// The game, for the steps of a hand-over in Steam and its entry, which
/// come once the saves are kept (and for the switch a plugin that can't set
/// launch options turns off before [`take_over`]); looked at again then. A
/// removal ([`games::remove`]) waits for them, and gives back what they set
/// in Steam, or it went first and is seen here. Not held across keeping the
/// saves: that takes the game for itself ([`sync::backup_while`]), and a
/// game being synced isn't handed over ([`busy`]).
fn steps_in_steam(then: &GameEntry) -> Result<sync::GameLock> {
    let held = sync::lock_game(&then.key, &sync::Gate::default())?;
    look_again(then)?;
    Ok(held)
}

/// The last step of a hand-over: the entry is managed and syncs by itself,
/// unless the user changed it meanwhile. With `wrapper` the launch options
/// go through it now; `original` are the user's own.
fn set_managed(then: &GameEntry, wrapper: bool, original: &Option<String>) -> Result<GameEntry> {
    config::update(|cfg| {
        let Some(g) = cfg.game_mut(&then.key).filter(|g| still_wanted(then, g)) else { return Err(ChangedMeanwhile::of(then)) };
        if let Some(s) = g.store.as_mut() {
            s.mode = StoreMode::Managed;
            s.wants_sync = false;
            if wrapper {
                s.wrapper = true;
                s.original_options = original.clone();
            }
        }
        g.auto_sync = true;
        Ok(g.clone())
    })
}

/// The launch options couldn't be put back after a hand-over that wasn't
/// finished: the entry says that they go through the wrapper, so that they
/// are given back with the game ([`give_back_options`]).
fn wrapper_stays(key: &str, original: &Option<String>, why: &anyhow::Error) {
    log(format!("{key}: the launch options still go through the wrapper: {why:#}"));
    let noted = games::update_game(key, |g| {
        if let Some(s) = g.store.as_mut() {
            s.wrapper = true;
            s.original_options = original.clone();
        }
        Ok(())
    });
    if let Err(e) = noted {
        log(format!("{key}: that couldn't be noted: {e:#}"));
    }
}

/// Let Ludonimbus keep the saves of a game Steam installed, once the user
/// turned Steam Cloud off for it. In this order, stopping at the first step
/// that fails, with nothing changed by then:
///
/// 1. With `wrapper`, Steam is closed (`STEAM_RUNNING:`); the game isn't
///    running and isn't being synced.
/// 2. Steam's last cloud sync of the game is complete
///    (`STEAM_NOT_SYNCED:`): otherwise this device may not have the
///    newest saves yet. Not asked of a game Steam Cloud doesn't keep.
/// 3. Steam Cloud is off for the game, by its own switch or the account's, as
///    Steam's files say (`STEAM_CLOUD_ON:`, also while that can't be told;
///    said first then). Ludonimbus never flips it.
/// 4. The saves as they are now are a kept version in the cloud ("before
///    taking over"). No cloud, no take-over.
/// 5. With `wrapper`, the launch options go through the wrapper, with the
///    user's own behind `%command%`; theirs are remembered for the
///    hand-back. Without, the game is synced in the background ([`poll`]).
/// 6. The entry is managed and syncs by itself.
///
/// What the user changes of the game meanwhile counts
/// ([`ChangedMeanwhile`]): looked at first, again before anything of step 4
/// goes to the cloud and once the saves are kept, once more with the game
/// held for steps 5 and 6, and as the entry is written, which puts the
/// launch options back. A removal ([`games::remove`]) waits for steps 5 and 6.
pub fn take_over(ctx: &Ctx, key: &str, wrapper: bool) -> Result<GameEntry> {
    let game = ctx.game(key)?;
    look_again(&game)?;
    let link = store_link(&game)?.clone();
    let root = steam_root(&ctx.cfg)?;
    if wrapper {
        steam::ensure_closed_for_options(&root)?;
    }
    if let Some(reason) = busy(&game) {
        bail!(reason);
    }
    let known = Look::at(Some(root.clone())).by_the_files().known_of(&link);
    if let Some(unsure) = known.unsure {
        let (name, why, first) = (&game.name, unsure.why(), unsure.first());
        bail!(crate::tr!(
            "STEAM_CLOUD_ON: 没能确认「{name}」的 Steam 云存档已经关掉（{why}）。{first}，再接管",
            "STEAM_CLOUD_ON: It can't be told whether Steam Cloud is off for \"{name}\" ({why}). {first}, then take it over"
        ));
    }
    if known.synced == Some(false) {
        bail!(crate::tr!(
            "STEAM_NOT_SYNCED: Steam 上次没有和云端同步完「{}」。请打开 Steam 等它同步完成（必要时启动一次游戏再退出），然后再接管",
            "STEAM_NOT_SYNCED: Steam didn't finish syncing \"{}\" with Steam Cloud last time. Start Steam and let it finish (start the game once and quit if needed), then take it over",
            game.name
        ));
    }
    if known.cloud == Cloud::On {
        bail!(crate::tr!(
            "STEAM_CLOUD_ON: 「{}」的 Steam 云存档还开着。请在 Steam 里右键这个游戏 → 属性 → 通用，关掉「在 Steam 云中保留游戏存档」，然后再接管",
            "STEAM_CLOUD_ON: Steam Cloud is still on for \"{}\". In Steam, right-click the game → Properties → General and turn off \"Keep game saves in the Steam Cloud\", then take it over",
            game.name
        ));
    }
    let runner = paths::runner_exe();
    let mut original = link.original_options.clone();
    let mut now = None;
    if wrapper {
        if !runner.is_file() {
            bail!(crate::tr!("找不到启动包装器 {}，请重新安装 Ludonimbus", "The launch wrapper {} is missing. Please reinstall Ludonimbus", runner.display()));
        }
        steam::can_set_launch_options(&root, &link.account, link.appid)?;
        now = steam::launch_options(&root, &link.account, link.appid)?;
        // Through the wrapper already (taken over before): the user's own
        // options are behind it.
        original = match now.as_deref().and_then(steam::parse_wrapped) {
            Some(w) => original.or_else(|| Some(w.original).filter(|o| !o.is_empty())),
            None => now.clone(),
        };
    }
    keep_before(ctx, &game)?;
    let held = steps_in_steam(&game)?;
    if wrapper {
        let options = steam::wrapper_options(&runner, key, original.as_deref().unwrap_or_default());
        steam::set_launch_options(&root, &link.account, link.appid, Some(&options))?;
    }
    let entry = match set_managed(&game, wrapper, &original) {
        Ok(entry) => entry,
        Err(e) => {
            if wrapper {
                if let Err(why) = steam::set_launch_options(&root, &link.account, link.appid, now.as_deref()) {
                    wrapper_stays(key, &original, &why);
                }
            }
            return Err(e);
        }
    };
    drop(held);
    log(format!("{key}: taken over from Steam Cloud ({})", if wrapper { "through the wrapper" } else { "without the wrapper" }));
    tell(ctx, &entry);
    Ok(entry)
}

/// The other devices are told now that Ludonimbus syncs the game here:
/// other versions of it can sync with this one from here on
/// ([`crate::versions`]).
fn tell(ctx: &Ctx, entry: &GameEntry) {
    let mut cfg = ctx.cfg.clone();
    if let Some(g) = cfg.game_mut(&entry.key) {
        *g = entry.clone();
    }
    if let Err(e) = ctx.cloud().and_then(|cloud| cloud.put_device(&crate::cloud::device_info(&cfg))) {
        log(format!("{}: the other devices are told later: {e:#}", entry.key));
    }
}

/// Why a change in Steam didn't read back.
fn not_changed(what: &str) -> anyhow::Error {
    anyhow!(crate::tr!(
        "Steam 没有改过来（{what}）。请在 Steam 里看一下这个游戏的属性，再试一次",
        "Steam didn't take the change ({what}). Look at the game's properties in Steam and try again"
    ))
}

/// Set the launch options through Steam itself and check that they read
/// back as set.
fn set_options_through(hands: &dyn SteamHands, link: &StoreLink, options: &str) -> Result<()> {
    let after = hands.set_launch_options(&link.account, link.appid, options)?;
    if after.launch_options.as_deref().map(str::trim) != Some(options.trim()) {
        return Err(not_changed("LaunchOptions"));
    }
    Ok(())
}

/// Steam Cloud on again for a game that stays with it after all. `false`
/// when Steam didn't take that.
fn cloud_on_again(hands: &dyn SteamHands, key: &str, link: &StoreLink) -> bool {
    let on = hands.set_cloud(&link.account, link.appid, true).and_then(|r| match r.app_enabled || !r.available {
        true => Ok(()),
        false => Err(not_changed("Steam Cloud")),
    });
    if let Err(e) = &on {
        log(format!("{key}: Steam Cloud couldn't be turned on again: {e:#}"));
    }
    on.is_ok()
}

/// `e`, why a hand-over went no further after Steam Cloud was turned off
/// for it, which tells the user when it stayed off: it couldn't be turned
/// on again, and nothing keeps the saves until they do.
fn with_cloud_off(e: anyhow::Error, cloud_off: bool) -> anyhow::Error {
    match e.downcast::<ChangedMeanwhile>() {
        Ok(c) => ChangedMeanwhile { cloud_off, ..c }.into(),
        Err(e) if cloud_off => e.context(crate::tr!(
            "没有改成同步，Steam 云存档也没能重新打开（请在 Steam 里右键这个游戏 → 属性 → 通用，打开「在 Steam 云中保留游戏存档」）",
            "It wasn't switched to sync, and Steam Cloud couldn't be turned on again (in Steam, right-click the game → Properties → General and turn on \"Keep game saves in the Steam Cloud\")"
        )),
        Err(e) => e,
    }
}

/// Taking over goes on once Steam is closed: it runs (`STEAM_RUNNING:`;
/// whoever asked closes it and goes on from there), or its file doesn't say
/// yet that Steam Cloud is off (`STEAM_CLOUD_ON:`), which Steam writes then.
/// Steam Cloud, turned off through a plugin for that, stays off meanwhile.
/// Only by the code ([`has_code`]): a game called so goes no further for
/// something else, and Steam Cloud goes on again.
fn once_steam_is_closed(e: &anyhow::Error) -> bool {
    has_code(e, "STEAM_RUNNING") || has_code(e, "STEAM_CLOUD_ON")
}

/// [`take_over`] with Steam's own hands ([`SteamHands`], a Steam plugin),
/// once the user confirmed that Steam Cloud is turned off for the game:
///
/// 1. The game isn't running and isn't being synced.
/// 2. What Steam says now is read. Steam is done syncing the game with
///    Steam Cloud (`STEAM_NOT_SYNCED:`; Steam's status when it says so,
///    else its files).
/// 3. With `wrapper`, the wrapper program is there; the user's launch
///    options are the ones Steam has now.
/// 4. The saves as they are now are a kept version in the cloud.
/// 5. Steam turns Steam Cloud off for the game (read first: the switch is a
///    toggle), and it reads back off.
/// 6. With `wrapper`, Steam sets the launch options while it runs and they
///    read back as set; otherwise the switch is turned on again and this
///    fails.
/// 7. The entry is managed; otherwise both go back to how they were and
///    this fails.
///
/// Nothing in Steam changes before step 5. What the user changes of the game
/// meanwhile counts ([`ChangedMeanwhile`]): looked at before step 1, before
/// anything of step 4 goes to the cloud, before step 5 with the game held
/// from then on (a removal, [`games::remove`], waits), and in step 7. When
/// the plugin can't set launch options, the switch is turned off, with the
/// game held just for that, and the rest is [`take_over`]'s, in Steam's
/// file with Steam closed (`STEAM_RUNNING:` while it runs, and
/// `STEAM_CLOUD_ON:` until Steam's file says the switch is off: it stays off
/// for that). When that goes no further for anything else, the switch is
/// turned on again, or the error says that it is still off.
pub fn take_over_through(ctx: &Ctx, key: &str, wrapper: bool, hands: &dyn SteamHands) -> Result<GameEntry> {
    let game = ctx.game(key)?;
    look_again(&game)?;
    let link = store_link(&game)?.clone();
    if let Some(reason) = busy(&game) {
        bail!(reason);
    }
    let root = steam::root(&ctx.cfg);
    let now = hands.read(&link.account, link.appid)?;
    let by_files = || root.as_deref().is_some_and(|r| steam::app_cloud(r, &link.account, link.appid).synchronized());
    if now.available && !now.synced().unwrap_or_else(by_files) {
        bail!(crate::tr!(
            "STEAM_NOT_SYNCED: Steam 还没有和云端同步完「{}」。等 Steam 同步完成（必要时启动一次游戏再退出），然后再接管",
            "STEAM_NOT_SYNCED: Steam hasn't finished syncing \"{}\" with Steam Cloud. Let it finish (start the game once and quit if needed), then take it over",
            game.name
        ));
    }
    // Off already (the game's switch, or the account's): nothing to turn.
    let turn_off = || -> Result<bool> {
        if !now.on() {
            return Ok(false);
        }
        let after = hands.set_cloud(&link.account, link.appid, false)?;
        if after.available && after.app_enabled {
            return Err(not_changed("Steam Cloud"));
        }
        log(format!("{key}: Steam turned Steam Cloud off for the game"));
        Ok(true)
    };
    if wrapper && !hands.sets_launch_options() {
        // The launch options go into Steam's file, with Steam closed: Steam
        // Cloud stays off until then ([`once_steam_is_closed`]). When taking
        // over goes no further for anything else, it goes on again. Turned
        // off with the game held, as in the steps below: a removal isn't in
        // the middle of it, and one that went first is seen.
        let turned = {
            let _held = steps_in_steam(&game)?;
            turn_off()?
        };
        return take_over(ctx, key, true).map_err(|e| match turned && !once_steam_is_closed(&e) {
            true => with_cloud_off(e, !cloud_on_again(hands, key, &link)),
            false => e,
        });
    }
    let runner = paths::runner_exe();
    let mut original = link.original_options.clone();
    let mut current = None;
    if wrapper {
        if !runner.is_file() {
            bail!(crate::tr!("找不到启动包装器 {}，请重新安装 Ludonimbus", "The launch wrapper {} is missing. Please reinstall Ludonimbus", runner.display()));
        }
        current = options_now(root.as_deref(), &link, Some(&now));
        // Through the wrapper already (taken over before): the user's own
        // options are behind it.
        original = match current.as_deref().and_then(steam::parse_wrapped) {
            Some(w) => original.or_else(|| Some(w.original).filter(|o| !o.is_empty())),
            None => current.clone(),
        };
    }
    keep_before(ctx, &game)?;
    let held = steps_in_steam(&game)?;
    let turned = turn_off()?;
    if wrapper {
        let options = steam::wrapper_options(&runner, key, original.as_deref().unwrap_or_default());
        if let Err(e) = set_options_through(hands, &link, &options) {
            return Err(with_cloud_off(e, turned && !cloud_on_again(hands, key, &link)));
        }
    }
    let entry = match set_managed(&game, wrapper, &original) {
        Ok(entry) => entry,
        Err(e) => {
            let cloud_off = turned && !cloud_on_again(hands, key, &link);
            if wrapper {
                if let Err(why) = set_options_through(hands, &link, current.as_deref().unwrap_or_default()) {
                    wrapper_stays(key, &original, &why);
                }
            }
            return Err(with_cloud_off(e, cloud_off));
        }
    };
    drop(held);
    log(format!("{key}: taken over from Steam Cloud through Steam ({})", if wrapper { "through the wrapper" } else { "without the wrapper" }));
    tell(ctx, &entry);
    Ok(entry)
}

// ------------------------------------------------- 「同步」 from inside Steam

/// 「同步」 was chosen for a game Steam installed, inside Steam: it is handed
/// over ([`finish_wanted`]) once it has ended and Steam Cloud is done with
/// it. `false` takes that back.
pub fn want_sync(key: &str, on: bool) -> Result<GameEntry> {
    let game = config::load()?.require_game(key)?.clone();
    let link = store_link(&game)?;
    let already = link.mode == StoreMode::Managed && link.wrapper && game.auto_sync;
    let want = on && !already;
    let entry = games::update_game(key, |g| {
        if let Some(s) = g.store.as_mut() {
            s.wants_sync = want;
        }
        if want {
            g.auto_sync = true;
        }
        Ok(())
    })?;
    log(format!("{key}: to be synced by Ludonimbus {}", if want { "once it has ended" } else { "no more (or it is already)" }));
    Ok(entry)
}

/// How long a game that waits is left alone after a try.
const WANTED_AGAIN: Duration = Duration::from_secs(30);
/// Tries that failed for something else than Steam Cloud not being done,
/// until it is given up.
const WANTED_TRIES: u32 = 5;

/// The tries of [`finish_wanted`], from one call to the next.
#[derive(Default)]
pub struct Wanted {
    next: HashMap<String, Instant>,
    failed: HashMap<String, u32>,
}

impl Wanted {
    /// Games that wait and may be tried now.
    pub fn due<'a>(&self, cfg: &'a AppConfig) -> Vec<&'a GameEntry> {
        let now = Instant::now();
        let waits = |g: &&GameEntry| g.auto_sync && g.store.as_ref().is_some_and(|s| s.wants_sync);
        cfg.games.iter().filter(waits).filter(|g| self.next.get(&g.key).is_none_or(|t| now >= *t)).collect()
    }

    /// Settled: nothing is left of its tries.
    fn forget(&mut self, key: &str) {
        self.next.remove(key);
        self.failed.remove(key);
    }

    /// Tests: every game may be tried again now.
    #[doc(hidden)]
    pub fn at_once(&mut self) {
        self.next.clear();
    }

    /// A try failed: whether it is given up now.
    fn note(&mut self, key: &str, e: &anyhow::Error) -> bool {
        self.next.insert(key.to_string(), Instant::now() + WANTED_AGAIN);
        // Steam takes a moment to finish with Steam Cloud after a game.
        if has_code(e, "STEAM_NOT_SYNCED") {
            return false;
        }
        let n = self.failed.entry(key.to_string()).or_default();
        *n += 1;
        *n >= WANTED_TRIES
    }
}

/// Steam's own hands for the games of an account, when a plugin is connected.
pub type HandsFor<'a> = &'a dyn Fn(&str) -> Option<Box<dyn SteamHands>>;

/// The plugin connected for `account` ([`HandsFor`]).
pub fn plugin_hands(account: &str) -> Option<Box<dyn SteamHands>> {
    plugin::Plugin::for_account(account).map(|p| Box::new(p) as Box<dyn SteamHands>)
}

/// Hand over the games 「同步」 was chosen for inside Steam ([`want_sync`]),
/// through the plugin there (`hands`): the ones that aren't being played nor
/// synced (`begin` claims one). Tried again until it works; one that keeps
/// failing stays as it is, with the reason where the panel shows it. One the
/// user changed their mind about meanwhile is as they want it: nothing is
/// said, unless Steam Cloud stayed off ([`ChangedMeanwhile`]). Returns what
/// became of each that is settled.
pub fn finish_wanted(
    ctx: &Ctx,
    tries: &std::sync::Mutex<Wanted>,
    hands: HandsFor,
    begin: &dyn Fn(&str) -> Option<crate::localapi::Guard>,
) -> Vec<(String, Result<GameEntry>)> {
    let lock = || tries.lock().unwrap_or_else(|e| e.into_inner());
    let mut out = Vec::new();
    let due: Vec<GameEntry> = lock().due(&ctx.cfg).into_iter().cloned().collect();
    for g in due {
        let Some(link) = g.store.as_ref() else { continue };
        if busy(&g).is_some() {
            continue;
        }
        let Some(hands) = hands(&link.account) else { continue };
        let Some(_guard) = begin(&g.key) else { continue };
        match take_over_through(ctx, &g.key, hands.sets_launch_options(), &*hands) {
            Ok(entry) => {
                lock().forget(&g.key);
                out.push((g.key.clone(), Ok(entry)));
            }
            Err(e) => {
                let changed = e.downcast_ref::<ChangedMeanwhile>().map(|c| c.cloud_off);
                log(format!("{}: not handed over{}: {e:#}", g.key, if changed.is_some() { "" } else { " yet" }));
                if changed.is_none() && !lock().note(&g.key, &e) {
                    continue;
                }
                lock().forget(&g.key);
                match changed {
                    Some(false) => continue,
                    Some(true) => {}
                    None => drop(want_sync(&g.key, false)),
                }
                let why = crate::tr!("没有改成同步：{}", "Not switched to sync: {}", plain(&e));
                let _ = state::update_game(&g.key, |s| s.last_error = Some(why.clone()));
                out.push((g.key.clone(), Err(e)));
            }
        }
    }
    out
}

/// Whether `e` says `code`: one of the messages it is made of starts with
/// it, followed by `:` or nothing more (`STEAM_RUNNING: …`). Not where the
/// code is only in the words, which may name a game or a path.
pub fn has_code(e: &anyhow::Error, code: &str) -> bool {
    e.chain().any(|m| m.to_string().strip_prefix(code).is_some_and(|rest| rest.is_empty() || rest.starts_with(':')))
}

/// An error in words, without the code in front of it (`STEAM_RUNNING: …`).
pub fn plain(e: &anyhow::Error) -> String {
    let text = format!("{e:#}");
    match text.split_once(": ") {
        Some((code, rest)) if !code.is_empty() && code.chars().all(|c| c.is_ascii_uppercase() || c == '_') => rest.to_string(),
        _ => text,
    }
}

/// Steam Cloud keeps the game's saves on this device, or may: what a game
/// that isn't in the library is added as ([`add`]).
pub fn kept_by_steam(cfg: &AppConfig, account: &str, appid: u32) -> bool {
    Look::at(steam::root(cfg)).known(account, appid, Library::NotAdded).keeps()
}

/// Put back the launch options a game Steam installed had before the
/// wrapper went in, while they still go through it for this game (changed
/// in Steam since, they are the user's and stay): through the Steam plugin
/// while Steam runs when it can, else in Steam's file, which needs Steam
/// closed (`STEAM_RUNNING:`). Without Steam on this device there is nothing
/// to put back.
pub(crate) fn give_back_options(cfg: &AppConfig, game: &GameEntry) -> Result<()> {
    let Some(link) = game.store.as_ref().filter(|s| s.wrapper) else { return Ok(()) };
    let Some(root) = steam::root(cfg) else { return Ok(()) };
    if let Some(hands) = plugin::Plugin::for_account(&link.account).filter(|h| h.caps.launch_options) {
        let now = hands.read(&link.account, link.appid)?;
        if let Some(w) = now.launch_options.as_deref().and_then(steam::parse_wrapped).filter(|w| w.key == game.key) {
            let before = link.original_options.clone().or_else(|| Some(w.original).filter(|o| !o.is_empty()));
            set_options_through(&hands, link, before.as_deref().unwrap_or_default())?;
            log(format!("{}: launch options given back through Steam", game.key));
        }
        return Ok(());
    }
    let now = steam::launch_options(&root, &link.account, link.appid)?;
    let Some(w) = now.as_deref().and_then(steam::parse_wrapped).filter(|w| w.key == game.key) else { return Ok(()) };
    let before = link.original_options.clone().or_else(|| Some(w.original).filter(|o| !o.is_empty()));
    steam::set_launch_options(&root, &link.account, link.appid, before.as_deref())?;
    log(format!("{}: launch options given back", game.key));
    Ok(())
}

/// Give a game back to Steam Cloud: the launch options it had before the
/// wrapper (Steam closed), and backup only again. The user turns Steam
/// Cloud on in Steam; should Steam then ask which saves to keep, the ones on
/// this device are the current ones.
pub fn hand_back(ctx: &Ctx, key: &str) -> Result<GameEntry> {
    let game = ctx.game(key)?;
    store_link(&game)?;
    if let Some(reason) = busy(&game) {
        bail!(reason);
    }
    give_back_options(&ctx.cfg, &game)?;
    let entry = games::update_game(key, |g| {
        if let Some(s) = g.store.as_mut() {
            s.mode = StoreMode::Backup;
            s.wants_sync = false;
            s.wrapper = false;
            s.original_options = None;
        }
        Ok(())
    })?;
    log(format!("{key}: handed back to Steam Cloud"));
    Ok(entry)
}

/// [`hand_back`] with Steam's own hands, once the user confirmed it: Steam
/// turns Steam Cloud on for the game again first (when it doesn't read back
/// on, the hand-back goes on and the user turns it on in Steam), then the
/// launch options go back to what they were before the wrapper: through
/// Steam while it runs, or in Steam's file with Steam closed when the
/// plugin can't set them (`STEAM_RUNNING:` while it runs). Backup only
/// again.
pub fn hand_back_through(ctx: &Ctx, key: &str, hands: &dyn SteamHands) -> Result<GameEntry> {
    let game = ctx.game(key)?;
    let link = store_link(&game)?.clone();
    if let Some(reason) = busy(&game) {
        bail!(reason);
    }
    match hands.set_cloud(&link.account, link.appid, true) {
        Ok(r) if r.app_enabled || !r.available => log(format!("{key}: Steam turned Steam Cloud on for the game again")),
        Ok(_) => log(format!("{key}: Steam Cloud didn't read back on")),
        Err(e) => log(format!("{key}: Steam Cloud couldn't be turned on again: {e:#}")),
    }
    if !link.wrapper || !hands.sets_launch_options() {
        return hand_back(ctx, key);
    }
    let now = hands.read(&link.account, link.appid)?;
    let current = options_now(steam::root(&ctx.cfg).as_deref(), &link, Some(&now));
    if let Some(w) = current.as_deref().and_then(steam::parse_wrapped).filter(|w| w.key == game.key) {
        let before = link.original_options.clone().or_else(|| Some(w.original).filter(|o| !o.is_empty()));
        set_options_through(hands, &link, before.as_deref().unwrap_or_default())?;
        log(format!("{key}: launch options given back through Steam"));
    }
    let entry = games::update_game(key, |g| {
        if let Some(s) = g.store.as_mut() {
            s.mode = StoreMode::Backup;
            s.wants_sync = false;
            s.wrapper = false;
            s.original_options = None;
        }
        Ok(())
    })?;
    log(format!("{key}: handed back to Steam Cloud through Steam"));
    Ok(entry)
}

/// Whether Steam Cloud is still off for a game Ludonimbus manages, as
/// [`recheck`] finds it.
#[derive(Debug, Clone)]
pub enum Recheck {
    /// It is off, or the game has none; or Ludonimbus doesn't manage the game.
    AsItWas,
    /// It is on again: the game is backup only from now on, and this is its
    /// entry in the configuration.
    OnAgain(GameEntry),
    /// It can't be told just now. The game stays managed, and nothing about it
    /// changes in the configuration; a sync that nobody chose a side for only
    /// uploads, as Steam may be syncing the saves too. As soon as it can be
    /// told, the game goes on syncing, or is backup only.
    CantTell(Unsure),
}

/// Whether Steam Cloud is still off for a game Ludonimbus manages. When it is
/// on again, the game goes back to backup only in the configuration: from then
/// on nothing is written into its saves by itself. The wrapper stays in the
/// launch options; it does no harm there. When that can't be told, nothing
/// changes ([`Recheck::CantTell`]): Steam's folder may be on a drive that isn't
/// connected, and what the user chose isn't undone for that.
pub fn recheck(cfg: &AppConfig, game: &GameEntry) -> Result<Recheck> {
    let Some(link) = managed(game) else { return Ok(Recheck::AsItWas) };
    let known = Look::at(steam::root(cfg)).known_of(link);
    note(&game.key, known.unsure);
    if let Some(why) = known.unsure {
        return Ok(Recheck::CantTell(why));
    }
    if known.cloud != Cloud::On {
        return Ok(Recheck::AsItWas);
    }
    log(format!("{}: Steam Cloud is on again for this game; backup only from now on", game.key));
    let entry = games::update_game(&game.key, |g| {
        if let Some(s) = g.store.as_mut() {
            s.mode = StoreMode::Backup;
        }
        Ok(())
    })?;
    Ok(Recheck::OnAgain(entry))
}

/// Say in the log that it can't be told whether Steam Cloud is still off for a
/// managed game (`why`), and that it can again: once each, as the background
/// looks every few minutes.
fn note(key: &str, why: Option<Unsure>) {
    static NOTED: Mutex<BTreeMap<String, Unsure>> = Mutex::new(BTreeMap::new());
    let mut noted = NOTED.lock().unwrap_or_else(|e| e.into_inner());
    let before = match why {
        Some(why) => noted.insert(key.to_string(), why),
        None => noted.remove(key),
    };
    match why {
        _ if why == before => {}
        Some(why) => log(format!("{key}: whether Steam Cloud is still off can't be told ({why:?}): still managed, only uploaded until it can")),
        None => log(format!("{key}: whether Steam Cloud is still off can be told again")),
    }
}

/// The entry a sync about to run goes by, after [`recheck`], and why it only
/// uploads, when it can't be told whether Steam Cloud is still off. With Steam
/// Cloud on again the entry is backup only, also when that couldn't be written
/// down.
pub(crate) fn rechecked(cfg: &AppConfig, mut game: GameEntry) -> (GameEntry, Option<Unsure>) {
    let on_again = match recheck(cfg, &game) {
        Ok(Recheck::AsItWas) => false,
        Ok(Recheck::CantTell(why)) => return (game, Some(why)),
        Ok(Recheck::OnAgain(_)) | Err(_) => true,
    };
    if let Some(s) = game.store.as_mut().filter(|_| on_again) {
        s.mode = StoreMode::Backup;
    }
    (game, None)
}

/// Take over every game in backup only mode at once. Refused unless Steam
/// Cloud is known to be off for the whole account (its switch for every
/// game); each game then goes through [`take_over`], and the ones whose last
/// Steam sync wasn't complete or whose saves couldn't be kept in the cloud
/// are reported and stay as they are.
pub fn take_over_all(ctx: &Ctx, wrapper: bool) -> Result<Vec<Done>> {
    let (root, account) = steam_account(&ctx.cfg)?;
    let backed_up = backed_up(&ctx.cfg, &account);
    let mut look = Look::at(Some(root)).by_the_files();
    for known in backed_up.iter().filter_map(|g| g.store.as_ref()).map(|link| look.known_of(link)) {
        match known.account {
            Ok(false) => {}
            Ok(true) => bail!(crate::tr!(
                "STEAM_CLOUD_ON: 要全部接管，请先在 Steam 的设置 → 云里关掉 Steam 云（对所有游戏）",
                "STEAM_CLOUD_ON: To take over every game, first turn Steam Cloud off for all games in Steam's Settings → Cloud"
            )),
            Err(unsure) => {
                let (why, first) = (unsure.why(), unsure.first());
                bail!(crate::tr!(
                    "STEAM_CLOUD_ON: 没能确认 Steam 云已经对所有游戏关掉（{why}）。{first}，再全部接管",
                    "STEAM_CLOUD_ON: It can't be told whether Steam Cloud is off for all games ({why}). {first}, then take over every game"
                ))
            }
        }
    }
    let take = |g: &GameEntry| take_over(ctx, &g.key, wrapper);
    Ok(backed_up.into_iter().map(|g| Done::of(g.store.as_ref().map_or(0, |s| s.appid), Some(g.key.clone()), take(g))).collect())
}

/// The games of `account` that are backup only.
fn backed_up<'a>(cfg: &'a AppConfig, account: &str) -> Vec<&'a GameEntry> {
    cfg.games.iter().filter(|g| state(g) == State::Backup && g.store.as_ref().is_some_and(|s| s.account == account)).collect()
}

/// [`take_over_all`] with Steam's own hands, once the user confirmed that
/// Steam Cloud is turned off for these games: the account's switch can stay
/// on, and each game goes through [`take_over_through`]. Steam stays open
/// when the launch options can be set through it.
pub fn take_over_all_through(ctx: &Ctx, wrapper: bool, hands: &dyn SteamHands) -> Result<Vec<Done>> {
    let (_, account) = steam_account(&ctx.cfg)?;
    let take = |g: &GameEntry| take_over_through(ctx, &g.key, wrapper, hands);
    let backed_up = backed_up(&ctx.cfg, &account).into_iter();
    Ok(backed_up.map(|g| Done::of(g.store.as_ref().map_or(0, |s| s.appid), Some(g.key.clone()), take(g))).collect())
}

/// Give every game back to Steam Cloud, and every wrapper out of the
/// launch options (an uninstall does this).
pub fn hand_back_all(ctx: &Ctx) -> Vec<Done> {
    let ours: Vec<(u32, String)> =
        ctx.cfg.games.iter().filter_map(|g| g.store.as_ref().filter(|s| s.mode == StoreMode::Managed || s.wrapper).map(|s| (s.appid, g.key.clone()))).collect();
    ours.into_iter().map(|(appid, key)| Done::of(appid, Some(key.clone()), hand_back(ctx, &key))).collect()
}

// -------------------------------------------------------------- background

/// What the background found looking at a game taken over without the
/// wrapper ([`poll`]).
#[derive(Debug)]
pub enum Polled {
    /// Steam Cloud reads on again: backup only from now on.
    Demoted(GameEntry),
    Nothing,
    /// The cloud has a newer version, which waits there for the user to take
    /// it: it can't be told whether Steam Cloud is still off
    /// ([`Recheck::CantTell`]).
    Waits(StatusReport),
    /// The cloud couldn't be reached.
    Offline,
    Synced(Outcome),
}

/// The background's look at a managed game that doesn't start through the
/// wrapper (anti-cheat, a launcher of its own): nothing syncs before it is
/// played, so a newer version in the cloud is pulled while it isn't
/// running, and saves changed meanwhile are uploaded. Steam Cloud is checked
/// again first; while that can't be told, a newer version stays in the cloud,
/// which the user is to hear of ([`Polled::Waits`]). One listing of the save
/// line when there is nothing to do; a conflict is left for the user.
pub fn poll(ctx: &Ctx, game: &GameEntry) -> Result<Polled> {
    let only_uploads = match recheck(&ctx.cfg, game)? {
        Recheck::OnAgain(entry) => return Ok(Polled::Demoted(entry)),
        Recheck::CantTell(_) => true,
        Recheck::AsItWas => false,
    };
    let unwrapped = game.store.as_ref().is_some_and(|s| s.mode == StoreMode::Managed && !s.wrapper);
    if !unwrapped || !game.auto_sync || busy(game).is_some() {
        return Ok(Polled::Nothing);
    }
    let report = sync::check(ctx, game);
    match report.status {
        Status::Offline => Ok(Polled::Offline),
        Status::CloudNewer | Status::CanRestore if only_uploads => Ok(Polled::Waits(report)),
        Status::CloudNewer | Status::CanRestore | Status::LocalChanged | Status::NotUploaded => {
            Ok(Polled::Synced(sync::sync(ctx, game, Resolution::Auto, Trigger::Passive)?))
        }
        _ => Ok(Polled::Nothing),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    #[test]
    fn a_code_is_read_only_in_front() {
        let running = || anyhow!("STEAM_RUNNING: Steam needs to be closed before changing a game's launch options");
        assert!(has_code(&running(), "STEAM_RUNNING"));
        assert!(has_code(&running().context("It wasn't switched to sync"), "STEAM_RUNNING"));
        // The app's own, while it may not close Steam.
        assert!(has_code(&anyhow!("STEAM_RUNNING"), "STEAM_RUNNING"));
        assert!(!has_code(&running(), "STEAM_CLOUD_ON"));
        assert!(!has_code(&anyhow!("STEAM_RUNNINGS: …"), "STEAM_RUNNING"));
        assert!(once_steam_is_closed(&running()));
        assert!(once_steam_is_closed(&anyhow!("STEAM_CLOUD_ON: Steam Cloud is still on for \"STEAM_RUNNING\"")));
        // A game or a folder called so.
        let named = ChangedMeanwhile { game: "STEAM_RUNNING: STEAM_CLOUD_ON".into(), cloud_off: false };
        assert!(!once_steam_is_closed(&named.into()));
        assert!(!once_steam_is_closed(&anyhow!("The launch wrapper /home/STEAM_CLOUD_ON:/STEAM_RUNNING/run is missing")));
    }

    /// How a switch is, by Steam's file and by what Steam itself said before or
    /// after the file was written.
    #[test]
    fn a_switch_goes_by_what_was_said_last() {
        let at = SystemTime::now();
        let second = Duration::from_secs(1);
        let read = |t: SystemTime| Switches::Read(Some(t));
        let (unknown, no_file, no_time) = (Switches::Unknown, Switches::NoFile, Switches::Read(None));
        let (cant_read, not_written) = (Err(Unsure::CantRead), Err(Unsure::NotWritten));
        for (in_file, file, said, is) in [
            // Nothing was said: as the file has it, unless it can't be read.
            (true, read(at), None, Ok(true)),
            (false, read(at), None, Ok(false)),
            (true, no_file, None, Ok(true)),
            (true, unknown, None, cant_read),
            (false, unknown, None, Ok(false)),
            // Said off: the file counts once it was written clearly after.
            (true, read(at - second), Some(false), not_written),
            (true, read(at), Some(false), not_written),
            (true, read(at + second), Some(false), Ok(true)),
            (true, no_time, Some(false), not_written),
            (true, no_file, Some(false), not_written),
            (true, unknown, Some(false), cant_read),
            (false, read(at - second), Some(false), Ok(false)),
            (false, unknown, Some(false), Ok(false)),
            // Said on, likewise.
            (true, read(at - second), Some(true), Ok(true)),
            (true, no_file, Some(true), Ok(true)),
            (true, unknown, Some(true), cant_read),
            (false, read(at - second), Some(true), not_written),
            (false, read(at + second), Some(true), Ok(false)),
            (false, unknown, Some(true), cant_read),
        ] {
            assert_eq!(switch(in_file, file, said.map(|on| (on, at))), is, "{in_file} in {file:?}, said {said:?}");
        }
    }

    /// How Steam Cloud stands with a game, and whether it keeps the game's
    /// saves: by what a plugin says now, else by Steam's files.
    #[test]
    fn how_steam_cloud_stands() {
        let at = Utc::now();
        let second = Duration::from_secs(1);
        let read = |t: SystemTime| Switches::Read(Some(t));
        let (before, after) = (read(SystemTime::from(at) - second), read(SystemTime::from(at) + second));
        // Steam synced it here and is done; both switches on.
        let synced = AppCloud {
            sync_state: Some("synchronized".into()),
            enabled: true,
            global: true,
            switches: before,
            synced_here: Some(true),
            no_account: false,
            room: Ok(false),
        };
        let own_off = AppCloud { enabled: false, ..synced.clone() };
        let all_off = AppCloud { global: false, ..synced.clone() };
        // Nothing shows that Steam Cloud has it; nor could be read.
        let none = AppCloud { sync_state: None, synced_here: Some(false), ..synced.clone() };
        let no_local = AppCloud { synced_here: None, ..none.clone() };
        let room = AppCloud { room: Ok(true), ..none.clone() };
        let no_shared = |f: &AppCloud| AppCloud { switches: Switches::Unknown, ..f.clone() };
        let no_file = |f: &AppCloud| AppCloud { switches: Switches::NoFile, ..f.clone() };
        let no_room = |f: &AppCloud, why| AppCloud { room: Err(why), ..f.clone() };
        // Another Steam, which knows the game but not the account.
        let another = AppCloud { synced_here: None, no_account: true, ..no_file(&room) };
        let says = |available: bool, app_enabled: bool, account_enabled: bool, live: bool| {
            let report = AppReport { available, account_enabled, app_enabled, status: None, launch_options: None, session: String::new(), at };
            Some(Heard { report, live })
        };
        use Cloud::{None as Without, Off, On, Unsure as CantTell};
        use Library::{BackedUp, Managed, NotAdded};
        use Unsure::{CantRead, NoAccount, NoSteam, NotWritten};
        for (what, files, library, heard, cloud, unsure, keeps) in [
            ("on", Some(&synced), BackedUp, None, On, None, true),
            ("off by its own switch", Some(&own_off), BackedUp, None, Off, None, true),
            ("off for every game", Some(&all_off), BackedUp, None, Off, None, true),
            ("has none", Some(&none), BackedUp, None, Without, None, false),
            ("has it, never synced here", Some(&room), NotAdded, None, On, None, true),
            ("the same, off", Some(&AppCloud { enabled: false, ..room.clone() }), NotAdded, None, Off, None, false),
            ("its own switch shows that it has it", Some(&AppCloud { enabled: false, ..none.clone() }), NotAdded, None, Off, None, false),
            ("the account's says nothing of one game", Some(&AppCloud { global: false, ..none.clone() }), NotAdded, None, Without, None, false),
            ("the account's settings can't be read", Some(&no_local), NotAdded, None, CantTell, Some(CantRead), true),
            ("nor that it has it, but it is off", Some(&AppCloud { global: false, ..no_local.clone() }), NotAdded, None, Off, None, true),
            ("the switches can't be read", Some(&no_shared(&synced)), NotAdded, None, CantTell, Some(CantRead), true),
            ("what could be read says off", Some(&no_shared(&own_off)), NotAdded, None, Off, None, true),
            ("there are none: on, unless written down as off", Some(&no_file(&synced)), NotAdded, None, On, None, true),
            ("no Steam", None, NotAdded, None, CantTell, Some(NoSteam), true),
            ("a Steam without the account", Some(&another), BackedUp, None, CantTell, Some(NoAccount), true),
            // What can't be read may show that it has Steam Cloud. One that
            // isn't added yet is backup only then, whatever its switch.
            ("whether it has it can't be read", Some(&no_room(&none, Silent::Unread)), NotAdded, None, CantTell, Some(CantRead), true),
            ("the same, backup only", Some(&no_room(&none, Silent::Unread)), BackedUp, None, CantTell, Some(CantRead), true),
            ("Steam says nothing of that", Some(&no_room(&none, Silent::Unsaid)), BackedUp, None, Without, None, false),
            ("its switch can't be read", Some(&no_shared(&none)), BackedUp, None, CantTell, Some(CantRead), true),
            ("nor matters", Some(&no_shared(&none)), NotAdded, None, Without, None, false),
            // Set to sync: it was off then, or there was none.
            ("on again", Some(&synced), Managed, None, On, None, true),
            ("still off", Some(&own_off), Managed, None, Off, None, true),
            ("still none", Some(&none), Managed, None, Without, None, false),
            ("the file that said off is gone", Some(&no_file(&synced)), Managed, None, CantTell, Some(NotWritten), true),
            ("of one that has none it said nothing", Some(&no_file(&none)), Managed, None, Without, None, false),
            ("set to sync, no Steam", None, Managed, None, CantTell, Some(NoSteam), true),
            ("set to sync, a Steam without the account", Some(&another), Managed, None, CantTell, Some(NoAccount), true),
            ("nothing pointed to it", Some(&no_shared(&no_room(&none, Silent::Unread))), Managed, None, Without, None, false),
            ("but what Steam synced here can't be read", Some(&no_local), Managed, None, CantTell, Some(CantRead), true),
            // Two reasons: that a file can't be read comes first.
            ("nor is there a file for its switch", Some(&no_file(&no_local)), Managed, None, CantTell, Some(CantRead), true),
            // A plugin that still polls: whatever the files say.
            ("on, says Steam", Some(&own_off), Managed, says(true, true, true, true), On, None, true),
            ("off, says Steam", Some(&synced), Managed, says(true, false, true, true), Off, None, true),
            ("off for every game, says Steam", Some(&synced), BackedUp, says(true, true, false, true), Off, None, true),
            ("none, says Steam", Some(&own_off), Managed, says(false, true, true, true), Without, None, false),
            ("on, says Steam that isn't found", None, Managed, says(true, true, true, true), On, None, true),
            ("off, says Steam that isn't found", None, Managed, says(true, false, true, true), Off, None, true),
            // Synced from the start only when Steam's files say the same.
            ("none, says Steam, whose files show it", Some(&synced), NotAdded, says(false, false, false, true), On, None, true),
            ("the same, off", Some(&own_off), NotAdded, says(false, false, false, true), Off, None, true),
            ("the same, never synced here", Some(&room), NotAdded, says(false, false, false, true), On, None, true),
            ("the same, and they can't be read", Some(&no_local), NotAdded, says(false, false, false, true), CantTell, Some(CantRead), true),
            ("none, says Steam, and so do its files", Some(&none), NotAdded, says(false, false, false, true), Without, None, false),
            ("off, says Steam, whose files don't yet", Some(&room), NotAdded, says(true, false, true, true), CantTell, Some(NotWritten), true),
            ("off, and so say its files", Some(&AppCloud { enabled: false, ..room.clone() }), NotAdded, says(true, false, true, true), Off, None, false),
            ("on, says Steam, whose files show none", Some(&none), NotAdded, says(true, true, true, true), On, None, true),
            // One in the library is as Steam says.
            ("none, says Steam, backup only", Some(&synced), BackedUp, says(false, false, false, true), Without, None, false),
            ("none, says Steam, set to sync", Some(&synced), Managed, says(false, false, false, true), Without, None, false),
            // One that is gone: what it said last, until the files are newer.
            ("Steam said off since", Some(&synced), Managed, says(true, false, true, false), CantTell, Some(NotWritten), true),
            ("Steam said off for every game since", Some(&synced), Managed, says(true, true, false, false), CantTell, Some(NotWritten), true),
            ("Steam said on since", Some(&own_off), Managed, says(true, true, true, false), CantTell, Some(NotWritten), true),
            ("Steam said the same", Some(&synced), Managed, says(true, true, true, false), On, None, true),
            ("Steam said that it has it", Some(&none), Managed, says(true, true, true, false), On, None, true),
            ("Steam didn't know it yet", Some(&synced), Managed, says(false, false, false, false), On, None, true),
            ("written since", Some(&AppCloud { switches: after, ..own_off.clone() }), Managed, says(true, true, true, false), Off, None, true),
            ("written since, on", Some(&AppCloud { switches: after, ..synced.clone() }), Managed, says(true, false, true, false), On, None, true),
        ] {
            let k = known(files, library, heard.as_ref());
            assert_eq!((k.cloud, k.unsure, k.keeps()), (cloud, unsure, keeps), "{what}: {k:?}");
        }
    }

    /// What a plugin said is there and can't be read: how the switches are isn't
    /// known then, whatever Steam's files say, and taking the game over waits
    /// for Steam's last sync of it.
    #[test]
    fn while_what_was_said_cant_be_read_no_switch_is_known() {
        let on = AppCloud {
            sync_state: Some("synchronized".into()),
            enabled: true,
            global: true,
            switches: Switches::Read(None),
            synced_here: Some(true),
            no_account: false,
            room: Ok(false),
        };
        let off = AppCloud { enabled: false, global: false, ..on.clone() };
        let none = AppCloud { sync_state: None, synced_here: Some(false), ..on.clone() };
        for (files, unsure, synced) in
            [(Some(&on), Unsure::CantRead, true), (Some(&off), Unsure::CantRead, true), (Some(&none), Unsure::CantRead, false), (None, Unsure::NoSteam, false)]
        {
            let k = known(files, Library::BackedUp, None).unheard();
            assert_eq!((k.cloud, k.unsure, k.unread), (Cloud::Unsure, Some(unsure), true), "{files:?}");
            assert_eq!((k.own, k.account, k.synced), (Err(unsure), Err(unsure), Some(synced)), "{files:?}");
        }
    }

    /// What Steam's files can say of a game, or can't: `at` is when a plugin
    /// said something.
    fn files_there_can_be(at: SystemTime) -> Vec<AppCloud> {
        let second = Duration::from_secs(1);
        let written = [Some(at - second), Some(at), Some(at + second), None].map(Switches::Read);
        let mut out = Vec::new();
        for switches in written.into_iter().chain([Switches::NoFile, Switches::Unknown]) {
            for (enabled, global) in [(true, true), (true, false), (false, true), (false, false)] {
                // Without a file no switch is written down as off.
                if switches == Switches::NoFile && !(enabled && global) {
                    continue;
                }
                // The account's settings: the game's block in them, or only the
                // list of its files in the cloud; nothing of the game; not read
                // whole; not there, with that list or without.
                for (synced_here, no_account, sync_state) in [
                    (Some(true), false, Some("synchronized")),
                    (Some(true), false, Some("changesincloud")),
                    (Some(true), false, None),
                    (Some(false), false, None),
                    (None, false, None),
                    (Some(true), true, None),
                    (None, true, None),
                ] {
                    for room in [Ok(true), Ok(false), Err(Silent::Unsaid), Err(Silent::Unread)] {
                        out.push(AppCloud { sync_state: sync_state.map(str::to_string), enabled, global, switches, synced_here, no_account, room });
                    }
                }
            }
        }
        out
    }

    /// `full`, with some of it not read: its switches file held open or cut,
    /// so that what is off is seen or not, the account's settings likewise,
    /// or whether Steam keeps room for the game.
    fn with_some_unread(full: &AppCloud) -> Vec<AppCloud> {
        let seen = |on: bool| if on { vec![true] } else { vec![true, false] };
        let mut shared = vec![(full.switches, full.enabled, full.global)];
        for enabled in seen(full.enabled) {
            for global in seen(full.global) {
                shared.push((Switches::Unknown, enabled, global));
            }
        }
        let mut out = Vec::new();
        for (switches, enabled, global) in shared {
            for (synced_here, sync_state) in [(full.synced_here, full.sync_state.clone()), (None, None)] {
                for room in [full.room, Err(Silent::Unread)] {
                    out.push(AppCloud { sync_state: sync_state.clone(), enabled, global, switches, synced_here, no_account: full.no_account, room });
                }
            }
        }
        out
    }

    /// Every combination of what the library says of a game, what a plugin
    /// says or said last, and what Steam's files say or can't: each answer has
    /// what it takes, and what can't be read never turns one into another.
    #[test]
    fn whatever_is_known_nothing_is_guessed() {
        let at = Utc::now();
        let mut heard = vec![None];
        for (available, account_enabled, app_enabled) in
            [(true, true, true), (true, true, false), (true, false, true), (true, false, false), (false, true, true), (false, false, false)]
        {
            for live in [true, false] {
                let report = AppReport { available, account_enabled, app_enabled, status: None, launch_options: None, session: String::new(), at };
                heard.push(Some(Heard { report, live }));
            }
        }
        let files: Vec<Option<AppCloud>> = std::iter::once(None).chain(files_there_can_be(at.into()).into_iter().map(Some)).collect();
        let mut seen = std::collections::BTreeSet::new();
        for library in [Library::NotAdded, Library::BackedUp, Library::Managed] {
            for heard in &heard {
                for files in &files {
                    let k = known(files.as_ref(), library, heard.as_ref());
                    for k in [k.clone(), k.unheard()] {
                        seen.insert(format!("{library:?}: {:?}{}", k.cloud, k.unsure.map(|u| format!(" ({u:?})")).unwrap_or_default()));
                        assert_eq!(k.unsure.is_some(), k.cloud == Cloud::Unsure, "{library:?}\n{heard:?}\n{files:?}\n{k:?}");
                        assert_eq!(k.synced.is_none(), !k.keeps(), "{library:?}\n{heard:?}\n{files:?}\n{k:?}");
                    }
                    stands(library, heard.as_ref(), files.as_ref());
                }
            }
        }
        let every = |library: &str| {
            let cant_tell = ["NoSteam", "NoAccount", "CantRead", "NotWritten"].map(|why| format!("{library}: Unsure ({why})"));
            ["None", "Off", "On"].map(|cloud| format!("{library}: {cloud}")).into_iter().chain(cant_tell)
        };
        assert_eq!(seen, ["NotAdded", "BackedUp", "Managed"].into_iter().flat_map(every).collect());
    }

    /// That the answer for a game ([`known`]) has what it takes.
    fn stands(library: Library, heard: Option<&Heard>, files: Option<&AppCloud>) {
        let k = known(files, library, heard);
        let what = || format!("{library:?}\n{heard:?}\n{files:?}\n{k:?}");
        // A plugin that still polls always tells, whatever the files say. Only
        // to sync a game from the start, once it is added, they have to agree.
        if let Some(r) = heard.filter(|h| h.live).map(|h| &h.report) {
            let says = match (r.available, r.on()) {
                (false, _) => Cloud::None,
                (true, true) => Cloud::On,
                (true, false) => Cloud::Off,
            };
            let gone = Heard { report: r.clone(), live: false };
            let without = known(files, library, Some(&gone));
            match library == Library::NotAdded && without.keeps() && says != Cloud::On {
                true => assert!(k.keeps() && (k.cloud == says || k == without), "{}", what()),
                false => assert_eq!(k.cloud, says, "{}", what()),
            }
            return;
        }
        let Some(f) = files else {
            assert_eq!(k.unsure, Some(Unsure::NoSteam), "{}", what());
            return;
        };
        // What Steam said last, and whether its file was written since.
        let last = heard.map(|h| &h.report).filter(|r| r.available);
        let since = last.is_some_and(|r| matches!(f.switches, Switches::Read(Some(t)) if t > SystemTime::from(r.at)));
        let otherwise = last.is_some_and(|r| !since && (r.app_enabled != f.enabled || r.account_enabled != f.global));
        let has_it = f.synced_here == Some(true) || f.room == Ok(true) || !f.enabled || last.is_some();
        let whole = matches!(f.switches, Switches::Read(_));
        match k.cloud {
            // On: it has Steam Cloud and nothing says off. A game set to sync
            // is backup only from then on, so only by what Steam wrote down.
            Cloud::On => {
                assert!(has_it && f.enabled && f.global && !otherwise, "{}", what());
                assert!(whole || (f.switches == Switches::NoFile && !f.no_account && library != Library::Managed), "{}", what());
            }
            // Off: that is written down, and Steam didn't say otherwise since.
            Cloud::Off => {
                let own = !f.enabled && last.is_none_or(|r| since || !r.app_enabled);
                let account = !f.global && last.is_none_or(|r| since || !r.account_enabled);
                assert!(own || account, "{}", what());
            }
            // None: what would show it was read, and nothing does.
            Cloud::None => {
                assert!(!has_it && f.synced_here == Some(false), "{}", what());
                assert!(library == Library::Managed || f.room != Err(Silent::Unread), "{}", what());
                assert!(library != Library::BackedUp || f.switches != Switches::Unknown, "{}", what());
            }
            // It can't be told: something is missing, and that is what is said.
            Cloud::Unsure => {
                let unread = f.synced_here.is_none() || f.switches == Switches::Unknown || f.room == Err(Silent::Unread);
                let gone = f.switches == Switches::NoFile && library == Library::Managed;
                match k.unsure {
                    Some(Unsure::NoAccount) => assert!(f.no_account, "{}", what()),
                    Some(Unsure::CantRead) => assert!(unread && !f.no_account, "{}", what()),
                    Some(Unsure::NotWritten) => assert!((gone || otherwise) && !f.no_account, "{}", what()),
                    other => panic!("{other:?}: {}", what()),
                }
            }
        }
        // Read whole, it is the same answer, or it can't be told: what can't be
        // read isn't taken for another. But a game set to sync that nothing
        // that can be read shows Steam Cloud of goes on syncing.
        if f.switches == Switches::Unknown || f.synced_here.is_none() || f.room == Err(Silent::Unread) {
            return;
        }
        let syncs = |k: &Known| match k.cloud {
            Cloud::On => Some(true),
            Cloud::Off | Cloud::None => Some(false),
            Cloud::Unsure => None,
        };
        for less in with_some_unread(f) {
            let l = known(Some(&less), library, heard);
            let shown = less.synced_here == Some(true) || less.room == Ok(true) || !less.enabled || last.is_some();
            let goes_on = library == Library::Managed && !shown && l.cloud == Cloud::None;
            assert!(syncs(&l).is_none() || syncs(&l) == syncs(&k) || goes_on, "{less:?}\n{l:?}\nread whole: {}", what());
            // Nor is a game added as one to sync because of that.
            assert!(library != Library::NotAdded || l.keeps() || !k.keeps(), "{less:?}\n{l:?}\nread whole: {}", what());
        }
    }

    /// Files that can't be read are read again for a moment: Steam writes
    /// them as a game starts, and the sync before that would only upload.
    /// Nothing else is waited for.
    #[test]
    fn steam_may_just_be_writing_its_files() {
        let on =
            AppCloud { sync_state: None, enabled: true, global: true, switches: Switches::NoFile, synced_here: Some(true), no_account: false, room: Ok(false) };
        let no_switches = AppCloud { switches: Switches::Unknown, ..on.clone() };
        let no_settings = AppCloud { synced_here: None, ..on.clone() };
        for halfway in [no_switches, no_settings] {
            for (readable_at, looks, cloud) in [(1, 1, Cloud::On), (2, 2, Cloud::On), (LOOKS, LOOKS, Cloud::On), (LOOKS + 1, LOOKS, Cloud::Unsure)] {
                let (mut n, mut waits) = (0, 0);
                let found = settled(
                    || {
                        n += 1;
                        known(Some(if n >= readable_at { &on } else { &halfway }), Library::BackedUp, None)
                    },
                    || waits += 1,
                );
                assert_eq!((n, waits, found.cloud), (looks, looks - 1, cloud), "{readable_at}: {halfway:?}");
            }
        }
        let mut n = 0;
        let no_steam = settled(
            || {
                n += 1;
                known(None, Library::BackedUp, None)
            },
            || (),
        );
        assert_eq!((n, no_steam.unsure), (1, Some(Unsure::NoSteam)));
        assert!(LOOK_AGAIN * LOOKS as u32 <= Duration::from_millis(500), "a game's start waits for it");
    }

    /// Of many games only the first is waited for: what can't be read a moment
    /// later won't be for the next one either.
    #[test]
    fn many_games_wait_for_steam_once() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", tmp.path().join("data"));
        let root = tmp.path().join("Steam");
        let settings = root.join("userdata").join("7").join("config").join("localconfig.vdf");
        std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
        std::fs::write(&settings, "\"UserLocalConfigStore\"\n{\n}\n").unwrap();
        let mut look = Look::at(Some(root));
        assert_eq!((look.known("7", 10, Library::NotAdded).cloud, look.patient), (Cloud::None, true));
        look.files.clear();
        std::fs::write(&settings, "\"UserLocalConfigStore\"\n{\n").unwrap();
        assert_eq!((look.known("7", 10, Library::NotAdded).cloud, look.patient), (Cloud::Unsure, false));
        assert_eq!(look.known("7", 20, Library::NotAdded).cloud, Cloud::Unsure);
    }

    #[test]
    fn only_new_games_are_backed_up_by_themselves() {
        let seen: std::collections::BTreeSet<u32> = [10, 20].into_iter().collect();
        assert_eq!(fresh(&[10, 20, 30, 40], &seen, |id| id == 40), vec![30]);
        assert!(fresh(&[10], &seen, |_| false).is_empty());
    }
}
