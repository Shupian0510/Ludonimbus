//! A game's Steam and Xbox versions are one card in the cloud with a save
//! line each. A library entry linked to the wrong one of them
//! (`otherversion.rs`): nothing of it goes into the other's line, nothing of
//! the line is written for it, and what Ludonimbus 1.0 already put there
//! doesn't count. And what tells them apart beforehand: which platform each
//! cloud game's own line is of (`savelib::store_of`), one entry per program.
//! One test, because the data folder is the whole process's.

use ludonimbus_core::cloud::CloudGame;
use ludonimbus_core::config::{self, AppConfig, CloudConfig, GameEntry};
use ludonimbus_core::discover::Found;
use ludonimbus_core::snapshot::Trigger;
use ludonimbus_core::sync::{self, Ctx, Outcome, Resolution, Status};
use ludonimbus_core::{games, pause, savelib};
use std::fs;
use std::path::{Path, PathBuf};

const STEAMS: &str = "denshattack-2";
const XBOXS: &str = "denshattack";
const USER: &str = "Packages/Pub.Dens_x/SystemAppData/wgs/000901FDEA947BAA_0000000000000000000000006E9EB5D6";

fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn device(tmp: &Path, name: &str) {
    std::env::set_var("LUDONIMBUS_HOME", tmp.join(format!("home-{name}")));
    fs::create_dir_all(tmp.join("cloud")).unwrap();
    config::update(|c| {
        if c.cloud == CloudConfig::None {
            *c = AppConfig { cloud: CloudConfig::LocalFolder { path: tmp.join("cloud") }, ..AppConfig::default() };
            c.device.name = name.into();
        }
        Ok(())
    })
    .unwrap();
}

/// Where the saves of every game on a device are: the Steam version's files
/// and the Xbox app's containers of the same game.
fn saves(tmp: &Path, name: &str) -> PathBuf {
    tmp.join(name).join("AppData")
}

fn steam_save(tmp: &Path, name: &str) -> PathBuf {
    saves(tmp, name).join("Dens_Proto").join("SaveGames").join("Main.sav")
}

fn xbox_save(tmp: &Path, name: &str) -> PathBuf {
    saves(tmp, name).join(USER).join("8F58138D093A4B709EC387DF9E00158C").join("CDC231AC8DB3414C8DA4E573C902540C")
}

fn write_containers(tmp: &Path, name: &str, content: &[u8]) {
    let user = saves(tmp, name).join(USER);
    write(&user.join("containers.index"), b"index");
    write(&user.join("8F58138D093A4B709EC387DF9E00158C").join("container.4"), b"manifest");
    write(&xbox_save(tmp, name), content);
}

fn steam_exe(tmp: &Path, name: &str) -> PathBuf {
    let exe = tmp.join(name).join("SteamLibrary").join("steamapps").join("common").join("Dens").join("Dens.exe");
    write(&exe, b"exe");
    exe
}

