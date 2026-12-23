//! The problems of syncing that are known and not solved yet (known.txt), and
//! how to look past them.
//!
//! A row has the number of its ticket, the rule that is broken, and the
//! shortest way to it. Some of its lines are marked: without the ones with a
//! `*` (a step that something happens in: without that), and with the ones
//! with a `+`, it goes right. So a row says what it takes, and that is what a
//! walk goes by: a story that breaks the same rule, and doesn't when it is
//! changed the way the row is, has the row's problem. It is told again like
//! that to see what else there is in it.

use super::rules::{Rule, Wrong};
use super::run::{run, Ran};
use super::story::{self, Act, Group, Kind, Step, Story, Trouble, When};
use anyhow::{bail, ensure, Context, Result};
use std::collections::BTreeSet;
use std::sync::OnceLock;

/// What makes the difference between going wrong and going right.
#[derive(Debug, Clone, PartialEq)]
enum Change {
    /// The cloud isn't new.
    UsedCloud,
    /// Old versions stay.
    KeepsOld,
    /// Every version of the game has an id of its own.
    OwnIds,
    /// Who has the game in the first has it in the second.
    Kind(Kind, Kind),
    /// Ludonimbus syncs the game where Steam's own cloud did.
    Synced,
    /// Nobody does this. Nobody is offline: nor for the rest of a step. Where
    /// devices don't find the saves they share, nobody looks before their
    /// first sync.
    Without(Act),
    /// Who does the first does the second instead.
    Instead(Act, Act),
    /// Another device does this right before the step that goes wrong.
    Before(Act),
    /// Nothing like this happens at a moment of this group.
    Calm(Group, Trouble),
}

#[derive(Debug, Clone)]
pub struct Row {
    /// Its ticket: `#364`.
    pub ticket: String,
    pub title: String,
    pub breaks: Rule,
    /// The way to it, and the same without what it takes.
    pub story: Story,
    pub right: Story,
    changes: Vec<Change>,
}

/// The rows of known.txt.
pub fn rows() -> &'static [Row] {
    static ROWS: OnceLock<Vec<Row>> = OnceLock::new();
    ROWS.get_or_init(|| {
        let rows = story::parts(include_str!("known.txt"));
        rows.iter().map(|row| read(row).with_context(|| format!("in known.txt, at {}", row[0])).unwrap()).collect()
    })
}

fn read(lines: &[&str]) -> Result<Row> {
    let [title, breaks, lines @ ..] = lines else { bail!("a row is a ticket with its title, the rule that is broken, and a story") };
    let (ticket, title) = title.split_once(' ').context("a ticket and its title")?;
    let breaks = breaks.strip_prefix("breaks: ").context("the second line says which rule is broken")?.parse()?;
    ensure!(ticket.starts_with('#'), "a row begins with the number of its ticket");
    let (mut wrong, mut right) = (Vec::new(), Vec::new());
    for line in lines {
        match line.split_at(1) {
            ("*", line) => {
                wrong.push(line);
                right.extend(line.split_once("; at ").map(|(step, _)| step));
            }
            ("+", line) => right.push(line),
            _ => [&mut wrong, &mut right].into_iter().for_each(|all| all.push(line)),
        }
    }
    let (story, right) = (one_of(story::read(wrong)?, breaks), story::read(right)?);
    let mut changes = Vec::new();
    if story.new_cloud && !right.new_cloud {
        changes.push(Change::UsedCloud);
    }
    if story.tidy && !right.tidy {
        changes.push(Change::KeepsOld);
    }
    for (was, is) in story.devices.iter().zip(&right.devices).filter(|(was, is)| was != is) {
        changes.push(match () {
            _ if was.kind != is.kind => Change::Kind(was.kind, is.kind),
            _ if was.key != is.key => Change::OwnIds,
            _ => Change::Synced,
        });
    }
    let mut steps = lines.iter().filter(|l| l.starts_with(['*', '+']) && story::is_step(&l[1..])).map(|l| l.split_at(1)).peekable();
    while let Some((mark, line)) = steps.next() {
        let step = |line: &str| story::step(line.trim(), &story.devices);
        changes.push(match (mark, step(line)?) {
            ("+", Step::Do { act, .. }) => Change::Before(act),
            (_, Step::Do { act, trouble: None, .. }) => match steps.next_if(|(mark, _)| *mark == "+") {
                Some((_, line)) => match step(line)? {
                    Step::Do { act: instead, .. } => Change::Instead(act, instead),
                    Step::Days(_) => bail!("who does that instead?"),
                },
                None => Change::Without(act),
            },
            (_, Step::Do { act, who, trouble: Some((_, trouble)) }) => {
                let ran = run(&story);
                let this = |step: &Step| match step {
                    Step::Do { act: a, who: w, trouble: Some((when, t)) } if (a, w, t) == (&act, &who, &trouble) => Some(when.clone()),
                    _ => None,
                };
                let found = ran.story.steps.iter().enumerate().find_map(|(n, step)| group(&ran, n, &this(step)?));
                Change::Calm(found.with_context(|| format!("it doesn't come to this:{line}"))?, trouble)
            }
            (_, Step::Days(_)) => bail!("days can't be marked"),
        });
    }
    ensure!(!changes.is_empty(), "what does it take? Mark a line");
    Ok(Row { ticket: ticket.into(), title: title.into(), breaks, story, right, changes })
}

