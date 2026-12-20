//! Game backups and the cloud speed test (docs/archive/plan-game-backup.md).
//!
//! Backups, restores and deletions run as background jobs in the tray
//! process (closing the window doesn't stop them). Progress goes out as
//! `game-backup-progress` events, the end as `game-backup-finished`.

use crate::commands::{blocking, CmdResult};
use crate::{show_main, watcher};
use anyhow::{anyhow, bail, Result};
use ludonimbus_core::config::{self, CloudConfig, GameEntry};
use ludonimbus_core::gamebackup::format::{Kind, Manifest, Summary};
use ludonimbus_core::gamebackup::{self, backup, components, copies, install, remote, restore, scan, sources, speedtest};
use ludonimbus_core::{logger, tr};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use ts_rs::TS;

fn log(msg: impl AsRef<str>) {
    logger::log("gamebackup", msg);
}

// ---------------------------------------------------------------------------
// Speed test

static SPEED_CANCEL: AtomicBool = AtomicBool::new(false);
static SPEED_RUNNING: AtomicBool = AtomicBool::new(false);

#[tauri::command]
pub async fn speed_test(app: AppHandle, mb: Option<u64>, threads: Option<usize>) -> CmdResult<speedtest::SpeedReport> {
    if SPEED_RUNNING.swap(true, Ordering::SeqCst) {
        return Err(tr!("测速已经在进行中", "A speed test is already running").into());
    }
    SPEED_CANCEL.store(false, Ordering::SeqCst);
    let result = blocking(move || {
        let cfg = config::load()?;
        let provider = gamebackup::open(&cfg)?;
        let mut opts = speedtest::SpeedOptions::default();
        if let Some(mb) = mb {
            opts.total_bytes = mb.clamp(16, 2048) * 1024 * 1024;
        }
        if let Some(t) = threads {
            opts.threads = t.clamp(1, 16);
        }
        let throttle = Throttle::new();
        let progress = |p: &speedtest::SpeedProgress| {
            if throttle.ready(p.done_bytes == 0 || p.done_bytes == p.total_bytes) {
                let _ = app.emit("speed-test-progress", p);
            }
        };
        speedtest::run(provider.files(), &opts, &SPEED_CANCEL, &progress)
    })
    .await;
    SPEED_RUNNING.store(false, Ordering::SeqCst);
    result
}

#[tauri::command]
pub async fn speed_test_cancel() -> CmdResult<()> {
    SPEED_CANCEL.store(true, Ordering::SeqCst);
    Ok(())
}

/// At most a few progress events per second.
struct Throttle(Mutex<Instant>);

impl Throttle {
    fn new() -> Self {
        Throttle(Mutex::new(Instant::now() - Duration::from_secs(1)))
    }
    fn ready(&self, force: bool) -> bool {
        let mut last = self.0.lock().unwrap();
        if force || last.elapsed() >= Duration::from_millis(250) {
            *last = Instant::now();
            true
        } else {
            false
        }
    }
}

// ---------------------------------------------------------------------------
// Jobs

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "BackupJob")]
pub struct JobView {
    /// backup | restore | delete
    #[ts(type = r#""backup" | "restore" | "delete""#)]
    pub kind: &'static str,
    pub phase: String,
    pub done: u64,
    pub total: u64,
    pub uploaded: u64,
    pub elapsed_secs: f64,
    /// Where a restore goes.
    pub target: Option<String>,
}

struct Job {
    view: JobView,
    cancel: Arc<AtomicBool>,
}

fn jobs() -> &'static Mutex<HashMap<String, Job>> {
    static JOBS: OnceLock<Mutex<HashMap<String, Job>>> = OnceLock::new();
    JOBS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn job(key: &str) -> Option<JobView> {
    jobs().lock().unwrap().get(key).map(|j| j.view.clone())
}

#[derive(Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "BackupFinished")]
pub(crate) struct Finished {
    key: String,
    /// As [`JobView::kind`].
    #[ts(type = r#""backup" | "restore" | "delete""#)]
    kind: &'static str,
    ok: bool,
    cancelled: bool,
    message: String,
    /// What the job reported, a different shape for each kind: a backup's
    /// `backup::Outcome`, a restore's report and path fixes (`json!`), a
    /// deletion's clean-up.
    #[ts(type = "unknown")]
    outcome: Option<Value>,
}

