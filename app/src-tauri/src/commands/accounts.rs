//! Settings → Accounts: the game platforms Ludonimbus signs in to for play
//! time and achievements: the Xbox network ([`xboxlive`]: a device code the
//! user enters on Microsoft's page, then the account's titles, play time and
//! achievements) and Epic Games ([`epicaccount`]: Epic's own login page in a
//! private window, then the account's play time).

use super::{blocking, CmdResult};
use ludonimbus_core::achievements as ach;
use ludonimbus_core::{config, epicaccount, logger, xboxlive};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use ts_rs::TS;

/// The Xbox account as Settings shows it.
#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct XboxStatus {
    /// This build can sign in (it was built with a Microsoft app).
    available: bool,
    account: Option<xboxlive::Account>,
    /// When the titles were read last.
    fetched_at: Option<chrono::DateTime<chrono::Utc>>,
    /// Games the account played.
    titles: usize,
    /// Of those, the ones in the library (Xbox app versions).
    in_library: usize,
}

fn status() -> XboxStatus {
    let c = xboxlive::cache();
    let in_library = config::load().map(|cfg| cfg.games.iter().filter(|g| xboxlive::title_of(&c, g).is_some()).count()).unwrap_or(0);
    XboxStatus { available: xboxlive::client_id().is_some(), account: xboxlive::account(), fetched_at: c.fetched_at, titles: c.titles.len(), in_library }
}

#[tauri::command]
pub async fn xbox_status() -> CmdResult<XboxStatus> {
    blocking(|| Ok(status())).await
}

/// The sign-in under way, and the switch that stops waiting for it.
static PENDING: Mutex<Option<xboxlive::DeviceCode>> = Mutex::new(None);
static CANCEL: AtomicBool = AtomicBool::new(false);

/// Start signing in: the code to enter on Microsoft's page.
#[tauri::command]
pub async fn xbox_sign_in_start() -> CmdResult<xboxlive::DeviceCode> {
    blocking(|| {
        let code = xboxlive::start_sign_in()?;
        *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = Some(code.clone());
        CANCEL.store(false, Ordering::SeqCst);
        Ok(code)
    })
    .await
}

/// Wait until the user signed in on Microsoft's page, then read the
/// account's games and link the achievements of the ones in the library.
#[tauri::command]
pub async fn xbox_sign_in_wait(app: tauri::AppHandle) -> CmdResult<XboxStatus> {
    blocking(move || {
        let code = PENDING.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or_else(|| anyhow::anyhow!("no sign-in under way"))?;
        let result = xboxlive::wait_sign_in(&code, &CANCEL);
        *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = None;
        result?;
        after_refresh(xboxlive::refresh(), &app);
        Ok(status())
    })
    .await
}

#[tauri::command]
pub async fn xbox_sign_in_cancel() -> CmdResult<()> {
    CANCEL.store(true, Ordering::SeqCst);
    Ok(())
}

#[tauri::command]
pub async fn xbox_sign_out() -> CmdResult<XboxStatus> {
    blocking(|| {
        xboxlive::sign_out()?;
        Ok(status())
    })
    .await
}

/// Read the account's games and play time again now.
#[tauri::command]
pub async fn xbox_refresh(app: tauri::AppHandle) -> CmdResult<XboxStatus> {
    blocking(move || {
        let r = xboxlive::refresh();
        let failed = r.as_ref().err().map(|e| format!("{e:#}"));
        after_refresh(r, &app);
        if let Some(e) = failed {
            anyhow::bail!(e);
        }
        Ok(status())
    })
    .await
}

/// After the titles were read: the library's Xbox app games the account
/// played get their achievements linked, and their play time is read in.
pub fn after_refresh(r: anyhow::Result<xboxlive::Cache>, app: &tauri::AppHandle) {
    match r {
        Ok(_) => {
            if let Ok(cfg) = config::load() {
                for key in ach::link_obvious(&cfg) {
                    logger::log("xbox", format!("{key}: achievements linked"));
                }
            }
            read_play_time(app);
        }
        Err(e) => logger::log("xbox", format!("reading the Xbox account failed: {e:#}")),
    }
}

/// What the platforms counted (Xbox, Epic, Steam, the emulators) read into
/// the games' play time now, not only when the app starts: a sign-in or a
/// refresh shows its time at once. The library is read again after it.
pub fn read_play_time(app: &tauri::AppHandle) {
    use tauri::Emitter;
    if let Ok(cfg) = config::load() {
        ludonimbus_core::playtime::refresh_all(&cfg, |m| logger::log("app", m));
    }
    let _ = app.emit("library-changed", ());
}

// ---------------------------------------------------------------- Epic Games

/// The Epic account as Settings shows it.
#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct EpicStatus {
    account: Option<epicaccount::Account>,
    /// When the play time was read last.
    fetched_at: Option<chrono::DateTime<chrono::Utc>>,
    /// Games Epic counted play time for.
    games: usize,
    /// Of the library's games the Epic Games Launcher installed, the ones
    /// with Epic's play time.
    in_library: usize,
}

fn epic_status_now() -> EpicStatus {
    let c = epicaccount::cache();
    let in_library = if c.account.is_some() {
        let installed = ludonimbus_core::discover::epic_installed();
        config::load()
            .map(|cfg| cfg.games.iter().filter(|g| epicaccount::app_name_in(g, &installed).is_some_and(|a| c.playtime.contains_key(&a))).count())
            .unwrap_or(0)
    } else {
        0
    };
    EpicStatus { account: c.account, fetched_at: c.fetched_at, games: c.playtime.len(), in_library }
}

#[tauri::command]
pub async fn epic_status() -> CmdResult<EpicStatus> {
    blocking(|| Ok(epic_status_now())).await
}

static EPIC_CANCEL: AtomicBool = AtomicBool::new(false);

/// Sign in on Epic's own page in a private window (`epic_login`), keep the
/// sign-in and read the play time once.
#[tauri::command]
pub async fn epic_sign_in(app: tauri::AppHandle) -> CmdResult<EpicStatus> {
    EPIC_CANCEL.store(false, Ordering::SeqCst);
    let code = crate::epic_login::sign_in(&app, &EPIC_CANCEL).await.map_err(|e| format!("{e:#}"))?;
    blocking(move || {
        epicaccount::sign_in_with_code(&code)?;
        match epicaccount::refresh() {
            Ok(_) => read_play_time(&app),
            Err(e) => logger::log("epic", format!("reading the play time failed: {e:#}")),
        }
        Ok(epic_status_now())
    })
    .await
}

#[tauri::command]
pub async fn epic_sign_in_cancel() -> CmdResult<()> {
    EPIC_CANCEL.store(true, Ordering::SeqCst);
    Ok(())
}

#[tauri::command]
pub async fn epic_sign_out() -> CmdResult<EpicStatus> {
    blocking(|| {
        epicaccount::sign_out()?;
        Ok(epic_status_now())
    })
    .await
}

/// Read the account's play time again now.
#[tauri::command]
pub async fn epic_refresh(app: tauri::AppHandle) -> CmdResult<EpicStatus> {
    blocking(move || {
        epicaccount::refresh()?;
        read_play_time(&app);
        Ok(epic_status_now())
    })
    .await
}
