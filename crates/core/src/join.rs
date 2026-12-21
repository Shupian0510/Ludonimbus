//! Sharing a save line with another version of the game: what a switch in
//! the game page's 「同步」 row does ([`crate::versions`];
//! docs/archive/plan-positioning.md, sections 2 and 3;
//! docs/archive/plan-v2.md, section 6).
//!
//! The same version on another device (the same kind of install, keeping
//! the same files) joins that version's line by itself
//! ([`crate::cloud::library::line_to_join`]). Another version takes part in
//! it through bindings: which of the line's folders is which folder here
//! ([`fitting`]). Two kinds of versions do so from their first sync on
//! ([`auto`]; the owner's decision of 2026-12-12: what the app's rules
//! support is on by default, and the user can turn it off): those of one
//! Switch title (the console and its emulators keep the very same files),
//! and those whose cross-platform rule says that the two platforms keep the
//! same files. Any other version (another store's) gets a line of its own on
//! the same card, and the user turns on sharing.
//!
//! - [`suggestion`]: the line it could share, worked out from the line's
//!   newest version and the saves on this device. Nothing changes. The
//!   launch wrapper asks with it when another version has newer progress.
//! - [`accept`]: the card says that this version syncs on that line from
//!   here on ([`crate::cloud::v2::SyncChoice`]), with the bindings for this
//!   kind of install, so every device that has it does; here it reads and
//!   writes the line through them at once. The sync that follows is a first
//!   sync with the line: the same saves on both sides are simply in sync, an
//!   older version of the line here is replaced by the newest, and anything
//!   else is a conflict the user settles ([`Outcome::Conflict`]).
//! - [`decline`]: not suggested again; the version keeps its own line.
//! - [`leave`]: back to the line of its own version, on every device that
//!   has it, and the line it leaves is not suggested again. [`accept`] takes
//!   that back.
//!
//! Files of the version outside the bound folders stay where they are and
//! are no longer uploaded; the suggestion lists them. A line that has a file
//! this version has no folder for is not joined, and a version that meets
//! one later stops before anything is written ([`NoPlace`]).
//!
//! The Xbox app's version takes part the same way through its save
//! containers: its files are the containers' files under the names the
//! other versions use, and its bindings say so ([`bind::Codec::Wgs`]).
//! Writing into the containers is experimental and only done when the user
//! asks for it (`sync`'s rule for syncs nobody chose).
//!
//! **Bindings a rule gives.** A game with a cross-platform rule
//! (`rules/games/`, [`crosssaves`]) keeps the same save files on
//! the rule's platforms, in the rule's folder on each. Its version on one
//! platform shares the line of another ([`supported`]), and the
//! bindings come from the rule, not from comparing file names: the
//! rule's folder in the line, the rule's folder here, and only the files the
//! rule names ([`Bind::files`]). Such a version ([`by_rule`]) shares a line
//! that also holds files of the other platform (its settings, a Switch
//! game's device save): those are not its files. It doesn't fetch them, has
//! no place for them, and a version it uploads carries them over unchanged
//! from the version it is based on (`sync`).
//!
//! Where each install names that folder itself ([`Rule::per_install`]: the
//! account id a recompilation makes up), the folder here is looked for anew
//! whenever the game's saves are about to be read or written
//! ([`at_its_folder`], [`folder_ready`]), and the one on the line whenever
//! the line's newest version has another ([`follow_folder`]). While the game
//! hasn't made it, or with more than one, nothing is bound and nothing
//! written.
//!
//! Where the rule gives the two platforms different save formats, the
//! bindings say which ([`bind::Codec::Convert`]): the saves are converted on
//! this version's side with every sync ([`crate::converted`]). That is never on
//! by itself and never suggested: the user turns it on in the 「同步」 row,
//! after converting once by hand ([`versions`]).

use crate::bind::{self, Bind, Proposal};
use crate::cloud::v2::LineBind;
use crate::cloud::{self, library, saves, upgrade, CardVersion, Cloud, CloudGame, LineSpot};
use crate::config::{self, AppConfig, GameEntry};
use crate::crosssaves::{self, InstallFolder, Rule};
use crate::snapshot;
use crate::sync::{self, Ctx, Gate, Outcome};
use crate::{logger, savelib, spec, state, switch, versions, wgs};
use anyhow::{anyhow, bail, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use ts_rs::TS;

/// Whether a version can share a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "JoinFit")]
pub enum Fit {
    /// Every file of the line has a folder here.
    Ready,
    /// This device has no saves of the game yet to compare with: play once.
    NeedsSaves,
    /// The files on the two sides don't correspond: the versions keep their
    /// lines.
    NoMatch,
}

/// A save line a game on this device could share ([`suggestion`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "JoinSuggestion")]
pub struct Suggestion {
    /// The game record to belong to, and the line to ask for there.
    pub record: String,
    pub line: String,
    /// The line's folder ([`crate::cloud::v2::Line::path`]).
    pub dir: String,
    /// Which files the line holds ([`crate::cloud::v2::Line::def`]).
    pub def: String,
    /// The line's newest version: who made it, on what, and when.
    pub device: String,
    pub platform: String,
    pub created_at: DateTime<Utc>,
    /// A user confirmed these bindings on another device.
    pub confirmed: bool,
    pub fit: Fit,
    pub binds: Vec<Bind>,
    /// Files both sides have.
    pub matched: usize,
    /// Files only the line has, and only this device has, in the bound
    /// folders.
    pub only_in_line: usize,
    pub only_here: usize,
    /// Files of the line with no folder here (none when `fit` is ready).
    pub uncovered: Vec<String>,
    /// Files here outside the bound folders: they stay, and are no longer
    /// uploaded once the line is shared.
    pub outside: Vec<String>,
    /// The cross-platform rule, by name, that says the line's versions keep
    /// the same files as this one: the line is another platform's and the
    /// bindings are the rule's. None for bindings worked out from the files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
    /// That other platform, as it is called ("Switch", "PC"). Empty when
    /// the line is of this version's own platform.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub from: String,
    /// Files of the line that are the other platform's, not this version's
    /// (its settings, a device save): they stay on the line as they are.
    #[serde(default)]
    pub others: usize,
}

/// A version of a save line has files this version of the game has no
/// folder for: nothing was written. The user turns syncing with the other
/// version off, and on again to have the folders worked out anew
/// ([`versions::turn`]).
#[derive(Debug)]
pub struct NoPlace {
    pub game: String,
    pub files: Vec<String>,
}

impl std::fmt::Display for NoPlace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let first = self.files.first().map(String::as_str).unwrap_or_default();
        write!(
            f,
            "{}",
            crate::tr!(
                "「{}」同步的存档里有 {} 个文件在这个版本里没有对应的位置（例如 {}）。在游戏页的「同步」里把那个版本关掉再打开，或者一直关着",
                "The saves \"{}\" syncs with have {} file(s) this version has no place for (such as {}). Turn that version off and on again under Sync on the game page, or leave it off",
                self.game,
                self.files.len(),
                first
            )
        )
    }
}

