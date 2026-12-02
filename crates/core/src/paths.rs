//! Where Ludonimbus keeps its own files.
//!
//! Everything lives under `%APPDATA%\Ludonimbus` unless the `LUDONIMBUS_HOME`
//! environment variable points somewhere else (used by tests).

use std::path::PathBuf;

pub fn data_dir() -> PathBuf {
    if let Ok(p) = std::env::var("LUDONIMBUS_HOME") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("Ludonimbus")
}

/// Running inside the Flatpak sandbox (it has `/.flatpak-info`).
pub fn in_flatpak() -> bool {
    static IN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *IN.get_or_init(|| std::path::Path::new("/.flatpak-info").is_file())
}

/// Inside the Flatpak sandbox the XDG folders are the app's own, in
/// `~/.var/app/<id>`. They are put back to the user's (the sandbox may read
/// the home folder): Ludonimbus then keeps its data in `~/.config/Ludonimbus`,
/// where the launch wrapper and the Decky plugin, which run outside the
/// sandbox, find it, and other programs' folders (emulators, Steam) are
/// found where they are. Called first thing by each program, before any
/// thread starts. Nothing happens outside the sandbox.
pub fn use_host_folders() {
    if !in_flatpak() {
        return;
    }
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return };
    for (var, host, default) in [("XDG_CONFIG_HOME", "HOST_XDG_CONFIG_HOME", ".config"), ("XDG_DATA_HOME", "HOST_XDG_DATA_HOME", ".local/share")] {
        let value = std::env::var_os(host).filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(|| home.join(default));
        std::env::set_var(var, value);
    }
}

fn ensure(p: PathBuf) -> PathBuf {
    let _ = std::fs::create_dir_all(&p);
    p
}

pub fn config_file() -> PathBuf {
    data_dir().join("config.json")
}
pub fn state_file() -> PathBuf {
    data_dir().join("state.json")
}
pub fn staging_dir() -> PathBuf {
    ensure(data_dir().join("staging"))
}
pub fn pending_dir() -> PathBuf {
    ensure(data_dir().join("pending"))
}
pub fn local_backups_dir() -> PathBuf {
    ensure(data_dir().join("local-backups"))
}
pub fn running_dir() -> PathBuf {
    ensure(data_dir().join("running"))
}
/// Games whose sync after playing is still owed: the launch wrapper stopped
/// waiting for it (docs/archive/plan-v2.md, section 5.5).
pub fn owed_dir() -> PathBuf {
    ensure(data_dir().join("owed"))
}
/// Locks that keep two processes from syncing one game at once.
pub fn locks_dir() -> PathBuf {
    ensure(data_dir().join("locks"))
}
pub fn logs_dir() -> PathBuf {
    ensure(data_dir().join("logs"))
}
pub fn steam_backups_dir() -> PathBuf {
    ensure(data_dir().join("steam-backups"))
}
pub fn ludusavi_config_dir() -> PathBuf {
    ensure(data_dir().join("ludusavi"))
}
/// Save files read out of an Xbox app game's containers, while a sync reads
/// them (see `snapshot::scan`).
pub fn decoded_dir() -> PathBuf {
    ensure(data_dir().join("decoded"))
}

/// The user's Saved Games folder (Windows), wherever it was moved: games
/// keep saves there, and Steam Cloud syncs it (see [`crate::autocloud`]).
pub fn saved_games_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_SavedGames)
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// A folder of the user's that Windows knows by its id (`FOLDERID_…`),
/// where it is now (the user may have moved it, to OneDrive or another
/// drive).
#[cfg(windows)]
pub(crate) fn known_folder(id: &windows_sys::core::GUID) -> Option<PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::SHGetKnownFolderPath;
    let mut raw: windows_sys::core::PWSTR = std::ptr::null_mut();
    // SAFETY: the shell allocates the string for the out pointer; it is
    // freed below.
    let hr = unsafe { SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut raw) };
    let path = if hr >= 0 && !raw.is_null() {
        let mut len = 0;
        // SAFETY: a NUL-terminated wide string from the shell.
        unsafe {
            while *raw.add(len) != 0 {
                len += 1;
            }
            Some(PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(raw, len))))
        }
    } else {
        None
    };
    // SAFETY: freed once, whether the call succeeded or not (null is fine).
    unsafe { CoTaskMemFree(raw as *const _) };
    path
}

