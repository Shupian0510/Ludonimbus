//! Bringing the cloud's games here (`cloudimport.rs`): several at once, each
//! saying how far it is; a game with other progress here is left for its
//! page. And a library whose settings were lost (`wrapped.rs`): the games
//! Steam still starts through Ludonimbus are found again, keep their keys,
//! and nothing in Steam changes.

use ludonimbus_core::cloud::CloudGame;
use ludonimbus_core::cloudimport::{self, Item, Progress, Step};
use ludonimbus_core::config::{self, AppConfig, CloudConfig, GameEntry};
use ludonimbus_core::discover::{self, Found};
use ludonimbus_core::presence::{Have, Presence};
use ludonimbus_core::snapshot::Trigger;
use ludonimbus_core::sync::{self, Ctx, Outcome, Resolution};
use ludonimbus_core::{games, savelib, saveplaces, state, steam, transfer, wrapped};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

/// One test at a time: the data folder is the whole process's.
fn one() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}

fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

/// One device: its own data folder, the cloud all of them share, and a Steam
/// of its own.
fn device(tmp: &Path, name: &str) -> PathBuf {
    std::env::set_var("LUDONIMBUS_HOME", tmp.join(format!("home-{name}")));
    fs::create_dir_all(tmp.join("cloud")).unwrap();
    let root = tmp.join(format!("Steam-{name}"));
    if !root.exists() {
        fs::create_dir_all(root.join("userdata").join("42").join("config")).unwrap();
        let mut cfg = AppConfig { cloud: CloudConfig::LocalFolder { path: tmp.join("cloud") }, ..AppConfig::default() };
        cfg.device.name = name.into();
        cfg.steam.root = Some(root.clone());
        config::update(|c| {
            *c = cfg.clone();
            Ok(())
        })
        .unwrap();
    }
    root
}

/// A game in `<tmp>/<device>/<key>`, with its saves beside its program.
fn game(tmp: &Path, device: &str, key: &str, save: Option<&str>) -> PathBuf {
    let dir = tmp.join(device).join(key);
    write(&dir.join("game.exe"), b"exe");
    if let Some(s) = save {
        write(&dir.join("save").join("slot.sav"), s.as_bytes());
    }
    dir.join("game.exe")
}

fn entry(key: &str, exe: &Path) -> GameEntry {
    GameEntry {
        key: key.into(),
        name: key.into(),
        exe: Some(exe.to_path_buf()),
        saves: vec!["{install}/save/**".into()],
        auto_sync: true,
        ..Default::default()
    }
}

fn upload(key: &str) {
    let ctx = Ctx::load().unwrap();
    let g = ctx.game(key).unwrap();
    let o = sync::sync(&ctx, &g, Resolution::Auto, Trigger::SyncNow).unwrap();
    assert!(matches!(o, Outcome::Uploaded { .. }), "{o:?}");
}

/// The cloud's list, as the library reads it.
fn read_list() -> savelib::Cached {
    let ctx = Ctx::load().unwrap();
    savelib::refresh(&ctx.cfg, ctx.cloud().unwrap()).unwrap()
}

fn found(name: &str, exe: &Path) -> Found {
    Found { id: format!("folder:{name}"), name: name.into(), source: "folder".into(), exe: Some(exe.to_string_lossy().into_owned()), ..Default::default() }
}

fn import(items: &[Item]) -> (Vec<Progress>, Vec<Progress>) {
    let told = Mutex::new(Vec::new());
    let ends = cloudimport::run(items, &|ctx, g, res, gate| sync::sync_with(ctx, g, res, Trigger::SyncNow, gate), &|p| told.lock().unwrap().push(p)).unwrap();
    (ends, told.into_inner().unwrap())
}

fn kinds(told: &[Progress], key: &str) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = told
        .iter()
        .filter(|p| p.key == key)
        .map(|p| match p.step {
            Step::Waiting => "waiting",
            Step::Checking => "checking",
            Step::Downloading { .. } => "downloading",
            Step::Applying => "applying",
            Step::Taken => "taken",
            Step::Same => "same",
            Step::Ahead => "ahead",
            Step::Compare => "compare",
            Step::Added => "added",
            Step::Failed { .. } => "failed",
        })
        .collect();
    out.dedup();
    out
}

