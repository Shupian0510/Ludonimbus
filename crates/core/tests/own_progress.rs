//! Progress of this device's own that nobody has chosen about: its user played, or
//! began the game anew and left the cloud's saves where they are. Such progress may
//! look just like a version of the line, an older one or one of the newest. A game
//! that has little to save at first looks the same each time it is begun, and one
//! that saves at set places looks the same to whoever gets there. It is another one
//! all the same, and nothing takes its place until the user has chosen, on this
//! device or on another one that was shown it.
//!
//! Where nobody saw how the saves came to be, what they look like is all there is
//! to go by, as ever.

use chrono::Utc;
use ludonimbus_core::cloud::memory::Memory;
use ludonimbus_core::cloud::store::{Entry, Store};
use ludonimbus_core::cloud::Cloud;
use ludonimbus_core::config::{self, CloudConfig, GameEntry};
use ludonimbus_core::played::Sitting;
use ludonimbus_core::snapshot::Trigger;
use ludonimbus_core::sync::{self, Ctx, LineChoice, Outcome, Resolution, Seen, Status, WhoChanged};
use ludonimbus_core::{games, pause, state};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

const KEY: &str = "tale";

/// The cloud of all devices.
#[derive(Clone, Default)]
struct Shared(Arc<Memory>);

impl Store for Shared {
    fn kind(&self) -> &'static str {
        "memory"
    }
    fn label(&self) -> String {
        "shared".into()
    }
    fn check(&self) -> anyhow::Result<()> {
        self.0.check()
    }
    fn list(&self, dir: &str) -> anyhow::Result<Vec<Entry>> {
        self.0.list(dir)
    }
    fn read(&self, path: &str) -> anyhow::Result<Option<Vec<u8>>> {
        self.0.read(path)
    }
    fn download(&self, path: &str, dest: &Path) -> anyhow::Result<()> {
        self.0.download(path, dest)
    }
    fn write(&self, path: &str, data: &[u8]) -> anyhow::Result<()> {
        self.0.write(path, data)
    }
    fn upload(&self, path: &str, src: &Path) -> anyhow::Result<()> {
        self.0.upload(path, src)
    }
    fn remove(&self, path: &str) -> anyhow::Result<()> {
        self.0.remove(path)
    }
    fn cache_scope(&self) -> Option<String> {
        Some("own-progress".into())
    }
}

struct Device {
    home: PathBuf,
    save: PathBuf,
    store: Shared,
}

