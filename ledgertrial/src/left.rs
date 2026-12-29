//! What programs that were ended leave of the lock files: the next ones go on within seconds, whatever lies there, and never are two in at once. Then
//! one of them is ended before each change that it makes while it queues.
use crate::ledger::trial::turn;
use crate::{another, fresh, say};
use anyhow::Result;
use std::fs::OpenOptions;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Waits for its turn, stays for some milliseconds, and says how long it waited and whether it was alone.
pub fn one(dir: &Path, stay: u64) -> Result<()> {
    let t = Instant::now();
    match turn(dir) {
        Ok(held) => {
            let took = t.elapsed();
            let inside = dir.join("inside");
            let alone = OpenOptions::new().write(true).create_new(true).open(&inside).is_ok();
            say("in");
            std::thread::sleep(Duration::from_millis(stay));
            if alone {
                let _ = std::fs::remove_file(&inside);
            }
            drop(held);
            say(format!("{} {}", took.as_millis(), if alone { "alone" } else { "together" }));
        }
        Err(no) => say(format!("{} {no}", t.elapsed().as_millis())),
    }
    Ok(())
}

/// No program has this number: Windows only gives multiples of 4, and Linux none that high. The rest is as this program says it of itself.
fn gone(like: &serde_json::Value, guarded: bool) -> Vec<u8> {
    let mut v = like.clone();
    v["pid"] = 2147483646u32.into();
    v["guarded"] = guarded.into();
    v.to_string().into_bytes()
}

const KINDS: [&str; 7] = ["nothing", "one that is gone", "one that is gone and had the lock of the system", "one that nobody wants", "an empty one", "half of one", "one that was tried and not removed"];
/// What lies at the first, the second and the third place, and the file that is only tried.
const ROWS: [[usize; 4]; 14] = [
    [0, 0, 0, 0], [1, 0, 0, 0], [2, 0, 0, 0], [3, 0, 0, 0], [4, 0, 0, 0], [5, 0, 0, 0], [0, 1, 0, 0],
    [1, 1, 1, 0], [3, 4, 1, 0], [4, 4, 4, 6], [1, 0, 1, 6], [0, 4, 0, 0], [2, 5, 3, 0], [3, 3, 3, 6],
];

fn put(dir: &Path, like: &serde_json::Value, row: &[usize; 4]) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    for (at, kind) in ["sync.lock", "sync.lock.2", "sync.lock.3", "sync.lock.try"].iter().zip(row) {
        let text = match kind {
            1 => gone(like, false),
            2 => gone(like, true),
            3 => { let mut t = gone(like, false); t[0] = b'x'; t }
            4 => Vec::new(),
            5 | 6 => gone(like, false)[..12].to_vec(),
            _ => continue,
        };
        std::fs::write(dir.join(at), text)?;
    }
    Ok(())
}

fn start(dir: &Path, guarded: bool, stay: u64, apart: bool) -> Command {
    let mut c = another(apart);
    c.args(["in-left", dir.to_str().unwrap(), &stay.to_string()]).stdout(Stdio::piped());
    if !guarded {
        c.env("NO_GUARD", "1");
    }
    c
}
fn row_files(dir: &Path) -> usize {
    std::fs::read_dir(dir).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("sync.lock") && !e.file_name().to_string_lossy().ends_with("guard")).count()
}

/// `programs` at once, `times` over, for everything that can lie there.
pub fn left(programs: usize, times: usize) -> Result<()> {
    let dir = fresh("left");
    let like = {
        let _held = turn(&dir).map_err(|e| anyhow::anyhow!(e))?;
        serde_json::from_slice(&std::fs::read(dir.join("sync.lock"))?)?
    };
    let mut wrong = 0;
    // All have the lock of the system; none has; every second one has.
    for (n, how) in ["with the lock of the system", "without", "half of them without"].iter().enumerate() {
        let mut all = Vec::new();
        for (r, row) in ROWS.iter().enumerate() {
            for t in 0..times {
                let d = dir.join(format!("{n}-{r}-{t}"));
                put(&d, &like, row)?;
                // Nobody knows whether the other one in a sandbox is still there when neither has the lock: then all have it.
                let kids: Vec<_> = (0..programs).map(|i| start(&d, n == 0 || n == 2 && i % 2 == 0, 3, i % 2 == 1).spawn().unwrap()).collect();
                all.push((r, d, kids));
            }
        }
        let (mut slowest, mut together, mut not, mut files) = ([0u64; ROWS.len()], 0, 0, 0);
        for (r, d, kids) in all {
            for mut k in kids {
                let mut o = String::new();
                k.stdout.take().unwrap().read_to_string(&mut o)?;
                k.wait()?;
                let (took, what) = o.trim().lines().last().and_then(|l| l.split_once(' ')).unwrap_or(("0", "ended by itself"));
                slowest[r] = slowest[r].max(took.parse().unwrap());
                together += usize::from(what == "together");
                if what != "together" && what != "alone" {
                    not += 1;
                    println!("    {:?}: {what}", ROWS[r]);
                }
            }
            files = files.max(row_files(&d));
        }
        wrong += together + not;
        println!("{how}, {programs} at once, {times} times each: two in at once {together}, not in at all {not}, lock files left in the end at most {files}; the slowest:");
        for (r, s) in ROWS.iter().zip(slowest) {
            println!("    {:.1} s: first {}, second {}, third {}{}", s as f64 / 1000.0, KINDS[r[0]], KINDS[r[1]], KINDS[r[2]], if r[3] > 0 { ", and one that was tried" } else { "" });
        }
    }
    // Ended before each change that it makes itself: to its own file, to the ones in front.
    let (mut ends, mut slowest, mut not) = (0, 0, 0);
    for guarded in [true, false] {
        for (r, row) in ROWS.iter().enumerate() {
            let mut kids = Vec::new();
            for k in 1..=12 {
                let d = dir.join(format!("end-{guarded}-{r}-{k}"));
                put(&d, &like, row)?;
                kids.push((d.clone(), start(&d, guarded, 0, false).env("DO", "end").env("AT", k.to_string()).spawn()?));
            }
            let mut next = Vec::new();
            for (d, mut c) in kids {
                if c.wait()?.code() == Some(99) {
                    ends += 1;
                    let _ = std::fs::remove_file(d.join("inside"));
                    next.push(start(&d, guarded, 0, false).spawn()?);
                }
            }
            for mut c in next {
                let mut o = String::new();
                c.stdout.take().unwrap().read_to_string(&mut o)?;
                c.wait()?;
                let (took, what) = o.trim().lines().last().and_then(|l| l.split_once(' ')).unwrap_or(("0", "ended by itself"));
                slowest = slowest.max(took.parse::<u64>().unwrap());
                not += usize::from(what != "alone");
            }
        }
    }
    println!("ended before each change it made while it queued: {ends} times, the next one was in after {:.1} s at most, not in at all {not}", slowest as f64 / 1000.0);
    println!("wrong or failed: {}", wrong + not);
    std::fs::remove_dir_all(dir)?;
    Ok(())
}
