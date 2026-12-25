//! The sync records of every game in one SQLite file: the prototype of the one module that opens it.
//!
//! One row per game: its record as JSON (the format of design 2.2), a number that goes up with every
//! change, and a checksum over both. Opened for each operation and closed again. A write starts with
//! BEGIN IMMEDIATE and holds nothing but the milliseconds it takes: never while waiting for the network,
//! for a lock file or for the user.
use crate::lock::{hold, Held, No};
use rusqlite::config::DbConfig;
use rusqlite::{ffi, Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const APP: i32 = 0x4C44_4E42; // "LDNB"
pub const FORMAT: i32 = 1;

/// Why the records can't be used right now. Only `Broken` may be mended; none of them means "there is no record".
#[derive(Debug, Clone, PartialEq)]
pub enum Trouble {
    /// Another program is writing, longer than we wait.
    Busy,
    /// The disk is full: nothing was changed.
    Full,
    /// Can't be opened or read now: no permission, held by a virus scanner, a folder in its place.
    Unreadable(String),
    /// A newer version changed the format.
    Newer(i32),
    /// The content is damaged.
    Broken(String),
}

impl From<rusqlite::Error> for Trouble {
    fn from(e: rusqlite::Error) -> Self {
        if let rusqlite::Error::SqliteFailure(f, _) = &e {
            // Shorter than its own header says: cut off, not a fault of the disk.
            if f.extended_code.get() == ffi::SQLITE_IOERR_SHORT_READ {
                return Trouble::Broken(e.to_string());
            }
            return match f.extended_code.get() & 0xff {
                ffi::SQLITE_BUSY | ffi::SQLITE_LOCKED => Trouble::Busy,
                ffi::SQLITE_FULL => Trouble::Full,
                ffi::SQLITE_CORRUPT | ffi::SQLITE_NOTADB | ffi::SQLITE_ERROR | ffi::SQLITE_FORMAT | ffi::SQLITE_MISMATCH => Trouble::Broken(e.to_string()),
                _ => Trouble::Unreadable(format!("{e} ({})", f.extended_code)),
            };
        }
        // A column of another type than we write: not ours any more.
        Trouble::Broken(e.to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mode {
    Delete,
    Truncate,
    Persist,
    Wal,
    /// SQLite's own default, to compare: the commit is a file name that goes, and nothing makes sure of that.
    DeleteFull,
    /// The usual advice for speed, to compare.
    WalNormal,
}

impl Mode {
    pub fn parse(s: &str) -> Option<Mode> {
        Some(match s {
            "delete" => Mode::Delete,
            "truncate" => Mode::Truncate,
            "persist" => Mode::Persist,
            "wal" => Mode::Wal,
            "deletefull" => Mode::DeleteFull,
            "walnormal" => Mode::WalNormal,
            _ => return None,
        })
    }
    fn sql(self) -> &'static str {
        // EXTRA: only DELETE needs it, as its commit is a file name that goes; the others flush the journal itself.
        match self {
            Mode::Delete => "PRAGMA journal_mode=DELETE; PRAGMA synchronous=EXTRA;",
            Mode::Truncate => "PRAGMA journal_mode=TRUNCATE; PRAGMA synchronous=FULL;",
            Mode::Persist => "PRAGMA journal_mode=PERSIST; PRAGMA synchronous=FULL;",
            Mode::Wal => "PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;",
            Mode::DeleteFull => "PRAGMA journal_mode=DELETE; PRAGMA synchronous=FULL;",
            Mode::WalNormal => "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub rev: u64,
    pub record: Value,
}

pub struct Store {
    pub path: PathBuf,
    pub mode: Mode,
    pub wait: Duration,
    pub locks: Locks,
}

/// Who works with the file at a time.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Locks {
    /// Whoever opens it, for reading too, has the lock file `sync.lock` first. SQLite's own locks come second; where the
    /// system says that it knows none, SQLite opens the file without.
    FileFirst,
    /// As it was until 24 December: SQLite's own locks only, or, where a try finds that there are none, the lock file only.
    /// Two programs that find different things don't see each other (LOCKS=either).
    Either { none: bool },
}

const NONE: &str = if cfg!(windows) { "win32-none" } else { "unix-none" };

pub fn sum(key: &str, rev: u64, text: &str) -> Vec<u8> {
    let mut h = blake3::Hasher::new();
    h.update(key.as_bytes()).update(&[0]).update(&rev.to_le_bytes()).update(text.as_bytes());
    h.finalize().as_bytes()[..16].to_vec()
}

impl Store {
    pub fn new(dir: &Path, mode: Mode) -> Store {
        Store { path: dir.join("sync.db"), mode, wait: Duration::from_secs(10), locks: Locks::FileFirst }
    }

    /// The lock file, and whether SQLite is to open the file without locks of its own.
    fn hold(&self, writes: bool) -> Result<(Option<Held>, bool), Trouble> {
        if self.locks == (Locks::Either { none: false }) {
            return Ok((None, false));
        }
        let held = hold(&self.path.with_extension("lock"), self.wait).map_err(|e| match e {
            No::Busy => Trouble::Busy,
            No::Trouble(e) if e.kind() == std::io::ErrorKind::StorageFull => Trouble::Full,
            No::Trouble(e) => Trouble::Unreadable(format!("sync.lock: {e}")),
        })?;
        if writes && !held.said {
            return Err(Trouble::Full);
        }
        let none = held.unsupported || self.locks != Locks::FileFirst;
        Ok((Some(held), none))
    }

    fn open_raw(&self, none: bool) -> Result<Connection, Trouble> {
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        // Through our own VFS where a step is to go wrong. Without shared memory, so not for WAL.
        let c = match (none, self.mode) {
            (_, Mode::Wal | Mode::WalNormal) => Connection::open_with_flags(&self.path, flags)?,
            (true, _) => Connection::open_with_flags_and_vfs(&self.path, flags, crate::steps::vfs(NONE))?,
            (false, _) => Connection::open_with_flags_and_vfs(&self.path, flags, crate::steps::vfs(""))?,
        };
        c.busy_timeout(self.wait)?;
        c.set_db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false)?;
        c.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
        c.execute_batch("PRAGMA cell_size_check=ON;")?;
        Ok(c)
    }

    /// Only for measuring: opened, and nobody else works with it.
    pub fn alone(&self) -> Result<Connection, Trouble> {
        self.connect(false)
    }

    fn connect(&self, none: bool) -> Result<Connection, Trouble> {
        let mut c = self.open_raw(none)?;
        c.execute_batch(self.mode.sql())?;
        let (app, v): (i32, i32) = c.query_row("SELECT (SELECT application_id FROM pragma_application_id), (SELECT user_version FROM pragma_user_version)", [], |r| Ok((r.get(0)?, r.get(1)?)))?;
        if v > FORMAT {
            return Err(Trouble::Newer(v));
        }
        if app == APP && v == FORMAT {
            return Ok(c);
        }
        // New, or made by a program that was ended before this was in it: one transaction, so all or nothing.
        let t = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let v: i32 = t.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if v == 0 {
            t.execute_batch(&schema())?;
        }
        t.commit()?;
        Ok(c)
    }

    fn row(c: &Connection, key: &str) -> Result<Option<Row>, Trouble> {
        let got: Option<(i64, String, Vec<u8>)> = c.query_row("SELECT rev, record, sum FROM game WHERE key=?1", [key], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?;
        let Some((rev, text, s)) = got else { return Ok(None) };
        checked(key, rev, &text, &s).map(Some)
    }

    pub fn read(&self, key: &str) -> Result<Option<Row>, Trouble> {
        let (_held, none) = self.hold(false)?;
        // Closed before the lock is let go of: what is named later goes first.
        let c = self.connect(none)?;
        Self::row(&c, key)
    }

    /// How often each record had been written: what a page that has seen them before needs to know which to read again.
    pub fn revs(&self) -> Result<Vec<(String, u64)>, Trouble> {
        let (_held, none) = self.hold(false)?;
        let c = self.connect(none)?;
        let mut q = c.prepare("SELECT key, rev FROM game")?;
        let rows = q.query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as u64)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Every record, each on its own: one that is damaged doesn't take the others along.
    pub fn all(&self) -> Result<Vec<(String, Result<Row, Trouble>)>, Trouble> {
        let (_held, none) = self.hold(false)?;
        let c = self.connect(none)?;
        let mut q = c.prepare("SELECT key, rev, record, sum FROM game ORDER BY key")?;
        let mut rows = q.query([])?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            let (key, rev, text, s): (String, i64, String, Vec<u8>) = (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?);
            let row = checked(&key, rev, &text, &s);
            out.push((key, row));
        }
        Ok(out)
    }

    /// Changes the record of one game: what is there now goes to `f`, what it returns is written, in one piece.
    pub fn change(&self, key: &str, f: impl FnOnce(Option<Row>) -> Option<Value>) -> Result<Option<Row>, Trouble> {
        let (_held, none) = self.hold(true)?;
        let mut c = self.connect(none)?;
        let t = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let was = Self::row(&t, key)?;
        let rev = was.as_ref().map_or(0, |r| r.rev) + 1;
        let Some(record) = f(was) else { return Ok(None) };
        put(&t, key, rev, &record)?;
        t.commit()?;
        Ok(Some(Row { rev, record }))
    }

    /// Whether anything in the file is damaged: its structure, and each record by its own checksum.
    pub fn check(&self) -> Result<(), Trouble> {
        let (held, none) = self.hold(false)?;
        let c = self.connect(none)?;
        let said: String = c.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
        if said != "ok" {
            return Err(Trouble::Broken(said));
        }
        drop(c);
        drop(held);
        for (k, r) in self.all()? {
            r.map_err(|t| Trouble::Broken(format!("{k}: {t:?}")))?;
        }
        Ok(())
    }

    /// The records of `keys` that can still be read whole from a damaged file.
    pub fn salvage(&self, keys: &[String]) -> Vec<(String, Row)> {
        let mut out = std::collections::BTreeMap::new();
        let Ok((_held, none)) = self.hold(false) else { return Vec::new() };
        let Ok(c) = self.open_raw(none) else { return Vec::new() };
        // A file that was cut off is read as far as it goes: SQLite only does that when asked in this way.
        let _ = c.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, false);
        let _ = c.execute_batch("PRAGMA writable_schema=ON;");
        // By the table, page after page, as far as it goes from both ends; then by the index, one at a time.
        for order in ["ASC", "DESC"] {
            if let Ok(mut q) = c.prepare(&format!("SELECT key, rev, record, sum FROM game NOT INDEXED ORDER BY rowid {order}")) {
                if let Ok(mut rows) = q.query([]) {
                    while let Ok(Some(r)) = rows.next() {
                        let got = (|| Some((r.get::<_, String>(0).ok()?, r.get::<_, i64>(1).ok()?, r.get::<_, String>(2).ok()?, r.get::<_, Vec<u8>>(3).ok()?)))();
                        if let Some((k, rev, text, s)) = got {
                            if let Ok(row) = checked(&k, rev, &text, &s) {
                                out.insert(k, row);
                            }
                        }
                    }
                }
            }
        }
        for k in keys {
            if !out.contains_key(k) {
                if let Ok(Some(row)) = Self::row(&c, k) {
                    out.insert(k.clone(), row);
                }
            }
        }
        out.into_iter().collect()
    }

    /// Puts a whole file in the place of a damaged one, in one transaction on that same file: other programs that
    /// have it open see the damaged one or the whole one. A file must never be renamed or removed while one has it
    /// open (sqlite.org/howtocorrupt.html, 2.5). The caller holds the lock of the repair and has no connection open.
    pub fn replace(&self, rows: &[(String, Row)]) -> Result<(), Trouble> {
        let mut good = Connection::open_in_memory()?;
        let t = good.transaction()?;
        t.execute_batch(&schema())?;
        for (k, r) in rows {
            put(&t, k, r.rev, &r.record)?;
        }
        t.commit()?;
        let (_held, none) = self.hold(true)?;
        let mut c = self.open_raw(none)?;
        // Without this the damaged header is read first, and nothing can be written over it.
        c.set_db_config(DbConfig::SQLITE_DBCONFIG_RESET_DATABASE, true)?;
        // Reads the schema, as the documentation of the option asks; what it says doesn't matter.
        let _ = c.query_row("SELECT count(*) FROM sqlite_schema", [], |r| r.get::<_, i64>(0));
        let _ = c.execute_batch(self.mode.sql());
        let end = std::time::Instant::now() + self.wait;
        loop {
            let b = rusqlite::backup::Backup::new(&good, &mut c)?;
            match b.step(-1)? {
                rusqlite::backup::StepResult::Done => break,
                _ if std::time::Instant::now() > end => return Err(Trouble::Busy),
                _ => std::thread::sleep(Duration::from_millis(20)),
            }
        }
        c.set_db_config(DbConfig::SQLITE_DBCONFIG_RESET_DATABASE, false)?;
        Ok(())
    }
}

fn schema() -> String {
    format!(
        "CREATE TABLE game(id INTEGER PRIMARY KEY, key TEXT NOT NULL UNIQUE, rev INTEGER NOT NULL, record TEXT NOT NULL, sum BLOB NOT NULL) STRICT;
         PRAGMA application_id={APP}; PRAGMA user_version={FORMAT};"
    )
}

fn put(c: &Connection, key: &str, rev: u64, record: &Value) -> Result<(), Trouble> {
    let text = record.to_string();
    c.execute(
        "INSERT INTO game(key, rev, record, sum) VALUES(?1, ?2, ?3, ?4) ON CONFLICT(key) DO UPDATE SET rev=excluded.rev, record=excluded.record, sum=excluded.sum",
        rusqlite::params![key, rev as i64, text, sum(key, rev, &text)],
    )?;
    Ok(())
}

fn checked(key: &str, rev: i64, text: &str, s: &[u8]) -> Result<Row, Trouble> {
    if sum(key, rev as u64, text) != s {
        return Err(Trouble::Broken(format!("the record of {key} doesn't match its checksum")));
    }
    let record = serde_json::from_str(text).map_err(|e| Trouble::Broken(e.to_string()))?;
    Ok(Row { rev: rev as u64, record })
}
