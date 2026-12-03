//! Which of a game's files are the ones the user picked in their Google
//! Drive: by content. Drive says the MD5 of each file, so a wrong file of the
//! right size (every disc of a console has one size) is told apart now, not
//! when a restore finds out.

use super::{components, Cancelled};
use crate::cloud::gdrive::Picked;
use anyhow::{anyhow, Context, Result};
use md5::{Digest, Md5};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// A file of the game: its place in the backup, where it is, its size.
pub struct GameFile {
    pub logical: String,
    pub path: PathBuf,
    pub size: u64,
}

impl From<components::PlannedFile> for GameFile {
    fn from(f: components::PlannedFile) -> Self {
        GameFile { logical: f.logical, path: f.abs, size: f.size }
    }
}

fn md5_of(path: &Path, cancel: &AtomicBool) -> Result<String> {
    let mut file = std::fs::File::open(path).with_context(|| crate::tr!("无法读取 {}", "Can't read {}", path.display()))?;
    let mut hash = Md5::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(anyhow!(Cancelled));
        }
        match file.read(&mut buf)? {
            0 => return Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect()),
            n => hash.update(&buf[..n]),
        }
    }
}

/// The game's files that are among the picked ones: their place in the
/// backup → the copy's place in the cloud. Only files of a picked one's size
/// are read.
pub fn find(files: &[GameFile], picked: &[Picked], cancel: &AtomicBool) -> Result<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    for f in files {
        let mut same_size = picked.iter().filter(|p| p.size == f.size && p.md5.is_some()).peekable();
        if same_size.peek().is_none() {
            continue;
        }
        let md5 = md5_of(&f.path, cancel)?;
        if let Some(p) = same_size.find(|p| p.md5.as_deref().is_some_and(|m| m.eq_ignore_ascii_case(&md5))) {
            out.insert(f.logical.clone(), p.path());
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_is_told_by_its_content() {
        let tmp = tempfile::tempdir().unwrap();
        let file = |name: &str, data: &[u8]| {
            let path = tmp.path().join(name);
            std::fs::write(&path, data).unwrap();
            GameFile { logical: format!("{{content}}/{name}"), path, size: data.len() as u64 }
        };
        let picked = |id: &str, name: &str, data: &[u8]| Picked {
            id: id.into(),
            name: name.into(),
            size: data.len() as u64,
            md5: Some(Md5::digest(data).iter().map(|b| format!("{b:02X}")).collect()),
        };
        let files = [file("disc1.iso", b"disc one"), file("disc2.iso", b"disc two"), file("movie.bik", b"a movie")];
        let cancel = AtomicBool::new(false);
        let found = |picked: &[Picked]| find(&files, picked, &cancel).unwrap().into_iter().collect::<Vec<_>>();
        // Called something else there; its name doesn't matter.
        let got = found(&[picked("b", "Game (Disc 2).iso", b"disc two"), picked("c", "disc1.iso", b"disc xxx")]);
        assert_eq!(got, [("{content}/disc2.iso".to_string(), "b/Game (Disc 2).iso".to_string())], "the same size and name isn't the same file");
        // A folder or a Google document has nothing to compare.
        assert!(found(&[Picked { md5: None, ..picked("d", "movie.bik", b"a movie") }]).is_empty());
        assert!(find(&files, &[picked("d", "x", b"a movie")], &AtomicBool::new(true)).is_err(), "cancelled");
    }
}
