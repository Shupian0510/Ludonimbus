//! Game records: `library/<game id>.json`, one per card in the library
//! (docs/archive/plan-v2.md, section 3.3).
//!
//! A record is a small file that any device may rewrite, on clouds that
//! can't say "write only if nobody else did". So nothing here needs a write
//! to win: when two versions of a record meet, their lists are joined
//! ([`merge`]); when two records turn out to be one game, both files stay
//! and one points at the other ([`dedupe`]); and a save line keeps its
//! folder whichever record it ends up in, so nothing is ever moved or
//! deleted in storage.
//!
//! - **Load** ([`load`]): one listing of `library/`, then one read per
//!   record whose tag differs from the [`LibraryCache`]. Files that are not
//!   records are skipped and reported, never an error.
//! - **Live view** ([`live`], [`resolve`], [`resolve_line`]): a record with
//!   `mergedInto` is not a card; following it gives the record that
//!   replaced it.
//! - **Save** ([`save`]): read the record again, merge when another device
//!   wrote it in between, add one to `rev`, write. Creating a record is the
//!   same call.
//! - **Identity** ([`is_strong`], [`name_id`], [`find`]): a shared strong id
//!   (`steam:…`, `nx:…`, `rule:…`) is the same game; a shared name is only a
//!   suggestion.
//! - **New records** ([`new_record`]): the id is a readable slug of the name
//!   plus four random characters (`stardew-valley-7k3f`), so a device never
//!   has to ask the cloud whether an id is free.
//! - **Duplicates** ([`dedupe`]): two devices created the same game. The
//!   record made first stays and takes over the ids, folders, tags and lines
//!   of the other, which gets `mergedInto`.
//! - **Deleted** ([`deletions`], [`tags_of`]): whether the user deleted the
//!   game of a card, also where versions up to 1.1.1 made one card of a
//!   deleted one and one in use.
//! - **Joining** ([`line_to_join`], [`same_saves`]): a game the library has
//!   no record of under its own id continues the saves of the card it is a
//!   version of, when those are the very files it keeps itself.
//! - **Versions** ([`versions`]): the versions of a game its card knows, and
//!   the line each syncs on: its own, or one it shares with others, by
//!   what a user set ([`SyncChoice`]) or by bindings ([`Line::binds`]).
//!
//! | operation | requests |
//! |---|---|
//! | refresh, nothing changed | 1 list |
//! | refresh | 1 list + 1 read per record that changed |
//! | save or create a record | 1 read + 1 write |
//! | save, nothing to change | 1 read |

use super::store::Store;
use super::v2::{self, ByHand, Extra, GameRecord, Line, SyncChoice, SCOPE_SHARED};
use crate::shelf;
use anyhow::{anyhow, bail, Result};
use chrono::{DateTime, Duration, Utc};
use rand::Rng;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};

/// The folder of the game records.
pub const DIR: &str = "library";
/// The line every new record starts with.
pub const MAIN_LINE: &str = "main";
pub const NAME_PREFIX: &str = "name:";

// ----------------------------------------------------------------------- load

/// What a device remembers about the library between refreshes. Keep one
/// per cloud.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryCache {
    /// File name in `library/` to the record it held when its tag was this.
    #[serde(default)]
    pub records: BTreeMap<String, CachedRecord>,
    /// File name to tag of files named like a record that can't be
    /// understood. Remembered so that a damaged file doesn't cost a request
    /// on every refresh.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub unreadable: BTreeMap<String, String>,
    /// The build that found them unreadable: a newer one looks again.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub app_version: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CachedRecord {
    pub tag: String,
    pub record: GameRecord,
}

/// The library as it is in the cloud right now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Library {
    /// Every record, sorted by id. The ones merged into another are here
    /// too; [`live`] leaves them out.
    pub records: Vec<GameRecord>,
    /// Files in `library/` that are not a record this build understands.
    pub skipped: Vec<String>,
}

impl Library {
    /// The record `id` is there, but this build can't read it.
    pub fn is_unreadable(&self, id: &str) -> bool {
        self.skipped.iter().any(|file| record_id(file) == Some(id))
    }
}

/// The game id a file in `library/` is named after.
fn record_id(file: &str) -> Option<&str> {
    file.strip_suffix(".json").filter(|id| !id.is_empty())
}

/// Read every record, using and updating `cache`.
pub fn load(store: &dyn Store, cache: &mut LibraryCache) -> Result<Library> {
    if cache.app_version != crate::APP_VERSION {
        cache.unreadable.clear();
        cache.app_version = crate::APP_VERSION.to_string();
    }

    // What exists: the listing, nothing else.
    let mut listed: BTreeMap<String, String> = BTreeMap::new();
    let mut skipped = Vec::new();
    for e in store.list(DIR)? {
        if e.is_dir {
            continue;
        }
        if record_id(&e.name).is_some() {
            listed.insert(e.name, e.tag);
        } else {
            skipped.push(e.name);
        }
    }
    cache.records.retain(|file, _| listed.contains_key(file));
    cache.unreadable.retain(|file, _| listed.contains_key(file));

    for (file, tag) in &listed {
        // A backend that can't tell whether a file changed gives no tag:
        // such a file is read every time.
        let known = !tag.is_empty() && (cache.records.get(file).is_some_and(|c| c.tag == *tag) || cache.unreadable.get(file) == Some(tag));
        if known {
            continue;
        }
        let id = record_id(file).unwrap_or_default();
        let bytes = store.read(&v2::game_record_path(id))?;
        cache.records.remove(file);
        cache.unreadable.remove(file);
        // `None`: deleted since the listing was made.
        let Some(bytes) = bytes else { continue };
        match serde_json::from_slice::<GameRecord>(&bytes) {
            Ok(record) if record.id == id => {
                cache.records.insert(file.clone(), CachedRecord { tag: tag.clone(), record });
            }
            _ => {
                cache.unreadable.insert(file.clone(), tag.clone());
            }
        }
    }

    skipped.extend(cache.unreadable.keys().cloned());
    // A record whose places in the cloud aren't plain ones is left out like
    // one that can't be read: that game is unavailable, nothing else.
    let mut records: Vec<GameRecord> = Vec::with_capacity(cache.records.len());
    for (file, c) in &cache.records {
        match c.record.check() {
            Ok(()) => records.push(c.record.clone()),
            Err(_) => skipped.push(file.clone()),
        }
    }
    skipped.sort();
    records.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(Library { records, skipped })
}

/// One record, straight from the cloud. `None` when there is none; a file
/// that can't be understood is an error, so that [`save`] never replaces
/// what this build can't read.
pub fn read(store: &dyn Store, id: &str) -> Result<Option<GameRecord>> {
    let Some(bytes) = store.read(&v2::game_record_path(id))? else { return Ok(None) };
    match serde_json::from_slice::<GameRecord>(&bytes) {
        Ok(record) if record.id == id => record.check().map(|_| Some(record)),
        _ => Err(anyhow!(crate::tr!("云端的游戏记录 {id} 读不懂", "Can't understand the game record {id} in the cloud"))),
    }
}

// ------------------------------------------------------------------ live view

/// The records that are cards: all but those merged into another.
pub fn live(records: &[GameRecord]) -> impl Iterator<Item = &GameRecord> + '_ {
    records.iter().filter(|r| r.merged_into.is_none())
}

/// The record with this id, merged into another or not.
pub fn get<'a>(records: &'a [GameRecord], id: &str) -> Option<&'a GameRecord> {
    records.iter().find(|r| r.id == id)
}

/// The record that stands for game `id` now: itself, or the one at the end
/// of its `mergedInto` chain. `None` when the id is unknown or the chain
/// ends nowhere (a record that is gone, or a circle).
pub fn resolve<'a>(records: &'a [GameRecord], id: &str) -> Option<&'a GameRecord> {
    let mut at = get(records, id)?;
    // A chain is never longer than the library: one that is goes in a circle.
    for _ in 0..records.len() {
        match &at.merged_into {
            None => return Some(at),
            Some(next) => at = get(records, next)?,
        }
    }
    None
}

/// Where line `line` of game `game` is now: the live record and the line
/// that reads its folder. A line that moved to another record, or became
/// part of one of its lines, is found by its folder, which never changes.
pub fn resolve_line<'a>(records: &'a [GameRecord], game: &str, line: &str) -> Option<(&'a GameRecord, &'a Line)> {
    let from = get(records, game)?;
    let old = from.lines.iter().find(|l| l.id == line)?;
    let now = resolve(records, game)?;
    if now.id == from.id {
        return Some((now, old));
    }
    let found = now.lines.iter().find(|l| l.path == old.path).or_else(|| now.lines.iter().find(|l| reads(l, &old.path)))?;
    Some((now, found))
}

// ------------------------------------------------------------------- identity

/// A strong id names one game: a store's or a console's id for it, its
/// Ludusavi title, a rule. Everything of the form `<kind>:<value>` is one,
/// except `name:…`.
pub fn is_strong(id: &str) -> bool {
    match id.split_once(':') {
        Some((kind, value)) => !kind.is_empty() && !value.trim().is_empty() && !kind.eq_ignore_ascii_case("name"),
        None => false,
    }
}

fn is_name(id: &str) -> bool {
    id.len() > NAME_PREFIX.len() && id.get(..NAME_PREFIX.len()).is_some_and(|p| p.eq_ignore_ascii_case(NAME_PREFIX))
}

/// The weak id of a name: `name:` and its letters and digits in lower case.
/// Letters of every script are kept, punctuation and spaces of every script
/// are dropped ("《原神》" and "原神" are the same name). `None` when nothing
/// is left.
pub fn name_id(name: &str) -> Option<String> {
    let letters: String = name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    (!letters.is_empty()).then(|| format!("{NAME_PREFIX}{letters}"))
}

/// Ids are compared without regard to letter case: package names and the
/// hex digits of title ids get written both ways.
fn key(id: &str) -> String {
    id.chars().flat_map(char::to_lowercase).collect()
}

/// Which of two records of the same game stays: the one made first. A
/// record that doesn't say when it was made counts as the oldest (it is
/// from before records said so); the smaller id settles a tie.
fn seniority(a: &GameRecord, b: &GameRecord) -> Ordering {
    a.created_at.cmp(&b.created_at).then_with(|| a.id.cmp(&b.id))
}

/// When a new record of the game known by `ids` says it was made
/// ([`GameRecord::created_at`]): `now`, or just after the newest card of
/// that game in `records` when that one says it was made at `now` or later.
/// The record is made after every card the device sees, and the one made
/// first stays ([`seniority`]); but the clock of the device that made a
/// card may be ahead of this one's, or this one's set back since.
pub fn made_at(records: &[GameRecord], ids: &[String], now: DateTime<Utc>) -> DateTime<Utc> {
    let strong: HashSet<String> = ids.iter().filter(|id| is_strong(id)).map(|id| key(id)).collect();
    let newest = live(records).filter(|r| r.ids.iter().any(|id| is_strong(id) && strong.contains(&key(id)))).filter_map(|r| r.created_at).max();
    match newest {
        Some(t) if t >= now => t + Duration::milliseconds(1),
        _ => now,
    }
}

/// What the library knows about a game with certain ids.
#[derive(Debug, Clone, PartialEq)]
pub enum Match<'a> {
    /// A record shares a strong id: this is the game.
    Record(&'a GameRecord),
    /// Only the name is the same. For the user to choose from, never to be
    /// used without asking: different games do share names.
    Suggestions(Vec<&'a GameRecord>),
    None,
}

/// The record for a game known by `ids` (strong ids, and `name:` ids from
/// [`name_id`]). Only live records are returned: what a merged record knew
/// belongs to the record that replaced it. When several live records share
/// a strong id (duplicates nobody has merged yet), the answer is the one
/// [`dedupe`] will keep.
pub fn find<'a>(records: &'a [GameRecord], ids: &[String]) -> Match<'a> {
    let strong: HashSet<String> = ids.iter().filter(|id| is_strong(id)).map(|id| key(id)).collect();
    let names: HashSet<String> = ids.iter().filter(|id| is_name(id)).map(|id| key(id)).collect();
    let mut sure: Vec<&GameRecord> = Vec::new();
    let mut maybe: Vec<&GameRecord> = Vec::new();
    for r in records {
        let same_game = r.ids.iter().any(|id| is_strong(id) && strong.contains(&key(id)));
        // A record's own name counts even where its ids don't list it.
        let same_name = r.ids.iter().any(|id| is_name(id) && names.contains(&key(id))) || name_id(&r.name).is_some_and(|n| names.contains(&n));
        if !same_game && !same_name {
            continue;
        }
        let Some(card) = resolve(records, &r.id) else { continue };
        let list = if same_game { &mut sure } else { &mut maybe };
        if !list.iter().any(|x| x.id == card.id) {
            list.push(card);
        }
    }
    if let Some(card) = sure.into_iter().min_by(|a, b| seniority(a, b)) {
        return Match::Record(card);
    }
    if maybe.is_empty() {
        Match::None
    } else {
        Match::Suggestions(maybe)
    }
}

