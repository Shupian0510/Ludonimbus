//! Emulators as entries of their own: the emulator's program and folder,
//! game folders the user added, and how its games are kept. Picking the
//! folder an emulator is in finds its program and every game it knows, with
//! saves or not ([`titles`]); the library groups an emulator's games and
//! manages them in one place.
//!
//! Kept on this device only (`%APPDATA%\Ludonimbus\emulators.json`): the
//! programs and folders differ per device. A library game belongs to the
//! entry whose rule it uses and whose folder its program is in
//! ([`belongs`]); emulator games already in the library get their entry the
//! first time the list is read ([`reconcile`]). Backing up an emulator's
//! games backs up their saves, never the emulator.

use crate::adapters::{self, Adapter};
use crate::config::{self, AppConfig, GameEntry};
use crate::emulators::{self, EmuGame};
use crate::games::{self, FoundChoice};
use crate::{discover, emugames, paths, recomplauncher, switch, util};
use anyhow::{anyhow, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use ts_rs::TS;

/// One emulator on this device.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct EmulatorEntry {
    /// The rule's key, or `<key>-2`… for another install of the same emulator.
    pub id: String,
    /// Its rule in `adapters/emulators.yaml`.
    pub adapter: String,
    pub exe: PathBuf,
    /// The folder it is installed in.
    pub install: PathBuf,
    /// More folders with its games, besides the ones its own settings name.
    #[serde(default)]
    pub game_dirs: Vec<PathBuf>,
    /// Games that get saves later are added to the library by themselves.
    #[serde(default)]
    pub auto_add: bool,
    /// Games the user doesn't want offered again ([`EmuTitle::key`]).
    #[serde(default)]
    pub ignored: Vec<String>,
    pub added_at: DateTime<Utc>,
}

fn file() -> PathBuf {
    paths::data_dir().join("emulators.json")
}

/// The emulators this device keeps, as stored.
pub fn load() -> Vec<EmulatorEntry> {
    std::fs::read(file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save(list: &[EmulatorEntry]) -> Result<()> {
    util::atomic_write(&file(), &serde_json::to_vec_pretty(list)?)
}

fn same(a: &Path, b: &Path) -> bool {
    util::same_path(&a.to_string_lossy(), &b.to_string_lossy())
}

/// Whether library game `g` is one of `e`'s games: the same rule, and its
/// program is the entry's or sits in the entry's folder.
pub fn belongs(e: &EmulatorEntry, g: &GameEntry) -> bool {
    g.adapter.as_deref() == Some(e.adapter.as_str()) && g.exe.as_deref().is_some_and(|x| same(x, &e.exe) || x.parent().is_some_and(|p| same(p, &e.install)))
}

/// The entry a library game belongs to.
pub fn entry_of<'a>(list: &'a [EmulatorEntry], g: &GameEntry) -> Option<&'a EmulatorEntry> {
    list.iter().find(|e| belongs(e, g))
}

fn emulator(key: &str) -> Option<&'static Adapter> {
    adapters::find(key).filter(|a| a.is_emulator())
}

/// The emulator rule a program is.
fn detect(exe: &Path) -> Option<&'static Adapter> {
    adapters::detect_with(exe, "").map(|d| d.adapter).filter(|a| a.is_emulator())
}

/// The folder an emulator's program stands for (`{install}`).
fn install_dir(exe: &Path) -> PathBuf {
    adapters::detect_with(exe, "").and_then(|d| d.install).or_else(|| exe.parent().map(Path::to_path_buf)).unwrap_or_default()
}

fn new_id(list: &[EmulatorEntry], key: &str) -> String {
    if !list.iter().any(|e| e.id == key) {
        return key.to_string();
    }
    (2..).map(|n| format!("{key}-{n}")).find(|id| !list.iter().any(|e| &e.id == id)).unwrap_or_else(|| key.to_string())
}

fn new_entry(list: &[EmulatorEntry], a: &Adapter, exe: &Path) -> EmulatorEntry {
    EmulatorEntry {
        id: new_id(list, &a.key),
        adapter: a.key.clone(),
        exe: exe.to_path_buf(),
        install: install_dir(exe),
        game_dirs: Vec::new(),
        auto_add: false,
        ignored: Vec::new(),
        added_at: Utc::now(),
    }
}

