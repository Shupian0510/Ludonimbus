//! A configuration that is lost comes back from the copy kept beside it
//! (`config.last.json`): gone, not valid, or replaced by an empty one.

use ludonimbus_core::config::{self, AppConfig, CloudConfig, GameEntry};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

/// One test at a time: the data folder is the whole process's.
fn home(dir: &Path) -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    let guard = ONE.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("LUDONIMBUS_HOME", dir);
    guard
}

fn file(dir: &Path) -> PathBuf {
    dir.join("config.json")
}

fn last(dir: &Path) -> PathBuf {
    dir.join("config.last.json")
}

fn cloud(name: &str) -> CloudConfig {
    CloudConfig::LocalFolder { path: PathBuf::from(name) }
}

fn set_up(key: &str) -> AppConfig {
    config::update(|c| {
        c.cloud = cloud("cloud");
        c.games.push(GameEntry { key: key.into(), name: key.into(), ..Default::default() });
        Ok(())
    })
    .unwrap();
    config::load().unwrap()
}

fn keys(c: &AppConfig) -> Vec<&str> {
    c.games.iter().map(|g| g.key.as_str()).collect()
}

/// What a program that doesn't know about the copy leaves behind when it
/// finds no configuration: another device, without a cloud or a game.
fn an_empty_one() -> String {
    serde_json::to_string_pretty(&AppConfig::default()).unwrap()
}

#[test]
fn nothing_is_kept_before_there_is_something_to_lose() {
    let dir = tempfile::tempdir().unwrap();
    let _one = home(dir.path());
    let first = config::load().unwrap();
    config::update(|c| {
        c.nx_lan = true;
        Ok(())
    })
    .unwrap();
    assert!(!last(dir.path()).exists());
    assert_eq!(config::load().unwrap().device.id, first.device.id);
}

#[test]
fn a_missing_configuration_is_put_back() {
    let dir = tempfile::tempdir().unwrap();
    let _one = home(dir.path());
    let before = set_up("a");
    std::fs::remove_file(file(dir.path())).unwrap();

    let now = config::load().unwrap();
    assert_eq!((now.device.id.as_str(), keys(&now)), (before.device.id.as_str(), vec!["a"]), "the same device, with its library");
    assert_eq!(now.cloud, cloud("cloud"));
    assert!(file(dir.path()).exists(), "written again");

    // Also when the first thing that happens is a change.
    std::fs::remove_file(file(dir.path())).unwrap();
    config::update(|c| {
        c.games.push(GameEntry { key: "b".into(), ..Default::default() });
        Ok(())
    })
    .unwrap();
    assert_eq!(keys(&config::load().unwrap()), ["a", "b"]);
}

#[test]
fn one_replaced_by_an_empty_one_is_put_back() {
    let dir = tempfile::tempdir().unwrap();
    let _one = home(dir.path());
    let before = set_up("a");
    std::fs::write(file(dir.path()), an_empty_one()).unwrap();

    let now = config::load().unwrap();
    assert_eq!((now.device.id.as_str(), keys(&now)), (before.device.id.as_str(), vec!["a"]));
    assert_eq!(now.cloud, cloud("cloud"));
    // Said in the log.
    let log = std::fs::read_to_string(dir.path().join("logs").join("app.log")).unwrap();
    assert!(log.contains("replaced by an empty one"), "{log}");
}

#[test]
fn one_that_is_not_valid_is_put_back_and_kept_aside() {
    let dir = tempfile::tempdir().unwrap();
    let _one = home(dir.path());
    set_up("a");
    std::fs::write(file(dir.path()), b"\0\0\0\0").unwrap();

    assert_eq!(keys(&config::load().unwrap()), ["a"]);
    assert_eq!(std::fs::read(dir.path().join("config.json.broken")).unwrap(), b"\0\0\0\0");

    // Nothing to put back: an error, and nothing is written over it.
    std::fs::write(file(dir.path()), b"{").unwrap();
    std::fs::remove_file(last(dir.path())).unwrap();
    assert!(config::load().is_err());
    assert!(config::update(|_| Ok(())).is_err());
    assert_eq!(std::fs::read(file(dir.path())).unwrap(), b"{");
}

/// What the user did themselves stays: no cloud and no game left, on the
/// device it always was.
#[test]
fn what_the_user_emptied_stays_empty() {
    let dir = tempfile::tempdir().unwrap();
    let _one = home(dir.path());
    let before = set_up("a");
    config::update(|c| {
        c.games.clear();
        c.cloud = CloudConfig::None;
        Ok(())
    })
    .unwrap();
    let now = config::load().unwrap();
    assert_eq!(now.device.id, before.device.id);
    assert!(now.games.is_empty() && now.cloud == CloudConfig::None);
    // And what was set up before isn't kept either.
    assert!(!last(dir.path()).exists());
}

/// A configuration that is in use isn't replaced, and the copy of the one
/// that was there before it isn't written over either.
#[test]
fn another_device_s_copy_is_not_written_over() {
    let dir = tempfile::tempdir().unwrap();
    let _one = home(dir.path());
    let before = set_up("a");
    let mut other = AppConfig { cloud: cloud("another"), ..AppConfig::default() };
    other.games.push(GameEntry { key: "z".into(), ..Default::default() });
    std::fs::write(file(dir.path()), serde_json::to_string_pretty(&other).unwrap()).unwrap();

    assert_eq!(keys(&config::load().unwrap()), ["z"]);
    config::update(|c| {
        c.nx_lan = true;
        Ok(())
    })
    .unwrap();
    assert_eq!(keys(&config::load().unwrap()), ["z"]);
    let kept: AppConfig = serde_json::from_slice(&std::fs::read(dir.path().join("config.before.json")).unwrap()).unwrap();
    assert_eq!((kept.device.id.as_str(), keys(&kept)), (before.device.id.as_str(), vec!["a"]));
}
