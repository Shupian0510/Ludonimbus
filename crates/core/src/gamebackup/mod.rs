//! Game backups: the game's own files (not its saves) in the cloud, so a game
//! that is gone from this PC can be installed again from there. Design and
//! cloud layout: docs/archive/plan-game-backup.md.
//!
//! Everything here works on a path-based [`Store`]; callers pass
//! `provider.files()` of the current cloud, tests a local folder or WebDAV.
//!
//! - [`components`] the parts of a game: program, game files, settings
//! - [`switchfiles`] a Switch game's update and DLC beside its base game
//! - [`guard`]     what never goes in: keys, firmware, BIOS, console storage
//! - [`scan`]      which files of a folder go in (saves and caches don't)
//! - [`version`]   version labels of programs and game discs
//! - [`chunker`]   content-defined chunking of the file streams
//! - [`cache`]     what this PC knows about big files it backed up
//! - [`chunk`]     stored chunk objects (zstd or raw), named by BLAKE3
//! - [`format`]    manifests and summaries of versions
//! - [`remote`]    the cloud layout, the lock, deleting and cleaning up
//! - [`backup`] / [`restore`] / [`install`] the three steps the user sees
//! - [`speedtest`] upload / download speed of a cloud

pub mod backup;
pub mod cache;
pub mod chunk;
pub mod chunker;
pub mod components;
pub mod copies;
pub mod format;
pub mod guard;
pub mod install;
pub mod remote;
pub mod restore;
pub mod scan;
pub mod sources;
pub mod speedtest;
pub mod switchfiles;
pub mod version;

use crate::cloud::store::Store;
use crate::cloud::{self, Cloud, NotConfigured};
use crate::config::{AppConfig, GameEntry};
use crate::{paths, spec, util};
use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use ts_rs::TS;

/// The current cloud; use `.files()` for the path-based store.
pub fn open(cfg: &AppConfig) -> Result<Cloud> {
    cloud::open(cfg)?.ok_or_else(|| anyhow!(NotConfigured))
}

/// The user stopped the backup or restore (it continues next time).
#[derive(Debug)]
pub struct Cancelled;

impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", crate::tr!("已停止，下次会从断点继续", "Stopped; it continues where it left off next time"))
    }
}
impl std::error::Error for Cancelled {}

pub fn is_cancelled(e: &anyhow::Error) -> bool {
    e.chain().any(|c| c.downcast_ref::<Cancelled>().is_some())
}

