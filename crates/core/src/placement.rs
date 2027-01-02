//! Where the folders of a game's save line are on this device.
//!
//! A game's save locations belong to the device. The user may keep a
//! game's saves in one folder on a PC and in quite another on a handheld,
//! and write each one there; Ludusavi's database or a rule may also say
//! one thing on Windows and another under Proton. A version names its files
//! by the paths of the device that made it (`root/path`, see
//! [`crate::snapshot`]): those are the line's paths. A device that keeps a
//! folder of the line under another path notes which of its folders that
//! is ([`GameEntry::folders_here`]), the way [`crate::bind`] does for a
//! version that shares another one's line. Its scans name the files in
//! such a folder by the line's path, so its versions keep the line's paths
//! too, and restores put the line's files into its own folder. Files
//! outside every such folder keep their own paths.
//!
//! The folders are worked out from the files when they can be: the same
//! file names under a folder on both sides ([`bind::propose`]), or all of
//! a version's files in one folder while the game has one save location of
//! its own here that holds none of them. Otherwise the user says where
//! ([`PlaceNeeded`], [`GameState::unplaced`](crate::state::GameState)).

use crate::bind::{self, Bind};
use crate::cloud::v2::IndexEntry;
use crate::cloud::{saves, Cloud, OpenLine};
use crate::config::{self, GameEntry};
use crate::snapshot::{self, FileEntry};
use crate::{logger, state, wgs};
use anyhow::{anyhow, bail, Result};
use std::collections::HashMap;
use std::sync::Mutex;

fn log(msg: impl AsRef<str>) {
    logger::log("sync", msg);
}

/// The paths of versions read for [`first_look`], by line folder and
/// version: a version's files never change, and checks come often.
static PATHS: Mutex<Option<HashMap<String, Vec<String>>>> = Mutex::new(None);

/// The paths of the files of version `id` of `line`.
pub(crate) fn paths_of(cloud: &Cloud, line: &OpenLine, id: &str) -> Option<Vec<String>> {
    let key = format!("{}/{id}", line.place.dir());
    if let Some(paths) = PATHS.lock().ok()?.get_or_insert_with(HashMap::new).get(&key) {
        return Some(paths.clone());
    }
    let manifest = saves::manifest(cloud.files(), &line.place, &line.view, id).ok()?;
    let paths: Vec<String> = manifest.files.iter().map(|f| f.path.clone()).collect();
    let mut known = PATHS.lock().ok()?;
    let known = known.get_or_insert_with(HashMap::new);
    if known.len() >= 256 {
        known.clear();
    }
    known.insert(key, paths.clone());
    Some(paths)
}

/// The folders here of a game that reads its own line. A version that
/// shares another one's line goes by its bindings instead ([`GameEntry::bind`]).
pub fn binds(game: &GameEntry) -> &[Bind] {
    match game.bind.is_empty() {
        true => &game.folders_here,
        false => &[],
    }
}

/// The line's path of the file `own` here: through the folder here it is
/// in, or its own path. `None` for a file at a path one of the folders
/// here stands for: that is the line's path of a file in that folder.
pub fn to_line(binds: &[Bind], own: &str) -> Option<String> {
    if let Some(line) = bind::to_canon(binds, own) {
        return Some(line);
    }
    match binds.iter().any(|b| bind::is_within(&b.canon, own)) {
        true => None,
        false => Some(own.to_string()),
    }
}

/// The path here of the line's file `line`: in the folder here that
/// stands for its folder, or its own path.
pub fn to_here(binds: &[Bind], line: &str) -> String {
    bind::to_local(binds, line).unwrap_or_else(|| line.to_string())
}

/// The wildcards of the line that name the files which `own` (`root/…`, a
/// wildcard of this device's own paths) names here: one for each folder
/// here it reaches into, and itself for the files outside them.
pub fn pattern_to_line(binds: &[Bind], own: &str) -> Vec<String> {
    let mut out = bind::pattern_to_canon(binds, own);
    if !binds.iter().any(|b| bind::is_within(&b.local, own)) {
        out.push(own.to_string());
    }
    out
}

