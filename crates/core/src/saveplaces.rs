//! The folders on this device a game's saves are in, as the game's page
//! shows them: real folders to open, with what a scan finds in each, not
//! the patterns they come from. And another folder in the place of one of
//! them ([`change`]), for when the saves are somewhere else.
//!
//! Nothing here is worked out anew at a sync: what the user picks is
//! written into the game's own save locations ([`GameEntry::saves`], this
//! device's alone), and when the folder stands for the one before, into
//! [`GameEntry::folders_here`] ([`crate::placement`]).

use crate::bind::{self, Bind};
use crate::config::{self, GameEntry};
use crate::snapshot::{self, LocalFile};
use crate::util::{norm_path, same_path};
use crate::{adapters, emulators, games, logger, placement, spec, state, sync, wgs};
use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use ts_rs::TS;

/// A folder here that holds saves of a game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SaveFolder {
    pub path: String,
    /// It is there. One that isn't is listed when the user wrote it, or
    /// when saves of the version this device is at belong in it.
    pub exists: bool,
    /// The save files a scan finds in it.
    pub files: usize,
    pub size: u64,
}

/// Why a game's save folders aren't the user's to change here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum FixedBy {
    /// The emulator's own settings say where.
    Emulator,
    /// The Xbox app's containers.
    Xbox,
    /// It shares another version's saves, folder by folder ([`GameEntry::bind`]).
    Shared,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SaveFolders {
    /// Those with the most files first.
    pub folders: Vec<SaveFolder>,
    pub fixed_by: Option<FixedBy>,
    /// The folders are the user's own list, and there are locations from a
    /// rule or Ludusavi's database to go back to ([`reset`]).
    pub can_reset: bool,
}

/// A game's save locations before a change here, to take it back ([`put_back`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PlacesBefore {
    pub saves: Vec<String>,
    pub exclude: Vec<String>,
    pub folders_here: Vec<Bind>,
}

impl PlacesBefore {
    fn of(game: &GameEntry) -> PlacesBefore {
        PlacesBefore { saves: game.saves.clone(), exclude: game.exclude.clone(), folders_here: game.folders_here.clone() }
    }
}

/// One save location: its pattern, and whether it comes from Ludusavi's
/// database (then it is no line of the game's list).
struct Place {
    pattern: String,
    by_ludusavi: bool,
}

/// A folder here with the save locations that start in it.
struct Group {
    /// As `root/path` among the game's own paths.
    logical: String,
    path: PathBuf,
    /// Which of [`Table::places`] they are.
    places: Vec<usize>,
    /// What each looks for below the folder.
    tails: Vec<String>,
    /// Files Ludusavi found outside every location its database says: a
    /// pattern for each alone.
    loose: Vec<String>,
    files: usize,
    size: u64,
}

struct Table {
    places: Vec<Place>,
    groups: Vec<Group>,
    /// What a scan finds, by the game's own paths.
    files: Vec<LocalFile>,
}

/// The names of `logical` (`root/path`) after its root.
fn below_root(logical: &str) -> impl Iterator<Item = &str> {
    logical.split('/').skip(1)
}

/// Where the location `root` + `rest` starts here, and what it looks for
/// below that: a location that is one file starts in the folder it is in,
/// and one with wildcards among its folders (a folder for each account) in
/// the folder that holds all the files found there (`held`).
fn start_of(root: &str, rest: &str, roots: &BTreeMap<String, PathBuf>, held: &[String]) -> Option<(String, PathBuf, String)> {
    let parts: Vec<&str> = rest.split('/').filter(|c| !c.is_empty()).collect();
    let plain: Vec<&str> = snapshot::literal(rest).collect();
    let name = |dirs: &[&str]| std::iter::once(root).chain(dirs.iter().copied()).collect::<Vec<_>>().join("/");
    let at = |logical: &str| snapshot::resolve_folder(roots, logical);
    if plain.len() == parts.len() {
        let whole = name(&plain);
        let path = at(&whole)?;
        let Some((last, dirs)) = plain.split_last() else { return Some((whole, path, "**".into())) };
        if path.is_file() || (!path.is_dir() && last.contains('.')) {
            let folder = name(dirs);
            return at(&folder).map(|p| (folder, p, last.to_string()));
        }
        return Some((whole, path, "**".into()));
    }
    let after = &parts[plain.len()..];
    let start = name(&plain);
    if after.len() > 1 && after[0] != "**" {
        if let Some(folder) = placement::common_folder(held).filter(|f| bind::is_within(&start, f)) {
            return at(&folder).map(|p| (folder, p, after[after.len() - 1].to_string()));
        }
    }
    at(&start).map(|p| (start, p, after.join("/")))
}

