//! A game's saves: check, sync and back up; the versions in the cloud
//! (restore, keep or name, delete, put back from 「最近删除」); saves as files
//! to keep or give away; and the save files on this PC.

use super::overview::{platform_marks, PlatformMark};
use super::{blocking, hold_free, restoring_while_running, with_free_game, with_free_line, with_game, CmdResult};
use anyhow::{anyhow, bail};
use ludonimbus_core::cloud;
use ludonimbus_core::config;
use ludonimbus_core::saveplaces::{self, PlacesBefore, SaveFolders};
use ludonimbus_core::snapshot::{self, SnapshotMeta, SnapshotSummary, Trigger};
use ludonimbus_core::state;
use ludonimbus_core::sync::{self, Ctx, LineKind, Outcome, Resolution, Seen, StatusReport, Withheld};
use ludonimbus_core::{savelib, share};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use ts_rs::TS;

#[tauri::command]
pub async fn check_game(app: tauri::AppHandle, key: String) -> CmdResult<StatusReport> {
    blocking(move || {
        with_game(&key, |ctx, g| {
            let r = sync::check(ctx, g);
            sync::note_check(&key, &r);
            crate::notify::after_check(&app, ctx.cfg.cloud_newer_notifications, g, &r);
            Ok(r)
        })
    })
    .await
}

/// What 「全部同步」 did with one game.
#[derive(Serialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum UploadResult {
    /// The saves here uploaded, nothing written into them
    /// ([`sync::upload`]), and how the game stands now.
    Done { outcome: Outcome, check: StatusReport },
    /// Nothing this time, and the window says nothing of it: its backup was
    /// turned off, or it left the library, since the list was made.
    LeftAlone,
    /// Not all of it was uploaded this time, as its settings kept changing
    /// while it synced ([`Withheld::Changed`]): the window says so. The next
    /// time goes by those.
    KeptChanging,
    /// Nothing, nor is anything to be done with the games after it: another
    /// cloud was connected since, or the settings can't be read (`why`).
    Stopped { why: String },
}

/// One game of 「全部同步」: upload what changed here, then look at how it
/// stands (newer saves in the cloud and conflicts are for the user to
/// choose, game by game). `cloud` is the one it was started for
/// ([`super::overview::CloudView`]).
#[tauri::command]
pub async fn upload_game(key: String, cloud: Option<String>) -> CmdResult<UploadResult> {
    blocking(move || upload_one(&key, cloud.as_deref())).await
}

fn upload_one(key: &str, cloud: Option<&str>) -> anyhow::Result<UploadResult> {
    let uploaded = sync::upload_next(key, cloud, |game| {
        let running = ludonimbus_core::tr!("游戏正在运行，退出游戏后会自动同步", "The game is running; saves sync after you quit");
        hold_free(game, running)
    });
    let outcome = match uploaded {
        Ok(outcome) => outcome,
        Err(e) => match Withheld::of(&e) {
            Some(why) if why.ends_it() => return Ok(UploadResult::Stopped { why: why.to_string() }),
            Some(Withheld::Changed) => return Ok(UploadResult::KeptChanging),
            Some(_) => return Ok(UploadResult::LeftAlone),
            None => return Err(e),
        },
    };
    let check = with_game(key, |ctx, g| Ok(sync::check(ctx, g)))?;
    sync::note_check(key, &check);
    Ok(UploadResult::Done { outcome, check })
}

/// Sync a game now; `resolution` "local" or "cloud" when the user picked a
/// side, with `seen`, what they saw when they did ([`sync::Seen`]): then it
/// is done only while that still holds ([`Outcome::Changed`]).
#[tauri::command]
pub async fn sync_game(key: String, resolution: String, seen: Option<Seen>) -> CmdResult<Outcome> {
    blocking(move || {
        let res = match resolution.as_str() {
            "local" => Resolution::UseLocal(seen),
            "cloud" => Resolution::UseCloud(seen),
            _ => Resolution::Auto,
        };
        let running = ludonimbus_core::tr!("游戏正在运行，退出游戏后会自动同步", "The game is running; saves sync after you quit");
        with_free_game(&key, running, |ctx, g| sync::sync(ctx, g, res, Trigger::SyncNow))
    })
    .await
}

