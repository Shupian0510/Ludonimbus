//! Play time that a game's platform or emulator counts itself
//! (docs/archive/plan-playtime.md), read on the device the game is on from the
//! platform's own files. Never worked out from saves or their times.
//!
//! - **Steam**: `userdata/<account>/config/localconfig.vdf`, `Playtime`
//!   (minutes) of each app. For a game Steam installed it is Steam's count
//!   over every PC of the account (Steam keeps it on its servers, and every
//!   PC's file follows). A non-Steam shortcut's block (its app id as a signed
//!   32-bit number) counts only the times it was started from Steam. Steam
//!   writes the file when it exits, so the value can lag behind.
//! - **Ryujinx**: `games/<title id>/gui/metadata.json` in its data folder,
//!   `timespan_played` (.NET `[d.]hh:mm:ss[.fffffff]`); older builds
//!   wrote `time_played` (seconds).
//! - **Cemu**: Cemu 2 counts whole minutes in `PlayStats.dat` in the MLC
//!   (`usr/save/system/pdm/80000001/`) and adds the seconds Cemu 1 kept in
//!   `settings.xml` (`<GameCache>`, `time_played`); both are read the same way.
//! - **The yuzu family** (Eden, Citron, Sudachi, Suyu, yuzu): `play_time/` in
//!   the emulator's user folder, 16-byte records of program id and seconds
//!   (little-endian). Eden keeps one `playtime.bin` for every profile; yuzu
//!   kept a file per profile, added up here since they all played on this
//!   device.
//! - **PPSSPP** (1.17 and later): `[PlayTime]` in `PSP/SYSTEM/ppsspp.ini` on
//!   its memory stick, `<game id> = <seconds>,<last played, Unix time>`.
//! - **Dolphin** (2503 and later): `TimePlayed.ini` beside `Dolphin.ini`,
//!   `[TimePlayed]`, `<game id> = <milliseconds>`; a Wii save's folder names
//!   the disc's first four characters only, so the entry starting with them
//!   is taken.
//!
//! Which count stands for an install, and how counts of several devices are
//! put together, is [`crate::playtime`]'s business.

use crate::adapters::{self, Adapter};
use crate::config::{AppConfig, GameEntry};
use crate::playtime::Via;
use crate::{spec, steam, vdf};
use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// The source of Steam's counts.
pub const STEAM: &str = "steam";

/// One count as read on this device.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    /// Who counts: [`STEAM`], or the emulator rule (`ryujinx`, `cemu`, `eden`…).
    pub source: String,
    /// The account a count is kept for on every device (Steam's account
    /// folder); empty for a count this device keeps for itself.
    pub account: String,
    /// The game on that platform: Steam app id, console title id (hex).
    pub title: String,
    pub secs: u64,
    pub last_played: Option<DateTime<Utc>>,
    /// Which of Ludonimbus's sessions it counts too: only those started
    /// from Steam (a shortcut's count), or all of them.
    pub only: Option<Via>,
}

/// How much a source's count says about an install: an emulator's (or the
/// game's own platform's) count covers everything the game ran there, a
/// shortcut's only what was started from Steam. Of an install's counts, only
/// those of the highest rank are kept: the two would count the same time.
pub fn rank(source: &str) -> u8 {
    match source {
        STEAM => 1,
        _ => 2,
    }
}

/// The platform's name for a source, as people know it.
pub fn name(source: &str) -> String {
    match source {
        STEAM => "Steam".to_string(),
        "xbox" => "Xbox".to_string(),
        "epic" => "Epic Games".to_string(),
        "gog" => "GOG Galaxy".to_string(),
        other => adapters::find(other).map(|a| a.name.clone()).unwrap_or_else(|| other.to_string()),
    }
}

/// What reading many games at once parses only once.
#[derive(Default)]
pub struct Cache {
    steam: HashMap<PathBuf, Option<vdf::Text>>,
    /// What the Xbox network said, read once ([`crate::xboxlive`]).
    xbox: Option<crate::xboxlive::Cache>,
    /// What Epic said and the launcher's install records, read once
    /// ([`crate::epicaccount`]).
    epic: Option<(crate::epicaccount::Cache, Vec<crate::discover::Found>)>,
}

impl Cache {
    fn localconfig(&mut self, file: PathBuf) -> Option<&vdf::Text> {
        self.steam.entry(file).or_insert_with_key(|f| std::fs::read_to_string(f).ok().and_then(|s| vdf::parse_text(&s).ok())).as_ref()
    }
}

