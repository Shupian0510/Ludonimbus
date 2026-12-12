//! Linux: the AppImage installs itself (Steam Deck, Bazzite, other Linux
//! desktops), so the one downloaded file is all a user needs. Opened from
//! anywhere else (Downloads, a USB stick, an older copy), it copies itself to
//! [`target`] — `~/.local/share/ludonimbus/Ludonimbus.AppImage`, where
//! `install-linux.sh` put it too — and starts that copy instead ([`at_start`]);
//! a newer copy already there is started as it is. An older one that still
//! runs makes room for the installed copy ([`crate::takeover`]). The installed copy keeps
//! its menu entry and icon ([`integrate`]) and its version beside it, sets up
//! the background service the first time ([`crate::service`]), and in-app
//! updates replace that file. Not in DroidDeck, which keeps the AppImages it
//! imported itself and starts them from its own list, nor in the Flatpak.
//! `--install` does the same without a window ([`install_without_window`]):
//! the Decky plugin runs it on the AppImage it downloaded, in Game Mode.
//! `--uninstall` takes it away again ([`uninstall`]); settings and sync
//! records stay.

use anyhow::{anyhow, bail, Context, Result};
use std::cmp::Ordering;
use std::path::{Path, PathBuf};

/// `<the AppImage> --install`: install it, as opening it does, without a
/// window ([`install_without_window`]).
pub const INSTALL_ARG: &str = "--install";

/// `--install --lang zh-CN` (or `en`): the interface language a device
/// nobody has used yet starts with ([`crate::config::first_language`]).
pub const LANG_ARG: &str = "--lang";

/// `<the AppImage> --uninstall`: remove Ludonimbus from this device.
pub const UNINSTALL_ARG: &str = "--uninstall";

/// Set for the copy started by one that just installed it: it sets up the
/// background service and says it was installed.
pub const JUST_INSTALLED_VAR: &str = "LUDONIMBUS_JUST_INSTALLED";

/// Set for any copy started by another one: it never hands over again, so
/// two copies can't keep starting each other.
const HANDED_OVER_VAR: &str = "LUDONIMBUS_HANDED_OVER";

/// The menu entry's file, in `~/.local/share/applications`
/// (`install-linux.sh` wrote the same one).
const DESKTOP_FILE: &str = "ludonimbus.desktop";

fn data_home() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).or_else(|| dirs::home_dir().map(|h| h.join(".local").join("share")))
}

/// Where the AppImage lives once installed.
pub fn target() -> Option<PathBuf> {
    data_home().map(|d| d.join("ludonimbus").join("Ludonimbus.AppImage"))
}

fn version_file(target: &Path) -> PathBuf {
    target.with_file_name("version")
}

/// The version of the installed AppImage, as it wrote it when it was
/// installed or last started; `None` when unknown (`install-linux.sh`'s).
pub fn installed_version(target: &Path) -> Option<String> {
    std::fs::read_to_string(version_file(target)).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn write_version(target: &Path, version: &str) -> Result<()> {
    if installed_version(target).as_deref() != Some(version) {
        std::fs::write(version_file(target), version)?;
    }
    Ok(())
}

/// What a start of an AppImage does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// This is the installed copy (or nothing else to do): it runs.
    Here,
    /// Copy this AppImage over the installed one (there is none, or it is
    /// older or of an unknown version) and start that.
    Install,
    /// The installed copy is as new or newer: start it, leave this file be.
    OpenInstalled,
}

/// `same`: this AppImage is the installed file; `there`: an installed file
/// exists, of version `installed` when known; `mine`: this one's version.
pub fn decide(same: bool, there: bool, installed: Option<&str>, mine: &str) -> Step {
    if same {
        return Step::Here;
    }
    match installed {
        Some(v) if there && !newer(mine, v) => Step::OpenInstalled,
        _ => Step::Install,
    }
}

/// `a` is a later version than `b`, by semantic versioning: `1.0.1` >
/// `1.0.1-rc.2` > `1.0.1-dev.9` > `1.0.0` (development builds and release
/// candidates come before their release).
pub fn newer(a: &str, b: &str) -> bool {
    compare(a, b) == Ordering::Greater
}

