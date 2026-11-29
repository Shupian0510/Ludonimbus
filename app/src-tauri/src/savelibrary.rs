//! Commands for the save library (docs/plan-phase5.md §5): games only the
//! cloud has, versions installed here that aren't in the library yet,
//! linking versions of one game, and moving saves from one version to
//! another (the save migration screen).

use crate::commands::{blocking, cloud_only_views, CloudOnlyView, CmdResult};
use crate::{busy, watcher};
use anyhow::bail;
use ludonimbus_core::cloud::gamedata::Folders;
use ludonimbus_core::gamebackup::{self, remote};
use ludonimbus_core::sync::Ctx;
use ludonimbus_core::{artsync, config, elsewhere, installs, logger, logos, playtime, process, savelib, transfer};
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
                            let result = Folders::of(cloud, &cg.key).and_then(|at| artsync::pull(cloud.files(), &ctx.cfg, &at, None));
                            if let Err(e) = result {
                                logger::log("app", format!("{}: artwork download failed: {e:#}", cg.key));
                            }
                        }
                    }
                }
                Err(e) => error = Some(format!("{e:#}")),
            }
        }
        // Links taken over from the cloud are in the config now.
        let cfg = config::load()?;
        let cached = savelib::cached(&cfg);
        let families = savelib::index(&cfg, &cached.games);
        let playtimes = crate::commands::Playtimes::new(&cfg, &families);
        Ok(CloudLibrary {
            cloud_only: cloud_only_views(&cfg, &cached.games, &families, &playtimes, &cached.tags),
            families,
            fetched_at: cached.fetched_at,
            error,
        })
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
        let _ = artsync::pull(store, &ctx.cfg, &at, None);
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
    /// `steam:<app id>` or `xbox:<folder>`.
    id: String,
    name: String,
    /// `steam` or `xbox`.
    store: String,
    /// Its store's logo.
    logo: Option<String>,
    /// A version of the game asked about.
    same: bool,
}

/// Versions installed on this PC that aren't in the library (games Steam
/// or the Xbox app installed); with `key`, which of them are versions of
/// that game.
#[tauri::command]
pub async fn other_installs(key: Option<String>) -> CmdResult<Vec<InstallView>> {
    blocking(move || {
        let cfg = config::load()?;
        let list = installs::list(&cfg);
        let same: HashSet<String> = match &key {
            Some(k) => installs::same_game(&cfg, &savelib::cached(&cfg).games, k, &list).into_iter().map(|i| i.id.clone()).collect(),
            None => HashSet::new(),
        };
        Ok(list
            .into_iter()
            .map(|i| InstallView {
                logo: logos::for_game(&i.entry, None).and_then(|f| crate::art::logo_url(&f)),
                same: same.contains(&i.id),
                id: i.id,
                name: i.name,
                store: i.store,
            })
            .collect())
    })
    .await
}

/// Add a version installed on this PC (one of `other_installs`); its key.
#[tauri::command]
pub async fn add_install(id: String) -> CmdResult<String> {
    blocking(move || {
        let g = installs::add(&config::load()?, &id)?;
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
}

/// What moving the saves `request` names would do: where each file goes and
/// why, what stays behind, what stops it now (docs/plan-migration.md).
#[tauri::command]
pub async fn migration_plan(request: transfer::Request) -> CmdResult<transfer::Plan> {
    blocking(move || transfer::plan(&Ctx::load()?, &request, &AppProbe { count_busy: true })).await
}

/// What stops the migration now, of what can change while the screen is
/// open (a game or the Xbox app running, a sync): checked every few seconds.
#[tauri::command]
pub async fn migration_blockers(request: transfer::Request) -> CmdResult<Vec<transfer::Blocker>> {
    blocking(move || Ok(transfer::blockers(&config::load()?, &request, &AppProbe { count_busy: true }))).await
}

/// Move the saves: checked again, then written (the target's saves kept in
/// the cloud first). A failure is in the report, with its reason.
#[tauri::command]
pub async fn migration_run(request: transfer::Request) -> CmdResult<transfer::Report> {
    blocking(move || {
        let ctx = Ctx::load()?;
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
