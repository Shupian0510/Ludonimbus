//! Game files already in the user's cloud, in the clouds with folders: a
//! local folder and a real WebDAV server (`dav-server`, in memory), one that
//! gives parts of files and one that doesn't. The game's files are found by
//! content under any name, a backup points at them, a restore downloads them
//! with its progress and stops when asked, and nothing there is written.

mod common;

use hyper::body::Incoming;
use ludonimbus_core::cloud::local::LocalFolder;
use ludonimbus_core::cloud::store::{Entry, ReadOnly, Store};
use ludonimbus_core::cloud::webdav::WebDav;
use ludonimbus_core::config::{DeviceConfig, GameEntry};
use ludonimbus_core::gamebackup::backup::{self, BackupOptions, Outcome};
use ludonimbus_core::gamebackup::chunker::Params;
use ludonimbus_core::gamebackup::copies::{self, CloudFile, GameFile};
use ludonimbus_core::gamebackup::restore::{self, Targets};
use ludonimbus_core::gamebackup::{components, is_cancelled, ExternalSetting};
use rand::{RngCore, SeedableRng};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const MB: usize = 1 << 20;

fn random(len: usize, seed: u64) -> Vec<u8> {
    let mut v = vec![0u8; len];
    rand::rngs::StdRng::seed_from_u64(seed).fill_bytes(&mut v);
    v
}

fn write(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

/// An in-memory WebDAV server; without `parts` it answers every GET with the
/// whole file.
fn dav(parts: bool) -> WebDav {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        tokio::runtime::Runtime::new().unwrap().block_on(async move {
            let handler =
                dav_server::DavHandler::builder().filesystem(dav_server::memfs::MemFs::new()).locksystem(dav_server::fakels::FakeLs::new()).build_handler();
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            tx.send(listener.local_addr().unwrap().port()).unwrap();
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                let handler = handler.clone();
                tokio::spawn(async move {
                    let service = hyper::service::service_fn(move |mut req: hyper::Request<Incoming>| {
                        let handler = handler.clone();
                        if !parts {
                            req.headers_mut().remove("range");
                        }
                        async move { Ok::<_, hyper::Error>(handler.handle(common::whole(req).await?).await) }
                    });
                    let _ = hyper::server::conn::http1::Builder::new().serve_connection(hyper_util::rt::TokioIo::new(stream), service).await;
                });
            }
        });
    });
    WebDav::new(&format!("http://127.0.0.1:{}/", rx.recv().unwrap()), "player", "secret", "", Duration::from_secs(10)).unwrap()
}

/// The folder the cloud is in may hold the game too, and folders nobody may list.
#[test]
fn a_file_is_no_copy_of_itself() {
    let tmp = tempfile::tempdir().unwrap();
    let drive = tmp.path();
    let disc = random(2 * MB, 1);
    write(&drive.join("Games/Zelda/disc.iso"), &disc);
    write(&drive.join("Copies/disc.iso"), &disc);
    let files = [GameFile { logical: "disc".into(), path: drive.join("Games/Zelda/disc.iso"), size: disc.len() as u64 }];
    let there = copies::under(&ReadOnly(LocalFolder::new(drive.to_path_buf())), "", MB as u64, &AtomicBool::new(false)).unwrap();
    assert_eq!(there.len(), 2);
    let copy = CloudFile { path: "Copies/disc.iso".into(), size: disc.len() as u64 };
    assert_eq!(copies::not_own(there, drive, &files), [copy]);
}

