//! The background service on Linux: [`crate::headless`] run by
//! `systemd --user`, for Steam Deck Game Mode, where the desktop app doesn't
//! run (docs/archive/plan-platforms.md §2.1). Both `scripts/install-linux.sh` (the
//! tarball) and the app (when the AppImage installed itself,
//! [`crate::selfinstall`]; Settings › Big screen & Switch; before installing
//! the Decky plugin, which talks to it) write the same unit, running the
//! AppImage with [`AGENT_ARG`], so in-app updates update the service too. Not in the Flatpak: the sandbox can't reach
//! systemd (`install-linux.sh --flatpak` does it there, with the Flatpak's
//! `ludonimbus-agent`).

use crate::paths::host_command;
use anyhow::{anyhow, Context, Result};
use serde::Serialize;
use std::path::PathBuf;
use std::process::Stdio;
use ts_rs::TS;

/// The user service's name: the Decky plugin starts it by this name.
pub const UNIT: &str = "ludonimbus-agent.service";

/// `ludonimbus-app --agent`: the background service instead of the window.
pub const AGENT_ARG: &str = "--agent";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ServiceState {
    /// `systemd --user` is there and Ludonimbus may set the service up.
    pub systemd: bool,
    pub installed: bool,
    pub running: bool,
}

fn unit_file() -> Option<PathBuf> {
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).or_else(|| dirs::home_dir().map(|h| h.join(".config")))?;
    Some(config.join("systemd").join("user").join(UNIT))
}