/// The deepest folder that holds every one of `paths` (`root/path` of
/// files); `None` when they are under different roots.
pub fn common_folder(paths: &[String]) -> Option<String> {
    let mut parts: Option<Vec<&str>> = None;
    for p in paths {
        let folder: Vec<&str> = p.rsplit_once('/').map(|(dir, _)| dir).unwrap_or(p).split('/').collect();
        parts = Some(match parts {
            None => folder,
            Some(sofar) => sofar.iter().zip(&folder).take_while(|(a, b)| a.eq_ignore_ascii_case(b)).map(|(a, _)| *a).collect(),
        });
    }
    parts.filter(|p| !p.is_empty()).map(|p| p.join("/"))
}

/// Folders here for the line's files `away`, which no save location here
/// holds. `own`: the paths of the game's files here; `free`: where the
/// game's own save locations here start, those that hold no other file of
/// the version. The same file names under a folder on both sides say which
/// folder is which; without them, files all in one folder go into the one
/// save location of the game's own that is free. `None` when nothing says.
pub fn work_out(away: &[String], own: &[String], free: &[String]) -> Option<Vec<Bind>> {
    if away.is_empty() {
        return None;
    }
    if !own.is_empty() {
        let p = bind::propose(away, own);
        if p.usable() {
            return Some(p.binds);
        }
    }
    let folder = common_folder(away).filter(|f| f.contains('/'))?;
    match free {
        [base] if !base.eq_ignore_ascii_case(&folder) => Some(vec![Bind::files(folder, base.clone())]),
        _ => None,
    }
}

/// Whether the line's folder `folder` may stand for a folder here: no save
/// location here (`taken`, where each starts) is in it or holds it. A
/// folder that holds one would send files that have a place here
/// elsewhere.
fn fits(taken: &[String], folder: &str) -> bool {
    !taken.iter().any(|t| nested(t, folder))
}

/// [`work_out`] for `game`, whose version files `paths` include `away`, and
/// whose files here are `own`: only folders that [`fits`].
fn worked_out(game: &GameEntry, paths: &[String], away: &[String], own: &[String]) -> Option<Vec<Bind>> {
    let taken = snapshot::bases_here(game);
    // A location with other files of the game in it isn't free: a restore
    // makes the folder what the version says, and would take them away.
    let mut free = snapshot::free_bases(game, paths, away);
    free.retain(|b| !own.iter().any(|f| bind::is_within(b, f)));
    work_out(away, own, &free).filter(|new| new.iter().all(|b| fits(&taken, &b.canon)))
}

/// One folder is the other, or above or below it.
fn nested(a: &str, b: &str) -> bool {
    bind::is_within(a, b) || bind::is_within(b, a)
}

/// `new` among the folders here `old`: each replaces those it overlaps on
/// either side (the line moved its files, or this device did).
pub fn merged(old: &[Bind], new: &[Bind]) -> Vec<Bind> {
    let mut out: Vec<Bind> = old.iter().filter(|o| !new.iter().any(|n| nested(&n.canon, &o.canon) || nested(&n.local, &o.local))).cloned().collect();
    out.extend(new.iter().filter(|n| !n.canon.eq_ignore_ascii_case(&n.local)).cloned());
    out
}

/// Note `new` among the folders here of the game `key`; its entry
/// afterwards.
pub fn remember(key: &str, new: &[Bind]) -> Result<GameEntry> {
    config::update(|c| match c.game_mut(key) {
        Some(g) => {
            g.folders_here = merged(&g.folders_here, new);
            Ok(g.clone())
        }
        None => bail!(crate::tr!("没有找到游戏 {key}", "The game {key} wasn't found")),
    })
}

/// A version's files have no folder on this device, and nothing says which
/// one is theirs: nothing was written. The game page asks where they go
/// ([`crate::state::Unplaced`]).
#[derive(Debug)]
pub struct PlaceNeeded {
    pub game: String,
    /// The folder of the version that holds them (`root/path`).
    pub folder: String,
    pub files: usize,
}

impl std::fmt::Display for PlaceNeeded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}",
            crate::tr!(
                "「{}」云端的 {} 个存档文件在这台设备上没有位置。在游戏页选择这台设备上的存档文件夹。什么也没有写入",
                "{1} save file(s) of \"{0}\" from the cloud have no place on this device. Choose the save folder on this device on the game's page. Nothing was written",
                self.game,
                self.files
            )
        )
    }
}

impl std::error::Error for PlaceNeeded {}

/// The [`PlaceNeeded`] in an error, if it is one.
pub fn place_needed(e: &anyhow::Error) -> Option<&PlaceNeeded> {
    e.chain().find_map(|c| c.downcast_ref::<PlaceNeeded>())
}

