//! The disk alone, beside what is measured: a small file of its own is written and brought to the disk ten times a second. When that takes seconds as well,
//! the disk stood still for everybody, and a program that took long wasn't waiting for another one.
use std::io::{Seek, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub struct Disk {
    stop: Arc<AtomicBool>,
    all: std::thread::JoinHandle<Vec<f64>>,
    dir: std::path::PathBuf,
}

pub fn watch() -> Disk {
    let (dir, stop) = (crate::fresh("disk"), Arc::new(AtomicBool::new(false)));
    let (file, end) = (dir.join("alone"), stop.clone());
    let all = std::thread::spawn(move || {
        let mut f = std::fs::File::create(file).unwrap();
        let mut took = Vec::new();
        while !end.load(Ordering::Relaxed) {
            let t = Instant::now();
            // A full disk or an error here isn't what is being tried.
            let _ = f.rewind().and_then(|()| f.write_all(&[took.len() as u8; 512])).and_then(|()| f.sync_all());
            took.push(t.elapsed().as_secs_f64() * 1000.0);
            std::thread::sleep(Duration::from_millis(100));
        }
        took
    });
    Disk { stop, all, dir }
}

impl Disk {
    pub fn said(self) -> String {
        self.stop.store(true, Ordering::Relaxed);
        let mut all = self.all.join().unwrap();
        let _ = std::fs::remove_dir_all(self.dir);
        all.sort_by(f64::total_cmp);
        let at = |p: f64| all.get(((all.len().max(1) - 1) as f64 * p) as usize).copied().unwrap_or_default();
        format!("the disk alone meanwhile: {} small writes, half under {:.1} ms, 99 of 100 under {:.1}, the slowest {:.1}", all.len(), at(0.5), at(0.99), at(1.0))
    }
}
