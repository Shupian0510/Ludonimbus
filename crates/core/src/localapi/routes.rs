//! Authorization, routing and the endpoints of the local API.

use super::http::{query_param, unescape, Request, Response};
use super::{changes, events, log, note_result, Host, Shared, API_VERSION};
use crate::achievements as ach;
use crate::config::{self, AppConfig, GameEntry};
use crate::snapshot::Trigger;
use crate::standing::Standing;
use crate::steamcloud::Shown;
use crate::sync::{self, Ctx, Outcome, Resolution, Status, StatusReport, Withheld};
use crate::{artsync, catchup, checkpoints, discover, games, handheld, notices, pause, playtime, savelib, state, steam, steamcloud, tr};
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A cached status younger than this is returned as is, even with `refresh=1`.
const FRESH_SECS: i64 = 60;
/// With `GET /v1/games?refresh=1`, the games whose cached status is older
/// than this are checked again in the background, one after the other.
const LIST_FRESH_SECS: i64 = 10 * 60;
/// Largest image sent by `GET /v1/games/{key}/art/{kind}`.
const ART_MAX: u64 = 6 * 1024 * 1024;
/// The kinds of artwork a game can have (as in `artsync`).
const ART_KINDS: [&str; 5] = ["cover", "wide", "hero", "logo", "icon"];

pub(crate) struct ApiError {
    status: u16,
    message: String,
}

impl ApiError {
    fn new(status: u16, message: impl Into<String>) -> Self {
        ApiError { status, message: message.into() }
    }
}

impl From<anyhow::Error> for ApiError {
    fn from(e: anyhow::Error) -> Self {
        ApiError::new(500, format!("{e:#}"))
    }
}

impl From<serde_json::Error> for ApiError {
    fn from(e: serde_json::Error) -> Self {
        ApiError::new(500, e.to_string())
    }
}

type ApiResult = Result<Value, ApiError>;

pub(crate) fn handle(shared: &Shared, req: &Request) -> Response {
    let result = authorize(req, &shared.token, shared.port).and_then(|()| route(&shared.host, req));
    match result {
        Ok(v) => Response::json(200, &v),
        Err(e) => {
            if e.status >= 500 {
                log(format!("{} {} → {}: {}", req.method, req.path, e.status, e.message));
            }
            Response::error(e.status, &e.message)
        }
    }
}

