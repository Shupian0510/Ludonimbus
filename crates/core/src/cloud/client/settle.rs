//! Which history a game of this device goes by, where versions of one game
//! met under one name or on one line.
//!
//! [`Cloud::stand`] only looks and says where the version here belongs;
//! [`Cloud::settle_version`] makes it so: at the start of a sync, never for
//! a look at the game page. The rules are in [`whose`]; here is what they are
//! asked about. What can't be read is an error, and then nothing is settled
//! and nothing is written.

use super::*;
use crate::cloud::v2::{IndexEntry, Manifest, VersionAt, WasOn, Who};
use crate::cloud::whose::{self, Go, Kin, Listed, Step, Wrote};
use crate::snapshot::{self, Trigger};
use crate::state::Settled;

/// Where a version of a game belongs.
#[derive(Debug, Clone)]
pub(super) struct Stand {
    /// The record to belong to; its line `main` is the one.
    pub record: String,
    pub place: Place,
    /// The format of the files there.
    format: String,
    /// The cloud has that line.
    there: bool,
    pub history: String,
    guest: bool,
    /// What its card has to say from here on. None: it says so already.
    write: Option<Write>,
    /// The line it leaves for this one.
    leaves: Option<LineRef>,
    /// Good enough to look at the line, not to write anything by: a save
    /// that waits here can't be read right now.
    unsure: bool,
    /// Nothing tells whether the programs there keep the same files as the one
    /// here: the user is asked before anything is taken.
    asks: bool,
}

#[derive(Debug, Clone)]
struct Write {
    card: String,
    entry: VersionAt,
    /// The line it is on is this version's from here on (`Mine`), or the
    /// one it leaves is the version's that stays (`Theirs`: the format and
    /// the kind of its newest save there).
    line: Whose,
    /// It gets a line of its own, on the same card.
    own: bool,
    /// Nobody knows it yet: written with its first save, not before.
    begins: bool,
}

#[derive(Debug, Clone, PartialEq)]
enum Whose {
    AsItIs,
    Mine,
    Theirs(String, Option<String>),
}

/// What is on a line, as one version sees it.
struct Seen<'a> {
    view: &'a LineView,
    /// By device: whether its newest save is this version's. None: nothing
    /// says.
    by_device: Vec<(String, Option<bool>)>,
    mixed: bool,
    /// There are saves of other devices, and none of them is known for sure to
    /// be this version's.
    doubt: bool,
}

impl Stand {
    pub fn is_there(&self) -> bool {
        self.there
    }
}

/// What came of settling where a version belongs.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct News {
    /// The game's entry or its place may have changed.
    pub changed: bool,
    /// What this device's record told the others is no longer so: an older
    /// Ludonimbus wrote it, or the game was on another line. They go by it
    /// when they look who is where.
    pub tell: bool,
}

/// Who else is on a line two versions share.
#[derive(Default)]
struct Others {
    /// Devices of this version, and of others, whose Ludonimbus can't leave a
    /// line.
    old_mine: bool,
    old_theirs: bool,
    any_theirs: bool,
    /// Those devices by name.
    waits: Vec<String>,
    /// They again, by name and kind of device: whether their saves are this
    /// version's.
    older: Vec<(String, String, bool)>,
}

/// The folder of its own for a line, and the record whose `main` it is.
fn record_at<'a>(records: &'a [v2::GameRecord], dir: &str) -> Option<&'a v2::GameRecord> {
    records.iter().find(|r| r.lines.iter().any(|l| l.id == library::MAIN_LINE && l.path == dir))
}

fn card_at<'a>(records: &'a [v2::GameRecord], dir: &str) -> Option<(&'a v2::GameRecord, &'a v2::Line)> {
    records.iter().filter(|r| r.merged_into.is_none()).flat_map(|r| r.lines.iter().map(move |l| (r, l))).find(|(_, l)| library::reads(l, dir))
}

/// Both are known to a list of games by another title.
fn two_games(a: &[String], b: &[String]) -> bool {
    let titles = |ids: &[String]| -> Vec<String> { ids.iter().map(|i| i.to_lowercase()).filter(|i| i.starts_with("ludusavi:")).collect() };
    let (a, b) = (titles(a), titles(b));
    !a.is_empty() && !b.is_empty() && !a.iter().any(|t| b.contains(t))
}

/// What a user set for the version `me` last, under any name it goes by.
fn chosen<'a>(card: &'a v2::GameRecord, me: &Who) -> Option<&'a v2::SyncChoice> {
    let is = |c: &v2::SyncChoice, w: &Who| c.def == w.def && c.program == w.mark() && upgrade::same_kind(c.kind.as_deref(), Some(&w.kind));
    let same: Vec<&Who> = card.versions.iter().map(|v| &v.who).filter(|w| whose::kin(w, me) == Kin::Same).collect();
    card.sync.iter().filter(|c| is(c, me) || same.iter().any(|w| is(c, w))).max_by_key(|c| c.at)
}

/// Whether this device had the game `key` in the cloud before, by what it is
/// at. A save that only waits to be sent says nothing about that, unless it
/// goes on from one that was there, or that was noted as it was made
/// ([`state::GameState::was_synced`]).
fn synced_before(key: &str) -> Result<bool> {
    let st = state::game(key);
    let Some(at) = &st.last_synced_id else { return Ok(false) };
    let waits = crate::sync::waiting(key)?;
    Ok(match waits.iter().any(|m| m.id == *at) {
        true => st.was_synced || waits.iter().any(|m| m.parent.as_ref().is_some_and(|p| waits.iter().all(|w| w.id != *p))),
        false => true,
    })
}

/// Whether version `x` of `view` has `e` in it, or a user who saw both passed
/// it over ([`v2::Manifest::knows`]).
///
/// Not by the counts alone: a version says nothing of its own device where
/// one that device made earlier was never gone on from, and then only the ones
/// it names one after the other tell.
fn covers(view: &LineView, x: &str, e: &IndexEntry) -> bool {
    view.has(x, &crate::cloud::decide::Base::of(e, view))
}

/// [`covers`], for the saves this device is at.
fn is_here(st: &state::GameState, view: &LineView, e: &IndexEntry) -> bool {
    let Some(id) = st.last_synced_id.as_deref() else { return false };
    if id == e.id {
        return true;
    }
    if view.get(id).is_some() {
        return covers(view, id, e);
    }
    let (device, n) = e.own();
    // Noted before 1.1.2: only its vector.
    match st.last_synced_by.is_empty() {
        true => st.last_synced_vv.contains(&e.vv),
        false => st.last_synced_knows.get(device) >= n,
    }
}

impl Cloud {
    pub(super) fn game_here(&self, key: &str) -> Option<GameEntry> {
        if split_line_key(key).is_some() || self.following(key) != library::MAIN_LINE {
            return None;
        }
        self.games.lock().unwrap().get(key).and_then(|g| g.entry.clone())
    }

    /// What this device settled about the game `key`, on the line it is on.
    fn settled(&self, key: &str) -> Option<Settled> {
        state::game(key).line.filter(|l| l.asked.is_empty())?.settled
    }

    /// Which version `game` is: also the one it was settled as here, when
    /// only its save folder was moved since.
    pub(crate) fn who_here(&self, game: &GameEntry) -> Who {
        let now = Who::of(game);
        match self.settled(&game.key).filter(|s| s.who.is_kind_of(game)) {
            Some(s) => now.after(&s.who),
            None => now,
        }
    }

    /// The record whose line the game `key` was settled on.
    pub(super) fn settled_record(&self, key: &str, records: &[v2::GameRecord]) -> Option<String> {
        self.settled(key)?;
        let line = state::game(key).line?;
        record_at(records, line.dir()).map(|r| r.id.clone())
    }

    /// The history the saves of the game `key` go by, where that is known.
    pub(crate) fn history_of(&self, key: &str) -> Option<String> {
        self.settled(key).map(|s| s.history)
    }

    /// Where the game `key` belongs, when that isn't settled yet or has to be
    /// looked at again. Nothing is written.
    pub(super) fn stand(&self, key: &str) -> Result<Option<Stand>> {
        let Some(game) = self.game_here(key) else { return Ok(None) };
        let at = state::game(key).line.filter(|l| is_for(l, library::MAIN_LINE));
        let settled = at.as_ref().and_then(|l| l.settled.as_ref());
        if settled.is_some_and(|s| s.told && !s.guest && (!game.bind.is_empty() || s.who.is_still(&game))) {
            return Ok(None);
        }
        if let Some(known) = self.games.lock().unwrap().get(key).and_then(|k| k.stand.clone()) {
            return Ok(known);
        }
        if self.access()? == Access::Legacy {
            return Ok(None);
        }
        let stand = self.judge(&game, at.as_ref())?;
        self.games.lock().unwrap().entry(key.to_string()).or_default().stand = Some(stand.clone());
        Ok(stand)
    }

