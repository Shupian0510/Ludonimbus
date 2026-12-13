//! The update versions up to 1.1.1 get on ARM Linux: this program
//! (`crates/old-update`) with the new AppImage behind it, in one file.
//!
//! Those versions know one way to update themselves: they write the file they
//! downloaded over the program that runs, start it and end. For an AppImage
//! that is the AppImage file. In DroidDeck, which keeps Ludonimbus unpacked
//! ([`crate::droiddeck`]), it is `app/usr/bin/ludonimbus-app`, and an
//! AppImage written there doesn't open: it can't mount itself on Android.
//! So what they download is a program that knows both places. It puts the
//! AppImage it carries where that belongs and goes on as the new version
//! ([`run`]): the old version's own update button works.
//!
//! `latest.json` names it as `linux-aarch64`, which is where those versions
//! look; 1.2.0 and later have an entry of their own with the plain AppImage
//! (`scripts/updater-linux.mjs`). `--pack` puts one together.

use crate::{droiddeck, logger, paths, service, takeover};
use anyhow::{anyhow, bail, Context, Result};
use std::ffi::OsString;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::{SocketAddr, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, Stdio};
use std::time::Duration;

/// The end of the file: this, then the size of the AppImage before it, in
/// [`DIGITS`] digits.
const MARK: &[u8] = b"LUDONIMBUS-IMAGE";
const DIGITS: usize = 16;

/// `--pack <AppImage> <file>`: this program with the AppImage behind it.
const PACK_ARG: &str = "--pack";

/// `--hold <file>`: see [`hold`].
const HOLD_ARG: &str = "--hold";

/// The copy of this program that does it, in DroidDeck's folder `app`.
const HOLD: &str = ".ludonimbus-hold";

/// How long it stays once the new version starts: longer than that takes,
/// and than DroidDeck's script takes to look again.
const HOLD_SECS: u64 = 20;

/// A window with a text, for DroidDeck's Linux: without its desktop it has
/// neither kdialog nor zenity, but Python and GTK. The text, then what the
/// button under it says; it closes by itself too, for who has only a
/// controller. Without a button it turns a wheel until its input ends, and a
/// moment longer: the new version's window takes as long to come up.
const WINDOW: &str = r#"
import os, sys, threading
text, button = sys.argv[1:]
if not button and os.fork():
    os._exit(0)
