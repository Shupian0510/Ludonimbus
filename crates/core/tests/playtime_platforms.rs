//! Playtime from the platforms' own counts (docs/archive/plan-playtime.md): a game
//! played as its Steam version on two PCs of one account and as its Xbox
//! version, and an emulator game played before Ludonimbus was there. Each
//! count is counted once: Steam's is the account's (two PCs reading it are
//! one count), two versions of one game show one total, and the time an
//! emulator counted before Ludonimbus is in.

use chrono::{Duration, Utc};
use ludonimbus_core::cloud::gamedata::Folders;
use ludonimbus_core::cloud::local::LocalFolder;
use ludonimbus_core::cloud::store::Store;
use ludonimbus_core::config::{AppConfig, GameEntry, StoreLink};
use ludonimbus_core::playtime::{self, Via, TRACKED};
use std::fs;
use std::path::Path;

/// A PC with Steam (account 42), where Steam counted `minutes` of Celeste.
fn device(tmp: &Path, id: &str, minutes: u32) -> AppConfig {
    let steam = tmp.join(id).join("Steam");
    fs::create_dir_all(steam.join("userdata/42/config")).unwrap();
    let localconfig = format!(
        r#""UserLocalConfigStore" {{ "Software" {{ "Valve" {{ "Steam" {{ "apps" {{ "504230" {{ "LastPlayed" "1790000000" "Playtime" "{minutes}" }} }} }} }} }} }}"#
    );
    fs::write(steam.join("userdata/42/config/localconfig.vdf"), localconfig).unwrap();
    let mut cfg = AppConfig::default();
    cfg.device.id = id.into();
    cfg.device.name = id.to_uppercase();
    cfg.steam.root = Some(steam);
    cfg.games.push(GameEntry {
        key: "celeste".into(),
        name: "Celeste".into(),
        store: Some(StoreLink { account: "42".into(), appid: 504230, mode: Default::default(), wrapper: false, original_options: None }),
        ..Default::default()
    });
    std::env::set_var("LUDONIMBUS_HOME", tmp.join(id).join("home"));
    cfg
}

fn sources(s: &playtime::Summary) -> Vec<(&str, u64)> {
    s.sources.iter().map(|x| (x.source.as_str(), x.secs)).collect()
}

