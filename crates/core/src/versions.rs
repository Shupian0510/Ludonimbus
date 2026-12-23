//! Which versions of a game sync with each other: the switches of the game
//! page's 「同步」 row ([`row`], [`turn`]).
//!
//! A *version* is the installs of one kind that keep the same save files, on
//! every device ([`library::Version`](crate::cloud::library::Version)): the
//! one from Steam, the one in Ryujinx, a player's saves on the Switch. Its
//! devices sync with each other on the version's own save line. Two versions
//! sync with each other while both are on one line; the one whose line it
//! isn't reads it through bindings ([`crate::join`]).
//!
//! **What is on without asking.**
//!
//! | | |
//! |---|---|
//! | the same version on two devices | on |
//! | versions the app's rules say keep the same files: one Switch title on the console and in its emulators, the two platforms of a cross-platform rule | on, from the first sync of the one that comes second ([`crate::join::auto`]; the setting [`AppConfig::cross_sync`](crate::config::AppConfig::cross_sync)) |
//! | another version with saves of the same kind (another store's) | off; it can be turned on where the files fit |
//! | versions whose saves a rule converts (Stardew Valley on a PC and on the Switch) | off; it can be turned on once saves were converted between the two by hand ([`Block::Convert`]), and every sync converts them from then on ([`crate::converted`]) |
//! | versions with saves of two formats no rule knows | never ([`Block::Format`]) |
//! | the version from Steam while Steam Cloud keeps its saves ([`GameEntry::backup_only`]) | off, and can't be turned on before Ludonimbus syncs it: nothing is written into those saves, so the other version's progress would never get there |
//!
//! Versions that synced on lines of their own before there was this default
//! stay there until the user turns them on.
//!
//! **A switch is the game's, not the device's.** [`turn`] notes on the
//! game's card which line a version syncs on from here on
//! ([`SyncChoice`]), and every device that has the version goes there at
//! its next sync ([`learn`], [`follow`]). A device that doesn't sync the
//! game with the others at all keeps a line of its own
//! ([`sync::use_line`]); that is its own switch.
//!
//! **Nothing is replaced unasked.** On the line it comes to a version has
//! synced nothing yet: the same saves are simply in step, an older version
//! of that line here is replaced by its newest, and different progress is
//! the conflict the user settles as ever, on the device where the switch
//! was turned. The other devices of the version don't ask that again: one
//! whose saves are no further than that device's were when it went over
//! ([`SyncChoice::from`]) takes what the line has; one that played on since
//! is asked. Turned off, a version goes back to the line of its own and
//! continues it with the saves it has ([`SyncChoice::left`]).

use crate::bind::{self, Bind};
use crate::cloud::v2::{LineAt, LineBind, SyncChoice, Who};
use crate::cloud::{self, library, upgrade, whose, CardVersion, Cloud, CloudGame, DeviceInstall, LineSpot};
use crate::config::{AppConfig, GameEntry};
use crate::crosssaves;
use crate::join::{self, Fit, Never, Suggestion};
use crate::snapshot::{self, Trigger};
use crate::state::{self, GameState};
#[cfg(doc)]
use crate::sync::LineChoice;
use crate::sync::{self, Ctx, Gate, LineKind, May, Outcome, Resolution, Skip};
use crate::{adapters, converted, logger, pause, savelib};
use anyhow::{bail, Context, Result};
use chrono::{DateTime, Utc};
use serde::Serialize;
use ts_rs::TS;

fn log(msg: impl AsRef<str>) {
    logger::log("versions", msg);
}

// ---------------------------------------------------------- one game's place

/// A game of this device among the versions on its card.
struct Here<'a> {
    cloud: &'a Cloud,
    game: &'a GameEntry,
    versions: Vec<CardVersion>,
    /// This game's version among them. None while the cloud has nothing of
    /// it.
    me: Option<usize>,
    /// The line it follows now, when that is one the versions sync on.
    line: Option<LineSpot>,
}

/// Where a game goes: the record to belong to, the line to ask for there and
/// the folders it reads that line through (none for its own).
struct Way {
    record: Option<String>,
    line: String,
    bind: Vec<Bind>,
}

