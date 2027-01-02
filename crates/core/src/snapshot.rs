//! Scanning local saves, hashing them and packing / applying zip snapshots.
//!
//! A snapshot zip contains `files/<root>/<relative path>` entries plus
//! `snapshot.json` (the [`SnapshotMeta`]).

use crate::bind::{self, Codec};
use crate::config::GameEntry;
use crate::moment::{self, What};
use crate::{ludusavi, paths, spec, wgs, xboxsaves};
use anyhow::{anyhow, bail, Context, Result};
use chrono::{DateTime, Utc};
use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, TS)]
#[serde(rename_all = "kebab-case")]
pub enum Trigger {
    /// Uploaded after the game exited (Steam wrapper).
    AutoExit,
    /// Uploaded before launch because local saves changed outside Ludonimbus.
    PreLaunch,
    /// Uploaded after the background watcher saw the game exit.
    Passive,
    /// Uploaded while the game was being played ([`crate::sync::checkpoint`]).
    Playing,
    /// Uploaded by "sync now" in the app / CLI.
    SyncNow,
    /// Created by the user.
    Manual,
    /// Created after restoring an older version, making it the newest.
    Restore,
    /// Local saves that were about to be overwritten by a restore / pull.
    PreRestore,
    /// The side that lost a conflict.
    ConflictKeep,
    /// A save someone shared, taken in beside the history ([`crate::share`]).
    Shared,
    /// A kind of snapshot a newer Ludonimbus makes.
    #[serde(other)]
    Unknown,
}

impl Trigger {
    /// The name in the cloud.
    pub fn as_str(self) -> &'static str {
        match self {
            Trigger::AutoExit => "auto-exit",
            Trigger::PreLaunch => "pre-launch",
            Trigger::Passive => "passive",
            Trigger::Playing => "playing",
            Trigger::SyncNow => "sync-now",
            Trigger::Manual => "manual",
            Trigger::Restore => "restore",
            Trigger::PreRestore => "pre-restore",
            Trigger::ConflictKeep => "conflict-keep",
            Trigger::Shared => "shared",
            Trigger::Unknown => "unknown",
        }
    }

    pub fn parse(s: &str) -> Trigger {
        match s {
            "auto-exit" => Trigger::AutoExit,
            "pre-launch" => Trigger::PreLaunch,
            "passive" => Trigger::Passive,
            "playing" => Trigger::Playing,
            "sync-now" => Trigger::SyncNow,
            "manual" => Trigger::Manual,
            "restore" => Trigger::Restore,
            "pre-restore" => Trigger::PreRestore,
            "conflict-keep" => Trigger::ConflictKeep,
            "shared" => Trigger::Shared,
            _ => Trigger::Unknown,
        }
    }

    /// Mainline snapshots form the history; side snapshots never become head.
    pub fn is_mainline(self) -> bool {
        !matches!(self, Trigger::PreRestore | Trigger::ConflictKeep | Trigger::Shared)
    }
    /// Kept forever by retention.
    pub fn is_pinned(self) -> bool {
        matches!(self, Trigger::Manual)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    pub path: String,
    pub size: u64,
    pub hash: String,
    pub mtime: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotMeta {
    pub id: String,
    pub game: String,
    pub parent: Option<String>,
    pub device_id: String,
    pub device_name: String,
    pub created_at: DateTime<Utc>,
    pub trigger: Trigger,
    /// Absolute root folders on the device that made the snapshot.
    #[serde(default)]
    pub roots: BTreeMap<String, String>,
    pub content_hash: String,
    pub files: Vec<FileEntry>,
    pub total_size: u64,
    pub app_version: String,
    #[serde(default)]
    pub comment: String,
    #[serde(default)]
    pub locked: bool,
    /// The game version that wrote these saves, read from the saves where a
    /// rule says how (`rules/games/`), e.g. `1.6.15`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_version: Option<String>,
    /// The version of the game installed on the device that made the
    /// snapshot: an emulated game's update, a recompilation's release, an
    /// Xbox app package's version, a program's own version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed_version: Option<String>,
    /// What the device that made the snapshot looked for. `None` from a
    /// Ludonimbus before 1.2, or files handed over from elsewhere.
    #[serde(default, deserialize_with = "readable", skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub scanned: Option<Scanned>,
}

/// What the device that made a snapshot looked for ([`scanned`]), as
/// wildcards of the snapshot's own paths (`root/…`, the way save locations
/// are written): a folder is all that is in it. A file it would not have
/// found is one that device doesn't sync, not one that was deleted there,
/// and a restore leaves it ([`write_files`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
pub struct Scanned {
    /// The save locations it looked in.
    pub saves: Vec<String>,
    /// What it leaves out of them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<_>", optional)]
    pub exclude: Vec<String>,
}

/// A [`SnapshotMeta::scanned`] written in a way this build doesn't know is
/// as good as none: no reason not to read the snapshot.
fn readable<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Scanned>, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(d)?).ok())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotSummary {
    pub id: String,
    pub parent: Option<String>,
    pub device_id: String,
    pub device_name: String,
    pub created_at: DateTime<Utc>,
    pub trigger: Trigger,
    pub content_hash: String,
    pub total_size: u64,
    pub file_count: usize,
    #[serde(default)]
    pub comment: String,
    #[serde(default)]
    pub locked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed_version: Option<String>,
    /// What the saves were made on, as the version says it (`pc`,
    /// `pc:xbox`, `emu:<rule>`, `recomp:<rule>`, `console:switch`). Empty
    /// where it isn't known (versions of 0.6).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub platform: String,
    /// A newest version of its save line (several when the line has forked).
    /// Not set in lists read the way 0.6 reads them: there the newest
    /// mainline snapshot is the head ([`crate::sync::mainline_head`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub head: bool,
    /// Kept beside the history, never the newest version.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub side: bool,
    /// Marked as missing a content pack in the cloud: never taken, and not
    /// offered as the current one, until the pack is back.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub incomplete: bool,
    /// How long the game had been played when it was made, in seconds
    /// ([`crate::cloud::v2::PLAYTIME`]); where that is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playtime: Option<u64>,
    /// Where a copy came from ([`crate::cloud::v2::Origin::how`]: `restore`,
    /// `copy`, `convert:…`, `share`); empty for saves made where they were
    /// played.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub copied: String,
}

/// The absolute folders of the device that made a snapshot. Layout 2 has no
/// field for them; until bindings replace them (docs/archive/plan-v2.md, 4.2) they
/// ride along as an extra field, because applying a save of another version
/// of the game still reads them.
pub const ROOTS: &str = "roots";

/// What a snapshot was made from ([`Scanned`]): an extra field of layout 2,
/// which older versions keep and don't read.
pub const SCANNED: &str = "scanned";

impl SnapshotSummary {
    /// A snapshot of a save line as the app lists it. A kept save shows as
    /// locked, its name as the comment; a snapshot of 0.6 that is not kept
    /// still shows the note it had.
    pub fn of(entry: &crate::cloud::v2::IndexEntry, head: bool) -> Self {
        let comment = match &entry.pin {
            Some(pin) if !pin.name.is_empty() => pin.name.clone(),
            _ => entry.old_note().unwrap_or_default().to_string(),
        };
        SnapshotSummary {
            id: entry.id.clone(),
            parent: entry.parent.clone(),
            device_id: entry.device_id.clone(),
            device_name: entry.device_name.clone(),
            created_at: entry.created_at,
            trigger: Trigger::parse(&entry.trigger),
            content_hash: entry.content_hash.clone(),
            total_size: entry.total_size,
            file_count: entry.file_count,
            comment,
            locked: entry.pin.is_some(),
            game_version: entry.game_version.clone(),
            installed_version: entry.installed_version.clone(),
            platform: entry.platform.clone(),
            head,
            side: entry.is_side(),
            incomplete: entry.is_incomplete(),
            playtime: entry.playtime(),
            copied: entry.origin.as_ref().map(|o| o.how.clone()).unwrap_or_default(),
        }
    }
}

impl SnapshotMeta {
    /// A manifest in the shape the rest of the app reads snapshots in.
    /// `game` is the key the caller knows the game by; `listed` is the
    /// snapshot's entry in its line when the caller has it (for the name it
    /// is kept under).
    pub fn of(manifest: &crate::cloud::v2::Manifest, game: &str, listed: Option<&crate::cloud::v2::IndexEntry>) -> Self {
        let summary = SnapshotSummary::of(listed.unwrap_or(&manifest.summary()), false);
        let roots = manifest.extra.get(ROOTS).and_then(|v| serde_json::from_value::<BTreeMap<String, String>>(v.clone()).ok()).unwrap_or_default();
        SnapshotMeta {
            id: manifest.id.clone(),
            game: game.to_string(),
            parent: manifest.parent.clone(),
            device_id: manifest.device_id.clone(),
            device_name: manifest.device_name.clone(),
            created_at: manifest.created_at,
            trigger: Trigger::parse(&manifest.trigger),
            roots,
            content_hash: manifest.content_hash.clone(),
            files: manifest.files.iter().map(|f| FileEntry { path: f.path.clone(), size: f.size, hash: f.hash.clone(), mtime: f.mtime }).collect(),
            total_size: manifest.total_size,
            app_version: manifest.app_version.clone(),
            comment: summary.comment,
            locked: summary.locked,
            game_version: manifest.game_version.clone(),
            installed_version: manifest.installed_version.clone(),
            scanned: manifest.extra.get(SCANNED).and_then(|v| serde_json::from_value(v.clone()).ok()),
        }
    }
}

