//! What happens in a small world, as data: who is in it and what they do, one
//! step after another. A story is written the way it is read, one line each:
//!
//! ```text
//! Looking changes nothing.
//! Ann: Switch sky
//! Bob: Eden sky-9
//!   Ann plays a1
//!   Ann exits
//!   Bob looks
//!   Bob launches; at put version: offline
//! ```
//!
//! A device's line says what it has the game in and the game's id there; of a
//! game installed through Steam it says `synced` when Ludonimbus syncs it, not
//! Steam's own cloud. A save is called by who made it and a number that grows
//! (`a1`, `b2`). One that came out just like another, file by file, has that one in
//! its name: `c5=a3` is what Cat played, and looks like `a3`. What goes wrong in a
//! step stands behind it, with the moment it happens at.

use anyhow::{anyhow, bail, ensure, Context, Result};
use std::collections::BTreeSet;
use std::fmt::{self, Display, Formatter};
use std::str::FromStr;

/// What a device has the game in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// The console itself: its player's saves have a line of their own.
    Switch,
    Eden,
    Ryujinx,
    /// Installed on a PC, from no store.
    Pc,
    /// The game's old edition in an emulator there is no rule for.
    Snes9x,
    /// Installed through Steam, whose own cloud keeps the saves until the user
    /// lets Ludonimbus ([`Act::ToSync`]).
    Steam,
    /// Installed on a PC, from a store that Steam's own cloud knows nothing of. It keeps
    /// the very files the one from Steam does.
    Epic,
}

impl Kind {
    pub const ALL: [Kind; 7] = [Kind::Switch, Kind::Eden, Kind::Ryujinx, Kind::Pc, Kind::Snes9x, Kind::Steam, Kind::Epic];

    /// Who can go on from whose saves: the kinds with the same answer.
    pub fn saves(self) -> &'static str {
        match self {
            Kind::Switch | Kind::Eden | Kind::Ryujinx => "Switch",
            Kind::Pc => "PC",
            Kind::Snes9x => "SNES",
            Kind::Steam | Kind::Epic => "Steam",
        }
    }
}

/// What the devices are called, one after another.
pub const NAMES: [&str; 4] = ["Ann", "Bob", "Cat", "Dan"];

/// A device in a story.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Who {
    pub name: String,
    pub kind: Kind,
    /// The game's id there.
    pub key: String,
    /// A game installed through Steam: Ludonimbus syncs it from the start.
    pub synced: bool,
}

/// Which saves the user takes when asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Cloud,
    Own,
}

/// What somebody does, or a program of Ludonimbus does by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Act {
    /// The game is played: its saves are this one now.
    Play(String),
    /// The sync before playing. Asked which saves to go on from, the user
    /// says so, or doesn't play after all.
    Launch(Option<Side>),
    /// The sync after playing.
    Exit,
    /// 「立即同步」, and what the user answers.
    Sync(Option<Side>),
    /// The game's turn in 「全部同步」.
    SyncAll,
    /// What the background does every minute: the syncs that are owed, and
    /// what waits for the cloud.
    Background,
    /// The background reads the cards, every quarter of an hour.
    Learn,
    /// The game's page is opened.
    Look,
    /// The user chooses on the page that was opened last, between what it
    /// showed then: by now that may not be so any more.
    Answer(Side),
    /// The saves are kept by hand.
    Keep,
    /// The saves are uploaded while the game is played.
    Checkpoint,
    /// The device sleeps for an hour with the game open. Where Steam's own cloud
    /// keeps the saves, that brings what was played elsewhere until then, and the
    /// game goes on from it.
    Sleep,
    /// A version is restored: the one with this save.
    Restore(String),
    /// The user puts these saves in the place of what is here, by hand: from
    /// another device, or a copy of before. Ludonimbus isn't told.
    Bring(String),
    /// The save folder is deleted.
    Delete,
    /// The card or drive the saves are on is taken out, and put back.
    CardOut,
    CardIn,
    Offline,
    Online,
    /// The game is taken out of the library and added again.
    AddAgain,
    /// The same, but it is picked from the list of games in the cloud, and
    /// the cloud's saves are taken where nothing here is in their way.
    Import,
    /// A game installed through Steam: Ludonimbus syncs it from now on, or
    /// Steam's own cloud does.
    ToSync,
    ToBackup,
    /// The games of this device keep to themselves from now on, or not.
    KeepApart(bool),
    /// Syncing with another version of the game is turned on or off.
    Turn(Kind, bool),
    /// The game's saves are synced by themselves from now on, or not any more.
    ByItself(bool),
    /// Syncing is paused on this device, or goes on.
    Pause(bool),
    /// The user says on the game's page that its saves are in another folder.
    /// This one is there: played after the last that was played here, or a
    /// copy of one there was before.
    Pick(String),
    /// For a while Ludonimbus 1.1.1 is used, and it writes the record of what this
    /// device synced anew: with what it knows of, and nothing else.
    OldRelease,
    /// The user doesn't wait for the sync before playing any longer: the game
    /// starts while it is still under way.
    StopWaiting,
}

