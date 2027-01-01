//! Files of a line that a device doesn't hold. A version it makes carries
//! them over from the version it is based on ([`carry`]), and the saves
//! here are compared with them along ([`local_here`]): a file that is not
//! here says nothing about whether it was deleted. There are three kinds:
//!
//! - **Another platform's.** A version of a game that shares another
//!   platform's save line through a rule ([`crate::join::by_rule`]) has no
//!   place for that platform's files.
//! - **Left out.** Files of the version this device is at that are not
//!   among the game's saves here: a restore left them out
//!   ([`crate::state::LeftOut`]). Save locations are each device's own, so
//!   one device may keep fewer of a game's files than another.
//! - **Unseen.** Files of that version the scan here couldn't look for: the
//!   folder they belong in isn't there (a drive that is out, a folder
//!   someone removed) or can't be read ([`LocalState::unseen`]). They are
//!   missing here, and the game shows it ([`super::Status::SavesMissing`]).
//!   They count again with every scan, and are never noted.
//!
//! And a version another platform's newer game wrote may be one the game
//! here can't load ([`too_new`]); a sync nobody chose leaves it in the cloud
//! (`run`).

use super::{base_file, log, remember_base};
use crate::bind::is_within;
use crate::cloud::decide::Base;
use crate::cloud::line::LineView;
use crate::cloud::saves::{self, Place};
use crate::cloud::v2::{self, FileRef, IndexEntry, Manifest};
use crate::cloud::{packs, Cloud, OpenLine};
use crate::config::GameEntry;
use crate::snapshot::{self, literal, LocalState};
use crate::state::{self, GameState};
use crate::vv::Order;
use crate::{converted, moment, paths};
use anyhow::{bail, Result};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::PathBuf;

/// The manifest of the version this device is at on the game's line, when
/// this device kept it ([`remember_base`]). Or of one it made of the saves here that
/// went beside the history: that took along what isn't here.
pub(super) fn known_base(key: &str, st: &GameState) -> Option<Manifest> {
    let manifest: Manifest = serde_json::from_slice(&moment::read(base_file(key)).ok()?).ok()?;
    let is_it = Some(&manifest.id) == st.last_synced_id.as_ref() || st.came.kept().contains(&manifest.id);
    is_it.then_some(manifest)
}

/// The version of the line a new version carries over from the files this
/// device doesn't hold, when this device didn't keep the one it is at
/// ([`known_base`]): that one, else the line's newest. One read; the one
/// this device is at is then kept. Of several newest versions the one the
/// saves here (`local`) are goes before the last: with another's files they
/// would be none of them.
fn carry_source(cloud: Option<&Cloud>, game: &GameEntry, st: &GameState, line: Option<(&Place, &LineView)>, local: &LocalState) -> Result<Option<Manifest>> {
    let (Some(cloud), Some((place, view))) = (cloud, line) else { return Ok(None) };
    let read = |id: &str| saves::manifest(cloud.files(), place, view, id);
    if let Some(at) = st.last_synced_id.as_deref().filter(|id| view.get(id).is_some()) {
        let manifest = read(at)?;
        remember_base(&game.key, Some(&manifest));
        return Ok(Some(manifest));
    }
    let mut newest = view.head_entries().map(|h| read(&h.id)).collect::<Result<Vec<Manifest>>>()?;
    if let Some(here) = newest.iter().rposition(|m| is_here(game, m, local)) {
        newest.truncate(here + 1);
    }
    Ok(newest.pop())
}

/// Whether the saves here are version `m` of the line, as far as this device
/// has a place for its files.
fn is_here(game: &GameEntry, m: &Manifest, local: &LocalState) -> bool {
    let theirs = m.files.iter().filter(|f| crate::bind::to_local(&game.bind, &f.path).is_some());
    let theirs: BTreeSet<(String, &str)> = theirs.map(|f| (f.path.to_lowercase(), f.hash.as_str())).collect();
    theirs == local.entries.iter().map(|e| (e.path.to_lowercase(), e.hash.as_str())).collect()
}

