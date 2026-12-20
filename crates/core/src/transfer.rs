//! Moving saves from one version of a game to another: the save migration
//! screen (docs/archive/plan-migration.md; docs/archive/plan-phase5.md §5.3 V3 and §5.5).
//!
//! The source is a save version in the cloud (any device, any version of
//! the game) or a version's saves on this PC now ([`From`]); the target a
//! version on this device:
//!
//! - **Same layout** (the same save rule, or one Switch game in two
//!   emulators): the version's files as they are, like a restore.
//! - **Same files on another platform** (a rule in `rules/games/`, e.g.
//!   Stardew Valley on Switch and PC): the saves go into the rule's folder
//!   on the target, file for file ([`crosssaves`]); the game versions that
//!   wrote both sides' saves are compared.
//! - **Files**: the source's save files (relative to their common folder)
//!   are placed among the target's save files where the most of them land
//!   on a file the target already has ([`align`]). A file whose name the
//!   target doesn't have goes onto the target's file of the same Unreal save
//!   class ([`slots`], [`gvas`]), else it is added; nothing is deleted.
//! - **From an Xbox version**: the containers are read and named the way
//!   the game's other versions name its files ([`crate::xboxsaves`]).
//! - **To an Xbox version** (experimental): only save slots the Xbox
//!   version already has are replaced, written the way the Xbox app does
//!   ([`crate::wgs::replace`]); each file goes to the slot with its name, or
//!   of its save class.
//!
//! [`plan`] says, before anything is written, where each file goes and why
//! ([`Item::by`]), which files stay behind and why ([`Left`]), what stops it
//! ([`Blocker`]: a game or the Xbox app running, no save slot yet, nothing
//! that fits) and what is kept first ([`Keep`]). Where the names and classes
//! leave a choice, the user picks ([`Pick`]). [`run`] checks it all again
//! and writes: the target's current saves are kept in the cloud first, and
//! the result becomes its newest version ([`sync::apply_external`]), which
//! can be undone; a write that fails part way puts back what it wrote.
//! Files of the target that can't be kept first are not replaced
//! ([`LeftWhy::Unkept`]).
//!
//! A Switch version only in the cloud (the console itself, which syncs
//! through the Switch client) can be a target too, for games a
//! cross-platform rule covers: the saves go on top of its newest version,
//! uploaded as its new newest version; the Switch downloads it at its next
//! sync ([`cloud_build`]).
//!
//! A version installed here that isn't in the library (「存档转换」: most
//! often another store's or the Switch's saves into the Steam version, which
//! Steam Cloud keeps afterwards) can be the source or the target without
//! being added ([`From::install`], [`Request::target_install`],
//! [`prepare`]). Writing into one keeps its current saves on this PC, not in
//! the cloud ([`crate::keephere`], [`Keep::Here`]); nothing is uploaded and
//! the game stays out of the library.

use crate::cloud::CloudGame;
use crate::config::{AppConfig, GameEntry};
use crate::slots::{self, By, Found};
use crate::snapshot::{self, FileEntry, SnapshotMeta, SnapshotSummary, Trigger};
use crate::sync::{self, Ctx, Outcome};
use crate::{catchup, crosssaves, elsewhere, games, gvas, installs, keephere, paths, savelib, switch, wgs, xboxsaves};
use anyhow::{anyhow, bail, Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use ts_rs::TS;

// ------------------------------------------------------------ what is asked

/// Where the saves come from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "MigrationSource")]
pub struct From {
    /// The version (library key), on this PC or only in the cloud, or the
    /// saves of a player of a Switch ([`crate::players`]).
    pub key: String,
    /// A save version in the cloud; `None`: the version's saves on this PC
    /// now.
    #[serde(default)]
    pub snapshot: Option<String>,
    /// A version installed here that isn't in the library (an id of
    /// [`installs::list`]): its saves on this PC now. `key` is then unused.
    #[serde(default)]
    #[ts(optional)]
    pub install: Option<String>,
    /// Another game the scan found that isn't in the library (an emulator's
    /// game, a Steam shortcut…, [`installs::found_entry`]): its saves on
    /// this PC now. `key` is then unused.
    #[serde(default)]
    #[ts(optional)]
    pub found: Option<crate::discover::Found>,
}

/// The user's choice for one source file: the slot it goes to (an id from
/// [`Plan::slots`]), or `None` to leave it out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "MigrationPick")]
pub struct Pick {
    pub from: String,
    #[serde(default)]
    pub to: Option<String>,
}

/// One migration: from where, to which version, and the user's choices.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "MigrationRequest")]
pub struct Request {
    pub from: From,
    pub target: String,
    /// The target is a version installed here that isn't in the library (an
    /// id of [`installs::list`]): `target` is then unused.
    #[serde(default)]
    #[ts(optional)]
    pub target_install: Option<String>,
    /// The target is another game the scan found that isn't in the library
    /// (see [`From::found`]): `target` is then unused.
    #[serde(default)]
    #[ts(optional)]
    pub target_found: Option<crate::discover::Found>,
    /// The target folder, chosen by the user (plain files only).
    #[serde(default)]
    pub base: Option<String>,
    #[serde(default)]
    pub picks: Vec<Pick>,
    /// Into an Xbox version: files it has no save slot for go into new slots
    /// (experimental; the user asks for it, [`Plan::new_slots`]).
    #[serde(default)]
    #[ts(optional)]
    pub new_slots: Option<bool>,
}

impl Request {
    /// Save version `id` of `source` to `target`, nothing picked.
    pub fn version(source: &str, id: &str, target: &str, base: Option<&Path>) -> Request {
        Request {
            from: From { key: source.to_string(), snapshot: Some(id.to_string()), install: None, found: None },
            target: target.to_string(),
            target_install: None,
            target_found: None,
            base: base.map(|b| b.display().to_string()),
            picks: Vec::new(),
            new_slots: None,
        }
    }

    fn base(&self) -> Option<PathBuf> {
        self.base.as_deref().map(|b| PathBuf::from(b.trim())).filter(|b| !b.as_os_str().is_empty())
    }
}

// ------------------------------------------------------------ what it does

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "TransferItem")]
pub struct Item {
    /// The source file (relative path).
    pub from: String,
    /// Where it goes: a path on this PC, or the Xbox save slot's name.
    pub to: String,
    /// The slot it goes to, as [`Pick::to`] names it ([`Plan::slots`]);
    /// `None` for a file added or copied as it is.
    pub slot: Option<String>,
    pub size: u64,
    /// Overwrites a file the target already has.
    pub replaces: bool,
    /// How it found where it goes.
    pub by: By,
    /// The Unreal save class it was matched by (`by: class`), short:
    /// `Densha_SaveGame_C`.
    pub class: Option<String>,
}

/// A source file whose slot the names and classes don't decide: one of
/// `choices` (ids of [`Plan::slots`]), picked by the user.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "MigrationOpen")]
pub struct Open {
    pub from: String,
    pub size: u64,
    pub class: Option<String>,
    pub choices: Vec<String>,
}

/// Why a source file stays behind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "LeftWhy")]
pub enum LeftWhy {
    /// The target has no save slot for it (Xbox: only slots it has are
    /// written).
    NoSlot,
    /// Its slot already gets another file.
    Taken,
    /// The target's file with its name is another kind of save.
    Mismatch,
    /// Not a save under the game's rule (settings…).
    NotSave,
    /// A file of the store the source came from (`steam_autocloud.vdf`).
    StoreFile,
    /// A path that can't be written safely.
    Unsafe,
    /// The user left it out.
    Skipped,
    /// The target's file with its name can't be kept first: the line it
    /// syncs on has no place for it ([`spare_unkept`]).
    Unkept,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "MigrationLeft")]
pub struct Left {
    pub file: String,
    pub why: LeftWhy,
}

/// A save slot of the target (an Xbox container's file, or a save file
/// there), for the user to pick.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "MigrationSlot")]
pub struct Slot {
    pub id: String,
    /// What it is called: the slot's name, or the file's path.
    pub name: String,
    pub class: Option<String>,
    pub size: u64,
}

/// What stops the migration, until it is dealt with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
#[ts(rename = "MigrationBlocker")]
pub enum Blocker {
    /// A version is running (the target, or the source read from this PC):
    /// `process` is the program found running. Checked again live.
    Running { name: String, process: String },
    /// The Xbox app is running while its containers would be written.
    /// Checked again live.
    XboxApp { process: String },
    /// This app is syncing the target. Checked again live.
    Syncing { name: String },
    /// The target has no saves yet: play it once and save, or pick its
    /// save folder.
    NeedsFolder { name: String },
    /// The Xbox version has no save slots yet: start it once and save.
    NoSlots { name: String },
    /// The target keeps its progress in one file, a converted save takes the
    /// name of its own, and it has none yet: start it once and save.
    NeedsSave { name: String },
    /// Files whose slot the user still has to pick.
    Pick { count: usize },
    /// The two versions keep their saves in different formats and nothing
    /// says how one reads the other's: no file fits.
    NoRule { from: String, to: String },
    /// The rule's formats differ and the source's saves couldn't be
    /// converted ([`crate::convert`]): why.
    Unconvertible { reason: String },
    /// No file to move.
    Nothing,
}

impl Blocker {
    /// Checked again while the screen is open ([`blockers`]).
    pub fn live(&self) -> bool {
        matches!(self, Blocker::Running { .. } | Blocker::XboxApp { .. } | Blocker::Syncing { .. })
    }

    /// What it says, in the interface language.
    pub fn text(&self) -> String {
        match self {
            Blocker::Running { name, process } => crate::tr!("「{}」正在运行（{}），先退出它", "\"{}\" is running ({}). Quit it first", name, process),
            Blocker::XboxApp { process } => crate::tr!("Xbox 应用正在运行（{}），先关掉它", "The Xbox app is running ({}). Close it first", process),
            Blocker::Syncing { name } => crate::tr!("「{}」正在同步，请稍候", "\"{}\" is syncing; please wait", name),
            Blocker::NeedsFolder { name } => crate::tr!(
                "「{}」在本机还没有存档：先在这个版本里开一次游戏、存一次档，或者选择它的存档文件夹",
                "\"{}\" has no saves on this PC yet: play this version once and save, or choose its save folder",
                name
            ),
            Blocker::NoSlots { name } => {
                crate::tr!("「{}」还没有存档位：先在这个版本里开一次游戏、存一次档", "\"{}\" has no save slots yet: start this version once and save", name)
            }
            Blocker::NeedsSave { name } => {
                crate::tr!("「{}」还没有存档：先在这个版本里开一次游戏、存一次档", "\"{}\" has no save yet: start this version once and save", name)
            }
            Blocker::Pick { count } => crate::tr!("还有 {} 个文件要选存档位", "{} files still need a slot", count),
            Blocker::NoRule { from, to } => crate::tr!(
                "{}和{}的存档格式不同，也没有规则说明怎么转换",
                "{} and {} keep their saves in different formats, and no rule says how to convert them",
                from,
                to
            ),
            Blocker::Unconvertible { reason } => crate::tr!("存档转换不了：{}", "The saves can't be converted: {}", reason),
            Blocker::Nothing => crate::tr!("没有可以迁移的文件", "There are no files to move"),
        }
    }
}

