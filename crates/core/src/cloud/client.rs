//! The connected cloud as the rest of the program uses it.
//!
//! [`Cloud`] is a [`Store`] with what this device remembers about it: which
//! layout it has, where each game's save line is, and what each line held
//! the last time it was read. That memory is what makes a check before
//! playing one request (docs/archive/plan-v2.md, section 5.6).
//!
//! Games are still named by the key they have on this device and had in the
//! cloud of 0.6. A key leads to a save line through the game's record:
//! record `<key>`, line `main`, wherever those are now
//! ([`library::resolve_line`]). On a cloud that 0.6 wrote and nobody has
//! upgraded yet, the line is read the way the upgrade will leave it
//! ([`Place::of_key`]), so reading never waits for the upgrade; the first
//! write does it ([`Cloud::writable`]).
//!
//! A game the cloud has no record of under its key may still be one the
//! cloud knows: another device added it under another key. What the game is
//! (its ids) finds that card, and when the card has a line with the very
//! files this version keeps, the game continues that line instead of
//! starting a history of its own ([`Cloud::record_of`]; docs/archive/plan-v2.md,
//! section 6). Two records that turn out to be one game become one card the
//! next time a device writes ([`Cloud::merge_duplicates`]).
//!
//! `main` is the line a game's devices share. A game on this device can
//! follow another line of its record instead ([`wanted_line`]): one of the
//! device's own, or one another device keeps (docs/archive/plan-v2.md, section 7).
//! Everything here that takes a key works on the line that key follows.
//!
//! A *line key*, `<key>~<line>` ([`line_key`]), names one line of the card
//! the game `key` belongs to, whichever line this device's game follows:
//! what a client this device serves keeps its saves under (a Switch keeps
//! each player's on a line of their own, [`crate::nxlan`]). Game keys never
//! hold a `~`, so every function that takes a key takes a line key too, and
//! the queue, locks and caches of the two never meet.
//!
//! The functions with the names of 0.6 ([`Cloud::list_snapshots`],
//! [`Cloud::get_meta`], [`Cloud::download`]) give snapshots in the shape the
//! app has always shown them in, whichever layout they are stored in.

use super::cached::Cached;
use super::library::{self, Library, LibraryCache};
use super::line::{LineCache, LineView};
use super::saves::{self, Place};
use super::store::{join, Store};
use super::v2::{self, Access};
use super::{upgrade, AccountInfo, CloudGame, DeviceInfo};
use crate::config::{self, AppConfig, GameEntry};
use crate::snapshot::{SnapshotMeta, SnapshotSummary};
use crate::state::{self, CloudSeen, GameState, LineRef};
use crate::{logger, paths, util};
use anyhow::{anyhow, bail, Result};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

mod settle;

/// How long a device takes for granted that the cloud has this build's
/// layout. A cloud never goes back to an older one, so this only delays
/// noticing that a newer Ludonimbus started using a feature this build doesn't
/// know. The layout of 0.6, or none yet, isn't taken for granted like that:
/// the next upload changes it, from whichever device it comes.
const LAYOUT_FRESH_HOURS: i64 = 12;

/// How long a remembered save line is used for writing before the game's
/// record is looked at again (a line can gain folders to read when games
/// are merged).
const LINE_FRESH_HOURS: i64 = 24;

/// How long the game records one [`Cloud`] read are used again, and that it
/// found no layout but the one of 0.6: looking at many games in a row asks
/// for each once.
const LIBRARY_FRESH: std::time::Duration = std::time::Duration::from_secs(60);

pub struct Cloud {
    store: Cached<Box<dyn Store>>,
    device_id: String,
    device_name: String,
    library: Mutex<Option<(Instant, Arc<Library>)>>,
    /// When it was seen with the layout of 0.6, or none, and not upgraded
    /// since.
    old_at: Mutex<Option<Instant>>,
    /// What is known of each game of this device, by key.
    games: Mutex<HashMap<String, Known>>,
}

/// What a [`Cloud`] knows of a game of this device.
#[derive(Clone, Default)]
struct Known {
    /// The save line it follows; none is the shared one.
    line: Option<String>,
    /// The record it belongs to, where that is settled
    /// ([`GameEntry::record`]).
    record: Option<String>,
    /// The game as this device defines it: what says which game it is and
    /// which files its saves are.
    entry: Option<GameEntry>,
    /// The name a line this key adds to the card gets (else this device's).
    line_name: Option<String>,
    /// The kind of install such a line is for ([`v2::Line::kind`]), when
    /// it isn't one of this device's games (a Switch's, for a line key).
    line_kind: Option<String>,
    /// Where its version belongs, as [`Cloud::stand`] found it: looked at
    /// once.
    stand: Option<Option<settle::Stand>>,
}

/// The key that names line `line` of the card the game `key` belongs to
/// (see the module's notes).
pub fn line_key(key: &str, line: &str) -> String {
    format!("{key}~{line}")
}

/// A line key's game key and line.
pub fn split_line_key(key: &str) -> Option<(&str, &str)> {
    key.split_once('~').filter(|(k, l)| !k.is_empty() && !l.is_empty())
}

/// The game key of `key`, a line key or not.
fn game_of(key: &str) -> &str {
    split_line_key(key).map_or(key, |(k, _)| k)
}

/// A save line that has just been read.
pub struct OpenLine {
    /// The game's key on this device.
    pub key: String,
    pub place: Place,
    pub view: LineView,
    /// What this device remembers of the line; kept on disk between runs.
    pub cache: LineCache,
}

/// What says which game a version of this device is, and which version
/// ([`Cloud::identity`]).
pub(crate) struct Identity {
    pub ids: Vec<String>,
    pub format: String,
    pub def: String,
    pub kind: String,
    pub program: String,
    pub rule: Option<&'static crate::crosssaves::Rule>,
}

/// A save line on a card, and how a game follows it ([`library::Spot`]).
#[derive(Debug, Clone, PartialEq)]
pub struct LineSpot {
    /// The record to belong to, and the line to ask for there.
    pub record: String,
    pub want: String,
    pub line: v2::Line,
    pub place: Place,
    /// The game's cross-platform rule covers the line's platform and the
    /// card is a game of it ([`library::rule_pair`]): for a line of another
    /// format than the game's.
    pub rule_pair: bool,
}

impl LineSpot {
    /// The folder that names the line ([`v2::Line::path`]).
    pub fn path(&self) -> &str {
        &self.line.path
    }

    /// Whether the line is written to, or reads, the folder `dir`.
    pub fn reads(&self, dir: &str) -> bool {
        library::reads(&self.line, dir)
    }

    /// Whether it is the line of a player of a Switch
    /// ([`library::is_player_line`]).
    pub fn is_player(&self) -> bool {
        library::is_player_line(&self.line)
    }
}

/// A version of a game on its card ([`library::Version`]).
#[derive(Debug, Clone, PartialEq)]
pub struct CardVersion {
    pub def: String,
    pub kind: Option<String>,
    pub player: bool,
    pub own: Option<LineSpot>,
    pub home: Option<LineSpot>,
    pub choice: Option<v2::SyncChoice>,
    pub entry: Option<v2::VersionAt>,
    pub also: Vec<v2::Who>,
    pub program: String,
}

impl CardVersion {
    /// Whether installs of the kind `kind` that keep the files `def` are
    /// this version.
    pub fn is(&self, def: &str, kind: Option<&str>, program: &str) -> bool {
        let one = |d: &str, k: Option<&str>, p: &str| d == def && p == program && upgrade::same_kind(k, kind);
        !self.player && (one(&self.def, self.kind.as_deref(), &self.program) || self.also.iter().any(|w| one(&w.def, Some(&w.kind), w.mark())))
    }

    /// It is on another version's line for the time being.
    pub fn is_guest(&self) -> bool {
        self.choice.is_none() && self.entry.as_ref().is_some_and(|e| e.line.is_empty() && e.basis != v2::ASKS)
    }

    /// The user is asked whether it is the version whose line it is on.
    pub fn asks(&self) -> bool {
        self.choice.is_none() && self.entry.as_ref().is_some_and(|e| e.basis == v2::ASKS)
    }

    /// Whether it syncs on the line `at`.
    pub fn is_on(&self, at: &LineSpot) -> bool {
        self.home.as_ref().is_some_and(|h| h.path() == at.path())
    }

