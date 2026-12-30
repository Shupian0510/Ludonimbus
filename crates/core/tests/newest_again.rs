//! Another device made what this one synced last the newest version again: its
//! user went back to those saves, or chose them between two. What is here takes
//! the place of that only where a program saw the game go on from these very
//! saves, and no others came up in the line since this device was at them. The
//! saves may have been gone and the game begun anew, or other ones may have come:
//! nobody can tell then, and the user is asked. So they are where others came up
//! since. Those may be the very progress that is here: it got there without
//! Ludonimbus, and its user gave it up. Whether a version went up at once or had
//! to wait makes no difference.

use anyhow::Result;
use chrono::Utc;
use ludonimbus_core::cloud::memory::Memory;
use ludonimbus_core::cloud::store::{Entry, Store};
use ludonimbus_core::cloud::{Cloud, Unavailable};
use ludonimbus_core::config::{self, GameEntry};
use ludonimbus_core::played::Sitting;
use ludonimbus_core::snapshot::Trigger;
use ludonimbus_core::sync::{self, Ctx, Kept, LineChoice, Outcome, Resolution, Seen, Status, Terms, WhoChanged};
use ludonimbus_core::{catchup, paths, pause, state};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

const KEY: &str = "tale";

/// The cloud of all devices. It can go out of reach.
#[derive(Clone, Default)]
struct Shared {
    inner: Arc<Memory>,
    /// How many requests it still answers until then. `None`: all of them.
    answers: Arc<Mutex<Option<usize>>>,
    /// It turns down a single one after those.
    only_once: Arc<AtomicBool>,
}

impl Shared {
    fn answers_only(&self, n: usize) {
        self.only_once.store(false, Relaxed);
        *self.answers.lock().unwrap() = Some(n);
    }

    fn answers_all_but_one(&self, after: usize) {
        self.only_once.store(true, Relaxed);
        *self.answers.lock().unwrap() = Some(after);
    }

    /// In reach again. Whether it had to turn a request down.
    fn is_back(&self) -> bool {
        !matches!(self.answers.lock().unwrap().take(), Some(1..))
    }

    /// Version `id` doesn't say what is in it, as 1.1.1 makes them.
    fn is_of_1_1_1(&self, id: &str) {
        let at = |file: &str| format!("games/{KEY}/saves/main/{file}.json");
        let mut made: serde_json::Value = serde_json::from_slice(&self.inner.read(&at(id)).unwrap().unwrap()).unwrap();
        made.as_object_mut().unwrap().remove("info");
        self.inner.write(&at(id), made.to_string().as_bytes()).unwrap();
        self.inner.remove(&at("index")).unwrap();
    }

    fn ask(&self) -> Result<()> {
        let mut answers = self.answers.lock().unwrap();
        match *answers {
            Some(0) => {
                *answers = (!self.only_once.load(Relaxed)).then_some(0);
                Err(Unavailable("out of reach".into()).into())
            }
            Some(n) => {
                *answers = Some(n - 1);
                Ok(())
            }
            None => Ok(()),
        }
    }
}

impl Store for Shared {
    fn kind(&self) -> &'static str {
        "memory"
    }
    fn label(&self) -> String {
        "memory".into()
    }
    fn check(&self) -> Result<()> {
        self.ask()
    }
    fn list(&self, dir: &str) -> Result<Vec<Entry>> {
        self.ask()?;
        self.inner.list(dir)
    }
    fn read(&self, path: &str) -> Result<Option<Vec<u8>>> {
        self.ask()?;
        self.inner.read(path)
    }
    fn download(&self, path: &str, dest: &Path) -> Result<()> {
        self.ask()?;
        self.inner.download(path, dest)
    }
    fn write(&self, path: &str, data: &[u8]) -> Result<()> {
        self.ask()?;
        self.inner.write(path, data)
    }
    fn upload(&self, path: &str, src: &Path) -> Result<()> {
        self.ask()?;
        self.inner.upload(path, src)
    }
    fn remove(&self, path: &str) -> Result<()> {
        self.ask()?;
        self.inner.remove(path)
    }
    fn cache_scope(&self) -> Option<String> {
        Some("newest-again".into())
    }
}

struct Device {
    home: PathBuf,
    save: PathBuf,
    store: Shared,
}

impl Device {
    /// This process is that device from now on.
    fn activate(&self) {
        std::env::set_var("LUDONIMBUS_HOME", &self.home);
    }

    fn ctx(&self) -> Ctx {
        self.activate();
        let cfg = config::load().unwrap();
        let cloud = Cloud::new(Box::new(self.store.clone()), &cfg.device.id, &cfg.device.name);
        Ctx::with_cloud(cfg, cloud)
    }

    fn game(&self) -> GameEntry {
        self.activate();
        config::load().unwrap().game(KEY).unwrap().clone()
    }

    fn save(&self, text: &str) {
        fs::create_dir_all(self.save.parent().unwrap()).unwrap();
        fs::write(&self.save, text).unwrap();
    }

    fn saved(&self) -> String {
        fs::read_to_string(&self.save).unwrap_or_default()
    }

    /// The saves are gone: the folder was cleaned up, the game installed anew.
    fn has_no_saves(&self) {
        fs::remove_file(&self.save).unwrap();
    }

    fn sync_with(&self, resolution: Resolution, trigger: Trigger) -> Outcome {
        let ctx = self.ctx();
        sync::sync(&ctx, &ctx.game(KEY).unwrap(), resolution, trigger).unwrap()
    }

    /// The sync before playing.
    fn starts(&self) -> Outcome {
        self.sync_with(Resolution::Auto, Trigger::PreLaunch)
    }

    /// The sync after playing.
    fn exits(&self) -> Outcome {
        self.sync_with(Resolution::Auto, Trigger::AutoExit)
    }

    /// Played from what is here until its save is `text`, while `saw` is what
    /// the programs here see of it.
    fn plays(&self, text: &str, saw: Saw) {
        let (game, since) = (self.game(), Utc::now());
        match saw {
            Saw::Nothing => self.save(text),
            Saw::All | Saw::Slept => {
                sync::note_start(&game, since);
                self.save(text);
                let mut sitting = Sitting::new(since);
                if saw == Saw::Slept {
                    sitting.slept(Duration::from_secs(8 * 3600));
                }
                sync::note_end(&game, &sitting);
            }
            Saw::NoStart => {
                self.save("what it saved first");
                sync::note_start(&game, since);
                self.save(text);
                sync::note_end(&game, &Sitting::new(since));
            }
            Saw::NoEnd => {
                sync::note_start(&game, since);
                sync::note_looked(std::iter::empty());
                self.save(text);
            }
            Saw::OthersCameSince => {
                sync::note_start(&game, since);
                self.save("what it left");
                sync::note_end(&game, &Sitting::new(since));
                self.save(text);
            }
        }
    }

    /// Its user goes back to version `id`.
    fn restores(&self, id: &str) -> Outcome {
        sync::restore(&self.ctx(), &self.game(), id).unwrap()
    }

    /// Its user brings `text` as a file.
    fn imports(&self, text: &str) {
        let change = || {
            self.save(text);
            Ok(())
        };
        uploaded(sync::apply_external(&self.ctx(), &self.game(), "a file", None, change).unwrap());
    }

    /// Its user is asked, and takes the version of the cloud that is shown.
    fn takes_the_clouds(&self) -> Outcome {
        let shown = asked(self.starts());
        self.sync_with(Resolution::UseCloud(Some(shown)), Trigger::PreLaunch)
    }