/// Run `f`, retrying after 2, 8 and 30 seconds when it fails (busy servers,
/// dropped connections). Stops waiting when cancelled.
pub(crate) fn retry<T>(cancel: &AtomicBool, mut f: impl FnMut() -> Result<T>) -> Result<T> {
    let mut waits = [2u64, 8, 30].into_iter();
    loop {
        match f() {
            Ok(v) => return Ok(v),
            Err(e) => {
                let Some(secs) = waits.next() else { return Err(e) };
                for _ in 0..secs * 10 {
                    if cancel.load(Ordering::Relaxed) {
                        return Err(e);
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
    }
}

/// Clouds where restoring is slow for reasons of their own: Baidu Netdisk
/// throttles downloads without membership (see the plan, section 1.4).
/// Otherwise speed is the user's own connection.
pub fn is_slow_cloud(kind: &str) -> bool {
    kind == "baiduPan"
}

/// Parallel uploads / downloads by default for a cloud kind.
pub fn default_threads(kind: &str) -> usize {
    if kind == "quark" {
        2
    } else {
        4
    }
}

// ---------------------------------------------------------------------------
// Per-game settings on this PC (%APPDATA%\Ludonimbus\gamebackup.json)

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameSettings {
    /// The program's folder (or the whole folder); `None` = the game's folder.
    pub root: Option<PathBuf>,
    /// The user's own exclude patterns; `None` = those of the newest version.
    pub exclude: Option<Vec<String>>,
    /// Versions to keep: `None` = 2, `Some(0)` = all.
    pub keep: Option<usize>,
    /// Parts the user doesn't want backed up.
    pub skip: Vec<format::Kind>,
    /// More files or folders that belong to the game (a ROM the rules don't know).
    pub extra_content: Vec<PathBuf>,
    /// A recompilation's program goes along too (RecompLauncher can download
    /// it again, so it doesn't by default).
    pub with_program: bool,
    /// Files of the game kept outside the chunks, by their place in the
    /// backup (`{content}/Zelda.iso`): already in the cloud, or by hash alone.
    pub external: BTreeMap<String, ExternalSetting>,
    /// The user closed the line about old versions that still have an
    /// emulator or firmware in them ([`legacy_versions`]).
    pub legacy_dismissed: bool,
}

/// How the user wants a game file kept outside the chunks.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(rename = "BackupExternal")]
pub struct ExternalSetting {
    /// Its place in the user's cloud, outside Ludonimbus's folder, from the
    /// top of the drive (Google Drive: the file's id and its name); `None` =
    /// only its hash is kept, and restoring asks for the file.
    pub cloud: Option<String>,
    /// A small file of the user's that helps get it again (a link, a
    /// download description), opened with the system's program when restoring.
    pub attachment: Option<PathBuf>,
}

/// The most an attachment may be.
pub const MAX_ATTACHMENT: u64 = 4 << 20;

/// Versions made before game backups left emulators and firmware out
/// (1.0): they still restore, but their emulator or firmware takes room
/// the newer versions don't need. Newest last, like `versions`.
pub fn legacy_versions<'a>(game: &GameEntry, versions: &'a [format::Summary]) -> Vec<&'a format::Summary> {
    let emulator = game.adapter.as_deref().and_then(crate::adapters::find).is_some_and(|a| a.is_emulator());
    versions.iter().filter(|v| v.components.iter().any(|c| c.kind == format::Kind::Firmware || (emulator && c.kind == format::Kind::Program))).collect()
}

pub const DEFAULT_KEEP: usize = 2;

/// Why a game's own files aren't backed up: a game a store installed
/// (Steam, Epic, GOG, the Xbox app, EA, Ubisoft…) gets them from that store
/// again. `None` for third-party games (emulated games, recompilations,
/// games added by hand).
pub fn not_eligible(game: &GameEntry) -> Option<String> {
    let kind = crate::cloud::upgrade::line_kind(game);
    let exe = game.exe.as_deref().map(|e| e.to_string_lossy().replace('\\', "/").to_lowercase()).unwrap_or_default();
    let store: String = match kind.as_str() {
        "steam" => "Steam".into(),
        "xbox" => crate::tr!("Xbox 应用", "the Xbox app"),
        "epic" => "Epic Games".into(),
        "gog" => "GOG".into(),
        _ if exe.contains("/ea games/") || exe.contains("/origin games/") => "EA".into(),
        _ if exe.contains("/ubisoft game launcher/games/") => "Ubisoft Connect".into(),
        _ => return None,
    };
    Some(crate::tr!(
        "这是 {} 装的游戏：游戏本体从 {} 重新下载，Ludonimbus 只备份第三方游戏（模拟器、重编译、自己添加的游戏）的本体",
        "{} installed this game: download it from {} again. Ludonimbus backs up the game files of third-party games only (emulated, recompiled, added by hand)",
        store,
        store
    ))
}

impl GameSettings {
    /// Versions kept after a backup (`None` = all).
    pub fn keep_count(&self) -> Option<usize> {
        match self.keep {
            None => Some(DEFAULT_KEEP),
            Some(0) => None,
            Some(n) => Some(n),
        }
    }
}

fn settings_file() -> PathBuf {
    paths::data_dir().join("gamebackup.json")
}

fn load_all() -> BTreeMap<String, GameSettings> {
    std::fs::read(settings_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn settings(key: &str) -> GameSettings {
    load_all().remove(key).unwrap_or_default()
}

pub fn update_settings(key: &str, f: impl FnOnce(&mut GameSettings)) -> Result<GameSettings> {
    let mut all = load_all();
    let s = all.entry(key.to_string()).or_default();
    f(s);
    let out = s.clone();
    util::atomic_write(&settings_file(), &serde_json::to_vec_pretty(&all)?)?;
    Ok(out)
}

/// The program's folder (or the whole folder) a backup of `game` takes.
pub fn backup_root(game: &GameEntry, s: &GameSettings) -> Option<PathBuf> {
    s.root.clone().or_else(|| spec::install_dir(game))
}

/// The user's exclude patterns: this PC's, else those of the newest version.
pub fn user_excludes(s: &GameSettings, latest: Option<&format::Manifest>) -> Vec<String> {
    s.exclude.clone().or_else(|| latest.map(|m| m.user_exclude.clone())).unwrap_or_default()
}

/// What to back up, from this PC's settings (and the newest version's
/// exclude patterns when this PC has none).
pub fn options(s: &GameSettings, latest: Option<&format::Manifest>) -> components::Options {
    components::Options {
        root: s.root.clone(),
        user_exclude: user_excludes(s, latest),
        skip: s.skip.clone(),
        extra_content: s.extra_content.clone(),
        with_program: s.with_program,
    }
}

fn dirs_file() -> PathBuf {
    paths::data_dir().join("gamebackup-dirs.json")
}

/// The folder an emulator's game files were last restored to on this PC.
pub fn content_dir_for(adapter: &str) -> Option<PathBuf> {
    let map: BTreeMap<String, PathBuf> = std::fs::read(dirs_file()).ok().and_then(|b| serde_json::from_slice(&b).ok())?;
    map.get(adapter).cloned()
}

pub fn remember_content_dir(adapter: &str, dir: &std::path::Path) {
    let mut map: BTreeMap<String, PathBuf> = std::fs::read(dirs_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    map.insert(adapter.to_string(), dir.to_path_buf());
    if let Ok(bytes) = serde_json::to_vec_pretty(&map) {
        let _ = util::atomic_write(&dirs_file(), &bytes);
    }
}

/// The newest version and its manifest, if any.
pub fn latest(store: &dyn Store, key: &str) -> Result<Option<(format::Summary, format::Manifest)>> {
    match remote::list_versions(store, key)?.pop() {
        Some(s) => {
            let m = remote::read_manifest(store, key, &s)?;
            Ok(Some((s, m)))
        }
        None => Ok(None),
    }
}