impl<'a> Here<'a> {
    fn look(cloud: &'a Cloud, game: &'a GameEntry) -> Result<Here<'a>> {
        let versions = cloud.versions(&game.key)?;
        let path = cloud.line_path(&game.key)?;
        let line = path.as_deref().and_then(|p| versions.iter().flat_map(|v| v.own.iter().chain(&v.home)).find(|at| at.reads(p))).cloned();
        // The version whose line it follows as it is, whatever the user
        // changed since about where its saves are; else what it is says.
        let owner = line.as_ref().filter(|_| game.bind.is_empty()).and_then(|at| versions.iter().position(|v| !v.player && v.owns(at)));
        let who = cloud.who_here(&GameEntry { bind: Vec::new(), ..game.clone() });
        // Two versions may be on the line as they are: then the card says
        // which it is.
        let listed = versions.iter().position(|v| v.entry.is_some() && v.is(&who.def, Some(&who.kind), who.mark()));
        let is = |v: &CardVersion| v.entry.as_ref().is_some_and(|e| whose::kin(&e.who, &who) == whose::Kin::Same);
        let like = || versions.iter().position(|v| is(v) && line.as_ref().is_some_and(|at| v.is_on(at)));
        let me = listed.or_else(like).or(owner).or_else(|| versions.iter().position(|v| v.is(&who.def, Some(&who.kind), who.mark())));
        Ok(Here { cloud, game, versions, me, line })
    }

    fn key(&self) -> &str {
        &self.game.key
    }

    /// It is on another version's line, until one of the two can go.
    fn is_guest(&self) -> bool {
        self.game.bind.is_empty() && self.me().is_some_and(CardVersion::is_guest)
    }

    /// The two are on one line and don't sync with each other.
    fn is_mixed_with(&self, t: &CardVersion) -> bool {
        let there = || t.entry.as_ref().and_then(|e| e.at.as_deref()).zip(self.line.as_ref()).is_some_and(|(at, here)| here.reads(at));
        self.is_guest() || (t.is_guest() && there())
    }

    /// One of the two is on the other's line, and the user is asked whether
    /// they are one version: which of them.
    fn asks_about<'b>(&'b self, t: &'b CardVersion) -> Option<&'b CardVersion> {
        match self.asks() {
            Some(me) => Some(me).filter(|_| !t.asks() && self.line.as_ref().is_some_and(|at| t.is_on(at))),
            None => Some(t).filter(|t| self.is_asked(t)),
        }
    }

    /// The version `v` is on the line here, and the user is asked whether it
    /// belongs there.
    fn is_asked(&self, v: &CardVersion) -> bool {
        v.asks() && v.entry.as_ref().and_then(|e| e.at.as_deref()).zip(self.line.as_ref()).is_some_and(|(at, line)| line.reads(at))
    }

    /// This version, where the user is asked about it.
    fn asks(&self) -> Option<&CardVersion> {
        self.me().filter(|v| self.is_asked(v))
    }

    fn me(&self) -> Option<&CardVersion> {
        self.me.map(|i| &self.versions[i])
    }

    /// How the card names this version.
    fn who(&self) -> Named {
        let who = Who::of(&GameEntry { bind: Vec::new(), ..self.game.clone() });
        match self.me() {
            Some(v) => (v.def.clone(), v.kind.clone().or(Some(who.kind)), v.program.clone()),
            None => (who.def.clone(), Some(who.kind.clone()), who.mark().to_string()),
        }
    }

    /// The versions on the line `at` besides this one; not the players of a
    /// Switch, whose saves are on their own lines always.
    fn others_on<'b>(&'b self, at: &'b LineSpot) -> impl Iterator<Item = &'b CardVersion> {
        self.versions.iter().enumerate().filter(move |(i, v)| Some(*i) != self.me && !v.player && v.is_on(at)).map(|(_, v)| v)
    }

    /// The line this version's devices sync on: the one set for it, else its
    /// own ([`CardVersion::home`]).
    fn home(&self) -> Option<&LineSpot> {
        self.me().and_then(|v| v.home.as_ref())
    }

    /// The line in `dir` as the versions of the card have it.
    fn spot(&self, dir: &str) -> Option<&LineSpot> {
        self.versions.iter().flat_map(|v| v.own.iter().chain(&v.home)).find(|at| at.path() == dir)
    }

    /// What is here goes to the line at `to` before the card says that this
    /// version goes there ([`sync::put_ahead`]).
    fn go_ahead(&self, ctx: &Ctx, to: Option<&LineSpot>, way: &Way, left: Option<String>, may: May) -> Result<Option<(String, bool)>> {
        let (Some(to), Some(at)) = (to, &self.line) else { return Ok(None) };
        let how = match self.me().is_some_and(|v| v.owns(to)) {
            true => sync::Ahead::Home(left),
            false => sync::leaving(self.cloud, self.game, &at.place)?,
        };
        let there = GameEntry { record: way.record.clone(), line: Some(way.line.clone()), bind: way.bind.clone(), ..self.game.clone() };
        sync::put_ahead(ctx, self.cloud, &there, &to.place, how, may)
    }

    /// What still waits for the line it is about to leave goes up there: on
    /// another version's not as its newest any more.
    fn flush(&self) -> Result<()> {
        let theirs = self.line.as_ref().is_some_and(|at| !self.me().is_some_and(|v| v.owns(at)));
        sync::flush_queue(self.cloud, self.game, theirs)
    }

    /// Where this device is on the line it follows.
    fn at(&self) -> Option<LineAt> {
        let st = state::game(self.key());
        let path = self.line.as_ref()?.path().to_string();
        let knows = (!st.last_synced_by.is_empty()).then_some(st.last_synced_knows);
        Some(LineAt { path, id: st.last_synced_id?, vv: st.last_synced_vv, knows })
    }

    /// The choice on the card this device hasn't gone by yet.
    fn waiting(&self, st: &GameState) -> Option<&SyncChoice> {
        self.me().and_then(|v| v.choice.as_ref()).filter(|c| st.choice_at != Some(c.at))
    }

    /// Whether this device is where the card has this version.
    fn is_home(&self) -> bool {
        match (self.home(), &self.line) {
            (Some(home), Some(at)) => home.path() == at.path(),
            // A line of its own begins with the next upload, unless it is on
            // another version's as it is.
            (None, at) => self.game.bind.is_empty() && !at.as_ref().is_some_and(|at| self.versions.iter().enumerate().any(|(i, v)| Some(i) != self.me && v.owns(at))),
            (Some(_), None) => false,
        }
    }

    /// The way to the line of its own version: the one the cloud has, else
    /// one that begins with its next upload. That is the record named like
    /// the game's key, as for any new game, unless another version has that
    /// name by now.
    fn own_way(&self) -> Result<Way> {
        let record = match self.me().and_then(|v| v.own.as_ref()) {
            Some(own) => Some(own.record.clone()),
            None if self.cloud.has_record(self.key())? => Some(self.cloud.begin_own(self.game)?),
            None => None,
        };
        Ok(Way { record, line: library::MAIN_LINE.to_string(), bind: Vec::new() })
    }

    /// It is on another version's line as it is: no bindings.
    fn is_as_it_is(&self) -> bool {
        self.game.bind.is_empty() && self.line.as_ref().is_some_and(|l| self.versions.iter().enumerate().any(|(i, v)| Some(i) != self.me && v.owns(l)))
    }

    /// [`Here::is_as_it_is`]: it goes to its own line from there with
    /// everything it knows and what waits for the cloud, as a version that
    /// leaves a line does ([`Cloud::settle_version`]). Returns whether that is
    /// so.
    fn goes_as_it_is(&self, at: Option<DateTime<Utc>>) -> Result<bool> {
        if !self.is_as_it_is() {
            return Ok(false);
        }
        if self.me().is_none_or(|v| v.own.is_none()) {
            self.cloud.begin_own(self.game)?;
        }
        state::update_game(self.key(), |g| {
            g.choice_at = at.or(g.choice_at);
            g.to_follow = None;
        })?;
        self.cloud.unsettle(self.key())?;
        Ok(true)
    }

    /// How this version takes part in the line `at`. Its saves are looked at
    /// as its own: it may share another line now.
    fn fit(&self, at: &LineSpot) -> Result<std::result::Result<Suggestion, Never>> {
        join::fitting(self.cloud, &GameEntry { bind: Vec::new(), ..self.game.clone() }, at)
    }

    /// Why this game and the version `t` can't be turned on for each other,
    /// with this one on the line `mine` ([`pairing`]).
    fn blocked(&self, t: &CardVersion, mine: &LineSpot) -> Result<Option<Block>> {
        if self.is_mixed_with(t) {
            return Ok(Some(Block::Mixed));
        }
        let Some((a, b)) = (match pairing(self.game, t, mine) {
            Ok(converted) => converted,
            Err(block) => return Ok(Some(block)),
        }) else {
            return Ok(None);
        };
        let lines: Vec<&LineSpot> = [Some(mine), t.home.as_ref(), t.own.as_ref(), self.me().and_then(|v| v.own.as_ref())].into_iter().flatten().collect();
        let mut seen = std::collections::HashSet::new();
        let lines: Vec<&LineSpot> = lines.into_iter().filter(|at| seen.insert(at.path())).collect();
        let done = converted::by_hand(self.cloud, self.game, &lines, (&a, &b))?;
        Ok((!done).then_some(Block::Convert))
    }

    /// The two are turned on for each other, so saves were converted between
    /// them by hand: the card says it from here on, for every device.
    fn note_by_hand(&self, t: &CardVersion, mine: &LineSpot) {
        let Ok(Some((a, b))) = pairing(self.game, t, mine) else { return };
        if let Err(e) = self.cloud.note_by_hand(&[self.key()], &a, &b) {
            log(format!("{}: could not note on its card that its saves were converted: {e:#}", self.key()));
        }
    }

    /// Whether the saves here can be converted for the line of `s`, where
    /// they have to be ([`converted::try_out`]).
    fn try_out(&self, s: &Suggestion) -> Result<()> {
        converted::try_out(&GameEntry { bind: s.binds.clone(), ..self.game.clone() })
    }

    fn line_bind(&self, map: &[Bind]) -> LineBind {
        let (def, kind, program) = self.who();
        LineBind { def, kind, program: Some(program).filter(|p| !p.is_empty()), map: map.to_vec(), extra: Default::default() }
    }
}

impl From<&Suggestion> for Way {
    fn from(s: &Suggestion) -> Way {
        Way { record: Some(s.record.clone()), line: s.line.clone(), bind: s.binds.clone() }
    }
}

/// The game follows another line from here on, where it has synced nothing
/// yet. The line it leaves stays as it is. `at`: the choice on the card it
/// goes by ([`SyncChoice::at`]).
fn go(cloud: &Cloud, key: &str, way: Way, at: Option<DateTime<Utc>>, declined: impl FnOnce(&mut Vec<String>)) -> Result<GameEntry> {
    let line = way.line.clone();
    let entry = sync::start_over_at(key, |g| {
        g.record = way.record;
        g.bind = way.bind;
        // Chosen: the device's default (a line of its own) doesn't apply.
        g.line = Some(way.line);
        declined(&mut g.declined);
    })?;
    state::update_game(key, |g| {
        g.choice_at = at.or(g.choice_at);
        g.to_follow = None;
    })?;
    cloud.know(&entry);
    cloud.follow(key, &line);
    if !bind::converts(&entry.bind) {
        converted::forget(key);
    }
    Ok(entry)
}

/// How a card names a version: its files, its kind of install and, where only
/// that tells it from another, its program.
type Named = (String, Option<String>, String);

fn choice(version: Named, line: Option<&str>, from: Option<LineAt>, left: Option<String>) -> SyncChoice {
    let (def, kind, program) = version;
    // Who set it and when is put in as it is written ([`Cloud::set_sync`]).
    SyncChoice { def, kind, program, line: line.map(str::to_string), from, left, by: String::new(), at: Utc::now(), extra: Default::default() }
}