impl std::error::Error for NoPlace {}

pub fn is_no_place(e: &anyhow::Error) -> bool {
    e.chain().any(|c| c.downcast_ref::<NoPlace>().is_some())
}

fn log(msg: impl AsRef<str>) {
    logger::log("join", msg);
}

pub(crate) fn def_of(game: &GameEntry) -> String {
    upgrade::line_def(&CloudGame::from(game))
}

fn suggest(s: Proposal, at: &LineSpot, head: &crate::cloud::v2::IndexEntry, confirmed: bool, fit: Fit) -> Suggestion {
    Suggestion {
        record: at.record.clone(),
        line: at.want.clone(),
        dir: at.path().to_string(),
        def: at.line.def.clone().unwrap_or_default(),
        device: head.device_name.clone(),
        platform: head.platform.clone(),
        created_at: head.created_at,
        confirmed,
        fit,
        binds: s.binds,
        matched: s.matched,
        only_in_line: s.only_in_line,
        only_here: s.only_here,
        uncovered: s.uncovered,
        outside: s.outside,
        rule: None,
        from: String::new(),
        others: 0,
    }
}

/// The cross-platform rule whose bindings a version shares a line through:
/// it has bindings, its saves follow a rule ([`crosssaves::rule_for`]), and
/// the line's side of every binding is the rule's folder for a platform
/// whose lines have another format than the version's own. Bindings worked
/// out from file names ([`bind::propose`]) only ever join a line of the
/// version's own format, so they are never taken for these.
///
/// Worked out, not stored: configurations and game records read and write
/// as before, and every device comes to the same answer.
pub fn by_rule(game: &GameEntry) -> Option<&'static Rule> {
    if game.bind.is_empty() {
        return None;
    }
    let rule = crosssaves::rule_for(game)?;
    let own = savelib::save_scope(game);
    game.bind.iter().all(|b| given(rule, &own, b).is_some()).then_some(rule)
}

/// The platform whose saves are on the line's side of a binding that the
/// rule gives a version of save scope `own`: the binding names the rule's
/// folder for a platform whose lines have another format than the version's
/// own, and moves the files as they are, or converts them between the two
/// formats the rule says the pair has ([`crate::converted`]).
pub(crate) fn given<'r>(rule: &'r Rule, own: &str, b: &Bind) -> Option<&'r str> {
    let format = upgrade::format_of_scope(own);
    let moves = |there: &str| match &b.codec {
        bind::Codec::Files => true,
        bind::Codec::Convert { line, own: here } => crosssaves::conversion(rule, there, own).is_some_and(|(l, o)| l == *line && o == *here),
        _ => false,
    };
    let mut there = rule.folders.keys().map(String::as_str);
    there.find(|s| upgrade::format_of_scope(s) != format && crosssaves::is_folder(rule, s, &b.canon) && moves(s))
}

/// The platform (save scope) whose files are on the line of a version that
/// shares one through its rule ([`by_rule`]).
pub(crate) fn line_scope(game: &GameEntry) -> Option<String> {
    let rule = by_rule(game)?;
    given(rule, &savelib::save_scope(game), game.bind.first()?).map(str::to_string)
}

/// The files among `files` (a version of the game's line) this version
/// holds: all of them, except for a version that shares another platform's
/// line through a rule ([`by_rule`]), which holds those its bindings name.
pub(crate) fn held(game: &GameEntry, files: &[snapshot::FileEntry]) -> Vec<snapshot::FileEntry> {
    match by_rule(game) {
        Some(_) => files.iter().filter(|f| bind::to_local(&game.bind, &f.path).is_some()).cloned().collect(),
        None => files.to_vec(),
    }
}

/// How a platform is called where the app says which one a line is of.
fn platform_name(scope: &str) -> String {
    match scope {
        "switch" => "Switch".to_string(),
        "pc" => "PC".to_string(),
        other => crate::adapters::find(other).map(|a| a.name.clone()).unwrap_or_else(|| other.to_string()),
    }
}

/// The folder that holds the rule's saves among `paths` (a snapshot's, or
/// the version's own scan) on platform `scope`, as the paths write it; the
/// saves must all agree on one. `roots`: where the roots were on the device.
fn rule_folder(rule: &Rule, scope: &str, paths: &[String], roots: &BTreeMap<String, String>) -> Option<String> {
    let mut found: Option<String> = None;
    for p in paths {
        let root = p.split('/').next().unwrap_or_default();
        let Some(rel) = crosssaves::relative(rule, scope, p, roots.get(root).map(String::as_str)) else { continue };
        let dir = p.get(..p.len().checked_sub(rel.len() + 1)?)?.to_string();
        match &found {
            None => found = Some(dir),
            Some(f) if f.eq_ignore_ascii_case(&dir) => {}
            Some(_) => return None,
        }
    }
    found
}