/// The emulators of this device, with an entry for every emulator whose
/// games are in the library and that has none yet.
pub fn reconcile(cfg: &AppConfig) -> Vec<EmulatorEntry> {
    let mut list = load();
    let before = list.len();
    for g in &cfg.games {
        let (Some(a), Some(exe)) = (g.adapter.as_deref().and_then(emulator), g.exe.as_deref()) else { continue };
        if !list.iter().any(|e| belongs(e, g)) {
            let e = new_entry(&list, a, exe);
            list.push(e);
        }
    }
    if list.len() != before {
        // Only a convenience: the entries are made again next time.
        let _ = save(&list);
    }
    list
}

/// The emulator's name as its program says: Ryujinx's successor Ryubing
/// (versions 1.2 and later of the same program) shows as Ryubing.
pub fn display_name(a: &Adapter, exe: &Path) -> String {
    if a.key == "ryujinx" && crate::gamebackup::version::exe_version(exe).is_some_and(|v| is_ryubing(&v)) {
        return "Ryubing".to_string();
    }
    a.name.clone()
}

/// Ryujinx stopped at 1.1; Ryubing went on from 1.2.
fn is_ryubing(version: &str) -> bool {
    let mut nums = version.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).map(|s| s.parse::<u32>().unwrap_or(0));
    let (major, minor) = (nums.next().unwrap_or(0), nums.next().unwrap_or(0));
    (major, minor) >= (1, 2)
}

/// Where an emulator keeps its saves on this device: its rule's root (the
/// data folder), or its own folder for rules without one.
pub fn data_dir(a: &Adapter, install: &Path) -> Option<PathBuf> {
    let roots = emugames::roots(a, Some(install));
    match a.roots.keys().next() {
        Some(k) => roots.get(k).cloned(),
        None => Some(install.to_path_buf()),
    }
}

// ---------------------------------------------------------------------------
// Its games

/// Where a game's name came from, best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum NameFrom {
    /// The emulator's own list, or the game's saves.
    Emulator,
    /// The game file's header (a disc's name, a PSP game's title).
    GameFile,
    /// RecompLauncher's list of game files.
    RomList,
    /// The game file's name.
    FileName,
    /// Only its id is known.
    Id,
}

/// A game an emulator knows: one with saves, or a game file in its folders.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct EmuTitle {
    /// `<kind>:<id>` (`default:0100A00000000000`, `gc:GALE01`): what tells
    /// it apart within the emulator.
    pub key: String,
    pub id: String,
    pub name: String,
    pub name_from: NameFrom,
    /// The game file that starts it, when one was found.
    pub file: Option<PathBuf>,
    /// Launch options that start it with that file.
    pub args: String,
    /// It has saves on this device.
    pub has_saves: bool,
    /// The library game it already is.
    pub game: Option<String>,
    /// That library game runs in another emulator of the same console
    /// (synced through Ryujinx while this is Eden): its name.
    pub via: Option<String>,
    /// The user doesn't want it offered.
    pub ignored: bool,
    #[serde(skip)]
    #[ts(skip)]
    pub found: Option<EmuGame>,
}

/// What [`titles`] reads besides the emulator itself: RecompLauncher's game
/// files and folders, and the names Ryujinx's game list knows. Tests pass
/// nothing ([`Outside::default`]).
#[derive(Debug, Clone, Default)]
pub struct Outside {
    pub roms: Vec<recomplauncher::Rom>,
    pub rom_dirs: Vec<PathBuf>,
    /// Ryujinx's data folder, for Switch game names.
    pub ryujinx: Option<PathBuf>,
}

impl Outside {
    /// This device's.
    pub fn here() -> Outside {
        Outside {
            roms: recomplauncher::roms(None),
            rom_dirs: recomplauncher::rom_dirs(None),
            ryujinx: dirs::config_dir().map(|d| d.join("Ryujinx")).filter(|d| d.join("games").is_dir()),
        }
    }
}

