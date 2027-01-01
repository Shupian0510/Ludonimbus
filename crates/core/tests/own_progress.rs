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

    /// Ludonimbus 1.1.1 writes what is noted on this device: what that knows of, and
    /// nothing else (its `state.rs`).
    fn uses_1_1_1(&self) {
        let known = |game: &str| {
            let names = "lastSyncedId lastSyncedHash lastSyncAt lastSyncedDevice lastSyncedVv counter line auto cleanedAt madePlaying conflict \
                lastError pending cloudDefUploaded lastCheck artPushed artPulled artCheckedAt artAuto newerDismissed replaced unsent";
            names.split_whitespace().any(|name| name == game)
        };
        let file = self.home.join("state.json");
        let mut all: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        for game in all["games"].as_object_mut().unwrap().values_mut() {
            game.as_object_mut().unwrap().retain(|name, _| known(name));
            game["conflict"].as_object_mut().map(|asked| asked.remove("whoChanged"));
        }
        fs::write(file, serde_json::to_vec(&all).unwrap()).unwrap();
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

    /// B chooses between its level 2 and A's level 91, and plays on.
    fn chooses(&self, b: &Device, takes: &str) {
        match takes {
            "level 2" => uploaded(b.keeps_its_own()),
            _ => pulled(b.takes_the_clouds()),
        };
        b.plays("level 3", Saw::All);
        uploaded(b.exits());
    }

    /// The game has a second save folder, as one for mods, with this in it.
    fn with_mods(&self, d: &Device, text: Option<&str>) -> PathBuf {
        d.activate();
        let mods = d.save.parent().unwrap().with_extension("mods");
        games::update_game(KEY, |game| {
            game.saves.push("{mods}/**".into());
            game.roots.insert("mods".into(), mods.to_string_lossy().into_owned());
            Ok(())
        })
        .unwrap();
        fs::create_dir_all(&mods).unwrap();
        text.into_iter().for_each(|text| fs::write(mods.join("a.mod"), text).unwrap());
        mods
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
    let [kept, gone] = [false, true].map(|gone| From::TheOneBefore { gone });
    for (from, saw, then, b_takes, text) in [
        (From::Nothing, Saw::All, "", "level 2", "level 91"),
        (From::Nothing, Saw::Start, "looked at again", "level 91", "level 91"),
        (From::Nothing, Saw::Nothing, "added again", "level 2", "level 2"),
        (kept, Saw::All, "looked at again", "level 2", "level 91"),
        (kept, Saw::Start, "", "level 91", "level 91"),
        (kept, Saw::Start, "added again", "level 91", "level 2"),
        (kept, Saw::Nothing, "", "level 2", "level 91"),
        (kept, Saw::Nothing, "looked at again", "level 2", "level 2"),
        (kept, Saw::Nothing, "added again", "level 91", "level 2"),
        (gone, Saw::All, "added again", "level 2", "level 91"),
        (gone, Saw::Nothing, "", "level 91", "level 2"),
    ] {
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
        let was_at = state::game(KEY).last_synced_id;
        // Nobody saw it, so it may be that very version, brought here by hand.
        let because = match (from, saw) {
            (From::Nothing, _) => WhoChanged::Anew,
            (_, Saw::Nothing) => WhoChanged::Unknown,
            _ => WhoChanged::Both,
        };
        assert_eq!(why(&c.exits()), because, "{case}");
        match then {
            "looked at again" => {
                assert_eq!(why(&c.starts()), because, "{case}");
                c.plays("", saw);
                assert_eq!(why(&c.exits()), because, "{case}");
            }
            "added again" => c.is_removed_and_added(),
            _ => assert_eq!(state::game(KEY).last_synced_id, was_at, "a question moves nothing: {case}"),
        }
        // It forgot which version it went on from. Or what comes from B went on
        // from the very same saves.
        let told = then == "added again" || b_takes == text;
        let because = if told && because == WhoChanged::Both { WhoChanged::Unknown } else { because };
        all.chooses(&b, b_takes);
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

/// What of its own C has when 1.1.1 writes its record.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Own {
    /// It was asked about what looks like A's level 91, which nobody saw being played.
    Unseen,
    /// The same, and a program saw it.
    Played,
    /// Its user began anew, was asked, and it has a version beside the history.
    Anew,
    /// So it did, and this is what it saved since then: nobody was asked yet.
    AnewAndNotAsked,
    /// It was played, and the game was added again after that.
    AddedAgain,
    /// It was played there, and the device never synced the game.
    NeverSynced,
}

/// 1.1.1 is used for a while, and writes back only what it knows of. It says no more
/// than before that somebody chose: who was at a version is asked all the same, as by
/// 1.1.1 itself. Who never was goes by what the saves look like, as with that.
#[test]
fn to_1_1_1_and_back() {
    let rows = [
        (Own::Unseen, "level 91", "level 2"),
        (Own::Unseen, "level 91", "level 91"),
        (Own::Unseen, "level 2", "level 91"),
        (Own::Played, "level 91", "level 2"),
        (Own::Anew, "level 91", "level 2"),
        (Own::Anew, "level 90", "level 2"),
        (Own::AnewAndNotAsked, "level 90", "level 91"),
        (Own::AddedAgain, "level 91", "level 2"),
        (Own::NeverSynced, "level 91", "level 2"),
    ];
    for ((own, text, b_takes), asks_again) in rows.into_iter().flat_map(|row| [(row, false), (row, true)]) {
        let case = format!("{own:?}, to {text}, asks again: {asks_again}, B takes {b_takes}");
        let all = Devices::new();
        let anew = matches!(own, Own::Anew | Own::AnewAndNotAsked);
        let (a, b, c) = if anew { all.begun_anew(true) } else { all.apart(own != Own::NeverSynced) };
        c.plays(text, if own == Own::Unseen { Saw::Nothing } else { Saw::All });
        match own {
            Own::AddedAgain => c.is_removed_and_added(),
            Own::AnewAndNotAsked | Own::NeverSynced => {}
            _ => drop(asked(&c.exits())),
        }
        c.uses_1_1_1();
        let was_at_none = matches!(own, Own::AddedAgain | Own::NeverSynced);
        if asks_again {
            assert_eq!(why(&c.starts()), if was_at_none { WhoChanged::Cloud } else { WhoChanged::Unknown }, "{case}");
            c.uses_1_1_1();
        }
        all.chooses(&b, b_takes);
        if was_at_none {
            pulled(c.starts());
        } else {
            for out in [c.starts(), c.sync_with(Resolution::Auto, Trigger::Passive), c.exits()] {
                assert_eq!((why(&out), c.saved().as_str()), (WhoChanged::Unknown, text), "{case}");
            }
            pulled(c.takes_the_clouds());
        }
        assert_eq!(c.saved(), "level 3", "{case}");
        c.is_settled(&a, &case);
    }
}

/// Its user took the cloud's, or went back to a version from the list, also to the one
/// that these saves look like, or to the newest, for which nothing is uploaded. Or there
/// is nothing else to choose any more: they saved nothing, or what they have is the only
/// one that is left, or the first of all.
#[test]
fn what_settles_it() {
    for how in ["takes the cloud's", "goes back to level 1", "goes back to level 90", "goes back to the newest", "saved nothing", "the only one", "the first"] {
        let all = Devices::new();
        if how == "the first" {
            let (a, c) = (all.add("A"), all.add("C"));
            c.plays("level 1", Saw::All);
            c.exits_paused();
            assert!(matches!(c.starts(), Outcome::UpToDate));
            c.is_settled(&a, how);
            continue;
        }
        let (a, b, c) = all.begun_anew(true);
        match how {
            "saved nothing" => {
                c.plays("", Saw::All);
                let out = c.exits();
                assert!(matches!(out, Outcome::Conflict { local_files: 0, who_changed: WhoChanged::Cloud, .. }), "{out:?}");
                uploaded(b.keeps_its_own());
                pulled(c.starts());
            }
            "the only one" => {
                c.plays("level 2", Saw::All);
                asked(&c.exits());
                uploaded(b.keeps_its_own());
                assert!(matches!(c.starts(), Outcome::UpToDate));
            }
            _ => {
                uploaded(b.keeps_its_own());
                c.plays("level 1", Saw::All);
                asked(&c.exits());
                match how {
                    "takes the cloud's" => pulled(c.takes_the_clouds()),
                    "goes back to the newest" => {
                        pulled(c.goes_back_to(b.made().last().unwrap()));
                        // What comes after it needs no question.
                        b.plays("level 3", Saw::All);
                        uploaded(b.exits());
                        pulled(c.starts())
                    }
                    _ => uploaded(c.goes_back_to(&a.made()[usize::from(how.ends_with("90"))])),
                };
            }
        }
        let has = match how {
            "goes back to the newest" => "level 3",
            _ => how.strip_prefix("goes back to ").unwrap_or("level 2"),
        };
        assert_eq!(c.saved(), has, "{how}");
        c.is_settled(&a, how);
    }
}

/// Both save folders of the game are gone as its user begins anew, and the game makes
/// only the one with its saves again. They keep these. The other folder's files are in
/// that version all the same, and stay where they are on the other devices.
#[test]
fn begun_anew_with_a_second_save_folder() {
    for at_once in [true, false] {
        let all = Devices::new();
        let (a, c) = (all.add("A"), all.add("C"));
        let (of_a, of_c) = (all.with_mods(&a, Some("a map")), all.with_mods(&c, None));
        a.plays("level 1", Saw::All);
        uploaded(a.exits());
        pulled(c.starts());
        // So the next one it makes without the cloud goes beside the history.
        c.plays("level 2", Saw::All);
        uploaded(c.exits());
        pulled(a.starts());
        a.plays("level 90", Saw::All);
        uploaded(a.exits());
        c.has_no_saves();
        fs::remove_dir_all(of_c).unwrap();
        c.begins_anew();
        c.plays("level 5", Saw::All);
        if !at_once {
            c.exits_paused();
        }
        asked(&c.exits());
        uploaded(c.keeps_its_own());
        pulled(a.starts());
        let has = (a.saved(), fs::read_to_string(of_a.join("a.mod")).unwrap());
        assert_eq!((has.0.as_str(), has.1.as_str()), ("level 5", "a map"), "at once: {at_once}");
    }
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

/// What counts as played here, and what doesn't: saves that were there when Ludonimbus
/// came, and that a session left as they were. What a game has saved while it still runs
/// does, and so does what came out just like the version this device was at, when it had
/// something else in between.
#[test]
fn what_counts_as_played() {
    let all = Devices::new();
    let (a, c) = (all.at_level_91(), all.add("C"));
    c.save("level 90");
    c.plays("", Saw::All);
    pulled(c.exits());
    assert_eq!(c.saved(), "level 91");
    c.is_settled(&a, "found there");

    c.plays("level 7", Saw::All);
    c.plays("later", Saw::All);
    a.plays("level 92", Saw::All);
    uploaded(a.exits());
    assert_eq!(c.page(), (Status::Conflict, Some(WhoChanged::Unknown)));
    assert_eq!((why(&c.starts()), c.saved().as_str()), (WhoChanged::Unknown, "later"));
    uploaded(c.keeps_its_own());
    drop(all);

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
/// its saves. Where nobody saw them being played, or they are what was synced, they are
/// what they look like: an older version by now.
#[test]
fn added_again() {
    for (how, saw, text) in [
        ("begun anew", Saw::All, "level 1"),
        ("begun anew", Saw::All, "level 90"),
        ("played", Saw::All, "level 1"),
        ("played", Saw::Nothing, "level 90"),
        ("synced", Saw::All, "level 92"),
    ] {
        let case = format!("{how}, saw {saw:?}, to {text}");
        let all = Devices::new();
        let (a, c) = (all.at_level_91(), all.add("C"));
        pulled(c.starts());
        if how == "begun anew" {
            c.has_no_saves();
            c.begins_anew();
        }
        c.plays(text, saw);
        if how == "synced" {
            uploaded(c.exits());
            pulled(a.starts());
            a.plays("level 93", Saw::All);
            uploaded(a.exits());
        }
        c.is_removed_and_added();
        if how == "synced" || saw == Saw::Nothing {
            pulled(c.starts());
            assert_eq!(c.saved(), if how == "synced" { "level 93" } else { "level 91" }, "{case}");
        } else {
            let because = if how == "begun anew" { WhoChanged::Anew } else { WhoChanged::Unknown };
            c.is_asked_until_they_choose(because, &case);
            c.is_removed_and_added();
            assert_eq!(why(&c.starts()), because, "{case}");
            uploaded(c.keeps_its_own());
        }
        c.is_settled(&a, &case);
    }

    // It has a line of its own as well, and goes back to that: its user has chosen that
    // what is here goes on there. That this looks like the first version there changes
    // nothing.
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
