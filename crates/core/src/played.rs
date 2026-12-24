//! Which games are being played.
//!
//! [`Playing`] is one look, for whoever is about to read or write saves: a
//! launch wrapper handles the game, one of its programs runs, or Steam says
//! it runs (a Steam plugin says so with every poll,
//! [`crate::localapi::plugin::Running`]). Steam knows what a program's name
//! doesn't tell: a game started by a launcher, one whose program is called
//! something else, a Windows game whose process can't be read.
//!
//! [`Played`] follows games over time, for a background that does what is
//! due after them: the sessions that start without the launch wrapper (a
//! wrapper does all of that itself), when they began and when they ended.
//! Where Steam says so, that is what counts for a game it started: it ends
//! when Steam says it ended, whatever program of its is left open.

use crate::catchup::{self, Wrapper};
use crate::config::GameEntry;
use crate::localapi::plugin::Running;
use crate::playtime::Via;
use crate::process;
use chrono::{DateTime, Duration, Utc};
use std::collections::{HashMap, HashSet};

/// One look at what is being played here, for any number of games.
pub struct Playing {
    procs: Vec<String>,
    steam: Running,
}

impl Playing {
    pub fn look() -> Playing {
        Playing { procs: process::process_names(), steam: Running::load() }
    }

    /// The game is being played: through the launch wrapper, or started any
    /// other way.
    pub fn of(&self, g: &GameEntry) -> bool {
        catchup::wrapper(&g.key) == Wrapper::Running || self.without_wrapper(g)
    }

    /// One of the game's programs runs, or Steam says that it does.
    pub fn without_wrapper(&self, g: &GameEntry) -> bool {
        self.program(g) || self.by_steam(g)
    }

    /// Steam says that it runs the game.
    pub fn by_steam(&self, g: &GameEntry) -> bool {
        self.steam.says(g) == Some(true)
    }

    fn program(&self, g: &GameEntry) -> bool {
        catchup::watch_names(g).iter().any(|n| self.procs.contains(n))
    }

    /// A program called `name` runs.
    pub fn runs(&self, name: &str) -> bool {
        self.procs.contains(&name.to_lowercase())
    }
}

/// Whether the game is being played ([`Playing`], for one game).
pub fn now(g: &GameEntry) -> bool {
    Playing::look().of(g)
}

/// A game being played, from its start on. Time the device slept meanwhile
/// isn't play: a handheld is put to sleep with the game open, for a night.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sitting {
    pub since: DateTime<Utc>,
    pub asleep: Duration,
}

impl Sitting {
    pub fn new(since: DateTime<Utc>) -> Sitting {
        Sitting { since, asleep: Duration::zero() }
    }

    /// The device slept for `d` ([`process::rest`]).
    pub fn slept(&mut self, d: std::time::Duration) {
        self.asleep += Duration::from_std(d).unwrap_or_else(|_| Duration::zero());
    }

    /// How long the game was played up to `end`.
    pub fn played(&self, end: DateTime<Utc>) -> Duration {
        (end - self.since - self.asleep).max(Duration::zero())
    }
}

/// How it is known that a game is being played.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum By {
    /// A launch wrapper handles it.
    Wrapper,
    /// Steam says so.
    Steam,
    /// One of its programs runs.
    Program,
}

#[derive(Debug, Clone, Copy)]
struct Up {
    by: By,
    sitting: Sitting,
}

/// What one look goes by.
pub struct Signs<'a> {
    /// A launch wrapper handles the game.
    pub wrapper: &'a dyn Fn(&str) -> bool,
    /// What Steam says about it; `None`: nobody says.
    pub steam: &'a dyn Fn(&GameEntry) -> Option<bool>,
    /// Whether one of its programs runs; `None`: not looked at this time.
    pub program: Option<&'a dyn Fn(&GameEntry) -> bool>,
}

/// What one look found.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// Games seen started without the launch wrapper.
    pub started: Vec<String>,
    /// Games played without it that ended, and whether Steam ran them.
    pub ended: Vec<(String, Sitting, Via)>,
    /// The look before was a moment ago ([`Look::just_ended`]).
    steady: bool,
}

