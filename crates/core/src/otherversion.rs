//! Saves of another version of a game, where they can't be used.
//!
//! The Xbox app keeps a game's saves in containers of its own ([`crate::wgs`]);
//! the game's versions from Steam, Epic and GOG keep theirs in ordinary
//! files, and none of them reads the other kind. They are one game in the
//! library and one card in the cloud, each with a save line of its own; what
//! takes progress across is 「存档转换」 or folders the user confirmed
//! ([`crate::bind`]).
//!
//! When a game of the library is linked to the wrong install all the same
//! (the Xbox app's program for the game whose saves are the Steam version's),
//! nothing is mixed up:
//!
//! - Its saves don't go into the line ([`into_line`]).
//! - A version of the other kind isn't written here ([`fits`]).
//! - One that got into the line before (Ludonimbus 1.0 let it) is no newest
//!   version of it ([`look`]), and what is uploaded next goes over it.
//!
//! A line says which kind of install began it ([`crate::cloud::v2::Line::kind`]);
//! this device has that in its copy of the cloud's list ([`savelib::Cached`]).
//! Versions are told apart by their files, never by their names: an Xbox app
//! game that keeps the very files its Steam version does is nothing to stand
//! in the way of. One without any of them is another version, also when it
//! has no saves here yet: the other version's may be here all the same, and
//! what this one doesn't see wouldn't be kept before it is written over.

use crate::cloud::line::{self, LineView};
use crate::cloud::saves::{self, Place};
use crate::cloud::upgrade::line_kind;
use crate::cloud::v2::IndexEntry;
use crate::cloud::Cloud;
use crate::config::{AppConfig, GameEntry};
use crate::snapshot::LocalState;
use crate::vv::Vv;
use crate::{savelib, stores, wgs};
use anyhow::{bail, Result};
use std::collections::HashSet;

/// The stores whose version of a game keeps its saves in ordinary files.
const FILES: [&str; 3] = ["steam", "epic", "gog"];

const XBOX: &str = "xbox";

fn in_files(kind: &str) -> bool {
    FILES.contains(&kind)
}

/// Installs of the kinds `a` and `b` are versions of a game that keep their
/// saves differently, unless their files say otherwise: the Xbox app's, and
/// the one of a store that keeps ordinary files.
fn apart(a: &str, b: &str) -> bool {
    (a == XBOX && in_files(b)) || (in_files(a) && b == XBOX)
}

/// Whether a version has any of the files another has.
fn share_a_file<'a>(a: impl Iterator<Item = &'a str>, b: impl Iterator<Item = &'a str>) -> bool {
    let norm = |p: &str| p.replace('\\', "/").to_lowercase();
    let a: HashSet<String> = a.map(norm).collect();
    b.map(norm).any(|p| a.contains(&p))
}

/// Whether all of a version's files are in the Xbox app's containers. One
/// that keeps ordinary files beside them isn't told apart: those may be what
/// the other versions have.
pub fn only_containers<'a>(paths: impl Iterator<Item = &'a str> + Clone) -> bool {
    let dirs: Vec<String> = wgs::user_dirs(paths.clone()).into_iter().map(|d| format!("{}/", d.to_lowercase())).collect();
    !dirs.is_empty() && paths.map(|p| p.replace('\\', "/").to_lowercase()).all(|p| dirs.iter().any(|d| p.starts_with(d)))
}

fn local_paths(local: &LocalState) -> impl Iterator<Item = &str> + Clone {
    local.files.iter().map(|f| f.logical.as_str())
}

/// What kind of install began the line, as far as this device knows.
pub fn kind_of_line(cfg: &AppConfig, place: &Place) -> Option<String> {
    savelib::cached(cfg).line_kinds.get(place.dir()).cloned()
}

fn not_this_line(line: &str, here: &str) -> String {
    crate::tr!(
        "云端这条存档是 {line} 版的，这里的是 {here} 版的，两边的存档不通用：没有上传，也没有写入。换成 {line} 版的程序，或者「不再管理」后重新导入",
        "These saves in the cloud are the {line} version's, the ones here the {here} version's. Neither uses the other's: nothing was uploaded or written. Choose the {line} version's program, or stop managing it and import it again"
    )
}

