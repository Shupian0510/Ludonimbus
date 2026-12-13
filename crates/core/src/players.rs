//! The saves of the players of a Switch, as something to convert from
//! (「存档转换」, [`crate::transfer`]).
//!
//! What a Switch uploads goes to its player's line on the game's card
//! ([`crate::nxlan::user_line`]), which no game in the library follows: the
//! cloud's game that stands for the Switch there (`nx-<title id>`) has no
//! saves of its own. Each such line is listed with the game of the library
//! it is of ([`list`]). Where the key of a version is asked for (the source
//! of a conversion, the versions there are), its line key
//! ([`crate::cloud::client::line_key`]) names it, and [`def`] says which
//! game that is.

use crate::cloud::client::{line_key, split_line_key};
use crate::cloud::{library, v2, Cloud, CloudGame};
use crate::savelib::{self, SaveFormat};
use crate::sync::Ctx;
use anyhow::Result;
use serde::Serialize;
use std::collections::HashMap;
use ts_rs::TS;

/// The saves a player of a Switch has of a game.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "PlayerSaves")]
pub struct Player {
    /// The line key: what names them as a source.
    pub key: String,
    /// The game, as its card calls it.
    pub name: String,
    /// The player, as the line is called: "Switch · Ann".
    pub player: String,
    /// The game in the library they are of (its family, as
    /// `GameView.family`).
    pub family: String,
    /// What the saves are, as `GameView.format`.
    pub format: SaveFormat,
    /// The version they are in the 「同步」 row (`SyncVersion.id`).
    pub version: String,
    /// The game in the library that stands for the Switch and has no saves
    /// of its own, only its players': they are listed instead of it.
    pub instead_of: Option<String>,
}

/// The title a line of the Switch's files is of ([`v2::Line::def`]).
fn title_of(line: &v2::Line) -> Option<u64> {
    u64::from_str_radix(line.def.as_deref()?.strip_prefix("nx:")?, 16).ok()
}

/// The game the line `line` of `card` holds saves of, under the key `key`.
fn game_of(card: &v2::GameRecord, line: &v2::Line, key: &str) -> Option<CloudGame> {
    let def = crate::nxlan::switch_def(title_of(line)?, card.name.clone());
    Some(CloudGame { key: key.to_string(), source: line.name.clone(), ..def })
}

/// The game a line key names the player's saves of. `None` for any other
/// key.
pub fn def(cloud: &Cloud, key: &str) -> Result<Option<CloudGame>> {
    if split_line_key(key).is_none() {
        return Ok(None);
    }
    let (Some(card), place) = (cloud.card(key)?, cloud.place(key)?) else { return Ok(None) };
    Ok(card.lines.iter().find(|l| library::reads(l, place.dir())).and_then(|l| game_of(&card, l, key)))
}

/// The saves of every player of a Switch whose game is in the library (here
/// or only in the cloud, as this device last listed the cloud's games).
pub fn list(ctx: &Ctx) -> Result<Vec<Player>> {
    if !ctx.has_cloud() || ctx.cloud()?.is_legacy()? {
        return Ok(Vec::new());
    }
    let library = ctx.cloud()?.library()?;
    let cached = savelib::cached(&ctx.cfg);
    let families = savelib::index(&ctx.cfg, &cached.games);
    let here = ctx.cfg.games.iter().map(|g| (&g.key, g.record.as_deref(), savelib::ids(g)));
    let there = cached.games.iter().filter(|c| ctx.cfg.game(&c.key).is_none()).map(|c| (&c.key, None, savelib::cloud_ids(c)));
    // The family of the games on a card, and of the ones with an id.
    let (mut on_card, mut by_id) = (HashMap::new(), HashMap::new());
    for (key, record, ids) in here.chain(there) {
        let Some(family) = families.get(key) else { continue };
        if let Some(card) = library::resolve(&library.records, record.unwrap_or(key)) {
            on_card.entry(card.id.as_str()).or_insert(family);
        }
        for id in ids {
            by_id.entry(id).or_insert(family);
        }
    }
    let mut out = Vec::new();
    for card in library::live(&library.records) {
        // Another version's saves in the Switch's files: an emulator's, or
        // what 0.6 kept of the game. The line a Switch began the card with
        // stays empty.
        let others = card.lines.iter().any(|l| l.format == "nx" && !library::is_player_line(l) && l.kind.as_deref() != Some("switch"));
        for line in card.lines.iter().filter(|l| library::is_player_line(l)) {
            let key = line_key(&card.id, &line.id);
            let Some(game) = game_of(card, line, &key) else { continue };
            let family = on_card.get(card.id.as_str()).copied().or_else(|| savelib::cloud_ids(&game).iter().find_map(|id| by_id.get(id).copied()));
            let Some(family) = family else { continue };
            let stands = title_of(line).map(|t| format!("nx-{t:016x}")).filter(|k| !others && ctx.cfg.game(k).is_none());
            out.push(Player {
                name: card.name.clone(),
                player: line.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "Switch".to_string()),
                family: family.clone(),
                format: savelib::format_of(&savelib::entry_of(&game)),
                version: line.path.clone(),
                instead_of: stands,
                key,
            });
        }
    }
    Ok(out)
}
