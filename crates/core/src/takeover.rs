//! Linux: the installed AppImage takes the place of another one that still
//! runs. Ludonimbus starts with the computer into the tray, so opening a
//! newer AppImage usually finds the older one running: the new one installed
//! itself ([`crate::selfinstall`]), its start was handed to the older one
//! (one instance at a time), and the old window came up until the next
//! login. Versions up to 1.0.2 know no way to be asked to quit, so the older
//! one is ended the way a logout ends it, once it isn't syncing. The
//! background service goes on with the older one as well ([`renew_service`]):
//! in Game Mode, where it does the syncing, for as long as the device is up.

use crate::{paths, process, selfinstall};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How long a start waits for the older copy's syncs. Longer ones are let
/// be: the older copy's window comes up, and the next start asks again.
const SYNCING: Duration = Duration::from_secs(30);

/// How long the background service's syncs are waited for: nobody waits
/// for that, and the next start of the app asks again.
const SERVICE_SYNCING: Duration = Duration::from_secs(10 * 60);

/// How long the Decky plugin's background service is waited for before an
/// update: the new version isn't there yet, and nothing shows.
#[cfg(target_os = "linux")]
const PLUGINS_SYNCING: Duration = Duration::from_secs(3);

/// How long the older copy may take to be gone.
const ENDING: Duration = Duration::from_secs(10);

/// Before the desktop app takes its place as the one instance: when this is
/// the installed AppImage, end any other build of the desktop app that runs
/// from an AppImage. Never fails: whatever goes wrong is logged, and the
/// older copy's window comes up.
pub fn replace_running() {
    if !cfg!(target_os = "linux") || paths::in_flatpak() || crate::handheld::droiddeck() {
        return;
    }
    let installed = std::env::var_os("APPIMAGE").map(PathBuf::from).zip(selfinstall::target()).is_some_and(|(a, t)| selfinstall::same_file(&a, &t));
    if !installed {
        return;
    }
    let log = |m: String| crate::logger::log("app", m);
    for old in others(Path::new("/proc")) {
        match end(old, &paths::locks_dir(), SYNCING, ENDING) {
            Ended::Gone => log(format!("another version was running (process {old}): ended, this one takes its place")),
            Ended::Syncing => {
                log(format!("another version is running and syncing (process {old}): it goes on"));
                still_syncing();
            }
            Ended::Stays => log(format!("another version is running (process {old}) and didn't quit")),
        }
    }
}

/// The background service runs another build than this one, though it runs
/// this AppImage: a newer one took the file's place since it started. It
/// starts again once it isn't syncing. Takes as long as that does.
pub fn renew_service() {
    if !cfg!(target_os = "linux") || paths::in_flatpak() || crate::handheld::droiddeck() {
        return;
    }
    let log = |m: &str| crate::logger::log("app", m);
    let Some(pid) = crate::service::process_of_this_appimage().filter(|pid| another_build(Path::new("/proc"), *pid)) else { return };
    if !wait_for_syncs(pid, &paths::locks_dir(), SERVICE_SYNCING) {
        return log("the background service is another version and goes on syncing: it stays for now");
    }
    crate::service::restart_after_update();
    log("the background service was another version: started again");
}

/// DroidDeck: the older version in the folder `app` is about to be replaced
/// ([`crate::old_update`]). Its background service, which the Decky plugin
/// runs, would go on with the old one for as long as Steam does: up to 1.1.1
/// it doesn't notice. The plugin starts the new one when it is gone. One that
/// is syncing stays.
#[cfg(target_os = "linux")]
pub(crate) fn end_plugins_service(app: &Path) {
    for pid in plugins_services(Path::new("/proc"), app) {
        let ended = end(pid, &paths::locks_dir(), PLUGINS_SYNCING, ENDING);
        crate::logger::log("app", format!("the older version's background service (process {pid}): {ended:?}"));
    }
}

