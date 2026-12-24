//! What must hold in the small world after every step, whatever happened
//! ([`Rule`]), and what is needed to tell: which save goes on from which.
//!
//! A save goes on from what was there when it was made. When the user chooses
//! one save over another, the one they took goes on from the other as well:
//! they saw both. A save that is restored is made again ([`Node`]) and goes
//! on from all there was. Nothing else makes one save go on from another.
//! What Ludonimbus says about it (versions, their counts, what a device
//! remembers) is only looked at to see whether it agrees.
//!
//! Where Steam keeps the saves, it changes them between two sessions and
//! doesn't say so. So there are cases in which nobody can tell what a save
//! went on from ([`Model::unseen`]). Then the devices may ask, and nothing
//! more.

use super::story::{Act, Group, Kind, Side, When, Who};
use super::world::{files_of, hash, text_of, Asked, Device, Here, Said, Steam, Stop, World};
use ludonimbus_core::cloud::line::heads_of;
use ludonimbus_core::cloud::v2::{self, IndexEntry, Manifest};
use ludonimbus_core::config::StoreMode;
use ludonimbus_core::snapshot::SnapshotSummary;
use ludonimbus_core::sync::{Outcome, Status, WhoChanged};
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
    /// Saves are nowhere any more, and nothing goes on from them. Or an old
    /// version was let go though there is room for it.
    Lost,
    /// The newest saves in the cloud aren't the newest any more, though
    /// nothing goes on from them, and nobody chose that.
    GoneOver,
    /// The saves of a game were gone, and what it saved when it was begun
    /// anew takes the place of them, or the page says that it goes on from
    /// them: of the very version the device was at. In the place of any other
    /// it is [`Rule::GoneOver`].
    Anew,
    /// Older saves are taken for the newest.
    Older,
    /// The user is to choose between saves of which one goes on from the
    /// other, as far as anybody can know, or which are the same. Or they are
    /// told of them what isn't so.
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
    /// What the user chose wasn't done, or was changed. Or they are asked the
    /// same again.
    Choice,
    /// The page says something that isn't so, or a sync does of what it did.
    Page,
    /// Something still waits for the cloud though it can be reached, or what
    /// was played while it couldn't be isn't there. Or the user has to choose
    /// after playing, and what was played is only here.
    Waits,
    /// It doesn't come to an end, whatever the user does: devices still have
    /// different saves, or what one has never got to the cloud.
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
        let all = [Replaced, Lost, GoneOver, Anew, Older, Question, Mixed, Torn, Foreign, Apart, Choice, Page, Waits, Stuck, Differs, Panicked];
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
    /// The version it is at, by its id.
    at: Option<String>,
    /// The one it was at last, also when it forgot that since: the game was
    /// added again.
    was_at: Option<String>,
    /// All that had been in the history when it was last in step with the
    /// cloud: nothing of that can be what is played here from then on.
    heard: BTreeSet<Node>,
    /// The one that was played here last.
    played: Option<Node>,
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
    /// The game isn't new to it any more, since it was added: it made or got
    /// a version of it, or shares the saves of another one, the console's.
    begun: bool,
    /// The user picked the folder with its saves.
    elsewhere: bool,
    /// Ludonimbus can't know what the saves here go on from: Steam brings
    /// them, the game was added again, a card came back with saves on it, they
    /// are in another folder, or the program ended or gave up while it
    /// replaced them, went to another line, or synced for the first time. It
    /// may ask then, and nothing more.
    forgot: bool,
    /// It came to another line, and can't know how its saves stand to those
    /// others put there. About its own it needn't ask.
    came: bool,
    /// Syncing is paused on it.
    paused: bool,
    /// It keeps the saves of the game to itself: the game was new to it when
    /// it kept games apart.
    own: bool,
    /// The launch wrapper watches the game since it started.
    watched: bool,
    /// The save the game wrote last since then, or since it was left last.
    playing: Option<Node>,
    /// The saves its user chose an older one over. Back on a line where one of
    /// them is the newest, what it has comes after that.
    gave_up: BTreeSet<Node>,
    /// The versions its user gave up for what it has, without making another of
    /// it. The rest hear of that with what is played here next.
    passed_over: BTreeSet<Node>,
    /// The save its user was asked about last, and didn't say.
    open: Option<Node>,
    /// What its user said when they were asked: a save, and a version they
    /// gave up for it. Since then it only synced and looked.
    answered: BTreeSet<(String, String)>,
}

/// How a save came about that the game made.
#[derive(Debug, Clone)]
struct Made {
    /// The version the device was at, by its id, and the one that waited there
    /// on top of it.
    at: Vec<String>,
    /// What was there then, as far as the user hasn't chosen this over it.
    on: Vec<Node>,
    /// Somebody watched the game from its start to its end: that this goes on
    /// from what was there is certain. Else it is likely where Ludonimbus syncs
    /// the game, and no more ([`Model::is_sure`]).
    watched: bool,
    /// The saves were gone: the game was begun anew.
    anew: bool,
}

/// An act that was done, and by whom.
pub struct Done<'a> {
    pub who: usize,
    pub act: &'a Act,
    pub said: &'a Said,
}

impl Done<'_> {
    /// The saves are in another folder now.
    fn picked(&self) -> bool {
        matches!(self.act, Act::Pick(_))
    }

    /// The game was added to the library again. From the cloud's list it isn't
    /// when it has another id there.
    fn added(&self) -> bool {
        matches!(self.act, Act::AddAgain | Act::Import) && !self.said.idle
    }
}

pub struct Model {
    devices: Vec<Who>,
    /// Which save a file's content belongs to, and which file of it that is.
    files: HashMap<String, (String, String)>,
    /// What each save goes on from.
    from: BTreeMap<Node, BTreeSet<Node>>,
    /// The ones among these that Ludonimbus can't know of. Where Steam keeps
    /// the saves: nobody watched the game from its start to its end, or there
    /// were no saves when it began; or the user chose in Steam's own window; or
    /// the older one wasn't in the cloud when the newer one came there. Where it
    /// doesn't: the device had forgotten what its saves were when the game wrote
    /// the newer one ([`On::forgot`]). The game was added again before
    /// anything was made of the newer one; or the user had chosen, and the
    /// program ended or the cloud couldn't be reached before that was done.
    unseen: BTreeMap<Node, BTreeSet<Node>>,
    /// What a save took the place of that the user restored, when the program
    /// ended before it could say so. Ludonimbus can't know of that either, but
    /// the user wanted it.
    unsaid: BTreeMap<Node, BTreeSet<Node>>,
    /// How each save came about that a game made.
    made: BTreeMap<Node, Made>,
    /// Which save every version is, by its id: one that waits, one in the
    /// cloud, and one that was there.
    versions: BTreeMap<String, Node>,
    on: Vec<On>,
    /// By its file in the cloud.
    cloud: BTreeMap<String, Version>,
    /// The saves the user kept by hand.
    kept: BTreeSet<String>,
    /// The saves a user went back from, to the newest there was.
    went_back: BTreeSet<Node>,
    /// The saves that Steam put others in the place of, which don't go on from
    /// them: it hadn't heard of what the user restored. The device's next
    /// version takes their place all the same.
    put_back: BTreeSet<Node>,
    /// The versions of the devices that keep their saves to themselves.
    own: BTreeSet<String>,
    /// The saves that were in the cloud, whether they still are or not.
    been_there: BTreeSet<String>,
    /// What was in the history of the cloud, whether it still is or not, and
    /// the devices that uploaded it.
    history: BTreeMap<Node, BTreeSet<usize>>,
    /// The user had a device keep its games to itself: devices need not go on
    /// from each other's saves.
    keep_apart: bool,
    /// Those with another version of the game need not, the ones with the
    /// same still do.
    versions_apart: bool,
    /// What still waited when nothing was in its way.
    waits: Option<String>,
    /// The versions that were the newest before the step, and those that came
    /// with it.
    newest: BTreeSet<String>,
    /// What the story came by.
    pub met: BTreeSet<Met>,
}

/// How a save was made that comes to a cloud whose newest version has the
/// saves it was played on and is another one: somebody went back to them, or
/// chose them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Met {
    Watched,
    /// Not from its start to its end.
    Unwatched,
    /// The game was begun anew: those saves were gone here.
    Anew,
    /// It was watched, but this may be what they gave up for them
    /// ([`Model::may_be_given_up`]).
    Unheard,
    /// It is what they gave up: that got there without Ludonimbus.
    GivenUp,
}

/// The version a device is at when a sync ended so.
fn at_now(out: &Outcome) -> Option<&String> {
    match out {
        Outcome::Uploaded { id } | Outcome::Queued { id, .. } | Outcome::Pulled { id, .. } => Some(id),
        _ => None,
    }
}

/// What the log says when a choice wasn't carried out ([`Outcome::Changed`]).
pub const CHANGED: &str = "is told that it isn't so any more";

/// The saves of a line are the player's of the console: the line the Switch
/// itself is on.
fn is_console(line: &str) -> bool {
    line.rsplit('/').next().is_some_and(|l| l.starts_with("switch-"))
}

/// Who keeps the saves of a game installed through Steam.
pub fn mode(device: &Device) -> Option<StoreMode> {
    device.now().entry.as_ref().and_then(|g| g.store.as_ref()).map(|s| s.mode)
}

/// The versions that can be the newest on each line, oldest first, with the
/// numbers of those Ludonimbus takes for the newest.
fn lines_in(cloud: &BTreeMap<String, Version>) -> Vec<(Vec<&Version>, Vec<usize>)> {
    let mut lines: BTreeMap<&str, Vec<&Version>> = BTreeMap::new();
    for version in cloud.values().filter(|v| !v.entry.is_side() && !v.entry.is_incomplete()) {
        lines.entry(&version.line).or_default().push(version);
    }
    let mut lines: Vec<Vec<&Version>> = lines.into_values().collect();
    lines.iter_mut().for_each(|all| all.sort_by(|a, b| (a.entry.created_at, &a.entry.id).cmp(&(b.entry.created_at, &b.entry.id))));
    let heads = |all: &[&Version]| heads_of(&all.iter().map(|v| v.entry.clone()).collect::<Vec<_>>());
    lines.into_iter().map(|all| (heads(&all), all)).map(|(heads, all)| (all, heads)).collect()
}