/// A cloud with a folder nobody may list.
struct Locked(LocalFolder);
impl Store for Locked {
    fn kind(&self) -> &'static str {
        "locked"
    }
    fn label(&self) -> String {
        "locked".into()
    }
    fn check(&self) -> anyhow::Result<()> {
        Ok(())
    }
    fn list(&self, dir: &str) -> anyhow::Result<Vec<Entry>> {
        anyhow::ensure!(!dir.ends_with("System Volume Information"), "access denied");
        self.0.list(dir)
    }
    fn read(&self, path: &str) -> anyhow::Result<Option<Vec<u8>>> {
        self.0.read(path)
    }
    fn download(&self, path: &str, dest: &Path) -> anyhow::Result<()> {
        self.0.download(path, dest)
    }
    fn write(&self, _: &str, _: &[u8]) -> anyhow::Result<()> {
        unreachable!()
    }
    fn upload(&self, _: &str, _: &Path) -> anyhow::Result<()> {
        unreachable!()
    }
    fn remove(&self, _: &str) -> anyhow::Result<()> {
        unreachable!()
    }
}

#[test]
fn a_folder_that_may_not_be_listed_is_left_out() {
    let tmp = tempfile::tempdir().unwrap();
    write(&tmp.path().join("System Volume Information/x"), &random(MB, 1));
    write(&tmp.path().join("Games/disc.iso"), &random(MB, 2));
    let cloud = Locked(LocalFolder::new(tmp.path().to_path_buf()));
    let go = AtomicBool::new(false);
    assert_eq!(copies::under(&cloud, "", MB as u64, &go).unwrap(), [CloudFile { path: "Games/disc.iso".into(), size: MB as u64 }]);
    assert!(copies::under(&cloud, "System Volume Information", 1, &go).is_err(), "the chosen one");
}

