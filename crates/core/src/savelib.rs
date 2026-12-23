//! The save library: games as the user thinks of them, whatever they run on
//! (docs/archive/plan-phase5.md §5).
//!
//! A library entry is one version of a game (its Steam, Xbox or emulator
//! version…) with its own saves in the cloud (`games/<key>/`). Entries that
//! are the same game share an id ([`ids`]) or a link the user made
//! ([`GameEntry::game`]): the library shows them as one game, and saves can
//! be applied from one version to another ([`crate::transfer`]). Games the
//! cloud has but this device doesn't come from a local copy of the cloud's
//! game list ([`cached`]), so the library can show them offline too.

use crate::cloud::v2::Who;
use crate::cloud::whose::{self, Kin};
use crate::cloud::{Cloud, CloudGame};
use crate::config::{self, AppConfig, CloudConfig, GameEntry};
use crate::{adapters, crosssaves, discover, games, paths, spec, state, util, xbox};
use anyhow::{anyhow, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use ts_rs::TS;

/// A [`GameEntry::game`] value that keeps an entry apart from all others.
pub const SOLO: &str = "solo:";

/// Which versions can use each other's saves: only versions with the same
/// save format are one game in the library. PC versions (Steam, Epic, GOG,
/// the Xbox app, hand-added games) are `pc`; an emulator's games go by the
/// console it emulates (Ryujinx, Eden… and the Switch itself are all
/// `switch`); a recompilation or port is alone. A game's Wii U and Switch
/// versions are two games here: their saves don't carry over. Games whose
/// saves are the same on several platforms have a rule in
/// `rules/games/` ([`crosssaves`]), which joins their versions
/// across scopes.
pub fn save_scope(g: &GameEntry) -> String {
    match g.adapter.as_deref().and_then(adapters::find) {
        // `rom`: RetroArch, many consoles under one rule.
        Some(a) if a.is_emulator() => match a.game_id.as_deref() {
            Some(id) if id != "rom" => id.to_string(),
            _ => a.key.clone(),
        },
        Some(a) => a.key.clone(),
        None if games::switch_console(&g.saves) => "switch".into(),
        None => "pc".into(),
    }
}

/// Every scope [`save_scope`] can give: `pc`, `switch`, each emulator's game
/// id (`gc-wii`, `psp`…) or its key when it has none (or `rom`), and the key
/// of every other rule (recompilations, ports).
pub fn known_scopes() -> std::collections::BTreeSet<String> {
    let mut out: std::collections::BTreeSet<String> = ["pc", "switch"].into_iter().map(String::from).collect();
    for a in adapters::builtin() {
        let scope = match a.game_id.as_deref() {
            Some(id) if a.is_emulator() && id != "rom" => id.to_string(),
            _ => a.key.clone(),
        };
        out.insert(scope);
    }
    out
}

/// What identifies a game among versions with the same save format
/// ([`save_scope`]): its Switch title id, its title in Ludusavi's database
/// (the same for its Steam, Epic, GOG and Xbox versions), its Xbox package,
/// and its name. Entries sharing one are versions of the same game. A
/// version a [`crosssaves`] rule covers also gets `fmt:<rule>`, which its
/// versions on other platforms share.
pub fn ids(g: &GameEntry) -> Vec<String> {
    let mut out = Vec::new();
    let scope = save_scope(g);
    // By the name its sources know it by: a rename doesn't part it from its other versions.
    push_common(&mut out, &g.saves, g.ludusavi_title.as_deref(), games::match_name(g), &scope);
    if let Some(p) = g.exe.as_deref().and_then(xbox::package_name) {
        out.push(format!("xbox:{}", p.to_lowercase()));
    }
    // Added as another game's recompilation, going by a program name they
    // share: its saves are not the ones the rule is about.
    let mistaken = || adapters::find(&scope).zip(g.exe.as_deref()).is_some_and(|(a, exe)| adapters::mistaken(a, exe));
    if !mistaken() {
        push_format(&mut out, &scope);
    }
    out
}

/// [`ids`] of a game known from the cloud: the ones its device worked out
/// (an Xbox package can only be read there), with the rest worked out again
/// from the definition (another version of Ludonimbus may have made them
/// differently, or known other rules).
pub fn cloud_ids(cg: &CloudGame) -> Vec<String> {
    let mut out: Vec<String> = cg.ids.iter().filter(|i| !i.starts_with("name:") && !i.starts_with("fmt:")).cloned().collect();
    let mut again = Vec::new();
    let scope = save_scope(&entry_of(cg));
    push_common(&mut again, &cg.saves, cg.ludusavi_title.as_deref(), cg.title.as_deref().unwrap_or(&cg.name), &scope);
    for id in again {
        if !out.contains(&id) {
            out.push(id);
        }
    }
    push_format(&mut out, &scope);
    out
}

/// `fmt:<rule>` when a cross-platform rule covers a version with these ids.
fn push_format(out: &mut Vec<String>, scope: &str) {
    if let Some(r) = crosssaves::rule_for_ids(out, scope) {
        out.push(format!("fmt:{}", r.id));
    }
}

/// Whether the cloud's game `c` is this very version of the game `g`: the
/// same game, on the same kind of thing (the same emulator or port, a PC
/// game that keeps its saves the way this one does: the Xbox app's keeps
/// them in containers of its own, as the devices that have it say).
pub fn is_version(cached: &Cached, c: &CloudGame, g: &GameEntry) -> bool {
    let theirs = entry_of(c);
    let rule = |a: &Option<String>| a.as_deref().map(str::to_lowercase);
    if rule(&theirs.adapter) != rule(&g.adapter) || save_scope(&theirs) != save_scope(g) {
        return is_added_another_way(cached, c, &theirs, g);
    }
    let known = cloud_ids(c);
    if !ids(g).iter().any(|i| known.contains(i)) {
        return false;
    }
    let xbox = |p: &str| p == "pc:xbox";
    let mine = xbox(&crate::sync::platform(g));
    // Its own save line says which platform's it is, else the devices that have it.
    if let Some(kind) = cached.own_kind(&c.key).filter(|k| matches!(*k, "steam" | "epic" | "gog" | "xbox")) {
        return (kind == "xbox") == mine;
    }
    let mut said = cached.presence.iter().flat_map(|p| &p.games).filter(|h| h.key == c.key && h.added && !h.platform.is_empty()).peekable();
    said.peek().is_none() || said.any(|h| xbox(&h.platform) == mine)
}

/// `theirs`, the cloud's `c`, and `g` are one game that its rule found on one
/// device and the user added by hand on the other: the same saves in the same
/// folder.
fn is_added_another_way(cached: &Cached, c: &CloudGame, theirs: &GameEntry, g: &GameEntry) -> bool {
    let name = |e: &GameEntry| discover::match_key(e.title.as_deref().unwrap_or(&e.name));
    let mut who = Who::of(theirs);
    if let Some(kind) = cached.own_kind(&c.key) {
        who.kind = kind.to_string();
    }
    // Short names ("Ys", "Rez") match too much.
    name(g).chars().count() >= 3 && name(g) == name(theirs) && whose::kin(&who, &Who::of(g)) == Kin::Same
}

fn push_common(out: &mut Vec<String>, saves: &[String], ludusavi: Option<&str>, name: &str, scope: &str) {
    if let Some(t) = games::switch_title(saves) {
        out.push(format!("nx:{t:016X}"));
    }
    if let Some(t) = ludusavi.map(str::trim).filter(|t| !t.is_empty() && scope == "pc") {
        out.push(format!("ludusavi:{}", t.to_lowercase()));
    }
    // Short names ("Ys", "Rez") match too much.
    let k = discover::match_key(name);
    if k.chars().count() >= 3 {
        out.push(format!("name:{scope}:{k}"));
    }
    // A recompilation or port is one game, whatever the name says
    // (`rules/games` covers it by `adapter:<key>`, as the cloud's records do).
    if adapters::find(scope).is_some_and(|a| !a.is_emulator()) {
        out.push(format!("adapter:{scope}"));
    }
}

/// One library entry for [`families`]: a game on this device or one only
/// the cloud has.
pub struct Member<'a> {
    pub key: &'a str,
    pub ids: Vec<String>,
    pub game: Option<&'a str>,
}