fn named(v: &CardVersion) -> Named {
    (v.def.clone(), v.kind.clone(), v.program.clone())
}

/// `choice` for every name the version goes by.
fn for_all(v: Option<&CardVersion>, choice: SyncChoice) -> Vec<SyncChoice> {
    let also = v.iter().flat_map(|v| &v.also).map(|w| SyncChoice { def: w.def.clone(), kind: Some(w.kind.clone()), program: w.mark().to_string(), ..choice.clone() }).collect::<Vec<_>>();
    std::iter::once(choice).chain(also).collect()
}

/// The newest version of a line, when there is one.
fn newest(cloud: &Cloud, at: &LineSpot) -> Result<Option<String>> {
    Ok(cloud.peek_line(&at.place)?.head().map(|h| h.id.clone()))
}

// ---------------------------------------------------------------- the switch

/// Turn syncing with the version `id` ([`SyncVersion::id`]) on or off, for
/// this game on every device. What waits for the cloud is uploaded first;
/// when that can't be done now, nothing changes.
///
/// On, the two are on one line from here on: the other version's, which this
/// one and those it syncs with already go over to. Unless this one shares
/// the line of a player of a Switch, where the player's saves always go:
/// then the other version comes there, with its next sync.
///
/// Off, the version that isn't on its own line goes back to it. When that is
/// this one, those it still syncs with come along.
pub fn turn(ctx: &Ctx, game: &GameEntry, id: &str, on: bool) -> Result<Outcome> {
    if pause::is_paused() {
        return Err(pause::Paused.into());
    }
    let key = game.key.as_str();
    let _lock = sync::lock_game(key, &Gate::default())?;
    let cloud = ctx.cloud()?;
    cloud.writable()?;
    cloud.forget_records();
    let game = &sync::fresh(ctx, game);
    if cloud::is_device_line(&cloud.following(key)) {
        bail!(crate::tr!("先打开这台设备的同步", "Turn on syncing for this device first"));
    }
    let h = Here::look(cloud, game)?;
    // The card knows no version of theirs yet: the answer is about the line.
    if let (OLDER, true, Some(v), Some(mine)) = (id, on, h.asks(), &h.line) {
        return is_same(ctx, &h, v, mine);
    }
    let Some(t) = h.versions.iter().find(|v| id_of(v) == id).cloned() else {
        bail!(crate::tr!("云端没有这个版本了", "The cloud doesn't have this version any more"));
    };
    let out = match on {
        true => turn_on(ctx, &h, &t)?,
        false => turn_off(ctx, &h, &t)?,
    };
    // Another game of this device may be one of those versions.
    if let Err(e) = learn(&ctx.cfg, cloud) {
        log(format!("{key}: reading the cards again failed: {e:#}"));
    }
    Ok(out)
}

/// 「现在就分开」: the version leaves the line it shares with another's saves
/// without waiting for the devices that can't yet. What those have comes along
/// once they are updated.
pub fn separate(ctx: &Ctx, game: &GameEntry) -> Result<Outcome> {
    if pause::is_paused() {
        return Err(pause::Paused.into());
    }
    let _lock = sync::lock_game(&game.key, &Gate::default())?;
    let cloud = ctx.cloud()?;
    cloud.writable()?;
    cloud.forget_records();
    let game = &sync::fresh(ctx, game);
    let h = Here::look(cloud, game)?;
    let (true, Some(at)) = (h.is_guest() || h.me().is_some_and(CardVersion::asks), &h.line) else {
        bail!(crate::tr!("这里没有和别的版本混在一起", "This isn't together with another version"));
    };
    cloud.set_sync(&at.place.game, &for_all(h.me(), choice(h.who(), None, None, None)), &[])?;
    cloud.know(game);
    sync::sync(ctx, game, Resolution::Auto, Trigger::SyncNow)
}

/// 「是同一个版本」: `v` keeps the same files as the others on the line `mine`,
/// where they have synced with each other all along.
fn is_same(ctx: &Ctx, h: &Here, v: &CardVersion, mine: &LineSpot) -> Result<Outcome> {
    h.cloud.set_sync(&mine.place.game, &for_all(Some(v), choice(named(v), Some(mine.path()), None, None)), &[])?;
    h.cloud.unsettle(h.key())?;
    log(format!("{}: {} is the version of the line {}, says the user", h.key(), id_of(v), mine.path()));
    sync::sync(ctx, h.game, Resolution::Auto, Trigger::SyncNow)
}

fn turn_on(ctx: &Ctx, h: &Here, t: &CardVersion) -> Result<Outcome> {
    if h.is_mixed_with(t) {
        bail!(Block::Mixed.text(t));
    }
    let in_step = |h: &Here| sync::sync(ctx, h.game, Resolution::Auto, Trigger::SyncNow);
    if let (Some(v), Some(mine)) = (h.asks_about(t), &h.line) {
        return is_same(ctx, h, v, mine);
    }
    if let (Some(at), Some(mine)) = (&t.home, &h.line) {
        if at.path() == mine.path() {
            return in_step(h);
        }
    }
    if h.game.backup_only() {
        bail!(crate::tr!(
            "Steam 云在同步这个版本的存档，Ludonimbus 只备份。先在 Steam 卡片上选「同步」",
            "Steam Cloud syncs this version's saves, and Ludonimbus only backs them up. Choose \"Sync\" on its Steam card first"
        ));
    }
    if let Some(n) = h.versions.iter().position(|v| id_of(v) == id_of(t)) {
        if kept_by_steam(&installs(ctx, h)?, n) {
            bail!(Block::SteamCloud.text(t));
        }
    }
    if let Some(at) = h.line.as_ref().or(t.home.as_ref()) {
        if let Some(block) = h.blocked(t, at)? {
            bail!(block.text(t));
        }
        h.note_by_hand(t, at);
    }
    // A Switch knows only its player's line: whoever shares it stays there.
    let stays = h.line.as_ref().is_some_and(LineSpot::is_player) && !t.home.as_ref().is_some_and(LineSpot::is_player);
    if let Some(at) = t.home.as_ref().filter(|_| !stays) {
        match h.fit(at)? {
            Ok(s) if s.fit == Fit::Ready && !s.binds.is_empty() => {
                h.try_out(&s).with_context(|| crate::tr!("这里的存档转换不了，没有打开", "The saves here can't be converted, so this wasn't turned on"))?;
                return share(ctx, h, &s);
            }
            Ok(s) => match join::which_folder(h.game).filter(|_| s.fit == Fit::NeedsSaves) {
                Some(which) => return Err(which),
                None => bail!(no_fit(s.fit, t)),
            },
            // Nothing there yet: that version can come here.
            Err(Never::Empty) if h.line.is_some() => {}
            Err(why) => bail!(never(why, t)),
        }
    }
    let Some(mine) = &h.line else {
        bail!(crate::tr!("先在这台设备上同步一次", "Sync the game on this device once first"));
    };
    let mut choices = Vec::new();
    for v in std::iter::once(t).chain(t.home.iter().flat_map(|at| h.others_on(at)).filter(|v| id_of(v) != id_of(t))) {
        let left = match (&v.own, &v.home) {
            (Some(own), Some(home)) if own.path() == home.path() => newest(h.cloud, own)?,
            _ => v.choice.as_ref().and_then(|c| c.left.clone()),
        };
        choices.push(choice(named(v), Some(mine.path()), None, left));
    }
    h.cloud.set_sync(&mine.place.game, &choices, &[])?;
    log(format!("{}: {} syncs on {} from here on", h.key(), id_of(t), mine.path()));
    in_step(h)
}

