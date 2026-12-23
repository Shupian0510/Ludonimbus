//! Save lines (docs/archive/plan-v2.md, section 7): the lines a game on this device
//! can follow ([`lines`]), the newest version of each of the others
//! ([`other_saves`]), taking one of those as the progress here
//! ([`take_from`]), and following another line ([`use_line`]).

use super::carry::{carrying_from, local_here, local_there, with_carried};
use super::gate::Gate;
use super::housekeeping::{best_effort_housekeeping, tell_base};
use super::incomplete::{incomplete_error, note_missing};
use super::lock::lock_game;
use super::publish::{flush, publish_aside, ready_to_write, May};
use super::queue::{make_aside, queue_dir, queued, Played, Shot};
use super::run::{fresh, missing_here, sync};
use super::session::Session;
use super::{base_manifest, local_of, log, note_replaced, platform, remember_base, Ctx, Outcome, Resolution};
use crate::cloud::decide::{self, Action};
use crate::cloud::saves;
use crate::cloud::v2::{self, Manifest, Origin};
use crate::cloud::{self, library, packs, Cloud};
use crate::config::{self, GameEntry};
use crate::paths;
use crate::snapshot::{self, SnapshotMeta, SnapshotSummary, Trigger};
use crate::state;
use crate::vv::{self, Vv};
use anyhow::{anyhow, bail, Result};
use chrono::Utc;
use serde::Serialize;
use ts_rs::TS;

/// Upload what waits for the cloud to the line the game follows now: the
/// first step of following another one. `beside` the history there where the
/// line is another version's, which doesn't go on from this one's any more;
/// the saves here went ahead by then ([`put_ahead`]).
pub(crate) fn flush_queue(cloud: &Cloud, game: &GameEntry, beside: bool) -> Result<()> {
    let mut line = cloud.open(&game.key)?;
    let dir = queue_dir(&game.key);
    let waiting = if beside { queued(&game.key)? } else { Vec::new() };
    // One whose manifest may be in the cloud already stays as it is there.
    for (mut m, _) in waiting.into_iter().filter(|(m, _)| !m.is_side() && line.view.get(&m.id).is_none() && !saves::was_shown(&dir, &m.id)) {
        m.side = true;
        m.vv = Vv::new();
        crate::util::atomic_write(&dir.join(format!("{}.json", m.id)), &serde_json::to_vec(&m)?)?;
    }
    flush(cloud, &mut line, Some(game), None)?;
    Ok(())
}

/// Forget what this device synced of the game: from here on it has synced
/// nothing yet ([`StartOver`]).
pub(crate) fn start_over(key: &str) -> Result<()> {
    StartOver::read(key)?.apply()
}

/// Forgetting what this device synced of a game, with what that needs of
/// the queue read first ([`StartOver::read`]): what can't be read then stops
/// it before anything changed. Removing a game changes Steam's launch
/// options in between, which the user would otherwise find given back while
/// the game stays.
pub(crate) struct StartOver {
    key: String,
    given: u64,
}

impl StartOver {
    /// How far this device counted its own versions stays: a count given out
    /// twice would make a newer version look like an older one. That takes in
    /// the versions of this device that wait in the queue, also one whose
    /// count the state never noted (the program that made it ended before it
    /// could). Saves played after this would otherwise be taken for what came
    /// after that one (`unnoted`, in the queue), when they may be another
    /// start. An error while a version that waits can't be read
    /// ([`queued`]); what waits stays as read here while the caller holds the
    /// game ([`lock_game`]).
    pub(crate) fn read(key: &str) -> Result<StartOver> {
        let device = config::load()?.device.id;
        let given = vv::max_count(queued(key)?.iter().map(|(m, _)| &m.vv), &device);
        Ok(StartOver { key: key.to_string(), given })
    }

