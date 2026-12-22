//! What the user is told inside Steam, by the Decky plugin: in a dialog, or in
//! a notification of Steam's own while a game is played (`say.tsx`). Only
//! where there is something for them to do: two saves to choose from, saves
//! that didn't get into the cloud after a game, newer progress on another
//! device while the game is open here, a game that couldn't be switched to
//! sync. What went well is silent.
//!
//! - The plugin takes them with its poll (`notice=`, the last one it showed;
//!   [`crate::localapi::plugin`]). They wait for it for a while.
//! - Each is told once, also when this program starts anew ([`note_told`]).
//! - What became of the games played here is followed by [`Watch`].

use crate::config::{AppConfig, GameEntry};
use crate::snapshot::SnapshotSummary;
use crate::standing::{Comes, Standing};
use crate::state::{self, State};
use crate::sync::{Status, StatusReport};
use crate::{catchup, logger, paths, sync, tr, util};
use chrono::{DateTime, Utc};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};

/// A notice nobody took within this isn't news any more.
const KEEP: Duration = Duration::from_secs(30 * 60);
/// Notices that wait at once.
const MOST: usize = 10;
/// A plugin that asked this recently is there to show the next one.
const PLUGIN_ALIVE: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// Two saves to choose from.
    Conflict,
    /// The saves of a game that was played aren't in the cloud.
    NotUploaded,
    /// Another device has newer progress, and the game is open here.
    Newer,
    /// Who keeps a Steam game's saves.
    Store,
    /// Anything else the app tells.
    Other,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    pub seq: u64,
    pub kind: Kind,
    /// The game it is about; empty for none.
    pub key: String,
    pub title: String,
    pub text: String,
    #[serde(skip)]
    at: Instant,
}

struct Queue {
    seq: u64,
    waiting: VecDeque<Notice>,
    asked: Option<Instant>,
}

static QUEUE: Mutex<Queue> = Mutex::new(Queue { seq: 0, waiting: VecDeque::new(), asked: None });

fn queue() -> MutexGuard<'static, Queue> {
    let mut q = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    if q.seq == 0 {
        // From the time it starts: a plugin still has the last run's number.
        q.seq = u64::try_from(Utc::now().timestamp_millis()).unwrap_or(0).max(1);
    }
    q
}

/// Tell the user about a game.
pub fn push(kind: Kind, g: &GameEntry, text: impl Into<String>) {
    push_as(kind, &g.key, &g.name, text);
}

/// [`push`] with a title of its own.
pub fn push_as(kind: Kind, key: &str, title: &str, text: impl Into<String>) {
    let mut q = queue();
    q.seq += 1;
    let seq = q.seq;
    q.waiting.push_back(Notice { seq, kind, key: key.to_string(), title: title.to_string(), text: text.into(), at: Instant::now() });
    while q.waiting.len() > MOST {
        q.waiting.pop_front();
    }
}

/// What a plugin that has shown the ones up to `shown` is to show now.
pub fn waiting(shown: u64) -> Vec<Notice> {
    let mut q = queue();
    q.asked = Some(Instant::now());
    q.waiting.retain(|n| n.seq > shown && n.at.elapsed() < KEEP);
    q.waiting.iter().cloned().collect()
}

/// A plugin that shows them is there.
pub fn plugin_here() -> bool {
    queue().asked.is_some_and(|t| t.elapsed() < PLUGIN_ALIVE)
}

// ---------------------------------------------------------------------------
// Told once

/// What was told, by what it is about: kept on this device so that a program
/// that starts anew doesn't tell it again.
static TOLD: Mutex<()> = Mutex::new(());

fn told_file() -> PathBuf {
    paths::data_dir().join("notified.json")
}

