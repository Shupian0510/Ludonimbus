//! When each version of a game was last played, and which of a game's
//! versions is the one being played (docs/ui-design.md §4, "游戏库"). The
//! versions of a game (Steam, Xbox, Epic, an emulator, one only the cloud
//! has…) are peers: the library's card shows the current one and the game's
//! page opens on it.
//!
//! The best signal there is, per version:
//! - play sessions Ludonimbus recorded ([`crate::playtime`]): this install's
//!   own, and those other installs of the same record recorded as played on
//!   this version's platform; with them what a platform or emulator counted
//!   itself ([`crate::playclock`]) for this version;
//! - Steam's own "last played", read only: `LastPlayed` in `localconfig.vdf`
//!   for a game Steam installed, `LastPlayTime` in `shortcuts.vdf` for a
//!   Steam shortcut;
//! - only when neither says anything, when the saves here last changed, as a
//!   stand-in (a sync or a restore also changes them, so it never outweighs
//!   real play).

use crate::playtime::DeviceLog;
use crate::{steam, vdf};
use chrono::{DateTime, Utc};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;
use ts_rs::TS;

/// Where a version's "last played" comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "PlayedBy")]
pub enum Signal {
    /// A play session Ludonimbus recorded.
    Session,
    /// Steam's own record of when it last started the game.
    Steam,
    /// When the saves here last changed (a stand-in).
    Saves,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct LastPlayed {
    pub at: DateTime<Utc>,
    pub by: Signal,
}

/// The newest end of a session of the version `key`, played as `platform`
/// ([`crate::sync::platform`]). This install's own log counts whole, the
/// counts its platform keeps itself included. Another install's (`others`:
/// the key of the install each log is from, and the log) counts for its
/// sessions recorded as `platform`; when it is an install of the same key,
/// also for its sessions from before sessions said where they were played
/// and for its platform's own counts.
pub fn last_session<'a>(
    key: &str,
    platform: &str,
    own: Option<&DeviceLog>,
    others: impl IntoIterator<Item = (&'a str, &'a DeviceLog)>,
) -> Option<DateTime<Utc>> {
    let mine = own.and_then(DeviceLog::last_played);
    let theirs = others
        .into_iter()
        .flat_map(|(install, log)| {
            let sessions = log.sessions.iter().filter(move |s| s.platform.as_deref().map_or(install == key, |p| p == platform)).map(|s| s.end);
            let clocks = log.clocks.iter().filter(move |_| install == key).filter_map(|c| c.last_played);
            sessions.chain(clocks)
        })
        .max();
    mine.max(theirs)
}

/// A version's last play from the signals there are: a session or Steam,
/// whichever is newer; the saves' stand-in only without either.
pub fn pick(session: Option<DateTime<Utc>>, steam: Option<DateTime<Utc>>, saves: Option<DateTime<Utc>>) -> Option<LastPlayed> {
    let session = session.map(|at| LastPlayed { at, by: Signal::Session });
    let steam = steam.map(|at| LastPlayed { at, by: Signal::Steam });
    let play = match (session, steam) {
        (Some(a), Some(b)) => Some(if b.at > a.at { b } else { a }),
        (a, b) => a.or(b),
    };
    play.or(saves.map(|at| LastPlayed { at, by: Signal::Saves }))
}

/// How far a version is from being played on this PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Presence {
    /// The game itself is here: it can be started.
    Playable,
    /// Only its saves are here.
    Saves,
    /// Only the cloud has it.
    Cloud,
}

/// One version of a game, as [`current`] weighs it.
#[derive(Debug, Clone, Copy)]
pub struct Candidate {
    pub presence: Presence,
    pub played: Option<DateTime<Utc>>,
}

/// Which of a game's versions is the current one: of those closest to being
/// played here (one this PC can start, else one with saves here, else one
/// only the cloud has), the one played last. Versions never played, and
/// ties, keep the order they are given in. `None` for no versions.
pub fn current(versions: &[Candidate]) -> Option<usize> {
    let best = versions.iter().map(|c| c.presence).min()?;
    let mut pick: Option<usize> = None;
    for (i, c) in versions.iter().enumerate().filter(|(_, c)| c.presence == best) {
        match pick {
            Some(p) if versions[p].played >= c.played => {}
            _ => pick = Some(i),
        }
    }
    pick
}

// ---------------------------------------------------------------------------
// Steam's own records (read only)

/// What was read from a file, kept until the file changes.
type Read = (Option<SystemTime>, u64, HashMap<u32, DateTime<Utc>>);

static READ: Mutex<Option<HashMap<PathBuf, Read>>> = Mutex::new(None);

