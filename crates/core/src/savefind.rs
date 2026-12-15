//! Helping users find where a game keeps its saves ("找存档位置"):
//!
//! - [`titles`]: the game in Ludusavi's database, by its Steam app id, its
//!   name, or a similar name.
//! - [`suggest`]: folders that may hold its saves, best first: what the
//!   game's engine and Steam say ([`hints`]), save folders in the game
//!   folder, and folders in the usual save locations named like the game.
//! - [`Watch`]: record which files change while the user plays, then point
//!   at the folders that changed (ignoring caches, logs and other programs'
//!   usual noise).
//!
//! On Linux a Windows game runs with Proton: its Documents, AppData and so
//! on are in the prefix Steam keeps for it, and its save patterns are the
//! same as on Windows (`{localappdata}/Game/**`), whether Steam has the
//! game already or it is added there later.
//!
//! All of them only suggest: the user picks what is used.

pub mod hints;

use crate::discover::match_key;
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use hints::{Hint, Places};
use notify::event::ModifyKind;
use notify::{EventKind, RecursiveMode, Watcher};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "SaveCandidate")]
pub struct Candidate {
    pub path: String,
    /// The save pattern to use for it (`{localappdata}/Game/Saved/SaveGames/**`).
    pub pattern: String,
    pub files: usize,
    pub bytes: u64,
    pub modified: Option<DateTime<Utc>>,
    /// A few file names inside, for the user to recognise.
    pub sample: Vec<String>,
    /// Why it is suggested (shown to the user).
    pub reason: String,
    /// The game's engine or Steam says this is where it keeps saves (it may
    /// not have saved yet: no files).
    pub likely: bool,
}

/// The game in Ludusavi's database, as the save finder offers it.
#[derive(Debug, Clone, Serialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "SaveTitle")]
pub struct TitleMatch {
    pub title: String,
    /// Found by the game's Steam app id or its exact name.
    pub likely: bool,
    /// Why it is offered (shown to the user).
    pub reason: String,
    /// Save files Ludusavi finds for it on this device (counted for the
    /// likely ones only).
    pub files: usize,
}

/// The folders games usually write saves to.
pub fn save_roots() -> Vec<PathBuf> {
    Places::here().roots()
}

/// Name fragments to look for: words of the name, the exe name, the folder.
fn tokens(name: &str, exe: Option<&Path>, install: Option<&Path>) -> Vec<String> {
    let mut out = Vec::new();
    let mut push = |s: &str| {
        let k = match_key(s);
        let long_enough = k.chars().count() >= 4 || (k.chars().count() >= 2 && !k.is_ascii());
        if long_enough && !out.contains(&k) {
            out.push(k);
        }
    };
    push(name);
    for w in name.split(|c: char| !c.is_alphanumeric()) {
        push(w);
    }
    if let Some(stem) = exe.and_then(Path::file_stem) {
        push(&stem.to_string_lossy());
    }
    if let Some(dir) = install.and_then(Path::file_name) {
        push(&dir.to_string_lossy());
    }
    // Generic words that would match everything.
    out.retain(|t| !["game", "games", "the", "save", "saves", "launcher", "win64", "shipping"].contains(&t.as_str()));
    out
}

/// Size, file count, newest change and a few names of a folder (bounded);
/// with `files`, of the matching files directly in it (anywhere below it
/// for `**/…`).
fn describe(dir: &Path, files: Option<&str>) -> (usize, u64, Option<DateTime<Utc>>, Vec<String>) {
    let glob = files.and_then(|f| globset::Glob::new(&f.to_lowercase()).ok()).map(|g| g.compile_matcher());
    let (mut count, mut bytes, mut newest, mut sample) = (0usize, 0u64, None::<std::time::SystemTime>, Vec::new());
    let depth = if files.is_some_and(|f| !f.starts_with("**/")) { 1 } else { 5 };
    for e in walkdir::WalkDir::new(dir).max_depth(depth).into_iter().flatten().take(5000) {
        if !e.file_type().is_file() {
            continue;
        }
        if glob.as_ref().is_some_and(|g| !g.is_match(e.file_name().to_string_lossy().to_lowercase())) {
            continue;
        }
        count += 1;
        if let Ok(md) = e.metadata() {
            bytes += md.len();
            if let Ok(m) = md.modified() {
                if newest.is_none_or(|n| m > n) {
                    newest = Some(m);
                }
            }
        }
        if sample.len() < 4 {
            sample.push(e.file_name().to_string_lossy().into_owned());
        }
    }
    (count, bytes, newest.map(DateTime::<Utc>::from), sample)
}

