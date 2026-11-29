//! What the launchers registered with Windows (read only).

use super::{command_exe, Uninstall};
use std::path::{Path, PathBuf};
use winreg::enums::{HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use winreg::RegKey;

/// The programs registered for uninstall, for the machine and this user.
pub fn uninstall_entries() -> Vec<Uninstall> {
    let places = [
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_CURRENT_USER, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
    ];
    let mut out = Vec::new();
    for (hive, path) in places {
        let Ok(list) = RegKey::predef(hive).open_subkey(path) else { continue };
        for key in list.enum_keys().flatten() {
            let Ok(k) = list.open_subkey(&key) else { continue };
            let get = |n: &str| k.get_value::<String, _>(n).unwrap_or_default();
            let name = get("DisplayName");
            if name.trim().is_empty() {
                continue;
            }
            out.push(Uninstall {
                key,
                name: name.trim().to_string(),
                publisher: get("Publisher"),
                location: get("InstallLocation"),
                uninstall: get("UninstallString"),
                icon: get("DisplayIcon"),
            });
        }
    }
    out
}

/// Ubisoft Connect's installs: `(id, InstallDir)`.
pub fn ubisoft_installs() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for path in [r"SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs", r"SOFTWARE\Ubisoft\Launcher\Installs"] {
        let Ok(list) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(path) else { continue };
        for id in list.enum_keys().flatten() {
            let Ok(dir) = list.open_subkey(&id).and_then(|k| k.get_value::<String, _>("InstallDir")) else { continue };
            if !dir.trim().is_empty() && !out.iter().any(|(i, _): &(String, String)| *i == id) {
                out.push((id, dir));
            }
        }
    }
    out
}

/// The program that opens a link handler's links (`uplay://…`).
fn handler(scheme: &str) -> Option<PathBuf> {
    let cmd: String = RegKey::predef(HKEY_CLASSES_ROOT).open_subkey(format!(r"{scheme}\shell\open\command")).ok()?.get_value("").ok()?;
    command_exe(&cmd)
}

fn value(hive: winreg::HKEY, path: &str, name: &str) -> Option<String> {
    RegKey::predef(hive).open_subkey(path).ok()?.get_value::<String, _>(name).ok().filter(|v| !v.trim().is_empty())
}

/// A platform's program as its registry keys and link handler name it.
pub fn client(platform: &str) -> Option<PathBuf> {
    let in_dir = |dir: Option<String>, exe: &str| dir.map(|d| Path::new(d.trim().trim_matches('"')).join(exe)).filter(|p| p.is_file());
    match platform {
        "epic" => handler("com.epicgames.launcher"),
        "gog" => in_dir(value(HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\GOG.com\GalaxyClient\paths", "client"), "GalaxyClient.exe")
            .or_else(|| in_dir(value(HKEY_LOCAL_MACHINE, r"SOFTWARE\GOG.com\GalaxyClient\paths", "client"), "GalaxyClient.exe"))
            .or_else(|| handler("goggalaxy")),
        "ea" => value(HKEY_LOCAL_MACHINE, r"SOFTWARE\Electronic Arts\EA Desktop", "DesktopAppPath")
            .map(PathBuf::from)
            .filter(|p| p.is_file())
            .or_else(|| in_dir(value(HKEY_LOCAL_MACHINE, r"SOFTWARE\Electronic Arts\EA Desktop", "InstallLocation"), "EADesktop.exe")),
        "ubisoft" => in_dir(value(HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Ubisoft\Launcher", "InstallDir"), "UbisoftConnect.exe")
            .or_else(|| in_dir(value(HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Ubisoft\Launcher", "InstallDir"), "upc.exe"))
            .or_else(|| handler("uplay")),
        "rockstar" => in_dir(value(HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Rockstar Games\Launcher", "InstallFolder"), "Launcher.exe"),
        "amazon" => handler("amazon-games"),
        "battlenet" => handler("battlenet").filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().starts_with("battle.net"))),
        _ => None,
    }
}