fn compare(a: &str, b: &str) -> Ordering {
    fn split(v: &str) -> (Vec<u64>, Option<&str>) {
        let v = v.trim().trim_start_matches('v');
        let v = v.split('+').next().unwrap_or(v);
        let (core, pre) = match v.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (v, None),
        };
        (core.split('.').map(|n| n.parse().unwrap_or(0)).collect(), pre)
    }
    let ((ca, pa), (cb, pb)) = (split(a), split(b));
    for i in 0..ca.len().max(cb.len()).max(3) {
        let (x, y) = (ca.get(i).copied().unwrap_or(0), cb.get(i).copied().unwrap_or(0));
        if x != y {
            return x.cmp(&y);
        }
    }
    match (pa, pb) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(x), Some(y)) => {
            let (mut xs, mut ys) = (x.split('.'), y.split('.'));
            loop {
                match (xs.next(), ys.next()) {
                    (None, None) => return Ordering::Equal,
                    (None, Some(_)) => return Ordering::Less,
                    (Some(_), None) => return Ordering::Greater,
                    (Some(p), Some(q)) => {
                        let o = match (p.parse::<u64>(), q.parse::<u64>()) {
                            (Ok(m), Ok(n)) => m.cmp(&n),
                            (Ok(_), Err(_)) => Ordering::Less,
                            (Err(_), Ok(_)) => Ordering::Greater,
                            (Err(_), Err(_)) => p.cmp(q),
                        };
                        if o != Ordering::Equal {
                            return o;
                        }
                    }
                }
            }
        }
    }
}

/// The two paths are the same file (a link to it counts).
pub(crate) fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

/// Copy `current` to `target`: beside it first, then renamed into place, so
/// a full disk never leaves half a program there; then its version beside it.
pub fn install(current: &Path, target: &Path, version: &str) -> Result<()> {
    let dir = target.parent().context("the install folder")?;
    std::fs::create_dir_all(dir).with_context(|| dir.display().to_string())?;
    let part = dir.join(".Ludonimbus.AppImage.part");
    let copied = (|| -> std::io::Result<()> {
        std::fs::copy(current, &part)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&part, std::fs::Permissions::from_mode(0o755))?;
        }
        std::fs::OpenOptions::new().write(true).open(&part)?.sync_all()?;
        std::fs::rename(&part, target)
    })();
    if let Err(e) = copied {
        let _ = std::fs::remove_file(&part);
        return Err(e).with_context(|| format!("copying {} to {}", current.display(), target.display()));
    }
    write_version(target, version)
}

/// `program` as one word of a desktop entry's `Exec`: in double quotes,
/// with `"`, `` ` ``, `$` and `\` escaped for the quotes and the escapes
/// escaped again (the value is a string), and `%` doubled.
pub fn desktop_exec_word(program: &str) -> String {
    let mut s = String::from("\"");
    for c in program.chars() {
        match c {
            '"' | '`' | '$' => {
                s.push_str("\\\\");
                s.push(c);
            }
            '\\' => s.push_str("\\\\\\\\"),
            '%' => s.push_str("%%"),
            c => s.push(c),
        }
    }
    s.push('"');
    s
}

/// The menu entry that opens the AppImage at `appimage`.
pub fn desktop_entry(appimage: &Path) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=Ludonimbus\n\
         Comment=Cloud saves for emulators, recomps and non-Steam games\n\
         Comment[zh_CN]=模拟器、重编译和非 Steam 游戏的云存档\n\
         Exec={}\nIcon=ludonimbus\nCategories=Game;Utility;\nTerminal=false\n",
        desktop_exec_word(&appimage.to_string_lossy())
    )
}

fn menu_paths() -> Option<(PathBuf, PathBuf)> {
    let data = data_home()?;
    Some((data.join("applications").join(DESKTOP_FILE), data.join("icons").join("hicolor").join("256x256").join("apps").join("ludonimbus.png")))
}

/// Write `bytes` to `file` unless it already holds them (the desktop
/// re-reads its menu whenever these files change). Whether it wrote.
fn write_if_changed(file: &Path, bytes: &[u8]) -> Result<bool> {
    if std::fs::read(file).is_ok_and(|b| b == bytes) {
        return Ok(false);
    }
    std::fs::create_dir_all(file.parent().context("folder")?)?;
    std::fs::write(file, bytes).with_context(|| file.display().to_string())?;
    Ok(true)
}

/// The application menu's entry for the AppImage at `appimage`, with the
/// app's icon (`icon`, a 256-pixel PNG). Whether anything changed.
pub fn integrate(appimage: &Path, icon: &[u8]) -> Result<bool> {
    let (entry, icon_file) = menu_paths().context("no home folder")?;
    let a = write_if_changed(&icon_file, icon)?;
    let b = write_if_changed(&entry, desktop_entry(appimage).as_bytes())?;
    Ok(a || b)
}

