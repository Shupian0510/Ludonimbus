//! Shows a test every change to a file before it is made, SQLite's own too,
//! and lets it refuse some. SQLite reaches the system through a table of
//! functions, a "VFS": here some of ours stand in front of those.

use ludonimbus_core::moment::{self, What};
use rusqlite::ffi;
use std::cell::{Cell, RefCell};
use std::ffi::{c_char, c_int, c_void, CStr, OsStr};
use std::io;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::Once;

/// What is about to happen to a file.
pub enum Change<'a> {
    Make,
    /// `grows`: it gets longer.
    Write {
        at: usize,
        bytes: &'a [u8],
        grows: bool,
    },
    Size(usize),
    /// It goes to the disk; `names`: and so do the names in its folder.
    Flush {
        names: bool,
    },
    Remove,
    /// The program does it itself: with its files in the queue, or with the
    /// copy of a broken database.
    Own(What),
}

impl Change<'_> {
    pub fn needs_room(&self) -> bool {
        matches!(self, Change::Make | Change::Write { grows: true, .. } | Change::Own(What::Write))
    }
}

/// Why it can't be done.
#[derive(Clone, Copy)]
pub enum No {
    /// The disk is full.
    Full,
    /// The disk doesn't answer.
    Fails,
}

impl From<No> for io::Error {
    fn from(no: No) -> io::Error {
        io::Error::from_raw_os_error(match no {
            No::Full if cfg!(windows) => 112,
            No::Full => 28,
            No::Fails if cfg!(windows) => 1117,
            No::Fails => 5,
        })
    }
}

type Each = Box<dyn FnMut(&Path, Change) -> Result<(), No>>;

thread_local! {
    static EACH: RefCell<Option<Each>> = const { RefCell::new(None) };
    /// What the system would have said, for SQLite to ask.
    static SAYS: Cell<i32> = const { Cell::new(0) };
    static LOCKS: Cell<bool> = const { Cell::new(true) };
    static UNREADABLE: Cell<Unreadable> = const { Cell::new(Unreadable { from: 0, code: 0, times: 0, whole: true }) };
}

/// The disk doesn't give back what is in the database from this byte on.
#[derive(Clone, Copy)]
pub struct Unreadable {
    pub from: i64,
    /// What the system's functions tell SQLite then.
    pub code: c_int,
    /// How often. Then it answers again.
    pub times: usize,
    /// Whoever reads the file as a whole has more luck.
    pub whole: bool,
}

/// Runs `f`, and shows `each` the changes that this thread makes. `locks`:
/// whether the system has any.
pub fn watch<T>(locks: bool, each: impl FnMut(&Path, Change) -> Result<(), No> + 'static, f: impl FnOnce() -> T) -> T {
    install();
    EACH.set(Some(Box::new(each)));
    LOCKS.set(locks);
    let own = move |what, path: &Path| match what {
        What::Lock if !locks && path.extension() == Some(OsStr::new("guard")) => Err(no_such_locks()),
        What::Lock | What::Read => Ok(()),
        _ => before(path, Change::Own(what)).map_err(io::Error::from),
    };
    let done = moment::watch(own, f);
    EACH.set(None);
    LOCKS.set(true);
    done
}

/// Runs `f` while the disk doesn't answer.
pub fn unreadable<T>(what: Unreadable, f: impl FnOnce() -> T) -> T {
    install();
    UNREADABLE.set(what);
    // The first and the third time somebody only looks whether it is there.
    let mut looks = 0;
    let own = move |does, path: &Path| {
        let it = does == What::Read && path.ends_with("sync.db");
        looks += usize::from(it);
        match it && looks == 2 && UNREADABLE.get().times > 0 && !what.whole {
            true => Err(No::Fails.into()),
            false => Ok(()),
        }
    };
    let done = moment::watch(own, f);
    UNREADABLE.set(Unreadable { times: 0, ..what });
    SAYS.set(0);
    done
}

/// "Not supported", as the system says it.
pub fn no_such_locks() -> io::Error {
    io::Error::from_raw_os_error(if cfg!(windows) { 50 } else { 95 })
}