/// What was told last about each game (`key`, or `<what>:<key>`).
pub fn told() -> BTreeMap<String, String> {
    std::fs::read(told_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Note what is told now. Whether each wasn't before.
pub fn note_told(items: &[(String, String)]) -> Vec<bool> {
    let _guard = TOLD.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = told();
    let fresh: Vec<bool> = items.iter().map(|(k, id)| all.insert(k.clone(), id.clone()).as_ref() != Some(id)).collect();
    if fresh.iter().any(|f| *f) {
        if let Ok(bytes) = serde_json::to_vec(&all) {
            let _ = util::atomic_write(&told_file(), &bytes);
        }
    }
    fresh
}

/// Note that `id` is told about `what`; whether it wasn't before.
pub fn once(what: String, id: &str) -> bool {
    note_told(&[(what, id.to_string())])[0]
}

// ---------------------------------------------------------------------------
// What is said

/// How long ago, in a few words.
pub fn ago(at: DateTime<Utc>) -> String {
    let mins = (Utc::now() - at).num_minutes().max(0);
    match mins {
        0 => tr!("刚刚", "just now"),
        1..=59 => tr!("{} 分钟前", "{} min ago", mins),
        60..=1439 => tr!("{} 小时前", "{} h ago", mins / 60),
        _ => tr!("{} 天前", "{} days ago", mins / 1440),
    }
}

/// What to say about a game that is open here while another device moved on,
/// and the version it is about: what is in the game's memory is the old
/// progress, and what it saves goes another way. That it gets here is only
/// said where it does without the user (`comes`); taking it, or one of the
/// two, in Ludonimbus works for every game. Nothing once syncing was paused:
/// then neither does, and the background doesn't look any more.
pub fn newer_elsewhere(report: &StatusReport, comes: Comes) -> Option<(String, String)> {
    let head = report.head.as_ref().filter(|_| comes != Comes::Paused)?;
    let (device, when) = (&head.device_name, ago(head.created_at));
    let text = match report.status {
        Status::CloudNewer if comes == Comes::AtLaunch => tr!(
            "{device} 上有更新的进度（{when}）。先退出游戏，再从 Steam 启动，就会取回。",
            "{device} has newer progress ({when}). Quit the game and start it from Steam again to get it."
        ),
        Status::CloudNewer if comes == Comes::InBackground => tr!(
            "{device} 上有更新的进度（{when}）。先退出游戏，过几分钟会在后台取回，然后再启动。",
            "{device} has newer progress ({when}). Quit the game, give it a few minutes to come in the background, then start the game again."
        ),
        // What it saves here goes on top of a game that is only backed up:
        // that version is then one of the list, not one to get.
        Status::CloudNewer => tr!(
            "{device} 上有更新的进度（{when}）。先退出游戏，在 Ludonimbus 里选用那一份，再启动。",
            "{device} has newer progress ({when}). Quit the game, choose that version in Ludonimbus, then start the game again."
        ),
        Status::Conflict => tr!(
            "{device} 上也有新的进度（{when}），和这里的不一样。退出游戏后，在 Ludonimbus 里选用哪一份。",
            "{device} has new progress too ({when}), which differs from what is here. After you quit, choose which to use in Ludonimbus."
        ),
        _ => return None,
    };
    Some((head.id.clone(), text))
}

/// The newer version in the cloud to notify the user of while the game is
/// closed here: one that waits for them, as it doesn't get here by itself
/// (`comes`: how such do).
pub fn waits_for_you<'a>(g: &GameEntry, report: &'a StatusReport, comes: impl FnOnce() -> Comes) -> Option<&'a SnapshotSummary> {
    let newer = report.head.as_ref().filter(|_| report.status == Status::CloudNewer)?;
    (comes().of(g, report) == Comes::ByHand).then_some(newer)
}

/// Why a sync the user asked for isn't done while the game runs. What is new
/// here goes up by itself after that where the game's auto-sync is on and
/// syncing isn't paused; no more than that is promised.
pub fn still_running(g: &GameEntry) -> String {
    match g.auto_sync && !crate::pause::is_paused() {
        true => tr!("游戏正在运行，退出游戏后会自动上传", "The game is running; its saves are uploaded after you quit"),
        false => tr!("游戏正在运行，请先退出游戏", "The game is running. Quit it first"),
    }
}