impl<'a> Member<'a> {
    pub fn local(g: &'a GameEntry) -> Self {
        Member { key: &g.key, ids: ids(g), game: g.game.as_deref() }
    }
    pub fn cloud(cg: &'a CloudGame) -> Self {
        Member { key: &cg.key, ids: cloud_ids(cg), game: cg.game.as_deref() }
    }
}

/// Which game each entry is a version of: key → the smallest key among the
/// versions of that game. Entries that share an id or a link are the same
/// game; an entry the user kept apart (`solo:…`) is only itself.
pub fn families(members: &[Member]) -> HashMap<String, String> {
    let mut parent: Vec<usize> = (0..members.len()).collect();
    fn find(p: &mut [usize], i: usize) -> usize {
        let mut r = i;
        while p[r] != r {
            r = p[r];
        }
        let mut i = i;
        while p[i] != r {
            let next = p[i];
            p[i] = r;
            i = next;
        }
        r
    }
    let mut first: HashMap<String, usize> = HashMap::new();
    for (i, m) in members.iter().enumerate() {
        let solo = m.game.is_some_and(|g| g.starts_with(SOLO));
        let keys: Vec<String> = match m.game {
            Some(g) if solo => vec![format!("game:{g}")],
            Some(g) => std::iter::once(format!("game:{g}")).chain(m.ids.iter().cloned()).collect(),
            None => m.ids.clone(),
        };
        for k in keys {
            match first.get(&k) {
                Some(&j) => {
                    let (a, b) = (find(&mut parent, i), find(&mut parent, j));
                    parent[a] = b;
                }
                None => {
                    first.insert(k, i);
                }
            }
        }
    }
    let mut root_key: HashMap<usize, &str> = HashMap::new();
    for (i, m) in members.iter().enumerate() {
        let r = find(&mut parent, i);
        root_key.entry(r).and_modify(|cur| *cur = (*cur).min(m.key)).or_insert(m.key);
    }
    (0..members.len())
        .map(|i| {
            let r = find(&mut parent, i);
            (members[i].key.to_string(), root_key[&r].to_string())
        })
        .collect()
}

/// Families of everything in the library: this device's games and the
/// cloud's games this device doesn't have.
pub fn index(cfg: &AppConfig, cloud: &[CloudGame]) -> HashMap<String, String> {
    let mut members: Vec<Member> = cfg.games.iter().map(Member::local).collect();
    members.extend(cloud.iter().filter(|c| cfg.game(&c.key).is_none()).map(Member::cloud));
    families(&members)
}

// ---------------------------------------------------------------------------
// The cloud's game list, kept on this device

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Cached {
    pub fetched_at: Option<DateTime<Utc>>,
    /// The cloud the list is from; a list from another cloud is ignored.
    pub scope: String,
    pub games: Vec<CloudGame>,
    /// The tags of the cloud's cards, by record id: the collection's shelves
    /// ([`crate::shelf`]). Only cards that have any.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub tags: BTreeMap<String, Vec<String>>,
    /// What kinds of installs began the cards' save lines, by record id
    /// ([`crate::cloud::Cloud::record_kinds`]): which platform a game only
    /// the cloud has was saved on.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub kinds: BTreeMap<String, Vec<String>>,
    /// What kind of install began each save line, by the line's folder
    /// ([`crate::cloud::Cloud::line_kinds`]).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub line_kinds: BTreeMap<String, String>,
    /// Which games each device has, this one's too ([`crate::presence`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub presence: Vec<crate::presence::Presence>,
    /// What is chosen for the library's collections ([`crate::collections`]);
    /// `None`: this device hasn't looked in this cloud yet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collections: Option<crate::collections::Choices>,
}

