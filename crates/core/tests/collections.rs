//! What is chosen for the library's collections, on two devices with one
//! cloud and one Steam account (`ludonimbus_core::collections`,
//! `steamcollections`): what one changes the other learns, Steam's word about
//! what the other device did changes nothing by mistake, and a new device
//! starts as the others are.
//!
//! One test, because the data directory is chosen through an environment
//! variable.

use ludonimbus_core::cloud;
use ludonimbus_core::collections::{self, CollectionView, LIBRARY};
use ludonimbus_core::config::{self, AppConfig, CloudConfig, GameEntry, SteamLink};
use ludonimbus_core::snapshot::Trigger;
use ludonimbus_core::steamcollections::{self, Diff, Want};
use ludonimbus_core::sync::{self, Ctx, Resolution};
use ludonimbus_core::{savelib, shelf};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Each game's shortcut in Steam.
const APPS: [(&str, u32); 2] = [("tale", 3_000_000_001), ("maze", 3_000_000_002)];
const TALE: u32 = APPS[0].1;
const MAZE: u32 = APPS[1].1;

struct Device {
    home: PathBuf,
    cloud: PathBuf,
}

impl Device {
    fn new(root: &Path, cloud: &Path, name: &str) -> Device {
        let dev = Device { home: root.join(format!("home-{name}")), cloud: cloud.to_path_buf() };
        fs::create_dir_all(&dev.home).unwrap();
        dev.activate();
        let mut cfg = AppConfig::default();
        cfg.device.id = format!("d-{}", name.to_lowercase());
        cfg.device.name = name.to_string();
        cfg.cloud = CloudConfig::LocalFolder { path: cloud.to_path_buf() };
        for (key, appid) in APPS {
            let saves = root.join(format!("saves-{name}-{key}"));
            fs::create_dir_all(&saves).unwrap();
            fs::write(saves.join("slot1.sav"), key).unwrap();
            cfg.games.push(GameEntry {
                key: key.into(),
                name: key.into(),
                saves: vec!["{data}/**".into()],
                roots: [("data".to_string(), saves.to_string_lossy().into_owned())].into(),
                steam: Some(SteamLink { account: "1".into(), appid, enabled: true, original: None, created: false }),
                auto_sync: true,
                ..Default::default()
            });
        }
        config::update(|c| {
            *c = cfg.clone();
            Ok(())
        })
        .unwrap();
        dev
    }

    fn activate(&self) {
        std::env::set_var("LUDONIMBUS_HOME", &self.home);
    }

    fn ctx(&self) -> Ctx {
        self.activate();
        Ctx::load().unwrap()
    }

    fn learn(&self) -> bool {
        collections::learn(&self.ctx()).unwrap()
    }

    /// What its Steam plugin says changed in Steam.
    fn steam(&self, diff: Diff) -> usize {
        let done = steamcollections::apply(&self.ctx(), "1", &diff, true, Duration::from_secs(60)).unwrap();
        assert!(!done.more);
        done.changes
    }

    fn want(&self) -> Want {
        steamcollections::want(&self.ctx().cfg, "1", true)
    }

    fn list(&self) -> Vec<CollectionView> {
        let cfg = self.ctx().cfg;
        collections::view(&cfg, &savelib::cached(&cfg)).list
    }

    fn names(&self) -> Vec<String> {
        self.list().into_iter().map(|c| c.name).collect()
    }

    /// The tags this device knows the game to have.
    fn tags(&self, key: &str) -> Vec<String> {
        let cfg = self.ctx().cfg;
        shelf::of(&cfg, &savelib::cached(&cfg).tags, key)
    }

    fn file(&self) -> PathBuf {
        self.cloud.join(collections::FILE)
    }
}

fn games(list: &[(&str, u32)]) -> Vec<(String, u32)> {
    list.iter().map(|(t, a)| (t.to_string(), *a)).collect()
}

fn named(list: &[(&str, &[u32])]) -> BTreeMap<String, Vec<u32>> {
    list.iter().map(|(n, a)| (n.to_string(), a.to_vec())).collect()
}

