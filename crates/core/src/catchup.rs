//! Work the tray app normally does in the background, done by the launch
//! wrapper (or the handheld window) when the tray app isn't running: in the
//! Xbox full screen experience and in Deck Game Mode there is no tray
//! (docs/archive/plan-phase5.md §2.2).
//!
//! - A wrapper that was terminated before it finished (Steam's "Stop", a
//!   handheld put to sleep and the game killed) left its running marker: its
//!   session's playtime is recorded and the game's saves are synced.
//! - Screenshots of the game just played are uploaded.

use crate::config::AppConfig;
use crate::played::Sitting;
use crate::playtime::{self, Via};
use crate::snapshot::Trigger;
use crate::sync::{self, Ctx, Resolution};
use crate::{paths, process, util};
use anyhow::Result;
use chrono::{DateTime, Utc};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The local API that runs (`agent.json`): the tray app's, or the headless
/// agent's (Deck Game Mode), which does this work too.
fn local_api() -> Option<crate::localapi::AgentInfo> {
    crate::localapi::live_owner()?;
    crate::localapi::read_agent_file()
}

/// Whether the launch wrapper with this process id still runs. Inside the
/// Flatpak sandbox the wrappers (Steam starts them outside it) can't be
/// seen: a marker counts as a wrapper running there, and the agent outside
/// finishes what a terminated one left.
fn wrapper_alive(pid: u32) -> bool {
    pid != 0 && (paths::in_flatpak() || process::pid_alive(pid))
}

/// Whether the tray app (its local API) is running.
pub fn app_running() -> bool {
    local_api().is_some()
}

/// Whether the desktop app runs, not just the headless agent: only the app
/// finishes a sync after playing that a wrapper hands over (docs/archive/plan-v2.md,
/// section 5.5).
pub fn desktop_app_running() -> bool {
    local_api().is_some_and(|i| !i.headless)
}

/// The marker of a game's launch wrapper.
pub fn marker_file(key: &str) -> PathBuf {
    paths::running_dir().join(format!("{key}.json"))
}

/// A wrapper writes its marker anew this often while its game runs: one that
/// is terminated together with everything else (the battery is empty, the
/// session ends) was last there then.
pub const MARKER_EVERY: Duration = Duration::from_secs(60);

/// Write the marker of this process, the wrapper of a game: what it is doing,
/// and `sitting`, the game being played, once it is.
///
/// The marker is replaced in one step: written in place, it is empty for a
/// moment, and a reader that catches that moment would take this wrapper for
/// one that was terminated and sync the game while it runs.
pub fn write_marker(path: &Path, phase: &str, sitting: Option<&Sitting>) -> Result<()> {
    let mut v = serde_json::json!({ "pid": std::process::id(), "phase": phase });
    if let Some(s) = sitting {
        v["startedAt"] = serde_json::json!(s.since);
        v["asleepSecs"] = serde_json::json!(s.asleep.num_seconds());
        v["aliveAt"] = serde_json::json!(Utc::now());
    }
    util::atomic_write(path, v.to_string().as_bytes())
}

/// What the launch wrapper of a game is doing: "preLaunch", "playing" or
/// "uploading"; `None` when none is running. A marker being replaced right
/// now counts as "playing": a wrapper is there.
pub fn runner_phase(key: &str) -> Option<String> {
    match read_marker(&marker_file(key)) {
        Marker::None => None,
        Marker::Unknown => Some("playing".to_string()),
        Marker::Read { pid, phase, .. } => wrapper_alive(pid).then(|| phase.unwrap_or_else(|| "playing".to_string())),
    }
}

/// The game a wrapper runs, since when.
pub fn runner_sitting(key: &str) -> Option<Sitting> {
    match read_marker(&marker_file(key)) {
        Marker::Read { pid, sitting, .. } if wrapper_alive(pid) => sitting,
        _ => None,
    }
}

/// The session of the game that began at `since`, when a wrapper runs it and
/// said so only a moment ago ([`MARKER_EVERY`]). A process with its number
/// isn't enough here: the number may be another program's by now, and inside
/// Flatpak it says nothing.
pub(crate) fn wrapper_watches(key: &str, since: DateTime<Utc>) -> Option<Sitting> {
    watches_at(&marker_file(key), since)
}

fn watches_at(marker: &Path, since: DateTime<Utc>) -> Option<Sitting> {
    let lately = |t: DateTime<Utc>| Utc::now() - t < chrono::Duration::from_std(MARKER_EVERY * 3).unwrap_or_default();
    match read_marker(marker) {
        Marker::Read { pid, sitting, alive: Some(alive), .. } => sitting.filter(|s| s.since == since && lately(alive) && wrapper_alive(pid)),
        _ => None,
    }
}