/// The folder of this install for the rule's saves where each install names
/// its own: on disk, and among the version's own paths. `None` when the rule
/// gives the folder a fixed name.
fn own_folder(game: &GameEntry, rule: &Rule) -> Option<(InstallFolder, Option<String>)> {
    let scope = savelib::save_scope(game);
    if !rule.per_install(&scope) {
        return None;
    }
    let roots = spec::resolve_roots(game, &spec::effective(game)).unwrap_or_default();
    let bases: Vec<(String, PathBuf)> = snapshot::bases_here(game)
        .into_iter()
        .filter_map(|b| {
            let (root, rest) = b.split_once('/').unwrap_or((&b, ""));
            let at = spec::resolve_root_name(root, &roots)?;
            let abs = rest.split('/').filter(|c| !c.is_empty()).fold(at, |p, c| p.join(c));
            Some((b.clone(), abs))
        })
        .collect();
    let found = crosssaves::install_folder(rule, &scope, &bases.iter().map(|(_, p)| p.clone()).collect::<Vec<_>>());
    let logical = match &found {
        InstallFolder::One(dir) => bases.iter().find_map(|(logical, base)| {
            if let Ok(below) = dir.strip_prefix(base) {
                let below = below.components().map(|c| c.as_os_str().to_string_lossy().into_owned());
                return Some(std::iter::once(logical.clone()).chain(below).collect::<Vec<_>>().join("/"));
            }
            // The save location is in the folder itself.
            let deeper = base.strip_prefix(dir).ok()?.components().count();
            let parts: Vec<&str> = logical.split('/').collect();
            (parts.len() > deeper + 1).then(|| parts[..parts.len() - deeper].join("/"))
        }),
        _ => None,
    };
    Some((found, logical))
}

/// The rule's folder for `game` on this device, for saves that are written
/// there once ([`crate::transfer`]): as [`crosssaves::folder_on_device`]
/// finds it, or the one folder of this install. `None`: the user says.
pub(crate) fn rule_dir(game: &GameEntry, rule: &Rule, files: &[snapshot::LocalFile], roots: &BTreeMap<String, PathBuf>) -> Option<PathBuf> {
    match own_folder(game, rule) {
        Some((InstallFolder::One(dir), _)) => Some(dir),
        Some(_) => None,
        None => crosssaves::folder_on_device(rule, &savelib::save_scope(game), files, roots),
    }
}

/// Why a version whose install names its save folder itself can't be read or
/// written now. Nothing was.
fn no_folder(game: &GameEntry, found: &InstallFolder) -> anyhow::Error {
    match found {
        // While it syncs with another version its folder can't be changed.
        InstallFolder::Several if !game.bind.is_empty() => anyhow!(crate::tr!(
            "「{}」在这台设备上有好几个存档文件夹，分不清游戏用的是哪一个。先关掉和别的版本的同步，在游戏页的「存档位置」里换成游戏用的那个，再打开同步。什么也没有写入",
            "\"{}\" has several save folders on this device, and nothing says which one the game uses. Turn off syncing with the other version, choose the folder the game uses under \"Save location\" on its page, then turn syncing on again. Nothing was written",
            game.name
        )),
        InstallFolder::Several => anyhow!(crate::tr!(
            "「{}」在这台设备上有好几个存档文件夹，分不清游戏用的是哪一个。在游戏页的「存档位置」里换成游戏用的那个，再试一次。什么也没有写入",
            "\"{}\" has several save folders on this device, and nothing says which one the game uses. Choose the one it uses under \"Save location\" on its page and try again. Nothing was written",
            game.name
        )),
        _ => anyhow!(crate::tr!(
            "「{}」在这台设备上还没有存档文件夹，游戏第一次启动时才会建。启动一次游戏，再同步。什么也没有写入",
            "\"{}\" has no save folder on this device yet: the game makes it when it first starts. Start the game once, then sync. Nothing was written",
            game.name
        )),
    }
}

/// Several folders here could be the game's, for a version that can't be
/// matched with a line because of that ([`Fit::NeedsSaves`]).
pub(crate) fn which_folder(game: &GameEntry) -> Option<anyhow::Error> {
    let (found, _) = own_folder(game, crosssaves::rule_for(game)?)?;
    (found == InstallFolder::Several).then(|| no_folder(game, &found))
}

/// Whether the folder a version reads its line through is there to be read
/// and written: for one whose install names it itself, exactly the one
/// folder it has now. Everything else is always ready: a restore makes a
/// folder whose name is known. What writes saves asks first
/// ([`snapshot::apply`]), so that no folder of an install that is gone is
/// ever made again, and none is picked out of several.
pub(crate) fn folder_ready(game: &GameEntry) -> Result<()> {
    let Some((found, logical)) = by_rule(game).and_then(|rule| own_folder(game, rule)) else { return Ok(()) };
    match logical {
        Some(dir) if game.bind.iter().all(|b| b.local.eq_ignore_ascii_case(&dir)) => Ok(()),
        Some(_) => Err(no_folder(game, &InstallFolder::NotYet)),
        None => Err(no_folder(game, &found)),
    }
}

/// What [`folder_ready`] says when there are several folders: what a check
/// shows. The game not having made one yet is nothing to show.
pub(crate) fn several_folders(game: &GameEntry) -> Option<anyhow::Error> {
    by_rule(game).and_then(|rule| own_folder(game, rule)).filter(|(found, _)| *found == InstallFolder::Several).map(|(found, _)| no_folder(game, &found))
}

/// Whether the game hasn't made the folder its line's saves go into yet
/// ([`folder_ready`]): there is nothing to sync until it has.
pub(crate) fn not_started(game: &GameEntry) -> bool {
    by_rule(game).and_then(|rule| own_folder(game, rule)).is_some_and(|(found, _)| found == InstallFolder::NotYet)
}

