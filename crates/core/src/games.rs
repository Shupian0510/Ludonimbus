//! Library operations shared by the CLI, the Steam wrapper and the app.

use crate::adapters::{self, Adapter};
use crate::cloud::CloudGame;
use crate::config::{self, AppConfig, GameEntry, OriginalShortcut, SteamLink};
use crate::discover::Found;
use crate::emulators::{self, EmuGame};
use crate::steamcloud::CloudBack;
use crate::{localart, ludusavi, paths, savelib, spec, steam, util, wrapped};
use anyhow::{anyhow, bail, Result};
use serde::Serialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use ts_rs::TS;

pub fn slugify(name: &str) -> String {
    let mut s = String::new();
    let mut dash = false;
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            s.push(c.to_ascii_lowercase());
            dash = false;
        } else if !dash && !s.is_empty() {
            s.push('-');
            dash = true;
        }
    }
    let s = s.trim_matches('-').to_string();
    if s.is_empty() {
        format!("game-{}", &ulid::Ulid::new().to_string().to_lowercase()[..8])
    } else {
        s
    }
}

/// A key for `game`, which is being added: `base`, else `base-2`…: none
/// the library has, none under which the cloud keeps another game or
/// another version of this one (Cemu's, when this is Ryujinx's), whose
/// history its saves would go into, and none a Steam shortcut still starts
/// another program by ([`wrapped`]). The key the cloud keeps this very
/// version under is fine: it continues there.
pub fn free_key(cfg: &AppConfig, base: &str, game: &GameEntry) -> String {
    let cached = savelib::cached(cfg);
    let orphans = wrapped::orphans(cfg);
    let free = |k: &String| {
        cfg.game(k).is_none()
            && cached.games.iter().find(|c| c.key == *k).is_none_or(|c| savelib::is_version(&cached, c, game))
            && orphans.iter().find(|w| w.key == *k).is_none_or(|w| wrapped::may_start(w, game))
    };
    std::iter::once(base.to_string()).chain((2..).map(|i| format!("{base}-{i}"))).find(free).expect("infinite iterator")
}

/// Names that Steam stored broken (e.g. U+FFFD from a bad encoding).
pub fn looks_corrupted(name: &str) -> bool {
    name.contains('\u{FFFD}') || name.trim().is_empty()
}

/// What the built-in rules know about a game started by an exe.
#[derive(Debug, Clone)]
pub struct Recognized {
    pub adapter: &'static Adapter,
    /// What `{install}` stands for when it isn't the exe's folder.
    pub install: Option<PathBuf>,
    /// Started through RecompLauncher.
    pub via_recomplauncher: bool,
    /// The game an emulator starts, when it could be identified.
    pub game: Option<EmuGame>,
}

impl Recognized {
    /// "Dolphin（RMGE01）", "Dolphin（整个模拟器的存档）", or the game's name.
    pub fn label(&self) -> String {
        adapters::label(self.adapter, self.game.as_ref())
    }

    /// Save patterns for the library entry: one emulator game's saves, or
    /// empty for the rule's own.
    pub fn saves(&self) -> Vec<String> {
        self.game.as_ref().map(|g| g.saves(self.adapter)).unwrap_or_default()
    }

    /// A name when the shortcut has none: for emulator games the name the
    /// emulator knows, else the disc / ROM name; else the rule's game name.
    pub fn default_name(&self) -> String {
        match &self.game {
            Some(g) if self.adapter.is_emulator() => g
                .name
                .clone()
                .or_else(|| g.source.as_deref().and_then(Path::file_stem).map(|s| s.to_string_lossy().into_owned()))
                .unwrap_or_else(|| g.id.clone()),
            _ => self.adapter.name.clone(),
        }
    }
}

/// Recognise a game from its exe and launch options. `forced` is a rule the
/// caller already chose (e.g. from the cloud). A Switch game added in one
/// emulator follows the emulator this exe is ([`Adapter::shares_game_saves`]).
pub fn recognize(exe: &Path, args: &str, forced: Option<&str>) -> Option<Recognized> {
    let detected = adapters::detect_with(exe, args);
    let (adapter, detected) = match forced.and_then(adapters::find) {
        Some(a) => match detected {
            Some(d) if d.adapter.key != a.key && a.shares_game_saves(d.adapter) => (d.adapter, Some(d)),
            d => (a, d.filter(|d| d.adapter.key == a.key)),
        },
        None => {
            let d = detected?;
            (d.adapter, Some(d))
        }
    };
    Some(Recognized {
        adapter,
        install: detected.as_ref().and_then(|d| d.install.clone()),
        via_recomplauncher: detected.is_some_and(|d| d.via_recomplauncher),
        game: emulators::identify(adapter, exe, args),
    })
}

/// Library entries of one emulator must not sync the same files twice: the
/// whole emulator (empty `saves`) or games one by one, each game once.
pub(crate) fn check_emulator_overlap(cfg: &AppConfig, adapter: &Adapter, saves: &[String]) -> Result<()> {
    if !adapter.is_emulator() {
        return Ok(());
    }
    let same: Vec<&GameEntry> = cfg.games.iter().filter(|g| g.adapter.as_deref() == Some(adapter.key.as_str())).collect();
    if let Some(g) = same.iter().find(|g| g.saves.is_empty()) {
        bail!(crate::tr!(
            "{} 里所有游戏的存档已经由「{}」一起同步了，不需要再添加",
            "The saves of every game in {} are already synced together by \"{}\"; no need to add this one",
            adapter.name,
            g.name
        ));
    }
    if saves.is_empty() && !same.is_empty() {
        let names: Vec<String> = same.iter().take(3).map(|g| g.name.clone()).collect();
        let more = same.len() > 3;
        if crate::i18n::is_en() {
            let more = if more { " and others" } else { "" };
            bail!(
                "{}{more} already sync on their own; syncing all of {} as well would duplicate them. Remove them first to sync the whole emulator",
                names.join(", "),
                adapter.name
            );
        }
        let names: String = names.iter().map(|n| format!("「{n}」")).collect();
        let more = if more { "等游戏" } else { "" };
        bail!("{names}{more}已经单独同步了，再同步整个 {} 会重复。要整体同步，请先移除它们", adapter.name);
    }
    if let Some(g) = same.iter().find(|g| g.saves == saves) {
        bail!(crate::tr!("这个游戏的存档已经由「{}」同步了", "This game's saves are already synced by \"{}\"", g.name));
    }
    // The same Switch game added in another emulator syncs the same saves.
    if !saves.is_empty() {
        let twin = cfg
            .games
            .iter()
            .find(|g| g.saves == saves && g.adapter.as_deref().and_then(adapters::find).is_some_and(|b| b.key != adapter.key && b.shares_game_saves(adapter)));
        if let Some(g) = twin {
            bail!(crate::tr!("这个游戏的存档已经由「{}」同步了", "This game's saves are already synced by \"{}\"", g.name));
        }
    }
    Ok(())
}

/// Saves only in a Switch game's own roots (`{nxsave-<id>}`,
/// `{nxdevice-<id>}`) with no emulator rule: the game's saves on a Switch
/// (uploaded by Ludonimbus for Switch).
pub fn switch_console(saves: &[String]) -> bool {
    !saves.is_empty() && saves.iter().all(|s| crate::spec::split_pattern(s).ok().and_then(|(root, _)| crate::switch::parse_root(&root)).is_some())
}

/// The Switch title id a game's saves are for (`{nxsave-<id>}/…`).
pub fn switch_title(saves: &[String]) -> Option<u64> {
    saves.iter().find_map(|s| crate::spec::split_pattern(s).ok().and_then(|(root, _)| crate::switch::parse_root(&root))).map(|(_, title)| title)
}

/// A Switch game just added on this device that the cloud already has
/// under another key, added on another device in the same emulator (or on
/// the Switch itself, for the Switch's saves): take over that key so both
/// sync the same saves. Returns the new key. Only for a game that hasn't
/// synced yet. Another emulator's is another version of the game
/// (docs/archive/plan-positioning.md, section 3): it stays apart, on the same
/// card.
pub fn adopt_cloud_key(key: &str, cloud: &[CloudGame]) -> Result<Option<String>> {
    let cfg = config::load()?;
    let Some(game) = cfg.game(key) else { return Ok(None) };
    let Some(title) = switch_title(&game.saves) else { return Ok(None) };
    let same_kind = |c: &CloudGame| c.adapter.as_deref().map(str::to_lowercase) == game.adapter.as_deref().map(str::to_lowercase);
    let Some(cg) = cloud.iter().find(|c| c.key != key && cfg.game(&c.key).is_none() && switch_title(&c.saves) == Some(title) && same_kind(c)) else {
        return Ok(None);
    };
    config::update(|cfg| {
        if cfg.game(&cg.key).is_some() {
            return Ok(None);
        }
        let Some(e) = cfg.games.iter_mut().find(|e| e.key == key) else { return Ok(None) };
        e.key = cg.key.clone();
        if e.source.is_none() {
            e.source = cg.source.clone();
        }
        Ok(Some(cg.key.clone()))
    })
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutCandidate {
    pub account: String,
    pub appid: u32,
    pub name: String,
    pub name_corrupted: bool,
    pub suggested_name: String,
    pub exe: String,
    pub start_dir: String,
    pub launch_options: String,
    pub adapter: Option<String>,
    pub adapter_name: Option<String>,
    /// One emulator game's saves (empty: the rule's own, or no rule).
    pub saves: Vec<String>,
    pub added_key: Option<String>,
    pub wrapped_key: Option<String>,
}

pub fn shortcut_candidates(cfg: &AppConfig, account: &str) -> Result<Vec<ShortcutCandidate>> {
    let root = steam::root(cfg).ok_or_else(|| anyhow!(crate::tr!("没有找到 Steam", "Steam not found")))?;
    let (_, list) = steam::read_shortcuts(&root, account)?;
    Ok(list
        .into_iter()
        .map(|s| {
            let rec = recognize(Path::new(&s.exe), &s.launch_options, None);
            let linked = cfg.games.iter().find(|g| g.steam.as_ref().is_some_and(|l| l.appid == s.appid && l.account == account)).map(|g| g.key.clone());
            // Or it starts a game of the library that doesn't know of it.
            let added_key = linked.or_else(|| s.wrapped_key().filter(|k| cfg.game(k).is_some()));
            let corrupted = looks_corrupted(&s.name);
            let suggested = match (corrupted, &rec) {
                (true, Some(r)) => r.default_name(),
                (true, None) => {
                    Path::new(&s.exe).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| crate::tr!("未命名游戏", "Untitled game"))
                }
                (false, _) => s.name.clone(),
            };
            ShortcutCandidate {
                account: account.to_string(),
                appid: s.appid,
                name_corrupted: corrupted,
                suggested_name: suggested,
                wrapped_key: s.wrapped_key(),
                exe: s.exe,
                start_dir: s.start_dir,
                launch_options: s.launch_options,
                adapter: rec.as_ref().map(|r| r.adapter.key.clone()),
                adapter_name: rec.as_ref().map(Recognized::label),
                saves: rec.as_ref().map(Recognized::saves).unwrap_or_default(),
                added_key,
                name: s.name,
            }
        })
        .collect())
}

