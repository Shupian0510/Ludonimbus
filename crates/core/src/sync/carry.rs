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
//! The version they come from may miss a pack. Whether one of them is gone
//! with it is asked where packs are judged ([`crate::cloud::whereabouts`]):
//! no mark is proof of it ([`in_doubt`]).
//!
//! And a version another platform's newer game wrote may be one the game
//! here can't load ([`too_new`]); a sync nobody chose leaves it in the cloud
//! (`run`).

use super::queue::queued_one;
use super::{base_file, log, remember_base};
use crate::cloud::line::LineView;
use crate::cloud::saves::{self, Place};
use crate::cloud::v2::{self, FileRef, IndexEntry, Manifest, MarkRef};
use crate::cloud::whereabouts::{Search, Taken};
use crate::cloud::{packs, Cloud, OpenLine};
use crate::config::GameEntry;
use crate::snapshot::{self, LocalState};
use crate::state::{self, GameState};
use crate::{converted, moment, paths};
use anyhow::{bail, Result};
use std::collections::HashSet;
use std::path::PathBuf;

/// The manifest of the version this device is at on the game's line, when
/// this device kept it ([`remember_base`]).
pub(super) fn known_base(key: &str, st: &GameState) -> Option<Manifest> {
    let manifest: Manifest = serde_json::from_slice(&moment::read(base_file(key)).ok()?).ok()?;
    (Some(&manifest.id) == st.last_synced_id.as_ref()).then_some(manifest)
}

/// The version of the line a new version carries over from the files this
/// device doesn't hold, when this device didn't keep the one it is at
/// ([`known_base`]): that one, else the line's newest. One read; the one
/// this device is at is then kept.
fn carry_source(cloud: Option<&Cloud>, game: &GameEntry, st: &GameState, line: Option<(&Place, &LineView)>) -> Result<Option<Manifest>> {
    let (Some(cloud), Some((place, view))) = (cloud, line) else { return Ok(None) };
    let at = st.last_synced_id.as_deref().filter(|id| view.get(id).is_some());
    let Some(id) = at.or_else(|| view.head_entries().last().map(|h| h.id.as_str())) else { return Ok(None) };
    let manifest = saves::manifest(cloud.files(), place, view, id)?;
    if at.is_some() {
        remember_base(&game.key, Some(&manifest));
    }
    Ok(Some(manifest))
}

fn carried_dir(key: &str) -> PathBuf {
    paths::data_dir().join("carried").join(key)
}

/// `f`, a file of version `id`, when it was fetched to be packed anew and is
/// still on this device as the version has it.
fn kept(key: &str, id: &str, f: &FileRef) -> Option<packs::LocalFile> {
    let at = snapshot::resolve_in(&carried_dir(key).join(id), &f.path).ok()?;
    packs::LocalFile::from_disk(f.path.clone(), at).ok().filter(|l| l.size == f.size && (f.hash.is_empty() || l.hash == f.hash))
}

/// Keep the files of version `id` that were fetched into `files`. Only the
/// version at hand is kept.
fn keep(key: &str, id: &str, files: &std::path::Path) -> Result<()> {
    let _ = moment::remove_dir_all(carried_dir(key));
    std::fs::create_dir_all(carried_dir(key))?;
    moment::rename(files, carried_dir(key).join(id))?;
    Ok(())
}

/// What a new version can't take over by reference from one that may miss a
/// pack: files of it that are not here, by their paths in the line.
#[derive(Default)]
struct Doubted {
    /// Their pack is gone, or was put back without them.
    lost: Vec<String>,
    /// Their pack is there, and can't be pointed into: packed anew
    /// ([`carry`]).
    anew: Vec<String>,
}