/// Where Linux and SteamOS mount drives besides the system one: SD cards
/// and USB drives under `/run/media/<user>/<label>` (older SteamOS mounts
/// the SD card as `/run/media/mmcblk0p1`), fixed drives under `/var/mnt`
/// (Bazzite and other image-based systems) and `/mnt`.
pub const DRIVE_BASES: [&str; 3] = ["/run/media", "/var/mnt", "/mnt"];

/// Drive roots one scan looks at, at most.
const MAX_DRIVES: usize = 32;

/// The roots of the other drives mounted here: a Steam Deck's SD card,
/// USB drives, other disks (Linux; none elsewhere, where the drive letters
/// are looked at instead). Scanning for Steam libraries, emulators and game
/// folders, and the save finder, look on them too.
pub fn extra_drives() -> Vec<PathBuf> {
    if !cfg!(target_os = "linux") {
        return Vec::new();
    }
    let user =
        std::env::var("USER").ok().filter(|u| !u.is_empty()).or_else(|| dirs::home_dir().and_then(|h| h.file_name().map(|n| n.to_string_lossy().into_owned())));
    let bases: Vec<PathBuf> = DRIVE_BASES.iter().map(PathBuf::from).collect();
    drives_under(&bases, user.as_deref())
}

/// [`extra_drives`] under `bases`. A base named `media` holds drives
/// directly (`mmcblk0p1`) or a user's folder of drives (`deck/<label>`): the
/// user's folder is looked into, and every other folder there is a drive.
/// The other bases hold drives directly. A drive reached twice (`/mnt` is
/// `/var/mnt` on some systems) counts once; at most [`MAX_DRIVES`].
pub fn drives_under(bases: &[PathBuf], user: Option<&str>) -> Vec<PathBuf> {
    fn subdirs(dir: &std::path::Path) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()).unwrap_or_default();
        v.sort();
        v
    }
    let mut out: Vec<PathBuf> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut add = |p: PathBuf, out: &mut Vec<PathBuf>| {
        let real = std::fs::canonicalize(&p).unwrap_or_else(|_| p.clone());
        if out.len() < MAX_DRIVES && seen.insert(real) {
            out.push(p);
        }
    };
    for base in bases {
        let media = base.file_name().is_some_and(|n| n == "media");
        for d in subdirs(base) {
            let users_folder = media && user.is_some_and(|u| d.file_name().is_some_and(|n| n == u));
            if users_folder {
                for drive in subdirs(&d) {
                    add(drive, &mut out);
                }
            } else {
                add(d, &mut out);
            }
        }
    }
    out
}

/// Directory of the running executable (where sidecars live).
pub fn exe_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_else(|| PathBuf::from("."))
}

/// File name of the Steam launch wrapper on this system.
pub const RUNNER_NAME: &str = if cfg!(windows) { "ludonimbus-run.exe" } else { "ludonimbus-run" };

/// What an AppImage's runtime sets for the app's own GTK and libraries:
/// other programs started from it would load those and break.
const APPIMAGE_VARS: &[&str] = &[
    "LD_LIBRARY_PATH",
    "GTK_DATA_PREFIX",
    "GTK_EXE_PREFIX",
    "GTK_PATH",
    "GTK_THEME",
    "GTK_IM_MODULE_DIR",
    "GTK_IM_MODULE_FILE",
    "GDK_BACKEND",
    "GDK_PIXBUF_MODULEDIR",
    "GDK_PIXBUF_MODULE_FILE",
    "GIO_MODULE_DIR",
    "GIO_EXTRA_MODULES",
    "GSETTINGS_SCHEMA_DIR",
    "PYTHONHOME",
    "PYTHONPATH",
    "QT_PLUGIN_PATH",
];