/// Folders here for the version files `files` of `game`'s own line that
/// have none yet. `keep`: note the ones worked out (the version is the
/// line's newest, whose paths later versions keep); otherwise they are
/// used for this restore only. The game as it is to be written with, when
/// that changed. A version none of whose files has a place here, and no
/// folder for them, is a [`PlaceNeeded`]; when only some have none, the
/// others are written and they are left out ([`snapshot`] says which).
pub fn place(game: &GameEntry, files: &[FileEntry], keep: bool) -> Result<Option<GameEntry>> {
    if !game.bind.is_empty() || files.is_empty() {
        return Ok(None);
    }
    let paths: Vec<String> = files.iter().map(|f| f.path.clone()).collect();
    let away = snapshot::away(game, &paths)?;
    if away.is_empty() {
        return Ok(None);
    }
    let own: Vec<String> = snapshot::scan_own(game).map(|(f, _)| f.into_iter().map(|f| f.logical).collect()).unwrap_or_default();
    if let Some(new) = worked_out(game, &paths, &away, &own) {
        log(format!(
            "{}: {} file(s) of the version go into folders of this device: {}",
            game.key,
            away.len(),
            new.iter().map(|b| format!("{} -> {}", b.canon, b.local)).collect::<Vec<_>>().join(", ")
        ));
        if keep {
            return remember(&game.key, &new).map(Some);
        }
        return Ok(Some(GameEntry { folders_here: merged(&game.folders_here, &new), ..game.clone() }));
    }
    if away.len() < paths.len() {
        return Ok(None);
    }
    // A Windows game Ludusavi's database says nothing of here because it
    // isn't in Steam yet: Steam makes the folders its saves go into, and
    // the restore says so. No folder of the user's stands for those.
    if snapshot::locations_unknown(game).is_some() && away.iter().any(|p| crate::spec::unplaced(game, &to_here(&game.folders_here, p))) {
        return Ok(None);
    }
    // The user says where, for files that are all in one folder of their
    // own. Anything else is no game's saves here, and the restore says so.
    let taken = snapshot::bases_here(game);
    match common_folder(&away).filter(|f| f.contains('/') && fits(&taken, f)) {
        Some(folder) => Err(anyhow!(PlaceNeeded { game: game.name.clone(), folder, files: away.len() })),
        None => Ok(None),
    }
}

/// The folders of version `head` of `line` that `game`, whose files here
/// are `own`, keeps elsewhere: none when all its files have a place here.
/// `None` when nothing says where they are, or they are no saves for here.
fn elsewhere(cloud: &Cloud, game: &GameEntry, line: &OpenLine, head: &IndexEntry, own: &[String]) -> Option<Vec<Bind>> {
    let paths = paths_of(cloud, line, &head.id)?;
    // The Xbox app's containers are another version's saves, never these.
    if !wgs::user_dirs(paths.iter().map(String::as_str)).is_empty() {
        return None;
    }
    let away = snapshot::away(game, &paths).ok()?;
    match away.is_empty() {
        true => Some(Vec::new()),
        false => worked_out(game, &paths, &away, own),
    }
}

/// A game that syncs for the first time on this device and has saves here
/// already: the folders of the line's newest version it keeps elsewhere
/// are worked out before anything is compared, so the same saves in other
/// folders aren't taken for other saves, and what this device uploads
/// keeps the line's paths. Several newest versions can name their folders
/// differently: the one the saves here are goes before the last, such as
/// this device's own once the game was added again. `keep`: note them (a
/// sync); otherwise they are only looked through (a check). The game with
/// them, when there are any.
pub(crate) fn first_look(cloud: &Cloud, game: &GameEntry, line: &OpenLine, keep: bool) -> Option<GameEntry> {
    if !game.bind.is_empty() {
        return None;
    }
    let st = state::game(&game.key);
    if st.last_synced_id.is_some() || !st.pending.is_empty() {
        return None;
    }
    let usable = line.view.usable();
    let heads: Vec<&IndexEntry> = usable.head_entries().collect();
    let last = heads.last()?;
    // Only saves here can be the line's in other folders: nothing more is
    // read for a device that has none.
    let own: Vec<String> = snapshot::scan_own(game).ok()?.0.into_iter().map(|f| f.logical).collect();
    if own.is_empty() {
        return None;
    }
    let with = |new: &[Bind]| GameEntry { folders_here: merged(&game.folders_here, new), ..game.clone() };
    let elsewhere = |head: &IndexEntry| elsewhere(cloud, game, line, head, &own);
    let is_here = |head: &IndexEntry, new: &[Bind]| snapshot::local_state(&with(new)).is_ok_and(|here| here.hash == head.content_hash);
    let these = match heads.len() {
        1 => None,
        _ => heads.iter().rev().find_map(|head| elsewhere(head).filter(|new| is_here(head, new))),
    };
    let new = these.or_else(|| elsewhere(last)).filter(|new| !new.is_empty())?;
    if !keep {
        return Some(with(&new));
    }
    log(format!(
        "{}: the saves here are the line's in other folders: {}",
        game.key,
        new.iter().map(|b| format!("{} -> {}", b.canon, b.local)).collect::<Vec<_>>().join(", ")
    ));
    remember(&game.key, &new).map_err(|e| log(format!("{}: could not note the folders: {e:#}", game.key))).ok()
}

