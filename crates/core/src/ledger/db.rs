//! The database: one file, a table with one row per game, and one with this
//! device's own. Opened for one thing at a time and closed again.

use super::{Book, Trouble};
use crate::logger;
use crate::moment::{self, What};
use rusqlite::config::DbConfig;
use rusqlite::{ffi, params, Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior};
use std::collections::BTreeMap;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::{Once, PoisonError, RwLock};
use std::time::{Duration, Instant};

/// SQLite keeps a journal next to it while it writes, `sync.db-journal`: what
/// was there before. It stays, empty.
const FILE: &str = "sync.db";

/// Says in the file's header that it is this one: "LDNB". Another layout gets
/// another file (see the module's own rules). A row's own content says which
/// version it has.
const APP: i32 = 0x4C44_4E42;

/// SQLite has no checksum for what is in a row, so each has one here: `sum`.
/// That of the device's own row is over all the others too ([`checksum`]).
///
/// That row has a table to itself, and so a page. Every write changes it, and
/// the file's first page, which has the end of its number as well
/// (`user_version`). When any one page that was written isn't on the disk, the
/// others don't go with it: also when only the device's own row was written.
/// Beside games in one page, all would go back together and look right.
const TABLES: &str =
    "CREATE TABLE game(id INTEGER PRIMARY KEY, key TEXT NOT NULL UNIQUE, rev INTEGER NOT NULL, record TEXT NOT NULL, sum BLOB NOT NULL) STRICT;
    CREATE TABLE own(id INTEGER PRIMARY KEY, rev INTEGER NOT NULL, record TEXT NOT NULL, sum BLOB NOT NULL) STRICT";

/// What the device's own row has for a name in its checksum. No game has it.
const OWN: &str = "";

/// How long others are waited for. After that they are busy, and nothing is
/// broken.
const PATIENCE: Duration = Duration::from_secs(10);

/// Held by every thread of this program that has the database open with SQLite,
/// together, and alone by one that opens the file in another way: on Linux,
/// closing it then would let go of the locks that the others have on it
/// (<https://sqlite.org/howtocorrupt.html>, 2.2). Another program could write
/// then while one of them still reads, or two at once. `state.lock` doesn't
/// prevent that, as nobody takes it to read; and SQLite itself only knows of
/// what it has opened.
static OPEN: RwLock<()> = RwLock::new(());

pub(super) fn path(dir: &Path) -> PathBuf {
    dir.join(FILE)
}

/// What went wrong with a database that is open.
pub(super) enum Fault {
    Sqlite(rusqlite::Error),
    Is(Trouble),
}

impl From<rusqlite::Error> for Fault {
    fn from(e: rusqlite::Error) -> Fault {
        Fault::Sqlite(e)
    }
}

impl From<Trouble> for Fault {
    fn from(trouble: Trouble) -> Fault {
        Fault::Is(trouble)
    }
}

fn broken(what: impl Into<String>) -> Fault {
    Fault::Is(Trouble::Broken(what.into()))
}

/// The data folder, and until when this program waits for others.
pub(super) struct Desk {
    dir: PathBuf,
    until: Instant,
}

impl Desk {
    pub fn at(dir: PathBuf) -> Result<Desk, Trouble> {
        // What is wrong with the folder shows when the database is opened.
        let _ = std::fs::create_dir_all(&dir);
        if let Some(says) = no_locks(&dir) {
            static ONCE: Once = Once::new();
            ONCE.call_once(|| logger::log("sync", format!("there are no locks in the data folder ({says}): the sync records are in state.json alone")));
            return Err(Trouble::NoLocks);
        }
        Ok(Desk { dir, until: Instant::now() + PATIENCE })
    }

    pub fn file(&self) -> PathBuf {
        path(&self.dir)
    }

