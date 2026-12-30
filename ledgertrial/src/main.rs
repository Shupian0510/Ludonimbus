//! The sync records of step 3a (`src/ledger/`, as it is in the product) tried where they will run: on Windows, a Linux PC, a Steam Deck, DroidDeck.
//! It works with files of its own in a folder of its own, and never touches a real save, a setting or a cloud drive.
//!   who                                what a lock file can say of a program here, and which locks there are
//!   kill <way> <games> <times>         ended at a random moment, as often as said; what the places say after
//!   each <way> <games>                 ended before each single change to a file, one after the other
//!   full|fail <way> <games>            the disk full from each such change on; one of them failing
//!   many <way> <programs> <times> [<without>]
//!                                      several programs at once, one of them ended at a time; `without`: so many of
//!                                      them find that the system has no locks, the others find that it has
//!   damage <games> <n>                 the database or the old files damaged, gone or put back, in every way; mended
//!   mend <programs> <n> [<without>]    damaged while several programs work with it, all mend, one of them is ended
//!   stop <way> <games>                 one program stands still in the middle of a write, what the others get
//!   left <programs> <times>            what programs that were ended leave of the lock files, and who goes on after them
//!   queue <programs> <pause> <seconds> how long one waits for the others when each writes every so many ms
//!   fill <games>                       WHERE is on a small disk of its own, which is filled to the last byte
//!   time <way> <games>                 how long
//!   make|look                          used by blocktrial, which does the same on a real file system
//!   power <way> <operations> <n>       the power goes at any moment: n random ways of what had reached the disk.
//!                                      Only on Linux, through io.so (io.c): beside the program, or where IO_SO says
//! ways: files (today), ledger (step 3a)
//! WHERE=<folder>   where it works; else the folder for temporary files
//! EVERY=<n>        each, full, fail and stop: only every n-th change, to see quickly whether they run
//! SANDBOX=1        many, left: every second program sees no processes but its own, as in a Flatpak (needs `unshare`)
//! NO_LOCKS, NO_GUARD   see moment.rs
#![allow(dead_code)] // step 3a's module has more than is used here
/// As in the product: Chinese or English. English here.
#[macro_export]
macro_rules! tr {
    ($zh:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        if false { format!($zh $(, $arg)*) } else { format!($en $(, $arg)*) }
    };
}
mod damage;
mod disk;
mod fill;
mod ledger;
mod left;
mod lock;
mod logger;
mod many;
mod mending;
mod moment;
mod paths;
mod power;
mod process;
mod rush;
mod steps;
mod store;
mod time;
mod util;
mod who;
mod world;
use anyhow::Result;
use rand::Rng;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use world::{key, lock, Way, World};

