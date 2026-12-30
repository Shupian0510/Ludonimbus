//! Several programs work with the records at the same time: how long does one of them wait for the others?
use crate::world::{key, said, Way, World};
use crate::{fresh, me, say};
use anyhow::Result;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Changes the record of its game again and again, with a pause in between, and says how long each took.
pub fn one(dir: &Path, g: &str) -> Result<()> {
    let ms = |k: &str| std::env::var(k).unwrap().parse::<u64>().unwrap();
    let (pause, end) = (Duration::from_millis(ms("PAUSE")), Instant::now() + Duration::from_secs(ms("SECONDS")));
    let s = World::new(dir, Way::Ledger).store();
    let mut took = Vec::new();
    let mut r = s.read(g).map_err(said)?.unwrap();
    while Instant::now() < end {
        r.record["time"] = took.len().into();
        let t = Instant::now();
        r.rev = s.write(g, Some(r.rev), 0, &r.record).map_err(said)?;
        took.push(t.elapsed().as_micros().to_string());
        std::thread::sleep(pause);
    }
    say(took.join(" "));
    Ok(())
}

pub fn queue(programs: usize, pause: u64, seconds: u64) -> Result<()> {
    let dir = fresh("queue");
    World::new(&dir, Way::Ledger).make(100)?;
    let disk = crate::disk::watch();
    let kids: Vec<_> = (0..programs)
        .map(|i| Command::new(me()).args(["in-queue", "ledger", dir.to_str().unwrap(), &key(i)]).env("PAUSE", pause.to_string()).env("SECONDS", seconds.to_string()).stdout(Stdio::piped()).spawn().unwrap())
        .collect();
    let mut all = Vec::new();
    for mut k in kids {
        let mut l = String::new();
        BufReader::new(k.stdout.take().unwrap()).read_line(&mut l)?;
        all.extend(l.split_whitespace().map(|x| x.parse::<u64>().unwrap() as f64 / 1000.0));
        if !k.wait()?.success() {
            println!("one of them ended by itself");
        }
    }
    all.sort_by(f64::total_cmp);
    let at = |p: f64| all[((all.len() - 1) as f64 * p) as usize];
    println!(
        "{programs} programs, each writes, then waits {pause} ms, for {seconds} s: {} writes, half took under {:.1} ms, 99 of 100 under {:.1}, 999 of 1000 under {:.1}, the slowest {:.1}; {}",
        all.len(), at(0.5), at(0.99), at(0.999), at(1.0), disk.said()
    );
    std::fs::remove_dir_all(dir)?;
    Ok(())
}
