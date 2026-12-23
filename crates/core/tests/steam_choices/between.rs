//! What tells who syncs a game changes while something is done with the game.
//! The saves, the cloud, the settings and what is said of it have to end as if
//! the change had been made before, or after. Who looks twice and goes by both
//! answers ends somewhere in between.
//!
//! The change is made right before any file or lock that is looked at for it
//! ([`ludonimbus_core::moment`]), and before any request to the cloud: there is
//! no other moment at which it could matter.

use super::*;
use ludonimbus_core::moment;
use ludonimbus_core::steamcloud::Found;
use ludonimbus_core::sync::{Seen, Terms};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use std::time::SystemTime;

/// A device and its Steam, what is in the cloud, and what Steam says to a
/// plugin.
struct Kept {
    files: HashMap<PathBuf, (Vec<u8>, SystemTime)>,
    cloud: Vec<(String, Vec<u8>)>,
    hands: AppReport,
}

fn each_file(dir: &Path, f: &mut impl FnMut(&Path)) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        match path.is_dir() {
            true => each_file(&path, f),
            false => f(&path),
        }
    }
}

/// How a file is told to be the same: when it was written, and how long it is.
fn stamp(file: &Path) -> (SystemTime, u64) {
    let m = fs::metadata(file).unwrap();
    (m.modified().unwrap(), m.len())
}

type At = &'static Stand<'static>;

impl Stand<'_> {
    fn folders(&self) -> [&Path; 2] {
        [&self.d.home, self.d.steam.root.parent().unwrap()]
    }

    fn keep(&self) -> Kept {
        let mut files = HashMap::new();
        for dir in self.folders() {
            each_file(dir, &mut |file| drop(files.insert(file.to_path_buf(), (fs::read(file).unwrap(), stamp(file).0))));
        }
        let store = &self.d.store.inner;
        Kept { files, cloud: store.paths().into_iter().map(|p| (p.clone(), store.peek(&p).unwrap())).collect(), hands: self.hands.now() }
    }

    fn put_back(&self, kept: &Kept) {
        let mut same = BTreeSet::new();
        for dir in self.folders() {
            each_file(dir, &mut |file| match kept.files.get(file) {
                Some((content, at)) if stamp(file) == (*at, content.len() as u64) => drop(same.insert(file.to_path_buf())),
                _ => fs::remove_file(file).unwrap(),
            });
        }
        for (path, (content, at)) in kept.files.iter().filter(|(path, _)| !same.contains(*path)) {
            // One that couldn't be read is a folder.
            let _ = fs::remove_dir(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
            fs::File::options().write(true).open(path).unwrap().set_modified(*at).unwrap();
        }
        let store = &self.d.store.inner;
        for path in store.paths() {
            store.remove(&path).unwrap();
        }
        kept.cloud.iter().for_each(|(path, data)| store.put(path, data));
        *self.hands.now.lock().unwrap() = kept.hands.clone();
        // A plugin that was there still is.
        if self.plugin && self.report().is_file() {
            let mut seen: Value = serde_json::from_str(&fs::read_to_string(self.report()).unwrap()).unwrap();
            seen["plugins"]["fake"]["seenAt"] = json!(chrono::Utc::now());
            fs::write(self.report(), seen.to_string()).unwrap();
        }
        plugin::pretend_connected(ACCOUNT, self.plugin.then_some(Caps { cloud: true, ..Caps::default() }));
        self.d.activate();
    }
}

/// How things are in the end.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct End {
    told: String,
    save: String,
    /// The content of the versions in the cloud, the oldest first, and how
    /// many wait here.
    cloud: Vec<String>,
    waiting: usize,
    entry: String,
    steam_cloud: bool,
}

fn end(s: At, told: String) -> End {
    s.d.activate();
    let cfg = config::load().unwrap();
    let entry = match cfg.game(s.key()) {
        None => GONE.to_string(),
        Some(g) => {
            let l = g.store.as_ref().unwrap();
            format!("{:?} {} off {} {}, wrapper {}", l.mode, g.auto_sync, l.cloud_turned_off, l.cloud_turned_off_at.is_some(), l.wrapper)
        }
    };
    End {
        told,
        save: fs::read_to_string(s.save_file()).unwrap_or_default(),
        cloud: s.versions().iter().map(|v| v.content_hash[..6].to_string()).collect(),
        waiting: sync::pending_metas(s.key()).len(),
        entry,
        steam_cloud: s.hands.now().on(),
    }
}

