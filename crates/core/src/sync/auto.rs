//! Online auto-sync (the 1.0 backlog, item 3): a game whose save line has it
//! on takes the other devices' newer versions by itself, in the background.
//! It is an opt-in exception to docs/archive/plan-positioning.md, section 6,
//! decision 3, under which only games started through Steam are written by
//! themselves.
//!
//! - **The choice is on the card** ([`v2::Line::auto`]). Any device on the
//!   line turns it on or off for all of them; each device learns it when it
//!   reads the cards ([`learn`]) and keeps it in the game's state.
//! - **Who may write.** A sync nobody chose writes a newer version only when
//!   it simply continues the saves here: they didn't change since the last
//!   sync, and the cloud's version comes after them. Anything else is a
//!   conflict for the user, as ever. The pull keeps the saves it replaces
//!   (in the cloud, and for 「撤销」 on the game's page). The background
//!   loop (the app's watcher) also waits until the game, and the emulator it
//!   runs in, have been closed for two minutes.
//! - **Noticing news** ([`Doorbell`]). A device that uploads a version
//!   rewrites its record in `devices/` at once. One listing of `devices/`
//!   tells whether any record changed, and only those records are read. A
//!   line folder where another device is now at another version gets
//!   looked at. When the cloud is quiet, a round costs one request.
//! - **When it can't be on** ([`blocked`]): Steam Cloud keeps the saves, the
//!   saves are the Xbox app's containers, sync is manual for the game here,
//!   no cloud, or no save line yet.

use crate::cloud::library;
use crate::cloud::store::{join, Store};
use crate::cloud::v2::LineAuto;
use crate::cloud::DeviceInfo;
use crate::config::{CloudConfig, GameEntry};
use crate::state::{self, GameState};
use anyhow::{bail, Result};
use chrono::Utc;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Duration;
use ts_rs::TS;

use super::Ctx;

/// The game `key` takes the other devices' newer versions by itself here:
/// its line has auto-sync on, and sync isn't manual for it on this device.
pub fn on(game: &GameEntry) -> bool {
    game.auto_sync && state::game(&game.key).auto
}

/// Why online auto-sync can't be turned on for a game here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum AutoBlock {
    /// No cloud connected.
    NoCloud,
    /// Steam Cloud keeps its saves ([`GameEntry::backup_only`]): Steam
    /// brings the progress.
    SteamCloud,
    /// Its saves are the Xbox app's containers, written only when the user
    /// says so.
    XboxApp,
    /// Sync is manual for it on this device.
    Manual,
    /// It has no save line in the cloud yet: sync it once first.
    NotSynced,
}

/// Why online auto-sync can't be on for `game` here, if it can't.
pub fn blocked(has_cloud: bool, game: &GameEntry, st: &GameState) -> Option<AutoBlock> {
    if !has_cloud {
        Some(AutoBlock::NoCloud)
    } else if game.backup_only() {
        Some(AutoBlock::SteamCloud)
    } else if crate::bind::has_wgs(&game.bind) || crate::games::source(game).kind == crate::games::SourceKind::Xbox {
        Some(AutoBlock::XboxApp)
    } else if !game.auto_sync {
        Some(AutoBlock::Manual)
    } else if st.line.is_none() {
        Some(AutoBlock::NotSynced)
    } else {
        None
    }
}

/// Turn online auto-sync on or off for the save line `game` follows here:
/// on its card, so for every device on that line.
pub fn set(ctx: &Ctx, game: &GameEntry, on: bool) -> Result<()> {
    if on {
        if let Some(why) = blocked(ctx.has_cloud(), game, &state::game(&game.key)) {
            bail!(crate::tr!("这个游戏不能开联网自动同步（{:?}）", "Online auto-sync can't be on for this game ({:?})", why));
        }
    }
    let cloud = ctx.cloud()?;
    let place = cloud.place(&game.key)?;
    let Some(mut card) = cloud.card(&game.key)? else {
        bail!(crate::tr!("这个游戏还没有上传过存档，云端没有它的记录", "This game hasn't uploaded any saves yet, so the cloud has no record of it"));
    };
    let Some(line) = card.lines.iter_mut().find(|l| l.path == place.dir()) else {
        bail!(crate::tr!("在云端找不到这个游戏的存档线", "This game's save line wasn't found in the cloud"));
    };
    line.auto = Some(LineAuto { on, by: ctx.cfg.device.name.clone(), at: Utc::now() });
    library::save(cloud.files(), &card, cloud.device_id(), Utc::now())?;
    cloud.forget_records();
    state::update_game(&game.key, |g| g.auto = on)?;
    super::log(format!("{}: online auto-sync {}", game.key, if on { "on" } else { "off" }));
    Ok(())
}