import gi
gi.require_versions({"Gdk": "3.0", "Gtk": "3.0"})
from gi.repository import Gdk, GLib, Gtk
# A line of text: a phone has many pixels on a small screen.
line = max(18, Gdk.Display.get_default().get_monitor(0).get_geometry().height // 36)
look = Gtk.CssProvider()
look.load_from_data(b"""
window { background: #0d1016; }
label, spinner { color: #eef2f7; font-size: %dpx; }
button { background: #1874d8; border: none; box-shadow: none; text-shadow: none; padding: %dpx %dpx; }
""" % (line, line // 3, line * 2))
Gtk.StyleContext.add_provider_for_screen(Gdk.Screen.get_default(), look, Gtk.STYLE_PROVIDER_PRIORITY_USER)
middle = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=line * 3 // 2, margin=line * 2, valign=Gtk.Align.CENTER)
middle.add(Gtk.Label(label=text, wrap=True, width_request=line * 28, max_width_chars=1, justify=Gtk.Justification.CENTER))
if button:
    under = Gtk.Button(label=button, halign=Gtk.Align.CENTER)
    under.connect("clicked", Gtk.main_quit)
    GLib.timeout_add_seconds(120, Gtk.main_quit)
else:
    under = Gtk.Spinner(active=True, width_request=line * 2, height_request=line * 2)
    def wait():
        sys.stdin.read()
        GLib.timeout_add(3000, Gtk.main_quit)
    threading.Thread(target=wait, daemon=True).start()
middle.add(under)
window = Gtk.Window(title="Ludonimbus", default_width=line * 32, default_height=line * 14, window_position=Gtk.WindowPosition.CENTER)
window.connect("destroy", Gtk.main_quit)
window.add(middle)
window.show_all()
Gtk.main()
"#;

/// The program; what it returns is its exit code.
pub fn main() -> i32 {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let is = |i: usize, name: &str| args.get(i).is_some_and(|a| a == name);
    let done = match args.as_slice() {
        [_, image, out] if is(0, PACK_ARG) => pack(Path::new(image), Path::new(out)),
        [_, file] if is(0, HOLD_ARG) => {
            holding(Path::new(file));
            Ok(())
        }
        _ => {
            // The background service has no window.
            let seen = !args.iter().any(|a| a == service::AGENT_ARG);
            let e = run(&args, seen);
            if seen {
                show(&e);
            }
            Err(e)
        }
    };
    match done {
        Ok(()) => 0,
        Err(e) => {
            logger::log("updater", format!("{e:#}"));
            eprintln!("{e:#}");
            1
        }
    }
}

/// Ludonimbus doesn't open: say why, where the system has a program for that.
fn show(e: &anyhow::Error) {
    // Applies the interface language.
    let _ = crate::config::load();
    let text = crate::tr!(
        "Ludonimbus {} 没能装上：{}\n\n再打开一次 Ludonimbus 就会重试。存档和设置都还在。",
        "Ludonimbus {} couldn't be installed: {}\n\nOpen Ludonimbus again to try once more. Your saves and settings are still there.",
        crate::APP_VERSION,
        format!("{e:#}")
    );
    let ask = |program: &str, args: [&str; 3]| {
        let mut cmd = paths::host_command(program);
        cmd.args(args).arg(&text);
        cmd
    };
    let ways = [
        ask("kdialog", ["--title", "Ludonimbus", "--error"]),
        ask("zenity", ["--error", "--title=Ludonimbus", "--text"]),
        window(&text, &crate::tr!("知道了", "OK")),
    ];
    for mut way in ways {
        if way.status().is_ok() {
            break;
        }
    }
}

/// [`WINDOW`]. X first, as Ludonimbus itself: in game mode only that leads to
/// gamescope's screen.
fn window(text: &str, button: &str) -> Command {
    let mut cmd = paths::host_command("python3");
    cmd.args(["-I", "-c", WINDOW, text, button]).env("GDK_BACKEND", "x11,wayland");
    cmd
}

/// Unpacking takes a while on a phone, and the old version's window is
/// closed: one that says what goes on, until what this returns is dropped.
fn please_wait() -> Option<ChildStdin> {
    let _ = crate::config::load();
    let text = crate::tr!("Ludonimbus 正在更新到 {}…", "Updating Ludonimbus to {}…", crate::APP_VERSION);
    let mut child = window(&text, "").stdin(Stdio::piped()).spawn().ok()?;
    let until = child.stdin.take();
    // It goes on by itself: this one ends at once.
    let _ = child.wait();
    until
}

fn pack(image: &Path, out: &Path) -> Result<()> {
    let mut from = File::open(image).with_context(|| image.display().to_string())?;
    std::fs::copy(std::env::current_exe()?, out).with_context(|| out.display().to_string())?;
    let mut to = File::options().append(true).open(out)?;
    let size = std::io::copy(&mut from, &mut to)?;
    to.write_all(MARK)?;
    write!(to, "{size:0DIGITS$}")?;
    Ok(())
}

/// This program's file, and what is behind it.
struct Carried {
    file: File,
    /// Where the AppImage starts: so much is the program itself.
    at: u64,
    size: u64,
}

impl Carried {
    /// `None` when there is nothing behind it: this isn't such a file.
    fn of(mut file: File) -> Result<Option<Carried>> {
        let tail = (MARK.len() + DIGITS) as u64;
        let whole = file.metadata()?.len();
        let Some(before) = whole.checked_sub(tail) else { return Ok(None) };
        file.seek(SeekFrom::Start(before))?;
        let mut end = vec![0; tail as usize];
        file.read_exact(&mut end)?;
        let size = end.strip_prefix(MARK).and_then(|d| std::str::from_utf8(d).ok()?.parse::<u64>().ok());
        Ok(size.and_then(|size| Some(Carried { at: before.checked_sub(size)?, size, file })))
    }

    fn image(&mut self) -> Result<impl Read + '_> {
        self.file.seek(SeekFrom::Start(self.at))?;
        Ok((&mut self.file).take(self.size))
    }

    fn program(&mut self) -> Result<impl Read + '_> {
        self.file.seek(SeekFrom::Start(0))?;
        Ok((&mut self.file).take(self.at))
    }
}

/// Comes back only when the new version couldn't be put in place or started.
/// This program stays where it is then, and the next start tries again.
fn run(args: &[OsString], seen: bool) -> anyhow::Error {
    put_in_place(seen).map_or_else(|e| e, |(home, exe)| go_on(home.as_deref(), &exe, args))
}

/// The new version is where it belongs after this: the folder it is in, in
/// DroidDeck, and where this program was.
fn put_in_place(seen: bool) -> Result<(Option<PathBuf>, PathBuf)> {
    let exe = place()?;
    let home = droiddeck::home_of(&exe);
    // Not by its path: something else may be there by now.
    let file = File::open("/proc/self/exe")?;
    // Two may run at once: the old version starts its window again, and
    // systemd or the Decky plugin its background service. One works, the
    // other waits here until the new version starts.
    let _ = file.lock();
    // That one is done when something else is in this program's place.
    if same_file(&file, &exe) {
        let Some(mut carried) = Carried::of(file)? else { bail!("{}: no AppImage behind it", exe.display()) };
        let version = crate::APP_VERSION;
        logger::log("updater", format!("{version} takes the place of an older version: {}", exe.display()));
        match &home {
            Some(home) => {
                let _window = seen.then(please_wait);
                unpacked(home, &exe, &mut carried)?;
            }
            None => as_a_file(&exe, &mut carried)?,
        }
        // The new one says that it was updated, and takes the Decky plugin along.
        let _ = std::fs::write(paths::updating_note(), "0");
    }
    Ok((home, exe))
}

/// Where this program was started from.
fn place() -> Result<PathBuf> {
    let exe = std::env::current_exe()?;
    // What the system adds once something else took its place.
    let there = exe.to_str().and_then(|p| p.strip_suffix(" (deleted)")).map(PathBuf::from);
    Ok(there.unwrap_or(exe))
}

/// Go on as the new version, with what the old one started this with.
fn go_on(home: Option<&Path>, exe: &Path, args: &[OsString]) -> anyhow::Error {
    let Some(home) = home else {
        return anyhow!(Command::new(exe).args(args).exec()).context(exe.display().to_string());
    };
    if bus_is_gone() {
        let app = home.join("app");
        let mut cmd = paths::host_command("dbus-run-session");
        let _ = cmd.arg("--").arg(app.join("AppRun")).args(args).env_remove(BUS).current_dir(app).exec();
    }
    droiddeck::start_over(home)
}

/// Where a program finds the session bus.
const BUS: &str = "DBUS_SESSION_BUS_ADDRESS";

/// DroidDeck's script gives Ludonimbus a session bus of its own where there
/// is none. It ends with the program that was started with it: the old
/// version.
fn bus_is_gone() -> bool {
    let named = std::env::var(BUS).unwrap_or_default();
    // `unix:path=/tmp/dbus-x,guid=…`
    let Some((kind, name)) = named.strip_prefix("unix:").and_then(|a| a.split([',', ';']).next()?.split_once('=')) else { return false };
    let at = match kind {
        "path" => SocketAddr::from_pathname(name),
        "abstract" => SocketAddr::from_abstract_name(name),
        _ => return false,
    };
    at.and_then(|at| UnixStream::connect_addr(&at)).is_err()
}

fn same_file(file: &File, path: &Path) -> bool {
    matches!((file.metadata(), std::fs::metadata(path)), (Ok(a), Ok(b)) if (a.dev(), a.ino()) == (b.dev(), b.ino()))
}

/// This program is the AppImage file: the AppImage takes its place.
fn as_a_file(exe: &Path, carried: &mut Carried) -> Result<()> {
    let name = exe.file_name().context("no name")?.to_string_lossy().into_owned();
    let fresh = exe.with_file_name(format!(".{name}.{}.new", std::process::id()));
    let done = (|| -> Result<()> {
        std::io::copy(&mut carried.image()?, &mut File::create(&fresh)?)?;
        std::fs::set_permissions(&fresh, std::fs::Permissions::from_mode(0o755))?;
        Ok(std::fs::rename(&fresh, exe)?)
    })();
    if done.is_err() {
        let _ = std::fs::remove_file(&fresh);
    }
    done.with_context(|| exe.display().to_string())
}

/// This program is in the folder DroidDeck keeps an unpacked AppImage in,
/// where the app was: the new version takes the place of all of it.
fn unpacked(home: &Path, exe: &Path, carried: &mut Carried) -> Result<()> {
    if let Err(e) = hold(home, exe, carried) {
        logger::log("updater", format!("DroidDeck may end the session before the new version is up: {e:#}"));
    }
    takeover::end_plugins_service(&home.join("app"));
    let size = carried.size;
    let mut put_in = || droiddeck::replace_but(home, carried.image()?, size, Some(HOLD));
    if let Err(e) = put_in() {
        // The old version's program is gone, it can't come back: what is left
        // of it makes room, except what starts this program.
        logger::log("updater", format!("again without the old version's libraries: {e:#}"));
        let _ = std::fs::remove_dir_all(home.join("app").join("usr").join("lib"));
        put_in()?;
    }
    let version = crate::APP_VERSION;
    droiddeck::note_release(home, version, &format!("Ludonimbus-{version}-{}.AppImage", std::env::consts::ARCH));
    Ok(())
}

/// The script DroidDeck starts Ludonimbus with ends once no program runs
/// from the folder `app`, and with it the session, or Ludonimbus for Steam.
/// The old version has ended; this program counts until the new version takes
/// its place, and that one only once it is up. A copy of this program in
/// `app` does nothing but be there in between.
fn hold(home: &Path, exe: &Path, carried: &mut Carried) -> Result<()> {
    let copy = home.join("app").join(HOLD);
    std::io::copy(&mut carried.program()?, &mut File::create(&copy)?)?;
    std::fs::set_permissions(&copy, std::fs::Permissions::from_mode(0o755))?;
    // It goes on by itself (`holding`): this one ends at once.
    let said = paths::host_command(&copy).arg(HOLD_ARG).arg(exe).stdin(Stdio::null()).status()?;
    if !said.success() {
        bail!("{}: {said}", copy.display());
    }
    Ok(())
}

/// [`hold`]'s copy: there until the program `path` is done (it has a lock on
/// itself, which ends as it starts the new version, or with it), and a while
/// longer, unless that failed: nothing comes up then.
fn holding(path: &Path) {
    let file = File::open(path);
    // A process of its own from here on, which nobody waits for.
    // SAFETY: no other thread runs in this one.
    if unsafe { libc::daemon(1, 0) } != 0 {
        std::process::exit(1);
    }
    let failed = file.is_ok_and(|f| f.lock().is_ok() && same_file(&f, path));
    if !failed {
        std::thread::sleep(Duration::from_secs(HOLD_SECS));
    }
    if let Ok(me) = place() {
        let _ = std::fs::remove_file(me);
    }
}