/// What happens at a moment of a step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    /// From here on, the cloud can't be reached for the rest of the step.
    Offline,
    /// It fails, once: a request for want of a connection, or a file.
    Fails,
    /// Another program has the file: nothing can be done with it, or with what
    /// is in it, for the rest of the step.
    Held,
    /// The cloud turns the request down, and waiting won't help.
    Refused,
    /// The program ends: it is killed, or the computer is turned off.
    Ends,
    /// Somebody does something first: another device, by its number, or the
    /// user on this one.
    Meanwhile(usize, Act),
}

/// The moments of a step a trouble can come at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum When {
    /// The one of this name after so many others of the same name
    /// ([`super::moments`]).
    Named(String, usize),
    /// One of those with this name. Which one is found by trying
    /// ([`super::known`]): how many there are before it changes easily.
    One(String),
    /// The one after so many others of the group. A walk chooses so; running
    /// it says which that is by name.
    Nth(Group, usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Group {
    /// What is asked of the cloud.
    Requests,
    /// The game's save files on this device.
    Saves,
    /// Ludonimbus's own files on this device.
    Files,
}

impl Group {
    pub const ALL: [Group; 3] = [Group::Requests, Group::Saves, Group::Files];

    fn name(self) -> &'static str {
        match self {
            Group::Requests => "request",
            Group::Saves => "save file",
            Group::Files => "own file",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// By the device with this number.
    Do { who: usize, act: Act, trouble: Option<(When, Trouble)> },
    /// So many days go by for everybody.
    Days(i64),
}

/// What makes no difference: told without it, or the other way round, a story
/// leaves everybody with the same ([`super::run`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Same {
    /// That somebody looks at a page, or a device reads the cards.
    Looks,
    /// Whether the game has one id on all devices that share its saves.
    Ids,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Story {
    /// It is told twice, to see that this makes no difference.
    pub same: Option<Same>,
    pub devices: Vec<Who>,
    /// Nobody has used the cloud before. Otherwise another game is in it.
    pub new_cloud: bool,
    /// Old versions are let go soon: only the newest stays, if nothing else
    /// needs an older one.
    pub tidy: bool,
    pub steps: Vec<Step>,
}

impl Story {
    /// All that is done, also in the middle of something else.
    pub fn acts(&self) -> impl Iterator<Item = &Act> {
        self.steps.iter().flat_map(|step| match step {
            Step::Do { act, trouble: Some((_, Trouble::Meanwhile(_, other))), .. } => vec![act, other],
            Step::Do { act, .. } => vec![act],
            Step::Days(_) => vec![],
        })
    }
}

impl Step {
    pub fn plain(who: usize, act: Act) -> Step {
        Step::Do { who, act, trouble: None }
    }

    pub fn who(&self) -> Option<usize> {
        match self {
            Step::Do { who, .. } => Some(*who),
            Step::Days(_) => None,
        }
    }
}

// ------------------------------------------------------------------ as text

impl Display for Kind {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl FromStr for Kind {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> Result<Kind> {
        Kind::ALL.into_iter().find(|k| k.to_string() == s).ok_or_else(|| anyhow!("no kind of device: {s:?}"))
    }
}

/// The acts that are always said in the same words.
const WORDS: [(&str, Act); 37] = [
    ("launches", Act::Launch(None)),
    ("launches, takes the cloud's", Act::Launch(Some(Side::Cloud))),
    ("launches, keeps its own", Act::Launch(Some(Side::Own))),
    ("exits", Act::Exit),
    ("syncs", Act::Sync(None)),
    ("syncs, takes the cloud's", Act::Sync(Some(Side::Cloud))),
    ("syncs, keeps its own", Act::Sync(Some(Side::Own))),
    ("syncs all", Act::SyncAll),
    ("works in the background", Act::Background),
    ("reads the cards", Act::Learn),
    ("looks", Act::Look),
    ("answers the page, takes the cloud's", Act::Answer(Side::Cloud)),
    ("answers the page, keeps its own", Act::Answer(Side::Own)),
    ("keeps its saves", Act::Keep),
    ("uploads while playing", Act::Checkpoint),
    ("sleeps", Act::Sleep),
    ("deletes its saves", Act::Delete),
    ("takes the card out", Act::CardOut),
    ("puts the card back", Act::CardIn),
    ("goes offline", Act::Offline),
    ("comes online", Act::Online),
    ("adds the game again", Act::AddAgain),
    ("adds the game from the cloud", Act::Import),
    ("goes to sync", Act::ToSync),
    ("goes to backup", Act::ToBackup),
    ("keeps games apart", Act::KeepApart(true)),
    ("lets games join", Act::KeepApart(false)),
    ("turns Switch on", Act::Turn(Kind::Switch, true)),
    ("turns Switch off", Act::Turn(Kind::Switch, false)),
    ("turns Ryujinx on", Act::Turn(Kind::Ryujinx, true)),
    ("turns Ryujinx off", Act::Turn(Kind::Ryujinx, false)),
    ("turns auto-sync on", Act::ByItself(true)),
    ("turns auto-sync off", Act::ByItself(false)),
    ("pauses auto-sync", Act::Pause(true)),
    ("resumes auto-sync", Act::Pause(false)),
    ("stops waiting", Act::StopWaiting),
    ("uses 1.1.1 for a while", Act::OldRelease),
];

impl Display for Act {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Act::Play(save) => write!(f, "plays {save}"),
            Act::Pick(save) => write!(f, "picks the folder with {save}"),
            Act::Restore(save) => write!(f, "restores {save}"),
            Act::Bring(save) => write!(f, "brings {save} by hand"),
            Act::Turn(kind, on) => write!(f, "turns {kind} {}", if *on { "on" } else { "off" }),
            act => f.write_str(WORDS.iter().find(|(_, a)| a == act).map_or("does something", |(words, _)| words)),
        }
    }
}

impl FromStr for Act {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> Result<Act> {
        if let Some((_, act)) = WORDS.iter().find(|(words, _)| *words == s) {
            return Ok(act.clone());
        }
        let words: Vec<&str> = s.split(' ').collect();
        match words[..] {
            ["plays", save] => Ok(Act::Play(save.to_string())),
            ["picks", "the", "folder", "with", save] => Ok(Act::Pick(save.to_string())),
            ["restores", save] => Ok(Act::Restore(save.to_string())),
            ["brings", save, "by", "hand"] => Ok(Act::Bring(save.to_string())),
            ["turns", kind, on @ ("on" | "off")] => Ok(Act::Turn(kind.parse()?, on == "on")),
            _ => bail!("nobody does this: {s:?}"),
        }
    }
}

impl Display for When {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            When::Named(name, 0) => f.write_str(name),
            When::Named(name, n) => write!(f, "{name} #{}", n + 1),
            When::One(name) => write!(f, "{name} #?"),
            When::Nth(group, n) => write!(f, "{} #{}", group.name(), n + 1),
        }
    }
}