#[test]
fn several_games_come_at_once_and_say_how_far_they_are() {
    let _one = one();
    let dir = tempfile::tempdir().unwrap();
    let tmp = dir.path();
    device(tmp, "a");
    let all = ["fresh", "older", "other", "same", "saves-only"];
    for key in all {
        let exe = game(tmp, "a", key, Some(&format!("{key} from a")));
        config::update(|c| {
            c.games.push(entry(key, &exe));
            Ok(())
        })
        .unwrap();
        upload(key);
    }

    device(tmp, "b");
    let list = read_list();
    assert_eq!(list.games.len(), all.len());
    let item = |key: &str, save: Option<&str>| Item { key: key.into(), found: Some(found(key, &game(tmp, "b", key, save))), exe: None };
    let items = [
        item("fresh", None),
        item("other", Some("other progress")),
        item("same", Some("same from a")),
        Item { key: "gone".into(), found: None, exe: None },
        // The user's own choice of program.
        Item { key: "older".into(), found: None, exe: Some(game(tmp, "b", "older", None)) },
    ];
    let (ends, told) = import(&items);

    let end = |key: &str| ends.iter().find(|p| p.key == key).unwrap().clone();
    assert_eq!(ends.iter().map(|p| p.key.as_str()).collect::<Vec<_>>(), ["fresh", "other", "same", "gone", "older"], "in the order given");
    assert_eq!(end("fresh").step, Step::Taken);
    assert_eq!(fs::read_to_string(tmp.join("b/fresh/save/slot.sav")).unwrap(), "fresh from a");
    assert_eq!(kinds(&told, "fresh"), ["waiting", "checking", "downloading", "applying", "taken"]);
    assert!(told.iter().any(|p| matches!(p.step, Step::Downloading { total, .. } if total == "fresh from a".len() as u64)));
    assert_eq!(end("older").step, Step::Taken);
    // Other progress here: nothing written, left for its page.
    assert_eq!(end("other").step, Step::Compare);
    assert_eq!(fs::read_to_string(tmp.join("b/other/save/slot.sav")).unwrap(), "other progress");
    assert_eq!(end("same").step, Step::Same);
    // One the cloud doesn't have says so, and holds nothing up.
    assert!(matches!(end("gone").step, Step::Failed { .. }) && end("gone").added.is_none());

    // All are in the library, with their state: no other look needed.
    let cfg = config::load().unwrap();
    for key in ["fresh", "other", "same", "older"] {
        let g = cfg.game(key).unwrap_or_else(|| panic!("{key} isn't in the library"));
        assert_eq!(g.saves, ["{install}/save/**"]);
        let check = state::game(key).last_check.unwrap_or_else(|| panic!("{key} has no check"));
        assert_eq!(check["status"], if key == "other" { "conflict" } else { "synced" }, "{key}: {check}");
    }
    assert!(cfg.game("saves-only").is_none(), "not asked for");
    // What the check said of what was taken is what another look says.
    let ctx = Ctx::load().unwrap();
    let again = sync::check(&ctx, &ctx.game("fresh").unwrap());
    let kept = state::game("fresh").last_check.unwrap();
    assert_eq!(kept["localHash"], serde_json::to_value(&again.local_hash).unwrap());
    assert_eq!((kept["localFiles"].as_u64(), kept["localSize"].as_u64()), (Some(again.local_files as u64), Some(again.local_size)));
    assert_eq!(serde_json::to_value(again.status).unwrap(), kept["status"]);

    // Asked for twice: it says it is there, and stays as it is.
    let (ends, _) = import(&items[..1]);
    assert!(matches!(&ends[0].step, Step::Failed { message } if message.contains("fresh")), "{:?}", ends[0].step);
}

/// A program the launch wrapper is, as far as the shortcuts can tell.
/// Another device uploads between the look at the saves and the take: it is
/// looked at again, and the newest version is taken. Saves that appeared here
/// meanwhile are never written over.
#[test]
fn what_changed_meanwhile_is_looked_at_again() {
    let _one = one();
    let dir = tempfile::tempdir().unwrap();
    let tmp = dir.path();
    device(tmp, "a");
    for key in ["cloud-moves", "here-moves"] {
        let exe = game(tmp, "a", key, Some("first"));
        config::update(|c| {
            c.games.push(entry(key, &exe));
            Ok(())
        })
        .unwrap();
        upload(key);
    }
    device(tmp, "b");
    read_list();
    // One game at a time: the data folder is switched to the other device's in between.
    let bring = |key: &str, meanwhile: &(dyn Fn() + Sync)| {
        let item = Item { key: key.into(), found: Some(found(key, &game(tmp, "b", key, None))), exe: None };
        let take = |ctx: &Ctx, g: &GameEntry, res: Resolution, gate: &sync::Gate| {
            meanwhile();
            sync::sync_with(ctx, g, res, Trigger::SyncNow, gate)
        };
        let ends = cloudimport::run(&[item], &take, &|_| ()).unwrap();
        (ends[0].step.clone(), fs::read_to_string(tmp.join("b").join(key).join("save").join("slot.sav")).unwrap())
    };
    let times = std::sync::atomic::AtomicUsize::new(0);
    let got = bring("cloud-moves", &|| {
        // The other device goes on, once.
        if times.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
            device(tmp, "a");
            write(&tmp.join("a").join("cloud-moves").join("save").join("slot.sav"), b"second");
            upload("cloud-moves");
            device(tmp, "b");
        }
    });
    assert_eq!(got, (Step::Taken, "second".to_string()));
    // Played here just now.
    let got = bring("here-moves", &|| write(&tmp.join("b").join("here-moves").join("save").join("slot.sav"), b"mine"));
    assert_eq!(got, (Step::Compare, "mine".to_string()));
}

fn runner(tmp: &Path) -> PathBuf {
    let p = tmp.join(if cfg!(windows) { "ludonimbus-run.exe" } else { "ludonimbus-run" });
    write(&p, b"runner");
    p
}