/// The entry of a game that isn't in the library any more.
const GONE: &str = "gone";

// ------------------------------------------------------------- what is done

const NOT_THERE: &str = "failed: This game is no longer in the library";

fn kind(of: &impl serde::Serialize) -> String {
    let v = serde_json::to_value(of).unwrap();
    let mut said = v["kind"].as_str().unwrap_or_default().to_string();
    if let Some(why) = v["why"]["kind"].as_str() {
        said += &format!(" ({why})");
    }
    said
}

/// What is told of a game that isn't Ludonimbus's to sync: nothing is done.
fn not_ours(found: &Found) -> String {
    match found.stands {
        Recheck::Gone => NOT_THERE.into(),
        _ => format!("not ours, {:?}", found.news()),
    }
}

/// What a sync ends as, with what it says to whoever waits for it.
fn synced(s: At, resolution: Resolution, trigger: Trigger) -> String {
    let ctx = s.d.ctx();
    let Ok(game) = ctx.game(s.key()) else { return NOT_THERE.into() };
    let gate = sync::Gate::default();
    match sync::sync_with(&ctx, &game, resolution, trigger, &gate) {
        Ok(outcome) => format!("{}, {:?}", kind(&outcome), gate.found().filter(Found::on_again).and_then(|f| f.news())),
        Err(e) => NotOurs::of(&e).map_or_else(|| format!("failed: {e:#}"), not_ours),
    }
}

fn chosen(s: At, choice: fn(Option<Seen>) -> Resolution) -> String {
    let ctx = s.d.ctx();
    let Ok(game) = ctx.game(s.key()) else { return NOT_THERE.into() };
    let shows = sync::check(&ctx, &game);
    let (Some(head), Some(local)) = (shows.head, shows.local_hash) else { return "nothing to choose".into() };
    synced(s, choice(Some(Seen { cloud: head.id, local })), Trigger::SyncNow)
}

type Does = fn(At) -> String;

const DONE: [Done; 10] = [
    ("the background looks", |s| {
        let ctx = s.d.ctx();
        let Ok(game) = ctx.game(s.key()) else { return NOT_THERE.into() };
        // Neither says anything, nor does anything.
        if !steamcloud::polls(&game) {
            return "nothing".into();
        }
        match steamcloud::poll(&ctx, &game) {
            Ok(Polled::Demoted(_)) => "on again".into(),
            Ok(Polled::Nothing) => "nothing".into(),
            Ok(Polled::Offline) => "offline".into(),
            Ok(Polled::Synced(outcome)) => kind(&outcome),
            Err(e) => format!("failed: {e:#}"),
        }
    }),
    // The launcher looks first, and has it synced where that says so.
    ("it starts", |s| {
        let Ok(game) = s.d.ctx().game(s.key()) else { return NOT_THERE.into() };
        let found = steamcloud::recheck(&game);
        match found.syncs_first() {
            true => synced(s, Resolution::Auto, Trigger::PreLaunch),
            false => not_ours(&found),
        }
    }),
    ("uploaded while it is played", |s| {
        let ctx = s.d.ctx();
        let Ok(game) = ctx.game(s.key()) else { return NOT_THERE.into() };
        let terms = Terms { quiet: Duration::ZERO, largest: u64::MAX };
        match sync::checkpoint(&ctx, &game, terms, None) {
            Ok(done) => format!("{:?}", done.kept),
            Err(e) => format!("failed: {e:#}"),
        }
    }),
    ("it was played", |s| synced(s, Resolution::Auto, Trigger::AutoExit)),
    ("synced in the background", |s| synced(s, Resolution::Auto, Trigger::Passive)),
    ("sync now", |s| synced(s, Resolution::Auto, Trigger::SyncNow)),
    ("the cloud's are chosen", |s| chosen(s, Resolution::UseCloud)),
    ("these are chosen", |s| chosen(s, Resolution::UseLocal)),
    ("sync all", |s| {
        let ctx = s.d.ctx();
        let Ok(game) = ctx.game(s.key()) else { return NOT_THERE.into() };
        match sync::upload(&ctx, &game) {
            Ok(outcome) => kind(&outcome),
            Err(e) => format!("failed: {e:#}"),
        }
    }),
    ("its page is shown", |s| {
        let cfg = config::load().unwrap();
        let Some(game) = cfg.game(s.key()) else { return NOT_THERE.into() };
        format!("{:?}", steamcloud::status(&cfg, game).unwrap().shown)
    }),
];

