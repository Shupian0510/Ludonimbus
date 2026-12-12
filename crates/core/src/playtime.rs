//! Playtime (docs/archive/plan-playtime.md). Every install of a game keeps one file,
//! `games/<folder>/playtime/<device-id>.json`, in the game's folder
//! [`gamedata`] says (`<device-id>~<key>.json` for an install that joined a
//! game recorded under another key). It holds two kinds of time:
//!
//! - **Sessions** Ludonimbus saw: the Steam wrapper records the time from
//!   game start to exit, the tray watcher games started outside it. A
//!   session says where it was played (the platform, as save manifests name
//!   it) and the save line it followed; sessions from before have neither.
//! - **Clocks**: what the game's platform or emulator counts itself
//!   ([`crate::playclock`]: Steam, Ryujinx, Cemu), as last read on that
//!   device. They include the time played before Ludonimbus was there.
//!
//! **A game's total** is over all its versions (the library's family of
//! keys, [`Games`]) and every install of them this device knows of:
//!
//! - Each clock counts once. A clock kept for an account (Steam) is the same
//!   clock on every device: the reports of all devices are one, never added
//!   up. A clock a device keeps for itself (an emulator) is that device's.
//! - Of one report, `value + the sessions it covers that started after it
//!   was read`: the platform hadn't counted those yet (Steam writes its file
//!   when it exits). Of several reports, the largest; and never less than
//!   the sessions it covers. Counts only grow, so the largest is the newest.
//! - A session counts once: under the clock of its install that counts it
//!   too (an emulator's counts everything it ran, a shortcut's only what
//!   started from Steam), else as Ludonimbus's own time.
//! - A device that goes on under another id (its settings were lost) is one
//!   device: its logs under both ids have the same sessions ([`one_device`]).
//! - One sitting seen more than once counts once. A shortcut Steam started
//!   without the launch wrapper is seen running like any other program, but
//!   Steam counts it: when its count grows by such a session, the session
//!   was one from Steam ([`started_from_steam`]). Games that share a program
//!   (an emulator's) all look as if they ran: only the one that did gets the
//!   time, where that can be told ([`share`]), and two versions of one game
//!   never both ([`each_sitting_once`]).
//! - Nothing comes from saves, their times or the playtime a version of the
//!   saves carries (that is only shown, [`crate::cloud::v2::PLAYTIME`]).
//!
//! The minutes 0.6 imported once from Steam for a shortcut (`steamBaseline`)
//! are read as a report of that shortcut's Steam clock at the time of the
//! import. Other installs' files are cached under `playtime/remote/` by
//! change tag, so totals show offline and unchanged files are not
//! downloaded again.

use crate::cloud::gamedata::{self, Folders};
use crate::cloud::store::{join, Store};
use crate::config::{AppConfig, GameEntry};
use crate::playclock::{self, Reading, STEAM};
use crate::played::Sitting;
use crate::{catchup, paths, savelib, util};
use anyhow::Result;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use ts_rs::TS;

/// Sessions shorter than this are launch failures, not play.
const MIN_SESSION_SECS: i64 = 10;

/// The folder of a game's playtime files.
const KIND: &str = "playtime";

/// Where [`Summary::sources`] puts the sessions no clock counts.
pub const TRACKED: &str = "ludonimbus";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Via {
    /// Started from Steam (Steam counted it too): through `ludonimbus-run`,
    /// or without it, when Steam says so or its count shows it.
    Steam,
    /// Started outside the wrapper, seen by the tray watcher.
    Direct,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub secs: u64,
    pub via: Via,
    /// Where the game's saves come from, as save manifests say it: `pc`,
    /// `emu:<adapter>`, `recomp:<adapter>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    /// The save line the game followed on this device.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
}

impl Session {
    /// How much of it was played after `at`.
    fn secs_after(&self, at: DateTime<Utc>) -> u64 {
        self.secs.min(u64::try_from((self.end - at).num_seconds()).unwrap_or(0))
    }

    /// Whether the two are one sitting seen twice: they went on together for
    /// at least half of the longer one.
    fn same_sitting(&self, other: &Session) -> bool {
        most_of(self.start, self.end, other.start, other.end) && most_of(other.start, other.end, self.start, self.end)
    }
}

/// Whether the time from `a` to `b` covers at least half of `start` to `end`.
fn most_of(start: DateTime<Utc>, end: DateTime<Utc>, a: DateTime<Utc>, b: DateTime<Utc>) -> bool {
    let both = end.min(b) - start.max(a);
    both > chrono::Duration::zero() && both * 2 >= end - start
}

/// Steam's count of a shortcut grew by `grew` seconds since it was read at
/// `since`. What the sessions known to be from Steam don't explain is others
/// it started without the launch wrapper, which were only seen running
/// ([`Via::Direct`]): the ones that fit in are marked as from Steam, the
/// longest first. Steam counts whole minutes, so each may be up to one
/// longer than what Steam counted for it.
fn started_from_steam(sessions: &mut [Session], since: DateTime<Utc>, grew: u64) {
    const MINUTE: u64 = 60;
    let known: u64 = sessions.iter().filter(|s| s.via == Via::Steam).map(|s| s.secs_after(since)).sum();
    let rest = grew.saturating_sub(known);
    if rest < MINUTE {
        return;
    }
    let mut seen: Vec<&mut Session> = sessions.iter_mut().filter(|s| s.via == Via::Direct && s.secs_after(since) > 0).collect();
    seen.sort_by_key(|s| std::cmp::Reverse(s.secs_after(since)));
    let (mut secs, mut allowed) = (0, rest);
    for s in seen {
        let more = s.secs_after(since);
        if secs + more <= allowed + MINUTE {
            (secs, allowed) = (secs + more, allowed + MINUTE);
            s.via = Via::Steam;
        }
    }
}

/// Minutes 0.6 imported from Steam once, for a shortcut: what Steam had
/// counted before Ludonimbus kept time. Only read now.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SteamBaseline {
    pub minutes: u64,
    pub account: String,
    pub appid: u32,
    pub imported_at: DateTime<Utc>,
}

/// A count the game's platform or emulator keeps itself, as this device
/// last read it ([`crate::playclock`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Clock {
    /// Who counts: `steam`, an emulator rule (`ryujinx`, `cemu`).
    pub source: String,
    /// The account it is kept for on every device (Steam's account folder).
    /// Empty: the device keeps it for itself.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub account: String,
    /// The game on that platform: Steam app id, console title id.
    pub title: String,
    pub secs: u64,
    /// When this value was first read. The platform had not counted the
    /// sessions that started after it yet.
    pub at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_played: Option<DateTime<Utc>>,
    /// It counts only the sessions started from Steam (a shortcut's count).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub only: Option<Via>,
}

impl Clock {
    fn of(r: Reading, at: DateTime<Utc>) -> Clock {
        Clock { source: r.source, account: r.account, title: r.title, secs: r.secs, at, last_played: r.last_played, only: r.only }
    }

    fn same(&self, source: &str, account: &str, title: &str) -> bool {
        (self.source.as_str(), self.account.as_str(), self.title.as_str()) == (source, account, title)
    }

    fn counts(&self, s: &Session) -> bool {
        self.only.is_none_or(|v| v == s.via)
    }
}

/// One install's playtime of one game (the file it owns in the cloud).
/// Builds that don't know a field skip it; one that rewrites this file
/// (only the same install does) drops it, and the next read brings it back.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceLog {
    pub version: u32,
    pub device: String,
    pub device_name: String,
    #[serde(default)]
    pub steam_baseline: Option<SteamBaseline>,
    #[serde(default)]
    pub sessions: Vec<Session>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clocks: Vec<Clock>,
    pub updated_at: DateTime<Utc>,
}

