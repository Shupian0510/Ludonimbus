//! The collection's shelves (`shelf.rs`): a tag on the game's card in the
//! cloud, set and taken off from any device, read back with the cards.

use anyhow::Result;
use chrono::Utc;
use ludonimbus_core::cloud::library::{self, LibraryCache};
use ludonimbus_core::cloud::memory::Memory;
use ludonimbus_core::cloud::store::{Entry, Store};
use ludonimbus_core::cloud::Cloud;
use ludonimbus_core::cloudtrash::{self, Purged};
use ludonimbus_core::config::{self, AppConfig, CloudConfig, GameEntry, SteamLink};
use ludonimbus_core::shelf::{self, Edited, ARCHIVED, FAVORITE, FINISHED, PINNED};
use ludonimbus_core::snapshot::Trigger;
use ludonimbus_core::steamcollections::{self, Applied, Diff};
use ludonimbus_core::sync::{self, Ctx, Resolution};
use ludonimbus_core::{games, localart, savelib};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// One store shared by the test and the device.
#[derive(Clone, Default)]
struct Shared(Arc<Memory>);

impl Store for Shared {
    fn kind(&self) -> &'static str {
        "memory"
    }
    fn label(&self) -> String {
        "memory".into()
    }
    fn check(&self) -> Result<()> {
        Ok(())
    }
    fn list(&self, dir: &str) -> Result<Vec<Entry>> {
        self.0.list(dir)
    }
    fn read(&self, path: &str) -> Result<Option<Vec<u8>>> {
        self.0.read(path)
    }
    fn download(&self, path: &str, dest: &Path) -> Result<()> {
        self.0.download(path, dest)
    }
    fn write(&self, path: &str, data: &[u8]) -> Result<()> {
        self.0.write(path, data)
    }
    fn upload(&self, path: &str, src: &Path) -> Result<()> {
        self.0.upload(path, src)
    }
    fn remove(&self, path: &str) -> Result<()> {
        self.0.remove(path)
    }
    fn cache_scope(&self) -> Option<String> {
        Some("shelves-test".into())
    }
}

