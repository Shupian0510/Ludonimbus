//! Every time a game is played counts once, however Ludonimbus came to see
//! it: a shortcut Steam started without the launch wrapper (Steam counts it,
//! and the background sees the game run), games that share an emulator (its
//! program says nothing about which of them runs), and two versions of one
//! game seen running at the same time.

use chrono::{DateTime, Duration, Utc};
use ludonimbus_core::config::{AppConfig, GameEntry, SteamLink};
use ludonimbus_core::playtime::{self, DeviceLog, Via};
use std::fs;
use std::path::{Path, PathBuf};

const APPID: u32 = 4079546474;

struct Pc {
    home: PathBuf,
    cfg: AppConfig,
}

impl Pc {
    fn new(tmp: &Path) -> Pc {
        let home = tmp.join("home");
        let root = tmp.join("Steam");
        fs::create_dir_all(root.join("userdata/42/config")).unwrap();
        let mut cfg = AppConfig::default();
        cfg.device.id = "d-pc".into();
        cfg.device.name = "PC".into();
        cfg.steam.root = Some(root);
        std::env::set_var("LUDONIMBUS_HOME", &home);
        Pc { home, cfg }
    }

    /// Steam writes its count of the shortcut.
    fn steam_writes(&self, minutes: u64) {
        let text = format!(
            r#""UserLocalConfigStore" {{ "Software" {{ "Valve" {{ "Steam" {{ "apps" {{ "{}" {{ "Playtime" "{minutes}" }} }} }} }} }} }}"#,
            APPID as i32
        );
        fs::write(self.cfg.steam.root.as_ref().unwrap().join("userdata/42/config/localconfig.vdf"), text).unwrap();
    }

    /// Two hours go by: what the logs hold is that much older.
    fn two_hours_later(&self) {
        let ago = Duration::hours(2);
        for f in fs::read_dir(self.home.join("playtime")).unwrap().flatten().map(|e| e.path()).filter(|p| p.is_file()) {
            let mut log: DeviceLog = serde_json::from_slice(&fs::read(&f).unwrap()).unwrap();
            for s in &mut log.sessions {
                (s.start, s.end) = (s.start - ago, s.end - ago);
            }
            log.clocks.iter_mut().for_each(|c| c.at -= ago);
            fs::write(&f, serde_json::to_vec(&log).unwrap()).unwrap();
        }
    }

    /// The game `key` was played for `minutes` until a moment ago.
    fn played(&self, key: &str, minutes: i64, via: Via) -> bool {
        let (start, end) = last(minutes);
        playtime::record(&self.cfg, self.cfg.game(key).unwrap(), start, end, via).unwrap()
    }

    fn minutes(&self, key: &str) -> u64 {
        playtime::summary(&self.cfg, key).total_secs / 60
    }

    fn sessions(&self, key: &str) -> usize {
        playtime::load_local(key).map_or(0, |l| l.sessions.len())
    }
}

fn last(minutes: i64) -> (DateTime<Utc>, DateTime<Utc>) {
    let end = Utc::now();
    (end - Duration::minutes(minutes), end)
}

// One test: the tests of this file share LUDONIMBUS_HOME (a process-wide variable).
#[test]
fn time_played_counts_once() {
    let tmp = tempfile::tempdir().unwrap();
    let mut pc = Pc::new(tmp.path());
    a_shortcut_started_without_the_wrapper(&mut pc);
    games_of_one_emulator(&mut pc, tmp.path());
    games_of_an_emulator_that_counts_nothing(&mut pc);
    two_versions_seen_at_once(&mut pc);
}

fn a_shortcut_started_without_the_wrapper(pc: &mut Pc) {
    pc.cfg.games.push(GameEntry {
        key: "zelda".into(),
        name: "Zelda".into(),
        exe: Some("C:/Games/Zelda/zelda.exe".into()),
        steam: Some(SteamLink { account: "42".into(), appid: APPID, enabled: false, original: None, created: false }),
        ..Default::default()
    });
    pc.steam_writes(100);
    playtime::refresh_all(&pc.cfg, |m| panic!("{m}"));
    assert_eq!(pc.minutes("zelda"), 100);

    // Started from Steam, which counts it; the background sees the game run.
    pc.two_hours_later();
    pc.steam_writes(130);
    assert!(pc.played("zelda", 30, Via::Direct));
    assert_eq!(pc.minutes("zelda"), 130, "Steam's 30 minutes and the background's are the same");

    // Again, and Steam writes its file only later.
    pc.two_hours_later();
    assert!(pc.played("zelda", 30, Via::Direct));
    assert_eq!(pc.minutes("zelda"), 160);
    pc.steam_writes(160);
    playtime::refresh_all(&pc.cfg, |m| panic!("{m}"));
    assert_eq!(pc.minutes("zelda"), 160);

    // Outside Steam: Steam counts nothing, and it stays Ludonimbus's own
    // time when Steam counts another session after it.
    pc.two_hours_later();
    assert!(pc.played("zelda", 20, Via::Direct));
    assert_eq!(pc.minutes("zelda"), 180);
    pc.two_hours_later();
    // Through the wrapper: Steam counts its syncs too.
    pc.steam_writes(171);
    assert!(pc.played("zelda", 10, Via::Steam));
    assert_eq!(pc.minutes("zelda"), 191);

    // Steam's count is read in the middle of a session.
    pc.two_hours_later();
    let (start, end) = last(60);
    let mut log = playtime::load_local("zelda").unwrap();
    (log.clocks[0].secs, log.clocks[0].at) = (201 * 60, start + Duration::minutes(30));
    fs::write(pc.home.join("playtime/zelda.json"), serde_json::to_vec(&log).unwrap()).unwrap();
    pc.steam_writes(231);
    assert!(playtime::record(&pc.cfg, pc.cfg.game("zelda").unwrap(), start, end, Via::Direct).unwrap());
    assert_eq!(pc.minutes("zelda"), 231 + 20);
}