fn before(path: &Path, change: Change) -> Result<(), No> {
    let done = EACH.with_borrow_mut(|each| each.as_mut().map_or(Ok(()), |each| each(path, change)));
    SAYS.set(done.err().map_or(0, |no| io::Error::from(no).raw_os_error().unwrap()));
    done
}

/// An open file: this, and right behind it in memory the system's own.
#[repr(C)]
struct Open {
    base: ffi::sqlite3_file,
    path: *mut PathBuf,
    /// A journal that SQLite may just have made: it flushes the folder with
    /// it, the first time.
    names: bool,
    /// It asks the system for locks.
    locks: bool,
}

/// The function of the system for this open file, called.
macro_rules! system {
    ($file:expr, $name:ident $(, $more:expr)*) => {{
        let file = $file.cast::<Open>().add(1).cast::<ffi::sqlite3_file>();
        (*(*file).pMethods).$name.unwrap()(file $(, $more)*)
    }};
}

unsafe fn allowed(file: *mut ffi::sqlite3_file, change: Change) -> Result<(), No> {
    before(&*(*file.cast::<Open>()).path, change)
}

unsafe extern "C" fn close(file: *mut ffi::sqlite3_file) -> c_int {
    drop(Box::from_raw((*file.cast::<Open>()).path));
    system!(file, xClose)
}
unsafe extern "C" fn read(file: *mut ffi::sqlite3_file, to: *mut c_void, n: c_int, at: i64) -> c_int {
    let what = UNREADABLE.get();
    if what.times > 0 && at + i64::from(n) > what.from {
        UNREADABLE.set(Unreadable { times: what.times - 1, ..what });
        SAYS.set(io::Error::from(No::Fails).raw_os_error().unwrap());
        return what.code;
    }
    system!(file, xRead, to, n, at)
}
unsafe extern "C" fn write(file: *mut ffi::sqlite3_file, from: *const c_void, n: c_int, at: i64) -> c_int {
    let mut size = 0;
    system!(file, xFileSize, &mut size);
    let bytes = std::slice::from_raw_parts(from.cast::<u8>(), n as usize);
    match allowed(file, Change::Write { at: at as usize, bytes, grows: at + i64::from(n) > size }) {
        Ok(()) => system!(file, xWrite, from, n, at),
        Err(No::Full) => ffi::SQLITE_FULL,
        Err(No::Fails) => ffi::SQLITE_IOERR_WRITE,
    }
}
unsafe extern "C" fn truncate(file: *mut ffi::sqlite3_file, size: i64) -> c_int {
    match allowed(file, Change::Size(size as usize)) {
        Ok(()) => system!(file, xTruncate, size),
        Err(_) => ffi::SQLITE_IOERR_TRUNCATE,
    }
}
unsafe extern "C" fn sync(file: *mut ffi::sqlite3_file, _: c_int) -> c_int {
    let names = std::mem::take(&mut (*file.cast::<Open>()).names);
    match allowed(file, Change::Flush { names }) {
        // Only the test's own disk ever loses its power: this one needn't write now.
        Ok(()) => ffi::SQLITE_OK,
        Err(_) => ffi::SQLITE_IOERR_FSYNC,
    }
}
unsafe extern "C" fn size(file: *mut ffi::sqlite3_file, to: *mut i64) -> c_int {
    system!(file, xFileSize, to)
}
unsafe extern "C" fn lock(file: *mut ffi::sqlite3_file, how: c_int) -> c_int {
    if (*file.cast::<Open>()).locks && !LOCKS.get() {
        SAYS.set(no_such_locks().raw_os_error().unwrap());
        return ffi::SQLITE_IOERR_LOCK;
    }
    system!(file, xLock, how)
}
unsafe extern "C" fn unlock(file: *mut ffi::sqlite3_file, how: c_int) -> c_int {
    system!(file, xUnlock, how)
}
unsafe extern "C" fn reserved(file: *mut ffi::sqlite3_file, to: *mut c_int) -> c_int {
    system!(file, xCheckReservedLock, to)
}
unsafe extern "C" fn control(file: *mut ffi::sqlite3_file, what: c_int, with: *mut c_void) -> c_int {
    system!(file, xFileControl, what, with)
}
unsafe extern "C" fn sector(file: *mut ffi::sqlite3_file) -> c_int {
    system!(file, xSectorSize)
}
unsafe extern "C" fn device(file: *mut ffi::sqlite3_file) -> c_int {
    system!(file, xDeviceCharacteristics)
}

