//! Where the big files of a restore come from: from the backup, from the place
//! in the user's cloud the backup points at, or from a copy the user chooses
//! on this device or in their cloud ([`Targets::provided`],
//! [`Targets::from_cloud`]). A chosen copy is told by its content, whatever it
//! is called: one on this device by its hash, one in the cloud by a few
//! pieces of it whose hashes the backup knows. A restore checks all of it
//! before it takes the file's place.

use super::backup::BIG_FILE;
use super::copies::{self, CloudFile};
use super::format::{Attachment, Component, External, Kind, Manifest, Piece, Summary};
use super::remote;
use super::restore::{cloud_has, hash_file, spans, wanted_kind, Placement, Targets};
use crate::cloud::store::Store;
use anyhow::Result;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "BackupSource")]
pub enum Source {
    /// Nowhere: the user has to choose a copy.
    User,
    /// The place in the cloud the backup points at.
    Cloud,
    Backup,
}

/// A big file of a restore.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "BackupRestoreFile")]
pub struct RestoreFile {
    /// Its place in the backup: the key in [`Targets::provided`] and [`Targets::from_cloud`].
    pub logical: String,
    pub name: String,
    pub size: u64,
    /// Where it comes from when the user chooses no copy.
    pub source: Source,
    /// Where it was in the cloud, when the backup pointed there.
    pub cloud: Option<String>,
    pub attachment: Option<Attachment>,
}

/// What a copy is told by.
#[derive(Debug, Clone)]
pub struct Wanted {
    pub logical: String,
    pub name: String,
    pub size: u64,
    /// BLAKE3 of the content.
    pub hash: String,
    pub pieces: Vec<Piece>,
}

/// Up to three of a file's chunks, small ones spread over it.
fn few(mut chunks: Vec<Piece>) -> Vec<Piece> {
    chunks.sort_by_key(|p| p.from);
    let third = chunks.len().div_ceil(3).max(1);
    chunks.chunks(third).filter_map(|c| c.iter().min_by_key(|p| p.len)).cloned().collect()
}

/// The chunks that are all of one big file, by file.
fn whole_chunks(c: &Component) -> HashMap<usize, Vec<Piece>> {
    let mut out: HashMap<usize, Vec<Piece>> = HashMap::new();
    if !c.files.iter().any(|f| f.x.is_none() && f.s >= BIG_FILE) {
        return out;
    }
    for (spans, ch) in spans(c).iter().zip(&c.chunks) {
        if let [(fi, from, _, len)] = spans[..] {
            if c.files[fi].s >= BIG_FILE && len as u64 == ch.s {
                out.entry(fi).or_default().push(Piece { from, len: ch.s, hash: ch.h.clone() });
            }
        }
    }
    out
}

/// The files of a restore to `t` the user may choose a copy of: those kept
/// outside the chunks and the game's big ones.
fn all<'m>(m: &'m Manifest, t: &Targets) -> Vec<(Wanted, Option<&'m External>)> {
    let mut out = Vec::new();
    for c in m.components.iter().filter(|c| wanted_kind(c.kind, t)) {
        let mut chunks = whole_chunks(c);
        for (fi, f) in c.files.iter().enumerate() {
            let pieces = match &f.x {
                Some(x) => x.pieces.clone(),
                None if f.s >= BIG_FILE && matches!(c.kind, Kind::Content | Kind::Folder) => few(chunks.remove(&fi).unwrap_or_default()),
                None => continue,
            };
            let name = f.p.rsplit('/').next().unwrap_or(&f.p).to_string();
            out.push((Wanted { logical: f.p.clone(), name, size: f.s, hash: f.h.clone(), pieces }, f.x.as_ref()));
        }
    }
    out
}

