//! Where the packs of a game are, for a device that may not know all of its
//! folders ([`ludonimbus_core::cloud::whereabouts`]): what the cards say of a
//! game, when they are asked, and what is told apart where a pack isn't
//! found: gone, damaged, not to be had right now, or nobody can tell.

use anyhow::{anyhow, Result};
use chrono::{DateTime, Duration, TimeZone, Utc};
use ludonimbus_core::cloud::library::{self, Library, LibraryCache};
use ludonimbus_core::cloud::line::{self, LineCache};
use ludonimbus_core::cloud::memory::{Counts, Memory};
use ludonimbus_core::cloud::packs::{self, LocalFile, Policy};
use ludonimbus_core::cloud::retention;
use ludonimbus_core::cloud::saves::{self, Cleaned, Open, Place, Repair, Repairs, Sources};
use ludonimbus_core::cloud::store::{Entry, Store};
use ludonimbus_core::cloud::v2::{self, FileRef, GameRecord, Manifest};
use ludonimbus_core::cloud::whereabouts::{Cards, Game, Search, Taken};
use ludonimbus_core::cloud::{self, Unavailable};
use std::cell::Cell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use tempfile::TempDir;

fn at(minutes: i64) -> DateTime<Utc> {
    Utc.timestamp_opt(1_780_000_000 + minutes * 60, 0).unwrap()
}

// ------------------------------------------------- what the cards say

/// Hades twice, from two stores, and another game.
struct Shelf {
    store: Memory,
}

impl Shelf {
    fn new() -> Shelf {
        let shelf = Shelf { store: Memory::new() };
        shelf.adds("hades", "Hades", "ludusavi:hades", 0);
        shelf.adds("hades-gog", "Hades", "ludusavi:hades", 5);
        shelf.adds("celeste", "Celeste", "steam:504230", 6);
        shelf
    }

    fn adds(&self, id: &str, name: &str, known_as: &str, minute: i64) {
        let mut card = library::new_record(name, &[known_as.to_string()], "pc", "d-a", at(minute));
        card.id = id.into();
        card.folders = vec![id.into()];
        card.lines[0].path = v2::line_dir(id, library::MAIN_LINE);
        self.puts(&card);
    }

    fn puts(&self, card: &GameRecord) {
        self.store.put(&v2::game_record_path(&card.id), &serde_json::to_vec(card).unwrap());
    }

    fn card(&self, id: &str) -> GameRecord {
        library::read(&self.store, id).unwrap().unwrap()
    }

    fn change(&self, id: &str, change: impl Fn(&mut GameRecord)) {
        let mut card = self.card(id);
        change(&mut card);
        self.puts(&card);
    }

    fn cards(&self) -> Library {
        library::load(&self.store, &mut LibraryCache::default()).unwrap()
    }

    /// The two cards of Hades become one, which keeps both lines apart.
    /// What each card is then.
    fn joins(&self) -> [GameRecord; 2] {
        let joined = library::dedupe_with(&self.cards().records, &|_, _| false).remove(0);
        assert_eq!((joined.survivor.id.as_str(), joined.losers.len()), ("hades", 1));
        [joined.survivor, joined.losers[0].clone()]
    }

    /// What the cards say of the game with the line at `place`, and which of
    /// them were read one by one for it.
    fn says(&self, library: &Library, place: &Place, named: &[&str]) -> (Game, u32) {
        self.store.take();
        let game = Game::of(&self.store, library, place, &set(named)).unwrap();
        let c = self.store.take();
        assert_eq!(c.total(), c.read, "it only reads");
        (game, c.read)
    }
}

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// The first line of `card`, as a device knows it that read the card then.
fn first_line(card: &GameRecord) -> Place {
    Place::of(card, &card.lines[0])
}

/// The folders of the lines the cards name: `games/<folder>/...`.
fn dirs(game: &Game) -> Vec<Vec<String>> {
    game.lines.iter().map(|l| l.dirs.clone()).collect()
}

const STEAM_LINE: &str = "games/hades/saves/main";
const GOG_LINE: &str = "games/hades-gog/saves/main";

/// Whichever of the cards a device knew its line from, all that became one
/// with it belongs to the game: also in the middle of two writes, and where a
/// card lost what another device had written into it.
#[test]
fn a_game_is_all_that_hangs_together() {
    let shelf = Shelf::new();
    let gog = first_line(&shelf.card("hades-gog"));
    let steam = first_line(&shelf.card("hades"));
    let (alone, asked) = shelf.says(&shelf.cards(), &gog, &[]);
    assert_eq!(
        (alone, asked),
        (Game { cards: set(&["hades-gog"]), lines: vec![gog.clone()], folders: vec!["hades-gog".into()], unsure: None }, 0),
        "the same name and id don't make them one: a card does"
    );

    // The one that stays is written first. Until the other is, both are cards.
    let [survivor, loser] = shelf.joins();
    let both = |known: &Place, named: &[&str], what: &str| {
        let (game, asked) = shelf.says(&shelf.cards(), known, named);
        assert_eq!(asked, 0, "{what}");
        assert_eq!(game.cards, set(&["hades", "hades-gog"]), "{what}");
        assert_eq!(game.folders.iter().cloned().collect::<BTreeSet<_>>(), set(&["hades", "hades-gog"]), "{what}");
        assert_eq!(dirs(&game).into_iter().collect::<BTreeSet<_>>(), [vec![STEAM_LINE.to_string()], vec![GOG_LINE.to_string()]].into(), "{what}");
        assert_eq!(game.unsure, None, "{what}");
        game
    };
    shelf.puts(&survivor);
    both(&gog, &[], "after the first write");
    both(&steam, &[], "after the first write, the other line");
    shelf.puts(&loser);
    both(&gog, &[], "known from before");
    both(&steam, &[], "known from before, the other line");
    let now = Place::of(&survivor, survivor.lines.iter().find(|l| l.path == GOG_LINE).unwrap());
    let game = both(&now, &[], "as the card has it");
    // The card's own lines say how its versions are named now.
    assert_eq!(game.lines.iter().map(|l| l.game.as_str()).collect::<Vec<_>>(), ["hades", "hades"]);

    // Two devices wrote the card at the same moment, and what one of them
    // added is lost: the card it is from still says where the line was.
    let lost = |card: &mut GameRecord| {
        card.lines.truncate(1);
        card.folders.truncate(1);
    };
    shelf.change("hades", lost);
    both(&gog, &[], "lost on the card that stays");
    both(&steam, &[], "lost on the card that stays, the other line");
    // Nothing links them any more, and a version says which card it was made
    // on.
    shelf.change("hades-gog", |card| card.merged_into = None);
    assert_eq!(shelf.says(&shelf.cards(), &gog, &[]).0.cards, set(&["hades-gog"]));
    both(&gog, &["hades"], "named by a version");

    // Records that each name the other as what they became: no endless loop.
    shelf.change("hades-gog", |card| card.merged_into = Some("hades".into()));
    shelf.change("hades", |card| card.merged_into = Some("hades-gog".into()));
    both(&gog, &[], "a circle");
}

