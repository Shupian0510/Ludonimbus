//! Long stories nobody thought of: who is there and what they do is drawn by
//! chance, always the same for the same number.

use super::rules::{Met, CHANGED};
use super::run::Ran;
use super::story::{Act, Group, Kind, Same, Side, Step, Story, Trouble, When, Who, NAMES};
use super::world::looks;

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
    /// In some of the stories what is played comes out just like what somebody has
    /// played before, and more is played on a device that is at no version. That is
    /// drawn for itself: all else goes as it would without.
    again: Option<Chance>,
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
    let mut again = Chance(number.wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(5));
    let again = again.in_100(40).then_some(again);
    let mut teller = Teller { chance, again, story, saves: 0, made: vec![], days, cards };
    // Usually somebody played before the others came.
    if teller.chance.in_100(75) {
        let first = teller.play(0);
        teller.story.steps.extend([first, Step::plain(0, Act::Exit)]);
    }
    let length = 6 + teller.chance.below(11);
    while teller.story.steps.len() < length {
        match teller.again.as_mut().is_some_and(|again| again.in_100(25)) {
            true => teller.on_its_own(),
            false => teller.goes_on(),
        }
    }
    teller.story
}

impl Teller {
    /// One that is like none before it.
    fn next_save(&mut self, who: usize) -> String {
        self.saves += 1;
        format!("{}{}", NAMES[who][..1].to_lowercase(), self.saves)
    }

    fn new_save(&mut self, who: usize) -> String {
        self.save_like(30, who)
    }