/// Run `work` as the job of `key` on a background thread.
fn start_job(
    app: &AppHandle,
    key: &str,
    kind: &'static str,
    target: Option<String>,
    work: impl FnOnce(&(dyn Fn(&str, u64, u64, u64, f64) + Sync), &AtomicBool) -> Result<(String, Option<Value>)> + Send + 'static,
) -> Result<()> {
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut all = jobs().lock().unwrap();
        if all.contains_key(key) {
            bail!(tr!("这个游戏已经有备份或恢复在进行", "A backup or restore of this game is already running"));
        }
        let view = JobView { kind, phase: "starting".into(), done: 0, total: 0, uploaded: 0, elapsed_secs: 0.0, target };
        all.insert(key.to_string(), Job { view, cancel: cancel.clone() });
    }
    log(format!("{key}: {kind} started"));
    let app = app.clone();
    let key = key.to_string();
    std::thread::spawn(move || {
        let throttle = Throttle::new();
        let progress = |phase: &str, done: u64, total: u64, uploaded: u64, elapsed: f64| {
            let view = {
                let mut all = jobs().lock().unwrap();
                let Some(j) = all.get_mut(&key) else { return };
                let changed = j.view.phase != phase;
                j.view.phase = phase.to_string();
                j.view.done = done;
                j.view.total = total;
                j.view.uploaded = uploaded;
                j.view.elapsed_secs = elapsed;
                if !throttle.ready(changed) {
                    return;
                }
                j.view.clone()
            };
            let _ = app.emit("game-backup-progress", json!({ "key": key, "job": view }));
        };
        let result = work(&progress, &cancel);
        jobs().lock().unwrap().remove(&key);
        let finished = match result {
            Ok((message, outcome)) => Finished { key: key.clone(), kind, ok: true, cancelled: false, message, outcome },
            Err(e) => Finished { key: key.clone(), kind, ok: false, cancelled: gamebackup::is_cancelled(&e), message: format!("{e:#}"), outcome: None },
        };
        log(format!("{key}: {kind} finished: ok={} {}", finished.ok, finished.message));
        let _ = app.emit("game-backup-finished", finished);
        let _ = app.emit("library-changed", ());
    });
    Ok(())
}

#[tauri::command]
pub async fn game_backup_cancel(key: String) -> CmdResult<()> {
    if let Some(j) = jobs().lock().unwrap().get(&key) {
        j.cancel.store(true, Ordering::SeqCst);
    }
    Ok(())
}

#[tauri::command]
pub async fn game_backup_job(key: String) -> CmdResult<Option<JobView>> {
    Ok(job(&key))
}

// ---------------------------------------------------------------------------
// Info

/// Where a restore goes by default and what is already on this PC.
#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RestoreDefaults {
    /// The version has a program (or whole folder) part.
    has_program: bool,
    /// The version has the game's own files.
    has_content: bool,
    program_name: Option<String>,
    program_version: Option<String>,
    /// A folder on this PC with this game's program in it.
    installed_program: Option<String>,
    /// That program is the backed-up one (same exe).
    installed_same: bool,
    /// Where the program goes by default (the backed-up folder when it is free).
    program_dir: Option<String>,
    /// Where the game's files go by default: where they were, else where this
    /// emulator's games were last restored to.
    content_dir: Option<String>,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "PendingRestore")]
pub struct PendingView {
    version: String,
    targets: restore::Targets,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "BackupInfo")]
pub struct Info {
    has_cloud: bool,
    cloud_kind: String,
    /// Baidu Netdisk / Quark: works but slow (show the warning).
    slow: bool,
    /// The program's folder (or the whole folder) on this PC.
    root: Option<String>,
    root_exists: bool,
    root_custom: bool,
    exe_missing: bool,
    /// Newest first.
    versions: Vec<Summary>,
    /// About how much this game's backups take in the cloud.
    stored_bytes: u64,
    /// Versions kept after a backup; 0 = all.
    keep: usize,
    /// The user's own exclude patterns.
    exclude: Vec<String>,
    default_exclude: Vec<String>,
    skip: Vec<Kind>,
    extra_content: Vec<String>,
    /// The game's rule describes its parts (emulators, recompilations);
    /// otherwise the whole folder is backed up.
    by_parts: bool,
    /// Why the game's files aren't backed up (a store installed it); none
    /// for third-party games.
    not_eligible: Option<String>,
    /// A recompilation: its program is a part the user can add.
    program_optional: bool,
    /// The user added it.
    with_program: bool,
    /// Files kept outside the chunks, by their place in the backup.
    external: BTreeMap<String, gamebackup::ExternalSetting>,
    /// Old versions that still have an emulator or firmware in them, until
    /// the user closes the line about them.
    legacy: Option<LegacyInfo>,
    job: Option<JobView>,
    pending_restore: Option<PendingView>,
    restore: Option<RestoreDefaults>,
    /// Problem reaching the cloud (the local part is still filled in).
    error: Option<String>,
}

/// Versions made before game backups left emulators and firmware out
/// ([`gamebackup::legacy_versions`]).
#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "BackupLegacy")]
pub struct LegacyInfo {
    versions: Vec<String>,
    /// About how much their emulator and firmware take (stored once, so the most of one version).
    bytes: u64,
    /// A newer version without them is there: deleting the old ones keeps a backup of the game.
    can_delete: bool,
}

fn game(key: &str) -> Result<GameEntry> {
    config::load()?.require_game(key).cloned()
}

/// A folder that is free for a restore: its parent exists and it is missing or empty.
fn free_dir(p: &str) -> Option<String> {
    let path = Path::new(p);
    let parent_ok = path.parent().is_some_and(|d| d.exists());
    let empty = std::fs::read_dir(path).map(|mut d| d.next().is_none()).unwrap_or(true);
    (parent_ok && empty).then(|| p.to_string())
}

fn file_hash(p: &Path) -> Option<String> {
    restore::hash_file(p).ok()
}