pub fn me() -> PathBuf {
    std::env::current_exe().unwrap()
}
pub fn shim() -> PathBuf {
    std::env::var_os("IO_SO").map(PathBuf::from).unwrap_or_else(|| me().with_file_name("io.so"))
}
pub fn fresh(name: &str) -> PathBuf {
    let d = std::env::var_os("WHERE").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join(format!("ledgertrial-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
pub fn copy(from: &Path, to: &Path) {
    let _ = std::fs::remove_dir_all(to);
    if cfg!(unix) {
        assert!(Command::new("cp").arg("-a").arg(from).arg(to).status().unwrap().success());
    } else {
        copy_folder(from, to).unwrap();
    }
}

fn copy_folder(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let (e, p) = e.map(|e| (e.path(), to.join(e.file_name())))?;
        if e.is_dir() {
            copy_folder(&e, &p)?;
        } else {
            std::fs::copy(&e, &p)?;
        }
    }
    Ok(())
}

/// Which changes `each`, `full`, `fail` and `stop` go through: all, or every n-th.
pub fn every() -> usize {
    std::env::var("EVERY").ok().and_then(|v| v.parse().ok()).filter(|n| *n > 0).unwrap_or(1)
}

fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let s = |i: usize| a.get(i).map(String::as_str).unwrap_or_default();
    let n = |i: usize| s(i).parse::<usize>().expect("a number");
    if cfg!(not(target_os = "linux")) && s(0) == "power" {
        println!("power: only on Linux, it works through io.so");
        return Ok(());
    }
    steps::install();
    let or0 = |i: usize| if a.len() > i { n(i) } else { 0 };
    let done = match s(0) {
        "writer" => writer(Path::new(s(2)), Way::parse(s(1)), s(3)),
        "none" => Ok(()),
        "once" => once(Path::new(s(2)), Way::parse(s(1)), s(3)),
        "run" => run(Path::new(s(2)), Way::parse(s(1)), s(3), n(4)),
        "lister" => many::lister(Path::new(s(2)), Way::parse(s(1))),
        "make" => World::new(Path::new(s(2)), Way::parse(s(1))).make(n(3)),
        "look" => look_at(&World::new(Path::new(s(2)), Way::parse(s(1))), &a[3..]),
        "kill" => kill(Way::parse(s(1)), n(2), n(3)),
        "each" => each(Way::parse(s(1)), n(2)),
        "full" | "fail" => trouble(s(0), Way::parse(s(1)), n(2)),
        "many" => many::many(Way::parse(s(1)), n(2), n(3), or0(4)),
        "power" => power::power(Way::parse(s(1)), n(2), n(3)),
        "damage" => damage::damage(n(1), n(2)),
        "mend" => mending::mending(n(1), n(2), or0(3)),
        "stop" => mending::stop(Way::parse(s(1)), n(2)),
        "worker" => mending::worker(Path::new(s(2)), s(3)),
        "queue" => rush::queue(n(1), n(2) as u64, n(3) as u64),
        "in-queue" => rush::one(Path::new(s(2)), s(3)),
        "left" => left::left(n(1), n(2)),
        "in-left" => left::one(Path::new(s(1)), n(2) as u64),
        "who" => who::who(),
        "fill" => fill::fill(n(1)),
        "time" => time::time(Way::parse(s(1)), n(2)),
        "open" => time::open(Path::new(s(2)), Way::parse(s(1)), s(3), a.get(4).is_some_and(|x| x == "picked")),
        _ => {
            println!("SQLite {}, step 3a's module at {}", rusqlite::version(), include_str!("../3a-commit.txt").trim());
            Ok(())
        }
    };
    steps::tell();
    done
}

fn say(x: impl std::fmt::Display) {
    let mut o = std::io::stdout().lock();
    // One write, so that it is said whole or not at all.
    let _ = o.write_all(format!("{x}\n").as_bytes());
    let _ = o.flush();
}

/// Notes one version after the other until it is ended. Says each one that is done.
fn writer(dir: &Path, way: Way, g: &str) -> Result<()> {
    let w = World::new(dir, way);
    let held = lock(&dir.join(format!("{g}.lock")))?;
    w.finish(g)?;
    let mut n = w.queued(g)?;
    say("go");
    loop {
        n += 1;
        w.note(g, n)?;
        say(n);
        let _ = &held;
    }
}

fn once(dir: &Path, way: Way, g: &str) -> Result<()> {
    run(dir, way, g, 1)
}

/// A few versions, and what went wrong with each: the program itself goes on.
fn run(dir: &Path, way: Way, g: &str, times: usize) -> Result<()> {
    let w = World::new(dir, way);
    let _held = match lock(&dir.join(format!("{g}.lock"))) {
        Ok(h) => h,
        Err(e) => {
            (0..times).for_each(|_| say(format!("error {e:#}").replace('\n', " ")));
            return Ok(());
        }
    };
    for _ in 0..times {
        let done = w.finish(g).and_then(|_| {
            let n = w.queued(g)? + 1;
            w.note(g, n).map(|()| n)
        });
        match done {
            Ok(n) => say(n),
            Err(e) => say(format!("error {e:#}").replace('\n', " ")),
        }
    }
    Ok(())
}

#[derive(Default, Debug)]
pub struct Seen {
    pub times: usize,
    pub apart: usize,
    pub halfway: usize,
    pub behind: usize,
    pub unreadable: usize,
    pub lost: usize,
    pub wrong: usize,
}

impl std::fmt::Display for Seen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} times: the places disagree {}, unreadable {}, said to be done and gone {}, taken for somebody else's {}; halfway and put right {}, old files behind and put right {}",
            self.times, self.apart, self.unreadable, self.lost, self.wrong, self.halfway, self.behind
        )
    }
}

