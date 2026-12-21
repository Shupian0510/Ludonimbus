//! Games installed through Steam itself (docs/archive/plan-v2.md, section 8).
//!
//! Such a game is in the library in one of these states ([`State`]):
//!
//! | state | what Ludonimbus does |
//! |---|---|
//! | Steam's (the default; `auto_sync` off) | nothing |
//! | backup only ([`StoreMode::Backup`]) | Steam Cloud stays on. After the game a version of its saves is stored, and nothing is ever written into them by itself (the rule for [`GameEntry::backup_only`] in [`crate::sync`]) |
//! | managed ([`StoreMode::Managed`]) | the user turned Steam Cloud off for the game, and it syncs like any other: before playing through its launch options `"<runner>" --game <key> -- %command%`, or in the background for a game that can't start through the wrapper ([`poll`]) |
//! | not synced (managed, `auto_sync` off) | nothing, and Steam Cloud is off for it: nobody syncs it. Left by older versions when syncing was turned off without giving the game back to Steam Cloud; the user chooses again. A game Steam Cloud doesn't keep is in it when Ludonimbus is to leave it alone. With Steam Cloud on for it (again), it is Steam's ([`poll`]) |
//!
//! A game Steam Cloud doesn't keep at all (Steam has noted no cloud sync of
//! it on this device, and it has no Steam Cloud or that is off,
//! [`steam::AppCloud::used`]) is managed from the moment it is added: there
//! is nothing to take over from. Should Steam start syncing it later, it
//! goes back to backup only like any other.
//!
//! Without a Steam plugin Ludonimbus never flips a Steam Cloud switch: it
//! takes a game over only once Steam's files show the switch off and
//! Steam's last sync of the game complete ([`take_over`]). With a plugin
//! that can ([`crate::localapi::plugin`]), the user confirms once and Steam
//! itself turns the switch off, and sets the launch options while it runs
//! ([`take_over_through`], [`hand_back_through`]). Either way the game goes
//! back to backup only by itself as soon as the switch reads on again
//! ([`recheck`]: before every sync of a managed game, before each launch,
//! and in the background): as a plugin that still polls says, else as
//! Steam's files say. Not by Steam's files from before Steam itself turned
//! the switch off, nor by ones that can't be read just now: while nothing
//! else says, nothing is written into the saves, and the game stays
//! managed. A game Steam Cloud is off for, for Ludonimbus's sake, has it
//! turned on again when it leaves the library ([`cloud_back`]): through a
//! plugin, else the user is told beforehand.
//! Given back to Steam Cloud through a plugin, it is that only once the
//! switch reads on ([`hand_back_through`]).
//!
//! Steam's own cloud folder is `{steamuser}` in save paths
//! ([`crate::spec::steam_user_dir`]): each device finds it in its own Steam
//! folder.

use crate::config::{self, AppConfig, GameEntry, StoreLink, StoreMode};
use crate::games::{self, FoundChoice};
use crate::localapi::plugin::{self, AppReport, Caps};
use crate::snapshot::{self, Trigger};
use crate::steam::{self, AppCloud, InstalledApp, WrapperHealth};
use crate::sync::{self, Ctx, Outcome, Resolution, Status};
use crate::{catchup, discover, logger, ludusavi, paths, played, state};
use anyhow::{anyhow, bail, Result};
use chrono::{DateTime, Utc};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use ts_rs::TS;

fn log(msg: impl AsRef<str>) {
    logger::log("steamcloud", msg);
}

/// Which state a game installed through Steam is in (the table above).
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
    /// Managed, but Ludonimbus doesn't sync it (`auto_sync` off): nobody
    /// does. Steam Cloud keeps it only once the user gives it back.
    Unsynced,
}

