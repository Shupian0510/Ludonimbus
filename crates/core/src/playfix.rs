//! The user's corrections to a game's playtime (the game page's playtime
//! panel): a clock counted for it that isn't its own (another game's Steam
//! app, an emulator's other title) is left out of the total, and a count
//! Ludonimbus didn't match (a store game's app, an emulator title whose id
//! the saves don't say) is added. They are kept with the game
//! ([`GameEntry::playtime_fix`]) and in the cloud's card, so every device
//! counts the same ([`crate::savelib::refresh`] takes a newer one over).
//!
//! A clock left out is left out of the total wherever it was read
//! ([`crate::playtime::summary_of`]); its sessions are Ludonimbus's own time
//! again. A title added is read with the game's other clocks on every device
//! that can read it ([`crate::playclock::read`]): an account's count (Steam,
//! Epic, Xbox) once for all devices, an emulator's on the device it runs on.

use crate::config::{self, AppConfig, GameEntry, PlaytimeLink};
use crate::{playclock, playtime, savelib};
use anyhow::{anyhow, Result};
use serde::Serialize;
use std::collections::HashSet;
use ts_rs::TS;

/// The clocks not counted for the game whose versions are `keys`: what any
/// of them says, on this device or in the cloud's card.
pub fn excluded(cfg: &AppConfig, keys: &[String]) -> HashSet<String> {
    let mut out: HashSet<String> = cfg.games.iter().filter(|g| keys.contains(&g.key)).flat_map(|g| g.playtime_fix.excluded.iter().cloned()).collect();
    let cards = savelib::cached(cfg);
    out.extend(cards.games.iter().filter(|c| keys.contains(&c.key) && cfg.game(&c.key).is_none()).flat_map(|c| c.playtime_fix.excluded.iter().cloned()));
    out
}

/// Change a game's corrections, mark the cloud's card to be written again,
/// and read its clocks again (a title added counts at once).
fn change(key: &str, f: impl FnOnce(&mut config::PlaytimeFix)) -> Result<GameEntry> {
    let g = crate::games::update_game(key, |g| {
        f(&mut g.playtime_fix);
        g.playtime_fix.at = Some(chrono::Utc::now());
        Ok(())
    })?;
    let _ = crate::state::update_game(key, |s| s.cloud_def_uploaded = false);
    Ok(g)
}

/// Count the clock `id` for the game `key` again, or (`on`) not.
pub fn set_excluded(key: &str, id: &str, on: bool) -> Result<()> {
    change(key, |f| {
        f.excluded.retain(|x| x != id);
        if on {
            f.excluded.push(id.to_string());
        }
    })?;
    Ok(())
}

/// Count `link` (a title of a platform) for the game `key`, or stop. Its
/// clock is read now, or (stopped) taken out of this device's log.
pub fn set_linked(cfg: &AppConfig, key: &str, link: &PlaytimeLink, on: bool) -> Result<()> {
    let link = PlaytimeLink { source: link.source.trim().to_string(), title: link.title.trim().to_string() };
    if link.source.is_empty() || link.title.is_empty() {
        return Err(anyhow!(crate::tr!("没有选要算上的游戏", "No title was picked to count")));
    }
    let g = change(key, |f| {
        f.linked.retain(|l| !(l.source == link.source && l.title.eq_ignore_ascii_case(&link.title)));
        if on {
            f.linked.push(link.clone());
        }
    })?;
    if on {
        playtime::refresh(cfg, &g, &mut playclock::Cache::default())?;
    } else {
        playtime::forget_clock(key, &link.source, &link.title)?;
    }
    Ok(())
}

/// Name the clocks of `detail` (the game `key`'s) after what their
/// platforms call their titles: Steam's installed games and shortcuts, the
/// Xbox network's titles, Ryujinx's game list. Read when the panel opens.
pub fn name_titles(cfg: &AppConfig, key: &str, detail: &mut playtime::Detail) {
    let Some(g) = cfg.game(key) else { return };
    let mut cache = playclock::Cache::default();
    let mut names: std::collections::HashMap<(String, String), String> = std::collections::HashMap::new();
    let sources: HashSet<String> = detail.clocks.iter().map(|c| c.source.clone()).collect();
    for s in sources {
        for t in playclock::titles(cfg, g, &s, &mut cache) {
            if let Some(n) = t.name {
                names.insert((s.clone(), t.title.to_lowercase()), n);
            }
        }
    }
    let keys = playtime::Games::load(cfg).versions(key);
    let links: Vec<&PlaytimeLink> = cfg.games.iter().filter(|g| keys.contains(&g.key)).flat_map(|g| g.playtime_fix.linked.iter()).collect();
    for c in &mut detail.clocks {
        c.title_name = names.get(&(c.source.clone(), c.title.to_lowercase())).cloned();
        c.linked = links.iter().any(|l| l.source == c.source && l.title.eq_ignore_ascii_case(&c.title));
    }
}