/// The counts this device can read for `game`, the most telling first: the
/// emulator's, then Steam's for a game Steam installed or its shortcut.
pub fn read(cfg: &AppConfig, game: &GameEntry, cache: &mut Cache) -> Vec<Reading> {
    let mut out = Vec::new();
    if let Some(a) = game.adapter.as_deref().and_then(adapters::find).filter(|a| a.is_emulator()) {
        let roots = roots(game, a);
        let r = match a.key.as_str() {
            "ryujinx" => ryujinx(game, &roots),
            "cemu" => cemu(game, &roots),
            "ppsspp" => ppsspp(game, &roots),
            "dolphin" => dolphin(game, &roots),
            _ if a.game_id.as_deref() == Some("switch") => yuzu(game, a, &roots),
            _ => None,
        };
        out.extend(r);
    }
    let root = || steam::root(cfg);
    if let Some(store) = &game.store {
        if let Some(root) = root() {
            if let Some(doc) = cache.localconfig(steam::localconfig_path(&root, &store.account)) {
                // Read, and no time there: Steam counted none for this account.
                let (minutes, last) = steam_app(doc, &store.appid.to_string()).unwrap_or((0, None));
                out.push(Reading {
                    source: STEAM.into(),
                    account: store.account.clone(),
                    title: store.appid.to_string(),
                    secs: minutes * 60,
                    last_played: last,
                    only: None,
                });
            }
        }
    }
    if let Some(link) = &game.steam {
        if let Some(root) = root() {
            if let Some((minutes, last)) = cache.localconfig(steam::localconfig_path(&root, &link.account)).and_then(|doc| steam_shortcut(doc, link.appid)) {
                out.push(Reading {
                    source: STEAM.into(),
                    account: link.account.clone(),
                    title: link.appid.to_string(),
                    secs: minutes * 60,
                    last_played: last,
                    only: Some(Via::Steam),
                });
            }
        }
    }
    // Epic's count for a game its launcher installed, over every device of
    // the account, as last read.
    if game.installed_by.as_deref() == Some("epic") {
        let (epic, installed) = cache.epic.get_or_insert_with(|| {
            let c = crate::epicaccount::cache();
            let installed = if c.account.is_some() { crate::discover::epic_installed() } else { Vec::new() };
            (c, installed)
        });
        if let (Some(account), Some(app)) = (&epic.account, crate::epicaccount::app_name_in(game, installed)) {
            if let Some(secs) = epic.playtime.get(&app) {
                out.push(Reading { source: "epic".into(), account: account.account_id.clone(), title: app, secs: *secs, last_played: None, only: None });
            }
        }
    }
    // The Xbox network's count for an Xbox app game, over every device of
    // the account (consoles too), as last read.
    if crate::games::source(game).kind == crate::games::SourceKind::Xbox {
        let xbox = cache.xbox.get_or_insert_with(crate::xboxlive::cache);
        if let (Some(account), Some(t)) = (&xbox.account, crate::xboxlive::title_of(xbox, game)) {
            if let Some(minutes) = t.minutes {
                out.push(Reading {
                    source: "xbox".into(),
                    account: account.xuid.clone(),
                    title: t.title_id.clone(),
                    secs: minutes * 60,
                    last_played: t.last_played,
                    only: None,
                });
            }
        }
    }
    out
}

/// The emulator's folders on this device, as the rule and the emulator's own
/// settings say (the user's roots first), without looking for saves.
fn roots(game: &GameEntry, a: &Adapter) -> BTreeMap<String, PathBuf> {
    let mut known = spec::builtin_roots(spec::install_dir(game).as_deref());
    for (name, tpl) in &spec::effective(game).roots {
        if let Ok(p) = spec::expand_root(tpl, &known) {
            known.insert(name.clone(), p);
        }
    }
    for (name, p) in crate::emulators::config_roots(a, &known, &[]) {
        if !game.roots.contains_key(&name) {
            known.insert(name, p);
        }
    }
    known
}

// ---------------------------------------------------------------------------
// Steam

fn unix(secs: i64) -> Option<DateTime<Utc>> {
    (secs > 0).then(|| Utc.timestamp_opt(secs, 0).single()).flatten()
}

/// `Playtime` (minutes) and `LastPlayed` of the app block `key`, where it has
/// a `Playtime`.
fn steam_app(doc: &vdf::Text, key: &str) -> Option<(u64, Option<DateTime<Utc>>)> {
    let entry = doc.get("UserLocalConfigStore")?.get("Software")?.get("Valve")?.get("Steam")?.get("apps")?.get(key)?;
    let minutes = entry.get("Playtime")?.as_str()?.trim().parse().ok()?;
    let last = entry.get("LastPlayed").and_then(|v| v.as_str()).and_then(|s| s.trim().parse().ok()).and_then(unix);
    Some((minutes, last))
}

