//! Open a web page, a folder or a `steam://` link with the system's own
//! programs. On Linux through `xdg-open` as [`crate::paths::host_command`]
//! starts it: with the AppImage's variables, KDE's opener crashed on SteamOS
//! over the AppImage's libraries and the browser never came up. Elsewhere the
//! `opener` crate. (The app shows a file in its folder with `opener::reveal`,
//! which asks the file manager over D-Bus: it has the session's variables.)

use anyhow::Result;
use std::ffi::OsStr;

/// Open `target` (a folder, a file, a link) with the program for it.
pub fn open(target: impl AsRef<OsStr>) -> Result<()> {
    let target = target.as_ref();
    #[cfg(target_os = "linux")]
    if let Some(done) = linux::run("xdg-open".as_ref(), target) {
        return done;
    }
    Ok(opener::open(target)?)
}

/// Open the web page `url` in the browser (`BROWSER` when it is set).
pub fn browser(url: impl AsRef<str>) -> Result<()> {
    let url = url.as_ref();
    #[cfg(target_os = "linux")]
    {
        if let Some(done) = std::env::var_os("BROWSER").filter(|b| !b.is_empty()).and_then(|b| linux::run(&b, url.as_ref())) {
            return done;
        }
        open(url)
    }
    #[cfg(not(target_os = "linux"))]
    Ok(opener::open_browser(url)?)
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use std::process::{Child, ExitStatus, Stdio};
    use std::time::{Duration, Instant};

    /// How long a program has to say that it couldn't: `xdg-open` quits as
    /// soon as it handed the link over, but where it runs the browser itself
    /// it stays as long as that is open.
    const SETTLE: Duration = Duration::from_secs(3);

    /// Run `program target`; `None` when there is no such program.
    pub(super) fn run(program: &OsStr, target: &OsStr) -> Option<Result<()>> {
        let mut cmd = crate::paths::host_command(program);
        cmd.arg(target).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        let child = cmd.spawn().ok()?;
        let name = program.to_string_lossy();
        Some(match settle(child, SETTLE) {
            Some(status) if !status.success() => {
                // Not the link: a sign-in's carries its one-time values.
                crate::logger::log("open", format!("{name} failed ({status})"));
                Err(anyhow::anyhow!(crate::tr!("{name} 没有成功（{status}）", "{name} failed ({status})")))
            }
            _ => Ok(()),
        })
    }

    /// How `child` ended within `limit`; `None` when it goes on, with a
    /// thread waiting for its end (it would stay behind as a zombie).
    pub(super) fn settle(mut child: Child, limit: Duration) -> Option<ExitStatus> {
        let start = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(status)) => return Some(status),
                Ok(None) if start.elapsed() < limit => std::thread::sleep(Duration::from_millis(50)),
                _ => {
                    std::thread::spawn(move || {
                        let _ = child.wait();
                    });
                    return None;
                }
            }
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::process::Command;
    use std::time::Duration;

    #[test]
    fn a_program_that_fails_is_an_error_and_a_missing_one_is_left_to_the_fallback() {
        let home = tempfile::tempdir().unwrap();
        let mut env = crate::paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", home.path());
        assert!(linux::run("true".as_ref(), "https://example.com".as_ref()).unwrap().is_ok());
        assert!(linux::run("false".as_ref(), "https://example.com".as_ref()).unwrap().is_err());
        assert!(linux::run("ludonimbus-no-such-opener".as_ref(), "https://example.com".as_ref()).is_none());
    }

    #[test]
    fn a_browser_that_stays_open_is_not_waited_for() {
        let child = Command::new("sleep").arg("2").spawn().unwrap();
        assert!(linux::settle(child, Duration::from_millis(200)).is_none());
    }
}
