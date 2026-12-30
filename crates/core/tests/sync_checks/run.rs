//! Runs a story in a small world of its own, step by step, and stops at the
//! first thing that is wrong. A story that went well so far gets an end: the
//! cards are back, everybody is online and syncs, the background does its
//! work, and then everybody starts the game and takes the cloud's saves when
//! asked.
//!
//! One that says what makes no difference ([`Same`]) is told a second time
//! without that, and must leave everybody where they were.

use super::moments::Happens;
use super::rules::{self, Done, Met, Model, Rule, Wrong};
use super::story::{told, Act, Group, Kind, Same, Side, Step, Story, Trouble, When, Who};
use super::world::{Said, World};
use chrono::Duration;
use ludonimbus_core::config::StoreMode;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

/// How a story went.
#[derive(Debug, Clone)]
pub struct Ran {
    /// The story as it was: a trouble is called by the name of the moment it
    /// came at, and one that never came is left out. What nobody got to is as
    /// it was told. When it went wrong in a step of the end, those steps are
    /// told too.
    pub story: Story,
    /// How many of the steps are the end's.
    pub end: usize,
    /// What went wrong, and in which step: the number after the last one is
    /// what must hold when all is done.
    pub wrong: Option<(Wrong, usize)>,
    pub log: Vec<String>,
    /// Where everybody was after the last step that was told, and after the
    /// end.
    pub ending: Vec<String>,
    /// The moments of each step.
    pub seen: Vec<Vec<(Group, When)>>,
    /// Who hadn't synced yet when a step began.
    pub new: Vec<Vec<usize>>,
    /// Who left the saves to Steam when a step began, or when it was over.
    pub steams: Vec<BTreeSet<usize>>,
    /// Whether the user was asked something in a step.
    pub asked: Vec<bool>,
    /// What of this it came by.
    pub met: BTreeSet<Met>,
}

impl Ran {
    /// The steps that something happened in the middle of, each with the
    /// moments up to that.
    fn troubles(&self) -> Vec<(&Step, &[(Group, When)])> {
        let steps = self.story.steps.iter().zip(&self.seen);
        let all = steps.filter_map(|(step, seen)| match step {
            Step::Do { trouble: Some((when, _)), .. } => Some((step, &seen[..seen.iter().position(|(_, w)| w == when)?])),
            _ => None,
        });
        all.collect()
    }
}

struct Run {
    world: World,
    model: Model,
    devices: Vec<Who>,
    /// The steps done so far, as they were.
    done: Vec<Step>,
    log: Vec<String>,
    ending: Vec<String>,
    seen: Vec<Vec<(Group, When)>>,
    new: Vec<Vec<usize>>,
    steams: Vec<BTreeSet<usize>>,
    asked: Vec<bool>,
}

pub fn run(story: &Story) -> Ran {
    let ran = tell(story, story.same.is_some());
    let (Some(same), None) = (story.same, &ran.wrong) else { return ran };
    let changed = without(same, &ran.story);
    let other = tell(&changed, true);
    if other.wrong.is_some() {
        return other;
    }
    // Where a moment doesn't come, what was to happen at it doesn't either,
    // and with more of its name before it it is another one: that isn't the
    // same story.
    let mut troubles = ran.troubles().into_iter();
    let is_same = other.story == changed && other.troubles().iter().all(|one| troubles.any(|this| this == *one));
    let Some((this, that)) = ran.ending.iter().zip(&other.ending).find(|(a, b)| a != b).filter(|_| is_same) else { return ran };
    let wrong = Wrong { rule: Rule::Differs, what: format!("{this}; told the other way {that}") };
    let mut log = ran.log.clone();
    log.push(format!("-- told the other way\n{changed}"));
    log.extend(other.log);
    log.push(format!("WRONG ({}): {}", wrong.rule, wrong.what));
    let at = ran.story.steps.len();
    Ran { wrong: Some((wrong, at)), log, ..ran }
}