impl From<&SnapshotMeta> for SnapshotSummary {
    fn from(m: &SnapshotMeta) -> Self {
        SnapshotSummary {
            id: m.id.clone(),
            parent: m.parent.clone(),
            device_id: m.device_id.clone(),
            device_name: m.device_name.clone(),
            created_at: m.created_at,
            trigger: m.trigger,
            content_hash: m.content_hash.clone(),
            total_size: m.total_size,
            file_count: m.files.len(),
            comment: m.comment.clone(),
            locked: m.locked,
            game_version: m.game_version.clone(),
            installed_version: m.installed_version.clone(),
            platform: String::new(),
            head: false,
            side: !m.trigger.is_mainline(),
            incomplete: false,
            playtime: None,
            copied: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct LocalFile {
    /// `root/relative/path`
    pub logical: String,
    #[serde(skip)]
    pub abs: PathBuf,
    pub size: u64,
    pub mtime: i64,
}

/// Current local saves of a game, hashed.
#[derive(Debug, Clone, Default)]
pub struct LocalState {
    pub files: Vec<LocalFile>,
    pub entries: Vec<FileEntry>,
    /// The content hash of the saves as a version of the line would hold
    /// them: the files here, and those [`LocalState::carried`].
    pub hash: String,
    pub total_size: u64,
    pub roots: BTreeMap<String, PathBuf>,
    /// Files of the line that this device doesn't hold and that go with the
    /// saves here unchanged, each naming the pack that holds it: another
    /// platform's (for a version that shares its line through a rule), and
    /// those of the version this device is at that are not among the game's
    /// saves here (`left_out`) or that a scan couldn't look for (`unseen`).
    /// Empty otherwise.
    pub carried: Vec<crate::cloud::v2::FileRef>,
    /// The same, for files that have to be packed anew: their content is on
    /// this device (they come from a version no new one may point into).
    pub carried_files: Vec<crate::cloud::packs::LocalFile>,
    /// The files among those two that go along because they are not among
    /// the game's saves on this device ([`crate::state::LeftOut`]), by
    /// their paths in the line.
    pub left_out: Vec<String>,
    /// The files among those two that go along because nothing says they
    /// were deleted: the folder they belong in isn't there, or can't be read
    /// ([`unseen`]). By their paths in the line. They are missing here.
    pub unseen: Vec<String>,
    /// Files and folders among the save locations that this device can't
    /// say anything about: the scan couldn't read them, or they aren't there
    /// and nothing says what was in them ([`not_there`]).
    pub unread: Vec<PathBuf>,
    /// The user said that these are all the saves there are
    /// ([`LocalState::all_there_is`]).
    pub complete: bool,
}

impl LocalState {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// When the newest save file here was written; `None` without saves
    /// (or when no file says).
    pub fn modified(&self) -> Option<DateTime<Utc>> {
        self.files.iter().map(|f| f.mtime).filter(|t| *t > 0).max().and_then(|t| DateTime::<Utc>::from_timestamp(t, 0))
    }

    /// These saves with files of the line going along that this device
    /// doesn't hold (`carried`, `files`): the hash is then that of the
    /// version they make.
    pub fn carrying(mut self, carried: Vec<crate::cloud::v2::FileRef>, files: Vec<crate::cloud::packs::LocalFile>) -> LocalState {
        let mut all = self.entries.clone();
        all.extend(carried.iter().map(|f| FileEntry { path: f.path.clone(), size: f.size, hash: f.hash.clone(), mtime: f.mtime }));
        all.extend(files.iter().map(|f| FileEntry { path: f.path.clone(), size: f.size, hash: f.hash.clone(), mtime: f.mtime }));
        self.hash = content_hash(&all);
        self.carried = carried;
        self.carried_files = files;
        self
    }

    /// These saves when the user says that they are all there are: the files
    /// missing here ([`LocalState::unseen`]) were deleted, and don't go along
    /// any more.
    pub fn all_there_is(mut self) -> LocalState {
        let missing: HashSet<String> = std::mem::take(&mut self.unseen).iter().map(|p| p.to_lowercase()).collect();
        let carried = self.carried.iter().filter(|f| !missing.contains(&f.path.to_lowercase())).cloned().collect();
        let files = self.carried_files.iter().filter(|f| !missing.contains(&f.path.to_lowercase())).cloned().collect();
        self.complete = true;
        self.carrying(carried, files)
    }

    /// The saves as they go into a snapshot of layout 2: those here, and
    /// what is carried over and has to be packed anew.
    pub fn pack_files(&self) -> Vec<crate::cloud::packs::LocalFile> {
        let mut out: Vec<crate::cloud::packs::LocalFile> = self
            .files
            .iter()
            .zip(&self.entries)
            .map(|(f, e)| crate::cloud::packs::LocalFile { path: e.path.clone(), size: e.size, hash: e.hash.clone(), mtime: e.mtime, source: f.abs.clone() })
            .collect();
        out.extend(self.carried_files.iter().cloned());
        out
    }

    /// The folders the saves are in on this device, by root name: only the
    /// roots a file uses.
    pub fn used_roots(&self) -> BTreeMap<String, String> {
        let used: HashSet<&str> = self.entries.iter().filter_map(|e| e.path.split('/').next()).collect();
        self.roots.iter().filter(|(k, _)| used.contains(k.as_str())).map(|(k, v)| (k.clone(), v.to_string_lossy().into_owned())).collect()
    }
}

pub const EMPTY_HASH: &str = "empty";

fn has_glob_meta(s: &str) -> bool {
    s.contains(['*', '?', '[', '{'])
}

fn build_globset(patterns: &[String]) -> Result<GlobSet> {
    let mut b = GlobSetBuilder::new();
    for p in patterns {
        let p = p.trim_end_matches('/');
        if p.is_empty() {
            b.add(GlobBuilder::new("**").literal_separator(true).build()?);
            continue;
        }
        for variant in [p.to_string(), format!("{p}/**")] {
            b.add(
                GlobBuilder::new(&variant)
                    .case_insensitive(true)
                    .literal_separator(true)
                    .build()
                    .with_context(|| crate::tr!("无效的通配符：{variant}", "Invalid wildcard: {variant}"))?,
            );
        }
    }
    Ok(b.build()?)
}

/// The folders at the start of `rest` (what follows a pattern's root) that
/// hold no wildcard: where a scan starts walking.
pub(crate) fn literal(rest: &str) -> impl Iterator<Item = &str> {
    rest.split('/').filter(|c| !c.is_empty()).take_while(|c| !has_glob_meta(c))
}

/// One save location of a game: a pattern of its spec split into its root
/// and what follows, with the wildcard that follows the root.
struct Location {
    root: String,
    rest: String,
    matcher: GlobSet,
}

/// The save locations of a game as a scan reads them, and what is left out
/// of them, by root. A scan ([`scan_own`]) and a restore ([`write_files`])
/// both go by it, so a restore only writes files a scan would find.
struct Locations {
    saves: Vec<Location>,
    exclude: BTreeMap<String, GlobSet>,
}

impl Locations {
    fn of(spec: &spec::SaveSpec) -> Result<Locations> {
        Locations::new(&spec.saves, &spec.exclude)
    }

    fn new(patterns: &[String], excluded: &[String]) -> Result<Locations> {
        let mut excl_by_root: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for e in excluded {
            let (root, rest) = spec::split_pattern(e)?;
            excl_by_root.entry(root).or_default().push(rest);
        }
        let mut exclude = BTreeMap::new();
        for (root, pats) in &excl_by_root {
            exclude.insert(root.clone(), build_globset(pats)?);
        }
        let mut saves = Vec::with_capacity(patterns.len());
        for pattern in patterns {
            let (root, rest) = spec::split_pattern(pattern)?;
            let matcher = build_globset(std::slice::from_ref(&rest))?;
            saves.push(Location { root, rest, matcher });
        }
        Ok(Locations { saves, exclude })
    }

    /// Whether the file `rel` (below the location's root) is a save there.
    fn holds(&self, at: &Location, rel: &str) -> bool {
        (at.rest.is_empty() || at.matcher.is_match(rel)) && !self.exclude.get(&at.root).is_some_and(|x| x.is_match(rel)) && !is_leftover(Path::new(rel))
    }

    /// Whether the file `logical` (`root/relative path`) is left out of the
    /// saves, wherever it was found (Ludusavi's files too).
    fn excluded(&self, logical: &str) -> bool {
        let Some((root, rel)) = logical.split_once('/') else { return false };
        self.exclude.iter().any(|(r, x)| r.eq_ignore_ascii_case(root) && x.is_match(rel))
    }

    /// The locations a scan finds the file `logical` (`root/relative path`,
    /// a safe one) in.
    fn holding(&self, logical: &str) -> Vec<&Location> {
        let Some((root, rel)) = logical.split_once('/') else { return Vec::new() };
        self.saves.iter().filter(|at| at.root.eq_ignore_ascii_case(root) && self.holds(at, rel)).collect()
    }

    /// Whether a scan would find the file `logical` among the saves, and if
    /// so how many folders of its path the scan follows links in: those of
    /// the longest wildcard-free start among the locations that hold it.
    fn find(&self, logical: &str) -> Option<usize> {
        self.holding(logical).iter().map(|at| literal(&at.rest).count()).max()
    }

    /// What it means that the scan `local` didn't find the file `own`
    /// (`root/relative path`, a safe one). `None`: it was deleted, for the
    /// folder it belongs in is there and it isn't in it; or it is no save of
    /// the game here any more (a location removed, an exclusion). Otherwise
    /// nothing says so ([`unseen`]), and whether that folder was removed: the
    /// one above it is still there, so no drive is out.
    fn not_looked_for(&self, own: &str, local: &LocalState, by_ludusavi: bool) -> Option<bool> {
        let (root, rel) = own.split_once('/')?;
        let held = self.holding(own);
        // Ludusavi may have found it outside the locations its database says.
        if held.is_empty() && (!by_ludusavi || self.excluded(own)) {
            return None;
        }
        let Some(base) = spec::resolve_root_name(root, &local.roots) else { return Some(false) };
        let names: Vec<&str> = rel.split('/').collect();
        let at = names.iter().fold(base.clone(), |p, n| p.join(n));
        if local.unread.iter().any(|u| within(u, &at)) {
            return Some(false);
        }
        if held.is_empty() {
            return (!at.parent().is_some_and(Path::is_dir)).then_some(false);
        }
        // It is there after all (a drive came back, a link leads to it), or a
        // write of ours was cut short before it was in its place.
        if std::fs::symlink_metadata(&at).is_ok() || beside(&at, WRITING).exists() || beside(&at, REPLACED).exists() {
            return Some(false);
        }
        let mut removed = false;
        for l in held {
            // Where the scan starts walking. A location that is one file: the
            // folder it is in.
            let start: Vec<&str> = literal(&l.rest).collect();
            let walk = start.len().min(names.len() - 1);
            let folder = start[..walk].iter().fold(base.clone(), |p, n| p.join(n));
            if folder.is_dir() && !through_link(&at, names.len() - walk) {
                return None;
            }
            removed |= std::fs::symlink_metadata(&folder).is_err() && folder.parent().is_some_and(Path::is_dir);
        }
        Some(removed)
    }
}

/// Whether a scan of the save `patterns` would find the file `logical`
/// (`root/relative path`).
pub fn covers(patterns: &[String], logical: &str) -> bool {
    Locations::new(patterns, &[]).is_ok_and(|l| l.find(logical).is_some())
}

/// Whether a file (`root/relative path`) is in the save location `pattern`.
pub(crate) fn holder(pattern: &str) -> Box<dyn Fn(&str) -> bool> {
    match Locations::new(&[pattern.to_string()], &[]) {
        Ok(l) => Box::new(move |logical| l.find(logical).is_some()),
        Err(_) => Box::new(|_| false),
    }
}

/// Whether `dest`, or one of the `below` folders above it, is a link (a
/// symbolic link or a junction). A scan doesn't follow links below where it
/// starts walking, so a file reached through one is no save it would find,
/// and the link may lead anywhere on the device.
fn through_link(dest: &Path, below: usize) -> bool {
    dest.ancestors().take(below).any(|p| std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink()))
}

/// The save locations a version of `game` may be written to on this device
/// (see [`write_files`]): the ones a scan reads ([`scan_own`]). For a game
/// that goes by Ludusavi's database ([`spec::SaveSpec::ludusavi_title`]),
/// those of its title there ([`crate::games::ludusavi_saves`]) and the
/// user's own beside them; a file a scan finds there now is one too, which
/// the caller checks. When Ludusavi's database isn't on this device, or has
/// nothing for the title here ([`locations_unknown`]), the user's own are
/// all there is: nothing says where the other files go, so they go nowhere.
fn restore_locations(game: &GameEntry, spec: &spec::SaveSpec) -> Result<Locations> {
    if spec.ludusavi_title.is_none() {
        return Locations::of(spec);
    }
    let mut patterns = crate::games::ludusavi_saves(game).unwrap_or_default();
    patterns.extend(spec.saves.iter().cloned());
    Locations::new(&patterns, &spec.exclude)
}

/// Why nothing says where the saves of a game that goes by Ludusavi's
/// database are on this device ([`crate::games::ludusavi_saves`]): the
/// database isn't here yet, or it has nothing for the title on this system.
/// `None` for any other game, and when they are known.
pub fn locations_unknown(game: &GameEntry) -> Option<String> {
    spec::effective(game).ludusavi_title.as_ref()?;
    crate::games::ludusavi_saves(game).err()
}

/// The files a scan found (`current`) by where they are, to compare places
/// the way this system compares file names.
fn places_of(current: &[LocalFile]) -> HashSet<String> {
    current.iter().map(|f| crate::util::norm_path(&f.abs.to_string_lossy())).collect()
}

/// Whether the file `logical` is at one of the places in `found` (from
/// [`places_of`]).
fn found_at(found: &HashSet<String>, roots: &BTreeMap<String, PathBuf>, logical: &str) -> bool {
    !found.is_empty() && resolve_logical(roots, logical).is_ok_and(|p| found.contains(&crate::util::norm_path(&p.to_string_lossy())))
}

/// The paths among `paths` (this version's own, `root/relative path`) a
/// scan of this device would never find: unsafe ones, ones under none of
/// the game's save locations, and ones left out of them. For a game that
/// goes by Ludusavi's database, the locations include those of its title
/// there, and a file a scan finds now is never outside.
pub fn outside_saves<'a>(game: &GameEntry, paths: impl IntoIterator<Item = &'a str>) -> Result<Vec<String>> {
    let spec = spec::effective(game);
    let wanted = restore_locations(game, &spec)?;
    let (found, roots) = match spec.ludusavi_title {
        Some(_) => scan_own(game).map(|(files, roots)| (places_of(&files), roots)).unwrap_or_default(),
        None => Default::default(),
    };
    Ok(paths.into_iter().filter(|p| validate_logical(p).is_err() || (wanted.find(p).is_none() && !found_at(&found, &roots, p))).map(str::to_string).collect())
}

/// The folder `folder` (`root/path`) as a path on the device whose roots
/// were `roots` (a version's [`SnapshotMeta::roots`]), to show the user:
/// `D:\Games\X` for `drive-d/Games/X`. `None` for a root the version
/// doesn't say.
pub fn path_there(roots: &BTreeMap<String, String>, folder: &str) -> Option<String> {
    let (root, rest) = folder.split_once('/').unwrap_or((folder, ""));
    let windows = |base: &str| base.contains('\\') || base.as_bytes().get(1) == Some(&b':');
    let (base, sep) = match roots.get(root) {
        Some(base) => (base.trim_end_matches(['\\', '/']).to_string(), if windows(base) { '\\' } else { '/' }),
        None => match root.strip_prefix("drive-") {
            Some(letter) if letter.len() == 1 => (format!("{}:", letter.to_uppercase()), '\\'),
            _ if root == "abs" => (String::new(), '/'),
            _ => return None,
        },
    };
    if rest.is_empty() {
        return Some(if base.is_empty() || base.ends_with(':') { format!("{base}{sep}") } else { base });
    }
    Some(format!("{base}{sep}{}", rest.replace('/', &sep.to_string())))
}

/// Where a save location starts walking: its root and the folders after it
/// that hold no wildcard, as `root/path`.
fn base_of(at: &Location) -> String {
    std::iter::once(at.root.as_str()).chain(literal(&at.rest)).collect::<Vec<_>>().join("/")
}

/// The line's files among `paths` (`root/path`, of a version of the game's
/// own line) that have no place on this device: no save location here
/// holds them where the folders here put them
/// ([`crate::placement::to_here`]). For a game that goes by Ludusavi's
/// database, a file a scan finds now has one. Unsafe paths are left out (a
/// restore refuses them anyway). Empty for a version that shares another
/// one's line: its bindings say ([`no_place_for`]).
pub fn away(game: &GameEntry, paths: &[String]) -> Result<Vec<String>> {
    if !game.bind.is_empty() {
        return Ok(Vec::new());
    }
    let spec = spec::effective(game);
    let wanted = restore_locations(game, &spec)?;
    let (found, roots) = match spec.ludusavi_title {
        Some(_) => scan_own(game).map(|(files, roots)| (places_of(&files), roots)).unwrap_or_default(),
        None => Default::default(),
    };
    Ok(paths
        .iter()
        .filter(|p| validate_logical(p).is_ok())
        .filter(|p| {
            let here = crate::placement::to_here(&game.folders_here, p);
            wanted.find(&here).is_none() && !found_at(&found, &roots, &here)
        })
        .cloned()
        .collect())
}

/// Where the save locations here start (`root/path`), Ludusavi's too for a
/// game that goes by its database: folders a scan here reads as they are.
pub fn bases_here(game: &GameEntry) -> Vec<String> {
    restore_locations(game, &spec::effective(game)).map(|w| w.saves.iter().map(base_of).collect()).unwrap_or_default()
}

/// Where the game's own save locations here start ([`GameEntry::saves`]:
/// what the user said, never a rule's or Ludusavi's), those whose root is
/// a folder on this device and that hold none of `paths` but `away` where
/// the folders here put them: where files that have no place yet may go
/// ([`crate::placement::work_out`]).
pub fn free_bases(game: &GameEntry, paths: &[String], away: &[String]) -> Vec<String> {
    let own: Vec<String> = game.saves.iter().filter(|s| !spec::is_ludusavi(s)).cloned().collect();
    let Ok(locations) = Locations::new(&own, &[]) else { return Vec::new() };
    let roots = spec::resolve_roots(game, &spec::effective(game)).unwrap_or_default();
    let away: HashSet<String> = away.iter().map(|p| p.to_lowercase()).collect();
    let placed: Vec<String> = paths.iter().filter(|p| !away.contains(&p.to_lowercase())).map(|p| crate::placement::to_here(&game.folders_here, p)).collect();
    let mut out: Vec<String> = Vec::new();
    for at in &locations.saves {
        let base = base_of(at);
        let usable = spec::resolve_root_name(&at.root, &roots).is_some_and(|p| p.is_dir());
        if !usable || placed.iter().any(|p| bind::is_within(&base, p)) || out.iter().any(|b| b.eq_ignore_ascii_case(&base)) {
            continue;
        }
        out.push(base);
    }
    out
}

/// The path of the line's file `path` among this version's own files;
/// `None` when it has no folder for it ([`GameEntry::bind`]).
fn own_path(game: &GameEntry, path: &str) -> Option<String> {
    match game.bind.is_empty() {
        true => Some(crate::placement::to_here(&game.folders_here, path)),
        false => bind::to_local(&game.bind, path),
    }
}

/// A file of the version this device is at that the scan here didn't find,
/// although nothing says it was deleted ([`unseen`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unseen {
    /// Its path in the line.
    pub path: String,
    /// The folder it belongs in was removed: the one above it is still
    /// there. Otherwise a drive may be out, or the folder can't be read.
    pub removed: bool,
}

