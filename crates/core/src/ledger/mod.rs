//! The sync records: what this device knows of each game's saves, and a few
//! things about itself, in `sync.db` in the data folder, a database of
//! SQLite's.
//!
//! Nothing uses it yet. What a record says, and which steps of a sync go by
//! it, comes with #361; the settings stay in `config.json`, the saves that
//! wait in `pending/`. `state.json` stays beside it, a whole copy.
//!
//! What whoever uses it must know:
//! - **This module alone opens the file.** On Linux a program that opens and
//!   closes it in any other way, only to copy it, lets go of the locks that it
//!   has on it itself, and another one can write meanwhile
//!   (<https://sqlite.org/howtocorrupt.html>, 2.2). And a copy made while
//!   somebody writes is broken (1.2). `scripts/check-engineering.mjs` looks for
//!   the name.
//! - **Whoever changes it has `state.lock`** ([`change`], [`start_over`]), from
//!   before they read what they go by until `state.json` is written too. Nothing
//!   here takes that lock. To read, nobody needs it. SQLite's own locks are the
//!   second line: whoever goes past the first one is waited for.
//! - **Not to be read is not the same as not there.** While a [`Trouble`] lasts
//!   nobody knows what the records say, and nothing may be decided as if there
//!   were none. Whether there is a database is asked with [`is_there`].
//! - **But where the system has no locks** ([`Trouble::NoLocks`]) SQLite can't be
//!   used, and `state.json` alone is.
//! - **A broken one is made anew** from that whole copy ([`start_over`]),
//!   whichever of [`book`], [`one`] and [`change`] says that it is. Some damage
//!   only shows to those who write, or who ask for one game.
//! - **All of it is from one write, or it is broken.** When the disk says that it
//!   has written a page and hasn't, that page is whole, and old. So the checksum
//!   of the device's own row is over the names and checksums of all the others
//!   too, and the file's first page has the end of its number. Whoever reads or
//!   writes goes by these first. [`change`] does before it writes: else the next
//!   checksum would be over the old rows, and hide them.
//! - **When all that the last write changed is old again, that doesn't show
//!   here**: the first page, the device's own row and those of the games. It is
//!   as good as any then, but [`Book::last`] is less than the number in
//!   `state.json`. That only helps when this was written, is still there, and
//!   1.1.1 hasn't written it since. When both went back nobody can tell.
//! - **A place on the disk that can't be read any more** doesn't mend by itself:
//!   one is told every time, and in which file.
//! - The database is open for a few milliseconds each time and never while
//!   anybody waits: for the network, a game's lock, the user.
//!
//! **This is the first format, and nothing in it changes any more**: the two
//! tables, what the first page says, what each checksum is over and in which
//! order. Another format gets another file,
//! `sync2.db` say. An older version doesn't see that one, and goes on with its
//! own. So a header that isn't as this version writes it is never a newer one:
//! the file is broken.

mod db;
mod mend;

pub use mend::start_over;

use crate::paths;
use db::Desk;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// All records as they are at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Book {
    /// The number of the last write, greater with every one ([`next`]).
    pub last: u64,
    /// What this device knows apart from the games, a piece of JSON. What is in
    /// it is no business of this module, nor what is in those of the games.
    pub device: String,
    /// One piece of JSON for each game. None of them has an empty name.
    pub games: BTreeMap<String, String>,
}

/// Why the records can't be had now, or not be written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    /// Somebody else had it for ten seconds.
    Busy,
    /// There is no room on the disk. What was to be written isn't there, the
    /// rest is as it was.
    Full,
    /// The system says that there are no locks where the data folder is: on some
    /// network drives, say. Nothing was read or written. It is asked anew every
    /// time, and may say so once when it only has none left.
    NoLocks,
    /// The system doesn't let us, or the disk doesn't answer. After a write that
    /// ended like this, it may be there or not: read again.
    Unreadable { file: PathBuf, why: String },
    /// Its content can't be right: [`start_over`]. What was found goes to the
    /// log.
    Broken(String),
}

impl Trouble {
    /// The file can't be opened or made.
    fn of(file: &Path, e: &std::io::Error) -> Trouble {
        match e.kind() {
            std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded => Trouble::Full,
            _ => Trouble::unreadable(file, e),
        }
    }

    fn unreadable(file: &Path, why: impl ToString) -> Trouble {
        Trouble::Unreadable { file: file.to_path_buf(), why: why.to_string() }
    }
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Trouble::Busy => crate::tr!("同步记录正被另一个程序使用", "Another program is using the sync records"),
            Trouble::Full => crate::tr!("磁盘满了，写不了同步记录", "The disk is full, the sync records can't be written"),
            Trouble::NoLocks => crate::tr!("数据文件夹所在的地方没有系统锁", "There are no file locks where the data folder is"),
            Trouble::Unreadable { file, why } => crate::tr!("读写不了同步记录 {}：{why}", "Can't read or write the sync records in {}: {why}", file.display()),
            Trouble::Broken(_) => crate::tr!("同步记录坏了", "The sync records are damaged"),
        };
        f.write_str(&text)
    }
}
impl std::error::Error for Trouble {}

/// Whether there is a database, also where it can't be used. An error when that
/// can't be told: then there may be one.
pub fn is_there() -> Result<bool, Trouble> {
    let dir = paths::data_dir();
    let _ = std::fs::create_dir_all(&dir);
    db::is_there(&db::path(&dir))
}

/// All of them. `None`: there is no database yet.
pub fn book() -> Result<Option<Book>, Trouble> {
    Desk::at(paths::data_dir())?.read(db::book)
}

/// The number of the last write, and the record of this game: `None` when it
/// has none. Quicker than all of them.
pub fn one(key: &str) -> Result<Option<(u64, Option<String>)>, Trouble> {
    Desk::at(paths::data_dir())?.read(|db| {
        let (own, games) = db::own(db)?;
        Ok((own.rev, db::row(db, &games, key)?.map(|row| row.record)))
    })
}

/// Writes all of this in one piece, and says its number. A game with `None` has
/// no record any more; those that aren't named keep theirs. Nothing is written
/// when what is there is broken.
///
/// Whoever calls it has `state.lock`. `above`: the number in `state.json`. When it
/// is greater than the one here, the database went back to what it was, and every
/// game that isn't the same in both has to be among these. With only one of them
/// the others would stay as they were, under a number greater than any: nobody
/// could tell any more.
pub fn change(above: u64, device: &str, games: &BTreeMap<String, Option<String>>) -> Result<u64, Trouble> {
    Desk::at(paths::data_dir())?.write(|db| {
        let (own, there) = db::own(db)?;
        let rev = next(own.rev.max(above))?;
        db::enter(db, &there, rev, device, games.iter().map(|(key, record)| (key, record.as_ref())))?;
        Ok(rev)
    })
}

/// The number after `last`: not less than the time either, in milliseconds, so
/// that what is made from old files that lost theirs has a greater one than
/// there ever was. After the last one that the database can have there is none:
/// two writes with the same number couldn't be told apart.
pub fn next(last: u64) -> Result<u64, Trouble> {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    match last < i64::MAX as u64 {
        true => Ok((last + 1).max(now)),
        false => Err(Trouble::unreadable(
            &db::path(&paths::data_dir()),
            crate::tr!("编号 {last} 已经是最后一个，不能再写", "its number {last} is the last one there is, nothing more can be written"),
        )),
    }
}