fn xbox_exe(tmp: &Path, name: &str) -> PathBuf {
    let content = tmp.join(name).join("XboxGames").join("Dens").join("Content");
    write(&content.join("MicrosoftGame.config"), b"<Game/>");
    write(&content.join("appxmanifest.xml"), br#"<Package><Identity Name="Pub.Dens"/></Package>"#);
    let exe = content.join("gamelaunchhelper.exe");
    write(&exe, b"exe");
    exe
}

/// The game as the library has it: `xbox` says which version's saves it reads.
fn entry(tmp: &Path, name: &str, key: &str, exe: PathBuf, xbox: bool) -> GameEntry {
    let pattern = if xbox { format!("{{data}}/{USER}/**") } else { "{data}/Dens_Proto/**".to_string() };
    GameEntry {
        key: key.into(),
        name: "Dens!".into(),
        exe: Some(exe),
        saves: vec![pattern],
        roots: [("data".to_string(), saves(tmp, name).to_string_lossy().into_owned())].into(),
        auto_sync: true,
        ..Default::default()
    }
}

fn add(g: GameEntry) {
    config::update(|c| {
        c.games.retain(|x| x.key != g.key);
        c.games.push(g);
        Ok(())
    })
    .unwrap();
}

fn run(key: &str, res: Resolution) -> anyhow::Result<Outcome> {
    let ctx = Ctx::load().unwrap();
    let g = ctx.game(key).unwrap();
    sync::sync(&ctx, &g, res, Trigger::SyncNow)
}

fn uploaded(key: &str) -> String {
    match run(key, Resolution::Auto) {
        Ok(Outcome::Uploaded { id }) => id,
        o => panic!("{key}: {o:?}"),
    }
}

fn check(key: &str) -> sync::StatusReport {
    let ctx = Ctx::load().unwrap();
    sync::check(&ctx, &ctx.game(key).unwrap())
}

/// The versions of the game's line, and how many of them are newest.
fn line(key: &str) -> (Vec<String>, Vec<String>) {
    let ctx = Ctx::load().unwrap();
    let open = ctx.cloud().unwrap().open(key).unwrap();
    let heads = open.view.head_entries().map(|e| e.id.clone()).collect();
    (open.view.snapshots.iter().map(|s| s.id.clone()).collect(), heads)
}

fn read_list() -> savelib::Cached {
    let ctx = Ctx::load().unwrap();
    savelib::refresh(&ctx.cfg, ctx.cloud().unwrap()).unwrap()
}

#[test]
fn versions_of_one_game_are_kept_apart() {
    let dir = tempfile::tempdir().unwrap();
    let tmp = dir.path();

    // A PC with both versions: two lines, one game.
    device(tmp, "old");
    write(&steam_save(tmp, "old"), b"steam 1");
    write_containers(tmp, "old", b"xbox 1");
    add(entry(tmp, "old", STEAMS, steam_exe(tmp, "old"), false));
    add(entry(tmp, "old", XBOXS, xbox_exe(tmp, "old"), true));
    let steam1 = uploaded(STEAMS);
    let xbox1 = uploaded(XBOXS);
    let cached = read_list();
    let cfg = config::load().unwrap();
    // Which version each of the cloud's games is doesn't depend on any device's list.
    assert_eq!(savelib::store_of(&cfg, &cached, STEAMS).as_deref(), Some("steam"));
    assert_eq!(savelib::store_of(&cfg, &cached, XBOXS).as_deref(), Some("xbox"));

    // One program, one entry.
    let twice = games::add_custom("Dens again", Some(xbox_exe(tmp, "old")), vec!["{install}/x".into()], None, None);
    assert!(format!("{:#}", twice.unwrap_err()).contains("Dens!"));
    let of_cloud = CloudGame::from(&entry(tmp, "old", "another", xbox_exe(tmp, "old"), true));
    assert!(games::add_from_cloud(&of_cloud, None, None, Some(xbox_exe(tmp, "old"))).is_err());
    assert!(games::set_exe(STEAMS, &xbox_exe(tmp, "old")).is_err(), "the Xbox version's program is the other game's");

    // Another PC, where each version's game was linked to the other's program
    // and has no saves it could see yet. The other version's saves are there:
    // nothing is written over them.
    device(tmp, "empty");
    write(&steam_save(tmp, "empty"), b"steam here");
    write_containers(tmp, "empty", b"xbox here");
    let nowhere = |g: GameEntry| GameEntry { saves: vec!["{data}/nothing-yet/**".into()], ..g };
    add(nowhere(entry(tmp, "empty", STEAMS, xbox_exe(tmp, "empty"), true)));
    add(nowhere(entry(tmp, "empty", XBOXS, steam_exe(tmp, "empty"), false)));
    read_list();
    for key in [STEAMS, XBOXS] {
        let status = check(key);
        assert_eq!(status.status, Status::Error, "{key}: {status:?}");
        for res in [Resolution::Auto, Resolution::UseCloud(None)] {
            assert!(run(key, res.clone()).is_err(), "{key} {res:?}");
        }
    }
    let ctx = Ctx::load().unwrap();
    assert!(sync::restore(&ctx, &ctx.game(STEAMS).unwrap(), &steam1).is_err());
    assert!(sync::restore(&ctx, &ctx.game(XBOXS).unwrap(), &xbox1).is_err());
    assert_eq!(fs::read(steam_save(tmp, "empty")).unwrap(), b"steam here");
    assert_eq!(fs::read(xbox_save(tmp, "empty")).unwrap(), b"xbox here");

    // A game whose Xbox version keeps the very files its Steam version does:
    // one or the other, the saves are the same.
    device(tmp, "old");
    let shared = |name: &str, exe: PathBuf| GameEntry { saves: vec!["{data}/Shared/**".into()], ..entry(tmp, name, "shared", exe, false) };
    let file = |name: &str| saves(tmp, name).join("Shared").join("slot.sav");
    let other_exe = |p: PathBuf| p.with_file_name(format!("shared-{}", p.file_name().unwrap().to_string_lossy()));
    write(&other_exe(steam_exe(tmp, "old")), b"exe");
    add(shared("old", other_exe(steam_exe(tmp, "old"))));
    write(&file("old"), b"on steam");
    uploaded("shared");
    device(tmp, "empty");
    write(&other_exe(xbox_exe(tmp, "empty")), b"exe");
    add(shared("empty", other_exe(xbox_exe(tmp, "empty"))));
    write(&file("empty"), b"on xbox");
    let cached = read_list();
    assert_eq!(savelib::store_of(&config::load().unwrap(), &cached, "shared").as_deref(), Some("steam"));
    assert_eq!(check("shared").status, Status::Conflict);
    assert!(matches!(run("shared", Resolution::UseCloud(None)).unwrap(), Outcome::Pulled { .. }));
    assert_eq!(fs::read(file("empty")).unwrap(), b"on steam");
    write(&file("empty"), b"on xbox 2");
    uploaded("shared");

    // Another PC, with the Xbox version only, where the Steam version's game
    // was linked to it.
    device(tmp, "new");
    write_containers(tmp, "new", b"xbox here");
    add(entry(tmp, "new", STEAMS, xbox_exe(tmp, "new"), true));
    read_list();
    let status = check(STEAMS);
    assert_eq!(status.status, Status::Error);
    assert!(status.message.as_deref().is_some_and(|m| m.contains("Steam") && m.contains("Xbox")), "{status:?}");
    for res in [Resolution::Auto, Resolution::UseLocal(None), Resolution::UseCloud(None)] {
        assert!(run(STEAMS, res.clone()).is_err(), "{res:?}");
    }
    // Asked for by name, too: nothing is written, nothing is uploaded.
    let ctx = Ctx::load().unwrap();
    assert!(sync::restore(&ctx, &ctx.game(STEAMS).unwrap(), &steam1).is_err());
    assert!(sync::backup_now(&ctx, &ctx.game(STEAMS).unwrap(), "mine").is_err());
    assert_eq!(fs::read(xbox_save(tmp, "new")).unwrap(), b"xbox here");
    assert!(!steam_save(tmp, "new").exists());
    assert_eq!(line(STEAMS), (vec![steam1.clone()], vec![steam1.clone()]));

    // Ludonimbus 1.0 uploaded it: it didn't look what kind of line it was.
    let uploaded_by_1_0 = |before: &str| {
        device(tmp, "new");
        let list_file = tmp.join("home-new").join("cloud-games.json");
        let list = fs::read(&list_file).unwrap();
        let mut old: serde_json::Value = serde_json::from_slice(&list).unwrap();
        old.as_object_mut().unwrap().remove("lineKinds").expect("kept in the list");
        fs::write(&list_file, old.to_string()).unwrap();
        let _ = run(STEAMS, Resolution::UseLocal(None)).unwrap();
        let mistaken = line(STEAMS).1.last().cloned().unwrap();
        assert_ne!(mistaken, before);
        fs::write(&list_file, list).unwrap();
        mistaken
    };
    let mistaken = uploaded_by_1_0(&steam1);

    // The Steam version goes on from its own newest version.
    device(tmp, "old");
    read_list();
    let status = check(STEAMS);
    assert_eq!((status.status, status.head.as_ref().map(|h| h.id.as_str())), (Status::Synced, Some(steam1.as_str())), "{status:?}");
    assert!(matches!(run(STEAMS, Resolution::Auto).unwrap(), Outcome::UpToDate));
    assert_eq!(fs::read(steam_save(tmp, "old")).unwrap(), b"steam 1");
    // It isn't written here when asked for either.
    let ctx = Ctx::load().unwrap();
    let refused = format!("{:#}", sync::restore(&ctx, &ctx.game(STEAMS).unwrap(), &mistaken).unwrap_err());
    assert!(refused.contains("Xbox"), "{refused}");
    assert_eq!(fs::read(steam_save(tmp, "old")).unwrap(), b"steam 1");
    // The next upload goes over it: the line has one newest version again.
    write(&steam_save(tmp, "old"), b"steam 2");
    assert_eq!(check(STEAMS).status, Status::LocalChanged);
    let steam2 = uploaded(STEAMS);
    assert_eq!(line(STEAMS).1, [steam2.as_str()]);

    // Once more, while two PCs with the Steam version are played without the
    // cloud. The side the user takes goes over it as well.
    device(tmp, "beside");
    add(entry(tmp, "beside", STEAMS, steam_exe(tmp, "beside"), false));
    read_list();
    assert!(matches!(run(STEAMS, Resolution::Auto).unwrap(), Outcome::Pulled { id, .. } if id == steam2));
    uploaded_by_1_0(&steam2);
    for name in ["beside", "old"] {
        device(tmp, name);
        write(&steam_save(tmp, name), name.as_bytes());
        pause::pause().unwrap();
        let ctx = Ctx::load().unwrap();
        let out = sync::sync(&ctx, &ctx.game(STEAMS).unwrap(), Resolution::Auto, Trigger::Passive).unwrap();
        assert!(matches!(out, Outcome::Queued { .. }), "{out:?}");
        pause::resume().unwrap();
    }
    device(tmp, "beside");
    assert!(matches!(run(STEAMS, Resolution::Auto).unwrap(), Outcome::UpToDate));
    device(tmp, "old");
    assert!(matches!(run(STEAMS, Resolution::Auto).unwrap(), Outcome::Conflict { .. }));
    assert_eq!(line(STEAMS).1.len(), 3);
    assert!(matches!(run(STEAMS, Resolution::UseCloud(None)).unwrap(), Outcome::Pulled { .. }));
    assert_eq!((fs::read(steam_save(tmp, "old")).unwrap().as_slice(), line(STEAMS).1.len()), (b"beside".as_slice(), 1));

    // The Xbox version's own line was never touched.
    assert_eq!(line(XBOXS), (vec![xbox1.clone()], vec![xbox1]));
    assert_eq!(check(XBOXS).status, Status::Synced);
    write(&xbox_save(tmp, "old"), b"xbox 2");
    uploaded(XBOXS);

    // A third PC gets each version's own saves. (Here the two versions name
    // their folders themselves: 1.0 defined the game as the wrong one.)
    let ctx = Ctx::load().unwrap();
    ctx.cloud().unwrap().put_game(&CloudGame::from(&ctx.game(STEAMS).unwrap())).unwrap();
    device(tmp, "third");
    let cached = read_list();
    let def = |key: &str| cached.games.iter().find(|g| g.key == key).unwrap().clone();
    let found = |exe: PathBuf| Found { exe: Some(exe.to_string_lossy().into_owned()), ..Default::default() };
    for (key, exe) in [(STEAMS, steam_exe(tmp, "third")), (XBOXS, xbox_exe(tmp, "third"))] {
        games::add_from_cloud_as(&def(key), &found(exe)).unwrap();
        games::update_game(key, |g| {
            g.roots = [("data".to_string(), saves(tmp, "third").to_string_lossy().into_owned())].into();
            Ok(())
        })
        .unwrap();
        assert!(matches!(run(key, Resolution::Auto).unwrap(), Outcome::Pulled { .. }), "{key}");
    }
    assert_eq!(fs::read(steam_save(tmp, "third")).unwrap(), b"beside");
    assert_eq!(fs::read(xbox_save(tmp, "third")).unwrap(), b"xbox 2");
}