/// The files among `paths` (the line's; of the version this device is at,
/// not among the saves `local` a scan found) that the scan couldn't look
/// for: the folder they belong in isn't there (a drive that is out, a
/// folder someone removed, a game that was moved) or can't be read. A file
/// that isn't in a folder that is there was deleted; a folder that isn't
/// there says nothing about the files in it. None for saves that are
/// converted into one by another name ([`crate::converted::is_one_save`]):
/// they are here altogether or not at all.
pub fn unseen(game: &GameEntry, local: &LocalState, paths: &[String]) -> Result<Vec<Unseen>> {
    if paths.is_empty() || crate::converted::is_one_save(game) {
        return Ok(Vec::new());
    }
    let spec = spec::effective(game);
    let wanted = restore_locations(game, &spec)?;
    Ok(paths
        .iter()
        .filter(|p| validate_logical(p).is_ok())
        .filter_map(|p| {
            let removed = wanted.not_looked_for(&own_path(game, p)?, local, spec.ludusavi_title.is_some())?;
            Some(Unseen { path: p.clone(), removed })
        })
        .collect())
}

/// The files missing here ([`LocalState::unseen`]) that can be written back
/// where they belong: nothing is in their place, and the folders that
/// aren't there can be made. Never into the Xbox app's containers.
pub fn can_come_back(game: &GameEntry, local: &LocalState) -> Vec<String> {
    let spec = spec::effective(game);
    let Ok(wanted) = restore_locations(game, &spec) else { return Vec::new() };
    if bind::has_wgs(&game.bind) {
        return Vec::new();
    }
    let free = |path: &String| -> Option<bool> {
        let own = own_path(game, path)?;
        let walk = wanted.find(&own)?;
        let dest = resolve_logical(&local.roots, &own).ok()?;
        Some(!through_link(&dest, own.split('/').count().saturating_sub(walk + 1)) && is_free(&dest))
    };
    local.unseen.iter().filter(|p| free(p) == Some(true)).cloned().collect()
}

