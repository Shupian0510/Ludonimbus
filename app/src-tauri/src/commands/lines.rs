//! Who a game syncs with: the 「同步」 row of its page (`versions`), the save
//! line it follows on this device, and taking the progress of another line.

use super::overview::{platform_marks, PlatformMark};
use super::saves::too_new_ids;
use super::{blocking, restoring_while_running, with_free_game, with_game, CmdResult};
use ludonimbus_core::sync::{self, Outcome};
use ludonimbus_core::{config, presence, savelib, state, versions};
use serde::Serialize;
use std::collections::BTreeMap;
use ts_rs::TS;

/// Make the game follow another save line on this device: `kind` is
/// `shared`, `independent` (with a `name` for the line, or none) or `follow`
/// (with the `line` another device keeps).
#[tauri::command]
pub async fn use_game_line(key: String, kind: String, line: Option<String>, name: Option<String>) -> CmdResult<Outcome> {
    blocking(move || {
        let choice = match (kind.as_str(), line) {
            ("independent", _) => sync::LineChoice::Independent { name },
            ("follow", Some(line)) => sync::LineChoice::Follow { line },
            _ => sync::LineChoice::Shared,
        };
        let running = ludonimbus_core::tr!("游戏正在运行，退出游戏后再改", "The game is running; change this after you quit");
        with_free_game(&key, running, |ctx, g| sync::use_line(ctx, g, choice))
    })
    .await
}

/// A game page's 「同步」 row, with how to show the programs the versions run
/// in.
#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct GameSync {
    row: versions::SyncRow,
    /// What this version runs on ([`sync::platform`]).
    platform: String,
    platforms: BTreeMap<String, PlatformMark>,
}

/// Which devices and other versions the game syncs with, and which it could
/// ([`versions::row`]). Nothing changes.
#[tauri::command]
pub async fn game_sync(key: String) -> CmdResult<GameSync> {
    blocking(move || {
        with_game(&key, |ctx, g| {
            let row = versions::row(ctx, g)?;
            let platforms = platform_marks(&ctx.cfg, row.versions.iter().map(|v| v.platform.as_str()));
            Ok(GameSync { row, platform: sync::platform(g), platforms })
        })
    })
    .await
}

/// Turn syncing with another version of the game on or off, for this version
/// on every device ([`versions::turn`]). `version`: its id in the row.
#[tauri::command]
pub async fn turn_sync(key: String, version: String, on: bool) -> CmdResult<Outcome> {
    blocking(move || {
        let running = ludonimbus_core::tr!("游戏正在运行，退出游戏后再改", "The game is running; change this after you quit");
        with_free_game(&key, running, |ctx, g| versions::turn(ctx, g, &version, on))
    })
    .await
}

/// Turn online auto-sync on or off for the save line the game `key`
/// follows here: for every device on that line ([`sync::auto`]). Turned on,
/// the background looks at once.
#[tauri::command]
pub async fn set_auto_sync(key: String, on: bool) -> CmdResult<()> {
    blocking(move || {
        with_game(&key, |ctx, g| sync::auto::set(ctx, g, on))?;
        if on {
            crate::watcher::wake_auto_pull();
        }
        Ok(())
    })
    .await
}

/// The window came to the front: the background looks for the other
/// devices' news now (one listing), not at its next round.
#[tauri::command]
pub async fn wake_background() -> CmdResult<()> {
    crate::watcher::wake_auto_pull();
    Ok(())
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct GameDevices {
    devices: Vec<presence::DeviceHas>,
    platforms: BTreeMap<String, PlatformMark>,
}

/// The other devices that have the game `key`, in their library or
/// installed there and not added, as their lists of games say
/// ([`presence`]): the copy kept with the cloud's game list, no request.
#[tauri::command]
pub async fn game_devices(key: String) -> CmdResult<GameDevices> {
    blocking(move || {
        let cfg = config::load()?;
        let cached = savelib::cached(&cfg);
        let record = state::game(&key).line.map(|l| l.game).or_else(|| cfg.game(&key).and_then(|g| g.record.clone()));
        let devices = presence::others_with(&cached.presence, &cfg.device.id, &key, record.as_deref());
        let platforms = platform_marks(&cfg, devices.iter().map(|d| d.platform.as_str()));
        Ok(GameDevices { devices, platforms })
    })
    .await
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct OtherSaves {
    saves: Vec<sync::OtherSave>,
    platforms: BTreeMap<String, PlatformMark>,
    /// As [`SnapshotList::too_new`](super::saves::SnapshotList::too_new).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<_>", optional)]
    too_new: Vec<String>,
}

/// The newest version of each save line of the game this device doesn't
/// follow.
#[tauri::command]
pub async fn other_saves(key: String) -> CmdResult<OtherSaves> {
    blocking(move || {
        with_game(&key, |ctx, g| {
            let saves = sync::other_saves(ctx, g)?;
            let platforms = platform_marks(&ctx.cfg, saves.iter().map(|s| s.snapshot.platform.as_str()));
            let too_new = too_new_ids(&ctx.cfg, &key, saves.iter().map(|s| &s.snapshot));
            Ok(OtherSaves { saves, platforms, too_new })
        })
    })
    .await
}

/// Make a version of another save line of the game the progress here.
#[tauri::command]
pub async fn take_save(key: String, line: String, id: String) -> CmdResult<Outcome> {
    blocking(move || with_free_game(&key, restoring_while_running(), |ctx, g| sync::take_from(ctx, g, &line, &id))).await
}