impl Model {
    pub fn new<'a>(world: &World, saves: impl Iterator<Item = &'a str>) -> Model {
        let files = saves.flat_map(|s| files_of(s).iter().map(move |f| (hash(&text_of(s, f)), (s.to_string(), f.to_string())))).collect();
        Model {
            devices: world.devices.iter().map(|d| d.who.clone()).collect(),
            files,
            from: BTreeMap::new(),
            unseen: BTreeMap::new(),
            unsaid: BTreeMap::new(),
            made: BTreeMap::new(),
            versions: BTreeMap::new(),
            on: world.devices.iter().map(|d| On { mode: mode(d), ..On::default() }).collect(),
            cloud: BTreeMap::new(),
            kept: BTreeSet::new(),
            went_back: BTreeSet::new(),
            put_back: BTreeSet::new(),
            own: BTreeSet::new(),
            been_there: BTreeSet::new(),
            history: BTreeMap::new(),
            keep_apart: false,
            versions_apart: false,
            waits: None,
            newest: BTreeSet::new(),
            met: BTreeSet::new(),
        }
    }

    fn name(&self, n: usize) -> &str {
        &self.devices[n].name
    }

    // ------------------------------------------------- which goes on from which

    /// Whether `newer` goes on from `older`, or is it.
    fn goes_on(&self, newer: &str, older: &str) -> bool {
        self.comes_to(newer, |node| node == older, |_, _| true)
    }

    /// Whether `newer` was made of `older` by playing alone: no user had to
    /// choose between saves for that.
    fn played_on(&self, newer: &str, older: &str) -> bool {
        let mut next = vec![save_of(newer)];
        let mut seen = BTreeSet::new();
        while let Some(save) = next.pop() {
            if save == save_of(older) {
                return true;
            }
            if seen.insert(save) {
                next.extend(self.made.get(save).into_iter().flat_map(|made| &made.on).map(|node| save_of(node)));
            }
        }
        false
    }

    /// Whether Ludonimbus can know that it does.
    fn can_know(&self, newer: &str, older: &str) -> bool {
        self.comes_to(newer, |node| node == older, |node, from| self.is_seen(node, from) && !self.is_in(&self.unsaid, node, from))
    }

    fn is_seen(&self, node: &str, from: &str) -> bool {
        !self.is_in(&self.unseen, node, from)
    }

    fn is_in(&self, steps: &BTreeMap<Node, BTreeSet<Node>>, node: &str, from: &str) -> bool {
        steps.get(node).is_some_and(|all| all.contains(from))
    }

    /// Whether `newer` goes on from what is in `older`, which was made again:
    /// from another making of it, and it is nothing, nor goes on from
    /// anything, that this one took the place of, as far as that can be known.
    fn goes_on_from_the_same(&self, newer: &str, older: &str) -> bool {
        self.is_of_the_same(newer, older, |_, _| true)
    }

    /// The same as far as Ludonimbus can know it.
    fn can_know_the_same(&self, newer: &str, older: &str) -> bool {
        self.is_of_the_same(newer, older, |node, from| self.is_seen(node, from))
    }

    fn is_of_the_same(&self, newer: &str, older: &str, counts: impl Fn(&str, &str) -> bool) -> bool {
        let same = |node: &str| save_of(node) == save_of(older);
        let went_over = |node: &str| self.comes_to(older, |one| save_of(one) == save_of(node), |node, from| self.is_seen(node, from));
        let may = |node: &str| same(node) || !went_over(node);
        !same(newer) && may(newer) && self.comes_to(newer, same, |node, from| counts(node, from) && may(from))
    }

    /// Whether anybody can be sure that `newer`, which device `n` has or is to
    /// get, goes on from the saves in version `id`. It was played on that very
    /// version, or on one that was. That those saves are in another version says
    /// nothing: a user went back to them there, or chose them, and who is at the
    /// one before can have lost them since. All that was played from them on has
    /// to have been watched then, and what that user gave up for them can't have
    /// been this ([`Self::may_be_given_up`]).
    fn is_sure(&self, n: usize, newer: &str, id: &str) -> bool {
        let Some(older) = self.versions.get(id) else { return false };
        let on_it = |node: &str| self.made.get(node).is_some_and(|made| !made.anew && made.at.iter().any(|at| at == id));
        let likely = |node: &str, from: &str| self.made.get(node).is_some_and(|m| !m.watched && m.on.iter().any(|n| n == from));
        let was_seen = || self.comes_to(newer, |node| save_of(node) == save_of(older), |node, from| !likely(node, from));
        self.comes_to(newer, on_it, |_, _| true) || (was_seen() && !self.may_be_given_up(n, id))
    }

    /// Whether a user may have given up what device `n` has under another name
    /// for version `id`, for all that anybody can tell. Progress gets to another
    /// device without Ludonimbus, before it is in the cloud: Steam brings it, or
    /// somebody copies the files. It isn't that when the device had heard of
    /// what they gave up before it was played, nor when a program watched that
    /// being played where it was uploaded.
    fn may_be_given_up(&self, n: usize, id: &str) -> bool {
        let Some(copy) = self.versions.get(id) else { return false };
        let heard: BTreeSet<&str> = self.on[n].heard.iter().chain([copy]).map(|node| save_of(node)).collect();
        let over = self.all_before(copy);
        over.iter().filter(|node| !heard.contains(save_of(node))).any(|node| {
            // One that was made again adds nothing to what that went on from.
            let Some(made) = self.made.get(*node) else { return save_of(node) == *node };
            let maker = self.maker(node);
            let told = match self.history.get(*node) {
                Some(by) => !made.at.is_empty() && by.iter().all(|by| Some(*by) == maker),
                // Only what came of it was uploaded.
                None => over.iter().any(|later| self.made.get(*later).is_some_and(|later| later.on.iter().any(|from| from == node))),
            };
            !(made.watched && told)
        })
    }

    /// All that `node` goes on from.
    fn all_before<'a>(&'a self, node: &'a str) -> BTreeSet<&'a str> {
        self.all_of(node, |_, _| true)
    }

    /// The same, as far as the steps `may` be gone.
    fn all_of<'a>(&'a self, node: &'a str, may: impl Fn(&str, &str) -> bool) -> BTreeSet<&'a str> {
        let (mut all, mut next) = (BTreeSet::new(), vec![node]);
        while let Some(node) = next.pop() {
            let from = self.from.get(node).into_iter().flatten().map(String::as_str);
            next.extend(from.filter(|from| may(node, from) && all.insert(*from)));
        }
        all
    }

    /// The device that a save was played on.
    fn maker(&self, node: &str) -> Option<usize> {
        self.devices.iter().position(|w| w.name.to_lowercase().starts_with(&node[..1]))
    }

    /// Of the save `mine` on device `n`, which is `at` this version, and the
    /// cloud's version `shown`: the one that goes on from the other, and that
    /// one, where that can be known.
    fn one_way<'a>(&'a self, n: usize, mine: &'a Node, at: Option<&String>, shown: &str) -> Option<(&'a Node, &'a Node)> {
        let theirs = self.versions.get(shown)?;
        let at = at.filter(|at| self.versions.get(*at).is_some_and(|node| save_of(node) == save_of(mine)));
        let on_theirs = self.can_know(mine, theirs) || self.can_know_the_same(mine, theirs);
        match () {
            _ if on_theirs && self.is_sure(n, mine, shown) => Some((mine, theirs)),
            _ if self.can_know(theirs, mine) && at.is_none_or(|at| self.is_sure(n, theirs, at)) => Some((theirs, mine)),
            _ => None,
        }
    }

    /// Whether `newer` goes on from saves that were begun anew on a device
    /// that was at version `id`, and had lost the saves of that; or at another
    /// with the same saves, when that was a newest one as well or came later.
    /// The one it was at may have been begun anew like that, too.
    fn begun_anew_at(&self, id: &str, newer: &str) -> bool {
        let save = |id: &str| self.versions.get(id).map(|node| save_of(node));
        let is_it = |at: &String| at == id || (save(at) == save(id) && (self.newest.contains(at) || id < at.as_str()));
        let (mut been, mut next) = (BTreeSet::from([newer]), vec![newer]);
        while let Some(node) = next.pop() {
            let at = || self.made.get(node).filter(|made| made.anew).into_iter().flat_map(|made| &made.at);
            if at().any(is_it) {
                return true;
            }
            let from = self.from.get(node).into_iter().flatten().chain(at().filter_map(|at| self.versions.get(at)));
            next.extend(from.map(String::as_str).filter(|from| been.insert(from)));
        }
        false
    }

    /// The rule that is broken when the versions `gone` have `by` in their
    /// place now: [`Rule::Anew`] when these were begun anew by who was at them,
    /// else `other`.
    fn broken<'a>(&self, gone: impl IntoIterator<Item = &'a String>, by: &[&str], other: Rule) -> Rule {
        let mut gone = gone.into_iter().peekable();
        let anew = gone.peek().is_some() && gone.all(|id| by.iter().any(|newer| self.begun_anew_at(id, newer)));
        if anew {
            Rule::Anew
        } else {
            other
        }
    }

    /// Whether what `newer` goes on from, as far as the steps `may` be gone,
    /// comes to one that `is` it.
    fn comes_to(&self, newer: &str, is: impl Fn(&str) -> bool, may: impl Fn(&str, &str) -> bool) -> bool {
        let (mut been, mut next) = (BTreeSet::from([newer]), vec![newer]);
        while let Some(node) = next.pop() {
            if is(node) {
                return true;
            }
            let from = self.from.get(node).into_iter().flatten().map(String::as_str);
            next.extend(from.filter(|from| may(node, from) && been.insert(from)));
        }
        false
    }

    fn note(&mut self, newer: &str, older: impl IntoIterator<Item = Node>) {
        let from = self.from.entry(newer.to_string()).or_default();
        let unseen = self.unseen.entry(newer.to_string()).or_default();
        let unsaid = self.unsaid.entry(newer.to_string()).or_default();
        for older in older.into_iter().filter(|n| n != newer) {
            unseen.remove(&older);
            unsaid.remove(&older);
            if let Some(made) = self.made.get_mut(newer) {
                made.on.retain(|n| *n != older);
            }
            from.insert(older);
        }
    }

    /// Nobody can tell what `newer` goes on from.
    fn nobody_saw(&mut self, newer: &Node) {
        let from = self.from.get(newer).cloned().unwrap_or_default();
        self.unseen.entry(newer.clone()).or_default().extend(from);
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

    /// Nothing came of this making of a save: it isn't what Steam brings.
    fn never_was(&mut self, node: &Node) {
        if !self.versions.values().chain(self.from.values().flatten()).any(|n| n == node) {
            self.from.remove(node);
            self.unseen.remove(node);
        }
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

    /// The game of device `n` can't read this save.
    fn is_foreign(&self, n: usize, node: &str) -> bool {
        self.maker(node).is_some_and(|m| self.devices[m].kind.saves() != self.devices[n].kind.saves())
    }

    /// The save is in the cloud or waits for it somewhere.
    fn is_kept(&self, node: &str) -> bool {
        self.is_in_cloud(node) || self.on.iter().flat_map(|on| on.waiting.keys()).any(|id| self.has(id, node))
    }

    /// The same for the save itself, whatever goes on from it.
    fn is_there(&self, save: &str) -> bool {
        let waiting = self.on.iter().flat_map(|on| on.waiting.values());
        self.cloud.values().filter(|v| !v.broken).map(|v| &v.here).chain(waiting).any(|here| *here == Here::One(save.to_string()))
    }

    /// Whether device `n` may ask about this version though one of the two
    /// saves goes on from the other. It may when its user hasn't said yet what
    /// they want with what it has: that stays open, also when somebody took it
    /// for the newest elsewhere and played on.
    fn may_ask(&self, n: usize, version: &str) -> bool {
        let on = &self.on[n];
        let own = on.waiting.contains_key(version) || self.cloud.values().any(|v| v.entry.id == version && v.entry.device_name == self.devices[n].name);
        on.forgot || (on.came && !own) || (on.open.is_some() && on.open == on.last)
    }

    /// This version is another device's, and that one or device `n` keeps its
    /// saves to itself.
    fn is_apart(&self, n: usize, version: &str) -> bool {
        let by = self.cloud.values().find(|v| v.entry.id == version).map(|v| &v.entry.device_name);
        by.is_some_and(|by| *by != self.devices[n].name) && (self.on[n].own || self.own.contains(version))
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
        for d in all.iter().filter(|d| d.added()) {
            self.on[d.who].own = world.devices[d.who].now().config.independent_saves;
        }
        let was = self.on.clone();
        // The saves each device had one after another, the ones the game
        // wrote among them.
        let mut had: Vec<Vec<(Here, Option<Node>)>> = was.iter().map(|on| vec![(on.here.clone(), on.last.clone())]).collect();
        // What the game wrote in between can go on from what was restored
        // right before: that was in its place, and what was there before
        // wasn't the same, or else what the game wrote still is.
        let restored_first = between.zip(done.said.restored.as_ref()).filter(|(d, save)| {
            let Some((played, at)) = d.said.played.as_ref().filter(|_| d.who == done.who && !d.picked()) else { return false };
            let still = done.said.outcome.is_some() && world.devices[d.who].now().saves == Here::One(played.clone());
            *at == Here::One(save.to_string()) && (was[d.who].here != *at || still)
        });
        if let Some((_, save)) = restored_first {
            self.restored(world, done, &had[done.who]);
            had[done.who].push((Here::One(save.clone()), self.on[done.who].last.clone()));
        }
        for d in &all {
            self.made_a_save(d, &mut had[d.who]);
        }
        if restored_first.is_none() {
            self.restored(world, done, &had[done.who]);
        }
        for (on, device) in self.on.iter_mut().zip(&world.devices) {
            let Some(line) = device.now().state.line.as_ref().map(|l| l.dir().to_string()) else { continue };
            on.came |= on.line.replace(line).is_some_and(|was| Some(was) != on.line);
        }
        let (old, new) = self.take_in(world, &had);
        let newest = lines_in(&old).into_iter().flat_map(|(all, heads)| heads.into_iter().map(move |h| all[h]));
        let came = self.cloud.iter().filter(|(path, v)| !old.contains_key(*path) && !v.entry.is_side()).map(|(_, v)| v);
        self.newest = newest.chain(came).map(|v| v.entry.id.clone()).collect();
        self.what_was_seen(world, done, between, &new);
        self.came_to_be_restored(world, done, &had[done.who], &new);
        all.iter().for_each(|d| self.meets(d, &old));
        for d in &all {
            self.chose(world, d, &had[d.who], (&old, &new))?;
        }
        self.came_back(&new);
        self.went_over(&old);
        let paused = |n: usize| was[n].paused && !all.iter().any(|d| d.who == n && *d.act == Act::Pause(false));
        for (n, had) in had.iter().enumerate() {
            let now = world.devices[n].now().saves.clone();
            let at = &had.last().unwrap().0;
            // Those of a device that synced some; a new one gets them like that.
            let gone = *at == Here::Nothing && was[n].synced;
            let stopped = Self::stopped(done, between).is_some_and(|(who, stop)| who == n && !matches!(stop, Stop::There(_)));
            let steams = was[n].mode == Some(StoreMode::Backup);
            let leaves = |d: &Done| {
                let to_steam = steams && matches!(d.act, Act::Launch(_) | Act::Exit | Act::Background | Act::Sync(_));
                let not_for_us = d.said.steam.is_none() && (to_steam || paused(n));
                stopped || not_for_us || Self::only_uploads(d.act) || (gone && matches!(d.act, Act::Exit | Act::Background))
            };
            if now != *at && all.iter().filter(|d| d.who == n && d.said.played.is_none() && d.said.by_hand.is_none()).all(|d| leaves(d)) {
                return wrong(Rule::Replaced, format!("{} had {at} and has {now}, and nothing was to change that", self.name(n)));
            }
            // Steam brings what it has.
            let quiet = steams && all.iter().any(|d| d.who == n && matches!(d.act, Act::Launch(_)));
            // From one to what was there when the game wrote the next. What
            // the user does with them is up to the user, and they leave the
            // folder they were in.
            let mut from = &had[0];
            for d in all.iter().filter(|d| d.who == n && (d.said.played.is_some() || d.said.by_hand.is_some())) {
                if let Some((_, at)) = d.said.played.as_ref().filter(|_| !d.picked()) {
                    self.moved(n, from, at, done, quiet)?;
                }
                from = had.last().unwrap();
            }
            self.moved(n, from, &now, done, quiet)?;
            let by_steam = all.iter().any(|d| d.who == n && d.said.steam.is_some());
            let node = match by_steam {
                true => self.on[n].last.clone(),
                false => self.node_on(n, &world.devices[n], &now),
            };
            if let Some(node) = node {
                if self.is_foreign(n, &node) {
                    return wrong(Rule::Foreign, format!("{} has {node}, which its game can't read", self.name(n)));
                }
                if world.devices[n].now().state.last_synced_id.as_ref().is_some_and(|id| self.is_apart(n, id)) {
                    return wrong(Rule::Choice, format!("{} has {node}, and the two devices keep their saves apart", self.name(n)));
                }
                self.on[n].last = Some(node);
            }
            self.on[n].here = now;
            self.on[n].at = world.devices[n].now().state.last_synced_id.clone();
            self.on[n].was_at = self.on[n].at.clone().or(self.on[n].was_at.take());
        }
        for (n, who) in self.devices.iter().enumerate().filter(|(n, _)| paused(*n)) {
            let mut sent = self.cloud.iter().filter(|(path, version)| !old.contains_key(*path) && version.entry.device_name == who.name);
            if let Some((_, version)) = sent.next() {
                return wrong(Rule::Choice, format!("{} paused auto-sync, and {} was uploaded", self.name(n), version.here));
            }
        }
        self.look_at_versions(world, &old, &was)?;
        if let Some(save) = self.kept.iter().find(|save| !self.is_there(save)) {
            return wrong(Rule::Lost, format!("{save} was kept by hand, and is nowhere"));
        }
        self.look_at_what_was_stopped(done, between, &was)?;
        self.look_at_settings(world, &all)?;
        all.iter().try_for_each(|d| self.look_at_what_waited(d, &was[d.who]))?;
        for d in &all {
            self.remembers(world, d, &was[d.who]);
        }
        for version in self.cloud.values().filter(|v| !v.entry.is_side()) {
            let by = self.devices.iter().position(|w| w.name == version.entry.device_name);
            if let Some(node) = self.versions.get(&version.entry.id) {
                self.history.entry(node.clone()).or_default().extend(by);
            }
        }
        if let Some((n, Stop::Syncing(_))) = Self::stopped(done, between) {
            self.on[n].left = None;
        }
        // The card went, and what was done for the saves on it is noted.
        self.on[done.who].forgot |= between.is_some_and(|d| d.who == done.who && *d.act == Act::CardOut);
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
        // Games with other ids are the same when their saves are in the same
        // place. Once a device has synced, it knows, until the game is added
        // again.
        let on = &mut self.on[done.who];
        on.elsewhere |= done.picked();
        let is_new = !on.synced || done.added();
        let elsewhere = on.elsewhere && is_new && self.devices.iter().any(|w| w.key != self.devices[done.who].key);
        self.keep_apart |= *done.act == Act::KeepApart(true) || elsewhere;
        // The console has a line of its own. A version that had its saves in
        // the cloud before the console did stays on its line until the user
        // connects the two.
        let with_console = self.devices.iter().any(|w| w.kind == Kind::Switch);
        let by_hand = matches!(done.act, Act::Play(_) | Act::Pick(_) | Act::Delete | Act::CardOut | Act::CardIn);
        let settles = !by_hand && !matches!(done.act, Act::Look | Act::Learn | Act::Offline | Act::Online | Act::Pause(_));
        let on = &self.on[done.who];
        let has_some = on.here != Here::Nothing || !on.waiting.is_empty();
        let first = with_console && settles && has_some && self.devices[done.who].kind != Kind::Switch && !self.cloud.values().any(|v| is_console(&v.line));
        self.versions_apart |= first || matches!(done.act, Act::Turn(_, false));
    }

    /// The game wrote its saves, the user took them away or brought them back,
    /// or Steam did something with them.
    fn made_a_save(&mut self, done: &Done, had: &mut Vec<(Here, Option<Node>)>) {
        let last = had.last().unwrap().1.clone();
        if let Some(here) = &done.said.by_hand {
            had.push((here.clone(), Self::node(here, last.iter()).or(last.clone())));
        }
        if let Some((save, at)) = &done.said.played {
            let was: Vec<Node> = match at {
                // What a sync brought is in the folder from before. This may
                // be a copy of something older, too.
                _ if done.picked() => self.on[done.who].played.iter().filter(|_| !self.from.contains_key(save)).cloned().collect(),
                // They were there as the game began, and what happens to them
                // while it is played is for who plays it.
                Here::Nothing if self.on[done.who].watched => last.iter().cloned().collect(),
                // Begun anew: it goes on from nothing, whatever was here
                // before that.
                Here::Nothing => vec![],
                Here::One(save) => vec![last.clone().filter(|n| save_of(n) == save).unwrap_or_else(|| self.newest_of(save))],
                // What was being put there may be one that was made again.
                Here::Mix(saves) => saves.iter().map(|save| self.newest_of(save)).collect(),
            };
            // Everybody can hear then which ones that were in the history, and
            // no more than that there were others.
            let there = |node: &Node| self.cloud.values().any(|v| !v.entry.is_side() && self.versions.get(&v.entry.id) == Some(node));
            let over: Vec<Node> = self.on[done.who].passed_over.iter().cloned().collect();
            let others: Vec<Node> = over.iter().filter(|node| !there(node)).cloned().collect();
            self.note(save, was.iter().cloned().chain(over));
            self.unseen.entry(save.clone()).or_default().extend(others);
            let anew = *at == Here::Nothing && was.is_empty() && last.is_some();
            let on = &self.on[done.who];
            // What waits comes after that, and it may have forgotten since.
            let at = on.at.as_ref().or(on.was_at.as_ref().filter(|_| anew));
            let waits = on.waiting.keys().next_back().filter(|_| anew);
            let made = Made { at: at.into_iter().chain(waits).cloned().collect(), on: was, watched: false, anew };
            // Of saves that are copied here it is known already.
            if !(done.picked() && self.made.contains_key(save)) {
                self.made.insert(save.clone(), made);
            }
            self.on[done.who].played = Some(save.clone());
            had.push((Here::One(save.clone()), Some(save.clone())));
        }
        match (&done.said.steam, &last) {
            (Some(Steam::Brought(save)), _) => {
                let theirs = self.newest_of(save);
                self.put_back.extend(last.filter(|mine| !self.goes_on(&theirs, mine)));
                self.on[done.who].last = Some(theirs);
            }
            // Ludonimbus doesn't know of that: only what it makes of these saves
            // from now on goes on from both.
            (Some(Steam::Asked(theirs)), Some(mine)) => {
                let theirs = self.newest_of(theirs);
                let node = self.again(save_of(mine), [mine.clone(), theirs.clone()]);
                self.unseen.entry(node.clone()).or_default().insert(theirs);
                self.on[done.who].last = Some(node);
            }
            _ => {}
        }
    }

    /// What a save goes on from is certain when the game was watched from its
    /// start to its end. A version that was made of it before that says it as
    /// well. Of a game Steam keeps nobody knows it otherwise. Of any other it is
    /// what the device remembers its saves to be, unless there was a reason to
    /// forget.
    fn what_was_seen(&mut self, world: &World, done: &Done, between: Option<&Done>, new: &[New]) {
        for d in between.into_iter().chain([done]) {
            let n = d.who;
            // What the game writes while its start or its end is noted can be
            // from before that or after.
            let at_the_edge = between.is_some_and(|b| b.who == done.who) && matches!(done.act, Act::Launch(_) | Act::Exit);
            if let Some((save, _)) = d.said.played.as_ref() {
                self.on[n].playing = Some(save.clone());
                let at = world.devices[n].now().state.last_synced_id.as_ref().and_then(|id| self.versions.get(id));
                let steams = self.on[n].mode == Some(StoreMode::Backup);
                let watched = self.on[n].watched && !at_the_edge;
                // What is being restored isn't noted yet.
                let restoring = between.is_some() && done.who == n && done.said.restored.is_some();
                let known = watched || (!steams && !restoring && (!(self.on[n].forgot || self.on[n].came) || at == self.on[n].last.as_ref()));
                if let Some(made) = self.made.get_mut(save) {
                    made.watched = watched;
                }
                if !known {
                    self.nobody_saw(save);
                }
            }
            // Something can have been in the way of the note.
            let undisturbed = d.said.error.is_none() && (d.said.came.is_none() || between.is_some_and(|b| b.who != n));
            // A game that is started again was left, and nobody saw that.
            let again = matches!(d.act, Act::Launch(_)) && self.on[n].watched;
            let anew = d.added();
            let leaves = *d.act == Act::Exit || again || anew || d.said.ended;
            if leaves {
                let playing = self.on[n].playing.take().filter(|_| *d.act != Act::Exit || !undisturbed);
                if let Some(made) = playing.as_ref().and_then(|node| self.made.get_mut(node)) {
                    made.watched = false;
                }
                let lost = match anew {
                    true => self.on[n].last.clone(),
                    false => playing.filter(|_| self.on[n].mode == Some(StoreMode::Backup)),
                };
                // One that is made after the note was missed doesn't say it.
                let missed = |id: &str| d.said.unnoted && !undisturbed && new.iter().any(|v| v.id == id);
                if let Some(node) = lost.filter(|node| !self.versions.iter().any(|(id, v)| v == node && !missed(id))) {
                    self.nobody_saw(&node);
                }
            }
            // Other saves were put here while it is played: what the game makes
            // of those it has loaded doesn't go on from them.
            let replaced = d.said.restored.is_some() || matches!(d.said.outcome, Some(Outcome::Pulled { .. }));
            match d.act {
                Act::Launch(_) => self.on[n].watched = d.said.starts && undisturbed && world.devices[n].now().saves != Here::Nothing,
                _ if leaves || replaced => self.on[n].watched = false,
                _ => {}
            }
        }
    }

    /// Notes when what was played on a device meets the saves it was played on
    /// in another version ([`Met`]).
    fn meets(&mut self, done: &Done, old: &BTreeMap<String, Version>) {
        if done.said.outcome.is_none() && done.said.asked.is_empty() {
            return;
        }
        let Some((mine, made)) = self.on[done.who].last.as_ref().and_then(|node| Some((node, self.made.get(node)?))) else { return };
        let Some((at, was)) = made.at.last().and_then(|at| Some((at, save_of(self.versions.get(at)?)))) else { return };
        let is_copy = |v: &&&Version| v.entry.id != *at && v.here == Here::One(was.to_string());
        let newest = lines_in(old).into_iter().flat_map(|(all, heads)| heads.into_iter().map(move |h| all[h]));
        let copies: Vec<&str> = newest.collect::<Vec<_>>().iter().filter(is_copy).map(|v| v.entry.id.as_str()).collect();
        if copies.is_empty() {
            return;
        }
        let gave_up = |id: &&str| {
            let over = self.versions.get(*id).map(|copy| self.all_before(copy)).unwrap_or_default();
            self.comes_to(mine, |node| save_of(node) != was && over.contains(node), |node, _| save_of(node) != was)
        };
        let mut met = vec![match made.watched {
            _ if made.anew => Met::Anew,
            true => Met::Watched,
            false => Met::Unwatched,
        }];
        met.extend((made.watched && copies.iter().any(|id| self.may_be_given_up(done.who, id))).then_some(Met::Unheard));
        met.extend(copies.iter().any(gave_up).then_some(Met::GivenUp));
        self.met.extend(met);
    }

    /// The user restored a save. It goes on from all they saw on the page: not
    /// from what is only kept beside, nobody chose over that.
    fn restored(&mut self, world: &World, done: &Done, had: &[(Here, Option<Node>)]) {
        let Some(save) = &done.said.restored else { return };
        // It wasn't to be: syncing is paused, or the cloud out of reach.
        if done.said.outcome.is_none() && !world.devices[done.who].now().saves.saves().contains(save) {
            return;
        }
        let last = had.last().and_then(|(_, node)| node.clone());
        // What waits here comes first, and what is restored over it.
        let on_it = |node: &Node| last.as_ref().is_some_and(|last| self.goes_on(last, node));
        let waits = self.on[done.who].waiting.keys().filter_map(|id| self.versions.get(id)).any(on_it);
        let line = self.lines_of(world).swap_remove(done.who);
        let newest = self.lines().into_iter().filter(|(all, _)| all[0].line == line).filter_map(|(all, heads)| match heads[..] {
            [head] if all[head].here == Here::One(save.clone()) => self.versions.get(&all[head].entry.id).cloned(),
            _ => None,
        });
        let node = match newest.collect::<Vec<_>>().pop().filter(|node| !waits || last.as_ref() == Some(node)) {
            // The newest is taken as it is, like when they are asked. When
            // they went back to it, what they had is an old version now.
            Some(node) => {
                let (newer, other): (Vec<Node>, Vec<Node>) = last.into_iter().filter(|last| *last != node).partition(|last| self.goes_on(last, &node));
                self.note(&node, other.iter().cloned());
                self.went_back.extend(newer);
                // Nobody else hears of that, unless a version is made of it.
                self.unseen.entry(node.clone()).or_default().extend(other.iter().cloned());
                self.on[done.who].passed_over.extend(other);
                node
            }
            None => {
                // It may not even have noted the line.
                let there = self.cloud.values().filter(|v| (v.line == line || line.is_empty()) && !v.entry.is_side());
                let all: Vec<Node> = there.filter_map(|v| self.versions.get(&v.entry.id).cloned()).chain(last.clone()).collect();
                let node = self.again(save, all.iter().cloned());
                // Of the versions there are it says that the user saw the
                // newest and the one they were at, and what those have in them.
                let newest: BTreeSet<Node> = self.lines().iter().flat_map(|(all, heads)| heads.iter().map(|&h| self.save_in(all[h]).to_string())).collect();
                let was_there = last.filter(|last| self.history.contains_key(last));
                let said = |one: &Node| newest.contains(one) || was_there.as_ref() == Some(one) || save_of(one) == save;
                self.unseen.entry(node.clone()).or_default().extend(all.into_iter().filter(|one| !said(one)));
                node
            }
        };
        self.on[done.who].last = Some(node);
    }

    /// What came of a restore. One that was cut short is done or it isn't, and
    /// the device can say which: it made a version of it, or else it is at the
    /// one it was to restore, as that was, or not. What came to the cloud
    /// meanwhile is gone over like all the rest: who restores a save wants it
    /// everywhere.
    fn came_to_be_restored(&mut self, world: &World, done: &Done, had: &[(Here, Option<Node>)], new: &[New]) {
        let last = self.on[done.who].last.clone();
        let Some((save, mut node)) = done.said.restored.as_ref().zip(last).filter(|(save, node)| save_of(node) == *save) else { return };
        let is_made = new.iter().any(|v| v.by == Some(done.who) && self.versions.get(&v.id) == Some(&node));
        if is_made {
            let over: Vec<Node> = self.on[done.who].passed_over.iter().filter(|over| self.history.contains_key(*over)).cloned().collect();
            self.note(&node, over);
            // The newest it was, and a version of it says now that they went
            // back to it.
            let was = had.last().and_then(|(_, was)| was.clone()).filter(|was| *was != node && !self.goes_on(&node, was));
            if let Some(was) = was {
                node = self.goes_with(done.who, &node, &was, !self.history.contains_key(&was), new);
                self.on[done.who].last = Some(node.clone());
            }
        }
        if done.said.outcome.is_none() && !is_made {
            let at = world.devices[done.who].now().state.last_synced_id.as_ref().and_then(|id| self.versions.get(id).cloned());
            if let Some(at) = at.filter(|at| save_of(at) == save) {
                self.on[done.who].last = Some(at);
                self.never_was(&node);
            } else {
                // It is here, and nothing says why.
                let over = self.from.get(&node).into_iter().flatten().filter(|from| save_of(from) != save).cloned().collect::<Vec<_>>();
                self.unsaid.entry(node).or_default().extend(over);
            }
            return;
        }
        let theirs = |id: &str| new.iter().any(|v| v.id == id && v.by != Some(done.who));
        let over = self.lines().into_iter().flat_map(|(all, heads)| {
            let gone = all.iter().enumerate().filter(|(n, v)| !heads.contains(n) && theirs(&v.entry.id));
            gone.filter_map(|(_, v)| self.versions.get(&v.entry.id).cloned()).collect::<Vec<_>>()
        });
        let over: Vec<Node> = over.collect();
        let node = over.iter().fold(node, |node, theirs| self.goes_with(done.who, &node, theirs, false, new));
        self.on[done.who].last = Some(node);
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
            if let (Here::One(save), false) = (&version.here, version.broken) {
                self.been_there.insert(save.clone());
            }
            cloud.insert(path.clone(), version);
        }
        let came: Vec<(String, usize)> = new.iter().filter_map(|v| Some((v.id.clone(), v.by?))).collect();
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
            if by.is_some_and(|n| self.on[n].own) {
                self.own.insert(id.clone());
            }
        }
        let old = std::mem::replace(&mut self.cloud, cloud);
        for (id, n) in came {
            self.came_to_the_cloud(&old, &id, n);
        }
        (old, new)
    }

    /// To Ludonimbus a save that is made again is the same save: what was
    /// played on from the one goes over the other when that is the newest
    /// now, and so goes on from all that the user had it go over.
    fn went_over(&mut self, old: &BTreeMap<String, Version>) {
        // Another making of the same version isn't gone over.
        let lines = self.lines();
        let newest: BTreeSet<&Node> = lines.iter().flat_map(|(all, heads)| heads.iter().filter_map(|&h| self.versions.get(&all[h].entry.id))).collect();
        let is_newest = |id: &String| self.versions.get(id).is_some_and(|node| newest.contains(node));
        let came = || self.cloud.iter().filter(|(path, v)| !old.contains_key(*path) && !v.entry.is_side()).map(|(_, v)| v);
        let were = lines_in(old).into_iter().flat_map(|(all, heads)| heads.into_iter().map(move |h| all[h]));
        let gone: Vec<&Version> = were.chain(came()).filter(|v| !is_newest(&v.entry.id)).collect();
        let mut over: Vec<(Node, Node)> = Vec::new();
        for (new, node) in came().filter_map(|v| Some((v, self.versions.get(&v.entry.id)?))) {
            let gone = gone.iter().filter(|v| v.line == new.line).filter_map(|v| self.versions.get(&v.entry.id));
            let gone = gone.filter(|other| !self.goes_on(node, other) && self.goes_on_from_the_same(node, other));
            over.extend(gone.map(|other| (node.clone(), other.clone())));
        }
        over.into_iter().for_each(|(node, other)| self.note(&node, [other]));
    }

    /// Device `n` uploaded this version. Of a game Steam keeps, what the save
    /// goes on from is known by what is in it: when a version with that is in
    /// the cloud, or this device has made one. Of a save that Steam brought
    /// from another device it isn't known at all, as long as that one hasn't
    /// uploaded it. Of any other game a device can't know that what it played
    /// on goes on from a version somebody else made of its files.
    fn came_to_the_cloud(&mut self, old: &BTreeMap<String, Version>, id: &str, n: usize) {
        let Some(node) = self.versions.get(id).filter(|node| save_of(node) == *node).cloned() else { return };
        let Some(line) = self.cloud.values().find(|v| v.entry.id == id).map(|v| v.line.clone()) else { return };
        let was_there = |save: &str| old.values().any(|v| v.line == line && !v.entry.is_side() && v.here == Here::One(save.to_string()));
        let brought = !self.devices[n].name.to_lowercase().starts_with(&node[..1]);
        let is_first = !self.versions.iter().any(|(other, what)| other != id && *what == node);
        let maker = self.maker(&node);
        if let Some(m) = maker.filter(|&m| brought && is_first && self.on[m].mode != Some(StoreMode::Backup)) {
            let on_it = self.from.iter().filter(|(newer, from)| newer[..1] == node[..1] && from.contains(&node));
            for newer in on_it.map(|(newer, _)| newer.clone()).collect::<Vec<_>>() {
                self.unseen.entry(newer).or_default().insert(node.clone());
            }
            self.on[m].forgot |= self.on[m].last.as_ref() == Some(&node);
        }
        if self.on[n].mode != Some(StoreMode::Backup) || was_there(&node) {
            return;
        }
        let name = &self.devices[n].name;
        let mine = |save: &str| {
            let there = self.cloud.values().filter(|v| v.entry.device_name == *name).map(|v| &v.here);
            there.chain(self.on[n].waiting.values()).any(|here| *here == Here::One(save.to_string()))
        };
        let from = self.from.get(&node).into_iter().flatten();
        let unseen: Vec<Node> = from.filter(|from| brought || !(was_there(save_of(from)) || mine(save_of(from)))).cloned().collect();
        self.unseen.entry(node).or_default().extend(unseen);
    }

    /// The user of device `n` saw both and went on with `one`: it goes on from
    /// the `other` now. An older one that they had is made again. What the
    /// device made of it in this step is that. `cut_short`: before that was
    /// done, or right after.
    fn goes_with(&mut self, n: usize, one: &Node, other: &Node, cut_short: bool, new: &[New]) -> Node {
        let is_it = |v: &&New| v.by == Some(n) && v.here == Here::One(save_of(one).to_string());
        // Nor does what was played on a version that has been there go on from
        // the one that is made of it now.
        let been = |v: (&String, &Node)| v.1 == one && !new.iter().any(|new| new.id == *v.0);
        let is_another = new.iter().any(|v| is_it(&v)) && self.versions.iter().any(been);
        let node = match self.goes_on(other, one) || is_another {
            true => self.again(save_of(one), [one.clone(), other.clone()]),
            false => {
                self.note(one, [other.clone()]);
                one.clone()
            }
        };
        for version in new.iter().filter(is_it) {
            self.versions.insert(version.id.clone(), node.clone());
        }
        if cut_short {
            self.unseen.entry(node.clone()).or_default().insert(other.clone());
        }
        node
    }

    /// What the user was asked and chose makes one save go on from another. In
    /// the cloud there was `old`, and `new` came since.
    fn chose(&mut self, world: &World, done: &Done, had: &[(Here, Option<Node>)], (old, new): (&BTreeMap<String, Version>, &[New])) -> Result<(), Wrong> {
        let (n, name) = (done.who, self.name(done.who).to_string());
        let asks = done.said.asked.iter().any(|asked| !asked.before);
        if self.on[n].mode == Some(StoreMode::Backup) && !matches!(done.act, Act::ToSync) && asks {
            return wrong(Rule::Choice, format!("{name} left the saves to Steam, and is asked about them"));
        }
        // What couldn't be read for once looks like a change.
        if done.said.for_nothing && done.said.came.is_none() {
            return wrong(Rule::Choice, format!("{name} takes what the page shows, is told that it changed, and the page shows the same"));
        }
        // They were at that before; a choice moves them on.
        let mut at = self.on[n].at.clone();
        for (nth, Asked { mine: here, shown, took, says, done: came, before }) in done.said.asked.iter().enumerate() {
            // What they chose before that in the same step is here now.
            let chosen = self.on[n].last.iter().filter(|_| nth > 0);
            let mine = match before {
                true => Self::node(here, &self.on[n].page),
                false => Self::node(here, chosen.chain(had.iter().rev().filter_map(|(_, node)| node.as_ref()))),
            };
            // It says what was so when it looked: the game can have written
            // since.
            if had.len() == 1 {
                self.look_at_what_it_says(n, here, mine.as_ref(), shown, *says)?;
            }
            let pulled = matches!(came, Some(Outcome::Pulled { .. }));
            if let Some(theirs) = self.versions.get(shown).filter(|theirs| pulled && self.is_foreign(n, theirs)) {
                return wrong(Rule::Foreign, format!("{name} took {theirs}, which its game can't read"));
            }
            let theirs = self.versions.get(shown).cloned();
            let (Some(mine), Some(theirs)) = (mine, theirs.clone()) else {
                // Without any here, what they took is what they are asked about
                // next.
                self.on[n].last = theirs.filter(|_| pulled).or(self.on[n].last.take());
                continue;
            };
            if self.is_apart(n, shown) {
                return wrong(Rule::Choice, format!("{name} is asked about {theirs}, and the two devices keep their saves apart"));
            }
            if self.on[n].answered.contains(&(save_of(&mine).to_string(), shown.clone())) && !before {
                return wrong(Rule::Choice, format!("{name} chose {mine} over {theirs}, and is asked about them again"));
            }
            // Cut short, it may have come to nothing. Then they are asked again.
            if came.is_none() && took.is_some_and(|side| !self.is_done(world, n, side, (&mine, &theirs), new)) {
                continue;
            }
            // What the game wrote in between may be newer than the question,
            // and what couldn't be read for once looks like a change.
            let same = |cloud: &Option<SnapshotSummary>, local: bool| match local {
                true => done.said.came.is_none() && had.last().is_some_and(|(now, _)| now == here),
                false => cloud.as_ref().is_some_and(|c| c.id == *shown),
            };
            if matches!(came, Some(Outcome::Changed { cloud, local }) if same(cloud, *local)) {
                return wrong(Rule::Choice, format!("{name} chose between {mine} and {theirs}, and is told that they changed, which they didn't"));
            }
            // A page was looked at when it was made.
            if save_of(&mine) == save_of(&theirs) && !before {
                return wrong(Rule::Question, format!("{name} is asked to choose between {mine} and {theirs}, which are the same"));
            }
            if let Some((newer, older)) = self.one_way(n, &mine, at.as_ref(), shown).filter(|_| !self.may_ask(n, shown) && !before) {
                return wrong(Rule::Question, format!("{name} is asked to choose between {mine} and {theirs}, and {newer} goes on from {older}"));
            }
            // They are told when nothing came of it: the cloud's can't come
            // while what is here waits for the cloud. When the program ended or
            // theirs waits, it may be done or not, and they can be asked again.
            let waits = matches!(came, Some(Outcome::Queued { .. }));
            let cut_short = came.is_none() || waits;
            let nothing = matches!(came, Some(Outcome::Changed { .. } | Outcome::Offline { .. })) || (waits && *took == Some(Side::Cloud));
            let gave_up: Vec<(String, String)> = match took.filter(|_| came.is_some() && !nothing) {
                Some(Side::Cloud) => {
                    self.versions.iter().filter(|(_, node)| **node == mine).map(|(id, _)| (save_of(&theirs).to_string(), id.clone())).collect()
                }
                Some(Side::Own) => vec![(save_of(&mine).to_string(), shown.clone())],
                None => Vec::new(),
            };
            self.on[n].answered.extend(gave_up);
            match took.filter(|_| !nothing) {
                Some(Side::Cloud) => {
                    // What the game wrote over it since goes on from it. In
                    // between there was what they were asked about next.
                    let now = match done.said.asked.get(nth + 1) {
                        Some(next) if !next.before => next.mine.clone(),
                        _ => world.devices[n].now().saves.clone(),
                    };
                    let went_on = now.saves().iter().any(|save| self.goes_on(&self.newest_of(save), &mine));
                    if !went_on && !self.is_kept(&mine) {
                        return wrong(Rule::Lost, format!("{name} took {theirs}, and {mine} wasn't kept"));
                    }
                    // The newest is taken as it is: what they had is only
                    // kept beside when they went back to it. Nobody else hears
                    // of the choice, unless another version was made of it.
                    let made = new.iter().any(|v| v.by == Some(n) && v.here == Here::One(save_of(&theirs).to_string()));
                    let theirs = match self.can_know(&mine, &theirs) && !made {
                        true => {
                            self.on[n].gave_up.insert(mine.clone());
                            theirs
                        }
                        false => {
                            self.on[n].passed_over.extend((!made).then(|| mine.clone()));
                            // Somebody went back to what they had, and that is
                            // newest: it is the same to them.
                            let heads = lines_in(old).into_iter().flat_map(|(all, heads)| heads.into_iter().map(move |h| all[h]));
                            let copies: BTreeSet<Node> =
                                heads.filter_map(|v| self.versions.get(&v.entry.id)).filter(|node| save_of(node) == save_of(&mine)).cloned().collect();
                            let over = copies.iter().filter(|copy| **copy != mine).chain([&mine]);
                            // Nobody else hears of what never was in the history.
                            let unheard = cut_short || !made || !self.history.keys().any(|node| save_of(node) == save_of(&mine));
                            over.fold(theirs.clone(), |theirs, other| self.goes_with(n, &theirs, other, unheard, new))
                        }
                    };
                    // The game may have written again since.
                    let written = had.len() > 1 && had.last().is_some_and(|(here, _)| *here == now);
                    // A start of the game brings what goes on from it, too.
                    let further = now.saves().iter().any(|save| self.goes_on(&self.newest_of(save), &theirs));
                    if now.saves() == [save_of(&theirs)] {
                        self.on[n].last = Some(theirs);
                    } else if pulled && !matches!(now, Here::Mix(_)) && !written && !further {
                        return wrong(Rule::Choice, format!("{name} took {theirs} and has {now}"));
                    }
                }
                Some(Side::Own) => self.on[n].last = Some(self.goes_with(n, &mine, &theirs, cut_short, new)),
                None => {}
            }
            self.on[n].open = (took.is_none() || nothing).then_some(mine);
            at = came.as_ref().and_then(at_now).cloned().or(at);
        }
        // Once for each of the others, and when something changed meanwhile.
        if done.said.asked.len() > self.devices.len() + 1 {
            return wrong(Rule::Choice, format!("{name} was asked {} times and got nowhere", done.said.asked.len()));
        }
        Ok(())
    }

    /// What a question of device `n` says of the two is so: that both sides
    /// changed since they were the same, or only the cloud's. That nobody can
    /// tell is always so. A device that forgot what its saves go on from says
    /// what it remembers, and none can know what it never saw
    /// ([`Self::can_know`]).
    fn look_at_what_it_says(&self, n: usize, here: &Here, mine: Option<&Node>, shown: &str, says: Option<WhoChanged>) -> Result<(), Wrong> {
        let (name, Some(theirs)) = (self.name(n), self.versions.get(shown)) else { return Ok(()) };
        let ways = |mine: &Node| [(mine.clone(), theirs.clone()), (theirs.clone(), mine.clone())];
        let one_way = mine.and_then(|mine| ways(mine).into_iter().find(|(newer, older)| self.can_know(newer, older) && self.played_on(newer, older)));
        let elsewhere = |mine: &Node| {
            let others = self.cloud.values().filter(|v| v.entry.device_name != name);
            others.filter_map(|v| self.versions.get(&v.entry.id)).any(|node| save_of(node) == save_of(mine) || self.goes_on(node, mine))
        };
        let made_here = |mine: &&Node| name.to_lowercase().starts_with(&mine[..1]) && save_of(mine) == *mine;
        match says {
            Some(WhoChanged::Both) if *here == Here::Nothing => {
                wrong(Rule::Question, format!("{name} has no saves, and is told that both sides changed: there and in the cloud's {theirs}"))
            }
            Some(WhoChanged::Both) => match one_way.filter(|_| !(self.on[n].forgot || self.on[n].came)) {
                Some((newer, older)) => wrong(Rule::Question, format!("{name} is told that both sides changed, and {newer} goes on from {older}")),
                None => Ok(()),
            },
            Some(WhoChanged::Cloud) => match mine.filter(made_here).filter(|mine| !elsewhere(mine)) {
                Some(mine) => wrong(Rule::Question, format!("{name} is told that nothing is new there, and {mine} is, which nobody else has")),
                None => Ok(()),
            },
            Some(WhoChanged::Unknown) | None => Ok(()),
        }
    }

    /// A device is back on a line it left, and puts what it has over what its
    /// user gave up for that on another one.
    fn came_back(&mut self, new: &[New]) {
        for (id, n) in new.iter().filter_map(|v| Some((&v.id, v.by?))) {
            let Some(node) = self.versions.get(id).cloned() else { continue };
            let Some(line) = self.cloud.values().find(|v| v.entry.id == *id && !v.entry.is_side()).map(|v| &v.line) else { continue };
            let there = self.cloud.values().filter(|v| v.line == *line && !v.entry.is_side()).filter_map(|v| self.versions.get(&v.entry.id));
            let over: Vec<Node> = there.filter(|other| self.on[n].gave_up.contains(*other) && !self.goes_on(&node, other)).cloned().collect();
            let now = over.iter().fold(node.clone(), |node, other| self.goes_with(n, &node, other, false, new));
            if self.on[n].last.as_ref() == Some(&node) {
                self.on[n].last = Some(now);
            }
        }
    }

    /// Whether anything was done about the user's choice on device `n`: what
    /// they had was sent, and isn't the newest any more nor waits to be, or
    /// was made that; or the cloud's is here.
    fn is_done(&self, world: &World, n: usize, took: Side, (mine, theirs): (&Node, &Node), new: &[New]) -> bool {
        let is_mine = |id: &String| self.versions.get(id) == Some(mine);
        match took {
            Side::Cloud => {
                let newest = self.lines().iter().any(|(all, heads)| heads.iter().any(|&h| is_mine(&all[h].entry.id)));
                let is_here = world.devices[n].now().saves == Here::One(save_of(theirs).to_string());
                is_here || (self.versions.keys().any(is_mine) && !newest && !self.on[n].waiting.keys().any(is_mine))
            }
            Side::Own => new.iter().any(|v| v.by == Some(n) && v.here == Here::One(save_of(mine).to_string())),
        }
    }

    /// Whether an act leaves the saves on the device as they are: it looks, or
    /// uploads them.
    fn only_uploads(act: &Act) -> bool {
        matches!(act, Act::Look | Act::Learn | Act::SyncAll | Act::Keep | Act::Checkpoint)
    }

    /// Whether an act only looks at the saves on the device and syncs them:
    /// nobody does anything else with them, or with the game.
    fn only_syncs(act: &Act) -> bool {
        let syncs = matches!(act, Act::Launch(_) | Act::Exit | Act::Sync(_) | Act::Background | Act::Answer(_) | Act::StopWaiting);
        syncs || Self::only_uploads(act) || matches!(act, Act::Offline | Act::Online | Act::Pause(_))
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
                // The user went back to it: restored it, or chose it over this,
                // or over what they had chosen over this right before.
                let mut chosen = vec![was.clone()];
                for a in done.said.asked.iter().filter(|a| a.took == Some(Side::Cloud)) {
                    let theirs = self.versions.get(&a.shown).map(|s| Here::One(save_of(s).to_string()));
                    chosen.extend(theirs.filter(|_| chosen.contains(&a.mine)));
                }
                let back = done.who == n && (done.said.restored.as_deref() == Some(save) || chosen[1..].contains(now));
                let newer = |of: &str| {
                    let all = self.from.keys().chain([save]).filter(|k| save_of(k) == save);
                    all.into_iter().any(|s| self.goes_on(s, of) || self.goes_on_from_the_same(s, of))
                };
                if let Some(mine) = mine.iter().find(|m| !back && !newer(m)) {
                    let rule = self.broken(&self.on[n].at, &[save], Rule::Replaced);
                    return wrong(rule, format!("{name} had {mine} and has {now}, which doesn't go on from it"));
                }
            }
            _ => {}
        }
        // Who restores a save is told that the one they have is kept. That one,
        // not something they made of it: they may want it back.
        let restored = done.who == n && done.said.restored.is_some() && matches!(was, Here::One(_));
        let kept = |node: &Node| if restored { self.is_there(save_of(node)) } else { self.is_kept(node) };
        match mine.iter().find(|m| !now.saves().contains(&save_of(m).to_string()) && !kept(m)) {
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

    /// The save that this version is.
    fn save_in(&self, version: &Version) -> &str {
        self.versions.get(&version.entry.id).map(String::as_str).unwrap_or_default()
    }

    fn lines(&self) -> Vec<(Vec<&Version>, Vec<usize>)> {
        lines_in(&self.cloud)
    }

    /// The versions in the cloud, and the ones that wait.
    fn look_at_versions(&self, world: &World, old: &BTreeMap<String, Version>, was: &[On]) -> Result<(), Wrong> {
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
        // With room for them none is let go, but for those made while playing.
        let there: BTreeSet<&String> = self.cloud.values().map(|v| &v.entry.id).collect();
        let mut gone = old.values().filter(|v| !there.contains(&v.entry.id) && v.entry.trigger != "playing" && !v.entry.is_incomplete());
        if let Some(version) = gone.next().filter(|_| !world.tidy) {
            return wrong(Rule::Lost, format!("{} was let go, and there is room for it", version.here));
        }
        // What was kept still is, or a device has it: old versions are let go.
        let ids = old.values().map(|v| &v.entry.id).chain(was.iter().flat_map(|on| on.waiting.keys()));
        let has = |node: &str| self.on.iter().filter(|on| on.here != Here::Nothing).filter_map(|on| on.last.as_ref()).any(|n| self.goes_on(n, node));
        // The versions that were the newest until now.
        let were: Vec<&String> = lines_in(old).into_iter().flat_map(|(all, heads)| heads.into_iter().map(move |h| &all[h].entry.id)).collect();
        let is = |node: &str, id: &str| self.versions.get(id).is_some_and(|n| save_of(n) == save_of(node));
        for node in ids.filter_map(|id| self.versions.get(id)).collect::<BTreeSet<_>>() {
            if !self.is_kept(node) && !has(node) && !self.went_back.contains(node) && !self.put_back.contains(node) {
                let lines = self.lines();
                let newest: Vec<&str> = lines.iter().flat_map(|(all, heads)| heads.iter().map(|&h| self.save_in(all[h]))).collect();
                let gone = were.iter().copied().filter(|id| is(node, id));
                return wrong(self.broken(gone, &newest, Rule::Lost), format!("{node} was in the cloud or waited for it, and is nowhere"));
            }
        }
        let waits = |node: &str| self.on.iter().flat_map(|on| on.waiting.keys()).filter_map(|id| self.versions.get(id)).any(|n| n == node);
        for (all, heads) in self.lines() {
            let node = |n: usize| self.save_in(all[n]);
            let again = |n: usize, m: usize| (0..all.len()).any(|k| save_of(node(k)) == save_of(node(n)) && self.goes_on(node(k), node(m)));
            let by = |n: usize| &all[n].entry.device_name;
            for n in 0..all.len() {
                let newer = (0..all.len()).find(|&m| node(m) != node(n) && self.goes_on(node(m), node(n)));
                let counts = heads.iter().any(|&h| save_of(node(h)) == save_of(node(n)));
                let put_back = self.put_back.contains(node(n)) && (n + 1..all.len()).any(|m| by(m) == by(n));
                match newer {
                    None if !counts && !put_back && !(0..all.len()).any(|m| self.goes_on_from_the_same(node(m), node(n))) => {
                        let over: Vec<&str> = heads.iter().map(|&h| node(h)).collect();
                        let gone =
                            all.iter().map(|v| &v.entry.id).filter(|id| is(node(n), id) && (were.contains(id) || !old.values().any(|v| v.entry.id == **id)));
                        let rule = self.broken(gone, &over, Rule::GoneOver);
                        return wrong(rule, format!("{} was gone over by {}, which doesn't go on from it", node(n), over.join(" and ")));
                    }
                    // What the user chose can be on its way. The same save
                    // can have been made again since.
                    Some(m) if heads.last() == Some(&n) && !waits(node(m)) && self.can_know(node(m), node(n)) && !again(n, m) => {
                        return wrong(Rule::Older, format!("{} is taken for the newest, and {} goes on from it", node(n), node(m)));
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }

    /// The sync of `done` that the user stopped in the middle, if they did
    /// (`between`), and by whom it was. With auto-sync off, only one that nobody
    /// asked for: 「立即同步」 still does it. Not when they came too late: the
    /// version was being sent, or the saves were being put in place. One that
    /// has begun when syncing is paused may end: nothing new begins then.
    fn stopped<'a>(done: &Done, between: Option<&'a Done>) -> Option<(usize, &'a Stop)> {
        let stop = between.filter(|d| d.who == done.who)?.said.stopped.as_ref()?;
        let replaces =
            |when: &When, name: &str| ["swap ", "remove "].iter().any(|verb| name.starts_with(verb)) && done.said.seen.contains(&(Group::Saves, when.clone()));
        if matches!(&done.said.came, Some(when @ When::Named(name, _)) if name == "put version" || replaces(when, name)) {
            return None;
        }
        let by_itself = matches!(done.act, Act::Launch(_) | Act::Exit | Act::SyncAll | Act::Background | Act::Checkpoint);
        (by_itself || matches!(stop, Stop::There(_))).then_some((done.who, stop))
    }

    /// Once syncing is off, nothing goes up any more, and once the saves are
    /// in another folder, nothing of the one before. (An upload may end when
    /// the user only doesn't wait for it.)
    fn look_at_what_was_stopped(&self, done: &Done, between: Option<&Done>, was: &[On]) -> Result<(), Wrong> {
        let Some((who, stop)) = Self::stopped(done, between) else { return Ok(()) };
        let name = self.name(who);
        let went_up = |there: &BTreeSet<String>, counts: &dyn Fn(&Version) -> bool| {
            let mut new = self.cloud.iter().filter(|(path, version)| !there.contains(*path) && version.entry.device_name == name);
            new.find(|(_, version)| counts(version)).map(|(_, version)| version.here.to_string())
        };
        match stop {
            Stop::Waiting => Ok(()),
            Stop::Syncing(there) => match went_up(there, &|_| true) {
                Some(save) => wrong(Rule::Choice, format!("{name} turned auto-sync off, and {save} was uploaded after that")),
                None => Ok(()),
            },
            // Of what waited by then the folder doesn't matter any more.
            Stop::There(there) => match went_up(there, &|v| v.here != self.on[who].here && !was[who].waiting.contains_key(&v.entry.id)) {
                Some(save) => wrong(Rule::Choice, format!("{name} has the saves in another folder, and {save} was uploaded from the one before after that")),
                None => Ok(()),
            },
        }
    }

    /// Before a version of the game goes to another line, what waits goes to
    /// the one it was made for: those who are on it want it, and only then can
    /// it come back there without a question.
    fn look_at_what_waited(&self, done: &Done, was: &On) -> Result<(), Wrong> {
        let Some(line) = was.line.as_ref().filter(|_| matches!(done.act, Act::Turn(..)) && done.said.outcome.is_some()) else { return Ok(()) };
        let went = |id: &String| self.cloud.values().any(|v| v.entry.id == *id && v.line == *line);
        match was.waiting.iter().find(|(id, _)| !went(id)) {
            Some((_, save)) => {
                wrong(Rule::Waits, format!("{} went to another line, and {save}, which waited, never got to the one before", self.name(done.who)))
            }
            None => Ok(()),
        }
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
        if done.said.page.is_some() {
            on.page = mine.clone();
        }
        match done.act {
            Act::Exit => on.left = mine.clone().filter(|mine| !done.said.idle && done.said.error.is_none() && was.last.as_ref() == Some(mine)),
            _ if done.added() => (on.left, on.synced, on.begun) = (None, false, false),
            Act::Keep => {
                let made = done.said.outcome.as_ref().and_then(|outcome| match outcome {
                    Outcome::Uploaded { id } | Outcome::Queued { id, .. } => self.versions.get(id),
                    _ => None,
                });
                self.kept.extend(made.map(|node| save_of(node).to_string()));
            }
            // Its saves are for the user to say something about again.
            // Or for the next sync, once there is one again.
            Act::Turn(..) | Act::KeepApart(_) | Act::ByItself(_) => on.left = None,
            Act::Pause(paused) => on.paused = *paused,
            _ => {}
        }
        if !Self::only_syncs(done.act) {
            on.answered.clear();
        }
        on.synced |= mine.is_some() && matches!(done.said.outcome, Some(Outcome::UpToDate | Outcome::Uploaded { .. } | Outcome::Pulled { .. }));
        let now = world.devices[n].now();
        // The saves go to the cloud before they are taken over from Steam.
        let taken_over = *done.act == Act::ToSync && now.state.last_synced_id.is_some();
        on.begun |= on.synced || taken_over || !on.waiting.is_empty() || now.entry.as_ref().is_some_and(|game| !game.bind.is_empty());
        // In the middle of its first sync, a change of this can come too late.
        if !was.begun {
            on.own = now.config.independent_saves && (was.own || !on.begun);
        }
        let at = now.state.last_synced_id.as_ref().and_then(|id| self.versions.get(id).cloned());
        let steams = self.on[n].mode == Some(StoreMode::Backup);
        // One that made a version is at that, whether it got to note it or not.
        let replaced = self.on[n].here != was.here || !now.beside.is_empty();
        let left = matches!(done.act, Act::Turn(..));
        let cut_short = (done.said.ended || done.said.error.is_some()) && (replaced || left || !was.synced);
        if steams || cut_short || done.added() || matches!(done.act, Act::CardIn | Act::Pick(_)) {
            self.on[n].forgot = true;
        } else if at.is_some()
            && at == self.on[n].last
            && matches!(done.said.outcome, Some(Outcome::UpToDate | Outcome::Pulled { .. } | Outcome::Uploaded { .. }))
        {
            (self.on[n].forgot, self.on[n].came) = (false, false);
            // What came to the cloud in the middle of it isn't heard of yet.
            let mine = at.iter().flat_map(|at| self.all_of(at, |node, from| self.is_seen(node, from)).into_iter().chain([at.as_str()])).map(str::to_string);
            self.on[n].heard = self.history.keys().cloned().chain(mine).collect();
        }
    }

    /// What a sync says it did is so: the saves are in the cloud, or wait for
    /// it, or were replaced, or there was nothing to do. What was restored is
    /// here and the newest.
    fn look_at_outcome(&self, world: &World, done: &Done) -> Result<(), Wrong> {
        let (name, on) = (self.name(done.who), &self.on[done.who]);
        let in_cloud = |id: &String| self.cloud.values().any(|v| v.entry.id == *id);
        let beside = world.devices[done.who].now().beside.clone();
        let line = self.lines_of(world).swap_remove(done.who);
        let lines = self.lines().into_iter().filter(|(all, _)| all[0].line == line);
        let newest: Vec<&Version> = lines.flat_map(|(all, heads)| heads.into_iter().map(move |h| all[h])).collect();
        if let (Some(save), Some(_)) = (&done.said.restored, &done.said.outcome) {
            let save = Here::One(save.clone());
            if on.here != save || !newest.iter().map(|v| &v.here).chain(on.waiting.values()).any(|here| *here == save) {
                let newest: Vec<String> = newest.iter().map(|v| v.here.to_string()).collect();
                return wrong(Rule::Choice, format!("{name} restored {save} and has {}, and the newest is {}", on.here, newest.join(" and ")));
            }
        }
        // Who leaves the saves to Steam gets nobody else's.
        let gets = on.last.as_ref().filter(|_| on.mode != Some(StoreMode::Backup));
        let newer = gets.and_then(|mine| {
            let mut newest = newest.iter().filter_map(|v| self.versions.get(&v.entry.id));
            newest.find(|node| save_of(node) != save_of(mine) && self.goes_on(node, mine))
        });
        match (&done.said.outcome, &on.here, &on.last, newer) {
            (Some(Outcome::UpToDate), Here::One(_), Some(mine), _) if !self.is_kept(mine) => {
                wrong(Rule::Page, format!("{name} is told that there is nothing to do, and {mine} is nowhere else"))
            }
            (Some(Outcome::UpToDate), Here::One(save), _, Some(newer)) => {
                wrong(Rule::Page, format!("{name} is told that there is nothing to do, and has {save}, while the newest is {newer}"))
            }
            (Some(Outcome::Uploaded { id }), ..) if !in_cloud(id) => wrong(Rule::Page, format!("{name} is told that something was uploaded, and it wasn't")),
            (Some(Outcome::Queued { id, .. }), ..) if !in_cloud(id) && !on.waiting.contains_key(id) => {
                wrong(Rule::Page, format!("{name} is told that something waits, and nothing does"))
            }
            (Some(Outcome::Conflict { older_app: Some(who), .. }), ..) => {
                wrong(Rule::Page, format!("{name} is told that {who} has an older Ludonimbus, and they all have the same"))
            }
            // The user is to choose after playing: what was played is safe by then.
            (Some(Outcome::Conflict { .. }), Here::One(_), Some(mine), _) if matches!(done.act, Act::Exit | Act::Background) && !self.is_kept(mine) => {
                wrong(Rule::Waits, format!("{name} has to choose, and {mine} isn't in the cloud and doesn't wait for it either"))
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
        let page_says = |what: String| format!("{name}'s page says {:?} and shows {}: {what}", page.status, shown.map_or("nothing", |s| s));
        let says = |what: String| wrong(Rule::Page, page_says(what));
        let in_cloud = |id: &String| self.cloud.values().any(|v| v.entry.id == *id);
        let may_ask = page.head.as_ref().is_some_and(|h| self.may_ask(n, &h.id));
        if let Some(who) = &page.older_app {
            return says(format!("{who} has an older Ludonimbus, and they all have the same"));
        }
        match (page.status, mine, shown) {
            (Status::Conflict, ..) if on.mode == Some(StoreMode::Backup) => {
                wrong(Rule::Choice, format!("{name} left the saves to Steam, and the page has a question about them"))
            }
            (Status::Synced, Some(mine), Some(shown)) if save_of(mine) != save_of(shown) => says(format!("it has {mine}")),
            (Status::Synced, None, _) => says(format!("it has {}", on.here)),
            (Status::Synced, ..) if page.pending == 0 && !on.waiting.keys().all(in_cloud) => {
                says("something waits that isn't in the cloud, and it doesn't say so".into())
            }
            (Status::CloudNewer | Status::LocalChanged, Some(mine), Some(shown)) if save_of(mine) == save_of(shown) => says("it has the same".into()),
            (Status::CloudNewer, Some(mine), Some(shown)) if !self.goes_on(shown, mine) => says(format!("it has {mine}, which that doesn't go on from")),
            // Of a game Steam keeps it only says what isn't in the cloud yet:
            // there is no question here, whoever else has played. What is only
            // kept beside the history still has to come there.
            (Status::LocalChanged, Some(mine), Some(_)) if on.mode == Some(StoreMode::Backup) => {
                let has = |node: &Node| save_of(node) == save_of(mine) || self.can_know(node, mine);
                let there = self.cloud.values().filter(|v| !v.broken && !v.entry.is_side());
                match there.filter_map(|v| self.versions.get(&v.entry.id)).any(has) {
                    true => says(format!("it has {mine}, which is in the cloud")),
                    false => Ok(()),
                }
            }
            (Status::LocalChanged, Some(mine), Some(shown)) if !self.goes_on(mine, shown) && !self.goes_on_from_the_same(mine, shown) => {
                let rule = self.broken(page.head.as_ref().map(|h| &h.id), &[mine], Rule::Page);
                wrong(rule, page_says(format!("it has {mine}, which doesn't go on from that")))
            }
            (Status::Conflict, Some(mine), Some(shown)) if save_of(mine) == save_of(shown) => {
                wrong(Rule::Question, format!("{name}'s page sets {mine} against {shown}, which are the same"))
            }
            (Status::Conflict, ..) => {
                let id = page.head.as_ref().map(|h| h.id.as_str()).unwrap_or_default();
                match mine.and_then(|mine| self.one_way(n, mine, on.at.as_ref(), id)).filter(|_| !may_ask) {
                    Some((newer, older)) => wrong(Rule::Question, format!("{name}'s page sets {newer} against {older}, which it goes on from")),
                    None => self.look_at_what_it_says(n, &on.here, mine, id, page.who_changed),
                }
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
            // What Steam brings back is nothing new.
            let old = |left: &Node| on.mode == Some(StoreMode::Backup) && self.been_there.contains(save_of(left));
            match on.left.as_ref().filter(has).filter(|left| !self.is_in_cloud(left) && !old(left)) {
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
        for (n, on) in self.on.iter().enumerate() {
            // What Steam keeps was there, and went when the others had chosen
            // over it.
            let passed_over = |node: &Node| on.mode == Some(StoreMode::Backup) && self.been_there.contains(save_of(node));
            let has = |node: &&Node| on.here == Here::One(save_of(node).to_string());
            if let Some(node) = on.last.as_ref().filter(has).filter(|node| !self.is_in_cloud(node) && !passed_over(node)) {
                return wrong(Rule::Stuck, format!("{} has {node}, which isn't in the cloud", self.name(n)));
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
