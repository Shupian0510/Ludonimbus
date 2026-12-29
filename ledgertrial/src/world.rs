//! What one operation writes, in two ways: today's three files, or the records of step 3a (`ledger`) and then today's files after them.
//! The operation is always the same: a new save version is made, and has to be noted.
use crate::lock::{hold, Held, No};
use crate::steps::{step, synced};
use crate::store::{Row, Store, Trouble};
use anyhow::{anyhow, Context, Result};
use serde_json::{json, Map, Value};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Way {
    Files,
    Ledger,
}

impl Way {
    pub fn parse(s: &str) -> Way {
        match s {
            "files" => Way::Files,
            "ledger" => Way::Ledger,
            _ => panic!("{s}: files or ledger"),
        }
    }
}

pub struct World {
    pub dir: PathBuf,
    pub way: Way,
}

fn wait_of(name: &str, else_ms: u64) -> std::time::Duration {
    std::time::Duration::from_millis(std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(else_ms))
}

/// Windows says "access denied" or "sharing violation" while another program replaces or scans the file: tried again, as
/// `util::retrying` does it.
fn retrying<T>(budget_ms: u64, mut op: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    let start = std::time::Instant::now();
    let mut wait = 5;
    loop {
        match op() {
            Err(e) if cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32 | 33)) && start.elapsed().as_millis() < budget_ms as u128 => {
                std::thread::sleep(std::time::Duration::from_millis(rand::Rng::gen_range(&mut rand::thread_rng(), wait / 2..=wait)));
                wait = (wait * 2).min(200);
            }
            r => return r,
        }
    }
}

pub fn read(path: &Path) -> std::io::Result<Vec<u8>> {
    retrying(2_000, || std::fs::read(path))
}

/// As `util::write_replacing` does it: a temporary file, flushed, renamed, the folder flushed.
pub fn replace(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension(format!("{:x}.lntmp", std::process::id()));
    let done = (|| {
        step(true)?;
        let mut f = File::create(&tmp)?;
        step(true)?;
        f.write_all(bytes)?;
        step(false)?;
        synced();
        f.sync_all()?;
        drop(f);
        step(false)?;
        retrying(5_000, || std::fs::rename(&tmp, path))
    })();
    if let Err(e) = done {
        let _ = std::fs::remove_file(&tmp);
        return Err(anyhow::Error::new(e).context(path.display().to_string()));
    }
    if let Ok(d) = File::open(path.parent().unwrap()) {
        synced();
        let _ = d.sync_all();
    }
    Ok(())
}

pub fn lock(path: &Path) -> Result<Held> {
    hold(path, wait_of("LOCK_WAIT", 10_000)).map_err(|e| match e {
        No::Busy => anyhow!("lock {}: held by another program", path.display()),
        No::Trouble(e) => anyhow::Error::new(e).context(format!("lock {}", path.display())),
    })
}

pub fn read_json(path: &Path) -> Result<Value> {
    serde_json::from_slice(&read(path).with_context(|| path.display().to_string())?).with_context(|| path.display().to_string())
}

/// An old file as the program reads it: one that is gone, empty or damaged says nothing (a damaged one is kept to look at).
pub fn old_file(path: &Path) -> Result<Value> {
    let empty = Ok(Value::Object(Map::new()));
    match read(path) {
        Ok(b) => match serde_json::from_slice::<Value>(&b) {
            Ok(v) if v.is_object() => Ok(v),
            _ => {
                std::fs::write(path.with_extension("json.broken"), b)?;
                empty
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => empty,
        Err(e) => Err(anyhow::Error::new(e).context(path.display().to_string())),
    }
}

/// The same for who doesn't hold the lock of that file. While another program replaces it, it may look as if it weren't
/// there (Windows): "gone" is only believed with the lock in hand, when nobody can be replacing it.
fn old_now(path: &Path) -> Result<Value> {
    let v = old_file(path)?;
    if !v.as_object().unwrap().is_empty() {
        return Ok(v);
    }
    let _held = lock(&path.with_extension("lock"))?;
    old_file(path)
}

/// Whether a name is the one looked for, without keeping it.
struct Named<'a>(&'a str);
impl<'de> serde::de::DeserializeSeed<'de> for Named<'_> {
    type Value = bool;
    fn deserialize<D: serde::Deserializer<'de>>(self, d: D) -> Result<bool, D::Error> {
        d.deserialize_str(self)
    }
}
impl serde::de::Visitor<'_> for Named<'_> {
    type Value = bool;
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a name")
    }
    fn visit_str<E>(self, s: &str) -> Result<bool, E> {
        Ok(s == self.0)
    }
}
/// What an old file says of one game. All the others are read through, not kept: so it is still noticed when the file is damaged.
struct Picked<'a>(&'a str);
impl<'de> serde::de::Visitor<'de> for Picked<'_> {
    type Value = Option<Value>;
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("the games")
    }
    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut m: A) -> Result<Self::Value, A::Error> {
        let mut out = None;
        while let Some(it_is) = m.next_key_seed(Named(self.0))? {
            if it_is {
                out = Some(m.next_value()?);
            } else {
                m.next_value::<serde::de::IgnoredAny>()?;
            }
        }
        Ok(out)
    }
}
fn pick(path: &Path, g: &str) -> Result<Option<Value>> {
    let b = read(path)?;
    let mut d = serde_json::Deserializer::from_slice(&b);
    let v = serde::Deserializer::deserialize_map(&mut d, Picked(g))?;
    d.end()?;
    Ok(v)
}