/// A title the playtime panel offers to count for a game.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "PlaytimeCandidate")]
pub struct Candidate {
    pub source: String,
    pub title: String,
    /// What it is called, where the platform's files say it.
    pub name: Option<String>,
    pub secs: u64,
}

/// A platform whose titles can be counted for a game here.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "PlaytimeLinkSource")]
pub struct LinkSource {
    pub source: String,
    pub name: String,
}

/// The platforms whose titles can be counted for the game `key` on this
/// device ([`playclock::link_sources`]).
pub fn sources(cfg: &AppConfig, key: &str) -> Vec<LinkSource> {
    cfg.game(key)
        .map(|g| playclock::link_sources(cfg, g))
        .unwrap_or_default()
        .into_iter()
        .map(|s| LinkSource { name: playclock::name(&s), source: s })
        .collect()
}

/// The titles of `source` that could be counted for the game `key`: the
/// ones that platform counted time for, but not those counted for it
/// already. Most played first.
pub fn candidates(cfg: &AppConfig, key: &str, source: &str) -> Result<Vec<Candidate>> {
    let g = cfg.require_game(key)?;
    let keys = playtime::Games::load(cfg).versions(key);
    let counted: HashSet<String> =
        playtime::detail_of(cfg, &keys).clocks.into_iter().filter(|c| c.source == source && !c.excluded).map(|c| c.title.to_lowercase()).collect();
    Ok(playclock::titles(cfg, g, source, &mut playclock::Cache::default())
        .into_iter()
        .filter(|t| !counted.contains(&t.title.to_lowercase()))
        .map(|t| Candidate { source: source.to_string(), title: t.title, name: t.name, secs: t.secs })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A PSP game whose saves name one disc, played under another too: the
    /// other is offered and, counted, adds its time; its own clock left out
    /// counts nothing; the title no longer counted is gone again.
    #[test]
    fn a_title_counted_and_a_clock_left_out() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = crate::paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", tmp.path().join("home"));
        let emu = tmp.path().join("ppsspp");
        std::fs::create_dir_all(emu.join("PSP").join("SYSTEM")).unwrap();
        std::fs::write(emu.join("PSP").join("SYSTEM").join("ppsspp.ini"), "[PlayTime]\nULUS10391 = 5400,0\nNPJH50001 = 60,0\n").unwrap();
        let game = GameEntry {
            key: "kh".into(),
            name: "Kingdom Hearts".into(),
            adapter: Some("ppsspp".into()),
            roots: [("emu".to_string(), emu.display().to_string())].into(),
            saves: vec!["{emu}/PSP/SAVEDATA/ULUS10391*/**".into()],
            ..Default::default()
        };
        config::update(|c| {
            c.device.id = "pc".into();
            c.device.name = "PC".into();
            c.games = vec![game.clone()];
            Ok(())
        })
        .unwrap();
        let cfg = config::load().unwrap();
        playtime::refresh(&cfg, &game, &mut playclock::Cache::default()).unwrap();
        let keys = vec!["kh".to_string()];
        assert_eq!(playtime::detail_of(&cfg, &keys).total_secs, 5400);
        assert_eq!(sources(&cfg, "kh").iter().map(|s| s.source.as_str()).collect::<Vec<_>>(), ["ppsspp"]);
        let offered = candidates(&cfg, "kh", "ppsspp").unwrap();
        assert_eq!(offered.iter().map(|c| c.title.as_str()).collect::<Vec<_>>(), ["NPJH50001"], "its own title is counted already");

        let link = PlaytimeLink { source: "ppsspp".into(), title: "NPJH50001".into() };
        set_linked(&cfg, "kh", &link, true).unwrap();
        let cfg = config::load().unwrap();
        assert_eq!(playtime::detail_of(&cfg, &keys).total_secs, 5460);

        let own = playtime::detail_of(&cfg, &keys).clocks.into_iter().find(|c| c.title == "ULUS10391").unwrap();
        assert_eq!(own.id, playtime::clock_key("ppsspp", "@pc", "ULUS10391"));
        set_excluded("kh", &own.id, true).unwrap();
        let cfg = config::load().unwrap();
        let d = playtime::detail_of(&cfg, &keys);
        assert_eq!(d.total_secs, 60);
        assert!(d.clocks.iter().any(|c| c.excluded && c.title == "ULUS10391"), "still shown, not counted");
        assert_eq!(playtime::summary_of(&cfg, &keys).total_secs, 60, "the library's total too");

        set_linked(&cfg, "kh", &link, false).unwrap();
        set_excluded("kh", &own.id, false).unwrap();
        let cfg = config::load().unwrap();
        assert_eq!(playtime::detail_of(&cfg, &keys).total_secs, 5400);
        let fix = &cfg.game("kh").unwrap().playtime_fix;
        assert!(fix.linked.is_empty() && fix.excluded.is_empty() && fix.at.is_some(), "a change of its own, for the other devices to take");
    }
}