fn turn_off(ctx: &Ctx, h: &Here, t: &CardVersion) -> Result<Outcome> {
    // Not synced here yet: the line its first sync would go to.
    let there = h.line.as_ref().or_else(|| join::target(&ctx.cfg, h.game, &h.versions, h.me()));
    let Some(mine) = there.filter(|at| t.is_on(at)) else {
        return sync::sync(ctx, h.game, Resolution::Auto, Trigger::SyncNow);
    };
    if t.player || t.owns(mine) {
        let with: Vec<CardVersion> = h.others_on(mine).filter(|v| id_of(v) != id_of(t)).cloned().collect();
        return part(ctx, h, Some(mine), &with);
    }
    let left = t.choice.as_ref().and_then(|c| c.left.clone());
    h.cloud.set_sync(&mine.place.game, &for_all(Some(t), choice(named(t), None, None, left)), &[])?;
    log(format!("{}: {} syncs on its own line from here on", h.key(), id_of(t)));
    sync::sync(ctx, h.game, Resolution::Auto, Trigger::SyncNow)
}

/// This version, and the ones it syncs with, share the line of `s` from here
/// on. Noted on the card first: the other devices go there too.
fn share(ctx: &Ctx, h: &Here, s: &Suggestion) -> Result<Outcome> {
    let (cloud, key) = (h.cloud, h.key());
    if let Some(first) = catch_up(ctx, h, true)? {
        return Ok(first);
    }
    let from = h.at();
    h.flush()?;
    // Back on its own line later, a version goes on from what it has by then
    // without a question, while nobody else went on there: this device is at
    // that line's newest version now.
    let newest = match &h.line {
        Some(at) => newest(cloud, at)?.filter(|id| from.as_ref().is_some_and(|f| &f.id == id)),
        None => None,
    };
    let left = |v: Option<&CardVersion>| match (&h.line, v) {
        (Some(at), Some(v)) if v.owns(at) => newest.clone(),
        (_, v) => v.and_then(|v| v.choice.as_ref()).and_then(|c| c.left.clone()),
    };
    // Which saves to go on from isn't settled by this: the card says where the
    // version came from only once it is ([`settled`]).
    let mut choices = vec![choice(h.who(), Some(&s.dir), None, left(h.me()))];
    for v in h.line.iter().flat_map(|at| h.others_on(at)) {
        choices.push(choice(named(v), Some(&s.dir), None, left(Some(v))));
    }
    h.go_ahead(ctx, h.spot(&s.dir), &Way::from(s), None, &pause::check)?;
    let at = cloud.set_sync(&s.record, &choices, &[(s.dir.clone(), h.line_bind(&s.binds))])?;
    let entry = go(cloud, key, Way::from(s), Some(at), |declined| declined.retain(|d| d != &s.def))?;
    state::update_game(key, |g| g.came_from = from)?;
    log(format!("{key}: shares the saves of {} from here on ({}), through {} folder(s)", s.record, s.dir, s.binds.len()));
    let out = sync::sync(ctx, &entry, Resolution::Auto, Trigger::SyncNow)?;
    sync::tell_devices(ctx, cloud);
    Ok(out)
}

/// What another device put on the line this version is about to leave comes
/// along: that device may not be used again, and nobody looks there any more.
/// `all`: of the versions that go along, too. The outcome of the sync when the
/// user has to choose there first; nothing is changed then.
fn catch_up(ctx: &Ctx, h: &Here, all: bool) -> Result<Option<Outcome>> {
    let Some(at) = &h.line else { return Ok(None) };
    // What is here goes there, too, before it goes to another version's. Its
    // own line gets it as it goes back there ([`Here::go_ahead`]).
    // What is gone here is taken back first, as by any sync the user starts.
    let ready = !sync::are_gone(h.cloud, h.game)? && !h.cloud.is_behind(h.key(), &at.place, all)?;
    if ready && (!all || sync::is_as_synced(h.cloud, h.game, &at.place)?) {
        return Ok(None);
    }
    let out = sync::sync(ctx, h.game, Resolution::Auto, Trigger::SyncNow)?;
    let ended = matches!(out, Outcome::UpToDate | Outcome::Uploaded { .. } | Outcome::Pulled { .. });
    Ok((!ended).then_some(out))
}

/// This version goes back to the line of its own from `line`, the one it is
/// on (or would have gone to), with the versions `with` that are on it too.
fn part(ctx: &Ctx, h: &Here, line: Option<&LineSpot>, with: &[CardVersion]) -> Result<Outcome> {
    let (cloud, key) = (h.cloud, h.key());
    if let Some(first) = catch_up(ctx, h, false)? {
        return Ok(first);
    }
    let from = h.at();
    let left = h.me().and_then(|v| v.choice.as_ref()).and_then(|c| c.left.clone());
    // Its devices take what its line has then, where that goes on from here:
    // not when the line has saves from before that this device is asked about.
    let onto_here = left.is_some() || h.me().is_none_or(|v| v.own.is_none());
    let ahead = match h.me().and_then(|v| v.own.as_ref()) {
        Some(own) => h.go_ahead(ctx, Some(own), &h.own_way()?, left.clone(), &pause::check)?,
        None => None,
    };
    if !h.is_as_it_is() {
        h.flush()?;
    }
    let at = match line {
        Some(line) => Some(cloud.set_sync(&line.place.game, &for_all(h.me(), choice(h.who(), None, from.clone().filter(|_| onto_here), left.clone())), &[])?),
        None => None,
    };
    let def = line.and_then(|l| l.line.def.clone());
    let entry = match h.goes_as_it_is(at)? {
        true => h.game.clone(),
        false => {
            let entry = go(cloud, key, h.own_way()?, at, |declined| decline(declined, def))?;
            sync::resume(cloud, key, ahead.as_ref().map(|(id, _)| id).or(left.as_ref()).map(String::as_str))?;
            entry
        }
    };
    log(format!("{key}: syncs on its own line again"));
    let out = match (sync::sync(ctx, &entry, Resolution::Auto, Trigger::SyncNow)?, ahead) {
        // It went there ahead.
        (Outcome::UpToDate, Some((id, true))) => Outcome::Uploaded { id },
        (out, _) => out,
    };
    // Its line is in the cloud now, for the others to come to.
    if let (Some(line), false) = (line, with.is_empty()) {
        if let Some(path) = cloud.line_path(key)? {
            let left = |v: &CardVersion| v.choice.as_ref().and_then(|c| c.left.clone());
            let choices: Vec<SyncChoice> = with.iter().map(|v| choice(named(v), Some(&path), from.clone(), left(v))).collect();
            cloud.set_sync(&line.place.game, &choices, &[])?;
        }
    }
    sync::tell_devices(ctx, cloud);
    Ok(out)
}

fn decline(declined: &mut Vec<String>, def: Option<String>) {
    if let Some(def) = def.filter(|d| !declined.contains(d)) {
        declined.push(def);
    }
}

/// [`join::accept`]: this version, and the ones it syncs with, share the
/// line `s` names.
pub(crate) fn accept(ctx: &Ctx, game: &GameEntry, s: &Suggestion) -> Result<Outcome> {
    if bind::converts(&s.binds) {
        // [`join::suggestion`] has none: that is for [`turn`] to check.
        bail!(crate::tr!("在游戏页的「同步」里打开", "Turn this on under Sync on the game page"));
    }
    let cloud = ctx.cloud()?;
    let game = &sync::fresh(ctx, game);
    share(ctx, &Here::look(cloud, game)?, s)
}

/// [`join::leave`]: this version goes back to the line of its own.
pub(crate) fn leave(ctx: &Ctx, game: &GameEntry) -> Result<Outcome> {
    let cloud = ctx.cloud()?;
    let game = &sync::fresh(ctx, game);
    let h = Here::look(cloud, game)?;
    part(ctx, &h, h.line.as_ref(), &[])
}

// --------------------------------------------------------- the other devices

/// After a sync of `game` that ended on the line it came to: which saves the
/// version goes on from there is settled, by the rules or by the user. The
/// card says so, and its other devices that have the same saves aren't asked
/// again. What can't be written now is with the next sync.
pub(crate) fn settled(ctx: &Ctx, game: &GameEntry) -> Result<()> {
    let st = state::game(&game.key);
    let Some(from) = &st.came_from else { return Ok(()) };
    let cloud = ctx.cloud()?;
    let game = &sync::fresh(ctx, game);
    let h = Here::look(cloud, game)?;
    let there = h.me().and_then(|v| v.choice.as_ref()).filter(|c| {
        let on_it = |line: &str| h.line.as_ref().is_some_and(|at| at.path() == line);
        st.choice_at == Some(c.at) && c.line.as_deref().map_or_else(|| h.is_home(), on_it)
    });
    if let (Some(set), Some(at)) = (there, &h.line) {
        cloud.tell_from(&at.place.game, set.at, from)?;
    }
    state::update_game(&game.key, |g| g.came_from = None).map(|_| ())
}

