//! Steam shortcuts that go through Ludonimbus already.
//!
//! A shortcut's launch options name the game it starts (`--game <key>`), and
//! Steam keeps them whatever happens to Ludonimbus's own settings. So when
//! those were lost, or Ludonimbus was installed anew, the shortcuts still say
//! which games were managed on this device:
//!
//! - One whose game the library doesn't have ([`orphans`]) is found by the
//!   scan as that game. Adding it keeps its key ([`crate::games::add_from_shortcut`]),
//!   so the shortcut starts it as before and nothing in Steam changes.
//! - A game of the library that doesn't know of its shortcut is linked to it
//!   again ([`relink`]).
//!
//! What the shortcut was before ([`before`]) is read from what was kept of
//! it: the copies of Steam's file made before each change, and the icon it
//! had before Ludonimbus gave it one.

use crate::adapters::Adapter;
use crate::config::{self, AppConfig, GameEntry, OriginalShortcut, SteamLink};
use crate::steam::{self, Shortcut};
use crate::{adapters, discover, paths, steamart, util, xbox};
use anyhow::Result;
use std::path::{Path, PathBuf};

/// A Steam shortcut that goes through Ludonimbus.
#[derive(Debug, Clone)]
pub struct Wrapped {
    /// The Steam account it is in.
    pub account: String,
    pub shortcut: Shortcut,
    /// The game it starts.
    pub key: String,
}

/// All of them, those of the account in use first.
pub fn all(cfg: &AppConfig) -> Vec<Wrapped> {
    let Some(root) = steam::root(cfg) else { return Vec::new() };
    let mut accounts: Vec<String> = steam::accounts(&root).into_iter().map(|a| a.id).collect();
    if let Some(def) = steam::default_account(cfg, &root) {
        accounts.retain(|a| *a != def);
        accounts.insert(0, def);
    }
    let mut out = Vec::new();
    for account in accounts {
        let Ok((_, list)) = steam::read_shortcuts(&root, &account) else { continue };
        for shortcut in list {
            if let Some(key) = shortcut.wrapped_key() {
                out.push(Wrapped { account: account.clone(), shortcut, key });
            }
        }
    }
    out
}

/// Those whose game the library doesn't have, each game once.
pub fn orphans(cfg: &AppConfig) -> Vec<Wrapped> {
    let mut seen = std::collections::HashSet::new();
    all(cfg).into_iter().filter(|w| cfg.game(&w.key).is_none() && seen.insert(w.key.clone())).collect()
}

/// What a shortcut was before it went through Ludonimbus.
#[derive(Debug, Clone, Default)]
pub struct Before {
    /// Its fields then. The program is empty when it isn't known any more.
    pub original: OriginalShortcut,
    /// Ludonimbus made the shortcut ("Add to Steam").
    pub created: bool,
}

/// What the shortcut `sc` of `account` was before.
pub fn before(account: &str, sc: &Shortcut) -> Before {
    let copies: Vec<Option<Shortcut>> = kept_copies(account).iter().rev().map(|c| c.iter().find(|s| s.appid == sc.appid).cloned()).collect();
    before_from(sc, &copies, steamart::icon_before(account, sc.appid))
}

/// [`before`] from the copies that were kept, the newest first (`None`: one
/// the shortcut isn't in), and the icon it had before Ludonimbus gave it one.
fn before_from(sc: &Shortcut, copies: &[Option<Shortcut>], icon: Option<String>) -> Before {
    // In the launch options (Linux): the rest of the shortcut is as it was.
    if let Some(w) = steam::parse_wrapped(&sc.launch_options) {
        let original = OriginalShortcut { exe: sc.exe.clone(), start_dir: sc.start_dir.clone(), launch_options: w.original, icon: sc.icon.clone() };
        return Before { original, created: false };
    }
    // As the user made it.
    if let Some(s) = copies.iter().flatten().find(|s| s.wrapped_key().is_none()) {
        let original = OriginalShortcut { exe: s.exe.clone(), start_dir: s.start_dir.clone(), launch_options: s.launch_options.clone(), icon: s.icon.clone() };
        return Before { original, created: false };
    }
    // One Ludonimbus made has the game's program as its icon until it gets an image.
    let icons = std::iter::once(sc.icon.clone()).chain(icon).chain(copies.iter().flatten().map(|s| s.icon.clone()));
    let exe = icons.into_iter().find(|i| is_game(Path::new(i))).unwrap_or_default();
    let original = OriginalShortcut { icon: exe.clone(), exe, start_dir: sc.start_dir.clone(), launch_options: String::new() };
    // It wasn't there, and then it was and went through Ludonimbus already:
    // one of the user's is in the copy made before it was changed.
    let created = copies.iter().rposition(Option::is_some).is_some_and(|oldest| oldest + 1 < copies.len());
    Before { original, created }
}