/// Same length and bytes, in a time that doesn't depend on where they differ.
fn same_secret(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn authorize(req: &Request, token: &str, port: u16) -> Result<(), ApiError> {
    if req.header("Origin").is_some() {
        return Err(ApiError::new(403, "browser requests are not allowed"));
    }
    let host_ok = req.header("Host").is_some_and(|h| h == format!("127.0.0.1:{port}") || h == format!("localhost:{port}"));
    if !host_ok {
        return Err(ApiError::new(403, "bad host"));
    }
    if !req.header("Authorization").is_some_and(|a| same_secret(a, &format!("Bearer {token}"))) {
        return Err(ApiError::new(401, "missing or wrong token"));
    }
    Ok(())
}

fn route(host: &Arc<dyn Host>, req: &Request) -> ApiResult {
    let q = |name: &str| query_param(&req.query, name);
    // Never 0: a plugin that read it while Steam's page wasn't ready.
    let account = q("account").and_then(steam::account_id);
    let account = || account.as_deref();
    let parts: Vec<&str> = req.path.trim_matches('/').split('/').collect();
    match (req.method.as_str(), parts.as_slice()) {
        ("GET", ["v1", "ping"]) => Ok(json!({
            "app": "ludonimbus",
            "version": crate::APP_VERSION,
            "apiVersion": API_VERSION,
            "lang": crate::i18n::current().code(),
            "headless": host.headless(),
        })),
        ("GET", ["v1", "steam", "apps", appid]) => {
            let refresh = q("refresh").is_some_and(|v| v == "1" || v == "true");
            steam_app_status(host.as_ref(), parse_appid(appid)?, account(), refresh)
        }
        ("GET", ["v1", "steam", "apps", appid, "achievements"]) => app_achievements(parse_appid(appid)?, account()),
        ("GET", ["v1", "steam", "playtime"]) => steam_playtimes(account()),
        ("POST", ["v1", "games", key, "sync"]) => start_sync(host, key, q("resolution"), q("cloud"), q("local")),
        ("POST", ["v1", "games", key, "open"]) => {
            find_by_key(&config::load()?, key)?;
            if !host.open_game(key) {
                return Err(not_here());
            }
            Ok(json!({ "ok": true }))
        }
        ("GET", ["v1", "games", key, "snapshots"]) => snapshots(host.as_ref(), key),
        ("POST", ["v1", "games", key, "restore", id]) => start_restore(host, key, id),
        ("GET", ["v1", "games", key, "playtime"]) => {
            let cfg = config::load()?;
            find_by_key(&cfg, key)?;
            Ok(serde_json::to_value(playtime::summary(&cfg, key))?)
        }
        ("GET", ["v1", "games", key, "gamebackup"]) => {
            find_by_key(&config::load()?, key)?;
            Ok(host.game_backup_status(key).ok_or_else(not_here)??)
        }
        ("POST", ["v1", "games", key, "gamebackup", "install"]) => {
            find_by_key(&config::load()?, key)?;
            Ok(host.game_backup_install(key).ok_or_else(not_here)??)
        }
        ("GET", ["v1", "games", key, "newer"]) => {
            let ctx = Ctx::load()?;
            let g = find_by_key(&ctx.cfg, key)?;
            Ok(serde_json::to_value(savelib::newer_version(&ctx, &g)?)?)
        }
        ("POST", ["v1", "games", key, "newer", id, "apply"]) => apply_newer(host, key, id),
        ("POST", ["v1", "games", key, "newer", id, "dismiss"]) => {
            let id = valid_id(id)?;
            find_by_key(&config::load()?, key)?;
            savelib::dismiss_newer(key, id)?;
            Ok(json!({ "ok": true }))
        }
        ("GET", ["v1", "games", key, "icon"]) => {
            find_by_key(&config::load()?, key)?;
            let path = ach::game_icon_path(key).ok_or_else(|| ApiError::new(404, "no icon"))?;
            Ok(json!({ "dataUrl": ach::icon_data_url(&path)? }))
        }
        ("GET", ["v1", "games", key, "achievements", id, "icon"]) => {
            if id.is_empty() || id.len() > 256 {
                return Err(ApiError::new(400, "bad achievement id"));
            }
            find_by_key(&config::load()?, key)?;
            let path = ach::icon_path(key, id).ok_or_else(|| ApiError::new(404, "no icon"))?;
            Ok(json!({ "dataUrl": ach::icon_data_url(&path)? }))
        }
        ("GET", ["v1", "achievements", "events"]) => {
            let after = match q("after") {
                None | Some("") => 0,
                Some(s) => s.parse().map_err(|_| ApiError::new(400, "bad after"))?,
            };
            Ok(events::list(after))
        }
        ("POST", ["v1", "achievements", "events", seq, "ack"]) => {
            let seq: u64 = seq.parse().map_err(|_| ApiError::new(400, "bad seq"))?;
            let shown = match q("shown") {
                None => "steam",
                Some(s @ ("steam" | "failed")) => s,
                Some(_) => return Err(ApiError::new(400, "bad shown")),
            };
            events::ack(seq, shown, q("reason").map(unescape).as_deref());
            Ok(json!({ "ok": true }))
        }
        // API 5: the plugins as Steam's hands (localapi::plugin).
        ("GET", ["v1", "steam", "plugin", "poll"]) => steam_plugin::poll(req),
        ("GET", ["v1", "steam", "plugin", "art", id]) => steam_plugin::art(req, id),
        ("POST", ["v1", "steam", "plugin", "done", id]) => steam_plugin::done(req, id),
        ("POST", ["v1", "steam", "plugin", "collections"]) => steam_plugin::collections(host, req),
        // API 12: what a program without an API of its own asks the plugins.
        ("GET", ["v1", "steam", "plugin", "caps"]) => steam_plugin::caps(req),
        ("POST", ["v1", "steam", "plugin", "ask"]) => steam_plugin::ask(req),
        ("POST", ["v1", "steam", "apps", appid, "report"]) => steam_plugin::report(req, parse_appid(appid)?),
        ("POST", ["v1", "games", key, "steam-cloud", "take-over"]) => steam_plugin::take_over(host, key),
        // API 13: opening Ludonimbus from inside Steam.
        ("POST", ["v1", "steam", "ludonimbus"]) => steam_plugin::ludonimbus(account()),
        // API 6: the Steam Deck's panel.
        ("GET", ["v1", "games"]) => games_list(host, q("refresh").is_some_and(|v| v == "1" || v == "true")),
        ("GET", ["v1", "games", key, "status"]) => {
            let refresh = q("refresh").is_some_and(|v| v == "1" || v == "true");
            let cfg = config::load()?;
            let g = find_by_key(&cfg, key)?;
            game_status(host.as_ref(), cfg, g, refresh)
        }
        ("POST", ["v1", "games", key, "keep"]) => start_keep(host, key, q("comment").map(unescape)),
        ("POST", ["v1", "sync-all"]) => start_sync_all(host),
        ("GET", ["v1", "sync", "pause"]) => Ok(pause_body()),
        ("POST", ["v1", "sync", "pause"]) => {
            pause::pause()?;
            changes::notify();
            Ok(pause_body())
        }
        ("POST", ["v1", "sync", "resume"]) => {
            pause::resume()?;
            changes::notify();
            Ok(pause_body())
        }
        ("GET", ["v1", "changes"]) => {
            let number = |name: &str| match q(name) {
                None | Some("") => Ok(0),
                Some(s) => s.parse::<u64>().map_err(|_| ApiError::new(400, format!("bad {name}"))),
            };
            let (after, wait) = (number("after")?, number("wait")?);
            Ok(changes::wait(host.as_ref(), after, Duration::from_secs(wait)))
        }
        ("GET", ["v1", "games", key, "art", kind]) => art(key, kind),
        // API 11: adding a game from inside Steam.
        ("POST", ["v1", "steam", "apps", appid, "add"]) => add_app(host.as_ref(), parse_appid(appid)?, account(), q("sync") == Some("1")),
        // API 12: uploading while a game is played.
        ("POST", ["v1", "sleep"]) => before_sleep(host),
        ("POST", ["v1", "games", key, "checkpoint"]) => checkpoint(host.as_ref(), key),
        // API 12: sync before launch, through Steam while it runs.
        ("POST", ["v1", "games", key, "steam-sync"]) => {
            let on = match q("on") {
                Some("1") => true,
                Some("0") => false,
                _ => return Err(ApiError::new(400, "bad on")),
            };
            let g = find_by_key(&config::load()?, key)?;
            steam_sync(&g, on)
        }
        _ => Err(ApiError::new(404, "not found")),
    }
}

/// An endpoint this program doesn't serve (the headless agent has no window
/// and handles no game backups).
fn not_here() -> ApiError {
    ApiError::new(404, tr!("没有打开 Ludonimbus 应用时不能这样做", "This needs the Ludonimbus app to be running"))
}

fn parse_appid(s: &str) -> Result<u32, ApiError> {
    s.parse().map_err(|_| ApiError::new(400, "bad appid"))
}

/// A version's id (a ULID): letters and digits.
fn valid_id(id: &str) -> Result<&str, ApiError> {
    if id.is_empty() || id.len() > 64 || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(ApiError::new(400, "bad version id"));
    }
    Ok(id)
}

fn find_by_key(cfg: &AppConfig, key: &str) -> Result<GameEntry, ApiError> {
    cfg.game(key).cloned().ok_or_else(|| ApiError::new(404, tr!("Ludonimbus 里没有这个游戏（{key}）", "This game isn't in Ludonimbus ({key})")))
}

fn syncing() -> ApiError {
    ApiError::new(409, tr!("正在同步", "Syncing"))
}

/// Refused while syncing is paused on this device ([`pause`]).
fn not_paused() -> Result<(), ApiError> {
    if pause::is_paused() {
        return Err(ApiError::new(409, pause::Paused.to_string()));
    }
    Ok(())
}

/// `GET /v1/sync/pause`, and the answer of pausing and resuming.
fn pause_body() -> Value {
    let p = pause::get();
    json!({ "paused": p.is_some(), "since": p.map(|p| p.since) })
}

// ---------------------------------------------------------------------------
// Status

/// The cloud's version a game's comparison is about
/// ([`StatusReport::head`]): what 「取回」 or 「使用云端存档」 takes.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CloudHead {
    /// Its id, which a choice made from it sends back (API 7).
    id: String,
    device_name: String,
    created_at: DateTime<Utc>,
    /// API 7.
    total_size: u64,
    /// How long the game had been played when it was made (API 7).
    #[serde(skip_serializing_if = "Option::is_none")]
    playtime: Option<u64>,
}

impl CloudHead {
    fn of(report: &StatusReport) -> Option<CloudHead> {
        let h = report.head.as_ref()?;
        Some(CloudHead { id: h.id.clone(), device_name: h.device_name.clone(), created_at: h.created_at, total_size: h.total_size, playtime: h.playtime })
    }
}

/// The saves here as the last check found them (API 7): what a choice
/// made from the status sends back (`hash`), and the facts to show them by.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LocalSaves {
    hash: String,
    files: usize,
    size: u64,
    at: Option<DateTime<Utc>>,
}

impl LocalSaves {
    fn of(report: &StatusReport) -> Option<LocalSaves> {
        Some(LocalSaves { hash: report.local_hash.clone()?, files: report.local_files, size: report.local_size, at: report.local_at })
    }
}