impl DeviceLog {
    fn new(cfg: &AppConfig) -> Self {
        DeviceLog {
            version: 1,
            device: cfg.device.id.clone(),
            device_name: cfg.device.name.clone(),
            steam_baseline: None,
            sessions: Vec::new(),
            clocks: Vec::new(),
            updated_at: Utc::now(),
        }
    }

    /// Anything worth a file in the cloud.
    pub fn has_time(&self) -> bool {
        self.steam_baseline.is_some() || !self.sessions.is_empty() || self.clocks.iter().any(|c| c.secs > 0)
    }

    pub fn last_played(&self) -> Option<DateTime<Utc>> {
        self.sessions.iter().map(|s| s.end).chain(self.clocks.iter().filter_map(|c| c.last_played)).max()
    }

    /// Add what another copy of this install's log has (e.g. the cloud copy
    /// after the local file was lost): each session start once, each clock
    /// with the larger count.
    fn merge(&mut self, other: &DeviceLog) -> bool {
        let mut changed = false;
        if self.steam_baseline.is_none() && other.steam_baseline.is_some() {
            self.steam_baseline = other.steam_baseline.clone();
            changed = true;
        }
        for s in &other.sessions {
            if !self.sessions.iter().any(|x| x.start == s.start) {
                self.sessions.push(s.clone());
                changed = true;
            }
        }
        if changed {
            self.sessions.sort_by_key(|s| s.start);
        }
        for c in &other.clocks {
            match self.clocks.iter_mut().find(|x| x.same(&c.source, &c.account, &c.title)) {
                Some(x) if x.secs < c.secs => {
                    *x = c.clone();
                    changed = true;
                }
                // The same count, seen earlier there.
                Some(x) if x.secs == c.secs && c.at < x.at => {
                    x.at = c.at;
                    changed = true;
                }
                Some(_) => {}
                None => {
                    self.clocks.push(c.clone());
                    changed = true;
                }
            }
        }
        changed
    }

    /// Bring the counts just read into the log. Only the counts of the most
    /// telling source stay ([`playclock::rank`]): an emulator's covers what
    /// a shortcut's counts. A count that can't be read now stays as it was
    /// last read, and so does one that reads lower than before: counts only
    /// grow, so the platform lost time it had counted (Steam zeroed a
    /// shortcut's count, an emulator's data was reset), and what it had
    /// counted until then stays known ([`steam_gap`] offers to put Steam's
    /// back). A shortcut's count that grew also says which sessions were
    /// started from Steam ([`started_from_steam`]). Returns whether anything
    /// changed.
    fn take(&mut self, readings: Vec<Reading>, now: DateTime<Utc>) -> bool {
        let Some(top) = readings.iter().map(|r| playclock::rank(&r.source)).chain(self.clocks.iter().map(|c| playclock::rank(&c.source))).max() else {
            return false;
        };
        let before = self.clocks.len();
        self.clocks.retain(|c| playclock::rank(&c.source) == top);
        let mut changed = self.clocks.len() != before;
        for r in readings.into_iter().filter(|r| playclock::rank(&r.source) == top) {
            match self.clocks.iter_mut().find(|c| c.same(&r.source, &r.account, &r.title)) {
                Some(c) => {
                    if r.secs > c.secs {
                        if r.only == Some(Via::Steam) {
                            started_from_steam(&mut self.sessions, c.at, r.secs - c.secs);
                        }
                        (c.secs, c.at) = (r.secs, now);
                        changed = true;
                    }
                    if r.last_played.is_some() && c.last_played != r.last_played {
                        c.last_played = r.last_played;
                        changed = true;
                    }
                    if c.only != r.only {
                        c.only = r.only;
                        changed = true;
                    }
                }
                // Nothing counted, for a game nothing was recorded for: no file for that.
                None if r.secs == 0 && self.sessions.is_empty() && self.steam_baseline.is_none() => {}
                None => {
                    self.clocks.push(Clock::of(r, now));
                    changed = true;
                }
            }
        }
        changed
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "PlaytimeDevice")]
pub struct DeviceTotal {
    pub device: String,
    pub device_name: String,
    /// What is known to be played there: Ludonimbus's sessions, and the
    /// device's own clocks (emulators). A clock kept for an account (Steam)
    /// belongs to no device.
    pub secs: u64,
    pub last_played: Option<DateTime<Utc>>,
    pub this_device: bool,
}

/// Where part of a game's total comes from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "PlaytimeSource")]
pub struct SourceTotal {
    /// A platform's own clock (`steam`, `ryujinx`, `cemu`), or `ludonimbus`:
    /// sessions Ludonimbus recorded that no clock counts.
    pub source: String,
    /// The platform's name (`Steam`, `Ryujinx`); empty for `ludonimbus`.
    pub name: String,
    pub secs: u64,
}

/// Total playtime of a game over all its versions and devices.
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "PlaytimeTotals")]
pub struct Summary {
    pub total_secs: u64,
    pub last_played: Option<DateTime<Utc>>,
    pub devices: Vec<DeviceTotal>,
    /// The total by where it comes from, most first: they add up to it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<SourceTotal>,
}

// ---------------------------------------------------------------------------
// Local files

fn dir() -> PathBuf {
    paths::data_dir().join("playtime")
}

fn local_file(key: &str) -> PathBuf {
    dir().join(format!("{key}.json"))
}

fn remote_dir(key: &str) -> PathBuf {
    dir().join("remote").join(key)
}