fn systemctl(args: &[&str]) -> bool {
    host_command("systemctl").arg("--user").args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// Where the service stands; all `false` off Linux and in the Flatpak.
pub fn state() -> ServiceState {
    if !cfg!(target_os = "linux") || crate::paths::in_flatpak() {
        return ServiceState::default();
    }
    let systemd = systemctl(&["show-environment"]);
    ServiceState { systemd, installed: unit_file().is_some_and(|f| f.is_file()), running: systemd && systemctl(&["is-active", "--quiet", UNIT]) }
}

/// What the service runs: this program with [`AGENT_ARG`], the AppImage
/// file rather than its temporary mount.
pub fn command() -> std::io::Result<Vec<String>> {
    let (exe, args) = crate::paths::self_command()?;
    Ok(std::iter::once(exe.to_string_lossy().into_owned()).chain(args).chain([AGENT_ARG.to_string()]).collect())
}

/// The unit, as `install-linux.sh` writes it.
pub fn unit_text(cmd: &[String]) -> String {
    format!(
        "[Unit]\nDescription=Ludonimbus background service (cloud saves)\nWants=network-online.target\nAfter=network-online.target\n\n\
         [Service]\nExecStart={}\nRestart=on-failure\nRestartSec=10\n\
         # Games run beside it: syncing in the background yields the CPU and the disk to them.\n\
         Nice=10\nIOSchedulingClass=best-effort\nIOSchedulingPriority=7\n\n[Install]\nWantedBy=default.target\n",
        exec_line(cmd)
    )
}

/// systemd's quoting: each word in double quotes with `\` and `"` escaped;
/// `%` (its specifiers) and `$` (its variables) doubled to stay themselves.
fn exec_line(cmd: &[String]) -> String {
    cmd.iter().map(|w| format!("\"{}\"", w.replace('\\', "\\\\").replace('"', "\\\"").replace('%', "%%").replace('$', "$$"))).collect::<Vec<_>>().join(" ")
}

/// The program of a unit's `ExecStart`, unquoted.
fn exec_program(unit: &str) -> Option<String> {
    let line = unit.lines().find_map(|l| l.trim().strip_prefix("ExecStart="))?.trim();
    let word = match line.strip_prefix('"') {
        Some(rest) => {
            let mut out = String::new();
            let mut chars = rest.chars();
            while let Some(c) = chars.next() {
                match c {
                    '"' => break,
                    '\\' => out.extend(chars.next()),
                    c => out.push(c),
                }
            }
            out
        }
        None => line.split_whitespace().next()?.to_string(),
    };
    Some(word.replace("%%", "%").replace("$$", "$"))
}

/// Write the unit where there is none, start the service now and at every
/// login. `Ok(true)`
/// when it also keeps running after logging out (switching to Game Mode
/// logs out): that is "lingering", which needs the user's password where
/// the system doesn't allow it otherwise; `Ok(false)` then, and the user
/// runs `sudo loginctl enable-linger` once.
pub fn install() -> Result<bool> {
    let s = state();
    if !s.systemd {
        return Err(anyhow!(crate::tr!("这台设备上没有 systemd 用户服务", "systemd user services aren't available here")));
    }
    let file = unit_file().context("no home folder")?;
    // One that is there (install-linux.sh's) only starts again.
    if !file.is_file() {
        std::fs::create_dir_all(file.parent().context("unit folder")?)?;
        std::fs::write(&file, unit_text(&command()?)).with_context(|| format!("writing {}", file.display()))?;
    }
    for args in [&["daemon-reload"][..], &["enable", UNIT], &["restart", UNIT]] {
        if !systemctl(args) {
            return Err(anyhow!(crate::tr!("systemctl --user {} 没有成功", "systemctl --user {} failed", args.join(" "))));
        }
    }
    Ok(linger())
}

/// Lingering is on for this user, or could be turned on without a password.
fn linger() -> bool {
    let Some(user) = std::env::var("USER").ok().filter(|u| !u.is_empty()) else { return false };
    let on = host_command("loginctl")
        .args(["show-user", &user, "-p", "Linger", "--value"])
        .stderr(Stdio::null())
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "yes");
    on || host_command("loginctl")
        .args(["--no-ask-password", "enable-linger", &user])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// A unit Ludonimbus wrote: one that runs it with [`AGENT_ARG`], or the
/// separate `ludonimbus-agent` that `install-linux.sh` used to install
/// (`agent` is where that went), which in-app updates would leave at its
/// old version.
fn ours(unit: &str, agent: &std::path::Path) -> bool {
    unit.contains(AGENT_ARG) || exec_program(unit).is_some_and(|p| std::path::Path::new(&p) == agent)
}

/// The AppImage this program runs from.
fn this_appimage() -> Option<String> {
    std::env::var("APPIMAGE").ok().filter(|p| !p.trim().is_empty())
}

/// The unit runs `image` as the background service.
fn follows(unit: &str, image: &str) -> bool {
    unit.contains(AGENT_ARG) && exec_program(unit).as_deref() == Some(image)
}

/// The process of the running service, when it is the one that runs this
/// AppImage ([`crate::takeover::renew_service`]).
pub(crate) fn process_of_this_appimage() -> Option<u32> {
    let image = this_appimage()?;
    let unit = std::fs::read_to_string(unit_file()?).ok()?;
    if !follows(&unit, &image) {
        return None;
    }
    let out = host_command("systemctl").args(["--user", "show", UNIT, "-p", "MainPID", "--value"]).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok().filter(|pid| *pid != 0)
}

/// At start: the service follows the AppImage that runs now (it was moved,
/// a newer one sits elsewhere, or the service still runs the separate
/// background program of an older install), so it never runs a file that is
/// gone or an older version. `Ok(true)` when it was rewritten.
pub fn follow_appimage() -> Result<bool> {
    let Some(image) = this_appimage() else { return Ok(false) };
    let Some(file) = unit_file().filter(|f| f.is_file()) else { return Ok(false) };
    let unit = std::fs::read_to_string(&file)?;
    let agent = crate::paths::data_dir().join("bin").join("ludonimbus-agent");
    if !ours(&unit, &agent) || follows(&unit, &image) || !state().systemd {
        return Ok(false);
    }
    std::fs::write(&file, unit_text(&command()?))?;
    let _ = systemctl(&["daemon-reload"]) && systemctl(&["try-restart", UNIT]);
    Ok(true)
}

/// Stop and remove the service Ludonimbus set up (`--uninstall`); the
/// Flatpak's and any other unit stay. Whether there was one.
pub fn remove() -> Result<bool> {
    let Some(file) = unit_file().filter(|f| f.is_file()) else { return Ok(false) };
    let unit = std::fs::read_to_string(&file)?;
    if !ours(&unit, &crate::paths::data_dir().join("bin").join("ludonimbus-agent")) {
        return Ok(false);
    }
    let _ = systemctl(&["disable", "--now", UNIT]);
    std::fs::remove_file(&file).with_context(|| file.display().to_string())?;
    let _ = systemctl(&["daemon-reload"]);
    Ok(true)
}

/// After a newer AppImage took the place of the one the running service
/// was started from: it starts again (only if it runs).
pub fn restart_after_update() {
    if state().installed {
        let _ = systemctl(&["try-restart", UNIT]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_unit_quotes_its_command_and_reads_back() {
        let cmd = vec!["/home/deck/My Apps/Ludonimbus 100%.AppImage".to_string(), "--agent".to_string()];
        let unit = unit_text(&cmd);
        assert!(unit.contains("ExecStart=\"/home/deck/My Apps/Ludonimbus 100%%.AppImage\" \"--agent\"\n"), "{unit}");
        assert!(unit.contains("WantedBy=default.target"));
        assert_eq!(exec_program(&unit).as_deref(), Some("/home/deck/My Apps/Ludonimbus 100%.AppImage"));
        assert_eq!(exec_line(&["/a/\"b\"$c".into()]), "\"/a/\\\"b\\\"$$c\"");
        // install-linux.sh's own: a bare path, not this program.
        assert_eq!(
            exec_program("[Service]\nExecStart=/home/deck/.config/Ludonimbus/bin/ludonimbus-agent\n").as_deref(),
            Some("/home/deck/.config/Ludonimbus/bin/ludonimbus-agent")
        );
        assert_eq!(exec_program("[Unit]\n"), None);
    }

    #[test]
    fn only_a_unit_that_runs_this_appimage_follows_it() {
        let unit = unit_text(&["/home/deck/L.AppImage".into(), AGENT_ARG.into()]);
        assert!(follows(&unit, "/home/deck/L.AppImage"));
        assert!(!follows(&unit, "/home/deck/Other.AppImage"));
        assert!(!follows("[Service]\nExecStart=/home/deck/.config/Ludonimbus/bin/ludonimbus-agent\n", "/home/deck/L.AppImage"));
    }

    #[test]
    fn units_ludonimbus_wrote_are_followed_others_are_not() {
        let agent = std::path::Path::new("/home/deck/.config/Ludonimbus/bin/ludonimbus-agent");
        assert!(ours(&unit_text(&["/home/deck/Ludonimbus.AppImage".into(), AGENT_ARG.into()]), agent));
        assert!(ours("[Service]\nExecStart=/home/deck/.config/Ludonimbus/bin/ludonimbus-agent\n", agent), "an older install-linux.sh");
        assert!(!ours("[Service]\nExecStart=/usr/bin/flatpak run --command=ludonimbus-agent io.github.shupian0510.ludonimbus\n", agent), "the Flatpak's");
    }
}
