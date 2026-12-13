//! The OpenList manager and the Quark store end to end, with OpenList's
//! local storage in place of Quark: install from the release zip, start,
//! mount, the WebDAV-only user, uploads straight to the final name, fresh
//! listings after "another device" changed files, settings written by 1.1.1,
//! stop and forget. And whether OpenList reaches Quark and Baidu at all.
//! Ignored by default; they take the official release file, or download it
//! (about 60 MB) without the variable:
//!
//! ```text
//! LUDONIMBUS_OPENLIST_ZIP=…\openlist-windows-amd64.zip cargo test -p ludonimbus-core --test openlist_local -- --ignored --nocapture --test-threads 1
//! ```
//!
//! They also run in DroidDeck's Linux without proot (docs/development.md).

use ludonimbus_core::cloud::{self, repo::Repo, CloudProvider};
use ludonimbus_core::config::CloudConfig;
use ludonimbus_core::openlist::{self, Api};
use ludonimbus_core::snapshot::{SnapshotMeta, Trigger};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

fn meta(id: &str, parent: Option<&str>) -> SnapshotMeta {
    SnapshotMeta {
        id: id.into(),
        game: "e1".into(),
        parent: parent.map(str::to_string),
        device_id: "d-e1".into(),
        device_name: "E1".into(),
        created_at: chrono::Utc::now(),
        trigger: Trigger::AutoExit,
        roots: BTreeMap::new(),
        content_hash: format!("hash-{id}"),
        files: Vec::new(),
        total_size: 3,
        app_version: "e1".into(),
        comment: String::new(),
        locked: false,
        game_version: None,
        installed_version: None,
        scanned: None,
    }
}

fn install() {
    assert!(!openlist::installed());
    let zip = std::env::var_os("LUDONIMBUS_OPENLIST_ZIP");
    openlist::install(zip.as_deref().map(std::path::Path::new), &|_, _| {}).unwrap();
    assert!(openlist::installed());
}

/// The server's process id, which Ludonimbus notes.
fn pid() -> Option<u32> {
    let state: serde_json::Value = serde_json::from_slice(&std::fs::read(openlist::home().join("ludonimbus.json")).ok()?).ok()?;
    state["pid"].as_u64().map(|p| p as u32)
}