/// About as long as a record with thirty versions in it (design 2.2: 300 bytes each).
fn past(n: u64) -> Value {
    Value::Array((0..30).map(|i| json!({ "n": n.saturating_sub(i), "print": format!("{:064x}", n * 31 + i), "by": 3, "from": n.saturating_sub(i + 1), "came": "played", "at": "2026-12-24T04:00:00Z", "parts": { "saves": format!("{:064x}", n * 17 + i) }, "out": [] })).collect())
}

pub fn key(i: usize) -> String {
    format!("g{i:03}")
}

/// The old files of a game, as far as 1.1.1 knows them, and what this version adds: how often its record had been written.
#[derive(Clone, PartialEq, Debug)]
pub struct Old {
    /// None: the file is gone, empty or damaged, or knows nothing of the game. That says nothing about the game.
    pub last: Option<u64>,
    pub follows: Option<u64>,
    /// False: "at an older one of the cloud's versions, content unknown", so that 1.1.1 asks (design 3.3).
    pub sure: bool,
    /// Only this version writes it, 1.1.1 drops it with its next write of the file: who wrote last.
    pub rev: Option<u64>,
}

impl World {
    pub fn new(dir: &Path, way: Way) -> World {
        World { dir: dir.to_path_buf(), way }
    }
    pub fn store(&self) -> Store {
        assert!(self.way == Way::Ledger, "no records this way");
        Store::new(&self.dir)
    }
    pub fn state(&self) -> PathBuf {
        self.dir.join("state.json")
    }
    pub fn config(&self) -> PathBuf {
        self.dir.join("config.json")
    }
    fn waiting(&self, g: &str, n: u64) -> PathBuf {
        self.dir.join("pending").join(g).join(format!("{n}.json"))
    }