fn table(game: &GameEntry) -> Table {
    let spec = spec::effective(game);
    // A scan that fails (the game's program isn't set, no Ludusavi) still
    // leaves the locations this device can tell.
    let (files, roots) = snapshot::scan_own(game).unwrap_or_else(|_| (Vec::new(), spec::resolve_roots(game, &spec).unwrap_or_default()));
    let mut places: Vec<Place> = spec.saves.iter().map(|p| Place { pattern: p.clone(), by_ludusavi: false }).collect();
    if spec.ludusavi_title.is_some() {
        places.extend(games::ludusavi_saves(game).unwrap_or_default().into_iter().map(|pattern| Place { pattern, by_ludusavi: true }));
    }
    // Each file goes to the location that starts deepest.
    let mut held: Vec<Vec<usize>> = vec![Vec::new(); places.len()];
    let mut loose: Vec<usize> = Vec::new();
    let depth: Vec<usize> =
        places.iter().map(|p| spec::split_pattern(&p.pattern).map(|(_, rest)| snapshot::literal(&rest).count()).unwrap_or_default()).collect();
    let in_place: Vec<Box<dyn Fn(&str) -> bool>> = places.iter().map(|p| snapshot::holder(&p.pattern)).collect();
    for (n, f) in files.iter().enumerate() {
        match (0..places.len()).filter(|&i| in_place[i](&f.logical)).max_by_key(|&i| (depth[i], std::cmp::Reverse(i))) {
            Some(i) => held[i].push(n),
            None => loose.push(n),
        }
    }
    let group = |logical: String, path: PathBuf| Group { logical, path, places: Vec::new(), tails: Vec::new(), loose: Vec::new(), files: 0, size: 0 };
    let mut groups: Vec<Group> = Vec::new();
    for (i, place) in places.iter().enumerate() {
        let Ok((root, rest)) = spec::split_pattern(&place.pattern) else { continue };
        let names: Vec<String> = held[i].iter().map(|&n| files[n].logical.clone()).collect();
        let Some((logical, path, tail)) = start_of(&root, &rest, &roots, &names) else { continue };
        let size = held[i].iter().map(|&n| files[n].size).sum::<u64>();
        // The same folder may be written under two roots (`{home}/AppData/Roaming`, `{appdata}`).
        let g = match groups.iter().position(|g| same_path(&g.path.to_string_lossy(), &path.to_string_lossy())) {
            Some(at) => &mut groups[at],
            None => {
                groups.push(group(logical, path));
                groups.last_mut().expect("just pushed")
            }
        };
        g.places.push(i);
        if !g.tails.contains(&tail) {
            g.tails.push(tail);
        }
        g.files += names.len();
        g.size += size;
    }
    // Folders above others first, so those below join them.
    loose.sort_by_key(|&n| files[n].logical.split('/').count());
    for n in loose {
        let f = &files[n];
        let (Some((folder, _)), Some(path)) = (f.logical.rsplit_once('/'), f.abs.parent()) else { continue };
        let at = match groups.iter().position(|g| bind::is_within(&g.logical, folder)) {
            Some(at) => at,
            None => {
                groups.push(group(folder.to_string(), path.to_path_buf()));
                groups.len() - 1
            }
        };
        let g = &mut groups[at];
        let root = f.logical.split('/').next().unwrap_or_default();
        let tail: Vec<String> = below_root(&f.logical).map(emulators::escape_glob).collect();
        g.tails.push(tail[below_root(&g.logical).count().min(tail.len())..].join("/"));
        g.loose.push(format!("{{{root}}}/{}", tail.join("/")));
        g.files += 1;
        g.size += f.size;
    }
    Table { places, groups: joined(groups), files }
}