    /// Reads from the database, all of it as it is at one moment. `None`: there
    /// is none yet.
    pub fn read<T>(&self, f: impl FnOnce(&Connection) -> Result<T, Fault>) -> Result<Option<T>, Trouble> {
        if !is_there(&self.file())? {
            return Ok(None);
        }
        self.with(OpenFlags::empty(), |db| {
            let all = db.transaction()?;
            is_laid_out(&all)?.then(|| f(&all)).transpose()
        })
    }

    /// Changes the database in one piece: all that `f` does, or nothing when
    /// it fails.
    pub fn write<T>(&self, f: impl FnOnce(&Transaction) -> Result<T, Fault>) -> Result<T, Trouble> {
        let file = self.file();
        moment::before(What::Write, &file).map_err(|e| Trouble::of(&file, &e))?;
        self.with(OpenFlags::SQLITE_OPEN_CREATE, |db| {
            safely(db)?;
            let all = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            if !is_laid_out(&all)? {
                lay_out(&all)?;
            }
            let done = f(&all)?;
            all.commit()?;
            Ok(done)
        })
    }

    /// Opens the database for `f`, whatever is in it, and closes it.
    pub fn with<T>(&self, more: OpenFlags, f: impl FnOnce(&mut Connection) -> Result<T, Fault>) -> Result<T, Trouble> {
        let file = self.file();
        let open = OPEN.read().unwrap_or_else(PoisonError::into_inner);
        let mut db = match Connection::open_with_flags(&file, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX | more) {
            Ok(db) => db,
            Err(e) => {
                drop(open);
                return Err(self.why_not_opened(more, e));
            }
        };
        let may_write = !db.is_readonly("main").unwrap_or(true);
        let done = set_up(&db, self.until).map_err(Fault::from).and_then(|()| f(&mut db));
        // The system lets us write, and then the header says that SQLite can only read this kind. Nobody else would ever say that it is broken.
        let done = if may_write && db.is_readonly("main").unwrap_or(false) { Err(broken("the header says that it can't be written")) } else { done };
        done.map_err(|fault| match fault {
            Fault::Is(trouble) => trouble,
            // SAFETY: the connection is open, and only a number is asked for.
            Fault::Sqlite(e) => of_sqlite(&file, &e, unsafe { ffi::sqlite3_system_errno(db.handle()) }),
        })
    }

    /// SQLite only says that it can't. So the system is asked itself.
    fn why_not_opened(&self, more: OpenFlags, e: rusqlite::Error) -> Trouble {
        let file = self.file();
        let mut how = std::fs::OpenOptions::new();
        how.read(true).write(true).create(more.contains(OpenFlags::SQLITE_OPEN_CREATE)).truncate(false);
        // Not while this thread has the lock: a test lets another device go on then, and that one waits for it.
        let moment = moment::before(What::Write, &file);
        let _alone = OPEN.write().unwrap_or_else(PoisonError::into_inner);
        match moment.and_then(|()| how.open(&file)) {
            Ok(_) => of_sqlite(&file, &e, 0),
            Err(says) => Trouble::of(&file, &says),
        }
    }

    /// All that is in the file, whatever it is.
    pub fn whole(&self) -> Result<Vec<u8>, Trouble> {
        let file = self.file();
        let moment = moment::before(What::Read, &file);
        let _alone = OPEN.write().unwrap_or_else(PoisonError::into_inner);
        moment.and_then(|()| std::fs::read(&file)).map_err(|e| Trouble::unreadable(&file, e))
    }
}

/// Only when its folder is there, and it isn't. Without that nobody can tell:
/// of a network drive that is away the system says "not found" too.
pub(super) fn is_there(file: &Path) -> Result<bool, Trouble> {
    match moment::before(What::Read, file).and_then(|()| std::fs::metadata(file)) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == ErrorKind::NotFound && file.parent().is_some_and(Path::is_dir) => Ok(false),
        Err(e) => Err(Trouble::unreadable(file, e)),
    }
}

