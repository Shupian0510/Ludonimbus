//! The moments of a sync: the points where it can be cut short, or where
//! something else can happen in between. [`before`] is called ahead of every
//! lock, and ahead of what is read, written, renamed and removed of the saves
//! and of the files that say what was done and what is left to do: the
//! settings, the states, the versions that wait. So far there is none ahead of
//! what only tidies up, what is skipped when it can't be read, and what saves
//! are converted with. The cloud needs none: a test brings a
//! [`Store`](crate::cloud::store::Store) of its own.
//!
//! A test watches them ([`watch`]). It can make one fail, end the program
//! there (by unwinding), or let something happen first: the user changes a
//! setting, another device uploads. See `tests/sync_checks`.
//!
//! Nobody watches in the programs users get: only a debug build asks.

use std::cell::RefCell;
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

/// [`std::fs::rename`], with its moment.
pub(crate) fn rename(from: &Path, to: &Path) -> Result<()> {
    before(What::Swap, to)?;
    std::fs::rename(from, to)
}

/// [`std::fs::remove_file`], with its moment.
pub(crate) fn remove_file(file: &Path) -> Result<()> {
    before(What::Remove, file)?;
    std::fs::remove_file(file)
}

/// [`std::fs::remove_dir_all`], with one moment for all of it.
pub(crate) fn remove_dir_all(dir: &Path) -> Result<()> {
    before(What::Remove, dir)?;
    std::fs::remove_dir_all(dir)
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