/// The game with the save folder of this install as it is now: installed
/// again, it has another one ([`Rule::per_install`]). What this device
/// synced before was about the folder that is gone, so the next sync is a
/// first sync with the line: an install without saves gets the line's, and
/// saves that differ are a conflict the user settles. They never count as
/// the line's saves with files deleted.
pub(crate) fn at_its_folder(game: GameEntry) -> GameEntry {
    let Some((InstallFolder::One(_), Some(dir))) = by_rule(&game).and_then(|rule| own_folder(&game, rule)) else { return game };
    if game.bind.iter().all(|b| b.local.eq_ignore_ascii_case(&dir)) {
        return game;
    }
    let binds: Vec<Bind> = game.bind.iter().map(|b| Bind { local: dir.clone(), ..b.clone() }).collect();
    rebound(&game, binds, "this install keeps its saves in another folder now").unwrap_or(game)
}

/// Note the bindings `binds` for a game whose folder, here or on the line,
/// is another one now; its next sync is a first one.
fn rebound(game: &GameEntry, binds: Vec<Bind>, why: &str) -> Result<GameEntry> {
    let key = game.key.as_str();
    if let Err(e) = sync::start_over_at(key, |g| g.bind = binds.clone()) {
        log(format!("{key}: could not note its folders: {e:#}"));
        return Err(e);
    }
    log(format!("{key}: {why}: {}", binds.iter().map(|b| format!("{} -> {}", b.canon, b.local)).collect::<Vec<_>>().join(", ")));
    Ok(GameEntry { bind: binds, ..game.clone() })
}

/// The folders of installs that hold the rule's saves among the paths of a
/// version of a line of platform `there`.
fn folders_of(rule: &Rule, there: &str, paths: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for p in paths {
        let Some(rel) = crosssaves::relative(rule, there, p, None) else { continue };
        let Some(dir) = p.len().checked_sub(rel.len() + 1).and_then(|n| p.get(..n)) else { continue };
        if !out.iter().any(|d| d.eq_ignore_ascii_case(dir)) {
            out.push(dir.to_string());
        }
    }
    out
}

/// For a version that shares the line of one whose installs name their save
/// folder themselves: the folder in the line's newest version, where that is
/// another one than the bindings say (the user kept another install's saves
/// in a conflict). Read through the old folder the line would look as if all
/// its saves had been deleted. `keep`: note it (a sync; the next one is a
/// first sync then); otherwise only for this look (a check). An error when
/// the version has the saves of several installs.
pub(crate) fn follow_folder(cloud: &Cloud, game: &GameEntry, line: &cloud::OpenLine, keep: bool) -> Result<Option<GameEntry>> {
    let Some(rule) = by_rule(game) else { return Ok(None) };
    let Some(there) = line_scope(game).filter(|s| rule.per_install(s)) else { return Ok(None) };
    let usable = line.view.usable();
    let Some(paths) = usable.head_entries().last().and_then(|head| crate::placement::paths_of(cloud, line, &head.id)) else { return Ok(None) };
    let found = folders_of(rule, &there, &paths);
    let [dir] = &found[..] else {
        if found.is_empty() {
            return Ok(None);
        }
        bail!(crate::tr!(
            "「{}」同步的存档在云端分在 {} 个文件夹里，是不同安装各自的存档，分不清该用哪一份。在游戏页的「同步」里把那个版本关掉，或者在那台设备上恢复一个旧版本。什么也没有写入",
            "The saves \"{}\" syncs with are in {} folders in the cloud, each of another install, and nothing says which to use. Turn that version off under Sync on the game page, or restore an older version on that device. Nothing was written",
            game.name,
            found.len()
        ));
    };
    if game.bind.iter().all(|b| b.canon.eq_ignore_ascii_case(dir)) {
        return Ok(None);
    }
    let binds: Vec<Bind> = game.bind.iter().map(|b| Bind { canon: dir.clone(), ..b.clone() }).collect();
    match keep {
        true => rebound(game, binds, "the line keeps its saves in another install's folder now").map(Some),
        false => Ok(Some(GameEntry { bind: binds, ..game.clone() })),
    }
}

/// This version's folder for the rule's saves, among its own paths: a Switch
/// game's save data is its `nxsave-…` root, known without any file; else
/// where its saves are now (`paths`, `roots`: its own scan), or where the
/// folder is on this device while it has none. A folder each install names
/// itself only when there is exactly one ([`own_folder`]).
fn rule_local(game: &GameEntry, rule: &Rule, paths: &[String], roots: &BTreeMap<String, std::path::PathBuf>) -> Option<String> {
    let scope = savelib::save_scope(game);
    if rule.folders.get(&scope).map(String::as_str) == Some(crosssaves::NXSAVE) {
        return game.saves.iter().find_map(|s| {
            let (root, _) = spec::split_pattern(s).ok()?;
            matches!(switch::parse_root(&root.to_lowercase()), Some((switch::SaveKind::Account, _))).then_some(root)
        });
    }
    if let Some((_, logical)) = own_folder(game, rule) {
        return logical;
    }
    let named: BTreeMap<String, String> = roots.iter().map(|(k, v)| (k.clone(), v.to_string_lossy().into_owned())).collect();
    if let Some(dir) = rule_folder(rule, &scope, paths, &named) {
        return Some(dir);
    }
    let dir = crosssaves::folder_on_device(rule, &scope, &[], roots)?;
    let logical = spec::tokenize(&dir, roots);
    (logical.contains('/') && !logical.starts_with("abs/") && !logical.starts_with("drive-")).then_some(logical)
}

/// The codec through which the version reads a line of format `line_format`
/// where the game's rule gives the two platforms other save formats (Stardew
/// Valley's farms are compressed on the Switch). None when the files move as
/// they are.
fn conversion(rule: &Rule, game: &GameEntry, line_format: &str) -> Option<bind::Codec> {
    let (line, own) = crosssaves::conversion(rule, upgrade::scope_of_format(line_format)?, &savelib::save_scope(game))?;
    Some(bind::Codec::Convert { line, own })
}

/// Bindings another device has for such a version that this build and its
/// rule can use: none of a newer Ludonimbus's, and only ones that convert
/// where, and as, the rule says (`codec`).
fn usable(map: &[Bind], codec: Option<&bind::Codec>) -> bool {
    let as_the_rule_says = match codec {
        Some(codec) => map.iter().all(|b| b.codec == *codec),
        None => !bind::converts(map),
    };
    !map.is_empty() && bind::known(map) && as_the_rule_says
}