// ---------------------------------------------------------- what is changed

/// What has to be free for a change: another program waits for it, or says
/// that it is busy.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Needs {
    Nothing,
    /// The settings.
    Settings,
    /// Those, and that the game isn't being synced.
    Game,
}

type Step = (Needs, fn(At));

fn set(s: At, f: impl FnOnce(&mut GameEntry)) {
    s.d.activate();
    let _ = config::update(|c| {
        if let Some(g) = c.game_mut(s.key()) {
            f(g);
        }
        Ok(())
    });
}

/// A file can't be read, or can be again.
fn readable(file: PathBuf, again: bool) {
    let aside = file.with_extension("held");
    if again && file.is_dir() {
        fs::remove_dir(&file).unwrap();
        fs::rename(&aside, &file).unwrap();
    } else if !again && file.is_file() {
        fs::rename(&file, &aside).unwrap();
        fs::create_dir(&file).unwrap();
    }
}

fn switches(s: At) -> PathBuf {
    steam::sharedconfig_path(&s.d.steam.root, ACCOUNT)
}

const CHANGES: [Change; 14] = [
    ("Steam Cloud on", &[(Needs::Nothing, |s| s.turn(true))]),
    ("Steam Cloud off", &[(Needs::Nothing, |s| s.turn(false))]),
    ("Steam Cloud on and off", &[(Needs::Nothing, |s| s.turn(true)), (Needs::Nothing, |s| s.turn(false))]),
    ("Steam Cloud off and on", &[(Needs::Nothing, |s| s.turn(false)), (Needs::Nothing, |s| s.turn(true))]),
    (
        "taken over",
        &[
            // Without a plugin the user turns Steam Cloud off themselves first.
            (Needs::Nothing, |s| {
                if !s.plugin {
                    s.turn(false);
                }
            }),
            (Needs::Game, |s| {
                let _ = match s.plugin {
                    true => steamcloud::take_over_through(&s.d.ctx(), s.key(), false, &*s.hands),
                    false => steamcloud::take_over(&s.d.ctx(), s.key(), false),
                };
                s.turned();
            }),
        ],
    ),
    (
        "given back",
        &[(Needs::Game, |s| {
            let _ = match s.plugin {
                true => steamcloud::hand_back_through(&s.d.ctx(), s.key(), &*s.hands),
                false => steamcloud::hand_back(&s.d.ctx(), s.key()),
            };
            s.turned();
        })],
    ),
    ("not synced any more", &[(Needs::Settings, |s| set(s, |g| g.auto_sync = false))]),
    ("synced again", &[(Needs::Settings, |s| set(s, |g| g.auto_sync = true))]),
    ("removed", &[(Needs::Game, |s| drop(games::remove_with(s.key(), &removal_hands(s.plugin.then_some(&s.hands)))))]),
    ("what plugins said can't be read", &[(Needs::Nothing, |s| readable(s.report(), false)), (Needs::Nothing, |s| readable(s.report(), true))]),
    ("the switches can't be read", &[(Needs::Nothing, |s| readable(switches(s), false)), (Needs::Nothing, |s| readable(switches(s), true))]),
    (
        "the settings can't be read",
        &[
            (Needs::Nothing, |s| readable(steam::localconfig_path(&s.d.steam.root, ACCOUNT), false)),
            (Needs::Nothing, |s| readable(steam::localconfig_path(&s.d.steam.root, ACCOUNT), true)),
        ],
    ),
    ("what Steam knows of games can't be read", &[(Needs::Nothing, |s| readable(appinfo(&s.d), false)), (Needs::Nothing, |s| readable(appinfo(&s.d), true))]),
    (
        "Steam closes",
        &[
            (Needs::Nothing, |s| s.steam_writes()),
            (Needs::Nothing, |s| {
                if s.plugin {
                    s.report_of(&s.hands.now(), chrono::Utc::now() - chrono::Duration::hours(1));
                }
            }),
        ],
    ),
];

// ------------------------------------------------------------ how it stands

