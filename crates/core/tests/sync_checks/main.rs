//! The checks of syncing as a whole: a few devices with one game, the cloud
//! they share, and what must hold after every step, whatever happens.
//! docs/testing.md says how to run them, how to read what they find and what
//! they leave out.
//!
//! A [`story`] says who is there and what they do. It is told in a small
//! [`world`] of its own ([`run`]), where something can happen at any of the
//! [`moments`] of a step, and the [`rules`] are looked at after each. The
//! stories come from five places:
//!
//! - known.txt has the problems that are known and not solved yet, each with
//!   the shortest way to it ([`known`]).
//! - right.txt has what must go right: what earlier checks left out, and
//!   every problem that was solved.
//! - Any number is drawn by chance ([`walk`]). One that goes wrong in a way
//!   no known problem explains is made as short as possible ([`shrink`]).
//! - scenes.txt has an operation each, to be tried at every moment it has with
//!   everything that can happen there ([`scenes`]). ways.txt says which of
//!   that goes wrong, by which known problem ([`ways`]).
//! - table.md has every way into a sync, for every way a device can stand
//!   with the cloud ([`table`]).
//!
//! Some of the devices can still have the released 1.1.1 ([`old`]). That takes
//! a program of its own, so it is only tried when asked for. What is known of
//! it, and what must go right with it, has lists of its own in old/.

mod known;
mod moments;
mod old;
mod rules;
mod run;
mod scenes;
mod shrink;
mod story;
mod table;
mod talk;
mod walk;
mod ways;
mod world;

use known::Row;
use run::{run, Ran};
use scenes::Way;
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Instant;
use story::{Act, Step, Story};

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

/// What a story says happens at a moment that never came.
fn never_came(story: &Story, ran: &Ran) -> Option<String> {
    let step = story.steps.iter().find(|step| !ran.story.steps.contains(step))?;
    Some(format!("There is no such moment any more: {}", story::told(step, &story.devices)))
}

#[test]
fn the_known_problems_are_still_there() {
    let all = not_so(known::rows());
    assert!(all.is_empty(), "known.txt isn't right any more (docs/testing.md):\n\n{}", all.join("\n\n"));
}

/// What isn't as these rows say.
fn not_so(rows: &[Row]) -> Vec<String> {
    let mut all = Vec::new();
    for row in rows {
        let mut says = |what: &str, ran: &Ran| all.push(format!("{} {}\n{what}\n{}", row.ticket, row.title, report(ran)));
        let ran = run(&row.story);
        if let Some(what) = never_came(&row.story, &ran) {
            says(&what, &ran);
            continue;
        }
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
    all
}

#[test]
fn what_has_to_go_right_does() {
    let all = not_right(include_str!("right.txt"));
    assert!(all.is_empty(), "{}", all.join("\n\n"));
}

/// The stories of this list that don't go right.
fn not_right(list: &str) -> Vec<String> {
    let mut all = Vec::new();
    for part in story::parts(list) {
        let story = story::read(part[1..].iter().copied()).unwrap_or_else(|e| panic!("at {}: {e:#}", part[0]));
        let ran = run(&story);
        if ran.wrong.is_some() {
            all.push(format!("{}\n{}", part[0], report(&ran)));
        } else if let Some(what) = never_came(&story, &ran) {
            all.push(format!("{}\n{what}", part[0]));
        }
    }
    all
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

/// Does `one` for each of these numbers, as many at once as there are cores.
fn each_of(numbers: Range<u64>, one: impl Fn(u64) + Sync) {
    let next = AtomicU64::new(numbers.start);
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(4, usize::from) {
            s.spawn(|| {
                while let Some(n) = Some(next.fetch_add(1, Ordering::SeqCst)).filter(|n| numbers.contains(n)) {
                    one(n)
                }
            });
        }
    });
}

/// How often something happened, by what it is.
#[derive(Default)]
struct Tally(Mutex<BTreeMap<String, usize>>);

impl Tally {
    fn count(&self, what: impl ToString) {
        *self.0.lock().unwrap().entry(what.to_string()).or_default() += 1;
    }