/// What the programs of a device see of a session.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Saw {
    /// From its start to its end.
    All,
    /// Only its start: whichever watched it was stopped in the middle.
    Start,
    Nothing,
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

    /// The same with nobody at the other end: syncing is paused on it.
    fn exits_paused(&self) {
        self.pauses();
        let out = self.exits();
        assert!(matches!(out, Outcome::Queued { .. } | Outcome::Offline { .. }), "{out:?}");
        self.goes_on();
    }

    fn pauses(&self) {
        self.activate();
        pause::pause().unwrap();
    }

    fn goes_on(&self) {
        self.activate();
        pause::resume().unwrap();
    }

    fn plays(&self, text: &str, saw: Saw) {
        let (game, since) = (self.game(), Utc::now());
        if saw != Saw::Nothing {
            sync::note_start(&game, since);
        }
        if !text.is_empty() {
            self.save(text);
        }
        match saw {
            Saw::All => sync::note_end(&game, &Sitting::new(since)),
            Saw::Start => sync::note_looked(std::iter::empty()),
            Saw::Nothing => {}
        }
    }

    /// The user starts it without any saves, and leaves the cloud's where they are.
    fn begins_anew(&self) {
        self.activate();
        sync::play_without(KEY).unwrap();
    }

    fn keeps_its_own(&self) -> Outcome {
        let shown = asked(&self.sync_with(Resolution::Auto, Trigger::SyncNow));
        self.sync_with(Resolution::UseLocal(Some(shown)), Trigger::SyncNow)
    }

    fn takes_the_clouds(&self) -> Outcome {
        let shown = asked(&self.sync_with(Resolution::Auto, Trigger::SyncNow));
        self.sync_with(Resolution::UseCloud(Some(shown)), Trigger::SyncNow)
    }

    /// It syncs on a line of its own from here on, or with the others again.
    fn goes_to(&self, line: LineChoice) -> Outcome {
        let ctx = self.ctx();
        sync::use_line(&ctx, &ctx.game(KEY).unwrap(), line).unwrap()
    }

    /// The game leaves the library, and is added again.
    fn is_removed_and_added(&self) {
        let game = self.game();
        games::remove(KEY).unwrap();
        config::update(|c| {
            c.games.push(game);
            Ok(())
        })
        .unwrap();
    }

    /// What is noted on this device, as written.
    fn state(&self) -> serde_json::Value {
        serde_json::from_slice(&fs::read(self.home.join("state.json")).unwrap()).unwrap()
    }

    /// It is asked about what is here, and what is noted of the game is what 1.1.1 notes
    /// then: still at the version it was at before (`was`), though the saves are one of
    /// the newest versions now, and those aren't one more to choose.
    fn has_a_state_of_1_1_1(&self, was: &serde_json::Value) {
        let (mut all, was) = (self.state(), &was["games"][KEY]);
        let mut asked = all["games"][KEY]["conflict"].clone();
        assert_eq!(asked["candidates"].as_array().map(Vec::len), Some(2));
        asked["localIsCandidate"] = false.into();
        asked.as_object_mut().unwrap().remove("whoChanged");
        let known = ["lastSyncedId", "lastSyncedHash", "lastSyncAt", "lastSyncedDevice", "lastSyncedVv", "line"];
        let mut game: serde_json::Map<_, _> = known.map(|name| (name.to_string(), was[name].clone())).into_iter().collect();
        game.insert("conflict".into(), asked);
        all["games"][KEY] = game.into();
        fs::write(self.home.join("state.json"), serde_json::to_vec(&all).unwrap()).unwrap();
    }

    /// What its page says.
    fn page(&self) -> (Status, Option<WhoChanged>) {
        let ctx = self.ctx();
        let report = sync::check(&ctx, &ctx.game(KEY).unwrap());
        (report.status, report.who_changed)
    }

    /// The newest versions, by who made them.
    fn newest(&self) -> Vec<String> {
        let list = self.ctx().cloud().unwrap().list_snapshots(KEY).unwrap();
        list.into_iter().filter(|s| s.head).map(|s| s.device_name).collect()
    }

    /// The versions it made, the oldest first, also those beside the history.
    fn made(&self) -> Vec<String> {
        let ctx = self.ctx();
        let list = ctx.cloud().unwrap().list_snapshots(KEY).unwrap();
        list.into_iter().filter(|s| s.device_name == ctx.cfg.device.name).map(|s| s.id).collect()
    }

    fn goes_back_to(&self, id: &str) -> Outcome {
        sync::restore(&self.ctx(), &self.game(), id).unwrap()
    }

    /// Whatever it plays now stays, and the user is asked, until they choose.
    /// `because`: how the question puts it.
    fn is_asked_until_they_choose(&self, because: WhoChanged, case: &str) {
        for text in ["", "level 90", "level 7", "level 1"] {
            self.plays(text, Saw::All);
            let has = self.saved();
            assert_eq!(self.page(), (Status::Conflict, Some(because)), "{case}, then {text:?}");
            for out in [self.exits(), self.starts(), self.sync_with(Resolution::Auto, Trigger::Passive)] {
                assert_eq!((why(&out), self.saved()), (because, has.clone()), "{case}, then {text:?}");
            }
        }
    }

    /// Nothing is left to choose: what is played from here on goes up, and to `other`.
    fn is_settled(&self, other: &Device, case: &str) {
        assert_eq!(self.newest().len(), 1, "{case}");
        self.plays("later", Saw::All);
        uploaded(self.exits());
        pulled(other.starts());
        assert_eq!(other.saved(), "later", "{case}");
        self.activate();
        assert_eq!(state::game(KEY).came, Default::default(), "{case}");
    }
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
fn asked(out: &Outcome) -> Seen {
    match out {
        Outcome::Conflict { cloud, local_hash, .. } => Seen { cloud: cloud.id.clone(), local: local_hash.clone() },
        other => panic!("expected a question, got {other:?}"),
    }
}

