//! Several programs at the same records, each a process of its own: they
//! write, read and mend at the same time, and any of them is ended at any
//! moment. All of them tell what they do in one file, line by line, and in
//! the end that must add up.

use super::*;
use ludonimbus_core::moment::{self, What};
use rand::{thread_rng, Rng};
use rusqlite::{Connection, TransactionBehavior};
use std::cell::Cell;
use std::collections::BTreeSet;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Whether the system says to a program that it has locks.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
enum Locks {
    Has,
    HasNone,
    /// Now this, now that, for each kind by itself.
    Either,
}

#[derive(serde::Serialize, serde::Deserialize)]
enum Does {
    /// Writes the next record of one game after the other, until it is ended.
    Writes,
    /// Reads them all, again and again.
    Lists,
    /// Has its turn with the records, and keeps it.
    Stays,
    /// Reads them all, mends them when they are broken, and writes the next
    /// record of each of these games.
    Mends { mine: Vec<usize>, known: BTreeMap<String, u64>, last: Numbers },
}

/// What everybody says, in the order in which it happened.
#[derive(Clone)]
struct Told {
    file: Arc<File>,
    who: usize,
}

impl Told {
    fn new(dir: &Path, who: usize) -> Told {
        Told { file: Arc::new(OpenOptions::new().append(true).create(true).open(dir.join("told")).unwrap()), who }
    }

    fn say(&self, what: &str) {
        // In one go: it is there whole, and after all that was said before.
        (&*self.file).write_all(format!("{} {what}\n", self.who).as_bytes()).unwrap();
    }
}

/// One of the programs. On its own it does nothing.
#[test]
fn one_of_them() {
    let Ok(does) = std::env::var("LEDGER_DOES") else { return };
    let (who, locks, does): (usize, Locks, Does) = serde_json::from_str(&does).unwrap();
    // It doesn't outlive the one that started it.
    std::thread::spawn(|| {
        let _ = std::io::stdin().read(&mut [0]);
        std::process::exit(0);
    });
    let told = Told::new(ludonimbus_core::paths::data_dir().parent().unwrap(), who);
    let (says, stays, inside) = (told.clone(), matches!(does, Does::Stays), Cell::new(false));
    let each = move |what, path: &Path| {
        let name = path.file_name().unwrap().to_string_lossy();
        if name.starts_with("sync.db") != inside.get() && !name.ends_with("guard") {
            inside.set(!inside.get());
            says.say(if inside.get() { "in" } else { "out" });
            if stays {
                loop {
                    std::thread::park();
                }
            }
        }
        match what == What::Lock && (locks == Locks::HasNone || locks == Locks::Either && thread_rng().gen_ratio(1, 3)) {
            true => Err(files::no_such_locks()),
            false => Ok(()),
        }
    };
    moment::watch(each, || match does {
        Does::Writes => loop {
            writes_next(&told, &key(thread_rng().gen_range(0..GAMES)), None).unwrap();
        },
        Does::Lists => loop {
            told.say("asks");
            let all = ledger::read_all().unwrap();
            told.say(&format!("sees {}", serde_json::to_string(&numbers(&all)).unwrap()));
            let revs = ledger::revs().unwrap();
            assert!(all.iter().all(|(key, row)| revs[key] >= row.rev));
        },
        Does::Stays => drop(ledger::read_all()),
        Does::Mends { mine, known, last } => {
            if let Err(trouble) = ledger::read_all() {
                assert!(matches!(trouble, Trouble::Broken(_)), "{trouble:?}");
                if ledger::mend(&known).unwrap().is_some() {
                    told.say("mended");
                }
            }
            for key in mine.into_iter().map(key) {
                writes_next(&told, &key, Some((known[&key], last[&key]))).unwrap();
            }
        }
    })
}

const GAMES: usize = 5;