fn shortcut(root: &Path, name: &str, exe: &Path, options: &str) -> u32 {
    let sc = steam::NewShortcut {
        name: name.into(),
        exe: exe.to_string_lossy().into_owned(),
        start_dir: exe.parent().unwrap().to_string_lossy().into_owned(),
        launch_options: options.into(),
        icon: String::new(),
    };
    steam::add_shortcut(root, "42", &sc).unwrap()
}

/// The settings are gone (with the copy beside them); Steam has its shortcuts.
fn lose_the_settings(tmp: &Path, name: &str) {
    let home = tmp.join(format!("home-{name}"));
    let cfg = config::load().unwrap();
    for f in ["config.json", "config.last.json"] {
        let _ = fs::remove_file(home.join(f));
    }
    config::update(|c| {
        c.cloud = cfg.cloud.clone();
        c.steam = cfg.steam.clone();
        Ok(())
    })
    .unwrap();
}

#[test]
fn games_steam_still_starts_through_ludonimbus_are_found_again() {
    let _one = one();
    let dir = tempfile::tempdir().unwrap();
    let tmp = dir.path();
    let root = device(tmp, "pc");
    let run = runner(tmp);
    // A recompilation with a rule of its own, and a game the user pointed out the saves of.
    let launcher = tmp.join("Programs").join("LongshotLauncher").join("LongshotLauncher.exe");
    write(&launcher, b"exe");
    let plain = game(tmp, "pc", "plain", Some("here"));
    let (oot, other) = (shortcut(&root, "Ocarina", &launcher, ""), shortcut(&root, "Plain", &plain, "-fast"));
    let g = games::add_from_shortcut("42", oot, Default::default()).unwrap();
    assert_eq!(g.key, "zelda-oot-longshot");
    config::update(|c| {
        c.games.push(entry("plain", &plain));
        Ok(())
    })
    .unwrap();
    upload("plain");
    for (appid, key) in [(oot, "zelda-oot-longshot"), (other, "plain")] {
        steam::wrap(&root, "42", appid, key, &run).unwrap();
    }
    let before = fs::read(steam::shortcuts_path(&root, "42")).unwrap();
    read_list();

    lose_the_settings(tmp, "pc");
    let cfg = config::load().unwrap();
    assert!(cfg.games.is_empty());
    read_list();
    let scan = discover::quick(&cfg);
    let at = |appid: u32| scan.iter().find(|f| f.steam_appid == Some(appid)).unwrap_or_else(|| panic!("not found: {appid}"));
    let f = at(oot);
    assert_eq!((f.wrapped_key.as_deref(), f.adapter.as_deref(), f.added_key.as_deref()), (Some("zelda-oot-longshot"), Some("zelda-oot-longshot"), None));
    assert_eq!(f.exe.as_deref().map(Path::new), Some(launcher.as_path()), "the program it started");
    let p = at(other);
    assert_eq!((p.wrapped_key.as_deref(), p.args.as_str()), (Some("plain"), "-fast"));
    assert_eq!(p.exe.as_deref().map(Path::new), Some(plain.as_path()));
    assert_eq!(p.saves, ["{install}/save/**"], "as the cloud knows it");

    // Added again: the same keys, linked to their shortcuts as they are.
    let g = games::add_found(f, Default::default()).unwrap();
    assert_eq!(g.key, "zelda-oot-longshot");
    let (ends, _) = import(&[Item { key: "plain".into(), found: Some(p.clone()), exe: None }]);
    assert_eq!((ends[0].added.as_deref(), &ends[0].step), (Some("plain"), &Step::Same));
    let cfg = config::load().unwrap();
    for (key, appid, exe) in [("zelda-oot-longshot", oot, &launcher), ("plain", other, &plain)] {
        let g = cfg.game(key).unwrap();
        let l = g.steam.as_ref().unwrap_or_else(|| panic!("{key} isn't linked"));
        assert_eq!((l.account.as_str(), l.appid, l.enabled, l.created), ("42", appid, true, false), "{key}");
        assert_eq!(g.exe.as_deref(), Some(exe.as_path()), "{key}");
        assert_eq!(l.original.as_ref().map(|o| o.exe.as_str()).map(Path::new), Some(exe.as_path()), "{key}");
    }
    assert_eq!(cfg.game("plain").unwrap().args, "-fast");
    assert_eq!(fs::read(steam::shortcuts_path(&root, "42")).unwrap(), before, "nothing in Steam changed");
    assert!(wrapped::orphans(&cfg).is_empty());
    // And the scan takes them for what they are: in the library.
    let scan = discover::quick(&cfg);
    assert!([oot, other].iter().all(|a| scan.iter().find(|f| f.steam_appid == Some(*a)).is_some_and(|f| f.added_key.is_some())));
}