/// The big files of a restore of `summary` to `targets`, those the user has
/// to choose first, then by size. One kept outside the chunks that is in its
/// place with the right content is left out.
pub fn list(store: &dyn Store, outside: Option<&dyn Store>, key: &str, summary: &Summary, targets: &Targets) -> Result<Vec<RestoreFile>> {
    let m = remote::read_manifest(store, key, summary)?;
    let place = Placement::new(&m, targets, &super::settings(key).extra_content);
    let mut seen = HashMap::new();
    let mut out = Vec::new();
    for (w, x) in all(&m, targets) {
        let source = match x {
            None => Source::Backup,
            Some(x) => {
                let dest = place.resolve(&w.logical)?;
                if std::fs::metadata(&dest).is_ok_and(|md| md.is_file() && md.len() == w.size) && hash_file(&dest).is_ok_and(|h| h == w.hash) {
                    continue;
                }
                match x.cloud.as_deref().zip(outside) {
                    Some((path, o)) if cloud_has(o, path, w.size, &mut seen) => Source::Cloud,
                    _ => Source::User,
                }
            }
        };
        let (cloud, attachment) = x.map(|x| (x.cloud.clone(), x.attachment.clone())).unwrap_or_default();
        out.push(RestoreFile { logical: w.logical, name: w.name, size: w.size, source, cloud, attachment });
    }
    out.sort_by(|a, b| a.source.eq(&Source::User).cmp(&b.source.eq(&Source::User)).reverse().then(b.size.cmp(&a.size)).then(a.logical.cmp(&b.logical)));
    Ok(out)
}

/// [`list`], only those the user has to choose.
pub fn needs(store: &dyn Store, outside: Option<&dyn Store>, key: &str, summary: &Summary, targets: &Targets) -> Result<Vec<RestoreFile>> {
    Ok(list(store, outside, key, summary, targets)?.into_iter().filter(|f| f.source == Source::User).collect())
}

/// What copies of a restore's big files are told by.
pub fn wanted(store: &dyn Store, key: &str, summary: &Summary, targets: &Targets) -> Result<Vec<Wanted>> {
    let m = remote::read_manifest(store, key, summary)?;
    Ok(all(&m, targets).into_iter().map(|(w, _)| w).collect())
}

/// The wanted files among those of the cloud: their place in the backup → the
/// copy's place in the cloud. Where nothing can be compared (an older backup
/// without pieces, a cloud that gives whole files only), the one of the same
/// name and size, or the only one of its size for `want`.
pub fn find_in_cloud(outside: &dyn Store, wanted: &[Wanted], there: &[CloudFile], want: Option<&str>, cancel: &AtomicBool) -> Result<BTreeMap<String, String>> {
    copies::each(wanted, |w| {
        let of_size = copies::candidates(there, w.size, &w.name);
        let only = want == Some(w.logical.as_str()) && of_size.len() == 1;
        for c in of_size {
            let is = copies::has_pieces(outside, &c.path, &w.pieces, cancel)?;
            if is.unwrap_or_else(|| only || copies::same_name(&c.path, &w.name)) {
                return Ok(Some((w.logical.clone(), c.path.clone())));
            }
        }
        Ok(None)
    })
}

/// The wanted files among `paths` on this device.
pub fn find_here(wanted: &[Wanted], paths: &[PathBuf], cancel: &AtomicBool) -> Result<BTreeMap<String, PathBuf>> {
    let mut out = BTreeMap::new();
    for path in paths {
        let Ok(md) = std::fs::metadata(path) else { continue };
        if !md.is_file() || !wanted.iter().any(|w| w.size == md.len()) {
            continue;
        }
        let hash = copies::blake3_of(path, cancel)?;
        for w in wanted.iter().filter(|w| w.size == md.len() && w.hash == hash) {
            out.entry(w.logical.clone()).or_insert_with(|| path.clone());
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pieces_compared_are_few_and_small() {
        let piece = |from: u64, len: u64| Piece { from, len, hash: String::new() };
        assert!(few(Vec::new()).is_empty());
        assert_eq!(few(vec![piece(0, 9)]), [piece(0, 9)]);
        let many = vec![piece(60, 3), piece(0, 9), piece(9, 2), piece(11, 49), piece(63, 5), piece(68, 30)];
        assert_eq!(few(many), [piece(9, 2), piece(60, 3), piece(63, 5)]);
    }
}
