//! Updating and ending Ludonimbus in DroidDeck (Android). DroidDeck imports an
//! AppImage by unpacking it into a folder of its own, and starts it from there:
//!
//! ```text
//! /opt/appimages/user/ludonimbus/
//!   app/AppRun, app/usr/…                     the unpacked AppImage
//!   name, icon.png, arch …                    what its list shows and starts
//!   github-repo, github-tag, github-asset …   the release it came from
//! ```
//!
//! So there is no AppImage file for the app's updater to replace: it would
//! write the whole new one over the program in `app/usr/bin`. An update goes
//! in here the way DroidDeck's own list puts one in ([`replace`]): unpacked,
//! then in the place of what is in `app`. What DroidDeck keeps beside `app`
//! stays, and with it the entry in its list and Ludonimbus's Steam shortcut.
//! Versions up to 1.1.1 do write over the program: what they get for that is
//! in [`crate::old_update`].
//!
//! The app then goes on as the new version in the same process
//! ([`start_over`]): DroidDeck ends the session of an app it started, and
//! Steam a game, once its process is gone. So does the background service,
//! which the Decky plugin runs (DroidDeck has no systemd), by itself
//! ([`Own`]), also after DroidDeck's list replaced it.
//!
//! And when it ends, what Steam waits for has to end with it ([`end_starter`]).

use crate::paths;
use anyhow::{anyhow, bail, Context, Result};
use std::io::Read;
use std::path::{Path, PathBuf};

/// DroidDeck's tool for x86 programs; it unpacks AppImages too.
const TOOL: &str = "/usr/local/bin/droiddeck-fex";

/// Where an update is unpacked, beside `app`: the same disk, so that putting
/// it in place is a rename.
const WORK: &str = ".ludonimbus-update";

/// What an update takes besides the version that stays until it is in place:
/// the AppImage, and that unpacked (about three times its size).
const SPACE: u64 = 4;

/// Unpacks `image.AppImage` in the folder `$1` into `app` there: with its own
/// runtime, or with DroidDeck's tool `$2`, which goes first for an x86 one
/// (`$3`). From inside the folder, as DroidDeck does it: the runtime is a
/// static program, and where DroidDeck runs its Linux without proot those
/// know no other way to it.
const UNPACK: &str = r#"
cd "$1" || exit 1
tool=$2
own() { ./image.AppImage --appimage-extract; }
theirs() { [ -x "$tool" ] && "$tool" extract ./image.AppImage; }
try() { rm -rf squashfs-root AppDir; "$1" >/dev/null && [ -e squashfs-root/AppRun ]; }
if [ "$3" = x86_64 ]; then try theirs || try own; else try own || try theirs; fi || exit 1
# Some runtimes unpack into AppDir, with squashfs-root a link to it.
mv "$(readlink -f squashfs-root)" app
"#;

/// The folder DroidDeck keeps this running copy in. `None` elsewhere, and
/// where nothing can be put into it.
pub fn home() -> Option<PathBuf> {
    if !crate::handheld::droiddeck() {
        return None;
    }
    home_of(&std::env::current_exe().ok()?).filter(|home| crate::decky::writable(home))
}

pub(crate) fn home_of(exe: &Path) -> Option<PathBuf> {
    let run = paths::unpacked(exe)?;
    let app = run.parent().filter(|d| d.file_name().is_some_and(|n| n == "app"))?;
    Some(app.parent()?.to_path_buf())
}

/// Put the AppImage `image`, `size` bytes (its signature was checked), in
/// the place of the unpacked one in `home`. Until it is all there the old one
/// stays: a full disk or an AppImage that can't be unpacked changes nothing.
pub fn replace(home: &Path, image: impl Read, size: u64) -> Result<()> {
    replace_but(home, image, size, None)
}

