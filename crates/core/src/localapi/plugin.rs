//! Steam itself, through the Steam plugins (API 5; docs/steam-plugin.md,
//! "Steam Cloud through the plugin").
//!
//! The plugins run inside Steam and can read and change what Steam's own
//! settings say about a game (`SteamClient.Apps`): its Steam Cloud switch
//! and its launch options; and (API 7) set its artwork while Steam runs
//! ([`crate::steamart`]). Where Steam keeps the switch on disk isn't
//! documented, and Steam rewrites its files while it runs, so asking Steam
//! is the reliable way. The plugins are clients of the local API, so
//! Ludonimbus asks through a queue: a request waits here until a plugin's
//! next poll ([`poll`]) takes it; the plugin reads first (the switch is a
//! toggle, not a setter), changes only what differs, reads again and
//! answers with what Steam says now ([`done`]).
//!
//! A plugin also reports, on its own, what Steam says about the games
//! Steam installed that are in the library ([`report`]), whenever that
//! changes. Those reports are kept in `steam-plugin.json` in the data
//! folder, so that other programs (the launch wrapper) read them too
//! ([`fresh`]). While the plugin that sent one still polls, that is how it
//! is; with Steam closed (or the plugin gone), Steam's files count again,
//! once they are newer than what was said last ([`Heard`]).
//!
//! With every poll it also says which games Steam runs now (API 12,
//! [`Running`]): a game that starts without the launch wrapper is noticed by
//! that, whatever its program is called, and so is its end.
//!
//! A program that serves no API itself (the big screen) asks the plugins
//! through the one that does ([`super::client`]): what it can ask and what
//! comes back is the same.
//!
//! Older plugins never poll: they don't advertise anything, and everything
//! goes through Steam's files as before.

use super::lock;
use crate::config::{AppConfig, GameEntry};
use crate::{logger, notices, paths, steam, util};
use anyhow::{anyhow, bail, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};
use ts_rs::TS;

fn log(msg: impl AsRef<str>) {
    logger::log("steamplugin", msg);
}

/// A plugin that polled this long ago is still there (it polls every 2 s).
const CONNECTED: Duration = Duration::from_secs(10);
/// How often a plugin's last poll is written down for other programs.
const SEEN_WRITE_SECS: i64 = 20;
/// A plugin whose last poll written down is older than this is gone, and
/// its reports no longer count.
const SEEN_ALIVE_SECS: i64 = 60;
/// Plugins and reports not heard of for this long are dropped from the file.
const FORGET_SECS: i64 = 7 * 24 * 3600;
/// How long a request waits for a plugin to take it.
const TAKE_WAIT: Duration = Duration::from_secs(10);
/// How long a plugin has to answer a request it took (it waits up to 5 s for
/// Steam to show a change).
const ANSWER_WAIT: Duration = Duration::from_secs(25);
/// How long a plugin has to answer an artwork request it took: Steam takes
/// an image at once, and Steam's files are written when it doesn't
/// ([`crate::steamart`]), so the user isn't kept waiting long.
const ART_ANSWER_WAIT: Duration = Duration::from_secs(8);

/// What a plugin can do in Steam. Plugins before API 7 send only the first two.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(rename = "SteamPluginCaps")]
pub struct Caps {
    /// Read and turn a game's Steam Cloud switch.
    pub cloud: bool,
    /// Read and set a game's launch options while Steam runs.
    pub launch_options: bool,
    /// Set and clear a game's custom artwork while Steam runs
    /// (`SetCustomArtworkForApp`, `ClearCustomArtworkForApp`; API 7).
    pub artwork: bool,
    /// Set a shortcut's icon while Steam runs (`SetShortcutIcon`; API 7).
    pub shortcut_icon: bool,
    /// Read and change Steam's collections and favourites while Steam runs
    /// (`collectionStore`; API 8, [`crate::steamcollections`]).
    #[serde(default)]
    pub collections: bool,
    /// Add a non-Steam shortcut while Steam runs (`AddShortcut`; API 9).
    #[serde(default)]
    pub add_shortcut: bool,
    /// Rename a shortcut while Steam runs (`SetShortcutName`; API 10).
    #[serde(default)]
    pub shortcut_name: bool,
    /// Leave single collections and ★ Favorites out of Steam (API 13,
    /// [`crate::collections`]).
    #[serde(default)]
    pub collection_switches: bool,
}

impl Caps {
    /// `cloud,launchOptions,artwork,shortcutIcon,collections,addShortcut` as a plugin sends it.
    pub fn parse(s: &str) -> Caps {
        let has = |w: &str| s.split(',').any(|c| c.trim() == w);
        Caps {
            cloud: has("cloud"),
            launch_options: has("launchOptions"),
            artwork: has("artwork"),
            shortcut_icon: has("shortcutIcon"),
            collections: has("collections"),
            add_shortcut: has("addShortcut"),
            shortcut_name: has("shortcutName"),
            collection_switches: has("collectionSwitches"),
        }
    }

    fn or(self, o: Caps) -> Caps {
        Caps {
            cloud: self.cloud || o.cloud,
            launch_options: self.launch_options || o.launch_options,
            artwork: self.artwork || o.artwork,
            shortcut_icon: self.shortcut_icon || o.shortcut_icon,
            collections: self.collections || o.collections,
            add_shortcut: self.add_shortcut || o.add_shortcut,
            shortcut_name: self.shortcut_name || o.shortcut_name,
            collection_switches: self.collection_switches || o.collection_switches,
        }
    }
}

/// What Steam itself says about one game, as a plugin read it from the
/// game's app details.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppReport {
    /// The game has Steam Cloud at all (`bCloudAvailable`).
    pub available: bool,
    /// The account's switch for every game (`bCloudEnabledForAccount`).
    pub account_enabled: bool,
    /// The game's own switch (`bCloudEnabledForApp`).
    pub app_enabled: bool,
    /// How Steam Cloud stands with the game (`eCloudStatus`): 3 synchronized,
    /// 4 checking, 5 out of sync, 6 uploading, 7 downloading, 8 failed,
    /// 9 conflict, 10 pending elsewhere; 0–2 say nothing.
    pub status: Option<u32>,
    /// The game's launch options (`strLaunchOptions`); `None` when the
    /// plugin couldn't read them.
    pub launch_options: Option<String>,
    /// The plugin run that read it.
    #[serde(default)]
    pub session: String,
    pub at: DateTime<Utc>,
}

impl AppReport {
    /// Steam Cloud syncs the game's saves.
    pub fn on(&self) -> bool {
        self.available && self.account_enabled && self.app_enabled
    }

    /// Whether Steam is done syncing the game with Steam Cloud, when the
    /// status says so either way.
    pub fn synced(&self) -> Option<bool> {
        match self.status {
            Some(3) => Some(true),
            Some(4..=10) => Some(false),
            _ => None,
        }
    }

    /// The same content (who read it and when aside).
    fn same(&self, o: &AppReport) -> bool {
        (self.available, self.account_enabled, self.app_enabled, self.status, &self.launch_options)
            == (o.available, o.account_enabled, o.app_enabled, o.status, &o.launch_options)
    }

