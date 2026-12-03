//! Artwork chosen in Ludonimbus, in Steam too (docs/steam-plugin.md,
//! "Artwork in Steam").
//!
//! A game is in Steam as a non-Steam shortcut of one account, or as a game
//! Steam installed, for each account the library has it in ([`places`]).
//! Steam keeps custom artwork per account in `userdata/<account>/config/grid`
//! ([`steam::art_file`]: `<appid>p` portrait cover, `<appid>` wide capsule,
//! `<appid>_hero`, `<appid>_logo`; a shortcut by its 32-bit shortcut id, a
//! game Steam installed by its app id). Steam reads those files when it
//! starts, so a file written while it runs shows after a restart. A Steam
//! plugin that can ([`Caps::artwork`]) has Steam set the image right away
//! (`SteamClient.Apps.SetCustomArtworkForApp`), and Steam writes the file
//! itself. A shortcut's icon is the `icon` field of its entry in
//! `shortcuts.vdf`, which Steam overwrites while it runs: it changes through
//! the plugin (`SetShortcutIcon`, [`Caps::shortcut_icon`]) or with Steam
//! closed; the image goes into the grid folder as `<appid>_icon.<ext>`, as
//! "Add to Steam" puts it. Steam has no custom icon for its own games.
//!
//! Before Ludonimbus replaces an image Steam has that isn't one Ludonimbus
//! gave it, it keeps a copy in `steam-art/<account>/<appid>/` in the data
//! folder, so [`restore`] can put it back. `kept.json` there has, per kind,
//! the images Ludonimbus gave Steam (by hash: a file Steam has later that is
//! none of them was chosen in Steam, and becomes the one to put back) and
//! the file kept (none: Steam had no image of its own, and putting back
//! clears Ludonimbus's).

use crate::config::{AppConfig, GameEntry};
use crate::localapi::plugin::{self, Caps, Want};
use crate::{logger, paths, steam, util};
use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use ts_rs::TS;

fn log(msg: impl AsRef<str>) {
    logger::log("steamart", msg);
}

/// The kinds Steam takes as a game's custom artwork.
const ART_KINDS: [&str; 4] = ["cover", "wide", "hero", "logo"];
/// Largest image sent to Steam through a plugin (the largest the panel's
/// `GET /v1/games/{key}/art/{kind}` sends): a larger one goes into Steam's files.
const PLUGIN_MAX: u64 = 6 * 1024 * 1024;
/// How many of the images Ludonimbus gave Steam are remembered per kind.
const OURS_KEPT: usize = 8;
const KEPT_FILE: &str = "kept.json";

/// Steam's `ELibraryAssetType` of a kind of artwork, as
/// `SteamClient.Apps.SetCustomArtworkForApp(appId, base64, "png" | "jpg", assetType)`
/// and `ClearCustomArtworkForApp(appId, assetType)` take it: 0 capsule (the
/// portrait cover), 1 hero, 2 logo, 3 header (the wide capsule). The icon
/// has none (a shortcut's goes through `SetShortcutIcon`).
pub fn asset_type(kind: &str) -> Option<u32> {
    Some(match kind {
        "cover" => 0,
        "hero" => 1,
        "logo" => 2,
        "wide" => 3,
        _ => return None,
    })
}

/// Where a game is in Steam.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub account: String,
    pub appid: u32,
    /// A non-Steam shortcut (else a game Steam installed).
    pub shortcut: bool,
    /// A shortcut Ludonimbus created ("Add to Steam"): Steam had no artwork
    /// of its own for it, so there is nothing to put back.
    pub created: bool,
}

/// Where a game is in Steam: its shortcut, in the account it is in; the
/// game Steam installed, for the account of its library entry and the
/// accounts of any other entry the library has for the same game.
pub fn places(cfg: &AppConfig, g: &GameEntry) -> Vec<Place> {
    let mut out = Vec::new();
    if let Some(l) = &g.steam {
        out.push(Place { account: l.account.clone(), appid: l.appid, shortcut: true, created: l.created });
    }
    if let Some(s) = &g.store {
        let others = cfg.games.iter().filter_map(|o| o.store.as_ref()).filter(|o| o.appid == s.appid).map(|o| o.account.clone());
        for account in std::iter::once(s.account.clone()).chain(others) {
            if !out.iter().any(|p: &Place| !p.shortcut && p.account == account) {
                out.push(Place { account, appid: s.appid, shortcut: false, created: false });
            }
        }
    }
    out.retain(|p| p.appid != 0 && !p.account.is_empty() && p.account.chars().all(|c| c.is_ascii_digit()));
    out
}

/// How Steam took a change of artwork.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "SteamArtOutcome")]
pub struct Outcome {
    /// A Steam plugin set it: Steam shows it now.
    pub live: bool,
    /// Written to Steam's files while Steam runs (or may run: the Flatpak
    /// can't tell): Steam shows it after a restart.
    pub restart: bool,
    /// A shortcut's icon couldn't change: Steam runs and no plugin can
    /// change it. Nothing was changed.
    pub icon_waits: bool,
}

impl Outcome {
    fn and(self, o: Outcome) -> Outcome {
        Outcome { live: self.live || o.live, restart: self.restart || o.restart, icon_waits: self.icon_waits || o.icon_waits }
    }
}