    /// Whether the line `at` is the one of its own.
    pub fn owns(&self, at: &LineSpot) -> bool {
        self.own.as_ref().is_some_and(|o| o.path() == at.path())
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct KeptLine {
    /// The folders the cache is about: a line read from other folders
    /// starts again.
    dirs: Vec<String>,
    cache: LineCache,
}

fn lines_dir() -> PathBuf {
    paths::data_dir().join("lines")
}

fn line_file(key: &str) -> PathBuf {
    lines_dir().join(format!("{key}.json"))
}

/// Forget everything remembered about the cloud (another one was connected).
pub fn forget() {
    let _ = std::fs::remove_dir_all(lines_dir());
    let _ = state::update(|s| {
        s.cloud = CloudSeen::default();
        for g in s.games.values_mut() {
            g.line = None;
            g.cleaned_at = None;
        }
    });
}

fn place_of(line: &LineRef) -> Place {
    Place { game: line.game.clone(), line: line.line.clone(), folders: line.folders.clone(), dirs: line.dirs.clone() }
}

/// Whether what is remembered is about the line `want`.
fn is_for(known: &LineRef, want: &str) -> bool {
    match known.asked.as_str() {
        "" => want == library::MAIN_LINE,
        asked => asked == want,
    }
}

fn remember_place(key: &str, want: &str, place: &Place) {
    let line = LineRef {
        game: place.game.clone(),
        line: place.line.clone(),
        asked: if want == library::MAIN_LINE { String::new() } else { want.to_string() },
        folders: place.folders.clone(),
        dirs: place.dirs.clone(),
        checked_at: Some(Utc::now()),
        // As it was for the same line.
        settled: state::game(key).line.filter(|k| k.asked.is_empty() == (want == library::MAIN_LINE) && k.dirs.first() == place.dirs.first()).and_then(|k| k.settled),
    };
    let _ = state::update_game(key, |g| g.line = Some(line));
}

/// The id of the save line a device keeps to itself for the game it calls
/// `key`: `solo-` and four characters. It follows from the two, so the
/// device needs no look at the cloud to know it, comes back to the same
/// line when it leaves it and returns, and two devices don't arrive at the
/// same one.
pub fn own_line_id(device_id: &str, key: &str) -> String {
    const LETTERS: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";
    let hash = blake3::hash(format!("{device_id}\0{key}").as_bytes());
    let bytes = hash.as_bytes();
    let n = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let tail: String = (0..4).map(|i| LETTERS[((n >> (i * 5)) & 31) as usize] as char).collect();
    format!("solo-{tail}")
}

/// Whether `line` is one a device keeps to itself ([`own_line_id`]), this
/// one or another.
pub fn is_device_line(line: &str) -> bool {
    line.starts_with("solo-")
}

/// The save line a game on this device follows: the one chosen for it
/// ([`GameEntry::line`]). With nothing chosen it is the shared line, unless
/// the device keeps its games to itself ([`AppConfig::independent_saves`])
/// and the game has not synced here yet: then a line of the device's own.
/// `st` is what the device remembers of the game.
pub fn wanted_line(cfg: &AppConfig, game: &GameEntry, st: Option<&GameState>) -> String {
    if let Some(line) = game.line.as_ref().filter(|l| !l.is_empty()) {
        return line.clone();
    }
    let synced = st.is_some_and(|st| st.last_synced_id.is_some() || !st.pending.is_empty());
    if cfg.independent_saves && !synced {
        own_line_id(&cfg.device.id, &game.key)
    } else {
        library::MAIN_LINE.to_string()
    }
}

/// Line `want` of the game `key`, wherever it is now. A line the game had
/// before it became part of another card is found by its folder; one added
/// since is on the card.
fn line_of<'a>(records: &'a [v2::GameRecord], key: &str, want: &str) -> Option<(&'a v2::GameRecord, &'a v2::Line)> {
    library::resolve_line(records, key, want).or_else(|| {
        let record = library::resolve(records, key)?;
        record.lines.iter().find(|l| l.id == want).map(|l| (record, l))
    })
}

/// What the cloud has of a line this device looked for.
enum Seen {
    /// The line, in the game's record or where 0.6 keeps it.
    Line,
    /// The game has no record: only a device on 0.6 can have left
    /// something, under the key.
    NoRecord,
    /// A line no record has yet (one of this device's own): nothing.
    NewLine,
}

impl OpenLine {
    /// Keep the cache for the next run.
    pub fn remember(&self) {
        let kept = KeptLine { dirs: self.place.dirs.clone(), cache: self.cache.clone() };
        let _ = std::fs::create_dir_all(lines_dir());
        if let Ok(bytes) = serde_json::to_vec(&kept) {
            let _ = util::atomic_write(&line_file(&self.key), &bytes);
        }
    }

    /// The newest version: the last head when the line has forked.
    pub fn newest(&self) -> Option<&v2::IndexEntry> {
        self.view.head_entries().last()
    }
}

impl Cloud {
    pub fn new(store: Box<dyn Store>, device_id: &str, device_name: &str) -> Cloud {
        Cloud {
            store: Cached::new(store),
            device_id: device_id.to_string(),
            device_name: device_name.to_string(),
            library: Mutex::default(),
            old_at: Mutex::default(),
            games: Mutex::default(),
        }
    }

    /// With the games in `cfg`: the save line each follows
    /// ([`wanted_line`]), the record each belongs to and what each is.
    pub fn for_config(self, cfg: &AppConfig) -> Cloud {
        let state = state::load();
        {
            let mut games = self.games.lock().unwrap();
            for g in &cfg.games {
                let line = wanted_line(cfg, g, state.games.get(&g.key));
                let known = Known {
                    line: (line != library::MAIN_LINE).then_some(line),
                    record: g.record.clone().filter(|r| !r.is_empty()),
                    entry: Some(g.clone()),
                    line_name: None,
                    line_kind: None,
                    stand: None,
                };
                games.insert(g.key.clone(), known);
            }
        }
        self
    }

    /// From here on the game `key` follows the save line `line`.
    pub fn follow(&self, key: &str, line: &str) {
        self.games.lock().unwrap().entry(key.to_string()).or_default().line = Some(line.to_string());
    }

    /// The id of the save line the game `key` follows.
    pub fn following(&self, key: &str) -> String {
        let games = self.games.lock().unwrap();
        games
            .get(key)
            .and_then(|g| g.line.clone())
            .or_else(|| split_line_key(key).map(|(_, line)| line.to_string()))
            .unwrap_or_else(|| library::MAIN_LINE.to_string())
    }

    /// The record the game `key` belongs to, among `records`.
    ///
    /// - What is settled for it ([`GameEntry::record`]), while the cloud has
    ///   that record.
    /// - Else the record named like its key, when there is one: every game
    ///   that came from 0.6 and every game this device added first.
    /// - Else the card it is a version of, when that card has a line with
    ///   the very files this version keeps ([`library::line_to_join`]). That
    ///   is settled from then on, in the game's entry too.
    /// - Else its key: the record it gets with its first upload. Should that
    ///   record be of a game the cloud has a card of, the two become one
    ///   card ([`Cloud::merge_duplicates`]) and this stays the answer.
    ///
    /// Only games of this device are looked for by what they are; any other
    /// key is the record of that name. A game the user keeps apart from
    /// every other (`solo:…`, [`GameEntry::game`]) has nothing that finds a
    /// card, here or when records are merged.
    fn record_of(&self, key: &str, records: &[v2::GameRecord]) -> String {
        // A line key's line is on the card of its game: by the card's name
        // first, for the game here may be a version with a record of its own.
        if let Some((game, _)) = split_line_key(key) {
            return match library::get(records, game) {
                Some(card) => card.id.clone(),
                None => self.record_of(game, records),
            };
        }
        // Where its version belongs, when that isn't settled yet. What can't
        // be read is noticed by whoever reads the line.
        if let Ok(Some(stand)) = self.stand(key) {
            return stand.record;
        }
        let known = self.games.lock().unwrap().get(key).cloned().unwrap_or_default();
        if let Some(id) = known.record {
            if library::get(records, &id).is_some() {
                return id;
            }
        }
        if library::get(records, key).is_some() {
            return key.to_string();
        }
        let joined = known.entry.as_ref().and_then(|g| {
            let def = CloudGame::from(g);
            let (ids, format, files) = (upgrade::record_ids(&def), upgrade::line_format(&def), upgrade::line_def(&def));
            library::line_to_join(records, &ids, &format, &files, &upgrade::line_kind(g)).map(|r| r.id.clone())
        });
        match joined {
            Some(id) => {
                self.settle(key, &id);
                id
            }
            None => key.to_string(),
        }
    }

    /// The game `key` belongs to the record `record` from here on. One named
    /// like the game needs no note.
    fn settle(&self, key: &str, record: &str) {
        let note = Some(record.to_string()).filter(|r| r != key);
        self.games.lock().unwrap().entry(key.to_string()).or_default().record = note.clone();
        logger::log("cloud", format!("{key}: the cloud has this game as {record}; its saves continue there"));
        // Should this fail, the next look at the library finds the same card.
        let kept = config::update(|c| {
            if let Some(g) = c.game_mut(key) {
                g.record = note;
            }
            Ok(())
        });
        if let Err(e) = kept {
            logger::log("cloud", format!("{key}: could not note the game's record: {e:#}"));
        }
    }

    /// The game `key` as this device defines it from here on: its entry
    /// changed (it shares another line now, or no longer does).
    pub fn know(&self, game: &GameEntry) {
        let mut games = self.games.lock().unwrap();
        let known = games.entry(game.key.clone()).or_default();
        known.record = game.record.clone().filter(|r| !r.is_empty());
        known.stand = None;
        known.entry = Some(game.clone());
    }

    /// Whether the game `key` reads and writes its line through bindings
    /// ([`GameEntry::bind`]): the line's files are then not at the paths
    /// this version keeps them at.
    fn is_bound(&self, key: &str) -> bool {
        self.games.lock().unwrap().get(key).and_then(|g| g.entry.as_ref()).is_some_and(|g| !g.bind.is_empty())
    }

