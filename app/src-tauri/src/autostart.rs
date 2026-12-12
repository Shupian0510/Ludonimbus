//! Starting with the computer: at login the system starts Ludonimbus with
//! [`ARG`], and it stays in the tray without a window, syncing in the
//! background.
//!
//! - Windows: the value `Ludonimbus` under
//!   `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, the installed exe
//!   (quoted) and [`ARG`]. Task Manager's Startup apps switch counts as off.
//!   The installer's updates keep the value; uninstalling removes it (Tauri's
//!   NSIS uninstaller deletes the Run value named after the product, except
//!   when updating).
//! - Linux: `~/.config/autostart/Ludonimbus.desktop`, pointing at the
//!   AppImage (or the program). Not in the Flatpak: the entry would point
//!   inside the sandbox, so the switch is hidden there (the background
//!   service of `install-linux.sh --flatpak` does the work instead).
//!
//! On by default: the first time a version with this starts on a device (new
//! installs and earlier versions alike) it is turned on once, and
//! `autostart_applied` in the configuration keeps a later "off" off across
//! updates. While it is on, each start points the entry at this program
//! again (it may have moved). Debug builds never change it by themselves.

use anyhow::{anyhow, Result};
use auto_launch::{AutoLaunch, AutoLaunchBuilder};
use ludonimbus_core::{config, logger, paths};
use std::path::PathBuf;

/// What the system passes when it starts Ludonimbus at login.
pub const ARG: &str = "--autostart";

/// The entry's name. On Windows it must stay the product name: that is the
/// Run value the uninstaller removes.
const NAME: &str = "Ludonimbus";

fn log(msg: impl AsRef<str>) {
    logger::log("app", msg);
}

/// This process was started by the system at login. An update installed from
/// the window starts the app again with the arguments it had: not at login
/// then, the window comes back.
pub fn at_login() -> bool {
    std::env::args().skip(1).any(|a| a == ARG) && crate::updater::updated_from().is_none()
}

/// Whether starting with the computer can be set up here.
pub fn supported() -> bool {
    cfg!(windows) || (cfg!(target_os = "linux") && !paths::in_flatpak())
}

/// The program the entry starts: the AppImage when running from one (it is
/// only mounted while it runs), else this program.
fn program() -> Result<PathBuf> {
    if let Some(appimage) = std::env::var_os("APPIMAGE").filter(|_| cfg!(target_os = "linux")) {
        return Ok(PathBuf::from(appimage));
    }
    Ok(std::env::current_exe()?)
}

/// `program` as the start of the entry's command line: quoted, so that a
/// folder with spaces (a user name) is one word. In a Linux desktop entry's
/// `Exec`, `"`, `` ` ``, `$` and `\` inside the quotes are escaped, and the
/// escapes escaped again (the value is a string); `%` is doubled.
fn quoted(program: &str, desktop_entry: bool) -> String {
    if !desktop_entry {
        return format!("\"{program}\"");
    }
    ludonimbus_core::selfinstall::desktop_exec_word(program)
}

fn launcher() -> Result<AutoLaunch> {
    if !supported() {
        return Err(anyhow!("starting with the computer isn't available here"));
    }
    let program = program()?;
    let mut b = AutoLaunchBuilder::new();
    b.set_app_name(NAME).set_app_path(&quoted(&program.to_string_lossy(), cfg!(target_os = "linux"))).set_args(&[ARG]);
    // Only this user's entry, also when running as administrator.
    #[cfg(windows)]
    b.set_windows_enable_mode(auto_launch::WindowsEnableMode::CurrentUser);
    Ok(b.build()?)
}

/// Whether Ludonimbus starts with the computer now; `None` where it can't.
pub fn is_on() -> Option<bool> {
    if !supported() {
        return None;
    }
    match launcher().and_then(|l| Ok(l.is_enabled()?)) {
        Ok(on) => Some(on),
        Err(e) => {
            log(format!("couldn't read whether Ludonimbus starts with the computer: {e:#}"));
            Some(false)
        }
    }
}

/// Start with the computer, or not (the user's choice in Settings). Counts
/// as the default having been applied: it doesn't come back by itself.
pub fn set(on: bool) -> Result<()> {
    let l = launcher()?;
    if on {
        l.enable()?;
    } else {
        l.disable()?;
    }
    config::update(|c| {
        c.autostart_applied = true;
        Ok(())
    })?;
    log(format!("start with the computer: {}", if on { "on" } else { "off" }));
    Ok(())
}

/// Remove the entry, leaving the setting as it is (`--uninstall` on Linux).
/// Whether there was one.
#[cfg(target_os = "linux")]
pub fn remove() -> Result<bool> {
    let l = launcher()?;
    if !l.is_enabled()? {
        return Ok(false);
    }
    l.disable()?;
    Ok(true)
}

/// What a start does with the entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AtStart {
    /// The default, once per device: on.
    TurnOn,
    /// On: point it at this program again (it may have moved).
    Refresh,
    /// Turned off: it stays off.
    Leave,
}

fn at_start(applied: bool, on: bool) -> AtStart {
    match (applied, on) {
        (false, _) => AtStart::TurnOn,
        (true, true) => AtStart::Refresh,
        (true, false) => AtStart::Leave,
    }
}

/// When the desktop app starts: the default once, then keep the entry
/// pointing at this program while it is on. In the background.
pub fn apply_at_start() {
    if cfg!(debug_assertions) || !supported() {
        return;
    }
    std::thread::spawn(|| {
        let run = || -> Result<()> {
            let applied = config::load()?.autostart_applied;
            let l = launcher()?;
            match at_start(applied, l.is_enabled()?) {
                AtStart::TurnOn => {
                    l.enable()?;
                    config::update(|c| {
                        c.autostart_applied = true;
                        Ok(())
                    })?;
                    log("start with the computer: on (the default)");
                }
                AtStart::Refresh => l.enable()?,
                AtStart::Leave => {}
            }
            Ok(())
        };
        if let Err(e) = run() {
            log(format!("couldn't set up starting with the computer: {e:#}"));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn on_by_default_once() {
        // First start of a version with it (new or updated): on, whatever it was.
        assert_eq!(at_start(false, false), AtStart::TurnOn);
        assert_eq!(at_start(false, true), AtStart::TurnOn);
        // Then the user's choice stays: on is kept pointing here, off stays off.
        assert_eq!(at_start(true, true), AtStart::Refresh);
        assert_eq!(at_start(true, false), AtStart::Leave);
    }

    #[test]
    fn the_program_is_one_word() {
        assert_eq!(
            quoted(r"C:\Users\Jane Doe\AppData\Local\Ludonimbus\ludonimbus-app.exe", false),
            r#""C:\Users\Jane Doe\AppData\Local\Ludonimbus\ludonimbus-app.exe""#
        );
        assert_eq!(quoted("/home/jane/.local/share/ludonimbus/Ludonimbus.AppImage", true), r#""/home/jane/.local/share/ludonimbus/Ludonimbus.AppImage""#);
        assert_eq!(quoted("/home/jane/My Apps/Ludonimbus.AppImage", true), r#""/home/jane/My Apps/Ludonimbus.AppImage""#);
        // Escaped for the quotes, then for the desktop entry's string; `%` doubled.
        assert_eq!(quoted(r#"/a"b/$c/`d`/e\f/100%"#, true), r#""/a\\"b/\\$c/\\`d\\`/e\\\\f/100%%""#);
    }
}
