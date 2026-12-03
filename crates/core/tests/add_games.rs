//! Adding games: where the save finder suggests a game keeps its saves when
//! Ludusavi's database doesn't know it (engine conventions, Steam's cloud
//! folders, Wine prefixes; all on made-up folders), and the library never
//! taking Ludonimbus itself for a game.

use ludonimbus_core::config::{self, AppConfig, GameEntry};
use ludonimbus_core::savefind::hints::Places;
use ludonimbus_core::savefind::{self, Candidate, Look};
use ludonimbus_core::{discover, games};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The tests that change the process's environment: one at a time.
static ENV: Mutex<()> = Mutex::new(());

fn mk(p: &Path) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, b"x").unwrap();
}

fn mkdir(p: &Path) {
    fs::create_dir_all(p).unwrap();
}

/// A Windows user home and a games folder in a temporary folder.
struct Machine {
    _tmp: tempfile::TempDir,
    home: PathBuf,
    games: PathBuf,
}

impl Machine {
    fn new() -> Machine {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("Users").join("me");
        for d in ["Documents", "Saved Games", "AppData/Roaming", "AppData/Local", "AppData/LocalLow"] {
            mkdir(&home.join(d));
        }
        let games = tmp.path().join("Games");
        mkdir(&games);
        Machine { _tmp: tmp, home, games }
    }

    fn look(&self) -> Look {
        Look { places: Places::windows(&self.home), steam_userdata: None, prefixes_home: None, drives: Vec::new(), proton: Vec::new() }
    }

    fn suggest(&self, name: &str, exe: &Path) -> Vec<Candidate> {
        savefind::suggest_in(&self.look(), name, Some(exe), exe.parent())
    }
}

fn same(a: &str, b: &Path) -> bool {
    Path::new(a) == b
}

#[test]
fn unity_saves_from_app_info() {
    let m = Machine::new();
    let dir = m.games.join("Some Game");
    let exe = dir.join("SomeGame.exe");
    mk(&exe);
    fs::create_dir_all(dir.join("SomeGame_Data")).unwrap();
    fs::write(dir.join("SomeGame_Data").join("app.info"), "Studio X\nSome Game").unwrap();

    // Not played yet: where the game will write, without files.
    let list = m.suggest("Whatever it is called", &exe);
    let save = m.home.join("AppData").join("LocalLow").join("Studio X").join("Some Game");
    assert!(same(&list[0].path, &save), "{list:#?}");
    assert!(list[0].likely && list[0].files == 0);
    assert!(list[0].reason.contains("Studio X"));

    // Played: the same folder, with its files.
    mk(&save.join("save0.dat"));
    let list = m.suggest("Whatever it is called", &exe);
    assert!(same(&list[0].path, &save));
    assert_eq!(list[0].files, 1);
    assert!(list[0].pattern.ends_with("Studio X/Some Game/**"), "{}", list[0].pattern);
}

#[test]
fn unreal_saves_for_shipping_programs_and_launchers() {
    let m = Machine::new();
    let dir = m.games.join("Fancy");
    let shipping = dir.join("FancyGame").join("Binaries").join("Win64").join("FancyGame-Win64-Shipping.exe");
    mk(&shipping);
    mkdir(&dir.join("FancyGame").join("Content").join("Paks"));
    mkdir(&dir.join("Engine").join("Binaries"));
    let launcher = dir.join("Fancy.exe");
    mk(&launcher);
    let local = m.home.join("AppData").join("Local").join("FancyGame").join("Saved").join("SaveGames");

    // Not played yet: the project's folder under Local.
    let list = m.suggest("Fancy", &shipping);
    assert!(same(&list[0].path, &local), "{list:#?}");
    assert!(list[0].likely && list[0].files == 0);

    // Played, and picked through the launcher next to the project.
    mk(&local.join("slot1.sav"));
    let list = savefind::suggest_in(&m.look(), "Fancy", Some(&launcher), Some(&dir));
    assert!(same(&list[0].path, &local), "{list:#?}");
    assert_eq!(list[0].files, 1);

    // A portable release keeps them next to the game.
    let beside = dir.join("FancyGame").join("Saved").join("SaveGames");
    mk(&beside.join("slot2.sav"));
    let list = m.suggest("Fancy", &shipping);
    assert!(list.iter().any(|c| same(&c.path, &beside) && c.likely), "{list:#?}");

    // A project folder named otherwise ("Phoenix"): the shipping program's name.
    let other = m.games.join("Hogwarts Legacy");
    let exe = other.join("Phoenix").join("Binaries").join("Win64").join("HogwartsLegacy-Win64-Shipping.exe");
    mk(&exe);
    let saves = m.home.join("AppData").join("Local").join("HogwartsLegacy").join("Saved").join("SaveGames");
    mk(&saves.join("HL-00-00.sav"));
    let list = m.suggest("Hogwarts Legacy", &exe);
    assert!(same(&list[0].path, &saves), "{list:#?}");
}