/// Version 1: no memory shared with other programs, which `sync.db` doesn't
/// use.
static METHODS: ffi::sqlite3_io_methods = ffi::sqlite3_io_methods {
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
};

unsafe fn system_of(vfs: *mut ffi::sqlite3_vfs) -> *mut ffi::sqlite3_vfs {
    (*vfs).pAppData.cast()
}
unsafe fn path_of(name: *const c_char) -> PathBuf {
    PathBuf::from(if name.is_null() { "" } else { CStr::from_ptr(name).to_str().unwrap() })
}
unsafe extern "C" fn open(vfs: *mut ffi::sqlite3_vfs, name: ffi::sqlite3_filename, file: *mut ffi::sqlite3_file, flags: c_int, says: *mut c_int) -> c_int {
    let path = path_of(name);
    (*file).pMethods = ptr::null();
    if flags & ffi::SQLITE_OPEN_CREATE != 0 && !path.exists() && before(&path, Change::Make).is_err() {
        return ffi::SQLITE_CANTOPEN;
    }
    let systems = file.cast::<Open>().add(1).cast::<ffi::sqlite3_file>();
    (*systems).pMethods = ptr::null();
    let done = (*system_of(vfs)).xOpen.unwrap()(system_of(vfs), name, systems, flags, says);
    if !(*systems).pMethods.is_null() {
        let names = flags & ffi::SQLITE_OPEN_CREATE != 0 && flags & ffi::SQLITE_OPEN_MAIN_JOURNAL != 0;
        let locks = CStr::from_ptr((*vfs).zName) == WATCHED;
        file.cast::<Open>().write(Open { base: ffi::sqlite3_file { pMethods: &METHODS }, path: Box::into_raw(Box::new(path)), names, locks });
    }
    done
}
unsafe extern "C" fn delete(vfs: *mut ffi::sqlite3_vfs, name: *const c_char, names: c_int) -> c_int {
    match before(&path_of(name), Change::Remove) {
        Ok(()) => (*system_of(vfs)).xDelete.unwrap()(system_of(vfs), name, names),
        Err(_) => ffi::SQLITE_IOERR_DELETE,
    }
}
unsafe extern "C" fn last_error(vfs: *mut ffi::sqlite3_vfs, n: c_int, to: *mut c_char) -> c_int {
    match SAYS.get() {
        0 => (*system_of(vfs)).xGetLastError.unwrap()(system_of(vfs), n, to),
        says => says,
    }
}

/// The one in front of the system's usual one.
const WATCHED: &CStr = c"watched";

/// In front of the usual ones, and of those that lock nothing.
fn install() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // SAFETY: as SQLite describes it for its VFS. Nothing here is ever freed.
        unsafe {
            assert_eq!(ffi::sqlite3_initialize(), ffi::SQLITE_OK);
            let without_locks = if cfg!(windows) { c"win32-none" } else { c"unix-none" };
            let usual = ffi::sqlite3_vfs_find(ptr::null());
            let none = ffi::sqlite3_vfs_find(without_locks.as_ptr());
            assert!(!usual.is_null() && !none.is_null());
            // Its name is asked for.
            assert_eq!(ffi::sqlite3_vfs_unregister(none), ffi::SQLITE_OK);
            for (systems, name, usual) in [(none, without_locks, 0), (usual, WATCHED, 1)] {
                let ours = ffi::sqlite3_vfs {
                    szOsFile: (*systems).szOsFile + size_of::<Open>() as c_int,
                    pNext: ptr::null_mut(),
                    zName: name.as_ptr(),
                    pAppData: systems.cast(),
                    xOpen: Some(open),
                    xDelete: Some(delete),
                    xGetLastError: Some(last_error),
                    ..*systems
                };
                assert_eq!(ffi::sqlite3_vfs_register(Box::leak(Box::new(ours)), usual), ffi::SQLITE_OK);
            }
        }
    });
}