/// A program that is there and isn't Ludonimbus's own.
fn is_game(p: &Path) -> bool {
    p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) && p.is_file() && !discover::is_own_program(p)
}

/// The program a shortcut started: the one kept, else the one of `rule` in
/// the folder it starts in (what was kept is gone, or names an image).
pub fn program(b: &Before, rule: Option<&Adapter>) -> Option<PathBuf> {
    let kept = Path::new(&b.original.exe);
    if !b.original.exe.trim().is_empty() && kept.is_file() && !discover::is_own_program(kept) {
        return Some(kept.to_path_buf());
    }
    let dir = Path::new(&b.original.start_dir);
    if b.original.start_dir.trim().is_empty() || !dir.is_dir() {
        return None;
    }
    match rule {
        Some(a) => discover::programs_in(&[dir.to_path_buf()]).into_iter().find(|p| adapters::detect(p).is_some_and(|d| d.key == a.key)),
        // An Xbox app game: its launch helper.
        None => xbox::launch_helper(dir),
    }
}

/// Whether the shortcut `w` is one of `game`, as far as it is known what it
/// started: that game's program.
pub fn may_start(w: &Wrapped, game: &GameEntry) -> bool {
    // Steam starts the games it installed itself.
    if game.store.is_some() {
        return false;
    }
    let rule = game.adapter.as_deref().and_then(adapters::find);
    match (program(&before(&w.account, &w.shortcut), rule), &game.exe) {
        (Some(was), Some(exe)) => util::same_path(&was.to_string_lossy(), &exe.to_string_lossy()),
        _ => true,
    }
}

/// The copies of `account`'s shortcuts kept before Ludonimbus changed them,
/// oldest first.
fn kept_copies(account: &str) -> Vec<Vec<Shortcut>> {
    let prefix = format!("shortcuts-{account}-");
    let mut files: Vec<PathBuf> = std::fs::read_dir(paths::steam_backups_dir())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&prefix)))
        .collect();
    // Named by the time they were made.
    files.sort();
    files.iter().filter_map(|f| steam::shortcuts_in(f).ok()).collect()
}