/// Whether the file `path` of the line is one of those that [`carry`] takes.
fn along<'a>(game: &'a GameEntry, not_here: &[String]) -> impl Fn(&str) -> bool + 'a {
    let (by_rule, named) = (crate::join::by_rule(game).is_some(), lowercase(not_here));
    move |path| (by_rule && crate::bind::to_local(&game.bind, path).is_none()) || named.contains(&path.to_lowercase())
}

/// The version whose files go along where this device doesn't hold them, when its user
/// keeps the saves here over the line's. Nobody is asked about those files. They are as
/// `last` has them, the newest version that was made last, whichever one the user was
/// shown. In a folder that is known to have nothing new there, they are as another of
/// the newest has them ([`take_what_changed`]).
///
/// That is known by `both`, the version that counts exactly what `last` and the other
/// have in common, and that they both went on from. When the line doesn't have it any
/// more, or one of the three can't be read here, nothing is known.
pub(super) fn what_is_not_here(cloud: &Cloud, game: &GameEntry, (place, view): (&Place, &LineView), last: &IndexEntry, local: &LocalState) -> Result<Manifest> {
    let read = |id: &str| saves::manifest(cloud.files(), place, view, id);
    // 0.6 had one version after the other, and no new one may point into its files.
    let usable = |m: &Manifest| m.v >= v2::LAYOUT && m.unsupported().is_empty();
    let last_one = read(&last.id)?;
    let mut out = last_one.clone();
    for other in view.head_entries().filter(|h| usable(&last_one) && h.id != last.id && !h.is_incomplete()) {
        let common = last.vv.common(&other.vv);
        let is_it =
            |s: &&IndexEntry| !s.is_side() && s.vv.compare(&common) == Order::Equal && [last, other].iter().all(|h| view.has(&h.id, &Base::of(s, view)));
        let Some(both) = view.snapshots.iter().find(is_it) else { continue };
        match (read(&other.id), read(&both.id)) {
            (Ok(other), Ok(both)) if usable(&other) && usable(&both) => take_what_changed(game, local, &last_one, &other, &both, &mut out),
            _ => {}
        }
    }
    Ok(out)
}

/// The folders of what isn't here that `last` still has as `both` does, and `other`
/// doesn't: in `out`, they are as `other` has them. What is in a folder belongs
/// together, and is never mixed: one that can't go along as a whole stays.
///
/// A folder is where any of the three versions says that saves were looked for
/// ([`snapshot::Scanned`]), with all that is below; for a location that names one file,
/// the folder this is in. Files that none of them says that of go by their root.
fn take_what_changed(game: &GameEntry, local: &LocalState, last: &Manifest, other: &Manifest, both: &Manifest, out: &mut Manifest) {
    let goes_along = along(game, &[&local.left_out[..], &local.unseen[..]].concat());
    // A file this device never had doesn't go along. It still tells whether its folder changed.
    let here: HashSet<String> = local.entries.iter().map(|e| e.path.to_lowercase()).collect();
    let by_rule = crate::join::by_rule(game).is_some();
    let counts = |path: &str| goes_along(path) || (!by_rule && !here.contains(&path.to_lowercase()));

    let all = [last, other, both];
    let files: HashSet<String> = all.iter().flat_map(|m| &m.files).map(|f| f.path.to_lowercase()).collect();
    let folder = |pattern: &String| {
        let start = literal(pattern).collect::<Vec<_>>().join("/").to_lowercase();
        let of_a_file = start.rsplit_once('/').filter(|_| files.contains(&start)).map(|(dir, _)| dir.to_string());
        of_a_file.unwrap_or(start)
    };
    let starts: Vec<String> = all.iter().filter_map(|m| snapshot::scanned_for(m)).flat_map(|s| s.saves).map(|p| folder(&p)).collect();
    let folder_of = |path: &str| {
        let path = path.to_lowercase();
        let outermost = starts.iter().filter(|start| is_within(start, &path)).min_by_key(|start| start.len()).cloned();
        outermost.unwrap_or_else(|| path.split('/').next().unwrap_or_default().to_string())
    };
    let has = |m: &Manifest, folder: &str| -> BTreeMap<String, String> {
        m.files.iter().filter(|f| counts(&f.path) && folder_of(&f.path) == folder).map(|f| (f.path.to_lowercase(), f.hash.clone())).collect()
    };

    let would_find = snapshot::would_find(other);
    let folders: BTreeSet<String> = all.iter().flat_map(|m| &m.files).filter(|f| goes_along(&f.path)).map(|f| folder_of(&f.path)).collect();
    for folder in folders {
        let (before, now) = (has(both, &folder), has(other, &folder));
        // What is missing was deleted only where its device would have found it.
        let says = before.keys().all(|path| now.contains_key(path) || would_find(path));
        if now != before && has(last, &folder) == before && says && now.keys().all(|path| goes_along(path)) {
            let is_in_it = |f: &&FileRef| goes_along(&f.path) && folder_of(&f.path) == folder;
            out.files.retain(|f| !is_in_it(&f));
            out.files
                .extend(other.files.iter().filter(is_in_it).map(|f| FileRef { pack: Some(f.pack.clone().unwrap_or_else(|| other.id.clone())), ..f.clone() }));
        }
    }
}