/// [`fitting`] for a line of another platform that the game's rule says
/// keeps the same files, or the same progress in another format: the
/// bindings are the rule's. `canon` and `roots`: the files of the line's
/// newest version and where its roots were.
fn by_the_rule(
    game: &GameEntry,
    rule: &Rule,
    at: &LineSpot,
    canon: &[String],
    roots: &BTreeMap<String, String>,
    confirmed: Option<Vec<Bind>>,
    head: &crate::cloud::v2::IndexEntry,
) -> Suggestion {
    let there = upgrade::scope_of_format(&at.line.format).unwrap_or_default().to_string();
    let convert = conversion(rule, game, &at.line.format);
    let (files, own_roots) = snapshot::scan_own(game).unwrap_or_default();
    let unnamed = convert.is_some() && unnamed(game, rule, &files, &own_roots);
    let here: Vec<String> = files.into_iter().map(|f| f.logical).collect();
    let canon_dir = rule_folder(rule, &there, canon, roots).filter(|d| crosssaves::is_folder(rule, &there, d));
    let local_dir = rule_local(game, rule, &here, &own_roots);
    let confirmed = confirmed.filter(|m| usable(m, convert.as_ref()));
    let is_confirmed = confirmed.is_some();
    let binds = match (confirmed, &canon_dir, &local_dir) {
        // A user confirmed them elsewhere: with this device's own folder for
        // the rule where it knows one.
        (Some(map), _, _) => here_for_rule(game, rule, map, local_dir.as_deref()),
        (None, Some(c), Some(l)) => {
            let files = Some(rule.files_for(&there).to_string()).filter(|f| f != "**");
            vec![Bind { canon: c.clone(), local: l.clone(), codec: convert.clone().unwrap_or_default(), files }]
        }
        _ => Vec::new(),
    };
    let fit = match (binds.is_empty(), canon_dir.is_some()) {
        // Nor what they are called.
        (false, _) if unnamed => Fit::NeedsSaves,
        (false, _) => Fit::Ready,
        // The line's saves aren't where the rule says.
        (true, false) => Fit::NoMatch,
        // Where this version's saves go isn't known before it has some.
        (true, true) => Fit::NeedsSaves,
    };
    // Converted files have other names here.
    let mut p = bind::measure(&binds, canon, if convert.is_some() { &[] } else { &here });
    // Not this version's files: the other platform's.
    let others = std::mem::take(&mut p.uncovered).len();
    Suggestion { rule: Some(rule.display_name().to_string()), from: platform_name(&there), others, ..suggest(p, at, head, is_confirmed, fit) }
}

/// Whether nothing says what a converted save is called here: the version's
/// format is one file by a name of its game's, the rule doesn't give it, and
/// there is no save here to take it from.
fn unnamed(game: &GameEntry, rule: &Rule, files: &[snapshot::LocalFile], roots: &BTreeMap<String, std::path::PathBuf>) -> bool {
    let own = savelib::save_scope(game);
    let named = rule.formats.get(&own).and_then(|f| crate::convert::codec(f)).is_some_and(|c| c.needs_file());
    named && !rule.file_names.contains_key(&own) && crosssaves::own_save_names(rule, &own, files, roots).is_empty()
}

/// Bindings of a rule pair confirmed on another device, with this device's
/// own folder for the rule (`local`) where it has one: the line's folder is
/// the same everywhere, this version's folder is this device's. None at all
/// where each install names its folder itself and this one has none to name
/// yet, or several: the other device's folder is never this one's.
fn here_for_rule(game: &GameEntry, rule: &Rule, map: Vec<Bind>, local: Option<&str>) -> Vec<Bind> {
    let own = savelib::save_scope(game);
    let Some(local) = local else { return if rule.per_install(&own) { Vec::new() } else { map } };
    map.into_iter()
        .map(|b| match given(rule, &own, &b) {
            Some(_) => Bind { local: local.to_string(), ..b },
            None => b,
        })
        .collect()
}

/// Why a version can't share a line, whatever files the two have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Never {
    /// The line has no version yet to compare with.
    Empty,
    /// The line holds an Xbox app version's containers as they are: those
    /// are one PC's files, and no other version has them.
    Containers,
    /// Another save format, and no rule says the two keep the same files or
    /// how one becomes the other.
    Format,
}

/// The bindings of a version that keeps its saves at the very paths the line
/// has ([`crate::cloud::v2::Line::def`] is the same: a Switch title in two
/// emulators or on the console, two stores' versions that save in one
/// place): every folder is itself. Known without any saves here.
fn as_they_are(game: &GameEntry, canon: &[String]) -> Vec<Bind> {
    let own = game.saves.iter().filter_map(|s| spec::split_pattern(s).ok()).map(|(root, _)| root);
    let theirs = canon.iter().filter_map(|p| p.split('/').next()).map(str::to_string);
    let mut roots: Vec<String> = Vec::new();
    for root in own.chain(theirs).filter(|r| !r.is_empty()) {
        if !roots.iter().any(|r| r.eq_ignore_ascii_case(&root)) {
            roots.push(root);
        }
    }
    roots.into_iter().map(|r| Bind::files(r.clone(), r)).collect()
}

/// Whether versions that keep the files `def` are known to keep the same
/// ones as `game` by what they are alone: one Switch title, on the console
/// and in every emulator.
fn one_title(game: &GameEntry, def: Option<&str>) -> bool {
    let own = def_of(game);
    own.starts_with("nx:") && def == Some(own.as_str())
}