/// A shortcut's block: keyed by its app id as a signed 32-bit number (as an
/// unsigned one in what older Steam builds wrote).
fn steam_shortcut(doc: &vdf::Text, appid: u32) -> Option<(u64, Option<DateTime<Utc>>)> {
    steam_app(doc, &(appid as i32).to_string()).or_else(|| steam_app(doc, &appid.to_string()))
}

/// Minutes Steam counted for a shortcut, from the text of `localconfig.vdf`.
pub fn steam_shortcut_minutes(text: &str, appid: u32) -> Option<u64> {
    steam_shortcut(&vdf::parse_text(text).ok()?, appid).map(|(m, _)| m)
}

// ---------------------------------------------------------------------------
// Ryujinx

fn ryujinx(game: &GameEntry, roots: &BTreeMap<String, PathBuf>) -> Option<Reading> {
    let title = crate::games::switch_title(&game.saves)?;
    let id = format!("{title:016x}");
    let file = roots.get("emu")?.join("games").join(&id).join("gui").join("metadata.json");
    let (secs, last_played) = ryujinx_metadata(&std::fs::read(file).ok()?)?;
    Some(Reading { source: "ryujinx".into(), account: String::new(), title: id, secs, last_played, only: None })
}

/// Seconds played and when last, from Ryujinx's `metadata.json` of a game.
fn ryujinx_metadata(bytes: &[u8]) -> Option<(u64, Option<DateTime<Utc>>)> {
    let v: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let span = v.get("timespan_played").and_then(|s| s.as_str()).and_then(timespan).unwrap_or(0);
    // What builds before the time span wrote; they move it over when they start.
    let old = v.get("time_played").and_then(|s| s.as_f64()).filter(|s| s.is_finite() && *s > 0.0).map(|s| s as u64).unwrap_or(0);
    let last = v.get("last_played_utc").and_then(|s| s.as_str()).and_then(|s| DateTime::parse_from_rfc3339(s).ok()).map(|t| t.with_timezone(&Utc));
    Some((span.max(old), last))
}

/// Whole seconds of a .NET time span, `[-][d.]hh:mm:ss[.fffffff]`.
fn timespan(s: &str) -> Option<u64> {
    let s = s.trim();
    if s.starts_with('-') {
        return Some(0);
    }
    let mut parts = s.split(':');
    let (head, m, sec) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let (d, h) = match head.split_once('.') {
        Some((d, h)) => (d.parse::<u64>().ok()?, h.parse::<u64>().ok()?),
        None => (0, head.parse::<u64>().ok()?),
    };
    let m: u64 = m.parse().ok()?;
    let sec: u64 = sec.split('.').next()?.parse().ok()?;
    Some(((d * 24 + h) * 60 + m) * 60 + sec)
}

// ---------------------------------------------------------------------------
// The yuzu family

fn yuzu(game: &GameEntry, a: &Adapter, roots: &BTreeMap<String, PathBuf>) -> Option<Reading> {
    let title = crate::games::switch_title(&game.saves)?;
    let secs = yuzu_play_time(&roots.get("user")?.join("play_time"), title)?;
    Some(Reading { source: a.key.clone(), account: String::new(), title: format!("{title:016x}"), secs, last_played: None, only: None })
}

/// Seconds counted for `title` in the emulator's `play_time` folder: Eden's
/// `playtime.bin`, or (yuzu) every profile's `<profile>.bin` added up.
/// `None` when no file has the game.
fn yuzu_play_time(dir: &Path, title: u64) -> Option<u64> {
    let one = dir.join("playtime.bin");
    let files: Vec<PathBuf> = if one.is_file() {
        vec![one]
    } else {
        let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("bin")) && p.is_file())
            .collect();
        v.sort();
        v
    };
    files.iter().filter_map(|f| std::fs::read(f).ok()).filter_map(|b| yuzu_play_records(&b, title)).reduce(|a, b| a + b)
}

/// The seconds of `title` in one `play_time` file: records of program id and
/// seconds, each a little-endian u64, no header.
fn yuzu_play_records(bytes: &[u8], title: u64) -> Option<u64> {
    let (records, _) = bytes.as_chunks::<16>();
    let half = |r: &[u8; 16], at: usize| u64::from_le_bytes(r[at..at + 8].try_into().unwrap_or([0; 8]));
    records.iter().filter(|r| half(r, 0) == title).map(|r| half(r, 8)).max()
}

// ---------------------------------------------------------------------------
// PPSSPP and Dolphin

/// `key = value` lines of one `[section]` of an INI file (a BOM before the
/// first line is fine).
fn ini_section<'a>(text: &'a str, section: &str) -> Vec<(&'a str, &'a str)> {
    let mut inside = false;
    let mut out = Vec::new();
    for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            inside = name.eq_ignore_ascii_case(section);
        } else if let Some((k, v)) = line.split_once('=').filter(|_| inside) {
            out.push((k.trim(), v.trim()));
        }
    }
    out
}