fn set_up(db: &Connection, until: Instant) -> rusqlite::Result<()> {
    db.busy_timeout(until.saturating_duration_since(Instant::now()))?;
    // As SQLite advises for a file that something may have changed: <https://sqlite.org/security.html>.
    db.set_db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false)?;
    db.execute_batch("PRAGMA cell_size_check=ON")
}

/// How it is written: what was there goes to the journal and from there to the
/// disk, then the change, then the journal is emptied. SQLite removes it by
/// default. After a power cut it can then be there again, and undo what was
/// done.
pub(super) fn safely(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch("PRAGMA journal_mode=TRUNCATE; PRAGMA synchronous=FULL")?;
    match crate::paths::own_data_dir() {
        // A test with many devices at work: like [`crate::util::atomic_write`].
        Some(_) => db.execute_batch("PRAGMA synchronous=OFF"),
        None => Ok(()),
    }
}

/// Makes the tables, in a database with nothing in it. The device's own row is
/// always there, and says at first that nobody has written yet.
pub(super) fn lay_out(db: &Connection) -> Result<(), Fault> {
    db.execute_batch(&format!("{TABLES}; PRAGMA application_id={APP}"))?;
    put_own(db, &Sums::new(), 0, "")
}

fn number(db: &Connection, name: &str) -> rusqlite::Result<i32> {
    db.pragma_query_value(None, name, |row| row.get(0))
}

/// Whether the tables are there. `false`: the file has nothing in it. It has
/// just been made, or its program was ended while it did that.
fn is_laid_out(db: &Connection) -> Result<bool, Fault> {
    match number(db, "application_id")? {
        APP => Ok(true),
        // It has its first page as soon as somebody begins to write.
        0 if number(db, "page_count")? <= 1 && number(db, "schema_version")? == 0 => Ok(false),
        app => Err(broken(format!("the header says {app:x}"))),
    }
}

/// All that anything here can stumble over: the pages, those that are free
/// too, the index, and every row. Else one is told that it is broken when it
/// writes, and that nothing is wrong when it is to be made anew.
pub(super) fn check(db: &Connection) -> Result<(), Fault> {
    // First, as the other one calls it damage too when the disk doesn't answer.
    book(db)?;
    let said: String = db.query_row("PRAGMA integrity_check(1)", [], |r| r.get(0))?;
    match said.as_str() {
        "ok" => Ok(()),
        _ => Err(broken(said)),
    }
}

/// 16 bytes of BLAKE3.
type Sum = [u8; 16];

/// The checksums of the rows of games, by name.
pub(super) type Sums = BTreeMap<String, Sum>;

/// A game's record, or what this device says of itself.
pub(super) struct Row {
    sum: Sum,
    /// The number of the write that it is from.
    pub rev: u64,
    pub record: String,
}

impl Row {
    /// What begins with `sum, rev, record`.
    fn of(row: &rusqlite::Row) -> rusqlite::Result<Row> {
        Ok(Row { sum: row.get(0)?, rev: row.get::<_, i64>(1)? as u64, record: row.get(2)? })
    }

    fn is_right(&self, others: &Sums, key: &str) -> Result<(), Fault> {
        match self.sum == checksum(others, key, self.rev as i64, &self.record) {
            true => Ok(()),
            false if key == OWN => Err(broken("the rows aren't those of one write")),
            false => Err(broken(format!("the row of {key}"))),
        }
    }
}

/// All games' rows, by name: these columns of each.
fn rows<T>(db: &Connection, columns: &str, read: impl Fn(&rusqlite::Row) -> rusqlite::Result<T>) -> Result<BTreeMap<String, T>, Fault> {
    let mut found = db.prepare(&format!("SELECT {columns}, key FROM game NOT INDEXED"))?;
    let mut rows = found.query([])?;
    let mut all = BTreeMap::new();
    while let Some(row) = rows.next()? {
        let key: String = row.get("key")?;
        if all.insert(key.clone(), read(row)?).is_some() {
            return Err(broken(format!("{key} is there twice")));
        }
    }
    Ok(all)
}