fn restore_defaults(cfg: &config::AppConfig, g: &GameEntry, m: &Manifest) -> RestoreDefaults {
    let program = m.components.iter().find(|c| matches!(c.kind, Kind::Program | Kind::Folder));
    let content = m.component(Kind::Content);
    // This game's program folder, or another game's with the same emulator.
    let installed: Option<PathBuf> = std::iter::once(g)
        .chain(cfg.games.iter().filter(|o| o.key != g.key && o.adapter.is_some() && o.adapter == g.adapter))
        .filter(|o| o.exe.as_ref().is_some_and(|e| e.is_file()))
        .find_map(ludonimbus_core::spec::install_dir);
    // The exe tells the versions apart; for a game its launcher builds, the launcher.
    let installed_same = match (program, &installed) {
        (Some(p), Some(dir)) => p.build.as_deref().or(p.exe.as_deref()).is_some_and(|exe| {
            let backed = p.files.iter().find(|f| f.p == exe).map(|f| f.h.clone());
            let local = components::split(exe).and_then(|(_, rest)| restore::safe_join(dir, rest).ok()).and_then(|f| file_hash(&f));
            backed.is_some() && backed == local
        }),
        _ => false,
    };
    let program_dir = installed.as_ref().map(|d| d.display().to_string()).or_else(|| program.and_then(|p| p.bases.get("program")).and_then(|d| free_dir(d)));
    let content_dir = content
        .and_then(|c| c.bases.get("content"))
        .filter(|d| Path::new(d).is_dir())
        .cloned()
        .or_else(|| g.adapter.as_deref().and_then(gamebackup::content_dir_for).map(|d| d.display().to_string()));
    RestoreDefaults {
        has_program: program.is_some(),
        has_content: content.is_some(),
        program_name: program.map(|p| p.name.clone()),
        program_version: program.and_then(|p| p.version.clone()),
        installed_program: installed.map(|d| d.display().to_string()),
        installed_same,
        program_dir,
        content_dir,
    }
}

fn info(key: &str) -> Result<Info> {
    let cfg = config::load()?;
    let g = cfg.require_game(key)?.clone();
    let s = gamebackup::settings(key);
    let root = gamebackup::backup_root(&g, &s);
    let adapter = g.adapter.as_deref().and_then(ludonimbus_core::adapters::find);
    let mut info = Info {
        has_cloud: cfg.cloud != config::CloudConfig::None,
        cloud_kind: ludonimbus_core::cloud::kind_id(&cfg.cloud).to_string(),
        slow: false,
        root_exists: root.as_ref().is_some_and(|r| r.is_dir()),
        root_custom: s.root.is_some(),
        exe_missing: !g.exe.as_ref().is_some_and(|e| e.exists()),
        root: root.map(|r| r.display().to_string()),
        versions: Vec::new(),
        stored_bytes: 0,
        keep: s.keep_count().unwrap_or(0),
        exclude: s.exclude.clone().unwrap_or_default(),
        default_exclude: scan::DEFAULT_EXCLUDES.iter().map(|s| s.to_string()).collect(),
        skip: s.skip.clone(),
        extra_content: s.extra_content.iter().map(|p| p.display().to_string()).collect(),
        by_parts: adapter.is_some(),
        not_eligible: gamebackup::not_eligible(&g),
        program_optional: adapter.is_some_and(|a| !a.is_emulator()),
        with_program: s.with_program,
        external: s.external.clone(),
        legacy: None,
        job: job(key),
        pending_restore: restore::pending(key).map(|(version, targets)| PendingView { version, targets }),
        restore: None,
        error: None,
    };
    info.slow = gamebackup::is_slow_cloud(&info.cloud_kind);
    if !info.has_cloud {
        return Ok(info);
    }
    let cloud = (|| -> Result<(Vec<Summary>, Option<Manifest>)> {
        let provider = gamebackup::open(&cfg)?;
        let store = provider.files();
        let versions = remote::list_versions(store, key)?;
        let latest = match versions.last() {
            Some(v) => Some(remote::read_manifest(store, key, v)?),
            None => None,
        };
        Ok((versions, latest))
    })();
    match cloud {
        Ok((versions, latest)) => {
            if let Some(m) = &latest {
                info.exclude = gamebackup::user_excludes(&s, Some(m));
                info.restore = Some(restore_defaults(&cfg, &g, m));
            }
            if let Some(newest) = versions.last() {
                info.stored_bytes = newest.stored_size + versions[..versions.len() - 1].iter().map(|v| v.new_bytes).sum::<u64>();
            }
            let legacy = gamebackup::legacy_versions(&g, &versions);
            if !legacy.is_empty() && !s.legacy_dismissed {
                let heavy = |v: &Summary| v.components.iter().filter(|c| matches!(c.kind, Kind::Program | Kind::Firmware)).map(|c| c.total_size).sum::<u64>();
                info.legacy = Some(LegacyInfo {
                    versions: legacy.iter().map(|v| v.id.clone()).collect(),
                    bytes: legacy.iter().map(|v| heavy(v)).max().unwrap_or(0),
                    can_delete: versions.len() > legacy.len(),
                });
            }
            info.versions = versions.into_iter().rev().collect();
        }
        Err(e) => info.error = Some(format!("{e:#}")),
    }
    Ok(info)
}

#[tauri::command]
pub async fn game_backup_info(key: String) -> CmdResult<Info> {
    blocking(move || info(&key)).await
}

/// What a backup would contain, by part, from this PC only.
#[tauri::command]
pub async fn game_backup_preview(key: String) -> CmdResult<Vec<backup::PreviewComponent>> {
    blocking(move || {
        let g = game(&key)?;
        let s = gamebackup::settings(&key);
        backup::preview(&g, &gamebackup::options(&s, None))
    })
    .await
}

