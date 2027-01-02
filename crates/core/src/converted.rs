//! Syncing with a version that keeps the same progress in another format:
//! Stardew Valley on a PC and on the Switch, Majora's Mask as a
//! recompilation and in an emulator. The game's cross-platform rule names the
//! two formats ([`crate::crosssaves::conversion`]), and once the user has
//! converted saves between the two by hand they can let the versions sync
//! ([`crate::versions`]).
//!
//! A save line holds the files as the game of the version whose line it is
//! writes them. Another version reads and writes it through a binding that
//! names both formats ([`bind::Codec::Convert`]), and all converting is done
//! on its side:
//!
//! - **Scanning** ([`scan`], from [`snapshot::scan`]): the saves here as the
//!   line holds them.
//! - **Writing** ([`plan`], from [`snapshot::apply`]): a version of the line
//!   as this version's files.
//!
//! So everything else that syncs compares, uploads and downloads one kind of
//! files, the line's.
//!
//! **The same progress is the same files.** A version is told from another
//! by what its files hold, byte for byte, and one farm compressed by two
//! programs is not the same bytes. So versions of the line are kept here to
//! compare with ([`Note`]): the one the saves here came from, or for a game
//! that hasn't synced on the line yet its newest ones ([`seed`]). Saves that
//! hold the same progress are reported as that version's very files, and of
//! saves that changed, each file that didn't is.
//!
//! **What one side has no place for stays.** The PC keeps copies of the
//! saves before (`…_old`), an emulator keeps a Controller Pak in a file of
//! its own. What the line has and this version can't hold goes along
//! unchanged with what it uploads; what this version has and the line can't
//! hold stays where it is when a version is written here. No version keeps
//! it, so a conversion by hand doesn't replace it either ([`kept_whole`]).
//!
//! **Once by hand first.** Versions that need this never sync by
//! themselves. The user turns it on, and can only after they converted saves
//! between the two platforms by hand once (「存档转换」, [`crate::transfer`]) and
//! saw what comes of it ([`by_hand`]; the owner's decision of 2026-12-12).
//!
//! **Nothing is guessed.** Whatever is converted is converted back and
//! compared first. Saves that can't be converted stop the sync: nothing is
//! uploaded and nothing written. And until there is a version to compare
//! with ([`ready`]) the saves are looked at as they are, and no version is
//! made of them.

use crate::bind::{self, Bind, Codec};
use crate::cloud::line::LineView;
use crate::cloud::saves::{self, Place};
use crate::cloud::{packs, upgrade, Cloud, LineSpot};
use crate::config::GameEntry;
use crate::convert::{self, Files};
use crate::snapshot::{self, FileEntry, LocalFile, SnapshotMeta};
use crate::sync::Ctx;
use crate::{crosssaves, installs, logger, paths, savelib, state, util};
use anyhow::{anyhow, bail, Context, Result};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// How many versions of a line are kept for a game at most.
const KEPT: usize = 4;

fn log(msg: impl AsRef<str>) {
    logger::log("sync", msg);
}

// ------------------------------------------------------------------- the way

/// How a game's saves here and the files of the line it syncs on become each
/// other.
struct Way {
    bind: Bind,
    line: &'static dyn convert::Codec,
    own: &'static dyn convert::Codec,
    /// Which files in the folder here are the game's saves.
    own_files: &'static str,
    /// What the rule calls the save on each side, for formats that need a
    /// name ([`convert::Codec::needs_file`]).
    line_name: Option<&'static str>,
    own_name: Option<&'static str>,
}

/// The path of `path` in the folder `dir`.
fn below<'p>(dir: &str, path: &'p str) -> Option<&'p str> {
    bind::below(dir, path)?.strip_prefix('/')
}

impl Way {
    /// None for a game whose saves go to the line as they are.
    fn of(game: &GameEntry) -> Result<Option<Way>> {
        if !bind::converts(&game.bind) {
            return Ok(None);
        }
        let found = crate::join::by_rule(game).and_then(|rule| {
            let [b] = &game.bind[..] else { return None };
            let Codec::Convert { line, own } = &b.codec else { return None };
            let here = savelib::save_scope(game);
            let there = crate::join::given(rule, &here, b)?;
            Some(Way {
                bind: b.clone(),
                line: convert::codec(line)?,
                own: convert::codec(own)?,
                own_files: rule.files_for(&here),
                line_name: rule.file_names.get(there).map(String::as_str),
                own_name: rule.file_names.get(&here).map(String::as_str),
            })
        });
        // Its rule says something else by now.
        found.map(Some).ok_or_else(|| {
            anyhow!(crate::tr!(
                "「{}」和另一个版本同步时要转换存档，但现在的规则里没有这种转换了。在游戏页的「同步」里把它关掉再打开",
                "\"{}\" converts its saves to sync with another version, but its rule no longer has that conversion. Turn it off and on again under Sync on the game page",
                game.name
            ))
        })
    }

    /// The game's saves among its own files, by their path in the folder the
    /// binding names.
    fn saves(&self, files: Vec<LocalFile>) -> BTreeMap<String, LocalFile> {
        let mine = |f: LocalFile| {
            let rel = below(&self.bind.local, &f.logical)?.to_string();
            (crosssaves::matches(self.own_files, &rel) && !self.own.skips(&rel)).then_some((rel, f))
        };
        files.into_iter().filter_map(mine).collect()
    }

