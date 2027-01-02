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
use ludonimbus_core::pause;
use ludonimbus_core::played::Sitting;
use ludonimbus_core::snapshot::Trigger;
use ludonimbus_core::sync::{self, Ctx, Kept, LineChoice, Outcome, Resolution, Seen, Status, Terms, WhoChanged};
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
        match self.answers.lock().unwrap().as_mut() {
            Some(0) => return Err(Unavailable("out of reach".into()).into()),
            Some(n) => *n -= 1,
            None => {}
        }
        Ok(())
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

    /// A second folder of saves, where there is one.
    fn more(&self) -> PathBuf {
        self.save.parent().unwrap().with_extension("more")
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

    /// The same while syncing is paused here: the version waits, also once it is
    /// on again.
    fn exits_paused(&self) {
        self.activate();
        pause::pause().unwrap();
        let out = self.exits();
        assert!(matches!(out, Outcome::Queued { .. }), "{out:?}");
        pause::resume().unwrap();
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
    /// What they had played next to it, and nobody saw how theirs came to be level 90:
    /// they put the file back, or chose it in a question of Steam's.
    TheirOwnByHand,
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
                saves: vec!["{data}/**".into(), "{more}/**".into()],
                roots: [("data", d.save.parent().unwrap()), ("more", &d.more())].map(|(at, dir)| (at.into(), dir.to_string_lossy().into_owned())).into(),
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
        let c = matches!(over, Over::Cs | Over::CsKnownToA).then(|| self.add("C"));
        for d in c.iter().chain((over == Over::TheirOwnByHand).then_some(&b)) {
            pulled(d.starts());
        }
        a.save("level 90");
        let first = uploaded(a.exits());
        if let Some(c) = c {
            c.plays("level 50", Saw::All);
            c.exits_paused();
            asked(c.exits());
            assert_eq!(b.newest().len(), 2);
            if over == Over::CsKnownToA {
                asked(a.sync_with(Resolution::Auto, Trigger::Passive));
            }
            b.has_the_first_of_two(&first);
        } else if over == Over::TheirOwnByHand {
            b.plays("level 50", Saw::All);
            b.exits_paused();
            asked(b.exits());
            b.save("level 90");
            asked(b.starts());
            uploaded(b.sync_with(Resolution::UseLocal(None), Trigger::PreLaunch));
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

    /// Both got to the same level 90, A while the cloud was out of reach: that is the
    /// newest version twice. Each has a world in a second folder.
    fn at_level_90_twice(&self) -> (Device, Device) {
        let (a, b) = (self.add("A"), self.add("B"));
        for d in [&a, &b] {
            d.save("level 90");
            fs::create_dir_all(d.more()).unwrap();
            fs::write(d.more().join("world.dat"), "world").unwrap();
        }
        a.exits_paused();
        uploaded(b.exits());
        assert!(matches!(a.exits(), Outcome::UpToDate));
        assert_eq!(a.newest().len(), 2);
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
        Way::Paused => a.exits_paused(),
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

/// A plays, and what B made newest again is what it was at. Where that was seen
/// to go on from those saves, and the cloud never had what came of it, nobody is asked
/// and B gets it: that a device slept meanwhile changes nothing, only the game changes
/// these saves. Anywhere else A's user is asked, whichever way the version got into
/// the cloud, and nothing is replaced until they chose.
#[test]
fn played_from_saves_that_are_newest_again() {
    // The saves were gone and the game begun anew, seen from the start or not;
    // or they were there, and nobody can say what came of them.
    let anew = [(true, Saw::Nothing), (true, Saw::All)];
    let others = [Saw::Nothing, Saw::NoStart, Saw::NoEnd, Saw::OthersCameSince].map(|saw| (false, saw));
    let here = anew.into_iter().chain(others).map(|(gone, saw)| (Over::CsKnownToA, gone, saw, "level 1"));
    // Or all was seen, but not how B came to have those again.
    let by_hand = [(Over::TheirOwnByHand, false, Saw::All, "level 92")];
    // Or somebody put A's older saves back while the game was open, or the very
    // ones of C that B's user gave up. The programs saw only the start and the end.
    let put_back = ["level 40", "level 50"].map(|text| (Over::CsKnownToA, false, Saw::All, text));
    let asks = here.chain(by_hand).chain(put_back).map(|row| (row, true));
    let goes_on = [
        (Over::CsKnownToA, false, Saw::All, "level 91"),
        (Over::CsKnownToA, false, Saw::Slept, "level 91"),
        (Over::TheirOwn, false, Saw::All, "level 1"),
        (Over::Cs, false, Saw::All, "level 1"),
    ];
    for ((over, gone, saw, text), is_asked) in asks.chain(goes_on.map(|row| (row, false))) {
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
            if (saw, way) == (Saw::NoEnd, Way::AtOnce) {
                // Nor does it go up while the game runs, as far as anybody knows.
                let done_writing = Terms { quiet: Duration::ZERO, largest: u64::MAX };
                assert_eq!(sync::checkpoint(&a.ctx(), &a.game(), done_writing, None).unwrap().kept, Kept::Held);
            }
            let page = sync::check(&a.ctx(), &a.game()).status;
            let Some(out) = ends(&a, way) else { break };
            if !is_asked {
                assert_eq!(page, Status::LocalChanged);
                assert!(matches!(out, Outcome::Uploaded { .. } | Outcome::UpToDate), "{out:?}");
                assert_eq!(a.newest().iter().map(|(by, _)| by.as_str()).collect::<Vec<_>>(), ["A"]);
                pulled(b.starts());
                assert_eq!(b.saved(), text);
                continue;
            }

            let Outcome::Conflict { cloud, local_hash, who_changed, older_app: None, .. } = out else { panic!("{out:?}") };
            // Also when these look like an older version and are in the cloud by then:
            // for all anybody knows they were played here. Only that they were gone is known,
            // where that was seen.
            let why = if gone && saw == Saw::All { WhoChanged::Anew } else { WhoChanged::Unknown };
            assert_eq!((&cloud.id, who_changed), (&of_b, why));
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

/// A's progress gets to another device without Ludonimbus before it is in the
/// cloud (a memory card, a USB stick). The user doesn't want it there and goes
/// back to level 90, whichever way. Where that made a version, A doesn't bring it back
/// to them unasked, also when it was played on since: its user has to say which one it
/// is. Where level 90 was still newest and is the very version A is at, the cloud says
/// nothing of it, and A goes on from there as from any.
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
            GivesUp::Restored | GivesUp::ItsOwn => drop(pulled(c.restores(&again))),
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
        // C has nothing else to say or to ask about.
        assert!(matches!(c.starts(), Outcome::UpToDate));

        if played_on {
            a.plays("level 92", Saw::All);
        }
        let out = a.exits();
        if matches!(gives_up, GivesUp::Asked | GivesUp::Restored | GivesUp::ItsOwn) {
            assert_eq!(of_c, again, "nothing new came to the cloud");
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

/// Saves are moved from one device to another by hand (a memory card, a USB stick), and
/// back. Who was given others never has those replaced unasked by what was played on from
/// the ones that were moved, or looks just like them, whatever a program saw: with the
/// game open it looks as if they had been played there.
#[test]
fn saves_moved_by_hand_dont_go_over_what_was_chosen() {
    // B's level 50 gets to A while the cloud is out of reach, and then what A had comes
    // back, or A plays on from it. All of that waits. B keeps level 50.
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

        let by_hand = |text: &str| {
            if !open {
                a.save(text);
            }
            a.plays(text, Saw::All);
            a.exits_paused();
        };
        if back == Back::ToItsOwn {
            a.plays("level 45", Saw::All);
            a.exits_paused();
        }
        by_hand("level 50");
        match back {
            Back::ToWhatWasSynced => by_hand("level 40"),
            Back::ToItsOwn => by_hand("level 45"),
            Back::No => {
                a.plays("level 60", Saw::All);
                a.exits_paused();
            }
        }
        asked(a.exits());
        assert_eq!(a.waiting(), 0);
        assert!(!matches!(b.starts(), Outcome::Pulled { .. }));
        assert_eq!(b.saved(), "level 50");
    }

    // C plays on from level 90 without the cloud. That gets to B, and isn't wanted there:
    // somebody puts level 90 on B. It is next to A's version then, with the same saves.
    // Who was at A's goes on from that one, as the cloud never had level 91. Anywhere else
    // nobody can tell: C knows only the saves it began with, or somebody took one of the
    // two since.
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum B {
        /// Had nothing yet.
        New,
        /// Was at an older version.
        Behind,
        /// Played its own, and nobody chose yet.
        Asked,
    }
    for (b_is, synced, chosen) in [(B::New, true, false), (B::New, false, true), (B::Behind, true, true), (B::Behind, false, false), (B::Asked, true, false)] {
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

        b.save("level 91");
        b.save("level 90");
        b.exits_paused();
        b.exits();
        assert_eq!((b.waiting(), c.newest().len()), (0, 2));
        if chosen {
            let d = devices.add("D");
            d.save("level 10");
            d.exits_paused();
            pulled(d.takes_the_clouds());
            assert_eq!((c.newest().len(), c.newest()[0].0.as_str()), (1, "D"));
        }

        if synced && !chosen {
            uploaded(c.exits());
            pulled(b.starts());
            assert_eq!((b.saved().as_str(), b.newest().len()), ("level 91", 1));
        } else {
            asked(c.exits());
            assert!(!matches!(b.starts(), Outcome::Pulled { .. }));
            assert_eq!(b.saved(), "level 90");
        }
    }

    // D's level 60 gets to A with the game open there. D uploads it later, and it goes on
    // from D's level 50, which A never had and B's user gave up.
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

        d.plays("level 60", Saw::Nothing);
        d.exits_paused();
        for text in before.into_iter().chain(["level 60"]).chain(after) {
            a.plays(text, Saw::All);
            a.exits_paused();
        }
        pulled(b.starts());
        uploaded(b.restores(&first));
        for back in [&d, &a] {
            asked(back.exits());
            assert_eq!(back.waiting(), 0);
        }
        assert_eq!(a.saved(), after.unwrap_or("level 60"));
        assert!(!matches!(b.starts(), Outcome::Pulled { .. }));
        assert_eq!(b.saved(), "level 40");
    }

    // A's level 50 gets to C, which uploads it, and then others on top of that. A still has
    // it. The newest version went on from the very same, and yet nobody asked A's user:
    // they never synced, or played that without the cloud.
    for synced in [false, true] {
        println!("--- A was synced {synced}");
        let devices = Devices::new();
        let (a, b, c) = (devices.add("A"), devices.add("B"), devices.add("C"));
        if synced {
            b.save("level 40");
            uploaded(b.exits());
            pulled(a.starts());
        }
        a.plays("level 50", Saw::All);
        a.exits_paused();
        c.save("level 50");
        if synced {
            asked(c.exits());
            uploaded(c.sync_with(Resolution::UseLocal(None), Trigger::AutoExit));
        } else {
            uploaded(c.exits());
        }
        c.save("level 45");
        uploaded(c.exits());

        let shown = asked(a.starts());
        assert_eq!((sync::check(&a.ctx(), &a.game()).status, a.saved().as_str()), (Status::Conflict, "level 50"));
        // One answer ends it.
        a.sync_with(Resolution::UseCloud(Some(shown)), Trigger::PreLaunch);
        assert!(matches!(a.starts(), Outcome::UpToDate), "{:?}", a.newest());
    }
}

/// One question is enough, also where the same comes back day after day.
#[test]
fn nobody_is_asked_every_day() {
    // A game whose saves are one of two again and again, and B still has 1.1.1. A's user
    // took B's once, and isn't asked whenever those saves are back.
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
    pulled(a.takes_the_clouds());
    b.plays("in a run", Saw::Nothing);
    b.exits_paused();
    assert!(matches!(b.exits(), Outcome::UpToDate));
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
    assert_eq!(asked, 0);
    drop(devices);

    // A handheld is only played away from home, and sleeps in the middle of every
    // session. In the evening it is online for a moment, and somebody looks at the
    // game on the PC, where it was played once at first. That is one question, and
    // they take the handheld's. What is played on the next days goes on from that.
    let devices = Devices::new();
    let (deck, pc) = (devices.add("Deck"), devices.add("PC"));
    pc.plays("on the PC", Saw::All);
    uploaded(pc.exits());
    let mut asked = Vec::new();
    for day in 1..=7 {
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

/// Somebody saw A go on from those saves while the cloud was out of reach. Where
/// all that came after was seen too, each goes on from the one before, and so does a
/// backup of what waits already. Where it wasn't, or it is an older version again, put
/// back while the game was open, or the game may have begun anew in a folder that was
/// gone, it is asked about like any other: whether it waits too or is only here yet,
/// whoever uploads what waits, and also when it was the same saves that waited.
#[test]
fn what_was_played_while_the_cloud_was_out_of_reach() {
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum First {
        /// A session that was seen.
        Seen,
        /// Nothing was played: the user made a backup.
        Backup,
        /// Nor is there anything that waits. Both had the same saves, and A's second
        /// folder was gone when the next session began. All of that one was seen.
        Twice,
    }
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Then {
        /// The next one was seen, or it is a backup.
        AllSeen,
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
    use {First::*, Then::*};
    let rows = [
        (Seen, AllSeen, false),
        (Seen, AllSeen, true),
        (Seen, Waits, false),
        (Seen, Waits, true),
        (Seen, WaitsAfterOneMore, false),
        (Seen, IsHere, true),
        (Seen, IsHereMeanwhile, false),
        (Seen, CantBeRead, false),
        (Backup, Waits, false),
        (Backup, IsHere, false),
        (Backup, IsHere, true),
        (Backup, IsHereMeanwhile, true),
        (Twice, Waits, false),
    ];
    for (first, then, put_back) in rows {
        println!("--- {first:?}, then {then:?}, put back: {put_back}");
        let devices = Devices::new();
        let (a, b) = if first == Twice { devices.at_level_90_twice() } else { devices.at_level_90_again(Over::CsKnownToA) };
        // Both of them had the same saves there. A goes on from neither.
        let (from, why) = if first == Twice { ("A", WhoChanged::Anew) } else { ("B", WhoChanged::Unknown) };
        let from = b.newest().into_iter().find(|(by, _)| by == from).unwrap().1;
        a.store.answers_only(0);
        match first {
            Seen => {
                a.plays("level 91", Saw::All);
                assert!(matches!(a.exits(), Outcome::Queued { .. }));
            }
            Backup => {
                assert!(matches!(sync::backup_now(&a.ctx(), &a.game(), "mine").unwrap(), Outcome::Queued { .. }));
            }
            Twice => fs::remove_dir_all(a.more()).unwrap(),
        }
        if then == AllSeen {
            if put_back {
                assert!(matches!(sync::backup_now(&a.ctx(), &a.game(), "mine").unwrap(), Outcome::Queued { .. }));
            } else {
                a.plays("level 92", Saw::All);
                assert!(matches!(a.exits(), Outcome::Queued { .. }));
            }
            assert_eq!(a.waiting(), 2);
            assert!(a.store.is_back());
            assert!(matches!(a.sync_with(Resolution::Auto, Trigger::Passive), Outcome::UpToDate));
            assert_eq!((a.waiting(), a.newest().len(), a.newest()[0].0.as_str()), (0, 1, "A"));
            pulled(b.starts());
            assert_eq!((a.saved().as_str(), b.saved()), (if put_back { "level 91" } else { "level 92" }, a.saved()));
            continue;
        }
        if then == WaitsAfterOneMore {
            a.plays("level 92", Saw::All);
            assert!(matches!(a.exits(), Outcome::Queued { .. }));
        }
        let text = if put_back {
            a.plays("level 40", Saw::All);
            "level 40"
        } else if first == Twice {
            let since = Utc::now();
            sync::note_start(&a.game(), since);
            a.save("level 1");
            fs::create_dir_all(a.more()).unwrap();
            fs::write(a.more().join("world.dat"), "a new world").unwrap();
            sync::note_end(&a.game(), &Sitting::new(since));
            "level 1"
        } else {
            a.has_no_saves();
            a.plays("level 1", Saw::Nothing);
            "level 1"
        };
        if matches!(then, Waits | WaitsAfterOneMore) {
            assert!(matches!(a.exits(), Outcome::Queued { .. }));
        }
        assert!(a.store.is_back());
        let upload = || assert!(sync::flush_pending(a.ctx().cloud().unwrap(), KEY).unwrap() > 0);
        match then {
            IsHereMeanwhile => upload(),
            CantBeRead => {
                let places = |set: Vec<String>| config::update(|c| Ok(std::mem::replace(&mut c.games[0].saves, set))).unwrap();
                let set = places(Vec::new());
                upload();
                places(set);
            }
            AllSeen | Waits | WaitsAfterOneMore | IsHere => {}
        }

        let page = sync::check(&a.ctx(), &a.game());
        let Outcome::Conflict { cloud, who_changed, .. } = a.sync_with(Resolution::Auto, Trigger::Passive) else { panic!("not asked") };
        assert_eq!((&cloud.id, who_changed), (&from, why));
        assert_eq!((page.status, page.head.unwrap().id, page.who_changed), (Status::Conflict, from, Some(who_changed)));
        assert_eq!(a.waiting(), 0);
        assert!(!matches!(b.starts(), Outcome::Pulled { .. }));
        assert_eq!((a.saved().as_str(), b.saved().as_str()), (text, "level 90"));
    }

    // A backup of what was synced last is no progress: what B played comes here. One of
    // new saves is, and its user is asked.
    for played in [false, true] {
        println!("--- a backup, played {played}");
        let devices = Devices::new();
        let (a, b) = (devices.add("A"), devices.add("B"));
        a.save("level 1");
        uploaded(a.exits());
        pulled(b.starts());
        a.store.answers_only(0);
        if played {
            a.plays("level 2", Saw::All);
        }
        assert!(matches!(sync::backup_now(&a.ctx(), &a.game(), "mine").unwrap(), Outcome::Queued { .. }));
        assert!(a.store.is_back());
        b.plays("level 5", Saw::All);
        uploaded(b.exits());
        let out = a.starts();
        assert_eq!(matches!(out, Outcome::Conflict { who_changed: WhoChanged::Both, .. }), played, "{out:?}");
        assert_eq!((a.saved().as_str(), a.waiting()), (if played { "level 2" } else { "level 5" }, 0));
    }

    // A looked at a cloud that was still empty, and takes it for one of 0.6 for some
    // hours. What waits goes up before the game starts all the same: until then its user
    // can't be asked about it, nor get it back.
    let devices = Devices::new();
    let (a, b) = (devices.add("A"), devices.add("B"));
    sync::check(&a.ctx(), &a.game());
    a.store.answers_only(0);
    a.plays("level 5", Saw::All);
    assert!(matches!(a.exits(), Outcome::Queued { .. }));
    assert!(a.store.is_back());
    b.save("level 1");
    uploaded(b.exits());
    a.save("level 1"); // by hand
    pulled(a.takes_the_clouds());
    assert_eq!((a.saved().as_str(), a.waiting()), ("level 5", 0));
}