    /// The newest versions of the line by who made them, oldest first.
    fn newest(&self) -> Vec<(String, String)> {
        let list = self.ctx().cloud().unwrap().list_snapshots(KEY).unwrap();
        list.into_iter().filter(|s| s.head).map(|s| (s.device_name, s.id)).collect()
    }

    fn waiting(&self) -> usize {
        self.activate();
        sync::pending_metas(KEY).len()
    }

    /// It was updated a moment ago: what 1.1.1 didn't note isn't known yet.
    fn was_just_updated(&self) {
        self.activate();
        let file = paths::state_file();
        let mut noted: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        let game = noted["games"][KEY].as_object_mut().unwrap();
        for new in ["lastSyncedBy", "lastSyncedKnows", "there", "watched", "wasSteams", "published"] {
            game.remove(new);
        }
        fs::write(file, noted.to_string()).unwrap();
        assert!(state::game(KEY).there.is_unknown());
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Saw {
    /// From the start to the end.
    All,
    /// The same, and the device slept in the middle of it.
    Slept,
    Nothing,
    /// The game had saved something by the time they looked.
    NoStart,
    /// They were closed before it ended.
    NoEnd,
    /// All of it. What it left isn't what is here any more: a memory card came
    /// back, files were copied.
    OthersCameSince,
}

/// What B's user made A's level 90 the newest version again over.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Over {
    /// What they had played on from there.
    TheirOwn,
    /// What C played next to it. They never played there themselves.
    Cs,
    /// The same, and A knew that there is one.
    CsKnownToA,
}

/// How a version gets into the cloud.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Way {
    AtOnce,
    /// Syncing is paused on the device.
    Paused,
    /// The cloud goes out of reach after so many requests.
    Away(usize),
}

fn uploaded(out: Outcome) -> String {
    match out {
        Outcome::Uploaded { id } => id,
        other => panic!("expected an upload, got {other:?}"),
    }
}

fn pulled(out: Outcome) -> String {
    match out {
        Outcome::Pulled { id, .. } => id,
        other => panic!("expected a pull, got {other:?}"),
    }
}

/// What the user was asked about.
fn asked(out: Outcome) -> Seen {
    match out {
        Outcome::Conflict { cloud, local_hash, .. } => Seen { cloud: cloud.id, local: local_hash },
        other => panic!("expected a question, got {other:?}"),
    }
}

/// The devices of a test, which share one cloud. One test at a time: which
/// device this process is goes by its environment.
struct Devices {
    tmp: tempfile::TempDir,
    store: Shared,
    _one: MutexGuard<'static, ()>,
}

impl Devices {
    fn new() -> Devices {
        static ONE: Mutex<()> = Mutex::new(());
        let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        Devices { tmp: tempfile::tempdir().unwrap(), store: Shared::default(), _one: one }
    }

    fn add(&self, name: &str) -> Device {
        let at = |what: &str| self.tmp.path().join(format!("{what} {name}"));
        let d = Device { home: at("home"), save: at("saves").join("slot1.sav"), store: self.store.clone() };
        fs::create_dir_all(&d.home).unwrap();
        d.activate();
        config::update(|c| {
            c.device.name = name.into();
            c.games.push(GameEntry {
                key: KEY.into(),
                name: "Tale".into(),
                saves: vec!["{data}/**".into()],
                roots: [("data".to_string(), d.save.parent().unwrap().to_string_lossy().into_owned())].into(),
                auto_sync: true,
                ..Default::default()
            });
            Ok(())
        })
        .unwrap();
        d
    }

    /// A is at its level 90. Then that is the newest version again, made by B
    /// `over` another one. A doesn't know yet.
    fn at_level_90_again(&self, over: Over) -> (Device, Device) {
        let (a, b) = (self.add("A"), self.add("B"));
        a.save("level 40");
        uploaded(a.exits());
        let c = (over != Over::TheirOwn).then(|| self.add("C"));
        if let Some(c) = &c {
            pulled(c.starts());
        }
        a.save("level 90");
        let first = uploaded(a.exits());
        if let Some(c) = c {
            c.plays("level 50", Saw::All);
            pause::pause().unwrap();
            assert!(matches!(c.exits(), Outcome::Queued { .. }));
            pause::resume().unwrap();
            asked(c.exits());
            assert_eq!(b.newest().len(), 2);
            if over == Over::CsKnownToA {
                asked(a.sync_with(Resolution::Auto, Trigger::Passive));
            }
            b.has_the_first_of_two(&first);
        } else {
            pulled(b.starts());
            b.plays("level 95", Saw::All);
            uploaded(b.exits());
            uploaded(b.restores(&first));
        }
        assert_eq!((b.saved().as_str(), b.newest().len(), b.newest()[0].0.as_str()), ("level 90", 1, "B"));
        assert_ne!(b.newest()[0].1, first);
        (a, b)
    }
}

impl Device {
    /// Its user has no saves here, and is asked about the two newest versions
    /// of the cloud: the one named is it.
    fn has_the_first_of_two(&self, id: &str) {
        let mut shown = asked(self.starts());
        if shown.cloud != id {
            // Not that one: the game starts with it, and is asked again.
            pulled(self.sync_with(Resolution::UseCloud(Some(shown)), Trigger::PreLaunch));
            pulled(self.takes_the_clouds());
        } else {
            pulled(self.sync_with(Resolution::UseCloud(Some(shown)), Trigger::PreLaunch));
            shown = asked(self.starts());
            uploaded(self.sync_with(Resolution::UseLocal(Some(shown)), Trigger::PreLaunch));
        }
    }
}

/// The sync after A was played, whichever way it goes, and the ones after that
/// until nothing waits any more: what the last one says. `None`: `way` was no
/// trouble.
fn ends(a: &Device, way: Way) -> Option<Outcome> {
    match way {
        Way::AtOnce => return Some(a.exits()),
        Way::Paused => {
            a.activate();
            pause::pause().unwrap();
            assert!(matches!(a.exits(), Outcome::Queued { .. }));
            pause::resume().unwrap();
        }
        Way::Away(after) => {
            a.store.answers_only(after);
            let out = a.exits();
            if !a.store.is_back() {
                return None;
            }
            assert!(!matches!(out, Outcome::Pulled { .. }), "away after {after} requests: {out:?}");
        }
    }
    let out = a.sync_with(Resolution::Auto, Trigger::Passive);
    assert_eq!(a.waiting(), 0);
    Some(out)
}