impl Cached {
    /// What kind of install began the game's own save line: the one in the
    /// folder named after its key. Its card may have other versions' lines
    /// too (a game's Steam and Xbox versions are one card).
    pub fn own_kind(&self, key: &str) -> Option<&str> {
        self.line_kinds.get(&crate::cloud::v2::line_dir(key, crate::cloud::library::MAIN_LINE)).map(String::as_str)
    }

    /// The kind of install the game's saves are from: its own line's, else
    /// what the lines of its card say when they all say the same.
    fn kind_of(&self, cfg: &AppConfig, key: &str) -> Option<String> {
        if let Some(own) = self.own_kind(key) {
            return Some(own.to_string());
        }
        match self.kinds.get(&crate::shelf::record_of(cfg, key)).map(Vec::as_slice) {
            Some([one]) => Some(one.clone()),
            _ => None,
        }
    }
}

/// The game platform a game only the cloud has was saved on: the store
/// (`steam`, `epic`, `gog`, `xbox`) its own save line began on, else every
/// save line of its card. `None` when the lines say nothing, or name another
/// kind of install or more than one platform: then it can't be told which
/// version it is.
pub fn store_of(cfg: &AppConfig, c: &Cached, key: &str) -> Option<String> {
    c.kind_of(cfg, key).filter(|k| matches!(k.as_str(), "steam" | "epic" | "gog" | "xbox"))
}

/// What a version's saves are: which versions can take them, for
/// 「存档转换」 (docs/ui-design.md).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SaveFormat {
    /// The kind of install they are from ([`crate::cloud::upgrade::line_kind`]:
    /// `steam`, `xbox`, `pc`, `emu:<rule>`, `recomp:<rule>`, `switch`…). Two
    /// versions of one kind are the same version, on two devices say.
    /// `None` when it can't be told (see [`cloud_format`]).
    pub kind: Option<String>,
    /// Their format ([`save_scope`]): versions of one format take each
    /// other's saves.
    pub scope: String,
    /// The rule they follow ([`crosssaves`]): versions of other formats
    /// that follow it too take them, file for file.
    pub rule: Option<String>,
    /// The files themselves ([`files_of`]): a version with the same uses
    /// them as they are, nothing to convert (the Switch's own saves of a
    /// game and Ryujinx's or Eden's).
    pub files: Option<String>,
    /// The other formats ([`SaveFormat::scope`]) the rule says keep the very
    /// same files: a version of one of them takes these as they are, though it
    /// keeps them somewhere else (the Switch's, and a recompilation's).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<_>", optional)]
    pub alike: Vec<String>,
}

/// [`SaveFormat`] of a game this device has, or of an install it found.
pub fn format_of(g: &GameEntry) -> SaveFormat {
    let (scope, rule) = (save_scope(g), crosssaves::rule_for(g));
    SaveFormat {
        kind: Some(crate::cloud::upgrade::line_kind(g)),
        alike: rule.map(|r| crosssaves::alike(r, &scope)).unwrap_or_default(),
        scope,
        rule: rule.map(|r| r.id.clone()),
        files: files_of(g),
    }
}

/// What a version's save files are, so that versions with the same use
/// each other's as they are ([`crate::transfer::same_files`]): the save
/// patterns of a version that names its own (not Ludusavi's database), and
/// what reads them: its emulator, or for the Switch emulators and the
/// Switch itself one name, since they keep one game's saves in the same
/// files (`{nxsave-…}`). `None` without patterns of its own.
pub fn files_of(g: &GameEntry) -> Option<String> {
    let eff = spec::effective(g);
    if eff.ludusavi_title.is_some() || eff.saves.is_empty() {
        return None;
    }
    let reader = match g.adapter.as_deref().and_then(adapters::find) {
        Some(a) if a.game_id.as_deref() == Some("switch") => "switch".to_string(),
        Some(a) => a.key.clone(),
        None if games::switch_console(&eff.saves) => "switch".to_string(),
        None => String::new(),
    };
    Some(format!("{reader}\n{}", eff.saves.join("\n")))
}

/// [`SaveFormat`] of a game only the cloud has. Its kind is what its own
/// save line says, else its card's lines, when they all say the same; lines
/// that say nothing (made before 1.0) leave it to the game's definition,
/// which tells an emulator's, a port's or the Switch's game but not which
/// store a PC game is from.
pub fn cloud_format(cfg: &AppConfig, c: &Cached, game: &CloudGame) -> SaveFormat {
    let entry = entry_of(game);
    let kind = c.kind_of(cfg, &game.key).or_else(|| match c.kinds.contains_key(&crate::shelf::record_of(cfg, &game.key)) {
        // The card's lines say different things.
        true => None,
        false => Some(crate::cloud::upgrade::line_kind(&entry)).filter(|k| k != "pc"),
    });
    SaveFormat { kind, ..format_of(&entry) }
}

fn cache_file() -> PathBuf {
    paths::data_dir().join("cloud-games.json")
}

fn scope(cloud: &CloudConfig) -> String {
    serde_json::to_string(cloud).unwrap_or_default()
}

/// The cloud's game list as last fetched (empty without a cloud or when it
/// was fetched from another cloud).
pub fn cached(cfg: &AppConfig) -> Cached {
    if cfg.cloud == CloudConfig::None {
        return Cached::default();
    }
    std::fs::read(cache_file()).ok().and_then(|b| serde_json::from_slice::<Cached>(&b).ok()).filter(|c| c.scope == scope(&cfg.cloud)).unwrap_or_default()
}

