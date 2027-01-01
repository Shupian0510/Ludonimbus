//! Syncing one game: what this device does about what [`cloud::decide`]
//! says.
//!
//! The decision itself is one table, in [`cloud::decide`]; reading and
//! writing a save line is [`cloud::saves`]. This module is the part with
//! side effects on this device: scanning the saves, remembering what was
//! synced, replacing the saves with a version from the cloud, and the queue
//! of versions the cloud doesn't have yet.
//!
//! **The queue.** Every new version is first put on this device's disk,
//! complete ([`cloud::saves::stage`]), and uploaded from there. When the
//! cloud can't be reached it simply stays; the next sync uploads what waits
//! before it does anything else. The device counts as synced to a version
//! from the moment it is in the queue, so playing on while offline builds
//! one version on the other. A version leaves the queue once its manifest
//! and every pack it names are in the cloud; one that can never be complete
//! any more is set aside on this device ([`set_aside`]).
//!
//! **Versions that miss a pack** (docs/archive/plan-v2.md, section 3.4). One found
//! when it is fetched is marked in the cloud ([`cloud::saves::mark`]) and
//! the decision made again without it; no device takes it while it is
//! marked. After playing, this device puts back what the marked versions it
//! wrote, or whose saves it has, lack ([`repair_marked`]); one it wrote and
//! can't repair goes to 「最近删除」. A device whose base changed tells the
//! others at once when the save is large ([`tell_base`]).
//!
//! **Nothing is lost by a sync.** Before saves on this device are replaced,
//! they go to the cloud as a snapshot kept beside the history, unless the
//! cloud already has the same content. Two devices that both played are a
//! conflict the user settles; the side that loses stays in the cloud.
//!
//! Versions the user deletes go to 「最近删除」 first and are purged after
//! `cloud::TRASH_DAYS` days. What else goes away, and when, is
//! [`cloud::retention`].
//!
//! **Which line.** A game syncs with the save line it follows on this
//! device: the one its devices share, or one a device keeps to itself
//! ([`lines`], [`use_line`]). Everything above is about that line.
//!
//! **Not waiting.** Playing doesn't wait for the cloud unless there really
//! is newer progress to get (docs/archive/plan-v2.md, section 5.5). Whoever waits
//! for a sync can stop waiting ([`Gate`]); a sync given up never replaces
//! the save files afterwards. That is safe because of the version vectors:
//! what wasn't waited for is at worst a fork the user is asked about later,
//! never saves silently overwritten. One sync of a game runs at a time on
//! a device, across processes ([`lock_game`]), and a sync after playing the
//! launch wrapper didn't wait for is finished by someone else
//! ([`finish_owed`]).
//!
//! **Where things are.** This file has the types callers use and what this
//! device remembers of what it synced. The rest is in parts, each with its
//! own notes: `run` (one sync, and [`check`]), `session` (the steps a sync
//! is made of), `queue` and `publish` (the versions waiting on this device,
//! and uploading them), `carry` (another platform's files on a line),
//! `incomplete` (versions that miss a pack), `housekeeping` (what a sync
//! does besides the saves), `playing` (uploading while the game is played),
//! `gate` and `lock` (not waiting, one sync at a time), `withheld` (what
//! 「全部同步」 leaves alone), `watched` (what was seen of a session: what its
//! saves went on from), `versions` (what the user does with versions) and
//! `savelines`.

pub mod auto;
mod carry;
mod gate;
mod housekeeping;
mod incomplete;
mod lock;
mod own;
mod playing;
mod publish;
mod queue;
mod run;
mod savelines;
mod session;
mod versions;
mod watched;
mod withheld;