/// A game with no save location on this device at all (its locations were
/// another device's, [`crate::games`] leaves those out), whose line has a
/// version: the game page asks where its saves go, as for files that have
/// no place ([`PlaceNeeded`]). `None` when it has one, or nothing to put.
pub(crate) fn nowhere(cloud: &Cloud, game: &GameEntry, line: &OpenLine) -> Option<anyhow::Error> {
    let spec = crate::spec::effective(game);
    if !game.bind.is_empty() || !spec.saves.is_empty() || spec.ludusavi_title.is_some() {
        return None;
    }
    let usable = line.view.usable();
    let head = usable.head_entries().last()?;
    let manifest = saves::manifest(cloud.files(), &line.place, &line.view, &head.id).ok()?;
    let paths: Vec<String> = manifest.files.iter().map(|f| f.path.clone()).collect();
    let folder = common_folder(&paths).filter(|f| f.contains('/'))?;
    let meta = snapshot::SnapshotMeta::of(&manifest, &game.key, None);
    let unplaced =
        state::Unplaced { folder: folder.clone(), there: snapshot::path_there(&meta.roots, &folder), device: head.device_name.clone(), files: paths.len() };
    let _ = state::update_game(&game.key, |g| g.unplaced = Some(unplaced));
    Some(anyhow!(PlaceNeeded { game: game.name.clone(), folder, files: paths.len() }))
}

/// After the game's save locations changed: the folders here none of them
/// is in or holds any more are forgotten.
pub fn tidy(game: &mut GameEntry) {
    if game.folders_here.is_empty() {
        return;
    }
    let bases = snapshot::bases_here(game);
    game.folders_here.retain(|b| bases.iter().any(|t| nested(t, &b.local)));
}