#[tauri::command]
pub async fn backup_game(key: String, comment: String) -> CmdResult<Outcome> {
    blocking(move || {
        let running = ludonimbus_core::tr!("游戏正在运行，请先退出游戏", "The game is running. Quit it first");
        with_free_game(&key, running, |ctx, g| sync::backup_now(ctx, g, comment.trim()))
    })
    .await
}

/// Take back the last time saves of the cloud replaced the ones here.
#[tauri::command]
pub async fn undo_replace(key: String) -> CmdResult<Outcome> {
    blocking(move || with_free_game(&key, restoring_while_running(), sync::undo)).await
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotList {
    snapshots: Vec<SnapshotSummary>,
    head_id: Option<String>,
    last_synced_id: Option<String>,
    /// How to show each platform the versions name.
    platforms: BTreeMap<String, PlatformMark>,
    /// The versions saved on another platform by a newer game than the one
    /// that wrote the saves here, which the game's rule says an older game
    /// can't load ([`sync::too_new`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<_>", optional)]
    too_new: Vec<String>,
    /// Versions made on this PC that couldn't be uploaded complete
    /// ([`sync::unsent`]): listed once, as this PC's, until dismissed.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<_>", optional)]
    unsent: Vec<state::Unsent>,
    /// Whose line the game follows here ([`sync::line_kind`]): what making
    /// a version current does to other devices. `None` for a game only the
    /// cloud has.
    line: Option<LineKind>,
}

/// The ids among `list` that [`sync::too_new`] says this device's saves of
/// the game `key` can't take as they are. Nothing is read unless the game's
/// rule says an older game can't load a newer save.
pub(super) fn too_new_ids<'a>(cfg: &config::AppConfig, key: &str, list: impl IntoIterator<Item = &'a SnapshotSummary>) -> Vec<String> {
    let Some(g) = cfg.game(key) else { return Vec::new() };
    let Some(here) = sync::saves_version(g) else { return Vec::new() };
    list.into_iter().filter(|s| sync::too_new(g, Some(&here), &s.platform, s.game_version.as_deref())).map(|s| s.id.clone()).collect()
}

#[tauri::command]
pub async fn list_snapshots(key: String) -> CmdResult<SnapshotList> {
    // Also for games only the cloud has.
    blocking(move || {
        let ctx = Ctx::load()?;
        let mut list = ctx.cloud()?.list_snapshots(&key)?;
        let head = sync::mainline_head(&list).map(|h| h.id);
        list.sort_by_key(|a| std::cmp::Reverse(a.created_at));
        let platforms = platform_marks(&ctx.cfg, list.iter().map(|s| s.platform.as_str()));
        let too_new = too_new_ids(&ctx.cfg, &key, &list);
        let unsent = sync::unsent(&key);
        let line = ctx.cfg.game(&key).map(|g| sync::line_kind(&ctx.cfg, g));
        Ok(SnapshotList { snapshots: list, head_id: head, last_synced_id: state::game(&key).last_synced_id, platforms, too_new, unsent, line })
    })
    .await
}

/// Save what a version that couldn't be uploaded complete brought itself
/// (`sync::export_unsent`) as a zip where the user picks. `None` when no
/// place was picked.
#[tauri::command]
pub async fn export_unsent(key: String, id: String) -> CmdResult<Option<String>> {
    blocking(move || {
        let Some(dest) = rfd::FileDialog::new()
            .set_title(ludonimbus_core::tr!("导出存档", "Export a save"))
            .set_file_name(format!("{id}.zip"))
            .add_filter("zip", &["zip"])
            .save_file()
        else {
            return Ok(None);
        };
        sync::export_unsent(&key, &id, &dest)?;
        Ok(Some(dest.display().to_string()))
    })
    .await
}

/// Stop listing a version that couldn't be uploaded complete.
#[tauri::command]
pub async fn dismiss_unsent(key: String, id: String) -> CmdResult<()> {
    blocking(move || sync::dismiss_unsent(&key, &id)).await
}

#[tauri::command]
pub async fn get_snapshot(key: String, id: String) -> CmdResult<SnapshotMeta> {
    blocking(move || Ctx::load()?.cloud()?.get_meta(&key, &id)).await
}

#[tauri::command]
pub async fn restore_snapshot(key: String, id: String) -> CmdResult<Outcome> {
    blocking(move || with_free_game(&key, restoring_while_running(), |ctx, g| sync::restore(ctx, g, &id))).await
}