/// Learn from the cards which of this device's games have auto-sync on
/// (the records are read at most once a minute; only changed ones are
/// fetched again). The games whose choice changed.
pub fn learn(ctx: &Ctx) -> Result<Vec<String>> {
    let autos = ctx.cloud()?.record_autos()?;
    remember(&autos)
}

/// Keep in each game's state whether its line is one of `autos` (line
/// folders with auto-sync on). The games whose choice changed.
pub fn remember(autos: &BTreeSet<String>) -> Result<Vec<String>> {
    let st = state::load();
    let changed: Vec<(String, bool)> = st
        .games
        .iter()
        .filter_map(|(key, g)| {
            let now = g.line.as_ref().is_some_and(|l| autos.contains(l.dir()));
            (now != g.auto).then(|| (key.clone(), now))
        })
        .collect();
    if !changed.is_empty() {
        state::update(|s| {
            for (key, now) in &changed {
                if let Some(g) = s.games.get_mut(key) {
                    g.auto = *now;
                }
            }
        })?;
    }
    Ok(changed.into_iter().map(|(k, _)| k).collect())
}

/// How often the background looks for news, by cloud: one listing of
/// `devices/` each time while nothing changed. Slower clouds and ones that
/// limit requests are asked less often.
pub fn every(cloud: &CloudConfig) -> Duration {
    let minutes = match cloud {
        CloudConfig::None => 10,
        CloudConfig::LocalFolder { .. } => 1,
        CloudConfig::BaiduPan { .. } | CloudConfig::Quark { .. } | CloudConfig::BaiduOpenList { .. } => 10,
        // Jianguoyun (Nutstore) limits WebDAV requests per account.
        CloudConfig::WebDav { url, .. } if url.contains("jianguoyun") || url.contains("nutstore") => 5,
        CloudConfig::GoogleDrive { .. } | CloudConfig::WebDav { .. } | CloudConfig::S3 { .. } => 3,
    };
    Duration::from_secs(minutes * 60)
}

/// The other devices' records in `devices/`, as a doorbell: what changed
/// since the last look.
#[derive(Debug, Default)]
pub struct Doorbell {
    /// The listing tag of each record when it was last read, by file name.
    tags: HashMap<String, String>,
    /// The version each device was at on each line folder, by record file.
    at: HashMap<String, BTreeMap<String, Option<String>>>,
    looked: bool,
}