#[derive(Debug, Clone, Default)]
pub struct NewGame {
    pub name: Option<String>,
    pub adapter: Option<String>,
    pub saves: Vec<String>,
    /// Reuse the key of a game that already exists in the cloud.
    pub key: Option<String>,
    /// Find saves through Ludusavi's database.
    pub ludusavi_title: Option<String>,
    /// A shortcut that goes through Ludonimbus already ([`wrapped`]): its
    /// program and launch options, where what it had isn't known any more.
    pub exe: Option<PathBuf>,
    pub args: String,
}

/// Add a game from a Steam shortcut. One that goes through Ludonimbus
/// already, for a game the library doesn't have (the settings were lost,
/// Ludonimbus was installed anew), is added under the key it starts: the
/// shortcut goes on working, and nothing in Steam is changed.
pub fn add_from_shortcut(account: &str, appid: u32, opts: NewGame) -> Result<GameEntry> {
    add_from_shortcut_entry(account, appid, opts).map(added)
}

/// [`add_from_shortcut`] without what follows it ([`added`]).
fn add_from_shortcut_entry(account: &str, appid: u32, opts: NewGame) -> Result<GameEntry> {
    let cfg = config::load()?;
    let root = steam::root(&cfg).ok_or_else(|| anyhow!(crate::tr!("没有找到 Steam", "Steam not found")))?;
    let mut sc =
        steam::find_shortcut(&root, account, appid)?.ok_or_else(|| anyhow!(crate::tr!("找不到这个 Steam 快捷方式", "This Steam shortcut wasn't found")))?;
    let managed = sc.wrapped_key();
    let mut link = SteamLink { account: account.to_string(), appid, enabled: false, original: None, created: false };
    let exe = match &managed {
        None => Some(PathBuf::from(&sc.exe)),
        Some(key) => {
            if let Some(g) = cfg.game(key) {
                bail!(crate::tr!("「{}」已经添加过了", "\"{}\" is already added", g.name));
            }
            if opts.key.as_ref().is_some_and(|k| k != key) {
                bail!(crate::tr!("这个快捷方式启动的是 Ludonimbus 的另一个游戏（{key}）", "This shortcut starts another game of Ludonimbus ({key})"));
            }
            // As it was before: what it starts, how, and where.
            let before = wrapped::before(account, &sc);
            let exe = wrapped::program(&before, opts.adapter.as_deref().and_then(adapters::find)).or_else(|| opts.exe.clone());
            let options = before.original.launch_options.clone();
            sc.launch_options = if options.trim().is_empty() { opts.args.clone() } else { options };
            sc.start_dir = before.original.start_dir.clone();
            (link.enabled, link.created, link.original) = (true, before.created, Some(before.original));
            exe
        }
    };
    refuse_own_program(exe.as_deref())?;
    let rec = exe.as_deref().and_then(|e| recognize(e, &sc.launch_options, opts.adapter.as_deref()));
    // The recognized rule is the chosen one, or a Switch emulator standing in for it.
    let adapter_key = rec.as_ref().map(|r| r.adapter.key.clone()).or_else(|| opts.adapter.clone());
    let adapter = adapter_key.as_deref().and_then(adapters::find);
    // Saves the rule works out (one emulator game) unless the user chose.
    let from_rule = opts.saves.is_empty();
    let saves = if from_rule { rec.as_ref().map(Recognized::saves).unwrap_or_default() } else { opts.saves.clone() };
    if adapter.is_none() && saves.is_empty() && opts.ludusavi_title.is_none() {
        bail!(crate::tr!(
            "无法自动识别这个游戏的存档位置，请手动指定存档文件夹",
            "Couldn't find this game's save location automatically. Choose the save folder yourself"
        ));
    }
    let name = opts
        .name
        .filter(|n| !n.trim().is_empty())
        .or_else(|| (!looks_corrupted(&sc.name)).then(|| sc.name.clone()))
        .or_else(|| rec.as_ref().map(Recognized::default_name))
        .unwrap_or_else(|| crate::tr!("未命名游戏", "Untitled game"));
    let install = rec.as_ref().filter(|_| from_rule).and_then(|r| r.install.clone());
    let via_launcher = rec.as_ref().is_some_and(|r| r.via_recomplauncher);
    let work_dir = (!sc.start_dir.trim().is_empty()).then(|| PathBuf::from(&sc.start_dir));
    config::update(|cfg| {
        if let Some(g) = cfg.games.iter().find(|g| g.steam.as_ref().is_some_and(|l| l.appid == appid && l.account == account)) {
            bail!(crate::tr!("「{}」已经添加过了", "\"{}\" is already added", g.name));
        }
        if let Some(a) = adapter {
            check_emulator_overlap(cfg, a, &saves)?;
        }
        refuse_program_twice(cfg, exe.as_deref(), &sc.launch_options, adapter, "")?;
        let mut entry = GameEntry {
            name,
            adapter: adapter_key.clone(),
            exe: exe.clone(),
            args: sc.launch_options.clone(),
            work_dir,
            install: install.clone(),
            saves: saves.clone(),
            ludusavi_title: if adapter.is_none() && saves.is_empty() { opts.ludusavi_title.clone() } else { None },
            // RecompLauncher may stay open after the game: upload when the game exits.
            upload_on_game_exit: via_launcher.then_some(true),
            steam: Some(link.clone()),
            auto_sync: true,
            ..Default::default()
        };
        // An emulator rule is shared by many games: name the entry after the game.
        let base = adapter.filter(|a| !a.is_emulator()).map(|a| a.key.clone()).unwrap_or_else(|| slugify(&entry.name));
        entry.key = managed.clone().or_else(|| opts.key.clone()).unwrap_or_else(|| free_key(cfg, &base, &entry));
        if cfg.game(&entry.key).is_some() {
            bail!(crate::tr!("本机已经有一个 id 为 {} 的游戏", "This PC already has a game with id {}", entry.key));
        }
        cfg.games.push(entry.clone());
        Ok(entry)
    })
}

/// The game of the library that starts with this very program already: the
/// same program with the same launch options is the same version of the same
/// game. An emulator starts many games, and so does a launcher with other
/// launch options. `key`: the game asking, which isn't meant.
pub fn with_program<'a>(cfg: &'a AppConfig, exe: &Path, args: &str, adapter: Option<&Adapter>, key: &str) -> Option<&'a GameEntry> {
    let emulator = |a: Option<&Adapter>| a.is_some_and(Adapter::is_emulator);
    if emulator(adapter) {
        return None;
    }
    cfg.games
        .iter()
        .filter(|g| g.key != key && !emulator(g.adapter.as_deref().and_then(adapters::find)))
        .find(|g| g.args.trim() == args.trim() && g.exe.as_deref().is_some_and(|e| util::same_path(&e.to_string_lossy(), &exe.to_string_lossy())))
}

/// Fails when a game of the library has the program already
/// ([`with_program`]): as two games its saves would be taken for two
/// versions', each uploaded as the other's.
fn refuse_program_twice(cfg: &AppConfig, exe: Option<&Path>, args: &str, adapter: Option<&Adapter>, key: &str) -> Result<()> {
    if let Some(g) = exe.and_then(|e| with_program(cfg, e, args, adapter, key)) {
        bail!(crate::tr!("游戏库里的「{}」用的就是这个程序", "\"{}\" in the library uses this very program", g.name));
    }
    Ok(())
}

/// Add a game that is not in Steam (or linked later). On Linux a Windows
/// program one Steam shortcut starts is added with it ([`proton_shortcut`]).
pub fn add_custom(name: &str, exe: Option<PathBuf>, saves: Vec<String>, ludusavi_title: Option<String>, key: Option<String>) -> Result<GameEntry> {
    if let Some((account, appid)) = exe.as_deref().filter(|_| key.is_none()).and_then(proton_shortcut) {
        let name = Some(name.to_string());
        return add_from_shortcut(&account, appid, NewGame { name, saves, ludusavi_title, ..Default::default() });
    }
    add_custom_with(name, exe, "", None, saves, ludusavi_title, key)
}

/// [`add_custom`] for a game started with launch options (`args`), which
/// can tell which game an emulator starts. `rule` is a built-in rule the
/// caller already knows applies (e.g. from RecompLauncher's catalog id).
pub fn add_custom_with(
    name: &str,
    exe: Option<PathBuf>,
    args: &str,
    rule: Option<&str>,
    saves: Vec<String>,
    ludusavi_title: Option<String>,
    key: Option<String>,
) -> Result<GameEntry> {
    let exe = exe.map(crate::xbox::launchable);
    refuse_own_program(exe.as_deref())?;
    // The user's saves replace the rule (and are relative to the exe folder).
    let rec = exe.as_deref().and_then(|e| recognize(e, args, rule)).filter(|_| saves.is_empty());
    let saves = if saves.is_empty() { rec.as_ref().map(Recognized::saves).unwrap_or_default() } else { saves };
    if saves.is_empty() && ludusavi_title.is_none() && rec.is_none() {
        bail!(crate::tr!("请至少指定一个存档位置", "Choose at least one save location"));
    }
    // No name typed: the game's title in Ludusavi's database, the rule's, or its program's.
    let name = match name.trim() {
        "" => ludusavi_title
            .clone()
            .or_else(|| rec.as_ref().map(Recognized::default_name))
            .or_else(|| exe.as_deref().and_then(Path::file_stem).map(|s| s.to_string_lossy().into_owned()))
            .unwrap_or_else(|| crate::tr!("未命名游戏", "Untitled game")),
        n => n.to_string(),
    };
    let name = name.as_str();
    config::update(|cfg| {
        if let Some(r) = &rec {
            check_emulator_overlap(cfg, r.adapter, &saves)?;
        }
        refuse_program_twice(cfg, exe.as_deref(), args, rec.as_ref().map(|r| r.adapter), "")?;
        let mut entry = GameEntry {
            name: name.to_string(),
            adapter: rec.as_ref().map(|r| r.adapter.key.clone()),
            exe,
            args: args.to_string(),
            install: rec.as_ref().and_then(|r| r.install.clone()),
            saves,
            ludusavi_title,
            upload_on_game_exit: rec.as_ref().is_some_and(|r| r.via_recomplauncher).then_some(true),
            auto_sync: true,
            ..Default::default()
        };
        entry.key = match key {
            Some(k) if cfg.game(&k).is_none() => k,
            Some(k) => bail!(crate::tr!("本机已经有一个 id 为 {k} 的游戏", "This PC already has a game with id {k}")),
            None => free_key(cfg, &slugify(name), &entry),
        };
        cfg.games.push(entry.clone());
        Ok(entry)
    })
    .map(added)
}