/// The user of A is asked about what B made newest, whichever way the version
/// got into the cloud, and nothing is replaced until they chose.
#[test]
fn asked_where_it_may_not_go_on_from_there() {
    // The saves were gone and the game begun anew, seen from the start or not;
    // or they were there, and nobody can say what came of them.
    let anew = [(true, Saw::Nothing), (true, Saw::All)];
    let others = [Saw::Nothing, Saw::NoStart, Saw::NoEnd, Saw::OthersCameSince].map(|saw| (false, saw));
    let here = anew.into_iter().chain(others).map(|(gone, saw)| (Over::CsKnownToA, gone, saw, "level 1"));
    // Or all was seen, and what B's user gave up may be this.
    let given_up = [Over::TheirOwn, Over::Cs].map(|over| (over, false, Saw::All, "level 1"));
    // Or somebody put A's older saves back while the game was open, or the very
    // ones of C that B's user gave up. The programs saw only the start and the end.
    let put_back = ["level 40", "level 50"].map(|text| (Over::CsKnownToA, false, Saw::All, text));
    for (over, gone, saw, text) in here.chain(given_up).chain(put_back) {
        let ways = [Way::AtOnce, Way::Paused].into_iter().chain((0..).map(Way::Away));
        for (n, way) in ways.enumerate() {
            let devices = Devices::new();
            let (a, b) = devices.at_level_90_again(over);
            let of_b = b.newest()[0].1.clone();
            if gone {
                a.has_no_saves();
            }
            a.plays(text, saw);
            println!("--- over {over:?}, gone {gone}, saw {saw:?}, {text}, {way:?}");
            let Some(out) = ends(&a, way) else { break };

            let Outcome::Conflict { cloud, local_hash, who_changed, older_app: None, .. } = out else { panic!("{out:?}") };
            // Once those of C are the newest beside B's again, A added nothing.
            let only_the_clouds = text == "level 50" && a.newest().iter().any(|(by, _)| by == "A");
            assert_eq!((&cloud.id, who_changed), (&of_b, if only_the_clouds { WhoChanged::Cloud } else { WhoChanged::Unknown }));
            let page = sync::check(&a.ctx(), &a.game());
            assert_eq!((page.status, page.head.unwrap().id, page.who_changed), (Status::Conflict, of_b.clone(), Some(who_changed)));
            assert!(a.newest().iter().any(|(_, id)| *id == of_b), "{:?}", a.newest());
            assert!(!matches!(b.starts(), Outcome::Pulled { .. }));
            assert_eq!((a.saved().as_str(), b.saved().as_str()), (text, "level 90"));

            // What the user picks is what both have then.
            let shown = Some(Seen { cloud: cloud.id, local: local_hash });
            let picked = if n % 2 == 0 {
                uploaded(a.sync_with(Resolution::UseLocal(shown), Trigger::SyncNow));
                text
            } else {
                pulled(a.sync_with(Resolution::UseCloud(shown), Trigger::SyncNow));
                "level 90"
            };
            assert!(matches!(b.starts(), Outcome::Pulled { .. } | Outcome::UpToDate));
            assert!(matches!(a.starts(), Outcome::UpToDate));
            assert_eq!((a.saved().as_str(), b.saved().as_str(), a.newest().len()), (picked, picked, 1));
        }
    }
}

/// Seen to go on from the saves that are newest again, and all that came up
/// since is that version: it goes on from that. Nobody is asked, and B gets it.
/// That a device slept meanwhile changes nothing: only the game changes these
/// saves.
#[test]
fn not_asked_where_it_was_seen_to() {
    for saw in [Saw::All, Saw::Slept] {
        for way in [Way::AtOnce, Way::Paused].into_iter().chain((0..).map(Way::Away)) {
            let devices = Devices::new();
            let (a, b) = devices.at_level_90_again(Over::CsKnownToA);
            a.plays("level 91", saw);
            assert_eq!(sync::check(&a.ctx(), &a.game()).status, Status::LocalChanged);
            println!("--- saw {saw:?}, {way:?}");
            let Some(out) = ends(&a, way) else { break };
            assert!(matches!(out, Outcome::Uploaded { .. } | Outcome::UpToDate), "{out:?}");
            assert_eq!(a.newest().iter().map(|(by, _)| by.as_str()).collect::<Vec<_>>(), ["A"]);
            pulled(b.starts());
            assert_eq!(b.saved(), "level 91");
        }
    }
}

/// A's progress gets to another device without Ludonimbus before it is in the
/// cloud (a memory card, a USB stick). The user doesn't want it there and goes
/// back to level 90, whichever way. A doesn't bring it back to them unasked,
/// also when it was played on since: its user has to say which one it is.
#[test]
fn what_was_given_up_elsewhere_isnt_brought_back() {
    /// How C's user gives it up.
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum GivesUp {
        /// It is in the cloud as C's by then.
        Uploaded,
        /// It isn't: C's user is asked, and takes the cloud's.
        Asked,
        /// Goes back to the newest version right away.
        Restored,
        /// Brings level 90 as a file.
        Imported,
        /// Takes level 90 from the save line that D keeps for itself.
        OfAnotherLine,
        /// Played level 91 on C, which a program saw: that is C's own.
        ItsOwn,
    }
    let ways = [GivesUp::Uploaded, GivesUp::Asked, GivesUp::Restored, GivesUp::Imported, GivesUp::OfAnotherLine, GivesUp::ItsOwn];
    for (gives_up, played_on) in ways.into_iter().flat_map(|w| [false, true].map(|on| (w, on))) {
        println!("--- {gives_up:?}, played on {played_on}");
        let devices = Devices::new();
        // Level 90 is a copy that B made, and A is at that as well: it knows all
        // there is.
        let (a, b) = devices.at_level_90_again(Over::TheirOwn);
        assert!(matches!(a.starts(), Outcome::UpToDate));
        let (c, again) = (devices.add("C"), b.newest()[0].1.clone());
        if gives_up != GivesUp::Asked {
            pulled(c.starts());
        }

        a.plays("level 91", Saw::All);
        if played_on {
            a.store.answers_only(0);
            assert!(matches!(a.exits(), Outcome::Queued { .. }));
            assert!(a.store.is_back());
        }
        c.plays("level 91", if gives_up == GivesUp::ItsOwn { Saw::All } else { Saw::Nothing });
        match gives_up {
            GivesUp::Uploaded => {
                uploaded(c.exits());
                uploaded(c.restores(&again));
            }
            GivesUp::Asked => drop(pulled(c.takes_the_clouds())),
            GivesUp::Restored | GivesUp::ItsOwn => {
                let out = c.restores(&again);
                assert_eq!(matches!(out, Outcome::Uploaded { .. }), gives_up == GivesUp::Restored, "{out:?}");
            }
            GivesUp::Imported => c.imports("level 90"),
            GivesUp::OfAnotherLine => {
                let d = devices.add("D");
                pulled(d.starts());
                uploaded(sync::use_line(&d.ctx(), &d.game(), LineChoice::Independent { name: None }).unwrap());
                let (ctx, game) = (c.ctx(), c.game());
                let there = sync::other_saves(&ctx, &game).unwrap().remove(0);
                uploaded(sync::take_from(&ctx, &game, &there.line, &there.snapshot.id).unwrap());
            }
        }
        assert_eq!((c.saved().as_str(), c.newest().len()), ("level 90", 1));
        let of_c = c.newest()[0].1.clone();
        // It has a count of what was given up for it, whether that is a version
        // or not.
        if gives_up != GivesUp::ItsOwn {
            let manifest = c.store.inner.read(&format!("games/{KEY}/saves/main/{of_c}.json")).unwrap().unwrap();
            let manifest: serde_json::Value = serde_json::from_slice(&manifest).unwrap();
            let device = manifest["deviceId"].as_str().unwrap();
            assert_eq!((&manifest["vv"][device], &manifest["info"]["knows"][device]), (&2.into(), &serde_json::json!([[1, 2]])), "{manifest}");
        }
        // C has nothing else to say or to ask about.
        assert!(matches!(c.starts(), Outcome::UpToDate));

        if played_on {
            a.plays("level 92", Saw::All);
        }
        let out = a.exits();
        if gives_up == GivesUp::ItsOwn {
            uploaded(out);
            pulled(c.starts());
        } else {
            assert_eq!(asked(out).cloud, of_c, "brought back unasked");
            assert!(!matches!(c.starts(), Outcome::Pulled { .. }));
            // Theirs after all: that ends it.
            uploaded(a.sync_with(Resolution::UseLocal(None), Trigger::SyncNow));
            pulled(c.starts());
        }
        assert_eq!((c.saved(), c.newest().len()), (a.saved(), 1));
        assert!(!matches!(b.starts(), Outcome::Conflict { .. }));
    }
}

