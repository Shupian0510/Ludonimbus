//! The database: one file, one table, one row per game. Opened for one thing
//! at a time and closed again.

use super::queue::{No, Patience, Turn, PATIENCE};
use super::{Row, Trouble};
use crate::moment::{self, What};
use rusqlite::config::DbConfig;
use rusqlite::{ffi, params, Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior};
use std::collections::BTreeMap;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// SQLite keeps a journal next to it while it writes, `sync.db-journal`: what
/// was there before. It stays, empty.
const FILE: &str = "sync.db";

/// Says in the file's header that it is this one: "LDNB".
const APP: i32 = 0x4C44_4E42;

/// How the table is laid out. A row's own content says which version it has.
const FORMAT: i32 = 1;

/// SQLite has no checksum for what is in a row, so each has one here: `sum`.
const TABLE: &str = "CREATE TABLE game(id INTEGER PRIMARY KEY, key TEXT NOT NULL UNIQUE, rev INTEGER NOT NULL, record TEXT NOT NULL, sum BLOB NOT NULL) STRICT";

/// What opens a file without locks of SQLite's own.
const NO_LOCKS: &str = if cfg!(windows) { "win32-none" } else { "unix-none" };

/// The format as it is in the header: twice, so that a single wrong bit
/// doesn't look like a newer version.
fn stamp(format: i32) -> i32 {
    format << 16 | format
}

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

pub(super) fn broken(what: impl Into<String>) -> Fault {
    Fault::Is(Trouble::Broken(what.into()))
}

impl From<No> for Trouble {
    fn from(no: No) -> Trouble {
        match no {
            No::Busy => Trouble::Busy,
            No::Unseen { file, computer, pid, since } => {
                let since = since.map_or(String::new(), |at| chrono::DateTime::<chrono::Local>::from(at).format("%Y-%m-%d %H:%M:%S").to_string());
                let why = crate::tr!(
                    "{since}，「{computer}」上的一个程序（进程 {pid}）占用了它，从这里看不出那个程序还在不在运行。如果早就不在了，请先关掉每一个 Ludonimbus，再删除这个文件",
                    "a program on {computer} (process {pid}) took it at {since}, and one can't tell from here whether it is still running. If it is long gone, close every Ludonimbus and then delete this file"
                );
                Trouble::Unreadable { file, why }
            }
            No::Trouble(file, e) => Trouble::of(&file, &e),
        }
    }
}

/// This program's turn with the database.
pub(super) struct Desk {
    dir: PathBuf,
    turn: Turn,
}

impl Desk {
    pub fn take(dir: &Path, writes: bool) -> Result<Desk, Trouble> {
        // Tests end programs all the time. To go past what they leave too early does no harm, it only takes longer then.
        let hasty = Patience { unsaid: Duration::from_millis(20), ..PATIENCE };
        let turn = Turn::take(dir, if crate::paths::is_test_program() { hasty } else { PATIENCE })?;
        match turn.can_write() || !writes {
            true => Ok(Desk { dir: dir.to_path_buf(), turn }),
            false => Err(Trouble::Full),
        }
    }

    pub fn file(&self) -> PathBuf {
        path(&self.dir)
    }

