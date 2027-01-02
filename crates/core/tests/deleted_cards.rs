//! One game with two cards in the cloud, of which the user deletes one from
//! the library (「最近删除」). Later the two turn out to be the same game and
//! become one card. The game in use stays in every library, and its saves
//! stay in the cloud (#403).
//!
//! Every device has its data folder and its games in a temporary folder; the
//! cloud is in memory. The data directory is chosen through an environment
//! variable, so the tests take turns.

use anyhow::Result;
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use ludonimbus_core::cloud::memory::Memory;
use ludonimbus_core::cloud::store::{Entry, Store};
use ludonimbus_core::cloud::v2::GameRecord;
use ludonimbus_core::cloud::{Cloud, Unavailable};
use ludonimbus_core::cloudtrash::{self, Purged};
use ludonimbus_core::config::{self, CloudConfig, GameEntry};
use ludonimbus_core::snapshot::Trigger;
use ludonimbus_core::sync::{self, Ctx, Outcome, Resolution};
use ludonimbus_core::{savelib, shelf, state};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use tempfile::TempDir;

static ENV: Mutex<()> = Mutex::new(());

/// What happens in between: before a file is read for the n-th time from now.
type Between = (&'static str, usize, Box<dyn FnOnce() + Send>);

/// One cloud in memory for every device.
#[derive(Clone, Default)]
struct Shared {
    inner: Arc<Memory>,
    /// Game records can't be written now.
    locked: Arc<Mutex<bool>>,
    between: Arc<Mutex<Option<Between>>>,
}

impl Shared {
    fn record(&self, id: &str) -> GameRecord {
        serde_json::from_slice(&self.inner.peek(&format!("library/{id}.json")).unwrap_or_else(|| panic!("no card {id}"))).unwrap()
    }

    fn put(&self, record: &GameRecord) {
        self.inner.put(&format!("library/{}.json", record.id), &serde_json::to_vec(record).unwrap());
    }

    /// Everything the cloud has of the two cards of the game.
    fn of_the_game(&self) -> Vec<String> {
        let of_it = |p: &String| ["duo", "my-duo", "old-duo"].iter().any(|id| p.starts_with(&format!("games/{id}/")) || *p == format!("library/{id}.json"));
        self.inner.paths().into_iter().filter(of_it).collect()
    }

    /// The versions in the cloud, by their save line's folder.
    fn versions(&self, dir: &str) -> usize {
        self.inner.list(dir).unwrap().iter().filter(|e| e.name.len() == 31 && e.name.ends_with(".json")).count()
    }
}

impl Store for Shared {
    fn kind(&self) -> &'static str {
        "memory"
    }
    fn label(&self) -> String {
        "memory".to_string()
    }
    fn check(&self) -> Result<()> {
        Ok(())
    }
    fn list(&self, dir: &str) -> Result<Vec<Entry>> {
        self.inner.list(dir)
    }
    fn read(&self, path: &str) -> Result<Option<Vec<u8>>> {
        let now = {
            let mut between = self.between.lock().unwrap();
            if let Some((_, times, _)) = between.as_mut().filter(|(at, ..)| *at == path) {
                *times -= 1;
            }
            between.take_if(|(_, times, _)| *times == 0)
        };
        if let Some((.., happens)) = now {
            happens();
        }
        self.inner.read(path)
    }
    fn download(&self, path: &str, dest: &Path) -> Result<()> {
        self.inner.download(path, dest)
    }
    fn write(&self, path: &str, data: &[u8]) -> Result<()> {
        if path.starts_with("library/") && *self.locked.lock().unwrap() {
            return Err(Unavailable("the test lets no card be written".into()).into());
        }
        self.inner.write(path, data)
    }
    fn upload(&self, path: &str, src: &Path) -> Result<()> {
        self.inner.upload(path, src)
    }
    fn remove(&self, path: &str) -> Result<()> {
        self.inner.remove(path)
    }
}

#[derive(Clone)]
struct Device {
    home: PathBuf,
    games: PathBuf,
    store: Shared,
}

