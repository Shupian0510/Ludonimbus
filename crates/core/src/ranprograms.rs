//! Programs Windows remembers this user running. Emulators and
//! recompilations are mostly unpacked somewhere (the desktop, Downloads, a
//! games folder) and installed nowhere, so nothing else says where they are.
//!
//! Three lists of Windows' own, in the user's part of the registry: the names
//! the shell shows for programs (`MuiCache`), the programs the compatibility
//! assistant saw, and the ones Game Bar takes for games. Only their paths are
//! read, and only the ones a built-in rule knows are kept; nothing leaves the
//! device.

use crate::{adapters, discover, util};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The programs among them that a built-in rule knows and that are still
/// there, the newest first (of several copies of an emulator, the one
/// unpacked last).
pub fn known() -> Vec<PathBuf> {
    pick(remembered())
}

/// Those of `paths` a rule knows, still there, each once, the newest first.
fn pick(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut out: Vec<(SystemTime, PathBuf)> = paths
        .into_iter()
        .filter(|p| seen.insert(util::norm_path(&p.to_string_lossy())))
        .filter(|p| !discover::is_junk_exe(p) && !discover::is_own_program(p) && !in_bin(p) && p.is_file() && adapters::detect(p).is_some())
        .map(|p| (std::fs::metadata(&p).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH), p))
        .collect();
    out.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    out.into_iter().map(|(_, p)| p).collect()
}

/// Deleted, and still in the recycle bin.
fn in_bin(p: &Path) -> bool {
    p.components().any(|c| c.as_os_str().eq_ignore_ascii_case("$Recycle.Bin"))
}

/// A full path to a program, from a name in one of the lists.
#[cfg(any(windows, test))]
fn program(name: &str) -> Option<PathBuf> {
    let p = PathBuf::from(name.trim().trim_matches('"'));
    (p.is_absolute() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe"))).then_some(p)
}

/// The program a value of `MuiCache` is about: `<path>.FriendlyAppName`,
/// `<path>.ApplicationCompany`.
#[cfg(any(windows, test))]
fn of_mui(name: &str) -> Option<PathBuf> {
    program(name.strip_suffix(".FriendlyAppName").or_else(|| name.strip_suffix(".ApplicationCompany")).unwrap_or(name))
}

#[cfg(windows)]
fn remembered() -> Vec<PathBuf> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let user = RegKey::predef(HKEY_CURRENT_USER);
    let names = |path: &str| -> Vec<String> { user.open_subkey(path).map(|k| k.enum_values().flatten().map(|(n, _)| n).collect()).unwrap_or_default() };
    let mut out: Vec<PathBuf> = names(r"Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache").iter().filter_map(|n| of_mui(n)).collect();
    out.extend(names(r"Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Compatibility Assistant\Store").iter().filter_map(|n| program(n)));
    if let Ok(games) = user.open_subkey(r"System\GameConfigStore\Children") {
        for id in games.enum_keys().flatten() {
            let exe = games.open_subkey(&id).and_then(|k| k.get_value::<String, _>("MatchedExeFullPath"));
            out.extend(exe.ok().and_then(|e| program(&e)));
        }
    }
    out
}

#[cfg(not(windows))]
fn remembered() -> Vec<PathBuf> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_in_the_lists() {
        let exe = util::test_path(r"C:\Emu\eden\eden.exe").to_string_lossy().into_owned();
        assert_eq!(of_mui(&format!("{exe}.FriendlyAppName")), Some(PathBuf::from(&exe)));
        assert_eq!(of_mui(&format!("{exe}.ApplicationCompany")), Some(PathBuf::from(&exe)));
        assert_eq!(of_mui("LangID"), None);
        assert_eq!(program(&format!("\"{exe}\"")), Some(PathBuf::from(&exe)));
        // A list entry that isn't a path of its own, and one that isn't a program.
        assert_eq!(program(r"SIGN.MEDIA=1\setup.exe"), None);
        assert_eq!(program(&util::test_path(r"C:\Emu\readme.txt").to_string_lossy()), None);
    }

    #[test]
    fn only_what_a_rule_knows_and_what_is_still_there() {
        let tmp = tempfile::tempdir().unwrap();
        let file = |p: &str, age: u64| {
            let f = tmp.path().join(p);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(&f, b"x").unwrap();
            std::fs::File::options().write(true).open(&f).unwrap().set_modified(SystemTime::now() - std::time::Duration::from_secs(age)).unwrap();
            f
        };
        let old = file("old/Ryujinx.exe", 500);
        let new = file("new/Ryujinx.exe", 5);
        let longshot = file("Programs/LongshotLauncher/LongshotLauncher.exe", 50);
        let other = file("Games/Something/something.exe", 1);
        let binned = file("$Recycle.Bin/S-1/Ryujinx.exe", 1);
        let gone = tmp.path().join("gone").join("eden.exe");
        let found = pick(vec![old.clone(), other, longshot.clone(), gone, binned, new.clone(), old.clone()]);
        assert_eq!(found, [new, longshot, old]);
    }
}