fn sums(db: &Connection) -> Result<Sums, Fault> {
    rows(db, "sum", |row| row.get(0))
}

/// The device's own row, when it is from the same write as these of the games
/// and the first page.
fn own_row(db: &Connection, games: &Sums) -> Result<Row, Fault> {
    let row = db.query_row("SELECT sum, rev, record FROM own WHERE id=1", [], Row::of).optional()?;
    let row = row.ok_or_else(|| broken("the device's own row isn't there"))?;
    row.is_right(games, OWN)?;
    match number(db, "user_version")? == row.rev as i32 {
        true => Ok(row),
        false => Err(broken("the first page isn't that of the last write")),
    }
}

/// The device's own row, and which games there are, once it is sure that all
/// rows are as the last write left them.
pub(super) fn own(db: &Connection) -> Result<(Row, Sums), Fault> {
    let games = sums(db)?;
    Ok((own_row(db, &games)?, games))
}

/// The row of one of these games. `None`: it isn't among them.
pub(super) fn row(db: &Connection, games: &Sums, key: &str) -> Result<Option<Row>, Fault> {
    if !games.contains_key(key) {
        return Ok(None);
    }
    // A broken index can lead to another one, or nowhere.
    let row = db.query_row("SELECT sum, rev, record FROM game WHERE key=?1", [key], Row::of).optional()?;
    let row = row.ok_or_else(|| broken(format!("the index lacks {key}")))?;
    row.is_right(&Sums::new(), key)?;
    Ok(Some(row))
}

/// Everything in the tables.
pub(super) fn book(db: &Connection) -> Result<Book, Fault> {
    let all = rows(db, "sum, rev, record, id", |row| Ok((row.get::<_, i64>(3)?, Row::of(row)?)))?;
    // By that `one` and `change` find a row. Else only they would say that it is broken.
    let mut index = db.prepare("SELECT key, id FROM game INDEXED BY sqlite_autoindex_game_1 ORDER BY key")?;
    let index = index.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<rusqlite::Result<Vec<(String, i64)>>>()?;
    if !all.iter().map(|(key, (id, _))| (key, id)).eq(index.iter().map(|(key, id)| (key, id))) {
        return Err(broken("the index doesn't lead to the rows"));
    }
    for (key, (_, row)) in &all {
        row.is_right(&Sums::new(), key)?;
    }
    let own = own_row(db, &all.iter().map(|(key, (_, row))| (key.clone(), row.sum)).collect())?;
    Ok(Book { last: own.rev, device: own.record, games: all.into_iter().map(|(key, (_, row))| (key, row.record)).collect() })
}

/// Writes the records of these games, or takes out their rows, and what the
/// device says of itself. `there`: the games that there are. Only [`own`] says
/// that, so nobody writes before what was there is right. The new checksum is
/// over what the table has then, whoever put it there.
pub(super) fn enter<'a>(
    db: &Connection,
    there: &Sums,
    rev: u64,
    device: &str,
    games: impl Iterator<Item = (&'a String, Option<&'a String>)>,
) -> Result<(), Fault> {
    for (key, record) in games {
        debug_assert!(key != OWN, "a game without a name");
        let there = row(db, there, key)?.is_some();
        match record {
            Some(record) => put(db, key, rev, record, there)?,
            None if there => one_row(key, db.execute("DELETE FROM game WHERE key=?1", [key])?)?,
            None => {}
        }
    }
    put_own(db, &sums(db)?, rev, device)
}

/// Writes the device's own row, in place of the one that is there, and what of
/// its number goes into the first page.
fn put_own(db: &Connection, games: &Sums, rev: u64, record: &str) -> Result<(), Fault> {
    let sum = checksum(games, OWN, rev as i64, record);
    db.execute("REPLACE INTO own(id, rev, record, sum) VALUES(1, ?1, ?2, ?3)", params![rev as i64, record, sum])?;
    Ok(db.execute_batch(&format!("PRAGMA user_version={}", rev as i32))?)
}