fn games_of_one_emulator(pc: &mut Pc, tmp: &Path) {
    let ryujinx = tmp.join("Ryujinx");
    let counts = |id: &str, minutes: u64| {
        let dir = ryujinx.join(format!("portable/games/{id}/gui"));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("metadata.json"), format!(r#"{{ "timespan_played": "{:02}:{:02}:00" }}"#, minutes / 60, minutes % 60)).unwrap();
    };
    let (mhgu, botw) = ("0100770008dd8000", "01007ef00011e000");
    for (key, id) in [("mhgu", mhgu), ("botw", botw)] {
        pc.cfg.games.push(GameEntry {
            key: key.into(),
            name: key.into(),
            adapter: Some("ryujinx".into()),
            exe: Some(ryujinx.join("Ryujinx.exe")),
            saves: vec![format!("{{nxsave-{id}}}/**")],
            ..Default::default()
        });
    }
    counts(mhgu, 200);
    counts(botw, 10);
    playtime::refresh_all(&pc.cfg, |m| panic!("{m}"));
    assert_eq!((pc.minutes("mhgu"), pc.minutes("botw")), (200, 10));

    // Breath of the Wild is played; both look as if they ran. Whichever is recorded first.
    for (n, order) in [["mhgu", "botw"], ["botw", "mhgu"]].iter().enumerate() {
        pc.two_hours_later();
        counts(botw, 10 + 30 * (n as u64 + 1));
        let recorded = order.map(|key| (key, pc.played(key, 30, Via::Direct)));
        assert!(recorded.contains(&("botw", true)) && recorded.contains(&("mhgu", false)), "{recorded:?}");
        assert_eq!((pc.minutes("mhgu"), pc.minutes("botw")), (200, 10 + 30 * (n as u64 + 1)));
    }

    // Both, one after the other, without the emulator being closed.
    pc.two_hours_later();
    counts(mhgu, 220);
    counts(botw, 110);
    assert!(pc.played("mhgu", 62, Via::Direct) && pc.played("botw", 62, Via::Direct));
    assert_eq!((pc.minutes("mhgu"), pc.minutes("botw")), (220, 110));

    // An emulator that stopped counting tells nothing: what was seen stays.
    pc.two_hours_later();
    assert!(pc.played("mhgu", 30, Via::Direct));
    assert_eq!(pc.minutes("mhgu"), 250);
}

/// No count to go by: the launch wrapper of one says which one ran.
fn games_of_an_emulator_that_counts_nothing(pc: &mut Pc) {
    for key in ["okami", "ico"] {
        pc.cfg.games.push(GameEntry { key: key.into(), name: key.into(), exe: Some("C:/PCSX2/pcsx2-qt.exe".into()), ..Default::default() });
    }
    assert!(pc.played("okami", 30, Via::Steam));
    assert!(!pc.played("ico", 30, Via::Direct));
    assert_eq!((pc.minutes("okami"), pc.sessions("ico")), (30, 0));
    // Later, by itself.
    pc.two_hours_later();
    assert!(pc.played("ico", 40, Via::Direct));
    assert_eq!((pc.minutes("okami"), pc.minutes("ico")), (30, 40));
}

/// Two entries of one game (found twice, say) share its program.
fn two_versions_seen_at_once(pc: &mut Pc) {
    let keys = ["celeste".to_string(), "celeste-2".to_string()];
    for key in &keys {
        pc.cfg.games.push(GameEntry { key: key.clone(), name: "Celeste".into(), exe: Some("C:/Games/Celeste/Celeste.exe".into()), ..Default::default() });
    }
    assert!(pc.played("celeste", 30, Via::Direct) && pc.played("celeste-2", 30, Via::Direct));
    assert_eq!(playtime::summary_of(&pc.cfg, &keys).total_secs / 60, 30);
    pc.two_hours_later();
    assert!(pc.played("celeste-2", 10, Via::Direct));
    assert_eq!(playtime::summary_of(&pc.cfg, &keys).total_secs / 60, 40);
}