/// What a device knew of a line counts with what the cards say now: the card
/// it had the line from may be gone, or not be there yet.
#[test]
fn what_was_known_of_the_line_counts_too() {
    let shelf = Shelf::new();
    let [survivor, _] = shelf.joins();
    let gog = first_line(&shelf.card("hades-gog"));
    let on_both = Place::of(&survivor, survivor.lines.iter().find(|l| l.path == GOG_LINE).unwrap());
    let both = set(&["hades", "hades-gog"]);

    // The card the line was on is gone. The other says that the line is its.
    shelf.puts(&survivor);
    shelf.store.remove("library/hades-gog.json").unwrap();
    let (game, asked) = shelf.says(&shelf.cards(), &gog, &[]);
    assert_eq!((dirs(&game), asked), (vec![vec![STEAM_LINE.to_string()], vec![GOG_LINE.to_string()]], 1));
    assert_eq!(game.folders.iter().cloned().collect::<BTreeSet<_>>(), both);
    assert!(game.unsure.is_some_and(|why| why.contains("hades-gog")), "the card it was on may say more");

    // The other way round: the card the device has the line from isn't there,
    // and the one that is doesn't name it.
    let shelf = Shelf::new();
    let card = shelf.store.peek("library/hades.json").unwrap();
    shelf.store.remove("library/hades.json").unwrap();
    let (game, asked) = shelf.says(&shelf.cards(), &on_both, &[]);
    assert_eq!((dirs(&game), asked), (vec![vec![GOG_LINE.to_string()]], 1));
    assert_eq!(game.folders.iter().cloned().collect::<BTreeSet<_>>(), both, "a folder no card names any more");
    assert!(game.unsure.is_some_and(|why| why.contains("hades")));
    let behind = shelf.cards();
    shelf.store.put("library/hades.json", &card);
    let (game, asked) = shelf.says(&behind, &on_both, &[]);
    assert_eq!((dirs(&game).len(), game.unsure, asked), (2, None, 1), "it was only not listed");
}

/// The lines come as the card that is in use has them, whatever the order the
/// cards are listed in.
#[test]
fn the_card_in_use_comes_first() {
    let shelf = Shelf::new();
    let gog = first_line(&shelf.card("hades-gog"));
    let [survivor, loser] = shelf.joins();
    shelf.puts(&survivor);
    shelf.puts(&loser);
    let mut listed = shelf.cards();
    for _ in 0..2 {
        let (game, _) = shelf.says(&listed, &gog, &[]);
        assert_eq!(game.lines, survivor.lines.iter().map(|l| Place::of(&survivor, l)).collect::<Vec<_>>());
        listed.records.reverse();
    }
}

/// A line is in a folder of the game's, whether the card names it or not. One
/// of 0.6 has its packs beside its versions: there is no folder of packs.
#[test]
fn the_folder_of_a_line_is_one_of_the_games() {
    let shelf = Shelf::new();
    let steam = first_line(&shelf.card("hades"));
    let [survivor, _] = shelf.joins();
    shelf.store.remove("library/hades-gog.json").unwrap();
    shelf.puts(&GameRecord { folders: vec!["hades".into()], ..survivor });
    assert_eq!(shelf.says(&shelf.cards(), &steam, &[]).0.folders, ["hades", "hades-gog"]);
    shelf.change("hades", |card| card.lines[1].path = v2::legacy_dir("hades-0"));
    let (game, _) = shelf.says(&shelf.cards(), &steam, &[]);
    assert_eq!(dirs(&game), [[STEAM_LINE.to_string()], [v2::legacy_dir("hades-0")]]);
    assert_eq!(game.folders, ["hades"]);
}

/// Joined as one history the line reads both folders: it is one line, and it
/// isn't there a second time from the card it was on.
#[test]
fn a_line_that_reads_two_folders_is_one() {
    let shelf = Shelf::new();
    let gog = first_line(&shelf.card("hades-gog"));
    let joined = library::dedupe(&shelf.cards().records).remove(0);
    assert_eq!(joined.survivor.lines[0].also, [GOG_LINE]);
    shelf.puts(&joined.survivor);
    shelf.puts(&joined.losers[0]);
    let mut listed = shelf.cards();
    for _ in 0..2 {
        let (game, _) = shelf.says(&listed, &gog, &[]);
        assert_eq!(dirs(&game), [[STEAM_LINE, GOG_LINE]]);
        assert_eq!(game.folders, ["hades", "hades-gog"]);
        listed.records.reverse();
    }
}

/// A program that syncs the cloud's folder keeps both files when two devices
/// write a card at once. The one it renamed is no card, and says all the same
/// where the game's packs may be.
#[test]
fn a_copy_of_a_card_counts_where_packs_are_looked_for() {
    let shelf = Shelf::new();
    let [survivor, _] = shelf.joins();
    shelf.store.put("library/hades (PC's conflicted copy).json", &serde_json::to_vec(&survivor).unwrap());
    let gog = first_line(&shelf.card("hades-gog"));
    let library = shelf.cards();
    assert_eq!(library.records.len(), 3);
    let (game, _) = shelf.says(&library, &gog, &[]);
    assert_eq!(game.folders.iter().cloned().collect::<BTreeSet<_>>(), set(&["hades", "hades-gog"]));
    assert_eq!(game.lines[0], gog, "the card before the copy");
    assert_eq!(dirs(&game), [[GOG_LINE], [STEAM_LINE]]);
    assert_eq!(game.unsure, None);

    // Of another game: nothing to do with this one.
    let celeste = first_line(&shelf.card("celeste"));
    assert_eq!(shelf.says(&library, &celeste, &[]).0.folders, ["celeste"]);

    // The card itself isn't there: a copy says what it says, and doesn't stand
    // in for it.
    shelf.store.remove("library/hades.json").unwrap();
    let (game, asked) = shelf.says(&shelf.cards(), &gog, &[]);
    assert_eq!((dirs(&game), asked), (vec![vec![GOG_LINE.to_string()], vec![STEAM_LINE.to_string()]], 1));
    assert!(game.unsure.is_some_and(|why| why.contains("hades")));
}