/// Look at the cards for what was set on another device: the games of this
/// one that go to another line with their next sync ([`follow`]). The game
/// records are read (not again within a minute).
pub fn learn(cfg: &AppConfig, cloud: &Cloud) -> Result<()> {
    for game in &cfg.games {
        notice(cloud, game)?;
    }
    Ok(())
}

/// [`learn`], for one game.
pub(crate) fn notice(cloud: &Cloud, game: &GameEntry) -> Result<()> {
    let key = game.key.as_str();
    let st = state::game(key);
    // One that hasn't synced here starts where the card says
    // ([`join::auto`]), and one that keeps a line of the device's own stays.
    if st.last_synced_id.is_none() && st.last_sync_at.is_none() && st.line.is_none() {
        return Ok(());
    }
    // Steam Cloud keeps its saves here: it stays where it is until
    // Ludonimbus syncs it.
    if game.backup_only() {
        if st.to_follow.is_some() {
            state::update_game(key, |g| g.to_follow = None)?;
        }
        return Ok(());
    }
    if cloud::is_device_line(&cloud.following(key)) {
        return Ok(());
    }
    cloud.hear_of_place(game)?;
    let others = cloud.has_others(key)?;
    if others != st.others {
        state::update_game(key, |g| g.others = others)?;
    }
    if !cloud.has_choices(key)? {
        return Ok(());
    }
    let h = Here::look(cloud, game)?;
    let at = h.waiting(&st).map(|c| c.at);
    let there = h.is_home();
    let to_follow = at.filter(|_| !there);
    if to_follow != st.to_follow || (there && at.is_some()) {
        state::update_game(key, |g| {
            g.to_follow = to_follow;
            if there {
                g.choice_at = at.or(g.choice_at);
            }
        })?;
    }
    Ok(())
}

/// The saves here go to the line another device set for this version, before
/// they go anywhere else ([`Here::go_ahead`]). The game stays where it is.
pub(crate) fn send_ahead(ctx: &Ctx, game: &GameEntry, may: May) -> Result<()> {
    let st = state::game(&game.key);
    if st.to_follow.is_none() {
        return Ok(());
    }
    let game = &sync::fresh(ctx, game);
    let h = Here::look(ctx.cloud()?, game)?;
    if h.waiting(&st).is_none() || h.is_home() || game.backup_only() || sync::are_gone(h.cloud, game)? {
        return Ok(());
    }
    let own = h.me().and_then(|v| v.own.as_ref());
    match h.home().filter(|home| own.is_none_or(|o| o.path() != home.path())) {
        Some(home) => {
            let Ok(s) = h.fit(home)? else { return Ok(()) };
            if s.fit == Fit::Ready && !s.binds.is_empty() {
                h.try_out(&s)?;
                h.go_ahead(ctx, Some(home), &Way::from(&s), None, may)?;
            }
        }
        None => drop(h.go_ahead(ctx, own, &h.own_way()?, h.waiting(&st).and_then(|c| c.left.clone()), may)?),
    }
    Ok(())
}

/// Before a game of which the card has other versions, too, syncs: where this
/// one is by now is looked up there. What its other devices put on another line
/// is what it starts with then, and nothing goes to another version's line
/// after the user turned that off on another device.
pub(crate) fn hear(ctx: &Ctx, game: &GameEntry) -> Result<()> {
    let (cloud, game) = (ctx.cloud()?, &sync::fresh(ctx, game));
    let shares = state::game(&game.key).others || !game.bind.is_empty() || cloud.history_of(&game.key).is_some_and(|h| h != cloud.who_here(game).id());
    if shares { notice(cloud, game) } else { Ok(()) }
}

/// Whether `game` can go to the line another device set for it before it syncs
/// on the one it is on: nothing newer is there that it would leave behind, and
/// nothing is gone here that is to be taken back from there.
pub(crate) fn may_go(ctx: &Ctx, game: &GameEntry) -> bool {
    let st = state::game(&game.key);
    let Some(at) = st.to_follow.is_some().then(|| ctx.cloud().ok()).flatten() else { return false };
    let place = || -> Result<bool> {
        let game = sync::fresh(ctx, game);
        let h = Here::look(at, &game)?;
        let Some(line) = &h.line else { return Ok(false) };
        Ok(!sync::are_gone(at, &game)? && !at.is_behind(h.key(), &line.place, true)?)
    };
    place().unwrap_or(false)
}

/// What [`follow`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Went {
    /// The game is on the line it was on.
    No,
    /// It follows another one now, and has to be synced there. The save that
    /// went there ahead of it just now, if one did.
    There(Option<String>),
}

/// After a sync of `game` that ended as `done`: go to the line that was set
/// for this version on another device ([`learn`]). `may` is asked before
/// anything is sent or changed.
///
/// Only once this device is in step with the line it leaves, or when its
/// saves are no further than those of the device that set it: that line has
/// what is here. Any other time it waits for the next sync. `launching`: the
/// game waits to start, so the cloud is only read.
pub(crate) fn follow(ctx: &Ctx, game: &GameEntry, done: &Outcome, launching: bool, may: May) -> Result<Went> {
    let key = game.key.as_str();
    let st = state::game(key);
    let in_step = matches!(done, Outcome::UpToDate | Outcome::Uploaded { .. } | Outcome::Pulled { .. } | Outcome::NothingToSave);
    if st.to_follow.is_none() {
        // Another device went there already, and the card says so: this one
        // doesn't wait for its next sync either.
        let moves = in_step && ctx.cloud()?.is_to_move(key)?;
        return Ok(if moves { Went::There(None) } else { Went::No });
    }
    let held = matches!(done, Outcome::Skipped { why, .. } if *why != Skip::SavesMissing);
    if !in_step && !held {
        return Ok(Went::No);
    }
    let cloud = ctx.cloud()?;
    let game = &sync::fresh(ctx, game);
    let h = Here::look(cloud, game)?;
    let Some(set) = h.waiting(&st).filter(|_| !h.is_home() && !game.backup_only()).cloned() else {
        notice(cloud, game)?;
        return Ok(Went::No);
    };
    // The saves here are the ones a device went over with, or older, and there
    // it is settled how to go on from them: that goes for here too.
    let has = |from: &LineAt, st: &GameState| match from.knows.as_ref().filter(|_| !st.last_synced_by.is_empty()) {
        None => !st.last_synced_vv.is_empty() && from.vv.contains(&st.last_synced_vv),
        Some(knows) => knows.get(&st.last_synced_by) >= st.last_synced_vv.get(&st.last_synced_by),
    };
    let covered = match (&set.from, &h.line, &st.last_synced_id) {
        (Some(from), Some(at), Some(id)) => {
            let known = at.reads(&from.path) && (&from.id == id || has(from, &st) || cloud.peek_line(&at.place)?.has(&from.id, &st.base().unwrap_or_default()));
            // Not what was played here since.
            known && sync::is_as_synced(cloud, game, &at.place)?
        }
        _ => false,
    };
    if !in_step && !covered {
        return Ok(Went::No);
    }
    may()?;
    let (from, mut ahead) = (h.at(), None);
    let own = h.me().and_then(|v| v.own.as_ref());
    let entry = match h.home().filter(|home| own.is_none_or(|o| o.path() != home.path())) {
        Some(home) => match h.fit(home)? {
            Ok(s) if s.fit == Fit::Ready && !s.binds.is_empty() => {
                if let Err(e) = h.try_out(&s) {
                    log(format!("{key}: stays on its line for now: its saves can't be converted for {}: {e:#}", home.path()));
                    return Ok(Went::No);
                }
                if !s.confirmed && !launching {
                    if let Err(e) = cloud.set_sync(&s.record, &[], &[(s.dir.clone(), h.line_bind(&s.binds))]) {
                        log(format!("{key}: could not note the folders on the line: {e:#}"));
                    }
                }
                if !covered {
                    ahead = h.go_ahead(ctx, Some(home), &Way::from(&s), None, may)?;
                }
                may()?;
                h.flush()?;
                go(cloud, key, Way::from(&s), Some(set.at), |declined| declined.retain(|d| d != &s.def))?
            }
            // Not known yet: there are no saves to compare on one side.
            Ok(s) if s.fit == Fit::NeedsSaves => return Ok(Went::No),
            Err(Never::Empty) => return Ok(Went::No),
            why => {
                log(format!("{key}: was set to sync on {}, which doesn't fit here ({:?}); it stays on its line", home.path(), why.map(|s| s.fit)));
                state::update_game(key, |g| {
                    g.choice_at = Some(set.at);
                    g.to_follow = None;
                })?;
                return Ok(Went::No);
            }
        },
        None if h.goes_as_it_is(Some(set.at))? => {
            log(format!("{key}: syncs on its own line now, as set on {}", set.by));
            return Ok(Went::There(None));
        }
        None => {
            let def = h.line.as_ref().and_then(|l| l.line.def.clone());
            let way = h.own_way()?;
            if let Some(own) = own.filter(|_| !covered) {
                ahead = h.go_ahead(ctx, Some(own), &way, set.left.clone(), may)?;
            }
            may()?;
            h.flush()?;
            let entry = go(cloud, key, way, Some(set.at), |declined| decline(declined, def))?;
            sync::resume(cloud, key, ahead.as_ref().map(|(id, _)| id).or(set.left.as_ref()).map(String::as_str))?;
            entry
        }
    };
    if !covered {
        let from = from.filter(|_| set.from.is_none());
        state::update_game(key, |g| g.came_from = from)?;
    }
    if covered {
        if bind::converts(&entry.bind) {
            let line = cloud.open(key)?;
            converted::seed(cloud, &entry, &line.place, &line.view, &[])?;
        }
        let here = snapshot::local_state(&entry)?;
        let behind = (!here.is_empty()).then(|| snapshot::content_hash(&here.entries));
        state::update_game(key, |g| g.behind = behind)?;
    }
    log(format!("{key}: syncs on another line now, as set on {}", set.by));
    Ok(Went::There(ahead.filter(|(_, now)| *now).map(|(id, _)| id)))
}