/// The save pattern for a folder (or the `files` in it) of a game started
/// by `exe`: under the most specific root, `{install}` being the program's
/// folder.
pub fn pattern_for(path: &Path, exe: Option<&Path>, files: Option<&str>) -> String {
    let windows = exe.filter(|e| cfg!(unix) && crate::gamefolder::is_exe(e)).and_then(|e| Look::here().windows_places(e));
    pattern_in(&roots_of(exe, windows.as_ref()), path, files)
}

/// The roots save patterns of a game started by `exe` are written under;
/// `windows`: the Windows folders it runs with, where those aren't this
/// device's own (Proton).
fn roots_of(exe: Option<&Path>, windows: Option<&Places>) -> BTreeMap<String, PathBuf> {
    let install = exe.and_then(Path::parent).map(Path::to_path_buf);
    let mut roots = crate::spec::builtin_roots(install.as_deref());
    if let Some(w) = windows {
        for (name, path) in [("home", &w.home), ("appdata", &w.roaming), ("localappdata", &w.local), ("documents", &w.documents)] {
            roots.insert(name.to_string(), path.clone());
        }
    }
    roots
}

fn pattern_in(roots: &BTreeMap<String, PathBuf>, path: &Path, files: Option<&str>) -> String {
    let same = roots.iter().find(|(_, p)| crate::util::same_path(&p.to_string_lossy(), &path.to_string_lossy())).map(|(n, _)| n.clone());
    let logical = same.unwrap_or_else(|| crate::spec::tokenize(path, roots));
    let (root, rest) = logical.split_once('/').unwrap_or((&logical, ""));
    let tail = files.unwrap_or("**");
    if rest.is_empty() {
        format!("{{{root}}}/{tail}")
    } else {
        format!("{{{root}}}/{rest}/{tail}")
    }
}

/// What [`suggest_in`] looks at; tests point it at made-up folders.
#[derive(Debug, Clone)]
pub struct Look {
    pub places: Places,
    /// Steam's `userdata` folder.
    pub steam_userdata: Option<PathBuf>,
    /// The home whose launchers' Wine prefixes (Heroic, Lutris, Bottles) to
    /// look in: Linux only.
    pub prefixes_home: Option<PathBuf>,
    /// Other drives whose launchers' prefixes to look in too (Linux: a
    /// Steam Deck's SD card, see [`crate::paths::extra_drives`]).
    pub drives: Vec<PathBuf>,
    /// The Windows programs Steam's shortcuts start with Proton (Linux).
    pub proton: Vec<Proton>,
}

/// A Windows program one of Steam's shortcuts starts (Linux).
#[derive(Debug, Clone)]
pub struct Proton {
    pub exe: PathBuf,
    /// The Proton prefix it runs in: there once it was started.
    pub prefix: PathBuf,
    /// What `steam://rungameid/` starts it by.
    pub game_id: u64,
}

/// What a Windows user folder is called in messages and patterns while the
/// prefix a game will run in isn't known (it isn't in Steam yet).
const NO_PREFIX_HOME: &str = "C:/users/steamuser";

impl Look {
    pub fn here() -> Look {
        let cfg = crate::config::load().unwrap_or_default();
        let steam = crate::steam::root(&cfg);
        Look {
            places: Places::here(),
            steam_userdata: steam.as_ref().map(|r| r.join("userdata")),
            prefixes_home: if cfg!(windows) { None } else { dirs::home_dir() },
            drives: crate::paths::extra_drives(),
            proton: steam.filter(|_| cfg!(unix)).map(|r| proton_programs(&r)).unwrap_or_default(),
        }
    }

    /// How Steam starts the Windows program `exe`: one of its shortcuts.
    pub fn shortcut_of(&self, exe: &Path) -> Option<&Proton> {
        self.proton.iter().find(|p| crate::util::same_path(&p.exe.to_string_lossy(), &exe.to_string_lossy()))
    }

    /// The Proton prefix Steam runs `exe` in.
    fn steam_prefix(&self, exe: &Path) -> Option<PathBuf> {
        self.shortcut_of(exe).map(|p| p.prefix.clone()).or_else(|| hints::steam_install(exe.parent()?).map(|(_, p)| p))
    }