/// Puts a game's row in, or in place of the one that is there.
fn put(db: &Connection, key: &str, rev: u64, record: &str, there: bool) -> Result<(), Fault> {
    let rev = rev as i64;
    let sql = match there {
        true => "UPDATE game SET rev=?2, record=?3, sum=?4 WHERE key=?1",
        false => "INSERT INTO game(key, rev, record, sum) VALUES(?1, ?2, ?3, ?4)",
    };
    one_row(key, db.execute(sql, params![key, rev, record, checksum(&Sums::new(), key, rev, record)])?)
}

fn one_row(key: &str, changed: usize) -> Result<(), Fault> {
    match changed {
        1 => Ok(()),
        n => Err(broken(format!("{n} rows of {key}"))),
    }
}

/// The checksum of a row, over its name, its number and its record. In the
/// device's own row there is more before that: the name and the checksum of
/// every game's row (`others`), in the order of the names, byte by byte.
fn checksum(others: &Sums, key: &str, rev: i64, record: &str) -> Sum {
    let mut sum = blake3::Hasher::new();
    let add = |sum: &mut blake3::Hasher, key: &str, rest: &[u8]| {
        sum.update(&(key.len() as u64).to_le_bytes()).update(key.as_bytes()).update(rest);
    };
    others.iter().for_each(|(key, its)| add(&mut sum, key, its));
    add(&mut sum, key, &rev.to_le_bytes());
    sum.update(record.as_bytes());
    let mut short = [0; 16];
    short.copy_from_slice(&sum.finalize().as_bytes()[..16]);
    short
}

/// What an error of SQLite's means. `system`: what the system had told it.
///
/// Only content that can't be right counts as broken. On Linux a disk that
/// fails to read is among that (SQLite says "malformed" about `EIO`): nothing
/// is made anew before the whole file could be read once more
/// ([`super::start_over`]).
///
/// And the disk counts as full only when the change is surely not there: SQLite
/// says so itself about what it writes, and all of that comes before the change
/// counts. What it flushes or cuts off can come after that, and when there is no
/// room for it, nobody knows.
fn of_sqlite(file: &Path, e: &rusqlite::Error, system: i32) -> Trouble {
    use rusqlite::Error::{FromSqlConversionFailure, IntegralValueOutOfRange, InvalidColumnType, SqlInputError, SqliteFailure, Utf8Error};
    let code = match e {
        SqliteFailure(failure, _) | SqlInputError { error: failure, .. } => failure.extended_code.get(),
        // Not what was written there.
        FromSqlConversionFailure(..) | IntegralValueOutOfRange(..) | InvalidColumnType(..) | Utf8Error(..) => return Trouble::Broken(e.to_string()),
        _ => return Trouble::unreadable(file, e),
    };
    let says = io::Error::from_raw_os_error(system);
    match code & 0xff {
        ffi::SQLITE_BUSY | ffi::SQLITE_LOCKED => Trouble::Busy,
        ffi::SQLITE_FULL => Trouble::Full,
        // It ends before it should: cut off.
        _ if code == ffi::SQLITE_IOERR_SHORT_READ => Trouble::Broken(e.to_string()),
        ffi::SQLITE_CORRUPT
        | ffi::SQLITE_NOTADB
        | ffi::SQLITE_ERROR
        | ffi::SQLITE_FORMAT
        | ffi::SQLITE_MISMATCH
        | ffi::SQLITE_CONSTRAINT
        | ffi::SQLITE_TOOBIG => Trouble::Broken(e.to_string()),
        ffi::SQLITE_CANTOPEN if system != 0 => Trouble::of(file, &says),
        ffi::SQLITE_IOERR if system != 0 => Trouble::unreadable(file, says),
        _ => Trouble::unreadable(file, e),
    }
}