/// This device's log, if it has one.
pub fn load_local(key: &str) -> Option<DeviceLog> {
    read_json(&local_file(key))
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn save_local(key: &str, log: &DeviceLog) -> Result<()> {
    util::atomic_write(&local_file(key), &serde_json::to_vec_pretty(log)?)
}

#[derive(Serialize, Deserialize)]
struct CachedRemote {
    tag: String,
    /// The game folder the file is in and its name there. Empty in what 0.6
    /// kept: the key's folder, and the name of the file kept.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    folder: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    name: String,
    log: DeviceLog,
}

/// Another install's log, and whose it is.
struct Remote {
    device: String,
    install: String,
    log: DeviceLog,
}

fn cached_remotes(key: &str) -> Vec<Remote> {
    let Ok(rd) = std::fs::read_dir(remote_dir(key)) else {
        return Vec::new();
    };
    rd.flatten()
        .filter_map(|e| {
            let c = read_json::<CachedRemote>(&e.path())?;
            let kept = e.file_name().to_string_lossy().to_string();
            let folder = if c.folder.is_empty() { key } else { c.folder.as_str() };
            let name = if c.name.is_empty() { kept.as_str() } else { c.name.as_str() };
            let (device, install) = gamedata::owner(folder, name.strip_suffix(".json").unwrap_or(name));
            let (device, install) = (device.to_string(), install.to_string());
            // The device is what the file says, where it says one.
            let device = if c.log.device.is_empty() { device } else { c.log.device.clone() };
            Some(Remote { device, install, log: c.log })
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Recording

/// Minutes Steam counted for a shortcut on this PC (`localconfig.vdf`, where
/// shortcuts are keyed by their app id as a signed 32-bit number).
pub fn steam_minutes(root: &Path, account: &str, appid: u32) -> Option<u64> {
    let text = std::fs::read_to_string(crate::steam::localconfig_path(root, account)).ok()?;
    playclock::steam_shortcut_minutes(&text, appid)
}

/// Read the clocks of the game's platform into this install's log, with
/// what `cache` already parsed. A log is made only when there is time to
/// keep. Returns the log as it is now.
pub fn refresh(cfg: &AppConfig, game: &GameEntry, cache: &mut playclock::Cache) -> Result<Option<DeviceLog>> {
    let existing = load_local(&game.key);
    let readings = playclock::read(cfg, game, cache);
    let mut log = existing.clone().unwrap_or_else(|| DeviceLog::new(cfg));
    log.device = cfg.device.id.clone();
    log.device_name = cfg.device.name.clone();
    log.take(readings, Utc::now());
    if existing.is_none() && !log.has_time() {
        return Ok(None);
    }
    if existing.as_ref() != Some(&log) {
        log.updated_at = Utc::now();
        save_local(&game.key, &log)?;
    }
    Ok(Some(log))
}

/// [`refresh`] every game of this device, each platform's files read once.
pub fn refresh_all(cfg: &AppConfig, log: impl Fn(String)) {
    let mut cache = playclock::Cache::default();
    for g in cfg.games.iter().filter(|g| !crate::games::is_ludonimbus(g)) {
        if let Err(e) = refresh(cfg, g, &mut cache) {
            log(format!("{}: playtime: {e:#}", g.key));
        }
    }
}

/// This device's log of the game, with its platform's clocks read now
/// (before a launch: what they say then is what the game had before it).
pub fn ensure(cfg: &AppConfig, game: &GameEntry) -> Result<DeviceLog> {
    Ok(refresh(cfg, game, &mut playclock::Cache::default())?.unwrap_or_else(|| DeviceLog::new(cfg)))
}

/// Record a finished session. Returns `false` when it was too short to count.
pub fn record(cfg: &AppConfig, game: &GameEntry, start: DateTime<Utc>, end: DateTime<Utc>, via: Via) -> Result<bool> {
    record_sitting(cfg, game, &Sitting::new(start), end, via)
}

/// [`record`] a game's sitting that ended at `end`: without the time the
/// device slept meanwhile. `false` too when another game that shares its
/// program was the one played ([`share`]).
pub fn record_sitting(cfg: &AppConfig, game: &GameEntry, sitting: &Sitting, end: DateTime<Utc>, via: Via) -> Result<bool> {
    let start = sitting.since;
    let secs = sitting.played(end).num_seconds();
    if secs < MIN_SESSION_SECS {
        return Ok(false);
    }
    let secs = if via == Via::Direct { share(cfg, game, start, end, secs as u64) } else { secs as u64 };
    if secs < MIN_SESSION_SECS as u64 {
        return Ok(false);
    }
    let mut log = load_local(&game.key).unwrap_or_else(|| DeviceLog::new(cfg));
    if log.sessions.iter().any(|s| s.start == start) {
        return Ok(false);
    }
    log.device = cfg.device.id.clone();
    log.device_name = cfg.device.name.clone();
    log.sessions.push(Session {
        start,
        end,
        secs,
        via,
        platform: Some(crate::sync::platform(game)),
        line: Some(crate::cloud::wanted_line(cfg, game, Some(&crate::state::game(&game.key)))),
    });
    log.sessions.sort_by_key(|s| s.start);
    log.updated_at = Utc::now();
    save_local(&game.key, &log)?;
    // What the platform counts now: an emulator has the session in already.
    refresh(cfg, game, &mut playclock::Cache::default())?;
    Ok(true)
}

/// How much of the `secs` from `start` to `end`, in which a program of the
/// game ran, is the game's. Games that share that program (an emulator's)
/// all look as if they ran. The emulator's own counts tell which did, and so
/// does a game's launch from Steam; where neither does, all of it.
fn share(cfg: &AppConfig, game: &GameEntry, start: DateTime<Utc>, end: DateTime<Utc>, secs: u64) -> u64 {
    let names = catchup::watch_names(game);
    let others: Vec<&GameEntry> = cfg.games.iter().filter(|g| g.key != game.key && catchup::watch_names(g).iter().any(|n| names.contains(n))).collect();
    if others.is_empty() {
        return secs;
    }
    let mut cache = playclock::Cache::default();
    let own = counted_since(cfg, game, start, &mut cache);
    let launched = |g: &GameEntry| {
        catchup::runner_sitting(&g.key).is_some_and(|s| most_of(start, end, s.since, end))
            || load_local(&g.key).is_some_and(|l| l.sessions.iter().any(|s| s.via == Via::Steam && most_of(start, end, s.start, s.end)))
    };
    match own {
        Some(0) | None if others.iter().any(|g| launched(g)) => 0,
        Some(own) if others.iter().any(|g| counted_since(cfg, g, start, &mut cache).is_some_and(|s| s > 0)) => secs.min(own),
        _ => secs,
    }
}

/// What the game's emulator counted for it since `start`: at most all it
/// ever did, when that can't be told apart. `None`: it has no count here.
fn counted_since(cfg: &AppConfig, game: &GameEntry, start: DateTime<Utc>, cache: &mut playclock::Cache) -> Option<u64> {
    let now = playclock::read(cfg, game, cache).into_iter().find(|r| r.account.is_empty())?;
    let log = load_local(&game.key);
    let before = log.iter().flat_map(|l| &l.clocks).find(|c| c.same(&now.source, &now.account, &now.title) && c.at < start);
    Some(now.secs.saturating_sub(before.map_or(0, |c| c.secs)))
}

// ---------------------------------------------------------------------------
// Steam's count of a shortcut

/// A shortfall smaller than this many minutes is Steam not having written
/// its file yet (it does so every quarter of an hour and when a game exits),
/// not lost time.
pub const STEAM_GAP_MINUTES: u64 = 30;

/// Steam shows clearly less time for a game's shortcut on this PC than it
/// had counted: it zeroed or lost the count (seen 2026-11-30, cause unknown).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "SteamPlaytimeGap")]
pub struct SteamGap {
    /// Minutes in Steam's file now.
    pub steam_minutes: u64,
    /// Minutes Steam had counted as far as Ludonimbus knows: the most it
    /// was seen to show, and the sessions started from Steam since.
    pub expected_minutes: u64,
}

/// What this PC's log knows Steam counted for the shortcut `appid` of
/// `account`, in seconds (see [`Group::secs`]).
fn steam_counted(log: &DeviceLog, account: &str, appid: u32) -> u64 {
    let installs = [Install { device: log.device.clone(), log: log.clone() }];
    let (groups, _) = group(&installs, &std::collections::HashSet::new());
    groups.get(&(STEAM.to_string(), account.to_string(), appid.to_string())).map(|g| g.secs()).unwrap_or(0)
}

/// Whether Steam shows clearly less time for the game's shortcut than it
/// had counted ([`STEAM_GAP_MINUTES`] or more). `None` for a game that isn't
/// in Steam, without a log here, or when Steam's file can't be read.
pub fn steam_gap(cfg: &AppConfig, game: &GameEntry) -> Option<SteamGap> {
    let link = game.steam.as_ref()?;
    let root = crate::steam::root(cfg)?;
    let text = std::fs::read_to_string(crate::steam::localconfig_path(&root, &link.account)).ok()?;
    // No block of its own: Steam has no count of it (any more).
    let steam_minutes = playclock::steam_shortcut_minutes(&text, link.appid).unwrap_or(0);
    let expected_minutes = steam_counted(&load_local(&game.key)?, &link.account, link.appid) / 60;
    (expected_minutes >= steam_minutes + STEAM_GAP_MINUTES).then_some(SteamGap { steam_minutes, expected_minutes })
}

/// Put Steam's count of the game's shortcut back to what it had counted
/// ([`steam_gap`]): only that value of Steam's file changes, with a copy
/// kept first ([`crate::steam::set_shortcut_playtime`]). Needs Steam closed;
/// fails with nothing changed when Steam shows no less. Returns the minutes
/// Steam shows now.
pub fn restore_steam(cfg: &AppConfig, game: &GameEntry) -> Result<u64> {
    let link = game.steam.as_ref().ok_or_else(|| anyhow::anyhow!(crate::tr!("这个游戏没有加入 Steam", "This game isn't in Steam")))?;
    let root = crate::steam::root(cfg).ok_or_else(|| anyhow::anyhow!(crate::tr!("没有找到 Steam", "Steam not found")))?;
    // Read with Steam closed: what it wrote when it exited counts.
    crate::steam::ensure_closed_for_playtime(&root)?;
    let gap = steam_gap(cfg, game)
        .ok_or_else(|| anyhow::anyhow!(crate::tr!("Steam 里的游戏时间没有少，不用恢复", "Steam's playtime isn't short; nothing to restore")))?;
    crate::steam::set_shortcut_playtime(&root, &link.account, link.appid, gap.expected_minutes)?;
    refresh(cfg, game, &mut playclock::Cache::default())?;
    Ok(gap.expected_minutes)
}

// ---------------------------------------------------------------------------
// Totals

/// One install's log, and the device it is on.
struct Install {
    device: String,
    log: DeviceLog,
}

/// A clock, as all the installs that report it see it.
#[derive(Default)]
struct Group<'a> {
    source: String,
    /// The device a device's own clock is kept on.
    device: Option<String>,
    /// Each report: the count, and when it was read.
    reports: Vec<(u64, DateTime<Utc>)>,
    /// The sessions it counts too, with their device.
    covered: Vec<(&'a str, &'a Session)>,
    last_played: Option<DateTime<Utc>>,
}

impl Group<'_> {
    /// The clock's count now, see the module docs.
    fn secs(&self) -> u64 {
        let all: u64 = self.covered.iter().map(|(_, s)| s.secs).sum();
        let since = |at: DateTime<Utc>| self.covered.iter().filter(|(_, s)| s.start >= at).map(|(_, s)| s.secs).sum::<u64>();
        self.reports.iter().map(|(v, at)| v + since(*at)).max().unwrap_or(0).max(all)
    }
}

/// A clock's identity over installs: its source, the account it is kept for
/// (`@<device>` for a device's own), and the game on that platform.
type ClockId = (String, String, String);

/// A clock's id as the user's corrections name it: `source|scope|title`
/// ([`crate::config::PlaytimeFix::excluded`]).
pub fn clock_key(source: &str, scope: &str, title: &str) -> String {
    format!("{source}|{scope}|{title}")
}

/// The total of a game from the logs of all its installs (each install
/// once), grouped by where the time comes from and by device.
#[cfg(test)]
fn summarize(installs: &[Install], own_id: &str) -> Summary {
    summarize_except(installs, own_id, &std::collections::HashSet::new())
}

/// [`summarize`] without the clocks the user said not to count (`excluded`,
/// their [`clock_key`]s): the sessions they counted are Ludonimbus's own time.
fn summarize_except(installs: &[Install], own_id: &str, excluded: &std::collections::HashSet<String>) -> Summary {
    let (groups, tracked) = group(installs, excluded);
    summarize_groups(installs, own_id, groups, tracked)
}

/// What [`summarize`] adds up: each clock with its reports and the sessions
/// it counts too, and the sessions no clock counts (with their device).
#[allow(clippy::type_complexity)]
fn group<'a>(installs: &'a [Install], excluded: &std::collections::HashSet<String>) -> (BTreeMap<ClockId, Group<'a>>, Vec<(&'a str, &'a Session)>) {
    let mut groups: BTreeMap<ClockId, Group> = BTreeMap::new();
    let mut tracked: Vec<(&str, &Session)> = Vec::new();
    for i in installs {
        let mut clocks = i.log.clocks.clone();
        // What 0.6 imported from Steam: the shortcut's count then. Not when
        // a clock that counts more than Steam's stands for the install.
        if let Some(b) = &i.log.steam_baseline {
            if clocks.iter().all(|c| playclock::rank(&c.source) <= playclock::rank(STEAM)) {
                clocks.push(Clock {
                    source: STEAM.into(),
                    account: b.account.clone(),
                    title: b.appid.to_string(),
                    secs: b.minutes * 60,
                    at: b.imported_at,
                    last_played: None,
                    only: Some(Via::Steam),
                });
            }
        }
        let scope_of = |c: &Clock| if c.account.is_empty() { format!("@{}", i.device) } else { c.account.clone() };
        // Clocks the user said not to count: as if this install had never read them.
        clocks.retain(|c| !excluded.contains(&clock_key(&c.source, &scope_of(c), &c.title)));
        let ids: Vec<ClockId> = clocks.iter().map(|c| (c.source.clone(), scope_of(c), c.title.clone())).collect();
        for (c, id) in clocks.iter().zip(&ids) {
            let g = groups.entry(id.clone()).or_default();
            g.source = c.source.clone();
            g.device = c.account.is_empty().then(|| i.device.clone());
            g.reports.push((c.secs, c.at));
            g.last_played = g.last_played.max(c.last_played);
        }
        for s in &i.log.sessions {
            match clocks.iter().position(|c| c.counts(s)) {
                Some(n) => groups.get_mut(&ids[n]).expect("grouped above").covered.push((&i.device, s)),
                None => tracked.push((&i.device, s)),
            }
        }
    }
    (groups, tracked)
}

/// The total from what [`group`] put together.
fn summarize_groups(installs: &[Install], own_id: &str, groups: BTreeMap<ClockId, Group<'_>>, tracked: Vec<(&str, &Session)>) -> Summary {
    let counted: Vec<(&Group, u64)> = groups.values().map(|g| (g, g.secs())).collect();
    let tracked_secs: u64 = tracked.iter().map(|(_, s)| s.secs).sum();

    // By source: each platform's clocks, then Ludonimbus's own time.
    let mut by_source: BTreeMap<&str, u64> = BTreeMap::new();
    for (g, secs) in &counted {
        *by_source.entry(&g.source).or_default() += secs;
    }
    let mut sources: Vec<SourceTotal> = by_source
        .into_iter()
        .filter(|(_, s)| *s > 0)
        .map(|(source, secs)| SourceTotal { source: source.to_string(), name: playclock::name(source), secs })
        .collect();
    if tracked_secs > 0 {
        sources.push(SourceTotal { source: TRACKED.into(), name: String::new(), secs: tracked_secs });
    }
    sources.sort_by(|a, b| b.secs.cmp(&a.secs).then(a.source.cmp(&b.source)));

    // By device: its own clocks, and its sessions that no clock of its own counts.
    let mut per_device: BTreeMap<String, (u64, Option<DateTime<Utc>>)> = BTreeMap::new();
    let mut add = |id: &str, secs: u64, last: Option<DateTime<Utc>>| {
        let d = per_device.entry(id.to_string()).or_default();
        (d.0, d.1) = (d.0 + secs, d.1.max(last));
    };
    for (g, secs) in &counted {
        match &g.device {
            Some(id) => add(id, *secs, g.last_played.max(g.covered.iter().map(|(_, s)| s.end).max())),
            None => g.covered.iter().for_each(|(id, s)| add(id, s.secs, Some(s.end))),
        }
    }
    for (id, s) in &tracked {
        add(id, s.secs, Some(s.end));
    }
    let mut devices: Vec<DeviceTotal> = per_device
        .into_iter()
        .filter(|(_, (secs, _))| *secs > 0)
        .map(|(id, (secs, last_played))| DeviceTotal {
            device: id.to_string(),
            device_name: installs.iter().find(|i| i.device == id).map(|i| i.log.device_name.clone()).unwrap_or_default(),
            secs,
            last_played,
            this_device: id == own_id,
        })
        .collect();
    devices.sort_by(|a, b| b.this_device.cmp(&a.this_device).then(b.secs.cmp(&a.secs)));

    let last_played = installs.iter().filter_map(|i| i.log.last_played()).max();
    Summary { total_secs: counted.iter().map(|(_, s)| s).sum::<u64>() + tracked_secs, last_played, devices, sources }
}

/// Every install of the game whose versions are `keys` that this device
/// knows of: its own logs, and its copies of the others' (the files of one
/// install merged: it may have written in two folders).
fn installs(cfg: &AppConfig, keys: &[String]) -> Vec<Install> {
    let own = cfg.device.id.as_str();
    let mut logs: BTreeMap<(String, String), DeviceLog> = BTreeMap::new();
    for k in keys {
        if let Some(l) = load_local(k) {
            logs.insert((own.to_string(), k.clone()), l);
        }
    }
    for k in keys {
        for r in cached_remotes(k) {
            let id = (r.device, r.install);
            // This device's own files are its local ones; a copy of one in the
            // cloud is not counted again.
            if id.0 == own && keys.contains(&id.1) && logs.contains_key(&id) {
                continue;
            }
            match logs.get_mut(&id) {
                Some(l) => {
                    l.merge(&r.log);
                }
                None => {
                    logs.insert(id, r.log);
                }
            }
        }
    }
    let mut list = each_device_once(logs.into_iter().map(|((device, _), log)| Install { device, log }).collect(), own);
    each_sitting_once(&mut list);
    list
}

/// A device that saw two versions of the game run at the same time saw one
/// sitting (they share a program): one of the two sessions goes, rather the
/// one no clock counts.
fn each_sitting_once(list: &mut [Install]) {
    for j in 1..list.len() {
        let (before, rest) = list.split_at_mut(j);
        let b = &mut rest[0];
        for a in before.iter_mut().filter(|a| a.device == b.device) {
            let counted = |l: &DeviceLog, s: &Session| l.clocks.iter().any(|c| c.counts(s));
            let (la, lb) = (&a.log, &b.log);
            let twin = |s: &Session, of: &DeviceLog| of.sessions.iter().position(|t| t.same_sitting(s));
            // Whether each session of `a` stays; those of `b` with a twin in `a` go when it does.
            let keep_a: Vec<bool> = la.sessions.iter().map(|s| counted(la, s) || twin(s, lb).is_none_or(|n| !counted(lb, &lb.sessions[n]))).collect();
            let keep_b: Vec<bool> = lb.sessions.iter().map(|s| twin(s, la).is_none_or(|n| !keep_a[n])).collect();
            for (log, keep) in [(&mut a.log, keep_a), (&mut b.log, keep_b)] {
                let mut keep = keep.into_iter();
                log.sessions.retain(|_| keep.next().unwrap_or(true));
            }
        }
    }
}

/// Whether the logs of two device ids are one device's. One whose settings
/// were lost goes on under another id with the log it had: both have the
/// same sessions, or the same reading of a clock, to the instant.
fn one_device(a: &DeviceLog, b: &DeviceLog) -> bool {
    a.sessions.iter().any(|x| b.sessions.iter().any(|y| (x.start, x.end, x.secs) == (y.start, y.end, y.secs)))
        || a.clocks.iter().any(|x| b.clocks.iter().any(|y| y.same(&x.source, &x.account, &x.title) && (x.at, x.secs) == (y.at, y.secs)))
}

/// The logs of one device under several ids put together ([`one_device`]):
/// as this device's (`own`), else under the id it wrote last.
fn each_device_once(mut list: Vec<Install>, own: &str) -> Vec<Install> {
    list.sort_by_key(|i| (i.device != own, std::cmp::Reverse(i.log.updated_at)));
    let mut out: Vec<Install> = Vec::new();
    for i in list {
        match out.iter_mut().find(|o| o.device != i.device && one_device(&o.log, &i.log)) {
            Some(o) => {
                o.log.merge(&i.log);
            }
            None => out.push(i),
        }
    }
    out
}

/// Which keys are versions of one game: the library's families
/// ([`savelib::families`]) of this device's games and the cloud's.
pub struct Games {
    family: HashMap<String, String>,
}

impl Games {
    /// From local data only: this device's games and its copy of the
    /// cloud's list.
    pub fn load(cfg: &AppConfig) -> Games {
        Games::new(savelib::index(cfg, &savelib::cached(cfg).games))
    }

    /// From families already worked out (key → its family).
    pub fn new(family: HashMap<String, String>) -> Games {
        Games { family }
    }

    /// The keys of every version of the game `key` is a version of.
    pub fn versions(&self, key: &str) -> Vec<String> {
        let mut out: Vec<String> = match self.family.get(key) {
            Some(f) => self.family.iter().filter(|(_, x)| *x == f).map(|(k, _)| k.clone()).collect(),
            None => Vec::new(),
        };
        if !out.iter().any(|k| k == key) {
            out.push(key.to_string());
        }
        out.sort();
        out
    }

    /// The total of the game `key` is a version of, from local data.
    pub fn summary(&self, cfg: &AppConfig, key: &str) -> Summary {
        summary_of(cfg, &self.versions(key))
    }
}

/// The total of the game whose versions are `keys`, from local data (this
/// device's files and its copies of the others'), without the network.
pub fn summary_of(cfg: &AppConfig, keys: &[String]) -> Summary {
    summarize_except(&installs(cfg, keys), &cfg.device.id, &crate::playfix::excluded(cfg, keys))
}

/// One clock as the playtime panel shows it ([`detail`]).
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "PlaytimeClock")]
pub struct ClockInfo {
    /// What the user's corrections call it ([`clock_key`]).
    pub id: String,
    /// Who counts: `steam`, `epic`, `xbox`, an emulator rule.
    pub source: String,
    /// The platform's name.
    pub name: String,
    /// The game on that platform: a Steam app id, a title id, an app name.
    pub title: String,
    /// What that title is called, where the platform's files say it
    /// ([`crate::playfix::name_titles`]).
    pub title_name: Option<String>,
    /// The device a device's own clock is kept on (its name); `None`: kept
    /// for an account (Steam, Epic, Xbox), the same on every device.
    pub device: Option<String>,
    pub secs: u64,
    /// The user said not to count it: not in the total.
    pub excluded: bool,
    /// The user counts it for the game (a title Ludonimbus didn't match).
    pub linked: bool,
}