    /// The card of a game that isn't on a line yet, or the one with the line
    /// it is on.
    pub(super) fn card_for<'a>(&self, records: &'a [v2::GameRecord], game: &GameEntry, at: Option<&LineRef>) -> Option<&'a v2::GameRecord> {
        if let Some((card, _)) = at.and_then(|l| card_at(records, l.dir())) {
            return Some(card);
        }
        if let Some(card) = game.record.as_deref().and_then(|r| library::resolve(records, r)) {
            return Some(card);
        }
        let ids = upgrade::record_ids(&CloudGame::from(game));
        library::resolve(records, &game.key).filter(|r| !two_games(&r.ids, &ids)).or_else(|| match library::find(records, &ids) {
            library::Match::Record(card) => Some(card),
            _ => None,
        })
    }

    fn judge(&self, game: &GameEntry, at: Option<&LineRef>) -> Result<Option<Stand>> {
        let library = self.library()?;
        let records = library.records.as_slice();
        let Some(card) = self.card_for(records, game, at) else {
            // Its name may be another game's: then not that record.
            let taken = library::get(records, &game.key).is_some();
            return Ok(taken.then(|| self.alone(game, records)));
        };
        // Shares another version's line, as the user or a rule set it.
        if !game.bind.is_empty() {
            let noted = || library::resolve_line(records, game.record.as_deref()?, library::MAIN_LINE);
            let Some((_, line)) = at.and_then(|l| card_at(records, l.dir())).or_else(noted) else { return Ok(None) };
            // The devices of the version whose line it is may all have an
            // older Ludonimbus: then nobody has said yet what to call it.
            let history = whose::owner_of(&card.versions, &line.path).map(|v| v.history.clone()).unwrap_or_default();
            return Ok(Some(self.on(records, card, &line.path, history, false, None)));
        }
        let me = self.who_here(game);
        let listed = match (whose::listed(&card.versions, &me), at.and_then(|l| l.settled.as_ref())) {
            // Only its folder is another now.
            (Listed::No, Some(s)) if s.who.is_kind_of(game) => whose::listed(&card.versions, &s.who),
            (listed, _) => listed,
        };
        let before = synced_before(&game.key);
        let been = *before.as_ref().unwrap_or(&true);
        if let Some(at) = at.filter(|l| card_at(records, l.dir()).is_some()) {
            // Up to 1.1.1 a look at its page noted the line. Where nothing
            // says that what is there is this version's, that is no reason to
            // be there.
            if at.settled.is_none() && listed == Listed::No && self.only_looked(game, &me, card, at.dir())? {
                return self.judge_new(game, &me, records, card, listed);
            }
            let stand = self.judge_on(game, &me, records, card, at.dir(), listed, been)?;
            return Ok(Some(Stand { unsure: before.is_err(), ..stand }));
        }
        // It synced here before Ludonimbus noted where: 0.6 went by the key.
        if game.record.is_none() && been {
            if let Some((_, line)) = library::resolve_line(records, &game.key, library::MAIN_LINE) {
                let stand = self.judge_on(game, &me, records, card, &line.path, listed, been)?;
                return Ok(Some(Stand { unsure: before.is_err(), ..stand }));
            }
        }
        // What was picked for it (from the cloud's list, or its own line).
        if let Some(line) = game.record.as_deref().and_then(|r| library::resolve_line(records, r, library::MAIN_LINE)).map(|(_, l)| l.path.clone()) {
            return Ok(Some(self.picked(&me, records, card, &line, listed)));
        }
        self.judge_new(game, &me, records, card, listed)
    }

    /// The game never synced on the line in `dir`, and nothing says whose any
    /// of the saves there are.
    fn only_looked(&self, game: &GameEntry, me: &Who, card: &v2::GameRecord, dir: &str) -> Result<bool> {
        let Some(line) = card.lines.iter().find(|l| library::reads(l, dir)) else { return Ok(false) };
        if synced_before(&game.key).unwrap_or(true) {
            return Ok(false);
        }
        let place = Place::of(card, line);
        let view = self.peek(&place)?;
        let seen = self.look_at(game, me, card, &place, &view, false)?;
        Ok(!seen.mixed && !seen.by_device.is_empty() && seen.by_device.iter().all(|(_, f)| f.is_none()))
    }

    /// On the line in the folder `dir` of `card`, which it may have to itself
    /// or not.
    fn on(&self, records: &[v2::GameRecord], card: &v2::GameRecord, dir: &str, history: String, guest: bool, write: Option<Write>) -> Stand {
        let line = card.lines.iter().find(|l| library::reads(l, dir));
        Stand {
            record: record_at(records, dir).map_or_else(|| card.id.clone(), |r| r.id.clone()),
            place: line.map_or_else(|| Place::of_key(&card.id), |l| Place::of(card, l)),
            format: line.map(|l| l.format.clone()).unwrap_or_default(),
            there: line.is_some(),
            history,
            guest,
            write,
            leaves: None,
            unsure: false,
            asks: false,
        }
    }

    fn entry(&self, me: &Who, history: String, line: &str, basis: &str) -> VersionAt {
        VersionAt { who: me.clone(), history, line: line.to_string(), basis: basis.to_string(), by: self.device_name.clone(), since: Utc::now(), ..VersionAt::default() }
    }

    fn write(&self, card: &v2::GameRecord, entry: VersionAt, line: Whose) -> Option<Write> {
        let as_it_says = card.versions.iter().any(|v| VersionAt { since: v.since, by: v.by.clone(), turn: v.turn, ..entry.clone() } == *v);
        (!as_it_says || line != Whose::AsItIs).then(|| Write { card: card.id.clone(), entry, line, own: false, begins: false })
    }

    /// The name of the record a line of its own gets beside `card`: the
    /// game's key, as ever, unless that is another version's already. Then
    /// one that every device with this version arrives at.
    fn own_name(&self, game: &GameEntry, me: &Who, records: &[v2::GameRecord], card: &v2::GameRecord) -> String {
        let key = game.key.as_str();
        let path = v2::line_dir(key, library::MAIN_LINE);
        let mine = || match card_at(records, &path) {
            Some((c, l)) => c.id == card.id && is_line_of(c, l, me),
            // Its own from a step that was cut short, too.
            None => library::get(records, key).is_none_or(|r| r.merged_into.as_deref() == Some(card.id.as_str()) && r.lines.iter().all(|l| l.path == path && l.format == me.format && l.kind.as_deref() == Some(me.kind.as_str()) && l.def.as_deref() == Some(me.def.as_str()))),
        };
        match key != card.id && mine() {
            true => key.to_string(),
            false => me.record(&card.id),
        }
    }

    /// Where the game `key` is now, for one that leaves the line in `dir`.
    fn from_here(&self, key: &str, records: &[v2::GameRecord], dir: &str) -> Option<LineRef> {
        state::game(key).line.or_else(|| {
            let (card, line) = card_at(records, dir)?;
            let place = Place::of(card, line);
            Some(LineRef { game: place.game, line: place.line, folders: place.folders, dirs: place.dirs, ..LineRef::default() })
        })
    }

    /// The record named like the game's key is another game's.
    fn alone(&self, game: &GameEntry, records: &[v2::GameRecord]) -> Stand {
        let me = Who::of(game);
        let record = me.record(&game.key);
        match library::resolve_line(records, &record, library::MAIN_LINE) {
            Some((card, line)) => self.on(records, card, &line.path, me.id(), false, None),
            None => Stand { place: new_place(&record, &[record.clone()]), record, format: me.format.clone(), there: false, history: me.id(), guest: false, write: None, leaves: None, unsure: false, asks: false },
        }
    }

    fn picked(&self, me: &Who, records: &[v2::GameRecord], card: &v2::GameRecord, dir: &str, listed: Listed) -> Stand {
        let history = match (whose::owner_of(&card.versions, dir), listed) {
            (_, Listed::One(v)) if v.line == dir => v.history.clone(),
            (Some(owner), _) => owner.history.clone(),
            _ => me.id(),
        };
        if let Listed::One(v) = listed.on(dir) {
            return self.on(records, card, dir, v.history.clone(), false, self.write(card, VersionAt { who: me.clone(), ..v.clone() }, Whose::AsItIs));
        }
        let was = match listed {
            Listed::One(v) => v.was.clone(),
            _ => Vec::new(),
        };
        let entry = VersionAt { was, ..self.entry(me, history.clone(), dir, v2::FOUND) };
        self.on(records, card, dir, history, false, self.write(card, entry, Whose::AsItIs))
    }

    /// The game is on the line in `dir` already. `been`: it synced there, and
    /// didn't just see its page.
    #[allow(clippy::too_many_arguments)]
    fn judge_on(&self, game: &GameEntry, me: &Who, records: &[v2::GameRecord], card: &v2::GameRecord, dir: &str, listed: Listed, been: bool) -> Result<Stand> {
        let Some((_, line)) = card_at(records, dir) else { bail!("no line at {dir}") };
        let place = Place::of(card, line);
        let view = self.peek(&place)?;
        let seen = self.look_at(game, me, card, &place, &view, been)?;
        let owner = whose::owner_of(&card.versions, dir);
        let mine = match listed {
            Listed::One(v) => Some(v),
            Listed::Several => card.versions.iter().find(|v| v.line == dir && whose::kin(&v.who, me) == Kin::Same),
            Listed::No => None,
        };
        // Its version is on a line of its own by now. What this device sees
        // counts for more than what one that was new to the game made of it.
        let said = chosen(card, me).map(|c| c.line.as_deref());
        let (parted, joined) = (said == Some(None), said == Some(Some(dir)));
        let elsewhere = mine.filter(|v| !v.line.is_empty() && v.line != dir).filter(|v| seen.mixed || v.basis != v2::DEFAULT);
        if let Some(v) = elsewhere {
            let Some((there, line)) = card_at(records, &v.line) else { return self.leave_for_own(game, me, records, card, dir, &seen) };
            // What another device of its version put here since, and nobody
            // took along: nobody would look for it here any more.
            if been && !self.has_all(&game.key, me, dir, &seen, Some(&self.peek(&Place::of(there, line))?))? {
                let history = self.settled(&game.key).map_or_else(|| me.id(), |s| s.history);
                return Ok(self.on(records, card, dir, history, true, None));
            }
            let to = line.path.clone();
            let entry = VersionAt { who: me.clone(), ..v.clone() };
            let there = self.on(records, card, &to, v.history.clone(), false, self.write(card, entry, Whose::AsItIs));
            return Ok(Stand { leaves: self.from_here(&game.key, records, dir), ..there });
        }
        // The user is asked on another device of its version whether that
        // belongs here. One that is new here knows no better.
        if let Some(v) = mine.filter(|v| !been && v.basis == v2::ASKS && v.at.as_deref() == Some(dir)) {
            if !parted && !joined {
                let entry = VersionAt { who: me.clone(), ..v.clone() };
                return Ok(Stand { asks: true, ..self.on(records, card, dir, v.history.clone(), true, self.write(card, entry, Whose::AsItIs)) });
            }
        }
        // It synced here all along with another program that keeps its saves
        // beside itself, too, and no file says yet whether they are the same.
        let is_told = self.said_same(card, me, dir, &view) || mine.is_some_and(|v| v.line == dir) || owner.is_some_and(|o| matches!(whose::kin(&o.who, me), Kin::Same | Kin::Files));
        if !seen.mixed && seen.doubt && !is_told {
            if parted {
                return self.leave_for_own(game, me, records, card, dir, &seen);
            }
            // Asked where the others say that they have another program, or the
            // one here hasn't saved anything itself that could be compared.
            if owner.is_some() || !self.has_written(game, &place, &view)? {
                let entry = whose::goes_on(mine, VersionAt { at: Some(dir.to_string()), ..self.entry(me, me.id(), "", v2::ASKS) });
                return Ok(Stand { asks: true, ..self.on(records, card, dir, me.id(), true, self.write(card, entry, Whose::AsItIs)) });
            }
        }
        if !seen.mixed {
            let history = mine.filter(|v| v.line == dir).or(owner).map_or_else(|| me.id(), |v| v.history.clone());
            // Of two histories on one line that fit each other the first
            // stands for both.
            let history = owner.map_or(history, |o| o.history.clone());
            // What the card says of it stays: that it is here by default, too.
            let entry = match mine.filter(|v| v.line == dir && v.history == history) {
                Some(v) => VersionAt { who: me.clone(), at: None, waits: Vec::new(), ..v.clone() },
                None => whose::goes_on(mine, self.entry(me, history.clone(), dir, v2::FOUND)),
            };
            return Ok(self.on(records, card, dir, history, false, self.write(card, entry, Whose::AsItIs)));
        }
        let history = mine.map_or_else(|| me.id(), |v| v.history.clone());
        let there = self.devices_on(game, &history, dir, &seen)?;
        let Others { old_mine, old_theirs, any_theirs, waits, .. } = there;
        let first = view.snapshots.iter().filter(|e| !e.is_side()).min_by(|a, b| a.created_at.cmp(&b.created_at));
        let is_mine = match (owner, first) {
            (Some(o), _) => o.history == history || whose::kin(&o.who, me) == Kin::Same,
            (None, Some(e)) => self.fits(game, me, &place, &view, e, been)? == Some(true),
            (None, None) => whose::kin(&Who::of_line(line), me) == Kin::Same,
        };
        // Nobody of the others is there any more: what they left behind
        // doesn't make it theirs.
        let is_mine = is_mine || !any_theirs;
        logger::log("cloud", format!("{}: {dir} has saves of two versions; older devices here {old_mine}, there {old_theirs}, first {is_mine}", game.key));
        // The user doesn't wait for the older ones.
        let go = if parted { Go::Leave } else { whose::who_goes(old_mine, old_theirs, is_mine) };
        match go {
            Go::Stay => {
                let entry = whose::goes_on(mine, self.entry(me, history.clone(), dir, v2::FOUND));
                let says = whose::kin(&Who::of_line(line), me) == Kin::Same && line.format == me.format;
                Ok(self.on(records, card, dir, history, false, self.write(card, entry, if says { Whose::AsItIs } else { Whose::Mine })))
            }
            Go::Wait => {
                let entry = whose::goes_on(mine, VersionAt { at: Some(dir.to_string()), waits, ..self.entry(me, history.clone(), "", v2::FOUND) });
                Ok(self.on(records, card, dir, history, true, self.write(card, entry, Whose::AsItIs)))
            }
            Go::Leave => {
                // Not before it has everything of its version from there.
                if !self.has_all(&game.key, me, dir, &seen, None)? {
                    let entry = whose::goes_on(mine, VersionAt { at: Some(dir.to_string()), ..self.entry(me, history.clone(), "", v2::FOUND) });
                    return Ok(self.on(records, card, dir, history, true, self.write(card, entry, Whose::AsItIs)));
                }
                self.leave_for_own(game, me, records, card, dir, &seen)
            }
        }
    }

    /// The game leaves the line in `dir` for one of its own.
    #[allow(clippy::too_many_arguments)]
    fn leave_for_own(&self, game: &GameEntry, me: &Who, records: &[v2::GameRecord], card: &v2::GameRecord, dir: &str, seen: &Seen) -> Result<Stand> {
        let own = self.own_name(game, me, records, card);
        let path = v2::line_dir(&own, library::MAIN_LINE);
        let Some((_, line)) = card_at(records, dir) else { bail!("no line at {dir}") };
        // Whose the line is from here on: of the newest save there that
        // isn't this version's.
        let theirs = seen.by_device.iter().filter(|(_, fits)| *fits == Some(false)).filter_map(|(d, _)| newest_of(seen.view, d));
        // One through bindings is of a version that only shares the line.
        let stays = theirs.filter(|e| e.version().is_none() || by_itself(e).is_some()).max_by(|a, b| a.created_at.cmp(&b.created_at));
        let (format, kind) = match stays.map(|e| (e, by_itself(e))) {
            Some((_, Some(who))) => (Some(who.format), Some(who.kind).filter(|k| !k.is_empty())),
            Some((e, None)) => (format_of(e), kind_of(&e.platform)),
            None => (None, None),
        };
        // One that never synced there didn't begin it, whatever the line says.
        let was_there = synced_before(&game.key).unwrap_or(true);
        let hand = match format {
            Some(f) if was_there && (f != line.format || line.kind.is_some() && line.kind != kind || line.def.as_deref() == Some(me.def.as_str())) && whose::owner_of(&card.versions, dir).is_none_or(|o| o.who.is(me)) => Whose::Theirs(f, kind.clone()),
            _ => Whose::AsItIs,
        };
        let before = match whose::listed(&card.versions, me) {
            Listed::One(v) => Some(v),
            _ => None,
        };
        let was = vec![WasOn { line: dir.to_string(), history: me.id(), until: Utc::now() }];
        let entry = whose::goes_on(before, VersionAt { was, ..self.entry(me, me.id(), &path, v2::FOUND) });
        Ok(Stand {
            place: new_place(&own, &card.folders),
            record: own,
            format: me.format.clone(),
            there: false,
            history: me.id(),
            guest: false,
            write: Some(Write { card: card.id.clone(), entry, line: hand, own: true, begins: false }),
            leaves: self.from_here(&game.key, records, dir),
            unsure: false,
            asks: false,
        })
    }

    /// The game is new to this device.
    fn judge_new(&self, game: &GameEntry, me: &Who, records: &[v2::GameRecord], card: &v2::GameRecord, listed: Listed) -> Result<Option<Stand>> {
        // The user keeps it on its own line: saves it left on another don't
        // bring it back there.
        let kept_apart = chosen(card, me).is_some_and(|c| c.line.is_none());
        if let Listed::One(v) = listed {
            let mut to = [Some(v.line.as_str()).filter(|l| !l.is_empty()), v.at.as_deref()].into_iter().flatten().find_map(|p| card_at(records, p));
            let mut guest = v.line.is_empty();
            // It was given a line and nobody has put anything there yet: its
            // saves are where it was.
            if let (Some((_, line)), Some(was)) = (to, v.was.last()) {
                if !guest && self.peek(&Place::of(card, line))?.snapshots.is_empty() {
                    if let Some(before) = card_at(records, &was.line) {
                        (to, guest) = (Some(before), true);
                    }
                }
            }
            if let Some((_, line)) = to {
                let entry = VersionAt { who: me.clone(), ..v.clone() };
                let there = self.on(records, card, &line.path, v.history.clone(), guest, self.write(card, entry, Whose::AsItIs));
                // Another device asks whether it belongs there: so does this one.
                return Ok(Some(Stand { asks: v.basis == v2::ASKS, ..there }));
            }
        }
        // Its version may be on a line without the card saying so: an older
        // Ludonimbus put its saves there. One that can say so did.
        let mains: Vec<&v2::Line> = card.lines.iter().filter(|l| l.scope == v2::SCOPE_SHARED && !library::is_player_line(l)).collect();
        if mains.is_empty() {
            return Ok(None);
        }
        for line in mains.iter().filter(|_| !kept_apart && !matches!(listed, Listed::Several)) {
            let place = Place::of(card, line);
            let view = self.peek(&place)?;
            let seen = self.look_at(game, me, card, &place, &view, false)?;
            let owner = whose::owner_of(&card.versions, &line.path);
            let mut is_there = owner.is_none() && whose::kin(&Who::of_line(line), me) == Kin::Same;
            for (device, fits) in &seen.by_device {
                let newest = newest_of(&view, device);
                is_there |= *fits == Some(true) && newest.is_some_and(|e| e.version().is_none() && may_be(e, me));
            }
            if is_there {
                return self.judge_on(game, me, records, card, &line.path, listed, false).map(|s| Some(Stand { leaves: None, ..self.first_where_it_is(s, records, card, line, me) }));
            }
        }
        // A version the card doesn't know. A line that is nobody's yet is
        // for whoever comes first.
        if let Some(line) = self.nobodys(&game.key, me, records, card, &mains)? {
            let entry = self.entry(me, me.id(), &line.path, v2::DEFAULT);
            let write = Write { card: card.id.clone(), entry, line: Whose::Mine, own: false, begins: true };
            return Ok(Some(self.on(records, card, &line.path, me.id(), false, Some(write))));
        }
        // Else one of its own.
        let own = self.own_name(game, me, records, card);
        let path = v2::line_dir(&own, library::MAIN_LINE);
        let entry = self.entry(me, me.id(), &path, v2::DEFAULT);
        Ok(Some(Stand {
            place: new_place(&own, &card.folders),
            record: own,
            format: me.format.clone(),
            there: false,
            history: me.id(),
            guest: false,
            write: Some(Write { card: card.id.clone(), entry, line: Whose::AsItIs, own: true, begins: true }),
            leaves: None,
            unsure: false,
            asks: false,
        }))
    }

    /// A line of `card` that nobody has put anything on, and of which nothing
    /// says whose it is (its playtime came first): the one named like the
    /// game's key before others.
    fn nobodys<'a>(&self, key: &str, me: &Who, records: &'a [v2::GameRecord], card: &'a v2::GameRecord, mains: &[&'a v2::Line]) -> Result<Option<&'a v2::Line>> {
        let named = library::resolve_line(records, key, library::MAIN_LINE).map(|(_, l)| l.path.as_str());
        // Or that this version's own details made ([`upgrade::run`]) before its
        // first save got there.
        let open = |l: &v2::Line| l.def.as_deref().is_none_or(|d| d == me.def) && upgrade::same_kind(l.kind.as_deref(), Some(&me.kind));
        let free = |l: &v2::Line| -> Result<bool> { Ok(open(l) && whose::owner_of(&card.versions, &l.path).is_none() && self.peek(&Place::of(card, l))?.snapshots.is_empty()) };
        let mut found = None;
        for line in mains.iter().copied() {
            if free(line)? && (found.is_none() || Some(line.path.as_str()) == named) {
                found = Some(line);
            }
        }
        Ok(found)
    }

    /// A device new to the game takes what its version has on a line it is
    /// about to leave first, as a guest.
    fn first_where_it_is(&self, stand: Stand, records: &[v2::GameRecord], card: &v2::GameRecord, line: &v2::Line, me: &Who) -> Stand {
        if stand.there {
            return stand;
        }
        let entry = VersionAt { at: Some(line.path.clone()), ..self.entry(me, me.id(), "", v2::FOUND) };
        self.on(records, card, &line.path, me.id(), true, self.write(card, entry, Whose::AsItIs))
    }

    /// The newest saves on a line by device, told apart for the version `me`,
    /// and what the card says of who is there.
    fn look_at<'a>(&self, game: &GameEntry, me: &Who, card: &v2::GameRecord, place: &Place, view: &'a LineView, been: bool) -> Result<Seen<'a>> {
        let mut by_device = Vec::new();
        let (mut others, mut sure) = (false, false);
        let devices: BTreeSet<&str> = view.snapshots.iter().filter(|e| !e.is_side() && !e.joins()).map(|e| e.device_id.as_str()).collect();
        for d in devices {
            let Some(e) = newest_of(view, d) else { continue };
            let (fits, is_sure) = self.fits_so(game, me, place, view, e, been)?;
            by_device.push((d.to_string(), fits));
            if d != self.device_id {
                others = true;
                sure |= is_sure;
            }
        }
        let history = card.versions.iter().find(|v| v.who.is(me) && v.line == place.dir()).map(|v| &v.history);
        // One that goes by the same history was found to fit already. Of a
        // program beside its saves only those tell.
        let fits = |v: &VersionAt| Some(&v.history) == history || matches!(whose::kin(&v.who, me), Kin::Same | Kin::Files) || been && whose::is_open(&v.who, me);
        let mixed = by_device.iter().any(|(_, f)| *f == Some(false)) || card.versions.iter().any(|v| v.line == place.dir() && !v.who.is(me) && !fits(v));
        Ok(Seen { view, by_device, mixed, doubt: been && me.beside() && others && !sure })
    }

    /// Whether the save `e` on the line at `place` is one of the version
    /// `me`: by what it says of itself, else, for one an older Ludonimbus
    /// made, by its files. None: nothing says.
    fn fits(&self, game: &GameEntry, me: &Who, place: &Place, view: &LineView, e: &IndexEntry, been: bool) -> Result<Option<bool>> {
        Ok(self.fits_so(game, me, place, view, e, been)?.0)
    }

    /// [`Cloud::fits`], and whether that is known for sure or only not known
    /// to be otherwise. `been`: this device synced on that line before.
    #[allow(clippy::too_many_arguments)]
    fn fits_so(&self, game: &GameEntry, me: &Who, place: &Place, view: &LineView, e: &IndexEntry, been: bool) -> Result<(Option<bool>, bool)> {
        let is = |fits: bool| Ok((Some(fits), true));
        // One that goes by another version's history has that one's files. So
        // has one of a version that shares the line of a version whose devices
        // can't say yet what they call it.
        let said = by_itself(e).or_else(|| e.version().filter(|_| e.owner().is_none()));
        let mut open = false;
        if let Some(who) = &said {
            match whose::kin(who, me) {
                Kin::Same | Kin::Files => return is(true),
                _ if been && whose::is_open(who, me) => open = true,
                _ if e.owner().is_some() => return is(false),
                _ => {}
            }
        }
        let paths = |id: &str| -> Result<Vec<String>> { Ok(saves::manifest(&self.store, place, view, id)?.files.into_iter().map(|f| f.path).collect()) };
        let theirs = paths(&e.id)?;
        if theirs.is_empty() {
            return Ok((None, false));
        }
        let format = format_of(e);
        let kind = kind_of(&e.platform);
        let same_kind = kind.as_deref().is_some_and(|k| k != "pc" && k == me.kind) && format.as_deref() == Some(me.format.as_str());
        let bare = GameEntry { folders_here: Vec::new(), bind: Vec::new(), ..game.clone() };
        let away: BTreeSet<String> = snapshot::away(&bare, &theirs)?.into_iter().collect();
        // It had them there before the user moved them, or has another folder
        // for them on this device.
        let before = |p: &str| me.had.iter().chain(game.folders_here.iter().map(|b| &b.canon)).any(|b| crate::bind::is_within(b, p));
        let placed: Vec<&String> = theirs.iter().filter(|p| !away.contains(*p) || before(p)).collect();
        if placed.is_empty() {
            return is(same_kind);
        }
        if same_kind || placed.iter().any(|p| !p.to_lowercase().starts_with("install/")) {
            return is(true);
        }
        // Two programs with their saves beside themselves: by the files each of
        // them wrote. What is in the folder may have come with a sync.
        if been && e.device_id != self.device_id && format.as_deref().is_none_or(|f| f == me.format) {
            match self.wrote(game, place, view, &e.device_id)? {
                Wrote::TheSame => return is(true),
                // Unless the user said that they are.
                Wrote::Others => {
                    let library = self.library()?;
                    return is(card_at(&library.records, place.dir()).is_some_and(|(card, _)| self.said_same(card, me, place.dir(), view)));
                }
                // Named alike only, or nothing tells: the user does
                // ([`Stand::asks`]).
                Wrote::Alike => return Ok((Some(true), false)),
                Wrote::Unknown if open => return Ok((Some(true), false)),
                Wrote::Unknown => {}
            }
        }
        // New here: what the device that made it says it has there by now
        // counts for more than names any program may use.
        if !been && e.device_id != self.device_id {
            if let Some(is_mine) = self.by_its_device(me, place, e)? {
                return is(is_mine);
            }
        }
        // In the program's own folder, by a name any program may use. With
        // none here now, by the ones it had last, or that a save which says
        // it is of this version has.
        let mut mine: Vec<String> = snapshot::scan_own(&bare).map(|(files, _)| files.into_iter().map(|f| f.logical).collect()).unwrap_or_default();
        if mine.is_empty() {
            let had = state::game(&game.key).last_synced_id;
            if had.as_deref() == Some(e.id.as_str()) {
                return Ok((Some(true), false));
            }
            let back = || view.snapshots.iter().rev().filter(|x| !x.is_side() && x.id != e.id);
            let own = back().find(|x| had.as_deref() == Some(x.id.as_str())).or_else(|| back().find(|x| x.device_id == self.device_id));
            let own = own.or_else(|| back().find(|x| x.version().is_some_and(|w| whose::kin(&w, me) == Kin::Same)));
            if let Some(own) = own {
                mine = paths(&own.id)?;
            }
        }
        if format.as_deref().is_some_and(|f| f != me.format) {
            // From a version with a format of its own: its files are named
            // like the ones here only where it shares the line through
            // bindings.
            return is(mine.iter().any(|f| theirs.contains(f)));
        }
        if e.device_id == self.device_id {
            return is(mine.is_empty() || !whose::names(&mine).is_disjoint(&whose::names(&theirs)));
        }
        match mine.is_empty() {
            true => Ok((self.by_its_device(me, place, e)?, true)),
            false => Ok((Some(!whose::names(&mine).is_disjoint(&whose::names(&theirs))), false)),
        }
    }

    /// The user said that what is on the line in `dir` of `card` is of the
    /// version `me`: asked about it, or about the version whose line it is, of
    /// what this device had put there by then.
    fn said_same(&self, card: &v2::GameRecord, me: &Who, dir: &str, view: &LineView) -> bool {
        let is = |c: &v2::SyncChoice| c.line.as_deref() == Some(dir);
        let before = |c: &v2::SyncChoice| view.snapshots.iter().any(|e| e.device_id == self.device_id && e.created_at < c.at);
        match chosen(card, me) {
            Some(mine) => is(mine),
            None => whose::owner_of(&card.versions, dir).and_then(|o| chosen(card, &o.who)).is_some_and(|c| is(c) && before(c)),
        }
    }

    /// What the program here and the one on the device `other` have in common,
    /// by the newest saves each put on the line. Up to a dozen small reads, and
    /// none while this device has nothing of its own; as a rule four.
    fn wrote(&self, game: &GameEntry, place: &Place, view: &LineView, other: &str) -> Result<Wrote> {
        let me = self.device_id.as_str();
        let waits: Vec<Manifest> = crate::sync::waiting(&game.key)?.into_iter().filter(|m| m.device_id == me).collect();
        let by = |d: &str| -> Vec<&IndexEntry> { view.snapshots.iter().rev().filter(|e| e.device_id == d && !e.is_incomplete() && e.trigger != Trigger::Restore.as_str() && e.origin.is_none()).take(LOOK_BACK).collect() };
        let (mine, theirs) = (by(me), by(other));
        let mut read: BTreeMap<String, Manifest> = waits.iter().map(|m| (m.id.clone(), m.clone())).collect();
        let mut steps: Vec<Step> = Vec::new();
        for m in &waits {
            steps.extend(self.step(place, view, &mut read, m)?);
        }
        steps.extend(self.step_here(game, place, view)?);
        if mine.is_empty() && steps.is_empty() {
            return Ok(Wrote::Unknown);
        }
        let mut found = Wrote::Unknown;
        for n in 0..LOOK_BACK {
            for e in [mine.get(n), theirs.get(n)].into_iter().flatten() {
                let m = saves::manifest(&self.store, place, view, &e.id)?;
                steps.extend(self.step(place, view, &mut read, &m)?);
            }
            found = whose::wrote(&steps, me, other);
            if found == Wrote::TheSame || mine.len().max(theirs.len()) <= n + 1 {
                break;
            }
        }
        Ok(found)
    }

    /// What the save `m` changed of the one it was made on. None: that one
    /// isn't there any more.
    fn step(&self, place: &Place, view: &LineView, read: &mut BTreeMap<String, Manifest>, m: &Manifest) -> Result<Option<Step>> {
        let first = m.vv.get(&m.device_id) == 1;
        let before: Vec<v2::FileRef> = match &m.parent {
            None if first && m.vv.iter().count() == 1 => Vec::new(),
            None => return Ok(None),
            Some(p) => {
                if !read.contains_key(p) {
                    if view.get(p).is_none() {
                        return Ok(None);
                    }
                    read.insert(p.clone(), saves::manifest(&self.store, place, view, p)?);
                }
                read[p].files.clone()
            }
        };
        let now = m.files.iter().map(|f| (f.path.as_str(), f.hash.as_str()));
        Ok(Some(Step { device: m.device_id.clone(), first, changed: changed(&before, now) }))
    }

    /// What was played here since the save this device is at.
    fn step_here(&self, game: &GameEntry, place: &Place, view: &LineView) -> Result<Option<Step>> {
        let st = state::game(&game.key);
        let bare = GameEntry { folders_here: Vec::new(), bind: Vec::new(), ..game.clone() };
        let Some(at) = &st.last_synced_id else { return Ok(None) };
        let Ok(local) = snapshot::local_state(&bare) else { return Ok(None) };
        if local.is_empty() || Some(&local.hash) == st.last_synced_hash.as_ref() {
            return Ok(None);
        }
        let base = match crate::sync::known_base(&game.key, &st) {
            Some(base) => base,
            None if view.get(at).is_some() => saves::manifest(&self.store, place, view, at)?,
            None => return Ok(None),
        };
        let first = base.vv.get(&self.device_id) == 0;
        let now = local.entries.iter().map(|f| (f.path.as_str(), f.hash.as_str()));
        let changed = changed(&base.files, now);
        Ok((!changed.is_empty()).then(|| Step { device: self.device_id.clone(), first, changed }))
    }

    /// Whether the program here has saved anything itself since it is on that
    /// line: what a sync put here is not its own.
    fn has_written(&self, game: &GameEntry, place: &Place, view: &LineView) -> Result<bool> {
        Ok(view.snapshots.iter().any(|e| e.device_id == self.device_id) || !crate::sync::waiting(&game.key)?.is_empty() || self.step_here(game, place, view)?.is_some())
    }

    /// Whether the save `e`, which says nothing itself, is of the version `me`:
    /// by which one the device that made it says it has on that line by now.
    fn by_its_device(&self, me: &Who, place: &Place, e: &IndexEntry) -> Result<Option<bool>> {
        let Some(bytes) = self.store.read(&join(&["devices", &format!("{}.json", e.device_id)]))? else { return Ok(None) };
        let Ok(device) = serde_json::from_slice::<DeviceInfo>(&bytes) else { return Ok(None) };
        let Some(history) = device.installs.iter().find(|i| i.dir == place.dir()).and_then(|i| i.history.as_ref()) else { return Ok(None) };
        let library = self.library()?;
        let Some((card, _)) = card_at(&library.records, place.dir()) else { return Ok(None) };
        let mut who = card.versions.iter().filter(|v| v.history == *history).map(|v| whose::kin(&v.who, me)).peekable();
        Ok(who.peek().is_some().then(|| who.any(|k| matches!(k, Kin::Same | Kin::Files))))
    }

    /// The other devices that are on the line in `dir` now, by what their
    /// records say, told apart by what each put there last.
    fn devices_on(&self, game: &GameEntry, history: &str, dir: &str, seen: &Seen) -> Result<Others> {
        let scope = |p: &str| crate::sync::scope_of_platform(p).unwrap_or_default();
        let here = scope(&crate::sync::platform(game));
        let mut out = Others::default();
        for d in self.list_devices()?.into_iter().filter(|d| d.id != self.device_id) {
            for i in d.installs.iter().filter(|i| i.dir == dir) {
                let by_history = i.history.as_deref().filter(|h| !h.is_empty()).map(|h| h == history);
                let by_save = || seen.by_device.iter().find(|(id, _)| *id == d.id).and_then(|(_, f)| *f);
                let by_synced = || i.synced.as_deref().and_then(|id| seen.view.get(id)).and_then(|e| seen.by_device.iter().find(|(d, _)| *d == e.device_id)).and_then(|(_, f)| *f);
                let is = by_history.or_else(by_save).or_else(by_synced).or_else(|| (scope(&i.platform) != here).then_some(false));
                out.any_theirs |= is != Some(true);
                if i.history.is_none() {
                    out.old_mine |= is != Some(false);
                    out.old_theirs |= is != Some(true);
                    out.waits.push(d.name.clone());
                    out.older.push((d.name.clone(), d.kind.clone().unwrap_or_default(), is == Some(true)));
                }
            }
        }
        out.waits.sort();
        out.waits.dedup();
        Ok(out)
    }

    /// The devices on the line at `at` with an older Ludonimbus, where saves
    /// of two versions are on it: name, kind of device, and whether their
    /// saves are of the version of `game`. They don't say what they have, so
    /// the card may know of no such version yet; the game page shows them
    /// nevertheless.
    pub(crate) fn older_on(&self, game: &GameEntry, at: &LineSpot) -> Result<Vec<(String, String, bool)>> {
        // Another's saves were met there: no need to look at any other line.
        if !self.settled(&game.key).is_some_and(|s| s.guest || s.judged.values().any(|is| !is)) {
            return Ok(Vec::new());
        }
        let library = self.library()?;
        let Some((card, _)) = card_at(&library.records, at.place.dir()) else { return Ok(Vec::new()) };
        let view = self.peek(&at.place)?;
        let me = self.who_here(game);
        let seen = self.look_at(game, &me, card, &at.place, &view, synced_before(&game.key).unwrap_or(true))?;
        let history = self.history_of(&game.key).unwrap_or_else(|| me.id());
        Ok(self.devices_on(game, &history, at.place.dir(), &seen)?.older)
    }

    /// Whether this device has every newest save of its version on the line,
    /// or the line it goes to (`there`) has. What versions it doesn't sync
    /// with put there is theirs, however alike the files are.
    fn has_all(&self, key: &str, me: &Who, dir: &str, seen: &Seen, there: Option<&LineView>) -> Result<bool> {
        let st = state::game(key);
        let is_there = |e: &IndexEntry| there.is_some_and(|v| v.snapshots.iter().any(|x| !x.is_side() && (x.content_hash == e.content_hash || covers(v, &x.id, e))));
        let mine = |e: &IndexEntry| seen.by_device.iter().any(|(d, f)| *d == e.device_id && *f == Some(true));
        let view = &seen.view;
        let own: Vec<&IndexEntry> = view.snapshots.iter().filter(|e| !e.is_side() && !e.is_incomplete() && mine(e)).collect();
        for e in &own {
            // Of each device only its last one matters: whatever it had before
            // it went on from, or let go of itself.
            let later = own.iter().any(|x| x.device_id == e.device_id && x.own().1 > e.own().1);
            let passed = later || own.iter().any(|x| x.id != e.id && covers(view, &x.id, e) && !covers(view, &e.id, x));
            if passed || is_there(e) || is_here(&st, view, e) {
                continue;
            }
            let comes = match another(e, me) {
                Some(them) => self.comes_from(dir, me, &them, &e.id)?,
                None => true,
            };
            if comes {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Whether the line at `place`, which the game `key` is about to leave,
    /// has a newest save this device doesn't: of its own version only, or
    /// (`all`) of any that goes along.
    pub(crate) fn is_behind(&self, key: &str, place: &Place, all: bool) -> Result<bool> {
        let Some(game) = self.game_here(key) else { return Ok(false) };
        let mut view = self.peek(place)?;
        self.mark(key, place, &mut view)?;
        let (me, st) = (self.who_here(&game), state::game(key));
        let is_own = |e: &IndexEntry| match e.version() {
            Some(who) => whose::kin(&who, &me) == Kin::Same,
            None => kind_of(&e.platform).is_some_and(|k| k == me.kind),
        };
        // One put there ahead is on its version's own line, too, where a
        // version that goes back there finds it.
        let has = |e: &IndexEntry| (e.joins() && (!all || e.device_id == self.device_id)) || is_here(&st, &view, e);
        Ok(view.usable().head_entries().any(|e| (all || is_own(e)) && !has(e)))
    }

    // ----------------------------------------------------------- making it so

    /// Settle which history the game `key` goes by, and note it here and on
    /// its card. At the start of a sync only.
    ///
    /// A version nobody knows yet gets its line, and its entry, with its
    /// first save ([`Cloud::settle_to_write`]): until then a rule or the user
    /// may still put it on another's.
    pub(crate) fn settle_version(&self, key: &str) -> Result<News> {
        self.settle_as(key, false)
    }

    /// [`Cloud::settle_version`], with a save to put there.
    pub(super) fn settle_to_write(&self, key: &str) -> Result<News> {
        self.settle_as(key, true)
    }

    fn settle_as(&self, key: &str, to_write: bool) -> Result<News> {
        let Some(stand) = self.stand(key)? else { return Ok(News::default()) };
        let Some(game) = self.game_here(key) else { return Ok(News::default()) };
        if stand.unsure {
            synced_before(key)?;
            self.forget_stand(key);
            return self.settle_as(key, to_write);
        }
        if !to_write && stand.write.as_ref().is_some_and(|w| w.begins) {
            return Ok(News::default());
        }
        let was_here = state::game(key).line.is_some();
        let before = self.settled(key).map(|s| (s.history, s.guest));
        let mut place = stand.place.clone();
        let moved = stand.leaves.is_some();
        let mut told = false;
        if let Some(write) = &stand.write {
            self.writable()?;
            if was_here && before.as_ref().is_none_or(|(history, _)| *history != stand.history) {
                self.tell_whose(&game, &stand)?;
                told = !moved;
            }
            place = self.write_version(&game, write, &stand)?;
        }
        if let Some(line) = &stand.leaves {
            self.leave(key, line, &stand.history)?;
        }
        if game.record.as_deref().unwrap_or(key) != stand.record || game.record.as_deref() == Some(key) {
            self.settle(key, &stand.record);
        }
        if stand.there || stand.write.as_ref().is_some_and(|w| w.own) {
            remember_place(key, library::MAIN_LINE, &place);
            let judged = self.settled(key).map(|s| s.judged).unwrap_or_default();
            let format = if game.bind.is_empty() { String::new() } else { stand.format.clone() };
            let settled = Settled { history: stand.history.clone(), who: self.who_here(&game), format, guest: stand.guest, told: true, judged };
            let took_over = stand.write.as_ref().is_some_and(|w| w.line == Whose::Mine);
            state::update_game(key, |g| {
                if let Some(l) = g.line.as_mut() {
                    l.settled = Some(settled);
                }
                // The other version's may be there.
                g.cloud_def_uploaded &= !took_over;
            })?;
        }
        if moved && stand.there {
            self.take_up(key, &place)?;
        }
        let news = moved || before != Some((stand.history.clone(), stand.guest));
        if news {
            state::update(|s| s.device_seen_at = None)?;
        }
        self.forget_stand(key);
        Ok(News { changed: true, tell: news && was_here && !told })
    }

    /// Before the card says where a version is that nobody knew there: this
    /// device's record says which history the saves are of that it put there.
    /// An older Ludonimbus made them, and they don't say so themselves; a
    /// device that comes new to the version finds them by that, also when
    /// this one is never used again.
    fn tell_whose(&self, game: &GameEntry, stand: &Stand) -> Result<()> {
        let (cfg, mut state, who) = (crate::config::load()?, state::load(), self.who_here(game));
        let Some(line) = state.games.get_mut(&game.key).and_then(|g| g.line.as_mut()) else { return Ok(()) };
        line.settled = Some(Settled { history: stand.history.clone(), who, format: String::new(), guest: stand.guest, told: false, judged: Default::default() });
        self.put_device(&crate::cloud::device_info_of(&cfg, &state))
    }

    /// The version of the game `key` was given another line on its card: the
    /// next sync goes there, on from what it has.
    pub(crate) fn unsettle(&self, key: &str) -> Result<()> {
        self.forget_library();
        self.forget_stand(key);
        state::update_game(key, |g| {
            if let Some(s) = g.line.as_mut().and_then(|l| l.settled.as_mut()) {
                s.told = false;
            }
        })
        .map(|_| ())
    }

    /// Whether this device settled where the version of `game` is.
    fn is_told(&self, game: &GameEntry) -> bool {
        game.bind.is_empty() && self.settled(&game.key).is_some_and(|s| s.told && !s.guest)
    }

    /// Look at the card for whether another device found the version of `game`
    /// somewhere else than this device has settled: the next sync goes there.
    /// The game records are read (not again within a minute).
    pub(crate) fn hear_of_place(&self, game: &GameEntry) -> Result<()> {
        if !self.is_told(game) || self.access()? == Access::Legacy {
            return Ok(());
        }
        let library = self.library()?;
        self.doubt_place(&game.key, &library.records)
    }

    /// [`Cloud::hear_of_place`], where the game records were just read.
    pub(super) fn doubt_place(&self, key: &str, records: &[v2::GameRecord]) -> Result<()> {
        let Some(game) = self.game_here(key).filter(|g| self.is_told(g)) else { return Ok(()) };
        let (Some(line), Some(settled)) = (state::game(key).line, self.settled(key)) else { return Ok(()) };
        let Some((card, _)) = card_at(records, line.dir()) else { return Ok(()) };
        let still = match whose::listed(&card.versions, &self.who_here(&game)) {
            Listed::One(v) => v.line == line.dir() && v.history == settled.history,
            Listed::Several => true,
            // Two devices wrote the card at one moment, and this one's went.
            Listed::No => false,
        };
        match still {
            true => Ok(()),
            false => self.unsettle(key),
        }
    }

    /// Begin a line of its own for the version of `game`, beside the one it
    /// shares, because the user wants that. Returns the record to belong to.
    pub(crate) fn begin_own(&self, game: &GameEntry) -> Result<String> {
        self.writable()?;
        self.forget_library();
        let library = self.library()?;
        let records = library.records.as_slice();
        let me = self.who_here(&GameEntry { bind: Vec::new(), ..game.clone() });
        let at = state::game(&game.key).line;
        let Some(card) = self.card_for(records, game, at.as_ref()) else { bail!("no card of {}", game.key) };
        let own = self.own_name(game, &me, records, card);
        let path = v2::line_dir(&own, library::MAIN_LINE);
        let from = at.as_ref().map(|l| l.dir().to_string());
        let was = |history: &str| from.iter().map(|f| WasOn { line: f.clone(), history: history.to_string(), until: Utc::now() }).collect::<Vec<_>>();
        let before = whose::owner_of(&card.versions, from.as_deref().unwrap_or_default()).map(|o| o.history.clone()).unwrap_or_else(|| me.id());
        let listed = match whose::listed(&card.versions, &me) {
            Listed::One(v) => Some(v),
            _ => None,
        };
        let entry = whose::goes_on(listed, VersionAt { was: was(&before), ..self.entry(&me, me.id(), &path, v2::FOUND) });
        // Every name this version goes by there comes along.
        let mut next = card.clone();
        let also: Vec<Who> = card.versions.iter().filter(|v| whose::kin(&v.who, &me) == Kin::Same && !v.who.is(&me) && Some(&v.line) == from.as_ref()).map(|v| v.who.clone()).collect();
        for who in also {
            whose::put(&mut next, VersionAt { who, ..entry.clone() });
        }
        if next != *card {
            library::save(&self.store, &next, &self.device_id, Utc::now())?;
            self.forget_library();
        }
        let write = Write { card: card.id.clone(), entry, line: Whose::AsItIs, own: true, begins: false };
        let stand = Stand { record: own.clone(), place: new_place(&own, &card.folders), format: me.format.clone(), there: false, history: me.id(), guest: false, write: None, leaves: None, unsure: false, asks: false };
        self.write_version(game, &write, &stand)?;
        self.forget_stand(&game.key);
        Ok(own)
    }

    /// For a version that gets a line of its own with its first save: the card
    /// it will be on, and what that line will hold.
    pub(super) fn begins_on<'a>(&self, key: &str, records: &'a [v2::GameRecord]) -> Option<(&'a v2::GameRecord, v2::Line)> {
        let stand = self.stand(key).ok().flatten().filter(|s| !s.there)?;
        let write = stand.write.filter(|w| w.begins && library::get(records, &stand.record).is_none())?;
        let who = &write.entry.who;
        let line = v2::Line { format: who.format.clone(), def: Some(who.def.clone()), kind: Some(who.kind.clone()), ..v2::Line::default() };
        library::resolve(records, &write.card).map(|card| (card, line))
    }

    /// The record of its own the version `key` belongs to, beside another
    /// version's: its details go there.
    pub(super) fn own_record(&self, key: &str) -> Option<String> {
        let game = self.game_here(key).filter(|g| g.bind.is_empty())?;
        let record = game.record.clone().filter(|r| r != key)?;
        let me = Who::of(&game);
        let library = self.library().ok()?;
        let card = library::resolve(&library.records, &record)?;
        (record == me.record(&card.id) || record == me.record(key)).then_some(record)
    }

    /// Whether the details of the game `key` in the cloud are this version's
    /// to write: not as a guest on another's line, nor before its first save
    /// gives it one.
    pub(super) fn has_details(&self, key: &str) -> Result<bool> {
        let stand = self.stand(key)?;
        Ok(!stand.is_some_and(|s| s.guest || s.write.is_some_and(|w| w.begins)))
    }

    /// Whether the user has to say first if the game `key` is the version whose
    /// line it is on: nothing is taken or put there by itself until then.
    pub(crate) fn asks(&self, key: &str) -> bool {
        self.stand(key).ok().flatten().is_some_and(|s| s.asks)
    }

    pub(super) fn forget_stand(&self, key: &str) {
        if let Some(k) = self.games.lock().unwrap().get_mut(key) {
            k.stand = None;
        }
    }

    /// After a sync: whether the game, a guest on another version's line, can
    /// go now that it has everything.
    pub(crate) fn can_leave(&self, key: &str) -> Result<bool> {
        if !self.settled(key).is_some_and(|s| s.guest) {
            return Ok(false);
        }
        self.forget_stand(key);
        Ok(self.stand(key)?.is_some_and(|s| s.leaves.is_some()))
    }

    /// Whether the version of the game `key` is about to leave the line it is
    /// on, another version's, for one of its own ([`Cloud::settle_version`]).
    pub(crate) fn is_leaving(&self, key: &str) -> Result<bool> {
        Ok(self.stand(key)?.is_some_and(|s| s.leaves.is_some()))
    }

    /// Whether the game `key` was found to belong on another line than the one
    /// it is on ([`Cloud::hear_of_place`]): its next sync goes there.
    pub(crate) fn is_to_move(&self, key: &str) -> Result<bool> {
        Ok(self.settled(key).is_some_and(|s| !s.told) && self.stand(key)?.is_some_and(|s| s.leaves.is_some()))
    }

    /// Write what the card has to say. Returns where the version's line is.
    fn write_version(&self, game: &GameEntry, w: &Write, stand: &Stand) -> Result<Place> {
        let library = self.library()?;
        let Some(card) = library::get(&library.records, &w.card) else { bail!("no card {}", w.card) };
        let (now, mut next) = (Utc::now(), card.clone());
        let from = stand.leaves.as_ref().map(|l| l.dir().to_string()).unwrap_or_else(|| stand.place.dir().to_string());
        let me = &w.entry.who;
        if let Some(l) = next.lines.iter_mut().find(|l| library::reads(l, &from)) {
            match &w.line {
                Whose::AsItIs => {}
                Whose::Mine => (l.format, l.kind, l.def) = (me.format.clone(), Some(me.kind.clone()), Some(me.def.clone())),
                Whose::Theirs(format, kind) => (l.format, l.kind, l.def) = (format.clone(), kind.clone(), None),
            }
        }
        let line = v2::Line {
            id: library::MAIN_LINE.to_string(),
            format: me.format.clone(),
            scope: v2::SCOPE_SHARED.to_string(),
            path: w.entry.line.clone(),
            def: Some(me.def.clone()),
            kind: Some(me.kind.clone()),
            ..v2::Line::default()
        };
        if w.own && !next.lines.iter().any(|l| library::reads(l, &line.path)) {
            next.lines.push(v2::Line { id: format!("{}-{}", library::MAIN_LINE, stand.record), ..line.clone() });
        }
        // Playtime, achievements and artwork are the game's, whatever version.
        if w.own && !next.folders.contains(&stand.record) {
            next.folders.push(stand.record.clone());
        }
        whose::put(&mut next, w.entry.clone());
        if w.own && library::get(&library.records, &stand.record).is_none() {
            // The record the version belongs to. It is part of the card from
            // the start, so nobody sees two games.
            let own = v2::GameRecord {
                id: stand.record.clone(),
                name: card.name.clone(),
                ids: upgrade::record_ids(&CloudGame::from(game)),
                folders: vec![stand.record.clone()],
                lines: vec![line.clone()],
                merged_into: Some(card.id.clone()),
                created_at: Some(library::made_at(&library.records, &card.ids, now)),
                ..v2::GameRecord::default()
            };
            library::save(&self.store, &own, &self.device_id, now)?;
        }
        if w.own {
            // Without it the cloud's list wouldn't show it.
            let details = CloudGame { key: stand.record.clone(), ..CloudGame::from(game) };
            self.store.write(&join(&["games", &stand.record, "game.json"]), &serde_json::to_vec_pretty(&details)?)?;
        }
        // The card comes last: once it names a line, all of that is there. A
        // step cut short before is done again from the start.
        let saved = library::save(&self.store, &next, &self.device_id, now)?;
        self.forget_library();
        logger::log("cloud", format!("{}: on its card ({}): history {}, line {:?}, at {:?}, waits {:?}", game.key, w.entry.basis, w.entry.history, w.entry.line, w.entry.at, w.entry.waits));
        let at = if w.own { &line.path } else { stand.place.dir() };
        Ok(saved.lines.iter().find(|l| library::reads(l, at)).map_or_else(|| stand.place.clone(), |l| Place::of(&saved, l)))
    }

    /// Forget what this device noted of `line` for the game `key`. Its saves
    /// go on from where they were, unless they weren't this version's.
    fn leave(&self, key: &str, line: &LineRef, history: &str) -> Result<()> {
        logger::log("cloud", format!("{key}: leaves {}", line.dir()));
        let st = state::game(key);
        // What the save this device goes on from really has in it can only be
        // looked up here.
        let mut knows = st.last_synced_knows.clone();
        let carried = match st.last_synced_id.as_deref() {
            None => false,
            Some(id) => {
                let place = place_of(line);
                let mut view = self.peek(&place)?;
                self.mark_for(key, &place, &mut view, history, false)?;
                if view.get(id).is_some() {
                    knows.join(&view.known(id));
                }
                view.get(id).is_none_or(|e| !e.foreign)
            }
        };
        state::update_game(key, |s| {
            s.line = None;
            if !carried {
                s.last_synced_id = None;
                s.last_synced_hash = None;
                s.last_synced_vv = Default::default();
                s.last_synced_by = String::new();
                s.was_synced = false;
                knows = Default::default();
            }
            s.last_synced_knows = knows;
            s.conflict = None;
            s.unplaced = None;
            s.left_out = None;
            s.replaced = None;
            s.cloud_def_uploaded = false;
        })?;
        let now = config::update(|c| {
            Ok(c.game_mut(key).map(|g| {
                g.folders_here.clear();
                g.clone()
            }))
        })?;
        if let Some(g) = now {
            self.know(&g);
        }
        Ok(())
    }

    /// The first save on the line the game `key` comes to may be the very one
    /// this device has: another of its version took it along. Then the saves
    /// here go on from that one, and what was played since is no other branch.
    fn take_up(&self, key: &str, place: &Place) -> Result<()> {
        let st = state::game(key);
        let Some(hash) = st.last_synced_hash.filter(|h| !h.is_empty()) else { return Ok(()) };
        let view = self.peek(place)?.usable();
        let heads: Vec<&IndexEntry> = view.head_entries().collect();
        let [head] = heads[..] else { return Ok(()) };
        if head.content_hash != hash || !head.vv.contains(&st.last_synced_vv) {
            return Ok(());
        }
        state::update_game(key, |g| {
            g.last_synced_id = Some(head.id.clone());
            g.last_synced_vv = head.vv.clone();
            g.last_synced_by = head.device_id.clone();
            g.last_synced_knows = view.known(&head.id);
            g.last_synced_device = Some(head.device_name.clone());
        })
        .map(|_| ())
    }

    /// The record of a game new to the cloud says which version began it.
    pub(super) fn began(&self, key: &str, record: &mut v2::GameRecord) {
        let Some(game) = self.game_here(key).filter(|g| g.bind.is_empty()) else { return };
        let me = Who::of(&game);
        let Some(line) = record.lines.iter().find(|l| l.id == library::MAIN_LINE).map(|l| l.path.clone()) else { return };
        let entry = self.entry(&me, me.id(), &line, v2::FOUND);
        whose::put(record, entry);
    }

    /// Whether the record just written for the game `key` came out as another
    /// version's: two devices made it at one moment.
    pub(super) fn is_taken(&self, key: &str, saved: &v2::GameRecord, dir: &str) -> bool {
        let Some(game) = self.game_here(key).filter(|g| g.bind.is_empty()) else { return false };
        let me = Who::of(&game);
        whose::owner_of(&saved.versions, dir).is_some_and(|o| !o.who.is(&me) && o.history != me.id() && whose::kin(&o.who, &me) != Kin::Same)
    }

    /// Note that the line just remembered for the game `key` is its own.
    pub(super) fn note_settled(&self, key: &str) {
        let Some(game) = self.game_here(key) else { return };
        let me = Who::of(&game);
        let settled = Settled { history: me.id(), who: me, told: true, ..Settled::default() };
        let _ = state::update_game(key, |g| {
            if let Some(l) = g.line.as_mut().filter(|l| l.settled.is_none()) {
                l.settled = Some(settled);
            }
        });
        self.forget_stand(key);
    }

    // --------------------------------------------------------------- reading

    /// Tell this version's saves on a line from another's, for everyone who
    /// takes something from it.
    pub(super) fn mark(&self, key: &str, place: &Place, view: &mut LineView) -> Result<()> {
        if view.snapshots.is_empty() {
            return Ok(());
        }
        if self.game_here(key).is_none() {
            // A game that is only in the cloud: as the version whose line it is.
            let known = self.games.lock().unwrap().get(key).is_some_and(|g| g.entry.is_some());
            let version = split_line_key(key).is_none_or(|(_, l)| l.starts_with(library::MAIN_LINE));
            return if known && split_line_key(key).is_none() || !version || place.line.starts_with("solo-") { Ok(()) } else { self.mark_line(place, view) };
        }
        let (history, asks) = match self.stand(key)? {
            Some(stand) => (Some(stand.history), stand.asks),
            None => (self.history_of(key), false),
        };
        match history {
            Some(history) => self.mark_for(key, place, view, &history, asks),
            None => Ok(()),
        }
    }

    /// `asks`: what may be this version's is seen as its own, so there is
    /// something to ask about.
    fn mark_for(&self, key: &str, place: &Place, view: &mut LineView, history: &str, asks: bool) -> Result<()> {
        let Some(game) = self.game_here(key) else { return Ok(()) };
        let mut judged = self.settled(key).map(|s| s.judged).unwrap_or_default();
        let before = judged.clone();
        let mut look_again = false;
        let been = synced_before(key).unwrap_or(true);
        let me = std::cell::OnceCell::new();
        // One that says whose it is, and it isn't this history's name: it may
        // be that of a version that shares it by now.
        for i in 0..view.snapshots.len() {
            let e = &view.snapshots[i];
            if e.joins() {
                view.snapshots[i].foreign = !self.has_come(place, view, e)?;
                continue;
            }
            let mine = match e.owner() {
                Some(o) if o == history => judged.get(&e.id).copied().unwrap_or(true),
                Some(_) if asks && e.version().is_some_and(|w| whose::is_open(&w, me.get_or_init(|| self.who_here(&game)))) => true,
                Some(_) => match judged.get(&e.id) {
                    Some(known) => *known,
                    None => {
                        let is = self.shares_history(e, history, place)?;
                        judged.insert(e.id.clone(), is);
                        // Someone else is there: who goes is looked at with the
                        // next sync. So is what the line's own version calls
                        // its history, now that it says so.
                        look_again |= !is || history.is_empty();
                        is
                    }
                },
                None => judged.get(&e.id).copied().unwrap_or(true),
            };
            view.snapshots[i].foreign = !mine;
        }
        // One an older Ludonimbus put there says nothing: by its files, when
        // it is a newest one, or becomes that with a newer one left out.
        loop {
            let usable = view.usable();
            let Some(id) = usable.head_entries().find(|e| e.owner().is_none() && !judged.contains_key(&e.id)).map(|e| e.id.clone()) else { break };
            let Some(i) = view.snapshots.iter().position(|e| e.id == id) else { break };
            let e = view.snapshots[i].clone();
            let is = match game.bind.is_empty() {
                true => self.fits(&game, me.get_or_init(|| self.who_here(&game)), place, view, &e, been)?,
                false => self.is_of_line(place, view, &e)?,
            };
            // Nothing says whose these files are: they aren't taken, and
            // looked at again when there is more to go by.
            if is.is_none() && game.bind.is_empty() && e.file_count > 0 {
                view.snapshots[i].foreign = true;
                continue;
            }
            let is = is != Some(false);
            judged.insert(id, is);
            view.snapshots[i].foreign = !is;
            look_again |= !is;
        }
        // What a save made before 1.1.2 has in it is looked up along the ones it
        // went on from ([`LineView::known`]), and another version's may be among
        // those. Whose they are is looked at once for each device and program.
        let group = |e: &IndexEntry| (e.device_id.clone(), e.platform.clone());
        let mut said: HashMap<(String, String), Option<bool>> = view.snapshots.iter().filter_map(|e| Some((group(e), Some(*judged.get(&e.id)?)))).collect();
        let at = state::game(key).last_synced_id;
        let from: Vec<&IndexEntry> = view.usable().head_entries().filter(|e| e.knows.is_none()).filter_map(|e| view.get(&e.id)).chain(at.as_deref().and_then(|id| view.get(id))).collect();
        let back = from.into_iter().flat_map(|e| std::iter::successors(Some(e), |x| x.parent.as_deref().and_then(|p| view.get(p))).take(view.snapshots.len()));
        let open: Vec<IndexEntry> = back.filter(|e| e.device_id != self.device_id && e.owner().is_none() && !judged.contains_key(&e.id)).cloned().collect();
        for e in open {
            let is = match said.get(&group(&e)) {
                Some(is) => *is,
                None => {
                    let is = match game.bind.is_empty() {
                        true => self.fits(&game, me.get_or_init(|| self.who_here(&game)), place, view, &e, been)?,
                        false => self.is_of_line(place, view, &e)?,
                    };
                    *said.entry(group(&e)).or_insert(is)
                }
            };
            // Nobody can say: not counted, and looked at again next time.
            judged.extend(is.map(|is| (e.id.clone(), is)));
            if let Some(i) = view.snapshots.iter().position(|x| x.id == e.id) {
                view.snapshots[i].foreign = is != Some(true);
            }
        }
        if !asks {
            self.leave_out_the_apart(key, place, me.get_or_init(|| self.who_here(&game)), view)?;
        }
        judged.retain(|id, _| view.get(id).is_some());
        if judged != before {
            for (id, is) in judged.iter().filter(|(id, is)| !**is && !before.contains_key(*id)) {
                logger::log("cloud", format!("{key}: {id} on {} is another version's ({is})", place.dir()));
            }
            state::update_game(key, |g| {
                if let Some(s) = g.line.as_mut().filter(|l| l.dir() == place.dir()).and_then(|l| l.settled.as_mut()) {
                    s.judged = judged;
                    s.told &= !look_again;
                }
            })?;
        }
        Ok(())
    }

    /// Of the newest saves on a line another version's only counts while the
    /// two sync with each other as the card has it now: this device may not
    /// have heard yet that the user turned that off, or turned it on. The card
    /// is read for a save this device hasn't seen (not again within a minute),
    /// and nothing of it is noted: the next look asks again.
    fn leave_out_the_apart(&self, key: &str, place: &Place, me: &Who, view: &mut LineView) -> Result<()> {
        let st = state::game(key);
        let known = view.clone();
        let has = |e: &IndexEntry| e.device_id == self.device_id || e.joins() || is_here(&st, &known, e);
        let mut comes: BTreeSet<String> = BTreeSet::new();
        loop {
            let usable = view.usable();
            let next = usable.head_entries().filter(|e| !has(e) && !comes.contains(&e.id)).find_map(|e| Some((e.id.clone(), another(e, me)?)));
            let Some((id, them)) = next else { return Ok(()) };
            if self.comes_from(place.dir(), me, &them, &id)? {
                comes.insert(id);
            } else if let Some(e) = view.snapshots.iter_mut().find(|e| e.id == id) {
                e.foreign = true;
            }
        }
    }

    /// Whether the save `id` that the version `them` put on the line in `dir`
    /// comes to the version `me`: both sync on one line as the card has it now,
    /// or a device of this version has that very save, which is this version's
    /// own progress then.
    fn comes_from(&self, dir: &str, me: &Who, them: &Who, id: &str) -> Result<bool> {
        let library = self.library()?;
        let Some((card, _)) = card_at(&library.records, dir) else { return Ok(true) };
        let versions = library::versions(&library.records, card);
        let is = |v: &library::Version, w: &Who| v.is(&w.def, Some(&w.kind), w.mark()) || v.entry.is_some_and(|e| whose::kin(&e.who, w) == Kin::Same);
        let of = |w: &Who| versions.iter().find(|v| is(v, w)).or_else(|| versions.iter().find(|v| w.def.is_empty() && v.kind == Some(w.kind.as_str())));
        let (Some(mine), Some(theirs)) = (of(me), of(them)) else { return Ok(true) };
        if mine.home.zip(theirs.home).is_some_and(|(a, b)| a.line.path == b.line.path) {
            return Ok(true);
        }
        let has_it = |i: &crate::cloud::DeviceInstall| i.synced.as_deref() == Some(id) && i.kind.as_deref() == Some(me.kind.as_str()) && i.program.as_deref().unwrap_or_default() == me.mark();
        Ok(self.list_devices()?.iter().any(|d| d.id != self.device_id && d.installs.iter().any(has_it)))
    }

    /// Whether the save `e`, which its version put on the line at `place` ahead,
    /// counts there: the card says by now that this version syncs there, or
    /// someone there went on over it. Looked at each time while neither is so.
    fn has_come(&self, place: &Place, view: &LineView, e: &IndexEntry) -> Result<bool> {
        if view.snapshots.iter().any(|x| x.id != e.id && !x.is_side() && !x.joins() && x.vv.contains(&e.vv)) {
            return Ok(true);
        }
        let Some(who) = e.version() else { return Ok(false) };
        let library = self.library()?;
        Ok(card_at(&library.records, place.dir()).and_then(|(card, _)| chosen(card, &who)).is_some_and(|c| c.line.as_deref() == Some(place.dir())))
    }

    /// Whether the save `e` on the line at `place` goes by the history
    /// `history` now, whatever name it was given then. Empty: by the one of
    /// the version whose line that is.
    fn shares_history(&self, e: &IndexEntry, history: &str, place: &Place) -> Result<bool> {
        let Some(who) = e.version() else { return Ok(false) };
        let library = self.library()?;
        let Some((card, _)) = card_at(&library.records, place.dir()) else { return Ok(false) };
        let history = match history {
            "" => whose::owner_of(&card.versions, place.dir()).map(|o| o.history.as_str()).unwrap_or_default(),
            known => known,
        };
        Ok(e.owner() == Some(history) || card.versions.iter().any(|v| v.who.is(&who) && v.history == history && v.at.is_none()))
    }

    /// [`Cloud::mark`], for whoever takes the line as its own version keeps
    /// it: a version about to share it, or a conversion.
    fn mark_line(&self, place: &Place, view: &mut LineView) -> Result<()> {
        if self.access()? == Access::Legacy {
            return Ok(());
        }
        let library = self.library()?;
        let card = card_at(&library.records, place.dir());
        let owner = card.and_then(|(card, _)| whose::owner_of(&card.versions, place.dir())).map(|o| o.history.clone());
        // Without one it is a version's whose devices can't say so yet, or
        // didn't since the other went: not one that has gone, or keeps
        // another format.
        let gone = |e: &IndexEntry, o: &str| {
            let is_there = |v: &VersionAt, line: &v2::Line| v.line == line.path || v.at.as_ref() == Some(&line.path);
            card.is_some_and(|(card, line)| e.format().is_some_and(|f| f != line.format) || card.versions.iter().any(|v| v.history == o && !is_there(v, line)))
        };
        for i in 0..view.snapshots.len() {
            let e = view.snapshots[i].clone();
            view.snapshots[i].foreign = match (e.owner(), &owner) {
                _ if e.joins() => !self.has_come(place, view, &e)?,
                (Some(o), Some(owner)) => o != owner && !self.shares_history(&e, owner, place)?,
                (Some(o), None) => gone(&e, o),
                _ => false,
            };
        }
        let mut asked: BTreeSet<String> = BTreeSet::new();
        loop {
            let usable = view.usable();
            let Some(e) = usable.head_entries().find(|e| e.owner().is_none() && !asked.contains(&e.id)).cloned() else { break };
            asked.insert(e.id.clone());
            let theirs = self.is_of_line(place, view, &e)? == Some(false);
            if let Some(x) = view.snapshots.iter_mut().find(|x| x.id == e.id) {
                x.foreign = theirs;
            }
        }
        Ok(())
    }

    /// The version whose line that is, where its card says so.
    pub(crate) fn whose_line(&self, at: &LineSpot) -> Option<Who> {
        let library = self.library().ok()?;
        let (card, line) = card_at(&library.records, at.path())?;
        whose::owner_of(&card.versions, &line.path).map(|v| v.who.clone())
    }

    /// A line as the version whose line it is has it: what another version
    /// takes when it shares that line.
    pub fn peek_line(&self, place: &Place) -> Result<LineView> {
        let mut view = self.peek(place)?;
        self.mark_line(place, &mut view)?;
        Ok(view.usable())
    }

    /// For a version that reads the line through bindings: whether `e` is of
    /// the version whose line it is.
    fn is_of_line(&self, place: &Place, view: &LineView, e: &IndexEntry) -> Result<Option<bool>> {
        let library = self.library()?;
        let Some((card, line)) = card_at(&library.records, place.dir()) else { return Ok(None) };
        if format_of(e).is_some_and(|f| f != line.format) {
            return Ok(Some(false));
        }
        let owner = whose::owner_of(&card.versions, place.dir()).filter(|o| !o.who.places.is_empty());
        // Of the devices that are still there nobody can say whose line it is:
        // what a version left behind that is on another by now isn't theirs.
        let left = |v: &&VersionAt| v.line != place.dir() && v.at.as_deref() != Some(place.dir()) && v.was.iter().any(|w| w.line == place.dir());
        let gone: Vec<&VersionAt> = card.versions.iter().filter(left).filter(|_| owner.is_none()).collect();
        if owner.is_none() && gone.is_empty() {
            return Ok(None);
        }
        let paths: Vec<String> = saves::manifest(&self.store, place, view, &e.id)?.files.into_iter().map(|f| f.path).collect();
        let within = |who: &Who, p: &String| who.places.iter().any(|b| crate::bind::is_within(b, p));
        Ok(match owner {
            _ if paths.is_empty() => None,
            Some(owner) => Some(paths.iter().any(|p| within(&owner.who, p))),
            None => gone.iter().any(|v| paths.iter().all(|p| within(&v.who, p))).then_some(false),
        })
    }

    /// The game a line key ([`line_key`]) names a version's saves of: what a
    /// conversion takes its source from. By what the card says that version
    /// is; the details in the cloud may be another's that had the same name.
    pub fn version_def(&self, key: &str) -> Result<Option<CloudGame>> {
        let Some((game, want)) = split_line_key(key) else { return Ok(None) };
        let library = self.library()?;
        let Some((card, line)) = library::resolve(&library.records, game).and_then(|c| Some((c, c.lines.iter().find(|l| l.id == want)?))) else { return Ok(None) };
        let who = whose::owner_of(&card.versions, &line.path).map_or_else(|| Who::of_line(line), |v| v.who.clone());
        let record = record_at(&library.records, &line.path).map_or(card.id.as_str(), |r| r.id.as_str());
        let details = self.game_def(record)?.filter(|c| upgrade::line_format(c) == who.format);
        let said = || {
            let saves = who.def.strip_prefix("nx:").map(|title| vec![format!("{{nxsave-{}}}/**", title.to_lowercase())]).unwrap_or_default();
            let adapter = who.format.strip_prefix("adapter:").map(str::to_string);
            CloudGame::from(&GameEntry { name: card.name.clone(), saves, adapter, ..GameEntry::default() })
        };
        Ok(Some(CloudGame { key: key.to_string(), ..details.unwrap_or_else(said) }))
    }

    /// Refuse the save `id` for the game `key` when it is another version's:
    /// one the user picked in the history.
    pub(crate) fn check_own(&self, key: &str, place: &Place, view: &LineView, id: &str) -> Result<()> {
        let Some(game) = self.game_here(key).filter(|g| g.bind.is_empty()) else { return Ok(()) };
        let Some(e) = view.get(id) else { return Ok(()) };
        let me = self.who_here(&game);
        let theirs = match e.owner() {
            _ if e.joins() => !self.has_come(place, view, e)?,
            Some(o) if self.history_of(key).as_deref() == Some(o) => false,
            // Where nothing says whose it is the user does.
            _ => self.fits(&game, &me, place, view, e, synced_before(key).unwrap_or(true))?.is_some_and(|fits| !fits || e.foreign),
        };
        if theirs {
            bail!(crate::tr!(
                "这一份是另一个版本（{}）的存档，格式和这里的不一样，没有写入。要把进度用过来，用「存档转换」",
                "This save is another version's ({}), in another format than the ones here, so nothing was written. To bring its progress over, use \"Save conversion\"",
                crate::elsewhere::platform_name(&e.platform)
            ));
        }
        Ok(())
    }

    /// What other devices of the version `key` put on the line at `place`,
    /// another version's or nobody's, that isn't here: they hadn't heard that
    /// it syncs elsewhere. The line with those saves alone.
    pub(crate) fn left_there(&self, key: &str, place: &Place) -> Result<LineView> {
        let (mut view, known) = (self.peek(place)?, state::game(key).last_synced_vv);
        let (Some(game), Ok(library)) = (self.game_here(key), self.library()) else { return Ok(LineView::default()) };
        let me = self.who_here(&game);
        let has_been = |v: &VersionAt| v.was.iter().any(|w| w.line == place.dir()) && whose::kin(&v.who, &me) == Kin::Same;
        if !card_at(&library.records, place.dir()).is_some_and(|(card, _)| card.versions.iter().any(has_been)) {
            return Ok(LineView::default());
        }
        let devices: BTreeSet<&String> = view.snapshots.iter().map(|e| &e.device_id).filter(|d| **d != self.device_id).collect();
        let mut ours = BTreeSet::new();
        // Of each its newest: one read for each device whose saves don't say.
        for e in devices.into_iter().filter_map(|d| newest_of(&view, d)).filter(|e| !known.contains(&e.vv)) {
            if self.fits(&game, &me, place, &view, e, true)? == Some(true) {
                ours.insert(e.id.clone());
            }
        }
        view.snapshots.iter_mut().for_each(|e| e.foreign = !ours.contains(&e.id));
        Ok(view.usable())
    }

    /// What a save of `game` says that goes ahead to the line at `place`, where
    /// this version doesn't sync yet.
    pub(crate) fn labels_ahead(&self, game: &GameEntry, place: &Place, from: v2::Joins) -> Result<Vec<(&'static str, serde_json::Value)>> {
        let who = self.who_here(&GameEntry { bind: Vec::new(), ..game.clone() });
        let library = self.library()?;
        let at = card_at(&library.records, place.dir());
        let format = at.map(|(_, l)| l.format.clone()).unwrap_or_else(|| who.format.clone());
        // The history it comes from goes by the name the card has for it.
        let history = match at.map(|(card, _)| whose::listed(&card.versions, &who)) {
            Some(Listed::One(v)) if !v.history.is_empty() => v.history.clone(),
            _ => who.id(),
        };
        Ok(vec![(v2::FORMAT, format.into()), (v2::OWNER, history.into()), (v2::JOINS, serde_json::to_value(from)?), (v2::VERSION, serde_json::to_value(&who)?)])
    }

    /// What a save of the game `key` says about itself as it goes up to the
    /// line at `place`.
    pub(crate) fn labels(&self, key: &str, place: &Place) -> Vec<(&'static str, serde_json::Value)> {
        let mut out = Vec::new();
        let Some(game) = self.games.lock().unwrap().get(key).and_then(|g| g.entry.clone()) else { return out };
        // To the line of its own, before the game goes back there
        // ([`crate::sync::put_ahead`]): as it is, and its own version's.
        let elsewhere = state::game(key).line.is_some_and(|l| !l.dirs.iter().any(|d| d == place.dir()));
        let who = self.who_here(&GameEntry { bind: Vec::new(), ..game.clone() });
        if let Some(library) = elsewhere.then(|| self.library().ok()).flatten() {
            if let Some((card, line)) = card_at(&library.records, place.dir()).filter(|(card, line)| is_line_of(card, line, &who)) {
                let history = whose::owner_of(&card.versions, &line.path).map(|o| o.history.clone()).filter(|h| !h.is_empty()).unwrap_or_else(|| who.id());
                out.extend([(v2::FORMAT, who.format.clone().into()), (v2::OWNER, history.into())]);
                out.extend(serde_json::to_value(&who).ok().map(|w| (v2::VERSION, w)));
                return out;
            }
        }
        let who = self.who_here(&game);
        let format = match game.bind.is_empty() {
            true => Some(who.format.clone()),
            false => self.settled(key).map(|s| s.format).filter(|f| !f.is_empty()),
        };
        out.extend(format.map(|f| (v2::FORMAT, f.into())));
        out.extend(serde_json::to_value(&who).ok().map(|w| (v2::VERSION, w)));
        out.extend(self.history_of(key).filter(|h| !h.is_empty()).map(|h| (v2::OWNER, h.into())));
        out
    }
}

fn new_place(record: &str, folders: &[String]) -> Place {
    let folders = if folders.is_empty() { vec![record.to_string()] } else { folders.to_vec() };
    Place { game: record.to_string(), line: library::MAIN_LINE.to_string(), folders, dirs: vec![v2::line_dir(record, library::MAIN_LINE)] }
}

fn newest_of<'a>(view: &'a LineView, device: &str) -> Option<&'a IndexEntry> {
    view.snapshots.iter().filter(|e| !e.is_side() && !e.joins() && e.device_id == device).max_by(|a, b| a.created_at.cmp(&b.created_at))
}

