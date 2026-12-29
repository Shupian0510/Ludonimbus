//! What step 3a's module asks the product for.
use std::cell::RefCell;
use std::path::{Path, PathBuf};

thread_local! {
    static DIR: RefCell<PathBuf> = const { RefCell::new(PathBuf::new()) };
}
/// Where the records are that this thread works with from now on.
pub fn go_to(dir: &Path) {
    DIR.with(|d| *d.borrow_mut() = dir.to_path_buf());
}
pub fn data_dir() -> PathBuf {
    DIR.with(|d| d.borrow().clone())
}
/// HASTY=1: a file that doesn't say whose it is counts as left behind after 20 ms instead of two seconds. Only where nobody else is running (power).
pub fn is_test_program() -> bool {
    std::env::var_os("HASTY").is_some()
}
/// The product's tests leave out making the disk write. Never here.
pub fn own_data_dir() -> Option<PathBuf> {
    None
}