impl Device {
    fn new(root: &Path, store: &Shared, name: &str) -> Device {
        let device = Device { home: root.join(format!("home-{name}")), games: root.join(name), store: store.clone() };
        device.here();
        config::update(|c| {
            c.device.name = name.to_string();
            // Only says that there is a cloud: the store is the test's.
            c.cloud = CloudConfig::LocalFolder { path: root.join("cloud") };
            Ok(())
        })
        .unwrap();
        device
    }

    fn here(&self) {
        std::env::set_var("LUDONIMBUS_HOME", &self.home);
    }

    /// The device, looking at the cloud anew.
    fn ctx(&self) -> Ctx {
        self.here();
        let cfg = config::load().unwrap();
        let cloud = Cloud::new(Box::new(self.store.clone()), &cfg.device.id, &cfg.device.name);
        Ctx::with_cloud(cfg, cloud)
    }

    fn adds(&self, key: &str, name: &str, saves: &str) {
        let game = self.games.join(key);
        fs::create_dir_all(game.join(saves)).unwrap();
        fs::write(game.join("game.exe"), b"exe").unwrap();
        let entry = GameEntry {
            key: key.into(),
            name: name.into(),
            exe: Some(game.join("game.exe")),
            saves: vec![format!("{{install}}/{saves}/**")],
            auto_sync: true,
            ..Default::default()
        };
        self.change(|c| c.games.push(entry.clone()));
    }

    fn change(&self, what: impl Fn(&mut config::AppConfig)) {
        self.here();
        config::update(|c| {
            what(c);
            Ok(())
        })
        .unwrap();
    }

    /// The game is found in the list of games, by this title.
    fn finds(&self, key: &str, title: &str) {
        self.change(|c| c.game_mut(key).unwrap().ludusavi_title = Some(title.into()));
    }

    fn removes(&self, key: &str) {
        self.change(|c| c.games.retain(|g| g.key != key));
    }

    /// The game is played, more than a day after its card was looked at.
    fn plays(&self, key: &str, content: &str) {
        self.here();
        state::update_game(key, |g| {
            if let Some(line) = g.line.as_mut() {
                line.checked_at = Some(Utc::now() - Duration::days(2));
            }
        })
        .unwrap();
        let ctx = self.ctx();
        let game = ctx.game(key).unwrap();
        let saves = game.saves[0].trim_start_matches("{install}/").trim_end_matches("/**").to_string();
        fs::write(self.games.join(key).join(saves).join("slot1.sav"), content).unwrap();
        match sync::sync(&ctx, &game, Resolution::Auto, Trigger::AutoExit).unwrap() {
            Outcome::Uploaded { .. } => {}
            other => panic!("{key} {content}: expected an upload, got {other:?}"),
        }
        a_moment();
    }

    /// The library fetches the list of games: the ones it shows, and the ones
    /// in 「最近删除」.
    fn looks(&self) -> (Vec<String>, Vec<String>) {
        let ctx = self.ctx();
        savelib::refresh(&ctx.cfg, ctx.cloud().unwrap()).unwrap();
        self.shows()
    }

    /// The same, as the device has it from the last time.
    fn shows(&self) -> (Vec<String>, Vec<String>) {
        self.here();
        let cfg = config::load().unwrap();
        let copy = savelib::cached(&cfg);
        let deleted = |key: &String| shelf::deleted_at(&shelf::of(&cfg, &copy.tags, key)).is_some();
        let mut keys: Vec<String> = copy.games.iter().map(|g| g.key.clone()).collect();
        keys.sort();
        keys.into_iter().partition(|key| !deleted(key))
    }

    /// Deleted in the library. When that was.
    fn deletes(&self, keys: &[&str]) -> Result<DateTime<Utc>> {
        let now = Utc::now();
        cloudtrash::delete(&self.ctx(), &strings(keys), now)?;
        a_moment();
        Ok(now)
    }

