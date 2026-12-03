//! Which games each device has: one small file per device,
//! `presence/<device id>.json`, that only its own device writes. It lists the
//! games in that device's library, and the games installed there that the
//! cloud has a card for but that weren't added. It holds no paths and no
//! names (the cards have those).
//!
//! Other devices read the files together with the cloud's game list
//! ([`crate::savelib::refresh`]). A game's page and the grey cards then show
//! which devices have the game, including the ones on no save line yet.
//!
//! A device writes its file when what it has changed, at most every ten
//! minutes, and once a day anyway so the others can tell it is still around.
//! Versions before 1.0 neither write nor read these files.

use crate::cloud::store::{join, Store};
use crate::cloud::CloudGame;
use crate::config::AppConfig;
use crate::discover::{self, Found};
use crate::state::{self, PresenceSeen, State};
use crate::sync::Ctx;
use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The folder of the files.
pub const DIR: &str = "presence";
/// A device writes its file at most this often…
const AT_MOST_MINUTES: i64 = 10;
/// …and at least this often, changed or not.
const AT_LEAST_HOURS: i64 = 24;

/// What one device has.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Presence {
    /// The device's id ([`crate::config::DeviceConfig::id`]).
    pub device: String,
    pub name: String,
    /// What kind of device it is ([`crate::handheld::device_kind`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// When the device wrote the file.
    pub at: Option<DateTime<Utc>>,
    pub games: Vec<Have>,
}

/// One game on a device.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Have {
    /// The game's key in the cloud ([`CloudGame::key`]). For a game in the
    /// library there it is the game's own key; for one installed but not
    /// added, it is the key of the cloud's game it was found to be.
    pub key: String,
    /// The game's card (record id), when the device knows it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub record: String,
    /// What it runs on there ([`crate::sync::platform`]).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub platform: String,
    /// In the library there. `false`: installed there, not added.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub added: bool,
}

/// A device that has a game, as a page shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DeviceHas {
    /// The device's name.
    pub device: String,
    /// What kind of device it is; empty when its file doesn't say.
    pub kind: String,
    /// What the game runs on there ([`crate::sync::platform`]).
    pub platform: String,
    /// In the library there. `false`: installed there, not added.
    pub added: bool,
}

/// The file of the device `id`.
pub fn path(id: &str) -> String {
    join(&[DIR, &format!("{id}.json")])
}

/// What this device has: every game in its library, then the games
/// installed here (`found`, the quick scan) that are one of the cloud's
/// games (`cloud`) and weren't added.
pub fn own(cfg: &AppConfig, st: &State, cloud: &[CloudGame], found: &[Found], now: DateTime<Utc>) -> Presence {
    let mut games: Vec<Have> = cfg
        .games
        .iter()
        .map(|g| Have {
            key: g.key.clone(),
            record: st.games.get(&g.key).and_then(|s| s.line.as_ref()).map(|l| l.game.clone()).or_else(|| g.record.clone()).unwrap_or_default(),
            platform: crate::sync::platform(g),
            added: true,
        })
        .collect();
    for c in cloud.iter().filter(|c| cfg.game(&c.key).is_none()) {
        // The version itself before another one of the same name.
        let here = found.iter().filter(|f| f.added_key.is_none() && !f.not_installed && fits(c, f));
        if let Some(f) = here.min_by_key(|f| !is_it(c, f)) {
            games.push(Have { key: c.key.clone(), record: String::new(), platform: found_platform(f), added: false });
        }
    }
    games.sort_by(|a, b| a.key.cmp(&b.key));
    games.dedup_by(|a, b| a.key == b.key);
    Presence { device: cfg.device.id.clone(), name: cfg.device.name.clone(), kind: Some(crate::handheld::device_kind().to_string()), at: Some(now), games }
}

/// The game `f` found here is the cloud's game `c`, the way the library
/// offers 「导入」 for it: the same title in Ludusavi's database, the same
/// rule (for an emulator, with the same saves), or the same name.
pub fn fits(c: &CloudGame, f: &Found) -> bool {
    if f.registry_only {
        return false;
    }
    let same = |a: &str, b: &str| {
        let a = discover::match_key(a);
        !a.is_empty() && a == discover::match_key(b)
    };
    is_it(c, f) || matches!((&c.ludusavi_title, &f.ludusavi_title), (Some(a), Some(b)) if same(a, b)) || same(&c.name, &f.name)
}

/// `f` is the cloud's version `c` itself: managed here under its key before,
/// or the same rule (for an emulator, with the same saves).
fn is_it(c: &CloudGame, f: &Found) -> bool {
    let emulator = c.adapter.as_deref().and_then(crate::adapters::find).is_some_and(|a| a.is_emulator());
    f.wrapped_key.as_deref() == Some(c.key.as_str())
        || f.record.as_deref() == Some(c.key.as_str())
        || (c.adapter.is_some() && c.adapter == f.adapter && (!emulator || c.saves == f.saves))
}

