//! Commands for the save library (docs/archive/plan-phase5.md §5): games only the
//! cloud has, versions installed here that aren't in the library yet,
//! linking versions of one game, and moving saves from one version to
//! another (the save migration screen).

use crate::commands::{blocking, cloud_only_views, CloudOnlyView, CmdResult};
use crate::{busy, watcher};
use anyhow::bail;
use ludonimbus_core::cloud::gamedata::Folders;
use ludonimbus_core::config::GameEntry;
use ludonimbus_core::gamebackup::{self, remote};
use ludonimbus_core::snapshot::SnapshotSummary;
use ludonimbus_core::sync::Ctx;
use ludonimbus_core::{artsync, cloudtrash, config, elsewhere, installs, logger, logos, players, playtime, process, savelib, transfer};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use ts_rs::TS;

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CloudLibrary {
    cloud_only: Vec<CloudOnlyView>,
    /// key → family for every game (this PC's and the cloud's).
    families: HashMap<String, String>,
    fetched_at: Option<chrono::DateTime<chrono::Utc>>,
    /// Why the list couldn't be fetched (the cached one is returned).
    error: Option<String>,
}

/// Fetch the cloud's game list (kept on this PC for offline use) and the
/// artwork of games this PC doesn't have yet.
#[tauri::command]
pub async fn refresh_cloud_library() -> CmdResult<CloudLibrary> {
    blocking(|| {
        let ctx = Ctx::load()?;
        let mut error = None;
        if ctx.has_cloud() {
            match ctx.cloud().and_then(|c| savelib::refresh(&ctx.cfg, c)) {
                Ok(list) => {
                    let cloud = ctx.cloud()?;
                    for cg in list.games.iter().filter(|c| ctx.cfg.game(&c.key).is_none()) {
                        if ludonimbus_core::localart::file(&cg.key, "cover").is_none() {
                            let result = Folders::of(cloud, &cg.key).and_then(|at| artsync::pull(cloud.files(), &at));
                            if let Err(e) = result {
                                logger::log("app", format!("{}: artwork download failed: {e:#}", cg.key));
                            }
                        }
                    }
                    // Those still without images get automatic ones, in the background.
                    crate::autoart::kick();
                }
                Err(e) => error = Some(format!("{e:#}")),
            }
        }
        // Links taken over from the cloud are in the config now.
        let cfg = config::load()?;
        let cached = savelib::cached(&cfg);
        let families = savelib::index(&cfg, &cached.games);
        let playtimes = crate::commands::Playtimes::new(&cfg, &families);
        if error.is_none() && ctx.has_cloud() {
            purge_deleted_now_and_then();
        }
        Ok(CloudLibrary { cloud_only: cloud_only_views(&cfg, &cached, &families, &playtimes, false), families, fetched_at: cached.fetched_at, error })
    })
    .await
}

/// Games deleted from the library 30 days ago or more go for good, in the
/// background, at most every six hours.
fn purge_deleted_now_and_then() {
    use std::sync::atomic::{AtomicI64, Ordering};
    static LAST: AtomicI64 = AtomicI64::new(0);
    let now = chrono::Utc::now();
    let last = LAST.load(Ordering::SeqCst);
    if now.timestamp() - last < 6 * 3600 || LAST.compare_exchange(last, now.timestamp(), Ordering::SeqCst, Ordering::SeqCst).is_err() {
        return;
    }
    std::thread::spawn(move || {
        if let Ok(ctx) = Ctx::load() {
            let n = cloudtrash::purge_expired(&ctx, now);
            if n > 0 {
                logger::log("app", format!("{n} deleted games went for good"));
            }
        }
    });
}

/// Delete games only the cloud has from the library, into 「最近删除」
/// (`cloudtrash`): put back from there for 30 days.
#[tauri::command]
pub async fn delete_cloud_games(keys: Vec<String>) -> CmdResult<()> {
    blocking(move || {
        let ctx = Ctx::load()?;
        cloudtrash::delete(&ctx, &keys, chrono::Utc::now())?;
        Ok(())
    })
    .await
}

/// Put games back from 「最近删除」.
#[tauri::command]
pub async fn restore_cloud_games(keys: Vec<String>) -> CmdResult<()> {
    blocking(move || {
        let ctx = Ctx::load()?;
        cloudtrash::restore(&ctx, &keys)?;
        Ok(())
    })
    .await
}