    /// From here on the game has synced nothing yet on this device.
    pub(crate) fn apply(self) -> Result<()> {
        state::update_game(&self.key, |g| {
            g.counter = g.counter.max(self.given);
            g.last_synced_id = None;
            g.last_synced_hash = None;
            g.last_synced_vv = Vv::new();
            g.last_synced_by = String::new();
            g.last_synced_knows = Vv::new();
            g.published = 0;
            g.watched = None;
            g.was_steams = false;
            g.was_synced = false;
            g.last_synced_device = None;
            g.last_sync_at = None;
            g.line = None;
            g.conflict = None;
            g.last_error = None;
            g.replaced = None;
            g.auto = false;
            g.behind = None;
        })?;
        remember_base(&self.key, None);
        Ok(())
    }
}

/// The game goes to another save line, or its saves to another folder:
/// `change` says so in its settings, and there it has synced nothing yet
/// ([`start_over`]). The game afterwards.
///
/// In this order: they are two files, and the program can end between the
/// two writes. The game is then still where it was and compares its saves
/// anew, which asks at worst. The other way round it would be at the new
/// place with what it synced at the old one, and the saves here or there
/// could be replaced without asking.
pub(crate) fn start_over_at(key: &str, change: impl FnOnce(&mut GameEntry)) -> Result<GameEntry> {
    start_over(key)?;
    crate::join::change(key, change)
}

/// Which line the saves go to ahead of the game ([`put_ahead`]).
pub(crate) enum Ahead {
    /// The one of its own, which it left at this version.
    Home(Option<String>),
    /// Another version's. On the line in `line`, which it leaves, they are
    /// the version `base` (`same`), or were played on from that.
    Joins { line: String, base: Option<String>, same: bool },
}

/// Whether the saves here are what this device synced last on the line at
/// `place`: nothing was played since, or there are none.
pub(crate) fn is_as_synced(cloud: &Cloud, game: &GameEntry, place: &saves::Place) -> Result<bool> {
    let local = local_here(Some(cloud), game, Some((place, &cloud.peek_line(place)?)), true)?;
    Ok(local.is_empty() || state::game(&game.key).last_synced_hash == Some(local.hash))
}

/// Whether saves of the game are gone from this device ([`missing_here`]), or
/// their folder is. It stays on its line then: that is where they are taken
/// back from.
pub(crate) fn are_gone(cloud: &Cloud, game: &GameEntry) -> Result<bool> {
    let st = state::game(&game.key);
    if st.last_synced_id.is_none() {
        return Ok(false);
    }
    if crate::join::folder_ready(game).is_err() {
        return Ok(true);
    }
    let place = match &st.line {
        Some(l) => saves::Place { game: l.game.clone(), line: l.line.clone(), folders: l.folders.clone(), dirs: l.dirs.clone() },
        None => saves::Place::of_key(&game.key),
    };
    let local = local_here(Some(cloud), game, Some((&place, &cloud.peek_line(&place)?)), false)?;
    Ok(missing_here(&local, &st))
}

/// [`Ahead::Joins`] for a game that leaves the line at `place`.
pub(crate) fn leaving(cloud: &Cloud, game: &GameEntry, place: &saves::Place) -> Result<Ahead> {
    let same = is_as_synced(cloud, game, place)?;
    Ok(Ahead::Joins { line: place.dir().to_string(), base: state::game(&game.key).last_synced_id, same })
}