/// `groups`, with those in a folder all of whose files are saves already
/// taken into that one: it is one folder to the user, and another one in
/// its place takes the place of all of it.
fn joined(mut groups: Vec<Group>) -> Vec<Group> {
    groups.sort_by_key(|g| g.logical.split('/').count());
    let mut out: Vec<Group> = Vec::new();
    for g in groups {
        match out.iter_mut().find(|o| o.tails.iter().any(|t| t == "**") && holds(&o.path, &g.path)) {
            Some(o) => {
                o.places.extend(g.places);
                o.loose.extend(g.loose);
                o.files += g.files;
                o.size += g.size;
            }
            None => out.push(g),
        }
    }
    // Back in the order of the list.
    out.sort_by_key(|g| g.places.iter().min().copied().unwrap_or(usize::MAX));
    out
}

impl Table {
    /// The folders to show. Rules and Ludusavi's database name more places
    /// than a game has here: those with saves, those the user wrote, and
    /// those the saves of the version this device is at belong in. With
    /// none of them, the ones that are there at all.
    fn shown(&self, game: &GameEntry) -> Vec<&Group> {
        // An emulator's game keeps its locations in the list too, some of
        // them folders the emulator hasn't made yet.
        let own = !game.saves.is_empty() && !by_emulator(game);
        let known: Vec<String> =
            if game.bind.is_empty() { sync::base_paths(&game.key).iter().map(|p| placement::to_here(&game.folders_here, p)).collect() } else { Vec::new() };
        let mut out: Vec<&Group> = self
            .groups
            .iter()
            .filter(|g| {
                g.files > 0
                    || (own && g.places.iter().any(|&i| !self.places[i].by_ludusavi))
                    || (!g.path.is_dir() && known.iter().any(|p| bind::is_within(&g.logical, p)))
            })
            .collect();
        if out.is_empty() {
            out = self.groups.iter().filter(|g| g.path.is_dir() && !too_broad(game, &g.path)).collect();
        }
        out.sort_by_key(|g| std::cmp::Reverse(g.files));
        out
    }
}

fn fixed_by(game: &GameEntry, files: &[LocalFile]) -> Option<FixedBy> {
    if bind::has_wgs(&game.bind) || !wgs::user_dirs(files.iter().map(|f| f.logical.as_str())).is_empty() {
        return Some(FixedBy::Xbox);
    }
    if !game.bind.is_empty() {
        return Some(FixedBy::Shared);
    }
    by_emulator(game).then_some(FixedBy::Emulator)
}

fn by_emulator(game: &GameEntry) -> bool {
    game.adapter.as_deref().and_then(adapters::find).is_some_and(|a| a.is_emulator())
}

/// The folders here `game`'s saves are in.
pub fn folders(game: &GameEntry) -> SaveFolders {
    let t = table(game);
    let folders =
        t.shown(game).into_iter().map(|g| SaveFolder { path: g.path.display().to_string(), exists: g.path.is_dir(), files: g.files, size: g.size }).collect();
    SaveFolders { folders, fixed_by: fixed_by(game, &t.files), can_reset: !game.saves.is_empty() && has_default(game) }
}

/// Something else than the user's list says where the saves are.
fn has_default(game: &GameEntry) -> bool {
    game.ludusavi_title.is_some() || game.adapter.as_deref().and_then(adapters::find).is_some_and(|a| !a.saves.is_empty())
}

/// `dir` holds `path`, or is it.
fn holds(dir: &Path, path: &Path) -> bool {
    Path::new(&norm_path(&path.to_string_lossy())).starts_with(norm_path(&dir.to_string_lossy()))
}

