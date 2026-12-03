//! Finding games on this PC: Steam non-Steam shortcuts (all accounts), Epic,
//! GOG and Xbox app installs, games installed with RecompLauncher,
//! recompilations unpacked or installed on their own, games with saves in
//! emulators' data folders, games Ludusavi finds saves for, and games in a
//! folder the user picks. Results from different sources can
//! describe the same game; `match_key`, `exe` and (for emulator games) the
//! rule and save patterns let the caller merge them.

use crate::adapters::Adapter;
use crate::config::{AppConfig, GameEntry};
use crate::{
    adapters, emugames, emulators, emulibrary, gamefolder, games, ludusavi, paths, ranprograms, recomplauncher, relocate, savefind, savelib, snapshot, steam,
    stores, util, wrapped, xbox,
};
use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default, TS)]
#[serde(rename_all = "camelCase", default)]
pub struct Found {
    /// Unique within one scan, e.g. `steam:123:4000000000`.
    pub id: String,
    pub name: String,
    /// `steam` (a non-Steam shortcut), a platform that installed it (`epic`,
    /// `gog`, `xbox`, `ea`, `ubisoft`, `rockstar`, `amazon`, `battlenet`),
    /// `recomplauncher`, `emulator` (saves in an emulator's data folder),
    /// `ludusavi` or `folder`.
    #[ts(
        type = r#""steam" | "epic" | "gog" | "xbox" | "ea" | "ubisoft" | "rockstar" | "amazon" | "battlenet" | "recomplauncher" | "emulator" | "ludusavi" | "folder""#
    )]
    pub source: String,
    /// The game platform it belongs to ([`crate::stores::PLATFORMS`]): the
    /// one that installed it, or, for saves of a game that isn't installed
    /// ([`Found::not_installed`]), the one it was played on, when that is
    /// known. `None`: a game of no platform (a folder's, an emulator's…).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = r#""steam" | "xbox" | "epic" | "gog" | "ea" | "ubisoft" | "rockstar" | "amazon" | "battlenet""#)]
    pub platform: Option<String>,
    /// Its id on that platform (a Steam app id, an Epic app name…).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub platform_id: Option<String>,
    /// Saves only: the game they belong to isn't installed on this device
    /// (an uninstalled game left them behind).
    pub not_installed: bool,
    /// How its platform starts it, when that is a link (`uplay://launch/…`).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub launch_uri: Option<String>,
    pub exe: Option<String>,
    pub install: Option<String>,
    pub args: String,
    pub steam_account: Option<String>,
    pub steam_appid: Option<u32>,
    pub adapter: Option<String>,
    pub adapter_name: Option<String>,
    /// Save patterns the scan worked out: one emulator game's saves, or a
    /// save folder picked in RecompLauncher (empty: the rule's or unknown).
    pub saves: Vec<String>,
    pub ludusavi_title: Option<String>,
    /// Save files found on this PC (0 when unknown).
    pub save_files: usize,
    pub save_bytes: u64,
    pub save_sample: Vec<String>,
    /// Steam Cloud already keeps these saves in sync.
    pub steam_cloud: bool,
    /// A store game installed through Steam.
    pub store_game: bool,
    /// Its app id in Steam, when it is known which installed game it is:
    /// such a game is added as one Steam installed ([`crate::steamcloud`]).
    pub store_appid: Option<u32>,
    /// Key of the library entry for this game, when already added.
    pub added_key: Option<String>,
    /// Saves only in the registry (not supported yet).
    pub registry_only: bool,
    /// Where the install was found for a game known by its saves ("epic",
    /// "gog", "xbox", "registry", "folder").
    pub install_store: Option<String>,
    /// Normalized name for matching results from different sources.
    pub match_key: String,
    /// The emulator a game of an emulator runs in (its name), when the saves
    /// are this game's own.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub emulator: Option<String>,
    /// An emulator itself, all its games' saves at once: no version of one
    /// game (「存档转换」 doesn't offer it).
    pub whole_emulator: bool,
    /// The icon of the program it runs on (an emulator's, its platform's),
    /// filled in by the app.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub logo: Option<String>,
    /// The game's own icon (its program's, the one Steam keeps), filled in
    /// by the app.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub icon: Option<String>,
    /// The key it was managed under on this device before: its Steam
    /// shortcut still goes through Ludonimbus, and the library doesn't have
    /// it any more ([`wrapped`]). Added again, it keeps that key.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub wrapped_key: Option<String>,
    /// The cloud's game whose saves it continued under that key, when that
    /// one has another key (an emulator's game on the Switch's own card).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub record: Option<String>,
    /// Where its platform keeps the saves it syncs (the Epic Games
    /// Launcher's cloud save folder), as save patterns: used when no rule
    /// and no Ludusavi title know the game ([`quick`]).
    #[serde(skip)]
    #[ts(skip)]
    pub store_saves: Vec<String>,
}

/// Lowercase letters and digits (any script) only: "Hollow Knight™" →
/// "hollowknight".
pub fn match_key(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// One of Ludonimbus's own programs, never a game, though Steam lists one
/// once the handheld screen is added to it: the app (`ludonimbus-app`, the
/// Linux `Ludonimbus*.AppImage`), the launch wrapper (`ludonimbus-run`), the
/// background service (`ludonimbus-agent`), the command line
/// (`ludonimbus`), and anything in the folder Linux keeps the wrapper and
/// service in (`~/.config/Ludonimbus/bin`).
pub fn is_own_program(path: &Path) -> bool {
    let p = PathBuf::from(util::native_sep(&util::unquote(&path.to_string_lossy())));
    if util::file_name_lower(&p).starts_with("ludonimbus") {
        return true;
    }
    let bin = crate::paths::data_dir().join("bin");
    p.parent().is_some_and(|d| util::same_path(&d.to_string_lossy(), &bin.to_string_lossy()))
}

/// A shortcut to a store's own client, not to a game in it (one that starts
/// a game says which in its launch options): Windows' clients, and the ones
/// DroidDeck (Android) brings as programs of its own.
fn is_store_client(exe: &str, args: &str) -> bool {
    const CLIENTS: [&str; 17] = [
        "steam.exe",
        "epicgameslauncher.exe",
        "galaxyclient.exe",
        "battle.net.exe",
        "battle.net launcher.exe",
        "eadesktop.exe",
        "ealauncher.exe",
        "origin.exe",
        "upc.exe",
        "uplay.exe",
        "ubisoftconnect.exe",
        "rockstar games launcher.exe",
        "amazon games.exe",
        "heroic",
        "lutris",
        "playnite.desktopapp.exe",
        "playnite.fullscreenapp.exe",
    ];
    let name = util::file_name_lower(Path::new(exe));
    args.trim().is_empty() && (CLIENTS.contains(&name.as_str()) || exe.starts_with("/usr/local/bin/droiddeck-"))
}

fn found(source: &str, id: String, name: String) -> Found {
    // A game a platform installed (`epic:<app name>`) belongs to it.
    let (platform, platform_id) = match id.split_once(':') {
        Some((p, rest)) if p == source && source != "steam" && stores::is_platform(source) => (Some(source.to_string()), Some(rest.to_string())),
        _ => (None, None),
    };
    Found { match_key: match_key(&name), id, name, source: source.into(), platform, platform_id, ..Default::default() }
}

/// Fast sources: Steam shortcuts, Epic, GOG, Xbox app, the EA app, Ubisoft
/// Connect, Rockstar, Amazon Games, Battle.net (Heroic on Linux),
/// RecompLauncher, and games with saves in emulators' data folders. Names
/// are looked up in Ludusavi's database for games without a built-in rule.
pub fn quick(cfg: &AppConfig) -> Vec<Found> {
    let mut out = steam_shortcuts(cfg);
    let mut seen: HashSet<String> = out.iter().filter_map(|f| f.exe.as_deref().map(util::norm_path)).collect();
    // Games RecompLauncher already put in Steam (`--play <id>`).
    let in_steam: HashSet<String> = out
        .iter()
        .filter(|f| f.exe.as_deref().is_some_and(|e| recomplauncher::is_launcher(Path::new(e))))
        .filter_map(|f| recomplauncher::play_id(&f.args))
        .collect();
    let mut more = platform_records();
    more.extend(stores::chosen_games(cfg));
    more.extend(recomplauncher_games(None).into_iter().filter(|f| !in_steam.contains(f.id.trim_start_matches("recomplauncher:"))));
    for f in more {
        // A shortcut managed here before whose program isn't known any more:
        // the game its platform installed in the folder it starts in.
        if let Some(o) = out.iter_mut().find(|o| starts_in(o, &f)) {
            seen.extend(f.exe.as_deref().map(util::norm_path));
            (o.exe, o.platform, o.platform_id, o.launch_uri) = (f.exe, f.platform, f.platform_id, f.launch_uri);
            continue;
        }
        // The same game may already be in Steam as a non-Steam shortcut:
        // that one stands for it, as a game of its platform.
        if let Some(exe) = f.exe.as_deref().map(util::norm_path) {
            if !seen.insert(exe.clone()) {
                if let Some(o) = out.iter_mut().find(|o| o.platform.is_none() && o.exe.as_deref().map(util::norm_path).as_deref() == Some(exe.as_str())) {
                    o.platform = f.platform;
                    o.platform_id = f.platform_id;
                    o.launch_uri = f.launch_uri;
                }
                continue;
            }
        }
        out.push(f);
    }
    let here = rule_programs();
    push_rule_games(&mut out, &here);
    // Emulator games: in the data folders of emulators in Steam, in the
    // library or elsewhere on this device, and in each emulator's usual folders.
    let programs: Vec<PathBuf> =
        out.iter().filter_map(|f| f.exe.as_deref().map(PathBuf::from)).chain(cfg.games.iter().filter_map(|g| g.exe.clone())).chain(here).collect();
    push_new_emulator_games(&mut out, emulator_games(&programs, true));
    attach_ludusavi_titles(&mut out);
    shortcut_titles(&mut out);
    xbox_containers(&mut out);
    store_saves(&mut out);
    mark_added(cfg, &mut out);
    out
}

/// Whether `o`, a shortcut managed here before ([`managed_before`]) whose
/// program isn't known, starts in the folder the game `f` is installed in.
fn starts_in(o: &Found, f: &Found) -> bool {
    if o.wrapped_key.is_none() || o.exe.is_some() || o.adapter.is_some() || f.platform.is_none() {
        return false;
    }
    let Some(dir) = o.install.as_deref().filter(|d| !d.trim().is_empty()).map(util::norm_path) else { return false };
    let Some(exe) = f.exe.as_deref().map(Path::new) else { return false };
    let homes = [f.install.clone().filter(|d| !d.trim().is_empty()), exe.parent().map(|p| p.to_string_lossy().into_owned())];
    homes.into_iter().flatten().map(|h| util::norm_path(&h)).any(|h| dir == h || dir.starts_with(&format!("{h}{}", std::path::MAIN_SEPARATOR)))
}

/// The games the platforms' own records name, Steam's aside: Epic's
/// manifests, GOG's registry keys, the Xbox app's folders, and what the
/// other launchers registered with Windows (Heroic's on Linux).
pub fn platform_records() -> Vec<Found> {
    let mut out = epic_installed();
    out.extend(gog_games());
    out.extend(xbox_games());
    out.extend(stores::installed_games());
    out
}

/// Xbox app games Ludusavi's database doesn't know keep their saves in
/// their package's containers: those, with the files there now, once the
/// Xbox app made the package's data folder.
fn xbox_containers(list: &mut [Found]) {
    for f in list.iter_mut().filter(|f| f.source == "xbox" && f.adapter.is_none() && f.ludusavi_title.is_none() && f.saves.is_empty()) {
        let Some(pattern) = crate::installs::containers_pattern(f) else { continue };
        let probe = GameEntry { key: "scan".into(), name: f.name.clone(), saves: vec![pattern.clone()], ..Default::default() };
        if let Ok((files, _)) = snapshot::scan(&probe) {
            f.save_files = files.len();
            f.save_bytes = files.iter().map(|x| x.size).sum();
            f.save_sample = files.iter().take(5).map(|x| x.abs.to_string_lossy().into_owned()).collect();
        }
        f.saves = vec![pattern];
    }
}

/// Games no rule and no Ludusavi title know whose platform says where it
/// keeps their saves (Epic's cloud save folder): those, with the files there now.
fn store_saves(list: &mut [Found]) {
    for f in list.iter_mut().filter(|f| f.adapter.is_none() && f.ludusavi_title.is_none() && f.saves.is_empty() && !f.store_saves.is_empty()) {
        f.saves = std::mem::take(&mut f.store_saves);
        let probe = GameEntry {
            key: "scan".into(),
            name: f.name.clone(),
            saves: f.saves.clone(),
            install: f.install.as_deref().map(PathBuf::from),
            ..Default::default()
        };
        if let Ok((files, _)) = snapshot::scan(&probe) {
            f.save_files = files.len();
            f.save_bytes = files.iter().map(|x| x.size).sum();
            f.save_sample = files.iter().take(5).map(|x| x.abs.to_string_lossy().into_owned()).collect();
        }
    }
}

/// Epic's cloud save folder of a game (`CloudSaveFolder` in its catalog
/// entry: `{AppData}/Remedy/AlanWake2/{EpicID}/`) as a save pattern: Epic's
/// `{AppData}` is the local AppData folder, `{UserDir}` Documents,
/// `{EpicID}` the account's id (any). `None` for a folder it can't say.
pub fn epic_save_pattern(folder: &str) -> Option<String> {
    let mut out = String::new();
    let mut rest = folder.trim().replace('\\', "/");
    while let Some(start) = rest.find('{') {
        let end = rest[start..].find('}').map(|e| start + e)?;
        let token = rest[start + 1..end].to_ascii_lowercase();
        out.push_str(&rest[..start]);
        out.push_str(match token.as_str() {
            "appdata" => "{localappdata}",
            "userdir" => "{documents}",
            "userprofile" => "{home}",
            "usersavedgames" => "{home}/Saved Games",
            "installdir" => "{install}",
            "epicid" => "*",
            _ => return None,
        });
        rest = rest[end + 1..].to_string();
    }
    out.push_str(&rest);
    let out = out.trim_end_matches('/').to_string();
    // A folder of its own, not a whole root.
    (out.matches('/').count() >= 1 && out.starts_with('{')).then(|| format!("{out}/**"))
}

/// Add emulator games that no result (e.g. a Steam shortcut that starts the
/// game) already stands for. Such a result gets what the emulator says of
/// the game and it doesn't: how to start it, its saves here.
fn push_new_emulator_games(out: &mut Vec<Found>, games: Vec<Found>) {
    for f in games {
        let Some(o) = out.iter_mut().find(|o| !o.saves.is_empty() && o.adapter == f.adapter && o.saves == f.saves) else {
            out.push(f);
            continue;
        };
        if o.exe.is_none() {
            (o.exe, o.install, o.args) = (f.exe, f.install, f.args);
        } else if o.args.trim().is_empty() && matches!((&o.exe, &f.exe), (Some(a), Some(b)) if util::same_path(a, b)) {
            o.args = f.args;
        }
        if o.save_files == 0 {
            (o.save_files, o.save_bytes, o.save_sample) = (f.save_files, f.save_bytes, f.save_sample);
        }
    }
}

/// Games with a rule of their own (recompilations, ports) whose program is
/// on this device and that nothing else lists: installed on their own,
/// unpacked somewhere. Of several copies the first (installed, then the one
/// unpacked last).
fn push_rule_games(out: &mut Vec<Found>, programs: &[PathBuf]) {
    for p in programs {
        let Some(a) = adapters::detect(p).filter(|a| !a.is_emulator()) else { continue };
        let listed =
            out.iter().any(|f| f.adapter.as_deref() == Some(a.key.as_str()) || f.exe.as_deref().is_some_and(|e| util::same_path(e, &p.to_string_lossy())));
        if !listed && p.is_file() {
            out.push(folder_found(&gamefolder::game_dir_of(p), p));
        }
    }
}

/// An emulator on this device, for adding its games one by one.
#[derive(Debug, Clone, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct EmulatorHere {
    /// Its rule.
    pub key: String,
    pub name: String,
    /// What it emulates ("Switch 模拟器").
    pub platform: Option<String>,
    /// Its program, when it was found (a Steam shortcut, a game in the
    /// library, a drive's games folder).
    pub exe: Option<String>,
    /// The games with saves in its data folder.
    pub games: usize,
    /// Its own icon (filled in by the app).
    pub logo: Option<String>,
}