/// What A's user themselves gave up for level 90 can't be what is played there
/// since: neither what C had played, which was in the cloud, nor what was only
/// here. Nobody is asked, whoever makes that level 90 the newest once more.
#[test]
fn what_was_given_up_here_isnt_what_is_played_here_since() {
    for only_here in [false, true] {
        println!("--- only here {only_here}");
        let devices = Devices::new();
        let (a, b, c) = (devices.add("A"), devices.add("B"), devices.add("C"));
        a.save("level 90");
        let first = uploaded(a.exits());
        for d in [&b, &c] {
            pulled(d.starts());
        }
        assert!(matches!(a.starts(), Outcome::UpToDate));
        if only_here {
            a.plays("level 91", Saw::All);
            assert!(matches!(a.restores(&first), Outcome::Pulled { .. }));
            // Kept beside the history, by A itself.
            assert_eq!(a.newest(), [("A".to_string(), first)]);
            b.imports("level 90");
        } else {
            c.plays("level 91", Saw::Nothing);
            uploaded(c.exits());
            pulled(b.starts());
            uploaded(a.restores(&first));
            uploaded(b.restores(&first));
        }
        assert_eq!((b.newest().len(), b.newest()[0].0.as_str(), b.saved().as_str()), (1, "B", "level 90"));

        a.plays("level 92", Saw::All);
        uploaded(a.exits());
        pulled(b.starts());
        assert_eq!((b.saved().as_str(), b.newest().len()), ("level 92", 1));
    }
}

/// C's user gives up level 91 for level 90, before B gets that from the cloud, or
/// looks at a copy of it that A made: by then they may have deleted it. So it isn't
/// what is played on B since, and nobody is asked when A makes that level 90 the
/// newest once more.
#[test]
fn what_was_given_up_before_isnt_what_is_played_since() {
    for (has_it, deleted) in [(false, false), (true, false), (true, true)] {
        println!("--- B has level 90 {has_it}, and level 91 is deleted {deleted}");
        let devices = Devices::new();
        let (a, b, c) = (devices.add("A"), devices.add("B"), devices.add("C"));
        a.save("level 90");
        uploaded(a.exits());
        if has_it {
            pulled(b.starts());
        }
        c.save("level 91");
        pulled(c.takes_the_clouds());
        if deleted {
            let list = c.ctx().cloud().unwrap().list_snapshots(KEY).unwrap();
            let kept = list.into_iter().find(|s| s.side).unwrap().id;
            sync::delete_snapshot(&c.ctx(), &c.game(), &kept).unwrap();
        }
        if has_it {
            a.imports("level 90");
            assert!(matches!(b.starts(), Outcome::UpToDate));
        } else {
            pulled(b.starts());
        }

        a.imports("level 90");
        b.plays("level 92", Saw::All);
        uploaded(b.exits());
        pulled(a.starts());
        assert_eq!((a.saved().as_str(), a.newest().len()), ("level 92", 1));
    }
}

/// C's user has A's progress without Ludonimbus, and takes the newest version
/// instead: the very one that A went on from, so nothing new is made of it. The
/// cloud goes out of reach somewhere on the way, for good or for a moment, and what
/// they gave up waits on C. B brings the same saves once more meanwhile, and A plays
/// on: neither can know. A's progress doesn't come back to C unasked for that.
#[test]
fn what_was_given_up_waits_for_the_cloud() {
    for for_a_moment in [false, true] {
        for after in 0.. {
            let devices = Devices::new();
            let (a, b, c) = (devices.add("A"), devices.add("B"), devices.add("C"));
            a.save("level 90");
            uploaded(a.exits());
            pulled(b.starts());
            c.save("level 91");
            let shown = asked(c.starts());
            let (ctx, game) = (c.ctx(), c.game());
            if for_a_moment {
                c.store.answers_all_but_one(after);
            } else {
                c.store.answers_only(after);
            }
            let out = sync::sync(&ctx, &game, Resolution::UseCloud(Some(shown)), Trigger::PreLaunch);
            let cut = c.store.is_back();
            println!("--- away after {after} requests, for a moment {for_a_moment}: {out:?}");
            if c.saved() == "level 91" {
                // Nothing was given up yet.
                asked(c.starts());
                continue;
            }

            b.imports("level 90");
            a.plays("level 92", Saw::All);
            let asked_there = matches!(a.exits(), Outcome::Conflict { .. });
            let out = c.starts();
            assert!(asked_there || matches!(out, Outcome::Conflict { .. }), "brought back unasked: {out:?}");
            assert_eq!((c.waiting(), c.saved().as_str()), (0, "level 90"));
            if !cut {
                break;
            }
        }
    }
}

/// C's user gives up what is kept beside the history, or in it, before somebody
/// makes level 90 the newest again. What is played on A may be that, also when it
/// was deleted: as long as "recently deleted" has it, and for good where it was
/// in the history, which has a count of it.
#[test]
fn what_was_given_up_is_deleted() {
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Now {
        There,
        Deleted,
        ForGood,
    }
    for (beside, now) in [true, false].into_iter().flat_map(|beside| [Now::There, Now::Deleted, Now::ForGood].map(|now| (beside, now))) {
        for way in [Way::AtOnce, Way::Paused].into_iter().chain((0..).map(Way::Away)) {
            println!("--- beside the history {beside}, now {now:?}, {way:?}");
            let devices = Devices::new();
            let (a, b, c) = (devices.add("A"), devices.add("B"), devices.add("C"));
            a.save("level 90");
            let first = uploaded(a.exits());
            pulled(b.starts());
            let given_up = if beside {
                // They have it without Ludonimbus, and take the cloud's, which
                // stays the newest version.
                c.save("level 91");
                pulled(c.takes_the_clouds());
                assert_eq!(c.newest(), [("A".to_string(), first)]);
                let list = c.ctx().cloud().unwrap().list_snapshots(KEY).unwrap();
                list.into_iter().find(|s| s.side).unwrap().id
            } else {
                pulled(c.starts());
                c.plays("level 91", Saw::Nothing);
                let given_up = uploaded(c.exits());
                uploaded(c.restores(&first));
                given_up
            };
            if now != Now::There {
                sync::delete_snapshot(&c.ctx(), &c.game(), &given_up).unwrap();
            }
            if now == Now::ForGood {
                sync::purge_deleted(&c.ctx(), &c.game(), &given_up).unwrap();
            }
            if beside {
                b.imports("level 90");
            }

            a.plays("level 92", Saw::All);
            let Some(out) = ends(&a, way) else { break };
            if (beside, now) == (true, Now::ForGood) {
                // Nobody can tell any more.
                assert!(matches!(out, Outcome::Uploaded { .. } | Outcome::UpToDate), "{out:?}");
            } else {
                assert!(matches!(out, Outcome::Conflict { who_changed: WhoChanged::Unknown, .. }), "{out:?}");
            }
            assert_eq!(a.saved(), "level 92");
        }
    }
}

