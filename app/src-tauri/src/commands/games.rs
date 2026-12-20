//! Library management: adding games (from a Steam shortcut, by hand, from
//! the cloud), changing and removing them, and the pickers and Ludusavi
//! lookups the forms use. Scanning this PC for games is in `library.rs`.

use super::{blocking, hold_free, CmdResult};
use anyhow::bail;
use ludonimbus_core::cloud::CloudGame;
use ludonimbus_core::cloudimport::{self, Step};
use ludonimbus_core::config;
use ludonimbus_core::discover::{self, Located};
use ludonimbus_core::snapshot::Trigger;
use ludonimbus_core::state;
use ludonimbus_core::sync::{self, Ctx};
use ludonimbus_core::{games, join, ludusavi, placement, savelib, spec, steamcloud};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tauri::Emitter;
use ts_rs::TS;

#[tauri::command]
pub async fn add_from_shortcut(
    account: String,
    appid: u32,
    name: Option<String>,
    adapter: Option<String>,
    saves: Vec<String>,
    key: Option<String>,
) -> CmdResult<String> {
    blocking(move || {
        let g = games::add_from_shortcut(&account, appid, games::NewGame { name, adapter, saves, key, ..Default::default() })?;
        crate::autoart::kick();
        Ok(adopt_cloud_key(g.key))
    })
    .await
}

#[tauri::command]
pub async fn add_custom(name: String, exe: Option<String>, saves: Vec<String>, ludusavi_title: Option<String>) -> CmdResult<String> {
    blocking(move || {
        let exe = exe.filter(|s| !s.trim().is_empty()).map(PathBuf::from);
        let key = games::add_custom(name.trim(), exe, saves, ludusavi_title, None)?.key;
        crate::autoart::kick();
        Ok(adopt_cloud_key(key))
    })
    .await
}

/// A Switch game just added that the cloud already has under another key
/// (added on another device, maybe in another emulator): link to it instead
/// of starting a second cloud entry. Best effort: offline or without a
/// cloud the new key stays.
pub fn adopt_cloud_key(key: String) -> String {
    let switch = config::load().ok().is_some_and(|c| c.game(&key).is_some_and(|g| games::switch_title(&g.saves).is_some()));
    if !switch {
        return key;
    }
    match Ctx::load().and_then(|ctx| ctx.cloud()?.list_games()).and_then(|list| games::adopt_cloud_key(&key, &list)) {
        Ok(Some(linked)) => {
            ludonimbus_core::logger::log("app", format!("{key}: the cloud already has this Switch game as {linked}; linked to it"));
            linked
        }
        _ => key,
    }
}

#[tauri::command]
pub async fn cloud_games() -> CmdResult<Vec<CloudGame>> {
    blocking(|| {
        let ctx = Ctx::load()?;
        let list = ctx.cloud()?.list_games()?;
        Ok(list.into_iter().filter(|g| ctx.cfg.game(&g.key).is_none()).collect())
    })
    .await
}

#[tauri::command]
pub async fn add_from_cloud(key: String, account: Option<String>, appid: Option<u32>, exe: Option<String>) -> CmdResult<String> {
    blocking(move || {
        let ctx = Ctx::load()?;
        let cg = cloudimport::definition(&ctx, &savelib::cached(&ctx.cfg).games, &key)?;
        let g = games::add_from_cloud(&cg, account.as_deref(), appid, exe.map(PathBuf::from))?;
        // The cloud's artwork first, then what it has none of.
        crate::autoart::kick();
        Ok(g.key)
    })
    .await
}

/// Bring games the cloud has onto this device, several at once
/// ([`cloudimport`]). How far each is comes as `import-progress`; where each
/// ended, as the result.
#[tauri::command]
pub async fn import_games(app: tauri::AppHandle, items: Vec<cloudimport::Item>) -> CmdResult<Vec<cloudimport::Progress>> {
    blocking(move || {
        let shown = AtomicBool::new(false);
        let ends = cloudimport::run(
            &items,
            &|ctx, g, resolution, gate| {
                // Online auto-sync may be at it, now that it is in the library: after that.
                let since = Instant::now();
                while crate::busy::is_busy(&g.key) && since.elapsed() < Duration::from_secs(60) {
                    std::thread::sleep(Duration::from_millis(200));
                }
                let running = ludonimbus_core::tr!("游戏正在运行，退出游戏后会自动同步", "The game is running; saves sync after you quit");
                let _busy = hold_free(g, running)?;
                sync::sync_with(ctx, g, resolution, Trigger::SyncNow, gate)
            },
            &|p| {
                // All of them are in the library by then: their cards show.
                if matches!(p.step, Step::Checking) && !shown.swap(true, Ordering::SeqCst) {
                    let _ = app.emit("library-changed", ());
                }
                let _ = app.emit("import-progress", p);
            },
        )?;
        // The cloud's artwork first, then what it has none of.
        crate::autoart::kick();
        Ok(ends)
    })
    .await
}