/// What is kept before the target's saves are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "MigrationKeep")]
pub enum Keep {
    /// The target's current saves, in the cloud: the migration can be undone.
    #[default]
    Cloud,
    /// A version only in the cloud: the result is its new newest version;
    /// the ones before stay in its history.
    History,
    /// The target has no saves now: nothing to keep.
    Nothing,
    /// A version outside the library: its current saves, on this PC
    /// ([`keephere`]); the conversion can be undone from there.
    Here,
}

/// One side of a migration, as its card shows it.
#[derive(Debug, Clone, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "MigrationSide")]
pub struct Facts {
    /// What the version is called: "Steam 版", "Xbox 版"…
    pub name: String,
    /// The device the saves are on (a save version: the device that made it).
    pub device: String,
    /// When the saves were made (the newest file).
    pub at: Option<DateTime<Utc>>,
    pub size: u64,
    /// Files, or an Xbox version's save slots.
    pub files: usize,
    /// The saves on this PC now (not a version in the cloud).
    pub local: bool,
}

#[derive(Debug, Clone, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "TransferPlan")]
pub struct Plan {
    pub source: Facts,
    pub target: Facts,
    /// Same save layout: applied like a restore.
    pub same: bool,
    pub from_xbox: bool,
    pub to_xbox: bool,
    /// The game's rule in `xbox-saves.yaml` (`None`: the generic rule).
    pub xbox_rule: Option<String>,
    pub items: Vec<Item>,
    /// Files whose slot the user picks.
    pub open: Vec<Open>,
    /// Files that stay behind, and why.
    pub left: Vec<Left>,
    /// The target's save slots a file can be sent to instead.
    pub slots: Vec<Slot>,
    /// Into an Xbox version: the files it has no save slot for that a new
    /// slot can take, named the way the game's rule reads them back
    /// ([`xboxsaves::new_slot`]). They stay behind unless the user asks
    /// for new slots ([`Request::new_slots`]), experimental.
    pub new_slots: Vec<String>,
    /// What stops it now; empty when it can go ahead.
    pub blockers: Vec<Blocker>,
    pub keep: Keep,
    /// The target folder the files go into.
    pub base: Option<String>,
    /// How many files land on a file the target already has.
    pub matched: usize,
    /// The target has no saves yet: play it once and save, or pick its save
    /// folder.
    pub needs_folder: bool,
    /// The two versions have different save formats ([`savelib::save_scope`]):
    /// the files are rarely usable as they are. Only versions the user linked
    /// by hand get here.
    pub cross_platform: bool,
    /// The rule both versions follow (`rules/games/`): the saves
    /// go into the rule's folder file for file, whatever the platforms.
    pub format_rule: Option<String>,
    /// The game version that wrote the source's saves, and the target's
    /// current saves (where the rule says how to read it).
    pub source_version: Option<String>,
    pub target_version: Option<String>,
    /// The source's saves are from a newer game version than the target's,
    /// and the game can't load saves of a newer version: the target may need
    /// updating first.
    pub too_new: bool,
    /// The target is a Switch version only in the cloud (the console itself):
    /// the result is uploaded as its newest version, and the Switch gets it
    /// at its next sync.
    pub cloud_target: bool,
    /// The target is a game Steam installed whose saves Steam Cloud keeps
    /// too (not taken over): Steam notices the new saves at its next sync
    /// and may ask which to keep.
    pub steam_cloud: bool,
    /// The rule's formats differ between the two platforms: the saves are
    /// converted on the way ([`crate::convert`]).
    pub conversion: Option<Conversion>,
    /// Why they couldn't be ([`Blocker::Unconvertible`]).
    pub unconvertible: Option<String>,
    /// Nothing says what the converted save is called in the target yet
    /// ([`Blocker::NeedsSave`]).
    pub needs_save: bool,
}

/// A save converted between two formats of a game's rule.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "MigrationConversion")]
pub struct Conversion {
    /// The formats, as the interface names them.
    pub from: String,
    pub to: String,
    /// Parts of the save the target's format has no place for: they stay
    /// behind.
    pub dropped: Vec<String>,
}

impl Plan {
    fn leave(&mut self, file: impl Into<String>, why: LeftWhy) {
        self.left.push(Left { file: file.into(), why });
    }

    /// The files left out because they aren't saves under the game's rule.
    pub fn skipped(&self) -> Vec<String> {
        self.left.iter().filter(|l| l.why == LeftWhy::NotSave).map(|l| l.file.clone()).collect()
    }

    /// The files that have no place in the target.
    pub fn unmatched(&self) -> Vec<String> {
        self.left.iter().filter(|l| matches!(l.why, LeftWhy::NoSlot | LeftWhy::Taken | LeftWhy::Mismatch | LeftWhy::Unsafe)).map(|l| l.file.clone()).collect()
    }
}

/// What a migration did.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "MigrationReport")]
pub struct Report {
    /// What the target's new version is (`None` when it failed).
    pub outcome: Option<Outcome>,
    /// The files written, where.
    pub moved: Vec<Item>,
    /// The files that stayed behind, and why.
    pub left: Vec<Left>,
    pub failed: Option<Failure>,
    /// It can be taken back ([`sync::undo`] of the target).
    pub undo: bool,
    /// Written into a version outside the library: what it had before is
    /// kept on this PC under this id ([`keephere::undo`] takes it back).
    pub kept: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "MigrationFailure")]
pub struct Failure {
    pub reason: String,
    /// The file it failed at, where one did.
    pub file: Option<String>,
    /// The target's saves are as they were.
    pub unchanged: bool,
}

impl Report {
    fn failed(reason: String, file: Option<String>, unchanged: bool, left: Vec<Left>) -> Report {
        Report { outcome: None, moved: Vec::new(), left, failed: Some(Failure { reason, file, unchanged }), undo: false, kept: None }
    }
}

// ------------------------------------------------------------ what is running

/// What [`blockers`] looks at: the programs running, the launch wrapper,
/// this app's syncs. Abstracted for tests.
pub trait Probe {
    /// Names (lowercase) of the processes running.
    fn processes(&self) -> Vec<String>;
    /// Whether a launch wrapper runs the game `key` now.
    fn wrapper(&self, key: &str) -> bool;
    /// Whether this app is syncing the game `key` now.
    fn busy(&self, key: &str) -> bool;
    /// Whether Steam says it runs the game.
    fn steam(&self, _g: &GameEntry) -> bool {
        false
    }
}

/// This PC as it is (without this app's syncs, which only the app knows).
pub struct System;

impl Probe for System {
    fn processes(&self) -> Vec<String> {
        crate::process::process_names()
    }
    fn wrapper(&self, key: &str) -> bool {
        catchup::wrapper(key) == catchup::Wrapper::Running
    }
    fn busy(&self, _key: &str) -> bool {
        false
    }
    fn steam(&self, g: &GameEntry) -> bool {
        crate::localapi::plugin::Running::load().says(g) == Some(true)
    }
}

/// Nothing running: for plans no one acts on.
pub struct Nothing;

impl Probe for Nothing {
    fn processes(&self) -> Vec<String> {
        Vec::new()
    }
    fn wrapper(&self, _key: &str) -> bool {
        false
    }
    fn busy(&self, _key: &str) -> bool {
        false
    }
}

/// The Xbox app's program, which syncs the containers with Xbox's cloud.
pub const XBOX_APP: &str = "XboxPcApp.exe";

/// Whether a version keeps its saves in the Xbox app's containers.
fn is_xbox(g: &GameEntry) -> bool {
    let wgs = |s: &str| s.replace('\\', "/").to_lowercase().contains("/systemappdata/wgs");
    crate::bind::has_wgs(&g.bind) || g.saves.iter().any(|s| wgs(s)) || g.roots.values().any(|r| wgs(r)) || crate::cloud::upgrade::line_kind(g) == "xbox"
}

/// The program of `g` found among `running`, as the user knows it.
fn running_as(g: &GameEntry, probe: &dyn Probe, running: &[String]) -> Option<String> {
    let exe = g.exe.as_deref().and_then(|e| e.file_name()).map(|n| n.to_string_lossy().into_owned());
    if let Some(name) = catchup::watch_names(g).into_iter().find(|n| running.contains(n)) {
        return Some(exe.filter(|e| e.eq_ignore_ascii_case(&name)).unwrap_or(name));
    }
    if probe.steam(g) {
        return Some(exe.unwrap_or_else(|| "Steam".to_string()));
    }
    probe.wrapper(&g.key).then(|| exe.unwrap_or_else(|| crate::tr!("启动器", "the launcher")))
}

/// What stops writing the target now: it or (for saves read from this PC)
/// the source running, the Xbox app running while its containers would be
/// written, a sync of the target. Cheap: what the migration screen checks
/// again every few seconds.
pub fn blockers(cfg: &AppConfig, req: &Request, probe: &dyn Probe) -> Vec<Blocker> {
    let running = probe.processes();
    let mut out = Vec::new();
    let Some(target) = cfg.game(&req.target) else { return out };
    if let Some(process) = running_as(target, probe, &running) {
        out.push(Blocker::Running { name: elsewhere::version_name(target), process });
    }
    if req.from.snapshot.is_none() {
        if let Some(src) = cfg.game(&req.from.key).filter(|s| s.key != target.key) {
            if let Some(process) = running_as(src, probe, &running) {
                out.push(Blocker::Running { name: elsewhere::version_name(src), process });
            }
        }
    }
    if is_xbox(target) && running.iter().any(|p| p.eq_ignore_ascii_case(XBOX_APP)) {
        out.push(Blocker::XboxApp { process: XBOX_APP.to_string() });
    }
    if probe.busy(&target.key) {
        out.push(Blocker::Syncing { name: elsewhere::version_name(target) });
    }
    out
}

