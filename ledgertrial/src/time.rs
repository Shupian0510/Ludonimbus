//! How long it takes, and how often the disk is made to write.
use crate::ledger::trial::turn;
use crate::world::{key, said, Way, World};
use crate::{changes, fresh, name};
use anyhow::Result;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

fn half(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}
fn mid(mut v: Vec<f64>) -> String {
    format!("{:.2} ms (9 of 10 under {:.2})", half(&mut v), v[v.len() * 9 / 10])
}
fn ms(f: impl FnOnce()) -> f64 {
    let t = Instant::now();
    f();
    t.elapsed().as_secs_f64() * 1000.0
}

/// What the launcher does before a game starts: reads what the old files say of this game, and its record.
pub fn open(dir: &Path, way: Way, g: &str) -> Result<()> {
    if g != "-" {
        World::new(dir, way).says(g)?;
    }
    Ok(())
}

pub fn time(way: Way, games: usize) -> Result<()> {
    let dir = fresh("time");
    let w = World::new(&dir, way);
    w.make(games)?;
    let g = key(games / 2);
    let n0 = w.queued(&g)?;
    let say = |what: &str, v: Vec<f64>| println!("{:<8} {games} games: {what} {}", name(way), mid(v));
    say("a new version noted everywhere", (1..=200).map(|i| ms(|| w.note(&g, n0 + i).unwrap())).collect());
    say("the two old files read", (0..100).map(|_| ms(|| { w.old(&g).unwrap(); })).collect());
    if way == Way::Ledger {
        let s = w.store();
        let mut r = s.read(&g).map_err(said)?.unwrap();
        say("its turn had and let go of, nothing done", (0..200).map(|_| ms(|| drop(turn(&dir).unwrap()))).collect());
        say("one record read", (0..200).map(|_| ms(|| { s.read(&g).unwrap(); })).collect());
        say("one record written", (0..200).map(|i| {
            r.record["time"] = i.into();
            ms(|| r.rev = s.write(&g, Some(r.rev), 0, &r.record).unwrap())
        }).collect());
        say("all records read", (0..100).map(|_| ms(|| assert_eq!(s.all().unwrap().len(), games))).collect());
        say("only the number of each", (0..100).map(|_| ms(|| assert_eq!(s.revs().unwrap().len(), games))).collect());
        say("all looked at for damage", (0..50).map(|_| ms(|| assert!(!s.mend(&Default::default()).unwrap()))).collect());
        println!("{:<8} {games} games: file {} KB, one record {} bytes", name(way), std::fs::metadata(s.path())?.len() / 1024, r.record.to_string().len());
    }
    // How often the disk has to write before it goes on: the same for every disk, slow or quick.
    let (a, b) = (changes(&name(way), &dir, &g, &["run", "1"])?, changes(&name(way), &dir, &g, &["run", "11"])?);
    println!("{:<8} a new version noted everywhere: {} changes to files, the disk made to write {} times", name(way), (b.0 - a.0) / 10, (b.1 - a.1) as f64 / 10.0);
    // A program that only starts and ends; one that also reads the old files, as today; one that reads the record too. In turn, so that all have the same luck.
    let run = |way: &str, g: &str| ms(|| assert!(Command::new(crate::me()).args(["open", way, dir.to_str().unwrap(), g]).status().unwrap().success()));
    let (mut a, mut b, mut c) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..200 {
        a.push(run("files", "-"));
        b.push(run("files", &g));
        c.push(run(&name(way), &g));
    }
    let (x, y, z) = (half(&mut a), half(&mut b), half(&mut c));
    println!("{:<8} {games} games: a program started and ended {}", name(way), mid(a));
    println!("{:<8} {games} games: the same, the two old files read {}", name(way), mid(b));
    if way == Way::Ledger {
        println!("{:<8} {games} games: the same, and the record of one game {}", name(way), mid(c));
        println!("{:<8} {games} games: BEFORE A GAME STARTS: {:.2} ms longer than only starting, {:.2} of them for the record. The limit is 5", name(way), z - x, z - y);
    }
    std::fs::remove_dir_all(dir)?;
    Ok(())
}
