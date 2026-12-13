//! The library's collections (「收藏夹」): which show in the library and in
//! Steam, and what they are called ([`ludonimbus_core::collections`]). Which
//! games are in one is set with the library's other shelves
//! (`overview::set_shelf`).

use super::{blocking, CmdResult};
use anyhow::Result;
use ludonimbus_core::collections::{self, CollectionsView};
use ludonimbus_core::localapi::plugin;
use ludonimbus_core::sync::Ctx;
use ludonimbus_core::{config, decky, millennium, savelib, steam};
use serde::Serialize;
use tauri::AppHandle;
use ts_rs::TS;

/// Change something, then say how the collections are.
async fn changed(f: impl FnOnce(&Ctx) -> Result<()> + Send + 'static) -> CmdResult<CollectionsView> {
    blocking(move || {
        f(&Ctx::load()?)?;
        let cfg = config::load()?;
        Ok(collections::view(&cfg, &savelib::cached(&cfg)))
    })
    .await
}

/// Show the collection `id` (`library`, `favorite`, `col:<name>`) in Steam
/// or in the library, or not; what is left out stays as it is.
#[tauri::command]
pub async fn collection_show(id: String, steam: Option<bool>, library: Option<bool>) -> CmdResult<CollectionsView> {
    changed(move |ctx| collections::show(ctx, &id, steam, library)).await
}

#[tauri::command]
pub async fn collection_create(name: String) -> CmdResult<CollectionsView> {
    changed(move |ctx| collections::create(ctx, &name)).await
}

#[tauri::command]
pub async fn collection_rename(id: String, name: String) -> CmdResult<CollectionsView> {
    changed(move |ctx| collections::rename(ctx, &id, &name)).await
}

#[tauri::command]
pub async fn collection_delete(id: String) -> CmdResult<CollectionsView> {
    changed(move |ctx| collections::delete(ctx, &id)).await
}

/// The collections and the Steam here.
#[derive(Debug, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "CollectionsInSteam")]
pub struct InSteam {
    when: When,
    /// The plugin for the Steam here is the one in Decky, not Millennium's.
    decky: bool,
    /// The ones that are off and in Steam all the same, by name: games that
    /// aren't the library's are in them, so they stay.
    left: Vec<String>,
}

/// When a change to the collections gets into the Steam here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "CollectionsWhen")]
pub enum When {
    /// Within seconds: the Steam plugin runs.
    Ready,
    /// When Steam is opened.
    Closed,
    /// Once Steam was restarted: it runs without the plugin, or with the one
    /// from before this app's version.
    Restart,
    /// Once the plugin in Decky is updated.
    Update,
    /// Not at all: the Steam here has no plugin.
    NoPlugin,
}

fn in_steam(app: &AppHandle) -> Result<InSteam> {
    let cfg = config::load()?;
    // This build carries the one for Decky.
    let newer = crate::handheld::bundled_decky(app).map(|(_, v)| v);
    let decky = newer.is_some();
    let only = |when| Ok(InSteam { when, decky, left: Vec::new() });
    let Some(root) = steam::root(&cfg) else { return only(When::NoPlugin) };
    let account = steam::signed_in_account(Some(&root)).or_else(|| steam::default_account(&cfg, &root)).unwrap_or_default();
    let caps = plugin::connected_caps(&account);
    if caps.is_some_and(|c| c.collection_switches) {
        return Ok(InSteam { when: When::Ready, decky, left: plugin::left(&account) });
    }
    let m = millennium::status(&root, None);
    let in_millennium = matches!(m.millennium, millennium::Install::Installed) && m.plugin_installed && m.plugin_enabled;
    let in_decky = decky::homebrew().as_deref().and_then(decky::installed_in);
    if caps.is_none() && !in_millennium && in_decky.is_none() {
        return only(When::NoPlugin);
    }
    // Millennium's is replaced when the app starts, Decky's when the user says so.
    if in_decky.is_some_and(|v| newer.is_some_and(|new| !decky::up_to_date(&v, &new))) {
        return only(When::Update);
    }
    only(if steam::is_running() { When::Restart } else { When::Closed })
}

#[tauri::command]
pub async fn collections_in_steam(app: AppHandle) -> CmdResult<InSteam> {
    blocking(move || in_steam(&app)).await
}