fn carried_dir(key: &str) -> PathBuf {
    paths::data_dir().join("carried").join(key)
}

/// The files of `from` (a version of the line) that this device doesn't
/// hold, as a new version carries them over: by reference to the pack that
/// holds each ([`FileRef::pack`]), and nothing of them uploaded. They are
/// the files a version that shares another platform's line through a rule
/// has no place for (those its bindings don't name), and the files
/// `not_here` names (paths in the line).
///
/// A version of the layout of 0.6 keeps its files in a zip beside its
/// manifest, which no new version may point into (0.6 deletes those by its
/// own rules). Its files are fetched once (`fetch`; one download) and kept on
/// this device, and a new version packs them anew. Without them at hand they
/// are named without a pack: enough to compare, and a version made of them
/// can't be put together (the error says which file is missing) rather than
/// leave them out.
pub(super) fn carry(
    cloud: Option<&Cloud>,
    game: &GameEntry,
    line: Option<(&Place, &LineView)>,
    from: &Manifest,
    not_here: &[String],
    fetch: bool,
) -> Result<(Vec<FileRef>, Vec<packs::LocalFile>)> {
    let goes_along = along(game, not_here);
    let theirs: Vec<&FileRef> = from.files.iter().filter(|f| goes_along(&f.path)).collect();
    if theirs.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    if from.v >= v2::LAYOUT && from.unsupported().is_empty() {
        let refs = theirs.into_iter().map(|f| FileRef { pack: Some(f.pack.clone().unwrap_or_else(|| from.id.clone())), ..f.clone() }).collect();
        return Ok((refs, Vec::new()));
    }
    let dir = carried_dir(&game.key).join(&from.id);
    let kept = |f: &FileRef| {
        let at = snapshot::resolve_in(&dir, &f.path).ok()?;
        packs::LocalFile::from_disk(f.path.clone(), at).ok().filter(|l| l.size == f.size && (f.hash.is_empty() || l.hash == f.hash))
    };
    let mut have: Vec<packs::LocalFile> = theirs.iter().filter_map(|f| kept(f)).collect();
    if have.len() < theirs.len() && fetch {
        if let (Some(cloud), Some((place, view))) = (cloud, line.filter(|(_, v)| v.get(&from.id).is_some())) {
            let work = paths::staging_dir().join(format!("carry-{}", ulid::Ulid::new()));
            let only: Vec<String> = theirs.iter().map(|f| f.path.clone()).collect();
            let got = saves::fetch(cloud.files(), place, view, from, Some(&only), &work.join("files"), &work.join("packs")).and_then(|_| {
                // Only the version at hand is kept.
                let _ = moment::remove_dir_all(carried_dir(&game.key));
                std::fs::create_dir_all(carried_dir(&game.key))?;
                moment::rename(work.join("files"), &dir)?;
                Ok(())
            });
            let _ = moment::remove_dir_all(&work);
            got?;
            log(format!("{}: fetched {} file(s) this device doesn't hold from {} to carry over", game.key, theirs.len(), from.id));
            have = theirs.iter().filter_map(|f| kept(f)).collect();
        }
    }
    let refs = theirs.into_iter().filter(|f| !have.iter().any(|h| h.path == f.path)).map(|f| FileRef { pack: None, ..f.clone() }).collect();
    Ok((refs, have))
}

