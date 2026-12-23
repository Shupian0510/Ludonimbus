//! 「全部同步」: many games, one after the other, each uploading what changed
//! here and writing nothing into its saves ([`super::upload`]). Which games,
//! in which order, which of them are left as they are, what came of each one,
//! and that a program runs one at a time are decided here, once for every
//! program that offers it. Those only say which games are being played or
//! synced by them, and hear of each game as it is done ([`Host`]); where it
//! runs and who is told what is theirs.
//!
//! **Which games** ([`plan`]): the library, or the keys a window chose
//! ([`Scope`]), in that order and each once. Left out from the start are
//! Ludonimbus's own entry, a key that is no game of this device's library (a
//! card of saves that are only in the cloud) and a game set to 「不备份」.
//! The plan keeps only the keys and the cloud it is for: each game is taken as
//! the settings say when it is its turn, and asked about again right before
//! everything that is written for it ([`Withheld`]).
//!
//! **Each game** ([`Batch::run`]): left as it is while it is being played or
//! synced by this program. A sync of it in another program is waited for
//! ([`lock_game`]); after that the game is taken as the settings say then
//! (where its saves are, whether this device keeps a line of its own), and
//! asked once more whether it is being played, because the launch wrapper
//! starts the game right after its own sync. Should the user change anything
//! it goes by before its saves are packed ([`Withheld::Changed`]), it goes
//! again from there as the settings are then, twice at most ([`AGAIN`]).
//! Pausing, another cloud and settings that can't be read end it
//! ([`Left::ends_it`]); anything else that goes wrong ends only that game.
//!
//! **What came of it** ([`Done`]): uploaded, nothing to upload, waiting in
//! the queue, the user's to choose, left as it was, or failed. Waiting,
//! skipped and failed are never counted as uploaded; and once a version went
//! up, it stays so, whatever looking at the game again afterwards finds. A
//! game can come to one of the others after part of it went up (its backup
//! was turned off before the rest of its queue, the cloud went away, a
//! request failed, or the sync on a line another device set for it didn't
//! go): what went up is said as well ([`Item::uploaded`]). It is noted where
//! a version goes up, never guessed from what waits here afterwards.
//!
//! **One at a time.** A program runs one 「全部同步」 at a time ([`start`]); asked
//! again meanwhile, it refuses. Two programs (the app in the tray and
//! `ludonimbus-agent`) may each run one: the lock of each game keeps them
//! from syncing a game at the same time, and the second finds nothing left to
//! upload.

use super::lock::lock_game;
use super::publish::noting;
use super::withheld::{during, once_more, still, turn, Withheld, AGAIN};
use super::{check, log, note_check, upload, Ctx, Gate, Outcome, StatusReport};
use crate::config::{AppConfig, GameEntry};
use crate::{cloud, games, pause, state};
use std::any::Any;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};

/// Which games a 「全部同步」 is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    /// Every game of the library on this device, in its order.
    Library,
    /// The games of one source as a window lists them (Steam, an emulator):
    /// its `name`, and the keys the window counts in it. They are taken as
    /// candidates, each one looked at as any other.
    Source { name: String, keys: Vec<String> },
    /// The games the user chose, by key.
    Picked(Vec<String>),
}

/// Why a game was left as it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Left {
    /// It isn't a game of this device's library (a card of saves that are
    /// only in the cloud), or not any more.
    NotHere,
    /// Ludonimbus's own entry.
    Itself,
    /// Set to 「不备份」 ([`GameEntry::not_backed_up`]).
    NotBackedUp,
    /// It is being played.
    Running,
    /// This program syncs it already.
    Busy,
    /// Syncing was paused on this device.
    Paused,
    /// Another cloud is connected than the one it was started for, or none.
    OtherCloud,
    /// The settings can't be read (why): nobody knows what may be uploaded.
    Unreadable(String),
    /// Settings its sync goes by (where its saves are, the line it is on)
    /// kept changing while it was being synced ([`Withheld::Changed`]).
    Changed,
}

impl Left {
    /// It holds back the games after this one as well.
    pub fn ends_it(&self) -> bool {
        matches!(self, Left::Paused | Left::OtherCloud | Left::Unreadable(_))
    }
}

impl From<Withheld> for Left {
    fn from(w: Withheld) -> Left {
        match w {
            Withheld::NotBackedUp => Left::NotBackedUp,
            Withheld::Gone => Left::NotHere,
            Withheld::OtherCloud => Left::OtherCloud,
            Withheld::Unreadable(why) => Left::Unreadable(why),
            Withheld::Changed => Left::Changed,
        }
    }
}