/// The line this version's devices sync on, for a game that kept a line of
/// this device's own ([`sync::use_line`]): the game follows it from here on.
pub(crate) fn rejoin(ctx: &Ctx, game: &GameEntry) -> Result<GameEntry> {
    let cloud = ctx.cloud()?;
    let key = game.key.as_str();
    let h = Here::look(cloud, game)?;
    let at = h.me().and_then(|v| v.choice.as_ref()).map(|c| c.at);
    let own = h.me().and_then(|v| v.own.as_ref());
    let there = join::target(&ctx.cfg, game, &h.versions, h.me());
    let way = match there.filter(|home| own.is_none_or(|o| o.path() != home.path())) {
        // Where it was before: through the same folders.
        Some(home) if !game.bind.is_empty() && game.record.as_deref() == Some(home.record.as_str()) => {
            Way { record: game.record.clone(), line: home.want.clone(), bind: game.bind.clone() }
        }
        Some(home) => match h.fit(home)? {
            Ok(s) if s.fit == Fit::Ready && !s.binds.is_empty() => Way::from(&s),
            _ => h.own_way()?,
        },
        None if game.bind.is_empty() => Way { record: game.record.clone(), line: library::MAIN_LINE.to_string(), bind: Vec::new() },
        None => h.own_way()?,
    };
    go(cloud, key, way, at, |_| {})
}

// ------------------------------------------------------------------- the row

/// Why two versions can't be turned on for each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "SyncBlock")]
pub enum Block {
    /// They keep their saves in different formats, and the user hasn't
    /// converted any between the two by hand yet (「存档转换」): that comes
    /// first ([`converted::by_hand`]).
    Convert,
    /// The Xbox app's version keeps its saves in containers of its own: only
    /// it can be turned on, on the PC it is on.
    Xbox,
    /// No rule says that the two keep the same files.
    Format,
    /// Steam Cloud keeps the saves of one of them, and Ludonimbus only
    /// stores versions of those ([`GameEntry::backup_only`]).
    SteamCloud,
    /// The two are on one line since Ludonimbus up to 1.1.1, and don't use
    /// each other's saves: they part once the devices that can't are updated,
    /// or when the user says so ([`separate`]).
    Mixed,
    /// Another version's saves are on this one's line, from a device whose
    /// Ludonimbus is too old to say which version it has.
    Older,
}

impl Block {
    fn text(self, t: &CardVersion) -> String {
        let name = name_of(t);
        match self {
            Block::Convert => crate::tr!(
                "{}的存档格式和这里不同。先用「存档转换」手动转换一次，进游戏看看没问题，再打开同步",
                "{} keeps its saves in another format. Convert once by hand with \"Save conversion\" and check the result in the game, then turn this on",
                name
            ),
            Block::Xbox => crate::tr!(
                "Xbox 版把存档放在自己的容器里，要在装了 Xbox 版的电脑上，从 Xbox 版的页面打开",
                "The Xbox version keeps its saves in containers of its own. Turn this on from its page, on the PC it is installed on"
            ),
            Block::Mixed => crate::tr!(
                "{}的存档还和这里的放在一起，互相不会用到。等旧版本的设备更新后会自己分开，也可以现在就分开",
                "The saves of {} are still kept together with the ones here, and neither uses the other's. They part by themselves once the devices with an older Ludonimbus are updated, or now if you want",
                name
            ),
            Block::Older => crate::tr!(
                "那里的 Ludonimbus 是旧版本，说不出装的是这款游戏的哪个版本。它的存档和这里的对不上，所以互相不会用到。更新那台设备以后就能认出来",
                "The Ludonimbus there is an older one that can't say which version of the game it has. Its saves don't fit the ones here, so neither uses the other's. Update it there to find out"
            ),
            Block::Format => {
                crate::tr!("没有规则说明{}的存档这里能用，不能一起同步", "No rule says that the saves of {} work here, so the two can't sync", name)
            }
            Block::SteamCloud => crate::tr!(
                "Steam 云在同步{}的存档，Ludonimbus 只备份它。先在它的页面把它改成「同步」",
                "Steam Cloud syncs the saves of {}, and Ludonimbus only backs them up. Change it to \"Sync\" on its page first",
                name
            ),
        }
    }
}

/// What a version is called in a message.
fn name_of(t: &CardVersion) -> String {
    t.kind.as_deref().map(crate::elsewhere::kind_name).unwrap_or_else(|| crate::elsewhere::platform_name(""))
}

fn never(why: Never, t: &CardVersion) -> String {
    match why {
        Never::Empty => crate::tr!("{}还没有存档，等它同步过一次再打开", "{} has no saves in the cloud yet. Turn this on once it has synced", name_of(t)),
        Never::Containers => Block::Xbox.text(t),
        Never::Format => Block::Format.text(t),
    }
}

fn no_fit(fit: Fit, t: &CardVersion) -> String {
    match fit {
        Fit::NeedsSaves => crate::tr!(
            "这台设备上还没有这个游戏的存档，没法和{}的对上。玩一次、存个档再打开",
            "This device has no saves of the game yet to match with those of {}. Play once and save, then turn this on",
            name_of(t)
        ),
        _ => crate::tr!("和{}的存档文件对不上，不能一起同步", "The save files don't match those of {}, so the two can't sync", name_of(t)),
    }
}

/// The save scope ([`savelib::save_scope`]) of installs of a kind
/// ([`upgrade::line_kind`]).
fn scope_of_kind(kind: &str) -> Option<String> {
    match kind.split_once(':') {
        Some(("emu" | "recomp", rule)) => {
            adapters::find(rule).map(|_| savelib::save_scope(&GameEntry { adapter: Some(rule.to_string()), ..Default::default() }))
        }
        Some(_) => None,
        None if kind == "switch" => Some("switch".to_string()),
        None => Some("pc".to_string()),
    }
}