    /// The same with 1.1.1, which looks at nothing but the card.
    fn deletes_with_1_1_1(&self, key: &str) -> DateTime<Utc> {
        let now = Utc::now();
        shelf::set(&self.ctx(), &strings(&[key]), &mark(now), true).unwrap();
        a_moment();
        now
    }

    /// What was deleted 30 days before `now` goes for good. How many games did.
    fn cleans_up(&self, now: DateTime<Utc>) -> usize {
        cloudtrash::purge_expired(&self.ctx(), now)
    }
}

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

/// The same time as the clouds keep it, to the millisecond.
fn ms(at: DateTime<Utc>) -> DateTime<Utc> {
    DateTime::from_timestamp_millis(at.timestamp_millis()).unwrap()
}

/// The tag of a card deleted at `at`.
fn mark(at: DateTime<Utc>) -> String {
    format!("{}{}", shelf::DELETED, at.to_rfc3339_opts(SecondsFormat::Millis, true))
}

/// What comes next is later, also by the millisecond.
fn a_moment() {
    std::thread::sleep(std::time::Duration::from_millis(3));
}

/// The game on the PC, and the card the laptop once made of it under another
/// name. The PC has another game too, and the Deck has none: the user looks at
/// the library there.
struct Duo {
    store: Shared,
    pc: Device,
    laptop: Device,
    deck: Device,
    _tmp: TempDir,
    _turn: MutexGuard<'static, ()>,
}

/// `first`: the card that is made first.
fn duo(first: &str) -> Duo {
    let turn = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let device = |name: &str| Device::new(tmp.path(), &store, name);
    let (pc, laptop, deck) = (device("PC"), device("Laptop"), device("Deck"));
    pc.adds("duo", "Duo", "save");
    pc.adds("other", "Other", "save");
    laptop.adds("my-duo", "My Duo", "profile");
    laptop.finds("my-duo", "Duo");
    match first {
        "duo" => pc.plays("duo", "d1"),
        _ => laptop.plays("my-duo", "m1"),
    }
    match first {
        "duo" => laptop.plays("my-duo", "m1"),
        _ => pc.plays("duo", "d1"),
    }
    pc.plays("other", "o1");
    assert_eq!(deck.looks(), (strings(&["duo", "my-duo", "other"]), vec![]));
    Duo { store, pc, laptop, deck, _tmp: tmp, _turn: turn }
}

impl Duo {
    /// The PC finds out which game it has: the two cards are one game from
    /// here on, and nobody has joined them yet.
    fn turns_out(&self, content: &str) {
        self.pc.finds("duo", "Duo");
        self.pc.plays("duo", content);
        assert!(self.store.record("duo").ids.contains(&"ludusavi:duo".to_string()));
        assert!(self.cards().len() == 2);
    }

    /// The cards of the game that are not part of another.
    fn cards(&self) -> Vec<GameRecord> {
        ["duo", "my-duo"].iter().map(|id| self.store.record(id)).filter(|r| r.merged_into.is_none()).collect()
    }

    /// Another game is played, which joins them: this version does.
    fn joins(&self) -> GameRecord {
        self.pc.plays("other", "o2");
        assert_eq!(self.cards().len(), 1);
        self.cards().remove(0)
    }

    /// Joined by 1.1.1, which gives the card that stays the tags of both.
    fn joined_by_1_1_1(&self) -> GameRecord {
        let before = BTreeMap::from(["duo", "my-duo"].map(|id| (id, self.store.record(id).tags)));
        let mut card = self.joins();
        card.tags = before[card.id.as_str()].clone();
        for (_, tags) in before.iter().filter(|(id, _)| **id != card.id) {
            card.tags.extend(tags.iter().filter(|t| !card.tags.contains(t)).cloned().collect::<Vec<_>>());
        }
        self.store.put(&card);
        card
    }
}

/// Which of the two cards is made first, and so stays.
const FIRST: [&str; 2] = ["duo", "my-duo"];