/// What to change in a game. A missing field stays as it is.
#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields)]
pub struct GamePatch {
    name: Option<String>,
    saves: Option<Vec<String>>,
    exclude: Option<Vec<String>>,
    wait_for: Option<Vec<String>>,
    args: Option<String>,
    auto_sync: Option<bool>,
    upload_on_game_exit: Option<bool>,
    /// Library group; empty = the detected source.
    source: Option<String>,
}

fn clean(list: Vec<String>) -> Vec<String> {
    list.into_iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

#[tauri::command]
pub async fn update_game(key: String, patch: GamePatch) -> CmdResult<()> {
    blocking(move || {
        // The user's own save locations replace the rule's and Ludusavi's (`spec::effective`).
        let saves = patch.saves.map(clean).map(spec::tidy_saves);
        let changed_saves = saves.is_some();
        let exclude = patch.exclude.map(clean);
        spec::check_patterns(config::load()?.require_game(&key)?, saves.as_deref().unwrap_or_default(), exclude.as_deref().unwrap_or_default())?;
        // Folders matched with another version's say where the files were:
        // with another save location the game keeps its saves apart again.
        if let Some(new) = &saves {
            let ctx = Ctx::load()?;
            if let Some(g) = ctx.cfg.game(&key).filter(|g| !g.bind.is_empty() && &g.saves != new) {
                join::forget(&ctx, g)?;
            }
        }
        // Where Steam's files are, for a game Steam installed that stops being synced.
        let cfg = config::load()?;
        games::update_game(&key, |g| {
            // A new name to show: the first rename keeps the old one as the name it is matched by
            // (versions, save locations, artwork; `games::rename`). Steam's follows (`steam_rename`).
            if let Some(n) = patch.name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty() && *n != g.name) {
                if g.title.is_none() {
                    g.title = Some(g.name.clone());
                }
                g.name = n;
            }
            if let Some(s) = saves {
                if s.is_empty() && g.adapter.is_none() && g.ludusavi_title.is_none() {
                    bail!(ludonimbus_core::tr!("至少需要一个存档位置", "At least one save location is needed"));
                }
                g.saves = s;
                // Folders of this device that stood for the line's and are
                // no save location any more.
                placement::tidy(g);
            }
            if let Some(e) = exclude {
                g.exclude = e;
            }
            if let Some(w) = patch.wait_for {
                g.wait_for = clean(w);
            }
            if let Some(a) = patch.args {
                g.args = a;
            }
            if let Some(a) = patch.auto_sync {
                if !a {
                    steamcloud::may_stop_syncing(&cfg, g)?;
                }
                g.auto_sync = a;
            }
            if let Some(v) = patch.upload_on_game_exit {
                g.upload_on_game_exit = Some(v);
            }
            if let Some(s) = patch.source {
                g.source = Some(s.trim().to_string()).filter(|s| !s.is_empty());
            }
            Ok(())
        })?;
        // Keep the cloud copy of the definition current. Where the cloud's
        // saves go is worked out again with the new locations.
        let _ = state::update_game(&key, |s| {
            s.cloud_def_uploaded = false;
            if changed_saves {
                s.unplaced = None;
            }
        });
        Ok(())
    })
    .await
}

/// The folder on this device where the saves the game page asks about go
/// (`state::Unplaced`): it becomes a save location of the game and stands
/// for the version's folder (`placement::place_here`). The caller syncs.
#[tauri::command]
pub async fn place_saves_here(key: String, folder: String) -> CmdResult<()> {
    blocking(move || placement::place_here(&key, Path::new(&folder)).map(|_| ())).await
}

/// What became of Steam Cloud for the game, which Ludonimbus may have had
/// off ([`steamcloud::cloud_back`]).
#[tauri::command]
pub async fn remove_game(key: String) -> CmdResult<steamcloud::CloudBack> {
    blocking(move || games::remove(&key)).await
}

#[tauri::command]
pub async fn relocate_auto(key: String) -> CmdResult<Option<Located>> {
    blocking(move || {
        let cfg = config::load()?;
        Ok(discover::locate_game(&cfg, cfg.require_game(&key)?))
    })
    .await
}

/// `file`: the game file an emulator starts, where "find" found one.
#[tauri::command]
pub async fn set_game_exe(key: String, path: String, file: Option<String>) -> CmdResult<()> {
    blocking(move || games::set_location(&key, Path::new(&path), file.as_deref().map(Path::new)).map(|_| ())).await
}

/// What starts a game, by extension. On Linux also the Windows programs
/// Proton runs (its file dialogs tell upper and lower case apart); one
/// without an extension is under "All files".
const PROGRAMS: &[&str] = if cfg!(windows) { &["exe", "bat", "cmd", "lnk"] } else { &["exe", "EXE", "Exe", "AppImage", "appimage", "sh", "x86_64", "x86"] };

