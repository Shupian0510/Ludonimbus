//! Several programs at the same records, each a process of its own: they
//! write, read and make them anew at the same time, and any of them is ended
//! at any moment. All of them tell what they do in one file, line by line, and
//! in the end that must add up.

use super::*;
use ludonimbus_core::lockfile::FileLock;
use rand::{thread_rng, Rng};
use std::collections::BTreeSet;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(serde::Serialize, serde::Deserialize)]
enum Does {
    /// Writes the next record of one game after the other, until it is ended.
    Writes,
    /// Reads them all, then one, again and again, without the lock.
    Lists,
    /// Makes them anew with these, when they are broken: as soon as there is a
    /// file that says so, together with the others.
    StartsOver { last: u64, device: String, games: BTreeMap<String, String> },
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

/// As `state.rs` has it. One that is ended at the wrong moment leaves a file
/// that doesn't say whose it is, and that counts for 30 seconds. More than one
/// can be, before it is somebody's turn.
fn state_lock() -> FileLock {
    let path = ludonimbus_core::paths::data_dir().join("state.lock");
    (0..12).find_map(|_| FileLock::acquire(&path, Duration::from_secs(10)).ok()).expect("nobody gets the lock")
}

/// One of the programs. On its own it does nothing.
#[test]
fn one_of_them() {
    let Ok(does) = std::env::var("LEDGER_DOES") else { return };
    let (who, does): (usize, Does) = serde_json::from_str(&does).unwrap();
    // It doesn't outlive the one that started it.
    std::thread::spawn(|| {
        let _ = std::io::stdin().read(&mut [0]);
        std::process::exit(0);
    });
    let dir = ludonimbus_core::paths::data_dir();
    let dir = dir.parent().unwrap();
    let told = Told::new(dir, who);
    match does {
        Does::Writes => loop {
            let _lock = state_lock();
            writes_next(&told, &key(thread_rng().gen_range(0..GAMES))).unwrap();
        },
        Does::Lists => loop {
            told.say("asks");
            let all = there().unwrap();
            told.say(&format!("sees {}", serde_json::to_string(&all).unwrap()));
            is_from_one_moment(&all);
            sees_one(&told, &key(thread_rng().gen_range(0..GAMES))).unwrap();
        },
        Does::StartsOver { last, device, games } => {
            while !dir.join("go").exists() {
                std::thread::sleep(Duration::from_millis(1));
            }
            let _lock = state_lock();
            let said = ledger::start_over(last, &device, &games).unwrap();
            told.say(&said.map_or("leaves it".into(), |rev| format!("made it anew {rev}")));
        }
    }
}

const GAMES: usize = 5;

/// Which record of this game is there.
fn sees_one(told: &Told, key: &str) -> Result<u64, Trouble> {
    told.say("asks");
    let is = ledger::one(key)?.and_then(|(_, text)| text).map_or(0, |text| number(key, &text));
    told.say(&format!("sees {}", serde_json::to_string(&Numbers::from([(key.to_string(), is)])).unwrap()));
    Ok(is)
}

/// Writes the next record of this game, and of the device.
fn writes_next(told: &Told, key: &str) -> Result<(), Trouble> {
    let was = sees_one(told, key)?;
    let all = ledger::book()?.map_or(0, |book| number("", &book.device));
    told.say(&format!("tries {key} {}", was + 1));
    let start = Instant::now();
    let rev = ledger::change(0, &record("", all + 1), &BTreeMap::from([(key.to_string(), Some(record(key, was + 1)))]))?;
    told.say(&format!("did {key} {} {rev} {}", was + 1, start.elapsed().as_millis()));
    Ok(())
}

/// Every write makes the next record of one game and of the device.
fn is_from_one_moment(all: &Numbers) {
    let games: u64 = all.iter().filter(|(key, _)| !key.is_empty()).map(|(_, n)| n).sum();
    assert_eq!(all.get("").copied().unwrap_or(0), games, "{all:?}");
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

    fn start(&mut self, does: &Does) {
        self.started += 1;
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["programs::one_of_them", "--exact", "--nocapture"])
            .env("LEDGER_DOES", serde_json::to_string(&(self.started, does)).unwrap())
            .env("LUDONIMBUS_HOME", self.dir.join("data"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn();
        self.all.push((self.started, child.unwrap()));
    }

    /// Ends the `n`-th of them, wherever it is. None ends by itself.
    fn end(&mut self, n: usize) {
        let (who, mut child) = self.all.swap_remove(n);
        let done = child.try_wait().unwrap();
        // Before it is, as others may go on at once.
        self.told.say(&format!("ends {who}"));
        let _ = child.kill();
        let ended = child.wait_with_output().unwrap();
        assert!(done.is_none(), "{}{}", String::from_utf8_lossy(&ended.stdout), String::from_utf8_lossy(&ended.stderr));
    }

    fn wait_for_all(&mut self) {
        for (_, mut child) in self.all.drain(..) {
            // Closed, it would end at once.
            let _open = child.stdin.take();
            let ended = child.wait_with_output().unwrap();
            assert!(ended.status.success(), "{}{}", String::from_utf8_lossy(&ended.stdout), String::from_utf8_lossy(&ended.stderr));
        }
    }
}

impl Drop for Programs<'_> {
    fn drop(&mut self) {
        self.all.iter_mut().for_each(|(_, child)| drop(child.kill()));
    }
}

/// What they told, added up: how many records they have written, how many
/// programs were ended while they wrote one, and which write took longest, in
/// milliseconds. `now`: what is there at the end.
fn sum(dir: &Path, now: &Numbers) -> (usize, usize, u64) {
    let told = std::fs::read_to_string(dir.join("told")).unwrap();
    // The records that somebody has written, and their number; the newest one that is there for sure, and the same when somebody began to read;
    // what somebody is just writing.
    let (mut did, mut newest, mut asked, mut slowest) = (BTreeMap::new(), Numbers::new(), BTreeMap::new(), 0);
    let mut tries: BTreeMap<&str, (String, u64)> = BTreeMap::new();
    let mut ended = BTreeSet::new();
    for (n, line) in told.lines().enumerate() {
        let (who, what) = line.split_once(' ').unwrap();
        let before = || told.lines().take(n + 1).skip(n.saturating_sub(30)).collect::<Vec<_>>().join("\n");
        match what.split(' ').collect::<Vec<_>>()[..] {
            ["ends", other] => drop(ended.insert(other)),
            ["asks"] => drop(asked.insert(who, newest.clone())),
            ["sees", all] => {
                let sees: Numbers = serde_json::from_str(all).unwrap();
                let old = asked[who].iter().find(|(key, n)| sees.len() > 1 && !sees.contains_key(*key) || sees.get(*key).is_some_and(|sees| sees < *n));
                assert_eq!(old, None, "an old one:\n{}", before());
            }
            ["tries", key, n] => drop(tries.insert(who, (key.to_string(), n.parse().unwrap()))),
            ["did", key, n, rev, took] => {
                let it = tries.remove(who).unwrap();
                assert_eq!((it.0.as_str(), it.1.to_string().as_str()), (key, n));
                newest.insert(it.0.clone(), it.1);
                slowest = slowest.max(took.parse().unwrap());
                assert_eq!(did.insert(it, rev.parse::<u64>().unwrap()), None, "written twice:\n{}", before());
            }
            _ => panic!("{line}"),
        }
    }
    // Somebody has written each of them, up to the last one. Who was ended meanwhile couldn't say so any more.
    assert!(tries.keys().all(|who| ended.contains(who)));
    let inside = tries.len();
    let perhaps: BTreeSet<_> = tries.into_values().collect();
    for (key, last) in now.iter().filter(|(key, _)| !key.is_empty()) {
        let gone = (1..=*last).map(|n| (key.clone(), n)).find(|it| !did.contains_key(it) && !perhaps.contains(it));
        assert_eq!(gone, None, "nobody has written it: {key}");
    }
    let lost = did.keys().find(|(key, n)| now.get(key).is_none_or(|last| last < n));
    assert_eq!(lost, None, "it isn't there any more");
    let mut last = ("", 0);
    for ((key, _), rev) in &did {
        assert!(last.0 != key || last.1 < *rev, "{key}: {rev} after {}", last.1);
        last = (key, *rev);
    }
    (did.len(), inside, slowest)
}

/// Four programs write, and one more lists all records. One after the other is
/// ended, and another takes its place.
#[test]
fn nothing_is_lost_when_they_are_ended() {
    let (programs, ends) = (4, times(60 / every(1)));
    let tmp = tempfile::tempdir().unwrap();
    let mut all = Programs::new(tmp.path());
    let mut told = File::open(tmp.path().join("told")).unwrap();
    let start = Instant::now();
    (0..programs).for_each(|_| all.start(&Does::Writes));
    all.start(&Does::Lists);
    for ended in 0..ends {
        // Not before the others have written something, however long that takes here: where one was ended, they go on. Then one by chance, or every
        // other time the one that just begins to write.
        let (since, mut new) = (Instant::now(), String::new());
        let writes = loop {
            told.read_to_string(&mut new).unwrap();
            let after = new.split_once(" did ").map(|(_, after)| after.lines().rev().find_map(|line| line.split_once(" tries ")?.0.parse::<usize>().ok()));
            match after {
                Some(who) if ended % 2 == 0 || who.is_some() => break who,
                _ => std::thread::sleep(Duration::from_micros(200)),
            }
            assert!(since.elapsed() < Duration::from_secs(60), "nobody gets on after {ended} were ended:\n{new}");
        };
        std::thread::sleep(Duration::from_micros(thread_rng().gen_range(0..if ended % 2 == 0 { 40_000 } else { 5_000 })));
        let writes = writes.filter(|_| ended % 2 == 1).and_then(|who| all.all.iter().position(|(it, _)| *it == who));
        let n = writes.unwrap_or_else(|| thread_rng().gen_range(0..=programs));
        all.end(n);
        // The last one stays the last.
        all.start(if n == programs { &Does::Lists } else { &Does::Writes });
        let last = all.all.len() - 1;
        all.all.swap(n, last);
    }
    while !all.all.is_empty() {
        all.end(0);
    }
    let took = start.elapsed().as_secs_f32();
    with_data_dir(&tmp.path().join("data"), || {
        let now = there().unwrap();
        is_from_one_moment(&now);
        assert_eq!(ledger::start_over(0, "", &BTreeMap::new()), Ok(None));
        play("another").unwrap();
        let (did, inside, slowest) = sum(tmp.path(), &now);
        println!(
            "{programs} programs and one that lists, ended {ends} times, {inside} times while it wrote; {did} written in {took:.1} s, the slowest took {slowest} ms"
        );
    });
}

#[test]
fn several_come_to_make_it_anew_and_one_does() {
    let (broken, with) = broken_one();
    for programs in [2, 4, 8].into_iter().cycle().take(times(12 / every(1))) {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data");
        let mut all = Programs::new(tmp.path());
        put_files(&data, &broken);
        let does = Does::StartsOver { last: with.last, device: with.device.clone(), games: with.games.clone() };
        (0..programs).for_each(|_| all.start(&does));
        std::fs::write(tmp.path().join("go"), b"").unwrap();
        all.wait_for_all();
        let told = std::fs::read_to_string(tmp.path().join("told")).unwrap();
        let revs: Vec<u64> = told.lines().filter_map(|line| line.split_once("anew ")?.1.parse().ok()).collect();
        assert!(revs.len() == 1 && revs[0] > with.last && told.lines().count() == programs, "{told}");
        assert_eq!(with_data_dir(&data, ledger::book), Ok(Some(Book { last: revs[0], ..with.clone() })));
        assert!(std::fs::read(data.join("sync.db.broken")).unwrap() == broken["sync.db"]);
    }
}

#[test]
fn what_is_read_is_all_from_one_moment() {
    let tmp = tempfile::tempdir().unwrap();
    put_files(tmp.path(), &some_games().0);
    let without = with_data_dir(tmp.path(), ledger::book).unwrap().unwrap();
    let mut with = Book { device: "with".into(), ..without.clone() };
    with.games.insert("new".into(), record("new", 3));
    // Another thread puts that one in and takes it out, again and again.
    let enough = AtomicBool::new(false);
    std::thread::scope(|threads| {
        threads.spawn(|| {
            with_data_dir(tmp.path(), || {
                while !enough.load(Relaxed) {
                    for is in [&with, &without] {
                        ledger::change(0, &is.device, &BTreeMap::from([("new".into(), is.games.get("new").cloned())])).unwrap();
                        std::thread::sleep(Duration::from_micros(300));
                    }
                }
            })
        });
        let (mut seen, mut other, start) = ([0, 0], None, Instant::now());
        with_data_dir(tmp.path(), || {
            while other.is_none() && (seen.iter().sum::<usize>() < times(300) || seen.contains(&0) && start.elapsed() < Duration::from_secs(60)) {
                let now = ledger::book();
                let is = |it: &Book| matches!(&now, Ok(Some(now)) if (&now.device, &now.games) == (&it.device, &it.games));
                match [&with, &without].into_iter().position(is) {
                    Some(which) => seen[which] += 1,
                    None => other = Some(now),
                }
            }
        });
        // Before anything else here can go wrong: the thread goes on until then.
        enough.store(true, Relaxed);
        assert_eq!(other, None);
        assert!(!seen.contains(&0), "{seen:?}");
    });
}