/// A game's playtime as the playtime panel shows it: every clock read for
/// it (the ones not counted too), Ludonimbus's own time, the devices, and
/// the total that counts.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "PlaytimeBreakdown")]
pub struct Detail {
    pub total_secs: u64,
    pub clocks: Vec<ClockInfo>,
    /// Sessions Ludonimbus recorded that no counted clock counts.
    pub tracked_secs: u64,
    pub devices: Vec<DeviceTotal>,
}

/// The playtime panel's view of the game whose versions are `keys`.
pub fn detail_of(cfg: &AppConfig, keys: &[String]) -> Detail {
    let installs = installs(cfg, keys);
    let excluded = crate::playfix::excluded(cfg, keys);
    let none = std::collections::HashSet::new();
    let (all, _) = group(&installs, &none);
    let name_of = |id: &str| installs.iter().find(|i| i.device == id).map(|i| i.log.device_name.clone()).unwrap_or_default();
    let mut clocks: Vec<ClockInfo> = all
        .iter()
        .map(|((source, scope, title), g)| ClockInfo {
            id: clock_key(source, scope, title),
            source: source.clone(),
            name: playclock::name(source),
            title: title.clone(),
            title_name: None,
            device: g.device.as_deref().map(name_of),
            secs: g.secs(),
            excluded: excluded.contains(&clock_key(source, scope, title)),
            linked: false,
        })
        .collect();
    clocks.sort_by(|a, b| a.excluded.cmp(&b.excluded).then(b.secs.cmp(&a.secs)).then(a.id.cmp(&b.id)));
    let s = summarize_except(&installs, &cfg.device.id, &excluded);
    let tracked_secs = s.sources.iter().find(|x| x.source == TRACKED).map_or(0, |x| x.secs);
    Detail { total_secs: s.total_secs, clocks, tracked_secs, devices: s.devices }
}