pub use carry::{carried_for, saves_version, too_new};
pub use gate::{Gate, Phase};
pub use incomplete::{dismiss_unsent, export_unsent, unsent};
pub use lock::{backlog, finish_owed, is_owed, lock_game, owe, owe_passive, owed_keys, sync_running, Backlog, BacklogState, GameLock};
pub use own::Came;
pub use playing::{checkpoint, Change, Checkpoint, Kept, Marks, Terms};
pub use publish::{drop_pending, flush_pending, upload_pending};
pub(crate) use queue::anything_waits;
pub use queue::{pending_keys, pending_metas, pending_zips, queue_files, queue_files_carrying, queued_bases, Foreign};
pub(crate) use run::fresh;
pub use run::{check, note_there, pulls_by_itself, sync, sync_again, sync_with, upload};
pub(crate) use savelines::{flush_queue, resume, start_over_at, tell_devices, StartOver};
pub use savelines::{line_kind, lines, other_saves, take_from, use_line, LineChoice, LineInfo, LineKind, LineMember, OtherSave};
pub use versions::{
    apply_external, backup_now, backup_while, delete_snapshot, delete_snapshots, deleted_snapshots, export_snapshot, keep_snapshots, purge_deleted, restore,
    restore_deleted, set_snapshot_flags, undo, undoable, CopyOf, Refused,
};
pub(crate) use watched::taken_over;
pub use watched::{note_end, note_end_soon, note_looked, note_start, note_start_as, note_start_soon, AtStart};
pub use withheld::{next_of, Withheld};

pub use crate::cloud::decide::WhoChanged;
use crate::cloud::decide::{self, Action, Base, Local};
use crate::cloud::known::Known;
use crate::cloud::line::LineView;
use crate::cloud::lineage::There;
use crate::cloud::v2::{IndexEntry, Manifest};
use crate::cloud::{self, packs, Cloud};
use crate::config::{self, AppConfig, GameEntry};
use crate::snapshot::{self, LocalState, SnapshotSummary};
use crate::state::{self, GameState, Watched};
use crate::vv::Vv;
use crate::{logger, moment, paths, util};
use anyhow::{anyhow, Result};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use ts_rs::TS;

// The notes in this file name these; only the documentation needs them here.
#[cfg(doc)]
use housekeeping::tell_base;
#[cfg(doc)]
use incomplete::{repair_marked, set_aside};

/// A device that has not synced a game for this long uploads everything
/// again instead of building on what it synced last: the cloud no longer
/// keeps that version for it (docs/archive/plan-v2.md, section 5.4).
const BASE_DAYS: i64 = 60;

/// The note a snapshot was given when it was made, in its manifest.
const COMMENT: &str = "comment";

pub struct Ctx {
    pub cfg: AppConfig,
    cloud: Option<Cloud>,
    cloud_error: Option<String>,
}

impl Ctx {
    pub fn load() -> Result<Ctx> {
        Ok(Self::from_config(config::load()?))
    }

    pub fn from_config(cfg: AppConfig) -> Ctx {
        let (cloud, cloud_error) = match cloud::open(&cfg) {
            Ok(c) => (c, None),
            Err(e) => (None, Some(format!("{e:#}"))),
        };
        Ctx { cfg, cloud, cloud_error }
    }

    /// With a cloud the caller opened itself, whatever the config says.
    pub fn with_cloud(cfg: AppConfig, cloud: Cloud) -> Ctx {
        let cloud = cloud.for_config(&cfg);
        Ctx { cfg, cloud: Some(cloud), cloud_error: None }
    }

    pub fn cloud(&self) -> Result<&Cloud> {
        if let Some(c) = self.cloud.as_ref() {
            return Ok(c);
        }
        match &self.cloud_error {
            Some(e) => Err(anyhow!("{e}")),
            None => Err(anyhow!(cloud::NotConfigured)),
        }
    }

    pub fn has_cloud(&self) -> bool {
        self.cloud.is_some()
    }

    pub fn game(&self, key: &str) -> Result<GameEntry> {
        self.cfg.require_game(key).cloned()
    }

    /// This context with `g` among its games while it is used: a game outside
    /// the library a conversion reads or writes ([`crate::installs::entry`]).
    /// Nothing is saved.
    pub fn with_game(mut self, g: GameEntry) -> Ctx {
        self.cfg.games.retain(|x| x.key != g.key);
        self.cfg.games.push(g);
        self
    }