/// Ludonimbus's own programs are never added as a game (Steam lists the
/// app once the handheld screen is added to it).
fn refuse_own_program(exe: Option<&Path>) -> Result<()> {
    if exe.is_some_and(crate::discover::is_own_program) {
        bail!(crate::tr!("这是 Ludonimbus 自己，不是游戏", "This is Ludonimbus itself, not a game"));
    }
    Ok(())
}

/// A library entry that points at Ludonimbus itself (added from a scan
/// before such entries were left out): hidden from the library, kept in the
/// configuration until the user removes it.
pub fn is_ludonimbus(g: &GameEntry) -> bool {
    g.exe.as_deref().is_some_and(crate::discover::is_own_program)
}

/// Save patterns in a Switch's own folders (`{nxsave-…}`, `{nxdevice-…}`):
/// the console's, which only an emulator hosts on a PC.
fn switch_saves(saves: &[String]) -> bool {
    !saves.is_empty() && saves.iter().all(|s| s.starts_with("{nxsave") || s.starts_with("{nxdevice"))
}

/// Games 1.0's release candidates could leave behind: a Switch console's
/// save line added without an emulator (the first-run guide offered the
/// Switch's own line of a game an emulator here syncs already). On a PC its
/// saves have nowhere to go, and the emulator's game has the same ones.
fn hostless_switch_games(cfg: &AppConfig) -> Vec<String> {
    let hosted = |g: &GameEntry| g.adapter.as_deref().and_then(adapters::find).is_some_and(|a| a.is_emulator() && a.game_id.as_deref() == Some("switch"));
    cfg.games
        .iter()
        .filter(|g| g.adapter.is_none() && switch_saves(&g.saves))
        .filter(|g| cfg.games.iter().any(|o| o.key != g.key && hosted(o) && o.saves.iter().any(|s| g.saves.contains(s))))
        .map(|g| g.key.clone())
        .collect()
}

/// Forget the games of [`hostless_switch_games`] (no file on this device or
/// in the cloud is touched: they had none here, the emulator's game syncs
/// them). The keys forgotten.
pub fn drop_hostless_switch_games() -> Result<Vec<String>> {
    let dead = hostless_switch_games(&config::load()?);
    for key in &dead {
        remove(key)?;
    }
    Ok(dead)
}

/// Recreate a game known to the cloud on this device.
pub fn add_from_cloud(cg: &CloudGame, account: Option<&str>, appid: Option<u32>, exe: Option<PathBuf>) -> Result<GameEntry> {
    if let (Some(account), Some(appid)) = (account, appid) {
        return add_cloud_shortcut(cg, account, appid, NewGame::default()).map(added);
    }
    add_from_cloud_entry(cg, exe).map(added)
}

/// [`add_from_cloud`] with the program `exe` (`None`: its saves alone),
/// without what follows it ([`added`]).
pub(crate) fn add_from_cloud_entry(cg: &CloudGame, exe: Option<PathBuf>) -> Result<GameEntry> {
    // Another version of the game, with the same save files.
    if let Some((exe, a)) = exe.as_deref().and_then(|e| Some((e, adapters::detect(e)?))).filter(|(_, a)| alike(cg, a)) {
        let f = Found { name: cg.name.clone(), exe: Some(exe.to_string_lossy().into_owned()), adapter: Some(a.key.clone()), ..Default::default() };
        return add_found(&f, FoundChoice::default());
    }
    // The Switch's own card, and one of its emulators: the game as it is there.
    let emulator = exe.as_deref().and_then(adapters::detect).filter(|a| a.is_emulator() && a.game_id.as_deref() == Some("switch"));
    if let (Some(exe), Some(a), true) = (&exe, emulator, on_console(cg)) {
        let probe = GameEntry { adapter: Some(a.key.clone()), saves: cg.saves.clone(), exe: Some(exe.clone()), ..Default::default() };
        let args = crate::emulibrary::game_file(&config::load()?, &probe, exe, &crate::emulibrary::Outside::here()).map(|(_, args)| args);
        let f = Found { adapter: probe.adapter, saves: probe.saves, args: args.unwrap_or_default(), ..Default::default() };
        let g = add_emulator_game(&f, cg.name.clone(), Some(exe.clone()))?;
        return update_game(&g.key, |e| {
            e.record = Some(cg.key.clone());
            Ok(())
        });
    }
    insert_from_cloud(cg, exe, "", None)
}

/// Whether the program of rule `a` is another version of the cloud's game
/// `cg` that keeps the very same files: the recompilation of a Switch game
/// ([`crosssaves`](crate::crosssaves)). It is added as the version it is, with
/// its own rule and save folder, not as `cg` with another program; its first
/// sync then joins the line `cg`'s saves are on ([`crate::join::auto`]).
fn alike(cg: &CloudGame, a: &Adapter) -> bool {
    !a.is_emulator() && savelib::format_of(&savelib::entry_of(cg)).alike.contains(&a.key)
}

/// A card of a Switch's own saves (Ludonimbus for Switch): on a PC they are
/// an emulator's.
fn on_console(cg: &CloudGame) -> bool {
    cg.adapter.is_none() && switch_saves(&cg.saves)
}

/// [`add_from_cloud`] with the game of this device the scan found it to be
/// ([`Found`]): its program, how it is started and its Steam shortcut come
/// along. Where nothing is shared with the cloud's version but the saves
/// (the Switch's own card, played here in an emulator), the game gets a key
/// of its own and continues that card. Save locations from Ludusavi's
/// database aren't worked out yet ([`refresh_ludusavi_saves`]).
pub fn add_from_cloud_as(cg: &CloudGame, f: &Found) -> Result<GameEntry> {
    // A game Steam installed: Steam's own, under the key its saves have in the cloud.
    if let Some(appid) = f.store_appid {
        let cfg = config::load()?;
        let (_, account) = crate::steamcloud::steam_account(&cfg)?;
        let choice = FoundChoice { name: cg.name.clone(), ludusavi_title: cg.ludusavi_title.clone(), ..Default::default() };
        let g = crate::steamcloud::add_as(&cfg, &account, appid, choice, f.steam_cloud, Some(&cg.key))?;
        return update_game(&g.key, |e| {
            copy_choices(e, cg);
            Ok(())
        });
    }
    if f.adapter.as_deref().and_then(adapters::find).is_some_and(|a| alike(cg, a)) {
        return add_found(f, FoundChoice { name: cg.name.clone(), ..Default::default() });
    }
    let console = on_console(cg);
    let exe = f.exe.as_ref().map(PathBuf::from);
    let g = match (&f.steam_account, f.steam_appid) {
        (Some(account), Some(appid)) => {
            let opts = NewGame { exe: exe.clone(), args: f.args.clone(), ..Default::default() };
            if console {
                let opts = NewGame { name: Some(f.name.clone()), adapter: f.adapter.clone(), saves: f.saves.clone(), ..opts };
                add_from_shortcut_entry(account, appid, opts)?
            } else {
                add_cloud_shortcut(cg, account, appid, opts)?
            }
        }
        _ if console => add_emulator_game(f, f.name.clone(), exe.clone())?,
        _ => insert_from_cloud(cg, exe.clone(), &f.args, f.adapter.as_deref())?,
    };
    let exe_dir = exe.as_deref().and_then(Path::parent).map(Path::to_path_buf);
    let install = f.install.as_ref().map(PathBuf::from).filter(|i| i.is_dir() && Some(i) != exe_dir.as_ref());
    update_game(&g.key, |e| {
        if e.install.is_none() && f.steam_appid.is_none() {
            e.install = install.clone();
        }
        if e.installed_by.is_none() {
            e.installed_by = installed_by(f);
        }
        if console {
            // Its saves go on on the Switch's card.
            e.record = Some(cg.key.clone());
        }
        Ok(())
    })
}

/// The save locations of the cloud's game `cg` this device takes over.
/// Save locations belong to the device that wrote them: one in the user's
/// own folders or on a drive (`{home}`, `{documents}`, `{drive-…}`…) is
/// taken over only where this device has that folder too. Those that go by
/// the game's folder or a rule's (`{install}`, an emulator's) say where the
/// game keeps its saves on every device, and stay. With none of its own
/// left, the game goes by its rule or Ludusavi's database, and the game
/// page asks where its saves are when nothing says ([`crate::placement`]).
fn saves_here(cg: &CloudGame) -> Vec<String> {
    let (kept, left): (Vec<String>, Vec<String>) = cg.saves.iter().cloned().partition(|p| on_this_device(p));
    if !left.is_empty() {
        crate::logger::log("sync", format!("{}: left out save locations of another device: {left:?}", cg.key));
    }
    spec::tidy_saves(kept)
}

/// Whether the save location `pattern` of another device is one here: any
/// that goes by the game's or a rule's folder, and one in the user's own
/// folders or on a drive when this device has that folder.
fn on_this_device(pattern: &str) -> bool {
    let Ok((root, rest)) = spec::split_pattern(pattern) else { return true };
    let drive = root.strip_prefix("drive-").is_some_and(|l| l.len() == 1);
    let users = ["home", "appdata", "localappdata", "documents", "xdgconfig", "xdgdata"];
    if !drive && root != "abs" && !users.contains(&root.as_str()) {
        return true;
    }
    // A drive letter is a Windows device's; `abs` a Linux or macOS one's.
    if (drive && !cfg!(windows)) || (root == "abs" && cfg!(windows)) {
        return false;
    }
    let Some(base) = spec::resolve_root_name(&root, &spec::builtin_roots(None)) else { return false };
    rest.split('/').filter(|c| !c.is_empty()).take_while(|c| !c.contains(['*', '?', '[', '{'])).fold(base, |p, c| p.join(c)).is_dir()
}

/// The cloud's game `cg` as the Steam shortcut `appid`.
fn add_cloud_shortcut(cg: &CloudGame, account: &str, appid: u32, opts: NewGame) -> Result<GameEntry> {
    let opts = NewGame {
        name: Some(cg.name.clone()),
        adapter: cg.adapter.clone(),
        saves: saves_here(cg),
        key: Some(cg.key.clone()),
        ludusavi_title: cg.ludusavi_title.clone(),
        ..opts
    };
    let g = add_from_shortcut_entry(account, appid, opts)?;
    update_game(&g.key, |e| {
        copy_choices(e, cg);
        e.exclude = cg.exclude.clone();
        e.wait_for = cg.wait_for.clone();
        e.roots = cg.roots.clone();
        e.ludusavi_title = cg.ludusavi_title.clone();
        Ok(())
    })
}