/// How a game stands before: by the table, and what else is so.
struct Before {
    at: &'static str,
    plugin: bool,
    /// As an older version left it: nothing noted.
    noted: bool,
    wrapper: bool,
    /// Played here since, too.
    played: bool,
}

fn before_that() -> Vec<Before> {
    let mut all = Vec::new();
    for at in ["sync", "syncOn", "unsynced", "unsyncedOn", "halfway", "halfwayOn", "backup", "backupOff", "syncStale"] {
        for plugin in [true, false] {
            for noted in [true, false] {
                for wrapper in [true, false] {
                    for played in [true, false] {
                        let managed = at.starts_with("sync");
                        if !managed && (!noted || wrapper) || at == "syncStale" && !plugin {
                            continue;
                        }
                        all.push(Before { at, plugin, noted, wrapper, played });
                    }
                }
            }
        }
    }
    all
}

impl Before {
    fn name(&self) -> String {
        format!("{}, plugin {}, noted {}, wrapper {}, played here {}", self.at, self.plugin, self.noted, self.wrapper, self.played)
    }

    fn stand(&self, root: &'static Path) -> At {
        let s: At = Box::leak(Box::new(Stand::installed(root, &Logged::default(), "syncedHere", self.plugin)));
        s.bring(self.at);
        if !self.noted {
            s.without_a_note();
        }
        set(s, |g| g.store.as_mut().unwrap().wrapper = self.wrapper);
        s.newer_elsewhere();
        if self.played {
            write(&s.save_file(), "played on here");
        }
        s
    }
}

/// How a change is made: the first of its steps from the `n`th moment on, each
/// `apart` moments after the one before, and the rest of them once it is over.
#[derive(Clone, Copy)]
struct Made {
    steps: usize,
    n: usize,
    apart: usize,
}

/// How it ends with a change made meanwhile. `None` when nothing was left to
/// make it before: that is how it ends with the change made afterwards.
fn with(s: At, does: Does, steps: &'static [Step], made: Made) -> Option<End> {
    // The moments so far, and the steps made.
    let count = Rc::new(RefCell::new((0, 0)));
    let c = count.clone();
    let told = moment::before_each(
        move |_| {
            let mut c = c.borrow_mut();
            let (at, before) = (c.0, c.1);
            c.0 += 1;
            for (i, (needs, step)) in steps.iter().enumerate().take(made.steps).skip(before) {
                let settings = FileLock::is_held(&paths::config_file().with_file_name("config.lock"));
                let waits = *needs != Needs::Nothing && settings || *needs == Needs::Game && sync::sync_running(s.key());
                if at < made.n + i * made.apart || waits {
                    return;
                }
                step(s);
                c.1 += 1;
            }
        },
        || does(s),
    );
    let done = count.borrow().1;
    steps[done..].iter().for_each(|(_, step)| step(s));
    (done > 0).then(|| end(s, told))
}

