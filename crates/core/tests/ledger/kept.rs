//! Puts the sync records back as they were, as when a program is ended before
//! it writes them. For tests elsewhere too, that may not name the database's
//! file: `#[path = "ledger/kept.rs"] mod kept;`.

use std::fs;
use std::path::{Path, PathBuf};

/// `state.json` and the database as they were. Nobody may have that one open
/// while it is kept or put back.
pub struct Kept(Vec<(PathBuf, Option<Vec<u8>>)>);

impl Kept {
    pub fn of(dir: &Path) -> Kept {
        let files = ["state.json", "sync.db", "sync.db-journal"].map(|name| dir.join(name));
        Kept(files.into_iter().map(|file| (file.clone(), file.exists().then(|| fs::read(file).unwrap()))).collect())
    }

    pub fn put_back(&self) {
        for (file, was) in &self.0 {
            match was {
                Some(was) => fs::write(file, was).unwrap(),
                None if file.exists() => fs::remove_file(file).unwrap(),
                None => {}
            }
        }
    }
}