/// A card nobody understands may be one of the game's, whatever its name. A
/// file that is something else is no card.
#[test]
fn a_card_that_is_a_riddle_makes_the_game_unsure() {
    let shelf = Shelf::new();
    let [survivor, loser] = shelf.joins();
    shelf.puts(&survivor);
    shelf.puts(&loser);
    let gog = first_line(&shelf.card("hades-gog"));
    for (file, holds) in [("index.json", r#"{"v":1}"#), ("notes.txt", "x"), (".hades.json", "half a"), ("hades.json.tmp", "half a")] {
        shelf.store.put(&format!("library/{file}"), holds.as_bytes());
    }
    assert_eq!(shelf.says(&shelf.cards(), &gog, &[]).0.unsure, None, "none of them is a card");

    let whole = shelf.store.peek("library/celeste.json").unwrap();
    for half in [&b"{"[..], b"", b"\0\0\0\0", br#"{"id":"celeste"}"#, br#"{"id":7,"name":"Celeste"}"#] {
        shelf.store.put("library/celeste.json", half);
        let (game, asked) = shelf.says(&shelf.cards(), &gog, &[]);
        assert!(game.unsure.as_ref().is_some_and(|why| why.contains("celeste")), "{half:?}: {:?}", game.unsure);
        assert_eq!((game.folders.len(), asked), (2, 0), "{half:?}: what the others say holds");
    }
    // One of its own is the one to name.
    shelf.store.put("library/hades.json", b"{");
    let (game, asked) = shelf.says(&shelf.cards(), &gog, &[]);
    assert!(game.unsure.as_ref().is_some_and(|why| why.contains("hades")), "{:?}", game.unsure);
    assert_eq!((game.folders, asked), (vec!["hades-gog".to_string()], 0));
    // One whose places lead out of the game's folders isn't followed.
    shelf.store.put("library/celeste.json", &whole);
    shelf.puts(&GameRecord { folders: vec!["..".into()], ..survivor.clone() });
    let (game, _) = shelf.says(&shelf.cards(), &gog, &[]);
    assert_eq!(game.folders, ["hades-gog"]);
    assert!(game.unsure.is_some());

    shelf.puts(&survivor);
    let (game, _) = shelf.says(&shelf.cards(), &gog, &[]);
    assert_eq!((game.folders.len(), game.unsure), (2, None));
}

/// A listing may be a moment behind, and a folder that another program syncs
/// may lack a file for longer. A card that is named and not in the listing is
/// asked for, once; one that isn't there leaves the question open.
#[test]
fn a_card_that_is_named_and_not_listed_is_asked_for() {
    let shelf = Shelf::new();
    let [survivor, loser] = shelf.joins();
    shelf.puts(&survivor);
    shelf.puts(&loser);
    let gog = first_line(&shelf.card("hades-gog"));
    let mut behind = shelf.cards();
    behind.records.retain(|r| r.id != "hades");
    let (game, asked) = shelf.says(&behind, &gog, &[]);
    assert_eq!((game.folders.len(), game.lines.len(), game.unsure, asked), (2, 2, None, 1), "the card it became part of");
    let (game, asked) = shelf.says(&behind, &gog, &["hades"]);
    assert_eq!((game.folders.len(), game.unsure, asked), (2, None, 1), "named twice, asked for once");

    // There, and not understood: listed or not.
    shelf.store.put("library/hades.json", b"{");
    let (game, asked) = shelf.says(&behind, &gog, &[]);
    assert_eq!(asked, 1);
    assert!(game.unsure.is_some_and(|why| why.contains("hades")));
    // Not there.
    shelf.store.remove("library/hades.json").unwrap();
    let (game, asked) = shelf.says(&shelf.cards(), &gog, &[]);
    assert_eq!((game.folders, asked), (vec!["hades-gog".to_string()], 1));
    assert!(game.unsure.is_some_and(|why| why.contains("hades")));
    // A name that would lead out of `library/` is asked for nowhere.
    shelf.puts(&survivor);
    let (game, asked) = shelf.says(&shelf.cards(), &gog, &["../hades"]);
    assert_eq!((game.folders.len(), asked), (2, 0));
    assert!(game.unsure.is_some());

    // No answer is one: nothing is known then.
    shelf.store.remove("library/hades.json").unwrap();
    let flaky = Flaky { inner: &shelf.store, refuses: vec![], unreachable: true.into() };
    let err = Game::of(&flaky, &behind, &gog, &BTreeSet::new()).unwrap_err();
    assert!(cloud::is_unavailable(&err), "{err:#}");
}

/// The cards are read when they are first needed, once for all that is asked,
/// and again only for a card nobody mentioned before.
#[test]
fn the_cards_are_read_once_for_what_is_done() {
    let read = Cell::new(0);
    let cards = Cards::new(|named| {
        read.set(read.get() + 1);
        Ok(Game { cards: named.iter().cloned().chain(["hades".into()]).collect(), ..Default::default() })
    });
    let made_on = |game: &str| Manifest { game: game.into(), ..Default::default() };
    assert_eq!(read.get(), 0, "nobody asked yet");
    assert_eq!(cards.game_of(&made_on("hades-gog")).unwrap().cards, set(&["hades", "hades-gog"]));
    assert_eq!(read.get(), 1, "the card a version names is part of the first question");
    cards.game().unwrap();
    cards.game_of(&made_on("hades")).unwrap();
    cards.game_of(&made_on("hades-gog")).unwrap();
    cards.game_of(&made_on("")).unwrap();
    assert_eq!(read.get(), 1);
    assert_eq!(cards.game_of(&made_on("hades-2")).unwrap().cards, set(&["hades", "hades-gog", "hades-2"]));
    assert_eq!(read.get(), 2, "all that were named so far count");
    cards.again().unwrap();
    assert_eq!(cards.game().unwrap().cards.len(), 3);
    assert_eq!(read.get(), 3);

    // No answer: asked once, and once more the next time.
    let failed = Cell::new(0);
    let cards = Cards::new(|_| {
        failed.set(failed.get() + 1);
        Err(Unavailable("offline".into()).into())
    });
    assert!(cards.game_of(&made_on("hades")).is_err());
    assert_eq!(failed.get(), 1);
    assert!(cards.game().is_err());
    assert_eq!(failed.get(), 2);
}

// ------------------------------------------------------- looking for packs

/// A cloud that refuses to hand out some files, or doesn't answer.
struct Flaky<'a> {
    inner: &'a Memory,
    refuses: Vec<String>,
    unreachable: AtomicBool,
}