#[test]
fn a_game_added_without_its_shortcut_is_linked_to_it_again() {
    let _one = one();
    let dir = tempfile::tempdir().unwrap();
    let tmp = dir.path();
    let root = device(tmp, "pc");
    let exe = game(tmp, "pc", "plain", Some("here"));
    let appid = shortcut(&root, "Plain", &exe, "");
    steam::wrap(&root, "42", appid, "plain", &runner(tmp)).unwrap();
    let mut off = entry("off", &exe);
    off.steam = Some(config::SteamLink { account: "42".into(), appid: 5, enabled: false, ..Default::default() });
    config::update(|c| {
        c.games.push(entry("plain", &exe));
        c.games.push(off.clone());
        Ok(())
    })
    .unwrap();

    assert_eq!(wrapped::relink(Some("off")).unwrap(), Vec::<String>::new(), "no shortcut starts it");
    assert_eq!(wrapped::relink(None).unwrap(), ["plain"]);
    let cfg = config::load().unwrap();
    let l = cfg.game("plain").unwrap().steam.clone().unwrap();
    assert!(l.enabled && l.appid == appid && l.account == "42");
    assert_eq!(cfg.game("off").unwrap().steam.as_ref().map(|l| l.appid), Some(5));
    assert!(wrapped::relink(None).unwrap().is_empty(), "once");
}

/// A shortcut goes on starting a game by its key: another program of that
/// name doesn't get it, the same program does, with the shortcut.
#[test]
fn the_key_a_shortcut_starts_stays_its_programs() {
    let _one = one();
    let dir = tempfile::tempdir().unwrap();
    let tmp = dir.path();
    let root = device(tmp, "pc");
    let mine = game(tmp, "pc", "plain", Some("here"));
    let appid = shortcut(&root, "Plain", &mine, "");
    steam::wrap(&root, "42", appid, "plain", &runner(tmp)).unwrap();

    let add = |exe: &Path| games::add_custom("Plain", Some(exe.to_path_buf()), vec!["{install}/save/**".into()], None, None).unwrap();
    let other = add(&game(tmp, "elsewhere", "plain", None));
    assert_eq!((other.key.as_str(), other.steam.is_some()), ("plain-2", false));
    let same = add(&mine);
    assert_eq!(same.key, "plain");
    assert!(same.steam.is_some_and(|l| l.enabled && l.appid == appid));
}

/// The Switch's own card, continued here by an emulator's game; and a key
/// another version has in the cloud isn't taken.
#[test]
fn an_emulators_game_continues_the_switch_s_card_under_a_key_of_its_own() {
    let _one = one();
    let dir = tempfile::tempdir().unwrap();
    let tmp = dir.path();
    device(tmp, "pc");
    let saves = vec!["{nxsave-01007ef00011e000}/**".to_string(), "{nxdevice-01007ef00011e000}/**".to_string()];
    let def = |key: &str, name: &str, adapter: Option<&str>, saves: &[String]| {
        CloudGame::from(&GameEntry { key: key.into(), name: name.into(), adapter: adapter.map(str::to_string), saves: saves.to_vec(), ..Default::default() })
    };
    let console = def("nx-01007ef00011e000", "旷野之息", None, &saves);
    let cemu = def("breath-of-the-wild", "Breath of the Wild", Some("cemu"), &["{mlc}/usr/save/00050000/101c9300/**".to_string()]);
    let ctx = Ctx::load().unwrap();
    for g in [&console, &cemu] {
        ctx.cloud().unwrap().put_game(g).unwrap();
    }
    // Another device plays it in Ryujinx, on that card.
    let have = Have { key: "botw-ryujinx".into(), record: console.key.clone(), platform: "emu:ryujinx".into(), added: true };
    let list = Presence { device: "d-x".into(), name: "Other".into(), games: vec![have], ..Default::default() };
    ctx.cloud().unwrap().files().write("presence/d-x.json", &serde_json::to_vec(&list).unwrap()).unwrap();
    let cached = read_list();
    assert!(cached.games.len() == 2 && cached.presence.len() == 1);

    let ryujinx = tmp.join("emu").join("Ryujinx.exe");
    write(&ryujinx, b"exe");
    let f = Found {
        id: "emulator:ryujinx:default:01007EF00011E000".into(),
        name: "Breath of the Wild".into(),
        source: "emulator".into(),
        adapter: Some("ryujinx".into()),
        saves: saves.clone(),
        exe: Some(ryujinx.to_string_lossy().into_owned()),
        args: "\"botw.xci\"".into(),
        ..Default::default()
    };
    let g = games::add_from_cloud_as(&console, &f).unwrap();
    assert_eq!((g.adapter.as_deref(), g.record.as_deref(), g.args.as_str()), (Some("ryujinx"), Some(console.key.as_str()), "\"botw.xci\""));
    assert_eq!(g.key, "breath-of-the-wild-2", "that key is Cemu's in the cloud");
    assert_eq!(g.exe.as_deref(), Some(ryujinx.as_path()));

    // With the emulator's program picked by hand: the same.
    games::remove(&g.key).unwrap();
    let (ends, _) = import(&[Item { key: console.key.clone(), found: None, exe: Some(ryujinx.clone()) }]);
    let key = ends[0].added.clone().unwrap_or_else(|| panic!("{:?}", ends[0].step));
    let cfg = config::load().unwrap();
    let g = cfg.game(&key).unwrap();
    assert_ne!(g.key, console.key);
    assert_eq!((g.adapter.as_deref(), g.record.as_deref()), (Some("ryujinx"), Some(console.key.as_str())));
    // Cemu's own, added again, keeps the key the cloud has it under.
    let again = games::free_key(&cfg, "breath-of-the-wild", &savelib::entry_of(&cemu));
    assert_eq!(again, "breath-of-the-wild");
}

