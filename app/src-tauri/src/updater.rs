//! In-app updates via the Tauri updater plugin.
//!
//! Releases on GitHub carry a signed installer plus `latest.json`; the app
//! checks `releases/latest/download/latest.json`, verifies the signature with
//! the public key in `tauri.conf.json`, runs the installer and restarts.
//!
//! Linux: the updater replaces the installed AppImage. In DroidDeck, which
//! keeps it unpacked, `core::droiddeck` puts the new one in. The Flatpak
//! can't do either ([`by_hand`]).
//!
//! The version that is replaced is noted ([`updated_from`]): the new one
//! opens its window, says it was updated, and takes the Decky plugin along
//! (`app/src/components/updates.ts`).

use crate::watcher;
use ludonimbus_core::{config, droiddeck, logger, paths, selfinstall};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::OnceLock;
use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::{Updater, UpdaterExt};
use ts_rs::TS;

/// This system's entry in `latest.json`, where it isn't the one the updater
/// looks for by itself: ARM Linux has had its own since 1.2.0. Under the
/// updater's, 1.1.1 and older are told to update by hand: in DroidDeck they
/// can't do it themselves (`scripts/updater-linux.mjs` writes both).
fn entry(os: &str, arch: &str) -> Option<&'static str> {
    (os == "linux" && arch == "aarch64").then_some("linux-aarch64-v2")
}

fn updater(app: &AppHandle) -> Result<Updater, String> {
    let builder = app.updater_builder();
    match entry(std::env::consts::OS, std::env::consts::ARCH) {
        Some(entry) => builder.target(entry),
        None => builder,
    }
    .build()
    .map_err(|e| e.to_string())
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    current: String,
    available: bool,
    version: Option<String>,
    notes: Option<String>,
    date: Option<String>,
    /// This copy can't install it: why, and what to do instead.
    by_hand: Option<String>,
}

#[derive(Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "UpdateProgress")]
pub(crate) struct Progress {
    downloaded: u64,
    total: Option<u64>,
}

/// Why an update can't be put in from here, and what to do instead.
fn by_hand() -> Option<String> {
    if paths::in_flatpak() {
        // A Flatpak can't replace itself: a newer one is installed over it.
        return Some(ludonimbus_core::tr!(
            "Flatpak 版不能在应用里更新：下载新的 Ludonimbus.flatpak，用 flatpak install 覆盖安装",
            "The Flatpak can't update itself: download the new Ludonimbus.flatpak and install it over this one with flatpak install"
        ));
    }
    // An AppImage opened as a file there is replaced like anywhere else.
    if ludonimbus_core::handheld::droiddeck() && droiddeck::home().is_none() && std::env::var_os("APPIMAGE").is_none() {
        return Some(ludonimbus_core::tr!(
            "这里不能在应用里更新：在 DroidDeck 里重新导入新的 AppImage",
            "It can't be updated from here: import the new AppImage in DroidDeck again"
        ));
    }
    None
}

/// Where the version that is being replaced is noted.
fn note() -> PathBuf {
    paths::data_dir().join("updating")
}

/// The version this one was installed over in the app a moment ago; only for
/// the first start after that.
pub fn updated_from() -> Option<String> {
    static FROM: OnceLock<Option<String>> = OnceLock::new();
    FROM.get_or_init(|| {
        let from = std::fs::read_to_string(note()).ok()?.trim().to_string();
        let _ = std::fs::remove_file(note());
        // The update may have failed after the note was written.
        selfinstall::newer(env!("CARGO_PKG_VERSION"), &from).then_some(from)
    })
    .clone()
}

/// DroidDeck: the new version is in place in this folder, and this process
/// goes on as it instead of ending.
static GO_ON: OnceLock<PathBuf> = OnceLock::new();

/// The app is about to end (`RunEvent::Exit`): after an update in DroidDeck
/// it doesn't.
pub fn go_on(app: &AppHandle) {
    if let Some(home) = GO_ON.get() {
        // Lets go of what a second start would hand over to (single instance).
        app.cleanup_before_exit();
        logger::log("updater", format!("couldn't start again: {:#}", droiddeck::start_over(home)));
    }
}