/// What stops the plan itself: no saves or slots there, picks still to
/// make, nothing that fits.
fn plan_blockers(plan: &Plan, target: &str) -> Vec<Blocker> {
    let mut out = Vec::new();
    if plan.needs_save {
        out.push(Blocker::NeedsSave { name: target.to_string() });
        return out;
    }
    if let Some(reason) = &plan.unconvertible {
        out.push(Blocker::Unconvertible { reason: reason.clone() });
        return out;
    }
    let landed = plan.items.iter().any(|i| i.replaces || matches!(i.by, By::Class | By::Picked | By::Rule | By::Same));
    if plan.needs_folder {
        out.push(Blocker::NeedsFolder { name: target.to_string() });
    } else if plan.to_xbox && plan.slots.is_empty() {
        out.push(Blocker::NoSlots { name: target.to_string() });
    } else if plan.cross_platform && !landed && plan.open.is_empty() {
        out.push(Blocker::NoRule { from: plan.source.name.clone(), to: plan.target.name.clone() });
    } else if plan.items.is_empty() && plan.open.is_empty() {
        out.push(Blocker::Nothing);
    }
    if !plan.open.is_empty() {
        out.push(Blocker::Pick { count: plan.open.len() });
    }
    out
}

// ------------------------------------------------------------ the source

/// What [`apply`] writes.
enum Work {
    /// A cloud version with the target's own layout: restored as it is.
    Same(PathBuf),
    Files(Vec<(PathBuf, Vec<u8>)>),
    /// The Xbox version's folder, the files replaced and the files put in
    /// new save slots.
    Xbox(PathBuf, Vec<(String, String, Vec<u8>)>, Vec<(String, String, Vec<u8>)>),
}

/// A source file, relative to its version's save folder.
struct Src {
    rel: String,
    data: Vec<u8>,
}

/// The source's saves, read.
struct Loaded {
    def: CloudGame,
    /// The key that names the line they are on ([`source_line`]).
    line: String,
    /// The platform ([`savelib::save_scope`]) whose files they are: the
    /// version's own; for a version in the cloud of a game that syncs on
    /// another platform's line ([`crate::join::by_rule`]), that one.
    scope: String,
    meta: SnapshotMeta,
    files: BTreeMap<String, Vec<u8>>,
    /// The cloud version downloaded; `None` for saves read from this PC.
    zip: Option<PathBuf>,
}

/// The definition of the source version: on this device or in the cloud.
fn source_def(ctx: &Ctx, key: &str) -> Result<CloudGame> {
    if let Some(g) = ctx.cfg.game(key) {
        return Ok(CloudGame::from(g));
    }
    if let Some(game) = crate::players::def(ctx.cloud()?, key)? {
        return Ok(game);
    }
    if let Some(c) = savelib::cached(&ctx.cfg).games.into_iter().find(|c| c.key == key) {
        return Ok(c);
    }
    ctx.cloud()?
        .list_games()?
        .into_iter()
        .find(|c| c.key == key)
        .ok_or_else(|| anyhow!(crate::tr!("云端找不到这个游戏", "This game wasn't found in the cloud")))
}

/// Where the saves of the version `key` (`def`) are in the cloud, and the
/// platform whose files they are there. A version that is only in the cloud
/// and syncs on another's line has them there ([`crate::versions`]): what is
/// on the line its key names is from before that.
fn source_line(ctx: &Ctx, key: &str, def: &CloudGame) -> Result<(String, String)> {
    let own = || savelib::save_scope(&savelib::entry_of(def));
    if let Some(g) = ctx.cfg.game(key) {
        return Ok((key.to_string(), crate::join::line_scope(g).unwrap_or_else(own)));
    }
    Ok(match ctx.cloud()?.shares(key)? {
        Some((line, format)) => (line, crate::cloud::upgrade::scope_of_format(&format).map_or_else(own, str::to_string)),
        None => (key.to_string(), own()),
    })
}

/// [`source_line`] for the version `id` of those saves. One from before they
/// went to another's line, which is what is listed under the key, is still
/// on their own.
fn line_with(ctx: &Ctx, key: &str, def: &CloudGame, id: &str) -> Result<(String, String)> {
    let (line, scope) = source_line(ctx, key, def)?;
    if line != key && ctx.cloud()?.open(&line)?.view.get(id).is_none() {
        return Ok((key.to_string(), savelib::save_scope(&savelib::entry_of(def))));
    }
    Ok((line, scope))
}

/// The newest version there is to take the saves of `key` from (the
/// source's [`From::snapshot`]). None when the cloud has none it can give.
pub fn newest(ctx: &Ctx, key: &str) -> Result<Option<SnapshotSummary>> {
    let (line, _) = source_line(ctx, key, &source_def(ctx, key)?)?;
    let list = ctx.cloud()?.list_snapshots(&line)?;
    let head = sync::mainline_head(&list).filter(|s| !s.incomplete);
    Ok(head.or_else(|| list.into_iter().filter(|s| !s.incomplete).max_by_key(|s| s.created_at)))
}

fn zip_path(key: &str, id: &str) -> PathBuf {
    paths::staging_dir().join(format!("transfer-{key}-{id}.zip"))
}

/// Download a save version once (kept until it's applied).
fn fetch(ctx: &Ctx, key: &str, id: &str) -> Result<(SnapshotMeta, PathBuf)> {
    let zip = zip_path(key, id);
    if !zip.is_file() {
        let part = zip.with_extension("part");
        ctx.cloud()?.download(key, id, &part)?;
        std::fs::rename(&part, &zip)?;
    }
    Ok((snapshot::read_meta(&zip)?, zip))
}

/// Logical path → contents of every file of a save version.
fn read_files(zip: &Path, meta: &SnapshotMeta) -> Result<BTreeMap<String, Vec<u8>>> {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(zip)?)?;
    let mut out = BTreeMap::new();
    for f in &meta.files {
        let e = archive.by_name(&format!("files/{}", f.path)).with_context(|| f.path.clone())?;
        // The size comes from the cloud: it bounds the read rather than
        // sizing the buffer, and a file larger than it says is refused
        // instead of read to the end.
        let mut data = Vec::with_capacity(f.size.min(1 << 20) as usize);
        e.take(f.size.saturating_add(1)).read_to_end(&mut data)?;
        if data.len() as u64 != f.size {
            bail!(crate::tr!("存档文件 {} 的大小和版本记录的不一致", "The save file {} doesn't have the size the version records", f.path));
        }
        out.insert(f.path.clone(), data);
    }
    Ok(out)
}

/// The saves of version `key` on this PC now, read as a save version would
/// hold them.
fn local(ctx: &Ctx, key: &str) -> Result<Loaded> {
    let g = ctx.game(key)?;
    let (list, roots) = snapshot::scan_own(&g)?;
    let mut files = BTreeMap::new();
    let mut entries = Vec::new();
    for f in &list {
        let data = std::fs::read(&f.abs).with_context(|| f.abs.display().to_string())?;
        entries.push(FileEntry { path: f.logical.clone(), size: data.len() as u64, hash: String::new(), mtime: f.mtime });
        files.insert(f.logical.clone(), data);
    }
    if files.is_empty() {
        bail!(crate::tr!("「{}」在本机没有存档", "\"{}\" has no saves on this PC", elsewhere::version_name(&g)));
    }
    let created_at = list.iter().map(|f| f.mtime).max().and_then(|s| DateTime::<Utc>::from_timestamp(s, 0)).unwrap_or_else(Utc::now);
    let meta = SnapshotMeta {
        id: String::new(),
        game: key.to_string(),
        parent: None,
        device_id: ctx.cfg.device.id.clone(),
        device_name: ctx.cfg.device.name.clone(),
        created_at,
        trigger: Trigger::Manual,
        roots: roots.iter().map(|(k, v)| (k.clone(), v.display().to_string())).collect(),
        content_hash: String::new(),
        total_size: entries.iter().map(|e| e.size).sum(),
        files: entries,
        app_version: crate::APP_VERSION.to_string(),
        comment: String::new(),
        locked: false,
        game_version: None,
        installed_version: None,
        scanned: None,
    };
    Ok(Loaded { def: CloudGame::from(&g), line: key.to_string(), scope: savelib::save_scope(&g), meta, files, zip: None })
}

fn load(ctx: &Ctx, from: &From) -> Result<Loaded> {
    match &from.snapshot {
        Some(id) => {
            let def = source_def(ctx, &from.key)?;
            let (line, scope) = line_with(ctx, &from.key, &def, id)?;
            let (meta, zip) = fetch(ctx, &line, id)?;
            let files = read_files(&zip, &meta)?;
            Ok(Loaded { def, line, scope, meta, files, zip: Some(zip) })
        }
        None => local(ctx, &from.key),
    }
}

/// Where a version's Xbox save containers are (the wgs user folder) among
/// its file paths (either slash): the first of [`wgs::user_dirs`].
fn wgs_dir<'a>(paths: impl Iterator<Item = &'a str>) -> Option<String> {
    wgs::user_dirs(paths).into_iter().next()
}

/// Paths relative to the folder they all share.
fn strip_common(paths: &[&str]) -> Vec<String> {
    let dirs: Vec<Vec<&str>> = paths
        .iter()
        .map(|p| {
            let mut c: Vec<&str> = p.split('/').collect();
            c.pop();
            c
        })
        .collect();
    let mut n = 0;
    while let Some(first) = dirs.first().and_then(|d| d.get(n)) {
        if dirs.iter().all(|d| d.get(n).is_some_and(|x| x.eq_ignore_ascii_case(first))) {
            n += 1;
        } else {
            break;
        }
    }
    paths.iter().map(|p| p.split('/').skip(n).collect::<Vec<_>>().join("/")).collect()
}

/// The source's files, named the way the game's non-Xbox versions name them.
fn source_files(files: &BTreeMap<String, Vec<u8>>) -> Result<(Vec<Src>, Option<String>, Option<String>)> {
    if let Some(dir) = wgs_dir(files.keys().map(String::as_str)) {
        let read = |rel: &str| files.get(&format!("{dir}/{rel}")).cloned();
        let (idx, containers) = wgs::read_all(&read)?;
        let rule = xboxsaves::rule_for(&idx.package).map(|r| r.name.clone());
        let named = xboxsaves::named(&idx.package, &containers);
        let src = named.into_iter().map(|n| Src { rel: n.path, data: n.data }).collect();
        return Ok((src, Some(idx.package), rule));
    }
    let keys: Vec<&str> = files.keys().map(String::as_str).collect();
    let rels = strip_common(&keys);
    let src = rels.into_iter().zip(files.values()).map(|(rel, data)| Src { rel, data: data.clone() }).collect();
    Ok((src, None, None))
}

fn safe_rel(rel: &str) -> bool {
    !rel.is_empty() && !rel.contains(['\\', ':']) && rel.split('/').all(|c| !c.is_empty() && c != "." && c != "..")
}

fn norm(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/").trim_end_matches('/').to_lowercase()
}

fn join_key(base: &str, rest: &str) -> String {
    if base.is_empty() {
        rest.to_lowercase()
    } else {
        format!("{base}/{}", rest.to_lowercase())
    }
}