impl std::fmt::Display for Left {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&match self {
            Left::NotHere => crate::tr!("这台设备的游戏库里没有这个游戏", "This game isn't in the library on this device"),
            Left::Itself => crate::tr!("这是 Ludonimbus 自己", "This is Ludonimbus itself"),
            Left::NotBackedUp => Withheld::NotBackedUp.to_string(),
            Left::Running => crate::tr!("游戏正在运行", "The game is running"),
            Left::Busy => crate::tr!("这个游戏正在同步", "This game is being synced"),
            Left::Paused => pause::Paused.to_string(),
            Left::OtherCloud => Withheld::OtherCloud.to_string(),
            Left::Unreadable(why) => Withheld::Unreadable(why.clone()).to_string(),
            Left::Changed => crate::tr!(
                "同步时它的设置一再改动，这次没有传完，请再同步一次",
                "Its settings kept changing while it synced, so not all of it was uploaded; sync it again"
            ),
        })
    }
}

/// What came of one game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Done {
    /// Version `id` went up: the saves here, or the last of the versions
    /// that waited in the queue on this device.
    Uploaded { id: String },
    /// Nothing to upload: the cloud has the saves here, or there are none.
    Unchanged,
    /// Version `id` waits in the queue on this device, because of `reason`
    /// (the cloud can't be reached): the next sync that reaches it uploads it.
    Queued { id: String, reason: String },
    /// The user chooses, game by game: the cloud has newer saves that don't
    /// come here by themselves, or both sides changed. Nothing was written
    /// into the saves here.
    Choose,
    /// It was left as it was; or what was left of it, once part of what
    /// waited went up ([`Item::uploaded`]).
    Skipped(Left),
    /// Something went wrong (what); nothing more was done with it.
    Failed(String),
}

/// One game of a 「全部同步」.
#[derive(Debug, Clone)]
pub struct Item {
    pub key: String,
    pub done: Done,
    /// The last version of it that went up: the one `done` says was
    /// uploaded, or, when it came to something else, the last one that went
    /// up before that (of the queue here, or on the line it left for the one
    /// another device set).
    pub uploaded: Option<String>,
    /// The game looked at again once it was done, as the app shows it
    /// ([`check`]), by the settings as they were then; `None` when it was
    /// left as it was, or they don't allow this for it any more by then. What
    /// it says doesn't change `done`: an upload that went through stays one
    /// when the cloud can't be reached right after it.
    pub check: Option<StatusReport>,
}

/// Why a 「全部同步」 ended before it came to all its games, and how many of
/// them it didn't come to: the one it ended at and the ones after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stopped {
    pub why: Left,
    pub left: usize,
}

/// What came of a 「全部同步」.
#[derive(Debug, Clone, Default)]
pub struct Report {
    /// Each game it came to, in order. Not the ones the plan left out.
    pub games: Vec<Item>,
    /// Ended before it came to all of them.
    pub stopped: Option<Stopped>,
}

impl Report {
    /// What came of the game `key`, if it got to it.
    pub fn of(&self, key: &str) -> Option<&Done> {
        self.games.iter().find(|i| i.key == key).map(|i| &i.done)
    }
}

/// The games a 「全部同步」 goes through and the cloud it is for: nothing else
/// of them, each game is looked at when it is its turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// The cloud it is for ([`cloud::fingerprint`]).
    cloud: String,
    /// Its scope, for the log.
    about: String,
    go: Vec<String>,
    left: Vec<(String, Left)>,
}

impl Plan {
    /// The cloud it is for ([`cloud::fingerprint`]).
    pub fn cloud(&self) -> &str {
        &self.cloud
    }

    /// The games it goes through, in order.
    pub fn games(&self) -> &[String] {
        &self.go
    }

    /// The games left out from the start, and why. Not Ludonimbus's own
    /// entry when it goes through the library: that one is never shown.
    pub fn left_out(&self) -> &[(String, Left)] {
        &self.left
    }

    /// How many games it goes through: what the panel is told when it starts.
    /// Not how many go up.
    pub fn len(&self) -> usize {
        self.go.len()
    }

    pub fn is_empty(&self) -> bool {
        self.go.is_empty()
    }
}