#[test]
#[ignore]
fn openlist_local() {
    let tmp = tempfile::tempdir().unwrap();
    std::env::set_var("LUDONIMBUS_HOME", tmp.path().join("home"));
    let t = Instant::now();
    let step = |what: &str| println!("[{:>5.1}s] OK  {what}", t.elapsed().as_secs_f64());

    install();
    step("installed from the release file (sha256 checked)");

    let run = openlist::ensure_running().unwrap();
    assert!(run.started);
    let again = openlist::ensure_running().unwrap();
    assert!(!again.started && again.port == run.port);
    step(&format!("started on 127.0.0.1:{} (second call reuses it)", run.port));

    // Local storage instead of Quark; the "drive" is a folder on disk, named
    // relative to where OpenList runs (DroidDeck: it knows no other way).
    let drive = openlist::home().join("drive");
    std::fs::create_dir_all(&drive).unwrap();
    let api = Api::login(run.port).unwrap();
    api.put_storage(openlist::QUARK_MOUNT, "Local", serde_json::json!({ "root_folder_path": "drive" })).unwrap();
    api.mkdir("/quark/Ludonimbus").unwrap();
    api.mkdir("/quark/Ludonimbus").unwrap(); // already exists: fine
    api.ensure_webdav_user("/quark/Ludonimbus").unwrap();
    step("mounted, folder and WebDAV user ready");

    let cfg = cfg_of_quark();
    let s = cloud::build_store(&cfg, None, Duration::from_secs(20)).unwrap();
    s.check().unwrap();
    s.write("games/e1/game.json", b"{\"v\":1}").unwrap();
    assert_eq!(s.read("games/e1/game.json").unwrap().as_deref(), Some(&b"{\"v\":1}"[..]));
    s.write("games/e1/game.json", b"{\"v\":22}").unwrap();
    assert_eq!(s.read("games/e1/game.json").unwrap().as_deref(), Some(&b"{\"v\":22}"[..]));
    let names: Vec<String> = s.list("games/e1").unwrap().into_iter().map(|e| e.name).collect();
    assert_eq!(names, ["game.json"], "no temporary files: uploads go straight to the final name");
    step("write, overwrite, read, list");

    // Another device changes files behind this OpenList's cache.
    let on_disk = drive.join("Ludonimbus").join("games").join("e1");
    std::fs::write(on_disk.join("other.json"), b"from another device").unwrap();
    let names: Vec<String> = s.list("games/e1").unwrap().into_iter().map(|e| e.name).collect();
    assert!(names.contains(&"other.json".to_string()), "fresh listing: {names:?}");
    std::fs::write(on_disk.join("game.json"), b"{\"v\":333}").unwrap();
    assert_eq!(s.read("games/e1/game.json").unwrap().as_deref(), Some(&b"{\"v\":333}"[..]), "fresh read");
    // A folder the other device created (its parent's cached listing doesn't have it).
    std::fs::create_dir_all(on_disk.join("snapshots")).unwrap();
    std::fs::write(on_disk.join("snapshots").join("01NEW.json"), b"{}").unwrap();
    let names: Vec<String> = s.list("games/e1/snapshots").unwrap().into_iter().map(|e| e.name).collect();
    assert_eq!(names, ["01NEW.json"], "new folder made elsewhere");
    std::fs::create_dir_all(drive.join("Ludonimbus").join("games").join("e2").join("snapshots")).unwrap();
    std::fs::write(drive.join("Ludonimbus").join("games").join("e2").join("snapshots").join("01X.json"), b"{}").unwrap();
    assert_eq!(s.list("games/e2/snapshots").unwrap().len(), 1, "several new levels made elsewhere");
    assert!(s.list("games/nothing/snapshots").unwrap().is_empty(), "a folder that really doesn't exist is empty");
    step("changes made elsewhere show up (refresh before list / read)");

    let big: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8).collect();
    let src = tmp.path().join("big.zip");
    std::fs::write(&src, &big).unwrap();
    s.upload("games/e1/snapshots/big.zip", &src).unwrap();
    let back = tmp.path().join("back.zip");
    s.download("games/e1/snapshots/big.zip", &back).unwrap();
    assert_eq!(std::fs::read(&back).unwrap(), big);
    s.remove("games/e1/snapshots/big.zip").unwrap();
    step("3 MB upload, download, delete");

    let repo = Repo::new(cloud::build_store(&cfg, None, Duration::from_secs(20)).unwrap());
    for (i, id) in ["01E1A", "01E1B"].iter().enumerate() {
        let z = tmp.path().join(format!("{id}.zip"));
        std::fs::write(&z, id).unwrap();
        repo.upload(&meta(id, (i > 0).then_some("01E1A")), &z).unwrap();
    }
    assert_eq!(repo.list_snapshots("e1").unwrap().len(), 2);
    step("snapshots through the cloud layout");

    // The WebDAV user can't leave its folder.
    assert!(s.read("../outside.json").unwrap_or(None).is_none());

    let server = pid().unwrap();
    openlist::stop();
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(pid(), None);
    assert!(!runs_openlist(server), "nothing is left running");
    // Settings as 1.1.1 left them: whole paths.
    let path = openlist::home().join("data").join("config.json");
    let mut cfg: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let whole = |below: &str| serde_json::json!(openlist::home().join("data").join(below).display().to_string());
    (cfg["temp_dir"], cfg["bleve_dir"]) = (whole("temp"), whole("bleve"));
    (cfg["database"]["db_file"], cfg["log"]["name"]) = (whole("data.db"), whole("log/log.log"));
    std::fs::write(&path, serde_json::to_vec(&cfg).unwrap()).unwrap();
    let run = openlist::ensure_running().unwrap();
    assert!(run.started, "stopped, so it starts again");
    let kept = Api::login(run.port).unwrap().storage(openlist::QUARK_MOUNT).unwrap().expect("the drive is still there");
    assert_eq!(kept["status"], "work");
    let s = cloud::build_store(&cfg_of_quark(), None, Duration::from_secs(20)).unwrap();
    assert_eq!(s.read("games/e1/game.json").unwrap().as_deref(), Some(&b"{\"v\":333}"[..]));
    step("stop, start again with the settings of 1.1.1");

    // For what Steam started: nothing of it may stay.
    let server = pid().unwrap();
    openlist::release_if_started_here();
    std::thread::sleep(Duration::from_millis(1500));
    assert!(!runs_openlist(server), "released");
    step("released at the end of the program that started it");
    openlist::ensure_running().unwrap();

    openlist::forget();
    assert!(openlist::installed(), "the program stays");
    assert!(openlist::webdav_password().is_err(), "passwords are gone");
    step("forget (data and passwords removed)");
    println!("ALL CHECKS PASSED in {:.1} s", t.elapsed().as_secs_f64());
}

fn cfg_of_quark() -> CloudConfig {
    CloudConfig::Quark { folder: "Ludonimbus".into() }
}

fn runs_openlist(pid: u32) -> bool {
    // On Linux one that ended stays a process until its parent asks for it,
    // without a command line.
    let cmdline = std::path::PathBuf::from(format!("/proc/{pid}/cmdline"));
    if cfg!(windows) {
        ludonimbus_core::process::pid_alive(pid)
    } else {
        std::fs::read(cmdline).is_ok_and(|c| !c.is_empty())
    }
}

/// With sign-ins that aren't any: it has to be Quark and Baidu's token
/// service that say so. A name OpenList can't look up or a certificate it
/// can't check ends in another error.
#[test]
#[ignore]
fn openlist_reaches_quark_and_baidu() {
    let tmp = tempfile::tempdir().unwrap();
    std::env::set_var("LUDONIMBUS_HOME", tmp.path().join("home"));
    install();
    let quark = format!("{:#}", openlist::connect_quark("__pus=none", "Ludonimbus").unwrap_err());
    println!("Quark: {quark}");
    let baidu = format!("{:#}", openlist::connect_baidu("none", "Ludonimbus").unwrap_err());
    println!("Baidu: {baidu}");
    openlist::forget();
    for said in [&quark, &baidu] {
        for network in ["dial tcp", "lookup", "no such host", "x509", "certificate", "tls", "timeout", "deadline"] {
            assert!(!said.to_lowercase().contains(network), "{said}");
        }
    }
    assert!(openlist::is_login_error(&quark), "{quark}");
}
