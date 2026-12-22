//! The way every request of a [`super::Cloud`] goes to its backend. One that
//! changes something there is asked about first ([`crate::permit`]), after
//! everything that was read for it and right before it is sent: a sync the
//! user's settings called off meanwhile changes nothing more in the cloud.
//!
//! Asked once for each write as the code above sees it. A backend may need
//! several requests for one (a temporary file that is then renamed, a large
//! file in parts, a request sent again when the server is busy): once it was
//! allowed, they are all made.

use super::part::Opened;
use super::store::{Entry, Store};
use crate::permit;
use anyhow::Result;
use std::path::Path;

pub struct Asked<S: Store>(pub S);

impl<S: Store> Asked<S> {
    /// A request that changes something.
    fn change<T>(&self, send: impl FnOnce(&S) -> Result<T>) -> Result<T> {
        permit::ask()?;
        self.look(send)
    }

    /// Any other. What happens while one is under way isn't the work's that
    /// makes it.
    fn look<T>(&self, send: impl FnOnce(&S) -> T) -> T {
        permit::elsewhere(|| send(&self.0))
    }
}

impl<S: Store> Store for Asked<S> {
    fn kind(&self) -> &'static str {
        self.0.kind()
    }

    fn label(&self) -> String {
        self.0.label()
    }

    fn quota(&self) -> Result<(Option<u64>, Option<u64>)> {
        self.look(|s| s.quota())
    }

    /// Makes the folder in the cloud when it isn't there.
    fn check(&self) -> Result<()> {
        self.change(|s| s.check())
    }

    fn list(&self, dir: &str) -> Result<Vec<Entry>> {
        self.look(|s| s.list(dir))
    }

    fn read(&self, path: &str) -> Result<Option<Vec<u8>>> {
        self.look(|s| s.read(path))
    }

    fn download(&self, path: &str, dest: &Path) -> Result<()> {
        self.look(|s| s.download(path, dest))
    }

    fn open_part(&self, path: &str, from: u64, len: Option<u64>) -> Opened {
        self.look(|s| s.open_part(path, from, len))
    }

    fn download_while(&self, path: &str, dest: &Path, go: &dyn Fn(u64) -> Result<()>) -> Result<()> {
        self.look(|s| s.download_while(path, dest, go))
    }

    fn stat(&self, path: &str) -> Option<Result<Option<Entry>>> {
        self.look(|s| s.stat(path))
    }

    fn write(&self, path: &str, data: &[u8]) -> Result<()> {
        self.change(|s| s.write(path, data))
    }

    fn upload(&self, path: &str, src: &Path) -> Result<()> {
        self.change(|s| s.upload(path, src))
    }

    fn remove(&self, path: &str) -> Result<()> {
        self.change(|s| s.remove(path))
    }

    fn cache_scope(&self) -> Option<String> {
        self.0.cache_scope()
    }
}