    /// Reads from the database, all of it as it is at one moment. `None`: there
    /// is none yet.
    pub fn read<T>(&self, f: impl FnOnce(&Connection) -> Result<T, Fault>) -> Result<Option<T>, Trouble> {
        let file = self.file();
        match moment::before(What::Read, &file).and_then(|()| std::fs::metadata(&file)) {
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(Trouble::of(&file, &e)),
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
            // Before anything is set: one that a newer version has made stays as it is.
            is_laid_out(db)?;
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
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX | more;
        let opened = match self.turn.no_locks {
            true => Connection::open_with_flags_and_vfs(&file, flags, NO_LOCKS),
            false => Connection::open_with_flags(&file, flags),
        };
        let mut db = opened.map_err(|e| self.why_not_opened(more, e))?;
        let done = set_up(&db, self.turn.until).map_err(Fault::from).and_then(|()| f(&mut db));
        done.map_err(|fault| match fault {
            Fault::Is(trouble) => trouble,
            // SAFETY: the connection is open, and only a number is asked for.
            Fault::Sqlite(e) => of_sqlite(&file, &e, unsafe { ffi::sqlite3_system_errno(db.handle()) }),
        })
    }

    /// SQLite only says that it can't. This program has no connection open, so
    /// it may ask the system itself (see the module's own rules).
    fn why_not_opened(&self, more: OpenFlags, e: rusqlite::Error) -> Trouble {
        let file = self.file();
        let mut how = std::fs::OpenOptions::new();
        how.read(true).write(true).create(more.contains(OpenFlags::SQLITE_OPEN_CREATE)).truncate(false);
        match moment::before(What::Write, &file).and_then(|()| how.open(&file)) {
            Ok(_) => of_sqlite(&file, &e, 0),
            Err(says) => Trouble::of(&file, &says),
        }
    }
}

fn set_up(db: &Connection, until: Instant) -> rusqlite::Result<()> {
    // Only for somebody who goes past the queue: another program of the user's, say.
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

/// Makes the table, in a database with nothing in it.
pub(super) fn lay_out(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(&format!("{TABLE}; PRAGMA application_id={APP}; PRAGMA user_version={}", stamp(FORMAT)))
}

/// Whether the table is there. `false`: the file has nothing in it. It has
/// just been made, or its program was ended while it did that.
fn is_laid_out(db: &Connection) -> Result<bool, Fault> {
    let number = |name| db.pragma_query_value(None, name, |r| r.get::<_, i32>(0));
    // These two come first: SQLite can read them whatever else a newer version may have put there.
    match (number("application_id")?, number("user_version")?) {
        (APP, version) if version == stamp(FORMAT) => Ok(true),
        (APP, version) if version >> 16 > FORMAT && version == stamp(version >> 16) => Err(Fault::Is(Trouble::Newer)),
        // It has its first page as soon as somebody begins to write.
        (0, 0) if number("page_count")? <= 1 && number("schema_version")? == 0 => Ok(false),
        (app, version) => Err(broken(format!("the header says {app:x}, {version:x}"))),
    }
}

/// All that anything here can stumble over: the pages, those that are free
/// too, the index, and every row. Else one is told that it is broken when it
/// writes, and that nothing is wrong when it wants to mend it.
pub(super) fn check(db: &Connection) -> Result<(), Fault> {
    // First, as the other one calls it damage too when the disk doesn't answer.
    every_row(db)?;
    let said: String = db.query_row("PRAGMA integrity_check(1)", [], |r| r.get(0))?;
    match said.as_str() {
        "ok" => Ok(()),
        _ => Err(broken(said)),
    }
}

pub(super) fn row(db: &Connection, key: &str) -> Result<Option<Row>, Fault> {
    let mut found = db.prepare("SELECT rev, record, sum FROM game WHERE key=?1")?;
    let mut rows = found.query([key])?;
    let Some(row) = rows.next()? else {
        // By the index it isn't there. A broken index mustn't make it look as if this device knew nothing of the game.
        return match db.query_row("SELECT 1 FROM game NOT INDEXED WHERE key=?1", [key], |_| Ok(())).optional()? {
            None => Ok(None),
            Some(()) => Err(broken(format!("the index lacks {key}"))),
        };
    };
    // The index can lead to the row of another game.
    sound(key, row).map(Some)
}

/// Every row of the table. An `ORDER BY` may follow.
pub(super) const ROWS: &str = "SELECT rev, record, sum, key FROM game NOT INDEXED";

pub(super) fn every_row(db: &Connection) -> Result<BTreeMap<String, Row>, Fault> {
    every(db, ROWS, |row| {
        let key: String = row.get(3)?;
        sound(&key, row).map(|row| (key, row))
    })
}

/// Only the numbers. Whether they are right isn't looked at.
pub(super) fn every_rev(db: &Connection) -> Result<BTreeMap<String, u64>, Fault> {
    every(db, "SELECT key, rev FROM game NOT INDEXED", |row| Ok((row.get(0)?, row.get::<_, i64>(1)? as u64)))
}

fn every<T>(db: &Connection, select: &str, of: impl Fn(&rusqlite::Row) -> Result<(String, T), Fault>) -> Result<BTreeMap<String, T>, Fault> {
    let mut found = db.prepare(select)?;
    let mut rows = found.query([])?;
    let mut all = BTreeMap::new();
    while let Some(row) = rows.next()? {
        let (key, row) = of(row)?;
        if all.insert(key.clone(), row).is_some() {
            return Err(broken(format!("{key} is there twice")));
        }
    }
    // A page in another one's place can make a part of the table look like all of it. The index says who else there is, in the same order.
    let mut index = db.prepare("SELECT key FROM game INDEXED BY sqlite_autoindex_game_1 ORDER BY key")?;
    let mut keys = index.query([])?;
    for key in all.keys() {
        if keys.next()?.map(|row| row.get::<_, String>(0)).transpose()?.as_ref() != Some(key) {
            return Err(broken(format!("the index lacks {key}")));
        }
    }
    match keys.next()? {
        None => Ok(all),
        Some(row) => Err(broken(format!("the table lacks {}", row.get::<_, String>(0)?))),
    }
}

/// What begins with `rev, record, sum`, when these belong together and to this
/// game.
pub(super) fn sound(key: &str, row: &rusqlite::Row) -> Result<Row, Fault> {
    let (rev, record, sum): (i64, String, Vec<u8>) = (row.get(0)?, row.get(1)?, row.get(2)?);
    match sum == checksum(key, rev, &record) {
        true => Ok(Row { rev: rev as u64, record }),
        false => Err(broken(format!("the row of {key}"))),
    }
}

/// Puts a row in, in place of the one that is there.
pub(super) fn put(db: &Connection, key: &str, row: &Row, there: bool) -> Result<(), Fault> {
    let rev = row.rev as i64;
    let done = db.execute(
        match there {
            true => "UPDATE game SET rev=?2, record=?3, sum=?4 WHERE key=?1",
            false => "INSERT INTO game(key, rev, record, sum) VALUES(?1, ?2, ?3, ?4)",
        },
        params![key, rev, row.record, checksum(key, rev, &row.record)],
    )?;
    match done {
        1 => Ok(()),
        n => Err(broken(format!("{n} rows of {key}"))),
    }
}

fn checksum(key: &str, rev: i64, record: &str) -> [u8; 16] {
    let mut sum = blake3::Hasher::new();
    sum.update(&(key.len() as u64).to_le_bytes()).update(key.as_bytes()).update(&rev.to_le_bytes()).update(record.as_bytes());
    let mut short = [0; 16];
    short.copy_from_slice(&sum.finalize().as_bytes()[..16]);
    short
}

/// What an error of SQLite's means. `system`: what the system had told it.
///
/// Only content that can't be right counts as broken. On Linux a disk that
/// fails to read is among that (SQLite says "malformed" about `EIO`): nothing
/// is mended before the whole file could be read once more ([`super::mend`]).
fn of_sqlite(file: &Path, e: &rusqlite::Error, system: i32) -> Trouble {
    use rusqlite::Error::{FromSqlConversionFailure, IntegralValueOutOfRange, InvalidColumnType, SqlInputError, SqliteFailure, Utf8Error};
    let code = match e {
        SqliteFailure(failure, _) | SqlInputError { error: failure, .. } => failure.extended_code.get(),
        // Not what was written there.
        FromSqlConversionFailure(..) | IntegralValueOutOfRange(..) | InvalidColumnType(..) | Utf8Error(..) => return Trouble::Broken(e.to_string()),
        _ => return Trouble::Unreadable { file: file.to_path_buf(), why: e.to_string() },
    };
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
        ffi::SQLITE_IOERR | ffi::SQLITE_CANTOPEN if system != 0 => Trouble::of(file, &io::Error::from_raw_os_error(system)),
        _ => Trouble::Unreadable { file: file.to_path_buf(), why: e.to_string() },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::types::Type;
    use rusqlite::Error;

    #[derive(Debug, PartialEq)]
    enum Means {
        Busy,
        Full,
        Broken,
        Unreadable,
    }

    fn means(e: &Error, system: i32) -> Means {
        match of_sqlite(Path::new("sync.db"), e, system) {
            Trouble::Busy => Means::Busy,
            Trouble::Full => Means::Full,
            Trouble::Broken(_) => Means::Broken,
            Trouble::Unreadable { file, why } if file == Path::new("sync.db") && !why.is_empty() => Means::Unreadable,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn only_content_that_cannot_be_right_is_broken() {
        #[cfg(not(windows))]
        let [not_allowed, disk_fails, no_room] = [libc::EACCES, libc::EIO, libc::ENOSPC];
        #[cfg(windows)]
        let [not_allowed, disk_fails, no_room] = {
            use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_CRC, ERROR_DISK_FULL};
            [ERROR_ACCESS_DENIED, ERROR_CRC, ERROR_DISK_FULL].map(|code| code as i32)
        };
        let says = |code| Error::SqliteFailure(ffi::Error::new(code), None);
        for (codes, system, expected) in [
            (&[ffi::SQLITE_BUSY, ffi::SQLITE_BUSY_SNAPSHOT, ffi::SQLITE_LOCKED][..], 0, Means::Busy),
            (&[ffi::SQLITE_FULL], 0, Means::Full),
            (&[ffi::SQLITE_IOERR_WRITE, ffi::SQLITE_IOERR_FSYNC, ffi::SQLITE_CANTOPEN], no_room, Means::Full),
            (&[ffi::SQLITE_CORRUPT, ffi::SQLITE_CORRUPT_INDEX, ffi::SQLITE_NOTADB, ffi::SQLITE_FORMAT, ffi::SQLITE_ERROR], 0, Means::Broken),
            (&[ffi::SQLITE_MISMATCH, ffi::SQLITE_CONSTRAINT_UNIQUE, ffi::SQLITE_TOOBIG], 0, Means::Broken),
            (&[ffi::SQLITE_IOERR_SHORT_READ], 0, Means::Broken),
            (&[ffi::SQLITE_IOERR_READ, ffi::SQLITE_IOERR_WRITE, ffi::SQLITE_CANTOPEN], disk_fails, Means::Unreadable),
            (&[ffi::SQLITE_IOERR_READ, ffi::SQLITE_CANTOPEN], not_allowed, Means::Unreadable),
            (&[ffi::SQLITE_IOERR_READ, ffi::SQLITE_CANTOPEN, ffi::SQLITE_READONLY, ffi::SQLITE_PERM, ffi::SQLITE_NOMEM], 0, Means::Unreadable),
            (&[ffi::SQLITE_MISUSE, ffi::SQLITE_AUTH, ffi::SQLITE_PROTOCOL, ffi::SQLITE_INTERRUPT], 0, Means::Unreadable),
        ] {
            for code in codes {
                assert_eq!(means(&says(*code), system), expected, "{code}, {system}");
            }
        }
        // What it has read isn't what was written there; or this program has asked for the wrong thing.
        let not_text = String::from_utf8(vec![0xff]).unwrap_err().utf8_error();
        for e in [Error::InvalidColumnType(0, "rev".into(), Type::Text), Error::IntegralValueOutOfRange(0, -1), Error::Utf8Error(0, not_text)] {
            assert_eq!(means(&e, 0), Means::Broken, "{e}");
        }
        assert_eq!(means(&Error::InvalidColumnIndex(9), 0), Means::Unreadable);
    }

    #[test]
    fn a_row_takes_the_place_of_one_that_is_there() {
        let db = Connection::open_in_memory().unwrap();
        lay_out(&db).unwrap();
        let row = Row { rev: 1, record: "one".into() };
        assert!(matches!(put(&db, "a", &row, true), Err(Fault::Is(Trouble::Broken(_)))));
        assert!(put(&db, "a", &row, false).is_ok());
        assert!(matches!(put(&db, "a", &row, false), Err(Fault::Sqlite(_))));
    }

    #[test]
    fn what_belongs_to_what_is_in_the_checksum() {
        let number = |bytes| i64::from_le_bytes(bytes);
        assert_ne!(checksum("a", number(*b"bcdefghi"), "j"), checksum("ab", number(*b"cdefghij"), ""));
    }

    #[test]
    fn it_waits_for_sqlite_only_as_long_as_is_left() {
        let tmp = tempfile::tempdir().unwrap();
        let Ok(mut desk) = Desk::take(tmp.path(), true) else { panic!() };
        desk.turn.until = Instant::now() + Duration::from_secs(3);
        let waits = desk.with(OpenFlags::SQLITE_OPEN_CREATE, |db| Ok(db.pragma_query_value(None, "busy_timeout", |r| r.get::<_, i64>(0))?));
        assert!((1..=3000).contains(&waits.unwrap()));
    }
}