#[derive(Deserialize, Default, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(rename = "BackupSettingsPatch", optional_fields)]
pub struct SettingsPatch {
    /// `""` = back to the game's folder.
    root: Option<String>,
    exclude: Option<Vec<String>>,
    /// 0 = keep all.
    keep: Option<usize>,
    skip: Option<Vec<Kind>>,
    extra_content: Option<Vec<String>>,
    with_program: Option<bool>,
    /// Every file kept outside the chunks (replaces what was there).
    external: Option<BTreeMap<String, gamebackup::ExternalSetting>>,
    legacy_dismissed: Option<bool>,
}

#[tauri::command]
pub async fn game_backup_set(key: String, patch: SettingsPatch) -> CmdResult<()> {
    blocking(move || {
        game(&key)?;
        gamebackup::update_settings(&key, |s| {
            if let Some(r) = patch.root {
                s.root = (!r.trim().is_empty()).then(|| PathBuf::from(r.trim()));
            }
            if let Some(e) = patch.exclude {
                s.exclude = Some(e.into_iter().map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect());
            }
            if let Some(k) = patch.keep {
                s.keep = Some(k.min(20));
            }
            if let Some(k) = patch.skip {
                s.skip = k;
            }
            if let Some(x) = patch.extra_content {
                s.extra_content = x.into_iter().filter(|p| !p.trim().is_empty()).map(PathBuf::from).collect();
            }
            if let Some(w) = patch.with_program {
                s.with_program = w;
            }
            if let Some(x) = patch.external {
                s.external = x;
            }
            if let Some(d) = patch.legacy_dismissed {
                s.legacy_dismissed = d;
            }
        })?;
        Ok(())
    })
    .await
}

/// A file of the game big enough to keep outside the chunks.
#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct BackupFile {
    /// Its place in the backup: the key of [`gamebackup::GameSettings::external`].
    logical: String,
    path: String,
    size: u64,
}

/// Files smaller than this are always uploaded.
const OUTSIDE_MIN: u64 = 1 << 20;

/// The game's files (its own files, or the whole folder) that could be kept
/// outside the chunks: 1 MB and bigger, biggest first.
fn big_files(key: &str) -> Result<Vec<components::PlannedFile>> {
    let g = game(key)?;
    let s = gamebackup::settings(key);
    let mut out: Vec<_> = components::plan(&g, &gamebackup::options(&s, None))?
        .into_iter()
        .filter(|c| matches!(c.kind, Kind::Content | Kind::Folder))
        .flat_map(|c| c.files)
        .filter(|f| f.size >= OUTSIDE_MIN)
        .collect();
    out.sort_by(|a, b| b.size.cmp(&a.size).then(a.logical.cmp(&b.logical)));
    Ok(out)
}

/// The biggest of [`big_files`], for the dialog.
#[tauri::command]
pub async fn game_backup_files(key: String) -> CmdResult<Vec<BackupFile>> {
    blocking(move || {
        Ok(big_files(&key)?.into_iter().take(200).map(|f| BackupFile { logical: f.logical, path: f.abs.display().to_string(), size: f.size }).collect())
    })
    .await
}

/// One entry of a folder in the user's cloud, outside Ludonimbus's folder.
#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CloudEntry {
    name: String,
    is_dir: bool,
    size: u64,
}

/// A folder of the user's cloud from the top of the drive (`""`), folders first.
#[tauri::command]
pub async fn game_backup_cloud_list(dir: String) -> CmdResult<Vec<CloudEntry>> {
    blocking(move || {
        ludonimbus_core::cloud::store::check_path(&dir).or_else(|e| if dir.is_empty() { Ok(()) } else { Err(e) })?;
        let outside = ludonimbus_core::cloud::outside_store(&config::load()?)?;
        let mut out: Vec<CloudEntry> =
            outside.list(dir.trim_matches('/'))?.into_iter().map(|e| CloudEntry { name: e.name, is_dir: e.is_dir, size: e.size }).collect();
        out.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        Ok(out)
    })
    .await
}

/// What the user chose in their cloud, or on this device.
#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CloudPicked {
    /// How many files.
    picked: usize,
    /// The game's files among them, by content: their place in the backup →
    /// the copy's place in the cloud.
    found: BTreeMap<String, String>,
}

fn game_files(key: &str) -> Result<Vec<copies::GameFile>> {
    use crate::commands::cloud::LOGIN_CANCEL;
    LOGIN_CANCEL.store(false, std::sync::atomic::Ordering::SeqCst);
    Ok(big_files(key)?.into_iter().map(Into::into).collect())
}

/// The game's files among `paths` in the user's cloud or, with `dir`, those
/// anywhere below it. Nothing is saved; the dialog shows them first.
/// `cloud_cancel_login` stops it.
#[tauri::command]
pub async fn game_backup_cloud_match(key: String, dir: Option<String>, paths: Vec<String>) -> CmdResult<CloudPicked> {
    use crate::commands::cloud::LOGIN_CANCEL;
    blocking(move || {
        let files = game_files(&key)?;
        let cfg = config::load()?;
        let outside = ludonimbus_core::cloud::outside_store(&cfg)?;
        let chosen = dir.is_none();
        let mut there = match dir {
            Some(dir) => copies::under(&outside, &dir, OUTSIDE_MIN, &LOGIN_CANCEL)?,
            None => copies::at(&outside, &paths)?,
        };
        if let Some(base) = match &cfg.cloud {
            CloudConfig::LocalFolder { path } => path.parent(),
            _ => None,
        } {
            let all = there.len();
            there = copies::not_own(there, base, &files);
            if chosen && there.len() < all {
                bail!(tr!("选的是这台电脑上的游戏文件本身，不是云盘里的副本", "That is the game's own file on this computer, not a copy in the cloud"));
            }
        }
        Ok(CloudPicked { picked: there.len(), found: copies::find_in(&outside, &files, &there, &LOGIN_CANCEL)? })
    })
    .await
}

