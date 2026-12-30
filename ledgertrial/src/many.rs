//! Several programs at once: each notes versions of its own game, one more reads all of them again and again, as the
//! library page does. One of the writers is ended at a random moment and looked at while the others go on.
use crate::world::{key, Way, World};
use crate::{fresh, look, name, spawn, Seen};
use anyhow::Result;
use rand::Rng;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::time::{Duration, Instant};

pub fn lister(dir: &Path, way: Way) -> Result<()> {
    let w = World::new(dir, way);
    crate::say("go");
    loop {
        let t = Instant::now();
        let n = match way {
            Way::Ledger => match w.store().all() {
                Ok(v) => v.len(),
                Err(e) => {
                    crate::say(format!("error {e:?}"));
                    0
                }
            },
            Way::Files => crate::world::read_json(&w.state())?.as_object().map_or(0, |o| o.len()),
        };
        // And how many lock files stand in the row, wanted or not.
        let row = std::fs::read_dir(dir)?.flatten().filter(|e| e.file_name().to_string_lossy().starts_with("sync.lock") && !e.file_name().to_string_lossy().ends_with("guard")).count();
        crate::say(format!("{n} {} {row}", t.elapsed().as_micros()));
        std::thread::sleep(Duration::from_millis(5));
    }
}

struct Writer {
    child: std::process::Child,
    read: std::thread::JoinHandle<(u64, u64, Vec<String>, usize)>,
}

/// Collects what a program says: the last version done, the slowest one in ms, errors.
fn start(way: &str, dir: &Path, g: &str, role: &str, without: bool, apart: bool) -> Writer {
    let mut child = spawn(way, dir, g, role, without, apart);
    let out = child.stdout.take().unwrap();
    let read = std::thread::spawn(move || {
        let (mut last, mut slow, mut bad, mut t, mut row) = (0, 0, Vec::new(), Instant::now(), 0);
        for l in BufReader::new(out).lines().map_while(Result::ok) {
            if l.starts_with("error") {
                bad.push(l);
            } else if let [_, us, files] = l.split(' ').collect::<Vec<_>>()[..] {
                slow = slow.max(us.parse::<u64>().unwrap_or(0) / 1000);
                row = row.max(files.parse().unwrap_or(0));
            } else if let Ok(n) = l.parse() {
                last = n;
                slow = slow.max(t.elapsed().as_millis() as u64);
            }
            t = Instant::now();
        }
        (last, slow, bad, row)
    });
    Writer { child, read }
}

/// `without`: so many of the writers find that the system has no locks; all of them: the one that lists too.
pub fn many(way: Way, programs: usize, times: usize, without: usize) -> Result<()> {
    let dir = fresh("many");
    let w = World::new(&dir, way);
    w.make(100)?;
    let way_s = name(way);
    let disk = crate::disk::watch();
    let mut all: Vec<Writer> = (0..programs).map(|i| start(&way_s, &dir, &key(i), "writer", i < without, i % 2 == 1)).collect();
    let mut list = start(&way_s, &dir, "-", "lister", without >= programs, false);
    let (mut seen, mut slowest, mut bad, mut done) = (Seen::default(), 0, Vec::new(), 0);
    let mut end = |i: usize, all: &mut Vec<Writer>, seen: &mut Seen, again: bool| -> Result<()> {
        let mut p = std::mem::replace(&mut all[i], start(&way_s, &dir, &key(i), "none", false, false));
        let gone = p.child.try_wait()?;
        if let Some(s) = gone {
            bad.push(format!("a writer ended by itself: {s}"));
        }
        p.child.kill()?;
        p.child.wait()?;
        let (last, slow, b, _) = p.read.join().unwrap();
        slowest = slowest.max(slow);
        bad.extend(b);
        look(&w, &key(i), last, seen);
        done += last;
        for e in std::fs::read_dir(dir.join("pending").join(key(i)))?.flatten() {
            if e.path().file_stem().unwrap().to_string_lossy().parse::<u64>().is_ok_and(|n| n + 3 < last) {
                let _ = std::fs::remove_file(e.path());
            }
        }
        if again {
            all[i] = start(&way_s, &dir, &key(i), "writer", i < without, i % 2 == 1);
        }
        Ok(())
    };
    for _ in 0..times {
        std::thread::sleep(Duration::from_millis(rand::thread_rng().gen_range(20..80)));
        end(rand::thread_rng().gen_range(0..programs), &mut all, &mut seen, true)?;
    }
    for i in 0..programs {
        end(i, &mut all, &mut seen, false)?;
    }
    list.child.kill()?;
    list.child.wait()?;
    let (_, slow_list, bad_list, row) = list.read.join().unwrap();
    let mut how = if without > 0 { format!(", {without} of them find no locks") } else { String::new() };
    if std::env::var_os("SANDBOX").is_some() {
        how += ", every second one in a sandbox";
    }
    println!("{way_s:<12} {programs} programs and one that lists{how}, {seen}; slowest write {slowest} ms, slowest list {slow_list} ms, at most {row} lock files at once, errors {} and {}; {}", bad.len(), bad_list.len(), disk.said());
    for b in bad.iter().chain(&bad_list).take(5) {
        println!("    {b}");
    }
    std::fs::remove_dir_all(dir)?;
    Ok(())
}