// -------------------------------------------------------------------- joining

/// Two lines hold the same files of the same version: one format, the same
/// answer to which files those are ([`Line::def`]), and installs of the same
/// kind ([`Line::kind`]; a line that doesn't say is taken for any). A line
/// that doesn't say which files it holds is the same as none. What
/// [`dedupe_with`] is given to decide which shared lines become one history,
/// on every device alike.
pub fn same_saves(a: &Line, b: &Line) -> bool {
    a.format == b.format && a.def.is_some() && a.def == b.def && super::upgrade::same_kind(a.kind.as_deref(), b.kind.as_deref())
}

/// The record whose shared line a game continues, when the library has no
/// record of it under its own id: only the same version of the game, on
/// another device (docs/archive/plan-positioning.md, section 3).
///
/// `ids` say which game it is: only a strong id finds a card ([`find`]); a
/// name never does. `format` and `def` say which files its saves are, and
/// `kind` what kind of install it is ([`super::upgrade::line_kind`]). Of
/// the records that are that card now (the card itself, then the ones
/// merged into it, oldest first), the answer is the first whose line `main`
/// is shared, holds those files and was begun by the same kind of install
/// (a line that doesn't say, made before 1.0, by any): the game follows
/// `main` of that record, wherever [`resolve_line`] finds it.
///
/// `None`: the game is not in the library, or none of its lines there is
/// this version's. Such a game gets a record of its own, which
/// [`dedupe_with`] then puts on the card as one more line. Another store's
/// version, the Switch and its emulators, two emulators: each its own line
/// on the same card, shared only when the user says so
/// ([`crate::join::accept`]).
pub fn line_to_join<'a>(records: &'a [GameRecord], ids: &[String], format: &str, def: &str, kind: &str) -> Option<&'a GameRecord> {
    let Match::Record(card) = find(records, ids) else { return None };
    let mut of_card: Vec<&GameRecord> = records.iter().filter(|r| resolve(records, &r.id).is_some_and(|now| now.id == card.id)).collect();
    of_card.sort_by(|a, b| (a.id != card.id).cmp(&(b.id != card.id)).then_with(|| seniority(a, b)));
    let mine = |l: &Line| {
        l.id == MAIN_LINE
            && l.scope == SCOPE_SHARED
            && l.format == format
            && l.def.as_deref() == Some(def)
            && super::upgrade::same_kind(l.kind.as_deref(), Some(kind))
    };
    of_card.into_iter().find(|r| r.lines.iter().any(mine))
}

/// The shared lines `main` of `card`, as they are on the card now, each
/// with the record whose line `main` it is: the card's own first, then those
/// of the records merged into it, oldest first. A game follows such a line
/// by belonging to that record.
fn main_lines_of<'a>(records: &'a [GameRecord], card: &'a GameRecord) -> Vec<(&'a GameRecord, &'a Line)> {
    let mut of_card: Vec<&GameRecord> = records.iter().filter(|r| resolve(records, &r.id).is_some_and(|now| now.id == card.id)).collect();
    of_card.sort_by(|a, b| (a.id != card.id).cmp(&(b.id != card.id)).then_with(|| seniority(a, b)));
    let mut out: Vec<(&GameRecord, &Line)> = Vec::new();
    for r in of_card {
        let Some((_, line)) = resolve_line(records, &r.id, MAIN_LINE) else { continue };
        // Lines that became one history are one line.
        if line.scope == SCOPE_SHARED && !out.iter().any(|(_, l)| l.path == line.path) {
            out.push((r, line));
        }
    }
    out
}

/// The bindings of a line for versions of the game that keep their saves
/// the way `def` says, installs of the kind `kind` ([`Line::kind`]; `None`:
/// any). Bindings confirmed before 1.0 don't say which kind: they are for
/// any.
pub fn binds_for<'a>(line: &'a Line, def: &str, kind: Option<&str>) -> Option<&'a [crate::bind::Bind]> {
    line.binds.iter().find(|b| b.def == def && super::upgrade::same_kind(b.kind.as_deref(), kind)).map(|b| b.map.as_slice()).filter(|m| !m.is_empty())
}

/// Whether one cross-platform rule says that versions with lines of format
/// `own` keep the same files as the line `line` of `record`, a line of
/// another format (docs/archive/plan-v2.md, section 6): the game is the rule's
/// (`rule`, from what the version is: its `fmt:` id), the card says so too
/// (`rule:<id>` among the ids of the line's record or of the card it is part
/// of now), and the rule has a folder for the platforms of both formats.
pub fn rule_pair(records: &[GameRecord], record: &GameRecord, line: &Line, rule: &crate::crosssaves::Rule, own: &str) -> bool {
    let both = [own, line.format.as_str()].iter().all(|f| super::upgrade::scope_of_format(f).is_some_and(|s| rule.folders.contains_key(s)));
    let id = key(&format!("rule:{}", rule.id));
    let says = |r: &GameRecord| r.ids.iter().any(|i| key(i) == id);
    line.format != own && both && (says(record) || resolve(records, &record.id).is_some_and(says))
}

// ------------------------------------------------------------------- versions

/// How the id of the line of a player of a Switch begins
/// ([`crate::nxlan::user_line`]).
const PLAYER_LINE: &str = "switch-";

/// Whether `line` is the line of a player of a Switch: that player's saves
/// go there from every Switch, and the Switch knows no other line.
pub fn is_player_line(line: &Line) -> bool {
    line.id.starts_with(PLAYER_LINE)
}

/// A save line on a card, and how a game follows it: by belonging to
/// `record` ([`crate::config::GameEntry::record`]) and asking for its line
/// `want` ([`crate::config::GameEntry::line`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot<'a> {
    pub record: &'a GameRecord,
    pub want: &'a str,
    pub line: &'a Line,
}

/// The lines of `card` versions of the game sync on: the shared ones and
/// those of the players of a Switch. Not the lines devices keep to
/// themselves.
fn spots<'a>(records: &'a [GameRecord], card: &'a GameRecord) -> Vec<Spot<'a>> {
    let shared = main_lines_of(records, card).into_iter().map(|(record, line)| Spot { record, want: MAIN_LINE, line });
    let players = card.lines.iter().filter(|l| is_player_line(l)).map(|line| Spot { record: card, want: &line.id, line });
    shared.chain(players).collect()
}

/// A version of a game, as its card tells them apart: the installs of one
/// kind that keep the same files ([`same_saves`]), on every device. They
/// sync with each other. Each player of a Switch is a version too.
#[derive(Debug, Clone, PartialEq)]
pub struct Version<'a> {
    pub def: &'a str,
    /// None on a line from before 1.0 that doesn't say.
    pub kind: Option<&'a str>,
    /// The line of its own: the one the first of these installs that synced
    /// began. None while the cloud has none.
    pub own: Option<Spot<'a>>,
    /// The line it syncs on ([`versions`]).
    pub home: Option<Spot<'a>>,
    /// What a user set for it last.
    pub choice: Option<&'a SyncChoice>,
}

impl Version<'_> {
    /// A player of a Switch: always on the line of its own.
    pub fn is_player(&self) -> bool {
        self.own.is_some_and(|s| is_player_line(s.line))
    }

    /// Whether installs of the kind `kind` that keep the files `def` are
    /// this version.
    pub fn is(&self, def: &str, kind: Option<&str>) -> bool {
        !self.is_player() && self.def == def && super::upgrade::same_kind(self.kind, kind)
    }
}

/// The versions of the game `card` stands for, as far as the cloud knows
/// them, and the line each syncs on:
///
/// - what a user set for it last ([`SyncChoice`]): the line it shares, or its
///   own;
/// - else another's line that has bindings for it ([`Line::binds`]): it
///   shares that one by default, or since before there were such choices;
/// - else the line of its own.
///
/// What a Switch kept before its players had lines of their own is left out
/// where they have: nothing is added to it any more.
pub fn versions<'a>(records: &'a [GameRecord], card: &'a GameRecord) -> Vec<Version<'a>> {
    let spots = spots(records, card);
    let players = spots.iter().any(|s| is_player_line(s.line));
    let mut out: Vec<Version<'a>> = Vec::new();
    for s in &spots {
        let Some(def) = s.line.def.as_deref() else { continue };
        if players && !is_player_line(s.line) && s.line.kind.as_deref() == Some("switch") {
            continue;
        }
        out.push(Version { def, kind: s.line.kind.as_deref(), own: Some(*s), home: None, choice: None });
    }
    // The ones without a line of their own.
    let bound = spots.iter().flat_map(|s| &s.line.binds).filter(|b| !b.map.is_empty()).map(|b| (b.def.as_str(), b.kind.as_deref()));
    for (def, kind) in bound.chain(card.sync.iter().map(|c| (c.def.as_str(), c.kind.as_deref()))) {
        if !out.iter().any(|v| v.is(def, kind)) {
            out.push(Version { def, kind, own: None, home: None, choice: None });
        }
    }
    for v in &mut out {
        if v.is_player() {
            v.home = v.own;
            continue;
        }
        v.choice = card.sync.iter().filter(|c| v.is(&c.def, c.kind.as_deref())).reduce(|a, b| if later(b, a) { b } else { a });
        let shared = match v.choice {
            Some(c) => c.line.as_deref().and_then(|path| spots.iter().find(|s| reads(s.line, path))),
            None => spots.iter().find(|s| v.own.is_none_or(|o| o.line.path != s.line.path) && binds_for(s.line, v.def, v.kind).is_some()),
        };
        v.home = shared.copied().or(v.own);
    }
    out
}

/// Whether the choice `a` was made after `b`. The rest only makes the answer
/// the same on every device.
fn later(a: &SyncChoice, b: &SyncChoice) -> bool {
    let text = |c: &SyncChoice| serde_json::to_string(c).unwrap_or_default();
    a.at.cmp(&b.at).then_with(|| a.by.cmp(&b.by)).then_with(|| text(a).cmp(&text(b))) == Ordering::Greater
}

/// Add choices to a card's: of two for one version the one made last stays.
fn add_choices(list: &mut Vec<SyncChoice>, more: &[SyncChoice]) {
    for c in more {
        match list.iter_mut().find(|x| x.def == c.def && x.kind == c.kind) {
            Some(mine) if later(c, mine) => *mine = c.clone(),
            Some(_) => {}
            None => list.push(c.clone()),
        }
    }
}

/// Add conversions made by hand to a card's: for each two platforms the one
/// made first.
pub fn add_converted(list: &mut Vec<ByHand>, more: &[ByHand]) {
    let order = |c: &ByHand| (c.at, serde_json::to_string(c).unwrap_or_default());
    for c in more {
        match list.iter_mut().find(|x| x.is_between(&c.from, &c.to)) {
            Some(mine) if order(c) < order(mine) => *mine = c.clone(),
            Some(_) => {}
            None => list.push(c.clone()),
        }
    }
}

/// Set on `card` which line versions sync on ([`SyncChoice`]). Bindings of
/// those versions on the card's other lines go: a Ludonimbus that doesn't
/// know these choices goes by the bindings alone.
pub fn choose(card: &mut GameRecord, choices: &[SyncChoice]) {
    add_choices(&mut card.sync, choices);
    for c in choices {
        for l in card.lines.iter_mut().filter(|l| !c.line.as_deref().is_some_and(|path| reads(l, path))) {
            l.binds.retain(|b| b.def != c.def || !super::upgrade::same_kind(b.kind.as_deref(), c.kind.as_deref()));
        }
    }
}

/// Add bindings to a line: for versions it has none for yet.
fn add_binds(line: &mut Line, more: &[v2::LineBind]) {
    for b in more {
        if !line.binds.iter().any(|x| x.def == b.def && x.kind == b.kind) {
            line.binds.push(b.clone());
        }
    }
}

