#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod achievements;
mod agent;
mod art;
mod autoart;
mod autostart;
mod baidu_login;
#[cfg(test)]
mod bindings;
mod busy;
mod commands;
mod epic_login;
mod gamebackup;
mod handheld;
mod library;
mod notify;
mod nx;
mod pads;
mod quark_login;
mod savelibrary;
mod sign_in_window;
mod steam_plugin;
mod updater;
mod watcher;

use ludonimbus_core::{config, tr};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, RunEvent, Runtime, WindowEvent};

fn tray_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let open = MenuItem::with_id(app, "open", tr!("打开 Ludonimbus", "Open Ludonimbus"), true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", tr!("退出", "Quit"), true, None::<&str>)?;
    Menu::with_items(app, &[&open, &quit])
}

/// Rebuild the tray menu in the current language (after it changes in Settings).
pub fn relabel_tray<R: Runtime>(app: &AppHandle<R>) {
    if let (Some(tray), Ok(menu)) = (app.tray_by_id("main"), tray_menu(app)) {
        let _ = tray.set_menu(Some(menu));
    }
}

/// Notify the main webview when visibility changes so it pauses polling,
/// refreshes, and animations while hidden in the tray.
pub fn notify_window_visibility<R: Runtime>(w: &tauri::WebviewWindow<R>, visible: bool) {
    let _ = w.emit("window-visibility", visible);
}

#[tauri::command]
fn window_visible(window: tauri::WebviewWindow) -> bool {
    window.is_visible().unwrap_or(true) && !window.is_minimized().unwrap_or(false)
}

pub fn show_main<R: Runtime>(app: &AppHandle<R>) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        notify_window_visibility(&w, true);
    }
}

/// No tray icon could be made (the Flatpak without a StatusNotifier host,
/// a desktop without one): closing the window quits, or nothing would.
static NO_TRAY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Linux: the background service an AppImage set up follows this
/// AppImage; Ludonimbus's own Steam shortcut, made inside an
/// AppImage by an older build, points into its temporary mount:
/// put it right while Steam is closed.
fn follow_this_appimage() {
    let log = |m: String| ludonimbus_core::logger::log("app", m);
    // Just installed by the AppImage that was opened: the
    // background service, which syncs in Game Mode, goes on.
    let s = ludonimbus_core::service::state();
    if ludonimbus_core::selfinstall::just_installed() && s.systemd && !s.installed {
        match ludonimbus_core::service::install() {
            Ok(lingering) => log(format!("the background service is on (keeps running after logging out: {lingering})")),
            Err(e) => log(format!("could not set up the background service: {e:#}")),
        }
    }
    match ludonimbus_core::service::follow_appimage() {
        Ok(true) => log("the background service runs this AppImage now".into()),
        // A newer AppImage in the same place: the service runs the old one on.
        // On its own thread, as it waits for the service's syncs.
        Ok(false) => {
            std::thread::spawn(ludonimbus_core::takeover::renew_service);
        }
        Err(e) => log(format!("could not point the background service at this AppImage: {e:#}")),
    }
    let Ok(cfg) = config::load() else { return };
    if ludonimbus_core::steam::is_running() {
        return;
    }
    let Some(root) = ludonimbus_core::steam::root(&cfg) else { return };
    for a in ludonimbus_core::steam::accounts(&root) {
        match ludonimbus_core::handheld::fix_own_shortcut(&root, &a.id) {
            Ok(true) => log(format!("Steam account {}: Ludonimbus's shortcut points at the AppImage again", a.id)),
            Ok(false) => {}
            Err(e) => log(format!("could not put Ludonimbus's Steam shortcut right: {e:#}")),
        }
    }
}

/// The icon of an installed AppImage's entry in the application menu.
#[cfg(target_os = "linux")]
const MENU_ICON: &[u8] = include_bytes!("../icons/128x128@2x.png");

