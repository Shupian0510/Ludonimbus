//! The power goes. What a program wrote is played again up to a random moment; what it had not flushed by then may be
//! on the disk or not: every 512 bytes for themselves, sizes and file names too. Then the next program looks.
//! Names: in the order they were changed, as file systems with a journal keep them, or any of them ("any").
use crate::world::{key, Way, World};
use crate::{copy, fresh, look, name, with_shim, Seen};
use anyhow::Result;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

struct Op {
    op: u8,
    a: String,
    b: String,
    off: i64,
    data: Vec<u8>,
}

fn read_log(path: &Path) -> Result<Vec<Op>> {
    let b = std::fs::read(path)?;
    let (mut i, mut out) = (0, Vec::new());
    while i < b.len() {
        let op = b[i];
        let la = u16::from_le_bytes(b[i + 1..i + 3].try_into()?) as usize;
        let lb = u16::from_le_bytes(b[i + 3..i + 5].try_into()?) as usize;
        let off = i64::from_le_bytes(b[i + 5..i + 13].try_into()?);
        let len = u32::from_le_bytes(b[i + 13..i + 17].try_into()?) as usize;
        i += 17;
        let a = String::from_utf8(b[i..i + la].to_vec())?;
        i += la;
        let bb = String::from_utf8(b[i..i + lb].to_vec())?;
        i += lb;
        let data = if op == b'w' || op == b'a' { b[i..i + len].to_vec() } else { Vec::new() };
        i += data.len();
        out.push(Op { op, a, b: bb, off, data });
    }
    Ok(out)
}

#[derive(Clone)]
enum Wait {
    Write(usize, usize, Vec<u8>),
    Size(usize, usize),
    Link(String, usize),
    Unlink(String),
    Rename(String, String, usize),
}

#[derive(Clone, Default)]
struct Disk {
    /// What is safely on the disk.
    names: BTreeMap<String, usize>,
    files: Vec<Vec<u8>>,
    /// What programs see now, by name.
    now: BTreeMap<String, usize>,
    wait: Vec<Wait>,
    acked: u64,
}

fn parent(p: &str) -> &str {
    p.rsplit_once('/').map_or("", |x| x.0)
}

impl Disk {
    fn of(dir: &Path) -> Result<Disk> {
        let mut d = Disk::default();
        fn walk(p: &Path, d: &mut Disk) -> Result<()> {
            for e in std::fs::read_dir(p)?.flatten() {
                if e.path().is_dir() {
                    walk(&e.path(), d)?;
                } else {
                    d.names.insert(e.path().to_string_lossy().into_owned(), d.files.len());
                    d.files.push(std::fs::read(e.path())?);
                }
            }
            Ok(())
        }
        walk(dir, &mut d)?;
        d.now = d.names.clone();
        Ok(d)
    }

    fn put(&mut self, w: &Wait, rng: Option<(&mut StdRng, f64)>) {
        match w {
            Wait::Write(i, off, data) => {
                let f = &mut self.files[*i];
                let mut keep = |a: usize, b: usize| {
                    if f.len() < off + b {
                        f.resize(off + b, 0);
                    }
                    f[off + a..off + b].copy_from_slice(&data[a..b]);
                };
                match rng {
                    None => keep(0, data.len()),
                    Some((r, p)) => {
                        // Pieces of the disk, not of the write.
                        let mut a = 0;
                        while a < data.len() {
                            let b = (((off + a) / 512 + 1) * 512 - off).min(data.len());
                            if r.gen_bool(p) {
                                keep(a, b);
                            }
                            a = b;
                        }
                    }
                }
            }
            Wait::Size(i, n) => self.files[*i].resize(*n, 0),
            Wait::Link(p, i) => {
                self.names.insert(p.clone(), *i);
            }
            Wait::Unlink(p) => {
                self.names.remove(p);
            }
            Wait::Rename(a, b, i) => {
                self.names.remove(a);
                self.names.insert(b.clone(), *i);
            }
        }
    }