/// What the user chose for the cloud's game `cg`, taken over: its group, its
/// "same game" link, the name it is matched by, its playtime corrections.
fn copy_choices(e: &mut GameEntry, cg: &CloudGame) {
    e.source = cg.source.clone();
    e.game = cg.game.clone();
    e.title = cg.title.clone();
    e.playtime_fix = cg.playtime_fix.clone();
}

/// The cloud's game `cg` with the program `exe`, started with `args`.
fn insert_from_cloud(cg: &CloudGame, exe: Option<PathBuf>, args: &str, rule: Option<&str>) -> Result<GameEntry> {
    let exe = exe.map(crate::xbox::launchable);
    refuse_own_program(exe.as_deref())?;
    let forced = cg.adapter.as_deref().or(rule);
    let saves = saves_here(cg);
    config::update(|cfg| {
        if cfg.game(&cg.key).is_some() {
            bail!(crate::tr!("本机已经添加过「{}」", "\"{}\" is already added on this PC", cg.name));
        }
        let rec = exe
            .as_deref()
            .filter(|_| saves.is_empty() || cg.adapter.as_deref().and_then(adapters::find).is_some_and(Adapter::is_emulator))
            .and_then(|e| recognize(e, args, forced));
        // A Switch game from another emulator uses the one picked here.
        let adapter = rec.as_ref().map(|r| r.adapter.key.clone()).or_else(|| cg.adapter.clone());
        if let Some(a) = adapter.as_deref().and_then(adapters::find) {
            check_emulator_overlap(cfg, a, &cg.saves)?;
        } else if switch_saves(&cg.saves) {
            // A Switch console's saves: a PC keeps them in an emulator's NAND, so without one they'd have nowhere to go.
            bail!(crate::tr!(
                "「{}」是 Switch 上的存档：这台电脑上要用 Ryujinx、Eden 等模拟器，或者存档和 Switch 一样的重编译版来玩。点「选择程序…」选它，或者先在「添加游戏」里加上它",
                "\"{}\" is a Switch's save: on this PC it is played in an emulator such as Ryujinx or Eden, or in a recompilation with the same saves as the Switch. Choose that with Choose program…, or add it under Add game first",
                cg.name
            ));
        }
        refuse_program_twice(cfg, exe.as_deref(), args, adapter.as_deref().and_then(adapters::find), &cg.key)?;
        let mut entry = savelib::entry_of(cg);
        entry.saves = saves.clone();
        entry.adapter = adapter;
        entry.install = rec.and_then(|r| r.install);
        entry.exe = exe.clone();
        entry.args = if exe.is_some() { args.to_string() } else { String::new() };
        cfg.games.push(entry.clone());
        Ok(entry)
    })
}

/// What kind of program a game runs on, for the library's source badges
/// and groups.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq, TS)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind {
    /// An emulator rule: many games share it.
    Emulator,
    /// A rule for one game: recompilations, ports, fan remakes.
    Recomp,
    /// A PC game whose saves Ludusavi's database knows.
    Pc,
    /// An Xbox app (Game Pass) game, started through `gamelaunchhelper.exe`.
    Xbox,
    /// The game's saves on a console itself (Ludonimbus for Switch).
    Console,
    /// Added by hand with its own save folders.
    Custom,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "GameSource")]
pub struct Source {
    pub kind: SourceKind,
    /// The emulator (`Dolphin`); `None` for the other kinds, whose group
    /// name the interface supplies.
    pub name: Option<String>,
    /// The rule's platform in the interface language
    /// (`GameCube / Wii 模拟器`, `Longshot（原生重制）`).
    pub detail: Option<String>,
    /// The group the user chose instead (see [`GameEntry::source`]).
    pub label: Option<String>,
    /// The logo of the program it runs on, as an image URL: filled in by the
    /// app from [`crate::logos::for_game`].
    pub logo: Option<String>,
}

/// Where a game comes from, worked out from its save rule and program.
pub fn source(g: &GameEntry) -> Source {
    let adapter = g.adapter.as_deref().and_then(adapters::find);
    let (kind, name, detail) = match adapter {
        Some(a) if a.is_emulator() => (SourceKind::Emulator, Some(a.name.clone()), a.platform_label()),
        Some(a) => (SourceKind::Recomp, None, a.platform_label()),
        None if switch_console(&g.saves) => (SourceKind::Console, Some("Switch".to_string()), None),
        None if g.exe.as_deref().is_some_and(|e| crate::xbox::is_launch_helper(e) || crate::xbox::content_dir(e).is_some()) => (SourceKind::Xbox, None, None),
        None if g.ludusavi_title.is_some() => (SourceKind::Pc, None, None),
        None => (SourceKind::Custom, None, None),
    };
    let label = g.source.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    Source { kind, name, detail, label, logo: None }
}

/// The game itself is on this device: its program is here and so is the
/// game file its launch arguments name (an emulator's disc or cartridge
/// image). Otherwise the library shows only its saves (left behind by an
/// uninstall, or on a drive that isn't plugged in).
pub fn playable(g: &GameEntry) -> bool {
    let Some(exe) = &g.exe else { return false };
    if !exe.is_file() {
        return false;
    }
    missing_files(&g.args).is_empty()
}

pub fn update_game(key: &str, f: impl FnOnce(&mut GameEntry) -> Result<()>) -> Result<GameEntry> {
    config::update(|cfg| {
        let g = cfg.game_mut(key).ok_or_else(|| anyhow!(crate::tr!("找不到游戏 {key}", "Game {key} not found")))?;
        f(g)?;
        Ok(g.clone())
    })
}

/// The save locations from Ludusavi's database of a game whose saves
/// Ludusavi finds ([`GameEntry::ludusavi_saves`]), for a restore to go by:
/// the ones kept with the game, worked out again (and kept, when the game
/// is in the library) once what they come from changed. That is Ludusavi's
/// version or database, the title, or the game's folders on this device.
/// `Err` says why there are none.
pub fn ludusavi_saves(game: &GameEntry) -> std::result::Result<Vec<String>, String> {
    let Some(title) = game.ludusavi_title.as_deref() else { return Err("it has no title in Ludusavi's database".into()) };
    let kept = |why: String| if game.ludusavi_saves.is_empty() { Err(why) } else { Ok(game.ludusavi_saves.clone()) };
    let Some(manifest) = ludusavi::manifest_stamp() else { return kept("Ludusavi's database isn't on this device yet".into()) };
    let places = match places_of(game, ludusavi::stores()) {
        Ok(p) => p,
        Err(e) => return kept(format!("its folders on this device aren't known ({e:#})")),
    };
    let stamp = ludusavi::saves_stamp(&manifest, title, &places);
    let patterns = match game.ludusavi_from.as_deref() == Some(stamp.as_str()) {
        true => game.ludusavi_saves.clone(),
        false => {
            let files = ludusavi::game_files(&HashSet::from([title.to_string()]));
            let found = derive(game, title, files.get(title), &places);
            // A restore may be of a copy of the entry changed for it.
            let listed = config::load().is_ok_and(|c| c.game(&game.key).is_some_and(|g| g.ludusavi_title == game.ludusavi_title));
            if listed {
                if let Err(e) = keep(vec![(game.key.clone(), title.to_string(), found.clone(), stamp)]) {
                    crate::logger::log("sync", format!("{}: the save locations from Ludusavi's database were not kept: {e:#}", game.key));
                }
            }
            found.unwrap_or_else(|| game.ludusavi_saves.clone())
        }
    };
    match patterns.is_empty() {
        true => Err(format!("Ludusavi's database has no save locations of \"{title}\" for this device")),
        false => Ok(patterns),
    }
}

/// Work out and keep the save locations from Ludusavi's database
/// ([`ludusavi_saves`]) of the games whose saves Ludusavi finds that don't
/// have them yet, or whose came from something that changed since; `only`:
/// of that game. Reads the database once. Says how many changed.
pub fn refresh_ludusavi_saves(only: Option<&str>) -> Result<usize> {
    let cfg = config::load()?;
    let wanted: Vec<&GameEntry> = cfg.games.iter().filter(|g| g.ludusavi_title.is_some() && only.is_none_or(|k| g.key == k)).collect();
    if wanted.is_empty() {
        return Ok(0);
    }
    let Some(manifest) = ludusavi::manifest_stamp() else { return Ok(0) };
    let stores = ludusavi::stores();
    let mut todo = Vec::new();
    for g in wanted {
        let title = g.ludusavi_title.clone().unwrap_or_default();
        match places_of(g, stores.clone()) {
            Ok(places) => {
                let stamp = ludusavi::saves_stamp(&manifest, &title, &places);
                if g.ludusavi_from.as_deref() != Some(stamp.as_str()) {
                    todo.push((g, title, places, stamp));
                }
            }
            Err(e) => crate::logger::log("sync", format!("{}: no save locations from Ludusavi's database: its folders aren't known ({e:#})", g.key)),
        }
    }
    if todo.is_empty() {
        return Ok(0);
    }
    let files = ludusavi::game_files(&todo.iter().map(|(_, title, _, _)| title.clone()).collect());
    keep(todo.into_iter().map(|(g, title, places, stamp)| (g.key.clone(), title.clone(), derive(g, &title, files.get(&title), &places), stamp)).collect())
}

/// What follows adding a game, none of which undoes it when it fails: its
/// save locations from Ludusavi's database ([`refresh_ludusavi_saves`]), and
/// the Steam shortcut that goes through Ludonimbus for it already
/// ([`wrapped::relink`]).
pub(crate) fn added(entry: GameEntry) -> GameEntry {
    if entry.ludusavi_title.is_some() {
        if let Err(e) = refresh_ludusavi_saves(Some(&entry.key)) {
            crate::logger::log("sync", format!("{}: no save locations from Ludusavi's database yet: {e:#}", entry.key));
        }
    }
    match wrapped::relink(Some(&entry.key)) {
        Ok(keys) if !keys.is_empty() => config::load().ok().and_then(|c| c.game(&entry.key).cloned()).unwrap_or(entry),
        _ => entry,
    }
}

fn places_of(game: &GameEntry, stores: Vec<(String, PathBuf)>) -> Result<ludusavi::Places> {
    let spec = spec::effective(game);
    let roots = spec::resolve_roots(game, &spec)?;
    Ok(ludusavi::Places::of(game, roots, stores))
}