/// A folder that is no game's save folder: a whole drive, or one that holds
/// everybody's (the user's own folder, Documents, My Games, AppData).
fn too_broad(game: &GameEntry, dir: &Path) -> bool {
    let roots = spec::resolve_roots(game, &spec::effective(game)).unwrap_or_default();
    let here = spec::builtin_roots(None);
    let shared = ["home", "appdata", "localappdata", "documents", "xdgconfig", "xdgdata"];
    let mut all: Vec<PathBuf> = shared.iter().flat_map(|r| [roots.get(*r), here.get(*r)]).flatten().cloned().collect();
    for of in [&roots, &here] {
        all.extend(of.get("documents").map(|p| p.join("My Games")));
        all.extend(of.get("home").map(|p| p.join("Saved Games")));
        all.extend(of.get("localappdata").and_then(|p| p.parent()).map(|p| p.join("LocalLow")));
    }
    dir.parent().is_none() || all.iter().any(|p| holds(dir, p))
}

/// The folder `dir` as `root/path`, under the roots a scan of the game knows.
fn logical_of(game: &GameEntry, dir: &Path) -> String {
    let own = spec::SaveSpec { roots: game.roots.clone(), ..Default::default() };
    let roots = spec::resolve_roots(game, &own).unwrap_or_default();
    let is_root = roots.iter().find(|(_, p)| same_path(&p.to_string_lossy(), &dir.to_string_lossy()));
    is_root.map(|(name, _)| name.clone()).unwrap_or_else(|| spec::tokenize(dir, &roots))
}

/// The pattern of what `tail` says, in the folder `logical` (`root/path`).
fn pattern_in(logical: &str, tail: &str) -> String {
    let root = logical.split('/').next().unwrap_or_default();
    let names = below_root(logical).map(emulators::escape_glob).chain([tail.to_string()]);
    format!("{{{root}}}/{}", names.collect::<Vec<_>>().join("/"))
}

/// No file in `dir`, at any depth.
fn is_empty(dir: &Path) -> bool {
    !walkdir::WalkDir::new(dir).into_iter().flatten().any(|e| e.file_type().is_file())
}

/// The patterns for the saves in the folder `dir` (`logical`), in the place
/// of a folder where `tails` were looked for. Wildcards (`*.sav`) go along
/// when they find something in this one too, or nothing is in it yet.
/// Otherwise it is everything in it: the folder before may have been the
/// wrong one, and the names of single files say nothing about this one.
fn patterns_in(game: &GameEntry, dir: &Path, logical: &str, tails: &[String]) -> Result<Vec<String>> {
    let finds = |saves: &[String]| {
        let probe = GameEntry {
            saves: saves.to_vec(),
            exe: game.exe.clone(),
            install: game.install.clone(),
            steam: game.steam.clone(),
            roots: game.roots.clone(),
            ..GameEntry::default()
        };
        snapshot::scan_own(&probe).is_ok_and(|(files, _)| !files.is_empty())
    };
    let empty = is_empty(dir);
    // The game's program is in it: everything would be the whole game.
    let whole_game = game.exe.as_deref().is_some_and(|exe| holds(dir, exe));
    let same: Vec<String> = tails.iter().map(|t| pattern_in(logical, t)).collect();
    if (whole_game || tails.iter().any(|t| t.contains('*') && t != "**")) && !tails.iter().any(|t| t == "**") && (empty || finds(&same)) {
        return Ok(same);
    }
    if whole_game {
        bail!(crate::tr!(
            "这个文件夹里是整个游戏。请选里面放存档的文件夹；只同步其中几个文件，在「设置」的「存档位置」里写",
            "That folder holds the whole game. Choose the folder inside it that holds the saves; to sync only some of its files, write them under Save locations in Settings"
        ));
    }
    let all = vec![pattern_in(logical, "**")];
    if !empty && !finds(&all) {
        bail!(crate::tr!("读不了这个文件夹里的文件：{}", "Can't read the files in {}", dir.display()));
    }
    Ok(all)
}