/// The background services the Decky plugin started from the folder `app`,
/// by their command line and what AppRun notes of the folder. By the folder
/// itself: where DroidDeck runs its Linux without proot, AppRun knows it by
/// Android's path to it, and no path tells that the two are the same.
#[cfg(target_os = "linux")]
fn plugins_services(proc: &Path, app: &Path) -> Vec<u32> {
    use std::os::unix::fs::MetadataExt;
    let folder = |dir: &Path| std::fs::metadata(dir).ok().map(|m| (m.dev(), m.ino()));
    let Some(this) = folder(app) else { return Vec::new() };
    let is_one = |dir: &Path| {
        let args = entries(&dir.join("cmdline"));
        args.first().is_some_and(|p| Path::new(p).file_name().is_some_and(|n| n == "ludonimbus-app"))
            && [crate::service::AGENT_ARG, crate::headless::PARENT_ARG].iter().all(|a| args.iter().any(|b| a == b))
            && entries(&dir.join("environ")).iter().any(|v| v.strip_prefix("APPDIR=").is_some_and(|d| folder(Path::new(d)) == Some(this)))
    };
    processes(proc).filter(|(_, dir)| is_one(dir)).map(|(pid, _)| pid).collect()
}

/// Say why the old window comes up.
fn still_syncing() {
    // Applies the interface language.
    let _ = crate::config::load();
    let text = crate::tr!(
        "旧版本正在同步存档。同步完以后再打开一次，就换成新版本。",
        "The older version is syncing saves. Open Ludonimbus again once that's done to switch to the new one."
    );
    let _ = paths::host_command("notify-send").args(["--app-name=Ludonimbus", "--", "Ludonimbus", text.as_str()]).spawn();
}

/// A start of the desktop app, by its arguments: not the background service,
/// the big screen or a question of the launch wrapper, which run beside it.
fn is_desktop(args: &[String]) -> bool {
    let others = [crate::service::AGENT_ARG, crate::handheld::HANDHELD_ARG, "--prompt", selfinstall::UNINSTALL_ARG];
    !args.iter().any(|a| others.contains(&a.as_str()))
}

/// The entries of a `/proc` file that separates them with zero bytes.
fn entries(file: &Path) -> Vec<String> {
    let bytes = std::fs::read(file).unwrap_or_default();
    bytes.split(|b| *b == 0).filter(|e| !e.is_empty()).map(|e| String::from_utf8_lossy(e).into_owned()).collect()
}

/// The other processes, each with its folder in `/proc`.
fn processes(proc: &Path) -> impl Iterator<Item = (u32, PathBuf)> {
    let all = std::fs::read_dir(proc).into_iter().flatten().flatten();
    all.filter_map(|e| Some((e.file_name().to_str()?.parse().ok()?, e.path()))).filter(|(pid, _)| *pid != std::process::id())
}

/// This user's other processes that are the desktop app of another build,
/// run from an AppImage.
fn others(proc: &Path) -> Vec<u32> {
    processes(proc)
        .filter(|(pid, dir)| {
            is_desktop(entries(&dir.join("cmdline")).get(1..).unwrap_or_default())
                && entries(&dir.join("environ")).iter().any(|v| v.strip_prefix("APPIMAGE=").is_some_and(|p| !p.is_empty()))
                && another_build(proc, *pid)
        })
        .map(|(pid, _)| pid)
        .collect()
}

/// The process `pid` runs this program, of another build. Not another
/// user's: its program can't be read.
fn another_build(proc: &Path, pid: u32) -> bool {
    let (theirs, mine) = (proc.join(pid.to_string()).join("exe"), proc.join("self/exe"));
    let name = |link: &Path| std::fs::read_link(link).ok().and_then(|p| p.file_name().map(|n| n.to_os_string()));
    // Read through `/proc`: the file an older copy runs may have been replaced.
    name(&theirs).is_some() && name(&theirs) == name(&mine) && same_bytes(&theirs, &mine) == Some(false)
}

