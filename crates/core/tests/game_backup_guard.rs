//! Game backups never take keys, firmware, BIOS or the console's own storage:
//! portable emulators keep all of them next to the program, and a stray copy
//! of the keys can sit next to a ROM. Every emulator rule also has to say
//! what a backup of its program leaves out.

use ludonimbus_core::config::GameEntry;
use ludonimbus_core::gamebackup::components::{self, Options, Planned};
use ludonimbus_core::gamebackup::format::Kind;
use std::path::Path;

fn write(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

fn tree(root: &Path, files: &[&str]) {
    for f in files {
        write(&root.join(f), f.as_bytes());
    }
}

fn files(plan: &[Planned], kind: Kind) -> Vec<String> {
    plan.iter().filter(|c| c.kind == kind).flat_map(|c| c.files.iter().map(|f| f.logical.clone())).collect()
}

fn emulator_game(adapter: &str, exe: &Path, rom: &Path) -> GameEntry {
    GameEntry {
        key: format!("{adapter}-game"),
        name: "Game".into(),
        adapter: Some(adapter.into()),
        exe: Some(exe.to_path_buf()),
        args: format!("\"{}\"", rom.display()),
        auto_sync: true,
        ..Default::default()
    }
}

#[test]
fn portable_emulators_never_back_up_keys_firmware_or_console_storage() {
    let tmp = tempfile::tempdir().unwrap();

    // Eden, portable: keys, firmware, the console's storage and caches sit in
    // its user folder; a copy of the keys sits next to the ROM.
    let eden = tmp.path().join("Eden");
    tree(
        &eden,
        &[
            "eden.exe",
            "user/config/qt-config.ini",
            "user/keys/prod.keys",
            "user/keys/title.keys",
            "user/nand/system/Contents/registered/fw.nca",
            "user/nand/user/Contents/registered/update.nca",
            "user/nand/user/save/0000000000000000/00000000000000000000000000000001/0100A00000000000/save.bin",
            "user/sdmc/atmosphere/contents/0100A00000000000/romfs/x.bin",
            "user/sysdata/key_retail.bin",
            "user/shader/0100A00000000000/x.bin",
            "user/play_time/playtime.bin",
        ],
    );
    let roms = tmp.path().join("ROMs");
    let rom = roms.join("Game [0100A00000000000][v0].nsp");
    write(&rom, b"rom");
    write(&roms.join("prod.keys"), b"a stray copy of the keys");
    let game = emulator_game("eden", &eden.join("eden.exe"), &rom);
    let plan = components::plan(&game, &Options { extra_content: vec![roms.clone()], ..Default::default() }).unwrap();
    // The emulator itself is downloaded from its makers: never a part.
    assert!(plan.iter().all(|c| c.kind != Kind::Program), "no emulator in a game's backup");
    let content = files(&plan, Kind::Content);
    assert!(content.iter().any(|f| f.ends_with(".nsp")), "{content:?}");
    assert!(content.iter().all(|f| !f.to_lowercase().ends_with("prod.keys")), "{content:?}");
    assert!(plan.iter().all(|c| c.kind != Kind::Firmware), "there is no firmware part any more");
    let every = |plan: &[components::Planned]| plan.iter().flat_map(|c| c.files.iter().map(|f| f.logical.to_lowercase())).collect::<Vec<_>>();
    for f in every(&plan) {
        assert!(!["keys", "/nand/", "sysdata", "/sdmc/"].iter().any(|k| f.contains(k)), "{f}");
    }

    // PPSSPP, portable: the memory stick's saves, states and installed games
    // stay out; its settings stay in.
    let ppsspp = tmp.path().join("PPSSPP");
    tree(
        &ppsspp,
        &[
            "PPSSPPWindows64.exe",
            "assets/flash0/font/jpn0.pgf",
            "memstick/PSP/SYSTEM/ppsspp.ini",
            "memstick/PSP/SAVEDATA/ULUS10041DATA00/DATA.BIN",
            "memstick/PSP/PPSSPP_STATE/ULUS10041_1.00_0.ppst",
            "memstick/PSP/GAME/Homebrew/EBOOT.PBP",
        ],
    );
    write(&roms.join("game.iso"), b"iso");
    let game = emulator_game("ppsspp", &ppsspp.join("PPSSPPWindows64.exe"), &roms.join("game.iso"));
    let plan = components::plan(&game, &Options::default()).unwrap();
    assert!(plan.iter().all(|c| c.kind != Kind::Program));
    for f in every(&plan) {
        assert!(!f.contains("/memstick/"), "{f}");
    }

    // PCSX2, portable: the BIOS folder and the memory cards stay out.
    let pcsx2 = tmp.path().join("PCSX2");
    tree(&pcsx2, &["pcsx2-qt.exe", "inis/PCSX2.ini", "bios/SCPH-39001.bin", "bios/rom1.bin", "memcards/Mcd001.ps2", "sstates/x.p2s"]);
    let game = emulator_game("pcsx2", &pcsx2.join("pcsx2-qt.exe"), &roms.join("game.iso"));
    let plan = components::plan(&game, &Options::default()).unwrap();
    assert!(plan.iter().all(|c| c.kind != Kind::Program));
    for f in every(&plan) {
        assert!(!f.contains("/bios/") && !f.contains("/memcards/"), "{f}");
    }
}

#[test]
fn every_emulator_rule_says_what_a_game_backup_leaves_out() {
    let rules: serde_yaml::Value = serde_yaml::from_str(include_str!("../../../adapters/emulators.yaml")).unwrap();
    let mut checked = 0;
    for r in rules.as_sequence().unwrap() {
        if r.get("kind").and_then(|k| k.as_str()) != Some("emulator") {
            continue;
        }
        let key = r.get("key").and_then(|k| k.as_str()).unwrap_or("?");
        assert!(r.get("programExclude").is_some_and(|v| v.is_sequence()), "{key}: needs programExclude");
        assert!(r.get("firmware").is_some_and(|v| v.is_sequence()), "{key}: needs firmware (write [] when it has none)");
        checked += 1;
    }
    assert!(checked >= 19, "{checked}");
}