    /// From the query of a report or an answer: `available`, `accountEnabled`,
    /// `appEnabled` (1 or 0), `status`, `launchOptions` (escaped; absent when
    /// unknown). `None` when the switches are missing.
    pub(crate) fn from_query(q: impl Fn(&str) -> Option<String>, session: &str) -> Option<AppReport> {
        let flag = |name: &str| q(name).map(|v| v == "1" || v == "true");
        Some(AppReport {
            available: flag("available")?,
            account_enabled: flag("accountEnabled")?,
            app_enabled: flag("appEnabled")?,
            status: q("status").and_then(|s| s.parse().ok()),
            launch_options: q("launchOptions"),
            session: session.to_string(),
            at: Utc::now(),
        })
    }
}

// ---------------------------------------------------------------------------
// steam-plugin.json: what other programs read

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SeenPlugin {
    kind: String,
    version: String,
    caps: Caps,
    account: Option<String>,
    seen_at: DateTime<Utc>,
    /// The games Steam runs, as it said last (API 12).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    running: Option<Vec<u32>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Seen {
    /// By session.
    #[serde(default)]
    plugins: BTreeMap<String, SeenPlugin>,
    /// By `<account>/<appid>`.
    #[serde(default)]
    apps: BTreeMap<String, AppReport>,
}

fn seen_file() -> PathBuf {
    paths::data_dir().join("steam-plugin.json")
}

/// What the file holds; nothing when there is none, or nobody can make sense
/// of it (each write replaces it whole). Fails when it is there and can't be
/// read just now: what it holds isn't known then, and nothing is written over
/// it.
fn read_seen() -> std::io::Result<Seen> {
    match std::fs::read(seen_file()) {
        Ok(b) => Ok(serde_json::from_slice(&b).unwrap_or_default()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Seen::default()),
        Err(e) => Err(e),
    }
}

/// `false` when it couldn't be written.
fn write_seen(seen: &mut Seen) -> bool {
    let now = Utc::now();
    seen.plugins.retain(|_, p| (now - p.seen_at).num_seconds() < FORGET_SECS);
    let sessions: Vec<String> = seen.plugins.keys().cloned().collect();
    seen.apps.retain(|_, r| sessions.contains(&r.session));
    let written = serde_json::to_vec_pretty(&seen).map_err(anyhow::Error::from).and_then(|bytes| util::atomic_write(&seen_file(), &bytes));
    if let Err(e) = &written {
        log(format!("couldn't write steam-plugin.json: {e:#}"));
    }
    written.is_ok()
}

fn app_key(account: &str, appid: u32) -> String {
    format!("{account}/{appid}")
}

/// What Steam itself said last about a game, through a plugin.
#[derive(Debug, Clone, PartialEq)]
pub struct Heard {
    pub report: AppReport,
    /// The plugin that said it still polls: that is how it is now. Without
    /// it (Steam closed, or the plugin gone) that is how it was when it was
    /// first said ([`AppReport::at`]).
    pub live: bool,
}

/// What the plugins said about games, read once for any number of them;
/// `None`: it can't be read just now ([`Reports::unread`]).
pub struct Reports(Option<Seen>);

impl Reports {
    pub fn load() -> Reports {
        Reports(read_seen().ok())
    }

    /// What plugins said is there, but can't be read just now. It isn't known
    /// then whether any said something about a game.
    pub fn unread(&self) -> bool {
        self.0.is_none()
    }

    /// What was said last about the game `appid` of `account`; `None` when
    /// no plugin of the last days did ([`FORGET_SECS`]).
    pub fn heard(&self, account: &str, appid: u32) -> Option<Heard> {
        let seen = self.0.as_ref()?;
        let report = seen.apps.get(&app_key(account, appid))?.clone();
        let live = seen.plugins.get(&report.session).is_some_and(|p| (Utc::now() - p.seen_at).num_seconds() < SEEN_ALIVE_SECS);
        Some(Heard { report, live })
    }
}

/// What a plugin that still polls last said about the game `appid` of
/// `account`; `None` without one (no plugin, Steam closed, an older
/// plugin): then Steam's files count.
pub fn fresh(account: &str, appid: u32) -> Option<AppReport> {
    Reports::load().heard(account, appid).filter(|h| h.live).map(|h| h.report)
}

// ---------------------------------------------------------------------------
// What Steam runs

/// The games Steam runs now, as the plugins that still poll say: the ones
/// polling this process, else (in another program) what they said last to
/// the one serving the local API.
#[derive(Debug, Clone, Default)]
pub struct Running {
    /// By the account signed in.
    by_account: Vec<(String, Vec<u32>)>,
}

impl Running {
    pub fn load() -> Running {
        let hub = lock(&shared().hub);
        // Plugins poll this process (or did until now): what they say here
        // is all there is. One that stopped left nothing to go by.
        if !hub.live.is_empty() {
            let now = Instant::now();
            return Running::of(hub.live.values().filter(|l| now.duration_since(l.last) < CONNECTED).map(|l| (l.account.clone(), l.running.clone())));
        }
        drop(hub);
        Running::in_file(&read_seen().unwrap_or_default(), Utc::now())
    }

    fn in_file(seen: &Seen, now: DateTime<Utc>) -> Running {
        let alive = seen.plugins.values().filter(|p| (now - p.seen_at).num_seconds() < SEEN_ALIVE_SECS);
        Running::of(alive.map(|p| (p.account.clone(), p.running.clone())))
    }

    fn of(plugins: impl Iterator<Item = (Option<String>, Option<Vec<u32>>)>) -> Running {
        Running { by_account: plugins.filter_map(|(account, running)| Some((account?, running?))).collect() }
    }

    /// Some plugin says what Steam runs.
    pub fn says_something(&self) -> bool {
        !self.by_account.is_empty()
    }

    /// Whether Steam runs the game; `None`: it isn't in Steam, or no plugin
    /// signed in to its account says.
    pub fn says(&self, g: &GameEntry) -> Option<bool> {
        let shortcut = g.steam.as_ref().map(|l| (&l.account, l.appid));
        let store = g.store.as_ref().map(|l| (&l.account, l.appid));
        shortcut
            .into_iter()
            .chain(store)
            .flat_map(|(account, appid)| self.by_account.iter().filter(move |(a, _)| a == account).map(move |(_, apps)| apps.contains(&appid)))
            .reduce(|a, b| a || b)
    }
}

// ---------------------------------------------------------------------------
// The queue (this process: the one serving the local API)

/// What Ludonimbus asks a plugin to do with a game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Want {
    /// Read what Steam says now.
    Read,
    /// Turn its Steam Cloud switch on or off (read first, toggle if needed).
    Cloud(bool),
    /// Set its launch options (`""`: none).
    LaunchOptions(String),
    /// Use an image as its custom artwork of one of Steam's asset types
    /// (`ELibraryAssetType`, [`crate::steamart::asset_type`]). The plugin
    /// fetches the image with [`image`] (API 7).
    Artwork { asset: u32, image: PathBuf },
    /// Clear its custom artwork of one asset type: Steam's own shows again (API 7).
    ClearArtwork { asset: u32 },
    /// Point a shortcut's icon at an image (`""`: Steam's default; API 7).
    ShortcutIcon(String),
    /// Add a non-Steam shortcut (the request's appid is 0): the answer
    /// carries the appid Steam gave it (API 9).
    AddShortcut { name: String, exe: String, start_dir: String, launch_options: String },
    /// Rename a shortcut (its appid stays; API 10).
    ShortcutName(String),
}

