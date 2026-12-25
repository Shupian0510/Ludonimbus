//! What the lock file of the records costs, step by step and as a whole, in the ways it could be written.
//!   locktime [folder] [times]         every way as a whole, nothing done while the lock is held
//!   locktime wait [folder] [times]    each step by itself, with the lock held for a while: which step waits, and for how long
//! The folder is where the files are made for the time of the run: one on the drive that the program's data is on. Nothing else is touched.
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const ME: &[u8] = br#"{"pid":12345,"started":133795000000000000,"long":true,"token":"0123456789abcdef","guarded":true,"computer":"DESKTOP-ABCDEFG"}"#;

struct Dir(PathBuf);
impl Dir {
    fn at(&self, n: &str) -> PathBuf {
        self.0.join(n)
    }
}

/// The lock of the system on the file beside it: opened and locked, as every way does it first.
fn guard(d: &Dir) -> File {
    let f = OpenOptions::new().write(true).create(true).truncate(false).open(d.at("sync.lock.guard")).unwrap();
    // Whether the system knows this kind of lock at all is asked once per opening.
    f.try_lock_shared().unwrap();
    let _ = f.unlock();
    f.try_lock().unwrap();
    f
}
fn let_go(f: File) {
    let _ = f.unlock();
}
fn not_there(p: &Path) {
    assert!(File::open(p).is_err());
}
fn read(p: &Path) {
    let mut f = File::open(p).unwrap();
    let _ = f.metadata().unwrap().modified().unwrap();
    let mut v = Vec::new();
    f.read_to_end(&mut v).unwrap();
    assert_eq!(v, ME);
}
fn new(p: &Path) -> File {
    // Right after the last one with this name went away it may be refused for a moment.
    let from = Instant::now();
    let mut f = loop {
        match OpenOptions::new().write(true).create_new(true).open(p) {
            Ok(f) => break f,
            Err(e) if from.elapsed() > Duration::from_secs(2) => panic!("{e}"),
            Err(_) => REFUSED.with(|n| n.set(n.get() + 1)),
        }
    };
    f.write_all(ME).unwrap();
    f
}
thread_local!(static REFUSED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) });

/// The own file, opened so that nobody else can remove it while it is open.
#[cfg(windows)]
fn mine(p: &Path) -> File {
    use std::os::windows::fs::OpenOptionsExt;
    let from = Instant::now();
    let mut f = loop {
        match OpenOptions::new().access_mode(0x4000_0000 | 0x0001_0000).write(true).create_new(true).share_mode(1 | 2).open(p) {
            Ok(f) => break f,
            Err(e) if from.elapsed() > Duration::from_secs(2) => panic!("{e}"),
            Err(_) => REFUSED.with(|n| n.set(n.get() + 1)),
        }
    };
    f.write_all(ME).unwrap();
    f
}
#[cfg(not(windows))]
fn mine(p: &Path) -> File {
    new(p)
}
/// Removes it through the open handle, without opening it once more.
#[cfg(windows)]
fn by_handle(f: File, p: &Path) {
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    extern "system" {
        fn SetFileInformationByHandle(h: *mut std::ffi::c_void, class: i32, info: *const std::ffi::c_void, size: u32) -> i32;
    }
    unsafe {
        // FileDispositionInfoEx: remove, and the name goes away at once. Where the drive doesn't know that: FileDispositionInfo.
        let flags: u32 = 1 | 2;
        if SetFileInformationByHandle(f.as_raw_handle() as _, 21, &flags as *const u32 as _, 4) == 0 {
            let yes: u8 = 1;
            assert!(SetFileInformationByHandle(f.as_raw_handle() as _, 4, &yes as *const u8 as _, 1) != 0, "{}", std::io::Error::last_os_error());
        }
    }
    drop(f);
    let _ = p;
}
#[cfg(not(windows))]
fn by_handle(f: File, p: &Path) {
    std::fs::remove_file(p).unwrap();
    drop(f);
}

fn main() {
    let mut a: Vec<String> = std::env::args().skip(1).collect();
    let steps = a.first().is_some_and(|w| w == "wait");
    if steps {
        a.remove(0);
    }
    let base = PathBuf::from(a.first().cloned().unwrap_or_else(|| ".".into()));
    let times: usize = a.get(1).and_then(|n| n.parse().ok()).unwrap_or(if steps { 200 } else { 1000 });
    let d = Dir(base.join(format!("locktime-{}", std::process::id())));
    std::fs::create_dir_all(&d.0).unwrap();
    if steps {
        wait(&d, times);
    } else {
        whole(&d, times);
    }
    std::fs::remove_dir_all(&d.0).unwrap();
}

