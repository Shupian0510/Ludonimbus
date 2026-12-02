//! Game platforms (launchers) and the games they installed on this device,
//! for "Add game": the user picks among them instead of scanning folders.
//!
//! Steam, the Xbox app, Epic and GOG are read in [`crate::discover`] and
//! [`crate::steam`]; this module adds the EA app, Ubisoft Connect, the
//! Rockstar Games Launcher, Amazon Games and Battle.net (Windows: what they
//! register with Windows), Heroic's Epic and GOG games (Linux), the store
//! games DroidDeck installed (Android, [`droiddeck`]), and each
//! platform's own program, whose icon is the platform's logo
//! ([`crate::logos`]; nothing is drawn).
//!
//! Every reader is split in two: a small part that reads the registry or a
//! file, and a function over plain data that tests feed fixtures.
//!
//! Where the formats come from: what each launcher writes on a PC (see
//! Playnite's library plugins for the same facts). Uninstall entries:
//! - EA app (and Origin before it): the game's uninstaller is
//!   `…\Common Files\EAInstaller\<game>\Cleanup.exe`, and the game folder
//!   holds `__Installer\installerdata.xml`;
//! - Rockstar Games Launcher: `…\Launcher.exe … -uninstall=<title id>`;
//! - Amazon Games: `…\Amazon Game Remover.exe -m Game -p <product id>`; the
//!   game folder's `fuel.json` names its program (`Main.Command`);
//! - Battle.net: `…\Battle.net\…  --uid=<game> …` (the client itself is
//!   `--uid=battle.net`);
//! - Ubisoft Connect: `HKLM\SOFTWARE\(WOW6432Node\)Ubisoft\Launcher\Installs\<id>`
//!   with `InstallDir`, its uninstall entry is `Uplay Install <id>`.

pub mod droiddeck;
pub mod heroic;
#[cfg(windows)]
mod registry;

use crate::config::AppConfig;
use crate::discover::{self, Found};
use crate::{adapters, logos, util};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// The platforms whose installed games "Add game" lists, in the order shown.
pub const PLATFORMS: [&str; 9] = ["steam", "xbox", "epic", "gog", "ea", "ubisoft", "rockstar", "amazon", "battlenet"];

/// Whether `key` is one of [`PLATFORMS`].
pub fn is_platform(key: &str) -> bool {
    PLATFORMS.contains(&key)
}

/// A platform's name as its makers write it.
pub fn name(platform: &str) -> &'static str {
    match platform {
        "steam" => "Steam",
        "xbox" => "Xbox",
        "epic" => "Epic Games",
        "gog" => "GOG",
        "ea" => "EA",
        "ubisoft" => "Ubisoft Connect",
        "rockstar" => "Rockstar Games",
        "amazon" => "Amazon Games",
        "battlenet" => "Battle.net",
        _ => "",
    }
}

/// One program registered with Windows for uninstalling (the values of its
/// key under `…\CurrentVersion\Uninstall`).
#[derive(Debug, Clone, Default)]
pub struct Uninstall {
    /// The key's own name.
    pub key: String,
    pub name: String,
    pub publisher: String,
    pub location: String,
    pub uninstall: String,
    pub icon: String,
}

impl Uninstall {
    /// Its install folder, when it names one that exists.
    fn dir(&self) -> Option<PathBuf> {
        let d = PathBuf::from(self.location.trim().trim_matches('"'));
        (d.parent().is_some() && d.is_dir()).then_some(d)
    }

    /// The folders its program may be in: the install folder, and the ones
    /// its icon and its uninstaller are in (installers that name no folder).
    pub fn dirs(&self) -> Vec<PathBuf> {
        let file_dir = |s: &str| Path::new(s).parent().filter(|d| d.parent().is_some() && d.is_dir()).map(Path::to_path_buf);
        let mut out: Vec<PathBuf> = self.dir().into_iter().collect();
        out.extend(file_dir(self.icon.split(',').next().unwrap_or("").trim().trim_matches('"')));
        out.extend(command_exe(&self.uninstall).and_then(|p| file_dir(&p.to_string_lossy())));
        // Windows' own folders hold everyone's uninstallers.
        let windows = std::env::var_os("SystemRoot").map(PathBuf::from);
        out.retain(|d| windows.as_ref().is_none_or(|w| !d.starts_with(w)));
        out
    }

    /// The program its icon is taken from (`"C:\…\game.exe",0`), when that
    /// is a program in its folder.
    fn icon_exe(&self, dir: &Path) -> Option<PathBuf> {
        let icon = self.icon.split(',').next().unwrap_or("").trim().trim_matches('"');
        let p = PathBuf::from(icon);
        let ok = p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) && p.starts_with(dir) && p.is_file() && !discover::is_junk_exe(&p);
        ok.then_some(p)
    }
}

/// The programs registered for uninstall on this PC (machine and user).
pub fn uninstall_entries() -> Vec<Uninstall> {
    #[cfg(windows)]
    {
        registry::uninstall_entries()
    }
    #[cfg(not(windows))]
    Vec::new()
}

/// The games of the EA app, Ubisoft Connect, the Rockstar Games Launcher,
/// Amazon Games and Battle.net (Windows), or Heroic's and DroidDeck's
/// (Linux), installed on this device.
pub fn installed_games() -> Vec<Found> {
    installed_games_with(&uninstall_entries())
}

