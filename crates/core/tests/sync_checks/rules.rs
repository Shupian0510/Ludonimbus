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
//! Where Steam keeps the saves, it changes them between two sessions, and while
//! the device sleeps in the middle of one, and doesn't say so. So there are cases
//! in which nobody can tell what a save went on from ([`Model::unseen`]). Then the
//! devices may ask, and nothing more.

use super::story::{Act, Group, Kind, Side, When, Who};
use super::world::{files_of, hash, looks, text_of, Asked, Device, Here, Said, Steam, Stop, World};
use ludonimbus_core::cloud::line::heads_of;
use ludonimbus_core::cloud::v2::{self, IndexEntry, Manifest};
use ludonimbus_core::config::StoreMode;
use ludonimbus_core::snapshot::SnapshotSummary;
use ludonimbus_core::state::GameState;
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

/// The save that was played, however often it was made again.
fn save_of(node: &str) -> &str {
    node.trim_end_matches('\'')
}

/// What is in it, by the name of the save with these files ([`looks`]). No file
/// tells two apart that have the same: who made them, and what they go on from, is
/// only known from what was seen.
fn contents(node: &str) -> &str {
    looks(save_of(node))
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
    /// The version the state file says it synced last, as 1.1.1 reads it, and the line
    /// it follows.
    noted: (Option<String>, Option<String>),
    here: Here,
    /// The save it has, or had last: saves can be gone for a while.
    last: Option<Node>,
    /// The version it is at, by its id ([`on_what`]).
    at: Option<String>,
    /// A version it noted to be at, which it neither made nor took, and which
    /// wasn't a newest one: only the saves are the same ([`Model::is_alike`]).
    alike: Option<String>,
    /// The one it was at last, also when it forgot that since: the game was
    /// added again.
    was_at: Option<String>,
    /// The versions in the cloud when it last looked there with nothing new
    /// here, also those beside the history: none of them can be what is played
    /// here from then on.
    heard: BTreeSet<String>,
    /// The save it had then, and what that goes on from.
    had: BTreeSet<Node>,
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
    /// Ludonimbus can't know what the saves here go on from: Steam or the user
    /// brings them, the game was added again, a card came back with saves on
    /// it, they are in another folder, or the program ended or gave up while it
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
    /// It may do so: not where something went wrong as the game started, but nobody
    /// can say then what it noted.
    may_watch: bool,
    /// It does, whatever was there as the game started: also nothing.
    sees: bool,
    /// The save the game started with.
    began: Option<Node>,
    /// The device slept since.
    slept: bool,
    /// The versions it had heard of before the last one of what was played here,
    /// and that one (`past_of`): Steam doesn't bring any of these here any more.
    /// Once other saves took the place of that one, it may.
    past: BTreeSet<String>,
    past_of: Option<String>,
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
    /// It is at a version, or was since the game was added and has its saves where they
    /// are.
    was_at_one: bool,
    /// The user began the game anew, and left the cloud's saves where they were.
    /// Nobody has said since whose are to stay.
    begins_anew: bool,
    /// So it was until its user chose, and the program ended before it had noted that:
    /// it still says what was so before. Or its user brought saves there by hand, or on a
    /// card: nobody can tell that these weren't played there.
    began_anew: bool,
    /// What it has was played here at no version, or before it forgot at which one,
    /// and nobody has said yet whose saves are to stay.
    unsettled: bool,
    /// What was played here, and is no question any more: its user chose about it, or
    /// it looked when every newest version had just these saves.
    settled: BTreeSet<Node>,
    /// What it has, when that was just like one of several newest versions.
    like_one: Option<Node>,
    /// Whether its user turned sharing with the console on or off, the last time they did.
    turned: Option<bool>,
    /// What its game wrote last, when that came just as its start or its end was being
    /// noted.
    at_the_edge: Option<Node>,
    /// What its user said when they were asked: a save, and a version they
    /// gave up for it, and in which line that was. Since then it only synced and
    /// looked.
    answered: BTreeMap<(String, String), String>,
    /// The lines that it went from, and which versions there were then.
    went_from: BTreeMap<String, BTreeSet<String>>,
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
    /// Somebody saw the game start, whatever was there then: what it leaves is
    /// other saves, also when nobody saw it end. Steam may have brought those of a
    /// game that it keeps, so there it takes one who saw both.
    seen: bool,
    /// Steam keeps the game, and the device slept in the middle of that.
    slept: bool,
    /// The user had begun anew by then, and left the cloud's saves where they were.
    begun: bool,
}

/// How saves came to a device that somebody put there by hand, in the place of
/// others.
#[derive(Debug, Clone)]
struct Put {
    by: usize,
    /// What was there. More than that these are wanted instead its user hasn't
    /// said.
    over: BTreeSet<Node>,
    /// That, and what came before it ([`Model::known_before`]).
    before: BTreeSet<Node>,
    /// The versions that the device had heard of by then.
    heard: BTreeSet<String>,
    /// The ones among them that it had, too, when it last looked: the saves that
    /// were there are known to go on from those.
    had: BTreeSet<String>,
    /// A program watched the game there, or may have ([`On::may_watch`]).
    watched: bool,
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
    /// These saves in the order they were made.
    order: Vec<Node>,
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
    /// What a save took the place of where no program could see it: in Steam's
    /// own window, or by hand before one had seen what was there.
    hidden: BTreeMap<Node, BTreeSet<Node>>,
    /// The saves somebody put on a device by hand that don't go on from what
    /// Ludonimbus had seen there. It can't tell what else was there in between.
    fell_back: BTreeSet<Node>,
    /// The saves somebody put on a device by hand in the place of others, unless a
    /// program has to take them for what was played ([`Self::is_taken_for_played`]).
    by_hand: BTreeMap<Node, Put>,
    /// The saves of a game that was watched from its start, where something was in
    /// the way as its end was noted: a version of them may say so or not.
    may_be_watched: BTreeSet<Node>,
    /// The versions of saves that were put there by hand and had to be taken for
    /// what was played.
    taken_for_played: BTreeSet<String>,
    /// How each save came about that a game made.
    made: BTreeMap<Node, Made>,
    /// Which save every version is, by its id: one that waits, one in the
    /// cloud, and one that was there.
    versions: BTreeMap<String, Node>,
    /// The device that made each of them.
    by: BTreeMap<String, usize>,
    /// The number each version has that was in the cloud, by its id: the device
    /// that made it, and how many that had made by then.
    numbers: BTreeMap<String, (String, u64)>,
    /// The ones that still waited on some device when it came there: it can't say
    /// anything of them.
    waited: BTreeMap<String, BTreeSet<String>>,
    /// The ones that a device uploaded of saves it had from another version, and
    /// that one: it went to another line with them, or the user kept them.
    copy_of: BTreeMap<String, String>,
    on: Vec<On>,
    /// By its file in the cloud.
    cloud: BTreeMap<String, Version>,
    /// The saves the user kept by hand.
    kept: BTreeSet<String>,
    /// The versions that came in the last step, where somebody did something in the
    /// middle of it.
    meanwhile: BTreeSet<String>,
    /// The ones that went in such a step. Who looked in between may have seen them.
    went: Vec<Version>,
    /// The saves a user went back from, to the newest there was.
    went_back: BTreeSet<Node>,
    /// The saves a user deleted on the device that had them. A copy of them beside
    /// the history, or of what they went on from, is let go like any old version.
    deleted: BTreeSet<Node>,
    /// The saves that Steam put others in the place of as the game was started,
    /// which don't go on from them: it hadn't heard of what the user restored. The
    /// device's next version takes their place all the same. Not when Steam did
    /// that while the device slept: nobody saw what was played on then.
    put_back: BTreeSet<Node>,
    /// The versions of the devices that keep their saves to themselves.
    own: BTreeSet<String>,
    /// What the user of the device that made a version had given up there before
    /// that ([`On::gave_up`]). The rest can tell from the version that there was
    /// something, and not what.
    after: BTreeMap<String, BTreeSet<Node>>,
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
    /// It was played at no version, came out just like an older one, and something
    /// else is newest ([`Model::is_own`]).
    Alike,
    /// The same, and its user had begun anew.
    AnewAlike,
    /// It came out just like one of several newest versions ([`Model::is_own`]), and
    /// somebody who wasn't shown it has chosen another since, or played on.
    LikeOneOfSeveral,
    /// 1.1.1 wrote the record of its device while nobody had said yet whose saves are to
    /// stay.
    OldRelease,
}