    fn device(&self) -> (&str, &str) {
        (&self.cfg.device.id, &self.cfg.device.name)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    NoCloud,
    /// No saves locally or in the cloud.
    Empty,
    /// Local saves exist, cloud has nothing yet.
    NotUploaded,
    Synced,
    LocalChanged,
    CloudNewer,
    /// No local saves, the cloud has some (e.g. reinstalled game).
    CanRestore,
    /// No local saves, or (`localFiles` over 0) a folder some of them belong
    /// in isn't there, while this device synced them before: they were
    /// deleted, or the drive they are on isn't there. That is never uploaded
    /// as files deleted, and nothing is written back by itself after playing
    /// or in the background: the user takes them back (「取回」), or a game
    /// started through Steam gets them before it starts.
    SavesMissing,
    Conflict,
    Offline,
    Error,
}

impl From<decide::Status> for Status {
    fn from(s: decide::Status) -> Self {
        match s {
            decide::Status::Empty => Status::Empty,
            decide::Status::NotUploaded => Status::NotUploaded,
            decide::Status::Synced => Status::Synced,
            decide::Status::LocalChanged => Status::LocalChanged,
            decide::Status::CloudNewer => Status::CloudNewer,
            decide::Status::CanRestore => Status::CanRestore,
            decide::Status::Conflict => Status::Conflict,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct StatusReport {
    pub status: Status,
    pub message: Option<String>,
    pub local_files: usize,
    pub local_size: u64,
    /// The content of the saves here as the line compares them: what a
    /// choice the user makes from this report carries ([`Seen::local`]).
    pub local_hash: Option<String>,
    /// When the newest save file here was written; `None` without saves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub local_at: Option<DateTime<Utc>>,
    /// The cloud's version the comparison is about ([`offered`]): the one
    /// 「取回」 takes, the one a conflict sets against the saves here, else
    /// the line's newest. What the app shows as the cloud's side, and what
    /// a choice made from it carries ([`Seen::cloud`]).
    pub head: Option<SnapshotSummary>,
    pub snapshot_count: usize,
    pub last_synced_id: Option<String>,
    pub last_sync_at: Option<DateTime<Utc>>,
    pub pending: usize,
    pub checked_at: DateTime<Utc>,
    /// At [`Status::Conflict`]: see [`Outcome::Conflict`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub older_app: Option<String>,
    /// At [`Status::Conflict`]: see [`Outcome::Conflict`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub who_changed: Option<WhoChanged>,
    /// The game version that saved `head` on another platform, when that is
    /// newer than the one that wrote the saves here and the game's rule says
    /// an older game can't load it ([`too_new`]): a sync nobody chose
    /// doesn't take it, and the app says so before the user does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub too_new: Option<String>,
    /// The line's newest version is marked as missing a content pack: no
    /// device takes it until the pack is back ([`cloud::saves::mark`]), and
    /// `status` is worked out without it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub incomplete: bool,
    /// The folders here that saves of the game belong in and that aren't
    /// there or can't be read, while others of its saves are here
    /// ([`snapshot::missing_folders`]): what is missing at
    /// [`Status::SavesMissing`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
}

/// Keep what a check found, for whoever shows the game next.
pub fn note_check(key: &str, report: &StatusReport) {
    let v = serde_json::to_value(report).ok();
    let _ = state::update_game(key, |g| g.last_check = v);
}

/// What the user saw when they chose between the saves here and the
/// cloud's (a conflict card, 「取回」, the question before launch): the
/// cloud's version they were shown ([`StatusReport::head`], or the one an
/// [`Outcome::Conflict`] names) and the content of the saves here then
/// ([`StatusReport::local_hash`]). A choice that carries it is done only
/// while both still hold; otherwise nothing is written and the sync says
/// so ([`Outcome::Changed`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Seen {
    /// The id of the cloud's version shown.
    pub cloud: String,
    /// The content hash of the saves here when they were compared.
    pub local: String,
}

/// What a sync does when the saves here and the cloud's differ.
///
/// A side the user picked carries what they saw (`Some(seen)`, [`Seen`]):
/// the cloud's version they were shown is the one taken, and only while it
/// is still the one the comparison is about and the saves here are as they
/// were. `None` is a choice made without that (the command line, Steam
/// plugins older than local API 7): the cloud's side is the version the
/// conflict noted while it still is a newest version, else the newest one
/// whose saves differ from the ones here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolution {
    /// Nobody chose: what the line says, and what the game allows by
    /// itself (`run`).
    Auto,
    /// The saves here become the newest version.
    UseLocal(Option<Seen>),
    /// The saves here are replaced by the cloud's version.
    UseCloud(Option<Seen>),
}

impl Resolution {
    /// What the user saw, for a side picked with it.
    pub fn seen(&self) -> Option<&Seen> {
        match self {
            Resolution::UseLocal(s) | Resolution::UseCloud(s) => s.as_ref(),
            Resolution::Auto => None,
        }
    }
}

/// Why a sync nobody chose left a newer version in the cloud instead of
/// writing it into the saves here ([`Outcome::Skipped`]). The user can
/// still take it; the app says first what this reason means for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Skip {
    /// Steam Cloud keeps this game's saves ([`GameEntry::backup_only`]):
    /// Steam brings the progress, Ludonimbus keeps the history.
    SteamCloud,
    /// It would go into the Xbox app's containers, which is experimental
    /// and done only when the user says so.
    XboxContainers,
    /// It was saved on another platform by a newer game than the one here
    /// ([`too_new`]): `version`, that game's version.
    TooNew { version: String },
    /// The game doesn't start through Steam, or the sync ran in the
    /// background: newer saves are written only when the user takes them
    /// (docs/archive/plan-positioning.md, section 2).
    NotByItself,
    /// Saves here are gone, all of them or some
    /// ([`Status::SavesMissing`]): they are written back only when the user
    /// takes them, or before the game starts through Steam. When only those
    /// are missing, `cloud` is the version this device is at.
    SavesMissing,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Outcome {
    /// The saves here are what the line has: nothing to do.
    UpToDate,
    Uploaded {
        id: String,
    },
    /// Snapshot created but the cloud is unreachable; uploaded later.
    Queued {
        id: String,
        reason: String,
    },
    /// The saves here were replaced by version `id`.
    Pulled {
        id: String,
        device: String,
        created_at: DateTime<Utc>,
    },
    Conflict {
        local_files: usize,
        local_size: u64,
        /// The content of the saves here, for the choice ([`Seen::local`]).
        local_hash: String,
        /// When the newest save file here was written.
        local_at: Option<DateTime<Utc>>,
        /// The cloud's side of the choice ([`Seen::cloud`]).
        cloud: SnapshotSummary,
        /// Asked only because another device made its version with an older
        /// Ludonimbus, which doesn't say whether it went on from the saves
        /// here: that device's name. It may be up to date by now
        /// ([`decide::older_app`]).
        older_app: Option<String>,
        /// What the user is told of how the two came to differ. Without saves
        /// here (`local_files`) only the cloud's can be used.
        who_changed: WhoChanged,
    },
    /// A newer version, or what is missing here of the one this device is at
    /// ([`Skip::SavesMissing`]), stayed in the cloud and nothing was written
    /// here, because of `why`; `cloud` is that version.
    Skipped {
        why: Skip,
        cloud: SnapshotSummary,
    },
    /// What the user chose from is no longer so ([`Seen`]): the cloud's
    /// version they were shown isn't the one the comparison is about any
    /// more (another device uploaded since), or the saves here changed
    /// (`local`). Nothing was written; the user looks again and chooses
    /// again. `cloud`: the cloud's side as it is now.
    Changed {
        cloud: Option<SnapshotSummary>,
        local: bool,
    },
    NothingToSave,
    NoCloud,
    Offline {
        message: String,
    },
}

impl Outcome {
    /// Nothing is left for a later sync to do: the cloud has the saves, or
    /// the user is asked (a conflict). Not so for a version that waits in
    /// the queue, a cloud that wasn't reached, or a choice that was turned
    /// back because things changed (what changed may be saves played here
    /// that a sync still has to upload).
    pub fn is_final(&self) -> bool {
        !matches!(self, Outcome::Queued { .. } | Outcome::Offline { .. } | Outcome::Changed { .. })
    }