/// Two versions of a game under two keys (Steam's and the Xbox app's): a
/// version added again doesn't take the key of the other.
#[test]
fn a_version_does_not_take_the_key_of_another_platform_s() {
    let _one = one();
    let dir = tempfile::tempdir().unwrap();
    let tmp = dir.path();
    device(tmp, "pc");
    let def = |key: &str| {
        CloudGame::from(&GameEntry { key: key.into(), name: "Denshattack!".into(), ludusavi_title: Some("Denshattack!".into()), ..Default::default() })
    };
    let ctx = Ctx::load().unwrap();
    for key in ["denshattack", "denshattack-2"] {
        ctx.cloud().unwrap().put_game(&def(key)).unwrap();
    }
    let have = |key: &str, platform: &str| Have { key: key.into(), record: "denshattack-2".into(), platform: platform.into(), added: true };
    let list = Presence { device: "d-x".into(), games: vec![have("denshattack", "pc:xbox"), have("denshattack-2", "pc:steam")], ..Default::default() };
    ctx.cloud().unwrap().files().write("presence/d-x.json", &serde_json::to_vec(&list).unwrap()).unwrap();
    read_list();
    let cfg = config::load().unwrap();
    let mut steams = savelib::entry_of(&def(""));
    steams.store = Some(Default::default());
    assert_eq!(games::free_key(&cfg, "denshattack", &steams), "denshattack-2");
    let mut xbox = savelib::entry_of(&def(""));
    xbox.exe = Some(PathBuf::from(if cfg!(windows) { "C:/XboxGames/Denshattack!/Content/gamelaunchhelper.exe" } else { "/x/gamelaunchhelper.exe" }));
    assert_eq!(games::free_key(&cfg, "denshattack", &xbox), "denshattack");
}

const PRIME: &str = "010012101468c000";

/// The Switch's own saves of a game, put in the cloud the way its card is.
fn switch_saves(tmp: &Path, key: &str, save: &str) {
    let nand = tmp.join("nand").join(key);
    write(&nand.join("save.bin"), save.as_bytes());
    let mut g = entry(key, &nand.join("none.exe"));
    g.name = "METROID PRIME REMASTERED".into();
    g.exe = None;
    g.saves = vec![format!("{{nxsave-{PRIME}}}/**")];
    g.roots.insert(format!("nxsave-{PRIME}"), nand.to_string_lossy().into_owned());
    config::update(|c| {
        c.games.push(g);
        Ok(())
    })
    .unwrap();
    upload(key);
}

/// A Switch's save goes into the game's recompilation, which keeps the very
/// same files (`rules/games`): the program found here or picked is added as
/// the version it is, shares the Switch's line, and has the save at once. One
/// that never ran has it with its first sync after that: before, nothing says
/// in which of its places it keeps saves, unless another device of the user
/// has it already and noted the folder on the line.
#[test]
fn a_switch_save_goes_into_the_recompilation() {
    let _one = one();
    let dir = tempfile::tempdir().unwrap();
    let tmp = dir.path();
    device(tmp, "a");
    switch_saves(tmp, "prime", "from the Switch");

    // Started before or not, found by the scan or picked by the user.
    for (n, (picked, started)) in [(true, false), (true, true), (false, false), (false, true)].into_iter().enumerate() {
        let name = format!("b{n}");
        device(tmp, &name);
        let list = read_list();
        let card = list.games.iter().find(|g| g.key == "prime").unwrap();
        assert!(card.adapter.is_none(), "the Switch's own card");
        let exe = tmp.join(&name).join("PrimeRecomp").join("primerecomp.exe");
        write(&exe, b"exe");
        let folder = exe.with_file_name("save").join("save_0");
        if started {
            fs::create_dir_all(&folder).unwrap();
        }
        let item = match picked {
            true => Item { key: "prime".into(), found: None, exe: Some(exe.clone()) },
            false => Item { key: "prime".into(), found: Some(Found { adapter: Some("primerecomp".into()), ..found("PrimeRecomp", &exe) }), exe: None },
        };
        let (ends, told) = import(&[item]);
        let key = ends[0].added.clone().unwrap();
        if started || n > 0 {
            assert_eq!(ends[0].step, Step::Taken, "{name}: {told:?}");
        } else {
            assert_eq!(ends[0].step, Step::Added, "{name}: {told:?}");
            assert!(!folder.exists(), "{name}: nothing is written on a guess");
            fs::create_dir_all(&folder).unwrap();
            let ctx = Ctx::load().unwrap();
            let o = sync::sync(&ctx, &ctx.game(&key).unwrap(), Resolution::Auto, Trigger::SyncNow).unwrap();
            assert!(matches!(o, Outcome::Pulled { .. }), "{name}: {o:?}");
        }
        assert_eq!(fs::read_to_string(folder.join("save.bin")).unwrap(), "from the Switch", "{name}");
        let g = config::load().unwrap().game(&key).unwrap().clone();
        assert_eq!((g.adapter.as_deref(), g.saves.len()), (Some("primerecomp"), 0), "{name}: its own rule and folders");
        assert!(!g.bind.is_empty(), "{name}: on the Switch's line");

        // What is played there goes on on that line.
        write(&folder.join("save.bin"), format!("played on {name}").as_bytes());
        upload(&key);
        device(tmp, "a");
        let ctx = Ctx::load().unwrap();
        let o = sync::sync(&ctx, &ctx.game("prime").unwrap(), Resolution::Auto, Trigger::SyncNow).unwrap();
        assert!(matches!(o, Outcome::Pulled { .. }), "{name}: {o:?}");
        write(&tmp.join("nand").join("prime").join("save.bin"), b"from the Switch");
        upload("prime");
    }

    // Other progress there already: nothing is written over it.
    device(tmp, "c");
    read_list();
    let exe = tmp.join("c").join("PrimeRecomp").join("primerecomp.exe");
    write(&exe, b"exe");
    write(&exe.with_file_name("save").join("save_0").join("save.bin"), b"mine");
    let (ends, _) = import(&[Item { key: "prime".into(), found: None, exe: Some(exe.clone()) }]);
    assert_eq!(ends[0].step, Step::Compare);
    assert_eq!(fs::read_to_string(exe.with_file_name("save").join("save_0").join("save.bin")).unwrap(), "mine");

    // A program that is neither: said what is needed.
    device(tmp, "d");
    read_list();
    let other = tmp.join("d").join("other.exe");
    write(&other, b"exe");
    let (ends, _) = import(&[Item { key: "prime".into(), found: None, exe: Some(other) }]);
    assert!(matches!(&ends[0].step, Step::Failed { message } if message.contains("Ryujinx")), "{:?}", ends[0].step);
}

