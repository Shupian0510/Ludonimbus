//! What must hold in the small world after every step, whatever happened
//! ([`Rule`]), and what is needed to tell: which save goes on from which.
//!
//! A save goes on from what was there when it was made. When the user chooses
//! one save over another, the one they took goes on from the other as well:
//! they saw both. A save that is restored is made again ([`Node`]) and goes
//! on from all there was. Nothing else makes one save go on from another.
//! What Ludonimbus says about it (versions, their counts, what a device
//! remembers) is only looked at to see whether it agrees.

use super::story::{Act, Kind, Side, Who};
use super::world::{files_of, hash, text_of, Asked, Device, Here, Said, Steam, World};
use ludonimbus_core::cloud::line::heads_of;
use ludonimbus_core::cloud::v2::{self, IndexEntry, Manifest};
use ludonimbus_core::config::StoreMode;
use ludonimbus_core::snapshot::SnapshotSummary;
use ludonimbus_core::sync::{Outcome, Status};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::{self, Display, Formatter};
use std::str::FromStr;

/// What went wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Rule {
    /// Saves on a device were replaced by ones that don't go on from them,
    /// and nobody chose that; or by something that only looks or uploads. Or
    /// they were gone, and others were put there after playing or in the
    /// background: that is for the user, or the start of the game.
    Replaced,
    /// Saves are nowhere any more, and nothing goes on from them.
    Lost,
    /// The newest saves in the cloud aren't the newest any more, though
    /// nothing goes on from them, and nobody chose that.
    GoneOver,
    /// Older saves are taken for the newest.
    Older,
    /// The user is to choose between saves of which one goes on from the
    /// other.
    Question,
    /// Files of two saves went up, or wait to, as one.
    Mixed,
    /// A device has files of two saves, or was told that its saves were
    /// replaced and still has some of before beside them.
    Torn,
    /// A device has the saves of a version of the game that can't read them.
    Foreign,
    /// Devices that can go on from each other's saves don't, and it isn't the
    /// user's doing.
    Apart,
    /// What the user chose wasn't done, or was changed.
    Choice,
    /// The page says something that isn't so, or a sync does of what it did.
    Page,
    /// Something still waits for the cloud though it can be reached, or what
    /// was played while it couldn't be isn't there.
    Waits,
    /// It doesn't come to an end, whatever the user does.
    Stuck,
    /// What makes no difference did ([`super::story::Same`]).
    Differs,
    Panicked,
}

impl Display for Rule {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl FromStr for Rule {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> anyhow::Result<Rule> {
        use Rule::*;
        let all = [Replaced, Lost, GoneOver, Older, Question, Mixed, Torn, Foreign, Apart, Choice, Page, Waits, Stuck, Differs, Panicked];
        all.into_iter().find(|r| r.to_string() == s).ok_or_else(|| anyhow::anyhow!("no such rule: {s:?}"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wrong {
    pub rule: Rule,
    pub what: String,
}

fn wrong<T>(rule: Rule, what: impl Into<String>) -> Result<T, Wrong> {
    Err(Wrong { rule, what: what.into() })
}

/// A save by its name, or one that was made again by restoring it (`a1'`).
type Node = String;

fn save_of(node: &str) -> &str {
    node.trim_end_matches('\'')
}

/// A version in the cloud.
#[derive(Debug, Clone)]
struct Version {
    line: String,
    here: Here,
    entry: IndexEntry,
    manifest: Manifest,
    /// Not all of its files are there.
    broken: bool,
}

/// A version that wasn't there before a step, and the device that made it.
struct New {
    id: String,
    here: Here,
    by: Option<usize>,
}

/// A device as it was after the last step.
#[derive(Debug, Clone, Default)]
struct On {
    here: Here,
    /// The save it has, or had last: saves can be gone for a while.
    last: Option<Node>,
    /// The saves that wait for the cloud, by the version's id.
    waiting: BTreeMap<String, Here>,
    /// Who keeps the saves of a Steam game, as the user set it.
    mode: Option<StoreMode>,
    /// The line it noted for its saves.
    line: Option<String>,
    /// The save it had when the page was made that is open.
    page: Option<Node>,
    /// The save it had when the game was left last.
    left: Option<Node>,
    /// It has synced saves of the game, since that was added.
    synced: bool,
    /// Ludonimbus can't know what the saves here go on from: Steam brings
    /// them, the game was added again, it came to another line, a card came
    /// back with saves on it, or the program ended or gave up before it noted
    /// what it did. It may ask then, and nothing more.
    forgot: bool,
}

/// An act that was done, and by whom.
pub struct Done<'a> {
    pub who: usize,
    pub act: &'a Act,
    pub said: &'a Said,
}

pub struct Model {
    devices: Vec<Who>,
    /// Which save a file's content belongs to, and which file of it that is.
    files: HashMap<String, (String, String)>,
    /// What each save goes on from.
    from: BTreeMap<Node, BTreeSet<Node>>,
    /// Which save every version is, by its id: one that waits, one in the
    /// cloud, and one that was there.
    versions: BTreeMap<String, Node>,
    on: Vec<On>,
    /// By its file in the cloud.
    cloud: BTreeMap<String, Version>,
    /// The user had a device keep its games to itself: devices need not go on
    /// from each other's saves.
    keep_apart: bool,
    /// Those with another version of the game need not, the ones with the
    /// same still do.
    versions_apart: bool,
    /// What still waited when nothing was in its way.
    waits: Option<String>,
}

/// What the log says when a choice wasn't carried out ([`Outcome::Changed`]).
pub const CHANGED: &str = "is told that it isn't so any more";

/// The saves of a line are the player's of the console: the line the Switch
/// itself is on.
fn is_console(line: &str) -> bool {
    line.rsplit('/').next().is_some_and(|l| l.starts_with("switch-"))
}

/// Who keeps the saves of a game installed through Steam.
fn mode(device: &Device) -> Option<StoreMode> {
    device.now().entry.as_ref().and_then(|g| g.store.as_ref()).map(|s| s.mode)
}

impl Model {
    pub fn new<'a>(world: &World, saves: impl Iterator<Item = &'a str>) -> Model {
        let files = saves.flat_map(|s| files_of(s).iter().map(move |f| (hash(&text_of(s, f)), (s.to_string(), f.to_string())))).collect();
        Model {
            devices: world.devices.iter().map(|d| d.who.clone()).collect(),
            files,
            from: BTreeMap::new(),
            versions: BTreeMap::new(),
            on: world.devices.iter().map(|d| On { mode: mode(d), ..On::default() }).collect(),
            cloud: BTreeMap::new(),
            keep_apart: false,
            versions_apart: false,
            waits: None,
        }
    }

    fn name(&self, n: usize) -> &str {
        &self.devices[n].name
    }

    // ------------------------------------------------- which goes on from which

    /// Whether `newer` goes on from `older`, or is it.
    fn goes_on(&self, newer: &str, older: &str) -> bool {
        let (mut seen, mut next) = (BTreeSet::from([newer]), vec![newer]);
        while let Some(node) = next.pop() {
            if node == older {
                return true;
            }
            next.extend(self.from.get(node).into_iter().flatten().map(String::as_str).filter(|n| seen.insert(n)));
        }
        false
    }

    fn note(&mut self, newer: &str, older: impl IntoIterator<Item = Node>) {
        let older = older.into_iter().filter(|n| n != newer);
        self.from.entry(newer.to_string()).or_default().extend(older);
    }

    /// The last making of a save: Steam only knows what is in it.
    fn newest_of(&self, save: &str) -> Node {
        self.from.keys().filter(|n| save_of(n) == save).max_by_key(|n| n.len()).cloned().unwrap_or_else(|| save.to_string())
    }

    /// `save` is made again: it goes on from `older` and from itself.
    fn again(&mut self, save: &str, older: impl IntoIterator<Item = Node>) -> Node {
        let mut node = format!("{save}'");
        while self.from.contains_key(&node) {
            node.push('\'');
        }
        self.note(&node, older.into_iter().chain([save.to_string()]));
        node
    }

    /// What the files with these hashes are together.
    fn whose(&self, hashes: impl IntoIterator<Item = String>) -> Here {
        Here::of(hashes.into_iter().map(|h| self.files.get(&h).cloned().unwrap_or_else(|| (format!("something unknown ({h})"), String::new()))))
    }

    /// Which making of a save `here` is: one of `known`, as far as that is
    /// said.
    fn node<'a>(here: &Here, known: impl IntoIterator<Item = &'a Node>) -> Option<Node> {
        let Here::One(save) = here else { return None };
        Some(known.into_iter().find(|n| save_of(n) == save).unwrap_or(save).clone())
    }