/// The game id a PPSSPP game's save patterns name (`…/PSP/SAVEDATA/<id>*/**`).
fn psp_game_id(saves: &[String]) -> Option<String> {
    saves.iter().find_map(|s| {
        let rest = s.split("/SAVEDATA/").nth(1)?;
        let id: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
        (id.len() >= 9).then(|| id[..9].to_uppercase())
    })
}

/// Seconds and the last time played of `id` in `ppsspp.ini`'s `[PlayTime]`.
fn ppsspp_play_time(ini: &str, id: &str) -> Option<(u64, Option<DateTime<Utc>>)> {
    let (_, v) = ini_section(ini, "PlayTime").into_iter().find(|(k, _)| k.eq_ignore_ascii_case(id))?;
    let mut parts = v.split(',').map(str::trim);
    let secs = parts.next()?.parse().ok()?;
    let last = parts.next().and_then(|t| t.parse::<i64>().ok()).and_then(unix);
    Some((secs, last))
}

fn ppsspp(game: &GameEntry, roots: &BTreeMap<String, PathBuf>) -> Option<Reading> {
    let id = psp_game_id(&game.saves)?;
    let ini = std::fs::read_to_string(roots.get("emu")?.join("PSP").join("SYSTEM").join("ppsspp.ini")).ok()?;
    let (secs, last_played) = ppsspp_play_time(&ini, &id)?;
    Some(Reading { source: "ppsspp".into(), account: String::new(), title: id, secs, last_played, only: None })
}

/// What a Dolphin game's save patterns tell of its disc id: a GameCube
/// save's whole id (`<maker>-<id4>-*.gci` → `GALE01`), a Wii save's first
/// four characters (`title/0001000?/<id4 in hex>/…`).
fn dolphin_game_id(saves: &[String]) -> Option<String> {
    for s in saves {
        if let Some(file) = s.split("/Card ?/").nth(1) {
            let mut parts = file.split('-');
            if let (Some(maker), Some(id4)) = (parts.next(), parts.next()) {
                if maker.len() == 2 && id4.len() == 4 {
                    return Some(format!("{id4}{maker}").to_uppercase());
                }
            }
        }
        if let Some(rest) = s.split("/Wii/title/").nth(1) {
            let hex = rest.split('/').nth(1)?;
            let bytes: Vec<u8> = (0..hex.len()).step_by(2).filter_map(|i| hex.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok())).collect();
            if bytes.len() == 4 && bytes.iter().all(|b| b.is_ascii_alphanumeric()) {
                return Some(String::from_utf8_lossy(&bytes).to_uppercase());
            }
        }
    }
    None
}

/// Seconds of `id` in Dolphin's `TimePlayed.ini` (milliseconds there): the
/// entry with that id, or, for a four-character id, the first starting with it.
fn dolphin_play_time(ini: &str, id: &str) -> Option<(String, u64)> {
    let entries = ini_section(ini, "TimePlayed");
    let hit = entries
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(id))
        .or_else(|| (id.len() == 4).then(|| entries.iter().find(|(k, _)| k.get(..4).is_some_and(|p| p.eq_ignore_ascii_case(id)))).flatten())?;
    let ms: u64 = hit.1.parse().ok()?;
    Some((hit.0.to_uppercase(), ms / 1000))
}

fn dolphin(game: &GameEntry, roots: &BTreeMap<String, PathBuf>) -> Option<Reading> {
    let id = dolphin_game_id(&game.saves)?;
    let dir = crate::emugames::dolphin_config_dir(roots.get("emu")?)?;
    let ini = std::fs::read_to_string(dir.join("TimePlayed.ini")).ok()?;
    let (title, secs) = dolphin_play_time(&ini, &id)?;
    Some(Reading { source: "dolphin".into(), account: String::new(), title, secs, last_played: None, only: None })
}

// ---------------------------------------------------------------------------
// Cemu

fn cemu(game: &GameEntry, roots: &BTreeMap<String, PathBuf>) -> Option<Reading> {
    let settings = crate::emulators::cemu_settings(roots).and_then(|f| std::fs::read(f).ok()).map(|b| String::from_utf8_lossy(&b).into_owned());
    let cache = settings.as_deref().map(cemu_game_cache).unwrap_or_default();
    let title = wiiu_title(&game.saves).or_else(|| {
        // The game file the shortcut starts, as Cemu's game list has it.
        let file = game.args.split('"').nth(1)?.trim().to_lowercase().replace('/', "\\");
        cache.iter().find(|e| e.path.to_lowercase().replace('/', "\\") == file).map(|e| e.title)
    })?;
    let legacy = cache.iter().find(|e| e.title == title);
    let stats =
        roots.get("mlc").and_then(|m| std::fs::read(m.join("usr/save/system/pdm/80000001/PlayStats.dat")).ok()).and_then(|b| cemu_play_stats(&b, title));
    if legacy.is_none() && stats.is_none() {
        return None;
    }
    let secs = legacy.map_or(0, |e| e.secs) + stats.map_or(0, |s| s.0 * 60);
    let last_played = legacy.and_then(|e| e.last).max(stats.and_then(|s| s.1));
    Some(Reading { source: "cemu".into(), account: String::new(), title: format!("{title:016x}"), secs, last_played, only: None })
}

