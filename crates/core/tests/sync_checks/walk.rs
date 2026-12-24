//! Long stories nobody thought of: who is there and what they do is drawn by
//! chance, always the same for the same number.

use super::rules::{Met, CHANGED};
use super::run::Ran;
use super::story::{Act, Group, Kind, Same, Side, Step, Story, Trouble, When, Who, NAMES};

/// Draws (splitmix64).
pub struct Chance(u64);

impl Chance {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    /// In so many of a hundred cases.
    fn in_100(&mut self, n: usize) -> bool {
        self.below(100) < n
    }

    /// One of these, each as often as its number says.
    fn one<T: Clone>(&mut self, all: &[(usize, T)]) -> T {
        let mut n = self.below(all.iter().map(|(w, _)| w).sum());
        for (weight, what) in all {
            if n < *weight {
                return what.clone();
            }
            n -= weight;
        }
        unreachable!()
    }
}

struct Teller {
    chance: Chance,
    story: Story,
    /// The number of the last save.
    saves: usize,
    made: Vec<String>,
    /// How many days go by at a time, in a story where they do.
    days: Option<i64>,
    /// The saves can be on a card that is taken out.
    cards: bool,
}

/// The story with this number.
pub fn story(number: u64) -> Story {
    let mut chance = Chance(number.wrapping_mul(0x1000_0000_01B3).wrapping_add(77));
    let who = |n: usize, kind: Kind, key: String| Who { name: NAMES[n].into(), kind, key, synced: false };
    let mut devices = Vec::new();
    let more = chance.one(&[(55, 1), (35, 2), (10, 3)]);
    match chance.below(100) {
        // A Switch, and PCs with the game in an emulator.
        0..=39 => {
            devices.push(who(0, Kind::Switch, "sky".into()));
            for n in 1..=more {
                let kind = chance.one(&[(65, Kind::Eden), (35, Kind::Ryujinx)]);
                devices.push(who(n, kind, if chance.in_100(60) { "sky".into() } else { format!("sky-{n}") }));
            }
        }
        // The same version on every PC.
        40..=64 => {
            for n in 0..=more {
                let key = if chance.in_100(75) { "sky".into() } else { format!("sky-{n}") };
                devices.push(who(n, Kind::Pc, key));
            }
        }
        // Installed through Steam.
        65..=89 => {
            for n in 0..=more {
                let key = if chance.in_100(80) { "sky".into() } else { format!("sky-{n}") };
                devices.push(Who { synced: chance.in_100(40), ..who(n, Kind::Steam, key) });
            }
        }
        // Two versions that can't read each other's saves.
        _ => {
            let one_id = chance.in_100(50);
            for n in 0..=more {
                let kind = [Kind::Pc, Kind::Snes9x][if n < 2 { n } else { chance.below(2) }];
                devices.push(who(n, kind, if one_id || kind == Kind::Pc { "sky".into() } else { "sky-1".into() }));
            }
        }
    }
    let same = chance.one(&[(84, None), (8, Some(Same::Looks)), (8, Some(Same::Ids))]);
    let story = Story { same, devices, new_cloud: chance.in_100(30), tidy: chance.in_100(25), steps: vec![] };
    // Old versions are let go about once a day.
    let days = chance.in_100(if story.tidy { 80 } else { 15 }).then_some(40);
    let cards = chance.in_100(30);
    let mut teller = Teller { chance, story, saves: 0, made: vec![], days, cards };
    // Usually somebody played before the others came.
    if teller.chance.in_100(75) {
        let first = teller.play(0);
        teller.story.steps.extend([first, Step::plain(0, Act::Exit)]);
    }
    let length = 6 + teller.chance.below(11);
    while teller.story.steps.len() < length {
        teller.goes_on();
    }
    teller.story
}

impl Teller {
    fn new_save(&mut self, who: usize) -> String {
        self.saves += 1;
        let save = format!("{}{}", NAMES[who][..1].to_lowercase(), self.saves);
        self.made.push(save.clone());
        save
    }

    fn play(&mut self, who: usize) -> Step {
        Step::plain(who, Act::Play(self.new_save(who)))
    }

    fn side(&mut self) -> Option<Side> {
        self.chance.one(&[(45, Some(Side::Cloud)), (40, Some(Side::Own)), (15, None)])
    }