/// A file's name as a game's name: without `[…]` / `(…)` tags, underscores
/// and extra spaces, and without a Switch title id and what dumping tools put
/// after it (`Game-0100E65002BB8000--US--v0-`).
pub fn clean_name(s: &str) -> String {
    let mut out = String::new();
    let mut depth = 0u32;
    for c in s.chars() {
        match c {
            '[' | '(' => depth += 1,
            ']' | ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(if c == '_' { ' ' } else { c }),
            _ => {}
        }
    }
    if let Some((id, at)) = emulators::hex_id_in(&out, "01").and_then(|id| out.rfind(&id).map(|at| (id, at))) {
        let (before, after) = (&out[..at], &out[at + id.len()..]);
        out = if before.chars().any(char::is_alphanumeric) { before } else { after }.to_string();
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ").trim_matches(|c: char| c == '-' || c.is_whitespace()).to_string()
}

/// A Switch update or DLC file: never the file that starts the game.
fn is_addon(a: &Adapter, file: &Path) -> bool {
    a.game_id.as_deref() == Some("switch") && switch::is_addon(file)
}

/// Add a game to the list, or tell the one already there a better name.
fn merge<'a>(out: &'a mut BTreeMap<String, EmuTitle>, a: &Adapter, g: EmuGame, name: Option<(String, NameFrom)>) -> &'a mut EmuTitle {
    let key = format!("{}:{}", g.variant, g.id);
    let t = out.entry(key.clone()).or_insert_with(|| EmuTitle {
        key,
        id: g.id.clone(),
        name: adapters::label(a, Some(&g)),
        name_from: NameFrom::Id,
        file: None,
        args: String::new(),
        has_saves: false,
        game: None,
        via: None,
        ignored: false,
        found: Some(g),
    });
    if let Some((n, from)) = name.filter(|(n, _)| !n.trim().is_empty()) {
        if from < t.name_from {
            t.name = n.trim().to_string();
            t.name_from = from;
        }
    }
    t
}

/// The library game a title already is: one of this emulator's with the
/// same saves, or one of another emulator that shares them (Switch
/// emulators all keep a game's saves the same way).
fn library_game(cfg: &AppConfig, a: &Adapter, saves: &[String]) -> Option<(String, Option<String>)> {
    cfg.games.iter().find_map(|g| {
        let other = g.adapter.as_deref().and_then(emulator)?;
        if g.saves.as_slice() != saves || (other.key != a.key && !other.shares_game_saves(a)) {
            return None;
        }
        Some((g.key.clone(), (other.key != a.key).then(|| other.name.clone())))
    })
}

/// Every game the emulator at `exe` knows: the ones with saves in its data
/// folder, and the game files in the folders its settings name, `extra_dirs`
/// and RecompLauncher's ROM folders. Emulators that keep all games' saves
/// together (memory cards) have none.
pub fn titles(
    a: &'static Adapter,
    exe: &Path,
    install: &Path,
    extra_dirs: &[PathBuf],
    ignored: &[String],
    cfg: &AppConfig,
    outside: &Outside,
) -> Vec<EmuTitle> {
    if a.game_saves.is_empty() {
        return Vec::new();
    }
    let mut out: BTreeMap<String, EmuTitle> = BTreeMap::new();
    for s in emugames::games(a, Some(install)) {
        let name = s.game.name.clone().map(|n| (n, NameFrom::Emulator));
        let source = s.game.source.clone();
        let t = merge(&mut out, a, s.game, name);
        t.has_saves = true;
        if t.file.is_none() && !s.args.is_empty() {
            t.args = s.args;
            t.file = source;
        }
    }
    let roots = emugames::roots(a, Some(install));
    let mut dirs = emugames::game_dirs(a, &roots);
    dirs.extend(extra_dirs.iter().chain(&outside.rom_dirs).filter(|d| d.is_dir()).cloned());
    dirs.sort();
    dirs.dedup();
    let mut files = emugames::find_game_files(a, &dirs);
    for r in &outside.roms {
        if !files.iter().any(|f| same(f, &r.path)) {
            files.push(r.path.clone());
        }
    }
    for f in files {
        if is_addon(a, &f) {
            continue;
        }
        let Some(g) = emulators::identify_file(a, exe, &f) else { continue };
        let listed = outside.roms.iter().find(|r| same(&r.path, &f)).map(|r| (clean_name(&r.title), NameFrom::RomList));
        let named = f.file_stem().map(|s| (clean_name(&s.to_string_lossy()), NameFrom::FileName));
        let header = g.name.clone().map(|n| (n, NameFrom::GameFile));
        let name = [header, listed, named].into_iter().flatten().filter(|(n, _)| !n.is_empty()).min_by_key(|(_, from)| *from);
        let t = merge(&mut out, a, g, name);
        if t.file.is_none() {
            t.args = emulators::launch_args(a, &f).unwrap_or_default();
            t.file = Some(f);
        }
    }
    if let (Some("switch"), Some(ryu)) = (a.game_id.as_deref(), &outside.ryujinx) {
        for t in out.values_mut().filter(|t| t.name_from > NameFrom::Emulator) {
            if let Some(n) = u64::from_str_radix(&t.id, 16).ok().and_then(|id| switch::game_name(ryu, id)) {
                t.name = n;
                t.name_from = NameFrom::Emulator;
            }
        }
    }
    for t in out.values_mut() {
        let saves = t.found.as_ref().map(|g| g.saves(a)).unwrap_or_default();
        if let Some((key, via)) = library_game(cfg, a, &saves) {
            t.game = Some(key);
            t.via = via;
        }
        t.ignored = ignored.contains(&t.key);
    }
    let mut v: Vec<EmuTitle> = out.into_values().collect();
    v.sort_by_key(|t| t.name.to_lowercase());
    v
}

