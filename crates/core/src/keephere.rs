//! What a conversion into a game outside the library wrote over, kept on
//! this PC (「存档转换」, [`crate::transfer::prepare`]). A game in the
//! library keeps its saves in the cloud before anything is written into it;
//! a game outside the library (most often the Steam version, which Steam
//! Cloud keeps) has nowhere in the cloud to go, so its save files as they
//! were go into a zip under `%APPDATA%\Ludonimbus\conversions\<id>\`, with
//! a note of which files there were before and after. [`undo`] puts the
//! ones from before back and removes the ones the conversion added.
//!
//! The newest [`KEEP`] are kept, none older than [`DAYS`] days.

use crate::config::GameEntry;
use crate::{paths, snapshot, util};
use anyhow::{anyhow, Context, Result};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use ts_rs::TS;

/// How many conversions are kept, newest first.
pub const KEEP: usize = 20;
/// How long one is kept.
pub const DAYS: i64 = 30;

const ZIP: &str = "before.zip";
const NOTE: &str = "note.json";

/// One conversion's note: what was written into, from what, when, and the
/// files before and after.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Note {
    id: String,
    /// The game written into, as the user knows it.
    name: String,
    /// Where the saves came from (the source's name on the conversion screen).
    from: String,
    at: DateTime<Utc>,
    /// The target's save files before, in the zip's order.
    before: Vec<PathBuf>,
    /// Its save files after the conversion wrote; empty until it did.
    #[serde(default)]
    after: Vec<PathBuf>,
    #[serde(default)]
    done: bool,
    #[serde(default)]
    undone: bool,
}

/// A conversion being written: its id (the saves before are kept already).
pub struct Keeping {
    pub id: String,
}

/// A conversion kept here, as the conversion page lists it.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "KeptConversion")]
pub struct Kept {
    pub id: String,
    pub name: String,
    pub from: String,
    pub at: DateTime<Utc>,
    /// Taken back already.
    pub undone: bool,
}

fn root() -> PathBuf {
    paths::data_dir().join("conversions")
}

fn dir(id: &str) -> Result<PathBuf> {
    // An id is ours (a ULID): never a path.
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(anyhow!("not a conversion id: {id}"));
    }
    Ok(root().join(id))
}

fn read_note(dir: &Path) -> Result<Note> {
    let text = std::fs::read(dir.join(NOTE)).context("note")?;
    Ok(serde_json::from_slice(&text)?)
}

fn write_note(dir: &Path, note: &Note) -> Result<()> {
    util::atomic_write(&dir.join(NOTE), &serde_json::to_vec_pretty(note)?)
}

/// The save files of `game` on this PC now (absolute paths).
fn files_of(game: &GameEntry) -> Result<Vec<PathBuf>> {
    Ok(snapshot::scan(game)?.0.into_iter().map(|f| f.abs).collect())
}

/// Keep the save files of `game` as they are now, before a conversion from
/// `from` writes into it.
pub fn keep(game: &GameEntry, from: &str) -> Result<Keeping> {
    prune();
    let id = ulid::Ulid::new().to_string();
    let dir = dir(&id)?;
    std::fs::create_dir_all(&dir)?;
    let before = files_of(game)?;
    let mut zip = zip::ZipWriter::new(std::fs::File::create(dir.join(ZIP))?);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (i, path) in before.iter().enumerate() {
        let data = std::fs::read(path).with_context(|| path.display().to_string())?;
        zip.start_file(i.to_string(), opts)?;
        zip.write_all(&data)?;
    }
    zip.finish()?;
    write_note(
        &dir,
        &Note { id: id.clone(), name: game.name.clone(), from: from.to_string(), at: Utc::now(), before, after: Vec::new(), done: false, undone: false },
    )?;
    Ok(Keeping { id })
}

/// The conversion was written: note the files the game has now.
pub fn done(k: &Keeping, game: &GameEntry) -> Result<()> {
    let dir = dir(&k.id)?;
    let mut note = read_note(&dir)?;
    note.after = files_of(game).unwrap_or_default();
    note.done = true;
    write_note(&dir, &note)
}

/// Nothing was written after all: drop what was kept.
pub fn forget(id: &str) {
    if let Ok(d) = dir(id) {
        let _ = std::fs::remove_dir_all(d);
    }
}

/// Take conversion `id` back: the files from before as they were, the ones
/// it added removed. Says the game's name.
pub fn undo(id: &str) -> Result<String> {
    let dir = dir(id)?;
    let mut note = read_note(&dir).map_err(|_| anyhow!(crate::tr!("这次转换留在本机的备份已经不在了", "What this conversion kept on this PC is gone")))?;
    if note.undone {
        return Ok(note.name);
    }
    let mut zip = zip::ZipArchive::new(std::fs::File::open(dir.join(ZIP))?)?;
    let mut before = Vec::with_capacity(note.before.len());
    for (i, path) in note.before.iter().enumerate() {
        let mut data = Vec::new();
        zip.by_name(&i.to_string())?.read_to_end(&mut data)?;
        before.push((path.clone(), data));
    }
    let key = |p: &Path| util::norm_path(&p.to_string_lossy());
    let had: std::collections::HashSet<String> = note.before.iter().map(|p| key(p)).collect();
    for added in note.after.iter().filter(|p| !had.contains(&key(p))) {
        let _ = std::fs::remove_file(added);
    }
    for (path, data) in &before {
        util::atomic_write(path, data).with_context(|| path.display().to_string())?;
    }
    note.undone = true;
    write_note(&dir, &note)?;
    Ok(note.name)
}

/// The conversions kept here, newest first.
pub fn list() -> Vec<Kept> {
    let mut out: Vec<Kept> = std::fs::read_dir(root())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| read_note(&e.path()).ok())
        .filter(|n| n.done)
        .map(|n| Kept { id: n.id, name: n.name, from: n.from, at: n.at, undone: n.undone })
        .collect();
    out.sort_by_key(|k| std::cmp::Reverse(k.at));
    out
}

/// Drop the conversions past [`KEEP`] or older than [`DAYS`] days, and ones
/// that never finished.
fn prune() {
    let mut notes: Vec<(PathBuf, Option<Note>)> =
        std::fs::read_dir(root()).into_iter().flatten().flatten().map(|e| (e.path(), read_note(&e.path()).ok())).collect();
    notes.sort_by_key(|(_, n)| std::cmp::Reverse(n.as_ref().map(|n| n.at)));
    let oldest = Utc::now() - Duration::days(DAYS);
    for (i, (path, note)) in notes.iter().enumerate() {
        let gone = match note {
            None => true,
            Some(n) => !n.done || n.at < oldest || i >= KEEP,
        };
        if gone {
            let _ = std::fs::remove_dir_all(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_never_paths() {
        assert!(dir("01JABCDEF").is_ok());
        assert!(dir("../x").is_err());
        assert!(dir("a/b").is_err());
        assert!(dir("").is_err());
    }
}
