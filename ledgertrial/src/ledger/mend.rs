//! A broken database: what is still good is kept, the rest has to be made
//! again by whoever knows how.

use super::db::{self, Desk, Fault};
use super::{Row, Trouble};
use crate::{logger, moment, paths, util};
use rusqlite::backup::{Backup, StepResult};
use rusqlite::config::DbConfig;
use rusqlite::{Connection, OpenFlags};
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

/// What [`mend`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mended {
    /// The games of `known` whose records are gone.
    pub lost: Vec<String>,
    /// The database as it was. Only the last one is kept.
    pub copy: PathBuf,
}

/// Mends the database when it is broken. `None`: nothing is wrong with it (any
/// more). Another program may have been quicker, or the disk didn't answer
/// for a moment.
///
/// `known`: the games that the old files know, with the [`Row::rev`] they have
/// for them. A row with a smaller one is older than that, and no good.
///
/// Other programs wait meanwhile: what they wrote between the last look at the
/// broken database and the new one taking its place would be gone.
pub fn mend(known: &BTreeMap<String, u64>) -> Result<Option<Mended>, Trouble> {
    let desk = Desk::take(&paths::data_dir(), true)?;
    let looks = || match desk.read(db::check) {
        Err(Trouble::Broken(what)) => Ok(Some(what)),
        done => done.map(|_| None),
    };
    if looks()?.is_none() {
        return Ok(None);
    }
    // SQLite says the same when only the disk is at fault, or the system. When they give the whole file, and it is
    // broken still, it is what is in it.
    let whole = moment::read(desk.file()).map_err(|e| Trouble::of(&desk.file(), &e))?;
    let Some(what) = looks()? else { return Ok(None) };
    let copy = keep(&desk.file(), &whole)?;
    let mut rows = salvage(&desk, known);
    rows.retain(|key, row| known.get(key).is_none_or(|rev| row.rev >= *rev));
    replace(&desk, &rows)?;
    desk.read(db::check)?;
    let lost: Vec<String> = known.keys().filter(|key| !rows.contains_key(*key)).cloned().collect();
    logger::log("sync", format!("the sync records were damaged ({what}): kept {}, lost {}, as it was: {}", rows.len(), lost.len(), copy.display()));
    Ok(Some(Mended { lost, copy }))
}

/// Puts what was in the broken database next to it.
fn keep(file: &Path, whole: &[u8]) -> Result<PathBuf, Trouble> {
    let mut name = file.as_os_str().to_os_string();
    name.push(".broken");
    let copy = PathBuf::from(name);
    util::atomic_write(&copy, whole).map_err(|e| match e.chain().find_map(|e| e.downcast_ref::<io::Error>()) {
        Some(says) => Trouble::of(&copy, says),
        None => Trouble::Unreadable { file: copy.clone(), why: format!("{e:#}") },
    })?;
    Ok(copy)
}

/// The rows that can still be read whole.
fn salvage(desk: &Desk, known: &BTreeMap<String, u64>) -> BTreeMap<String, Row> {
    let mut rows: BTreeMap<String, Row> = BTreeMap::new();
    let mut keep = |key: String, row: Row| match rows.get(&key) {
        // A page as it was earlier can have it a second time.
        Some(newer) if newer.rev >= row.rev => {}
        _ => drop(rows.insert(key, row)),
    };
    // What stops one way doesn't stop another: through the table from both ends, as far as it goes, then one by one.
    let _ = desk.with(OpenFlags::empty(), |db| {
        // One that is cut off is only read when SQLite is told that its header may be wrong.
        db.execute_batch("PRAGMA writable_schema=ON")?;
        for order in ["ASC", "DESC"] {
            let Ok(mut found) = db.prepare(&format!("{} ORDER BY rowid {order}", db::ROWS)) else { continue };
            let Ok(mut all) = found.query([]) else { continue };
            while let Ok(Some(row)) = all.next() {
                let Ok(key) = row.get::<_, String>(3) else { continue };
                if let Ok(row) = db::sound(&key, row) {
                    keep(key, row);
                }
            }
        }
        for key in known.keys() {
            if let Ok(Some(row)) = db::row(db, key) {
                keep(key.clone(), row);
            }
        }
        Ok(())
    });
    rows
}

/// Puts a whole database in the place of the broken one, with SQLite's own
/// function for it: in one transaction in that same file. When this program is
/// ended before it is done, the next one finds the broken one again. (Another
/// file under its name would leave whoever has the old one open writing into
/// that: howtocorrupt.html, 2.5.)
fn replace(desk: &Desk, rows: &BTreeMap<String, Row>) -> Result<(), Trouble> {
    desk.with(OpenFlags::empty(), |broken| {
        let mut whole = Connection::open_in_memory()?;
        let all = whole.transaction()?;
        db::lay_out(&all)?;
        for (key, row) in rows {
            db::put(&all, key, row, false)?;
        }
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
