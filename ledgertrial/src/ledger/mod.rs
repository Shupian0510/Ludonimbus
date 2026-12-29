//! The sync records: what this device knows of each game's saves, one row per
//! game in `sync.db` in the data folder, a database of SQLite's.
//!
//! Nothing uses it yet. What a record says, and which steps of a sync go by
//! it, comes with #361; the settings stay in `config.json`, the saves that
//! wait in `pending/`.
//!
//! What whoever uses it must know:
//! - **This module alone opens the file.** On Linux a program that opens and
//!   closes it in any other way, only to copy it, lets go of the locks that it
//!   has on it itself, and another one can write meanwhile
//!   (<https://sqlite.org/howtocorrupt.html>, 2.2). And a copy made while
//!   somebody writes is broken (1.2). `scripts/check-engineering.mjs` looks for
//!   the name.
//! - **Not to be read is not the same as not there.** `Ok(None)` is a game that
//!   has no record. While a [`Trouble`] lasts nobody knows, and nothing may be
//!   decided as if there were none. Nor when `state.json` has a number for it,
//!   or a greater one: then the database was deleted, or put back as it was.
//! - **Only a broken one is mended** ([`mend`]). What it couldn't keep has to
//!   be made again from the old files and the cloud.
//! - Who may change the record of a game is a matter of that game's lock, as
//!   for its saves. The database is open for a few milliseconds each time and
//!   never while anybody waits: for the network, a game's lock, the user.
//! - The database first, then `state.json`, which has the number of the row
//!   beside what it says. An older version leaves that number out, so one can
//!   tell that it was here.

mod db;
mod mend;
mod queue;

pub use mend::{mend, Mended};

use crate::paths;
use db::{Desk, Fault};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// What the database has for one game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// Greater with every write, and never less than the time it was written
    /// at, in milliseconds.
    pub rev: u64,
    /// A piece of JSON. What is in it is no business of this module.
    pub record: String,
}

/// Why the records can't be had now, or not be written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    /// Other programs had it for ten seconds.
    Busy,
    /// There is no room on the disk. What was to be written isn't there, the
    /// rest is as it was.
    Full,
    /// The system doesn't let us, or the disk doesn't answer, or a program has
    /// it that can't be seen from here. After a write that ended like this, it
    /// may be there or not: read again.
    Unreadable { file: PathBuf, why: String },
    /// A newer version has written it. Left as it is.
    Newer,
    /// Its content can't be right: [`mend`]. What was found goes to the log.
    Broken(String),
    /// The record isn't the one that the new one was made from: read again.
    Changed,
}

impl Trouble {
    fn of(file: &Path, e: &std::io::Error) -> Trouble {
        match queue::is_full(e) {
            true => Trouble::Full,
            false => Trouble::Unreadable { file: file.to_path_buf(), why: e.to_string() },
        }
    }
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Trouble::Busy => crate::tr!("同步记录正被另一个程序使用", "Another program is using the sync records"),
            Trouble::Full => crate::tr!("磁盘满了，写不了同步记录", "The disk is full, the sync records can't be written"),
            Trouble::Unreadable { file, why } => crate::tr!("读写不了同步记录 {}：{why}", "Can't read or write the sync records in {}: {why}", file.display()),
            Trouble::Newer => {
                crate::tr!("同步记录是更新的版本写的，请更新 Ludonimbus", "A newer version has written the sync records. Please update Ludonimbus")
            }
            Trouble::Broken(_) => crate::tr!("同步记录坏了", "The sync records are damaged"),
            Trouble::Changed => crate::tr!("另一个程序刚改过这款游戏的同步记录", "Another program has just changed the sync record of this game"),
        };
        f.write_str(&text)
    }
}
impl std::error::Error for Trouble {}

/// The record of a game. `None`: it has none.
pub fn read(key: &str) -> Result<Option<Row>, Trouble> {
    Ok(Desk::take(&paths::data_dir(), false)?.read(|db| db::row(db, key))?.flatten())
}

/// The records of all games.
pub fn read_all() -> Result<BTreeMap<String, Row>, Trouble> {
    Ok(Desk::take(&paths::data_dir(), false)?.read(db::every_row)?.unwrap_or_default())
}

/// [`Row::rev`] of every game: what a list has to read anew when it knows the
/// records from before. Much quicker than reading them. All games are there,
/// but nothing tells when a number is wrong.
pub fn revs() -> Result<BTreeMap<String, u64>, Trouble> {
    Ok(Desk::take(&paths::data_dir(), false)?.read(db::every_rev)?.unwrap_or_default())
}

/// Writes the record of a game, and says its new [`Row::rev`]. One that says
/// the same as before isn't written again.
///
/// `was`: the `rev` of the row it was made from, `None` when there was none.
/// `above`: the one that the old files have for this game, 0 when they have
/// none. It can be greater, when the database was put back as it was earlier.
pub fn write(key: &str, was: Option<u64>, above: u64, record: &str) -> Result<u64, Trouble> {
    Desk::take(&paths::data_dir(), true)?.write(|db| {
        let there = db::row(db, key)?;
        if there.as_ref().map(|row| row.rev) != was {
            return Err(Fault::Is(Trouble::Changed));
        }
        match there {
            Some(row) if row.record == record && row.rev >= above => Ok(row.rev),
            _ => {
                let row = Row { rev: next(was.unwrap_or(0).max(above)), record: record.to_string() };
                db::put(db, key, &row, was.is_some())?;
                Ok(row.rev)
            }
        }
    })
}

/// The number after `last`: not less than the time either, so that one made
/// from old files that lost theirs is greater than any there was.
fn next(last: u64) -> u64 {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    last.saturating_add(1).max(now)
}

pub mod trial;
