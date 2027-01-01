//! Cloud layout 2: what its files contain and where they live
//! (docs/archive/plan-v2.md, section 3). Reading a save line through a `Store` is in
//! [`super::line`].
//!
//! Rules every type here follows (section 3.9):
//! - Fields this build doesn't know are kept in `extra` and written back, so
//!   an older build never erases what a newer one added.
//! - Values a newer build may extend (`trigger`, `platform`, `scope`) are
//!   plain strings, so reading never fails on a new one.
//! - The outer fields of a manifest (`v`, `id`, `line`, `vv`, `side`,
//!   `deviceId`, `createdAt`, `requires`) keep their meaning forever: a build
//!   that can't restore a snapshot can still tell which one is newest.

use super::known::Known;
use super::store::{is_safe_name, join, Store};
use crate::state::NOT_CHOSEN;
use crate::vv::Vv;
use anyhow::{bail, Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The layout this build reads and writes.
pub const LAYOUT: u32 = 2;
/// The `requires` entries this build understands, in `format.json` and in
/// manifests.
pub const SUPPORTED: &[&str] = &[];

pub const FORMAT_FILE: &str = "format.json";
pub const INDEX_FILE: &str = "index.json";
pub const PIN_SUFFIX: &str = ".pin.json";
pub const MARK_SUFFIX: &str = ".incomplete.json";

/// Fields this build doesn't know.
pub type Extra = serde_json::Map<String, serde_json::Value>;

fn is_false(b: &bool) -> bool {
    !*b
}

fn one() -> u32 {
    1
}

/// The entries of `requires` this build doesn't understand.
pub fn unknown(requires: &[String]) -> Vec<String> {
    requires.iter().filter(|r| !SUPPORTED.contains(&r.as_str())).cloned().collect()
}

// ---------------------------------------------------------------- format.json

/// `format.json` in the cloud root.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormatFile {
    pub layout: u32,
    /// The first Ludonimbus version that can write this cloud (shown in the
    /// "please update" message).
    #[serde(default)]
    pub min_app: String,
    /// Features in use that a build must know to write here.
    #[serde(default)]
    pub requires: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migrated_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migrated_by: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// What this build may do with a cloud.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Access {
    /// No `format.json`: the 0.6 layout, not migrated yet.
    Legacy,
    ReadWrite,
    /// Written by a newer Ludonimbus: never upload, change or delete anything.
    ReadOnly {
        layout: u32,
        unknown: Vec<String>,
        min_app: String,
    },
}

/// `None` when the cloud has no `format.json`. A file that can't be parsed is
/// an error, never "legacy": treating a damaged marker as the old layout
/// would let this build write the wrong way.
pub fn read_format(store: &dyn Store) -> Result<Option<FormatFile>> {
    match store.read(FORMAT_FILE)? {
        None => Ok(None),
        Some(bytes) => {
            serde_json::from_slice(&bytes).map(Some).with_context(|| crate::tr!("云端的 format.json 读不懂", "Can't understand format.json in the cloud"))
        }
    }
}

pub fn access(format: Option<&FormatFile>) -> Access {
    let Some(f) = format else { return Access::Legacy };
    let unknown = unknown(&f.requires);
    if f.layout > LAYOUT || !unknown.is_empty() {
        return Access::ReadOnly { layout: f.layout, unknown, min_app: f.min_app.clone() };
    }
    if f.layout < LAYOUT {
        return Access::Legacy;
    }
    Access::ReadWrite
}

// ---------------------------------------------------------------------- paths

pub fn game_record_path(game: &str) -> String {
    join(&["library", &format!("{game}.json")])
}

/// Where a game's content packs live. `folder` is one of the record's
/// `folders`.
pub fn packs_dir(folder: &str) -> String {
    join(&["games", folder, "packs"])
}

pub fn pack_path(folder: &str, pack: &str) -> String {
    join(&[&packs_dir(folder), &format!("{pack}.zip")])
}

/// The default place of a save line's manifests (a line records its own
/// `path`, so merged and migrated lines can live elsewhere).
pub fn line_dir(folder: &str, line: &str) -> String {
    join(&["games", folder, "saves", line])
}

pub fn manifest_path(line_dir: &str, id: &str) -> String {
    join(&[line_dir, &format!("{id}.json")])
}

pub fn pin_path(line_dir: &str, id: &str) -> String {
    join(&[line_dir, &format!("{id}{PIN_SUFFIX}")])
}

/// Where the mark of a snapshot that is missing a pack is ([`Mark`]):
/// beside its pin, in the line's first folder.
pub fn mark_path(line_dir: &str, id: &str) -> String {
    join(&[line_dir, &format!("{id}{MARK_SUFFIX}")])
}

pub fn index_path(line_dir: &str) -> String {
    join(&[line_dir, INDEX_FILE])
}

/// Where 0.6 keeps the snapshots of the game `key`: manifest and zip side by
/// side. A migrated line reads it as one of its folders ([`Line::also`]);
/// nothing in it is ever moved.
pub fn legacy_dir(key: &str) -> String {
    join(&["games", key, "snapshots"])
}