/// Writes the next record of this game. `known`: which one the old files have,
/// when its record can be gone.
fn writes_next(told: &Told, key: &str, known: Option<(u64, u64)>) -> Result<(), Trouble> {
    loop {
        told.say("asks");
        let was = ledger::read(key)?;
        let n = was.as_ref().map_or(known.map_or(0, |(_, last)| last), |row| number(key, row));
        told.say(&format!("sees {}", serde_json::to_string(&Numbers::from([(key.to_string(), n)])).unwrap()));
        told.say(&format!("tries {key} {}", n + 1));
        let start = Instant::now();
        match ledger::write(key, was.map(|row| row.rev), known.map_or(0, |(rev, _)| rev), &record(key, n + 1)) {
            Ok(rev) => {
                told.say(&format!("did {key} {} {rev} {}", n + 1, start.elapsed().as_millis()));
                return Ok(());
            }
            Err(Trouble::Changed) => told.say("didn't"),
            Err(e) => return Err(e),
        }
    }
}

/// The programs that are at work in a folder, `data` in this one.
struct Programs<'a> {
    dir: &'a Path,
    all: Vec<(usize, Child)>,
    started: usize,
    told: Told,
}

impl Programs<'_> {
    fn new(dir: &Path) -> Programs<'_> {
        std::fs::create_dir_all(dir.join("data")).unwrap();
        Programs { dir, all: Vec::new(), started: 0, told: Told::new(dir, 0) }
    }

    fn start(&mut self, does: &Does, locks: Locks) {
        self.started += 1;
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["programs::one_of_them", "--exact", "--nocapture"])
            .env("LEDGER_DOES", serde_json::to_string(&(self.started, locks, does)).unwrap())
            .env("LUDONIMBUS_HOME", self.dir.join("data"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn();
        self.all.push((self.started, child.unwrap()));
    }

    /// Ends the `n`-th of them, wherever it is. Not when it has ended by
    /// itself: nothing may do that but what it was told to.
    fn end(&mut self, n: usize, may_be_done: bool) {
        let (who, mut child) = self.all.swap_remove(n);
        let done = child.try_wait().unwrap();
        if done.is_none() {
            // Before it is, as others may go on at once.
            self.told.say(&format!("ends {who}"));
            child.kill().unwrap();
        }
        let ended = child.wait_with_output().unwrap();
        assert!(
            done.is_none() || may_be_done && ended.status.success(),
            "{}{}",
            String::from_utf8_lossy(&ended.stdout),
            String::from_utf8_lossy(&ended.stderr)
        );
    }

    fn end_all(&mut self) {
        while !self.all.is_empty() {
            self.end(0, false);
        }
    }

    fn wait_for_all(&mut self) {
        for (_, mut child) in self.all.drain(..) {
            // Closed, it would end at once.
            let _open = child.stdin.take();
            let ended = child.wait_with_output().unwrap();
            assert!(ended.status.success(), "{}{}", String::from_utf8_lossy(&ended.stdout), String::from_utf8_lossy(&ended.stderr));
        }
    }

    fn data<T>(&self, f: impl FnOnce() -> T) -> T {
        with_data_dir(&self.dir.join("data"), f)
    }
}

impl Drop for Programs<'_> {
    fn drop(&mut self) {
        self.all.iter_mut().for_each(|(_, child)| drop(child.kill()));
    }
}

/// What they told, added up.
#[derive(Default)]
struct Sum {
    /// The records that somebody has written, and their `rev`.
    did: BTreeMap<(String, u64), u64>,
    /// The programs that were ended in the middle of it.
    inside: usize,
    mended: usize,
    /// Which write took longest, in milliseconds.
    slowest: u64,
}

