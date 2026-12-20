//! Steam running, for the tests of what has to wait until it is closed
//! ([`SteamRuns`]): its folder has its script, and a program of Steam's name
//! runs, a copy of the test program that only waits
//! ([`stands_in_for_steam`]).

use ludonimbus_core::steam;
use std::fs;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Set in the copy of the test program that stands in for Steam.
const STANDS_IN: &str = "LUDONIMBUS_TEST_STANDS_IN_FOR_STEAM";

/// Not a test of its own: what the stand-in for Steam runs. It ends by
/// itself after a while, should the test that started it not end it.
#[test]
fn stands_in_for_steam() {
    if std::env::var_os(STANDS_IN).is_some() {
        std::thread::sleep(Duration::from_secs(120));
    }
}

/// Steam runs from a folder until this is dropped. Steam is known by its
/// process name on the whole machine, so one at a time on it, whichever
/// test program (`cargo nextest` runs them side by side). Other tests don't
/// see it: Steam counts as running only for a folder with its program or
/// script in it, which theirs don't have.
pub struct SteamRuns {
    stand_in: Child,
    _one: fs::File,
}

impl SteamRuns {
    /// Steam runs from `root`, its program in `dir`. `None` when a Steam
    /// runs already (a real one, on a developer's machine): it can't be
    /// told from the test's own, and the test is skipped (it says so).
    pub fn start(root: &Path, dir: &Path) -> Option<SteamRuns> {
        let one = fs::OpenOptions::new().create(true).truncate(false).write(true).open(std::env::temp_dir().join("ludonimbus-tests-steam-runs.lock")).unwrap();
        one.lock().unwrap();
        if steam::is_running() {
            println!("Steam runs on this machine: what needs the test's own Steam running is skipped");
            return None;
        }
        fs::write(root.join("steam.sh"), "#!/bin/sh\n").unwrap();
        let program = dir.join(steam::PROCESS);
        fs::create_dir_all(dir).unwrap();
        fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
        let stand_in = Command::new(&program)
            .args(["fake_steam::stands_in_for_steam", "--exact", "--nocapture"])
            .env(STANDS_IN, "1")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let runs = SteamRuns { stand_in, _one: one };
        // A virus scanner may look at the new program first.
        let start = Instant::now();
        while !steam::is_running() {
            assert!(start.elapsed() < Duration::from_secs(60), "the program standing in for Steam didn't start");
            std::thread::sleep(Duration::from_millis(20));
        }
        Some(runs)
    }
}

impl Drop for SteamRuns {
    /// Steam is closed.
    fn drop(&mut self) {
        let _ = self.stand_in.kill();
        let _ = self.stand_in.wait();
        let start = Instant::now();
        while steam::is_running() && start.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