/// The game key when `line_dir` is a folder of the 0.6 layout
/// (`games/<key>/snapshots`).
pub fn legacy_key(line_dir: &str) -> Option<&str> {
    let mut parts = line_dir.split('/');
    match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some("games"), Some(key), Some("snapshots"), None) if !key.is_empty() => Some(key),
        _ => None,
    }
}

/// Where the versions the user deleted from `line_dir` are recorded
/// (`<id>.json` each). For a folder of the 0.6 layout that is where 0.6 has
/// its own (`games/<key>/trash`), so a device still on 0.6 sees them too.
pub fn trash_dir(line_dir: &str) -> String {
    match legacy_key(line_dir) {
        Some(key) => join(&["games", key, "trash"]),
        None => join(&[line_dir, "trash"]),
    }
}

pub fn trash_path(line_dir: &str, id: &str) -> String {
    join(&[&trash_dir(line_dir), &format!("{id}.json")])
}

/// Snapshot ids are ULIDs. Anything else in a line's folder isn't a manifest
/// (a file kind added by a later version) and is left alone.
pub fn is_snapshot_id(s: &str) -> bool {
    s.len() == 26 && s.bytes().all(|b| b.is_ascii_alphanumeric())
}

// ---------------------------------------------------------------- game record

/// `library/<game id>.json`: the game one card stands for.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameRecord {
    pub id: String,
    pub name: String,
    /// The game's identities on each platform, e.g. `steam:413150`.
    #[serde(default)]
    pub ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
    /// Data folders under `games/`. New data goes to the first; all are read.
    #[serde(default)]
    pub folders: Vec<String>,
    #[serde(default)]
    pub lines: Vec<Line>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Which of the game's versions sync with each other, where a user set
    /// it: at most one for each version, the one made last. Versions before
    /// 1.2 keep them as they are.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sync: Vec<SyncChoice>,
    /// The platforms a user has converted saves between by hand (「存档转换」),
    /// for a game that keeps them in different formats there: once is what
    /// lets versions on the two sync with each other ([`crate::versions`]).
    /// Versions before 1.2 keep them as they are.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub converted: Vec<ByHand>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    /// Set on the record that lost when two devices created the same game.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged_into: Option<String>,
    /// When the record was made. Of two records for the same game, the one
    /// made first stays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub rev: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub updated_by: String,
    #[serde(flatten)]
    pub extra: Extra,
}

impl GameRecord {
    /// Refuse a record whose places in the cloud aren't plain ones: its id
    /// and each of its folders one name, each line's path and the places it
    /// reads relative paths with no `..`, empty segment, `\` or drive. Every
    /// read and write of the game's saves goes where these say, and a record
    /// is a file anyone who can write to the cloud can change.
    pub fn check(&self) -> Result<()> {
        let path = |p: &str| !p.is_empty() && p.split('/').all(is_safe_name);
        let names = std::iter::once(&self.id).chain(&self.folders).find(|n| !is_safe_name(n));
        let paths = || self.lines.iter().flat_map(|l| std::iter::once(&l.path).chain(&l.also)).find(|p| !path(p));
        match names.or_else(paths) {
            None => Ok(()),
            Some(bad) => bail!(crate::tr!("云端的游戏记录 {} 里有不安全的路径：{}", "The game record {} in the cloud has an unsafe path: {}", self.id, bad)),
        }
    }
}

pub const SCOPE_SHARED: &str = "shared";
pub const SCOPE_INDEPENDENT: &str = "independent";

/// A save line: saves that can read each other and share one history.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    pub id: String,
    /// Which set of canonical paths its snapshots use: `pc`, `nx`,
    /// `adapter:<rule>` or `rule:<id>`.
    pub format: String,
    #[serde(default = "shared")]
    pub scope: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Where new manifests are written.
    pub path: String,
    /// Other places that are only read: the folder from before the
    /// migration, a line merged into this one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also: Vec<String>,
    /// Which files its saves are: a fingerprint of where the game they were
    /// first uploaded from looks for them ([`super::upgrade::line_def`]).
    /// Two lines of one format with the same value hold the same files, so
    /// one history can serve both. Without a value nothing is known, and
    /// nothing is assumed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub def: Option<String>,
    /// What kind of install began the line ([`super::upgrade::line_kind`]):
    /// a store's version of a PC game (`steam`, `epic`, `gog`, `xbox`, `pc`
    /// for any other), the Switch itself (`switch`), one emulator
    /// (`emu:<rule>`), one recompilation (`recomp:<rule>`). Installs of the
    /// same kind that keep the same files (`def`) are the same version and
    /// share the line by themselves; other versions only when the user says
    /// so (docs/archive/plan-positioning.md, section 3). Lines made before 1.0
    /// don't say: `def` alone decides for them, as it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// Versions of the game that keep these saves in other folders, and
    /// which folder of theirs is which folder here: what a user confirmed
    /// once on one device, so that the next device with such a version
    /// joins without asking (docs/archive/plan-v2.md, section 6).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub binds: Vec<LineBind>,
    /// Online auto-sync ([`crate::sync::auto`]): the devices on the line take
    /// each other's newer versions by themselves. Whoever chose last, from
    /// any device on it. Versions before 1.0 keep it as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto: Option<LineAuto>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// A choice of online auto-sync for a save line ([`Line::auto`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineAuto {
    pub on: bool,
    /// The device that chose it, by name.
    pub by: String,
    pub at: DateTime<Utc>,
}

