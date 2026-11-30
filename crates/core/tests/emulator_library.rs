//! Emulators as entries of their own (`emulibrary`): picking an emulator's
//! folder finds its program and every game it knows, from the folders its
//! own settings name, saves or not; names come from the files; updates never
//! start a game. Adding games keeps the emulator, moving its program moves
//! its games, and removing it takes its games out of the library.

use ludonimbus_core::adapters;
use ludonimbus_core::config::{self, AppConfig};
use ludonimbus_core::emulibrary::{self, EntryPatch, NameFrom, Outside};
use std::fs;
use std::path::Path;

fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn slashed(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

#[test]
fn emulator_library_end_to_end() {
    let tmp = tempfile::tempdir().unwrap();
    std::env::set_var("LUDONIMBUS_HOME", tmp.path().join("home"));
    config::update(|c| {
        *c = AppConfig::default();
        Ok(())
    })
    .unwrap();
    let none = Outside::default();

    // Eden, portable, with a game folder in its settings: two games and an update.
    let eden = tmp.path().join("Eden");
    write(&eden.join("eden.exe"), b"exe");
    let switch_roms = tmp.path().join("ROMs").join("Switch");
    write(
        &eden.join("user/config/qt-config.ini"),
        format!("[UI]\nPaths\\gamedirs\\size=2\nPaths\\gamedirs\\1\\path=SDMC\nPaths\\gamedirs\\2\\path={}\n", slashed(&switch_roms)).as_bytes(),
    );
    write(&switch_roms.join("MONSTER HUNTER GENERATIONS ULTIMATE [0100770008dd8000][v0].nsp"), b"base");
    write(&switch_roms.join("Updates/[UPD][v1.4.0][0100770008DD8800][v262144].nsp"), b"update");
    write(&switch_roms.join("Other Game [01007EF00011E000][v0].nsp"), b"base");

    let p = emulibrary::probe(&eden, &config::load().unwrap(), &none).unwrap();
    assert_eq!(p.adapter, "eden");
    assert!(p.portable && p.per_game && p.existing.is_none());
    let names: Vec<(&str, &str)> = p.titles.iter().map(|t| (t.id.as_str(), t.name.as_str())).collect();
    assert_eq!(names, vec![("0100770008DD8000", "MONSTER HUNTER GENERATIONS ULTIMATE"), ("01007EF00011E000", "Other Game")]);
    let mhgu = &p.titles[0];
    assert_eq!(mhgu.name_from, NameFrom::FileName);
    assert!(mhgu.file.as_ref().unwrap().to_string_lossy().contains("[v0]"), "the base game starts it, not the update");
    assert!(!mhgu.has_saves && mhgu.game.is_none());

    // PPSSPP, portable: one game with saves, one without; its folders from ppsspp.ini.
    let ppsspp = tmp.path().join("PPSSPP");
    write(&ppsspp.join("PPSSPPWindows64.exe"), b"exe");
    let psp_games = tmp.path().join("ROMs").join("PSP");
    let recent = tmp.path().join("Recent");
    write(
        &ppsspp.join("memstick/PSP/SYSTEM/ppsspp.ini"),
        format!("\u{feff}[General]\nCurrentDirectory = {}\n[Recent]\nFileName0 = {}/Patapon 3 [UCUS98751].iso\n", slashed(&psp_games), slashed(&recent))
            .as_bytes(),
    );
    write(&psp_games.join("Metal Gear Solid - Peace Walker [ULUS10509].iso"), b"iso");
    write(&recent.join("Patapon 3 [UCUS98751].iso"), b"iso");
    write(&ppsspp.join("memstick/PSP/SAVEDATA/ULUS10509DATA00/DATA.BIN"), b"save");
    let p = emulibrary::probe(&ppsspp.join("PPSSPPWindows64.exe"), &config::load().unwrap(), &none).unwrap();
    let got: Vec<(&str, &str, bool)> = p.titles.iter().map(|t| (t.id.as_str(), t.name.as_str(), t.has_saves)).collect();
    assert_eq!(got, vec![("ULUS10509", "Metal Gear Solid - Peace Walker", true), ("UCUS98751", "Patapon 3", false)]);

    // Add one Eden game without saves: the emulator is kept, the game gets its save patterns.
    let added = emulibrary::add(&eden.join("eden.exe"), std::slice::from_ref(&mhgu.key), &none).unwrap();
    assert_eq!(added.entry, "eden");
    assert!(added.failed.is_empty(), "{:?}", added.failed);
    let cfg = config::load().unwrap();
    let g = cfg.require_game(&added.games[0]).unwrap().clone();
    assert_eq!(g.adapter.as_deref(), Some("eden"));
    assert!(g.saves.iter().any(|s| s.contains("nxsave-0100770008dd8000")), "{:?}", g.saves);
    assert!(g.args.contains("[v0]"));
    let titles = emulibrary::titles(adapters::find("eden").unwrap(), &eden.join("eden.exe"), &eden, &[], &[], &cfg, &none);
    assert_eq!(titles.iter().find(|t| t.key == mhgu.key).unwrap().game.as_deref(), Some(g.key.as_str()));
    let views = emulibrary::views(&cfg);
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].games, vec![g.key.clone()]);

    // An emulator game in the library without an entry gets one.
    fs::remove_file(tmp.path().join("home").join("emulators.json")).unwrap();
    assert_eq!(emulibrary::reconcile(&cfg).len(), 1);

    // Moving the program moves its games.
    let moved = tmp.path().join("Eden 2").join("eden.exe");
    write(&moved, b"exe");
    let e = emulibrary::update("eden", EntryPatch { exe: Some(moved.clone()), ..Default::default() }).unwrap();
    assert_eq!(e.exe, moved);
    assert_eq!(config::load().unwrap().require_game(&g.key).unwrap().exe.as_deref(), Some(moved.as_path()));
    assert!(emulibrary::update("eden", EntryPatch { exe: Some(ppsspp.join("PPSSPPWindows64.exe")), ..Default::default() }).is_err(), "not Eden");

    // Removing it takes its games out of the library.
    emulibrary::remove("eden").unwrap();
    assert!(config::load().unwrap().games.is_empty());
    assert!(emulibrary::load().is_empty());
}