    /// What kind of install the game `key` of this device is
    /// ([`upgrade::line_kind`]), for a line it begins. `None` for a game
    /// this device doesn't have, and for one that reads another line
    /// through bindings (its own line holds that line's files).
    fn kind_of(&self, key: &str) -> Option<String> {
        let games = self.games.lock().unwrap();
        let entry = games.get(key).and_then(|g| g.entry.as_ref())?;
        entry.bind.is_empty().then(|| upgrade::line_kind(entry))
    }

    /// The kind of install a line the game `key` begins is for: the game's
    /// own ([`Cloud::kind_of`]), or what a line key was described as
    /// ([`Cloud::describe_new_line`]).
    fn new_kind(&self, key: &str) -> Option<String> {
        self.kind_of(key).or_else(|| self.games.lock().unwrap().get(key).and_then(|g| g.line_kind.clone()))
    }

    /// What says which game `key` is and which files it keeps: its ids,
    /// the format of its saves, the fingerprint of where they are, what kind
    /// of install it is, and the cross-platform rule its saves follow.
    pub(crate) fn identity(&self, key: &str) -> Option<Identity> {
        let entry = self.games.lock().unwrap().get(key).and_then(|g| g.entry.clone())?;
        let def = CloudGame::from(&entry);
        Some(Identity {
            ids: upgrade::record_ids(&def),
            format: upgrade::line_format(&def),
            def: upgrade::line_def(&def),
            kind: upgrade::line_kind(&entry),
            program: v2::Who::of(&GameEntry { bind: Vec::new(), ..entry.clone() }).mark().to_string(),
            rule: crate::crosssaves::rule_for(&entry),
        })
    }

    /// The versions of the game `key` its card knows, and the line each
    /// syncs on ([`library::versions`]). None while the cloud has no card of
    /// the game. The game records are read (not again within a minute).
    pub fn versions(&self, key: &str) -> Result<Vec<CardVersion>> {
        if self.access()? == Access::Legacy {
            return Ok(Vec::new());
        }
        let library = self.library()?;
        let records = &library.records;
        let me = self.identity(key);
        let Some(card) = self.card_of(key, me.as_ref(), records) else { return Ok(Vec::new()) };
        let spot = |s: library::Spot| LineSpot {
            record: s.record.id.clone(),
            want: s.want.to_string(),
            line: s.line.clone(),
            place: Place::of(card, s.line),
            rule_pair: me.as_ref().is_some_and(|me| me.rule.is_some_and(|rule| library::rule_pair(records, s.record, s.line, rule, &me.format))),
        };
        Ok(library::versions(records, card)
            .into_iter()
            .map(|v| CardVersion {
                def: v.def.to_string(),
                kind: v.kind.map(str::to_string),
                player: v.is_player(),
                own: v.own.map(spot),
                home: v.home.map(spot),
                choice: v.choice.cloned(),
                entry: v.entry.cloned(),
                also: v.also.iter().map(|w| (*w).clone()).collect(),
                program: v.program.to_string(),
            })
            .collect())
    }

    /// The folders of every save line of the game's card, the ones devices
    /// keep to themselves too.
    pub fn card_dirs(&self, key: &str) -> Result<BTreeSet<String>> {
        if self.access()? == Access::Legacy {
            return Ok(BTreeSet::new());
        }
        let library = self.library()?;
        let card = self.card_of(key, self.identity(key).as_ref(), &library.records);
        Ok(card.iter().flat_map(|c| &c.lines).flat_map(|l| std::iter::once(&l.path).chain(&l.also)).cloned().collect())
    }