/// The folder `dir` in the place of `from`, one of [`folders`] (`None`:
/// beside what the game has). The other folders stay. The saves in `dir`
/// are the same ones elsewhere when it has files of the version this device
/// is at under the same names, or none yet: then it stands for the line's
/// folder, and the version's paths stay as they are. Otherwise the folder
/// before was the wrong one, and what is in `dir` goes by its own path.
///
/// No file is moved or written. What the game had before; `None` when the
/// saves are in `dir` already.
pub fn change(key: &str, from: Option<&Path>, dir: &Path) -> Result<Option<PlacesBefore>> {
    if !dir.is_dir() {
        bail!(crate::tr!("找不到文件夹 {}", "The folder {} wasn't found", dir.display()));
    }
    let game = config::load()?.require_game(key)?.clone();
    let t = table(&game);
    if fixed_by(&game, &t.files).is_some() {
        bail!(crate::tr!("「{}」的存档位置不能在这里更换", "The save folder of \"{}\" can't be changed here", game.name));
    }
    if from.is_some_and(|f| same_path(&f.to_string_lossy(), &dir.to_string_lossy())) {
        return Ok(None);
    }
    if too_broad(&game, dir) {
        bail!(crate::tr!(
            "{} 里不只是这个游戏的文件。请选这个游戏放存档的文件夹",
            "{} holds more than this game's files. Choose the folder of this game's saves",
            dir.display()
        ));
    }
    let old = match from {
        Some(f) => match t.groups.iter().find(|g| same_path(&g.path.to_string_lossy(), &f.to_string_lossy())) {
            Some(g) => Some(g),
            None => bail!(crate::tr!("存档位置刚才变了，请再试一次", "The save folders changed just now. Try again")),
        },
        None => None,
    };
    let here = logical_of(&game, dir);
    let new = patterns_in(&game, dir, &here, old.map(|g| g.tails.as_slice()).unwrap_or_default())?;
    let mut next = game.clone();
    next.saves = spec::tidy_saves(listed(&game, &t, old, &new));
    placement::tidy(&mut next);
    if let Some(g) = old {
        let left_out = left_out_in(&game, &next, &g.logical, &here);
        next.exclude.extend(left_out);
    }
    if let Some(b) = old.and_then(|g| stands_for(&game, &next, g, dir, &here)) {
        next.folders_here = placement::merged(&next.folders_here, &[b]);
    }
    logger::log("sync", format!("{key}: the user keeps the saves in {} now: {:?}, {:?}", dir.display(), next.saves, next.folders_here));
    write(key, PlacesBefore::of(&next)).map(|_| Some(PlacesBefore::of(&game)))
}

/// The game's list with the patterns `new` in the place of the folder `old`.
fn listed(game: &GameEntry, t: &Table, old: Option<&Group>, new: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let add = |out: &mut Vec<String>, p: &str| {
        if !out.iter().any(|o| o.eq_ignore_ascii_case(p)) {
            out.push(p.to_string());
        }
    };
    let Some(old) = old else {
        if spec::effective(game).ludusavi_title.is_some() {
            out.push(spec::LUDUSAVI.to_string());
        }
        t.places.iter().filter(|p| !p.by_ludusavi).for_each(|p| add(&mut out, &p.pattern));
        new.iter().for_each(|p| add(&mut out, p));
        return out;
    };
    // One of Ludusavi's goes: the line that stands for all of them gives way
    // to those of the others that hold saves here.
    let spell_out = !old.loose.is_empty() || old.places.iter().any(|&i| t.places[i].by_ludusavi);
    if !spell_out && spec::effective(game).ludusavi_title.is_some() {
        out.push(spec::LUDUSAVI.to_string());
    }
    let mut put = false;
    for (i, p) in t.places.iter().enumerate() {
        if old.places.contains(&i) {
            if !std::mem::replace(&mut put, true) {
                new.iter().for_each(|p| add(&mut out, p));
            }
        } else if !p.by_ludusavi || (spell_out && t.groups.iter().any(|g| g.places.contains(&i) && g.files > 0)) {
            add(&mut out, &p.pattern);
        }
    }
    if !put {
        new.iter().for_each(|p| add(&mut out, p));
    }
    if spell_out {
        t.groups.iter().filter(|g| g.logical != old.logical).flat_map(|g| &g.loose).for_each(|p| add(&mut out, p));
    }
    out
}