#[tauri::command]
pub async fn set_snapshot(key: String, id: String, locked: Option<bool>, comment: Option<String>) -> CmdResult<()> {
    blocking(move || with_free_line(&key, |ctx, g| sync::set_snapshot_flags(ctx, g, &id, locked, comment))).await
}

/// Move a version to 「最近删除」 (restorable for 30 days).
#[tauri::command]
pub async fn delete_snapshot(key: String, id: String) -> CmdResult<()> {
    blocking(move || with_free_line(&key, |ctx, g| sync::delete_snapshot(ctx, g, &id))).await
}

/// What a batch over a game's versions did (the saves tab's 「选择」): how
/// many it changed, how many it couldn't, and why the first of those couldn't.
#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct BatchResult {
    done: usize,
    refused: usize,
    reason: Option<String>,
}

impl BatchResult {
    fn of(asked: usize, refused: sync::Refused) -> BatchResult {
        BatchResult { done: asked - refused.len(), refused: refused.len(), reason: refused.into_iter().next().map(|(_, why)| why) }
    }
}

/// Move several versions to 「最近删除」 at once (restorable for 30 days).
#[tauri::command]
pub async fn delete_snapshots(key: String, ids: Vec<String>) -> CmdResult<BatchResult> {
    blocking(move || with_free_line(&key, |ctx, g| Ok(BatchResult::of(ids.len(), sync::delete_snapshots(ctx, g, &ids)?)))).await
}

/// Keep several versions at once, each with its name, or stop keeping them.
#[tauri::command]
pub async fn keep_snapshots(key: String, ids: Vec<String>, kept: bool) -> CmdResult<BatchResult> {
    blocking(move || with_free_line(&key, |ctx, g| Ok(BatchResult::of(ids.len(), sync::keep_snapshots(ctx, g, &ids, kept)?)))).await
}

#[tauri::command]
pub async fn deleted_snapshots(key: String) -> CmdResult<Vec<cloud::TrashedSnapshot>> {
    blocking(move || with_game(&key, sync::deleted_snapshots)).await
}

/// Returns whether the version was locked so retention keeps it.
#[tauri::command]
pub async fn restore_deleted_snapshot(key: String, id: String) -> CmdResult<bool> {
    blocking(move || with_free_line(&key, |ctx, g| sync::restore_deleted(ctx, g, &id))).await
}

#[tauri::command]
pub async fn purge_deleted_snapshot(key: String, id: String) -> CmdResult<()> {
    blocking(move || with_free_line(&key, |ctx, g| sync::purge_deleted(ctx, g, &id))).await
}

/// Save one version as a file to keep or to give to someone
/// (`share::export`): a zip of its files that says which game it is of and
/// nothing of this PC. `None` when no place was picked.
#[tauri::command]
pub async fn export_snapshot(key: String, id: String) -> CmdResult<Option<String>> {
    blocking(move || {
        let ctx = Ctx::load()?;
        // A game on this device, or one only the cloud has.
        let (name, ids) = match ctx.cfg.game(&key) {
            Some(g) => (g.name.clone(), savelib::ids(g)),
            None => {
                let cg = savelib::cached(&ctx.cfg).games.into_iter().find(|c| c.key == key);
                let cg = cg.ok_or_else(|| anyhow!(ludonimbus_core::tr!("找不到这个游戏", "This game wasn't found")))?;
                (cg.name.clone(), savelib::cloud_ids(&cg))
            }
        };
        let safe: String = name.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c }).collect();
        let Some(dest) = rfd::FileDialog::new()
            .set_title(ludonimbus_core::tr!("导出存档", "Export a save"))
            .set_file_name(format!("{}.{}", safe.trim(), share::EXT))
            .add_filter(ludonimbus_core::tr!("Ludonimbus 存档", "Ludonimbus save"), &[share::EXT])
            .save_file()
        else {
            return Ok(None);
        };
        share::export_as(&ctx, &key, &name, ids, &id, &dest)?;
        Ok(Some(dest.display().to_string()))
    })
    .await
}