/// How the question put it.
fn why(out: &Outcome) -> WhoChanged {
    match out {
        Outcome::Conflict { who_changed, .. } => *who_changed,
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
            c.cloud = CloudConfig::LocalFolder { path: "the one above".into() };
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

    /// A, which has played from level 1 to 90 and 91.
    fn at_level_91(&self) -> Device {
        let a = self.add("A");
        for text in ["level 1", "level 90", "level 91"] {
            a.plays(text, Saw::All);
            uploaded(a.exits());
        }
        a
    }

    /// A and B went apart, at level 91 and at level 2, and nobody has chosen. C is
    /// where they were before, if it is with them already.
    fn apart(&self, with_them: bool) -> (Device, Device, Device) {
        let (a, b, c) = (self.add("A"), self.add("B"), self.add("C"));
        a.plays("level 1", Saw::All);
        uploaded(a.exits());
        pulled(b.starts());
        if with_them {
            pulled(c.starts());
        }
        b.pauses();
        b.plays("level 2", Saw::All);
        assert!(matches!(b.exits(), Outcome::Queued { .. }));
        for text in ["level 90", "level 91"] {
            a.plays(text, Saw::All);
            uploaded(a.exits());
        }
        b.goes_on();
        asked(&b.sync_with(Resolution::Auto, Trigger::Passive));
        (a, b, c)
    }

    /// The same, and C has no saves (it `had` some before), and its user begins anew.
    fn begun_anew(&self, had: bool) -> (Device, Device, Device) {
        let (a, b, c) = self.apart(had);
        if had {
            c.has_no_saves();
        }
        // Two are newest, and there is nothing here.
        assert_eq!(why(&c.starts()), WhoChanged::Cloud);
        c.begins_anew();
        (a, b, c)
    }
}

/// The history has the very same saves, and the newest version has those in it.
/// They are what the user began anew all the same. So they are asked, as they are of
/// saves the line hasn't. It makes no difference whether that goes up at once.
#[test]
fn begun_anew() {
    for had in [false, true] {
        for text in ["level 1", "level 90", "level 5"] {
            for at_once in [true, false] {
                let case = format!("had saves before: {had}, at once: {at_once}, to {text}");
                let all = Devices::new();
                let (a, b, c) = all.begun_anew(had);
                uploaded(b.keeps_its_own());
                c.plays(text, Saw::All);
                if !at_once {
                    c.exits_paused();
                }
                c.is_asked_until_they_choose(WhoChanged::Anew, &case);
                uploaded(c.keeps_its_own());
                c.is_settled(&a, &case);
            }
        }
    }
}

/// The user takes the cloud's instead, or goes back to an older version, also to
/// the one that these look like.
#[test]
fn begun_anew_and_given_up() {
    for goes_back in ["", "level 1", "level 90"] {
        let all = Devices::new();
        let (a, b, c) = all.begun_anew(true);
        uploaded(b.keeps_its_own());
        c.plays("level 1", Saw::All);
        asked(&c.exits());
        let (first, second) = (&a.made()[0], &a.made()[1]);
        match goes_back {
            "" => pulled(c.takes_the_clouds()),
            "level 1" => uploaded(c.goes_back_to(first)),
            _ => uploaded(c.goes_back_to(second)),
        };
        assert_eq!(c.saved(), if goes_back.is_empty() { "level 2" } else { goes_back });
        c.is_settled(&a, goes_back);
    }
}

/// The user goes back to the newest version from the list of them. Nothing is uploaded
/// for that, and what comes after it needs no question: they have chosen.
#[test]
fn begun_anew_and_back_to_the_newest() {
    let all = Devices::new();
    let (a, c) = (all.at_level_91(), all.add("C"));
    pulled(c.starts());
    c.has_no_saves();
    c.begins_anew();
    c.plays("level 7", Saw::All);
    assert_eq!(why(&c.exits()), WhoChanged::Anew);
    pulled(c.goes_back_to(a.made().last().unwrap()));
    a.plays("level 92", Saw::All);
    uploaded(a.exits());
    pulled(c.starts());
    assert_eq!(c.saved(), "level 92");
    c.is_settled(&a, "back to the newest");
}

/// Nothing was saved. The question is about the cloud's versions alone, and once
/// there is one, that comes.
#[test]
fn begun_anew_without_saving() {
    let all = Devices::new();
    let (a, b, c) = all.begun_anew(true);
    c.plays("", Saw::All);
    let out = c.exits();
    assert!(matches!(out, Outcome::Conflict { local_files: 0, who_changed: WhoChanged::Cloud, .. }), "{out:?}");
    uploaded(b.keeps_its_own());
    pulled(c.starts());
    assert_eq!(c.saved(), "level 2");
    c.is_settled(&a, "nothing saved");
}

/// How C comes to play while the versions of A and B are both newest.
#[derive(Debug, Clone, Copy, PartialEq)]
enum From {
    /// Its user began anew.
    Nothing,
    /// It goes on from the one that all of them were at, and the cloud can't be
    /// reached as it starts. Its saves may be `gone` by then.
    TheOneBefore { gone: bool },
}

/// What is played on C comes out exactly like one of the two newest versions. Nobody
/// has chosen between those two yet. Whoever does that on another device isn't shown
/// what C has, so whatever they choose, and wherever they go on from there, C asks.
#[test]
fn played_up_to_one_of_two() {
    let from = [From::Nothing, From::TheOneBefore { gone: false }, From::TheOneBefore { gone: true }];
    let thens = ["", "looked at again", "added again"];
    for (from, saw) in from.into_iter().flat_map(|from| [Saw::All, Saw::Start, Saw::Nothing].map(|saw| (from, saw))) {
        for (then, b_takes) in thens.into_iter().flat_map(|then| ["level 2", "level 91"].map(|b_takes| (then, b_takes))) {
            for text in ["level 2", "level 91"] {
                let case = format!("{from:?}, saw {saw:?}, to {text}, {then:?}, B takes {b_takes}");
                let all = Devices::new();
                let (a, b, c) = match from {
                    From::Nothing => all.begun_anew(true),
                    From::TheOneBefore { gone } => {
                        let (a, b, c) = all.apart(true);
                        if gone {
                            c.has_no_saves();
                        }
                        c.pauses();
                        assert!(matches!(c.starts(), Outcome::Offline { .. }));
                        (a, b, c)
                    }
                };
                c.plays(text, saw);
                c.goes_on();
                // Nobody saw it, so it may be that very version, brought here by hand.
                let because = match (from, saw) {
                    (From::Nothing, _) => WhoChanged::Anew,
                    (_, Saw::Nothing) => WhoChanged::Unknown,
                    _ => WhoChanged::Both,
                };
                assert_eq!(why(&c.exits()), because, "{case}");
                if from == From::Nothing {
                    assert!(c.state()["games"][KEY]["lastSyncedId"].is_null(), "it isn't at the one that looks the same: {case}");
                }
                match then {
                    "looked at again" => {
                        assert_eq!(why(&c.starts()), because, "{case}");
                        c.plays("", saw);
                        assert_eq!(why(&c.exits()), because, "{case}");
                    }
                    "added again" => c.is_removed_and_added(),
                    _ => {}
                }
                // It forgot which version it went on from. Or what comes from B went on
                // from the very same saves.
                let told = then == "added again" || b_takes == text;
                let because = if told && because == WhoChanged::Both { WhoChanged::Unknown } else { because };
                match b_takes {
                    "level 2" => drop(uploaded(b.keeps_its_own())),
                    _ => drop(pulled(b.takes_the_clouds())),
                }
                b.plays("level 3", Saw::All);
                uploaded(b.exits());
                assert_eq!(c.page(), (Status::Conflict, Some(because)), "{case}");
                for out in [c.starts(), c.sync_with(Resolution::Auto, Trigger::Passive), c.exits()] {
                    assert_eq!((why(&out), c.saved().as_str()), (because, text), "{case}");
                }
                if b_takes == text {
                    uploaded(c.keeps_its_own());
                } else {
                    pulled(c.takes_the_clouds());
                    assert_eq!(c.saved(), "level 3", "{case}");
                }
                c.is_settled(&a, &case);
            }
        }
    }
}

/// C is asked by 1.1.1 when it is updated. That one writes down what it asked about,
/// not how the saves here came to be. Nobody has chosen all the same, whether C asks
/// again before B chooses or not.
#[test]
fn updated_while_it_is_asked() {
    let ways = ["level 2", "level 91"].into_iter().flat_map(|b| ["level 2", "level 91"].map(|c| (b, c)));
    for (b_takes, text, asks_again) in ways.flat_map(|(b, c)| [(b, c, true), (b, c, false)]) {
        let case = format!("to {text}, asks again: {asks_again}, B takes {b_takes}");
        let all = Devices::new();
        let (a, b, c) = all.apart(true);
        let was = c.state();
        c.plays(text, Saw::Nothing);
        asked(&c.exits());
        c.has_a_state_of_1_1_1(&was);
        if asks_again {
            assert_eq!(why(&c.starts()), WhoChanged::Unknown, "{case}");
        }
        match b_takes {
            "level 2" => drop(uploaded(b.keeps_its_own())),
            _ => drop(pulled(b.takes_the_clouds())),
        }
        b.plays("level 3", Saw::All);
        uploaded(b.exits());
        assert_eq!(c.page(), (Status::Conflict, Some(WhoChanged::Unknown)), "{case}");
        for out in [c.starts(), c.sync_with(Resolution::Auto, Trigger::Passive), c.exits()] {
            assert_eq!((why(&out), c.saved().as_str()), (WhoChanged::Unknown, text), "{case}");
        }
        pulled(c.takes_the_clouds());
        c.is_settled(&a, &case);
    }
}

/// The one that B chooses is all there is then, and C has just that. There is nothing
/// to choose any more, and what B plays on comes.
#[test]
fn played_up_to_the_only_one_that_is_left() {
    for begun in [true, false] {
        for saw in [Saw::All, Saw::Start, Saw::Nothing] {
            let case = format!("begun anew: {begun}, saw {saw:?}");
            let all = Devices::new();
            let (a, b, c) = if begun { all.begun_anew(true) } else { all.apart(true) };
            c.plays("level 2", saw);
            asked(&c.exits());
            uploaded(b.keeps_its_own());
            assert!(matches!(c.starts(), Outcome::UpToDate), "{case}");
            b.plays("level 3", Saw::All);
            uploaded(b.exits());
            pulled(c.starts());
            assert_eq!(c.saved(), "level 3", "{case}");
            c.is_settled(&a, &case);
        }
    }
}

/// C goes on from an older version, gets somewhere else, and then to just what that
/// older one was. It isn't that one for this: A has gone on from there meanwhile, and
/// what C has now came after what it had in between.
#[test]
fn played_back_to_what_it_was_at() {
    let all = Devices::new();
    let (a, c) = (all.add("A"), all.add("C"));
    a.plays("level 1", Saw::All);
    uploaded(a.exits());
    pulled(c.starts());
    c.plays("level 7", Saw::All);
    c.plays("level 1", Saw::All);
    a.plays("level 2", Saw::All);
    uploaded(a.exits());
    assert_eq!(c.page(), (Status::Conflict, Some(WhoChanged::Unknown)));
    assert_eq!((why(&c.starts()), c.saved().as_str()), (WhoChanged::Unknown, "level 1"));
    uploaded(c.keeps_its_own());
    c.is_settled(&a, "played back");
}

/// The first version of all, made while the cloud couldn't be reached. There is
/// none to choose instead.
#[test]
fn the_first_version_of_all() {
    let all = Devices::new();
    let (a, c) = (all.add("A"), all.add("C"));
    c.plays("level 1", Saw::All);
    c.exits_paused();
    assert!(matches!(c.starts(), Outcome::UpToDate));
    c.is_settled(&a, "the first");
}

/// How a device comes to play at no version of the line.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Began {
    /// It never synced the game. Syncing was paused as it started without any saves.
    Paused,
    /// The user hasn't answered yet whether to use its saves or the cloud's.
    Asked,
}