/// Xenoblade Chronicles 2 on the Switch, whose recompilation keeps saves in
/// `profile/save/<account id>`, an id every install makes up for itself.
const XC2: &str = "0100e95004038000";

fn xc2_on_the_switch(tmp: &Path, save: &str) {
    let nand = tmp.join("nand").join("xc2");
    write(&nand.join("bf2savefile.sav"), save.as_bytes());
    let mut g = entry("xc2", &nand.join("none.exe"));
    g.name = "Xenoblade Chronicles 2".into();
    g.exe = None;
    g.saves = vec![format!("{{nxsave-{XC2}}}/**")];
    g.roots.insert(format!("nxsave-{XC2}"), nand.to_string_lossy().into_owned());
    config::update(|c| {
        c.games.push(g);
        Ok(())
    })
    .unwrap();
    upload("xc2");
}

/// XC2 Recomp as RecompLauncher installs it, added from the cloud's card.
/// Its key and the folder its installs' save folders are in.
fn xc2_recomp(tmp: &Path, name: &str, folders: &[&str]) -> (String, PathBuf, Step) {
    device(tmp, name);
    read_list();
    let exe = tmp.join(name).join("XC2").join("game").join("xc2.exe");
    write(&exe, b"exe");
    let saves = exe.with_file_name("profile").join("save");
    for f in folders {
        fs::create_dir_all(saves.join(f)).unwrap();
    }
    let (ends, _) = import(&[Item { key: "xc2".into(), found: None, exe: Some(exe) }]);
    (ends[0].added.clone().unwrap(), saves, ends[0].step.clone())
}