    /// The card of the game `key` among `records`: the one it belongs to,
    /// else the one a strong id of it finds (`me`, for a version of it the
    /// cloud has nothing of yet).
    fn card_of<'a>(&self, key: &str, me: Option<&Identity>, records: &'a [v2::GameRecord]) -> Option<&'a v2::GameRecord> {
        let here = || self.card_for(records, self.game_here(key).as_ref()?, None);
        library::resolve(records, &self.record_of(key, records)).or_else(here).or_else(|| match library::find(records, &me?.ids) {
            library::Match::Record(card) => Some(card),
            _ => None,
        })
    }

    /// The line of another version that the version `key` shares through
    /// bindings, as the game's card has it ([`library::Version::home`]): a
    /// line of the device's own begun from there holds the same files.
    fn shared_line(&self, key: &str, records: &[v2::GameRecord]) -> Option<v2::Line> {
        let me = self.identity(key).filter(|_| self.is_bound(key))?;
        let card = self.card_of(key, Some(&me), records)?;
        let mine = library::versions(records, card).into_iter().find(|v| v.is(&me.def, Some(&me.kind), &me.program))?;
        mine.home.map(|at| at.line.clone())
    }

    /// The folder of the save line the game `key` follows now
    /// ([`v2::Line::path`]). None while the cloud has no such line.
    pub fn line_path(&self, key: &str) -> Result<Option<String>> {
        if self.access()? == Access::Legacy {
            return Ok(None);
        }
        let library = self.library()?;
        let record = self.record_of(key, &library.records);
        Ok(line_of(&library.records, &record, &self.following(key)).map(|(_, l)| l.path.clone()))
    }

    /// Whether the card of the game `key` has other versions of it, too.
    pub(crate) fn has_others(&self, key: &str) -> Result<bool> {
        if self.access()? == Access::Legacy {
            return Ok(false);
        }
        let library = self.library()?;
        Ok(self.card_of(key, self.identity(key).as_ref(), &library.records).is_some_and(|c| library::versions(&library.records, c).len() > 1))
    }

    /// Whether the card of the game `key` says which of its versions sync
    /// ([`v2::GameRecord::sync`]).
    pub fn has_choices(&self, key: &str) -> Result<bool> {
        if self.access()? == Access::Legacy {
            return Ok(false);
        }
        let library = self.library()?;
        Ok(self.card_of(key, self.identity(key).as_ref(), &library.records).is_some_and(|c| !c.sync.is_empty()))
    }

    /// The line the version `key`, which is only in the cloud, syncs on now,
    /// when that is another version's ([`library::Version::home`]): its line
    /// key, and the format of its files. The key of the version itself names
    /// the line of its own, where nothing is added meanwhile.
    pub(crate) fn shares(&self, key: &str) -> Result<Option<(String, String)>> {
        if split_line_key(key).is_some() || self.access()? == Access::Legacy {
            return Ok(None);
        }
        let library = self.library()?;
        let records = &library.records;
        let Some((card, own)) = line_of(records, key, library::MAIN_LINE) else { return Ok(None) };
        let version = library::versions(records, card).into_iter().find(|v| v.own.is_some_and(|at| at.line.path == own.path));
        let home = version.and_then(|v| v.home).filter(|at| at.line.path != own.path);
        Ok(home.map(|at| (line_key(&card.id, &at.line.id), at.line.format.clone())))
    }

    /// Whether the card of the game `key` says that saves were converted by
    /// hand between the platforms `a` and `b` ([`v2::GameRecord::converted`]).
    pub(crate) fn converted_by_hand(&self, key: &str, a: &str, b: &str) -> Result<bool> {
        if self.access()? == Access::Legacy {
            return Ok(false);
        }
        let library = self.library()?;
        let card = self.card_of(key, self.identity(key).as_ref(), &library.records);
        Ok(card.is_some_and(|c| c.converted.iter().any(|x| x.is_between(a, b))))
    }

    /// Note on the card of the first of the games `keys` the cloud has one of
    /// that saves were converted by hand between the platforms `from` and
    /// `to`.
    pub(crate) fn note_by_hand(&self, keys: &[&str], from: &str, to: &str) -> Result<()> {
        self.writable()?;
        let library = self.library()?;
        let Some(card) = keys.iter().find_map(|key| self.card_of(key, self.identity(key).as_ref(), &library.records)) else { return Ok(()) };
        if card.converted.iter().any(|x| x.is_between(from, to)) {
            return Ok(());
        }
        let (now, mut next) = (Utc::now(), card.clone());
        let done = v2::ByHand { from: from.to_string(), to: to.to_string(), by: self.device_name.clone(), at: now, extra: Default::default() };
        library::add_converted(&mut next.converted, &[done]);
        library::save(&self.store, &next, &self.device_id, now)?;
        self.forget_library();
        Ok(())
    }

    /// The format of the saves on the line `line` of the game record `game`
    /// ([`v2::Line::format`]), wherever that line is by now.
    pub(crate) fn line_format(&self, game: &str, line: &str) -> Result<Option<String>> {
        if self.access()? == Access::Legacy {
            return Ok(None);
        }
        let library = self.library()?;
        Ok(library::resolve_line(&library.records, game, line).map(|(_, l)| l.format.clone()))
    }

    /// Whether the cloud has a record named `id`, merged into another or
    /// not.
    pub fn has_record(&self, id: &str) -> Result<bool> {
        Ok(self.access()? != Access::Legacy && library::get(&self.library()?.records, id).is_some())
    }

    /// Set on the card `card` (the id of a record that is part of it) which
    /// lines versions of the game sync on ([`library::choose`]), and how ones
    /// that share a line take part in it (`binds`, by the line's folder), in
    /// one write. The choices are made here and now: after every choice the
    /// card has, whatever the clocks say. Returns when that is.
    pub fn set_sync(&self, card: &str, choices: &[v2::SyncChoice], binds: &[(String, v2::LineBind)]) -> Result<DateTime<Utc>> {
        self.writable()?;
        self.forget_library();
        let library = self.library()?;
        let Some(card) = library::resolve(&library.records, card) else {
            bail!(crate::tr!("云端还没有这个游戏的记录，先同步一次", "The cloud has no record of this game yet. Sync it once first"));
        };
        let now = Utc::now();
        let at = card.sync.iter().map(|c| c.at).max().map_or(now, |last| now.max(last + Duration::milliseconds(1)));
        let choices: Vec<v2::SyncChoice> = choices.iter().map(|c| v2::SyncChoice { by: self.device_name.clone(), at, ..c.clone() }).collect();
        let mut next = card.clone();
        library::choose(&mut next, &choices);
        for (path, bind) in binds {
            if let Some(l) = next.lines.iter_mut().find(|l| library::reads(l, path)) {
                let same = |b: &v2::LineBind| b.def == bind.def && b.kind == bind.kind && b.program == bind.program;
                if !l.binds.iter().any(|b| same(b) && b.map == bind.map) {
                    l.binds.retain(|b| !same(b));
                    l.binds.push(bind.clone());
                }
            }
        }
        if next != *card {
            library::save(&self.store, &next, &self.device_id, now)?;
            self.forget_library();
        }
        Ok(at)
    }

    /// Say with the choices made at `at` where the version came from: how it
    /// goes on with those saves is settled on this device.
    pub(crate) fn tell_from(&self, card: &str, at: DateTime<Utc>, from: &v2::LineAt) -> Result<()> {
        self.writable()?;
        self.forget_library();
        let library = self.library()?;
        let Some(card) = library::resolve(&library.records, card) else { return Ok(()) };
        let mut next = card.clone();
        next.sync.iter_mut().filter(|c| c.at == at && c.from.is_none()).for_each(|c| c.from = Some(from.clone()));
        if next != *card {
            library::save(&self.store, &next, &self.device_id, Utc::now())?;
            self.forget_library();
        }
        Ok(())
    }

    /// Begin a save line for `game`'s own version, in a record of its own
    /// with an id nobody has: for a version that goes back to a line of its
    /// own ([`crate::versions`]) while the record named like its key is
    /// another version's. Returns the record to belong to; its line is on
    /// the game's card, as with any version's ([`Cloud::place_to_write`]).
    pub fn begin(&self, game: &GameEntry) -> Result<String> {
        self.writable()?;
        let library = self.library()?;
        let now = Utc::now();
        let mut record = upgrade::record_for(&library::new_id(&game.name), Some(&CloudGame::from(game)), None, false);
        for l in record.lines.iter_mut() {
            l.kind = Some(upgrade::line_kind(game));
        }
        record.created_at = Some(library::made_at(&library.records, &record.ids, now));
        let saved = library::save(&self.store, &record, &self.device_id, now)?;
        self.forget_library();
        let id = saved.id.clone();
        let mut all = library.records.clone();
        all.push(saved);
        self.merge_duplicates(&all)?;
        Ok(id)
    }

    /// Read a save line that is not the one a game of this device follows.
    /// Nothing of it is remembered.
    pub fn peek(&self, place: &Place) -> Result<LineView> {
        saves::open(&self.store, place, &mut LineCache::default())
    }

    /// Whether the game `key` continues the saves of another game's card.
    fn is_version_of_another(&self, key: &str) -> bool {
        self.games.lock().unwrap().get(key).and_then(|g| g.record.as_deref()).is_some_and(|r| r != key)
    }

    /// Make one card of records that are the same game: two devices added
    /// it before either saw the other's record ([`library::dedupe_with`];
    /// the record that stays is written first). Their shared lines become
    /// one history where they hold the same files ([`library::same_saves`]);
    /// when both have versions the line shows a fork, and the next sync
    /// asks which to continue, as after any two devices played at once.
    /// Lines with other files stay lines of their own on the one card.
    ///
    /// No request unless there is something to merge. Returns whether
    /// records were written.
    fn merge_duplicates(&self, records: &[v2::GameRecord]) -> Result<bool> {
        let versions: Vec<&v2::VersionAt> = records.iter().filter(|r| r.merged_into.is_none()).flat_map(|r| &r.versions).collect();
        let of = |l: &v2::Line| versions.iter().find(|v| v.line == l.path);
        let join = |a: &v2::Line, b: &v2::Line| match (of(a), of(b)) {
            (Some(x), Some(y)) => super::whose::kin(&x.who, &y.who) == super::whose::Kin::Same,
            _ => library::same_saves(a, b),
        };
        let found = library::dedupe_with(records, &join);
        if found.is_empty() {
            return Ok(false);
        }
        let now = Utc::now();
        for d in &found {
            library::save(&self.store, &d.survivor, &self.device_id, now)?;
            for other in &d.losers {
                library::save(&self.store, other, &self.device_id, now)?;
                logger::log("cloud", format!("{} and {} are one game: one card from here on", d.survivor.id, other.id));
            }
        }
        self.forget_library();
        // A line may be on another card now, or read more folders.
        let _ = state::update(|s| {
            for g in s.games.values_mut() {
                g.line = None;
            }
        });
        Ok(true)
    }

    pub fn kind(&self) -> &'static str {
        self.store.kind()
    }

    pub fn account(&self) -> Result<AccountInfo> {
        self.store.check()?;
        let (used, total) = self.store.quota().unwrap_or((None, None));
        Ok(AccountInfo { label: self.store.label(), used, total })
    }

    /// The cloud folder as path-based storage, for everything that is not a
    /// save snapshot (playtime, screenshots, ...) and for the modules that
    /// work on the layout itself. Small files read through it are kept on
    /// this device while the folder listing says they have not changed.
    pub fn files(&self) -> &dyn Store {
        &self.store
    }

    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    pub fn device_name(&self) -> &str {
        &self.device_name
    }

    // ------------------------------------------------------------ layout

    /// What this build may do with the cloud. One read of `format.json`,
    /// unless this device saw it with this build's layout recently, or this
    /// one with an older layout a moment ago.
    pub fn access(&self) -> Result<Access> {
        let seen = state::load().cloud;
        let fresh = seen.checked_at.is_some_and(|t| Utc::now() - t < Duration::hours(LAYOUT_FRESH_HOURS));
        if fresh && !seen.read_only && seen.layout == v2::LAYOUT {
            return Ok(Access::ReadWrite);
        }
        if self.is_taken_for_old() {
            return Ok(Access::Legacy);
        }
        self.look_at_layout()
    }

    /// Whether this program saw the cloud with an older layout, or none, a
    /// moment ago. No request.
    fn is_taken_for_old(&self) -> bool {
        self.old_at.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|at| at.elapsed() < LIBRARY_FRESH)
    }

    fn look_at_layout(&self) -> Result<Access> {
        let access = v2::access(v2::read_format(&self.store)?.as_ref());
        let seen = CloudSeen {
            layout: match &access {
                Access::Legacy => 1,
                Access::ReadWrite => v2::LAYOUT,
                Access::ReadOnly { layout, .. } => *layout,
            },
            read_only: matches!(access, Access::ReadOnly { .. }),
            checked_at: Some(Utc::now()),
        };
        let _ = state::update(|s| s.cloud = seen);
        *self.old_at.lock().unwrap_or_else(|e| e.into_inner()) = (access == Access::Legacy).then(Instant::now);
        Ok(access)
    }

    /// Whether the cloud still has the layout of 0.6, or none yet
    /// ([`Cloud::access`]).
    pub fn is_legacy(&self) -> Result<bool> {
        Ok(self.access()? == Access::Legacy)
    }

    /// Whether writing to the cloud first takes a while: 0.6 wrote games into
    /// it, which [`Cloud::writable`] upgrades. One nobody has used yet is
    /// ready at once.
    pub fn has_to_be_upgraded(&self) -> Result<bool> {
        Ok(self.is_legacy()? && self.store.list("games")?.iter().any(|e| e.is_dir))
    }

    /// Make sure this build may write to the cloud; a cloud that 0.6 wrote
    /// is upgraded first ([`upgrade::run`]). Every function that writes
    /// save data calls this.
    pub fn writable(&self) -> Result<()> {
        match self.access()? {
            Access::ReadWrite => Ok(()),
            Access::ReadOnly { min_app, .. } => bail!(crate::tr!(
                "云端的数据是更新版本的 Ludonimbus 写的（需要 {} 或更高）。请先更新这台设备上的 Ludonimbus",
                "The data in the cloud was written by a newer Ludonimbus ({} or later is needed). Update Ludonimbus on this device first",
                if min_app.is_empty() { "?".to_string() } else { min_app }
            )),
            Access::Legacy => {
                logger::log("cloud", "upgrading the cloud to layout 2");
                let report = upgrade::run(&self.store, &self.device_id, &self.device_name, Utc::now(), &mut |p| {
                    logger::log("cloud", format!("upgrade: {} ({}/{})", p.game, p.done + 1, p.total));
                })?;
                logger::log(
                    "cloud",
                    format!("upgraded: {} games, {} merged, {} snapshots, {} kept saves", report.games, report.merged, report.snapshots, report.pins),
                );
                *self.old_at.lock().unwrap_or_else(|e| e.into_inner()) = None;
                // Games may have become one card: every line is looked up again.
                self.forget_library();
                let _ = state::update(|s| {
                    s.cloud = CloudSeen { layout: v2::LAYOUT, read_only: false, checked_at: Some(Utc::now()) };
                    for g in s.games.values_mut() {
                        g.line = None;
                    }
                });
                Ok(())
            }
        }
    }

    /// [`Cloud::writable`] for what is done at once, while the user looks on
    /// (the shelves and collections): a cloud nobody has used yet is made
    /// ready, one that 0.6 wrote is left to the first upload, which takes
    /// its time to upgrade it.
    pub fn writable_at_once(&self) -> Result<()> {
        if self.has_to_be_upgraded()? {
            bail!(crate::tr!(
                "云端还是旧版本的格式，升级完成后才能收藏和整理收藏夹",
                "The cloud still has the older layout; favorites and collections work once it is upgraded"
            ));
        }
        self.writable()
    }

    // ------------------------------------------------------------- lines

    /// Every game record: one listing, and a read for each record that
    /// changed since this device read it. Not asked again for a minute.
    pub fn library(&self) -> Result<Arc<Library>> {
        // Held through the load, so threads asking at once load it once. A
        // load that panicked leaves at worst the old copy, which is still
        // valid: the lock is taken over rather than failing every later call.
        let mut kept = self.library.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, library)) = kept.as_ref() {
            if at.elapsed() < LIBRARY_FRESH {
                return Ok(library.clone());
            }
        }
        let library = Arc::new(library::load(&self.store, &mut LibraryCache::default())?);
        *kept = Some((Instant::now(), library.clone()));
        Ok(library)
    }

    /// Whether the game records are at hand: [`Cloud::library`] costs
    /// nothing now.
    pub fn library_at_hand(&self) -> bool {
        self.library.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|(at, _)| at.elapsed() < LIBRARY_FRESH)
    }

    /// After a record was written: the next look reads them again.
    fn forget_library(&self) {
        *self.library.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// [`Cloud::forget_library`], for a record written elsewhere
    /// ([`crate::shelf::set`]).
    pub fn forget_records(&self) {
        self.forget_library();
    }

    /// The tags of every card ([`v2::GameRecord::tags`]: the collection's
    /// shelves, [`crate::shelf`]), by record id. A record another took over
    /// has the survivor's. Nothing on a cloud of the older layout.
    pub fn record_tags(&self) -> Result<BTreeMap<String, Vec<String>>> {
        if self.access()? == Access::Legacy {
            return Ok(BTreeMap::new());
        }
        let library = self.library()?;
        Ok(library
            .records
            .iter()
            .filter_map(|r| {
                let card = library::resolve(&library.records, &r.id)?;
                (!card.tags.is_empty()).then(|| (r.id.clone(), card.tags.clone()))
            })
            .collect())
    }

    /// What kinds of installs began each card's save lines
    /// ([`v2::Line::kind`]: `steam`, `epic`, `xbox`, `switch`, `emu:<rule>`…),
    /// by record id, each kind once. A record another took over has the
    /// survivor's. Lines from before 1.0 don't say and aren't counted; a card
    /// with none that says isn't listed. Nothing on a cloud of the older
    /// layout.
    pub fn record_kinds(&self) -> Result<BTreeMap<String, Vec<String>>> {
        if self.access()? == Access::Legacy {
            return Ok(BTreeMap::new());
        }
        let library = self.library()?;
        Ok(library
            .records
            .iter()
            .filter_map(|r| {
                let card = library::resolve(&library.records, &r.id)?;
                let mut kinds: Vec<String> = card.lines.iter().filter_map(|l| l.kind.clone()).collect();
                kinds.sort();
                kinds.dedup();
                (!kinds.is_empty()).then(|| (r.id.clone(), kinds))
            })
            .collect())
    }

    /// What kind of install began each save line ([`v2::Line::kind`]), by
    /// the line's folder: which platform's version a key's own saves are of,
    /// also when its card has several. From the same reading of the records
    /// as [`Cloud::record_kinds`]. Lines that don't say aren't listed.
    pub fn line_kinds(&self) -> Result<BTreeMap<String, String>> {
        if self.access()? == Access::Legacy {
            return Ok(BTreeMap::new());
        }
        let library = self.library()?;
        Ok(library
            .records
            .iter()
            .filter_map(|r| library::resolve(&library.records, &r.id))
            .flat_map(|card| card.lines.iter().filter_map(|l| Some((l.path.clone(), l.kind.clone()?))))
            .collect())
    }

    /// The folders of the save lines that have online auto-sync on
    /// ([`v2::Line::auto`]), over every card. From the same reading of the
    /// records as [`Cloud::record_tags`]. Nothing on a cloud of the older
    /// layout.
    pub fn record_autos(&self) -> Result<std::collections::BTreeSet<String>> {
        if self.access()? == Access::Legacy {
            return Ok(Default::default());
        }
        let library = self.library()?;
        Ok(library
            .records
            .iter()
            .filter_map(|r| library::resolve(&library.records, &r.id))
            .flat_map(|card| card.lines.iter().filter(|l| l.auto.as_ref().is_some_and(|a| a.on)).map(|l| l.path.clone()))
            .collect())
    }

    /// Where the save line of the game `key` is, for reading. No request
    /// when this device has seen the game's record before.
    pub fn place(&self, key: &str) -> Result<Place> {
        Ok(self.find(key)?.0)
    }

    /// [`Cloud::place`], and what the cloud is known to have there.
    fn find(&self, key: &str) -> Result<(Place, Seen)> {
        let want = self.following(key);
        if let Some(stand) = self.stand(key)? {
            return Ok((stand.place.clone(), if stand.is_there() { Seen::Line } else { Seen::NewLine }));
        }
        if let Some(line) = state::game(key).line.filter(|l| is_for(l, &want)) {
            return Ok((place_of(&line), Seen::Line));
        }
        let shared = want == library::MAIN_LINE;
        // Where a line that no record has yet will be.
        let new_line = |record: Option<&v2::GameRecord>| {
            let (game, folders) = match record {
                Some(r) if !r.folders.is_empty() => (r.id.clone(), r.folders.clone()),
                _ => (game_of(key).to_string(), vec![game_of(key).to_string()]),
            };
            let dirs = vec![v2::line_dir(&folders[0], &want)];
            Place { game, line: want.clone(), folders, dirs }
        };
        if self.access()? == Access::Legacy {
            // Not remembered: the upgrade may put the line on another card.
            return Ok(if shared { (Place::of_key(game_of(key)), Seen::Line) } else { (new_line(None), Seen::NewLine) });
        }
        let library = self.library()?;
        let record = self.record_of(key, &library.records);
        if let Some((record, line)) = line_of(&library.records, &record, &want) {
            let place = Place::of(record, line);
            remember_place(key, &want, &place);
            return Ok((place, Seen::Line));
        }
        if shared {
            // No record yet: there is nothing to read but what a device on
            // 0.6 may have left under this key.
            return Ok((Place::of_key(game_of(key)), Seen::NoRecord));
        }
        Ok((new_line(library::resolve(&library.records, &record)), Seen::NewLine))
    }

    /// Look at the record of the game `key` again when this device hasn't
    /// for a day: its line may read more folders now (games that became one
    /// card, a device on 0.6 that uploaded). A device that writes notices
    /// in [`Cloud::place_to_write`]; this is for one that only reads. One
    /// listing, and a read when the record changed. For after playing,
    /// never before.
    pub fn look_again(&self, key: &str) -> Result<()> {
        let Some(known) = state::game(key).line else { return Ok(()) };
        if known.checked_at.is_some_and(|t| Utc::now() - t < Duration::hours(LINE_FRESH_HOURS)) || self.access()? != Access::ReadWrite {
            return Ok(());
        }
        let want = self.following(key);
        let library = self.library()?;
        let record = self.record_of(key, &library.records);
        if let Some((record, line)) = line_of(&library.records, &record, &want) {
            remember_place(key, &want, &Place::of(record, line));
        }
        Ok(())
    }

    /// Where the save line of the game `key` is, for writing: the cloud is
    /// upgraded when it has to be, and a game the cloud doesn't know gets its
    /// record. The record is made from `def`, the game's definition; without
    /// one, from the `game.json` under the key in the cloud.
    ///
    /// `has_old`: the folder 0.6 keeps this key's snapshots in has some. The
    /// line of a new game reads that folder only then, as after an upgrade
    /// ([`upgrade::record_for`]).
    ///
    /// A line of the device's own that the record doesn't have is added to
    /// it, named after the device, for the files this version keeps.
    ///
    /// The game's record is looked at once a day. That is also when records
    /// that are one game become one card ([`Cloud::merge_duplicates`]), and
    /// when the record learns what this version knows the game by (`ids`),
    /// so that versions added later find the card.
    pub fn place_to_write(&self, key: &str, def: Option<&CloudGame>, has_old: bool) -> Result<Place> {
        self.writable()?;
        let want = self.following(key);
        self.settle_to_write(key)?;
        let known = state::game(key).line.filter(|l| is_for(l, &want));
        if let Some(line) = &known {
            if line.checked_at.is_some_and(|t| Utc::now() - t < Duration::hours(LINE_FRESH_HOURS)) {
                return Ok(place_of(line));
            }
        }
        let mut library = self.library()?;
        if self.merge_duplicates(&library.records)? {
            library = self.library()?;
        }
        self.doubt_place(key, &library.records)?;
        let record_id = self.settled_record(key, &library.records).unwrap_or_else(|| self.record_of(key, &library.records));
        let ids = def.map(upgrade::record_ids).unwrap_or_default();
        if let Some((record, line)) = line_of(&library.records, &record_id, &want) {
            let place = Place::of(record, line);
            let mut more = record.clone();
            library::add_ids(&mut more.ids, &ids);
            // A line that doesn't say which files it holds (its folder had
            // no definition when the cloud was upgraded) holds the ones of
            // the game that syncs with it; not of one that reads it through
            // bindings, whose files are elsewhere.
            if let (None, Some(def)) = (&line.def, def.filter(|d| upgrade::line_format(d) == line.format && !self.is_bound(key))) {
                if let Some(l) = more.lines.iter_mut().find(|l| l.id == line.id) {
                    l.def = Some(upgrade::line_def(def));
                }
            }
            if more != *record {
                match library::save(&self.store, &more, &self.device_id, Utc::now()) {
                    Ok(_) => self.forget_library(),
                    Err(e) => logger::log("cloud", format!("{key}: could not add to the game's record: {e:#}")),
                }
            }
            remember_place(key, &want, &place);
            return Ok(place);
        }
        let now = Utc::now();
        let found = library::resolve(&library.records, &record_id);
        let created = found.is_none();
        let mut record = match found {
            // The game is known, the line is new.
            Some(record) => record.clone(),
            // The same record the upgrade would have made for this key, so
            // two devices that add the game at the same time write the same
            // thing.
            None => {
                let stored = match def {
                    Some(_) => None,
                    None => self.game_def(game_of(key))?,
                };
                // The caller read the line this game follows. When that is
                // not the shared one, what 0.6 left is one more listing.
                let has_old = match want == library::MAIN_LINE {
                    true => has_old,
                    false => self.store.list(&v2::legacy_dir(game_of(key)))?.iter().any(|e| !e.is_dir && e.name.ends_with(".json")),
                };
                // Its name is another game's: then not under that.
                let name = self.stand(key)?.map_or_else(|| game_of(key).to_string(), |s| s.record);
                let mut record = upgrade::record_for(&name, def.or(stored.as_ref()), None, has_old);
                // Which kind of install begins its line: only the same kind
                // continues it by itself ([`library::line_to_join`]).
                if let Some(kind) = self.new_kind(key) {
                    for l in record.lines.iter_mut().filter(|l| l.kind.is_none()) {
                        l.kind = Some(kind.clone());
                    }
                }
                record
            }
        };
        library::add_ids(&mut record.ids, &ids);
        if created {
            // After the card it may join, whatever this device's clock says:
            // else this record would stay and the card be merged into it.
            record.created_at = Some(library::made_at(&library.records, &record.ids, now));
            if want == library::MAIN_LINE {
                self.began(key, &mut record);
            }
        }
        if !record.lines.iter().any(|l| l.id == want) {
            // A line of this device's own holds the files this version
            // keeps; for a game the device doesn't define, those of the
            // game's shared line.
            let shared = self.shared_line(key, &library.records);
            let like = shared.as_ref().or_else(|| record.lines.iter().find(|l| l.id == library::MAIN_LINE)).or_else(|| record.lines.first());
            // A version that reads another's line through bindings writes
            // that line's files to its own line too.
            let def = def.filter(|_| !self.is_bound(key));
            let format = def.map(upgrade::line_format).or_else(|| like.map(|l| l.format.clone()));
            let files = def.map(upgrade::line_def).or_else(|| like.and_then(|l| l.def.clone()));
            let kind = def.and(self.new_kind(key)).or_else(|| like.and_then(|l| l.kind.clone()));
            let folder = record.folders.first().cloned().unwrap_or_else(|| game_of(key).to_string());
            let own = want != library::MAIN_LINE;
            let named = self.games.lock().unwrap().get(key).and_then(|g| g.line_name.clone());
            record.lines.push(v2::Line {
                id: want.clone(),
                format: format.unwrap_or_else(|| "pc".to_string()),
                scope: if own { v2::SCOPE_INDEPENDENT } else { v2::SCOPE_SHARED }.to_string(),
                name: own.then(|| named.unwrap_or_else(|| self.device_name.clone())),
                path: v2::line_dir(&folder, &want),
                def: files,
                kind,
                ..Default::default()
            });
        }
        let saved = library::save(&self.store, &record, &self.device_id, now)?;
        self.forget_library();
        if created {
            // The cloud may have a card of this game already, with other
            // files (another store's version) or made at the same moment:
            // one card then, which this record's line goes to.
            let mut all: Vec<v2::GameRecord> = library.records.iter().filter(|r| r.id != saved.id).cloned().collect();
            all.push(saved.clone());
            if self.merge_duplicates(&all)? {
                let library = self.library()?;
                if let Some((record, line)) = line_of(&library.records, &record_id, &want) {
                    let place = Place::of(record, line);
                    remember_place(key, &want, &place);
                    if want == library::MAIN_LINE {
                        self.note_settled(key);
                    }
                    return Ok(place);
                }
            }
        }
        let line = saved
            .lines
            .iter()
            .find(|l| l.id == want)
            .ok_or_else(|| anyhow!(crate::tr!("云端的游戏记录 {key} 没有这条存档线", "The game record {key} in the cloud doesn't have this save line")))?;
        let place = Place::of(&saved, line);
        // Another device made it at the same moment, for another version:
        // before anything goes up, this one gets a line of its own.
        if created && want == library::MAIN_LINE && self.is_taken(key, &saved, place.dir()) {
            logger::log("cloud", format!("{key}: another version made the card {} at the same moment", saved.id));
            self.forget_stand(key);
            self.settle_to_write(key)?;
            if let Some(line) = state::game(key).line.filter(|l| is_for(l, &want)) {
                return Ok(place_of(&line));
            }
        }
        remember_place(key, &want, &place);
        if want == library::MAIN_LINE {
            self.note_settled(key);
        }
        Ok(place)
    }

    /// Give the save line the game `key` follows a name (a line of its own:
    /// "the kid's PC"). The game's record is read and written.
    pub fn name_line(&self, key: &str, name: &str) -> Result<()> {
        self.writable()?;
        let want = self.following(key);
        self.forget_library();
        let library = self.library()?;
        let id = self.record_of(key, &library.records);
        let Some((record, line)) = line_of(&library.records, &id, &want) else {
            bail!(crate::tr!("云端还没有这台设备的存档", "The cloud doesn't have this device's saves yet"));
        };
        let name = Some(name.trim().to_string()).filter(|n| !n.is_empty());
        if line.name == name {
            return Ok(());
        }
        let mut record = record.clone();
        let id = line.id.clone();
        if let Some(l) = record.lines.iter_mut().find(|l| l.id == id) {
            l.name = name;
        }
        library::save(&self.store, &record, &self.device_id, Utc::now())?;
        self.forget_library();
        Ok(())
    }

    /// The save lines the game `key` could follow: those of its card that
    /// hold the files its shared line holds (the same format, and the same
    /// files where both lines say which those are). None when the cloud has
    /// no record of the game.
    pub fn lines_of(&self, key: &str) -> Result<Vec<v2::Line>> {
        if self.access()? == Access::Legacy {
            return Ok(Vec::new());
        }
        let library = self.library()?;
        if let Some((card, like)) = self.begins_on(key, &library.records) {
            return Ok(card.lines.iter().filter(|l| like_line(l, &like)).cloned().collect());
        }
        let id = self.record_of(key, &library.records);
        let Some(record) = library::resolve(&library.records, &id) else { return Ok(Vec::new()) };
        // The line it follows says which files those are, and the shared line
        // of its record: not for a version that shares another's line, which
        // may be one of a card whose own shared line is a third version's.
        let here = line_of(&library.records, &id, &self.following(key)).map(|(_, l)| l.clone());
        let main = || line_of(&library.records, &id, library::MAIN_LINE).map(|(_, l)| l.clone());
        let like: Vec<v2::Line> = match (self.is_bound(key), here) {
            (true, Some(here)) => vec![here],
            (true, None) => self.shared_line(key, &library.records).or_else(main).into_iter().collect(),
            (false, here) => here.into_iter().chain(main()).collect(),
        };
        if like.is_empty() {
            return Ok(record.lines.clone());
        }
        Ok(record.lines.iter().filter(|l| like.iter().any(|x| like_line(l, x))).cloned().collect())
    }

    /// The save lines the game `key` could follow besides the one it
    /// follows now ([`Cloud::lines_of`]), each with where it is.
    pub fn other_lines(&self, key: &str) -> Result<Vec<(v2::Line, Place)>> {
        let lines = self.lines_of(key)?;
        if lines.is_empty() {
            return Ok(Vec::new());
        }
        let here = self.place(key)?;
        let library = self.library()?;
        let id = self.record_of(key, &library.records);
        let record = self.begins_on(key, &library.records).map(|(card, _)| card).or_else(|| library::resolve(&library.records, &id));
        let Some(record) = record else { return Ok(Vec::new()) };
        Ok(lines
            .into_iter()
            .filter(|l| l.path != here.dir())
            .map(|l| {
                let place = Place::of(record, &l);
                (l, place)
            })
            .collect())
    }

    /// Make the line of the game `key` read the folder 0.6 keeps the key's
    /// snapshots in, when the line doesn't yet and a device still on 0.6 has
    /// put something there. One listing; returns whether the line changed.
    pub fn adopt_old_folder(&self, key: &str) -> Result<bool> {
        let Some(known) = state::game(key).line else { return Ok(false) };
        let old = v2::legacy_dir(key);
        // Only the shared line: what a device on 0.6 uploads is the game's
        // progress as the other devices share it.
        if !known.asked.is_empty() || known.dirs.contains(&old) || self.access()? != Access::ReadWrite {
            return Ok(false);
        }
        if !self.store.list(&old)?.iter().any(|e| !e.is_dir && e.name.ends_with(".json")) {
            return Ok(false);
        }
        let Some(mut record) = library::read(&self.store, &known.game)? else { return Ok(false) };
        let Some(line) = record.lines.iter_mut().find(|l| l.id == known.line) else { return Ok(false) };
        if line.path != old && !line.also.contains(&old) {
            line.also.push(old);
            library::save(&self.store, &record, &self.device_id, Utc::now())?;
            self.forget_library();
        }
        // Looked up again the next time the line is opened.
        let _ = state::update_game(key, |g| g.line = None);
        Ok(true)
    }

    /// The folders under `games/` of the game `key` is an install of: those
    /// of its record, where its playtime, achievements, screenshots and
    /// artwork are ([`super::gamedata`]). What [`Cloud::place`] costs.
    pub fn game_folders(&self, key: &str) -> Result<Vec<String>> {
        Ok(self.place(key)?.folders)
    }

    fn kept_cache(key: &str, place: &Place) -> LineCache {
        std::fs::read(line_file(key))
            .ok()
            .and_then(|b| serde_json::from_slice::<KeptLine>(&b).ok())
            .filter(|k| k.dirs == place.dirs)
            .map(|k| k.cache)
            .unwrap_or_default()
    }

    /// Read the save line of the game `key`.
    ///
    /// A game the cloud has no record of has no saves there, unless a device
    /// on 0.6 uploaded some: one listing of the game's folder tells, and
    /// the line's folders are only read when there is something.
    pub fn open(&self, key: &str) -> Result<OpenLine> {
        let (mut place, mut seen) = self.find(key)?;
        if matches!(seen, Seen::NoRecord) {
            let folder = self.store.list(&join(&["games", game_of(key)]))?;
            let has = folder.iter().any(|e| e.is_dir && matches!(e.name.as_str(), "saves" | "snapshots"));
            seen = Seen::NewLine;
            if has {
                // Saves, and no record in what this program read of the
                // games: another device began it since. Whose they are its
                // card says, so it is looked at before anything is compared.
                self.forget_library();
                self.forget_stand(key);
                (place, seen) = self.find(key)?;
                if matches!(seen, Seen::NoRecord) {
                    seen = Seen::Line;
                }
            }
        }
        let empty = !matches!(seen, Seen::Line);
        if empty {
            return Ok(OpenLine { key: key.to_string(), place, view: LineView::default(), cache: LineCache::default() });
        }
        let line = self.open_at(key, place)?;
        // Nobody had begun this cloud, or only 0.6, when this program looked;
        // by now there are saves only the new layout has.
        let of_now = |s: &v2::IndexEntry| line.place.dir_of(&line.view, &s.id).is_some_and(|d| v2::legacy_key(d).is_none());
        if self.is_taken_for_old() && line.view.snapshots.iter().any(of_now) && self.look_at_layout()? != Access::Legacy {
            self.forget_library();
            self.forget_stand(key);
            return self.open(key);
        }
        Ok(line)
    }

    /// What this device remembers of version `id` of the line the game
    /// `key` follows, from the last time it read that line: no request when
    /// the line's place is known. Versions never change, so this is what
    /// the cloud has, but for the name it may be kept under since.
    pub fn remembered(&self, key: &str, id: &str) -> Option<v2::IndexEntry> {
        let place = self.place(key).ok()?;
        Self::kept_cache(key, &place).snapshots.remove(id)
    }

    /// Read a save line whose place the caller knows.
    pub fn open_at(&self, key: &str, place: Place) -> Result<OpenLine> {
        let mut cache = Self::kept_cache(key, &place);
        let before = cache.clone();
        let mut view = saves::open(&self.store, &place, &mut cache)?;
        self.mark(key, &place, &mut view)?;
        let line = OpenLine { key: key.to_string(), place, view, cache };
        if line.cache != before {
            line.remember();
        }
        Ok(line)
    }

    /// Read the line again after it changed, with the same cache.
    pub fn reopen(&self, line: &mut OpenLine) -> Result<()> {
        line.view = saves::open(&self.store, &line.place, &mut line.cache)?;
        self.mark(&line.key, &line.place, &mut line.view)?;
        line.remember();
        Ok(())
    }

    // ------------------------------------- snapshots, in the shape of 0.6

    /// Every version of the game `key`, oldest first.
    pub fn list_snapshots(&self, key: &str) -> Result<Vec<SnapshotSummary>> {
        Ok(summaries(&self.open(key)?.view))
    }

    pub fn get_meta(&self, key: &str, id: &str) -> Result<SnapshotMeta> {
        let line = self.open(key)?;
        let manifest = saves::manifest(&self.store, &line.place, &line.view, id)?;
        Ok(SnapshotMeta::of(&manifest, key, line.view.get(id)))
    }

    /// One version as a zip: `files/<path>` and `snapshot.json`.
    pub fn download(&self, key: &str, id: &str, dest: &Path) -> Result<()> {
        let line = self.open(key)?;
        let manifest = saves::manifest(&self.store, &line.place, &line.view, id)?;
        let meta = SnapshotMeta::of(&manifest, key, line.view.get(id));
        let work = paths::staging_dir().join(format!("download-{}", ulid::Ulid::new()));
        let files = work.join("files");
        let result = saves::fetch(&self.store, &line.place, &line.view, &manifest, None, &files, &work.join("packs"))
            .and_then(|_| crate::snapshot::zip_dir(&files, &meta, dest));
        let _ = std::fs::remove_dir_all(&work);
        result
    }

    // --------------------------------------------- devices, definitions

    pub fn put_device(&self, device: &DeviceInfo) -> Result<()> {
        self.store.write(&join(&["devices", &format!("{}.json", device.id)]), &serde_json::to_vec_pretty(device)?)
    }

    /// Remove a retired device's record (`devices/<id>.json`) and its list
    /// of the games it has ([`crate::presence`]) from the cloud. Does not
    /// touch any game save snapshots or lines.
    pub fn delete_device(&self, id: &str) -> Result<()> {
        if id.is_empty() || id.contains('/') || id.contains('\\') || id.contains("..") {
            bail!("invalid device id");
        }
        self.store.remove(&join(&["devices", &format!("{id}.json")]))?;
        self.store.remove(&crate::presence::path(id))
    }

    pub fn list_devices(&self) -> Result<Vec<DeviceInfo>> {
        let mut out = Vec::new();
        for e in self.store.list("devices")? {
            if e.is_dir || !e.name.ends_with(".json") {
                continue;
            }
            if let Some(bytes) = self.store.read(&join(&["devices", &e.name]))? {
                if let Ok(d) = serde_json::from_slice(&bytes) {
                    out.push(d);
                }
            }
        }
        Ok(out)
    }

    /// A game's definition as 0.6 keeps it (`games/<key>/game.json`): what
    /// other devices need to find its saves. Game records don't hold that
    /// yet, so this file is still written.
    ///
    /// Not for a version that continues the saves of another game's card:
    /// that card has its definition, and a folder under this key would show
    /// up as one more game wherever the cloud's games are listed. Nor for one
    /// that has no line of its own yet: what is there is another version's.
    pub fn put_game(&self, game: &CloudGame) -> Result<()> {
        if !self.has_details(&game.key)? {
            return Ok(());
        }
        if let Some(own) = self.own_record(&game.key) {
            // Beside the other version's: by the name of its own record.
            let game = CloudGame { key: own.clone(), ..game.clone() };
            return self.store.write(&join(&["games", &own, "game.json"]), &serde_json::to_vec_pretty(&game)?);
        }
        if self.is_version_of_another(&game.key) {
            return Ok(());
        }
        self.store.write(&join(&["games", &game.key, "game.json"]), &serde_json::to_vec_pretty(game)?)
    }

    /// The definition of one game, if the cloud has it.
    pub fn game_def(&self, key: &str) -> Result<Option<CloudGame>> {
        Ok(self.store.read(&join(&["games", key, "game.json"]))?.and_then(|bytes| serde_json::from_slice(&bytes).ok()))
    }

    pub fn list_games(&self) -> Result<Vec<CloudGame>> {
        let mut out = Vec::new();
        for e in self.store.list("games")? {
            if !e.is_dir {
                continue;
            }
            if let Some(bytes) = self.store.read(&join(&["games", &e.name, "game.json"]))? {
                if let Ok(g) = serde_json::from_slice(&bytes) {
                    out.push(g);
                }
            }
        }
        Ok(out)
    }

    // ------------------------------------------------- lines by line key

    /// The card the game `key` belongs to as it is now, with every save
    /// line. A line key naming one of them is `line_key(&card.id, &line.id)`.
    /// `None` when the cloud has no record of it (or is still laid out the
    /// way 0.6 left it). The game records are read (not again within a
    /// minute).
    pub fn card(&self, key: &str) -> Result<Option<v2::GameRecord>> {
        if self.access()? == Access::Legacy {
            return Ok(None);
        }
        let library = self.library()?;
        let id = self.record_of(key, &library.records);
        // Its version may get a line of its own there and has none yet.
        let game = self.game_here(key);
        let card = library::resolve(&library.records, &id).or_else(|| self.card_for(&library.records, game.as_ref()?, None));
        Ok(card.cloned())
    }

    /// The name and kind of install ([`v2::Line::kind`]) the line of the
    /// line key `key` gets when a write adds it to the card
    /// ([`Cloud::place_to_write`]), and the card's lines get when that write
    /// makes the card. A line the card has keeps its own.
    pub fn describe_new_line(&self, key: &str, name: &str, kind: &str) {
        let mut games = self.games.lock().unwrap();
        let known = games.entry(key.to_string()).or_default();
        known.line_name = Some(name.to_string());
        known.line_kind = Some(kind.to_string());
    }
}