/// The saves on C are those of level 90 again, and no program saw how: somebody
/// put the file back, or chose it in a question of Steam's. What was there in
/// between may have been B's progress, so B's user is asked. Not where these
/// saves are newer than what C was at: nobody went back then.
#[test]
fn saves_that_went_back_by_themselves() {
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum C {
        /// Played level 50 next to it, and nobody chose yet.
        Asked,
        /// The same, and A's user kept level 90. A runs 1.1.1, which doesn't say
        /// that level 50 was given up for it.
        AtAnotherOne,
        /// Is still at level 40, from before.
        Behind,
    }
    for c_is in [C::Asked, C::AtAnotherOne, C::Behind] {
        println!("--- C {c_is:?}");
        let devices = Devices::new();
        let (a, b, c) = (devices.add("A"), devices.add("B"), devices.add("C"));
        a.save("level 40");
        uploaded(a.exits());
        pulled(c.starts());
        a.save("level 90");
        uploaded(a.exits());
        pulled(b.starts());
        if c_is != C::Behind {
            c.plays("level 50", Saw::All);
            pause::pause().unwrap();
            assert!(matches!(c.exits(), Outcome::Queued { .. }));
            pause::resume().unwrap();
            asked(c.exits());
            asked(b.starts());
        }
        if c_is == C::AtAnotherOne {
            asked(a.starts());
            a.store.is_of_1_1_1(&uploaded(a.sync_with(Resolution::UseLocal(None), Trigger::PreLaunch)));
            assert!(matches!(b.starts(), Outcome::UpToDate));
        }

        c.save("level 91");
        c.save("level 90");
        if c_is == C::Asked {
            asked(c.starts());
            uploaded(c.sync_with(Resolution::UseLocal(None), Trigger::PreLaunch));
        } else {
            assert!(matches!(c.starts(), Outcome::UpToDate));
            c.imports("level 90");
        }
        assert_eq!((c.newest().len(), c.newest()[0].0.as_str()), (1, "C"));

        b.plays("level 92", Saw::All);
        let out = b.exits();
        assert_eq!(matches!(out, Outcome::Conflict { .. }), c_is != C::Behind, "{out:?}");
        assert_eq!(matches!(c.starts(), Outcome::Pulled { .. }), c_is == C::Behind);
    }
}

/// B's level 50 gets to A by hand while the cloud is out of reach, and then what
/// A had comes back, by hand too: with the game open, or closed. Both wait. The
/// first is B's version under another name, so A is at one of the newest itself
/// then. That doesn't tell how its saves came back: its user is asked, and B keeps
/// level 50. Only what was played on from there goes over it.
#[test]
fn saves_put_back_by_hand_dont_go_over_anothers() {
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Back {
        ToWhatWasSynced,
        /// To what A had played since, which nobody has yet.
        ToItsOwn,
        /// It isn't put back: A plays on from level 50.
        No,
    }
    let ways = [Back::ToWhatWasSynced, Back::ToItsOwn, Back::No];
    for (back, open) in ways.into_iter().flat_map(|back| [true, false].map(|open| (back, open))) {
        println!("--- {back:?}, the game is open {open}");
        let devices = Devices::new();
        let (a, b) = (devices.add("A"), devices.add("B"));
        a.save("level 40");
        uploaded(a.exits());
        pulled(b.starts());
        b.plays("level 50", Saw::All);
        uploaded(b.exits());

        a.activate();
        pause::pause().unwrap();
        let waits = || assert!(matches!(a.exits(), Outcome::Queued { .. }));
        let by_hand = |text: &str| {
            if !open {
                a.save(text);
            }
            a.plays(text, Saw::All);
            waits();
        };
        if back == Back::ToItsOwn {
            a.plays("level 45", Saw::All);
            waits();
        }
        by_hand("level 50");
        match back {
            Back::ToWhatWasSynced => by_hand("level 40"),
            Back::ToItsOwn => by_hand("level 45"),
            Back::No => {
                a.plays("level 60", Saw::All);
                waits();
            }
        }
        pause::resume().unwrap();
        let out = a.exits();
        assert_eq!(a.waiting(), 0);
        if back == Back::No {
            assert!(matches!(out, Outcome::UpToDate), "{out:?}");
            pulled(b.starts());
            assert_eq!((b.saved().as_str(), b.newest().len()), ("level 60", 1));
        } else {
            asked(out);
            assert!(!matches!(b.starts(), Outcome::Pulled { .. }));
            assert_eq!(b.saved(), "level 50");
        }
    }
}

/// C plays on from level 90 without the cloud. That gets to B by hand, and isn't
/// wanted there: somebody puts level 90 on B, by hand too. Nobody saw either, so
/// what B uploads doesn't say what it went on from. It is next to A's version then,
/// with the same saves. That isn't what C went on from, and C's user is asked:
/// also when it knows only the saves it began with, and when somebody took one of
/// the two on another device since. A version next to A's that a program saw being
/// played is another matter: Steam may have brought it there.
#[test]
fn saves_that_came_from_nowhere_arent_what_was_played_on_from() {
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum B {
        /// Had nothing yet.
        New,
        /// Was at an older version.
        Behind,
        /// Played its own, and nobody chose yet.
        Asked,
    }
    let ways = [B::New, B::Behind, B::Asked].into_iter().flat_map(|b| [true, false].map(|synced| (b, synced)));
    for ((b_is, synced), chosen) in ways.flat_map(|w| [false, true].map(|chosen| (w, chosen))) {
        println!("--- B {b_is:?}, C was synced {synced}, chosen again {chosen}");
        let devices = Devices::new();
        let (a, b, c) = (devices.add("A"), devices.add("B"), devices.add("C"));
        if b_is == B::Behind {
            a.save("level 40");
            uploaded(a.exits());
            pulled(b.starts());
        }
        a.save("level 90");
        uploaded(a.exits());
        if b_is == B::Asked {
            b.plays("level 50", Saw::All);
            asked(b.exits());
        }
        if synced {
            pulled(c.starts());
        } else {
            c.save("level 90");
        }
        c.plays("level 91", Saw::All);

        b.activate();
        pause::pause().unwrap();
        b.save("level 91");
        b.save("level 90");
        assert!(matches!(b.exits(), Outcome::Queued { .. }));
        pause::resume().unwrap();
        b.exits();
        assert_eq!((b.waiting(), c.newest().len()), (0, 2));
        if chosen {
            let d = devices.add("D");
            d.save("level 10");
            pulled(d.takes_the_clouds());
            assert_eq!((c.newest().len(), c.newest()[0].0.as_str()), (1, "D"));
        }

        asked(c.exits());
        assert!(!matches!(b.starts(), Outcome::Pulled { .. }));
        assert_eq!(b.saved(), "level 90");
    }
}

/// D's level 60 gets to A by hand, with the game open there, before D has it in the
/// cloud. A program on A saw it begin with level 40 and end with that, as if it had
/// been played there. D uploads it later, and nobody saw it played there either. But
/// it goes on from D's level 50, which A never had and B's user gave up: A asks.
#[test]
fn saves_that_their_own_device_uploads_later_werent_played_here() {
    for (before, after) in [(None, None), (Some("level 45"), None), (None, Some("level 61"))] {
        println!("--- played before {before:?}, and after {after:?}");
        let devices = Devices::new();
        let (a, b, d) = (devices.add("A"), devices.add("B"), devices.add("D"));
        a.save("level 40");
        let first = uploaded(a.exits());
        pulled(b.starts());
        pulled(d.starts());
        d.plays("level 50", Saw::Nothing);
        uploaded(d.exits());
        assert_eq!(sync::check(&a.ctx(), &a.game()).status, Status::CloudNewer);

        for away in [&a, &d] {
            away.activate();
            pause::pause().unwrap();
        }
        d.plays("level 60", Saw::Nothing);
        assert!(matches!(d.exits(), Outcome::Queued { .. }));
        for text in before.into_iter().chain(["level 60"]).chain(after) {
            a.plays(text, Saw::All);
            assert!(matches!(a.exits(), Outcome::Queued { .. }));
        }
        pulled(b.starts());
        uploaded(b.restores(&first));
        for back in [&d, &a] {
            back.activate();
            pause::resume().unwrap();
            asked(back.exits());
            assert_eq!(back.waiting(), 0);
        }
        assert_eq!(a.saved(), after.unwrap_or("level 60"));
        assert!(!matches!(b.starts(), Outcome::Pulled { .. }));
        assert_eq!(b.saved(), "level 40");
    }
}