/// How the versions of a game that look for their saves in one way take
/// part in a save line whose files are kept in another.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineBind {
    /// Which files those versions keep ([`Line::def`] of a line of theirs).
    pub def: String,
    /// The kind of install a user confirmed them for ([`Line::kind`]):
    /// another kind keeping the same files is another version, not covered.
    /// Bindings confirmed before 1.0 don't say, and are for any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    pub map: Vec<crate::bind::Bind>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// What a user set for one version of a game in the game page's 「同步」 row:
/// the save line it syncs on, on every device that has that version
/// ([`crate::versions`]). Without one the defaults hold.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncChoice {
    /// The version: which files it keeps ([`Line::def`]) and what kind of
    /// install it is ([`Line::kind`]).
    pub def: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// On: the folder ([`Line::path`]) of the line it shares with another
    /// version. None is off: it syncs on the line of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    /// Where the device that set it was on the line the version leaves. How
    /// to go on from there was settled on that device, for every device that
    /// was on that line no further than that. None when that device wasn't
    /// on that line, or is still to be asked how to go on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<LineAt>,
    /// The device that set it, by name.
    pub by: String,
    pub at: DateTime<Utc>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// Saves were converted by hand between two platforms, either way round
/// ([`GameRecord::converted`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ByHand {
    /// The save scopes of the two ([`crate::savelib::save_scope`]).
    pub from: String,
    pub to: String,
    /// The device it was done on the first time, by name.
    pub by: String,
    pub at: DateTime<Utc>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl ByHand {
    pub fn is_between(&self, a: &str, b: &str) -> bool {
        (self.from == a && self.to == b) || (self.from == b && self.to == a)
    }
}

/// A version of a save line, as a device that was at it names it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineAt {
    /// The line's folder ([`Line::path`]).
    pub path: String,
    pub id: String,
    /// What that version contains; empty when the device doesn't know.
    #[serde(default, skip_serializing_if = "Vv::is_empty")]
    pub vv: Vv,
}

fn shared() -> String {
    SCOPE_SHARED.to_string()
}

impl Line {
    pub fn is_independent(&self) -> bool {
        self.scope == SCOPE_INDEPENDENT
    }
}

// ------------------------------------------------------------------- manifest

/// [`Manifest::parent`]. 1.1.1 names what the device's state says there, also where
/// that says that nobody has chosen ([`NOT_CHOSEN`]): that is none, and not one that
/// was cleaned up.
fn one_there_was<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(Option::<String>::deserialize(d)?.filter(|id| id != NOT_CHOSEN))
}

/// A snapshot: the list of its files and where their content is. Written
/// once, never changed. A snapshot of the 0.6 layout parses as one too (all
/// its files are in its own pack; `roots`, `comment` and `locked` end up in
/// `extra`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    #[serde(default = "one")]
    pub v: u32,
    pub id: String,
    pub game: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub line: String,
    #[serde(default, skip_serializing_if = "Vv::is_empty")]
    pub vv: Vv,
    /// The version these saves went on from, where that is known. What is
    /// newest comes from `vv`.
    #[serde(default, deserialize_with = "one_there_was", skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    pub device_id: String,
    pub device_name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub platform: String,
    pub created_at: DateTime<Utc>,
    pub trigger: String,
    /// Kept beside the history and never the newest version (saves from
    /// before a restore, the side that lost a conflict).
    #[serde(default, skip_serializing_if = "is_false")]
    pub side: bool,
    pub content_hash: String,
    pub total_size: u64,
    pub files: Vec<FileRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub info: Option<Info>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
    /// Features a build must know to restore this snapshot.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requires: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub app_version: String,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileRef {
    /// Canonical path, e.g. `saves/Farm_1/SaveGameInfo`.
    pub path: String,
    pub size: u64,
    pub hash: String,
    #[serde(default)]
    pub mtime: i64,
    /// The pack holding this file's content; `None` = the snapshot's own
    /// pack (`packs/<snapshot id>.zip`).
    #[serde(rename = "in", default, skip_serializing_if = "Option::is_none")]
    pub pack: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// What there is to say about a snapshot's saves.
