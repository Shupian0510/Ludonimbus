//! Trial only, not part of the patch: requests to the cloud that fail, for
//! the replays. `once`: request k fails and nothing happened. `after`: it was
//! done, only the answer got lost. `from`: from request k on nothing works.
//! `kill`, `killed`: the program is ended right before or after request k.

use super::part::Opened;
use super::store::{Entry, Store};
use anyhow::Result;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::Mutex;

pub static COUNT: AtomicU64 = AtomicU64::new(0);
pub static AT: AtomicU64 = AtomicU64::new(0);
/// 1 `once`, 2 `after`, 3 `from`.
pub static MODE: AtomicU64 = AtomicU64::new(0);
pub static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn arm(mode: &str, k: u64) {
    COUNT.store(0, SeqCst);
    AT.store(k, SeqCst);
    MODE.store(match mode { "once" => 1, "after" => 2, "from" => 3, "kill" => 4, "killed" => 5, _ => 0 }, SeqCst);
    LOG.lock().unwrap().clear();
}

pub struct Flaky(pub Box<dyn Store>);

impl Flaky {
    fn run<T>(&self, what: &str, path: &str, writes: bool, go: impl FnOnce() -> Result<T>) -> Result<T> {
        // For walkers that have no word for it: `LUDO_FAIL=kill,12`.
        static FROM_ENV: std::sync::Once = std::sync::Once::new();
        FROM_ENV.call_once(|| {
            if let Some((mode, k)) = std::env::var("LUDO_FAIL").ok().as_deref().and_then(|v| v.split_once(',')) {
                arm(mode, k.parse().unwrap_or(0));
            }
        });
        let n = COUNT.fetch_add(1, SeqCst) + 1;
        let (at, mode) = (AT.load(SeqCst), MODE.load(SeqCst));
        LOG.lock().unwrap().push(format!("{n} {what} {path}"));
        if std::env::var_os("LUDO_REQS").is_some() {
            println!("    请求 {n} {what} {path}");
        }
        let lost = || Err(super::Unavailable(format!("injected: request {n}, {what} {path}")).into());
        match mode {
            1 if n == at => lost(),
            3 if n >= at => lost(),
            // The program is ended before the request, or right after it.
            4 if n == at => std::process::exit(9),
            5 if n == at => { let _ = go(); std::process::exit(9) }
            2 if n == at => {
                let done = go();
                if writes && done.is_ok() { return lost(); }
                if done.is_err() { return done; }
                lost()
            }
            _ => go(),
        }
    }
}

impl Store for Flaky {
    fn kind(&self) -> &'static str { self.0.kind() }
    fn label(&self) -> String { self.0.label() }
    fn quota(&self) -> Result<(Option<u64>, Option<u64>)> { self.0.quota() }
    fn check(&self) -> Result<()> { self.run("check", "", false, || self.0.check()) }
    fn list(&self, dir: &str) -> Result<Vec<Entry>> { self.run("list", dir, false, || self.0.list(dir)) }
    fn read(&self, path: &str) -> Result<Option<Vec<u8>>> { self.run("read", path, false, || self.0.read(path)) }
    fn download(&self, path: &str, dest: &Path) -> Result<()> { self.run("download", path, false, || self.0.download(path, dest)) }
    fn write(&self, path: &str, data: &[u8]) -> Result<()> { self.run("write", path, true, || self.0.write(path, data)) }
    fn upload(&self, path: &str, src: &Path) -> Result<()> { self.run("upload", path, true, || self.0.upload(path, src)) }
    fn remove(&self, path: &str) -> Result<()> { self.run("remove", path, true, || self.0.remove(path)) }
    fn open_part(&self, path: &str, from: u64, len: Option<u64>) -> Opened { let mut out = None; let r = self.run("download", path, false, || { out = Some(self.0.open_part(path, from, len)); Ok(()) }); match r { Ok(()) => out.unwrap(), Err(e) => Some(Err(e)) } }
    fn cache_scope(&self) -> Option<String> { self.0.cache_scope() }
}