/// [`replace`], but what is in `app` under a name that starts with `keep`
/// stays there.
pub(crate) fn replace_but(home: &Path, image: impl Read, size: u64, keep: Option<&str>) -> Result<()> {
    if let Some(free) = free_space(home) {
        let need = size * SPACE;
        if free < need {
            bail!(crate::tr!("空间不够：还需要 {} MB", "Not enough space: {} MB more needed", (need - free) / 1_000_000 + 1));
        }
    }
    let work = home.join(WORK);
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).with_context(|| work.display().to_string())?;
    let done = put_in(home, &work, image, keep);
    let _ = std::fs::remove_dir_all(&work);
    done
}

/// What this user may still write on the disk `dir` is on.
#[cfg(unix)]
fn free_space(dir: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
    let mut s = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: `path` ends with a zero byte, and `s` is read only after the call filled it in.
    let s = unsafe {
        if libc::statvfs(path.as_ptr(), s.as_mut_ptr()) != 0 {
            return None;
        }
        s.assume_init()
    };
    Some(s.f_bavail as u64 * s.f_frsize as u64)
}

#[cfg(not(unix))]
fn free_space(_: &Path) -> Option<u64> {
    None
}

fn put_in(home: &Path, work: &Path, mut image: impl Read, keep: Option<&str>) -> Result<()> {
    let file = work.join("image.AppImage");
    std::fs::File::create(&file).and_then(|mut f| std::io::copy(&mut image, &mut f)).with_context(|| file.display().to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755))?;
    }
    let out = paths::host_command("sh").args(["-c", UNPACK, "sh"]).arg(work).args([TOOL, std::env::consts::ARCH]).output().context("sh")?;
    let fresh = work.join("app");
    if !out.status.success() || !fresh.join("AppRun").exists() {
        let said = String::from_utf8_lossy(&out.stderr);
        let last = said.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or_default();
        return Err(anyhow!(crate::tr!("新版本解不开：{}", "The new version couldn't be unpacked: {}", last)));
    }
    let app = home.join("app");
    swap(&app, &fresh, &work.join("old"), keep).with_context(|| app.display().to_string())
}

/// What is in `fresh` takes the place of what is in `app`, which goes to
/// `old`, except what has a name that starts with `keep`. One after the
/// other, each a rename; when one fails, all go back. The folder `app` itself
/// stays: DroidDeck's script works in it, and looks for programs that run
/// from it ([`crate::old_update`]).
fn swap(app: &Path, fresh: &Path, old: &Path, keep: Option<&str>) -> std::io::Result<()> {
    let names = |dir: &Path| std::fs::read_dir(dir)?.map(|e| Ok(e?.file_name())).collect::<std::io::Result<Vec<_>>>();
    std::fs::create_dir(old)?;
    let mut moved = Vec::new();
    let mut go = |from: PathBuf, to: PathBuf| std::fs::rename(&from, &to).map(|()| moved.push((from, to)));
    let done = (|| {
        let new = names(fresh)?;
        for name in &new {
            // Links count as well, wherever they lead.
            if app.join(name).symlink_metadata().is_ok() {
                go(app.join(name), old.join(name))?;
            }
            go(fresh.join(name), app.join(name))?;
        }
        for name in names(app)?.iter().filter(|n| !new.contains(n) && keep.is_none_or(|k| !n.to_string_lossy().starts_with(k))) {
            go(app.join(name), old.join(name))?;
        }
        Ok(())
    })();
    if done.is_err() {
        for (from, to) in moved.iter().rev() {
            let _ = std::fs::rename(to, from);
        }
    }
    done
}

/// DroidDeck's list updates what came from a GitHub release by what it noted
/// of it: note the release that is there now. Not when the AppImage was
/// imported as a file: DroidDeck knows no release of that.
pub fn note_release(home: &Path, version: &str, asset: &str) {
    if !home.join("github-repo").is_file() {
        return;
    }
    let mut notes = vec![("github-tag", format!("v{version}"))];
    if !asset.is_empty() {
        notes.push(("github-asset", asset.to_string()));
    }
    for (name, text) in notes {
        if let Err(e) = std::fs::write(home.join(name), text) {
            crate::logger::log("updater", format!("DroidDeck's {name}: {e}"));
        }
    }
    // When that one was published isn't known: without it DroidDeck goes by the tag.
    let _ = std::fs::remove_file(home.join("github-published"));
}