/// How `game` could take part in the line at `at`, another version's: which
/// of its folders is which folder here, worked out from the line's newest
/// version and the saves on this device. Costs the line's listing and that
/// version's manifest. Nothing changes.
///
/// - Folders confirmed for such versions on another device
///   ([`crate::cloud::v2::Line::binds`]), with the folders of this one.
/// - A line of another platform that the game's cross-platform rule pairs it
///   with gets the rule's bindings ([`by_the_rule`]): the rule's folder in
///   the line's newest version, the rule's folder here, the files the rule
///   names. The line's other files are the other platform's
///   ([`Suggestion::others`]), not files this version lacks a folder for.
///   Where the two have other save formats the bindings convert; not those
///   of an Xbox app version, whose saves are in its containers.
/// - A line that holds the very files this version keeps ([`as_they_are`]).
/// - Else by comparing the file names ([`bind::propose`]).
///
/// An Xbox app version is compared by the files in its containers, under
/// the names the game's other versions use; the bindings into its container
/// folder read and write the containers ([`bind::Codec::Wgs`]).
pub(crate) fn fitting(cloud: &Cloud, game: &GameEntry, at: &LineSpot) -> Result<std::result::Result<Suggestion, Never>> {
    let own_format = upgrade::line_format(&CloudGame::from(game));
    let rule = crosssaves::rule_for(game).filter(|_| at.line.format != own_format);
    if at.line.format != own_format {
        let in_containers = upgrade::line_kind(game) == "xbox";
        match rule {
            Some(rule) if at.rule_pair && !(in_containers && conversion(rule, game, &at.line.format).is_some()) => {}
            _ => return Ok(Err(Never::Format)),
        }
    }
    let view = cloud.peek(&at.place)?;
    let Some(head) = view.head_entries().last().cloned() else { return Ok(Err(Never::Empty)) };
    let manifest = saves::manifest(cloud.files(), &at.place, &view, &head.id)?;
    let canon: Vec<String> = manifest.files.iter().map(|f| f.path.clone()).collect();
    if !wgs::user_dirs(canon.iter().map(String::as_str)).is_empty() {
        return Ok(Err(Never::Containers));
    }
    let confirmed = library::binds_for(&at.line, &def_of(game), Some(&upgrade::line_kind(game))).map(<[_]>::to_vec);
    if let Some(rule) = rule {
        let roots = snapshot::SnapshotMeta::of(&manifest, &game.key, None).roots;
        return Ok(Ok(by_the_rule(game, rule, at, &canon, &roots, confirmed, &head)));
    }
    let (here, containers) = snapshot::scan_named(game).unwrap_or_default();
    // Bindings confirmed elsewhere that this build can use, with the
    // container folders of this device.
    let confirmed = confirmed.filter(|map| bind::known(map)).map(|map| bind::rebase(&map, &containers));
    let is_confirmed = confirmed.is_some();
    let same = at.line.def.as_deref() == Some(def_of(game).as_str());
    if let Some(map) = confirmed.or_else(|| same.then(|| as_they_are(game, &canon))) {
        let p = bind::measure(&map, &canon, &here);
        let fit = if p.uncovered.is_empty() { Fit::Ready } else { Fit::NoMatch };
        return Ok(Ok(suggest(p, at, &head, is_confirmed, fit)));
    }
    let mut p = bind::propose(&canon, &here);
    let read = bind::with_containers(&p.binds, &containers);
    let fit = match (here.is_empty(), p.usable(), &read) {
        (true, _, _) => Fit::NeedsSaves,
        (false, true, Some(_)) => Fit::Ready,
        _ => Fit::NoMatch,
    };
    if let Some(binds) = read {
        p.binds = binds;
    }
    Ok(Ok(suggest(p, at, &head, false, fit)))
}

/// The save line the game could share although it is another version's
/// ([`crate::versions`]), with the folders that correspond. `None`: there is
/// none (no other version of the game in the cloud, or all were declined),
/// or the game shares one through bindings already. Never one its saves
/// would be converted for.
///
/// The first line that fits is the answer; when none does, the first one
/// looked at, with why not. Costs the game records (one listing, when not
/// read within the last minute) and what [`fitting`] costs for each line
/// looked at.
pub fn suggestion(ctx: &Ctx, game: &GameEntry) -> Result<Option<Suggestion>> {
    if !game.bind.is_empty() {
        return Ok(None);
    }
    let cloud = ctx.cloud()?;
    let (def, kind) = (def_of(game), upgrade::line_kind(game));
    let here = cloud.line_path(&game.key)?;
    let mut seen: Vec<String> = Vec::new();
    let mut first: Option<Suggestion> = None;
    for v in cloud.versions(&game.key)?.iter().filter(|v| !v.is(&def, Some(&kind))) {
        let Some(at) = &v.home else { continue };
        if here.as_deref() == Some(at.path()) || seen.iter().any(|p| p == at.path()) || at.line.def.as_ref().is_none_or(|d| game.declined.contains(d)) {
            continue;
        }
        seen.push(at.path().to_string());
        if crosssaves::rule_for(game).is_some_and(|rule| conversion(rule, game, &at.line.format).is_some()) {
            continue;
        }
        let Ok(s) = fitting(cloud, game, at)? else { continue };
        if s.fit == Fit::Ready {
            return Ok(Some(s));
        }
        first.get_or_insert(s);
    }
    Ok(first)
}

/// Change the game's entry in the configuration; the entry afterwards.
pub(crate) fn change(key: &str, f: impl FnOnce(&mut GameEntry)) -> Result<GameEntry> {
    config::update(|c| match c.game_mut(key) {
        Some(g) => {
            f(g);
            Ok(g.clone())
        }
        None => bail!(crate::tr!("没有找到游戏 {key}", "The game {key} wasn't found")),
    })
}

/// Share the line of `s` from here on, through its bindings, and sync with
/// it; so do the versions this one syncs with, and every device that has one
/// of them ([`crate::versions`]). What waits for the cloud is uploaded to
/// the line the game leaves first; when that can't be done now, or the
/// game's card can't be written, nothing changes. The line it leaves stays
/// as it is.
pub fn accept(ctx: &Ctx, game: &GameEntry, s: &Suggestion) -> Result<Outcome> {
    if s.fit != Fit::Ready || s.binds.is_empty() || !game.bind.is_empty() {
        bail!(crate::tr!("这个版本不能和那边的存档一起同步", "This version can't sync with those saves"));
    }
    let _lock = sync::lock_game(&game.key, &Gate::default())?;
    versions::accept(ctx, game, s)
}