// ---------------------------------------------------------------- new records

/// Crockford's base 32, as in snapshot ids: no i, l, o or u, so an id is
/// easy to read out and rarely spells anything.
const BASE32: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";
/// Ids are folder names on every backend, some of which limit the length of
/// a whole path.
const SLUG_MAX: usize = 40;

/// The ASCII letters an accented Latin letter is written with in an id, so
/// that "Pokémon" doesn't become `pok-mon`.
fn unaccent(c: char) -> &'static str {
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' => "a",
        'ç' | 'ć' | 'č' => "c",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ę' => "e",
        'ì' | 'í' | 'î' | 'ï' | 'ī' => "i",
        'ñ' | 'ń' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' => "o",
        'ù' | 'ú' | 'û' | 'ü' | 'ū' => "u",
        'ý' | 'ÿ' => "y",
        'ß' => "ss",
        'æ' => "ae",
        'œ' => "oe",
        _ => "",
    }
}

/// A name as lower-case ASCII words joined by `-`; empty when it has none.
fn slug(name: &str) -> String {
    let mut s = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            s.push(c);
        } else if !unaccent(c).is_empty() {
            s.push_str(unaccent(c));
        } else if matches!(c, '\'' | '’' | '\u{300}'..='\u{36f}') {
            // Apostrophes and combining accents are inside a word.
        } else if !s.is_empty() && !s.ends_with('-') {
            s.push('-');
        }
    }
    let mut s = s.trim_end_matches('-').to_string();
    if s.len() > SLUG_MAX {
        // At the end of a word, when that keeps most of the name.
        let cut = match s[..=SLUG_MAX].rfind('-') {
            Some(i) if i >= SLUG_MAX / 2 => i,
            _ => SLUG_MAX,
        };
        s.truncate(cut);
    }
    s
}

/// An id for a new game: the slug of its name (`game` when it has no ASCII
/// letters or digits) and four random characters. Lower-case letters,
/// digits and `-` only, so it is a valid file and folder name everywhere.
/// The random part is what lets two devices make ids without asking the
/// cloud: a million possibilities per name.
pub fn new_id(name: &str) -> String {
    let mut rng = rand::thread_rng();
    let tail: String = (0..4).map(|_| BASE32[rng.gen_range(0..BASE32.len())] as char).collect();
    match slug(name).as_str() {
        "" => format!("game-{tail}"),
        slug => format!("{slug}-{tail}"),
    }
}

/// A record for a game the library doesn't have yet. It is not in the cloud
/// until [`save`]d (`rev` 0; the first save makes it 1). `format` is the
/// format of its one shared line, `main`.
pub fn new_record(name: &str, ids: &[String], format: &str, device_id: &str, now: DateTime<Utc>) -> GameRecord {
    let id = new_id(name);
    let mut own = Vec::new();
    add_ids(&mut own, ids);
    GameRecord {
        name: name.trim().to_string(),
        ids: own,
        folders: vec![id.clone()],
        lines: vec![Line {
            id: MAIN_LINE.to_string(),
            format: format.to_string(),
            scope: SCOPE_SHARED.to_string(),
            path: v2::line_dir(&id, MAIN_LINE),
            ..Default::default()
        }],
        created_at: Some(now),
        updated_at: Some(now),
        updated_by: device_id.to_string(),
        id,
        ..Default::default()
    }
}

// ---------------------------------------------------------------------- merge

/// Append what `more` has and `list` lacks, in the order it comes.
fn add_new(list: &mut Vec<String>, more: &[String]) {
    for item in more {
        if !list.contains(item) {
            list.push(item.clone());
        }
    }
}

/// Append the ids `list` lacks, whatever their letter case.
pub fn add_ids(list: &mut Vec<String>, more: &[String]) {
    let mut have: HashSet<String> = list.iter().map(|id| key(id)).collect();
    for id in more {
        if have.insert(key(id)) {
            list.push(id.clone());
        }
    }
}

fn add_extra(extra: &mut Extra, more: &Extra) {
    for (k, v) in more {
        if !extra.contains_key(k) {
            extra.insert(k.clone(), v.clone());
        }
    }
}

/// `line` reads the snapshots in `dir`.
pub(crate) fn reads(line: &Line, dir: &str) -> bool {
    line.path == dir || line.also.iter().any(|p| p == dir)
}

/// Make `line` read these folders too.
fn add_places<'a>(line: &mut Line, dirs: impl IntoIterator<Item = &'a String>) {
    for dir in dirs {
        if !reads(line, dir) {
            line.also.push(dir.clone());
        }
    }
}

/// Which of two versions of a record is the newer: the higher `rev`, then
/// the one written later. The rest only makes the answer the same whichever
/// way round the two are given.
fn version_order(a: &GameRecord, b: &GameRecord) -> Ordering {
    a.rev
        .cmp(&b.rev)
        .then_with(|| a.updated_at.cmp(&b.updated_at))
        .then_with(|| a.updated_by.cmp(&b.updated_by))
        .then_with(|| serde_json::to_string(a).unwrap_or_default().cmp(&serde_json::to_string(b).unwrap_or_default()))
}

/// Two versions of the same record as one that has what either has.
///
/// - `ids`, `folders` and `tags`: the newer version's, then what only the
///   older has.
/// - `lines`: the same, by line id. A line both have reads every folder
///   either reads; its other fields are the newer version's.
/// - `sync`: of two choices for one version of the game the one made last.
/// - `converted`: for each two platforms the one made first.
/// - `name`, `notes`, `rule`, `mergedInto`: the newer version's. This is
///   where a change can be lost when two devices write at once.
/// - `createdAt`: the earliest.
/// - Fields this build doesn't know, on the record and on its lines: kept
///   from both, the newer version's where both have one.
///
/// The order of the arguments makes no difference, and merging a version
/// in a second time changes nothing.
pub fn merge(a: &GameRecord, b: &GameRecord) -> GameRecord {
    let (new, old) = if version_order(a, b) == Ordering::Less { (b, a) } else { (a, b) };
    let mut out = new.clone();
    add_ids(&mut out.ids, &old.ids);
    add_new(&mut out.folders, &old.folders);
    add_new(&mut out.tags, &old.tags);
    add_choices(&mut out.sync, &old.sync);
    add_converted(&mut out.converted, &old.converted);
    for line in &old.lines {
        match out.lines.iter_mut().find(|l| l.id == line.id) {
            Some(mine) => {
                // Also `path`, should the two differ: a folder with
                // snapshots in it must never drop out of sight.
                add_places(mine, std::iter::once(&line.path).chain(&line.also));
                add_binds(mine, &line.binds);
                add_extra(&mut mine.extra, &line.extra);
                // The later choice of online auto-sync, whichever record
                // is newer.
                if let Some(theirs) = &line.auto {
                    if mine.auto.as_ref().is_none_or(|m| m.at < theirs.at) {
                        mine.auto = Some(theirs.clone());
                    }
                }
            }
            None => out.lines.push(line.clone()),
        }
    }
    out.created_at = match (a.created_at, b.created_at) {
        (Some(x), Some(y)) => Some(x.min(y)),
        (x, y) => x.or(y),
    };
    add_extra(&mut out.extra, &old.extra);
    out
}

// ----------------------------------------------------------------------- save

/// `cloud` is the very version `mine` was made from: nobody wrote since.
/// A version says which one it is by `rev`, `updatedAt` and `updatedBy`; a
/// record that was never stamped can't be told from another like it.
fn same_version(cloud: &GameRecord, mine: &GameRecord) -> bool {
    cloud.updated_at.is_some() && cloud.rev == mine.rev && cloud.updated_at == mine.updated_at && cloud.updated_by == mine.updated_by
}

/// Write `record`: a new one, or one read earlier and changed since (leave
/// its `rev`, `updatedAt` and `updatedBy` as they were read). Returns what
/// is in the cloud afterwards.
///
/// There is no conditional write, so the record is read again first:
///
/// - Nothing there, or still the version `record` was made from: `record`
///   is written as it is. This is the only way to take something out of a
///   list (a tag, an id, a line).
/// - Another device wrote in between: the two are [`merge`]d. Nothing is
///   lost from the lists; of `name`, `notes`, `rule` and `mergedInto` the
///   cloud's stay, being the later revision (with equal revisions, the
///   caller's). So a rename made on a copy that was out of date can be lost
///   once, and so can a removal: the returned record tells. It also tells
///   when the game became part of another card meanwhile (`mergedInto` is
///   set and wasn't in `record`): what was added belongs on that card.
/// - The result is what the cloud already has: nothing is written, so
///   other devices don't read the record again for nothing.
///
/// Two devices writing within the same moment can still overwrite each
/// other; whichever saves next brings its own lists back.
pub fn save(store: &dyn Store, record: &GameRecord, device_id: &str, now: DateTime<Utc>) -> Result<GameRecord> {
    if record.id.is_empty() || record.id.contains(['/', '\\']) {
        bail!(crate::tr!("游戏记录的 id 不能用：{:?}", "A game record can't have the id {:?}", record.id));
    }
    let cloud = read(store, &record.id)?;
    let mut next = record.clone();
    let mut rev = record.rev;
    if let Some(cloud) = &cloud {
        rev = rev.max(cloud.rev);
        if !same_version(cloud, record) {
            // Being written now, it is the later of two with the same `rev`.
            next.updated_at = Some(now);
            next.updated_by = device_id.to_string();
            next = merge(cloud, &next);
        }
        next.rev = cloud.rev;
        next.updated_at = cloud.updated_at;
        next.updated_by = cloud.updated_by.clone();
        if next == *cloud {
            return Ok(next);
        }
    }
    next.rev = rev + 1;
    next.updated_at = Some(now);
    next.updated_by = device_id.to_string();
    store.write(&v2::game_record_path(&next.id), &serde_json::to_vec(&next)?)?;
    Ok(next)
}

// -------------------------------------------------------------------- deleted

/// The records that became part of `card`: merged into it, or about to be
/// (the card has their folder already, and the merge broke off before they
/// said so).
fn parts<'a>(records: &'a [GameRecord], card: &GameRecord) -> Vec<&'a GameRecord> {
    let joined = |r: &GameRecord| match &r.merged_into {
        Some(id) => *id == card.id,
        None => card.folders.contains(&r.id),
    };
    records.iter().filter(|r| r.id != card.id && joined(r)).collect()
}

/// Every record that was merged into `card`, also by way of another.
pub(crate) fn merged_in<'a>(records: &'a [GameRecord], card: &GameRecord) -> Vec<&'a GameRecord> {
    records.iter().filter(|r| r.merged_into.is_some() && resolve(records, &r.id).is_some_and(|c| c.id == card.id)).collect()
}

/// When the user deleted the game of `card` (「最近删除」,
/// [`shelf::DELETED`]): the card itself, and every record that became part
/// of it since, each with its day. Empty when the game is in use, whatever
/// the card's tags say.
///
/// A deleted card and one in use that turn out to be one game are in use.
/// Versions up to 1.1.1 don't know that: the card that stays keeps its own
/// tag that says it is deleted, and gets the other's. The record that became
/// part of it keeps the tags it had, and that tells:
///
/// - a tag that is a part's too came from there. A card with none of its own
///   was in use;
/// - a card that was in use and became part of a deleted one was not deleted
///   with it, unless the user deleted the game again after that. This version
///   marks the parts as well then ([`crate::cloudtrash::delete`]); for older
///   ones it goes by the times.
///
/// What can't be told counts as in use (two cards deleted in the same moment,
/// joined by 1.1.1): then the user deletes the game once more. The other way
/// round the saves of a game in use would go for good.
pub fn deletions<'a>(records: &'a [GameRecord], card: &'a GameRecord) -> Vec<(&'a GameRecord, DateTime<Utc>)> {
    let mut out = Vec::new();
    match all_deleted(records, card, &mut out) {
        true => out,
        false => Vec::new(),
    }
}

