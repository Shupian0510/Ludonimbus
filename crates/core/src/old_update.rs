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
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, Stdio};

/// The end of the file: this, then the size of the AppImage before it, in
/// [`DIGITS`] digits.
const MARK: &[u8] = b"LUDONIMBUS-IMAGE";
const DIGITS: usize = 16;

/// `--pack <AppImage> <file>`: this program with the AppImage behind it.
const PACK_ARG: &str = "--pack";

/// `--hold <program> [arguments]`: this is [`hold`]'s copy of that program.
const HOLD_ARG: &str = "--hold";

/// What such a copy is called in DroidDeck's folder `app`, before its process id.
const HOLD: &str = ".ludonimbus-hold";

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
    let (held, args) = match args.as_slice() {
        [first, image, out] if first == PACK_ARG => return code(pack(Path::new(image), Path::new(out)).map(|()| 0), false),
        [first, program, args @ ..] if first == HOLD_ARG => (Some(Path::new(program)), args),
        args => (None, args),
    };
    // The background service has no window.
    let seen = !args.iter().any(|a| a == service::AGENT_ARG);
    let code = code(run(held, args, seen), seen);
    if held.is_some() {
        // Not before its window is closed: until then it has to be seen running.
        let _ = std::env::current_exe().and_then(std::fs::remove_file);
    }
    code
}

fn code(done: Result<i32>, show_why: bool) -> i32 {
    done.unwrap_or_else(|e| {
        logger::log("updater", format!("{e:#}"));
        eprintln!("{e:#}");
        if show_why {
            show(&e);
        }
        1
    })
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

/// Puts the new version in place and goes on as that. What it returns is what
/// the new version ended with, where this process is still there by then
/// ([`hold`]). When it fails, this program stays where it is, and the next
/// start tries again.
fn run(held: Option<&Path>, args: &[OsString], seen: bool) -> Result<i32> {
    // Where the old version put it.
    let exe = held.map_or_else(place, |program| Ok(program.to_path_buf()))?;
    let home = droiddeck::home_of(&exe);
    // Not by its path: something else may be there by now.
    let file = File::open(held.unwrap_or(Path::new("/proc/self/exe")))?;
    match Carried::of(file)? {
        Some(mut carried) => {
            if let (None, true, Some(home)) = (held, seen, &home) {
                let e = hold(home, &exe, &mut carried, args);
                logger::log("updater", format!("DroidDeck may end the session before the new version is up: {e:#}"));
            }
            put_in_place(home.as_deref(), &exe, carried, seen)?;
        }
        // It is a copy of one that had an AppImage: the new version is there already.
        None if held.is_some() => {}
        None => bail!("{}: no AppImage behind it", exe.display()),
    }
    go_on(home.as_deref(), &exe, args, held.is_some())
}

/// The new version is where it belongs after this: in the folder `home` in
/// DroidDeck, else where this program was.
fn put_in_place(home: Option<&Path>, exe: &Path, mut carried: Carried, seen: bool) -> Result<()> {
    let _window = (seen && home.is_some()).then(please_wait);
    // Two may run at once: the old version starts its window again, and
    // systemd or the Decky plugin its background service. One works, the
    // other waits here for it.
    let _ = carried.file.lock();
    // That one is done when something else is in this program's place.
    if !same_file(&carried.file, exe) {
        return Ok(());
    }
    logger::log("updater", format!("{} takes the place of an older version: {}", crate::APP_VERSION, exe.display()));
    match home {
        Some(home) => unpacked(home, &mut carried)?,
        None => as_a_file(exe, &mut carried)?,
    }
    // The new one says that it was updated, and takes the Decky plugin along.
    let _ = std::fs::write(paths::updating_note(), "0");
    Ok(())
}

/// Where this program was started from.
fn place() -> Result<PathBuf> {
    let exe = std::env::current_exe()?;
    // What the system adds once something else took its place.
    let there = exe.to_str().and_then(|p| p.strip_suffix(" (deleted)")).map(PathBuf::from);
    Ok(there.unwrap_or(exe))
}

/// Go on as the new version, with what the old one started this with: in this
/// same process, or beside it until that has ended (`wait`).
fn go_on(home: Option<&Path>, exe: &Path, args: &[OsString], wait: bool) -> Result<i32> {
    let start = |way: &mut Command| -> std::io::Result<i32> {
        way.args(args);
        if !wait {
            return Err(way.exec());
        }
        let ended = way.status()?;
        // By a signal: what a shell makes of that.
        Ok(ended.code().or(ended.signal().map(|s| 128 + s)).unwrap_or(1))
    };
    let Some(home) = home else {
        return start(&mut Command::new(exe)).with_context(|| exe.display().to_string());
    };
    // As [`droiddeck::start_over`] does it.
    let app = home.join("app");
    let run = app.join("AppRun");
    if bus_is_gone() {
        let mut with_one = paths::host_command("dbus-run-session");
        if let Ok(ended) = start(paths::start_in(with_one.arg("--").arg(&run).env_remove(BUS), &app)) {
            return Ok(ended);
        }
    }
    start(paths::start_in(&mut paths::host_command(&run), &app)).with_context(|| run.display().to_string())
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
fn unpacked(home: &Path, carried: &mut Carried) -> Result<()> {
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

/// The script DroidDeck starts Ludonimbus with ends once no program runs from
/// the folder `app`, and with it the session, or Ludonimbus for Steam. The old
/// version has ended, so this one has to be seen there until the new version
/// has ended as well. This same process: the script lists all there are and
/// then looks at one after the other, for seconds on a phone, so one that
/// takes over meanwhile isn't on its list. And from a file that stays, not
/// the one the new version takes the place of: it goes on as a copy of this
/// program in `app`. Comes back only when that didn't work.
fn hold(home: &Path, exe: &Path, carried: &mut Carried, args: &[OsString]) -> anyhow::Error {
    let copy = home.join("app").join(format!("{HOLD}-{}", std::process::id()));
    let put = (|| {
        std::io::copy(&mut carried.program()?, &mut File::create(&copy)?)?;
        Ok(std::fs::set_permissions(&copy, std::fs::Permissions::from_mode(0o755))?)
    })();
    let e = match put {
        Ok(()) => anyhow!(Command::new(&copy).arg(HOLD_ARG).arg(exe).args(args).exec()),
        Err(e) => e,
    };
    let _ = std::fs::remove_file(&copy);
    e.context(copy.display().to_string())
}