/// The version that a device says its saves go on from: none once its user has begun anew.
fn on_what(state: &GameState) -> Option<String> {
    state.base().map(|at| at.id)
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
        let files = saves.flat_map(|s| files_of(s).iter().map(move |f| (hash(&text_of(s, f)), (looks(s).to_string(), f.to_string())))).collect();
        Model {
            devices: world.devices.iter().map(|d| d.who.clone()).collect(),
            files,
            from: BTreeMap::new(),
            order: Vec::new(),
            unseen: BTreeMap::new(),
            unsaid: BTreeMap::new(),
            hidden: BTreeMap::new(),
            fell_back: BTreeSet::new(),
            by_hand: BTreeMap::new(),
            may_be_watched: BTreeSet::new(),
            taken_for_played: BTreeSet::new(),
            made: BTreeMap::new(),
            versions: BTreeMap::new(),
            by: BTreeMap::new(),
            numbers: BTreeMap::new(),
            waited: BTreeMap::new(),
            copy_of: BTreeMap::new(),
            on: world.devices.iter().map(|d| On { mode: mode(d), ..On::default() }).collect(),
            cloud: BTreeMap::new(),
            kept: BTreeSet::new(),
            meanwhile: BTreeSet::new(),
            went: Vec::new(),
            went_back: BTreeSet::new(),
            deleted: BTreeSet::new(),
            put_back: BTreeSet::new(),
            own: BTreeSet::new(),
            after: BTreeMap::new(),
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

    /// Whether `newer` goes on from version `id`, or may take its place: a user
    /// chose so.
    fn goes_over(&self, newer: &str, id: &str) -> bool {
        self.versions.get(id).is_some_and(|older| self.comes_to(newer, |node| node == older, |node, from| self.is_said_of(id, node, from)))
    }

    /// Whether what `node` has of `from` is so for version `id`, too. Who puts
    /// saves on a device by hand, in the place of others, says nothing of a version
    /// that another device made of those, as long as theirs didn't know that it had
    /// that one.
    fn is_said_of(&self, id: &str, node: &str, from: &str) -> bool {
        let put = self.by_hand.get(node).filter(|put| put.over.contains(from));
        put.is_none_or(|put| put.had.contains(id) || self.by.get(id) == Some(&put.by))
    }

    /// Whether device `n` can know that what it has (`mine`) is in the version with
    /// `theirs`. What was played there since the version it remembers to be at, and
    /// it hasn't uploaded, has no name that this could say: the same saves of
    /// another device are that one's.
    fn is_known_there(&self, n: usize, theirs: &str, mine: &str) -> bool {
        let is_at_another = self.on[n].at.as_ref().and_then(|at| self.versions.get(at)).is_some_and(|at| contents(at) != contents(mine));
        let has_uploaded = || self.versions.iter().any(|(id, node)| node == mine && self.by.get(id) == Some(&n));
        let is_new_here = is_at_another && self.maker(mine) == Some(n) && !has_uploaded();
        !is_new_here && self.is_said_there(n, contents(theirs), mine)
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

    /// Whether `newer` goes on from what is in version `id`, which was made
    /// again: from another making of it, and it is nothing, nor goes on from
    /// anything, that this one took the place of. Ludonimbus may not be able to
    /// tell that. Nobody has said then that this goes on from it, either, but
    /// that the saves are the same: it has to ask.
    fn goes_on_from_the_same(&self, newer: &str, id: &str) -> bool {
        self.versions.get(id).is_some_and(|older| self.is_of_the_same(newer, older, |node, from| self.is_said_of(id, node, from), |_, _| true))
    }

    /// The same where `newer` is what device `n` made, and `older` is version
    /// `id`. What no program could see a user give up for that doesn't count as
    /// long as nothing says that they may have ([`Self::may_be_given_up`]).
    fn goes_on_for_all_there_is(&self, n: usize, newer: &str, id: &str) -> bool {
        let Some(older) = self.versions.get(id) else { return false };
        let is_said = |node: &str, from: &str| self.is_said_of(id, node, from);
        let is_the_same = || self.is_of_the_same(newer, older, is_said, |node, from| !self.is_hidden(node, from));
        // Nobody had uploaded what it was played on: then the first version of
        // that is it, and says what those saves went on from.
        let is_first = || self.first_with(older).is_some_and(|first| first == id);
        let has_these = |made: &Made, on: &Node| contents(on) == contents(older) && !self.was_at(made, on);
        let is_it = || is_first() && !self.may_be_put_there(n, id) && self.was_watched_from(newer, has_these);
        is_the_same() && !self.others_were_given_up(n, id) && !self.was_put_back(n, id) && (!self.others_came(n, id) || is_it())
    }

    /// Whether version `id` is one that somebody put there by hand, in the place
    /// of others in the cloud that can be newer, for all device `n` had heard: of
    /// the versions with these saves that it knew, none says that it was played on
    /// from those. Then the user there may have gone back to them, from whatever
    /// else they had in between.
    fn was_put_back(&self, n: usize, id: &str) -> bool {
        self.came_with(n, id).any(|put| self.is_put_back(n, put))
    }

    fn is_put_back(&self, n: usize, put: &Version) -> bool {
        let Some(node) = self.versions.get(&put.entry.id).filter(|node| self.by_hand.contains_key(*node)) else { return false };
        let takes_its_place = |v: &&Version| {
            let (device, count) = v.entry.own();
            v.line == put.line && !v.entry.is_side() && v.here != put.here && put.entry.vv.get(device) >= count
        };
        let tells = |(id, of): &(&String, &Node)| {
            let was_watched = self.was_played(id) || (self.may_be_watched.contains(*of) && self.by.get(*id).copied() == self.maker(of));
            was_watched && self.on[n].heard.contains(*id) && contents(of) == contents(node)
        };
        let is_older = |other: &Node| self.versions.iter().filter(tells).any(|(_, of)| self.can_know(of, other));
        let mut over = self.cloud.values().filter(takes_its_place).filter_map(|v| self.versions.get(&v.entry.id));
        over.any(|other| !is_older(other))
    }

    /// Version `id`, and those with the same saves that it takes the place of, as
    /// far as device `n` hadn't heard of them when it last looked.
    fn came_with(&self, n: usize, id: &str) -> impl Iterator<Item = &Version> {
        let last = self.cloud.values().find(|v| v.entry.id == id);
        let is_in = move |v: &&Version| {
            let (device, count) = v.entry.own();
            last.is_some_and(|last| v.line == last.line && v.here == last.here && !v.entry.is_side() && last.entry.vv.get(device) >= count)
        };
        self.cloud.values().filter(is_in).filter(move |v| !self.on[n].heard.contains(&v.entry.id))
    }

    /// Whether one of these came to the cloud beside version `start`, and nothing
    /// says where it got its saves: nobody saw them being played there. A user can
    /// have gone back to them from what others played after that.
    fn one_came_beside(&self, n: usize, start: &str, id: &str) -> bool {
        let Some((device, count)) = self.cloud.values().find(|v| v.entry.id == start).map(|v| v.entry.own()) else { return false };
        self.came_with(n, id).any(|v| v.entry.vv.get(device) < count && !self.was_played(&v.entry.id))
    }

    /// Whether version `id` was made by the device its saves were played on, and
    /// a program watched that.
    fn was_played(&self, id: &str) -> bool {
        self.versions.get(id).is_some_and(|node| self.made.get(node).is_some_and(|made| made.watched) && self.by.get(id).copied() == self.maker(node))
    }

    /// What somebody put there by hand for version `id`, where a program has to take
    /// that for played: it watched the game, and it sees what is there at the start
    /// and at the end. Not when it had heard of these saves or made a version of them
    /// before, or another version that is there (`old`) says that they came to be
    /// elsewhere ([`Self::is_anothers`]).
    fn is_taken_for_played(&self, id: &str, old: &BTreeMap<String, Version>) -> Option<Node> {
        let node = self.versions.get(id)?;
        // Played on from there before the program saw it.
        let is_unseen = |from: &&Node| !self.versions.values().any(|of| of == *from);
        let on = self.made.get(node).into_iter().flat_map(|made| &made.on).filter(is_unseen);
        let (at, put) = [node].into_iter().chain(on).find_map(|node| self.by_hand.get_key_value(node))?;
        let is_same = |other: &str| other != id && self.versions.get(other).is_some_and(|of| contents(of) == contents(node));
        let made_here = self.by.iter().filter(|(other, by)| **by == put.by && other.as_str() < id).map(|(other, _)| other);
        let was_there = put.heard.iter().chain(made_here).any(|other| is_same(other));
        let before = put.before.iter().map(String::as_str).collect();
        let is_it = put.watched && !was_there && !self.is_anothers(old, put.by, node, &before, |node, from| self.is_seen(node, from));
        is_it.then(|| at.clone())
    }

    /// Whether a version in the cloud (`there`), of another device than `n`, tells
    /// that the saves of `node` came to be there, and not here on top of what was
    /// here `before`: they were played there, or go on from others than those. That
    /// goes by the steps that `count`.
    fn is_anothers(&self, there: &BTreeMap<String, Version>, n: usize, node: &str, before: &BTreeSet<&str>, counts: impl Fn(&str, &str) -> bool) -> bool {
        let is_known = |save: &str| save == contents(node) || before.iter().any(|node| contents(node) == save);
        let goes_on_from_more = |of: &str| self.all_of(of, &counts).into_iter().any(|from| !is_known(contents(from)));
        let others = there.values().map(|v| &v.entry).filter(|v| !v.is_side() && self.by.get(&v.id) != Some(&n));
        let with_these = others.filter_map(|v| Some((&v.id, self.versions.get(&v.id).filter(|of| contents(of) == contents(node))?)));
        with_these.into_iter().any(|(id, of)| self.was_played(id) || self.taken_for_played.contains(id) || goes_on_from_more(of))
    }

    /// The first version in the cloud with these saves.
    fn first_with(&self, node: &str) -> Option<&String> {
        let waits = |id: &String| self.on.iter().any(|on| on.waiting.contains_key(id));
        self.versions.iter().find(|(id, of)| contents(of) == contents(node) && !waits(id)).map(|(id, _)| id)
    }

    /// Whether `newer` was played on saves that are the ones looked for
    /// (`is_it`), and somebody watched all of that.
    fn was_watched_from(&self, newer: &str, is_it: impl Fn(&Made, &Node) -> bool) -> bool {
        let began = |made: &Made| made.watched && made.on.iter().any(|on| is_it(made, on));
        let likely = |node: &str, from: &str| self.made.get(node).is_some_and(|m| !m.watched && m.on.iter().any(|n| n == from));
        self.comes_to(newer, |node| self.made.get(node).is_some_and(began), |node, from| !likely(node, from))
    }

    /// Whether it is known which version the saves were that a game was played
    /// on. Of those that Steam or the user brought it isn't.
    fn was_at(&self, made: &Made, on: &Node) -> bool {
        made.at.iter().any(|at| self.versions.get(at) == Some(on))
    }

    fn is_hidden(&self, node: &str, from: &str) -> bool {
        self.is_in(&self.hidden, node, from)
    }

    /// The versions that the saves of `node` on device `n` are. When it remembers
    /// to be at one with these, they are that one. Else each in the history that has
    /// them can be it, and each that the device keeps itself, waiting for the cloud
    /// or beside the history: that a user gave up one of them isn't enough. What it
    /// knows to be its own is only what it made of that itself, whatever it says that
    /// it is at. One that came while it looked may not have been there yet, and one that
    /// went may have been the only one. A copy that the device put beside the history of
    /// saves from elsewhere says no more than those do, nor does one that its user had it
    /// keep while it was at no version: those saves are only known by their contents.
    fn those_here(&self, n: usize, node: &str) -> Vec<&String> {
        let has_them = |id: &&String| self.versions.get(*id).is_some_and(|of| contents(of) == contents(node));
        let is_own = self.is_own(n, node) && !self.may_be_steams(node);
        if let Some(at) = self.on[n].at.as_ref().filter(has_them).filter(|_| !is_own) {
            return vec![at];
        }
        let made_here = |v: &&IndexEntry| self.by.get(&v.id) == Some(&n);
        let is_of_it = |v: &&IndexEntry| self.versions.get(&v.id).is_some_and(|of| save_of(of) == node);
        let can_be = |v: &&IndexEntry| match is_own {
            true => made_here(v) && is_of_it(v),
            false => made_here(v) || !(v.is_side() || self.meanwhile.contains(&v.id)),
        };
        let there = self.cloud.values().map(|v| &v.entry).filter(can_be);
        let mut names: Vec<&String> = there.map(|v| &v.id).chain(self.on[n].waiting.keys()).filter(has_them).collect();
        let is_beside = |id: &str| self.cloud.values().any(|v| v.entry.id == id && v.entry.is_side());
        let only_looks = || self.on[n].at.is_none() && !is_own && self.kept.contains(contents(node));
        if (self.maker(node) != Some(n) || only_looks()) && names.iter().any(|id| !is_beside(id)) {
            names.retain(|id| !is_beside(id));
        }
        match names.is_empty() {
            true => self.went.iter().map(|v| &v.entry).filter(can_be).map(|v| &v.id).filter(has_them).collect(),
            false => names,
        }
    }

    /// Whether device `n` has to know that the saves of `node` are progress of its own,
    /// and has to ask about them. They were played there, and somebody saw that, or the
    /// user had begun anew; and nobody has said yet whose are to stay. That another
    /// version there has the same files doesn't say that they are that one, whatever
    /// the device itself says.
    fn is_own(&self, n: usize, node: &str) -> bool {
        self.made.get(node).is_some_and(|made| made.seen || made.begun) && self.is_open(n, node)
    }

    /// Whether these saves were made on device `n`, and nobody has said yet whose are to
    /// stay: no version that it made of them is in the history, its user didn't choose,
    /// and there was something else to choose.
    fn is_open(&self, n: usize, node: &str) -> bool {
        let is_known = self.maker(node) == Some(n) && !self.on[n].settled.contains(node);
        let there = |v: &Version| !v.entry.is_side() && self.by.get(&v.entry.id) == Some(&n);
        is_known && !self.cloud.values().any(|v| there(v) && self.versions.get(&v.entry.id).is_some_and(|of| save_of(of) == node))
    }

    /// Whether the user of device `n` was asked about these saves, which were made there,
    /// and hasn't said since. Where the device never was at a version, and nobody saw them
    /// being played, they are what they look like.
    fn is_to_say(&self, n: usize, node: &str) -> bool {
        let on = &self.on[n];
        on.open.as_deref() == Some(node) && self.is_open(n, node) && (on.was_at_one || self.is_own(n, node))
    }

    /// Whether a version in the cloud with the saves `now` says that one is in it that
    /// device `n` made of `node`: also one that was put beside the history.
    fn has_one_of(&self, n: usize, now: &str, node: &str) -> bool {
        let of_these: Vec<&String> = self.versions.iter().filter(|(id, of)| *of == node && self.by.get(*id) == Some(&n)).map(|(id, _)| id).collect();
        let there = self.cloud.values().filter(|v| v.here == Here::One(now.to_string()));
        there.into_iter().any(|v| of_these.iter().any(|id| self.says(v, id)))
    }

    /// Whether Steam may have brought these while the device slept, for all that anybody
    /// can tell. They count as the version that they look like then.
    fn may_be_steams(&self, node: &str) -> bool {
        self.made.get(node).is_some_and(|made| made.slept)
    }

    /// Whether `newer` goes on from what device `n` has (`older`): from each version
    /// that this is, or from what is in it. What that took the place of there counts
    /// only as far as Ludonimbus can know it.
    fn goes_on_from_those_here(&self, n: usize, newer: &str, older: &str) -> bool {
        let names = self.those_here(n, older);
        let is_said = |node: &str, from: &str| names.iter().all(|id| self.is_said_of(id, node, from));
        let is_own = || self.is_own(n, older) && !self.may_be_steams(older);
        let goes_by_the_files = || !is_own() && self.is_of_the_same(newer, older, is_said, |node, from| self.is_seen(node, from));
        self.comes_to(newer, |node| node == older, is_said) || goes_by_the_files()
    }

    /// Whether saves that say `theirs` may take the place of `mine` on device `n`
    /// with nobody asked.
    fn may_replace(&self, n: usize, theirs: &str, mine: &str) -> bool {
        self.is_known_there(n, theirs, mine) && self.goes_on_from_those_here(n, theirs, mine)
    }

    /// Whether a version in the cloud with the saves `now` says so, too. Of one that
    /// still waits on device `n` none can: that another device uploaded the same
    /// saves, and went on from those or gave them up, says nothing of these. The
    /// numbers of another line don't tell either way.
    fn is_said_there(&self, n: usize, now: &str, older: &str) -> bool {
        let names = self.those_here(n, older);
        let mut there = self.cloud.values().chain(&self.went).filter(|v| !v.entry.is_side() && v.here == Here::One(now.to_string()));
        !names.is_empty() && there.any(|v| names.iter().all(|id| self.says(v, id)))
    }

    /// Whether `v` says that version `id` is in it.
    fn says(&self, v: &Version, id: &String) -> bool {
        let all = || self.cloud.values().chain(&self.went);
        let line = |id: &String| all().find(|v| v.entry.id == *id).map(|v| &v.line);
        let parent = |id: &String| all().find(|v| v.entry.id == *id).and_then(|v| v.entry.parent.clone());
        // One that was made before its device had synced has no number. Only what was
        // made of it can say that it is in there.
        let is_in = |(device, count): &(String, u64)| *count > 0 && v.entry.vv.get(device) >= *count;
        let is_on_it = || std::iter::successors(v.entry.parent.clone(), parent).any(|on| on == *id);
        line(id).is_some_and(|line| *line != v.line) || self.numbers.get(id).is_some_and(is_in) || is_on_it()
    }

    /// Whether version `newer` can go on from version `id`, for all that Ludonimbus can
    /// know. It has to say so where that one still waited somewhere when `newer` came:
    /// that somebody brought the same saves there by hand, and played on, says nothing
    /// of it.
    fn can_say(&self, newer: &String, id: &String) -> bool {
        let waited = self.waited.get(newer).is_some_and(|waited| waited.contains(id));
        !waited || self.cloud.values().find(|v| v.entry.id == *newer).is_none_or(|v| self.says(v, id))
    }

    /// The same as far as Ludonimbus can know it.
    fn can_know_the_same(&self, newer: &str, older: &str) -> bool {
        self.is_of_the_same(newer, older, |node, from| self.is_seen(node, from), |node, from| self.is_seen(node, from))
    }

    /// `counts` says which steps count on the way from `newer`, and `known`
    /// which ones of what `older` goes on from.
    fn is_of_the_same(&self, newer: &str, older: &str, counts: impl Fn(&str, &str) -> bool, known: impl Fn(&str, &str) -> bool) -> bool {
        let same = |node: &str| contents(node) == contents(older);
        let is_in = |node: &str, from: &str| self.was_made_of(node, from);
        let went_over = |node: &str| {
            let is_it = |one: &str| contents(one) == contents(node);
            self.comes_to(older, is_it, &known) && !self.comes_to(older, is_it, |node, from| known(node, from) && is_in(node, from))
        };
        let may = |node: &str| same(node) || !went_over(node);
        !same(newer) && may(newer) && self.comes_to(newer, same, |node, from| counts(node, from) && (may(from) || !is_in(node, from)))
    }

    /// Whether anybody can be sure that `newer`, which device `n` has or is to
    /// get, goes on from the saves in version `id`. It was played on that very
    /// version, or on one that was. That those saves are in another version says
    /// nothing: a user went back to them there, or chose them, and who is at the
    /// one before can have lost them since. Then one of the two versions has to
    /// say that the other is in it. All that was played from them on has to have
    /// been watched, and what that user gave up for them can't have been this
    /// ([`Self::may_be_given_up`]). Nor may another version tell that what was
    /// played here comes from there ([`Self::is_anothers`]). A device that was at no
    /// version, of a game Steam keeps, can't say which one it was played on where
    /// nobody saw that one being played: a user may have given up for it what is here.
    fn is_sure(&self, n: usize, newer: &str, id: &str) -> bool {
        let Some(older) = self.versions.get(id) else { return false };
        let is_steams = |node: &str| self.maker(node).is_some_and(|by| self.on[by].mode == Some(StoreMode::Backup));
        let at_none = |node: &str| self.made.get(node).is_some_and(|made| made.at.is_empty() && !made.anew) && is_steams(node);
        let can_name = |node: &str, from: &str| !at_none(node) || self.made.get(from).is_none_or(|made| made.watched);
        let on_it = |node: &str| self.made.get(node).is_some_and(|made| !made.anew && made.at.iter().any(|at| self.is_copy_of(at, id)));
        // Two devices can have uploaded the same saves, and neither version
        // says anything of the other then, but that they were played there. Where
        // it isn't known which one it was played on, any with these is as good. But
        // progress that came out like older saves is not those.
        let is_said = |made: &Made, on: &Node| match on == older {
            true => self.was_played(id) || made.at.iter().any(|at| self.is_copy_of(id, at)),
            false => save_of(on) == save_of(older) && (self.can_know(older, on) || self.can_know(on, older)),
        };
        // Nor what the game wrote itself since that version.
        let is_other = |made: &Made, on: &Node| save_of(on) != save_of(older) && self.made.get(on).is_some_and(|on| on.at == made.at);
        let is_clear = |made: &Made| !made.at.iter().any(|at| self.one_came_beside(n, at, id));
        let may_be = |made: &Made, on: &Node| !self.was_at(made, on) && !is_other(made, on);
        let is_it = |made: &Made, on: &Node| contents(on) == contents(older) && (is_said(made, on) || may_be(made, on)) && is_clear(made);
        let is_anothers = || {
            let by = self.maker(newer).filter(|_| save_of(newer) == newer).unwrap_or(n);
            self.is_anothers(&self.cloud, by, newer, &self.known_before(newer), |_, _| true)
        };
        self.comes_to(newer, on_it, can_name) || (self.was_watched_from(newer, is_it) && !self.may_be_given_up(n, id) && !is_anothers())
    }

    /// Whether every newest version on this line had just these saves, by what was in
    /// the cloud then.
    fn are_all_newest(cloud: &BTreeMap<String, Version>, line: &str, saves: &Here) -> bool {
        let lines = lines_in(cloud);
        let mut heads = lines.iter().flat_map(|(all, heads)| heads.iter().map(|&h| all[h])).filter(|v| v.line == line).peekable();
        heads.peek().is_some() && heads.all(|v| v.here == *saves)
    }

    /// Whether version `id` is `of`, or was uploaded of the saves in that by a
    /// device that was at it.
    fn is_copy_of(&self, id: &str, of: &str) -> bool {
        std::iter::successors(Some(id), |id| self.copy_of.get(*id).map(String::as_str)).any(|id| id == of)
    }

    /// Whether a user may have given up what device `n` has under another name
    /// for version `id`, for all that anybody can tell. Progress gets to another
    /// device without Ludonimbus, before it is in the cloud: Steam brings it, or
    /// somebody copies the files. It isn't that when whoever made that version
    /// had seen no other saves than the ones this device had heard of when it last
    /// looked, none were put beside the history since, and none on the way to it
    /// fell back to older ones by themselves ([`Self::fell_back`]).
    fn may_be_given_up(&self, n: usize, id: &str) -> bool {
        let first = self.versions.get(id).and_then(|node| self.first_with(node));
        self.others_came(n, id)
            || self.others_were_given_up(n, id)
            || self.went_over_unheard(n, id)
            || first.is_some_and(|first| self.may_be_put_there(n, first))
    }

    /// Whether version `id` takes the place of others in the cloud that device `n`
    /// hadn't heard of. Its saves may well go on from those, but only the device
    /// that made it says so, and Steam may have put them there while that slept.
    fn went_over_unheard(&self, n: usize, id: &str) -> bool {
        let Some(node) = self.versions.get(id) else { return false };
        let is_other = |other: &str| contents(other) != contents(node) && self.versions.values().any(|of| of == other);
        self.seen_in(node).into_iter().any(|other| is_other(other) && !self.has_heard(n, other))
    }

    /// Whether version `id` has seen others that device `n` hadn't heard of, and
    /// nobody saw where its saves came from: Steam or the user can have brought
    /// them, and then they don't go on from what that device had made itself.
    fn may_be_put_there(&self, n: usize, id: &str) -> bool {
        let Some(node) = self.versions.get(id) else { return false };
        let is_seen = self.made.get(node).is_some_and(|made| made.watched) && self.by.get(id).copied() == self.maker(node);
        !is_seen && self.went_over_unheard(n, id)
    }

    /// The part of that which the saves in the version tell, and what these went
    /// on from.
    fn others_came(&self, n: usize, id: &str) -> bool {
        let Some(copy) = self.versions.get(id) else { return false };
        let is_new = |node: &str| !self.played_on(copy, node) || self.fell_back.contains(node);
        self.seen_in(copy).into_iter().any(|node| is_new(node) && !self.has_heard(n, node))
    }

    /// The part that users decided: what they had given up before they made one
    /// of these, and what was put beside the history.
    fn others_were_given_up(&self, n: usize, id: &str) -> bool {
        let Some(copy) = self.versions.get(id) else { return false };
        let seen = self.seen_in(copy);
        let of_these = self.versions.iter().filter(|(_, node)| seen.contains(node.as_str()));
        let mut given_up = of_these.filter_map(|(id, _)| self.after.get(id)).flatten();
        let is_other = |v: &Version| v.entry.device_name != self.name(n) && v.here != Here::One(contents(copy).to_string());
        let put_beside = |v: &Version| v.entry.is_side() && !self.on[n].heard.contains(&v.entry.id) && is_other(v);
        given_up.any(|node| !self.played_on(copy, node) && !self.has_heard(n, node)) || self.cloud.values().any(put_beside)
    }

    /// Whether device `n` had saves as it slept that somebody had chosen over
    /// what others played after the last that was played here, as far as it can
    /// know. Steam may have put that back then. The next that is played may be any
    /// of the two, and nobody can tell.
    fn may_have_come_asleep(&self, n: usize) -> bool {
        let on = &self.on[n];
        let Some(at) = on.at.as_ref().and_then(|at| self.versions.get(at)) else { return true };
        let same = |node: &Option<Node>| node.as_ref().is_some_and(|node| contents(node) == contents(at));
        let is_its_own = on.at.as_ref().is_some_and(|at| on.past.contains(at));
        if !same(&on.began) && !same(&on.played) && !is_its_own {
            return true;
        }
        let was_on = self.made.get(save_of(at)).into_iter().flat_map(|made| &made.on);
        let before: BTreeSet<&str> = was_on.flat_map(|node| self.all_before(node).into_iter().chain([node.as_str()])).collect();
        let was_there = |node: &str| on.past.iter().filter_map(|id| self.versions.get(id)).any(|there| contents(there) == contents(node));
        self.all_before(at).into_iter().any(|node| contents(node) != contents(at) && !before.contains(node) && !was_there(node))
    }

    /// A save and all it went on from, as far as a program could see it.
    fn seen_in<'a>(&'a self, node: &'a str) -> BTreeSet<&'a str> {
        self.all_of(node, |node, from| !self.is_hidden(node, from)).into_iter().chain([node]).collect()
    }

    /// Whether device `n` had heard of this save when it last looked at the
    /// cloud with nothing new here. A version that came later with saves that
    /// were there is another one: a user may have gone back to those from what is
    /// here. Without a version nobody can tell that they were made again.
    fn has_heard(&self, n: usize, node: &str) -> bool {
        let on = &self.on[n];
        let ids: Vec<&String> = self.versions.iter().filter(|(_, of)| *of == node).map(|(id, _)| id).collect();
        let is_it = |id: &String| self.versions.get(id).is_some_and(|of| contents(of) == contents(node));
        on.had.contains(node) || if ids.is_empty() { on.heard.iter().any(is_it) } else { ids.iter().all(|id| on.heard.contains(*id)) }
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

    /// What came before the saves of `node` as far as anybody can know it: what
    /// they were played on, and so on. What a user gave up for them isn't that.
    fn known_before<'a>(&'a self, node: &'a str) -> BTreeSet<&'a str> {
        self.all_of(node, |node, from| self.is_seen(node, from) && self.was_made_of(node, from))
    }

    /// Whether `node` has something of `from` in it. What the user had it go over
    /// isn't.
    fn was_made_of(&self, node: &str, from: &str) -> bool {
        let on = self.made.get(node).into_iter().flat_map(|made| &made.on);
        contents(node) == contents(from) || on.into_iter().any(|on| on == from)
    }

    /// The device that a save was played on.
    fn maker(&self, node: &str) -> Option<usize> {
        self.devices.iter().position(|w| w.name.to_lowercase().starts_with(&node[..1]))
    }

    /// Of the save `mine` on device `n`, which is `at` this version, and the
    /// cloud's version `shown`: the one that goes on from the other, and that
    /// one, where that can be known. When several of the newest have the saves
    /// of `shown`, the question may be about any of them. One of them that came out
    /// like `mine` on another device doesn't go on from that one, whatever mine does.
    fn one_way<'a>(&'a self, n: usize, mine: &'a Node, at: Option<&String>, shown: &str) -> Option<(&'a Node, &'a Node)> {
        let theirs = self.versions.get(shown)?;
        let at = at.filter(|at| self.versions.get(*at).is_some_and(|node| contents(node) == contents(mine)));
        let on_theirs = self.can_know(mine, theirs) || self.can_know_the_same(mine, theirs);
        let has_theirs = |id: &&String| self.versions.get(*id).is_some_and(|node| contents(node) == contents(theirs));
        let mut the_same = self.newest.iter().filter(has_theirs);
        let is_like_mine = |of: &&Node| contents(of) == contents(mine) && !self.can_know(of, theirs);
        let shown_id = &shown.to_string();
        let on_shown = at.is_none_or(|at| self.can_say(at, shown_id));
        let one_is_like_mine = || self.newest.iter().filter_map(|id| self.versions.get(id)).any(|of| is_like_mine(&of));
        match () {
            _ if on_theirs && on_shown && self.is_sure(n, mine, shown) && the_same.all(|id| self.is_sure(n, mine, id)) && !one_is_like_mine() => {
                Some((mine, theirs))
            }
            _ if self.can_know(theirs, mine)
                && at.map_or_else(|| self.is_known_there(n, theirs, mine), |at| self.is_sure(n, theirs, at) && self.can_say(shown_id, at)) =>
            {
                Some((theirs, mine))
            }
            _ => None,
        }
    }

    /// Whether `newer` goes on from saves that were begun anew on a device
    /// that was at version `id`, and had lost the saves of that; or at another
    /// with the same saves, when that was a newest one as well or came later.
    /// The one it was at may have been begun anew like that, too.
    fn begun_anew_at(&self, id: &str, newer: &str) -> bool {
        let save = |id: &str| self.versions.get(id).map(|node| contents(node));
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
        if !self.from.contains_key(newer) {
            self.order.push(newer.to_string());
        }
        let from = self.from.entry(newer.to_string()).or_default();
        let unseen = self.unseen.entry(newer.to_string()).or_default();
        let unsaid = self.unsaid.entry(newer.to_string()).or_default();
        for older in older.into_iter().filter(|n| n != newer) {
            unseen.remove(&older);
            unsaid.remove(&older);
            if let Some(put) = self.by_hand.get_mut(newer) {
                put.over.remove(&older);
            }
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

    /// Whether there is such a save by now, for the game of device `n`.
    pub fn is_there_for(&self, n: usize, save: &str) -> bool {
        self.from.contains_key(save) && !self.is_foreign(n, save)
    }

    /// The last making of a save with these files: Steam only knows what is in it.
    fn newest_of(&self, save: &str) -> Node {
        self.order.iter().rev().find(|n| contents(n) == save).cloned().unwrap_or_else(|| save.to_string())
    }

    /// The one with these files that Steam brings device `n`. What only a device has whose
    /// saves Ludonimbus syncs, and never uploaded, didn't come to Steam.
    fn newest_of_steam(&self, n: usize, save: &str) -> Node {
        let has_it = |on: &On, node: &Node| on.mode != Some(StoreMode::Backup) && on.last.as_ref() == Some(node);
        let is_apart = |node: &Node| self.versions.values().all(|of| of != node) && self.on.iter().enumerate().any(|(m, on)| m != n && has_it(on, node));
        self.order.iter().rev().find(|node| contents(node) == save && !is_apart(node)).cloned().unwrap_or_else(|| self.newest_of(save))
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
            self.order.retain(|n| n != node);
            self.unseen.remove(node);
        }
    }

    /// What the files with these hashes are together.
    fn whose(&self, hashes: impl IntoIterator<Item = String>) -> Here {
        Here::of(hashes.into_iter().map(|h| self.files.get(&h).cloned().unwrap_or_else(|| (format!("something unknown ({h})"), String::new()))))
    }

    /// Which making of a save `here` is: one of `known`, as far as that is
    /// said, else the first with these files. One that is the newest goes before any
    /// other, and of two that came out the same one that was in the history does: it
    /// came from there.
    fn node<'a>(&self, here: &Here, known: impl IntoIterator<Item = &'a Node>) -> Option<Node> {
        let Here::One(save) = here else { return None };
        let been = |node: &&Node| self.history.keys().any(|there| save_of(there) == save_of(node));
        let are_these = || self.order.iter().filter(|n| contents(n) == save);
        let newest = || self.newest.iter().rev().filter_map(|id| self.versions.get(id)).find(|n| contents(n) == save);
        let first = || newest().or_else(|| are_these().find(been)).or_else(|| are_these().next()).unwrap_or(save);
        Some(known.into_iter().find(|n| contents(n) == save).unwrap_or_else(first).clone())
    }

    /// What `device` has, if that is one save: its last making, of the one it
    /// had and the one it says it is at, or what came there in this step (`had`).
    /// Two that came out the same are one from when it says that it is at the
    /// other: it has all that is in either. But progress of its own doesn't become
    /// an older version by that.
    fn node_on(&mut self, n: usize, device: &Device, here: &Here, had: &[(Here, Option<Node>)]) -> Option<Node> {
        let now = device.now();
        let at = on_what(&now.state).and_then(|id| self.versions.get(&id)).cloned();
        let is_here = |node: &&Node| *here == Here::One(contents(node).to_string());
        // What was played in this step comes after what was there before it, also when
        // it came out the same.
        let as_before = had.first().is_some_and(|(_, node)| *node == self.on[n].last);
        let played = had.iter().rev().filter(|_| as_before).filter_map(|(_, node)| node.as_ref());
        let mut there = played.chain(&self.on[n].last).chain(had.iter().rev().filter_map(|(_, node)| node.as_ref()));
        let last = there.find(is_here).cloned();
        if let (Some(at), Some(last)) = (at.as_ref().filter(is_here), &last) {
            if save_of(at) != save_of(last) {
                return Some(match () {
                    () if self.is_own(n, last) => last.clone(),
                    () if self.goes_on(at, last) => at.clone(),
                    () => self.again(save_of(at), [last.clone(), at.clone()]),
                });
            }
        }
        let mut known: Vec<&Node> = at.iter().chain(&last).collect();
        known.sort_by_key(|node| std::cmp::Reverse(node.len()));
        self.node(here, known)
    }

    /// Whether this version has the save, or something that goes on from it.
    /// When it was made again, what it was before is as good.
    fn has(&self, version: &str, node: &str) -> bool {
        self.versions.get(version).is_some_and(|n| contents(n) == contents(node) || self.goes_on(n, node))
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

    /// Whether a version of the history has these very saves.
    fn is_in_history(&self, node: &str) -> bool {
        self.cloud.values().any(|v| !v.broken && !v.entry.is_side() && v.here == Here::One(contents(node).to_string()))
    }

    /// Whether the cloud has these very saves, and only beside the history.
    fn is_only_beside(&self, node: &str) -> bool {
        let is_beside = |v: &Version| !v.broken && v.entry.is_side() && v.here == Here::One(contents(node).to_string());
        !self.is_in_history(node) && self.cloud.values().any(is_beside)
    }

    /// The version that device `n` synced last, when what it has is just that again,
    /// whatever it was in between. Rule 3: that counts as not played, so what goes on
    /// from the version takes its place unasked. It is in the history, and nothing of the
    /// device waits for the cloud, so nothing is lost.
    fn as_it_synced(&self, n: usize, mine: &str) -> Option<&Node> {
        let on = &self.on[n];
        let at = on.at.as_ref().and_then(|at| self.versions.get(at));
        at.filter(|at| contents(at) == contents(mine) && on.waiting.is_empty() && self.is_in_history(mine))
    }

    /// Whether the game wrote these saves on device `n` just as its start or its end
    /// was being noted. Nobody can tell then whether it went back to what it began
    /// with, or left something else and wrote that after its end.
    fn is_unclear(&self, n: usize, node: &str) -> bool {
        self.on[n].at_the_edge.as_deref().is_some_and(|wrote| looks(wrote) == contents(node))
    }

    /// Whether device `n` may ask about this version though one of the two
    /// saves goes on from the other. It may when its user hasn't said yet what
    /// they want with what it has: that stays open, also when somebody took it
    /// for the newest elsewhere and played on. So it does with progress of its own.
    fn may_ask(&self, n: usize, version: &str, (newer, older): (&Node, &Node), mine_is_newer: bool) -> bool {
        let on = &self.on[n];
        // Rule 10: what it was at is only beside the history. Nothing of that says what
        // goes on from it.
        if !mine_is_newer && self.is_only_beside(older) {
            return true;
        }
        // Rule 10 as well, and agreed on: once for each time that a device slept in the
        // middle of a session, where Steam brings the saves of another one.
        let steams = self.on.iter().filter(|on| on.mode == Some(StoreMode::Backup)).count();
        if steams > 1 && !self.comes_to(newer, |node| node == older, |node, _| !self.may_be_steams(node)) {
            return true;
        }
        // Rule 6, the last of its three: somebody had put a copy of these there by hand, and
        // that waited for the cloud, which had them already.
        let is_put = |node: &str| contents(node) == contents(older) && self.by_hand.contains_key(node);
        if !self.comes_to(newer, |node| node == older, |node, _| !is_put(node)) {
            return true;
        }
        // Rule 2, its second half: what it was played on from was newest next to another
        // version that looks the same and was made without it. One that waited for the
        // cloud says what it goes on from, which isn't that other one.
        let are_like_it = self.newest.iter().filter_map(|id| self.versions.get(id)).filter(|node| contents(node) == contents(older)).count();
        let has_waited = || self.versions.iter().any(|(id, node)| node == newer && self.by.get(id) == Some(&n));
        if mine_is_newer && are_like_it > 1 && has_waited() {
            return true;
        }
        // Nobody saw these being played on another version, and they look like one of
        // several that were the newest then: they are taken for that one, whatever they
        // go on from, and it stays open all the same.
        let is_it = |like: &Node| on.last.as_ref().is_some_and(|last| last == like || (contents(last) == contents(like) && self.goes_on(last, like)));
        let was_at_one = |like: &Node| self.made.get(like).is_some_and(|made| !made.at.is_empty());
        if on.like_one.as_ref().is_some_and(|like| is_it(like) && was_at_one(like) && self.is_open(n, like) && !self.is_own(n, like)) {
            return true;
        }
        // Nobody has said yet whose are to stay: that the cloud's go on from the same
        // saves elsewhere says nothing. So it is where progress of its own came to look
        // like what was there before, and nobody saw how.
        let was_own = |last: &Node| on.played.as_ref().is_some_and(|played| self.is_own(n, played) && self.goes_on(played, last));
        if !mine_is_newer && on.last.as_ref().is_some_and(|last| self.is_own(n, last) || was_own(last) || self.is_unclear(n, last)) {
            return true;
        }
        let own = on.waiting.contains_key(version) || self.cloud.values().any(|v| v.entry.id == version && v.entry.device_name == self.devices[n].name);
        on.forgot || on.unsettled || (on.came && !own) || (on.open.is_some() && on.open == on.last)
    }

    /// The line that a version in the cloud is in.
    fn line_of(&self, version: &str) -> String {
        self.cloud.values().find(|v| v.entry.id == version).map(|v| v.line.clone()).unwrap_or_default()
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
        all.iter().for_each(|d| self.excuse(d, all.iter().any(|other| other.who == d.who && other.said.played.is_some())));
        for d in all.iter().filter(|d| d.added()) {
            self.on[d.who].own = world.devices[d.who].now().config.independent_saves;
            self.on[d.who].line = None;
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
            let still = done.said.outcome.is_some() && world.devices[d.who].now().saves == Here::One(looks(played).to_string());
            *at == Here::One(save.to_string()) && (was[d.who].here != *at || still)
        });
        if let Some((_, save)) = restored_first {
            self.restored(world, done, &had[done.who]);
            had[done.who].push((Here::One(save.clone()), self.on[done.who].last.clone()));
        }
        for d in &all {
            self.made_a_save(world, d, &mut had[d.who]);
        }
        if restored_first.is_none() {
            self.restored(world, done, &had[done.who]);
        }
        for (on, device) in self.on.iter_mut().zip(&world.devices) {
            let Some(line) = device.now().state.line.as_ref().map(|l| l.dir().to_string()) else { continue };
            let Some(was) = on.line.replace(line).filter(|was| Some(was) != on.line.as_ref()) else { continue };
            on.came = true;
            let there = self.cloud.values().filter(|v| v.line == was).map(|v| v.entry.id.clone()).collect();
            on.went_from.insert(was, there);
        }
        let (old, new) = self.take_in(world, &had);
        self.meanwhile = new.iter().filter(|_| between.is_some()).map(|v| v.id.clone()).collect();
        self.went = old.iter().filter(|(path, _)| between.is_some() && !self.cloud.contains_key(*path)).map(|(_, v)| v.clone()).collect();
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
                let to_steam = steams && matches!(d.act, Act::Launch(_) | Act::Sleep | Act::Exit | Act::Background | Act::Sync(_));
                let not_for_us = d.said.steam.is_none() && (to_steam || paused(n));
                stopped || not_for_us || Self::only_uploads(d.act) || (gone && matches!(d.act, Act::Exit | Act::Background))
            };
            if now != *at && all.iter().filter(|d| d.who == n && d.said.played.is_none() && d.said.by_hand.is_none()).all(|d| leaves(d)) {
                return wrong(Rule::Replaced, format!("{} had {at} and has {now}, and nothing was to change that", self.name(n)));
            }
            // Steam brings what it has.
            let quiet = steams && all.iter().any(|d| d.who == n && matches!(d.act, Act::Launch(_) | Act::Sleep));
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
            let looked = |d: &Done| d.who == n && matches!(d.said.outcome, Some(Outcome::UpToDate | Outcome::Uploaded { .. } | Outcome::Pulled { .. }));
            // What came in the middle of the step may have come after it had looked.
            let line = &self.lines_of(world)[n];
            let is_all = Model::are_all_newest(&self.cloud, line, &now) || (between.is_some() && Model::are_all_newest(&old, line, &now));
            if all.iter().any(|d| looked(d)) && is_all {
                let last = self.on[n].last.clone();
                self.on[n].settled.extend(last);
            }
            let by_steam = all.iter().any(|d| d.who == n && d.said.steam.is_some());
            let node = match by_steam {
                true => self.on[n].last.clone(),
                false => self.node_on(n, &world.devices[n], &now, had),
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
            let at = on_what(&world.devices[n].now().state);
            if self.is_alike(n, at.as_ref(), &was[n], &now) {
                self.on[n].alike = at;
            } else {
                (self.on[n].at, self.on[n].alike) = (at, None);
            }
            self.on[n].here = now;
            self.on[n].was_at = self.on[n].at.clone().or(self.on[n].was_at.take());
            let open = self.on[n].last.as_ref().is_some_and(|last| self.is_own(n, last));
            let nothing = self.on[n].here == Here::Nothing;
            let stays_open = nothing || self.on[n].last.as_ref().is_none_or(|last| self.is_open(n, last));
            let on = &mut self.on[n];
            let forgot = on.at.is_none() && open;
            let brings = all.iter().any(|d| d.who == n && matches!(d.act, Act::Bring(_) | Act::CardIn));
            on.began_anew = (on.began_anew || (on.begins_anew && brings)) && !all.iter().any(|d| looked(d));
            let is_new = on.line != was[n].line || all.iter().any(|d| d.who == n && (d.added() || d.picked()));
            on.was_at_one = on.at.is_some() || (on.was_at_one && !is_new);
            (on.unsettled, on.begins_anew) = (forgot || (stays_open && on.unsettled), on.begins_anew && stays_open);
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
        self.look_at_record(world, &all)?;
        all.iter().try_for_each(|d| self.look_at_what_waited(d, &was[d.who]))?;
        for d in &all {
            self.remembers(world, d, &was[d.who], &old);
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
        // The card went, and what was done for the saves on it is noted. Or the
        // game wrote what it had while another save was restored.
        let restores = done.said.restored.is_some();
        let unsure = |d: &Done| d.who == done.who && (*d.act == Act::CardOut || (restores && matches!(d.act, Act::Play(_))));
        self.on[done.who].forgot |= between.is_some_and(unsure);
        // They tell of the moment they were made at.
        if between.is_some() {
            return Ok(());
        }
        self.look_at_outcome(world, done)?;
        self.look_at_page(world, done)
    }

    /// Whether device `n`, which was as in `was` and has `now`, noted to be at this
    /// version for nothing but its saves: it had the same already, and somebody else
    /// made that version and something newer since. They may as well have got there
    /// from here, so this doesn't say what the saves here are. What it was at before
    /// still counts.
    fn is_alike(&self, n: usize, at: Option<&String>, was: &On, now: &Here) -> bool {
        let Some(id) = at.filter(|_| at != was.at.as_ref()) else { return false };
        let is_news = || self.on[n].line == was.line && was.here == *now && self.by.get(id) != Some(&n) && !self.newest.contains(id);
        was.alike.as_ref() == Some(id) || is_news()
    }

    /// Whether what was done is a reason for devices not to go on from each
    /// other's saves. `played`: the game wrote some there in this step.
    fn excuse(&mut self, done: &Done, played: bool) {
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
        let by_hand = matches!(done.act, Act::Play(_) | Act::Pick(_) | Act::Bring(_) | Act::Delete | Act::CardOut | Act::CardIn);
        let settles = !by_hand && !matches!(done.act, Act::Look | Act::Learn | Act::Offline | Act::Online | Act::Pause(_));
        let on = &self.on[done.who];
        let has_some = on.here != Here::Nothing || !on.waiting.is_empty() || played;
        let first = with_console && settles && has_some && self.devices[done.who].kind != Kind::Switch && !self.cloud.values().any(|v| is_console(&v.line));
        self.versions_apart |= first || matches!(done.act, Act::Turn(_, false));
        if let Act::Turn(_, on) = done.act {
            self.on[done.who].turned = Some(*on);
        }
    }

    /// The game wrote its saves, the user took them away or brought them back,
    /// or Steam did something with them.
    fn made_a_save(&mut self, world: &World, done: &Done, had: &mut Vec<(Here, Option<Node>)>) {
        let last = had.last().unwrap().1.clone();
        let now_at = on_what(&world.devices[done.who].now().state);
        self.deleted.extend(last.iter().filter(|_| *done.act == Act::Delete).cloned());
        if let Some(here) = &done.said.by_hand {
            let node = match done.act {
                Act::Bring(save) => Some(self.brought(done.who, looks(save))),
                _ => self.node(here, last.iter()).or(last.clone()),
            };
            had.push((here.clone(), node));
        }
        let nothing_new =
            done.said.played.as_ref().filter(|_| !done.picked()).and_then(|(save, at)| self.nothing_new(done.who, save, at, last.as_ref(), now_at.as_ref()));
        if let Some(node) = nothing_new {
            had.push((Here::One(contents(&node).to_string()), Some(node)));
        } else if let Some((save, at)) = &done.said.played {
            let mut was: Vec<Node> = match at {
                // What a sync brought is in the folder from before. This may
                // be a copy of something older, too.
                _ if done.picked() => self.on[done.who].played.iter().filter(|_| !self.from.contains_key(save)).cloned().collect(),
                // They were there as the game began, and what happens to them
                // while it is played is for who plays it.
                Here::Nothing if self.on[done.who].watched => last.iter().cloned().collect(),
                // Begun anew: it goes on from nothing, whatever was here
                // before that.
                Here::Nothing => vec![],
                Here::One(save) => vec![last.clone().filter(|n| contents(n) == save).unwrap_or_else(|| self.newest_of(save))],
                // What was being put there may be one that was made again.
                Here::Mix(saves) => saves.iter().map(|save| self.newest_of(save)).collect(),
            };
            // A program that watched all of it hasn't seen what the user put there in
            // the middle: to that this was played on what was there before.
            let on = &self.on[done.who];
            let is_noted = |node: &Node| on.at.as_ref().and_then(|at| self.versions.get(at)).is_some_and(|at| contents(at) == contents(node));
            let was_seen = |node: &Node| on.began.as_ref() == Some(node) || is_noted(node) || self.has_seen(done.who, node);
            let put_since = |node: &&Node| on.may_watch && !self.fell_back.contains(*node) && !was_seen(node);
            let put: Vec<(Node, Put)> = was.iter().filter(put_since).filter_map(|node| Some((node.clone(), self.by_hand.get(node)?.clone()))).collect();
            was.extend(put.iter().flat_map(|(_, put)| put.over.clone()));
            // Everybody can hear then which ones that were in the history, and
            // no more than that there were others.
            let there = |node: &Node| self.cloud.values().any(|v| !v.entry.is_side() && self.versions.get(&v.entry.id) == Some(node));
            let over: Vec<Node> = self.on[done.who].passed_over.iter().cloned().collect();
            let others: Vec<Node> = over.iter().filter(|node| !there(node)).cloned().collect();
            self.note(save, was.iter().cloned().chain(over));
            self.unseen.entry(save.clone()).or_default().extend(others.into_iter().chain(put.into_iter().map(|(node, _)| node)));
            let anew = *at == Here::Nothing && was.is_empty() && last.is_some();
            let is_part = matches!(at, Here::Mix(_));
            let on = &self.on[done.who];
            // What waits comes after that, and it may have forgotten since. What
            // is played on a part of its saves, or on a mix, nobody can say.
            let at = on.at.as_ref().or(on.was_at.as_ref().filter(|_| anew)).filter(|_| !is_part);
            let waits = on.waiting.keys().next_back().filter(|_| anew);
            let made =
                Made { at: at.into_iter().chain(waits).cloned().collect(), on: was, watched: false, anew, seen: false, slept: false, begun: on.begins_anew };
            // Of saves that are copied here it is known already.
            if !(done.picked() && self.made.contains_key(save)) {
                self.made.insert(save.clone(), made);
            }
            let on = &mut self.on[done.who];
            on.played = Some(save.clone());
            on.unsettled |= on.at.is_none() && (on.sees || on.may_watch || on.begins_anew);
            had.push((Here::One(looks(save).to_string()), Some(save.clone())));
        }
        match (&done.said.steam, &last) {
            (Some(Steam::Brought(save)), _) => {
                let theirs = self.newest_of_steam(done.who, save);
                // With what those were played on, as far as theirs weren't.
                let mine = last.iter().filter(|_| *done.act != Act::Sleep);
                let all = mine.flat_map(|mine| self.all_before(mine).into_iter().chain([mine.as_str()]));
                let gone: Vec<Node> = all.filter(|one| !self.goes_on(&theirs, one)).map(str::to_string).collect();
                self.put_back.extend(gone);
                self.on[done.who].last = Some(theirs);
            }
            // Ludonimbus doesn't know of that: only what it makes of these saves
            // from now on goes on from both.
            (Some(Steam::Asked(theirs)), Some(mine)) => {
                let theirs = self.newest_of(theirs);
                let node = self.again(save_of(mine), [mine.clone(), theirs.clone()]);
                self.unseen.entry(node.clone()).or_default().insert(theirs.clone());
                self.hidden.entry(node.clone()).or_default().insert(theirs);
                self.on[done.who].last = Some(node);
            }
            _ => {}
        }
    }

    /// What device `n` still has when its game wrote `save` over what was there
    /// (`at`, and `last` which that is), and nothing is new by that: that very
    /// thing, what the device is known to be at, or, when it is at no version, what
    /// was there as the game started. What it was at counts no more when a sync took
    /// it on from there meanwhile (`now_at`), nor when a program saw the game start with
    /// other saves: those were played on, to what these were once.
    fn nothing_new(&self, n: usize, save: &str, at: &Here, last: Option<&Node>, now_at: Option<&String>) -> Option<Node> {
        let on = &self.on[n];
        // Begun anew from nothing, it is new whatever it equals.
        if on.begins_anew && *at == Here::Nothing {
            return None;
        }
        let there = last.filter(|_| *at == Here::One(looks(save).to_string()));
        let is_back = on.watched && on.began.as_ref().is_some_and(|began| contents(began) != looks(save));
        let synced = on.at.as_ref().filter(|at| !is_back && now_at == Some(at)).and_then(|at| self.versions.get(at));
        let began = on.began.as_ref().filter(|_| on.sees && on.at.is_none());
        [there, synced, began].into_iter().flatten().find(|node| contents(node) == looks(save)).cloned()
    }

    /// Whether the Ludonimbus of device `n` knows this save: it brought it there,
    /// or made a version of it.
    fn has_seen(&self, n: usize, node: &str) -> bool {
        let on = &self.on[n];
        let is_it = |id: &String| self.versions.get(id).is_some_and(|of| of == node);
        let sent = self.cloud.values().filter(|v| v.entry.device_name == self.name(n)).map(|v| &v.entry.id);
        on.at.iter().chain(on.waiting.keys()).chain(sent).any(is_it)
    }

    /// The user of device `n` put the saves of `node` there by hand, in the place of
    /// `mine`.
    fn put(&self, n: usize, mine: &Node, node: &Node) -> Put {
        let on = &self.on[n];
        let had_it = |id: &&String| self.versions.get(*id).is_some_and(|of| on.had.iter().any(|had| contents(had) == contents(of)));
        Put {
            by: n,
            over: self.from[node].iter().filter(|from| contents(from) != contents(node)).cloned().collect(),
            before: self.known_before(mine).into_iter().chain([mine.as_str()]).map(str::to_string).collect(),
            heard: on.heard.clone(),
            had: on.heard.iter().filter(had_it).chain(&on.at).cloned().collect(),
            watched: on.may_watch,
        }
    }

    /// The user put these saves in the place of what device `n` had. They want
    /// them, also instead of newer ones. Nobody can tell that it wasn't the game
    /// that wrote them there, nor what was there before if no program had seen
    /// it. Then they are in the place of what that was put over. A program that
    /// watches the game takes newer ones that it hasn't heard of for played there.
    fn brought(&mut self, n: usize, save: &str) -> Node {
        let theirs = self.newest_of(save);
        let is_newer = |mine: &Node| self.goes_on(&theirs, mine);
        let is_new = |mine: &Node| self.on[n].watched && !self.has_heard(n, &theirs) && !self.has_seen(n, &theirs) && self.has_seen(n, mine);
        let node = match self.on[n].last.clone().filter(|mine| *mine != theirs && (!is_newer(mine) || is_new(mine))) {
            Some(mine) if is_newer(&mine) => {
                let node = self.again(save, [mine.clone(), theirs]);
                let put = self.put(n, &mine, &node);
                self.by_hand.insert(node.clone(), put);
                node
            }
            Some(mine) => {
                let is_seen = self.has_seen(n, &mine);
                let over = self.from.get(&mine).into_iter().flatten().filter(|from| !is_seen && contents(from) != contents(&mine));
                let over: Vec<Node> = over.cloned().collect();
                let falls_back = is_seen || over.iter().any(|seen| !self.is_hidden(&mine, seen) && *seen != theirs && !self.goes_on(&theirs, seen));
                let node = self.again(save, over.into_iter().chain([mine.clone(), theirs]).collect::<Vec<_>>());
                self.fell_back.extend(falls_back.then(|| node.clone()));
                let put = self.put(n, &mine, &node);
                self.by_hand.insert(node.clone(), put);
                let mut hidden = self.hidden.get(&mine).cloned().unwrap_or_default();
                hidden.extend((!is_seen).then_some(mine));
                self.hidden.insert(node.clone(), hidden);
                self.nobody_saw(&node);
                node
            }
            None => theirs,
        };
        self.on[n].last = Some(node.clone());
        node
    }

    /// What a save goes on from is certain when the game was watched from its
    /// start to its end, and Steam can't have put others there while the device
    /// slept ([`Self::may_have_come_asleep`]). A version that was made of it before
    /// that says it as well. Of a game Steam keeps nobody knows it otherwise. Of
    /// any other it is what the device remembers its saves to be, unless there was
    /// a reason to forget.
    fn what_was_seen(&mut self, world: &World, done: &Done, between: Option<&Done>, new: &[New]) {
        for d in between.into_iter().chain([done]) {
            let n = d.who;
            // What the game writes while its start or its end is noted can be
            // from before that or after.
            let at_the_edge = between.is_some_and(|b| b.who == done.who) && matches!(done.act, Act::Launch(_) | Act::Exit);
            if let Some((save, _)) = d.said.played.as_ref() {
                self.on[n].playing = Some(save.clone());
                self.on[n].at_the_edge = at_the_edge.then(|| save.clone());
                let at = on_what(&world.devices[n].now().state).and_then(|id| self.versions.get(&id));
                let steams = self.on[n].mode == Some(StoreMode::Backup);
                let watched = self.on[n].watched && !at_the_edge;
                // What is being restored isn't noted yet.
                let restoring = between.is_some() && done.who == n && done.said.restored.is_some();
                let known = watched || (!steams && !restoring && (!(self.on[n].forgot || self.on[n].came) || at == self.on[n].last.as_ref()));
                let seen = self.on[n].sees && !at_the_edge;
                if let Some(made) = self.made.get_mut(save) {
                    (made.watched, made.seen) = (watched, seen);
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
            self.on[n].slept |= *d.act == Act::Sleep && !d.said.idle;
            let steams = self.on[n].mode == Some(StoreMode::Backup);
            if let Some(made) = self.on[n].playing.as_ref().filter(|_| steams && self.on[n].slept).and_then(|node| self.made.get_mut(node)) {
                made.slept = true;
            }
            let asleep = steams && self.on[n].slept && ((*d.act == Act::Sleep && d.said.steam.is_some()) || self.may_have_come_asleep(n));
            let leaves = *d.act == Act::Exit || again || anew || d.said.ended || asleep;
            if leaves {
                let playing = self.on[n].playing.take().filter(|_| *d.act != Act::Exit || !undisturbed || asleep);
                if let Some(made) = playing.as_ref().and_then(|node| self.made.get_mut(node)) {
                    let in_the_way = made.watched && *d.act == Act::Exit && !asleep;
                    self.may_be_watched.extend(playing.clone().filter(|_| in_the_way));
                    (made.watched, made.seen) = (false, made.seen && !steams);
                }
                let lost = match anew {
                    true => self.on[n].last.clone(),
                    false => playing.filter(|_| steams),
                };
                // One that is made after the note was missed doesn't say it.
                let missed = |id: &str| (asleep || (d.said.unnoted && !undisturbed)) && new.iter().any(|v| v.id == id);
                if let Some(node) = lost.filter(|node| !self.versions.iter().any(|(id, v)| v == node && !missed(id))) {
                    self.nobody_saw(&node);
                }
            }
            if *d.act == Act::OldRelease && !d.said.idle {
                self.forgets_how(n);
            }
            // From now on Steam may change what is there. Nobody watched how this came.
            let to_steam = self.on[n].last.as_ref().filter(|_| *d.act == Act::ToBackup && !d.said.idle);
            let unwatched = to_steam.filter(|node| !self.made.get(*node).is_some_and(|made| made.watched) && !self.versions.values().any(|v| v == *node));
            if let Some(node) = unwatched.cloned() {
                self.nobody_saw(&node);
            }
            // Other saves were put here while it is played: what the game makes
            // of those it has loaded doesn't go on from them.
            let replaced = d.said.restored.is_some() || matches!(d.said.outcome, Some(Outcome::Pulled { .. }));
            match d.act {
                Act::Launch(_) => {
                    let on = &mut self.on[n];
                    on.may_watch = d.said.starts && matches!(world.devices[n].now().saves, Here::One(_));
                    on.watched = on.may_watch && undisturbed;
                    on.sees = d.said.starts && undisturbed;
                    (on.began, on.slept) = (on.last.clone(), false);
                    on.begins_anew |= d.said.begins_anew;
                    on.unsettled |= on.begins_anew;
                }
                _ if leaves || replaced => (self.on[n].watched, self.on[n].may_watch, self.on[n].sees) = (false, false, false),
                _ => {}
            }
            self.on[n].slept &= *d.act != Act::Exit;
        }
    }

    /// 1.1.1 wrote the record of device `n`, without what it doesn't know: how the saves
    /// here came to be, and what else there was. That they are others than those of the
    /// version the device is at is still there to see, but not that something was played
    /// since where they are just the same again (as on dev).
    fn forgets_how(&mut self, n: usize) {
        let on = &mut self.on[n];
        (on.heard, on.had, on.past, on.past_of) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new(), None);
        (on.forgot, on.began_anew, on.begins_anew) = (true, on.began_anew || on.begins_anew, false);
        if !on.was_at_one {
            on.open = None;
        }
        let Some(mine) = on.last.clone() else { return };
        let is_back = on.at.as_ref().and_then(|at| self.versions.get(at)).is_some_and(|at| contents(at) == contents(&mine));
        let is_seen = on.was_at_one && !is_back;
        if self.is_own(n, &mine) {
            self.met.insert(Met::OldRelease);
        }
        if self.versions.values().any(|node| *node == mine) {
            return;
        }
        if let Some(made) = self.made.get_mut(&mine) {
            (made.watched, made.seen, made.begun) = (false, made.seen && is_seen, made.begun && is_seen);
        }
        self.nobody_saw(&mine);
    }

    /// Notes when what was played on a device meets the saves it was played on
    /// in another version ([`Met`]).
    fn meets(&mut self, done: &Done, old: &BTreeMap<String, Version>) {
        if done.said.outcome.is_none() && done.said.asked.is_empty() {
            return;
        }
        let Some(mine) = &self.on[done.who].last.clone() else { return };
        let Some(made) = self.made.get(mine) else { return };
        let heads: Vec<&Version> = lines_in(old).into_iter().flat_map(|(all, heads)| heads.into_iter().map(move |h| all[h])).collect();
        let has_these = |v: &&Version| v.here == Here::One(contents(mine).to_string());
        let is_older = old.values().any(|v| !v.entry.is_side() && has_these(&v)) && !heads.iter().any(has_these);
        let is_own = self.is_own(done.who, mine);
        if self.on[done.who].at.is_none() && is_own && is_older {
            self.met.insert(if made.begun { Met::AnewAlike } else { Met::Alike });
        }
        if is_own && is_older && self.on[done.who].like_one.as_ref() == Some(mine) {
            self.met.insert(Met::LikeOneOfSeveral);
        }
        let is_like_one = self.is_open(done.who, mine) && heads.iter().any(has_these) && !heads.iter().all(has_these);
        self.on[done.who].like_one = self.on[done.who].like_one.take().filter(|like| like == mine).or(is_like_one.then(|| mine.clone()));
        let Some((at, was)) = made.at.last().and_then(|at| Some((at, contents(self.versions.get(at)?)))) else { return };
        let is_copy = |v: &&&Version| v.entry.id != *at && v.here == Here::One(was.to_string());
        let copies: Vec<&str> = heads.iter().filter(is_copy).map(|v| v.entry.id.as_str()).collect();
        if copies.is_empty() {
            return;
        }
        let gave_up = |id: &&str| {
            let over = self.versions.get(*id).map(|copy| self.all_before(copy)).unwrap_or_default();
            self.comes_to(mine, |node| contents(node) != was && over.contains(node), |node, _| contents(node) != was)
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
            // they went back to it, what they had is an old version now. It
            // is no more than that where the newest was played on it.
            Some(node) => {
                let last = last.filter(|last| *last != node && !self.can_know(&node, last));
                let (newer, other): (Vec<Node>, Vec<Node>) = last.into_iter().partition(|last| self.goes_on(last, &node));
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
                let which = done.said.restored_id.as_ref().and_then(|id| self.versions.get(id)).map_or(save.as_str(), |node| save_of(node)).to_string();
                let node = self.again(&which, all.iter().cloned());
                // Of the versions there are it says that the user saw the
                // newest and the one they were at, and what those have in them.
                let newest: BTreeSet<Node> = self.lines().iter().flat_map(|(all, heads)| heads.iter().map(|&h| self.save_in(all[h]).to_string())).collect();
                let was_there = last.filter(|last| self.history.contains_key(last));
                let said = |one: &Node| newest.contains(one) || was_there.as_ref() == Some(one) || contents(one) == save;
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
        let Some((save, mut node)) = done.said.restored.as_ref().zip(last).filter(|(save, node)| contents(node) == *save) else { return };
        let is_made = new.iter().any(|v| v.by == Some(done.who) && self.versions.get(&v.id) == Some(&node));
        if is_made {
            let over: Vec<Node> = self.on[done.who].passed_over.iter().filter(|over| self.history.contains_key(*over)).cloned().collect();
            self.note(&node, over);
            // The newest it was, and a version of it says now that they went
            // back to it: from what was here before, not from what the game made
            // of it since.
            let before = had.iter().position(|(_, had)| had.as_ref() == Some(&node)).unwrap_or(had.len());
            let was = had[..before].last().and_then(|(_, was)| was.clone()).filter(|was| *was != node && !self.goes_on(&node, was));
            if let Some(was) = was {
                node = self.goes_with(done.who, &node, &was, !self.history.contains_key(&was), new);
                self.on[done.who].last = Some(node.clone());
            }
        }
        if done.said.outcome.is_none() && !is_made {
            let at = on_what(&world.devices[done.who].now().state).and_then(|id| self.versions.get(&id).cloned());
            if let Some(at) = at.filter(|at| contents(at) == save) {
                self.on[done.who].last = Some(at);
                self.never_was(&node);
            } else {
                // It is here, and nothing says why.
                let over = self.from.get(&node).into_iter().flatten().filter(|from| contents(from) != save).cloned().collect::<Vec<_>>();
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
                let entry = manifest.summary();
                let (device, count) = entry.own();
                self.numbers.insert(id.to_string(), (device.to_string(), count));
                let waiting = self.on.iter().flat_map(|on| on.waiting.keys()).filter(|waits| *waits != id);
                self.waited.insert(id.to_string(), waiting.cloned().collect());
                Version { line: line.to_string(), here, entry, broken: true, manifest }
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
            if let Some(node) = self.node(here, known.iter().flatten()) {
                self.versions.insert(id.clone(), node);
            }
            let Some(n) = *by else { continue };
            self.by.insert(id.clone(), n);
            let on = &self.on[n];
            self.after.insert(id.clone(), on.gave_up.clone());
            let has_these = |at: &&String| self.versions.get(id).is_some_and(|node| self.versions.get(*at) == Some(node));
            if let Some(at) = on.at.as_ref().filter(has_these).cloned() {
                self.copy_of.insert(id.clone(), at);
            }
            if on.own {
                self.own.insert(id.clone());
            }
            // To a program they are new when the cloud has none like them.
            let was_there = |node: &Node| self.cloud.values().any(|v| !v.entry.is_side() && v.here == Here::One(contents(node).to_string()));
            if let Some(node) = self.versions.get(id).filter(|node| !was_there(node)) {
                self.fell_back.remove(node);
            }
        }
        let old = std::mem::replace(&mut self.cloud, cloud);
        for (id, n) in came {
            if let Some(node) = self.is_taken_for_played(&id, &old) {
                self.by_hand.remove(&node);
                self.taken_for_played.insert(id.clone());
            }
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
            let by = self.devices.iter().position(|w| w.name == new.entry.device_name);
            let same = |id: &str| self.goes_on_from_the_same(node, id) || by.is_some_and(|n| self.goes_on_for_all_there_is(n, node, id));
            let gone = gone.iter().filter(|v| v.line == new.line).filter_map(|v| Some((&v.entry.id, self.versions.get(&v.entry.id)?)));
            let gone = gone.filter(|(id, _)| !self.goes_over(node, id) && same(id));
            over.extend(gone.map(|(_, other)| (node.clone(), other.clone())));
        }
        over.into_iter().for_each(|(node, other)| self.note(&node, [other]));
    }

    /// Device `n` uploaded this version. Of a game Steam keeps, what the save
    /// goes on from is known by what is in it: when a version with that is in
    /// the cloud, or this device has made one. Of a save that Steam brought
    /// from another device it isn't known at all, as long as that one hasn't
    /// uploaded it. Of any other game a device can't know that what it played
    /// on goes on from a version somebody else made of its files. Nor can it of
    /// a copy for which a user may have given up what it uploads.
    fn came_to_the_cloud(&mut self, old: &BTreeMap<String, Version>, id: &str, n: usize) {
        let Some(node) = self.versions.get(id).filter(|node| save_of(node) == *node).cloned() else { return };
        let is_of = |v: &Version, from: &Node| self.versions.get(&v.entry.id) == Some(from) && self.may_be_given_up(n, &v.entry.id);
        let untold: Vec<Node> = self.from.get(&node).into_iter().flatten().filter(|from| old.values().any(|v| is_of(v, from))).cloned().collect();
        self.unseen.entry(node.clone()).or_default().extend(untold);
        let Some(line) = self.cloud.values().find(|v| v.entry.id == id).map(|v| v.line.clone()) else { return };
        let was_there = |save: &str| old.values().any(|v| v.line == line && !v.entry.is_side() && v.here == Here::One(save.to_string()));
        let brought = !self.devices[n].name.to_lowercase().starts_with(&node[..1]);
        let waits = |id: &String| self.on.iter().any(|on| on.waiting.contains_key(id));
        let is_first = !self.versions.iter().any(|(other, what)| other != id && *what == node && !waits(other));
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
        let unseen: Vec<Node> = from.filter(|from| brought || !(was_there(contents(from)) || mine(contents(from)))).cloned().collect();
        self.unseen.entry(node).or_default().extend(unseen);
    }

    /// The user of device `n` saw both and went on with `one`: it goes on from
    /// the `other` now. An older one that they had is made again. What the
    /// device made of it in this step is that. `cut_short`: before that was
    /// done, or right after.
    fn goes_with(&mut self, n: usize, one: &Node, other: &Node, cut_short: bool, new: &[New]) -> Node {
        let is_it = |v: &&New| v.by == Some(n) && v.here == Here::One(contents(one).to_string());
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
                true => self.node(here, &self.on[n].page),
                false => self.node(here, chosen.chain(had.iter().rev().filter_map(|(_, node)| node.as_ref()))),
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
            // In a line it comes back to, somebody can have chosen the opposite since
            // it left: what others put there doesn't tell.
            let line = self.line_of(shown);
            let said = self.on[n].answered.get(&(contents(&mine).to_string(), shown.clone()));
            let was_there = |id: &String| self.on[n].went_from.get(&line).is_some_and(|there| there.contains(id));
            let came_since = |v: &Version| v.line == line && self.by.get(&v.entry.id) != Some(&n) && !was_there(&v.entry.id);
            let may_differ = |at: &String| *at != line && self.cloud.values().any(came_since);
            if said.is_some_and(|at| !may_differ(at)) && !before {
                return wrong(Rule::Choice, format!("{name} chose {mine} over {theirs}, and is asked about them again"));
            }
            self.on[n].began_anew |= self.on[n].begins_anew && came.is_none() && took.is_some();
            // Cut short, it may have come to nothing. Then they are asked again. But
            // where a part of theirs is there by now, or a part of what they had is gone
            // for it, they gave up what they had, and no other device hears of that yet.
            if came.is_none() && took.is_some_and(|side| !self.is_done(world, n, side, (&mine, &theirs), new)) {
                let was_whole = matches!(here, Here::One(_));
                let half = matches!(&world.devices[n].now().saves, Here::Mix(saves) if was_whole || saves.contains(contents(&theirs)));
                if half && *took == Some(Side::Cloud) {
                    self.goes_with(n, &theirs, &mine, true, new);
                    self.on[n].passed_over.insert(mine);
                }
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
            // A page was looked at when it was made, and what the game wrote in
            // between can have come out like the cloud's.
            if contents(&mine) == contents(&theirs) && !before && had.len() == 1 {
                return wrong(Rule::Question, format!("{name} is asked to choose between {mine} and {theirs}, which are the same"));
            }
            if let Some((newer, older)) = self.one_way(n, &mine, at.as_ref(), shown).filter(|both| !self.may_ask(n, shown, *both, *both.0 == mine) && !before) {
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
                    // Copied by hand, it may be in a version that nobody here
                    // has heard of.
                    let is_known = |id: &String| self.on[n].waiting.contains_key(id) || self.cloud.values().any(|v| v.entry.id == *id);
                    let of_mine = self.versions.iter().filter(|(id, node)| **node == mine && is_known(id));
                    of_mine.map(|(id, _)| (contents(&theirs).to_string(), id.clone())).collect()
                }
                Some(Side::Own) => vec![(contents(&mine).to_string(), shown.clone())],
                None => Vec::new(),
            };
            self.on[n].answered.extend(gave_up.into_iter().map(|said| (said, line.clone())));
            self.on[n].begins_anew &= took.is_none() || nothing || cut_short;
            if took.is_some() && !nothing && !cut_short {
                self.on[n].settled.insert(mine.clone());
            }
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
                    let made = new.iter().any(|v| v.by == Some(n) && v.here == Here::One(contents(&theirs).to_string()));
                    let as_shown = theirs.clone();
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
                                heads.filter_map(|v| self.versions.get(&v.entry.id)).filter(|node| contents(node) == contents(&mine)).cloned().collect();
                            let over = copies.iter().filter(|copy| **copy != mine).chain([&mine]);
                            // Nobody else hears of what never was in the history.
                            let unheard = cut_short || !made || !self.history.keys().any(|node| contents(node) == contents(&mine));
                            over.fold(theirs.clone(), |theirs, other| self.goes_with(n, &theirs, other, unheard, new))
                        }
                    };
                    // The game may have written again since.
                    let written = had.len() > 1 && had.last().is_some_and(|(here, _)| *here == now);
                    let on_these = |node: &&Node| written && self.made.get(*node).is_some_and(|made| made.on.contains(&as_shown));
                    if let Some(later) = had.last().and_then(|(_, node)| node.as_ref()).filter(on_these) {
                        self.note(later, [theirs.clone()]);
                    }
                    // A start of the game brings what goes on from it, too.
                    let goes_further = |now: &Node| self.goes_on(now, &theirs) || (self.goes_on(now, &as_shown) && !self.goes_on(now, &mine));
                    let further = now.saves().iter().any(|save| goes_further(&self.newest_of(save)));
                    if now.saves() == [contents(&theirs)] {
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
    /// changed since they were the same, or only the cloud's, or that they never
    /// were the same: the game was begun anew, with its saves gone or left in the
    /// cloud. That nobody can tell is always so. A device that forgot what its saves
    /// go on from says what it remembers, and none can know what it never saw
    /// ([`Self::can_know`]).
    fn look_at_what_it_says(&self, n: usize, here: &Here, mine: Option<&Node>, shown: &str, says: Option<WhoChanged>) -> Result<(), Wrong> {
        let (name, Some(theirs)) = (self.name(n), self.versions.get(shown)) else { return Ok(()) };
        let ways = |mine: &Node| [(mine.clone(), theirs.clone()), (theirs.clone(), mine.clone())];
        // Or it sees that theirs was played on from the same saves.
        let on = |id: &String| self.cloud.values().find(|v| v.entry.id == *id).and_then(|v| v.entry.parent.clone());
        let is_on_these = |older: &str| {
            std::iter::successors(on(&shown.to_string()), on).any(|id| self.versions.get(&id).is_some_and(|node| contents(node) == contents(older)))
        };
        let is_known = |newer: &str, older: &str| self.is_known_there(n, newer, older) || is_on_these(older);
        let can_know = |newer: &str, older: &str| self.can_know(newer, older) && (newer != theirs || is_known(newer, older));
        let one_way = mine.and_then(|mine| ways(mine).into_iter().find(|(newer, older)| can_know(newer, older) && self.played_on(newer, older)));
        let elsewhere = |mine: &Node| {
            let others = self.cloud.values().filter(|v| v.entry.device_name != name);
            others.filter_map(|v| self.versions.get(&v.entry.id)).any(|node| contents(node) == contents(mine) || self.goes_on(node, mine))
        };
        let made_here = |mine: &&Node| name.to_lowercase().starts_with(&mine[..1]) && save_of(mine) == *mine;
        // The saves there were gone, and what it has was played from nothing since (the plan
        // for #398, rule 9).
        let was_gone = |mine: &Node| {
            let all = self.all_before(mine).into_iter().map(str::to_string).chain([mine.clone()]);
            all.filter(|node| made_here(&node)).any(|node| self.made.get(&node).is_some_and(|made| made.anew))
        };
        match says {
            Some(WhoChanged::Both) if *here == Here::Nothing => {
                wrong(Rule::Question, format!("{name} has no saves, and is told that both sides changed: there and in the cloud's {theirs}"))
            }
            Some(WhoChanged::Both) if self.on[n].begins_anew => {
                wrong(Rule::Question, format!("{name} is told that both sides changed, and began anew here: they never were the same"))
            }
            Some(WhoChanged::Both) => match one_way.filter(|_| !(self.on[n].forgot || self.on[n].came)) {
                Some((newer, older)) => wrong(Rule::Question, format!("{name} is told that both sides changed, and {newer} goes on from {older}")),
                None => Ok(()),
            },
            // That another device has the same says nothing of what was played here.
            Some(WhoChanged::Cloud) => match mine.filter(made_here).filter(|mine| self.is_own(n, mine) || !elsewhere(mine)) {
                Some(mine) => wrong(Rule::Question, format!("{name} is told that nothing is new there, and {mine} is, about which nobody has chosen")),
                None => Ok(()),
            },
            Some(WhoChanged::Anew)
                if !self.on[n].begins_anew && !self.on[n].began_anew && !mine.is_some_and(|mine| was_gone(mine) || self.is_unclear(n, mine)) =>
            {
                wrong(Rule::Question, format!("{name} is told that they began anew once the saves there were gone, and they didn't"))
            }
            Some(WhoChanged::Anew | WhoChanged::Unknown) | None => Ok(()),
        }
    }

    /// A device is back on a line it left, and puts what it has over what its
    /// user gave up for that on another one, and what that went on from.
    fn came_back(&mut self, new: &[New]) {
        for (id, n) in new.iter().filter_map(|v| Some((&v.id, v.by?))) {
            let Some(node) = self.versions.get(id).cloned() else { continue };
            let Some(line) = self.cloud.values().find(|v| v.entry.id == *id && !v.entry.is_side()).map(|v| &v.line) else { continue };
            let there = self.cloud.values().filter(|v| v.line == *line && !v.entry.is_side()).filter_map(|v| self.versions.get(&v.entry.id));
            let gave_up = |other: &Node| self.on[n].gave_up.iter().any(|gone| self.goes_on(gone, other));
            let over: Vec<Node> = there.filter(|other| gave_up(other) && !self.goes_on(&node, other)).cloned().collect();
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
                let is_here = world.devices[n].now().saves == Here::One(contents(theirs).to_string());
                is_here || (self.versions.keys().any(is_mine) && !newest && !self.on[n].waiting.keys().any(is_mine))
            }
            Side::Own => new.iter().any(|v| v.by == Some(n) && v.here == Here::One(contents(mine).to_string())),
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
        syncs || Self::only_uploads(act) || matches!(act, Act::Sleep | Act::Offline | Act::Online | Act::Pause(_))
    }

    /// The saves on device `n` were the first and are the second.
    fn moved(&mut self, n: usize, (was, last): &(Here, Option<Node>), now: &Here, done: &Done, quiet: bool) -> Result<(), Wrong> {
        if was == now || *was == Here::Nothing || quiet {
            return Ok(());
        }
        let name = self.name(n).to_string();
        let mine: Vec<Node> = self.node(was, last.iter()).map_or_else(|| was.saves(), |node| vec![node]);
        match now {
            Here::Nothing => return wrong(Rule::Replaced, format!("{name} had {was} and has nothing")),
            // Only a program that ended leaves things half done.
            Here::Mix(_) if matches!(was, Here::One(_)) && !done.said.ended => {
                return wrong(Rule::Torn, format!("{name} had {was} and has {now}"));
            }
            Here::One(save) if matches!(was, Here::One(_)) => {
                // The user went back to it: restored it, or chose it over this,
                // or over what they had chosen over this right before. A start of
                // the game brings what goes on from that, too.
                let mut back = done.who == n && done.said.restored.as_deref() == Some(save);
                let mut chosen = vec![was.clone()];
                for a in done.said.asked.iter().filter(|a| done.who == n && a.took == Some(Side::Cloud)) {
                    let Some(theirs) = self.versions.get(&a.shown).filter(|_| chosen.contains(&a.mine)) else { continue };
                    back |= contents(theirs) == save || self.goes_on(&self.newest_of(save), theirs);
                    chosen.push(Here::One(contents(theirs).to_string()));
                }
                let goes_on = |s: &str, of: &str| self.may_replace(n, s, of) || self.as_it_synced(n, of).is_some_and(|at| self.goes_on(s, at));
                let newer = |of: &str| self.from.keys().chain([save]).filter(|k| contents(k) == save).any(|s| goes_on(s, of));
                if let Some(mine) = mine.iter().find(|m| !back && !newer(m)) {
                    let rule = self.broken(&self.on[n].at, &[save], Rule::Replaced);
                    return wrong(rule, format!("{name} had {mine} and has {now}, which doesn't go on from it"));
                }
                // Whatever else has the same contents, unless that says that it has a version
                // of these in it.
                if let Some(mine) = mine.iter().find(|m| !back && self.is_to_say(n, m) && !self.has_one_of(n, save, m)) {
                    return wrong(Rule::Replaced, format!("{name} had {mine}, was asked about it and didn't say, and has {now} now"));
                }
            }
            _ => {}
        }
        // Who restores a save is told that the one they have is kept. That one,
        // not something they made of it: they may want it back. A version with these
        // saves may have been there still when it looked.
        let restored = done.who == n && done.said.restored.is_some() && matches!(was, Here::One(_));
        let was_there = |node: &Node| self.went.iter().any(|v| v.here == Here::One(contents(node).to_string()));
        let kept = |node: &Node| if restored { self.is_there(contents(node)) } else { self.is_kept(node) || was_there(node) };
        match mine.iter().find(|m| !now.saves().contains(&contents(m).to_string()) && !kept(m)) {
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
        let is = |node: &str, id: &str| self.versions.get(id).is_some_and(|n| contents(n) == contents(node));
        for node in ids.filter_map(|id| self.versions.get(id)).collect::<BTreeSet<_>>() {
            let beside = || old.values().filter(|v| self.versions.get(&v.entry.id) == Some(node)).all(|v| v.entry.is_side());
            let is_of_deleted = || self.deleted.iter().any(|gone| gone == node || self.goes_on(gone, node));
            let for_older = || is_of_deleted() || self.on.iter().any(|on| on.gave_up.contains(node));
            let given_up = self.went_back.contains(node) || self.put_back.contains(node) || (for_older() && beside());
            if !self.is_kept(node) && !has(node) && !given_up {
                let lines = self.lines();
                let newest: Vec<&str> = lines.iter().flat_map(|(all, heads)| heads.iter().map(|&h| self.save_in(all[h]))).collect();
                let gone = were.iter().copied().filter(|id| is(node, id));
                return wrong(self.broken(gone, &newest, Rule::Lost), format!("{node} was in the cloud or waited for it, and is nowhere"));
            }
        }
        let waits = |node: &str| self.on.iter().flat_map(|on| on.waiting.keys()).filter_map(|id| self.versions.get(id)).any(|n| n == node);
        for (all, heads) in self.lines() {
            let node = |n: usize| self.save_in(all[n]);
            let again = |n: usize, m: usize| (0..all.len()).any(|k| contents(node(k)) == contents(node(n)) && self.goes_on(node(k), node(m)));
            let by = |n: usize| &all[n].entry.device_name;
            // Or one waited while its game was added again, and came to another line
            // than it was made for: what it says it went on from isn't there.
            let is_new_here = |m: usize| all[m].entry.parent.as_ref().is_none_or(|on| all.iter().all(|v| v.entry.id != *on));
            let unsure = |n: usize, m: usize| {
                let maker = self.devices.iter().position(|w| w.name == *by(m));
                maker.is_some_and(|maker| self.may_be_given_up(maker, &all[n].entry.id) || (self.on[maker].forgot && is_new_here(m)))
            };
            let says_so = |m: usize, n: usize| {
                let (device, count) = all[n].entry.own();
                all[m].entry.vv.get(device) >= count
            };
            // Steam brought it to another device after it had been let go: nothing says any
            // more which saves that version had.
            let is_back = |n: usize| {
                let has_these = |of: &Node| contents(of) == contents(node(n));
                let is_anothers = self.maker(node(n)).is_some_and(|maker| self.name(maker) != by(n));
                is_anothers && all[n].entry.parent.is_none() && self.versions.iter().any(|(id, of)| has_these(of) && all.iter().all(|v| v.entry.id != *id))
            };
            // It was brought by hand to a device at no version, which made one of its own of
            // it: what goes on from the other says nothing of that.
            let is_copy = |n: usize, m: usize| {
                let on_other = |k: usize| k != n && by(k) != by(n) && contents(node(k)) == contents(node(n)) && says_so(m, k);
                let is_anothers = self.maker(node(n)).is_some_and(|maker| self.name(maker) != by(n));
                is_anothers && all[n].entry.parent.is_none() && !says_so(m, n) && (0..all.len()).any(on_other)
            };
            // Another making of it doesn't stand in for it where that was made by
            // hand, and gone back from without a word about this one.
            let id = |n: usize| &all[n].entry.id;
            let over = |m: usize, n: usize| node(m) != node(n) && self.goes_over(node(m), id(n));
            let unsaid = |m: usize, n: usize| (0..all.len()).any(|k| over(k, m) && self.goes_on(node(k), node(n)) && !over(k, n));
            let stands_for = |m: usize, n: usize| contents(node(m)) != contents(node(n)) || !unsaid(m, n);
            for n in 0..all.len() {
                let newer = (0..all.len()).find(|&m| over(m, n) && stands_for(m, n));
                let counts = heads.iter().any(|&h| contents(node(h)) == contents(node(n)));
                let put_back = self.put_back.contains(node(n)) && (n + 1..all.len()).any(|m| by(m) == by(n));
                match newer {
                    None if !counts && !put_back && !(0..all.len()).any(|m| says_so(m, n) && self.goes_on_from_the_same(node(m), id(n))) => {
                        let over: Vec<&str> = heads.iter().map(|&h| node(h)).collect();
                        let gone =
                            all.iter().map(|v| &v.entry.id).filter(|id| is(node(n), id) && (were.contains(id) || !old.values().any(|v| v.entry.id == **id)));
                        let rule = self.broken(gone, &over, Rule::GoneOver);
                        return wrong(rule, format!("{} was gone over by {}, which doesn't go on from it", node(n), over.join(" and ")));
                    }
                    // What the user chose can be on its way. The same save
                    // can have been made again since. Whose that is may have
                    // to ask.
                    Some(m)
                        if heads.last() == Some(&n)
                            && !waits(node(m))
                            && self.can_know(node(m), node(n))
                            && !again(n, m)
                            && !unsure(n, m)
                            && !is_back(n)
                            && !is_copy(n, m) =>
                    {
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
    /// it come back there without a question. What was made while the device shared
    /// nothing with the console was made for its own line, also where it still notes
    /// the other one: it had no whole saves to go from that with.
    fn look_at_what_waited(&self, done: &Done, was: &On) -> Result<(), Wrong> {
        let Some(line) = was.line.as_ref().filter(|_| matches!(done.act, Act::Turn(..)) && done.said.outcome.is_some()) else { return Ok(()) };
        let is_its_own = |of: &str| matches!(done.act, Act::Turn(_, true)) && !is_console(of);
        let went = |id: &String| self.cloud.values().any(|v| v.entry.id == *id && (v.line == *line || is_its_own(&v.line)));
        match was.waiting.iter().find(|(id, _)| !went(id)) {
            Some((_, save)) => {
                wrong(Rule::Waits, format!("{} went to another line, and {save}, which waited, never got to the one before", self.name(done.who)))
            }
            None => Ok(()),
        }
    }

    /// A question nobody answered moves nothing in the record: what 1.1.1 reads there
    /// still says the version from before, unless this device made another one since, or that
    /// was one of its own, which went beside the history. And a game that synced goes to no
    /// other line unless the user says so.
    fn look_at_record(&mut self, world: &World, all: &[&Done]) -> Result<(), Wrong> {
        for (n, device) in world.devices.iter().enumerate() {
            let now = device.now();
            let file = device.here(|| std::fs::read(ludonimbus_core::paths::state_file()).unwrap_or_default());
            let file: serde_json::Value = serde_json::from_slice(&file).unwrap_or_default();
            let at = file["games"][&self.devices[n].key]["lastSyncedId"].as_str().map(str::to_string);
            let line = now.entry.as_ref().map(|game| ludonimbus_core::cloud::wanted_line(&now.config, game, Some(&now.state)));
            let was = std::mem::replace(&mut self.on[n].noted, (at.clone(), line.clone()));
            let by_user = |act: &Act| {
                matches!(act, Act::Turn(..) | Act::AddAgain | Act::Import | Act::Pick(_) | Act::KeepApart(_) | Act::Restore(_) | Act::ToBackup | Act::Bring(_))
            };
            let mine: Vec<&&Done> = all.iter().filter(|d| d.who == n).collect();
            if mine.is_empty() || mine.iter().any(|d| by_user(d.act)) {
                continue;
            }
            // What a user turned on or off on another device moves it as well, but never to
            // a line of its own.
            if line != was.1 {
                let own = ludonimbus_core::cloud::own_line_id(&now.config.device.id, &self.devices[n].key);
                if self.on[n].begun && was.1.is_some() && line.as_ref() == Some(&own) {
                    return wrong(Rule::Choice, format!("{} leaves the line it synced on for one of its own, by itself", self.name(n)));
                }
                continue;
            }
            // Who answers chooses, also where the program ends before it has done that.
            let answers = |act: &Act| matches!(act, Act::Launch(Some(_)) | Act::Sync(Some(_)) | Act::Answer(_));
            let is_asked = mine.iter().any(|d| matches!(d.said.outcome, Some(Outcome::Conflict { .. })) && !answers(d.act));
            let is_mine = |id: &String| self.by.get(id) == Some(&n);
            let is_beside = |id: &String| is_mine(id) && self.cloud.values().any(|v| v.entry.id == *id && v.entry.is_side());
            let may_be = at == was.0 || at.as_ref().is_some_and(is_mine) || was.0.as_ref().is_some_and(is_beside);
            if let (true, Some(before)) = (is_asked && !may_be, &was.0) {
                let name = |id: Option<&String>| id.map_or("none", |id| self.versions.get(id).map_or("another", String::as_str));
                let (before, now) = (name(Some(before)), name(at.as_ref()));
                return wrong(Rule::Choice, format!("{} is asked and says nothing, and was at {before} before that and is at {now} now", self.name(n)));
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
    /// the game was left with, whether it can know from here on what its saves
    /// go on from, and what it saw of the cloud (`old`: that before this step).
    fn remembers(&mut self, world: &World, done: &Done, was: &On, old: &BTreeMap<String, Version>) {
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
                self.kept.extend(made.map(|node| contents(node).to_string()));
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
        let at = on_what(&now.state).and_then(|id| self.versions.get(&id).cloned());
        let steams = self.on[n].mode == Some(StoreMode::Backup);
        // One that made a version is at that, whether it got to note it or not.
        let replaced = self.on[n].here != was.here || !now.beside.is_empty();
        let left = matches!(done.act, Act::Turn(..));
        let cut_short = (done.said.ended || done.said.error.is_some()) && (replaced || left || !was.synced);
        let unsure = cut_short || done.added() || matches!(done.act, Act::CardIn | Act::Pick(_) | Act::Bring(_));
        let is_done = matches!(done.said.outcome, Some(Outcome::UpToDate | Outcome::Pulled { .. } | Outcome::Uploaded { .. }));
        let in_step = !unsure && is_done && at.is_some() && at == self.on[n].last;
        if steams || unsure {
            self.on[n].forgot = true;
        } else if in_step {
            (self.on[n].forgot, self.on[n].came) = (false, false);
        }
        let on = &self.on[n];
        let took = done.said.asked.iter().filter(|asked| asked.took == Some(Side::Cloud)).filter_map(|asked| self.versions.get(&asked.shown));
        let is_here = |node: &Node| on.here == Here::One(contents(node).to_string());
        if matches!(done.said.outcome, Some(Outcome::Pulled { .. })) || took.chain(&done.said.restored).any(is_here) {
            self.on[n].past.clear();
        }
        let on = &self.on[n];
        let made_here = |id: &&String| on.waiting.contains_key(*id) || self.cloud.values().any(|v| v.entry.id == **id && v.entry.device_name == self.name(n));
        let is_played = |id: &&String| self.versions.get(*id) == on.played.as_ref() && on.past_of.as_ref() != Some(*id);
        if let Some(id) = on.at.clone().filter(|id| is_played(&id) && made_here(&id)) {
            self.on[n].past = self.on[n].heard.iter().cloned().chain([id.clone()]).collect();
            self.on[n].past_of = Some(id);
        }
        if !unsure && at.is_some() {
            let uploads = *done.act == Act::Checkpoint && self.on[n].at != was.at;
            self.looked(world, done, at.as_ref().filter(|_| is_done || uploads), old);
        }
    }

    /// The device may have read what the cloud has while nothing here was new,
    /// whether it took what is newer or not: in a sync or as it uploads while the
    /// game is played (`at` this save then), when its page was made, and when a
    /// game started whose saves Steam keeps.
    fn looked(&mut self, world: &World, done: &Done, at: Option<&Node>, old: &BTreeMap<String, Version>) {
        let on = &self.on[done.who];
        let (steams, has_some) = (on.mode == Some(StoreMode::Backup), on.here != Here::Nothing);
        let is_there = |node: &&Node| at == Some(*node) || (has_some && self.history.keys().any(|there| contents(there) == contents(node)));
        let Some(mine) = on.last.as_ref().filter(is_there).filter(|_| on.waiting.is_empty()) else { return };
        let page = done.said.page.as_ref().is_some_and(|page| !matches!(page.status, Status::Offline | Status::Error | Status::NoCloud));
        let starts = steams && done.said.starts && !world.devices[done.who].is_offline();
        if at.is_some() || page || starts || matches!(done.said.outcome, Some(Outcome::Skipped { .. })) {
            // Wherever these came from, it knows them as the version it is at now.
            let these = [mine].into_iter().chain(at.filter(|at| contents(at) == contents(mine)));
            let of_these = these.flat_map(|node| self.all_of(node, |node, from| self.is_seen(node, from)).into_iter().chain([node.as_str()]));
            let had: BTreeSet<Node> = of_these.map(str::to_string).collect();
            // What another device put there in the same step isn't heard of yet.
            let was_there = |(path, v): &(&String, &Version)| old.contains_key(*path) || v.entry.device_name == self.name(done.who);
            let there: Vec<String> = self.cloud.iter().filter(was_there).map(|(_, v)| v.entry.id.clone()).collect();
            self.on[done.who].heard.extend(there);
            self.on[done.who].had = had;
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
            newest.find(|node| contents(node) != contents(mine) && self.goes_on(node, mine))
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
        let may_ask = |both: (&Node, &Node)| page.head.as_ref().is_some_and(|h| self.may_ask(n, &h.id, both, Some(both.0) == mine));
        if let Some(who) = &page.older_app {
            return says(format!("{who} has an older Ludonimbus, and they all have the same"));
        }
        match (page.status, mine, shown) {
            (Status::Conflict, ..) if on.mode == Some(StoreMode::Backup) => {
                wrong(Rule::Choice, format!("{name} left the saves to Steam, and the page has a question about them"))
            }
            (Status::Synced, Some(mine), Some(shown)) if contents(mine) != contents(shown) => says(format!("it has {mine}")),
            (Status::Synced, None, _) => says(format!("it has {}", on.here)),
            (Status::Synced, ..) if page.pending == 0 && !on.waiting.keys().all(in_cloud) => {
                says("something waits that isn't in the cloud, and it doesn't say so".into())
            }
            (Status::CloudNewer | Status::LocalChanged, Some(mine), Some(shown)) if contents(mine) == contents(shown) => says("it has the same".into()),
            // Of a game Steam keeps, what was played and came out just like one of the
            // history isn't uploaded once more: it is no more than that one. So is what
            // was put back, unless the user went back to it from the one shown. What
            // they chose in Steam's own window nobody knows.
            (Status::CloudNewer, Some(mine), Some(shown))
                if on.mode == Some(StoreMode::Backup)
                    && (save_of(mine) == mine || self.hidden.contains_key(mine) || !self.goes_on(mine, shown))
                    && self.is_in_history(mine) =>
            {
                Ok(())
            }
            (Status::CloudNewer, Some(mine), Some(shown))
                if !self.goes_on(shown, mine) && !self.may_replace(n, shown, mine) && !self.as_it_synced(n, mine).is_some_and(|at| self.goes_on(shown, at)) =>
            {
                says(format!("it has {mine}, which that doesn't go on from"))
            }
            // Of a game Steam keeps it only says what isn't in the cloud yet:
            // there is no question here, whoever else has played. What is only
            // kept beside the history still has to come there.
            (Status::LocalChanged, Some(mine), Some(_)) if on.mode == Some(StoreMode::Backup) => {
                // What was let go before it was ever at that has no name there any more:
                // nothing says that what came after was played on these.
                let is_at_it = on.at.as_ref().and_then(|at| self.versions.get(at)).is_some_and(|at| contents(at) == contents(mine));
                let was_let_go = !is_at_it && !self.is_in_history(mine) && self.versions.values().any(|node| contents(node) == contents(mine));
                let has = |node: &Node| contents(node) == contents(mine) || (!was_let_go && self.can_know(node, mine));
                let there = self.cloud.values().filter(|v| !v.broken && !v.entry.is_side());
                match there.filter_map(|v| self.versions.get(&v.entry.id)).any(has) {
                    true => says(format!("it has {mine}, which is in the cloud")),
                    false => Ok(()),
                }
            }
            (Status::LocalChanged, Some(mine), Some(_))
                if !page.head.as_ref().is_some_and(|h| self.goes_over(mine, &h.id) || self.goes_on_from_the_same(mine, &h.id)) =>
            {
                let rule = self.broken(page.head.as_ref().map(|h| &h.id), &[mine], Rule::Page);
                wrong(rule, page_says(format!("it has {mine}, which doesn't go on from that")))
            }
            (Status::Conflict, Some(mine), Some(shown)) if contents(mine) == contents(shown) => {
                wrong(Rule::Question, format!("{name}'s page sets {mine} against {shown}, which are the same"))
            }
            (Status::Conflict, ..) => {
                let id = page.head.as_ref().map(|h| h.id.as_str()).unwrap_or_default();
                match mine.and_then(|mine| self.one_way(n, mine, on.at.as_ref(), id)).filter(|both| !may_ask(*both)) {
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
            let old = |left: &Node| on.mode == Some(StoreMode::Backup) && self.been_there.contains(contents(left));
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
            let passed_over = |node: &Node| on.mode == Some(StoreMode::Backup) && self.been_there.contains(contents(node));
            let has = |node: &&Node| on.here == Here::One(contents(node).to_string());
            if let Some(node) = on.last.as_ref().filter(has).filter(|node| !self.is_in_cloud(node) && !passed_over(node)) {
                return wrong(Rule::Stuck, format!("{} has {node}, which isn't in the cloud", self.name(n)));
            }
        }
        for n in (0..self.on.len()).filter(|_| !self.keep_apart) {
            let share = |m: usize| match self.versions_apart {
                true => self.devices[m].kind == self.devices[n].kind && [m, n].iter().any(|&n| self.on[n].here != Here::Nothing),
                false => self.devices[m].kind.saves() == self.devices[n].kind.saves(),
            };
            // One user wants to share them with the console, and the other doesn't.
            let differ = |m: usize| self.on[m].turned.zip(self.on[n].turned).is_some_and(|(one, other)| one != other);
            if let Some(other) = (0..n).find(|&m| share(m) && !differ(m) && lines[m] != lines[n]) {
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