/// Looks at the game as the next program does: puts right what it can, then the places have to say the same.
pub fn look(w: &World, g: &str, acked: u64, seen: &mut Seen) {
    seen.times += 1;
    match w.finish(g) {
        Ok("halfway, put right") => seen.halfway += 1,
        Ok("old files behind, put right") => seen.behind += 1,
        // Nobody but this version was here, and nothing was lost.
        Ok("1.1.1 was here, taken in" | "one more in the queue, taken in" | "in doubt, as the old file says" | "rebuilt" | "taken over") => seen.wrong += 1,
        Ok(_) => {}
        Err(e) => {
            seen.unreadable += 1;
            eprintln!("{e:#}");
            return;
        }
    }
    match w.says(g) {
        Ok(v) => {
            if v.iter().any(|x| *x != v[0]) {
                seen.apart += 1;
                if w.way == Way::Files {
                    // Put right, so that each time counts for itself.
                    let top = v[0];
                    for (p, f) in [(w.state(), "last"), (w.config(), "follows")] {
                        let mut j = world::read_json(&p).unwrap();
                        j[g][f] = top.into();
                        std::fs::write(p, j.to_string()).unwrap();
                    }
                }
            }
            if v.iter().any(|x| *x < acked) {
                seen.lost += 1;
            }
        }
        Err(e) => {
            seen.unreadable += 1;
            eprintln!("{e:#}");
        }
    }
    if w.way == Way::Ledger {
        // Looks at all that is in the file. When something was wrong it is mended now, and counts all the same.
        match damage::mend(w) {
            Ok("whole") => {}
            other => {
                seen.unreadable += 1;
                eprintln!("{g}: {other:?}");
            }
        }
    }
}

/// For blocktrial: looks at some games, each with the last version that was said to be done, and says the numbers only.
fn look_at(w: &World, games: &[String]) -> Result<()> {
    let mut seen = Seen::default();
    for g in games.chunks(2) {
        look(w, &g[0], g[1].parse()?, &mut seen);
    }
    say(format!("{} {} {} {} {} {} {}", seen.times, seen.apart, seen.unreadable, seen.lost, seen.wrong, seen.halfway, seen.behind));
    Ok(())
}

/// This program once more. `apart`: it sees no processes but its own, as in a Flatpak.
pub fn another(apart: bool) -> Command {
    if !(apart && std::env::var_os("SANDBOX").is_some()) {
        return Command::new(me());
    }
    let mut c = Command::new("unshare");
    // Ended along with `unshare`, which only waits for it.
    c.args(["--user", "--map-current-user", "--pid", "--fork", "--mount-proc", "--kill-child"]).arg(me());
    c
}

/// `without`: it finds that the system has no locks.
pub fn spawn(way: &str, dir: &Path, g: &str, role: &str, without: bool, apart: bool) -> std::process::Child {
    let mut c = another(apart);
    c.args([role, way, dir.to_str().unwrap(), g]).stdout(Stdio::piped());
    if without {
        c.env("NO_LOCKS", "1");
    }
    c.spawn().unwrap()
}

fn name(way: Way) -> String {
    match way {
        Way::Files => "files".into(),
        Way::Ledger => "ledger".into(),
    }
}