#[tauri::command]
pub async fn pick_exe(start: Option<String>) -> CmdResult<Option<String>> {
    blocking(move || {
        let mut d = rfd::FileDialog::new()
            .set_title(ludonimbus_core::tr!("选择游戏程序", "Choose the game's program"))
            .add_filter(ludonimbus_core::tr!("程序", "Programs"), PROGRAMS)
            .add_filter(ludonimbus_core::tr!("所有文件", "All files"), &["*"]);
        if let Some(s) = start.map(PathBuf::from).and_then(|p| p.ancestors().find(|a| a.is_dir()).map(Path::to_path_buf)) {
            d = d.set_directory(s);
        }
        Ok(d.pick_file().map(|p| p.display().to_string()).inspect(|p| crate::library::offer_exe(p)))
    })
    .await
}

/// Game files emulators start: Switch, Wii U, GameCube / Wii, PlayStation,
/// 3DS discs and packages.
const GAME_FILES: &[&str] = &[
    "nsp", "xci", "nsz", "xcz", "wua", "wud", "wux", "rpx", "iso", "rvz", "gcm", "gcz", "wbfs", "ciso", "wia", "chd", "cso", "pbp", "3ds", "cci", "cxi", "elf",
    "cue", "bin",
];

/// Pick a game file an emulator starts; `programs`: a game's program too
/// (adding a PC game, where either may be picked).
#[tauri::command]
pub async fn pick_game_file(start: Option<String>, programs: bool) -> CmdResult<Option<String>> {
    blocking(move || {
        let mut d = rfd::FileDialog::new();
        d = if programs {
            let mut both: Vec<&str> = PROGRAMS.to_vec();
            both.extend_from_slice(GAME_FILES);
            d.set_title(ludonimbus_core::tr!("选择游戏程序或游戏文件", "Choose the game's program or game file"))
                .add_filter(ludonimbus_core::tr!("程序和游戏文件", "Programs and game files"), &both)
        } else {
            d.set_title(ludonimbus_core::tr!("选择游戏文件", "Choose the game file")).add_filter(ludonimbus_core::tr!("游戏文件", "Game files"), GAME_FILES)
        };
        d = d.add_filter(ludonimbus_core::tr!("所有文件", "All files"), &["*"]);
        if let Some(s) = start.map(PathBuf::from).and_then(|p| p.ancestors().find(|a| a.is_dir()).map(Path::to_path_buf)) {
            d = d.set_directory(s);
        }
        Ok(d.pick_file().map(|p| p.display().to_string()).inspect(|p| crate::library::offer_exe(p)))
    })
    .await
}

#[tauri::command]
pub async fn pick_folder(title: Option<String>, start: Option<String>) -> CmdResult<Option<String>> {
    blocking(move || {
        let mut d = rfd::FileDialog::new().set_title(title.unwrap_or_else(|| ludonimbus_core::tr!("选择文件夹", "Choose a folder")));
        if let Some(s) = start.map(PathBuf::from).and_then(|p| p.ancestors().find(|a| a.is_dir()).map(Path::to_path_buf)) {
            d = d.set_directory(s);
        }
        Ok(d.pick_folder().map(|p| p.display().to_string()))
    })
    .await
}

/// Turn a folder the user picked into a portable save pattern.
#[tauri::command]
pub async fn folder_to_pattern(path: String, exe: Option<String>) -> CmdResult<String> {
    blocking(move || Ok(ludonimbus_core::savefind::pattern_for(Path::new(&path), exe.as_deref().map(Path::new), None))).await
}

#[tauri::command]
pub async fn ludusavi_search(query: String) -> CmdResult<Vec<String>> {
    blocking(move || ludusavi::search(query.trim())).await
}

/// Start the game `key` (the big screen's 「开始游戏」): a game Steam
/// installed, or one added to Steam, through Steam, as from Steam's library
/// (its launch wrapper syncs before and after); any other game through the
/// launch wrapper itself, which syncs the same way.
#[tauri::command]
pub async fn launch_game(key: String) -> CmdResult<()> {
    blocking(move || {
        let cfg = ludonimbus_core::config::load()?;
        let g = cfg.require_game(&key)?;
        let steam_id = g
            .store
            .as_ref()
            .map(|s| s.appid as u64)
            .or_else(|| g.steam.as_ref().filter(|l| l.enabled).map(|l| ludonimbus_core::screenshots::shortcut_gameid(l.appid)));
        if let Some(id) = steam_id {
            ludonimbus_core::hostopen::open(format!("steam://rungameid/{id}"))?;
            return Ok(());
        }
        if g.exe.is_none() {
            anyhow::bail!(ludonimbus_core::tr!(
                "还不知道这个游戏的程序：在桌面模式的游戏页「设置」里选上",
                "This game's program isn't known yet: choose it in the game's Settings tab in desktop mode"
            ));
        }
        ludonimbus_core::paths::host_command(ludonimbus_core::paths::runner_exe()).args(["--game", &key]).spawn()?;
        Ok(())
    })
    .await
}
