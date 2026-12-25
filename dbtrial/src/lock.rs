//! Who may change a file that several programs use: as `lockfile.rs` of the product does it. A lock of the system on a
//! file beside it (`.guard`), and the lock file itself, which says who has it. Whoever has the lock makes the file, also
//! with the lock of the system in hand: so a program that can't get that one, for whatever reason, still sees it and is seen.
//! Kept until its holder lets go or is gone, never broken by its age: a device may fall asleep in the middle of a write.
//!   NO_LOCKS=1   this program finds that the system has no locks
//!   NO_GUARD=1   this program can't open the guard (no permission, too many open files)
//!   POLL=<ms>    a waiter looks again after so long: 1 here. The product has 40, and then one waits ten times as long when
//!                many write at once (queue)
//!   BREAK=any    several may remove a lock file left behind at the same time, as today. Else one after the other
//!   LOCK_EMPTY=<ms>  one that doesn't say whose it is counts as left behind once a waiter has seen it unchanged for so
//!                long: 2,000. The product: 30,000, by the time stamp, as 0.6 leaves its lock file empty all the time. No old
//!                version knows this one; and after the power went the clock may be wrong, and then one waits for hours.
//!                The same goes for the mark (`.break`) of one that was ended while it removed such a file
//!   TOGETHER=1   all who wait for such a file remove it after the same time
//!   KEEP=1       the lock file stays open from the moment it is made, on Windows so that nobody else can remove it; it isn't read
//!                again when done, and removed through the handle. Without it: closed once it is written, read again, removed by name
//!   SAME=text    a waiter goes by what is written in it only: the next one's file, just made and still empty, looks like the
//!                empty one that was left behind, and is removed, and then two are in at once
use crate::steps::step;
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions, TryLockError};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

fn set(name: &str) -> bool {
    std::env::var_os(name).is_some()
}

#[derive(Serialize, Deserialize)]
struct Holder {
    pid: u32,
    #[serde(default)]
    started: Option<u64>,
    #[serde(default)]
    long: bool,
    #[serde(default)]
    token: String,
    #[serde(default)]
    guarded: bool,
}

#[derive(Debug)]
pub enum No {
    /// Somebody else has it, longer than we wait.
    Busy,
    /// It can't be had at all now: no permission, no room, too many open files.
    Trouble(std::io::Error),
}

pub struct Held {
    path: PathBuf,
    /// Only with KEEP: the lock file, still open.
    open: Option<File>,
    content: String,
    guard: Option<File>,
    /// The system says that it knows no locks here of the kind that SQLite uses.
    pub unsupported: bool,
    /// The file is there and says who has it. Not when the disk is full: then the lock of the system alone will do for
    /// who only reads, as nobody can write now. Without that lock either it isn't had at all.
    pub said: bool,
}

/// What is written in a file, and when that was, as the file says. The time is compared with what it was, never with the clock: another file with
/// the same name has another one.
#[derive(PartialEq, Clone)]
struct Seen(Vec<u8>, Option<SystemTime>);

fn look(path: &Path) -> Option<Seen> {
    let mut f = File::open(path).ok()?;
    let when = if std::env::var_os("SAME").is_some() { None } else { f.metadata().and_then(|m| m.modified()).ok() };
    let mut text = Vec::new();
    f.read_to_end(&mut text).ok()?;
    Some(Seen(text, when))
}

/// The file that a waiter has been looking at all the time. Each waits a little longer than the others, or all of them would remove it at once, and
/// one of them what the first has put there meanwhile.
#[derive(Default)]
struct Watch(Option<(Seen, Instant, Instant)>, Duration);

impl Watch {
    /// Whether it has been so for as long as it takes. A moment in which nobody looked doesn't count: the device may have slept, and with it the
    /// one whose file this is. (The clock of Windows goes on meanwhile, the one of Linux doesn't.)
    fn long_enough(&mut self, seen: &Seen) -> bool {
        let now = Instant::now();
        if !self.0.as_ref().is_some_and(|(s, _, last)| s == seen && now - *last < Duration::from_millis(500)) {
            self.0 = Some((seen.clone(), now, now));
            self.1 = Duration::from_millis(std::env::var("LOCK_EMPTY").ok().and_then(|v| v.parse().ok()).unwrap_or(2_000));
            if !set("TOGETHER") {
                self.1 += self.1.mul_f64(rand::random::<f64>() / 4.0);
            }
        }
        let (_, since, last) = self.0.as_mut().unwrap();
        *last = now;
        now - *since >= self.1
    }
}

fn beside(path: &Path, more: &str) -> PathBuf {
    let mut n = path.file_name().unwrap().to_os_string();
    n.push(more);
    path.with_file_name(n)
}