#[test]
fn rpg_maker_godot_renpy_and_gamemaker() {
    let m = Machine::new();

    // RPG Maker VX Ace: the save files next to Game.exe, not the whole folder.
    let ace = m.games.join("Ace Quest");
    mk(&ace.join("Game.exe"));
    mk(&ace.join("Game.rgss3a"));
    mk(&ace.join("Save01.rvdata2"));
    mk(&ace.join("Graphics").join("a.png"));
    let list = m.suggest("Ace Quest", &ace.join("Game.exe"));
    assert!(same(&list[0].path, &ace) && list[0].likely, "{list:#?}");
    assert_eq!(list[0].pattern, "{install}/Save*.rvdata2");
    assert_eq!(list[0].files, 1);

    // RPG Maker MV: www/save.
    let mv = m.games.join("MV Tale");
    mk(&mv.join("Game.exe"));
    mk(&mv.join("www").join("js").join("rpg_core.js"));
    mk(&mv.join("www").join("save").join("file1.rpgsave"));
    let list = m.suggest("MV Tale", &mv.join("Game.exe"));
    assert_eq!(list[0].pattern, "{install}/www/save/**", "{list:#?}");

    // Godot: a .pck beside the program, the project's folder in app_userdata.
    let gd = m.games.join("Cozy Farm");
    mk(&gd.join("CozyFarm.exe"));
    mk(&gd.join("CozyFarm.pck"));
    let userdata = m.home.join("AppData").join("Roaming").join("Godot").join("app_userdata").join("Cozy Farm");
    mk(&userdata.join("save.json"));
    let list = m.suggest("Cozy Farm", &gd.join("CozyFarm.exe"));
    assert!(same(&list[0].path, &userdata) && list[0].likely, "{list:#?}");
    // The shared Godot folders themselves are never offered.
    assert!(!list.iter().any(|c| same(&c.path, userdata.parent().unwrap())));

    // Ren'Py: config.save_directory names the folder under RenPy.
    let rp = m.games.join("Visual Novel");
    mk(&rp.join("VisualNovel.exe"));
    mkdir(&rp.join("renpy"));
    mk(&rp.join("game").join("options.rpy"));
    fs::write(rp.join("game").join("options.rpy"), "define config.save_directory = \"VisualNovel-1600000000\"\n").unwrap();
    let saves = m.home.join("AppData").join("Roaming").join("RenPy").join("VisualNovel-1600000000");
    mk(&saves.join("1-1-LT1.save"));
    let list = m.suggest("Visual Novel", &rp.join("VisualNovel.exe"));
    assert!(same(&list[0].path, &saves), "{list:#?}");

    // GameMaker: data.win beside the program, saves under Local/<program>.
    let gm = m.games.join("Pixel Hero");
    mk(&gm.join("PixelHero.exe"));
    mk(&gm.join("data.win"));
    let saves = m.home.join("AppData").join("Local").join("PixelHero");
    mk(&saves.join("save.ini"));
    let list = m.suggest("Pixel Hero", &gm.join("PixelHero.exe"));
    assert!(same(&list[0].path, &saves) && list[0].likely, "{list:#?}");
}