/// The time `parse(path)` gives the app `appid`; the file is read again
/// only when its time or size changed (the library asks for every game each
/// time it is shown).
fn cached(path: &Path, appid: u32, parse: impl FnOnce(&Path) -> HashMap<u32, DateTime<Utc>>) -> Option<DateTime<Utc>> {
    let meta = std::fs::metadata(path).ok();
    let stamp = (meta.as_ref().and_then(|m| m.modified().ok()), meta.as_ref().map_or(0, |m| m.len()));
    let mut guard = READ.lock().unwrap_or_else(|e| e.into_inner());
    let map = guard.get_or_insert_with(HashMap::new);
    let fresh = map.get(path).is_some_and(|(time, len, _)| (*time, *len) == stamp);
    if !fresh {
        let apps = if meta.is_some() { parse(path) } else { HashMap::new() };
        map.insert(path.to_path_buf(), (stamp.0, stamp.1, apps));
    }
    map.get(path).and_then(|(_, _, apps)| apps.get(&appid).copied())
}

fn from_unix(secs: i64) -> Option<DateTime<Utc>> {
    (secs > 0).then(|| DateTime::from_timestamp(secs, 0)).flatten()
}

/// `apps > <appid> > LastPlayed` (Unix seconds) of a `localconfig.vdf`.
/// Shortcuts are keyed by their app id as a signed number there.
fn steam_apps_in(text: &str) -> HashMap<u32, DateTime<Utc>> {
    let Ok(doc) = vdf::parse_text(text) else { return HashMap::new() };
    let apps = ["UserLocalConfigStore", "Software", "Valve", "Steam", "apps"].iter().try_fold(&doc, |t, k| t.get(k));
    apps.map(|a| a.entries())
        .unwrap_or_default()
        .iter()
        .filter_map(|(id, app)| {
            let id = id.trim().parse::<i64>().ok()?;
            let at = app.get("LastPlayed")?.as_str()?.trim().parse::<i64>().ok().and_then(from_unix)?;
            Some((id as u32, at))
        })
        .collect()
}

/// When Steam last started the game `appid` of `account` on this PC
/// (`localconfig.vdf`).
pub fn steam_app(root: &Path, account: &str, appid: u32) -> Option<DateTime<Utc>> {
    cached(&steam::localconfig_path(root, account), appid, |p| std::fs::read_to_string(p).map(|t| steam_apps_in(&t)).unwrap_or_default())
}