    /// The Windows folders `exe` runs with, where they aren't this device's
    /// own: those of the prefix Steam keeps for it, or, for one that isn't
    /// in Steam yet, the same without a place on this device. `None` for a
    /// Linux program, on Windows, and for a game installed inside another
    /// launcher's prefix, which that launcher runs.
    pub fn windows_places(&self, exe: &Path) -> Option<Places> {
        if !self.places.linux || !crate::gamefolder::is_exe(exe) {
            return None;
        }
        match self.steam_prefix(exe) {
            Some(p) => Some(Places::windows(&p.join("drive_c").join("users").join("steamuser"))),
            None if hints::wine_prefix_of(exe).is_some() => None,
            None => Some(Places::windows(Path::new(NO_PREFIX_HOME))),
        }
    }
}

/// The Windows programs the shortcuts of every Steam account here start,
/// with the Proton prefix of each.
fn proton_programs(root: &Path) -> Vec<Proton> {
    let mut out = Vec::new();
    for a in crate::steam::accounts(root) {
        for s in crate::steam::read_shortcuts(root, &a.id).map(|(_, l)| l).unwrap_or_default() {
            let exe = PathBuf::from(&s.exe);
            if crate::gamefolder::is_exe(&exe) {
                let prefix = root.join("steamapps").join("compatdata").join(s.appid.to_string()).join("pfx");
                out.push(Proton { exe, prefix, game_id: crate::screenshots::shortcut_gameid(s.appid) });
            }
        }
    }
    out
}

/// Folders that may hold the game's saves, best first.
pub fn suggest(name: &str, exe: Option<&Path>, install: Option<&Path>) -> Vec<Candidate> {
    suggest_in(&Look::here(), name, exe, install)
}