/// A program of the system, started from Ludonimbus: inside an AppImage
/// without [`APPIMAGE_VARS`] and the AppImage's own folders in
/// `XDG_DATA_DIRS`.
pub fn host_command(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    let mut cmd = std::process::Command::new(program);
    if let Some(appdir) = std::env::var_os("APPDIR") {
        for name in APPIMAGE_VARS {
            cmd.env_remove(name);
        }
        if let Some(dirs) = std::env::var_os("XDG_DATA_DIRS") {
            let keep: Vec<PathBuf> = std::env::split_paths(&dirs).filter(|d| !d.starts_with(&appdir)).collect();
            if let Ok(v) = std::env::join_paths(keep) {
                cmd.env("XDG_DATA_DIRS", v);
            }
        }
    }
    cmd
}

/// The Flatpak's app id.
pub const FLATPAK_ID: &str = "io.github.shupian0510.ludonimbus";

/// How to start Ludonimbus again from outside, as a Steam shortcut does: the
/// program and the arguments before Ludonimbus's own. Inside an AppImage the
/// running program is in a temporary mount that is gone once it exits, so it
/// is the AppImage file itself (`APPIMAGE`); inside the Flatpak,
/// `flatpak run <id>`; else this program.
pub fn self_command() -> std::io::Result<(PathBuf, Vec<String>)> {
    self_command_from(|k| std::env::var(k).ok(), in_flatpak(), std::env::current_exe)
}

fn self_command_from(
    var: impl Fn(&str) -> Option<String>,
    flatpak: bool,
    exe: impl FnOnce() -> std::io::Result<PathBuf>,
) -> std::io::Result<(PathBuf, Vec<String>)> {
    if let Some(image) = var("APPIMAGE").filter(|p| !p.trim().is_empty()) {
        return Ok((PathBuf::from(image), Vec::new()));
    }
    if flatpak {
        return Ok((PathBuf::from("/usr/bin/flatpak"), vec!["run".into(), FLATPAK_ID.into()]));
    }
    Ok((exe()?, Vec::new()))
}

/// The Steam launch wrapper: next to the current executable on Windows; on
/// Linux and macOS the copy in `<data>/bin` (see [`install_runner`]), made
/// now when it isn't there yet: the one in an AppImage is in its temporary
/// mount, which Steam's launch options must never point at.
pub fn runner_exe() -> PathBuf {
    if let Ok(p) = std::env::var("LUDONIMBUS_RUNNER") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    #[cfg(unix)]
    {
        let copy = data_dir().join("bin").join(RUNNER_NAME);
        if copy.is_file() || (has_runner(&exe_dir()) && install_runner().is_ok() && copy.is_file()) {
            return copy;
        }
    }
    exe_dir().join(RUNNER_NAME)
}

/// The wrapper is in `dir` (an empty file is a development build's stand-in).
#[cfg(unix)]
fn has_runner(dir: &std::path::Path) -> bool {
    std::fs::metadata(dir.join(RUNNER_NAME)).is_ok_and(|m| m.is_file() && m.len() > 0)
}

/// Linux / macOS: keep the wrapper (and a note where the app is) in
/// `<data>/bin`, outside the AppImage, which is only mounted while it runs
/// and may be moved: Steam's launch options must keep pointing at it. And
/// Ludusavi beside it: the wrapper syncs the games whose saves Ludusavi
/// finds. Called by the app and the background service when they start.
#[cfg(unix)]
pub fn install_runner() -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let bin = data_dir().join("bin");
    std::fs::create_dir_all(&bin)?;
    let app = std::env::var_os("APPIMAGE").map(PathBuf::from).or_else(|| std::env::current_exe().ok());
    if let Some(app) = app {
        std::fs::write(bin.join("app-path"), app.to_string_lossy().as_bytes())?;
    }
    let same = |a: &std::path::Path, b: &std::path::Path| match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(x), Ok(y)) => x.len() == y.len() && x.modified().ok() <= y.modified().ok(),
        _ => false,
    };
    let keep = |name: &str| -> std::io::Result<()> {
        let (src, dest) = (exe_dir().join(name), bin.join(name));
        // An empty file is a development build's stand-in.
        if std::fs::metadata(&src).is_ok_and(|m| m.is_file() && m.len() > 0) && !same(&src, &dest) {
            // A name of its own: the app and the background service may start together.
            let tmp = bin.join(format!("{name}.{}.new", std::process::id()));
            std::fs::copy(&src, &tmp)?;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))?;
            std::fs::rename(&tmp, &dest)?;
        }
        Ok(())
    };
    keep(RUNNER_NAME)?;
    keep(crate::ludusavi::PROGRAM)
}