/// Google Drive: let the user pick files in Google's picker, in the browser,
/// and find the game's among them. Otherwise [`game_backup_cloud_match`].
#[tauri::command]
pub async fn game_backup_cloud_pick(key: String) -> CmdResult<CloudPicked> {
    use crate::commands::cloud::LOGIN_CANCEL;
    blocking(move || {
        let files = game_files(&key)?;
        let picked = ludonimbus_core::cloud::pick_google_files(&config::load()?, Duration::from_secs(900), &LOGIN_CANCEL)?;
        Ok(CloudPicked { picked: picked.len(), found: copies::find(&files, &picked, &LOGIN_CANCEL)? })
    })
    .await
}

/// Pick a small file to attach to a file kept by its hash (4 MB at most).
#[tauri::command]
pub async fn game_backup_pick_attachment() -> CmdResult<Option<String>> {
    blocking(move || {
        let Some(p) = rfd::FileDialog::new().set_title(tr!("选择附件（最多 4 MB）", "Choose an attachment (4 MB at most)")).pick_file() else {
            return Ok(None);
        };
        if std::fs::metadata(&p)?.len() > gamebackup::MAX_ATTACHMENT {
            bail!(tr!("附件最多 4 MB", "An attachment can be 4 MB at most"));
        }
        Ok(Some(p.display().to_string()))
    })
    .await
}

/// The version `id` of `key`, and its manifest.
fn version_of(store: &dyn ludonimbus_core::cloud::store::Store, key: &str, id: &str) -> Result<Summary> {
    remote::list_versions(store, key)?
        .into_iter()
        .find(|s| s.id == id)
        .ok_or_else(|| anyhow!(tr!("云端已经没有这个版本了", "This version is no longer in the cloud")))
}

/// The big files of a restore of `version` to `targets`: all those the user
/// has to choose a copy of, and the biggest of the others.
#[tauri::command]
pub async fn game_backup_sources(key: String, version: String, targets: restore::Targets) -> CmdResult<Vec<sources::RestoreFile>> {
    blocking(move || {
        let cfg = config::load()?;
        let provider = gamebackup::open(&cfg)?;
        let store = provider.files();
        let outside = ludonimbus_core::cloud::outside_store(&cfg).ok();
        let all = sources::list(store, outside.as_deref(), &key, &version_of(store, &key, &version)?, &targets)?;
        let needed = all.iter().filter(|f| f.source == sources::Source::User).count();
        Ok(all.into_iter().take(needed.max(200)).collect())
    })
    .await
}

/// What copies of the big files of a restore are told by, and the config.
fn restore_wanted(key: &str, version: &str, targets: &restore::Targets) -> Result<(config::AppConfig, Vec<sources::Wanted>)> {
    use crate::commands::cloud::LOGIN_CANCEL;
    LOGIN_CANCEL.store(false, Ordering::SeqCst);
    let cfg = config::load()?;
    let provider = gamebackup::open(&cfg)?;
    let store = provider.files();
    let wanted = sources::wanted(store, key, &version_of(store, key, version)?, targets)?;
    Ok((cfg, wanted))
}

/// A restore's big files among `paths` on this device; without them, among
/// those the user picks now. `cloud_cancel_login` stops it, and the two below.
#[tauri::command]
pub async fn game_backup_restore_here(key: String, version: String, targets: restore::Targets, paths: Option<Vec<String>>) -> CmdResult<CloudPicked> {
    use crate::commands::cloud::LOGIN_CANCEL;
    blocking(move || {
        let paths: Vec<PathBuf> = match paths {
            Some(p) => p.into_iter().map(PathBuf::from).collect(),
            None => rfd::FileDialog::new().set_title(tr!("选择这个游戏的文件", "Choose this game's files")).pick_files().unwrap_or_default(),
        };
        if paths.is_empty() {
            return Ok(CloudPicked { picked: 0, found: BTreeMap::new() });
        }
        let (_, wanted) = restore_wanted(&key, &version, &targets)?;
        let found = sources::find_here(&wanted, &paths, &LOGIN_CANCEL)?;
        Ok(CloudPicked { picked: paths.len(), found: found.into_iter().map(|(k, p)| (k, p.display().to_string())).collect() })
    })
    .await
}

/// A restore's big files among `paths` in the user's cloud or, with `dir`,
/// those anywhere below it. `want`: the one a copy is chosen for.
#[tauri::command]
pub async fn game_backup_restore_match(
    key: String,
    version: String,
    targets: restore::Targets,
    want: Option<String>,
    dir: Option<String>,
    paths: Vec<String>,
) -> CmdResult<CloudPicked> {
    use crate::commands::cloud::LOGIN_CANCEL;
    blocking(move || {
        let (cfg, wanted) = restore_wanted(&key, &version, &targets)?;
        let outside = ludonimbus_core::cloud::outside_store(&cfg)?;
        let there = match dir {
            Some(dir) => copies::under(&outside, &dir, OUTSIDE_MIN, &LOGIN_CANCEL)?,
            None => copies::at(&outside, &paths)?,
        };
        Ok(CloudPicked { picked: there.len(), found: sources::find_in_cloud(&outside, &wanted, &there, want.as_deref(), &LOGIN_CANCEL)? })
    })
    .await
}