impl Flaky<'_> {
    fn answer(&self, path: &str) -> Result<()> {
        if self.unreachable.load(Ordering::SeqCst) {
            return Err(Unavailable("timed out".into()).into());
        }
        match self.refuses.iter().any(|p| p == path) {
            true => Err(anyhow!("HTTP 403 for {path}")),
            false => Ok(()),
        }
    }
}

impl Store for Flaky<'_> {
    fn kind(&self) -> &'static str {
        "flaky"
    }
    fn label(&self) -> String {
        "flaky".to_string()
    }
    fn check(&self) -> Result<()> {
        Ok(())
    }
    fn list(&self, dir: &str) -> Result<Vec<Entry>> {
        self.answer(dir)?;
        self.inner.list(dir)
    }
    fn read(&self, path: &str) -> Result<Option<Vec<u8>>> {
        self.answer(path)?;
        self.inner.read(path)
    }
    fn download(&self, path: &str, dest: &Path) -> Result<()> {
        self.answer(path)?;
        self.inner.download(path, dest)
    }
    fn write(&self, path: &str, data: &[u8]) -> Result<()> {
        self.answer(path)?;
        self.inner.write(path, data)
    }
    fn upload(&self, path: &str, src: &Path) -> Result<()> {
        self.answer(path)?;
        self.inner.upload(path, src)
    }
    fn remove(&self, path: &str) -> Result<()> {
        self.answer(path)?;
        self.inner.remove(path)
    }
}

/// A version with one pack, in the second of a game's two folders.
struct Found {
    store: Memory,
    m: Manifest,
    whole: Vec<u8>,
    tmp: TempDir,
}

const DIR: &str = "games/hades-gog/saves/main";

impl Found {
    fn new() -> Found {
        let (store, tmp) = (Memory::new(), tempfile::tempdir().unwrap());
        let save = tmp.path().join("slot1.sav");
        std::fs::write(&save, b"far along").unwrap();
        let local = vec![LocalFile::from_disk("saves/slot1.sav", save).unwrap()];
        let id = ulid::Ulid::new().to_string();
        let plan = packs::plan(&id, &local, None, &Policy::default());
        let m = Manifest { id: id.clone(), v: 2, game: "hades".into(), line: "main".into(), files: plan.files, ..Default::default() };
        packs::upload(&store, "hades", &m, &local, &tmp.path().join("staging")).unwrap();
        let whole = store.peek(&v2::pack_path("hades", &id)).unwrap();
        Found { store, m, whole, tmp }
    }

    fn at(&self, folder: &str) -> String {
        v2::pack_path(folder, &self.m.id)
    }

    /// Takes the version's pack, and what it cost.
    fn take(&self, search: &mut Search<'_>) -> (Result<Taken>, Counts) {
        let files: Vec<&FileRef> = self.m.files.iter().collect();
        self.store.take();
        let taken = search.take(DIR, &self.m, &self.m.id, &files, &self.unpacked(), &self.tmp.path().join("pack.zip"));
        (taken, self.store.take())
    }

    fn unpacked(&self) -> PathBuf {
        self.tmp.path().join("unpacked")
    }

    /// The same pack where the save was `content`.
    fn with(&self, content: &[u8]) -> Vec<u8> {
        let (store, save) = (Memory::new(), self.tmp.path().join("other.sav"));
        std::fs::write(&save, content).unwrap();
        let local = vec![LocalFile::from_disk("saves/slot1.sav", save).unwrap()];
        let files = packs::plan(&self.m.id, &local, None, &Policy::default()).files;
        packs::upload(&store, "hades", &Manifest { files, ..self.m.clone() }, &local, &self.tmp.path().join("staging")).unwrap();
        store.peek(&self.at("hades")).unwrap()
    }

    fn is_here(&self) -> bool {
        std::fs::read(self.unpacked().join("saves/slot1.sav")).is_ok_and(|b| b == b"far along")
    }

    /// The line it is in, and the game's two folders.
    fn place(&self) -> Place {
        Place { game: "hades-gog".into(), line: "main".into(), folders: folders(&["hades-gog", "hades"]), dirs: vec![DIR.into()] }
    }

    /// A version with the same save in the line at `place`, its pack in
    /// `folder`.
    fn another(&self, place: &Place, folder: &str) -> String {
        let id = ulid::Ulid::new().to_string();
        line::write_manifest(&self.store, place.dir(), &Manifest { id: id.clone(), game: place.game.clone(), ..self.m.clone() }).unwrap();
        self.store.put(&v2::pack_path(folder, &id), &self.whole);
        id
    }

    /// The daily clean-up of the line at `place`, by a device with the saves
    /// `local`.
    fn clean(&self, store: &dyn Store, place: &Place, cards: &Cards<'_>, local: &dyn Fn() -> Vec<LocalFile>) -> Result<Cleaned> {
        let mut cache = LineCache::default();
        let mut lines = [Open { place, cache: &mut cache, bases: vec![] }];
        let repairs = Repairs { local, zips: &[], staging: self.tmp.path(), device_name: "A" };
        saves::clean_with(store, &mut lines, &retention::Policy::default(), Duration::days(7), Utc::now(), "d-a", cards, Some(repairs))
    }
}