pub fn hold(path: &Path, wait: Duration) -> Result<Held, No> {
    let end = Instant::now() + wait;
    let poll = Duration::from_millis(std::env::var("POLL").ok().and_then(|v| v.parse().ok()).unwrap_or(1));
    let again = || {
        let more = Instant::now() < end;
        if more {
            std::thread::sleep(poll);
        }
        more
    };
    let mut guard = if set("NO_LOCKS") || set("NO_GUARD") { None } else { OpenOptions::new().write(true).create(true).truncate(false).open(beside(path, ".guard")).ok() };
    // Tried on our own file, never on the database: closing it there would let go of SQLite's locks.
    let unsupported = set("NO_LOCKS") || guard.as_ref().is_some_and(|f| !knows_sqlites(f));
    while let Some(f) = &guard {
        match f.try_lock() {
            Ok(()) => break,
            Err(TryLockError::WouldBlock) => {
                if !again() {
                    return Err(No::Busy);
                }
            }
            Err(TryLockError::Error(_)) => guard = None,
        }
    }
    let pid = std::process::id();
    let me = Holder { pid, started: started(pid), long: true, token: format!("{:016x}", rand::random::<u64>()), guarded: guard.is_some() };
    let content = serde_json::to_string(&me).unwrap();
    let (mut failing, mut says_nothing, mut mark) = (None, Watch::default(), Watch::default());
    loop {
        let made = step(true).and_then(|()| stays(OpenOptions::new().write(true).create_new(true)).open(path));
        match made {
            Ok(mut f) => {
                // Empty, it would say nothing of who has it.
                if let Err(e) = step(true).and_then(|()| f.write_all(content.as_bytes())) {
                    drop(f);
                    let _ = std::fs::remove_file(path);
                    if e.kind() == ErrorKind::StorageFull && guard.is_some() {
                        return Ok(Held { path: path.to_path_buf(), open: None, content, guard, unsupported, said: false });
                    }
                    return Err(No::Trouble(e));
                }
                return Ok(Held { path: path.to_path_buf(), open: set("KEEP").then_some(f), content, guard, unsupported, said: true });
            }
            Err(e) if e.kind() == ErrorKind::StorageFull && guard.is_some() => return Ok(Held { path: path.to_path_buf(), open: None, content, guard, unsupported, said: false }),
            Err(e) => {
                if e.kind() != ErrorKind::AlreadyExists && !path.exists() {
                    let since = *failing.get_or_insert_with(Instant::now);
                    // Windows says "denied" for a moment while the last one's file goes away. Everything else won't get better.
                    if since.elapsed() > Duration::from_secs(2) || !matches!(e.kind(), ErrorKind::PermissionDenied) || cfg!(unix) {
                        return Err(No::Trouble(e));
                    }
                } else {
                    failing = None;
                    if left_behind(path, guard.is_some(), &mut says_nothing, &mut mark) {
                        continue;
                    }
                }
                if !again() {
                    return Err(No::Busy);
                }
            }
        }
    }
}

/// Whether the file system knows the kind of lock that SQLite uses. On Linux that is another one than ours (fcntl, not
/// flock), and a file system may know only one of them. False only when the system says plainly that it doesn't.
#[cfg(unix)]
fn knows_sqlites(f: &File) -> bool {
    use std::os::fd::AsRawFd;
    let mut l: libc::flock = unsafe { std::mem::zeroed() };
    l.l_type = libc::F_WRLCK as _;
    l.l_len = 1;
    let done = |l: &libc::flock| unsafe { libc::fcntl(f.as_raw_fd(), libc::F_SETLK, l) } == 0;
    if done(&l) {
        l.l_type = libc::F_UNLCK as _;
        done(&l);
        return true;
    }
    !matches!(std::io::Error::last_os_error().raw_os_error(), Some(libc::ENOLCK | libc::ENOSYS | libc::EOPNOTSUPP | libc::EINVAL))
}
/// Windows has one kind, and says ERROR_INVALID_FUNCTION or ERROR_NOT_SUPPORTED.
#[cfg(windows)]
fn knows_sqlites(f: &File) -> bool {
    match f.try_lock_shared() {
        Ok(()) => {
            let _ = f.unlock();
            true
        }
        Err(TryLockError::WouldBlock) => true,
        Err(TryLockError::Error(e)) => !matches!(e.raw_os_error(), Some(1 | 50)),
    }
}

