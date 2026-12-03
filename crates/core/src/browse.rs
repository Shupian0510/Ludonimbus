//! A folder's contents for the big screen's own file browser
//! (app/src/handheld/Browse.tsx): choosing a folder or a program with a
//! controller, where the system's file dialog needs a mouse or doesn't come
//! up at all (Steam's Game Mode).

use anyhow::{Context, Result};
use serde::Serialize;
use std::path::{Path, PathBuf};
use ts_rs::TS;

/// More than this many entries in one folder are left out ([`DirListing::more`]).
const MAX_ENTRIES: usize = 2000;

/// What a folder holds, and where else to start.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DirListing {
    /// The folder shown.
    pub path: String,
    /// The folder above it; none at a drive's or the file system's root.
    pub parent: Option<String>,
    /// Folders first, then the files asked for, each by name.
    pub entries: Vec<DirEntry>,
    /// The folder holds more than were listed.
    pub more: bool,
    /// Where to start: the home folder, the drives, SD cards and USB drives.
    pub places: Vec<Place>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DirEntry {
    pub name: String,
    pub path: String,
    pub dir: bool,
}

/// A place to start browsing from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "BrowsePlace")]
pub struct Place {
    pub label: String,
    pub path: String,
}

/// List `path` (the home folder when it's empty). `exts` says which files to
/// list besides the folders, by extension without the dot and in any case:
/// `""` is a file without one (a Linux program), `"*"` any file; `None` lists
/// folders only. Names starting with a dot are left out unless `hidden`.
pub fn list(path: Option<&str>, exts: Option<&[String]>, hidden: bool) -> Result<DirListing> {
    let dir = match path.map(str::trim).filter(|p| !p.is_empty()) {
        Some(p) => PathBuf::from(p),
        None => dirs::home_dir().context("no home folder")?,
    };
    let shown = dir.display().to_string();
    let read = std::fs::read_dir(&dir).with_context(|| crate::tr!("打不开这个文件夹：{shown}", "Can't open this folder: {shown}"))?;
    let wanted: Option<Vec<String>> = exts.map(|e| e.iter().map(|x| x.trim().trim_start_matches('.').to_lowercase()).collect());
    let mut entries = Vec::new();
    let mut more = false;
    for e in read.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if skipped(&name, hidden) {
            continue;
        }
        let path = e.path();
        // Through links too: a folder a link points at is a folder.
        let is_dir = path.is_dir();
        if !is_dir && !wanted.as_ref().is_some_and(|w| file_fits(&path, w)) {
            continue;
        }
        if entries.len() == MAX_ENTRIES {
            more = true;
            break;
        }
        entries.push(DirEntry { name, path: path.display().to_string(), dir: is_dir });
    }
    entries.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    Ok(DirListing { path: shown, parent: dir.parent().map(|p| p.display().to_string()), entries, more, places: places() })
}

/// Names never worth showing: dot files (unless asked for) and the system's
/// own folders on a Windows drive.
fn skipped(name: &str, hidden: bool) -> bool {
    (!hidden && name.starts_with('.')) || name.eq_ignore_ascii_case("$RECYCLE.BIN") || name.eq_ignore_ascii_case("System Volume Information")
}

fn file_fits(path: &Path, wanted: &[String]) -> bool {
    let ext = path.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
    wanted.iter().any(|w| w == "*" || *w == ext)
}

/// The home folder, then every drive (Windows) or the removable drives and
/// the file system's root (Linux: SD cards and USB drives are mounted under
/// `/run/media` or `/media`, by user or not).
fn places() -> Vec<Place> {
    let mut out = Vec::new();
    if let Some(h) = dirs::home_dir() {
        out.push(Place { label: crate::tr!("主文件夹", "Home"), path: h.display().to_string() });
    }
    if cfg!(windows) {
        // A: and B: are floppy drives: asking about them can stall.
        for letter in 'C'..='Z' {
            let root = format!("{letter}:\\");
            if Path::new(&root).is_dir() {
                out.push(Place { label: format!("{letter}:"), path: root });
            }
        }
    } else {
        // DroidDeck: the Android device's own storage, where games are copied to.
        if let Some(s) = dirs::home_dir().map(|h| h.join("Storage")).filter(|s| crate::handheld::droiddeck() && s.is_dir()) {
            out.push(Place { label: crate::tr!("安卓存储", "Android storage"), path: s.display().to_string() });
        }
        let user = std::env::var("USER").unwrap_or_default();
        for base in ["/run/media", "/media", "/mnt"] {
            for d in subdirs(Path::new(base)) {
                // `/run/media/<user>/<label>`: the user's own folder holds the drives.
                let mine = !user.is_empty() && d.file_name().is_some_and(|n| n == user.as_str());
                for m in if mine { subdirs(&d) } else { vec![d] } {
                    let label = m.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    out.push(Place { label, path: m.display().to_string() });
                }
            }
        }
        out.push(Place { label: "/".into(), path: "/".into() });
    }
    out
}

fn subdirs(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    v.sort();
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_first_then_the_files_asked_for() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        std::fs::create_dir(d.join("Saves")).unwrap();
        std::fs::create_dir(d.join("emulator")).unwrap();
        std::fs::create_dir(d.join(".config")).unwrap();
        for f in ["Game.exe", "readme.txt", "eden", "Eden.AppImage", ".hidden"] {
            std::fs::write(d.join(f), b"x").unwrap();
        }
        let at = d.display().to_string();
        let names = |l: &DirListing| l.entries.iter().map(|e| e.name.clone()).collect::<Vec<_>>();

        // Folders only.
        let l = list(Some(&at), None, false).unwrap();
        assert_eq!(names(&l), ["emulator", "Saves"]);
        assert!(l.entries.iter().all(|e| e.dir));
        assert_eq!(l.parent.as_deref(), d.parent().map(|p| p.display().to_string()).as_deref());

        // Programs: .exe, .AppImage (any case) and files without an extension.
        let progs = ["exe".to_string(), ".appimage".to_string(), String::new()];
        let l = list(Some(&at), Some(&progs), false).unwrap();
        assert_eq!(names(&l), ["emulator", "Saves", "eden", "Eden.AppImage", "Game.exe"]);

        // Everything, dot names included.
        let l = list(Some(&at), Some(&["*".to_string()]), true).unwrap();
        assert_eq!(names(&l), [".config", "emulator", "Saves", ".hidden", "eden", "Eden.AppImage", "Game.exe", "readme.txt"]);
        assert!(!l.more);
    }

    #[test]
    fn a_missing_folder_says_so_and_places_have_home() {
        let tmp = tempfile::tempdir().unwrap();
        let gone = tmp.path().join("gone").display().to_string();
        assert!(list(Some(&gone), None, false).is_err());
        let p = places();
        if let Some(h) = dirs::home_dir() {
            assert_eq!(p.first().map(|x| x.path.clone()), Some(h.display().to_string()));
        }
    }
}