fn folders(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// What the cards of the game say, for tests that don't need any.
fn say(folders_now: &[&str], unsure: Option<&str>) -> impl Fn(&BTreeSet<String>) -> Result<Game> {
    let game = Game { cards: set(&["hades", "hades-gog"]), folders: folders(folders_now), unsure: unsure.map(str::to_string), ..Default::default() };
    move |_| Ok(game.clone())
}

/// Every copy is looked at before one says that the version can't be had.
#[test]
fn one_bad_copy_says_nothing_about_the_others() {
    let f = Found::new();
    let cards = Cards::new(say(&["hades-gog", "hades"], None));
    let own = folders(&["hades-gog"]);

    // Not in the folder at hand: the cards name another.
    let mut search = Search::among(&f.store, &own, &cards);
    let (taken, c) = f.take(&mut search);
    assert!(matches!(taken.unwrap(), Taken::From(dir) if dir == "games/hades/packs"));
    assert_eq!((c.download, c.list), (2, 1));
    assert!(f.is_here());

    let cut_off = f.whole[..f.whole.len() / 2].to_vec();
    // One byte of the save itself: it comes after the name in front of it.
    let mut one_byte = f.whole.clone();
    let after = |at: usize| u16::from_le_bytes([f.whole[at], f.whole[at + 1]]) as usize;
    one_byte[30 + after(26) + after(28) + 1] ^= 1;
    for (what, bad) in
        [("another save", f.with(b"back then")), ("a longer one", f.with(b"far along and on")), ("cut off", cut_off), ("one byte", one_byte), ("empty", vec![])]
    {
        f.store.put(&f.at("hades-gog"), &bad);
        std::fs::remove_dir_all(f.unpacked()).unwrap();
        let (taken, c) = f.take(&mut Search::among(&f.store, &own, &cards));
        assert!(matches!(taken.unwrap(), Taken::From(dir) if dir == "games/hades/packs"), "{what}");
        assert_eq!((c.download, c.list), (2, 0), "{what}");
        assert!(f.is_here(), "{what}");

        // None that is whole: damaged, which isn't gone. Nor when it is the
        // only one.
        f.store.put(&f.at("hades"), &bad);
        let (taken, _) = f.take(&mut Search::among(&f.store, &own, &cards));
        assert!(matches!(taken.unwrap(), Taken::Damaged(..)), "{what}");
        f.store.remove(&f.at("hades")).unwrap();
        let (taken, c) = f.take(&mut Search::among(&f.store, &own, &cards));
        assert!(matches!(taken.unwrap(), Taken::Damaged(..)), "{what}");
        assert_eq!((c.download, c.list), (2, 1), "{what}");
        f.store.put(&f.at("hades"), &f.whole);
    }
}

/// Not found is one thing, gone another.
#[test]
fn a_pack_is_gone_only_when_every_folder_was_looked_through() {
    let f = Found::new();
    let both = folders(&["hades-gog", "hades"]);
    f.store.remove(&f.at("hades")).unwrap();
    let nowhere = |cards: Cards<'_>| match f.take(&mut Search::among(&f.store, &both, &cards)) {
        (Ok(Taken::Missing(gone)), c) => {
            assert_eq!((gone.pack.as_str(), c.download, c.list), (f.m.id.as_str(), 2, 2));
            gone
        }
        other => panic!("{other:?}"),
    };
    assert!(nowhere(Cards::new(say(&["hades-gog", "hades"], None))).is_certain());
    let gone = nowhere(Cards::new(say(&["hades-gog", "hades"], Some("a riddle"))));
    assert!(!gone.is_certain());
    assert!(gone.to_string().contains("a riddle"), "{gone}");
    let e = anyhow::Error::from(gone).context("fetching it");
    assert!(packs::missing_pack(&e).is_some() && packs::gone_pack(&e).is_none());

    // The cards name a third one.
    f.store.put(&f.at("hades-old"), &f.whole);
    let cards = Cards::new(say(&["hades-gog", "hades", "hades-old"], None));
    assert!(matches!(f.take(&mut Search::among(&f.store, &both, &cards)), (Ok(Taken::From(dir)), _) if dir == "games/hades-old/packs"));
    // Nobody could be asked.
    let offline = Cards::new(|_| Err(Unavailable("offline".into()).into()));
    let (taken, _) = f.take(&mut Search::among(&f.store, &both, &offline));
    assert!(cloud::is_unavailable(&taken.unwrap_err()));

    // The same for packs that are only looked for.
    let wanted = || BTreeSet::from([f.m.id.clone()]);
    f.store.take();
    let mut search = Search::among(&f.store, &both, &cards);
    assert!(search.missing(&f.m, wanted()).unwrap().is_empty());
    assert_eq!(f.store.take(), Counts { list: 3, ..Default::default() });
    assert_eq!(search.missing(&f.m, set(&["another"])).unwrap(), set(&["another"]));
    assert_eq!(f.store.take(), Counts::default(), "every folder was listed already");
    assert!(Search::among(&f.store, &both, &offline).missing(&f.m, wanted()).is_err());
    assert!(Search::among(&f.store, &[], &cards).missing(&f.m, wanted()).is_err(), "nowhere to look is no answer");
    assert!(Search::among(&f.store, &[], &cards).missing(&f.m, BTreeSet::new()).unwrap().is_empty());
}