/// Every device has the game in its library, nothing says that it was
/// deleted, and its saves are all there long after.
fn is_in_use(duo: &Duo) {
    let all = (strings(&["duo", "my-duo", "other"]), vec![]);
    assert_eq!(duo.deck.looks(), all);
    assert_eq!(duo.laptop.looks(), all);
    assert!(duo.cards().iter().all(|card| shelf::deleted_at(&card.tags).is_none()));
    let there = duo.store.of_the_game();
    assert_eq!(duo.deck.cleans_up(Utc::now() + Duration::days(31)), 0);
    assert_eq!(duo.store.of_the_game(), there);
}

/// The game is in 「最近删除」 on every device until 30 days after `day`, and
/// then nothing of it is left in the cloud.
fn goes_for_good(duo: &Duo, day: DateTime<Utc>) {
    let gone = (strings(&["other"]), strings(&["duo", "my-duo"]));
    assert_eq!(duo.deck.looks(), gone);
    assert_eq!(duo.laptop.looks(), gone);
    let there = duo.store.of_the_game();
    assert_eq!(duo.deck.cleans_up(day + Duration::days(30) - Duration::milliseconds(2)), 0);
    assert_eq!(duo.store.of_the_game(), there);
    assert!(duo.deck.cleans_up(day + Duration::days(30) + Duration::milliseconds(2)) > 0);
    assert_eq!(duo.store.of_the_game(), Vec::<String>::new());
    assert_eq!(duo.deck.looks(), (strings(&["other"]), vec![]));
}

#[test]
fn a_game_in_use_stays_when_its_deleted_card_becomes_part_of_it() {
    for first in FIRST {
        let duo = duo(first);
        duo.deck.deletes(&["my-duo"]).unwrap();
        assert_eq!(duo.deck.shows(), (strings(&["duo", "other"]), strings(&["my-duo"])));
        duo.turns_out("d2");
        assert_eq!(duo.joins().id, first);
        is_in_use(&duo);
        // And it goes on as before.
        duo.pc.plays("duo", "d3");
        assert_eq!(duo.store.versions("games/duo/saves/main"), 3);
        assert_eq!(duo.store.versions("games/my-duo/saves/main"), 1);
    }
}

/// Ludonimbus 1.1.1 marks the card in use as deleted. Nobody plays the game
/// for a month: its saves stay all the same.
#[test]
fn a_game_in_use_that_1_1_1_marked_as_deleted_comes_back() {
    for first in FIRST {
        let duo = duo(first);
        duo.turns_out("d2");
        let day = duo.deck.deletes_with_1_1_1("my-duo");
        let card = duo.joined_by_1_1_1();
        assert_eq!((card.id.as_str(), shelf::deleted_at(&card.tags).is_some()), (first, true));

        // A list from before the update says so too: it is looked at again
        // before anything is deleted.
        duo.deck.here();
        let marked = BTreeMap::from(["duo", "my-duo"].map(|id| (id.to_string(), card.tags.clone())));
        savelib::remember_tags(&config::load().unwrap(), &marked);
        assert_eq!(duo.deck.shows(), (strings(&["other"]), strings(&["duo", "my-duo"])));
        let there = duo.store.of_the_game();
        assert_eq!(duo.deck.cleans_up(day + Duration::days(31)), 0);
        assert_eq!(cloudtrash::purge(&duo.deck.ctx(), "my-duo").unwrap(), Purged::NotDeleted);
        assert_eq!(duo.store.of_the_game(), there);

        is_in_use(&duo);
        // Written once, and never again while nothing is wrong.
        assert_eq!(duo.cards()[0].rev, card.rev + 1);
    }
}