#[test]
fn steam_cloud_folders_game_folders_and_similar_names() {
    let m = Machine::new();
    let dir = m.games.join("Lonely Road");
    let exe = dir.join("LonelyRoad.exe");
    mk(&exe);
    fs::write(dir.join("steam_appid.txt"), "4242\n").unwrap();
    mk(&dir.join("savegames").join("77").join("1.save"));
    mk(&dir.join("ShaderCache").join("save").join("a.bin"));
    let steam = m.home.parent().unwrap().join("Steam").join("userdata");
    mk(&steam.join("1001").join("4242").join("remote").join("profile.sav"));
    mk(&steam.join("1001").join("4242").join("remotecache.vdf"));
    mk(&m.home.join("Documents").join("My Games").join("Lonely Road").join("settings.ini"));
    let look = Look { steam_userdata: Some(steam.clone()), ..m.look() };
    let list = savefind::suggest_in(&look, "Lonely Road", Some(&exe), Some(&dir));
    let at = |p: &Path| list.iter().position(|c| same(&c.path, p)).unwrap_or_else(|| panic!("{p:?} not in {list:#?}"));
    let remote = at(&steam.join("1001").join("4242").join("remote"));
    let in_game = at(&dir.join("savegames"));
    let named = at(&m.home.join("Documents").join("My Games").join("Lonely Road"));
    assert!(remote < named && in_game < named);
    assert!(!list.iter().any(|c| c.path.contains("ShaderCache")));
    // Never a whole root.
    assert!(!list.iter().any(|c| same(&c.path, &m.home.join("Documents").join("My Games"))));
}

/// A Steam game whose saves Steam Auto-Cloud syncs in Saved Games, in a
/// folder named nothing like the game (Trails of Cold Steel III:
/// `Saved Games\FALCOM\ed8_psv3`): the folder Steam notes comes first, for
/// the types of files Steam syncs there.
#[test]
fn folders_steam_auto_cloud_syncs_come_first_whatever_their_names() {
    let m = Machine::new();
    let dir = m.games.join("The Legend of Heroes Trails of Cold Steel III");
    let exe = dir.join("bin").join("x64").join("ed8_3_PC.exe");
    mk(&exe);
    fs::write(dir.join("steam_appid.txt"), "991270\n").unwrap();
    let saves = m.home.join("Saved Games").join("FALCOM").join("ed8_psv3");
    for f in ["save000.dat", "save000.bmp", "debug.log"] {
        mk(&saves.join(f));
    }
    let steam = m.home.parent().unwrap().join("Steam").join("userdata");
    let noted: String =
        ["FALCOM/ed8_psv3/save000.dat", "FALCOM/ed8_psv3/save000.bmp"].iter().map(|p| format!("\t\"{p}\"\n\t{{\n\t\t\"root\"\t\t\"9\"\n\t}}\n")).collect();
    let cache = steam.join("1001").join("991270").join("remotecache.vdf");
    mk(&cache);
    fs::write(&cache, format!("\"991270\"\n{{\n{noted}}}\n")).unwrap();
    let look = Look { steam_userdata: Some(steam), ..m.look() };
    let list = savefind::suggest_in(&look, "The Legend of Heroes: Trails of Cold Steel III", Some(&exe), Some(&dir));
    assert!(same(&list[0].path, &saves) && list[0].likely, "{list:#?}");
    assert!(list[0].pattern.ends_with("/Saved Games/FALCOM/ed8_psv3/**/*.{bmp,dat}"), "{list:#?}");
    assert_eq!(list[0].files, 2, "the log isn't one Steam syncs");

    // Never synced here: the folder its developer set up in Steam, before
    // the first save too.
    fs::remove_file(&cache).unwrap();
    let steam = look.steam_userdata.as_ref().unwrap().parent().unwrap().to_path_buf();
    fs::create_dir_all(steam.join("appcache")).unwrap();
    let set_up = r#""appinfo" { "ufs" { "quota" "1" "maxnumfiles" "1" "savefiles" {
        "0" { "root" "WinSavedGames" "path" "Falcom/ed8_psv3" "pattern" "*.dat" }
        "1" { "root" "WinSavedGames" "path" "Falcom/ed8_psv3" "pattern" "*.bmp" }
    } } }"#;
    fs::write(steam.join("appcache").join("appinfo.vdf"), ludonimbus_core::appinfo::write_for_tests(&[(991270, set_up)])).unwrap();
    let list = savefind::suggest_in(&look, "The Legend of Heroes: Trails of Cold Steel III", Some(&exe), Some(&dir));
    assert!(same(&list[0].path, &saves) && list[0].likely && list[0].files == 2, "{list:#?}");
    assert!(list[0].pattern.ends_with("/ed8_psv3/*.{bmp,dat}"), "{list:#?}");
    fs::remove_dir_all(&saves).unwrap();
    let list = savefind::suggest_in(&look, "The Legend of Heroes: Trails of Cold Steel III", Some(&exe), Some(&dir));
    assert!(list[0].likely && list[0].files == 0 && list[0].path.ends_with("ed8_psv3"), "{list:#?}");
}