/// A's level 50 gets to C by hand, which hasn't synced yet and uploads it. Then other
/// saves are put there, by hand too, and C uploads those on top of it. A still has
/// level 50 and is at no version: it hasn't synced either, or its user is being asked
/// and hasn't answered. The newest version went on from the very same, and yet nobody
/// asked A's user about them. So with one that was synced and played on without the
/// cloud.
#[test]
fn what_is_here_isnt_given_up_by_who_got_a_copy() {
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum A {
        /// Nobody has synced yet.
        First,
        Asked,
        Synced,
    }
    for (a_is, saw) in [A::First, A::Asked, A::Synced].into_iter().flat_map(|a| [(a, Saw::All), (a, Saw::Nothing)]) {
        println!("--- A {a_is:?}, seen {saw:?}");
        let devices = Devices::new();
        let (a, b, c) = (devices.add("A"), devices.add("B"), devices.add("C"));
        if a_is != A::First {
            b.save("level 40");
            uploaded(b.exits());
        }
        if a_is == A::Asked {
            pulled(c.starts());
        }
        if a_is == A::Synced {
            pulled(a.starts());
        }
        if a_is != A::Asked {
            a.activate();
            pause::pause().unwrap();
        }
        a.plays("level 50", saw);
        match (a.exits(), a_is) {
            (Outcome::Conflict { .. }, A::Asked) | (Outcome::Queued { .. }, _) => {}
            (other, _) => panic!("{other:?}"),
        }

        c.save("level 50");
        match a_is {
            A::First => {
                uploaded(c.exits());
            }
            // While it can't reach the cloud, so nobody asks which of the two it is to be.
            A::Asked => {
                c.activate();
                pause::pause().unwrap();
                assert!(matches!(c.exits(), Outcome::Queued { .. }));
            }
            A::Synced => {
                let shown = asked(c.exits());
                uploaded(c.sync_with(Resolution::UseLocal(Some(shown)), Trigger::AutoExit));
            }
        }
        c.save("level 45");
        let out = c.exits();
        if a_is == A::Asked {
            assert!(matches!(out, Outcome::Queued { .. }), "{out:?}");
            pause::resume().unwrap();
            assert!(matches!(c.sync_with(Resolution::Auto, Trigger::Passive), Outcome::UpToDate));
        } else {
            uploaded(out);
        }
        assert_eq!(c.waiting(), 0);

        a.activate();
        pause::resume().unwrap();
        let shown = asked(a.starts());
        assert_eq!(sync::check(&a.ctx(), &a.game()).status, Status::Conflict);
        assert_eq!(a.saved(), "level 50");
        // One answer ends it.
        a.sync_with(Resolution::UseCloud(Some(shown)), Trigger::PreLaunch);
        assert!(matches!(a.starts(), Outcome::UpToDate), "{:?}", a.newest());
    }
}

/// A game whose saves are one of two again and again, and B still has 1.1.1. A's user
/// took B's once, so the line has them under a name of A's as well, and no version of
/// 1.1.1 ever says that it has that one in it. A is asked once, as B went on
/// without having seen that, and not whenever those saves are back.
#[test]
fn saves_that_come_back_all_the_time_arent_asked_about_each_time() {
    let devices = Devices::new();
    let (a, b) = (devices.add("A"), devices.add("B"));
    let by_1_1_1 = |out: Outcome| {
        let id = uploaded(out);
        devices.store.is_of_1_1_1(&id);
        id
    };
    a.save("between two runs");
    uploaded(a.exits());
    pulled(b.starts());
    a.plays("A's own run", Saw::Nothing);
    for text in ["in a run", "between two runs"] {
        b.plays(text, Saw::All);
        by_1_1_1(b.exits());
    }
    // B is away by the time A's user takes those.
    b.activate();
    pause::pause().unwrap();
    pulled(a.takes_the_clouds());
    assert_eq!(a.newest()[0].0, "A");
    b.plays("in a run", Saw::Nothing);
    assert!(matches!(b.exits(), Outcome::Queued { .. }));
    pause::resume().unwrap();
    let shown = asked(b.exits());
    by_1_1_1(b.sync_with(Resolution::UseLocal(Some(shown)), Trigger::AutoExit));
    for made in b.ctx().cloud().unwrap().list_snapshots(KEY).unwrap() {
        if made.device_name == "B" {
            devices.store.is_of_1_1_1(&made.id);
        }
    }

    let mut asked = 0;
    for text in ["between two runs", "in a run"].repeat(3) {
        asked += usize::from(matches!(a.starts(), Outcome::Conflict { .. }));
        if a.saved() != b.saved() {
            a.takes_the_clouds();
        }
        assert_eq!(a.saved(), b.saved());
        b.starts();
        b.plays(text, Saw::All);
        by_1_1_1(b.exits());
    }
    assert_eq!(asked, 1);
}

/// A handheld is only played away from home, and sleeps in the middle of every
/// session. In the evening it is online for a moment, and somebody looks at the
/// game on the PC, where it was played once at first. That is one question, and
/// they take the handheld's. The newest version is a copy of it then, and what
/// is played on the next days goes on from that: nobody is asked again.
#[test]
fn a_month_of_playing_away_from_home() {
    let devices = Devices::new();
    let (deck, pc) = (devices.add("Deck"), devices.add("PC"));
    pc.plays("on the PC", Saw::All);
    uploaded(pc.exits());
    let mut asked = Vec::new();
    for day in 1..=30 {
        for session in ["on the way", "on the way back"] {
            deck.store.answers_only(0);
            assert!(matches!(deck.starts(), Outcome::NoCloud | Outcome::Offline { .. }));
            deck.plays(&format!("day {day}, {session}"), Saw::Slept);
            deck.exits();
            assert!(deck.store.is_back());
        }
        if let Outcome::Conflict { .. } = deck.sync_with(Resolution::Auto, Trigger::Passive) {
            asked.push(("Deck", day));
        }
        if let Outcome::Conflict { cloud, local_hash, .. } = pc.starts() {
            asked.push(("PC", day));
            pulled(pc.sync_with(Resolution::UseCloud(Some(Seen { cloud: cloud.id, local: local_hash })), Trigger::PreLaunch));
        }
        assert_eq!((pc.saved(), pc.newest().len()), (format!("day {day}, on the way back"), 1));
    }
    assert_eq!(asked, [("Deck", 1), ("PC", 1)]);
}

/// The saves A is at become the newest version once more, by a device with 1.1.1 that
/// was never at A's: its version doesn't say that it is the same. A is at that one
/// from then on, without giving anything up. So what C plays on from there isn't
/// asked about when A brings the same saves once more.
#[test]
fn the_same_saves_under_another_number_give_nothing_up() {
    let devices = Devices::new();
    let (a, b, c) = (devices.add("A"), devices.add("B"), devices.add("C"));
    a.plays("level 90", Saw::All);
    uploaded(a.exits());
    b.save("level 90");
    b.activate();
    pause::pause().unwrap();
    assert!(matches!(b.exits(), Outcome::Queued { .. }));
    pause::resume().unwrap();
    b.sync_with(Resolution::Auto, Trigger::Passive);
    let by_b = |n: usize| {
        let all = b.ctx().cloud().unwrap().list_snapshots(KEY).unwrap();
        all.into_iter().filter(|v| v.device_name == "B").map(|v| v.id).nth(n).unwrap()
    };
    devices.store.is_of_1_1_1(&by_b(0));
    b.imports("level 90");
    devices.store.is_of_1_1_1(&by_b(1));

    assert!(matches!(a.starts(), Outcome::UpToDate));
    assert_eq!(c.newest(), [("B".to_string(), by_b(1))]);
    pulled(c.starts());
    a.imports("level 90");
    c.plays("level 92", Saw::All);
    uploaded(c.exits());
}