/// Why the saves of `game` here don't belong on a line that installs of the
/// kind `kind` began. `None`: nothing says they don't.
pub fn into_line(game: &GameEntry, kind: Option<&str>, local: &LocalState) -> Option<String> {
    let store = kind.filter(|k| in_files(k))?;
    // Bindings read the containers as the line's files.
    (game.bind.is_empty() && only_containers(local_paths(local))).then(|| not_this_line(stores::name(store), stores::name(XBOX)))
}

/// Whether a version with the files `theirs`, on a line that installs of the
/// kind `line` began, can be written for `game` as it is. An error says whose
/// it is.
pub fn fits(game: &GameEntry, line: Option<&str>, theirs: &[&str], local: &LocalState) -> Result<()> {
    if !game.bind.is_empty() {
        return Ok(());
    }
    let kind = line_kind(game);
    let has_containers = || !wgs::user_dirs(theirs.iter().copied()).is_empty();
    let xbox = match () {
        _ if in_files(&kind) && only_containers(theirs.iter().copied()) => true,
        _ if kind == XBOX && only_containers(local_paths(local)) && !has_containers() => false,
        // Another version's line, and none of the files are this one's.
        _ if line.is_some_and(|l| apart(l, &kind)) && !share_a_file(theirs.iter().copied(), local_paths(local)) => line == Some(XBOX),
        _ => return Ok(()),
    };
    if xbox {
        bail!(crate::tr!(
            "这一份是 Xbox 版的存档，这里用不了，没有写入。要把进度用过来，用「存档转换」",
            "This save is the Xbox version's. It can't be used here, so nothing was written. To bring its progress over, use \"Save conversion\""
        ));
    }
    bail!(crate::tr!(
        "这一份不是 Xbox 版的存档，这里用不了，没有写入。要把进度用过来，用「存档转换」",
        "This save isn't the Xbox version's. It can't be used here, so nothing was written. To bring its progress over, use \"Save conversion\""
    ));
}

/// A line as the install of `game` here sees it.
pub struct Look {
    /// The line without the newest versions that are another version's.
    pub view: LineView,
    /// What those left out are at: an upload goes over them too.
    pub over: Vec<Vv>,
    /// Why the line isn't this install's at all.
    pub wrong: Option<String>,
}

/// Look at the line at `place` (`view`) for `game`, whose saves here are
/// `local`. A version's files are only read where its platform says it may
/// be another's.
pub fn look(cfg: &AppConfig, cloud: &Cloud, game: &GameEntry, place: &Place, view: LineView, local: &LocalState) -> Look {
    let mut out = Look { view, over: Vec::new(), wrong: None };
    let Some(kind) = kind_of_line(cfg, place).filter(|_| game.bind.is_empty()) else { return out };
    let here = line_kind(game);
    let files_of = |view: &LineView, e: &IndexEntry| -> Option<Vec<String>> {
        Some(saves::manifest(cloud.files(), place, view, &e.id).ok()?.files.into_iter().map(|f| f.path).collect())
    };
    let of_xbox = |e: &IndexEntry| e.platform == "pc:xbox";
    if apart(&kind, &here) {
        // Against the newest version of the line's own kind.
        let own = out.view.snapshots.iter().rev().filter(|e| !e.is_side()).find(|e| of_xbox(e) == (kind == XBOX));
        let others = match own.and_then(|e| files_of(&out.view, e)) {
            Some(files) => !share_a_file(files.iter().map(String::as_str), local_paths(local)),
            None => into_line(game, Some(&kind), local).is_some(),
        };
        out.wrong = others.then(|| not_this_line(stores::name(&kind), stores::name(&here)));
    } else if in_files(&kind) {
        out.wrong = into_line(game, Some(&kind), local);
        let theirs = |view: &LineView, e: &IndexEntry| {
            of_xbox(e)
                && files_of(view, e).is_some_and(|files| {
                    let paths = || files.iter().map(String::as_str);
                    only_containers(paths()) || (!local.is_empty() && !share_a_file(paths(), local_paths(local)))
                })
        };
        while out.wrong.is_none() {
            let Some(at) = out.view.heads.iter().copied().find(|&i| out.view.snapshots.get(i).is_some_and(|e| theirs(&out.view, e))) else { break };
            out.over.push(out.view.snapshots[at].vv.clone());
            out.view = without(&out.view, at);
        }
    }
    out
}