    /// Somebody does something.
    fn goes_on(&mut self) {
        let who = self.chance.below(self.story.devices.len());
        let kind = self.story.devices[who].kind;
        match self.chance.below(100) {
            // The game is played, with everything around it.
            0..=42 => {
                if self.chance.in_100(85) {
                    let side = self.side();
                    self.does(who, Act::Launch(side));
                }
                if self.chance.in_100(85) {
                    let play = self.play(who);
                    self.story.steps.push(play);
                }
                if self.chance.in_100(8) {
                    self.does(who, Act::Checkpoint);
                }
                if self.chance.in_100(88) {
                    self.does(who, Act::Exit);
                }
            }
            43..=51 => {
                self.does(who, Act::Look);
                if self.chance.in_100(45) {
                    self.answers(who);
                }
            }
            52..=54 => self.does(who, Act::Learn),
            55..=59 => self.does(who, Act::Background),
            60..=65 => {
                let side = self.side();
                self.does(who, Act::Sync(side));
            }
            66..=70 => self.does(who, Act::SyncAll),
            71..=73 => self.does(who, Act::Keep),
            74..=77 if !self.made.is_empty() => {
                let save = self.made[self.chance.below(self.made.len())].clone();
                self.does(who, Act::Restore(save));
            }
            78..=83 => self.turns_to(who, [Act::Offline, Act::Online]),
            84..=88 if self.cards => {
                let act = self.chance.one(&[(45, Act::CardOut), (40, Act::CardIn), (15, Act::Delete)]);
                self.story.steps.push(Step::plain(who, act));
            }
            84..=85 => self.turns_to(who, [Act::Pause(true), Act::Pause(false)]),
            // Two ids are the same game when their saves are in the same place.
            89 if kind == Kind::Pc && self.story.same != Some(Same::Ids) => {
                let made: Vec<String> = self.made.iter().filter(|save| self.reads(who, save)).cloned().collect();
                let save = match made.is_empty() || self.chance.in_100(50) {
                    true => self.new_save(who),
                    false => made[self.chance.below(made.len())].clone(),
                };
                self.story.steps.push(Step::plain(who, Act::Pick(save)));
            }
            89..=91 if kind == Kind::Steam => {
                let act = self.chance.one(&[(70, Act::ToSync), (30, Act::ToBackup)]);
                self.does(who, act);
            }
            // Where no days go by, something else happens.
            92 if self.days.is_none() => self.begins_anew(who),
            93 if self.days.is_none() => self.goes_back(who),
            94 if self.days.is_none() => self.spreads(who),
            92..=95 => self.story.steps.extend(self.days.map(Step::Days)),
            96 => {
                let act = self.chance.one(&[(50, Act::AddAgain), (50, Act::Import)]);
                self.does(who, act);
            }
            // The console has a line of its own anyway.
            97 if kind != Kind::Switch && self.chance.in_100(30) => self.does(who, Act::KeepApart(true)),
            98..=99 if matches!(kind, Kind::Eden | Kind::Ryujinx) => {
                let (of, on) =
                    self.chance.one(&[(35, (Kind::Switch, true)), (40, (Kind::Switch, false)), (15, (Kind::Ryujinx, true)), (10, (Kind::Ryujinx, false))]);
                self.does(who, Act::Turn(of, on));
            }
            _ => {}
        }
    }

    /// The saves are gone, and the game is begun anew.
    fn begins_anew(&mut self, who: usize) {
        self.story.steps.push(Step::plain(who, Act::Delete));
        let play = self.play(who);
        self.story.steps.push(play);
        self.does(who, Act::Exit);
    }

    /// Somebody plays on, and goes back to the save from before that. Somebody
    /// else who had that save as well plays meanwhile: they go on from it, seen
    /// from start to end or not, or it was gone there.
    fn goes_back(&mut self, who: usize) {
        let Some(save) = self.made.last().cloned() else { return };
        let all = self.story.devices.len();
        let other = (who + 1 + self.chance.below(all - 1)) % all;
        let [seen, gone] = self.chance.one(&[(35, [true, false]), (30, [false, false]), (35, [false, true])]);
        self.does(other, Act::Launch(Some(Side::Cloud)));
        if !seen {
            self.does(other, Act::Exit);
        }
        self.does(who, Act::Launch(Some(Side::Cloud)));
        let play = self.play(who);
        self.story.steps.push(play);
        self.does(who, Act::Exit);
        self.does(who, Act::Restore(save));
        if gone {
            return self.begins_anew(other);
        }
        let play = self.play(other);
        self.story.steps.push(play);
        self.does(other, Act::Exit);
    }

