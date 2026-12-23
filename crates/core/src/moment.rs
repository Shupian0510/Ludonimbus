//! The moments of a sync: the points where it can be cut short, or where
//! something else can happen in between. [`before`] is called ahead of every
//! lock, and ahead of everything that is read, written, renamed and removed:
//! the modules a sync goes through call [`read`], [`write`] and the like, not
//! std::fs (`tests/sync_checks/moments.rs` looks for that). The cloud needs
//! none: a test brings a [`Store`](crate::cloud::store::Store) of its own.
//!
//! A test watches them ([`watch`]). It can make one fail, end the program
//! there (by unwinding), or let something happen first: the user changes a
//! setting, another device uploads. See `tests/sync_checks`.
//!
//! Nobody watches in the programs users get: only a debug build asks.

use std::cell::RefCell;
use std::fs;
use std::io::Result;
use std::path::Path;

/// What is about to happen to a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum What {
    /// Its lock is waited for.
    Lock,
    Read,
    Write,
    /// Another file takes its place, or its name.
    Swap,
    Remove,
}

/// Called with what is about to happen; an error keeps it from happening.
type Watcher = Box<dyn FnMut(What, &Path) -> Result<()>>;

thread_local! {
    static WATCHER: RefCell<Option<Watcher>> = const { RefCell::new(None) };
}

/// The watcher while it is away from its place, back there when dropped: also
/// when it unwinds, so that what is left to do on the way out has moments too.
struct Away(Option<Watcher>);

impl Drop for Away {
    fn drop(&mut self) {
        let _ = WATCHER.try_with(|w| *w.borrow_mut() = self.0.take());
    }
}

fn take() -> Option<Watcher> {
    WATCHER.try_with(|w| w.borrow_mut().take()).ok().flatten()
}

/// `what` is about to happen to `file`. What the watcher does itself has no
/// moments.
pub(crate) fn before(what: What, file: &Path) -> Result<()> {
    if !cfg!(debug_assertions) {
        return Ok(());
    }
    let mut watcher = Away(take());
    match watcher.0.as_mut() {
        Some(each) => each(what, file),
        None => Ok(()),
    }
}

// What the functions of std::fs do that have the same names, each with its
// moment.

pub(crate) fn read(file: impl AsRef<Path>) -> Result<Vec<u8>> {
    before(What::Read, file.as_ref())?;
    fs::read(file)
}

pub(crate) fn read_to_string(file: impl AsRef<Path>) -> Result<String> {
    before(What::Read, file.as_ref())?;
    fs::read_to_string(file)
}

pub(crate) fn read_dir(dir: impl AsRef<Path>) -> Result<fs::ReadDir> {
    before(What::Read, dir.as_ref())?;
    fs::read_dir(dir)
}

pub(crate) fn open(file: impl AsRef<Path>) -> Result<fs::File> {
    before(What::Read, file.as_ref())?;
    fs::File::open(file)
}

pub(crate) fn create(file: impl AsRef<Path>) -> Result<fs::File> {
    before(What::Write, file.as_ref())?;
    fs::File::create(file)
}

/// A file that wasn't there, to write ([`fs::OpenOptions::create_new`]).
pub(crate) fn create_new(file: impl AsRef<Path>) -> Result<fs::File> {
    before(What::Write, file.as_ref())?;
    fs::OpenOptions::new().write(true).create_new(true).open(file)
}

/// A file that is there, to write.
pub(crate) fn change(file: impl AsRef<Path>) -> Result<fs::File> {
    before(What::Write, file.as_ref())?;
    fs::OpenOptions::new().write(true).open(file)
}

pub(crate) fn write(file: impl AsRef<Path>, bytes: impl AsRef<[u8]>) -> Result<()> {
    before(What::Write, file.as_ref())?;
    fs::write(file, bytes)
}

pub(crate) fn copy(from: impl AsRef<Path>, to: impl AsRef<Path>) -> Result<u64> {
    before(What::Write, to.as_ref())?;
    fs::copy(from, to)
}

pub(crate) fn rename(from: impl AsRef<Path>, to: impl AsRef<Path>) -> Result<()> {
    before(What::Swap, to.as_ref())?;
    fs::rename(from, to)
}

pub(crate) fn remove_file(file: impl AsRef<Path>) -> Result<()> {
    before(What::Remove, file.as_ref())?;
    fs::remove_file(file)
}

pub(crate) fn remove_dir(dir: impl AsRef<Path>) -> Result<()> {
    before(What::Remove, dir.as_ref())?;
    fs::remove_dir(dir)
}

/// One moment for all that is in it.
pub(crate) fn remove_dir_all(dir: impl AsRef<Path>) -> Result<()> {
    before(What::Remove, dir.as_ref())?;
    fs::remove_dir_all(dir)
}

/// Runs `f`; `each` is called at every moment it has on this thread. For
/// tests.
#[doc(hidden)]
pub fn watch<T>(each: impl FnMut(What, &Path) -> Result<()> + 'static, f: impl FnOnce() -> T) -> T {
    let _outer = Away(take());
    WATCHER.with(|w| *w.borrow_mut() = Some(Box::new(each)));
    f()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
    use std::rc::Rc;

    #[test]
    fn a_moment_can_fail_and_what_the_watcher_does_has_none() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, b) = (tmp.path().join("a"), tmp.path().join("b"));
        std::fs::write(&a, b"1").unwrap();
        let seen: Rc<RefCell<Vec<What>>> = Rc::default();
        let (sees, other) = (seen.clone(), b.clone());
        watch(
            move |what, _| {
                sees.borrow_mut().push(what);
                let _ = remove_file(&other);
                match what {
                    What::Remove => Err(std::io::Error::other("no")),
                    _ => Ok(()),
                }
            },
            || {
                rename(&a, &b).unwrap();
                assert!(remove_file(&b).is_err());
            },
        );
        assert_eq!(*seen.borrow(), [What::Swap, What::Remove]);
        assert!(!b.exists(), "the watcher itself removed it");
        remove_file(&a).unwrap_err();
        assert_eq!(seen.borrow().len(), 2, "nobody watches any more");
    }

    /// A program that ends doesn't tidy up after itself: the watcher is asked
    /// about that too, and can refuse it.
    #[test]
    fn what_is_done_on_the_way_out_has_moments_too() {
        struct Tidies(std::path::PathBuf);
        impl Drop for Tidies {
            fn drop(&mut self) {
                let _ = remove_file(&self.0);
            }
        }
        let tmp = tempfile::tempdir().unwrap();
        let (a, b) = (tmp.path().join("a"), tmp.path().join("b"));
        std::fs::write(&a, b"1").unwrap();
        let ended = std::cell::Cell::new(false);
        let each = move |_: What, _: &Path| {
            if !ended.replace(true) {
                resume_unwind(Box::new("the program ended"));
            }
            Err(std::io::Error::other("it ended"))
        };
        let cut = catch_unwind(AssertUnwindSafe(|| {
            watch(each, || {
                let _tidies = Tidies(a.clone());
                rename(&a, &b)
            })
        }));
        assert!(cut.is_err());
        assert!(a.exists() && !b.exists());
        rename(&a, &b).unwrap();
    }
}
