//! The program as it is built, with an AppImage behind it, where versions up
//! to 1.1.1 write what they downloaded, and started as they start it.
#![cfg(target_os = "linux")]

use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// An "AppImage": a script. It unpacks itself into what DroidDeck starts, an
/// AppRun that takes a moment before the program runs; opened as a file it
/// is the new version already. `$SAID` gets how it was started.
const IMAGE: &str = r#"#!/bin/sh
if [ "$1" = --appimage-extract ]; then
  [ -z "$FULL" ] || { echo "No space left on device" >&2; exit 1; }
  [ -z "$TIGHT" ] || [ ! -e ../app/usr/lib ] || { echo "No space left on device" >&2; exit 1; }
  sleep 0.3
  mkdir -p squashfs-root/usr/bin
  cp /bin/sleep squashfs-root/usr/bin/ludonimbus-app
  cat > squashfs-root/AppRun <<'END'
#!/bin/sh
echo "unpacked: $*" >> "$SAID"
[ "$(pwd)" = "$(dirname "$0")" ] || echo "from $(pwd), not its own folder" >> "$SAID"
sleep 0.3
exec "$(dirname "$0")/usr/bin/ludonimbus-app" 1
END
  chmod +x squashfs-root/AppRun
  exit 0
fi
echo "a file: $*" >> "$SAID"
"#;

/// Python, which draws the window that says what goes on: its text, what its
/// button says, and when its input ended.
const PYTHON: &str = r#"#!/bin/sh
shift 3
echo "window: $1|$2" >> "$SAID"
exec 3<&0
[ -n "$2" ] || { cat <&3 > /dev/null; echo "the window closes" >> "$SAID"; } &
"#;

struct Bench(tempfile::TempDir);