/// The saves here go on the line at `place` before anything says that the game
/// goes there: were this device cut off in between and never used again,
/// nobody would look for them on the line it leaves. `game`: as it will be
/// there.
///
/// On another version's line they are one more newest version, which counts
/// for nobody before the card says that this version syncs there
/// ([`v2::JOINS`]). On the line of its own they go on from where it left,
/// while that is still its newest. What the line has already isn't put there
/// again. `may` is asked before anything is sent. Returns the version that
/// holds them, if there is anything on the line yet, and whether it was put
/// there now.
pub(crate) fn put_ahead(ctx: &Ctx, cloud: &Cloud, game: &GameEntry, place: &saves::Place, how: Ahead, may: May) -> Result<Option<(String, bool)>> {
    cloud.writable()?;
    let (all, view, key) = (cloud.peek(place)?, cloud.peek_line(place)?, game.key.as_str());
    let heads: Vec<_> = view.head_entries().collect();
    if heads.is_empty() {
        return Ok(None);
    }
    let local = local_there(cloud, game, (place, &view))?;
    if local.is_empty() {
        return Ok(None);
    }
    let me = cloud.device_id();
    let (from, joins) = match &how {
        // Nobody went on there since, or this device was cut off here before.
        Ahead::Home(left) => (heads.first().copied().filter(|h| heads.len() == 1 && (Some(&h.id) == left.as_ref() || h.device_id == me)), None),
        Ahead::Joins { line, base, same } => {
            // The copy of what they were played on from, put there by another
            // device of this version.
            let copy = all.snapshots.iter().rfind(|e| base.is_some() && e.joins_from().is_some_and(|j| &j.line == line && &j.same == base));
            if let Some(copy) = copy.filter(|_| *same) {
                return Ok(Some((copy.id.clone(), false)));
            }
            // Cut off here before: on from what this one put there then.
            let mine = all.snapshots.iter().rfind(|e| e.joins() && e.device_id == me);
            (mine.or(copy), Some(v2::Joins { line: line.clone(), same: base.clone().filter(|_| *same) }))
        }
    };
    let there = view.snapshots.iter().filter(|e| !e.is_side() && goes_on_from(&view, e)).chain(from).find(|e| e.content_hash == local.hash);
    if let Some(there) = there {
        return Ok(Some((there.id.clone(), false)));
    }
    // It has in it what the saves here went on from, on whatever line that was.
    let mut knows = super::local_in(game, &local, &state::game(key), &view).base.map(|b| b.knows).unwrap_or_default();
    if let Some(from) = from {
        knows.join(&view.known(&from.id));
    }
    let shot = Shot { bases: from.iter().map(|e| e.vv.clone()).collect(), knows, parent: from.map(|e| e.id.clone()), trigger: Some(Trigger::SyncNow), ..Shot::default() };
    let work = saves::Workspace::new(&paths::staging_dir())?;
    let dir = work.path();
    let mut m = make_aside(ctx, game, place, &view, &local, &shot, dir)?;
    if let Some(joins) = joins {
        m.extra.extend(cloud.labels_ahead(game, place, joins)?.into_iter().map(|(k, v)| (k.to_string(), v)));
        crate::util::atomic_write(&dir.join(format!("{}.json", m.id)), &serde_json::to_vec(&m)?)?;
    }
    // Its count is given to no other saves of this device.
    let count = m.vv.get(me);
    state::update_game(key, |g| g.counter = g.counter.max(count))?;
    let mut line = cloud.open_at(key, place.clone())?;
    publish_aside(cloud, &mut line, &mut m, dir, local.pack_files(), may, &std::cell::Cell::new(false))?;
    log(format!("{key}: {} is on {} before the game goes there", m.id, place.dir()));
    Ok(Some((m.id, true)))
}

/// Whether the line went on from the save `e`, or `e` is a newest one still.
/// Not when a newest one only counts it: the version whose line it is saves
/// over what another version left there, without having had it.
fn goes_on_from(view: &cloud::line::LineView, e: &v2::IndexEntry) -> bool {
    view.head_entries().any(|head| {
        let back = std::iter::successors(Some(head), |x| x.parent.as_deref().and_then(|p| view.get(p)));
        back.take(view.snapshots.len()).any(|x| x.content_hash == e.content_hash)
    })
}

/// The game is back on a line it left ([`crate::versions`]), which had the
/// version `left` as its newest then. When that is still so, nobody went on
/// there, and the saves here are what came after it: the next sync uploads
/// them on top, without a question. Otherwise it is a first sync like any
/// other.
pub(crate) fn resume(cloud: &Cloud, key: &str, left: Option<&str>) -> Result<()> {
    let Some(left) = left else { return Ok(()) };
    let line = cloud.open(key)?;
    let usable = line.view.usable();
    let heads: Vec<_> = usable.head_entries().collect();
    if let [head] = heads[..] {
        if head.id == left {
            super::mark_synced(key, decide::Base::of(head, &usable), &head.device_name, cloud.device_id(), &[])?;
        }
    }
    Ok(())
}