/// What a 「全部同步」 of `scope` goes through, by the settings `cfg`.
pub fn plan(cfg: &AppConfig, scope: &Scope) -> Plan {
    let (about, keys): (String, Vec<&String>) = match scope {
        Scope::Library => ("the library".into(), cfg.games.iter().filter(|g| !games::is_ludonimbus(g)).map(|g| &g.key).collect()),
        Scope::Source { name, keys } => (format!("source {name}"), keys.iter().collect()),
        Scope::Picked(keys) => ("the games picked".into(), keys.iter().collect()),
    };
    let mut seen = HashSet::new();
    let (mut go, mut left) = (Vec::new(), Vec::new());
    for key in keys {
        if !seen.insert(key.as_str()) {
            continue;
        }
        match cfg.game(key) {
            None => left.push((key.clone(), Left::NotHere)),
            Some(g) if games::is_ludonimbus(g) => left.push((key.clone(), Left::Itself)),
            Some(g) if g.not_backed_up() => left.push((key.clone(), Left::NotBackedUp)),
            Some(_) => go.push(key.clone()),
        }
    }
    Plan { cloud: cloud::fingerprint(&cfg.cloud), about, go, left }
}

/// Held while a game is marked as being synced by the program; dropping it
/// ends that.
pub type Guard = Box<dyn Any + Send>;

/// What the program a 「全部同步」 runs in says about its games, and what it
/// hears of them.
pub trait Host {
    /// Whether the game is being played.
    fn running(&self, game: &GameEntry) -> bool;

    /// Mark the game as being synced by this program until the guard is
    /// dropped; `None` when it already is.
    fn begin(&self, key: &str) -> Option<Guard>;

    /// The game was synced, and `result` is how; it is still marked as being
    /// synced. Not said of a game that was left as it was, nor of one whose
    /// rest was left once part of it went up ([`Item::uploaded`]); but for one
    /// whose settings kept changing ([`Left::Changed`]), which is an error
    /// here: the user wanted it uploaded, and only learns this way that not all
    /// of it was.
    fn finished(&self, _game: &GameEntry, _result: &anyhow::Result<Outcome>) {}
}

/// 「全部同步」 runs in this program.
static GOING: AtomicBool = AtomicBool::new(false);

/// The one 「全部同步」 of this program ([`start`]): there is no other until
/// it is dropped.
#[must_use]
pub struct Batch(());

impl Drop for Batch {
    fn drop(&mut self) {
        GOING.store(false, Ordering::SeqCst);
    }
}

/// Start a 「全部同步」 in this program; `None` while one runs.
pub fn start() -> Option<Batch> {
    // Never made when refused: dropping it would let go of the one that runs.
    if GOING.swap(true, Ordering::SeqCst) {
        return None;
    }
    Some(Batch(()))
}

/// Whether a 「全部同步」 runs in this program.
pub fn running() -> bool {
    GOING.load(Ordering::SeqCst)
}

impl Batch {
    /// Go through `plan`, game by game, with `ctx` opened for the cloud it is
    /// for; each game is synced with the settings as they are when it is its
    /// turn. Returns when it is over.
    pub fn run(&self, mut ctx: Ctx, plan: &Plan, host: &dyn Host) -> Report {
        let mut report = Report::default();
        if cloud::fingerprint(&ctx.cfg.cloud) != plan.cloud {
            report.stopped = Some(Stopped { why: Left::OtherCloud, left: plan.go.len() });
        }
        for (n, key) in plan.go.iter().enumerate() {
            if report.stopped.is_some() {
                break;
            }
            // A game that would end it once part of it went up is in the
            // report; the next game finds the same and ends it there.
            match one(&mut ctx, key, host) {
                Ok(item) => report.games.push(item),
                Err(why) => report.stopped = Some(Stopped { why, left: plan.go.len() - n }),
            }
        }
        log(summary(plan, &report));
        report
    }
}