/// The format of a version's own saves ([`upgrade::line_format`]), whichever
/// line it syncs on.
fn format_of(t: &CardVersion) -> Option<String> {
    let own = t.own.as_ref().map(|o| o.line.format.clone());
    own.or_else(|| scope_of_kind(t.kind.as_deref()?).map(|s| upgrade::format_of_scope(&s)))
}

/// How `game` and the version `t` sync when they are turned on: file for
/// file (None), or converted between two platforms (their save scopes), as
/// the game's rule says. An error says why they never can. `mine`: the line
/// the game is on, where `t` would come to instead of the other way round
/// ([`turn`]). Nothing is read: whether the files of two versions with saves
/// of one kind fit is found out when it is turned on.
fn pairing(game: &GameEntry, t: &CardVersion, mine: &LineSpot) -> std::result::Result<Option<(String, String)>, Block> {
    let own = upgrade::line_format(&CloudGame::from(game));
    let comes = mine.is_player() && !t.home.as_ref().is_some_and(LineSpot::is_player);
    let theirs = match t.home.as_ref().filter(|_| !comes) {
        // A version that shares another's line: that line is what counts.
        Some(home) => {
            if t.kind.as_deref() == Some("xbox") && t.owns(home) && upgrade::line_kind(game) != "xbox" {
                return Err(Block::Xbox);
            }
            home.line.format.clone()
        }
        None => format_of(t).ok_or(Block::Format)?,
    };
    let (a, b) = if comes { (mine.line.format.clone(), theirs) } else { (own, theirs) };
    if a == b {
        return Ok(None);
    }
    let (a, b) = upgrade::scope_of_format(&a).zip(upgrade::scope_of_format(&b)).ok_or(Block::Format)?;
    let rule = crosssaves::rule_for(game).filter(|r| r.folders.contains_key(a) && r.folders.contains_key(b)).ok_or(Block::Format)?;
    if crosssaves::verified(rule, a, b) {
        return Ok(None);
    }
    // The one that goes to the other's line converts: not what is in the
    // Xbox app's containers.
    let in_containers = if comes { t.kind.as_deref() == Some("xbox") } else { upgrade::line_kind(game) == "xbox" };
    if in_containers {
        return Err(Block::Format);
    }
    Ok(Some((a.to_string(), b.to_string())))
}

/// Whether the saves of `game` and of the version `t` are in different
/// formats the game's rule converts: while the two sync, each sync does.
fn converts(game: &GameEntry, t: &CardVersion) -> bool {
    let theirs = format_of(t);
    let pair = crosssaves::rule_for(game).zip(theirs.as_deref().and_then(upgrade::scope_of_format));
    pair.is_some_and(|(rule, there)| crosssaves::conversion(rule, there, &savelib::save_scope(game)).is_some())
}

/// What keeps `game` and the version `t` apart, for the game page.
fn why(game: &GameEntry, t: &CardVersion) -> String {
    if t.choice.as_ref().is_some_and(|c| c.line.is_none()) {
        return "user".to_string();
    }
    let me = Who::of(&GameEntry { bind: Vec::new(), ..game.clone() });
    let them = match (&t.entry, &t.own) {
        (Some(e), _) => e.who.clone(),
        (None, Some(own)) => Who::of_line(&own.line),
        _ => Who { format: format_of(t).unwrap_or_default(), kind: t.kind.clone().unwrap_or_default(), def: t.def.clone(), ..Who::default() },
    };
    whose::why(&me, &them, converts(game, t)).to_string()
}

/// Who this device syncs the game with: its own switch in the row
/// ([`sync::use_line`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "SyncWith")]
pub enum With {
    /// The devices and versions that are on.
    #[default]
    Everyone,
    /// Only the devices that are on: they share a line one of them kept to
    /// itself ([`LineChoice::Follow`]).
    Few,
    /// Nobody: it is alone on a line of its own. What is on says who it
    /// would sync with.
    Nobody,
}

/// What a game page's 「同步」 row shows ([`row`]).
#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SyncRow {
    pub with: With,
    /// With [`With::Few`]: the line is the one this device kept to itself,
    /// and the others came to it. They can leave it; this one can only go
    /// back to everyone.
    pub followed: bool,
    /// The other devices with this version of the game: those sync with each
    /// other by themselves.
    pub devices: Vec<SyncDevice>,
    /// The game's other versions.
    pub versions: Vec<SyncVersion>,
}

/// Another device with the same version of a game.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SyncDevice {
    pub name: String,
    /// What kind of device it is ([`cloud::DeviceInfo::kind`]); empty when
    /// its record doesn't say.
    pub kind: String,
    /// It syncs with the others of its version: it keeps no line of its own.
    /// With [`With::Few`], it is one of those few.
    pub on: bool,
    /// The line it keeps to itself: another device can sync with it there.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub line: Option<String>,
    /// The game there, when the device is this one: another of its games is
    /// that version.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub key: Option<String>,
}

/// Another version of a game.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SyncVersion {
    /// Names it for [`turn`].
    pub id: String,
    /// What it runs on, as a version of it says ([`sync::platform`]): which
    /// program's icon it gets.
    pub platform: String,
    /// The player's name, for the saves on a Switch. Any other version is
    /// called what its platform is.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub name: Option<String>,
    /// It syncs with this one.
    pub on: bool,
    /// Its saves are in another format: syncing with it converts them, each
    /// time ([`converted`]).
    pub converts: bool,
    /// The devices that have it.
    pub devices: Vec<SyncDevice>,
    /// Why it can't be turned on.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub block: Option<Block>,
    /// Why the two aren't together: `store`, `converts`, `unclear` (then the
    /// button says 「是同一个版本」), `other`; `user` when they were turned off;
    /// `older` for what a device with an older Ludonimbus can't say.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub why: String,
    /// The devices the two wait for before they part ([`Block::Mixed`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub waits: Vec<String>,
}

/// Names the devices on the line here whose Ludonimbus is too old to say which
/// version they have, for [`turn`].
const OLDER: &str = "older";

/// What names a version for the app: a player's line, else what kind of
/// install it is and which files it keeps.
fn id_of(v: &CardVersion) -> String {
    match &v.own {
        Some(own) if v.player => own.path().to_string(),
        _ if v.program.is_empty() => format!("{}/{}", v.kind.as_deref().unwrap_or_default(), v.def),
        _ => format!("{}/{}/{}", v.kind.as_deref().unwrap_or_default(), v.def, v.program),
    }
}

/// The kinds of installs ([`upgrade::line_kind`]) a platform
/// ([`sync::platform`]) may be: Epic's and GOG's games are `pc` there, and so
/// is a program the user added from a Steam library folder.
fn may_be(platform: &str, kind: &str) -> bool {
    match platform {
        "pc" => matches!(kind, "pc" | "epic" | "gog" | "steam" | "xbox"),
        "console:switch" => kind == "switch",
        p => p.strip_prefix("pc:").unwrap_or(p) == kind,
    }
}

fn platform_of(kind: &str) -> String {
    match kind {
        "switch" => "console:switch".to_string(),
        "pc" => "pc".to_string(),
        k if k.contains(':') => k.to_string(),
        k => format!("pc:{k}"),
    }
}

/// Which of `versions` the install `i` of some device is.
fn version_of(versions: &[CardVersion], i: &DeviceInstall) -> Option<usize> {
    let at = |v: &CardVersion| v.own.as_ref().is_some_and(|o| o.reads(&i.dir));
    if i.platform == "console:switch" || i.kind.as_deref() == Some("switch") {
        return versions.iter().position(|v| v.player && at(v));
    }
    if let Some(def) = &i.def {
        let program = i.program.as_deref().unwrap_or_default();
        if let Some(n) = versions.iter().position(|v| v.is(def, i.kind.as_deref(), program)) {
            return Some(n);
        }
    }
    // A device that doesn't say, or whose saves are somewhere else by now:
    // the version whose line it is on, when it can be that one.
    let like = |v: &CardVersion| !v.player && v.kind.as_deref().is_none_or(|k| i.kind.as_deref() == Some(k) || (i.kind.is_none() && may_be(&i.platform, k)));
    versions.iter().position(|v| like(v) && at(v)).or_else(|| versions.iter().position(|v| like(v) && v.home.as_ref().is_some_and(|h| h.reads(&i.dir))))
}

