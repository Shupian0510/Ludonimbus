//! Path-based object storage: the few operations a new cloud backend has to
//! implement. [`super::repo::Repo`] builds the Ludonimbus layout (snapshots,
//! devices, game definitions) on top of any `Store`.
//!
//! Paths are `/`-separated and relative to the store's root folder, e.g.
//! `games/fe/snapshots/01J….zip`. They never start or end with `/`.

use super::part::{self, Opened};
use anyhow::{bail, Result};
use chrono::{DateTime, Utc};
use std::path::Path;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Entry {
    /// File or folder name (last path segment).
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    /// Changes whenever the content changes (ETag, or mtime + size).
    pub tag: String,
    /// When the file was last written, by the cloud's clock, as its listing
    /// says (no request of its own). `None` when the backend's listing
    /// doesn't say: S3's folders, a WebDAV server that leaves it out.
    pub modified: Option<DateTime<Utc>>,
}

impl Entry {
    /// Whether the listing shows the file written less than `within` ago.
    /// `false` when its time is not known. A time ahead of this device's
    /// clock counts as recent.
    pub fn written_within(&self, within: chrono::Duration, now: DateTime<Utc>) -> bool {
        self.modified.is_some_and(|t| now - t < within)
    }
}

pub trait Store: Send + Sync {
    /// Short machine name, e.g. `webdav`.
    fn kind(&self) -> &'static str;
    /// Human-readable location shown in the settings page.
    fn label(&self) -> String;
    /// `(used, total)` bytes when the backend reports them.
    fn quota(&self) -> Result<(Option<u64>, Option<u64>)> {
        Ok((None, None))
    }
    /// Make sure the root folder is reachable, creating it when missing.
    /// Connection problems must be reported as [`super::Unavailable`].
    fn check(&self) -> Result<()>;
    /// Direct children of `dir` (`""` = root). A missing folder is empty.
    fn list(&self, dir: &str) -> Result<Vec<Entry>>;
    /// Whole content of a small file; `None` when it does not exist.
    fn read(&self, path: &str) -> Result<Option<Vec<u8>>>;
    /// Stream a file to `dest`. Errors when it does not exist.
    fn download(&self, path: &str, dest: &Path) -> Result<()>;
    /// A file opened from byte `from` on, for `len` bytes or to its end
    /// (`Ok(None)`: it isn't there). `None` = a store that gives whole files
    /// only.
    fn open_part(&self, _path: &str, _from: u64, _len: Option<u64>) -> Opened {
        None
    }
    /// Like [`Store::download`], for a file that takes a while: `go` hears
    /// how many bytes are there as they come, and its error ends it. One
    /// that breaks off goes on where it was. A store that gives whole files
    /// only asks `go` once, before it starts.
    fn download_while(&self, path: &str, dest: &Path, go: &dyn Fn(u64) -> Result<()>) -> Result<()> {
        match part::download(path, dest, go, &|from| self.open_part(path, from, None))? {
            true => Ok(()),
            false => self.download(path, dest),
        }
    }
    /// The file at `path`, in a store that knows its files one by one and
    /// has no folders to list. `None` = a store with folders ([`Store::list`]).
    fn stat(&self, _path: &str) -> Option<Result<Option<Entry>>> {
        None
    }
    /// Create or replace a file atomically (readers never see half a file),
    /// creating parent folders as needed.
    fn write(&self, path: &str, data: &[u8]) -> Result<()>;
    /// Like [`Store::write`], streaming from a local file.
    fn upload(&self, path: &str, src: &Path) -> Result<()>;
    /// Delete a file; deleting a missing file is not an error.
    fn remove(&self, path: &str) -> Result<()>;
    /// Identifies this store for the local metadata cache. `None` disables
    /// caching (cheap local folders).
    fn cache_scope(&self) -> Option<String> {
        None
    }
}

/// A store that is only read: the user's own files ([`super::outside_store`]).
pub struct ReadOnly<S>(pub S);

impl<S> ReadOnly<S> {
    fn refuse<T>() -> Result<T> {
        bail!(crate::tr!("这里的文件只能读取", "Files here are only read"))
    }
}

impl<S: Store> Store for ReadOnly<S> {
    fn kind(&self) -> &'static str {
        self.0.kind()
    }
    fn label(&self) -> String {
        self.0.label()
    }
    /// Nothing to make sure of: a folder that is missing is not made.
    fn check(&self) -> Result<()> {
        self.0.list("").map(|_| ())
    }
    fn list(&self, dir: &str) -> Result<Vec<Entry>> {
        self.0.list(dir)
    }
    fn read(&self, path: &str) -> Result<Option<Vec<u8>>> {
        self.0.read(path)
    }
    fn download(&self, path: &str, dest: &Path) -> Result<()> {
        self.0.download(path, dest)
    }
    fn open_part(&self, path: &str, from: u64, len: Option<u64>) -> Opened {
        self.0.open_part(path, from, len)
    }
    fn download_while(&self, path: &str, dest: &Path, go: &dyn Fn(u64) -> Result<()>) -> Result<()> {
        self.0.download_while(path, dest, go)
    }
    fn stat(&self, path: &str) -> Option<Result<Option<Entry>>> {
        self.0.stat(path)
    }
    fn write(&self, _path: &str, _data: &[u8]) -> Result<()> {
        Self::refuse()
    }
    fn upload(&self, _path: &str, _src: &Path) -> Result<()> {
        Self::refuse()
    }
    fn remove(&self, _path: &str) -> Result<()> {
        Self::refuse()
    }
}

/// Join path segments with `/`, skipping empty ones.
pub fn join(parts: &[&str]) -> String {
    parts.iter().flat_map(|p| p.split('/')).filter(|s| !s.is_empty()).collect::<Vec<_>>().join("/")
}

/// Whether `name` can be one segment of a path: not `.` or `..`, and
/// nothing a file system takes for another separator or a drive (`/`, `\`,
/// `:`), nor a NUL. The names Ludonimbus gives files never have them.
pub fn is_safe_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\', ':', '\0'])
}

/// Refuse a path that could lead out of the store's root folder. Paths
/// Ludonimbus makes never do, but parts of some come from files in the
/// cloud (a game record's folders, a manifest's packs), and a cloud anyone
/// else can write to may say anything. Empty segments are left to the
/// stores, which skip them: they lead nowhere else.
pub fn check_path(path: &str) -> Result<()> {
    if !path.split('/').filter(|s| !s.is_empty()).all(is_safe_name) {
        bail!(crate::tr!("云端的路径不安全：{path}", "Unsafe path in the cloud: {path}"));
    }
    Ok(())
}

/// Name of the temporary file used while uploading `path`.
pub fn temp_name(path: &str) -> String {
    format!("{path}.lntmp")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn written_within_goes_by_the_listing_time() {
        let now = DateTime::parse_from_rfc3339("2026-11-27T12:00:00Z").unwrap().with_timezone(&Utc);
        let at = |h: i64| Entry { name: "x".into(), modified: Some(now - chrono::Duration::hours(h)), ..Default::default() };
        let day = chrono::Duration::hours(24);
        assert!(at(1).written_within(day, now));
        assert!(!at(25).written_within(day, now));
        // Ahead of this device's clock: recent.
        assert!(at(-3).written_within(day, now));
        // Not known: not recent.
        assert!(!Entry::default().written_within(day, now));
    }
}
