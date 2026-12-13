//! Commands for adding games: scanning this PC, finding saves, artwork from
//! SteamGridDB, and adding games to Steam.

use crate::commands::{blocking, with_steam_closed, CmdResult};
use anyhow::{anyhow, bail, Result};
use ludonimbus_core::discover::{self, Found};
use ludonimbus_core::savefind::{self, Candidate, TitleMatch};
use ludonimbus_core::steamgriddb::{self as sgdb, SgdbGame, SgdbImage};
use ludonimbus_core::{artsync, autoart, config, games, logos, steam, steamart, steamlibcache, stores, util, xbox};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter};
use ts_rs::TS;

// ---------------------------------------------------------------------------
// Scanning

/// Programs the user picked or a scan found since the app started: with the
/// library's own, the ones "start with the game" may run.
static OFFERED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// Remember a program the user picked (see [`savefind_watch_start`]).
pub fn offer_exe(path: &str) {
    OFFERED.lock().unwrap().insert(util::norm_path(path));
}

fn offer_found(mut found: Vec<Found>) -> Vec<Found> {
    for exe in found.iter().filter_map(|f| f.exe.as_deref()) {
        offer_exe(exe);
    }
    // Emulator games show their emulator's own icon.
    for f in found.iter_mut().filter(|f| f.emulator.is_some()) {
        let exe = f.exe.as_deref().map(Path::new);
        f.logo = f.adapter.as_deref().and_then(|a| logos::of_program(a, exe)).and_then(|p| crate::art::logo_url(&p));
    }
    // A platform's games: its program's icon, and each game's own (the one
    // Steam keeps of a Steam game, else its program's).
    let steam_root = config::load().ok().and_then(|c| steam::root(&c));
    let mut logo_of: HashMap<String, Option<String>> = HashMap::new();
    for f in found.iter_mut() {
        let Some(platform) = f.platform.clone() else { continue };
        if f.emulator.is_none() && !f.not_installed {
            f.logo = logo_of.entry(platform.clone()).or_insert_with(|| stores::logo(&platform).and_then(|p| crate::art::logo_url(&p))).clone();
        }
        let steam_id = (platform == "steam").then(|| f.platform_id.as_deref().and_then(|i| i.parse::<u32>().ok())).flatten();
        f.icon = match (steam_id, &steam_root) {
            (Some(id), Some(root)) => crate::art::steamlib(root, id, steamlibcache::Kind::Icon),
            _ => None,
        };
        if f.icon.is_none() && !f.not_installed && f.source != "ludusavi" {
            // An Xbox app game: its package's logo (its programs are protected).
            let image = if f.source == "xbox" {
                f.install.as_deref().and_then(|c| discover::xbox_logo(Path::new(c))).and_then(|p| logos::of_png(&p))
            } else {
                f.exe.as_deref().filter(|e| !xbox::is_launch_helper(Path::new(e))).and_then(|e| logos::of_exe(Path::new(e)))
            };
            f.icon = image.and_then(|p| crate::art::logo_url(&p));
        }
    }
    found
}

/// A game platform as "Add game" shows it: its name, its program and that
/// program's icon when it is on this device, and the folders its games are
/// read from besides its own records.
#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PlatformView {
    key: String,
    name: String,
    logo: Option<String>,
    /// Its own program, when it is on this device.
    client: Option<String>,
    /// Folders chosen for it ([`config::AppConfig::platform_dirs`]).
    dirs: Vec<String>,
    /// Folders its own records and settings install games to (Epic's
    /// default folder and the folders of the games it installed, the Xbox
    /// app's `XboxGames`…): found by themselves, nothing to choose.
    libraries: Vec<String>,
}