/// Don't suggest the line that holds the files `def` to this game again.
pub fn decline(key: &str, def: &str) -> Result<()> {
    change(key, |g| {
        if !g.declined.iter().any(|d| d == def) {
            g.declined.push(def.to_string());
        }
    })?;
    Ok(())
}

/// Stop sharing through bindings: the version goes back to the line of its
/// own (a new one when the cloud has none), on every device that has it, and
/// the line it leaves is not suggested again. That line stays as it is. The
/// sync that follows is a first sync with the line it goes to: saves that
/// differ from that line's newest version are a conflict the user settles,
/// unless nobody went on there since this version left it.
pub fn leave(ctx: &Ctx, game: &GameEntry) -> Result<Outcome> {
    if game.bind.is_empty() {
        bail!(crate::tr!("这个版本没有和别的版本一起同步", "This version doesn't sync with another"));
    }
    let _lock = sync::lock_game(&game.key, &Gate::default())?;
    versions::leave(ctx, game)
}

/// The user is about to change by hand where a game that shares a line
/// through bindings keeps its saves: the folders matched for it no longer
/// say where its files are. As with [`leave`] it goes back to the line of
/// its own version, but nothing is declined (with the new location it may
/// be offered the shared line again) and nothing is synced here: the next
/// sync is a first sync with the line it goes to. What waits for the cloud
/// is uploaded to the line it leaves first; when that can't be done now,
/// nothing changes. Returns whether there was anything to forget.
pub fn forget(ctx: &Ctx, game: &GameEntry) -> Result<bool> {
    if game.bind.is_empty() {
        return Ok(false);
    }
    let key = game.key.as_str();
    let _lock = sync::lock_game(key, &Gate::default())?;
    if !state::game(key).pending.is_empty() || !sync::pending_metas(key).is_empty() {
        sync::flush_queue(ctx.cloud()?, game).map_err(|e| {
            e.context(crate::tr!(
                "还有存档没传到云端，连上云盘以后再改存档位置",
                "Some saves haven't reached the cloud yet. Change the save location once the cloud can be reached"
            ))
        })?;
    }
    sync::start_over_at(key, |g| {
        g.record = None;
        g.bind.clear();
        g.line = Some(library::MAIN_LINE.to_string());
    })?;
    crate::converted::forget(key);
    log(format!("{key}: its save location was changed; it keeps its saves apart again"));
    Ok(true)
}

/// The lines of other versions that the app's rules say hold the same files
/// as `game`'s version: a version that is new to the cloud syncs on one
/// without being asked ([`auto`]).
///
/// - The line of the same Switch title, on the console or in an emulator
///   ([`one_title`]).
/// - The line of the other platform of the game's cross-platform rule, when
///   nothing has to be converted between the two ([`crosssaves::verified`]).
///   Versions whose saves are converted wait for the user
///   ([`versions`]).
pub(crate) fn supported<'a>(game: &GameEntry, versions: &'a [CardVersion]) -> Vec<&'a LineSpot> {
    let (def, kind, own) = (def_of(game), upgrade::line_kind(game), savelib::save_scope(game));
    let rule = crosssaves::rule_for(game);
    let by_rule = |at: &LineSpot| {
        let there = upgrade::scope_of_format(&at.line.format).filter(|_| at.rule_pair);
        rule.zip(there).is_some_and(|(rule, there)| crosssaves::verified(rule, there, &own))
    };
    let mut out: Vec<&LineSpot> = Vec::new();
    for at in versions.iter().filter(|v| !v.is(&def, Some(&kind))).filter_map(|v| v.home.as_ref()) {
        if !out.iter().any(|x| x.path() == at.path()) && (one_title(game, at.line.def.as_deref()) || by_rule(at)) {
            out.push(at);
        }
    }
    out
}

/// The line `game`'s version syncs on (`me`, it among the `versions` of its
/// card): what the card says ([`CardVersion::home`]), and for a version the
/// card knows nothing of yet, the one line the app's rules say holds the
/// same files ([`supported`]). None: it gets a line of its own.
///
/// While Steam Cloud keeps the saves here ([`GameEntry::backup_only`]),
/// always its version's own: what another version makes would never come
/// into them.
pub(crate) fn target<'a>(cfg: &AppConfig, game: &GameEntry, versions: &'a [CardVersion], me: Option<&'a CardVersion>) -> Option<&'a LineSpot> {
    match me {
        _ if game.backup_only() => me.and_then(|v| v.own.as_ref()),
        Some(v) if v.home.is_some() || v.choice.is_some() => v.home.as_ref(),
        _ if !cfg.cross_sync || !game.declined.is_empty() => None,
        // With two to choose from the user says which.
        _ => match supported(game, versions)[..] {
            [at] => Some(at),
            _ => None,
        },
    }
}