/// Programs on this device that may be emulators: Steam shortcuts, the
/// library's games, and the emulators kept, installed or run here.
fn known_programs(cfg: &AppConfig) -> Vec<PathBuf> {
    steam_shortcuts(cfg)
        .iter()
        .filter_map(|f| f.exe.as_deref().map(PathBuf::from))
        .chain(cfg.games.iter().filter_map(|g| g.exe.clone()))
        .chain(rule_programs())
        .collect()
}

/// The programs a built-in rule knows, wherever they are on this device: the
/// emulators the user added, the ones on other drives (a Steam Deck's SD
/// card), what is installed, and what the user ran (unpacked anywhere).
fn rule_programs() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = emulibrary::load().into_iter().map(|e| e.exe).collect();
    out.extend(drive_programs(&paths::extra_drives()));
    out.extend(linux_programs());
    out.extend(windows_programs());
    out.extend(ranprograms::known());
    out
}

/// The emulators on this device that keep saves by game: the ones whose
/// program was found, and the ones whose data folder has games with saves.
pub fn emulators_here(cfg: &AppConfig) -> Vec<EmulatorHere> {
    let programs = known_programs(cfg);
    let mut out = Vec::new();
    for a in adapters::builtin().iter().filter(|a| a.is_emulator() && !a.game_saves.is_empty()) {
        let exe = programs.iter().find(|p| p.is_file() && adapters::detect_with(p, "").is_some_and(|d| d.adapter.key == a.key));
        let games = games_of(a, exe.map(PathBuf::as_path)).len();
        if exe.is_none() && games == 0 {
            continue;
        }
        out.push(EmulatorHere {
            key: a.key.clone(),
            name: exe.map(|e| crate::emulibrary::display_name(a, e)).unwrap_or_else(|| a.name.clone()),
            platform: a.platform.clone(),
            exe: exe.map(|e| e.to_string_lossy().into_owned()),
            games,
            logo: None,
        });
    }
    // The ones with games first, then by name.
    out.sort_by(|x, y| (y.games > 0).cmp(&(x.games > 0)).then_with(|| x.name.to_lowercase().cmp(&y.name.to_lowercase())));
    out
}

/// The games with saves in the data folder of the emulator `key` (`exe`:
/// its program, where its folder may be; else its usual folders).
pub fn games_of_emulator(key: &str, exe: Option<&Path>) -> Vec<Found> {
    adapters::builtin().iter().find(|a| a.key == key && a.is_emulator()).map(|a| games_of(a, exe)).unwrap_or_default()
}

fn games_of(a: &'static Adapter, exe: Option<&Path>) -> Vec<Found> {
    let install = exe.and_then(|e| adapters::detect_with(e, "").and_then(|d| d.install).or_else(|| e.parent().map(Path::to_path_buf)));
    let mut out = Vec::new();
    place_games(a, exe.map(Path::to_path_buf), install, &mut out);
    out
}

/// A game file the user picked (an .nsp, a disc image, an .rpx…): the
/// emulator on this device that plays it and which game it is, as a result
/// to add like a scanned one (with the launch options that start it).
/// `None` when no emulator here recognises it.
pub fn game_file(cfg: &AppConfig, file: &Path) -> Option<Found> {
    let programs = known_programs(cfg);
    for exe in programs.iter().filter(|p| p.is_file()) {
        let Some(d) = adapters::detect_with(exe, "") else { continue };
        if let Some(f) = game_file_with(d.adapter, exe, file) {
            return Some(f);
        }
    }
    None
}

/// `file` as a game of the emulator `a` at `exe`, when it is one.
pub fn game_file_with(a: &'static Adapter, exe: &Path, file: &Path) -> Option<Found> {
    if !a.is_emulator() {
        return None;
    }
    let g = emulators::identify_file(a, exe, file)?;
    let label = adapters::label(a, Some(&g));
    let stem = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut f = found("emulator", format!("emulator:{}:{}:{}", a.key, g.variant, g.id), g.name.clone().unwrap_or(stem));
    f.adapter = Some(a.key.clone());
    f.adapter_name = Some(label);
    f.saves = g.saves(a);
    f.emulator = Some(a.name.clone());
    f.exe = Some(exe.to_string_lossy().into_owned());
    f.install =
        adapters::detect_with(exe, "").and_then(|d| d.install).or_else(|| exe.parent().map(Path::to_path_buf)).map(|p| p.to_string_lossy().into_owned());
    f.args = emulators::launch_args(a, file).unwrap_or_default();
    Some(f)
}

