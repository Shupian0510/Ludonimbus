//! Handheld mode (docs/archive/plan-phase5.md §1–2).
//!
//! `ludonimbus-app --handheld` (what the Steam / Xbox app shortcut starts)
//! opens the controller screen full screen; `ludonimbus-app --prompt <file>`
//! shows one question of the launch wrapper full screen and exits. Both run
//! as their own process without tray, watcher or local API (the tray app,
//! when it runs, keeps doing that work), so Steam treats the window as the
//! running "game" and shows it.
//!
//! Opened without either while a controller interface is up (the Xbox full
//! screen experience, Steam Big Picture; see `handheld::handheld_view`),
//! the desktop app shows the handheld view full screen too, and closing it
//! hides the window instead of showing the desktop view.

use crate::commands::overview::{platform_marks, PlatformMark};
use crate::commands::{blocking, with_steam_closed, CmdResult};
use anyhow::anyhow;
use ludonimbus_core::config::{self, HandheldMode};
use ludonimbus_core::prompt::{self, Request};
use ludonimbus_core::savelib::{self, Newer};
use ludonimbus_core::service::{self, ServiceState};
use ludonimbus_core::sync::Ctx;
use ludonimbus_core::{decky, handheld, steam, steamart};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::OnceLock;
use tauri::{AppHandle, Emitter, Manager, Runtime, WebviewWindow};
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq)]
pub enum Mode {
    Desktop,
    Handheld,
    Prompt(PathBuf),
}

/// How this process was started.
pub fn mode() -> &'static Mode {
    static M: OnceLock<Mode> = OnceLock::new();
    M.get_or_init(|| {
        let args: Vec<String> = std::env::args().skip(1).collect();
        if let Some(i) = args.iter().position(|a| a == "--prompt") {
            if let Some(f) = args.get(i + 1) {
                return Mode::Prompt(PathBuf::from(f));
            }
        }
        if args.iter().any(|a| a == handheld::HANDHELD_ARG) {
            return Mode::Handheld;
        }
        Mode::Desktop
    })
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct LaunchInfo {
    /// "desktop", "handheld" or "prompt".
    #[ts(type = r#""desktop" | "handheld" | "prompt""#)]
    mode: &'static str,
    prompt: Option<Request>,
    /// How the platforms of the saves a question compares are shown (their
    /// programs' icons, when this device has them).
    platforms: BTreeMap<String, PlatformMark>,
    /// Linux: the AppImage that was opened installed itself just now and
    /// started this copy (core::selfinstall).
    installed: bool,
    /// The version it is now, when an update was installed in the app a
    /// moment ago ([`crate::updater::updated_from`]).
    updated: Option<String>,
}

impl LaunchInfo {
    fn view(mode: &'static str) -> Self {
        LaunchInfo {
            mode,
            prompt: None,
            platforms: BTreeMap::new(),
            installed: ludonimbus_core::selfinstall::just_installed(),
            updated: crate::updater::updated_from().map(|_| env!("CARGO_PKG_VERSION").to_string()),
        }
    }

    fn question(req: Request) -> Self {
        let platforms = match (&req.compare, config::load()) {
            (Some(c), Ok(cfg)) => {
                let sides = std::iter::once(&c.there).chain(c.here.as_ref());
                platform_marks(&cfg, sides.map(|s| s.platform.as_str()))
            }
            _ => BTreeMap::new(),
        };
        LaunchInfo { mode: "prompt", prompt: Some(req), platforms, installed: false, updated: None }
    }
}

/// The desktop app was opened while a controller interface is up: it starts
/// in the handheld view, full screen. Not when the system started it at
/// login: then it waits in the tray, and opening it later decides
/// ([`show_again`]).
pub fn starts_handheld() -> bool {
    static S: OnceLock<bool> = OnceLock::new();
    *S.get_or_init(|| *mode() == Mode::Desktop && !crate::autostart::at_login() && config::load().is_ok_and(|c| handheld::handheld_view(&c)))
}

/// The event that switches the desktop app's window to the handheld view.
pub const SHOW_HANDHELD: &str = "show-handheld";

/// Opened again (a second start, e.g. from the Xbox full screen
/// experience's library or Steam's Game Mode) while the desktop app runs:
/// the big screen when the setting says so or a controller interface is up
/// where the second start ran (its word, [`handheld::take_shell_hint`]:
/// this process's own environment is the tray's), else the window as it was.
pub fn show_again<R: Runtime>(app: &AppHandle<R>) {
    crate::show_main(app);
    let shell = if handheld::take_shell_hint() { handheld::Shell { steam_gamepad_ui: true, ..Default::default() } } else { handheld::Shell::detect() };
    if !config::load().is_ok_and(|c| handheld::view_for(&c, shell)) {
        return;
    }
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_fullscreen(true);
        let _ = w.emit(SHOW_HANDHELD, ());
    }
}

