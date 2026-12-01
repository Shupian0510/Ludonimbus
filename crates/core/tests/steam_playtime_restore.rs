//! Steam zeroed a shortcut's playtime (seen on 2026-11-30: 22 hours of
//! Ocarina of Time became the 54 minutes of the session after): Ludonimbus
//! keeps what Steam had counted, sees that Steam shows clearly less, and puts
//! Steam's count back by changing that one value of `localconfig.vdf`.

use chrono::{Duration, Utc};
use ludonimbus_core::config::{AppConfig, GameEntry, SteamLink};
use ludonimbus_core::playtime::{self, Clock, DeviceLog, Session, SteamGap, Via, STEAM_GAP_MINUTES};
use std::fs;
use std::path::{Path, PathBuf};

const KEY: &str = "zelda-oot";
/// Ocarina of Time's shortcut; Steam keys its block as `-215420822`.
const APPID: u32 = 4079546474;

/// `localconfig.vdf` the way Steam writes it (tabs, LF), with the
/// shortcut's block keyed `id` (none when `None`), another shortcut and a
/// game Steam installed around it.
fn localconfig(id: &str, minutes: Option<u64>) -> String {
    let block = match minutes {
        Some(m) => format!("\t\t\t\t\t\"{id}\"\n\t\t\t\t\t{{\n\t\t\t\t\t\t\"Playtime2wks\"\t\t\"54\"\n\t\t\t\t\t\t\"Playtime\"\t\t\"{m}\"\n\t\t\t\t\t}}\n"),
        None => String::new(),
    };
    format!(
        "\"UserLocalConfigStore\"\n{{\n\t\"Software\"\n\t{{\n\t\t\"Valve\"\n\t\t{{\n\t\t\t\"Steam\"\n\t\t\t{{\n\t\t\t\t\"apps\"\n\t\t\t\t{{\n\
         \t\t\t\t\t\"-294272278\"\n\t\t\t\t\t{{\n\t\t\t\t\t\t\"Playtime2wks\"\t\t\"42\"\n\t\t\t\t\t\t\"Playtime\"\t\t\"42\"\n\t\t\t\t\t}}\n\
         {block}\
         \t\t\t\t\t\"1358700\"\n\t\t\t\t\t{{\n\t\t\t\t\t\t\"LastPlayed\"\t\t\"1795394088\"\n\t\t\t\t\t\t\"Playtime\"\t\t\"71\"\n\t\t\t\t\t}}\n\
         \t\t\t\t}}\n\t\t\t}}\n\t\t}}\n\t}}\n}}\n"
    )
}

struct Pc {
    home: PathBuf,
    cfg: AppConfig,
    game: GameEntry,
    file: PathBuf,
}

impl Pc {
    fn new(tmp: &Path) -> Pc {
        let home = tmp.join("home");
        let root = tmp.join("Steam");
        let config = root.join("userdata").join("42").join("config");
        fs::create_dir_all(&config).unwrap();
        let mut cfg = AppConfig::default();
        cfg.device.id = "d-pc".into();
        cfg.device.name = "PC".into();
        cfg.steam.root = Some(root);
        let game = GameEntry {
            key: KEY.into(),
            name: "Zelda".into(),
            steam: Some(SteamLink { account: "42".into(), appid: APPID, enabled: true, original: None, created: false }),
            ..Default::default()
        };
        std::env::set_var("LUDONIMBUS_HOME", &home);
        Pc { home, cfg, game, file: config.join("localconfig.vdf") }
    }

    /// Steam writes its file (it does when it exits or a game ends).
    fn steam_writes(&self, text: &str) {
        fs::write(&self.file, text).unwrap();
    }

    fn backups(&self) -> Vec<String> {
        let dir = self.home.join("steam-backups");
        let mut names: Vec<String> =
            fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
        names.sort();
        names
    }
}