/// For a game that has not synced on this device yet: share the line of
/// another version from its first sync on, where that is what its version
/// does. Returns the game's entry as it is from then on.
///
/// - The card says its version syncs there: a user turned that on, or the
///   first device with such a version came there by itself (the line has
///   bindings for it).
/// - The card knows nothing of its version yet, and has exactly one line the
///   app's rules say holds the same files ([`target`]). Not when the user
///   turned this off ([`AppConfig::cross_sync`]).
///
/// Nothing happens for a version that was turned off or has a line of its
/// own, for a game the user declined a line for on this device
/// ([`GameEntry::declined`]), for one that has synced or chosen a line here
/// already, and on a device that keeps its games to itself.
///
/// Done before the sync reads anything, so the whole sync scans and writes
/// through the bindings. No request of its own for bindings the line has:
/// a game that hasn't synced has its record looked for anyway, and both read
/// the game records once. Otherwise it costs what [`fitting`] does, and
/// noting the bindings on the line, once.
///
/// `still` is asked before anything is noted, on the line or here: a sync
/// that goes by the settings it started with (「全部同步」) stops when they
/// no longer say the same ([`crate::sync::Withheld::Changed`]), and that is
/// what this returns then. Bindings noted on the line are the version's from
/// then on, on every device, as those any first device of a version notes.
pub(crate) fn auto(cfg: &AppConfig, cloud: &Cloud, game: &GameEntry, still: &dyn Fn() -> Result<()>) -> Result<Option<GameEntry>> {
    // Nothing was settled or chosen for it yet.
    if !game.bind.is_empty() || game.record.is_some() || game.line.is_some() || !game.declined.is_empty() {
        return Ok(None);
    }
    let key = game.key.as_str();
    let st = state::game(key);
    // Nor while a version that waits can't be read: one may (the sync then
    // stops on it).
    if st.line.is_some() || st.last_synced_id.is_some() || !st.pending.is_empty() || sync::anything_waits(key).unwrap_or(true) {
        return Ok(None);
    }
    if cloud::is_device_line(&cloud.following(key)) {
        return Ok(None);
    }
    let Ok(versions) = cloud.versions(key) else { return Ok(None) };
    let (def, kind) = (def_of(game), upgrade::line_kind(game));
    let me = versions.iter().find(|v| v.is(&def, Some(&kind)));
    let Some(at) = target(cfg, game, &versions, me) else { return Ok(None) };
    // Its own line it finds by itself, unless the record named like its key
    // is another version's: two devices gave theirs one name.
    let own = me.is_some_and(|v| v.owns(at));
    if own {
        let Ok(Some(there)) = cloud.line_path(key) else { return Ok(None) };
        if at.reads(&there) {
            return Ok(None);
        }
    }
    let binds = match library::binds_for(&at.line, &def, Some(&kind)) {
        _ if own => Vec::new(),
        Some(map) => match confirmed_here(game, at, map) {
            Some(binds) => binds,
            None => return Ok(None),
        },
        None => {
            let s = match fitting(cloud, game, at) {
                Ok(Ok(s)) => s,
                Ok(Err(_)) => return Ok(None),
                Err(e) => {
                    log(format!("{key}: looking at the saves of {} failed: {e:#}", at.record));
                    return Ok(None);
                }
            };
            // Never into the Xbox app's containers unasked.
            if s.fit != Fit::Ready || s.binds.is_empty() || bind::has_wgs(&s.binds) {
                return Ok(None);
            }
            still()?;
            let bind = LineBind { def, kind: Some(kind), map: s.binds.clone(), extra: Default::default() };
            if let Err(e) = cloud.set_sync(&at.place.game, &[], &[(at.path().to_string(), bind)]) {
                // The next device with such a version finds it out again.
                log(format!("{key}: could not note the folders on the line: {e:#}"));
            }
            s.binds
        }
    };
    still()?;
    let noted = change(key, |g| {
        g.record = Some(at.record.clone());
        g.bind = binds;
        g.line = (at.want != library::MAIN_LINE).then(|| at.want.clone());
    });
    let entry = match noted {
        Ok(entry) => entry,
        Err(e) => {
            log(format!("{key}: could not note the game's record: {e:#}"));
            return Ok(None);
        }
    };
    if let Some(set) = me.and_then(|v| v.choice.as_ref()) {
        let _ = state::update_game(key, |g| g.choice_at = Some(set.at));
    }
    cloud.know(&entry);
    cloud.follow(key, &at.want);
    log(format!("{key}: syncs with the saves of {} ({})", at.record, at.path()));
    Ok(Some(entry))
}

/// The bindings `map` a line has for versions like `game`, for this device:
/// with its own folders where they differ. None when this build can't use
/// them ([`usable`]): a newer Ludonimbus confirmed them, or one that didn't
/// know that the rule converts the pair's saves. Nor while nothing says what
/// a converted save is called here ([`unnamed`]).
fn confirmed_here(game: &GameEntry, at: &LineSpot, map: &[Bind]) -> Option<Vec<Bind>> {
    let rule = crosssaves::rule_for(game);
    let codec = rule.and_then(|rule| conversion(rule, game, &at.line.format));
    if !usable(map, codec.as_ref()) {
        log(format!("{}: doesn't share the line of {}: its bindings there can't be used here", game.key, at.record));
        return None;
    }
    let Some(rule) = rule else { return Some(map.to_vec()) };
    let (files, roots) = snapshot::scan_own(game).unwrap_or_default();
    if codec.is_some() && unnamed(game, rule, &files, &roots) {
        return None;
    }
    let here: Vec<String> = files.into_iter().map(|f| f.logical).collect();
    let binds = here_for_rule(game, rule, map.to_vec(), rule_local(game, rule, &here, &roots).as_deref());
    if binds.is_empty() {
        log(format!("{}: doesn't share the line of {} yet: this install has no save folder of its own, or more than one", game.key, at.record));
        return None;
    }
    Some(binds)
}

/// What [`NoPlace`] is made of: the files of a version the game has no
/// folder for. For a version that shares another platform's line those are
/// the other platform's files; but where installs name their save folder
/// themselves, a version of the line may have the rule's saves in another
/// install's folder than the bindings name ([`follow_folder`]). Writing it
/// would take the saves here away and put nothing in their place.
pub(crate) fn no_place(game: &GameEntry, files: &[snapshot::FileEntry]) -> Result<()> {
    let mut missing = snapshot::no_place_for(game, files);
    if let Some((rule, there)) = by_rule(game).zip(line_scope(game)).filter(|(rule, there)| rule.per_install(there)) {
        let of_the_rule = |p: &&String| crosssaves::relative(rule, &there, p, None).is_some() && bind::to_local(&game.bind, p).is_none();
        missing.extend(files.iter().map(|f| &f.path).filter(of_the_rule).cloned());
    }
    if missing.is_empty() {
        return Ok(());
    }
    Err(anyhow!(NoPlace { game: game.name.clone(), files: missing }))
}