pub fn suggest_in(look: &Look, name: &str, exe: Option<&Path>, install: Option<&Path>) -> Vec<Candidate> {
    let toks = tokens(name, exe, install);
    let score_name = |dir_name: &str| -> i64 {
        let k = match_key(dir_name);
        if k.is_empty() {
            return 0;
        }
        toks.iter()
            .map(|t| {
                if k == *t {
                    100
                } else if (k.contains(t.as_str()) || t.contains(k.as_str())) && k.chars().count() >= 4 {
                    60
                } else {
                    0
                }
            })
            .max()
            .unwrap_or(0)
    };

    // A Windows game on Linux keeps its saves in its Wine / Proton prefix:
    // the one Steam runs it in or it is installed in comes first, then a
    // launcher's prefix named like the game.
    let mut places: Vec<Places> = Vec::new();
    let windows = exe.and_then(|e| look.windows_places(e));
    let own_prefix = exe.or(install).and_then(hints::wine_prefix_of);
    match (&windows, &own_prefix) {
        (Some(w), _) => places.push(w.clone()),
        (None, Some(p)) => places.extend(hints::prefix_user_dirs(p).iter().map(|u| Places::windows(u))),
        (None, None) => {}
    }
    let roots = roots_of(exe, windows.as_ref());
    places.push(look.places.clone());
    if let Some(home) = &look.prefixes_home {
        for (prefix, _) in hints::launcher_prefixes_on(home, &look.drives) {
            let named = prefix.file_name().is_some_and(|n| score_name(&n.to_string_lossy()) >= 100);
            if named && own_prefix.as_ref().is_none_or(|o| !crate::util::same_path(&o.to_string_lossy(), &prefix.to_string_lossy())) {
                places.extend(hints::prefix_user_dirs(&prefix).iter().map(|u| Places::windows(u)));
            }
        }
    }

    let mut found: Vec<Hint> = Vec::new();
    for (i, p) in places.iter().enumerate() {
        // Where the engine will write even before the first save: only for
        // the places the game runs in.
        let first = i == 0;
        found.extend(hints::engine(p, exe, install, name).into_iter().filter(|h| first || h.path.exists()));
    }
    if let (Some(userdata), Some(appid)) = (&look.steam_userdata, hints::steam_appid(exe, install)) {
        found.extend(hints::steam_cloud(userdata, appid));
        let install = install.or_else(|| exe.and_then(Path::parent));
        let synced = hints::steam_auto_cloud(userdata, appid, &places[0], install);
        // A folder Steam synced here isn't offered a second time.
        found.extend(hints::steam_declared(userdata, appid, &places[0], install).into_iter().filter(|h| !synced.iter().any(|s| s.path == h.path)));
        found.extend(synced);
    }
    let game_dirs: Vec<&Path> = install.into_iter().chain(exe.and_then(Path::parent)).collect();
    for d in game_dirs {
        for s in hints::save_dirs_in(d) {
            found.push(Hint {
                path: s,
                files: None,
                reason: crate::tr!("游戏目录里的存档文件夹", "save folder in the game folder"),
                likely: false,
                score: 200,
            });
        }
    }
    for p in &places {
        for root in p.roots() {
            let Ok(rd) = std::fs::read_dir(&root) else { continue };
            for e in rd.flatten().filter(|e| e.path().is_dir()) {
                let n = e.file_name().to_string_lossy().into_owned();
                if hints::is_vendor_name(&n) || hints::is_cache_name(&n) {
                    continue;
                }
                let s = score_name(&n);
                if s > 0 {
                    found.push(Hint {
                        path: e.path(),
                        files: None,
                        reason: crate::tr!("名字和游戏相近（{}）", "similar name ({})", root.display()),
                        likely: false,
                        score: s,
                    });
                }
                // Company/Game layouts (LocalLow, My Games, AppData).
                if let Ok(rd2) = std::fs::read_dir(e.path()) {
                    for e2 in rd2.flatten().filter(|e| e.path().is_dir()) {
                        let n2 = e2.file_name().to_string_lossy().into_owned();
                        if hints::is_cache_name(&n2) {
                            continue;
                        }
                        let s2 = score_name(&n2);
                        if s2 > 0 {
                            let reason = crate::tr!("名字和游戏相近（{}）", "similar name ({})", e.path().display());
                            found.push(Hint { path: e2.path(), files: None, reason, likely: false, score: s2 + 5 });
                        }
                    }
                }
            }
        }
    }

    // Best first; one row per folder (with the best reason it has).
    found.sort_by_key(|h| (std::cmp::Reverse(h.likely), std::cmp::Reverse(h.score)));
    let mut out: Vec<(i64, Candidate)> = Vec::new();
    for h in found {
        let p = h.path.to_string_lossy().into_owned();
        let pattern = pattern_in(&roots, &h.path, h.files.as_deref());
        if out.iter().any(|(_, c)| c.pattern == pattern) || places.iter().any(|pl| pl.never_offered(&h.path)) {
            continue;
        }
        let (files, bytes, modified, sample) = describe(&h.path, h.files.as_deref());
        if files == 0 && !h.likely {
            continue;
        }
        out.push((h.score, Candidate { path: p, pattern, files, bytes, modified, sample, reason: h.reason, likely: h.likely }));
        if out.len() >= 12 {
            break;
        }
    }
    // A convention with saves in it, then one without (not played yet),
    // then the others by how well they match; among equals the folder
    // written to last.
    out.sort_by_key(|(score, c)| (std::cmp::Reverse(c.likely), std::cmp::Reverse(c.files > 0), std::cmp::Reverse(*score), std::cmp::Reverse(c.modified)));
    out.into_iter().map(|(_, c)| c).collect()
}

/// The game in Ludusavi's database: by the Steam app id of its files, by
/// its exact name, then titles with similar names. Counts the save files
/// Ludusavi finds on this device for the likely ones (one run of Ludusavi).
pub fn titles(name: &str, exe: Option<&Path>, install: Option<&Path>) -> Result<Vec<TitleMatch>> {
    let mut out: Vec<TitleMatch> = Vec::new();
    let mut push = |title: String, likely: bool, reason: String| {
        if !out.iter().any(|t| t.title == title) {
            out.push(TitleMatch { title, likely, reason, files: 0 });
        }
    };
    if let Some(appid) = hints::steam_appid(exe, install) {
        if let Some(t) = crate::ludusavi::titles_by_steam_id(&[appid].into_iter().collect()).remove(&appid) {
            push(t, true, crate::tr!("Steam 应用 ID {appid}", "Steam app id {appid}"));
        }
    }
    let name = name.trim();
    if !name.is_empty() {
        if let Some(Some(t)) = crate::ludusavi::find_titles(&[name.to_string()])?.into_iter().next() {
            push(t, true, crate::tr!("名字相同", "same name"));
        }
        for t in crate::ludusavi::search(name)?.into_iter().take(6) {
            push(t, false, crate::tr!("名字相近", "similar name"));
        }
    }
    let likely: Vec<String> = out.iter().filter(|t| t.likely).map(|t| t.title.clone()).collect();
    if !likely.is_empty() {
        let counts = crate::ludusavi::file_counts(&likely).unwrap_or_default();
        for t in out.iter_mut() {
            t.files = counts.get(&t.title).copied().unwrap_or(0);
        }
    }
    Ok(out)
}