/// The folders `platform` installs games to, from its own records
/// (`records`: [`discover::platform_records`]) and settings, but none of
/// `chosen`.
fn platform_libraries(platform: &str, records: &[Found], chosen: &[PathBuf]) -> Vec<String> {
    let found: Vec<PathBuf> = match platform {
        "steam" => Vec::new(),
        "epic" => discover::epic_libraries(),
        "xbox" => discover::xbox_roots(),
        _ => records
            .iter()
            .filter(|f| f.platform.as_deref() == Some(platform))
            .filter_map(|f| f.install.as_deref().and_then(|i| Path::new(i).parent()).map(Path::to_path_buf))
            .collect(),
    };
    let mut out: Vec<String> = Vec::new();
    for d in found {
        let s = d.display().to_string();
        let known = |x: &str| util::same_path(x, &s);
        if d.is_dir() && !out.iter().any(|o| known(o)) && !chosen.iter().any(|c| known(&c.to_string_lossy())) {
            out.push(s);
        }
    }
    out
}

/// `platform`'s program: in a folder chosen for it, else where it registered.
fn platform_client(platform: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    dirs.iter().find_map(|d| stores::client_near(platform, d)).or_else(|| stores::client_exe(platform))
}

/// The game platforms, in the order "Add game" lists them.
#[tauri::command]
pub async fn platforms() -> CmdResult<Vec<PlatformView>> {
    blocking(|| {
        let cfg = config::load()?;
        let records = discover::platform_records();
        Ok(stores::PLATFORMS
            .iter()
            .map(|p| {
                let dirs = cfg.platform_dirs.get(*p).cloned().unwrap_or_default();
                let client = platform_client(p, &dirs);
                PlatformView {
                    libraries: platform_libraries(p, &records, &dirs),
                    key: p.to_string(),
                    name: stores::name(p).to_string(),
                    logo: client.as_deref().and_then(logos::of_exe).and_then(|f| crate::art::logo_url(&f)),
                    client: client.map(|c| c.display().to_string()),
                    dirs: dirs.iter().map(|d| d.display().to_string()).collect(),
                }
            })
            .collect())
    })
    .await
}

/// A platform whose folders can be chosen: one of [`stores::PLATFORMS`] but
/// Steam (its folder is Settings → Steam's).
fn folder_platform(platform: &str) -> Result<()> {
    if !stores::is_platform(platform) || platform == "steam" {
        bail!("unknown platform: {platform}");
    }
    Ok(())
}

/// Keep `dirs` as folders `platform`'s games are read from.
fn keep_dirs(platform: &str, dirs: &[PathBuf]) -> Result<()> {
    config::update(|c| {
        let list = c.platform_dirs.entry(platform.to_string()).or_default();
        for d in dirs {
            if !list.iter().any(|x| util::same_path(&x.to_string_lossy(), &d.to_string_lossy())) {
                list.push(d.clone());
            }
        }
        Ok(())
    })
}

/// Read `platform`'s games from `dir` too: refused when the folder holds
/// neither the platform's program nor a game it installed. Returns how
/// many of its games are there.
#[tauri::command]
pub async fn platform_add_dir(platform: String, dir: String) -> CmdResult<usize> {
    blocking(move || {
        folder_platform(&platform)?;
        let path = PathBuf::from(dir.trim());
        let games = stores::folder_games(&platform, &path).len();
        if games == 0 && stores::client_near(&platform, &path).is_none() {
            bail!(ludonimbus_core::tr!(
                "这个文件夹里没有找到 {} 或它装的游戏：{}",
                "Neither {} nor games it installed are in this folder: {}",
                stores::name(&platform),
                path.display()
            ));
        }
        keep_dirs(&platform, &[path])?;
        Ok(games)
    })
    .await
}

/// Stop reading `platform`'s games from `dir`.
#[tauri::command]
pub async fn platform_remove_dir(platform: String, dir: String) -> CmdResult<()> {
    blocking(move || {
        folder_platform(&platform)?;
        config::update(|c| {
            if let Some(list) = c.platform_dirs.get_mut(&platform) {
                list.retain(|d| !util::same_path(&d.to_string_lossy(), &dir));
                if list.is_empty() {
                    c.platform_dirs.remove(&platform);
                }
            }
            Ok(())
        })?;
        Ok(())
    })
    .await
}