/// The game file of library game `g` in the emulator at `exe`, with the
/// launch options that start it: one the emulator knows or that is in the
/// game folders the user added.
pub fn game_file(cfg: &AppConfig, g: &GameEntry, exe: &Path, outside: &Outside) -> Option<(PathBuf, String)> {
    let a = detect(exe).filter(|a| Some(a.key.as_str()) == g.adapter.as_deref())?;
    let extra = load().into_iter().find(|e| same(&e.exe, exe)).map(|e| e.game_dirs).unwrap_or_default();
    titles(a, exe, &install_dir(exe), &extra, &[], cfg, outside)
        .into_iter()
        .find(|t| !t.args.is_empty() && t.found.as_ref().is_some_and(|f| f.saves(a) == g.saves))
        .and_then(|t| Some((t.file?, t.args)))
}

// ---------------------------------------------------------------------------
// What the user does

/// What Ludonimbus found at a folder or program the user picked.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Probe {
    pub adapter: String,
    pub name: String,
    pub platform: Option<String>,
    pub exe: PathBuf,
    pub install: PathBuf,
    /// Where it keeps its saves on this device.
    pub data: Option<PathBuf>,
    /// The data folder is inside the program's folder (a portable install).
    pub portable: bool,
    /// It keeps saves game by game; otherwise only the whole emulator syncs.
    pub per_game: bool,
    /// The entry this program already has.
    pub existing: Option<String>,
    pub titles: Vec<EmuTitle>,
}

/// The emulator's program at `path`: the file itself, or a program in the
/// folder or one folder below it (the shallowest first).
pub fn find_program(path: &Path) -> Option<PathBuf> {
    if path.is_file() {
        return detect(path).map(|_| path.to_path_buf());
    }
    let mut found: Vec<(usize, usize, PathBuf)> = walkdir::WalkDir::new(path)
        .max_depth(2)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| detect(e.path()).map(|a| (e.depth(), adapters::program_rank(a, e.path()), e.path().to_path_buf())))
        .collect();
    found.sort();
    found.into_iter().next().map(|(_, _, p)| p)
}

/// Find the emulator in `path` (its folder, or its program) and every game it knows.
pub fn probe(path: &Path, cfg: &AppConfig, outside: &Outside) -> Result<Probe> {
    let none = || anyhow!(crate::tr!("这里没有 Ludonimbus 认识的模拟器", "There's no emulator here that Ludonimbus knows"));
    let exe = find_program(path).ok_or_else(none)?;
    let a = detect(&exe).ok_or_else(none)?;
    let install = install_dir(&exe);
    let list = load();
    let entry = list.iter().find(|e| same(&e.exe, &exe));
    let (extra, ignored) = entry.map(|e| (e.game_dirs.clone(), e.ignored.clone())).unwrap_or_default();
    let data = data_dir(a, &install);
    Ok(Probe {
        adapter: a.key.clone(),
        name: display_name(a, &exe),
        platform: a.platform_label(),
        portable: data.as_ref().is_some_and(|d| d.starts_with(&install)),
        data,
        per_game: !a.game_saves.is_empty(),
        existing: entry.map(|e| e.id.clone()),
        titles: titles(a, &exe, &install, &extra, &ignored, cfg, outside),
        exe,
        install,
    })
}