/// What a game found here runs on, the way [`crate::sync::platform`] says it
/// for a game in the library; a platform's own games say which platform
/// (`pc:epic`).
fn found_platform(f: &Found) -> String {
    match f.adapter.as_deref().and_then(crate::adapters::find) {
        Some(a) if a.is_emulator() => format!("emu:{}", a.key),
        Some(a) => format!("recomp:{}", a.key),
        None if f.store_appid.is_some() || f.store_game => "pc:steam".to_string(),
        None => match f.platform.as_deref().or((f.source == "xbox").then_some("xbox")) {
            Some(p) => format!("pc:{p}"),
            None => "pc".to_string(),
        },
    }
}

/// Every device's file, this device's too. A file that can't be read is
/// left out.
pub fn read_all(store: &dyn Store) -> Result<Vec<Presence>> {
    let mut out = Vec::new();
    for e in store.list(DIR)? {
        if e.is_dir || !e.name.ends_with(".json") {
            continue;
        }
        if let Some(p) = store.read(&join(&[DIR, &e.name]))?.and_then(|b| serde_json::from_slice::<Presence>(&b).ok()) {
            if !p.device.is_empty() {
                out.push(p);
            }
        }
    }
    Ok(out)
}

/// What decides whether the file must be written again: the device's name
/// and kind and its games, not the time it was written.
fn digest(p: &Presence) -> String {
    let what = serde_json::to_vec(&(&p.name, &p.kind, &p.games)).unwrap_or_default();
    blake3::hash(&what).to_hex()[..16].to_string()
}

/// The cloud the file was written to, as a short hash of its settings: the
/// file is written again in another cloud.
fn scope_of(cfg: &AppConfig) -> String {
    let what = serde_json::to_vec(&cfg.cloud).unwrap_or_default();
    blake3::hash(&what).to_hex()[..16].to_string()
}

/// The file must be written now: never written to this cloud, what it says
/// changed (and the last write is ten minutes old), or a day has passed.
pub fn due(seen: &PresenceSeen, digest: &str, scope: &str, now: DateTime<Utc>) -> bool {
    let Some(at) = seen.at.filter(|_| seen.scope == scope) else { return true };
    let age = now - at;
    (seen.digest != digest && age >= Duration::minutes(AT_MOST_MINUTES)) || age >= Duration::hours(AT_LEAST_HOURS)
}

/// Write this device's file `p` to the cloud if it is due ([`due`]).
/// Whether it was written.
pub fn publish(cfg: &AppConfig, store: &dyn Store, p: &Presence, now: DateTime<Utc>) -> Result<bool> {
    let (digest, scope) = (digest(p), scope_of(cfg));
    if !due(&state::load().presence, &digest, &scope, now) {
        return Ok(false);
    }
    store.write(&path(&p.device), &serde_json::to_vec_pretty(p)?)?;
    state::update(|s| s.presence = PresenceSeen { digest, scope, at: Some(now) })?;
    Ok(true)
}

/// Work out what this device has (the quick scan of the platforms' records
/// and emulators' folders) and write it when that is due. Without a cloud,
/// nothing.
pub fn refresh_own(ctx: &Ctx) -> Result<bool> {
    if !ctx.has_cloud() {
        return Ok(false);
    }
    let now = Utc::now();
    // Not scanned while nothing could be written anyway.
    let seen = state::load().presence;
    if seen.at.is_some_and(|at| seen.scope == scope_of(&ctx.cfg) && now - at < Duration::minutes(AT_MOST_MINUTES)) {
        return Ok(false);
    }
    let found = discover::quick(&ctx.cfg);
    let cached = crate::savelib::cached(&ctx.cfg);
    let p = own(&ctx.cfg, &state::load(), &cached.games, &found, now);
    publish(&ctx.cfg, ctx.cloud()?.files(), &p, now)
}

/// The devices other than `own_id` that have the game `key`, or the same
/// card `record`, from their files (`list`). One for each device: a game in
/// its library before one only installed there.
pub fn others_with(list: &[Presence], own_id: &str, key: &str, record: Option<&str>) -> Vec<DeviceHas> {
    let mut out: Vec<DeviceHas> = Vec::new();
    for p in list.iter().filter(|p| p.device != own_id) {
        let mut have: Vec<&Have> = p.games.iter().filter(|h| h.key == key || record.is_some_and(|r| !r.is_empty() && h.record == r)).collect();
        // In its library before only installed; the version itself before another one on its card.
        have.sort_by_key(|h| (!h.added, h.key != key));
        if let Some(h) = have.first() {
            out.push(DeviceHas { device: p.name.clone(), kind: p.kind.clone().unwrap_or_default(), platform: h.platform.clone(), added: h.added });
        }
    }
    out.sort_by(|a, b| b.added.cmp(&a.added).then_with(|| a.device.cmp(&b.device)));
    out
}