#[tauri::command]
pub async fn launch_mode() -> CmdResult<LaunchInfo> {
    blocking(|| {
        Ok(match mode() {
            Mode::Desktop if starts_handheld() => LaunchInfo::view("handheld"),
            Mode::Desktop => LaunchInfo::view("desktop"),
            Mode::Handheld => LaunchInfo::view("handheld"),
            Mode::Prompt(f) => LaunchInfo::question(prompt::read_request(f)?),
        })
    })
    .await
}

/// The wrapper's question is a window of its own on the desktop (centred,
/// not full screen) rather than full screen: its size then. What else to
/// know about two saves takes up to two lines each.
pub fn prompt_window() -> Option<tauri::LogicalSize<f64>> {
    let Mode::Prompt(f) = mode() else { return None };
    let asked = prompt::read_request(f).ok().filter(|r| r.dialog)?;
    let notes = asked.compare.map_or(0, |c| c.notes.len());
    Some(tauri::LogicalSize::new(940.0, 480.0 + 56.0 * notes as f64))
}

/// The question is on screen: the wrapper stops waiting to fall back to a
/// system dialog.
#[tauri::command]
pub async fn prompt_shown() -> CmdResult<()> {
    if let Mode::Prompt(f) = mode() {
        prompt::mark_shown(f).map_err(|e| format!("{e:#}"))?;
    }
    Ok(())
}

/// The wrapper's question was answered: tell it and close.
#[tauri::command]
pub async fn prompt_answer(app: AppHandle, choice: Option<String>) -> CmdResult<()> {
    if let Mode::Prompt(f) = mode() {
        prompt::write_answer(f, choice.as_deref()).map_err(|e| format!("{e:#}"))?;
    }
    app.exit(0);
    Ok(())
}

#[tauri::command]
pub async fn set_fullscreen(window: WebviewWindow, on: bool) -> CmdResult<()> {
    window.set_fullscreen(on).map_err(|e| e.to_string())
}

/// Zoom the handheld view to the screen (`handheld::view_zoom`), or back to
/// normal for the desktop view.
#[tauri::command]
pub async fn handheld_zoom(window: WebviewWindow, on: bool) -> CmdResult<()> {
    let zoom = match window.current_monitor() {
        Ok(Some(m)) if on => handheld::view_zoom(m.size().width, m.size().height, m.scale_factor()),
        _ => 1.0,
    };
    window.set_zoom(zoom).map_err(|e| e.to_string())
}