/// How a way does the steps between taking the lock and letting go of it.
#[derive(Clone, Copy, PartialEq)]
enum How {
    /// Closed once it is written; read again by its name when done; removed by its name.
    ClosedRead,
    /// Closed once it is written; removed by its name.
    Closed,
    /// Stays open; read again by its name when done; removed by its name.
    OpenRead,
    /// Stays open, and nobody else can remove it; closed, then removed by its name.
    Kept,
    /// The same, removed through the handle.
    KeptHandle,
    /// Written into one that stays, and closed.
    Same,
    /// Only the lock of the system.
    GuardOnly,
}

/// The lock is held for `gap` in which nothing is done with these files: as long as the database is used in the product.
fn wait(d: &Dir, times: usize) {
    let ways = [
        ("closed after writing, read again, removed", How::ClosedRead),
        ("closed after writing, removed", How::Closed),
        ("stays open, read again, removed", How::OpenRead),
        ("stays open, closed, removed", How::Kept),
        ("stays open, removed through the handle", How::KeptHandle),
        ("written into one that stays", How::Same),
        ("no lock file, only the lock of the system", How::GuardOnly),
    ];
    let gaps = [0.0, 0.25, 0.5, 1.0, 2.0, 3.0, 5.0, 10.0];
    let steps = ["guard", "make", "close", "look", "remove", "let go"];
    println!("{times} times each, by turns; microseconds, half of them are under. Everything but the time that the lock is held for.");
    println!("{:<44} {:>6} {:>8} {:>8} | {}", "", "held", "all of", "9 of 10", steps.map(|s| format!("{s:>7}")).join(" "));
    println!("{:<44} {:>6} {:>8} {:>8} |", "", "ms", "it", "under");
    let mut took = vec![vec![Vec::new(); gaps.len()]; ways.len()];
    let kept = d.at("sync.lock.now");
    std::fs::write(&kept, ME).unwrap();
    for round in 0..times + 5 {
        for (g, gap) in gaps.iter().enumerate() {
            for (w, (_, how)) in ways.iter().enumerate() {
                let one = d.at("sync.lock");
                let mut at = [0.0; 6];
                let mut t = Instant::now();
                let mut lap = |i: usize| {
                    at[i] += t.elapsed().as_secs_f64() * 1e6;
                    t = Instant::now();
                };
                let held = guard(d);
                lap(0);
                let mut own = match how {
                    How::ClosedRead | How::Closed | How::OpenRead => Some(new(&one)),
                    How::Kept | How::KeptHandle => Some(mine(&one)),
                    How::Same => {
                        let mut f = OpenOptions::new().write(true).open(&kept).unwrap();
                        f.write_all(ME).unwrap();
                        Some(f)
                    }
                    How::GuardOnly => None,
                };
                lap(1);
                if matches!(how, How::ClosedRead | How::Closed | How::Same) {
                    own = None;
                }
                lap(2);
                let until = Instant::now() + Duration::from_secs_f64(gap / 1000.0);
                while Instant::now() < until {
                    std::hint::spin_loop();
                }
                t = Instant::now();
                let mut lap = |i: usize| {
                    at[i] += t.elapsed().as_secs_f64() * 1e6;
                    t = Instant::now();
                };
                if matches!(how, How::ClosedRead | How::OpenRead) {
                    read(&one);
                }
                lap(3);
                match how {
                    How::ClosedRead | How::Closed => std::fs::remove_file(&one).unwrap(),
                    How::OpenRead => {
                        std::fs::remove_file(&one).unwrap();
                        drop(own);
                    }
                    How::Kept => {
                        drop(own);
                        std::fs::remove_file(&one).unwrap();
                    }
                    How::KeptHandle => by_handle(own.unwrap(), &one),
                    How::Same | How::GuardOnly => {}
                }
                lap(4);
                let_go(held);
                lap(5);
                if round >= 5 {
                    took[w][g].push(at);
                }
                // What is still going on because of this one doesn't count for the next.
                std::thread::sleep(Duration::from_millis(4));
            }
        }
    }
    let mid = |mut v: Vec<f64>, part: usize| {
        v.sort_by(f64::total_cmp);
        v[v.len() * part / 10]
    };
    for (w, (name, _)) in ways.iter().enumerate() {
        for (g, gap) in gaps.iter().enumerate() {
            let v = &took[w][g];
            let all: Vec<f64> = v.iter().map(|x| x.iter().sum()).collect();
            let each: Vec<String> = (0..6).map(|i| format!("{:>7.0}", mid(v.iter().map(|x| x[i]).collect(), 5))).collect();
            println!("{:<44} {:>6} {:>8.0} {:>8.0} | {}", if g == 0 { name } else { "" }, gap, mid(all.clone(), 5), mid(all, 9), each.join(" "));
        }
    }
    println!("refused for a moment when a new one was made, as the last one was still going away: {} times", REFUSED.with(|n| n.get()));
}