/// Process names that mean "this game is running": its `waitFor` and its
/// program (not the Xbox app's launch helper, which every Xbox game shares).
pub fn watch_names(g: &crate::config::GameEntry) -> Vec<String> {
    // An old entry pointing at Ludonimbus itself (hidden from the library):
    // its process is the app, which must never count as the game running.
    if crate::games::is_ludonimbus(g) {
        return Vec::new();
    }
    let mut names: Vec<String> = crate::spec::effective(g).wait_for.iter().map(|s| s.to_lowercase()).collect();
    if let Some(exe) = g.exe.as_deref().filter(|e| !crate::xbox::is_launch_helper(e)) {
        names.push(crate::util::file_name_lower(exe));
    }
    names
}

/// What a wrapper's marker (`running/<key>.json`) says.
enum Marker {
    /// There is none: no wrapper handles the game.
    None,
    /// It can't be read or understood even after a few tries, and it was
    /// written a moment ago: a wrapper is there, what it does isn't known.
    Unknown,
    /// What the wrapper wrote. `pid` 0: there was nothing to read in it,
    /// and it is too old to be in the middle of being written (its writer
    /// died while writing it).
    Read { pid: u32, sitting: Option<Sitting>, alive: Option<DateTime<Utc>>, phase: Option<String> },
}

/// Whether a launch wrapper handles a game, as its marker tells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wrapper {
    /// There is no marker: none does.
    None,
    /// Its process runs, or its marker is being written right now.
    Running,
    /// Its marker is left behind but its process is gone: it was terminated
    /// before it finished (and before it uploaded). The game it ran, when it
    /// got that far, and until when ([`MARKER_EVERY`]).
    Gone { sitting: Option<Sitting>, until: DateTime<Utc> },
}

/// Whether a launch wrapper handles the game `key`. A marker that can't be
/// read is a wrapper that is there unless it hasn't changed for a minute
/// ([`read_marker`]).
pub fn wrapper(key: &str) -> Wrapper {
    wrapper_at(&marker_file(key))
}

fn wrapper_at(path: &Path) -> Wrapper {
    match read_marker(path) {
        Marker::None => Wrapper::None,
        Marker::Unknown => Wrapper::Running,
        Marker::Read { pid, .. } if wrapper_alive(pid) => Wrapper::Running,
        Marker::Read { sitting, alive, .. } => Wrapper::Gone { sitting, until: ended_at(alive, Utc::now()) },
    }
}

/// Until when a wrapper that is gone was there: now, when it was a moment
/// ago (Steam's "Stop" is noticed at once); else when it last said so. One
/// before 1.0.2 didn't say: until now.
fn ended_at(alive: Option<DateTime<Utc>>, now: DateTime<Utc>) -> DateTime<Utc> {
    alive.filter(|t| now - *t > chrono::Duration::from_std(MARKER_EVERY * 2).unwrap_or_default()).unwrap_or(now)
}

/// A marker that couldn't be read for this long is no longer being written.
const MARKER_WRITTEN_WITHIN: Duration = Duration::from_secs(60);

/// Read a wrapper's marker. The wrapper replaces it in one step, so it is
/// never half written; still, on Windows a reader can catch the moment it is
/// replaced, and older versions wrote it in place (an empty file for a
/// moment). So one that can't be read is read again, and then taken for a
/// wrapper that is there, never for one that is gone, unless it hasn't
/// changed for a minute.
fn read_marker(path: &Path) -> Marker {
    for attempt in 0..3 {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(50));
        }
        match std::fs::read_to_string(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Marker::None,
            Ok(text) => {
                if let Ok(v @ serde_json::Value::Object(_)) = serde_json::from_str::<serde_json::Value>(&text) {
                    let at = |name: &str| serde_json::from_value::<DateTime<Utc>>(v[name].clone()).ok();
                    let asleep = chrono::Duration::try_seconds(v["asleepSecs"].as_i64().unwrap_or(0)).unwrap_or_default();
                    return Marker::Read {
                        pid: v["pid"].as_u64().unwrap_or(0) as u32,
                        sitting: at("startedAt").map(|since| Sitting { since, asleep }),
                        alive: at("aliveAt"),
                        phase: v["phase"].as_str().map(str::to_string),
                    };
                }
            }
            Err(_) => {}
        }
    }
    let age = std::fs::metadata(path).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
    match age {
        Some(age) if age > MARKER_WRITTEN_WITHIN => Marker::Read { pid: 0, sitting: None, alive: None, phase: None },
        _ => Marker::Unknown,
    }
}