struct Ask {
    id: u64,
    account: String,
    appid: u32,
    want: Want,
    queued: Instant,
}

/// A request a plugin took and hasn't answered yet.
#[derive(Clone)]
struct Taken {
    at: Instant,
    account: String,
    appid: u32,
    /// The plugin run that took it.
    session: String,
    /// The image of an artwork request, for [`image`].
    image: Option<PathBuf>,
}

/// A plugin's answer to a request.
pub(crate) struct Answer {
    ok: bool,
    error: Option<String>,
    pub(crate) report: Option<AppReport>,
    /// The appid of a shortcut it added.
    pub(crate) appid: Option<u32>,
}

struct Live {
    caps: Caps,
    account: Option<String>,
    last: Instant,
    /// How its sync of the collections stood at its last poll.
    collections: Option<String>,
    /// The collections that are off and in Steam all the same ([`left`]).
    left: Vec<String>,
    /// The games Steam runs, when it says (API 12).
    running: Option<Vec<u32>>,
}

#[derive(Default)]
struct Hub {
    next: u64,
    waiting: Vec<Ask>,
    /// Taken by a plugin, not answered yet.
    taken: HashMap<u64, Taken>,
    answers: HashMap<u64, Answer>,
    /// The plugins polling this process, by session.
    live: HashMap<String, Live>,
    /// When each session's last poll was written down.
    written: HashMap<String, Instant>,
    /// What plugins reported that isn't written down yet, by game
    /// ([`app_key`]): steam-plugin.json couldn't be read or written just then.
    /// The next poll does.
    unwritten: BTreeMap<String, AppReport>,
}

impl Hub {
    /// Put what isn't written down yet into `seen`; `false` when it says so
    /// already.
    fn reports_into(&self, seen: &mut Seen) -> bool {
        let mut new = false;
        for (key, report) in &self.unwritten {
            if seen.apps.get(key).is_some_and(|r| r.session == report.session && r.same(report)) {
                continue;
            }
            // The plugin that sent it was there then (also before its first
            // poll was written down).
            let plugin = seen.plugins.entry(report.session.clone()).or_default();
            plugin.seen_at = plugin.seen_at.max(report.at);
            seen.apps.insert(key.clone(), report.clone());
            new = true;
        }
        new
    }

    /// Write down what isn't yet, once `read` gives what the file holds. While
    /// it can't be read, or `write` fails, it waits: written over, what is
    /// known of every other game would be gone.
    fn write_reports(&mut self, read: impl FnOnce() -> std::io::Result<Seen>, write: impl FnOnce(&mut Seen) -> bool) {
        match read() {
            Ok(mut seen) => {
                if !self.reports_into(&mut seen) || write(&mut seen) {
                    self.unwritten.clear();
                }
            }
            Err(e) => log(format!("steam-plugin.json can't be read just now, so what Steam says is written down later: {e}")),
        }
    }
}

struct Shared {
    hub: Mutex<Hub>,
    changed: Condvar,
}

fn shared() -> &'static Shared {
    static S: OnceLock<Shared> = OnceLock::new();
    S.get_or_init(|| Shared { hub: Mutex::new(Hub::default()), changed: Condvar::new() })
}

/// What a plugin says about itself when it polls.
#[derive(Debug, Clone, Default)]
pub struct Hello {
    pub session: String,
    pub kind: String,
    pub version: String,
    pub caps: Caps,
    /// The Steam account signed in (the `userdata` folder name), as the
    /// plugin read it; it may not know (`None`, `""`) or be wrong (`"0"`).
    pub account: Option<String>,
    /// How its sync of the collections stands (API 8,
    /// [`crate::steamcollections`]): `wait`, `ok`, `err:<why>`…; written to
    /// the log when it changes.
    pub collections: Option<String>,
    /// The games Steam runs now (API 12, [`Running`]); `None`: it doesn't say.
    pub running: Option<Vec<u32>>,
    /// The last notice it showed (API 12, [`crate::notices`]); `None`: it
    /// shows none.
    pub notice: Option<u64>,
}

/// The account a plugin works for: the one it says, when that is one (never
/// 0); else the one Steam itself says is signed in (`steam_says`), when it
/// does. `None`: nobody knows.
fn known_account(said: Option<&str>, steam_says: impl FnOnce() -> Option<String>) -> Option<String> {
    said.and_then(steam::account_id).or_else(steam_says)
}

/// Tests: who Steam says is signed in, instead of asking it (`""`: nobody).
static PRETEND_SIGNED_IN: Mutex<Option<String>> = Mutex::new(None);

#[doc(hidden)]
pub fn pretend_signed_in(account: &str) {
    *lock(&PRETEND_SIGNED_IN) = Some(account.to_string());
}

/// Who Steam says is signed in here ([`steam::signed_in_account`]).
fn signed_in(cfg: Option<&AppConfig>) -> Option<String> {
    if let Some(a) = lock(&PRETEND_SIGNED_IN).clone() {
        return steam::account_id(&a);
    }
    steam::signed_in_account(cfg.and_then(steam::root).as_deref())
}