/// Adds it up. `first`: the records that were there before; `now`: those that
/// are there at the end.
fn sum(dir: &Path, first: &Numbers, now: &Numbers) -> Sum {
    let told = std::fs::read_to_string(dir.join("told")).unwrap();
    let mut sum = Sum::default();
    // Whose turn it is; who has been ended, or will be at once; the newest record that is there for sure, and the same when somebody began to read;
    // what somebody is just writing.
    let (mut inside, mut ended, mut newest, mut asked) = (None, BTreeSet::new(), first.clone(), BTreeMap::new());
    let mut tries: BTreeMap<&str, (String, u64)> = BTreeMap::new();
    for (n, line) in told.lines().enumerate() {
        let (who, what) = line.split_once(' ').unwrap();
        let before = || told.lines().take(n + 1).skip(n.saturating_sub(30)).collect::<Vec<_>>().join("\n");
        match what.split(' ').collect::<Vec<_>>()[..] {
            ["in"] => {
                if let Some(other) = inside.replace(who) {
                    assert!(ended.contains(other), "two at once:\n{}", before());
                    sum.inside += 1;
                }
            }
            ["out"] => assert_eq!(inside.take(), Some(who), "{}", before()),
            ["ends", other] => drop(ended.insert(other)),
            ["asks"] => drop(asked.insert(who, newest.clone())),
            ["sees", all] => {
                let sees: Numbers = serde_json::from_str(all).unwrap();
                let old = asked[who].iter().find(|(key, n)| sees.len() > 1 && !sees.contains_key(*key) || sees.get(*key).is_some_and(|sees| sees < *n));
                assert_eq!(old, None, "an old one:\n{}", before());
            }
            ["tries", key, n] => drop(tries.insert(who, (key.to_string(), n.parse().unwrap()))),
            ["didn't"] => drop(tries.remove(who)),
            ["did", key, n, rev, took] => {
                let it = tries.remove(who).unwrap();
                assert_eq!((it.0.as_str(), it.1.to_string().as_str()), (key, n));
                newest.entry(it.0.clone()).and_modify(|newest| *newest = it.1.max(*newest)).or_insert(it.1);
                sum.slowest = sum.slowest.max(took.parse().unwrap());
                assert_eq!(sum.did.insert(it, rev.parse().unwrap()), None, "written twice:\n{}", before());
            }
            ["mended"] => sum.mended += 1,
            _ => panic!("{line}"),
        }
    }
    // Somebody has written each of them, up to the last one. Who was ended meanwhile couldn't say so any more.
    assert!(tries.keys().all(|who| ended.contains(who)));
    let perhaps: BTreeSet<_> = tries.into_values().collect();
    for (key, last) in now {
        let from = first.get(key).unwrap_or(&0);
        let gone = (from + 1..=*last).map(|n| (key.clone(), n)).find(|it| !sum.did.contains_key(it) && !perhaps.contains(it));
        assert_eq!(gone, None, "nobody has written it: {key}");
    }
    let lost = sum.did.keys().find(|(key, n)| now.get(key).is_none_or(|last| last < n));
    assert_eq!(lost, None, "it isn't there any more");
    let mut last = ("", 0);
    for ((key, _), rev) in &sum.did {
        assert!(last.0 != key || last.1 < *rev, "{key}: {rev} after {}", last.1);
        last = (key, *rev);
    }
    sum
}

/// So many programs write, and one more lists all records. One after the other
/// is ended, and another takes its place.
fn at_work(name: &str, programs: usize, ends: usize, locks: impl Fn(usize) -> Locks) {
    let tmp = tempfile::tempdir().unwrap();
    let mut all = Programs::new(tmp.path());
    let mut told = File::open(tmp.path().join("told")).unwrap();
    let start = Instant::now();
    (0..programs).for_each(|n| all.start(&Does::Writes, locks(n)));
    all.start(&Does::Lists, locks(programs));
    for ended in 0..ends {
        // Not before the others have written something, however long that takes here: where one was ended, they go on.
        let (since, mut new) = (Instant::now(), String::new());
        while !new.contains(" did ") {
            assert!(since.elapsed() < Duration::from_secs(60), "nobody gets on after {ended} were ended:\n{new}");
            std::thread::sleep(Duration::from_millis(1));
            told.read_to_string(&mut new).unwrap();
        }
        std::thread::sleep(Duration::from_micros(thread_rng().gen_range(0..40_000)));
        // The last one stays the last.
        let n = thread_rng().gen_range(0..=programs);
        let does = if n == programs { Does::Lists } else { Does::Writes };
        all.end(n, false);
        all.start(&does, locks(n));
        let last = all.all.len() - 1;
        all.all.swap(n, last);
    }
    all.end_all();
    let took = start.elapsed();
    all.data(|| {
        let there = ledger::read_all().unwrap();
        assert_eq!(ledger::mend(&revs(&there)), Ok(None));
        play("another").unwrap();
        let sum = sum(tmp.path(), &Numbers::new(), &numbers(&there));
        println!(
            "{name}: {programs} programs and one that lists, ended {ends} times, {} times with the records open; {} written in {:.1} s, the slowest took {} ms",
            sum.inside,
            sum.did.len(),
            took.as_secs_f32(),
            sum.slowest
        );
    });
}