/// Finish the sessions of wrappers that were terminated (other than
/// `except`, the game being launched now). Each marker is claimed by
/// renaming it first, so two programs never handle the same one. Returns
/// the games handled.
///
/// The catch-up sync is one in the background ([`Trigger::Passive`]): it
/// uploads, and a newer version in the cloud stays there for the next
/// launch through Steam to take (docs/archive/plan-positioning.md, section 2). One
/// that doesn't get the saves into the cloud (the cloud can't be reached,
/// an error) leaves the game owing such a sync ([`sync::owe_passive`]): the
/// tray app, or the game's next sync, does it then.
pub fn stale_runners(cfg: &AppConfig, except: Option<&str>, log: &dyn Fn(String)) -> Vec<String> {
    let mut done = Vec::new();
    let Ok(rd) = std::fs::read_dir(paths::running_dir()) else { return done };
    for e in rd.flatten() {
        let path = e.path();
        if path.extension().and_then(|x| x.to_str()) != Some("json") {
            continue;
        }
        let Some(key) = path.file_stem().and_then(|s| s.to_str()).map(str::to_string) else { continue };
        if Some(key.as_str()) == except {
            continue;
        }
        // Being written counts as running: looked at again next time.
        let Wrapper::Gone { sitting, until } = wrapper_at(&path) else { continue };
        let claimed = path.with_extension("claimed");
        if std::fs::rename(&path, &claimed).is_err() {
            continue;
        }
        if let Some(g) = cfg.game(&key) {
            log(format!("{key}: its launch wrapper was terminated; finishing the session"));
            if let Some(s) = sitting {
                if let Err(e) = playtime::record_sitting(cfg, g, &s, until, Via::Steam) {
                    log(format!("{key}: playtime: {e:#}"));
                }
            }
            if g.auto_sync {
                let ctx = Ctx::from_config(cfg.clone());
                let settled = match sync::sync(&ctx, g, Resolution::Auto, Trigger::Passive) {
                    Ok(out) => {
                        log(format!("{key}: catch-up sync {out:?}"));
                        out.is_final()
                    }
                    Err(e) => {
                        log(format!("{key}: catch-up sync failed: {e:#}"));
                        false
                    }
                };
                // The marker is only the claim; what is still to do is noted
                // where the syncs after playing are tried again.
                if !settled {
                    if let Err(e) = sync::owe_passive(&key) {
                        log(format!("{key}: can't note the sync for later ({e:#})"));
                    }
                }
            }
            done.push(key);
        }
        let _ = std::fs::remove_file(&claimed);
    }
    done
}