type Done = (&'static str, Does);
type Change = (&'static str, &'static [Step]);

/// How it ends with one after the other: the change before, afterwards, or a
/// part of it before.
fn one_after_the_other(s: At, kept: &Kept, (_, does): Done, (_, steps): Change) -> BTreeSet<End> {
    let ends = (0..=steps.len()).map(|before| {
        s.put_back(kept);
        steps[..before].iter().for_each(|(_, step)| step(s));
        let told = does(s);
        steps[before..].iter().for_each(|(_, step)| step(s));
        end(s, told)
    });
    ends.collect()
}

/// Do something with the game while a change is made, at every moment there
/// is: how often that was, and what doesn't end in one of the `right` ways.
/// `all`: also with a part of the change only, and with more or less in
/// between its steps.
fn tried(s: At, kept: &Kept, (what, does): Done, (change, steps): Change, right: &BTreeSet<End>, all: bool) -> (usize, Vec<String>) {
    let same_saves = |is: &End, r: &End| r.save == is.save && r.cloud == is.cloud;
    let (mut runs, mut wrong) = (0, Vec::new());
    for made in if all { 1 } else { steps.len() }..=steps.len() {
        let between: &[usize] = match (made, all) {
            (1, _) => &[0],
            (_, true) => &[0, 1, 3],
            (_, false) => &[1],
        };
        for apart in between {
            for n in 0.. {
                s.put_back(kept);
                runs += 1;
                let Some(is) = with(s, does, steps, Made { steps: made, n, apart: *apart }) else { break };
                // What was begun with a game that is removed then ends as far
                // as its saves go: they are kept in the cloud at most.
                let removed = change == "removed" && is.entry == GONE && right.iter().any(|r| same_saves(&is, r));
                // 「全部同步」 asks once more whether the game is backed up at
                // all, right before it uploads.
                let held = what == "sync all" && is.told.contains("Don't back up") && right.iter().any(|r| r.told == is.told && same_saves(&is, r));
                if !right.contains(&is) && !removed && !held {
                    let not: String = right.iter().map(|r| format!("\n    not {r:?}")).collect();
                    wrong.push(format!("{what}, {change} ({made} of it, {apart} apart, from moment {n}):\n    is  {is:?}{not}"));
                }
            }
        }
    }
    (runs, wrong)
}

/// Everything that is done, with every change that can be made meanwhile. Not
/// while the page of a game looks at it: that a hand-over is half done is what
/// it shows then.
fn pairs() -> impl Iterator<Item = (Done, Change)> {
    let with_each = |done: Done| CHANGES.into_iter().map(move |change| (done, change));
    let page = |((what, _), (_, steps)): &(Done, Change)| *what == "its page is shown" && steps.iter().any(|(needs, _)| *needs == Needs::Game);
    DONE.into_iter().flat_map(with_each).filter(move |pair| !page(pair))
}

/// Whether somebody else syncs the game with the change made, or with a part of
/// it, or that can't be told then.
fn matters(s: At, kept: &Kept, (_, steps): Change) -> bool {
    let who = || {
        let cfg = s.d.cfg();
        cfg.game(s.key()).map(|g| steamcloud::status(&cfg, g).unwrap().shown.syncs)
    };
    s.put_back(kept);
    let before = who();
    steps.iter().any(|(_, step)| {
        step(s);
        who() != before
    })
}

/// Everything with every change once, from a state in which that matters if
/// there is one: what there is time for whenever the tests run.
fn a_change_meanwhile_is_one_before_or_after(part: usize) {
    let (_one, tmp, _runner) = bench();
    let root: &'static Path = Box::leak(tmp.path().to_path_buf().into_boxed_path());
    // One of every four that are next to each other, and not always the same.
    let mine = before_that().into_iter().enumerate().filter(|(i, _)| (i + i / 4) % 4 == part);
    let states: Vec<_> = mine.map(|(_, before)| (before.stand(root), before)).map(|(s, before)| (s, s.keep(), before)).collect();
    let mut wrong = Vec::new();
    for (i, (done, change)) in pairs().skip(part).step_by(4).enumerate() {
        let from = || states.iter().cycle().skip(i).take(states.len());
        let (s, kept, before) = from().find(|(s, kept, _)| matters(s, kept, change)).or(from().next()).unwrap();
        let right = one_after_the_other(s, kept, done, change);
        let (_, w) = tried(s, kept, done, change, &right, false);
        wrong.extend(w.iter().map(|w| format!("{}: {w}", before.name())));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
in_parts!(a_change_meanwhile_is_one_before_or_after);

/// Everything, from every state, with every change at every moment. An hour and
/// a half for one processor (docs/testing.md): `PARTS` splits it, and `PART`
/// says which one this is.
#[test]
#[ignore]
fn every_moment() {
    let (_one, tmp, _runner) = bench();
    let root: &'static Path = Box::leak(tmp.path().to_path_buf().into_boxed_path());
    let number = |what: &str| std::env::var(what).ok().and_then(|n| n.parse::<usize>().ok());
    let (mut runs, mut wrong) = (0, BTreeSet::new());
    for before in before_that().into_iter().skip(number("PART").unwrap_or(0)).step_by(number("PARTS").unwrap_or(1)) {
        let s = before.stand(root);
        let kept = s.keep();
        for (done, change) in pairs() {
            let right = one_after_the_other(s, &kept, done, change);
            let (n, w) = tried(s, &kept, done, change, &right, true);
            runs += n;
            for what in w {
                if wrong.insert(what.clone()) {
                    println!("WRONG {}: {what}", before.name());
                }
            }
        }
    }
    println!("{runs} runs, {} wrong", wrong.len());
    assert!(wrong.is_empty());
}