    /// The content of the saves of game `key` right after a sync that ended
    /// so, where that says it: the version this device is at now, or the saves
    /// the user is asked about.
    pub fn saves_here(&self, key: &str) -> Option<String> {
        match self {
            Outcome::UpToDate | Outcome::Uploaded { .. } | Outcome::Pulled { .. } => state::game(key).last_synced_hash,
            Outcome::Conflict { local_files, local_hash, .. } => (*local_files > 0).then(|| local_hash.clone()),
            _ => None,
        }
    }
}

/// The cloud's version a comparison of the saves here (`local`) with the
/// line is about, `action` being what [`decide::decide`] said: the one a
/// pull takes, the one a conflict sets against the saves here
/// ([`queue::other_side`]), else the line's newest. For a game that Steam
/// Cloud `keeps` that is the one that goes with these saves, if any does
/// ([`decide::newest_with_these`]). A version marked as missing a pack is
/// never it ([`LineView::usable`]).
///
/// The page shows this one, and a choice made there names it: a sync must
/// find the same, or it turns the choice back for good ([`changed_since`]).
///
/// [`changed_since`]: run::changed_since
pub(crate) fn offered(keeps: bool, action: &Action, view: &LineView, local: &Local, device: &str) -> Option<String> {
    let usable = view.usable();
    if let Some(with_these) = decide::newest_with_these(local, &usable).filter(|_| keeps) {
        return Some(with_these.id.clone());
    }
    match action {
        Action::Pull { id } | Action::Adopt { id } => Some(id.clone()),
        Action::Conflict { .. } => queue::other_side(&usable, local, device),
        _ => usable.head_entries().last().map(|h| h.id.clone()),
    }
}

/// Version `id` of `view` as the app lists it; a newest version when it is
/// one of the line's usable heads.
pub(crate) fn summary_of(view: &LineView, id: &str) -> Option<SnapshotSummary> {
    let entry = view.get(id)?;
    let head = view.usable().head_entries().any(|h| h.id == id);
    Some(SnapshotSummary::of(entry, head))
}

/// The newest version in a list of a game's versions: the one its save line
/// says ([`SnapshotSummary::head`]; the last of several when the line has
/// forked). In a list that doesn't say, such as one a device on 0.6 made,
/// the newest snapshot that is part of the main history.
pub fn mainline_head(list: &[SnapshotSummary]) -> Option<SnapshotSummary> {
    if let Some(head) = list.iter().filter(|s| s.head).max_by(|a, b| a.created_at.cmp(&b.created_at).then(a.id.cmp(&b.id))) {
        return Some(head.clone());
    }
    list.iter().filter(|s| !s.side && s.trigger.is_mainline()).max_by(|a, b| a.created_at.cmp(&b.created_at).then(a.id.cmp(&b.id))).cloned()
}

/// The version that is this device's saves as they are now: one whose
/// content is what the latest scan found here (`local_hash`,
/// [`StatusReport::local_hash`]). The one this device synced last when that
/// is it, else the newest such. `None` when the saves here are none of them
/// (progress not uploaded yet, no saves here) or weren't scanned: then no
/// version is "current", whatever this device synced last.
pub fn current_of<'a>(list: &'a [SnapshotSummary], local_hash: Option<&str>, last_synced: Option<&str>) -> Option<&'a SnapshotSummary> {
    let hash = local_hash?;
    let same = |s: &&SnapshotSummary| s.content_hash == hash;
    list.iter().filter(same).find(|s| Some(s.id.as_str()) == last_synced).or_else(|| list.iter().filter(same).max_by(|a, b| a.created_at.cmp(&b.created_at)))
}

