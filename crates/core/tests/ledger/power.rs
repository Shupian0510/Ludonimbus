//! The power goes while a program writes. What it hadn't flushed to the disk
//! by then may be there or not: every 512 bytes for themselves, the size of a
//! file, and the names in the folder.

use super::*;
use files::{Change, No};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use std::cell::RefCell;
use std::rc::Rc;

/// What was done to a file.
enum Did {
    Make,
    Write(usize, Vec<u8>),
    Size(usize),
    Flush { names: bool },
    Remove,
}

/// What happened, in order.
enum Event {
    Change(String, Did),
    /// From here on one of these is there, whenever the power goes.
    May(Vec<Numbers>),
}

#[derive(Clone, Default)]
struct Disk {
    /// What is on it for good.
    files: Vec<Vec<u8>>,
    names: BTreeMap<String, usize>,
    /// The names as programs see them.
    now: BTreeMap<String, usize>,
    /// What isn't on it for good yet.
    waits: Vec<Wait>,
}

#[derive(Clone)]
enum Wait {
    Write(usize, usize, Vec<u8>),
    Size(usize, usize),
    Name(String, Option<usize>),
}

impl Disk {
    fn with(files: &Files) -> Disk {
        let names: BTreeMap<String, usize> = files.keys().cloned().zip(0..).collect();
        Disk { files: files.values().cloned().collect(), now: names.clone(), names, waits: Vec::new() }
    }

    fn change(&mut self, name: &str, did: &Did) {
        match did {
            Did::Make => {
                self.now.insert(name.into(), self.files.len());
                self.waits.push(Wait::Name(name.into(), Some(self.files.len())));
                self.files.push(Vec::new());
            }
            Did::Write(at, bytes) => self.waits.push(Wait::Write(self.now[name], *at, bytes.clone())),
            Did::Size(size) => self.waits.push(Wait::Size(self.now[name], *size)),
            Did::Remove => {
                self.now.remove(name);
                self.waits.push(Wait::Name(name.into(), None));
            }
            Did::Flush { names } => {
                let its = self.now[name];
                let (goes, stays) = std::mem::take(&mut self.waits).into_iter().partition(|wait| match wait {
                    Wait::Write(file, ..) | Wait::Size(file, _) => *file == its,
                    Wait::Name(..) => *names,
                });
                self.waits = stays;
                Vec::into_iter(goes).for_each(|wait| self.keep(wait, |_| true));
            }
        }
    }

    /// Puts it on the disk; of what was written, those pieces of 512 bytes
    /// for which `there` says so.
    fn keep(&mut self, wait: Wait, mut there: impl FnMut(usize) -> bool) {
        match wait {
            Wait::Write(file, at, bytes) => {
                let mut from = 0;
                while from < bytes.len() {
                    let piece = (at + from) / 512;
                    let to = ((piece + 1) * 512 - at).min(bytes.len());
                    if there(piece) {
                        let file = &mut self.files[file];
                        file.resize(file.len().max(at + to), 0);
                        file[at + from..at + to].copy_from_slice(&bytes[from..to]);
                    }
                    from = to;
                }
            }
            Wait::Size(file, size) => self.files[file].resize(size, 0),
            Wait::Name(name, Some(file)) => drop(self.names.insert(name, file)),
            Wait::Name(name, None) => drop(self.names.remove(&name)),
        }
    }

    /// The files after the power went now. Names change on the disk in the
    /// order they were changed in, or, on some, in `any`.
    fn after_a_cut(mut self, rng: &mut StdRng, any: bool) -> Files {
        let waits = std::mem::take(&mut self.waits);
        let much = [0.0, 0.1, 0.5, 0.9, 1.0][rng.gen_range(0..5)];
        let mut names = rng.gen_range(0..=waits.iter().filter(|wait| matches!(wait, Wait::Name(..))).count());
        for wait in waits {
            let there = match &wait {
                Wait::Write(..) => true,
                Wait::Size(..) => rng.gen_bool(0.5),
                Wait::Name(..) if any => rng.gen_bool(0.5),
                Wait::Name(..) => {
                    names = names.wrapping_sub(1);
                    names < usize::MAX / 2
                }
            };
            if there {
                self.keep(wait, |_| rng.gen_bool(much));
            }
        }
        self.names.iter().map(|(name, file)| (name.clone(), self.files[*file].clone())).collect()
    }
}