/// Games with saves in emulators' data folders (see [`emugames`]):
/// one result per game, with that game's save patterns. `programs` are
/// exes on this PC (only emulators are used); `usual_places` also looks in
/// each emulator's default data folders.
pub fn emulator_games(programs: &[PathBuf], usual_places: bool) -> Vec<Found> {
    let mut places: Vec<(&'static Adapter, Option<PathBuf>, Option<PathBuf>)> = Vec::new();
    for exe in programs {
        let Some(d) = adapters::detect_with(exe, "") else { continue };
        if !d.adapter.is_emulator() || d.adapter.game_saves.is_empty() || !exe.is_file() {
            continue;
        }
        let install = d.install.clone().or_else(|| exe.parent().map(Path::to_path_buf));
        if !places.iter().any(|(a, e, _)| a.key == d.adapter.key && e.as_deref().is_some_and(|e| util::same_path(&e.to_string_lossy(), &exe.to_string_lossy())))
        {
            places.push((d.adapter, Some(exe.clone()), install));
        }
    }
    if usual_places {
        for a in adapters::builtin().iter().filter(|a| a.is_emulator() && !a.game_saves.is_empty()) {
            places.push((a, None, None));
        }
    }
    let mut out: Vec<Found> = Vec::new();
    for (a, exe, install) in places {
        place_games(a, exe, install, &mut out);
    }
    out
}

/// The games with saves in one emulator's data folder (`install`: where
/// the emulator is), added to `out` unless there already.
fn place_games(a: &'static Adapter, exe: Option<PathBuf>, install: Option<PathBuf>, out: &mut Vec<Found>) {
    for g in emugames::games(a, install.as_deref()) {
        let saves = g.game.saves(a);
        if out.iter().any(|f| f.adapter.as_deref() == Some(a.key.as_str()) && f.saves == saves) {
            continue;
        }
        let probe = GameEntry {
            key: "scan".into(),
            name: a.name.clone(),
            adapter: Some(a.key.clone()),
            exe: exe.clone(),
            install: install.clone(),
            saves: saves.clone(),
            ..Default::default()
        };
        let Ok((files, _)) = snapshot::scan(&probe) else { continue };
        if files.is_empty() {
            continue;
        }
        let name = g.game.name.clone().unwrap_or_else(|| adapters::label(a, Some(&g.game)));
        let mut f = emulator_found(a, &g.game, name, exe.as_deref(), install.as_deref(), &g.args);
        f.save_files = files.len();
        f.save_bytes = files.iter().map(|x| x.size).sum();
        f.save_sample = files.iter().take(5).map(|x| x.abs.to_string_lossy().into_owned()).collect();
        out.push(f);
    }
}

/// One game of an emulator, as a result that [`crate::games::add_found`]
/// adds: its saves by the rule's `gameSaves`, started by `exe` with `args`
/// when the emulator's program is known.
pub fn emulator_found(a: &Adapter, g: &crate::emulators::EmuGame, name: String, exe: Option<&Path>, install: Option<&Path>, args: &str) -> Found {
    let mut f = found("emulator", format!("emulator:{}:{}:{}", a.key, g.variant, g.id), name);
    f.adapter = Some(a.key.clone());
    f.adapter_name = Some(adapters::label(a, Some(g)));
    f.saves = g.saves(a);
    f.emulator = Some(a.name.clone());
    if let Some(e) = exe {
        f.exe = Some(e.to_string_lossy().into_owned());
        f.install = install.map(|p| p.to_string_lossy().into_owned());
        f.args = args.to_string();
    }
    f
}

fn steam_shortcuts(cfg: &AppConfig) -> Vec<Found> {
    let Some(root) = steam::root(cfg) else { return Vec::new() };
    // The selected account first, so a game added to several accounts is
    // offered from that one.
    let mut accounts: Vec<String> = steam::accounts(&root).into_iter().map(|a| a.id).collect();
    if let Some(def) = steam::default_account(cfg, &root) {
        accounts.retain(|a| *a != def);
        accounts.insert(0, def);
    }
    let cached = savelib::cached(cfg);
    let mut out: Vec<Found> = Vec::new();
    let mut seen = HashSet::new();
    for account in accounts {
        let Ok(list) = games::shortcut_candidates(cfg, &account) else { continue };
        for c in list {
            if c.wrapped_key.is_some() && c.added_key.is_none() {
                // Managed here before, and not in the library any more: once,
                // and instead of a plain shortcut to it in another account.
                if let Some(f) = managed_before(cfg, &account, &c, &cached).filter(|f| !out.iter().any(|o| o.wrapped_key == f.wrapped_key)) {
                    let emulator = f.adapter.as_deref().and_then(adapters::find).is_some_and(Adapter::is_emulator);
                    if let Some(exe) = f.exe.as_deref().filter(|_| !emulator || !f.args.trim().is_empty()) {
                        seen.insert(format!("{}\0{}", util::norm_path(exe), f.args.trim()));
                    }
                    out.push(f);
                }
                continue;
            }
            // Ludonimbus itself (the handheld screen's shortcut).
            if c.wrapped_key.is_none() && is_own_program(Path::new(&c.exe)) {
                continue;
            }
            if c.added_key.is_none() && is_store_client(&c.exe, &c.launch_options) {
                continue;
            }
            // One emulator starts many games: the launch options tell them apart.
            if !seen.insert(format!("{}\0{}", util::norm_path(&c.exe), c.launch_options.trim())) {
                continue;
            }
            let mut f = found("steam", format!("steam:{account}:{}", c.appid), c.suggested_name.clone());
            f.exe = Some(c.exe.clone());
            f.install = (!c.start_dir.is_empty()).then(|| c.start_dir.clone());
            f.args = c.launch_options.clone();
            f.steam_account = Some(account.clone());
            f.steam_appid = Some(c.appid);
            f.adapter = c.adapter.clone();
            f.adapter_name = c.adapter_name.clone();
            f.saves = c.saves.clone();
            f.added_key = c.added_key.clone();
            // An added shortcut may point at the wrapper: describe it from
            // the library entry instead.
            if let Some(g) = c.added_key.as_deref().and_then(|k| cfg.game(k)) {
                if f.adapter != g.adapter {
                    f.adapter_name = None;
                }
                f.adapter = g.adapter.clone();
                f.ludusavi_title = g.ludusavi_title.clone();
                f.name = g.name.clone();
            }
            out.push(f);
        }
    }
    out
}

/// A shortcut that goes through Ludonimbus for a game the library doesn't
/// have ([`wrapped`]): the game it starts, described by what the cloud knows
/// of its key and what the shortcut was before. `None` once another one
/// stands for the same key.
fn managed_before(cfg: &AppConfig, account: &str, c: &games::ShortcutCandidate, cached: &savelib::Cached) -> Option<Found> {
    let key = c.wrapped_key.clone()?;
    let root = steam::root(cfg)?;
    let sc = steam::find_shortcut(&root, account, c.appid).ok().flatten()?;
    let before = wrapped::before(account, &sc);
    // The cloud's game of that key; else the one a device says it continues.
    let have = cached.presence.iter().flat_map(|p| &p.games).find(|h| h.key == key && h.added && !h.record.is_empty() && h.record != key);
    let record = have.map(|h| h.record.clone()).filter(|r| cached.games.iter().any(|g| g.key == *r));
    let def = cached.games.iter().find(|g| g.key == key).or_else(|| cached.games.iter().find(|g| Some(&g.key) == record.as_ref()));
    let named = have.and_then(|h| h.platform.split_once(':')).map(|(_, rule)| rule.to_string());
    let rule = def.and_then(|d| d.adapter.clone()).or(named).filter(|r| adapters::find(r).is_some());
    let exe = wrapped::program(&before, rule.as_deref().and_then(adapters::find));
    let args = before.original.launch_options.clone();
    let rec = exe.as_deref().and_then(|e| games::recognize(e, &args, rule.as_deref()));
    // Named as the cloud's game of that key is, else as in Steam.
    let name = match def.filter(|d| d.key == key) {
        Some(d) => d.name.clone(),
        None if c.name_corrupted => rec.as_ref().map(games::Recognized::default_name).or_else(|| def.map(|d| d.name.clone())).unwrap_or_else(|| key.clone()),
        None => c.name.clone(),
    };
    let mut f = found("steam", format!("steam:{account}:{}", c.appid), name);
    f.adapter = rec.as_ref().map(|r| r.adapter.key.clone()).or(rule);
    f.adapter_name = match (&rec, f.adapter.as_deref().and_then(adapters::find)) {
        (Some(r), _) => Some(r.label()),
        (None, Some(a)) => Some(adapters::label(a, None)),
        _ => None,
    };
    f.saves = def.map(|d| d.saves.clone()).filter(|s| !s.is_empty()).or_else(|| rec.as_ref().map(games::Recognized::saves)).unwrap_or_default();
    f.ludusavi_title = def.and_then(|d| d.ludusavi_title.clone());
    f.exe = exe.map(|e| e.to_string_lossy().into_owned());
    f.install = (!before.original.start_dir.is_empty()).then(|| before.original.start_dir.clone());
    f.args = args;
    f.steam_account = Some(account.to_string());
    f.steam_appid = Some(c.appid);
    f.wrapped_key = Some(key);
    f.record = record;
    Some(f)
}

/// The account to look in: the given one, else the one in use.
fn steam_account(cfg: &AppConfig, account: Option<&str>) -> Option<String> {
    account.map(str::to_string).or_else(|| steam::default_account(cfg, &steam::root(cfg)?))
}

/// The shortcut `appid` of `account` that isn't in the library: not a
/// store's client, nor Ludonimbus itself.
fn steam_shortcut(cfg: &AppConfig, account: Option<&str>, appid: u32) -> Option<Found> {
    let account = steam_account(cfg, account)?;
    steam_shortcuts(cfg).into_iter().find(|f| f.steam_appid == Some(appid) && f.steam_account.as_deref() == Some(account.as_str()) && f.added_key.is_none())
}

/// What the game Steam knows as `appid` is called (one it installed, or a
/// shortcut of `account`), when [`add_steam_game`] can be asked to add it:
/// not one of Steam's tools, a store's client or Ludonimbus itself.
pub fn steam_game_name(cfg: &AppConfig, account: Option<&str>, appid: u32) -> Option<String> {
    crate::steamcloud::installed_game(cfg, appid).map(|a| a.name).or_else(|| steam_shortcut(cfg, account, appid).map(|f| f.name))
}

/// Add the game Steam knows as `appid`, with the saves known for it: one
/// Steam installed as Steam's own adding does ([`crate::steamcloud::add`]), a
/// shortcut keeping its shortcut. Fails when its saves aren't known.
pub fn add_steam_game(cfg: &AppConfig, account: Option<&str>, appid: u32) -> Result<GameEntry> {
    if crate::steamcloud::installed_game(cfg, appid).is_some() {
        let account = steam_account(cfg, account).ok_or_else(|| anyhow!(crate::tr!("没有找到 Steam 账号", "No Steam account found")))?;
        return crate::steamcloud::add(cfg, &account, appid, games::FoundChoice::default(), false);
    }
    let f = steam_shortcut(cfg, account, appid).ok_or_else(|| anyhow!(crate::tr!("Steam 里没有这个游戏", "This game isn't in Steam")))?;
    let mut list = vec![f];
    attach_ludusavi_titles(&mut list);
    shortcut_titles(&mut list);
    let mut f = list.remove(0);
    // Managed here before, and its program isn't known any more ([`quick`]).
    if f.wrapped_key.is_some() && f.exe.is_none() {
        if let Some(p) = platform_records().into_iter().find(|p| starts_in(&f, p)) {
            (f.exe, f.platform, f.platform_id, f.launch_uri) = (p.exe, p.platform, p.platform_id, p.launch_uri);
        }
    }
    // The store DroidDeck installed it from.
    if let Some(p) =
        stores::installed_games().into_iter().find(|p| p.exe.is_some() && p.exe.as_deref().map(util::norm_path) == f.exe.as_deref().map(util::norm_path))
    {
        f.platform = p.platform;
        f.platform_id = p.platform_id;
    }
    games::add_found(&f, games::FoundChoice::default())
}

fn epic_manifest_dir() -> PathBuf {
    let base = std::env::var_os("PROGRAMDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
    base.join("Epic").join("EpicGamesLauncher").join("Data").join("Manifests")
}

/// Where the Epic Games Launcher installed for one user (since 2025, in
/// `%LOCALAPPDATA%\Epic Games\Launcher`) keeps its records:
/// `%LOCALAPPDATA%\com.epicgames.eglv2`.
fn epic_v2_dir() -> Option<PathBuf> {
    dirs::data_local_dir().map(|d| d.join("com.epicgames.eglv2"))
}

/// The games the Epic Games Launcher installed, from the records of both
/// launchers (the one installed per user since 2025 and the older one),
/// one per app name.
pub fn epic_installed() -> Vec<Found> {
    let mut out = epic_v2_dir().map(|d| epic_v2_games(&d)).unwrap_or_default();
    for f in epic_games(&epic_manifest_dir()) {
        let same_exe = |o: &Found| matches!((&o.exe, &f.exe), (Some(a), Some(b)) if util::same_path(a, b));
        if !out.iter().any(|o| o.id == f.id || same_exe(o)) {
            out.push(f);
        }
    }
    out
}

/// The folders the Epic Games Launcher installs games to: the one its
/// settings name for new games, and those of the games it installed.
pub fn epic_libraries() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let mut push = |p: PathBuf| {
        if p.is_dir() && !out.iter().any(|o| util::same_path(&o.to_string_lossy(), &p.to_string_lossy())) {
            out.push(p);
        }
    };
    for f in epic_installed() {
        if let Some(parent) = f.install.as_deref().and_then(|i| Path::new(i).parent()) {
            push(parent.to_path_buf());
        }
    }
    if let Some(d) = epic_v2_dir().and_then(|d| epic_v2_default_dir(&std::fs::read_to_string(d.join("settings").join("app-settings.json")).ok()?)) {
        push(d);
    }
    out
}

/// The folder new games go to, from the launcher's `settings\app-settings.json`.
pub fn epic_v2_default_dir(settings: &str) -> Option<PathBuf> {
    let v: serde_json::Value = serde_json::from_str(settings).ok()?;
    v["defaultInstallDir"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(PathBuf::from)
}

/// Games the Epic Games Launcher installed for one user (`dir`: its
/// records, [`epic_v2_dir`]): `installations.jsonl` and the names its
/// catalog cache keeps.
pub fn epic_v2_games(dir: &Path) -> Vec<Found> {
    let Ok(installs) = std::fs::read_to_string(dir.join("installations.jsonl")) else { return Vec::new() };
    let catalog = std::fs::read_to_string(dir.join("cache").join("prod").join("catalog-cache.json")).unwrap_or_default();
    epic_v2_parse(&installs, &catalog).into_iter().filter(|f| f.exe.as_deref().is_some_and(|e| Path::new(e).is_file())).collect()
}

/// [`epic_v2_games`] over the files' text, before checking the programs are
/// there. `installations.jsonl` is a journal: a header line, then one line
/// each time an installation changed, the last line of an installation
/// being what it is now. Engines (`namespace: ue`), Fab plugins and add-ons
/// (`parentInstallationId`) are left out, and so is a game whose first
/// download hasn't finished (no `version` yet; an update keeps the one
/// installed). Names come from the catalog cache (`items.<itemId>.item.title`),
/// else the game's folder.
pub fn epic_v2_parse(installs: &str, catalog: &str) -> Vec<Found> {
    let mut latest: Vec<(String, serde_json::Value)> = Vec::new();
    for line in installs.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { continue };
        let Some(id) = v["installationId"].as_str().map(str::to_string) else { continue };
        latest.retain(|(i, _)| *i != id);
        latest.push((id, v));
    }
    let catalog: serde_json::Value = serde_json::from_str(catalog).unwrap_or_default();
    let mut out: Vec<Found> = Vec::new();
    for (_, v) in latest {
        let text = |k: &str| v[k].as_str().map(str::trim).unwrap_or("").to_string();
        let (dir, launch, app) = (text("dir"), text("launchExecutable"), text("artifactId"));
        let installed = v["version"].as_str().is_some_and(|s| !s.is_empty()) || (v["complete"].as_bool() == Some(true) && v["pendingVersion"].is_null());
        let addon = v["parentInstallationId"].as_str().is_some_and(|s| !s.is_empty()) || v["isFab"].as_bool() == Some(true);
        if dir.is_empty() || launch.is_empty() || app.is_empty() || !installed || addon || text("namespace") == "ue" {
            continue;
        }
        let folder = Path::new(&util::native_sep(&dir)).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let item = &catalog["items"][text("itemId")]["item"];
        let title = item["title"].as_str().map(str::trim).filter(|t| !t.is_empty()).map(str::to_string);
        let name = clean_store_name(&title.unwrap_or(folder));
        if name.is_empty() || out.iter().any(|o| o.id == format!("epic:{app}")) {
            continue;
        }
        let exe = Path::new(&util::native_sep(&dir)).join(util::native_sep(&launch));
        let mut f = found("epic", format!("epic:{app}"), name);
        f.adapter = adapters::detect(&exe).map(|a| a.key.clone());
        f.exe = Some(exe.to_string_lossy().into_owned());
        f.install = Some(util::native_sep(&dir));
        f.args = text("launchCommand");
        f.store_saves = item["customAttributes"]["CloudSaveFolder"]["value"].as_str().and_then(epic_save_pattern).into_iter().collect();
        out.push(f);
    }
    out
}

/// Games installed by the Epic Games Launcher (`*.item` manifests).
pub fn epic_games(dir: &Path) -> Vec<Found> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else { return out };
    for e in rd.flatten() {
        if e.path().extension().is_none_or(|x| !x.eq_ignore_ascii_case("item")) {
            continue;
        }
        let Some(v) = std::fs::read_to_string(e.path()).ok().and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok()) else {
            continue;
        };
        if v["bIsIncompleteInstall"].as_bool() == Some(true) {
            continue;
        }
        // Skip add-ons / DLC that share the main game's folder.
        if v["bIsApplication"].as_bool() == Some(false) {
            continue;
        }
        let name = v["DisplayName"].as_str().unwrap_or("").trim().to_string();
        let install = v["InstallLocation"].as_str().unwrap_or("").to_string();
        let launch = v["LaunchExecutable"].as_str().unwrap_or("").to_string();
        if name.is_empty() || install.is_empty() || launch.is_empty() {
            continue;
        }
        let exe = Path::new(&install).join(util::native_sep(&launch));
        let mut f = found("epic", format!("epic:{}", v["AppName"].as_str().unwrap_or(&name)), name);
        f.adapter = adapters::detect(&exe).map(|a| a.key.clone());
        f.exe = Some(exe.to_string_lossy().into_owned());
        f.install = Some(install);
        f.args = v["LaunchCommand"].as_str().unwrap_or("").trim().to_string();
        out.push(f);
    }
    out
}

/// Games installed with RecompLauncher (its `library.json`). `launcher` is
/// a portable RecompLauncher's exe, if known.
pub fn recomplauncher_games(launcher: Option<&Path>) -> Vec<Found> {
    let mut out = Vec::new();
    for g in recomplauncher::installed(launcher) {
        let Some(exe) = g.exe.as_ref().map(|rel| g.path.join(rel)).filter(|e| e.is_file()) else { continue };
        let adapter = adapters::find_recomplauncher(&g.id).or_else(|| adapters::detect(&exe));
        let name = adapter.map(|a| a.name.clone()).or_else(|| (!g.game.trim().is_empty()).then(|| g.game.clone())).unwrap_or_else(|| g.name.clone());
        let mut f = found("recomplauncher", format!("recomplauncher:{}", g.id), name);
        f.adapter = adapter.map(|a| a.key.clone());
        if adapter.is_none() {
            f.saves = g.save_place.iter().chain(&g.more_save_places).filter_map(|t| recomplauncher::convert_place(t)).collect();
        }
        f.exe = Some(exe.to_string_lossy().into_owned());
        f.install = Some(g.path.to_string_lossy().into_owned());
        out.push(f);
    }
    out
}

/// Games installed by GOG Galaxy / GOG installers (registry).
pub fn gog_games() -> Vec<Found> {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut out = Vec::new();
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_LOCAL_MACHINE;
        let Ok(games) = winreg::RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey("SOFTWARE\\WOW6432Node\\GOG.com\\Games") else {
            return out;
        };
        for id in games.enum_keys().flatten() {
            let Ok(k) = games.open_subkey(&id) else { continue };
            let get = |n: &str| k.get_value::<String, _>(n).unwrap_or_default();
            let (name, exe) = (get("gameName"), get("exe"));
            if name.is_empty() || exe.is_empty() || !Path::new(&exe).is_file() {
                continue;
            }
            let mut f = found("gog", format!("gog:{id}"), name);
            f.adapter = adapters::detect(Path::new(&exe)).map(|a| a.key.clone());
            f.install = Some(get("path")).filter(|p| !p.is_empty());
            f.args = get("launchParam");
            f.exe = Some(exe);
            out.push(f);
        }
    }
    out
}

