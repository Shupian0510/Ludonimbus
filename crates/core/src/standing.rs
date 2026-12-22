//! How a game stands now: who syncs it, and how another device's newer saves
//! get into the ones here.
//!
//! Everything that tells the user either, or promises what will happen to a
//! game's saves by itself, asks [`Standing`]: the window's cards, counts and
//! notifications, what is said while a game is open, the launch wrapper, the
//! panels in Steam. None of them goes by the settings of a game. A game set to
//! 「同步」 only uploads while it can't be told whether Steam Cloud is still off
//! for it, and nobody syncs one set to 「备份」 while Steam Cloud is off: what
//! is promised by the setting alone doesn't happen.
//!
//! The core's rules for a sync go by the same: [`crate::steamcloud::recheck`]
//! before each, and the launch wrapper ([`crate::steamcloud::Found::syncs_first`]).
//! app/test_steam_words.mjs finds a sentence that promises something without
//! asking here, and crates/core/tests/steam_cloud.rs takes every state of a
//! Steam game through a launch and through the background, and compares what
//! became of its saves with what is said here (docs/testing.md).

use crate::config::{self, AppConfig, GameEntry};
use crate::steam::{Health, WrapperHealth};
use crate::steamcloud::{Look, Shown, Syncs};
use crate::sync::{self, StatusReport};
use crate::{bind, pause, steam};
use serde::Serialize;
use std::borrow::Cow;
use ts_rs::TS;

/// How another device's newer saves of a game's own line get into its saves
/// here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum Comes {
    /// The launch wrapper takes them before the game starts through Steam.
    AtLaunch,
    /// The background takes them while the game isn't running.
    InBackground,
    /// One of those two does once syncing goes on: it is paused on this
    /// device ([`crate::pause`]).
    Paused,
    /// Steam Cloud brings them. Ludonimbus writes nothing.
    BySteam,
    /// Not by themselves: the user takes them in Ludonimbus.
    ByHand,
}

impl Comes {
    /// The same of the version that a check of `game` found
    /// ([`StatusReport::head`]). One that the game here may not load isn't
    /// taken by itself ([`StatusReport::too_new`]), and Steam Cloud knows
    /// nothing of one that another version of the game made
    /// ([`crate::versions`]).
    pub fn of(self, game: &GameEntry, report: &StatusReport) -> Comes {
        let others = |platform: &str| !platform.is_empty() && platform != sync::platform(game);
        let foreign = self == Comes::BySteam && report.head.as_ref().is_some_and(|h| others(&h.platform));
        match report.too_new.is_some() || foreign {
            true => Comes::ByHand,
            false => self,
        }
    }
}

/// How any number of games stand, with one read of Steam's settings.
pub struct Standing<'a> {
    cfg: Cow<'a, AppConfig>,
    steam: Look,
    paused: bool,
}