/// [`installed_games`] with the uninstall entries already read.
pub fn installed_games_with(entries: &[Uninstall]) -> Vec<Found> {
    #[cfg(windows)]
    {
        let mut out = from_uninstall(entries);
        out.extend(ubisoft_games(&registry::ubisoft_installs(), entries));
        out
    }
    #[cfg(not(windows))]
    {
        let _ = entries;
        let mut out = heroic::games(&heroic::config_dirs());
        out.extend(droiddeck::games(&droiddeck::roots()));
        out
    }
}

fn found(platform: &str, id: &str, name: &str, dir: PathBuf, exe: Option<PathBuf>) -> Found {
    let name = discover::clean_store_name(name);
    let mut f = Found {
        id: format!("{platform}:{id}"),
        match_key: discover::match_key(&name),
        name,
        source: platform.into(),
        platform: Some(platform.into()),
        platform_id: Some(id.to_string()),
        install_store: Some(platform.into()),
        install: Some(dir.to_string_lossy().into_owned()),
        ..Default::default()
    };
    if let Some(exe) = exe {
        f.adapter = adapters::detect(&exe).map(|a| a.key.clone());
        f.exe = Some(exe.to_string_lossy().into_owned());
    }
    f
}

/// The program that starts a game in `dir`: the one its uninstall entry
/// shows the icon of, else the likeliest one in the folder.
fn game_exe(e: &Uninstall, dir: &Path) -> Option<PathBuf> {
    e.icon_exe(dir).or_else(|| discover::pick_exe(dir))
}

/// The games the EA app, the Rockstar Games Launcher, Amazon Games and
/// Battle.net installed, from the programs registered for uninstall.
pub fn from_uninstall(entries: &[Uninstall]) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    for e in entries {
        let Some(f) = ea_game(e).or_else(|| rockstar_game(e)).or_else(|| amazon_game(e)).or_else(|| battlenet_game(e)) else { continue };
        if !out.iter().any(|o| o.id == f.id) {
            out.push(f);
        }
    }
    out
}