/// Removes the lock file of a program that is gone; or, with the guard in hand, one of somebody who had the guard too: that
/// one has let go of it. True when it has been removed, or has changed meanwhile.
/// `says_nothing`: since when the one waiting has seen this content that doesn't say whose the file is; `mark`: since when it
/// has seen the mark of somebody who is just removing it.
fn left_behind(path: &Path, guarded: bool, says_nothing: &mut Watch, mark: &mut Watch) -> bool {
    let Some(seen) = look(path) else { return false };
    let left = match serde_json::from_slice::<Holder>(&seen.0) {
        Ok(h) => {
            let gone = !alive(h.pid) || matches!((h.started, started(h.pid)), (Some(a), Some(b)) if a != b);
            gone || (h.guarded && guarded)
        }
        // It doesn't say whose it is: just being written, or its writer was ended, or the power went, before it could say so.
        Err(_) => says_nothing.long_enough(&seen),
    };
    if !left {
        return false;
    }
    if set("BREAK") {
        if look(path).is_some_and(|b| b == seen) {
            let _ = std::fs::remove_file(path);
        }
        return true;
    }
    // One at a time looks again and removes it: a second one that had judged the old file would remove the new one.
    let one = beside(path, ".break");
    if step(true).is_ok() && OpenOptions::new().write(true).create_new(true).open(&one).is_ok() {
        if look(path).is_some_and(|b| b == seen) && step(false).is_ok() {
            let _ = std::fs::remove_file(path);
        }
        if step(false).is_ok() {
            let _ = std::fs::remove_file(&one);
        }
        *mark = Watch::default();
        return true;
    }
    // Its maker was ended in between: this file is there for microseconds only.
    if look(&one).is_some_and(|m| mark.long_enough(&m)) {
        let _ = std::fs::remove_file(&one);
        *mark = Watch::default();
    }
    false
}

impl Drop for Held {
    fn drop(&mut self) {
        if let Some(f) = self.open.take() {
            if step(false).is_ok() {
                remove(f, &self.path);
            }
        } else if self.said && std::fs::read_to_string(&self.path).is_ok_and(|b| b == self.content) && step(false).is_ok() {
            let _ = std::fs::remove_file(&self.path);
        }
        if let Some(g) = &self.guard {
            let _ = g.unlock();
        }
    }
}

#[cfg(unix)]
fn alive(p: u32) -> bool {
    unsafe { libc::kill(p as i32, 0) == 0 || *libc::__errno_location() == libc::EPERM }
}
#[cfg(unix)]
fn started(p: u32) -> Option<u64> {
    std::fs::read_to_string(format!("/proc/{p}/stat")).ok()?.rsplit_once(')')?.1.split_whitespace().nth(19)?.parse().ok()
}
#[cfg(windows)]
mod sys {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    extern "system" {
        pub fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        pub fn CloseHandle(h: *mut c_void) -> i32;
        pub fn GetLastError() -> u32;
        pub fn GetExitCodeProcess(h: *mut c_void, code: *mut u32) -> i32;
        pub fn GetProcessTimes(h: *mut c_void, made: *mut u64, ended: *mut u64, kernel: *mut u64, user: *mut u64) -> i32;
    }
}
#[cfg(windows)]
fn alive(p: u32) -> bool {
    unsafe {
        let h = sys::OpenProcess(0x1000, 0, p);
        if h.is_null() {
            return sys::GetLastError() == 5;
        }
        let mut code = 0;
        let ok = sys::GetExitCodeProcess(h, &mut code);
        sys::CloseHandle(h);
        ok != 0 && code == 259
    }
}
#[cfg(windows)]
fn started(p: u32) -> Option<u64> {
    unsafe {
        let h = sys::OpenProcess(0x1000, 0, p);
        if h.is_null() {
            return None;
        }
        let (mut a, mut b, mut c, mut d) = (0, 0, 0, 0);
        let ok = sys::GetProcessTimes(h, &mut a, &mut b, &mut c, &mut d);
        sys::CloseHandle(h);
        (ok != 0).then_some(a)
    }
}

#[cfg(windows)]
fn stays(o: &mut OpenOptions) -> &mut OpenOptions {
    use std::os::windows::fs::OpenOptionsExt;
    if !set("KEEP") {
        return o;
    }
    // To write and to remove; others may read it, and not remove it.
    o.access_mode(0x4000_0000 | 0x0001_0000).share_mode(1 | 2)
}
#[cfg(windows)]
fn remove(f: File, path: &Path) {
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    extern "system" {
        fn SetFileInformationByHandle(h: *mut std::ffi::c_void, class: i32, info: *const std::ffi::c_void, size: u32) -> i32;
    }
    let flags: u32 = 1 | 2;
    if unsafe { SetFileInformationByHandle(f.as_raw_handle() as _, 21, &flags as *const u32 as _, 4) } == 0 {
        drop(f);
        let _ = std::fs::remove_file(path);
    }
}
#[cfg(unix)]
fn stays(o: &mut OpenOptions) -> &mut OpenOptions {
    o
}
#[cfg(unix)]
fn remove(f: File, path: &Path) {
    let _ = std::fs::remove_file(path);
    drop(f);
}