/// What is said when the background finds Steam Cloud on again for a game
/// that Ludonimbus synced ([`crate::steamcloud::Polled::Demoted`]). Nothing of
/// one that wasn't synced: it isn't backed up either, as the user chose.
pub fn steam_cloud_again(g: &GameEntry) -> Option<String> {
    g.auto_sync.then(|| tr!("Steam 云存档又打开了，之后只备份它的存档。", "Steam Cloud is on again; from now on its saves are only backed up."))
}

/// What the launch wrapper says when the sync after playing finds that both
/// the saves here and the cloud's (`cloud`) are new. The next start asks which
/// to use only where it syncs first ([`Standing::syncs_first`]): said after
/// each session then. Elsewhere the user chooses in Ludonimbus, and hears of
/// it once per version in the cloud.
pub fn both_changed(cfg: &AppConfig, g: &GameEntry, cloud: &SnapshotSummary) -> Option<String> {
    let (device, name) = (&cloud.device_name, &g.name);
    if Standing::patient(cfg).syncs_first(g) {
        return Some(tr!(
            "{device} 也上传了「{name}」的新存档，和这里的不一样。\n\n两份存档都已保存到云端。下次启动时会让你选择使用哪一份，也可以在 Ludonimbus 里处理。",
            "{device} also uploaded new saves of \"{name}\", and they differ from the ones here.\n\nBoth are kept in the cloud. You'll be asked which one to use the next time you start the game, or you can sort it out in Ludonimbus."
        ));
    }
    once(format!("conflict:{}", g.key), &cloud.id).then(|| {
        tr!(
            "{device} 也上传了「{name}」的新存档，和这里的不一样。\n\n两份存档都已保存到云端。在 Ludonimbus 里选择使用哪一份。",
            "{device} also uploaded new saves of \"{name}\", and they differ from the ones here.\n\nBoth are kept in the cloud. Choose which one to use in Ludonimbus."
        )
    })
}

/// What the app in the tray says when a sync it did by itself found the same,
/// and nobody was there to be asked: a title and a text. Once per version in
/// the cloud, whoever tells it ([`both_changed`], [`Teller`]).
pub fn nothing_written(g: &GameEntry, cloud_id: &str) -> Option<(String, String)> {
    once(format!("conflict:{}", g.key), cloud_id).then(|| {
        (
            tr!("《{}》在两台设备上都改过", "{} changed on two devices", g.name),
            tr!("没有自动写入。在 Ludonimbus 里选用哪一份", "Nothing was written by itself. Choose which to use in Ludonimbus"),
        )
    })
}

// ---------------------------------------------------------------------------
// What became of the games played here

/// Saves that still aren't in the cloud this long after a game: it was tried
/// more than once.
const NOT_UPLOADED: Duration = Duration::from_secs(4 * 60);
/// The longest reason that is told.
const REASON: usize = 120;

/// What [`Watch`] goes by.
pub struct Facts<'a> {
    /// The games being played.
    pub up: &'a HashSet<String>,
    /// A launch wrapper handles the game: it tells what it finds itself.
    pub wrapper: &'a dyn Fn(&str) -> bool,
    /// Saves of it wait to be uploaded.
    pub waits: &'a dyn Fn(&str) -> bool,
    /// It is being synced.
    pub syncing: &'a dyn Fn(&str) -> bool,
    /// There may be a connection to the cloud ([`network`]): without any
    /// network nothing is to be done but wait.
    pub network: &'a dyn Fn() -> bool,
}

/// Follows what became of the games played here.
pub struct Watch {
    up: HashSet<String>,
    /// The conflict known of each game, by the cloud's version.
    conflicts: HashMap<String, String>,
    /// Games that were played, and since when they aren't any more.
    ended: HashMap<String, Instant>,
}