#[test]
fn wine_prefixes() {
    let m = Machine::new();
    let home = m.home.parent().unwrap().join("deck");
    // A Unity game installed inside a Heroic prefix: its LocalLow is the prefix's.
    let prefix = home.join("Games").join("Heroic").join("Prefixes").join("Tiny Isle");
    let user = prefix.join("drive_c").join("users").join("deck");
    mkdir(&prefix.join("drive_c").join("users").join("Public"));
    mkdir(&user.join("AppData"));
    let dir = prefix.join("drive_c").join("Games").join("Tiny Isle");
    let exe = dir.join("TinyIsle.exe");
    mk(&exe);
    fs::create_dir_all(dir.join("TinyIsle_Data")).unwrap();
    fs::write(dir.join("TinyIsle_Data").join("app.info"), "Isle Co\nTiny Isle").unwrap();
    let list = m.suggest("Tiny Isle", &exe);
    assert!(same(&list[0].path, &user.join("AppData").join("LocalLow").join("Isle Co").join("Tiny Isle")), "{list:#?}");

    // A game installed outside its prefix: the launcher's prefix named like it.
    let other = home.join("Games").join("Heroic").join("Prefixes").join("Celeste");
    let saves = other.join("drive_c").join("users").join("deck").join("AppData").join("Local").join("Celeste");
    mk(&saves.join("0.celeste"));
    let game = home.join("Games").join("Heroic").join("Celeste").join("Celeste.exe");
    mk(&game);
    let look = Look { prefixes_home: Some(home.clone()), ..m.look() };
    let list = savefind::suggest_in(&look, "Celeste", Some(&game), game.parent());
    assert!(list.iter().any(|c| same(&c.path, &saves)), "{list:#?}");
}

/// A folder the user picked: the game in it is found whatever the folder is
/// called and wherever its program is, and one Ludusavi doesn't know is
/// found all the same (its saves are looked for then).
#[test]
fn games_of_a_folder_are_found_and_recognised() {
    let _guard = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = tempfile::tempdir().unwrap();
    std::env::set_var("LUDONIMBUS_HOME", tmp.path().join("home"));
    // Its database as it was downloaded; a Ludusavi that can't run, so the one
    // a build may have put on PATH doesn't fetch a newer one.
    let program = tmp.path().join("broken").join("ludusavi.exe");
    mk(&program);
    std::env::set_var("LUDONIMBUS_LUDUSAVI", &program);
    let db = tmp.path().join("home").join("ludusavi").join("manifest.yaml");
    mk(&db);
    fs::write(&db, "Hollow Knight:\n  files: {}\n  steam:\n    id: 367520\nCeleste:\n  files: {}\n  steam:\n    id: 504230\nThe Witcher 3:\n  files: {}\n")
        .unwrap();
    let games = tmp.path().join("Games");
    mk(&games.join("Hollow Knight v1.5.78").join("hollow_knight.exe"));
    mk(&games.join("蔚蓝").join("game.exe"));
    fs::write(games.join("蔚蓝").join("steam_appid.txt"), "504230").unwrap();
    mk(&games.join("The.Witcher.3.v4.04").join("bin").join("x64").join("witcher3.exe"));
    mk(&games.join("Some Indie").join("SomeIndie.exe"));
    let cfg = AppConfig::default();
    let list = discover::folder_scan(&cfg, &games);
    let titles: Vec<(&str, Option<&str>)> = list.iter().map(|f| (f.name.as_str(), f.ludusavi_title.as_deref())).collect();
    for want in [("Hollow Knight", Some("Hollow Knight")), ("蔚蓝", Some("Celeste")), ("The Witcher 3", Some("The Witcher 3")), ("Some Indie", None)] {
        assert!(titles.contains(&want), "{want:?} in {titles:?}");
    }
    assert_eq!(list.len(), 4);

    // The game's own folder picked, and its program: the same game.
    let dir = games.join("The.Witcher.3.v4.04");
    let exe = dir.join("bin").join("x64").join("witcher3.exe");
    let one = discover::folder_scan(&cfg, &dir);
    assert_eq!(one.len(), 1);
    assert!(same(one[0].exe.as_deref().unwrap(), &exe));
    let picked = discover::program_found(&cfg, &exe).unwrap();
    assert_eq!(
        (picked.id, picked.name, picked.ludusavi_title, picked.install),
        (one[0].id.clone(), one[0].name.clone(), one[0].ludusavi_title.clone(), one[0].install.clone())
    );
    // Not a game: Ludonimbus itself, a file that isn't there.
    let own = tmp.path().join("ludonimbus-app.exe");
    mk(&own);
    assert!(discover::program_found(&cfg, &own).is_none());
    assert!(discover::program_found(&cfg, &dir.join("gone.exe")).is_none());
    std::env::remove_var("LUDONIMBUS_LUDUSAVI");
}

