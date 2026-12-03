//! Which of a game's files are among those the user chose in their cloud: by
//! content, whatever they are called there. A wrong file of the right size
//! (every disc of a console has one size) is told apart now, not when a
//! restore finds out.
//!
//! Google Drive says the MD5 of each file ([`find`]). Other clouds don't, or
//! not reliably, so a few places of the file are read and compared
//! ([`find_in`]); a restore still checks all of it.

use super::format::Piece;
use super::{components, Cancelled};
use crate::cloud::gdrive::Picked;
use crate::cloud::is_unavailable;
use crate::cloud::part;
use crate::cloud::store::Store;
use anyhow::{anyhow, Context, Result};
use md5::{Digest, Md5};
use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

/// Bytes compared at each place.
const SAMPLE: u64 = 64 * 1024;
/// At most so many folders are walked, and so many copies of a file's size
/// looked into.
const MAX_FOLDERS: usize = 300;
const MAX_CANDIDATES: usize = 40;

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

/// A file in the user's cloud: its place there, its size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudFile {
    pub path: String,
    pub size: u64,
}

fn stop(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) {
        return Err(anyhow!(Cancelled));
    }
    Ok(())
}

/// The files of `min` bytes and more below `dir` (`""` = all). A folder below
/// it that may not be listed (a drive has some) is left out.
pub fn under(outside: &dyn Store, dir: &str, min: u64, cancel: &AtomicBool) -> Result<Vec<CloudFile>> {
    let mut out = Vec::new();
    let mut todo = std::collections::VecDeque::from([dir.trim_matches('/').to_string()]);
    let mut walked = 0;
    while let Some(d) = todo.pop_front() {
        stop(cancel)?;
        walked += 1;
        if walked > MAX_FOLDERS {
            break;
        }
        let entries = match outside.list(&d) {
            Err(e) if walked > 1 && !is_unavailable(&e) => {
                crate::logger::log("game-backup", format!("left out a folder in the cloud: {e:#}"));
                continue;
            }
            listed => listed?,
        };
        for e in entries {
            let path = if d.is_empty() { e.name.clone() } else { format!("{d}/{}", e.name) };
            if e.is_dir {
                todo.push_back(path);
            } else if e.size >= min {
                out.push(CloudFile { path, size: e.size });
            }
        }
    }
    Ok(out)
}

/// The files at these places; those that aren't there are left out.
pub fn at(outside: &dyn Store, paths: &[String]) -> Result<Vec<CloudFile>> {
    let mut listings = HashMap::new();
    let mut out = Vec::new();
    for path in paths {
        let path = path.trim_matches('/');
        let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
        if !listings.contains_key(dir) {
            listings.insert(dir, outside.list(dir)?);
        }
        out.extend(listings[dir].iter().filter(|e| !e.is_dir && e.name == name).map(|e| CloudFile { path: path.to_string(), size: e.size }));
    }
    Ok(out)
}

/// `there` without the game's own files, for a cloud that is the folder `base`
/// on this device: they are no copies of themselves.
pub fn not_own(there: Vec<CloudFile>, base: &Path, files: &[GameFile]) -> Vec<CloudFile> {
    let own: std::collections::HashSet<PathBuf> = files.iter().filter_map(|f| f.path.canonicalize().ok()).collect();
    let is_own = |c: &CloudFile| files.iter().any(|f| f.size == c.size) && base.join(&c.path).canonicalize().is_ok_and(|p| own.contains(&p));
    there.into_iter().filter(|c| !is_own(c)).collect()
}

/// Where a file of `size` bytes is compared: its start, its end and, the
/// bigger it is, more places in between.
fn places(size: u64) -> Vec<u64> {
    if size <= SAMPLE {
        return vec![0];
    }
    let steps = (size / (64 << 20)).clamp(2, 15);
    (0..=steps).map(|i| ((size - SAMPLE) as u128 * i as u128 / steps as u128) as u64).collect()
}

/// Whether the file at `path` in the cloud is the local one, as far as a few
/// places tell. `None`: this cloud gives whole files only.
fn same(outside: &dyn Store, path: &str, local: &mut std::fs::File, size: u64, cancel: &AtomicBool) -> Result<Option<bool>> {
    let len = size.min(SAMPLE);
    for from in places(size) {
        stop(cancel)?;
        let there = match outside.open_part(path, from, Some(len)) {
            None => return Ok(None),
            Some(opened) => match opened? {
                None => return Ok(Some(false)),
                Some(p) => match part::bytes(p, from, len as usize)? {
                    None => return Ok(None),
                    Some(b) => b,
                },
            },
        };
        let mut here = vec![0u8; len as usize];
        local.seek(SeekFrom::Start(from))?;
        local.read_exact(&mut here)?;
        if here != there {
            return Ok(Some(false));
        }
    }
    Ok(Some(true))
}

/// The pieces of the local file at `path` a copy of it is told by.
pub fn pieces(path: &Path, size: u64) -> Result<Vec<Piece>> {
    let mut file = std::fs::File::open(path)?;
    let mut buf = vec![0u8; size.min(SAMPLE) as usize];
    places(size)
        .into_iter()
        .map(|from| {
            file.seek(SeekFrom::Start(from))?;
            file.read_exact(&mut buf)?;
            Ok(Piece { from, len: buf.len() as u64, hash: blake3::hash(&buf).to_hex().to_string() })
        })
        .collect()
}