/// What matters for writing the cloud's saves into the game (API 7), one
/// line each, in the app's words: a panel says them before 「取回」,
/// "use the cloud's" or (API 13) an earlier version writes. `shown`: how a
/// game Steam installed stands. `report`: the check of the version written.
fn write_notes(g: &GameEntry, shown: Option<&Shown>, report: Option<&StatusReport>) -> Vec<String> {
    let mut notes = Vec::new();
    if crate::bind::has_wgs(&g.bind) {
        notes.push(tr!(
            "写入 Xbox 版是实验性的（Xbox 应用的云同步可能把存档换回去），这里现在的存档会先保留一份。",
            "Writing into the Xbox version is experimental (the Xbox app's own cloud sync may put its saves back); the saves here are kept first."
        ));
    }
    if let Some(v) = report.and_then(|r| r.too_new.as_deref()) {
        notes.push(tr!(
            "这份存档是游戏 {v} 存的，比这里的新。旧版本的游戏读不了新版本的存档：先把这里的游戏更新到 {v}。",
            "These saves were made by version {v} of the game, newer than here. An older game can't read a newer save: update the game here to {v} first."
        ));
    }
    if shown.is_some_and(|s| s.may_ask) {
        notes.push(tr!(
            "如果这个游戏的 Steam 云开着，Steam 下次同步时可能问保留哪一份，选本机的。",
            "If Steam Cloud is on for this game, Steam may ask which saves to keep at its next sync; pick this PC's."
        ));
    }
    notes
}

/// Who keeps the saves of a game Steam installed, in the words the panels
/// know since API 4. A game Ludonimbus took over and doesn't sync now is
/// `managed` with `autoSync` off, as ever: a panel would take a word it
/// doesn't know for a game that is synced. What there is to say of it is the
/// game's note ([`note_of`]).
fn store_of(g: &GameEntry) -> Option<&'static str> {
    g.store.as_ref()?;
    Some(match steamcloud::state(g) {
        steamcloud::State::Steam => "steam",
        steamcloud::State::Backup => "backup",
        steamcloud::State::Managed | steamcloud::State::Unsynced => "managed",
    })
}

/// The note of a game Steam installed ([`Shown::note`]). Not while something
/// works on it: a hand-over on its way isn't one that stopped halfway.
fn note_of(shown: Option<&Shown>, phase: &str) -> Option<String> {
    shown.filter(|_| matches!(phase, "idle" | "playing")).and_then(Shown::note)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GameStatus {
    managed: bool,
    key: String,
    name: String,
    auto_sync: bool,
    /// The Steam shortcut (or the launch options of a game Steam
    /// installed) goes through `ludonimbus-run`.
    steam_enabled: bool,
    /// `steam::Health` state, e.g. "ok", "disabled", "changed".
    health: String,
    /// A game Steam installed: who keeps its saves (API 4, [`store_of`]).
    store: Option<&'static str>,
    /// 「同步」 was chosen for it; it waits until it has ended (API 12).
    wants_sync: bool,
    /// What is left to do in the background after playing (API 4).
    backlog: Option<sync::Backlog>,
    /// What is happening right now: idle | syncing | preLaunch | playing | uploading.
    phase: &'static str,
    status: Option<Status>,
    message: Option<String>,
    last_sync_at: Option<DateTime<Utc>>,
    last_synced_device: Option<String>,
    cloud_head: Option<CloudHead>,
    /// API 7.
    local: Option<LocalSaves>,
    /// What matters for writing the cloud's saves here ([`write_notes`], API 7).
    write_notes: Vec<String>,
    pending: usize,
    conflict: bool,
    /// Without an error, the note: panels before API 13 show it then too.
    last_error: Option<String>,
    /// A game Steam installed that nobody syncs, or of which that can't be
    /// told: one sentence on it (API 13).
    sync_note: Option<String>,
    checked_at: Option<DateTime<Utc>>,
    /// Interface language picked in Ludonimbus ("zh-CN" or "en"), for the plugin's texts.
    lang: &'static str,
    /// Playtime over all versions and devices (local data, refreshed by every sync).
    playtime: playtime::Summary,
    /// Syncing is paused on this device (API 6).
    paused: bool,
    /// The Steam app id this device starts the game by: its shortcut's, or
    /// the one Steam installed it as (API 6).
    appid: Option<u32>,
    api_version: u32,
}

fn phase(host: &dyn Host, g: &GameEntry) -> &'static str {
    phase_with(host, g, || host.game_running(g))
}

/// [`phase`], with whether the game runs outside the wrapper worked out by
/// the caller.
fn phase_with(host: &dyn Host, g: &GameEntry, running: impl FnOnce() -> bool) -> &'static str {
    if host.is_busy(&g.key) {
        return "syncing";
    }
    match catchup::runner_phase(&g.key).as_deref() {
        Some("preLaunch") => "preLaunch",
        Some("uploading") => "uploading",
        Some(_) => "playing",
        None if running() => "playing",
        None => "idle",
    }
}

/// The Steam app id this device starts the game by.
fn appid_of(g: &GameEntry) -> Option<u32> {
    g.steam.as_ref().map(|l| l.appid).filter(|a| *a != 0).or_else(|| g.store.as_ref().map(|s| s.appid))
}

fn steam_app_status(host: &dyn Host, appid: u32, account: Option<&str>, refresh: bool) -> ApiResult {
    let cfg = config::load()?;
    let Some(g) = steam::game_of_app(&cfg, appid, account).cloned() else {
        // API 11: whether it can be added from inside Steam, and what it is
        // called; API 12: whether Steam installed it, and keeps its saves.
        let name = discover::steam_game_name(&cfg, account, appid);
        let store = steamcloud::installed_game(&cfg, appid).is_some();
        let account = account.map(str::to_string).or_else(|| steamcloud::steam_account(&cfg).ok().map(|(_, a)| a));
        let cloud = store && account.is_some_and(|a| steamcloud::kept_by_steam(&cfg, &a, appid));
        return Ok(json!({
            "managed": false,
            "addable": name.is_some(),
            "name": name,
            "kind": if store { "store" } else { "shortcut" },
            "steamCloud": cloud,
            "apiVersion": API_VERSION,
        }));
    };
    game_status(host, cfg, g, refresh)
}

/// `POST /v1/steam/apps/{appid}/add`: into the library with the saves known
/// for it ([`discover::add_steam_game`]), one at a time; with `sync`, synced
/// before launch from then on ([`steam_sync`]; a game that can't be is added
/// all the same, and the answer says why). Already there: its key.
fn add_app(host: &dyn Host, appid: u32, account: Option<&str>, sync: bool) -> ApiResult {
    static ADDING: Mutex<()> = Mutex::new(());
    let _one = super::lock(&ADDING);
    let cfg = config::load()?;
    let answer = |g: &GameEntry| {
        let mut v = json!({ "ok": true, "key": g.key, "name": g.name, "store": store_of(g) });
        if sync {
            match steam_sync(g, true) {
                Ok(s) => v["sync"] = s["sync"].clone(),
                Err(e) => v["syncError"] = json!(e.message),
            }
        }
        v
    };
    if let Some(g) = steam::game_of_app(&cfg, appid, account) {
        return Ok(answer(g));
    }
    if discover::steam_game_name(&cfg, account, appid).is_none() {
        return Err(ApiError::new(404, tr!("Steam 里没有这个游戏", "This game isn't in Steam")));
    }
    // Where it keeps its saves isn't known, mostly: the user points to them in Ludonimbus.
    let g = discover::add_steam_game(&cfg, account, appid).map_err(|e| ApiError::new(409, format!("{e:#}")))?;
    log(format!("{}: added from inside Steam (app {appid})", g.key));
    let answer = answer(&g);
    host.library_changed();
    changes::notify();
    Ok(answer)
}