pub(super) fn lowercase(paths: &[String]) -> HashSet<String> {
    paths.iter().map(|p| p.to_lowercase()).collect()
}

/// The files of `from` (a version of the line) that are missing among the
/// saves `local` although nothing says they were deleted
/// ([`snapshot::unseen`]), by their paths in the line. `left_out` (the files
/// a restore left out here) are not among them. None when the user said that
/// these are all the saves there are, and none when there are no saves here
/// at all: those are missing altogether (`run`'s `missing_here`).
///
/// Nor when the game keeps them in another folder now: the folder was
/// removed (its drive is there), and for each of them there is a file of the
/// same name that is new here since ([`new_names`]). An update moved its
/// saves, and the ones where they were are not wanted back.
pub(super) fn unseen_of(game: &GameEntry, from: &Manifest, local: &LocalState, left_out: &[String]) -> Result<Vec<String>> {
    if local.is_empty() || local.complete {
        return Ok(Vec::new());
    }
    let here: HashSet<String> = local.entries.iter().map(|e| e.path.to_lowercase()).collect();
    let left_out = lowercase(left_out);
    let missing: Vec<String> =
        from.files.iter().map(|f| &f.path).filter(|p| !here.contains(&p.to_lowercase()) && !left_out.contains(&p.to_lowercase())).cloned().collect();
    let unseen = snapshot::unseen(game, local, &missing)?;
    let new = new_names(from, local);
    if unseen.iter().all(|u| u.removed && new.contains(&file_name(&u.path))) {
        return Ok(Vec::new());
    }
    Ok(unseen.into_iter().map(|u| u.path).collect())
}

fn file_name(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_lowercase()
}

/// The names of the files here that `from`, the version this device is at,
/// doesn't have.
fn new_names(from: &Manifest, local: &LocalState) -> HashSet<String> {
    let before: HashSet<String> = from.files.iter().map(|f| f.path.to_lowercase()).collect();
    local.entries.iter().filter(|e| !before.contains(&e.path.to_lowercase())).map(|e| file_name(&e.path)).collect()
}

/// Whether the game may keep some of the files missing here
/// ([`LocalState::unseen`]) in another folder by now: there is a file of the
/// same name that is new here. Written back to where they were, the game may
/// take the old ones for its saves.
pub(super) fn may_have_moved(game: &GameEntry, local: &LocalState) -> bool {
    if local.unseen.is_empty() {
        return false;
    }
    let Some(from) = known_base(&game.key, &state::game(&game.key)) else { return true };
    let new = new_names(&from, local);
    local.unseen.iter().any(|p| new.contains(&file_name(p)))
}

/// `local` with the files of `from` (a version of the line) going along
/// that this device doesn't hold ([`carry`]), in place of what went along
/// before; `left_out` are the files a restore left out here, `unseen` those
/// the scan couldn't look for ([`unseen_of`]).
///
/// Nothing but another platform's files is taken from a version that is
/// marked as missing a pack: the others may be what is gone, this device
/// can't put them back, and a version that names them could never be
/// complete. The saves here then go on without them, without saying that
/// they were deleted ([`LocalState::unread`]), and a device that has them
/// brings them back with its next version.
#[allow(clippy::too_many_arguments)]
pub(super) fn carrying_from(
    cloud: Option<&Cloud>,
    game: &GameEntry,
    line: Option<(&Place, &LineView)>,
    from: &Manifest,
    left_out: &[String],
    unseen: &[String],
    fetch: bool,
    mut local: LocalState,
) -> Result<LocalState> {
    let marked = line.is_some_and(|(_, view)| view.get(&from.id).is_some_and(IndexEntry::is_incomplete));
    if marked && !(left_out.is_empty() && unseen.is_empty()) && fetch {
        log(format!("{}: {} misses a pack; the {} file(s) of it that are not here are not taken over", game.key, from.id, left_out.len() + unseen.len()));
    }
    if marked && !unseen.is_empty() {
        local.unread = snapshot::not_there(game, &local);
    }
    let (left_out, unseen): (&[String], &[String]) = if marked { (&[], &[]) } else { (left_out, unseen) };
    let (refs, files) = carry(cloud, game, line, from, &[left_out, unseen].concat(), fetch)?;
    let taken = |among: &[String]| -> Vec<String> {
        let among = lowercase(among);
        refs.iter().map(|f| &f.path).chain(files.iter().map(|f| &f.path)).filter(|p| among.contains(&p.to_lowercase())).cloned().collect()
    };
    let (left_out, unseen) = (taken(left_out), taken(unseen));
    Ok(LocalState { left_out, unseen, ..local.carrying(refs, files) })
}