/// A game the EA app (or Origin) installed.
pub fn ea_game(e: &Uninstall) -> Option<Found> {
    let dir = e.dir()?;
    let by_cleanup = e.uninstall.to_lowercase().contains(r"\eainstaller\");
    let by_installer = e.publisher.to_lowercase().contains("electronic arts") && dir.join("__Installer").join("installerdata.xml").is_file();
    if !(by_cleanup || by_installer) || e.name.trim().is_empty() {
        return None;
    }
    let id = dir.file_name()?.to_string_lossy().into_owned();
    Some(found("ea", &id, &e.name, dir.clone(), game_exe(e, &dir)))
}

/// The title id in a Rockstar Games Launcher uninstall command
/// (`"…\Launcher.exe" -enableFullMode -uninstall=gta5`).
pub fn rockstar_title(uninstall: &str) -> Option<String> {
    let lower = uninstall.to_lowercase();
    let at = lower.find("launcher.exe").or_else(|| lower.find("uninstall.exe"))?;
    let rest = &uninstall[at..];
    let start = rest.to_lowercase().find("-uninstall=")? + "-uninstall=".len();
    let id: String = rest[start..].trim_matches('"').chars().take_while(|c| !c.is_whitespace() && *c != '"').collect();
    (!id.is_empty()).then_some(id)
}

/// A game the Rockstar Games Launcher installed.
pub fn rockstar_game(e: &Uninstall) -> Option<Found> {
    let id = rockstar_title(&e.uninstall)?;
    let dir = e.dir()?;
    Some(found("rockstar", &id, &e.name, dir.clone(), game_exe(e, &dir)))
}

/// The value after `flag` in a command line (`-p amzn1.adg…`).
fn arg_after(command: &str, flag: &str) -> Option<String> {
    let args = util::split_args(command);
    args.iter().position(|a| a.eq_ignore_ascii_case(flag)).and_then(|i| args.get(i + 1)).cloned().filter(|v| !v.is_empty())
}

/// The program an Amazon Games game starts, from its `fuel.json`.
pub fn fuel_exe(dir: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(dir.join("fuel.json")).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let cmd = v["Main"]["Command"].as_str()?.trim();
    let exe = dir.join(util::native_sep(cmd));
    (!cmd.is_empty() && exe.is_file()).then_some(exe)
}

/// A game Amazon Games installed.
pub fn amazon_game(e: &Uninstall) -> Option<Found> {
    if !e.uninstall.to_lowercase().contains("amazon game remover.exe") {
        return None;
    }
    let id = arg_after(&e.uninstall, "-p")?;
    let dir = e.dir()?;
    let exe = fuel_exe(&dir).or_else(|| game_exe(e, &dir));
    let mut f = found("amazon", &id, &e.name, dir, exe);
    f.launch_uri = Some(format!("amazon-games://play/{id}"));
    Some(f)
}

/// The game id in a Battle.net uninstall command (`--uid=wow`), not the
/// client's own (`battle.net`).
pub fn battlenet_uid(uninstall: &str) -> Option<String> {
    let lower = uninstall.to_lowercase();
    if !lower.contains("battle.net") {
        return None;
    }
    let start = lower.find("--uid=")? + "--uid=".len();
    let id: String = uninstall[start..].trim_start_matches('"').chars().take_while(|c| !c.is_whitespace() && *c != '"').collect();
    (!id.is_empty() && !id.to_lowercase().starts_with("battle.net")).then_some(id)
}

/// A game Battle.net installed (test and beta versions left out).
pub fn battlenet_game(e: &Uninstall) -> Option<Found> {
    let id = battlenet_uid(&e.uninstall)?;
    let name = e.name.trim();
    if name.is_empty() || name.ends_with("Test") || name.ends_with("Beta") {
        return None;
    }
    let dir = e.dir()?;
    Some(found("battlenet", &id, name, dir.clone(), game_exe(e, &dir)))
}

/// Games Ubisoft Connect installed: `(id, InstallDir)` from its registry
/// key, named by their uninstall entries (`Uplay Install <id>`), else by
/// their folder.
pub fn ubisoft_games(installs: &[(String, String)], entries: &[Uninstall]) -> Vec<Found> {
    let mut out = Vec::new();
    for (id, dir) in installs {
        let dir = PathBuf::from(util::native_sep(dir.trim().trim_end_matches(['/', '\\'])));
        if !dir.is_dir() || out.iter().any(|f: &Found| f.platform_id.as_deref() == Some(id.as_str())) {
            continue;
        }
        let entry = entries.iter().find(|e| e.key.eq_ignore_ascii_case(&format!("Uplay Install {id}")));
        let folder = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let name = entry.map(|e| e.name.trim().to_string()).filter(|n| !n.is_empty()).unwrap_or(folder);
        let exe = entry.and_then(|e| e.icon_exe(&dir)).or_else(|| discover::pick_exe(&dir));
        let mut f = found("ubisoft", id, &name, dir, exe);
        f.launch_uri = Some(format!("uplay://launch/{id}/0"));
        out.push(f);
    }
    out
}

// --- The platforms' own programs ---------------------------------------------

/// The program in a command line (`"C:\…\Launcher.exe" "%1"`).
pub fn command_exe(command: &str) -> Option<PathBuf> {
    let c = command.trim();
    let exe = if let Some(rest) = c.strip_prefix('"') {
        rest.split('"').next()?.to_string()
    } else {
        let lower = c.to_lowercase();
        let end = lower.find(".exe")? + 4;
        c[..end].to_string()
    };
    (!exe.is_empty()).then(|| PathBuf::from(exe))
}

/// `rel` (`a\b\c.exe`) under `base`, one folder at a time.
fn under(base: &Path, rel: &str) -> PathBuf {
    rel.split(['\\', '/']).fold(base.to_path_buf(), |p, part| p.join(part))
}

/// The client program of `platform` named in the uninstall entries: the
/// entry `pick` finds, its folder, and the program's name in it.
fn client_in(entries: &[Uninstall], pick: impl Fn(&Uninstall) -> bool, exes: &[&str]) -> Option<PathBuf> {
    entries.iter().filter(|e| pick(e)).find_map(|e| {
        let dir = PathBuf::from(e.location.trim().trim_matches('"'));
        exes.iter().map(|x| under(&dir, x)).find(|p| p.is_file())
    })
}

/// Where a platform's own program is, from the uninstall entries and the
/// usual folders (`program_files`, `program_files_x86`, `local_app_data`).
/// The registry's link handlers and keys are tried by the caller first.
pub fn client_from(platform: &str, entries: &[Uninstall], program_files: &Path, program_files_x86: &Path, local_app_data: &Path) -> Option<PathBuf> {
    let named = |n: &'static str| move |e: &Uninstall| e.name.trim().eq_ignore_ascii_case(n);
    let found = match platform {
        "ea" => client_in(entries, named("EA app"), &[r"EA Desktop\EADesktop.exe", "EADesktop.exe"]),
        "ubisoft" => client_in(entries, named("Ubisoft Connect"), &["UbisoftConnect.exe", "upc.exe"]),
        "rockstar" => client_in(entries, named("Rockstar Games Launcher"), &["Launcher.exe"]),
        "amazon" => client_in(entries, named("Amazon Games"), &["Amazon Games.exe"]),
        "battlenet" => client_in(entries, |e| e.uninstall.to_lowercase().contains("-uid=battle.net"), &["Battle.net.exe", "Battle.net Launcher.exe"]),
        "epic" => client_in(entries, named("Epic Games Launcher"), &[r"Portal\Binaries\Win64\EpicGamesLauncher.exe", "EpicGamesLauncher.exe"]),
        _ => None,
    };
    found.or_else(|| {
        let usual: Vec<PathBuf> = match platform {
            "ea" => vec![under(program_files, r"Electronic Arts\EA Desktop\EA Desktop\EADesktop.exe")],
            "ubisoft" => vec![
                under(program_files_x86, r"Ubisoft\Ubisoft Game Launcher\UbisoftConnect.exe"),
                under(program_files_x86, r"Ubisoft\Ubisoft Game Launcher\upc.exe"),
            ],
            "rockstar" => vec![under(program_files, r"Rockstar Games\Launcher\Launcher.exe")],
            "amazon" => vec![under(local_app_data, r"Amazon Games\App\Amazon Games.exe")],
            "battlenet" => vec![under(program_files_x86, r"Battle.net\Battle.net.exe")],
            "epic" => vec![
                under(program_files_x86, r"Epic Games\Launcher\Portal\Binaries\Win64\EpicGamesLauncher.exe"),
                under(local_app_data, r"Epic Games\Launcher\EpicGamesLauncher.exe"),
            ],
            "gog" => vec![under(program_files_x86, r"GOG Galaxy\GalaxyClient.exe")],
            _ => Vec::new(),
        };
        usual.into_iter().find(|p| p.is_file())
    })
}

/// The program of `platform` on this device, when it is installed.
pub fn client_exe(platform: &str) -> Option<PathBuf> {
    match platform {
        "steam" => crate::spec::steam_root().map(|r| r.join("steam.exe")).filter(|p| p.is_file()),
        "xbox" => logos::xbox_app(),
        _ => {
            #[cfg(windows)]
            {
                if let Some(p) = registry::client(platform).filter(|p| p.is_file()) {
                    return Some(p);
                }
                let var = |v: &str, d: &str| std::env::var_os(v).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(d));
                let local = dirs::data_local_dir().unwrap_or_default();
                client_from(
                    platform,
                    &uninstall_entries(),
                    &var("ProgramFiles", r"C:\Program Files"),
                    &var("ProgramFiles(x86)", r"C:\Program Files (x86)"),
                    &local,
                )
            }
            #[cfg(not(windows))]
            None
        }
    }
}

