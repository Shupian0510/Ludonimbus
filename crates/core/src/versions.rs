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
//! | versions whose saves a rule converts, or of two formats no rule knows | never ([`Block`]): that is 「存档转换」 |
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

use crate::bind::Bind;
use crate::cloud::v2::{LineAt, LineBind, SyncChoice};
use crate::cloud::{self, library, upgrade, CardVersion, Cloud, CloudGame, DeviceInstall, LineSpot};
use crate::config::{AppConfig, GameEntry};
use crate::crosssaves;
use crate::join::{self, Fit, Never, Suggestion};
use crate::snapshot::{self, Trigger};
use crate::state::{self, GameState};
#[cfg(doc)]
use crate::sync::LineChoice;
use crate::sync::{self, Ctx, Gate, LineKind, Outcome, Resolution, Skip};
use crate::{adapters, logger, pause, savelib};
use anyhow::{bail, Result};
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
        let (def, kind) = (join::def_of(game), upgrade::line_kind(game));
        let me = owner.or_else(|| versions.iter().position(|v| v.is(&def, Some(&kind))));
        Ok(Here { cloud, game, versions, me, line })
    }

    fn key(&self) -> &str {
        &self.game.key
    }

    fn me(&self) -> Option<&CardVersion> {
        self.me.map(|i| &self.versions[i])
    }

    /// How the card names this version.
    fn who(&self) -> (String, Option<String>) {
        let kind = || Some(upgrade::line_kind(self.game));
        match self.me() {
            Some(v) => (v.def.clone(), v.kind.clone().or_else(kind)),
            None => (join::def_of(self.game), kind()),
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

    /// Where this device is on the line it follows.
    fn at(&self) -> Option<LineAt> {
        let st = state::game(self.key());
        let path = self.line.as_ref()?.path().to_string();
        Some(LineAt { path, id: st.last_synced_id?, vv: st.last_synced_vv })
    }

    /// The choice on the card this device hasn't gone by yet.
    fn waiting(&self, st: &GameState) -> Option<&SyncChoice> {
        self.me().and_then(|v| v.choice.as_ref()).filter(|c| st.choice_at != Some(c.at))
    }

    /// Whether this device is where the card has this version.
    fn is_home(&self) -> bool {
        match (self.home(), &self.line) {
            (Some(home), Some(at)) => home.path() == at.path(),
            // A line of its own begins with the next upload.
            (None, _) => self.game.bind.is_empty(),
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
            None if self.cloud.has_record(self.key())? => Some(self.cloud.begin(&GameEntry { bind: Vec::new(), ..self.game.clone() })?),
            None => None,
        };
        Ok(Way { record, line: library::MAIN_LINE.to_string(), bind: Vec::new() })
    }

    /// How this version takes part in the line `at`. Its saves are looked at
    /// as its own: it may share another line now.
    fn fit(&self, at: &LineSpot) -> Result<std::result::Result<Suggestion, Never>> {
        join::fitting(self.cloud, &GameEntry { bind: Vec::new(), ..self.game.clone() }, at)
    }

    fn line_bind(&self, map: &[Bind]) -> LineBind {
        let (def, kind) = self.who();
        LineBind { def, kind, map: map.to_vec(), extra: Default::default() }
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
    let entry = join::change(key, |g| {
        g.record = way.record;
        g.bind = way.bind;
        // Chosen: the device's default (a line of its own) doesn't apply.
        g.line = Some(way.line);
        declined(&mut g.declined);
    })?;
    sync::start_over(key)?;
    state::update_game(key, |g| {
        g.choice_at = at.or(g.choice_at);
        g.to_follow = None;
    })?;
    cloud.know(&entry);
    cloud.follow(key, &line);
    Ok(entry)
}

fn choice(version: (String, Option<String>), line: Option<&str>, from: Option<LineAt>, left: Option<String>) -> SyncChoice {
    let (def, kind) = version;
    // Who set it and when is put in as it is written ([`Cloud::set_sync`]).
    SyncChoice { def, kind, line: line.map(str::to_string), from, left, by: String::new(), at: Utc::now(), extra: Default::default() }
}

fn named(v: &CardVersion) -> (String, Option<String>) {
    (v.def.clone(), v.kind.clone())
}

/// The newest version of a line, when there is one.
fn newest(cloud: &Cloud, at: &LineSpot) -> Result<Option<String>> {
    Ok(cloud.peek(&at.place)?.usable().head().map(|h| h.id.clone()))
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

fn turn_on(ctx: &Ctx, h: &Here, t: &CardVersion) -> Result<Outcome> {
    let in_step = |h: &Here| sync::sync(ctx, h.game, Resolution::Auto, Trigger::SyncNow);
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
    // A Switch knows only its player's line: whoever shares it stays there.
    let stays = h.line.as_ref().is_some_and(LineSpot::is_player) && !t.home.as_ref().is_some_and(LineSpot::is_player);
    if let Some(at) = t.home.as_ref().filter(|_| !stays) {
        match h.fit(at)? {
            Ok(s) if s.fit == Fit::Ready && !s.binds.is_empty() => return share(ctx, h, &s),
            Ok(s) => bail!(no_fit(s.fit, t)),
            // Nothing there yet: that version can come here.
            Err(Never::Empty) if h.line.is_some() => {}
            Err(why) => bail!(never(why, t)),
        }
    }
    let Some(mine) = &h.line else {
        bail!(crate::tr!("先在这台设备上同步一次", "Sync the game on this device once first"));
    };
    if let Some(block) = block(h.game, t, mine) {
        bail!(block.text(t));
    }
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
    h.cloud.set_sync(&mine.place.game, &[choice(named(t), None, None, left)], &[])?;
    log(format!("{}: {} syncs on its own line from here on", h.key(), id_of(t)));
    sync::sync(ctx, h.game, Resolution::Auto, Trigger::SyncNow)
}

/// This version, and the ones it syncs with, share the line of `s` from here
/// on. Noted on the card first: the other devices go there too.
fn share(ctx: &Ctx, h: &Here, s: &Suggestion) -> Result<Outcome> {
    let (cloud, key) = (h.cloud, h.key());
    sync::flush_queue(cloud, h.game)?;
    let from = h.at();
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
    let mut choices = vec![choice(h.who(), Some(&s.dir), from.clone(), left(h.me()))];
    for v in h.line.iter().flat_map(|at| h.others_on(at)) {
        choices.push(choice(named(v), Some(&s.dir), from.clone(), left(Some(v))));
    }
    let at = cloud.set_sync(&s.record, &choices, &[(s.dir.clone(), h.line_bind(&s.binds))])?;
    let entry = go(cloud, key, Way::from(s), Some(at), |declined| declined.retain(|d| d != &s.def))?;
    log(format!("{key}: shares the saves of {} from here on ({}), through {} folder(s)", s.record, s.dir, s.binds.len()));
    let out = sync::sync(ctx, &entry, Resolution::Auto, Trigger::SyncNow)?;
    sync::tell_devices(ctx, cloud);
    Ok(out)
}

/// This version goes back to the line of its own from `line`, the one it is
/// on (or would have gone to), with the versions `with` that are on it too.
fn part(ctx: &Ctx, h: &Here, line: Option<&LineSpot>, with: &[CardVersion]) -> Result<Outcome> {
    let (cloud, key) = (h.cloud, h.key());
    sync::flush_queue(cloud, h.game)?;
    let from = h.at();
    let left = h.me().and_then(|v| v.choice.as_ref()).and_then(|c| c.left.clone());
    // Its devices take what its line has then, where that goes on from here:
    // not when the line has saves from before that this device is asked about.
    let onto_here = left.is_some() || h.me().is_none_or(|v| v.own.is_none());
    let at = match line {
        Some(line) => Some(cloud.set_sync(&line.place.game, &[choice(h.who(), None, from.clone().filter(|_| onto_here), left.clone())], &[])?),
        None => None,
    };
    let def = line.and_then(|l| l.line.def.clone());
    let entry = go(cloud, key, h.own_way()?, at, |declined| decline(declined, def))?;
    sync::resume(cloud, key, left.as_deref())?;
    log(format!("{key}: syncs on its own line again"));
    let out = sync::sync(ctx, &entry, Resolution::Auto, Trigger::SyncNow)?;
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
    if cloud::is_device_line(&cloud.following(key)) || !cloud.has_choices(key)? {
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

/// After a sync of `game` that ended as `done`: go to the line that was set
/// for this version on another device ([`learn`]). Returns whether the game
/// follows another line now and has to be synced there.
///
/// Only once this device is in step with the line it leaves, or when its
/// saves are no further than those of the device that set it: that line has
/// what is here. Any other time it waits for the next sync. `launching`: the
/// game waits to start, so the cloud is only read.
pub(crate) fn follow(ctx: &Ctx, game: &GameEntry, done: &Outcome, launching: bool) -> Result<bool> {
    let key = game.key.as_str();
    let st = state::game(key);
    if st.to_follow.is_none() {
        return Ok(false);
    }
    let in_step = matches!(done, Outcome::UpToDate | Outcome::Uploaded { .. } | Outcome::Pulled { .. } | Outcome::NothingToSave);
    let held = matches!(done, Outcome::Skipped { why, .. } if *why != Skip::SavesMissing);
    if !in_step && !held {
        return Ok(false);
    }
    let cloud = ctx.cloud()?;
    let game = &sync::fresh(ctx, game);
    let h = Here::look(cloud, game)?;
    let Some(set) = h.waiting(&st).filter(|_| !h.is_home() && !game.backup_only()).cloned() else {
        notice(cloud, game)?;
        return Ok(false);
    };
    // The saves here are the ones the device that set it went over with, or
    // older: what became of them there goes for here too.
    let covered = match (&set.from, &h.line, &st.last_synced_id) {
        (Some(from), Some(at), Some(id)) => at.reads(&from.path) && (&from.id == id || (!st.last_synced_vv.is_empty() && from.vv.contains(&st.last_synced_vv))),
        _ => false,
    };
    if !in_step && !covered {
        return Ok(false);
    }
    let own = h.me().and_then(|v| v.own.as_ref());
    let entry = match h.home().filter(|home| own.is_none_or(|o| o.path() != home.path())) {
        Some(home) => match h.fit(home)? {
            Ok(s) if s.fit == Fit::Ready && !s.binds.is_empty() => {
                if !s.confirmed && !launching {
                    if let Err(e) = cloud.set_sync(&s.record, &[], &[(s.dir.clone(), h.line_bind(&s.binds))]) {
                        log(format!("{key}: could not note the folders on the line: {e:#}"));
                    }
                }
                go(cloud, key, Way::from(&s), Some(set.at), |declined| declined.retain(|d| d != &s.def))?
            }
            // Not known yet: there are no saves to compare on one side.
            Ok(s) if s.fit == Fit::NeedsSaves => return Ok(false),
            Err(Never::Empty) => return Ok(false),
            why => {
                log(format!("{key}: was set to sync on {}, which doesn't fit here ({:?}); it stays on its line", home.path(), why.map(|s| s.fit)));
                state::update_game(key, |g| {
                    g.choice_at = Some(set.at);
                    g.to_follow = None;
                })?;
                return Ok(false);
            }
        },
        None => {
            let def = h.line.as_ref().and_then(|l| l.line.def.clone());
            let entry = go(cloud, key, h.own_way()?, Some(set.at), |declined| decline(declined, def))?;
            sync::resume(cloud, key, set.left.as_deref())?;
            entry
        }
    };
    if covered {
        let here = snapshot::local_state(&entry)?;
        let behind = (!here.is_empty()).then(|| snapshot::content_hash(&here.entries));
        state::update_game(key, |g| g.behind = behind)?;
    }
    log(format!("{key}: syncs on another line now, as set on {}", set.by));
    Ok(true)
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

/// Why two versions never sync with each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "SyncBlock")]
pub enum Block {
    /// Their saves are converted on the way: 「存档转换」.
    Convert,
    /// The Xbox app's version keeps its saves in containers of its own: only
    /// it can be turned on, on the PC it is on.
    Xbox,
    /// No rule says that the two keep the same files.
    Format,
    /// Steam Cloud keeps the saves of one of them, and Ludonimbus only
    /// stores versions of those ([`GameEntry::backup_only`]).
    SteamCloud,
}

impl Block {
    fn text(self, t: &CardVersion) -> String {
        let name = name_of(t);
        match self {
            Block::Convert => crate::tr!(
                "{}的存档格式和这里不同，不能一起同步。要把进度带过去，用「存档转换」",
                "{} keeps its saves in another format, so the two can't sync. Use \"Save conversion\" to bring progress over",
                name
            ),
            Block::Xbox => crate::tr!(
                "Xbox 版把存档放在自己的容器里，要在装了 Xbox 版的电脑上，从 Xbox 版的页面打开",
                "The Xbox version keeps its saves in containers of its own. Turn this on from its page, on the PC it is installed on"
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
        Never::Converted => Block::Convert.text(t),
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

/// Why `game` and the version `t` never sync with each other. `mine`: the
/// line the game is on, where `t` would come to instead of the other way
/// round ([`turn`]). Nothing is read: whether the files of two versions with
/// saves of one kind fit is found out when it is turned on.
fn block(game: &GameEntry, t: &CardVersion, mine: &LineSpot) -> Option<Block> {
    let own = upgrade::line_format(&CloudGame::from(game));
    let comes = mine.is_player() && !t.home.as_ref().is_some_and(LineSpot::is_player);
    let theirs = match t.home.as_ref().filter(|_| !comes) {
        // A version that shares another's line: that line is what counts.
        Some(home) => {
            if t.kind.as_deref() == Some("xbox") && t.owns(home) && upgrade::line_kind(game) != "xbox" {
                return Some(Block::Xbox);
            }
            home.line.format.clone()
        }
        None => match t.own.as_ref().map(|o| o.line.format.clone()).or_else(|| scope_of_kind(t.kind.as_deref()?).map(|s| upgrade::format_of_scope(&s))) {
            Some(format) => format,
            None => return Some(Block::Format),
        },
    };
    let (a, b) = if comes { (mine.line.format.clone(), theirs) } else { (own, theirs) };
    if a == b {
        return None;
    }
    let (Some(a), Some(b)) = (upgrade::scope_of_format(&a), upgrade::scope_of_format(&b)) else { return Some(Block::Format) };
    match crosssaves::rule_for(game) {
        Some(rule) if crosssaves::verified(rule, a, b) => None,
        Some(rule) if rule.folders.contains_key(a) && rule.folders.contains_key(b) => Some(Block::Convert),
        _ => Some(Block::Format),
    }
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
    /// The devices that have it.
    pub devices: Vec<SyncDevice>,
    /// Why it can't be turned on.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub block: Option<Block>,
}

/// What names a version for the app: a player's line, else what kind of
/// install it is and which files it keeps.
fn id_of(v: &CardVersion) -> String {
    match &v.own {
        Some(own) if v.player => own.path().to_string(),
        _ => format!("{}/{}", v.kind.as_deref().unwrap_or_default(), v.def),
    }
}

/// The kinds of installs ([`upgrade::line_kind`]) a platform
/// ([`sync::platform`]) may be: Epic's and GOG's games are `pc` there.
fn may_be(platform: &str, kind: &str) -> bool {
    match platform {
        "pc" => matches!(kind, "pc" | "epic" | "gog"),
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
        if let Some(n) = versions.iter().position(|v| v.is(def, i.kind.as_deref())) {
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
    let mut of_versions: Vec<Vec<SyncDevice>> = vec![Vec::new(); h.versions.len()];
    for i in &installs {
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
        let on = with != With::Few && line.as_ref().is_some_and(|at| v.is_on(at));
        // Nobody has it any more.
        if devices.is_empty() && !v.player {
            continue;
        }
        let blocked = |at: &LineSpot| block(game, v, at);
        let alone = || v.home.as_ref().and_then(blocked);
        let steam = || (game.backup_only() || kept_by_steam(&installs, n)).then_some(Block::SteamCloud);
        out.versions.push(SyncVersion {
            id: id_of(v),
            platform: platform_of(v.kind.as_deref().unwrap_or("pc")),
            name: v.own.as_ref().filter(|_| v.player).and_then(|own| own.line.name.clone()),
            on,
            devices,
            block: if on { None } else { line.as_ref().map(blocked).unwrap_or_else(alone).or_else(steam) },
        });
    }
    // Those it syncs with first, the ones it can't last.
    out.versions.sort_by_key(|v| (!v.on, v.block.is_some()));
    Ok(out)
}
