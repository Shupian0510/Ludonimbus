//! The database or the old files are damaged, lost or put back as they were earlier, in every way that comes to mind.
//! For each game after that: its record as it was, or rebuilt from the old files and marked as unsure (asks once).
//! Never: a wrong one taken for right.
use crate::store::{Mode, Row, Trouble};
use crate::world::{key, lock, old_file, said, Way, World};
use crate::{copy, fresh};
use anyhow::Result;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use std::collections::BTreeMap;

/// What mending does: nothing unless the content is damaged. Only one program at a time, and it looks again first.
pub fn mend(w: &World) -> Result<&'static str> {
    let s = w.store();
    match s.check() {
        Err(Trouble::Broken(_)) => {}
        Ok(()) => return Ok("whole"),
        Err(t) => return Err(said(t)),
    }
    let _held = lock(&w.dir.join("sync.db.mend"))?;
    match s.check() {
        Err(Trouble::Broken(_)) => {}
        Ok(()) => return Ok("mended by another program"),
        Err(t) => return Err(said(t)),
    }
    let state = old_file(&w.state())?;
    let keys: Vec<String> = state.as_object().unwrap().keys().cloned().collect();
    // One that is older than what the old files say was written since is no use.
    let rows: Vec<(String, Row)> = s.salvage(&keys).into_iter().filter(|(k, r)| state[k]["ledger"].as_u64().is_none_or(|n| r.rev >= n)).collect();
    // Kept to look at. No connection is open in this program: closing a second one would drop its locks.
    std::fs::copy(&s.path, s.path.with_extension("db.broken"))?;
    s.replace(&rows).map_err(said)?;
    s.check().map_err(said)?;
    Ok("mended")
}

/// The files at one moment, and what was true then.
struct Then {
    db: Vec<u8>,
    state: Vec<u8>,
    config: Vec<u8>,
    truth: BTreeMap<String, Row>,
}

fn now(w: &World) -> Result<Then> {
    let truth = w.store().all().map_err(said)?.into_iter().map(|(k, r)| (k, r.unwrap())).collect();
    Ok(Then { db: std::fs::read(w.store().path)?, state: std::fs::read(w.state())?, config: std::fs::read(w.config())?, truth })
}

type Break = fn(&mut StdRng, &[u8], &[u8]) -> Option<Vec<u8>>;
fn page(r: &mut StdRng, n: usize) -> usize {
    r.gen_range(0..n) * 4096
}
const DB: &[(&str, bool, Break)] = &[
    ("one bit flipped", true, |r, g, _| { let mut b = g.to_vec(); let i = r.gen_range(0..b.len()); b[i] ^= 1 << r.gen_range(0..8); Some(b) }),
    ("a piece of 512 bytes empty", true, |r, g, _| { let mut b = g.to_vec(); let i = r.gen_range(0..b.len() / 512) * 512; b[i..i + 512].fill(0); Some(b) }),
    ("a page empty", true, |r, g, _| { let mut b = g.to_vec(); let i = page(r, g.len() / 4096); b[i..i + 4096].fill(0); Some(b) }),
    ("a page of other bytes", true, |r, g, _| { let mut b = g.to_vec(); let i = page(r, g.len() / 4096); r.fill(&mut b[i..i + 4096]); Some(b) }),
    ("ten pages of other bytes", true, |r, g, _| { let mut b = g.to_vec(); for _ in 0..10 { let i = page(r, g.len() / 4096); r.fill(&mut b[i..i + 4096]); } Some(b) }),
    ("two pages changed places", true, |r, g, _| { let mut b = g.to_vec(); let (i, j) = (page(r, g.len() / 4096), page(r, g.len() / 4096)); b[i..i + 4096].copy_from_slice(&g[j..j + 4096]); b[j..j + 4096].copy_from_slice(&g[i..i + 4096]); Some(b) }),
    ("a page as it was before", true, |r, g, o| { let mut b = g.to_vec(); let i = page(r, g.len().min(o.len()) / 4096); b[i..i + 4096].copy_from_slice(&o[i..i + 4096]); Some(b) }),
    ("the first page of other bytes", true, |r, g, _| { let mut b = g.to_vec(); r.fill(&mut b[..4096]); Some(b) }),
    ("cut off", true, |r, g, _| Some(g[..r.gen_range(1..g.len())].to_vec())),
    ("all other bytes", true, |r, g, _| { let mut b = g.to_vec(); r.fill(&mut b[..]); Some(b) }),
    ("a text in its place", false, |_, _, _| Some(b"{ \"not\": \"a database\" }".repeat(40))),
    ("empty", false, |_, _, _| Some(Vec::new())),
    ("gone", false, |_, _, _| None),
];
const OLD: &[(&str, bool, Break)] = &[
    ("as it was before", false, |_, _, o| Some(o.to_vec())),
    ("gone", false, |_, _, _| None),
    ("empty", false, |_, _, _| Some(Vec::new())),
    ("cut off", true, |r, g, _| Some(g[..r.gen_range(1..g.len() - 1)].to_vec())),
    ("other bytes in it", true, |r, g, _| { let mut b = g.to_vec(); let i = r.gen_range(0..b.len() - 600); r.fill(&mut b[i..i + 512]); Some(b) }),
];