/// The logo of `platform`: its program's icon, when the program is here.
/// Looked up again after a few minutes (the library asks for every game of
/// the platform, and finding its program reads the registry).
pub fn logo(platform: &str) -> Option<PathBuf> {
    type Memo = std::collections::HashMap<String, (std::time::Instant, Option<PathBuf>)>;
    static MEMO: std::sync::Mutex<Option<Memo>> = std::sync::Mutex::new(None);
    let fresh = |at: &std::time::Instant| at.elapsed() < std::time::Duration::from_secs(600);
    if let Some((_, hit)) = MEMO.lock().ok().and_then(|m| m.as_ref()?.get(platform).filter(|(at, _)| fresh(at)).cloned()) {
        return hit.filter(|f| f.is_file());
    }
    let found = client_exe(platform).and_then(|e| logos::of_exe(&e));
    if let Ok(mut m) = MEMO.lock() {
        m.get_or_insert_with(Default::default).insert(platform.to_string(), (std::time::Instant::now(), found.clone()));
    }
    found
}

// --- Folders of games the platforms' records don't name -----------------------
//
// A platform may have games its own records don't name: games left on
// another drive after Windows was reinstalled, a launcher installed
// somewhere unusual. The user points Ludonimbus to the folder
// ([`AppConfig::platform_dirs`]), or "find again" looks in the folders the
// platform usually installs to on each drive ([`find_dirs`]). A game's
// folder is told by what the platform leaves in it:
// - Epic Games: `.egstore\` (its `*.mancpn` names the game's app name);
// - GOG: `goggame-<id>.info` (id, name and the program its play task starts);
// - EA: `__Installer\installerdata.xml`;
// - Amazon Games: `fuel.json`;
// - Battle.net: `.build.info`;
// - Xbox app: `Content\MicrosoftGame.config`.
// Ubisoft Connect and the Rockstar Games Launcher leave nothing to tell by:
// in a folder chosen for them, each subfolder with a game program counts,
// but not the launcher's own.

/// Where `platform`'s own program is in a folder it may be installed in.
fn client_rel(platform: &str) -> &'static [&'static str] {
    match platform {
        "epic" => &[
            "EpicGamesLauncher.exe",
            r"Win64\EpicGamesLauncher.exe",
            r"Binaries\Win64\EpicGamesLauncher.exe",
            r"Portal\Binaries\Win64\EpicGamesLauncher.exe",
            r"Launcher\Portal\Binaries\Win64\EpicGamesLauncher.exe",
        ],
        "gog" => &["GalaxyClient.exe", r"GOG Galaxy\GalaxyClient.exe"],
        "ea" => &[
            "EADesktop.exe",
            r"EA Desktop\EADesktop.exe",
            r"EA Desktop\EA Desktop\EADesktop.exe",
            r"Electronic Arts\EA Desktop\EA Desktop\EADesktop.exe",
            "Origin.exe",
            r"Origin\Origin.exe",
        ],
        "ubisoft" => &["UbisoftConnect.exe", "upc.exe", r"Ubisoft Game Launcher\UbisoftConnect.exe", r"Ubisoft Game Launcher\upc.exe"],
        "rockstar" => &[r"Launcher\Launcher.exe"],
        "amazon" => &["Amazon Games.exe", r"App\Amazon Games.exe"],
        "battlenet" => &["Battle.net.exe", "Battle.net Launcher.exe", r"Battle.net\Battle.net.exe", r"Battle.net\Battle.net Launcher.exe"],
        _ => &[],
    }
}

/// `platform`'s own program in `dir`.
fn client_at(platform: &str, dir: &Path) -> Option<PathBuf> {
    // The Rockstar Games Launcher's folder itself (`Launcher.exe` alone says too little).
    let named = |p: Option<&Path>, n: &str| p.and_then(Path::file_name).is_some_and(|f| f.to_string_lossy().eq_ignore_ascii_case(n));
    if platform == "rockstar" && named(Some(dir), "Launcher") && named(dir.parent(), "Rockstar Games") {
        return Some(dir.join("Launcher.exe")).filter(|p| p.is_file());
    }
    client_rel(platform).iter().map(|r| under(dir, r)).find(|p| p.is_file())
}