/// The program this process runs, in the folder DroidDeck unpacked it into:
/// whether it is still the one that is there.
pub struct Own {
    home: PathBuf,
    exe: PathBuf,
    id: (u64, u64),
}

impl Own {
    /// `None` outside DroidDeck.
    pub fn look() -> Option<Own> {
        if !crate::handheld::droiddeck() {
            return None;
        }
        Own::of(std::env::current_exe().ok()?)
    }

    fn of(exe: PathBuf) -> Option<Own> {
        Some(Own { home: home_of(&exe)?, id: file_id(&exe)?, exe })
    }

    /// Another version took its place. Not while it is gone: DroidDeck
    /// deletes the old one before it puts the new one there.
    pub fn replaced(&self) -> bool {
        file_id(&self.exe).is_some_and(|id| id != self.id)
    }

    /// See [`start_over`].
    pub fn start_over(&self) -> anyhow::Error {
        start_over(&self.home)
    }
}

#[cfg(unix)]
fn file_id(file: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(file).ok().map(|m| (m.dev(), m.ino()))
}

#[cfg(not(unix))]
fn file_id(_: &Path) -> Option<(u64, u64)> {
    None
}

/// Go on as the program that is in `home` now, with the arguments this one
/// was started with, in this same process: what started it sees it running
/// on. Comes back only when that didn't work, with why.
///
/// `home` is from before the update ([`home`], [`Own`]): this process's own
/// program is gone by now, and the system names the place it was last in.
pub fn start_over(home: &Path) -> anyhow::Error {
    let app = home.join("app");
    // AppRun, not the program: WebKit finds its own programs only that way.
    let mut cmd = paths::host_command(app.join("AppRun"));
    // From there, as DroidDeck's script does it: AppRun went into the old
    // version's `usr`, which is gone.
    paths::start_in(cmd.args(std::env::args_os().skip(1)), &app);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        anyhow!(cmd.exec())
    }
    #[cfg(not(unix))]
    anyhow!("not on this system")
}

/// The script DroidDeck starts an imported AppImage with.
#[cfg(target_os = "linux")]
const STARTER: &str = "droiddeck-appimage-run";

/// Ludonimbus is about to end and Steam had started it: the script between
/// the two has to end as well. It waits until nothing runs from Ludonimbus's
/// folder any more, and the background service does for as long as Steam:
/// Steam would show Ludonimbus as running until it is closed itself, and the
/// script go through all processes every other second.
///
/// Not when DroidDeck's list started it: the script is what the session
/// waits for then, and no background service runs without Steam.
pub fn end_starter() {
    #[cfg(target_os = "linux")]
    if crate::handheld::droiddeck() && from_steam() {
        let proc = Path::new("/proc");
        let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
        if let Some(pid) = starter_of(proc, std::process::id()).or_else(|| starter_with(proc, &home()?, &args)) {
            end_waiting(pid);
        }
    }
}

/// Ends the script `pid` a moment from now, when this process is gone: it
/// first notes how the app ended and puts its temporary file away.
#[cfg(target_os = "linux")]
fn end_waiting(pid: u32) {
    const END: &str = r#"sleep 1; grep -qs "$2" "/proc/$1/cmdline" && kill "$1""#;
    if let Err(e) = paths::host_command("sh").args(["-c", END, "sh"]).arg(pid.to_string()).arg(STARTER).spawn() {
        crate::logger::log("app", format!("{STARTER}: {e}"));
    }
}

/// Steam sets it for what it starts.
#[cfg(target_os = "linux")]
fn from_steam() -> bool {
    std::env::var_os("SteamGameId").is_some_and(|id| !id.is_empty())
}