/// This device's log of the game `key` without the clock of `source` and
/// `title` it read (a title the user stopped counting): reading never drops
/// a clock by itself. Whether it had one.
pub fn forget_clock(key: &str, source: &str, title: &str) -> Result<bool> {
    let Some(mut log) = load_local(key) else { return Ok(false) };
    let before = log.clocks.len();
    log.clocks.retain(|c| !(c.source == source && c.title.eq_ignore_ascii_case(title)));
    if log.clocks.len() == before {
        return Ok(false);
    }
    log.updated_at = Utc::now();
    save_local(key, &log)?;
    Ok(true)
}

/// The total of the game `key` is a version of, over all its versions and
/// devices, from local data.
pub fn summary(cfg: &AppConfig, key: &str) -> Summary {
    Games::load(cfg).summary(cfg, key)
}

/// The other installs' logs of the game `key` this device keeps a copy of,
/// each with the key of the install it is from ([`crate::lastplayed`]).
pub fn other_logs(key: &str) -> Vec<(String, DeviceLog)> {
    cached_remotes(key).into_iter().map(|r| (r.install, r.log)).collect()
}

// ---------------------------------------------------------------------------
// Cloud

/// This install's file in the cloud: where it writes and under which name.
fn own_path(cfg: &AppConfig, at: &Folders) -> String {
    join(&[&at.write_dir(KIND), &format!("{}.json", at.own_name(&cfg.device.id))])
}