/// How many saves of a device tell what its program writes.
const LOOK_BACK: usize = 3;

/// The files of `now` (path and hash) that are new or other than in `before`,
/// and whether they are new.
fn changed<'a>(before: &[v2::FileRef], now: impl Iterator<Item = (&'a str, &'a str)>) -> Vec<(String, bool)> {
    let old = |path: &str| before.iter().find(|f| f.path.eq_ignore_ascii_case(path));
    now.filter_map(|(path, hash)| match old(path) {
        Some(f) if f.hash == hash => None,
        was => Some((path.to_string(), was.is_none())),
    })
    .collect()
}

/// The version that made `e`, where that is the one whose history it goes by.
fn by_itself(e: &IndexEntry) -> Option<Who> {
    e.version().filter(|w| e.owner() == Some(w.id().as_str()))
}

/// The version that made `e`, when that is known to be another than `me`. An
/// older Ludonimbus, and a Switch, say no more than the kind of install.
fn another(e: &IndexEntry, me: &Who) -> Option<Who> {
    match e.version() {
        Some(who) => Some(who).filter(|w| whose::kin(w, me) != Kin::Same),
        None => kind_of(&e.platform).filter(|k| *k != me.kind && me.kind != "pc").map(|kind| Who { kind, format: format_of(e).unwrap_or_default(), ..Who::default() }),
    }
}