#[tauri::command]
pub async fn check_update(app: AppHandle) -> Result<UpdateInfo, String> {
    let current = app.package_info().version.to_string();
    match updater(&app)?.check().await {
        Ok(Some(u)) => Ok(UpdateInfo {
            current,
            available: true,
            version: Some(u.version.clone()),
            notes: u.body.clone(),
            date: u.date.map(|d| d.to_string()),
            by_hand: by_hand(),
        }),
        Ok(None) => Ok(UpdateInfo { current, available: false, version: None, notes: None, date: None, by_hand: None }),
        Err(e) => {
            logger::log("updater", format!("check failed: {e}"));
            Err(ludonimbus_core::tr!("检查更新失败：{e}", "Couldn't check for updates: {e}"))
        }
    }
}

#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<(), String> {
    if let Some(why) = by_hand() {
        return Err(why);
    }
    // The installer replaces ludonimbus-run.exe, which is in use while a game
    // launched from Steam is running.
    if let Ok(cfg) = config::load() {
        if let Some(g) = cfg.games.iter().find(|g| watcher::runner_active(&g.key)) {
            return Err(ludonimbus_core::tr!("「{}」正在运行，请退出游戏后再更新", "\"{}\" is running. Quit the game before updating", g.name));
        }
    }
    let update = updater(&app)?
        .check()
        .await
        .map_err(|e| ludonimbus_core::tr!("检查更新失败：{e}", "Couldn't check for updates: {e}"))?
        .ok_or_else(|| ludonimbus_core::tr!("已经是最新版本", "Already up to date"))?;
    logger::log("updater", format!("installing {}", update.version));
    let failed = |e: String| {
        logger::log("updater", format!("install failed: {e}"));
        let _ = std::fs::remove_file(note());
        ludonimbus_core::tr!("更新失败：{e}", "Update failed: {e}")
    };
    let mut downloaded: u64 = 0;
    let app2 = app.clone();
    // Its signature is checked here.
    let image = update
        .download(
            |chunk, total| {
                downloaded += chunk as u64;
                let _ = app2.emit("update-progress", Progress { downloaded, total });
            },
            || logger::log("updater", "download finished"),
        )
        .await
        .map_err(|e| failed(e.to_string()))?;
    let _ = std::fs::write(note(), &update.current_version);
    // DroidDeck: no AppImage file to replace, it keeps it unpacked.
    if let Some(home) = droiddeck::home() {
        let (version, asset) = (update.version.clone(), update.download_url.path_segments().and_then(|mut s| s.next_back()).unwrap_or_default().to_string());
        let put_in = move || {
            droiddeck::replace(&home, &image)?;
            droiddeck::note_release(&home, &version, &asset);
            anyhow::Ok(home)
        };
        let home = tauri::async_runtime::spawn_blocking(put_in).await.map_err(|e| failed(e.to_string()))?.map_err(|e| failed(format!("{e:#}")))?;
        logger::log("updater", "put in the place of the old one in DroidDeck: going on as that one");
        let _ = GO_ON.set(home);
        app.exit(0);
        return Ok(());
    }
    update.install(image).map_err(|e| failed(e.to_string()))?;
    // Linux: the background service runs the AppImage that was just replaced.
    if cfg!(target_os = "linux") {
        ludonimbus_core::service::restart_after_update();
    }
    // On Windows the installer takes over and exits the app; elsewhere restart.
    app.restart();
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tauri_plugin_updater::RemoteRelease;

    #[test]
    fn older_versions_on_arm_are_told_to_update_by_hand() {
        assert_eq!((entry("linux", "x86_64"), entry("windows", "x86_64")), (None, None));
        let arm = entry("linux", "aarch64").unwrap();
        // What a release writes.
        let script = include_str!("../../../scripts/updater-linux.mjs");
        let quoted = |after: &str| script.split(after).nth(1).unwrap().split('"').next().unwrap();
        assert_eq!(quoted("aarch64: \""), arm);
        let by_hand = quoted("BY_HAND = \"");
        // Every version reads all of the list: an address it can't read would
        // end in-app updates everywhere.
        let list: RemoteRelease = serde_json::from_value(json!({
            "version": "1.2.0",
            "platforms": {
                "linux-aarch64": { "signature": "", "url": by_hand },
                (arm): { "signature": "s", "url": "https://example.com/new.AppImage" },
            },
        }))
        .unwrap();
        assert_eq!(list.download_url(arm).unwrap().as_str(), "https://example.com/new.AppImage");
        // Not downloaded from, and shown as it is written.
        let shown = list.download_url("linux-aarch64").unwrap();
        assert_eq!((shown.scheme(), shown.as_str()), ("please-update-by-hand", by_hand));
    }
}
