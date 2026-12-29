//! In the place of the product's `moment.rs`, which does nothing in the programs users get: called ahead of every lock, and of everything that is
//! read, written and removed. Here is where something goes wrong (steps.rs), and where a program finds that the system has no locks.
//!   NO_LOCKS=1   the system says that it has no locks here, of either kind
//!   NO_LOCKS=2   only not of the kind that SQLite uses
//!   NO_GUARD=1   this program may not open the file with the lock of the system
use crate::steps;
use std::io::{Error, ErrorKind, Result};
use std::path::Path;
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum What {
    Lock,
    Read,
    Write,
    Remove,
}

fn no_locks() -> u8 {
    static SET: OnceLock<u8> = OnceLock::new();
    *SET.get_or_init(|| std::env::var("NO_LOCKS").map_or(0, |v| v.parse().unwrap_or(1)))
}
fn no_guard() -> bool {
    static SET: OnceLock<bool> = OnceLock::new();
    *SET.get_or_init(|| std::env::var_os("NO_GUARD").is_some())
}
#[cfg(unix)]
fn no_such_locks() -> Error {
    Error::from_raw_os_error(libc::ENOLCK)
}
#[cfg(windows)]
fn no_such_locks() -> Error {
    Error::from_raw_os_error(50) // ERROR_NOT_SUPPORTED
}

pub fn before(what: What, file: &Path) -> Result<()> {
    let guard = || file.extension().is_some_and(|x| x == "guard");
    match what {
        // The first one asked for is SQLite's kind, then comes ours.
        What::Lock if no_locks() == 1 || first_kind() && no_locks() == 2 => return Err(no_such_locks()),
        What::Write if guard() => {
            JUST_OPENED.set(true);
            if no_guard() {
                return Err(ErrorKind::PermissionDenied.into());
            }
        }
        _ => {}
    }
    // Not looked at when nothing is to go wrong: to ask for its size opens a file, and a virus scanner looks at it then.
    if !steps::watching() {
        return Ok(());
    }
    match what {
        What::Write if guard() && file.exists() => Ok(()),
        What::Write => steps::step(file.metadata().map_or(true, |m| m.len() == 0)),
        What::Remove => steps::step(false),
        What::Lock | What::Read => Ok(()),
    }
}

thread_local! {
    /// queue.rs opens the file for the locks, asks for SQLite's kind once, and then for ours until it has it.
    static JUST_OPENED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
fn first_kind() -> bool {
    JUST_OPENED.replace(false)
}

pub fn open(file: impl AsRef<Path>) -> Result<std::fs::File> {
    before(What::Read, file.as_ref())?;
    std::fs::File::open(file)
}
pub fn read(file: impl AsRef<Path>) -> Result<Vec<u8>> {
    before(What::Read, file.as_ref())?;
    std::fs::read(file)
}
pub fn write(file: impl AsRef<Path>, bytes: impl AsRef<[u8]>) -> Result<()> {
    before(What::Write, file.as_ref())?;
    std::fs::write(file, bytes)
}
pub fn remove_file(file: impl AsRef<Path>) -> Result<()> {
    before(What::Remove, file.as_ref())?;
    std::fs::remove_file(file)
}