/// The save locations of `game` from its title's entry in Ludusavi's
/// database, with an Xbox app version's own containers (a scan adds them
/// when the database doesn't name them, see [`crate::storefiles`]). `None`
/// when the database doesn't have the title.
fn derive(game: &GameEntry, title: &str, files: Option<&ludusavi::GameFiles>, places: &ludusavi::Places) -> Option<Vec<String>> {
    let mut out = ludusavi::save_patterns(files?, title, places);
    out.extend(crate::storefiles::own_containers(game).and_then(|dir| ludusavi::folder_pattern(&dir, &places.roots)));
    Some(ludusavi::tidy(out))
}

/// Keep worked-out save locations with their games: `(key, title,
/// patterns, stamp)`, `None` patterns when the database no longer has the
/// title (the ones kept stay). Skips a game whose title changed meanwhile.
/// Says how many changed.
fn keep(found: Vec<(String, String, Option<Vec<String>>, String)>) -> Result<usize> {
    config::update(|cfg| {
        let mut changed = 0;
        for (key, title, patterns, stamp) in found {
            let Some(g) = cfg.game_mut(&key).filter(|g| g.ludusavi_title.as_deref() == Some(title.as_str())) else { continue };
            let first = g.ludusavi_from.is_none();
            g.ludusavi_from = Some(stamp);
            let Some(patterns) = patterns else {
                crate::logger::log("sync", format!("{key}: Ludusavi's database doesn't have \"{title}\"; its save locations stay as they were"));
                continue;
            };
            if patterns.is_empty() && first {
                crate::logger::log("sync", format!("{key}: Ludusavi's database has no save locations of \"{title}\" for this device"));
            } else if patterns != g.ludusavi_saves {
                crate::logger::log("sync", format!("{key}: save locations from Ludusavi's database for \"{title}\": {}", patterns.join(", ")));
            }
            if patterns != g.ludusavi_saves {
                changed += 1;
                g.ludusavi_saves = patterns;
            }
        }
        Ok(changed)
    })
}

/// Point a game at a new executable (after an update / move).
/// Where a game of an emulator is: its emulator's program, and the game
/// file it starts ([`crate::discover::locate_game`]). The rest of its
/// launch options stays as it is.
pub fn set_location(key: &str, exe: &Path, file: Option<&Path>) -> Result<GameEntry> {
    let g = set_exe(key, exe)?;
    let (Some(file), Some(a)) = (file, g.adapter.as_deref().and_then(adapters::find)) else { return Ok(g) };
    let args = args_with_file(a, &g.args, file);
    update_game(key, |g| {
        g.args = args;
        Ok(())
    })
}

/// `args` starting `file`: in place of the game files that are gone, or the
/// emulator's own launch options when there are none yet.
fn args_with_file(a: &Adapter, args: &str, file: &Path) -> String {
    if args.trim().is_empty() {
        return emulators::launch_args(a, file).unwrap_or_default();
    }
    missing_files(args).iter().fold(args.to_string(), |s, gone| s.replace(gone.as_str(), &file.to_string_lossy()))
}

/// The game files launch options name that aren't here.
fn missing_files(args: &str) -> Vec<String> {
    util::split_args(args).into_iter().filter(|t| is_game_file(Path::new(t)) && !Path::new(t).exists()).collect()
}

/// Game files have an extension; switches such as `/fullscreen` don't.
fn is_game_file(p: &Path) -> bool {
    p.is_absolute() && p.extension().is_some()
}

/// An emulator's game whose game file isn't set, or is gone.
pub fn wants_game_file(g: &GameEntry) -> bool {
    g.adapter.as_deref().and_then(adapters::find).is_some_and(Adapter::is_emulator) && (g.args.trim().is_empty() || !missing_files(&g.args).is_empty())
}

pub fn set_exe(key: &str, exe: &Path) -> Result<GameEntry> {
    if !exe.is_file() {
        bail!(crate::tr!("文件不存在：{}", "The file doesn't exist: {}", exe.display()));
    }
    // An Xbox app game's own program cannot be started from outside.
    let exe = &crate::xbox::launchable(exe.to_path_buf());
    refuse_own_program(Some(exe))?;
    // A game known by its saves gets its emulator: with the game file that
    // emulator knows, so that starting it starts the game.
    let cfg = config::load()?;
    let first = cfg.game(key).filter(|g| g.exe.is_none() && g.args.trim().is_empty() && wants_game_file(g));
    let args = first.and_then(|g| crate::emulibrary::game_file(&cfg, g, exe, &crate::emulibrary::Outside::here())).map(|(_, args)| args);
    if let Some(g) = cfg.game(key) {
        refuse_program_twice(&cfg, Some(exe), args.as_deref().unwrap_or(&g.args), g.adapter.as_deref().and_then(adapters::find), key)?;
    }
    update_game(key, |g| {
        if let Some(args) = args {
            g.args = args;
        }
        let old_dir = g.exe.as_ref().and_then(|e| e.parent().map(Path::to_path_buf));
        g.exe = Some(exe.to_path_buf());
        // Explicit folders that pointed at the old location follow the exe.
        let new_dir = exe.parent().map(Path::to_path_buf);
        if let (Some(old), Some(new)) = (&old_dir, &new_dir) {
            if g.work_dir.as_ref().is_some_and(|w| util::same_path(&w.to_string_lossy(), &old.to_string_lossy())) {
                g.work_dir = Some(new.clone());
            }
            if g.install.as_ref().is_some_and(|w| util::same_path(&w.to_string_lossy(), &old.to_string_lossy())) {
                g.install = Some(new.clone());
            }
        }
        // A rule whose exe sits deeper in the release knows the game folder.
        if g.saves.is_empty() || g.adapter.as_deref().and_then(adapters::find).is_some_and(Adapter::is_emulator) {
            if let Some(r) = recognize(exe, &g.args, g.adapter.as_deref()) {
                // A Switch game moved to another Switch emulator (Ryujinx → Eden) follows it.
                if g.adapter.as_deref().and_then(adapters::find).is_some_and(|a| a.key != r.adapter.key && a.shares_game_saves(r.adapter)) {
                    g.adapter = Some(r.adapter.key.clone());
                }
                if let Some(i) = r.install {
                    g.install = Some(i);
                }
            }
        }
        Ok(())
    })
}

/// Take a game out of the library: its saves and versions stay where they
/// are. What became of Steam Cloud for a game Steam installed that it was
/// off for, for Ludonimbus's sake: turned on again through the account's
/// Steam plugin when one is connected ([`crate::steamcloud::cloud_back`]).
pub fn remove(key: &str) -> Result<CloudBack> {
    remove_with(key, &crate::steamcloud::plugin_hands)
}

/// [`remove`] with Steam's own hands for the game's account (`hands`).
pub fn remove_with(key: &str, hands: crate::steamcloud::HandsFor) -> Result<CloudBack> {
    removable(&config::load()?, key)?;
    // No sync of the game meanwhile, so what waits for the cloud stays as
    // read below, and no hand-over from Steam Cloud between its changes in
    // Steam and its entry ([`crate::steamcloud::take_over`]), nor a Steam
    // shortcut turned to go through the wrapper ([`steam_enable`],
    // [`add_to_steam`]). The settings are read once this has the game: one
    // handed over while this waited has its launch options through the
    // wrapper by now, and a shortcut that goes through it isn't removed.
    let _lock = crate::sync::lock_game(key, &crate::sync::Gate::default())?;
    let cfg = config::load()?;
    let g = removable(&cfg, key)?;
    // What waits is read first: when it can't be, nothing changes, Steam's
    // launch options neither (the game would stay in the library, started
    // from Steam without being synced before).
    let starting_over = crate::sync::StartOver::read(key)?;
    // A game Steam installed never keeps a wrapper in its launch options
    // once it is gone from the library.
    crate::steamcloud::give_back_options(&cfg, g).map_err(|e| crate::steamcloud::options_first(&g.name, e))?;
    // Nor Steam Cloud off for Ludonimbus's sake, when a plugin can turn it
    // on: otherwise nothing would keep the saves played from now on. Not a
    // reason to keep the game when that fails: it is said.
    let cloud = crate::steamcloud::cloud_back(&cfg, g, hands);
    // Before the settings: should the program end right after those, the
    // game has synced nothing yet when it is added again.
    starting_over.apply()?;
    config::update(|cfg| {
        cfg.games.retain(|g| g.key != key);
        Ok(())
    })?;
    // A game the cloud keeps stays in the library as a grey card, with its
    // artwork; that goes when the cloud's game is deleted for good
    // ([`crate::savelib::forget_games`]).
    if !crate::savelib::cached(&cfg).games.iter().any(|c| c.key == key) {
        localart::remove_all(key);
    }
    crate::converted::forget(key);
    // How far this device counted its own versions of the game stays
    // (docs/architecture.md, rule 6): a count given out twice would make
    // saves played after the game is added again look like a version the
    // cloud has already.
    crate::state::update(|s| {
        let counter = s.games.remove(key).map(|g| g.counter).unwrap_or_default();
        if counter > 0 {
            s.games.insert(key.to_string(), crate::state::GameState { counter, ..Default::default() });
        }
    })?;
    Ok(cloud)
}

/// The game, unless the Steam shortcut it has still syncs it: that is
/// turned off first.
fn removable<'a>(cfg: &'a AppConfig, key: &str) -> Result<&'a GameEntry> {
    let g = cfg.require_game(key)?;
    if g.steam.as_ref().is_some_and(|l| l.enabled) {
        bail!(crate::tr!(
            "请先关闭这个游戏的 Steam 自动同步（会把快捷方式恢复原样），再移除",
            "Turn off Steam auto-sync for this game first (this restores the shortcut), then remove it"
        ));
    }
    Ok(g)
}

/// What the user decided for a game found by a scan.
#[derive(Debug, Clone, Default)]
pub struct FoundChoice {
    pub name: String,
    /// Save patterns (empty: use the built-in rule or Ludusavi).
    pub saves: Vec<String>,
    pub ludusavi_title: Option<String>,
    pub exe: Option<PathBuf>,
}

/// The game platform a found game was installed by, as kept in
/// [`GameEntry::installed_by`]: not Steam's own games (those are Steam's by
/// their store link), nor saves a game that is gone left behind.
pub fn installed_by(f: &Found) -> Option<String> {
    f.platform.clone().filter(|p| !f.not_installed && p != "steam" && crate::stores::is_platform(p))
}

/// Add a game found by [`crate::discover`], remembering which platform
/// installed it.
pub fn add_found(f: &Found, c: FoundChoice) -> Result<GameEntry> {
    let g = add_found_as(f, c)?;
    match installed_by(f) {
        Some(p) if g.installed_by.is_none() => update_game(&g.key, |e| {
            e.installed_by = Some(p.clone());
            Ok(())
        }),
        _ => Ok(g),
    }
}