/// Upload (and with "sync", download) the screenshots of one game.
pub fn screenshots(cfg: &AppConfig, key: &str, log: &dyn Fn(String)) {
    if cfg.screenshots == crate::config::ScreenshotMode::Off || crate::pause::is_paused() {
        return;
    }
    let Some(g) = cfg.game(key) else { return };
    match crate::cloud::open(cfg) {
        Ok(Some(cloud)) => {
            let result = crate::cloud::gamedata::Folders::of(&cloud, key).and_then(|at| crate::screenshots::sync_at(cloud.files(), cfg, &at, g, log));
            if let Err(e) = result {
                log(format!("{key}: screenshots: {e:#}"));
            }
        }
        Ok(None) => {}
        Err(e) => log(format!("{key}: screenshots: {e:#}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entry_for_ludonimbus_itself_never_counts_as_a_game_running() {
        let own = crate::config::GameEntry { exe: Some("C:/Program Files/Ludonimbus/ludonimbus-app.exe".into()), ..Default::default() };
        assert!(watch_names(&own).is_empty());
        let game = crate::config::GameEntry { exe: Some("D:/Games/Celeste/Celeste.exe".into()), ..Default::default() };
        assert_eq!(watch_names(&game), vec!["celeste.exe".to_string()]);
    }

    #[test]
    fn a_marker_that_cant_be_read_is_a_wrapper_still_there() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("celeste.json");
        assert!(matches!(read_marker(&path), Marker::None));
        std::fs::write(&path, r#"{"pid":1234,"phase":"uploading","startedAt":"2026-11-27T10:00:00Z"}"#).unwrap();
        match read_marker(&path) {
            Marker::Read { pid, sitting, alive, phase } => {
                assert_eq!(pid, 1234);
                assert!(sitting.is_some_and(|s| s.asleep.is_zero()) && alive.is_none());
                assert_eq!(phase.as_deref(), Some("uploading"));
            }
            _ => panic!("expected what the wrapper wrote"),
        }
        // Empty or cut off, as it was for a moment when it was written in
        // place: not "gone", whatever its pid would have been.
        for text in ["", r#"{"pid":12"#, "[]"] {
            std::fs::write(&path, text).unwrap();
            assert!(matches!(read_marker(&path), Marker::Unknown), "{text:?}");
        }
        // Still like that a minute later: its writer died while writing it.
        std::fs::write(&path, "").unwrap();
        let old = std::time::SystemTime::now() - Duration::from_secs(120);
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(old).unwrap();
        assert!(matches!(read_marker(&path), Marker::Read { pid: 0, .. }));
    }

    #[test]
    fn a_wrapper_is_running_while_its_marker_is_written_and_gone_once_its_process_is() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("celeste.json");
        assert_eq!(wrapper_at(&path), Wrapper::None);
        // Its process runs (this one stands in for it).
        std::fs::write(&path, format!(r#"{{"pid":{},"phase":"playing"}}"#, std::process::id())).unwrap();
        assert_eq!(wrapper_at(&path), Wrapper::Running);
        // Caught while it is written: still there, never terminated.
        std::fs::write(&path, r#"{"pid":12"#).unwrap();
        assert_eq!(wrapper_at(&path), Wrapper::Running);
        // Its process is gone: terminated, with when the game started, and
        // when it was last there.
        let started = "2026-11-27T10:00:00Z".parse::<DateTime<Utc>>().unwrap();
        std::fs::write(&path, r#"{"pid":4000000000,"phase":"playing","startedAt":"2026-11-27T10:00:00Z","asleepSecs":600,"aliveAt":"2026-11-27T11:00:00Z"}"#)
            .unwrap();
        let Wrapper::Gone { sitting: Some(s), until } = wrapper_at(&path) else { panic!("its process is gone") };
        assert_eq!((s.since, s.played(until).num_minutes()), (started, 50));
        // One before 1.0.2 says when it started only.
        std::fs::write(&path, r#"{"pid":4000000000,"phase":"playing","startedAt":"2026-11-27T10:00:00Z"}"#).unwrap();
        let Wrapper::Gone { sitting, until } = wrapper_at(&path) else { panic!("its process is gone") };
        assert_eq!(sitting, Some(Sitting::new(started)));
        assert!((Utc::now() - until).num_seconds() < 60);
        // Gone a moment ago: until now.
        let now = Utc::now();
        assert_eq!(ended_at(Some(now - chrono::Duration::seconds(50)), now), now);
        let earlier = now - chrono::Duration::hours(3);
        assert_eq!(ended_at(Some(earlier), now), earlier);
        // Unreadable for over a minute: its writer died while writing it.
        std::fs::write(&path, "").unwrap();
        let old = std::time::SystemTime::now() - Duration::from_secs(120);
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(old).unwrap();
        assert!(matches!(wrapper_at(&path), Wrapper::Gone { sitting: None, .. }));
    }

    #[test]
    fn only_a_wrapper_that_spoke_lately_watches_its_own_session() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("celeste.json");
        let since = Utc::now() - chrono::Duration::hours(2);
        assert!(watches_at(&path, since).is_none());
        let slept = Sitting { since, asleep: chrono::Duration::minutes(90) };
        write_marker(&path, "playing", Some(&slept)).unwrap();
        assert_eq!(watches_at(&path, since), Some(slept));
        assert!(watches_at(&path, since - chrono::Duration::hours(3)).is_none());
        // Terminated: no process has its number any more, or another program does.
        let marker = |pid: u32, quiet: i64| {
            let alive = Utc::now() - chrono::Duration::seconds(quiet);
            let text = serde_json::json!({ "pid": pid, "phase": "playing", "startedAt": since, "asleepSecs": 0, "aliveAt": alive });
            std::fs::write(&path, text.to_string()).unwrap();
            watches_at(&path, since).is_some()
        };
        assert!(!marker(4_000_000_000, 0));
        assert!(marker(std::process::id(), 90));
        assert!(!marker(std::process::id(), 600));
    }

    #[test]
    fn a_marker_as_the_wrapper_writes_it() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("celeste.json");
        write_marker(&path, "preLaunch", None).unwrap();
        assert!(matches!(read_marker(&path), Marker::Read { sitting: None, alive: None, .. }));
        let s = Sitting { since: Utc::now() - chrono::Duration::hours(2), asleep: chrono::Duration::minutes(90) };
        write_marker(&path, "playing", Some(&s)).unwrap();
        match read_marker(&path) {
            Marker::Read { pid, sitting: Some(read), alive: Some(alive), phase } => {
                assert_eq!((pid, read), (std::process::id(), s));
                assert!((Utc::now() - alive).num_seconds() < 60 && phase.as_deref() == Some("playing"));
            }
            _ => panic!("expected what was written"),
        }
    }
}