/// Linux: the bundled Ludusavi has no `.exe`. Looked for as one, it was
/// never found, and no game's saves were known on the Steam Deck. Here the
/// copy the launch wrapper uses, as a script that answers like Ludusavi.
#[cfg(unix)]
#[test]
fn ludusavi_is_found_and_asked_on_linux() {
    use std::os::unix::fs::PermissionsExt;
    let _guard = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = tempfile::tempdir().unwrap();
    std::env::set_var("LUDONIMBUS_HOME", tmp.path().join("home"));
    let program = tmp.path().join("home").join("bin").join("ludusavi");
    mk(&program);
    fs::write(&program, "#!/bin/sh\necho '{\"responses\":[{\"findTitle\":{\"titles\":[\"Some Indie\"]}}]}'\n").unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(ludonimbus_core::ludusavi::exe_path(), Some(program));
    let dir = tmp.path().join("Games").join("Some Indie");
    mk(&dir.join("SomeIndie.exe"));
    let list = discover::folder_scan(&AppConfig::default(), &dir);
    assert_eq!(list.iter().map(|f| f.ludusavi_title.as_deref()).collect::<Vec<_>>(), [Some("Some Indie")]);
}

/// Linux: a game added by its program that Steam starts already (with
/// launch options) keeps that shortcut, whose Proton prefix has its saves.
#[cfg(unix)]
#[test]
fn a_program_steam_starts_keeps_its_shortcut() {
    let _guard = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = tempfile::tempdir().unwrap();
    std::env::set_var("LUDONIMBUS_HOME", tmp.path().join("home"));
    let root = tmp.path().join("Steam");
    mkdir(&root.join("userdata").join("42").join("config"));
    config::update(|c| {
        *c = AppConfig::default();
        c.steam.root = Some(root.clone());
        Ok(())
    })
    .unwrap();
    let dir = tmp.path().join("Games").join("Some Indie");
    let exe = dir.join("SomeIndie.exe");
    mk(&exe);
    let sc = ludonimbus_core::steam::NewShortcut {
        name: "My Indie".into(),
        exe: exe.to_string_lossy().into_owned(),
        start_dir: dir.to_string_lossy().into_owned(),
        launch_options: "-windowed".into(),
        icon: String::new(),
    };
    let appid = ludonimbus_core::steam::add_shortcut(&root, "42", &sc).unwrap();
    let found = discover::program_found(&config::load().unwrap(), &exe).unwrap();
    let saves = vec!["{localappdata}/Some Indie/**".to_string()];
    let g = games::add_found(&found, games::FoundChoice { name: "Some Indie".into(), saves: saves.clone(), ludusavi_title: None, exe: None }).unwrap();
    assert_eq!(g.steam.as_ref().map(|l| l.appid), Some(appid));
    assert_eq!(g.saves, saves);
    // Its saves are the prefix's.
    let prefix = root.join("steamapps").join("compatdata").join(appid.to_string()).join("pfx");
    assert!(ludonimbus_core::savefind::Look::here().shortcut_of(&exe).is_some_and(|p| p.prefix == prefix));
}

