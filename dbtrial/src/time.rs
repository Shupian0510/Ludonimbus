//! How long it takes, and how often the disk is made to write.
use crate::world::{key, read_json, Way, World};
use crate::{changes, fresh, name};
use anyhow::Result;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

fn mid(mut v: Vec<f64>) -> String {
    v.sort_by(f64::total_cmp);
    format!("{:.2} ms (9 of 10 under {:.2})", v[v.len() / 2], v[v.len() * 9 / 10])
}
fn ms(f: impl FnOnce()) -> f64 {
    let t = Instant::now();
    f();
    t.elapsed().as_secs_f64() * 1000.0
}

/// What the launcher does before a game starts: opens the records and reads the one of this game.
pub fn open(dir: &Path, way: Way, g: &str) -> Result<()> {
    if g != "-" {
        let w = World::new(dir, way);
        w.says(g)?;
    }
    Ok(())
}

pub fn time(way: Way, games: usize) -> Result<()> {
    let dir = fresh("time");
    let w = World::new(&dir, way);
    w.make(games)?;
    let g = key(games / 2);
    let n0 = w.queued(&g)?;
    let whole: Vec<f64> = (1..=200).map(|i| ms(|| w.note(&g, n0 + i).unwrap())).collect();
    println!("{:<12} {games} games: a new version noted everywhere {}", name(way), mid(whole));
    match way {
        Way::Db(_) => {
            let s = w.store();
            let r = s.read(&g).map_err(crate::world::said)?.unwrap();
            println!("{:<12} {games} games: one change of a record {}", "", mid((0..200).map(|_| ms(|| { s.change(&g, |x| Some(x.unwrap().record)).unwrap(); })).collect()));
            println!("{:<12} {games} games: opened, one record read, closed {}", "", mid((0..200).map(|_| ms(|| { s.read(&g).unwrap(); })).collect()));
            println!("{:<12} {games} games: all records read {}", "", mid((0..100).map(|_| ms(|| assert_eq!(s.all().unwrap().len(), games))).collect()));
            println!("{:<12} {games} games: only the number of each {}", "", mid((0..100).map(|_| ms(|| assert_eq!(s.revs().unwrap().len(), games))).collect()));
            let c = s.alone().map_err(crate::world::said)?;
            let texts = || { let mut q = c.prepare("SELECT key, rev, record, sum FROM game").unwrap(); let v: Vec<(String, i64, String, Vec<u8>)> = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap().map(Result::unwrap).collect(); v };
            println!("{:<12} {games} games: all records, the text only {}", "", mid((0..100).map(|_| ms(|| assert_eq!(texts().len(), games))).collect()));
            let t = texts();
            println!("{:<12} {games} games: the checksums of all of them {}", "", mid((0..100).map(|_| ms(|| assert!(t.iter().all(|(k, r, x, s)| crate::store::sum(k, *r as u64, x) == *s)))).collect()));
            println!("{:<12} {games} games: all of them made into values {}", "", mid((0..100).map(|_| ms(|| assert!(t.iter().map(|x| serde_json::from_str::<serde_json::Value>(&x.2).unwrap()).collect::<Vec<_>>().len() == games))).collect()));
            println!("{:<12} {games} games: the same, one after the other let go {}", "", mid((0..100).map(|_| ms(|| assert!(t.iter().all(|x| serde_json::from_str::<serde_json::Value>(&x.2).unwrap().is_object())))).collect()));
            drop(c);
            println!("{:<12} {games} games: all checked for damage {}", "", mid((0..50).map(|_| ms(|| s.check().unwrap())).collect()));
            println!("{:<12} {games} games: file {} KB, one record {} bytes", "", std::fs::metadata(&s.path)?.len() / 1024, r.record.to_string().len());
        }
        Way::PerGame => {
            let one = dir.join("ledger").join(format!("{g}.json"));
            let b = std::fs::read(&one)?;
            println!("{:<12} {games} games: one change of a record {}", "", mid((0..200).map(|_| ms(|| { let _ = read_json(&one).unwrap(); crate::world::replace(&one, &b).unwrap(); })).collect()));
            println!("{:<12} {games} games: one record read {}", "", mid((0..200).map(|_| ms(|| { read_json(&one).unwrap(); })).collect()));
            println!("{:<12} {games} games: all records read {}", "", mid((0..100).map(|_| ms(|| assert_eq!(std::fs::read_dir(dir.join("ledger")).unwrap().flatten().filter(|e| read_json(&e.path()).is_ok()).count(), games))).collect()));
        }
        Way::Files => println!("{:<12} {games} games: the two old files read {}", "", mid((0..100).map(|_| ms(|| { w.old(&g).unwrap(); })).collect())),
    }
    // How often the disk has to write before it goes on: the same for every disk, slow or quick.
    let (a, b) = (changes(&name(way), &dir, &g, &["run", "1"])?, changes(&name(way), &dir, &g, &["run", "11"])?);
    println!("{:<12} a new version noted everywhere: {} changes to files, the disk made to write {} times", "", (b.0 - a.0) / 10, (b.1 - a.1) as f64 / 10.0);
    // A program that starts, reads and ends, against one that only starts and ends.
    let run = |g: &str| ms(|| assert!(Command::new(crate::me()).args(["open", &name(way), dir.to_str().unwrap(), g]).status().unwrap().success()));
    let (mut a, mut b) = (Vec::new(), Vec::new());
    for _ in 0..100 {
        a.push(run("-"));
        b.push(run(&g));
    }
    println!("{:<12} a program started and ended {}, the same and the records of one game read {}", "", mid(a), mid(b));
    std::fs::remove_dir_all(dir)?;
    Ok(())
}