/// A save line a game on this device can follow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "SaveLine")]
pub struct LineInfo {
    pub id: String,
    /// What a device called the line it keeps to itself. Empty for the
    /// shared line.
    pub name: String,
    /// The line the game's devices share.
    pub shared: bool,
    /// The line the game follows on this device.
    pub current: bool,
    /// The devices on it, by name, as far as each has told the cloud.
    pub devices: Vec<String>,
    /// The same, one for each version of the game a device has on it.
    pub members: Vec<LineMember>,
}

/// One version of a game on one device, on a save line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct LineMember {
    pub device: String,
    /// [`platform`]; empty when the device hasn't said (a record written
    /// before it did).
    pub platform: String,
    /// It is this device.
    pub here: bool,
    /// What kind of device it is ([`crate::cloud::DeviceInfo::kind`]); empty
    /// when its record doesn't say.
    pub kind: String,
}

/// Which save line a game follows on this device (docs/archive/plan-v2.md,
/// section 7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LineChoice {
    /// The line the devices with this version of the game share.
    Shared,
    /// A line of this device's own. `name` is what other devices see it as;
    /// without one, the device's name.
    Independent { name: Option<String> },
    /// A line another device keeps to itself ([`LineInfo::id`]).
    Follow { line: String },
}

/// Whose save line a game follows on this device, as far as other devices
/// are concerned: what making a version current here does to them (it
/// becomes that line's newest version, docs/archive/plan-v2.md, section 9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum LineKind {
    /// The line the game's devices share: they all get it next.
    Shared,
    /// A line of this device's own: no other device follows it.
    Own,
    /// A line another device keeps to itself: that device gets it next.
    Follow,
}

/// [`LineKind`] of the line `game` follows on this device. No request:
/// what this device chose and remembers.
pub fn line_kind(cfg: &config::AppConfig, game: &GameEntry) -> LineKind {
    let want = cloud::wanted_line(cfg, game, Some(&state::game(&game.key)));
    if !cloud::is_device_line(&want) {
        LineKind::Shared
    } else if want == cloud::own_line_id(&cfg.device.id, &game.key) {
        LineKind::Own
    } else {
        LineKind::Follow
    }
}

/// The save lines the game can follow on this device: the shared one first,
/// then each line a device keeps to itself. The line it follows now is
/// always among them, in the cloud yet or not.
pub fn lines(ctx: &Ctx, game: &GameEntry) -> Result<Vec<LineInfo>> {
    let cloud = ctx.cloud()?;
    let here = cloud.place(&game.key)?;
    let known = cloud.lines_of(&game.key)?;
    let devices = cloud.list_devices().unwrap_or_default();
    let (own_id, own_name) = ctx.device();
    let me = || LineMember { device: own_name.to_string(), platform: platform(game), here: true, kind: crate::handheld::device_kind().to_string() };
    // A device with two versions of the game on one line is named once.
    let names = |members: &[LineMember]| {
        let mut out: Vec<String> = Vec::new();
        for m in members {
            if !out.contains(&m.device) {
                out.push(m.device.clone());
            }
        }
        out
    };
    let mut out: Vec<LineInfo> = known
        .iter()
        .map(|l| {
            let current = l.path == here.dir();
            // This device's own record may be hours old: it is where the
            // game says it is.
            let mut members: Vec<LineMember> = devices
                .iter()
                .filter(|d| d.id != own_id)
                .flat_map(|d| {
                    d.installs.iter().filter(|i| i.dir == l.path).map(|i| LineMember {
                        device: d.name.clone(),
                        platform: i.platform.clone(),
                        here: false,
                        kind: d.kind.clone().unwrap_or_default(),
                    })
                })
                .collect();
            if current {
                members.push(me());
            }
            members.dedup();
            LineInfo {
                id: l.id.clone(),
                name: l.name.clone().unwrap_or_default(),
                // A player's line of a Switch, while the game syncs on it.
                shared: l.scope != v2::SCOPE_INDEPENDENT || (current && !cloud::is_device_line(&l.id)),
                current,
                devices: names(&members),
                members,
            }
        })
        .collect();
    out.sort_by_key(|l| !l.shared);
    if !out.iter().any(|l| l.shared) {
        let current = here.line == library::MAIN_LINE && !out.iter().any(|l| l.current);
        let members = if current { vec![me()] } else { Vec::new() };
        out.insert(0, LineInfo { id: library::MAIN_LINE.to_string(), name: String::new(), shared: true, current, devices: names(&members), members });
    }
    if !out.iter().any(|l| l.current) {
        out.push(LineInfo {
            id: here.line.clone(),
            name: own_name.to_string(),
            shared: false,
            current: true,
            devices: vec![own_name.to_string()],
            members: vec![me()],
        });
    }
    Ok(out)
}

