//! Where the packs of a game are: the one place that says that a pack is
//! gone, or that nobody can tell.
//!
//! Packs belong to a game ([`super::packs`]) and are in the folders its card
//! names. Two cards can become one, and a device hears of that only when it
//! reads the cards again: until then it knows some of the game's folders and
//! lines, not all. Up to 1.1.1 every new pack of a card went into the card's
//! first folder, whichever line it was for. So a pack that isn't where a
//! device looks may be in a folder it has not heard of, and the two answers
//! are not alike:
//!
//! - A pack that is found is there, wherever it was looked for.
//! - A pack is gone ([`MissingPack::is_certain`]) only when the cards were
//!   read after the version that needs it was seen, every folder they name
//!   was looked through, and every card could be read ([`Game::unsure`]).
//!   The same goes for a pack no version uses: every line the cards name was
//!   read, and none of the cards is a riddle.
//!
//! When nobody can tell, nothing is taken away for it: no version is marked,
//! let go or set aside, and no pack is deleted or replaced. A device that
//! wants such a version takes an older one for now; one that is to be
//! uploaded waits.
//!
//! Whoever reads packs or judges them asks here. [`Cards`] is how: what the
//! cards say, read when it is first needed and once per operation. [`Search`]
//! looks through the folders. [`super::Cloud::cards`] makes the first for a
//! line; [`Cards::at_hand`] is for a place made from the cards just now.
//!
//! | operation | requests |
//! |---|---|
//! | [`Search::missing`] | 1 list per folder, until all are found |
//! | [`Search::take`] | 1 download per copy, until one is whole; 1 list per folder where that failed |
//! | either, before a pack counts as gone | the look at the cards (1 list + 1 read per card that changed), and the same for the folders they name besides |

use super::library::{self, Library};
use super::packs;
use super::saves::Place;
use super::store::{is_safe_name, join, Store};
use super::v2::{self, FileRef, GameRecord, Manifest};
use anyhow::{bail, Context, Result};
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::rc::Rc;

// -------------------------------------------------------------------- cards

/// What the cards say of a game: all that hangs together with one of its
/// lines. Cards of one game name each other ([`GameRecord::merged_into`]) or
/// share a folder or a line; those of different games never do.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Game {
    /// The ids of its cards: those that became part of another too, and those
    /// that are named and not there.
    pub cards: BTreeSet<String>,
    /// Its save lines as the cards have them, the live ones first. One whose
    /// places another has already isn't here a second time.
    pub lines: Vec<Place>,
    /// The folders under `games/` its cards and lines are in.
    pub folders: Vec<String>,
    /// Why there may be more of it than this. A card that can't be understood
    /// may be one of this game's, whatever its name; one that is named and not
    /// there may be on its way (a folder another program syncs).
    pub unsure: Option<String>,
}