    /// The parts of a save both sides have a place for: what the two have to
    /// agree on to be the same progress.
    fn common<'a>(&self, parts: &'a Files) -> BTreeMap<String, &'a Vec<u8>> {
        let out: HashSet<String> = self.line.leaves_out(parts).into_iter().chain(self.own.leaves_out(parts)).collect();
        parts.iter().filter(|(p, _)| !out.contains(*p)).map(|(p, data)| (p.to_lowercase(), data)).collect()
    }

    fn same_progress(&self, a: &Files, b: &Files) -> bool {
        let common = self.common(a);
        !common.is_empty() && common == self.common(b)
    }

    /// The line's files for the saves here, whose parts are `parts`. `base`:
    /// the version of the line they came from; `known`: every version at
    /// hand, whose files are used where they hold the same; `name`: the
    /// save's, for a format that needs one.
    fn to_line(&self, parts: &Files, base: Option<&Known>, known: &[&Known], name: Option<&str>) -> Result<Vec<Converted>> {
        let mut all = parts.clone();
        if let Some(base) = base {
            for p in self.own.leaves_out(&base.parts) {
                // One in a folder goes with what else is in it: not with a
                // farm that was deleted here.
                let there = p.rsplit_once('/').is_none_or(|(dir, _)| parts.keys().any(|k| bind::is_within(dir, k)));
                if let Some(data) = base.parts.get(&p).filter(|_| there) {
                    all.entry(p).or_insert_with(|| data.clone());
                }
            }
        }
        let mut out: Vec<Converted> = Vec::new();
        for (rel, data) in encode(self.line, &all, name)? {
            let holds = parts_of(self.line, &rel, &data);
            let same = known.iter().find_map(|k| {
                let (at, d) = k.files.iter().find(|(at, _)| at.eq_ignore_ascii_case(&rel))?;
                let same = *d == data || (holds.is_some() && parts_of(self.line, at, d) == holds);
                same.then(|| Converted { rel: at.clone(), data: d.clone(), mtime: k.mtime(at) })
            });
            out.push(same.unwrap_or_else(|| {
                let spelled = known.iter().find_map(|k| k.files.keys().find(|at| at.eq_ignore_ascii_case(&rel)).cloned());
                Converted { rel: spelled.unwrap_or(rel), data, mtime: None }
            }));
        }
        // What the line has beside the save stays with it.
        if let Some(base) = base {
            for (rel, data) in base.files.iter().filter(|(rel, data)| holds_nothing(self.line, rel, data)) {
                if !out.iter().any(|c| c.rel.eq_ignore_ascii_case(rel)) {
                    out.push(Converted { rel: rel.clone(), data: data.clone(), mtime: base.mtime(rel) });
                }
            }
        }
        Ok(out)
    }

    /// This version's files for `parts`, a version of the line, in place of
    /// the ones here (`own`): what one of those holds that the line has no
    /// place for stays in it (the Paks in RetroArch's one file).
    fn over(&self, parts: &Files, own: &Files, name: Option<&str>) -> Result<Files> {
        let files = encode(self.own, parts, name)?;
        let mut all = parts.clone();
        for (rel, data) in own.iter().filter(|(rel, _)| files.keys().any(|k| k.eq_ignore_ascii_case(rel))) {
            let mut holds = parts_of(self.own, rel, data).unwrap_or_default();
            for part in self.line.leaves_out(&holds) {
                if let Some(data) = holds.remove(&part) {
                    all.entry(part).or_insert(data);
                }
            }
        }
        if all.len() == parts.len() {
            return Ok(files);
        }
        encode(self.own, &all, name)
    }

    /// The files of `version`, a version of the line, by their path in the
    /// folder the binding names.
    fn given(&self, game: &GameEntry, version: &[(FileEntry, Vec<u8>)]) -> Result<Files> {
        let mut out = Files::new();
        for (f, data) in version {
            let Some(rel) = below(&self.bind.canon, &f.path).filter(|rel| self.bind.names(rel)) else {
                bail!(crate::tr!("「{}」的这个版本没有放 {} 的位置", "This version of \"{}\" has no place for {}", game.name, f.path));
            };
            out.insert(rel.to_string(), data.clone());
        }
        Ok(out)
    }

    /// What the converted save is called here, for a format that needs a
    /// name: as the rule says, or like the save that is here (`own`) or was.
    fn name_here(&self, game: &GameEntry, own: &Files) -> Result<Option<String>> {
        let dir = dir_of(&game.key);
        let noted = || read_json::<Seen>(&dir.join(SEEN)).and_then(|s| s.name).or_else(|| read_json::<Note>(&dir.join(NOTE))?.name);
        let name = self.own_name.map(str::to_string).or_else(|| save_name(self.own, own)).or_else(noted);
        if self.own.needs_file() && name.is_none() {
            bail!(crate::tr!(
                "这台设备上还没有「{}」的存档，不知道存档文件该叫什么。先开一次游戏存个档",
                "This device has no save of \"{}\" yet to name the converted one after. Start the game and save once first",
                game.name
            ));
        }
        Ok(name)
    }
}

/// The contents of the saves here that can be read.
fn readable(saves: &BTreeMap<String, LocalFile>) -> Files {
    saves.iter().filter_map(|(rel, f)| Some((rel.clone(), std::fs::read(&f.abs).ok()?))).collect()
}

/// A file on its way to the line.
struct Converted {
    rel: String,
    data: Vec<u8>,
    /// As the version it is taken from has it.
    mtime: Option<i64>,
}

/// `parts` in `format`, as far as it has a place for them: converted back
/// and compared first.
fn encode(format: &dyn convert::Codec, parts: &Files, name: Option<&str>) -> Result<Files> {
    let files = format.encode(parts, name)?.files;
    let out: HashSet<String> = format.leaves_out(parts).into_iter().collect();
    let mut want = parts.clone();
    want.retain(|p, _| !out.contains(p));
    if format.decode(&files)? != want {
        bail!(crate::tr!("转换后的存档读回来不一样", "The converted saves read back differently"));
    }
    Ok(files)
}

/// What one file of a save holds. None when that can't be told, or it is
/// nothing.
fn parts_of(format: &dyn convert::Codec, rel: &str, data: &[u8]) -> Option<Files> {
    format.decode(&Files::from([(rel.to_string(), data.to_vec())])).ok().filter(|p| !p.is_empty())
}

/// Erased memory, or a file that is empty.
fn blank(data: &[u8]) -> bool {
    data.iter().all(|b| *b == 0) || data.iter().all(|b| *b == 0xff)
}

