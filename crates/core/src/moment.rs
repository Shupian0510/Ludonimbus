//! For tests: something happens right before what tells how things stand is
//! looked at or written down, or a lock is taken ([`before_each`]). That is the
//! last moment for it to change and still be seen. Otherwise nothing comes of
//! it.

use std::cell::RefCell;
use std::path::Path;

thread_local! {
    /// What [`before_each`] does each time.
    static EACH: RefCell<Option<Box<dyn FnMut(&Path)>>> = const { RefCell::new(None) };
}

/// `file` is about to be read or replaced, or the lock taken that it stands
/// for.
#[doc(hidden)]
pub fn before(file: &Path) {
    if let Some(mut each) = EACH.take() {
        each(file);
        EACH.set(Some(each));
    }
}

/// Do `f`, and `each` right [`before`] every file and lock in it, as far as
/// it goes on this thread. Not for those `each` itself comes to.
#[doc(hidden)]
pub fn before_each<T>(each: impl FnMut(&Path) + 'static, f: impl FnOnce() -> T) -> T {
    EACH.set(Some(Box::new(each)));
    let done = f();
    EACH.take();
    done
}
