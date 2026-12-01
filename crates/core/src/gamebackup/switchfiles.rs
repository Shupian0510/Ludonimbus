//! A Switch game's update and DLC files beside its base game (the 1.0
//! backlog, item 14): from Ryujinx's own record of them
//! (`games/<title id>/updates.json` and `dlc.json` in its data folder),
//! and from the files in the base game's folder whose names carry the title
//! id of its update (the base's id with 0x800) or of a DLC (the base's id
//! plus 0x1000, plus the DLC's number). Only the update the emulator uses
//! goes along, else the newest one by the version in its name.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const GAME_FILES: [&str; 4] = ["nsp", "nsz", "xci", "xcz"];

/// The title id in a file's name (`… [0100ABCD12345800] …`).
fn title_in(p: &Path) -> Option<u64> {
    let name = p.file_name()?.to_string_lossy().into_owned();
    u64::from_str_radix(&crate::emulators::hex_id_in(&name, "01")?, 16).ok()
}

/// The version in a file's name (`[v196608]`), for the newest update.
fn version_in(p: &Path) -> u64 {
    let name = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    name.match_indices("[v").find_map(|(i, _)| name[i + 2..].split(']').next()?.parse().ok()).unwrap_or(0)
}

pub fn update_of(base: u64) -> u64 {
    base | 0x800
}

pub fn is_dlc_of(id: u64, base: u64) -> bool {
    id & !0xFFF == (base & !0xFFF) + 0x1000 && id & 0xFFF != 0
}

/// What Ryujinx says about the game's update and DLC: the update it uses
/// (or every update it knows when it uses none) and the DLC files.
fn ryujinx_records(data: &Path, base: u64) -> (Option<PathBuf>, Vec<PathBuf>, Vec<PathBuf>) {
    let dir = data.join("games").join(format!("{base:016x}"));
    let read = |f: &str| std::fs::read(dir.join(f)).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok());
    let path = |v: &serde_json::Value| v.as_str().filter(|s| !s.is_empty()).map(PathBuf::from);
    let (mut selected, mut updates, mut dlc) = (None, Vec::new(), Vec::new());
    if let Some(u) = read("updates.json") {
        selected = u.get("selected").and_then(path);
        updates = u.get("paths").and_then(|p| p.as_array()).map(|a| a.iter().filter_map(path).collect()).unwrap_or_default();
    }
    if let Some(d) = read("dlc.json") {
        dlc = d.as_array().map(|a| a.iter().filter_map(|x| x.get("path").and_then(path)).collect()).unwrap_or_default();
    }
    (selected, updates, dlc)
}

/// The update and DLC files of the Switch game `base` whose base file is
/// `base_file`; `ryujinx`: Ryujinx's data folder, when the game runs there.
pub fn extras(base: u64, base_file: &Path, ryujinx: Option<&Path>) -> Vec<PathBuf> {
    let (selected, mut updates, mut dlc) = ryujinx.map(|d| ryujinx_records(d, base)).unwrap_or_default();
    if let Some(dir) = base_file.parent() {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            let game_file = p.extension().is_some_and(|x| GAME_FILES.iter().any(|g| x.eq_ignore_ascii_case(g)));
            if !game_file || !p.is_file() {
                continue;
            }
            match title_in(&p) {
                Some(id) if id == update_of(base) => updates.push(p),
                Some(id) if is_dlc_of(id, base) => dlc.push(p),
                _ => {}
            }
        }
    }
    let update = selected.filter(|p| p.is_file()).or_else(|| updates.into_iter().filter(|p| p.is_file()).max_by_key(|p| version_in(p)));
    let mut out: BTreeSet<PathBuf> = dlc.into_iter().filter(|p| p.is_file()).collect();
    out.extend(update);
    out.remove(base_file);
    out.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_update_it_uses_and_every_dlc() {
        let tmp = tempfile::tempdir().unwrap();
        let roms = tmp.path().join("Switch");
        std::fs::create_dir_all(&roms).unwrap();
        let file = |name: &str| {
            let p = roms.join(name);
            std::fs::write(&p, b"x").unwrap();
            p
        };
        let base = file("Game [0100ABCD12340000][v0].nsp");
        let old = file("Game Update [0100ABCD12340800][v65536].nsp");
        let new = file("Game Update [0100ABCD12340800][v131072].nsp");
        let dlc = file("Game DLC [0100ABCD12341001][v0].nsp");
        file("Other Game [0100FFFF00000000][v0].nsp");
        file("notes.txt");
        let id = 0x0100ABCD12340000;
        // By the names: the newest update, the DLC; not the other game.
        assert_eq!(extras(id, &base, None), vec![dlc.clone(), new.clone()]);
        // Ryujinx uses the older update: that one.
        let ryu = tmp.path().join("Ryujinx");
        std::fs::create_dir_all(ryu.join("games").join("0100abcd12340000")).unwrap();
        std::fs::write(
            ryu.join("games/0100abcd12340000/updates.json"),
            serde_json::json!({ "selected": old.to_string_lossy(), "paths": [old.to_string_lossy(), new.to_string_lossy()] }).to_string(),
        )
        .unwrap();
        assert_eq!(extras(id, &base, Some(&ryu)), vec![dlc, old]);
        assert!(is_dlc_of(0x0100ABCD12341003, id) && !is_dlc_of(0x0100ABCD12341000, id) && !is_dlc_of(0x0100ABCD12340800, id));
    }
}