    /// What `device` has, if that is one save: its last making, of the one it
    /// had and the one it says it is at.
    fn node_on(&self, n: usize, device: &Device, here: &Here) -> Option<Node> {
        let at = device.now().state.last_synced_id.as_ref().and_then(|id| self.versions.get(id));
        let mut known: Vec<&Node> = at.into_iter().chain(&self.on[n].last).collect();
        known.sort_by_key(|node| std::cmp::Reverse(node.len()));
        Self::node(here, known)
    }

    /// Whether this version has the save, or something that goes on from it.
    /// When it was made again, what it was before is as good.
    fn has(&self, version: &str, node: &str) -> bool {
        self.versions.get(version).is_some_and(|n| save_of(n) == save_of(node) || self.goes_on(n, node))
    }

    fn is_in_cloud(&self, node: &str) -> bool {
        self.cloud.values().any(|v| !v.broken && self.has(&v.entry.id, node))
    }

    /// The save is in the cloud or waits for it somewhere.
    fn is_kept(&self, node: &str) -> bool {
        self.is_in_cloud(node) || self.on.iter().flat_map(|on| on.waiting.keys()).any(|id| self.has(id, node))
    }

    // ------------------------------------------------------------- after a step

    /// Takes in what was done (`between`: what somebody did meanwhile), and
    /// says what of it is wrong.
    pub fn step(&mut self, world: &World, done: &Done, between: Option<&Done>) -> Result<(), Wrong> {
        let all: Vec<&Done> = between.into_iter().chain([done]).collect();
        for d in &all {
            if let Some(what) = &d.said.panicked {
                return wrong(Rule::Panicked, format!("{} {}: {what}", self.name(d.who), d.act));
            }
        }
        all.iter().for_each(|d| self.excuse(d));
        let was = self.on.clone();
        // The saves each device had one after another, the ones the game
        // wrote among them.
        let mut had: Vec<Vec<(Here, Option<Node>)>> = was.iter().map(|on| vec![(on.here.clone(), on.last.clone())]).collect();
        // What the game wrote in between can go on from what was restored
        // right before.
        let restored_first = between.is_some_and(|d| match (&d.said.played, &done.said.restored) {
            (Some((_, at)), Some(save)) => d.who == done.who && *at == Here::One(save.clone()) && was[d.who].here != *at,
            _ => false,
        });
        if restored_first {
            self.restored(done, &had[done.who]);
        }
        for d in &all {
            self.made_a_save(d, &mut had[d.who]);
        }
        if !restored_first {
            self.restored(done, &had[done.who]);
        }
        for (on, device) in self.on.iter_mut().zip(&world.devices) {
            let Some(line) = device.now().state.line.as_ref().map(|l| l.dir().to_string()) else { continue };
            on.forgot |= on.line.replace(line).is_some_and(|was| Some(was) != on.line);
        }
        let (old, new) = self.take_in(world, &had);
        self.may_not_have_restored(world, done);
        for d in &all {
            self.chose(world, d, &had[d.who], &new)?;
        }
        for (n, had) in had.iter().enumerate() {
            let now = world.devices[n].now().saves.clone();
            let at = &had.last().unwrap().0;
            // Those of a device that synced some; a new one gets them like that.
            let gone = *at == Here::Nothing && was[n].synced;
            let leaves = |act: &Act| Self::only_uploads(act) || (gone && matches!(act, Act::Exit | Act::Background));
            if now != *at && all.iter().filter(|d| d.who == n && d.said.played.is_none()).all(|d| leaves(d.act)) {
                return wrong(Rule::Replaced, format!("{} had {at} and has {now}, and nothing was to change that", self.name(n)));
            }
            let quiet = all.iter().any(|d| d.who == n && Self::moves_saves(d.act, was[n].mode));
            // From one to what was there when the game wrote the next.
            let mut from = &had[0];
            for d in all.iter().filter(|d| d.who == n) {
                let Some((_, at)) = &d.said.played else { continue };
                self.moved(n, from, at, done, quiet)?;
                from = had.last().unwrap();
            }
            self.moved(n, from, &now, done, quiet)?;
            let by_steam = all.iter().any(|d| d.who == n && d.said.steam.is_some());
            let node = match by_steam {
                true => self.on[n].last.clone(),
                false => self.node_on(n, &world.devices[n], &now),
            };
            if let Some(node) = node {
                let maker = self.devices.iter().find(|w| w.name.to_lowercase().starts_with(&node[..1]));
                if maker.is_some_and(|m| m.kind.saves() != self.devices[n].kind.saves()) {
                    return wrong(Rule::Foreign, format!("{} has {node}, which its game can't read", self.name(n)));
                }
                self.on[n].last = Some(node);
            }
            self.on[n].here = now;
        }
        self.look_at_versions(&old, &was)?;
        self.look_at_settings(world, &all)?;
        for d in &all {
            self.remembers(world, d, &was[d.who]);
        }
        // They tell of the moment they were made at.
        if between.is_some() {
            return Ok(());
        }
        self.look_at_outcome(world, done)?;
        self.look_at_page(world, done)
    }