/// Outcome of adding an emulator's games.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Added {
    /// The emulator's entry.
    pub entry: String,
    /// Library keys of the games added (or already there).
    pub games: Vec<String>,
    /// Games that couldn't be added: name, why.
    pub failed: Vec<(String, String)>,
}

/// Keep the emulator at `exe` and add the chosen games ([`EmuTitle::key`])
/// to the library.
pub fn add(exe: &Path, keys: &[String], outside: &Outside) -> Result<Added> {
    let a = detect(exe).ok_or_else(|| anyhow!(crate::tr!("这不是 Ludonimbus 认识的模拟器", "This isn't an emulator Ludonimbus knows")))?;
    let mut list = load();
    let e = match list.iter().find(|e| same(&e.exe, exe)) {
        Some(e) => e.clone(),
        None => {
            let e = new_entry(&list, a, exe);
            list.push(e.clone());
            save(&list)?;
            e
        }
    };
    let cfg = config::load()?;
    let titles = titles(a, exe, &e.install, &e.game_dirs, &e.ignored, &cfg, outside);
    let mut out = Added { entry: e.id.clone(), games: Vec::new(), failed: Vec::new() };
    for k in keys {
        let Some(t) = titles.iter().find(|t| &t.key == k) else { continue };
        if let Some(g) = &t.game {
            out.games.push(g.clone());
            continue;
        }
        let Some(g) = &t.found else { continue };
        let f = discover::emulator_found(a, g, t.name.clone(), Some(exe), Some(&e.install), &t.args);
        match games::add_found(&f, FoundChoice::default()) {
            Ok(g) => out.games.push(g.key),
            Err(err) => out.failed.push((t.name.clone(), format!("{err:#}"))),
        }
    }
    Ok(out)
}

/// A change to an entry.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(optional_fields)]
pub struct EntryPatch {
    /// A new program: all its games move to it.
    pub exe: Option<PathBuf>,
    pub game_dirs: Option<Vec<PathBuf>>,
    pub auto_add: Option<bool>,
    pub ignored: Option<Vec<String>>,
}

/// Change an entry.
pub fn update(id: &str, patch: EntryPatch) -> Result<EmulatorEntry> {
    let mut list = load();
    let i = list.iter().position(|e| e.id == id).ok_or_else(|| anyhow!(crate::tr!("找不到这个模拟器", "Can't find this emulator")))?;
    if let Some(exe) = &patch.exe {
        let old = list[i].clone();
        let before = emulator(&old.adapter);
        let a = detect(exe)
            .filter(|a| a.key == old.adapter || before.is_some_and(|b| b.shares_game_saves(a)))
            .ok_or_else(|| anyhow!(crate::tr!("这不是 {} 的程序", "This isn't {}'s program", before.map(|b| b.name.as_str()).unwrap_or(&old.adapter))))?;
        let cfg = config::load()?;
        for g in cfg.games.iter().filter(|g| belongs(&old, g)) {
            games::set_exe(&g.key, exe)?;
        }
        list[i].adapter = a.key.clone();
        list[i].exe = exe.clone();
        list[i].install = install_dir(exe);
    }
    if let Some(d) = patch.game_dirs {
        list[i].game_dirs = d;
    }
    if let Some(v) = patch.auto_add {
        list[i].auto_add = v;
    }
    if let Some(v) = patch.ignored {
        list[i].ignored = v;
    }
    save(&list)?;
    Ok(list[i].clone())
}

/// Stop keeping an emulator: its games leave the library (their saves stay
/// on this device and in the cloud), and it is forgotten.
pub fn remove(id: &str) -> Result<()> {
    let mut list = load();
    let Some(e) = list.iter().find(|e| e.id == id).cloned() else { return Ok(()) };
    let cfg = config::load()?;
    for g in cfg.games.iter().filter(|g| belongs(&e, g)) {
        games::remove(&g.key)?;
    }
    list.retain(|x| x.id != id);
    save(&list)
}

