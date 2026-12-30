//! Something goes wrong with one change to a file, with each of them in turn.
//! Then the next program comes.

use super::*;
use files::{Change, No};
use std::cell::Cell;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Fault {
    /// The program is ended before it: from there on it changes nothing.
    Ends,
    /// There is no more room on the disk from there on.
    Full,
    /// This one fails.
    Fails,
}

/// Does something in this folder while that goes wrong with the `at`-th
/// change, and says how many there were.
fn with_fault<T>(dir: &Path, locks: bool, fault: Fault, at: usize, act: impl FnOnce() -> T) -> (T, usize) {
    let count = Rc::new(Cell::new(0));
    let so_far = count.clone();
    let each = move |_: &Path, change: Change| {
        let n = so_far.get() + 1;
        so_far.set(n);
        match fault {
            Fault::Ends if n >= at => Err(No::Fails),
            Fault::Fails if n == at => Err(No::Fails),
            Fault::Full if n >= at && change.needs_room() => Err(No::Full),
            _ => Ok(()),
        }
    };
    std::env::set_var("LUDONIMBUS_HOME", dir);
    (files::watch(locks, each, act), count.get())
}

/// What a program does, and says is there then.
pub struct Act {
    name: String,
    start: Files,
    does: Box<dyn Fn() -> Result<Numbers, Trouble>>,
    /// What may be there before it is done, and after.
    before: Vec<Numbers>,
    after: Vec<Numbers>,
    /// For the one that mends it, when it is broken from the start.
    known: Option<BTreeMap<String, u64>>,
}

/// Tries it with every fault at every change, or only at every fourth, say,
/// and looks what the next program finds. Says how often that was.
fn every_fault(act: &Act, faults: &[Fault], locks: &[bool], every: usize) -> usize {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let mut tried = 0;
    for (n, (&fault, &locks)) in faults.iter().flat_map(|fault| locks.iter().map(move |locks| (fault, locks))).enumerate() {
        for at in (1 + n % every..).step_by(every) {
            put_files(dir, &act.start);
            let (said, changes) = with_fault(dir, locks, fault, at, &act.does);
            let what = format!("{}, {fault:?} at {at} of {changes}, locks: {locks}, it said {said:?}", act.name);
            let found = with_data_dir(dir, || match (ledger::read_all(), &act.known) {
                (Err(Trouble::Broken(_)), Some(known)) => mended(known),
                (found, _) => found.map(|all| numbers(&all)),
            });
            let found = found.unwrap_or_else(|e| panic!("{what}: {e:?}"));
            match said {
                Ok(said) => assert!(found == said && act.after.contains(&said), "{what}, there is {found:?}"),
                Err(e) => {
                    let right = match fault {
                        Fault::Ends => true,
                        Fault::Full => e == Trouble::Full,
                        Fault::Fails => matches!(e, Trouble::Unreadable { .. }),
                    };
                    assert!(right, "{what}");
                    // Without room nothing of it is there.
                    assert!(act.before.contains(&found) || fault != Fault::Full && act.after.contains(&found), "{what}, there is {found:?}");
                }
            }
            with_data_dir(dir, || play("another")).unwrap_or_else(|e| panic!("{what}, then: {e:?}"));
            // The last one is there when it couldn't be removed; whoever needs it next takes it.
            let broken = if act.known.is_some() { "sync.db.broken" } else { "" };
            let known = ["sync.db", "sync.db-journal", "sync.lock.guard", "sync.lock.wait", broken, "sync.lock.try"];
            assert!(files_in(dir).keys().all(|name| known.contains(&name.as_str())), "{what}, there are {:?}", files_in(dir).keys());
            if changes < at {
                break;
            }
            tried += 1;
        }
    }
    tried
}

/// The files as each change leaves them before which a program is ended that
/// does this.
pub fn cut_off(act: &Act) -> Vec<Files> {
    let tmp = tempfile::tempdir().unwrap();
    let mut left = Vec::new();
    for at in 1.. {
        put_files(tmp.path(), &act.start);
        let (_, changes) = with_fault(tmp.path(), true, Fault::Ends, at, &act.does);
        if changes < at {
            return left;
        }
        left.push(files_in(tmp.path()));
    }
    unreachable!()
}