/// `POST /v1/games/{key}/steam-sync`: whether the game is synced before it
/// starts, without closing Steam. A shortcut goes through the wrapper at
/// once (`on`, `off`). A game Steam installed is handed over once it has
/// ended and Steam Cloud is done with it (`waiting`; `off` takes that back,
/// and a game handed over already is handed back in Ludonimbus).
fn steam_sync(g: &GameEntry, on: bool) -> ApiResult {
    let refused = |e: anyhow::Error| ApiError::new(409, steamcloud::plain(&e));
    if g.store.is_some() {
        let entry = steamcloud::want_sync(&g.key, on).map_err(refused)?;
        let waits = entry.store.as_ref().is_some_and(|s| s.wants_sync);
        changes::notify();
        return Ok(json!({ "ok": true, "sync": if waits { "waiting" } else if on { "on" } else { "off" } }));
    }
    if g.steam.is_none() {
        return Err(ApiError::new(409, tr!("「{}」不在 Steam 里", "\"{}\" isn't in Steam", g.name)));
    }
    if on { games::steam_enable(&g.key) } else { games::steam_disable(&g.key) }.map_err(refused)?;
    changes::notify();
    Ok(json!({ "ok": true, "sync": if on { "on" } else { "off" } }))
}

/// `POST /v1/sleep`: the device is about to sleep. The saves of the games
/// being played go up, as far as there is time ([`checkpoints::before_sleep`]);
/// answers at once.
fn before_sleep(host: &Arc<dyn Host>) -> ApiResult {
    static GOING: AtomicBool = AtomicBool::new(false);
    if GOING.swap(true, Ordering::SeqCst) {
        return Ok(json!({ "started": false }));
    }
    let ctx = Ctx::load();
    let host = host.clone();
    let spawned = std::thread::Builder::new().name("localapi-sleep".into()).spawn(move || {
        let _flag = Flag(&GOING);
        match ctx {
            Ok(ctx) => drop(checkpoints::before_sleep(&ctx, &|key| host.begin(key), &|key| host.sitting(key))),
            Err(e) => log(format!("before sleep: {e:#}")),
        }
    });
    if let Err(e) = spawned {
        GOING.store(false, Ordering::SeqCst);
        return Err(anyhow::Error::from(e).into());
    }
    Ok(json!({ "started": true }))
}

/// `POST /v1/games/{key}/checkpoint`: upload the saves of a game as they are
/// now, while it runs ([`checkpoints::now`]); the answer says what came of it.
fn checkpoint(host: &dyn Host, key: &str) -> ApiResult {
    let ctx = Ctx::load()?;
    let g = find_by_key(&ctx.cfg, key)?;
    not_paused()?;
    if !checkpoints::mid_game(&g) {
        return Err(syncing());
    }
    let _guard = host.begin(key).ok_or_else(syncing)?;
    changes::notify();
    let result = checkpoints::now(&ctx, &g, host.sitting(key).as_ref());
    log(format!("{key}: backed up from Steam while it is played: {:?}", result.as_ref().map_err(|e| format!("{e:#}"))));
    let kept = result?;
    drop(_guard);
    changes::notify();
    Ok(json!({ "kept": kept }))
}

/// A game's status: by its Steam app id, or (API 6) by its key.
fn game_status(host: &dyn Host, cfg: AppConfig, g: GameEntry, refresh: bool) -> ApiResult {
    let phase = phase(host, &g);
    let mut st = state::game(&g.key);
    let mut report: Option<StatusReport> = st.last_check.clone().and_then(|v| serde_json::from_value(v).ok());
    // Old, or taken before the latest sync (e.g. the Steam wrapper uploaded since).
    let stale = report.as_ref().is_none_or(|r| (Utc::now() - r.checked_at).num_seconds() > FRESH_SECS || st.last_sync_at.is_some_and(|t| t > r.checked_at));
    if refresh && stale && phase == "idle" {
        let ctx = Ctx::from_config(cfg.clone());
        let r = sync::check(&ctx, &g);
        sync::note_check(&g.key, &r);
        report = Some(r);
        st = state::game(&g.key);
    }
    let health = match &g.store {
        Some(_) => steamcloud::wrapper_word(&cfg, &g).to_string(),
        None => serde_json::to_value(steam::health(&cfg, &g)).ok().and_then(|v| v["state"].as_str().map(str::to_string)).unwrap_or_default(),
    };
    let shown = Standing::load(&cfg).shown(&g);
    let note = note_of(shown.as_ref(), phase);
    let body = GameStatus {
        managed: true,
        key: g.key.clone(),
        name: g.name.clone(),
        auto_sync: g.auto_sync,
        steam_enabled: g.steam.as_ref().is_some_and(|l| l.enabled) || g.store.as_ref().is_some_and(|l| l.wrapper),
        health,
        store: store_of(&g),
        wants_sync: g.store.as_ref().is_some_and(|s| s.wants_sync),
        backlog: sync::backlog(&g.key),
        phase,
        status: report.as_ref().map(|r| r.status),
        message: report.as_ref().and_then(|r| r.message.clone()),
        last_sync_at: st.last_sync_at,
        last_synced_device: st.last_synced_device.clone(),
        cloud_head: report.as_ref().and_then(CloudHead::of),
        local: report.as_ref().and_then(LocalSaves::of),
        write_notes: write_notes(&g, shown.as_ref(), report.as_ref()),
        pending: st.pending.len(),
        conflict: st.conflict.is_some(),
        last_error: st.last_error.clone().or_else(|| note.clone()),
        sync_note: note,
        checked_at: report.as_ref().map(|r| r.checked_at),
        lang: crate::i18n::current().code(),
        playtime: playtime::summary(&cfg, &g.key),
        paused: pause::is_paused(),
        appid: appid_of(&g),
        api_version: API_VERSION,
    };
    Ok(serde_json::to_value(body)?)
}

// ---------------------------------------------------------------------------
// Every game of the library (API 6)

