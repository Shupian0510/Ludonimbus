//! A disk that is really full, to the last byte. WHERE has to be on a small disk of its own.
use crate::store::{Mode, Trouble};
use crate::world::{key, Way, World};
use crate::{fresh, look, Seen};
use anyhow::{bail, Result};
use std::fs::File;
use std::io::Write;
use std::path::Path;

/// Takes all the room there is, in ever smaller pieces. Never more than 300 MB: then it isn't a small disk.
fn take_all(p: &Path) -> Result<u64> {
    let mut f = File::create(p)?;
    let (mut piece, mut all) = (1 << 20, 0u64);
    while piece > 0 {
        match f.write_all(&vec![7; piece]).and_then(|()| f.sync_all()) {
            Ok(()) => all += piece as u64,
            Err(_) => piece /= 2,
        }
        if all > 300 << 20 {
            drop(f);
            std::fs::remove_file(p)?;
            bail!("more than 300 MB free: WHERE has to be on a small disk of its own");
        }
    }
    Ok(all)
}

pub fn fill(games: usize) -> Result<()> {
    let dir = fresh("fill");
    let w = World::new(&dir, Way::Db(Mode::Truncate));
    w.make(games)?;
    let (mut seen, mut said, mut read, mut not_read) = (Seen::default(), std::collections::BTreeMap::new(), 0, 0);
    let filler = dir.join("filler");
    let mut last = 0;
    for left in [0usize, 1, 2, 4, 8, 16, 32, 64] {
        take_all(&filler)?;
        // So many KB are free again.
        let f = std::fs::OpenOptions::new().write(true).open(&filler)?;
        let size = f.metadata()?.len();
        f.set_len(size.saturating_sub(left as u64 * 1024))?;
        f.sync_all()?;
        drop(f);
        for i in 0..games.min(20) {
            let g = key(i);
            match w.store().read(&g) {
                Ok(Some(_)) => read += 1,
                e => {
                    not_read += 1;
                    eprintln!("{left} KB free: {e:?}");
                }
            }
            let done = w.finish(&g).and_then(|_| {
                let n = w.queued(&g)? + 1;
                w.note(&g, n).map(|()| n)
            });
            match done {
                Ok(n) => last = n,
                Err(e) => {
                    let t = format!("{e:#}");
                    let kind = if t.contains(&format!("{:?}", Trouble::Full)) { "full" } else { t.rsplit(':').next().unwrap_or(&t).trim() };
                    *said.entry(kind.to_string()).or_insert(0) += 1;
                }
            }
        }
        std::fs::remove_file(&filler)?;
        // Room again: everything is as it was, or as it was to be, and all goes on.
        for i in 0..games.min(20) {
            let g = key(i);
            look(&w, &g, 0, &mut seen);
            let n = w.queued(&g)? + 1;
            w.note(&g, n)?;
            look(&w, &g, n, &mut seen);
        }
    }
    println!("a disk really full, or with 1 to 64 KB left: the records could be read {read} times and not {not_read}, it said {said:?} (the last one noted: {last}); with room again {seen}");
    std::fs::remove_dir_all(dir)?;
    Ok(())
}