/// What [`at_start`] did, for the log and the program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Not an AppImage, DroidDeck, the Flatpak, or already the installed
    /// copy: this process runs.
    Run,
    /// This process should start `path` (with its own arguments) and quit:
    /// it was installed there just now (`fresh`), or a copy as new or newer
    /// was there already.
    Start { path: PathBuf, fresh: bool },
}

/// At the start of the app (its window or the big screen; not the launch
/// wrapper's questions or the background service), before anything else:
/// see the module. `icon` is the menu entry's. Never fails: whatever goes
/// wrong is logged and this copy runs.
pub fn at_start(icon: &[u8]) -> Outcome {
    let log = |m: String| crate::logger::log("app", m);
    if !cfg!(target_os = "linux") || crate::paths::in_flatpak() || crate::handheld::droiddeck() {
        return Outcome::Run;
    }
    let Some(current) = std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|p| p.is_absolute()) else { return Outcome::Run };
    let Some(target) = target() else { return Outcome::Run };
    let same = same_file(&current, &target);
    let step = decide(same, target.is_file(), installed_version(&target).as_deref(), crate::APP_VERSION);
    if step != Step::Here && std::env::var_os(HANDED_OVER_VAR).is_some() {
        log(format!("{} was started by another copy: it runs where it is", current.display()));
        return Outcome::Run;
    }
    match step {
        Step::Here => {
            if let Err(e) = write_version(&target, crate::APP_VERSION) {
                log(format!("could not note the installed version: {e:#}"));
            }
            match integrate(&target, icon) {
                Ok(true) => log("the application menu's entry points at the installed AppImage".into()),
                Ok(false) => {}
                Err(e) => log(format!("could not write the application menu's entry: {e:#}")),
            }
            Outcome::Run
        }
        Step::Install => match install(&current, &target, crate::APP_VERSION) {
            Ok(()) => {
                log(format!("installed {} to {}", current.display(), target.display()));
                Outcome::Start { path: target, fresh: true }
            }
            Err(e) => {
                log(format!("could not install the AppImage, it runs where it is: {e:#}"));
                Outcome::Run
            }
        },
        Step::OpenInstalled => {
            log(format!("{} is as new or newer: starting it instead of {}", target.display(), current.display()));
            Outcome::Start { path: target, fresh: false }
        }
    }
}

/// `--install`: what opening this AppImage for the first time does, without
/// a window: the program into the home folder, its menu entry, the launch
/// wrapper, and the background service where there is systemd (elsewhere the
/// Decky plugin runs it). An AppImage anywhere else only copies itself there
/// (unless the copy there is as new), and that copy does the rest, started
/// the same way: the wrapper and Ludusavi come out of the AppImage that
/// runs. `icon` is the menu entry's, `args` this program's arguments. The
/// exit code: the installed copy says itself what went wrong there.
pub fn install_without_window(icon: &[u8], args: &[String]) -> Result<i32> {
    let lang = args.iter().position(|a| a == LANG_ARG).and_then(|i| args.get(i + 1));
    if let Some(lang) = lang {
        // What goes wrong is said in it too.
        crate::i18n::set(lang);
    }
    if !cfg!(target_os = "linux") || crate::paths::in_flatpak() || crate::handheld::droiddeck() {
        bail!(crate::tr!("Ludonimbus 在这里不能自己安装", "Ludonimbus can't install itself here"));
    }
    let current = std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or_else(|| anyhow!(crate::tr!("只有 AppImage 能自己安装", "Only the AppImage installs itself")))?;
    let target = target().context("no home folder")?;
    let step = decide(same_file(&current, &target), target.is_file(), installed_version(&target).as_deref(), crate::APP_VERSION);
    if step != Step::Here {
        if std::env::var_os(HANDED_OVER_VAR).is_some() {
            bail!("{} was started in place of {}", current.display(), target.display());
        }
        if step == Step::Install {
            install(&current, &target, crate::APP_VERSION)?;
            crate::logger::log("app", format!("installed {} to {}", current.display(), target.display()));
        }
        let done = crate::paths::host_command(&target)
            .args(args)
            .env(HANDED_OVER_VAR, "1")
            .status()
            .with_context(|| crate::tr!("无法启动 {}", "Could not start {}", target.display()))?;
        return Ok(done.code().unwrap_or(1));
    }
    write_version(&target, crate::APP_VERSION)?;
    if let Some(lang) = lang {
        crate::config::first_language(lang)?;
    }
    integrate(&target, icon)?;
    #[cfg(unix)]
    crate::paths::install_runner().with_context(|| crate::tr!("无法放好启动包装器", "Could not put the launch wrapper in place"))?;
    if crate::service::state().systemd {
        // One that is there and runs an AppImage kept elsewhere, or one that is gone, runs this one.
        crate::service::follow_appimage()?;
        let lingering = crate::service::install()?;
        crate::logger::log("app", format!("the background service is on (keeps running after logging out: {lingering})"));
    }
    Ok(0)
}