impl Game {
    /// The game of the line at `place`, by the cards in `library`. `named` are
    /// the cards its versions were made on ([`Manifest::game`]): whoever knew
    /// one that isn't linked with the others yet may have used its folders.
    ///
    /// A card that is named and not in `library` is asked for, one read each:
    /// a listing may be a moment behind. No answer is an error.
    pub fn of(store: &dyn Store, library: &Library, place: &Place, named: &BTreeSet<String>) -> Result<Game> {
        let mut cards: BTreeSet<String> = named.iter().chain([&place.game]).filter(|id| !id.is_empty()).cloned().collect();
        let mut places: BTreeSet<String> = around(&place.folders, &place.dirs).map(str::to_string).collect();
        // Each with whether it is a copy under another name.
        let mut others: Vec<(&GameRecord, bool)> = library.records.iter().map(|r| (r, false)).chain(library.copies.iter().map(|r| (r, true))).collect();
        let mut its: Vec<(Cow<'_, GameRecord>, bool)> = Vec::new();
        let mut asked: BTreeSet<String> = library.unreadable.iter().cloned().collect();
        let mut absent: Option<String> = None;
        loop {
            // Each card found may be what links the next.
            while let Some(i) = others.iter().position(|(r, _)| {
                let named = std::iter::once(&r.id).chain(&r.merged_into).any(|id| cards.contains(id));
                named || places_of(r).any(|p| places.contains(p))
            }) {
                let (r, copy) = others.remove(i);
                its.push((Cow::Borrowed(r), copy));
                cards.extend(std::iter::once(&r.id).chain(&r.merged_into).cloned());
                places.extend(places_of(r).map(str::to_string));
            }
            let there = |id: &String| its.iter().any(|(r, copy)| !copy && r.id == *id);
            let Some(id) = cards.iter().find(|id| !asked.contains(*id) && !there(id)).cloned() else { break };
            let file = match is_safe_name(&id) {
                true => store.read(&v2::game_record_path(&id))?,
                false => None,
            };
            match file.map(|bytes| library::understood(&bytes, &id)) {
                Some(Ok(r)) => {
                    cards.extend(r.merged_into.clone());
                    places.extend(places_of(&r).map(str::to_string));
                    its.push((Cow::Owned(r), false));
                }
                Some(Err(e)) => absent = Some(e.to_string()),
                None => {
                    absent.get_or_insert_with(|| crate::tr!("游戏记录 {id} 还不在云端", "The game record {id} isn't in the cloud yet"));
                }
            }
            asked.insert(id);
        }

        // A card another took over may have a line that one doesn't know, and
        // so may a copy: read like the others, after them.
        its.sort_by_key(|(r, copy)| (*copy, r.merged_into.is_some(), r.id != place.game));
        let mut lines: Vec<Place> = Vec::new();
        for (r, _) in &its {
            for new in r.lines.iter().map(|l| Place::of(r, l)) {
                if !new.dirs.iter().all(|d| lines.iter().any(|l| l.dirs.contains(d))) {
                    lines.push(new);
                }
            }
        }
        let mut folders: Vec<String> = Vec::new();
        // 0.6 keeps its packs beside its manifests, not in a folder of packs.
        let of_lines = lines.iter().flat_map(|l| &l.dirs).filter(|d| v2::legacy_key(d).is_none()).filter_map(|d| v2::folder_of(d));
        for folder in its.iter().flat_map(|(r, _)| &r.folders).map(String::as_str).chain(of_lines).chain(place.folders.iter().map(String::as_str)) {
            if !folders.iter().any(|f| f == folder) {
                folders.push(folder.to_string());
            }
        }
        // One of its own first: that is the one to look at.
        let riddle = library.unreadable.iter().find(|id| cards.contains(*id)).map(|id| library::not_understood(id));
        let unsure = riddle.or(absent).or_else(|| library.unreadable.first().map(|id| library::not_understood(id)));
        Ok(Game { cards, lines, folders, unsure })
    }
}

/// `folders`, `dirs`, and the folder under `games/` each of `dirs` is in.
fn around<'a>(folders: &'a [String], dirs: impl IntoIterator<Item = &'a String>) -> impl Iterator<Item = &'a str> {
    let dirs = dirs.into_iter().flat_map(|d| [Some(d.as_str()), v2::folder_of(d)]).flatten();
    folders.iter().map(String::as_str).chain(dirs)
}

/// Every place in the cloud a card names.
fn places_of(r: &GameRecord) -> impl Iterator<Item = &str> {
    around(&r.folders, r.lines.iter().flat_map(|l| std::iter::once(&l.path).chain(&l.also)))
}

/// What the cards say of a game while something is done with it. They are
/// read when it is first asked, which is after the versions at hand were
/// seen, and what they say then holds for all of the operation.
pub struct Cards<'a> {
    look: Look<'a>,
    /// Cards the versions looked at were made on.
    named: RefCell<BTreeSet<String>>,
    said: RefCell<Option<Rc<Game>>>,
}

type Look<'a> = Box<dyn Fn(&BTreeSet<String>) -> Result<Game> + 'a>;