#[test]
fn nothing_is_lost_when_they_are_ended() {
    let ends = times(15);
    at_work("all have locks", 4, ends, |_| Locks::Has);
    at_work("one has none", 4, ends, |n| if n == 0 { Locks::HasNone } else { Locks::Has });
    at_work("nobody has any", 4, ends, |_| Locks::HasNone);
    at_work("now they have some, now they have none", 8, ends, |_| Locks::Either);
}

#[test]
fn several_mend_it_at_once() {
    let (broken, known) = broken_one();
    let last: Numbers = (0..12).map(|n| (key(n), n as u64 % 4 + 1)).collect();
    let (mut both, mut ended) = (0, 0);
    let rounds = times(16);
    for round in 0..rounds {
        let tmp = tempfile::tempdir().unwrap();
        let mut all = Programs::new(tmp.path());
        put_files(&tmp.path().join("data"), &broken);
        let programs = if round % 4 == 3 { 8 } else { 4 };
        for n in 0..programs {
            let locks = [Locks::Has, Locks::Either, if n == 0 { Locks::HasNone } else { Locks::Has }, Locks::HasNone][round / 2 % 4];
            all.start(&Does::Mends { mine: (0..12).filter(|game| game % programs == n).collect(), known: known.clone(), last: last.clone() }, locks);
        }
        let ends = round % 2 == 1;
        if ends {
            // The one that is there first, some time later: mostly it is just mending it then.
            let told = || std::fs::read_to_string(tmp.path().join("told")).unwrap();
            let first = loop {
                match told().lines().find_map(|line| line.strip_suffix(" in")?.parse::<usize>().ok()) {
                    Some(first) => break first,
                    None => std::thread::sleep(Duration::from_micros(200)),
                }
            };
            std::thread::sleep(Duration::from_micros(thread_rng().gen_range(0..20_000)));
            all.end(all.all.iter().position(|(who, _)| *who == first).unwrap(), true);
        }
        all.wait_for_all();
        all.data(|| {
            let there = ledger::read_all().unwrap();
            assert_eq!(ledger::mend(&revs(&there)), Ok(None));
            let sum = sum(tmp.path(), &last, &numbers(&there));
            both += usize::from(sum.did.len() == 12);
            ended += sum.inside;
            assert!(sum.mended == 1 || ends && sum.mended == 0, "{}", sum.mended);
            assert!(ends || sum.did.len() == 12);
            assert!(std::fs::read(tmp.path().join("data/sync.db.broken")).unwrap() == broken["sync.db"]);
        });
    }
    println!("broken, and several programs mend it: {rounds} times, {both} times all wrote theirs, {ended} times one was ended in the middle of it");
}

#[test]
fn one_that_keeps_its_turn_is_busy_and_not_broken() {
    // Another program has it, or somebody has gone past the queue with a tool of their own: both for longer than anybody waits.
    let (broken, known) = broken_one();
    let (whole, _) = some_games();
    let mut waits = Vec::new();
    for (files, tool) in [(broken, false), (whole, true)] {
        let known = known.clone();
        waits.push(std::thread::spawn(move || {
            let tmp = tempfile::tempdir().unwrap();
            let data = tmp.path().join("data");
            let mut all = Programs::new(tmp.path());
            put_files(&data, &files);
            let mut db = Connection::open(data.join("sync.db")).unwrap();
            let has = if tool {
                Some(db.transaction_with_behavior(TransactionBehavior::Exclusive).unwrap())
            } else {
                all.start(&Does::Stays, Locks::Has);
                while std::fs::read_to_string(tmp.path().join("told")).unwrap().is_empty() {
                    std::thread::sleep(Duration::from_millis(1));
                }
                None
            };
            std::thread::scope(|threads| {
                for asks in 0..5 {
                    let (all, known) = (&all, &known);
                    threads.spawn(move || {
                        let start = Instant::now();
                        let said = all.data(|| match asks {
                            0 => ledger::read("game-1").map(drop),
                            1 => ledger::read_all().map(drop),
                            2 => ledger::revs().map(drop),
                            3 => ledger::write("game-1", known.get("game-1").copied(), 0, "new").map(drop),
                            _ => ledger::mend(known).map(drop),
                        });
                        assert_eq!(said, Err(Trouble::Busy), "{asks}");
                        assert!((10..20).contains(&start.elapsed().as_secs()), "{asks}: {:?}", start.elapsed());
                    });
                }
            });
            drop(has);
            drop(db);
            assert!(std::fs::read(data.join("sync.db")).unwrap() == files["sync.db"]);
            // It is gone, and nobody waits any more.
            all.end_all();
            let start = Instant::now();
            all.data(|| {
                assert_eq!(ledger::mend(&known).unwrap().is_some(), !tool);
                play("game-1").unwrap();
            });
            assert!(start.elapsed() < Duration::from_secs(5), "{:?}", start.elapsed());
        }));
    }
    waits.into_iter().for_each(|waits| waits.join().unwrap());
}