impl Watch {
    /// From now on: the conflicts there are were told already. What
    /// `waits` from earlier games is looked at as if they had just ended.
    pub fn new(state: &State, waits: impl IntoIterator<Item = String>, now: Instant) -> Watch {
        Watch { up: HashSet::new(), conflicts: conflicts(state), ended: waits.into_iter().map(|k| (k, now)).collect() }
    }

    /// A look at what is so now. What there is to tell, by game.
    pub fn look(&mut self, cfg: &AppConfig, state: &State, now: Instant, facts: &Facts) -> Vec<(Kind, String, String)> {
        let mut out = Vec::new();
        let before = std::mem::replace(&mut self.conflicts, conflicts(state));
        for (key, id) in &self.conflicts {
            if before.get(key) == Some(id) || (facts.wrapper)(key) || cfg.game(key).is_none() {
                continue;
            }
            let device = state.games.get(key).and_then(|g| g.conflict.as_ref()).map(|c| c.cloud_device.clone()).unwrap_or_default();
            let text = tr!(
                "{device} 和这里都有新的进度，两份都在。在 Ludonimbus 里选用哪一份。",
                "There is new progress on {device} and here; both are kept. Choose which to use in Ludonimbus."
            );
            out.push((Kind::Conflict, key.clone(), text));
        }
        for key in self.up.difference(facts.up) {
            self.ended.insert(key.clone(), now);
        }
        self.up = facts.up.clone();
        self.ended.retain(|key, at| {
            // Played again, or all of it is in the cloud, or it is up to the user.
            if facts.up.contains(key) || !(facts.waits)(key) || self.conflicts.contains_key(key) || cfg.game(key).is_none() {
                return false;
            }
            if now - *at < NOT_UPLOADED || (facts.syncing)(key) || (facts.wrapper)(key) || !(facts.network)() {
                return true;
            }
            let why = state.games.get(key).and_then(|g| g.last_error.clone()).unwrap_or_default();
            let text = match why.trim() {
                "" => tr!("存档还没有传上去，会自动再试。", "Its saves aren't uploaded yet; it will be tried again."),
                why => {
                    let why: String = why.chars().take(REASON).collect();
                    tr!("存档还没有传上去，会自动再试：{why}", "Its saves aren't uploaded yet; it will be tried again: {why}")
                }
            };
            out.push((Kind::NotUploaded, key.clone(), text));
            false
        });
        out
    }
}

/// [`Watch`], for a program's loop.
#[derive(Default)]
pub struct Teller {
    watch: Option<Watch>,
    up: HashSet<String>,
    /// The state as last read, and the file's time then.
    state: State,
    stamp: Option<SystemTime>,
}

impl Teller {
    /// The games' state, read again when it changed.
    fn read(&mut self) {
        let stamp = std::fs::metadata(paths::state_file()).and_then(|m| m.modified()).ok();
        if stamp.is_none() || stamp != self.stamp {
            self.stamp = stamp;
            self.state = state::load();
        }
    }

    /// What there is now is known; what is found from here on is news.
    pub fn begin(&mut self) {
        if self.watch.is_none() {
            self.read();
            let pending = self.state.games.iter().filter(|(_, g)| !g.pending.is_empty()).map(|(k, _)| k.clone());
            let waits: Vec<String> = pending.chain(sync::owed_keys()).collect();
            self.watch = Some(Watch::new(&self.state, waits, Instant::now()));
        }
    }

    /// The games of `up` that weren't open before.
    pub fn started(&mut self, up: &HashSet<String>) -> Vec<String> {
        let new = up.difference(&self.up).cloned().collect();
        self.up = up.clone();
        new
    }