/// The first day of a cloud. Nobody had written anything into it when C looked, and
/// C takes it for one of 0.6 for a while. What waits there goes up before the game
/// starts all the same: until then C's user can't be asked about it, nor get it back.
#[test]
fn what_waits_goes_up_before_playing_on_the_first_day_of_a_cloud() {
    for a_uploads in [true, false] {
        println!("--- A uploads meanwhile {a_uploads}");
        let devices = Devices::new();
        let (a, c) = (devices.add("A"), devices.add("C"));
        sync::check(&c.ctx(), &c.game());
        // As long as nothing waits it makes no difference, and nobody looks again.
        devices.store.inner.take();
        assert!(matches!(c.starts(), Outcome::NothingToSave));
        assert_eq!(devices.store.inner.take().read, 0);
        c.store.answers_only(0);
        c.plays("level 5", Saw::All);
        assert!(matches!(c.exits(), Outcome::Queued { .. }));
        assert!(c.store.is_back());
        if a_uploads {
            a.save("level 1");
            uploaded(a.exits());
            // C has these by hand by now.
            c.save("level 1");
            let shown = asked(c.starts());
            assert_eq!(c.newest().iter().find(|(_, id)| *id == shown.cloud).unwrap().0, "C");
            pulled(c.sync_with(Resolution::UseCloud(Some(shown)), Trigger::PreLaunch));
        } else {
            c.has_no_saves();
            pulled(c.starts());
        }
        assert_eq!((c.saved().as_str(), c.waiting()), ("level 5", 0));
    }
}

/// Played twice while the cloud was out of reach, and both times seen: each
/// goes on from the one before. So does a backup that the user makes of what
/// waits already.
#[test]
fn several_that_waited_go_on_from_each_other() {
    for plays_on in [true, false] {
        println!("--- plays on: {plays_on}");
        let devices = Devices::new();
        let (a, b) = devices.at_level_90_again(Over::CsKnownToA);
        a.store.answers_only(0);
        a.plays("level 91", Saw::All);
        assert!(matches!(a.exits(), Outcome::Queued { .. }));
        if plays_on {
            a.plays("level 92", Saw::All);
            assert!(matches!(a.exits(), Outcome::Queued { .. }));
        } else {
            assert!(matches!(sync::backup_now(&a.ctx(), &a.game(), "mine").unwrap(), Outcome::Queued { .. }));
        }
        assert_eq!(a.waiting(), 2);
        assert!(a.store.is_back());
        assert!(matches!(a.sync_with(Resolution::Auto, Trigger::Passive), Outcome::UpToDate));
        assert_eq!((a.waiting(), a.newest().len(), a.newest()[0].0.as_str()), (0, 1, "A"));
        pulled(b.starts());
        assert_eq!((b.saved(), plays_on), (a.saved(), a.saved() == "level 92"));
    }
}

/// Somebody saw it go on from those saves while the cloud was out of reach,
/// and what came after that nobody saw, or it is an older version again, put
/// back while the game was open. That is what this device has by now, so it is
/// asked about like any other: whether it waits too or is only here yet, whoever
/// uploads what waits, and also when it was the same saves that waited.
#[test]
fn what_came_after_the_one_that_was_seen_counts_too() {
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum First {
        /// A session that was seen.
        Seen,
        /// Nothing was played: the user made a backup.
        Backup,
    }
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Then {
        /// The next one waits as well.
        Waits,
        /// So does another one in between, which was seen.
        WaitsAfterOneMore,
        /// It is only here, and uploaded together with what waits.
        IsHere,
        /// It is only here while another program uploads what waits.
        IsHereMeanwhile,
        /// Nobody can read what is here meanwhile: where the saves are was
        /// taken out of the game's settings.
        CantBeRead,
    }
    let all = [First::Seen, First::Backup]
        .into_iter()
        .flat_map(|first| [Then::Waits, Then::WaitsAfterOneMore, Then::IsHere, Then::IsHereMeanwhile, Then::CantBeRead].map(|then| (first, then)));
    for ((first, then), put_back) in all.flat_map(|one| [(one, false), (one, true)]) {
        println!("--- {first:?}, then {then:?}, put back: {put_back}");
        let devices = Devices::new();
        let (a, b) = devices.at_level_90_again(Over::CsKnownToA);
        let of_b = b.newest()[0].1.clone();
        a.store.answers_only(0);
        match first {
            First::Seen => {
                a.plays("level 91", Saw::All);
                assert!(matches!(a.exits(), Outcome::Queued { .. }));
            }
            First::Backup => {
                assert!(matches!(sync::backup_now(&a.ctx(), &a.game(), "mine").unwrap(), Outcome::Queued { .. }));
            }
        }
        if then == Then::WaitsAfterOneMore {
            a.plays("level 92", Saw::All);
            assert!(matches!(a.exits(), Outcome::Queued { .. }));
        }
        let text = if put_back {
            a.plays("level 40", Saw::All);
            "level 40"
        } else {
            a.has_no_saves();
            a.plays("level 1", Saw::Nothing);
            "level 1"
        };
        if matches!(then, Then::Waits | Then::WaitsAfterOneMore) {
            assert!(matches!(a.exits(), Outcome::Queued { .. }));
        }
        assert!(a.store.is_back());
        let upload = || assert!(sync::flush_pending(a.ctx().cloud().unwrap(), KEY).unwrap() > 0);
        match then {
            Then::IsHereMeanwhile => upload(),
            Then::CantBeRead => {
                let places = |set: Vec<String>| config::update(|c| Ok(std::mem::replace(&mut c.games[0].saves, set))).unwrap();
                let set = places(Vec::new());
                upload();
                places(set);
            }
            Then::Waits | Then::WaitsAfterOneMore | Then::IsHere => {}
        }

        let page = sync::check(&a.ctx(), &a.game());
        let Outcome::Conflict { cloud, who_changed, .. } = a.sync_with(Resolution::Auto, Trigger::Passive) else { panic!("not asked") };
        assert_eq!((&cloud.id, who_changed), (&of_b, WhoChanged::Unknown));
        assert_eq!((page.status, page.head.unwrap().id, page.who_changed), (Status::Conflict, of_b, Some(who_changed)));
        assert_eq!(a.waiting(), 0);
        assert!(!matches!(b.starts(), Outcome::Pulled { .. }));
        assert_eq!((a.saved().as_str(), b.saved().as_str()), (text, "level 90"));
    }
}