/// Look up Ludusavi titles for games without a built-in rule (one call).
fn attach_ludusavi_titles(list: &mut [Found]) {
    let idx: Vec<usize> = (0..list.len()).filter(|&i| list[i].adapter.is_none() && list[i].saves.is_empty() && list[i].ludusavi_title.is_none()).collect();
    let names: Vec<String> = idx.iter().map(|&i| list[i].name.clone()).collect();
    if let Ok(titles) = ludusavi::find_titles(&names) {
        for (i, t) in idx.into_iter().zip(titles) {
            list[i].ludusavi_title = t;
        }
    }
    for f in list.iter_mut() {
        if f.adapter_name.is_some() {
            continue;
        }
        if let Some(a) = f.adapter.as_deref().and_then(adapters::find) {
            // Without a game id, an emulator's saves go together.
            let whole = a.is_emulator() && f.saves.is_empty();
            f.adapter_name = Some(if whole { adapters::label(a, None) } else { a.name.clone() });
        }
    }
}

/// Mark results that are already in the library.
pub fn mark_added(cfg: &AppConfig, list: &mut [Found]) {
    // Which emulator a game with saves of its own runs in (the scan lists them by emulator).
    for f in list.iter_mut().filter(|f| !f.saves.is_empty()) {
        f.emulator = f.adapter.as_deref().and_then(adapters::find).filter(|a| a.is_emulator()).map(|a| a.name.clone());
    }
    for f in list.iter_mut() {
        f.whole_emulator = f.saves.is_empty() && f.adapter.as_deref().and_then(adapters::find).is_some_and(|a| a.is_emulator());
    }
    for f in list.iter_mut() {
        if f.added_key.is_some() {
            continue;
        }
        f.added_key = cfg
            .games
            .iter()
            .find(|g| {
                let same_exe = match (&f.exe, &g.exe) {
                    (Some(a), Some(b)) => util::same_path(a, &b.to_string_lossy()),
                    _ => false,
                };
                let same_link = match (&f.steam_appid, &g.steam) {
                    (Some(id), Some(l)) => l.appid == *id && f.steam_account.as_deref() == Some(l.account.as_str()),
                    _ => false,
                };
                let same_title = match (&f.ludusavi_title, &g.ludusavi_title) {
                    (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
                    _ => false,
                };
                // Same emulator rule and the same saves (one game, or the
                // whole emulator), or one game of an emulator whose saves
                // all go together: already synced by that entry.
                let same_rule = f.adapter.is_some() && f.adapter == g.adapter && (f.saves == g.saves || g.saves.is_empty()) && {
                    let a = f.adapter.as_deref().and_then(adapters::find);
                    a.is_some_and(|a| a.is_emulator())
                };
                // The same Switch game, added in another emulator.
                let same_game = !f.saves.is_empty() && f.saves == g.saves && {
                    let (a, b) = (f.adapter.as_deref().and_then(adapters::find), g.adapter.as_deref().and_then(adapters::find));
                    a.zip(b).is_some_and(|(a, b)| a.shares_game_saves(b))
                };
                same_exe || same_link || same_title || same_rule || same_game
            })
            .map(|g| g.key.clone());
    }
}

/// Games Ludusavi finds saves for (about a minute). Games whose saves Steam
/// Cloud already syncs are flagged so the caller can tuck them away; for the
/// others the install is looked up (the platforms, registered programs,
/// games folders) so they can be launched and added to Steam. Saves of a
/// game that isn't installed are marked so ([`Found::not_installed`]), with
/// the platform they were played on when that is known. An emulator in
/// Ludusavi's database (Ryujinx) is left out when a built-in rule knows it:
/// its games are found one by one by that rule.
pub fn ludusavi_scan(cfg: &AppConfig) -> Result<Vec<Found>> {
    let mut games = ludusavi::scan_all()?;
    games.retain(|g| !is_emulator_title(&g.title));
    let titles: HashSet<String> = games.iter().map(|g| g.title.clone()).collect();
    let manifest = ludusavi::manifest_info(&titles);
    let mut installed = SteamInstalled::default();
    let root = steam::root(cfg);
    let apps = root.as_deref().map(steam::installed_apps).unwrap_or_default();
    for a in &apps {
        installed.ids.insert(a.appid);
        installed.names.insert(match_key(&a.name));
    }
    installed.played = root.as_deref().map(steam::played_apps).unwrap_or_default();
    let mut out = classify(&games, &manifest, &installed);
    // Installed through Steam by name: which installed game it is.
    for f in out.iter_mut().filter(|f| f.store_game && f.store_appid.is_none()) {
        f.store_appid = apps.iter().find(|a| match_key(&a.name) == f.match_key).map(|a| a.appid);
        if let Some(id) = f.store_appid {
            f.platform_id = Some(id.to_string());
        }
    }
    let all = installs(cfg);
    for f in out.iter_mut().filter(|f| !f.store_game && !f.registry_only) {
        let title = f.ludusavi_title.clone().unwrap_or_default();
        let dirs = manifest.get(&title).map(|m| m.install_dirs.clone()).unwrap_or_default();
        let located = locate(&all, &title, &dirs);
        if let Some((install, exe)) = &located {
            f.exe = Some(exe.to_string_lossy().into_owned());
            f.install = Some(install.dir.to_string_lossy().into_owned());
            f.install_store = Some(install.store.clone());
        }
        settle(f, located.as_ref().map(|(i, _)| i.store.as_str()));
    }
    mark_added(cfg, &mut out);
    Ok(out)
}

/// A title in Ludusavi's database that is an emulator a built-in rule
/// knows ("Ryujinx", "Dolphin Emulator").
pub fn is_emulator_title(title: &str) -> bool {
    let t = match_key(title);
    adapters::builtin().iter().filter(|a| a.is_emulator()).any(|a| {
        let n = match_key(&a.name);
        !n.is_empty() && (t == n || t == format!("{n}emulator"))
    })
}

/// Where a game known by its saves stands once its install was looked for
/// (`located`: where it was found): installed by a platform (that one),
/// installed some other way (a game of no platform), or not installed
/// (saves only, keeping the platform its saves say it was played on).
pub fn settle(f: &mut Found, located: Option<&str>) {
    match located {
        Some(store) => {
            f.not_installed = false;
            f.platform = stores::is_platform(store).then(|| store.to_string());
            f.platform_id = None;
        }
        None => f.not_installed = true,
    }
}

/// Store games installed through Steam on this PC.
#[derive(Debug, Default)]
pub struct SteamInstalled {
    pub ids: HashSet<u32>,
    /// `match_key` of their names.
    pub names: HashSet<String>,
    /// Games an account of this Steam played, installed or not
    /// ([`steam::played_apps`]).
    pub played: HashSet<u32>,
}

pub fn classify(games: &[ludusavi::ScanGame], manifest: &HashMap<String, ludusavi::ManifestInfo>, steam_installed: &SteamInstalled) -> Vec<Found> {
    games
        .iter()
        .map(|g| {
            let info = manifest.get(&g.title).cloned().unwrap_or_default();
            let ids = || info.steam_id.iter().chain(&info.steam_extra).copied();
            let store_appid = ids().find(|id| steam_installed.ids.contains(id));
            let store_game = store_appid.is_some() || steam_installed.names.contains(&match_key(&g.title));
            let played = ids().find(|id| steam_installed.played.contains(id));
            let lower: Vec<String> = g.files.iter().map(|(p, _)| p.to_lowercase()).collect();
            // Steam Auto-Cloud leaves this file in folders it syncs; saves under
            // Steam's userdata folder are Steam Cloud saves too. Both stay
            // behind after the Steam version is uninstalled, so they only
            // count while Steam has the game installed, unless every save is
            // in Steam's own cloud folder.
            let auto_cloud = lower.iter().any(|p| p.ends_with("steam_autocloud.vdf"));
            let in_userdata = lower.iter().any(|p| is_steam_userdata(p));
            let only_userdata = !lower.is_empty() && lower.iter().all(|p| is_steam_userdata(p));
            let mut f = found("ludusavi", format!("ludusavi:{}", g.title), g.title.clone());
            f.ludusavi_title = Some(g.title.clone());
            f.save_files = g.files.len();
            f.save_bytes = g.files.iter().map(|(_, b)| b).sum();
            f.save_sample = g.files.iter().take(5).map(|(p, _)| p.clone()).collect();
            f.registry_only = g.files.is_empty() && g.has_registry;
            f.store_game = store_game;
            f.store_appid = store_appid;
            f.steam_cloud = only_userdata || (store_game && (info.steam_cloud || auto_cloud || in_userdata));
            // The platform it belongs to: Steam when it is installed there or
            // an account here played it; else the one its saves were made
            // in (an Xbox app package's folder, Steam's cloud folders).
            let in_package = lower.iter().any(|p| is_store_package(p));
            f.platform = if store_game || played.is_some() {
                Some("steam")
            } else if in_package {
                Some("xbox")
            } else if in_userdata || auto_cloud {
                Some("steam")
            } else {
                None
            }
            .map(str::to_string);
            if f.platform.as_deref() == Some("steam") {
                f.platform_id = store_appid.or(played).or(info.steam_id).map(|id| id.to_string());
            }
            f
        })
        .collect()
}

fn is_steam_userdata(lower_path: &str) -> bool {
    let parts: Vec<&str> = lower_path.split(['\\', '/']).collect();
    parts.windows(3).any(|w| w[0] == "userdata" && w[1].chars().all(|c| c.is_ascii_digit()) && w[2].chars().all(|c| c.is_ascii_digit()))
}

/// A file in a Microsoft Store package's data folder
/// (`AppData\Local\Packages\<package>\…`): an Xbox app game's.
fn is_store_package(lower_path: &str) -> bool {
    let parts: Vec<&str> = lower_path.split(['\\', '/']).collect();
    parts.windows(4).any(|w| w[0] == "appdata" && w[1] == "local" && w[2] == "packages" && !w[3].is_empty())
}

const JUNK_EXE: &[&str] = &[
    "unins",
    "uninst",
    "crash",
    "redist",
    "vcredist",
    "vc_redist",
    "dxsetup",
    "dxwebsetup",
    "dotnet",
    "setup",
    "install",
    "update",
    "updater",
    "report",
    "helper",
    "cef",
    "unitycrashhandler",
    "ue4prereq",
    "easyanticheat",
    "battleye",
    "7z",
    "quicksfv",
    "gamelaunchhelper",
];
const JUNK_DIRS: [&str; 10] =
    ["redist", "_commonredist", "commonredist", "directx", "dotnet", "vcredist", "easyanticheat", "battleye", "__installer", "support"];

pub(crate) fn is_junk_exe(path: &Path) -> bool {
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    JUNK_EXE.iter().any(|j| stem.starts_with(j) || stem.ends_with(j))
}

/// A folder of redistributables, not of a game (`name` in lowercase).
pub(crate) fn is_junk_dir(name: &str) -> bool {
    JUNK_DIRS.contains(&name)
}

/// Pick the most likely game executable in a folder (up to 3 levels deep):
/// prefer exes whose name matches the folder, then shallow ones, then big
/// ones. On Linux a game's own Linux program counts when there is no Windows one.
pub fn pick_exe(dir: &Path) -> Option<PathBuf> {
    // Xbox app games: their own programs are protected.
    if let Some(helper) = xbox::launch_helper(dir) {
        return Some(helper);
    }
    let folder = match_key(&dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    let mut best: Option<(bool, i64, PathBuf)> = None;
    for entry in walkdir::WalkDir::new(dir)
        .max_depth(4)
        .into_iter()
        .filter_entry(|e| !(e.file_type().is_dir() && JUNK_DIRS.contains(&e.file_name().to_string_lossy().to_lowercase().as_str())))
        .flatten()
    {
        let p = entry.path();
        if !entry.file_type().is_file() || !gamefolder::is_program(p) {
            continue;
        }
        let windows = gamefolder::is_exe(p);
        let stem = match_key(&p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0) as i64;
        let mut score = (size / (1024 * 1024)).min(200);
        if !folder.is_empty() && (stem == folder || stem.contains(&folder) || folder.contains(&stem)) {
            score += 1000;
        }
        // Unreal games: <Game>-Win64-Shipping.exe is the real game when there
        // is no launcher next to the folder name.
        if stem.ends_with("shipping") {
            score += 200;
        }
        score -= entry.depth() as i64 * 100;
        if best.as_ref().is_none_or(|(w, s, _)| (windows, score) > (*w, *s)) {
            best = Some((windows, score, p.to_path_buf()));
        }
    }
    best.map(|(_, _, p)| p)
}

/// A folder name that says nothing about the game: a build output folder, or
/// the program's own name.
fn generic_folder(folder: &str, program: &str) -> bool {
    const GENERIC: [&str; 12] = ["publish", "bin", "build", "release", "dist", "x64", "win64", "windows", "portable", "emulator", "emulators", "emu"];
    let (f, p) = (match_key(folder), match_key(program));
    f.is_empty() || GENERIC.contains(&f.as_str()) || (!p.is_empty() && f.contains(&p))
}

/// The shallowest program in a folder (up to 3 levels deep) that a built-in
/// rule knows.
fn rule_exe(dir: &Path) -> Option<PathBuf> {
    walkdir::WalkDir::new(dir)
        .max_depth(4)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| !(e.file_type().is_dir() && JUNK_DIRS.contains(&e.file_name().to_string_lossy().to_lowercase().as_str())))
        .flatten()
        .filter(|e| e.file_type().is_file() && e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")))
        .filter(|e| adapters::detect(e.path()).is_some())
        .min_by_key(|e| e.depth())
        .map(|e| e.path().to_path_buf())
}

/// Games in a folder the user picked: the folder itself when it is a
/// game's, else the games in the folders below it
/// ([`gamefolder::game_dirs`]).
pub fn folder_scan(cfg: &AppConfig, dir: &Path) -> Vec<Found> {
    let mut out = Vec::new();
    for d in gamefolder::game_dirs(dir) {
        let Some(mut exe) = pick_exe(&d) else { continue };
        // A bundle (e.g. a launcher next to an emulator): the program a
        // built-in rule knows tells where the saves are.
        if adapters::detect(&exe).is_none() {
            if let Some(e) = rule_exe(&d) {
                exe = e;
            }
        }
        out.push(folder_found(&d, &exe));
    }
    finish_folder_scan(cfg, out)
}

/// The game started by the program `exe` the user picked, as a result to
/// add like a scanned one.
pub fn program_found(cfg: &AppConfig, exe: &Path) -> Option<Found> {
    if is_own_program(exe) || !exe.is_file() {
        return None;
    }
    let f = folder_found(&gamefolder::game_dir_of(exe), exe);
    let id = f.id.clone();
    finish_folder_scan(cfg, vec![f]).into_iter().find(|x| x.id == id)
}

/// The game in the folder `d`, started by `exe`.
fn folder_found(d: &Path, exe: &Path) -> Found {
    let detected = adapters::detect_with(exe, "");
    let folder = gamefolder::folder_name(d);
    let name = match &detected {
        Some(x) if !x.adapter.is_emulator() => x.adapter.name.clone(),
        // An emulator in a folder named after a game ("ZeldaBW") keeps that
        // name; build folders ("publish", "Dolphin-x64") get the emulator's.
        Some(x) if generic_folder(&folder, &x.adapter.name) => x.adapter.name.clone(),
        _ => folder,
    };
    let mut f = found("folder", format!("folder:{}", exe.display()), name);
    f.adapter = detected.as_ref().map(|x| x.adapter.key.clone());
    // `{install}` of a rule is the exe's folder unless the rule says otherwise.
    let install = match &detected {
        Some(x) => x.install.clone().or_else(|| exe.parent().map(Path::to_path_buf)),
        None => Some(d.to_path_buf()),
    };
    f.install = install.map(|p| p.to_string_lossy().into_owned());
    f.exe = Some(exe.to_string_lossy().into_owned());
    f
}

/// Their titles in Ludusavi's database, the emulators' games, and which of
/// them the library has.
fn finish_folder_scan(cfg: &AppConfig, mut out: Vec<Found>) -> Vec<Found> {
    folder_titles(&mut out);
    // The games of emulators found here that have saves in their data folders.
    let programs: Vec<PathBuf> = out.iter().filter_map(|f| f.exe.as_deref().map(PathBuf::from)).collect();
    push_new_emulator_games(&mut out, emulator_games(&programs, false));
    attach_ludusavi_titles(&mut out);
    mark_added(cfg, &mut out);
    out
}

/// Games in Steam under a name Ludusavi's database doesn't know (one the
/// user gave them): by what else names the game of the Windows program they start.
fn shortcut_titles(list: &mut [Found]) {
    let unknown = |f: &Found| f.source == "steam" && f.adapter.is_none() && f.saves.is_empty() && f.ludusavi_title.is_none() && f.added_key.is_none();
    let mut probes: Vec<(usize, Found)> = Vec::new();
    for (i, f) in list.iter().enumerate().filter(|(_, f)| unknown(f)) {
        if let Some(exe) = f.exe.as_deref().map(Path::new).filter(|e| gamefolder::is_exe(e) && e.is_file()) {
            let dir = gamefolder::game_dir_of(exe);
            probes.push((i, Found { exe: f.exe.clone(), install: Some(dir.to_string_lossy().into_owned()), ..Default::default() }));
        }
    }
    if probes.is_empty() {
        return;
    }
    let (at, mut probes): (Vec<usize>, Vec<Found>) = probes.into_iter().unzip();
    folder_titles(&mut probes);
    for (i, p) in at.into_iter().zip(probes) {
        list[i].ludusavi_title = p.ludusavi_title;
    }
}

/// Look up games found in folders in Ludusavi's database by everything that
/// names them: the Steam app id in their files, then each name
/// ([`gamefolder::names`]) until one is known. A folder whose name says more
/// than the game's ("Hades v1.0") gives the game the name that was known.
fn folder_titles(list: &mut [Found]) {
    let mut asked: Vec<(usize, String)> = Vec::new();
    let mut ids: HashMap<usize, u32> = HashMap::new();
    for (i, f) in list.iter().enumerate() {
        let (Some(exe), Some(install)) = (f.exe.as_deref().map(Path::new), f.install.as_deref().map(Path::new)) else { continue };
        if f.adapter.is_some() {
            continue;
        }
        if let Some(id) = savefind::hints::steam_appid(Some(exe), Some(install)) {
            ids.insert(i, id);
        }
        asked.extend(gamefolder::names(install, exe).into_iter().map(|n| (i, n)));
    }
    let names: Vec<String> = asked.iter().map(|(_, n)| n.clone()).collect();
    let found = ludusavi::find_titles(&names).unwrap_or_default();
    // After the names: looking them up is what downloads the database.
    let by_id = match ids.is_empty() {
        true => HashMap::new(),
        false => ludusavi::titles_by_steam_id(&ids.values().copied().collect()),
    };
    for ((i, name), title) in asked.into_iter().zip(found) {
        let Some(title) = title else { continue };
        let f = &mut list[i];
        if f.ludusavi_title.is_some() {
            continue;
        }
        if name != f.name && gamefolder::clean_name(&f.name) == name {
            f.match_key = match_key(&name);
            f.name = name;
        }
        f.ludusavi_title = Some(title);
    }
    for (i, id) in ids {
        if let Some(t) = by_id.get(&id) {
            list[i].ludusavi_title = Some(t.clone());
        }
    }
}

// ---------------------------------------------------------------------------
// Xbox app (PC Game Pass) installs

/// Folders the Xbox app installs games into: `<drive>:\.GamingRoot` names
/// them (usually `XboxGames`).
pub fn xbox_roots() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for letter in b'C'..=b'Z' {
        let drive = PathBuf::from(format!("{}:\\", letter as char));
        let Ok(bytes) = std::fs::read(drive.join(".GamingRoot")) else { continue };
        for p in parse_gaming_root(&bytes) {
            let p = if p.contains(':') { PathBuf::from(p) } else { drive.join(p) };
            if p.is_dir() && !out.contains(&p) {
                out.push(p);
            }
        }
    }
    out
}

/// `.GamingRoot`: "RGBX", a little-endian count, then that many
/// NUL-terminated UTF-16 paths (relative to the drive root).
pub fn parse_gaming_root(b: &[u8]) -> Vec<String> {
    if b.len() < 8 || &b[..4] != b"RGBX" {
        return Vec::new();
    }
    let count = u32::from_le_bytes([b[4], b[5], b[6], b[7]]) as usize;
    let units: Vec<u16> = b[8..].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    units.split(|&u| u == 0).filter(|s| !s.is_empty()).take(count.max(1)).map(String::from_utf16_lossy).collect()
}

/// Games installed by the Xbox app: `<root>\<game>\Content\MicrosoftGame.config`.
/// They start through the launch helper (see [`xbox`]).
pub fn xbox_games() -> Vec<Found> {
    xbox_games_in(&xbox_roots())
}

pub fn xbox_games_in(roots: &[PathBuf]) -> Vec<Found> {
    let mut out = Vec::new();
    for root in roots {
        let Ok(rd) = std::fs::read_dir(root) else { continue };
        for e in rd.flatten() {
            let content = e.path().join("Content");
            let Ok(text) = std::fs::read_to_string(content.join("MicrosoftGame.config")) else { continue };
            // Add-on packages have no executable of their own.
            let Some(exe) = xbox::xml_attr(&text, "Executable", "Name").map(|n| content.join(util::native_sep(&n))) else { continue };
            if !exe.is_file() {
                continue;
            }
            let folder = e.file_name().to_string_lossy().into_owned();
            let name = clean_store_name(&xbox::xml_attr(&text, "ShellVisuals", "DefaultDisplayName").unwrap_or_else(|| folder.clone()));
            let mut f = found("xbox", format!("xbox:{folder}"), name);
            f.adapter = adapters::detect(&exe).map(|a| a.key.clone());
            f.exe = Some(xbox::launchable(exe).to_string_lossy().into_owned());
            f.install = Some(content.to_string_lossy().into_owned());
            f.install_store = Some("xbox".into());
            out.push(f);
        }
    }
    out
}

/// An Xbox app game's own logo, from its package (`content`: its `Content`
/// folder): the square logo `MicrosoftGame.config` names, or one of its
/// scaled copies (`Logo.scale-200.png`).
pub fn xbox_logo(content: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(content.join("MicrosoftGame.config")).ok()?;
    ["Square150x150Logo", "Square44x44Logo", "StoreLogo"].iter().find_map(|attr| {
        let rel = xbox::xml_attr(&text, "ShellVisuals", attr)?;
        let file = content.join(util::native_sep(&rel));
        if file.is_file() {
            return Some(file);
        }
        let (stem, ext) = (file.file_stem()?.to_string_lossy().to_lowercase(), file.extension()?.to_string_lossy().to_lowercase());
        let mut scaled: Vec<PathBuf> = std::fs::read_dir(file.parent()?)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                let n = util::file_name_lower(p);
                n.starts_with(&format!("{stem}.scale-")) && n.ends_with(&format!(".{ext}"))
            })
            .collect();
        scaled.sort();
        scaled.pop()
    })
}