/// Upload this install's log (when it has one) of the game `at`.
pub fn upload(store: &dyn Store, cfg: &AppConfig, at: &Folders) -> Result<()> {
    let Some(log) = load_local(at.key()).filter(|l| l.has_time()) else {
        return Ok(());
    };
    store.write(&own_path(cfg, at), &serde_json::to_vec_pretty(&log)?)
}

/// Read this device's clocks of the game `at`; fetch the other installs'
/// logs that changed, from every folder of the game; merge back this
/// install's cloud copy when the local file lost sessions; upload this
/// install's log when the cloud copy is behind; and return the new total.
pub fn sync(store: &dyn Store, cfg: &AppConfig, at: &Folders) -> Result<Summary> {
    let key = at.key();
    if let Some(g) = cfg.game(key) {
        refresh(cfg, g, &mut playclock::Cache::default())?;
    }
    let device = cfg.device.id.as_str();
    let own = own_path(cfg, at);
    let rdir = remote_dir(key);
    let mut seen = Vec::new();
    let mut own_in_cloud: Option<DeviceLog> = None;
    // Files this install wrote elsewhere, before the game's folders changed.
    let mut own_elsewhere: Vec<DeviceLog> = Vec::new();
    for (folder, dir) in at.read_dirs(KIND) {
        for e in store.list(&dir)?.iter().filter(|e| !e.is_dir) {
            let Some(stem) = e.name.strip_suffix(".json") else { continue };
            let path = join(&[&dir, &e.name]);
            if at.is_own(folder, stem, device) {
                let log = store.read(&path)?.and_then(|b| serde_json::from_slice::<DeviceLog>(&b).ok());
                match path == own {
                    true => own_in_cloud = log,
                    false => own_elsewhere.extend(log),
                }
                continue;
            }
            let name = at.local_name(folder, &e.name);
            let cache = rdir.join(&name);
            seen.push(name);
            if read_json::<CachedRemote>(&cache).is_some_and(|c| !e.tag.is_empty() && c.tag == e.tag) {
                continue;
            }
            if let Some(log) = store.read(&path)?.and_then(|b| serde_json::from_slice::<DeviceLog>(&b).ok()) {
                let cached = CachedRemote { tag: e.tag.clone(), folder: folder.to_string(), name: e.name.clone(), log };
                util::atomic_write(&cache, &serde_json::to_vec(&cached)?)?;
            }
        }
    }
    // Installs whose file is gone from the cloud (or another cloud now).
    if let Ok(rd) = std::fs::read_dir(&rdir) {
        for f in rd.flatten() {
            let name = f.file_name().to_string_lossy().to_string();
            if !seen.contains(&name) {
                let _ = std::fs::remove_file(f.path());
            }
        }
    }

    let mut local = load_local(key);
    let mut changed = false;
    for cloud in own_in_cloud.iter().chain(&own_elsewhere) {
        match &mut local {
            Some(l) => changed |= l.merge(cloud),
            None => {
                local = Some(cloud.clone());
                changed = true;
            }
        }
    }
    if let Some(l) = local.as_ref().filter(|_| changed) {
        save_local(key, l)?;
    }
    if local.as_ref().is_some_and(|l| l.has_time()) && local != own_in_cloud {
        upload(store, cfg, at)?;
    }
    Ok(summary(cfg, key))
}