/// It comes back with what any device does with the cloud: a device in whose
/// window nobody looks puts it back as well.
#[test]
fn the_next_upload_puts_a_game_in_use_back() {
    for first in FIRST {
        for played in ["other", "duo"] {
            let duo = duo(first);
            duo.turns_out("d2");
            duo.deck.deletes_with_1_1_1("my-duo");
            let card = duo.joined_by_1_1_1();
            // The PC knows where the game played has its saves, and its card
            // learns something with this upload.
            duo.pc.ctx().cloud().unwrap().place(played).unwrap();
            duo.pc.change(|c| c.game_mut(played).unwrap().game = Some("link:both".into()));
            duo.pc.plays(played, "o3");
            let now = duo.cards().remove(0);
            assert_eq!(now.tags, Vec::<String>::new());
            if played == "other" {
                assert_eq!(now, GameRecord { tags: vec![], rev: card.rev + 1, updated_at: now.updated_at, ..card });
            } else {
                assert!(now.ids.contains(&"link:both".to_string()));
            }
            is_in_use(&duo);
        }
    }
}

/// A cloud this version may only read: the game shows, and nothing is
/// written.
#[test]
fn a_cloud_of_a_newer_version_is_only_read() {
    let duo = duo("duo");
    duo.turns_out("d2");
    duo.deck.deletes_with_1_1_1("my-duo");
    let card = duo.joined_by_1_1_1();
    let mut format: serde_json::Value = serde_json::from_slice(&duo.store.inner.peek("format.json").unwrap()).unwrap();
    format["requires"] = serde_json::json!(["something-new"]);
    duo.store.inner.put("format.json", &serde_json::to_vec(&format).unwrap());
    // It never saw the cloud before.
    let tv = Device::new(duo._tmp.path(), &duo.store, "TV");
    assert_eq!(tv.looks(), (strings(&["duo", "my-duo", "other"]), vec![]));
    assert_eq!(duo.cards(), [card]);
}

/// A favourite set before this device looked at the cards again: it doesn't
/// take over what the card wrongly says.
#[test]
fn a_shelf_set_on_a_game_in_use_does_not_hide_it() {
    let duo = duo("duo");
    duo.turns_out("d2");
    let all = duo.pc.looks();
    duo.deck.deletes_with_1_1_1("my-duo");
    let card = duo.joined_by_1_1_1();
    assert!(shelf::deleted_at(&card.tags).is_some());
    let set = shelf::set(&duo.pc.ctx(), &strings(&["duo"]), shelf::FAVORITE, true).unwrap();
    assert_eq!(set["duo"], [shelf::FAVORITE]);
    assert_eq!(duo.cards()[0].tags, [shelf::FAVORITE]);
    assert_eq!(duo.pc.shows(), all);
    is_in_use(&duo);
}

/// While the card can't be written the game shows all the same.
#[test]
fn a_game_in_use_shows_while_its_card_cannot_be_written() {
    let duo = duo("my-duo");
    duo.turns_out("d2");
    duo.deck.deletes_with_1_1_1("my-duo");
    let card = duo.joined_by_1_1_1();
    *duo.store.locked.lock().unwrap() = true;
    assert_eq!(duo.deck.looks(), (strings(&["duo", "my-duo", "other"]), vec![]));
    assert_eq!(duo.cards(), [card]);
    *duo.store.locked.lock().unwrap() = false;
    is_in_use(&duo);
}

/// Both deleted, one a while after the other: they go by the later day,
/// whichever card stays and whoever joins them.
#[test]
fn a_game_whose_cards_were_both_deleted_goes_by_the_later_day() {
    for first in FIRST {
        for last in FIRST {
            for by_1_1_1 in [false, true] {
                let duo = duo(first);
                duo.turns_out("d2");
                duo.pc.removes("duo");
                duo.laptop.removes("my-duo");
                duo.deck.deletes(&[if last == "duo" { "my-duo" } else { "duo" }]).unwrap();
                std::thread::sleep(std::time::Duration::from_millis(5));
                let day = duo.deck.deletes(&[last]).unwrap();
                match by_1_1_1 {
                    true => duo.joined_by_1_1_1(),
                    false => duo.joins(),
                };
                goes_for_good(&duo, day);
            }
        }
    }
}