/// Nobody chose to begin anew, but a program saw what is here being played. That
/// is this device's own as well, also when it didn't see the end. Where nobody saw
/// any of it, somebody may have put it there: then it is the version it looks like,
/// and a newer one takes its place.
#[test]
fn played_at_no_version() {
    for began in [Began::Paused, Began::Asked] {
        for text in ["level 1", "level 90"] {
            for saw in [Saw::All, Saw::Start, Saw::Nothing] {
                let case = format!("{began:?}, saw {saw:?}, to {text}");
                let all = Devices::new();
                let (a, c) = (all.at_level_91(), all.add("C"));
                match began {
                    Began::Paused => {
                        c.pauses();
                        assert!(matches!(c.starts(), Outcome::Offline { .. }));
                        c.plays(text, saw);
                        c.goes_on();
                    }
                    Began::Asked => {
                        c.save("from before");
                        assert_eq!(why(&c.starts()), WhoChanged::Unknown);
                        c.plays(text, saw);
                    }
                }
                if saw == Saw::Nothing {
                    pulled(c.exits());
                    assert_eq!(c.saved(), "level 91", "{case}");
                } else {
                    c.is_asked_until_they_choose(WhoChanged::Unknown, &case);
                    uploaded(c.keeps_its_own());
                }
                c.is_settled(&a, &case);
            }
        }
    }
}