impl FromStr for When {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> Result<When> {
        let (name, nth) = s.split_once(" #").unwrap_or((s, "1"));
        if nth == "?" {
            return Ok(When::One(name.to_string()));
        }
        let nth = nth.parse::<usize>()?.checked_sub(1).context("the first is #1")?;
        Ok(match Group::ALL.into_iter().find(|g| g.name() == name) {
            Some(group) => When::Nth(group, nth),
            None => When::Named(name.to_string(), nth),
        })
    }
}

/// How `step` reads in a story with `devices`.
pub fn told(step: &Step, devices: &[Who]) -> String {
    let name = |n: &usize| devices.get(*n).map_or("?", |w| &w.name);
    match step {
        Step::Days(days) => format!("{days} days pass"),
        Step::Do { who, act, trouble: None } => format!("{} {act}", name(who)),
        Step::Do { who, act, trouble: Some((when, trouble)) } => {
            let what = match trouble {
                Trouble::Offline => "offline".to_string(),
                Trouble::Fails => "fails".to_string(),
                Trouble::Held => "held".to_string(),
                Trouble::Refused => "refused".to_string(),
                Trouble::Ends => "the program ends".to_string(),
                Trouble::Meanwhile(other, act) => format!("{} {act}", name(other)),
            };
            format!("{} {act}; at {when}: {what}", name(who))
        }
    }
}

/// Reads [`told`].
pub fn step(s: &str, devices: &[Who]) -> Result<Step> {
    if let Some(days) = s.strip_suffix(" days pass") {
        return Ok(Step::Days(days.parse()?));
    }
    let done = |s: &str| -> Result<(usize, Act)> {
        let (name, act) = s.split_once(' ').with_context(|| format!("who does what: {s:?}"))?;
        let who = devices.iter().position(|w| w.name == name).with_context(|| format!("nobody is called {name}"))?;
        Ok((who, act.parse()?))
    };
    let Some((does, trouble)) = s.split_once("; at ") else {
        let (who, act) = done(s)?;
        return Ok(Step::plain(who, act));
    };
    let (who, act) = done(does)?;
    let (when, what) = trouble.split_once(": ").with_context(|| format!("what happens then: {s:?}"))?;
    let what = match what {
        "offline" => Trouble::Offline,
        "fails" => Trouble::Fails,
        "held" => Trouble::Held,
        "refused" => Trouble::Refused,
        "the program ends" => Trouble::Ends,
        other => done(other).map(|(who, act)| Trouble::Meanwhile(who, act))?,
    };
    Ok(Step::Do { who, act, trouble: Some((when.parse()?, what)) })
}