#[test]
fn every_platform_counted_once() {
    let tmp = tempfile::tempdir().unwrap();
    fs::create_dir_all(tmp.path().join("cloud")).unwrap();
    let store = LocalFolder::new(tmp.path().join("cloud"));
    store.check().unwrap();
    let store: &dyn Store = &store;
    // Both versions write into the card's folder (the Xbox version joined it).
    let at = |key: &str| Folders::new(key, &["celeste".to_string()]);

    // PC A: Steam counted 20 hours; the Xbox version, which nothing counts,
    // was played 5 hours. Both are versions of one game in the library.
    let mut a = device(tmp.path(), "d-a", 1200);
    let xbox = GameEntry { key: "celeste-xbox".into(), name: "Celeste".into(), ..Default::default() };
    a.games.push(xbox.clone());
    let start = Utc::now() - Duration::hours(6);
    assert!(playtime::record(&a, &xbox, start, start + Duration::hours(5), Via::Direct).unwrap());
    playtime::sync(store, &a, &at("celeste")).unwrap();
    playtime::sync(store, &a, &at("celeste-xbox")).unwrap();
    let sum = playtime::sync(store, &a, &at("celeste")).unwrap();
    assert_eq!(sum.total_secs, 25 * 3600);
    assert_eq!(sources(&sum), vec![("steam", 20 * 3600), (TRACKED, 5 * 3600)]);
    // The total is the game's: the same from either version, never their sum.
    assert_eq!(playtime::summary(&a, "celeste-xbox").total_secs, 25 * 3600);
    assert_eq!(playtime::summary_of(&a, &["celeste".to_string()]).total_secs, 25 * 3600);
    assert_eq!(sum.last_played.map(|t| t >= start + Duration::hours(5)), Some(true));
    // Steam's count is the account's, on no device; the Xbox hours are this PC's.
    assert_eq!(sum.devices.iter().map(|d| (d.device.as_str(), d.secs)).collect::<Vec<_>>(), vec![("d-a", 5 * 3600)]);

    // PC B, same Steam account: its Steam hasn't caught up yet (19 h 10 min).
    // The two reads are one count, the newer one.
    let b = device(tmp.path(), "d-b", 1150);
    let sum = playtime::sync(store, &b, &at("celeste")).unwrap();
    assert_eq!(sum.total_secs, 25 * 3600);
    assert_eq!(sources(&sum), vec![("steam", 20 * 3600), (TRACKED, 5 * 3600)]);

    // B plays an hour from Steam, after Steam's count was read; Steam on B
    // writes it when Steam exits.
    let start = playtime::load_local("celeste").unwrap().clocks[0].at;
    let b_game = b.games[0].clone();
    assert!(playtime::record(&b, &b_game, start, start + Duration::hours(1), Via::Direct).unwrap());
    let sum = playtime::sync(store, &b, &at("celeste")).unwrap();
    assert_eq!(sum.total_secs, 25 * 3600 + 3600, "B's count read before the session, plus it");
    fs::write(
        tmp.path().join("d-b/Steam/userdata/42/config/localconfig.vdf"),
        r#""UserLocalConfigStore" { "Software" { "Valve" { "Steam" { "apps" { "504230" { "Playtime" "1260" } } } } } }"#,
    )
    .unwrap();
    let sum = playtime::sync(store, &b, &at("celeste")).unwrap();
    assert_eq!(sum.total_secs, 26 * 3600, "Steam has it now: counted once");

    // Back on A, whose Steam still says 20 hours: B's newer read wins.
    std::env::set_var("LUDONIMBUS_HOME", tmp.path().join("d-a").join("home"));
    assert_eq!(playtime::sync(store, &a, &at("celeste")).unwrap().total_secs, 26 * 3600);

    // An emulator game played in Ryujinx before Ludonimbus: its count is
    // read on start-up, and a file kept for it.
    let ryujinx = tmp.path().join("Ryujinx");
    let meta = ryujinx.join("portable/games/0100770008dd8000/gui");
    fs::create_dir_all(&meta).unwrap();
    fs::write(meta.join("metadata.json"), r#"{ "title": "MHGU", "timespan_played": "03:44:38.1156313", "last_played_utc": "2026-09-29T17:40:49.1743076Z" }"#)
        .unwrap();
    a.games.push(GameEntry {
        key: "mhgu".into(),
        name: "Monster Hunter Generations Ultimate".into(),
        adapter: Some("ryujinx".into()),
        exe: Some(ryujinx.join("Ryujinx.exe")),
        saves: vec!["{nxsave-0100770008dd8000}/**".into(), "{nxdevice-0100770008dd8000}/**".into()],
        ..Default::default()
    });
    assert!(playtime::load_local("mhgu").is_none());
    playtime::refresh_all(&a, |m| panic!("{m}"));
    let sum = playtime::summary(&a, "mhgu");
    assert_eq!(sum.total_secs, 13478);
    assert_eq!(sum.sources.iter().map(|x| (x.name.as_str(), x.secs)).collect::<Vec<_>>(), vec![("Ryujinx", 13478)]);
    assert_eq!(sum.devices.iter().map(|d| (d.device.as_str(), d.secs, d.this_device)).collect::<Vec<_>>(), vec![("d-a", 13478, true)]);
    // Read again, nothing changed: the file isn't written again.
    let before = fs::metadata(tmp.path().join("d-a/home/playtime/mhgu.json")).unwrap().modified().unwrap();
    playtime::refresh_all(&a, |m| panic!("{m}"));
    assert_eq!(fs::metadata(tmp.path().join("d-a/home/playtime/mhgu.json")).unwrap().modified().unwrap(), before);
    // A game nothing counted and nobody played gets no file.
    a.games.push(GameEntry { key: "unplayed".into(), name: "Unplayed".into(), ..Default::default() });
    playtime::refresh_all(&a, |m| panic!("{m}"));
    assert!(playtime::load_local("unplayed").is_none());
}