/// Google Drive: the same among files the user picks in Google's picker.
#[tauri::command]
pub async fn game_backup_restore_pick(key: String, version: String, targets: restore::Targets, want: Option<String>) -> CmdResult<CloudPicked> {
    use crate::commands::cloud::LOGIN_CANCEL;
    blocking(move || {
        let (cfg, wanted) = restore_wanted(&key, &version, &targets)?;
        let picked = ludonimbus_core::cloud::pick_google_files(&cfg, Duration::from_secs(900), &LOGIN_CANCEL)?;
        let there: Vec<copies::CloudFile> = picked.iter().map(|p| copies::CloudFile { path: p.path(), size: p.size }).collect();
        let outside = ludonimbus_core::cloud::outside_store(&cfg)?;
        Ok(CloudPicked { picked: there.len(), found: sources::find_in_cloud(&outside, &wanted, &there, want.as_deref(), &LOGIN_CANCEL)? })
    })
    .await
}

/// Attachments opened with the system's program; any other kind is only
/// shown in its folder (a file from the cloud is never run).
const OPENABLE: [&str; 4] = ["torrent", "txt", "nfo", "md"];

/// Download an attachment of `version` and open it (or show it in its folder).
#[tauri::command]
pub async fn game_backup_open_attachment(key: String, version: String, logical: String) -> CmdResult<String> {
    blocking(move || {
        let cfg = config::load()?;
        let provider = gamebackup::open(&cfg)?;
        let store = provider.files();
        let m = remote::read_manifest(store, &key, &version_of(store, &key, &version)?)?;
        let a = m
            .components
            .iter()
            .flat_map(|c| c.externals())
            .find(|(_, f, _)| f.p == logical)
            .and_then(|(_, _, x)| x.attachment.clone())
            .ok_or_else(|| anyhow!(tr!("这个文件没有附件", "This file has no attachment")))?;
        let dir = std::env::temp_dir().join("Ludonimbus-attachments").join(&key);
        let path = restore::fetch_attachment(store, &a, &dir)?;
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if OPENABLE.contains(&ext.as_str()) {
            ludonimbus_core::hostopen::open(&path)?;
        } else {
            opener::reveal(&path).map_err(|e| anyhow!("{e}"))?;
        }
        Ok(path.display().to_string())
    })
    .await
}

/// Pick any file (a ROM the rules don't know).
#[tauri::command]
pub async fn game_backup_pick_file(start: Option<String>) -> CmdResult<Option<String>> {
    blocking(move || {
        let mut d = rfd::FileDialog::new().set_title(tr!("选择属于这个游戏的文件", "Choose a file that belongs to this game"));
        if let Some(s) = start.map(PathBuf::from).and_then(|p| p.ancestors().find(|a| a.is_dir()).map(Path::to_path_buf)) {
            d = d.set_directory(s);
        }
        Ok(d.pick_file().map(|p| p.display().to_string()))
    })
    .await
}

// ---------------------------------------------------------------------------
// Backup / restore / delete

fn running(g: &GameEntry) -> bool {
    watcher::game_running(g)
}

#[tauri::command]
pub async fn game_backup_start(app: AppHandle, key: String) -> CmdResult<()> {
    blocking(move || {
        let cfg = config::load()?;
        let g = cfg.require_game(&key)?.clone();
        if running(&g) {
            bail!(tr!("游戏正在运行，请先退出游戏再备份", "The game is running. Quit it before backing up"));
        }
        let s = gamebackup::settings(&key);
        let device = cfg.device.clone();
        start_job(&app, &key.clone(), "backup", None, move |progress, cancel| {
            let provider = gamebackup::open(&cfg)?;
            let store = provider.files();
            let latest = if s.exclude.is_none() { gamebackup::latest(store, &key).ok().flatten() } else { None };
            let opts = backup::BackupOptions {
                components: gamebackup::options(&s, latest.as_ref().map(|(_, m)| m)),
                threads: gamebackup::default_threads(store.kind()),
                params: Default::default(),
                keep: s.keep_count(),
                comment: String::new(),
                external: s.external.clone(),
            };
            // Files the user says are in the cloud already are checked there.
            let outside = if s.external.values().any(|x| x.cloud.is_some()) { ludonimbus_core::cloud::outside_store(&cfg).ok() } else { None };
            let out = backup::backup_with(store, outside.as_deref(), &g, &device, &opts, cancel, &|p| {
                progress(p.phase, p.done, p.total, p.uploaded, p.elapsed_secs)
            })?;
            let message = match &out {
                backup::Outcome::Unchanged { .. } => tr!("游戏文件没有变化，不需要更新备份", "The game files haven't changed; the backup is up to date"),
                backup::Outcome::Created { uploaded, kept_outside, uploaded_instead, .. } => {
                    let mut m = tr!("备份完成，上传了 {} MB", "Backup finished; {} MB uploaded", uploaded / 1_048_576);
                    if *kept_outside > 0 {
                        m += &tr!(
                            "；{} 个文件没有上传（云盘里已有，或选了不上传）",
                            "; {} files weren't uploaded (already in the cloud, or left out)",
                            kept_outside
                        );
                    }
                    if !uploaded_instead.is_empty() {
                        m += &tr!(
                            "；云盘里没找到一样的 {} 个文件，这次上传了",
                            "; {} files weren't found as they are in the cloud, so they were uploaded",
                            uploaded_instead.len()
                        );
                    }
                    m
                }
            };
            Ok((message, serde_json::to_value(&out).ok()))
        })
    })
    .await
}