fn save_cache(c: &Cached) -> Result<()> {
    util::atomic_write(&cache_file(), &serde_json::to_vec(c)?)
}

/// One change of this device's copy of the list at a time (in this
/// process): a fetch ending while a card's shelves are set must not write
/// over them.
static COPY: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn copy_lock() -> std::sync::MutexGuard<'static, ()> {
    COPY.lock().unwrap_or_else(|e| e.into_inner())
}

/// What changed in this device's copy while the cloud was read (`before` to
/// `now`), put over what the reading found (`read`): it was done here in
/// the meantime, so it is newer than what was read before it.
fn keep_changes<V: PartialEq + Clone>(read: &mut BTreeMap<String, V>, before: &BTreeMap<String, V>, now: &BTreeMap<String, V>) {
    let keys: std::collections::BTreeSet<&String> = before.keys().chain(now.keys()).collect();
    for key in keys {
        match (before.get(key), now.get(key)) {
            (b, n) if b == n => {}
            (_, Some(v)) => {
                read.insert(key.clone(), v.clone());
            }
            (_, None) => {
                read.remove(key);
            }
        }
    }
}

/// [`keep_changes`] for the list of games, by key: a game defined, changed
/// or taken out here while the cloud was read stays so.
fn keep_game_changes(read: Vec<CloudGame>, before: &[CloudGame], now: &[CloudGame]) -> Vec<CloudGame> {
    let by_key = |list: &[CloudGame]| -> BTreeMap<String, serde_json::Value> {
        list.iter().map(|g| (g.key.clone(), serde_json::to_value(g).unwrap_or_default())).collect()
    };
    let (b, n) = (by_key(before), by_key(now));
    let changed: std::collections::BTreeSet<String> = b.keys().chain(n.keys()).filter(|k| b.get(*k) != n.get(*k)).cloned().collect();
    if changed.is_empty() {
        return read;
    }
    let mine = |key: &str| now.iter().find(|g| g.key == key).cloned();
    let mut out: Vec<CloudGame> = read.into_iter().filter_map(|g| if changed.contains(&g.key) { mine(&g.key) } else { Some(g) }).collect();
    for g in now.iter().filter(|g| changed.contains(&g.key)) {
        if !out.iter().any(|x| x.key == g.key) {
            out.push(g.clone());
        }
    }
    out
}

/// Add a game this device just defined in the cloud to the copy of the
/// list, so it's known before the next fetch.
pub fn remember(cfg: &AppConfig, game: &CloudGame) {
    let _copy = copy_lock();
    let mut c = cached(cfg);
    if c.fetched_at.is_none() {
        return;
    }
    c.games.retain(|g| g.key != game.key);
    c.games.push(game.clone());
    let _ = save_cache(&c);
}

/// Put the tags of cards just written ([`crate::shelf::set`]) into the copy
/// of the list, so they show before the next fetch.
pub fn remember_tags(cfg: &AppConfig, tags: &BTreeMap<String, Vec<String>>) {
    let _copy = copy_lock();
    let mut c = cached(cfg);
    if c.fetched_at.is_none() && c.games.is_empty() {
        c.scope = scope(&cfg.cloud);
    }
    for (id, t) in tags {
        if t.is_empty() {
            c.tags.remove(id);
        } else {
            c.tags.insert(id.clone(), t.clone());
        }
    }
    let _ = save_cache(&c);
}

/// Put every card's tags as just read from the cloud (`read`) into the copy
/// of the list. `before`: the copy's when the reading began; what was set
/// here since stays.
pub fn remember_all_tags(cfg: &AppConfig, mut read: BTreeMap<String, Vec<String>>, before: &BTreeMap<String, Vec<String>>) -> Result<()> {
    let _copy = copy_lock();
    let mut c = cached(cfg);
    keep_changes(&mut read, before, &c.tags);
    if read == c.tags {
        return Ok(());
    }
    if c.fetched_at.is_none() && c.games.is_empty() {
        c.scope = scope(&cfg.cloud);
    }
    c.tags = read;
    save_cache(&c)
}

/// Put what is chosen for the library's collections into the copy of the
/// list ([`crate::collections`]).
pub fn remember_collections(cfg: &AppConfig, choices: &crate::collections::Choices) -> Result<()> {
    let _copy = copy_lock();
    let mut c = cached(cfg);
    if c.collections.as_ref() == Some(choices) {
        return Ok(());
    }
    if c.fetched_at.is_none() && c.games.is_empty() {
        c.scope = scope(&cfg.cloud);
    }
    c.collections = Some(choices.clone());
    save_cache(&c)
}

/// Take games deleted from the cloud for good out of the copy of the list
/// (by key and by record id: [`crate::cloudtrash::purge`]).
pub fn forget_games(cfg: &AppConfig, keys: &[String]) {
    // Gone from the cloud and not on this device: the artwork kept for its
    // grey card goes too.
    for key in keys.iter().filter(|k| cfg.game(k).is_none()) {
        crate::localart::remove_all(key);
    }
    let _copy = copy_lock();
    let mut c = cached(cfg);
    if c.games.is_empty() && c.tags.is_empty() {
        return;
    }
    c.games.retain(|g| !keys.contains(&g.key));
    c.tags.retain(|id, _| !keys.contains(id));
    let _ = save_cache(&c);
}

/// The cards deleted from the library (「最近删除」, [`crate::shelf::DELETED`]),
/// by record id, as the copy of the list has them.
pub fn deleted(c: &Cached) -> std::collections::BTreeSet<String> {
    c.tags.iter().filter(|(_, t)| crate::shelf::deleted_at(t).is_some()).map(|(id, _)| id.clone()).collect()
}

/// Forget the cached list (another cloud was connected).
pub fn forget() {
    let _ = std::fs::remove_file(cache_file());
}

