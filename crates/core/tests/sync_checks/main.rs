//! The checks of syncing as a whole: a few devices with one game, the cloud
//! they share, and what must hold after every step, whatever happens.
//! docs/testing.md says how to run them, how to read what they find and what
//! they leave out.
//!
//! A [`story`] says who is there and what they do. It is told in a small
//! [`world`] of its own ([`run`]), where something can happen at any of the
//! [`moments`] of a step, and the [`rules`] are looked at after each. The
//! stories come from three places:
//!
//! - known.txt has the problems that are known and not solved yet, each with
//!   the shortest way to it ([`known`]).
//! - right.txt has what must go right: what earlier checks left out, and
//!   every problem that was solved.
//! - Any number is drawn by chance ([`walk`]). One that goes wrong in a way
//!   no known problem explains is made as short as possible ([`shrink`]).

mod known;
mod moments;
mod rules;
mod run;
mod shrink;
mod story;
mod walk;
mod world;

use run::{run, Ran};
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Instant;

/// How many stories are drawn by chance, unless `SYNC_STORIES` says so: in so
/// many, all that has to come by does ([`walk::COMES_BY`]). On Windows, where
/// files take several times as long, only the first of them are told. They go
/// the same way everywhere.
const STORIES: u64 = 800;
const ON_WINDOWS: u64 = 200;

/// What went wrong in a story, the story, and how it went step by step.
fn report(ran: &Ran) -> String {
    let wrong = ran.wrong.as_ref().map_or("Nothing is wrong.".to_string(), |(wrong, _)| format!("{}: {}", wrong.rule, wrong.what));
    format!("{wrong}\n\n{}\n{}\n", ran.story, ran.log.join("\n"))
}

#[test]
fn the_known_problems_are_still_there() {
    let mut all = Vec::new();
    for row in known::rows() {
        let mut says = |what: &str, ran: &Ran| all.push(format!("{} {}\n{what}\n{}", row.ticket, row.title, report(ran)));
        let ran = run(&row.story);
        match ran.wrong.as_ref().map(|(wrong, _)| wrong.rule) {
            None => says("It goes right now. Move the row to right.txt, without its second line and the marks.", &ran),
            Some(rule) if rule != row.breaks => says("It goes wrong in another way now.", &ran),
            Some(_) => {
                let right = run(&row.right);
                if right.wrong.is_some() {
                    says("It goes wrong without what the row says it takes, too.", &right);
                }
                let past = known::past(std::slice::from_ref(row), ran);
                if past.ran.wrong.is_some() {
                    says("The row doesn't explain its own story.", &past.ran);
                }
            }
        }
    }
    assert!(all.is_empty(), "known.txt isn't right any more (docs/testing.md):\n\n{}", all.join("\n\n"));
}

#[test]
fn what_has_to_go_right_does() {
    let mut all = Vec::new();
    for part in story::parts(include_str!("right.txt")) {
        let ran = story::read(part[1..].iter().copied()).map(|story| run(&story)).unwrap_or_else(|e| panic!("in right.txt, at {}: {e:#}", part[0]));
        if ran.wrong.is_some() {
            all.push(format!("{}\n{}", part[0], report(&ran)));
        }
    }
    assert!(all.is_empty(), "{}", all.join("\n\n"));
}

/// The numbers of the stories to draw: `SYNC_STORIES=20000` for so many, or
/// `SYNC_STORIES=936..937` for these.
fn numbers() -> Range<u64> {
    let Ok(text) = std::env::var("SYNC_STORIES") else { return 0..if cfg!(windows) { ON_WINDOWS } else { STORIES } };
    let read = |n: &str| n.trim().parse::<u64>().unwrap_or_else(|_| panic!("SYNC_STORIES is a number or a range, not {text:?}"));
    match text.split_once("..") {
        Some((from, to)) => read(from)..read(to),
        None => 0..read(&text),
    }
}

#[test]
fn stories_drawn_by_chance() {
    let (rows, numbers, start) = (known::rows(), numbers(), Instant::now());
    let next = AtomicU64::new(numbers.start);
    let (found, tally) = (Mutex::new(BTreeMap::new()), Mutex::new(BTreeMap::<String, usize>::new()));
    let count = |what: String| *tally.lock().unwrap().entry(what).or_default() += 1;
    let one_after_another = || {
        while let Some(n) = Some(next.fetch_add(1, Ordering::SeqCst)).filter(|n| numbers.contains(n)) {
            let ran = std::panic::catch_unwind(|| run(&walk::story(n))).unwrap_or_else(|_| panic!("story {n} can't be told"));
            walk::COMES_BY.iter().filter(|(_, comes_by)| comes_by(&ran)).for_each(|(what, _)| count(what.to_string()));
            let past = known::past(rows, ran);
            known::each(&past.rows).into_iter().for_each(|n| count(format!("{} {}", rows[n].ticket, rows[n].title)));
            if past.ran.wrong.is_some() {
                found.lock().unwrap().insert(n, past.ran);
            }
        }
    };
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(4, usize::from) {
            s.spawn(one_after_another);
        }
    });
    let (found, tally) = (found.into_inner().unwrap(), tally.into_inner().unwrap());
    println!("{} stories in {:.0?}. Of them came by", numbers.end - numbers.start, start.elapsed());
    tally.iter().for_each(|(what, times)| println!("{times:6} {what}"));

    // The first few, as short as they get.
    let mut short: BTreeMap<String, Vec<u64>> = BTreeMap::new();
    for (n, ran) in found.iter().take(5) {
        let ran = shrink::shrink(ran, &|ran| known::past(rows, ran.clone()).ran.wrong.is_some());
        short.entry(report(&ran)).or_default().push(*n);
    }
    let all: Vec<String> = short.into_iter().map(|(what, of)| format!("Story {of:?}:\n{what}")).collect();
    assert!(all.is_empty(), "{} stories go wrong in a way that known.txt doesn't have (docs/testing.md):\n\n{}", found.len(), all.join("\n\n"));
    if numbers.end - numbers.start >= STORIES {
        let missed = walk::COMES_BY.iter().map(|(what, _)| *what).find(|what| !tally.contains_key(*what));
        assert_eq!(missed, None, "no story came by this: what they do isn't drawn well (walk.rs)");
    }
}

/// Tells the stories in the file `SYNC_STORY`, with an empty line between two,
/// and shows how they go. `SYNC_MOMENTS=1`: and the moments of every step.
#[test]
#[ignore = "for a story of your own: SYNC_STORY=<file>"]
fn tell() {
    let file = std::env::var("SYNC_STORY").expect("SYNC_STORY says which file the story is in");
    let rows = known::rows();
    for part in story::parts(&std::fs::read_to_string(&file).unwrap()) {
        let ran = run(&story::read(part).unwrap());
        println!("{}", report(&ran));
        if std::env::var_os("SYNC_MOMENTS").is_some() {
            for (step, seen) in ran.story.steps.iter().zip(&ran.seen) {
                let all: Vec<String> = seen.iter().map(|(_, when)| when.to_string()).collect();
                println!("{}:\n    {}", story::told(step, &ran.story.devices), all.join("\n    "));
            }
        }
        for n in known::each(&known::past(rows, ran).rows) {
            println!("It has a known problem: {} {}", rows[n].ticket, rows[n].title);
        }
        println!("{}", "=".repeat(60));
    }
}