/// A plugin polls: it is connected, takes the requests for its account, and
/// learns which games to report. `resend`: this process hasn't heard from
/// this plugin run before, so it should send its reports again (they may
/// have changed while Ludonimbus wasn't listening).
pub(crate) fn poll(hello: Hello, cfg: Option<&AppConfig>) -> Value {
    // A plugin that doesn't know its account (or says 0, as one did while
    // Steam's page wasn't ready): the one Steam says is signed in.
    let said = hello.account.clone();
    let account = known_account(said.as_deref(), || signed_in(cfg));
    let hello = Hello { account, ..hello };
    let s = shared();
    let mut hub = lock(&s.hub);
    let now = Instant::now();
    let left = hub.live.get(&hello.session).map(|l| l.left.clone()).unwrap_or_default();
    let live =
        Live { caps: hello.caps, account: hello.account.clone(), last: now, collections: hello.collections.clone(), left, running: hello.running.clone() };
    let before = hub.live.insert(hello.session.clone(), live);
    let resend = before.is_none();
    // What Steam runs changed: other programs read it at once, and the
    // panels show it.
    let told = hello.running.is_some() && before.as_ref().is_none_or(|b| b.running != hello.running);
    let runs = hello.running.as_ref().is_some_and(|r| !r.is_empty());
    if before.as_ref().is_some_and(|b| b.account != hello.account) {
        log(format!("{} plugin {}: account now {:?}", hello.kind, hello.session, hello.account));
    }
    if let Some(cs) = hello.collections.as_deref().filter(|cs| before.as_ref().map(|b| b.collections.as_deref()) != Some(Some(*cs))) {
        log(format!("{} plugin {}: collections {cs}", hello.kind, hello.session));
    }
    hub.live.retain(|_, l| now.duration_since(l.last) < Duration::from_secs(600));
    // Written down for other programs now and then: when it is new, and while
    // they have reports of it to go by.
    let due = hub.written.get(&hello.session).is_none_or(|t| now.duration_since(*t).as_secs() as i64 >= SEEN_WRITE_SECS);
    let seen = (due || told || !hub.unwritten.is_empty()).then(read_seen);
    if let Some(Err(_)) = &seen {
        // It can't be read just now: the next poll writes it down.
        hub.written.remove(&hello.session);
    }
    if let Some(Ok(mut seen)) = seen {
        hub.written.insert(hello.session.clone(), now);
        let reported = hub.reports_into(&mut seen);
        let mut written = true;
        if told || runs || reported || !seen.plugins.contains_key(&hello.session) || seen.apps.values().any(|r| r.session == hello.session) {
            let plugin = SeenPlugin {
                kind: hello.kind.clone(),
                version: hello.version.clone(),
                caps: hello.caps,
                account: hello.account.clone(),
                seen_at: Utc::now(),
                running: hello.running.clone(),
            };
            seen.plugins.insert(hello.session.clone(), plugin);
            written = write_seen(&mut seen);
        }
        if written {
            hub.unwritten.clear();
        }
    }
    if told && !resend {
        log(format!("{} plugin {}: Steam runs {:?}", hello.kind, hello.session, hello.running.as_deref().unwrap_or_default()));
    }
    if resend {
        let steam_says = if said.as_deref().and_then(steam::account_id) == hello.account { String::new() } else { format!(", Steam says {:?}", hello.account) };
        log(format!("{} plugin {} connected ({:?}, account {:?}{steam_says})", hello.kind, hello.version, hello.caps, said));
    }
    let (take, keep): (Vec<Ask>, Vec<Ask>) =
        std::mem::take(&mut hub.waiting).into_iter().partition(|a| takes_for(hello.account.as_deref(), a) && can(hello.caps, &a.want));
    hub.waiting = keep;
    let requests: Vec<Value> = take
        .iter()
        .map(|a| {
            let mut v = json!({ "id": a.id, "appid": a.appid, "account": a.account });
            match &a.want {
                Want::Read => v["kind"] = json!("read"),
                Want::Cloud(on) => {
                    v["kind"] = json!("cloud");
                    v["on"] = json!(on);
                }
                Want::LaunchOptions(o) => {
                    v["kind"] = json!("launchOptions");
                    v["value"] = json!(o);
                }
                Want::Artwork { asset, .. } => {
                    v["kind"] = json!("artwork");
                    v["asset"] = json!(asset);
                }
                Want::ClearArtwork { asset } => {
                    v["kind"] = json!("clearArtwork");
                    v["asset"] = json!(asset);
                }
                Want::ShortcutIcon(path) => {
                    v["kind"] = json!("shortcutIcon");
                    v["path"] = json!(path);
                }
                Want::ShortcutName(name) => {
                    v["kind"] = json!("shortcutName");
                    v["name"] = json!(name);
                }
                Want::AddShortcut { name, exe, start_dir, launch_options } => {
                    v["kind"] = json!("addShortcut");
                    v["name"] = json!(name);
                    v["exe"] = json!(exe);
                    v["startDir"] = json!(start_dir);
                    v["launchOptions"] = json!(launch_options);
                }
            }
            v
        })
        .collect();
    for a in &take {
        let image = match &a.want {
            Want::Artwork { image, .. } => Some(image.clone()),
            _ => None,
        };
        hub.taken.insert(a.id, Taken { at: now, account: a.account.clone(), appid: a.appid, session: hello.session.clone(), image });
    }
    drop(hub);
    if !take.is_empty() {
        s.changed.notify_all();
    }
    if told {
        super::changes::notify();
    }
    // The games whose settings it reports: the ones Steam installed, and the
    // shortcuts that go through the wrapper (Linux, where that is in their
    // launch options).
    let mine = |account: &str| hello.account.as_deref().is_none_or(|a| a == account);
    let watch: Vec<u32> = cfg
        .map(|c| {
            let store = c.games.iter().filter_map(|g| g.store.as_ref()).filter(|l| mine(&l.account)).map(|l| l.appid);
            let shortcuts = c.games.iter().filter_map(|g| g.steam.as_ref()).filter(|l| !cfg!(windows) && l.enabled && mine(&l.account)).map(|l| l.appid);
            store.chain(shortcuts).collect()
        })
        .unwrap_or_default();
    let mut body = json!({ "requests": requests, "watch": watch, "resend": resend, "apiVersion": super::API_VERSION });
    if let Some(shown) = hello.notice {
        body["notices"] = json!(notices::waiting(shown));
    }
    body
}

/// Whether a plugin signed in to `plugin` takes a request: the requests for
/// its account; when it doesn't know its account, all of them but artwork,
/// which Steam sets for the user signed in.
fn takes_for(plugin: Option<&str>, a: &Ask) -> bool {
    match plugin {
        Some(acc) => acc == a.account,
        None => !matches!(a.want, Want::Artwork { .. } | Want::ClearArtwork { .. } | Want::ShortcutIcon(_) | Want::ShortcutName(_) | Want::AddShortcut { .. }),
    }
}

/// Whether a plugin that can do `caps` takes a request: an older plugin
/// never gets one it doesn't know.
fn can(caps: Caps, want: &Want) -> bool {
    match want {
        Want::Read | Want::Cloud(_) => caps.cloud,
        Want::LaunchOptions(_) => caps.launch_options,
        Want::Artwork { .. } | Want::ClearArtwork { .. } => caps.artwork,
        Want::ShortcutIcon(_) => caps.shortcut_icon,
        Want::AddShortcut { .. } => caps.add_shortcut,
        Want::ShortcutName(_) => caps.shortcut_name,
    }
}

/// The account the polls of plugin run `session` work for ([`poll`]).
pub(crate) fn session_account(session: &str) -> Option<String> {
    lock(&shared().hub).live.get(session).and_then(|l| l.account.clone())
}

/// What plugin run `session` can do; nothing before its first poll.
pub(crate) fn session_caps(session: &str) -> Caps {
    lock(&shared().hub).live.get(session).map(|l| l.caps).unwrap_or_default()
}

/// The image of artwork request `id`, for the plugin run `session` that
/// took it and hasn't answered yet; `None` for any other request.
pub(crate) fn image(id: u64, session: &str) -> Option<PathBuf> {
    let hub = lock(&shared().hub);
    hub.taken.get(&id).filter(|t| t.session == session).and_then(|t| t.image.clone())
}

/// A plugin says what Steam says about a game now (on its own, or with an
/// answer). Written down when it changed ([`Hub::write_reports`]).
pub(crate) fn report(account: &str, appid: u32, report: AppReport) {
    let mut hub = lock(&shared().hub);
    hub.unwritten.insert(app_key(account, appid), report);
    hub.write_reports(read_seen, write_seen);
}