    /// The problems a story had that are known, each once.
    fn known(&self, rows: &[Row], past: &known::Past) {
        past.rows().into_iter().for_each(|n| self.count(format!("{} {}", rows[n].ticket, rows[n].title)));
    }

    fn print(&self) {
        self.0.lock().unwrap().iter().for_each(|(what, times)| println!("{times:6} {what}"));
    }

    /// In so many stories, one at least comes by each of these.
    fn came_by(&self, all: &[(&str, fn(&Ran) -> bool)], numbers: &Range<u64>) {
        let tally = self.0.lock().unwrap();
        let missed = all.iter().map(|(what, _)| *what).find(|what| !tally.contains_key(*what));
        assert!(missed.is_none() || numbers.end - numbers.start < STORIES, "no story came by this, so they aren't drawn well (walk.rs): {missed:?}");
    }
}

#[test]
fn stories_drawn_by_chance() {
    let (rows, numbers, start) = (known::rows(), numbers(), Instant::now());
    let (found, tally) = (Mutex::new(BTreeMap::new()), Tally::default());
    each_of(numbers.clone(), |n| {
        let ran = std::panic::catch_unwind(|| run(&walk::story(n))).unwrap_or_else(|_| panic!("story {n} can't be told"));
        walk::COMES_BY.iter().filter(|(_, comes_by)| comes_by(&ran)).for_each(|(what, _)| tally.count(what));
        let past = known::past(rows, ran);
        tally.known(rows, &past);
        if past.ran.wrong.is_some() {
            found.lock().unwrap().insert(n, past.ran);
        }
    });
    let found = found.into_inner().unwrap();
    println!("{} stories in {:.0?}. Of them came by", numbers.end - numbers.start, start.elapsed());
    tally.print();

    // The first few, as short as they get.
    let mut short: BTreeMap<String, Vec<u64>> = BTreeMap::new();
    for (n, ran) in found.iter().take(5) {
        let ran = shrink::shrink(ran, &|ran| known::past(rows, ran.clone()).ran.wrong.is_some());
        short.entry(report(&ran)).or_default().push(*n);
    }
    let all: Vec<String> = short.into_iter().map(|(what, of)| format!("Story {of:?}:\n{what}")).collect();
    assert!(all.is_empty(), "{} stories go wrong in a way that known.txt doesn't have (docs/testing.md):\n\n{}", found.len(), all.join("\n\n"));
    tally.came_by(&walk::COMES_BY, &numbers);
}

/// The same with the real 1.1.1 on some of the devices ([`old`]). What goes
/// wrong at the same step when all of them have it can't be helped any more.
#[test]
#[ignore = "builds 1.1.1 first (docs/testing.md)"]
fn stories_with_an_old_version() {
    let rows = &[known::rows(), known::of_old()].concat();
    let (numbers, start) = (numbers(), Instant::now());
    let (found, tally) = (Mutex::new(BTreeMap::new()), Tally::default());
    let wrong = |ran: Ran| {
        let ran = known::past(rows, ran).ran;
        let (wrong, at) = ran.wrong?;
        let updates = |step: &&Step| matches!(step, Step::Do { act: Act::Update, .. });
        Some((wrong.rule, at - ran.story.steps.iter().take(at).filter(updates).count()))
    };
    let alone = |ran: &Ran| wrong(run(&walk::all_old(&ran.story)));
    each_of(numbers.clone(), |n| {
        let ran = std::panic::catch_unwind(|| run(&walk::with_old(n))).unwrap_or_else(|_| panic!("story {n} can't be told"));
        walk::COMES_BY_WITH_OLD.iter().filter(|(_, comes_by)| comes_by(&ran)).for_each(|(what, _)| tally.count(what));
        let past = known::past(rows, ran.clone());
        tally.known(rows, &past);
        let Some((said, _)) = &past.ran.wrong else { return };
        match alone(&ran) == wrong(ran) {
            true => println!("Story {n}, and with 1.1.1 alone as well: {}: {}", said.rule, said.what),
            false => drop(found.lock().unwrap().insert(n, past.ran)),
        }
    });
    let found = found.into_inner().unwrap();
    println!("{} stories in {:.0?}. Of them came by", numbers.end - numbers.start, start.elapsed());
    tally.print();
    let all: Vec<String> = found
        .iter()
        .take(5)
        .map(|(n, ran)| {
            let ran = shrink::shrink(ran, &|ran| wrong(ran.clone()).is_some_and(|this| alone(ran) != Some(this)));
            format!("Story {n}:\n{}", report(&ran))
        })
        .collect();
    assert!(all.is_empty(), "{} stories go wrong only with both versions (docs/testing.md):\n\n{}", found.len(), all.join("\n\n"));
    tally.came_by(&walk::COMES_BY_WITH_OLD, &numbers);
}