    /// Steam brings what was played on one device to another one before it is in
    /// the cloud. Whether it is played on there or not, somebody goes back to the
    /// save from before that. Then it comes from where it was played as well, and
    /// maybe what that device had before it.
    fn spreads(&mut self, who: usize) {
        let kept = |(n, w): (usize, &Who)| (w.kind == Kind::Steam && !w.synced).then_some(n);
        let steams: Vec<usize> = self.story.devices.iter().enumerate().filter_map(kept).collect();
        let ([from, to, ..], Some(save)) = (&steams[..], self.made.last().cloned()) else { return self.goes_back(who) };
        let (from, to) = if self.chance.in_100(50) { (*from, *to) } else { (*to, *from) };
        let both_wait = self.chance.in_100(30);
        if both_wait {
            self.story.steps.push(Step::plain(from, Act::Pause(true)));
        }
        self.does(from, Act::Launch(None));
        self.does(from, Act::Exit);
        if !both_wait {
            self.story.steps.push(Step::plain(from, Act::Pause(true)));
        }
        let play = self.play(from);
        self.story.steps.extend([Step::plain(from, Act::Launch(None)), play, Step::plain(from, Act::Exit)]);
        self.does(to, Act::Launch(None));
        if self.chance.in_100(60) {
            let play = self.play(to);
            self.story.steps.push(play);
        }
        self.does(to, Act::Exit);
        let all = self.story.devices.len();
        let [by, then] = [(); 2].map(|()| (from + 1 + self.chance.below(all - 1)) % all);
        self.does(by, Act::Restore(save));
        self.story.steps.push(Step::plain(from, Act::Pause(false)));
        self.does(from, Act::Background);
        self.does(then, Act::Launch(Some(Side::Own)));
    }

    /// Whether the game of `who` can read this save.
    fn reads(&self, who: usize, save: &str) -> bool {
        let maker = self.story.devices.iter().find(|w| w.name.to_lowercase().starts_with(&save[..1]));
        maker.is_some_and(|maker| maker.kind.saves() == self.story.devices[who].kind.saves())
    }

    /// The first of these, or the second when that was the last that they did.
    fn turns_to(&mut self, who: usize, [there, back]: [Act; 2]) {
        let did = |step: &Step, what: &Act| matches!(step, Step::Do { who: w, act, .. } if *w == who && act == what);
        let last = self.story.steps.iter().rev().find(|step| did(step, &there) || did(step, &back));
        let act = if last.is_some_and(|step| did(step, &there)) { back } else { there };
        self.story.steps.push(Step::plain(who, act));
    }

    /// The user chooses on the page that is open. By then somebody may have
    /// played on: they did themselves, or it was another device.
    fn answers(&mut self, who: usize) {
        let other = self.chance.below(self.story.devices.len());
        if let Some(by) = self.chance.one(&[(30, None), (30, Some(who)), (40, Some(other))]) {
            let play = self.play(by);
            self.story.steps.push(play);
            if self.chance.in_100(70) {
                self.does(by, Act::Exit);
            }
        }
        let side = self.chance.one(&[(60, Side::Cloud), (40, Side::Own)]);
        self.does(who, Act::Answer(side));
    }

    /// Sometimes something goes wrong with it.
    fn does(&mut self, who: usize, act: Act) {
        let restores = matches!(act, Act::Restore(_));
        if !self.chance.in_100(if restores { 40 } else { 20 }) {
            self.story.steps.push(Step::plain(who, act));
            return;
        }
        // While the saves are replaced or packed and sent, the worst is that
        // it doesn't get to the end.
        if self.chance.in_100(if restores { 60 } else { 25 }) {
            let trouble = self.chance.one(&[(50, Some(Trouble::Ends)), (20, Some(Trouble::Fails)), (30, None)]);
            let trouble = trouble.unwrap_or_else(|| self.meanwhile(who));
            let moments = match act {
                Act::Exit | Act::SyncAll | Act::Keep | Act::Checkpoint => UPLOADING,
                _ => REPLACING,
            };
            let (name, nth) = moments[self.chance.below(moments.len())];
            let when = When::Named(name.into(), nth);
            self.story.steps.push(Step::Do { who, act, trouble: Some((when, trouble)) });
            return;
        }
        let trouble =
            self.chance.one(&[(26, Some(Trouble::Offline)), (24, Some(Trouble::Fails)), (10, Some(Trouble::Refused)), (20, Some(Trouble::Ends)), (20, None)]);
        let trouble = trouble.unwrap_or_else(|| self.meanwhile(who));
        let (group, most) = match trouble {
            Trouble::Offline | Trouble::Refused => (Group::Requests, 26),
            _ => self.chance.one(&[(60, (Group::Requests, 26)), (20, (Group::Saves, 20)), (20, (Group::Files, 40))]),
        };
        let trouble = match trouble {
            Trouble::Fails if group != Group::Requests && self.chance.in_100(50) => Trouble::Held,
            trouble => trouble,
        };
        let when = When::Nth(group, self.chance.below(most));
        self.story.steps.push(Step::Do { who, act, trouble: Some((when, trouble)) });
    }