    /// Whether what was done is a reason for devices not to go on from each
    /// other's saves.
    fn excuse(&mut self, done: &Done) {
        self.keep_apart |= *done.act == Act::KeepApart(true);
        // The console has a line of its own. A version that had its saves in
        // the cloud before the console did stays on its line until the user
        // connects the two.
        let with_console = self.devices.iter().any(|w| w.kind == Kind::Switch);
        let settles = !matches!(done.act, Act::Play(_) | Act::Look | Act::Learn | Act::Delete | Act::CardOut | Act::CardIn | Act::Offline | Act::Online);
        let on = &self.on[done.who];
        let has_some = on.here != Here::Nothing || !on.waiting.is_empty();
        let first = with_console && settles && has_some && self.devices[done.who].kind != Kind::Switch && !self.cloud.values().any(|v| is_console(&v.line));
        self.versions_apart |= first || matches!(done.act, Act::Turn(_, false));
    }

    /// The game wrote its saves, or Steam did something with them.
    fn made_a_save(&mut self, done: &Done, had: &mut Vec<(Here, Option<Node>)>) {
        let last = had.last().unwrap().1.clone();
        if let Some((save, at)) = &done.said.played {
            let on: Vec<Node> = match at {
                // Begun anew where the saves are gone: the player knows, when
                // they can still get them back.
                Here::Nothing => last.iter().filter(|n| self.is_kept(n)).cloned().collect(),
                Here::One(save) => vec![last.clone().filter(|n| save_of(n) == save).unwrap_or_else(|| self.newest_of(save))],
                Here::Mix(saves) => saves.iter().cloned().collect(),
            };
            self.note(save, on);
            had.push((Here::One(save.clone()), Some(save.clone())));
        }
        match (&done.said.steam, &last) {
            (Some(Steam::Brought(save)), _) => self.on[done.who].last = Some(self.newest_of(save)),
            // Ludonimbus doesn't know of that: only what it makes of these saves
            // from now on goes on from both.
            (Some(Steam::Asked(theirs)), Some(mine)) => self.on[done.who].last = Some(self.again(save_of(mine), [mine.clone(), self.newest_of(theirs)])),
            _ => {}
        }
    }

    /// The user restored a save. It goes on from all they saw on the page: not
    /// from what is only kept beside, nobody chose over that.
    fn restored(&mut self, done: &Done, had: &[(Here, Option<Node>)]) {
        let Some(save) = &done.said.restored else { return };
        let last = had.last().and_then(|(_, node)| node.clone());
        let newest = self.lines().into_iter().filter_map(|(all, heads)| match heads[..] {
            [head] if all[head].here == Here::One(save.clone()) => self.versions.get(&all[head].entry.id).cloned(),
            _ => None,
        });
        let node = match newest.collect::<Vec<_>>().pop() {
            // The newest is taken as it is, like when they are asked. What
            // they had is only kept beside when they went back to it.
            Some(node) => {
                let last = last.filter(|last| !self.goes_on(last, &node));
                self.note(&node, last);
                node
            }
            None => {
                let line = self.cloud.values().filter(|v| !v.entry.is_side());
                let all: Vec<Node> = line.filter_map(|v| self.versions.get(&v.entry.id).cloned()).chain(last).collect();
                self.again(save, all)
            }
        };
        self.on[done.who].last = Some(node);
    }