fn strip(rel: &str, k: usize) -> String {
    rel.split('/').skip(k).collect::<Vec<_>>().join("/")
}

/// Where to put `sources` (relative paths) among `targets` (the files the
/// target already has): the folder, how many leading folders to drop from
/// each source path, and how many sources then land on an existing file.
/// The most matches win, then dropping fewer folders, then the deeper
/// folder. `None` when no source file matches any target file.
pub fn align(sources: &[String], targets: &[PathBuf]) -> Option<(PathBuf, usize, usize)> {
    let set: HashSet<String> = targets.iter().map(|t| norm(t)).collect();
    let mut bases: Vec<PathBuf> = Vec::new();
    let mut seen = HashSet::new();
    for t in targets {
        for a in t.ancestors().skip(1).take(8) {
            if seen.insert(norm(a)) {
                bases.push(a.to_path_buf());
            }
        }
    }
    let max_k = sources.iter().map(|s| s.split('/').count()).min().unwrap_or(1).saturating_sub(1);
    let mut best: Option<(PathBuf, usize, usize)> = None;
    for b in &bases {
        let bk = norm(b);
        for k in 0..=max_k {
            let score = sources.iter().filter(|s| set.contains(&join_key(&bk, &strip(s, k)))).count();
            if score == 0 {
                continue;
            }
            let better = match &best {
                None => true,
                Some((bb, bk2, bs)) => score > *bs || (score == *bs && (k < *bk2 || (k == *bk2 && b.components().count() > bb.components().count()))),
            };
            if better {
                best = Some((b.clone(), k, score));
            }
        }
    }
    best
}

/// A path without the extension of its last part.
fn without_ext(rel: &str) -> String {
    let (dir, name) = match rel.rsplit_once('/') {
        Some((d, n)) => (Some(d), n),
        None => (None, rel),
    };
    let stem = match name.rsplit_once('.') {
        Some((s, _)) if !s.is_empty() => s,
        _ => name,
    };
    match dir {
        Some(d) => format!("{d}/{stem}"),
        None => stem.to_string(),
    }
}

/// For each source (relative path), the target among `targets` with its
/// name, placed by [`align`]: as it is, or without its extension (an Xbox
/// save slot named after its container has none).
fn by_name(rels: &[String], targets: &[PathBuf]) -> Vec<Option<usize>> {
    let bare: Vec<String> = rels.iter().map(|r| without_ext(r)).collect();
    let (with, plain) = (align(rels, targets), align(&bare, targets));
    let (names, placed) = match (with, plain) {
        (Some(a), Some(b)) if b.2 > a.2 => (bare.as_slice(), b),
        (Some(a), _) => (rels, a),
        (None, Some(b)) => (bare.as_slice(), b),
        (None, None) => return vec![None; rels.len()],
    };
    let index: HashMap<String, usize> = targets.iter().enumerate().map(|(i, t)| (norm(t), i)).collect();
    let bk = norm(&placed.0);
    names.iter().map(|r| index.get(&join_key(&bk, &strip(r, placed.1))).copied()).collect()
}

/// Files read from an Xbox version's containers by the generic rule are
/// named after their container, which rarely carries the extension the
/// game's other versions give the file (`Slot1` for `Slot1.sav`: most
/// Unreal games). A name without an extension takes the one of the target
/// files named like it, when they all have the same one.
fn with_target_extensions(srcs: &mut [Src], targets: &[PathBuf]) {
    let mut by_stem: HashMap<String, HashSet<String>> = HashMap::new();
    for t in targets {
        if let (Some(stem), Some(ext)) = (t.file_stem(), t.extension()) {
            by_stem.entry(stem.to_string_lossy().to_lowercase()).or_default().insert(ext.to_string_lossy().into_owned());
        }
    }
    for s in srcs {
        let name = s.rel.rsplit('/').next().unwrap_or_default();
        if name.contains('.') {
            continue;
        }
        if let Some(ext) = by_stem.get(&name.to_lowercase()).filter(|e| e.len() == 1).and_then(|e| e.iter().next()) {
            s.rel = format!("{}.{ext}", s.rel);
        }
    }
}

/// The deepest folder all `paths` are in.
fn common_dir(paths: &[PathBuf]) -> Option<PathBuf> {
    let mut it = paths.iter().filter_map(|p| p.parent());
    let mut common = it.next()?.to_path_buf();
    for p in it {
        while !p.starts_with(&common) {
            common = common.parent()?.to_path_buf();
        }
    }
    Some(common)
}

/// The save class in the header of the file at `path` (its first 64 KiB).
fn class_at(path: &Path) -> Option<String> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut head = Vec::with_capacity(4096);
    f.by_ref().take(64 * 1024).read_to_end(&mut head).ok()?;
    gvas::class_of(&head)
}

/// Whether the two versions keep their saves the same way (so a version's
/// files apply as they are).
fn same_layout(src: &CloudGame, tgt: &GameEntry) -> bool {
    same_files(&savelib::entry_of(src), tgt)
}

/// [`same_layout`] of two library entries (one may be only in the cloud,
/// [`savelib::entry_of`]): their saves are the same files
/// ([`savelib::files_of`]), used as they are.
pub fn same_files(src: &GameEntry, tgt: &GameEntry) -> bool {
    savelib::files_of(src).is_some_and(|a| savelib::files_of(tgt).is_some_and(|b| a == b))
}

// ------------------------------------------------------------ matching

/// One source file in the matching: where it goes so far.
struct Slotting {
    to: Vec<Option<(usize, By)>>,
    claimed: Vec<bool>,
    skip: Vec<bool>,
    open: Vec<Option<Vec<usize>>>,
}

/// Puts each source among `targets` (Xbox slots, or the target's files):
/// the user's picks first, then the same name (`names`, unless the two are
/// different save classes), then the same save class ([`slots::by_class`]).
fn slot(
    srcs: &[Src],
    src_classes: &[Option<String>],
    ids: &[String],
    names: &[String],
    classes: &[Option<String>],
    by_names: &[Option<usize>],
    picks: &[Pick],
) -> Slotting {
    let (n, m) = (srcs.len(), ids.len());
    let mut s = Slotting { to: vec![None; n], claimed: vec![false; m], skip: vec![false; n], open: vec![None; n] };
    for (i, src) in srcs.iter().enumerate() {
        let Some(p) = picks.iter().find(|p| p.from == src.rel) else { continue };
        match p.to.as_deref().and_then(|t| ids.iter().position(|x| x == t)) {
            Some(j) if !s.claimed[j] => {
                s.to[i] = Some((j, By::Picked));
                s.claimed[j] = true;
            }
            _ => s.skip[i] = true,
        }
    }
    let differ = |i: usize, j: usize| matches!((&src_classes[i], &classes[j]), (Some(a), Some(b)) if a != b);
    for i in 0..n {
        if s.to[i].is_some() || s.skip[i] {
            continue;
        }
        if let Some(j) = by_names[i].filter(|&j| !s.claimed[j] && !differ(i, j)) {
            s.to[i] = Some((j, By::Name));
            s.claimed[j] = true;
        }
    }
    let rest_s: Vec<usize> = (0..n).filter(|&i| s.to[i].is_none() && !s.skip[i] && src_classes[i].is_some()).collect();
    let rest_t: Vec<usize> = (0..m).filter(|&j| !s.claimed[j] && classes[j].is_some()).collect();
    let items_s: Vec<slots::Item> = rest_s.iter().map(|&i| slots::Item { name: &srcs[i].rel, class: src_classes[i].as_deref() }).collect();
    let items_t: Vec<slots::Item> = rest_t.iter().map(|&j| slots::Item { name: &names[j], class: classes[j].as_deref() }).collect();
    for (k, f) in slots::by_class(&items_s, &items_t).into_iter().enumerate() {
        let i = rest_s[k];
        match f {
            Found::Paired(x) => {
                s.to[i] = Some((rest_t[x], By::Class));
                s.claimed[rest_t[x]] = true;
            }
            Found::Ambiguous(xs) => s.open[i] = Some(xs.into_iter().map(|x| rest_t[x]).collect()),
            Found::None => {}
        }
    }
    s
}

/// Why a source with no place stays behind: its slot of the same class is
/// taken, or there is none.
fn left_why(i: usize, s: &Slotting, src_classes: &[Option<String>], classes: &[Option<String>]) -> LeftWhy {
    match &src_classes[i] {
        Some(c) if classes.iter().zip(&s.claimed).any(|(x, taken)| *taken && x.as_ref() == Some(c)) => LeftWhy::Taken,
        _ => LeftWhy::NoSlot,
    }
}

fn short(class: &Option<String>) -> Option<String> {
    class.as_deref().map(|c| gvas::short(c).to_string())
}

// ------------------------------------------------------------ the plans

/// The source's saves under a cross-platform rule (relative to the rule's
/// folder), with the plan's rule, left-out files and source version filled.
fn rule_saves<'a>(rule: &crosssaves::Rule, src: &'a Loaded, plan: &mut Plan) -> Vec<(String, &'a Vec<u8>)> {
    plan.format_rule = Some(rule.display_name().to_string());
    let saves = crosssaves::saves_of(rule, &src.scope, src.files.iter().map(|(p, d)| (p.as_str(), (p, d))), &src.meta.roots);
    let kept: HashSet<&String> = saves.iter().map(|(_, (p, _))| *p).collect();
    for p in src.files.keys().filter(|p| !kept.contains(p)) {
        plan.leave(p.clone(), LeftWhy::NotSave);
    }
    plan.source_version = crosssaves::newest_version(rule, &saves, |(_, d)| Some((*d).clone()));
    saves.into_iter().map(|(rel, (_, d))| (rel, d)).collect()
}

/// Whether the source's saves are from a game version the target can't load.
fn too_new(rule: &crosssaves::Rule, plan: &Plan) -> bool {
    rule.newer_only
        && matches!((&plan.source_version, &plan.target_version), (Some(s), Some(t)) if crosssaves::compare(s, t) == Some(std::cmp::Ordering::Greater))
}

/// The source's card.
fn source_facts(src: &Loaded) -> Facts {
    Facts {
        name: elsewhere::version_name(&savelib::entry_of(&src.def)),
        device: src.meta.device_name.clone(),
        at: Some(src.meta.created_at),
        size: src.meta.total_size,
        files: src.meta.files.len(),
        local: src.zip.is_none(),
    }
}

/// The target's card: its saves on this PC now.
fn target_facts(ctx: &Ctx, tgt: &GameEntry, current: &[snapshot::LocalFile]) -> Facts {
    Facts {
        name: elsewhere::version_name(tgt),
        device: ctx.cfg.device.name.clone(),
        at: current.iter().map(|f| f.mtime).max().and_then(|s| DateTime::<Utc>::from_timestamp(s, 0)),
        size: current.iter().map(|f| f.size).sum(),
        files: current.len(),
        local: true,
    }
}