/// Whether two files hold the same; `None` when one can't be read.
fn same_bytes(a: &Path, b: &Path) -> Option<bool> {
    use std::io::Read;
    let (mut a, mut b) = (std::fs::File::open(a).ok()?, std::fs::File::open(b).ok()?);
    if a.metadata().ok()?.len() != b.metadata().ok()?.len() {
        return Some(false);
    }
    let (mut x, mut y) = (vec![0; 1 << 20], vec![0; 1 << 20]);
    loop {
        let n = a.read(&mut x).ok()?;
        if n == 0 {
            return Some(true);
        }
        b.read_exact(&mut y[..n]).ok()?;
        if x[..n] != y[..n] {
            return Some(false);
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Ended {
    Gone,
    /// It was syncing for all of the time given; it wasn't asked to quit.
    Syncing,
    Stays,
}

/// Wait until the process `pid` holds none of the locks in `locks` (or is
/// gone); `false` when it still does after `limit`.
fn wait_for_syncs(pid: u32, locks: &Path, limit: Duration) -> bool {
    let start = Instant::now();
    while crate::lockfile::held_by(locks, pid) {
        if start.elapsed() >= limit {
            return false;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    true
}

/// End the process `pid` once it holds none of the locks in `locks`.
fn end(pid: u32, locks: &Path, syncing: Duration, ending: Duration) -> Ended {
    // A process id is reused once its process is gone.
    let started = process::started(pid);
    let there = || process::pid_alive(pid) && process::started(pid) == started;
    if !wait_for_syncs(pid, locks, syncing) {
        return Ended::Syncing;
    }
    if there() {
        terminate(pid);
    }
    let start = Instant::now();
    while there() {
        if start.elapsed() >= ending {
            return Ended::Stays;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ended::Gone
}

fn terminate(pid: u32) {
    #[cfg(unix)]
    unsafe {
        libc::kill(pid as libc::pid_t, libc::SIGTERM);
    }
    #[cfg(not(unix))]
    let _ = pid;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_runs_beside_the_desktop_app_is_left_alone() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(is_desktop(&[]));
        assert!(is_desktop(&args(&["--autostart"])));
        assert!(!is_desktop(&args(&["--agent"])));
        assert!(!is_desktop(&args(&["--handheld"])));
        assert!(!is_desktop(&args(&["--prompt", "/tmp/q.json"])));
        assert!(!is_desktop(&args(&["--uninstall"])));
    }

    #[test]
    fn builds_are_told_apart_by_what_the_program_holds() {
        let tmp = tempfile::tempdir().unwrap();
        let file = |name: &str, bytes: &[u8]| {
            let p = tmp.path().join(name);
            std::fs::write(&p, bytes).unwrap();
            p
        };
        let mut big = vec![7u8; (1 << 20) + 5];
        let a = file("a", &big);
        let same = file("same", &big);
        *big.last_mut().unwrap() = 8;
        let other = file("other", &big);
        assert_eq!(same_bytes(&a, &same), Some(true));
        assert_eq!(same_bytes(&a, &other), Some(false));
        assert_eq!(same_bytes(&a, &file("short", b"x")), Some(false));
        assert_eq!(same_bytes(&a, &tmp.path().join("gone")), None, "not known: it isn't ended");
    }

    /// Copies of `sleep`, started as the app is.
    #[cfg(target_os = "linux")]
    mod on_linux {
        use super::*;
        use std::os::unix::fs::PermissionsExt;
        use std::process::{Child, Command};

        struct Running(Child);
        impl Drop for Running {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }

        /// A `sleep` of another name, so that nothing else is found.
        fn program(dir: &Path, name: &str) -> PathBuf {
            let p = dir.join(name);
            std::fs::copy("/bin/sleep", &p).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            p
        }

        fn start(exe: &Path, appimage: Option<&str>) -> Running {
            let mut cmd = Command::new(exe);
            cmd.arg("30").env_remove("APPIMAGE");
            if let Some(a) = appimage {
                cmd.env("APPIMAGE", a);
            }
            // A test beside this one may be starting a program while the copy
            // was still open for writing.
            loop {
                match cmd.spawn() {
                    Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy => std::thread::sleep(Duration::from_millis(20)),
                    child => return Running(child.unwrap()),
                }
            }
        }

        #[test]
        fn only_another_build_from_an_appimage_is_found() {
            let tmp = tempfile::tempdir().unwrap();
            // Named as this test program, which stands in for the new copy.
            let name = std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().into_owned();
            let exe = program(tmp.path(), &name);
            let (old, not_appimage) = (start(&exe, Some("/home/deck/Old.AppImage")), start(&exe, None));
            let unrelated = start(&program(tmp.path(), "something-else"), Some("/home/deck/Other.AppImage"));
            // Until they run their own program, they are this one's copy.
            std::thread::sleep(Duration::from_millis(300));
            let found = others(Path::new("/proc"));
            assert!(found.contains(&old.0.id()));
            assert!(!found.contains(&not_appimage.0.id()), "a build run by hand");
            assert!(!found.contains(&unrelated.0.id()));
            assert!(!found.contains(&std::process::id()));
            let proc = Path::new("/proc");
            assert!(another_build(proc, not_appimage.0.id()), "the service is asked about by its process");
            assert!(!another_build(proc, std::process::id()));
            assert!(!another_build(proc, unrelated.0.id()));
        }

        #[test]
        fn only_the_plugins_service_of_this_folder_is_found() {
            let (proc, tmp) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
            let (app, another) = (tmp.path().join("app"), tmp.path().join("another"));
            std::fs::create_dir(&app).unwrap();
            std::fs::create_dir(&another).unwrap();
            std::os::unix::fs::symlink(&app, tmp.path().join("link")).unwrap();
            let process = |pid: u32, args: &[&str], dir: &str| {
                let at = proc.path().join(pid.to_string());
                std::fs::create_dir(&at).unwrap();
                std::fs::write(at.join("cmdline"), args.join("\0") + "\0").unwrap();
                std::fs::write(at.join("environ"), format!("HOME=/root\0APPDIR={}\0", tmp.path().join(dir).display())).unwrap();
            };
            process(11, &["ludonimbus-app", "--agent", "--parent", "7"], "app");
            process(12, &["/opt/x/app/usr/bin/ludonimbus-app", "--agent", "--parent", "7"], "link");
            process(13, &["ludonimbus-app", "--agent", "--parent", "7"], "another");
            process(14, &["ludonimbus-app", "--agent", "--parent", "7"], "nowhere");
            process(15, &["ludonimbus-app", "--agent"], "app");
            process(16, &["ludonimbus-app", "--handheld"], "app");
            process(17, &["/bin/sh", "ludonimbus-open", "--agent", "--parent", "7"], "app");
            let mut found = plugins_services(proc.path(), &app);
            found.sort();
            assert_eq!(found, [11, 12]);
        }

        #[test]
        fn it_is_ended_once_it_is_not_syncing() {
            let tmp = tempfile::tempdir().unwrap();
            let locks = tmp.path().join("locks");
            std::fs::create_dir_all(&locks).unwrap();
            let mut old = start(&program(tmp.path(), "old"), None);
            let pid = old.0.id();
            let lock = locks.join("sync-a-game.lock");
            let held = |pid: u32| serde_json::json!({ "pid": pid, "started": process::started(pid), "long": true, "token": "t", "guarded": true }).to_string();
            std::fs::write(&lock, held(pid)).unwrap();
            let short = Duration::from_millis(300);
            assert_eq!(end(pid, &locks, short, short), Ended::Syncing);
            assert!(old.0.try_wait().unwrap().is_none(), "a sync isn't cut off");
            // The lock of another process is none of its business.
            std::fs::write(&lock, held(std::process::id())).unwrap();
            // `pid_alive` is false for a zombie, so the parent here needn't wait.
            assert_eq!(end(pid, &locks, short, Duration::from_secs(5)), Ended::Gone);
            assert!(old.0.wait().is_ok_and(|s| !s.success()));
            assert_eq!(end(pid, &locks, short, short), Ended::Gone, "gone already");
        }
    }
}