    fn step(&mut self, o: &Op) {
        match o.op {
            b'c' => {
                self.files.push(Vec::new());
                let i = self.files.len() - 1;
                self.now.insert(o.a.clone(), i);
                self.wait.push(Wait::Link(o.a.clone(), i));
            }
            b't' => self.wait.push(Wait::Size(self.now[&o.a], 0)),
            b's' => self.wait.push(Wait::Size(self.now[&o.a], o.off as usize)),
            b'w' => {
                // Written through a name that was removed or replaced since: nobody sees it.
                if let Some(i) = self.now.get(&o.a) {
                    self.wait.push(Wait::Write(*i, o.off as usize, o.data.clone()));
                }
            }
            b'r' => {
                let i = self.now.remove(&o.a).unwrap();
                self.now.insert(o.b.clone(), i);
                self.wait.push(Wait::Rename(o.a.clone(), o.b.clone(), i));
            }
            b'u' => {
                self.now.remove(&o.a);
                self.wait.push(Wait::Unlink(o.a.clone()));
            }
            b'f' => {
                let file = self.now.get(&o.a).copied();
                let (go, stay): (Vec<Wait>, Vec<Wait>) = std::mem::take(&mut self.wait).into_iter().partition(|w| match (w, file) {
                    (Wait::Write(i, ..) | Wait::Size(i, _), Some(f)) => *i == f,
                    (Wait::Link(p, _) | Wait::Unlink(p) | Wait::Rename(_, p, _), None) => parent(p) == o.a,
                    _ => false,
                });
                self.wait = stay;
                for w in &go {
                    self.put(w, None);
                }
            }
            b'a' => {
                if let Some(n) = String::from_utf8_lossy(&o.data).lines().filter_map(|l| l.trim().parse().ok()).max() {
                    self.acked = n;
                }
            }
            _ => {}
        }
    }

    /// The power goes now.
    fn gone(mut self, rng: &mut StdRng, any: bool) -> Disk {
        let wait = std::mem::take(&mut self.wait);
        let p = [0.0, 0.1, 0.5, 0.9, 1.0][rng.gen_range(0..5)];
        let named = wait.iter().filter(|w| matches!(w, Wait::Link(..) | Wait::Unlink(_) | Wait::Rename(..))).count();
        let mut names = rng.gen_range(0..=named);
        for w in &wait {
            match w {
                Wait::Write(..) => self.put(w, Some((rng, p))),
                Wait::Size(..) => {
                    if rng.gen_bool(0.5) {
                        self.put(w, None);
                    }
                }
                _ => {
                    if if any { rng.gen_bool(0.5) } else { names > 0 } {
                        self.put(w, None);
                    }
                    names = names.saturating_sub(1);
                }
            }
        }
        self
    }

    fn write_out(&self) -> Result<()> {
        for (p, i) in &self.names {
            std::fs::write(p, &self.files[*i])?;
        }
        Ok(())
    }
}

fn empty(dir: &Path) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        if e.path().is_dir() {
            empty(&e.path());
        } else {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

pub fn power(way: Way, times: usize, n: usize) -> Result<()> {
    let dir = fresh("power");
    // The lock file's name can be on the disk and what it says not. Nobody else is running here, so don't wait for him.
    if std::env::var_os("LOCK_EMPTY").is_none() {
        std::env::set_var("LOCK_EMPTY", "5");
    }
    World::new(&dir, way).make(12)?;
    let g = key(5);
    assert!(Command::new(crate::me()).args(["run", &name(way), dir.to_str().unwrap(), &g, "3"]).output()?.status.success());
    let start = Disk::of(&dir)?;
    let log = std::env::temp_dir().join(format!("dbtrial-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&log);
    let o = with_shim(&name(way), &dir, &g, &["run", &times.to_string()], &[("IO_LOG", log.display().to_string())]);
    assert!(o.status.success() && !String::from_utf8_lossy(&o.stdout).contains("error"), "{o:?}");
    let ops = read_log(&log)?;
    let mut rng = StdRng::seed_from_u64(std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1));
    for any in [false, true] {
        let mut seen = Seen::default();
        // Moments in order, so that the way there is played once.
        let mut at: Vec<usize> = (0..n).map(|_| rng.gen_range(0..=ops.len())).collect();
        at.sort();
        let (mut d, mut i) = (start.clone(), 0);
        for c in at {
            while i < c {
                d.step(&ops[i]);
                i += 1;
            }
            empty(&dir);
            let left = d.clone().gone(&mut rng, any);
            left.write_out()?;
            look(&World::new(&dir, way), &g, d.acked.max(3), &mut seen);
        }
        println!("{:<16} the power goes in the middle of {times} operations ({} changes to files), names {}, {seen}", name(way), ops.len(), if any { "any of them" } else { "in order" });
    }
    let _ = std::fs::remove_file(&log);
    std::fs::remove_dir_all(dir)?;
    let _ = copy;
    Ok(())
}