impl<'a> Cards<'a> {
    /// `look` reads the cards: [`Game::of`] with the cards it is given. An
    /// error of it is one of the operation: a pack that wasn't looked for
    /// everywhere is not known to be gone.
    pub fn new(look: impl Fn(&BTreeSet<String>) -> Result<Game> + 'a) -> Cards<'a> {
        Cards { look: Box::new(look), named: RefCell::default(), said: RefCell::default() }
    }

    /// For a place that was made from the game's card just now: there is
    /// nothing more to know, and no request.
    pub fn at_hand() -> Cards<'static> {
        Cards::new(|_| Ok(Game::default()))
    }

    /// What they say.
    pub fn game(&self) -> Result<Rc<Game>> {
        let said = self.said.borrow().clone();
        said.map_or_else(|| self.again(), Ok)
    }

    /// What they say where the version `m` counts too: the card it was made
    /// on belongs to the game.
    pub fn game_of(&self, m: &Manifest) -> Result<Rc<Game>> {
        if m.game.is_empty() || self.said.borrow().as_ref().is_some_and(|said| said.cards.contains(&m.game)) {
            return self.game();
        }
        self.named.borrow_mut().insert(m.game.clone());
        self.again()
    }

    /// Read them now, whatever they said before.
    pub fn again(&self) -> Result<Rc<Game>> {
        let now = Rc::new((self.look)(&self.named.borrow())?);
        *self.said.borrow_mut() = Some(now.clone());
        Ok(now)
    }
}

// -------------------------------------------------------------------- packs

/// A pack a snapshot needs was not found in the cloud. When that is certain
/// the snapshot is incomplete until a device that has the content puts the
/// pack back ([`super::saves::put_back`]); it is marked so that no device
/// tries to take it meanwhile ([`super::saves::mark`]), and the local saves
/// are left as they are. When it isn't, nothing is done to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingPack {
    pub pack: String,
    /// Why it may be there all the same ([`Game::unsure`]).
    unsure: Option<String>,
}

impl MissingPack {
    /// It was looked for everywhere it can be: it is gone.
    pub fn is_certain(&self) -> bool {
        self.unsure.is_none()
    }
}

impl std::fmt::Display for MissingPack {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let pack = &self.pack;
        let text = match &self.unsure {
            None => crate::tr!("这个版本不完整：云端缺少内容包 {pack}", "This version is incomplete: the content pack {pack} is missing from the cloud"),
            Some(why) => crate::tr!(
                "云端没有找到这个版本的内容包 {pack}，但{why}，不能确定它是不是没有了",
                "The content pack {pack} of this version wasn't found in the cloud, but it may be there all the same: {why}"
            ),
        };
        write!(f, "{text}")
    }
}
impl std::error::Error for MissingPack {}

/// The pack that was not found, when that is why something failed: gone, or
/// nobody can tell.
pub fn missing_pack(e: &anyhow::Error) -> Option<&MissingPack> {
    e.chain().find_map(|c| c.downcast_ref::<MissingPack>())
}

/// The pack that is gone, when that is why something failed. What follows from
/// it (a mark, a version set aside) is for this only.
pub fn gone_pack(e: &anyhow::Error) -> Option<&MissingPack> {
    missing_pack(e).filter(|m| m.is_certain())
}

/// What became of a pack [`Search::take`] was to get.
#[derive(Debug)]
pub enum Taken {
    /// Here, from this folder of packs (or the folder of a snapshot of 0.6).
    From(String),
    /// There is a copy of it, and none that holds all of the files as the
    /// version has them. What is wrong with the first, and the paths of those
    /// that one of them does hold: unpacked, each with the folder that copy
    /// is in.
    Damaged(anyhow::Error, BTreeMap<String, String>),
    /// No folder has it.
    Missing(MissingPack),
}

/// Looks for packs of one game. What a folder has is listed once, and what
/// was fetched isn't fetched again.
pub struct Search<'a> {
    store: &'a dyn Store,
    cards: &'a Cards<'a>,
    /// The folders of packs, the likeliest first ([`Place::pack_folders`]).
    dirs: Vec<String>,
    /// What those looked into have.
    listed: BTreeMap<String, BTreeSet<String>>,
    /// What the cards said, once they were asked.
    told: Option<Rc<Game>>,
}

