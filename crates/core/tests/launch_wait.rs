//! What the launch wrapper waits for on Linux, where everything it started is
//! below it: the game and what that started, not what Ludonimbus runs for
//! itself (OpenList, for Quark and Baidu Netdisk). In a program of its own: the
//! processes of other tests would be below it too.
#![cfg(target_os = "linux")]

use ludonimbus_core::process;
use std::path::Path;
use std::process::{Child, Command};
use std::sync::mpsc;
use std::time::{Duration, Instant};

fn our_own() -> Child {
    let child = Command::new("sleep").arg("120").spawn().unwrap();
    process::not_the_games(child.id());
    child
}

#[test]
fn a_game_has_ended_though_a_program_of_ours_goes_on() {
    let mut before = our_own();
    // One more while the game runs: the sync before it wasn't through yet.
    let during = std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(800));
        our_own()
    });
    let (tx, ended) = mpsc::channel();
    let start = Instant::now();
    std::thread::spawn(move || {
        // A launcher that starts the game and ends at once.
        let args = ["-c".to_string(), "sleep 3 & exit 7".to_string()];
        let code = process::launch_and_wait(Path::new("/bin/sh"), &args, &[], Path::new("/"), &[], None, &|_| {});
        tx.send(code.unwrap()).unwrap();
    });
    let code = ended.recv_timeout(Duration::from_secs(30));
    let took = start.elapsed();
    let mut during = during.join().unwrap();
    let ours_run = before.try_wait().unwrap().is_none() && during.try_wait().unwrap().is_none();
    for child in [&mut before, &mut during] {
        child.kill().unwrap();
        child.wait().unwrap();
    }
    assert_eq!(code, Ok(7), "it goes on waiting for a program that isn't the game's");
    assert!(took >= Duration::from_secs(3), "the game itself is waited for: {took:?}");
    assert!(ours_run, "and ours is left alone");
}