/// The newest version of a save line of the game that this device does
/// not follow.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct OtherSave {
    /// [`LineInfo::id`].
    pub line: String,
    /// What a device called the line it keeps to itself; empty for the
    /// shared line.
    pub name: String,
    pub shared: bool,
    pub snapshot: SnapshotSummary,
}

/// The newest version of every other save line the game could follow
/// ([`lines`]): the shared one when this device keeps its saves to itself,
/// and the lines other devices keep. What [`take_from`] can bring here.
/// Each line costs what opening a line costs (a listing, and its index
/// when the listing is new to this device). A line that has forked, or has
/// nothing yet, is left out.
pub fn other_saves(ctx: &Ctx, game: &GameEntry) -> Result<Vec<OtherSave>> {
    let cloud = ctx.cloud()?;
    let mut out = Vec::new();
    for (line, place) in cloud.other_lines(&game.key)? {
        // A newest version that misses a pack is nothing to take.
        let view = cloud.peek(&place)?.usable();
        let Some(head) = view.head() else { continue };
        out.push(OtherSave {
            line: line.id.clone(),
            name: line.name.clone().unwrap_or_default(),
            shared: line.scope != v2::SCOPE_INDEPENDENT,
            snapshot: SnapshotSummary::of(head, true),
        });
    }
    Ok(out)
}