impl Doorbell {
    /// List `devices/` once, and read the records whose listing changed,
    /// this device's aside. The line folders where another device is now at
    /// another version than at the last look. `None` the first time, when
    /// anything may have changed.
    pub fn look(&mut self, store: &dyn Store, own_id: &str) -> Result<Option<BTreeSet<String>>> {
        let own = format!("{own_id}.json");
        let entries = store.list("devices")?;
        let mut rung = BTreeSet::new();
        for e in entries.iter().filter(|e| !e.is_dir && e.name.ends_with(".json") && e.name != own) {
            // A cloud whose listing has no tags has every record read.
            if !e.tag.is_empty() && self.tags.get(&e.name) == Some(&e.tag) {
                continue;
            }
            let Some(bytes) = store.read(&join(&["devices", &e.name]))? else { continue };
            let Ok(info) = serde_json::from_slice::<DeviceInfo>(&bytes) else { continue };
            let now: BTreeMap<String, Option<String>> = info.installs.iter().map(|i| (i.dir.clone(), i.synced.clone())).collect();
            let before = self.at.insert(e.name.clone(), now.clone()).unwrap_or_default();
            rung.extend(now.iter().filter(|(dir, synced)| before.get(*dir) != Some(*synced)).map(|(dir, _)| dir.clone()));
            self.tags.insert(e.name.clone(), e.tag.clone());
        }
        // A record removed is forgotten.
        self.tags.retain(|name, _| entries.iter().any(|e| &e.name == name));
        self.at.retain(|name, _| entries.iter().any(|e| &e.name == name));
        let first = !std::mem::replace(&mut self.looked, true);
        Ok((!first).then_some(rung))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud::memory::Memory;
    use crate::cloud::DeviceInstall;
    use crate::config::{StoreLink, StoreMode};

    fn record(store: &Memory, id: &str, lines: &[(&str, &str)]) {
        let info = DeviceInfo {
            id: id.into(),
            name: id.to_uppercase(),
            os: "windows x86_64".into(),
            app_version: "1.0.0".into(),
            last_seen: Utc::now(),
            layout: 2,
            installs: lines
                .iter()
                .map(|(dir, synced)| DeviceInstall {
                    game: "g".into(),
                    line: "main".into(),
                    dir: dir.to_string(),
                    synced: Some(synced.to_string()),
                    ..Default::default()
                })
                .collect(),
            kind: None,
            extra: Default::default(),
        };
        store.write(&join(&["devices", &format!("{id}.json")]), &serde_json::to_vec(&info).unwrap()).unwrap();
    }

    #[test]
    fn the_doorbell_tells_the_lines_another_device_moved_on() {
        let store = Memory::new();
        record(&store, "here", &[("games/a/saves/main", "1")]);
        record(&store, "deck", &[("games/a/saves/main", "1"), ("games/b/saves/main", "7")]);
        let mut bell = Doorbell::default();
        assert_eq!(bell.look(&store, "here").unwrap(), None, "the first look: anything may have changed");
        assert_eq!(bell.look(&store, "here").unwrap(), Some(BTreeSet::new()), "nothing changed");
        // The deck uploaded a version of game b.
        record(&store, "deck", &[("games/a/saves/main", "1"), ("games/b/saves/main", "8")]);
        assert_eq!(bell.look(&store, "here").unwrap(), Some(BTreeSet::from(["games/b/saves/main".to_string()])));
        // This device's own record and a rewrite that changes nothing ring nothing.
        record(&store, "here", &[("games/a/saves/main", "2")]);
        record(&store, "deck", &[("games/b/saves/main", "8"), ("games/a/saves/main", "1")]);
        assert_eq!(bell.look(&store, "here").unwrap(), Some(BTreeSet::new()));
        // A new device with a line.
        record(&store, "lap", &[("games/c/saves/main", "1")]);
        assert_eq!(bell.look(&store, "here").unwrap(), Some(BTreeSet::from(["games/c/saves/main".to_string()])));
    }

    #[test]
    fn auto_sync_is_not_for_steam_cloud_xbox_manual_or_unsynced_games() {
        let line = || Some(crate::state::LineRef { game: "g".into(), line: "main".into(), dirs: vec!["games/g/saves/main".into()], ..Default::default() });
        let synced = GameState { line: line(), ..Default::default() };
        let game = GameEntry { key: "g".into(), name: "G".into(), auto_sync: true, ..Default::default() };
        assert_eq!(blocked(true, &game, &synced), None);
        assert_eq!(blocked(false, &game, &synced), Some(AutoBlock::NoCloud));
        assert_eq!(blocked(true, &game, &GameState::default()), Some(AutoBlock::NotSynced));
        assert_eq!(blocked(true, &GameEntry { auto_sync: false, ..game.clone() }, &synced), Some(AutoBlock::Manual));
        let steam = GameEntry { store: Some(StoreLink { appid: 1, mode: StoreMode::Backup, ..Default::default() }), ..game.clone() };
        assert_eq!(blocked(true, &steam, &synced), Some(AutoBlock::SteamCloud));
    }

    #[test]
    fn clouds_that_limit_requests_are_asked_less_often() {
        let webdav = |url: &str| CloudConfig::WebDav { url: url.into(), username: String::new(), folder: "Ludonimbus".into() };
        assert_eq!(every(&CloudConfig::LocalFolder { path: "x".into() }), Duration::from_secs(60));
        assert_eq!(every(&webdav("https://nas.local/dav")), Duration::from_secs(180));
        assert_eq!(every(&webdav("https://dav.jianguoyun.com/dav/")), Duration::from_secs(300));
        assert_eq!(every(&CloudConfig::Quark { folder: "Ludonimbus".into() }), Duration::from_secs(600));
    }
}