/// Path fragments of folders that never hold saves: temp files, caches, logs,
/// and the busy folders of common programs (anchored to AppData so a game
/// folder that happens to share a name is not ignored).
const NOISE_DIRS: [&str; 30] = [
    "\\temp\\",
    "\\tmp\\",
    "cache",
    "\\logs\\",
    "\\log\\",
    "crash",
    "dump",
    "\\appdata\\local\\nvidia",
    "\\appdata\\local\\amd\\",
    "\\appdata\\local\\intel\\",
    "\\microsoft\\",
    "\\appdata\\local\\packages\\",
    "\\appdata\\local\\google\\",
    "\\appdata\\roaming\\mozilla\\",
    "\\appdata\\local\\mozilla\\",
    "\\discord",
    "\\epic games\\launcher\\",
    "\\appdata\\local\\epicgameslauncher\\",
    "\\appdata\\roaming\\claude",
    "\\appdata\\local\\anthropic",
    "\\appdata\\roaming\\code\\",
    "\\.vscode",
    "\\appdata\\roaming\\ludonimbus\\",
    "\\tencent\\",
    "\\wechat",
    "\\appdata\\local\\programs\\",
    "\\connecteddevicesplatform\\",
    "\\squirreltemp",
    "\\appdata\\local\\unity\\",
    "\\appdata\\roaming\\baidu\\",
];
const NOISE_EXTS: [&str; 12] = [".log", ".tmp", ".etl", ".lock", ".dmp", ".pf", ".journal", "-journal", ".cache", ".old", ".bak~", ".crdownload"];

/// Changes that are almost never saves.
pub fn is_noise(path: &Path) -> bool {
    // Matched in Windows form: Linux and macOS paths get `\` too.
    let lower = path.to_string_lossy().replace('/', "\\").to_lowercase();
    // The Steam client's own folders (not games in a Steam library).
    let steam_client = lower.contains("\\steam\\") && !lower.contains("\\steamapps\\");
    steam_client || NOISE_DIRS.iter().any(|d| lower.contains(d)) || NOISE_EXTS.iter().any(|e| lower.ends_with(e)) || lower.ends_with("player.log")
}

/// Where a game started by `exe` may write its saves: the usual folders and
/// its own; with Proton (Linux), the users' folders of its prefix, or of
/// every prefix Steam keeps while which one it runs in isn't known.
pub fn watch_roots(exe: Option<&Path>, install: Option<&Path>) -> Vec<PathBuf> {
    let mut out = save_roots();
    out.extend(install.map(Path::to_path_buf));
    if let Some(e) = exe.filter(|e| cfg!(unix) && crate::gamefolder::is_exe(e)) {
        match Look::here().steam_prefix(e) {
            Some(p) => out.push(p.join("drive_c").join("users")),
            None => {
                let libraries = crate::config::load().ok().and_then(|c| crate::steam::root(&c)).map(|r| crate::steam::library_folders(&r)).unwrap_or_default();
                for l in libraries {
                    let Ok(rd) = std::fs::read_dir(l.join("steamapps").join("compatdata")) else { continue };
                    out.extend(rd.flatten().map(|e| e.path().join("pfx").join("drive_c").join("users")).filter(|p| p.is_dir()));
                }
            }
        }
    }
    out
}

/// Records file changes under some folders until stopped.
pub struct Watch {
    _watcher: notify::RecommendedWatcher,
    changes: Arc<Mutex<BTreeMap<PathBuf, usize>>>,
    /// Folders made while recording: looked through again at the end.
    made: Arc<Mutex<BTreeSet<PathBuf>>>,
    /// Folders that weren't there yet (the Proton prefix of a game started
    /// for the first time): looked through once it was played.
    late: Vec<PathBuf>,
}

/// The files in a new folder, a few levels down (at most 2000 entries),
/// without caches, logs and the like.
fn files_in(dir: &Path) -> impl Iterator<Item = PathBuf> {
    let files = walkdir::WalkDir::new(dir).max_depth(4).into_iter().flatten().take(2000);
    files.filter(|e| e.file_type().is_file() && !is_noise(e.path())).map(walkdir::DirEntry::into_path)
}

impl Watch {
    /// Start watching `roots` recursively (missing folders are looked
    /// through at the end, when they are there by then).
    pub fn start(roots: &[PathBuf]) -> Result<Watch> {
        Watch::start_with(roots, |_| {})
    }