/// Start `path` with `args` in place of this process, which then quits:
/// marked so it never hands over again. Whether it started.
pub fn start_instead(path: &Path, args: &[std::ffi::OsString], fresh: bool) -> bool {
    let mut cmd = crate::paths::host_command(path);
    cmd.args(args).env(HANDED_OVER_VAR, "1");
    if fresh {
        cmd.env(JUST_INSTALLED_VAR, "1");
    }
    match cmd.spawn() {
        Ok(_) => true,
        Err(e) => {
            crate::logger::log("app", format!("could not start {}: {e}", path.display()));
            false
        }
    }
}

/// This copy was just installed by another one ([`JUST_INSTALLED_VAR`]).
pub fn just_installed() -> bool {
    std::env::var_os(JUST_INSTALLED_VAR).is_some()
}

/// Remove Ludonimbus from this device: the background service, the menu
/// entry and its icon, the launch wrapper, the installed AppImage, and its
/// own Steam shortcut while Steam is closed. Settings, sync records and the
/// cloud stay. What was done, a line each, for the terminal.
pub fn uninstall() -> Vec<String> {
    fn note(out: &mut Vec<String>, r: Result<bool>, done: String) {
        match r {
            Ok(true) => out.push(done),
            Ok(false) => {}
            Err(e) => out.push(format!("! {done}: {e:#}")),
        }
    }
    // Read first: every line is in the language chosen there.
    let cfg = crate::config::load().ok();
    let mut out = Vec::new();
    note(&mut out, crate::service::remove(), crate::tr!("已停止并移除后台服务", "Stopped and removed the background service"));
    if let Some((entry, icon)) = menu_paths() {
        note(&mut out, remove_file(&entry), crate::tr!("已移除应用菜单项", "Removed the application menu entry"));
        note(&mut out, remove_file(&icon), crate::tr!("已移除图标", "Removed the icon"));
    }
    let bin = crate::paths::data_dir().join("bin");
    note(&mut out, remove_dir(&bin), crate::tr!("已移除启动包装器（{}）", "Removed the launch wrapper ({})", bin.display()));
    if let Some(root) = cfg.and_then(|cfg| crate::steam::root(&cfg)) {
        let accounts = crate::steam::accounts(&root);
        let ours: Vec<(String, u32)> = accounts.iter().filter_map(|a| crate::handheld::steam_shortcut(&root, &a.id).map(|s| (a.id.clone(), s.appid))).collect();
        if !ours.is_empty() && crate::steam::is_running() {
            out.push(crate::tr!(
                "Steam 正在运行：Steam 游戏库里的 Ludonimbus 请自己移除",
                "Steam is running: remove Ludonimbus from the Steam library yourself"
            ));
        } else {
            for (account, appid) in ours {
                let r = crate::steam::remove_shortcut(&root, &account, appid);
                note(&mut out, r, crate::tr!("已从 Steam 游戏库移除 Ludonimbus", "Removed Ludonimbus from the Steam library"));
            }
        }
    }
    if let Some(target) = target() {
        let _ = remove_file(&version_file(&target));
        note(&mut out, remove_file(&target), crate::tr!("已删除 {}", "Deleted {}", target.display()));
        if let Some(dir) = target.parent() {
            let _ = std::fs::remove_dir(dir);
        }
    }
    out.push(crate::tr!(
        "设置和同步记录还在 {}，云盘里的存档不受影响。",
        "Settings and sync records stay in {}; the saves in your cloud are untouched.",
        crate::paths::data_dir().display()
    ));
    out
}

fn remove_file(path: &Path) -> Result<bool> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e).with_context(|| path.display().to_string()),
    }
}