/// The format of a save an older Ludonimbus made, by what it ran on.
fn format_of(e: &IndexEntry) -> Option<String> {
    e.format().map(str::to_string).or_else(|| crate::sync::scope_of_platform(&e.platform).map(|s| upgrade::format_of_scope(&s)))
}

/// The kind of install a save says it was made on ([`crate::sync::platform`]).
fn kind_of(platform: &str) -> Option<String> {
    match platform.split_once(':') {
        Some(("pc", store)) => Some(store.to_string()),
        Some(("emu" | "recomp", _)) => Some(platform.to_string()),
        Some(("console", console)) => Some(console.to_string()),
        _ => None,
    }
}

/// Whether the device that made `e` may have the version `me`: an older
/// Ludonimbus says `pc` for every store it can't tell.
fn may_be(e: &IndexEntry, me: &Who) -> bool {
    if let Some(who) = e.version() {
        return whose::kin(&who, me) == Kin::Same;
    }
    match kind_of(&e.platform) {
        Some(kind) => kind == me.kind || me.kind == "pc",
        None => !matches!(me.kind.as_str(), "steam" | "xbox"),
    }
}

/// Whether `line` of `card` is the version `me`'s own.
fn is_line_of(card: &v2::GameRecord, line: &v2::Line, me: &Who) -> bool {
    let whose = whose::owner_of(&card.versions, &line.path).map_or_else(|| whose::kin(&Who::of_line(line), me), |o| whose::kin(&o.who, me));
    whose == Kin::Same
}