/// Link the games of the library whose shortcut already goes through
/// Ludonimbus, and whose entry doesn't say so (added again after the settings
/// were lost, say): the game page then shows it, auto-sync can be turned off,
/// and "Add to Steam" doesn't make a second one. `only`: that game. A game
/// linked to a working shortcut, or that Steam installed, stays as it is.
/// Nothing in Steam is changed. Returns the keys linked.
pub fn relink(only: Option<&str>) -> Result<Vec<String>> {
    let cfg = config::load()?;
    let open = |key: &str| cfg.game(key).is_some_and(|g| g.store.is_none() && g.steam.as_ref().is_none_or(|l| !l.enabled) && only.is_none_or(|k| k == key));
    let mut links: Vec<(String, SteamLink)> = Vec::new();
    for w in all(&cfg) {
        if !open(&w.key) || links.iter().any(|(k, _)| *k == w.key) {
            continue;
        }
        let b = before(&w.account, &w.shortcut);
        links.push((w.key, SteamLink { account: w.account, appid: w.shortcut.appid, enabled: true, original: Some(b.original), created: b.created }));
    }
    if links.is_empty() {
        return Ok(Vec::new());
    }
    config::update(|cfg| {
        for (key, link) in &links {
            if let Some(g) = cfg.game_mut(key).filter(|g| g.steam.as_ref().is_none_or(|l| !l.enabled)) {
                g.steam = Some(link.clone());
            }
        }
        Ok(())
    })?;
    for (key, link) in &links {
        crate::logger::log("steam", format!("{key}: its Steam shortcut {} goes through Ludonimbus already; linked again", link.appid));
    }
    Ok(links.into_iter().map(|(k, _)| k).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shortcut(exe: &str, options: &str, icon: &str) -> Shortcut {
        Shortcut {
            appid: 7,
            name: "Game".into(),
            exe: exe.into(),
            start_dir: "dir".into(),
            icon: icon.into(),
            launch_options: options.into(),
            ..Default::default()
        }
    }

    const RUNNER: &str = "C:\\Apps\\Ludonimbus\\ludonimbus-run.exe";

    #[test]
    fn what_a_shortcut_was_is_read_from_the_copies() {
        let wrapped = shortcut(RUNNER, "--game g", "grid\\7_icon.png");
        // The newest copy without the wrapper: what the user had.
        let mine = shortcut("C:\\Games\\g\\g.exe", "-fast", "");
        let older = shortcut("C:\\Old\\g.exe", "", "");
        let b = before_from(&wrapped, &[Some(wrapped.clone()), Some(mine), Some(older), None], None);
        assert_eq!((b.original.exe.as_str(), b.original.launch_options.as_str(), b.created), ("C:\\Games\\g\\g.exe", "-fast", false));
        // Nothing kept: nothing known, and not Ludonimbus's to delete.
        let b = before_from(&wrapped, &[], None);
        assert_eq!((b.original.exe.as_str(), b.original.start_dir.as_str(), b.created), ("", "dir", false));
        // Nor when all the copies are from after it was changed.
        assert!(!before_from(&wrapped, &[Some(wrapped.clone())], None).created);
        assert!(!before_from(&wrapped, &[None], None).created);
    }

    #[test]
    fn a_shortcut_ludonimbus_made_has_its_program_as_its_icon() {
        let tmp = tempfile::tempdir().unwrap();
        let exe = tmp.path().join("Ryujinx.exe");
        std::fs::write(&exe, b"x").unwrap();
        let exe = exe.to_string_lossy().into_owned();
        let now = shortcut(RUNNER, "--game g", "grid\\7_icon.png");
        // Still in an older copy.
        let b = before_from(&now, &[Some(now.clone()), Some(shortcut(RUNNER, "--game g", &exe)), None], None);
        assert_eq!((b.original.exe.as_str(), b.created), (exe.as_str(), true));
        // Or noted when the image took its place.
        let b = before_from(&now, &[Some(now.clone()), None, None], Some(exe.clone()));
        assert_eq!((b.original.exe.as_str(), b.created), (exe.as_str(), true));
        assert_eq!(program(&b, None).unwrap().to_string_lossy(), exe);
        // Gone by now: only where it starts is known.
        let b = before_from(&now, &[Some(now.clone())], Some(format!("{exe}.gone.exe")));
        assert_eq!(b.original.exe, "");
        assert_eq!(program(&b, None), None);
    }

    #[test]
    fn the_rule_finds_the_program_in_the_folder_it_starts_in() {
        let tmp = tempfile::tempdir().unwrap();
        for f in ["LongshotLauncher.exe", "unins000.exe", "readme.txt"] {
            std::fs::write(tmp.path().join(f), b"x").unwrap();
        }
        let sc = Shortcut { start_dir: tmp.path().to_string_lossy().into_owned(), ..shortcut(RUNNER, "--game zelda-oot-longshot", "") };
        let b = before_from(&sc, &[], None);
        assert_eq!(program(&b, adapters::find("zelda-oot-longshot")).unwrap(), tmp.path().join("LongshotLauncher.exe"));
        assert_eq!(program(&b, adapters::find("ryujinx")), None);
        assert_eq!(program(&b, None), None);
    }

    #[test]
    fn in_the_launch_options_the_rest_is_as_it_was() {
        let sc = shortcut("/games/g/g.exe", "MANGOHUD=1 \"/home/deck/.config/Ludonimbus/bin/ludonimbus-run\" --game g -- %command% -fast", "");
        let b = before_from(&sc, &[], None);
        assert_eq!(b.original.exe, "/games/g/g.exe");
        assert_eq!(b.original.launch_options, "MANGOHUD=1 %command% -fast");
        assert!(!b.created);
    }
}