/// Deleted in one go, before a device joins them and after.
#[test]
fn a_game_deleted_with_both_its_cards_stays_deleted() {
    for first in FIRST {
        for by_1_1_1 in [false, true] {
            let duo = duo(first);
            duo.turns_out("d2");
            duo.pc.removes("duo");
            duo.laptop.removes("my-duo");
            let day = duo.deck.deletes(&["duo", "my-duo"]).unwrap();
            match by_1_1_1 {
                true => duo.joined_by_1_1_1(),
                false => duo.joins(),
            };
            goes_for_good(&duo, day + Duration::milliseconds(1));
        }
    }
}

/// One card by the time it is deleted, and the clock of the device that
/// joined the two is an hour ahead. It is deleted all the same, on the day it
/// was: a version uploaded later within that hour brings it back, one from
/// before doesn't.
#[test]
fn a_clock_that_is_ahead_has_no_say_in_what_is_deleted() {
    for first in FIRST {
        for played_after_an_earlier_deletion in [false, true] {
            for still_played in [false, true] {
                let duo = duo(first);
                if played_after_an_earlier_deletion {
                    duo.deck.deletes(&["my-duo"]).unwrap();
                    duo.laptop.plays("my-duo", "m2");
                }
                duo.turns_out("d2");
                duo.pc.removes("duo");
                duo.joins();
                for id in ["duo", "my-duo"] {
                    duo.store.put(&GameRecord { updated_at: Some(Utc::now() + Duration::hours(1)), ..duo.store.record(id) });
                }
                duo.deck.looks();
                let day = duo.deck.deletes(&["my-duo", "duo"]).unwrap();
                if still_played {
                    duo.laptop.plays("my-duo", "m3");
                    assert_eq!(duo.deck.looks(), (strings(&["other"]), strings(&["duo", "my-duo"])));
                    assert_eq!(duo.deck.cleans_up(day + Duration::days(31)), 0);
                    is_in_use(&duo);
                } else {
                    duo.laptop.removes("my-duo");
                    goes_for_good(&duo, day + Duration::milliseconds(1));
                }
            }
        }
    }
}

/// Three cards that became one, the second part of the first and then the
/// first of the third: deleted with all of them, and nothing stays behind.
#[test]
fn a_game_that_had_three_cards_goes_with_all_of_them() {
    for first in FIRST {
        let duo = duo(first);
        duo.turns_out("d2");
        duo.pc.removes("duo");
        duo.laptop.removes("my-duo");
        let card = duo.joins();
        let part = if first == "duo" { "my-duo" } else { "duo" };
        let hour = Some(Utc::now() + Duration::hours(1));
        duo.store.put(&GameRecord { id: "old-duo".into(), merged_into: Some(part.into()), updated_at: hour, ..card });
        duo.deck.looks();
        let day = duo.deck.deletes(&["my-duo", "duo"]).unwrap();
        goes_for_good(&duo, day + Duration::milliseconds(2));
    }
}

/// Another device joins the two cards at the very moment one of them is
/// deleted: the game in use isn't deleted with it.
#[test]
fn a_card_deleted_while_it_becomes_part_of_another_goes_alone() {
    for first in FIRST {
        let duo = duo(first);
        duo.turns_out("d2");
        // The deletion has looked at the cards, and reads the one again that
        // it is about to write.
        let (pc, deck) = (duo.pc.clone(), duo.deck.clone());
        let joins = move || {
            pc.plays("other", "o2");
            deck.here();
        };
        *duo.store.between.lock().unwrap() = Some(("library/my-duo.json", 2, Box::new(joins)));
        duo.deck.deletes(&["my-duo"]).unwrap();
        assert_eq!((duo.cards().len(), duo.cards()[0].id.as_str()), (1, first));
        assert!(shelf::deleted_at(&duo.store.record("my-duo").tags).is_some());
        is_in_use(&duo);
    }
}