fn main() {
    // `--agent`: the background service instead of the window, what the
    // user service of an AppImage on its own runs (core::service).
    if std::env::args().skip(1).any(|a| a == ludonimbus_core::service::AGENT_ARG) {
        ludonimbus_core::paths::use_host_folders();
        ludonimbus_core::headless::run(false, ludonimbus_core::headless::parent_arg(std::env::args().skip(1)));
        return;
    }
    // Linux: `--install` installs this AppImage without opening a window: the
    // Decky plugin runs it on the one it downloaded, in Game Mode, and shows
    // the last line when it fails (core::selfinstall).
    #[cfg(target_os = "linux")]
    if std::env::args().skip(1).any(|a| a == ludonimbus_core::selfinstall::INSTALL_ARG) {
        let args: Vec<String> = std::env::args().skip(1).collect();
        std::process::exit(ludonimbus_core::selfinstall::install_without_window(MENU_ICON, &args).unwrap_or_else(|e| {
            eprintln!("{e:#}");
            1
        }));
    }
    // Linux: `--uninstall` (from a terminal) removes Ludonimbus from this
    // device; settings and sync records stay (core::selfinstall).
    #[cfg(target_os = "linux")]
    if std::env::args().skip(1).any(|a| a == ludonimbus_core::selfinstall::UNINSTALL_ARG) {
        match autostart::remove() {
            Ok(true) => println!("{}", tr!("已关闭开机启动", "Removed starting with the computer")),
            Ok(false) => {}
            Err(e) => println!("! {e:#}"),
        }
        for line in ludonimbus_core::selfinstall::uninstall() {
            println!("{line}");
        }
        return;
    }
    // Linux: an AppImage opened from anywhere installs itself into the home
    // folder and starts from there, or starts the installed copy when that
    // one is as new (core::selfinstall). Not for the launch wrapper's
    // questions, which it starts from the installed copy already.
    #[cfg(target_os = "linux")]
    if !matches!(handheld::mode(), handheld::Mode::Prompt(_)) {
        if let ludonimbus_core::selfinstall::Outcome::Start { path, fresh } = ludonimbus_core::selfinstall::at_start(MENU_ICON) {
            let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
            if ludonimbus_core::selfinstall::start_instead(&path, &args, fresh) {
                return;
            }
        }
    }
    // DroidDeck's x86 runtime can lack the OpenGL ES library that WebKit
    // loads for accelerated compositing. Set the fallback before GTK starts.
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    if std::env::var_os("FEX_APP_CONFIG_LOCATION").is_some_and(|path| std::path::Path::new(&path).ends_with("droiddeck-fex/config")) {
        for name in ["WEBKIT_DISABLE_DMABUF_RENDERER", "WEBKIT_DISABLE_COMPOSITING_MODE"] {
            if std::env::var_os(name).is_none() {
                std::env::set_var(name, "1");
            }
        }
    }

    // Inside the Flatpak: the user's folders, where the launch wrapper and
    // the Decky plugin find Ludonimbus's data (core::paths).
    ludonimbus_core::paths::use_host_folders();
    let desktop = *handheld::mode() == handheld::Mode::Desktop;
    // A start while Ludonimbus already runs hands over only its arguments:
    // the controller interface it sees goes to the running one this way.
    if desktop {
        ludonimbus_core::handheld::note_shell_hint();
    }
    // Linux: the older copy in the tray, which would take this start over.
    #[cfg(target_os = "linux")]
    if desktop {
        ludonimbus_core::takeover::replace_running();
    }
    let mut builder = tauri::Builder::default();
    // The handheld screen and the wrapper's questions run as their own
    // process next to the tray app (see handheld.rs).
    if desktop {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            // A start at login while it already runs leaves the window as it is.
            if !args.iter().any(|a| a == autostart::ARG) {
                handheld::show_again(app);
            }
        }));
    }
    builder
        .plugin(tauri_plugin_updater::Builder::new().build())
        .register_asynchronous_uri_scheme_protocol("ludoart", art::handle)
        .setup(move |app| {
            // Reading the configuration applies the interface language.
            let _ = config::load();
            // Linux: the wrapper Steam's launch options point at lives outside
            // the AppImage, with Ludusavi beside it. The big screen's own start
            // too: where Ludonimbus is only opened from Steam (DroidDeck, which
            // has no background service) nothing else puts them in place or
            // renews them after an update.
            #[cfg(unix)]
            if !matches!(handheld::mode(), handheld::Mode::Prompt(_)) {
                if let Err(e) = ludonimbus_core::paths::install_runner() {
                    ludonimbus_core::logger::log("app", format!("could not install the launch wrapper: {e}"));
                }
            }
            if !desktop {
                if let Some(w) = app.get_webview_window("main") {
                    if handheld::prompt_dialog() {
                        // A question on the desktop: a window of its own, centred and in front.
                        let _ = w.set_min_size(None::<tauri::Size>);
                        let _ = w.set_size(tauri::LogicalSize::new(940.0, 480.0));
                        let _ = w.center();
                        let _ = w.set_always_on_top(true);
                    } else {
                        let _ = w.set_fullscreen(true);
                    }
                    // The window starts hidden (tauri.conf.json): shown once it is set up.
                    let _ = w.show();
                    let _ = w.set_focus();
                }
                // Opened from Steam: its shortcut's images, shown once Steam starts again.
                if *handheld::mode() == handheld::Mode::Handheld {
                    handheld::own_art_at_start(app.handle());
                }
                return Ok(());
            }
            // Opened from the Xbox full screen experience or Steam Big
            // Picture: the handheld view, full screen (handheld.rs).
            if handheld::starts_handheld() {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.set_fullscreen(true);
                    let _ = w.set_focus();
                }
            }
            if let Err(e) = ludonimbus_core::cloud::move_secrets_out_of_config() {
                ludonimbus_core::logger::log("app", format!("could not move the Baidu SecretKey to the credential store: {e:#}"));
            }
            // One after the other: both change Steam's shortcuts.
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                if cfg!(target_os = "linux") {
                    follow_this_appimage();
                }
                // Ludonimbus's own shortcut, added by an older version, gets its Steam images.
                handheld::own_art_at_start(&handle);
            });
            let menu = tray_menu(app.handle())?;
            let mut tray = TrayIconBuilder::with_id("main")
                .tooltip("Ludonimbus")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, e| match e.id.as_ref() {
                    "open" => show_main(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, e| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                        show_main(tray.app_handle());
                    }
                });
            tray = tray.icon(tauri::include_image!("icons/tray.png"));
            if let Err(e) = tray.build(app) {
                ludonimbus_core::logger::log("app", format!("no tray icon ({e}); closing the window quits"));
                NO_TRAY.store(true, std::sync::atomic::Ordering::SeqCst);
            }
            // Started with the computer: only in the tray, unless there is no
            // tray to open the window from. The window starts hidden
            // (tauri.conf.json) so that it never flashes.
            if !autostart::at_login() || NO_TRAY.load(std::sync::atomic::Ordering::SeqCst) {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.show();
                    let _ = w.set_focus();
                    notify_window_visibility(&w, true);
                }
            }
            // On by default once; kept pointing at this program (autostart.rs).
            autostart::apply_at_start();
            // Windows goes on showing a replaced program's old icon (the
            // taskbar, the Start menu, the desktop): told once per version.
            std::thread::spawn(ludonimbus_core::shellicons::refresh_once);
            // Leftovers of 1.0's release candidates: a Switch's own save line
            // added without an emulator, beside the emulator's game that syncs
            // it (games.rs). Before anything reads the library.
            match ludonimbus_core::games::drop_hostless_switch_games() {
                Ok(keys) => {
                    for k in keys {
                        ludonimbus_core::logger::log(
                            "app",
                            format!("{k}: a Switch save line without an emulator, which an emulator's game syncs: no longer managed"),
                        );
                    }
                }
                Err(e) => ludonimbus_core::logger::log("app", format!("looking for Switch games without an emulator failed: {e:#}")),
            }
            watcher::spawn(app.handle().clone());
            agent::spawn(app.handle().clone());
            // Artwork for games added without it (autoart.rs).
            autoart::init(app.handle().clone());
            // The Switch client's LAN connection, when turned on.
            nx::spawn(app.handle().clone());
            achievements::spawn(app.handle().clone());
            // What Steam and the emulators counted for the games (also time
            // played before Ludonimbus, and on the account's other PCs): read
            // into each game's playtime, uploaded with its next sync.
            std::thread::spawn(|| {
                if let Ok(cfg) = ludonimbus_core::config::load() {
                    ludonimbus_core::playtime::refresh_all(&cfg, |m| ludonimbus_core::logger::log("app", m));
                }
            });
            // Save locations from Ludusavi's database for the games it finds
            // the saves of: filled in once, and again when it changed.
            std::thread::spawn(|| {
                if let Err(e) = ludonimbus_core::games::refresh_ludusavi_saves(None) {
                    ludonimbus_core::logger::log("sync", format!("the save locations from Ludusavi's database were not updated: {e:#}"));
                }
            });
            let handle = app.handle().clone();
            std::thread::spawn(move || steam_plugin::refresh_installed(&handle));
            // Games whose Steam shortcut goes through Ludonimbus already and
            // that don't say so (added again after the settings were lost).
            let handle = app.handle().clone();
            std::thread::spawn(move || match ludonimbus_core::wrapped::relink(None) {
                Ok(keys) if !keys.is_empty() => {
                    let _ = handle.emit("library-changed", ());
                }
                Ok(_) => {}
                Err(e) => ludonimbus_core::logger::log("steam", format!("linking Steam shortcuts failed: {e:#}")),
            });
            // Which platform installed the games added by hand (an Epic game
            // picked by its folder): the Games page shows its logo.
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                if library::learn_platforms() {
                    let _ = handle.emit("library-changed", ());
                }
            });
            std::thread::spawn(|| {
                let Ok(cfg) = config::load() else { return };
                // Start OpenList early when the cloud goes through it (Quark,
                // Baidu), so the first sync doesn't wait for it.
                if matches!(cfg.cloud, config::CloudConfig::Quark { .. } | config::CloudConfig::BaiduOpenList { .. }) {
                    let _ = ludonimbus_core::openlist::ensure_running();
                }
                // A cloud that 0.6 wrote is brought to the current layout
                // now, so the first upload after playing doesn't wait for it.
                if let Err(e) = ludonimbus_core::cloud::upgrade_if_needed(&cfg) {
                    ludonimbus_core::logger::log("cloud", format!("the cloud was not upgraded: {e:#}"));
                }
            });
            Ok(())
        })
        .on_window_event(move |window, event| {
            // Keep running in the tray so the background watcher can back up
            // games started outside Steam. The handheld screen just closes,
            // and so do the other windows (the achievement popup, the Quark
            // sign-in): their code waits for them to be gone.
            match event {
                WindowEvent::CloseRequested { api, .. } => {
                    if desktop && window.label() == "main" && !NO_TRAY.load(std::sync::atomic::Ordering::SeqCst) {
                        api.prevent_close();
                        let _ = window.hide();
                        let _ = window.emit("window-visibility", false);
                    }
                }
                WindowEvent::Resized(_) if desktop && window.label() == "main" => {
                    let visible = window.is_visible().unwrap_or(true) && !window.is_minimized().unwrap_or(false);
                    let _ = window.emit("window-visibility", visible);
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            window_visible,
            // The library page
            commands::overview::get_overview,
            commands::overview::set_sync_paused,
            commands::overview::set_shelf,
            commands::overview::collection_stats,
            commands::collections::collection_show,
            commands::collections::collection_create,
            commands::collections::collection_rename,
            commands::collections::collection_delete,
            commands::collections::collections_in_steam,
            // Saves and their versions
            commands::saves::check_game,
            commands::saves::sync_game,
            commands::saves::backup_game,
            commands::saves::undo_replace,
            commands::saves::list_snapshots,
            commands::saves::export_unsent,
            commands::saves::dismiss_unsent,
            commands::saves::get_snapshot,
            commands::saves::restore_snapshot,
            commands::saves::set_snapshot,
            commands::saves::delete_snapshot,
            commands::saves::delete_snapshots,
            commands::saves::keep_snapshots,
            commands::saves::deleted_snapshots,
            commands::saves::restore_deleted_snapshot,
            commands::saves::purge_deleted_snapshot,
            commands::saves::export_snapshot,
            commands::saves::import_shared_save,
            commands::saves::local_files,
            commands::saves::open_path,
            commands::saves::save_folders,
            commands::saves::change_save_folder,
            commands::saves::reset_save_folders,
            commands::saves::put_back_save_folders,
            commands::saves::open_save_folder,
            commands::saves::upload_game,
            // Save lines
            commands::lines::game_sync,
            commands::lines::turn_sync,
            commands::lines::use_game_line,
            commands::lines::game_devices,
            commands::games::launch_game,
            commands::lines::set_auto_sync,
            commands::lines::wake_background,
            commands::lines::other_saves,
            commands::lines::take_save,
            commands::sources::save_sources,
            // Adding and changing games
            commands::games::add_from_shortcut,
            commands::games::add_custom,
            commands::games::cloud_games,
            commands::games::add_from_cloud,
            commands::games::update_game,
            commands::games::remove_game,
            commands::games::import_games,
            commands::games::relocate_auto,
            commands::games::set_game_exe,
            commands::games::pick_exe,
            commands::games::pick_game_file,
            commands::games::pick_folder,
            commands::games::folder_to_pattern,
            commands::games::place_saves_here,
            // The big screen's own file browser and QR codes
            commands::bigscreen::browse_dir,
            commands::bigscreen::qr_svg,
            commands::games::ludusavi_search,
            // Steam
            commands::steam::steam_accounts,
            commands::steam::steam_shortcuts,
            commands::steam::steam_set_enabled,
            commands::steam::steam_repair,
            commands::steam::steam_rename,
            commands::steam::steam_playtime_gap,
            commands::playtime::playtime_detail,
            commands::playtime::playtime_sources,
            commands::playtime::playtime_candidates,
            commands::playtime::playtime_exclude,
            commands::playtime::playtime_link,
            commands::steam::steam_playtime_restore,
            commands::steam::steam_find_roots,
            commands::steam::steam_set_root,
            commands::steam::steam_cloud_apps,
            commands::steam::steam_cloud_add,
            commands::steam::steam_cloud_found,
            commands::steam::steam_cloud_status,
            commands::steam::steam_cloud_take_over,
            commands::steam::steam_cloud_hand_back,
            commands::steam::steam_cloud_open_properties,
            commands::steam::steam_cloud_backup_all,
            commands::steam::steam_cloud_take_over_all,
            // Settings
            commands::settings::get_settings,
            commands::settings::update_rules,
            commands::settings::get_onboarding,
            commands::settings::finish_onboarding,
            commands::settings::get_language,
            commands::settings::set_language,
            commands::settings::save_settings,
            // The cloud
            commands::cloud::cloud_folder_suggestions,
            commands::cloud::cloud_use_folder,
            commands::cloud::cloud_test,
            commands::cloud::cloud_connect,
            commands::cloud::cloud_migrate,
            commands::cloud::cloud_connect_baidu,
            commands::cloud::openlist_status,
            commands::cloud::openlist_install,
            commands::cloud::openlist_pick_zip,
            commands::cloud::cloud_connect_quark,
            commands::cloud::cloud_connect_baidu_openlist,
            commands::cloud::cloud_cancel_login,
            commands::cloud::cloud_dismiss_previous,
            commands::cloud::cloud_connect_google,
            commands::cloud::cloud_connect_google_device,
            commands::cloud::cloud_disconnect,
            commands::cloud::cloud_account,
            commands::cloud::list_devices,
            commands::cloud::device_games,
            commands::report::report_draft,
            commands::report::report_send,
            commands::report::report_issue_page,
            commands::accounts::xbox_status,
            commands::accounts::xbox_sign_in_start,
            commands::accounts::xbox_sign_in_wait,
            commands::accounts::xbox_sign_in_cancel,
            commands::accounts::xbox_sign_out,
            commands::accounts::xbox_refresh,
            commands::accounts::epic_status,
            commands::accounts::epic_sign_in,
            commands::accounts::epic_sign_in_cancel,
            commands::accounts::epic_sign_out,
            commands::accounts::epic_refresh,
            commands::cloud::rename_device,
            commands::cloud::delete_device,
            // Screenshots
            commands::screenshots::screenshot_gallery,
            commands::screenshots::screenshot_fetch,
            commands::screenshots::screenshot_sync,
            commands::screenshots::screenshot_reveal,
            // The other areas, each in its own module
            library::scan_quick,
            library::scan_ludusavi,
            library::scan_folder,
            library::program_found,
            library::game_folders,
            library::add_found,
            library::detect_adapter,
            library::emulators_here,
            library::platforms,
            library::platform_add_dir,
            library::platform_remove_dir,
            library::platform_find,
            library::emulator_games,
            commands::emulators::emulator_list,
            commands::emulators::emulator_probe,
            commands::emulators::emulator_add,
            commands::emulators::emulator_titles,
            commands::emulators::emulator_update,
            commands::emulators::emulator_remove,
            library::game_file,
            library::savefind_suggest,
            library::savefind_watch_start,
            library::savefind_watch_stop,
            library::savefind_titles,
            library::exe_in_folder,
            library::sgdb_status,
            library::sgdb_set_key,
            library::sgdb_clear_key,
            library::sgdb_search,
            library::sgdb_images,
            library::art_set_url,
            library::art_set_file,
            library::art_steam_state,
            library::art_steam_restore,
            library::art_choices,
            library::art_auto,
            library::pick_image,
            library::steam_add_game,
            library::steam_add_games,
            library::steam_remove_game,
            steam_plugin::steam_plugin_status,
            steam_plugin::steam_plugin_install,
            steam_plugin::steam_plugin_remove,
            updater::check_update,
            updater::install_update,
            gamebackup::speed_test,
            gamebackup::speed_test_cancel,
            gamebackup::game_backup_info,
            gamebackup::game_backup_preview,
            gamebackup::game_backup_set,
            gamebackup::game_backup_start,
            gamebackup::game_backup_resolve_target,
            gamebackup::game_backup_restore,
            gamebackup::game_backup_delete,
            gamebackup::game_backup_delete_versions,
            gamebackup::game_backup_files,
            gamebackup::game_backup_cloud_list,
            gamebackup::game_backup_cloud_match,
            gamebackup::game_backup_cloud_pick,
            gamebackup::game_backup_pick_attachment,
            gamebackup::game_backup_sources,
            gamebackup::game_backup_restore_here,
            gamebackup::game_backup_restore_match,
            gamebackup::game_backup_restore_pick,
            gamebackup::game_backup_open_attachment,
            gamebackup::game_backup_cancel,
            gamebackup::game_backup_job,
            gamebackup::game_backup_take_install,
            gamebackup::game_backup_request_install,
            savelibrary::refresh_cloud_library,
            savelibrary::delete_cloud_games,
            savelibrary::restore_cloud_games,
            savelibrary::purge_cloud_game,
            savelibrary::cloud_game_info,
            savelibrary::other_installs,
            savelibrary::player_saves,
            savelibrary::newest_to_convert,
            savelibrary::add_install,
            savelibrary::link_games,
            savelibrary::unlink_game,
            savelibrary::migration_plan,
            savelibrary::migration_blockers,
            savelibrary::migration_run,
            savelibrary::kept_conversions,
            savelibrary::undo_conversion,
            handheld::launch_mode,
            handheld::prompt_answer,
            handheld::prompt_shown,
            handheld::set_fullscreen,
            handheld::quit_handheld,
            handheld::handheld_zoom,
            handheld::handheld_info,
            handheld::set_handheld_mode,
            pads::pads_start,
            handheld::steam_add_ludonimbus,
            handheld::decky_install,
            handheld::decky_save_zip,
            handheld::service_install,
            handheld::newer_version,
            handheld::dismiss_newer,
            nx::nx_status,
            nx::nx_set_enabled,
            nx::nx_start_pairing,
            nx::nx_cancel_pairing,
            nx::nx_remove_device,
            nx::nx_rename_device,
            nx::nx_set_user,
            nx::nx_set_direct,
            nx::nx_run_inbox,
            nx::nx_inbox_news,
            achievements::achievements_view,
            achievements::achievements_candidates,
            achievements::achievements_link,
            achievements::achievements_link_file,
            achievements::achievements_pick_file,
            achievements::achievements_unlink,
            achievements::achievements_refresh,
            achievements::achievements_icon,
            achievements::achievements_game_icon,
            achievements::achievements_set_popup,
            achievements::achievements_settings,
            achievements::achievements_save_settings,
            achievements::achievements_set_ps4_key,
            achievements::achievements_test_popup,
            achievements::achievement_toast_next,
            achievements::ra_connect,
            achievements::ra_disconnect,
            achievements::ra_recent_games,
            achievements::ra_suggest,
            gamebackup::game_backup_pick_file,
        ])
        .build(tauri::generate_context!())
        .expect("error while running Ludonimbus")
        .run(move |app, event| {
            if let RunEvent::Exit = event {
                if desktop {
                    agent::remove_agent_file();
                    // OpenList (Quark) runs while the app does.
                    ludonimbus_core::openlist::stop();
                } else {
                    // The big screen is a process of its own.
                    ludonimbus_core::openlist::release_if_started_here();
                }
                updater::go_on(app);
                ludonimbus_core::droiddeck::end_starter();
            }
        });
}