/// Fetch the cloud's game list and keep a copy. Links the user made on
/// another device ([`GameEntry::game`]) are taken over for games on this
/// device that have none.
pub fn refresh(cfg: &AppConfig, cloud: &Cloud) -> Result<Cached> {
    // This device's copy as the reading starts. A slow cloud takes a minute
    // to read; what changes in the copy meanwhile (a card's shelves set, a
    // game defined) was done here since, and stays over what was read.
    let before = cached(cfg);
    let games = cloud.list_games()?;
    // The shelves are an extra: the list stands without them.
    let tags = cloud.record_tags().unwrap_or_else(|e| {
        crate::logger::log("app", format!("reading the cards' shelves failed: {e:#}"));
        before.tags.clone()
    });
    // From the same reading of the records (no other request).
    let kinds = cloud.record_kinds().unwrap_or_else(|_| before.kinds.clone());
    let line_kinds = cloud.line_kinds().unwrap_or_else(|_| before.line_kinds.clone());
    // Which of this device's games have online auto-sync on, the same way.
    if let Ok(autos) = cloud.record_autos() {
        let _ = crate::sync::auto::remember(&autos);
    }
    // And which of them were set to sync with another version elsewhere.
    if let Err(e) = crate::versions::learn(cfg, cloud) {
        crate::logger::log("app", format!("reading which versions sync failed: {e:#}"));
    }
    // Which devices have which games: an extra too.
    let presence = crate::presence::read_all(cloud.files()).unwrap_or_else(|e| {
        crate::logger::log("app", format!("reading which games the devices have failed: {e:#}"));
        before.presence.clone()
    });
    // What is chosen for the collections: an extra too, kept in the copy
    // when it is read.
    if let Err(e) = crate::collections::look(cfg, cloud) {
        crate::logger::log("app", format!("reading what is chosen for the collections failed: {e:#}"));
    }
    let c = {
        let _copy = copy_lock();
        let now = cached(cfg);
        let mut tags = tags;
        keep_changes(&mut tags, &before.tags, &now.tags);
        let games = keep_game_changes(games, &before.games, &now.games);
        let collections = now.collections;
        let c = Cached { fetched_at: Some(Utc::now()), scope: scope(&cfg.cloud), games, tags, kinds, line_kinds, presence, collections };
        save_cache(&c)?;
        c
    };
    let adopt: Vec<(String, String)> = c
        .games
        .iter()
        .filter_map(|cg| {
            let link = cg.game.clone()?;
            cfg.game(&cg.key).filter(|g| g.game.is_none()).map(|_| (cg.key.clone(), link))
        })
        .collect();
    // Playtime corrections made on another device since this one's.
    let fixes: Vec<(String, crate::config::PlaytimeFix)> = c
        .games
        .iter()
        .filter(|cg| cg.playtime_fix.at.is_some())
        .filter_map(|cg| cfg.game(&cg.key).filter(|g| g.playtime_fix.at < cg.playtime_fix.at).map(|_| (cg.key.clone(), cg.playtime_fix.clone())))
        .collect();
    if !adopt.is_empty() || !fixes.is_empty() {
        // `cfg` is from before the reading: what the user set here since stays.
        config::update(|cfg| {
            for (key, link) in &adopt {
                if let Some(g) = cfg.game_mut(key).filter(|g| g.game.is_none()) {
                    g.game = Some(link.clone());
                }
            }
            for (key, fix) in &fixes {
                if let Some(g) = cfg.game_mut(key).filter(|g| g.playtime_fix.at < fix.at) {
                    g.playtime_fix = fix.clone();
                }
            }
            Ok(())
        })?;
    }
    Ok(c)
}

/// A game only the cloud has, as a library entry without a program (for
/// [`games::source`], logos and the like).
pub fn entry_of(cg: &CloudGame) -> GameEntry {
    GameEntry {
        key: cg.key.clone(),
        name: cg.name.clone(),
        title: cg.title.clone(),
        adapter: cg.adapter.clone(),
        saves: cg.saves.clone(),
        exclude: cg.exclude.clone(),
        wait_for: cg.wait_for.clone(),
        roots: cg.roots.clone(),
        ludusavi_title: cg.ludusavi_title.clone(),
        source: cg.source.clone(),
        game: cg.game.clone(),
        playtime_fix: cg.playtime_fix.clone(),
        auto_sync: true,
        ..Default::default()
    }
}

// ---------------------------------------------------------------------------
// Newer saves in another version

/// What a version runs on, for questions and lists: its emulator, "Xbox",
/// "Steam", the user's group…
pub fn version_label(g: &GameEntry) -> String {
    let s = games::source(g);
    if let Some(l) = s.label {
        return l;
    }
    match s.kind {
        games::SourceKind::Emulator | games::SourceKind::Console => s.name.unwrap_or_else(|| g.name.clone()),
        games::SourceKind::Xbox => "Xbox".into(),
        games::SourceKind::Pc if g.steam.is_some() => "Steam".into(),
        games::SourceKind::Pc => crate::tr!("PC 版", "PC version"),
        games::SourceKind::Recomp => s.detail.unwrap_or_else(|| g.name.clone()),
        games::SourceKind::Custom => g.name.clone(),
    }
}

/// Another version of a game whose newest saves are newer than anything
/// this version has.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "NewerVersion")]
pub struct Newer {
    /// The version the saves are of; this game's own key when they are on
    /// another line of its card (`line`).
    pub key: String,
    pub name: String,
    /// What it is called ([`crate::elsewhere::Source::name`]).
    pub label: String,
    pub snapshot: crate::snapshot::SnapshotSummary,
    /// The line of the card they are on, when they are taken from it as
    /// they are ([`crate::sync::take_from`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
}