fn log(msg: impl AsRef<str>) {
    logger::log("sync", msg);
}

/// The cloud can't take what this device wants to write right now, and
/// will later: it can't be reached, or another device is upgrading it.
pub(crate) fn must_wait(e: &anyhow::Error) -> bool {
    cloud::is_unavailable(e) || cloud::upgrade::is_busy(e)
}

// ------------------------------------------------------------ what was synced

/// Remember that this device is now at version `at`, made by the device
/// called `device_name`. `left_out`: the files of it that are not among the
/// game's saves on this device ([`state::LeftOut`]); they are part of what
/// the device is at, noted in the same step. `came`: what becomes of progress of
/// this device's own ([`own`]).
fn note_synced(g: &mut GameState, at: &Base, device_name: &str, own_device: &str, left_out: &[String], came: Came) {
    g.last_synced_id = Some(at.id.clone());
    g.was_at_one = false;
    g.last_synced_hash = Some(at.content_hash.clone());
    g.last_synced_vv = at.vv.clone();
    g.last_synced_by = at.by.clone();
    g.last_synced_knows = at.knows.clone();
    g.came = came;
    g.there.line.join(&at.vv);
    // Somebody has to look first ([`run::note_in_step`]).
    g.there.over_news = None;
    g.was_steams = false;
    // What a session that goes on makes next went on from that ([`watched`]);
    // of one that is over nothing more has to be known.
    g.watched = g.watched.take().filter(|w| w.after.is_none()).map(|w| Watched { before: Some(at.content_hash.clone()), ..w });
    g.use_count(at.vv.get(own_device));
    g.last_sync_at = Some(Utc::now());
    g.last_synced_device = Some(device_name.to_string());
    g.conflict = None;
    g.last_error = None;
    g.behind = None;
    g.left_out = (!left_out.is_empty()).then(|| state::LeftOut { of: at.id.clone(), paths: left_out.to_vec() });
}