/// For tests of this crate that set environment variables (`LUDONIMBUS_HOME`
/// and the like). The tests of a crate run on threads of one process, and
/// they all share its environment: holding this, a test has it to itself,
/// and once it is dropped the variables it set are back as they were.
#[cfg(test)]
pub(crate) struct TestEnv {
    old: Vec<(&'static str, Option<std::ffi::OsString>)>,
    _lock: std::sync::MutexGuard<'static, ()>,
}

#[cfg(test)]
impl TestEnv {
    pub(crate) fn new() -> TestEnv {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        TestEnv { old: Vec::new(), _lock: LOCK.lock().unwrap_or_else(|e| e.into_inner()) }
    }

    pub(crate) fn set(&mut self, name: &'static str, value: impl AsRef<std::ffi::OsStr>) {
        if !self.old.iter().any(|(n, _)| *n == name) {
            self.old.push((name, std::env::var_os(name)));
        }
        std::env::set_var(name, value);
    }
}

#[cfg(test)]
impl Drop for TestEnv {
    fn drop(&mut self) {
        for (name, value) in self.old.drain(..).rev() {
            match value {
                Some(v) => std::env::set_var(name, v),
                None => std::env::remove_var(name),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drives_of_linux_and_steamos() {
        let tmp = tempfile::tempdir().unwrap();
        let (media, var_mnt, mnt) = (tmp.path().join("run").join("media"), tmp.path().join("var").join("mnt"), tmp.path().join("mnt"));
        let made = [media.join("mmcblk0p1"), media.join("deck").join("SDCARD"), media.join("deck").join("USB"), var_mnt.join("games"), mnt.join("data")];
        for d in &made {
            std::fs::create_dir_all(d).unwrap();
        }
        // A file is no drive.
        std::fs::write(mnt.join("notes.txt"), b"x").unwrap();
        let bases = [media.clone(), var_mnt, mnt.clone(), tmp.path().join("missing")];
        // The user's folder under /run/media holds drives; other folders there are drives.
        assert_eq!(drives_under(&bases, Some("deck")), vec![made[1].clone(), made[2].clone(), made[0].clone(), made[3].clone(), made[4].clone()]);
        assert_eq!(drives_under(&bases, Some("someone")), vec![media.join("deck"), made[0].clone(), made[3].clone(), made[4].clone()]);
        // A drive reached twice counts once (`/mnt` is `/var/mnt` on some systems).
        assert_eq!(drives_under(&[mnt.clone(), mnt], None), vec![made[4].clone()]);
        if !cfg!(target_os = "linux") {
            assert!(extra_drives().is_empty());
        }
    }
}

#[cfg(test)]
mod self_tests {
    use super::*;

    #[test]
    fn ludonimbus_starts_again_from_its_appimage_or_flatpak() {
        let env = |pairs: &'static [(&'static str, &'static str)]| move |k: &str| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string());
        let here = || Ok(PathBuf::from("/tmp/.mount_LudoXyz/usr/bin/ludonimbus-app"));
        let (exe, args) = self_command_from(env(&[("APPIMAGE", "/home/deck/Applications/Ludonimbus.AppImage")]), false, here).unwrap();
        assert_eq!((exe, args.len()), (PathBuf::from("/home/deck/Applications/Ludonimbus.AppImage"), 0), "the AppImage, not its mount");
        let (exe, args) = self_command_from(env(&[]), true, here).unwrap();
        assert_eq!((exe, args), (PathBuf::from("/usr/bin/flatpak"), vec!["run".to_string(), FLATPAK_ID.to_string()]));
        let (exe, _) = self_command_from(env(&[]), false, || Ok(PathBuf::from("C:/Program Files/Ludonimbus/ludonimbus-app.exe"))).unwrap();
        assert_eq!(exe, PathBuf::from("C:/Program Files/Ludonimbus/ludonimbus-app.exe"));
    }
}