/// The newest progress among the other versions of `game` (on this device
/// or only in the cloud), when it is newer than the save here and the user
/// hasn't waved it off: [`crate::elsewhere::newer`], as the Steam plugins
/// and the local interface show it. This is how playing on another device
/// in another version (the Xbox version on the PC, the Steam version on the
/// Deck) carries over.
pub fn newer_version(ctx: &crate::sync::Ctx, game: &GameEntry) -> Result<Option<Newer>> {
    let Some(n) = crate::elsewhere::newer(ctx, game)? else { return Ok(None) };
    let key = n.source.key.clone().unwrap_or_else(|| game.key.clone());
    let name = ctx.cfg.game(&key).map(|g| g.name.clone()).or_else(|| cached(&ctx.cfg).games.into_iter().find(|c| c.key == key).map(|c| c.name));
    Ok(Some(Newer { key, name: name.unwrap_or_else(|| game.name.clone()), label: n.source.name, snapshot: n.snapshot, line: n.source.line }))
}

/// Don't offer this save version of another version again.
pub fn dismiss_newer(key: &str, snapshot_id: &str) -> Result<()> {
    state::update_game(key, |s| s.newer_dismissed = Some(snapshot_id.to_string()))?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Linking versions by hand

/// Write a game's definition to the cloud now (after its link changed).
fn push_def(cloud: Option<&Cloud>, g: &GameEntry) {
    let _ = state::update_game(&g.key, |s| s.cloud_def_uploaded = false);
    if let Some(c) = cloud {
        if c.put_game(&CloudGame::from(g)).is_ok() {
            let _ = state::update_game(&g.key, |s| s.cloud_def_uploaded = true);
        }
    }
}

/// Set the link of `keys` (games on this device or only in the cloud) to
/// `value`, on this device and in the cloud.
fn set_links(cloud: Option<&Cloud>, keys: &[String], value: &str) -> Result<()> {
    let changed = config::update(|cfg| {
        let mut out = Vec::new();
        for k in keys {
            if let Some(g) = cfg.game_mut(k) {
                g.game = Some(value.to_string());
                out.push(g.clone());
            }
        }
        Ok(out)
    })?;
    for g in &changed {
        push_def(cloud, g);
    }
    let rest: Vec<&String> = keys.iter().filter(|k| !changed.iter().any(|g| &g.key == *k)).collect();
    if rest.is_empty() {
        return Ok(());
    }
    let cloud = cloud.ok_or_else(|| anyhow!(crate::tr!("没有连接云盘", "No cloud connected")))?;
    let mut list = cloud.list_games()?;
    for cg in list.iter_mut().filter(|c| rest.contains(&&c.key)) {
        cg.game = Some(value.to_string());
        cloud.put_game(cg)?;
    }
    let cfg = config::load()?;
    let _copy = copy_lock();
    let before = cached(&cfg);
    save_cache(&Cached { fetched_at: Some(Utc::now()), scope: scope(&cfg.cloud), games: list, ..before })
}

/// Mark `keys` as versions of one game. Keeps the link one of them already
/// has, so a game linked on another device stays one game.
pub fn link(cloud: Option<&Cloud>, keys: &[String]) -> Result<String> {
    let cfg = config::load()?;
    let cached = cached(&cfg);
    let existing = keys.iter().find_map(|k| {
        let link = cfg.game(k).and_then(|g| g.game.clone()).or_else(|| cached.games.iter().find(|c| &c.key == k).and_then(|c| c.game.clone()));
        link.filter(|l| !l.starts_with(SOLO))
    });
    let first = keys.first().ok_or_else(|| anyhow!("no games"))?;
    let value = existing.unwrap_or_else(|| format!("link:{first}"));
    set_links(cloud, keys, &value)?;
    Ok(value)
}

/// Keep `key` apart from the other games it was shown with.
pub fn unlink(cloud: Option<&Cloud>, key: &str) -> Result<()> {
    set_links(cloud, &[key.to_string()], &format!("{SOLO}{key}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cloud_game_is_of_the_platform_all_its_lines_began_on() {
        let kinds = |k: &[&str]| k.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let c = Cached {
            kinds: BTreeMap::from([
                ("steam-only".to_string(), kinds(&["steam"])),
                ("epic-only".to_string(), kinds(&["epic"])),
                ("two".to_string(), kinds(&["steam", "xbox"])),
                ("other-pc".to_string(), kinds(&["pc"])),
                ("emulator".to_string(), kinds(&["emu:ryujinx"])),
            ]),
            ..Cached::default()
        };
        let cfg = AppConfig::default();
        assert_eq!(store_of(&cfg, &c, "steam-only").as_deref(), Some("steam"));
        assert_eq!(store_of(&cfg, &c, "epic-only").as_deref(), Some("epic"));
        // Two platforms, another kind of install, nothing known: can't be told.
        for key in ["two", "other-pc", "emulator", "unknown"] {
            assert_eq!(store_of(&cfg, &c, key), None, "{key}");
        }
    }

    #[test]
    fn the_switch_and_its_emulators_keep_one_games_saves_in_the_same_files() {
        let nx = ["{nxsave-01007ef00011e000}/**", "{nxdevice-01007ef00011e000}/**"];
        let with = |adapter: Option<&str>, saves: &[&str]| GameEntry { adapter: adapter.map(str::to_string), ..entry("g", "Game", saves, None, None) };
        let console = entry_of(&CloudGame::from(&with(None, &nx)));
        let (ryujinx, eden) = (with(Some("ryujinx"), &nx), with(Some("eden"), &nx));
        // The Switch's own saves, Ryujinx's and Eden's: the same files.
        assert!(files_of(&console).is_some());
        assert_eq!(files_of(&console), files_of(&ryujinx));
        assert_eq!(files_of(&ryujinx), files_of(&eden));
        assert!(crate::transfer::same_files(&console, &ryujinx));
        // Another console's emulator, another game, saves Ludusavi's database knows: not.
        let cemu = with(Some("cemu"), &["{mlc}/usr/save/00050000/101c9300/**"]);
        assert!(!crate::transfer::same_files(&cemu, &ryujinx));
        assert!(!crate::transfer::same_files(&with(Some("ryujinx"), &["{nxsave-0100e65002bb8000}/**"]), &ryujinx));
        let pc = entry("pc", "Game", &[], Some("Game"), None);
        assert_eq!(files_of(&pc), None);
        assert_eq!(format_of(&console).files, files_of(&console));
    }

    #[test]
    fn a_cloud_game_is_the_kind_of_install_its_lines_say() {
        let game = |key: &str, adapter: Option<&str>, saves: &[&str]| {
            CloudGame::from(&GameEntry { adapter: adapter.map(str::to_string), ..entry(key, key, saves, None, None) })
        };
        let c = Cached {
            kinds: BTreeMap::from([
                ("cemu-here".to_string(), vec!["emu:cemu".to_string()]),
                ("switch".to_string(), vec!["switch".to_string()]),
                ("two".to_string(), vec!["steam".to_string(), "xbox".to_string()]),
            ]),
            ..Cached::default()
        };
        let cfg = AppConfig::default();
        let cemu = cloud_format(&cfg, &c, &game("cemu-here", Some("cemu"), &["{mlc}/usr/save/00050000/101c9300/**"]));
        assert_eq!((cemu.kind.as_deref(), cemu.scope.as_str()), (Some("emu:cemu"), "wiiu"));
        let switch = cloud_format(&cfg, &c, &game("switch", None, &["{nxsave-01007ef00011e000}/**"]));
        assert_eq!((switch.kind.as_deref(), switch.scope.as_str()), (Some("switch"), "switch"));
        // A Wii U save and a Switch save are not one format.
        assert_ne!(cemu.scope, switch.scope);
        // Lines of two platforms: which version can't be told.
        assert_eq!(cloud_format(&cfg, &c, &game("two", None, &[])).kind, None);
        // Lines that say nothing: an emulator's game by its rule, a PC game not at all.
        assert_eq!(cloud_format(&cfg, &c, &game("old-cemu", Some("cemu"), &[])).kind.as_deref(), Some("emu:cemu"));
        let pc = cloud_format(&cfg, &c, &game("old-pc", None, &["{home}/Saves/**"]));
        assert_eq!((pc.kind, pc.scope.as_str()), (None, "pc"));
    }

    fn entry(key: &str, name: &str, saves: &[&str], ludusavi: Option<&str>, game: Option<&str>) -> GameEntry {
        GameEntry {
            key: key.into(),
            name: name.into(),
            saves: saves.iter().map(|s| s.to_string()).collect(),
            ludusavi_title: ludusavi.map(str::to_string),
            game: game.map(str::to_string),
            ..Default::default()
        }
    }

    #[test]
    fn ids_of_games() {
        let g = entry("mh", "Monster Hunter Rise", &["{nxsave-0100B04011742000}/**"], None, None);
        assert_eq!(ids(&g), vec!["nx:0100B04011742000".to_string(), "name:switch:monsterhunterrise".into()]);
        let g = entry("hades", "Hades™", &[], Some("Hades"), None);
        assert_eq!(ids(&g), vec!["ludusavi:hades".to_string(), "name:pc:hades".into()]);
        // Too short to tell games apart.
        assert_eq!(ids(&entry("ys", "Ys", &[], None, None)), Vec::<String>::new());
    }

    #[test]
    fn families_by_ids_and_links() {
        let steam = entry("hades", "Hades", &[], Some("Hades"), None);
        let xbox = entry("hades-xbox", "Hades (PC)", &[], Some("Hades"), None);
        let celeste = entry("celeste", "Celeste", &[], Some("Celeste"), None);
        let oot = entry("oot-longshot", "塞尔达传说：时之笛", &[], None, None);
        let oot_n64 = entry("oot-n64", "The Legend of Zelda: Ocarina of Time", &[], None, None);
        let mut cloud = CloudGame::from(&entry("celeste-gog", "Celeste", &[], None, None));
        cloud.ids.clear(); // uploaded by an older version
        let list = [&steam, &xbox, &celeste, &oot, &oot_n64];
        let mut members: Vec<Member> = list.iter().map(|g| Member::local(g)).collect();
        members.push(Member::cloud(&cloud));
        let f = families(&members);
        assert_eq!(f["hades-xbox"], "hades");
        assert_eq!(f["hades"], "hades");
        assert_eq!(f["celeste-gog"], "celeste");
        assert_eq!(f["oot-longshot"], "oot-longshot");
        assert_eq!(f["oot-n64"], "oot-n64");

        // Linked by hand; kept apart by hand.
        let oot = entry("oot-longshot", "塞尔达传说：时之笛", &[], None, Some("link:oot-longshot"));
        let oot_n64 = entry("oot-n64", "The Legend of Zelda: Ocarina of Time", &[], None, Some("link:oot-longshot"));
        let xbox = entry("hades-xbox", "Hades", &[], Some("Hades"), Some("solo:hades-xbox"));
        let list = [&steam, &xbox, &oot, &oot_n64];
        let f = families(&list.iter().map(|g| Member::local(g)).collect::<Vec<_>>());
        assert_eq!(f["oot-n64"], "oot-longshot");
        assert_eq!(f["hades-xbox"], "hades-xbox");
        assert_eq!(f["hades"], "hades");
    }

    #[test]
    fn one_game_only_where_saves_carry_over() {
        let with = |mut g: GameEntry, adapter: &str| {
            g.adapter = Some(adapter.into());
            g
        };
        // Breath of the Wild: Wii U in Cemu, the Switch itself, Switch in
        // Ryujinx. The Switch and Ryujinx share saves (one title id); the
        // Wii U version doesn't, even with the same name.
        let wiiu = with(entry("botw", "The Legend of Zelda - Breath of the Wild", &["{mlc}/usr/save/00050000/101c9300/**"], None, None), "cemu");
        let switch = entry("nx-01007ef00011e000", "塞尔达传说 旷野之息", &["{nxsave-01007ef00011e000}/**", "{nxdevice-01007ef00011e000}/**"], None, None);
        let ryujinx = with(entry("botw-ryujinx", "The Legend of Zelda: Breath of the Wild", &["{nxsave-01007ef00011e000}/**"], None, None), "ryujinx");
        assert_eq!((save_scope(&wiiu).as_str(), save_scope(&switch).as_str(), save_scope(&ryujinx).as_str()), ("wiiu", "switch", "switch"));
        let mut cloud = CloudGame::from(&switch);
        cloud.ids = vec!["nx:01007EF00011E000".into()]; // as the PC defines a Switch upload
        let members = vec![Member::local(&wiiu), Member::local(&ryujinx), Member::cloud(&cloud)];
        let f = families(&members);
        assert_eq!(f["nx-01007ef00011e000"], "botw-ryujinx");
        assert_eq!(f["botw"], "botw", "the Wii U version is a game of its own");
        // Without Ryujinx, the names alone don't join Wii U and Switch.
        let f = families(&[Member::local(&wiiu), Member::cloud(&cloud)]);
        assert_ne!(f["botw"], f["nx-01007ef00011e000"]);

        // PC versions still join by name; an emulator and a recomp don't.
        let steam = entry("celeste", "Celeste", &[], Some("Celeste"), None);
        let custom = entry("celeste-itch", "Celeste", &["{home}/Celeste/Saves/**"], None, None);
        let recomp = with(entry("oot-longshot", "Ocarina of Time", &[], None, None), "zelda-oot-longshot");
        let n64 = with(entry("oot-rom", "Ocarina of Time", &[], None, None), "retroarch");
        let f = families(&[Member::local(&steam), Member::local(&custom), Member::local(&recomp), Member::local(&n64)]);
        assert_eq!(f["celeste-itch"], "celeste");
        assert_ne!(f["oot-longshot"], f["oot-rom"]);

        // Stardew Valley's saves are the same files on PC and Switch
        // (rules/games/): one game across the two platforms.
        let sdv_steam = entry("sdv", "Stardew Valley", &[], Some("Stardew Valley"), None);
        let sdv_ryujinx = with(entry("sdv-ryujinx", "星露谷物语", &["{nxsave-0100e65002bb8000}/**"], None, None), "ryujinx");
        let mut sdv_switch = CloudGame::from(&entry("nx-0100e65002bb8000", "Stardew Valley", &["{nxsave-0100e65002bb8000}/**"], None, None));
        sdv_switch.ids = vec!["nx:0100E65002BB8000".into()]; // from an older version, without `fmt:`
        let f = families(&[Member::local(&sdv_steam), Member::local(&sdv_ryujinx), Member::cloud(&sdv_switch), Member::local(&steam)]);
        assert_eq!((&f["sdv"], &f["sdv-ryujinx"]), (&f["nx-0100e65002bb8000"], &f["nx-0100e65002bb8000"]));
        assert_eq!(f["celeste"], "celeste");

        // The Switch itself is its own source in the library.
        assert_eq!(games::source(&switch).kind, games::SourceKind::Console);
        assert_eq!(games::source(&switch).name.as_deref(), Some("Switch"));
    }

    /// Shelves set here while the cloud was being read (a slow cloud takes
    /// a minute) stay over what the reading found from before them; what
    /// didn't change here is as the cloud has it.
    #[test]
    fn what_changed_here_during_a_fetch_stays() {
        let tags = |pairs: &[(&str, &[&str])]| -> BTreeMap<String, Vec<String>> {
            pairs.iter().map(|(k, t)| (k.to_string(), t.iter().map(|s| s.to_string()).collect())).collect()
        };
        let before = tags(&[("oot", &["col:重编译", "pinned"]), ("hades", &["favorite"]), ("celeste", &["col:RPG"])]);
        // Here meanwhile: a collection deleted (oot), a favourite set (zelda).
        let now = tags(&[("oot", &["pinned"]), ("hades", &["favorite"]), ("celeste", &["col:RPG"]), ("zelda", &["favorite"])]);
        // What the reading found, from before those; and another device's change (celeste).
        let mut read = tags(&[("oot", &["col:重编译", "pinned"]), ("hades", &["favorite"]), ("celeste", &["col:RPG", "favorite"])]);
        keep_changes(&mut read, &before, &now);
        assert_eq!(read, tags(&[("oot", &["pinned"]), ("hades", &["favorite"]), ("celeste", &["col:RPG", "favorite"]), ("zelda", &["favorite"])]));
        // A card whose last tag was taken off here.
        let mut read = tags(&[("hades", &["favorite"])]);
        keep_changes(&mut read, &tags(&[("hades", &["favorite"])]), &tags(&[]));
        assert!(read.is_empty());

        // Games: one renamed here, one taken out, one defined.
        let game = |key: &str, name: &str| CloudGame::from(&entry(key, name, &[], Some(name), None));
        let before = vec![game("a", "A"), game("b", "B"), game("c", "C")];
        let now = vec![game("a", "A"), game("b", "B2"), game("d", "D")];
        let kept = keep_game_changes(vec![game("a", "A"), game("b", "B"), game("c", "C"), game("e", "E")], &before, &now);
        assert_eq!(kept.iter().map(|g| (g.key.as_str(), g.name.as_str())).collect::<Vec<_>>(), [("a", "A"), ("b", "B2"), ("e", "E"), ("d", "D")]);
    }
}