/// One game of a 「全部同步」: what came of it, or why it ends there (`Err`).
fn one(ctx: &mut Ctx, key: &str, host: &dyn Host) -> Result<Item, Left> {
    // Left as it was, or the rest of it once part of it went up (`uploaded`).
    // Only a game that nothing went up of is where it ends.
    let left = |why: Left, uploaded: Option<String>| {
        log(format!("{key}: sync all left it as it was: {why}{}", uploaded.as_ref().map(|id| format!(", after {id} went up")).unwrap_or_default()));
        match (why.ends_it(), uploaded) {
            (true, None) => Err(why),
            (_, uploaded) => Ok(Item { key: key.to_string(), done: Done::Skipped(why), uploaded, check: None }),
        }
    };
    if pause::is_paused() {
        return left(Left::Paused, None);
    }
    let game = match turn(ctx, key) {
        Ok(g) => g,
        Err(w) => return left(w.into(), None),
    };
    if host.running(&game) {
        return left(Left::Running, None);
    }
    let Some(guard) = host.begin(key) else { return left(Left::Busy, None) };
    let lock = lock_game(key, &Gate::default());
    let mut game = game;
    // What went up is noted as it goes up, whatever comes of the rest.
    let mut sent = Vec::new();
    let (result, waits) = match lock {
        Ok(_lock) => {
            let mut again = 0;
            loop {
                // What it waited for may have come with other settings: the
                // game and the device go by the ones of now (where its saves
                // are, a line of its own). The upload asks about the rest again
                // before each step, and stops where these changed meanwhile:
                // then it is taken again here.
                game = match turn(ctx, key) {
                    Ok(g) => g,
                    Err(w) => return left(w.into(), sent.last().cloned()),
                };
                // The launch wrapper starts the game once its own sync is
                // over, which this may have waited for.
                if host.running(&game) {
                    return left(Left::Running, sent.last().cloned());
                }
                let (result, up) = noting(|| upload(ctx, &game));
                sent.extend(up);
                match &result {
                    Err(e) if once_more(key, e, again) => again += 1,
                    // What waits is read before the lock is let go, as another
                    // sync of the game may send it right after.
                    _ => break (result, waiting(key)),
                }
            }
        }
        Err(e) => (Err(e), Vec::new()),
    };
    let up = sent.last().cloned();
    if let Err(e) = &result {
        let why = match Withheld::of(e) {
            Some(w) => Some(w.clone().into()),
            None => pause::is_paused_error(e).then_some(Left::Paused),
        };
        if let Some(why) = why {
            if why == Left::Changed {
                host.finished(&game, &Err(anyhow::anyhow!(why.to_string())));
            }
            return left(why, up);
        }
    }
    let done = done_of(&result, up.clone(), &waits);
    let uploaded = match &done {
        Done::Uploaded { id } => Some(id.clone()),
        _ => up,
    };
    log(format!("{key}: sync all: {done:?}{}", uploaded.as_ref().map(|id| format!(", {id} went up")).unwrap_or_default()));
    let check = look_again(ctx, key);
    host.finished(&game, &result);
    drop(guard);
    Ok(Item { key: key.to_string(), done, uploaded, check })
}

/// How the game stands now, noted for whoever shows it next. By the settings
/// as they are by now, which may not be those it was synced with; `None` when
/// they don't allow this for it any more, or keep changing.
fn look_again(ctx: &mut Ctx, key: &str) -> Option<StatusReport> {
    (0..=AGAIN).find_map(|_| {
        let game = turn(ctx, key).ok()?;
        let found = during(ctx, &game, || {
            let found = check(ctx, &game);
            note_check(key, &found);
            // Noted, or it isn't about the settings there are now.
            still().map(|_| found)
        });
        found.ok()
    })
}

/// The versions of `key` that wait in the queue on this device, oldest
/// first, as the state counts them: also one whose file can't be read now.
fn waiting(key: &str) -> Vec<String> {
    state::game(key).pending
}

/// What an upload came to; `up`: the last version that went up meanwhile
/// ([`noting`]), and `waits`: what waits in the queue now.
fn done_of(result: &anyhow::Result<Outcome>, up: Option<String>, waits: &[String]) -> Done {
    match result {
        Ok(Outcome::Uploaded { id }) => Done::Uploaded { id: id.clone() },
        Ok(Outcome::Queued { id, reason }) => Done::Queued { id: id.clone(), reason: reason.clone() },
        // Nothing new here, but what waited went up. (An upload never takes
        // the cloud's saves.)
        Ok(Outcome::UpToDate | Outcome::NothingToSave | Outcome::Pulled { .. }) => match up {
            Some(id) => Done::Uploaded { id },
            None => Done::Unchanged,
        },
        Ok(Outcome::Conflict { .. } | Outcome::Skipped { .. } | Outcome::Changed { .. }) => Done::Choose,
        // Not reached: what waits still does.
        Ok(Outcome::Offline { message }) => match waits.last() {
            Some(id) => Done::Queued { id: id.clone(), reason: message.clone() },
            None => Done::Failed(message.clone()),
        },
        Ok(Outcome::NoCloud) => Done::Failed(cloud::NotConfigured.to_string()),
        Err(e) => Done::Failed(format!("{e:#}")),
    }
}