/// One game in `GET /v1/games`: what the panel's list shows, from what this
/// device has (no cloud is asked).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ListedGame {
    key: String,
    name: String,
    appid: Option<u32>,
    auto_sync: bool,
    store: Option<&'static str>,
    backlog: Option<sync::Backlog>,
    phase: &'static str,
    /// The last check's status (`sync::Status`); `null` before the first.
    status: Option<Status>,
    last_sync_at: Option<DateTime<Utc>>,
    last_synced_device: Option<String>,
    /// As in a game's status (API 7).
    cloud_head: Option<CloudHead>,
    local: Option<LocalSaves>,
    write_notes: Vec<String>,
    pending: usize,
    conflict: bool,
    /// As in a game's status, with the note (API 13).
    last_error: Option<String>,
    sync_note: Option<String>,
    checked_at: Option<DateTime<Utc>>,
    /// Whether there is a cover / wide capsule, as the image file's time
    /// (seconds): it changes when the image does.
    cover: Option<u64>,
    wide: Option<u64>,
}

fn file_time(p: &std::path::Path) -> u64 {
    std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0)
}

/// Games being checked again in the background (one pass at a time).
static CHECKING: AtomicBool = AtomicBool::new(false);
/// 「全部同步」 from the panel (one at a time).
static SYNCING_ALL: AtomicBool = AtomicBool::new(false);

pub(super) fn syncing_all() -> bool {
    SYNCING_ALL.load(Ordering::SeqCst)
}

/// Lets go of a flag when the pass it marks ends, however it ends.
struct Flag(&'static AtomicBool);

impl Drop for Flag {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
        changes::notify();
    }
}

fn games_list(host: &Arc<dyn Host>, refresh: bool) -> ApiResult {
    let cfg = config::load()?;
    // An entry for Ludonimbus itself stays hidden, as in the app.
    let list: Vec<GameEntry> = cfg.games.iter().filter(|g| !games::is_ludonimbus(g)).cloned().collect();
    let running = host.games_running(&list);
    let all = state::load();
    let mut standing = Standing::load(&cfg);
    let mut stale = Vec::new();
    let games: Vec<ListedGame> = list
        .iter()
        .map(|g| {
            let st = all.games.get(&g.key).cloned().unwrap_or_default();
            let report: Option<StatusReport> = st.last_check.clone().and_then(|v| serde_json::from_value(v).ok());
            let phase = phase_with(host.as_ref(), g, || running.contains(&g.key));
            let old = report
                .as_ref()
                .is_none_or(|r| (Utc::now() - r.checked_at).num_seconds() > LIST_FRESH_SECS || st.last_sync_at.is_some_and(|t| t > r.checked_at));
            if old && phase == "idle" {
                stale.push(g.clone());
            }
            let shown = standing.shown(g);
            let note = note_of(shown.as_ref(), phase);
            ListedGame {
                key: g.key.clone(),
                name: g.name.clone(),
                appid: appid_of(g),
                auto_sync: g.auto_sync,
                store: store_of(g),
                backlog: sync::backlog(&g.key),
                phase,
                status: report.as_ref().map(|r| r.status),
                last_sync_at: st.last_sync_at,
                last_synced_device: st.last_synced_device.clone(),
                cloud_head: report.as_ref().and_then(CloudHead::of),
                local: report.as_ref().and_then(LocalSaves::of),
                write_notes: write_notes(g, shown.as_ref(), report.as_ref()),
                pending: st.pending.len(),
                conflict: st.conflict.is_some(),
                last_error: st.last_error.clone().or_else(|| note.clone()),
                sync_note: note,
                checked_at: report.as_ref().map(|r| r.checked_at),
                cover: artsync::shown(&cfg, g, "cover").map(|p| file_time(&p)),
                wide: artsync::shown(&cfg, g, "wide").map(|p| file_time(&p)),
            }
        })
        .collect();
    if refresh && !stale.is_empty() && !CHECKING.swap(true, Ordering::SeqCst) {
        let (host, cfg) = (host.clone(), cfg.clone());
        let spawned = std::thread::Builder::new().name("localapi-check".into()).spawn(move || {
            let _flag = Flag(&CHECKING);
            let ctx = Ctx::from_config(cfg);
            for g in stale {
                if host.is_busy(&g.key) || host.game_running(&g) {
                    continue;
                }
                sync::note_check(&g.key, &sync::check(&ctx, &g));
                changes::notify();
            }
        });
        if spawned.is_err() {
            CHECKING.store(false, Ordering::SeqCst);
        }
    }
    Ok(json!({
        "games": games,
        "paused": pause::is_paused(),
        "cloud": cfg.cloud != config::CloudConfig::None,
        "lang": crate::i18n::current().code(),
        "apiVersion": API_VERSION,
    }))
}

/// `GET /v1/games/{key}/art/{kind}`: the image the app shows for the game
/// ([`artsync::shown`]; the icon also the program's own), as a data URL.
fn art(key: &str, kind: &str) -> ApiResult {
    if !ART_KINDS.contains(&kind) {
        return Err(ApiError::new(400, "bad kind"));
    }
    let cfg = config::load()?;
    let g = find_by_key(&cfg, key)?;
    let file = artsync::shown(&cfg, &g, kind).or_else(|| if kind == "icon" { ach::game_icon(&cfg, &g) } else { None });
    let file = file.ok_or_else(|| ApiError::new(404, "no image"))?;
    let url = ach::image_data_url(&file, ART_MAX).map_err(|e| ApiError::new(404, format!("{e:#}")))?;
    Ok(json!({ "dataUrl": url, "version": file_time(&file) }))
}

/// 「全部同步」 from the panel: as in the app, every game uploads what
/// changed here and nothing is written into its saves ([`sync::upload`]);
/// newer saves in the cloud and conflicts are then the user's to choose,
/// game by game. Games being played or synced are left out, and so are
/// Steam games set to 「不备份」: the ones that are when it starts, and the
/// ones that are by the time it comes to them ([`Withheld`]). In the
/// background, one game after the other.
fn start_sync_all(host: &Arc<dyn Host>) -> ApiResult {
    not_paused()?;
    let cfg = config::load()?;
    if SYNCING_ALL.swap(true, Ordering::SeqCst) {
        return Err(syncing());
    }
    let list: Vec<GameEntry> = cfg.games.iter().filter(|g| !games::is_ludonimbus(g) && !g.not_backed_up()).cloned().collect();
    let count = list.len();
    let host = host.clone();
    let spawned = std::thread::Builder::new().name("localapi-all".into()).spawn(move || {
        let _flag = Flag(&SYNCING_ALL);
        let ctx = Ctx::from_config(cfg);
        for g in list {
            if pause::is_paused() {
                break;
            }
            if host.game_running(&g) {
                continue;
            }
            let Some(guard) = host.begin(&g.key) else { continue };
            changes::notify();
            let result = sync::upload(&ctx, &g);
            log(format!("{}: sync all from Steam {:?}", g.key, result.as_ref().map_err(|e| format!("{e:#}"))));
            // Left as it was, so there is nothing to note or to tell about it.
            let held = result.as_ref().err().and_then(Withheld::of);
            if held.is_none() {
                note_result(&g.key, &result);
                sync::note_check(&g.key, &sync::check(&ctx, &g));
                host.finished(&g, &result);
            }
            drop(guard);
            changes::notify();
            if held.is_some_and(Withheld::ends_it) {
                break;
            }
        }
    });
    if let Err(e) = spawned {
        SYNCING_ALL.store(false, Ordering::SeqCst);
        return Err(anyhow::Error::from(e).into());
    }
    Ok(json!({ "started": true, "games": count }))
}