/// For emulators that add new games by themselves: add the games that got
/// saves since. Returns the library keys added.
pub fn add_new_games(cfg: &AppConfig, outside: &Outside) -> Vec<String> {
    let mut added = Vec::new();
    for e in reconcile(cfg).iter().filter(|e| e.auto_add && e.exe.is_file()) {
        let Some(a) = emulator(&e.adapter) else { continue };
        let new: Vec<String> = titles(a, &e.exe, &e.install, &e.game_dirs, &e.ignored, cfg, outside)
            .into_iter()
            .filter(|t| t.has_saves && t.game.is_none() && !t.ignored)
            .map(|t| t.key)
            .collect();
        if !new.is_empty() {
            if let Ok(r) = add(&e.exe, &new, outside) {
                added.extend(r.games);
            }
        }
    }
    added
}

/// An emulator as the library shows it.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct EmulatorView {
    pub entry: EmulatorEntry,
    pub name: String,
    pub platform: Option<String>,
    pub exe_exists: bool,
    pub data: Option<PathBuf>,
    pub portable: bool,
    pub per_game: bool,
    /// Its games in the library.
    pub games: Vec<String>,
    /// The one library entry that syncs the whole emulator, if any.
    pub whole: Option<String>,
    /// Its own icon (filled in by the app).
    pub logo: Option<String>,
}

/// The emulators of this device, as the library shows them.
pub fn views(cfg: &AppConfig) -> Vec<EmulatorView> {
    reconcile(cfg)
        .into_iter()
        .filter_map(|e| {
            let a = emulator(&e.adapter)?;
            let members: Vec<&GameEntry> = cfg.games.iter().filter(|g| belongs(&e, g)).collect();
            let data = data_dir(a, &e.install);
            Some(EmulatorView {
                name: display_name(a, &e.exe),
                platform: a.platform_label(),
                exe_exists: e.exe.is_file(),
                portable: data.as_ref().is_some_and(|d| d.starts_with(&e.install)),
                data,
                per_game: !a.game_saves.is_empty(),
                games: members.iter().map(|g| g.key.clone()).collect(),
                whole: members.iter().find(|g| g.saves.is_empty()).map(|g| g.key.clone()),
                logo: None,
                entry: e,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_become_game_names() {
        assert_eq!(clean_name("MONSTER HUNTER GENERATIONS ULTIMATE [0100770008dd8000][v0]"), "MONSTER HUNTER GENERATIONS ULTIMATE");
        assert_eq!(clean_name("Metal Gear Solid - Peace Walker (USA) (En,Fr,Es) (v2.00)"), "Metal Gear Solid - Peace Walker");
        assert_eq!(clean_name("Super_Mario_Sunshine"), "Super Mario Sunshine");
        assert_eq!(clean_name("[UPD][v1.4.0][0100770008DD8800][v262144]"), "");
        assert_eq!(clean_name("Game (unbalanced"), "Game");
        assert_eq!(clean_name("Stardew Valley-0100E65002BB8000--US--v0-"), "Stardew Valley");
        assert_eq!(clean_name("0100E65002BB8000 - Stardew Valley"), "Stardew Valley");
    }

    #[test]
    fn ryubing_by_its_version() {
        assert!(is_ryubing("1.4.0.0"));
        assert!(is_ryubing("1.2.78+a2b8127"));
        assert!(!is_ryubing("1.1.1403.0"));
        assert!(!is_ryubing(""));
    }

    #[test]
    fn switch_updates_and_dlc_never_start_the_game() {
        let eden = adapters::find("eden").unwrap();
        assert!(is_addon(eden, Path::new("[UPD][v1.4.0][0100770008DD8800][v262144].nsp")));
        assert!(is_addon(eden, Path::new("Game DLC [0100770008DD9001].nsp")));
        assert!(!is_addon(eden, Path::new("MONSTER HUNTER [0100770008dd8000][v0].nsp")));
        assert!(!is_addon(eden, Path::new("game.nsp")));
        assert!(!is_addon(adapters::find("dolphin").unwrap(), Path::new("[0100770008DD8800].iso")));
    }
}