/// This device is at none of the line's versions any more: the one it was at
/// went beside the history for want of a base ([`queue::settle_queued`]).
/// As after [`StartOver`], the saves here are compared with the line as on
/// a first sync, and how far the device counted its own versions stays. That it was at
/// one stays known too ([`GameState::was_at_one`]). `came`: what is known of them.
fn forget_base(g: &mut GameState, came: Came) {
    g.was_at_one |= g.last_synced_id.is_some();
    g.last_synced_id = None;
    g.last_synced_hash = None;
    g.last_synced_vv = Vv::new();
    g.last_synced_by = String::new();
    g.last_synced_knows = Known::default();
    g.there = There::default();
    g.past = There::default();
    g.watched = None;
    g.was_steams = false;
    g.last_synced_device = None;
    g.last_sync_at = None;
    g.came = came;
}

/// The user starts the game `key` with none of its saves here, and leaves the
/// cloud's where they are. What it saves then begins anew: it doesn't go on
/// from the version this device was at, on top of which it would replace that
/// on every device. Nor is it one of the line's older versions, when it comes
/// to look like one ([`Local::own`]). Both are there for the user to choose
/// from, until they do.
pub fn play_without(key: &str) -> Result<()> {
    log(format!("{key}: started without its saves, as the user chose; what it saves begins anew"));
    // What a version made here takes along from the one it was at ([`carry`]) goes by the
    // manifest kept here alone from now on: not by another one's, should that be there.
    if carry::known_base(key, &state::game(key)).is_none() {
        remember_base(key, None);
    }
    state::update_game(key, |g| {
        forget_base(g, Came::begun());
        g.left_at = None;
    })
}

/// Remember what the saves here were (`back`) before the version `now`
/// replaced them, for [`undo`]. Nothing to remember when there were none.
fn note_replaced(key: &str, back: Option<String>, now: &str, device: &str) {
    let replaced = back.filter(|b| b != now).map(|back| state::Replaced { back, now: now.to_string(), device: device.to_string(), at: Utc::now() });
    let _ = state::update_game(key, |g| {
        g.replaced = replaced;
        // A game that runs goes on with what it has loaded, whatever is in
        // its files now.
        g.watched = None;
    });
}

fn base_file(key: &str) -> PathBuf {
    paths::data_dir().join("lines").join(format!("{key}.base.json"))
}

/// The paths in the line of the files of the version this device is at, when
/// this device kept its manifest.
pub(crate) fn base_paths(key: &str) -> Vec<String> {
    carry::known_base(key, &state::game(key)).map(|m| m.files.into_iter().map(|f| f.path).collect()).unwrap_or_default()
}