/// 「保留这一份」: keep the saves as they are now, for good, before a risky
/// run ([`sync::backup_now`]). While syncing is paused, or the cloud can't
/// be reached, the version waits in the queue.
fn start_keep(host: &Arc<dyn Host>, key: &str, comment: Option<String>) -> ApiResult {
    let cfg = config::load()?;
    let g = find_by_key(&cfg, key)?;
    if let Some(reason) = busy_reason(host.as_ref(), &g) {
        return Err(ApiError::new(409, reason));
    }
    let comment: String =
        comment.map(|c| c.trim().chars().take(200).collect::<String>()).filter(|c| !c.is_empty()).unwrap_or_else(|| tr!("在 Steam 里保留", "Kept in Steam"));
    in_background(host, cfg, g, "keep", move |ctx, g| sync::backup_now(ctx, g, &comment))
}

/// Playtime over all versions and devices of every game linked to a shortcut
/// (of `account` when given), in minutes: the plugin shows it as Steam's own
/// playtime.
fn steam_playtimes(account: Option<&str>) -> ApiResult {
    let cfg = config::load()?;
    let games = playtime::Games::load(&cfg);
    let apps: Vec<Value> = cfg
        .games
        .iter()
        .filter_map(|g| {
            let link = g.steam.as_ref()?;
            if account.is_some_and(|a| a != link.account) {
                return None;
            }
            let sum = games.summary(&cfg, &g.key);
            (sum.total_secs > 0).then(|| json!({ "appid": link.appid, "key": g.key, "minutes": sum.total_secs / 60 }))
        })
        .collect();
    Ok(json!({ "apps": apps }))
}

/// The game page's achievements. A game Steam installed has Steam's own.
fn app_achievements(appid: u32, account: Option<&str>) -> ApiResult {
    let cfg = config::load()?;
    let Some(g) = steam::game_of_app(&cfg, appid, account).filter(|g| g.store.is_none()) else {
        return Ok(json!({ "managed": false }));
    };
    let mut v = serde_json::to_value(ach::view(&g.key))?;
    v["managed"] = json!(true);
    v["name"] = json!(g.name);
    v["lang"] = json!(crate::i18n::current().code());
    Ok(v)
}

// ---------------------------------------------------------------------------
// Version history and actions

/// Why the game's saves can't be changed right now.
fn busy_reason(host: &dyn Host, g: &GameEntry) -> Option<String> {
    if host.game_running(g) {
        return Some(tr!("游戏正在运行，请先退出游戏", "The game is running. Quit it first"));
    }
    if host.is_busy(&g.key) {
        return Some(tr!("正在同步", "Syncing"));
    }
    None
}

fn snapshots(host: &dyn Host, key: &str) -> ApiResult {
    let cfg = config::load()?;
    let g = find_by_key(&cfg, key)?;
    let ctx = Ctx::from_config(cfg);
    let mut list = ctx.cloud()?.list_snapshots(key)?;
    let head = sync::mainline_head(&list).map(|h| h.id);
    list.sort_by_key(|a| std::cmp::Reverse(a.created_at));
    let st = state::game(key);
    // The save the last check found here, by content (API 7).
    let report: Option<StatusReport> = st.last_check.clone().and_then(|v| serde_json::from_value(v).ok());
    let local_hash = report.and_then(|r| r.local_hash);
    let current = sync::current_of(&list, local_hash.as_deref(), st.last_synced_id.as_deref()).map(|s| s.id.clone());
    // For any of them: what the last check says is of the newest alone.
    let write_notes = write_notes(&g, Standing::load(&ctx.cfg).shown(&g).as_ref(), None);
    Ok(json!({
        "key": key,
        "name": g.name,
        "snapshots": list,
        "headId": head,
        "lastSyncedId": st.last_synced_id,
        "currentId": current,
        "localHash": local_hash,
        "line": sync::line_kind(&ctx.cfg, &g),
        "writeNotes": write_notes,
        "deviceId": ctx.cfg.device.id,
        "pending": st.pending.len(),
        "busy": busy_reason(host, &g),
    }))
}

/// Run `work` for a game on a thread of its own, one at a time per game:
/// answers `{ started: true }` at once.
fn in_background(
    host: &Arc<dyn Host>,
    cfg: AppConfig,
    g: GameEntry,
    what: &'static str,
    work: impl FnOnce(&Ctx, &GameEntry) -> anyhow::Result<Outcome> + Send + 'static,
) -> ApiResult {
    let guard = host.begin(&g.key).ok_or_else(syncing)?;
    let host = host.clone();
    changes::notify();
    std::thread::Builder::new()
        .name("localapi-job".into())
        .spawn(move || {
            let guard = guard;
            let ctx = Ctx::from_config(cfg);
            let result = work(&ctx, &g);
            log(format!("{}: {what} from Steam {:?}", g.key, result.as_ref().map_err(|e| format!("{e:#}"))));
            note_result(&g.key, &result);
            sync::note_check(&g.key, &sync::check(&ctx, &g));
            host.finished(&g, &result);
            drop(guard);
            changes::notify();
        })
        .map_err(anyhow::Error::from)?;
    Ok(json!({ "started": true }))
}

/// What the user saw when they picked a side (API 7): `cloud`, the id of
/// the cloud's version shown (`cloudHead.id`), and `local`, the content of
/// the saves here then (`local.hash`). `None` when neither is sent (an
/// older plugin: the choice is made as before, unbound).
fn seen_of(cloud: Option<&str>, local: Option<&str>) -> Result<Option<sync::Seen>, ApiError> {
    match (cloud.filter(|c| !c.is_empty()), local.filter(|l| !l.is_empty())) {
        (None, None) => Ok(None),
        (Some(cloud), Some(local)) => {
            if local.len() > 128 || !local.chars().all(|c| c.is_ascii_alphanumeric()) {
                return Err(ApiError::new(400, "bad local"));
            }
            Ok(Some(sync::Seen { cloud: valid_id(cloud)?.to_string(), local: local.to_string() }))
        }
        _ => Err(ApiError::new(400, "cloud and local go together")),
    }
}

fn start_sync(host: &Arc<dyn Host>, key: &str, resolution: Option<&str>, cloud: Option<&str>, local: Option<&str>) -> ApiResult {
    let seen = seen_of(cloud, local)?;
    let res = match resolution {
        None | Some("" | "auto") => Resolution::Auto,
        Some("cloud") => Resolution::UseCloud(seen),
        Some("local") => Resolution::UseLocal(seen),
        Some(_) => return Err(ApiError::new(400, "bad resolution")),
    };
    let cfg = config::load()?;
    let g = find_by_key(&cfg, key)?;
    not_paused()?;
    if host.game_running(&g) {
        return Err(ApiError::new(409, notices::still_running(&g)));
    }
    in_background(host, cfg, g, "sync", move |ctx, g| sync::sync(ctx, g, res, Trigger::SyncNow))
}