/// `platform`'s own program in `dir`, or next to it (Ubisoft Connect keeps
/// its games in a `games` folder beside its program).
pub fn client_near(platform: &str, dir: &Path) -> Option<PathBuf> {
    client_at(platform, dir).or_else(|| dir.parent().and_then(|p| client_at(platform, p)))
}

/// Whether `dir` is a game `platform` installed, by what the platform
/// leaves in a game's folder; `None` when it leaves nothing to tell by.
fn game_mark(platform: &str, dir: &Path) -> Option<bool> {
    Some(match platform {
        "epic" => dir.join(".egstore").is_dir(),
        "gog" => gog_info(dir).is_some(),
        "ea" => dir.join("__Installer").join("installerdata.xml").is_file(),
        "amazon" => dir.join("fuel.json").is_file(),
        "battlenet" => dir.join(".build.info").is_file(),
        "xbox" => dir.join("Content").join("MicrosoftGame.config").is_file(),
        _ => return None,
    })
}

/// A GOG game's `goggame-<id>.info`: its id, its name, and the program its
/// primary play task starts. Of several (a game and its add-ons), the
/// game's own: the one whose id is its root game's.
pub fn gog_info(dir: &Path) -> Option<(String, String, Option<PathBuf>)> {
    let mut infos: Vec<serde_json::Value> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_lowercase();
            n.starts_with("goggame-") && n.ends_with(".info")
        })
        .filter_map(|e| std::fs::read_to_string(e.path()).ok().and_then(|s| serde_json::from_str(&s).ok()))
        .filter(|v: &serde_json::Value| v["gameId"].as_str().is_some_and(|i| !i.is_empty()))
        .collect();
    infos.sort_by_key(|v| v["gameId"] != v["rootGameId"]);
    let v = infos.into_iter().next()?;
    let exe = v["playTasks"].as_array().and_then(|tasks| {
        tasks
            .iter()
            .filter(|t| t["type"].as_str() == Some("FileTask"))
            .min_by_key(|t| !t["isPrimary"].as_bool().unwrap_or(false))
            .and_then(|t| t["path"].as_str())
            .map(|p| dir.join(util::native_sep(p)))
            .filter(|p| p.is_file())
    });
    Some((v["gameId"].as_str()?.to_string(), v["name"].as_str().unwrap_or("").trim().to_string(), exe))
}

/// An Epic game's app name, from its `.egstore\*.mancpn`.
fn epic_app_name(dir: &Path) -> Option<String> {
    std::fs::read_dir(dir.join(".egstore")).ok()?.flatten().find_map(|e| {
        let p = e.path();
        if p.extension().is_none_or(|x| !x.eq_ignore_ascii_case("mancpn")) {
            return None;
        }
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&p).ok()?).ok()?;
        v["AppName"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
    })
}

/// The game `platform` installed in `dir`, when it is one.
fn folder_game(platform: &str, dir: &Path) -> Option<Found> {
    let folder = dir.file_name()?.to_string_lossy().into_owned();
    let mark = game_mark(platform, dir);
    if mark == Some(false) || (mark.is_none() && client_at(platform, dir).is_some()) {
        return None;
    }
    let (id, name, exe) = match platform {
        "gog" => {
            let (id, name, exe) = gog_info(dir)?;
            (id, if name.is_empty() { folder.clone() } else { name }, exe)
        }
        "epic" => (epic_app_name(dir).unwrap_or_else(|| folder.clone()), folder.clone(), None),
        "amazon" => (folder.clone(), folder.clone(), fuel_exe(dir)),
        _ => (folder.clone(), folder.clone(), None),
    };
    let exe = exe.or_else(|| discover::pick_exe(dir));
    // With nothing to tell by, a folder is a game only when it has one.
    if mark.is_none() && exe.is_none() {
        return None;
    }
    Some(found(platform, &id, &name, dir.to_path_buf(), exe))
}

/// The games `platform` installed in `dir`: the folder itself when it is
/// one, else its subfolders.
pub fn folder_games(platform: &str, dir: &Path) -> Vec<Found> {
    if platform == "xbox" {
        // A folder the Xbox app installs to, or one game's folder in it.
        let content = dir.join("Content");
        if game_mark("xbox", dir) != Some(true) {
            return discover::xbox_games_in(&[dir.to_path_buf()]);
        }
        let Some(parent) = dir.parent() else { return Vec::new() };
        return discover::xbox_games_in(&[parent.to_path_buf()])
            .into_iter()
            .filter(|f| f.install.as_deref().is_some_and(|i| util::same_path(i, &content.to_string_lossy())))
            .collect();
    }
    if game_mark(platform, dir) == Some(true) {
        return folder_game(platform, dir).into_iter().collect();
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    dirs.sort();
    dirs.iter().filter_map(|d| folder_game(platform, d)).collect()
}

/// The games in the folders chosen for each platform
/// ([`AppConfig::platform_dirs`]).
pub fn chosen_games(cfg: &AppConfig) -> Vec<Found> {
    cfg.platform_dirs
        .iter()
        .filter(|(p, _)| is_platform(p) && p.as_str() != "steam")
        .flat_map(|(p, dirs)| dirs.iter().flat_map(move |d| folder_games(p, d)))
        .collect()
}

/// The folders `platform` usually installs games to, from a drive's root.
fn usual_rel(platform: &str) -> &'static [&'static str] {
    match platform {
        "epic" => &["Epic Games", "EpicGames", r"Program Files\Epic Games", r"Games\Epic Games", r"Games\EpicGames"],
        "gog" => &["GOG Games", r"Program Files (x86)\GOG Galaxy\Games", r"Program Files\GOG Galaxy\Games", r"Games\GOG Galaxy", r"Games\GOG Games"],
        "ea" => &["EA Games", r"Program Files\EA Games", r"Program Files (x86)\Origin Games", "Origin Games", r"Games\EA Games"],
        "ubisoft" => &[
            r"Program Files (x86)\Ubisoft\Ubisoft Game Launcher\games",
            r"Program Files\Ubisoft\Ubisoft Game Launcher\games",
            r"Ubisoft\Ubisoft Game Launcher\games",
            "Ubisoft Games",
            r"Games\Ubisoft",
        ],
        "rockstar" => &[r"Program Files\Rockstar Games", "Rockstar Games", r"Games\Rockstar Games"],
        "amazon" => &[r"Amazon Games\Library", r"Games\Amazon Games\Library"],
        "battlenet" => &[r"Program Files (x86)", "Program Files", "Games", "Battle.net Games", r"Games\Battle.net"],
        "xbox" => &["XboxGames", r"Games\XboxGames"],
        _ => &[],
    }
}