/// Store names often carry a platform suffix ("Doom Eternal - PC").
pub fn clean_store_name(name: &str) -> String {
    const SUFFIXES: [&str; 9] =
        [" - pc", " (pc)", " pc", " for windows 10", " for windows", " - windows 10", " windows 10 edition", " windows edition", " (windows)"];
    let mut s = name.replace(['™', '®'], "").trim().to_string();
    // A title in Chinese book-title marks (Epic's catalog in Chinese: 《波坦尼庄园》).
    if let Some(inner) = s.strip_prefix('《').and_then(|x| x.strip_suffix('》')) {
        if !inner.contains(['《', '》']) {
            s = inner.trim().to_string();
        }
    }
    loop {
        let lower = s.to_lowercase();
        let Some(suf) = SUFFIXES.iter().find(|suf| lower.ends_with(*suf) && lower.len() > suf.len()) else { break };
        s.truncate(s.len() - suf.len());
        s = s.trim_end_matches([' ', '-', ':']).to_string();
    }
    s
}

// ---------------------------------------------------------------------------
// Where games are installed

/// A folder games are commonly installed in, offered when picking a game exe.
#[derive(Debug, Clone, Serialize, TS)]
pub struct GameFolder {
    pub label: String,
    pub path: String,
}

/// Library folders of Steam, Xbox, Epic, GOG, EA and Ubisoft that exist here.
pub fn game_folders(cfg: &AppConfig) -> Vec<GameFolder> {
    let mut list: Vec<(&str, PathBuf)> = Vec::new();
    if let Some(root) = steam::root(cfg) {
        for lib in steam::library_folders(&root) {
            list.push(("Steam", lib.join("steamapps").join("common")));
        }
    }
    for p in xbox_roots() {
        list.push(("Xbox", p));
    }
    let pf = std::env::var_os("ProgramFiles").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));
    let pf86 = std::env::var_os("ProgramFiles(x86)").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Program Files (x86)"));
    for lib in epic_libraries() {
        list.push(("Epic", lib));
    }
    list.push(("Epic", pf.join("Epic Games")));
    for f in gog_games() {
        if let Some(parent) = f.install.as_deref().and_then(|i| Path::new(i).parent()) {
            list.push(("GOG", parent.to_path_buf()));
        }
    }
    list.push(("GOG", pf86.join("GOG Galaxy").join("Games")));
    list.push(("EA", pf.join("EA Games")));
    list.push(("EA", pf86.join("Origin Games")));
    list.push(("Ubisoft", pf86.join("Ubisoft").join("Ubisoft Game Launcher").join("games")));
    // The folders the user chose for a platform, or "find again" found.
    for (platform, dirs) in &cfg.platform_dirs {
        list.extend(dirs.iter().map(|d| (stores::name(platform), d.clone())).filter(|(n, _)| !n.is_empty()));
    }
    let games_folder = if crate::i18n::is_en() { "Games folder" } else { "游戏文件夹" };
    if cfg!(windows) {
        for letter in b'C'..=b'Z' {
            let drive = PathBuf::from(format!("{}:\\", letter as char));
            list.push(("GOG", drive.join("GOG Games")));
            list.push((games_folder, drive.join("Games")));
        }
    }
    let drives = paths::extra_drives();
    if !cfg!(windows) {
        if let Some(home) = dirs::home_dir() {
            list.extend(drive_game_folders(&home, games_folder));
        }
        for d in &drives {
            list.extend(drive_game_folders(d, games_folder));
        }
    }

    let mut seen = HashSet::new();
    let list: Vec<(&str, PathBuf)> = list.into_iter().filter(|(_, p)| p.is_dir() && seen.insert(util::norm_path(&p.to_string_lossy()))).collect();
    let count = |l: &str| list.iter().filter(|(x, _)| *x == l).count();
    // Where a folder is, when a label is there more than once: its drive
    // letter, or the name of the drive it is on (Linux).
    let place = |p: &Path| -> String {
        if cfg!(windows) {
            return p.to_string_lossy().chars().take(2).collect::<String>().to_uppercase();
        }
        drives.iter().find(|d| p.starts_with(d)).and_then(|d| d.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "~".to_string())
    };
    list.iter()
        .map(|(label, p)| GameFolder {
            label: if count(label) > 1 { format!("{label} {}", place(p)) } else { label.to_string() },
            path: p.to_string_lossy().into_owned(),
        })
        .collect()
}