/// The story told without what makes no difference, or the other way round.
fn without(same: Same, story: &Story) -> Story {
    let mut story = Story { same: None, ..story.clone() };
    match same {
        Same::Looks => {
            // A page that is answered did more than show something.
            let answered: Vec<usize> = (0..story.devices.len())
                .filter(|n| story.steps.iter().any(|step| matches!(step, Step::Do { who, act: Act::Answer(_), .. } if who == n)))
                .collect();
            let looks = |who: usize, act: &Act| *act == Act::Learn || (*act == Act::Look && !answered.contains(&who));
            let without = |step: Step| {
                let Step::Do { who, act, trouble } = step else { return Some(step) };
                let between = match &trouble {
                    Some((_, Trouble::Meanwhile(who, act))) => Some((*who, act.clone())),
                    _ => None,
                };
                match (looks(who, &act), between) {
                    // What somebody does while one looks is done anyway.
                    (true, Some((who, act))) if !looks(who, &act) => Some(Step::plain(who, act)),
                    (true, _) => None,
                    (false, Some((other, look))) if looks(other, &look) => Some(Step::plain(who, act)),
                    (false, _) => Some(Step::Do { who, act, trouble }),
                }
            };
            story.steps = std::mem::take(&mut story.steps).into_iter().filter_map(without).collect();
        }
        Same::Ids => {
            for n in 1..story.devices.len() {
                let (before, this) = story.devices.split_at_mut(n);
                let this = &mut this[0];
                // An emulator without a rule has nothing but the id to go by.
                let Some(first) = before.iter().find(|w| w.kind.saves() == this.kind.saves() && w.kind != Kind::Snes9x) else { continue };
                this.key = if this.key == first.key { format!("{}-{n}", first.key) } else { first.key.clone() };
            }
        }
    }
    story
}

/// `settled`: the end goes on until nothing changes any more.
fn tell(story: &Story, settled: bool) -> Ran {
    let world = World::new(story);
    let model = Model::new(&world, saves_in(story).iter().map(String::as_str));
    let devices = story.devices.clone();
    let mut run = Run { world, model, devices, done: vec![], log: vec![], ending: vec![], seen: vec![], new: vec![], steams: vec![], asked: vec![] };
    let (told, mut end) = (story.steps.len(), 0);
    let mut wrong = run.steps(&story.steps).err().map(|wrong| (wrong, run.done.len() - 1));
    if wrong.is_none() {
        run.log.push("-- the end".into());
        match run.end(settled) {
            Err(what) => {
                wrong = Some((what, run.done.len() - 1));
                end = run.done.len() - told;
            }
            // What is wrong only when all is done isn't a step's fault.
            Ok(()) => {
                wrong = run.model.at_the_end(&run.world).err().map(|wrong| (wrong, told));
                run.done.truncate(told);
            }
        }
    }
    if let Some((wrong, _)) = &wrong {
        run.log.push(format!("WRONG ({}): {}", wrong.rule, wrong.what));
    }
    let rest = story.steps.iter().skip(run.done.len()).cloned();
    let story = Story { steps: run.done.iter().cloned().chain(rest).collect(), ..story.clone() };
    Ran { story, end, wrong, log: run.log, ending: run.ending, seen: run.seen, new: run.new, steams: run.steams, asked: run.asked, met: run.model.met }
}

/// Every save made in a story.
fn saves_in(story: &Story) -> Vec<String> {
    let acts = story.steps.iter().flat_map(|step| match step {
        Step::Do { act, trouble, .. } => {
            let other = trouble.as_ref().and_then(|(_, t)| match t {
                Trouble::Meanwhile(_, act) => Some(act),
                _ => None,
            });
            vec![Some(act), other]
        }
        Step::Days(_) => vec![],
    });
    let saves = acts.flatten().filter_map(|act| match act {
        Act::Play(save) | Act::Pick(save) => Some(save.clone()),
        _ => None,
    });
    saves.chain(["o1".to_string()]).collect()
}

impl Run {
    fn steps(&mut self, steps: &[Step]) -> Result<(), Wrong> {
        steps.iter().try_for_each(|step| self.step(step))?;
        self.ending.push(self.model.ending(&self.world));
        Ok(())
    }

    /// Who leaves the saves to Steam.
    fn steams(&self) -> BTreeSet<usize> {
        (0..self.devices.len()).filter(|&n| rules::mode(&self.world.devices[n]) == Some(StoreMode::Backup)).collect()
    }