#[test]
#[ignore = "builds 1.1.1 first (docs/testing.md)"]
fn what_is_said_of_an_old_version_is_so() {
    let (known, right) = (not_so(known::of_old()), not_right(include_str!("old/right.txt")));
    assert!(known.is_empty(), "old/known.txt isn't right any more (docs/testing.md):\n\n{}", known.join("\n\n"));
    assert!(right.is_empty(), "{}", right.join("\n\n"));
}

/// Every moment of what is marked in scenes.txt, each with one thing that can
/// happen there, taken in turn; `SYNC_MOMENTS=all`: with each of them. What
/// goes wrong is what ways.txt says, no more and no less;
/// `SYNC_MOMENTS=write` writes that anew. `SYNC_SCENE`: only the scenes with
/// this in their title, and, unless the list is written, whatever happens with
/// this in it.
#[test]
#[cfg_attr(windows, ignore = "takes minutes there, and goes the same way as on Linux")]
fn nothing_goes_wrong_at_any_moment() {
    let (rows, start) = (known::rows(), Instant::now());
    let which = std::env::var("SYNC_MOMENTS").unwrap_or_default();
    let (all, write) = (which == "all" || which == "write", which == "write");
    let only = std::env::var("SYNC_SCENE").unwrap_or_default();
    let (scenes, mut ways) = (scenes::scenes(), Vec::new());
    for (n, scene) in scenes.iter().enumerate() {
        let past = &scene.past.ran;
        assert!(past.wrong.is_none(), "in scenes.txt, {} goes wrong when nothing happens:\n{}", scene.title, report(past));
        let picked = |way: &Way| scene.title.contains(&only) || (!write && way.trouble.contains(&only));
        ways.extend(scene.ways(n, all).into_iter().filter(picked));
    }
    // A line of the list that isn't right any more says less than what goes
    // wrong now: that comes first.
    let list = (!write).then(|| ways::List::read(&scenes));

    // What every way is wrong by, and how it went when that isn't known, or
    // isn't what the list says.
    let (came, new, other) = (Mutex::new(BTreeMap::new()), Mutex::new(BTreeMap::new()), Mutex::new(BTreeMap::new()));
    let tally = Tally::default();
    each_of(0..ways.len() as u64, |n| {
        let way = &ways[n as usize];
        let ran = run(&way.story);
        let past = known::past(rows, ran.clone());
        tally.known(rows, &past);
        let by = ways::by(&past);
        if past.ran.wrong.is_some() {
            new.lock().unwrap().insert(n as usize, past.ran);
        } else if matches!(&list, Some(Ok(list)) if list.at(way) != by) {
            other.lock().unwrap().insert(n as usize, ran);
        }
        came.lock().unwrap().insert(n as usize, by);
    });
    println!("{} ways in {:.0?}. Of them came by", ways.len(), start.elapsed());
    tally.print();

    // One of each, and at which moments the others come.
    let mut all: BTreeMap<String, Vec<(usize, Ran)>> = BTreeMap::new();
    for (n, ran) in new.into_inner().unwrap() {
        let rule = ran.wrong.as_ref().map(|(wrong, _)| wrong.rule).unwrap();
        all.entry(format!("{}: {rule}", scenes[ways[n].scene].title)).or_default().push((n, ran));
    }
    let all: Vec<String> = all
        .into_iter()
        .map(|(what, these)| {
            let at: Vec<&str> = these.iter().map(|(n, _)| ways[*n].trouble.as_str()).collect();
            format!("{what}, {} times: at {}\n{}", these.len(), at.join("; at "), report(&these[0].1))
        })
        .collect();
    assert!(all.is_empty(), "this goes wrong in a way that known.txt doesn't have (docs/testing.md):\n\n{}", all.join("\n\n"));

    let came: Vec<(&Way, ways::By)> = came.into_inner().unwrap().into_iter().map(|(n, by)| (&ways[n], by)).collect();
    let Some(list) = list else { return ways::write(&scenes, &came).unwrap() };
    let list = list.unwrap_or_else(|e| panic!("{e:#}\n\n{ANEW}"));
    let other = other.into_inner().unwrap();
    let all: Vec<String> = list
        .different(&scenes, &came)
        .into_iter()
        .map(|(what, first)| {
            // None: when nothing happens.
            let ran = match first {
                Some(first) => other.iter().find(|(n, _)| std::ptr::eq(&ways[**n], first)).map(|(_, ran)| report(ran)),
                None => None,
            };
            format!("{what}\n\n{}", ran.unwrap_or_default())
        })
        .collect();
    assert!(all.is_empty(), "ways.txt isn't right any more (docs/testing.md). {ANEW}\n\n{}", all.join("\n\n"));
}