fn add_found_as(f: &Found, c: FoundChoice) -> Result<GameEntry> {
    let name = if c.name.trim().is_empty() { f.name.clone() } else { c.name.trim().to_string() };
    let title = c.ludusavi_title.clone().or_else(|| f.ludusavi_title.clone());
    // Installed through Steam: backed up while Steam Cloud keeps it.
    if let Some(appid) = f.store_appid {
        let cfg = config::load()?;
        let (_, account) = crate::steamcloud::steam_account(&cfg)?;
        return crate::steamcloud::add(&cfg, &account, appid, FoundChoice { name, ludusavi_title: title, ..c }, f.steam_cloud);
    }
    if let (Some(account), Some(appid)) = (&f.steam_account, f.steam_appid) {
        let opts = NewGame { name: Some(name), adapter: f.adapter.clone(), saves: c.saves, ludusavi_title: title, ..Default::default() };
        if f.wrapped_key.is_none() {
            return add_from_shortcut(account, appid, opts);
        }
        // Managed here before: as the scan found it.
        let saves = if opts.saves.is_empty() { f.saves.clone() } else { opts.saves };
        let g = add_from_shortcut(account, appid, NewGame { saves, exe: f.exe.as_ref().map(PathBuf::from), args: f.args.clone(), ..opts })?;
        return match &f.record {
            Some(r) => update_game(&g.key, |e| {
                e.record = Some(r.clone());
                Ok(())
            }),
            None => Ok(g),
        };
    }
    let exe = c.exe.or_else(|| f.exe.as_ref().map(PathBuf::from));
    if f.source == "emulator" && c.saves.is_empty() {
        return add_emulator_game(f, name, exe).map(added);
    }
    // The rule the scan found (by exe, or by RecompLauncher's catalog id).
    let rule = f.adapter.as_deref().filter(|k| adapters::find(k).is_some());
    let has_rule = exe.as_deref().and_then(|e| recognize(e, &f.args, rule)).is_some();
    // Save places the scan found (e.g. picked in RecompLauncher) when there is no rule.
    let saves = if c.saves.is_empty() && !has_rule { f.saves.clone() } else { c.saves };
    if !has_rule && saves.is_empty() && title.is_none() {
        bail!(crate::tr!(
            "还不知道「{name}」的存档在哪里，请先指定存档位置",
            "It's not known yet where \"{name}\" keeps its saves. Choose the save location first"
        ));
    }
    let title = if has_rule || !saves.is_empty() { None } else { title };
    let g = match exe.as_deref().and_then(proton_shortcut) {
        Some((account, appid)) => add_from_shortcut(
            &account,
            appid,
            NewGame { name: Some(name), adapter: rule.map(str::to_string), saves, ludusavi_title: title, ..Default::default() },
        )?,
        None => add_custom_with(&name, exe.clone(), &f.args, rule, saves, title, None)?,
    };
    let install = f.install.as_ref().map(PathBuf::from).filter(|i| i.is_dir());
    let exe_dir = exe.as_deref().and_then(Path::parent).map(Path::to_path_buf);
    update_game(&g.key, |e| {
        if e.install.is_none() && install.is_some() && install != exe_dir {
            e.install = install.clone();
        }
        Ok(())
    })
    .map(added)
}

/// The Steam shortcut that starts the Windows program `exe` (Linux), when
/// there is just one and no game has it: a game added by its program keeps
/// it, since its saves are in the Proton prefix of that shortcut.
fn proton_shortcut(exe: &Path) -> Option<(String, u32)> {
    if !cfg!(unix) || !crate::gamefolder::is_exe(exe) {
        return None;
    }
    let cfg = config::load().ok()?;
    let account = steam::default_account(&cfg, &steam::root(&cfg)?)?;
    let mut list = shortcut_candidates(&cfg, &account)
        .ok()?
        .into_iter()
        .filter(|c| c.added_key.is_none() && c.wrapped_key.is_none() && crate::util::same_path(&c.exe, &exe.to_string_lossy()));
    let one = list.next()?;
    list.next().is_none().then_some((account, one.appid))
}

/// Add one game found in an emulator's data folder: the emulator rule with
/// that game's saves, started by the emulator (with the game when its file
/// was found).
fn add_emulator_game(f: &Found, name: String, exe: Option<PathBuf>) -> Result<GameEntry> {
    let a = f
        .adapter
        .as_deref()
        .and_then(adapters::find)
        .filter(|a| a.is_emulator())
        .ok_or_else(|| anyhow!(crate::tr!("不认识「{name}」所在的模拟器", "The emulator of \"{name}\" isn't recognized")))?;
    if f.saves.is_empty() {
        bail!(crate::tr!("还不知道「{name}」的存档在哪里", "It's not known yet where \"{name}\" keeps its saves"));
    }
    let exe_dir = exe.as_deref().and_then(Path::parent).map(Path::to_path_buf);
    let install = f.install.as_ref().map(PathBuf::from).filter(|i| i.is_dir() && Some(i) != exe_dir.as_ref());
    config::update(|cfg| {
        check_emulator_overlap(cfg, a, &f.saves)?;
        let mut entry = GameEntry {
            name: name.clone(),
            adapter: Some(a.key.clone()),
            args: if exe.is_some() { f.args.clone() } else { String::new() },
            exe: exe.clone(),
            install: install.clone(),
            saves: f.saves.clone(),
            auto_sync: true,
            ..Default::default()
        };
        entry.key = free_key(cfg, &slugify(&name), &entry);
        cfg.games.push(entry.clone());
        Ok(entry)
    })
}

/// Create a Steam shortcut for a game that is not in Steam yet. It launches
/// through `ludonimbus-run`, so auto-sync is on right away, and gets the
/// artwork chosen in Ludonimbus. Steam must be closed. With the game held,
/// as [`steam_enable`].
pub fn add_to_steam(key: &str, account: &str) -> Result<u32> {
    config::load()?.require_game(key)?;
    let _lock = crate::sync::lock_game(key, &crate::sync::Gate::default())?;
    let cfg = config::load()?;
    let g = cfg.require_game(key)?.clone();
    // The version Steam installed is in Steam already: a shortcut would be a second copy of it.
    if g.store.is_some() {
        bail!(crate::tr!("「{}」是 Steam 商店的版本，本来就在 Steam 里", "\"{}\" is the Steam store's version: it is in Steam already", g.name));
    }
    if g.steam.is_some() {
        bail!(crate::tr!("「{}」已经关联了 Steam 快捷方式", "\"{}\" is already linked to a Steam shortcut", g.name));
    }
    let exe = g.exe.clone().filter(|e| e.is_file()).ok_or_else(|| {
        anyhow!(crate::tr!(
            "「{}」还没有设置游戏程序，Steam 需要知道启动哪个程序",
            "\"{}\" has no program set yet; Steam needs to know which program to start",
            g.name
        ))
    })?;
    let root = steam::root(&cfg).ok_or_else(|| anyhow!(crate::tr!("没有找到 Steam", "Steam not found")))?;
    let runner = paths::runner_exe();
    if !runner.is_file() {
        bail!(crate::tr!("找不到启动包装器 {}，请重新安装 Ludonimbus", "The launch wrapper {} is missing. Please reinstall Ludonimbus", runner.display()));
    }
    let exe_s = exe.to_string_lossy().into_owned();
    let work_dir = g.work_dir.clone().or_else(|| exe.parent().map(Path::to_path_buf)).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    // Linux: the shortcut starts the game (so Proton can run it) and the
    // wrapper goes in front of %command% in the launch options.
    let (sc_exe, sc_options) = if cfg!(windows) {
        (runner.to_string_lossy().into_owned(), format!("--game {key}"))
    } else {
        (exe_s.clone(), steam::wrapper_options(&runner, key, &g.args))
    };
    let sc = steam::NewShortcut { name: shortcut_name(&cfg, &g), exe: sc_exe, start_dir: work_dir.clone(), launch_options: sc_options, icon: exe_s.clone() };
    // While Steam runs (Game Mode, mostly), the Steam plugin adds it: Steam
    // stays open. Else Steam is closed and its file is written.
    let live = steam::can_add_live(account);
    let appid = if live { steam::add_shortcut_live(&root, account, &sc)? } else { steam::add_shortcut(&root, account, &sc)? };
    for (kind, file) in localart::all(key) {
        let dest = steam::write_art(&root, account, appid, &kind, &file)?;
        if live {
            // Shown now; the files are there for Steam's next start anyway.
            crate::steamart::show_live(account, appid, &kind, &dest);
        } else if kind == "icon" {
            steam::set_shortcut_icon(&root, account, appid, &dest)?;
        }
        crate::steamart::created(account, appid, &kind, &dest, Some(&exe_s))?;
    }
    let account = account.to_string();
    update_game(key, |e| {
        e.steam = Some(SteamLink {
            account: account.clone(),
            appid,
            enabled: true,
            original: Some(OriginalShortcut { exe: exe_s.clone(), start_dir: work_dir.clone(), launch_options: g.args.clone(), icon: exe_s.clone() }),
            created: true,
        });
        Ok(())
    })?;
    Ok(appid)
}

/// The name a game is matched by (versions, save locations, artwork): the
/// one its sources know it by, kept when the user renames it
/// ([`GameEntry::title`]), else its name.
pub fn match_name(g: &GameEntry) -> &str {
    g.title.as_deref().filter(|t| !t.trim().is_empty()).unwrap_or(&g.name)
}

/// Give a game another name to show (here, on the other devices, and in
/// Steam once [`steam_rename`] runs). The first rename keeps the name it had
/// as the one it is matched by ([`GameEntry::title`]), so its versions,
/// save locations and artwork are found as before.
pub fn rename(key: &str, name: &str) -> Result<GameEntry> {
    let name = name.trim().to_string();
    if name.is_empty() {
        bail!(crate::tr!("名字不能为空", "The name can't be empty"));
    }
    update_game(key, |g| {
        if g.name != name {
            if g.title.is_none() {
                g.title = Some(g.name.clone());
            }
            g.name = name.clone();
        }
        Ok(())
    })
}

/// The name a game's Steam shortcut should have now ([`shortcut_name`]).
pub fn steam_name(cfg: &AppConfig, g: &GameEntry) -> String {
    shortcut_name(cfg, g)
}