/// When Steam last started the non-Steam shortcut `appid` of `account`
/// (`shortcuts.vdf`).
pub fn steam_shortcut(root: &Path, account: &str, appid: u32) -> Option<DateTime<Utc>> {
    cached(&steam::shortcuts_path(root, account), appid, |_| {
        steam::read_shortcuts(root, account)
            .map(|(_, list)| list.into_iter().filter_map(|s| Some((s.appid, from_unix(s.last_play_time.into())?))).collect())
            .unwrap_or_default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playtime::{Clock, Session, Via};
    use chrono::{Duration, TimeZone};

    fn t(day: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, day, 12, 0, 0).unwrap()
    }

    fn session(day: u32, platform: Option<&str>) -> Session {
        Session { start: t(day) - Duration::hours(1), end: t(day), secs: 3600, via: Via::Direct, platform: platform.map(str::to_string), line: None }
    }

    fn log(sessions: Vec<Session>) -> DeviceLog {
        DeviceLog { version: 1, device: "d".into(), device_name: "D".into(), steam_baseline: None, sessions, clocks: Vec::new(), updated_at: t(1) }
    }

    #[test]
    fn own_sessions_count_whole_others_only_for_the_same_platform() {
        let own = log(vec![session(3, Some("pc:xbox"))]);
        // The Steam version on this device writes into the Xbox version's folder (joined):
        // its sessions are the Steam version's, not the Xbox version's.
        let steam = log(vec![session(9, Some("pc:steam"))]);
        let laptop = log(vec![session(5, Some("pc:xbox")), session(8, Some("pc:steam"))]);
        let others = [("denshattack-2", &steam), ("denshattack", &laptop)];
        assert_eq!(last_session("denshattack", "pc:xbox", Some(&own), others), Some(t(5)));
        assert_eq!(last_session("denshattack-2", "pc:steam", None, others), Some(t(9)));
        assert_eq!(last_session("denshattack", "pc:xbox", None, []), None);
    }

    #[test]
    fn sessions_that_say_no_platform_count_for_the_same_install() {
        let old = log(vec![session(7, None)]);
        assert_eq!(last_session("celeste", "pc", None, [("celeste", &old)]), Some(t(7)));
        assert_eq!(last_session("celeste-steam", "pc:steam", None, [("celeste", &old)]), None);
    }

    #[test]
    fn what_a_platform_counted_itself_says_when_too() {
        let clock = |day| Clock { source: "steam".into(), account: "1".into(), title: "10".into(), secs: 60, at: t(1), last_played: Some(t(day)), only: None };
        let mut own = log(vec![session(2, Some("pc:steam"))]);
        own.clocks.push(clock(6));
        assert_eq!(last_session("k", "pc:steam", Some(&own), []), Some(t(6)));
        let mut other = log(vec![]);
        other.clocks.push(clock(8));
        assert_eq!(last_session("k", "pc:steam", None, [("k", &other)]), Some(t(8)));
        // Another version's count is that version's.
        assert_eq!(last_session("k", "pc:steam", None, [("k-xbox", &other)]), None);
    }

    #[test]
    fn play_outweighs_the_saves_stand_in() {
        assert_eq!(pick(Some(t(2)), Some(t(4)), Some(t(9))), Some(LastPlayed { at: t(4), by: Signal::Steam }));
        assert_eq!(pick(Some(t(6)), Some(t(4)), None), Some(LastPlayed { at: t(6), by: Signal::Session }));
        assert_eq!(pick(None, None, Some(t(9))), Some(LastPlayed { at: t(9), by: Signal::Saves }));
        assert_eq!(pick(None, None, None), None);
    }

    fn c(presence: Presence, played: Option<u32>) -> Candidate {
        Candidate { presence, played: played.map(t) }
    }

    #[test]
    fn the_version_played_last_is_current() {
        // Denshattack!: the Xbox version was added first, the Steam version is the one played now.
        assert_eq!(current(&[c(Presence::Playable, Some(3)), c(Presence::Playable, Some(9))]), Some(1));
        // Played the other way round: the Xbox one again.
        assert_eq!(current(&[c(Presence::Playable, Some(10)), c(Presence::Playable, Some(9))]), Some(0));
    }

    #[test]
    fn a_version_this_pc_can_start_comes_before_one_only_elsewhere() {
        // Played last on the laptop, only in the cloud here: the version here stays current.
        assert_eq!(current(&[c(Presence::Cloud, Some(9)), c(Presence::Playable, Some(2))]), Some(1));
        assert_eq!(current(&[c(Presence::Cloud, Some(9)), c(Presence::Saves, None)]), Some(1));
        assert_eq!(current(&[c(Presence::Cloud, Some(2)), c(Presence::Cloud, Some(9))]), Some(1));
    }

    #[test]
    fn never_played_or_tied_keeps_the_order_given() {
        assert_eq!(current(&[c(Presence::Playable, None), c(Presence::Playable, None)]), Some(0));
        assert_eq!(current(&[c(Presence::Playable, Some(4)), c(Presence::Playable, Some(4))]), Some(0));
        assert_eq!(current(&[c(Presence::Playable, None), c(Presence::Playable, Some(1))]), Some(1));
        assert_eq!(current(&[]), None);
    }

    #[test]
    fn steam_last_played_by_app_id() {
        let text = r#""UserLocalConfigStore"
{
	"Software"
	{
		"Valve"
		{
			"Steam"
			{
				"apps"
				{
					"2933080"
					{
						"LastPlayed"		"1764331200"
						"Playtime"		"95"
					}
					"-215420822"
					{
						"Playtime"		"60"
						"LastPlayed"		"1764000000"
					}
					"646570"
					{
						"LastPlayed"		"0"
					}
				}
			}
		}
	}
}"#;
        let apps = steam_apps_in(text);
        assert_eq!(apps.get(&2933080), DateTime::from_timestamp(1_764_331_200, 0).as_ref());
        // A shortcut's signed app id.
        assert_eq!(apps.get(&4079546474), DateTime::from_timestamp(1_764_000_000, 0).as_ref());
        // Never started.
        assert_eq!(apps.get(&646570), None);
        assert!(steam_apps_in("not vdf {").is_empty());
    }

    #[test]
    fn steam_files_are_read_again_only_when_they_change() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config").join("localconfig.vdf");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let write = |at: i64| {
            std::fs::write(
                &path,
                format!(
                    "\"UserLocalConfigStore\" {{ \"Software\" {{ \"Valve\" {{ \"Steam\" {{ \"apps\" {{ \"10\" {{ \"LastPlayed\" \"{at}\" }} }} }} }} }} }}"
                ),
            )
            .unwrap()
        };
        let read = || cached(&path, 10, |p| steam_apps_in(&std::fs::read_to_string(p).unwrap()));
        assert_eq!(read(), None);
        write(1_764_000_000);
        assert_eq!(read(), DateTime::from_timestamp(1_764_000_000, 0));
        // Unchanged: what was read stands (a parse that would fail isn't called).
        assert_eq!(cached(&path, 10, |_| unreachable!()), DateTime::from_timestamp(1_764_000_000, 0));
        // A longer value: the size changed, so it is read again.
        write(17_640_000_000);
        assert_eq!(read(), DateTime::from_timestamp(17_640_000_000, 0));
    }
}