pub fn damage(games: usize, times: usize) -> Result<()> {
    let start = fresh("start");
    let w = World::new(&start, Way::Db(Mode::Truncate));
    w.make(games)?;
    let mut rng = StdRng::seed_from_u64(7);
    // Every other game has its versions sent at once: nothing in the queue tells of them.
    let sent = |i: usize| i % 2 == 1;
    let mut play = |w: &World, n: usize| -> Result<()> {
        for _ in 0..n {
            let i = rng.gen_range(0..games);
            let g = key(i);
            let n = w.says(&g)?[1] + 1;
            w.note(&g, n)?;
            if sent(i) {
                w.empty_queue(&g)?;
            }
        }
        Ok(())
    };
    play(&w, games)?;
    let t1 = now(&w)?;
    play(&w, games / 2)?;
    // What only the record knows: a place seen missing.
    for i in 0..games / 6 {
        w.tell(&key(i * 6), |r| r["gone"] = true.into())?;
    }
    let t2 = now(&w)?;
    play(&w, games / 2)?;
    for i in 0..games / 6 {
        w.tell(&key(i * 6 + 3), |r| r["gone"] = true.into())?;
    }
    let t3 = now(&w)?;
    println!("{games} games, {} KB, {} pages", t3.db.len() / 1024, t3.db.len() / 4096);
    let dir = fresh("damage");
    let mut bad = 0;
    // What is put where: the database, state.json, config.json; games 1.1.1 notes a version of, before or after that.
    // `cloud`: the files don't show it, only the cloud does (design 2.2, #389), so "as of an earlier time" is all there is.
    let mut case = |what: String, n: usize, cloud: bool, tell: &dyn Fn(&mut StdRng) -> [Option<Vec<u8>>; 3], before: &[usize], after: &[usize]| -> Result<()> {
        let (mut noticed, mut kept, mut look, mut as_new, mut rebuilt, mut then, mut wrong, mut failed) = (0, 0, 0, 0, 0, 0, 0, 0);
        for _ in 0..n {
            copy(&start, &dir);
            let w = World::new(&dir, Way::Db(Mode::Truncate));
            let mut last: BTreeMap<String, u64> = t3.truth.iter().map(|(k, r)| (k.clone(), r.record["last"].as_u64().unwrap())).collect();
            let mut by_old = |g: &[usize]| -> Result<()> {
                for i in g {
                    let n = w.by_old_program(&key(*i))?;
                    last.insert(key(*i), n);
                    if sent(*i) {
                        w.empty_queue(&key(*i))?;
                    }
                }
                Ok(())
            };
            by_old(before)?;
            let mut r = StdRng::seed_from_u64(rng.gen());
            for (p, b) in [w.store().path, w.state(), w.config()].iter().zip(tell(&mut r)) {
                match b {
                    Some(b) if b == b"-gone-" => std::fs::remove_file(p)?,
                    Some(b) => std::fs::write(p, b)?,
                    None => {}
                }
            }
            by_old(after)?;
            match mend(&w) {
                Ok("mended") => noticed += 1,
                Ok(_) => {}
                Err(e) => {
                    failed += 1;
                    eprintln!("{what}: {e:#}");
                    continue;
                }
            }
            for k in last.keys() {
                w.finish(k)?;
            }
            for (i, (k, n)) in last.iter().enumerate() {
                let t = &t3.truth[k].record;
                let rec = w.store().read(k).map_err(said)?.map(|r| (r.rev, r.record));
                let Some((rev, r)) = rec else {
                    wrong += 1;
                    continue;
                };
                let old = w.old(k)?;
                let here = r["last"].as_u64();
                let agrees = old.last == here && old.follows == here && old.sure == World::sure(&r) && old.rev.is_some_and(|x| x <= rev) && w.queued(k)? <= here.unwrap();
                let by_old = before.contains(&i) || after.contains(&i);
                // 1.1.1 asks when it can't tell, or the user played on: after that it is certain again.
                let gone = t["gone"] == true && !by_old;
                let unsure = r["unsure"] == true;
                if !agrees {
                    wrong += 1;
                    eprintln!("{what}: {k} is {}, unsure {}, gone {}, mirror {}, rev {rev}, the old files {old:?}, in the queue {}, and should be {n}, gone {gone}", r["last"], r["unsure"], r["gone"], r["mirror"], w.queued(k)?);
                } else if unsure {
                    rebuilt += 1;
                } else if here != Some(*n) || (gone && r["gone"] != true) {
                    if cloud { then += 1 } else { wrong += 1; eprintln!("{what}: {k} is {}, unsure {}, gone {}, mirror {}, and should be {n}, gone {gone}", r["last"], r["unsure"], r["gone"], r["mirror"]); }
                } else if r["gone"] == true && !gone {
                    look += 1;
                } else if r["here"] == t["here"] && r["waits"] == t["waits"] {
                    kept += 1;
                } else {
                    as_new += 1;
                }
            }
        }
        bad += failed + wrong;
        let mut line = format!("{what:<58} {n:>4} times: noticed {noticed:>4}");
        for (s, x) in [("as they were", kept), ("the same, but its place looked at again", look), ("taken over from the old files, sure", as_new), ("from the old files, unsure", rebuilt), ("as of an earlier time, only the cloud can tell", then), ("WRONG AND SURE", wrong)] {
            if x > 0 {
                line += &format!(", {s} {:.1}%", 100.0 * x as f64 / (n * games) as f64);
            }
        }
        if failed > 0 {
            line += &format!(", COULDN'T BE MENDED {failed}");
        }
        println!("{line}");
        Ok(())
    };
    let gone = || Some(b"-gone-".to_vec());
    for (what, many, f) in DB {
        case(format!("database: {what}"), if *many { times } else { 3 }, false, &|r| [f(r, &t3.db, &t1.db).or_else(gone), None, None], &[], &[])?;
    }
    case("database: an older one".into(), 1, false, &|_| [Some(t1.db.clone()), None, None], &[], &[])?;
    for (what, many, f) in OLD {
        let n = if *many { times } else { 1 };
        case(format!("state.json: {what}"), n, false, &|r| [None, f(r, &t3.state, &t1.state).or_else(gone), None], &[], &[])?;
        case(format!("config.json: {what}"), n, false, &|r| [None, None, f(r, &t3.config, &t1.config).or_else(gone)], &[], &[])?;
        case(format!("both old files: {what}"), n, false, &|r| [None, f(r, &t3.state, &t1.state).or_else(gone), f(r, &t3.config, &t1.config).or_else(gone)], &[], &[])?;
        case(format!("no database, state.json: {what}"), n, false, &|r| [gone(), f(r, &t3.state, &t1.state).or_else(gone), None], &[], &[])?;
        case(format!("an older database, state.json: {what}"), n, true, &|r| [Some(t2.db.clone()), f(r, &t3.state, &t1.state).or_else(gone), None], &[], &[])?;
    }
    case("older ones, the database before state.json".into(), 1, true, &|_| [Some(t1.db.clone()), Some(t2.state.clone()), Some(t2.config.clone())], &[], &[])?;
    case("older ones, state.json before the database".into(), 1, true, &|_| [Some(t2.db.clone()), Some(t1.state.clone()), Some(t1.config.clone())], &[], &[])?;
    case("all as it was before, but the queue".into(), 1, true, &|_| [Some(t1.db.clone()), Some(t1.state.clone()), Some(t1.config.clone())], &[], &[])?;
    let some: Vec<usize> = (0..games / 4).map(|i| i * 4 + i % 4).collect();
    case("1.1.1 was here".into(), 1, false, &|_| [None, None, None], &some, &[])?;
    case("1.1.1 was here, no database".into(), 1, false, &|_| [gone(), None, None], &some, &[])?;
    case("1.1.1 was here, an older database".into(), 1, false, &|_| [Some(t1.db.clone()), None, None], &some, &[])?;
    case("1.1.1 was here, state.json gone".into(), 1, true, &|_| [None, gone(), None], &some, &[])?;
    case("1.1.1 was here, an older state.json".into(), 1, true, &|_| [None, Some(t1.state.clone()), None], &some, &[])?;
    case("no database, then 1.1.1 was here".into(), 1, false, &|_| [gone(), None, None], &[], &some)?;
    case("an older database, then 1.1.1 was here".into(), 1, false, &|_| [Some(t1.db.clone()), None, None], &[], &some)?;
    case("an older state.json, then 1.1.1 was here".into(), 1, true, &|_| [None, Some(t1.state.clone()), None], &[], &some)?;
    case("state.json gone, then 1.1.1 was here".into(), 1, true, &|_| [None, gone(), None], &[], &some)?;
    for (what, _, f) in DB.iter().filter(|x| x.1) {
        case(format!("1.1.1 was here, database: {what}"), times.min(20), false, &|r| [f(r, &t3.db, &t1.db).or_else(gone), None, None], &some, &[])?;
    }
    drop(case);
    bad += journal(&start, &dir, t3.truth.keys().next().unwrap())?;
    println!("wrong or failed: {bad}");
    std::fs::remove_dir_all(start)?;
    std::fs::remove_dir_all(dir)?;
    Ok(())
}