#[test]
fn a_game_goes_on_a_shelf_and_comes_off_it() {
    let dir = tempfile::tempdir().unwrap();
    std::env::set_var("LUDONIMBUS_HOME", dir.path().join("home"));
    let game = dir.path().join("game");
    fs::create_dir_all(game.join("save")).unwrap();
    fs::write(game.join("game.exe"), b"exe").unwrap();
    fs::write(game.join("save").join("slot1.sav"), b"day 1").unwrap();
    let mut cfg = AppConfig::default();
    cfg.device.name = "Desk".into();
    cfg.cloud = CloudConfig::None;
    cfg.games.push(GameEntry {
        key: "hollow".into(),
        name: "Hollow".into(),
        exe: Some(game.join("game.exe")),
        saves: vec!["{install}/save/**".into()],
        auto_sync: true,
        ..Default::default()
    });
    cfg.games.push(GameEntry { key: "never".into(), name: "Never Uploaded".into(), ..Default::default() });
    config::update(|c| {
        *c = cfg.clone();
        Ok(())
    })
    .unwrap();
    let store = Shared::default();
    let ctx = || {
        let cfg = config::load().unwrap();
        let cloud = Cloud::new(Box::new(store.clone()), &cfg.device.id, &cfg.device.name);
        Ctx::with_cloud(cfg, cloud)
    };
    let record = |id: &str| library::get(&library::load(&store, &mut LibraryCache::default()).unwrap().records, id).cloned().unwrap();

    let c = ctx();
    sync::sync(&c, &c.game("hollow").unwrap(), Resolution::Auto, Trigger::SyncNow).unwrap();
    // A game that never uploaded has no card to put on a shelf.
    let c = ctx();
    let err = shelf::set(&c, &["never".into()], FINISHED, true).unwrap_err();
    assert!(format!("{err:#}").contains("record") || format!("{err:#}").contains("记录"), "{err:#}");

    // On both shelves, then off one: the card in the cloud says so.
    let c = ctx();
    let tags = shelf::set(&c, &["hollow".into()], FINISHED, true).unwrap();
    assert_eq!(tags["hollow"], vec![FINISHED.to_string()]);
    shelf::set(&c, &["hollow".into()], ARCHIVED, true).unwrap();
    assert_eq!(record("hollow").tags, vec![FINISHED.to_string(), ARCHIVED.to_string()]);
    // Setting it again changes nothing.
    shelf::set(&c, &["hollow".into()], ARCHIVED, true).unwrap();
    assert_eq!(record("hollow").tags.len(), 2);

    // Another look at the cloud reads them with the cards.
    let c = ctx();
    let by_record = c.cloud().unwrap().record_tags().unwrap();
    assert_eq!(shelf::of(&c.cfg, &by_record, "hollow"), vec![FINISHED.to_string(), ARCHIVED.to_string()]);
    assert!(shelf::of(&c.cfg, &by_record, "never").is_empty());

    // Taken off: gone from the card, even though it was read before.
    shelf::set(&c, &["hollow".into()], FINISHED, false).unwrap();
    assert_eq!(record("hollow").tags, vec![ARCHIVED.to_string()]);
    shelf::set(&c, &["hollow".into()], ARCHIVED, false).unwrap();
    assert!(record("hollow").tags.is_empty());
    assert!(ctx().cloud().unwrap().record_tags().unwrap().is_empty());

    // Favourite and pinned, for several games at once: the game the cloud
    // has no card of is left out, the other is set.
    let tags = shelf::set(&c, &["hollow".into(), "never".into()], FAVORITE, true).unwrap();
    assert_eq!(tags["hollow"], vec![FAVORITE.to_string()]);
    assert!(!tags.contains_key("never"));
    shelf::set(&c, &["hollow".into()], PINNED, true).unwrap();
    assert_eq!(record("hollow").tags, vec![FAVORITE.to_string(), PINNED.to_string()]);
    shelf::set(&c, &["hollow".into()], FAVORITE, false).unwrap();
    assert_eq!(record("hollow").tags, vec![PINNED.to_string()]);

    // Only the shelves there are.
    assert!(shelf::set(&c, &["hollow".into()], "favourite", true).is_err());

    // A collection of the user's: on the card, renamed on every card that has it, then removed.
    shelf::set(&c, &["hollow".into()], "col:正在玩", true).unwrap();
    assert!(record("hollow").tags.contains(&"col:正在玩".to_string()));
    shelf::retag(&c, "col:正在玩", Some("col:RPG")).unwrap();
    let tags = record("hollow").tags;
    assert!(tags.contains(&"col:RPG".to_string()) && !tags.contains(&"col:正在玩".to_string()));
    shelf::retag(&c, "col:RPG", None).unwrap();
    assert!(!record("hollow").tags.iter().any(|t| t.starts_with(shelf::COLLECTION)));
    assert!(shelf::retag(&c, FAVORITE, None).is_err(), "only collections are renamed");

    // One place in the order: a new key replaces the one before.
    shelf::set(&c, &["hollow".into()], "ord:V", true).unwrap();
    shelf::set(&c, &["hollow".into()], "ord:k", true).unwrap();
    let order: Vec<String> = record("hollow").tags.into_iter().filter(|t| t.starts_with(shelf::ORDER)).collect();
    assert_eq!(order, vec!["ord:k".to_string()]);

    // Several tags at once (the Steam plugin's collections): one write for
    // the card, put on wins over taken off, order keys and games without a
    // card left out, nothing written past the deadline or when nothing changes.
    let later = Instant::now() + Duration::from_secs(30);
    let edits = BTreeMap::from([
        ("hollow".to_string(), (vec![FAVORITE.to_string(), "col:RPG".to_string(), "ord:z".to_string()], vec!["col:RPG".to_string(), PINNED.to_string()])),
        ("never".to_string(), (vec![FAVORITE.to_string()], vec![])),
    ]);
    assert_eq!(shelf::edit(&c, &edits, later).unwrap(), Edited { written: 1, more: false });
    assert_eq!(record("hollow").tags, vec!["ord:k".to_string(), "col:RPG".to_string(), FAVORITE.to_string()]);
    assert_eq!(shelf::edit(&c, &edits, later).unwrap(), Edited { written: 0, more: false });
    let soon = BTreeMap::from([("hollow".to_string(), (vec!["col:Later".to_string()], vec![]))]);
    assert_eq!(shelf::edit(&c, &soon, Instant::now()).unwrap(), Edited { written: 0, more: true });
    assert!(!record("hollow").tags.contains(&"col:Later".to_string()));

    // Steam's changes onto the card for a game in Steam (a shortcut in account
    // 1), only what differs from the copy of the cards' tags on this device;
    // other app ids are ignored.
    config::update(|cfg| {
        cfg.cloud = CloudConfig::LocalFolder { path: dir.path().join("cloud") };
        cfg.game_mut("hollow").unwrap().steam = Some(SteamLink { account: "1".into(), appid: 3_000_000_001, enabled: true, original: None, created: false });
        Ok(())
    })
    .unwrap();
    let c = ctx();
    savelib::refresh(&c.cfg, c.cloud().unwrap()).unwrap();
    let budget = Duration::from_secs(30);
    let diff = Diff { add: vec![("col:N64".into(), 3_000_000_001), ("col:N64".into(), 42)], remove: vec![(FAVORITE.into(), 3_000_000_001)], ..Diff::default() };
    assert_eq!(steamcollections::apply(&c, "1", &diff, true, budget).unwrap(), Applied { changes: 1, more: false });
    let tags = record("hollow").tags;
    assert!(tags.contains(&"col:N64".to_string()) && !tags.contains(&FAVORITE.to_string()), "{tags:?}");
    let w = steamcollections::want(&config::load().unwrap(), "1", true);
    assert_eq!((w.apps.clone(), w.cards.clone(), w.collections.get("N64").cloned()), (vec![3_000_000_001], vec![3_000_000_001], Some(vec![3_000_000_001])));
    // The same again: the copy of the tags already has it, nothing is written.
    assert_eq!(steamcollections::apply(&c, "1", &diff, true, budget).unwrap().changes, 0);
    // A slow cloud: what is left waits for the next call.
    let diff = Diff { add: vec![("col:Later".into(), 3_000_000_001)], ..Diff::default() };
    assert!(steamcollections::apply(&c, "1", &diff, true, Duration::ZERO).unwrap().more);

    // Deleted from the library (「最近删除」): refused while this PC manages
    // it; once it doesn't, the card is tagged, put back, and goes for good.
    assert!(cloudtrash::delete(&c, &["hollow".into()], Utc::now()).is_err());
    // No longer managed here: the cloud keeps it, so its grey card keeps the
    // artwork it had.
    config::update(|cfg| {
        cfg.game_mut("hollow").unwrap().steam = None;
        Ok(())
    })
    .unwrap();
    let art = localart::dir("hollow");
    fs::create_dir_all(&art).unwrap();
    fs::write(art.join("cover.png"), b"png").unwrap();
    games::remove("hollow").unwrap();
    assert!(art.join("cover.png").is_file(), "the grey card keeps its cover");
    let c = ctx();
    let deleted = || shelf::deleted_at(&record("hollow").tags);
    // Deleted before its versions were made: a device uploaded since, so a
    // purge puts it back instead.
    cloudtrash::delete(&c, &["hollow".into()], Utc::now() - chrono::Duration::days(400)).unwrap();
    assert!(deleted().is_some());
    assert_eq!(cloudtrash::purge(&c, "hollow").unwrap(), Purged::Back);
    assert!(deleted().is_none());
    // Deleted now, put back, deleted again (one tag of it), then for good.
    cloudtrash::delete(&c, &["hollow".into()], Utc::now()).unwrap();
    cloudtrash::restore(&c, &["hollow".into()]).unwrap();
    assert!(deleted().is_none());
    cloudtrash::delete(&c, &["hollow".into()], Utc::now()).unwrap();
    cloudtrash::delete(&c, &["hollow".into()], Utc::now()).unwrap();
    assert_eq!(record("hollow").tags.iter().filter(|t| t.starts_with(shelf::DELETED)).count(), 1);
    assert!(files_under(&store, "games/hollow") > 0);
    assert_eq!(cloudtrash::purge(&c, "hollow").unwrap(), Purged::Gone);
    assert!(library::read(&store, "hollow").unwrap().is_none());
    assert_eq!(files_under(&store, "games/hollow"), 0);
    assert!(!art.exists(), "gone for good: its artwork goes too");
    assert_eq!(cloudtrash::purge(&c, "hollow").unwrap(), Purged::Gone, "gone already");
}

/// Files anywhere under `dir`.
fn files_under(store: &Shared, dir: &str) -> usize {
    store.list(dir).unwrap().into_iter().map(|e| if e.is_dir { files_under(store, &format!("{dir}/{}", e.name)) } else { 1 }).sum()
}