/// `store` is the user's cloud, `tmp` this test's own folder.
fn game_files_in(cloud: impl Store, tmp: &Path, parts: bool) {
    let outside = ReadOnly(cloud);
    let store: &dyn Store = &outside.0;
    let disc = random(3 * MB, 1);
    let movie = random(2 * MB, 2);
    // The same size, the same start and end; another file.
    let mut patched = disc.clone();
    patched[3 * MB / 2 - 10] ^= 1;
    let put = |path: &str, data: &[u8]| {
        write(&tmp.join("up"), data);
        store.upload(path, &tmp.join("up")).unwrap();
    };
    put("Games/Zelda (Europe).iso", &disc);
    put("Games/old/disc.iso", &patched);
    put("Games/old/movie.bik", &movie);
    store.write("Games/notes.txt", b"not a game file").unwrap();

    let root = tmp.join("Zelda");
    write(&root.join("game.exe"), &random(50_000, 3));
    write(&root.join("data/disc.iso"), &disc);
    write(&root.join("data/movie.bik"), &movie);
    let g = GameEntry { key: "zelda".into(), name: "Zelda".into(), exe: Some(root.join("game.exe")), ..Default::default() };
    let files: Vec<GameFile> = components::plan(&g, &components::Options::default())
        .unwrap()
        .into_iter()
        .flat_map(|c| c.files)
        .filter(|f| f.size >= MB as u64)
        .map(Into::into)
        .collect();
    let at = |name: &str| files.iter().find(|f| f.path.ends_with(name)).unwrap().logical.clone();
    let go = AtomicBool::new(false);

    // Below a folder, and file by file.
    let there = copies::under(store, "Games", MB as u64, &go).unwrap();
    let mut paths: Vec<&str> = there.iter().map(|c| c.path.as_str()).collect();
    paths.sort();
    assert_eq!(paths, ["Games/Zelda (Europe).iso", "Games/old/disc.iso", "Games/old/movie.bik"]);
    assert_eq!(copies::under(store, "", MB as u64, &go).unwrap().len(), 3);
    let chosen = |paths: &[&str]| copies::at(store, &paths.iter().map(|p| p.to_string()).collect::<Vec<_>>()).unwrap();
    assert_eq!(chosen(&["Games/old/movie.bik", "Games/gone.iso", "Games/old"]), [CloudFile { path: "Games/old/movie.bik".into(), size: 2 * MB as u64 }]);

    let found = copies::find_in(store, &files, &there, &go).unwrap();
    if !parts {
        // Nothing but the name and the size to go by.
        assert_eq!(found, BTreeMap::from([(at("disc.iso"), "Games/old/disc.iso".into()), (at("movie.bik"), "Games/old/movie.bik".into())]));
        assert!(copies::find_in(store, &files, &chosen(&["Games/Zelda (Europe).iso"]), &go).unwrap().is_empty());
        return;
    }
    assert_eq!(found, BTreeMap::from([(at("disc.iso"), "Games/Zelda (Europe).iso".into()), (at("movie.bik"), "Games/old/movie.bik".into())]));
    assert!(copies::find_in(store, &files, &chosen(&["Games/old/disc.iso"]), &go).unwrap().is_empty(), "the name isn't enough");
    let stopped = AtomicBool::new(true);
    assert!(is_cancelled(&copies::find_in(store, &files, &there, &stopped).unwrap_err()));
    assert!(is_cancelled(&copies::under(store, "", 1, &stopped).unwrap_err()));

    // Backed up without uploading them, and restored from there.

    std::fs::create_dir_all(tmp.join("cloud")).unwrap();
    let own = LocalFolder::new(tmp.join("cloud"));
    let external = found.into_iter().map(|(k, v)| (k, ExternalSetting { cloud: Some(v), attachment: None })).collect();
    let opts = BackupOptions { threads: 2, params: Params::tiny(), external, ..Default::default() };
    let device = DeviceConfig { id: "a".into(), name: "PC".into() };
    let out = backup::backup_with(&own, Some(&outside), &g, &device, &opts, &go, &|_| {}).unwrap();
    let Outcome::Created { version, kept_outside: 2, uploaded_instead, .. } = out else { panic!("a new version with both files outside") };
    assert!(uploaded_instead.is_empty() && version.stored_size < 100_000);
    let to = |dir: &Path| Targets { program: dir.to_path_buf(), restore_program: true, ..Default::default() };
    let back = tmp.join("back");
    restore::restore_with(&own, Some(&outside), "zelda", &version, &to(&back), 2, &go, &|_| {}).unwrap();
    assert!(std::fs::read(back.join("data/disc.iso")).unwrap() == disc && std::fs::read(back.join("data/movie.bik")).unwrap() == movie);

    // How far a download got is told, and it stops on the way.
    let dest = tmp.join("part");
    let seen = std::cell::RefCell::new(Vec::new());
    let stop = outside.download_while("Games/Zelda (Europe).iso", &dest, &|n| {
        seen.borrow_mut().push(n);
        anyhow::ensure!(n < MB as u64, "enough");
        Ok(())
    });
    assert!(stop.unwrap_err().to_string().contains("enough"));
    assert!(seen.borrow().len() > 2 && seen.borrow().windows(2).all(|w| w[0] <= w[1]) && *seen.borrow().last().unwrap() < 3 * MB as u64);
    let cancel = AtomicBool::new(false);
    let err = restore::restore_with(&own, Some(&outside), "zelda", &version, &to(&tmp.join("stopped")), 2, &cancel, &|p| {
        if p.phase == "copying" {
            cancel.store(true, Ordering::SeqCst);
        }
    });
    assert!(is_cancelled(&err.unwrap_err()));

    // The user's files are only read.
    assert!(outside.write("Games/x", b"x").is_err() && outside.upload("Games/x", &dest).is_err() && outside.remove("Games/notes.txt").is_err());
    assert_eq!(store.read("Games/notes.txt").unwrap().unwrap(), b"not a game file");
    assert!(outside.download_while("Games/gone.iso", &dest, &|_| Ok(())).is_err());
}

#[test]
fn game_files_already_in_the_cloud() {
    let tmp = tempfile::tempdir().unwrap();
    std::env::set_var("LUDONIMBUS_HOME", tmp.path().join("home"));
    let dir = |name: &str| {
        let d = tmp.path().join(name);
        std::fs::create_dir_all(&d).unwrap();
        d
    };
    game_files_in(LocalFolder::new(dir("drive")), &dir("local"), true);
    game_files_in(dav(true), &dir("dav"), true);
    game_files_in(dav(false), &dir("dav-whole"), false);
}