/// What applying to a Switch version only in the cloud uploads.
struct CloudWork {
    /// The platform whose files they are.
    scope: String,
    /// Its newest version, which the new one follows.
    parent: Option<String>,
    /// That version's files with the saves on top.
    files: BTreeMap<String, Vec<u8>>,
    version: Option<String>,
    /// The newest version as downloaded (removed after applying).
    head_zip: Option<PathBuf>,
}

/// A Switch version only in the cloud (the console itself, synced through
/// the Switch client) that a cross-platform rule covers: the source's saves
/// go into its save data (`nxsave-<title id>/…`) on top of its newest
/// version.
fn cloud_build(ctx: &Ctx, src: &Loaded, target: &str) -> Result<(Plan, CloudWork)> {
    let tdef = source_def(ctx, target)?;
    let tgt = savelib::entry_of(&tdef);
    let sentry = savelib::entry_of(&src.def);
    let to = savelib::save_scope(&tgt);
    let rule = crosssaves::shared(&sentry, &tgt).filter(|r| r.folders.get(&to).is_some_and(|f| f == crosssaves::NXSAVE));
    let (Some(rule), Some(title)) = (rule, games::switch_title(&tgt.saves)) else {
        bail!(crate::tr!(
            "「{}」不在本机。存档只能应用到本机的游戏，或者存档规则支持的 Switch 版本",
            "\"{}\" isn't on this PC. Saves can be applied to games on this PC, or to a Switch version a save rule covers",
            tdef.name
        ));
    };
    let root = switch::root_name(switch::SaveKind::Account, title);
    let head = sync::mainline_head(&ctx.cloud()?.list_snapshots(target)?);
    let (mut current, head_roots, head_zip) = match &head {
        Some(h) => {
            let (m, z) = fetch(ctx, target, &h.id)?;
            (read_files(&z, &m)?, m.roots.clone(), Some(z))
        }
        None => (BTreeMap::new(), BTreeMap::new(), None),
    };
    let mut plan = Plan { cloud_target: true, keep: Keep::History, base: Some(root.clone()), source: source_facts(src), ..Plan::default() };
    plan.target = Facts {
        name: elsewhere::version_name(&tgt),
        device: head.as_ref().map(|h| h.device_name.clone()).unwrap_or_default(),
        at: head.as_ref().map(|h| h.created_at),
        size: head.as_ref().map(|h| h.total_size).unwrap_or(0),
        files: current.len(),
        local: false,
    };
    let saves = rule_saves(rule, src, &mut plan);
    let version_of = |files: &BTreeMap<String, Vec<u8>>| {
        let saves = crosssaves::saves_of(rule, &to, files.iter().map(|(p, d)| (p.as_str(), d)), &head_roots);
        crosssaves::newest_version(rule, &saves, |d| Some((*d).clone()))
    };
    plan.target_version = version_of(&current);
    plan.too_new = too_new(rule, &plan);
    // The name of the Switch's own save, for a format of one file.
    let own = || crosssaves::saves_of(rule, &to, current.keys().map(|p| (p.as_str(), ())), &head_roots).into_iter().map(|(rel, ())| rel).min();
    let saves = for_target(rule, &src.scope, &to, saves, own, &mut plan);
    for (rel, data) in saves {
        if !safe_rel(&rel) {
            plan.leave(rel, LeftWhy::Unsafe);
            continue;
        }
        let logical = format!("{root}/{rel}");
        plan.items.push(Item {
            from: rel,
            to: logical.clone(),
            slot: None,
            size: data.len() as u64,
            replaces: current.contains_key(&logical),
            by: By::Rule,
            class: None,
        });
        current.insert(logical, data);
    }
    plan.matched = plan.items.iter().filter(|i| i.replaces).count();
    let version = version_of(&current);
    Ok((plan, CloudWork { scope: to, parent: head.map(|h| h.id), files: current, version, head_zip }))
}

/// The source's saves (relative to the rule's folder on platform `from`) as
/// the rule's folder on platform `to` keeps them: decoded and encoded on the
/// way where the rule gives the two other formats, or another name for a
/// save of one file ([`crosssaves::conversion`]); as they are otherwise.
/// Versions the user lets sync are converted by [`crate::converted`]
/// instead, each time. `own`: the target's own save, named after when the
/// rule names no file for a format of one file. What was converted, or why
/// it couldn't be, goes into the plan, and so does that the target has no
/// save to name one after yet.
fn for_target(
    rule: &crosssaves::Rule,
    from: &str,
    to: &str,
    saves: Vec<(String, &Vec<u8>)>,
    own: impl FnOnce() -> Option<String>,
    plan: &mut Plan,
) -> Vec<(String, Vec<u8>)> {
    let Some((from_fmt, to_fmt)) = crosssaves::conversion(rule, from, to) else {
        return saves.into_iter().map(|(rel, d)| (rel, d.clone())).collect();
    };
    let input: crate::convert::Files = saves.into_iter().map(|(rel, d)| (rel, d.clone())).collect();
    let name = |id: &str| crate::convert::codec(id).map_or(id.to_string(), |c| c.name().to_string());
    let file = rule.file_names.get(to).cloned().or_else(own);
    if file.is_none() && crate::convert::codec(&to_fmt).is_some_and(|c| c.needs_file()) {
        plan.needs_save = true;
        return Vec::new();
    }
    match crate::convert::convert(&input, &from_fmt, &to_fmt, file.as_deref()) {
        Ok(out) => {
            plan.conversion = Some(Conversion { from: name(&from_fmt), to: name(&to_fmt), dropped: out.dropped });
            out.files.into_iter().collect()
        }
        Err(e) => {
            plan.unconvertible = Some(format!("{e:#}"));
            Vec::new()
        }
    }
}

/// Saves of two versions a cross-platform rule covers: the source's saves
/// (relative to the rule's folder there) go into the rule's folder on the
/// target, file for file; its other files (settings) are left out.
fn by_rule(
    rule: &crosssaves::Rule,
    src: &Loaded,
    target: &GameEntry,
    current: &[snapshot::LocalFile],
    roots: &BTreeMap<String, PathBuf>,
    base: Option<&Path>,
    mut plan: Plan,
) -> (Plan, Work) {
    let saves = rule_saves(rule, src, &mut plan);
    plan.target_version = crosssaves::local_version(target, current, roots);
    plan.too_new = too_new(rule, &plan);
    let to = savelib::save_scope(target);
    let own = || crosssaves::own_save_names(rule, &to, current, roots).into_iter().next();
    let saves = for_target(rule, &src.scope, &to, saves, own, &mut plan);
    let Some(dir) = base.map(Path::to_path_buf).or_else(|| crate::join::rule_dir(target, rule, current, roots)) else {
        plan.needs_folder = true;
        return (plan, Work::Files(Vec::new()));
    };
    let mut writes = Vec::new();
    for (rel, data) in saves {
        if !safe_rel(&rel) {
            plan.leave(rel, LeftWhy::Unsafe);
            continue;
        }
        let dest = rel.split('/').fold(dir.clone(), |p, c| p.join(c));
        plan.items.push(Item {
            from: rel.clone(),
            to: dest.display().to_string(),
            slot: None,
            size: data.len() as u64,
            replaces: dest.is_file(),
            by: By::Rule,
            class: None,
        });
        writes.push((dest, data));
    }
    plan.matched = plan.items.iter().filter(|i| i.replaces).count();
    plan.base = Some(dir.display().to_string());
    (plan, Work::Files(writes))
}

/// An Xbox save slot's id for [`Pick::to`].
fn slot_id(container: &str, file: &str) -> String {
    format!("{container} / {file}")
}