/// Runs what a program does, and notes what it changes. It is ended before the
/// `ends`-th change.
fn noted<T>(events: &Rc<RefCell<Vec<Event>>>, ends: usize, does: impl FnOnce() -> T) -> T {
    let (events, mut n) = (events.clone(), 0);
    let each = move |path: &Path, change: Change| {
        n += 1;
        if n >= ends {
            return Err(No::Fails);
        }
        let did = match change {
            Change::Make => Did::Make,
            Change::Write { at, bytes, .. } => Did::Write(at, bytes.to_vec()),
            Change::Size(size) => Did::Size(size),
            Change::Flush { names } => Did::Flush { names },
            Change::Remove => Did::Remove,
            // Its files in the queue have tests of their own; nobody reads the copy of a broken database.
            Change::Own(_) => return Ok(()),
        };
        events.borrow_mut().push(Event::Change(path.file_name().unwrap().to_str().unwrap().into(), did));
        Ok(())
    };
    files::watch(true, each, does)
}

/// One program mends it when it is broken, then one after the other writes;
/// some are ended while they do. Says what has to be there from the beginning,
/// and what happened.
fn story(dir: &Path, rng: &mut StdRng, known: Option<&BTreeMap<String, u64>>, writes: usize) -> (Numbers, Vec<Event>) {
    let events = Rc::new(RefCell::new(Vec::new()));
    let may = |may: &[Numbers]| events.borrow_mut().push(Event::May(may.to_vec()));
    std::env::set_var("LUDONIMBUS_HOME", dir);
    let first = known.map_or(Numbers::new(), |known| noted(&events, usize::MAX, || mended(known)).unwrap());
    may(std::slice::from_ref(&first));
    for _ in 0..writes {
        let there = numbers(&noted(&events, usize::MAX, ledger::read_all).unwrap());
        let key = key(rng.gen_range(0..8));
        let mut then = there.clone();
        *then.entry(key.clone()).or_default() += 1;
        may(&[there, then.clone()]);
        let ends = if rng.gen_bool(0.3) { rng.gen_range(1..40) } else { usize::MAX };
        if noted(&events, ends, || play(&key)).is_ok() {
            may(&[then]);
        }
    }
    (first, Rc::into_inner(events).unwrap().into_inner())
}

fn cut(name: &str, start: &Files, known: Option<&BTreeMap<String, u64>>, writes: usize) {
    let tmp = tempfile::tempdir().unwrap();
    let mut rng = StdRng::seed_from_u64(7);
    put_files(tmp.path(), start);
    let (first, events) = story(tmp.path(), &mut rng, known, writes);
    let image = tempfile::tempdir().unwrap();
    for any in [false, true] {
        let (mut disk, mut may, mut broken) = (Disk::with(start), vec![first.clone()], known);
        let mut cuts: Vec<usize> = (0..times(300 / every(1))).map(|_| rng.gen_range(0..=events.len())).collect();
        cuts.sort_unstable();
        let mut cuts = cuts.into_iter().peekable();
        let (mut older, count) = (0, cuts.len());
        for n in 0..=events.len() {
            while cuts.next_if_eq(&n).is_some() {
                put_files(image.path(), &disk.clone().after_a_cut(&mut rng, any));
                with_data_dir(image.path(), || {
                    let found = match (ledger::read_all(), broken) {
                        (Err(Trouble::Broken(_)), Some(known)) => mended(known),
                        (found, _) => found.map(|all| numbers(&all)),
                    };
                    let found = found.unwrap_or_else(|e| panic!("{name}, {n} of {}: {e:?}", events.len()));
                    assert!(may.contains(&found), "{name}, {n} of {}: there is {found:?}, and not one of {may:?}", events.len());
                    older += usize::from(may.len() > 1 && found == may[0]);
                    play("another").unwrap();
                });
            }
            match events.get(n) {
                Some(Event::Change(name, did)) => disk.change(name, did),
                // Once it is mended, it stays so.
                Some(Event::May(numbers)) => (may, broken) = (numbers.clone(), None),
                None => {}
            }
        }
        println!(
            "{name}: the power went {count} times in {} changes, names in {} order; {older} times the last one wasn't there yet",
            events.len(),
            if any { "any" } else { "that" }
        );
    }
}

#[test]
fn what_was_written_is_there_after_a_power_cut() {
    alone("power::what_was_written_is_there_after_a_power_cut", || {
        cut("from the first record on", &Files::new(), None, 40);
        let (files, known) = broken_one();
        cut("a broken one is mended", &files, Some(&known), 0);
        cut("a broken one is mended, then written", &files, Some(&known), 40);
    });
}