fn kill(way: Way, games: usize, times: usize) -> Result<()> {
    let dir = fresh("kill");
    let w = World::new(&dir, way);
    w.make(games)?;
    let g = key(games / 2);
    let mut seen = Seen::default();
    let mut done = 0;
    for _ in 0..times {
        let mut p = spawn(&name(way), &dir, &g, "writer", false, false);
        let mut out = BufReader::new(p.stdout.take().unwrap());
        let mut line = String::new();
        out.read_line(&mut line)?;
        assert_eq!(line.trim(), "go");
        std::thread::sleep(Duration::from_micros(rand::thread_rng().gen_range(5_000..50_000)));
        p.kill()?;
        p.wait()?;
        let acked = out.lines().map_while(Result::ok).filter_map(|l| l.parse().ok()).max().unwrap_or(done);
        done = acked;
        look(&w, &g, acked, &mut seen);
        // The queue doesn't grow without end.
        for e in std::fs::read_dir(dir.join("pending").join(&g))?.flatten() {
            if e.path().file_stem().unwrap().to_string_lossy().parse::<u64>().is_ok_and(|n| n + 3 < acked) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    println!("{:<12} {games} games, ended at random, {seen}", name(way));
    std::fs::remove_dir_all(dir)?;
    Ok(())
}

pub fn with_shim(way: &str, dir: &Path, g: &str, role: &[&str], env: &[(&str, String)]) -> std::process::Output {
    let mut c = Command::new(me());
    c.args([role[0], way, dir.to_str().unwrap(), g]).args(&role[1..]).env("LD_PRELOAD", shim()).env("IO_ROOT", dir);
    for (k, v) in env {
        c.env(k, v);
    }
    c.output().unwrap()
}

/// This program once more, and something goes wrong at its n-th change to a file: "end", "full", "fail" or "stop"
/// (steps.rs).
pub fn with_fault(way: &str, dir: &Path, g: &str, role: &[&str], what: &str, at: u64) -> Command {
    let mut c = Command::new(me());
    c.args([role[0], way, dir.to_str().unwrap(), g]).args(&role[1..]);
    c.env("DO", what).env("AT", at.to_string()).env("GO", dir.join("go"));
    c
}

/// How many changes to files the program makes this way, and how often it has the disk write.
pub fn changes(way: &str, dir: &Path, g: &str, role: &[&str]) -> Result<(u64, u64)> {
    let count = std::env::temp_dir().join(format!("ledgertrial-{}-count", std::process::id()));
    let _ = std::fs::remove_file(&count);
    Command::new(me()).args([role[0], way, dir.to_str().unwrap(), g]).args(&role[1..]).env("COUNT", &count).output()?;
    let t = std::fs::read_to_string(&count)?;
    let _ = std::fs::remove_file(&count);
    let mut v = t.split_whitespace().map(|x| x.parse::<u64>());
    Ok((v.next().unwrap()?, v.next().unwrap()?))
}

/// Ended before each single change to a file, from the first to the last of one operation.
fn each(way: Way, games: usize) -> Result<()> {
    let (start, dir) = (fresh("start"), fresh("each"));
    World::new(&start, way).make(games)?;
    let g = key(games / 2);
    // Some have been noted before.
    assert!(Command::new(me()).args(["run", &name(way), start.to_str().unwrap(), &g, "3"]).output()?.status.success());
    let mut seen = Seen::default();
    for k in (1..).step_by(every()) {
        copy(&start, &dir);
        let o = with_fault(&name(way), &dir, &g, &["once"], "end", k).output()?;
        if o.status.success() {
            println!("{:<12} {games} games, ended before each of {} changes, {seen}", name(way), k - 1);
            break;
        }
        look(&World::new(&dir, way), &g, 3, &mut seen);
    }
    std::fs::remove_dir_all(start)?;
    std::fs::remove_dir_all(dir)?;
    Ok(())
}

/// The disk is full from the n-th change on, or that one fails: the program says so and goes on, nothing is half
/// done that isn't put right, and once there is room again all goes on.
fn trouble(what: &str, way: Way, games: usize) -> Result<()> {
    let (start, dir) = (fresh("start"), fresh("trouble"));
    World::new(&start, way).make(games)?;
    let g = key(games / 2);
    assert!(Command::new(me()).args(["run", &name(way), start.to_str().unwrap(), &g, "3"]).output()?.status.success());
    let mut seen = Seen::default();
    let mut kinds = std::collections::BTreeMap::new();
    copy(&start, &dir);
    let total = changes(&name(way), &dir, &g, &["run", "3"])?.0;
    for k in (1..).step_by(every()) {
        copy(&start, &dir);
        // Three tries in one program: the disk stays full for all of them.
        let o = with_fault(&name(way), &dir, &g, &["run", "3"], what, k).output()?;
        let text = String::from_utf8_lossy(&o.stdout).into_owned();
        assert!(o.status.success() && text.lines().count() == 3, "ended by itself: {} {text} {}", o.status, String::from_utf8_lossy(&o.stderr));
        let bad: Vec<&str> = text.lines().filter(|l| l.starts_with("error")).collect();
        for b in &bad {
            // What the program tells its user: busy, full, can't be read now, damaged.
            let b = ["Busy", "Full", "Unreadable", "Newer", "Broken"].into_iter().find(|k| b.contains(k)).unwrap_or(b.split(": ").last().unwrap_or(b).trim());
            *kinds.entry(b.to_string()).or_insert(0) += 1;
        }
        let w = World::new(&dir, way);
        let acked = text.lines().filter_map(|l| l.parse().ok()).max().unwrap_or(3);
        look(&w, &g, acked, &mut seen);
        // Room again.
        let o = Command::new(me()).args(["run", &name(way), dir.to_str().unwrap(), &g, "1"]).output()?;
        let after = String::from_utf8_lossy(&o.stdout).trim().parse::<u64>();
        if after.is_err() {
            seen.unreadable += 1;
            eprintln!("doesn't go on: {}", String::from_utf8_lossy(&o.stdout));
        }
        if k > total {
            println!("{:<12} {games} games, {} {} changes, {seen}; it said {kinds:?}", name(way), if what == "full" { "disk full from each of" } else { "an error at each of" }, k - 1);
            break;
        }
    }
    std::fs::remove_dir_all(start)?;
    std::fs::remove_dir_all(dir)?;
    Ok(())
}