/// What was read a moment ago isn't enough, neither to delete a game nor to
/// let it go for good: the cards are read again.
#[test]
fn the_cards_are_read_again_before_anything_is_deleted() {
    // Joined since.
    let duo = duo("my-duo");
    duo.turns_out("d2");
    duo.deck.looks();
    let ctx = duo.deck.ctx();
    assert_eq!(ctx.cloud().unwrap().library().unwrap().records.len(), 3);
    duo.joins();
    duo.deck.here();
    assert!(cloudtrash::delete(&ctx, &strings(&["my-duo"]), Utc::now()).is_err());
    is_in_use(&duo);
    // And after it was deleted.
    cloudtrash::delete(&ctx, &strings(&["duo", "my-duo"]), Utc::now()).unwrap();
    assert!(shelf::deleted_at(&ctx.cloud().unwrap().record_tags().unwrap()["duo"]).is_some());
    drop(duo);

    // Both deleted, then one put back, and joined by 1.1.1.
    let duo = self::duo("my-duo");
    duo.turns_out("d2");
    duo.pc.removes("duo");
    duo.laptop.removes("my-duo");
    duo.deck.deletes(&["my-duo"]).unwrap();
    duo.deck.deletes(&["duo"]).unwrap();
    let ctx = duo.deck.ctx();
    assert_eq!(ctx.cloud().unwrap().library().unwrap().records.len(), 3);
    cloudtrash::restore(&duo.laptop.ctx(), &strings(&["duo"])).unwrap();
    duo.joined_by_1_1_1();
    duo.deck.here();
    assert_eq!(cloudtrash::purge(&ctx, "my-duo").unwrap(), Purged::NotDeleted);
    is_in_use(&duo);
}

/// A card that 1.1.1 marked as deleted turns out to be the same game as an
/// older one: it becomes part of that one at once, and the game is in use.
#[test]
fn a_marked_card_in_use_becomes_part_of_an_older_one() {
    for deleted in [false, true] {
        let duo = duo("duo");
        duo.turns_out("d2");
        let day = duo.deck.deletes_with_1_1_1("my-duo");
        let card = duo.joined_by_1_1_1();
        let mut old = GameRecord { id: "old-duo".into(), folders: strings(&["old-duo"]), tags: vec![], ..card };
        old.created_at = old.created_at.map(|t| t - Duration::days(1));
        old.lines.truncate(1);
        old.lines[0].path = "games/old-duo/saves/main".into();
        if deleted {
            old.tags.push(mark(day - Duration::hours(1)));
        }
        duo.store.put(&old);
        duo.pc.plays("other", "o3");
        assert_eq!(duo.store.record("duo").merged_into.as_deref(), Some("old-duo"));
        assert_eq!(duo.store.record("old-duo").tags, Vec::<String>::new());
        is_in_use(&duo);
    }
}

/// A version uploaded after its card was deleted: a device still has the game.
/// That the other card was deleted later doesn't change it, and what was
/// played on the other one until then says nothing.
#[test]
fn an_upload_after_the_deletion_still_brings_it_back() {
    for first in FIRST {
        for by_1_1_1 in [false, true] {
            for still_played in [false, true] {
                let duo = duo(first);
                duo.deck.deletes(&["my-duo"]).unwrap();
                if still_played {
                    duo.laptop.plays("my-duo", "m2");
                }
                duo.turns_out("d2");
                duo.pc.removes("duo");
                duo.laptop.removes("my-duo");
                let day = duo.deck.deletes(&["duo"]).unwrap();
                match by_1_1_1 {
                    true => duo.joined_by_1_1_1(),
                    false => duo.joins(),
                };
                if still_played {
                    assert_eq!(duo.deck.looks(), (strings(&["other"]), strings(&["duo", "my-duo"])));
                    let there = duo.store.of_the_game();
                    assert_eq!(duo.deck.cleans_up(day + Duration::days(31)), 0);
                    assert_eq!(duo.store.of_the_game(), there);
                    is_in_use(&duo);
                } else {
                    goes_for_good(&duo, day);
                }
            }
        }
    }
}