fn build(ctx: &Ctx, src: &Loaded, target: &GameEntry, base: Option<&Path>, picks: &[Pick], new_slots: bool) -> Result<(Plan, Work)> {
    let (src_def, meta, files) = (&src.def, &src.meta, &src.files);
    let sentry = savelib::entry_of(src_def);
    let cross = crosssaves::shared(&sentry, target);
    let (current, roots) = snapshot::scan_own(target).unwrap_or_default();
    let mut plan = Plan {
        cross_platform: cross.is_none() && savelib::save_scope(&sentry) != savelib::save_scope(target),
        source: source_facts(src),
        target: target_facts(ctx, target, &current),
        keep: if current.is_empty() { Keep::Nothing } else { Keep::Cloud },
        ..Plan::default()
    };
    let has_wgs_source = wgs_dir(files.keys().map(String::as_str)).is_some();
    let abs: Vec<String> = current.iter().map(|f| f.abs.to_string_lossy().into_owned()).collect();
    let target_wgs = wgs_dir(abs.iter().map(String::as_str)).map(PathBuf::from);
    // Xbox containers are never copied as they are: their GUIDs and index
    // belong to one PC's Xbox app. And a version on another version's line
    // has that one's files there.
    let own_files = src.line == src_def.key && src.scope == savelib::save_scope(&sentry);
    if !has_wgs_source && target_wgs.is_none() && own_files && same_layout(src_def, target) {
        plan.same = true;
        let mut writes = Vec::new();
        for f in &meta.files {
            let dest = snapshot::resolve_logical(&roots, &f.path).ok();
            let to = dest.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| f.path.clone());
            let replaces = Path::new(&to).is_file();
            plan.items.push(Item { from: f.path.clone(), to, slot: None, size: f.size, replaces, by: By::Same, class: None });
            if let (Some(d), Some(data)) = (dest, files.get(&f.path)) {
                writes.push((d, data.clone()));
            }
        }
        plan.matched = plan.items.iter().filter(|i| i.replaces).count();
        // A target on another platform's line restores that one's files.
        return Ok(match src.zip.as_ref().filter(|_| crate::join::by_rule(target).is_none()) {
            Some(zip) => (plan, Work::Same(zip.clone())),
            None => (plan, Work::Files(writes)),
        });
    }
    // The same files on another platform (or in another place).
    if let Some(rule) = cross.filter(|_| !has_wgs_source && target_wgs.is_none()) {
        return Ok(by_rule(rule, src, target, &current, &roots, base, plan));
    }

    let (srcs, package, rule) = source_files(files)?;
    plan.from_xbox = package.is_some();
    plan.xbox_rule = rule;
    let mut kept = Vec::new();
    for s in srcs {
        if !safe_rel(&s.rel) {
            plan.leave(s.rel, LeftWhy::Unsafe);
        } else if slots::store_file(&s.rel) {
            plan.leave(s.rel, LeftWhy::StoreFile);
        } else {
            kept.push(s);
        }
    }
    let mut srcs = kept;

    // Into an Xbox version: replace the save slots it has.
    if let Some(dir) = target_wgs {
        plan.to_xbox = true;
        let (idx, containers) = wgs::read_dir(&dir)?;
        let named: Vec<xboxsaves::Named> = xboxsaves::named(&idx.package, &containers).into_iter().filter(|n| n.origin.is_some()).collect();
        let origin = |n: &xboxsaves::Named| n.origin.clone().unwrap_or_default();
        let ids: Vec<String> = named.iter().map(origin).map(|(c, f)| slot_id(&c, &f)).collect();
        let names: Vec<String> = named.iter().map(|n| n.path.clone()).collect();
        let classes: Vec<Option<String>> = named.iter().map(|n| gvas::class_of(&n.data)).collect();
        plan.slots = named
            .iter()
            .zip(&ids)
            .zip(&classes)
            .map(|((n, id), c)| Slot { id: id.clone(), name: n.path.clone(), class: short(c), size: n.data.len() as u64 })
            .collect();
        plan.target.files = named.len();
        let src_classes: Vec<Option<String>> = srcs.iter().map(|s| gvas::class_of(&s.data)).collect();
        let rels: Vec<String> = srcs.iter().map(|s| s.rel.clone()).collect();
        let paths: Vec<PathBuf> = names.iter().map(PathBuf::from).collect();
        let s = slot(&srcs, &src_classes, &ids, &names, &classes, &by_name(&rels, &paths), picks);
        let mut changes = Vec::new();
        let mut adds = Vec::new();
        for (i, src) in srcs.into_iter().enumerate() {
            if let Some((j, by)) = s.to[i] {
                let (c, f) = origin(&named[j]);
                plan.items.push(Item {
                    from: src.rel.clone(),
                    to: names[j].clone(),
                    slot: Some(ids[j].clone()),
                    size: src.data.len() as u64,
                    replaces: true,
                    by,
                    class: if by == By::Class { short(&src_classes[i]) } else { None },
                });
                changes.push((c, f, src.data));
            } else if let Some(choices) = &s.open[i] {
                plan.open.push(Open {
                    from: src.rel,
                    size: src.data.len() as u64,
                    class: short(&src_classes[i]),
                    choices: choices.iter().map(|&j| ids[j].clone()).collect(),
                });
            } else if s.skip[i] {
                plan.leave(src.rel, LeftWhy::Skipped);
            } else {
                let why = left_why(i, &s, &src_classes, &classes);
                // No slot for it: a new one, when the game's rule can name it.
                let fresh = (why == LeftWhy::NoSlot).then(|| xboxsaves::new_slot(&idx.package, &containers, &src.rel)).flatten();
                match fresh {
                    Some((c, f)) if new_slots => {
                        // Named the way the slot will read back.
                        let shown = xboxsaves::named(&idx.package, &[wgs::Container { name: c.clone(), files: vec![(f.clone(), Vec::new())] }])
                            .into_iter()
                            .next()
                            .map_or_else(|| src.rel.clone(), |n| n.path);
                        plan.items.push(Item {
                            from: src.rel.clone(),
                            to: shown,
                            slot: None,
                            size: src.data.len() as u64,
                            replaces: false,
                            by: By::New,
                            class: None,
                        });
                        adds.push((c, f, src.data));
                    }
                    Some(_) => {
                        plan.new_slots.push(src.rel.clone());
                        plan.leave(src.rel, why);
                    }
                    None => plan.leave(src.rel, why),
                }
            }
        }
        plan.matched = changes.len();
        plan.base = Some(dir.display().to_string());
        return Ok((plan, Work::Xbox(dir, changes, adds)));
    }

    // Plain files.
    let targets: Vec<PathBuf> = match base {
        Some(b) => current.iter().map(|f| f.abs.clone()).filter(|p| p.starts_with(b)).collect(),
        None => current.iter().map(|f| f.abs.clone()).collect(),
    };
    if plan.from_xbox && plan.xbox_rule.is_none() {
        with_target_extensions(&mut srcs, &targets);
    }
    let rels: Vec<String> = srcs.iter().map(|s| s.rel.clone()).collect();
    let placed = align(&rels, &targets).or_else(|| match base {
        Some(b) => Some((b.to_path_buf(), 0, 0)),
        None => common_dir(&targets).map(|d| (d, 0, 0)),
    });
    let Some((dir, k, _)) = placed else {
        plan.needs_folder = true;
        return Ok((plan, Work::Files(Vec::new())));
    };
    let src_classes: Vec<Option<String>> = srcs.iter().map(|s| gvas::class_of(&s.data)).collect();
    let any_class = src_classes.iter().any(Option::is_some);
    let classes: Vec<Option<String>> = targets.iter().map(|t| if any_class { class_at(t) } else { None }).collect();
    let ids: Vec<String> = targets.iter().map(|t| t.display().to_string()).collect();
    plan.slots = targets
        .iter()
        .zip(&ids)
        .zip(&classes)
        .take(500)
        .map(|((t, id), c)| Slot { id: id.clone(), name: id.clone(), class: short(c), size: std::fs::metadata(t).map(|m| m.len()).unwrap_or(0) })
        .collect();
    let index: HashMap<String, usize> = targets.iter().enumerate().map(|(i, t)| (norm(t), i)).collect();
    let dests: Vec<PathBuf> = srcs.iter().map(|s| strip(&s.rel, k).split('/').fold(dir.clone(), |p, c| p.join(c))).collect();
    let by_names: Vec<Option<usize>> = dests.iter().map(|d| index.get(&norm(d)).copied()).collect();
    let s = slot(&srcs, &src_classes, &ids, &ids, &classes, &by_names, picks);
    let mut writes = Vec::new();
    for (i, src) in srcs.into_iter().enumerate() {
        let (dest, by) = match s.to[i] {
            Some((j, by)) => (targets[j].clone(), by),
            None if s.skip[i] => {
                plan.leave(src.rel, LeftWhy::Skipped);
                continue;
            }
            None if s.open[i].is_some() => {
                let choices = s.open[i].iter().flatten().map(|&j| ids[j].clone()).collect();
                plan.open.push(Open { from: src.rel, size: src.data.len() as u64, class: short(&src_classes[i]), choices });
                continue;
            }
            // Its name's file is another kind of save, or another file goes there.
            None if by_names[i].is_some() => {
                let why = if by_names[i].is_some_and(|j| s.claimed[j]) { LeftWhy::Taken } else { LeftWhy::Mismatch };
                plan.leave(src.rel, why);
                continue;
            }
            None => (dests[i].clone(), By::New),
        };
        plan.items.push(Item {
            from: src.rel.clone(),
            to: dest.display().to_string(),
            slot: (by != By::New).then(|| dest.display().to_string()),
            size: src.data.len() as u64,
            replaces: dest.is_file(),
            by,
            class: if by == By::Class { short(&src_classes[i]) } else { None },
        });
        writes.push((dest, src.data));
    }
    plan.matched = plan.items.iter().filter(|i| i.replaces).count();
    plan.base = Some(dir.display().to_string());
    Ok((plan, Work::Files(writes)))
}

/// The files of `tgt`, which syncs on another version's line
/// ([`GameEntry::bind`]), that the version made of its saves before a
/// migration has as they are.
fn kept_first(tgt: &GameEntry) -> HashSet<String> {
    let files = crate::converted::kept_whole(tgt).or_else(|| snapshot::scan(tgt).ok().map(|(now, _)| now)).unwrap_or_default();
    files.iter().map(|f| norm(&f.abs)).collect()
}

/// Files of the target that nothing keeps first aren't replaced: the copies
/// a PC has of its farms on a Switch's line, the settings beside the saves a
/// rule shares. The plan names them.
fn spare_unkept(plan: &mut Plan, work: Work, tgt: &GameEntry) -> Work {
    let Work::Files(mut writes) = work else { return work };
    let kept = kept_first(tgt);
    let mut spared: HashSet<String> = HashSet::new();
    writes.retain(|(dest, data)| {
        let goes = !dest.exists() || kept.contains(&norm(dest)) || std::fs::read(dest).is_ok_and(|old| old == *data);
        if !goes {
            spared.insert(dest.display().to_string());
        }
        goes
    });
    let (out, items): (Vec<Item>, Vec<Item>) = std::mem::take(&mut plan.items).into_iter().partition(|i| spared.contains(&i.to));
    plan.items = items;
    plan.matched = plan.items.iter().filter(|i| i.replaces).count();
    for i in out {
        plan.leave(i.from, LeftWhy::Unkept);
    }
    Work::Files(writes)
}

/// The plan for a target on this device, with what stops it.
fn plan_local(ctx: &Ctx, req: &Request, src: &Loaded, probe: &dyn Probe) -> Result<(Plan, Work, GameEntry)> {
    let tgt = ctx.game(&req.target)?;
    let base = req.base();
    let (mut plan, mut work) = build(ctx, src, &tgt, base.as_deref(), &req.picks, req.new_slots.unwrap_or(false))?;
    if !tgt.bind.is_empty() {
        work = spare_unkept(&mut plan, work, &tgt);
    }
    // Steam Cloud is off for a game Ludonimbus took over, synced or not.
    plan.steam_cloud = tgt.store.is_some() && !matches!(crate::steamcloud::state(&tgt), crate::steamcloud::State::Managed | crate::steamcloud::State::Unsynced);
    // Outside the library its saves are kept on this PC, not in the cloud.
    if installs::is_outside(&tgt.key) && plan.keep == Keep::Cloud {
        plan.keep = Keep::Here;
    }
    let mut blocked = blockers(&ctx.cfg, req, probe);
    blocked.extend(plan_blockers(&plan, &plan.target.name));
    plan.blockers = blocked;
    Ok((plan, work, tgt))
}

/// `req` with the versions outside the library it names ([`From::install`],
/// [`Request::target_install`]) made entries of `ctx` for the time it is
/// used ([`installs::entry`]), and named by those entries' keys. Everything
/// else reads it as it reads any version on this PC; nothing is saved.
pub fn prepare(ctx: Ctx, req: &Request) -> Result<(Ctx, Request)> {
    let mut req = req.clone();
    let mut ctx = ctx;
    let outside = match (req.from.install.take(), req.from.found.take()) {
        (Some(id), _) => Some(installs::entry(&id)?),
        (None, Some(f)) => Some(installs::found_entry(&f)?),
        (None, None) => None,
    };
    if let Some(g) = outside {
        req.from = From { key: g.key.clone(), snapshot: None, install: None, found: None };
        ctx = ctx.with_game(g);
    }
    let outside = match (req.target_install.take(), req.target_found.take()) {
        (Some(id), _) => Some(installs::entry(&id)?),
        (None, Some(f)) => Some(installs::found_entry(&f)?),
        (None, None) => None,
    };
    if let Some(g) = outside {
        req.target = g.key.clone();
        ctx = ctx.with_game(g);
    }
    Ok((ctx, req))
}