/// A plugin answers request `id`, with what Steam says about the game
/// afterwards. Unknown ids (timed out) are ignored.
pub(crate) fn done(id: u64, ok: bool, error: Option<String>, with: Option<AppReport>, added: Option<u32>) {
    let s = shared();
    let Some(Taken { account, appid, .. }) = lock(&s.hub).taken.get(&id).cloned() else { return };
    if let Some(r) = &with {
        report(&account, appid, r.clone());
    }
    let mut hub = lock(&s.hub);
    if hub.taken.remove(&id).is_none() {
        return;
    }
    hub.answers.insert(id, Answer { ok, error, report: with, appid: added });
    drop(hub);
    s.changed.notify_all();
}

/// What a plugin connected to Ludonimbus can do for the games of `account`;
/// `None` when none is (none polled in the last seconds, or one signed in to
/// another account).
pub fn connected(account: &str) -> Option<Caps> {
    connected_here(account).or_else(|| remote::caps(account).connected)
}

/// [`connected`], of the plugins that poll this process.
pub(crate) fn connected_here(account: &str) -> Option<Caps> {
    live_caps(|a| a.is_none_or(|a| a == account)).filter(|c| c.cloud)
}

/// What the plugins connected to Ludonimbus and signed in to `account` (they
/// said so) can do together, whatever that is; `None` when none is. Artwork
/// goes only to these: Steam sets it for the user signed in.
pub fn connected_caps(account: &str) -> Option<Caps> {
    caps_here(account).or_else(|| remote::caps(account).signed_in)
}

/// [`connected_caps`], of the plugins that poll this process.
pub(crate) fn caps_here(account: &str) -> Option<Caps> {
    live_caps(|a| a == Some(account))
}

/// Plugin run `session` found these collections in Steam though they are
/// off: with games in them that aren't the library's, so it left them there.
pub(crate) fn set_left(session: &str, names: Vec<String>) {
    if let Some(l) = lock(&shared().hub).live.get_mut(session) {
        l.left = names;
    }
}

/// The collections that are off ([`crate::collections`]) and in `account`'s
/// Steam all the same, by name, as the plugins connected here say.
pub fn left(account: &str) -> Vec<String> {
    let mut out = left_here(account);
    if caps_here(account).is_none() {
        out = remote::caps(account).left;
    }
    out.sort();
    out.dedup();
    out
}

/// [`left`], of the plugins that poll this process.
pub(crate) fn left_here(account: &str) -> Vec<String> {
    let now = Instant::now();
    let hub = lock(&shared().hub);
    let mine = hub.live.values().filter(|l| now.duration_since(l.last) < CONNECTED && l.account.as_deref() == Some(account));
    mine.flat_map(|l| l.left.clone()).collect()
}

/// Plugins poll this process: it serves the API they know.
fn polled_here() -> bool {
    let now = Instant::now();
    lock(&shared().hub).live.values().any(|l| now.duration_since(l.last) < CONNECTED)
}

/// The plugins that poll another program here (the background service, while
/// the big screen runs): asked through its API.
mod remote {
    use super::*;
    use crate::localapi::client::{escape, Client};

    #[derive(Debug, Clone, Default, Deserialize)]
    #[serde(rename_all = "camelCase", default)]
    pub(super) struct RemoteCaps {
        pub(super) connected: Option<Caps>,
        pub(super) signed_in: Option<Caps>,
        pub(super) left: Vec<String>,
    }

    /// How long what they can do is taken for granted.
    const KNOWN_FOR: Duration = Duration::from_secs(2);

    /// What they can do for `account`; nothing without such a program.
    pub(super) fn caps(account: &str) -> RemoteCaps {
        static KNOWN: Mutex<Option<(Instant, String, RemoteCaps)>> = Mutex::new(None);
        let mut known = lock(&KNOWN);
        if let Some((at, a, caps)) = known.as_ref() {
            if a == account && at.elapsed() < KNOWN_FOR {
                return caps.clone();
            }
        }
        let caps: RemoteCaps = Client::other()
            .and_then(|c| c.get(&format!("/v1/steam/plugin/caps?account={}", escape(account)), Duration::from_secs(3)).ok())
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default();
        *known = Some((Instant::now(), account.to_string(), caps.clone()));
        caps
    }

    /// Ask them; `None` without such a program.
    pub(super) fn ask(account: &str, appid: u32, want: &Want, answer_wait: Duration) -> Option<Result<Answer>> {
        let client = Client::other()?;
        Some((|| {
            let want = escape(&serde_json::to_string(want)?);
            let path = format!("/v1/steam/plugin/ask?account={}&appid={appid}&wait={}&want={want}", escape(account), answer_wait.as_secs());
            let v = client.post(&path, TAKE_WAIT + answer_wait + Duration::from_secs(5))?;
            Ok(Answer {
                ok: true,
                error: None,
                report: serde_json::from_value(v["report"].clone()).ok(),
                appid: serde_json::from_value(v["appid"].clone()).ok(),
            })
        })())
    }
}

fn live_caps(account: impl Fn(Option<&str>) -> bool) -> Option<Caps> {
    let hub = lock(&shared().hub);
    let now = Instant::now();
    hub.live.values().filter(|l| now.duration_since(l.last) < CONNECTED && account(l.account.as_deref())).map(|l| l.caps).reduce(Caps::or)
}

/// Ask a plugin to do `want` with the game `appid` of `account`, and wait
/// for its answer: what Steam says afterwards.
pub fn ask(account: &str, appid: u32, want: Want) -> Result<AppReport> {
    exchange(account, appid, want, ANSWER_WAIT)?
        .ok_or_else(|| anyhow!(crate::tr!("Steam 插件没有说 Steam 现在的设置", "The Steam plugin didn't say what Steam's settings are now")))
}

/// Ask a plugin to do `want` with the game `appid` of `account` and wait
/// until it says it is done: an artwork request, answered without what
/// Steam says about the game.
pub fn ask_done(account: &str, appid: u32, want: Want) -> Result<()> {
    exchange(account, appid, want, ANSWER_WAIT).map(|_| ())
}

/// [`ask_done`] for artwork: a plugin that took it has [`ART_ANSWER_WAIT`]
/// to answer.
pub fn ask_art(account: &str, appid: u32, want: Want) -> Result<()> {
    exchange(account, appid, want, ART_ANSWER_WAIT).map(|_| ())
}

/// A plugin signed in to `account` can rename shortcuts while Steam runs.
pub fn can_rename_shortcut(account: &str) -> bool {
    connected_caps(account).is_some_and(|c| c.shortcut_name)
}

/// Rename a shortcut of `account` through a plugin, while Steam runs.
pub fn rename_shortcut(account: &str, appid: u32, name: &str) -> Result<()> {
    exchange(account, appid, Want::ShortcutName(name.into()), ART_ANSWER_WAIT).map(|_| ())
}

/// A plugin signed in to `account` can add shortcuts while Steam runs.
pub fn can_add_shortcut(account: &str) -> bool {
    connected_caps(account).is_some_and(|c| c.add_shortcut)
}