/// Nothing is at `dest`, and what is there of the folders above it is a
/// folder. Not so when that can't be told (a folder that can't be read, a
/// link that leads nowhere).
fn is_free(dest: &Path) -> bool {
    for (above, p) in dest.ancestors().enumerate() {
        match std::fs::symlink_metadata(p) {
            Ok(_) => return above > 0 && p.is_dir(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return false,
        }
    }
    false
}

/// The folders on this device that the files missing here
/// ([`LocalState::unseen`]) belong in, to show the user: where the save
/// location that holds each starts, when that folder isn't there, else the
/// one the file itself belongs in. None for a root this device doesn't know.
pub fn missing_folders(game: &GameEntry, local: &LocalState) -> Vec<PathBuf> {
    let bases = bases_here(game);
    let mut out: Vec<PathBuf> = Vec::new();
    for own in local.unseen.iter().filter_map(|p| own_path(game, p)) {
        let Some((folder, _)) = own.rsplit_once('/') else { continue };
        let starts = bases.iter().filter(|b| bind::is_within(b, folder)).filter_map(|b| resolve_folder(&local.roots, b)).filter(|p| !p.is_dir());
        let Some(dir) = starts.min_by_key(|p| p.components().count()).or_else(|| resolve_folder(&local.roots, folder)) else { continue };
        if !out.contains(&dir) {
            out.push(dir);
        }
    }
    out
}

/// The save locations of `game` whose folder isn't there, or can't be read:
/// whether something was in them, only the version this device is at says.
pub fn not_there(game: &GameEntry, local: &LocalState) -> Vec<PathBuf> {
    let wanted = restore_locations(game, &spec::effective(game)).map(|w| w.saves).unwrap_or_default();
    let mut out: Vec<PathBuf> = wanted.iter().filter_map(|at| resolve_folder(&local.roots, &base_of(at))).filter(|p| !p.exists()).collect();
    out.extend(local.unread.iter().cloned());
    out
}

/// Whether the game has no saves here any more, as far as the scan `local` can tell: it
/// found none, and could look everywhere. Where nothing says where they are, or something
/// couldn't be read, they may be there all the same.
pub fn are_gone(game: &GameEntry, local: &LocalState) -> bool {
    let hidden = || local.roots.iter().any(|(root, at)| crate::switch::may_be_there(root, at));
    local.is_empty() && local.unread.is_empty() && locations_unknown(game).is_none() && !hidden()
}

/// Whether one of the files `others` is in the same save location as the file `path`. All
/// are paths in the line.
pub fn is_beside(game: &GameEntry, path: &str, others: &[&str]) -> bool {
    let Ok(wanted) = restore_locations(game, &spec::effective(game)) else { return false };
    let places = |path: &str| own_path(game, path).map(|own| wanted.holding(&own)).unwrap_or_default();
    let here = places(path);
    others.iter().any(|other| places(other).iter().any(|at| here.iter().any(|place| std::ptr::eq(*at, *place))))
}

/// What a scan of `game` here looks for, by the line's paths, for a version
/// made of what it found (`local`; [`SnapshotMeta::scanned`]): the game's
/// save locations, Ludusavi's too for a game that goes by its database, the
/// folder of a file found outside them, and what the game leaves out. For a
/// version that shares another one's line, what its bindings name: it reads
/// nothing else of the line.
/// No location whose folder couldn't be read, nor one whose folder isn't
/// there while files of the line belong in it ([`LocalState::unseen`]): this
/// device can't say what is in it.
pub fn scanned(game: &GameEntry, local: &LocalState) -> Scanned {
    let missing: Vec<String> = local.unseen.iter().filter_map(|p| own_path(game, p)).collect();
    let looked = |folder: &str| {
        local.complete
            || resolve_folder(&local.roots, folder)
                .is_some_and(|dir| !local.unread.iter().any(|u| within(u, &dir)) && (dir.exists() || !missing.iter().any(|p| bind::is_within(folder, p))))
    };
    let spec = spec::effective(game);
    let mut saves: Vec<String> = Vec::new();
    if game.bind.is_empty() {
        let mut patterns = spec.saves.clone();
        if spec.ludusavi_title.is_some() {
            patterns.extend(crate::games::ludusavi_saves(game).unwrap_or_default());
        }
        for at in Locations::new(&patterns, &[]).map(|l| l.saves).unwrap_or_default() {
            if looked(&base_of(&at)) {
                saves.extend(crate::placement::pattern_to_line(&game.folders_here, &format!("{}/{}", at.root, at.rest)));
            }
        }
    } else {
        // Container folders are named after the account: not by the binding.
        saves.extend(game.bind.iter().filter(|b| b.codec == Codec::Wgs || looked(&b.local)).map(|b| {
            let folder = globset::escape(&b.canon);
            b.files.as_ref().map_or_else(|| folder.clone(), |files| format!("{folder}/{files}"))
        }));
    }
    let named = build_globset(&saves).unwrap_or_default();
    saves.extend(local.entries.iter().filter(|e| !named.is_match(&e.path)).filter_map(|e| e.path.rsplit_once('/')).map(|(dir, _)| globset::escape(dir)));
    let exclude = spec.exclude.iter().filter_map(|e| spec::split_pattern(e).ok()).map(|(root, rest)| format!("{root}/{rest}"));
    let exclude = exclude.flat_map(|own| match game.bind.is_empty() {
        true => crate::placement::pattern_to_line(&game.folders_here, &own),
        false => bind::pattern_to_canon(&game.bind, &own),
    });
    Scanned { saves: tidy_patterns(saves), exclude: tidy_patterns(exclude.collect()) }
}

/// Wildcards (`root/…`) sorted by name, each once, and none that only names
/// files in a folder another one names.
fn tidy_patterns(patterns: Vec<String>) -> Vec<String> {
    let mut all: Vec<String> = patterns.iter().map(|p| p.trim_end_matches("/**").trim_end_matches('/').to_string()).collect();
    all.sort_by_key(|p| (p.split('/').count(), p.to_lowercase()));
    let mut kept: Vec<String> = Vec::new();
    for p in all {
        if !kept.iter().any(|k| bind::is_within(k, &p)) {
            kept.push(p);
        }
    }
    kept.sort_by_key(|p| p.to_lowercase());
    kept
}

fn mtime_of(meta: &std::fs::Metadata) -> i64 {
    meta.modified().ok().map(|t| DateTime::<Utc>::from(t).timestamp()).unwrap_or(0)
}

fn rel_slash(base: &Path, p: &Path) -> Option<String> {
    let rel = p.strip_prefix(base).ok()?;
    Some(rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/"))
}

/// Find the save files of a game on this device, under the paths of the
/// save line it syncs with. For a version that shares the line of one that
/// keeps the same saves elsewhere ([`GameEntry::bind`]), those are the
/// line's paths, and files outside every binding are not among them. A game
/// that reads its own line names the files in a folder that stands for one
/// of the line's ([`GameEntry::folders_here`]) by the line's path, and the
/// others by their own ([`crate::placement`]).
///
/// A version bound through the Xbox app's containers ([`Codec::Wgs`]) has
/// the containers' files among them, under the names the game's other
/// versions use, and never the container files themselves. Their content is
/// kept in [`paths::decoded_dir`] while the sync reads it. One that keeps
/// its saves in another format than the line ([`Codec::Convert`]) has them
/// converted ([`crate::converted`]).
pub fn scan(game: &GameEntry) -> Result<(Vec<LocalFile>, BTreeMap<String, PathBuf>)> {
    scan_noting(game, &mut Vec::new())
}

/// [`scan`], with what it couldn't read in `unread` ([`LocalState::unread`]).
fn scan_noting(game: &GameEntry, unread: &mut Vec<PathBuf>) -> Result<(Vec<LocalFile>, BTreeMap<String, PathBuf>)> {
    let (files, roots) = scan_own_noting(game, unread)?;
    if game.bind.is_empty() {
        if game.folders_here.is_empty() {
            return Ok((files, roots));
        }
        let mut out: BTreeMap<String, LocalFile> = BTreeMap::new();
        for mut f in files {
            let Some(line) = crate::placement::to_line(&game.folders_here, &f.logical) else { continue };
            f.logical = line;
            out.insert(f.logical.to_lowercase(), f);
        }
        return Ok((out.into_values().collect(), roots));
    }
    from_newer(game)?;
    if bind::converts(&game.bind) {
        return Ok((crate::converted::scan(game, files, unread)?, roots));
    }
    let found = match bind::has_wgs(&game.bind) {
        true => decode(files)?,
        false => Found { plain: files, containers: Vec::new(), decoded: Vec::new() },
    };
    let binds = bind::rebase(&game.bind, &found.folders());
    let mut out: BTreeMap<String, LocalFile> = BTreeMap::new();
    for mut f in found.plain {
        if let Some(canon) = bind::to_canon_as(&binds, &f.logical, &Codec::Files) {
            f.logical = canon;
            out.insert(f.logical.to_lowercase(), f);
        }
    }
    if !found.decoded.is_empty() {
        for d in found.decoded {
            let Some(canon) = bind::to_canon_as(&binds, &d.logical, &Codec::Wgs) else { continue };
            let abs = keep_decoded(&d.named.data)?;
            out.insert(canon.to_lowercase(), LocalFile { logical: canon, abs, size: d.named.data.len() as u64, mtime: d.mtime });
        }
        tidy_decoded();
    }
    Ok((out.into_values().collect(), roots))
}

/// A game whose bindings a newer Ludonimbus made (a codec this build
/// doesn't know) is neither read nor written here.
fn from_newer(game: &GameEntry) -> Result<()> {
    if bind::known(&game.bind) {
        return Ok(());
    }
    bail!(crate::tr!(
        "「{}」和别的版本同步的设置是更新版本的 Ludonimbus 做的，这台设备上的 Ludonimbus 需要先更新",
        "How \"{}\" syncs with another version was set up by a newer Ludonimbus. Update Ludonimbus on this device first",
        game.name
    ))
}

/// An Xbox app game's save containers among a version's own files.
struct Containers {
    /// The container folder among the version's own paths (`root/…`).
    logical: String,
    abs: PathBuf,
}

/// A file read out of a version's containers.
struct Decoded {
    /// `<container folder>/<the name the other versions use>`.
    logical: String,
    /// Which of [`Found::containers`] it is in.
    dir: usize,
    named: xboxsaves::Named,
    /// When its container was last written, in seconds since 1970.
    mtime: i64,
}

/// A version's own files with its containers read out ([`decode`]).
struct Found {
    /// The files outside every container folder.
    plain: Vec<LocalFile>,
    containers: Vec<Containers>,
    decoded: Vec<Decoded>,
}

impl Found {
    /// The container folders, among the version's own paths.
    fn folders(&self) -> Vec<String> {
        self.containers.iter().map(|c| c.logical.clone()).collect()
    }
}

/// The files of a version (`files`, a scan of its own) that lie in a folder
/// of the Xbox app's containers are not its saves as they are: in their
/// place come the containers' files, under the names the game's other
/// versions use ([`xboxsaves::named`]). Files a write was cut short in the
/// middle of left there point at nothing and are never read.
fn decode(files: Vec<LocalFile>) -> Result<Found> {
    let mut containers = Vec::new();
    for dir in wgs::user_dirs(files.iter().map(|f| f.logical.as_str())) {
        let index = format!("{dir}/{}", wgs::INDEX);
        let Some(abs) = files.iter().find(|f| f.logical.eq_ignore_ascii_case(&index)).and_then(|f| f.abs.parent()) else { continue };
        containers.push(Containers { logical: dir, abs: abs.to_path_buf() });
    }
    let plain: Vec<LocalFile> = files.into_iter().filter(|f| !containers.iter().any(|c| bind::is_within(&c.logical, &f.logical))).collect();
    let mut decoded = Vec::new();
    for (i, c) in containers.iter().enumerate() {
        let (idx, named) = xboxsaves::read_dir(&c.abs)
            .with_context(|| crate::tr!("无法读取 Xbox 应用的存档容器 {}", "Can't read the Xbox app's save containers in {}", c.abs.display()))?;
        for n in named {
            let logical = format!("{}/{}", c.logical, n.path);
            if validate_logical(&logical).is_err() {
                continue;
            }
            let when = n.origin.as_ref().and_then(|(name, _)| idx.entries.iter().find(|e| &e.name == name)).map_or(idx.filetime, |e| e.filetime);
            decoded.push(Decoded { logical, dir: i, named: n, mtime: wgs::unix_secs(when) });
        }
    }
    Ok(Found { plain, containers, decoded })
}

/// The paths of a version's own files, with the files in its Xbox app
/// containers under the names the game's other versions use instead of the
/// container files; and the container folders. What bindings are worked
/// out from ([`crate::join::suggestion`]).
pub fn scan_named(game: &GameEntry) -> Result<(Vec<String>, Vec<String>)> {
    let (files, _) = scan_own(game)?;
    let found = decode(files)?;
    let folders = found.folders();
    let mut paths: Vec<String> = found.plain.into_iter().map(|f| f.logical).collect();
    paths.extend(found.decoded.into_iter().map(|d| d.logical));
    Ok((paths, folders))
}

/// Where a file read out of containers is while a sync reads it: in
/// [`paths::decoded_dir`], named by its content, so that two scans at the
/// same time write the same file.
fn keep_decoded(data: &[u8]) -> Result<PathBuf> {
    let path = paths::decoded_dir().join(blake3::hash(data).to_hex().as_str());
    if moment::read(&path).is_ok_and(|d| d == data) {
        // In use again: not one to tidy away.
        if let Ok(f) = moment::change(&path) {
            let _ = f.set_modified(std::time::SystemTime::now());
        }
    } else {
        crate::util::atomic_write(&path, data)?;
    }
    Ok(path)
}

/// Remove the files read out of containers that no scan used for a day.
fn tidy_decoded() {
    let day = std::time::Duration::from_secs(24 * 3600);
    for e in moment::read_dir(paths::decoded_dir()).into_iter().flatten().flatten() {
        let old = e.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_some_and(|age| age > day);
        if old {
            let _ = moment::remove_file(e.path());
        }
    }
}

/// The files of a line (`files`) this version of the game has no folder
/// for ([`GameEntry::bind`]). None for a version whose files are the line's
/// as they are, and none for one that shares another platform's line
/// through a rule ([`crate::join::by_rule`]): the files its bindings don't
/// name are that platform's, not files it lacks a place for. It leaves them
/// out ([`crate::join::held`]).
pub fn no_place_for(game: &GameEntry, files: &[FileEntry]) -> Vec<String> {
    if game.bind.is_empty() || crate::join::by_rule(game).is_some() {
        return Vec::new();
    }
    crate::bind::uncovered(&game.bind, files.iter().map(|f| f.path.as_str()))
}

/// Find the save files of a game on this device, under the paths this
/// version itself keeps them at: its save locations, and the files
/// Ludusavi finds for a game that goes by its database
/// ([`spec::SaveSpec::ludusavi_title`]). What the game leaves out is left
/// out of both.
pub fn scan_own(game: &GameEntry) -> Result<(Vec<LocalFile>, BTreeMap<String, PathBuf>)> {
    scan_own_noting(game, &mut Vec::new())
}

/// [`scan_own`], with the files and folders it couldn't read in `unread`: a
/// file in one of them isn't found, and isn't gone either.
fn scan_own_noting(game: &GameEntry, unread: &mut Vec<PathBuf>) -> Result<(Vec<LocalFile>, BTreeMap<String, PathBuf>)> {
    let spec = spec::effective(game);
    let mut roots = spec::resolve_roots(game, &spec)?;
    if spec.saves.is_empty() && spec.ludusavi_title.is_none() {
        bail!(crate::tr!("「{}」还没有设置存档位置", "\"{}\" has no save location yet", game.name));
    }
    let wanted = Locations::of(&spec)?;
    let mut out: BTreeMap<String, LocalFile> = BTreeMap::new();

    if let Some(title) = &spec.ludusavi_title {
        let found = ludusavi::resolve_files_in(title, spec::proton_prefix(game).as_deref())?;
        for abs in crate::storefiles::of_version(game, found) {
            let logical = spec::tokenize(&abs, &roots);
            let root_name = logical.split('/').next().unwrap_or_default().to_string();
            if let Some(p) = spec::resolve_root_name(&root_name, &roots) {
                roots.entry(root_name).or_insert(p);
            }
            if wanted.excluded(&logical) {
                continue;
            }
            match std::fs::metadata(&abs) {
                Ok(meta) if meta.is_file() && !is_leftover(&abs) => {
                    out.insert(logical.to_lowercase(), LocalFile { logical, size: meta.len(), mtime: mtime_of(&meta), abs });
                }
                Ok(_) => {}
                Err(_) => unread.push(abs),
            }
        }
    }

    for at in &wanted.saves {
        let root = &at.root;
        // Beside Ludusavi's locations, one of the user's that this device
        // can't place (a root it doesn't have) is left out: the others
        // still are the saves. Scans are frequent, so it isn't logged.
        if spec.ludusavi_title.is_some() && spec::resolve_root_name(root, &roots).is_none() {
            continue;
        }
        let base = spec::resolve_root_name(root, &roots).ok_or_else(|| {
            // A Switch game's saves live in an emulator's NAND: without one there is nowhere to put them.
            if root.starts_with("nxsave") || root.starts_with("nxdevice") {
                anyhow!(crate::tr!(
                    "「{}」是 Switch 的存档：这台电脑上要放进 Ryujinx、Eden 等模拟器，但这个游戏没有选模拟器。从模拟器的游戏里重新添加它，再把这一项「不再管理」",
                    "\"{}\" holds Switch saves: on this PC they go into an emulator such as Ryujinx or Eden, and this game has none. Add it again from the emulator's games, then stop managing this one",
                    game.name
                ))
            } else {
                anyhow!(crate::tr!("无法确定根目录 {{{root}}}（游戏路径未设置？）", "Can't resolve the root {{{root}}} (is the game location set?)"))
            }
        })?;
        // Walk from the longest literal prefix to avoid scanning huge trees.
        let walk_root = literal(&at.rest).fold(base.clone(), |p, c| p.join(c));
        match moment::before(What::Read, &walk_root).and_then(|()| walk_root.try_exists()) {
            Ok(true) => {}
            Ok(false) => continue,
            Err(_) => {
                unread.push(walk_root);
                continue;
            }
        }
        for entry in walkdir::WalkDir::new(&walk_root).follow_links(false) {
            let entry = match entry {
                Ok(e) => e,
                Err(e) => {
                    unread.push(e.path().unwrap_or(&walk_root).to_path_buf());
                    continue;
                }
            };
            if !entry.file_type().is_file() {
                continue;
            }
            let Some(rel) = rel_slash(&base, entry.path()) else {
                continue;
            };
            if !wanted.holds(at, &rel) {
                continue;
            }
            let meta = match entry.metadata() {
                Ok(m) => m,
                Err(_) => {
                    unread.push(entry.path().to_path_buf());
                    continue;
                }
            };
            let logical = format!("{root}/{rel}");
            out.insert(logical.to_lowercase(), LocalFile { logical, abs: entry.path().to_path_buf(), size: meta.len(), mtime: mtime_of(&meta) });
        }
    }
    Ok((out.into_values().collect(), roots))
}

/// What [`apply`] names a file while it writes it, and the content it
/// replaces until every file is in place.
const WRITING: &str = ".lntmp";
const REPLACED: &str = ".lnold";

/// A file a write of ours left behind when it was cut short: never a save.
fn is_leftover(p: &Path) -> bool {
    p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with(WRITING) || n.ends_with(REPLACED))
}

fn beside(dest: &Path, suffix: &str) -> PathBuf {
    dest.with_file_name(format!("{}{suffix}", dest.file_name().unwrap_or_default().to_string_lossy()))
}

fn hash_file(p: &Path) -> Result<String> {
    let mut f = moment::open(p).with_context(|| crate::tr!("无法读取 {}", "Can't read {}", p.display()))?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().to_hex().to_string())
}