/// What the migration `req` would do (see the module's notes), with what
/// stops it now.
pub fn plan(ctx: &Ctx, req: &Request, probe: &dyn Probe) -> Result<Plan> {
    let src = load(ctx, &req.from)?;
    if ctx.cfg.game(&req.target).is_none() {
        let (mut plan, _) = cloud_build(ctx, &src, &req.target)?;
        plan.blockers = plan_blockers(&plan, &plan.target.name);
        return Ok(plan);
    }
    Ok(plan_local(ctx, req, &src, probe)?.0)
}

/// [`plan`] of save version `id` of `source` to `target` (a game on this
/// device). `base` overrides the target folder.
pub fn plan_version(ctx: &Ctx, source: &str, id: &str, target: &str, base: Option<&Path>) -> Result<Plan> {
    plan(ctx, &Request::version(source, id, target, base), &Nothing)
}

fn applied_comment(def: &CloudGame, meta: &SnapshotMeta, local: bool) -> String {
    let at = meta.created_at.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M");
    if local {
        return crate::tr!("迁移自本机「{}」的存档（{}）", "Moved from the saves of \"{}\" on this PC ({})", def.name, at);
    }
    crate::tr!("应用自「{}」在 {} 的版本（{}）", "Applied from \"{}\", the version saved at {} ({})", def.name, at, meta.device_name)
}

/// Apply to a Switch version only in the cloud: its new newest version.
fn apply_to_cloud(ctx: &Ctx, src: &Loaded, plan: Plan, work: CloudWork, target: &str) -> Result<Outcome> {
    let list: Vec<(String, Vec<u8>)> = work.files.into_iter().collect();
    let device = (ctx.cfg.device.id.as_str(), ctx.cfg.device.name.as_str());
    let cloud = ctx.cloud()?;
    let line = cloud.open(target)?;
    let origin = match src.zip {
        Some(_) => cloud.place(&src.line).ok().map(|from| crate::cloud::v2::Origin {
            game: from.game,
            line: from.line,
            snapshot: src.meta.id.clone(),
            how: how(&plan),
            extra: Default::default(),
        }),
        None => None,
    };
    let new = sync::queue_files(
        &line,
        &sync::Foreign {
            key: target,
            files: &list,
            trigger: Trigger::Restore,
            parent: work.parent,
            over_all: true,
            device,
            platform: "",
            comment: &applied_comment(&src.def, &src.meta, src.zip.is_none()),
            game_version: work.version,
            origin,
        },
    )?;
    // Nothing uploads this game's queue later (it isn't on this PC), so it
    // is now or not at all.
    let uploaded = sync::upload_pending(cloud, &new);
    let _ = sync::drop_pending(&new);
    uploaded?;
    if let Some(z) = work.head_zip {
        let _ = std::fs::remove_file(z);
    }
    Ok(Outcome::Uploaded { id: new.id })
}

/// How a save version applied here came about (docs/archive/plan-v2.md, section 9):
/// `copy` for one taken as it is, `convert:<how>` for one written another
/// way (`xbox`: out of or into the Xbox app's containers; `rule`: by a
/// cross-platform rule; `files`: placed by file name or save class).
pub fn how(plan: &Plan) -> String {
    match plan {
        p if p.same => "copy".to_string(),
        p if p.from_xbox || p.to_xbox => "convert:xbox".to_string(),
        p if p.format_rule.is_some() => "convert:rule".to_string(),
        _ => "convert:files".to_string(),
    }
}

/// Where the version applied comes from, for the new version's `origin`,
/// and how long the game had been played when it was made. One listing of
/// the source's line (its playtime is in the line's index). When the cloud
/// can't say, the version is made all the same, without them; saves read
/// from this PC have neither.
fn copy_of(ctx: &Ctx, src: &Loaded, plan: &Plan) -> sync::CopyOf {
    if src.zip.is_none() {
        return sync::CopyOf { origin: None, playtime: None, device: src.meta.device_name.clone() };
    }
    let line = ctx.cloud().ok().and_then(|c| c.open(&src.line).ok());
    let playtime = line.as_ref().and_then(|l| l.view.get(&src.meta.id)).and_then(|e| e.playtime());
    let origin = line.map(|l| crate::cloud::v2::Origin {
        game: l.place.game.clone(),
        line: l.place.line.clone(),
        snapshot: src.meta.id.clone(),
        how: how(plan),
        extra: Default::default(),
    });
    sync::CopyOf { origin, playtime, device: src.meta.device_name.clone() }
}

/// Files written by [`write_all`], with what they replaced: put back when
/// what follows fails.
struct Written(Vec<(PathBuf, Option<Vec<u8>>)>);

impl Written {
    fn undo(self) {
        for (p, old) in self.0.into_iter().rev() {
            match old {
                Some(b) => {
                    let _ = crate::util::atomic_write(&p, &b);
                }
                None => {
                    let _ = std::fs::remove_file(&p);
                }
            }
        }
    }
}

/// Write each file in turn; one that fails puts back the ones before it
/// and says which it was (its index).
fn write_all(writes: &[(PathBuf, Vec<u8>)]) -> std::result::Result<Written, (usize, anyhow::Error)> {
    let mut done = Written(Vec::new());
    for (i, (dest, data)) in writes.iter().enumerate() {
        let old = std::fs::read(dest).ok();
        if let Err(e) = crate::util::atomic_write(dest, data) {
            done.undo();
            return Err((i, e));
        }
        done.0.push((dest.clone(), old));
    }
    Ok(done)
}

/// Write the migration's files into the target. `failed_at`: the source file
/// a write failed at; `wrote`: the saves were changed.
fn write_work(src: &Loaded, plan: &Plan, work: Work, tgt: &GameEntry, failed_at: &RefCell<Option<String>>, wrote: &Cell<bool>) -> Result<()> {
    match work {
        Work::Same(zip) => {
            // What isn't among the target's saves here is left out, and
            // the log says which files.
            snapshot::apply(&zip, &src.meta, tgt)?;
        }
        Work::Xbox(dir, changes, adds) => {
            wgs::write(&dir, &changes, &adds)?;
        }
        Work::Files(writes) => {
            let written = write_all(&writes).map_err(|(i, e)| {
                *failed_at.borrow_mut() = plan.items.get(i).map(|it| it.from.clone());
                e.context(crate::tr!("写入 {} 失败", "Writing {} failed", writes[i].0.display()))
            })?;
            // Files written outside the target's save locations wouldn't sync.
            let now = crate::converted::sources(tgt).or_else(|| snapshot::scan(tgt).ok().map(|(now, _)| now)).unwrap_or_default();
            let seen: HashSet<String> = now.iter().map(|f| norm(&f.abs)).collect();
            if !plan.same && !writes.iter().any(|(d, _)| seen.contains(&norm(d))) {
                written.undo();
                bail!(crate::tr!(
                    "{} 不在「{}」的存档位置里，写进去也不会同步。请换一个目标文件夹",
                    "{} isn't among the save locations of \"{}\", so files written there wouldn't sync. Choose another target folder",
                    plan.base.clone().unwrap_or_default(),
                    tgt.name
                ));
            }
        }
    }
    wrote.set(true);
    Ok(())
}

/// Write the migration's files into the target (its saves kept in the cloud
/// first, the result its newest version).
fn execute(ctx: &Ctx, src: &Loaded, plan: &Plan, work: Work, tgt: &GameEntry, failed_at: &RefCell<Option<String>>, wrote: &Cell<bool>) -> Result<Outcome> {
    let comment = applied_comment(&src.def, &src.meta, src.zip.is_none());
    let copy_of = copy_of(ctx, src, plan);
    sync::apply_external(ctx, tgt, &comment, Some(copy_of), || write_work(src, plan, work, tgt, failed_at, wrote))
}

/// Write into a version outside the library: its saves kept on this PC
/// first ([`keephere`]); nothing goes to the cloud. The id of what was kept.
fn execute_here(src: &Loaded, plan: &Plan, work: Work, tgt: &GameEntry, failed_at: &RefCell<Option<String>>, wrote: &Cell<bool>) -> Result<String> {
    let from = plan.source.name.clone();
    let keeping = keephere::keep(tgt, &from)?;
    if let Err(e) = write_work(src, plan, work, tgt, failed_at, wrote) {
        // Written in part: what it had goes back.
        if wrote.get() {
            let _ = keephere::undo(&keeping.id);
        } else {
            keephere::forget(&keeping.id);
        }
        return Err(e);
    }
    keephere::done(&keeping, tgt)?;
    Ok(keeping.id)
}

/// Run the migration `req`: plan it again (with what is running now), and
/// write it unless something stops it. A failure is a report too, with the
/// reason and whether the target's saves are as they were.
pub fn run(ctx: &Ctx, req: &Request, probe: &dyn Probe) -> Report {
    let src = match load(ctx, &req.from) {
        Ok(s) => s,
        Err(e) => return Report::failed(format!("{e:#}"), None, true, Vec::new()),
    };
    let report = if ctx.cfg.game(&req.target).is_none() { run_cloud(ctx, req, &src) } else { run_local(ctx, req, &src, probe) };
    if report.failed.is_none() {
        if let Some(z) = &src.zip {
            let _ = std::fs::remove_file(z);
        }
    }
    report
}

fn run_cloud(ctx: &Ctx, req: &Request, src: &Loaded) -> Report {
    let (plan, work) = match cloud_build(ctx, src, &req.target) {
        Ok(p) => p,
        Err(e) => return Report::failed(format!("{e:#}"), None, true, Vec::new()),
    };
    if let Some(b) = plan_blockers(&plan, &plan.target.name).first() {
        return Report::failed(b.text(), None, true, plan.left);
    }
    let left = plan.left.clone();
    let moved = plan.items.clone();
    let converted = plan.conversion.is_some().then(|| work.scope.clone());
    match apply_to_cloud(ctx, src, plan, work, &req.target) {
        Ok(o) => {
            if let Some(scope) = converted {
                crate::converted::done_by_hand(ctx, (&src.def.key, &src.scope), (&req.target, &scope));
            }
            Report { outcome: Some(o), moved, left, failed: None, undo: false, kept: None }
        }
        Err(e) => Report::failed(format!("{e:#}"), None, true, left),
    }
}