fn whole(d: &Dir, times: usize) {
    let (one, two, kept) = (d.at("sync.lock"), d.at("sync.lock.2"), d.at("sync.lock.now"));
    std::fs::write(&kept, ME).unwrap();
    let there = d.at("there");
    std::fs::write(&there, ME).unwrap();

    type Way<'a> = (&'a str, Box<dyn Fn() + 'a>);
    let ways: Vec<Way> = vec![
        ("nothing: the clock alone", Box::new(|| {})),
        ("guard: opened, locked, let go, closed", Box::new(|| let_go(guard(d)))),
        ("a file that isn't there: looked for", Box::new(|| not_there(&two))),
        ("a file that has been there for long: opened, read, closed", Box::new(|| read(&there))),
        ("new file: made, written, closed, removed", Box::new(|| { drop(new(&one)); std::fs::remove_file(&one).unwrap(); })),
        ("new file: made, written, removed, then closed", Box::new(|| { let f = new(&one); std::fs::remove_file(&one).unwrap(); drop(f); })),
        ("new file nobody else can remove: made, written, closed, removed", Box::new(|| { drop(mine(&one)); std::fs::remove_file(&one).unwrap(); })),
        ("new file nobody else can remove: made, written, removed through the handle", Box::new(|| by_handle(mine(&one), &one))),
        ("new file: made, written, read by its name, removed, closed", Box::new(|| { let f = new(&one); read(&one); std::fs::remove_file(&one).unwrap(); drop(f); })),
        ("A old form (made, written, closed; read; removed)", Box::new(|| {
            let g = guard(d);
            drop(new(&one));
            read(&one);
            std::fs::remove_file(&one).unwrap();
            let_go(g);
        })),
        ("B new form, every look by opening", Box::new(|| {
            let g = guard(d);
            not_there(&one);
            let f = new(&one);
            not_there(&two);
            read(&one);
            not_there(&two);
            read(&one);
            std::fs::remove_file(&one).unwrap();
            drop(f);
            let_go(g);
        })),
        ("C new form, nobody else can remove it; closed, then removed", Box::new(|| {
            let g = guard(d);
            let f = mine(&one);
            not_there(&two);
            not_there(&two);
            drop(f);
            std::fs::remove_file(&one).unwrap();
            let_go(g);
        })),
        ("D the same, removed through the handle", Box::new(|| {
            let g = guard(d);
            let f = mine(&one);
            not_there(&two);
            not_there(&two);
            by_handle(f, &one);
            let_go(g);
        })),
        ("E no new file: written into one that stays", Box::new(|| {
            let g = guard(d);
            let mut f = OpenOptions::new().write(true).open(&kept).unwrap();
            f.write_all(ME).unwrap();
            not_there(&one);
            not_there(&one);
            drop(f);
            let_go(g);
        })),
    ];
    // By turns, so that whatever else the computer does meets all of them alike.
    let mut took: Vec<Vec<f64>> = vec![Vec::with_capacity(times); ways.len()];
    for round in 0..times + 20 {
        for (i, (_, w)) in ways.iter().enumerate() {
            let t = Instant::now();
            w();
            let us = t.elapsed().as_secs_f64() * 1e6;
            if round >= 20 {
                took[i].push(us);
            }
        }
    }
    println!("{} times each, by turns; microseconds: half of them under, 9 of 10 under, 99 of 100 under, the longest", times);
    for (i, (name, _)) in ways.iter().enumerate() {
        let v = &mut took[i];
        v.sort_by(f64::total_cmp);
        println!("{:<78} {:>7.0} {:>7.0} {:>7.0} {:>8.0}", name, v[v.len() / 2], v[v.len() * 9 / 10], v[v.len() * 99 / 100], v[v.len() - 1]);
    }
}