pub fn content_hash(entries: &[FileEntry]) -> String {
    if entries.is_empty() {
        return EMPTY_HASH.to_string();
    }
    let mut lines: Vec<String> = entries.iter().map(|e| format!("{}\0{}", e.path.to_lowercase(), e.hash)).collect();
    lines.sort();
    blake3::hash(lines.join("\n").as_bytes()).to_hex().to_string()
}

/// Scan and hash the local saves of a game.
pub fn local_state(game: &GameEntry) -> Result<LocalState> {
    let LocalState { files, roots, unread, .. } = glance(game)?;
    let mut entries = Vec::with_capacity(files.len());
    let mut total = 0;
    for f in &files {
        entries.push(FileEntry { path: f.logical.clone(), size: f.size, hash: hash_file(&f.abs)?, mtime: f.mtime });
        total += f.size;
    }
    let hash = content_hash(&entries);
    Ok(LocalState { files, entries, hash, total_size: total, roots, unread, ..LocalState::default() })
}

/// [`local_state`] without what is in the files: which there are, and what couldn't be
/// read.
pub fn glance(game: &GameEntry) -> Result<LocalState> {
    let mut unread = Vec::new();
    let (files, roots) = scan_noting(game, &mut unread)?;
    Ok(LocalState { files, roots, unread, ..LocalState::default() })
}

/// Pack a snapshot zip into the staging folder.
pub fn build(
    game: &GameEntry,
    local: &LocalState,
    trigger: crate::snapshot::Trigger,
    parent: Option<String>,
    device: (&str, &str),
    comment: &str,
) -> Result<(SnapshotMeta, PathBuf)> {
    let id = ulid::Ulid::new().to_string();
    let roots = local.used_roots();
    let meta = SnapshotMeta {
        id: id.clone(),
        game: game.key.clone(),
        parent,
        device_id: device.0.to_string(),
        device_name: device.1.to_string(),
        created_at: Utc::now(),
        trigger,
        roots,
        content_hash: local.hash.clone(),
        files: local.entries.clone(),
        total_size: local.total_size,
        app_version: crate::APP_VERSION.to_string(),
        comment: comment.to_string(),
        locked: false,
        game_version: crate::crosssaves::local_version(game, &local.files, &local.roots),
        installed_version: crate::gamebackup::version::installed(game),
        scanned: Some(scanned(game, local)),
    };
    let zip_path = paths::staging_dir().join(format!("{id}.zip"));
    write_zip(&zip_path, local, &meta)?;
    Ok((meta, zip_path))
}

fn write_zip(zip_path: &Path, local: &LocalState, meta: &SnapshotMeta) -> Result<()> {
    let file = moment::create(zip_path).with_context(|| crate::tr!("无法创建 {}", "Can't create {}", zip_path.display()))?;
    let mut zw = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).large_file(false);
    for f in &local.files {
        zw.start_file(format!("files/{}", f.logical), opts)?;
        let mut src = moment::open(&f.abs).with_context(|| crate::tr!("无法读取存档文件 {}", "Can't read the save file {}", f.abs.display()))?;
        std::io::copy(&mut src, &mut zw)?;
    }
    zw.start_file("snapshot.json", opts)?;
    zw.write_all(&serde_json::to_vec_pretty(meta)?)?;
    zw.finish()?;
    Ok(())
}

/// Pack a snapshot from files given in memory as `(logical path, contents)`
/// (what the Switch client uploads, see [`crate::nxlan`]). `game_version`:
/// the game version that wrote them ([`crate::crosssaves::files_version`]).
pub fn build_from_files(
    game_key: &str,
    files: &[(String, Vec<u8>)],
    trigger: Trigger,
    parent: Option<String>,
    device: (&str, &str),
    comment: &str,
    game_version: Option<String>,
) -> Result<(SnapshotMeta, PathBuf)> {
    let now = Utc::now().timestamp();
    let mut entries = Vec::with_capacity(files.len());
    for (path, data) in files {
        validate_logical(path)?;
        entries.push(FileEntry { path: path.clone(), size: data.len() as u64, hash: blake3::hash(data).to_hex().to_string(), mtime: now });
    }
    let id = ulid::Ulid::new().to_string();
    let meta = SnapshotMeta {
        id: id.clone(),
        game: game_key.to_string(),
        parent,
        device_id: device.0.to_string(),
        device_name: device.1.to_string(),
        created_at: Utc::now(),
        trigger,
        roots: BTreeMap::new(),
        content_hash: content_hash(&entries),
        total_size: entries.iter().map(|e| e.size).sum(),
        files: entries,
        app_version: crate::APP_VERSION.to_string(),
        comment: comment.to_string(),
        locked: false,
        game_version,
        installed_version: None,
        scanned: None,
    };
    let zip_path = paths::staging_dir().join(format!("{id}.zip"));
    let file = moment::create(&zip_path)?;
    let mut zw = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (path, data) in files {
        zw.start_file(format!("files/{path}"), opts)?;
        zw.write_all(data)?;
    }
    zw.start_file("snapshot.json", opts)?;
    zw.write_all(&serde_json::to_vec_pretty(&meta)?)?;
    zw.finish()?;
    Ok((meta, zip_path))
}

/// The content hash of files given in memory as `(path, contents)`.
pub fn files_hash(files: &[(String, Vec<u8>)]) -> String {
    let entries: Vec<FileEntry> = files
        .iter()
        .map(|(path, data)| FileEntry { path: path.clone(), size: data.len() as u64, hash: blake3::hash(data).to_hex().to_string(), mtime: 0 })
        .collect();
    content_hash(&entries)
}