impl Display for Who {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {} {}{}", self.name, self.kind, self.key, if self.synced { SYNCED } else { "" })
    }
}

impl FromStr for Who {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> Result<Who> {
        let (name, what) = s.split_once(": ").with_context(|| format!("not a device: {s:?}"))?;
        let (kind, key) = what.split_once(' ').with_context(|| format!("a kind and an id: {s:?}"))?;
        let (key, synced) = key.strip_suffix(SYNCED).map_or((key, false), |key| (key, true));
        Ok(Who { name: name.to_string(), kind: kind.parse()?, key: key.to_string(), synced })
    }
}

impl Display for Story {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self.same {
            Some(Same::Looks) => writeln!(f, "{LOOKS}")?,
            Some(Same::Ids) => writeln!(f, "{IDS}")?,
            None => {}
        }
        if self.new_cloud {
            writeln!(f, "{NEW}")?;
        }
        if self.tidy {
            writeln!(f, "{TIDY}")?;
        }
        self.devices.iter().try_for_each(|who| writeln!(f, "{who}"))?;
        self.steps.iter().try_for_each(|step| writeln!(f, "  {}", told(step, &self.devices)))
    }
}

const LOOKS: &str = "Looking changes nothing.";
const IDS: &str = "The ids change nothing.";
const NEW: &str = "A new cloud.";
const TIDY: &str = "Old versions are let go soon.";
const SYNCED: &str = ", synced";

/// The parts of a file with an empty line between two, without its comments.
pub fn parts(text: &str) -> Vec<Vec<&str>> {
    let mut parts = vec![Vec::new()];
    for line in text.lines().filter(|line| !line.starts_with("//")) {
        match line.trim() {
            "" => parts.push(Vec::new()),
            _ => parts.last_mut().unwrap().push(line),
        }
    }
    parts.retain(|part| !part.is_empty());
    parts
}

/// Reads a story, one line after another.
pub fn read<'a>(lines: impl IntoIterator<Item = &'a str>) -> Result<Story> {
    let mut story = Story::default();
    for line in lines.into_iter().map(str::trim) {
        match line {
            LOOKS => story.same = Some(Same::Looks),
            IDS => story.same = Some(Same::Ids),
            NEW => story.new_cloud = true,
            TIDY => story.tidy = true,
            line if is_device(line) => story.devices.push(line.parse()?),
            line => story.steps.push(step(line, &story.devices)?),
        }
    }
    let mut played = BTreeSet::new();
    for save in story.acts().filter_map(|act| if let Act::Play(save) = act { Some(save) } else { None }) {
        ensure!(played.insert(save), "{save} was played already. One that comes out just like it has a name of its own, too: c5={save}");
    }
    Ok(story)
}

/// Whether a line of a story is a device's.
fn is_device(line: &str) -> bool {
    line.split_whitespace().next().is_some_and(|word| word.ends_with(':'))
}

/// Whether it is a step.
pub fn is_step(line: &str) -> bool {
    !is_device(line) && ![LOOKS, IDS, NEW, TIDY].contains(&line.trim())
}

#[test]
fn a_story_is_written_as_it_is_read() {
    let text = "\
Looking changes nothing.
A new cloud.
Old versions are let go soon.
Ann: Switch sky
Bob: Eden sky-9
Cat: Steam sky
Dan: Steam sky, synced
  Ann plays a1
  Ann exits; at put version: Bob launches
  Bob launches, takes the cloud's; at after put version #2: the program ends
  Bob syncs; at read index #?: fails
  Bob exits; at own file #3: held
  Cat restores a1; at request #13: refused
  Bob plays b2=a1
  Bob turns Eden off
  Bob picks the folder with b2
  40 days pass
  Bob puts the card back
";
    assert_eq!(read(text.lines()).unwrap().to_string(), text);
    for (words, act) in WORDS {
        assert_eq!((act.to_string().as_str(), words.parse::<Act>().unwrap()), (words, act));
    }
    assert!(read(["Ann: Pc sky", "Bob: Pc sky", "Ann plays a1", "Bob plays a1"]).is_err(), "whose is it?");
}
