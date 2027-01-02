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
fn with_fault<T>(dir: &Path, fault: Fault, at: usize, act: impl FnOnce() -> T) -> (T, usize) {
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
    (files::watch(each, act), count.get())
}

/// What a program does, and says is there then.
struct Act {
    name: String,
    start: Files,
    does: Box<dyn Fn() -> Result<Numbers, Trouble>>,
    /// What may be there before it is done, and after.
    before: Vec<Numbers>,
    after: Vec<Numbers>,
    /// It is broken from the start, and the next one makes it anew with these.
    broken: Option<Book>,
}

/// How often something was tried, and how often the disk was said to be full.
#[derive(Default)]
struct Tried {
    times: usize,
    full: usize,
}

/// Tries it with every fault at every change, or only at every fourth, say,
/// and looks what the next program finds.
fn every_fault(act: &Act, tried: &mut Tried) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    for (n, fault) in [Fault::Ends, Fault::Full, Fault::Fails].into_iter().enumerate() {
        for at in (1 + n % every(1)..).step_by(every(1)) {
            put_files(dir, &act.start);
            let (said, changes) = with_fault(dir, fault, at, &act.does);
            let what = format!("{}, {fault:?} at {at} of {changes}, it said {said:?}", act.name);
            let now = files_in(dir);
            let kept = || now.get("sync.db.broken") == act.start.get("sync.db");
            assert!(act.broken.is_none() || now["sync.db"] == act.start["sync.db"] || kept(), "{what}: nobody has kept the broken one");
            let found = with_data_dir(dir, || match (there(), &act.broken) {
                (Err(Trouble::Broken(_)), Some(with)) => starts_over(with),
                (found, _) => found,
            });
            let found = found.unwrap_or_else(|e| panic!("{what}: {e:?}"));
            match said {
                Ok(said) => assert!(found == said && act.after.contains(&said), "{what}, there is {found:?}"),
                Err(e) => {
                    let full = e == Trouble::Full;
                    tried.full += usize::from(full);
                    assert!(fault == Fault::Ends || full && fault == Fault::Full || matches!(e, Trouble::Unreadable { .. }), "{what}");
                    // When it says that the disk is full nothing of it is there. Else it may be.
                    assert!(act.before.contains(&found) || !full && act.after.contains(&found), "{what}, there is {found:?}");
                }
            }
            with_data_dir(dir, || play("another")).unwrap_or_else(|e| panic!("{what}, then: {e:?}"));
            let known = ["sync.db", "sync.db-journal", "sync.locks", if act.broken.is_some() { "sync.db.broken" } else { "" }];
            assert!(files_in(dir).keys().all(|name| known.contains(&name.as_str())), "{what}, there are {:?}", files_in(dir).keys());
            if changes < at {
                break;
            }
            tried.times += 1;
        }
    }
}

/// The files as each change leaves them before which a program is ended that
/// does this.
fn cut_off(act: &Act) -> Vec<Files> {
    let tmp = tempfile::tempdir().unwrap();
    let mut left = Vec::new();
    for at in 1.. {
        put_files(tmp.path(), &act.start);
        let (_, changes) = with_fault(tmp.path(), Fault::Ends, at, &act.does);
        if changes < at {
            return left;
        }
        left.push(files_in(tmp.path()));
    }
    unreachable!()
}

/// It writes the next record of this game.
fn writes(name: &str, start: &Files, before: &Numbers, key: &'static str) -> Act {
    let after = with_next(before, key);
    Act { name: name.into(), start: start.clone(), does: Box::new(|| play(key)), before: vec![before.clone()], after: vec![after], broken: None }
}

#[test]
fn a_record_is_written_whole_or_not_at_all() {
    alone("faults::a_record_is_written_whole_or_not_at_all", || {
        let (files, book) = some_games();
        let all = numbers(&book);
        let mut without = all.clone();
        without.remove("game-3");
        *without.get_mut("").unwrap() += 1;
        let takes_out = || {
            let mut now = there()?;
            *now.get_mut("").unwrap() += 1;
            now.remove("game-3");
            ledger::change(0, &record("", now[""]), &BTreeMap::from([("game-3".into(), None)])).map(|_| now)
        };
        let (broken, with) = broken_one();
        let anew = vec![numbers(&with)];
        let starts_over = {
            let with = with.clone();
            move || starts_over(&with)
        };
        let acts = [
            writes("the first record of all", &Files::new(), &Numbers::new(), "game-0"),
            writes("a much longer one", &files, &all, "game-1"),
            writes("the first of a game", &files, &all, "new"),
            writes("a longer one", &files, &all, "game-0"),
            writes("a much shorter one", &files, &all, "game-2"),
            Act { name: "takes one out".into(), start: files, does: Box::new(takes_out), before: vec![all], after: vec![without], broken: None },
            Act { name: "starts over".into(), start: broken, does: Box::new(starts_over), before: anew.clone(), after: anew, broken: Some(with) },
        ];
        let mut tried = Tried::default();
        acts.iter().for_each(|act| every_fault(act, &mut tried));
        println!("written with a fault: {} times, {} times the disk was full", tried.times, tried.full);
        assert!(tried.full > 0);

        // The next one is ended as well, or has other trouble, while it puts back what was there: SQLite does that when it opens the file.
        let mut tried = Tried::default();
        for act in &acts[..2] {
            for (n, start) in cut_off(act).into_iter().enumerate().step_by(every(1)) {
                if start.get("sync.db-journal").is_none_or(Vec::is_empty) {
                    continue;
                }
                let either: Vec<Numbers> = act.before.iter().chain(&act.after).cloned().collect();
                let name = format!("reads after {}, ended before {n}", act.name);
                every_fault(&Act { name, start, does: Box::new(there), before: either.clone(), after: either, broken: None }, &mut tried);
            }
        }
        println!("read after a write that was cut off, with a fault: {} times", tried.times);
        assert!(tried.times > 0);
    });
}