/// Where the file `path` of a snapshot is in a folder that holds the
/// snapshot's files as `<dir>/<path>`.
pub fn resolve_in(dir: &Path, path: &str) -> Result<PathBuf> {
    validate_logical(path)?;
    Ok(path.split('/').fold(dir.to_path_buf(), |p, c| p.join(c)))
}

/// Pack the files of a snapshot that lie in `dir` as `<dir>/<path>` into a
/// zip of the shape 0.6 wrote its snapshots in (`files/<path>` and
/// `snapshot.json`).
pub fn zip_dir(dir: &Path, meta: &SnapshotMeta, zip_path: &Path) -> Result<()> {
    let file = moment::create(zip_path).with_context(|| crate::tr!("无法创建 {}", "Can't create {}", zip_path.display()))?;
    let mut zw = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for f in &meta.files {
        let src = resolve_in(dir, &f.path)?;
        zw.start_file(format!("files/{}", f.path), opts.large_file(f.size >= 0xF000_0000))?;
        let mut src = moment::open(&src).with_context(|| crate::tr!("快照中缺少文件 {}", "The snapshot is missing the file {}", f.path))?;
        std::io::copy(&mut src, &mut zw)?;
    }
    zw.start_file("snapshot.json", opts)?;
    zw.write_all(&serde_json::to_vec_pretty(meta)?)?;
    zw.finish()?;
    Ok(())
}

/// Read the metadata stored inside a snapshot zip.
pub fn read_meta(zip_path: &Path) -> Result<SnapshotMeta> {
    let mut archive = zip::ZipArchive::new(moment::open(zip_path)?)?;
    let mut entry = archive
        .by_name("snapshot.json")
        .map_err(|_| anyhow!(crate::tr!("快照文件损坏：缺少 snapshot.json", "The snapshot is damaged: snapshot.json is missing")))?;
    let mut s = String::new();
    entry.read_to_string(&mut s)?;
    Ok(serde_json::from_str(&s)?)
}

fn validate_logical(p: &str) -> Result<()> {
    let ok = !p.is_empty() && !p.contains('\\') && !p.contains(':') && p.split('/').all(|c| !c.is_empty() && c != "." && c != "..");
    if !ok {
        bail!(crate::tr!("快照中包含不安全的路径：{p}", "The snapshot contains an unsafe path: {p}"));
    }
    Ok(())
}

/// Resolve a logical path against this device's roots.
pub fn resolve_logical(roots: &BTreeMap<String, PathBuf>, logical: &str) -> Result<PathBuf> {
    validate_logical(logical)?;
    let (root, rest) = logical.split_once('/').ok_or_else(|| anyhow!(crate::tr!("无效路径 {logical}", "Invalid path {logical}")))?;
    let base = spec::resolve_root_name(root, roots).ok_or_else(|| {
        anyhow!(crate::tr!("本机没有根目录 {{{root}}}，无法恢复 {logical}", "This PC has no root {{{root}}}, so {logical} can't be restored"))
    })?;
    Ok(rest.split('/').fold(base, |p, c| p.join(c)))
}

/// Make the local saves exactly match a snapshot: write its files and remove
/// local save files that are not part of it. Callers must protect the
/// current saves first (pre-restore snapshot).
///
/// All or nothing (docs/archive/plan-v2.md, section 6, "安全网"): every file is
/// written beside its place and read back first, and one that is not what
/// the version says stops it with the saves untouched. Then the files are
/// put in place, each one's old content kept beside it until all are; a
/// file that can't be replaced (the game has it open) puts the ones before
/// it back.
///
/// Returns the files of the version that were left out, by their paths in
/// it: those that are not among the game's saves on this device
/// ([`write_files`]). They were not written, and the saves here are the
/// version without them; whoever notes the device as being at the version
/// notes them with it ([`crate::state::LeftOut`]).
pub fn apply(zip_path: &Path, meta: &SnapshotMeta, game: &GameEntry) -> Result<Vec<String>> {
    let mut archive = zip::ZipArchive::new(moment::open(zip_path)?)?;
    let how = Restore { scanned: meta.scanned.as_ref(), ..Restore::default() };
    apply_with(&meta.files, &how, game, &mut |path, out| {
        let mut entry =
            archive.by_name(&format!("files/{path}")).map_err(|_| anyhow!(crate::tr!("快照中缺少文件 {}", "The snapshot is missing the file {}", path)))?;
        std::io::copy(&mut entry, out)?;
        Ok(())
    })
}

/// What a restore knows of the version beside its files.
#[derive(Debug, Clone, Copy, Default)]
pub struct Restore<'a> {
    /// What its device looked for ([`SnapshotMeta::scanned`]).
    pub scanned: Option<&'a Scanned>,
    /// Folders worked out here for its files are noted for later
    /// ([`crate::placement::place`]): it is the line's newest version, whose
    /// paths the next ones keep. Otherwise they serve this restore only.
    pub keep_places: bool,
    /// Only the files that aren't here are written: none that is here is
    /// replaced, and none removed ([`can_come_back`]).
    pub only_missing: bool,
}

/// [`apply`], from a folder that holds the snapshot's files as
/// `<dir>/<path>` (what [`crate::cloud::saves::fetch`] leaves).
pub fn apply_dir(dir: &Path, files: &[FileEntry], how: &Restore, game: &GameEntry) -> Result<Vec<String>> {
    apply_with(files, how, game, &mut |path, out| {
        let src = resolve_in(dir, path)?;
        let mut file = moment::open(&src).map_err(|_| anyhow!(crate::tr!("快照中缺少文件 {}", "The snapshot is missing the file {}", path)))?;
        std::io::copy(&mut file, out)?;
        Ok(())
    })
}

/// `content(path, out)` writes the content of the snapshot's file `path`.
fn apply_with(files: &[FileEntry], how: &Restore, game: &GameEntry, content: &mut dyn FnMut(&str, &mut File) -> Result<()>) -> Result<Vec<String>> {
    from_newer(game)?;
    crate::join::folder_ready(game)?;
    if bind::has_wgs(&game.bind) {
        return apply_coded(files, how, game, content);
    }
    if bind::converts(&game.bind) {
        return apply_converted(files, how, game, content);
    }
    // Folders of this device for files of the version that have none yet.
    let placed = crate::placement::place(game, files, how.keep_places)?;
    let game = placed.as_ref().unwrap_or(game);
    let (current, roots) = scan(game).unwrap_or_else(|_| {
        let s = spec::effective(game);
        (Vec::new(), spec::resolve_roots(game, &s).unwrap_or_default())
    });
    // Where each file is in this version of the game: its path in the save
    // line, the folder here that stands for its folder, or the folder bound
    // to it.
    let mut own = Vec::with_capacity(files.len());
    for fe in files {
        validate_logical(&fe.path)?;
        if game.bind.is_empty() {
            own.push(crate::placement::to_here(&game.folders_here, &fe.path));
        } else {
            own.push(bind::to_local(&game.bind, &fe.path).ok_or_else(|| no_place_here(game, &fe.path))?);
        }
    }
    write_files(files, &own, how, current, roots, game, content)
}

fn no_place_here(game: &GameEntry, path: &str) -> anyhow::Error {
    anyhow!(crate::tr!("「{}」的这个版本没有放 {} 的位置", "This version of \"{}\" has no place for {}", game.name, path))
}

fn unchanged() -> String {
    crate::tr!("存档没有改动", "The saves were left as they were")
}

/// The content of the snapshot's file `path`, as `content` gives it.
fn content_of(content: &mut dyn FnMut(&str, &mut File) -> Result<()>, path: &str) -> Result<Vec<u8>> {
    let tmp = paths::staging_dir().join(format!("read-{}", ulid::Ulid::new()));
    let read = (|| -> Result<Vec<u8>> {
        {
            let mut out = moment::create(&tmp).with_context(|| crate::tr!("无法写入 {}", "Can't write {}", tmp.display()))?;
            content(path, &mut out)?;
            out.flush()?;
        }
        Ok(moment::read(&tmp)?)
    })();
    let _ = moment::remove_file(&tmp);
    read
}

/// After `e`, put back the containers of every replacement begun; then the
/// saves are as they were, which the error says when `say_unchanged`. When
/// one can't be put back, the error says that instead: those containers
/// have the new content.
fn put_back(e: anyhow::Error, begun: Vec<wgs::Replacement>, say_unchanged: bool) -> anyhow::Error {
    let mut failed = None;
    for r in begun.into_iter().rev() {
        if let Err(u) = r.undo() {
            failed.get_or_insert(u);
        }
    }
    match failed {
        None if say_unchanged => e.context(unchanged()),
        None => e,
        Some(u) => e.context(crate::tr!(
            "没能把 Xbox 版原来的存档放回去，它现在是新写入的存档：{:#}",
            "The Xbox version's saves couldn't be put back as they were; it has the ones just written: {:#}",
            u
        )),
    }
}