    /// Tell what there is to tell; `up`: the games open here.
    pub fn look(&mut self, cfg: &AppConfig, up: &HashSet<String>) {
        self.begin();
        self.read();
        let state = &self.state;
        let facts = Facts {
            up,
            wrapper: &|key| catchup::wrapper(key) == catchup::Wrapper::Running,
            waits: &|key| sync::is_owed(key) || state.games.get(key).is_some_and(|g| !g.pending.is_empty()),
            syncing: &sync::sync_running,
            network: &network,
        };
        let Some(watch) = self.watch.as_mut() else { return };
        for (kind, key, text) in watch.look(cfg, state, Instant::now(), &facts) {
            let Some(g) = cfg.game(&key) else { continue };
            // Once, whoever tells it.
            let conflict = state.games.get(&key).and_then(|s| s.conflict.as_ref()).filter(|_| kind == Kind::Conflict);
            if conflict.is_some_and(|c| !once(format!("conflict:{key}"), &c.cloud_id)) {
                continue;
            }
            logger::log("notices", format!("{key}: {text}"));
            push(kind, g, text);
        }
    }
}

fn conflicts(state: &State) -> HashMap<String, String> {
    state.games.iter().filter_map(|(k, g)| Some((k.clone(), g.conflict.as_ref()?.cloud_id.clone()))).collect()
}