fn start_restore(host: &Arc<dyn Host>, key: &str, id: &str) -> ApiResult {
    let id = valid_id(id)?.to_string();
    let cfg = config::load()?;
    let g = find_by_key(&cfg, key)?;
    not_paused()?;
    if let Some(reason) = busy_reason(host.as_ref(), &g) {
        return Err(ApiError::new(409, reason));
    }
    in_background(host, cfg, g, "restore", move |ctx, g| sync::restore(ctx, g, &id))
}

/// Apply the newer saves of another version (the ones `newer` offered).
fn apply_newer(host: &Arc<dyn Host>, key: &str, id: &str) -> ApiResult {
    let id = valid_id(id)?;
    let ctx = Ctx::load()?;
    let g = find_by_key(&ctx.cfg, key)?;
    not_paused()?;
    if let Some(reason) = busy_reason(host.as_ref(), &g) {
        return Err(ApiError::new(409, reason));
    }
    let n = crate::elsewhere::newer(&ctx, &g)?.filter(|n| n.snapshot.id == id).ok_or_else(|| ApiError::new(404, "no such newer version"))?;
    in_background(host, ctx.cfg, g, "apply newer saves", move |ctx, g| crate::elsewhere::take(ctx, g, &n.source, &n.snapshot.id))
}

// ---------------------------------------------------------------------------
// The plugins as Steam's hands (API 5, localapi::plugin)

mod steam_plugin {
    use super::*;
    use crate::localapi::plugin::{self, AppReport, Caps, Hello};

    /// A query value, unescaped, at most `max` characters.
    fn text(req: &Request, name: &str, max: usize) -> Option<String> {
        query_param(&req.query, name).map(|v| unescape(v).chars().take(max).collect())
    }

    /// A plugin run's id: letters, digits and `-`.
    fn session(req: &Request) -> Result<String, ApiError> {
        text(req, "session", 64)
            .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
            .ok_or_else(|| ApiError::new(400, "bad session"))
    }

    /// A Steam account id (the `userdata` folder name), as the plugin sent
    /// it: checked in [`plugin::poll`].
    fn account(req: &Request) -> Option<String> {
        text(req, "account", 20).filter(|a| !a.is_empty() && a.chars().all(|c| c.is_ascii_digit()))
    }

    fn report_of(req: &Request, session: &str) -> Option<AppReport> {
        // Launch options are at most a few hundred characters; Steam takes more.
        AppReport::from_query(|n| text(req, n, if n == "launchOptions" { 4096 } else { 16 }), session)
    }

    pub(super) fn poll(req: &Request) -> ApiResult {
        let hello = Hello {
            session: session(req)?,
            kind: text(req, "kind", 32).unwrap_or_default(),
            version: text(req, "version", 32).unwrap_or_default(),
            caps: Caps::parse(&text(req, "caps", 200).unwrap_or_default()),
            account: account(req),
            collections: text(req, "cs", 300).filter(|cs| !cs.is_empty()),
            // Empty: Steam runs nothing. Missing: this plugin doesn't say.
            running: text(req, "run", 400).map(|r| r.split(',').filter_map(|a| a.trim().parse().ok()).collect()),
            notice: text(req, "notice", 20).and_then(|n| n.parse().ok()),
        };
        Ok(plugin::poll(hello, config::load().ok().as_ref()))
    }

    /// The image of artwork request `id`, for the plugin run that took it
    /// (API 7): `{ data, mime }`, the bytes in base64 and what they are.
    pub(super) fn art(req: &Request, id: &str) -> ApiResult {
        let id: u64 = id.parse().map_err(|_| ApiError::new(400, "bad id"))?;
        let image = plugin::image(id, &session(req)?).ok_or_else(|| ApiError::new(404, "no such request"))?;
        let (data, mime) = crate::steamart::image_base64(&image).map_err(|e| ApiError::new(404, format!("{e:#}")))?;
        Ok(json!({ "data": data, "mime": mime }))
    }

    pub(super) fn done(req: &Request, id: &str) -> ApiResult {
        let id: u64 = id.parse().map_err(|_| ApiError::new(400, "bad id"))?;
        let ok = text(req, "ok", 8).is_some_and(|v| v == "1" || v == "true");
        let report = session(req).ok().and_then(|s| report_of(req, &s));
        // The appid of a shortcut it added (API 9).
        let appid = text(req, "appid", 12).and_then(|v| v.parse::<u32>().ok());
        plugin::done(id, ok, text(req, "error", 500).filter(|e| !e.is_empty()), report, appid);
        Ok(json!({ "ok": true }))
    }

    pub(super) fn report(req: &Request, appid: u32) -> ApiResult {
        let session = session(req)?;
        // The plugin's own word when it is an account; else the one its polls work for.
        let account =
            account(req).and_then(|a| steam::account_id(&a)).or_else(|| plugin::session_account(&session)).ok_or_else(|| ApiError::new(400, "bad account"))?;
        let report = report_of(req, &session).ok_or_else(|| ApiError::new(400, "bad report"))?;
        plugin::report(&account, appid, report);
        Ok(json!({ "ok": true }))
    }

    /// What the plugins that poll this process can do for an account, for
    /// another program (API 12, [`crate::localapi::client`]).
    pub(super) fn caps(req: &Request) -> ApiResult {
        let account = account(req).ok_or_else(|| ApiError::new(400, "bad account"))?;
        Ok(json!({ "connected": plugin::connected_here(&account), "signedIn": plugin::caps_here(&account), "left": plugin::left_here(&account) }))
    }

    /// Asks them for another program (API 12): the plugin's answer, or why
    /// there is none.
    pub(super) fn ask(req: &Request) -> ApiResult {
        let account = account(req).ok_or_else(|| ApiError::new(400, "bad account"))?;
        let appid = text(req, "appid", 12).and_then(|v| v.parse::<u32>().ok()).ok_or_else(|| ApiError::new(400, "bad appid"))?;
        let want: plugin::Want = text(req, "want", 12 * 1024).and_then(|w| serde_json::from_str(&w).ok()).ok_or_else(|| ApiError::new(400, "bad want"))?;
        let wait = Duration::from_secs(text(req, "wait", 4).and_then(|w| w.parse().ok()).unwrap_or(25));
        let answer = plugin::exchange_here(&account, appid, want, wait).map_err(|e| ApiError::new(409, format!("{e:#}")))?;
        Ok(json!({ "report": answer.report, "appid": answer.appid }))
    }

