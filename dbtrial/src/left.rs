//! What programs that were ended leave lying of the lock file: the next one goes on within seconds, whatever it is, whatever the clock says, and
//! wherever the one that was just removing it was ended; and never are two in at once.
use crate::lock::{hold, No};
use crate::{fresh, me, say};
use anyhow::Result;
use std::fs::OpenOptions;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

/// Takes the lock, stays for some milliseconds, and says how long it waited and whether it was alone.
pub fn one(dir: &Path, stay: u64) -> Result<()> {
    let t = Instant::now();
    match hold(&dir.join("sync.lock"), Duration::from_secs(10)) {
        Ok(h) => {
            let took = t.elapsed();
            let inside = dir.join("inside");
            let alone = OpenOptions::new().write(true).create_new(true).open(&inside).is_ok();
            std::thread::sleep(Duration::from_millis(stay));
            if alone {
                let _ = std::fs::remove_file(&inside);
            }
            drop(h);
            say(format!("{} {}", took.as_millis(), if alone { "alone" } else { "together" }));
        }
        Err(No::Busy) => say(format!("{} busy", t.elapsed().as_millis())),
        Err(No::Trouble(e)) => say(format!("{} trouble: {e}", t.elapsed().as_millis())),
    }
    Ok(())
}

const LOCKS: [&str; 4] = ["of a program that is gone", "empty", "half written", "none"];
const MARKS: [&str; 5] = ["no mark", "a mark", "a mark from in an hour", "a mark an hour old", "a mark from 1970"];

fn put(dir: &Path, lock: usize, mark: usize) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    let at = dir.join("sync.lock");
    match lock {
        // No program has this number: Windows only gives multiples of 4, and Linux none that high.
        0 => std::fs::write(&at, r#"{"pid":2147483646,"started":1,"long":true,"token":"0","guarded":false}"#)?,
        1 => std::fs::write(&at, "")?,
        2 => std::fs::write(&at, r#"{"pid":21474"#)?,
        _ => {}
    }
    if mark > 0 {
        let f = OpenOptions::new().write(true).create(true).truncate(true).open(dir.join("sync.lock.break"))?;
        let now = SystemTime::now();
        match mark {
            2 => f.set_modified(now + Duration::from_secs(3600))?,
            3 => f.set_modified(now - Duration::from_secs(3600))?,
            4 => f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1))?,
            _ => {}
        }
    }
    Ok(())
}

fn start(dir: &Path, guarded: bool, stay: u64) -> Command {
    let mut c = Command::new(me());
    c.args(["in-left", dir.to_str().unwrap(), &stay.to_string()]).stdout(Stdio::piped());
    if !guarded {
        c.env("NO_GUARD", "1");
    }
    c
}

/// `programs` at once wait for it, `times` over, for everything that can lie there; then the one that removes it is ended before each change.
/// only: just the first, second... of what the lock file can be, for programs that can't get the lock of the system: that is where two may get in at once.
pub fn left(programs: usize, times: usize, only: usize) -> Result<()> {
    let dir = fresh("left");
    let mut wrong = 0;
    for guarded in [true, false] {
        for lock in 0..LOCKS.len() {
            if only > 0 && (guarded || lock + 1 != only) {
                continue;
            }
            // All of them at the same time: most of it is waiting.
            let mut all = Vec::new();
            for mark in 0..MARKS.len() {
                for t in 0..times {
                    let d = dir.join(format!("{guarded}-{lock}-{mark}-{t}"));
                    put(&d, lock, mark)?;
                    all.push((mark, (0..programs).map(|_| start(&d, guarded, 3).spawn().unwrap()).collect::<Vec<_>>()));
                }
            }
            let (mut slowest, mut together, mut not) = ([0u64; MARKS.len()], 0, 0);
            for (mark, kids) in all {
                for mut k in kids {
                    let mut o = String::new();
                    k.stdout.take().unwrap().read_to_string(&mut o)?;
                    k.wait()?;
                    let (took, what) = o.trim().split_once(' ').unwrap_or(("0", "ended by itself"));
                    slowest[mark] = slowest[mark].max(took.parse().unwrap());
                    together += usize::from(what == "together");
                    not += usize::from(what != "together" && what != "alone");
                }
            }
            wrong += together + not;
            println!(
                "{}, {programs} at once, {times} times each: the lock file {}: the slowest {}; two in at once {together}, not in at all {not}",
                if guarded { "with the lock of the system" } else { "without" },
                LOCKS[lock],
                MARKS.iter().zip(slowest).map(|(m, s)| format!("{m} {:.1} s", s as f64 / 1000.0)).collect::<Vec<_>>().join(", ")
            );
        }
    }
    // Ended before each change that it makes itself: to the mark, to what was left behind, to its own file.
    let (mut ends, mut slowest, mut not) = (0, 0, 0);
    for guarded in if only > 0 { &[][..] } else { &[true, false] } {
        let guarded = *guarded;
        for lock in 0..LOCKS.len() {
            for mark in [0, 1] {
                let mut kids = Vec::new();
                for k in 1..=8 {
                    let d = dir.join(format!("end-{guarded}-{lock}-{mark}-{k}"));
                    put(&d, lock, mark)?;
                    kids.push((d.clone(), start(&d, guarded, 0).env("DO", "end").env("AT", k.to_string()).spawn()?));
                }
                let mut next = Vec::new();
                for (d, mut c) in kids {
                    if c.wait()?.code() == Some(99) {
                        ends += 1;
                        let _ = std::fs::remove_file(d.join("inside"));
                        next.push(start(&d, guarded, 0).spawn()?);
                    }
                }
                for mut c in next {
                    let mut o = String::new();
                    c.stdout.take().unwrap().read_to_string(&mut o)?;
                    c.wait()?;
                    let (took, what) = o.trim().split_once(' ').unwrap_or(("0", "ended by itself"));
                    slowest = slowest.max(took.parse::<u64>().unwrap());
                    not += usize::from(what != "alone");
                }
            }
        }
    }
    println!("ended before each change it made while it got the lock: {ends} times, the next one was in after {:.1} s at most, not in at all {not}", slowest as f64 / 1000.0);
    println!("wrong or failed: {}", wrong + not);
    std::fs::remove_dir_all(dir)?;
    Ok(())
}
