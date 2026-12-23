//! Commands invoked by the web UI, one file per area of the app. All heavy
//! work runs on blocking threads ([`blocking`]); what reads or changes one
//! game goes through [`with_game`] or its stricter forms below.
//!
//! main.rs registers each command by its path here (`commands::saves::sync_game`).

use crate::{busy, watcher};
use anyhow::{anyhow, bail, Result};
use ludonimbus_core::config::GameEntry;
use ludonimbus_core::steamcloud;
use ludonimbus_core::sync::{self, Ctx};
use serde::Serialize;
use ts_rs::TS;

pub mod accounts;
pub mod bigscreen;
pub mod cloud;
pub mod collections;
pub mod emulators;
pub mod games;
pub mod lines;
pub mod overview;
pub mod playtime;
pub mod report;
pub mod saves;
pub mod screenshots;
pub mod settings;
pub mod sources;
pub mod steam;

// What the other modules of the app use from here.
pub(crate) use games::adopt_cloud_key;
pub(crate) use overview::{cloud_only_views, playtime_view, CloudOnlyView, PlaytimeView, Playtimes};
pub(crate) use steam::with_steam_closed;

pub(crate) type CmdResult<T> = std::result::Result<T, CmdError>;

/// What a command that failed sends the window: its words (every message it
/// is made of, the outer one first) and, for an error about Steam a window
/// acts on, its code ([`steamcloud::Code`]). A window decides by the code,
/// never by the words: they may name a game or a folder called like a code.
#[derive(Debug, Serialize, TS)]
#[ts(rename = "CommandError")]
pub(crate) struct CmdError {
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub code: Option<steamcloud::Code>,
}

impl From<anyhow::Error> for CmdError {
    fn from(e: anyhow::Error) -> Self {
        CmdError { code: steamcloud::Code::of(&e), message: format!("{e:#}") }
    }
}

impl From<String> for CmdError {
    fn from(message: String) -> Self {
        CmdError { message, code: None }
    }
}

impl From<&str> for CmdError {
    fn from(message: &str) -> Self {
        message.to_string().into()
    }
}

impl std::fmt::Display for CmdError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

pub(crate) async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> CmdResult<T> {
    Ok(tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())??)
}

fn with_game<T>(key: &str, f: impl FnOnce(&Ctx, &GameEntry) -> Result<T>) -> Result<T> {
    let ctx = Ctx::load()?;
    let game = ctx.game(key)?;
    f(&ctx, &game)
}

fn syncing() -> anyhow::Error {
    anyhow!(ludonimbus_core::tr!("正在同步，请稍候", "Syncing; please wait"))
}

/// [`with_game`] for what reads or changes a game's saves on this PC, or the
/// save line it follows: never while the game is played, through the launch
/// wrapper or started any other way (directly, by an emulator, by the Xbox
/// app: [`watcher::game_running`]), nor while this app syncs it already.
/// `running` says why when it is played.
fn with_free_game<T>(key: &str, running: String, f: impl FnOnce(&Ctx, &GameEntry) -> Result<T>) -> Result<T> {
    let ctx = Ctx::load()?;
    let game = ctx.game(key)?;
    let _busy = hold_free(&game, running)?;
    f(&ctx, &game)
}

/// The game isn't played now, nor synced by this app, and isn't until the
/// guard goes: what [`with_free_game`] makes sure of first, for a caller with
/// a context of its own.
fn hold_free(g: &GameEntry, running: String) -> Result<busy::Guard> {
    if watcher::runner_active(&g.key) {
        bail!(running);
    }
    let held = busy::begin(&g.key).ok_or_else(syncing)?;
    if watcher::game_running(g) {
        bail!(running);
    }
    Ok(held)
}

/// [`with_game`] for what changes a game's history in the cloud and nothing
/// on this PC (keep, name or delete a version, put one back from 「最近删除」):
/// one at a time with the syncs of the game, in this app and in any other
/// program ([`sync::lock_game`]). Asks to wait rather than waits.
fn with_free_line<T>(key: &str, f: impl FnOnce(&Ctx, &GameEntry) -> Result<T>) -> Result<T> {
    let _busy = busy::begin(key).ok_or_else(syncing)?;
    if sync::sync_running(key) {
        return Err(syncing());
    }
    let _lock = sync::lock_game(key, &sync::Gate::default())?;
    with_game(key, f)
}

fn restoring_while_running() -> String {
    ludonimbus_core::tr!("游戏正在运行，请先退出游戏再恢复存档", "The game is running. Quit it before restoring saves")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A window gets the code of an error about Steam next to its words,
    /// under a context too, and none for a game called like a code.
    #[test]
    fn a_failed_command_sends_its_code_apart() {
        let running = CmdError::from(anyhow!("STEAM_RUNNING"));
        assert_eq!(serde_json::to_value(&running).unwrap(), json!({ "message": "STEAM_RUNNING", "code": "STEAM_RUNNING" }));
        let inside = CmdError::from(anyhow!("STEAM_RUNNING: Steam needs to be closed").context("Not switched to sync"));
        assert_eq!(inside.code, Some(steamcloud::Code::SteamRunning));
        assert_eq!(inside.message, "Not switched to sync: STEAM_RUNNING: Steam needs to be closed");
        let named = CmdError::from(anyhow::Error::from(steamcloud::ChangedMeanwhile { game: "STEAM_RUNNING".into(), cloud_off: false }));
        assert_eq!(named.code, None);
        assert!(named.message.contains("STEAM_RUNNING"));
        assert!(serde_json::to_value(&named).unwrap().get("code").is_none(), "no code at all, not a null one");
        let words = CmdError::from("STEAM_RUNNING".to_string());
        assert_eq!(serde_json::to_value(&words).unwrap(), json!({ "message": "STEAM_RUNNING" }));
    }
}