pub fn state(game: &GameEntry) -> State {
    match &game.store {
        Some(s) if s.mode == StoreMode::Managed && game.auto_sync => State::Managed,
        Some(s) if s.mode == StoreMode::Managed => State::Unsynced,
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

/// Steam Cloud and the game as Steam itself says, through a plugin that
/// still polls (`report`); else as Steam's files say. How Steam's last sync
/// went, and whether it ever synced the game on this device, is always the
/// files'. Whether Steam Cloud keeps the game means the same either way
/// ([`AppCloud::used`]): it does while its switches are on, or once Steam
/// synced it here; not a game that only has it ([`AppCloud::has_cloud`]).
fn steam_says(root: Option<&Path>, link: &StoreLink, report: Option<&AppReport>) -> AppCloud {
    let files = root.map(|r| steam::app_cloud(r, &link.account, link.appid)).unwrap_or_default();
    match report {
        Some(r) => AppCloud {
            sync_state: files.sync_state,
            used: r.available && (r.on() || files.synced_here != Some(false)),
            has_cloud: r.available,
            enabled: r.app_enabled,
            global: r.account_enabled,
            switches: files.switches,
            synced_here: files.synced_here,
            used_assumed: false,
        },
        None => files,
    }
}

/// Whether Steam's files, as they were read (`switches`), can't tell how
/// the switch of a game is now. Asked only of a game Ludonimbus syncs
/// ([`recheck`]) or gives Steam Cloud back to ([`gives_cloud_back`]). They
/// couldn't be read or understood just now ([`steam::Switches::Unknown`]:
/// Steam may hold the file open as it writes it): what they say isn't
/// known, whatever the game's entry notes (a game an older version took
/// over notes nothing). Or Steam Cloud is off for Ludonimbus's sake
/// ([`StoreLink::cloud_turned_off`]) and they haven't been written since
/// Steam itself said that the switch is off
/// ([`StoreLink::cloud_turned_off_at`]), or aren't there: Steam writes them
/// when it closes, so what they say of the switch is from before. Only
/// files written clearly after that time count (the same moment doesn't: a
/// file system's clock lags behind by up to a tick). Without that time,
/// files that were read count: Steam's files said that it was off.
fn files_cant_tell(link: &StoreLink, switches: steam::Switches) -> bool {
    switches == steam::Switches::Unknown || (link.cloud_turned_off && nothing_since(link, switches))
}

/// Steam itself said that the game's switch is off
/// ([`StoreLink::cloud_turned_off_at`]), and its files, read as `switches`,
/// say nothing since: they are from before, aren't there, or can't be read
/// just now.
fn nothing_since(link: &StoreLink, switches: steam::Switches) -> bool {
    link.cloud_turned_off_at.is_some_and(|at| match switches {
        steam::Switches::Unknown | steam::Switches::NoFile => true,
        steam::Switches::Read(written) => written.is_none_or(|t| DateTime::<Utc>::from(t) <= at),
    })
}

/// Steam Cloud reads on for a game Ludonimbus syncs or gives Steam Cloud
/// back to only by Steam's files that can't tell ([`files_cant_tell`]), and
/// no plugin that still polls says how it is (`report`): it may be off
/// still, or the user turned it on. Or only because Steam's settings
/// couldn't be read ([`steam::AppCloud::used_assumed`]): nothing says that
/// Steam Cloud keeps the game at all.
fn cant_tell(link: &StoreLink, report: Option<&AppReport>, cloud: &AppCloud) -> bool {
    report.is_none() && cloud.on() && (cloud.used_assumed || files_cant_tell(link, cloud.switches))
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
    /// What the window shows of it, as [`StoreStatus::shown`] says.
    pub shown: Shown,
    /// How Steam's last cloud sync of it went (`synchronized`, …).
    pub sync_state: Option<String>,
    /// Its own Steam Cloud switch.
    pub cloud_enabled: bool,
    /// Steam Cloud keeps it ([`AppCloud::used`]).
    pub cloud_used: bool,
    /// Ludonimbus lets go of it only by giving it back to Steam Cloud first
    /// ([`gives_cloud_back`]), as [`StoreStatus::gives_cloud_back`] says.
    pub gives_cloud_back: bool,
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
    let fresh = plugin::Fresh::load();
    let mut out: Vec<StoreApp> = games_in(&root)
        .into_iter()
        .map(|a| {
            let entry = entry_of(cfg, &account, a.appid);
            let link = StoreLink { account: account.clone(), appid: a.appid, ..StoreLink::default() };
            let report = fresh.get(&account, a.appid);
            let cloud = steam_says(Some(&root), &link, report.as_ref());
            let due = entry.and_then(|g| g.store.as_ref()).map_or(Some(false), |l| due_by(l, || cloud.synced_here));
            StoreApp {
                appid: a.appid,
                name: a.name,
                key: entry.map(|g| g.key.clone()),
                state: entry.map_or(State::Steam, state),
                shown: shown(entry, due, report.as_ref(), &cloud),
                sync_state: cloud.sync_state,
                cloud_enabled: cloud.enabled,
                cloud_used: cloud.used,
                gives_cloud_back: due != Some(false),
                auto_sync: entry.is_some_and(|g| g.auto_sync),
                icon: None,
            }
        })
        .collect();
    out.sort_by_key(|a| a.name.to_lowercase());
    out
}

/// Which choice of the window's control a game Steam installed is set to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "SteamCloudUse")]
pub enum Use {
    /// 「不备份」 (without Steam Cloud's choices: 「不管」): Ludonimbus does
    /// nothing with it, or it isn't in the library.
    None,
    /// 「备份」.
    Backup,
    /// 「同步」.
    Sync,
    /// None of them: Ludonimbus took it over and doesn't sync it now, and
    /// Steam Cloud is off ([`State::Unsynced`]). Nobody syncs it until the
    /// user chooses.
    Unsynced,
}

/// Steam Cloud of a game Steam installed, as the window marks it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "SteamCloudMark")]
pub enum Mark {
    /// It has none.
    None,
    /// It has, and a switch is off (the game's or the account's), or it may
    /// be off for Ludonimbus's sake ([`StoreStatus::cloud_off_for_ludonimbus`]),
    /// or was when the game was given back without a plugin, and Steam's
    /// files say nothing since ([`StoreLink::cloud_turned_off_at`]). Of a
    /// game Ludonimbus keeps, also while it can't be told
    /// ([`Recheck::CantTell`]).
    Off,
    /// It is on: a game Ludonimbus keeps goes back to backup only at its
    /// next sync ([`Recheck::On`]).
    On,
}

/// What the window shows of a game Steam installed. The one place this is
/// worked out ([`shown`]): the game's page ([`StoreStatus`]) and the lists
/// of Steam's games ([`StoreApp`]) show the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "SteamCloudShown")]
pub struct Shown {
    pub now: Use,
    /// Steam Cloud's choices are offered (「不备份」「备份」「同步」), else
    /// 「不管」 and 「同步」. They are for a game that is Steam Cloud's in
    /// Ludonimbus (backup only, whatever its switches say now: 「同步」 takes
    /// it over), for one Ludonimbus lets go of only by giving it back
    /// ([`StoreStatus::gives_cloud_back`]), and for one whose Steam Cloud is
    /// on. Not in the library yet: when adding it makes it backup only.
    pub cloud_choices: bool,
    pub cloud: Mark,
}

/// [`Shown`] of a game Steam installed with the library entry `entry`
/// (`None`: not added yet), from what is known of it: `due`
/// ([`cloud_back_due`]), and Steam Cloud as Steam says (`report`, `cloud`:
/// [`steam_says`]). By its state in Ludonimbus first: a switch the user
/// turned, or one Steam's files say nothing more about, changes how Steam
/// Cloud is marked, never which of the two keeps the game. A game Ludonimbus
/// keeps is marked as its next sync will find it ([`recheck`]): files that
/// can't tell don't have it called on, with nothing coming of it.
fn shown(entry: Option<&GameEntry>, due: Option<bool>, report: Option<&AppReport>, cloud: &AppCloud) -> Shown {
    let link = entry.and_then(|g| g.store.as_ref());
    let unsure = |l: &StoreLink| l.mode == StoreMode::Managed && cant_tell(l, report, cloud);
    let still_off = report.is_none() && link.is_some_and(|l| nothing_since(l, cloud.switches));
    let mark = if link.is_some_and(|l| may_be_off(l, due, report, cloud) || unsure(l)) {
        Mark::Off
    } else if !cloud.has_cloud {
        Mark::None
    } else if cloud.enabled && cloud.global && !still_off {
        Mark::On
    } else {
        Mark::Off
    };
    let cloud_choices = match link {
        None => cloud.used,
        Some(l) => l.mode == StoreMode::Backup || due != Some(false) || mark == Mark::On,
    };
    let now = match entry.map_or(State::Steam, state) {
        State::Steam => Use::None,
        State::Backup => Use::Backup,
        State::Managed => Use::Sync,
        // Steam Cloud on again: it keeps the game, and Ludonimbus does
        // nothing with it.
        State::Unsynced if cloud_choices && mark != Mark::On => Use::Unsynced,
        State::Unsynced => Use::None,
    };
    Shown { now, cloud_choices, cloud: mark }
}

/// How a game Steam installed stands with Steam and Ludonimbus.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "SteamCloudStatus")]
pub struct StoreStatus {
    pub mode: State,
    /// What the window shows of it: its choices, the one it is set to, and
    /// how Steam Cloud stands.
    pub shown: Shown,
    pub sync_state: Option<String>,
    /// Steam's last cloud sync of the game left nothing behind.
    pub synchronized: bool,
    pub cloud_enabled: bool,
    /// Steam Cloud keeps its saves ([`AppCloud::used`]), as Steam says (a
    /// plugin that still polls, else Steam's files): taking it over waits
    /// for Steam's last sync of it ([`take_over`]). Not whether it has Steam
    /// Cloud at all ([`Shown::cloud`]), nor whether it is given back to it
    /// ([`StoreStatus::gives_cloud_back`]).
    pub cloud_used: bool,
    /// Steam Cloud is off for the game for Ludonimbus's sake, or may be
    /// ([`gives_cloud_back`]): Ludonimbus lets go of it only by giving it
    /// back to Steam Cloud first. It doesn't stop syncing it otherwise
    /// ([`may_stop_syncing`], the same rule). Not a game Steam Cloud didn't
    /// keep that was synced from the start: that one stops syncing as it is.
    pub gives_cloud_back: bool,
    /// The account's Steam Cloud switch.
    pub global_enabled: bool,
    pub steam_running: bool,
    /// Whether its launch options still go through the wrapper; `None` when
    /// they aren't meant to.
    pub wrapper: Option<WrapperHealth>,
    /// A Steam plugin connected to this program can change Steam's settings
    /// of the game: what it can do. `None` without one (or an older plugin).
    pub plugin: Option<Caps>,
    /// Steam Cloud is off for the game for Ludonimbus's sake, or may be
    /// ([`gives_cloud_back`]), and its switch reads off now, or only
    /// Steam's files that can't tell say it is on (from before that, or not
    /// readable; no plugin says how it is: it may be off still): it goes on
    /// again when the game leaves the library, if a plugin can turn it and
    /// it is known to be off for Ludonimbus's sake ([`cloud_back`]). A game
    /// backup only like this is a hand-over that went no further.
    pub cloud_off_for_ludonimbus: bool,
    /// Of those ([`StoreStatus::cloud_off_for_ludonimbus`]): whether it is
    /// off for Ludonimbus's sake can't be told just now
    /// ([`cloud_back_due`]), a game it syncs with no note whose Steam
    /// settings that would say can't be read (Steam may be writing them).
    /// That is looked at again as the game leaves the library
    /// ([`cloud_back`]): Steam's settings may be read by then. Still not, it
    /// isn't turned on, as the user may have turned it off: they are asked
    /// to look ([`CloudBack::Unsure`]).
    pub cloud_back_unsure: bool,
}

pub fn status(cfg: &AppConfig, game: &GameEntry) -> Result<StoreStatus> {
    let link = store_link(game)?;
    let root = steam::root(cfg);
    let report = plugin::fresh(&link.account, link.appid);
    let cloud = steam_says(root.as_deref(), link, report.as_ref());
    let wrapper = link.wrapper.then(|| {
        let options = options_now(root.as_deref(), link, report.as_ref());
        steam::wrapper_health(options.as_deref(), &game.key, &paths::runner_exe())
    });
    let due = due_by(link, || root.as_ref().map_or(Some(false), |_| cloud.synced_here));
    let off = may_be_off(link, due, report.as_ref(), &cloud);
    Ok(StoreStatus {
        mode: state(game),
        shown: shown(Some(game), due, report.as_ref(), &cloud),
        synchronized: report.as_ref().and_then(AppReport::synced).unwrap_or_else(|| cloud.synchronized()),
        cloud_off_for_ludonimbus: off,
        cloud_back_unsure: off && due.is_none(),
        sync_state: cloud.sync_state,
        cloud_enabled: cloud.enabled,
        cloud_used: cloud.used,
        gives_cloud_back: due != Some(false),
        global_enabled: cloud.global,
        steam_running: steam::is_running(),
        wrapper,
        plugin: plugin::connected(&link.account),
    })
}

/// Whether Steam Cloud is off for the game for Ludonimbus's sake, and is to
/// go on again when Ludonimbus lets go of it ([`cloud_back`]): noted when it
/// was taken over or a hand-over turned the switch off
/// ([`StoreLink::cloud_turned_off`]). A managed game an older version took
/// over has no note: that Steam synced it with Steam Cloud on this device
/// counts for that ([`steam::AppCloud::synced_here`]). Not a game managed
/// from the start because Steam never synced it here, though the user may
/// have turned its switch off. `None` when that can't be told: a managed
/// game with no note whose Steam files that would say can't be read just
/// now (Steam may be writing them). Not guessed then: turning Steam Cloud
/// on against the user's own switch could have Steam put older saves from
/// its cloud in place of the ones here.
fn cloud_back_due(cfg: &AppConfig, link: &StoreLink) -> Option<bool> {
    due_by(link, || steam::root(cfg).map_or(Some(false), |r| steam::app_cloud(&r, &link.account, link.appid).synced_here))
}

/// [`cloud_back_due`] with what Steam's files say of the game's syncs here
/// ([`steam::AppCloud::synced_here`]), read only when the note doesn't
/// tell.
fn due_by(link: &StoreLink, synced_here: impl FnOnce() -> Option<bool>) -> Option<bool> {
    if link.cloud_turned_off {
        return Some(true);
    }
    if link.mode != StoreMode::Managed {
        return Some(false);
    }
    synced_here()
}

/// Steam Cloud is, or may be, off for the game for Ludonimbus's sake
/// ([`cloud_back_due`]): Ludonimbus doesn't just stop syncing it
/// ([`may_stop_syncing`]), and the window gives it back first
/// ([`StoreStatus::gives_cloud_back`], [`StoreApp::gives_cloud_back`]).
pub fn gives_cloud_back(cfg: &AppConfig, game: &GameEntry) -> bool {
    game.store.as_ref().is_some_and(|link| cloud_back_due(cfg, link) != Some(false))
}

/// Whether Steam Cloud of a game is off for Ludonimbus's sake, or may be
/// (`due`, [`cloud_back_due`]), and reads off now, or may be off: as a
/// plugin that still polls says (`report`; it also says whether the game
/// has Steam Cloud at all), else as Steam's files say, or they can't tell
/// ([`cant_tell`]). A switch that reads off in Steam's files counts
/// whatever else they show: Steam Cloud kept a game that is off for
/// Ludonimbus's sake (it was backup only when that was noted,
/// [`mode_for`]), though the files needn't show it (written halfway, or
/// without what Steam noted of its syncs). Files that can't tell can't
/// tell of the account's switch either (once the user turns that on, the
/// game's is still off). For a game whose sake can't be told (`None`), the
/// settings that would show its use weren't read whole: a switch that
/// can't be read may be off then too, whatever shows Steam Cloud's use.
fn may_be_off(link: &StoreLink, due: Option<bool>, report: Option<&AppReport>, cloud: &AppCloud) -> bool {
    match (due, report) {
        (Some(false), _) => false,
        (_, Some(_)) => cloud.has_cloud && !cloud.enabled,
        (Some(true), None) => !cloud.enabled || files_cant_tell(link, cloud.switches),
        (None, None) => !cloud.enabled || files_cant_tell(link, cloud.switches) || cant_tell(link, None, cloud),
    }
}

/// Whether Ludonimbus may stop syncing a game by turning its `auto_sync`
/// off. Not a game it syncs whose Steam Cloud is off for its sake, or may
/// be ([`gives_cloud_back`]): nobody would sync it (#327). That one is
/// given back to Steam Cloud first ([`hand_back`]), as the window does; a
/// game without Steam Cloud may be left alone. When whose sake it is off
/// for can't be told just now ([`cloud_back_due`]), the refusal says so,
/// not that it is for Ludonimbus's.
pub fn may_stop_syncing(cfg: &AppConfig, game: &GameEntry) -> Result<()> {
    if state(game) != State::Managed {
        return Ok(());
    }
    match game.store.as_ref().map(|link| cloud_back_due(cfg, link)) {
        Some(Some(true)) => bail!(crate::tr!(
            "「{}」的 Steam 云存档是为 Ludonimbus 关掉的：先把它交还给 Steam 云（选「备份」或「不备份」），不然没有谁同步它",
            "Steam Cloud is off for \"{}\" for Ludonimbus's sake: give it back to Steam Cloud first (Back up or Don't back up), or nothing syncs it",
            game.name
        )),
        Some(None) => bail!(crate::tr!(
            "「{}」的 Steam 云存档可能是为 Ludonimbus 关掉的，Steam 的设置文件这会儿读不出来，暂时无法确认：先把它交还给 Steam 云（选「备份」或「不备份」），不然可能没有谁同步它",
            "Steam Cloud may be off for \"{}\" for Ludonimbus's sake, which can't be told just now (Steam's settings files can't be read): give it back to Steam Cloud first (Back up or Don't back up), or nothing may sync it",
            game.name
        )),
        _ => Ok(()),
    }
}

/// What became of Steam Cloud for a game Steam installed as Ludonimbus let
/// go of it ([`cloud_back`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "SteamCloudBack")]
pub enum CloudBack {
    /// Nothing to turn: the game's switch is on, the game has no Steam
    /// Cloud, or it isn't off for Ludonimbus's sake.
    AsItWas,
    /// Steam turned it on again. Should Steam ask which saves to keep, the
    /// ones on this device are the newest.
    On,
    /// Still off, or not known to be on: no Steam plugin to turn it on (and
    /// Steam's files say it is off, or can't tell: from before it was turned
    /// off, or not readable), or Steam didn't. The user looks in Steam and
    /// turns it on, or nothing keeps the saves.
    Off,
    /// Off, or not known to be on, and whether it is off for Ludonimbus's
    /// sake can't be told just now ([`cloud_back_due`]): nothing is turned,
    /// the user may have turned it off. The user looks in Steam, and turns
    /// it on if it was turned off for Ludonimbus.
    Unsure,
}

/// Steam Cloud on again for a game that leaves the library while it is off
/// for Ludonimbus's sake ([`cloud_back_due`]): through the Steam plugin of
/// its account (`hands`), which reads the switch first (it is a toggle).
/// Only the game's own switch, as a hand-back turns it. Without a plugin
/// nothing is turned: the window said so before ([`StoreStatus`]). Nor when
/// it can't be told whether it is off for Ludonimbus's sake: the plugin
/// only reads the switch then ([`CloudBack::Unsure`]).
pub fn cloud_back(cfg: &AppConfig, game: &GameEntry, hands: HandsFor) -> CloudBack {
    let Some(link) = game.store.as_ref() else { return CloudBack::AsItWas };
    let due = cloud_back_due(cfg, link);
    if due == Some(false) {
        return CloudBack::AsItWas;
    }
    let hands = hands(&link.account);
    let files = || steam::root(cfg).map(|r| steam::app_cloud(&r, &link.account, link.appid)).unwrap_or_default();
    if due.is_none() {
        let off = match hands.as_ref().map(|h| h.read(&link.account, link.appid)) {
            Some(Ok(r)) => r.available && !r.app_enabled,
            _ => may_be_off(link, None, None, &files()),
        };
        if !off {
            return CloudBack::AsItWas;
        }
        log(format!("{}: Steam Cloud is off, or may be, and whether for Ludonimbus's sake can't be told (Steam's files can't be read just now): not turned on as the game leaves the library; the user is asked to look", game.key));
        return CloudBack::Unsure;
    }
    let Some(hands) = hands else {
        return if may_be_off(link, due, None, &files()) { CloudBack::Off } else { CloudBack::AsItWas };
    };
    match hands.read(&link.account, link.appid) {
        Ok(r) if !r.available || r.app_enabled => return CloudBack::AsItWas,
        Ok(_) => {}
        Err(e) => {
            log(format!("{}: Steam Cloud can't be turned on again: {e:#}", game.key));
            return CloudBack::Off;
        }
    }
    if cloud_on_again(hands.as_ref(), &game.key, link) {
        log(format!("{}: Steam turned Steam Cloud on again for the game, as it leaves the library", game.key));
        CloudBack::On
    } else {
        CloudBack::Off
    }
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
    insert(&root, account, &app, title, choice, mode_for(&root, account, appid, kept_by_steam), &known, key)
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

/// The state a game Steam installed is added in: Steam Cloud keeps its
/// saves unless Steam has noted no cloud sync of it and won't do one
/// ([`AppCloud::used`]), and nothing else says so. Then there is nothing to
/// take over from, and it syncs like any game that isn't Steam's. What the
/// window offers before it is added goes by the same ([`shown`]).
fn mode_for(root: &std::path::Path, account: &str, appid: u32, kept_by_steam: bool) -> StoreMode {
    if kept_by_steam || steam_keeps(root, account, appid) {
        StoreMode::Backup
    } else {
        StoreMode::Managed
    }
}

/// Steam Cloud keeps the saves of the game `appid` on this device, as Steam
/// says ([`steam_says`]: a plugin that still polls, else Steam's files).
fn steam_keeps(root: &Path, account: &str, appid: u32) -> bool {
    let link = StoreLink { account: account.to_string(), appid, ..StoreLink::default() };
    steam_says(Some(root), &link, plugin::fresh(account, appid).as_ref()).used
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
    let done = appids
        .iter()
        .map(|&appid| {
            let result = match all.iter().find(|a| a.appid == appid) {
                Some(app) => insert(&root, &account, app, titles.remove(&appid), FoundChoice::default(), mode_for(&root, &account, appid, false), &known, None),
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
/// go through it now; `original` are the user's own. Taken over from Steam
/// Cloud (backup only until now), Steam Cloud is off for Ludonimbus's sake
/// from now on ([`StoreLink::cloud_turned_off`]); `seen_off`: Steam itself
/// (a plugin) said so up to now, and Steam's files may not yet.
fn set_managed(then: &GameEntry, wrapper: bool, original: &Option<String>, seen_off: bool) -> Result<GameEntry> {
    let from_steam_cloud = then.store.as_ref().is_some_and(|s| s.mode == StoreMode::Backup);
    config::update(|cfg| {
        let Some(g) = cfg.game_mut(&then.key).filter(|g| still_wanted(then, g)) else { return Err(ChangedMeanwhile::of(then)) };
        if let Some(s) = g.store.as_mut() {
            s.mode = StoreMode::Managed;
            s.wants_sync = false;
            s.cloud_turned_off |= from_steam_cloud;
            if seen_off && s.cloud_turned_off {
                s.cloud_turned_off_at = Some(Utc::now());
            }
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
/// 3. Steam Cloud is off for the game, by its own switch or the account's
///    (`STEAM_CLOUD_ON:`). Ludonimbus never flips it.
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
    let cloud = steam::app_cloud(&root, &link.account, link.appid);
    if cloud.used && !cloud.synchronized() {
        bail!(crate::tr!(
            "STEAM_NOT_SYNCED: Steam 上次没有和云端同步完「{}」。请打开 Steam 等它同步完成（必要时启动一次游戏再退出），然后再接管",
            "STEAM_NOT_SYNCED: Steam didn't finish syncing \"{}\" with Steam Cloud last time. Start Steam and let it finish (start the game once and quit if needed), then take it over",
            game.name
        ));
    }
    if cloud.on() {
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
    let entry = match set_managed(&game, wrapper, &original, false) {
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
    match &on {
        Ok(()) => note_cloud_off(key, false),
        Err(e) => log(format!("{key}: Steam Cloud couldn't be turned on again: {e:#}")),
    }
    on.is_ok()
}

/// Note whether Steam Cloud is off for the game for Ludonimbus's sake
/// ([`StoreLink::cloud_turned_off`]), off as Steam itself says now; only
/// that, whatever else changed meanwhile. Turning it on again goes on when
/// that can't be noted (the note stays, and it is read with the switch).
fn note_cloud_off(key: &str, off: bool) {
    let noted = games::update_game(key, |g| {
        if let Some(s) = g.store.as_mut() {
            s.cloud_turned_off = off;
            s.cloud_turned_off_at = off.then(Utc::now);
        }
        Ok(())
    });
    if let Err(e) = noted {
        log(format!("{key}: whether Ludonimbus has Steam Cloud off couldn't be noted: {e:#}"));
    }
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
///    else its files). Not waited for when Steam Cloud is off for the game
///    and never synced it here, as in [`take_over`]: with the switch off,
///    Steam never would.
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
    let cloud = steam_says(root.as_deref(), &link, Some(&now));
    if now.available && !now.synced().unwrap_or_else(|| !cloud.used || cloud.synchronized()) {
        bail!(crate::tr!(
            "STEAM_NOT_SYNCED: Steam 还没有和云端同步完「{}」。等 Steam 同步完成（必要时启动一次游戏再退出），然后再接管",
            "STEAM_NOT_SYNCED: Steam hasn't finished syncing \"{}\" with Steam Cloud. Let it finish (start the game once and quit if needed), then take it over",
            game.name
        ));
    }
    // Off already (the game's switch, or the account's): nothing to turn.
    // Noted first: should the hand-over go no further, Steam Cloud is known
    // to be off for it ([`cloud_back`]). Taken back when the switch reads on
    // after all: Steam didn't take it, or the plugin failed before Steam
    // did. Should the user turn it off themselves later, that is theirs.
    // When it can't be read once the plugin failed, the note stays: Steam
    // may have turned it off. Noted again once it reads off: Steam's files
    // older than that are from before ([`files_cant_tell`]).
    let turn_off = || -> Result<bool> {
        if !now.on() {
            return Ok(false);
        }
        games::update_game(key, |g| {
            if let Some(s) = g.store.as_mut() {
                s.cloud_turned_off = true;
                s.cloud_turned_off_at = Some(Utc::now());
            }
            Ok(())
        })?;
        let still_on = |r: &AppReport| r.available && r.app_enabled;
        let after = match hands.set_cloud(&link.account, link.appid, false) {
            Ok(after) => after,
            Err(e) => {
                if hands.read(&link.account, link.appid).is_ok_and(|r| still_on(&r)) {
                    note_cloud_off(key, false);
                }
                return Err(e);
            }
        };
        if still_on(&after) {
            note_cloud_off(key, false);
            return Err(not_changed("Steam Cloud"));
        }
        log(format!("{key}: Steam turned Steam Cloud off for the game"));
        note_cloud_off(key, true);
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
    let entry = match set_managed(&game, wrapper, &original, true) {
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

/// The codes in front of the errors about Steam that a window acts on
/// (`STEAM_RUNNING: …`). The desktop app sends the one an error carries
/// along with its words ([`Code::of`]), so that no window has to look for it
/// in them: they may name a game or a folder called like a code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[ts(rename = "ErrorCode")]
pub enum Code {
    /// Steam has to be closed first: asked once, then done again with
    /// Ludonimbus closing and reopening Steam.
    SteamRunning,
    /// The game's Steam Cloud switch is on.
    SteamCloudOn,
    /// Steam hasn't finished its last sync of the game.
    SteamNotSynced,
}

impl Code {
    const ALL: [Code; 3] = [Code::SteamRunning, Code::SteamCloudOn, Code::SteamNotSynced];

    pub fn as_str(self) -> &'static str {
        match self {
            Code::SteamRunning => "STEAM_RUNNING",
            Code::SteamCloudOn => "STEAM_CLOUD_ON",
            Code::SteamNotSynced => "STEAM_NOT_SYNCED",
        }
    }

    /// The code `e` carries, read as [`has_code`] reads it. With more than
    /// one, closing Steam goes first: what is still wrong once it is closed
    /// is said then.
    pub fn of(e: &anyhow::Error) -> Option<Code> {
        Self::ALL.into_iter().find(|c| has_code(e, c.as_str()))
    }
}

/// An error in words, without the code in front of it (`STEAM_RUNNING: …`).
pub fn plain(e: &anyhow::Error) -> String {
    let text = format!("{e:#}");
    match text.split_once(": ") {
        Some((code, rest)) if !code.is_empty() && code.chars().all(|c| c.is_ascii_uppercase() || c == '_') => rest.to_string(),
        _ => text,
    }
}

/// Steam Cloud keeps the game's saves on this device, as far as Steam says:
/// what a game that isn't in the library is added as ([`add`]).
pub fn kept_by_steam(cfg: &AppConfig, account: &str, appid: u32) -> bool {
    steam::root(cfg).is_none_or(|root| steam_keeps(&root, account, appid))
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
    give_back(ctx, key, false)
}

/// [`hand_back`]; `cloud_on`: Steam itself says that Steam Cloud is on for
/// the game ([`hand_back_through`]).
fn give_back(ctx: &Ctx, key: &str, cloud_on: bool) -> Result<GameEntry> {
    let game = ctx.game(key)?;
    store_link(&game)?;
    if let Some(reason) = busy(&game) {
        bail!(reason);
    }
    give_back_options(&ctx.cfg, &game)?;
    let entry = note_given_back(key, cloud_on)?;
    log(format!("{key}: handed back to Steam Cloud"));
    Ok(entry)
}

/// The entry of a game given back to Steam Cloud: backup only, launch
/// options its own, Steam Cloud not off for Ludonimbus's sake. Unless Steam
/// Cloud is on (`cloud_on`), when Steam last said that it is off stays:
/// Steam's files from before don't know.
fn note_given_back(key: &str, cloud_on: bool) -> Result<GameEntry> {
    games::update_game(key, |g| {
        if let Some(s) = g.store.as_mut() {
            s.mode = StoreMode::Backup;
            s.wants_sync = false;
            s.wrapper = false;
            s.original_options = None;
            s.cloud_turned_off = false;
            if cloud_on {
                s.cloud_not_off();
            }
        }
        Ok(())
    })
}

/// [`hand_back`] with Steam's own hands, once the user confirmed it: Steam
/// turns Steam Cloud on for the game again first, then the launch options go
/// back to what they were before the wrapper: through Steam while it runs,
/// or in Steam's file with Steam closed when the plugin can't set them
/// (`STEAM_RUNNING:` while it runs). Backup only again. When Steam Cloud
/// isn't seen on after the first step ([`cloud_on_for_hand_back`]), this
/// fails with nothing changed: the game, its launch options and the note
/// that Steam Cloud is off for Ludonimbus stay as they were. Otherwise a
/// game whose syncing the user stops (the window's next step) would be
/// synced by nobody.
pub fn hand_back_through(ctx: &Ctx, key: &str, hands: &dyn SteamHands) -> Result<GameEntry> {
    let game = ctx.game(key)?;
    let link = store_link(&game)?.clone();
    if let Some(reason) = busy(&game) {
        bail!(reason);
    }
    cloud_on_for_hand_back(hands, &game, &link)?;
    if !link.wrapper || !hands.sets_launch_options() {
        return give_back(ctx, key, true);
    }
    let now = hands.read(&link.account, link.appid)?;
    let current = options_now(steam::root(&ctx.cfg).as_deref(), &link, Some(&now));
    if let Some(w) = current.as_deref().and_then(steam::parse_wrapped).filter(|w| w.key == game.key) {
        let before = link.original_options.clone().or_else(|| Some(w.original).filter(|o| !o.is_empty()));
        set_options_through(hands, &link, before.as_deref().unwrap_or_default())?;
        log(format!("{key}: launch options given back through Steam"));
    }
    let entry = note_given_back(key, true)?;
    log(format!("{key}: handed back to Steam Cloud through Steam"));
    Ok(entry)
}

/// Steam Cloud on again through Steam's hands, for a game given back to it
/// ([`hand_back_through`]): it reads on after (or the game has no Steam
/// Cloud). When the plugin fails, the switch is read once more: Steam may
/// have turned it on all the same, and only the answer was lost. Fails when
/// it isn't seen on, and says where the user turns it on.
fn cloud_on_for_hand_back(hands: &dyn SteamHands, game: &GameEntry, link: &StoreLink) -> Result<()> {
    let on = |r: &AppReport| r.app_enabled || !r.available;
    let why = match hands.set_cloud(&link.account, link.appid, true) {
        Ok(r) if on(&r) => {
            log(format!("{}: Steam turned Steam Cloud on for the game again", game.key));
            return Ok(());
        }
        Ok(_) => None,
        Err(e) => match hands.read(&link.account, link.appid) {
            Ok(r) if on(&r) => {
                log(format!("{}: the Steam plugin failed, but Steam Cloud reads on: {e:#}", game.key));
                return Ok(());
            }
            _ => Some(e),
        },
    };
    let why_text = why.as_ref().map(|e| format!(": {e:#}")).unwrap_or_default();
    log(format!("{}: Steam Cloud isn't on again, nothing changed{why_text}", game.key));
    let not_on = crate::tr!(
        "Steam 没有打开「{}」的 Steam 云存档，所以什么都没改。请在 Steam 里右键这个游戏 → 属性 → 通用，打开「在 Steam 云中保留游戏存档」，然后再试一次",
        "Steam didn't turn Steam Cloud on for \"{}\", so nothing was changed. In Steam, right-click the game → Properties → General and turn on \"Keep game saves in the Steam Cloud\", then try again",
        game.name
    );
    Err(match why {
        Some(e) => e.context(not_on),
        None => anyhow!(not_on),
    })
}

/// What [`recheck`] found of a game Ludonimbus manages.
#[derive(Debug)]
pub enum Recheck {
    /// Steam Cloud is still off (or the game isn't managed): as it was.
    Off,
    /// Steam Cloud reads on again: the game is backup only from now on, as
    /// this entry says.
    On(GameEntry),
    /// Only Steam's files say Steam Cloud is on, and they can't tell: from
    /// before Steam turned it off for Ludonimbus, or not readable just now
    /// ([`files_cant_tell`]); no plugin says how it is now. Nothing is
    /// written down: the game, and that Steam Cloud is off for Ludonimbus's
    /// sake, stay as they are. Until that can be told, nothing is written
    /// into its saves by itself ([`rechecked`]).
    CantTell,
}

/// Whether Steam Cloud is still off for a game Ludonimbus manages. When it
/// reads on again, the game goes back to backup only in the configuration
/// and the changed entry is returned: from then on nothing is written into
/// its saves by itself. The wrapper stays in the launch options; it does no
/// harm there. What a Steam plugin that still polls says counts first (it
/// sees Steam's switch live); otherwise Steam's files, and those that can't
/// be found count as on. Not when Steam itself said the switch is off since
/// they were written, or they can't be read just now ([`Recheck::CantTell`]):
/// it may still be, and the game would be given back to Steam Cloud with
/// nothing to turn it on again when it leaves the library ([`cloud_back`]).
pub fn recheck(cfg: &AppConfig, game: &GameEntry) -> Result<Recheck> {
    let Some(link) = game.store.as_ref().filter(|s| s.mode == StoreMode::Managed) else { return Ok(Recheck::Off) };
    let root = steam::root(cfg);
    let report = plugin::fresh(&link.account, link.appid);
    let cloud = steam_says(root.as_deref(), link, report.as_ref());
    if !cloud.on() {
        return Ok(Recheck::Off);
    }
    if cant_tell(link, report.as_ref(), &cloud) {
        log(format!("{}: Steam's files can't tell whether Steam Cloud is still off (from before Steam turned it off, or not readable now), and no Steam plugin says how it is: still managed, nothing written into its saves by itself until that can be told", game.key));
        return Ok(Recheck::CantTell);
    }
    log(format!("{}: Steam Cloud is on again for this game; backup only from now on", game.key));
    let entry = games::update_game(&game.key, |g| {
        if let Some(s) = g.store.as_mut() {
            s.mode = StoreMode::Backup;
            s.cloud_not_off();
        }
        Ok(())
    })?;
    Ok(Recheck::On(entry))
}

/// The entry a sync about to run goes by, after [`recheck`]: with Steam
/// Cloud on again it is backup only, also when that couldn't be written
/// down. `true` with it while that can't be told ([`Recheck::CantTell`]):
/// the game is managed as before, but nothing is written into its saves by
/// itself (a newer version stays in the cloud, and saves that went another
/// way than the cloud's are the user's to settle). As backup only, Steam
/// Cloud would be taken to have decided for the saves here.
pub(crate) fn rechecked(cfg: &AppConfig, mut game: GameEntry) -> (GameEntry, bool) {
    match recheck(cfg, &game) {
        Ok(Recheck::Off) => (game, false),
        Ok(Recheck::CantTell) => (game, true),
        Ok(Recheck::On(_)) | Err(_) => {
            if let Some(s) = game.store.as_mut() {
                s.mode = StoreMode::Backup;
            }
            (game, false)
        }
    }
}

/// Take over every game in backup only mode at once. Refused unless Steam
/// Cloud is off for the whole account (its switch for every game); each
/// game then goes through [`take_over`], and the ones whose last Steam sync
/// wasn't complete or whose saves couldn't be kept in the cloud are
/// reported and stay as they are.
pub fn take_over_all(ctx: &Ctx, wrapper: bool) -> Result<Vec<Done>> {
    let (root, account) = steam_account(&ctx.cfg)?;
    if steam::cloud_on_for_account(&root, &account) {
        bail!(crate::tr!(
            "STEAM_CLOUD_ON: 要全部接管，请先在 Steam 的设置 → 云里关掉 Steam 云（对所有游戏）",
            "STEAM_CLOUD_ON: To take over every game, first turn Steam Cloud off for all games in Steam's Settings → Cloud"
        ));
    }
    let backed_up: Vec<(u32, String)> = ctx
        .cfg
        .games
        .iter()
        .filter(|g| state(g) == State::Backup)
        .filter_map(|g| g.store.as_ref().filter(|s| s.account == account).map(|s| (s.appid, g.key.clone())))
        .collect();
    Ok(backed_up.into_iter().map(|(appid, key)| Done::of(appid, Some(key.clone()), take_over(ctx, &key, wrapper))).collect())
}

/// [`take_over_all`] with Steam's own hands, once the user confirmed that
/// Steam Cloud is turned off for these games: the account's switch can stay
/// on, and each game goes through [`take_over_through`]. Steam stays open
/// when the launch options can be set through it.
pub fn take_over_all_through(ctx: &Ctx, wrapper: bool, hands: &dyn SteamHands) -> Result<Vec<Done>> {
    let (_, account) = steam_account(&ctx.cfg)?;
    let backed_up: Vec<(u32, String)> = ctx
        .cfg
        .games
        .iter()
        .filter(|g| state(g) == State::Backup)
        .filter_map(|g| g.store.as_ref().filter(|s| s.account == account).map(|s| (s.appid, g.key.clone())))
        .collect();
    Ok(backed_up.into_iter().map(|(appid, key)| Done::of(appid, Some(key.clone()), take_over_through(ctx, &key, wrapper, hands))).collect())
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
    /// The cloud couldn't be reached.
    Offline,
    Synced(Outcome),
}

/// The background looks at the game every few minutes ([`poll`]): one
/// Ludonimbus manages that nothing looks at before it is played, as it
/// doesn't start through the wrapper or isn't synced now
/// ([`State::Unsynced`]).
pub fn polls(game: &GameEntry) -> bool {
    game.store.as_ref().is_some_and(|s| s.mode == StoreMode::Managed && (!s.wrapper || !game.auto_sync))
}

/// The background's look at a managed game that doesn't start through the
/// wrapper (anti-cheat, a launcher of its own): nothing syncs before it is
/// played, so a newer version in the cloud is pulled while it isn't
/// running, and saves changed meanwhile are uploaded. Steam Cloud is checked
/// again first, and nothing is done while that can't be told
/// ([`Recheck::CantTell`]). One listing of the save line when there is
/// nothing to do; a conflict is left for the user. Of a game that isn't
/// synced ([`State::Unsynced`]) only Steam Cloud is looked at, on this
/// device alone: on again, the game isn't one that nobody syncs.
pub fn poll(ctx: &Ctx, game: &GameEntry) -> Result<Polled> {
    match recheck(&ctx.cfg, game)? {
        Recheck::On(entry) => return Ok(Polled::Demoted(entry)),
        // Nothing is pulled while it can't be told; changed saves are kept
        // after the game, as ever.
        Recheck::CantTell => return Ok(Polled::Nothing),
        Recheck::Off => {}
    }
    let unwrapped = game.store.as_ref().is_some_and(|s| s.mode == StoreMode::Managed && !s.wrapper);
    if !unwrapped || !game.auto_sync || busy(game).is_some() {
        return Ok(Polled::Nothing);
    }
    match sync::check(ctx, game).status {
        Status::Offline => Ok(Polled::Offline),
        Status::CloudNewer | Status::CanRestore | Status::LocalChanged | Status::NotUploaded => {
            Ok(Polled::Synced(sync::sync(ctx, game, Resolution::Auto, Trigger::Passive)?))
        }
        _ => Ok(Polled::Nothing),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    /// The code a window gets with an error: only one in front, and closing
    /// Steam first when there are two.
    #[test]
    fn an_error_carries_the_code_in_front() {
        assert_eq!(Code::of(&anyhow!("STEAM_RUNNING")), Some(Code::SteamRunning));
        let cloud_on = anyhow!("STEAM_CLOUD_ON: Steam Cloud is still on");
        assert_eq!(Code::of(&cloud_on.context("It wasn't switched to sync")), Some(Code::SteamCloudOn));
        assert_eq!(Code::of(&anyhow!("STEAM_NOT_SYNCED: …")), Some(Code::SteamNotSynced));
        let both = anyhow!("STEAM_CLOUD_ON: …").context("STEAM_RUNNING: …");
        assert_eq!(Code::of(&both), Some(Code::SteamRunning));
        let named = ChangedMeanwhile { game: "STEAM_RUNNING".into(), cloud_off: true };
        assert_eq!(Code::of(&named.into()), None);
        assert_eq!(Code::of(&anyhow!("「STEAM_NOT_SYNCED」 was removed")), None);
        assert_eq!(serde_json::to_string(&Code::SteamNotSynced).unwrap(), "\"STEAM_NOT_SYNCED\"");
        for c in Code::ALL {
            assert_eq!(serde_json::to_value(c).unwrap(), c.as_str());
        }
    }

    /// When Steam's files can't tell how a game's switch is now: by what
    /// they were read as, and what the game's entry notes.
    #[test]
    fn when_steams_files_cant_tell() {
        let at = Utc::now();
        let noted = StoreLink { cloud_turned_off: true, cloud_turned_off_at: Some(at), ..StoreLink::default() };
        // Taken over with Steam closed: Steam's files said off.
        let no_time = StoreLink { cloud_turned_off_at: None, ..noted.clone() };
        // As an older version left it: nothing noted.
        let older = StoreLink::default();
        // A time without the note isn't one.
        let time_only = StoreLink { cloud_turned_off: false, ..noted.clone() };
        let read = |t: DateTime<Utc>| steam::Switches::Read(Some(t.into()));
        let second = chrono::Duration::seconds(1);
        let (unknown, no_file) = (steam::Switches::Unknown, steam::Switches::NoFile);
        for (link, switches, cant) in [
            (&noted, read(at - second), true),
            (&noted, read(at), true),
            (&noted, read(at + second), false),
            (&noted, steam::Switches::Read(None), true),
            (&noted, no_file, true),
            (&noted, unknown, true),
            (&no_time, read(at - second), false),
            (&no_time, no_file, false),
            (&no_time, unknown, true),
            (&older, read(at - second), false),
            (&older, no_file, false),
            (&older, unknown, true),
            (&time_only, read(at - second), false),
            (&time_only, no_file, false),
        ] {
            assert_eq!(files_cant_tell(link, switches), cant, "{link:?}, {switches:?}");
        }
    }

    #[test]
    fn only_new_games_are_backed_up_by_themselves() {
        let seen: std::collections::BTreeSet<u32> = [10, 20].into_iter().collect();
        assert_eq!(fresh(&[10, 20, 30, 40], &seen, |id| id == 40), vec![30]);
        assert!(fresh(&[10], &seen, |_| false).is_empty());
    }
}
