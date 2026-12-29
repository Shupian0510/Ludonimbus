//! The queue without a database, for the trial: `Turn` is only to be seen in here.
use super::queue::{No, Turn, PATIENCE};
use std::path::Path;

pub struct Held(#[allow(dead_code)] Turn);

/// This program's turn, as the database gets it. Else why not.
pub fn turn(dir: &Path) -> Result<Held, String> {
    Turn::take(dir, PATIENCE).map(Held).map_err(|no| match no {
        No::Busy => "busy".into(),
        No::Unseen { .. } => "somebody who can't be seen from here".into(),
        No::Trouble(_, e) => format!("trouble: {e}"),
    })
}