/// One line for the log about a 「全部同步」 that is over.
fn summary(plan: &Plan, report: &Report) -> String {
    let count = |f: fn(&Done) -> bool| report.games.iter().filter(|i| f(&i.done)).count();
    let mut line = format!(
        "sync all of {} over {} game(s), {} left out from the start: {} uploaded, {} unchanged, {} queued, {} to choose, {} skipped, {} failed",
        plan.about,
        plan.go.len(),
        plan.left.len(),
        count(|d| matches!(d, Done::Uploaded { .. })),
        count(|d| matches!(d, Done::Unchanged)),
        count(|d| matches!(d, Done::Queued { .. })),
        count(|d| matches!(d, Done::Choose)),
        count(|d| matches!(d, Done::Skipped(_))),
        count(|d| matches!(d, Done::Failed(_))),
    );
    let partly = report.games.iter().filter(|i| i.uploaded.is_some() && !matches!(i.done, Done::Uploaded { .. })).count();
    if partly > 0 {
        line.push_str(&format!("; {partly} of the others uploaded part of what waited first"));
    }
    if let Some(s) = &report.stopped {
        line.push_str(&format!("; ended with {} game(s) left: {}", s.left, s.why));
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::StoreLink;

    fn game(key: &str) -> GameEntry {
        GameEntry { key: key.into(), name: key.into(), auto_sync: true, ..Default::default() }
    }

    /// Games "a" to "c", "off" set to 「不备份」 and an entry for Ludonimbus
    /// itself (added from a scan before such entries were left out).
    fn settings() -> AppConfig {
        let mut cfg = AppConfig::default();
        let off = GameEntry { store: Some(StoreLink::default()), auto_sync: false, ..game("off") };
        let own = GameEntry { exe: Some("/apps/Ludonimbus/ludonimbus.exe".into()), ..game("own") };
        cfg.games = vec![game("a"), off, own, game("b"), game("c")];
        cfg
    }

    fn picked(keys: &[&str]) -> Scope {
        Scope::Picked(keys.iter().map(|k| k.to_string()).collect())
    }

    #[test]
    fn the_library_in_its_order_without_what_is_left_out() {
        let p = plan(&settings(), &Scope::Library);
        assert_eq!((p.games(), p.len()), (&["a".to_string(), "b".into(), "c".into()][..], 3));
        assert_eq!(p.left_out(), [("off".to_string(), Left::NotBackedUp)]);
        assert_eq!(p.cloud(), cloud::fingerprint(&settings().cloud));
    }

    #[test]
    fn what_was_picked_in_its_order_each_once() {
        let p = plan(&settings(), &picked(&["c", "a", "c", "gone", "off", "a", "gone"]));
        assert_eq!(p.games(), ["c", "a"]);
        assert_eq!(p.left_out(), [("gone".to_string(), Left::NotHere), ("off".to_string(), Left::NotBackedUp)]);
        let source = Scope::Source { name: "Steam".into(), keys: vec!["b".into(), "off".into(), "b".into()] };
        assert_eq!(plan(&settings(), &source).games(), ["b"]);
    }

    #[test]
    fn nothing_picked_is_nothing_to_do() {
        for scope in [picked(&[]), Scope::Source { name: "Epic".into(), keys: Vec::new() }, picked(&["gone", "off"])] {
            let p = plan(&settings(), &scope);
            assert!(p.is_empty(), "{scope:?}");
        }
        assert!(plan(&AppConfig::default(), &Scope::Library).is_empty());
    }

    #[test]
    fn ludonimbus_itself_is_never_synced_by_it() {
        let cfg = settings();
        assert!(games::is_ludonimbus(cfg.game("own").unwrap()));
        assert!(!plan(&cfg, &Scope::Library).left_out().iter().any(|(k, _)| k == "own"), "never shown, never counted");
        let p = plan(&cfg, &picked(&["own", "a"]));
        assert_eq!((p.games(), p.left_out()), (&["a".to_string()][..], &[("own".to_string(), Left::Itself)][..]));
    }

    #[test]
    fn what_ends_it() {
        let ends: Vec<Left> =
            [Left::NotHere, Left::Itself, Left::NotBackedUp, Left::Running, Left::Busy, Left::Paused, Left::OtherCloud, Left::Unreadable("x".into())]
                .into_iter()
                .filter(Left::ends_it)
                .collect();
        assert_eq!(ends, [Left::Paused, Left::OtherCloud, Left::Unreadable("x".into())]);
        assert_eq!(Left::from(Withheld::Gone), Left::NotHere);
    }
}