/// An install of one of the versions on a game's card.
struct Install {
    /// Which of them.
    of: usize,
    device: String,
    device_kind: String,
    at: DeviceInstall,
    /// The game there, on this device.
    key: Option<String>,
}

/// Who has the versions on the card, besides this game: the other games of
/// this device, which say where they are themselves (its record may be
/// hours old), and what the other devices' records say.
fn installs(ctx: &Ctx, h: &Here) -> Result<Vec<Install>> {
    let dirs = h.cloud.card_dirs(h.key())?;
    let this = &ctx.cfg.device;
    let here = ctx.cfg.games.iter().filter(|g| g.key != h.key()).filter_map(|g| {
        Some((this.name.clone(), crate::handheld::device_kind().to_string(), cloud::install_of(g, &state::game(&g.key))?, Some(g.key.clone())))
    });
    let devices = h.cloud.list_devices()?;
    let there = devices.into_iter().filter(|d| d.id != this.id).flat_map(|d| {
        let (name, kind) = (d.name, d.kind.unwrap_or_default());
        d.installs.into_iter().map(move |i| (name.clone(), kind.clone(), i, None))
    });
    Ok(here
        .chain(there)
        .filter(|(_, _, at, _)| dirs.contains(&at.dir))
        .filter_map(|(device, device_kind, at, key)| Some(Install { of: version_of(&h.versions, &at)?, device, device_kind, at, key }))
        .collect())
}

/// Steam Cloud keeps the saves of the version `n` wherever it is installed.
fn kept_by_steam(installs: &[Install], n: usize) -> bool {
    let mut of = installs.iter().filter(|i| i.of == n).peekable();
    of.peek().is_some() && of.all(|i| i.at.backup_only)
}

/// The row for `game`: who it syncs with, and who it could. What the cloud
/// says costs the game records and the devices' records (one listing each,
/// and the ones that changed).
pub fn row(ctx: &Ctx, game: &GameEntry) -> Result<SyncRow> {
    let cloud = ctx.cloud()?;
    let game = &sync::fresh(ctx, game);
    notice(cloud, game)?;
    let h = Here::look(cloud, game)?;
    let st = state::game(h.key());
    let installs = installs(ctx, &h)?;
    // On a line a device keeps to itself, this one's or another's, it syncs
    // with those that are on it too: with nobody while it is alone there.
    let kind = sync::line_kind(&ctx.cfg, game);
    let kept = match kind {
        LineKind::Shared => None,
        LineKind::Follow | LineKind::Own => cloud.line_path(h.key())?,
    };
    let few = kept.filter(|dir| installs.iter().any(|i| Some(i.of) == h.me && &i.at.dir == dir));
    let with = match kind {
        LineKind::Shared => With::Everyone,
        _ if few.is_some() => With::Few,
        _ => With::Nobody,
    };
    // The line its version syncs on: where it is. Where the card says, while
    // this device is on its way there, keeps apart or hasn't synced.
    let synced = st.last_synced_id.is_some() || st.last_sync_at.is_some();
    let line = match with == With::Everyone && synced && st.to_follow.is_none() {
        true => h.line.clone(),
        false => join::target(&ctx.cfg, game, &h.versions, h.me()).cloned(),
    };
    let mut out = SyncRow { with, followed: with == With::Few && kind == LineKind::Own, ..Default::default() };
    // Where two versions' saves are on the line: the devices there whose
    // Ludonimbus is too old to say which one they have, told by their saves.
    let older = h.line.as_ref().filter(|_| game.bind.is_empty()).map(|at| cloud.older_on(game, at)).transpose().unwrap_or_else(|e| {
        log(format!("{}: who else is on its line isn't known: {e:#}", h.key()));
        None
    });
    let older = older.unwrap_or_default();
    let told = |i: &Install| i.at.history.is_none() && h.line.as_ref().is_some_and(|at| at.reads(&i.at.dir)) && older.iter().any(|(name, ..)| *name == i.device);
    let mut of_versions: Vec<Vec<SyncDevice>> = vec![Vec::new(); h.versions.len()];
    for i in installs.iter().filter(|i| !told(i)) {
        let own = cloud::is_device_line(&i.at.line);
        let d = SyncDevice {
            name: i.device.clone(),
            kind: i.device_kind.clone(),
            on: few.as_ref().map_or(!own, |dir| dir == &i.at.dir),
            line: own.then(|| i.at.line.clone()),
            key: i.key.clone(),
        };
        let list = match Some(i.of) == h.me {
            true => &mut out.devices,
            false => &mut of_versions[i.of],
        };
        match list.iter_mut().find(|x| x.name == d.name && x.key == d.key) {
            Some(x) if d.on && !x.on => *x = d,
            Some(_) => {}
            None => list.push(d),
        }
    }
    for (n, (v, devices)) in h.versions.iter().zip(of_versions).enumerate() {
        if Some(n) == h.me {
            continue;
        }
        let mixed = h.is_mixed_with(v);
        let asks = h.asks_about(v).is_some();
        let on = !mixed && !asks && with != With::Few && line.as_ref().is_some_and(|at| v.is_on(at));
        // Nobody has it any more.
        if devices.is_empty() && !v.player {
            continue;
        }
        // A line that can't be read: turning it on says so.
        let blocked = |at: &LineSpot| {
            h.blocked(v, at).unwrap_or_else(|e| {
                log(format!("{}: whether its saves were converted for {} isn't known: {e:#}", h.key(), id_of(v)));
                None
            })
        };
        let steam = || (game.backup_only() || kept_by_steam(&installs, n)).then_some(Block::SteamCloud);
        let block = || match line.as_ref().or(v.home.as_ref()).and_then(blocked) {
            // Converting by hand is the last step before it is turned on.
            Some(Block::Convert) => steam().or(Some(Block::Convert)),
            never => never.or_else(steam),
        };
        out.versions.push(SyncVersion {
            id: id_of(v),
            platform: platform_of(v.kind.as_deref().unwrap_or("pc")),
            name: v.own.as_ref().filter(|_| v.player).and_then(|own| own.line.name.clone()).or_else(|| Some(v.program.clone()).filter(|p| !p.is_empty())),
            on,
            converts: converts(game, v),
            devices,
            block: match () {
                _ if on || asks => None,
                _ if mixed => Some(Block::Mixed),
                _ => block(),
            },
            why: match () {
                _ if on => String::new(),
                _ if asks => "unclear".to_string(),
                _ => why(game, v),
            },
            // The ones that are there now: some may have been updated since
            // the card was told.
            waits: if mixed { older.iter().map(|(name, ..)| name.clone()).collect() } else { Vec::new() },
        });
    }
    // Where the user is asked about this version, the question is about those
    // devices, too.
    let asks = h.asks().is_some();
    let named = |(name, kind, mine): &(String, String, bool)| SyncDevice { name: name.clone(), kind: kind.clone(), on: *mine && !asks, line: None, key: None };
    let (same, devices): (Vec<_>, Vec<_>) = older.iter().map(named).partition(|d| d.on);
    out.devices.extend(same);
    if !devices.is_empty() {
        let (block, why) = if asks { (None, "unclear") } else { (Some(Block::Older), OLDER) };
        out.versions.push(SyncVersion { id: OLDER.to_string(), platform: "pc".to_string(), name: None, on: false, converts: false, devices, block, why: why.to_string(), waits: Vec::new() });
    }
    // Those it syncs with first, the ones it can't last.
    out.versions.sort_by_key(|v| (!v.on, v.block.is_some()));
    Ok(out)
}
