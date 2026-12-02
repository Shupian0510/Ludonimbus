//! Finding the program and the game file of an emulator's game: PPSSPP as
//! its installer leaves it (two programs side by side) is found among the
//! installed programs, its games come with the disc images its settings
//! lead to, and a game added from its saves alone gets both.

use ludonimbus_core::adapters;
use ludonimbus_core::config::{self, AppConfig, GameEntry};
use ludonimbus_core::discover::{self, Found, Located};
use ludonimbus_core::emulibrary::{self, Outside};
use ludonimbus_core::games::{self, FoundChoice};
use std::fs;
use std::path::{Path, PathBuf};

fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn slashed(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

fn locate(g: &GameEntry, exe: &Path) -> Option<Located> {
    let a = adapters::find("ppsspp").unwrap();
    discover::locate_in_emulators(&config::load().unwrap(), a, g, &[exe.to_path_buf()], &Outside::default())
}

#[test]
fn emulator_games_get_their_program_and_game_file() {
    let tmp = tempfile::tempdir().unwrap();
    std::env::set_var("LUDONIMBUS_HOME", tmp.path().join("home"));
    config::update(|c| {
        *c = AppConfig::default();
        Ok(())
    })
    .unwrap();

    // Serials no real game on this PC has.
    let pp = tmp.path().join("Program Files").join("PPSSPP");
    let exe = pp.join("PPSSPPWindows64.exe");
    for f in ["PPSSPPWindows.exe", "PPSSPPWindows64.exe", "unins000.exe"] {
        write(&pp.join(f), b"exe");
    }
    let roms = tmp.path().join("ROMs").join("PSP");
    let iso = roms.join("Metal Gear Solid - Peace Walker [ULUS99901].iso");
    write(&iso, b"iso");
    write(&roms.join("Another Game [ULUS99902].iso"), b"iso");
    write(&pp.join("memstick/PSP/SYSTEM/ppsspp.ini"), format!("\u{feff}[General]\nCurrentDirectory = {}\n", slashed(&roms)).as_bytes());
    write(&pp.join("memstick/PSP/SAVEDATA/ULUS99901DAT/DATA.BIN"), b"save");

    // Of the two programs, the 64-bit one; a folder that only holds it counts once.
    assert_eq!(emulibrary::find_program(&pp).as_ref(), Some(&exe));
    if cfg!(windows) {
        assert_eq!(discover::programs_in(&[pp.clone(), tmp.path().to_path_buf(), pp.clone()]), vec![exe.clone()]);
    }

    // The scan: one game, with the program and the disc image.
    let found = discover::emulator_games(std::slice::from_ref(&exe), false);
    assert_eq!(found.len(), 1, "only the game with saves");
    assert_eq!(found[0].exe.as_deref(), Some(exe.to_string_lossy().as_ref()));
    assert_eq!(found[0].args, format!("\"{}\"", iso.display()));

    // Added from its saves alone, as before the emulator was found.
    let saves_only = Found { exe: None, install: None, args: String::new(), ..found[0].clone() };
    let g = games::add_found(&saves_only, FoundChoice::default()).unwrap();
    assert!(g.exe.is_none() && g.args.is_empty() && !games::playable(&g));
    assert_eq!(locate(&g, &exe), Some(Located { exe: exe.clone(), file: Some(iso.clone()) }));
    assert_eq!(locate(&g, &tmp.path().join("PPSSPP").join("PPSSPPWindows64.exe")), None, "a program that isn't there");

    // Choosing the program by hand fills in the disc image too.
    let g = games::set_exe(&g.key, &exe).unwrap();
    assert_eq!(g.args, format!("\"{}\"", iso.display()));
    assert!(games::playable(&g) && !games::wants_game_file(&g));

    // The disc image moved: found again, and the other launch options stay.
    games::update_game(&g.key, |e| {
        e.args = format!("--fullscreen \"{}\"", iso.display());
        Ok(())
    })
    .unwrap();
    let moved = roms.join("Kojima").join("Peace Walker [ULUS99901].iso");
    fs::create_dir_all(moved.parent().unwrap()).unwrap();
    fs::rename(&iso, &moved).unwrap();
    let cfg = config::load().unwrap();
    let g = cfg.require_game(&g.key).unwrap();
    assert!(!games::playable(g) && games::wants_game_file(g));
    let at = discover::locate_game(&cfg, g).unwrap();
    assert_eq!(at, Located { exe: exe.clone(), file: Some(moved.clone()) });
    let g = games::set_location(&g.key, &at.exe, at.file.as_deref()).unwrap();
    assert_eq!(g.args, format!("--fullscreen \"{}\"", moved.display()));
    assert!(games::playable(&g));

    // Its saves are here: a PPSSPP that keeps other saves isn't its emulator.
    let other: PathBuf = tmp.path().join("Portable").join("PPSSPPWindows64.exe");
    write(&other, b"exe");
    write(&other.parent().unwrap().join("memstick/PSP/SAVEDATA/ULUS99903DAT/DATA.BIN"), b"save");
    assert_eq!(locate(&g, &other), None);
    // With no saves here yet it can be.
    let fresh = GameEntry { saves: vec!["{emu}/PSP/SAVEDATA/ULUS99904*/**".into()], exe: None, args: String::new(), ..g };
    assert_eq!(locate(&fresh, &other), Some(Located { exe: other, file: None }));
}