/// The folder a restore into `chosen` would use (see `restore::resolve_target`).
#[tauri::command]
pub async fn game_backup_resolve_target(chosen: String, original: String) -> CmdResult<String> {
    Ok(restore::resolve_target(Path::new(&chosen), &original).display().to_string())
}

#[tauri::command]
pub async fn game_backup_restore(app: AppHandle, key: String, version: String, targets: restore::Targets, fix: bool) -> CmdResult<()> {
    blocking(move || {
        let cfg = config::load()?;
        let g = cfg.require_game(&key)?.clone();
        if running(&g) {
            bail!(tr!("游戏正在运行，请先退出游戏再恢复", "The game is running. Quit it before restoring"));
        }
        let shown = targets.content.as_ref().unwrap_or(&targets.program).display().to_string();
        start_job(&app, &key.clone(), "restore", Some(shown), move |progress, cancel| {
            let provider = gamebackup::open(&cfg)?;
            let store = provider.files();
            let summary = remote::list_versions(store, &key)?
                .into_iter()
                .find(|s| s.id == version)
                .ok_or_else(|| anyhow!(tr!("云端已经没有这个版本了", "This version is no longer in the cloud")))?;
            let threads = gamebackup::default_threads(store.kind());
            // Files the backup points at in the cloud come from there.
            let outside = ludonimbus_core::cloud::outside_store(&cfg).ok();
            let (m, report) = restore::restore_with(store, outside.as_deref(), &key, &summary, &targets, threads, cancel, &|p| {
                progress(p.phase, p.done, p.total, 0, p.elapsed_secs)
            })?;
            let mut notes = vec![if report.kept > 0 {
                tr!(
                    "恢复完成：写入 {} 个文件，{} 个已经在本机，没有改动",
                    "Restored: {} files written, {} were already here and left as they are",
                    report.files,
                    report.kept
                )
            } else {
                tr!("恢复完成：写入 {} 个文件", "Restored: {} files written", report.files)
            }];
            let mut fixed = None;
            if fix {
                progress("fixing", 0, 0, 0, 0.0);
                match install::fix_paths(&key, &m, &targets) {
                    Ok(f) => {
                        if let Some(name) = &f.emulator_missing {
                            notes.push(tr!(
                                "这台设备上没找到 {name}：装好后在游戏页选它的程序，就能启动这个游戏",
                                "{name} wasn't found on this device: install it, then choose its program on the game's page to start the game"
                            ));
                        }
                        match f.shortcut {
                            install::ShortcutFix::NeedsSteamClosed => notes.push(tr!(
                                "Steam 正在运行，快捷方式还指向旧位置：关闭 Steam 后在这里点「更新 Steam 快捷方式」",
                                "Steam is running, so its shortcut still points at the old place: close Steam, then click \"Update the Steam shortcut\" here"
                            )),
                            install::ShortcutFix::Failed(ref e) => notes.push(tr!("没能更新 Steam 快捷方式：{e}", "Couldn't update the Steam shortcut: {e}")),
                            _ => {}
                        }
                        fixed = serde_json::to_value(&f).ok();
                    }
                    Err(e) => notes.push(tr!("没能修正游戏路径：{e:#}", "Couldn't fix the game's paths: {e:#}")),
                }
                progress("saves", 0, 0, 0, 0.0);
                match install::pull_saves(&key) {
                    Ok(_) => notes.push(tr!("已拉取云存档", "Saves pulled from the cloud")),
                    Err(e) => notes.push(tr!("存档没有拉取：{e:#}", "Saves weren't pulled: {e:#}")),
                }
            }
            Ok((notes.join("\n"), Some(json!({ "report": report, "fix": fixed }))))
        })
    })
    .await
}

#[tauri::command]
pub async fn game_backup_delete(app: AppHandle, key: String, version: String) -> CmdResult<()> {
    blocking(move || {
        let cfg = config::load()?;
        cfg.require_game(&key)?;
        let device = cfg.device.clone();
        start_job(&app, &key.clone(), "delete", None, move |progress, _cancel| {
            let provider = gamebackup::open(&cfg)?;
            let store = provider.files();
            let lock = remote::Lock::acquire(store, &key, &device.id, &device.name, "cleanup")?;
            remote::delete_version(store, &key, &version)?;
            let gc = remote::collect_garbage(store, (&device.id, &device.name), Some(&key), &|d, t| progress("cleaning", d as u64, t as u64, 0, 0.0))?;
            lock.release()?;
            let message = if let Some(reason) = gc.reason.as_deref().filter(|_| gc.postponed) {
                tr!("已删除这个版本；不再使用的数据以后再清理：{}", "Version deleted; unused data is cleaned up later: {}", reason)
            } else if gc.postponed {
                tr!("已删除这个版本；有设备正在备份，不再使用的数据以后再清理", "Version deleted; a device is backing up, so unused data is cleaned up later")
            } else if gc.recent_bytes > 0 {
                // Chunks written in the last day are left for a later clean-up.
                tr!(
                    "已删除这个版本，释放了 {} MB；最近一天上传的 {} MB 下次清理时释放",
                    "Version deleted; {} MB freed, and {} MB uploaded in the last day at the next clean-up",
                    gc.freed_bytes / 1_048_576,
                    gc.recent_bytes / 1_048_576
                )
            } else {
                tr!("已删除这个版本，释放了 {} MB", "Version deleted; {} MB freed", gc.freed_bytes / 1_048_576)
            };
            Ok((message, serde_json::to_value(&gc).ok()))
        })
    })
    .await
}