    /// A new save. In `share` of 100, where that may be, it comes out just like one
    /// from before.
    fn save_like(&mut self, share: usize, who: usize) -> String {
        let mut save = self.next_save(who);
        let before: Vec<String> = self.made.iter().filter(|save| self.reads(who, save)).map(|save| looks(save).to_string()).collect();
        if let Some(again) = self.again.as_mut().filter(|_| !before.is_empty()) {
            if again.in_100(share) {
                save = format!("{save}={}", before[again.below(before.len())]);
            }
        }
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
                if kind == Kind::Steam && self.chance.in_100(12) {
                    self.sleeps(who);
                }
                if self.chance.in_100(85) {
                    let play = self.play(who);
                    self.story.steps.push(play);
                }
                if self.chance.in_100(8) {
                    self.does(who, Act::Checkpoint);
                }
                if kind == Kind::Steam && self.chance.in_100(4) {
                    self.sleeps(who);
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
            94 if self.days.is_none() && self.steams().len() > 1 && self.chance.in_100(50) => self.comes_asleep(),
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

    /// Progress of a device's own: it is played there at no version. The cloud can't
    /// be reached, and the game is new there, or is added again before that or after.
    /// Or its saves are gone, others have gone two ways, and its user begins anew. Or
    /// it goes on from what they had before, and gets where one of them is
    /// ([`Self::gets_there_too`]).
    fn on_its_own(&mut self) {
        let all = self.story.devices.len();
        let who = self.chance.below(all);
        let away = self.chance.one(&[(60, [Act::Offline, Act::Online]), (40, [Act::Pause(true), Act::Pause(false)])]);
        let kind = |n: usize| self.story.devices[n].kind;
        let alike = (0..all).find(|&n| n != who && kind(n) == kind(who) && matches!(kind(who), Kind::Eden | Kind::Ryujinx));
        let others: Vec<usize> = (0..all).filter(|&n| n != who && kind(n).saves() == kind(who).saves()).collect();
        if let Some(other) = alike.filter(|_| self.chance.in_100(40)) {
            self.leaves_unanswered(who, other);
        } else if others.len() > 1 && self.chance.in_100(50) {
            self.gets_there_too(who, &others, away);
        } else if self.chance.in_100(45) {
            let [before, after] = self.chance.one(&[(40, [true, false]), (30, [false, true]), (30, [false, false])]);
            self.story.steps.extend(before.then_some(Step::plain(who, Act::AddAgain)));
            self.story.steps.push(Step::plain(who, away[0].clone()));
            for _ in 0..=self.chance.below(2) {
                self.plays_alone(who, None);
            }
            self.story.steps.extend(after.then_some(Step::plain(who, Act::AddAgain)));
            self.story.steps.push(Step::plain(who, away[1].clone()));
        } else {
            let other = (who + 1 + self.chance.below(all - 1)) % all;
            let third = (0..all).find(|n| *n != who && *n != other).unwrap_or(who);
            self.story.steps.push(Step::plain(other, away[0].clone()));
            self.plays_on(other);
            self.plays_on(third);
            self.story.steps.extend([Step::plain(other, away[1].clone()), Step::plain(other, Act::Background), Step::plain(who, Act::Delete)]);
            self.plays_alone(who, Some(Side::Own));
        }
        let side = self.side();
        let act = self.chance.one(&[(40, Act::Launch(side)), (20, Act::Background), (20, Act::Sync(side)), (20, Act::Look)]);
        self.does(who, act);
    }

    /// Two emulators of a kind had their own line, and one of them is back with the
    /// Switch. The other one comes there with progress of its own, and goes back to
    /// that line before its user has said which saves are to stay.
    fn leaves_unanswered(&mut self, who: usize, other: usize) {
        self.does(other, Act::Launch(Some(Side::Cloud)));
        self.story.steps.push(Step::plain(other, Act::Turn(Kind::Switch, false)));
        self.plays_on(other);
        if self.chance.in_100(70) {
            self.plays_on(0);
            self.story.steps.push(Step::plain(other, Act::Turn(Kind::Switch, true)));
            self.does(other, Act::Launch(Some(Side::Cloud)));
        }
        let forgets = self.chance.in_100(50);
        self.story.steps.extend(forgets.then_some(Step::plain(who, Act::AddAgain)));
        let save = self.save_like(40, who);
        self.story.steps.push(Step::plain(who, Act::Play(save)));
        self.does(who, Act::Sync(None));
        let act = Act::Turn(Kind::Switch, false);
        self.does(who, act);
    }

    /// Two others go on from what all of them had, each their own way, and nobody has
    /// chosen between those two. What is played here comes out just like one of them.
    /// Somebody may have seen that or not, the saves may have been gone before that, and
    /// the device may forget where it was. Then one of the two chooses, and plays on.
    fn gets_there_too(&mut self, who: usize, others: &[usize], away: [Act; 2]) {
        let first = self.chance.below(others.len());
        let (one, two) = (others[first], others[(first + 1) % others.len()]);
        let plain = |act: Act| Step::plain(who, act);
        let steams = self.story.devices[who].kind == Kind::Steam && !self.story.devices[who].synced;
        for n in [two, one, who] {
            self.story.steps.extend([Act::Launch(Some(Side::Cloud)), Act::Exit].map(|act| Step::plain(n, act)));
        }
        self.story.steps.push(Step::plain(one, away[0].clone()));
        let theirs = [one, two].map(|n| {
            let save = self.next_save(n);
            self.made.push(save.clone());
            self.story.steps.extend([Act::Launch(Some(Side::Cloud)), Act::Play(save.clone()), Act::Exit].map(|act| Step::plain(n, act)));
            save
        });
        self.story.steps.extend([away[1].clone(), Act::Background].map(|act| Step::plain(one, act)));
        // One of the two is asked later on, and isn't shown what is here. That is
        // mostly like the one they give up.
        let side = self.chance.one(&[(70, Side::Cloud), (30, Side::Own)]);
        let gives_up = usize::from(side == Side::Own);
        let like = &theirs[if self.chance.in_100(75) { gives_up } else { 1 - gives_up }];
        let (gone, seen, late) = (self.chance.in_100(20), self.chance.in_100(75), self.chance.in_100(50));
        self.story.steps.extend(gone.then(|| plain(Act::Delete)));
        if seen {
            self.does(who, Act::Launch(gone.then_some(Side::Own)));
        }
        let save = format!("{}={like}", self.next_save(who));
        self.made.push(save.clone());
        self.story.steps.push(plain(Act::Play(save)));
        self.does(who, Act::Exit);
        self.story.steps.extend((steams && !late).then(|| plain(Act::ToSync)));
        let then = self.chance.one(&[(60, None), (20, Some(Act::Launch(None))), (20, Some(Act::AddAgain))]);
        self.story.steps.extend(then.map(plain));
        self.story.steps.push(Step::plain(one, Act::Sync(Some(side))));
        if self.chance.in_100(80) {
            self.plays_on(one);
        }
        self.story.steps.extend((steams && late).then(|| plain(Act::ToSync)));
    }

    fn plays_alone(&mut self, who: usize, side: Option<Side>) {
        self.does(who, Act::Launch(side));
        let save = self.save_like(75, who);
        self.story.steps.push(Step::plain(who, Act::Play(save)));
        self.does(who, Act::Exit);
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

    /// What was played on one device gets to another one before it is in the
    /// cloud: Steam brings it, or somebody copies it by hand, while others may
    /// have played on as well. Whether it is played on there or not, somebody
    /// goes back to the save from before that. Then it comes from where it was
    /// played as well, and maybe what that device had before it.
    fn spreads(&mut self, who: usize) {
        let steams = self.steams();
        let all = self.story.devices.len();
        let saves = |n: usize| self.story.devices[n].kind.saves();
        let other = (1..all).map(|n| (who + n) % all).find(|&n| saves(n) == saves(who));
        let (pair, by_hand) = match steams[..] {
            [one, two, ..] if self.chance.in_100(60) => (Some((one, two)), false),
            _ => (other.map(|other| (who, other)), true),
        };
        let (Some((from, to)), Some(save)) = (pair, self.made.last().cloned()) else { return self.goes_back(who) };
        let (from, to) = if self.chance.in_100(50) { (from, to) } else { (to, from) };
        let others: Vec<usize> = (0..all).filter(|&n| n != from && n != to && saves(n) == saves(from)).collect();
        if by_hand && self.chance.in_100(35) {
            return self.swaps_away(from, to);
        }
        if by_hand && !others.is_empty() && self.chance.in_100(35) {
            return self.swaps_by_hand(from, to, &others);
        }
        let both_wait = self.chance.in_100(30);
        if both_wait {
            self.story.steps.push(Step::plain(from, Act::Pause(true)));
        }
        self.does(from, Act::Launch(None));
        self.does(from, Act::Exit);
        if !both_wait {
            self.story.steps.push(Step::plain(from, Act::Pause(true)));
        }
        let played = self.new_save(from);
        self.story.steps.extend([Act::Launch(None), Act::Play(played.clone()), Act::Exit].map(|act| Step::plain(from, act)));
        let [by, then, plays] = [(); 3].map(|()| (from + 1 + self.chance.below(all - 1)) % all);
        if by_hand {
            if self.chance.in_100(50) {
                self.plays_on(plays);
            }
            self.story.steps.push(Step::plain(to, Act::Bring(played)));
            match self.chance.below(100) {
                0..=24 => self.does(to, Act::Launch(Some(Side::Cloud))),
                25..=34 => self.does(to, Act::Exit),
                35..=44 => self.does(to, Act::Keep),
                45..=54 => {
                    self.story.steps.push(Step::plain(to, Act::Bring(save.clone())));
                    self.does(to, Act::Exit);
                }
                55..=74 => self.plays_on(to),
                _ => {}
            }
        } else {
            self.does(to, Act::Launch(None));
            if self.chance.in_100(60) {
                let play = self.play(to);
                self.story.steps.push(play);
            }
            self.does(to, Act::Exit);
        }
        self.does(by, Act::Restore(save));
        self.story.steps.push(Step::plain(from, Act::Pause(false)));
        self.does(from, Act::Background);
        self.does(then, Act::Launch(Some(Side::Own)));
    }

    /// What was played on one device is played on on another one, and gets to a
    /// third by hand before it is in the cloud. The user there puts back the save
    /// from before that, which this device may not have had yet. It can have come
    /// to the cloud from somebody it was brought to first, who saw nobody play it.
    fn swaps_by_hand(&mut self, from: usize, to: usize, others: &[usize]) {
        let player = others[self.chance.below(others.len())];
        let first = others.iter().copied().find(|&n| n != player && self.chance.in_100(70));
        if self.chance.in_100(60) {
            self.does(to, Act::Launch(None));
            self.does(to, Act::Exit);
        }
        if first.is_some() {
            self.story.steps.push(Step::plain(from, Act::Pause(true)));
        }
        self.plays_on(from);
        let Some(save) = self.made.last().cloned() else { return };
        if let Some(first) = first {
            if self.chance.in_100(50) {
                self.story.steps.push(Step::plain(first, Act::Bring(save.clone())));
            }
            self.does(first, Act::Launch(None));
            self.does(first, Act::Exit);
        }
        self.does(player, Act::Launch(Some(Side::Cloud)));
        self.story.steps.push(Step::plain(player, Act::Offline));
        let played = self.new_save(player);
        self.story.steps.push(Step::plain(player, Act::Play(played.clone())));
        self.does(player, Act::Exit);
        if first.is_some() {
            self.story.steps.push(Step::plain(from, Act::Pause(false)));
            self.does(from, Act::Background);
        }
        if self.chance.in_100(70) {
            self.story.steps.push(Step::plain(to, Act::Offline));
        }
        // Or while the game is open there.
        if self.chance.in_100(30) {
            self.does(to, Act::Launch(Some(Side::Own)));
        }
        self.story.steps.push(Step::plain(to, Act::Bring(played)));
        if self.chance.in_100(30) {
            self.does(to, Act::Exit);
        }
        self.story.steps.push(Step::plain(to, Act::Bring(save)));
        match self.chance.below(100) {
            0..=39 => self.does(to, Act::Keep),
            40..=69 => self.does(to, Act::Exit),
            70..=79 => self.plays_on(to),
            _ => {}
        }
        for n in [to, player] {
            self.story.steps.push(Step::plain(n, Act::Online));
            self.does(n, Act::Background);
        }
        self.does(player, Act::Launch(Some(Side::Own)));
    }

    /// What was played on one device, and is in the cloud, gets by hand to another
    /// one that can't look there. That may have played on as well. The user there
    /// puts back what they had, or plays on, and leaves the game each time: what
    /// waits then says nothing of the version in the cloud.
    fn swaps_away(&mut self, from: usize, to: usize) {
        self.plays_on(to);
        self.plays_on(from);
        let Some(played) = self.made.last().cloned() else { return };
        self.story.steps.push(Step::plain(to, Act::Offline));
        let mut before = self.made[self.made.len() - 2].clone();
        if self.chance.in_100(35) {
            self.plays_on(to);
            before.clone_from(&self.made[self.made.len() - 1]);
        }
        for save in [played, before] {
            let watched = self.chance.in_100(50);
            if watched {
                self.does(to, Act::Launch(Some(Side::Own)));
            }
            self.story.steps.push(Step::plain(to, Act::Bring(save)));
            if !watched && self.chance.in_100(50) {
                self.does(to, Act::Launch(Some(Side::Own)));
            }
            self.does(to, Act::Exit);
            if self.chance.in_100(20) {
                self.plays_on(to);
                break;
            }
        }
        self.story.steps.push(Step::plain(to, Act::Online));
        self.does(to, Act::Background);
        self.does(from, Act::Launch(None));
    }

    /// The devices that leave the saves to Steam from the start.
    fn steams(&self) -> Vec<usize> {
        let kept = |(n, w): (usize, &Who)| (w.kind == Kind::Steam && !w.synced).then_some(n);
        self.story.devices.iter().enumerate().filter_map(kept).collect()
    }

    /// The device sleeps with the game open. Others may have played until it wakes
    /// up, or gone back to an older save, and it may hear of that.
    fn sleeps(&mut self, who: usize) {
        let all = self.story.devices.len();
        let [plays, goes_back] = [(); 2].map(|()| self.chance.below(all));
        if plays != who && self.chance.in_100(50) {
            self.plays_on(plays);
        }
        if goes_back != who && !self.made.is_empty() && self.chance.in_100(30) {
            let save = self.made[self.chance.below(self.made.len())].clone();
            self.does(goes_back, Act::Restore(save));
        }
        if self.chance.in_100(40) {
            self.does(who, Act::Background);
        }
        self.does(who, Act::Sleep);
    }

    /// Two leave the saves to Steam. While the game is open on the one, it is
    /// played on on the other, and somebody goes back to the save from before
    /// that. The first one may hear of it. Then it sleeps, Steam brings it what
    /// they gave up, and it is played on. The cloud can have been away until then,
    /// from the one before that as well.
    fn comes_asleep(&mut self) {
        let steams = self.steams();
        let sleeper = steams[self.chance.below(steams.len())];
        let others: Vec<usize> = steams.into_iter().filter(|n| *n != sleeper).collect();
        let (other, all) = (others[self.chance.below(others.len())], self.story.devices.len());
        let by = (sleeper + 1 + self.chance.below(all - 1)) % all;
        let late = self.chance.in_100(40);
        if late {
            self.story.steps.push(Step::plain(sleeper, Act::Pause(true)));
        }
        if self.chance.in_100(75) {
            self.plays_on(sleeper);
        }
        self.does(other, Act::Launch(None));
        self.does(sleeper, Act::Launch(None));
        let Some(save) = self.made.last().cloned() else { return };
        for _ in 0..=self.chance.below(2) {
            let play = self.play(other);
            self.story.steps.push(play);
            self.does(other, Act::Exit);
        }
        if late {
            self.story.steps.push(Step::plain(sleeper, Act::Pause(false)));
            self.does(sleeper, Act::Background);
        }
        let act = self.chance.one(&[(60, Act::Restore(save)), (20, Act::Launch(Some(Side::Own))), (20, Act::Launch(Some(Side::Cloud)))]);
        self.does(by, act);
        if self.chance.in_100(70) {
            self.does(sleeper, Act::Background);
        }
        self.does(sleeper, Act::Sleep);
        if self.chance.in_100(90) {
            let play = self.play(sleeper);
            self.story.steps.push(play);
        }
        self.does(sleeper, Act::Exit);
        self.does(by, Act::Launch(Some(Side::Own)));
    }

    /// The game is played, on what the cloud has.
    fn plays_on(&mut self, who: usize) {
        self.does(who, Act::Launch(Some(Side::Cloud)));
        let play = self.play(who);
        self.story.steps.push(play);
        self.does(who, Act::Exit);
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
pub const COMES_BY: [(&str, fn(&Ran) -> bool); 20] = [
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
    ("Steam brings what another device played, and it is played on", |ran| plays_what_steam_brings(ran, " launches")),
    ("the same while the device sleeps", |ran| plays_what_steam_brings(ran, " sleeps")),
    ("played on, and watched, while somebody went back to the saves from before that", |ran| ran.met.contains(&Met::Watched)),
    ("the same when nobody watched", |ran| ran.met.contains(&Met::Unwatched)),
    ("the same when the saves were gone, and the game was begun anew", |ran| ran.met.contains(&Met::Anew)),
    ("the same when nobody can tell that it isn't what they gave up", |ran| ran.met.contains(&Met::Unheard)),
    ("the same when it is what they gave up", |ran| ran.met.contains(&Met::GivenUp)),
    ("played at no version, and it came out just like an older one", |ran| ran.met.contains(&Met::Alike)),
    ("the same when the user had begun anew", |ran| ran.met.contains(&Met::AnewAlike)),
    ("it came out just like one of several newest ones, and somebody else chose", |ran| ran.met.contains(&Met::LikeOneOfSeveral)),
    ("other saves put there by hand, and then the ones from before that again", |ran| {
        let brings = ran.story.steps.iter().filter_map(|step| match step {
            Step::Do { who, act: Act::Bring(save), .. } => Some((*who, save)),
            _ => None,
        });
        let brought: Vec<(usize, &String)> = brings.collect();
        brought.windows(2).any(|two| two[0].0 == two[1].0 && two[0].1 != two[1].1)
    }),
    ("the same where the cloud can't be reached, and the game is left with each of them", |ran| {
        let next = |at: usize, act: &Act| match (at, act) {
            (6, _) => 6,
            (_, Act::Online) => 0,
            (0, Act::Offline) => 1,
            (1 | 2, Act::Bring(_)) => 2,
            (2, Act::Exit) => 3,
            (3 | 4, Act::Bring(_)) => 4,
            (4, Act::Exit) => 5,
            (5, _) => 6,
            _ => at,
        };
        let acts = |n: usize| {
            ran.story.steps.iter().filter_map(move |step| match step {
                Step::Do { who, act, .. } if *who == n => Some(act),
                _ => None,
            })
        };
        (0..ran.story.devices.len()).any(|n| acts(n).fold(0, next) == 6)
    }),
];

/// Whether Steam brings saves as a device does this, and they are played on
/// there.
fn plays_what_steam_brings(ran: &Ran, act: &str) -> bool {
    let brought = ran.log.iter().enumerate().filter(|(_, line)| line.contains("Steam brings "));
    brought.filter_map(|(at, line)| Some((at, line.split_once(' ')?.0))).any(|(at, who)| {
        let next = ran.log[at + 1..].iter().find_map(|line| line.strip_prefix(who));
        ran.log[at][who.len()..].starts_with(act) && next.is_some_and(|line| line.starts_with(" plays "))
    })
}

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