/// A pack that is there and can't be fetched is neither gone nor damaged, and
/// what goes wrong on this device says nothing about the cloud.
#[test]
fn what_cannot_be_fetched_now_is_not_gone() {
    let f = Found::new();
    let cards = Cards::new(say(&["hades-gog", "hades"], None));
    let own = folders(&["hades-gog"]);
    let try_with = |store: &Flaky<'_>| {
        let files: Vec<&FileRef> = f.m.files.iter().collect();
        Search::among(store, &own, &cards).take(DIR, &f.m, &f.m.id, &files, &f.unpacked(), &f.tmp.path().join("pack.zip"))
    };
    let refusing = |path: String| Flaky { inner: &f.store, refuses: vec![path], unreachable: false.into() };
    let err = try_with(&refusing(f.at("hades"))).unwrap_err();
    assert!(packs::missing_pack(&err).is_none() && !cloud::is_unavailable(&err), "{err:#}");
    assert!(format!("{err:#}").contains("HTTP 403"), "{err:#}");
    // Refused in one folder, had from the other.
    f.store.put(&f.at("hades-gog"), &f.whole);
    assert!(matches!(try_with(&refusing(f.at("hades-gog"))).unwrap(), Taken::From(dir) if dir == "games/hades/packs"));
    // Refused where it may be whole, damaged where it was had: not known.
    f.store.put(&f.at("hades-gog"), b"half a");
    assert!(packs::missing_pack(&try_with(&refusing(f.at("hades"))).unwrap_err()).is_none());

    // No room, or no right to write, where it is unpacked.
    let _ = std::fs::remove_dir_all(f.unpacked());
    std::fs::write(f.unpacked(), b"a file where the folder should be").unwrap();
    let (taken, _) = f.take(&mut Search::among(&f.store, &folders(&["hades"]), &cards));
    let err = taken.unwrap_err();
    assert!(packs::missing_pack(&err).is_none(), "{err:#}");
    // The disk is full while it is written.
    #[cfg(target_os = "linux")]
    {
        std::fs::remove_file(f.unpacked()).unwrap();
        std::fs::create_dir_all(f.unpacked().join("saves")).unwrap();
        std::os::unix::fs::symlink("/dev/full", f.unpacked().join("saves/slot1.sav")).unwrap();
        let (taken, _) = f.take(&mut Search::among(&f.store, &folders(&["hades"]), &cards));
        assert!(taken.is_err(), "{taken:?}");
    }
}

/// What a version says comes from the cloud: no name in it leads out of the
/// game's folders there, or out of the folder it is unpacked into here.
#[test]
fn what_a_version_names_leads_nowhere_else() {
    let f = Found::new();
    let cards = Cards::new(|_| panic!("nobody has to be asked"));
    let refused = |pack: &str, file: FileRef| {
        f.store.take();
        let mut search = Search::among(&f.store, &folders(&["hades"]), &cards);
        let taken = search.take(DIR, &f.m, pack, &[&file], &f.unpacked(), &f.tmp.path().join("pack.zip"));
        assert!(taken.is_err(), "{pack} {}: {taken:?}", file.path);
        assert_eq!(f.store.take(), Counts::default(), "{pack} {}", file.path);
    };
    refused(&format!("../packs/{}", f.m.id), f.m.files[0].clone());
    refused("", f.m.files[0].clone());
    for path in ["../slot1.sav", "saves/../../slot1.sav", "/slot1.sav", ""] {
        refused(&f.m.id, FileRef { path: path.into(), ..f.m.files[0].clone() });
    }
    assert!(!f.unpacked().exists());
}

/// A pack another folder has can be put where the line's own are, and counts
/// as being there from then on.
#[test]
fn a_pack_is_brought_into_the_lines_folder() {
    let f = Found::new();
    let place = Place { game: "hades".into(), line: "main-gog".into(), folders: folders(&["hades", "hades-gog"]), dirs: vec![DIR.into()] };
    let cards = Cards::at_hand();
    let mut search = Search::new(&f.store, &place, &cards);
    assert!(search.own().unwrap().is_empty(), "the line's folder is the first");
    let (taken, c) = f.take(&mut search);
    let Taken::From(dir) = taken.unwrap() else { panic!("it is in the other folder") };
    assert_eq!((c.download, c.list), (1, 0), "not looked for where it isn't");
    assert!(!search.is_own(&dir));
    search.bring(&f.m.id, &f.tmp.path().join("pack.zip")).unwrap();
    assert_eq!(f.store.peek(&f.at("hades-gog")).unwrap(), f.whole);
    f.store.take();
    assert!(search.own().unwrap().contains(&f.m.id) && search.has_seen(&f.m.id));
    let (taken, c) = f.take(&mut search);
    assert!(matches!(taken.unwrap(), Taken::From(dir) if search.is_own(&dir)));
    assert_eq!((c.download, c.list), (1, 0));

    // A folder the caller listed itself is one to look into.
    let cards = Cards::new(|_| panic!("nobody has to be asked"));
    let mut search = Search::among(&f.store, &folders(&["hades-old"]), &cards);
    search.saw("hades", set(&[f.m.id.as_str()]));
    let (taken, c) = f.take(&mut search);
    assert!(matches!(taken.unwrap(), Taken::From(dir) if dir == "games/hades/packs"));
    assert_eq!((c.download, c.list), (2, 0));
}

// ------------------------------------------------------ what follows from it

/// What a version lacks is looked for in the game's other packs, in every
/// folder. While one can't be fetched nobody knows what is in it.
#[test]
fn content_is_looked_for_in_every_folder() {
    let f = Found::new();
    let place = f.place();
    line::write_manifest(&f.store, DIR, &f.m).unwrap();
    let other = f.another(&place, "hades");
    // There are two copies of its pack, and neither is whole.
    for folder in &place.folders {
        f.store.put(&f.at(folder), b"half a");
    }
    let mark = v2::Mark { missing: vec![f.m.id.clone()], since: Some(at(0)), device_id: "d-b".into(), extra: v2::Extra::new() };
    line::write_mark(&f.store, DIR, &f.m.id, &mark).unwrap();
    let view = saves::open(&f.store, &place, &mut LineCache::default()).unwrap();
    let cards = Cards::at_hand();
    let put_back = |store: &dyn Store| {
        let mut search = Search::new(store, &place, &cards);
        saves::put_back(&mut search, &[(&place, &view)], &place, &f.m, Sources::default(), f.tmp.path(), "d-a", at(0))
    };
    let refusing = Flaky { inner: &f.store, refuses: vec![v2::pack_path("hades", &other)], unreachable: false.into() };
    let err = put_back(&refusing).unwrap_err();
    assert!(format!("{err:#}").contains("HTTP 403"), "{err:#}");
    assert_eq!(f.store.peek(&f.at("hades-gog")).unwrap(), b"half a");

    assert_eq!(put_back(&f.store).unwrap(), Repair::Repaired(vec![f.m.id.clone()]));
    let (taken, _) = f.take(&mut Search::among(&f.store, &folders(&["hades-gog"]), &cards));
    assert!(matches!(taken.unwrap(), Taken::From(_)));
}