/// The story with the moment that makes it break this rule, where it only says
/// what that is called ([`When::One`]); as it is when none does.
fn one_of(story: Story, breaks: Rule) -> Story {
    let open = story.steps.iter().enumerate().find_map(|(n, step)| match step {
        Step::Do { trouble: Some((When::One(name), _)), .. } => Some((n, name.clone())),
        _ => None,
    });
    let Some((at, name)) = open else { return story };
    let with = |when: When| {
        let mut story = story.clone();
        if let Step::Do { trouble: Some((one, _)), .. } = &mut story.steps[at] {
            *one = when;
        }
        story
    };
    let moments = run(&story).seen.get(at).cloned().unwrap_or_default().into_iter().map(|(_, when)| when);
    let mut stories = moments.filter(|when| matches!(when, When::Named(n, _) if *n == name)).map(with);
    stories.find(|story| run(story).wrong.is_some_and(|(w, _)| w.rule == breaks)).unwrap_or_else(|| with(When::Named(name.clone(), 0)))
}

/// Which group a moment of the step `at` belongs to.
fn group(ran: &Ran, at: usize, when: &When) -> Option<Group> {
    ran.seen.get(at)?.iter().find(|(_, w)| w == when).map(|(group, _)| *group)
}

/// The same thing done, whatever the save, and whatever a sync began with.
fn alike(a: &Act, b: &Act) -> bool {
    let sync = |act: &Act| match act {
        Act::Launch(side) | Act::Sync(side) => Some(*side),
        Act::Answer(side) => Some(Some(*side)),
        Act::Exit | Act::SyncAll => Some(None),
        _ => None,
    };
    match (sync(a), sync(b)) {
        (Some(a), Some(b)) => a == b,
        _ => std::mem::discriminant(a) == std::mem::discriminant(b),
    }
}

/// Whether the trouble `a` at a moment of the first group comes to the same as
/// `b` at one of the second. When something isn't done it is all the same why,
/// and what somebody does in between can come at any moment.
fn same_trouble((a, at): (&Trouble, Option<Group>), (b, of): (&Trouble, Group)) -> bool {
    match (a, b) {
        (Trouble::Meanwhile(_, a), Trouble::Meanwhile(_, b)) => alike(a, b),
        (Trouble::Meanwhile(..), _) | (_, Trouble::Meanwhile(..)) => false,
        _ => at == Some(of),
    }
}