/// A folder "find again" kept, and how many games its platform's records
/// didn't name are there.
#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PlatformDir {
    path: String,
    games: usize,
}

/// What "find again" found of a platform.
#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PlatformFind {
    /// Its own program.
    client: Option<String>,
    /// Its games on this device now, from its records and its folders.
    games: usize,
    /// The folders found this time (kept from now on).
    added: Vec<PlatformDir>,
}

/// "Find again": `platform`'s program and games, looking in the folders it
/// usually installs to on every drive too. Folders with games its own
/// records don't name are kept.
#[tauri::command]
pub async fn platform_find(platform: String) -> CmdResult<PlatformFind> {
    blocking(move || {
        folder_platform(&platform)?;
        let records: Vec<Found> = discover::platform_records().into_iter().filter(|f| f.platform.as_deref() == Some(platform.as_str())).collect();
        let known: std::collections::HashSet<String> = records.iter().filter_map(|f| f.exe.as_deref().map(util::norm_path)).collect();
        let found = stores::find_dirs(&platform, &stores::drives(), &known);
        if !found.is_empty() {
            keep_dirs(&platform, &found.iter().map(|(d, _)| d.clone()).collect::<Vec<_>>())?;
        }
        let cfg = config::load()?;
        let dirs = cfg.platform_dirs.get(&platform).cloned().unwrap_or_default();
        let mut seen = std::collections::HashSet::new();
        let games = records
            .iter()
            .chain(dirs.iter().flat_map(|d| stores::folder_games(&platform, d)).collect::<Vec<_>>().iter())
            .filter(|f| seen.insert(f.exe.as_deref().map(util::norm_path).unwrap_or_else(|| f.id.clone())))
            .count();
        Ok(PlatformFind {
            client: platform_client(&platform, &dirs).map(|c| c.display().to_string()),
            games,
            added: found.into_iter().map(|(p, games)| PlatformDir { path: p.display().to_string(), games }).collect(),
        })
    })
    .await
}

/// The emulators on this device that keep saves by game, with their icons.
#[tauri::command]
pub async fn emulators_here() -> CmdResult<Vec<discover::EmulatorHere>> {
    blocking(|| {
        let mut list = discover::emulators_here(&config::load()?);
        for e in &mut list {
            if let Some(exe) = &e.exe {
                offer_exe(exe);
            }
            e.logo = logos::of_program(&e.key, e.exe.as_deref().map(Path::new)).and_then(|p| crate::art::logo_url(&p));
        }
        Ok(list)
    })
    .await
}

/// The games with saves in one emulator's data folder (`exe`: the emulator,
/// a portable one too).
#[tauri::command]
pub async fn emulator_games(key: String, exe: Option<String>) -> CmdResult<Vec<Found>> {
    blocking(move || {
        if let Some(e) = &exe {
            offer_exe(e);
        }
        Ok(offer_found(discover::games_of_emulator(&key, exe.as_deref().map(Path::new))))
    })
    .await
}

/// A game file picked by hand: which emulator here plays it and which game
/// it is. `key` / `exe`: that emulator only (a game of its list).
#[tauri::command]
pub async fn game_file(path: String, key: Option<String>, exe: Option<String>) -> CmdResult<Option<Found>> {
    blocking(move || {
        let file = PathBuf::from(&path);
        let found = match (key.as_deref().and_then(ludonimbus_core::adapters::find), exe) {
            (Some(a), Some(e)) => discover::game_file_with(a, Path::new(&e), &file),
            _ => discover::game_file(&config::load()?, &file),
        };
        Ok(found.map(|f| offer_found(vec![f]).remove(0)))
    })
    .await
}