///
/// What every device has to find in a line's index goes in here: 1.1.1 and
/// older write a snapshot into it from the manifest where they are the first
/// to see it, and leave out every field they don't know, but for those in
/// here.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    /// What the saves say about themselves, where a rule knows how to read
    /// it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// The versions that are in this one, as far as is known: itself, those
    /// its saves went on from, and those the user passed over for them after
    /// seeing both. `vv` says which ones it takes the place of, and that can
    /// be more ([`super::lineage`]). A version without it was made by 1.1.1 or
    /// older, or is kept beside the history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub knows: Option<Known>,
    /// Which versions there were already when these saves came to be, where this
    /// one takes the place of more than those: its user gave the others up for
    /// it, in a question or by going back to an older one. Any of them may be
    /// what another device played on from these very saves, before they had a
    /// name ([`super::lineage`]). Saves that are older ones again were there when
    /// those were. Empty where nobody can tell: no program saw them played, and the
    /// line has no others like them. They may be older than any of it, from
    /// elsewhere. Without it all it takes the place of was there.
    #[serde(default, deserialize_with = "if_known", skip_serializing_if = "Option::is_none")]
    pub before: Option<Vv>,
    /// A program saw these saves being played on from the version this one names,
    /// and they were new then. So nobody went back to them by hand, whatever they
    /// were seen to go over ([`super::lineage`]). Nothing is said where nobody saw
    /// it, where they are older ones again, or where Steam Cloud may have put them
    /// there meanwhile.
    #[serde(default, deserialize_with = "if_true", skip_serializing_if = "std::ops::Not::not")]
    pub played: bool,
    /// [`SAW`] is here.
    #[serde(flatten)]
    pub extra: Extra,
}

impl Info {
    /// `info` with this said of what is in the saves.
    pub(crate) fn that_knows(info: Option<Info>, knows: Option<Known>) -> Option<Info> {
        Some(Info { knows, ..info.unwrap_or_default() }).filter(|info| *info != Info::default())
    }
}

/// Nothing where something else is written: that is no reason not to read the
/// version.
fn if_known<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned>(d: D) -> Result<Option<T>, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(d)?).ok())
}

/// The same, for what is either said or not.
fn if_true<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(serde_json::Value::deserialize(d)? == true)
}

/// In [`Info`]: the content that the saves of a version were seen to go on
/// from, by a program that watched the session.
///
/// Of a version that waits on its device that is how sure it is that they went
/// on from the one it names ([`Manifest::parent`]). In the cloud only one that
/// names none has it. No version its device knew had that content: the line
/// couldn't be read, or Steam Cloud was faster than the other device's upload.
const SAW: &str = "saw";

/// Where a snapshot made by restoring, copying or converting came from.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Origin {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub game: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub line: String,
    pub snapshot: String,
    /// `restore`, `copy`, `convert:<converter>`, or `share` (taken in from
    /// a file someone shared: no game, line or snapshot to name).
    pub how: String,
    #[serde(flatten)]
    pub extra: Extra,
}

/// Fields of a 0.6 snapshot that v2 has no field for (they are in `extra`).
const LOCKED: &str = "locked";
const COMMENT: &str = "comment";

/// How long the game had been played when a snapshot was made, in seconds:
/// the game's total ([`crate::playtime::summary`]) over every device and
/// version, with what the platforms count themselves, as far as the device
/// that made it knew (its own time to the minute, the others' as last
/// fetched). A copy of an older version says what that version said. It
/// rides along as an extension field (section 3.9): only shown, never
/// decided by, never added to any total, and a build that doesn't know it
/// keeps it as it is. Absent where it isn't known.
pub const PLAYTIME: &str = "playtime";

fn playtime_of(extra: &Extra) -> Option<u64> {
    extra.get(PLAYTIME).and_then(|v| v.as_u64())
}

fn side_trigger(trigger: &str) -> bool {
    matches!(trigger, "pre-restore" | "conflict-keep")
}

impl Manifest {
    /// Never the newest version. 0.6 snapshots have no `side` field; there
    /// the trigger says it.
    pub fn is_side(&self) -> bool {
        self.side || side_trigger(&self.trigger)
    }

    /// The packs this snapshot needs.
    pub fn packs(&self) -> BTreeSet<String> {
        self.files.iter().map(|f| f.pack.clone().unwrap_or_else(|| self.id.clone())).collect()
    }

    /// The features this build lacks to restore it; empty = restorable.
    pub fn unsupported(&self) -> Vec<String> {
        unknown(&self.requires)
    }

    /// [`PLAYTIME`], where it is known.
    pub fn playtime(&self) -> Option<u64> {
        playtime_of(&self.extra)
    }

    /// [`Info::knows`].
    pub fn knows(&self) -> Option<&Known> {
        self.info.as_ref()?.knows.as_ref()
    }

    pub fn set_knows(&mut self, knows: Option<Known>) {
        self.info = Info::that_knows(self.info.take(), knows);
    }

    /// [`Info::before`] and [`Info::played`]: how its saves came to be.
    pub fn set_before(&mut self, before: Option<Vv>, played: bool) {
        let info = Info { before, played, ..self.info.take().unwrap_or_default() };
        self.info = Some(info).filter(|info| *info != Info::default());
    }

    /// [`SAW`].
    pub fn saw(&self) -> Option<&str> {
        self.info.as_ref()?.extra.get(SAW)?.as_str()
    }

    pub fn set_saw(&mut self, content_hash: Option<&str>) {
        let mut info = self.info.take().unwrap_or_default();
        match content_hash {
            Some(hash) => info.extra.insert(SAW.to_string(), hash.into()),
            None => info.extra.remove(SAW),
        };
        self.info = Some(info).filter(|info| *info != Info::default());
    }