/// Make a version of another save line of the game the progress here
/// (docs/archive/plan-v2.md, section 9: "copy"). The saves here are kept beside the
/// history first, then replaced by that version, and the result is the
/// newest version of the line this device follows; the line it came from
/// stays as it is. The new version says where it came from.
pub fn take_from(ctx: &Ctx, game: &GameEntry, line: &str, id: &str) -> Result<Outcome> {
    let _lock = lock_game(&game.key, &Gate::default())?;
    let game = &fresh(ctx, game);
    let cloud = ctx.cloud()?;
    let mut s = Session::open(ctx, cloud, game)?;
    flush(cloud, &mut s.line, Some(game), None)?;
    let Some((_, place)) = cloud.other_lines(&game.key)?.into_iter().find(|(l, _)| l.id == line) else {
        bail!(crate::tr!("云端没有这份存档了", "The cloud doesn't have these saves any more"));
    };
    let mut view = cloud.peek(&place)?;
    let target = view.get(id).cloned().ok_or_else(|| anyhow!(crate::tr!("云端找不到这个版本", "This version wasn't found in the cloud")))?;
    if !target.unsupported().is_empty() {
        bail!(crate::tr!(
            "这个版本是更新版本的 Ludonimbus 存的，这台设备上的 Ludonimbus 需要先更新",
            "This version was saved by a newer Ludonimbus. Update Ludonimbus on this device first"
        ));
    }
    if target.is_incomplete() {
        bail!(incomplete_error());
    }
    cloud.check_own(&game.key, &place, &view, id)?;
    let local = s.local()?;
    let before = state::game(&game.key).last_synced_id;
    let back = s.protect(&local, Trigger::PreRestore)?;
    let manifest = saves::manifest(cloud.files(), &place, &view, id)?;
    let meta = SnapshotMeta::of(&manifest, &game.key, None);
    let all = meta.files.clone();
    crate::join::no_place(game, &all)?;
    let files = crate::join::held(game, &all);
    // Another line's version: folders worked out for it serve this copy only.
    let how = snapshot::Restore { scanned: meta.scanned.as_ref(), ..Default::default() };
    let only: Option<Vec<String>> = (files.len() != all.len()).then(|| files.iter().map(|f| f.path.clone()).collect());
    let work = paths::staging_dir().join(format!("take-{id}"));
    let _ = std::fs::remove_dir_all(&work);
    let dir = work.join("files");
    let result = saves::fetch(cloud.files(), &place, &view, &manifest, only.as_deref(), &dir, &work.join("packs"))
        .and_then(|_| snapshot::apply_dir(&dir, &files, &how, game));
    let _ = std::fs::remove_dir_all(&work);
    if let Some(missing) = result.as_ref().err().and_then(packs::missing_pack) {
        let pack = missing.pack.clone();
        let mut cache = cloud::line::LineCache { snapshots: view.snapshots.iter().map(|s| (s.id.clone(), s.clone())).collect(), ..Default::default() };
        note_missing(cloud, &place, &mut cache, Some(&mut view), id, &pack);
    }
    // The game page asks only for the line this device follows: for a copy
    // from another line, the user adds the folder to the game's locations.
    if result.as_ref().err().and_then(crate::placement::place_needed).is_some() {
        bail!(crate::tr!(
            "这个版本的存档文件在这台设备上没有对应的文件夹。在游戏设置的「存档位置」里加上这台设备放存档的文件夹，再试一次。什么也没有写入",
            "The save files of this version have no folder on this device. Add the folder this device keeps the saves in to the game's \"Save locations\" and try again. Nothing was written"
        ));
    }
    let left_out = result?;
    log(format!("{}: took {id} of the line {line} ({})", game.key, target.device_name));
    // The files of that version that are not among the saves here go along
    // from it (the game's lines share their packs): the copy is that
    // version, not part of it beside files of the version it replaces. A
    // version that shares another platform's line keeps that platform's
    // files of the line it is on.
    let after = match crate::join::by_rule(game) {
        Some(_) => s.local()?,
        None => carrying_from(Some(cloud), game, Some((&place, &view)), &manifest, &left_out, &[], true, snapshot::local_state(game)?)?,
    };
    let loc = local_of(&after, &state::game(&game.key));
    let Action::Push { bases, parent, knows } = decide::settle(&loc, &s.line.view) else { return Ok(Outcome::NothingToSave) };
    let origin = Origin { game: place.game.clone(), line: place.line.clone(), snapshot: id.to_string(), how: "copy".to_string(), extra: v2::Extra::new() };
    let played = Played::Was(target.playtime());
    let outcome = s.push(&after, Shot { bases, knows, parent, trigger: Some(Trigger::Restore), origin: Some(origin), played, ..Shot::default() }, false)?;
    if let Outcome::Uploaded { id: made } | Outcome::Queued { id: made, .. } = &outcome {
        note_replaced(&game.key, back, made, &target.device_name);
    }
    tell_base(ctx, cloud, &game.key, before.as_deref(), &s.line.view, after.total_size);
    best_effort_housekeeping(ctx, cloud, game);
    Ok(outcome)
}

fn set_line(key: &str, line: &str) -> Result<()> {
    config::update(|c| match c.games.iter_mut().find(|g| g.key == key) {
        Some(g) => {
            g.line = Some(line.to_string());
            Ok(())
        }
        None => bail!(crate::tr!("没有找到游戏 {key}", "The game {key} wasn't found")),
    })
}