impl Bench {
    fn new() -> Bench {
        let b = Bench(tempfile::tempdir().unwrap());
        std::fs::write(b.path("new.AppImage"), IMAGE).unwrap();
        b.program("python3", PYTHON);
        std::fs::create_dir(b.path("data")).unwrap();
        std::fs::write(b.path("data/config.json"), r#"{"language": "en"}"#).unwrap();
        b
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    /// What an older version downloads, written where it writes it.
    fn downloaded(&self, to: &Path) {
        let done = Command::new(env!("CARGO_BIN_EXE_ludonimbus-old-update")).arg("--pack").arg(self.path("new.AppImage")).arg(to).status().unwrap();
        assert!(done.success());
        std::fs::set_permissions(to, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// DroidDeck's folder of an older version that just updated itself.
    fn droiddeck(&self) -> PathBuf {
        let app = self.path("opt/appimages/user/ludonimbus/app");
        std::fs::create_dir_all(app.join("usr/bin")).unwrap();
        std::fs::create_dir_all(app.join("usr/lib")).unwrap();
        std::fs::write(app.join("usr/lib/old.so"), "old").unwrap();
        std::fs::write(app.join("AppRun"), "old").unwrap();
        for (name, text) in [("name", "Ludonimbus"), ("github-repo", "Shupian0510/Ludonimbus"), ("github-tag", "v1.1.1")] {
            std::fs::write(app.with_file_name(name), text).unwrap();
        }
        self.downloaded(&app.join("usr/bin/ludonimbus-app"));
        app
    }

    /// A program of the system's that only says what it was started with,
    /// and then does `more`.
    fn system(&self, name: &str, more: &str) {
        self.program(name, &format!("#!/bin/sh\necho \"{name}: $*\" >> \"$SAID\"\n{more}\n"));
    }

    fn program(&self, name: &str, script: &str) {
        let file = self.path("bin").join(name);
        std::fs::create_dir_all(self.path("bin")).unwrap();
        std::fs::write(&file, script).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn start(&self, program: &Path, args: &[&str], env: &[(&str, &str)]) -> Child {
        let mut cmd = Command::new(program);
        // AppRun went into its folder, and that is gone with the old version.
        ludonimbus_core::paths::start_in(&mut cmd, program.parent().unwrap());
        cmd.args(args).env("SAID", self.path("said")).env("LUDONIMBUS_HOME", self.path("data")).env("HOME", self.0.path()).stdin(Stdio::null());
        cmd.env("PATH", format!("{}:/usr/bin:/bin", self.path("bin").display())).env_remove("DBUS_SESSION_BUS_ADDRESS");
        // No window on the screen of who runs the tests.
        cmd.env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY");
        // A test beside this one may be starting a program while the file was still open for writing.
        loop {
            match cmd.envs(env.iter().copied()).spawn() {
                Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy => std::thread::sleep(Duration::from_millis(20)),
                child => return child.unwrap(),
            }
        }
    }

    /// Without the window that says what goes on ([`Bench::windows`]).
    fn said(&self) -> Vec<String> {
        let mut lines = self.lines();
        lines.retain(|l| !l.contains("window"));
        lines.sort();
        lines
    }

    fn windows(&self) -> Vec<String> {
        // The last one to say something is a process of its own.
        let start = Instant::now();
        loop {
            let mut lines = self.lines();
            lines.retain(|l| l.contains("window"));
            if lines.last().is_some_and(|l| !l.ends_with('|')) || start.elapsed() > Duration::from_secs(5) {
                return lines;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn lines(&self) -> Vec<String> {
        std::fs::read_to_string(self.path("said")).unwrap_or_default().lines().map(str::to_string).collect()
    }
}

/// What the window says while the new version is put in, and that it closes.
fn updating() -> [String; 2] {
    [format!("window: Updating Ludonimbus to {}…|", env!("CARGO_PKG_VERSION")), "the window closes".into()]
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}

/// The processes that run a program from `dir`, the way DroidDeck's script looks for them.
fn run_from(dir: &Path) -> Vec<(i32, PathBuf)> {
    let pids = std::fs::read_dir("/proc").unwrap().flatten().filter_map(|e| e.file_name().to_str()?.parse::<i32>().ok());
    pids.filter_map(|pid| Some((pid, std::fs::read_link(format!("/proc/{pid}/exe")).ok()?))).filter(|(_, exe)| exe.starts_with(dir)).collect()
}

/// DroidDeck's script lists all processes, goes through them one after the
/// other, and ends the session when none of them runs from its folder `dir`.
/// However slow it is at that, it finds `child` there, until that has ended.
fn always_there(child: &Child, dir: &Path) -> JoinHandle<()> {
    let (exe, dir) = (format!("/proc/{}/exe", child.id()), dir.to_path_buf());
    std::thread::spawn(move || {
        let mut looks = 0;
        while let Ok(exe) = std::fs::read_link(&exe) {
            assert!(exe.starts_with(&dir), "look {looks}: {}", exe.display());
            looks += 1;
        }
        assert!(looks > 100);
    })
}

#[test]
fn an_appimage_file() {
    let b = Bench::new();
    let file = b.path("Ludonimbus.AppImage");
    b.downloaded(&file);
    // Twice at once: the window, and systemd the background service.
    let both = [b.start(&file, &["--agent"], &[]), b.start(&file, &["--handheld", "two words"], &[])];
    for mut child in both {
        assert!(child.wait().unwrap().success());
    }
    assert_eq!(b.said(), ["a file: --agent", "a file: --handheld two words"]);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), IMAGE, "the AppImage, and nothing else");
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o755);
    assert_eq!(names(b.0.path()).iter().filter(|n| n.contains("Ludonimbus.AppImage")).count(), 1, "nothing left beside it");
    assert!(b.path("data/updating").is_file(), "the new version says that it was updated");
}

#[test]
fn unpacked_in_droiddeck() {
    let b = Bench::new();
    let app = b.droiddeck();
    let program = app.join("usr/bin/ludonimbus-app");
    let dir = app.to_str().unwrap().to_string();
    // The old version's background service, as the Decky plugin runs it.
    let mut service = Command::new("/bin/bash");
    let mut service = service.arg0("ludonimbus-app").args(["-c", "sleep 30 & wait", "--agent", "--parent", "1"]).env("APPDIR", &app).spawn().unwrap();
    std::thread::sleep(Duration::from_millis(100));
    let mut child = b.start(&program, &["--handheld"], &[("APPDIR", &dir)]);
    let there = always_there(&child, &app);
    assert!(child.wait().unwrap().success());
    there.join().unwrap();
    assert_eq!(run_from(&app), [], "it ends with the new version, not before it");
    assert!(service.try_wait().unwrap().is_some(), "the plugin starts the new version's");

    assert_eq!(b.said(), ["unpacked: --handheld"]);
    assert_eq!(b.windows(), updating());
    assert_eq!(names(&app), ["AppRun", "usr"]);
    assert_eq!(names(&app.join("usr")), ["bin"], "nothing of the old version");
    assert_eq!(std::fs::read(&program).unwrap(), std::fs::read("/bin/sleep").unwrap());
    let home = app.parent().unwrap();
    assert_eq!(names(home), ["app", "github-asset", "github-repo", "github-tag", "name"]);
    let tag = std::fs::read_to_string(home.join("github-tag")).unwrap();
    assert_eq!(tag, format!("v{}", env!("CARGO_PKG_VERSION")));
    assert!(b.path("data/updating").is_file());
}

/// The Decky plugin may start the background service while the new version
/// is being put in, with the same file; whichever of the two does it.
#[test]
fn twice_at_once_in_droiddeck() {
    let (window, service): (&[&str], &[&str]) = (&["--handheld"], &["--agent", "--parent", "1"]);
    for first in [window, service] {
        let b = Bench::new();
        let app = b.droiddeck();
        let program = app.join("usr/bin/ludonimbus-app");
        let then = if first == window { service } else { window };
        let mut there = None;
        let both = [first, then].map(|args| {
            let child = b.start(&program, args, &[]);
            if args == window {
                there = Some(always_there(&child, &app));
            }
            std::thread::sleep(Duration::from_millis(100));
            child
        });
        for mut child in both {
            assert!(child.wait().unwrap().success());
        }
        there.unwrap().join().unwrap();
        assert_eq!(b.said(), ["unpacked: --agent --parent 1", "unpacked: --handheld"]);
        assert_eq!(b.windows(), updating(), "not for the background service");
        assert_eq!(names(&app), ["AppRun", "usr"]);
        assert_eq!(names(&app.join("usr")), ["bin"]);
    }
}

/// Where the session has no bus, DroidDeck's script starts Ludonimbus with
/// one of its own, which ends with the old version: the new one gets another.
#[test]
fn a_session_bus_that_ended() {
    let b = Bench::new();
    let app = b.droiddeck();
    b.system("dbus-run-session", "[ -z \"$DBUS_SESSION_BUS_ADDRESS\" ] && shift && exec \"$@\"");
    let (there, gone) = (b.path("there"), b.path("gone"));
    let _bus = std::os::unix::net::UnixListener::bind(&there).unwrap();
    let address = |at: &Path| format!("unix:path={},guid=0123456789abcdef", at.display());

    let mut child = b.start(&app.join("usr/bin/ludonimbus-app"), &["two words"], &[("DBUS_SESSION_BUS_ADDRESS", &address(&gone))]);
    assert!(child.wait().unwrap().success());
    assert_eq!(b.said(), [format!("dbus-run-session: -- {}/AppRun two words", app.display()), "unpacked: two words".into()]);

    std::fs::remove_file(b.path("said")).unwrap();
    b.downloaded(&app.join("usr/bin/ludonimbus-app"));
    let mut child = b.start(&app.join("usr/bin/ludonimbus-app"), &[], &[("DBUS_SESSION_BUS_ADDRESS", &address(&there))]);
    assert!(child.wait().unwrap().success());
    assert_eq!(b.said(), ["unpacked: "], "the session's own bus goes on");
}

/// The old version's program is gone once this one is there: what is left of
/// that makes room. When the new one still can't be put in, a window says
/// so, and the next start tries again.
#[test]
fn when_the_disk_is_full() {
    let b = Bench::new();
    let app = b.droiddeck();
    b.system("kdialog", "");
    let program = app.join("usr/bin/ludonimbus-app");
    let carried = std::fs::metadata(&program).unwrap().len();
    for args in [&["--agent", "--parent", "1"][..], &[]] {
        let mut child = b.start(&program, args, &[("FULL", "1")]);
        assert!(!child.wait().unwrap().success());
        assert_eq!(std::fs::metadata(&program).unwrap().len(), carried, "still there");
        assert_eq!(std::fs::read_to_string(app.join("AppRun")).unwrap(), "old", "and what starts it");
        assert_eq!(run_from(&app), [], "DroidDeck and Steam see at once that it has ended");
        assert_eq!(names(&app), ["AppRun", "usr"]);
    }
    let said = b.said();
    let shown: Vec<&String> = said.iter().filter(|l| l.starts_with("kdialog: ")).collect();
    assert_eq!(shown.len(), 1, "not for the background service: {said:?}");
    assert!(shown[0].contains("No space left on device"), "{said:?}");

    std::fs::remove_file(b.path("said")).unwrap();
    std::fs::create_dir_all(app.join("usr/lib")).unwrap();
    let mut child = b.start(&program, &[], &[("TIGHT", "1")]);
    assert!(child.wait().unwrap().success());
    assert_eq!(b.said(), ["unpacked: "]);
}

/// Without an AppImage behind it, it changes nothing and doesn't start itself
/// forever. Where the system has neither kdialog nor zenity, its own window says so.
#[test]
fn by_itself() {
    let b = Bench::new();
    let bare = b.path("bare");
    std::fs::copy(env!("CARGO_BIN_EXE_ludonimbus-old-update"), &bare).unwrap();
    let mut child = b.start(&bare, &[], &[("PATH", b.path("bin").to_str().unwrap())]);
    let start = Instant::now();
    while child.try_wait().unwrap().is_none() {
        assert!(start.elapsed() < Duration::from_secs(10), "it goes on and on");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!child.wait().unwrap().success());
    let lines = b.lines();
    assert!(lines[0].ends_with("no AppImage behind it") && lines.last().unwrap().ends_with("|OK"), "{lines:?}");
}