    /// The manifest without its file list, as kept in a line's index.
    pub fn summary(&self) -> IndexEntry {
        // What a 0.6 snapshot says in its own file and has to follow it
        // into the index. The lock: a locked snapshot has no pin until the
        // migration writes one, and retention must not take it for an
        // automatic snapshot. The note: v2 has names for kept saves only, and
        // a note on any other old version would no longer be shown.
        let mut extra = Extra::new();
        if self.extra.get(LOCKED).and_then(|v| v.as_bool()) == Some(true) {
            extra.insert(LOCKED.to_string(), true.into());
        }
        if let Some(note) = self.extra.get(COMMENT).and_then(|v| v.as_str()).filter(|n| !n.trim().is_empty()) {
            extra.insert(COMMENT.to_string(), note.into());
        }
        // Shown with the line's versions, which are read from the index.
        if let Some(secs) = self.playtime() {
            extra.insert(PLAYTIME.to_string(), secs.into());
        }
        IndexEntry {
            id: self.id.clone(),
            vv: self.vv.clone(),
            parent: self.parent.clone(),
            device_id: self.device_id.clone(),
            device_name: self.device_name.clone(),
            platform: self.platform.clone(),
            created_at: self.created_at,
            trigger: self.trigger.clone(),
            side: self.side,
            content_hash: self.content_hash.clone(),
            total_size: self.total_size,
            file_count: self.files.len(),
            packs: self.packs().into_iter().collect(),
            game_version: self.game_version.clone(),
            installed_version: self.installed_version.clone(),
            info: self.info.clone(),
            origin: self.origin.clone(),
            requires: self.requires.clone(),
            pin: None,
            incomplete: None,
            extra,
        }
    }
}

// ------------------------------------------------------------------------ pin

/// `<snapshot id>.pin.json`: a snapshot the user keeps. While the file
/// exists the snapshot is never cleaned up; `name` may be empty.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pin {
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub device_id: String,
    #[serde(flatten)]
    pub extra: Extra,
}

/// A pin as remembered by an index or a local cache: valid while the pin
/// file's tag in the folder listing is still `tag`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PinRef {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub tag: String,
}

// ----------------------------------------------------------------------- mark

/// `<snapshot id>.incomplete.json`: a snapshot a pack of which is not in the
/// cloud (docs/archive/plan-v2.md, section 3.4). One fact, one file: while it is
/// there no device takes the snapshot, and the device that puts the pack
/// back removes it. It shows in the line's listing, so every device learns
/// of it from the request a sync makes anyway; what it says is kept in the
/// index ([`MarkRef`]) the way a pin's name is.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mark {
    /// The packs that were not in the cloud.
    #[serde(default)]
    pub missing: Vec<String>,
    /// When a device first found them missing: the snapshot is let go some
    /// days later if nobody can put them back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<DateTime<Utc>>,
    /// The device that found it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub device_id: String,
    #[serde(flatten)]
    pub extra: Extra,
}

/// A mark as an index or a local cache remembers it: valid while the mark
/// file's tag in the folder listing is still `tag`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkRef {
    #[serde(default)]
    pub missing: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<DateTime<Utc>>,
    #[serde(default)]
    pub tag: String,
}

// ---------------------------------------------------------------------- index