/// Steam itself, live, for artwork: the Steam plugin connected to this
/// process ([`Live`]); tests have a fake.
pub trait ArtHands {
    /// What the plugins connected for the games of `account` can do.
    fn caps(&self, account: &str) -> Caps;
    /// Use `image` as the game's custom artwork of an asset type ([`asset_type`]).
    fn set_art(&self, account: &str, appid: u32, asset: u32, image: &Path) -> Result<()>;
    /// Clear the game's custom artwork of an asset type: Steam's own shows again.
    fn clear_art(&self, account: &str, appid: u32, asset: u32) -> Result<()>;
    /// Point a shortcut's icon at a file (`""`: Steam's default).
    fn set_icon(&self, account: &str, appid: u32, icon: &str) -> Result<()>;
}

/// Through the Steam plugin connected to this process, when one is and can
/// ([`plugin::connected_caps`]); Steam's files otherwise.
///
/// A plugin that didn't set artwork (it took the request and never
/// answered, or said it couldn't) isn't asked again for a while
/// ([`PLUGIN_ART_REST`]): every request waited for it before Steam's files
/// were written, so picking images one after another felt stuck.
pub struct Live;

/// How long artwork goes into Steam's files after a plugin failed to set it.
const PLUGIN_ART_REST: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// When a plugin last failed to set artwork.
static PLUGIN_ART_FAILED: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// The plugins may be asked for artwork now (none failed lately).
fn plugin_art_rested() -> bool {
    PLUGIN_ART_FAILED.lock().map(|f| f.is_none_or(|t| t.elapsed() > PLUGIN_ART_REST)).unwrap_or(true)
}

/// Remember how a plugin's artwork request went.
fn plugin_art_went(res: Result<()>) -> Result<()> {
    if let Ok(mut f) = PLUGIN_ART_FAILED.lock() {
        *f = res.is_err().then(std::time::Instant::now);
    }
    res
}

impl ArtHands for Live {
    fn caps(&self, account: &str) -> Caps {
        let caps = plugin::connected_caps(account).unwrap_or_default();
        if plugin_art_rested() {
            caps
        } else {
            Caps { artwork: false, shortcut_icon: false, ..caps }
        }
    }

    fn set_art(&self, account: &str, appid: u32, asset: u32, image: &Path) -> Result<()> {
        plugin_art_went(plugin::ask_art(account, appid, Want::Artwork { asset, image: image.to_path_buf() }))
    }

    fn clear_art(&self, account: &str, appid: u32, asset: u32) -> Result<()> {
        plugin_art_went(plugin::ask_art(account, appid, Want::ClearArtwork { asset }))
    }

    fn set_icon(&self, account: &str, appid: u32, icon: &str) -> Result<()> {
        plugin_art_went(plugin::ask_art(account, appid, Want::ShortcutIcon(icon.to_string())))
    }
}

// ---------------------------------------------------------------------------
// What Ludonimbus gave Steam, and Steam's own images from before

#[derive(Debug, Default, Serialize, Deserialize)]
struct Kept {
    #[serde(default)]
    kinds: BTreeMap<String, Entry>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Entry {
    /// Hashes of the images Ludonimbus gave Steam of this kind, newest last.
    ours: Vec<String>,
    /// Steam's own image from before Ludonimbus's, kept in this folder (its
    /// file name); `None`: Steam had none.
    original: Option<String>,
    /// The icon kind: the shortcut's `icon` field from before.
    #[serde(skip_serializing_if = "Option::is_none")]
    icon: Option<String>,
}

fn hash(p: &Path) -> Option<String> {
    std::fs::read(p).ok().map(|b| blake3::hash(&b).to_hex().to_string())
}

impl Entry {
    /// `file` is an image Ludonimbus gave Steam.
    fn is_ours(&self, file: Option<&Path>) -> bool {
        file.and_then(hash).is_some_and(|h| self.ours.contains(&h))
    }