/// Three versions became one card. The first other folder has a good copy of
/// the pack, so the last one isn't looked into for that. What a version besides
/// this one takes from the pack is only there, and is found.
#[test]
fn what_others_take_from_it_is_looked_for_in_the_last_folder_too() {
    let f = Found::new();
    let place = Place { folders: folders(&["hades-gog", "hades", "hades-old"]), ..f.place() };
    let map = f.tmp.path().join("map.sav");
    std::fs::write(&map, b"a map").unwrap();
    let local = vec![LocalFile::from_disk("saves/map.sav", map).unwrap()];
    let id = ulid::Ulid::new().to_string();
    let files = packs::plan(&id, &local, None, &Policy::default()).files;
    let has = Manifest { id, files, ..f.m.clone() };
    packs::upload(&f.store, "hades-old", &has, &local, &f.tmp.path().join("staging")).unwrap();
    let files: Vec<FileRef> = has.files.iter().map(|file| FileRef { pack: Some(f.m.id.clone()), ..file.clone() }).collect();
    let takes = Manifest { id: ulid::Ulid::new().to_string(), files: files.clone(), ..f.m.clone() };
    for m in [&f.m, &has, &takes] {
        line::write_manifest(&f.store, DIR, m).unwrap();
    }
    f.store.put(&f.at("hades-gog"), b"half");
    let mark = v2::Mark { missing: vec![f.m.id.clone()], since: Some(at(0)), device_id: "d-b".into(), extra: v2::Extra::new() };
    line::write_mark(&f.store, DIR, &f.m.id, &mark).unwrap();

    let view = saves::open(&f.store, &place, &mut LineCache::default()).unwrap();
    let cards = Cards::at_hand();
    let mut search = Search::new(&f.store, &place, &cards);
    let outcome = saves::put_back(&mut search, &[(&place, &view)], &place, &f.m, Sources::default(), f.tmp.path(), "d-a", at(0));
    assert_eq!(outcome.unwrap(), Repair::Repaired(vec![f.m.id.clone()]));
    assert!(f.store.peek(&v2::mark_path(DIR, &takes.id)).is_none());
    let own = folders(&["hades-gog"]);
    let taken =
        Search::among(&f.store, &own, &cards).take(DIR, &takes, &f.m.id, &files.iter().collect::<Vec<_>>(), &f.unpacked(), &f.tmp.path().join("pack.zip"));
    assert!(matches!(taken.unwrap(), Taken::From(_)));
}

/// Several versions have what one lacks. When the pack of the first is damaged,
/// or can't be fetched, the next one's is taken: what one lacks is nowhere only
/// when none of them gives it.
#[test]
fn the_next_version_is_asked_for_what_one_cannot_give() {
    let f = Found::new();
    let place = f.place();
    line::write_manifest(&f.store, DIR, &f.m).unwrap();
    f.store.remove(&f.at("hades")).unwrap();
    let packs = [f.another(&place, "hades"), f.another(&place, "hades")].map(|id| v2::pack_path("hades", &id));
    let view = saves::open(&f.store, &place, &mut LineCache::default()).unwrap();
    let cards = Cards::at_hand();
    let put_back = |refuses: &[&String]| {
        let store = Flaky { inner: &f.store, refuses: refuses.iter().map(|p| p.to_string()).collect(), unreachable: false.into() };
        let mut search = Search::new(&store, &place, &cards);
        let outcome = saves::put_back(&mut search, &[(&place, &view)], &place, &f.m, Sources::default(), f.tmp.path(), "d-a", at(0));
        (outcome, f.store.remove(&f.at("hades-gog")).is_ok())
    };
    for bad in &packs {
        f.store.put(bad, b"half");
        assert_eq!(put_back(&[]).0.unwrap(), Repair::Repaired(vec![f.m.id.clone()]), "{bad} is damaged");
        f.store.put(bad, &f.whole);
        assert_eq!(put_back(&[bad]).0.unwrap(), Repair::Repaired(vec![f.m.id.clone()]), "{bad} can't be fetched");
    }
    f.store.put(&packs[0], b"half");
    let err = put_back(&[&packs[1]]).0.unwrap_err();
    assert!(format!("{err:#}").contains("HTTP 403"), "{err:#}");
    f.store.put(&packs[1], b"half");
    assert_eq!(put_back(&[]).0.unwrap(), Repair::Lost(vec![f.m.id.clone()]));

    // One of 0.6 whose zip is gone, asked before the others and after them.
    f.store.put(&packs[1], &f.whole);
    let old_dir = v2::legacy_dir("hades");
    let both = Place { dirs: vec![DIR.into(), old_dir.clone()], ..place.clone() };
    for id in ["01HZZZZZZZZZZZZZZZZZZZZZZZ".to_string(), ulid::Ulid::new().to_string()] {
        line::write_manifest(&f.store, &old_dir, &Manifest { id: id.clone(), v: 1, ..f.m.clone() }).unwrap();
        let view = saves::open(&f.store, &both, &mut LineCache::default()).unwrap();
        assert!(view.get(&id).is_some());
        let mut search = Search::new(&f.store, &both, &cards);
        let outcome = saves::put_back(&mut search, &[(&both, &view)], &both, &f.m, Sources::default(), f.tmp.path(), "d-a", at(0));
        assert_eq!(outcome.unwrap(), Repair::Repaired(vec![f.m.id.clone()]), "{id}");
        f.store.remove(&f.at("hades-gog")).unwrap();
        f.store.remove(&format!("{old_dir}/{id}.json")).unwrap();
    }
}