/// Who a change is for, where its row leaves that open.
#[derive(Clone, Copy)]
enum Way {
    /// Those who have a part in the step that goes wrong.
    Plain,
    /// Every device.
    Everybody,
    /// This device does what is to be done before.
    By(usize),
}

impl Row {
    /// The story `ran` without what this row takes, up to the step `at` that
    /// went wrong: in each way there is, with the number of the first step
    /// where something else can be wrong.
    fn change(&self, ran: &Ran, at: usize) -> Vec<(Story, usize)> {
        let others = (0..ran.story.devices.len()).filter(|n| ran.story.steps.get(at).and_then(Step::who).is_some_and(|who| who != *n));
        let takes = |kind: fn(&Change) -> bool| self.changes.iter().any(kind);
        let ways: Vec<Way> = match () {
            _ if takes(|c| matches!(c, Change::Before(_))) => others.map(Way::By).collect(),
            _ if takes(|c| *c == Change::Synced) => vec![Way::Plain, Way::Everybody],
            _ => vec![Way::Plain],
        };
        let ways = ways.into_iter().map(|way| (self.changed(ran, at, way), if matches!(way, Way::By(_)) { at + 1 } else { 0 }));
        ways.filter(|(story, _)| *story != ran.story).collect()
    }

    /// One of the ways of [`Row::change`].
    fn changed(&self, ran: &Ran, at: usize, way: Way) -> Story {
        let mut story = ran.story.clone();
        for change in &self.changes {
            let steps = story.steps.iter_mut().enumerate().take(at + 1);
            match change {
                Change::UsedCloud => story.new_cloud = false,
                Change::KeepsOld => story.tidy = false,
                Change::OwnIds => {
                    for n in 1..story.devices.len() {
                        let (before, this) = story.devices.split_at_mut(n);
                        if before.iter().any(|w| w.key == this[0].key && w.kind != this[0].kind) {
                            this[0].key = format!("{}-{}", this[0].key, this[0].kind.to_string().to_lowercase());
                        }
                    }
                }
                Change::Kind(this, that) => story.devices.iter_mut().filter(|w| w.kind == *this).for_each(|w| w.kind = *that),
                Change::Synced => {
                    let part = |n: usize| match story.steps.get(at) {
                        Some(Step::Do { who, trouble, .. }) => *who == n || matches!(trouble, Some((_, Trouble::Meanwhile(other, _))) if *other == n),
                        _ => false,
                    };
                    let whose: Vec<usize> = (0..story.devices.len()).filter(|&n| matches!(way, Way::Everybody) || part(n)).collect();
                    for n in whose.into_iter().filter(|&n| ran.story.devices[n].kind == Kind::Steam) {
                        story.devices[n].synced = true;
                        stays_synced(&mut story.steps, n);
                    }
                }
                Change::Without(gone) => {
                    // A device that found its saves looks where they are.
                    let found =
                        |at: usize, who: &usize| *gone == Act::Look && self.breaks == Rule::Apart && ran.new.get(at).is_none_or(|new| !new.contains(who));
                    for (n, step) in steps {
                        let Step::Do { who, act, trouble } = step else { continue };
                        let not_done = |who: &usize, act: &Act| alike(act, gone) && !found(n, who);
                        let calm = match trouble {
                            Some((_, Trouble::Meanwhile(who, act))) => not_done(who, act),
                            Some((_, Trouble::Offline)) => *gone == Act::Offline,
                            _ => false,
                        };
                        if calm {
                            *trouble = None;
                        }
                        if not_done(who, act) {
                            *step = Step::Days(0);
                        }
                    }
                }
                Change::Instead(this, that) => {
                    for (_, step) in steps {
                        match step {
                            Step::Do { act, .. } if alike(act, this) => *act = that.clone(),
                            _ => {}
                        }
                    }
                }
                Change::Calm(of, what) => {
                    for (n, step) in steps {
                        let Step::Do { trouble, .. } = step else { continue };
                        if trouble.as_ref().is_some_and(|(when, t)| same_trouble((t, group(ran, n, when)), (what, *of))) {
                            *trouble = None;
                        }
                    }
                }
                Change::Before(act) => {
                    if let Way::By(other) = way {
                        story.steps.insert(at, Step::plain(other, act.clone()));
                    }
                }
            }
        }
        // What nobody does any more.
        story.steps.retain(|step| *step != Step::Days(0));
        story
    }
}