/// It writes the next record of this game.
pub fn writes(name: &str, start: &Files, before: &Numbers, writes: &str) -> Act {
    let writes = writes.to_string();
    let mut after = before.clone();
    *after.entry(writes.clone()).or_default() += 1;
    let says = after.clone();
    let does = move || {
        let row = play(&writes)?;
        assert_eq!(number(&writes, &row), says[&writes]);
        Ok(says.clone())
    };
    Act { name: name.into(), start: start.clone(), does: Box::new(does), before: vec![before.clone()], after: vec![after], known: None }
}

const ALL: [Fault; 3] = [Fault::Ends, Fault::Full, Fault::Fails];

#[test]
fn a_record_is_written_whole_or_not_at_all() {
    alone("faults::a_record_is_written_whole_or_not_at_all", || {
        let (files, records) = some_games();
        let there = numbers(&records);
        let acts = [
            writes("the first record of all", &Files::new(), &Numbers::new(), "game-0"),
            writes("the first of a game", &files, &there, "new"),
            writes("a longer one", &files, &there, "game-0"),
            writes("a much longer one", &files, &there, "game-1"),
            writes("a much shorter one", &files, &there, "game-2"),
        ];
        let tried: usize = acts.iter().map(|act| every_fault(act, &ALL, &[true, false], every(1))).sum();
        println!("written with a fault: {tried} times");

        // The next one is ended as well, or has other trouble, while it puts back what was there: SQLite does that when it opens the file.
        let mut tried = 0;
        for act in [&acts[0], &acts[3]] {
            for (n, start) in cut_off(act).into_iter().enumerate().step_by(every(1)) {
                if start.get("sync.db-journal").is_none_or(Vec::is_empty) {
                    continue;
                }
                let either: Vec<Numbers> = act.before.iter().chain(&act.after).cloned().collect();
                let reads = || ledger::read_all().map(|all| numbers(&all));
                let name = format!("reads after {}, ended before {n}", act.name);
                tried += every_fault(
                    &Act { name, start, does: Box::new(reads), before: either.clone(), after: either, known: None },
                    &ALL,
                    &[true, false],
                    every(1),
                );
            }
        }
        println!("read after a write that was cut off, with a fault: {tried} times");
        assert!(tried > 0);
    });
}

#[test]
fn it_can_be_read_without_room_for_a_file_in_the_row() {
    let (files, records) = some_games();
    let known = revs(&records);
    let tmp = tempfile::tempdir().unwrap();
    put_files(tmp.path(), &files);
    let full = |path: &Path, change: Change| {
        let name = path.file_name().unwrap().to_str().unwrap();
        match change.needs_room() && name.starts_with("sync.lock") && !name.ends_with("guard") {
            true => Err(No::Full),
            false => Ok(()),
        }
    };
    let said = files::watch(true, full, || damage::all_say(tmp.path(), &known));
    assert_eq!(said, [Ok(()), Ok(()), Ok(()), Err(Trouble::Full), Err(Trouble::Full)]);
    is_as_before(tmp.path(), &files);
}

#[test]
fn a_broken_one_is_mended_whole_or_not_at_all() {
    alone("faults::a_broken_one_is_mended_whole_or_not_at_all", || {
        let (files, known) = broken_one();
        let tmp = tempfile::tempdir().unwrap();
        put_files(tmp.path(), &files);
        let kept = with_data_dir(tmp.path(), || {
            assert!(matches!(ledger::read_all(), Err(Trouble::Broken(_))));
            mended(&known).unwrap()
        });
        assert!((1..12).contains(&kept.len()), "{kept:?}");
        let mends = |name: String, start: Files| {
            let does = {
                let known = known.clone();
                move || mended(&known)
            };
            Act { name, start, does: Box::new(does), before: vec![kept.clone()], after: vec![kept.clone()], known: Some(known.clone()) }
        };
        let act = mends("mends it".into(), files);
        println!("mended with a fault: {} times", every_fault(&act, &ALL, &[true, false], every(1)));
        // The next one is ended too while it mends it.
        let left = cut_off(&act);
        let acts = left.into_iter().enumerate().step_by(every(4)).map(|(n, start)| mends(format!("mends it after one was ended before {n}"), start));
        println!("mended after that, with a fault: {} times", acts.map(|act| every_fault(&act, &[Fault::Ends], &[true], every(4))).sum::<usize>());
    });
}