/// Two lines of a card have a version that takes its files from one pack. Once
/// that is put back, the version of the line it isn't put back for keeps its
/// mark: a device that knows that line's own folder alone doesn't find it yet.
#[test]
fn a_mark_goes_once_the_pack_is_where_its_line_looks() {
    let f = Found::new();
    let place = f.place();
    line::write_manifest(&f.store, DIR, &f.m).unwrap();
    f.store.remove(&f.at("hades")).unwrap();
    let steam = Place { folders: folders(&["hades", "hades-gog"]), dirs: vec![STEAM_LINE.into()], ..place.clone() };
    let files = f.m.files.iter().map(|file| FileRef { pack: Some(f.m.id.clone()), ..file.clone() }).collect();
    let theirs = Manifest { id: ulid::Ulid::new().to_string(), files, ..f.m.clone() };
    line::write_manifest(&f.store, STEAM_LINE, &theirs).unwrap();
    let mark = v2::Mark { missing: vec![f.m.id.clone()], since: Some(at(0)), device_id: "d-b".into(), extra: v2::Extra::new() };
    line::write_mark(&f.store, STEAM_LINE, &theirs.id, &mark).unwrap();

    let save = f.tmp.path().join("slot1.sav");
    let local = [LocalFile::from_disk("saves/slot1.sav", save).unwrap()];
    let cards = Cards::at_hand();
    let put_back = |place: &Place, m: &Manifest| {
        let views = [&f.place(), &steam].map(|p| (p.clone(), saves::open(&f.store, p, &mut LineCache::default()).unwrap()));
        let lines: Vec<_> = views.iter().map(|(p, v)| (p, v)).collect();
        let sources = Sources { local: &local, zips: &[] };
        saves::put_back(&mut Search::new(&f.store, place, &cards), &lines, place, m, sources, f.tmp.path(), "d-a", at(0)).unwrap()
    };
    let marked = || f.store.peek(&v2::mark_path(STEAM_LINE, &theirs.id)).is_some();
    assert_eq!(put_back(&place, &f.m), Repair::Repaired(vec![f.m.id.clone()]));
    assert!(f.store.peek(&f.at("hades")).is_none() && marked());
    assert_eq!(put_back(&steam, &theirs), Repair::Complete);
    assert!(f.store.peek(&f.at("hades")).is_some());
}

/// The daily clean-up: a version whose pack is in a folder it hadn't heard of
/// is no work for it, and without a connection it is left for another time.
#[test]
fn a_clean_up_leaves_alone_what_it_finds() {
    let f = Found::new();
    line::write_manifest(&f.store, DIR, &f.m).unwrap();
    let place = Place { folders: folders(&["hades-gog"]), ..f.place() };
    f.another(&place, "hades-gog");
    let cards = Cards::new(say(&["hades-gog", "hades"], None));
    f.store.take();
    assert_eq!(f.clean(&f.store, &place, &cards, &Vec::new).unwrap(), Cleaned::default());
    let c = f.store.take();
    assert_eq!((c.download, c.upload), (0, 0));

    // The connection goes when the saves here are looked at for what a
    // version lacks. The other version has it, and can't be asked.
    f.store.remove(&f.at("hades")).unwrap();
    let flaky = Flaky { inner: &f.store, refuses: vec![], unreachable: false.into() };
    let goes = || {
        flaky.unreachable.store(true, Ordering::SeqCst);
        Vec::new()
    };
    let err = f.clean(&flaky, &place, &cards, &goes).unwrap_err();
    assert!(cloud::is_unavailable(&err), "{err:#}");
}

/// A version says which card it was made on. One nobody linked with the
/// others yet has lines too: what the version lacks may be in theirs.
#[test]
fn the_card_a_version_was_made_on_has_lines_too() {
    let f = Found::new();
    line::write_manifest(&f.store, DIR, &f.m).unwrap();
    f.store.remove(&f.at("hades")).unwrap();
    let place = Place { folders: folders(&["hades-gog"]), ..f.place() };
    let theirs = Place { game: "hades".into(), folders: folders(&["hades"]), dirs: vec![STEAM_LINE.into()], ..place.clone() };
    f.another(&theirs, "hades");
    let cards = Cards::new(|named| {
        let mut game = Game { cards: set(&["hades-gog"]), lines: vec![place.clone()], folders: place.folders.clone(), unsure: None };
        if named.contains("hades") {
            game.cards.insert("hades".into());
            game.lines.push(theirs.clone());
            game.folders.push("hades".into());
        }
        Ok(game)
    });
    let cleaned = f.clean(&f.store, &place, &cards, &Vec::new).unwrap();
    assert_eq!(cleaned, Cleaned { repaired: vec![f.m.id.clone()], ..Default::default() });
    assert!(f.store.peek(&f.at("hades-gog")).is_some());
}

// ----------------------------------------------------------- nobody else

/// Whoever names a place of packs outside of `whereabouts`, or goes by the
/// folders at hand alone, and why nothing is taken for gone there. More than
/// once a complete version was marked, or let go, because one more place
/// didn't know that there are others (#413).
const OTHERS: [(&str, &str); 11] = [
    ("cloud/migrate.rs plan_game", "where the packs of an upgraded cloud go"),
    ("cloud/packs.rs put", "uploads"),
    ("cloud/packs.rs read", "for a caller that has all of the game's folders"),
    ("cloud/packs.rs rebuild", "uploads"),
    ("cloud/saves.rs base_here", "looks into the line's own folder only: what isn't there is uploaded"),
    ("cloud/saves.rs clean", "for a caller that has all of the game's lines"),
    ("cloud/saves.rs clean_with", "lists the lines' folders, and asks before it deletes or marks"),
    ("cloud/saves.rs fetch", "for a place made from the card just now"),
    ("cloud/saves.rs publish", "for a place made from the card just now"),
    ("cloud/saves.rs publish_noting", "uploads, but what it sent before it broke off"),
    ("sync/carry.rs carry", "a version of 0.6 has its zip in one place only"),
];

#[test]
fn nobody_else_says_where_packs_are() {
    let names = ["packs_dir(", "pack_path(", "Cards::at_hand(", "saves::fetch(", "saves::publish(", "saves::clean(", "packs::read("];
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = BTreeSet::new();
    for file in walkdir::WalkDir::new(&src).into_iter().map(|e| e.unwrap().into_path()).filter(|p| p.extension().is_some_and(|x| x == "rs")) {
        let name = file.strip_prefix(&src).unwrap().to_string_lossy().replace('\\', "/");
        if ["cloud/v2.rs", "cloud/whereabouts.rs"].contains(&name.as_str()) {
            continue;
        }
        let mut function = String::new();
        for line in std::fs::read_to_string(&file).unwrap().lines().take_while(|line| !line.ends_with("mod tests {")) {
            let code = line.split("//").next().unwrap_or_default();
            if let Some((_, called)) = code.split_once("fn ") {
                function = called.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            }
            if names.iter().any(|name| code.contains(name)) {
                found.insert(format!("{name} {function}"));
            }
        }
    }
    let said: BTreeSet<String> = OTHERS.iter().map(|(place, _)| place.to_string()).collect();
    assert_eq!(found, said, "ask cloud/whereabouts.rs where a pack is, or say in OTHERS why nothing is taken for gone here");
}