fn run_local(ctx: &Ctx, req: &Request, src: &Loaded, probe: &dyn Probe) -> Report {
    let (plan, work, tgt) = match plan_local(ctx, req, src, probe) {
        Ok(p) => p,
        Err(e) => return Report::failed(format!("{e:#}"), None, true, Vec::new()),
    };
    if let Some(b) = plan.blockers.first() {
        return Report::failed(b.text(), None, true, plan.left);
    }
    let (failed_at, wrote) = (RefCell::new(None), Cell::new(false));
    // From here on the user can let the two versions sync.
    let by_hand = || {
        if plan.conversion.is_some() {
            crate::converted::done_by_hand(ctx, (&src.def.key, &src.scope), (&tgt.key, &savelib::save_scope(&tgt)));
        }
    };
    if installs::is_outside(&tgt.key) {
        return match execute_here(src, &plan, work, &tgt, &failed_at, &wrote) {
            Ok(id) => {
                by_hand();
                Report { outcome: None, moved: plan.items, left: plan.left, failed: None, undo: false, kept: Some(id) }
            }
            // A failure puts back what was written.
            Err(e) => Report::failed(format!("{e:#}"), failed_at.into_inner(), true, plan.left),
        };
    }
    match execute(ctx, src, &plan, work, &tgt, &failed_at, &wrote) {
        Ok(outcome) => {
            by_hand();
            Report { outcome: Some(outcome), moved: plan.items, left: plan.left, failed: None, undo: sync::undoable(&tgt.key).is_some(), kept: None }
        }
        Err(e) => {
            let reason = if wrote.get() {
                // Written and kept, but the new version wasn't made: the next sync uploads it.
                crate::tr!("存档已写入，但新版本没能上传：{:#}", "The saves were written, but the new version couldn't be uploaded: {:#}", e)
            } else {
                format!("{e:#}")
            };
            Report::failed(reason, failed_at.into_inner(), !wrote.get(), plan.left)
        }
    }
}

/// Apply save version `id` of `source` to `target`, nothing picked and
/// nothing checked for running (the caller has): the outcome, or why not.
pub fn apply(ctx: &Ctx, source: &str, id: &str, target: &str, base: Option<&Path>) -> Result<Outcome> {
    let r = run(ctx, &Request::version(source, id, target, base), &Nothing);
    match (r.outcome, r.failed) {
        (Some(o), None) => Ok(o),
        (_, Some(f)) => Err(anyhow!(f.reason)),
        (None, None) => Err(anyhow!(Blocker::Nothing.text())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_the_shared_folder() {
        assert_eq!(strip_common(&["{appdata}/Game/Saves/a.sav", "{appdata}/Game/Saves/b/c.sav"]), vec!["a.sav", "b/c.sav"]);
        assert_eq!(strip_common(&["{x}/One/save.dat"]), vec!["save.dat"]);
    }

    #[test]
    fn aligns_by_file_names() {
        let t = |p: &str| PathBuf::from(p);
        // The Steam version's folder holds the same files deeper down.
        let targets = vec![
            t("C:/Steam/userdata/1/2/remote/Saves/slot1.sav"),
            t("C:/Steam/userdata/1/2/remote/Saves/slot2.sav"),
            t("C:/Steam/userdata/1/2/remote/config.ini"),
        ];
        let sources = vec!["Saves/slot1.sav".to_string(), "Saves/slot2.sav".into(), "Saves/slot3.sav".into()];
        let (base, k, n) = align(&sources, &targets).unwrap();
        assert_eq!((norm(&base), k, n), ("c:/steam/userdata/1/2/remote".to_string(), 0, 2));
        // Sources one folder deeper than the target's.
        let sources = vec!["GameName/slot1.sav".to_string()];
        let (base, k, _) = align(&sources, &targets).unwrap();
        assert_eq!((norm(&base), k), ("c:/steam/userdata/1/2/remote/saves".to_string(), 1));
        assert!(align(&["other.bin".to_string()], &targets).is_none());
        // Relative targets (an Xbox version's save slots).
        let (base, k, n) = align(&["0123/Level.sav".to_string()], &[t("0123/Level.sav")]).unwrap();
        assert_eq!((norm(&base), k, n), (String::new(), 0, 1));
    }

    #[test]
    fn slot_names_match_without_the_extension() {
        let slots = vec![PathBuf::from("DA_Screenshots"), PathBuf::from("DA_MS7"), PathBuf::from("Slot1.sav")];
        let rels = vec!["DA_Screenshots.sav".to_string(), "DA_Main_RELEASE.sav".into(), "steam_autocloud.vdf".into()];
        assert_eq!(by_name(&rels, &slots), vec![Some(0), None, None]);
        assert_eq!(by_name(&["Slot1.sav".to_string()], &slots), vec![Some(2)]);
        assert_eq!(without_ext("a/b.sav"), "a/b");
    }

    #[test]
    fn names_from_the_generic_xbox_rule_take_the_targets_extension() {
        let t = |p: &str| PathBuf::from(p);
        let src = |rel: &str| Src { rel: rel.to_string(), data: Vec::new() };
        // The Steam version of an Unreal game; one name has two extensions.
        let targets = vec![
            t("C:/L/Game/Saved/SaveGames/7656/DA_Main.sav"),
            t("C:/L/Game/Saved/SaveGames/7656/Profile.sav"),
            t("C:/L/Game/Saved/SaveGames/7656/Two.sav"),
            t("C:/L/Game/Saved/SaveGames/7656/Two.bak"),
        ];
        let mut srcs = vec![src("DA_Main"), src("profile"), src("Two"), src("New"), src("Has.ext")];
        with_target_extensions(&mut srcs, &targets);
        let rels: Vec<&str> = srcs.iter().map(|s| s.rel.as_str()).collect();
        assert_eq!(rels, vec!["DA_Main.sav", "profile.sav", "Two", "New", "Has.ext"]);
        let rels: Vec<String> = srcs.iter().map(|s| s.rel.clone()).collect();
        let (base, k, n) = align(&rels, &targets).unwrap();
        assert_eq!((norm(&base), k, n), ("c:/l/game/saved/savegames/7656".to_string(), 0, 2));
    }

    #[test]
    fn picks_names_and_classes_in_that_order() {
        let src = |rel: &str, class: &str| Src { rel: rel.to_string(), data: gvas::sample(class, b"") };
        let srcs = vec![src("Main.sav", "/G/A.A_C"), src("Settings.sav", "/G/S.S_C"), src("Shots.sav", "/G/P.P_C"), src("Extra.sav", "/G/A.A_C")];
        let src_classes: Vec<Option<String>> = srcs.iter().map(|s| gvas::class_of(&s.data)).collect();
        let ids: Vec<String> = ["MS7", "Settings", "Shots"].iter().map(|s| s.to_string()).collect();
        let classes = vec![Some("/G/A.A_C".to_string()), Some("/G/X.X_C".to_string()), Some("/G/P.P_C".to_string())];
        // `Settings` has the name but another class; `Shots` the name and class.
        let by_names = vec![None, Some(1), Some(2), None];
        let s = slot(&srcs, &src_classes, &ids, &ids, &classes, &by_names, &[]);
        assert_eq!(s.to, vec![Some((0, By::Class)), None, Some((2, By::Name)), None]);
        assert_eq!(left_why(3, &s, &src_classes, &classes), LeftWhy::Taken);
        assert_eq!(left_why(1, &s, &src_classes, &classes), LeftWhy::NoSlot);
        // The user sends `Extra` to the slot `Main` had, and leaves `Shots` out.
        let picks = vec![Pick { from: "Extra.sav".into(), to: Some("MS7".into()) }, Pick { from: "Shots.sav".into(), to: None }];
        let s = slot(&srcs, &src_classes, &ids, &ids, &classes, &by_names, &picks);
        assert_eq!(s.to, vec![None, None, None, Some((0, By::Picked))]);
        assert!(s.skip[2]);
    }

    #[test]
    fn running_programs_block() {
        struct Fake(Vec<&'static str>, bool);
        impl Probe for Fake {
            fn processes(&self) -> Vec<String> {
                self.0.iter().map(|s| s.to_lowercase()).collect()
            }
            fn wrapper(&self, _key: &str) -> bool {
                false
            }
            fn busy(&self, _key: &str) -> bool {
                self.1
            }
        }
        let mut cfg = AppConfig::default();
        let xbox = GameEntry {
            key: "game-xbox".into(),
            name: "Game".into(),
            // Forward slashes: a path separator on Windows and Linux alike.
            exe: Some(PathBuf::from("C:/XboxGames/Game/Content/Game.exe")),
            saves: vec!["{localappdata}/Packages/Game_x/SystemAppData/wgs/**".into()],
            ..Default::default()
        };
        let steam = GameEntry { key: "game".into(), name: "Game".into(), exe: Some(PathBuf::from("C:/Steam/Game/Game-Win64.exe")), ..Default::default() };
        cfg.games = vec![xbox, steam];
        let req = Request {
            from: From { key: "game".into(), snapshot: None, install: None, found: None },
            target: "game-xbox".into(),
            target_install: None,
            target_found: None,
            base: None,
            picks: Vec::new(),
            new_slots: None,
        };
        assert!(blockers(&cfg, &req, &Fake(vec!["explorer.exe"], false)).is_empty());
        let found = blockers(&cfg, &req, &Fake(vec!["game.exe", "XboxPcApp.exe", "game-win64.exe"], true));
        assert_eq!(found.len(), 4, "{found:?}");
        assert!(matches!(&found[0], Blocker::Running { process, .. } if process == "Game.exe"));
        assert!(matches!(&found[1], Blocker::Running { process, .. } if process == "Game-Win64.exe"));
        assert_eq!(found[2], Blocker::XboxApp { process: XBOX_APP.into() });
        assert!(matches!(found[3], Blocker::Syncing { .. }));
        assert!(found.iter().all(Blocker::live));
        // A version in the cloud is read from there: the Steam version running doesn't matter.
        let req = Request { from: From { key: "game".into(), snapshot: Some("01".into()), install: None, found: None }, ..req };
        assert_eq!(blockers(&cfg, &req, &Fake(vec!["game-win64.exe"], false)), vec![]);
    }

    #[test]
    fn finds_xbox_containers() {
        let p = [
            "{localappdata}/Packages/X_y/SystemAppData/wgs/0009_00AB/containers.index",
            "{localappdata}/Packages/X_y/SystemAppData/wgs/0009_00AB/ABC/container.1",
        ];
        assert_eq!(wgs_dir(p.iter().copied()).as_deref(), Some("{localappdata}/Packages/X_y/SystemAppData/wgs/0009_00AB"));
        assert_eq!(wgs_dir(["{appdata}/Game/containers.index"].iter().copied()), None);
        let windows = r"C:\Users\me\AppData\Local\Packages\X_y\SystemAppData\wgs\t\containers.index";
        assert_eq!(wgs_dir([windows].iter().copied()).as_deref(), Some("C:/Users/me/AppData/Local/Packages/X_y/SystemAppData/wgs/t"));
    }
}