/// Whether the file at `path` in the cloud has these pieces. `None`: nothing
/// to tell by, or this cloud gives whole files only.
pub fn has_pieces(outside: &dyn Store, path: &str, pieces: &[Piece], cancel: &AtomicBool) -> Result<Option<bool>> {
    for p in pieces {
        stop(cancel)?;
        let there = match outside.open_part(path, p.from, Some(p.len)) {
            None => return Ok(None),
            Some(opened) => match opened? {
                None => return Ok(Some(false)),
                Some(part) => match part::bytes(part, p.from, p.len as usize)? {
                    None => return Ok(None),
                    Some(b) => b,
                },
            },
        };
        if blake3::hash(&there).to_hex().as_str() != p.hash {
            return Ok(Some(false));
        }
    }
    Ok((!pieces.is_empty()).then_some(true))
}

fn name_of(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

pub fn same_name(path: &str, name: &str) -> bool {
    name_of(path).to_lowercase() == name.to_lowercase()
}

/// The files of this size, the same name first.
pub fn candidates<'a>(there: &'a [CloudFile], size: u64, name: &str) -> Vec<&'a CloudFile> {
    let mut of_size: Vec<&CloudFile> = there.iter().filter(|c| c.size == size).collect();
    of_size.sort_by_key(|c| !same_name(&c.path, name));
    of_size.truncate(MAX_CANDIDATES);
    of_size
}

/// What `one` finds for each of `items`, a few at a time: most of it is
/// waiting for the cloud.
pub fn each<T: Sync>(items: &[T], one: impl Fn(&T) -> Result<Option<(String, String)>> + Sync) -> Result<BTreeMap<String, String>> {
    let next = AtomicUsize::new(0);
    let found = Mutex::new(Ok(BTreeMap::new()));
    std::thread::scope(|s| {
        for _ in 0..items.len().min(4) {
            s.spawn(|| {
                while let Some(item) = items.get(next.fetch_add(1, Ordering::SeqCst)) {
                    let got = one(item);
                    let mut found = found.lock().unwrap_or_else(|e| e.into_inner());
                    let Ok(all) = found.as_mut() else { return };
                    match got {
                        Ok(Some((k, v))) => drop(all.insert(k, v)),
                        Ok(None) => {}
                        Err(e) => {
                            *found = Err(e);
                            return;
                        }
                    }
                }
            });
        }
    });
    found.into_inner().unwrap_or_else(|e| e.into_inner())
}

/// The game's files that are among those of the cloud: their place in the
/// backup → the copy's place in the cloud. In a cloud that gives whole files
/// only, the one of the same name and size.
pub fn find_in(outside: &dyn Store, files: &[GameFile], there: &[CloudFile], cancel: &AtomicBool) -> Result<BTreeMap<String, String>> {
    each(files, |f| {
        let mine = f.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let of_size = candidates(there, f.size, &mine);
        if of_size.is_empty() {
            return Ok(None);
        }
        let mut local = std::fs::File::open(&f.path).with_context(|| crate::tr!("无法读取 {}", "Can't read {}", f.path.display()))?;
        for c in of_size {
            if same(outside, &c.path, &mut local, f.size, cancel)?.unwrap_or_else(|| same_name(&c.path, &mine)) {
                return Ok(Some((f.logical.clone(), c.path.clone())));
            }
        }
        Ok(None)
    })
}

/// BLAKE3 of a file, as in manifests ([`super::restore::hash_file`]).
pub fn blake3_of(path: &Path, cancel: &AtomicBool) -> Result<String> {
    let mut hash = blake3::Hasher::new();
    read_all(path, cancel, |b| {
        hash.update(b);
    })?;
    Ok(hash.finalize().to_hex().to_string())
}

fn md5_of(path: &Path, cancel: &AtomicBool) -> Result<String> {
    let mut hash = Md5::new();
    read_all(path, cancel, |b| hash.update(b))?;
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn read_all(path: &Path, cancel: &AtomicBool, mut take: impl FnMut(&[u8])) -> Result<()> {
    let failed = || crate::tr!("无法读取 {}", "Can't read {}", path.display());
    let mut file = std::fs::File::open(path).with_context(failed)?;
    let mut buf = vec![0u8; 1 << 20];
    loop {
        stop(cancel)?;
        match file.read(&mut buf).with_context(failed)? {
            0 => return Ok(()),
            n => take(&buf[..n]),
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

    #[test]
    fn a_bigger_file_is_compared_at_more_places() {
        assert_eq!(places(10), [0]);
        assert_eq!(places(SAMPLE), [0]);
        assert_eq!(places(1 << 20), [0, ((1 << 20) - SAMPLE) / 2, (1 << 20) - SAMPLE]);
        let dvd = places(4_700_000_000);
        assert_eq!((dvd.len(), dvd[15]), (16, 4_700_000_000 - SAMPLE));
        assert!(dvd.windows(2).all(|w| w[0] < w[1]));
    }
}