/// Make the game follow another save line on this device.
///
/// What waits for the cloud is uploaded to the line the game leaves first;
/// when that can't be done now, nothing changes. The line it leaves stays
/// as it is.
///
/// - [`LineChoice::Independent`]: the line of this device's own continues
///   with the saves that are here now (a new line begins with them). The
///   version says which one of the line it left it was, and a large save
///   brings no content along that the cloud already has.
/// - [`LineChoice::Shared`]: the line the devices with this version of the
///   game sync on, which may be another version's ([`crate::versions`]).
///   This one and [`LineChoice::Follow`]: as on a device that syncs the
///   game for the first time. Saves that differ from the line's
///   newest version are a conflict the user settles ([`Outcome::Conflict`],
///   then [`sync`] with the choice); the side that loses stays in the cloud.
///
/// Choosing the line the game is on already changes nothing but its name
/// (`Independent` with one), and settles the choice: the device's default
/// no longer applies to this game.
pub fn use_line(ctx: &Ctx, game: &GameEntry, choice: LineChoice) -> Result<Outcome> {
    if crate::pause::is_paused() {
        return Err(crate::pause::Paused.into());
    }
    let _lock = lock_game(&game.key, &Gate::default())?;
    let game = &fresh(ctx, game);
    let cloud = ctx.cloud()?;
    let key = game.key.as_str();
    let from = cloud.following(key);
    if choice == LineChoice::Shared && cloud::is_device_line(&from) {
        flush_queue(cloud, game, false)?;
        let game = &crate::versions::rejoin(ctx, game)?;
        log(format!("{key}: syncs with the other devices again (was on {from})"));
        let outcome = sync(ctx, game, Resolution::Auto, Trigger::SyncNow)?;
        tell_devices(ctx, cloud);
        return Ok(outcome);
    }
    let to = match &choice {
        // Already: on the shared line of its record, or of a player.
        LineChoice::Shared => from.clone(),
        LineChoice::Independent { .. } => cloud::own_line_id(cloud.device_id(), key),
        LineChoice::Follow { line } => line.clone(),
    };
    let staying = to == from;
    let mut local = snapshot::local_state(game)?;
    // Where the saves here come from, and what they can share content with.
    let mut carried: (Option<Origin>, Option<Manifest>) = (None, None);
    if !staying {
        let mut old = cloud.open(key)?;
        flush(cloud, &mut old, Some(game), None)?;
        // Another platform's files go along to the line it continues on.
        local = with_carried(Some(cloud), game, Some((&old.place, &old.view)), true, local)?;
        if to != library::MAIN_LINE && !matches!(choice, LineChoice::Independent { .. }) && !cloud.lines_of(key)?.iter().any(|l| l.id == to) {
            bail!(crate::tr!("云端没有这份存档了", "The cloud doesn't have these saves any more"));
        }
        let st = state::game(key);
        let origin = st.last_synced_id.clone().map(|snapshot| Origin {
            game: old.place.game.clone(),
            line: old.place.line.clone(),
            snapshot,
            how: "copy".to_string(),
            extra: v2::Extra::new(),
        });
        carried = (origin, base_manifest(key, &st, local.total_size));
    }
    if staying {
        set_line(key, &to)?;
    } else {
        start_over_at(key, |g| g.line = Some(to.clone()))?;
        log(format!("{key}: follows the save line {to} now (was {from})"));
    }
    cloud.follow(key, &to);
    let game = &GameEntry { line: Some(to), ..game.clone() };
    let outcome = match choice {
        LineChoice::Independent { name } => {
            // The line is in the game's record from here on, where the
            // other devices see it and can follow it.
            let mut s = Session::open(ctx, cloud, game)?;
            ready_to_write(cloud, &mut s.line, Some(game))?;
            if let Some(name) = name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
                cloud.name_line(key, name)?;
            }
            let loc = local_of(&local, &state::game(key));
            match decide::decide(&loc, &s.line.view) {
                Action::Push { .. } | Action::Conflict { .. } if !staying => match decide::settle(&loc, &s.line.view) {
                    Action::Push { bases, parent, knows } => {
                        let (origin, base) = carried;
                        let pushed = s.push(&local, Shot { bases, knows, parent, trigger: Some(Trigger::SyncNow), origin, base, ..Shot::default() }, false)?;
                        best_effort_housekeeping(ctx, cloud, game);
                        pushed
                    }
                    _ => Outcome::NothingToSave,
                },
                _ => sync(ctx, game, Resolution::Auto, Trigger::SyncNow)?,
            }
        }
        _ => sync(ctx, game, Resolution::Auto, Trigger::SyncNow)?,
    };
    if !staying {
        tell_devices(ctx, cloud);
    }
    Ok(outcome)
}

/// The other devices list who is on which line: tell them now rather than at
/// the next of this device's regular updates.
pub(crate) fn tell_devices(ctx: &Ctx, cloud: &Cloud) {
    if cloud.put_device(&cloud::device_info(&ctx.cfg)).is_ok() {
        let _ = state::update(|s| s.device_seen_at = Some(Utc::now()));
    }
}