impl<'a> Standing<'a> {
    pub fn load(cfg: &'a AppConfig) -> Standing<'a> {
        Standing::by(Cow::Borrowed(cfg))
    }

    fn by(cfg: Cow<'a, AppConfig>) -> Standing<'a> {
        Standing { steam: Look::at(steam::root(&cfg)), cfg, paused: pause::is_paused() }
    }

    /// [`Standing::comes`] of one game, for what is told once
    /// ([`Standing::now`]).
    pub fn comes_now(cfg: &AppConfig, game: &GameEntry) -> Comes {
        let (mut standing, game) = Standing::now(cfg, game);
        standing.comes(&game)
    }

    /// [`Standing::syncs_first`] of one game, for what is told once
    /// ([`Standing::now`]).
    pub fn syncs_first_now(cfg: &AppConfig, game: &GameEntry) -> bool {
        let (mut standing, game) = Standing::now(cfg, game);
        standing.syncs_first(&game)
    }

    /// For what is told of one game, once: a notification or a dialog. It comes
    /// after a session, a sync or a look at the cloud, so it goes by the
    /// settings as they are now, and by the game as it is set in them; by `cfg`
    /// and `game` only while they can't be read. Steam's files are read again
    /// for a moment when they can't be read, as Steam may just be writing them.
    fn now(cfg: &'a AppConfig, game: &GameEntry) -> (Standing<'a>, GameEntry) {
        let cfg = config::load().map_or(Cow::Borrowed(cfg), Cow::Owned);
        let game = cfg.game(&game.key).unwrap_or(game).clone();
        let standing = Standing::by(cfg);
        (Standing { steam: standing.steam.patient(), ..standing }, game)
    }

    /// Who syncs a game Steam installed, and what is shown of it. `None` for
    /// any other game.
    pub fn shown(&mut self, game: &GameEntry) -> Option<Shown> {
        self.steam.shown(game)
    }

    /// How another device's newer saves come here.
    pub fn comes(&mut self, game: &GameEntry) -> Comes {
        let shortcut = steam::health(&self.cfg, game);
        self.comes_with(game, &shortcut)
    }

    /// [`Standing::comes`], with its Steam shortcut looked at already. Whether
    /// Steam starts it through the wrapper is as Ludonimbus set it while that
    /// can't be read, though Steam is there: nobody changed it, as far as is
    /// known.
    pub fn comes_with(&mut self, game: &GameEntry, shortcut: &Health) -> Comes {
        let shown = self.shown(game);
        let through = match (&game.store, shortcut) {
            (Some(link), _) => link.wrapper && self.steam.wrapper(game).is_none_or(|o| o == WrapperHealth::Ok),
            (None, Health::NoSteam) => self.steam.has_steam() && game.steam.as_ref().is_some_and(|link| link.enabled),
            (None, shortcut) => *shortcut == Health::Ok,
        };
        comes(game, shown.map(|s| s.syncs), through, sync::auto::on(game), self.paused)
    }

    /// Whether the launch wrapper syncs the game before it starts: newer
    /// saves are taken then, and the user is asked when both sides changed.
    pub fn syncs_first(&mut self, game: &GameEntry) -> bool {
        both_ways(game, self.shown(game).map(|s| s.syncs))
    }
}

/// Whether Ludonimbus syncs a game by itself, both ways. One Steam installed
/// only while nothing else may sync it (`syncs`).
fn both_ways(game: &GameEntry, syncs: Option<Syncs>) -> bool {
    game.auto_sync && syncs.is_none_or(|s| s == Syncs::Ludonimbus)
}

/// [`Comes`] of a game. `syncs`: who syncs it, for one Steam installed;
/// `through`: Steam starts it through the launch wrapper; `online`: online
/// auto-sync is on for its line ([`sync::auto`]); `paused`: syncing is paused.
fn comes(game: &GameEntry, syncs: Option<Syncs>, through: bool, online: bool, paused: bool) -> Comes {
    if matches!(syncs, Some(Syncs::SteamCloud | Syncs::SteamCloudAgain)) {
        return Comes::BySteam;
    }
    // Written into the Xbox app's containers only when the user says so.
    if !both_ways(game, syncs) || bind::has_wgs(&game.bind) {
        return Comes::ByHand;
    }
    // Managed without the wrapper: the background looks after it ([`crate::steamcloud::poll`]).
    let unwrapped = game.store.as_ref().is_some_and(|s| !s.wrapper);
    match through {
        false if !online && !unwrapped => Comes::ByHand,
        _ if paused => Comes::Paused,
        true => Comes::AtLaunch,
        false => Comes::InBackground,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bind::{Bind, Codec};
    use crate::config::StoreLink;
    use crate::notices;
    use crate::sync::Status;
    use serde_json::{json, Value};

    fn game(auto_sync: bool, bind: Vec<Bind>) -> GameEntry {
        GameEntry { name: "Fake Game".into(), auto_sync, bind, ..GameEntry::default() }
    }

    /// Only what takes the newer saves makes them come by themselves: the
    /// launch wrapper, for a game Steam starts through it, or the background.
    /// Never for a game that isn't synced, or into the Xbox app's containers.
    /// While syncing is paused, neither does.
    #[test]
    fn newer_saves_come_by_themselves_where_something_takes_them() {
        let containers = || vec![Bind { codec: Codec::Wgs, ..Bind::files("appdata/Game", "data") }];
        for (through, online, by_itself) in
            [(true, false, Comes::AtLaunch), (true, true, Comes::AtLaunch), (false, true, Comes::InBackground), (false, false, Comes::ByHand)]
        {
            assert_eq!(comes(&game(true, vec![]), None, through, online, false), by_itself, "through {through}, online {online}");
            let then = if by_itself == Comes::ByHand { Comes::ByHand } else { Comes::Paused };
            assert_eq!(comes(&game(true, vec![]), None, through, online, true), then, "paused, through {through}, online {online}");
            for g in [game(false, vec![]), game(true, containers()), game(false, containers())] {
                for paused in [true, false] {
                    assert_eq!(comes(&g, None, through, online, paused), Comes::ByHand, "{g:?}, through {through}, online {online}, paused {paused}");
                }
            }
        }
    }

    /// The same of a game Steam installed goes by who syncs it. Taken over
    /// without the wrapper, the background takes them; meant to go through it
    /// and started past it, nothing does. A pause stops just what Ludonimbus
    /// does.
    #[test]
    fn those_of_a_game_steam_installed_come_from_whoever_syncs_it() {
        let link = |wrapper| Some(StoreLink { wrapper, ..StoreLink::default() });
        for auto_sync in [true, false] {
            for (wrapper, through) in [(true, true), (true, false), (false, false)] {
                for (online, paused) in [(true, false), (false, false), (true, true), (false, true)] {
                    let g = GameEntry { store: link(wrapper), ..game(auto_sync, vec![]) };
                    let what = format!("auto-sync {auto_sync}, wrapper {wrapper}, through {through}, online {online}, paused {paused}");
                    let is = |syncs| comes(&g, Some(syncs), through, online, paused);
                    for steams in [Syncs::SteamCloud, Syncs::SteamCloudAgain] {
                        assert_eq!(is(steams), Comes::BySteam, "{steams:?}, {what}");
                    }
                    for nobodys in [Syncs::UploadsOnly, Syncs::Unsure, Syncs::Halfway, Syncs::Stopped, Syncs::Off, Syncs::NoCloud] {
                        assert_eq!(is(nobodys), Comes::ByHand, "{nobodys:?}, {what}");
                    }
                    let ours = match (auto_sync, through, online || !wrapper) {
                        (false, ..) | (true, false, false) => Comes::ByHand,
                        _ if paused => Comes::Paused,
                        (true, true, _) => Comes::AtLaunch,
                        (true, false, true) => Comes::InBackground,
                    };
                    assert_eq!(is(Syncs::Ludonimbus), ours, "{what}");
                }
            }
        }
    }

    /// Some versions in the cloud get here in another way than any does: the
    /// table that the window's test goes by too (`versions`). Just the ones
    /// that wait for the user are notified of ([`notices::waits_for_you`]).
    /// While the game is open any is told of, unless syncing was paused.
    #[test]
    fn some_versions_are_taken_by_hand() {
        let table: Value = serde_json::from_str(include_str!("../tests/fixtures/steam_choices.json")).unwrap();
        let steams = GameEntry { store: Some(StoreLink::default()), ..game(true, vec![]) };
        for version in table["versions"].as_array().unwrap() {
            let mut report: StatusReport = serde_json::from_value(json!({
                "status": "cloudNewer", "message": null, "localFiles": 1, "localSize": 1, "localHash": null, "snapshotCount": 2,
                "lastSyncedId": null, "lastSyncAt": null, "pending": 0, "checkedAt": "2026-01-01T00:00:00Z", "tooNew": version["tooNew"],
                "head": {
                    "id": "s", "parent": null, "deviceId": "b", "deviceName": "PC-B", "createdAt": "2026-01-01T00:00:00Z", "trigger": "autoExit",
                    "contentHash": "h", "totalSize": 1, "fileCount": 1, "platform": version["platform"],
                },
            }))
            .unwrap();
            for any in [Comes::AtLaunch, Comes::InBackground, Comes::Paused, Comes::BySteam, Comes::ByHand] {
                let any_does = serde_json::to_value(any).unwrap();
                let this = version["then"].get(any_does.as_str().unwrap()).unwrap_or(&any_does);
                assert_eq!(&serde_json::to_value(any.of(&steams, &report)).unwrap(), this, "{version}, {any:?}");
                assert_eq!(notices::waits_for_you(&steams, &report, || any).is_some(), this == "byHand", "{version}, {any:?}");
                assert_eq!(notices::newer_elsewhere(&report, any).is_none(), any == Comes::Paused, "{version}, {any:?}");
            }
            for status in [Status::Synced, Status::LocalChanged, Status::Conflict] {
                report.status = status;
                assert!(notices::waits_for_you(&steams, &report, || Comes::ByHand).is_none(), "{status:?}");
            }
        }
        // Nothing found: as any would.
        let nothing: StatusReport = serde_json::from_value(json!({
            "status": "notUploaded", "message": null, "localFiles": 1, "localSize": 1, "localHash": null, "head": null, "snapshotCount": 0,
            "lastSyncedId": null, "lastSyncAt": null, "pending": 0, "checkedAt": "2026-01-01T00:00:00Z",
        }))
        .unwrap();
        assert_eq!(Comes::BySteam.of(&steams, &nothing), Comes::BySteam);
    }
}