/// What the game leaves out of the folder `old`, as patterns for the folder
/// `here` in its place (both `root/path`): without them, files the user
/// keeps to this device would be uploaded from there. Not those that `next`
/// (the game with its new locations) leaves out of it already.
fn left_out_in(game: &GameEntry, next: &GameEntry, old: &str, here: &str) -> Vec<String> {
    let seen_from = |from: &str, patterns: &[String]| -> Vec<String> {
        let at = [Bind::files(here, from)];
        let own = patterns.iter().filter_map(|p| spec::split_pattern(p).ok()).map(|(root, rest)| format!("{root}/{rest}"));
        own.flat_map(|p| bind::pattern_to_canon(&at, &p)).collect()
    };
    let mut known = seen_from(here, &spec::effective(next).exclude);
    let mut out = Vec::new();
    for p in seen_from(old, &spec::effective(game).exclude) {
        // One that names all of the folder before says nothing about this one.
        let all = p.trim_end_matches("/**") == globset::escape(here);
        let (root, rest) = p.split_once('/').unwrap_or((&p, ""));
        if !all && !known.contains(&p) {
            out.push(format!("{{{root}}}/{rest}"));
            known.push(p);
        }
    }
    out
}

/// The line's folder that `dir` (`here`, as `root/path`) stands for in the
/// place of `old`, if it does. `next`: the game with its new locations.
fn stands_for(game: &GameEntry, next: &GameEntry, old: &Group, dir: &Path, here: &str) -> Option<Bind> {
    let line = placement::to_line(&game.folders_here, &old.logical)?;
    let overlap = |a: &str, b: &str| bind::is_within(a, b) || bind::is_within(b, a);
    // A folder above or below the one before: its files keep their paths. And
    // a line folder that another location here is in stands for nothing else.
    if overlap(&old.logical, here) || overlap(&line, here) || snapshot::bases_here(next).iter().any(|b| overlap(b, &line)) {
        return None;
    }
    let known = sync::base_paths(&game.key);
    let names: Vec<&str> = known.iter().filter(|p| bind::is_within(&line, p)).filter_map(|p| p.get(line.len() + 1..)).collect();
    let same = names.iter().any(|n| n.split('/').fold(dir.to_path_buf(), |p, c| p.join(c)).is_file());
    (!names.is_empty() && (same || is_empty(dir))).then(|| Bind::files(line, here))
}

/// Back to the locations of the rule or of Ludusavi's database. What the
/// game had before.
pub fn reset(key: &str) -> Result<PlacesBefore> {
    let game = config::load()?.require_game(key)?.clone();
    if !has_default(&game) {
        bail!(crate::tr!("至少需要一个存档位置", "At least one save location is needed"));
    }
    if !game.bind.is_empty() {
        bail!(crate::tr!("「{}」的存档位置不能在这里更换", "The save folder of \"{}\" can't be changed here", game.name));
    }
    let mut next = game.clone();
    next.saves = Vec::new();
    placement::tidy(&mut next);
    write(key, PlacesBefore::of(&next))?;
    Ok(PlacesBefore::of(&game))
}

/// Take a change here back: the locations as they were.
pub fn put_back(key: &str, before: PlacesBefore) -> Result<()> {
    spec::check_patterns(config::load()?.require_game(key)?, &before.saves, &before.exclude)?;
    write(key, before)
}

fn write(key: &str, places: PlacesBefore) -> Result<()> {
    games::update_game(key, |g| {
        g.saves = places.saves;
        g.exclude = places.exclude;
        g.folders_here = places.folders_here;
        Ok(())
    })?;
    state::update_game(key, |s| {
        // The game's record in the cloud carries its locations, and where
        // the cloud's saves go is worked out again with the new ones.
        s.cloud_def_uploaded = false;
        s.unplaced = None;
    })
}

/// The folder to show for "open the save folder": the one with the most
/// saves, else the nearest one there is above where they would be.
pub fn to_open(game: &GameEntry) -> Option<PathBuf> {
    let t = table(game);
    let shown = t.shown(game);
    let there = shown.iter().find(|g| g.path.is_dir()).map(|g| g.path.clone());
    there.or_else(|| t.groups.iter().find_map(|g| g.path.ancestors().find(|p| p.is_dir()).map(Path::to_path_buf)))
}