/// Whether a file in the folder is no part of the save: one by another
/// name, or the memory a game never used.
fn holds_nothing(format: &dyn convert::Codec, rel: &str, data: &[u8]) -> bool {
    format.skips(rel) || (format.needs_file() && blank(data))
}

/// The file a save is named after, in a format that needs a name: the one
/// that holds something, else one the game made and never used.
fn save_name(format: &dyn convert::Codec, files: &Files) -> Option<String> {
    let mut named: Vec<(&String, &Vec<u8>)> = files.iter().filter(|(rel, _)| format.needs_file() && !format.skips(rel)).collect();
    named.sort_by_key(|(_, data)| blank(data));
    named.first().map(|(rel, _)| rel.to_string())
}

fn not_ready() -> String {
    crate::tr!(
        "和另一个版本同步要转换存档，得先连上云端和那边的存档对照一次。连上以后再同步",
        "Syncing with another version converts the saves, and they have to be compared with the ones in the cloud first. Sync again once the cloud can be reached"
    )
}

// --------------------------------------------------------------- what is kept

const NOTE: &str = "line.json";
const SEEN: &str = "seen.json";

/// What is kept of the line for a game, in [`dir_of`]. The files are beside
/// it, named by their content.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Note {
    /// The binding it belongs to.
    codec: Codec,
    canon: String,
    /// Another one whenever this is written: [`Seen`] goes with it.
    stamp: String,
    /// The versions at hand. The first is the one the saves here came from;
    /// for a game that hasn't synced on the line yet, the newest.
    versions: Vec<Version>,
    /// The one being written here. When that was cut short, the saves here
    /// are part of it.
    #[serde(skip_serializing_if = "Option::is_none")]
    coming: Option<Version>,
    /// The save's file here, for a format that needs a name.
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
}

/// The files of a version of the line that the binding names.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Version {
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    files: Vec<FileEntry>,
}

/// What the saves here were reported as last: the same as long as they are
/// what they were.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Seen {
    /// [`Note::stamp`].
    on: String,
    /// The saves here ([`mark_of`]).
    own: String,
    files: Vec<FileEntry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
}

/// A version at hand, read.
struct Known<'a> {
    entries: &'a [FileEntry],
    files: Files,
    parts: Files,
    canon: &'a str,
}

impl<'a> Known<'a> {
    /// None when its files aren't all there as they were.
    fn read(dir: &Path, way: &'a Way, entries: &'a [FileEntry]) -> Option<Known<'a>> {
        let canon = way.bind.canon.as_str();
        let files: Files = entries.iter().map(|f| Some((below(canon, &f.path)?.to_string(), content(dir, f)?))).collect::<Option<_>>()?;
        // A version that can't be read is like no other.
        let parts = way.line.decode(&files).unwrap_or_default();
        Some(Known { entries, files, parts, canon })
    }

    fn mtime(&self, rel: &str) -> Option<i64> {
        self.entries.iter().find(|f| below(self.canon, &f.path) == Some(rel)).map(|f| f.mtime)
    }
}