/// The Wii U title id of saves in `{mlc}/usr/save/<high>/<low>/…`.
fn wiiu_title(saves: &[String]) -> Option<u64> {
    saves.iter().find_map(|s| {
        let s = s.to_lowercase().replace('\\', "/");
        let rest = &s[s.find("/usr/save/")? + "/usr/save/".len()..];
        let mut parts = rest.split('/');
        let (high, low) = (parts.next()?, parts.next()?);
        let hex = |p: &str| p.len() == 8 && p.chars().all(|c| c.is_ascii_hexdigit());
        (hex(high) && hex(low)).then(|| u64::from_str_radix(&format!("{high}{low}"), 16).ok()).flatten()
    })
}

struct CemuEntry {
    title: u64,
    path: String,
    /// What Cemu 1 counted (seconds).
    secs: u64,
    last: Option<DateTime<Utc>>,
}

/// The `<GameCache>` of Cemu's `settings.xml`.
fn cemu_game_cache(text: &str) -> Vec<CemuEntry> {
    let (Some(s), Some(e)) = (text.find("<GameCache>"), text.find("</GameCache>")) else { return Vec::new() };
    if e <= s {
        return Vec::new();
    }
    let num = |block: &str, tag: &str| crate::emugames::xml_text(block, tag).and_then(|v| v.parse::<u64>().ok());
    text[s..e]
        .split("<Entry>")
        .skip(1)
        .filter_map(|block| {
            Some(CemuEntry {
                title: num(block, "title_id")?,
                path: crate::emugames::xml_text(block, "path").unwrap_or_default(),
                secs: num(block, "time_played").unwrap_or(0),
                last: num(block, "last_played").and_then(|t| unix(t as i64)),
            })
        })
        .collect()
}