/// The saves of `game` on this device as the line compares them
/// ([`LocalState::hash`]): its files, and the files of the version it is
/// based on that this device doesn't hold ([`carry`]), as a version it
/// uploads holds them. Saves that differ from a version of the line only in
/// files this device doesn't hold are the same saves. Those are another
/// platform's files, for a version that shares that platform's line through
/// a rule ([`crate::join::by_rule`]), the files a restore left out here
/// ([`crate::state::LeftOut`]), and those the scan couldn't look for
/// ([`unseen_of`]). A game with none of them: its files, and no request.
///
/// `line` is the game's line as just read, `fetch` whether files of a
/// version of 0.6 may be downloaded to carry them over.
pub(super) fn local_here(cloud: Option<&Cloud>, game: &GameEntry, line: Option<(&Place, &LineView)>, fetch: bool) -> Result<LocalState> {
    with_carried(cloud, game, line, fetch, snapshot::local_state(game)?)
}

/// [`local_here`], for saves scanned already. Those of a version that
/// keeps them in another format than the line are scanned again when the
/// versions to compare them with weren't at hand ([`converted::seed`]).
pub(super) fn with_carried(
    cloud: Option<&Cloud>,
    game: &GameEntry,
    line: Option<(&Place, &LineView)>,
    fetch: bool,
    mut local: LocalState,
) -> Result<LocalState> {
    if let (Some(cloud), Some((place, view))) = (cloud, line) {
        if converted::seed(cloud, game, place, view, &[])? {
            local = snapshot::local_state(game)?;
        }
    }
    let st = state::game(&game.key);
    // A file a restore left out that is among the saves here by now (the
    // game got a location for it, and wrote it) is this device's.
    let here = if st.left_out_now().is_empty() { HashSet::new() } else { local.entries.iter().map(|e| e.path.to_lowercase()).collect() };
    let left_out: Vec<String> = st.left_out_now().iter().filter(|p| !here.contains(&p.to_lowercase())).cloned().collect();
    // Saves that are as this device synced them last miss nothing, and a
    // device that synced none yet can't say.
    let complete = st.last_synced_id.is_none() || local.is_empty() || st.last_synced_hash.as_deref() == Some(local.hash.as_str());
    let plain = crate::join::by_rule(game).is_none() && left_out.is_empty();
    if plain && complete {
        return Ok(local);
    }
    let known = known_base(&game.key, &st);
    // While the version it is at isn't at hand, it is read only when a
    // folder isn't there: otherwise no file can be missing unseen.
    let not_there = if known.is_none() { snapshot::not_there(game, &local) } else { Vec::new() };
    if plain && known.is_none() && not_there.is_empty() {
        return Ok(local);
    }
    let Some(from) = (match known {
        Some(m) => Some(m),
        None => carry_source(cloud, game, &st, line, &local)?,
    }) else {
        // With the line read, it has no version any more, and those files
        // went with them. Without it (the cloud can't be reached, and the
        // version this device is at wasn't kept), a version made now would
        // lack them, and take them from every device that syncs it.
        if !left_out.is_empty() && (cloud.is_none() || line.is_none()) {
            bail!(crate::tr!(
                "「{}」上次同步的版本里有 {} 个文件不在这台设备的存档位置里，新的版本要原样带上它们，这要先连上云端。连上以后再同步",
                "{1} file(s) of the version of \"{0}\" this device synced last are not among its saves here. A new version takes them over as they are, and that needs the cloud first. Sync again once it can be reached",
                game.name,
                left_out.len()
            ));
        }
        // Nothing says what was in the folders that aren't there: a version
        // made now doesn't speak for them ([`snapshot::scanned`]),
        // and the other devices keep what they have in them.
        local.unread = not_there;
        return Ok(local);
    };
    let unseen = if complete { Vec::new() } else { unseen_of(game, &from, &local, &left_out)? };
    if plain && unseen.is_empty() {
        return Ok(local);
    }
    carrying_from(cloud, game, line, &from, &left_out, &unseen, fetch, local)
}