/// The usual game folders of `platform` on `drives` that are there.
pub fn usual_dirs(platform: &str, drives: &[PathBuf]) -> Vec<PathBuf> {
    drives.iter().flat_map(|d| usual_rel(platform).iter().map(move |r| under(d, r))).filter(|p| p.is_dir()).collect()
}

/// Where "find again" looks: each drive of this PC (Windows), the home
/// folder and the other drives elsewhere.
pub fn drives() -> Vec<PathBuf> {
    if cfg!(windows) {
        return (b'C'..=b'Z').map(|l| PathBuf::from(format!("{}:\\", l as char))).filter(|d| d.is_dir()).collect();
    }
    dirs::home_dir().into_iter().chain(crate::paths::extra_drives()).collect()
}

/// "Find again": the usual folders of `platform` on `drives` holding games
/// its own records don't name (`known`: their programs, by
/// [`util::norm_path`]), with how many such games each holds.
pub fn find_dirs(platform: &str, drives: &[PathBuf], known: &HashSet<String>) -> Vec<(PathBuf, usize)> {
    usual_dirs(platform, drives)
        .into_iter()
        .filter_map(|d| {
            let new = folder_games(platform, &d).iter().filter(|f| f.exe.as_deref().is_none_or(|e| !known.contains(&util::norm_path(e)))).count();
            (new > 0).then_some((d, new))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(key: &str, name: &str, location: &Path, uninstall: &str) -> Uninstall {
        Uninstall { key: key.into(), name: name.into(), location: location.to_string_lossy().into_owned(), uninstall: uninstall.into(), ..Default::default() }
    }

    fn touch(p: &Path) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, b"x").unwrap();
    }

    #[test]
    fn reads_launchers_uninstall_entries() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = |n: &str| tmp.path().join(n);
        touch(&dir("Titanfall2").join("Titanfall2.exe"));
        touch(&dir("Need for Speed Heat").join("NeedForSpeedHeat.exe"));
        touch(&dir("Need for Speed Heat").join("__Installer").join("installerdata.xml"));
        touch(&dir("Grand Theft Auto V").join("GTA5.exe"));
        touch(&dir("Grand Theft Auto V").join("PlayGTAV.exe"));
        touch(&dir("Tomb Raider").join("TRLauncher.exe"));
        std::fs::write(dir("Tomb Raider").join("fuel.json"), r#"{"Main":{"Command":"bin/TombRaider.exe","Args":[]}}"#).unwrap();
        touch(&dir("Tomb Raider").join("bin").join("TombRaider.exe"));
        touch(&dir("Overwatch").join("Overwatch Launcher.exe"));
        touch(&dir("Battle.net").join("Battle.net.exe"));

        let mut nfs = entry("{NFS}", "Need for Speed™ Heat", &dir("Need for Speed Heat"), "\"C:\\Program Files\\EA app\\EAUninstall.exe\"");
        nfs.publisher = "Electronic Arts".into();
        let mut gta = entry(
            "{5EFC6C07}",
            "Grand Theft Auto V",
            &dir("Grand Theft Auto V"),
            r#""C:\Program Files\Rockstar Games\Launcher\Launcher.exe" -enableFullMode -uninstall=gta5"#,
        );
        gta.icon = format!("{},0", dir("Grand Theft Auto V").join("PlayGTAV.exe").display());
        let entries = vec![
            entry(
                "Titanfall2",
                "Titanfall® 2",
                &dir("Titanfall2"),
                r#""C:\Program Files\Common Files\EAInstaller\Titanfall2\Cleanup.exe" uninstall_game -autologging"#,
            ),
            nfs,
            gta,
            entry(
                "AmazonGames/Tomb Raider",
                "Tomb Raider",
                &dir("Tomb Raider"),
                r#""C:\Users\me\AppData\Local\Amazon Games\App\Amazon Game Remover.exe" -m Game -p amzn1.adg.product.1234"#,
            ),
            entry(
                "Overwatch",
                "Overwatch",
                &dir("Overwatch"),
                r#""C:\ProgramData\Battle.net\Agent\Blizzard Uninstaller.exe" --lang=enUS --uid=prometheus --displayname="Overwatch""#,
            ),
            // The clients themselves, a test realm, a folder that is gone, an ordinary program.
            entry(
                "Battle.net",
                "Battle.net",
                &dir("Battle.net"),
                r#""C:\Program Files (x86)\Battle.net\Battle.net Uninstaller.exe" --lang=enUS --uid=battle.net"#,
            ),
            entry("OverwatchTest", "Overwatch Test", &dir("Overwatch"), r#""C:\ProgramData\Battle.net\Agent\Blizzard Uninstaller.exe" --uid=prometheus_test"#),
            entry("Gone", "Gone", &dir("Gone"), r#""C:\Program Files\Common Files\EAInstaller\Gone\Cleanup.exe""#),
            entry("7-Zip", "7-Zip", &dir("Titanfall2"), r#""C:\Program Files\7-Zip\Uninstall.exe""#),
        ];
        let list = from_uninstall(&entries);
        let by = |id: &str| list.iter().find(|f| f.id == id).unwrap_or_else(|| panic!("{id} in {list:?}"));
        assert_eq!(list.len(), 5, "{list:?}");

        let tf = by("ea:Titanfall2");
        assert_eq!((tf.name.as_str(), tf.source.as_str(), tf.platform.as_deref()), ("Titanfall 2", "ea", Some("ea")));
        assert!(tf.exe.as_deref().unwrap().ends_with("Titanfall2.exe"));
        assert_eq!(tf.install.as_deref(), Some(dir("Titanfall2").to_string_lossy().as_ref()));
        assert_eq!(by("ea:Need for Speed Heat").name, "Need for Speed Heat");

        // Started by the program its entry shows the icon of.
        let gta = by("rockstar:gta5");
        assert!(gta.exe.as_deref().unwrap().ends_with("PlayGTAV.exe"));
        assert_eq!(gta.platform_id.as_deref(), Some("gta5"));

        // fuel.json names the program; Amazon Games starts it by its link.
        let tr = by("amazon:amzn1.adg.product.1234");
        assert!(Path::new(tr.exe.as_deref().unwrap()).ends_with(Path::new("bin").join("TombRaider.exe")));
        assert_eq!(tr.launch_uri.as_deref(), Some("amazon-games://play/amzn1.adg.product.1234"));

        let ow = by("battlenet:prometheus");
        assert_eq!(ow.name, "Overwatch");
        assert!(ow.exe.as_deref().unwrap().ends_with("Overwatch Launcher.exe"));
    }

    #[test]
    fn reads_ids_in_uninstall_commands() {
        assert_eq!(rockstar_title(r#""C:\Program Files\Rockstar Games\Launcher\Launcher.exe" -enableFullMode -uninstall=rdr2"#).as_deref(), Some("rdr2"));
        assert_eq!(rockstar_title(r#""D:\R\uninstall.exe" -uninstall=gta5"#).as_deref(), Some("gta5"));
        assert_eq!(rockstar_title(r#""C:\Program Files\Rockstar Games\Launcher\uninstall.exe""#), None);
        assert_eq!(
            battlenet_uid(r#""C:\ProgramData\Battle.net\Agent\Blizzard Uninstaller.exe" --lang=enUS --uid=wow_enus --displayname="World of Warcraft""#)
                .as_deref(),
            Some("wow_enus")
        );
        assert_eq!(battlenet_uid(r#""C:\Program Files (x86)\Battle.net\Battle.net Uninstaller.exe" --uid=battle.net"#), None);
        assert_eq!(battlenet_uid(r#""C:\Other\setup.exe" --uid=x"#), None);
        assert_eq!(arg_after(r#""C:\A\Amazon Game Remover.exe" -m Game -p abc"#, "-p").as_deref(), Some("abc"));
    }

    #[test]
    fn reads_ubisoft_installs() {
        let tmp = tempfile::tempdir().unwrap();
        let ac = tmp.path().join("games").join("Assassin's Creed Origins");
        touch(&ac.join("ACOrigins.exe"));
        let rayman = tmp.path().join("games").join("Rayman Legends");
        touch(&rayman.join("Rayman Legends.exe"));
        let fwd = |p: &Path| format!("{}/", p.to_string_lossy().replace('\\', "/"));
        let installs = vec![("3539".to_string(), fwd(&ac)), ("410".to_string(), fwd(&rayman)), ("9".to_string(), fwd(&tmp.path().join("gone")))];
        let entries = vec![Uninstall { key: "Uplay Install 3539".into(), name: "Assassin's Creed® Origins".into(), ..Default::default() }];
        let list = ubisoft_games(&installs, &entries);
        assert_eq!(list.len(), 2);
        assert_eq!((list[0].id.as_str(), list[0].name.as_str()), ("ubisoft:3539", "Assassin's Creed Origins"));
        assert_eq!(list[0].launch_uri.as_deref(), Some("uplay://launch/3539/0"));
        assert!(list[0].exe.as_deref().unwrap().ends_with("ACOrigins.exe"));
        // No uninstall entry: named by its folder.
        assert_eq!(list[1].name, "Rayman Legends");
    }

    #[test]
    fn reads_games_in_folders_chosen_for_a_platform() {
        let tmp = tempfile::tempdir().unwrap();

        // Epic: a game's folder has `.egstore`, whose manifest names its app.
        let epic = tmp.path().join("Epic Games");
        touch(&epic.join("Hades").join("Hades.exe"));
        std::fs::write(
            {
                let d = epic.join("Hades").join(".egstore");
                std::fs::create_dir_all(&d).unwrap();
                d.join("A1B2.mancpn")
            },
            r#"{"FormatVersion":0,"AppName":"Min","CatalogNamespace":"ns","CatalogItemId":"id"}"#,
        )
        .unwrap();
        touch(&epic.join("Launcher").join("Portal").join("Binaries").join("Win64").join("EpicGamesLauncher.exe"));
        touch(&epic.join("Loose").join("Loose.exe"));
        let games = folder_games("epic", &epic);
        assert_eq!(games.len(), 1, "{games:?}");
        assert_eq!((games[0].id.as_str(), games[0].name.as_str(), games[0].platform.as_deref()), ("epic:Min", "Hades", Some("epic")));
        assert!(games[0].exe.as_deref().unwrap().ends_with("Hades.exe"));
        assert!(client_near("epic", &epic).is_some_and(|p| p.ends_with("EpicGamesLauncher.exe")));
        // One game's own folder chosen: that game.
        assert_eq!(folder_games("epic", &epic.join("Hades")).len(), 1);

        // GOG: the info file names the game and the program it starts; an add-on's doesn't win.
        let witcher = tmp.path().join("GOG Games").join("Witcher");
        touch(&witcher.join("bin").join("witcher.exe"));
        std::fs::write(
            witcher.join("goggame-1207658924.info"),
            r#"{"gameId":"1207658924","rootGameId":"1207658924","name":"The Witcher","playTasks":[{"isPrimary":true,"type":"FileTask","path":"bin/witcher.exe"}]}"#,
        )
        .unwrap();
        std::fs::write(witcher.join("goggame-1.info"), r#"{"gameId":"1","rootGameId":"1207658924","name":"Bonus"}"#).unwrap();
        let gog = folder_games("gog", witcher.parent().unwrap());
        assert_eq!(gog.len(), 1, "{gog:?}");
        assert_eq!((gog[0].id.as_str(), gog[0].name.as_str()), ("gog:1207658924", "The Witcher"));
        assert!(Path::new(gog[0].exe.as_deref().unwrap()).ends_with(Path::new("bin").join("witcher.exe")));

        // Rockstar leaves nothing to tell by: subfolders with a program, but not its launcher's.
        let rockstar = tmp.path().join("Rockstar Games");
        touch(&rockstar.join("Launcher").join("Launcher.exe"));
        touch(&rockstar.join("Red Dead Redemption 2").join("RDR2.exe"));
        touch(&rockstar.join("Empty").join("readme.txt"));
        let names: Vec<String> = folder_games("rockstar", &rockstar).into_iter().map(|f| f.name).collect();
        assert_eq!(names, ["Red Dead Redemption 2"]);
        assert!(client_near("rockstar", &rockstar).is_some());
        assert!(client_near("rockstar", &epic).is_none());

        // "Find again": the usual folders on a drive, but only for games the records don't name.
        let drive = tmp.path().to_path_buf();
        assert_eq!(find_dirs("epic", std::slice::from_ref(&drive), &HashSet::new()), vec![(epic.clone(), 1)]);
        let known: HashSet<String> = games.iter().filter_map(|f| f.exe.as_deref().map(util::norm_path)).collect();
        assert!(find_dirs("epic", &[drive], &known).is_empty());

        // The folders kept in the settings are read as their platform's; Steam's never.
        let cfg = AppConfig { platform_dirs: [("epic".to_string(), vec![epic.clone()]), ("steam".to_string(), vec![epic])].into(), ..Default::default() };
        assert_eq!(chosen_games(&cfg).len(), 1);
    }

    #[test]
    fn finds_the_platforms_programs() {
        assert_eq!(
            command_exe(r#""C:\Users\me\AppData\Local\Epic Games\Launcher\EpicGamesLauncher.exe" "%1""#),
            Some(PathBuf::from(r"C:\Users\me\AppData\Local\Epic Games\Launcher\EpicGamesLauncher.exe"))
        );
        assert_eq!(command_exe(r"C:\Steam\Steam.exe -- %1"), Some(PathBuf::from(r"C:\Steam\Steam.exe")));
        assert_eq!(command_exe(""), None);

        let tmp = tempfile::tempdir().unwrap();
        let (pf, pf86, local) = (tmp.path().join("pf"), tmp.path().join("pf86"), tmp.path().join("local"));
        let rgl = tmp.path().join("RGL").join("Launcher.exe");
        touch(&rgl);
        let amazon = local.join("Amazon Games").join("App").join("Amazon Games.exe");
        touch(&amazon);
        let entries = vec![entry("Rockstar Games Launcher", "Rockstar Games Launcher", rgl.parent().unwrap(), r#""x\uninstall.exe""#)];
        assert_eq!(client_from("rockstar", &entries, &pf, &pf86, &local), Some(rgl));
        // The usual folder when no entry names it.
        assert_eq!(client_from("amazon", &entries, &pf, &pf86, &local), Some(amazon));
        assert_eq!(client_from("ubisoft", &entries, &pf, &pf86, &local), None);
        assert_eq!(name("battlenet"), "Battle.net");
        assert!(PLATFORMS.iter().all(|p| !name(p).is_empty()));
    }
}