fn all_deleted<'a>(records: &'a [GameRecord], card: &'a GameRecord, out: &mut Vec<(&'a GameRecord, DateTime<Utc>)>) -> bool {
    // Records merged in a circle.
    if out.iter().any(|(r, _)| r.id == card.id) {
        return true;
    }
    let parts = parts(records, card);
    let theirs: Vec<DateTime<Utc>> = parts.iter().flat_map(|part| shelf::deletions(&part.tags)).collect();
    let Some(at) = shelf::deletions(&card.tags).filter(|at| !theirs.contains(at)).max() else { return false };
    out.push((card, at));
    // Merged after the card was deleted. Clocks may differ: a card that wasn't
    // written since the merge wasn't deleted since either.
    let since = |merge: DateTime<Utc>| merge > at || card.updated_at.is_none_or(|last| last <= merge);
    parts.into_iter().filter(|part| part.merged_into.is_none() || part.updated_at.is_none_or(since)).all(|part| all_deleted(records, part, out))
}

/// The tags of `card` as they count: not that it is deleted while the game is
/// in use ([`deletions`]).
pub fn tags_of(records: &[GameRecord], card: &GameRecord) -> Vec<String> {
    let mut tags = card.tags.clone();
    if shelf::deleted_at(&tags).is_some() && deletions(records, card).is_empty() {
        shelf::undelete(&mut tags);
    }
    tags
}

// ----------------------------------------------------------------- duplicates

/// A game that has more than one record, and what to write so that it has
/// one card. Write `survivor` first: a record pointing at a survivor that
/// hasn't taken over its lines yet would hide them.
#[derive(Debug, Clone, PartialEq)]
pub struct Duplicate {
    /// The record made first, with what the others had.
    pub survivor: GameRecord,
    /// The others, unchanged but for `mergedInto`.
    pub losers: Vec<GameRecord>,
}