/// [`apply_with`] for a version that keeps files of the line in the Xbox
/// app's containers ([`Codec::Wgs`]; docs/archive/plan-v2.md, sections 4.2 and 6).
/// Writing into them is experimental, so it is held to more than writing
/// plain files:
///
/// - Only save slots the containers have are replaced, each one exactly one
///   container file ([`xboxsaves::Named::origin`]). The version and the
///   bound files here must be the same files, one for one; when they are
///   not, nothing is written and the error names a file that differs.
/// - Only the files whose content differs are written.
/// - Written, then read back the same way they are read for a scan: the
///   containers have to give exactly the version's files. Until they do,
///   what was replaced stays beside them; when they don't, it is put back
///   ([`wgs::Replacement`]).
/// - Plain files the version has besides are written afterwards, all or
///   nothing as ever; when that fails, the containers are put back too.
fn apply_coded(files: &[FileEntry], how: &Restore, game: &GameEntry, content: &mut dyn FnMut(&str, &mut File) -> Result<()>) -> Result<Vec<String>> {
    let refuse = |msg: String| anyhow!(msg).context(unchanged());
    let (own, roots) = scan_own(game)?;
    let found = decode(own)?;
    let binds = bind::rebase(&game.bind, &found.folders());
    // The bound files here that are in containers, by their path in the
    // line: the path as written, and the files read out that have it (more
    // than one: no single file behind it).
    let mut here: BTreeMap<String, (String, Vec<usize>)> = BTreeMap::new();
    for (i, d) in found.decoded.iter().enumerate() {
        if let Some(canon) = bind::to_canon_as(&binds, &d.logical, &Codec::Wgs) {
            here.entry(canon.to_lowercase()).or_insert_with(|| (canon, Vec::new())).1.push(i);
        }
    }
    let not_one = |path: &str| {
        refuse(crate::tr!(
            "{} 在「{}」的 Xbox 版里不是单独的一个文件，不能写回去",
            "{} isn't a single file in the Xbox version of \"{}\", so it can't be written back",
            path,
            game.name
        ))
    };
    // The version's files: into the containers, or plain files.
    let mut coded: BTreeMap<String, (&FileEntry, usize)> = BTreeMap::new();
    let (mut plain, mut plain_own) = (Vec::new(), Vec::new());
    for fe in files {
        validate_logical(&fe.path)?;
        match bind::to_local_with(&binds, &fe.path) {
            Some((_, Codec::Wgs)) => {
                let key = fe.path.to_lowercase();
                let Some((_, at)) = here.get(&key) else {
                    return Err(refuse(crate::tr!(
                        "要写入的版本里有 {}，「{}」的 Xbox 版里没有这个存档位：写入 Xbox 版只能替换已有的存档位",
                        "The version to write has {}, a save slot the Xbox version of \"{}\" doesn't have: writing into the Xbox version can only replace save slots it has",
                        fe.path,
                        game.name
                    )));
                };
                let [i] = at[..] else { return Err(not_one(&fe.path)) };
                if found.decoded[i].named.origin.is_none() {
                    return Err(not_one(&fe.path));
                }
                coded.insert(key, (fe, i));
            }
            Some((local, _)) => {
                plain.push(fe.clone());
                plain_own.push(local);
            }
            None => return Err(no_place_here(game, &fe.path)),
        }
    }
    if let Some((_, (path, _))) = here.iter().find(|(k, _)| !coded.contains_key(*k)) {
        return Err(refuse(crate::tr!(
            "「{}」的 Xbox 版里有 {}，要写入的版本里没有：写入 Xbox 版不能删掉存档位",
            "The Xbox version of \"{}\" has {}, which the version to write doesn't have: writing into the Xbox version can't remove save slots",
            game.name,
            path
        )));
    }
    // What goes into each container folder, checked against the version as
    // plain files are; and what each folder has to read as afterwards.
    let mut writes: Vec<Vec<(String, String, Vec<u8>)>> = vec![Vec::new(); found.containers.len()];
    let mut expect: Vec<BTreeMap<String, String>> = vec![BTreeMap::new(); found.containers.len()];
    for (key, (fe, i)) in &coded {
        let data = content_of(content, &fe.path).map_err(|e| e.context(unchanged()))?;
        let hash = blake3::hash(&data).to_hex().to_string();
        if !fe.hash.is_empty() && hash != fe.hash {
            return Err(refuse(crate::tr!("{} 写到这台设备上以后读回来的内容不对", "{} read back differently after it was written to this device", fe.path)));
        }
        let d = &found.decoded[*i];
        expect[d.dir].insert(key.clone(), hash);
        if d.named.data != data {
            if let Some((c, f)) = d.named.origin.clone() {
                writes[d.dir].push((c, f, data));
            }
        }
    }
    let mut begun: Vec<wgs::Replacement> = Vec::new();
    let written = (|| -> Result<()> {
        for (changes, c) in writes.iter().zip(&found.containers) {
            if !changes.is_empty() {
                begun.push(wgs::begin(&c.abs, changes)?);
            }
        }
        for ((changes, c), want) in writes.iter().zip(&found.containers).zip(&expect) {
            if changes.is_empty() {
                continue;
            }
            // Two files under one name read back are no single file either.
            let mut got: BTreeMap<String, String> = BTreeMap::new();
            let mut one_each = true;
            for n in xboxsaves::read_back(&c.abs)? {
                let Some(canon) = bind::to_canon_as(&binds, &format!("{}/{}", c.logical, n.path), &Codec::Wgs) else { continue };
                one_each &= got.insert(canon.to_lowercase(), blake3::hash(&n.data).to_hex().to_string()).is_none();
            }
            if !one_each || &got != want {
                bail!(crate::tr!(
                    "写进 Xbox 版以后读回来的存档和要写入的版本不一样",
                    "The saves read back from the Xbox version after writing differ from the version that was written"
                ));
            }
        }
        Ok(())
    })();
    if let Err(e) = written {
        return Err(put_back(e, begun, true));
    }
    // The plain files bound here, and the version's.
    let current: Vec<LocalFile> = found
        .plain
        .into_iter()
        .filter_map(|mut f| {
            f.logical = bind::to_canon_as(&binds, &f.logical, &Codec::Files)?;
            Some(f)
        })
        .collect();
    let mut left_out = Vec::new();
    if !plain.is_empty() || !current.is_empty() {
        match write_files(&plain, &plain_own, how, current, roots, game, content) {
            Ok(out) => left_out = out,
            // The error says how the plain files were left.
            Err(e) => return Err(put_back(e, begun, false)),
        }
    }
    for r in begun {
        r.keep();
    }
    Ok(left_out)
}

/// [`apply_with`] for a version that keeps the line's saves in another
/// format ([`Codec::Convert`]): the version's files are read and checked,
/// converted ([`crate::converted::plan`]), and what comes of them is written
/// like plain files, all or nothing. A save that is one whatever its name is
/// written whole or not at all.
fn apply_converted(files: &[FileEntry], how: &Restore, game: &GameEntry, content: &mut dyn FnMut(&str, &mut File) -> Result<()>) -> Result<Vec<String>> {
    let mut version: Vec<(FileEntry, Vec<u8>)> = Vec::with_capacity(files.len());
    for fe in files {
        validate_logical(&fe.path)?;
        let data = content_of(content, &fe.path).map_err(|e| e.context(unchanged()))?;
        // A version of 0.6 may not say what a file's content is.
        if !fe.hash.is_empty() && blake3::hash(&data).to_hex().as_str() != fe.hash {
            return Err(anyhow!(crate::tr!("{} 写到这台设备上以后读回来的内容不对", "{} read back differently after it was written to this device", fe.path))
                .context(unchanged()));
        }
        version.push((fe.clone(), data));
    }
    let (own, roots) = scan_own(game).unwrap_or_else(|_| {
        let s = spec::effective(game);
        (Vec::new(), spec::resolve_roots(game, &s).unwrap_or_default())
    });
    let mut plan = crate::converted::plan(game, &version, own).map_err(|e| e.context(unchanged()))?;
    let whole = crate::converted::is_one_save(game);
    if whole {
        let mut out = outside_saves(game, plan.own.iter().map(String::as_str))?;
        out.extend(linked_away(game, &roots, &plan.own)?);
        if let Some(path) = out.first().filter(|_| out.len() < plan.own.len()) {
            return Err(anyhow!(crate::tr!(
                "{} 不在「{}」在这台设备上的存档位置里，而它是这份存档的一部分。在游戏设置的「存档位置」里加上它所在的文件夹，再试一次",
                "{} is not among the save locations of \"{}\" on this device, and it is part of this save. Add the folder it is in to the game's \"Save locations\" and try again",
                path,
                game.name
            ))
            .context(unchanged()));
        }
    }
    // Files that were missing are the ones of the version it is at already.
    let begun = match how.only_missing {
        true => None,
        false => Some(crate::converted::begin(game, &version, &plan)?),
    };
    let data = std::mem::take(&mut plan.data);
    let current = std::mem::take(&mut plan.current);
    let written = write_files(&plan.files, &plan.own, how, current, roots, game, &mut |path, out| {
        let data = data.get(path).ok_or_else(|| anyhow!(crate::tr!("快照中缺少文件 {}", "The snapshot is missing the file {}", path)))?;
        Ok(out.write_all(data)?)
    });
    match (&written, begun) {
        (Ok(_), Some(begun)) => begun.done(),
        (Err(_), Some(begun)) => begun.undo(),
        (_, None) => {}
    }
    let skipped = written?;
    Ok(if whole { Vec::new() } else { plan.left_out(&version, &skipped) })
}

/// The files among `own` (this version's paths, `root/…`) that a restore
/// would leave out because a link leads out of the save location they are
/// in ([`through_link`]).
fn linked_away(game: &GameEntry, roots: &BTreeMap<String, PathBuf>, own: &[String]) -> Result<Vec<String>> {
    let wanted = restore_locations(game, &spec::effective(game))?;
    let linked = |path: &String| {
        let below = path.split('/').count().saturating_sub(wanted.find(path)? + 1);
        Some(through_link(&resolve_logical(roots, path).ok()?, below))
    };
    Ok(own.iter().filter(|p| linked(p) == Some(true)).cloned().collect())
}

