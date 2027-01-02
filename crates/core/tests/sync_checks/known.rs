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
//!
//! What comes in the middle of the step that goes wrong is a cause as well,
//! when it goes right without it. Only a row that says so explains that.
//!
//! Something new that takes much the same passes for a row's problem all the
//! same. Of the scenes there is a list of what goes wrong where
//! ([`super::ways`]), so there it doesn't.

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
    /// Another device is asked and answers this right before the step that
    /// goes wrong. One that leaves its saves to Steam goes to sync for that.
    Before(Act),
    /// Who does this looks at the page right after, and so Ludonimbus sees what became of the
    /// saves there. Who takes them away quits the game first, as nobody looks while it runs,
    /// and doesn't do so in the middle of a step.
    Seen(Act),
    /// Nothing like this happens in the middle of a step. `None`: it doesn't
    /// come to what the row says any more, so the row explains nothing.
    Calm(Option<Cause>),
}

/// What happens in the middle of a step, as far as it makes a difference.
#[derive(Debug, Clone, PartialEq)]
struct Cause {
    what: Trouble,
    /// The group of the moment it comes at, and what is only read there: which
    /// file, or the cloud.
    of: Group,
    reads: Option<String>,
    /// The file that is held from the moment on when it was to be written:
    /// nobody can read it either then.
    holds: Option<String>,
    /// It comes in the middle of a restore.
    restores: bool,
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
    // The step before a line.
    let after = |line: &str| lines.windows(2).find(|two| std::ptr::eq(&two[1][1..], line)).map(|two| two[0]);
    let mut steps = lines.iter().filter(|l| l.starts_with(['*', '+']) && story::is_step(&l[1..])).map(|l| l.split_at(1)).peekable();
    while let Some((mark, line)) = steps.next() {
        let step = |line: &str| story::step(line.trim(), &story.devices);
        changes.push(match (mark, step(line)?) {
            ("+", Step::Do { act: Act::Look, .. }) => match step(after(line).context("what is seen there?")?)? {
                Step::Do { act, .. } => Change::Seen(act),
                Step::Days(_) => bail!("who sees that?"),
            },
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
                let this = |step: &Step| matches!(step, Step::Do { act: a, who: w, trouble: Some((_, t)) } if (a, w, t) == (&act, &who, &trouble));
                let mut cause = ran.story.steps.iter().enumerate().filter(|(_, step)| this(step)).find_map(|(n, step)| cause(&ran, n, step));
                // Files that are half in place are the same whatever put them there.
                if let Some(cause) = cause.as_mut().filter(|_| matches!(breaks, Rule::Mixed | Rule::Torn)) {
                    cause.restores = false;
                }
                Change::Calm(cause)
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

/// What happened in the middle of this step, the one with the number `at`.
fn cause(ran: &Ran, at: usize, step: &Step) -> Option<Cause> {
    let Step::Do { act, trouble: Some((when, what)), .. } = step else { return None };
    let (of, _) = ran.seen.get(at)?.iter().find(|(_, w)| w == when)?;
    let restores = matches!(act, Act::Restore(_));
    let When::Named(name, _) = when else { return Some(Cause { what: what.clone(), of: *of, reads: None, holds: None, restores }) };
    let (does, file) = name.split_once(' ').unwrap_or((name, ""));
    let reads = matches!(does, "read" | "list" | "check").then(|| if *of == Group::Requests { "the cloud" } else { file }.to_string());
    let holds = (*what == Trouble::Held && reads.is_none()).then(|| file.to_string());
    Some(Cause { what: what.clone(), of: *of, reads, holds, restores })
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

impl Cause {
    /// This can't be read, and it goes on from what that looks like.
    fn unread(&self) -> Option<&str> {
        self.reads.as_deref().filter(|_| matches!(self.what, Trouble::Fails | Trouble::Held | Trouble::Refused))
    }

    /// Whether it comes to the same as the cause of a row. What somebody does
    /// in between can come at any moment. When something isn't done it is all
    /// the same why. That something can't be read is a cause of its own,
    /// though, for each file: only a row where the same can't be read explains
    /// it. With the cloud out of reach nothing can be read there either, nor a
    /// file that is held. What the user restored and isn't noted explains nothing
    /// where nobody restored anything.
    fn is(&self, row: &Cause) -> bool {
        match (&self.what, &row.what) {
            (Trouble::Meanwhile(_, a), Trouble::Meanwhile(_, b)) => alike(a, b),
            (Trouble::Meanwhile(..), _) | (_, Trouble::Meanwhile(..)) => false,
            _ if self.of != row.of || (row.restores && !self.restores) => false,
            (Trouble::Offline, _) => true,
            _ => match row.unread() {
                None => self.unread().is_none(),
                file => file == self.unread() || file == self.holds.as_deref(),
            },
        }
    }
}

/// Whether this came in this step, the one with the number `at`.
fn happened(ran: &Ran, at: usize, step: &Step, row: &Option<Cause>) -> bool {
    row.as_ref().zip(cause(ran, at, step)).is_some_and(|(row, cause)| cause.is(row))
}

/// A story without what a row takes.
struct Changed {
    story: Story,
    /// The steps that what comes in their middle can matter more for than what
    /// the row takes: the one that goes wrong, unless the row takes that, and
    /// those that somebody does something else in now, or nothing.
    steps: Vec<usize>,
    /// The number of the first step where something else can be wrong.
    first: usize,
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
    /// went wrong: in each way there is.
    fn change(&self, ran: &Ran, at: usize) -> Vec<Changed> {
        // What is to happen in the middle of a step did.
        let came = |change: &Change| match change {
            Change::Calm(row) => ran.story.steps.iter().enumerate().take(at + 1).any(|(n, step)| happened(ran, n, step, row)),
            _ => true,
        };
        if !self.changes.iter().all(came) {
            return vec![];
        }
        let others = (0..ran.story.devices.len()).filter(|n| ran.story.steps.get(at).and_then(Step::who).is_some_and(|who| who != *n));
        let takes = |kind: fn(&Change) -> bool| self.changes.iter().any(kind);
        let ways: Vec<Way> = match () {
            _ if takes(|c| matches!(c, Change::Before(_))) => others.map(Way::By).collect(),
            _ if takes(|c| *c == Change::Synced) => vec![Way::Plain, Way::Everybody],
            _ => vec![Way::Plain],
        };
        ways.into_iter().map(|way| self.changed(ran, at, way)).filter(|changed| changed.story != ran.story).collect()
    }

    /// One of the ways of [`Row::change`].
    fn changed(&self, ran: &Ran, at: usize, way: Way) -> Changed {
        let (mut story, mut open, mut first) = (ran.story.clone(), vec![at], 0);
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
                    // One that has gone to sync by then isn't what the row is
                    // about.
                    let steams = ran.steams.get(at).or(ran.steams.last()).into_iter().flatten().copied();
                    let whose: Vec<usize> = steams.filter(|&n| matches!(way, Way::Everybody) || part(n)).collect();
                    for n in whose {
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
                            open.retain(|&o| o != n);
                        }
                        if not_done(who, act) {
                            *step = Step::Days(0);
                            open.push(n);
                        }
                    }
                }
                Change::Instead(this, that) => {
                    for (n, step) in steps {
                        match step {
                            Step::Do { act, .. } if alike(act, this) => {
                                *act = that.clone();
                                open.push(n);
                            }
                            _ => {}
                        }
                    }
                }
                Change::Calm(row) => {
                    for (n, step) in steps.filter(|(n, step)| happened(ran, *n, step, row)) {
                        if let Step::Do { trouble, .. } = step {
                            *trouble = None;
                            open.retain(|&o| o != n);
                        }
                    }
                }
                Change::Seen(this) => {
                    for n in (0..at).rev() {
                        let Step::Do { who, act, trouble } = &story.steps[n] else { continue };
                        let (who, before, step) = match trouble {
                            Some((_, Trouble::Meanwhile(other, gone))) if alike(gone, this) => {
                                open.retain(|&o| o != n);
                                (*other, Some(Step::plain(*who, act.clone())), Step::plain(*other, gone.clone()))
                            }
                            _ if alike(act, this) => (*who, None, story.steps[n].clone()),
                            _ => continue,
                        };
                        let quits = matches!(this, Act::Delete | Act::CardOut).then(|| Step::plain(who, Act::Exit));
                        let seen = [step, Step::plain(who, Act::Look)];
                        story.steps.splice(n..=n, before.into_iter().chain(quits).chain(seen));
                    }
                }
                Change::Before(act) => {
                    if let Way::By(other) = way {
                        // Who leaves the saves to Steam isn't asked.
                        let steams = ran.steams.get(at).is_some_and(|steams| steams.contains(&other));
                        let before = [steams.then_some(Act::ToSync), Some(act.clone())].into_iter().flatten();
                        first = at + before.clone().count();
                        story.steps.splice(at..at, before.map(|act| Step::plain(other, act)));
                    }
                }
            }
        }
        // What nobody does any more.
        story.steps.retain(|step| *step != Step::Days(0));
        Changed { story, steps: open, first }
    }
}

/// Takes out what gives the saves of device `n` back to Steam.
fn stays_synced(steps: &mut Vec<Step>, n: usize) {
    let by_n = |step: &Step, acts: &[Act]| matches!(step, Step::Do { who, act, .. } if *who == n && acts.contains(act));
    steps.retain(|step| !by_n(step, &[Act::ToBackup]));
    for step in steps.iter_mut() {
        if let Step::Do { trouble, .. } = step {
            trouble.take_if(|(_, what)| matches!(what, Trouble::Meanwhile(who, Act::ToBackup) if *who == n));
        }
    }
    let anew: Vec<usize> = (0..steps.len()).filter(|&at| by_n(&steps[at], &[Act::AddAgain, Act::Import])).collect();
    for at in anew.into_iter().rev() {
        steps.insert(at + 1, Step::plain(n, Act::ToSync));
    }
}

/// What is left of a story when the known problems are out of the way.
pub struct Past {
    /// How it goes then: right, or wrong in a way no row explains.
    pub ran: Ran,
    /// The rows it had the problem of, by their numbers in the list, each with
    /// the rule that was broken, in the order they were met.
    pub met: Vec<(usize, Rule)>,
}

impl Past {
    /// The rows' numbers, each once.
    pub fn rows(&self) -> BTreeSet<usize> {
        self.met.iter().map(|(n, _)| *n).collect()
    }
}

/// Looks past the known problems in a story that was told.
pub fn past(rows: &[Row], mut ran: Ran) -> Past {
    let mut met = Vec::new();
    for _ in 0..20 {
        let Some((wrong, at)) = ran.wrong.clone() else { break };
        // It went wrong as it was told first: what else there is in it when it is told
        // the other way is no part of that.
        let as_told = || {
            let alone = run(&Story { same: None, ..ran.story.clone() });
            let (_, at) = alone.wrong.clone().filter(|(w, _)| ran.story.same.is_some() && *w == wrong)?;
            without(rows, &alone, &wrong, at)
        };
        let Some((next, by)) = without(rows, &ran, &wrong, at).or_else(as_told) else { break };
        met.extend(by.into_iter().map(|n| (n, wrong.rule)));
        ran = next;
    }
    Past { ran, met }
}

/// Whether what breaks the first rule can be seen by the second as well.
fn looks_like(breaks: Rule, seen: Rule) -> bool {
    match (breaks, seen) {
        // Which saves a device finds can depend on what makes no difference.
        (Rule::Apart, Rule::Differs) | (Rule::Differs, Rule::Apart) => true,
        // What was gone over may be let go at once.
        (Rule::GoneOver | Rule::Older, Rule::GoneOver | Rule::Older | Rule::Lost) => true,
        _ => breaks == seen,
    }
}

/// The story told again without the known problem that it went wrong by, and
/// which rows that took: one, or else all that change something.
fn without(rows: &[Row], ran: &Ran, wrong: &Wrong, at: usize) -> Option<(Ran, Vec<usize>)> {
    let mut fit: Vec<usize> = (0..rows.len()).filter(|&n| looks_like(rows[n].breaks, wrong.rule)).collect();
    // First those that are about this very rule, and of them the ones that say
    // what came in the middle of a step.
    fit.sort_by_key(|&n| (rows[n].breaks != wrong.rule, !rows[n].changes.iter().any(|change| matches!(change, Change::Calm(_)))));
    // What is to be done before it is an answer. Without a question it helps
    // by something else than what the row is about.
    let answered = |ran: &Ran, first: usize| first == 0 || ran.asked.get(first - 1) == Some(&true);
    let past = |ran: &Ran, first: usize| answered(ran, first) && ran.wrong.as_ref().is_none_or(|(w, at)| w != wrong && *at >= first);
    // It goes wrong without what comes in the middle of this step as well, or
    // when that is done before it or after it.
    let as_well = |ran: &Ran, n: usize| {
        let Some(Step::Do { who, act, trouble: Some((_, what)) }) = ran.story.steps.get(n) else { return true };
        let calm = Step::plain(*who, act.clone());
        let mut ways = vec![vec![calm.clone()]];
        if let Trouble::Meanwhile(other, act) = what {
            let other = Step::plain(*other, act.clone());
            ways.extend([vec![other.clone(), calm.clone()], vec![calm, other]]);
        }
        ways.into_iter().any(|these| {
            let mut story = ran.story.clone();
            story.steps.splice(n..=n, these);
            run(&story).wrong.is_some_and(|(w, _)| w.rule == wrong.rule)
        })
    };
    for &n in &fit {
        for Changed { story, steps, first } in rows[n].change(ran, at) {
            let next = run(&story);
            if past(&next, first) && steps.iter().all(|&n| as_well(ran, n)) {
                return Some((next, vec![n]));
            }
        }
    }
    let (mut all, mut took) = (ran.clone(), Vec::new());
    for &n in &fit {
        let Some(Changed { story, steps, first }) = rows[n].change(&all, all.wrong.as_ref()?.1).pop() else { continue };
        if !steps.iter().all(|&n| as_well(&all, n)) {
            continue;
        }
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