/// The game folders on a drive (Linux), or in the home folder: a Steam
/// library (SteamOS puts one at the root of an SD card), GOG and Heroic
/// installs, and a `Games` folder.
pub fn drive_game_folders<'a>(root: &Path, games_folder: &'a str) -> Vec<(&'a str, PathBuf)> {
    vec![
        ("Steam", root.join("steamapps").join("common")),
        ("Steam", root.join("SteamLibrary").join("steamapps").join("common")),
        ("GOG", root.join("GOG Games")),
        ("Heroic", root.join("Games").join("Heroic")),
        ("Heroic", root.join("Heroic")),
        (games_folder, root.join("Games")),
    ]
}

/// Emulators kept on another drive (Linux): portable programs and AppImages
/// on a Steam Deck's SD card, in `Applications`, `Emulators` and EmuDeck's
/// `Emulation/tools`, two folders deep at most. Only the ones a rule knows
/// are used ([`emulator_games`]).
pub fn drive_programs(drives: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for d in drives {
        for dir in [d.join("Applications"), d.join("Emulators"), d.join("Emulation").join("tools")] {
            for e in walkdir::WalkDir::new(&dir).max_depth(3).into_iter().flatten() {
                if out.len() >= 300 {
                    return out;
                }
                if e.file_type().is_file() && adapters::detect_with(e.path(), "").is_some_and(|d| d.adapter.is_emulator()) {
                    out.push(e.path().to_path_buf());
                }
            }
        }
    }
    out
}

/// Emulator programs where Linux keeps them, besides other drives: the home
/// folder's `Applications` and `Emulation/tools` (EmuDeck's AppImages), the
/// launchers Flatpak exports for its apps (named by app id, which the rules
/// match), and the folders on `PATH` (a distribution's packages).
pub fn linux_programs() -> Vec<PathBuf> {
    if !cfg!(target_os = "linux") {
        return Vec::new();
    }
    let mut out = dirs::home_dir().map(|h| drive_programs(&[h])).unwrap_or_default();
    let mut flat: Vec<PathBuf> = vec![PathBuf::from("/var/lib/flatpak/exports/bin")];
    if let Some(d) = dirs::data_local_dir() {
        flat.push(d.join("flatpak").join("exports").join("bin"));
    }
    if let Some(path) = std::env::var_os("PATH") {
        flat.extend(std::env::split_paths(&path));
    }
    let mut seen: HashSet<PathBuf> = out.iter().cloned().collect();
    for dir in flat {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_file() && adapters::detect_with(&p, "").is_some_and(|d| d.adapter.is_emulator()) && seen.insert(p.clone()) {
                out.push(p);
            }
        }
    }
    out
}

/// Programs a built-in rule knows where Windows keeps programs: the folders
/// of the ones registered for uninstall (an installer's PPSSPP), of Program
/// Files and the user's own `Programs` (a recompilation's launcher), and
/// Scoop's.
pub fn windows_programs() -> Vec<PathBuf> {
    if !cfg!(windows) {
        return Vec::new();
    }
    let mut dirs: Vec<PathBuf> = stores::uninstall_entries().iter().flat_map(stores::Uninstall::dirs).collect();
    let parents = ["ProgramFiles", "ProgramFiles(x86)"]
        .iter()
        .filter_map(|v| std::env::var_os(v).map(PathBuf::from))
        .chain(dirs::data_local_dir().map(|d| d.join("Programs")));
    for p in parents {
        dirs.extend(std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()));
    }
    if let Some(apps) = dirs::home_dir().map(|h| h.join("scoop").join("apps")) {
        dirs.extend(std::fs::read_dir(apps).into_iter().flatten().flatten().map(|e| e.path().join("current")));
    }
    programs_in(&dirs)
}

/// The programs built-in rules know right in one of `dirs` (emulators,
/// recompilations): of each rule, the program it names first.
pub fn programs_in(dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for dir in dirs.iter().filter(|d| seen.insert(util::norm_path(&d.to_string_lossy()))) {
        let mut best: BTreeMap<&str, (usize, PathBuf)> = BTreeMap::new();
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if !p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) || is_junk_exe(&p) {
                continue;
            }
            let Some(a) = adapters::detect(&p) else { continue };
            let rank = (adapters::program_rank(a, &p), p);
            if best.get(a.key.as_str()).is_none_or(|b| rank < *b) {
                best.insert(&a.key, rank);
            }
        }
        out.extend(best.into_values().map(|(_, p)| p));
    }
    out
}

/// A game installed by a store, registered with Windows, or a subfolder of a
/// games folder.
#[derive(Debug, Clone)]
pub struct Install {
    /// "epic", "gog", "xbox", "registry" or "folder".
    pub store: String,
    pub name: String,
    pub dir: PathBuf,
    pub exe: Option<PathBuf>,
    /// Only match by the folder names in Ludusavi's manifest (generic folders
    /// such as Program Files hold much more than games).
    pub by_dir_only: bool,
}

/// Programs registered for uninstall (standalone installers add their
/// games here; the platforms' games are read as theirs, [`stores`]).
fn registered_programs(entries: &[stores::Uninstall]) -> Vec<Install> {
    let mut out = Vec::new();
    for e in entries {
        let dir = PathBuf::from(e.location.trim().trim_matches('"'));
        if e.name.trim().is_empty() || dir.parent().is_none() || !dir.is_dir() {
            continue;
        }
        // DisplayIcon is often the game exe ("C:\...\game.exe,0").
        let icon = e.icon.split(',').next().unwrap_or("").trim().trim_matches('"');
        let exe = Some(PathBuf::from(icon)).filter(|p| {
            p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) && p.starts_with(&dir) && p.is_file() && !is_junk_exe(p) && !is_own_program(p)
        });
        out.push(Install { store: "registry".into(), name: e.name.trim().to_string(), dir, exe, by_dir_only: false });
    }
    out
}

/// Every install Ludonimbus can see, the platforms' first.
pub fn installs(cfg: &AppConfig) -> Vec<Install> {
    let entries = stores::uninstall_entries();
    let mut out: Vec<Install> = epic_installed()
        .into_iter()
        .chain(gog_games())
        .chain(xbox_games())
        .chain(stores::installed_games_with(&entries))
        .chain(stores::chosen_games(cfg))
        .filter_map(|f| {
            let exe = f.exe.map(PathBuf::from);
            let dir = f.install.map(PathBuf::from).or_else(|| exe.as_deref().and_then(Path::parent).map(Path::to_path_buf))?;
            Some(Install { store: f.source, name: f.name, dir, exe, by_dir_only: false })
        })
        .collect();
    out.extend(registered_programs(&entries));
    let mut roots: Vec<(PathBuf, bool)> = game_folders(cfg).into_iter().map(|g| (PathBuf::from(g.path), false)).collect();
    for var in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(p) = std::env::var_os(var) {
            roots.push((PathBuf::from(p), true));
        }
    }
    for (root, by_dir_only) in roots {
        let Ok(rd) = std::fs::read_dir(&root) else { continue };
        for e in rd.flatten() {
            let dir = e.path();
            if dir.is_dir() {
                let name = e.file_name().to_string_lossy().into_owned();
                out.push(Install { store: "folder".into(), name, dir, exe: None, by_dir_only });
            }
        }
    }
    out
}

/// Find where a game is installed by its name and the folder names
/// Ludusavi's manifest lists for it. Returns the install and its exe.
pub fn locate(installs: &[Install], title: &str, install_dirs: &[String]) -> Option<(Install, PathBuf)> {
    let key = match_key(&clean_store_name(title));
    if key.is_empty() {
        return None;
    }
    let matches = |i: &Install| {
        let folder = i.dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if install_dirs.iter().any(|d| d.eq_ignore_ascii_case(&folder)) {
            return true;
        }
        !i.by_dir_only && (match_key(&clean_store_name(&i.name)) == key || match_key(&folder) == key)
    };
    let rank = |i: &Install| match i.store.as_str() {
        s if stores::is_platform(s) => 0,
        "registry" => 1,
        _ => 2,
    };
    for pass in 0..3 {
        for i in installs.iter().filter(|i| rank(i) == pass && matches(i)) {
            if let Some(exe) = i.exe.clone().filter(|e| e.is_file()).or_else(|| pick_exe(&i.dir)) {
                return Some((i.clone(), exe));
            }
        }
    }
    None
}

/// Where a game of the library was found on this device.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Located {
    /// Its program, or its emulator's.
    pub exe: PathBuf,
    /// The game file its emulator starts, when it had none or it is gone.
    pub file: Option<PathBuf>,
}

/// Find a game of the library: where it is installed when it has no program
/// yet (added from its saves), near the old place when it moved. A game of
/// an emulator is found with the emulator, never as the PC game of that
/// name; one with a rule of its own (a recompilation) by that rule's
/// program, wherever it is.
pub fn locate_game(cfg: &AppConfig, g: &GameEntry) -> Option<Located> {
    let plain = |exe: PathBuf| Located { exe, file: None };
    if let Some(a) = g.adapter.as_deref().and_then(adapters::find).filter(|a| !a.is_emulator()) {
        let moved = g.exe.as_ref().and_then(|_| relocate::find_candidate(g));
        return match &g.exe {
            Some(e) if e.is_file() => moved,
            Some(_) => moved.or_else(|| locate_by_rule(cfg, a, &g.key)),
            None => locate_by_rule(cfg, a, &g.key).or_else(|| locate_install(cfg, g)),
        }
        .map(plain);
    }
    if let Some(a) = g.adapter.as_deref().and_then(adapters::find).filter(|a| a.is_emulator()) {
        let outside = emulibrary::Outside::here();
        // Its emulator is here: the game file may not be.
        if let Some(exe) = g.exe.as_deref().filter(|e| e.is_file() && games::wants_game_file(g)) {
            if let Some((file, _)) = emulibrary::game_file(cfg, g, exe, &outside) {
                return Some(Located { exe: exe.to_path_buf(), file: Some(file) });
            }
        }
        let moved = g.exe.as_ref().and_then(|_| relocate::find_candidate(g)).map(plain);
        return match &g.exe {
            Some(e) if e.is_file() => moved,
            _ => moved.or_else(|| locate_in_emulators(cfg, a, g, &known_programs(cfg), &outside)),
        };
    }
    if g.exe.is_some() {
        return relocate::find_candidate(g).map(plain);
    }
    locate_install(cfg, g).map(plain)
}

/// The program of the rule `a` on this device: the one its Steam shortcut
/// started before it went through Ludonimbus (as the game `key`), the one
/// RecompLauncher installed, else one installed or unpacked on its own.
fn locate_by_rule(cfg: &AppConfig, a: &Adapter, key: &str) -> Option<PathBuf> {
    let is = |p: &Path| p.is_file() && adapters::detect(p).is_some_and(|d| d.key == a.key);
    let shortcut = wrapped::all(cfg).into_iter().find(|w| w.key == key).and_then(|w| wrapped::program(&wrapped::before(&w.account, &w.shortcut), Some(a)));
    shortcut
        .filter(|p| is(p))
        .or_else(|| {
            recomplauncher_games(None)
                .into_iter()
                .filter(|f| f.adapter.as_deref() == Some(a.key.as_str()))
                .find_map(|f| f.exe.map(PathBuf::from))
                .filter(|p| p.is_file())
        })
        .or_else(|| rule_programs().into_iter().find(|p| is(p)))
}

/// The emulator among `programs` a game runs in, with the game file it
/// knows: the first that has the file, else the first. When the game's
/// saves are here, only an emulator that has them.
pub fn locate_in_emulators(cfg: &AppConfig, a: &Adapter, g: &GameEntry, programs: &[PathBuf], outside: &emulibrary::Outside) -> Option<Located> {
    let has_saves = |g: &GameEntry| snapshot::scan(g).is_ok_and(|(files, _)| !files.is_empty());
    let saved = has_saves(g);
    let mut first = None;
    let mut seen = HashSet::new();
    for exe in programs.iter().filter(|p| p.is_file() && seen.insert(util::norm_path(&p.to_string_lossy()))) {
        let Some(d) = adapters::detect_with(exe, "").filter(|d| d.adapter.key == a.key) else { continue };
        let there = GameEntry { exe: Some(exe.clone()), install: d.install.or_else(|| g.install.clone()), ..g.clone() };
        if saved && !has_saves(&there) {
            continue;
        }
        let file = games::wants_game_file(g).then(|| emulibrary::game_file(cfg, g, exe, outside)).flatten().map(|(f, _)| f);
        let found = Located { exe: exe.clone(), file };
        if found.file.is_some() {
            return Some(found);
        }
        first = first.or(Some(found));
    }
    first
}

/// The platform whose version of a game the library's `g` is, as far as it
/// is known: its own install's, else the one its saves in the cloud are of.
fn store_of(cfg: &AppConfig, g: &GameEntry) -> Option<String> {
    let known = |k: &String| matches!(k.as_str(), "steam" | "epic" | "gog" | "xbox");
    let own = Some(crate::cloud::upgrade::line_kind(g)).filter(known);
    own.or_else(|| g.installed_by.clone().filter(known)).or_else(|| savelib::store_of(cfg, &savelib::cached(cfg), &g.key))
}

/// The installs a game of the platform `store` can be: that platform's
/// first. The Xbox app's version of a game is another version than every
/// other platform's, and keeps its saves differently.
fn of_store(mut installs: Vec<Install>, store: &str) -> Vec<Install> {
    installs.retain(|i| (i.store == "xbox" || xbox::content_dir(&i.dir).is_some()) == (store == "xbox"));
    installs.sort_by_key(|i| i.store != store);
    installs
}

