//! Heroic Games Launcher (Linux, the Steam Deck): the Epic games it
//! installed through Legendary (`legendaryConfig/legendary/installed.json`)
//! and the GOG games (`gog_store/installed.json`, named in
//! `gog_store/library.json`). Windows games run through Wine there, so only
//! native Linux games get a program to start; the others are added for
//! their saves (Ludusavi finds them in Heroic's Wine prefixes).

use crate::discover::{self, Found};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Heroic's settings folders: the system package's and the Flatpak's.
pub fn config_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(c) = dirs::config_dir() {
        out.push(c.join("heroic"));
    }
    if let Some(h) = dirs::home_dir() {
        out.push(h.join(".var").join("app").join("com.heroicgameslauncher.hgl").join("config").join("heroic"));
    }
    out.retain(|d| d.is_dir());
    out
}

fn read(p: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok()
}

fn game(platform: &str, id: &str, title: &str, dir: &str, exe: Option<PathBuf>) -> Option<Found> {
    let dir = PathBuf::from(dir);
    if id.is_empty() || !dir.is_dir() {
        return None;
    }
    let folder = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let name = discover::clean_store_name(if title.trim().is_empty() { &folder } else { title });
    Some(Found {
        id: format!("{platform}:{id}"),
        match_key: discover::match_key(&name),
        name,
        source: platform.into(),
        platform: Some(platform.into()),
        platform_id: Some(id.into()),
        install_store: Some(platform.into()),
        install: Some(dir.to_string_lossy().into_owned()),
        exe: exe.filter(|e| e.is_file()).map(|e| e.to_string_lossy().into_owned()),
        ..Default::default()
    })
}

/// The games Heroic installed, from its settings folders.
pub fn games(config_dirs: &[PathBuf]) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    for dir in config_dirs {
        let legendary = read(&dir.join("legendaryConfig").join("legendary").join("installed.json"));
        for (id, g) in legendary.as_ref().and_then(Value::as_object).into_iter().flatten() {
            if g["is_dlc"].as_bool() == Some(true) {
                continue;
            }
            let install = g["install_path"].as_str().unwrap_or("");
            let native = g["platform"].as_str().is_some_and(|p| p.eq_ignore_ascii_case("linux"));
            let exe = g["executable"].as_str().filter(|e| native && !e.is_empty()).map(|e| Path::new(install).join(e));
            out.extend(game("epic", id, g["title"].as_str().unwrap_or(""), install, exe));
        }
        let titles = read(&dir.join("gog_store").join("library.json"));
        let title_of = |id: &str| -> String {
            let list = titles.as_ref().and_then(|t| t["games"].as_array());
            list.into_iter().flatten().find(|g| g["app_name"].as_str() == Some(id)).and_then(|g| g["title"].as_str()).unwrap_or("").to_string()
        };
        let gog = read(&dir.join("gog_store").join("installed.json"));
        for g in gog.as_ref().and_then(|v| v["installed"].as_array()).into_iter().flatten() {
            if g["is_dlc"].as_bool() == Some(true) {
                continue;
            }
            let id = g["appName"].as_str().unwrap_or("");
            out.extend(game("gog", id, &title_of(id), g["install_path"].as_str().unwrap_or(""), None));
        }
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|f| seen.insert(f.id.clone()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_heroic_installs() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = tmp.path().join("heroic");
        let games_dir = tmp.path().join("Games").join("Heroic");
        for g in ["Celeste", "Hades", "Gone Home", "Owlboy"] {
            std::fs::create_dir_all(games_dir.join(g)).unwrap();
        }
        std::fs::write(games_dir.join("Hades").join("hades.sh"), b"x").unwrap();
        let write = |rel: &str, v: serde_json::Value| {
            let p = cfg.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, v.to_string()).unwrap();
        };
        let at = |g: &str| games_dir.join(g).to_string_lossy().into_owned();
        write(
            "legendaryConfig/legendary/installed.json",
            serde_json::json!({
                "Salt": { "title": "Celeste", "install_path": at("Celeste"), "executable": "Celeste.exe", "platform": "Windows" },
                "Min": { "title": "Hades™", "install_path": at("Hades"), "executable": "hades.sh", "platform": "Linux" },
                "DlcX": { "title": "A DLC", "install_path": at("Celeste"), "is_dlc": true },
                "Gone": { "title": "Missing", "install_path": at("Missing") }
            }),
        );
        write(
            "gog_store/installed.json",
            serde_json::json!({ "installed": [ { "appName": "1207658924", "install_path": at("Gone Home"), "platform": "windows" }, { "appName": "1", "install_path": at("Owlboy") } ] }),
        );
        write("gog_store/library.json", serde_json::json!({ "games": [ { "app_name": "1207658924", "title": "Gone Home" } ] }));
        let mut list = games(&[cfg.clone(), cfg]);
        list.sort_by(|a, b| a.id.cmp(&b.id));
        let ids: Vec<&str> = list.iter().map(|f| f.id.as_str()).collect();
        assert_eq!(ids, vec!["epic:Min", "epic:Salt", "gog:1", "gog:1207658924"]);
        // A Windows game runs through Wine: no program to start here.
        assert!(list[1].exe.is_none());
        assert_eq!(list[0].name, "Hades");
        assert!(list[0].exe.as_deref().unwrap().ends_with("hades.sh"));
        assert_eq!(list[3].name, "Gone Home");
        // Not in the library file: named by its folder.
        assert_eq!(list[2].name, "Owlboy");
        assert_eq!(list[3].platform.as_deref(), Some("gog"));
    }
}