fn root(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

/// An id for a line that moves to a record where its own is taken. Made
/// from where the line comes from, not at random: every device that merges
/// the same records must arrive at the same id.
fn free_line_id(lines: &[Line], line: &str, from: &str) -> String {
    let mut id = format!("{line}-{from}");
    let mut n = 1;
    while lines.iter().any(|l| l.id == id) {
        n += 1;
        id = format!("{line}-{from}-{n}");
    }
    id
}

/// Give `survivor` what `other`, a record of the same game, has. `join`
/// says whether two shared lines of one format may become one history.
fn take_over(survivor: &mut GameRecord, other: &GameRecord, join: &dyn Fn(&Line, &Line) -> bool) {
    add_ids(&mut survivor.ids, &other.ids);
    add_new(&mut survivor.folders, &other.folders);
    add_new(&mut survivor.tags, &other.tags);
    add_choices(&mut survivor.sync, &other.sync);
    add_converted(&mut survivor.converted, &other.converted);
    if survivor.rule.is_none() {
        survivor.rule = other.rule.clone();
    }
    if survivor.notes.is_empty() {
        survivor.notes = other.notes.clone();
    }
    let shared = |l: &Line| l.scope == SCOPE_SHARED;
    for line in &other.lines {
        let lines = &mut survivor.lines;
        // Its folder is read here already: this merge was begun before and
        // the other record never got its `mergedInto`.
        if let Some(i) = lines.iter().position(|l| reads(l, &line.path)) {
            add_places(&mut lines[i], &line.also);
            continue;
        }
        // Two shared lines of one format are one history, when the caller
        // agrees. Where both have progress, reading the line shows a fork
        // like any other.
        if shared(line) {
            if let Some(i) = lines.iter().position(|l| shared(l) && l.format == line.format && join(l, line)) {
                add_places(&mut lines[i], std::iter::once(&line.path).chain(&line.also));
                add_binds(&mut lines[i], &line.binds);
                continue;
            }
        }
        // Anything else stays a line of its own, in the folder it has.
        let mut moved = line.clone();
        if lines.iter().any(|l| l.id == moved.id) {
            moved.id = free_line_id(lines, &line.id, &other.id);
        }
        lines.push(moved);
    }
}

/// Find the games that have several live records and say how to make them
/// one. Records are the same game when they share a strong id, also through
/// a third (A and B share one, B and C another: one game). Records that
/// only share a name never are.
///
/// In each group the record made first stays ([`Duplicate::survivor`]):
///
/// - the others' `ids`, `folders` and `tags` are added after its own, and
///   their `rule` and `notes` are used where it has none. It is deleted only
///   when every one of them was ([`deletions`]);
/// - a shared line of a format it already has a shared line for becomes
///   part of that line, which now also reads the other's folders (`also`);
/// - every other line moves over as it is, under a new id when its own is
///   taken, and keeps its folder.
///
/// Only records change: no file is moved or deleted. Doing it again on the
/// result, or after only the survivor got written, changes nothing more.
pub fn dedupe(records: &[GameRecord]) -> Vec<Duplicate> {
    dedupe_with(records, &|_, _| true)
}

/// [`dedupe`], with the caller deciding which lines become one history.
///
/// `join(kept, other)` is asked for two shared lines of the same format,
/// `kept` already on the surviving record: `true` makes `other`'s folders
/// part of `kept`, `false` moves `other` over as a line of its own.
///
/// A format names a set of paths, but two versions of a game for PCs don't
/// always save in the same place (a store's own folder, an Xbox container).
/// One history for both would put one version's files where the other never
/// looks, and take the other's away. So whoever joins lines has to know the
/// saves are the same ones; "never" is always safe, and leaves one card with
/// two lines. The answer must not depend on the device that asks: every
/// device that merges the same records has to arrive at the same result.
pub fn dedupe_with(records: &[GameRecord], join: &dyn Fn(&Line, &Line) -> bool) -> Vec<Duplicate> {
    let cards: Vec<&GameRecord> = live(records).collect();
    let mut parent: Vec<usize> = (0..cards.len()).collect();
    let mut first: HashMap<String, usize> = HashMap::new();
    for (i, r) in cards.iter().enumerate() {
        for id in r.ids.iter().filter(|id| is_strong(id)) {
            match first.get(&key(id)) {
                Some(&j) => {
                    let (a, b) = (root(&mut parent, i), root(&mut parent, j));
                    parent[a] = b;
                }
                None => {
                    first.insert(key(id), i);
                }
            }
        }
    }
    let mut groups: BTreeMap<usize, Vec<&GameRecord>> = BTreeMap::new();
    for (i, r) in cards.iter().enumerate() {
        groups.entry(root(&mut parent, i)).or_default().push(r);
    }
    let mut out: Vec<Duplicate> = groups
        .into_values()
        .filter(|group| group.len() > 1)
        .map(|mut group| {
            group.sort_by(|a, b| seniority(a, b));
            let mut survivor = group[0].clone();
            let mut losers = Vec::new();
            for other in &group[1..] {
                take_over(&mut survivor, other, join);
                losers.push(GameRecord { merged_into: Some(survivor.id.clone()), ..(**other).clone() });
            }
            let days: Vec<_> = group.iter().map(|r| deletions(records, r)).collect();
            if days.iter().any(Vec::is_empty) {
                shelf::undelete(&mut survivor.tags);
            } else if group[1..].iter().any(|r| shelf::deletions(&r.tags).any(|at| at == days[0][0].1)) {
                // Deleted in the same moment as another: with a day of its
                // own it is known to have been deleted too.
                let last = days.iter().flatten().map(|(_, at)| *at).max().unwrap_or_default();
                survivor.tags.push(shelf::deleted_tag(last + Duration::milliseconds(1)));
            }
            Duplicate { survivor, losers }
        })
        .collect();
    out.sort_by(|a, b| a.survivor.id.cmp(&b.survivor.id));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud::v2::SCOPE_INDEPENDENT;
    use chrono::TimeZone;
    use serde_json::json;

    fn at(minutes: i64) -> DateTime<Utc> {
        Utc.timestamp_opt(1_780_000_000 + minutes * 60, 0).unwrap()
    }

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_later_choice_of_online_auto_sync_survives_a_merge() {
        let at = |m: i64| Utc.timestamp_opt(1_700_000_000 + m * 60, 0).unwrap();
        let choice = |on: bool, by: &str, m: i64| Some(crate::cloud::v2::LineAuto { on, by: by.into(), at: at(m) });
        let mut newer = GameRecord { id: "g".into(), rev: 2, lines: vec![line("main", "pc", "shared", "games/g/saves/main")], ..Default::default() };
        let mut older = GameRecord { rev: 1, ..newer.clone() };
        newer.lines[0].auto = choice(false, "Desk", 1);
        older.lines[0].auto = choice(true, "Deck", 5);
        assert_eq!(merge(&newer, &older).lines[0].auto, choice(true, "Deck", 5), "chosen later, on the older record");
        older.lines[0].auto = None;
        assert_eq!(merge(&newer, &older).lines[0].auto, choice(false, "Desk", 1));
        newer.lines[0].auto = None;
        older.lines[0].auto = choice(true, "Deck", 5);
        assert_eq!(merge(&newer, &older).lines[0].auto, choice(true, "Deck", 5), "a choice the newer record doesn't have yet");
    }

    fn line(id: &str, format: &str, scope: &str, path: &str) -> Line {
        Line { id: id.into(), format: format.into(), scope: scope.into(), path: path.into(), ..Default::default() }
    }

    fn choice(def: &str, kind: &str, line: Option<&str>, minute: i64) -> SyncChoice {
        SyncChoice {
            def: def.into(),
            kind: Some(kind.into()),
            line: line.map(str::to_string),
            from: None,
            left: None,
            by: "Desk".into(),
            at: at(minute),
            extra: Extra::new(),
        }
    }

    /// The versions of the only card, each as `kind: own line > home line`.
    fn shown(records: &[GameRecord]) -> Vec<String> {
        let card = live(records).next().unwrap();
        let path = |s: &Option<Spot>| s.map_or("-".to_string(), |s| s.line.path.clone());
        versions(records, card).iter().map(|v| format!("{}: {} > {}", v.kind.unwrap_or("?"), path(&v.own), path(&v.home))).collect()
    }

    #[test]
    fn a_version_syncs_on_the_line_set_for_it_else_where_it_is_bound_else_on_its_own() {
        let bind = || vec![crate::bind::Bind::files("nxsave-a", "nxsave-a")];
        let with = |l: Line, def: &str, kind: &str| Line { def: Some(def.into()), kind: Some(kind.into()), ..l };
        // Eden's line, Ryujinx's, and two players of a Switch; what the
        // Switch kept before its players had lines of their own.
        let ids = strings(&["nx:01"]);
        let lines = vec![
            with(line("main", "nx", SCOPE_SHARED, "games/old/saves/main"), "nx:01", "switch"),
            with(line("main-eden", "nx", SCOPE_SHARED, "games/eden/saves/main"), "nx:01", "emu:eden"),
            with(line("main-ryu", "nx", SCOPE_SHARED, "games/ryu/saves/main"), "nx:01", "emu:ryujinx"),
            with(line("switch-aaaaaa", "nx", SCOPE_INDEPENDENT, "games/old/saves/switch-aaaaaa"), "nx:01", "switch"),
            with(line("switch-bbbbbb", "nx", SCOPE_INDEPENDENT, "games/old/saves/switch-bbbbbb"), "nx:01", "switch"),
            with(line("solo-1234", "nx", SCOPE_INDEPENDENT, "games/old/saves/solo-1234"), "nx:01", "emu:eden"),
        ];
        let card = GameRecord { id: "old".into(), ids: ids.clone(), lines, ..Default::default() };
        let from = |id: &str, kind: &str| GameRecord {
            id: id.into(),
            merged_into: Some("old".into()),
            lines: vec![with(line("main", "nx", SCOPE_SHARED, &format!("games/{id}/saves/main")), "nx:01", kind)],
            ..Default::default()
        };
        let mut records = vec![from("eden", "emu:eden"), card, from("ryu", "emu:ryujinx")];
        let players =
            ["switch: games/old/saves/switch-aaaaaa > games/old/saves/switch-aaaaaa", "switch: games/old/saves/switch-bbbbbb > games/old/saves/switch-bbbbbb"];
        let expect = |records: &[GameRecord], rest: &[&str]| {
            let mut all: Vec<String> = rest.iter().map(|s| s.to_string()).collect();
            let at = all.iter().position(|s| s.contains(": - ")).unwrap_or(all.len());
            players.iter().rev().for_each(|p| all.insert(at, p.to_string()));
            assert_eq!(shown(records), all);
        };
        expect(&records, &["emu:eden: games/eden/saves/main > games/eden/saves/main", "emu:ryujinx: games/ryu/saves/main > games/ryu/saves/main"]);

        // A version without a line of its own that shares a player's.
        records[1].lines[3].binds = vec![v2::LineBind { def: "pc1".into(), kind: Some("recomp:x".into()), map: bind(), extra: Extra::new() }];
        // Set by hand: Eden goes on the player's line, and Ryujinx on its
        // own although Eden's line has bindings for it.
        records[1].lines[1].binds = vec![v2::LineBind { def: "nx:01".into(), kind: Some("emu:ryujinx".into()), map: bind(), extra: Extra::new() }];
        records[1].sync = vec![choice("nx:01", "emu:eden", Some("games/old/saves/switch-bbbbbb"), 1), choice("nx:01", "emu:ryujinx", None, 1)];
        expect(
            &records,
            &[
                "emu:eden: games/eden/saves/main > games/old/saves/switch-bbbbbb",
                "emu:ryujinx: games/ryu/saves/main > games/ryu/saves/main",
                "recomp:x: - > games/old/saves/switch-aaaaaa",
            ],
        );
        // Nothing set for Ryujinx: the bindings say where it is. A line that
        // is gone counts for nothing.
        records[1].sync = vec![choice("nx:01", "emu:eden", Some("games/gone/saves/main"), 1)];
        expect(
            &records,
            &[
                "emu:eden: games/eden/saves/main > games/eden/saves/main",
                "emu:ryujinx: games/ryu/saves/main > games/eden/saves/main",
                "recomp:x: - > games/old/saves/switch-aaaaaa",
            ],
        );
    }

    #[test]
    fn the_later_choice_of_what_syncs_survives_a_merge() {
        let path = "games/g/saves/main";
        let base = GameRecord { id: "g".into(), lines: vec![line("main", "pc", "shared", path)], ..Default::default() };
        let newer = GameRecord { rev: 2, sync: vec![choice("a", "steam", None, 1), choice("b", "epic", Some(path), 3)], ..base.clone() };
        let older = GameRecord { rev: 1, sync: vec![choice("a", "steam", Some(path), 5), choice("a", "gog", None, 1)], ..base.clone() };
        let both = vec![choice("a", "steam", Some(path), 5), choice("b", "epic", Some(path), 3), choice("a", "gog", None, 1)];
        assert_eq!(merge(&newer, &older).sync, both);
        assert_eq!(merge(&older, &newer).sync, both, "whichever way round");
        assert_eq!(merge(&merge(&newer, &older), &older).sync, both);

        // On the card that takes another over, too.
        let old = GameRecord { ids: strings(&["steam:1"]), created_at: Some(at(0)), ..newer };
        let gone = GameRecord { id: "h".into(), ids: strings(&["steam:1"]), created_at: Some(at(1)), ..older };
        assert_eq!(dedupe(&[old, gone])[0].survivor.sync, both);
    }

    #[test]
    fn a_conversion_made_by_hand_stays_on_the_card_whoever_wrote_it() {
        let path = "games/g/saves/main";
        let made =
            |from: &str, to: &str, by: &str, minute: i64| ByHand { from: from.into(), to: to.into(), by: by.into(), at: at(minute), extra: Extra::new() };
        let base = GameRecord { id: "g".into(), lines: vec![line("main", "pc", "shared", path)], ..Default::default() };
        let newer = GameRecord { rev: 2, converted: vec![made("pc", "switch", "Desk", 5)], ..base.clone() };
        let older = GameRecord { rev: 1, converted: vec![made("switch", "pc", "Deck", 1), made("pc", "n64", "Deck", 2)], ..base.clone() };
        // Either way round is one conversion: the first one made stays.
        let both = vec![made("switch", "pc", "Deck", 1), made("pc", "n64", "Deck", 2)];
        assert_eq!(merge(&newer, &older).converted, both);
        assert_eq!(merge(&older, &newer).converted, both, "whichever way round");
        assert_eq!(merge(&merge(&newer, &older), &newer).converted, both);
        assert_eq!(merge(&base, &newer).converted, newer.converted, "a card that doesn't know it yet");
        assert!(both[0].is_between("pc", "switch") && both[0].is_between("switch", "pc") && !both[0].is_between("pc", "n64"));

        // On the card that takes another over, too.
        let old = GameRecord { ids: strings(&["steam:1"]), created_at: Some(at(0)), ..newer };
        let gone = GameRecord { id: "h".into(), ids: strings(&["steam:1"]), created_at: Some(at(1)), ..older };
        assert_eq!(dedupe(&[old, gone])[0].survivor.converted, both);
    }

    #[test]
    fn a_choice_takes_the_versions_bindings_off_the_other_lines() {
        let bound = |id: &str, kind: &str| {
            let b = |def: &str, kind: &str| v2::LineBind {
                def: def.into(),
                kind: Some(kind.into()),
                map: vec![crate::bind::Bind::files("a", "b")],
                extra: Extra::new(),
            };
            Line { binds: vec![b("d", kind), b("other", kind)], ..line(id, "pc", "shared", &format!("games/{id}/saves/main")) }
        };
        let kept = |card: &GameRecord| card.lines.iter().map(|l| l.binds.len()).collect::<Vec<_>>();
        let mut card = GameRecord { id: "g".into(), lines: vec![bound("g", "epic"), bound("h", "epic")], ..Default::default() };
        choose(&mut card, &[choice("d", "epic", Some("games/h/saves/main"), 1)]);
        assert_eq!(kept(&card), [1, 2]);
        choose(&mut card, &[choice("d", "epic", None, 2)]);
        assert_eq!((kept(&card), card.sync.len()), (vec![1, 1], 1));
    }

    /// A saved record with one shared `pc` line, made at minute `created`.
    fn record(id: &str, ids: &[&str], created: Option<i64>) -> GameRecord {
        GameRecord {
            id: id.into(),
            name: id.into(),
            ids: strings(ids),
            folders: vec![id.into()],
            lines: vec![line(MAIN_LINE, "pc", SCOPE_SHARED, &v2::line_dir(id, MAIN_LINE))],
            created_at: created.map(at),
            rev: 1,
            updated_at: created.map(at),
            updated_by: "d-a".into(),
            ..Default::default()
        }
    }

    /// `record` as written by `device` at `minute`, as revision `rev`.
    fn version(record: &GameRecord, rev: u64, minute: i64, device: &str) -> GameRecord {
        GameRecord { rev, updated_at: Some(at(minute)), updated_by: device.into(), ..record.clone() }
    }

    fn merged_into(record: &GameRecord, id: &str) -> GameRecord {
        GameRecord { merged_into: Some(id.into()), ..record.clone() }
    }

    // ----------------------------------------------------------- identity

    #[test]
    fn everything_but_a_name_is_a_strong_id() {
        for id in [
            "steam:413150",
            "nx:0100E65002BB8000",
            "xbox:ConcernedApe.StardewValleyPC",
            "gog:1453375253",
            "epic:d5241c76f178492ea1540fce45616757",
            "ludusavi:stardew valley",
            "ra:1234",
            "wiiu:00050000101C9400",
            "ps4:CUSA00572",
            "rule:stardew-valley",
        ] {
            assert!(is_strong(id), "{id}");
        }
        for id in ["name:stardewvalley", "name:pc:hades", "Name:hades", "", "steam:", "steam: ", ":413150", "stardew"] {
            assert!(!is_strong(id), "{id:?}");
        }
    }

    #[test]
    fn a_name_id_keeps_the_letters_and_digits_of_any_script() {
        assert_eq!(name_id("Stardew Valley").unwrap(), "name:stardewvalley");
        assert_eq!(name_id("NieR:Automata™"), name_id("nier automata"));
        assert_eq!(name_id("Persona 5 Royal").unwrap(), "name:persona5royal");
        assert_eq!(name_id("塞尔达传说：旷野之息").unwrap(), "name:塞尔达传说旷野之息");
        assert_eq!(name_id("《原神》"), name_id("原神"));
        assert_eq!(name_id("ゼルダの伝説　ブレス オブ ザ ワイルド").unwrap(), "name:ゼルダの伝説ブレスオブザワイルド");
        assert_eq!(name_id("Ведьмак 3: Дикая Охота").unwrap(), "name:ведьмак3дикаяохота");
        assert_ne!(name_id("原神"), name_id("崩坏"));
        assert_eq!(name_id("?!… —"), None);
        assert!(!is_strong(&name_id("原神").unwrap()));
    }

    #[test]
    fn a_strong_id_finds_the_game_and_a_name_only_suggests() {
        let stardew =
            GameRecord { name: "Stardew Valley".into(), ..record("stardew-valley-7k3f", &["steam:413150", "xbox:ConcernedApe.StardewValleyPC"], Some(0)) };
        let hades = GameRecord { name: "Hades".into(), ..record("hades-2b9d", &["steam:1145360", "name:hades"], Some(1)) };
        let other_hades = GameRecord { name: "HADES!".into(), ..record("hades-8m1x", &["gog:1"], Some(2)) };
        let genshin = GameRecord { name: "原神".into(), ..record("game-4t6v", &["rule:genshin"], Some(3)) };
        let records = vec![stardew.clone(), hades.clone(), other_hades.clone(), genshin.clone()];

        // Strong: whatever the letter case, and whatever else is asked for.
        assert_eq!(find(&records, &strings(&["nx:1", "XBOX:concernedape.stardewvalleypc"])), Match::Record(&stardew));
        assert_eq!(find(&records, &strings(&["steam:1145360", "name:stardewvalley"])), Match::Record(&hades));

        // Weak: every record of that name, by the ids it lists or by its
        // name itself.
        assert_eq!(find(&records, &strings(&["epic:9", "name:hades"])), Match::Suggestions(vec![&hades, &other_hades]));
        assert_eq!(find(&records, &[name_id("《原神》").unwrap()]), Match::Suggestions(vec![&genshin]));

        // Nothing.
        assert_eq!(find(&records, &strings(&["steam:1", "name:celeste"])), Match::None);
        assert_eq!(find(&records, &[]), Match::None);
        // The kind is part of the id.
        assert_eq!(find(&records, &strings(&["gog:413150"])), Match::None);
    }

    #[test]
    fn what_a_merged_record_knew_finds_the_record_that_replaced_it() {
        let old = record("stardew-valley-7k3f", &["steam:413150"], Some(0));
        let gone = merged_into(&record("stardew-x2m9", &["nx:0100E65002BB8000"], Some(5)), &old.id);
        let records = vec![old.clone(), gone];
        assert_eq!(find(&records, &strings(&["nx:0100e65002bb8000"])), Match::Record(&old));
        assert_eq!(find(&records, &strings(&["name:stardewx2m9"])), Match::Suggestions(vec![&old]));

        // Two cards share ids with the game and nobody merged them yet: the
        // one that will stay.
        let a = record("zelda-9z9z", &["wiiu:00050000101C9400"], Some(7));
        let b = record("zelda-1a1a", &["nx:01007EF00011E000"], Some(3));
        let records = vec![a, b.clone()];
        assert_eq!(find(&records, &strings(&["wiiu:00050000101C9400", "nx:01007EF00011E000"])), Match::Record(&b));
    }

    // ------------------------------------------------------------ joining

    #[test]
    fn a_game_continues_the_line_that_holds_its_files() {
        let with_def = |r: GameRecord, def: &str| {
            let mut r = r;
            r.lines[0].def = Some(def.into());
            r
        };
        let steam = with_def(record("hades-2b9d", &["ludusavi:hades", "name:hades"], Some(0)), "aaaa");
        let other = with_def(record("celeste", &["ludusavi:celeste"], Some(1)), "aaaa");
        let records = vec![steam.clone(), other];
        let ids = strings(&["LUDUSAVI:Hades", "name:hadesgoty"]);

        // The same game, the same files: its line.
        assert_eq!(line_to_join(&records, &ids, "pc", "aaaa", "steam"), Some(&steam));
        // Other files (another store's folder), or another format: no.
        assert_eq!(line_to_join(&records, &ids, "pc", "bbbb", "steam"), None);
        assert_eq!(line_to_join(&records, &ids, "nx", "aaaa", "steam"), None);
        // A name is never enough, and neither is nothing at all.
        assert_eq!(line_to_join(&records, &strings(&["name:hades"]), "pc", "aaaa", "steam"), None);
        assert_eq!(line_to_join(&records, &[], "pc", "aaaa", "steam"), None);
        // A line that doesn't say which files it holds is not assumed to
        // hold these.
        let silent = vec![record("hades-2b9d", &["ludusavi:hades"], Some(0))];
        assert_eq!(line_to_join(&silent, &ids, "pc", "aaaa", "steam"), None);
        // A line a device keeps to itself is not the one to share.
        let mut solo = steam.clone();
        solo.lines[0].scope = SCOPE_INDEPENDENT.into();
        assert_eq!(line_to_join(&[solo], &ids, "pc", "aaaa", "steam"), None);

        // A card made of two records: each kept its own line. The game
        // continues the one with its files, found through the record that
        // line came with.
        let xbox = with_def(record("hades-xbox", &["ludusavi:hades", "xbox:supergiantgames.hades"], Some(5)), "bbbb");
        let merged = dedupe_with(&[steam.clone(), xbox.clone()], &same_saves).remove(0);
        assert_eq!(merged.survivor.lines.len(), 2);
        let records = vec![merged.survivor.clone(), merged.losers[0].clone()];
        assert_eq!(line_to_join(&records, &ids, "pc", "aaaa", "steam").map(|r| r.id.as_str()), Some("hades-2b9d"));
        let joined = line_to_join(&records, &ids, "pc", "bbbb", "steam").unwrap();
        assert_eq!(joined.id, "hades-xbox");
        let (card, line) = resolve_line(&records, &joined.id, MAIN_LINE).unwrap();
        assert_eq!((card.id.as_str(), line.id.as_str()), ("hades-2b9d", "main-hades-xbox"));
        assert_eq!(line_to_join(&records, &ids, "pc", "cccc", "steam"), None);
    }

    #[test]
    fn only_the_same_kind_of_install_continues_a_line_by_itself() {
        let kinded = |id: &str, ids: &[&str], def: &str, kind: Option<&str>| {
            let mut r = record(id, ids, Some(0));
            r.lines[0].format = "nx".into();
            r.lines[0].def = Some(def.into());
            r.lines[0].kind = kind.map(str::to_string);
            r
        };
        let ids = strings(&["nx:0100770008DD8000"]);
        let ryujinx = kinded("mhgu", &["nx:0100770008DD8000"], "nx:0100770008DD8000", Some("emu:ryujinx"));
        let records = vec![ryujinx.clone()];
        // Ryujinx on another device: the same version.
        assert_eq!(line_to_join(&records, &ids, "nx", "nx:0100770008DD8000", "emu:ryujinx"), Some(&ryujinx));
        // Eden, or the Switch itself, keep the same files and are other versions.
        assert_eq!(line_to_join(&records, &ids, "nx", "nx:0100770008DD8000", "emu:eden"), None);
        assert_eq!(line_to_join(&records, &ids, "nx", "nx:0100770008DD8000", "switch"), None);
        // A line made before lines said so: the files alone decide, as before.
        let old = kinded("mhgu", &["nx:0100770008DD8000"], "nx:0100770008DD8000", None);
        assert_eq!(line_to_join(std::slice::from_ref(&old), &ids, "nx", "nx:0100770008DD8000", "emu:eden"), Some(&old));

        // Records two devices made: one card, one line per version.
        let eden = kinded("mhgu-eden", &["nx:0100770008DD8000"], "nx:0100770008DD8000", Some("emu:eden"));
        assert!(!same_saves(&ryujinx.lines[0], &eden.lines[0]));
        assert!(same_saves(&ryujinx.lines[0], &old.lines[0]));
        let merged = dedupe_with(&[ryujinx.clone(), eden.clone()], &same_saves).remove(0);
        assert_eq!(merged.survivor.lines.len(), 2);
        let records = vec![merged.survivor.clone(), merged.losers[0].clone()];
        // A third device with Eden continues Eden's line, found through its record.
        assert_eq!(line_to_join(&records, &ids, "nx", "nx:0100770008DD8000", "emu:eden").map(|r| r.id.as_str()), Some("mhgu-eden"));
        assert_eq!(line_to_join(&records, &ids, "nx", "nx:0100770008DD8000", "emu:ryujinx").map(|r| r.id.as_str()), Some("mhgu"));
    }

    #[test]
    fn lines_with_the_same_files_become_one_history() {
        let mut a = record("stardew", &["ludusavi:stardew valley"], Some(0));
        let mut b = record("stardew-valley", &["ludusavi:stardew valley"], Some(1));
        let mut c = record("stardew-xbox", &["ludusavi:stardew valley"], Some(2));
        a.lines[0].def = Some("aaaa".into());
        b.lines[0].def = Some("aaaa".into());
        c.lines[0].def = Some("bbbb".into());
        assert!(same_saves(&a.lines[0], &b.lines[0]));
        assert!(!same_saves(&a.lines[0], &c.lines[0]));
        // Nothing known is not "the same".
        let unknown = record("x", &[], Some(0));
        assert!(!same_saves(&unknown.lines[0], &unknown.lines[0]));
        let mut nx = a.lines[0].clone();
        nx.format = "nx".into();
        assert!(!same_saves(&a.lines[0], &nx));

        let out = dedupe_with(&[a.clone(), b, c], &same_saves).remove(0);
        assert_eq!(out.survivor.id, "stardew");
        assert_eq!(out.survivor.lines.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(), ["main", "main-stardew-xbox"]);
        assert_eq!(out.survivor.lines[0].also, strings(&["games/stardew-valley/saves/main"]));
        assert_eq!(out.survivor.lines[0].def.as_deref(), Some("aaaa"));
        assert_eq!(out.survivor.lines[1].def.as_deref(), Some("bbbb"));
    }

    // -------------------------------------------------------- new records

    #[test]
    fn slugs_are_ascii_words() {
        assert_eq!(slug("Stardew Valley"), "stardew-valley");
        assert_eq!(slug("  The Witcher® 3: Wild Hunt — GOTY  "), "the-witcher-3-wild-hunt-goty");
        assert_eq!(slug("Baldur's Gate 3"), "baldurs-gate-3");
        assert_eq!(slug("Pokémon Legends: Arceus"), "pokemon-legends-arceus");
        assert_eq!(slug("Poke\u{301}mon"), "pokemon");
        assert_eq!(slug("塞尔达传说 Breath of the Wild"), "breath-of-the-wild");
        assert_eq!(slug("東方Project紅魔郷EoSD"), "project-eosd");
        assert_eq!(slug("原神"), "");
        assert_eq!(slug("?!"), "");

        // Long names end at the end of a word, or at the limit.
        assert_eq!(slug("The Legend of Heroes: Trails of Cold Steel IV -The End of Saga-"), "the-legend-of-heroes-trails-of-cold");
        assert_eq!(slug(&"a".repeat(60)), "a".repeat(SLUG_MAX));
        assert_eq!(slug(&format!("a {}", "b".repeat(60))), format!("a-{}", "b".repeat(SLUG_MAX - 2)));
    }

    /// `<slug>-<four base-32 characters>`.
    fn tail_of<'a>(id: &'a str, slug: &str) -> Option<&'a str> {
        id.strip_prefix(slug)?.strip_prefix('-').filter(|tail| tail.len() == 4 && tail.bytes().all(|b| BASE32.contains(&b)))
    }

    #[test]
    fn new_ids_are_file_names_and_differ() {
        assert!(tail_of(&new_id("Stardew Valley"), "stardew-valley").is_some());
        assert!(tail_of(&new_id("原神"), "game").is_some());
        assert!(tail_of(&new_id(""), "game").is_some());
        // Names Windows keeps for itself are no problem with the tail on.
        assert!(tail_of(&new_id("CON"), "con").is_some());

        let long = "long name ".repeat(30);
        for name in ["Stardew Valley", "塞尔达传说：旷野之息", "A/B\\C:D*E?F\"G<H>I|J.", long.as_str()] {
            let id = new_id(name);
            assert!(id.len() <= SLUG_MAX + 5, "{id}");
            assert!(id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'), "{id}");
            assert!(!id.starts_with('-') && !id.ends_with('-') && !id.contains("--"), "{id}");
        }

        // A million possibilities: a hundred ids for one name may collide
        // once in a while, never mostly.
        let ids: HashSet<String> = (0..100).map(|_| new_id("Stardew Valley")).collect();
        assert!(ids.len() > 90, "{} different ids out of 100", ids.len());
    }

    #[test]
    fn a_new_record_has_one_folder_and_one_shared_line() {
        let ids = strings(&["steam:413150", "rule:stardew-valley", "STEAM:413150"]);
        let r = new_record(" Stardew Valley ", &ids, "rule:stardew-valley", "d-a", at(0));
        assert!(tail_of(&r.id, "stardew-valley").is_some());
        assert_eq!(r.name, "Stardew Valley");
        assert_eq!(r.ids, strings(&["steam:413150", "rule:stardew-valley"]));
        assert_eq!(r.folders, vec![r.id.clone()]);
        assert_eq!(r.lines, vec![line("main", "rule:stardew-valley", "shared", &format!("games/{}/saves/main", r.id))]);
        assert_eq!((r.rev, r.created_at, r.merged_into.clone()), (0, Some(at(0)), None));
        assert_eq!(r.updated_by, "d-a");
    }

    // -------------------------------------------------------------- merge

    #[test]
    fn merging_two_versions_keeps_what_either_has() {
        let base = record("stardew-7k3f", &["steam:413150"], Some(0));

        let mut a = version(&base, 2, 10, "d-a");
        a.name = "Stardew Valley".into();
        a.rule = Some("stardew-valley".into());
        a.ids.push("nx:0100E65002BB8000".into());
        a.tags.push("finished".into());
        a.lines.push(line("solo-9d2k", "pc", SCOPE_INDEPENDENT, "games/stardew-7k3f/saves/solo-9d2k"));

        let mut b = version(&base, 3, 5, "d-b");
        b.name = "Stardew".into();
        b.notes = "co-op farm".into();
        b.ids.extend(strings(&["xbox:ConcernedApe.StardewValleyPC", "nx:0100e65002bb8000"]));
        b.folders.push("stardew".into());
        b.tags.push("co-op".into());
        b.lines[0].also.push("games/stardew/snapshots".into());

        let m = merge(&a, &b);
        assert_eq!(m, merge(&b, &a), "the order of the arguments makes no difference");

        // Lists: the newer version's, then what only the older has. An id
        // written in another letter case is the same id.
        assert_eq!(m.ids, strings(&["steam:413150", "xbox:ConcernedApe.StardewValleyPC", "nx:0100e65002bb8000"]));
        assert_eq!(m.folders, strings(&["stardew-7k3f", "stardew"]));
        assert_eq!(m.tags, strings(&["co-op", "finished"]));
        assert_eq!(m.lines.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(), ["main", "solo-9d2k"]);
        assert_eq!(m.lines[0].also, strings(&["games/stardew/snapshots"]));
        assert_eq!(m.lines[1], a.lines[1]);

        // Single values: the higher `rev`, even where it was written
        // earlier by the clock and even where it has none.
        assert_eq!((m.name.as_str(), m.notes.as_str(), m.rule.clone()), ("Stardew", "co-op farm", None));
        assert_eq!((m.rev, m.updated_at, m.updated_by.as_str()), (3, Some(at(5)), "d-b"));
        assert_eq!(m.created_at, Some(at(0)));

        // Merging a version in again changes nothing.
        assert_eq!(merge(&m, &a), m);
        assert_eq!(merge(&b, &m), m);
        assert_eq!(merge(&m, &m), m);
        assert_eq!(merge(&a, &a), a);
    }

    #[test]
    fn fields_this_build_does_not_know_are_kept_from_both_versions() {
        let base = record("stardew-7k3f", &["steam:413150"], Some(0));
        let mut a = version(&base, 4, 1, "d-a");
        a.extra.insert("collection".into(), json!({ "shelf": 2 }));
        a.extra.insert("rating".into(), json!(3));
        a.lines[0].extra.insert("owner".into(), json!("family"));
        a.lines[0].extra.insert("color".into(), json!("green"));
        let mut b = version(&base, 5, 2, "d-b");
        b.extra.insert("hidden".into(), json!(true));
        b.extra.insert("rating".into(), json!(5));
        b.lines[0].extra.insert("color".into(), json!("red"));
        b.lines[0].extra.insert("icon".into(), json!("deck"));

        let m = merge(&a, &b);
        assert_eq!(m, merge(&b, &a));
        assert_eq!(serde_json::Value::Object(m.extra.clone()), json!({ "collection": { "shelf": 2 }, "hidden": true, "rating": 5 }));
        assert_eq!(serde_json::Value::Object(m.lines[0].extra.clone()), json!({ "owner": "family", "color": "red", "icon": "deck" }));
        // And they are written back where they were found.
        let out = serde_json::to_value(&m).unwrap();
        assert_eq!(out["collection"]["shelf"], 2);
        assert_eq!(out["lines"][0]["owner"], "family");
        assert_eq!(merge(&m, &a), m);
    }

    #[test]
    fn equal_revisions_go_by_the_time_and_then_by_a_fixed_rule() {
        let base = record("hades-2b9d", &["steam:1145360"], Some(0));
        let early = GameRecord { name: "Hades (early)".into(), ..version(&base, 2, 10, "d-b") };
        let late = GameRecord { name: "Hades (late)".into(), ..version(&base, 2, 20, "d-a") };
        assert_eq!(merge(&early, &late).name, "Hades (late)");
        assert_eq!(merge(&late, &early).name, "Hades (late)");

        // Same revision, same moment: the answer is the same both ways.
        let x = GameRecord { name: "X".into(), ..version(&base, 2, 10, "d-a") };
        let y = GameRecord { name: "Y".into(), ..version(&base, 2, 10, "d-a") };
        assert_eq!(merge(&x, &y), merge(&y, &x));
    }

    #[test]
    fn the_earliest_creation_time_is_kept() {
        let base = record("hades-2b9d", &[], Some(9));
        let newer = GameRecord { created_at: Some(at(4)), ..version(&base, 3, 30, "d-a") };
        assert_eq!(merge(&base, &newer).created_at, Some(at(4)));
        let newer = GameRecord { created_at: None, ..version(&base, 3, 30, "d-a") };
        assert_eq!(merge(&newer, &base).created_at, Some(at(9)));
    }

    #[test]
    fn a_line_both_versions_have_reads_every_folder_either_reads() {
        let base = record("hades-2b9d", &[], Some(0));
        let mut a = version(&base, 2, 1, "d-a");
        a.lines[0].also = strings(&["games/hades/snapshots"]);
        let mut b = version(&base, 3, 2, "d-b");
        b.lines[0].path = "games/hades-2b9d/saves/main-2".into();
        b.lines[0].name = Some("Main".into());
        b.lines[0].also = strings(&["games/other/saves/main"]);

        let m = merge(&a, &b);
        assert_eq!(m.lines.len(), 1);
        assert_eq!(m.lines[0].path, "games/hades-2b9d/saves/main-2");
        assert_eq!(m.lines[0].name.as_deref(), Some("Main"));
        assert_eq!(m.lines[0].also, strings(&["games/other/saves/main", "games/hades-2b9d/saves/main", "games/hades/snapshots"]));
        assert_eq!(merge(&m, &a), m);
    }

    // ---------------------------------------------------------- live view

    #[test]
    fn merged_records_are_followed_and_a_circle_does_not_hang() {
        let a = record("a", &[], Some(0));
        let b = merged_into(&record("b", &[], Some(1)), "a");
        let c = merged_into(&record("c", &[], Some(2)), "b");
        // Broken by hand or by a bug: a circle, a record pointing at itself,
        // one pointing at a record that is gone.
        let x = merged_into(&record("x", &[], Some(3)), "y");
        let y = merged_into(&record("y", &[], Some(4)), "x");
        let own = merged_into(&record("own", &[], Some(5)), "own");
        let lost = merged_into(&record("lost", &[], Some(6)), "deleted");
        let records = vec![a.clone(), b, c, x, y, own, lost];

        assert_eq!(live(&records).map(|r| r.id.as_str()).collect::<Vec<_>>(), ["a"]);
        for id in ["a", "b", "c"] {
            assert_eq!(resolve(&records, id), Some(&a), "{id}");
        }
        for id in ["x", "y", "own", "lost", "never-existed"] {
            assert_eq!(resolve(&records, id), None, "{id}");
        }
        assert_eq!(find(&records, &strings(&["name:x"])), Match::None);
        assert!(dedupe(&records).is_empty());
    }

    // --------------------------------------------------------- duplicates

    #[test]
    fn two_records_of_one_game_become_one() {
        // Made offline on two devices: the Steam version here, the Switch
        // version there. The rule both recognised is what they share.
        let mut old = record("stardew-valley-7k3f", &["steam:413150", "rule:stardew-valley"], Some(0));
        let mut new = record("stardew-valley-x2m9", &["nx:0100E65002BB8000", "RULE:Stardew-Valley"], Some(5));
        for r in [&mut old, &mut new] {
            r.lines[0].format = "rule:stardew-valley".into();
        }
        old.lines[0].extra.insert("owner".into(), json!("family"));
        new.rule = Some("stardew-valley".into());
        new.notes = "co-op farm".into();
        new.tags = strings(&["finished"]);
        let hades = record("hades-2b9d", &["steam:1145360"], Some(1));

        let out = dedupe(&[new.clone(), hades.clone(), old.clone()]);
        assert_eq!(out.len(), 1);
        let Duplicate { survivor, losers } = &out[0];

        // The one made first stays and has what the other had.
        let mut expected = old.clone();
        expected.ids = strings(&["steam:413150", "rule:stardew-valley", "nx:0100E65002BB8000"]);
        expected.folders = strings(&["stardew-valley-7k3f", "stardew-valley-x2m9"]);
        expected.tags = strings(&["finished"]);
        expected.rule = Some("stardew-valley".into());
        expected.notes = "co-op farm".into();
        // Two shared lines of one format: one line that reads both folders.
        expected.lines[0].also = strings(&["games/stardew-valley-x2m9/saves/main"]);
        assert_eq!(*survivor, expected);
        assert_eq!(survivor.lines.len(), 1);

        // The other is as it was, and points at it.
        assert_eq!(*losers, vec![merged_into(&new, &old.id)]);

        // Once written there is nothing left to do.
        let after = vec![survivor.clone(), losers[0].clone(), hades];
        assert!(dedupe(&after).is_empty());
        assert_eq!(resolve(&after, &new.id), Some(survivor));
        let (card, main) = resolve_line(&after, &new.id, MAIN_LINE).unwrap();
        assert_eq!((card, main), (survivor, &survivor.lines[0]));
        assert_eq!(resolve_line(&after, &new.id, "no-such-line"), None);
    }

    #[test]
    fn records_joined_through_a_third_are_one_game() {
        // The Steam version and the Switch version share nothing; the third
        // record knows both ids.
        let steam = record("stardew-steam", &["steam:413150"], Some(3));
        let mut nx = record("stardew-nx", &["nx:0100E65002BB8000"], Some(1));
        nx.lines[0].also = strings(&["games/stardew-nx/snapshots"]);
        let both = record("stardew-both", &["nx:0100e65002bb8000", "steam:413150", "name:stardewvalley"], Some(2));
        let lookalike = record("stardew-fan-game", &["name:stardewvalley"], Some(0));

        let out = dedupe(&[steam.clone(), both.clone(), lookalike, nx.clone()]);
        assert_eq!(out.len(), 1);
        let Duplicate { survivor, losers } = &out[0];
        assert_eq!(survivor.id, "stardew-nx");
        // The others in the order they were made.
        assert_eq!(*losers, vec![merged_into(&both, "stardew-nx"), merged_into(&steam, "stardew-nx")]);
        assert_eq!(survivor.ids, strings(&["nx:0100E65002BB8000", "steam:413150", "name:stardewvalley"]));
        assert_eq!(survivor.folders, strings(&["stardew-nx", "stardew-both", "stardew-steam"]));
        assert_eq!(survivor.lines.len(), 1);
        assert_eq!(survivor.lines[0].also, strings(&["games/stardew-nx/snapshots", "games/stardew-both/saves/main", "games/stardew-steam/saves/main"]));
    }

    #[test]
    fn records_that_only_share_a_name_are_never_merged() {
        let a = record("hades-2b9d", &["steam:1145360", "name:hades"], Some(0));
        let b = record("hades-8m1x", &["gog:1", "name:hades"], Some(1));
        // Not ids at all.
        let c = record("c", &["", "hades"], Some(2));
        let d = record("d", &["", "hades"], Some(3));
        assert!(dedupe(&[a, b, c, d]).is_empty());
    }

    #[test]
    fn lines_that_cannot_be_one_move_over_as_they_are() {
        // Breath of the Wild on Switch and on Wii U: one card, saves that
        // don't read each other.
        let mut nx = record("zelda-botw-1a1a", &["nx:01007EF00011E000", "rule:zelda-botw"], Some(0));
        nx.lines = vec![
            line("main", "nx", SCOPE_SHARED, "games/zelda-botw-1a1a/saves/main"),
            line("solo-9d2k", "nx", SCOPE_INDEPENDENT, "games/zelda-botw-1a1a/saves/solo-9d2k"),
        ];
        let mut wiiu = record("zelda-botw-9z9z", &["wiiu:00050000101C9400", "rule:zelda-botw"], Some(1));
        let mut kid = line("solo-9d2k", "nx", SCOPE_INDEPENDENT, "games/zelda-botw-9z9z/saves/solo-9d2k");
        kid.name = Some("Kid's PC".into());
        kid.extra.insert("icon".into(), json!("deck"));
        wiiu.lines = vec![
            line("main", "wiiu", SCOPE_SHARED, "games/zelda-botw-9z9z/saves/main"),
            kid.clone(),
            line("emu", "nx", SCOPE_INDEPENDENT, "games/zelda-botw-9z9z/saves/emu"),
            // A scope from a later version is not known to be shared.
            line("later", "nx", "group:family", "games/zelda-botw-9z9z/saves/later"),
        ];

        let out = dedupe(&[nx.clone(), wiiu.clone()]);
        let survivor = &out[0].survivor;
        assert_eq!(survivor.id, nx.id);
        assert_eq!(survivor.lines[..2], nx.lines[..]);
        // A taken id gets the name of where the line is from; the folder
        // and everything else stay.
        assert_eq!(
            survivor.lines[2..],
            [
                Line { id: "main-zelda-botw-9z9z".into(), ..wiiu.lines[0].clone() },
                Line { id: "solo-9d2k-zelda-botw-9z9z".into(), ..kid },
                wiiu.lines[2].clone(),
                wiiu.lines[3].clone(),
            ]
        );

        // The line is found again from what a device remembers of it.
        let after = vec![survivor.clone(), out[0].losers[0].clone()];
        let (card, line) = resolve_line(&after, &wiiu.id, "main").unwrap();
        assert_eq!((card.id.as_str(), line.id.as_str()), (nx.id.as_str(), "main-zelda-botw-9z9z"));
        assert_eq!(line.path, "games/zelda-botw-9z9z/saves/main");
        let (_, line) = resolve_line(&after, &nx.id, "main").unwrap();
        assert_eq!(line.path, "games/zelda-botw-1a1a/saves/main");
        assert!(dedupe(&after).is_empty());
    }

    #[test]
    fn the_record_made_first_stays() {
        let ids = ["steam:1145360"];
        // By the time it was made, not by its id.
        let out = dedupe(&[record("hades-a", &ids, Some(9)), record("hades-b", &ids, Some(3))]);
        assert_eq!(out[0].survivor.id, "hades-b");
        // A record that doesn't say (from before the migration) is older
        // than any that does.
        let out = dedupe(&[record("hades-a", &ids, Some(0)), record("hades-b", &ids, None)]);
        assert_eq!(out[0].survivor.id, "hades-b");
        // Made at the same moment: the smaller id, on every device.
        let out = dedupe(&[record("hades-b", &ids, Some(3)), record("hades-a", &ids, Some(3))]);
        assert_eq!(out[0].survivor.id, "hades-a");
        assert_eq!(out[0].losers[0].merged_into.as_deref(), Some("hades-a"));

        // Each game on its own, in the order of the survivors.
        let out = dedupe(&[
            record("z-2", &["steam:2"], Some(1)),
            record("a-1", &["steam:1"], Some(1)),
            record("z-1", &["steam:2"], Some(0)),
            record("a-2", &["steam:1"], Some(0)),
        ]);
        let pairs: Vec<(&str, &str)> = out.iter().map(|d| (d.survivor.id.as_str(), d.losers[0].id.as_str())).collect();
        assert_eq!(pairs, [("a-2", "a-1"), ("z-1", "z-2")]);
    }

    #[test]
    fn a_record_made_now_is_younger_than_the_cards_it_sees() {
        let hades = ["steam:1145360", "name:hades"];
        let records =
            [record("hades", &hades, Some(10)), merged_into(&record("hades-old", &hades, Some(30)), "hades"), record("celeste", &["steam:504230"], Some(50))];
        // A clock that is right, or ahead: the time it says.
        assert_eq!(made_at(&records, &strings(&hades), at(20)), at(20));
        // Behind the card's (another device's clock, or this one's set back
        // since): just after the card, so that the card stays.
        let made = made_at(&records, &strings(&hades), at(5));
        assert_eq!(made, at(10) + Duration::milliseconds(1));
        let mine = GameRecord { created_at: Some(made), ..record("hades-gog", &hades, None) };
        assert_eq!(dedupe(&[records[0].clone(), mine])[0].survivor.id, "hades");
        // Only cards of the same game, by a strong id: not a merged record,
        // another game, or a game with the same name.
        assert_eq!(made_at(&records, &strings(&["steam:1145360"]), at(20)), at(20));
        assert_eq!(made_at(&records, &strings(&["name:hades"]), at(1)), at(1));
        assert_eq!(made_at(&records, &strings(&["steam:999"]), at(1)), at(1));
    }

    #[test]
    fn a_merge_that_was_cut_off_is_finished_without_doubling_anything() {
        let old = record("stardew-7k3f", &["steam:413150"], Some(0));
        let mut new = record("stardew-x2m9", &["steam:413150"], Some(5));
        new.lines.push(line("solo-9d2k", "pc", SCOPE_INDEPENDENT, "games/stardew-x2m9/saves/solo-9d2k"));
        new.lines.push(line("main-2", "nx", SCOPE_SHARED, "games/stardew-x2m9/saves/main-2"));
        let first = dedupe(&[old.clone(), new.clone()]).remove(0);
        assert_eq!(first.survivor.lines.len(), 3);

        // The survivor got written, the other record did not.
        let again = dedupe(&[first.survivor.clone(), new.clone()]).remove(0);
        assert_eq!(again, first);

        // Meanwhile the other record's device has pointed its line at one
        // more folder: that is picked up.
        new.lines[0].also = strings(&["games/stardew/snapshots"]);
        let again = dedupe(&[first.survivor.clone(), new]).remove(0);
        assert_eq!(again.survivor.lines[0].also, strings(&["games/stardew-x2m9/saves/main", "games/stardew/snapshots"]));
        assert_eq!(again.survivor.lines[1..], first.survivor.lines[1..]);
    }

    // ----------------------------------------------------------- deleted

    /// `record`, deleted by the user at `minute`.
    fn deleted(record: &GameRecord, minute: i64) -> GameRecord {
        let mut out = version(record, record.rev + 1, minute, "d-user");
        shelf::undelete(&mut out.tags);
        out.tags.push(shelf::deleted_tag(at(minute)));
        out
    }

    /// The library after a device made one card of each game at `minute`.
    fn joined(records: &[GameRecord], minute: i64) -> Vec<GameRecord> {
        let mut out = records.to_vec();
        for d in dedupe(records) {
            for r in std::iter::once(d.survivor).chain(d.losers) {
                let old = out.iter_mut().find(|o| o.id == r.id).unwrap();
                *old = version(&r, r.rev + 1, minute, "d-joins");
            }
        }
        out
    }

    /// The same done by Ludonimbus 1.1.1: the card that stays has every tag
    /// that one of them had.
    fn joined_by_1_1_1(records: &[GameRecord], minute: i64) -> Vec<GameRecord> {
        let mut out = joined(records, minute);
        for d in dedupe(records) {
            let mut tags = get(records, &d.survivor.id).unwrap().tags.clone();
            d.losers.iter().for_each(|r| add_new(&mut tags, &r.tags));
            out.iter_mut().find(|o| o.id == d.survivor.id).unwrap().tags = tags;
        }
        out
    }

    /// When the game of the card `id` was deleted, as every device sees it.
    fn day(records: &[GameRecord], id: &str) -> Option<DateTime<Utc>> {
        let card = resolve(records, id).unwrap();
        let day = deletions(records, card).into_iter().map(|(_, at)| at).max();
        assert_eq!(shelf::deleted_at(&tags_of(records, card)), day);
        day
    }

    /// Two cards that are one game: one made first, one later. A line of the
    /// second becomes part of the first one's, another moves over as it is.
    fn pair() -> (GameRecord, GameRecord) {
        let mut b = record("hades-8m1x", &["steam:1145360", "gog:1"], Some(1));
        b.lines.push(line("solo-9d2k", "pc", SCOPE_INDEPENDENT, "games/hades-8m1x/saves/solo-9d2k"));
        (record("hades-2b9d", &["steam:1145360"], Some(0)), b)
    }

    #[test]
    fn of_two_cards_one_in_use_is_enough() {
        let (a, b) = pair();
        for (a, b, expected) in [
            (a.clone(), b.clone(), None),
            (a.clone(), deleted(&b, 10), None),
            (deleted(&a, 10), b.clone(), None),
            (deleted(&a, 10), deleted(&b, 20), Some(at(20))),
            (deleted(&a, 20), deleted(&b, 10), Some(at(20))),
        ] {
            for join in [joined, joined_by_1_1_1] {
                let after = join(&[a.clone(), b.clone()], 30);
                assert_eq!(resolve(&after, "hades-8m1x").unwrap().id, "hades-2b9d");
                assert_eq!(day(&after, "hades-8m1x"), expected);
                // What each was deleted on stays on the one that is gone.
                assert_eq!(after[1].tags, b.tags);

                // The device stopped after the first of its two writes: the
                // same, also once another has done the rest.
                let cut = [after[0].clone(), b.clone()];
                assert_eq!(day(&cut, "hades-2b9d"), expected);
                let rest = joined(&cut, 35);
                assert_eq!(day(&rest, "hades-8m1x"), expected);

                // Deleted now, the game is deleted, whatever became part of
                // it before; put back, it is in use.
                let again = [deleted(&after[0], 40), after[1].clone()];
                assert_eq!(day(&again, "hades-8m1x"), Some(at(40)));
                let mut back = after.clone();
                shelf::undelete(&mut back[0].tags);
                assert_eq!(day(&back, "hades-8m1x"), None);
            }
            // A card in use has nothing on it that says otherwise.
            let card = &joined(&[a, b], 30)[0];
            assert_eq!(shelf::deleted_at(&card.tags).is_some(), expected.is_some());
        }
    }

    #[test]
    fn cards_deleted_in_the_same_moment_stay_deleted() {
        let (a, b) = pair();
        let both = [deleted(&a, 10), deleted(&b, 10)];
        let later = at(10) + Duration::milliseconds(1);
        let after = joined(&both, 30);
        assert_eq!(day(&after, "hades-8m1x"), Some(later));
        assert_eq!(day(&joined(&[after[0].clone(), both[1].clone()], 35), "hades-8m1x"), Some(later));
        // Joined by 1.1.1, nothing tells them from a deleted card and one in
        // use.
        assert_eq!(day(&joined_by_1_1_1(&both, 30), "hades-8m1x"), None);
        // One card deleted on two devices at once has both days.
        let mut twice = deleted(&a, 20);
        twice.tags.push(shelf::deleted_tag(at(10)));
        assert_eq!(day(&[twice, b], "hades-2b9d"), Some(at(20)));
    }

    #[test]
    fn of_three_cards_joined_at_once_one_in_use_is_enough() {
        let three = [0, 1, 2].map(|n| record(["hades-2b9d", "hades-8m1x", "hades-c4t7"][n], &["steam:1145360"], Some(n as i64)));
        for which in 0..8 {
            // Each on a day of its own, all in one moment, or two of them and
            // the third right after.
            let (day_1, soon) = (at(10), at(10) + Duration::milliseconds(1));
            for days in [[day_1, at(12), at(14)], [day_1; 3], [day_1, day_1, soon]] {
                let mut before = three.clone();
                for (n, r) in before.iter_mut().enumerate().filter(|(n, _)| which >> n & 1 == 1) {
                    *r = deleted(r, 10);
                    r.tags = vec![shelf::deleted_tag(days[n])];
                }
                let same = days[0] == days[1];
                let last = if same { days[2] + Duration::milliseconds(1) } else { days[2] };
                let expected = (which == 7).then_some(last);
                let after = joined(&before, 30);
                assert_eq!(day(&after, "hades-c4t7"), expected, "{which:03b}");
                // Stopped after the first card, or after the second.
                assert_eq!(day(&[after[0].clone(), before[1].clone(), before[2].clone()], "hades-2b9d"), expected, "{which:03b}");
                assert_eq!(day(&[after[0].clone(), after[1].clone(), before[2].clone()], "hades-2b9d"), expected, "{which:03b}");
                if !same {
                    assert_eq!(day(&joined_by_1_1_1(&before, 30), "hades-c4t7"), expected, "{which:03b}");
                }
            }
        }
    }

    #[test]
    fn a_card_that_was_made_of_two_counts_with_both() {
        let steam = record("hades-2b9d", &["steam:1145360"], Some(0));
        let gog = record("hades-8m1x", &["gog:1"], Some(1));
        let third = record("hades-c4t7", &["gog:1"], Some(2));
        let joins: [fn(&[GameRecord], i64) -> Vec<GameRecord>; 2] = [joined, joined_by_1_1_1];
        for which in 0..32 {
            let is = |n: u32| which >> n & 1 == 1;
            let on = |r: &GameRecord, n: u32, minute: i64| if is(n) { deleted(r, minute) } else { r.clone() };
            let mut two = joins[usize::from(is(3))](&[on(&gog, 0, 10), on(&third, 1, 12)], 20);
            // Another device knew that it is the Steam version's game too.
            two[0].ids.push("steam:1145360".into());
            let steam = on(&steam, 2, 14);
            let all = joins[usize::from(is(4))](&[steam, two[0].clone(), two[1].clone()], 30);
            assert_eq!(resolve(&all, "hades-c4t7").unwrap().id, "hades-2b9d");
            assert_eq!(day(&all, "hades-c4t7"), (which & 7 == 7).then(|| at(14)), "{which:05b}");
        }
        // Deleted when it was made of two already.
        let two = joined(&[gog, third], 20);
        let mut gone = deleted(&two[0], 25);
        gone.ids.push("steam:1145360".into());
        for join in joins {
            assert_eq!(day(&join(&[deleted(&steam, 10), gone.clone(), two[1].clone()], 30), "hades-c4t7"), Some(at(25)));
            assert_eq!(day(&join(&[steam.clone(), gone.clone(), two[1].clone()], 30), "hades-c4t7"), None);
        }
    }

    #[test]
    fn a_clock_that_is_wrong_does_not_delete_a_game_in_use() {
        // By the clock of the device it was deleted on, that was an hour after
        // the other card became part of it.
        let (a, b) = pair();
        let mut after = joined_by_1_1_1(&[deleted(&a, 90), b], 30);
        assert_eq!(day(&after, "hades-8m1x"), None);
        // The device stopped before it wrote the second one: another did, and
        // found nothing to change on the first.
        after[1] = version(&after[1], after[1].rev, 35, "d-other");
        assert_eq!(day(&after, "hades-8m1x"), None);
    }

    #[test]
    fn cards_that_became_part_of_each_other_do_not_hang() {
        let (a, b) = pair();
        let (a, b) = (deleted(&a, 10), deleted(&b, 20));
        // Merged both ways by two devices, or each about to be when its device
        // stopped.
        let merged = [version(&merged_into(&a, &b.id), 3, 30, "d-1"), version(&merged_into(&b, &a.id), 3, 30, "d-2")];
        let mut begun = [a.clone(), b.clone()];
        begun[0].folders.push(b.id.clone());
        begun[1].folders.push(a.id.clone());
        for mut both in [merged, begun] {
            assert_eq!(deletions(&both, &both[0]).len(), 2);
            shelf::undelete(&mut both[1].tags);
            assert!(deletions(&both, &both[0]).is_empty() && deletions(&both, &both[1]).is_empty());
        }
    }
}