/// What the system says where it has no locks of the kind that SQLite uses.
/// `None`: it has, or this doesn't tell.
///
/// SQLite can't be asked: about some of these answers it says that the file is
/// busy, as if another program had it (`sqliteErrorFromPosixError` about
/// `ENOLCK`, `winLock` about nearly all). And they aren't tried on the database:
/// letting go of one there would let go of SQLite's own (see [`OPEN`]). Nobody
/// ever removes the file that is there for it.
fn no_locks(dir: &Path) -> Option<io::Error> {
    // Anything else, "no permission" and "too many open files" above all, says nothing about that.
    try_locks(dir).ok()?.err().filter(|e| e.raw_os_error().is_some_and(|code| system::NO_SUCH_LOCKS.contains(&code)))
}

/// What the system says to a lock there. `Err`: it wasn't even asked for one.
fn try_locks(dir: &Path) -> io::Result<io::Result<()>> {
    let at = dir.join("sync.locks");
    moment::before(What::Write, &at)?;
    let file = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&at)?;
    Ok(moment::before(What::Lock, &at).and_then(|()| system::try_sqlites_lock(&file)))
}

#[cfg(unix)]
mod system {
    use std::fs::File;
    use std::io;
    use std::os::fd::AsRawFd;

    pub const NO_SUCH_LOCKS: [i32; 4] = [libc::ENOLCK, libc::ENOSYS, libc::EOPNOTSUPP, libc::EINVAL];

    /// Takes a lock of the kind that SQLite uses, and lets go of it again. It
    /// is another kind than `File::try_lock` has (`fcntl`, not `flock`), and a
    /// place can have one without the other.
    pub fn try_sqlites_lock(file: &File) -> io::Result<()> {
        let set = |kind| {
            // SAFETY: plain numbers, zero is a valid value of each.
            let mut lock: libc::flock = unsafe { std::mem::zeroed() };
            lock.l_type = kind;
            lock.l_len = 1;
            // SAFETY: the file is open, and `lock` lives as long as the call.
            match unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETLK, &lock) } {
                0 => Ok(()),
                _ => Err(io::Error::last_os_error()),
            }
        };
        set(libc::F_WRLCK as _)?;
        set(libc::F_UNLCK as _)
    }
}

#[cfg(windows)]
mod system {
    use std::fs::{File, TryLockError};
    use std::io;
    use windows_sys::Win32::Foundation::{ERROR_INVALID_FUNCTION, ERROR_NOT_SUPPORTED};

    pub const NO_SUCH_LOCKS: [i32; 2] = [ERROR_INVALID_FUNCTION as i32, ERROR_NOT_SUPPORTED as i32];