/// Write the version's `files` (under the line's paths) at `own` (the same
/// files under this version's paths), all or nothing, and remove the files
/// of `current` (the bound files here, under the line's paths) the version
/// doesn't have although its device looked for them ([`Sought`]).
///
/// A version comes from the cloud, from a file someone shared, from another
/// device: its paths say where its files go, and nothing else checks them.
/// So only files a scan here would find are written: under one of the
/// game's save locations on this device, not left out of them, and not
/// through a link below where the scan starts walking. Any other file is
/// left out, named in the log and returned (by its path in the version);
/// when that is every file, nothing is written. A game whose saves Ludusavi
/// finds goes by the save locations of its title in Ludusavi's database,
/// and a file the scan before the restore found is written where it is.
/// When the database says nothing for that game here
/// ([`locations_unknown`]), those files and the ones under the user's own
/// locations are all that is written; when that is none of them, the error
/// says that its save locations aren't known yet.
fn write_files(
    files: &[FileEntry],
    own: &[String],
    how: &Restore,
    current: Vec<LocalFile>,
    mut roots: BTreeMap<String, PathBuf>,
    game: &GameEntry,
    content: &mut dyn FnMut(&str, &mut File) -> Result<()>,
) -> Result<Vec<String>> {
    let spec = spec::effective(game);
    let wanted = restore_locations(game, &spec)?;
    // Where the files Ludusavi finds now are.
    let found = match spec.ludusavi_title {
        Some(_) => places_of(&current),
        None => HashSet::new(),
    };
    let not_in_steam = || {
        crate::tr!(
            "「{}」还没有加入 Steam：它的存档在 Steam 给它建的 Proton 文件夹里，加入 Steam 以后才知道写到哪里。什么也没有写入",
            "\"{}\" isn't in Steam yet: its saves go into the Proton folder Steam makes for it, so add it to Steam first. Nothing was written",
            game.name
        )
    };
    // Each file, and how many folders above it a link must not be in
    // (none to check for a file a scan found where it is).
    let mut skipped: Vec<&str> = Vec::new();
    // One left out is in a Windows folder this game has none of here yet.
    let mut awaits_steam = false;
    let mut kept: Vec<(&FileEntry, &String, usize)> = Vec::with_capacity(files.len());
    for (fe, path) in files.iter().zip(own) {
        validate_logical(path)?;
        match wanted.find(path) {
            Some(walk) => kept.push((fe, path, path.split('/').count().saturating_sub(walk + 1))),
            None if found_at(&found, &roots, path) => kept.push((fe, path, 0)),
            None => {
                awaits_steam |= spec::unplaced(game, path);
                skipped.push(&fe.path);
            }
        }
    }
    let adapter = game.adapter.as_deref().and_then(crate::adapters::find);
    if let Some(a) = adapter {
        // Saves an emulator numbers per PC may have to be created first.
        let mut used: Vec<String> = kept.iter().filter_map(|(_, p, _)| p.split('/').next().map(str::to_string)).collect();
        used.dedup();
        crate::emulators::prepare_restore(a, &mut roots, &used)?;
    }
    // Resolve every destination first so nothing is written if a root is missing.
    let mut plan = Vec::with_capacity(kept.len());
    // Where the version's files are on this device: saves there stay.
    let mut keep: HashSet<String> = HashSet::with_capacity(kept.len());
    for (fe, path, below) in kept {
        if spec::unplaced(game, path) {
            bail!(not_in_steam());
        }
        let dest = resolve_logical(&roots, path)?;
        keep.insert(crate::util::norm_path(&dest.to_string_lossy()));
        if through_link(&dest, below) {
            skipped.push(&fe.path);
            continue;
        }
        if how.only_missing && std::fs::symlink_metadata(&dest).is_ok() {
            continue;
        }
        plan.push((fe, dest));
    }
    if !skipped.is_empty() {
        crate::logger::log(
            "sync",
            format!("{}: left out {} file(s) of the version that are not among its saves on this device: {}", game.key, skipped.len(), skipped.join(", ")),
        );
        if plan.is_empty() {
            if awaits_steam {
                bail!(not_in_steam());
            }
            if let Some(why) = locations_unknown(game) {
                crate::logger::log("sync", format!("{}: nothing says where its saves are on this device: {why}", game.key));
                bail!(crate::tr!(
                    "还不知道「{}」在这台设备上把存档放在哪里：Ludusavi 的数据库里查不到。在游戏设置的「存档位置」里加上这台设备放存档的文件夹，再试一次。什么也没有写入",
                    "Where \"{}\" keeps its saves on this device isn't known yet: Ludusavi's database doesn't say. Add the folder this device keeps the saves in to the game's \"Save locations\" and try again. Nothing was written",
                    game.name
                ));
            }
            bail!(crate::tr!(
                "这个版本的文件都不在「{}」在这台设备上的存档位置里（例如 {}），什么也没有写入",
                "None of the version's files are among the save locations of \"{}\" on this device (such as {}), so nothing was written",
                game.name,
                skipped[0]
            ));
        }
    }
    // One file per place. A scan never gives two names that differ in case
    // only, but a version something else wrote might, and on Windows they
    // are one file: the later one wins, as it always did.
    let mut places: HashSet<String> = HashSet::new();
    let mut plan: Vec<(&FileEntry, PathBuf)> = plan.into_iter().rev().filter(|(_, dest)| places.insert(dest.to_string_lossy().to_lowercase())).collect();
    plan.reverse();
    // 1. Written beside its place and read back: nothing is replaced yet.
    // Every file is begun before the first is filled: should this device
    // stop in the middle, what is beside a place says that its file wasn't
    // deleted ([`Locations::not_looked_for`]), in a folder made just now too.
    let mut written: Vec<PathBuf> = Vec::with_capacity(plan.len());
    let mut made: Vec<PathBuf> = Vec::new();
    let staged = (|| -> Result<()> {
        for (_, dest) in &plan {
            if let Some(parent) = dest.parent() {
                make_folder(parent, &mut made).with_context(|| crate::tr!("无法创建目录 {}", "Can't create the folder {}", parent.display()))?;
            }
            let tmp = beside(dest, WRITING);
            // A new file, never through a link something left under that name.
            let _ = moment::remove_file(&tmp);
            written.push(tmp.clone());
            moment::create_new(&tmp).with_context(|| crate::tr!("无法写入 {}", "Can't write {}", tmp.display()))?;
        }
        for ((fe, dest), tmp) in plan.iter().zip(&written) {
            {
                let mut out = moment::change(tmp).with_context(|| crate::tr!("无法写入 {}", "Can't write {}", dest.display()))?;
                content(&fe.path, &mut out)?;
                out.flush()?;
            }
            // A version of 0.6 may not say what a file's content is.
            if !fe.hash.is_empty() && hash_file(tmp)? != fe.hash {
                bail!(crate::tr!("{} 写到这台设备上以后读回来的内容不对", "{} read back differently after it was written to this device", fe.path));
            }
        }
        Ok(())
    })();
    // A folder that wasn't there isn't left behind empty: that would say
    // that the files that belong in it were deleted.
    let unmake = || made.iter().rev().for_each(|dir| drop(moment::remove_dir(dir)));
    if let Err(e) = staged {
        for tmp in &written {
            let _ = moment::remove_file(tmp);
        }
        unmake();
        return Err(e.context(unchanged()));
    }
    // 2. Put in place. What a file replaces stays beside it until all are.
    let mut placed: Vec<(&PathBuf, Option<PathBuf>)> = Vec::with_capacity(plan.len());
    let committed = (|| -> Result<()> {
        for ((_, dest), tmp) in plan.iter().zip(&written) {
            let old = beside(dest, REPLACED);
            let had = dest.is_file();
            if had {
                let _ = moment::remove_file(&old);
                moment::rename(dest, &old).with_context(|| crate::tr!("无法替换 {}", "Can't replace {}", dest.display()))?;
            }
            placed.push((dest, had.then_some(old)));
            moment::rename(tmp, dest).with_context(|| crate::tr!("无法替换 {}", "Can't replace {}", dest.display()))?;
        }
        Ok(())
    })();
    if let Err(e) = committed {
        // Back in the opposite order. A file that can't be put back keeps
        // its content beside its place, and the error says where.
        let mut stuck: Vec<String> = Vec::new();
        for (dest, old) in placed.iter().rev() {
            let _ = moment::remove_file(dest);
            if let Some(old) = old {
                if moment::rename(old, dest).is_err() {
                    stuck.push(old.display().to_string());
                }
            }
        }
        for tmp in &written {
            let _ = moment::remove_file(tmp);
        }
        unmake();
        return Err(match stuck.is_empty() {
            true => e.context(unchanged()),
            false => e.context(crate::tr!(
                "没能把原来的存档放回去，它们的内容在：{}",
                "The saves that were there couldn't be put back. Their content is in: {}",
                stuck.join(", ")
            )),
        });
    }
    for (_, old) in &placed {
        if let Some(old) = old {
            let _ = moment::remove_file(old);
        }
    }
    // What a write that was cut short left in these folders.
    let folders: HashSet<&Path> = plan.iter().filter_map(|(_, dest)| dest.parent()).collect();
    for folder in folders {
        for entry in moment::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if is_leftover(&path) && path.is_file() {
                let _ = moment::remove_file(&path);
            }
        }
    }
    for (fe, dest) in &plan {
        if fe.mtime > 0 {
            if let Ok(f) = moment::change(dest) {
                let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(fe.mtime as u64);
                let _ = f.set_times(std::fs::FileTimes::new().set_modified(t));
            }
        }
    }
    // A save here the version lacks goes when the version's device would
    // have found it: otherwise it is one that device doesn't sync.
    let lacking = current.iter().filter(|f| !how.only_missing && !keep.contains(&crate::util::norm_path(&f.abs.to_string_lossy())));
    let gone: Vec<&LocalFile> = match how.scanned {
        // None, when one of its wildcards can't be read here.
        Some(scanned) => Sought::new(scanned, game, &roots).map(|sought| lacking.filter(|f| sought.finds(f)).collect()).unwrap_or_default(),
        // It doesn't say (a version of a Ludonimbus before 1.2, files from
        // elsewhere): what is in the save locations here that start in the
        // same folder as one that holds a file of it.
        None => {
            let starts = |own: &str| -> Vec<String> { wanted.holding(own).into_iter().map(|at| base_of(at).to_lowercase()).collect() };
            let got: HashSet<String> = own.iter().flat_map(|path| starts(path)).collect();
            lacking.filter(|f| own_path(game, &f.logical).is_some_and(|own| starts(&own).iter().any(|s| got.contains(s)))).collect()
        }
    };
    for f in gone {
        let _ = moment::remove_file(&f.abs);
    }
    if let Some(a) = adapter {
        crate::emulators::finish_restore(a, &roots)?;
    }
    Ok(skipped.into_iter().map(str::to_string).collect())
}

/// The folder `folder` (`root/path`) on this device: `None` when its root
/// isn't known here, or it isn't a safe path.
pub(crate) fn resolve_folder(roots: &BTreeMap<String, PathBuf>, folder: &str) -> Option<PathBuf> {
    if folder.contains(['\\', ':']) {
        return None;
    }
    let (root, rest) = folder.split_once('/').unwrap_or((folder, ""));
    if root.is_empty() || rest.split('/').any(|c| c == "." || c == "..") {
        return None;
    }
    let base = spec::resolve_root_name(root, roots)?;
    Some(rest.split('/').filter(|c| !c.is_empty()).fold(base, |p, c| p.join(c)))
}

/// Make the folder `dir`, and note in `made` the folders that weren't there,
/// each after the one it is in.
fn make_folder(dir: &Path, made: &mut Vec<PathBuf>) -> std::io::Result<()> {
    let missing: Vec<PathBuf> = dir.ancestors().take_while(|p| !p.exists()).map(Path::to_path_buf).collect();
    made.extend(missing.into_iter().rev());
    std::fs::create_dir_all(dir)
}

/// Whether `path` is the folder `dir` or below it, as this system compares
/// file names.
fn within(dir: &Path, path: &Path) -> bool {
    under(&crate::util::norm_path(&dir.to_string_lossy()), &crate::util::norm_path(&path.to_string_lossy()))
}

/// Whether `path` is the folder `base` or below it (both from
/// [`crate::util::norm_path`]).
fn under(base: &str, path: &str) -> bool {
    let sep = std::path::MAIN_SEPARATOR;
    path.strip_prefix(base).is_some_and(|rest| rest.is_empty() || rest.starts_with(sep) || base.ends_with(sep))
}

/// What the version's device looked for ([`Scanned`]), to tell which of the
/// saves here it would have found.
struct Sought<'a> {
    game: &'a GameEntry,
    saves: GlobSet,
    exclude: GlobSet,
    /// The folders it looked in by the version's paths, and where they are
    /// here.
    folders: Vec<(String, PathBuf)>,
}

impl<'a> Sought<'a> {
    fn new(scanned: &Scanned, game: &'a GameEntry, roots: &BTreeMap<String, PathBuf>) -> Result<Sought<'a>> {
        let starts = scanned.saves.iter().map(|p| literal(p).collect::<Vec<_>>().join("/"));
        let folders = starts.filter_map(|folder| resolve_folder(roots, &folder).map(|dir| (folder, dir))).collect();
        Ok(Sought { game, saves: build_globset(&scanned.saves)?, exclude: build_globset(&scanned.exclude)?, folders })
    }

    /// Whether it would have found the save `f` of this device.
    fn finds(&self, f: &LocalFile) -> bool {
        let found = |path: &str| self.saves.is_match(path) && !self.exclude.is_match(path);
        // In a folder here that stands for another one of the line's, a file
        // has that one's name only. Elsewhere the version may have another
        // name for the place it is in: `home/Documents` is `documents`, too.
        if own_path(self.game, &f.logical).as_deref() != Some(&f.logical) {
            return found(&f.logical);
        }
        let mut others = self.folders.iter().filter(|(_, dir)| within(dir, &f.abs)).map(|(folder, dir)| {
            let below = f.abs.components().skip(dir.components().count()).map(|c| c.as_os_str().to_string_lossy());
            std::iter::once(folder.as_str().into()).chain(below).collect::<Vec<_>>().join("/")
        });
        found(&f.logical) || others.any(|path| found(&path))
    }
}

/// Keep a copy of a snapshot on this PC (safety net for pre-restore copies).
pub fn keep_local_copy(meta: &SnapshotMeta, zip: &Path) -> Result<()> {
    let dir = paths::local_backups_dir().join(&meta.game);
    std::fs::create_dir_all(&dir)?;
    moment::copy(zip, dir.join(format!("{}.zip", meta.id)))?;
    moment::write(dir.join(format!("{}.json", meta.id)), serde_json::to_vec_pretty(meta)?)?;
    // Keep the newest 10.
    let mut zips: Vec<_> = moment::read_dir(&dir)?.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "zip")).collect();
    zips.sort();
    while zips.len() > 10 {
        let p = zips.remove(0);
        let _ = moment::remove_file(&p);
        let _ = moment::remove_file(p.with_extension("json"));
    }
    Ok(())
}