/// Keep the manifest of the snapshot this device is at: the next upload of
/// a large save sends only what changed since.
fn remember_base(key: &str, manifest: Option<&Manifest>) {
    let file = base_file(key);
    match manifest.and_then(|m| serde_json::to_vec(m).ok()) {
        Some(bytes) => {
            if let Some(dir) = file.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = util::atomic_write(&file, &bytes);
        }
        None => {
            let _ = moment::remove_file(file);
        }
    }
}

/// The manifest to build an upload of `size` bytes on, when there is a
/// point: small saves are always uploaded whole.
fn base_manifest(key: &str, st: &GameState, size: u64) -> Option<Manifest> {
    if size <= packs::Policy::default().full_below {
        return None;
    }
    if !st.last_sync_at.is_some_and(|t| Utc::now() - t < Duration::days(BASE_DAYS)) {
        return None;
    }
    let manifest: Manifest = serde_json::from_slice(&moment::read(base_file(key)).ok()?).ok()?;
    (Some(&manifest.id) == st.last_synced_id.as_ref()).then_some(manifest)
}

/// The vector of what this device synced last, as far as it can be known:
/// what the line says while the snapshot is still there (a snapshot of 0.6
/// has no other), else what this device remembers.
fn base_vv(st: &GameState, view: &LineView) -> Vv {
    st.last_synced_id.as_deref().and_then(|id| view.get(id)).map(|s| s.vv.clone()).filter(|vv| !vv.is_empty()).unwrap_or_else(|| st.last_synced_vv.clone())
}

/// The saves here and what this device synced last. For a decision
/// [`watched::local_in`] has what was seen of the session as well.
fn local_of(local: &LocalState, st: &GameState) -> Local {
    // Come to this line from another with saves it already goes on from: an
    // older version of it, unchanged ([`crate::versions`]).
    let behind = || {
        let same = st.behind.as_deref() == Some(snapshot::content_hash(&local.entries).as_str());
        (st.behind.is_some() && same && st.came.own().is_none()).then(|| decide::Base { content_hash: local.hash.clone(), ..Default::default() })
    };
    Local {
        content_hash: (!local.is_empty()).then(|| local.hash.clone()),
        base: st.base().or_else(behind),
        there: there_before(st),
        own: st.came.own(),
        kept: st.came.kept().to_vec(),
        ..Local::default()
    }
}

/// [`Local::there`] of the saves here, or of a version made of them now. A
/// state of 1.1.1 or older tells only what the version it was at took the
/// place of. Not of a version that waited since: that is completed by what the
/// line has when it goes up ([`queue::settle_queued`]).
fn there_before(st: &GameState) -> There {
    let mut there = st.there.clone();
    if there.line.is_empty() {
        there.line = st.last_synced_vv.clone();
    }
    there
}

/// A device whose saves are still the version it synced last, while that
/// version is marked as missing a pack, holds on to them: it has what the
/// cloud lacks, and puts the pack back after playing ([`repair_marked`]).
/// [`decide`] leaves marked versions out and would see a base that left the
/// line, so it says to upload the same saves again; nothing happens instead.
fn holding(action: Action, local: &Local, view: &LineView) -> Action {
    let Some(base) = &local.base else { return action };
    let marked = view.get(&base.id).is_some_and(IndexEntry::is_incomplete);
    if matches!(action, Action::Push { .. }) && marked && local.content_hash.as_deref() == Some(base.content_hash.as_str()) {
        return Action::Nothing;
    }
    action
}

/// Where the saves of a game come from, for the manifest's `platform`.
/// A PC game says which store's version it is where that is known
/// (`pc:xbox`, `pc:steam`): versions of several stores can share one line,
/// and the app shows which one each version was played on.
pub fn platform(game: &GameEntry) -> String {
    match game.adapter.as_deref().and_then(crate::adapters::find) {
        Some(a) if a.is_emulator() => format!("emu:{}", a.key),
        Some(a) => format!("recomp:{}", a.key),
        None if game.store.is_some() => "pc:steam".to_string(),
        None if crate::games::source(game).kind == crate::games::SourceKind::Xbox => "pc:xbox".to_string(),
        None => "pc".to_string(),
    }
}