/// `index.json` of a save line: a summary of every snapshot, so reading a
/// line takes two requests however long it is. Only a cache: the folder
/// listing says what exists, the manifests say what it is.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineIndex {
    #[serde(default = "one")]
    pub v: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub updated_by: String,
    #[serde(default)]
    pub snapshots: Vec<IndexEntry>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexEntry {
    pub id: String,
    #[serde(default, skip_serializing_if = "Vv::is_empty")]
    pub vv: Vv,
    #[serde(default, deserialize_with = "one_there_was", skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    pub device_id: String,
    pub device_name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub platform: String,
    pub created_at: DateTime<Utc>,
    pub trigger: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub side: bool,
    pub content_hash: String,
    pub total_size: u64,
    #[serde(default)]
    pub file_count: usize,
    /// The packs the snapshot needs (deleting a pack needs to know who still
    /// uses it without reading every manifest).
    #[serde(default)]
    pub packs: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub info: Option<Info>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requires: Vec<String>,
    /// Set when the user keeps this snapshot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<PinRef>,
    /// Set while the snapshot is marked as missing a pack ([`Mark`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub incomplete: Option<MarkRef>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl IndexEntry {
    pub fn is_side(&self) -> bool {
        self.side || side_trigger(&self.trigger)
    }

    /// Its own place in the counts: which device made it, and as that
    /// device's how many-th. A snapshot of 0.6 has the place its folder
    /// gives it ([`super::line::legacy_vv`]).
    pub fn own(&self) -> (&str, u64) {
        match self.vv.iter().next() {
            Some((folder, n)) if self.is_legacy() => (folder, n),
            _ => (&self.device_id, self.vv.get(&self.device_id)),
        }
    }

    /// A snapshot of the 0.6 layout: ordered by time alone.
    pub fn is_legacy(&self) -> bool {
        !self.vv.is_empty() && self.vv.iter().all(|(d, _)| crate::vv::is_legacy(d))
    }

    pub fn unsupported(&self) -> Vec<String> {
        unknown(&self.requires)
    }

    /// [`Info::knows`].
    pub fn knows(&self) -> Option<&Known> {
        self.info.as_ref()?.knows.as_ref()
    }

    /// [`Info::played`].
    pub fn was_played(&self) -> bool {
        self.info.as_ref().is_some_and(|info| info.played)
    }

    /// Marked as missing a pack: no device takes it until the pack is back.
    pub fn is_incomplete(&self) -> bool {
        self.incomplete.is_some()
    }

    /// Locked on a device running 0.6. Once the migration has run, the pin
    /// it wrote says "kept", not this.
    pub fn was_locked(&self) -> bool {
        self.extra.get(LOCKED).and_then(|v| v.as_bool()) == Some(true)
    }

    /// The note 0.6 kept in the snapshot's own file.
    pub fn old_note(&self) -> Option<&str> {
        self.extra.get(COMMENT).and_then(|v| v.as_str())
    }

    /// [`PLAYTIME`], where it is known.
    pub fn playtime(&self) -> Option<u64> {
        playtime_of(&self.extra)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A snapshot's `.json` as 0.6 writes it.
    fn v1_meta() -> serde_json::Value {
        json!({
            "id": "01JD8X3K2M0000000000000001",
            "game": "stardew",
            "parent": null,
            "deviceId": "d-01ja",
            "deviceName": "Desktop",
            "createdAt": "2026-11-20T10:00:00Z",
            "trigger": "auto-exit",
            "roots": { "appdata": "C:\\Users\\me\\AppData\\Roaming" },
            "contentHash": "abc",
            "files": [
                { "path": "appdata/StardewValley/Saves/Farm_1/Farm_1", "size": 5, "hash": "h1", "mtime": 1732100000 },
                { "path": "appdata/StardewValley/Saves/Farm_1/SaveGameInfo", "size": 1, "hash": "h2", "mtime": 1732100000 }
            ],
            "totalSize": 6,
            "appVersion": "0.6.2",
            "comment": "before the festival",
            "locked": true
        })
    }

    #[test]
    fn a_v1_snapshot_is_a_manifest_with_one_pack() {
        let m: Manifest = serde_json::from_value(v1_meta()).unwrap();
        assert_eq!(m.v, 1);
        assert!(m.vv.is_empty());
        assert_eq!(m.packs().into_iter().collect::<Vec<_>>(), vec![m.id.clone()]);
        assert!(!m.is_side());
        // What v2 no longer has a field for is still there.
        assert_eq!(m.extra["comment"], "before the festival");
        assert_eq!(m.extra["locked"], true);
        assert!(m.extra.contains_key("roots"));

        let s = m.summary();
        assert!(s.was_locked());
        assert_eq!(s.old_note(), Some("before the festival"));

        let mut side = v1_meta();
        side["trigger"] = json!("pre-restore");
        assert!(serde_json::from_value::<Manifest>(side).unwrap().is_side());
    }

    #[test]
    fn files_can_live_in_other_packs() {
        let m: Manifest = serde_json::from_value(json!({
            "v": 2, "id": "01JF0000000000000000000002", "game": "g", "line": "main",
            "vv": { "d-a": 12, "d-b": 4 },
            "deviceId": "d-a", "deviceName": "Desktop", "platform": "steam",
            "createdAt": "2026-11-26T10:00:00Z", "trigger": "auto-exit",
            "contentHash": "c", "totalSize": 3,
            "files": [
                { "path": "saves/a", "size": 1, "hash": "1" },
                { "path": "saves/b", "size": 1, "hash": "2", "in": "01JE0000000000000000000001" },
                { "path": "saves/c", "size": 1, "hash": "3", "in": "01JF0000000000000000000002-2" }
            ]
        }))
        .unwrap();
        let packs: Vec<String> = m.packs().into_iter().collect();
        assert_eq!(packs, ["01JE0000000000000000000001", "01JF0000000000000000000002", "01JF0000000000000000000002-2"]);
        let s = m.summary();
        assert_eq!(s.packs, packs);
        assert_eq!(s.file_count, 3);
        assert_eq!(s.vv.get("d-a"), 12);
        // `in` is written back under its own name, and only where it was set.
        let out = serde_json::to_value(&m).unwrap();
        assert!(out["files"][0].get("in").is_none());
        assert_eq!(out["files"][1]["in"], "01JE0000000000000000000001");
    }

    #[test]
    fn unknown_fields_and_values_survive_a_rewrite() {
        // A manifest from a later version: a new trigger, a new feature, new
        // fields at every level.
        let future = json!({
            "v": 3, "id": "01JG0000000000000000000003", "game": "g", "line": "main",
            "vv": { "d-a": 1 },
            "deviceId": "d-a", "deviceName": "Deck", "platform": "holo:next",
            "createdAt": "2027-01-01T00:00:00Z", "trigger": "scheduled",
            "contentHash": "c", "totalSize": 9,
            "files": [ { "path": "saves/world", "size": 9, "hash": "h", "mtime": 0, "chunks": ["aa", "bb"] } ],
            "requires": ["chunks"],
            "encryption": { "scheme": "enc1" }
        });
        let m: Manifest = serde_json::from_value(future.clone()).unwrap();
        assert_eq!(m.unsupported(), vec!["chunks".to_string()]);
        assert!(!m.is_side());
        assert_eq!(serde_json::to_value(&m).unwrap(), future);

        let record = json!({
            "id": "stardew-valley-7k3f", "name": "Stardew Valley",
            "ids": ["steam:413150", "nx:0100E65002BB8000"],
            "rule": "stardew-valley",
            "folders": ["stardew-valley-7k3f"],
            "lines": [
                { "id": "main", "format": "rule:stardew-valley", "scope": "shared",
                  "path": "games/stardew-valley-7k3f/saves/main", "owner": "family" },
                { "id": "solo-9d2k", "format": "rule:stardew-valley", "scope": "independent",
                  "name": "Kid's PC", "path": "games/stardew-valley-7k3f/saves/solo-9d2k" }
            ],
            "tags": ["finished"],
            "rev": 12, "updatedAt": "2026-11-26T10:00:00Z", "updatedBy": "d-a",
            "collection": { "shelf": 2 }
        });
        let r: GameRecord = serde_json::from_value(record.clone()).unwrap();
        assert!(!r.lines[0].is_independent());
        assert!(r.lines[1].is_independent());
        assert_eq!(r.lines[0].extra["owner"], "family");
        assert_eq!(serde_json::to_value(&r).unwrap(), record);
    }

    /// What a newer build adds to the files a device reads and writes back
    /// is still there after this build wrote them: in a game record, its
    /// lines, their bindings, its sync choices and conversions, a manifest,
    /// its files, what it says about itself and where it came from, a pin, a
    /// mark, `format.json`, an index entry as it is read. Fields like these
    /// are extensions: a build that doesn't know them works as before. What
    /// it must know is said by `requires` (see the next test). Not kept yet:
    /// fields inside a line's `auto`, a sync choice's `from` and a binding's
    /// `map` (`tests/newer_cloud.rs` shows it). Not kept, as an index is a
    /// cache written again from what this device knows
    /// (`line::write_index`): the index's own fields, those added later to an
    /// entry this device has, and those in an entry's pin and mark
    /// references. A newer build can't keep anything only in an index.
    #[test]
    fn unknown_fields_survive_being_written_again() {
        fn round_trip<T: serde::de::DeserializeOwned + Serialize>(v: &serde_json::Value) -> serde_json::Value {
            serde_json::to_value(serde_json::from_value::<T>(v.clone()).unwrap()).unwrap()
        }
        let at = "2026-12-01T00:00:00Z";
        let record = json!({
            "id": "g", "name": "G", "ids": ["steam:1"], "folders": ["g"],
            "lines": [{
                "id": "main", "format": "pc", "scope": "shared", "path": "games/g/saves/main",
                "binds": [{ "def": "d", "kind": "pc", "map": [{ "canon": "a", "local": "b" }], "newer": "binding" }],
                "auto": { "on": true, "by": "Deck", "at": at },
                "newer": "line"
            }],
            "sync": [{ "def": "d", "kind": "pc", "line": "games/g/saves/main", "from": { "path": "games/g/saves/main", "id": "01J" }, "by": "Deck", "at": at, "newer": "choice" }],
            "converted": [{ "from": "pc", "to": "nx", "by": "Deck", "at": at, "newer": "conversion" }],
            "rev": 1,
            "newer": { "shelf": 2 }
        });
        assert_eq!(round_trip::<GameRecord>(&record), record);
        let manifest = json!({
            "v": 2, "id": "01J", "game": "g", "line": "main", "vv": { "d-a": 1 },
            "deviceId": "d-a", "deviceName": "Deck", "platform": "pc", "createdAt": at, "trigger": "auto-exit",
            "contentHash": "c", "totalSize": 1,
            "files": [{ "path": "saves/a", "size": 1, "hash": "h", "mtime": 0, "in": "01I", "newer": "file" }],
            "info": { "title": "Farm", "detail": "Year 2", "newer": "info" },
            "origin": { "game": "g", "line": "main", "snapshot": "01I", "how": "restore", "newer": "origin" },
            "appVersion": "9.0.0", "playtime": 3600, "newer": "manifest"
        });
        assert_eq!(round_trip::<Manifest>(&manifest), manifest);
        let m: Manifest = serde_json::from_value(manifest).unwrap();
        assert!(m.unsupported().is_empty(), "an extension is not a feature a build must know");
        let pin = json!({ "name": "kept", "note": "n", "createdAt": at, "deviceId": "d-a", "newer": "pin" });
        assert_eq!(round_trip::<Pin>(&pin), pin);
        let mark = json!({ "missing": ["01I"], "since": at, "deviceId": "d-a", "newer": "mark" });
        assert_eq!(round_trip::<Mark>(&mark), mark);
        let format = json!({ "layout": LAYOUT, "minApp": "1.0.0", "requires": [], "newer": "format" });
        assert_eq!(round_trip::<FormatFile>(&format), format);
        assert_eq!(access(Some(&serde_json::from_value(format).unwrap())), Access::ReadWrite);
        let entry = json!({
            "id": "01J", "deviceId": "d-a", "deviceName": "Deck", "createdAt": at, "trigger": "auto-exit",
            "contentHash": "c", "totalSize": 1, "fileCount": 1, "packs": ["01J"], "pin": { "name": "kept", "tag": "t" }, "newer": "entry"
        });
        assert_eq!(round_trip::<IndexEntry>(&entry), entry);
    }

    /// 1.1.1 is the first to see a snapshot, writes it into the line's index
    /// from the manifest, and the index of every other device follows it.
    #[test]
    fn what_a_snapshot_knows_comes_through_an_index_of_1_1_1() {
        let knows = serde_json::from_value(json!({ "d-a": [[1, 3]], "d-b": [[7, 7]] })).unwrap();
        let mut m = Manifest { id: "01J".into(), device_id: "d-a".into(), vv: Vv::next([], "d-a", 2), content_hash: "c".into(), ..Manifest::default() };
        m.set_knows(Some(knows));
        let before = Vv::next([], "d-b", 6);
        m.set_before(Some(before.clone()), true);
        m.set_saw(Some("s"));
        assert_eq!(m.summary().info, m.info);

        let mut entry = serde_json::to_value(&m).unwrap();
        let of_1_1_1 =
            "id vv parent deviceId deviceName platform createdAt trigger side contentHash totalSize gameVersion installedVersion info origin requires";
        entry.as_object_mut().unwrap().retain(|field, _| of_1_1_1.split(' ').any(|known| known == field));
        let entry: IndexEntry = serde_json::from_value(entry).unwrap();
        assert!(entry.knows().is_some() && entry.knows() == m.knows());
        assert_eq!(entry.info.as_ref().map(|info| (info.before.as_ref(), info.played)), Some((Some(&before), true)));
        assert_eq!(entry.info, m.info);
        // That nothing was there before isn't the same as not to say it.
        let first = Info { before: Some(Vv::new()), ..Info::default() };
        let written = serde_json::to_value(&first).unwrap();
        assert_eq!(written, json!({ "before": {} }));
        assert_eq!(serde_json::from_value::<Info>(written).unwrap(), first);
        // What another version wrote there keeps nobody from reading the rest.
        let mut odd = serde_json::to_value(&m).unwrap();
        odd["info"]["saw"] = json!(7);
        odd["info"]["before"] = json!("then");
        odd["info"]["played"] = json!("twice");
        let odd: Manifest = serde_json::from_value(odd).unwrap();
        assert_eq!((odd.saw(), odd.knows()), (None, m.knows()));
        assert_eq!(odd.info.map(|info| (info.before, info.played)), Some((None, false)));

        // One beside the history says nothing of it, and what the saves say
        // about themselves stays.
        assert_eq!(m.saw(), Some("s"));
        m.set_saw(None);
        let farm = Info { title: Some("Farm".into()), ..Info::default() };
        m.info.as_mut().unwrap().title = farm.title.clone();
        m.set_knows(None);
        m.set_before(None, false);
        assert_eq!(m.info, Some(farm));
        m.info = None;
        m.set_knows(None);
        assert_eq!(m.info, None);
    }

    #[test]
    fn access_follows_layout_and_features() {
        assert_eq!(access(None), Access::Legacy);
        let mut f = FormatFile { layout: LAYOUT, min_app: "1.0.0".into(), ..Default::default() };
        assert_eq!(access(Some(&f)), Access::ReadWrite);
        f.requires = vec!["enc1".into()];
        assert_eq!(access(Some(&f)), Access::ReadOnly { layout: LAYOUT, unknown: vec!["enc1".into()], min_app: "1.0.0".into() });
        let newer = FormatFile { layout: LAYOUT + 1, min_app: "2.0.0".into(), ..Default::default() };
        assert!(matches!(access(Some(&newer)), Access::ReadOnly { layout, .. } if layout == LAYOUT + 1));
    }

    #[test]
    fn paths_and_ids() {
        assert_eq!(game_record_path("stardew-7k3f"), "library/stardew-7k3f.json");
        assert_eq!(pack_path("stardew-7k3f", "01JF"), "games/stardew-7k3f/packs/01JF.zip");
        let dir = line_dir("stardew-7k3f", "main");
        assert_eq!(dir, "games/stardew-7k3f/saves/main");
        assert_eq!(manifest_path(&dir, "01JF"), "games/stardew-7k3f/saves/main/01JF.json");
        assert_eq!(pin_path(&dir, "01JF"), "games/stardew-7k3f/saves/main/01JF.pin.json");
        assert_eq!(index_path(&dir), "games/stardew-7k3f/saves/main/index.json");
        let old = legacy_dir("stardew");
        assert_eq!(old, "games/stardew/snapshots");
        assert_eq!(legacy_key(&old), Some("stardew"));
        assert_eq!(legacy_key(&dir), None);
        assert_eq!(legacy_key("games/stardew/saves/snapshots"), None);
        assert_eq!(trash_path(&old, "01JF"), "games/stardew/trash/01JF.json");
        assert_eq!(trash_path(&dir, "01JF"), "games/stardew-7k3f/saves/main/trash/01JF.json");
        assert!(is_snapshot_id("01JD8X3K2M0000000000000001"));
        assert!(!is_snapshot_id("index"));
        assert!(!is_snapshot_id("01JD8X3K2M0000000000000001.pin"));
    }
}