/// Steam shortcuts (all accounts), Epic and GOG games. Fast.
#[tauri::command]
pub async fn scan_quick() -> CmdResult<Vec<Found>> {
    blocking(|| {
        let found = discover::quick(&config::load()?);
        learn_installed_by(&found);
        Ok(offer_found(found))
    })
    .await
}

/// At start: which platform installed the games that don't say yet (added
/// by hand, or before Ludonimbus kept it), from the platforms' own records
/// (no folders are scanned). Whether any was learned.
pub fn learn_platforms() -> bool {
    let Ok(cfg) = config::load() else { return false };
    if cfg.games.iter().all(|g| g.installed_by.is_some() || g.store.is_some() || g.exe.is_none()) {
        return false;
    }
    let mut found = discover::platform_records();
    discover::mark_added(&cfg, &mut found);
    learn_installed_by(&found)
}

/// Games added before Ludonimbus kept which platform installed them: the
/// scan knows (`added_key`), so it is kept now. Whether any was.
fn learn_installed_by(found: &[Found]) -> bool {
    let learned: HashMap<&str, String> = found.iter().filter_map(|f| Some((f.added_key.as_deref()?, games::installed_by(f)?))).collect();
    if learned.is_empty() {
        return false;
    }
    let missing = config::load().map(|c| c.games.iter().any(|g| g.installed_by.is_none() && learned.contains_key(g.key.as_str()))).unwrap_or(false);
    if !missing {
        return false;
    }
    let done = config::update(|c| {
        for g in c.games.iter_mut().filter(|g| g.installed_by.is_none()) {
            if let Some(p) = learned.get(g.key.as_str()) {
                g.installed_by = Some(p.clone());
            }
        }
        Ok(())
    });
    match done {
        Ok(_) => true,
        Err(e) => {
            ludonimbus_core::logger::log("scan", format!("couldn't keep which platform installed the games: {e:#}"));
            false
        }
    }
}

/// Games Ludusavi finds saves for. Takes up to a minute.
#[tauri::command]
pub async fn scan_ludusavi() -> CmdResult<Vec<Found>> {
    blocking(|| discover::ludusavi_scan(&config::load()?).map(offer_found)).await
}

/// Library folders of Steam, Xbox, Epic, GOG, EA and Ubisoft on this PC.
#[tauri::command]
pub async fn game_folders() -> CmdResult<Vec<discover::GameFolder>> {
    blocking(|| Ok(discover::game_folders(&config::load()?))).await
}

/// Games in a folder the user picked.
#[tauri::command]
pub async fn scan_folder(path: String) -> CmdResult<Vec<Found>> {
    blocking(move || {
        let dir = PathBuf::from(&path);
        if !dir.is_dir() {
            bail!(ludonimbus_core::tr!("文件夹不存在：{path}", "The folder doesn't exist: {path}"));
        }
        Ok(offer_found(discover::folder_scan(&config::load()?, &dir)))
    })
    .await
}

/// The game the program at `path` starts, as a scan would have found it
/// (`None`: not a game, like Ludonimbus's own programs).
#[tauri::command]
pub async fn program_found(path: String) -> CmdResult<Option<Found>> {
    blocking(move || Ok(discover::program_found(&config::load()?, Path::new(&path)).and_then(|f| offer_found(vec![f]).pop()))).await
}