/// Give a game's Steam shortcut the name it should have ([`steam_name`]):
/// through the Steam plugin while Steam runs when it can (`Ok(Some(true))`),
/// else in Steam's file, which needs Steam closed (`STEAM_RUNNING` while it
/// runs). `Ok(Some(false))`: it had that name; `Ok(None)`: not in Steam as a
/// shortcut. Its appid stays, so its artwork and playtime stay with it.
pub fn steam_rename(key: &str) -> Result<Option<bool>> {
    let cfg = config::load()?;
    let g = cfg.require_game(key)?.clone();
    let Some(link) = g.steam.clone() else { return Ok(None) };
    let name = shortcut_name(&cfg, &g);
    if steam::is_running() && crate::localapi::plugin::can_rename_shortcut(&link.account) {
        crate::localapi::plugin::rename_shortcut(&link.account, link.appid, &name)?;
        crate::logger::log("steam", format!("{key}: shortcut {} renamed to {name} through the Steam plugin", link.appid));
        return Ok(Some(true));
    }
    let root = steam::root(&cfg).ok_or_else(|| anyhow!(crate::tr!("没有找到 Steam", "Steam not found")))?;
    let changed = steam::rename_shortcut(&root, &link.account, link.appid, &name)?;
    if changed {
        crate::logger::log("steam", format!("{key}: shortcut {} renamed to {name}", link.appid));
    }
    Ok(Some(changed))
}

/// The name of a game's Steam shortcut. With another version of it in the
/// library (the Steam store's, an emulator's), the version follows in
/// brackets, so Steam's list tells them apart: `Hollow Knight (Ryujinx)`.
/// Steam knows a shortcut by its appid, never by its name, and the name
/// follows the game's ([`steam_rename`]).
fn shortcut_name(cfg: &AppConfig, g: &GameEntry) -> String {
    let families = crate::savelib::index(cfg, &[]);
    let family = families.get(&g.key);
    let alone = !cfg.games.iter().any(|o| o.key != g.key && !is_ludonimbus(o) && families.get(&o.key) == family);
    if alone {
        return g.name.clone();
    }
    let s = source(g);
    let store = g.installed_by.as_deref().filter(|b| *b != "steam").map(crate::stores::name).filter(|n| !n.is_empty()).map(str::to_string);
    let version = s.label.or(s.name).or(store).unwrap_or_else(|| match s.kind {
        SourceKind::Xbox => "Xbox".to_string(),
        SourceKind::Recomp => g.adapter.as_deref().and_then(adapters::find).map(|a| a.name.clone()).unwrap_or_else(|| "PC".to_string()),
        _ => "PC".to_string(),
    });
    format!("{} ({version})", g.name)
}

/// Delete the Steam shortcut that [`add_to_steam`] created. Steam must be closed.
pub fn remove_from_steam(key: &str) -> Result<()> {
    let cfg = config::load()?;
    let g = cfg.require_game(key)?.clone();
    let link = g.steam.clone().ok_or_else(|| anyhow!(crate::tr!("这个游戏没有关联 Steam 快捷方式", "This game isn't linked to a Steam shortcut")))?;
    if !link.created {
        bail!(crate::tr!("这个 Steam 快捷方式不是 Ludonimbus 创建的，请在 Steam 里删除", "Ludonimbus didn't create this Steam shortcut. Delete it in Steam"));
    }
    let root = steam::root(&cfg).ok_or_else(|| anyhow!(crate::tr!("没有找到 Steam", "Steam not found")))?;
    steam::remove_shortcut(&root, &link.account, link.appid)?;
    crate::steamart::forget(&link.account, link.appid);
    update_game(key, |e| {
        e.steam = None;
        Ok(())
    })?;
    Ok(())
}

/// Use an image as a game's artwork: kept in Ludonimbus and, when the game is
/// in Steam, used there too ([`crate::steamart::apply`], through the Steam
/// plugin connected to this process when one can).
pub fn set_art(key: &str, kind: &str, src: &Path) -> Result<crate::steamart::Outcome> {
    set_art_with(key, kind, src, true, &crate::steamart::Live)
}

/// [`set_art`], in Steam only when `in_steam`, with `hands` for Steam itself.
pub fn set_art_with(key: &str, kind: &str, src: &Path, in_steam: bool, hands: &dyn crate::steamart::ArtHands) -> Result<crate::steamart::Outcome> {
    choose_art(key, kind, src, None, in_steam, hands)
}

/// The user chose an image as a game's artwork of one kind (`source`: where
/// it came from, a SteamGridDB image's address or `file`): kept as their
/// choice, which goes to their other devices ([`crate::artsync`]), and used
/// in Steam too when `in_steam` (on this device only, when not).
pub fn choose_art(
    key: &str,
    kind: &str,
    src: &Path,
    source: Option<String>,
    in_steam: bool,
    hands: &dyn crate::steamart::ArtHands,
) -> Result<crate::steamart::Outcome> {
    let stored = choose_art_here(key, kind, src, source)?;
    if !in_steam {
        return Ok(crate::steamart::Outcome::default());
    }
    choose_art_in_steam(key, kind, &stored, hands)
}

/// The first half of [`choose_art`], quick: the image kept in Ludonimbus as
/// the user's choice (Ludonimbus shows it now). Returns where it is kept.
pub fn choose_art_here(key: &str, kind: &str, src: &Path, source: Option<String>) -> Result<PathBuf> {
    let cfg = config::load()?;
    cfg.require_game(key)?;
    let choice = localart::Choice { steam: Some(chrono::Utc::now()), ..localart::Choice::user(&cfg.device.name, source) };
    localart::set_choice(key, kind, src, &choice)
}

/// The second half of [`choose_art`], which may wait for Steam: the image
/// kept (`stored`) used in Steam too.
pub fn choose_art_in_steam(key: &str, kind: &str, stored: &Path, hands: &dyn crate::steamart::ArtHands) -> Result<crate::steamart::Outcome> {
    let cfg = config::load()?;
    let g = cfg.require_game(key)?;
    let outcome = crate::steamart::apply(&cfg, g, kind, stored, hands)?;
    if outcome.icon_waits {
        // Steam takes it later ([`crate::artsync::to_steam`]).
        localart::update_choice(key, kind, |c| c.steam = None)?;
    }
    Ok(outcome)
}

/// Whether turning Steam auto-sync on or off for the game needs nothing
/// closed now: a Steam plugin sets the shortcut's launch options while Steam
/// runs ([`steam::options_live`]).
pub fn steam_live(key: &str) -> bool {
    let link = config::load().ok().and_then(|c| c.game(key).and_then(|g| g.steam.clone()));
    link.is_some_and(|l| steam::options_live(&l.account).is_some())
}

/// Make the Steam shortcut launch through `ludonimbus-run`: through the
/// Steam plugin while Steam runs when it can ([`steam_live`]), else in
/// Steam's file, which needs Steam closed (`STEAM_RUNNING`).
///
/// With the game held from before the shortcut changes until its entry
/// says so, as a removal holds it ([`remove`]), and the game looked up
/// again once this has it: a removal that went first is seen here, and one
/// that comes meanwhile waits and then finds the shortcut going through the
/// wrapper, which it doesn't remove. Never a shortcut that starts a game
/// gone from the library.
pub fn steam_enable(key: &str) -> Result<()> {
    config::load()?.require_game(key)?;
    let _lock = crate::sync::lock_game(key, &crate::sync::Gate::default())?;
    let cfg = config::load()?;
    let g = cfg.require_game(key)?;
    let link = g.steam.clone().ok_or_else(|| anyhow!(crate::tr!("这个游戏没有关联 Steam 快捷方式", "This game isn't linked to a Steam shortcut")))?;
    let root = steam::root(&cfg).ok_or_else(|| anyhow!(crate::tr!("没有找到 Steam", "Steam not found")))?;
    let original = match steam::options_live(&link.account) {
        Some(hands) => steam::wrap_live(&hands, &root, &link.account, link.appid, key, &paths::runner_exe())?,
        None => steam::wrap(&root, &link.account, link.appid, key, &paths::runner_exe())?,
    };
    update_game(key, |e| {
        if let Some(l) = e.steam.as_mut() {
            l.enabled = true;
            if l.original.is_none() {
                l.original = Some(original);
            }
        }
        Ok(())
    })?;
    Ok(())
}

/// Restore the Steam shortcut to launch the game directly (while Steam runs
/// when its plugin can, as [`steam_enable`]).
pub fn steam_disable(key: &str) -> Result<()> {
    let cfg = config::load()?;
    let g = cfg.require_game(key)?.clone();
    let link = g.steam.clone().ok_or_else(|| anyhow!(crate::tr!("这个游戏没有关联 Steam 快捷方式", "This game isn't linked to a Steam shortcut")))?;
    let root = steam::root(&cfg).ok_or_else(|| anyhow!(crate::tr!("没有找到 Steam", "Steam not found")))?;
    match steam::options_live(&link.account) {
        Some(hands) => steam::unwrap_live(&hands, &root, &link.account, link.appid, key)?,
        None if steam::find_shortcut(&root, &link.account, link.appid)?.is_some() => {
            steam::unwrap(&root, &link.account, link.appid, &g, link.original.as_ref())?
        }
        None => {}
    }
    update_game(key, |e| {
        if let Some(l) = e.steam.as_mut() {
            l.enabled = false;
            l.original = None;
        }
        Ok(())
    })?;
    Ok(())
}

/// Fix a shortcut that was edited / recreated / moved: adopt its new target
/// as the game exe and wrap it again.
pub fn steam_repair(key: &str) -> Result<()> {
    steam_fix_launch(key)?;
    // Repaired, or nothing to repair: the shortcut gets its name back too.
    steam_rename(key).map(|_| ())
}