/// The saves were there when Ludonimbus came to the device, and playing changed
/// nothing about them: nobody knows where they are from.
#[test]
fn found_there_and_looked_at() {
    let all = Devices::new();
    let (a, c) = (all.at_level_91(), all.add("C"));
    c.save("level 90");
    c.plays("", Saw::All);
    pulled(c.exits());
    assert_eq!(c.saved(), "level 91");
    c.is_settled(&a, "found there");
}

/// The page is asked, or a sync comes, while the game still runs. What it has saved
/// by then is played already.
#[test]
fn while_it_is_played() {
    let all = Devices::new();
    let (a, c) = (all.at_level_91(), all.add("C"));
    c.save("from before");
    asked(&c.starts());
    let (game, since) = (c.game(), Utc::now());
    sync::note_start(&game, since);
    c.save("level 1");
    assert_eq!(c.page(), (Status::Conflict, Some(WhoChanged::Unknown)));
    asked(&c.sync_with(Resolution::Auto, Trigger::SyncNow));
    assert_eq!(c.saved(), "level 1");
    c.save("level 90");
    sync::note_end(&game, &Sitting::new(since));
    c.is_asked_until_they_choose(WhoChanged::Unknown, "after a sync while it was played");
    uploaded(c.keeps_its_own());
    c.is_settled(&a, "after a sync while it was played");
}