/// What to do when the list of the ways isn't what comes of them.
const ANEW: &str = "When all of that is meant to be, SYNC_MOMENTS=write writes the list anew, and git shows what is different.";

/// What stands in table.md is what happens. `SYNC_TABLE=write` writes it
/// anew, to see in the diff what a change changes.
#[test]
#[cfg_attr(windows, ignore = "goes the same way as on Linux")]
fn the_table_is_right() {
    const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/sync_checks/table.md");
    let (rows, stories, start) = (known::rows(), table::stories(), Instant::now());
    let went = Mutex::new(BTreeMap::new());
    each_of(0..stories.len() as u64, |n| {
        let cell = table::went(rows, &stories[n as usize]);
        went.lock().unwrap().insert(n, cell);
    });
    let went: Vec<table::Went> = went.into_inner().unwrap().into_values().collect();
    println!("{} cells in {:.0?}", stories.len(), start.elapsed());
    let wrong: Vec<String> = went.iter().filter_map(|went| went.wrong.as_ref()).map(report).collect();
    assert!(wrong.is_empty(), "{} cells go wrong in a way that known.txt doesn't have (docs/testing.md):\n\n{}", wrong.len(), wrong.join("\n\n"));
    let told = table::told(&went);
    let text = table::written(&told);
    if std::env::var("SYNC_TABLE").is_ok_and(|what| what == "write") {
        std::fs::write(FILE, text).unwrap();
        return;
    }
    let is = include_str!("table.md").replace("\r\n", "\n");
    if is != text {
        let was = table::read(&is);
        let changed = told.iter().enumerate().filter(|(n, now)| was.get(*n) != Some(now));
        let changed: Vec<String> = changed.map(|(n, now)| format!("{}: {:?} -> {now:?}", table::place(n), was.get(n).map_or("", String::as_str))).collect();
        panic!("table.md isn't what happens any more (docs/testing.md):\n\n{}", changed.join("\n"));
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
        let (mut story, moments) = (story::read(part).unwrap(), std::env::var_os("SYNC_MOMENTS").is_some());
        if moments {
            story = (0..story.steps.len()).fold(story, run::named);
        }
        let ran = run(&story);
        println!("{}", report(&ran));
        if moments {
            for (step, seen) in ran.story.steps.iter().zip(&ran.seen) {
                let all: Vec<String> = seen.iter().map(|(_, when)| when.to_string()).collect();
                println!("{}:\n    {}", story::told(step, &ran.story.devices), all.join("\n    "));
            }
        }
        for n in known::past(rows, ran).rows() {
            println!("It has a known problem: {} {}", rows[n].ticket, rows[n].title);
        }
        println!("{}", "=".repeat(60));
    }
}