/// What became of `paths`, files of `from` that are not here, when `from` may
/// miss a pack: it is marked (`mark`), or in the line no longer (nobody could
/// make it whole and it was let go, or it was deleted; its mark is gone then).
/// That alone says nothing about them. A mark may be about another pack,
/// whoever wrote it may not have known every folder of the game, and the pack
/// may be back. So each is looked for ([`Search`]):
///
/// - Its pack is gone, and so is the file.
/// - Nobody can tell, or the look fails: it goes along by reference, as in a
///   version made without a connection, and the new version waits until
///   somebody can ([`saves::publish`]).
/// - Its pack is there, and the mark names another: by reference, as from any
///   other version.
/// - Its pack is there, and the mark names it or is gone: it may have been put
///   back without the file, which no listing shows. What it has is fetched
///   once (`fetch`), kept on this device and packed anew.
fn in_doubt(
    cloud: &Cloud,
    key: &str,
    (place, view): (&Place, &LineView),
    from: &Manifest,
    mark: Option<&MarkRef>,
    paths: &[String],
    fetch: bool,
) -> Result<Doubted> {
    use std::collections::{BTreeMap, BTreeSet};
    let mut out = Doubted::default();
    let named = lowercase(paths);
    let mut by_pack: BTreeMap<String, Vec<&FileRef>> = BTreeMap::new();
    for f in from.files.iter().filter(|f| named.contains(&f.path.to_lowercase())) {
        by_pack.entry(f.pack.clone().unwrap_or_else(|| from.id.clone())).or_default().push(f);
    }
    // One this build can't read: `carry` says that it needs a newer one.
    if by_pack.is_empty() || !from.unsupported().is_empty() {
        return Ok(out);
    }
    let cards = cloud.cards(place);
    let mut search = Search::new(cloud.files(), place, &cards);
    // A version of 0.6 has its zip in one place only, where `take` looks.
    let old = from.v < v2::LAYOUT;
    let mut looked = || -> Result<(BTreeSet<String>, bool)> {
        let missing = if old { BTreeSet::new() } else { search.missing(from, by_pack.keys().cloned().collect())? };
        let gone = !missing.is_empty() && search.unsure(from)?.is_none();
        Ok((missing, gone))
    };
    let failed = |what: &str, why: anyhow::Error| log(format!("{key}: looking {what}, which {} may miss, failed: {why:#}", from.id));
    let (missing, gone) = match looked() {
        Ok(known) => known,
        Err(e) => {
            if fetch {
                failed("for the packs", e);
            }
            return Ok(out);
        }
    };
    let paths_of = |files: &[&FileRef]| files.iter().map(|f| f.path.clone()).collect::<Vec<_>>();
    if gone {
        out.lost.extend(missing.iter().flat_map(|pack| paths_of(&by_pack[pack])));
    }
    let doubted = |pack: &String| mark.is_none_or(|m| m.missing.is_empty() || m.missing.contains(pack));
    by_pack.retain(|pack, _| !missing.contains(pack) && doubted(pack));
    out.anew = by_pack.values().flat_map(|files| paths_of(files)).collect();
    if !fetch || by_pack.values().flatten().all(|f| kept(key, &from.id, f).is_some()) {
        return Ok(out);
    }
    let work = saves::Workspace::new(&paths::staging_dir())?;
    let (into, zip) = (work.path().join("files"), work.path().join("pack.zip"));
    let beside = || place.dirs.iter().find(|d| old && v2::legacy_key(d).is_some()).map(String::as_str);
    let dir = place.dir_of(view, &from.id).or_else(beside).unwrap_or(place.dir());
    for (pack, files) in &by_pack {
        let why = match search.take(dir, from, pack, files, &into, &zip) {
            Ok(Taken::From(_)) => continue,
            Ok(Taken::Damaged(_, has)) => {
                out.lost.extend(files.iter().filter(|f| !has.contains_key(&f.path)).map(|f| f.path.clone()));
                continue;
            }
            Ok(Taken::Missing(gone)) if gone.is_certain() => {
                out.lost.extend(paths_of(files));
                continue;
            }
            Ok(Taken::Missing(unsure)) => unsure.into(),
            Err(e) => e,
        };
        // It is listed, and nothing more is known.
        failed(&format!("into {pack}"), why);
        out.anew.retain(|p| !files.iter().any(|f| f.path == *p));
    }
    if into.is_dir() {
        keep(key, &from.id, &into)?;
    }
    Ok(out)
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
/// this device, and a new version packs them anew. So are those among
/// `not_here` that `anew` names, which are kept already ([`in_doubt`]).
/// Without them at hand they are named without a pack: enough to compare, and
/// a version made of them can't be put together (the error says which file is
/// missing) rather than leave them out.
pub(super) fn carry(
    cloud: Option<&Cloud>,
    game: &GameEntry,
    line: Option<(&Place, &LineView)>,
    from: &Manifest,
    not_here: &[String],
    anew: &[String],
    fetch: bool,
) -> Result<(Vec<FileRef>, Vec<packs::LocalFile>)> {
    let by_rule = crate::join::by_rule(game).is_some();
    let (named, anew) = (lowercase(not_here), lowercase(anew));
    let theirs: Vec<&FileRef> =
        from.files.iter().filter(|f| (by_rule && crate::bind::to_local(&game.bind, &f.path).is_none()) || named.contains(&f.path.to_lowercase())).collect();
    if theirs.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    let by_reference = from.v >= v2::LAYOUT && from.unsupported().is_empty();
    let (there, theirs): (Vec<&FileRef>, Vec<&FileRef>) = theirs.into_iter().partition(|f| by_reference && !anew.contains(&f.path.to_lowercase()));
    let mut refs: Vec<FileRef> = there.into_iter().map(|f| FileRef { pack: Some(f.pack.clone().unwrap_or_else(|| from.id.clone())), ..f.clone() }).collect();
    let kept = |f: &FileRef| kept(&game.key, &from.id, f);
    let mut have: Vec<packs::LocalFile> = theirs.iter().filter_map(|f| kept(f)).collect();
    if have.len() < theirs.len() && fetch && !by_reference {
        if let (Some(cloud), Some((place, view))) = (cloud, line.filter(|(_, v)| v.get(&from.id).is_some())) {
            let work = paths::staging_dir().join(format!("carry-{}", ulid::Ulid::new()));
            let only: Vec<String> = theirs.iter().map(|f| f.path.clone()).collect();
            let got = saves::fetch(cloud.files(), place, view, from, Some(&only), &work.join("files"), &work.join("packs"))
                .and_then(|_| keep(&game.key, &from.id, &work.join("files")));
            let _ = moment::remove_dir_all(&work);
            got?;
            log(format!("{}: fetched {} file(s) this device doesn't hold from {} to carry over", game.key, theirs.len(), from.id));
            have = theirs.iter().filter_map(|f| kept(f)).collect();
        }
    }
    refs.extend(theirs.into_iter().filter(|f| !have.iter().any(|h| h.path == f.path)).map(|f| FileRef { pack: None, ..f.clone() }));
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
/// Of a version that is marked as missing a pack, or that left the line, some
/// of them may be gone ([`in_doubt`]). This device can't put those back, and
/// a version that names them could never be complete. The saves here then go
/// on without them, without saying that they were deleted
/// ([`LocalState::given_up`], [`LocalState::unread`]), and a device that has
/// them brings them back with its next version. Another platform's files go
/// along even so.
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
    let mut not_here = [left_out, unseen].concat();
    let Doubted { lost, anew } = match (cloud, line, line.and_then(|(_, view)| view.get(&from.id))) {
        (Some(cloud), Some(line), Some(IndexEntry { incomplete: Some(mark), .. })) => in_doubt(cloud, &game.key, line, from, Some(mark), &not_here, fetch)?,
        // One made here that waits isn't in the line yet.
        (Some(cloud), Some(line), None) if queued_one(&game.key, &from.id)?.is_none() => in_doubt(cloud, &game.key, line, from, None, &not_here, fetch)?,
        _ => Doubted::default(),
    };
    if !lost.is_empty() {
        if fetch {
            log(format!("{}: {} file(s) of {} that are not here are gone from the cloud, and not taken over", game.key, lost.len(), from.id));
        }
        let gone = lowercase(&lost);
        not_here.retain(|p| !gone.contains(&p.to_lowercase()));
        if unseen.iter().any(|p| gone.contains(&p.to_lowercase())) {
            local.unread = snapshot::not_there(game, &local);
        }
    }
    let (refs, files) = carry(cloud, game, line, from, &not_here, &anew, fetch)?;
    let taken = |among: &[String]| -> Vec<String> {
        let among = lowercase(among);
        refs.iter().map(|f| &f.path).chain(files.iter().map(|f| &f.path)).filter(|p| among.contains(&p.to_lowercase())).cloned().collect()
    };
    let (left_out, unseen) = (taken(left_out), taken(unseen));
    let along = lowercase(&[left_out.as_slice(), unseen.as_slice()].concat());
    let mut given_up = std::mem::take(&mut local.given_up);
    given_up.extend(lost);
    given_up.retain(|p| !along.contains(&p.to_lowercase()));
    Ok(LocalState { left_out, unseen, given_up, ..local.carrying(refs, files) })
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
        None => carry_source(cloud, game, &st, line)?,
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
    let (refs, files) = carry(Some(cloud), game, Some((&line.place, view)), &manifest, &[], &[], true)?;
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