    /// [`Watch::start`], calling `looked` each time a new folder was looked
    /// through: tests write into it then, before Linux watches it.
    fn start_with(roots: &[PathBuf], looked: impl Fn(&Path) + Send + 'static) -> Result<Watch> {
        let changes: Arc<Mutex<BTreeMap<PathBuf, usize>>> = Arc::default();
        let sink = changes.clone();
        let made: Arc<Mutex<BTreeSet<PathBuf>>> = Arc::default();
        let made_sink = made.clone();
        let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            let Ok(ev) = res else { return };
            if !matches!(ev.kind, EventKind::Create(_) | EventKind::Modify(_)) {
                return;
            }
            // Made here, or renamed or moved here (a folder: as a whole).
            let created = matches!(ev.kind, EventKind::Create(_) | EventKind::Modify(ModifyKind::Name(_)));
            let mut map = sink.lock().unwrap();
            for p in ev.paths {
                if is_noise(&p) {
                    continue;
                }
                // Linux watches a new folder only after this: files written
                // into it before come without events of their own. A folder
                // renamed or moved here comes alone, without its files. So it
                // is looked through now, and again at the end.
                if created && p.is_dir() {
                    for f in files_in(&p) {
                        *map.entry(f).or_insert(0) += 1;
                    }
                    made_sink.lock().unwrap().insert(p.clone());
                    looked(&p);
                    continue;
                }
                *map.entry(p).or_insert(0) += 1;
            }
        })
        .context(crate::tr!("无法开始记录文件变化", "Couldn't start recording file changes"))?;
        let mut late = Vec::new();
        for r in roots {
            if r.is_dir() {
                let _ = watcher.watch(r, RecursiveMode::Recursive);
            } else {
                late.push(r.clone());
            }
        }
        Ok(Watch { _watcher: watcher, changes, made, late })
    }

    /// Changed files so far (existing regular files only, each once).
    pub fn changed_files(&self) -> Vec<PathBuf> {
        let mut out: BTreeSet<PathBuf> = self.changes.lock().unwrap().keys().filter(|p| p.is_file()).cloned().collect();
        let made = self.made.lock().unwrap().clone();
        for dir in &made {
            out.extend(files_in(dir));
        }
        for r in &self.late {
            let files = walkdir::WalkDir::new(r).into_iter().flatten().filter(|e| e.file_type().is_file() && !is_noise(e.path())).take(2000);
            out.extend(files.map(walkdir::DirEntry::into_path));
        }
        out.into_iter().collect()
    }

    /// Stop and turn the changes into folder suggestions for a game started
    /// by `exe`.
    pub fn finish(self, exe: Option<&Path>) -> Vec<Candidate> {
        folders_from_changes(&self.changed_files(), exe)
    }
}