    /// What somebody does at a moment of a step of `who`.
    fn meanwhile(&mut self, who: usize) -> Trouble {
        let other = self.chance.below(self.story.devices.len());
        if other == who {
            let Step::Do { act: play, .. } = self.play(who) else { unreachable!() };
            return Trouble::Meanwhile(who, self.chance.one(&[(60, Act::Look), (40, play)]));
        }
        // Mostly with something new.
        if self.chance.in_100(60) {
            let play = self.play(other);
            self.story.steps.push(play);
        }
        Trouble::Meanwhile(other, self.chance.one(&[(40, Act::Exit), (20, Act::Launch(None)), (15, Act::SyncAll), (10, Act::Background), (15, Act::Look)]))
    }
}

/// The moments of a step while the saves here are replaced, and while they are
/// packed and sent. Only few steps do that: counting moments, a walk hardly
/// ever comes by them.
const REPLACING: [(&str, usize); 5] = [("get pack", 0), ("swap a.sav", 0), ("swap b.sav", 0), ("remove a.sav.lnold", 1), ("remove b.sav.lnold", 1)];
const UPLOADING: [(&str, usize); 5] = [("read a.sav", 1), ("read b.sav", 1), ("put pack", 0), ("put version", 0), ("put index", 0)];

// ---------------------------------------------------------- what they come by

/// What a walk has to come by, each with whether a story does: earlier checks
/// left these out, and missed what goes wrong there (#356).
pub const COMES_BY: [(&str, fn(&Ran) -> bool); 14] = [
    ("three devices or more that sync", |ran| syncing(ran, 0).len() > 2),
    ("a sync after old versions were let go", |ran| {
        let gone = |seen: &Vec<(Group, When)>| seen.iter().any(|(_, when)| matches!(when, When::Named(name, _) if name == "remove version"));
        ran.seen.iter().position(gone).is_some_and(|at| !syncing(ran, at + 1).is_empty())
    }),
    ("the program ended when the new files had their names and the old ones were still there", |ran| {
        let ended = |step: &Step| matches!(step, Step::Do { trouble: Some((When::Named(name, 1), Trouble::Ends)), .. } if name.starts_with("remove ") && name.ends_with(".lnold"));
        ran.story.steps.iter().any(ended)
    }),
    ("played offline, online again, and then another device syncs", |ran| {
        let steps = &ran.story.steps;
        (0..ran.story.devices.len()).any(|n| {
            let does = |from: usize, act: &Act| (from..steps.len()).find(|&at| matches!(&steps[at], Step::Do { who, act: a, .. } if *who == n && a == act));
            let online = does(0, &Act::Offline).and_then(|at| does(at, &Act::Exit)).and_then(|at| does(at, &Act::Online));
            online.is_some_and(|at| syncing(ran, at).iter().any(|&other| other != n))
        })
    }),
    ("「立即同步」", |ran| ran.story.steps.iter().any(|step| matches!(step, Step::Do { act: Act::Sync(_), .. }))),
    ("「全部同步」", |ran| ran.story.steps.iter().any(|step| matches!(step, Step::Do { act: Act::SyncAll, .. }))),
    ("a choice on a page that isn't so any more", |ran| ran.log.iter().any(|line| line.ends_with(CHANGED))),
    ("a device comes to two that leave the saves to Steam", |ran| {
        let steams = |n: &usize| ran.story.devices[*n].kind == Kind::Steam && !ran.story.devices[*n].synced;
        let all = syncing(ran, 0);
        all.len() > 2 && all[..2].iter().all(steams)
    }),
    ("Steam brings what another device played, and it is played on", |ran| {
        let brought = ran.log.iter().enumerate().filter(|(_, line)| line.contains("Steam brings "));
        brought.filter_map(|(at, line)| Some((at, line.split_once(' ')?.0))).any(|(at, who)| {
            let next = ran.log[at + 1..].iter().find_map(|line| line.strip_prefix(who));
            next.is_some_and(|line| line.starts_with(" plays "))
        })
    }),
    ("played on, and watched, while somebody went back to the saves from before that", |ran| ran.met.contains(&Met::Watched)),
    ("the same when nobody watched", |ran| ran.met.contains(&Met::Unwatched)),
    ("the same when the saves were gone, and the game was begun anew", |ran| ran.met.contains(&Met::Anew)),
    ("the same when nobody can tell that it isn't what they gave up", |ran| ran.met.contains(&Met::Unheard)),
    ("the same when it is what they gave up", |ran| ran.met.contains(&Met::GivenUp)),
];

/// Who syncs from this step on, in the order they first do.
fn syncing(ran: &Ran, from: usize) -> Vec<usize> {
    let mut all = Vec::new();
    for step in ran.story.steps.iter().skip(from) {
        if let Step::Do { who, act: Act::Launch(_) | Act::Exit | Act::Sync(_) | Act::Answer(_) | Act::SyncAll | Act::Background, .. } = step {
            if !all.contains(who) {
                all.push(*who);
            }
        }
    }
    all
}