/// Linux (the Steam Deck, DroidDeck): a Windows game in a folder runs with
/// Proton. Its saves are suggested as Windows patterns, before it is in
/// Steam and once it was played there, never in Linux's own folders.
#[test]
fn windows_games_on_linux_save_in_their_proton_prefix() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("deck");
    for d in [".config", ".local/share", "Documents"] {
        mkdir(&home.join(d));
    }
    let dir = home.join("Games").join("Some Game");
    let exe = dir.join("SomeGame.exe");
    mk(&exe);
    fs::create_dir_all(dir.join("SomeGame_Data")).unwrap();
    fs::write(dir.join("SomeGame_Data").join("app.info"), "Studio X\nSome Game").unwrap();
    let mut look = Look { places: Places::linux(&home), steam_userdata: None, prefixes_home: Some(home.clone()), drives: Vec::new(), proton: Vec::new() };

    // Not in Steam yet: where it will write, as on Windows.
    let list = savefind::suggest_in(&look, "Some Game", Some(&exe), Some(&dir));
    assert_eq!(list[0].pattern, "{home}/AppData/LocalLow/Studio X/Some Game/**", "{list:#?}");
    assert!(list[0].likely && list[0].files == 0);

    // A Steam shortcut starts it: its prefix, played there.
    let prefix = home.join(".local/share/Steam/steamapps/compatdata/3000000001/pfx");
    look.proton.push(savefind::Proton { exe: exe.clone(), prefix: prefix.clone(), game_id: 1 });
    let user = prefix.join("drive_c").join("users").join("steamuser");
    let save = user.join("AppData").join("LocalLow").join("Studio X").join("Some Game");
    mk(&save.join("save0.dat"));
    mk(&user.join("AppData").join("Local").join("Some Game").join("more.dat"));
    let list = savefind::suggest_in(&look, "Some Game", Some(&exe), Some(&dir));
    assert!(same(&list[0].path, &save) && list[0].files == 1, "{list:#?}");
    assert_eq!(list[0].pattern, "{home}/AppData/LocalLow/Studio X/Some Game/**");
    assert!(list.iter().any(|c| c.pattern == "{localappdata}/Some Game/**"), "{list:#?}");
    assert!(!list.iter().any(|c| c.pattern.contains("unity3d")), "{list:#?}");

    // A Linux game of the same folder keeps Linux's own places.
    let native = dir.join("SomeGame.x86_64");
    mk(&native);
    let list = savefind::suggest_in(&look, "Some Game", Some(&native), Some(&dir));
    assert!(same(&list[0].path, &home.join(".config").join("unity3d").join("Studio X").join("Some Game")), "{list:#?}");
}

#[test]
fn ludonimbus_is_never_a_game() {
    let _guard = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = tempfile::tempdir().unwrap();
    std::env::set_var("LUDONIMBUS_HOME", tmp.path().join("home"));
    config::update(|c| {
        *c = AppConfig::default();
        Ok(())
    })
    .unwrap();
    let app = tmp.path().join("Ludonimbus").join("ludonimbus-app.exe");
    mk(&app);
    let err = games::add_custom("Ludonimbus", Some(app.clone()), vec!["{home}/x/**".into()], None, None).unwrap_err();
    assert!(err.to_string().contains("Ludonimbus"), "{err}");
    let game = tmp.path().join("Games").join("Hades").join("Hades.exe");
    mk(&game);
    let g = games::add_custom("Hades", Some(game.clone()), vec!["{home}/Saved Games/Hades/**".into()], None, None).unwrap();
    assert!(games::set_exe(&g.key, &app).is_err());

    // An entry made before this: kept, but known as Ludonimbus (hidden from the library).
    let old = GameEntry { key: "ludonimbus".into(), name: "Ludonimbus".into(), exe: Some(app), ..Default::default() };
    assert!(games::is_ludonimbus(&old));
    assert!(!games::is_ludonimbus(&g));
}

/// The bug behind "添加 does nothing": a game added by its title in
/// Ludusavi's database without a name typed got an empty name. The title
/// names it now.
#[test]
fn a_game_added_by_its_ludusavi_title_is_named_after_it() {
    let _guard = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = tempfile::tempdir().unwrap();
    std::env::set_var("LUDONIMBUS_HOME", tmp.path().join("home"));
    config::update(|c| {
        *c = AppConfig::default();
        Ok(())
    })
    .unwrap();
    let g = games::add_custom("  ", None, Vec::new(), Some("Hollow Knight".into()), None).unwrap();
    assert_eq!(g.name, "Hollow Knight");
    assert_eq!(g.key, "hollow-knight");
    assert_eq!(g.ludusavi_title.as_deref(), Some("Hollow Knight"));
    // Without a save location or a title there is still nothing to add.
    assert!(games::add_custom("", None, Vec::new(), None, None).is_err());
}