    /// Takes a lock of the kind that SQLite uses, and lets go of it again. It is
    /// the one that `File::try_lock` has, too.
    pub fn try_sqlites_lock(file: &File) -> io::Result<()> {
        match file.try_lock_shared() {
            Ok(()) => file.unlock(),
            Err(TryLockError::WouldBlock) => Ok(()),
            Err(TryLockError::Error(e)) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ledger::{book, change, one, start_over};
    use crate::paths::with_data_dir;
    use std::io::Write;
    use std::sync::mpsc;

    /// Says what the system does, for computers of another kind: whether there is
    /// anything to test here. Not with `println!`: that would only show with
    /// `--nocapture`, and not in the log of the checks on GitHub.
    fn has_locks(dir: &Path) -> bool {
        let says = match try_locks(dir) {
            Ok(Ok(())) => "yes".into(),
            Ok(Err(e)) if no_locks(dir).is_some() => format!("no ({e}). This isn't tested here"),
            Ok(Err(e)) | Err(e) => format!("can't tell, 说不准 ({e}). This isn't tested here"),
        };
        writeln!(io::stdout(), "locks of the system in {}: {says}", dir.display()).unwrap();
        says == "yes"
    }

    #[test]
    fn only_some_answers_mean_that_there_are_no_locks() {
        let (used, empty) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        if !has_locks(used.path()) {
            return;
        }
        with_data_dir(used.path(), || change(0, "{}", &BTreeMap::new())).unwrap();
        let all_say = |dir: &Path, asks: What, code: i32| {
            let says = move |what, path: &Path| match what == asks && path.ends_with("sync.locks") {
                true => Err(io::Error::from_raw_os_error(code)),
                false => Ok(()),
            };
            let all = || {
                let changed = change(0, "{}", &BTreeMap::from([("a".into(), Some("{}".into()))]));
                [book().map(drop), one("a").map(drop), changed.map(drop), start_over(0, "{}", &BTreeMap::new()).map(drop)]
            };
            with_data_dir(dir, || moment::watch(says, all))
        };
        // "Invalid function" and "not supported"; "too many open files", "denied", "in use", "locked", "disk full".
        #[cfg(windows)]
        let (none, others) = ([1, 50], [4, 5, 32, 33, 112]);
        #[cfg(unix)]
        let (none, others) =
            ([libc::ENOLCK, libc::ENOSYS, libc::EOPNOTSUPP, libc::EINVAL], [libc::EACCES, libc::EPERM, libc::EMFILE, libc::ENOSPC, libc::EIO, libc::EAGAIN]);
        assert_eq!(none, system::NO_SUCH_LOCKS);

        let now = || (std::fs::read(path(used.path())).ok(), path(empty.path()).exists());
        let before = now();
        for dir in [used.path(), empty.path()] {
            for code in none {
                assert_eq!(all_say(dir, What::Lock, code), [const { Err(Trouble::NoLocks) }; 4], "{code}");
            }
            assert_eq!(with_data_dir(dir, crate::ledger::is_there), Ok(dir == used.path()));
        }
        assert!(now() == before && !before.1, "nothing is made or changed there");
        // It is in the log, once.
        let log = |dir: &Path| std::fs::read_to_string(dir.join("logs/sync.log")).unwrap_or_default();
        assert_eq!((log(used.path()) + &log(empty.path())).matches("no locks").count(), 1);

        for (asks, codes) in [(What::Lock, &others[..]), (What::Write, &[none[0], others[0]])] {
            for code in codes {
                let said = all_say(used.path(), asks, *code);
                assert!(!said.contains(&Err(Trouble::NoLocks)), "{asks:?} {code}: {said:?}");
            }
        }
    }

    #[test]
    fn nobody_opens_it_in_another_way_while_a_thread_has_it_open() {
        let tmp = tempfile::tempdir().unwrap();
        if !has_locks(tmp.path()) {
            return;
        }
        let desk = Desk::at(tmp.path().to_path_buf()).unwrap_or_else(|e| panic!("{e:?}"));
        std::thread::scope(|threads| {
            let other = desk.with(OpenFlags::SQLITE_OPEN_CREATE, |_| {
                let other = threads.spawn(|| desk.whole());
                std::thread::sleep(Duration::from_millis(100));
                assert!(!other.is_finished());
                Ok(other)
            });
            assert!(other.unwrap_or_else(|e| panic!("{e:?}")).join().unwrap().is_ok());
        });
        // But it isn't taken yet when a test may let another device go on, in this same thread.
        let is_free = |_, _: &Path| {
            let (tell, told) = mpsc::channel();
            std::thread::spawn(move || drop((OPEN.read(), tell.send(()))));
            assert!(told.recv_timeout(Duration::from_secs(10)).is_ok(), "that one would wait for ever");
            Ok(())
        };
        moment::watch(is_free, || {
            assert!(desk.whole().is_ok());
            desk.why_not_opened(OpenFlags::empty(), rusqlite::Error::InvalidQuery);
        });
    }
}