/// Delete several versions of `key` (the old ones that still have an
/// emulator or firmware in them), then the data no version uses any more.
#[tauri::command]
pub async fn game_backup_delete_versions(app: AppHandle, key: String, versions: Vec<String>) -> CmdResult<()> {
    blocking(move || {
        let cfg = config::load()?;
        cfg.require_game(&key)?;
        let device = cfg.device.clone();
        start_job(&app, &key.clone(), "delete", None, move |progress, _cancel| {
            let provider = gamebackup::open(&cfg)?;
            let store = provider.files();
            let lock = remote::Lock::acquire(store, &key, &device.id, &device.name, "cleanup")?;
            for v in &versions {
                remote::delete_version(store, &key, v)?;
            }
            let gc = remote::collect_garbage(store, (&device.id, &device.name), Some(&key), &|d, t| progress("cleaning", d as u64, t as u64, 0, 0.0))?;
            lock.release()?;
            let message = if gc.postponed {
                tr!("已删除 {} 个旧版本；不再使用的数据以后再清理", "{} old versions deleted; unused data is cleaned up later", versions.len())
            } else {
                tr!("已删除 {} 个旧版本，释放了 {} MB", "{} old versions deleted; {} MB freed", versions.len(), gc.freed_bytes / 1_048_576)
            };
            Ok((message, serde_json::to_value(&gc).ok()))
        })
    })
    .await
}

// ---------------------------------------------------------------------------
// Steam plugin (through the local API)

fn pending_install() -> &'static Mutex<Option<String>> {
    static P: OnceLock<Mutex<Option<String>>> = OnceLock::new();
    P.get_or_init(|| Mutex::new(None))
}

/// Open the restore dialog when the game's page opens next ("install from
/// the cloud" for a game only the cloud has, after it was added here).
#[tauri::command]
pub async fn game_backup_request_install(key: String) -> CmdResult<()> {
    *pending_install().lock().unwrap() = Some(key);
    Ok(())
}

/// The plugin asked to install this game: the game page opens the restore dialog.
#[tauri::command]
pub async fn game_backup_take_install(key: String) -> CmdResult<bool> {
    let mut p = pending_install().lock().unwrap();
    if p.as_deref() == Some(key.as_str()) {
        *p = None;
        return Ok(true);
    }
    Ok(false)
}

struct Cached {
    at: Instant,
    latest: Option<Summary>,
}

fn cache() -> &'static Mutex<HashMap<String, Cached>> {
    static C: OnceLock<Mutex<HashMap<String, Cached>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

fn refreshing() -> &'static Mutex<std::collections::HashSet<String>> {
    static R: OnceLock<Mutex<std::collections::HashSet<String>>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(Default::default()))
}

/// `GET /v1/games/{key}/gamebackup`: whether the game's files are missing,
/// the newest backup (looked up in the background, cached 5 minutes) and
/// the running job. Never waits for the cloud.
pub fn agent_status(key: &str) -> Result<Value> {
    let cfg = config::load()?;
    let g = cfg.require_game(key)?.clone();
    let exe_missing = !g.exe.as_ref().is_some_and(|e| e.exists());
    let cached = cache().lock().unwrap().get(key).map(|c| (c.at, c.latest.clone()));
    let stale = cached.as_ref().is_none_or(|(at, _)| at.elapsed() > Duration::from_secs(300));
    if stale && exe_missing && cfg.cloud != config::CloudConfig::None && refreshing().lock().unwrap().insert(key.to_string()) {
        let key = key.to_string();
        std::thread::spawn(move || {
            let latest = gamebackup::open(&cfg).and_then(|p| remote::list_versions(p.files(), &key)).map(|mut v| v.pop());
            if let Ok(latest) = latest {
                cache().lock().unwrap().insert(key.clone(), Cached { at: Instant::now(), latest });
            }
            refreshing().lock().unwrap().remove(&key);
        });
    }
    let latest = cached.and_then(|(_, l)| l);
    Ok(json!({
        "exeMissing": exe_missing,
        "checked": cache().lock().unwrap().contains_key(key),
        "latest": latest.map(|s| json!({ "versionId": s.id, "createdAt": s.created_at, "totalSize": s.total_size, "deviceName": s.device_name })),
        "job": job(key),
        "lang": ludonimbus_core::i18n::current().code(),
    }))
}

/// `POST /v1/games/{key}/gamebackup/install`: show the game in Ludonimbus
/// with the restore dialog open (the folder is chosen there).
pub fn agent_install(app: &AppHandle, key: &str) -> Result<Value> {
    game(key)?;
    *pending_install().lock().unwrap() = Some(key.to_string());
    show_main(app);
    let _ = app.emit("open-game", key.to_string());
    let _ = app.emit("game-backup-install", key.to_string());
    Ok(json!({ "ok": true }))
}