/// Close the handheld screen (its own process; the tray app keeps running).
/// In the desktop app it goes back to the desktop view, or, while a
/// controller interface is up (no tray, no desktop to go back to), hides
/// the window as closing it does.
#[tauri::command]
pub async fn quit_handheld(app: AppHandle, window: WebviewWindow) -> CmdResult<()> {
    if *mode() == Mode::Desktop {
        let _ = window.set_fullscreen(false);
        if handheld::controller_shell() {
            let _ = window.hide();
            crate::notify_window_visibility(&window, false);
        }
    } else {
        app.exit(0);
    }
    Ok(())
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct InSteam {
    account: String,
    appid: u32,
    /// It starts another file than this installed AppImage (an older
    /// download, see handheld::own_shortcut_stale): adding it again points
    /// it here.
    stale: bool,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct HandheldInfo {
    /// The handheld this is, by its firmware ("ROG Ally"…).
    device: Option<String>,
    /// Started from Steam's controller interface right now.
    steam_gamepad_ui: bool,
    mode: HandheldMode,
    /// The Steam shortcut to the handheld screen.
    in_steam: Option<InSteam>,
    /// The Xbox full screen experience is on right now.
    xbox_fse: bool,
    /// Linux: Decky Loader and Ludonimbus's Decky plugin, which the app
    /// carries (none in a build without it).
    decky: Option<DeckyInfo>,
    /// Linux: the background service (core::service).
    service: ServiceState,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DeckyInfo {
    /// Decky Loader is installed.
    loader: bool,
    /// The version of Ludonimbus's plugin in Decky, if it is there.
    installed: Option<String>,
    /// The version of the plugin this app carries.
    bundled: String,
    /// The plugin in Decky is that version or a later one, nothing to
    /// install (see decky::up_to_date).
    current: bool,
    /// A terminal can be opened to install it (see decky::terminal).
    terminal: bool,
    /// Ludonimbus puts the plugin into Decky itself, no terminal or
    /// password (DroidDeck, see decky::direct).
    direct: bool,
    /// Decky Loader runs and answers: it installs the plugin itself, no
    /// terminal or password (see core::deckyapi).
    api: bool,
    /// Running in DroidDeck: Decky Loader comes from its More › Decky, and
    /// a saved ZIP goes to Android's Download for its From ZIP.
    droiddeck: bool,
}

/// The Decky plugin in the app's resources, and its version (Linux builds;
/// compile checks carry an empty stand-in).
pub(crate) fn bundled_decky<R: Runtime>(app: &AppHandle<R>) -> Option<(PathBuf, String)> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let zip = app.path().resource_dir().ok()?.join(decky::RESOURCE);
    let version = decky::zip_version(&zip)?;
    Some((zip, version))
}

#[tauri::command]
pub async fn handheld_info(app: AppHandle) -> CmdResult<HandheldInfo> {
    blocking(move || {
        let cfg = config::load()?;
        let me = ludonimbus_core::paths::self_command().ok().map(|(exe, _)| exe);
        let in_steam = steam::root(&cfg).and_then(|root| {
            steam::accounts(&root).into_iter().find_map(|a| {
                handheld::steam_shortcut(&root, &a.id).map(|s| InSteam {
                    account: a.id.clone(),
                    appid: s.appid,
                    stale: me.as_deref().is_some_and(|exe| handheld::own_shortcut_stale(&s.exe, exe)),
                })
            })
        });
        Ok(HandheldInfo {
            device: handheld::device(),
            steam_gamepad_ui: handheld::steam_gamepad_ui(),
            mode: cfg.handheld,
            in_steam,
            xbox_fse: handheld::xbox_fse(),
            decky: bundled_decky(&app).map(|(_, bundled)| {
                let hb = decky::homebrew();
                let installed = hb.as_deref().and_then(decky::installed_in);
                DeckyInfo {
                    loader: hb.as_deref().is_some_and(decky::loader_in),
                    current: installed.as_deref().is_some_and(|v| decky::up_to_date(v, &bundled)),
                    installed,
                    bundled,
                    terminal: decky::terminal().is_some(),
                    direct: hb.as_deref().is_some_and(decky::direct),
                    api: ludonimbus_core::deckyapi::available(),
                    droiddeck: handheld::droiddeck(),
                }
            }),
            service: service::state(),
        })
    })
    .await
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DeckyInstalled {
    /// How it went in: "direct" (DroidDeck: straight into its Decky),
    /// "loader" (Decky Loader installed it: done), "terminal" (a terminal
    /// opened, where the user goes on).
    #[ts(type = r#""direct" | "loader" | "terminal""#)]
    how: &'static str,
    /// The background service was set up just now, and whether it keeps
    /// running after logging out (see service::install).
    lingering: Option<bool>,
}

/// Install Ludonimbus's Decky plugin. In DroidDeck it goes straight into
/// its Decky (decky::direct; no systemd there for the service). Elsewhere
/// the background service goes on first where it isn't set up (the plugin
/// talks to it in Game Mode), then Decky Loader installs it itself when it
/// runs (core::deckyapi: no terminal or password), and else a terminal does
/// it, with Decky Loader first if missing, where the user types their
/// password.
#[tauri::command]
pub async fn decky_install(app: AppHandle) -> CmdResult<DeckyInstalled> {
    blocking(move || {
        let (zip, version) = bundled_decky(&app).ok_or_else(|| anyhow!("this build carries no Decky plugin"))?;
        if let Some(hb) = decky::homebrew().filter(|hb| decky::direct(hb)) {
            decky::install_direct(&zip, &hb)?;
            return Ok(DeckyInstalled { how: "direct", lingering: None });
        }
        let s = service::state();
        let lingering = if s.systemd && !s.installed { Some(service::install()?) } else { None };
        if let Some(hb) = decky::homebrew().filter(|_| ludonimbus_core::deckyapi::available()) {
            match ludonimbus_core::deckyapi::install(&zip, decky::PLUGIN_NAME, &version, &hb) {
                Ok(()) => {
                    // Decky's frontend in Steam missed the plugin loading (see core::deckyapi).
                    if steam::is_running() {
                        ludonimbus_core::deckyapi::reload_in_steam(decky::PLUGIN_NAME);
                    }
                    return Ok(DeckyInstalled { how: "loader", lingering });
                }
                Err(e) if decky::terminal().is_some() => {
                    ludonimbus_core::logger::log("decky", format!("Decky Loader didn't install the plugin, a terminal does: {e:#}"))
                }
                Err(e) => return Err(e),
            }
        }
        let loader = decky::homebrew().as_deref().is_some_and(decky::loader_in);
        decky::install(&zip, loader)?;
        Ok(DeckyInstalled { how: "terminal", lingering })
    })
    .await
}

/// Copy the Decky plugin's ZIP file to Downloads (DroidDeck: Android's);
/// where it went.
#[tauri::command]
pub async fn decky_save_zip(app: AppHandle) -> CmdResult<String> {
    blocking(move || {
        let (zip, _) = bundled_decky(&app).ok_or_else(|| anyhow!("this build carries no Decky plugin"))?;
        Ok(decky::save_zip(&zip)?.to_string_lossy().into_owned())
    })
    .await
}

/// Set up and start the background service; whether it keeps running after
/// logging out (see service::install).
#[tauri::command]
pub async fn service_install() -> CmdResult<bool> {
    blocking(service::install).await
}

#[tauri::command]
pub async fn set_handheld_mode(mode: HandheldMode) -> CmdResult<()> {
    blocking(move || {
        config::update(|c| {
            c.handheld = mode;
            Ok(())
        })
    })
    .await
}

/// Ludonimbus's own Steam images in the app's resources (`steam-art/`).
fn own_art_dir<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    app.path().resource_dir().ok().map(|d| d.join("steam-art")).filter(|d| d.is_dir())
}

/// At start: Ludonimbus's shortcut added by an older version gets its
/// images (the icon only while Steam is closed, as it is in `shortcuts.vdf`).
pub fn own_art_at_start<R: Runtime>(app: &AppHandle<R>) {
    let Some(dir) = own_art_dir(app) else { return };
    std::thread::spawn(move || {
        let Ok(cfg) = config::load() else { return };
        let Some(root) = steam::root(&cfg) else { return };
        let closed = !steam::is_running();
        for a in steam::accounts(&root) {
            let Some(s) = handheld::steam_shortcut(&root, &a.id) else { continue };
            if steamart::own_art_missing(&root, &a.id, s.appid) {
                match steamart::own_shortcut_art(&root, &a.id, s.appid, &dir, closed) {
                    Ok(()) => ludonimbus_core::logger::log("app", format!("Steam account {}: Ludonimbus's shortcut got its images", a.id)),
                    Err(e) => ludonimbus_core::logger::log("app", format!("Steam account {}: Ludonimbus's images were not written: {e:#}", a.id)),
                }
            }
        }
    });
}

/// Put Ludonimbus's handheld screen in the Steam library, with its images.
#[tauri::command]
pub async fn steam_add_ludonimbus(app: AppHandle, account: String, close_steam: bool) -> CmdResult<u32> {
    let art = own_art_dir(&app);
    blocking(move || {
        // The AppImage file or `flatpak run`, not the program's temporary place.
        let (app, args) = ludonimbus_core::paths::self_command()?;
        // Steam runs and has no shortcut to Ludonimbus yet: the Steam plugin
        // adds it, Steam stays open (Game Mode).
        let cfg = config::load()?;
        if let Some(root) = steam::root(&cfg).filter(|r| steam::can_add_live(&account) && handheld::steam_shortcut(r, &account).is_none()) {
            let sc = handheld::own_shortcut(&app, &args);
            let appid = steam::add_shortcut_live(&root, &account, &sc)?;
            if let Some(dir) = &art {
                if let Err(e) = steamart::own_shortcut_art_live(&root, &account, appid, dir) {
                    ludonimbus_core::logger::log("app", format!("Ludonimbus's Steam images were not written: {e:#}"));
                }
            }
            return Ok(appid);
        }
        with_steam_closed(close_steam, || {
            let cfg = config::load()?;
            let root = steam::root(&cfg).ok_or_else(|| anyhow!(ludonimbus_core::tr!("没有找到 Steam", "Steam not found")))?;
            let appid = handheld::add_to_steam(&root, &account, &app, &args)?;
            // Its images, while Steam is closed; without them the shortcut still works.
            if let Some(dir) = &art {
                if let Err(e) = steamart::own_shortcut_art(&root, &account, appid, dir, true) {
                    ludonimbus_core::logger::log("app", format!("Ludonimbus's Steam images were not written: {e:#}"));
                }
            }
            Ok(appid)
        })
    })
    .await
}

/// Another version of this game with newer saves (see `savelib::newer_version`).
#[tauri::command]
pub async fn newer_version(key: String) -> CmdResult<Option<Newer>> {
    blocking(move || {
        let ctx = Ctx::load()?;
        let g = ctx.game(&key)?;
        savelib::newer_version(&ctx, &g)
    })
    .await
}

#[tauri::command]
pub async fn dismiss_newer(key: String, id: String) -> CmdResult<()> {
    blocking(move || savelib::dismiss_newer(&key, &id)).await
}