/// Minutes played and the day last played of `title` in Cemu 2's
/// `PlayStats.dat`: a big-endian entry count, then entries of 0x14 bytes
/// (title id high and low, minutes played, times launched, first and last
/// day as days since 2000-01-01).
fn cemu_play_stats(bytes: &[u8], title: u64) -> Option<(u64, Option<DateTime<Utc>>)> {
    let be32 = |b: &[u8]| u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
    let count = be32(bytes.get(..4)?) as usize;
    bytes.get(4..)?.as_chunks::<0x14>().0.iter().take(count).find_map(|e| {
        let id = ((be32(&e[0..4]) as u64) << 32) | be32(&e[4..8]) as u64;
        (id == title).then(|| {
            let day = u16::from_be_bytes([e[0x10], e[0x11]]);
            let last = NaiveDate::from_ymd_opt(2000, 1, 1)
                .and_then(|d| d.checked_add_days(chrono::Days::new(day as u64)))
                .and_then(|d| d.and_hms_opt(0, 0, 0))
                .map(|t| t.and_utc())
                .filter(|_| day > 0);
            (be32(&e[8..12]) as u64, last)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{SteamLink, StoreLink};

    #[test]
    fn ppsspp_counts_seconds_and_the_last_time_played() {
        // As PPSSPP 1.19 writes it, with a BOM before the first section.
        let ini = "\u{feff}[General]\nFirstRun = False\n[PlayTime]\nULUS10509 = 423,1796076883\nUCUS98751 = 60\n[Log]\n";
        let (secs, last) = ppsspp_play_time(ini, "ULUS10509").unwrap();
        assert_eq!(secs, 423);
        assert_eq!(last.unwrap().timestamp(), 1796076883);
        assert_eq!(ppsspp_play_time(ini, "ucus98751"), Some((60, None)));
        assert!(ppsspp_play_time(ini, "NPJH50000").is_none());
        assert_eq!(psp_game_id(&["{emu}/PSP/SAVEDATA/ULUS10509*/**".to_string()]).as_deref(), Some("ULUS10509"));
    }

    #[test]
    fn dolphin_counts_milliseconds_by_disc_id() {
        let ini = "[TimePlayed]\nGALE01 = 7200000\nRMGE01 = 90500\n";
        let gc = vec!["{emu}/GC/*/Card ?/01-GALE-*.gci".to_string()];
        let wii = vec!["{emu}/Wii/title/0001000?/524d4745/data/**".to_string()];
        assert_eq!(dolphin_game_id(&gc).as_deref(), Some("GALE01"));
        assert_eq!(dolphin_game_id(&wii).as_deref(), Some("RMGE"));
        assert_eq!(dolphin_play_time(ini, "GALE01"), Some(("GALE01".into(), 7200)));
        assert_eq!(dolphin_play_time(ini, "RMGE"), Some(("RMGE01".into(), 90)), "a Wii save names four characters");
        assert!(dolphin_play_time(ini, "GZLE01").is_none());
    }

    #[test]
    fn ppsspp_and_dolphin_through_their_folders() {
        let tmp = tempfile::tempdir().unwrap();
        let memstick = tmp.path().join("PPSSPP").join("memstick");
        std::fs::create_dir_all(memstick.join("PSP/SYSTEM")).unwrap();
        std::fs::write(memstick.join("PSP/SYSTEM/ppsspp.ini"), "[PlayTime]\nULUS10509 = 3600,1796076883\n").unwrap();
        let g = GameEntry { adapter: Some("ppsspp".into()), saves: vec!["{emu}/PSP/SAVEDATA/ULUS10509*/**".into()], ..Default::default() };
        let r = ppsspp(&g, &BTreeMap::from([("emu".to_string(), memstick)])).unwrap();
        assert_eq!((r.source.as_str(), r.title.as_str(), r.secs), ("ppsspp", "ULUS10509", 3600));

        let user = tmp.path().join("Dolphin").join("User");
        std::fs::create_dir_all(user.join("Config")).unwrap();
        std::fs::write(user.join("Config/Dolphin.ini"), "[General]\n").unwrap();
        std::fs::write(user.join("Config/TimePlayed.ini"), "[TimePlayed]\nGALE01 = 7200000\n").unwrap();
        let g = GameEntry { adapter: Some("dolphin".into()), saves: vec!["{emu}/GC/*/Card ?/01-GALE-*.gci".into()], ..Default::default() };
        let r = dolphin(&g, &BTreeMap::from([("emu".to_string(), user)])).unwrap();
        assert_eq!((r.source.as_str(), r.title.as_str(), r.secs), ("dolphin", "GALE01", 7200));
    }

    #[test]
    fn time_spans() {
        assert_eq!(timespan("03:44:38.1156313"), Some(3 * 3600 + 44 * 60 + 38));
        assert_eq!(timespan("00:00:00"), Some(0));
        assert_eq!(timespan("2.01:00:05"), Some(2 * 86400 + 3600 + 5));
        assert_eq!(timespan("-00:01:00"), Some(0));
        assert_eq!(timespan("nonsense"), None);
    }

    #[test]
    fn ryujinx_metadata_old_and_new() {
        // As Ryujinx writes it now (the shape of a real file on this PC).
        let now = br#"{ "title": "MONSTER HUNTER GENERATIONS ULTIMATE", "favorite": false, "timespan_played": "03:44:38.1156313", "last_played_utc": "2026-09-29T17:40:49.1743076Z" }"#;
        let (secs, last) = ryujinx_metadata(now).unwrap();
        assert_eq!(secs, 13478);
        assert_eq!(last.unwrap().to_rfc3339(), "2026-09-29T17:40:49.174307600+00:00");
        // Never played.
        assert_eq!(ryujinx_metadata(br#"{ "title": null, "timespan_played": "00:00:00", "last_played_utc": null }"#), Some((0, None)));
        // Builds before the time span: seconds, and a local time we don't use.
        let old = br#"{ "title": "x", "favorite": false, "time_played": 7260.5, "last_played": "2023-05-01 20:00:00" }"#;
        assert_eq!(ryujinx_metadata(old), Some((7260, None)));
        assert_eq!(ryujinx_metadata(b"not json"), None);
    }

    const SETTINGS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<content>
    <mlc_path>C:\Emu\MLC</mlc_path>
    <GameCache>
        <Entry>
            <title_id>1407375153861376</title_id>
            <name>The Legend of Zelda - Breath of the Wild</name>
            <custom_name></custom_name>
            <path>C:\Games\Zelda\code\U-King.rpx</path>
            <time_played>600</time_played>
            <last_played>1790709127</last_played>
            <favorite>false</favorite>
        </Entry>
        <Entry>
            <title_id>1407375153523456</title_id>
            <name>Other</name>
            <path>C:\Games\Other\code\Other.rpx</path>
        </Entry>
    </GameCache>
</content>"#;

    fn play_stats(entries: &[(u64, u32, u16)]) -> Vec<u8> {
        let mut b = (entries.len() as u32).to_be_bytes().to_vec();
        for (id, minutes, day) in entries {
            b.extend(((id >> 32) as u32).to_be_bytes());
            b.extend((*id as u32).to_be_bytes());
            b.extend(minutes.to_be_bytes());
            b.extend(3u16.to_be_bytes());
            b.extend(9000u16.to_be_bytes());
            b.extend(day.to_be_bytes());
            b.extend(0u16.to_be_bytes());
        }
        // The rest of the fixed table is empty.
        b.extend(vec![0u8; 0x14 * 4]);
        b
    }

    #[test]
    fn cemu_counts() {
        let cache = cemu_game_cache(SETTINGS);
        assert_eq!(cache.len(), 2);
        assert_eq!((cache[0].title, cache[0].secs), (0x0005_0000_101C_9300, 600));
        assert_eq!(cache[0].last.unwrap().timestamp(), 1790709127);
        assert_eq!((cache[1].secs, cache[1].last), (0, None));
        let stats = play_stats(&[(0x0005_0000_1010_0000, 5, 9000), (0x0005_0000_101C_9300, 125, 9800)]);
        let (minutes, last) = cemu_play_stats(&stats, 0x0005_0000_101C_9300).unwrap();
        assert_eq!(minutes, 125);
        assert_eq!(last.unwrap().date_naive(), NaiveDate::from_ymd_opt(2026, 10, 31).unwrap());
        assert_eq!(cemu_play_stats(&stats, 1), None);
        assert_eq!(cemu_play_stats(&[0, 0], 1), None);
        assert_eq!(wiiu_title(&["{mlc}/usr/save/00050000/101c9300/**".into()]), Some(0x0005_0000_101C_9300));
        assert_eq!(wiiu_title(&["{emu}/saves/**".into()]), None);
    }

    #[test]
    fn reads_an_emulator_and_steam_from_their_files() {
        let tmp = tempfile::tempdir().unwrap();
        // Cemu, portable: settings next to the program, MLC where they say.
        let cemu_dir = tmp.path().join("Cemu");
        let mlc = tmp.path().join("MLC");
        std::fs::create_dir_all(&cemu_dir).unwrap();
        std::fs::create_dir_all(mlc.join("usr/save/system/pdm/80000001")).unwrap();
        std::fs::write(cemu_dir.join("settings.xml"), SETTINGS.replace(r"C:\Emu\MLC", &mlc.display().to_string())).unwrap();
        std::fs::write(mlc.join("usr/save/system/pdm/80000001/PlayStats.dat"), play_stats(&[(0x0005_0000_101C_9300, 60, 9800)])).unwrap();
        // Steam with one account: a shortcut and a game Steam installed.
        let root = tmp.path().join("Steam");
        std::fs::create_dir_all(root.join("userdata/42/config")).unwrap();
        let localconfig = r#""UserLocalConfigStore" { "Software" { "Valve" { "Steam" { "apps" {
            "-1795441852" { "Playtime2wks" "1" "Playtime" "1" }
            "813230" { "LastPlayed" "1777543494" "Playtime" "71" "cloud" { "last_sync_state" "synchronized" } }
            "2524850" { "cloud" { "last_sync_state" "synchronized" } }
        } } } } }"#;
        std::fs::write(root.join("userdata/42/config/localconfig.vdf"), localconfig).unwrap();
        let mut cfg = AppConfig::default();
        cfg.steam.root = Some(root);

        let botw = GameEntry {
            key: "botw".into(),
            adapter: Some("cemu".into()),
            exe: Some(cemu_dir.join("Cemu.exe")),
            saves: vec!["{mlc}/usr/save/00050000/101c9300/**".into()],
            steam: Some(SteamLink { account: "42".into(), appid: 2499525444, enabled: true, original: None, created: false }),
            ..Default::default()
        };
        let mut cache = Cache::default();
        let r = read(&cfg, &botw, &mut cache);
        assert_eq!(r.len(), 2);
        assert_eq!((r[0].source.as_str(), r[0].account.as_str(), r[0].title.as_str(), r[0].secs), ("cemu", "", "00050000101c9300", 600 + 3600));
        assert_eq!((r[1].source.as_str(), r[1].title.as_str(), r[1].secs, r[1].only), (STEAM, "2499525444", 60, Some(Via::Steam)));

        // Found by the game file when the saves don't say the title.
        let by_file = GameEntry { saves: vec![], args: r#"-g "C:\Games\Zelda\code\U-King.rpx""#.into(), steam: None, ..botw.clone() };
        assert_eq!(read(&cfg, &by_file, &mut cache)[0].secs, 4200);

        let store = |appid| GameEntry {
            key: "animal-well".into(),
            store: Some(StoreLink { account: "42".into(), appid, mode: Default::default(), wrapper: false, original_options: None }),
            ..Default::default()
        };
        let r = read(&cfg, &store(813230), &mut cache);
        assert_eq!((r[0].account.as_str(), r[0].title.as_str(), r[0].secs, r[0].only), ("42", "813230", 71 * 60, None));
        assert_eq!(r[0].last_played.unwrap().timestamp(), 1777543494);
        // Steam knows the game but counted nothing for this account.
        assert_eq!(read(&cfg, &store(2524850), &mut cache)[0].secs, 0);
        // A game with nothing to read.
        assert!(read(&cfg, &GameEntry { key: "x".into(), ..Default::default() }, &mut cache).is_empty());
    }

    #[test]
    fn yuzu_play_time_files() {
        const STARDEW: u64 = 0x0100_E650_02BB_8000;
        // The start of a real Eden `playtime.bin`: Stardew Valley, 52 seconds.
        let real = [0x00, 0x80, 0xbb, 0x02, 0x50, 0xe6, 0x00, 0x01, 0x34, 0, 0, 0, 0, 0, 0, 0];
        assert_eq!(yuzu_play_records(&real, STARDEW), Some(52));
        assert_eq!(yuzu_play_records(&real, 1), None);
        let record = |title: u64, secs: u64| [title.to_le_bytes(), secs.to_le_bytes()].concat();
        let two = [record(1, 5), record(STARDEW, 3600)].concat();
        assert_eq!(yuzu_play_records(&two, STARDEW), Some(3600));
        // A cut-off record at the end is left out.
        assert_eq!(yuzu_play_records(&two[..24], STARDEW), None);

        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("play_time");
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(yuzu_play_time(&dir, STARDEW), None);
        // yuzu: one file per profile, all played on this device.
        std::fs::write(dir.join("0123456789abcdef0123456789abcdef.bin"), record(STARDEW, 100)).unwrap();
        std::fs::write(dir.join("fedcba9876543210fedcba9876543210.bin"), [record(2, 9), record(STARDEW, 20)].concat()).unwrap();
        assert_eq!(yuzu_play_time(&dir, STARDEW), Some(120));
        // Eden: one file for every profile, which counts on its own.
        std::fs::write(dir.join("playtime.bin"), record(STARDEW, 52)).unwrap();
        assert_eq!(yuzu_play_time(&dir, STARDEW), Some(52));
        assert_eq!(yuzu_play_time(&dir, 2), None);
    }

    #[test]
    fn eden_from_its_user_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let exe_dir = tmp.path().join("Eden");
        std::fs::create_dir_all(exe_dir.join("user/play_time")).unwrap();
        std::fs::write(exe_dir.join("user/play_time/playtime.bin"), [0x0100_E650_02BB_8000u64.to_le_bytes(), 7260u64.to_le_bytes()].concat()).unwrap();
        let g = GameEntry {
            key: "stardew".into(),
            adapter: Some("eden".into()),
            exe: Some(exe_dir.join("eden.exe")),
            saves: vec!["{nxsave-0100e65002bb8000}/**".into(), "{nxdevice-0100e65002bb8000}/**".into()],
            ..Default::default()
        };
        let r = read(&AppConfig::default(), &g, &mut Cache::default());
        assert_eq!(
            r,
            vec![Reading { source: "eden".into(), account: String::new(), title: "0100e65002bb8000".into(), secs: 7260, last_played: None, only: None }]
        );
        // The whole emulator has no one game to count.
        assert!(read(&AppConfig::default(), &GameEntry { saves: vec![], ..g }, &mut Cache::default()).is_empty());
    }

    #[test]
    fn ryujinx_from_its_data_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let exe_dir = tmp.path().join("publish");
        let meta = exe_dir.join("portable/games/0100770008dd8000/gui");
        std::fs::create_dir_all(&meta).unwrap();
        std::fs::write(meta.join("metadata.json"), r#"{ "timespan_played": "1.00:00:10", "last_played_utc": null }"#).unwrap();
        let g = GameEntry {
            key: "mhgu".into(),
            adapter: Some("ryujinx".into()),
            exe: Some(exe_dir.join("Ryujinx.exe")),
            saves: vec!["{nxsave-0100770008dd8000}/**".into(), "{nxdevice-0100770008dd8000}/**".into()],
            ..Default::default()
        };
        let r = read(&AppConfig::default(), &g, &mut Cache::default());
        assert_eq!(
            r,
            vec![Reading { source: "ryujinx".into(), account: String::new(), title: "0100770008dd8000".into(), secs: 86410, last_played: None, only: None }]
        );
    }

    #[test]
    fn names_and_ranks() {
        assert_eq!(name(STEAM), "Steam");
        assert_eq!(name("ryujinx"), "Ryujinx");
        assert_eq!(name("cemu"), "Cemu");
        assert_eq!(name("eden"), "Eden");
        assert!(rank("cemu") > rank(STEAM));
    }
}
