//! A broken database: it is made anew from what `state.json` says.

use super::db::{self, Desk, Fault, Sums};
use super::{next, Trouble};
use crate::{logger, paths, util};
use rusqlite::backup::{Backup, StepResult};
use rusqlite::config::DbConfig;
use rusqlite::{Connection, OpenFlags};
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

/// Makes the database anew when it is broken, with all of this and nothing
/// else, and says the number of that write. What was there is kept as
/// `sync.db.broken`. `None`: nothing is wrong with it (any more). Another
/// program may have been quicker, or the disk didn't answer for a moment.
///
/// Whoever calls it has `state.lock`, and read there what it is made from.
/// `above`: the number that it has there.
pub fn start_over(above: u64, device: &str, games: &BTreeMap<String, String>) -> Result<Option<u64>, Trouble> {
    let desk = Desk::at(paths::data_dir())?;
    let looks = || match desk.read(db::check) {
        Err(Trouble::Broken(what)) => Ok(Some(what)),
        done => done.map(|_| None),
    };
    if looks()?.is_none() {
        return Ok(None);
    }
    // SQLite says the same when only the disk is at fault, or the system. When they give the whole file, and it is
    // broken still, it is what is in it.
    let whole = desk.whole()?;
    let Some(what) = looks()? else { return Ok(None) };
    let rev = next(above)?;
    let copy = keep(&desk.file(), &whole)?;
    replace(&desk, rev, device, games)?;
    desk.read(db::check)?;
    logger::log("sync", format!("the sync records were damaged ({what}): made anew with {} games, as it was: {}", games.len(), copy.display()));
    Ok(Some(rev))
}

/// Puts what was in the broken database next to it. Only the last one is kept.
fn keep(file: &Path, whole: &[u8]) -> Result<PathBuf, Trouble> {
    let mut name = file.as_os_str().to_os_string();
    name.push(".broken");
    let copy = PathBuf::from(name);
    util::atomic_write(&copy, whole).map_err(|e| match e.chain().find_map(|e| e.downcast_ref::<io::Error>()) {
        Some(says) => Trouble::of(&copy, says),
        None => Trouble::unreadable(&copy, format!("{e:#}")),
    })?;
    Ok(copy)
}

/// Puts a whole database in the place of the broken one, with SQLite's own
/// function for it: in one transaction in that same file. When this program is
/// ended before it is done, the next one finds the broken one again. (Another
/// file under its name would leave whoever has the old one open writing into
/// that: howtocorrupt.html, 2.5.)
fn replace(desk: &Desk, rev: u64, device: &str, games: &BTreeMap<String, String>) -> Result<(), Trouble> {
    desk.with(OpenFlags::empty(), |broken| {
        let mut whole = Connection::open_in_memory()?;
        let all = whole.transaction()?;
        db::lay_out(&all)?;
        db::enter(&all, &Sums::new(), rev, device, games.iter().map(|(key, record)| (key, Some(record))))?;
        all.commit()?;
        // Else its header is read first, and nothing can be written over that.
        broken.set_db_config(DbConfig::SQLITE_DBCONFIG_RESET_DATABASE, true)?;
        db::safely(broken)?;
        let done = Backup::new(&whole, broken)?.step(-1)?;
        match done {
            StepResult::Done => Ok(()),
            _ => Err(Fault::Is(Trouble::Busy)),
        }
    })
}