/// Delete a game in 「最近删除」 for good. `back`: it is in use, so it is in
/// the library again instead: a device uploaded to it after it was deleted,
/// or it isn't deleted any more, or never was (the page is from before).
#[tauri::command]
pub async fn purge_cloud_game(key: String) -> CmdResult<bool> {
    blocking(move || {
        let ctx = Ctx::load()?;
        Ok(cloudtrash::purge(&ctx, &key)? != cloudtrash::Purged::Gone)
    })
    .await
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "CloudGameBackup")]
pub struct GameBackupView {
    versions: usize,
    size: u64,
    created_at: chrono::DateTime<chrono::Utc>,
    device_name: String,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CloudGameInfo {
    playtime: crate::commands::PlaytimeView,
    /// The newest backup of the game itself, when there is one.
    game_backup: Option<GameBackupView>,
}

/// Playtime and game backup of a game only the cloud has.
#[tauri::command]
pub async fn cloud_game_info(key: String) -> CmdResult<CloudGameInfo> {
    blocking(move || {
        let ctx = Ctx::load()?;
        let cloud = ctx.cloud()?;
        let store = cloud.files();
        // The game's folders; its key's own when the cloud can't say (a game
        // only the cloud has).
        let at = Folders::of(cloud, &key).unwrap_or_else(|_| Folders::of_key(&key));
        let playtime = playtime::sync(store, &ctx.cfg, &at).unwrap_or_else(|_| playtime::summary(&ctx.cfg, &key));
        let _ = artsync::pull(store, &at);
        let game_backup = gamebackup::open(&ctx.cfg).and_then(|p| remote::list_versions(p.files(), &key)).ok().and_then(|v| {
            let n = v.len();
            v.into_iter().last().map(|s| GameBackupView { versions: n, size: s.total_size, created_at: s.created_at, device_name: s.device_name })
        });
        let playtime = crate::commands::playtime_view(playtime);
        Ok(CloudGameInfo { playtime, game_backup })
    })
    .await
}

/// Show `keys` as versions of one game.
#[tauri::command]
pub async fn link_games(keys: Vec<String>) -> CmdResult<()> {
    blocking(move || {
        let ctx = Ctx::load()?;
        savelib::link(ctx.cloud().ok(), &keys)?;
        Ok(())
    })
    .await
}

/// Stop showing `key` together with other games.
#[tauri::command]
pub async fn unlink_game(key: String) -> CmdResult<()> {
    blocking(move || {
        let ctx = Ctx::load()?;
        savelib::unlink(ctx.cloud().ok(), &key)
    })
    .await
}

/// A version of a game installed on this PC that isn't in the library.
#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "OtherInstall")]
pub struct InstallView {
    /// `steam:<app id>`, else the platform scan's id (`xbox:<folder>`,
    /// `epic:<app name>`…).
    id: String,
    name: String,
    /// The platform that installed it (`steam`, `xbox`, `epic`, `gog`…).
    store: String,
    /// That platform's name (`Epic Games`).
    store_name: String,
    /// Its store's logo.
    logo: Option<String>,
    /// A version of the game asked about.
    same: bool,
    /// The game it is a version of (its family, as `GameView.family`), when
    /// one in the library or the cloud shares an id with it.
    family: Option<String>,
    /// Its group: the family, else shared with the other installs it shares
    /// an id with (「存档转换」 lists a group of two or more).
    group: String,
    /// What its saves are, as `GameView.format`.
    format: savelib::SaveFormat,
}

/// Versions installed on this PC that aren't in the library (games Steam
/// or another platform installed); with `key`, which of them are versions
/// of that game.
#[tauri::command]
pub async fn other_installs(key: Option<String>) -> CmdResult<Vec<InstallView>> {
    blocking(move || {
        let cfg = config::load()?;
        let list = installs::list(&cfg);
        let cloud = savelib::cached(&cfg).games;
        let same: HashSet<String> = match &key {
            Some(k) => installs::same_game(&cfg, &cloud, k, &list).into_iter().map(|i| i.id.clone()).collect(),
            None => HashSet::new(),
        };
        let mut families = installs::families(&cfg, &cloud, &list);
        Ok(list
            .into_iter()
            .map(|i| {
                let (family, group) = families.remove(&i.id).unwrap_or_else(|| (None, i.id.clone()));
                InstallView {
                    format: savelib::format_of(&i.entry),
                    logo: logos::for_game(&i.entry, None).and_then(|f| crate::art::logo_url(&f)),
                    same: same.contains(&i.id),
                    store_name: ludonimbus_core::stores::name(&i.store).to_string(),
                    family,
                    group,
                    id: i.id,
                    name: i.name,
                    store: i.store,
                }
            })
            .collect())
    })
    .await
}

/// The saves of the players of a Switch that 「存档转换」 can take from: they
/// are on lines of their own, which no game in the library follows.
#[tauri::command]
pub async fn player_saves() -> CmdResult<Vec<players::Player>> {
    blocking(|| players::list(&Ctx::load()?)).await
}

/// The newest save of a version that is only in the cloud (or a player's of
/// a Switch), for 「存档转换」 to take.
#[tauri::command]
pub async fn newest_to_convert(key: String) -> CmdResult<Option<SnapshotSummary>> {
    blocking(move || transfer::newest(&Ctx::load()?, &key)).await
}

/// Add a version installed on this PC (one of `other_installs`); its key.
#[tauri::command]
pub async fn add_install(id: String) -> CmdResult<String> {
    blocking(move || {
        let g = installs::add(&config::load()?, &id)?;
        crate::autoart::kick();
        Ok(crate::commands::adopt_cloud_key(g.key))
    })
    .await
}

/// What the migration screen checks: the programs running on this PC, the
/// launch wrapper, and this app's syncs (unless the caller holds the
/// target's itself).
struct AppProbe {
    count_busy: bool,
}

impl transfer::Probe for AppProbe {
    fn processes(&self) -> Vec<String> {
        process::process_names()
    }
    fn wrapper(&self, key: &str) -> bool {
        watcher::runner_active(key)
    }
    fn busy(&self, key: &str) -> bool {
        self.count_busy && busy::is_busy(key)
    }
    fn steam(&self, g: &GameEntry) -> bool {
        transfer::System.steam(g)
    }
}

/// What moving the saves `request` names would do: where each file goes and
/// why, what stays behind, what stops it now (docs/archive/plan-migration.md).
#[tauri::command]
pub async fn migration_plan(request: transfer::Request) -> CmdResult<transfer::Plan> {
    blocking(move || {
        // Versions outside the library become entries for the time it takes ("存档转换").
        let (ctx, request) = transfer::prepare(Ctx::load()?, &request)?;
        transfer::plan(&ctx, &request, &AppProbe { count_busy: true })
    })
    .await
}

/// What stops the migration now, of what can change while the screen is
/// open (a game or the Xbox app running, a sync): checked every few seconds.
#[tauri::command]
pub async fn migration_blockers(request: transfer::Request) -> CmdResult<Vec<transfer::Blocker>> {
    blocking(move || {
        let (ctx, request) = transfer::prepare(Ctx::load()?, &request)?;
        Ok(transfer::blockers(&ctx.cfg, &request, &AppProbe { count_busy: true }))
    })
    .await
}

/// Move the saves: checked again, then written (the target's saves kept in
/// the cloud first; outside the library, on this PC). A failure is in the
/// report, with its reason.
#[tauri::command]
pub async fn migration_run(request: transfer::Request) -> CmdResult<transfer::Report> {
    blocking(move || {
        let (ctx, request) = transfer::prepare(Ctx::load()?, &request)?;
        let Some(_busy) = busy::begin(&request.target) else {
            let name = ctx.cfg.game(&request.target).map(elsewhere::version_name).unwrap_or_default();
            bail!(transfer::Blocker::Syncing { name }.text());
        };
        let report = transfer::run(&ctx, &request, &AppProbe { count_busy: false });
        if let Some(f) = &report.failed {
            logger::log("app", format!("{}: moving saves from {} failed: {}", request.target, request.from.key, f.reason));
        }
        Ok(report)
    })
    .await
}

/// The conversions into games outside the library whose saves before are
/// kept on this PC, newest first (「存档转换」's list, each can be undone).
#[tauri::command]
pub async fn kept_conversions() -> CmdResult<Vec<ludonimbus_core::keephere::Kept>> {
    blocking(|| Ok(ludonimbus_core::keephere::list())).await
}

/// Take a conversion into a game outside the library back: its saves as
/// they were. The game's name.
#[tauri::command]
pub async fn undo_conversion(id: String) -> CmdResult<String> {
    blocking(move || {
        let name = ludonimbus_core::keephere::undo(&id)?;
        logger::log("app", format!("conversion {id} into {name} undone"));
        Ok(name)
    })
    .await
}