/// The line without the version at `at`: what it was built on is the newest
/// again.
fn without(view: &LineView, at: usize) -> LineView {
    let mut v = view.clone();
    v.snapshots.remove(at);
    if at < v.places.len() {
        v.places.remove(at);
    }
    v.heads = line::heads_of(&v.snapshots);
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snapshot::LocalFile;

    const WGS: &str = "localappdata/Packages/Pub.Game_x/SystemAppData/wgs/000901FDEA947BAA_0000000000000000000000006E9EB5D6";

    fn containers() -> Vec<String> {
        vec![
            format!("{WGS}/containers.index"),
            format!("{WGS}/8F58138D093A4B709EC387DF9E00158C/container.4"),
            format!("{WGS}/8F58138D093A4B709EC387DF9E00158C/CDC231AC8DB3414C8DA4E573C902540C"),
        ]
    }

    const FILES_OF_STEAM: &str = "localappdata/Game_Proto/Saved/SaveGames/76561199396602582/Main.sav";

    fn local(paths: &[String]) -> LocalState {
        let files = paths.iter().map(|p| LocalFile { logical: p.clone(), abs: p.into(), size: 1, mtime: 0 }).collect();
        LocalState {
            files,
            entries: Vec::new(),
            hash: "h".into(),
            total_size: 1,
            roots: Default::default(),
            carried: Vec::new(),
            carried_files: Vec::new(),
            left_out: Vec::new(),
        }
    }

    fn steams() -> GameEntry {
        GameEntry { key: "g".into(), store: Some(Default::default()), ..Default::default() }
    }

    #[test]
    fn containers_are_told_from_files() {
        let only = |paths: &[String]| only_containers(paths.iter().map(String::as_str));
        assert!(only(&containers()));
        assert!(!only(&[FILES_OF_STEAM.to_string()]));
        // Ordinary files beside them: what the other versions may have too.
        let mut both = containers();
        both.push("saved-games/Game/slot0/profile.bin".into());
        assert!(!only(&both) && !only(&[]));
    }

    #[test]
    fn containers_stay_out_of_a_line_of_files() {
        let g = GameEntry { key: "g".into(), ..Default::default() };
        let (xbox, files) = (local(&containers()), local(&[FILES_OF_STEAM.to_string()]));
        for kind in FILES {
            assert!(into_line(&g, Some(kind), &xbox).is_some(), "{kind}");
            assert!(into_line(&g, Some(kind), &files).is_none(), "{kind}");
        }
        // Its own line, one that doesn't say, one read through bindings.
        for kind in [Some("xbox"), Some("pc"), None] {
            assert!(into_line(&g, kind, &xbox).is_none(), "{kind:?}");
        }
        let bound = GameEntry { bind: vec![crate::bind::Bind { codec: crate::bind::Codec::Wgs, ..Default::default() }], ..g };
        assert!(into_line(&bound, Some("steam"), &xbox).is_none());
    }

    #[test]
    fn a_version_of_the_other_kind_is_not_written() {
        let (xbox, files) = (containers(), vec![FILES_OF_STEAM.to_string()]);
        let fits = |g: &GameEntry, line: &str, theirs: &[String], here: &[String]| {
            super::fits(g, Some(line), &theirs.iter().map(String::as_str).collect::<Vec<_>>(), &local(here))
        };
        // Steam's version: its own, not the Xbox app's, with saves here or none.
        assert!(fits(&steams(), "steam", &files, &files).is_ok());
        assert!(fits(&steams(), "steam", &files, &[]).is_ok());
        assert!(fits(&steams(), "steam", &xbox, &files).is_err());
        assert!(fits(&steams(), "steam", &xbox, &[]).is_err());
        // Nor from the Xbox version's line, where a version may have ordinary files too.
        let mut both = containers();
        both.push("saved-games/Game/profile.bin".into());
        assert!(fits(&steams(), "xbox", &both, &files).is_err());
        assert!(fits(&steams(), "xbox", &both, &[]).is_err());
        // The same files in both versions.
        assert!(fits(&steams(), "xbox", &files, &files).is_ok());
        // Nothing says what a game of no known store is.
        assert!(fits(&GameEntry::default(), "steam", &xbox, &[]).is_ok());
    }
}