/// Add a scanned game. Empty `saves` / missing title use what the scan found.
#[tauri::command]
pub async fn add_found(found: Found, name: String, saves: Vec<String>, ludusavi_title: Option<String>, exe: Option<String>) -> CmdResult<String> {
    blocking(move || {
        let g = games::add_found(&found, games::FoundChoice { name, saves, ludusavi_title, exe: exe.map(PathBuf::from) })?;
        crate::autoart::kick();
        Ok(crate::commands::adopt_cloud_key(g.key))
    })
    .await
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct AdapterInfo {
    key: String,
    /// The game's name (the emulator's for emulators).
    name: String,
    /// What to show, e.g. "Dolphin（整个模拟器的存档）".
    label: String,
    emulator: bool,
}

/// The built-in rule (emulator, recomp…) for an exe, if any.
#[tauri::command]
pub async fn detect_adapter(exe: String) -> CmdResult<Option<AdapterInfo>> {
    blocking(move || {
        Ok(games::recognize(Path::new(&exe), "", None).map(|r| AdapterInfo {
            key: r.adapter.key.clone(),
            name: r.default_name(),
            label: r.label(),
            emulator: r.adapter.is_emulator(),
        }))
    })
    .await
}

// ---------------------------------------------------------------------------
// Finding saves

#[tauri::command]
pub async fn savefind_suggest(name: String, exe: Option<String>, install: Option<String>) -> CmdResult<Vec<Candidate>> {
    blocking(move || {
        let exe = exe.map(PathBuf::from);
        let install = install.map(PathBuf::from).or_else(|| exe.as_deref().and_then(Path::parent).map(Path::to_path_buf));
        Ok(savefind::suggest(&name, exe.as_deref(), install.as_deref()))
    })
    .await
}

/// The game in Ludusavi's database: by its Steam app id, its name, similar names.
#[tauri::command]
pub async fn savefind_titles(name: String, exe: Option<String>, install: Option<String>) -> CmdResult<Vec<TitleMatch>> {
    blocking(move || {
        let exe = exe.map(PathBuf::from);
        let install = install.map(PathBuf::from).or_else(|| exe.as_deref().and_then(Path::parent).map(Path::to_path_buf));
        savefind::titles(&name, exe.as_deref(), install.as_deref())
    })
    .await
}

/// The game's program in a folder the user picked (`None`: no program, or
/// only Ludonimbus's own).
#[tauri::command]
pub async fn exe_in_folder(path: String) -> CmdResult<Option<String>> {
    blocking(move || {
        let exe = discover::pick_exe(Path::new(&path)).map(|p| p.display().to_string());
        if let Some(e) = &exe {
            offer_exe(e);
        }
        Ok(exe)
    })
    .await
}

/// The recording of file changes, and the program it was started for.
static WATCH: Mutex<Option<(savefind::Watch, Option<PathBuf>)>> = Mutex::new(None);

/// A program the user picked, a scan found, or a library game's.
fn may_launch(exe: &Path) -> bool {
    let key = util::norm_path(&exe.to_string_lossy());
    OFFERED.lock().unwrap().contains(&key)
        || config::load().is_ok_and(|cfg| cfg.games.iter().filter_map(|g| g.exe.as_deref()).any(|e| util::norm_path(&e.to_string_lossy()) == key))
}

/// Start recording file changes; launches the game when `exe` is given.
#[tauri::command]
pub async fn savefind_watch_start(exe: Option<String>, args: Option<String>, install: Option<String>) -> CmdResult<()> {
    blocking(move || {
        let exe = exe.map(PathBuf::from).filter(|e| e.is_file());
        if let Some(exe) = exe.as_deref().filter(|e| !may_launch(e)) {
            bail!(ludonimbus_core::tr!("只启动你选择的程序：{}", "Only programs you chose are started: {}", exe.display()));
        }
        let install = install.map(PathBuf::from).or_else(|| exe.as_deref().and_then(Path::parent).map(Path::to_path_buf));
        let watch = savefind::Watch::start(&savefind::watch_roots(exe.as_deref(), install.as_deref()))?;
        *WATCH.lock().unwrap() = Some((watch, exe.clone()));
        // A Windows game on Linux runs with Proton: Steam starts it, or the user does.
        if let Some(exe) = exe.as_deref().filter(|e| cfg!(unix) && ludonimbus_core::gamefolder::is_exe(e)) {
            if let Some(s) = savefind::Look::here().shortcut_of(exe) {
                ludonimbus_core::hostopen::open(format!("steam://rungameid/{}", s.game_id))?;
            }
            return Ok(());
        }
        if let Some(exe) = exe {
            let mut cmd = ludonimbus_core::paths::host_command(&exe);
            cmd.args(util::split_args(args.as_deref().unwrap_or("")));
            if let Some(dir) = exe.parent() {
                ludonimbus_core::paths::start_in(&mut cmd, dir);
            }
            cmd.spawn().map_err(|e| anyhow!(ludonimbus_core::tr!("无法启动 {}：{e}", "Couldn't start {}: {e}", exe.display())))?;
        }
        Ok(())
    })
    .await
}

/// Stop recording and suggest the folders that changed.
#[tauri::command]
pub async fn savefind_watch_stop() -> CmdResult<Vec<Candidate>> {
    blocking(|| {
        let (watch, exe) = WATCH.lock().unwrap().take().ok_or_else(|| anyhow!(ludonimbus_core::tr!("没有正在进行的记录", "No recording in progress")))?;
        Ok(watch.finish(exe.as_deref()))
    })
    .await
}

// ---------------------------------------------------------------------------
// SteamGridDB and artwork

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SgdbStatus {
    has_key: bool,
    key_page: String,
}

#[tauri::command]
pub async fn sgdb_status() -> CmdResult<SgdbStatus> {
    blocking(|| Ok(SgdbStatus { has_key: sgdb::load_key()?.is_some(), key_page: sgdb::KEY_PAGE.into() })).await
}

/// Check and save the user's API key.
#[tauri::command]
pub async fn sgdb_set_key(key: String) -> CmdResult<()> {
    blocking(move || {
        let key = key.trim().to_string();
        if key.is_empty() {
            bail!(ludonimbus_core::tr!("请填写 API Key", "Enter the API key"));
        }
        sgdb::search(&key, "Celeste")?;
        sgdb::store_key(&key)?;
        // Games still without artwork get SteamGridDB's now.
        crate::autoart::kick();
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn sgdb_clear_key() -> CmdResult<()> {
    blocking(sgdb::clear_key).await
}

fn key() -> Result<String> {
    sgdb::load_key()?.ok_or_else(|| anyhow!(ludonimbus_core::tr!("请先在设置里填写 SteamGridDB API Key", "Enter a SteamGridDB API key in Settings first")))
}

#[tauri::command]
pub async fn sgdb_search(term: String) -> CmdResult<Vec<SgdbGame>> {
    blocking(move || sgdb::search_loose(&key()?, &term)).await
}

#[tauri::command]
pub async fn sgdb_images(game_id: u64, kind: String) -> CmdResult<Vec<SgdbImage>> {
    blocking(move || sgdb::images(&key()?, game_id, &kind)).await
}

/// Send a game's artwork to the cloud in the background, so other devices
/// show it too (see `artsync`).
fn push_art(key: &str) {
    let key = key.to_string();
    std::thread::spawn(move || {
        let Ok(cfg) = config::load() else { return };
        if cfg.game(&key).is_none() {
            return;
        }
        if let Ok(Some(cloud)) = ludonimbus_core::cloud::open(&cfg) {
            let result = ludonimbus_core::cloud::gamedata::Folders::of(&cloud, &key).and_then(|at| artsync::push(cloud.files(), &at));
            if let Err(e) = result {
                ludonimbus_core::logger::log("app", format!("{key}: artwork upload failed: {e:#}"));
            }
        }
    });
}

/// Use a SteamGridDB image as a game's artwork, the user's choice; in Steam
/// too when `steam` (see `steamart`). `game`: the game on SteamGridDB it is
/// of. Remembered, so the picker searches for it next time and the kinds the
/// game still shows nothing of are picked from it (a game named in Chinese,
/// found on SteamGridDB by its English name).
///
/// Returns at once, with Ludonimbus showing the image: it goes into Steam
/// in the background ([`to_steam_later`]), and `art-steam` says how Steam
/// took it.
#[tauri::command]
pub async fn art_set_url(app: AppHandle, key: String, kind: String, url: String, steam: bool, game: Option<config::ArtGame>) -> CmdResult<steamart::Outcome> {
    blocking(move || {
        let file = sgdb::download(&url)?;
        let res = games::choose_art_here(&key, &kind, &file, Some(url));
        let _ = std::fs::remove_file(&file);
        res?;
        push_art(&key);
        if let Some(game) = game {
            remember_art_game(&key, game)?;
        }
        if steam {
            to_steam_later(app, key, kind);
        }
        Ok(steamart::Outcome::default())
    })
    .await
}

/// The newest artwork choice of each game's kind, numbered: only the newest
/// goes into Steam.
static ART_NEWEST: Mutex<BTreeMap<(String, String), u64>> = Mutex::new(BTreeMap::new());
/// Artwork goes into Steam one image at a time.
static ART_TO_STEAM: Mutex<()> = Mutex::new(());

/// Put the artwork just chosen into Steam in the background: Steam may
/// wait for its plugin before its files are written (see `steamart::Live`),
/// and Ludonimbus already shows the image. One at a time, and of several
/// choices made meanwhile only the newest. Emits `art-steam`
/// (`{ key, kind, outcome }` or `{ key, kind, error }`) when done.
fn to_steam_later(app: AppHandle, key: String, kind: String) {
    let at = (key.clone(), kind.clone());
    let n = {
        let mut newest = ART_NEWEST.lock().unwrap_or_else(|e| e.into_inner());
        let n = newest.entry(at.clone()).or_insert(0);
        *n += 1;
        *n
    };
    std::thread::spawn(move || {
        let _one = ART_TO_STEAM.lock().unwrap_or_else(|e| e.into_inner());
        if ART_NEWEST.lock().unwrap_or_else(|e| e.into_inner()).get(&at) != Some(&n) {
            // A newer choice goes in instead.
            return;
        }
        let Some(stored) = ludonimbus_core::localart::file(&key, &kind) else { return };
        let event = match games::choose_art_in_steam(&key, &kind, &stored, &steamart::Live) {
            Ok(outcome) => serde_json::json!({ "key": key, "kind": kind, "outcome": outcome }),
            Err(e) => {
                ludonimbus_core::logger::log("steamart", format!("{key}: the {kind} didn't go into Steam: {e:#}"));
                serde_json::json!({ "key": key, "kind": kind, "error": format!("{e:#}") })
            }
        };
        let _ = app.emit("art-steam", event);
    });
}

/// Remember the game on SteamGridDB the user took artwork from; when it is
/// another than before, look for the artwork the game still lacks there now.
fn remember_art_game(key: &str, game: config::ArtGame) -> Result<()> {
    let cfg = config::load()?;
    if cfg.require_game(key)?.art_game.as_ref() == Some(&game) {
        return Ok(());
    }
    games::update_game(key, |g| {
        g.art_game = Some(game);
        Ok(())
    })?;
    // Not tried with this game yet: due at once.
    let _ = ludonimbus_core::state::update_game(key, |s| s.art_auto = None);
    crate::autoart::kick();
    Ok(())
}

/// Use a local image as a game's artwork; in Steam too when `steam`.
/// Like [`art_set_url`], Steam takes it in the background.
#[tauri::command]
pub async fn art_set_file(app: AppHandle, key: String, kind: String, path: String, steam: bool) -> CmdResult<steamart::Outcome> {
    blocking(move || {
        games::choose_art_here(&key, &kind, Path::new(&path), Some("file".into()))?;
        push_art(&key);
        if steam {
            to_steam_later(app, key, kind);
        }
        Ok(steamart::Outcome::default())
    })
    .await
}

/// Which artwork of a game goes into Steam, and which of Steam's own images
/// can be put back.
#[tauri::command]
pub async fn art_steam_state(key: String) -> CmdResult<steamart::State> {
    blocking(move || {
        let cfg = config::load()?;
        Ok(steamart::state(&cfg, cfg.require_game(&key)?))
    })
    .await
}

/// Put back Steam's own image of one kind (「恢复 Steam 原来的」).
#[tauri::command]
pub async fn art_steam_restore(key: String, kind: String) -> CmdResult<steamart::Outcome> {
    blocking(move || {
        let cfg = config::load()?;
        let outcome = steamart::restore(&cfg, cfg.require_game(&key)?, &kind, &steamart::Live)?;
        push_art(&key);
        Ok(outcome)
    })
    .await
}

/// Who chose each kind of a game's artwork, for the picker.
#[tauri::command]
pub async fn art_choices(key: String) -> CmdResult<Vec<artsync::ChoiceView>> {
    blocking(move || {
        let cfg = config::load()?;
        let g = cfg.require_game(&key)?;
        Ok(steam::ART_KINDS.iter().map(|k| artsync::choice_view(&cfg, g, k)).collect())
    })
    .await
}

/// Go back to automatic for one kind of a game's artwork (on every device:
/// see `autoart::reset`).
#[tauri::command]
pub async fn art_auto(key: String, kind: String) -> CmdResult<steamart::Outcome> {
    blocking(move || {
        let cfg = config::load()?;
        let outcome = autoart::reset(&cfg, cfg.require_game(&key)?, &kind, &autoart::Live::new(&cfg), &steamart::Live)?;
        push_art(&key);
        Ok(outcome)
    })
    .await
}

#[tauri::command]
pub async fn pick_image() -> CmdResult<Option<String>> {
    blocking(|| {
        Ok(rfd::FileDialog::new()
            .set_title(ludonimbus_core::tr!("选择图片", "Choose an image"))
            .add_filter(ludonimbus_core::tr!("图片", "Images"), &["png", "jpg", "jpeg", "webp"])
            .pick_file()
            .map(|p| p.display().to_string()))
    })
    .await
}

// ---------------------------------------------------------------------------
// Steam

/// Add one game to Steam (Steam is closed and reopened when `close_steam`).
#[tauri::command]
pub async fn steam_add_game(key: String, account: String, close_steam: bool) -> CmdResult<u32> {
    blocking(move || {
        // Through the Steam plugin while Steam runs: nothing to close.
        if steam::can_add_live(&account) {
            return games::add_to_steam(&key, &account);
        }
        with_steam_closed(close_steam, || games::add_to_steam(&key, &account))
    })
    .await
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "SteamAddResult")]
pub struct BatchResult {
    key: String,
    error: Option<String>,
}

/// Add several games to Steam with one Steam restart, picking artwork from
/// SteamGridDB automatically when `auto_art`.
#[tauri::command]
pub async fn steam_add_games(keys: Vec<String>, account: String, auto_art: bool, close_steam: bool) -> CmdResult<Vec<BatchResult>> {
    blocking(move || {
        let cfg = config::load()?;
        if auto_art {
            // Artwork of what the games have none of yet, so the shortcuts
            // start with it.
            let src = autoart::Live::new(&cfg);
            for g in keys.iter().filter_map(|k| cfg.game(k)) {
                if !autoart::fill(&cfg, g, &src, &steam::ART_KINDS).is_empty() {
                    push_art(&g.key);
                }
            }
        }
        let add_all =
            || Ok(keys.iter().map(|k| BatchResult { key: k.clone(), error: games::add_to_steam(k, &account).err().map(|e| format!("{e:#}")) }).collect());
        // Through the Steam plugin while Steam runs: nothing to close.
        if steam::can_add_live(&account) {
            return add_all();
        }
        with_steam_closed(close_steam, add_all)
    })
    .await
}

/// Delete the Steam shortcut Ludonimbus created for a game.
#[tauri::command]
pub async fn steam_remove_game(key: String, close_steam: bool) -> CmdResult<()> {
    blocking(move || with_steam_closed(close_steam, || games::remove_from_steam(&key))).await
}
