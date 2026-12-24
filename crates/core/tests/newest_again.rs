//! Another device made what this one synced last the newest version again: its
//! user went back to those saves, or chose them between two. What is here takes
//! the place of that only where a program saw the game go on from these very
//! saves. They may have been gone and the game begun anew, or other ones may
//! have come: nobody can tell then, and the user is asked. So they are when what
//! was given up for it may be the very progress that is here, which got there
//! without Ludonimbus. Whether a version went up at once or had to wait makes no
//! difference.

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
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

const KEY: &str = "tale";

/// The cloud of all devices. It can go out of reach.
#[derive(Clone, Default)]
struct Shared {
    inner: Arc<Memory>,
    /// How many requests it still answers until then. `None`: all of them.
    answers: Arc<Mutex<Option<usize>>>,
}

impl Shared {
    fn answers_only(&self, n: usize) {
        *self.answers.lock().unwrap() = Some(n);
    }

    /// In reach again. Whether it had to turn a request down.
    fn is_back(&self) -> bool {
        self.answers.lock().unwrap().take() == Some(0)
    }

    fn ask(&self) -> Result<()> {
        match self.answers.lock().unwrap().as_mut() {
            Some(0) => Err(Unavailable("out of reach".into()).into()),
            Some(n) => {
                *n -= 1;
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
        for new in ["lastSyncedBy", "lastSyncedKnows", "lastSyncedLine", "watched", "wasSteams", "published"] {
            game.remove(new);
        }
        fs::write(file, noted.to_string()).unwrap();
        assert!(state::game(KEY).last_synced_line.is_empty());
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

    /// A is at its level 90. Then that is the newest version again, made by B:
    /// its user played on from there and went back to it, or (`chosen`) had never
    /// played and picked it over what C played meanwhile. A doesn't know yet.
    /// `saw` is what the programs there saw of what was given up for it.
    fn at_level_90_again(&self, chosen: bool, saw: Saw) -> (Device, Device) {
        let (a, b) = (self.add("A"), self.add("B"));
        a.save("level 40");
        uploaded(a.exits());
        let c = chosen.then(|| self.add("C"));
        if let Some(c) = &c {
            pulled(c.starts());
        }
        a.save("level 90");
        let first = uploaded(a.exits());
        if let Some(c) = c {
            c.plays("level 50", saw);
            pause::pause().unwrap();
            assert!(matches!(c.exits(), Outcome::Queued { .. }));
            pause::resume().unwrap();
            assert!(matches!(c.exits(), Outcome::Conflict { .. }));
            assert_eq!(b.newest().len(), 2);
            b.has_the_first_of_two(&first);
        } else {
            pulled(b.starts());
            b.plays("level 95", saw);
            uploaded(b.exits());
            let ctx = b.ctx();
            uploaded(sync::restore(&ctx, &b.game(), &first).unwrap());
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
        let seen = |out: Outcome| match out {
            Outcome::Conflict { cloud, local_hash, .. } => Seen { cloud: cloud.id, local: local_hash },
            other => panic!("expected a question, got {other:?}"),
        };
        let mut shown = seen(self.starts());
        if shown.cloud != id {
            // Not that one: the game starts with it, and is asked again.
            pulled(self.sync_with(Resolution::UseCloud(Some(shown)), Trigger::PreLaunch));
            shown = seen(self.starts());
            pulled(self.sync_with(Resolution::UseCloud(Some(shown)), Trigger::PreLaunch));
        } else {
            pulled(self.sync_with(Resolution::UseCloud(Some(shown)), Trigger::PreLaunch));
            shown = seen(self.starts());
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
fn asked_where_nobody_saw_it_go_on_from_there() {
    // The saves were gone and the game begun anew, seen from the start or not;
    // or they were there, and nobody can say what came of them. Or all was
    // seen here, but not what was given up for it: that may be this.
    let anew = [(true, Saw::Nothing), (true, Saw::All)];
    let others = [Saw::Nothing, Saw::NoStart, Saw::NoEnd, Saw::OthersCameSince].map(|saw| (false, saw));
    let here = anew.into_iter().chain(others).map(|(gone, saw)| (gone, saw, Saw::All)).chain([(false, Saw::All, Saw::Nothing)]);
    for (chosen, (gone, saw, saw_there)) in [false, true].into_iter().flat_map(|c| here.clone().map(move |s| (c, s))) {
        let ways = [Way::AtOnce, Way::Paused].into_iter().chain((0..).map(Way::Away));
        for (n, way) in ways.enumerate() {
            let devices = Devices::new();
            let (a, b) = devices.at_level_90_again(chosen, saw_there);
            let of_b = b.newest()[0].1.clone();
            if gone {
                a.has_no_saves();
            }
            a.plays("level 1", saw);
            println!("--- chosen {chosen}, gone {gone}, saw {saw:?}, there {saw_there:?}, {way:?}");
            let Some(out) = ends(&a, way) else { break };

            let Outcome::Conflict { cloud, local_hash, who_changed, older_app: None, .. } = out else { panic!("{out:?}") };
            assert_eq!((&cloud.id, who_changed), (&of_b, WhoChanged::Unknown));
            let page = sync::check(&a.ctx(), &a.game());
            assert_eq!((page.status, page.head.unwrap().id, page.who_changed), (Status::Conflict, of_b.clone(), Some(who_changed)));
            assert!(a.newest().iter().any(|(_, id)| *id == of_b), "{:?}", a.newest());
            assert!(!matches!(b.starts(), Outcome::Pulled { .. }));
            assert_eq!((a.saved().as_str(), b.saved().as_str()), ("level 1", "level 90"));

            // What the user picks is what both have then.
            let shown = Some(Seen { cloud: cloud.id, local: local_hash });
            let picked = if n % 2 == 0 {
                uploaded(a.sync_with(Resolution::UseLocal(shown), Trigger::SyncNow));
                "level 1"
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

/// Seen to go on from the saves that are newest again, it goes on from that
/// version: nobody is asked, and B gets it. That a device slept meanwhile
/// changes nothing: only the game changes these saves.
#[test]
fn not_asked_where_it_was_seen_to() {
    for (chosen, saw) in [false, true].into_iter().flat_map(|c| [(c, Saw::All), (c, Saw::Slept)]) {
        for way in [Way::AtOnce, Way::Paused].into_iter().chain((0..).map(Way::Away)) {
            let devices = Devices::new();
            let (a, b) = devices.at_level_90_again(chosen, saw);
            a.plays("level 91", saw);
            assert_eq!(sync::check(&a.ctx(), &a.game()).status, Status::LocalChanged);
            println!("--- chosen {chosen}, saw {saw:?}, {way:?}");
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
        let (a, b) = devices.at_level_90_again(false, Saw::All);
        let c = devices.add("C");
        pulled(c.starts());
        let again = c.newest()[0].1.clone();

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
                uploaded(sync::restore(&c.ctx(), &c.game(), &again).unwrap());
            }
            GivesUp::Asked => {
                // B goes back to level 90 once more.
                b.plays("level 96", Saw::All);
                uploaded(b.exits());
                uploaded(sync::restore(&b.ctx(), &b.game(), &again).unwrap());
                let Outcome::Conflict { cloud, local_hash, .. } = c.starts() else { panic!("not asked") };
                pulled(c.sync_with(Resolution::UseCloud(Some(Seen { cloud: cloud.id, local: local_hash })), Trigger::PreLaunch));
            }
            GivesUp::Restored | GivesUp::ItsOwn => {
                let out = sync::restore(&c.ctx(), &c.game(), &again).unwrap();
                assert_eq!(matches!(out, Outcome::Uploaded { .. }), gives_up == GivesUp::Restored, "{out:?}");
            }
            GivesUp::Imported => {
                let level_90 = || {
                    c.save("level 90");
                    Ok(())
                };
                uploaded(sync::apply_external(&c.ctx(), &c.game(), "a file", None, level_90).unwrap());
            }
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
            let Outcome::Conflict { cloud, .. } = out else { panic!("brought back unasked: {out:?}") };
            assert_eq!(cloud.id, of_c);
            assert!(!matches!(c.starts(), Outcome::Pulled { .. }));
            // Theirs after all: that ends it.
            uploaded(a.sync_with(Resolution::UseLocal(None), Trigger::SyncNow));
            pulled(c.starts());
        }
        assert_eq!((c.saved(), c.newest().len()), (a.saved(), 1));
        assert!(!matches!(b.starts(), Outcome::Conflict { .. }));
    }
}

/// Nobody can tell where what C uploaded was played. A's user goes back to level
/// 90 over it and plays on from there before the next sync. So does B's, over
/// something else as well. What was there when A went back can't be what is
/// played on A since then: nobody is asked.
#[test]
fn what_was_given_up_here_isnt_what_is_played_here_since() {
    let devices = Devices::new();
    let (a, b, c) = (devices.add("A"), devices.add("B"), devices.add("C"));
    a.save("level 90");
    let first = uploaded(a.exits());
    pulled(b.starts());
    pulled(c.starts());
    assert!(matches!(a.starts(), Outcome::UpToDate));
    c.plays("level 91", Saw::Nothing);
    uploaded(c.exits());
    uploaded(sync::restore(&a.ctx(), &a.game(), &first).unwrap());

    b.starts();
    b.plays("level 95", Saw::All);
    uploaded(b.exits());
    uploaded(sync::restore(&b.ctx(), &b.game(), &first).unwrap());

    a.plays("level 92", Saw::All);
    uploaded(a.exits());
    pulled(b.starts());
    assert_eq!((b.saved().as_str(), b.newest().len()), ("level 92", 1));
}

/// B's user played on from level 90 and went back to it. Whether a program saw
/// what they gave up being played is said however that got into the cloud.
#[test]
fn what_was_given_up_had_waited_for_the_cloud() {
    for saw in [Saw::All, Saw::Nothing] {
        for way in [Way::AtOnce, Way::Paused].into_iter().chain((0..).map(Way::Away)) {
            println!("--- saw {saw:?}, {way:?}");
            let devices = Devices::new();
            let (a, b) = (devices.add("A"), devices.add("B"));
            a.save("level 90");
            let first = uploaded(a.exits());
            pulled(b.starts());
            b.plays("level 95", saw);
            let Some(out) = ends(&b, way) else { break };
            assert!(matches!(out, Outcome::Uploaded { .. } | Outcome::UpToDate), "{out:?}");
            uploaded(sync::restore(&b.ctx(), &b.game(), &first).unwrap());

            a.plays("level 91", Saw::All);
            let out = a.exits();
            match saw {
                Saw::All => drop(uploaded(out)),
                _ => assert!(matches!(out, Outcome::Conflict { .. }), "{out:?}"),
            }
        }
    }
}

/// The same, and it was uploaded a few times while it was played, too. Only the
/// last one stays in the cloud, and says for those before it as well whether a
/// program saw all of it.
#[test]
fn what_was_given_up_had_been_uploaded_while_it_was_played() {
    for saw_it_begin in [true, false] {
        let devices = Devices::new();
        let (a, b) = (devices.add("A"), devices.add("B"));
        a.save("level 90");
        let first = uploaded(a.exits());
        pulled(b.starts());

        if !saw_it_begin {
            b.save("level 91");
        }
        let (game, sitting) = (b.game(), Sitting::new(Utc::now()));
        sync::note_start(&game, sitting.since);
        for level in ["level 92", "level 93"] {
            b.save(level);
            let done_writing = Terms { quiet: Duration::ZERO, largest: u64::MAX };
            assert_eq!(sync::checkpoint(&b.ctx(), &game, done_writing, None).unwrap().kept, Kept::Uploaded);
        }
        b.save("level 95");
        sync::note_end(&game, &sitting);
        let last = uploaded(b.exits());
        let left = b.ctx().cloud().unwrap().list_snapshots(KEY).unwrap();
        assert_eq!(left.into_iter().map(|s| s.id).collect::<Vec<_>>(), [first.clone(), last]);
        uploaded(sync::restore(&b.ctx(), &b.game(), &first).unwrap());

        a.plays("level 90 and a bit", Saw::All);
        let out = a.exits();
        match saw_it_begin {
            true => drop(uploaded(out)),
            false => assert!(matches!(out, Outcome::Conflict { .. }), "{out:?}"),
        }
    }
}

/// What B's user played on from level 90 was given up and then deleted. B's next
/// version still says whether a program saw it. Where another device went back to
/// level 90 nobody says so any more, and the user is asked.
#[test]
fn what_was_given_up_is_deleted() {
    for (saw, by_another, for_good) in [Saw::All, Saw::Nothing].into_iter().flat_map(|saw| [(saw, false, false), (saw, true, false), (saw, true, true)]) {
        println!("--- saw {saw:?}, by another device {by_another}, for good {for_good}");
        let devices = Devices::new();
        let (a, b, c) = (devices.add("A"), devices.add("B"), devices.add("C"));
        a.save("level 90");
        let first = uploaded(a.exits());
        pulled(b.starts());
        b.plays("level 95", saw);
        let given_up = uploaded(b.exits());
        pulled(c.starts());
        let who = if by_another { &c } else { &b };
        uploaded(sync::restore(&who.ctx(), &who.game(), &first).unwrap());
        sync::delete_snapshot(&who.ctx(), &who.game(), &given_up).unwrap();
        if for_good {
            sync::purge_deleted(&who.ctx(), &who.game(), &given_up).unwrap();
        }

        a.plays("level 91", Saw::All);
        let out = a.exits();
        match (saw, by_another) {
            (Saw::All, false) => drop(uploaded(out)),
            _ => assert!(matches!(out, Outcome::Conflict { who_changed: WhoChanged::Unknown, .. }), "{out:?}"),
        }
        assert_eq!(a.saved(), "level 91");
    }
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

/// Played twice while the cloud was out of reach, and both times seen: each
/// goes on from the one before. So does a backup that the user makes of what
/// waits already.
#[test]
fn several_that_waited_go_on_from_each_other() {
    for plays_on in [true, false] {
        println!("--- plays on: {plays_on}");
        let devices = Devices::new();
        let (a, b) = devices.at_level_90_again(false, Saw::All);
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
/// and what came after that nobody saw. That is what this device has by now,
/// so it is asked about like any other: whether it waits too or is only here
/// yet, whoever uploads what waits, and also when it was the same saves that
/// waited.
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
    for (first, then) in all {
        println!("--- {first:?}, then {then:?}");
        let devices = Devices::new();
        let (a, b) = devices.at_level_90_again(false, Saw::All);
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
        a.has_no_saves();
        a.plays("level 1", Saw::Nothing);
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
        assert_eq!((a.saved().as_str(), b.saved().as_str()), ("level 1", "level 90"));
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
        let (a, b) = devices.at_level_90_again(false, Saw::All);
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
    let (a, b) = devices.at_level_90_again(false, Saw::All);
    assert!(matches!(a.starts(), Outcome::UpToDate));
    a.plays("level 91", Saw::Nothing);
    uploaded(a.exits());
    pulled(b.starts());
    assert_eq!(b.saved(), "level 91");
}

/// A was at its own version or at B's when it was updated. What is noted since
/// then isn't there, and nobody is asked for that: neither where it goes on from
/// that version, seen or not, nor where that was made the newest again meanwhile
/// and a program saw it go on from there.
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
            uploaded(sync::restore(&b.ctx(), &b.game(), &level_90).unwrap());
        }
        a.plays("level 91", saw);
        uploaded(a.exits());
        assert_eq!(a.newest().len(), 1);
        pulled(b.starts());
        assert!(matches!(a.starts(), Outcome::UpToDate));
        assert!(!state::game(KEY).last_synced_line.is_empty());
    }
}

/// D looked at the cloud before anybody used it. For some hours it uploads
/// nothing there before a game starts, as one of the old format is upgraded
/// first. Three other devices have a newest version each by then: what its user
/// picks one after the other waits, and each counts on the one before. Once it
/// is all uploaded nobody is asked again.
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
                assert!(matches!(d.sync_with(Resolution::UseLocal(shown), Trigger::PreLaunch), Outcome::Queued { .. }));
            } else {
                pulled(d.sync_with(Resolution::UseCloud(shown), Trigger::PreLaunch));
            }
        }
        assert_eq!((questions, d.waiting(), d.newest().len()), (3, 2, 3));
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

/// D uploads nothing before a game starts, as above. What it played without the
/// cloud waits, and so does that its user kept it over what B had played: twice
/// the same saves. B's user goes back meanwhile to those that D played on from.
/// D was seen to, so that is nothing to ask about.
#[test]
fn what_waits_and_was_kept_over_another_goes_on_from_a_copy() {
    let devices = Devices::new();
    let (b, d) = (devices.add("B"), devices.add("D"));
    assert!(matches!(d.starts(), Outcome::NothingToSave));
    b.save("level 1");
    let first = uploaded(b.exits());
    pulled(d.starts());
    b.plays("level 2", Saw::All);
    uploaded(b.exits());
    d.store.answers_only(0);
    d.plays("level 5", Saw::All);
    assert!(matches!(d.exits(), Outcome::Queued { .. }));
    assert!(d.store.is_back());

    let Outcome::Conflict { cloud, local_hash, .. } = d.starts() else { panic!("not asked") };
    let shown = Some(Seen { cloud: cloud.id, local: local_hash });
    assert!(matches!(d.sync_with(Resolution::UseLocal(shown), Trigger::PreLaunch), Outcome::Queued { .. }));
    assert_eq!(d.waiting(), 2);
    let ctx = b.ctx();
    uploaded(sync::restore(&ctx, &b.game(), &first).unwrap());

    assert!(matches!(d.exits(), Outcome::UpToDate));
    assert_eq!((d.waiting(), d.newest().len(), d.newest()[0].0.as_str()), (0, 1, "D"));
    pulled(b.starts());
    assert_eq!(b.saved(), "level 5");
}