impl Look {
    /// The sessions of [`Look::ended`] that have only just ended, by their game
    /// and when they began. None after a gap (the device slept, or another
    /// program looked instead): they may have been over since any time in it.
    pub fn just_ended(&self) -> impl Iterator<Item = (&str, DateTime<Utc>)> {
        self.ended.iter().filter(|_| self.steady).map(|(key, sitting, _)| (key.as_str(), sitting.since))
    }
}

/// Looks further apart than this left a gap.
const LOOKS_APART: i64 = 30;

/// Games being played, followed from look to look.
#[derive(Default)]
pub struct Played {
    up: HashMap<String, Up>,
    /// Steam said these run at the last look, and no wrapper was there: it
    /// may be about to be (it takes a moment to leave its mark).
    coming: HashMap<String, DateTime<Utc>>,
    /// These ended while a program of theirs may still run (a crash
    /// reporter, a launcher left open): not played again until it is gone.
    left: HashSet<String>,
    /// The last look.
    last: Option<DateTime<Utc>>,
}

impl Played {
    /// The games being played now, through the wrapper or not.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.up.keys().map(String::as_str)
    }

    /// The ones played without the wrapper, and since when.
    pub fn unwrapped(&self) -> impl Iterator<Item = (&str, DateTime<Utc>)> {
        self.up.iter().filter(|(_, u)| u.by != By::Wrapper).map(|(k, u)| (k.as_str(), u.sitting.since))
    }

    /// Since when a game is being played.
    pub fn sitting(&self, key: &str) -> Option<Sitting> {
        self.up.get(key).map(|u| u.sitting)
    }

    /// The device slept for `d` since the last look.
    pub fn slept(&mut self, d: std::time::Duration) {
        self.up.values_mut().for_each(|u| u.sitting.slept(d));
        self.last = None;
    }

    /// A look at `games` at the time `now`.
    pub fn look(&mut self, games: &[GameEntry], now: DateTime<Utc>, signs: &Signs) -> Look {
        let lately = Duration::zero()..Duration::seconds(LOOKS_APART);
        let mut out = Look { steady: self.last.is_some_and(|last| lately.contains(&(now - last))), ..Look::default() };
        self.last = Some(now);
        for g in games {
            self.one(g, now, signs, &mut out);
        }
        let here = |k: &String| games.iter().any(|g| g.key == *k);
        self.up.retain(|k, _| here(k));
        self.coming.retain(|k, _| here(k));
        self.left.retain(here);
        out
    }

    fn one(&mut self, g: &GameEntry, now: DateTime<Utc>, signs: &Signs, out: &mut Look) {
        let key = &g.key;
        let was = self.up.get(key).copied();
        if (signs.wrapper)(key) {
            self.coming.remove(key);
            self.up.insert(key.clone(), Up { by: By::Wrapper, sitting: was.map_or(Sitting::new(now), |u| u.sitting) });
            return;
        }
        let steam = (signs.steam)(g);
        let program = signs.program.map(|p| p(g));
        match was {
            // The wrapper is done with the game; what is left of it ends quietly.
            Some(Up { by: By::Wrapper, .. }) => {
                if !steam.or(program).unwrap_or(true) {
                    self.end(key, program);
                }
            }
            Some(Up { by: By::Steam, sitting }) => match (steam, program) {
                (Some(true), _) => {}
                (Some(false), _) | (None, Some(false)) => {
                    self.end(key, program);
                    out.ended.push((key.clone(), sitting, Via::Steam));
                }
                // Nobody says any more (Steam or the plugin is gone), and a program of it runs.
                (None, Some(true)) => {
                    self.up.insert(key.clone(), Up { by: By::Program, sitting });
                }
                (None, None) => {}
            },
            Some(Up { by: By::Program, sitting }) => {
                if steam == Some(true) {
                    self.up.insert(key.clone(), Up { by: By::Steam, sitting });
                } else if program == Some(false) {
                    self.end(key, program);
                    out.ended.push((key.clone(), sitting, Via::Direct));
                }
            }
            None if steam == Some(true) => {
                // The second look in a row: no wrapper came.
                match self.coming.get(key).copied() {
                    Some(since) => self.start(key, By::Steam, since, out),
                    None => {
                        self.coming.insert(key.clone(), now);
                    }
                }
            }
            None => {
                self.coming.remove(key);
                match program {
                    Some(true) if !self.left.contains(key) => self.start(key, By::Program, now, out),
                    Some(false) => {
                        self.left.remove(key);
                    }
                    _ => {}
                }
            }
        }
    }

    fn start(&mut self, key: &str, by: By, since: DateTime<Utc>, out: &mut Look) {
        self.coming.remove(key);
        self.left.remove(key);
        self.up.insert(key.to_string(), Up { by, sitting: Sitting::new(since) });
        out.started.push(key.to_string());
    }

    fn end(&mut self, key: &str, program: Option<bool>) {
        self.up.remove(key);
        if program != Some(false) {
            self.left.insert(key.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(key: &str) -> GameEntry {
        GameEntry { key: key.into(), ..Default::default() }
    }

    fn at(secs: i64) -> DateTime<Utc> {
        DateTime::<Utc>::UNIX_EPOCH + Duration::seconds(secs)
    }

    /// A look at one game: whether the wrapper is there, what Steam says,
    /// whether a program of it runs (`None`: not looked at).
    fn look(p: &mut Played, secs: i64, wrapper: bool, steam: Option<bool>, program: Option<bool>) -> (bool, Option<i64>) {
        let runs = move |_: &GameEntry| program == Some(true);
        let looked: Option<&dyn Fn(&GameEntry) -> bool> = if program.is_some() { Some(&runs) } else { None };
        let l = p.look(&[game("g")], at(secs), &Signs { wrapper: &|_| wrapper, steam: &|_| steam, program: looked });
        (!l.started.is_empty(), l.ended.first().map(|(_, s, _)| s.since.timestamp()))
    }

    #[test]
    fn a_program_tells_where_steam_says_nothing() {
        let mut p = Played::default();
        assert_eq!(look(&mut p, 0, false, None, Some(false)), (false, None));
        assert_eq!(look(&mut p, 10, false, None, Some(true)), (true, None));
        // Said once; not looked at in between.
        assert_eq!(look(&mut p, 15, false, None, None), (false, None));
        assert_eq!(look(&mut p, 20, false, None, Some(true)), (false, None));
        assert_eq!(p.keys().collect::<Vec<_>>(), vec!["g"]);
        assert_eq!(look(&mut p, 30, false, None, Some(false)), (false, Some(10)));
        assert_eq!(look(&mut p, 40, false, None, Some(false)), (false, None));
        assert!(p.keys().next().is_none());
    }

    #[test]
    fn steams_word_counts_for_a_game_it_started() {
        let mut p = Played::default();
        // No program is called like the game (a launcher starts it).
        assert_eq!(look(&mut p, 0, false, Some(true), None), (false, None), "a wrapper may be about to come");
        assert_eq!(look(&mut p, 5, false, Some(true), Some(false)), (true, None));
        assert_eq!(look(&mut p, 10, false, Some(true), Some(false)), (false, None));
        // Steam says it ended: whatever is left open of it, since the first look.
        assert_eq!(look(&mut p, 60, false, Some(false), Some(true)), (false, Some(0)));
        assert_eq!(look(&mut p, 65, false, Some(false), Some(true)), (false, None), "what is left open isn't a new session");
        assert_eq!(look(&mut p, 70, false, Some(false), Some(false)), (false, None));
        // Started outside Steam then: its program tells.
        assert_eq!(look(&mut p, 80, false, Some(false), Some(true)), (true, None));
        assert_eq!(look(&mut p, 90, false, Some(false), Some(false)), (false, Some(80)));
    }

    #[test]
    fn a_wrapper_that_comes_after_steam_says_so_does_the_rest() {
        let mut p = Played::default();
        assert_eq!(look(&mut p, 0, false, Some(true), None), (false, None));
        assert_eq!(look(&mut p, 5, true, Some(true), None), (false, None));
        assert_eq!(look(&mut p, 10, true, Some(true), Some(true)), (false, None));
        // The wrapper is done while Steam still sees the last process.
        assert_eq!(look(&mut p, 60, false, Some(true), Some(false)), (false, None));
        assert_eq!(look(&mut p, 65, false, Some(false), None), (false, None));
        assert!(p.keys().next().is_none());
        // Without Steam's word, as long as a program of it runs.
        assert_eq!(look(&mut p, 100, true, None, None), (false, None));
        assert_eq!(look(&mut p, 110, false, None, Some(true)), (false, None));
        assert_eq!(p.keys().count(), 1);
        assert_eq!(look(&mut p, 120, false, None, Some(false)), (false, None));
        assert!(p.keys().next().is_none());
    }

    #[test]
    fn steam_gone_in_between() {
        let mut p = Played::default();
        look(&mut p, 0, false, Some(true), None);
        assert_eq!(look(&mut p, 5, false, Some(true), None), (true, None));
        // The plugin is gone: kept until a look at the programs.
        assert_eq!(look(&mut p, 10, false, None, None), (false, None));
        assert_eq!(look(&mut p, 15, false, None, Some(true)), (false, None));
        // And back: the same session.
        assert_eq!(look(&mut p, 20, false, Some(true), Some(true)), (false, None));
        assert_eq!(look(&mut p, 25, false, Some(false), None), (false, Some(0)));
        // Gone together with the game.
        look(&mut p, 30, false, Some(true), None);
        assert_eq!(look(&mut p, 35, false, Some(true), None), (true, None));
        assert_eq!(look(&mut p, 40, false, None, Some(false)), (false, Some(30)));
        // A flicker of one look starts nothing.
        assert_eq!(look(&mut p, 50, false, Some(true), None), (false, None));
        assert_eq!(look(&mut p, 55, false, Some(false), None), (false, None));
        assert_eq!(look(&mut p, 60, false, Some(true), None), (false, None));
    }

    #[test]
    fn time_asleep_is_not_play() {
        let mut p = Played::default();
        p.slept(std::time::Duration::from_secs(50));
        look(&mut p, 0, false, None, Some(true));
        look(&mut p, 600, false, None, Some(true));
        // A night: the next look comes eight hours later.
        p.slept(std::time::Duration::from_secs(8 * 3600));
        look(&mut p, 600 + 8 * 3600, false, None, Some(true));
        let now = p.sitting("g").unwrap();
        assert_eq!((now.since, now.played(at(8 * 3600 + 660)).num_seconds()), (at(0), 660));
        let l = p.look(&[game("g")], at(8 * 3600 + 900), &Signs { wrapper: &|_| false, steam: &|_| Some(false), program: Some(&|_| false) });
        assert_eq!(l.ended, vec![("g".to_string(), Sitting { since: at(0), asleep: Duration::hours(8) }, Via::Direct)]);
        assert_eq!(l.ended[0].1.played(at(8 * 3600 + 900)), Duration::seconds(900));
        // A clock that was set back meanwhile: nothing, not less than nothing.
        assert_eq!(l.ended[0].1.played(at(-100)), Duration::zero());
        assert!(p.sitting("g").is_none());
    }

    #[test]
    fn what_ended_in_a_gap_has_not_just_ended() {
        // Seen running until 100, and gone at the look after that.
        let just_ended = |slept: bool, gone: i64| {
            let mut p = Played::default();
            look(&mut p, 0, false, None, Some(true));
            look(&mut p, 100, false, None, Some(true));
            if slept {
                p.slept(std::time::Duration::from_secs(1));
            }
            let l = p.look(&[game("g")], at(gone), &Signs { wrapper: &|_| false, steam: &|_| None, program: Some(&|_| false) });
            assert_eq!(l.ended.len(), 1);
            let just = l.just_ended().map(|(key, since)| (key.to_string(), since)).next();
            just
        };
        assert_eq!(just_ended(false, 105), Some(("g".to_string(), at(0))));
        assert_eq!(just_ended(false, 600), None, "another program looked meanwhile");
        assert_eq!(just_ended(true, 105), None, "the device slept");
        assert_eq!(just_ended(false, 10), None, "the clock was set back");
    }

    #[test]
    fn a_game_let_go_of_is_not_followed() {
        let mut p = Played::default();
        look(&mut p, 0, false, None, Some(true));
        let l = p.look(&[], at(5), &Signs { wrapper: &|_| false, steam: &|_| None, program: None });
        assert!(l.started.is_empty() && l.ended.is_empty());
        assert!(p.up.is_empty() && p.coming.is_empty() && p.left.is_empty());
    }
}