/// The arguments of the process `pid` after DroidDeck's script, if it runs that:
/// `/bin/bash /usr/local/bin/droiddeck-appimage-run <folder> …`
#[cfg(target_os = "linux")]
fn starter_args(proc: &Path, pid: u32) -> Option<Vec<String>> {
    let args = std::fs::read(proc.join(pid.to_string()).join("cmdline")).ok()?;
    // Each ends with a zero byte.
    let args: Vec<String> = args.strip_suffix(&[0])?.split(|b| *b == 0).map(|a| String::from_utf8_lossy(a).into_owned()).collect();
    let at = args.iter().take(2).position(|a| Path::new(a).file_name().is_some_and(|n| n == STARTER))?;
    Some(args[at + 1..].to_vec())
}

/// The script that started what is in `home` with these arguments, whatever
/// it is above: after an update from a version that ended instead of going on
/// as the new one ([`crate::old_update`]), it isn't above this process any
/// more. An x86 build's background service has one as well, with its own.
#[cfg(target_os = "linux")]
fn starter_with(proc: &Path, home: &Path, args: &[String]) -> Option<u32> {
    let mut pids = std::fs::read_dir(proc).ok()?.flatten().filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok());
    pids.find(|pid| starter_args(proc, *pid).is_some_and(|all| all.split_first().is_some_and(|(dir, rest)| Path::new(dir) == home && rest == args)))
}