/// The lines of `after` that differ from `before`, as (before, after).
fn changed_lines(before: &str, after: &str) -> Vec<(String, String)> {
    assert_eq!(before.lines().count(), after.lines().count(), "no line added or removed");
    before.lines().zip(after.lines()).filter(|(a, b)| a != b).map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

// One test: the tests of this file share LUDONIMBUS_HOME (a process-wide variable).
#[test]
fn steam_zeroed_a_shortcut_and_its_count_is_put_back() {
    let tmp = tempfile::tempdir().unwrap();
    let pc = Pc::new(tmp.path());
    let signed = (APPID as i32).to_string();

    // A day ago Ludonimbus read Steam's 1325 minutes; two hours ago a
    // session from Steam (53 minutes) followed. Steam showed both then.
    let now = Utc::now();
    let read_at = now - Duration::days(1);
    let start = now - Duration::hours(2);
    let log = DeviceLog {
        version: 1,
        device: "d-pc".into(),
        device_name: "PC".into(),
        steam_baseline: None,
        sessions: vec![Session { start, end: start + Duration::minutes(53), secs: 53 * 60, via: Via::Steam, platform: None, line: None }],
        clocks: vec![Clock {
            source: "steam".into(),
            account: "42".into(),
            title: APPID.to_string(),
            secs: 1325 * 60,
            at: read_at,
            last_played: None,
            only: Some(Via::Steam),
        }],
        updated_at: now,
    };
    fs::create_dir_all(pc.home.join("playtime")).unwrap();
    fs::write(pc.home.join("playtime").join(format!("{KEY}.json")), serde_json::to_vec(&log).unwrap()).unwrap();
    pc.steam_writes(&localconfig(&signed, Some(1325 + 53)));
    assert_eq!(playtime::steam_gap(&pc.cfg, &pc.game), None, "Steam shows what it counted");
    let seen = playtime::ensure(&pc.cfg, &pc.game).unwrap().clocks[0].clone();
    assert_eq!(seen.secs, (1325 + 53) * 60);
    assert!(seen.at > read_at);

    // Steam zeroed the count and shows only what it counted since.
    pc.steam_writes(&localconfig(&signed, Some(54)));
    let log = playtime::ensure(&pc.cfg, &pc.game).unwrap();
    assert_eq!((log.clocks[0].secs, log.clocks[0].at), (seen.secs, seen.at), "a lower count doesn't replace what Steam had counted");
    assert_eq!(playtime::summary(&pc.cfg, KEY).total_secs, (1325 + 53) * 60, "the total doesn't drop");

    // The shortfall is offered, and put back with only that value changed.
    assert_eq!(playtime::steam_gap(&pc.cfg, &pc.game), Some(SteamGap { steam_minutes: 54, expected_minutes: 1325 + 53 }));
    let before = fs::read_to_string(&pc.file).unwrap();
    assert_eq!(playtime::restore_steam(&pc.cfg, &pc.game).unwrap(), 1378);
    let after = fs::read_to_string(&pc.file).unwrap();
    assert_eq!(changed_lines(&before, &after), vec![("\t\t\t\t\t\t\"Playtime\"\t\t\"54\"".into(), "\t\t\t\t\t\t\"Playtime\"\t\t\"1378\"".into())]);
    let backups = pc.backups();
    assert_eq!(backups.len(), 1);
    assert!(backups[0].starts_with("localconfig-42-"), "{backups:?}");
    assert_eq!(fs::read_to_string(pc.home.join("steam-backups").join(&backups[0])).unwrap(), before, "the copy is the file as Steam wrote it");
    assert_eq!(playtime::steam_gap(&pc.cfg, &pc.game), None);
    // Ludonimbus reads the count back: no time is counted twice.
    assert_eq!(playtime::summary(&pc.cfg, KEY).total_secs, 1378 * 60);
    // Nothing short any more: nothing is changed.
    assert!(playtime::restore_steam(&pc.cfg, &pc.game).is_err());
    assert_eq!(fs::read_to_string(&pc.file).unwrap(), after);

    // Steam not having written its file yet is no loss: not offered.
    let start = Utc::now();
    assert!(playtime::record(&pc.cfg, &pc.game, start, start + Duration::minutes(STEAM_GAP_MINUTES as i64 - 1), Via::Steam).unwrap());
    assert_eq!(playtime::steam_gap(&pc.cfg, &pc.game), None);
    // A session started outside Steam isn't Steam's to count.
    let start = Utc::now() + Duration::seconds(1);
    assert!(playtime::record(&pc.cfg, &pc.game, start, start + Duration::hours(3), Via::Direct).unwrap());
    assert_eq!(playtime::steam_gap(&pc.cfg, &pc.game), None);

    // Steam dropped the shortcut's block altogether: it is made again.
    pc.steam_writes(&localconfig(&signed, None));
    let expected = 1378 + STEAM_GAP_MINUTES - 1;
    assert_eq!(playtime::steam_gap(&pc.cfg, &pc.game), Some(SteamGap { steam_minutes: 0, expected_minutes: expected }));
    assert_eq!(playtime::restore_steam(&pc.cfg, &pc.game).unwrap(), expected);
    let text = fs::read_to_string(&pc.file).unwrap();
    assert_eq!(playtime::steam_minutes(pc.cfg.steam.root.as_ref().unwrap(), "42", APPID), Some(expected));
    assert!(text.contains("\"-294272278\"") && text.contains("\"1358700\""), "the other blocks stay");

    // An older Steam keyed the block by the unsigned id: that block is the one changed.
    pc.steam_writes(&localconfig(&APPID.to_string(), Some(10)));
    let before = fs::read_to_string(&pc.file).unwrap();
    assert_eq!(playtime::restore_steam(&pc.cfg, &pc.game).unwrap(), expected);
    let after = fs::read_to_string(&pc.file).unwrap();
    assert_eq!(changed_lines(&before, &after), vec![("\t\t\t\t\t\t\"Playtime\"\t\t\"10\"".into(), format!("\t\t\t\t\t\t\"Playtime\"\t\t\"{expected}\""))]);
    assert!(!after.contains(&format!("\"{signed}\"")));

    // A game that isn't in Steam has nothing to put back.
    let mut not_in_steam = pc.game.clone();
    not_in_steam.steam = None;
    assert_eq!(playtime::steam_gap(&pc.cfg, &not_in_steam), None);
    assert!(playtime::restore_steam(&pc.cfg, &not_in_steam).is_err());
}