/// Another device settles it: its user goes on from what this one has put beside the
/// history. That is told by which version it was, not by what it looks like. What is
/// here by now may be older saves again, or the same ones begun anew once more.
#[test]
fn settled_on_another_device() {
    for (begun, saw) in [(true, Saw::All), (true, Saw::Start), (false, Saw::All), (false, Saw::Start)] {
        for then in ["", "only looked at", "level 1", "level 5, begun anew"] {
            let case = format!("begun anew: {begun}, saw {saw:?}, then {then}");
            let all = Devices::new();
            let (a, c) = match begun {
                true => {
                    let (a, _b, c) = all.begun_anew(true);
                    (a, c)
                }
                false => {
                    let (a, c) = (all.at_level_91(), all.add("C"));
                    c.save("from before");
                    asked(&c.starts());
                    (a, c)
                }
            };
            c.plays("level 5", saw);
            asked(&c.exits());
            let of_c = c.made().pop().unwrap();
            match then {
                "" => {}
                "only looked at" => c.plays("", saw),
                "level 1" => c.plays("level 1", Saw::Nothing),
                _ => {
                    c.plays("level 6", saw);
                    c.plays("level 5", saw);
                }
            }
            let has = c.saved();
            uploaded(a.goes_back_to(&of_c));
            a.plays("level 8", Saw::All);
            uploaded(a.exits());
            let out = c.starts();
            if has == "level 5" && !then.contains("anew") {
                pulled(out);
                assert_eq!(c.saved(), "level 8", "{case}");
            } else {
                let because = if begun { WhoChanged::Anew } else { WhoChanged::Unknown };
                assert_eq!((why(&out), c.saved()), (because, has), "{case}");
                uploaded(c.keeps_its_own());
            }
            c.is_settled(&a, &case);
        }
    }
}