/// The closest of the processes above `pid` that is DroidDeck's script.
#[cfg(target_os = "linux")]
fn starter_of(proc: &Path, pid: u32) -> Option<u32> {
    let mut at = pid;
    // DroidDeck's own helpers may be between the two.
    for _ in 0..8 {
        let stat = std::fs::read_to_string(proc.join(at.to_string()).join("stat")).ok()?;
        // `pid (name) S ppid …`; the name may hold spaces and parentheses.
        at = stat[stat.rfind(')')? + 1..].split_whitespace().nth(1)?.parse().ok().filter(|p| *p > 1)?;
        if starter_args(proc, at).is_some() {
            return Some(at);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_droiddeck_keeps_it_in() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("ludonimbus-1-2-0");
        let bin = home.join("app").join("usr").join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let exe = bin.join("ludonimbus-app");
        assert_eq!(home_of(&exe), None, "no AppRun: not an unpacked AppImage");
        std::fs::write(home.join("app").join("AppRun"), b"").unwrap();
        assert_eq!(home_of(&exe), Some(home));
        // Unpacked by hand (squashfs-root): not DroidDeck's.
        let other = tmp.path().join("squashfs-root");
        std::fs::create_dir_all(other.join("usr").join("bin")).unwrap();
        std::fs::write(other.join("AppRun"), b"").unwrap();
        assert_eq!(home_of(&other.join("usr").join("bin").join("ludonimbus-app")), None);
    }

    #[test]
    fn what_droiddecks_list_knows_follows() {
        let tmp = tempfile::tempdir().unwrap();
        let read = |name: &str| std::fs::read_to_string(tmp.path().join(name)).ok();
        // Imported as a file: nothing to keep up.
        note_release(tmp.path(), "1.2.1", "Ludonimbus-1.2.1-aarch64.AppImage");
        assert_eq!(read("github-tag"), None);
        for (name, text) in [("github-repo", "Shupian0510/Ludonimbus"), ("github-tag", "v1.2.0"), ("github-published", "2026-12-12T00:00:00Z")] {
            std::fs::write(tmp.path().join(name), text).unwrap();
        }
        note_release(tmp.path(), "1.2.1", "Ludonimbus-1.2.1-aarch64.AppImage");
        assert_eq!(read("github-tag").as_deref(), Some("v1.2.1"));
        assert_eq!(read("github-asset").as_deref(), Some("Ludonimbus-1.2.1-aarch64.AppImage"));
        assert_eq!(read("github-published"), None);
        assert_eq!(read("github-repo").as_deref(), Some("Shupian0510/Ludonimbus"));
    }

    #[cfg(target_os = "linux")]
    fn put(home: &Path, image: &[u8]) -> Result<()> {
        replace(home, image, image.len() as u64)
    }

    /// An "AppImage" that unpacks what `script` makes in the folder it runs in.
    #[cfg(target_os = "linux")]
    fn image(script: &str) -> Vec<u8> {
        format!("#!/bin/sh\n[ \"$1\" = --appimage-extract ] || exit 9\n{script}\n").into_bytes()
    }

    /// DroidDeck's folder of an imported version 1.
    #[cfg(target_os = "linux")]
    fn imported() -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        let bin = tmp.path().join("app").join("usr").join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(tmp.path().join("app").join("AppRun"), b"one").unwrap();
        std::fs::write(bin.join("ludonimbus-app"), b"1").unwrap();
        std::fs::write(bin.join("only-in-one"), b"").unwrap();
        std::fs::write(tmp.path().join("name"), b"Ludonimbus").unwrap();
        tmp
    }

    #[cfg(target_os = "linux")]
    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_update_takes_the_place_of_the_unpacked_one() {
        let tmp = imported();
        let home = tmp.path();
        let own = Own::of(home.join("app").join("usr").join("bin").join("ludonimbus-app")).unwrap();
        assert!(!own.replaced());
        assert_eq!(own.home, home);
        let folder = file_id(&home.join("app"));
        put(home, &image("mkdir -p squashfs-root/usr/bin; printf two > squashfs-root/AppRun; printf 2 > squashfs-root/usr/bin/ludonimbus-app")).unwrap();
        assert_eq!(std::fs::read(home.join("app").join("AppRun")).unwrap(), b"two");
        assert!(!home.join("app").join("usr").join("bin").join("only-in-one").exists(), "nothing of the old one is left in it");
        assert_eq!(names(home), ["app", "name"], "and nothing beside it");
        assert!(own.replaced());
        assert_eq!(file_id(&home.join("app")), folder, "what works in the folder goes on in it");
        // A runtime that unpacks into AppDir, with a link to it; what is to
        // stay does, and a link that leads nowhere doesn't.
        std::fs::write(home.join("app").join(".stays"), b"").unwrap();
        std::os::unix::fs::symlink("nowhere", home.join("app").join(".DirIcon")).unwrap();
        let three = image("mkdir AppDir; printf three > AppDir/AppRun; ln -s new.png AppDir/.DirIcon; ln -s AppDir squashfs-root");
        replace_but(home, &three[..], three.len() as u64, Some(".stays")).unwrap();
        assert_eq!(std::fs::read(home.join("app").join("AppRun")).unwrap(), b"three");
        assert_eq!(names(&home.join("app")), [".DirIcon", ".stays", "AppRun"]);
        assert_eq!(std::fs::read_link(home.join("app").join(".DirIcon")).unwrap(), Path::new("new.png"));
        assert!(std::fs::symlink_metadata(home.join("app")).unwrap().is_dir());
        // While DroidDeck's list puts one in there is none for a moment.
        std::fs::remove_dir_all(home.join("app")).unwrap();
        assert!(!own.replaced());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_script_that_started_it() {
        let proc = tempfile::tempdir().unwrap();
        let process = |pid: u32, parent: u32, args: &[&str]| {
            let dir = proc.path().join(pid.to_string());
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("stat"), format!("{pid} (a (b) c) S {parent} {pid} 1 0 -1")).unwrap();
            std::fs::write(dir.join("cmdline"), args.join("\0") + "\0").unwrap();
        };
        let script = "/usr/local/bin/droiddeck-appimage-run";
        process(10, 1, &["/steam/reaper", "SteamLaunch", "--", script, "/opt/appimages/user/x"]);
        process(11, 10, &["/bin/bash", script, "/opt/appimages/user/x", "--handheld"]);
        process(12, 11, &["/bin/bash", "/usr/local/bin/droiddeck-game-gpu", "--", "/opt/appimages/user/x/app/AppRun"]);
        process(13, 12, &["ludonimbus-app", "--handheld"]);
        assert_eq!(starter_of(proc.path(), 13), Some(11), "the script, not what names it in its arguments");
        // The background service: the Decky plugin starts that one.
        process(20, 1, &["python3", "/root/homebrew/plugins/Ludonimbus/main.py"]);
        process(21, 20, &["ludonimbus-app", "--agent"]);
        assert_eq!(starter_of(proc.path(), 21), None);
        // After an update from a version that ended: no longer above it.
        process(30, 10, &["ludonimbus-app", "--handheld"]);
        assert_eq!(starter_of(proc.path(), 30), None);
        process(9, 1, &["/bin/bash", script, "/opt/appimages/user/x", "--agent", "--parent", "20"]);
        process(8, 1, &["/bin/bash", script, "/opt/appimages/user/y"]);
        let with = |home: &str, args: &[&str]| starter_with(proc.path(), Path::new(home), &args.iter().map(|a| a.to_string()).collect::<Vec<_>>());
        assert_eq!(with("/opt/appimages/user/x", &["--handheld"]), Some(11));
        assert_eq!(with("/opt/appimages/user/y", &[]), Some(8));
        assert_eq!(with("/opt/appimages/user/y", &["--handheld"]), None, "another app's");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_script_ends_when_it_only_waits() {
        let tmp = tempfile::tempdir().unwrap();
        let start = |name: &str| {
            let file = tmp.path().join(name);
            std::fs::write(&file, "while :; do sleep 0.1; done").unwrap();
            std::process::Command::new("sh").arg(&file).spawn().unwrap()
        };
        let (mut script, mut other) = (start(STARTER), start("something-else"));
        end_waiting(script.id());
        end_waiting(other.id());
        let from = std::time::Instant::now();
        while script.try_wait().unwrap().is_none() {
            assert!(from.elapsed().as_secs() < 20, "still there");
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(from.elapsed().as_millis() > 500, "not at once");
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert!(other.try_wait().unwrap().is_none(), "what has its number by then stays");
        other.kill().unwrap();
        let _ = other.wait();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn one_that_cant_be_unpacked_changes_nothing() {
        let tmp = imported();
        let home = tmp.path();
        let e = put(home, &image("mkdir squashfs-root; echo 'No space left on device' >&2; exit 1")).unwrap_err();
        assert!(e.to_string().contains("No space left on device"), "{e:#}");
        assert!(put(home, &image("mkdir squashfs-root")).is_err(), "nothing to start in it");
        assert!(put(home, b"not an AppImage").is_err());
        assert_eq!(std::fs::read(home.join("app").join("AppRun")).unwrap(), b"one");
        assert_eq!(names(home), ["app", "name"]);
    }

    /// The last thing to go can't: all of it goes back to where it was.
    #[cfg(target_os = "linux")]
    #[test]
    fn half_an_update_is_taken_back() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = imported();
        let app = tmp.path().join("app");
        let stuck = app.join("stuck");
        std::fs::create_dir(&stuck).unwrap();
        std::fs::set_permissions(&stuck, std::fs::Permissions::from_mode(0o555)).unwrap();
        let before = names(&app);
        let two = image("mkdir -p squashfs-root/usr/bin; printf two > squashfs-root/AppRun; printf 2 > squashfs-root/usr/bin/ludonimbus-app; touch squashfs-root/only-in-two");
        // Nothing holds root up.
        if unsafe { libc::geteuid() } != 0 {
            assert!(put(tmp.path(), &two).is_err());
            assert_eq!(names(&app), before);
            assert_eq!(std::fs::read(app.join("AppRun")).unwrap(), b"one");
            assert_eq!(std::fs::read(app.join("usr").join("bin").join("ludonimbus-app")).unwrap(), b"1");
        }
        std::fs::set_permissions(&stuck, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}
