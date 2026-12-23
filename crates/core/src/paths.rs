//! Where Ludonimbus keeps its own files.
//!
//! Everything lives under `%APPDATA%\Ludonimbus` unless the `LUDONIMBUS_HOME`
//! environment variable points somewhere else (used by tests). A test never
//! gets the real folder, whatever the variable says ([`is_test_program`]). One
//! that has several devices at work at once gives each a thread and a folder
//! ([`with_data_dir`]).

use std::cell::RefCell;
use std::path::{Path, PathBuf};

thread_local! {
    /// The data folder of this thread ([`with_data_dir`]).
    static OWN_DIR: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

/// Runs `f` with `dir` as the data folder of this thread. For tests: the
/// environment variable is the whole process's, so with it one device is at
/// work at a time. A thread started in `f` doesn't have the folder. Only a
/// debug build asks for it.
#[doc(hidden)]
pub fn with_data_dir<T>(dir: &Path, f: impl FnOnce() -> T) -> T {
    /// The folder from before, back when `f` is done or unwinds.
    struct Before(Option<PathBuf>);
    impl Drop for Before {
        fn drop(&mut self) {
            let _ = OWN_DIR.try_with(|d| *d.borrow_mut() = self.0.take());
        }
    }
    let _before = Before(OWN_DIR.with(|d| d.borrow_mut().replace(dir.to_path_buf())));
    f()
}

/// The folder [`with_data_dir`] gave this thread.
pub(crate) fn own_data_dir() -> Option<PathBuf> {
    match cfg!(debug_assertions) {
        true => OWN_DIR.try_with(|d| d.borrow().clone()).ok().flatten(),
        false => None,
    }
}

pub fn data_dir() -> PathBuf {
    if let Some(dir) = own_data_dir() {
        return dir;
    }
    if let Ok(p) = std::env::var("LUDONIMBUS_HOME") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    if is_test_program() {
        return std::env::temp_dir().join(format!("ludonimbus-test-{}", std::process::id()));
    }
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("Ludonimbus")
}

/// Whether this process is a test of this repository (an example, a copy of
/// either) and not one of Ludonimbus's programs. Such a process never works
/// on the user's data ([`data_dir`]) nor on their sign-ins
/// ([`crate::credstore`]).
///
/// Tests set `LUDONIMBUS_HOME`, and that isn't enough: the variable is the
/// whole process's, and a thread can outlive the test that set it. On
/// 2026-12-02 a run of the unit tests read the settings from a test's
/// folder, which had none, and wrote them after the variable was gone: an
/// empty `config.json` over the developer's real one, sign-in and library
/// gone. So without the variable a test gets a folder of its own.
///
/// Only a debug build (and this crate's own tests) asks. The programs users
/// get always answer no.
pub fn is_test_program() -> bool {
    static IS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *IS.get_or_init(|| cfg!(test) || (cfg!(debug_assertions) && std::env::current_exe().is_ok_and(|e| !is_program_of_ours(&e))))
}

/// One of the programs this repository builds, by its name. A test's is
/// `sync_v2-<hash>`, or `ludonimbus-<hash>` for a program's own tests.
fn is_program_of_ours(exe: &Path) -> bool {
    const NAMES: [&str; 4] = ["ludonimbus", "ludonimbus-app", "ludonimbus-run", "ludonimbus-agent"];
    exe.file_stem().and_then(|s| s.to_str()).is_some_and(|s| NAMES.iter().any(|n| n.eq_ignore_ascii_case(s)))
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
/// The other bases hold drives directly; DroidDeck (Android) keeps its extra
/// Steam libraries and store folders one level deeper, and mounts its card
/// under an old name too. A drive reached twice (`/mnt` is `/var/mnt` on
/// some systems) counts once; at most [`MAX_DRIVES`].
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
        let here = subdirs(base);
        let named = |d: &std::path::Path, name: &str| d.file_name().is_some_and(|n| n == name);
        for d in &here {
            let d = d.clone();
            if named(&d, "bannerlator-sd") && here.iter().any(|o| named(o, "droiddeck-sd")) {
                continue;
            }
            let users_folder = media && user.is_some_and(|u| named(&d, u));
            if users_folder || named(&d, "droiddeck-lib") || named(&d, "droiddeck-stores") {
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

/// The app's resources (Ludonimbus's own Steam images, licenses…), for the
/// background service, which has no Tauri to ask: beside the program on
/// Windows, in `../lib/Ludonimbus` in an AppImage. `None` without any.
pub fn resource_dir() -> Option<PathBuf> {
    let bin = exe_dir();
    let dir = if cfg!(target_os = "linux") { bin.parent()?.join("lib").join("Ludonimbus") } else { bin };
    dir.is_dir().then_some(dir)
}

/// File name of the Steam launch wrapper on this system.
pub const RUNNER_NAME: &str = if cfg!(windows) { "ludonimbus-run.exe" } else { "ludonimbus-run" };

/// The script that opens Ludonimbus from a place that stays the same, kept
/// beside the launch wrapper on Linux ([`install_runner`]).
pub const OPENER_NAME: &str = "ludonimbus-open";

/// [`OPENER_NAME`]. The app noted where it is (`app-path`); DroidDeck's
/// import of it is gone once another version is imported in its place, and
/// the newest is opened then, DroidDeck's way (its environment for graphics
/// and, for an x86 build, FEX). The background service of a native build
/// needs none of that.
#[cfg(unix)]
const OPENER: &str = r#"#!/bin/sh
# Opens Ludonimbus, wherever it is now. Ludonimbus writes this file itself
# when it starts: changes to it are lost.
bin=$(dirname "$(readlink -f "$0")")
apps=${LUDONIMBUS_DROIDDECK_APPS:-/opt/appimages/user}
run=${LUDONIMBUS_DROIDDECK_RUN:-/usr/local/bin/droiddeck-appimage-run}
app=$(cat "$bin/app-path" 2>/dev/null)
if [ ! -x "$app" ]; then
  app=$(ls -td "$apps"/ludonimbus*/app/AppRun 2>/dev/null | head -n 1)
fi
if [ ! -x "$app" ]; then
  echo "Ludonimbus isn't where it was: open it once" >&2
  exit 127
fi
case "$app" in
  "$apps"/*/app/AppRun)
    dir=${app%/app/AppRun}
    if [ -x "$run" ] && ! { [ "$1" = --agent ] && [ "$(cat "$dir/arch" 2>/dev/null)" = arm64 ]; }; then
      exec "$run" "$dir" "$@"
    fi
    ;;
esac
exec "$app" "$@"
"#;

/// Where an update notes the version it replaces, for the new one: its first
/// start says that it was updated, and takes the Decky plugin along.
pub fn updating_note() -> PathBuf {
    data_dir().join("updating")
}

/// What an AppImage's runtime sets for the app's own GTK and libraries, and
/// about itself: other programs started from it would load those and break.
const APPIMAGE_VARS: &[&str] = &[
    "APPDIR",
    "APPIMAGE",
    "ARGV0",
    "OWD",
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
    "GI_TYPELIB_PATH",
    "GIO_MODULE_DIR",
    "GIO_EXTRA_MODULES",
    "GSETTINGS_SCHEMA_DIR",
    "GST_PLUGIN_SYSTEM_PATH",
    "GST_PLUGIN_SYSTEM_PATH_1_0",
    "PERLLIB",
    "PYTHONDONTWRITEBYTECODE",
    "PYTHONHOME",
    "PYTHONPATH",
    "QT_PLUGIN_PATH",
];

/// A program of the system, started from Ludonimbus: inside an AppImage
/// without [`APPIMAGE_VARS`], and with `PATH` and `XDG_DATA_DIRS` as they
/// were outside it.
pub fn host_command(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    let mut cmd = std::process::Command::new(program);
    if let Some(appdir) = std::env::var_os("APPDIR").filter(|d| !d.is_empty()) {
        for name in APPIMAGE_VARS {
            cmd.env_remove(name);
        }
        type Outside = fn(&std::ffi::OsStr, &Path) -> Option<std::ffi::OsString>;
        for (name, outside) in [("PATH", outside_path as Outside), ("XDG_DATA_DIRS", outside_data_dirs)] {
            let Some(inside) = std::env::var_os(name) else { continue };
            match outside(&inside, Path::new(&appdir)) {
                Some(v) => cmd.env(name, v),
                None => cmd.env_remove(name),
            };
        }
    }
    cmd
}

/// Have `cmd` start in the folder `dir`. `current_dir` alone isn't enough in
/// DroidDeck: without proot it translates the paths of its Linux in the calls
/// a program makes to the C library. `Command` leaves starting the program
/// and going to its folder to that library in one call (`posix_spawn`), where
/// nothing translates the folder, and it says "No such file or directory".
#[allow(clippy::disallowed_methods)]
pub fn start_in<'a>(cmd: &'a mut std::process::Command, dir: &Path) -> &'a mut std::process::Command {
    cmd.current_dir(dir);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: it does nothing. With something to do before the program
        // starts, `Command` forks, and goes to the folder in a call of its own.
        unsafe { cmd.pre_exec(|| Ok(())) };
    }
    cmd
}

/// `PATH` without the AppImage's own folders; `None` when nothing is left.
fn outside_path(dirs: &std::ffi::OsStr, appdir: &Path) -> Option<std::ffi::OsString> {
    let keep = std::env::split_paths(dirs).filter(|d| !d.as_os_str().is_empty() && !d.starts_with(appdir));
    std::env::join_paths(keep).ok().filter(|v| !v.is_empty())
}

/// `XDG_DATA_DIRS` without the AppImage's own folders and the `/usr/share`
/// its GTK start script puts after them, before what was there: with that one
/// in front, SteamOS's "Install Firefox" in `/usr/share` went before the
/// Firefox that is installed as a Flatpak. `None` when there was nothing (the
/// system's default).
fn outside_data_dirs(dirs: &std::ffi::OsStr, appdir: &Path) -> Option<std::ffi::OsString> {
    let all: Vec<PathBuf> = std::env::split_paths(dirs).collect();
    let mut rest = match all.iter().rposition(|d| d.starts_with(appdir)) {
        Some(last) => &all[last + 1..],
        None => return Some(dirs.to_os_string()),
    };
    if rest.first().is_some_and(|d| d == Path::new("/usr/share")) {
        rest = &rest[1..];
    }
    std::env::join_paths(rest.iter().filter(|d| !d.as_os_str().is_empty())).ok().filter(|v| !v.is_empty())
}

/// The Flatpak's app id.
pub const FLATPAK_ID: &str = "io.github.shupian0510.ludonimbus";

/// How to start Ludonimbus again from outside, as a Steam shortcut does: the
/// program and the arguments before Ludonimbus's own. Inside an AppImage the
/// running program is in a temporary mount that is gone once it exits, so it
/// is the AppImage file itself (`APPIMAGE`); unpacked, as DroidDeck keeps
/// it, the opener ([`install_runner`]), which finds where that is now;
/// inside the Flatpak, `flatpak run <id>`; else this program.
pub fn self_command() -> std::io::Result<(PathBuf, Vec<String>)> {
    let opener = data_dir().join("bin").join(OPENER_NAME);
    self_command_from(|k| std::env::var(k).ok(), in_flatpak(), std::env::current_exe, Some(opener).filter(|p| p.is_file()))
}

/// The AppRun of the folder an AppImage was unpacked into, which the
/// program `exe` runs from (DroidDeck unpacks the ones it imports, each
/// into a folder of its own). WebKit finds its own processes only when it is
/// started that way, never from the program itself.
pub(crate) fn unpacked(exe: &std::path::Path) -> Option<PathBuf> {
    let bin = exe.parent().filter(|d| d.ends_with("usr/bin"))?;
    Some(bin.parent()?.parent()?.join("AppRun")).filter(|p| p.is_file())
}

fn self_command_from(
    var: impl Fn(&str) -> Option<String>,
    flatpak: bool,
    exe: impl FnOnce() -> std::io::Result<PathBuf>,
    opener: Option<PathBuf>,
) -> std::io::Result<(PathBuf, Vec<String>)> {
    if let Some(image) = var("APPIMAGE").filter(|p| !p.trim().is_empty()) {
        return Ok((PathBuf::from(image), Vec::new()));
    }
    if flatpak {
        return Ok((PathBuf::from("/usr/bin/flatpak"), vec!["run".into(), FLATPAK_ID.into()]));
    }
    let exe = exe()?;
    Ok((unpacked(&exe).map(|run| opener.unwrap_or(run)).unwrap_or(exe), Vec::new()))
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

/// Linux / macOS: keep the wrapper, the opener (and a note where the app is) in
/// `<data>/bin`, outside the AppImage, which is only mounted while it runs
/// and may be moved: Steam's launch options must keep pointing at it. And
/// Ludusavi beside it: the wrapper syncs the games whose saves Ludusavi
/// finds. Called by the app and the background service when they start.
#[cfg(unix)]
pub fn install_runner() -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let bin = data_dir().join("bin");
    std::fs::create_dir_all(&bin)?;
    let here = || std::env::current_exe().ok().map(|exe| unpacked(&exe).unwrap_or(exe));
    let app = std::env::var_os("APPIMAGE").map(PathBuf::from).or_else(here);
    if let Some(app) = app {
        std::fs::write(bin.join("app-path"), app.to_string_lossy().as_bytes())?;
    }
    // Not from the Flatpak: where it is means nothing outside its sandbox.
    let opener = bin.join(OPENER_NAME);
    if !in_flatpak() && std::fs::read(&opener).ok().as_deref() != Some(OPENER.as_bytes()) {
        let tmp = bin.join(format!("{OPENER_NAME}.{}.new", std::process::id()));
        std::fs::write(&tmp, OPENER)?;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))?;
        std::fs::rename(&tmp, &opener)?;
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
        self.remember(name);
        std::env::set_var(name, value);
    }

    pub(crate) fn unset(&mut self, name: &'static str) {
        self.remember(name);
        std::env::remove_var(name);
    }

    fn remember(&mut self, name: &'static str) {
        if !self.old.iter().any(|(n, _)| *n == name) {
            self.old.push((name, std::env::var_os(name)));
        }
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

    /// Whatever a test forgets to set, it never works on the user's data.
    #[test]
    fn a_test_never_gets_the_real_data_folder() {
        let mut env = TestEnv::new();
        env.unset("LUDONIMBUS_HOME");
        assert!(is_test_program());
        assert!(data_dir().starts_with(std::env::temp_dir()), "{}", data_dir().display());
        assert_ne!(data_dir(), dirs::config_dir().unwrap().join("Ludonimbus"));
    }

    #[cfg(unix)]
    #[test]
    fn a_program_starts_in_the_folder_it_is_told() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path().canonicalize().unwrap();
        let out = start_in(&mut host_command("pwd"), &dir).output().unwrap();
        assert_eq!(String::from_utf8(out.stdout).unwrap().trim_end(), dir.to_str().unwrap());
        let nowhere = start_in(&mut host_command("pwd"), &dir.join("nowhere")).output();
        assert_eq!(nowhere.unwrap_err().kind(), std::io::ErrorKind::NotFound);
    }

    #[test]
    fn programs_are_told_from_their_tests() {
        for own in ["ludonimbus-app.exe", "ludonimbus-run", "Ludonimbus-Agent.exe", "ludonimbus"] {
            assert!(is_program_of_ours(&Path::new("target").join("debug").join(own)), "{own}");
        }
        for other in ["ludonimbus_core-0123456789abcdef.exe", "ludonimbus-0123456789abcdef", "sync_v2-0123456789abcdef.exe", "dev_lib.exe", "scan_probe"] {
            assert!(!is_program_of_ours(Path::new(other)), "{other}");
        }
    }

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
        assert_eq!(drives_under(&[mnt.clone(), mnt.clone()], None), vec![made[4].clone()]);
        // DroidDeck's mounts: its card once, its libraries and store folders each.
        for d in ["droiddeck-sd", "bannerlator-sd", "droiddeck-lib/1", "droiddeck-lib/2", "droiddeck-stores/ABCD-1234"] {
            std::fs::create_dir_all(mnt.join(d)).unwrap();
        }
        let expected = ["data", "droiddeck-lib/1", "droiddeck-lib/2", "droiddeck-sd", "droiddeck-stores/ABCD-1234"].map(|d| mnt.join(d));
        assert_eq!(drives_under(&[mnt], None), expected);
        if !cfg!(target_os = "linux") {
            assert!(extra_drives().is_empty());
        }
    }
}

#[cfg(test)]
mod self_tests {
    use super::*;

    /// As seen on SteamOS 3.8 (2026-12-02), where signing in to Google Drive
    /// opened nothing.
    #[cfg(unix)]
    #[test]
    fn programs_of_the_system_get_the_folders_from_outside_the_appimage() {
        let appdir = Path::new("/tmp/.mount_LudoXyz");
        let data = |v: &str| outside_data_dirs(v.as_ref(), appdir).map(|v| v.into_string().unwrap());
        let flatpak = "/home/deck/.local/share/flatpak/exports/share:/var/lib/flatpak/exports/share:/usr/local/share:/usr/share";
        assert_eq!(
            data(&format!("/tmp/.mount_LudoXyz/usr/share/:/tmp/.mount_LudoXyz/usr/share:/usr/share:{flatpak}")).as_deref(),
            Some(flatpak),
            "the /usr/share in front is the AppImage's: the Flatpaks come first again"
        );
        assert_eq!(data("/tmp/.mount_LudoXyz/usr/share/:/tmp/.mount_LudoXyz/usr/share:/usr/share:"), None, "it wasn't set");
        assert_eq!(data("/usr/share:/opt/share").as_deref(), Some("/usr/share:/opt/share"), "nothing of the AppImage's in it");
        let path = |v: &str| outside_path(v.as_ref(), appdir).map(|v| v.into_string().unwrap());
        assert_eq!(path("/tmp/.mount_LudoXyz/usr/bin/:/tmp/.mount_LudoXyz/bin/:/usr/local/bin:/usr/bin").as_deref(), Some("/usr/local/bin:/usr/bin"));
        assert_eq!(path("/tmp/.mount_LudoXyz/usr/bin/"), None);
    }

    #[test]
    fn ludonimbus_starts_again_from_its_appimage_or_flatpak() {
        let env = |pairs: &'static [(&'static str, &'static str)]| move |k: &str| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string());
        let here = || Ok(PathBuf::from("/tmp/.mount_LudoXyz/usr/bin/ludonimbus-app"));
        let (exe, args) = self_command_from(env(&[("APPIMAGE", "/home/deck/Applications/Ludonimbus.AppImage")]), false, here, None).unwrap();
        assert_eq!((exe, args.len()), (PathBuf::from("/home/deck/Applications/Ludonimbus.AppImage"), 0), "the AppImage, not its mount");
        let (exe, args) = self_command_from(env(&[]), true, here, None).unwrap();
        assert_eq!((exe, args), (PathBuf::from("/usr/bin/flatpak"), vec!["run".to_string(), FLATPAK_ID.to_string()]));
        let (exe, _) = self_command_from(env(&[]), false, || Ok(PathBuf::from("C:/Program Files/Ludonimbus/ludonimbus-app.exe")), None).unwrap();
        assert_eq!(exe, PathBuf::from("C:/Program Files/Ludonimbus/ludonimbus-app.exe"));
    }

    /// DroidDeck: the AppImage is a folder; from its program WebKit starts
    /// nothing, and the folder is another one after the next import.
    #[test]
    fn an_unpacked_appimage_is_opened_by_its_opener() {
        let tmp = tempfile::tempdir().unwrap();
        let app = tmp.path().join("ludonimbus-1-0-2-aarch64").join("app");
        let exe = app.join("usr").join("bin").join("ludonimbus-app");
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, b"x").unwrap();
        // A program in some usr/bin, no AppImage.
        assert_eq!(self_command_from(|_| None, false, || Ok(exe.clone()), None).unwrap().0, exe);
        std::fs::write(app.join("AppRun"), b"x").unwrap();
        assert_eq!(self_command_from(|_| None, false, || Ok(exe.clone()), None).unwrap().0, app.join("AppRun"));
        let opener = tmp.path().join("bin").join(OPENER_NAME);
        assert_eq!(self_command_from(|_| None, false, || Ok(exe.clone()), Some(opener.clone())).unwrap().0, opener);
        // Mounted, not unpacked: the AppImage file.
        assert_eq!(
            self_command_from(|k| (k == "APPIMAGE").then(|| "/x/L.AppImage".into()), false, || Ok(exe), Some(opener)).unwrap().0,
            PathBuf::from("/x/L.AppImage")
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_opener_finds_ludonimbus_where_it_is_now() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let script = |p: &std::path::Path, text: &str| {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
            std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        let (apps, bin) = (tmp.path().join("apps"), tmp.path().join("bin"));
        let opener = bin.join(OPENER_NAME);
        script(&opener, OPENER);
        let run = tmp.path().join("droiddeck-appimage-run");
        let open = |args: &[&str]| {
            let out =
                std::process::Command::new(&opener).args(args).env("LUDONIMBUS_DROIDDECK_APPS", &apps).env("LUDONIMBUS_DROIDDECK_RUN", &run).output().unwrap();
            (out.status.code(), String::from_utf8_lossy(&out.stdout).trim().to_string())
        };
        // Nowhere.
        assert_eq!(open(&["--handheld"]).0, Some(127));
        // The AppImage file the app noted.
        let image = tmp.path().join("Ludonimbus.AppImage");
        script(&image, "#!/bin/sh\necho image \"$@\"\n");
        std::fs::write(bin.join("app-path"), image.to_string_lossy().as_bytes()).unwrap();
        assert_eq!(open(&["--handheld"]), (Some(0), "image --handheld".into()));
        // DroidDeck's import of an older version is gone: the newest one, its way.
        std::fs::write(bin.join("app-path"), apps.join("ludonimbus-1-0-0-amd64/app/AppRun").to_string_lossy().as_bytes()).unwrap();
        for (id, mtime) in [("ludonimbus-1-0-1-aarch64", 1_000_000_000), ("ludonimbus-1-0-2-aarch64", 2_000_000_000)] {
            let app_run = apps.join(id).join("app").join("AppRun");
            script(&app_run, &format!("#!/bin/sh\necho {id} \"$@\"\n"));
            std::fs::write(apps.join(id).join("arch"), "arm64\n").unwrap();
            let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(mtime);
            std::fs::File::options().write(true).open(&app_run).unwrap().set_modified(at).unwrap();
        }
        assert_eq!(open(&["--handheld"]), (Some(0), "ludonimbus-1-0-2-aarch64 --handheld".into()), "without DroidDeck's starter");
        script(&run, "#!/bin/sh\necho run \"${1##*/}\" \"$2\"\n");
        assert_eq!(open(&["--handheld"]), (Some(0), "run ludonimbus-1-0-2-aarch64 --handheld".into()));
        // The background service of a native build needs no graphics; an x86 one needs FEX.
        assert_eq!(open(&["--agent"]), (Some(0), "ludonimbus-1-0-2-aarch64 --agent".into()));
        std::fs::write(apps.join("ludonimbus-1-0-2-aarch64").join("arch"), "x86_64\n").unwrap();
        assert_eq!(open(&["--agent"]), (Some(0), "run ludonimbus-1-0-2-aarch64 --agent".into()));
    }
}