fn dir_of(key: &str) -> PathBuf {
    paths::data_dir().join("converted").join(key)
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

impl Note {
    /// What is kept for the binding of `way`. None when there is nothing, or
    /// what the saves here came from isn't there any more.
    fn read(dir: &Path, way: &Way) -> Option<Note> {
        let mut note: Note = read_json(&dir.join(NOTE))?;
        let there = |v: &Version| v.files.iter().all(|f| std::fs::metadata(dir.join(&f.hash)).is_ok_and(|m| m.len() == f.size));
        if note.codec != way.bind.codec || !note.canon.eq_ignore_ascii_case(&way.bind.canon) || !note.versions.first().is_none_or(there) {
            return None;
        }
        note.versions.retain(there);
        note.coming = note.coming.filter(there);
        Some(note)
    }

    /// Written under another stamp: what was reported before no longer holds.
    fn write(mut self, dir: &Path) -> Result<Note> {
        self.stamp = ulid::Ulid::new().to_string();
        self.put(dir)?;
        tidy(dir, &self);
        Ok(self)
    }

    fn put(&self, dir: &Path) -> Result<()> {
        util::atomic_write(&dir.join(NOTE), &serde_json::to_vec(self)?)
    }

    fn has(&self, id: &str) -> bool {
        self.versions.iter().any(|v| v.id.as_deref() == Some(id))
    }
}

/// The content of a file that is kept, when it still is what it says.
fn content(dir: &Path, f: &FileEntry) -> Option<Vec<u8>> {
    std::fs::read(dir.join(&f.hash)).ok().filter(|data| blake3::hash(data).to_hex().as_str() == f.hash)
}

/// Keep a file under the name of its content, which this returns.
fn keep(dir: &Path, data: &[u8]) -> Result<String> {
    let hash = blake3::hash(data).to_hex().to_string();
    let path = dir.join(&hash);
    if std::fs::read(&path).is_ok_and(|d| d == data) {
        in_use(&path);
    } else {
        util::atomic_write(&path, data)?;
    }
    Ok(hash)
}

/// Not one to tidy away: a sync may be reading it.
fn in_use(path: &Path) {
    if let Ok(f) = std::fs::OpenOptions::new().write(true).open(path) {
        let _ = f.set_modified(SystemTime::now());
    }
}

/// Remove the files that no version at hand has and nothing read for a day.
fn tidy(dir: &Path, note: &Note) {
    let seen: Option<Seen> = read_json(&dir.join(SEEN));
    let files = note.versions.iter().chain(&note.coming).flat_map(|v| &v.files).chain(seen.iter().flat_map(|s| &s.files));
    let wanted: HashSet<&str> = files.map(|f| f.hash.as_str()).chain([NOTE, SEEN]).collect();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let age = e.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok());
        if !wanted.contains(e.file_name().to_string_lossy().as_ref()) && age.is_some_and(|age| age > Duration::from_secs(24 * 3600)) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Forget what is kept for a game that was removed.
pub(crate) fn forget(key: &str) {
    let _ = std::fs::remove_dir_all(dir_of(key));
}

/// Whether the saves of `game` can be compared with its line: they are the
/// line's as they are, or what they came from is at hand ([`seed`]). Until
/// then no version is made of them ([`crate::sync`] asks).
pub(crate) fn ready(game: &GameEntry) -> bool {
    check_ready(game).is_ok()
}

/// [`ready`], or an error that says what to do.
pub(crate) fn check_ready(game: &GameEntry) -> Result<()> {
    match Way::of(game)? {
        Some(way) if Note::read(&dir_of(&game.key), &way).is_none() => bail!(not_ready()),
        _ => Ok(()),
    }
}

/// Whether the saves of `game` are converted into one save by whatever name
/// it has here: no file of the line is a file here.
pub(crate) fn is_one_save(game: &GameEntry) -> bool {
    Way::of(game).is_ok_and(|way| way.is_some_and(|w| w.own.needs_file()))
}

/// The files here that the game writes and its converted saves are made
/// from. None for a game whose saves go to the line as they are.
pub(crate) fn sources(game: &GameEntry) -> Option<Vec<LocalFile>> {
    let way = Way::of(game).ok()??;
    Some(way.saves(snapshot::scan_own(game).ok()?.0).into_values().collect())
}

/// Those of [`sources`] that a version of the line made now has all of. The
/// others hold something the line has no place for, which no version keeps.
pub(crate) fn kept_whole(game: &GameEntry) -> Option<Vec<LocalFile>> {
    let way = Way::of(game).ok()??;
    let whole = |rel: &str, f: &LocalFile| {
        let Ok(data) = std::fs::read(&f.abs) else { return false };
        holds_nothing(way.own, rel, &data) || parts_of(way.own, rel, &data).is_some_and(|parts| way.line.leaves_out(&parts).is_empty())
    };
    let saves = way.saves(snapshot::scan_own(game).ok()?.0);
    Some(saves.into_iter().filter(|(rel, f)| whole(rel, f)).map(|(_, f)| f).collect())
}

// --------------------------------------------------------------- from the line

/// Have the versions at hand that the saves here are compared with: the one
/// this device is at, and before its first sync on the line the newest ones,
/// the newest that was converted (what the user brought over by hand most
/// likely is what is here) and those in `also`. What isn't kept yet is
/// fetched, once. Returns whether there is more at hand than before: the
/// saves have to be scanned again.
///
/// One that can't be fetched while nobody can tell whether its pack is gone
/// is left for the next time: until then there is one less to compare with.
/// After the first sync there is no next time, so that is an error then.
pub(crate) fn seed(cloud: &Cloud, game: &GameEntry, place: &Place, view: &LineView, also: &[String]) -> Result<bool> {
    let Some(way) = Way::of(game)? else { return Ok(false) };
    let note = Note::read(&dir_of(&game.key), &way);
    let at = state::game(&game.key).last_synced_id;
    let once = at.is_some();
    let want: Vec<String> = match (at, &note) {
        (Some(_), Some(_)) => return Ok(false),
        (Some(id), None) if view.get(&id).is_some() => vec![id],
        _ => {
            let usable = view.usable();
            let mut heads: Vec<String> = usable.head_entries().map(|h| h.id.clone()).collect();
            heads.reverse();
            let by_hand = usable.snapshots.iter().rev().find(|s| s.origin.as_ref().is_some_and(|o| is_conversion(&o.how)));
            let also = also.iter().filter(|id| usable.get(id).is_some()).cloned();
            let mut out: Vec<String> = Vec::new();
            for id in heads.into_iter().chain(by_hand.map(|s| s.id.clone())).chain(also) {
                if !out.contains(&id) {
                    out.push(id);
                }
            }
            out.truncate(KEPT);
            out
        }
    };
    if note.as_ref().is_some_and(|n| want.iter().all(|id| n.has(id))) {
        return Ok(false);
    }
    put_first(cloud, game, &way, note, (place, view), &want, once)?;
    Ok(true)
}

/// The saves here go on top of the version `id` of the line from here on,
/// whatever they came from. Returns whether they have to be scanned again.
pub(crate) fn onto(cloud: &Cloud, game: &GameEntry, place: &Place, view: &LineView, id: &str) -> Result<bool> {
    let Some(way) = Way::of(game)? else { return Ok(false) };
    let note = Note::read(&dir_of(&game.key), &way);
    if note.as_ref().and_then(|n| n.versions.first()).is_some_and(|v| v.id.as_deref() == Some(id)) {
        return Ok(false);
    }
    put_first(cloud, game, &way, note, (place, view), &[id.to_string()], true)?;
    Ok(true)
}

/// `needed`: each of `ids` has to be at hand, or that it is gone known.
fn put_first(cloud: &Cloud, game: &GameEntry, way: &Way, note: Option<Note>, (place, view): (&Place, &LineView), ids: &[String], needed: bool) -> Result<()> {
    let dir = dir_of(&game.key);
    let mut versions: Vec<Version> = Vec::new();
    for id in ids {
        let kept = note.as_ref().and_then(|n| n.versions.iter().find(|v| v.id.as_deref() == Some(id)));
        versions.push(match kept {
            Some(v) => v.clone(),
            None => match fetch(cloud, game, place, view, id, &dir) {
                Err(e) if !needed && packs::missing_pack(&e).is_some() => {
                    log(format!("{}: compares its saves without {id} for now: {e:#}", game.key));
                    continue;
                }
                fetched => fetched?,
            },
        });
    }
    // A sync that ended meanwhile knows better what the saves here are.
    if Note::read(&dir, way).map(|n| n.stamp) != note.as_ref().map(|n| n.stamp.clone()) {
        return Ok(());
    }
    let seen: Option<Seen> = read_json(&dir.join(SEEN));
    let name = note.as_ref().and_then(|n| n.name.clone()).or_else(|| seen.as_ref()?.name.clone());
    // What the saves here were reported as: their files are used on.
    let reported = seen.filter(|s| note.as_ref().is_some_and(|n| n.stamp == s.on)).map(|s| Version { id: None, files: s.files });
    let note = note.unwrap_or_default();
    for v in reported.into_iter().chain(note.versions) {
        if !versions.iter().any(|x| x.files == v.files) {
            versions.push(v);
        }
    }
    versions.truncate(KEPT);
    let note = Note { codec: way.bind.codec.clone(), canon: way.bind.canon.clone(), stamp: String::new(), versions, coming: note.coming, name };
    note.write(&dir).map(drop)
}

/// The files of the version `id` of the line that this version holds. One
/// that misses a pack has none to compare with, and that is noted for good:
/// it has to be certain.
fn fetch(cloud: &Cloud, game: &GameEntry, place: &Place, view: &LineView, id: &str, dir: &Path) -> Result<Version> {
    let manifest = saves::manifest(cloud.files(), place, view, id)?;
    let held = crate::join::held(game, &SnapshotMeta::of(&manifest, &game.key, None).files);
    let only: Vec<String> = held.iter().filter(|f| content(dir, f).is_none()).map(|f| f.path.clone()).collect();
    let work = paths::staging_dir().join(format!("convert-{}", ulid::Ulid::new()));
    let got = (|| -> Result<Vec<FileEntry>> {
        let files = work.join("files");
        if !only.is_empty() {
            cloud.fetch(cloud.files(), place, view, &manifest, Some(&only), &files, &work.join("packs"))?;
        }
        let mut out = Vec::with_capacity(held.len());
        for f in held {
            let hash = match only.contains(&f.path) {
                true => keep(dir, &std::fs::read(snapshot::resolve_in(&files, &f.path)?)?)?,
                false => f.hash.clone(),
            };
            out.push(FileEntry { hash, ..f });
        }
        Ok(out)
    })();
    let _ = std::fs::remove_dir_all(&work);
    let files = match got {
        Ok(files) => {
            log(format!("{}: compares its saves with {id} ({} file(s) fetched)", game.key, only.len()));
            files
        }
        Err(e) if packs::gone_pack(&e).is_some() => {
            log(format!("{}: {id} can't be fetched to compare with: {e:#}", game.key));
            Vec::new()
        }
        Err(e) => return Err(e),
    };
    Ok(Version { id: Some(id.to_string()), files })
}

/// Whether [`crate::cloud::v2::Origin::how`] says that a cross-platform rule
/// converted the version: on a PC ([`crate::transfer::how`]), or for a Switch
/// ([`crate::nxlan`]), which names the rule.
fn is_conversion(how: &str) -> bool {
    how.strip_prefix("convert:").is_some_and(|by| by == "rule" || crosssaves::by_id(by).is_some())
}

// --------------------------------------------------------------- once by hand

/// The user converted saves by hand between two versions of a game (their
/// keys, and the platforms whose files the saves were and became): the two
/// may sync from here on ([`by_hand`]). Noted on this device, and on the
/// game's card for the others.
pub(crate) fn done_by_hand(ctx: &Ctx, (a, from): (&str, &str), (b, to): (&str, &str)) {
    for (key, with) in [(a, to), (b, from)] {
        if !installs::is_outside(key) && ctx.cfg.game(key).is_some_and(|g| savelib::save_scope(g) != with) {
            remember(key, with);
        }
    }
    if let Err(e) = ctx.cloud().and_then(|cloud| cloud.note_by_hand(&[b, a], from, to)) {
        // This device knows it; the card learns it when the two are turned on.
        log(format!("{b}: could not note on its card that its saves were converted: {e:#}"));
    }
}

fn remember(key: &str, with: &str) {
    let noted = state::update_game(key, |g| {
        if !g.by_hand.iter().any(|s| s == with) {
            g.by_hand.push(with.to_string());
        }
    });
    if let Err(e) = noted {
        log(format!("{key}: could not note that its saves were converted: {e:#}"));
    }
}

/// Whether the user has converted saves of `game` between the platforms `a`
/// and `b` (save scopes) by hand: as this device remembers it, or the game's
/// card says. Conversions from before 1.2, and those a Switch asked for, are
/// only in the history of the line they went to: the newest versions of
/// `lines` are looked at then (one listing each), until one is found.
pub(crate) fn by_hand(cloud: &Cloud, game: &GameEntry, lines: &[&LineSpot], (a, b): (&str, &str)) -> Result<bool> {
    let own = savelib::save_scope(game);
    let with = [a, b].into_iter().find(|s| *s != own).filter(|_| own == a || own == b);
    let known = |with: &str| state::game(&game.key).by_hand.iter().any(|s| s == with);
    if with.is_some_and(known) || cloud.converted_by_hand(&game.key, a, b)? {
        return Ok(true);
    }
    for at in lines {
        let here = upgrade::scope_of_format(&at.line.format);
        for made in cloud.peek(&at.place)?.snapshots.iter().filter_map(|s| s.origin.as_ref()).filter(|o| is_conversion(&o.how)) {
            let there = cloud.line_format(&made.game, &made.line)?;
            let between = (here, there.as_deref().and_then(upgrade::scope_of_format));
            if between == (Some(a), Some(b)) || between == (Some(b), Some(a)) {
                if let Some(with) = with {
                    remember(&game.key, with);
                }
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Whether the saves of `game` here can be converted the way its binding
/// says: an error says why not. Nothing is written or noted, and there need
/// be nothing to compare them with yet.
pub(crate) fn try_out(game: &GameEntry) -> Result<()> {
    let Some(way) = Way::of(game)? else { return Ok(()) };
    let mut own = Files::new();
    for (rel, f) in way.saves(snapshot::scan_own(game)?.0) {
        own.insert(rel, std::fs::read(&f.abs).with_context(|| crate::tr!("无法读取 {}", "Can't read {}", f.abs.display()))?);
    }
    if own.values().all(|data| blank(data)) {
        return Ok(());
    }
    let parts = way.own.decode(&own)?;
    if way.line.leaves_out(&parts).len() < parts.len() {
        // By any name: only what is in it counts here.
        encode(way.line, &parts, way.line_name.or(Some("save.bin")))?;
    }
    Ok(())
}

// ------------------------------------------------------------ outside a sync

/// The files `version` (of the line) as a version like `game` keeps them, by
/// their paths among its own files: a save that goes to someone else
/// ([`crate::share`]). The game shares the line through its rule
/// ([`crate::join::by_rule`]), converted or not; what is another platform's
/// stays out.
pub(crate) fn as_own(game: &GameEntry, version: Vec<(FileEntry, Vec<u8>)>) -> Result<Vec<(String, Vec<u8>)>> {
    let here = |f: &FileEntry| bind::to_local(&game.bind, &f.path);
    let Some(way) = Way::of(game)? else {
        return Ok(version.into_iter().filter_map(|(f, data)| Some((here(&f)?, data))).collect());
    };
    let version: Vec<(FileEntry, Vec<u8>)> = version.into_iter().filter(|(f, _)| here(f).is_some()).collect();
    let parts = way.line.decode(&way.given(game, &version)?)?;
    let name = way.name_here(game, &readable(&way.saves(snapshot::scan_own(game)?.0)))?;
    let local = &way.bind.local;
    Ok(encode(way.own, &parts, name.as_deref())?.into_iter().map(|(rel, data)| (format!("{local}/{rel}"), data)).collect())
}

/// The other way round: files a version like `game` keeps (`own`, by their
/// paths among its own files) as the line holds them.
pub(crate) fn as_line(game: &GameEntry, own: Vec<(String, Vec<u8>)>) -> Result<Vec<(String, Vec<u8>)>> {
    let Some(way) = Way::of(game)? else {
        return Ok(own.into_iter().filter_map(|(path, data)| Some((bind::to_canon(&game.bind, &path)?, data))).collect());
    };
    let of_save = |rel: &str| crosssaves::matches(way.own_files, rel) && !way.own.skips(rel);
    let files: Files = own.into_iter().filter_map(|(path, data)| Some((below(&way.bind.local, &path).filter(|rel| of_save(rel))?.to_string(), data))).collect();
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let parts = way.own.decode(&files)?;
    let dir = dir_of(&game.key);
    let note = Note::read(&dir, &way);
    let known = || note.iter().flat_map(|n| &n.versions).filter_map(|v| Known::read(&dir, &way, &v.files)).find_map(|k| save_name(way.line, &k.files));
    let name = way.line_name.map(str::to_string).or_else(known);
    if way.line.needs_file() && name.is_none() {
        bail!(not_ready());
    }
    let canon = &way.bind.canon;
    Ok(encode(way.line, &parts, name.as_deref())?.into_iter().map(|(rel, data)| (format!("{canon}/{rel}"), data)).collect())
}

// ------------------------------------------------------------------- scanning

/// The saves here are what they were: names and contents.
fn mark_of(own: &Files) -> String {
    let lines: Vec<String> = own.iter().map(|(rel, data)| format!("{}\0{}", rel.to_lowercase(), blake3::hash(data).to_hex())).collect();
    blake3::hash(lines.join("\n").as_bytes()).to_hex().to_string()
}

/// The saves of `game` as its line holds them, from its own files (`files`,
/// a scan of them, which couldn't read what is in `unread`). None when they
/// hold no progress the line has a place for. Their contents are kept in
/// [`dir_of`] while a sync reads them. While there is nothing to compare
/// them with ([`ready`]) they are the files here, in the line's folder.
pub(crate) fn scan(game: &GameEntry, files: Vec<LocalFile>, unread: &[PathBuf]) -> Result<Vec<LocalFile>> {
    let Some(way) = Way::of(game)? else { return Ok(files) };
    if let Some(p) = unread.first().filter(|_| way.own.needs_file()) {
        // Part of one save isn't that save.
        bail!(crate::tr!("无法读取 {}", "Can't read {}", p.display()));
    }
    let saves = way.saves(files);
    let mut own = Files::new();
    for (rel, f) in &saves {
        own.insert(rel.clone(), std::fs::read(&f.abs).with_context(|| crate::tr!("无法读取 {}", "Can't read {}", f.abs.display()))?);
    }
    if own.values().all(|data| blank(data)) {
        return Ok(Vec::new());
    }
    let dir = dir_of(&game.key);
    let as_they_are = || saves.iter().map(|(rel, f)| LocalFile { logical: format!("{}/{rel}", way.bind.canon), ..f.clone() }).collect();
    let Some(mut note) = Note::read(&dir, &way) else { return Ok(as_they_are()) };
    let seen = read_json::<Seen>(&dir.join(SEEN)).filter(|s| s.on == note.stamp);
    let mark = mark_of(&own);
    if let Some(s) = seen.as_ref().filter(|s| s.own == mark && s.files.iter().all(|f| content(&dir, f).is_some())) {
        return Ok(report(&way, &dir, &s.files, &saves));
    }
    let broken = || {
        crate::tr!(
            "「{}」这台设备上的存档转换不了，没有同步，存档没有改动",
            "The saves of \"{}\" on this device can't be converted, so they weren't synced and were left as they were",
            game.name
        )
    };
    let parts = way.own.decode(&own).with_context(broken)?;
    if way.line.leaves_out(&parts).len() == parts.len() {
        return Ok(Vec::new());
    }
    // The versions to compare with: what the saves were last, the one they
    // came from, the one a write was cut short of, the others.
    let before = seen.as_ref().and_then(|s| Known::read(&dir, &way, &s.files));
    let base = note.versions.first().map(|v| Known::read(&dir, &way, &v.files));
    if matches!(base, Some(None)) {
        // Damaged: the next sync fetches it again.
        let _ = std::fs::remove_file(dir.join(NOTE));
        return Ok(as_they_are());
    }
    let base = base.flatten();
    let others = note.coming.iter().chain(note.versions.iter().skip(1));
    let others: Vec<Known> = others.filter_map(|v| Known::read(&dir, &way, &v.files)).collect();
    let known: Vec<&Known> = before.iter().chain(&base).chain(&others).collect();
    let files: Vec<FileEntry> = match known.iter().find(|k| way.same_progress(&parts, &k.parts)) {
        Some(k) => k.entries.to_vec(),
        None => {
            let name = way.line_name.map(str::to_string).or_else(|| known.iter().find_map(|k| save_name(way.line, &k.files)));
            if way.line.needs_file() && name.is_none() {
                bail!(crate::tr!(
                    "云端还没有「{}」另一个版本的存档，不知道转换后的文件该叫什么。先在那个版本里存一次档，再同步它",
                    "The cloud has no save of the other version of \"{}\" yet to name the converted one after. Save in that version and sync it first",
                    game.name
                ));
            }
            let newest = saves.values().map(|f| f.mtime).max().unwrap_or(0);
            let mut out = Vec::new();
            for c in way.to_line(&parts, base.as_ref(), &known, name.as_deref()).with_context(broken)? {
                let path = format!("{}/{}", way.bind.canon, c.rel);
                out.push(FileEntry { path, size: c.data.len() as u64, hash: keep(&dir, &c.data)?, mtime: c.mtime.unwrap_or(newest) });
            }
            out
        }
    };
    // It was written here whole, though nothing said so any more.
    if let Some(v) = note.coming.take_if(|v| v.files == files) {
        note.versions = vec![v];
        note = note.write(&dir)?;
    }
    let seen = Seen { on: note.stamp, own: mark, files: files.clone(), name: save_name(way.own, &own) };
    if let Err(e) = util::atomic_write(&dir.join(SEEN), &serde_json::to_vec(&seen)?) {
        // Worked out again by the next scan.
        log(format!("{}: noting its converted saves failed: {e:#}", game.key));
    }
    Ok(report(&way, &dir, &files, &saves))
}

/// The line's files `files` as saves found here: their contents are the ones
/// kept, and one that has its name here too is as old as that file.
fn report(way: &Way, dir: &Path, files: &[FileEntry], saves: &BTreeMap<String, LocalFile>) -> Vec<LocalFile> {
    let here = |f: &FileEntry| {
        let rel = below(&way.bind.canon, &f.path)?;
        saves.iter().find(|(own, _)| own.eq_ignore_ascii_case(rel)).map(|(_, s)| s.mtime)
    };
    let found = |f: &FileEntry| {
        let abs = dir.join(&f.hash);
        in_use(&abs);
        LocalFile { logical: f.path.clone(), abs, size: f.size, mtime: here(f).unwrap_or(f.mtime) }
    };
    files.iter().map(found).collect()
}

// -------------------------------------------------------------------- writing

/// A version of the line as files of this version ([`plan`]), for
/// [`snapshot`] to write.
pub(crate) struct Plan {
    /// The files: the names they have here, in the line's folder.
    pub files: Vec<FileEntry>,
    /// Where each goes: its path among this version's own files.
    pub own: Vec<String>,
    /// What is in each, by its path in `files`.
    pub data: BTreeMap<String, Vec<u8>>,
    /// The saves here the version stands in for, named like `files`. Not
    /// those it has no place for: they stay.
    pub current: Vec<LocalFile>,
    /// The save's file, for a format that needs a name.
    name: Option<String>,
}

impl Plan {
    /// The files among `version` that are not among the saves here when the
    /// files `skipped` (by their path in [`Plan::files`]) weren't written:
    /// those, and what this version has no place for in a folder none of
    /// whose files were. None for a save that is one whatever its name.
    pub(crate) fn left_out(&self, version: &[(FileEntry, Vec<u8>)], skipped: &[String]) -> Vec<String> {
        let folder = |path: &str| path.rsplit_once('/').map(|(dir, _)| dir.to_lowercase()).unwrap_or_default();
        let out: HashSet<String> = skipped.iter().map(|p| p.to_lowercase()).collect();
        let (gone, there): (Vec<&FileEntry>, Vec<&FileEntry>) = self.files.iter().partition(|f| out.contains(&f.path.to_lowercase()));
        let there: HashSet<String> = there.iter().map(|f| folder(&f.path)).collect();
        let gone: HashSet<String> = gone.iter().map(|f| folder(&f.path)).filter(|dir| !there.contains(dir)).collect();
        let paths = version.iter().map(|(f, _)| &f.path);
        paths.filter(|p| out.contains(&p.to_lowercase()) || gone.contains(&folder(p))).cloned().collect()
    }
}

/// What to write here for a version of the line (`version`: its files this
/// version holds, with their contents). `files`: the game's own files now,
/// which are used where they hold the same.
pub(crate) fn plan(game: &GameEntry, version: &[(FileEntry, Vec<u8>)], files: Vec<LocalFile>) -> Result<Plan> {
    let Some(way) = Way::of(game)? else { bail!("{} doesn't convert its saves", game.key) };
    let canon = way.bind.canon.as_str();
    let parts = way.line.decode(&way.given(game, version)?)?;
    let saves = way.saves(files);
    // One that can't be read is replaced like any other.
    let own = readable(&saves);
    let name = way.name_here(game, &own)?;
    let converted = way.over(&parts, &own, name.as_deref())?;
    let newest = version.iter().map(|(f, _)| f.mtime).max().unwrap_or(0);
    let mut out = Plan { files: Vec::new(), own: Vec::new(), data: BTreeMap::new(), current: Vec::new(), name };
    for (rel, data) in &converted {
        let here = own.iter().find(|(at, _)| at.eq_ignore_ascii_case(rel));
        let rel = here.map_or(rel, |(at, _)| at);
        let holds = parts_of(way.own, rel, data);
        let data = here.map(|(_, d)| d).filter(|d| *d == data || (holds.is_some() && parts_of(way.own, rel, d) == holds)).unwrap_or(data);
        let same = version.iter().find(|(f, _)| below(canon, &f.path).is_some_and(|at| at.eq_ignore_ascii_case(rel)));
        let path = format!("{canon}/{rel}");
        out.files.push(FileEntry {
            path: path.clone(),
            size: data.len() as u64,
            hash: blake3::hash(data).to_hex().to_string(),
            mtime: same.map_or(newest, |(f, _)| f.mtime),
        });
        out.own.push(format!("{}/{rel}", way.bind.local));
        out.data.insert(path, data.clone());
    }
    // What is here that the line has no place for, unless what it belongs to
    // isn't in the version (a farm that was deleted).
    let held: BTreeMap<&String, Files> = own.iter().filter_map(|(rel, data)| Some((rel, parts_of(way.own, rel, data)?))).collect();
    let all: Files = held.values().flatten().map(|(p, data)| (p.clone(), data.clone())).collect();
    let only_here: HashSet<String> = way.line.leaves_out(&all).into_iter().collect();
    let stays = |rel: &String| {
        let none_of_it = match held.get(rel) {
            Some(parts) => parts.keys().all(|p| only_here.contains(p)),
            None => own.get(rel).is_some_and(|data| holds_nothing(way.own, rel, data)),
        };
        none_of_it
            && !converted.keys().any(|k| k.eq_ignore_ascii_case(rel))
            && rel.rsplit_once('/').is_none_or(|(folder, _)| converted.keys().any(|k| bind::is_within(folder, k)))
    };
    out.current = saves.into_iter().filter(|(rel, _)| !stays(rel)).map(|(rel, f)| LocalFile { logical: format!("{canon}/{rel}"), ..f }).collect();
    Ok(out)
}

/// A version of the line is being written here ([`begin`]).
pub(crate) struct Begun {
    dir: PathBuf,
    before: Option<Note>,
    now: Note,
}

/// Note `version` as the one about to be written as `plan` says: whatever
/// happens meanwhile, the saves here can be told afterwards.
pub(crate) fn begin(game: &GameEntry, version: &[(FileEntry, Vec<u8>)], plan: &Plan) -> Result<Begun> {
    let Some(way) = Way::of(game)? else { bail!("{} doesn't convert its saves", game.key) };
    let dir = dir_of(&game.key);
    let mut files = Vec::with_capacity(version.len());
    for (f, data) in version {
        files.push(FileEntry { hash: keep(&dir, data)?, size: data.len() as u64, ..f.clone() });
    }
    let before = Note::read(&dir, &way);
    let mut now = before.clone().unwrap_or_else(|| Note { codec: way.bind.codec.clone(), canon: way.bind.canon.clone(), ..Note::default() });
    now.coming = Some(Version { id: None, files });
    now.name = plan.name.clone().or(now.name);
    Ok(Begun { before, now: now.write(&dir)?, dir })
}

impl Begun {
    /// It is written: the saves here are that version.
    pub(crate) fn done(self) {
        let Begun { dir, mut now, .. } = self;
        now.versions = now.coming.take().into_iter().collect();
        if let Err(e) = now.write(&dir) {
            // The next scan finds it out.
            log(format!("noting what was written failed ({}): {e:#}", dir.display()));
        }
    }

    /// Nothing was written: what was noted before holds on.
    pub(crate) fn undo(self) {
        let back = match &self.before {
            Some(note) => note.put(&self.dir),
            None => std::fs::remove_file(self.dir.join(NOTE)).map_err(Into::into),
        };
        if let Err(e) = back {
            log(format!("taking back what was noted failed ({}): {e:#}", self.dir.display()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A version `own` of an N64 game on the recompilation's line.
    fn on_the_recompilations_line(own: &str, own_files: &'static str) -> Way {
        let formats = Codec::Convert { line: "n64-recomp".into(), own: own.into() };
        Way {
            bind: Bind { canon: "data/Game/saves".into(), local: "install/saves".into(), codec: formats, ..Default::default() },
            line: convert::codec("n64-recomp").unwrap(),
            own: convert::codec(own).unwrap(),
            own_files,
            line_name: None,
            own_name: None,
        }
    }

    fn cartridge_and_pak(flash: u8, pak: u8) -> Files {
        Files::from([("flash".to_string(), vec![flash; 0x20000]), ("mpk1".to_string(), vec![pak; 0x8000])])
    }

    /// The line has no place for a Controller Pak. It stays here: in the one
    /// file RetroArch has for everything, or in the file it has of its own.
    #[test]
    fn what_the_line_has_no_place_for_stays() {
        let mut version = cartridge_and_pak(3, 4);
        version.remove("mpk1");
        let retroarch = on_the_recompilations_line("n64-retroarch", "*.srm");
        let here = retroarch.own.encode(&cartridge_and_pak(1, 2), Some("Game.srm")).unwrap().files;
        let out = retroarch.over(&version, &here, Some("Game.srm")).unwrap();
        assert_eq!(retroarch.own.decode(&out).unwrap(), cartridge_and_pak(3, 2));
        // Nothing here yet, or another file: the version as it is.
        for here in [Files::new(), Files::from([("Other.srm".to_string(), here["Game.srm"].clone())])] {
            let out = retroarch.over(&version, &here, Some("Game.srm")).unwrap();
            assert_eq!(retroarch.own.decode(&out).unwrap(), version);
        }

        let project64 = on_the_recompilations_line("n64-emulator", "GAME.*");
        let here = project64.own.encode(&cartridge_and_pak(1, 2), Some("GAME")).unwrap().files;
        assert_eq!(here.len(), 2);
        let out = project64.over(&version, &here, Some("GAME")).unwrap();
        assert_eq!(out.keys().collect::<Vec<_>>(), ["GAME.fla"], "the Pak's file isn't written");
    }
}
