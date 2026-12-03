//! Emulators as entries of their own ([`ludonimbus_core::emulibrary`]): add
//! one by picking its folder, see every game it knows, and manage its games
//! in one place.

use super::{blocking, CmdResult};
use crate::library::offer_exe;
use ludonimbus_core::emulibrary::{self, Added, EmuTitle, EmulatorEntry, EmulatorView, EntryPatch, Outside, Probe};
use ludonimbus_core::{config, logos};
use std::path::{Path, PathBuf};

/// The logo of the emulator `rule`: its program's, else the one last seen.
fn logo(rule: &str, exe: &Path) -> Option<String> {
    offer_exe(&exe.to_string_lossy());
    logos::of_program(rule, Some(exe)).and_then(|p| crate::art::logo_url(&p))
}

/// The emulators on this device, with their games in the library.
#[tauri::command]
pub async fn emulator_list() -> CmdResult<Vec<EmulatorView>> {
    blocking(|| {
        let mut list = emulibrary::views(&config::load()?);
        for v in &mut list {
            v.logo = logo(&v.entry.adapter, &v.entry.exe);
        }
        Ok(list)
    })
    .await
}

/// What a picked folder or program is: the emulator and every game it knows.
#[tauri::command]
pub async fn emulator_probe(path: String) -> CmdResult<Probe> {
    blocking(move || {
        let p = emulibrary::probe(Path::new(&path), &config::load()?, &Outside::here())?;
        offer_exe(&p.exe.to_string_lossy());
        Ok(p)
    })
    .await
}

/// Keep the emulator at `exe` and add the chosen games to the library.
#[tauri::command]
pub async fn emulator_add(exe: String, keys: Vec<String>) -> CmdResult<Added> {
    blocking(move || emulibrary::add(&PathBuf::from(exe), &keys, &Outside::here())).await
}

/// Every game an emulator entry knows, with the library games it already is.
#[tauri::command]
pub async fn emulator_titles(id: String) -> CmdResult<Vec<EmuTitle>> {
    blocking(move || {
        let cfg = config::load()?;
        let e = emulibrary::reconcile(&cfg)
            .into_iter()
            .find(|e| e.id == id)
            .ok_or_else(|| anyhow::anyhow!(ludonimbus_core::tr!("找不到这个模拟器", "Can't find this emulator")))?;
        let a = ludonimbus_core::adapters::find(&e.adapter).ok_or_else(|| anyhow::anyhow!("unknown emulator {}", e.adapter))?;
        Ok(emulibrary::titles(a, &e.exe, &e.install, &e.game_dirs, &e.ignored, &cfg, &Outside::here()))
    })
    .await
}

/// Change an emulator entry; a new program moves its games along.
#[tauri::command]
pub async fn emulator_update(id: String, patch: EntryPatch) -> CmdResult<EmulatorEntry> {
    blocking(move || emulibrary::update(&id, patch)).await
}

/// Stop keeping an emulator: its games leave the library, their saves stay.
#[tauri::command]
pub async fn emulator_remove(id: String) -> CmdResult<()> {
    blocking(move || emulibrary::remove(&id)).await
}