/// Two games of the library on one card in the cloud (the user keeps them
/// apart, or the page is from before they were joined): one can't be deleted
/// without the other.
#[test]
fn a_card_is_deleted_with_every_game_on_it_or_not_at_all() {
    let refused = |device: &Device, keys: &[&str], name: &str| {
        let e = format!("{:#}", device.deletes(keys).unwrap_err());
        assert!(e.contains(name), "{e}");
    };
    for first in FIRST {
        let duo = duo(first);
        duo.turns_out("d2");
        let card = duo.joins();
        duo.deck.looks();
        // Managed on the PC, whatever the card is called by now.
        refused(&duo.pc, &["my-duo"], "Duo");
        refused(&duo.pc, &["my-duo", "duo"], "Duo");
        refused(&duo.deck, &["my-duo"], "Duo");
        refused(&duo.deck, &["duo"], "My Duo");
        assert_eq!(duo.cards(), [card]);

        // Both: deleted, though neither was by itself.
        let day = duo.deck.deletes(&["my-duo", "duo"]).unwrap();
        // Again, from a page that is older: by the last day.
        assert!(duo.laptop.deletes(&["my-duo", "duo"]).is_err());
        duo.pc.removes("duo");
        duo.laptop.removes("my-duo");
        duo.laptop.looks();
        assert_eq!(shelf::deleted_at(&duo.cards()[0].tags), Some(ms(day + Duration::milliseconds(1))));
        let day = duo.pc.deletes(&["my-duo", "duo"]).unwrap() + Duration::milliseconds(1);
        assert_eq!(duo.cards()[0].tags, [mark(day)]);
        goes_for_good(&duo, day);
    }
}

/// The page is from before the two were joined, and has one of them in
/// 「最近删除」: there is nothing more to select on it.
#[test]
fn the_rest_of_a_game_is_deleted_from_an_older_page() {
    for first in FIRST {
        let duo = duo(first);
        duo.deck.deletes(&["my-duo"]).unwrap();
        duo.turns_out("d2");
        duo.joins();
        duo.pc.removes("duo");
        duo.laptop.removes("my-duo");
        assert_eq!(duo.deck.shows(), (strings(&["duo", "other"]), strings(&["my-duo"])));
        let day = duo.deck.deletes(&["duo"]).unwrap();
        goes_for_good(&duo, day + Duration::milliseconds(1));
    }
}

/// While the card that became part of it can't be read, nobody knows whether
/// the game was deleted: nothing goes for good.
#[test]
fn nothing_goes_for_good_while_a_card_cannot_be_read() {
    let duo = duo("duo");
    duo.turns_out("d2");
    let day = duo.deck.deletes_with_1_1_1("my-duo");
    duo.joined_by_1_1_1();
    let part = duo.store.inner.peek("library/my-duo.json").unwrap();
    duo.store.inner.put("library/my-duo.json", b"{");
    duo.deck.looks();
    let there = duo.store.of_the_game();
    assert_eq!(duo.deck.cleans_up(day + Duration::days(31)), 0);
    assert!(cloudtrash::purge(&duo.deck.ctx(), "duo").is_err());
    assert_eq!(duo.store.of_the_game(), there);
    duo.store.inner.put("library/my-duo.json", &part);
    is_in_use(&duo);
}

/// Put back by the user, the game is in use, and stays so.
#[test]
fn a_game_made_of_two_deleted_cards_can_be_put_back() {
    for first in FIRST {
        for by_1_1_1 in [false, true] {
            let duo = duo(first);
            duo.turns_out("d2");
            duo.pc.removes("duo");
            duo.laptop.removes("my-duo");
            duo.deck.deletes(&["my-duo"]).unwrap();
            duo.deck.deletes(&["duo"]).unwrap();
            match by_1_1_1 {
                true => duo.joined_by_1_1_1(),
                false => duo.joins(),
            };
            duo.deck.looks();
            cloudtrash::restore(&duo.deck.ctx(), &strings(&["duo", "my-duo"])).unwrap();
            is_in_use(&duo);
        }
    }
}