/// The install of a game in the library that has no exe yet: of the platform
/// its saves are of, when that is known.
fn locate_install(cfg: &AppConfig, g: &GameEntry) -> Option<PathBuf> {
    let titles: Vec<String> = g.ludusavi_title.iter().cloned().chain([g.name.clone()]).collect();
    let manifest = ludusavi::manifest_info(&titles.iter().cloned().collect());
    let all = match store_of(cfg, g) {
        Some(store) => of_store(installs(cfg), &store),
        None => installs(cfg),
    };
    titles.iter().find_map(|t| {
        let dirs = manifest.get(t).map(|m| m.install_dirs.clone()).unwrap_or_default();
        locate(&all, t, &dirs).map(|(_, exe)| exe)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_keys() {
        assert_eq!(match_key("Hollow Knight™"), "hollowknight");
        assert_eq!(match_key("火焰纹章：万缕千丝"), "火焰纹章万缕千丝");
        assert_eq!(match_key("The Witcher 3: Wild Hunt"), "thewitcher3wildhunt");
    }

    #[test]
    fn a_game_is_found_as_the_platform_s_version_its_saves_are_of() {
        let at =
            |store: &str, dir: &str| Install { store: store.into(), name: "Denshattack!".into(), dir: util::test_path(dir), exe: None, by_dir_only: false };
        let all = vec![at("xbox", r"C:\XboxGames\Denshattack!"), at("folder", r"D:\Games\Denshattack!"), at("gog", r"D:\GOG Games\Denshattack!")];
        let stores = |store: &str| of_store(all.clone(), store).into_iter().map(|i| i.store).collect::<Vec<_>>();
        assert_eq!(stores("xbox"), ["xbox"]);
        assert_eq!(stores("steam"), ["folder", "gog"]);
        assert_eq!(stores("gog"), ["gog", "folder"]);
    }

    #[test]
    fn a_shortcut_whose_program_is_unknown_is_the_game_installed_in_its_folder() {
        let at = |p: &str| util::test_path(p).to_string_lossy().into_owned();
        let shortcut = Found { wrapped_key: Some("alanwake2".into()), install: Some(at(r"D:\EpicGames\AlanWake2")), ..Default::default() };
        let epic = Found {
            platform: Some("epic".into()),
            exe: Some(at(r"D:\EpicGames\AlanWake2\AlanWake2.exe")),
            install: Some(at(r"D:\EpicGames\AlanWake2")),
            ..Default::default()
        };
        assert!(starts_in(&shortcut, &epic));
        // Its program is further down, and the shortcut starts in there.
        let deep = Found { exe: Some(at(r"D:\EpicGames\AlanWake2\Bin\Win64\Game.exe")), ..epic.clone() };
        let in_there = Found { install: Some(at(r"D:\EpicGames\AlanWake2\Bin\Win64")), ..shortcut.clone() };
        assert!(starts_in(&in_there, &deep) && starts_in(&in_there, &epic));
        // Another folder, the one above, one whose name only starts the same.
        for dir in [r"D:\EpicGames", r"D:\EpicGames\AlanWake2Demo", r"D:\Other"] {
            assert!(!starts_in(&Found { install: Some(at(dir)), ..shortcut.clone() }, &epic), "{dir}");
        }
        // Not one managed before, one whose program is known, an emulator's game.
        assert!(!starts_in(&Found { wrapped_key: None, ..shortcut.clone() }, &epic));
        assert!(!starts_in(&Found { exe: Some(at(r"D:\EpicGames\AlanWake2\x.exe")), ..shortcut.clone() }, &epic));
        assert!(!starts_in(&Found { adapter: Some("ryujinx".into()), ..shortcut.clone() }, &epic));
        assert!(!starts_in(&Found { install: None, ..shortcut }, &epic));
    }

    #[test]
    fn reads_epic_manifests() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path().join("Games").join("Celeste");
        std::fs::create_dir_all(&game).unwrap();
        let item = |file: &str, body: serde_json::Value| std::fs::write(tmp.path().join(file), body.to_string()).unwrap();
        item(
            "A.item",
            serde_json::json!({
                "DisplayName": "Celeste", "AppName": "Salt", "InstallLocation": game.to_string_lossy(),
                "LaunchExecutable": "Celeste.exe", "LaunchCommand": "", "bIsIncompleteInstall": false, "bIsApplication": true
            }),
        );
        item(
            "B.item",
            serde_json::json!({
                "DisplayName": "Half done", "AppName": "X", "InstallLocation": "D:\\X", "LaunchExecutable": "x.exe",
                "bIsIncompleteInstall": true
            }),
        );
        item("C.item", serde_json::json!({ "DisplayName": "DLC", "InstallLocation": "D:\\Y", "LaunchExecutable": "y.exe", "bIsApplication": false }));
        std::fs::write(tmp.path().join("notes.txt"), "x").unwrap();
        let list = epic_games(tmp.path());
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "Celeste");
        assert_eq!(list[0].id, "epic:Salt");
        assert!(Path::new(list[0].exe.as_ref().unwrap()).ends_with("Celeste/Celeste.exe"));
    }

    #[test]
    fn reads_the_per_user_epic_launchers_records() {
        // What the launcher installed per user (eglv2) writes: a header, then a journal of changes.
        let installs = [
            r#"{"version":1,"writtenAt":"2026-11-28T21:30:23Z","entries":5}"#,
            r#"{"installationId":"UE","complete":true,"dir":"C:\\Program Files\\Epic Games\\UE_5.7","namespace":"ue","itemId":"u","artifactId":"UE_5.7","version":"5.7.4","launchExecutable":"Engine/Binaries/Win64/UnrealEditor.exe"}"#,
            r#"{"installationId":"FAB","complete":true,"dir":"C:\\Program Files\\Epic Games\\UE_5.7","namespace":"ue","itemId":"f","artifactId":"FabPlugin_5.7","version":"1","parentInstallationId":"UE","isFab":true,"launchExecutable":""}"#,
            r#"{"installationId":"AW2","complete":false,"dir":"D:\\EpicGames\\AlanWake2","namespace":"c47","itemId":"93f2","artifactId":"dc9d","pendingVersion":"1.2.11","launchExecutable":"AlanWake2.exe"}"#,
            r#"{"installationId":"AW2","complete":true,"dir":"D:\\EpicGames\\AlanWake2","namespace":"c47","itemId":"93f2","artifactId":"dc9d","version":"1.2.11","launchExecutable":"AlanWake2.exe","launchCommand":""}"#,
            r#"{"installationId":"BM","complete":true,"dir":"C:\\Users\\me\\Epic Games\\BotanyManorRUzaT","namespace":"969b","itemId":"66c6","artifactId":"1990","version":"1.0","launchExecutable":"Botany Manor.exe"}"#,
            // An update under way keeps the version installed; a first download doesn't count yet.
            r#"{"installationId":"BM","complete":false,"dir":"C:\\Users\\me\\Epic Games\\BotanyManorRUzaT","namespace":"969b","itemId":"66c6","artifactId":"1990","version":"1.0","pendingVersion":"1.1","launchExecutable":"Botany Manor.exe"}"#,
            r#"{"installationId":"NEW","complete":false,"dir":"D:\\EpicGames\\Hades","namespace":"h","itemId":"h1","artifactId":"Min","pendingVersion":"1","launchExecutable":"Hades.exe"}"#,
            "not json",
        ]
        .join("\n");
        let catalog = r#"{"items":{"93f2":{"item":{"id":"93f2","title":"Alan Wake 2","customAttributes":{"CloudSaveFolder":{"type":"STRING","value":"{AppData}/Remedy/AlanWake2/{EpicID}/"}}}},"66c6":{"item":{"title":"《波坦尼庄园》"}}},"schemaVersion":1}"#;
        let list = epic_v2_parse(&installs, catalog);
        let names: Vec<(&str, &str)> = list.iter().map(|f| (f.id.as_str(), f.name.as_str())).collect();
        // Named by the catalog, else by its folder; engines, plugins and unfinished downloads left out.
        assert_eq!(names, [("epic:dc9d", "Alan Wake 2"), ("epic:1990", "波坦尼庄园")]);
        // Where Epic syncs its saves, for when nothing else knows the game.
        assert_eq!(list[0].store_saves, ["{localappdata}/Remedy/AlanWake2/*/**"]);
        assert!(list[1].store_saves.is_empty());
        assert_eq!(epic_save_pattern("{UserDir}/My Games/Foo"), Some("{documents}/My Games/Foo/**".into()));
        assert_eq!(epic_save_pattern(r"{InstallDir}\Saved\SaveGames"), Some("{install}/Saved/SaveGames/**".into()));
        assert_eq!(epic_save_pattern("{AppData}"), None, "a whole root isn't a save folder");
        assert_eq!(epic_save_pattern("{Mystery}/x"), None);
        let aw = &list[0];
        assert_eq!((aw.platform.as_deref(), aw.platform_id.as_deref()), (Some("epic"), Some("dc9d")));
        assert!(Path::new(aw.exe.as_deref().unwrap()).ends_with("AlanWake2.exe"));
        assert_eq!(aw.match_key, "alanwake2");

        assert_eq!(epic_v2_default_dir(r#"{"defaultInstallDir":"D:\\EpicGames","minimizeToTray":true}"#), Some(PathBuf::from(r"D:\EpicGames")));
        assert_eq!(epic_v2_default_dir(r#"{"defaultInstallDir":null}"#), None);

        // Read from the folder: only games whose program is there.
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path().join("Celeste");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("Celeste.exe"), b"x").unwrap();
        let line = serde_json::json!({ "installationId": "C", "complete": true, "dir": game.to_string_lossy(), "namespace": "n", "itemId": "i", "artifactId": "Salt", "version": "1", "launchExecutable": "Celeste.exe" });
        let gone = serde_json::json!({ "installationId": "G", "complete": true, "dir": tmp.path().join("Gone").to_string_lossy(), "namespace": "n", "itemId": "g", "artifactId": "Gone", "version": "1", "launchExecutable": "Gone.exe" });
        std::fs::write(tmp.path().join("installations.jsonl"), format!("{line}\n{gone}\n")).unwrap();
        let read = epic_v2_games(tmp.path());
        assert_eq!(read.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), ["epic:Salt"]);
    }

    #[test]
    fn picks_game_exes_in_folders() {
        let tmp = tempfile::tempdir().unwrap();
        let mk = |rel: &str, size: usize| {
            let p = tmp.path().join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, vec![0u8; size]).unwrap();
        };
        mk("Hades/Hades.exe", 10);
        mk("Hades/unins000.exe", 2_000_000);
        mk("Hades/_CommonRedist/vcredist_x64.exe", 9_000_000);
        mk("Fancy/Fancy.exe", 1);
        mk("Fancy/Fancy/Binaries/Win64/Fancy-Win64-Shipping.exe", 50);
        mk("NoExe/readme.txt", 1);
        assert!(pick_exe(&tmp.path().join("Hades")).unwrap().ends_with("Hades/Hades.exe"));
        // The launcher next to the folder name wins over the deep shipping exe.
        assert!(pick_exe(&tmp.path().join("Fancy")).unwrap().ends_with("Fancy/Fancy.exe"));
        assert!(pick_exe(&tmp.path().join("NoExe")).is_none());
    }

    #[test]
    fn classifies_ludusavi_results() {
        let g =
            |t: &str, files: &[&str]| ludusavi::ScanGame { title: t.into(), files: files.iter().map(|f| (f.to_string(), 10)).collect(), has_registry: false };
        let games = vec![
            g("Hollow Knight", &[r"C:\Users\me\AppData\LocalLow\Team Cherry\Hollow Knight\user1.dat"]),
            g("Ace Combat 8", &[r"C:\Users\me\AppData\Local\AC8\steam_autocloud.vdf", r"C:\Users\me\AppData\Local\AC8\save.sav"]),
            g(
                "Granblue Fantasy: Relink",
                &[r"C:\Users\me\AppData\Local\GBFR\Saved\SaveGames\steam_autocloud.vdf", r"C:\Users\me\AppData\Local\GBFR\Saved\SaveGames\SaveData1.dat"],
            ),
            g("Celeste", &[r"C:\Program Files (x86)\Steam\userdata\123\504230\remote\0.celeste"]),
            g(
                "Florence",
                &[
                    r"C:\Program Files (x86)\Steam\userdata\123\1102130\remote\FlorenceSave.dat",
                    r"C:\Users\me\AppData\LocalLow\Mountains\Florence\FlorenceSave.dat",
                ],
            ),
            g("Hades", &[r"C:\Users\me\Documents\Saved Games\Hades\Profile1.sav"]),
            g("The Witcher 3", &[r"C:\Users\me\Documents\The Witcher 3\gamesaves\a.sav"]),
        ];
        let mut manifest = HashMap::new();
        let info = |id: u32, extra: &[u32]| ludusavi::ManifestInfo { steam_id: Some(id), steam_extra: extra.to_vec(), steam_cloud: true, ..Default::default() };
        manifest.insert("Hollow Knight".to_string(), info(367520, &[]));
        manifest.insert("Hades".to_string(), info(1145360, &[]));
        manifest.insert("The Witcher 3".to_string(), info(292030, &[499450]));
        let installed =
            SteamInstalled { ids: [367520, 499450].into_iter().collect(), names: [match_key("Ace Combat 8™")].into_iter().collect(), ..Default::default() };
        let out = classify(&games, &manifest, &installed);
        let by = |t: &str| out.iter().find(|f| f.name == t).unwrap();
        // Installed through Steam (by id, another edition's id, or name) and synced by Steam Cloud.
        assert!(by("Hollow Knight").store_game && by("Hollow Knight").steam_cloud);
        assert!(by("The Witcher 3").store_game && by("The Witcher 3").steam_cloud);
        assert!(by("Ace Combat 8").store_game && by("Ace Combat 8").steam_cloud);
        // Which installed game it is, when the manifest's ids say.
        assert_eq!(by("Hollow Knight").store_appid, Some(367520));
        assert_eq!(by("The Witcher 3").store_appid, Some(499450));
        assert_eq!(by("Ace Combat 8").store_appid, None);
        assert_eq!(by("Hades").store_appid, None);
        // Every save is in Steam's cloud folder.
        assert!(by("Celeste").steam_cloud);
        // Steam leftovers (an old Auto-Cloud marker, a copy in userdata) of a
        // game that Steam no longer has installed: the other saves need us.
        assert!(!by("Granblue Fantasy: Relink").steam_cloud);
        assert!(!by("Florence").steam_cloud);
        // Supports Steam Cloud, but not installed through Steam here (e.g. Epic).
        assert!(!by("Hades").store_game && !by("Hades").steam_cloud);
        assert_eq!(by("Hades").save_files, 1);
        assert_eq!(by("Hades").ludusavi_title.as_deref(), Some("Hades"));
        // Installed through Steam: Steam's, with its app id.
        assert_eq!((by("Hollow Knight").platform.as_deref(), by("Hollow Knight").platform_id.as_deref()), (Some("steam"), Some("367520")));
        // Played on Steam once (Steam Cloud's marker, a copy in Steam's folder).
        assert_eq!(by("Granblue Fantasy: Relink").platform.as_deref(), Some("steam"));
        assert_eq!(by("Florence").platform.as_deref(), Some("steam"));
        // Nothing says where Hades was played.
        assert_eq!(by("Hades").platform, None);
    }

    #[test]
    fn saves_of_games_that_arent_installed() {
        let g =
            |t: &str, files: &[&str]| ludusavi::ScanGame { title: t.into(), files: files.iter().map(|f| (f.to_string(), 10)).collect(), has_registry: false };
        let games = vec![
            g("Counter-Strike 2", &[r"C:\Program Files (x86)\Steam\userdata\123\730\local\cfg\config.cfg"]),
            g("Titanfall 2", &[r"C:\Users\me\Documents\Respawn\Titanfall2\profile\profile.cfg"]),
            g("Starfield", &[r"C:\Users\me\AppData\Local\Packages\BethesdaSoftworks.ProjectGold_3275kfvn8vcwc\SystemAppData\wgs\000\container.1"]),
            g("Botany Manor", &[r"C:\Users\me\AppData\LocalLow\Balloon Studios\Botany Manor\save.dat"]),
        ];
        let mut manifest = HashMap::new();
        manifest.insert("Counter-Strike 2".to_string(), ludusavi::ManifestInfo { steam_id: Some(730), ..Default::default() });
        manifest.insert("Titanfall 2".to_string(), ludusavi::ManifestInfo { steam_id: Some(1237970), ..Default::default() });
        manifest.insert("Starfield".to_string(), ludusavi::ManifestInfo { steam_id: Some(1716740), ..Default::default() });
        // Steam has none of them installed; an account here played Titanfall 2.
        let steam = SteamInstalled { played: [1237970, 730].into_iter().collect(), ..Default::default() };
        let mut out = classify(&games, &manifest, &steam);
        for f in &mut out {
            settle(f, None);
        }
        let by = |t: &str| out.iter().find(|f| f.name == t).unwrap();
        for t in ["Counter-Strike 2", "Titanfall 2", "Starfield", "Botany Manor"] {
            assert!(by(t).not_installed && !by(t).store_game, "{t}");
        }
        // Owned on Steam: "Steam, not installed", with the id Steam keeps its images by.
        assert_eq!((by("Titanfall 2").platform.as_deref(), by("Titanfall 2").platform_id.as_deref()), (Some("steam"), Some("1237970")));
        assert_eq!((by("Counter-Strike 2").platform.as_deref(), by("Counter-Strike 2").platform_id.as_deref()), (Some("steam"), Some("730")));
        // Saves in an Xbox app package's folder: the Xbox app's, not Steam's.
        assert_eq!(by("Starfield").platform.as_deref(), Some("xbox"));
        assert_eq!(by("Starfield").platform_id, None);
        assert_eq!(by("Botany Manor").platform, None);

        // Found installed after all: by a platform, or some other way.
        let mut f = by("Titanfall 2").clone();
        settle(&mut f, Some("ea"));
        assert_eq!((f.not_installed, f.platform.as_deref(), f.platform_id.as_deref()), (false, Some("ea"), None));
        settle(&mut f, Some("folder"));
        assert_eq!((f.not_installed, f.platform.as_deref()), (false, None));
    }

    #[test]
    fn emulators_in_ludusavis_database() {
        assert!(is_emulator_title("Ryujinx"));
        assert!(is_emulator_title("Dolphin Emulator"));
        assert!(!is_emulator_title("Titanfall 2"));
        assert!(!is_emulator_title("Dolphin Olympics"));
    }

    #[test]
    fn platform_games_belong_to_their_platform() {
        let f = found("epic", "epic:Salt".into(), "Celeste".into());
        assert_eq!((f.platform.as_deref(), f.platform_id.as_deref()), (Some("epic"), Some("Salt")));
        // A non-Steam shortcut, a game in a folder: no platform.
        assert_eq!(found("steam", "steam:1:2".into(), "Hades".into()).platform, None);
        assert_eq!(found("folder", r"folder:D:\Games\x.exe".into(), "x".into()).platform, None);
    }

    #[test]
    fn reads_gaming_root_and_xbox_games() {
        let mut b = b"RGBX".to_vec();
        b.extend(1u32.to_le_bytes());
        for u in "XboxGames".encode_utf16().chain([0]) {
            b.extend(u.to_le_bytes());
        }
        assert_eq!(parse_gaming_root(&b), vec!["XboxGames".to_string()]);
        assert!(parse_gaming_root(b"nope").is_empty());

        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path().join("Doom Eternal - PC").join("Content");
        std::fs::create_dir_all(game.join("launcher")).unwrap();
        std::fs::write(game.join("launcher").join("idTechLauncher.exe"), b"x").unwrap();
        std::fs::write(game.join("gamelaunchhelper.exe"), b"x").unwrap();
        std::fs::write(
            game.join("MicrosoftGame.config"),
            r#"<?xml version="1.0"?><Game><Identity Name="X" /><ExecutableList><Executable Name="launcher/idTechLauncher.exe" Id="Game" /></ExecutableList><ShellVisuals DefaultDisplayName="Doom Eternal - PC" /></Game>"#,
        )
        .unwrap();
        // An add-on: its executable is not in its own package.
        let dlc = tmp.path().join("DOOM Eternal- Campaign").join("Content");
        std::fs::create_dir_all(&dlc).unwrap();
        std::fs::write(dlc.join("MicrosoftGame.config"), r#"<Game><ExecutableList><Executable Name="game.exe" /></ExecutableList></Game>"#).unwrap();
        let list = xbox_games_in(&[tmp.path().to_path_buf()]);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "Doom Eternal");
        // Started through the launch helper: the game's own program is protected.
        assert!(Path::new(list[0].exe.as_ref().unwrap()).ends_with("Content/gamelaunchhelper.exe"));
        assert_eq!(list[0].source, "xbox");
        assert_eq!(pick_exe(&tmp.path().join("Doom Eternal - PC")), Some(game.join("gamelaunchhelper.exe")));
    }

    #[test]
    fn xbox_games_logos() {
        let tmp = tempfile::tempdir().unwrap();
        let config = |dir: &Path, visuals: &str| {
            std::fs::create_dir_all(dir.join("Resources")).unwrap();
            std::fs::write(dir.join("MicrosoftGame.config"), format!(r#"<Game><ShellVisuals DefaultDisplayName="X" {visuals} /></Game>"#)).unwrap();
        };
        let a = tmp.path().join("A");
        config(&a, r#"StoreLogo="Resources\StoreLogo.png" Square150x150Logo="Resources\Logo.png""#);
        std::fs::write(a.join("Resources").join("Logo.png"), b"png").unwrap();
        std::fs::write(a.join("Resources").join("StoreLogo.png"), b"png").unwrap();
        assert_eq!(xbox_logo(&a), Some(a.join("Resources").join("Logo.png")));
        // Only scaled copies: the largest.
        let b = tmp.path().join("B");
        config(&b, r#"Square150x150Logo="Resources\Logo.png""#);
        for s in ["100", "200"] {
            std::fs::write(b.join("Resources").join(format!("Logo.scale-{s}.png")), b"png").unwrap();
        }
        assert_eq!(xbox_logo(&b), Some(b.join("Resources").join("Logo.scale-200.png")));
        let c = tmp.path().join("C");
        config(&c, "");
        assert_eq!(xbox_logo(&c), None);
    }

    #[test]
    fn knows_its_own_programs() {
        let mut env = crate::paths::TestEnv::new();
        let tmp = tempfile::tempdir().unwrap();
        env.set("LUDONIMBUS_HOME", tmp.path());
        let own = [
            r"C:\Program Files\Ludonimbus\ludonimbus-app.exe",
            r#""C:\Program Files\Ludonimbus\ludonimbus-app.exe""#,
            r"C:\Program Files\Ludonimbus\ludonimbus-run.exe",
            "/home/deck/.local/share/ludonimbus/Ludonimbus.AppImage",
            "/home/deck/Downloads/Ludonimbus_1.0.0_amd64.AppImage",
            "/home/deck/.config/Ludonimbus/bin/ludonimbus-agent",
        ];
        for p in own {
            assert!(is_own_program(Path::new(p)), "{p}");
        }
        // Whatever is in the folder Linux keeps the wrapper in.
        assert!(is_own_program(&tmp.path().join("bin").join("run")));
        assert!(!is_own_program(Path::new(r"D:\Games\Hades\Hades.exe")));
        assert!(!is_own_program(Path::new(r"D:\Games\Nimbus\nimbus.exe")));
    }

    #[test]
    fn steam_scan_leaves_out_ludonimbus() {
        let mut env = crate::paths::TestEnv::new();
        let tmp = tempfile::tempdir().unwrap();
        env.set("LUDONIMBUS_HOME", tmp.path().join("home"));
        let root = tmp.path().join("Steam");
        std::fs::create_dir_all(root.join("userdata").join("42").join("config")).unwrap();
        let game = tmp.path().join("Games").join("Hades").join("Hades.exe");
        let app = tmp.path().join("Ludonimbus").join("ludonimbus-app.exe");
        for f in [&game, &app] {
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, b"x").unwrap();
        }
        crate::handheld::add_to_steam(&root, "42", &app, &[]).unwrap();
        let shortcut = |exe: &Path, name: &str| steam::NewShortcut {
            name: name.into(),
            exe: exe.to_string_lossy().into_owned(),
            start_dir: exe.parent().unwrap().to_string_lossy().into_owned(),
            launch_options: String::new(),
            icon: String::new(),
        };
        steam::add_shortcut(&root, "42", &shortcut(&game, "Hades")).unwrap();
        let mut cfg = AppConfig::default();
        cfg.steam.root = Some(root);
        let names: Vec<String> = steam_shortcuts(&cfg).into_iter().map(|f| f.name).collect();
        assert_eq!(names, vec!["Hades".to_string()]);
    }

    #[test]
    fn cleans_store_names() {
        assert_eq!(clean_store_name("Doom Eternal - PC"), "Doom Eternal");
        assert_eq!(clean_store_name("Forza Horizon 5 for Windows 10"), "Forza Horizon 5");
        assert_eq!(clean_store_name("Hollow Knight™"), "Hollow Knight");
        assert_eq!(clean_store_name("PC"), "PC");
    }

    #[test]
    fn locates_installs() {
        let tmp = tempfile::tempdir().unwrap();
        let mk = |rel: &str| {
            let p = tmp.path().join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, b"x").unwrap();
            p
        };
        let titan = mk("EA Games/Titanfall2/Titanfall2.exe");
        let doom = mk("XboxGames/Doom/Content/DOOMEternalx64vk.exe");
        mk("Program Files/Control/Control.exe");
        let folder = |rel: &str, by_dir_only: bool| Install {
            store: "folder".into(),
            name: Path::new(rel).file_name().unwrap().to_string_lossy().into_owned(),
            dir: tmp.path().join(rel),
            exe: None,
            by_dir_only,
        };
        let installs = vec![
            Install {
                store: "xbox".into(),
                name: "Doom Eternal".into(),
                dir: tmp.path().join("XboxGames/Doom/Content"),
                exe: Some(doom.clone()),
                by_dir_only: false,
            },
            folder("EA Games/Titanfall2", false),
            folder("Program Files/Control", true),
        ];
        // By store name.
        assert_eq!(locate(&installs, "DOOM Eternal", &[]).unwrap().1, doom);
        // By the folder name in Ludusavi's manifest.
        let (i, exe) = locate(&installs, "Titanfall 2", &["Titanfall2".into()]).unwrap();
        assert_eq!((i.store.as_str(), exe), ("folder", titan));
        // Program Files only by manifest folder names.
        assert!(locate(&installs, "Control", &[]).is_none());
        assert!(locate(&installs, "Control", &["Control".into()]).is_some());
        assert!(locate(&installs, "Starfield", &["Starfield".into()]).is_none());
    }

    #[test]
    fn game_folders_and_emulators_on_other_drives() {
        let tmp = tempfile::tempdir().unwrap();
        let sd = tmp.path().join("SDCARD");
        let folders: Vec<PathBuf> = drive_game_folders(&sd, "Games folder").into_iter().map(|(_, p)| p).collect();
        assert!(folders.contains(&sd.join("steamapps").join("common")), "SteamOS puts a library at the root of an SD card");
        assert!(folders.contains(&sd.join("Games").join("Heroic")));
        // A program a rule doesn't know isn't an emulator.
        std::fs::create_dir_all(sd.join("Applications")).unwrap();
        std::fs::write(sd.join("Applications").join("notes.AppImage"), b"x").unwrap();
        assert!(drive_programs(std::slice::from_ref(&sd)).is_empty());
        // Linux: an emulator's AppImage on the card is found (rules match Linux program names there).
        if cfg!(target_os = "linux") {
            let app = sd.join("Emulation").join("tools").join("Ryujinx-1.2.3-x64.AppImage");
            std::fs::create_dir_all(app.parent().unwrap()).unwrap();
            std::fs::write(&app, b"x").unwrap();
            assert_eq!(drive_programs(&[sd]), vec![app]);
        }
    }
}