    /// A restore that was cut short is done or it isn't, and the device can
    /// say which: it is at the version it was to restore, as that was, or not.
    fn may_not_have_restored(&mut self, world: &World, done: &Done) {
        let (Some(save), None) = (&done.said.restored, &done.said.outcome) else { return };
        let at = world.devices[done.who].now().state.last_synced_id.as_ref().and_then(|id| self.versions.get(id).cloned());
        if let Some(at) = at.filter(|at| save_of(at) == save) {
            self.on[done.who].last = Some(at);
        }
    }

    /// What the cloud has and what waits, and which save every new version
    /// is. Gives back what the cloud had, and the new versions.
    fn take_in(&mut self, world: &World, had: &[Vec<(Here, Option<Node>)>]) -> (BTreeMap<String, Version>, Vec<New>) {
        let mut cloud = BTreeMap::new();
        let mut new: Vec<New> = Vec::new();
        let paths = world.cloud.paths();
        let packs: BTreeMap<&str, &String> = paths.iter().filter_map(|p| Some((p.rsplit_once("/packs/")?.1.strip_suffix(".zip")?, p))).collect();
        let is_whole = |manifest: &Manifest| {
            manifest.files.iter().all(|f| {
                let pack = packs.get(f.pack.as_ref().unwrap_or(&manifest.id).as_str());
                pack.is_some_and(|path| world.in_pack(path).get(&f.path) == Some(&f.hash))
            })
        };
        for path in paths.iter().filter(|p| !p.starts_with("games/other/")) {
            let Some((line, file)) = path.split_once("/saves/").and_then(|_| path.rsplit_once('/')) else { continue };
            let Some(id) = file.strip_suffix(".json").filter(|id| v2::is_snapshot_id(id) && !line.ends_with("/trash")) else { continue };
            let mut version = self.cloud.get(path).cloned().unwrap_or_else(|| {
                let manifest: Manifest = serde_json::from_slice(&world.cloud.peek(path).unwrap()).unwrap();
                let here = self.whose(manifest.files.iter().map(|f| f.hash.clone()));
                new.push(New { id: id.to_string(), here: here.clone(), by: self.devices.iter().position(|w| w.name == manifest.device_name) });
                Version { line: line.to_string(), here, entry: manifest.summary(), broken: true, manifest }
            });
            version.entry.incomplete = paths.binary_search(&v2::mark_path(line, id)).is_ok().then(Default::default);
            version.broken = match version.broken {
                true => !is_whole(&version.manifest),
                false => !version.manifest.packs().iter().all(|pack| packs.contains_key(pack.as_str())),
            };
            cloud.insert(path.clone(), version);
        }
        for (n, device) in world.devices.iter().enumerate() {
            let waiting: BTreeMap<String, Here> = device.now().waiting.iter().map(|(id, hashes)| (id.clone(), self.whose(hashes.clone()))).collect();
            new.extend(waiting.iter().map(|(id, here)| New { id: id.clone(), here: here.clone(), by: Some(n) }));
            self.on[n].waiting = waiting;
        }
        new.retain(|v| !self.versions.contains_key(&v.id));
        for New { id, here, by } in &new {
            // Of what the device has now, or had.
            let known = by.map(|n| self.on[n].last.iter().chain(had[n].iter().rev().filter_map(|(_, node)| node.as_ref())).cloned().collect::<Vec<_>>());
            if let Some(node) = Self::node(here, known.iter().flatten()) {
                self.versions.insert(id.clone(), node);
            }
        }
        (std::mem::replace(&mut self.cloud, cloud), new)
    }

    /// The user of device `n` saw both and went on with `one`: it goes on from
    /// the `other` now. An older one that they had is made again. What the
    /// device made of it in this step is that.
    fn goes_with(&mut self, n: usize, one: &Node, other: &Node, new: &[New]) -> Node {
        let node = match self.goes_on(other, one) {
            true => self.again(save_of(one), [one.clone(), other.clone()]),
            false => {
                self.note(one, [other.clone()]);
                one.clone()
            }
        };
        for version in new.iter().filter(|v| v.by == Some(n) && v.here == Here::One(save_of(one).to_string())) {
            self.versions.insert(version.id.clone(), node.clone());
        }
        node
    }