/// For files handed to this device for a version of `game` that shares
/// another platform's line through a rule (a Switch's, over the local
/// network): the other platform's files of version `from` of the line (its
/// newest when `from` is none or not there) that a version of these files
/// takes over. By reference ([`queue_files_carrying`](super::queue_files_carrying)), and as content where
/// they have to be packed anew ([`carry`]). Nothing for any other game.
pub fn carried_for(cloud: &Cloud, game: &GameEntry, line: &OpenLine, from: Option<&str>) -> Result<(Vec<FileRef>, Vec<(String, Vec<u8>)>)> {
    if crate::join::by_rule(game).is_none() {
        return Ok((Vec::new(), Vec::new()));
    }
    let view = &line.view;
    let Some(id) = from.filter(|id| view.get(id).is_some()).or_else(|| view.head_entries().last().map(|h| h.id.as_str())) else {
        return Ok((Vec::new(), Vec::new()));
    };
    let manifest = saves::manifest(cloud.files(), &line.place, view, id)?;
    let (refs, files) = carry(Some(cloud), game, Some((&line.place, view)), &manifest, &[], true)?;
    let mut content = Vec::with_capacity(files.len());
    for f in files {
        content.push((f.path.clone(), moment::read(&f.source)?));
    }
    Ok((refs, content))
}

/// The save scope ([`crate::savelib::save_scope`]) of what a version says it
/// was made on ([`platform`](super::platform)); `None` when it doesn't say.
pub(super) fn scope_of_platform(platform: &str) -> Option<String> {
    let (kind, rest) = platform.split_once(':').unwrap_or((platform, ""));
    match kind {
        "pc" => Some("pc".to_string()),
        "console" if !rest.is_empty() => Some(rest.to_string()),
        "emu" | "recomp" => {
            crate::adapters::find(rest).map(|_| crate::savelib::save_scope(&GameEntry { adapter: Some(rest.to_string()), ..Default::default() }))
        }
        _ => None,
    }
}

/// The game version that wrote the saves of `game` on this device, when its
/// cross-platform rule says an older game can't load a save a newer one
/// wrote (`newerOnly`). `None` otherwise, or when it can't be read.
pub fn saves_version(game: &GameEntry) -> Option<String> {
    crate::crosssaves::rule_for(game).filter(|r| r.newer_only)?;
    let local = snapshot::local_state(game).ok()?;
    crate::crosssaves::local_version(game, &local.files, &local.roots)
}

/// Whether a version of the line (made on `platform` by game version
/// `version`) was saved on another platform by a newer game than the one
/// that wrote the saves here (`here`, [`saves_version`]), and the game's rule
/// says an older game can't load it. Unknown versions or platforms never
/// are. Versions of the same platform are not compared: they get the game's
/// updates the same way (a store updates them), and the saves here may be
/// older than the game installed.
pub fn too_new(game: &GameEntry, here: Option<&str>, platform: &str, version: Option<&str>) -> bool {
    let Some(rule) = crate::crosssaves::rule_for(game) else { return false };
    let other = scope_of_platform(platform).is_some_and(|s| s != crate::savelib::save_scope(game));
    other && crate::crosssaves::too_new(rule, version, here)
}