fn sync_now(key: &str, how: Resolution) -> anyhow::Result<Outcome> {
    let ctx = Ctx::load().unwrap();
    sync::sync(&ctx, &ctx.game(key).unwrap(), how, Trigger::SyncNow)
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The folders in `dir`, and how many files are below it.
fn inside(dir: &Path) -> (Vec<String>, usize) {
    let mut names: Vec<String> = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    (names, walkdir::WalkDir::new(dir).into_iter().flatten().filter(|e| e.file_type().is_file()).count())
}

/// A folder each install names itself: the one this install has, never
/// another device's, also where the user's other device already has the
/// version on the Switch's line. An install that never ran has none, so
/// nothing is written until it has.
#[test]
fn a_switch_save_goes_into_the_folder_the_install_made() {
    let _one = one();
    let dir = tempfile::tempdir().unwrap();
    let tmp = dir.path();
    device(tmp, "a");
    xc2_on_the_switch(tmp, "from the Switch");

    for (n, started) in [false, true, false].into_iter().enumerate() {
        let (name, uid) = (format!("b{n}"), format!("{n:032x}"));
        let folders: &[&str] = if started { &[&uid] } else { &[] };
        let (key, saves, step) = xc2_recomp(tmp, &name, folders);
        if !started {
            assert_eq!(step, Step::Added, "{name}");
            for _ in 0..2 {
                // However often it is asked for, whatever it says.
                let _ = sync_now(&key, Resolution::Auto);
                assert_eq!(inside(&saves), (vec![], 0), "{name}: nothing is written on a guess");
            }
            fs::create_dir_all(saves.join(&uid)).unwrap();
            let o = sync_now(&key, Resolution::Auto).unwrap();
            assert!(matches!(o, Outcome::Pulled { .. }), "{name}: {o:?}");
        } else {
            assert_eq!(step, Step::Taken, "{name}");
        }
        assert_eq!(inside(&saves), (vec![uid.clone()], 1), "{name}: only in its own folder");
        assert_eq!(read(&saves.join(&uid).join("bf2savefile.sav")), "from the Switch", "{name}");
        let g = config::load().unwrap().game(&key).unwrap().clone();
        assert_eq!(g.adapter.as_deref(), Some("xc2-recomp-2"), "{name}");
        assert_eq!(g.bind.iter().map(|b| b.local.clone()).collect::<Vec<_>>(), [format!("install/game/profile/save/{uid}")], "{name}");

        // What is played there goes on on the Switch's line.
        write(&saves.join(&uid).join("bf2savefile.sav"), format!("played on {name}").as_bytes());
        upload(&key);
        device(tmp, "a");
        let o = sync_now("xc2", Resolution::Auto).unwrap();
        assert!(matches!(o, Outcome::Pulled { .. }), "{name}: {o:?}");
        assert_eq!(read(&tmp.join("nand/xc2/bf2savefile.sav")), format!("played on {name}"));
        write(&tmp.join("nand/xc2/bf2savefile.sav"), b"from the Switch");
        upload("xc2");
    }
}

/// Several such folders: nothing says which one the game uses, so it doesn't
/// join the line, nothing is written into any, and the two are never taken
/// for one save. The folder the user picks is the one.
#[test]
fn several_folders_of_installs_are_never_mixed() {
    let _one = one();
    let dir = tempfile::tempdir().unwrap();
    let tmp = dir.path();
    device(tmp, "a");
    xc2_on_the_switch(tmp, "from the Switch");

    let (key, saves, step) = xc2_recomp(tmp, "b", &["aa", "bb"]);
    assert_eq!(step, Step::Added);
    let _ = sync_now(&key, Resolution::Auto);
    assert_eq!(inside(&saves), (vec!["aa".into(), "bb".into()], 0));
    assert!(config::load().unwrap().game(&key).unwrap().bind.is_empty());
    // Nor does a transfer by hand pick one: it asks for the folder.
    let ctx = Ctx::load().unwrap();
    let id = ctx.cloud().unwrap().list_snapshots("xc2").unwrap()[0].id.clone();
    let asks = |base: Option<&Path>| transfer::plan_version(&ctx, "xc2", &id, &key, base).unwrap().needs_folder;
    assert!(asks(None) && !asks(Some(&saves.join("bb"))));

    // Picked on the game's page: that one.
    saveplaces::change(&key, Some(&saves), &saves.join("bb")).unwrap();
    let o = sync_now(&key, Resolution::Auto).unwrap();
    assert!(matches!(o, Outcome::Pulled { .. }), "{o:?}");
    assert_eq!(inside(&saves.join("aa")).1, 0);
    assert_eq!(read(&saves.join("bb/bf2savefile.sav")), "from the Switch");

    // A second one that turns up once it syncs: nothing more is read or
    // written until the user says which.
    let (key, saves, _) = xc2_recomp(tmp, "c", &["cc"]);
    assert_eq!(read(&saves.join("cc/bf2savefile.sav")), "from the Switch");
    write(&saves.join("dd/bf2savefile.sav"), b"another account");
    for how in [Resolution::Auto, Resolution::UseCloud(None), Resolution::UseLocal(None)] {
        let e = sync_now(&key, how.clone()).expect_err("which of the two?");
        assert!(format!("{e:#}").contains("several save folders") || format!("{e:#}").contains("好几个存档文件夹"), "{how:?}: {e:#}");
    }
    let ctx = Ctx::load().unwrap();
    assert!(sync::check(&ctx, &ctx.game(&key).unwrap()).message.is_some());
    assert_eq!(read(&saves.join("cc/bf2savefile.sav")), "from the Switch");
    assert_eq!(read(&saves.join("dd/bf2savefile.sav")), "another account");
    device(tmp, "a");
    let o = sync_now("xc2", Resolution::Auto).unwrap();
    assert!(matches!(o, Outcome::UpToDate), "nothing went up: {o:?}");
}

/// Installed again, the game has another folder: it gets the line's saves,
/// the folder that is gone isn't made again, and the saves that went with it
/// don't count as deleted. With other saves in the new one, the user says.
#[test]
fn an_install_made_again_gets_its_saves_back() {
    let _one = one();
    let dir = tempfile::tempdir().unwrap();
    let tmp = dir.path();
    device(tmp, "a");
    xc2_on_the_switch(tmp, "from the Switch");
    let (key, saves, _) = xc2_recomp(tmp, "b", &["aa"]);
    assert_eq!(read(&saves.join("aa/bf2savefile.sav")), "from the Switch");

    // Gone, and not started yet: nothing goes up, nothing is made.
    fs::remove_dir_all(saves.parent().unwrap()).unwrap();
    let ctx = Ctx::load().unwrap();
    let o = sync::sync(&ctx, &ctx.game(&key).unwrap(), Resolution::Auto, Trigger::PreLaunch).unwrap();
    assert!(matches!(o, Outcome::NothingToSave), "{o:?}");
    assert!(sync_now(&key, Resolution::Auto).is_err(), "asked for: says what to do");
    assert!(!saves.exists());

    fs::create_dir_all(saves.join("bb")).unwrap();
    let o = sync_now(&key, Resolution::Auto).unwrap();
    assert!(matches!(o, Outcome::Pulled { .. }), "{o:?}");
    assert_eq!(inside(&saves), (vec!["bb".into()], 1));
    assert_eq!(read(&saves.join("bb/bf2savefile.sav")), "from the Switch");

    // Again, and played before the next sync.
    fs::remove_dir_all(&saves).unwrap();
    write(&saves.join("cc/bf2savefile.sav"), b"a new start");
    let o = sync_now(&key, Resolution::Auto).unwrap();
    assert!(matches!(o, Outcome::Conflict { .. }), "{o:?}");
    assert_eq!(read(&saves.join("cc/bf2savefile.sav")), "a new start");
}

/// The other way round: the Switch shares the line of the recompilation,
/// whose folder on the line is the one its install made up. Installed again
/// there and its new saves kept, the line has them in another folder: the
/// Switch goes on with that one, and its save is never taken for deleted.
#[test]
fn a_switch_follows_the_folder_on_the_recompilations_line() {
    let _one = one();
    let dir = tempfile::tempdir().unwrap();
    let tmp = dir.path();
    device(tmp, "b");
    let exe = tmp.join("b/XC2/game/xc2.exe");
    write(&exe, b"exe");
    let profile = exe.with_file_name("profile");
    write(&profile.join("account.uid"), b"aa");
    write(&profile.join("save/aa/bf2savefile.sav"), b"from the PC");
    let mut g = entry("xc2", &exe);
    g.name = "Xenoblade Chronicles 2".into();
    g.adapter = Some("xc2-recomp-2".into());
    g.install = Some(tmp.join("b/XC2"));
    g.saves = Vec::new();
    config::update(|c| {
        c.games.push(g);
        Ok(())
    })
    .unwrap();
    upload("xc2");

    device(tmp, "a");
    read_list();
    let nand = tmp.join("nand/xc2");
    fs::create_dir_all(&nand).unwrap();
    let mut g = entry("xc2-switch", &nand.join("none.exe"));
    g.name = "Xenoblade Chronicles 2".into();
    g.exe = None;
    g.saves = vec![format!("{{nxsave-{XC2}}}/**")];
    g.roots.insert(format!("nxsave-{XC2}"), nand.to_string_lossy().into_owned());
    config::update(|c| {
        c.games.push(g);
        Ok(())
    })
    .unwrap();
    let o = sync_now("xc2-switch", Resolution::Auto).unwrap();
    assert!(matches!(o, Outcome::Pulled { .. }), "{o:?}");
    assert_eq!(read(&nand.join("bf2savefile.sav")), "from the PC");
    assert_eq!(inside(&nand).1, 1, "the install's account id stays there");

    device(tmp, "b");
    fs::remove_dir_all(&profile).unwrap();
    write(&profile.join("account.uid"), b"bb");
    write(&profile.join("save/bb/bf2savefile.sav"), b"installed again");
    upload("xc2");

    device(tmp, "a");
    let o = sync_now("xc2-switch", Resolution::Auto).unwrap();
    let files = read(&nand.join("bf2savefile.sav"));
    assert!(matches!(o, Outcome::Conflict { .. } | Outcome::Pulled { .. }), "{o:?}");
    if matches!(o, Outcome::Conflict { .. }) {
        assert_eq!(files, "from the PC");
        sync_now("xc2-switch", Resolution::UseCloud(None)).unwrap();
    }
    assert_eq!(read(&nand.join("bf2savefile.sav")), "installed again");
    let canon = |key: &str| config::load().unwrap().game(key).unwrap().bind.iter().map(|b| b.canon.clone()).collect::<Vec<_>>();
    assert_eq!(canon("xc2-switch"), ["install/game/profile/save/bb"]);
    write(&nand.join("bf2savefile.sav"), b"played on the Switch");
    upload("xc2-switch");
    device(tmp, "b");
    let o = sync_now("xc2", Resolution::Auto).unwrap();
    assert!(matches!(o, Outcome::Pulled { .. }), "{o:?}");
    assert_eq!(inside(&profile.join("save")), (vec!["bb".into()], 1));
    assert_eq!(read(&profile.join("save/bb/bf2savefile.sav")), "played on the Switch");
    assert_eq!(read(&profile.join("account.uid")), "bb");

    // The saves of two installs in one version: nothing says which is the
    // Switch's, so nothing of either comes, and nothing goes up.
    write(&profile.join("save/cc/bf2savefile.sav"), b"another install");
    write(&profile.join("save/bb/bf2savefile.sav"), b"played on the PC");
    upload("xc2");
    device(tmp, "a");
    for how in [Resolution::Auto, Resolution::UseCloud(None), Resolution::UseLocal(None)] {
        assert!(sync_now("xc2-switch", how.clone()).is_err(), "{how:?}");
    }
    assert_eq!(read(&nand.join("bf2savefile.sav")), "played on the Switch");
    device(tmp, "b");
    let o = sync_now("xc2", Resolution::Auto).unwrap();
    assert!(matches!(o, Outcome::UpToDate), "{o:?}");
}