    /// What the user was asked and chose makes one save go on from another.
    fn chose(&mut self, world: &World, done: &Done, had: &[(Here, Option<Node>)], new: &[New]) -> Result<(), Wrong> {
        let (n, name) = (done.who, self.name(done.who).to_string());
        let asks = done.said.asked.iter().any(|asked| !asked.before);
        if self.on[n].mode == Some(StoreMode::Backup) && !matches!(done.act, Act::ToSync) && asks {
            return wrong(Rule::Choice, format!("{name} left the saves to Steam, and is asked about them"));
        }
        for Asked { mine: here, shown, took, done: came, before } in &done.said.asked {
            let mine = match before {
                true => Self::node(here, &self.on[n].page),
                false => Self::node(here, had.iter().rev().filter_map(|(_, node)| node.as_ref())),
            };
            let (Some(mine), Some(theirs)) = (mine, self.versions.get(shown).cloned()) else { continue };
            let same = |cloud: &Option<SnapshotSummary>, local: bool| match local {
                true => had.last().is_some_and(|(now, _)| now == here),
                false => cloud.as_ref().is_some_and(|c| c.id == *shown),
            };
            if matches!(came, Some(Outcome::Changed { cloud, local }) if same(cloud, *local)) {
                return wrong(Rule::Choice, format!("{name} chose between {mine} and {theirs}, and is told that they changed, which they didn't"));
            }
            let one_way = [(&mine, &theirs), (&theirs, &mine)].into_iter().find(|(newer, older)| self.goes_on(newer, older));
            // A page was looked at when it was made.
            if let Some((newer, older)) = one_way.filter(|_| !self.on[n].forgot && !before) {
                return wrong(Rule::Question, format!("{name} is asked to choose between {mine} and {theirs}, and {newer} goes on from {older}"));
            }
            // They are told when nothing came of it.
            match took.filter(|_| !matches!(came, Some(Outcome::Changed { .. } | Outcome::Offline { .. }))) {
                Some(Side::Cloud) => {
                    if !self.is_kept(&mine) {
                        return wrong(Rule::Lost, format!("{name} took {theirs}, and {mine} wasn't kept"));
                    }
                    // The newest is taken as it is: what they had is only
                    // kept beside when they went back to it.
                    let theirs = match self.goes_on(&mine, &theirs) {
                        true => theirs,
                        false => self.goes_with(n, &theirs, &mine, new),
                    };
                    let now = world.devices[n].now().saves.clone();
                    // The game may have written again since.
                    let written = had.len() > 1 && had.last().is_some_and(|(here, _)| *here == now);
                    if now.saves() == [save_of(&theirs)] {
                        self.on[n].last = Some(theirs);
                    } else if matches!(came, Some(Outcome::Pulled { .. })) && !matches!(now, Here::Mix(_)) && !written {
                        return wrong(Rule::Choice, format!("{name} took {theirs} and has {now}"));
                    }
                }
                Some(Side::Own) => self.on[n].last = Some(self.goes_with(n, &mine, &theirs, new)),
                None => {}
            }
        }
        if done.said.asked.len() > 2 {
            return wrong(Rule::Choice, format!("{name} was asked {} times and got nowhere", done.said.asked.len()));
        }
        Ok(())
    }

    /// Whether an act changes the saves without Ludonimbus: the user does, or
    /// Steam, which keeps them.
    fn moves_saves(act: &Act, mode: Option<StoreMode>) -> bool {
        match act {
            Act::Delete | Act::CardOut | Act::CardIn => true,
            Act::Launch(_) => mode == Some(StoreMode::Backup),
            _ => false,
        }
    }

    /// Whether an act leaves the saves on the device as they are: it looks, or
    /// uploads them.
    fn only_uploads(act: &Act) -> bool {
        matches!(act, Act::Look | Act::Learn | Act::SyncAll | Act::Keep | Act::Checkpoint)
    }

    /// The saves on device `n` were the first and are the second.
    fn moved(&mut self, n: usize, (was, last): &(Here, Option<Node>), now: &Here, done: &Done, quiet: bool) -> Result<(), Wrong> {
        if was == now || *was == Here::Nothing || quiet {
            return Ok(());
        }
        let name = self.name(n).to_string();
        let mine: Vec<Node> = Self::node(was, last.iter()).map_or_else(|| was.saves(), |node| vec![node]);
        match now {
            Here::Nothing => return wrong(Rule::Replaced, format!("{name} had {was} and has nothing")),
            // Only a program that ended leaves things half done.
            Here::Mix(_) if matches!(was, Here::One(_)) && !done.said.ended => {
                return wrong(Rule::Torn, format!("{name} had {was} and has {now}"));
            }
            Here::One(save) if matches!(was, Here::One(_)) => {
                // The user went back to it: restored it, or chose it over this.
                let chose = |a: &Asked| a.took == Some(Side::Cloud) && a.mine == *was && self.versions.get(&a.shown).is_some_and(|s| save_of(s) == save);
                let back = done.who == n && (done.said.restored.as_deref() == Some(save) || done.said.asked.iter().any(chose));
                let newer = |of: &str| self.from.keys().chain([save]).filter(|k| save_of(k) == save).any(|s| self.goes_on(s, of));
                if let Some(mine) = mine.iter().find(|m| !back && !newer(m)) {
                    return wrong(Rule::Replaced, format!("{name} had {mine} and has {now}, which doesn't go on from it"));
                }
            }
            _ => {}
        }
        match mine.iter().find(|m| !now.saves().contains(&save_of(m).to_string()) && !self.is_kept(m)) {
            Some(gone) => wrong(Rule::Lost, format!("{name} had {gone}; it was replaced and is nowhere")),
            None => Ok(()),
        }
    }

    /// What came of an act, for the log of a story.
    pub fn told(&self, said: &Said) -> String {
        let save = |id: &String| self.versions.get(id).cloned().unwrap_or_else(|| "something".into());
        let mut words = Vec::new();
        for Asked { mine, shown, took, .. } in &said.asked {
            let took = match took {
                Some(Side::Cloud) => "takes the cloud's",
                Some(Side::Own) => "keeps its own",
                None => "leaves it at that",
            };
            words.push(format!("is asked, {mine} or the cloud's {}, and {took}", save(shown)));
        }
        words.extend(said.steam.as_ref().map(|steam| match steam {
            Steam::Brought(save) => format!("Steam brings {save}"),
            Steam::Asked(save) => format!("Steam has {save} and asks"),
        }));
        words.extend(said.outcome.as_ref().and_then(|outcome| {
            Some(match outcome {
                Outcome::Conflict { .. } => return None,
                Outcome::UpToDate => "nothing to do".into(),
                Outcome::Uploaded { id } => format!("uploads {}", save(id)),
                Outcome::Queued { id, reason } => format!("{} waits: {reason}", save(id)),
                Outcome::Pulled { id, .. } => format!("gets {}", save(id)),
                Outcome::Skipped { why, cloud } => format!("leaves {} in the cloud: {why:?}", save(&cloud.id)),
                Outcome::Offline { message } => format!("offline: {message}"),
                Outcome::Changed { .. } => CHANGED.into(),
                other => format!("{other:?}"),
            })
        }));
        words.extend(
            said.page
                .as_ref()
                .map(|page| format!("the page says {:?}{}", page.status, page.head.as_ref().map_or(String::new(), |h| format!(" and shows {}", save(&h.id))))),
        );
        words.extend(said.error.as_ref().map(|e| format!("error: {}", e.chars().take(200).collect::<String>())));
        words.extend(said.panicked.as_ref().map(|p| format!("panicked: {p}")));
        words.join("; ")
    }