/// The launching part of [`steam_repair`]: the shortcut goes through
/// Ludonimbus again, found again by its program when its appid changed, or
/// made again when it was Ludonimbus's own and is gone from Steam.
fn steam_fix_launch(key: &str) -> Result<()> {
    let cfg = config::load()?;
    let g = cfg.require_game(key)?.clone();
    let root = steam::root(&cfg).ok_or_else(|| anyhow!(crate::tr!("没有找到 Steam", "Steam not found")))?;
    match steam::health(&cfg, &g) {
        steam::Health::Ok => Ok(()),
        steam::Health::Changed { exe, launch_options } => {
            let sc_dir =
                steam::find_shortcut(&root, &g.steam.as_ref().unwrap().account, g.steam.as_ref().unwrap().appid)?.map(|s| s.start_dir).unwrap_or_default();
            update_game(key, |e| {
                e.exe = Some(PathBuf::from(&exe));
                e.args = launch_options.clone();
                e.work_dir = (!sc_dir.trim().is_empty()).then(|| PathBuf::from(&sc_dir));
                if let Some(l) = e.steam.as_mut() {
                    l.original = None;
                }
                Ok(())
            })?;
            steam_enable(key)
        }
        steam::Health::RunnerMoved { .. } | steam::Health::Disabled => steam_enable(key),
        steam::Health::ShortcutMissing { candidate_appid: Some(appid) } => {
            update_game(key, |e| {
                if let Some(l) = e.steam.as_mut() {
                    l.appid = appid;
                    l.original = None;
                }
                Ok(())
            })?;
            steam_fix_launch(key)
        }
        // Ludonimbus made it: made again (a new appid; the artwork goes with it).
        steam::Health::ShortcutMissing { candidate_appid: None } if g.steam.as_ref().is_some_and(|l| l.created) => {
            let account = g.steam.as_ref().map(|l| l.account.clone()).unwrap_or_default();
            update_game(key, |e| {
                e.steam = None;
                Ok(())
            })?;
            add_to_steam(key, &account).map(|_| ())
        }
        steam::Health::ShortcutMissing { candidate_appid: None } => {
            bail!(crate::tr!(
                "Steam 里找不到这个游戏的快捷方式了，请在 Steam 中重新添加后再关联",
                "The game's shortcut is no longer in Steam. Add it in Steam again, then link it"
            ))
        }
        steam::Health::NotLinked => bail!(crate::tr!("这个游戏没有关联 Steam 快捷方式", "This game isn't linked to a Steam shortcut")),
        steam::Health::NoSteam => bail!(crate::tr!("没有找到 Steam", "Steam not found")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_devices_save_locations_come_along_only_where_their_folder_is_here() {
        // The game's folder and an emulator's say where the saves are on every device.
        assert!(on_this_device("{install}/save/**"));
        assert!(on_this_device("{emu}/saves/*.srm"));
        // The user's own folders: one this device has.
        assert!(on_this_device("{home}/**"));
        assert!(!on_this_device("{home}/ludonimbus-no-such-folder-6f1c2e/**"));
        assert!(!on_this_device("{documents}/ludonimbus-no-such-folder-6f1c2e/Saves/*.sav"));
        // A drive letter is a Windows device's, an absolute path a Linux or macOS one's.
        assert_eq!(on_this_device("{drive-c}/**"), cfg!(windows));
        assert!(!on_this_device("{drive-q}/ludonimbus-no-such-folder-6f1c2e/**"));
        assert_eq!(on_this_device("{abs}/**"), cfg!(unix));
    }

    #[test]
    fn a_switch_line_without_an_emulator_goes_when_an_emulator_has_it() {
        let saves = || vec!["{nxsave-01007ef00011e000}/**".to_string(), "{nxdevice-01007ef00011e000}/**".to_string()];
        let entry = |key: &str, adapter: Option<&str>| GameEntry {
            key: key.into(),
            name: key.into(),
            adapter: adapter.map(str::to_string),
            saves: saves(),
            ..Default::default()
        };
        // The RC's guide added the Switch's own line beside Ryujinx's game of it.
        let mut cfg = AppConfig { games: vec![entry("botw-ryujinx", Some("ryujinx")), entry("nx-01007ef00011e000", None)], ..Default::default() };
        assert_eq!(hostless_switch_games(&cfg), ["nx-01007ef00011e000"]);
        // Alone (no emulator has those saves here), it stays: there is nothing to say it is a leftover.
        cfg.games.remove(0);
        assert!(hostless_switch_games(&cfg).is_empty());
        // A PC game with no adapter is never one.
        let pc = GameEntry { key: "pc".into(), saves: vec!["{home}/Saves/*".into()], ..Default::default() };
        assert!(hostless_switch_games(&AppConfig { games: vec![pc], ..Default::default() }).is_empty());
    }

    #[test]
    fn a_shortcut_says_the_version_when_the_game_has_several() {
        let entry = |key: &str, name: &str, adapter: Option<&str>, installed_by: Option<&str>| GameEntry {
            key: key.into(),
            name: name.into(),
            adapter: adapter.map(str::to_string),
            installed_by: installed_by.map(str::to_string),
            ludusavi_title: Some("Hollow Knight".into()),
            ..Default::default()
        };
        let epic = entry("hk-epic", "Hollow Knight", None, Some("epic"));
        // Alone in the library: the game's name.
        let cfg = AppConfig { games: vec![epic.clone()], ..Default::default() };
        assert_eq!(shortcut_name(&cfg, &epic), "Hollow Knight");
        // Beside the Steam store's version: the platform that installed it.
        let mut steam = entry("hk", "Hollow Knight", None, None);
        steam.store = Some(Default::default());
        let cfg = AppConfig { games: vec![steam.clone(), epic.clone()], ..Default::default() };
        assert_eq!(shortcut_name(&cfg, &epic), "Hollow Knight (Epic Games)");
        // The group the user named wins.
        let mut named = epic.clone();
        named.source = Some("Mods".into());
        let cfg = AppConfig { games: vec![steam, named.clone()], ..Default::default() };
        assert_eq!(shortcut_name(&cfg, &named), "Hollow Knight (Mods)");
    }

    /// A new name is only shown: the first rename keeps the old one as the
    /// name the game is matched by, so its versions stay together, and the
    /// shortcut's name follows the new one.
    #[test]
    fn a_rename_keeps_the_name_it_is_matched_by() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = crate::paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", tmp.path().join("home"));
        let steam = GameEntry { key: "hk".into(), name: "Hollow Knight".into(), store: Some(Default::default()), ..Default::default() };
        let epic = GameEntry { key: "hk-epic".into(), name: "Hollow Knight".into(), installed_by: Some("epic".into()), ..Default::default() };
        config::update(|c| {
            c.games = vec![steam.clone(), epic.clone()];
            Ok(())
        })
        .unwrap();
        let family = |cfg: &AppConfig| crate::savelib::index(cfg, &[]);
        let cfg = config::load().unwrap();
        assert_eq!(family(&cfg).get("hk-epic"), family(&cfg).get("hk"), "one game by its name");

        let renamed = rename("hk-epic", "  空洞骑士  ").unwrap();
        assert_eq!((renamed.name.as_str(), renamed.title.as_deref()), ("空洞骑士", Some("Hollow Knight")));
        assert_eq!(match_name(&renamed), "Hollow Knight");
        let cfg = config::load().unwrap();
        assert_eq!(family(&cfg).get("hk-epic"), family(&cfg).get("hk"), "still one game");
        assert_eq!(shortcut_name(&cfg, &renamed), "空洞骑士 (Epic Games)");
        // Renamed again: it is still matched by the first name.
        assert_eq!(rename("hk-epic", "HK").unwrap().title.as_deref(), Some("Hollow Knight"));
        assert!(rename("hk-epic", "   ").is_err());
        // The cloud's copy carries it to the other devices.
        let cg = crate::cloud::CloudGame::from(&config::load().unwrap().games[1]);
        assert_eq!(crate::savelib::entry_of(&cg).title.as_deref(), Some("Hollow Knight"));
    }

    #[test]
    fn a_switch_consoles_saves_need_an_emulator_here() {
        // The Switch's own save line (the console's folders only): nowhere to put it without an emulator.
        assert!(switch_saves(&["{nxsave-01007ef00011e000}/**".into(), "{nxdevice-01007ef00011e000}/**".into()]));
        // An emulator's own patterns, a PC game's, or no saves at all: not that.
        assert!(!switch_saves(&["{mlc}/usr/save/00050000/101c9300/**".into()]));
        assert!(!switch_saves(&["{nxsave-01007ef00011e000}/**".into(), "{home}/Saves/*".into()]));
        assert!(!switch_saves(&[]));
    }

    #[test]
    fn keeps_which_platform_installed_a_found_game() {
        let f = |platform: Option<&str>, not_installed: bool| Found { platform: platform.map(str::to_string), not_installed, ..Default::default() };
        assert_eq!(installed_by(&f(Some("epic"), false)).as_deref(), Some("epic"));
        assert_eq!(installed_by(&f(Some("battlenet"), false)).as_deref(), Some("battlenet"));
        // Steam's own games say so by their store link; saves a gone game left aren't a game here.
        assert_eq!(installed_by(&f(Some("steam"), false)), None);
        assert_eq!(installed_by(&f(Some("epic"), true)), None);
        assert_eq!(installed_by(&f(Some("dolphin"), false)), None);
        assert_eq!(installed_by(&f(None, false)), None);
    }

    fn game(adapter: Option<&str>, exe: Option<&str>, ludusavi: Option<&str>) -> GameEntry {
        GameEntry {
            key: "g".into(),
            name: "G".into(),
            adapter: adapter.map(str::to_string),
            exe: exe.map(PathBuf::from),
            ludusavi_title: ludusavi.map(str::to_string),
            ..Default::default()
        }
    }

    #[test]
    fn source_kinds() {
        let s = source(&game(Some("dolphin"), None, None));
        assert_eq!(s.kind, SourceKind::Emulator);
        assert_eq!(s.name.as_deref(), Some("Dolphin"));
        assert!(s.detail.is_some());
        assert_eq!(s.logo, None);

        let s = source(&game(Some("zelda-oot-longshot"), None, None));
        assert_eq!(s.kind, SourceKind::Recomp);
        assert_eq!(s.name, None);

        let xbox = "C:/XboxGames/Some Game/Content/gamelaunchhelper.exe";
        assert_eq!(source(&game(None, Some(xbox), Some("Some Game"))).kind, SourceKind::Xbox);
        assert_eq!(source(&game(None, Some("C:/Games/x.exe"), Some("X"))).kind, SourceKind::Pc);
        assert_eq!(source(&game(None, None, None)).kind, SourceKind::Custom);
        // A rule that no longer exists.
        assert_eq!(source(&game(Some("gone"), None, None)).kind, SourceKind::Custom);
    }

    #[test]
    fn source_label() {
        let mut g = game(None, None, None);
        assert_eq!(source(&g).label, None);
        g.source = Some("  RetroArch ".into());
        assert_eq!(source(&g).label.as_deref(), Some("RetroArch"));
        g.source = Some("   ".into());
        assert_eq!(source(&g).label, None);
    }

    #[test]
    fn playable_needs_program_and_game_file() {
        let tmp = tempfile::tempdir().unwrap();
        let exe = tmp.path().join("Dolphin.exe");
        let iso = tmp.path().join("Game.iso");
        std::fs::write(&exe, b"").unwrap();
        let mut g = game(Some("dolphin"), None, None);
        // Saves left behind: no program set.
        assert!(!playable(&g));
        g.exe = Some(tmp.path().join("gone.exe"));
        assert!(!playable(&g));
        g.exe = Some(exe.clone());
        assert!(playable(&g));
        // The game file the emulator is started with must be here too.
        g.args = format!("-b -e \"{}\"", iso.display());
        assert!(!playable(&g));
        std::fs::write(&iso, b"").unwrap();
        assert!(playable(&g));
        // Switches and relative paths aren't game files.
        g.args = "/fullscreen --config cfg.ini".into();
        assert!(playable(&g));
    }
}
