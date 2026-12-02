//! Games DroidDeck (Android) installed from the stores it signs in to: each
//! game's folder holds `.droiddeck-store.json`, which says the store, the
//! game's id and title and its program (checked against DroidDeck's source,
//! 0.7.11). DroidDeck also puts every one of them in Steam as a shortcut to
//! that same program, so such a shortcut is known as its store's game.

use crate::discover::{self, Found};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// What DroidDeck keeps about a game in its folder.
const RECORD: &str = ".droiddeck-store.json";

fn subdirs(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()).unwrap_or_default();
    v.sort();
    v
}

/// The folders DroidDeck installs store games in (`<root>/<store>/<game>`):
/// the device's own, its games card's, and the other storage it was given.
pub fn roots() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = dirs::home_dir().map(|h| h.join("Games").join("Stores")).into_iter().collect();
    out.push(PathBuf::from("/mnt/droiddeck-sd/Games"));
    out.extend(subdirs(Path::new("/mnt/droiddeck-stores")));
    out.retain(|d| d.is_dir());
    out
}

/// A path inside the game's folder, as the record has it.
fn inside(dir: &Path, rel: &str) -> Option<PathBuf> {
    let rel = rel.replace('\\', "/");
    let ok = !rel.is_empty() && !rel.starts_with('/') && !rel.contains(':') && rel.split('/').all(|s| !s.is_empty() && s != "..");
    ok.then(|| dir.join(rel)).filter(|p| p.is_file())
}

fn game(dir: &Path) -> Option<Found> {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(dir.join(RECORD)).ok()?).ok()?;
    let text = |k: &str| v[k].as_str().unwrap_or("").trim();
    let (store, id, title) = (text("store"), text("id"), text("title"));
    // The Xbox app's games run through a launcher of DroidDeck's own.
    let known = crate::stores::is_platform(store) && !matches!(store, "steam" | "xbox");
    if !known || id.is_empty() || title.is_empty() || !matches!(text("state"), "" | "installed") {
        return None;
    }
    // What its shortcut in Steam starts: the store's launcher, when the game has one.
    let exe = inside(dir, text("launcher")).or_else(|| inside(dir, text("exe")))?;
    let name = discover::clean_store_name(title);
    Some(Found {
        id: format!("{store}:{id}"),
        match_key: discover::match_key(&name),
        name,
        source: store.into(),
        platform: Some(store.into()),
        platform_id: Some(id.into()),
        install_store: Some(store.into()),
        install: Some(dir.to_string_lossy().into_owned()),
        exe: Some(exe.to_string_lossy().into_owned()),
        ..Default::default()
    })
}

/// The store games installed under `roots`, each once.
pub fn games(roots: &[PathBuf]) -> Vec<Found> {
    let mut seen = std::collections::HashSet::new();
    let dirs = roots.iter().flat_map(|r| subdirs(r)).flat_map(|store| subdirs(&store));
    dirs.filter_map(|d| game(&d)).filter(|f| seen.insert(f.id.clone())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_droiddecks_store_games() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("Games").join("Stores");
        let add = |store: &str, folder: &str, record: Value, files: &[&str]| {
            let dir = root.join(store).join(folder);
            for f in files {
                let p = dir.join(f);
                std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                std::fs::write(p, b"x").unwrap();
            }
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(RECORD), record.to_string()).unwrap();
        };
        add(
            "Epic",
            "Celeste",
            serde_json::json!({ "version": 1, "store": "epic", "id": "Salt", "title": "Celeste", "exe": "bin\\Celeste.exe" }),
            &["bin/Celeste.exe"],
        );
        // Its shortcut starts the store's launcher.
        add(
            "EA",
            "Game",
            serde_json::json!({ "store": "ea", "id": "OFB-1", "title": "A Game™", "exe": "Game.exe", "launcher": "start.exe", "state": "installed" }),
            &["Game.exe", "start.exe"],
        );
        // Still installing, outside its folder, no program, another kind of store, no record.
        add("GOG", "Later", serde_json::json!({ "store": "gog", "id": "1", "title": "Later", "exe": "a.exe", "state": "installing" }), &["a.exe"]);
        add("GOG", "Out", serde_json::json!({ "store": "gog", "id": "2", "title": "Out", "exe": "../Later/a.exe" }), &[]);
        add("GOG", "Gone", serde_json::json!({ "store": "gog", "id": "3", "title": "Gone", "exe": "gone.exe" }), &[]);
        add("itch", "Small", serde_json::json!({ "store": "itch", "id": "4", "title": "Small", "exe": "small.exe" }), &["small.exe"]);
        std::fs::create_dir_all(root.join("GOG").join("Other")).unwrap();

        let list = games(&[root.clone(), root, tmp.path().join("missing")]);
        let got: Vec<(&str, &str, &str)> = list.iter().map(|f| (f.id.as_str(), f.name.as_str(), f.platform.as_deref().unwrap())).collect();
        assert_eq!(got, vec![("ea:OFB-1", "A Game", "ea"), ("epic:Salt", "Celeste", "epic")]);
        assert!(list[0].exe.as_deref().unwrap().ends_with("start.exe"));
        assert!(list[1].exe.as_deref().unwrap().ends_with("Celeste.exe"));
    }
}