/// Add a non-Steam shortcut to `account` through a plugin, while Steam
/// runs: the appid Steam gave it.
pub fn add_shortcut(account: &str, name: &str, exe: &str, start_dir: &str, launch_options: &str) -> Result<u32> {
    let want = Want::AddShortcut { name: name.into(), exe: exe.into(), start_dir: start_dir.into(), launch_options: launch_options.into() };
    exchange_answer(account, 0, want, ANSWER_WAIT)?
        .appid
        .filter(|a| *a != 0)
        .ok_or_else(|| anyhow!(crate::tr!("Steam 插件没有说新快捷方式的编号", "The Steam plugin didn't say the new shortcut's number")))
}

/// Queue `want` for a plugin and wait for its answer, with what Steam says
/// about the game afterwards when the plugin sent that.
fn exchange(account: &str, appid: u32, want: Want, answer_wait: Duration) -> Result<Option<AppReport>> {
    exchange_answer(account, appid, want, answer_wait).map(|a| a.report)
}

/// Queue `want` and wait for the plugin's whole answer; through the program
/// the plugins poll, when that is another one.
fn exchange_answer(account: &str, appid: u32, want: Want, answer_wait: Duration) -> Result<Answer> {
    if !polled_here() {
        if let Some(answer) = remote::ask(account, appid, &want, answer_wait) {
            return answer;
        }
    }
    exchange_here(account, appid, want, answer_wait)
}

/// The longest another program may let a plugin take to answer.
const ANSWER_WAIT_MAX: Duration = Duration::from_secs(40);

/// [`exchange_answer`] of the plugins that poll this process.
pub(crate) fn exchange_here(account: &str, appid: u32, want: Want, answer_wait: Duration) -> Result<Answer> {
    let answer_wait = answer_wait.min(ANSWER_WAIT_MAX);
    let s = shared();
    let mut hub = lock(&s.hub);
    hub.next += 1;
    let id = hub.next;
    hub.waiting.push(Ask { id, account: account.to_string(), appid, want: want.clone(), queued: Instant::now() });
    loop {
        if let Some(a) = hub.answers.remove(&id) {
            drop(hub);
            if !a.ok {
                bail!(crate::tr!(
                    "Steam 插件没能完成：{}",
                    "The Steam plugin couldn't do it: {}",
                    a.error.unwrap_or_else(|| crate::tr!("没有说明原因", "no reason given"))
                ));
            }
            return Ok(a);
        }
        let now = Instant::now();
        let late = match hub.taken.get(&id) {
            Some(t) => now.duration_since(t.at) > answer_wait,
            None => hub.waiting.iter().find(|a| a.id == id).is_none_or(|a| now.duration_since(a.queued) > TAKE_WAIT),
        };
        if late {
            let asked = Ask { id, account: account.to_string(), appid, want: want.clone(), queued: now };
            let why = unanswered(&hub.live, now, &asked, hub.taken.contains_key(&id));
            let plugins = hub
                .live
                .iter()
                .map(|(session, l)| format!("{session} {:?} {:?} {}s ago", l.account, l.caps, now.duration_since(l.last).as_secs()))
                .collect::<Vec<_>>()
                .join("; ");
            hub.waiting.retain(|a| a.id != id);
            hub.taken.remove(&id);
            drop(hub);
            log(format!("{account}/{appid}: no answer from the Steam plugin to {want:?}: {why:?} (plugins: {plugins})"));
            bail!(why.message());
        }
        hub = s.changed.wait_timeout(hub, Duration::from_millis(250)).unwrap_or_else(|e| e.into_inner()).0;
    }
}

/// Why a request got no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unanswered {
    /// No plugin polled in the last seconds: Steam is closed, the plugin is
    /// off, or it is one that never polls.
    NoPlugin,
    /// The plugins polling are signed in to other accounts.
    OtherAccount,
    /// The plugins polling don't know their account, and this needs it
    /// (artwork, which Steam sets for the user signed in).
    UnknownAccount,
    /// The plugins of the account can't do this (older ones).
    CantDo,
    /// A plugin that can polls, and didn't take it in time (busy).
    NotTaken,
    /// A plugin took it and didn't answer in time.
    NoAnswer,
}

impl Unanswered {
    fn message(self) -> String {
        match self {
            Unanswered::NoPlugin => crate::tr!(
                "没有 Steam 插件连着 Ludonimbus。请确认 Steam 开着、插件已启用，再试一次",
                "No Steam plugin is connected to Ludonimbus. Make sure Steam is open and the plugin is enabled, then try again"
            ),
            Unanswered::OtherAccount => crate::tr!(
                "Steam 现在登录的不是这个游戏所在的账号。在 Steam 里换到那个账号再试",
                "Steam is signed in to another account than the one this game is in. Switch to that account in Steam and try again"
            ),
            Unanswered::UnknownAccount => crate::tr!(
                "Steam 插件还不知道 Steam 登录的是哪个账号。稍等一下再试；一直这样就重启 Steam",
                "The Steam plugin can't tell yet which account is signed in to Steam. Wait a moment and try again; if it keeps happening, restart Steam"
            ),
            Unanswered::CantDo => {
                crate::tr!("Steam 插件版本太旧，做不了这件事。请更新插件再试", "The Steam plugin is too old for this. Update it, then try again")
            }
            Unanswered::NotTaken => {
                crate::tr!("Steam 插件正忙，没有接这个请求。稍后再试", "The Steam plugin was busy and didn't take the request. Try again in a moment")
            }
            Unanswered::NoAnswer => crate::tr!(
                "Steam 插件接了请求，但没有回应。再试一次；一直这样就重启 Steam",
                "The Steam plugin took the request but didn't answer. Try again; if it keeps happening, restart Steam"
            ),
        }
    }
}

/// Why `ask` got no answer, from the plugins polling (`live`) and whether
/// one of them took it.
fn unanswered(live: &HashMap<String, Live>, now: Instant, ask: &Ask, taken: bool) -> Unanswered {
    if taken {
        return Unanswered::NoAnswer;
    }
    let alive: Vec<&Live> = live.values().filter(|l| now.duration_since(l.last) < CONNECTED).collect();
    if alive.is_empty() {
        return Unanswered::NoPlugin;
    }
    let mine: Vec<&&Live> = alive.iter().filter(|l| takes_for(l.account.as_deref(), ask)).collect();
    if mine.is_empty() {
        return if alive.iter().any(|l| l.account.is_none()) { Unanswered::UnknownAccount } else { Unanswered::OtherAccount };
    }
    if !mine.iter().any(|l| can(l.caps, &ask.want)) {
        return Unanswered::CantDo;
    }
    Unanswered::NotTaken
}

/// Steam, live, through the plugin connected to this process
/// ([`crate::steamcloud::SteamHands`]).
#[derive(Debug, Clone, Copy)]
pub struct Plugin {
    pub caps: Caps,
}

impl Plugin {
    /// The plugin connected for the games of `account`, when one is and can
    /// turn Steam Cloud switches.
    pub fn for_account(account: &str) -> Option<Plugin> {
        connected(account).map(|caps| Plugin { caps })
    }
}

impl crate::steamcloud::SteamHands for Plugin {
    fn sets_launch_options(&self) -> bool {
        self.caps.launch_options
    }

