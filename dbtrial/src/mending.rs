//! The database is damaged while several programs work with it: each that notices mends it, one of them is ended at a
//! random moment. And a program that stands still in the middle of a write.
use crate::damage::mend;
use crate::store::Mode;
use crate::world::{key, lock, Way, World};
use crate::{copy, fresh, look, name, say, with_fault, Seen};
use anyhow::Result;
use rand::Rng;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Notes versions of its game for a moment, as a real program would: what is damaged is mended first, then it goes on.
pub fn worker(dir: &Path, g: &str) -> Result<()> {
    let w = World::new(dir, Way::Db(Mode::Truncate));
    let _held = lock(&dir.join(format!("{g}.lock")))?;
    say("go");
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    let end = Instant::now() + Duration::from_millis(400);
    let mut tries = 0;
    while Instant::now() < end {
        let done = w.finish(g).and_then(|did| {
            if did == "rebuilt" {
                say("rebuilt");
            }
            let n = w.queued(g)? + 1;
            w.note(g, n).map(|()| n)
        });
        match done {
            Ok(n) => {
                tries = 0;
                say(n);
            }
            Err(e) if format!("{e:#}").contains("Broken(") && tries < 5 => {
                tries += 1;
                match mend(&w) {
                    Ok(x) => say(format!("said {x}")),
                    Err(e) => say(format!("said not mended: {e:#}").replace('\n', " ")),
                }
            }
            Err(e) => {
                say(format!("error {e:#}").replace('\n', " "));
                return Ok(());
            }
        }
    }
    say("end");
    Ok(())
}

pub fn mending(programs: usize, times: usize, without: usize) -> Result<()> {
    let (start, dir) = (fresh("start"), fresh("mend"));
    let w = World::new(&start, Way::Db(Mode::Truncate));
    w.make(60)?;
    for i in 0..60 {
        w.note(&key(i), 1)?;
    }
    let good = std::fs::read(w.store().path)?;
    let w = World::new(&dir, Way::Db(Mode::Truncate));
    let mut rng = rand::thread_rng();
    let (mut seen, mut errors, mut rebuilt, mut mended, mut slowest, mut ended_mending, mut lost) = (Seen::default(), Vec::new(), 0, 0, 0, 0, 0);
    for t in 0..times {
        copy(&start, &dir);
        let mut kids: Vec<_> = (0..programs)
            .map(|i| {
                let mut c = Command::new(crate::me());
                c.args(["worker", "db-truncate", dir.to_str().unwrap(), &key(i)]).stdin(Stdio::piped()).stdout(Stdio::piped());
                if i < without {
                    c.env("NO_LOCKS", "1");
                }
                let mut p = c.spawn().unwrap();
                let mut out = BufReader::new(p.stdout.take().unwrap());
                let mut l = String::new();
                out.read_line(&mut l).unwrap();
                let read = std::thread::spawn(move || {
                    let mut t = Instant::now();
                    out.lines().map_while(Result::ok).map(|l| { let x = (l, t.elapsed().as_millis()); t = Instant::now(); x }).collect::<Vec<_>>()
                });
                (p, read)
            })
            .collect();
        // Damaged in a different way each time, always so that it is noticed soon: the first page, half of all, cut off.
        let mut b = good.clone();
        match t % 4 {
            0 => rng.fill(&mut b[..4096]),
            1 => b.truncate(rng.gen_range(4096..good.len())),
            2 => (0..b.len() / 4096).filter(|i| i % 2 == 0).for_each(|i| b[i * 4096..(i + 1) * 4096].fill(0)),
            _ => b = b"not a database".repeat(400),
        }
        std::fs::write(w.store().path, &b)?;
        for (p, _) in &mut kids {
            drop(p.stdin.take()); // they start
        }
        std::thread::sleep(Duration::from_micros(rng.gen_range(1_000..60_000)));
        kids[0].0.kill()?;
        let mut acked = Vec::new();
        for (i, (mut p, read)) in kids.into_iter().enumerate() {
            let s = p.wait()?;
            let said = read.join().unwrap();
            if i > 0 && !s.success() {
                errors.push(format!("ended by itself: {s}"));
            }
            slowest = slowest.max(said.iter().map(|x| x.1).max().unwrap_or(0));
            mended += said.iter().filter(|x| x.0 == "said mended").count();
            rebuilt += said.iter().filter(|x| x.0 == "rebuilt").count();
            errors.extend(said.iter().filter(|x| x.0.starts_with("error") || x.0.starts_with("said not")).map(|x| x.0.clone()));
            if i == 0 && !said.iter().any(|x| x.0 == "said mended" || x.0.parse::<u64>().is_ok()) {
                ended_mending += 1;
            }
            acked.push(said.iter().filter_map(|x| x.0.parse::<u64>().ok()).max().unwrap_or(1));
        }
        // The next program finds it whole, or mends it; then all places of every game say the same.
        if let Err(e) = mend(&w) {
            errors.push(format!("after: {e:#}"));
        }
        for i in 0..60 {
            // A record that was lost and is rebuilt is not a fault here.
            let did = w.finish(&key(i))?;
            if did == "taken over" {
                lost += 1;
            }
            look(&w, &key(i), acked.get(i).copied().unwrap_or(1), &mut seen);
        }
    }
    let how = if without > 0 { format!(", {without} of them find no locks") } else { String::new() };
    println!("{programs} programs{how}, the database damaged under them {times} times, one of them ended: mended {mended} times, {ended_mending} times the one that was ended hadn't got to writing, records rebuilt {rebuilt}, taken for new {lost}, slowest step {slowest} ms, errors {}", errors.len());
    println!("    after that, 60 games each time: {seen}");
    for e in errors.iter().take(6) {
        println!("    {e}");
    }
    std::fs::remove_dir_all(start)?;
    std::fs::remove_dir_all(dir)?;
    Ok(())
}