impl<'a> Search<'a> {
    /// For the packs of the line at `place`.
    pub fn new(store: &'a dyn Store, place: &Place, cards: &'a Cards<'a>) -> Search<'a> {
        Search::among(store, &place.pack_folders(), cards)
    }

    /// In these folders of the game, in order.
    pub fn among(store: &'a dyn Store, folders: &[String], cards: &'a Cards<'a>) -> Search<'a> {
        let dirs = folders.iter().map(|f| v2::packs_dir(f)).collect();
        Search { store, cards, dirs, listed: BTreeMap::new(), told: None }
    }

    /// Where the line's own packs are, and new ones go. Nowhere to look is a
    /// mistake of the caller, not a pack that is gone.
    fn home(&self) -> Result<&str> {
        match self.dirs.first() {
            Some(dir) => Ok(dir),
            None => bail!(crate::tr!("这个游戏在云端没有文件夹", "This game has no folder in the cloud")),
        }
    }

    /// What the caller listed itself.
    pub fn saw(&mut self, folder: &str, there: BTreeSet<String>) {
        let dir = v2::packs_dir(folder);
        if !self.dirs.contains(&dir) {
            self.dirs.push(dir.clone());
        }
        self.listed.insert(dir, there);
    }

    pub fn store(&self) -> &'a dyn Store {
        self.store
    }

    /// Whether `dir` ([`Taken::From`]) is the line's own folder of packs.
    pub fn is_own(&self, dir: &str) -> bool {
        self.dirs.first().is_some_and(|home| home == dir)
    }

    /// Put `zip`, a pack another folder has, into the line's own folder.
    pub fn bring(&mut self, pack: &str, zip: &Path) -> Result<()> {
        let home = self.home()?.to_string();
        self.store.upload(&join(&[&home, &format!("{pack}.zip")]), zip)?;
        if let Some(there) = self.listed.get_mut(&home) {
            there.insert(pack.to_string());
        }
        Ok(())
    }

    fn list(&mut self, dir: &str) -> Result<&BTreeSet<String>> {
        if !self.listed.contains_key(dir) {
            self.listed.insert(dir.to_string(), zips_in(self.store, dir)?);
        }
        Ok(&self.listed[dir])
    }

    /// The packs in the line's own folder.
    pub fn own(&mut self) -> Result<&BTreeSet<String>> {
        let home = self.home()?.to_string();
        self.list(&home)
    }

    /// Look into every folder known so far.
    pub fn list_all(&mut self) -> Result<()> {
        for dir in self.dirs.clone() {
            self.list(&dir)?;
        }
        Ok(())
    }

    /// Whether one of the folders looked into has `pack`.
    pub fn has_seen(&self, pack: &str) -> bool {
        self.listed.values().any(|there| there.contains(pack))
    }

    /// Hear what the cards say, where the version `m` is concerned. Whether
    /// there are more folders to look into now.
    fn ask(&mut self, m: &Manifest) -> Result<bool> {
        let game = self.cards.game_of(m)?;
        let before = self.dirs.len();
        for dir in game.folders.iter().map(|f| v2::packs_dir(f)) {
            if !self.dirs.contains(&dir) {
                self.dirs.push(dir);
            }
        }
        self.told = Some(game);
        Ok(self.dirs.len() > before)
    }

    /// Why nobody can tell where all the packs of `m` are, if so
    /// ([`Game::unsure`]). No request once something of it was not found.
    pub fn unsure(&mut self, m: &Manifest) -> Result<Option<String>> {
        if self.told.is_none() {
            self.ask(m)?;
        }
        Ok(self.told.as_ref().and_then(|game| game.unsure.clone()))
    }

    /// `pack` of `m` was looked for and not found.
    pub fn gone(&mut self, m: &Manifest, pack: &str) -> Result<MissingPack> {
        Ok(MissingPack { pack: pack.to_string(), unsure: self.unsure(m)? })
    }

    /// Those of `wanted`, packs of `m` (of layout 2), that are in none of the
    /// game's folders: listed one after the other until all are found.
    pub fn missing(&mut self, m: &Manifest, mut wanted: BTreeSet<String>) -> Result<BTreeSet<String>> {
        let mut next = 0;
        while !wanted.is_empty() {
            self.home()?;
            match self.dirs.get(next).cloned() {
                Some(dir) => {
                    let there = self.list(&dir)?;
                    wanted.retain(|p| !there.contains(p));
                    next += 1;
                }
                None if self.ask(m)? => {}
                None => break,
            }
        }
        Ok(wanted)
    }

    /// Get `pack` of `m` (whose manifest is in `line_dir`) as `zip`, and
    /// unpack `files` of it into `into` (`<into>/<path>`), each checked
    /// against the size and hash `m` gives it. The same pack may be there more
    /// than once: a copy that isn't whole says nothing about the others, and
    /// what it has counts.
    ///
    /// An error is no connection, this device's own disk, or a pack that is
    /// listed and can't be fetched: nothing is known about it then.
    pub fn take(&mut self, line_dir: &str, m: &Manifest, pack: &str, files: &[&FileRef], into: &Path, zip: &Path) -> Result<Taken> {
        // `join` would take a `/` in the name as a folder.
        if !packs::is_file_name(pack) {
            bail!(crate::tr!("内容包的名字无效：{pack}", "Invalid content pack name: {pack}"));
        }
        // The manifest comes from the cloud: nothing in it may lead outside
        // of `into`.
        for f in files {
            packs::check_path(&f.path)?;
        }
        // A snapshot of the 0.6 layout has its zip in one place only.
        let old = m.v < v2::LAYOUT;
        let mut dirs = match old {
            true => vec![line_dir.to_string()],
            false => {
                self.home()?;
                self.dirs.clone()
            }
        };
        let (mut damaged, mut refused) = (None, None);
        let mut has = vec![false; files.len()];
        let mut from: BTreeMap<String, String> = BTreeMap::new();
        while !dirs.is_empty() {
            let mut failed = Vec::new();
            for dir in dirs {
                if self.listed.get(&dir).is_some_and(|there| !there.contains(pack)) {
                    continue;
                }
                match self.store.download(&join(&[&dir, &format!("{pack}.zip")]), zip) {
                    Ok(()) => match packs::extract(zip, pack, files, into, &mut has)? {
                        Ok(()) => return Ok(Taken::From(dir)),
                        Err(e) => {
                            for (f, _) in files.iter().zip(&has).filter(|(_, has)| **has) {
                                from.entry(f.path.clone()).or_insert_with(|| dir.clone());
                            }
                            damaged.get_or_insert(e);
                        }
                    },
                    // No connection says nothing about the pack: the caller
                    // tries again later.
                    Err(e) if super::is_unavailable(&e) => return Err(e),
                    Err(e) => failed.push((dir, e)),
                }
            }
            // A store reports a file that isn't there like any other failure.
            // Only now, when no place gave the pack, is a listing spent on
            // telling "gone" from "there, but the download failed".
            for (dir, e) in failed {
                let there = match old {
                    true => zips_in(self.store, &dir)?.contains(pack),
                    false => self.list(&dir)?.contains(pack),
                };
                if there {
                    refused.get_or_insert(e);
                }
            }
            let known = self.dirs.len();
            dirs = match !old && self.ask(m)? {
                true => self.dirs[known..].to_vec(),
                false => Vec::new(),
            };
        }
        match (refused, damaged) {
            (Some(e), _) => Err(e).with_context(|| crate::tr!("下载内容包 {pack} 失败", "Couldn't download the content pack {pack}")),
            (None, Some(e)) => Ok(Taken::Damaged(e, from)),
            (None, None) if old => Ok(Taken::Missing(MissingPack { pack: pack.to_string(), unsure: None })),
            (None, None) => Ok(Taken::Missing(self.gone(m, pack)?)),
        }
    }
}

/// The ids of the zips in a folder.
pub(super) fn zips_in(store: &dyn Store, dir: &str) -> Result<BTreeSet<String>> {
    Ok(store.list(dir)?.into_iter().filter(|e| !e.is_dir).filter_map(|e| e.name.strip_suffix(".zip").map(str::to_string)).collect())
}