/// The user's answer to where the saves the game page asks about go
/// ([`crate::state::Unplaced`]): the folder `dir` on this device. It
/// becomes one of the game's save locations unless one holds it already,
/// beside what the game has (Ludusavi's locations, a rule's), and stands
/// for the version's folder. The game afterwards.
pub fn place_here(key: &str, dir: &std::path::Path) -> Result<GameEntry> {
    let Some(unplaced) = state::game(key).unplaced else { bail!(crate::tr!("没有要放的存档", "There are no saves to put anywhere")) };
    if !dir.is_dir() {
        bail!(crate::tr!("找不到文件夹 {}", "The folder {} wasn't found", dir.display()));
    }
    let game = config::load()?.require_game(key)?.clone();
    let pattern = crate::savefind::pattern_for(dir, game.exe.as_deref(), None);
    let (root, rest) = crate::spec::split_pattern(&pattern)?;
    let local = std::iter::once(root.as_str()).chain(rest.split('/').filter(|c| !c.is_empty() && *c != "**")).collect::<Vec<_>>().join("/");
    let held = snapshot::bases_here(&game).iter().any(|b| bind::is_within(b, &local));
    let entry = config::update(|c| {
        let Some(g) = c.game_mut(key) else { bail!(crate::tr!("没有找到游戏 {key}", "The game {key} wasn't found")) };
        if !held {
            if g.saves.is_empty() {
                // What the game goes by now stays: the user's locations
                // replace a rule's and Ludusavi's ([`crate::spec::effective`]).
                match g.ludusavi_title.is_some() {
                    true => g.saves.push(crate::spec::LUDUSAVI.to_string()),
                    false => g.saves = crate::spec::effective(g).saves,
                }
            }
            g.saves.push(pattern.clone());
        }
        g.folders_here = merged(&g.folders_here, &[Bind::files(unplaced.folder.clone(), local.clone())]);
        Ok(g.clone())
    })?;
    state::update_game(key, |s| {
        s.unplaced = None;
        // The game's record in the cloud carries its locations.
        s.cloud_def_uploaded = false;
    })?;
    log(format!("{key}: the user put {} into {local}", unplaced.folder));
    Ok(entry)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(paths: &[&str]) -> Vec<String> {
        paths.iter().map(|p| p.to_string()).collect()
    }

    #[test]
    fn files_in_a_folder_here_go_by_the_lines_path() {
        let here = [Bind::files("drive-d/Games/X/saves", "home/Games/X/saves")];
        assert_eq!(to_line(&here, "home/Games/X/saves/slot1.sav").as_deref(), Some("drive-d/Games/X/saves/slot1.sav"));
        assert_eq!(to_line(&here, "appdata/X/options.ini").as_deref(), Some("appdata/X/options.ini"));
        // A file at a path the folder stands for would be two files at once.
        assert_eq!(to_line(&here, "drive-d/Games/X/saves/slot1.sav"), None);
        assert_eq!(to_here(&here, "DRIVE-D/games/x/saves/slot2.sav"), "home/Games/X/saves/slot2.sav");
        assert_eq!(to_here(&here, "appdata/X/options.ini"), "appdata/X/options.ini");
    }

    #[test]
    fn the_common_folder_is_the_deepest_that_holds_all() {
        assert_eq!(common_folder(&v(&["drive-d/Games/X/saves/a.sav", "drive-d/Games/X/saves/slots/b.sav"])).as_deref(), Some("drive-d/Games/X/saves"));
        assert_eq!(common_folder(&v(&["drive-d/Games/X/saves/a.sav"])).as_deref(), Some("drive-d/Games/X/saves"));
        assert_eq!(common_folder(&v(&["drive-d/a/x.sav", "drive-e/a/x.sav"])), None);
    }

    #[test]
    fn folders_are_worked_out_from_file_names_or_the_one_free_location() {
        let away = v(&["drive-d/Games/X/saves/slot1.sav", "drive-d/Games/X/saves/slot2.sav"]);
        // The same names here.
        let found = work_out(&away, &v(&["home/Games/X/saves/slot1.sav"]), &[]).unwrap();
        assert_eq!(found, vec![Bind::files("drive-d/Games/X/saves", "home/Games/X/saves")]);
        // Nothing here yet: the one location of the game's own.
        let found = work_out(&away, &[], &v(&["home/Saves/X"])).unwrap();
        assert_eq!(found, vec![Bind::files("drive-d/Games/X/saves", "home/Saves/X")]);
        // Two, or none: the user says.
        assert_eq!(work_out(&away, &[], &v(&["home/a", "home/b"])), None);
        assert_eq!(work_out(&away, &[], &[]), None);
    }

    #[test]
    fn a_new_folder_replaces_the_ones_it_overlaps() {
        let old = vec![Bind::files("drive-d/Games/X/saves", "home/Games/X/saves"), Bind::files("drive-d/Other", "home/Other")];
        let new = vec![Bind::files("drive-e/X", "home/Games/X/saves")];
        assert_eq!(merged(&old, &new), vec![Bind::files("drive-d/Other", "home/Other"), Bind::files("drive-e/X", "home/Games/X/saves")]);
        // A folder that is the line's own needs nothing.
        assert_eq!(merged(&[], &[Bind::files("home/X", "HOME/x")]), Vec::<Bind>::new());
    }

    #[test]
    fn a_wildcard_names_the_lines_files() {
        let here = [Bind::files("drive-d/X/saves", "home/X/saves")];
        // In the folder here, beside it, and in both.
        assert_eq!(pattern_to_line(&here, "home/X/saves/*.sav"), v(&["drive-d/X/saves/*.sav"]));
        assert_eq!(pattern_to_line(&here, "home/X/options/**"), v(&["home/X/options/**"]));
        assert_eq!(pattern_to_line(&here, "home/X/**/*.log"), v(&["drive-d/X/saves/**/*.log", "home/X/**/*.log"]));
        assert_eq!(pattern_to_line(&[], "home/X/saves/*.sav"), v(&["home/X/saves/*.sav"]));
    }
}