/// Ended before each change to a file while a version is noted; then the journal, which would have put it right, is gone
/// or damaged. What is left is half of the old and half of the new.
fn journal(start: &std::path::Path, dir: &std::path::Path, g: &str) -> Result<usize> {
    let mut bad = 0;
    let mut rng = StdRng::seed_from_u64(11);
    for what in ["gone", "of other bytes in one place", "cut off"] {
        let (mut times, mut left, mut noticed, mut rebuilt, mut wrong, mut failed) = (0, 0, 0, 0, 0, 0);
        for k in 1.. {
            copy(start, dir);
            let w = World::new(dir, Way::Db(Mode::Truncate));
            let truth: BTreeMap<String, Row> = now(&w)?.truth;
            let o = crate::with_fault("db-truncate", dir, g, &["once"], "end", k).output()?;
            if o.status.success() {
                break;
            }
            times += 1;
            let j = w.store().path.with_extension("db-journal");
            let b = std::fs::read(&j).unwrap_or_default();
            left += usize::from(!b.is_empty());
            match what {
                "gone" => {
                    let _ = std::fs::remove_file(&j);
                }
                "cut off" if b.len() > 1 => std::fs::write(&j, &b[..rng.gen_range(1..b.len())])?,
                _ if b.len() > 64 => {
                    let mut b = b;
                    let i = rng.gen_range(0..b.len() - 32);
                    rng.fill(&mut b[i..i + 32]);
                    std::fs::write(&j, b)?;
                }
                _ => {}
            }
            match mend(&w) {
                Ok("mended") => noticed += 1,
                Ok(_) => {}
                Err(e) => {
                    failed += 1;
                    eprintln!("journal {what}, {k}: {e:#}");
                    continue;
                }
            }
            for (key, t) in &truth {
                let did = w.finish(key)?;
                rebuilt += usize::from(did == "rebuilt");
                let r = w.store().read(key).map_err(said)?.unwrap().record;
                let (a, b) = (t.record["last"].as_u64().unwrap(), r["last"].as_u64().unwrap());
                let same = r["last"] == t.record["last"] && r["here"] == t.record["here"] && r["gone"] == t.record["gone"];
                // The one that was being noted is there or not; whatever is said to be sure has to be so.
                let fine = same || r["unsure"] == true || (key == g && b == a + 1 && w.queued(key)? == b);
                if !fine {
                    wrong += 1;
                    eprintln!("journal {what}, {k}: {key} was {a}, is {b}, {did}");
                }
            }
        }
        println!("ended before each change, then the journal is {what}: {times} times, there was one to spoil {left} times, noticed {noticed}, records rebuilt {rebuilt}, wrong and sure {wrong}, couldn't be mended {failed}");
        bad += wrong + failed;
    }
    Ok(bad)
}