    fn step(&mut self, step: &Step) -> Result<(), Wrong> {
        self.new.push((0..self.devices.len()).filter(|&n| self.world.devices[n].now().state.last_synced_id.is_none()).collect());
        let mut steams = self.steams();
        let Step::Do { who, act, trouble } = step else {
            let Step::Days(days) = step else { unreachable!() };
            self.world.days(*days);
            self.log.push(told(step, &self.devices));
            self.done.push(step.clone());
            self.seen.push(vec![]);
            self.steams.push(steams);
            self.asked.push(false);
            return Ok(());
        };
        let device = &self.world.devices[*who];
        // Somebody else at work in between does so on a thread of their own:
        // the locks of a game are told apart by thread.
        let first: Arc<Mutex<Option<Said>>> = Arc::default();
        let plan = trouble.as_ref().map(|(when, trouble)| {
            let happens = match trouble {
                Trouble::Offline => Happens::Offline,
                Trouble::Fails => Happens::Fails,
                Trouble::Held => Happens::Held,
                Trouble::Refused => Happens::Refused,
                Trouble::Ends => Happens::Ends,
                Trouble::Meanwhile(other, act) => {
                    let by_hand = matches!(act, Act::Play(_) | Act::Pick(_) | Act::Bring(_) | Act::Delete | Act::CardOut | Act::CardIn | Act::StopWaiting);
                    let sets = matches!(act, Act::ByItself(_) | Act::Pause(_) | Act::KeepApart(_));
                    let waits = other == who && !by_hand && !sets && *act != Act::Look;
                    let (other, act, says) = (self.world.devices[*other].clone(), act.clone(), first.clone());
                    let act = Box::new(move || {
                        let said = std::thread::spawn(move || other.act(&act, None)).join().unwrap();
                        *says.lock().unwrap() = Some(said);
                    });
                    Happens::First { waits, act }
                }
            };
            (when.clone(), happens)
        });
        let out = |world: &World| world.devices.iter().filter(|d| d.is_out()).count();
        let cards = out(&self.world);
        let said = match act {
            // Nobody has played that yet.
            Act::Bring(save) if !self.model.is_there_for(*who, save) => Said { idle: true, ..Default::default() },
            _ => device.act(act, plan),
        };
        steams.extend(self.steams());
        self.steams.push(steams);
        let first = first.lock().unwrap().take();
        // A card is out for a while: the saves on it are older than what is
        // done meanwhile.
        if out(&self.world) > cards {
            self.world.pass(Duration::minutes(10));
        }
        let trouble = trouble.as_ref().and_then(|(_, t)| said.came.clone().map(|when| (when, t.clone())));
        let step = Step::Do { who: *who, act: act.clone(), trouble: trouble.clone() };
        self.seen.push(said.seen.clone());
        self.done.push(step.clone());
        let other = match (&trouble, &first) {
            (Some((_, Trouble::Meanwhile(who, act))), Some(said)) => Some(Done { who: *who, act, said }),
            _ => None,
        };
        let before = self.model.map();
        let went = self.model.step(&self.world, &Done { who: *who, act, said: &said }, other.as_ref());
        self.asked.push(said.asked.iter().any(|asked| !asked.before));
        let line = |what: String, came: String| if came.is_empty() { what } else { format!("{what}: {came}") };
        self.log.push(line(told(&step, &self.devices), self.model.told(&said)));
        if let Some(other) = other {
            self.log.push(line("    meanwhile".into(), self.model.told(other.said)));
        }
        let now = self.model.map();
        if now != before {
            self.log.push(format!("    {now}"));
        }
        went
    }

    /// The end every story gets.
    fn end(&mut self, settled: bool) -> Result<(), Wrong> {
        let everybody = 0..self.world.devices.len();
        for n in everybody.clone() {
            if self.world.devices[n].is_out() {
                self.step(&Step::plain(n, Act::CardIn))?;
            }
            if self.world.devices[n].is_offline() {
                self.step(&Step::plain(n, Act::Online))?;
            }
            if self.world.devices[n].is_paused() {
                self.step(&Step::plain(n, Act::Pause(false)))?;
            }
            if self.world.devices[n].now().entry.as_ref().is_some_and(|game| !game.auto_sync) {
                self.step(&Step::plain(n, Act::ByItself(true)))?;
            }
        }
        for n in everybody.clone().chain(everybody.clone()) {
            self.step(&Step::plain(n, Act::Background))?;
        }
        for n in everybody.clone() {
            self.step(&Step::plain(n, Act::Learn))?;
        }
        self.model.look_at_what_waits(&self.world);
        let mut was = None;
        for _ in 0..4 {
            for n in everybody.clone() {
                self.step(&Step::plain(n, Act::Launch(Some(Side::Cloud))))?;
                self.step(&Step::plain(n, Act::Exit))?;
            }
            let now = Some(self.model.ending(&self.world));
            if self.model.at_the_end(&self.world).is_ok() && (!settled || now == was) {
                break;
            }
            was = now;
        }
        self.ending.push(self.model.ending(&self.world));
        Ok(())
    }
}