    /// The library's collections and Steam's (API 8): what changed in Steam
    /// since the plugin last synced (`d`, a [`crate::steamcollections::Diff`]
    /// as JSON) goes onto the cards; the answer is how Steam should be now,
    /// and whether some of `d` is left for the next call (`more`). What went
    /// wrong in Steam last time (`error`) is logged; without `d`, the plugin
    /// says which ones it left in Steam though they are off (`left`, a list
    /// of names; API 13).
    pub(super) fn collections(host: &Arc<dyn Host>, req: &Request) -> ApiResult {
        use crate::steamcollections::{apply, want, Applied, Diff, BUDGET};
        let session = session(req)?;
        let switches = plugin::session_caps(&session).collection_switches;
        let account =
            account(req).and_then(|a| steam::account_id(&a)).or_else(|| plugin::session_account(&session)).ok_or_else(|| ApiError::new(400, "bad account"))?;
        if let Some(e) = text(req, "error", 300).filter(|e| !e.trim().is_empty()) {
            crate::logger::log("steamplugin", format!("collections in Steam: {e}"));
        }
        let diff: Diff = match text(req, "d", 8000).filter(|d| !d.is_empty()) {
            Some(d) => serde_json::from_str(&d).map_err(|_| ApiError::new(400, "bad diff"))?,
            None => {
                plugin::set_left(&session, text(req, "left", 4000).and_then(|l| serde_json::from_str(&l).ok()).unwrap_or_default());
                Diff::default()
            }
        };
        let cfg = config::load()?;
        if cfg.cloud != crate::config::CloudConfig::None && crate::savelib::cached(&cfg).collections.is_none() {
            // A device that just connected this cloud: what is in Steam, the
            // library's own collection first of all, was chosen on others.
            // Steam is told nothing before that is known.
            crate::collections::look_again(&Ctx::from_config(cfg))?;
        }
        let applied = if diff.is_empty() { Applied::default() } else { apply(&Ctx::load()?, &account, &diff, switches, BUDGET)? };
        if applied.changes > 0 {
            // What was done in Steam shows in the window, too.
            host.library_changed();
        }
        let want = want(&config::load()?, &account, switches);
        // The account it is for: a plugin that can't read Steam's keeps what
        // it last synced under this one.
        Ok(json!({ "applied": applied.changes, "more": applied.more, "want": want, "account": account }))
    }

    /// Ludonimbus's own shortcut in `account`'s Steam library, the one that
    /// opens its big screen: its appid, for the plugin to start. Without
    /// one, the plugin that asks adds it, and Steam stays open; its images
    /// follow once this was answered. One that starts a file that is gone
    /// comes with what it has to start (`target`), for the plugin to set.
    pub(super) fn ludonimbus(account: Option<&str>) -> ApiResult {
        // One at a time, with the one added last: Steam takes a moment to
        // write its shortcuts down, and pressing again must not add another.
        static ADDED: Mutex<Option<(String, u32, Instant)>> = Mutex::new(None);
        const WRITTEN_BY: Duration = Duration::from_secs(60);
        let cfg = config::load()?;
        let root = steam::root(&cfg).ok_or_else(|| ApiError::new(404, tr!("没有找到 Steam", "Steam not found")))?;
        let account = account
            .map(str::to_string)
            .or_else(|| steam::signed_in_account(Some(&root)))
            .ok_or_else(|| ApiError::new(409, tr!("没有找到 Steam 账号", "No Steam account found")))?;
        let mut added = crate::localapi::lock(&ADDED);
        if let Some(s) = handheld::steam_shortcut(&root, &account) {
            let target = handheld::own_shortcut_target(&s.exe).map(|to| json!({ "exe": to.exe, "startDir": to.start_dir, "launchOptions": to.launch_options }));
            return Ok(json!({ "ok": true, "appid": s.appid, "added": false, "target": target }));
        }
        if let Some((_, appid, _)) = added.as_ref().filter(|(a, _, at)| *a == account && at.elapsed() < WRITTEN_BY) {
            return Ok(json!({ "ok": true, "appid": appid, "added": false }));
        }
        if !plugin::can_add_shortcut(&account) {
            return Err(ApiError::new(
                409,
                tr!("Steam 插件没有连上 Ludonimbus，请稍后再试", "The Steam plugin isn't connected to Ludonimbus. Try again in a moment"),
            ));
        }
        let (app, args) = crate::paths::self_command().map_err(|e| ApiError::new(500, e.to_string()))?;
        let appid = steam::add_shortcut_live(&root, &account, &handheld::own_shortcut(&app, &args)).map_err(|e| ApiError::new(409, format!("{e:#}")))?;
        *added = Some((account.clone(), appid, Instant::now()));
        if let Some(art) = crate::paths::resource_dir().map(|d| d.join("steam-art")).filter(|d| d.is_dir()) {
            std::thread::spawn(move || {
                if let Err(e) = crate::steamart::own_shortcut_art_live(&root, &account, appid, &art) {
                    log(format!("Ludonimbus's Steam images were not written: {e:#}"));
                }
            });
        }
        Ok(json!({ "ok": true, "appid": appid, "added": true }))
    }

    /// "Hand to Ludonimbus" on a game's page in Steam: the game is backup
    /// only, and the plugin turns Steam Cloud off and (when it can) sets the
    /// launch options; in the background, like a sync.
    pub(super) fn take_over(host: &Arc<dyn Host>, key: &str) -> ApiResult {
        let cfg = config::load()?;
        let g = find_by_key(&cfg, key)?;
        let Some(link) = g.store.clone() else {
            return Err(ApiError::new(400, tr!("「{}」不是从 Steam 安装的游戏", "\"{}\" isn't a game installed through Steam", g.name)));
        };
        if steamcloud::state(&g) != steamcloud::State::Backup {
            return Err(ApiError::new(409, tr!("这个游戏现在不是「只备份」", "This game isn't backup only now")));
        }
        not_paused()?;
        let hands = plugin::Plugin::for_account(&link.account).ok_or_else(|| {
            ApiError::new(409, tr!("Steam 插件没有连上 Ludonimbus，请稍后再试", "The Steam plugin isn't connected to Ludonimbus. Try again in a moment"))
        })?;
        if let Some(reason) = busy_reason(host.as_ref(), &g) {
            return Err(ApiError::new(409, reason));
        }
        let wrapper = hands.caps.launch_options;
        in_background(host, cfg, g, "take over from Steam Cloud", move |ctx, g| {
            steamcloud::take_over_through(ctx, &g.key, wrapper, &hands).map(|_| Outcome::UpToDate)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks() {
        assert!(same_secret("Bearer ab", "Bearer ab"));
        assert!(!same_secret("Bearer ab", "Bearer ac"));
        assert!(!same_secret("Bearer a", "Bearer ab"));
        assert!(valid_id("01J8ZQ4Y3K5W6X7V8T9S0R1P2N").is_ok());
        for bad in ["", "a/b", "..", "a-b", &"a".repeat(65)] {
            assert!(valid_id(bad).is_err(), "{bad}");
        }
    }
}
