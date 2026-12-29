//! Faults from inside the program, so that they can be tried on every system: before each change to a file the program
//! may be ended, or be told that the disk is full or that writing failed. The changes SQLite makes go through a VFS of
//! our own that hands everything on to the one of the system.
//!   AT=<n> DO=end   ended right before the n-th change
//!   AT=<n> DO=full  from the n-th change on the disk is full: what needs new room fails
//!   AT=<n> DO=fail  the n-th change fails, the others don't
//!   AT=<n> DO=stop  stands still right before the n-th change and says so, until the file GO is there
//!   COUNT=<file>    at the end: how many changes there were, and how often the disk was made to write
use rusqlite::ffi;
use std::ffi::{c_char, c_int, c_void, CString};
use std::io::{Error, ErrorKind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;

static COUNT: AtomicU64 = AtomicU64::new(0);
static SYNCS: AtomicU64 = AtomicU64::new(0);

#[derive(PartialEq, Clone, Copy)]
enum Do {
    Nothing,
    End,
    Full,
    Fail,
    Stop,
}

fn plan() -> (Do, u64) {
    static P: OnceLock<(Do, u64)> = OnceLock::new();
    *P.get_or_init(|| {
        let what = match std::env::var("DO").as_deref() {
            Ok("end") => Do::End,
            Ok("full") => Do::Full,
            Ok("fail") => Do::Fail,
            Ok("stop") => Do::Stop,
            _ => Do::Nothing,
        };
        (what, std::env::var("AT").ok().and_then(|v| v.parse().ok()).unwrap_or(0))
    })
}

/// Whether something is to go wrong, or the changes are counted.
pub fn watching() -> bool {
    static W: OnceLock<bool> = OnceLock::new();
    *W.get_or_init(|| plan().0 != Do::Nothing || std::env::var_os("COUNT").is_some())
}

pub fn tell() {
    if let Some(p) = std::env::var_os("COUNT") {
        let _ = std::fs::write(p, format!("{} {}", COUNT.load(Ordering::SeqCst), SYNCS.load(Ordering::SeqCst)));
    }
}

/// The disk is made to write.
pub fn synced() {
    SYNCS.fetch_add(1, Ordering::SeqCst);
}

/// Before each change to a file. `grows`: it needs new room on the disk.
pub fn step(grows: bool) -> std::io::Result<()> {
    let n = COUNT.fetch_add(1, Ordering::SeqCst) + 1;
    let (what, at) = plan();
    match what {
        // Nothing is written or let go of any more, as when somebody else ends the program.
        Do::End if n == at => end(),
        Do::Fail if n == at => Err(Error::other("a write failed, as asked for")),
        Do::Full if at > 0 && n >= at && grows => Err(Error::new(ErrorKind::StorageFull, "the disk is full, as asked for")),
        Do::Stop if n == at => {
            crate::say("still");
            let go = std::path::PathBuf::from(std::env::var_os("GO").unwrap_or_default());
            while !go.exists() {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

#[cfg(unix)]
pub fn end() -> ! {
    unsafe { libc::_exit(99) }
}
#[cfg(windows)]
pub fn end() -> ! {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn TerminateProcess(p: *mut c_void, code: u32) -> i32;
    }
    unsafe { TerminateProcess(GetCurrentProcess(), 99) };
    unreachable!()
}

/// One open file: ours, and right behind it in memory the one of the system.
#[repr(C)]
struct Ours {
    base: ffi::sqlite3_file,
    io: ffi::sqlite3_io_methods,
}

unsafe fn real(f: *mut ffi::sqlite3_file) -> *mut ffi::sqlite3_file {
    f.cast::<Ours>().add(1).cast()
}
macro_rules! on {
    ($f:expr, $m:ident $(, $a:expr)*) => {{
        let r = real($f);
        (*(*r).pMethods).$m.unwrap()(r $(, $a)*)
    }};
}

unsafe extern "C" fn close(f: *mut ffi::sqlite3_file) -> c_int { on!(f, xClose) }
unsafe extern "C" fn read(f: *mut ffi::sqlite3_file, b: *mut c_void, n: c_int, o: i64) -> c_int { on!(f, xRead, b, n, o) }
unsafe extern "C" fn write(f: *mut ffi::sqlite3_file, b: *const c_void, n: c_int, o: i64) -> c_int {
    let mut size = 0;
    on!(f, xFileSize, &mut size);
    match step(o + i64::from(n) > size) {
        Ok(()) => on!(f, xWrite, b, n, o),
        Err(e) if e.kind() == ErrorKind::StorageFull => ffi::SQLITE_FULL,
        Err(_) => ffi::SQLITE_IOERR_WRITE,
    }
}
unsafe extern "C" fn truncate(f: *mut ffi::sqlite3_file, n: i64) -> c_int { if step(false).is_err() { ffi::SQLITE_IOERR_TRUNCATE } else { on!(f, xTruncate, n) } }
unsafe extern "C" fn sync(f: *mut ffi::sqlite3_file, how: c_int) -> c_int { synced(); if step(false).is_err() { ffi::SQLITE_IOERR_FSYNC } else { on!(f, xSync, how) } }
unsafe extern "C" fn size(f: *mut ffi::sqlite3_file, n: *mut i64) -> c_int { on!(f, xFileSize, n) }
unsafe extern "C" fn lock(f: *mut ffi::sqlite3_file, how: c_int) -> c_int { on!(f, xLock, how) }
unsafe extern "C" fn unlock(f: *mut ffi::sqlite3_file, how: c_int) -> c_int { on!(f, xUnlock, how) }
unsafe extern "C" fn reserved(f: *mut ffi::sqlite3_file, out: *mut c_int) -> c_int { on!(f, xCheckReservedLock, out) }
unsafe extern "C" fn control(f: *mut ffi::sqlite3_file, op: c_int, a: *mut c_void) -> c_int { on!(f, xFileControl, op, a) }
unsafe extern "C" fn sector(f: *mut ffi::sqlite3_file) -> c_int { on!(f, xSectorSize) }
unsafe extern "C" fn device(f: *mut ffi::sqlite3_file) -> c_int { on!(f, xDeviceCharacteristics) }

unsafe fn below(v: *mut ffi::sqlite3_vfs) -> *mut ffi::sqlite3_vfs {
    (*v).pAppData.cast()
}
unsafe extern "C" fn open(v: *mut ffi::sqlite3_vfs, name: ffi::sqlite3_filename, f: *mut ffi::sqlite3_file, flags: c_int, out: *mut c_int) -> c_int {
    let b = below(v);
    (*f).pMethods = std::ptr::null();
    let mut there = 0;
    if !name.is_null() {
        (*b).xAccess.unwrap()(b, name, ffi::SQLITE_ACCESS_EXISTS, &mut there);
    }
    if there == 0 && flags & ffi::SQLITE_OPEN_CREATE != 0 {
        match step(true) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::StorageFull => return ffi::SQLITE_FULL,
            Err(_) => return ffi::SQLITE_CANTOPEN,
        }
    }
    let r = real(f);
    (*r).pMethods = std::ptr::null();
    let rc = (*b).xOpen.unwrap()(b, name, r, flags, out);
    if !(*r).pMethods.is_null() {
        let o = f.cast::<Ours>();
        // Version 1: no shared memory, so no WAL through this.
        std::ptr::addr_of_mut!((*o).io).write(ffi::sqlite3_io_methods {
            iVersion: 1,
            xClose: Some(close),
            xRead: Some(read),
            xWrite: Some(write),
            xTruncate: Some(truncate),
            xSync: Some(sync),
            xFileSize: Some(size),
            xLock: Some(lock),
            xUnlock: Some(unlock),
            xCheckReservedLock: Some(reserved),
            xFileControl: Some(control),
            xSectorSize: Some(sector),
            xDeviceCharacteristics: Some(device),
            xShmMap: None,
            xShmLock: None,
            xShmBarrier: None,
            xShmUnmap: None,
            xFetch: None,
            xUnfetch: None,
        });
        (*f).pMethods = std::ptr::addr_of!((*o).io);
    }
    rc
}
unsafe extern "C" fn delete(v: *mut ffi::sqlite3_vfs, name: *const c_char, dir: c_int) -> c_int {
    let b = below(v);
    if step(false).is_err() { ffi::SQLITE_IOERR_DELETE } else { (*b).xDelete.unwrap()(b, name, dir) }
}

/// From now on whatever SQLite writes goes through here: ours takes the place of the usual VFS, and of the one without locks, under their names, so
/// that the module that opens the database needn't know. Not when nothing is to go wrong: then it is as in the product.
pub fn install() {
    if !watching() {
        return;
    }
    for base in ["", if cfg!(windows) { "win32-none" } else { "unix-none" }] {
        unsafe {
            assert_eq!(ffi::sqlite3_initialize(), ffi::SQLITE_OK);
            let name = CString::new(base).unwrap();
            let b = ffi::sqlite3_vfs_find(if base.is_empty() { std::ptr::null() } else { name.as_ptr() });
            assert!(!b.is_null(), "no VFS {base}");
            if !base.is_empty() {
                assert_eq!(ffi::sqlite3_vfs_unregister(b), ffi::SQLITE_OK);
            }
            let mut v = *b;
            v.szOsFile = (*b).szOsFile + std::mem::size_of::<Ours>() as c_int;
            v.pNext = std::ptr::null_mut();
            v.zName = if base.is_empty() { c"steps".as_ptr() } else { (*b).zName };
            v.pAppData = b.cast();
            v.xOpen = Some(open);
            v.xDelete = Some(delete);
            assert_eq!(ffi::sqlite3_vfs_register(Box::leak(Box::new(v)), c_int::from(base.is_empty())), ffi::SQLITE_OK);
        }
    }
}
