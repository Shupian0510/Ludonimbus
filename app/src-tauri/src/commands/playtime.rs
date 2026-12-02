//! The game page's playtime panel: where a game's time comes from (each
//! platform's clock, Ludonimbus's own sessions, the devices) and the user's
//! corrections: a clock that isn't the game's left out, a title Ludonimbus
//! didn't match counted (`ludonimbus_core::playfix`).

use super::{blocking, CmdResult};
use ludonimbus_core::config::{self, PlaytimeLink};
use ludonimbus_core::{logger, playfix, playtime};

/// The panel's view of the game `key` is a version of.
fn detail(key: &str) -> anyhow::Result<playtime::Detail> {
    let cfg = config::load()?;
    let mut d = playtime::detail_of(&cfg, &playtime::Games::load(&cfg).versions(key));
    playfix::name_titles(&cfg, key, &mut d);
    Ok(d)
}

/// The changed log goes up in the background; the totals show again.
fn after(app: &tauri::AppHandle, key: &str) {
    use tauri::Emitter;
    let key = key.to_string();
    let app = app.clone();
    std::thread::spawn(move || {
        if let Ok(cfg) = config::load() {
            playtime::upload_quietly(&cfg, &key, |m| logger::log("sync", m));
        }
        let _ = app.emit("library-changed", ());
    });
}

#[tauri::command]
pub async fn playtime_detail(key: String) -> CmdResult<playtime::Detail> {
    blocking(move || detail(&key)).await
}

/// The platforms whose titles can be counted for the game here.
#[tauri::command]
pub async fn playtime_sources(key: String) -> CmdResult<Vec<playfix::LinkSource>> {
    blocking(move || Ok(playfix::sources(&config::load()?, &key))).await
}

/// The titles of `source` that could be counted for the game.
#[tauri::command]
pub async fn playtime_candidates(key: String, source: String) -> CmdResult<Vec<playfix::Candidate>> {
    blocking(move || playfix::candidates(&config::load()?, &key, &source)).await
}

/// Leave the clock `id` out of the game's time (`on`), or count it again.
#[tauri::command]
pub async fn playtime_exclude(app: tauri::AppHandle, key: String, id: String, on: bool) -> CmdResult<playtime::Detail> {
    blocking(move || {
        playfix::set_excluded(&key, &id, on)?;
        after(&app, &key);
        detail(&key)
    })
    .await
}

/// Count a title of a platform for the game (`on`), or stop.
#[tauri::command]
pub async fn playtime_link(app: tauri::AppHandle, key: String, source: String, title: String, on: bool) -> CmdResult<playtime::Detail> {
    blocking(move || {
        playfix::set_linked(&config::load()?, &key, &PlaytimeLink { source, title }, on)?;
        after(&app, &key);
        detail(&key)
    })
    .await
}
