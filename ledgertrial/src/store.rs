//! The records, through step 3a's module as it is (src/ledger/): one row per game, the record in it as JSON.
use crate::{ledger, paths};
pub use ledger::Trouble;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub rev: u64,
    pub record: Value,
}

pub struct Store {
    dir: PathBuf,
}

fn row(r: ledger::Row) -> Row {
    Row { rev: r.rev, record: serde_json::from_str(&r.record).expect("what is in a row that has the right checksum was written by us") }
}

impl Store {
    pub fn new(dir: &Path) -> Store {
        Store { dir: dir.to_path_buf() }
    }
    pub fn path(&self) -> PathBuf {
        self.dir.join("sync.db")
    }
    pub fn read(&self, key: &str) -> Result<Option<Row>, Trouble> {
        paths::go_to(&self.dir);
        Ok(ledger::read(key)?.map(row))
    }
    /// The number of each record: what a page that has seen them before needs to know which to read again.
    pub fn revs(&self) -> Result<BTreeMap<String, u64>, Trouble> {
        paths::go_to(&self.dir);
        ledger::revs()
    }
    pub fn all(&self) -> Result<BTreeMap<String, Row>, Trouble> {
        paths::go_to(&self.dir);
        Ok(ledger::read_all()?.into_iter().map(|(k, r)| (k, row(r))).collect())
    }
    /// `was`: the number of the row it was made from. `above`: the one the old files have. Says its new number.
    pub fn write(&self, key: &str, was: Option<u64>, above: u64, record: &Value) -> Result<u64, Trouble> {
        paths::go_to(&self.dir);
        ledger::write(key, was, above, &record.to_string())
    }
    /// Whether it was damaged, and is mended now.
    pub fn mend(&self, known: &BTreeMap<String, u64>) -> Result<bool, Trouble> {
        paths::go_to(&self.dir);
        Ok(ledger::mend(known)?.is_some())
    }
}