/// Takes out what gives the saves of device `n` back to Steam.
fn stays_synced(steps: &mut Vec<Step>, n: usize) {
    let by_n = |step: &Step, acts: &[Act]| matches!(step, Step::Do { who, act, .. } if *who == n && acts.contains(act));
    steps.retain(|step| !by_n(step, &[Act::ToBackup]));
    let anew: Vec<usize> = (0..steps.len()).filter(|&at| by_n(&steps[at], &[Act::AddAgain, Act::Import])).collect();
    for at in anew.into_iter().rev() {
        steps.insert(at + 1, Step::plain(n, Act::ToSync));
    }
}

/// What is left of a story when the known problems are out of the way.
pub struct Past {
    /// How it goes then: right, or wrong in a way no row explains.
    pub ran: Ran,
    /// The rows it had the problem of, by their numbers in the list, in the
    /// order they were met.
    pub rows: Vec<usize>,
}

/// Looks past the known problems in a story that was told.
pub fn past(rows: &[Row], mut ran: Ran) -> Past {
    let mut met = Vec::new();
    for _ in 0..20 {
        let Some((wrong, at)) = ran.wrong.clone() else { break };
        let Some((next, by)) = without(rows, &ran, &wrong, at) else { break };
        met.extend(by);
        ran = next;
    }
    Past { ran, rows: met }
}

/// Whether what breaks the first rule can be seen by the second as well.
fn looks_like(breaks: Rule, seen: Rule) -> bool {
    match (breaks, seen) {
        // Which saves a device finds can depend on what makes no difference.
        (Rule::Apart, Rule::Differs) | (Rule::Differs, Rule::Apart) => true,
        // What was gone over may be let go at once.
        (Rule::GoneOver | Rule::Older, Rule::GoneOver | Rule::Older | Rule::Lost) => true,
        // The answer to a question that doesn't show everything goes over the
        // rest.
        (Rule::Question, Rule::GoneOver) => true,
        _ => breaks == seen,
    }
}

/// The story told again without the known problem that it went wrong by, and
/// which rows that took: one, or else all that change something.
fn without(rows: &[Row], ran: &Ran, wrong: &Wrong, at: usize) -> Option<(Ran, Vec<usize>)> {
    let fit: Vec<usize> = (0..rows.len()).filter(|&n| looks_like(rows[n].breaks, wrong.rule)).collect();
    let past = |ran: &Ran, first: usize| ran.wrong.as_ref().is_none_or(|(w, at)| w != wrong && *at >= first);
    for &n in &fit {
        for (story, first) in rows[n].change(ran, at) {
            let next = run(&story);
            if past(&next, first) {
                return Some((next, vec![n]));
            }
        }
    }
    let (mut all, mut took) = (ran.clone(), Vec::new());
    for &n in &fit {
        let Some((story, first)) = rows[n].change(&all, all.wrong.as_ref()?.1).pop() else { continue };
        let next = run(&story);
        took.push(n);
        if past(&next, first) {
            return Some((next, took));
        }
        // Another way it goes wrong isn't for here.
        if next.wrong.as_ref().is_some_and(|(w, _)| w == wrong) {
            all = next;
        } else {
            took.pop();
        }
    }
    None
}

/// The rows' numbers, each once.
pub fn each(rows: &[usize]) -> BTreeSet<usize> {
    rows.iter().copied().collect()
}