    /// What is where, for the log of a story: the versions on each line, oldest
    /// first, with a star at the newest and those kept beside in brackets,
    /// and what waits.
    pub fn map(&self) -> String {
        let mut lines: BTreeMap<&str, Vec<&Version>> = BTreeMap::new();
        self.cloud.values().for_each(|v| lines.entry(&v.line).or_default().push(v));
        let heads: BTreeSet<&str> = self.lines().iter().flat_map(|(all, heads)| heads.iter().map(|&h| all[h].entry.id.as_str())).collect();
        let node = |id: &str, here: &Here| self.versions.get(id).cloned().unwrap_or_else(|| here.to_string());
        let mut parts: Vec<String> = Vec::new();
        for (line, mut all) in lines {
            all.sort_by_key(|v| (v.entry.created_at, v.entry.id.clone()));
            let all = all.into_iter().map(|v| match (node(&v.entry.id, &v.here), heads.contains(v.entry.id.as_str())) {
                (name, true) => format!("{name}*"),
                (name, _) if v.entry.is_side() || v.entry.is_incomplete() => format!("({name})"),
                (name, _) => name,
            });
            parts.push(format!("{}: {}", line.replace("games/", "").replace("/saves/", "/"), all.collect::<Vec<_>>().join(" ")));
        }
        for (n, on) in self.on.iter().enumerate().filter(|(_, on)| !on.waiting.is_empty()) {
            let all: Vec<String> = on.waiting.iter().map(|(id, here)| node(id, here)).collect();
            parts.push(format!("waits on {}: {}", self.name(n), all.join(" ")));
        }
        parts.join("; ")
    }

    /// The versions that can be the newest on each line, oldest first, with
    /// the numbers of those Ludonimbus takes for the newest.
    fn lines(&self) -> Vec<(Vec<&Version>, Vec<usize>)> {
        let mut lines: BTreeMap<&str, Vec<&Version>> = BTreeMap::new();
        for version in self.cloud.values().filter(|v| !v.entry.is_side() && !v.entry.is_incomplete()) {
            lines.entry(&version.line).or_default().push(version);
        }
        let mut lines: Vec<Vec<&Version>> = lines.into_values().collect();
        lines.iter_mut().for_each(|all| all.sort_by(|a, b| (a.entry.created_at, &a.entry.id).cmp(&(b.entry.created_at, &b.entry.id))));
        let heads = |all: &[&Version]| heads_of(&all.iter().map(|v| v.entry.clone()).collect::<Vec<_>>());
        lines.into_iter().map(|all| (heads(&all), all)).map(|(heads, all)| (all, heads)).collect()
    }