/// Best-effort upload after a session; failures only go to the log.
pub fn upload_quietly(cfg: &AppConfig, key: &str, log: impl Fn(String)) {
    // Paused: the sessions stay on this device until a later upload.
    if crate::pause::is_paused() {
        return;
    }
    match crate::cloud::open(cfg) {
        Ok(Some(cloud)) => {
            // Where it goes is worked out now that the cloud can be asked.
            if let Err(e) = Folders::of(&cloud, key).and_then(|at| upload(cloud.files(), cfg, &at)) {
                log(format!("{key}: playtime upload failed: {e:#}"));
            }
        }
        Ok(None) => {}
        Err(e) => log(format!("{key}: playtime upload skipped: {e:#}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;
    use std::collections::HashSet;

    fn t0() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-11-01T00:00:00Z").unwrap().with_timezone(&Utc)
    }

    /// A session `h` hours after t0.
    fn session(h: i64, secs: u64, via: Via) -> Session {
        let start = t0() + Duration::hours(h);
        Session { start, end: start + Duration::seconds(secs as i64), secs, via, platform: None, line: None }
    }

    fn log(device: &str, baseline: Option<u64>, secs: &[u64]) -> DeviceLog {
        DeviceLog {
            version: 1,
            device: device.into(),
            device_name: device.to_uppercase(),
            steam_baseline: baseline.map(|m| SteamBaseline { minutes: m, account: "1".into(), appid: 1, imported_at: t0() }),
            sessions: secs.iter().enumerate().map(|(i, s)| session(i as i64, *s, Via::Steam)).collect(),
            clocks: Vec::new(),
            updated_at: t0(),
        }
    }

    fn clock(source: &str, account: &str, title: &str, secs: u64, at_h: i64) -> Clock {
        Clock { source: source.into(), account: account.into(), title: title.into(), secs, at: t0() + Duration::hours(at_h), last_played: None, only: None }
    }

    fn install(device: &str, log: DeviceLog) -> Install {
        Install { device: device.into(), log }
    }

    fn source(s: &Summary, name: &str) -> u64 {
        s.sources.iter().find(|x| x.source == name).map_or(0, |x| x.secs)
    }

    #[test]
    fn reads_shortcut_minutes_by_signed_appid() {
        let text = r#""UserLocalConfigStore" { "Software" { "Valve" { "Steam" { "apps" {
            "4079546474" { "BadgeData" "020000000816" }
            "-215420822" { "Playtime2wks" "988" "Playtime" "988" }
        } } } } }"#;
        assert_eq!(playclock::steam_shortcut_minutes(text, 4079546474), Some(988));
        assert_eq!(playclock::steam_shortcut_minutes(text, 123), None);
    }

    #[test]
    fn totals_add_up_over_devices() {
        // A: Steam's minutes 0.6 imported, then two sessions from Steam. B: one session.
        let s = summarize(&[install("a", log("a", Some(10), &[60, 120])), install("b", log("b", None, &[3600]))], "a");
        assert_eq!(s.total_secs, 600 + 180 + 3600);
        assert_eq!((source(&s, STEAM), source(&s, TRACKED)), (780, 3600));
        assert_eq!(s.devices.len(), 2);
        assert!(s.devices[0].this_device);
        // The imported minutes are Steam's, kept for the account: on no device.
        assert_eq!((s.devices[0].device.as_str(), s.devices[0].secs), ("a", 180));
        assert_eq!(s.devices[1].secs, 3600);
    }

    /// A clock the user said isn't the game's is out of the total, on every
    /// device's report of it; the sessions it counted are Ludonimbus's own.
    #[test]
    fn a_clock_left_out_counts_nothing() {
        let mut a = log("a", None, &[600]);
        let mut wrong = clock(STEAM, "42", "999", 7200, -1);
        wrong.only = Some(Via::Steam);
        a.clocks.push(wrong.clone());
        let mut b = log("b", None, &[]);
        b.clocks.push(clock(STEAM, "42", "999", 7300, 2));
        b.clocks.push(clock("ryujinx", "", "0100abcd", 1800, 0));
        let installs = [install("a", a), install("b", b)];
        let all = summarize(&installs, "a");
        let out = HashSet::from([clock_key(STEAM, "42", "999")]);
        let fixed = summarize_except(&installs, "a", &out);
        assert!(all.total_secs > fixed.total_secs);
        assert_eq!(source(&fixed, STEAM), 0);
        assert_eq!((source(&fixed, "ryujinx"), source(&fixed, TRACKED)), (1800, 600), "the session from Steam is Ludonimbus's own now");
        // A device's own clock is named with its device.
        let own = HashSet::from([clock_key("ryujinx", "@b", "0100abcd")]);
        assert_eq!(source(&summarize_except(&installs, "a", &own), "ryujinx"), 0);
    }

    #[test]
    fn an_account_clock_counts_once_over_devices() {
        // The same Steam game on two PCs of one account: each reads Steam's count.
        let mut a = log("a", None, &[]);
        a.clocks.push(clock(STEAM, "42", "813230", 3000, 0));
        let mut b = log("b", None, &[]);
        b.clocks.push(clock(STEAM, "42", "813230", 3600, 5));
        let s = summarize(&[install("a", a.clone()), install("b", b)], "a");
        assert_eq!(s.total_secs, 3600);
        assert!(s.devices.is_empty(), "Steam's count is the account's");
        // A plays 10 minutes after its read; Steam hasn't written it yet: it's added.
        a.sessions.push(session(1, 600, Via::Direct));
        let mut b = log("b", None, &[]);
        b.clocks.push(clock(STEAM, "42", "813230", 3000, 0));
        let s = summarize(&[install("a", a.clone()), install("b", b.clone())], "a");
        assert_eq!(s.total_secs, 3600);
        assert_eq!(s.devices[0].secs, 600);
        // Once Steam has counted it, A's newer read has it, and it isn't added again.
        a.clocks[0] = clock(STEAM, "42", "813230", 3600, 2);
        assert_eq!(summarize(&[install("a", a.clone()), install("b", b)], "a").total_secs, 3600);
        // Another account's count of the same game is another count.
        let mut c = log("c", None, &[]);
        c.clocks.push(clock(STEAM, "43", "813230", 100, 0));
        assert_eq!(summarize(&[install("a", a), install("c", c)], "a").total_secs, 3700);
    }

    #[test]
    fn device_clocks_add_up_and_cover_their_sessions() {
        // Ryujinx on two PCs: each keeps its own count, including what
        // Ludonimbus saw there (before the read) and the time before it.
        let mut a = log("a", None, &[]);
        a.sessions = vec![session(0, 1800, Via::Direct), session(3, 600, Via::Steam)];
        a.clocks.push(clock("ryujinx", "", "0100770008dd8000", 13478, 2));
        let mut b = log("b", None, &[]);
        b.clocks.push(clock("ryujinx", "", "0100770008dd8000", 3600, 0));
        let s = summarize(&[install("a", a), install("b", b)], "a");
        // A: the count, and the session after it was read.
        assert_eq!(s.total_secs, 13478 + 600 + 3600);
        assert_eq!(s.sources, vec![SourceTotal { source: "ryujinx".into(), name: "Ryujinx".into(), secs: 13478 + 600 + 3600 }]);
        assert_eq!((s.devices[0].secs, s.devices[1].secs), (13478 + 600, 3600));
    }

    #[test]
    fn a_device_that_goes_on_under_another_id_is_one_device() {
        let total = |list: Vec<Install>, own: &str| summarize(&each_device_once(list, own), own);
        // Its log, and what it wrote under the id it had before: the same sessions and readings, and one more since.
        let mut old = log("old", None, &[]);
        old.sessions = vec![session(0, 1800, Via::Direct), session(3, 600, Via::Steam)];
        old.clocks.push(clock("ryujinx", "", "0100770008dd8000", 13478, 4));
        let mut new = DeviceLog { device: "new".into(), updated_at: old.updated_at + Duration::hours(1), ..old.clone() };
        new.sessions.push(session(6, 300, Via::Steam));
        let s = total(vec![install("old", old.clone()), install("new", new.clone())], "new");
        assert_eq!(s.total_secs, 13478 + 300);
        assert_eq!((s.devices.len(), s.devices[0].device.as_str(), s.devices[0].this_device), (1, "new", true));
        // Seen from another device: under the id it wrote last.
        let mine = log("mine", None, &[60]);
        let s = total(vec![install("mine", mine), install("old", old.clone()), install("new", new.clone())], "mine");
        assert_eq!(s.total_secs, 13478 + 300 + 60);
        assert_eq!(s.devices.iter().map(|d| d.device.as_str()).collect::<Vec<_>>(), ["mine", "new"]);
        // Only an emulator's count, which Ludonimbus saw nothing of: the reading says it.
        let only = |id: &str| DeviceLog { sessions: Vec::new(), device: id.into(), ..old.clone() };
        assert_eq!(total(vec![install("old", only("old")), install("new", only("new"))], "new").total_secs, 13478);
        // Two devices that read the same count each for itself are two.
        let mut other = only("other");
        other.clocks[0].at += Duration::milliseconds(1);
        assert_eq!(total(vec![install("old", only("old")), install("other", other)], "old").total_secs, 2 * 13478);
    }

    #[test]
    fn never_less_than_what_ludonimbus_saw_through_the_platform() {
        // The emulator's data was reset: its count is lower than the sessions it ran.
        let mut a = log("a", None, &[]);
        a.sessions = vec![session(0, 3000, Via::Direct)];
        a.clocks.push(clock("cemu", "", "00050000101c9300", 60, 2));
        assert_eq!(summarize(&[install("a", a)], "a").total_secs, 3000);
    }

    #[test]
    fn a_shortcut_clock_counts_only_launches_from_steam() {
        let mut a = log("a", None, &[]);
        a.sessions = vec![session(0, 600, Via::Steam), session(1, 1200, Via::Direct)];
        a.clocks.push(Clock { only: Some(Via::Steam), ..clock(STEAM, "42", "4079546474", 77820, 0) });
        let s = summarize(&[install("a", a)], "a");
        // The session from Steam started after the read: Steam hasn't
        // written it yet, so it goes on Steam's count. The one started
        // outside Steam is Ludonimbus's own.
        assert_eq!(s.total_secs, 77820 + 600 + 1200);
        assert_eq!((source(&s, STEAM), source(&s, TRACKED)), (77820 + 600, 1200));
    }

    #[test]
    fn steams_count_says_which_sessions_it_started() {
        let vias = |sessions: &[Session]| sessions.iter().map(|s| s.via).collect::<Vec<_>>();
        use Via::{Direct, Steam};
        // Two short ones: Steam counted a minute less for each.
        let mut l = [session(0, 108, Direct), session(1, 108, Direct)];
        started_from_steam(&mut l, t0(), 120);
        assert_eq!(vias(&l), [Steam, Steam]);
        // What the wrapper's session explains is no other's, nor is the time its syncs took.
        let mut l = [session(0, 384, Direct), session(1, 3046, Steam)];
        started_from_steam(&mut l, t0(), 3120);
        assert_eq!(vias(&l), [Direct, Steam]);
        // Only what was played since the count was read can be in what it grew by.
        let mut l = [session(0, 3600, Direct), session(3, 1200, Direct)];
        started_from_steam(&mut l, t0() + Duration::hours(2), 3600);
        assert_eq!(vias(&l), [Direct, Steam]);
        // Nothing grew.
        let mut l = [session(0, 3600, Direct)];
        started_from_steam(&mut l, t0(), 0);
        assert_eq!(vias(&l), [Direct]);
    }

    #[test]
    fn a_sitting_seen_for_two_versions_counts_once() {
        let of = |sessions: Vec<Session>| DeviceLog { sessions, ..log("a", None, &[]) };
        let total = |list: &[(&str, DeviceLog)]| {
            let mut list: Vec<Install> = list.iter().map(|(d, l)| install(d, l.clone())).collect();
            each_sitting_once(&mut list);
            summarize(&list, "a").total_secs
        };
        let one = of(vec![session(0, 3600, Via::Direct)]);
        let mut seen_later = one.clone();
        seen_later.sessions[0].start += Duration::seconds(3);
        assert_eq!(total(&[("a", one.clone()), ("a", seen_later)]), 3600);
        // On two devices at the same time: two.
        assert_eq!(total(&[("a", one.clone()), ("b", one.clone())]), 7200);
        // A short one within a long one isn't the same.
        assert_eq!(total(&[("a", of(vec![session(0, 60, Via::Direct)])), ("a", one.clone())]), 3660);
        // The one a clock counts already stays, whichever comes first.
        let mut counted = one.clone();
        counted.clocks.push(clock("xbox", "x", "1", 7200, 2));
        assert_eq!(total(&[("a", one.clone()), ("a", counted.clone())]), 7200);
        assert_eq!(total(&[("a", counted), ("a", one)]), 7200);
    }

    #[test]
    fn a_baseline_and_the_live_count_of_the_same_shortcut_are_one() {
        let mut a = log("a", Some(60), &[600]);
        a.steam_baseline.as_mut().unwrap().appid = 4079546474;
        a.steam_baseline.as_mut().unwrap().account = "42".into();
        // Steam counted the session too, read an hour later.
        a.clocks.push(Clock { only: Some(Via::Steam), ..clock(STEAM, "42", "4079546474", 4200, 1) });
        assert_eq!(summarize(&[install("a", a.clone())], "a").total_secs, 4200);
        // An emulator count stands for the install: the imported minutes aren't added to it.
        a.clocks = vec![clock("cemu", "", "00050000101c9300", 9000, 1)];
        assert_eq!(summarize(&[install("a", a)], "a").total_secs, 9000);
    }

    #[test]
    fn installs_add_up_and_show_under_their_device() {
        let own = log("a", None, &[60]);
        let mut steam = log("b", Some(1), &[100]);
        steam.sessions[0].platform = Some("pc".into());
        let mut emu = log("b", None, &[1000, 2000]);
        for s in &mut emu.sessions {
            s.platform = Some("emu:ryujinx".into());
        }
        let s = summarize(&[install("a", own), install("a", log("a", None, &[5])), install("b", steam), install("b", emu)], "a");
        assert_eq!(s.total_secs, 60 + 5 + 60 + 100 + 3000);
        assert_eq!(s.devices.len(), 2);
        // This device's other install of the game is this device's time too.
        assert_eq!((s.devices[0].device.as_str(), s.devices[0].secs, s.devices[0].this_device), ("a", 65, true));
        assert_eq!((s.devices[1].device.as_str(), s.devices[1].secs), ("b", 3100));
        assert_eq!(s.sources.iter().map(|x| (x.source.as_str(), x.secs)).collect::<Vec<_>>(), vec![(TRACKED, 3065), (STEAM, 160)]);
    }

    #[test]
    fn sessions_from_before_read_and_stay_as_they_were() {
        let old = r#"{"start":"2026-11-01T00:00:00Z","end":"2026-11-01T00:10:00Z","secs":600,"via":"steam"}"#;
        let s: Session = serde_json::from_str(old).unwrap();
        assert_eq!((s.platform.as_deref(), s.line.as_deref()), (None, None));
        assert_eq!(serde_json::to_string(&s).unwrap(), old);
        // A log without clocks is written without them; one with them reads in 0.6's shape.
        let l = log("a", Some(5), &[60]);
        let text = serde_json::to_string(&l).unwrap();
        assert!(!text.contains("clocks"));
        let mut with = l.clone();
        with.clocks.push(clock(STEAM, "42", "1", 60, 0));
        let v: serde_json::Value = serde_json::to_value(&with).unwrap();
        assert_eq!(v["clocks"][0]["source"], "steam");
        assert!(v["clocks"][0].get("only").is_none());
        assert_eq!(serde_json::from_value::<DeviceLog>(v).unwrap(), with);
    }

    #[test]
    fn merge_keeps_each_session_once() {
        let mut a = log("a", None, &[60, 120]);
        let mut b = log("a", Some(5), &[60, 120, 30]);
        b.clocks.push(clock("cemu", "", "x", 100, 0));
        assert!(a.merge(&b));
        assert_eq!(a.sessions.len(), 3);
        assert_eq!(a.steam_baseline.as_ref().map(|b| b.minutes), Some(5));
        assert!(!a.merge(&b));
        // A copy with a smaller count doesn't take the larger one back.
        b.clocks[0].secs = 50;
        assert!(!a.merge(&b));
        assert_eq!(a.clocks[0].secs, 100);
        // The same count read again after the local file was lost: it was
        // first seen when the copy says.
        a.clocks[0].at = t0() + Duration::hours(9);
        b.clocks[0] = clock("cemu", "", "x", 100, 1);
        assert!(a.merge(&b));
        assert_eq!(a.clocks[0].at, t0() + Duration::hours(1));
    }

    fn reading(source: &str, title: &str, secs: u64) -> Reading {
        Reading {
            source: source.into(),
            account: if source == STEAM { "42".into() } else { String::new() },
            title: title.into(),
            secs,
            last_played: None,
            only: None,
        }
    }

    #[test]
    fn taking_readings() {
        let mut l = log("a", None, &[]);
        let now = t0() + Duration::hours(5);
        // Nothing counted, nothing recorded: nothing to keep.
        assert!(!l.take(vec![reading(STEAM, "1", 0)], now));
        assert!(l.clocks.is_empty());
        assert!(l.take(vec![reading(STEAM, "1", 600)], now));
        assert_eq!((l.clocks[0].secs, l.clocks[0].at), (600, now));
        // The same count read again changes nothing, not even when it was read.
        assert!(!l.take(vec![reading(STEAM, "1", 600)], now + Duration::hours(1)));
        assert_eq!(l.clocks[0].at, now);
        // The emulator's count can be read now: it stands for the install, Steam's goes.
        assert!(l.take(vec![reading("ryujinx", "t", 9000), reading(STEAM, "1", 660)], now));
        assert_eq!(l.clocks.iter().map(|c| c.source.as_str()).collect::<Vec<_>>(), vec!["ryujinx"]);
        // It can't be read for a while: it stays, and Steam's doesn't come back.
        assert!(!l.take(vec![reading(STEAM, "1", 700)], now));
        assert_eq!(l.clocks.len(), 1);
        assert!(!l.take(Vec::new(), now));
    }
}