/// A device that counted versions of its own before can't tell where the next one
/// belongs, as long as it doesn't see the line. That one goes beside the history.
/// It is this device's own all the same, by whichever way what is here has changed
/// since: by playing, by hand, before it went up or after.
#[test]
fn its_own_version_went_beside() {
    for text in ["level 1", "level 90", "level 5"] {
        for saw in [Saw::All, Saw::Nothing] {
            for waits in [true, false] {
                let case = format!("saw {saw:?}, waits: {waits}, to {text}");
                let all = Devices::new();
                let (a, c) = (all.at_level_91(), all.add("C"));
                pulled(c.starts());
                c.plays("level 92", Saw::All);
                uploaded(c.exits());
                c.is_removed_and_added();
                c.pauses();
                c.plays("its own", Saw::All);
                assert!(matches!(c.exits(), Outcome::Queued { .. }));
                if waits {
                    c.plays(text, saw);
                    c.goes_on();
                    assert_eq!(c.page().0, Status::Conflict, "{case}");
                } else {
                    c.goes_on();
                    asked(&c.sync_with(Resolution::Auto, Trigger::Passive));
                    c.plays(text, saw);
                }
                assert_eq!(c.newest(), ["C"], "{case}");
                asked(&c.exits());
                assert_eq!(c.saved(), text, "{case}");
                c.is_asked_until_they_choose(WhoChanged::Unknown, &case);
                uploaded(c.keeps_its_own());
                c.is_settled(&a, &case);
            }
        }
    }
}

/// The game leaves the library and is added again, or its saves are in another
/// folder now. What this device was at is forgotten then, and not what is known of
/// its saves.
#[test]
fn begun_anew_and_added_again() {
    for text in ["level 1", "level 90"] {
        let all = Devices::new();
        let (a, b, c) = all.begun_anew(true);
        uploaded(b.keeps_its_own());
        c.plays(text, Saw::All);
        c.is_removed_and_added();
        c.is_asked_until_they_choose(WhoChanged::Anew, text);
        c.is_removed_and_added();
        assert_eq!(why(&c.starts()), WhoChanged::Anew, "{text}");
        uploaded(c.keeps_its_own());
        c.is_settled(&a, text);
    }
}

/// The device has a line of its own as well, and goes back to that. Its user has
/// chosen that what is here goes on there. That this looks like the first version of
/// that line changes nothing.
#[test]
fn begun_anew_and_back_on_its_own_line() {
    let own_line = || LineChoice::Independent { name: None };
    let all = Devices::new();
    let (a, c) = (all.add("A"), all.add("C"));
    a.plays("level 1", Saw::All);
    uploaded(a.exits());
    pulled(c.starts());
    uploaded(c.goes_to(own_line()));
    c.plays("level 2", Saw::All);
    uploaded(c.exits());
    asked(&c.goes_to(LineChoice::Shared));
    pulled(c.takes_the_clouds());
    c.has_no_saves();
    c.begins_anew();
    c.plays("level 1", Saw::All);
    uploaded(c.goes_to(own_line()));
    assert_eq!((c.saved(), c.newest()), ("level 1".to_string(), vec!["C".to_string()]));
    assert!(matches!(c.starts(), Outcome::UpToDate));
    assert_eq!(state::game(KEY).came, Default::default());
}

/// So it is with what was played since the last sync.
#[test]
fn played_and_added_again() {
    for text in ["level 1", "level 90"] {
        for saw in [Saw::All, Saw::Nothing] {
            let case = format!("saw {saw:?}, to {text}");
            let all = Devices::new();
            let (a, c) = (all.at_level_91(), all.add("C"));
            pulled(c.starts());
            c.plays(text, saw);
            c.is_removed_and_added();
            if saw == Saw::Nothing {
                pulled(c.starts());
            } else {
                c.is_asked_until_they_choose(WhoChanged::Unknown, &case);
                uploaded(c.keeps_its_own());
            }
            c.is_settled(&a, &case);
        }
    }
}

/// Nothing was played since: they are what was synced, an older version by now.
#[test]
fn synced_and_added_again() {
    let all = Devices::new();
    let (a, c) = (all.at_level_91(), all.add("C"));
    pulled(c.starts());
    c.plays("level 92", Saw::All);
    uploaded(c.exits());
    pulled(a.starts());
    a.plays("level 93", Saw::All);
    uploaded(a.exits());
    c.is_removed_and_added();
    pulled(c.starts());
    assert_eq!(c.saved(), "level 93");
    c.is_settled(&a, "synced");
}