    fn add_ours(&mut self, file: &Path) {
        if let Some(h) = hash(file) {
            self.ours.retain(|o| *o != h);
            self.ours.push(h);
            let extra = self.ours.len().saturating_sub(OURS_KEPT);
            self.ours.drain(..extra);
        }
    }
}

/// `steam-art/<account>/<appid>` in the data folder.
fn kept_dir(account: &str, appid: u32) -> PathBuf {
    paths::data_dir().join("steam-art").join(account).join(appid.to_string())
}

fn load(account: &str, appid: u32) -> Kept {
    std::fs::read(kept_dir(account, appid).join(KEPT_FILE)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save(account: &str, appid: u32, kept: &Kept) -> Result<()> {
    let dir = kept_dir(account, appid);
    if kept.kinds.is_empty() {
        let _ = std::fs::remove_dir_all(&dir);
        return Ok(());
    }
    util::atomic_write(&dir.join(KEPT_FILE), &serde_json::to_vec_pretty(kept)?)
}

/// The images of one kind kept in `dir` (`<kind>.<ext>`).
fn kept_files(dir: &Path, kind: &str) -> Vec<PathBuf> {
    ["png", "jpg", "webp"].iter().map(|e| dir.join(format!("{kind}.{e}"))).filter(|p| p.is_file()).collect()
}

/// The kept original of an entry, when its file is there.
fn original_file(dir: &Path, kind: &str, e: &Entry) -> Option<PathBuf> {
    let name = e.original.as_deref()?;
    let ok = name.split_once('.').is_some_and(|(k, ext)| k == kind && ["png", "jpg", "webp"].contains(&ext));
    ok.then(|| dir.join(name)).filter(|p| p.is_file())
}

/// Keep what Steam shows of `kind` (`current`, `None`: nothing of its own)
/// before Ludonimbus replaces it, unless it is an image Ludonimbus gave it:
/// a newer choice made in Steam replaces the one kept before.
fn keep_original(dir: &Path, e: &mut Entry, kind: &str, current: Option<&Path>) -> Result<()> {
    if e.is_ours(current) {
        return Ok(());
    }
    for old in kept_files(dir, kind) {
        let _ = std::fs::remove_file(old);
    }
    e.original = match current {
        Some(f) => {
            std::fs::create_dir_all(dir)?;
            let name = format!("{kind}.{}", steam::image_ext(f));
            std::fs::copy(f, dir.join(&name))
                .map_err(|err| anyhow!(crate::tr!("无法保留 Steam 原来的图片：{err}", "Couldn't keep Steam's own image: {err}")))?;
            Some(name)
        }
        None => None,
    };
    Ok(())
}

fn small_enough(f: &Path) -> bool {
    std::fs::metadata(f).is_ok_and(|m| m.len() <= PLUGIN_MAX)
}

/// Steam runs from this folder, or may (the Flatpak can't see Steam's
/// processes): what is written into its files now shows after a restart,
/// and `shortcuts.vdf` isn't changed.
fn steam_may_run(root: &Path) -> bool {
    paths::in_flatpak() || steam::running_in(root)
}

/// The shortcut's icon field points at an image Ludonimbus gave it.
fn icon_is_ours(root: &Path, p: &Place, field: &str, e: &Entry) -> bool {
    let grid = steam::art_file(root, &p.account, p.appid, "icon");
    grid.as_deref().is_some_and(|f| util::same_path(field, &f.to_string_lossy())) && e.is_ours(grid.as_deref())
}

// ---------------------------------------------------------------------------
// Changing it

/// Use `image` (Ludonimbus's own copy of it) as the game's artwork of one
/// kind in Steam too, wherever the game is there ([`places`]): through a
/// plugin that can, else in Steam's files (the shortcut's icon field only
/// with Steam closed). Nothing for a game not in Steam, an account Steam
/// doesn't have here, or the icon of a game Steam installed.
pub fn apply(cfg: &AppConfig, g: &GameEntry, kind: &str, image: &Path, hands: &dyn ArtHands) -> Result<Outcome> {
    let Some(root) = steam::root(cfg) else { return Ok(Outcome::default()) };
    let running = steam_may_run(&root);
    let mut out = Outcome::default();
    for p in places(cfg, g).iter().filter(|p| root.join("userdata").join(&p.account).is_dir()) {
        let o = if kind == "icon" {
            if !p.shortcut {
                continue;
            }
            apply_icon(&root, p, image, hands, running)?
        } else if asset_type(kind).is_some() {
            apply_art(&root, p, kind, image, hands, running)?
        } else {
            bail!(crate::tr!("未知的图片类型 {kind}", "Unknown image type {kind}"));
        };
        out = out.and(o);
    }
    Ok(out)
}

/// Give Steam `image` as the game's artwork of one kind (`None`: none of
/// Ludonimbus's, Steam's own shows): through a plugin that can, else in
/// Steam's files.
fn put(root: &Path, p: &Place, kind: &str, image: Option<&Path>, hands: &dyn ArtHands, running: bool) -> Result<Outcome> {
    let asset = asset_type(kind).ok_or_else(|| anyhow!(crate::tr!("未知的图片类型 {kind}", "Unknown image type {kind}")))?;
    if hands.caps(&p.account).artwork && image.is_none_or(small_enough) {
        // Steam writes (or removes) the file itself; the old one goes first,
        // so the new one is the only one there.
        steam::remove_art(root, &p.account, p.appid, kind);
        let done = match image {
            Some(f) => hands.set_art(&p.account, p.appid, asset, f),
            None => hands.clear_art(&p.account, p.appid, asset),
        };
        match done {
            Ok(()) => return Ok(Outcome { live: true, ..Outcome::default() }),
            Err(e) => log(format!("{}/{}: the Steam plugin didn't set the {kind}, writing Steam's files: {e:#}", p.account, p.appid)),
        }
    }
    match image {
        Some(f) => {
            steam::write_art(root, &p.account, p.appid, kind, f)?;
        }
        None => steam::remove_art(root, &p.account, p.appid, kind),
    }
    Ok(Outcome { restart: running, ..Outcome::default() })
}

fn apply_art(root: &Path, p: &Place, kind: &str, image: &Path, hands: &dyn ArtHands, running: bool) -> Result<Outcome> {
    let dir = kept_dir(&p.account, p.appid);
    let mut kept = load(&p.account, p.appid);
    let e = kept.kinds.entry(kind.to_string()).or_default();
    keep_original(&dir, e, kind, steam::art_file(root, &p.account, p.appid, kind).as_deref())?;
    let out = put(root, p, kind, Some(image), hands, running)?;
    e.add_ours(image);
    // What Steam has now: a plugin may have made a PNG of the image.
    if let Some(f) = steam::art_file(root, &p.account, p.appid, kind) {
        e.add_ours(&f);
    }
    save(&p.account, p.appid, &kept)?;
    Ok(out)
}

/// A shortcut's icon: the image goes into the grid folder, and the
/// shortcut's icon field points at it.
fn apply_icon(root: &Path, p: &Place, image: &Path, hands: &dyn ArtHands, running: bool) -> Result<Outcome> {
    let Some(sc) = steam::find_shortcut(root, &p.account, p.appid)? else { return Ok(Outcome::default()) };
    let dest = steam::art_path(root, &p.account, p.appid, "icon", image).ok_or_else(|| anyhow!("no icon path"))?;
    let by_plugin = hands.caps(&p.account).shortcut_icon;
    // Already pointing at the file to write: replacing the file is enough.
    let in_place = util::same_path(&sc.icon, &dest.to_string_lossy());
    if !by_plugin && running && !in_place {
        return Ok(Outcome { icon_waits: true, ..Outcome::default() });
    }
    let dir = kept_dir(&p.account, p.appid);
    let mut kept = load(&p.account, p.appid);
    let e = kept.kinds.entry("icon".to_string()).or_default();
    if !icon_is_ours(root, p, &sc.icon, e) {
        e.icon = Some(sc.icon.clone());
        // An `<appid>_icon` image of another program's (Steam ROM Manager
        // names its icons so) is kept like Steam's own images.
        keep_original(&dir, e, "icon", steam::art_file(root, &p.account, p.appid, "icon").as_deref())?;
    }
    let before = steam::art_files(root, &p.account, p.appid, "icon");
    std::fs::create_dir_all(steam::grid_dir(root, &p.account))?;
    util::copy_now(image, &dest).map_err(|err| anyhow!(crate::tr!("无法写入 {}：{err}", "Can't write {}: {err}", dest.display())))?;
    let mut out = Outcome::default();
    if by_plugin {
        match hands.set_icon(&p.account, p.appid, &dest.to_string_lossy()) {
            Ok(()) => out.live = true,
            Err(e) => log(format!("{}/{}: the Steam plugin didn't set the icon: {e:#}", p.account, p.appid)),
        }
    }
    if !out.live && !running {
        steam::set_shortcut_icon(root, &p.account, p.appid, &dest)?;
    } else if !out.live && !in_place {
        // The plugin couldn't, and Steam runs: as it was.
        if !before.contains(&dest) {
            let _ = std::fs::remove_file(&dest);
        }
        save(&p.account, p.appid, &kept)?;
        return Ok(Outcome { icon_waits: true, ..Outcome::default() });
    } else if !out.live {
        out.restart = true;
    }
    // An icon of another format left over: the shortcut points at the new one.
    for f in before.iter().filter(|f| **f != dest) {
        let _ = std::fs::remove_file(f);
    }
    e.add_ours(&dest);
    save(&p.account, p.appid, &kept)?;
    Ok(out)
}

// ---------------------------------------------------------------------------
// Putting Steam's own back

/// Put Steam's own image of one kind back wherever Ludonimbus replaced it
/// (where Steam had none, Ludonimbus's goes), and forget it. A kind
/// changed in Steam since is left as it is. Ludonimbus's own image of the
/// game stays.
pub fn restore(cfg: &AppConfig, g: &GameEntry, kind: &str, hands: &dyn ArtHands) -> Result<Outcome> {
    let Some(root) = steam::root(cfg) else { return Ok(Outcome::default()) };
    let running = steam_may_run(&root);
    let mut out = Outcome::default();
    for p in places(cfg, g).iter().filter(|p| root.join("userdata").join(&p.account).is_dir()) {
        let o = if kind == "icon" {
            if !p.shortcut {
                continue;
            }
            restore_icon(&root, p, hands, running)?
        } else {
            restore_art(&root, p, kind, hands, running)?
        };
        out = out.and(o);
    }
    Ok(out)
}

fn restore_art(root: &Path, p: &Place, kind: &str, hands: &dyn ArtHands, running: bool) -> Result<Outcome> {
    let dir = kept_dir(&p.account, p.appid);
    let mut kept = load(&p.account, p.appid);
    let Some(e) = kept.kinds.remove(kind) else { return Ok(Outcome::default()) };
    let mut out = Outcome::default();
    if e.is_ours(steam::art_file(root, &p.account, p.appid, kind).as_deref()) {
        out = put(root, p, kind, original_file(&dir, kind, &e).as_deref(), hands, running)?;
    }
    for f in kept_files(&dir, kind) {
        let _ = std::fs::remove_file(f);
    }
    save(&p.account, p.appid, &kept)?;
    Ok(out)
}

fn restore_icon(root: &Path, p: &Place, hands: &dyn ArtHands, running: bool) -> Result<Outcome> {
    let dir = kept_dir(&p.account, p.appid);
    let kept = load(&p.account, p.appid);
    let Some(e) = kept.kinds.get("icon").cloned() else { return Ok(Outcome::default()) };
    let forget = |mut kept: Kept| -> Result<()> {
        kept.kinds.remove("icon");
        for f in kept_files(&dir, "icon") {
            let _ = std::fs::remove_file(f);
        }
        save(&p.account, p.appid, &kept)
    };
    let sc = steam::find_shortcut(root, &p.account, p.appid)?;
    let Some(sc) = sc.filter(|sc| icon_is_ours(root, p, &sc.icon, &e)) else {
        // The shortcut is gone, or its icon was changed in Steam since.
        forget(kept)?;
        return Ok(Outcome::default());
    };
    let field = e.icon.clone().unwrap_or_default();
    // Where the kept image goes back: where the field pointed.
    let back = original_file(&dir, "icon", &e).and_then(|f| steam::art_path(root, &p.account, p.appid, "icon", &f).map(|to| (f, to)));
    let by_plugin = hands.caps(&p.account).shortcut_icon;
    // It goes back where the field points now: replacing the file is enough.
    let in_place = back.as_ref().is_some_and(|(_, to)| util::same_path(&sc.icon, &to.to_string_lossy()));
    if !by_plugin && running && !in_place {
        return Ok(Outcome { icon_waits: true, ..Outcome::default() });
    }
    let existed = back.as_ref().is_some_and(|(_, to)| to.is_file());
    if let Some((f, to)) = &back {
        util::copy_now(f, to)?;
    }
    let mut out = Outcome::default();
    if by_plugin {
        match hands.set_icon(&p.account, p.appid, &field) {
            Ok(()) => out.live = true,
            Err(err) => log(format!("{}/{}: the Steam plugin didn't put the icon back: {err:#}", p.account, p.appid)),
        }
    }
    if !out.live && !running {
        steam::set_shortcut_icon_field(root, &p.account, p.appid, &field)?;
    } else if !out.live && !in_place {
        if let Some((_, to)) = back.as_ref().filter(|_| !existed) {
            let _ = std::fs::remove_file(to);
        }
        return Ok(Outcome { icon_waits: true, ..Outcome::default() });
    } else if !out.live {
        out.restart = true;
    }
    let keep = back.map(|(_, to)| to);
    for f in steam::art_files(root, &p.account, p.appid, "icon") {
        if Some(&f) != keep.as_ref() && e.is_ours(Some(&f)) {
            let _ = std::fs::remove_file(f);
        }
    }
    forget(kept)?;
    Ok(out)
}

// ---------------------------------------------------------------------------
// For the app

/// The game and Steam, for the artwork picker.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "SteamArtState")]
pub struct State {
    /// The kinds of artwork that go into Steam for this game: none when it
    /// isn't in Steam here; the icon only for a shortcut.
    pub kinds: Vec<String>,
    /// The kinds whose image in Steam Ludonimbus replaced, where Steam's
    /// own can be put back ([`restore`]).
    pub restorable: Vec<String>,
}

/// The places of the game in the Steam at `root` ([`places`], of accounts
/// Steam has here).
fn here(root: &Path, cfg: &AppConfig, g: &GameEntry) -> Vec<Place> {
    places(cfg, g).into_iter().filter(|p| root.join("userdata").join(&p.account).is_dir()).collect()
}

fn kinds_of(places: &[Place]) -> Vec<String> {
    if places.is_empty() {
        return Vec::new();
    }
    let mut kinds: Vec<String> = ART_KINDS.iter().map(|k| k.to_string()).collect();
    if places.iter().any(|p| p.shortcut) {
        kinds.push("icon".into());
    }
    kinds
}

/// The kinds of artwork that go into Steam for this game ([`State::kinds`]).
pub fn kinds(cfg: &AppConfig, g: &GameEntry) -> Vec<String> {
    steam::root(cfg).map(|root| kinds_of(&here(&root, cfg, g))).unwrap_or_default()
}

/// A custom image Steam has of a game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Custom {
    pub file: PathBuf,
    pub modified: std::time::SystemTime,
    /// Ludonimbus gave it to Steam.
    pub ours: bool,
}

/// The newest custom image of `kind` Steam has of the game, wherever the
/// game is there (the icon: a shortcut's in the grid folder).
pub fn custom_image(cfg: &AppConfig, g: &GameEntry, kind: &str) -> Option<Custom> {
    let root = steam::root(cfg)?;
    here(&root, cfg, g)
        .iter()
        .filter(|p| kind != "icon" || p.shortcut)
        .filter_map(|p| {
            let file = steam::art_file(&root, &p.account, p.appid, kind)?;
            let modified = std::fs::metadata(&file).and_then(|m| m.modified()).ok()?;
            let ours = load(&p.account, p.appid).kinds.get(kind).is_some_and(|e| e.is_ours(Some(&file)));
            Some(Custom { file, modified, ours })
        })
        .max_by_key(|c| c.modified)
}

/// Steam has a custom image of `kind` of the game, wherever it is there
/// ([`custom_image`] without reading the images).
pub fn has_custom(cfg: &AppConfig, g: &GameEntry, kind: &str) -> bool {
    let Some(root) = steam::root(cfg) else { return false };
    here(&root, cfg, g).iter().filter(|p| kind != "icon" || p.shortcut).any(|p| steam::art_file(&root, &p.account, p.appid, kind).is_some())
}

/// The newest custom image of `kind` Steam has of the game that Ludonimbus
/// didn't give it: one chosen in Steam itself, with its file's time.
pub fn chosen_in_steam(cfg: &AppConfig, g: &GameEntry, kind: &str) -> Option<(PathBuf, std::time::SystemTime)> {
    custom_image(cfg, g, kind).filter(|c| !c.ours).map(|c| (c.file, c.modified))
}

/// The game is a shortcut Ludonimbus created, and Steam shows no custom
/// image of `kind` there: an automatic image may go in.
pub fn created_without(cfg: &AppConfig, g: &GameEntry, kind: &str) -> bool {
    let Some(root) = steam::root(cfg) else { return false };
    g.steam
        .as_ref()
        .is_some_and(|l| l.created && root.join("userdata").join(&l.account).is_dir() && steam::art_file(&root, &l.account, l.appid, kind).is_none())
}

pub fn state(cfg: &AppConfig, g: &GameEntry) -> State {
    let Some(root) = steam::root(cfg) else { return State::default() };
    let places = here(&root, cfg, g);
    let kinds = kinds_of(&places);
    if kinds.is_empty() {
        return State::default();
    }
    let mut restorable: Vec<String> = Vec::new();
    for p in &places {
        let kept = load(&p.account, p.appid);
        for (kind, e) in &kept.kinds {
            if (p.created && e.original.is_none()) || (kind == "icon" && !p.shortcut) || restorable.contains(kind) {
                continue;
            }
            let shows_ours = if kind == "icon" {
                steam::find_shortcut(&root, &p.account, p.appid).ok().flatten().is_some_and(|sc| icon_is_ours(&root, p, &sc.icon, e))
            } else {
                e.is_ours(steam::art_file(&root, &p.account, p.appid, kind).as_deref())
            };
            if shows_ours {
                restorable.push(kind.clone());
            }
        }
    }
    restorable.sort_by_key(|k| ["cover", "wide", "hero", "logo", "icon"].iter().position(|x| x == k));
    State { kinds, restorable }
}

/// Remember the artwork "Add to Steam" gave a new shortcut as Ludonimbus's
/// own: Steam had none of its own (`icon`: the icon field the shortcut
/// started with, for the icon).
pub fn created(account: &str, appid: u32, kind: &str, written: &Path, icon: Option<&str>) -> Result<()> {
    let mut kept = load(account, appid);
    let e = kept.kinds.entry(kind.to_string()).or_default();
    e.original = None;
    if kind == "icon" {
        e.icon = icon.map(str::to_string);
    }
    e.add_ours(written);
    save(account, appid, &kept)
}

/// The icon field a shortcut had before Ludonimbus gave it an image: the
/// game's program, for one Ludonimbus made.
pub fn icon_before(account: &str, appid: u32) -> Option<String> {
    load(account, appid).kinds.get("icon").and_then(|e| e.icon.clone()).filter(|i| !i.trim().is_empty())
}

/// Forget what was kept for a shortcut that is gone.
pub fn forget(account: &str, appid: u32) {
    if account.chars().all(|c| c.is_ascii_digit()) && !account.is_empty() {
        let _ = std::fs::remove_dir_all(kept_dir(account, appid));
    }
}

/// An image for a plugin to hand Steam: its bytes in base64, and what it is
/// (`image/png`, `image/jpeg`, `image/webp`; the plugin makes a PNG of
/// anything Steam doesn't take).
pub(crate) fn image_base64(path: &Path) -> Result<(String, &'static str)> {
    use base64::Engine;
    let bytes = std::fs::read(path)?;
    if bytes.len() as u64 > PLUGIN_MAX {
        bail!("image too large");
    }
    let mime = if bytes.starts_with(&[0xFF, 0xD8]) {
        "image/jpeg"
    } else if bytes.starts_with(b"\x89PNG") {
        "image/png"
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        "image/webp"
    } else {
        "application/octet-stream"
    };
    Ok((base64::engine::general_purpose::STANDARD.encode(bytes), mime))
}

/// Ludonimbus's own images for its Steam shortcut (`scripts/brand-assets.mjs`,
/// `steam-art/` in the app's resources), by the file names there.
const OWN_ART: [(&str, &str); 4] = [("cover", "portrait.png"), ("wide", "landscape.png"), ("hero", "hero.png"), ("logo", "logo.png")];

/// Give Ludonimbus's own shortcut (`appid` in `account`) its images from
/// `dir`: cover, wide, hero and logo into Steam's grid folder, and with
/// `icon` (Steam closed: it is a field of `shortcuts.vdf`) the icon, which
/// is copied there too, so it stays where an AppImage's resources don't.
pub fn own_shortcut_art(root: &Path, account: &str, appid: u32, dir: &Path, icon: bool) -> Result<()> {
    for (kind, file) in OWN_ART {
        let f = dir.join(file);
        if f.is_file() {
            steam::write_art(root, account, appid, kind, &f)?;
        }
    }
    let src = dir.join("icon.png");
    if icon && src.is_file() {
        let dest = steam::art_path(root, account, appid, "icon", &src).ok_or_else(|| anyhow!("no icon path"))?;
        std::fs::create_dir_all(steam::grid_dir(root, account))?;
        util::copy_now(&src, &dest)?;
        steam::set_shortcut_icon(root, account, appid, &dest)?;
    }
    Ok(())
}

/// An image just written for a shortcut Steam has open: the Steam plugin
/// shows it now (the icon is set through it too). Best effort: the file is
/// in the grid folder for Steam's next start either way.
pub fn show_live(account: &str, appid: u32, kind: &str, file: &Path) {
    use crate::localapi::plugin::{ask_art, Want};
    let done = if kind == "icon" {
        ask_art(account, appid, Want::ShortcutIcon(file.to_string_lossy().into_owned()))
    } else if let Some(asset) = asset_type(kind) {
        ask_art(account, appid, Want::Artwork { asset, image: file.to_path_buf() })
    } else {
        return;
    };
    if let Err(e) = done {
        log(format!("{account}/{appid}: the Steam plugin didn't show the {kind}: {e:#}"));
    }
}

/// [`own_shortcut_art`] while Steam runs: the files into the grid folder,
/// shown and the icon set through the Steam plugin.
pub fn own_shortcut_art_live(root: &Path, account: &str, appid: u32, dir: &Path) -> Result<()> {
    own_shortcut_art(root, account, appid, dir, false)?;
    for (kind, _) in OWN_ART {
        if let Some(f) = steam::art_file(root, account, appid, kind) {
            show_live(account, appid, kind, &f);
        }
    }
    let src = dir.join("icon.png");
    if src.is_file() {
        let dest = steam::art_path(root, account, appid, "icon", &src).ok_or_else(|| anyhow!("no icon path"))?;
        util::copy_now(&src, &dest)?;
        show_live(account, appid, "icon", &dest);
    }
    Ok(())
}

/// Ludonimbus's shortcut has none of its images yet (added by an older
/// version): its cover is missing.
pub fn own_art_missing(root: &Path, account: &str, appid: u32) -> bool {
    steam::art_file(root, account, appid, "cover").is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ludonimbus_gets_its_own_steam_images() {
        let tmp = tempfile::tempdir().unwrap();
        let (root, art) = (tmp.path().join("Steam"), tmp.path().join("steam-art"));
        std::fs::create_dir_all(&art).unwrap();
        for f in ["portrait.png", "landscape.png", "hero.png", "logo.png", "icon.png"] {
            std::fs::write(art.join(f), b"\x89PNG\r\n\x1a\n").unwrap();
        }
        assert!(own_art_missing(&root, "42", 3_000_000_001));
        own_shortcut_art(&root, "42", 3_000_000_001, &art, false).unwrap();
        assert!(!own_art_missing(&root, "42", 3_000_000_001));
        for kind in ["cover", "wide", "hero", "logo"] {
            assert!(steam::art_file(&root, "42", 3_000_000_001, kind).is_some(), "{kind}");
        }
        assert!(steam::art_file(&root, "42", 3_000_000_001, "icon").is_none(), "the icon waits for Steam to be closed");
    }
    use crate::config::{SteamLink, StoreLink};

    #[test]
    fn asset_types_are_steams() {
        // ELibraryAssetType: Capsule, Hero, Logo, Header, Icon.
        assert_eq!(["cover", "hero", "logo", "wide"].map(asset_type), [Some(0), Some(1), Some(2), Some(3)]);
        assert_eq!(asset_type("icon"), None);
        assert_eq!(asset_type("poster"), None);
    }

    #[test]
    fn places_of_a_game() {
        let store = |key: &str, account: &str, appid: u32| GameEntry {
            key: key.into(),
            store: Some(StoreLink { account: account.into(), appid, ..Default::default() }),
            ..Default::default()
        };
        let shortcut = GameEntry {
            key: "sc".into(),
            steam: Some(SteamLink { account: "111".into(), appid: 0x8000_1234, created: true, ..Default::default() }),
            ..Default::default()
        };
        let cfg = AppConfig {
            games: vec![store("hk", "111", 367520), store("hk-2", "222", 367520), store("other", "333", 413150), shortcut.clone()],
            ..AppConfig::default()
        };
        let at = |g: &GameEntry| places(&cfg, g).into_iter().map(|p| (p.account, p.appid, p.shortcut, p.created)).collect::<Vec<_>>();
        // A game Steam installed: every account the library has it in.
        assert_eq!(at(&cfg.games[0]), [("111".into(), 367520, false, false), ("222".into(), 367520, false, false)]);
        assert_eq!(at(&cfg.games[1]), [("222".into(), 367520, false, false), ("111".into(), 367520, false, false)]);
        assert_eq!(at(&cfg.games[2]), [("333".into(), 413150, false, false)]);
        // A shortcut: its account, its 32-bit shortcut id.
        assert_eq!(at(&shortcut), [("111".into(), 0x8000_1234, true, true)]);
        // Not in Steam.
        assert!(at(&GameEntry { key: "x".into(), ..Default::default() }).is_empty());
    }

    /// A plugin that can do `caps` and does it (`ok`) or says it couldn't.
    struct Fake {
        caps: Caps,
        ok: bool,
    }

    impl Fake {
        fn answer(&self) -> Result<()> {
            if self.ok {
                Ok(())
            } else {
                bail!("Steam said no")
            }
        }
    }

    impl ArtHands for Fake {
        fn caps(&self, _: &str) -> Caps {
            self.caps
        }
        fn set_art(&self, _: &str, _: u32, _: u32, _: &Path) -> Result<()> {
            self.answer()
        }
        fn clear_art(&self, _: &str, _: u32, _: u32) -> Result<()> {
            self.answer()
        }
        fn set_icon(&self, _: &str, _: u32, _: &str) -> Result<()> {
            self.answer()
        }
    }

    /// While Steam runs and no plugin can: artwork goes into the files (shown
    /// after a restart); a shortcut's icon field isn't touched, so its icon
    /// changes only where it already points at the file to write.
    #[test]
    fn while_steam_runs() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", tmp.path().join("home"));
        let root = tmp.path().join("Steam");
        std::fs::create_dir_all(root.join("userdata").join("1").join("config")).unwrap();
        let exe = tmp.path().join("game.exe").to_string_lossy().into_owned();
        let sc = steam::NewShortcut { name: "G".into(), exe: exe.clone(), start_dir: String::new(), launch_options: String::new(), icon: exe.clone() };
        let appid = steam::add_shortcut(&root, "1", &sc).unwrap();
        let p = Place { account: "1".into(), appid, shortcut: true, created: false };
        let image = |name: &str| {
            let f = tmp.path().join(format!("{name}.png"));
            std::fs::write(&f, format!("image {name}")).unwrap();
            f
        };
        let field = || steam::find_shortcut(&root, "1", appid).unwrap().unwrap().icon;
        let none = Fake { caps: Caps::default(), ok: true };
        let failing = Fake { caps: Caps { artwork: true, shortcut_icon: true, ..Caps::default() }, ok: false };
        let (restart, waits) = (Outcome { restart: true, ..Outcome::default() }, Outcome { icon_waits: true, ..Outcome::default() });

        assert_eq!(apply_art(&root, &p, "cover", &image("cover"), &none, true).unwrap(), restart);
        assert!(steam::art_file(&root, "1", appid, "cover").is_some());
        // The icon: the field points at the program, and nothing can change it now.
        assert_eq!(apply_icon(&root, &p, &image("icon"), &none, true).unwrap(), waits);
        assert!(steam::art_file(&root, "1", appid, "icon").is_none());
        assert_eq!(field(), exe);
        // A plugin that couldn't: as it was.
        assert_eq!(apply_icon(&root, &p, &image("icon"), &failing, true).unwrap(), waits);
        assert!(steam::art_file(&root, "1", appid, "icon").is_none());
        assert_eq!(field(), exe);
        // Steam closed: the field moves. Running again, an icon of the same
        // format replaces the file the field points at.
        assert_eq!(apply_icon(&root, &p, &image("icon"), &none, false).unwrap(), Outcome::default());
        let dest = steam::art_file(&root, "1", appid, "icon").unwrap();
        assert_eq!(field(), dest.to_string_lossy());
        assert_eq!(apply_icon(&root, &p, &image("icon2"), &none, true).unwrap(), restart);
        assert_eq!(std::fs::read(&dest).unwrap(), std::fs::read(image("icon2")).unwrap());
        // Putting the icon back needs Steam closed, or a plugin.
        assert_eq!(restore_icon(&root, &p, &none, true).unwrap(), waits);
        assert_eq!(field(), dest.to_string_lossy());
        assert_eq!(restore_icon(&root, &p, &none, false).unwrap(), Outcome::default());
        assert_eq!(field(), exe);
        assert!(!dest.exists());
        // A plugin that couldn't clear the cover: the files instead.
        assert_eq!(restore_art(&root, &p, "cover", &failing, true).unwrap(), restart);
        assert!(steam::art_file(&root, "1", appid, "cover").is_none());
    }

    #[test]
    fn images_for_the_plugin() {
        let tmp = tempfile::tempdir().unwrap();
        let mime = |bytes: &[u8]| {
            let f = tmp.path().join("x");
            std::fs::write(&f, bytes).unwrap();
            image_base64(&f).unwrap().1
        };
        assert_eq!(mime(b"\x89PNG\r\n\x1a\n"), "image/png");
        assert_eq!(mime(b"\xFF\xD8\xFF\xE0"), "image/jpeg");
        assert_eq!(mime(b"RIFF\0\0\0\0WEBPVP8 "), "image/webp");
        assert_eq!(mime(b"GIF89a"), "application/octet-stream");
        let (data, _) = image_base64(&{
            let f = tmp.path().join("y");
            std::fs::write(&f, b"abc").unwrap();
            f
        })
        .unwrap();
        assert_eq!(data, "YWJj");
    }

    #[test]
    fn ours_are_remembered_newest_last() {
        let tmp = tempfile::tempdir().unwrap();
        let mut e = Entry::default();
        for i in 0..12 {
            let f = tmp.path().join(format!("{i}.png"));
            std::fs::write(&f, format!("image {i}")).unwrap();
            e.add_ours(&f);
        }
        assert_eq!(e.ours.len(), OURS_KEPT);
        assert!(e.is_ours(Some(&tmp.path().join("11.png"))));
        assert!(!e.is_ours(Some(&tmp.path().join("0.png"))));
        assert!(!e.is_ours(None));
    }
}