/// One program stands still before each of its changes to a file, one after the other; another one notes a version of
/// another game and reads all records meanwhile. Then the first goes on.
pub fn stop(way: Way, games: usize) -> Result<()> {
    let (start, dir) = (fresh("start"), fresh("stop"));
    World::new(&start, way).make(games)?;
    let (g, h) = (key(games / 2), key(1));
    assert!(Command::new(crate::me()).args(["run", &name(way), start.to_str().unwrap(), &g, "3"]).output()?.status.success());
    let mut seen = Seen::default();
    let (mut wrote, mut waited, mut read, mut unread, mut other) = (0, 0, 0, 0, Vec::new());
    let mut k = 0;
    loop {
        k += if k == 0 { 1 } else { crate::every() as u64 };
        copy(&start, &dir);
        let (go, wal) = (dir.join("go"), name(way).starts_with("db-wal"));
        let mut p = with_fault(&name(way), &dir, &g, &["once"], "stop", k).stdout(Stdio::piped()).spawn()?;
        // Still, or done. Through io.so the system says so, else the program itself.
        let mut done = false;
        if wal {
            while !std::fs::read_to_string(format!("/proc/{}/stat", p.id())).unwrap_or_default().contains(") T ") && !done {
                done = p.try_wait()?.is_some();
                std::thread::sleep(Duration::from_micros(300));
            }
        } else {
            // It may have told its result already, and then stand still before it lets go of its lock.
            let mut lines = BufReader::new(p.stdout.take().unwrap()).lines();
            done = !lines.any(|l| l.is_ok_and(|l| l.trim() == "still"));
        }
        if done {
            p.wait()?;
            break;
        }
        let mut w = World::new(&dir, way);
        w.wait = Duration::from_millis(60);
        match w.store().all() {
            Ok(_) => read += 1,
            Err(crate::store::Trouble::Busy) => unread += 1,
            Err(t) => other.push(format!("{k}: {t:?}")),
        }
        // The files today have a lock of the whole program as well: `state.lock`. It is not looked at here.
        let o = Command::new(crate::me()).args(["run", &name(way), dir.to_str().unwrap(), &h, "1"]).env("DB_WAIT", "60").env("LOCK_WAIT", "60").output()?;
        let t = String::from_utf8_lossy(&o.stdout).into_owned();
        if t.starts_with("error") {
            if t.contains("Busy") || t.contains("lock") { waited += 1 } else { other.push(format!("{k}: {t}")) }
        } else {
            wrote += 1;
        }
        std::fs::write(&go, "")?;
        #[cfg(unix)]
        if wal {
            unsafe { libc::kill(p.id() as i32, libc::SIGCONT) };
        }
        assert!(p.wait()?.success());
        look(&w, &g, 4, &mut seen);
        look(&w, &h, 0, &mut seen);
    }
    println!("{:<12} {games} games, one stands still before each of its {} changes: another program could read all records {read} times and not {unread}, note a version {wrote} times and not {waited}, other errors {}; after that {seen}", name(way), k - 1, other.len());
    for e in other.iter().take(5) {
        println!("    {e}");
    }
    std::fs::remove_dir_all(start)?;
    std::fs::remove_dir_all(dir)?;
    Ok(())
}