/// The user makes a backup while the cloud is out of reach. With the saves that
/// were synced last it is no progress (#380): it is kept beside the history,
/// and what B played meanwhile comes here without a question. With new ones it
/// is, and the user is asked.
#[test]
fn a_backup_made_while_the_cloud_is_out_of_reach() {
    for (played, paused) in [(false, false), (false, true), (true, false), (true, true)] {
        println!("--- played {played}, paused {paused}");
        let devices = Devices::new();
        let (a, b) = (devices.add("A"), devices.add("B"));
        a.save("level 1");
        uploaded(a.exits());
        pulled(b.starts());

        a.activate();
        if paused {
            pause::pause().unwrap();
        } else {
            a.store.answers_only(0);
        }
        if played {
            a.plays("level 2", Saw::All);
        }
        let Outcome::Queued { id, .. } = sync::backup_now(&a.ctx(), &a.game(), "mine").unwrap() else { panic!("not kept") };
        if paused {
            pause::resume().unwrap();
        } else {
            assert!(a.store.is_back());
        }
        b.plays("level 5", Saw::All);
        uploaded(b.exits());

        let out = a.starts();
        if played {
            assert!(matches!(out, Outcome::Conflict { who_changed: WhoChanged::Both, .. }), "{out:?}");
        } else {
            pulled(out);
            assert_eq!((a.saved().as_str(), a.newest().len()), ("level 5", 1));
            assert!(matches!(b.starts(), Outcome::UpToDate));
        }
        let list = a.ctx().cloud().unwrap().list_snapshots(KEY).unwrap();
        let mine: Vec<_> = list.iter().filter(|s| s.comment == "mine").map(|s| (&s.id, s.trigger, s.side)).collect();
        assert_eq!((mine, a.waiting()), (vec![(&id, Trigger::Manual, !played)], 0));
    }
}

/// It is uploaded while the game runs, by another program than the one that
/// watches it: the launch wrapper has a marker for that. Without one, nobody
/// is known to watch.
#[test]
fn uploaded_by_another_program_than_the_one_that_watches() {
    for watched in [true, false] {
        let devices = Devices::new();
        let (a, b) = devices.at_level_90_again(Over::CsKnownToA);
        let (game, since) = (a.game(), Utc::now());
        sync::note_start(&game, since);
        sync::note_looked(std::iter::empty());
        if watched {
            catchup::write_marker(&catchup::marker_file(KEY), "playing", Some(&Sitting::new(since))).unwrap();
        }
        a.save("half way");
        let done_writing = Terms { quiet: Duration::ZERO, largest: u64::MAX };
        let kept = sync::checkpoint(&a.ctx(), &game, done_writing, None).unwrap().kept;
        assert_eq!(kept, if watched { Kept::Uploaded } else { Kept::Held });
        // It ends, and its last part goes on from the first.
        a.save("to the end");
        if watched {
            sync::note_end(&game, &Sitting::new(since));
        }
        let asked = matches!(a.exits(), Outcome::Conflict { .. });
        assert_eq!((asked, a.newest()[0].0.as_str()), (!watched, if watched { "A" } else { "B" }));
        assert_eq!(matches!(b.starts(), Outcome::Pulled { .. }), watched);
    }
}

/// Nobody made anything newest again: a session nobody saw goes on from what
/// was synced last, as ever. This is every session of a device that has just
/// been updated, or on which the game isn't started through a program that
/// watches. The sync before playing is enough to be at the copy, too.
#[test]
fn a_session_nobody_saw_is_no_question_by_itself() {
    let devices = Devices::new();
    let a = devices.add("A");
    for level in ["level 1", "level 2", "level 3"] {
        a.plays(level, Saw::Nothing);
        uploaded(a.exits());
        assert_eq!((state::game(KEY).watched, a.newest().len()), (None, 1));
    }
    drop(devices);

    let devices = Devices::new();
    let (a, b) = devices.at_level_90_again(Over::TheirOwn);
    assert!(matches!(a.starts(), Outcome::UpToDate));
    a.plays("level 91", Saw::Nothing);
    uploaded(a.exits());
    pulled(b.starts());
    assert_eq!(b.saved(), "level 91");
}

/// A was at its own version or at B's when it was updated. What is noted since
/// then isn't there, and nobody is asked for that where it goes on from that
/// version, seen or not. Where that was made the newest again meanwhile nothing
/// here can tell what came up since, and the user is asked once.
#[test]
fn a_device_that_was_just_updated() {
    for (at_bs, again, saw) in
        [(false, false, Saw::All), (false, false, Saw::Nothing), (true, false, Saw::Nothing), (false, true, Saw::All), (true, true, Saw::All)]
    {
        println!("--- at B's {at_bs}, made newest again {again}, saw {saw:?}");
        let devices = Devices::new();
        let (a, b) = (devices.add("A"), devices.add("B"));
        a.save("level 40");
        uploaded(a.exits());
        pulled(b.starts());
        if at_bs {
            b.plays("level 90", Saw::All);
            uploaded(b.exits());
            pulled(a.starts());
        } else {
            a.save("level 90");
            uploaded(a.exits());
            pulled(b.starts());
        }
        a.was_just_updated();
        if again {
            let level_90 = b.newest()[0].1.clone();
            b.plays("level 95", Saw::All);
            uploaded(b.exits());
            uploaded(b.restores(&level_90));
        }
        a.plays("level 91", saw);
        if again {
            asked(a.exits());
            uploaded(a.sync_with(Resolution::UseLocal(None), Trigger::SyncNow));
        } else {
            uploaded(a.exits());
        }
        assert_eq!(a.newest().len(), 1);
        pulled(b.starts());
        assert!(matches!(a.starts(), Outcome::UpToDate));
        assert!(!state::game(KEY).there.is_unknown());
    }
}

/// D looked at the cloud before anybody used it, and takes it for one of 0.6 for some
/// hours. Three other devices have a newest version each by then. What its user picks
/// one after the other goes up before the next question all the same, and each counts
/// on the one before: nobody is asked again.
#[test]
fn what_was_picked_one_after_the_other_is_settled() {
    for (keeps_the_last, plays) in [(false, false), (true, false), (false, true)] {
        println!("--- keeps the last {keeps_the_last}, plays {plays}");
        let devices = Devices::new();
        let d = devices.add("D");
        assert!(matches!(d.starts(), Outcome::NothingToSave));
        let others = ["A", "B", "C"].map(|name| devices.add(name));
        others[0].save("level 1");
        uploaded(others[0].exits());
        others[1..].iter().for_each(|o| drop(pulled(o.starts())));
        for (o, level) in others.iter().zip(["level 2", "level 3", "level 4"]) {
            o.plays(level, Saw::All);
            pause::pause().unwrap();
            assert!(matches!(o.exits(), Outcome::Queued { .. }));
            pause::resume().unwrap();
        }
        others.iter().for_each(|o| drop(o.exits()));
        assert_eq!(d.newest().len(), 3);

        let mut questions = 0;
        while let Outcome::Conflict { cloud, local_hash, .. } = d.starts() {
            questions += 1;
            let shown = Some(Seen { cloud: cloud.id, local: local_hash });
            if questions == 3 && keeps_the_last {
                uploaded(d.sync_with(Resolution::UseLocal(shown), Trigger::PreLaunch));
            } else {
                pulled(d.sync_with(Resolution::UseCloud(shown), Trigger::PreLaunch));
            }
        }
        assert_eq!((questions, d.waiting(), d.newest().len()), (3, 0, 1));
        if plays {
            d.plays("level 5", Saw::All);
            uploaded(d.exits());
        } else {
            assert!(matches!(d.exits(), Outcome::UpToDate));
        }
        assert_eq!((d.waiting(), d.newest().len(), d.newest()[0].0.as_str()), (0, 1, "D"));
        for o in &others {
            // One of them may have it already.
            assert!(matches!(o.starts(), Outcome::Pulled { .. } | Outcome::UpToDate));
            assert_eq!(o.saved(), d.saved());
        }
    }
}