    /// The versions in the cloud, and the ones that wait.
    fn look_at_versions(&self, old: &BTreeMap<String, Version>, was: &[On]) -> Result<(), Wrong> {
        for (_, version) in self.cloud.iter().filter(|(path, _)| !old.contains_key(*path)) {
            if !matches!(version.here, Here::One(_)) {
                return wrong(Rule::Mixed, format!("{} uploaded {}", version.entry.device_name, version.here));
            }
        }
        if let Some(version) = self.cloud.values().find(|v| v.broken && !v.entry.is_incomplete()) {
            return wrong(Rule::Lost, format!("{} is in the cloud without all of its files, and nothing says so", version.here));
        }
        for (n, on) in self.on.iter().enumerate() {
            if let Some(here) = on.waiting.values().find(|h| !matches!(h, Here::One(_))) {
                return wrong(Rule::Mixed, format!("{here} waits on {}", self.name(n)));
            }
        }
        // What was kept still is, or a device has it: old versions are let go.
        let ids = old.values().map(|v| &v.entry.id).chain(was.iter().flat_map(|on| on.waiting.keys()));
        let has = |node: &str| self.on.iter().filter(|on| on.here != Here::Nothing).filter_map(|on| on.last.as_ref()).any(|n| self.goes_on(n, node));
        for node in ids.filter_map(|id| self.versions.get(id)).collect::<BTreeSet<_>>() {
            if !self.is_kept(node) && !has(node) {
                return wrong(Rule::Lost, format!("{node} was in the cloud or waited for it, and is nowhere"));
            }
        }
        let waits = |node: &str| self.on.iter().flat_map(|on| on.waiting.keys()).filter_map(|id| self.versions.get(id)).any(|n| n == node);
        for (all, heads) in self.lines() {
            let node = |n: usize| self.versions.get(&all[n].entry.id).map(String::as_str).unwrap_or_default();
            for n in 0..all.len() {
                let newer = (0..all.len()).find(|&m| node(m) != node(n) && self.goes_on(node(m), node(n)));
                let counts = heads.iter().any(|&h| save_of(node(h)) == save_of(node(n)));
                match newer {
                    None if !counts => {
                        let over: Vec<&str> = heads.iter().map(|&h| node(h)).collect();
                        return wrong(Rule::GoneOver, format!("{} was gone over by {}, which doesn't go on from it", node(n), over.join(" and ")));
                    }
                    // What the user chose can be on its way.
                    Some(m) if heads.last() == Some(&n) && !waits(node(m)) => {
                        return wrong(Rule::Older, format!("{} is taken for the newest, and {} goes on from it", node(n), node(m)));
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }

    /// What the user set stays as they set it.
    fn look_at_settings(&mut self, world: &World, all: &[&Done]) -> Result<(), Wrong> {
        for (n, device) in world.devices.iter().enumerate() {
            let now = mode(device);
            let by_user = all.iter().any(|d| d.who == n && matches!(d.act, Act::ToSync | Act::ToBackup | Act::AddAgain | Act::Import));
            // Without one the game isn't in the library.
            if now != self.on[n].mode && self.on[n].mode.is_some() && !by_user {
                return wrong(Rule::Choice, format!("{} had {:?} and has {now:?}", self.name(n), self.on[n].mode));
            }
            self.on[n].mode = now;
        }
        Ok(())
    }

    /// What is to be known of a device later: the page it has open, the save
    /// the game was left with, and whether it can know from here on what its
    /// saves go on from.
    fn remembers(&mut self, world: &World, done: &Done, was: &On) {
        let n = done.who;
        let on = &mut self.on[n];
        let mine = on.last.clone().filter(|_| matches!(on.here, Here::One(_)));
        match done.act {
            Act::Look => on.page = mine.clone(),
            Act::Exit => on.left = mine.clone().filter(|mine| done.said.error.is_none() && was.last.as_ref() == Some(mine)),
            Act::AddAgain | Act::Import => (on.left, on.synced) = (None, false),
            // Its saves are for the user to say something about again.
            Act::Turn(..) | Act::KeepApart(_) => on.left = None,
            _ => {}
        }
        on.synced |= mine.is_some() && matches!(done.said.outcome, Some(Outcome::UpToDate | Outcome::Uploaded { .. } | Outcome::Pulled { .. }));
        let at = world.devices[n].now().state.last_synced_id.as_ref().and_then(|id| self.versions.get(id).cloned());
        let steams = self.on[n].mode == Some(StoreMode::Backup);
        if steams || matches!(done.act, Act::AddAgain | Act::Import | Act::CardIn) || done.said.ended || done.said.error.is_some() {
            self.on[n].forgot = true;
        } else if at.is_some()
            && at == self.on[n].last
            && matches!(done.said.outcome, Some(Outcome::UpToDate | Outcome::Pulled { .. } | Outcome::Uploaded { .. }))
        {
            self.on[n].forgot = false;
        }
    }

    /// What a sync says it did is so: the saves are in the cloud, or wait for
    /// it, or were replaced. What was restored is here and the newest.
    fn look_at_outcome(&self, world: &World, done: &Done) -> Result<(), Wrong> {
        let (name, on) = (self.name(done.who), &self.on[done.who]);
        let in_cloud = |id: &String| self.cloud.values().any(|v| v.entry.id == *id);
        let beside = world.devices[done.who].now().beside.clone();
        if let (Some(save), Some(_)) = (&done.said.restored, &done.said.outcome) {
            let (save, line) = (Here::One(save.clone()), self.lines_of(world).swap_remove(done.who));
            let newest = self.lines().into_iter().filter(|(all, _)| all[0].line == line);
            let newest: Vec<&Here> = newest.flat_map(|(all, heads)| heads.into_iter().map(move |h| &all[h].here)).collect();
            if on.here != save || !newest.iter().copied().chain(on.waiting.values()).any(|here| *here == save) {
                let newest: Vec<String> = newest.into_iter().map(Here::to_string).collect();
                return wrong(Rule::Choice, format!("{name} restored {save} and has {}, and the newest is {}", on.here, newest.join(" and ")));
            }
        }
        match (&done.said.outcome, &on.here, &on.last) {
            (Some(Outcome::UpToDate), Here::One(_), Some(mine)) if !self.is_kept(mine) => {
                wrong(Rule::Page, format!("{name} is told that there is nothing to do, and {mine} is nowhere else"))
            }
            (Some(Outcome::Uploaded { id }), ..) if !in_cloud(id) => wrong(Rule::Page, format!("{name} is told that something was uploaded, and it wasn't")),
            (Some(Outcome::Queued { id, .. }), ..) if !in_cloud(id) && !on.waiting.contains_key(id) => {
                wrong(Rule::Page, format!("{name} is told that something waits, and nothing does"))
            }
            (Some(Outcome::Pulled { .. }), ..) if done.said.came.is_none() && !beside.is_empty() => {
                wrong(Rule::Torn, format!("{name} has {}, and beside it {}", on.here, beside.join(", ")))
            }
            _ => Ok(()),
        }
    }

    /// What the page says is so.
    fn look_at_page(&self, world: &World, done: &Done) -> Result<(), Wrong> {
        let Some(page) = &done.said.page else { return Ok(()) };
        let (n, name, on) = (done.who, self.name(done.who), &self.on[done.who]);
        // Of a mix it can say what it likes, but not that it is in sync.
        let mine = on.last.as_ref().filter(|_| matches!(on.here, Here::One(_)));
        let shown = page.head.as_ref().and_then(|h| self.versions.get(&h.id));
        let says = |what: String| wrong(Rule::Page, format!("{name}'s page says {:?} and shows {}: {what}", page.status, shown.map_or("nothing", |s| s)));
        let in_cloud = |id: &String| self.cloud.values().any(|v| v.entry.id == *id);
        match (page.status, mine, shown) {
            (Status::Conflict, ..) if on.mode == Some(StoreMode::Backup) => {
                wrong(Rule::Choice, format!("{name} left the saves to Steam, and the page has a question about them"))
            }
            (Status::Synced, Some(mine), Some(shown)) if save_of(mine) != save_of(shown) => says(format!("it has {mine}")),
            (Status::Synced, None, _) => says(format!("it has {}", on.here)),
            (Status::Synced, ..) if page.pending == 0 && !on.waiting.keys().all(in_cloud) => {
                says("something waits that isn't in the cloud, and it doesn't say so".into())
            }
            (Status::CloudNewer, Some(mine), Some(shown)) if !self.goes_on(shown, mine) => says(format!("it has {mine}, which that doesn't go on from")),
            (Status::LocalChanged, Some(mine), Some(shown)) if !self.goes_on(mine, shown) => says(format!("it has {mine}, which doesn't go on from that")),
            (Status::Conflict, Some(mine), Some(shown)) if !on.forgot && (self.goes_on(mine, shown) || self.goes_on(shown, mine)) => {
                wrong(Rule::Question, format!("{name}'s page sets {mine} against {shown}, and one goes on from the other"))
            }
            (Status::CanRestore | Status::Empty | Status::SavesMissing, Some(mine), _) => says(format!("it has {mine}")),
            (Status::Offline, ..) if !world.devices[n].is_offline() && done.said.came.is_none() => says("the cloud can be reached".into()),
            (Status::Error, ..) if done.said.came.is_none() => says(page.message.clone().unwrap_or("why?".into())),
            _ => Ok(()),
        }
    }

    // --------------------------------------------------------------- at the end

    /// Everybody is online and the background did its work: what was played is
    /// in the cloud, and nothing is to wait any more, but for what a question
    /// to the user holds up.
    pub fn look_at_what_waits(&mut self, world: &World) {
        let waits = |n: usize| {
            let on = &self.on[n];
            let all: Vec<String> = on.waiting.values().map(Here::to_string).collect();
            let has = |left: &&Node| matches!(on.here, Here::One(_)) && on.last.as_ref() == Some(left);
            match on.left.as_ref().filter(has).filter(|left| !self.is_in_cloud(left)) {
                _ if world.devices[n].now().state.conflict.is_some() => None,
                _ if !all.is_empty() => Some(format!("{} still waits on {}, which is online", all.join(", "), self.name(n))),
                left => left.map(|left| format!("{} is online and has {left}, which isn't in the cloud and doesn't wait for it either", self.name(n))),
            }
        };
        self.waits = (0..self.on.len()).find_map(waits);
    }

    /// What must hold when all is done: everybody was online, the background
    /// did its work, and everybody started the game and took the cloud's
    /// saves when asked, more than once.
    pub fn at_the_end(&self, world: &World) -> Result<(), Wrong> {
        if let Some(what) = &self.waits {
            return wrong(Rule::Waits, what);
        }
        let synced = || (0..self.on.len()).filter(|&n| self.on[n].mode != Some(StoreMode::Backup));
        let lines = self.lines_of(world);
        for n in synced() {
            let (name, on) = (self.name(n), &self.on[n]);
            if world.devices[n].now().state.conflict.is_some() || !on.waiting.is_empty() {
                return wrong(Rule::Stuck, format!("{name} still has a question open or something waiting"));
            }
            if let Some(other) = synced().find(|&m| lines[m] == lines[n] && self.on[m].here != on.here) {
                return wrong(Rule::Stuck, format!("{name} has {} and {} {}", on.here, self.name(other), self.on[other].here));
            }
        }
        for n in (0..self.on.len()).filter(|_| !self.keep_apart) {
            let share = |m: usize| match self.versions_apart {
                true => self.devices[m].kind == self.devices[n].kind && [m, n].iter().any(|&n| self.on[n].here != Here::Nothing),
                false => self.devices[m].kind.saves() == self.devices[n].kind.saves(),
            };
            if let Some(other) = (0..n).find(|&m| share(m) && lines[m] != lines[n]) {
                return wrong(Rule::Apart, format!("{} and {} don't share their saves", self.name(other), self.name(n)));
            }
        }
        Ok(())
    }

    /// The line each device's saves are on: as it noted it, else where the
    /// version is that it has. One that keeps its games to itself has a line
    /// of its own for a game that hasn't synced yet, whatever it looked at.
    fn lines_of(&self, world: &World) -> Vec<String> {
        let line = |device: &Device| {
            let now = device.now();
            let state = &now.state;
            if state.last_synced_id.is_none() && state.pending.is_empty() && now.config.independent_saves {
                return format!("{}'s own", device.who.name);
            }
            let noted = state.line.as_ref().map(|l| l.dir().to_string());
            let at = state.last_synced_id.clone().unwrap_or_default();
            noted.or_else(|| self.cloud.values().find(|v| v.entry.id == at).map(|v| v.line.clone())).unwrap_or_default()
        };
        world.devices.iter().map(line).collect()
    }

    /// Where everybody is, for a comparison with the same story told another
    /// way.
    pub fn ending(&self, world: &World) -> String {
        let lines = self.lines_of(world);
        let synced = |n: usize| world.devices[n].now().state.last_synced_id.is_some();
        let one = |n: usize| {
            let with = (0..n).find(|&m| synced(m) && synced(n) && lines[m] == lines[n]).map(|m| format!(", with {}", self.name(m)));
            let asked = if world.devices[n].now().state.conflict.is_some() { ", is asked" } else { "" };
            format!("{} has {}, {} waiting{}{asked}", self.name(n), self.on[n].here, self.on[n].waiting.len(), with.unwrap_or_default())
        };
        (0..self.on.len()).map(one).collect::<Vec<_>>().join("; ")
    }
}