/// Whether any network is up, as far as that can be seen here.
pub fn network() -> bool {
    let Ok(rd) = std::fs::read_dir("/sys/class/net") else { return true };
    let up =
        |p: PathBuf| std::fs::read_to_string(p.join("operstate")).map_or(true, |s| !matches!(s.trim(), "down" | "dormant" | "lowerlayerdown" | "notpresent"));
    let mut any = false;
    for e in rd.flatten().filter(|e| e.file_name() != "lo") {
        any = true;
        if up(e.path()) {
            return true;
        }
    }
    // None are listed (a container): nothing can be said.
    !any
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{ConflictInfo, GameState};

    #[test]
    fn each_is_taken_once_shown() {
        let g = GameEntry { key: "tale".into(), name: "Tale".into(), ..Default::default() };
        let first = waiting(0).last().map_or(0, |n| n.seq);
        push(Kind::Conflict, &g, "one");
        push(Kind::Other, &g, "two");
        assert!(plugin_here());
        let now: Vec<Notice> = waiting(first).into_iter().filter(|n| n.key == "tale").collect();
        assert_eq!(now.iter().map(|n| n.text.as_str()).collect::<Vec<_>>(), vec!["one", "two"]);
        assert!(now[0].seq > 1_000_000_000_000 && now[1].seq > now[0].seq);
        assert_eq!(now[0].title, "Tale");
        // Not shown yet: again. Then only what came after.
        assert_eq!(waiting(first).iter().filter(|n| n.key == "tale").count(), 2);
        assert_eq!(waiting(now[0].seq).iter().map(|n| n.text.as_str()).collect::<Vec<_>>(), vec!["two"]);
        assert!(waiting(now[1].seq).is_empty());
        // Not more than a few wait.
        for n in 0..30 {
            push(Kind::Other, &g, format!("{n}"));
        }
        let left = waiting(now[1].seq);
        assert_eq!((left.len(), left.last().unwrap().text.as_str()), (MOST, "29"));
        waiting(left.last().unwrap().seq);
    }

    fn state(conflict: Option<&str>, error: Option<&str>) -> State {
        let conflict = conflict.map(|id| ConflictInfo {
            cloud_id: id.into(),
            cloud_device: "PC".into(),
            cloud_created_at: Utc::now(),
            local_hash: String::new(),
            detected_at: Utc::now(),
            candidates: Vec::new(),
            local_is_candidate: true,
        });
        let g = GameState { conflict, last_error: error.map(str::to_string), ..Default::default() };
        State { games: [("tale".to_string(), g)].into(), ..Default::default() }
    }

    fn cfg() -> AppConfig {
        AppConfig { games: vec![GameEntry { key: "tale".into(), name: "Tale".into(), ..Default::default() }], ..Default::default() }
    }

    #[test]
    fn a_conflict_is_told_when_it_is_found() {
        let up = HashSet::new();
        let wrapped = std::cell::Cell::new(false);
        let facts = Facts { up: &up, wrapper: &|_| wrapped.get(), waits: &|_| false, syncing: &|_| false, network: &|| true };
        let t = Instant::now();
        let kinds = |w: &mut Watch, s: &State| w.look(&cfg(), s, t, &facts).into_iter().map(|(k, _, _)| k).collect::<Vec<_>>();
        // There already: told before.
        let mut w = Watch::new(&state(Some("1"), None), Vec::new(), t);
        assert!(kinds(&mut w, &state(Some("1"), None)).is_empty());
        // Another one, once; and again after it was settled.
        assert_eq!(kinds(&mut w, &state(Some("2"), None)), vec![Kind::Conflict]);
        assert!(kinds(&mut w, &state(Some("2"), None)).is_empty());
        assert!(kinds(&mut w, &state(None, None)).is_empty());
        assert_eq!(kinds(&mut w, &state(Some("3"), None)), vec![Kind::Conflict]);
        // The launch wrapper asks, or says it, itself.
        wrapped.set(true);
        assert!(kinds(&mut w, &state(Some("4"), None)).is_empty());
        wrapped.set(false);
        assert!(kinds(&mut w, &state(Some("4"), None)).is_empty());
        // A game that isn't in the library any more.
        let mut gone = cfg();
        gone.games.clear();
        assert!(w.look(&gone, &state(Some("5"), None), t, &facts).is_empty());
        let (_, key, text) = Watch::new(&state(None, None), Vec::new(), t).look(&cfg(), &state(Some("1"), None), t, &facts).remove(0);
        assert!(key == "tale" && text.contains("PC"), "{text}");
    }

    #[test]
    fn saves_that_dont_get_into_the_cloud_after_a_game() {
        let t0 = Instant::now();
        let at = |secs: u64| t0 + Duration::from_secs(secs);
        let up: HashSet<String> = ["tale".to_string()].into();
        let none = HashSet::new();
        let waits = std::cell::Cell::new(true);
        let network = std::cell::Cell::new(true);
        let look = |w: &mut Watch, playing: &HashSet<String>, secs: u64| {
            let facts = Facts { up: playing, wrapper: &|_| false, waits: &|_| waits.get(), syncing: &|_| false, network: &|| network.get() };
            w.look(&cfg(), &state(None, Some("the server is away")), at(secs), &facts).into_iter().map(|(k, _, text)| (k, text)).collect::<Vec<_>>()
        };
        let mut w = Watch::new(&State::default(), Vec::new(), t0);
        assert!(look(&mut w, &up, 0).is_empty());
        assert!(look(&mut w, &none, 100).is_empty());
        assert!(look(&mut w, &none, 300).is_empty(), "it is tried again first");
        let told = look(&mut w, &none, 100 + 240);
        assert_eq!(told.len(), 1);
        assert!(told[0].0 == Kind::NotUploaded && told[0].1.contains("the server is away"), "{told:?}");
        assert!(look(&mut w, &none, 1000).is_empty(), "once");
        // The next session; it went up meanwhile.
        look(&mut w, &up, 2000);
        look(&mut w, &none, 2100);
        waits.set(false);
        assert!(look(&mut w, &none, 2400).is_empty());
        waits.set(true);
        assert!(look(&mut w, &none, 2500).is_empty());
        // No network at all: until there is one.
        look(&mut w, &up, 3000);
        network.set(false);
        assert!(look(&mut w, &none, 3100).is_empty() && look(&mut w, &none, 4000).is_empty());
        network.set(true);
        assert_eq!(look(&mut w, &none, 4100).len(), 1);
        // What waits from before this program started.
        let mut w = Watch::new(&State::default(), vec!["tale".to_string()], t0);
        assert!(look(&mut w, &none, 10).is_empty());
        assert_eq!(look(&mut w, &none, 250).len(), 1);
    }
}