    fn read(&self, account: &str, appid: u32) -> Result<AppReport> {
        ask(account, appid, Want::Read)
    }

    fn set_cloud(&self, account: &str, appid: u32, on: bool) -> Result<AppReport> {
        ask(account, appid, Want::Cloud(on))
    }

    fn set_launch_options(&self, account: &str, appid: u32, options: &str) -> Result<AppReport> {
        if !self.caps.launch_options {
            return Err(anyhow!("the Steam plugin can't set launch options"));
        }
        ask(account, appid, Want::LaunchOptions(options.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(available: bool, account: bool, app: bool, status: Option<u32>) -> AppReport {
        AppReport { available, account_enabled: account, app_enabled: app, status, launch_options: None, session: "s".into(), at: Utc::now() }
    }

    #[test]
    fn reports() {
        assert!(r(true, true, true, None).on());
        assert!(!r(false, true, true, None).on());
        assert!(!r(true, false, true, None).on());
        assert!(!r(true, true, false, None).on());
        assert_eq!(r(true, true, true, Some(3)).synced(), Some(true));
        assert_eq!(r(true, true, true, Some(9)).synced(), Some(false));
        assert_eq!(r(true, true, true, Some(2)).synced(), None);
        assert_eq!(r(true, true, true, Some(1)).synced(), None);
        assert_eq!(Caps::parse("cloud,launchOptions"), Caps { cloud: true, launch_options: true, ..Caps::default() });
        assert_eq!(Caps::parse("cloud"), Caps { cloud: true, ..Caps::default() });
        assert!(Caps::parse("cloud,collections").collections && !Caps::parse("cloud").collections);
        assert_eq!(Caps::parse(""), Caps::default());
        assert_eq!(
            Caps::parse("cloud,launchOptions,artwork,shortcutIcon"),
            Caps {
                cloud: true,
                launch_options: true,
                artwork: true,
                shortcut_icon: true,
                collections: false,
                add_shortcut: false,
                shortcut_name: false,
                collection_switches: false
            }
        );
        assert!(Caps::parse("cloud,addShortcut").add_shortcut && !Caps::parse("cloud,shortcutIcon").add_shortcut);
        // API 10: renaming, only for a plugin that says it can.
        assert!(Caps::parse("cloud,shortcutName").shortcut_name);
        assert!(!can(Caps::parse("cloud,addShortcut"), &Want::ShortcutName("Hades".into())));
        assert!(can(Caps::parse("shortcutName"), &Want::ShortcutName("Hades".into())));
        assert!(!can(
            Caps::parse("cloud,shortcutIcon"),
            &Want::AddShortcut { name: String::new(), exe: String::new(), start_dir: String::new(), launch_options: String::new() }
        ));
        // What an older version wrote down still reads.
        let old: Caps = serde_json::from_str(r#"{"cloud":true,"launchOptions":false}"#).unwrap();
        assert_eq!(old, Caps { cloud: true, ..Caps::default() });
        // An older plugin never takes a request it doesn't know.
        let old = Caps::parse("cloud,launchOptions");
        let art = Want::Artwork { asset: 0, image: PathBuf::from("x.png") };
        assert!(
            can(old, &Want::Cloud(true)) && !can(old, &art) && !can(old, &Want::ClearArtwork { asset: 0 }) && !can(old, &Want::ShortcutIcon(String::new()))
        );
        let new = Caps::parse("artwork,shortcutIcon");
        assert!(can(new, &art) && can(new, &Want::ShortcutIcon(String::new())) && !can(new, &Want::Read));
        let q = |pairs: &'static [(&'static str, &'static str)]| move |n: &str| pairs.iter().find(|(k, _)| *k == n).map(|(_, v)| v.to_string());
        let got =
            AppReport::from_query(q(&[("available", "1"), ("accountEnabled", "1"), ("appEnabled", "0"), ("status", "3"), ("launchOptions", "-x")]), "abc")
                .unwrap();
        assert_eq!((got.on(), got.status, got.launch_options.as_deref(), got.session.as_str()), (false, Some(3), Some("-x"), "abc"));
        assert!(AppReport::from_query(q(&[("available", "1")]), "abc").is_none());
    }

    /// Another program may keep the file from being replaced, as one that has
    /// it open does on Windows, or from being read: what Steam says waits, and
    /// nothing known of another game is lost.
    #[test]
    fn what_couldnt_be_written_down_waits() {
        let mut hub = Hub::default();
        let says = |hub: &mut Hub, appid: u32, on: bool| hub.unwritten.insert(app_key("777", appid), r(true, true, on, None));
        // What is written, when `file` can be read.
        let write = |hub: &mut Hub, file: std::io::Result<Seen>, works: bool| {
            let mut written = None;
            hub.write_reports(
                || file,
                |s| {
                    written = Some(s.clone());
                    works
                },
            );
            written
        };
        let on = |seen: &Seen, appid: u32| seen.apps.get(&app_key("777", appid)).map(AppReport::on);
        says(&mut hub, 10, true);
        let file = write(&mut hub, Ok(Seen::default()), true).unwrap();
        assert!(hub.unwritten.is_empty() && on(&file, 10) == Some(true));

        // Read, but not written; not even read; then both.
        says(&mut hub, 10, false);
        assert!(write(&mut hub, Ok(file.clone()), false).is_some());
        says(&mut hub, 20, true);
        assert!(write(&mut hub, Err(std::io::ErrorKind::PermissionDenied.into()), true).is_none(), "written over what couldn't be read");
        assert_eq!(hub.unwritten.len(), 2);
        let file = write(&mut hub, Ok(file), true).unwrap();
        assert!(hub.unwritten.is_empty() && (on(&file, 10), on(&file, 20)) == (Some(false), Some(true)));
        // The same again isn't written.
        says(&mut hub, 20, true);
        assert!(write(&mut hub, Ok(file), true).is_none() && hub.unwritten.is_empty());
    }

    /// What Steam runs, said while the file can't be read: the next poll says
    /// nothing new, and writes it down all the same, with what plugins said
    /// before.
    #[test]
    fn what_steam_runs_is_written_down_at_the_next_poll() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", tmp.path());
        let session = || "runs-something".to_string();
        report("777", 10, AppReport { session: session(), ..r(true, true, false, None) });
        let runs = |apps: &[u32]| {
            poll(Hello { session: session(), account: Some("777".into()), running: Some(apps.to_vec()), ..Hello::default() }, None);
        };
        let written = || read_seen().unwrap().plugins[&session()].running.clone();
        runs(&[]);
        assert_eq!(written(), Some(vec![]));

        // A folder in its place: it can't be read, nor replaced.
        let (file, before) = (seen_file(), std::fs::read(seen_file()).unwrap());
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        runs(&[10]);
        report("777", 10, AppReport { session: session(), ..r(true, true, true, None) });
        std::fs::remove_dir(&file).unwrap();
        std::fs::write(&file, before).unwrap();
        assert_eq!((written(), fresh("777", 10).map(|r| r.on())), (Some(vec![]), Some(false)));
        runs(&[10]);
        assert_eq!((written(), fresh("777", 10).map(|r| r.on())), (Some(vec![10]), Some(true)));
    }

    #[test]
    fn a_plugin_works_for_a_real_account() {
        let steam = || Some("1436336854".to_string());
        let nobody = || None;
        // Its own word, when it is an account; Steam isn't asked then.
        assert_eq!(known_account(Some("222"), || panic!("asked Steam")).as_deref(), Some("222"));
        // Not one (0 as a plugin said while Steam's page wasn't ready, empty,
        // missing): who Steam says is signed in, when it says.
        for said in [Some("0"), Some(""), None] {
            assert_eq!(known_account(said, steam).as_deref(), Some("1436336854"), "{said:?}");
            assert_eq!(known_account(said, nobody), None, "{said:?}");
        }
    }

    #[test]
    fn what_is_asked_reads_back_in_another_program() {
        for want in [
            Want::Read,
            Want::Cloud(false),
            Want::LaunchOptions("\"/x y/ludonimbus-run\" --game a -- %command%".into()),
            Want::Artwork { asset: 3, image: PathBuf::from("a.png") },
            Want::ClearArtwork { asset: 1 },
            Want::ShortcutIcon(String::new()),
            Want::ShortcutName("塞尔达".into()),
            Want::AddShortcut { name: "n".into(), exe: "e".into(), start_dir: "d".into(), launch_options: "-x".into() },
        ] {
            let text = serde_json::to_string(&want).unwrap();
            assert_eq!(serde_json::from_str::<Want>(&text).unwrap(), want, "{text}");
            let raw = crate::localapi::client::escape(&text);
            assert!(raw.chars().all(|c| c.is_ascii_alphanumeric() || "-_.~%".contains(c)), "{raw}");
        }
    }

    #[test]
    fn what_steam_runs() {
        use crate::config::{SteamLink, StoreLink};
        let shortcut =
            |account: &str, appid: u32| GameEntry { steam: Some(SteamLink { account: account.into(), appid, ..Default::default() }), ..Default::default() };
        let store =
            |account: &str, appid: u32| GameEntry { store: Some(StoreLink { account: account.into(), appid, ..Default::default() }), ..Default::default() };
        let of = |plugins: &[(Option<&str>, Option<&[u32]>)]| Running::of(plugins.iter().map(|(a, r)| (a.map(str::to_string), r.map(<[u32]>::to_vec))));
        let none = of(&[(Some("1"), None)]);
        assert!(!none.says_something());
        assert_eq!(none.says(&store("1", 10)), None, "an older plugin doesn't say");
        let r = of(&[(Some("1"), Some(&[10, 0x8000_0001])), (None, Some(&[99])), (Some("2"), Some(&[]))]);
        assert!(r.says_something());
        assert_eq!((r.says(&store("1", 10)), r.says(&store("1", 11))), (Some(true), Some(false)));
        assert_eq!((r.says(&shortcut("1", 0x8000_0001)), r.says(&shortcut("2", 0x8000_0001))), (Some(true), Some(false)));
        assert_eq!(r.says(&store("3", 10)), None, "nobody is signed in to that account");
        assert_eq!(r.says(&GameEntry::default()), None, "not in Steam");

        // Another program reads it while the plugin still polls.
        let now = Utc::now();
        let plugin = |ago: i64, running: Option<Vec<u32>>| SeenPlugin {
            account: Some("1".into()),
            seen_at: now - chrono::Duration::seconds(ago),
            running,
            ..Default::default()
        };
        let mut seen = Seen::default();
        seen.plugins.insert("old".into(), plugin(300, Some(vec![11])));
        seen.plugins.insert("now".into(), plugin(5, Some(vec![10])));
        let r = Running::in_file(&seen, now);
        assert_eq!((r.says(&store("1", 10)), r.says(&store("1", 11))), (Some(true), Some(false)));
        // What an older version wrote down still reads.
        let old: SeenPlugin = serde_json::from_str(r#"{"kind":"decky","version":"1","caps":{},"account":"1","seenAt":"2026-12-02T00:00:00Z"}"#).unwrap();
        assert_eq!(old.running, None);
    }

    fn ask(account: &str, want: Want) -> Ask {
        Ask { id: 1, account: account.into(), appid: 813230, want, queued: Instant::now() }
    }

    #[test]
    fn requests_go_to_the_plugin_of_their_account() {
        let art = Want::Artwork { asset: 0, image: PathBuf::from("x.png") };
        assert!(takes_for(Some("1"), &ask("1", Want::Read)));
        assert!(!takes_for(Some("0"), &ask("1", Want::Read)));
        assert!(takes_for(Some("1"), &ask("1", art.clone())));
        // Not knowing its account: everything but artwork.
        assert!(takes_for(None, &ask("1", Want::Cloud(false))));
        assert!(!takes_for(None, &ask("1", art)));
        assert!(!takes_for(None, &ask("1", Want::ShortcutIcon(String::new()))));
    }

    #[test]
    fn an_unanswered_request_says_why() {
        let now = Instant::now();
        let all = Caps::parse("cloud,launchOptions,artwork,shortcutIcon");
        let live = |plugins: &[(Option<&str>, Caps, u64)]| -> HashMap<String, Live> {
            plugins
                .iter()
                .enumerate()
                .map(|(i, (account, caps, ago))| {
                    (
                        format!("s{i}"),
                        Live {
                            caps: *caps,
                            account: account.map(str::to_string),
                            last: now - Duration::from_secs(*ago),
                            collections: None,
                            left: Vec::new(),
                            running: None,
                        },
                    )
                })
                .collect()
        };
        let read = ask("1436336854", Want::Read);
        let art = ask("1436336854", Want::ClearArtwork { asset: 0 });
        // Nobody polls (or only long ago).
        assert_eq!(unanswered(&live(&[]), now, &read, false), Unanswered::NoPlugin);
        assert_eq!(unanswered(&live(&[(Some("1436336854"), all, 60)]), now, &read, false), Unanswered::NoPlugin);
        // Signed in to another account.
        assert_eq!(unanswered(&live(&[(Some("0"), all, 1)]), now, &read, false), Unanswered::OtherAccount);
        // Not knowing its account: no artwork.
        assert_eq!(unanswered(&live(&[(None, all, 1)]), now, &art, false), Unanswered::UnknownAccount);
        // An older plugin of the account.
        assert_eq!(unanswered(&live(&[(Some("1436336854"), Caps::parse("cloud,launchOptions"), 1)]), now, &art, false), Unanswered::CantDo);
        // The right one polls and didn't take it; or took it and didn't answer.
        assert_eq!(unanswered(&live(&[(Some("1436336854"), all, 1)]), now, &read, false), Unanswered::NotTaken);
        assert_eq!(unanswered(&live(&[(Some("1436336854"), all, 1)]), now, &read, true), Unanswered::NoAnswer);
        // Every reason has words.
        for why in [Unanswered::NoPlugin, Unanswered::OtherAccount, Unanswered::UnknownAccount, Unanswered::CantDo, Unanswered::NotTaken, Unanswered::NoAnswer]
        {
            assert!(!why.message().is_empty());
        }
    }
}