fn remove_dir(path: &Path) -> Result<bool> {
    match std::fs::remove_dir_all(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e).with_context(|| path.display().to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_semver() {
        assert!(newer("1.0.1", "1.0.0"));
        assert!(newer("1.1.0", "1.0.9"));
        assert!(newer("1.0.10", "1.0.9"), "numbers, not text");
        assert!(newer("1.0.1", "1.0.1-rc.3"), "a release after its candidates");
        assert!(newer("1.0.1-rc.3", "1.0.1-dev.40"));
        assert!(newer("1.0.1-dev.10", "1.0.1-dev.9"));
        assert!(newer("2.0.0", "1.99.99"));
        assert!(!newer("1.0.1", "1.0.1"));
        assert!(!newer("1.0.0", "1.0.1"));
        assert!(!newer("v1.0.1", "1.0.1"), "a leading v is the same version");
        assert!(!newer("1.0.1+abc", "1.0.1"), "build metadata doesn't count");
    }

    #[test]
    fn what_a_start_does() {
        // The installed copy runs.
        assert_eq!(decide(true, true, Some("1.0.1"), "1.0.1"), Step::Here);
        // Nothing installed, an unknown or older version: this one goes there.
        assert_eq!(decide(false, false, None, "1.0.1"), Step::Install);
        assert_eq!(decide(false, true, None, "1.0.1"), Step::Install, "install-linux.sh's, of unknown version");
        assert_eq!(decide(false, true, Some("1.0.0"), "1.0.1"), Step::Install);
        // A copy as new or newer is there: it starts, this file is left alone.
        assert_eq!(decide(false, true, Some("1.0.1"), "1.0.1"), Step::OpenInstalled);
        assert_eq!(decide(false, true, Some("1.0.2"), "1.0.1"), Step::OpenInstalled, "an old download opened after an in-app update");
        // A version file left without its AppImage.
        assert_eq!(decide(false, false, Some("1.0.2"), "1.0.1"), Step::Install);
    }

    #[test]
    fn installs_by_renaming_a_full_copy_into_place() {
        let tmp = tempfile::tempdir().unwrap();
        let download = tmp.path().join("Downloads").join("Ludonimbus-1.0.1-x86_64.AppImage");
        std::fs::create_dir_all(download.parent().unwrap()).unwrap();
        std::fs::write(&download, b"new program").unwrap();
        let target = tmp.path().join("share").join("ludonimbus").join("Ludonimbus.AppImage");
        install(&download, &target, "1.0.1").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"new program");
        assert_eq!(installed_version(&target).as_deref(), Some("1.0.1"));
        assert!(download.is_file(), "the download stays where it was");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&target).unwrap().permissions().mode() & 0o777, 0o755);
        }
        // Over an older one, nothing left beside it.
        std::fs::write(&download, b"newer program").unwrap();
        install(&download, &target, "1.0.2").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"newer program");
        assert_eq!(installed_version(&target).as_deref(), Some("1.0.2"));
        let left: Vec<_> = std::fs::read_dir(target.parent().unwrap()).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(left.len(), 2, "the program and its version: {left:?}");
        // A file that can't be read leaves the installed one as it was.
        assert!(install(&tmp.path().join("missing.AppImage"), &target, "9.9.9").is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"newer program");
        assert_eq!(installed_version(&target).as_deref(), Some("1.0.2"));
        assert!(same_file(&target, &target.parent().unwrap().join(".").join("Ludonimbus.AppImage")));
        assert!(!same_file(&target, &download));
    }

    #[test]
    fn the_menu_entry_quotes_the_program() {
        let entry = desktop_entry(Path::new("/home/deck/.local/share/ludonimbus/Ludonimbus.AppImage"));
        assert!(entry.starts_with("[Desktop Entry]\n"));
        assert!(entry.contains("\nExec=\"/home/deck/.local/share/ludonimbus/Ludonimbus.AppImage\"\n"), "{entry}");
        assert!(entry.contains("\nIcon=ludonimbus\n"));
        assert_eq!(desktop_exec_word("/home/jane/My Apps/L.AppImage"), r#""/home/jane/My Apps/L.AppImage""#);
        assert_eq!(desktop_exec_word(r#"/a"b/$c/`d`/e\f/100%"#), r#""/a\\"b/\\$c/\\`d\\`/e\\\\f/100%%""#);
    }

    #[test]
    fn files_are_written_only_when_they_change() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("apps").join("ludonimbus.desktop");
        assert!(write_if_changed(&file, b"one").unwrap());
        assert!(!write_if_changed(&file, b"one").unwrap());
        assert!(write_if_changed(&file, b"two").unwrap());
        assert!(remove_file(&file).unwrap());
        assert!(!remove_file(&file).unwrap(), "gone already");
    }
}