/// Group changed files by folder; nested folders fold into their parent.
/// Roots that hold many programs' data (Documents, AppData…) are left out.
pub fn folders_from_changes(files: &[PathBuf], exe: Option<&Path>) -> Vec<Candidate> {
    let mut dirs: BTreeMap<String, (PathBuf, usize)> = BTreeMap::new();
    for f in files {
        if let Some(parent) = f.parent() {
            let key = crate::util::norm_path(&parent.to_string_lossy());
            dirs.entry(key).or_insert_with(|| (parent.to_path_buf(), 0)).1 += 1;
        }
    }
    // Fold a folder into an already kept ancestor (keys are sorted, so
    // ancestors come first).
    let mut kept: Vec<(String, PathBuf, usize)> = Vec::new();
    for (key, (path, n)) in dirs {
        if let Some(k) = kept.iter_mut().find(|(k, _, _)| key.starts_with(&format!("{k}{}", std::path::MAIN_SEPARATOR))) {
            k.2 += n;
        } else {
            kept.push((key, path, n));
        }
    }
    let look = Look::here();
    let windows = exe.and_then(|e| look.windows_places(e));
    let roots = roots_of(exe, windows.as_ref());
    let mut out: Vec<Candidate> = kept
        .into_iter()
        .filter(|(_, path, _)| !look.places.never_offered(path) && !windows.as_ref().is_some_and(|w| w.never_offered(path)))
        .map(|(_, path, n)| {
            let (files, bytes, modified, sample) = describe(&path, None);
            Candidate {
                pattern: pattern_in(&roots, &path, None),
                path: path.to_string_lossy().into_owned(),
                files,
                bytes,
                modified,
                sample,
                reason: crate::tr!("玩游戏时有 {n} 个文件发生变化", "{n} files changed while playing"),
                likely: false,
            }
        })
        .collect();
    out.sort_by_key(|a| std::cmp::Reverse(a.modified));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_noise() {
        assert!(is_noise(Path::new(r"C:\Users\me\AppData\Local\Temp\x.dat")));
        assert!(is_noise(Path::new(r"C:\Users\me\AppData\Local\Google\Chrome\User Data\Default\History")));
        assert!(is_noise(Path::new(r"C:\Users\me\AppData\LocalLow\Studio\Game\Player.log")));
        assert!(is_noise(Path::new(r"C:\Users\me\AppData\Local\Game\ShaderCache\a.bin")));
        assert!(!is_noise(Path::new(r"C:\Users\me\AppData\LocalLow\Team Cherry\Hollow Knight\user1.dat")));
        assert!(!is_noise(Path::new(r"C:\Users\me\Documents\My Games\Game\Saves\slot1.sav")));
        assert!(!is_noise(Path::new(r"D:\Projects\Ludonimbus\Saves\slot1.sav")));
        assert!(!is_noise(Path::new(r"D:\SteamLibrary\steamapps\common\Breathedge\Saved\save.sav")));
        assert!(is_noise(Path::new(r"C:\Program Files (x86)\Steam\config\loginusers.vdf")));
        assert!(is_noise(Path::new(r"C:\Users\me\AppData\Roaming\Ludonimbus\state.json")));
    }

    #[test]
    fn tokens_skip_generic_words() {
        let t = tokens("The Witcher 3: Wild Hunt", Some(Path::new("C:/G/bin/x64/witcher3.exe")), None);
        assert!(t.contains(&"thewitcher3wildhunt".to_string()));
        assert!(t.contains(&"witcher".to_string()));
        assert!(t.contains(&"witcher3".to_string()));
        assert!(!t.contains(&"the".to_string()));
        assert!(tokens("火焰纹章", None, None).contains(&"火焰纹章".to_string()));
    }

    #[test]
    fn folds_changed_files_into_folders() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = crate::paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", tmp.path().join("home"));
        let save = tmp.path().join("Studio").join("Game");
        std::fs::create_dir_all(save.join("Slots")).unwrap();
        let cfg = tmp.path().join("Other");
        std::fs::create_dir_all(&cfg).unwrap();
        let files = [save.join("profile.dat"), save.join("Slots").join("1.sav"), save.join("Slots").join("2.sav"), cfg.join("settings.ini")];
        for f in &files {
            std::fs::write(f, b"x").unwrap();
        }
        let out = folders_from_changes(&files, None);
        assert_eq!(out.len(), 2);
        let game = out.iter().find(|c| Path::new(&c.path).ends_with("Studio/Game")).unwrap();
        assert_eq!(game.files, 3);
        assert!(game.reason.contains('3'));
        assert!(game.pattern.ends_with("Studio/Game/**"), "{}", game.pattern);
    }

    #[test]
    fn patterns_for_folders_and_files() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = crate::paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", tmp.path().join("home"));
        let exe = tmp.path().join("Game.exe");
        assert_eq!(pattern_for(&tmp.path().join("www").join("save"), Some(&exe), None), "{install}/www/save/**");
        // The program's own folder, for files in it.
        assert_eq!(pattern_for(tmp.path(), Some(&exe), Some("Save*.rvdata2")), "{install}/Save*.rvdata2");
    }

    /// A folder for a watch test. Not under %TEMP%: that is filtered as noise.
    fn watched_folder() -> tempfile::TempDir {
        let base = std::env::current_exe().unwrap().parent().unwrap().to_path_buf();
        tempfile::Builder::new().prefix("watch-test").tempdir_in(base).unwrap()
    }

    /// Waits until the changes made in `root` so far are handled: events
    /// come in order, so once a file written now is recorded, all before it
    /// are. The file is deleted again, so it isn't listed.
    fn settle(w: &Watch, root: &Path, mark: &str) {
        std::fs::write(root.join(mark), b"x").unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !w.changes.lock().unwrap().keys().any(|p| p.file_name() == Some(std::ffi::OsStr::new(mark))) {
            assert!(std::time::Instant::now() < deadline, "no event for {mark}");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        std::fs::remove_file(root.join(mark)).unwrap();
    }

    fn names(files: &[PathBuf]) -> Vec<String> {
        files.iter().map(|f| f.file_name().unwrap().to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn watches_real_changes() {
        // Not in the watched folder: the configuration written there would be a change.
        let home = tempfile::tempdir().unwrap();
        let mut env = crate::paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", home.path());
        let tmp = watched_folder();
        let w = Watch::start(&[tmp.path().to_path_buf()]).unwrap();
        let dir = tmp.path().join("Saves");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("slot1.sav"), b"progress").unwrap();
        std::fs::write(tmp.path().join("debug.log"), b"noise").unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while w.changed_files().is_empty() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
        let out = w.finish(None);
        assert_eq!(out.len(), 1, "{out:?}");
        assert!(out[0].path.ends_with("Saves"));
        assert_eq!(out[0].sample, vec!["slot1.sav".to_string()]);
    }

    /// #316: a game makes its save folder and writes into it at once. On
    /// Linux the new folder is watched only after it was looked through, and
    /// a file written in between came without an event: it was missed.
    #[test]
    fn lists_files_written_into_a_new_folder_before_it_is_watched() {
        let home = tempfile::tempdir().unwrap();
        let mut env = crate::paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", home.path());
        let tmp = watched_folder();
        let (tx, rx) = std::sync::mpsc::channel();
        let w = Watch::start_with(&[tmp.path().to_path_buf()], move |dir| {
            if dir.ends_with("Saves") {
                std::fs::write(dir.join("slot2.sav"), b"progress").unwrap();
                std::fs::write(dir.join("debug.log"), b"noise").unwrap();
                tx.send(()).unwrap();
            }
        })
        .unwrap();
        let dir = tmp.path().join("Saves");
        {
            // The first file is there before the folder is looked through.
            let _wait = w.changes.lock().unwrap();
            std::fs::create_dir(&dir).unwrap();
            std::fs::write(dir.join("slot1.sav"), b"progress").unwrap();
        }
        rx.recv_timeout(std::time::Duration::from_secs(10)).expect("the new folder was looked through");
        // Each file once, without the log.
        let files = w.changed_files();
        assert_eq!(names(&files), ["slot1.sav", "slot2.sav"], "{files:?}");
        let out = w.finish(None);
        assert_eq!(out.len(), 1, "{out:?}");
        assert!(out[0].path.ends_with("Saves"));
        assert!(out[0].reason.contains('2'), "{}", out[0].reason);
    }

    /// The game writes its saves into a folder of another name, then renames
    /// the whole folder.
    #[test]
    fn lists_a_folder_renamed_while_playing() {
        let home = tempfile::tempdir().unwrap();
        let mut env = crate::paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", home.path());
        let tmp = watched_folder();
        let w = Watch::start(&[tmp.path().to_path_buf()]).unwrap();
        let draft = tmp.path().join("Saves.new");
        std::fs::create_dir(&draft).unwrap();
        std::fs::write(draft.join("slot1.sav"), b"progress").unwrap();
        settle(&w, tmp.path(), "written.mark");
        std::fs::rename(&draft, tmp.path().join("Saves")).unwrap();
        settle(&w, tmp.path(), "renamed.mark");
        let out = w.finish(None);
        assert_eq!(out.len(), 1, "{out:?}");
        assert!(out[0].path.ends_with("Saves"), "{out:?}");
        assert_eq!(out[0].sample, vec!["slot1.sav".to_string()]);
    }

    /// The game writes its saves into a folder that isn't watched, then
    /// moves the whole folder to where it keeps them.
    #[test]
    fn lists_a_folder_moved_in_while_playing() {
        let home = tempfile::tempdir().unwrap();
        let mut env = crate::paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", home.path());
        let tmp = watched_folder();
        let elsewhere = watched_folder();
        let draft = elsewhere.path().join("Saves");
        std::fs::create_dir(&draft).unwrap();
        std::fs::write(draft.join("slot1.sav"), b"progress").unwrap();
        let w = Watch::start(&[tmp.path().to_path_buf()]).unwrap();
        std::fs::rename(&draft, tmp.path().join("Saves")).unwrap();
        settle(&w, tmp.path(), "moved.mark");
        let out = w.finish(None);
        assert_eq!(out.len(), 1, "{out:?}");
        assert!(out[0].path.ends_with("Saves"), "{out:?}");
        assert_eq!(out[0].sample, vec!["slot1.sav".to_string()]);
    }
}