#[test]
fn the_collections_are_the_same_on_every_device() {
    let tmp = tempfile::tempdir().unwrap();
    let cloud = tmp.path().join("cloud");
    fs::create_dir_all(&cloud).unwrap();
    let pc = Device::new(tmp.path(), &cloud, "PC");
    let ctx = pc.ctx();
    for (key, _) in APPS {
        sync::sync(&ctx, &ctx.game(key).unwrap(), Resolution::Auto, Trigger::SyncNow).unwrap();
    }
    pc.learn();

    // Nothing chosen: nothing written, and everything is in Steam.
    assert!(!pc.file().exists());
    assert_eq!((pc.want().enabled, pc.want().name), (true, "Ludonimbus".to_string()));

    // Made empty, it is there; Steam gets it with its first game.
    collections::create(&pc.ctx(), " RPG ").unwrap();
    assert_eq!(pc.list(), [CollectionView { name: "RPG".into(), steam: true, hidden: false }]);
    assert_eq!(pc.want().collections, named(&[("RPG", &[])]));
    for name in ["rpg", "Ludonimbus", "LUDONIMBUS", "  ", "a\nb"] {
        assert!(collections::create(&pc.ctx(), name).is_err(), "{name:?}");
    }
    collections::shelve(&pc.ctx(), &["tale".into(), "maze".into()], "col:RPG", true).unwrap();
    assert_eq!(pc.want().collections, named(&[("RPG", &[TALE, MAZE])]));

    // The library's own collection off, and one hidden in the library: a new
    // device hears of it before its Steam is told anything.
    collections::show(&pc.ctx(), LIBRARY, Some(false), None).unwrap();
    collections::show(&pc.ctx(), "col:RPG", None, Some(false)).unwrap();
    let deck = Device::new(tmp.path(), &cloud, "Deck");
    assert!(savelib::cached(&deck.ctx().cfg).collections.is_none(), "it hasn't looked");
    collections::look_again(&deck.ctx()).unwrap();
    assert!(!deck.want().enabled);
    // In the background it learns all of it: the list too, which nobody opened a window for.
    assert!(deck.learn());
    assert_eq!(deck.want().collections, pc.want().collections);
    assert_eq!(deck.list(), [CollectionView { name: "RPG".into(), steam: true, hidden: true }]);
    assert!(!deck.learn(), "nothing new");

    // Taken out of Steam on the PC: its plugin deletes it there, and Steam
    // brings that to the Deck, which doesn't know why yet. The games stay in
    // it, and the Deck knows now.
    collections::show(&pc.ctx(), "col:RPG", Some(false), None).unwrap();
    assert_eq!((pc.want().collections.len(), pc.want().off), (0, named(&[("RPG", &[TALE, MAZE])])));
    assert_eq!(deck.want().collections.len(), 1, "not yet");
    let gone = Diff { remove: games(&[("col:RPG", TALE), ("col:RPG", MAZE)]), gone: vec!["RPG".into()], ..Diff::default() };
    assert_eq!(deck.steam(gone.clone()), 0);
    assert_eq!(deck.tags("tale"), ["col:RPG"]);
    assert_eq!((deck.want().off, deck.list()[0].steam), (named(&[("RPG", &[TALE, MAZE])]), false));
    // In Steam again: as it was.
    collections::show(&deck.ctx(), "col:RPG", Some(true), None).unwrap();
    assert_eq!(deck.want().collections, named(&[("RPG", &[TALE, MAZE])]));
    assert!(pc.learn());
    assert_eq!(pc.want().collections, deck.want().collections);

    // Both change something without having heard of each other: both stay.
    collections::show(&pc.ctx(), shelf::FAVORITE, Some(false), None).unwrap();
    collections::show(&deck.ctx(), "col:RPG", None, Some(true)).unwrap();
    pc.learn();
    assert!(pc.want().favorite_off && !pc.list()[0].hidden);
    // One wrote over the other's (both had read the same file): put back.
    let older = fs::read(pc.file()).unwrap();
    collections::show(&pc.ctx(), "col:RPG", None, Some(false)).unwrap();
    fs::write(pc.file(), &older).unwrap();
    collections::show(&deck.ctx(), shelf::FAVORITE, Some(true), None).unwrap();
    pc.learn();
    deck.learn();
    for d in [&pc, &deck] {
        assert!(d.list()[0].hidden && !d.want().favorite_off);
    }

    // Renamed on the Deck. Steam brings the new name to the PC before it
    // hears of it: nothing is lost, and what was chosen stays.
    collections::rename(&deck.ctx(), "col:RPG", "角色扮演").unwrap();
    assert_eq!(deck.names(), ["角色扮演"]);
    assert_eq!(deck.want().renamed, BTreeMap::from([("RPG".to_string(), "角色扮演".to_string())]));
    pc.steam(Diff { rename: vec![("col:RPG".into(), "col:角色扮演".into())], ..Diff::default() });
    assert_eq!(pc.list(), [CollectionView { name: "角色扮演".into(), steam: true, hidden: true }]);
    assert_eq!(pc.want().collections, deck.want().collections);
    assert!(collections::rename(&pc.ctx(), "col:角色扮演", "Ludonimbus").is_err());
    // Renamed in Steam itself.
    pc.steam(Diff { rename: vec![("col:角色扮演".into(), "col:Roles".into())], ..Diff::default() });
    deck.learn();
    assert_eq!(deck.list(), [CollectionView { name: "Roles".into(), steam: true, hidden: true }]);

    // Emptied here it stays, also for the other device's Steam.
    collections::shelve(&pc.ctx(), &["tale".into(), "maze".into()], "col:Roles", false).unwrap();
    assert_eq!((pc.names(), pc.want().collections), (vec!["Roles".to_string()], named(&[("Roles", &[])])));
    deck.learn();
    assert_eq!(deck.names(), ["Roles"]);
    // Deleted in Steam it goes.
    assert_eq!(deck.steam(Diff { gone: vec!["Roles".into()], ..Diff::default() }), 1);
    pc.learn();
    assert!(deck.names().is_empty() && pc.names().is_empty());

    // Deleted in Ludonimbus: off the cards, and Steam's of that name isn't
    // taken for a new one by a device that hasn't heard of it.
    collections::shelve(&pc.ctx(), &["tale".into()], "col:Puzzle", true).unwrap();
    deck.learn();
    collections::delete(&pc.ctx(), "col:Puzzle").unwrap();
    assert!(pc.names().is_empty() && pc.tags("tale").is_empty());
    assert_eq!(pc.want().gone, ["Puzzle"]);
    let add = Diff { add: games(&[("col:Puzzle", MAZE)]), ..Diff::default() };
    assert_eq!(deck.steam(add.clone()), 0);
    assert_eq!(deck.want().gone, ["Puzzle"]);
    // Made again in Steam after that: a new one.
    assert_eq!(deck.steam(add), 1);
    pc.learn();
    assert_eq!((pc.want().collections, pc.want().gone.len()), (named(&[("Puzzle", &[MAZE])]), 0));

    // One that isn't in Steam, renamed on both devices at once: the cards say
    // which name counts, and what Steam still has under the old one is that.
    collections::shelve(&pc.ctx(), &["tale".into()], "col:Co-op", true).unwrap();
    collections::show(&pc.ctx(), "col:Co-op", Some(false), None).unwrap();
    deck.learn();
    collections::rename(&pc.ctx(), "col:Co-op", "Together").unwrap();
    collections::rename(&deck.ctx(), "col:Co-op", "With friends").unwrap();
    pc.learn();
    deck.learn();
    for d in [&pc, &deck] {
        assert_eq!(d.names(), ["Puzzle", "Together"]);
        assert_eq!(d.want().off, named(&[("Together", &[TALE])]));
        assert_eq!(d.want().renamed, BTreeMap::from([("Co-op".to_string(), "Together".to_string())]));
    }
    // Made in Steam since with the old name: a new one, whatever was chosen for that.
    assert_eq!(deck.steam(Diff { add: games(&[("col:Co-op", MAZE)]), ..Diff::default() }), 1);
    assert_eq!(deck.want().collections, named(&[("Co-op", &[MAZE]), ("Puzzle", &[MAZE])]));
    // One of the PC's that isn't to be in Steam: the Deck, which hasn't heard
    // of it, doesn't take it for new.
    collections::shelve(&pc.ctx(), &["tale".into()], "col:Short", true).unwrap();
    collections::show(&pc.ctx(), "col:Short", Some(false), None).unwrap();
    assert_eq!(deck.steam(Diff { add: games(&[("col:Short", MAZE)]), ..Diff::default() }), 0);
    assert_eq!(deck.want().off, named(&[("Short", &[TALE]), ("Together", &[TALE])]));
    pc.learn();
    for name in ["Co-op", "Short", "Together"] {
        collections::delete(&pc.ctx(), &format!("col:{name}")).unwrap();
    }
    deck.learn();
    assert_eq!(deck.names(), ["Puzzle"]);

    // The library's own collection of another device, taken for one of the
    // user's by the plugins of 1.0 and 1.1: not any more.
    assert_eq!(pc.steam(Diff { add: games(&[("col:Ludonimbus", TALE), ("col:ludonimbus", MAZE)]), ..Diff::default() }), 0);
    // Turned on again on the PC; the Deck, which doesn't know, finds it in its
    // Steam: it asks before it takes it out.
    assert!(!deck.want().enabled);
    collections::show(&pc.ctx(), LIBRARY, Some(true), None).unwrap();
    deck.steam(Diff { stray: true, ..Diff::default() });
    assert!(deck.want().enabled);
    // Renamed in Steam, then in Ludonimbus; one of the user's names can't be its.
    assert_eq!(deck.steam(Diff { name: Some("My Games".into()), ..Diff::default() }), 1);
    pc.learn();
    assert_eq!((pc.want().name, pc.want().own), ("My Games".to_string(), vec!["Ludonimbus".to_string(), "My Games".to_string()]));
    assert_eq!(pc.steam(Diff { name: Some("Puzzle".into()), ..Diff::default() }), 0);
    assert!(collections::rename(&pc.ctx(), LIBRARY, "puzzle").is_err());
    collections::rename(&pc.ctx(), LIBRARY, "All").unwrap();
    deck.learn();
    assert_eq!(deck.want().name, "All");
    // Deleted in Steam: off everywhere.
    assert_eq!(deck.steam(Diff { deleted: true, ..Diff::default() }), 1);
    pc.learn();
    assert!(!pc.want().enabled);

    // A device that lost its copy (its data folder's list) starts as the others are.
    savelib::forget();
    collections::look_again(&pc.ctx()).unwrap();
    assert_eq!(collections::here(&pc.ctx().cfg), collections::here(&deck.ctx().cfg));

    // The cloud is away: the library's own is set here and goes there later;
    // the others' choices are the cloud's, and say so.
    let away = tmp.path().join("away");
    fs::rename(&cloud, &away).unwrap();
    assert!(collections::show(&pc.ctx(), "col:Puzzle", Some(false), None).is_err());
    let _ = collections::show(&pc.ctx(), LIBRARY, Some(true), None);
    assert!(pc.want().enabled);
    let _ = fs::remove_dir_all(&cloud);
    fs::rename(&away, &cloud).unwrap();
    pc.learn();
    deck.learn();
    assert!(deck.want().enabled);

    // No cloud at all: only this device's.
    let alone = Device::new(tmp.path(), &cloud, "Alone");
    config::update(|c| {
        c.cloud = CloudConfig::None;
        Ok(())
    })
    .unwrap();
    collections::show(&alone.ctx(), LIBRARY, Some(false), None).unwrap();
    collections::rename(&alone.ctx(), LIBRARY, "Mine").unwrap();
    assert_eq!((alone.want().enabled, alone.want().name), (false, "Mine".to_string()));
    assert!(collections::create(&alone.ctx(), "RPG").is_err());
    // Then a cloud nobody has used: a collection can be made before anything
    // is uploaded, and what was chosen without a cloud goes there with it.
    let fresh = tmp.path().join("fresh");
    fs::create_dir_all(&fresh).unwrap();
    cloud::switch_to(CloudConfig::LocalFolder { path: fresh.clone() }, None).unwrap();
    collections::create(&alone.ctx(), "RPG").unwrap();
    let other = Device::new(tmp.path(), &fresh, "Other");
    other.learn();
    assert_eq!((other.want().enabled, other.want().name), (false, "Mine".to_string()));
    assert_eq!(other.names(), ["RPG"]);
}