    pub fn make(&self, games: usize) -> Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let (mut s, mut c) = (Map::new(), Map::new());
        for i in 0..games {
            let g = key(i);
            std::fs::create_dir_all(self.dir.join("pending").join(&g))?;
            s.insert(g.clone(), json!({ "last": 0, "note": "x".repeat(900) }));
            c.insert(g.clone(), json!({ "follows": 0, "note": "y".repeat(900) }));
        }
        replace(&self.state(), Value::Object(s).to_string().as_bytes())?;
        replace(&self.config(), Value::Object(c).to_string().as_bytes())?;
        for i in 0..games {
            self.finish(&key(i))?;
        }
        Ok(())
    }

    pub fn old(&self, g: &str) -> Result<Old> {
        let (s, c) = (old_now(&self.state())?, old_now(&self.config())?);
        Ok(Old { last: s[g]["last"].as_u64(), follows: c[g]["follows"].as_u64(), sure: s[g]["unknown"].is_null(), rev: s[g]["ledger"].as_u64() })
    }

    /// The same, and only this game picked out of the two files. Damaged or gone: read again as above.
    pub fn old_picked(&self, g: &str) -> Result<Old> {
        let (Ok(Some(s)), Ok(Some(c))) = (pick(&self.state(), g), pick(&self.config(), g)) else { return self.old(g) };
        Ok(Old { last: s["last"].as_u64(), follows: c["follows"].as_u64(), sure: s["unknown"].is_null(), rev: s["ledger"].as_u64() })
    }

    /// What 1.1.1 does when it notes a version: it knows nothing of the records, and what it doesn't know in state.json
    /// is gone after that, for every game.
    pub fn by_old_program(&self, g: &str) -> Result<u64> {
        let mut s = old_file(&self.state())?;
        let n = self.queued(g)?.max(s[g]["last"].as_u64().unwrap_or(0)) + 1;
        replace(&self.waiting(g, n), json!({ "id": n, "by": "1.1.1" }).to_string().as_bytes())?;
        for (_, x) in s.as_object_mut().unwrap() {
            x.as_object_mut().unwrap().remove("ledger");
        }
        if s[g].is_null() {
            s[g] = json!({});
        }
        s[g]["last"] = n.into();
        s[g].as_object_mut().unwrap().remove("unknown"); // it asked, or the user played on
        replace(&self.state(), s.to_string().as_bytes())?;
        let mut c = old_file(&self.config())?;
        if c[g].is_null() {
            c[g] = json!({});
        }
        c[g]["follows"] = n.into();
        replace(&self.config(), c.to_string().as_bytes())?;
        Ok(n)
    }

    fn write_old(&self, g: &str, n: u64, sure: bool, rev: Option<u64>) -> Result<()> {
        for (path, l, field) in [(self.state(), "state.lock", "last"), (self.config(), "config.lock", "follows")] {
            let _held = lock(&self.dir.join(l))?;
            let mut v = old_file(&path)?;
            let was = v[g].clone();
            if was.is_null() {
                v[g] = json!({});
            }
            v[g][field] = n.into();
            if let (Some(r), "last") = (rev, field) {
                v[g]["ledger"] = r.into();
                if sure {
                    v[g].as_object_mut().unwrap().remove("unknown");
                } else {
                    v[g]["unknown"] = true.into();
                }
            }
            // The line of a game rarely changes: then settings are left alone, as today.
            if v[g] != was {
                replace(&path, v.to_string().as_bytes())?;
            }
        }
        Ok(())
    }

    /// Whether the record is sure of what the saves here are. While they are being replaced, while a place is missing, and
    /// when nobody saw where they came from, it isn't, and the old files say so too.
    pub fn sure(rec: &Value) -> bool {
        rec["unsure"] != true && rec["gone"] != true && rec["doing"]["swap"].is_null()
    }

    /// Something that only the record knows: a place is missing, saves are about to be replaced. The old files first
    /// follow, then it goes on.
    pub fn tell(&self, g: &str, f: impl FnOnce(&mut Value)) -> Result<()> {
        let Row { rev, record: mut rec } = self.record(g)?.ok_or_else(|| anyhow!("no record of {g}"))?;
        let n = rec["last"].as_u64().unwrap();
        f(&mut rec);
        let sure = Self::sure(&rec);
        let rev = self.set(g, Some(rev), &rec)?;
        self.write_old(g, n, sure, Some(rev))
    }

    fn record(&self, g: &str) -> Result<Option<Row>> {
        self.store().read(g).map_err(said)
    }

    /// `was`: the number of the row it was made from. Says the new one.
    fn set(&self, g: &str, was: Option<u64>, record: &Value) -> Result<u64> {
        self.store().write(g, was, 0, record).map_err(said)
    }

    pub fn queued(&self, g: &str) -> Result<u64> {
        let mut top = 0;
        for e in std::fs::read_dir(self.dir.join("pending").join(g))? {
            let p = e?.path();
            if p.extension().is_some_and(|x| x == "json") {
                top = top.max(p.file_stem().unwrap().to_string_lossy().parse()?);
            }
        }
        Ok(top)
    }

    /// All of it is in the cloud: nothing waits any more.
    pub fn empty_queue(&self, g: &str) -> Result<()> {
        for e in std::fs::read_dir(self.dir.join("pending").join(g))? {
            std::fs::remove_file(e?.path())?;
        }
        Ok(())
    }

    /// The lock of the game is held by the caller. Whatever was left halfway is put right first. Says what it did.
    pub fn finish(&self, g: &str) -> Result<&'static str> {
        if self.way == Way::Files {
            return Ok("nothing");
        }
        let mut did = "nothing";
        let old = self.old(g)?;
        let row = match self.record(g)? {
            // The old files know of a later one than this: it is from an older copy of the database. Only this record is made
            // anew, no other one is touched: a write gives a record a number of today, and one that is out of date would
            // look as if it were the latest (the first form of this wrote "its place may have been missing" into all).
            Some(r) if old.rev.is_none_or(|x| r.rev >= x) => r,
            lost => {
                // The first time, or lost. The old file says which: `ledger` is only there when this version wrote last.
                let unsure = old.rev.is_some() || !old.sure || old.last.is_none() || lost.is_some();
                let last = old.last.or(old.follows).unwrap_or(0).max(self.queued(g)?);
                let rec = json!({ "last": last, "waits": null, "doing": null, "unsure": unsure, "here": past(last), "mirror": { "was": last, "to": null } });
                // Goes on counting from the higher one, or the old files would still know of a later one.
                let rev = self.store().write(g, lost.map(|r| r.rev), old.rev.unwrap_or(0), &rec).map_err(said)?;
                // From now on the old files say that there is a record.
                self.write_old(g, last, !unsure, Some(rev))?;
                return Ok(if unsure { "rebuilt" } else { "taken over" });
            }
        };
        let Row { mut rev, record: mut rec } = row;
        if let Some(n) = rec["doing"]["store"].as_u64() {
            if self.waiting(g, n).is_file() {
                rec["last"] = n.into();
                rec["waits"] = n.into();
                rec["here"] = past(n);
                rec["mirror"]["to"] = n.into();
            }
            rec["doing"] = Value::Null;
            rev = self.set(g, Some(rev), &rec)?;
            did = "halfway, put right";
        }
        // One in the queue that the record doesn't know: 1.1.1 put it there, or the record is from before it.
        let top = self.queued(g)?;
        if top > rec["last"].as_u64().unwrap() {
            rec["last"] = top.into();
            rec["waits"] = top.into();
            rec["here"] = past(top);
            rec["mirror"]["to"] = top.into();
            if old.rev.is_none() && !old.sure {
                rec["unsure"] = true.into();
            }
            let sure = Self::sure(&rec);
            let rev = self.set(g, Some(rev), &rec)?;
            self.write_old(g, top, sure, Some(rev))?;
            return Ok("one more in the queue, taken in");
        }
        let (was, to) = (rec["mirror"]["was"].as_u64(), rec["mirror"]["to"].as_u64());
        let want = to.or(was).unwrap();
        let sure = Self::sure(&rec);
        if old.last == Some(want) && old.follows == Some(want) && old.sure == sure && old.rev.is_some() {
            return Ok(did);
        }
        // Without the number only 1.1.1 can have written it, and only what is neither the old nor the new state is its.
        // It never goes back to one the record has had before: then an older state.json was put back first, and that
        // doesn't tell what is here.
        let back = old.rev.is_none() && old.last.is_some_and(|x| x < rec["last"].as_u64().unwrap() && Some(x) != was);
        if old.rev.is_none() && !back && old.last.is_some_and(|x| Some(x) != was && Some(x) != to) {
            let n = old.last.unwrap();
            if !old.sure {
                rec["unsure"] = true.into();
            }
            rec["last"] = n.into();
            rec["waits"] = n.into();
            rec["here"] = past(n);
            rec["mirror"] = json!({ "was": n, "to": null });
            let sure = Self::sure(&rec);
            let rev = self.set(g, Some(rev), &rec)?;
            self.write_old(g, n, sure, Some(rev))?;
            return Ok("1.1.1 was here, taken in");
        }
        // The doubt in the old file outlives the number, which 1.1.1 drops: then the record is from an older copy.
        if old.rev.is_none() && old.last.is_some() && (!old.sure || back) && sure {
            rec["unsure"] = true.into();
            let rev = self.set(g, Some(rev), &rec)?;
            self.write_old(g, want, false, Some(rev))?;
            return Ok("in doubt, as the old file says");
        }
        // In every other case the record is right: a write was cut off, or an older file was put back, or it is gone.
        self.write_old(g, want, sure, Some(rev))?;
        Ok(if did == "nothing" { "old files behind, put right" } else { did })
    }

    /// A new version `n` of game `g`: it waits in the queue, and is noted.
    pub fn note(&self, g: &str, n: u64) -> Result<()> {
        let version = json!({ "id": n, "files": "z".repeat(4000) }).to_string();
        if self.way == Way::Files {
            replace(&self.waiting(g, n), version.as_bytes())?;
            return self.write_old(g, n, true, None);
        }
        let Row { rev, record: mut rec } = self.record(g)?.ok_or_else(|| anyhow!("no record of {g}"))?;
        // The old files are as they were to be: that is noted along, not with a write of its own.
        if let Some(to) = rec["mirror"]["to"].as_u64() {
            rec["mirror"] = json!({ "was": to, "to": null });
        }
        rec["doing"] = json!({ "store": n });
        let rev = self.set(g, Some(rev), &rec)?;
        replace(&self.waiting(g, n), version.as_bytes())?;
        rec["doing"] = Value::Null;
        rec["last"] = n.into();
        rec["waits"] = n.into();
        rec["here"] = past(n);
        rec["mirror"]["to"] = n.into();
        let sure = Self::sure(&rec);
        let rev = self.set(g, Some(rev), &rec)?;
        self.write_old(g, n, sure, Some(rev))
    }

    /// What the places say now: the queue, the record, state.json, config.json.
    pub fn says(&self, g: &str) -> Result<Vec<u64>> {
        self.say(g, self.old(g)?)
    }
    pub fn says_picked(&self, g: &str) -> Result<Vec<u64>> {
        self.say(g, self.old_picked(g)?)
    }
    fn say(&self, g: &str, old: Old) -> Result<Vec<u64>> {
        let none = || anyhow!("the old files say nothing of {g}");
        let mut v = vec![self.queued(g)?];
        if self.way != Way::Files {
            v.push(self.record(g)?.ok_or_else(|| anyhow!("no record of {g}"))?.record["last"].as_u64().unwrap());
        }
        v.extend([old.last.ok_or_else(none)?, old.follows.ok_or_else(none)?]);
        Ok(v)
    }
}

pub fn said(t: Trouble) -> anyhow::Error {
    anyhow!("{t:?}")
}