/// Take in a save someone exported (a `.lnsave` file the user picks): it
/// goes beside the game's history, kept, and changes nothing until it is
/// made current. Returns its id; `None` when no file was picked.
#[tauri::command]
pub async fn import_shared_save(key: String) -> CmdResult<Option<String>> {
    blocking(move || {
        let Some(path) = rfd::FileDialog::new()
            .set_title(ludonimbus_core::tr!("导入存档", "Import a save"))
            .add_filter(ludonimbus_core::tr!("Ludonimbus 存档", "Ludonimbus save"), &[share::EXT])
            .pick_file()
        else {
            return Ok(None);
        };
        with_game(&key, |ctx, g| share::import(ctx, g, &path)).map(|m| Some(m.id))
    })
    .await
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct LocalFiles {
    files: Vec<snapshot::LocalFile>,
    roots: BTreeMap<String, String>,
    /// The game file an emulator game starts with (its disc image, ROM…), on this PC.
    game_file: Option<String>,
}

#[tauri::command]
pub async fn local_files(key: String) -> CmdResult<LocalFiles> {
    blocking(move || {
        let cfg = config::load()?;
        let g = cfg.require_game(&key)?;
        let (files, roots) = snapshot::scan_own(g)?;
        let used: std::collections::HashSet<&str> = files.iter().filter_map(|f| f.logical.split('/').next()).collect();
        let mut shown: BTreeMap<String, String> = BTreeMap::new();
        for (k, v) in &roots {
            if used.contains(k.as_str()) || k == "install" {
                shown.insert(k.clone(), v.display().to_string());
            }
        }
        let game_file = g
            .adapter
            .as_deref()
            .and_then(ludonimbus_core::adapters::find)
            .filter(|a| a.is_emulator())
            .and_then(|a| g.exe.as_deref().and_then(|exe| ludonimbus_core::emulators::identify_any(a, exe, &g.args)))
            .and_then(|eg| eg.source)
            .filter(|p| p.exists())
            .map(|p| p.display().to_string());
        Ok(LocalFiles { files, roots: shown, game_file })
    })
    .await
}

/// Open a web page in the browser or a folder in the file manager, or show
/// a file in its folder. Nothing else: a program or a script is shown, never
/// run, and names the system would look up (`calc`, `ms-settings:`) are refused.
#[tauri::command]
pub async fn open_path(path: String) -> CmdResult<()> {
    blocking(move || {
        if let Ok(url) = tauri::Url::parse(&path) {
            if matches!(url.scheme(), "http" | "https") {
                ludonimbus_core::hostopen::browser(url.as_str())?;
                return Ok(());
            }
        }
        let p = PathBuf::from(&path);
        if p.is_absolute() && p.is_dir() {
            ludonimbus_core::hostopen::open(&p)?;
        } else if p.is_absolute() && p.is_file() {
            opener::reveal(&p)?;
        } else {
            bail!(ludonimbus_core::tr!("找不到「{path}」", "Can't find {path}"));
        }
        Ok(())
    })
    .await
}

/// Open the folder with the game's saves (`saveplaces::to_open`).
#[tauri::command]
pub async fn open_save_folder(key: String) -> CmdResult<()> {
    blocking(move || {
        let cfg = config::load()?;
        match saveplaces::to_open(cfg.require_game(&key)?) {
            Some(dir) => ludonimbus_core::hostopen::open(&dir),
            None => bail!(ludonimbus_core::tr!("还没有找到存档文件夹", "No save folder found yet")),
        }
    })
    .await
}

/// The folders on this device the game's saves are in.
#[tauri::command]
pub async fn save_folders(key: String) -> CmdResult<SaveFolders> {
    blocking(move || Ok(saveplaces::folders(config::load()?.require_game(&key)?))).await
}

/// The folder `folder` in the place of `from`, one of `save_folders`; `null`:
/// beside what the game has. What the game had before, to take it back;
/// `null` when it is that folder already.
#[tauri::command]
pub async fn change_save_folder(key: String, from: Option<String>, folder: String) -> CmdResult<Option<PlacesBefore>> {
    blocking(move || saveplaces::change(&key, from.as_deref().map(Path::new), Path::new(&folder))).await
}

/// Back to the locations a rule or Ludusavi's database gives.
#[tauri::command]
pub async fn reset_save_folders(key: String) -> CmdResult<PlacesBefore> {
    blocking(move || saveplaces::reset(&key)).await
}

/// Take back `change_save_folder` or `reset_save_folders`.
#[tauri::command]
pub async fn put_back_save_folders(key: String, before: PlacesBefore) -> CmdResult<()> {
    blocking(move || saveplaces::put_back(&key, before)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use ludonimbus_core::config::{AppConfig, CloudConfig, GameEntry, StoreLink};
    use std::fs;

    fn change(f: impl FnOnce(&mut AppConfig)) {
        config::update(|c| {
            f(c);
            Ok(())
        })
        .unwrap();
    }

    /// The page goes through the list it made when 「全部同步」 was pressed.
    /// What is done with a game goes by the settings when it is its turn.
    #[test]
    fn a_game_of_sync_all_goes_by_the_settings_of_its_turn() {
        // A scratch data folder (the one the other tests of the app use),
        // never the real one.
        let home = std::env::temp_dir().join(format!("ludonimbus-app-test-{}", std::process::id()));
        std::env::set_var("LUDONIMBUS_HOME", &home);
        let at = home.join("sync-all-test");
        let _ = fs::remove_dir_all(&at);
        let folder = |name: &str| {
            fs::create_dir_all(at.join(name)).unwrap();
            CloudConfig::LocalFolder { path: at.join(name) }
        };
        let game = |key: &str, store: Option<StoreLink>| {
            let dir = at.join(key);
            fs::create_dir_all(dir.join("save")).unwrap();
            fs::write(dir.join("save").join("slot1.sav"), key).unwrap();
            let exe = dir.join("ludonimbus-test-game.exe");
            fs::write(&exe, b"exe").unwrap();
            GameEntry { key: key.into(), name: key.into(), exe: Some(exe), saves: vec!["{install}/save/**".into()], store, ..Default::default() }
        };
        change(|c| {
            c.cloud = folder("cloud");
            c.steam.root = Some(at.join("steam"));
            c.games = vec![game("own", None), game("steam", Some(StoreLink { appid: 4_000_000_001, ..Default::default() })), game("removed", None)];
        });
        let started = cloud::fingerprint(&config::load().unwrap().cloud);
        let upload = |key: &str| upload_one(key, Some(&started)).unwrap();
        let saves = |cloud: &str, key: &str| at.join(cloud).join("games").join(key).join("saves").exists();

        change(|c| {
            c.game_mut("own").unwrap().auto_sync = false;
            c.game_mut("steam").unwrap().auto_sync = false;
            c.games.retain(|g| g.key != "removed");
        });
        assert!(matches!(upload("own"), UploadResult::Done { outcome: Outcome::Uploaded { .. }, .. }));
        assert!(matches!(upload("steam"), UploadResult::LeftAlone));
        assert!(matches!(upload("removed"), UploadResult::LeftAlone));
        assert_eq!(["own", "steam", "removed"].map(|key| saves("cloud", key)), [true, false, false]);

        // The user changes a setting right before each time the settings are
        // asked about. Another name to show is no reason not to upload it.
        // With one that says where it goes nothing does, and the window is to
        // say so.
        let changing = |f: fn(&mut AppConfig)| sync::before_asking(move |_| change(f), || upload("own"));
        let played = |text: &str| fs::write(at.join("own").join("save").join("slot1.sav"), text).unwrap();
        let versions = || fs::read_dir(at.join("cloud/games/own/packs")).unwrap().count();
        played("played on");
        let renamed = changing(|c| {
            let g = c.game_mut("own").unwrap();
            g.title.get_or_insert("own".into());
            g.name.push('!');
        });
        assert!(matches!(renamed, UploadResult::Done { outcome: Outcome::Uploaded { .. }, .. }));
        assert_eq!(versions(), 2);
        played("and on");
        assert!(matches!(changing(|c| c.independent_saves = !c.independent_saves), UploadResult::KeptChanging));
        assert_eq!(versions(), 2);
        assert!(matches!(upload("own"), UploadResult::Done { outcome: Outcome::Uploaded { .. }, .. }));
        assert_eq!(versions(), 3);

        // Another cloud meanwhile: this one ends. What isn't for one cloud
        // (the window's own upload) goes on in the one there is.
        change(|c| c.cloud = folder("another"));
        assert!(matches!(upload("own"), UploadResult::Stopped { why } if !why.is_empty()));
        assert!(!saves("another", "own"));
        assert!(matches!(upload_one("own", None).unwrap(), UploadResult::Done { outcome: Outcome::Uploaded { .. }, .. }));
        assert!(saves("another", "own"));
        let _ = fs::remove_dir_all(&at);
    }
}