/// How many games each device has in its library and how many more it has
/// installed, by device id.
pub fn counts(list: &[Presence]) -> std::collections::BTreeMap<String, (usize, usize)> {
    list.iter()
        .map(|p| {
            let added = p.games.iter().filter(|h| h.added).count();
            (p.device.clone(), (added, p.games.len() - added))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::GameEntry;

    fn cloud_game(key: &str, name: &str) -> CloudGame {
        CloudGame {
            key: key.into(),
            name: name.into(),
            title: None,
            adapter: None,
            saves: Vec::new(),
            exclude: Vec::new(),
            wait_for: Vec::new(),
            roots: Default::default(),
            ludusavi_title: None,
            source: None,
            ids: Vec::new(),
            game: None,
            playtime_fix: Default::default(),
        }
    }

    fn found(name: &str) -> Found {
        Found { name: name.into(), match_key: discover::match_key(name), source: "epic".into(), platform: Some("epic".into()), ..Default::default() }
    }

    #[test]
    fn a_device_has_its_library_and_the_cloud_games_installed_there() {
        let mut cfg = AppConfig::default();
        cfg.device.id = "desk".into();
        cfg.device.name = "Desk".into();
        cfg.games.push(GameEntry { key: "hollow".into(), name: "Hollow Knight".into(), record: Some("card-1".into()), ..Default::default() });
        let cloud = vec![cloud_game("hollow", "Hollow Knight"), cloud_game("hades", "Hades"), cloud_game("celeste", "Celeste")];
        let mut gone = found("Celeste");
        gone.not_installed = true;
        let mut added = found("Hollow Knight");
        added.added_key = Some("hollow".into());
        let now = Utc::now();
        let p = own(&cfg, &State::default(), &cloud, &[found("HADES™"), gone, added, found("Unknown Game")], now);
        assert_eq!(p.device, "desk");
        assert_eq!(p.at, Some(now));
        assert_eq!(
            p.games,
            vec![
                Have { key: "hades".into(), record: String::new(), platform: "pc:epic".into(), added: false },
                Have { key: "hollow".into(), record: "card-1".into(), platform: "pc".into(), added: true },
            ],
            "Celeste is only saves here; the unknown game isn't the cloud's"
        );
    }

    #[test]
    fn an_emulator_game_needs_the_same_rule_and_saves() {
        let mut c = cloud_game("dolphin-gale01", "Melee");
        c.adapter = Some("dolphin".into());
        c.saves = vec!["{emu}/GC/*/Card ?/01-GALE-*.gci".into()];
        let mut f = Found { name: "Super Smash Bros. Melee".into(), adapter: Some("dolphin".into()), saves: c.saves.clone(), ..Default::default() };
        assert!(fits(&c, &f));
        assert_eq!(found_platform(&f), "emu:dolphin");
        f.saves = vec!["{emu}/GC/*/Card ?/01-GZLE-*.gci".into()];
        assert!(!fits(&c, &f), "another Dolphin game");
        f.registry_only = true;
        f.saves = c.saves.clone();
        assert!(!fits(&c, &f), "only an uninstall entry");
    }

    #[test]
    fn the_file_is_written_when_it_changed_ten_minutes_on_or_once_a_day() {
        let now = Utc::now();
        let never = PresenceSeen::default();
        assert!(due(&never, "a", "cloud", now));
        let seen = PresenceSeen { digest: "a".into(), scope: "cloud".into(), at: Some(now - Duration::minutes(3)) };
        assert!(!due(&seen, "a", "cloud", now), "nothing changed");
        assert!(!due(&seen, "b", "cloud", now), "changed, but written three minutes ago");
        assert!(due(&seen, "b", "cloud", now + Duration::minutes(8)));
        assert!(due(&seen, "a", "other cloud", now), "another cloud");
        assert!(due(&seen, "a", "cloud", now + Duration::hours(24)), "a day on");
    }

    #[test]
    fn other_devices_with_a_game_by_key_or_card() {
        let have = |key: &str, record: &str, added: bool| Have { key: key.into(), record: record.into(), platform: "pc".into(), added };
        let list = vec![
            Presence { device: "desk".into(), name: "Desk".into(), games: vec![have("hollow", "card-1", true)], ..Default::default() },
            Presence {
                device: "deck".into(),
                name: "Deck".into(),
                kind: Some("deck".into()),
                games: vec![have("hollow-epic", "card-1", true)],
                ..Default::default()
            },
            Presence { device: "lap".into(), name: "Laptop".into(), games: vec![have("hollow", "", false), have("hades", "", false)], ..Default::default() },
        ];
        let out = others_with(&list, "desk", "hollow", Some("card-1"));
        assert_eq!(out.iter().map(|d| (d.device.as_str(), d.added)).collect::<Vec<_>>(), vec![("Deck", true), ("Laptop", false)]);
        assert_eq!(out[0].kind, "deck");
        assert!(others_with(&list, "desk", "hades", None).iter().all(|d| d.device == "Laptop" && !d.added));
        assert_eq!(counts(&list)["lap"], (0, 2));
    }
}