#[test]
fn a_tool_is_waited_for_while_it_writes() {
    let tmp = tempfile::tempdir().unwrap();
    put_files(tmp.path(), &some_games().0);
    let mut tool = Connection::open(tmp.path().join("sync.db")).unwrap();
    let writes = tool.transaction_with_behavior(TransactionBehavior::Immediate).unwrap();
    // What is there can be read until it is done.
    let there = with_data_dir(tmp.path(), ledger::read_all).unwrap();
    std::thread::scope(|threads| {
        let waits = threads.spawn(|| with_data_dir(tmp.path(), || play("game-1")));
        std::thread::sleep(Duration::from_millis(300));
        assert!(!waits.is_finished());
        writes.commit().unwrap();
        assert!(waits.join().unwrap().unwrap().rev > there["game-1"].rev);
    });
}

#[test]
fn what_is_read_is_all_from_one_moment() {
    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join("sync.db");
    put_files(tmp.path(), &some_games().0);
    let (without, with) = with_data_dir(tmp.path(), || {
        let without = ledger::read_all().unwrap();
        play("new").unwrap();
        (without, ledger::read_all().unwrap())
    });
    // A tool takes that one out and puts it in, again and again.
    let (puts, enough) = (damage::puts(&db, "new"), AtomicBool::new(false));
    std::thread::scope(|threads| {
        threads.spawn(|| {
            let tool = Connection::open(&db).unwrap();
            tool.execute_batch("PRAGMA synchronous=OFF").unwrap();
            while !enough.load(Relaxed) {
                for sql in ["DELETE FROM game WHERE key='new'", &puts] {
                    tool.execute_batch(sql).unwrap();
                    std::thread::sleep(Duration::from_micros(300));
                }
            }
        });
        let seen = with_data_dir(tmp.path(), || Vec::from_iter((0..times(300)).map(|_| ledger::read_all())));
        enough.store(true, Relaxed);
        for (is, seen) in [(&with, &seen), (&without, &seen)] {
            assert!(seen.iter().any(|seen| seen.as_ref() == Ok(is)));
        }
        let other = seen.iter().find(|seen| seen.as_ref() != Ok(&with) && seen.as_ref() != Ok(&without));
        assert!(other.is_none(), "{other:?}");
    });
}

#[test]
fn a_tool_that_reads_keeps_it_from_being_mended() {
    let (files, known) = broken_one();
    let tmp = tempfile::tempdir().unwrap();
    put_files(tmp.path(), &files);
    let mut tool = Connection::open(tmp.path().join("sync.db")).unwrap();
    let reads = tool.transaction().unwrap();
    reads.query_row("SELECT count(*) FROM sqlite_schema", [], |_| Ok(())).unwrap();
    with_data_dir(tmp.path(), || {
        assert_eq!(ledger::mend(&known), Err(Trouble::Busy));
        drop(reads);
        assert!(matches!(ledger::read_all(), Err(Trouble::Broken(_))));
        assert!(ledger::mend(&known).unwrap().is_some());
    });
}