/// The versions of a line as the app lists them, oldest first.
pub fn summaries(view: &LineView) -> Vec<SnapshotSummary> {
    // The newest of this version: another's on the same line is none here.
    let own: Vec<usize> = (0..view.snapshots.len()).filter(|&i| !view.snapshots[i].foreign).collect();
    let heads: Vec<usize> = match own.len() == view.snapshots.len() {
        true => view.heads.clone(),
        false => super::line::heads_of(&own.iter().map(|&i| view.snapshots[i].clone()).collect::<Vec<_>>()).into_iter().map(|k| own[k]).collect(),
    };
    let mut out: Vec<SnapshotSummary> = view.snapshots.iter().enumerate().map(|(i, s)| SnapshotSummary::of(s, heads.contains(&i))).collect();
    // A version made by restoring another says so where 0.6 kept a note; so
    // does one a device brought along from another save line.
    for i in 0..out.len() {
        if !out[i].comment.is_empty() {
            continue;
        }
        let Some(origin) = view.snapshots[i].origin.as_ref() else { continue };
        if origin.how == "copy" {
            out[i].comment = match origin.line == library::MAIN_LINE {
                true => crate::tr!("来自和其他设备同步的存档", "From the saves synced with the other devices"),
                false => crate::tr!("来自另一个版本或设备的存档", "From another version's or device's saves"),
            };
            continue;
        }
        if origin.how != "restore" {
            continue;
        }
        if let Some(from) = view.get(&origin.snapshot) {
            out[i].comment = crate::tr!(
                "恢复自 {} 在 {} 的版本",
                "Restored from the version {} saved at {}",
                from.device_name,
                from.created_at.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M")
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::DeviceConfig;

    fn config(device: &str, independent: bool) -> AppConfig {
        AppConfig { device: DeviceConfig { id: device.to_string(), name: "PC".to_string() }, independent_saves: independent, ..AppConfig::default() }
    }

    fn game(key: &str, line: Option<&str>) -> GameEntry {
        GameEntry { key: key.to_string(), line: line.map(str::to_string), ..GameEntry::default() }
    }

    #[test]
    fn a_device_has_one_line_of_its_own_for_a_game() {
        let id = own_line_id("d-01", "stardew");
        assert_eq!(id, own_line_id("d-01", "stardew"));
        assert_ne!(id, own_line_id("d-02", "stardew"));
        assert_ne!(id, own_line_id("d-01", "celeste"));
        assert_ne!(id, library::MAIN_LINE);
        let tail = id.strip_prefix("solo-").unwrap();
        assert_eq!(tail.len(), 4);
        assert!(tail.chars().all(|c| c.is_ascii_digit() || c.is_ascii_lowercase()), "{id}");
    }

    #[test]
    fn the_line_a_game_follows_is_the_one_chosen_or_the_devices_default() {
        let synced = GameState { last_synced_id: Some("01A".to_string()), ..GameState::default() };
        let waiting = GameState { pending: vec!["01A".to_string()], ..GameState::default() };
        let new = GameState::default();

        // Nothing chosen, no default: shared.
        let cfg = config("d-01", false);
        assert_eq!(wanted_line(&cfg, &game("g", None), None), "main");
        assert_eq!(wanted_line(&cfg, &game("g", None), Some(&synced)), "main");
        // What was chosen, whatever the default.
        assert_eq!(wanted_line(&cfg, &game("g", Some("solo-abcd")), Some(&synced)), "solo-abcd");

        // The default is for games that have not synced here.
        let cfg = config("d-01", true);
        let own = own_line_id("d-01", "g");
        assert_eq!(wanted_line(&cfg, &game("g", None), None), own);
        assert_eq!(wanted_line(&cfg, &game("g", None), Some(&new)), own);
        assert_eq!(wanted_line(&cfg, &game("g", None), Some(&synced)), "main");
        assert_eq!(wanted_line(&cfg, &game("g", None), Some(&waiting)), "main");
        assert_eq!(wanted_line(&cfg, &game("g", Some("main")), None), "main");
        assert_eq!(wanted_line(&cfg, &game("g", Some("")), Some(&synced)), "main");
    }

    /// A device of its own, and a client of the cloud in `folder`.
    fn device(tmp: &Path) -> (paths::TestEnv, impl Fn(&str) -> Cloud) {
        let mut env = paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", tmp.join("home"));
        let folder = tmp.join("cloud");
        std::fs::create_dir_all(&folder).unwrap();
        (env, move |id| Cloud::new(Box::new(crate::cloud::local::LocalFolder::new(folder.clone())), id, id))
    }

    #[test]
    fn an_older_layout_is_looked_at_again_soon() {
        let tmp = tempfile::tempdir().unwrap();
        let (_env, open) = device(tmp.path());
        let client = open("d-here");
        assert_eq!(client.access().unwrap(), Access::Legacy);
        // Another device is the first to upload.
        upgrade::run(open("d-other").files(), "d-other", "OTHER", Utc::now(), &mut |_| {}).unwrap();
        // Not asked again within the same minute, but after it, and by
        // whoever opens the cloud anew.
        assert_eq!(client.access().unwrap(), Access::Legacy);
        *client.old_at.lock().unwrap() = Instant::now().checked_sub(LIBRARY_FRESH);
        assert_eq!(client.access().unwrap(), Access::ReadWrite);
        state::update(|s| s.cloud = CloudSeen { layout: 1, checked_at: Some(Utc::now()), ..Default::default() }).unwrap();
        assert_eq!(open("d-here").access().unwrap(), Access::ReadWrite);
    }

    #[test]
    fn delete_device_rejects_bad_ids_and_removes_only_device_record() {
        let dir = tempfile::tempdir().unwrap();
        let store = Box::new(crate::cloud::local::LocalFolder::new(dir.path().to_path_buf()));
        let client = Cloud::new(store, "d-here", "HERE");
        let dev = DeviceInfo {
            id: "d-old".into(),
            name: "OLD-PC".into(),
            os: "windows x86_64".into(),
            app_version: "1.0.0".into(),
            last_seen: chrono::Utc::now(),
            layout: 2,
            installs: vec![],
            kind: Some("desktop".into()),
            extra: Default::default(),
        };
        client.put_device(&dev).unwrap();
        client.files().write(&crate::presence::path("d-old"), b"{\"device\":\"d-old\"}").unwrap();
        assert_eq!(client.list_devices().unwrap().len(), 1);
        assert!(client.delete_device("../escape").is_err());
        assert!(client.delete_device("").is_err());
        client.delete_device("d-old").unwrap();
        assert!(client.list_devices().unwrap().is_empty());
        assert!(client.files().read(&crate::presence::path("d-old")).unwrap().is_none(), "its list of games goes too");
    }

    #[test]
    fn a_device_record_keeps_fields_this_version_does_not_know() {
        let dir = tempfile::tempdir().unwrap();
        let store = Box::new(crate::cloud::local::LocalFolder::new(dir.path().to_path_buf()));
        let client = Cloud::new(store, "d-here", "HERE");
        // A newer version wrote the record; renaming that device here rewrites it.
        let json = r#"{"id":"d-new","name":"NEW","os":"linux","appVersion":"1.1.0","lastSeen":"2026-11-30T00:00:00Z","layout":2,"autoSync":{"games":["a"]}}"#;
        let mut dev: DeviceInfo = serde_json::from_str(json).unwrap();
        dev.name = "RENAMED".into();
        client.put_device(&dev).unwrap();
        let back = client.list_devices().unwrap().remove(0);
        assert_eq!(back.name, "RENAMED");
        assert_eq!(back.extra.get("autoSync"), Some(&serde_json::json!({ "games": ["a"] })));
    }
}

/// Both lines hold the same files, as far as they say.
fn like_line(a: &v2::Line, b: &v2::Line) -> bool {
    a.format == b.format && (a.def.is_none() || b.def.is_none() || a.def == b.def)
}
