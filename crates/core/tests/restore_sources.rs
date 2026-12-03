//! A restore's big files from copies the user chooses: on this device or in
//! their cloud, told by content under any name, instead of downloading them
//! from the backup or where the backup points. A wrong copy of the right
//! size is refused, before or at the latest when it would take the file's place.

use ludonimbus_core::cloud::local::LocalFolder;
use ludonimbus_core::cloud::store::{Entry, ReadOnly, Store};
use ludonimbus_core::config::{DeviceConfig, GameEntry};
use ludonimbus_core::gamebackup::backup::{self, BackupOptions, Outcome};
use ludonimbus_core::gamebackup::chunker::Params;
use ludonimbus_core::gamebackup::copies::{self, CloudFile};
use ludonimbus_core::gamebackup::format::{Manifest, Summary};
use ludonimbus_core::gamebackup::restore::{self, Targets};
use ludonimbus_core::gamebackup::sources::{self, Source};
use ludonimbus_core::gamebackup::{is_cancelled, remote, ExternalSetting};
use rand::{RngCore, SeedableRng};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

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

fn to(dir: &Path) -> Targets {
    Targets { program: dir.to_path_buf(), restore_program: true, ..Default::default() }
}

/// A cloud that gives whole files only.
struct Whole(LocalFolder);
impl Store for Whole {
    fn kind(&self) -> &'static str {
        "whole"
    }
    fn label(&self) -> String {
        "whole".into()
    }
    fn check(&self) -> anyhow::Result<()> {
        Ok(())
    }
    fn list(&self, dir: &str) -> anyhow::Result<Vec<Entry>> {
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
fn big_files_come_from_the_copies_chosen() {
    let tmp = tempfile::tempdir().unwrap();
    std::env::set_var("LUDONIMBUS_HOME", tmp.path().join("home"));
    let dir = |name: &str| {
        let d = tmp.path().join(name);
        std::fs::create_dir_all(&d).unwrap();
        d
    };
    let drive = dir("drive");
    let store = LocalFolder::new(dir("backups"));
    let outside = ReadOnly(LocalFolder::new(drive.clone()));
    let whole = ReadOnly(Whole(LocalFolder::new(drive.clone())));
    let go = AtomicBool::new(false);

    // The disc is uploaded, the movie points at its copy in the cloud.
    let root = tmp.path().join("games/Zelda");
    let disc = random(9 * MB, 1);
    let movie = random(2 * MB, 2);
    let small = random(50_000, 3);
    write(&root.join("game.exe"), &small);
    write(&root.join("data/disc.iso"), &disc);
    write(&root.join("data/movie.bik"), &movie);
    write(&drive.join("Games/movie.bik"), &movie);
    let g = GameEntry { key: "zelda".into(), name: "Zelda".into(), exe: Some(root.join("game.exe")), ..Default::default() };
    let params = Params { min: 64 * 1024, avg: 256 * 1024, max: MB, ..Params::default() };
    let movie_at = "{program}/data/movie.bik".to_string();
    let external = BTreeMap::from([(movie_at.clone(), ExternalSetting { cloud: Some("Games/movie.bik".into()), attachment: None })]);
    let opts = BackupOptions { threads: 2, params, external, ..Default::default() };
    let device = DeviceConfig { id: "a".into(), name: "PC".into() };
    let out = backup::backup_with(&store, Some(&outside), &g, &device, &opts, &go, &|_| {}).unwrap();
    let Outcome::Created { version, kept_outside: 1, .. } = out else { panic!("a new version with the movie outside") };
    let m: Manifest = remote::read_manifest(&store, "zelda", &version).unwrap();
    let disc_at = m.components.iter().flat_map(|c| &c.files).find(|f| f.p.ends_with("disc.iso")).unwrap().p.clone();

    let list =
        |v: &Summary, t: &Targets| sources::list(&store, Some(&outside), "zelda", v, t).unwrap().into_iter().map(|f| (f.name, f.source)).collect::<Vec<_>>();
    let back = tmp.path().join("back");
    assert_eq!(list(&version, &to(&back)), [("disc.iso".into(), Source::Backup), ("movie.bik".into(), Source::Cloud)]);

    // The movie moved: it is asked for, first.
    std::fs::remove_file(drive.join("Games/movie.bik")).unwrap();
    write(&drive.join("Films/intro (EU).bik"), &movie);
    write(&drive.join("Films/movie.bik"), &random(2 * MB, 8));
    assert_eq!(list(&version, &to(&back)), [("movie.bik".into(), Source::User), ("disc.iso".into(), Source::Backup)]);

    // In the cloud: by content, whatever they are called.
    let wanted = sources::wanted(&store, "zelda", &version, &to(&back)).unwrap();
    assert!(wanted.iter().all(|w| !w.pieces.is_empty() && w.pieces.iter().all(|p| p.from + p.len <= w.size)));
    assert!(wanted.iter().find(|w| w.logical == disc_at).unwrap().pieces.len() == 3);
    write(&drive.join("ISO/Zelda (Europe).iso"), &disc);
    // The right size and start, another file.
    let mut other = random(9 * MB, 4);
    other[..4 * MB].copy_from_slice(&disc[..4 * MB]);
    write(&drive.join("ISO/disc.iso"), &other);
    let there = copies::under(&outside, "", MB as u64, &go).unwrap();
    assert_eq!(there.len(), 4);
    let found = sources::find_in_cloud(&outside, &wanted, &there, None, &go).unwrap();
    assert_eq!(found, BTreeMap::from([(disc_at.clone(), "ISO/Zelda (Europe).iso".into()), (movie_at.clone(), "Films/intro (EU).bik".into())]));
    assert!(is_cancelled(&sources::find_in_cloud(&outside, &wanted, &there, None, &AtomicBool::new(true)).unwrap_err()));
    // Where nothing can be compared: the same name, or the only one of its
    // size that was chosen for that file.
    let by_name = sources::find_in_cloud(&whole, &wanted, &there, None, &go).unwrap();
    assert_eq!(by_name, BTreeMap::from([(disc_at.clone(), "ISO/disc.iso".into()), (movie_at.clone(), "Films/movie.bik".into())]));
    let one = [CloudFile { path: "ISO/Zelda (Europe).iso".into(), size: disc.len() as u64 }];
    assert!(sources::find_in_cloud(&whole, &wanted, &one, None, &go).unwrap().is_empty());
    assert_eq!(sources::find_in_cloud(&whole, &wanted, &one, Some(&disc_at), &go).unwrap().len(), 1);

    // On this device: by its whole content.
    let downloads = tmp.path().join("Downloads");
    write(&downloads.join("my copy.bin"), &disc);
    write(&downloads.join("disc.iso"), &other);
    write(&downloads.join("notes.txt"), b"x");
    let paths = ["disc.iso", "notes.txt", "gone", "my copy.bin"].map(|n| downloads.join(n));
    assert_eq!(sources::find_here(&wanted, &paths, &go).unwrap(), BTreeMap::from([(disc_at.clone(), downloads.join("my copy.bin"))]));
    assert!(is_cancelled(&sources::find_here(&wanted, &paths, &AtomicBool::new(true)).unwrap_err()));

    // A restore from the backup that was stopped halfway, for later.
    let halfway = tmp.path().join("halfway");
    let stop = AtomicBool::new(false);
    let moved = Targets { from_cloud: BTreeMap::from([(movie_at.clone(), "Films/intro (EU).bik".into())]), ..to(&halfway) };
    let downloading = |p: &restore::Progress| stop.store(p.phase == "downloading" || stop.load(Ordering::SeqCst), Ordering::SeqCst);
    let err = restore::restore_with(&store, Some(&outside), "zelda", &version, &moved, 2, &stop, &downloading).unwrap_err();
    assert!(is_cancelled(&err), "{err:#}");
    assert!(std::fs::read(halfway.join("data/disc.iso")).unwrap() != disc);

    // None of the disc's chunks is downloaded when a copy of it is chosen: they are gone.
    let exe_chunk = m.components.iter().flat_map(|c| &c.chunks).find(|c| c.s == small.len() as u64).unwrap().h.clone();
    for c in m.components.iter().flat_map(|c| &c.chunks).filter(|c| c.h != exe_chunk) {
        let _ = std::fs::remove_file(tmp.path().join("backups").join(remote::chunk_path(&c.h)));
    }
    let run = |dir: &Path, t: Targets| {
        restore::restore_with(&store, Some(&outside), "zelda", &version, &t, 2, &go, &|_| {}).map(|(_, r)| {
            assert!(std::fs::read(dir.join("data/disc.iso")).unwrap() == disc && std::fs::read(dir.join("data/movie.bik")).unwrap() == movie);
            assert!(std::fs::read(dir.join("game.exe")).unwrap() == small);
            r
        })
    };
    let from_cloud = |disc: &str| BTreeMap::from([(disc_at.clone(), disc.to_string()), (movie_at.clone(), "Films/intro (EU).bik".to_string())]);

    // From the cloud; a wrong one, or one that is gone, never takes its place.
    let wrong = tmp.path().join("wrong");
    let err = run(&wrong, Targets { from_cloud: from_cloud("ISO/disc.iso"), ..to(&wrong) }).unwrap_err();
    assert!(format!("{err:#}").contains("disc.iso"), "{err:#}");
    assert!(!wrong.join("data/disc.iso").exists() && std::fs::read_dir(wrong.join("data")).unwrap().count() <= 1);
    let err = run(&wrong, Targets { from_cloud: from_cloud("ISO/gone.iso"), ..to(&wrong) }).unwrap_err();
    assert!(format!("{err:#}").contains("disc.iso"), "{err:#}");
    let cloud = tmp.path().join("cloud-copies");
    let r = run(&cloud, Targets { from_cloud: from_cloud("ISO/Zelda (Europe).iso"), ..to(&cloud) }).unwrap();
    assert_eq!((r.files, r.kept), (3, 0));
    // Over what a restore from the backup had begun.
    run(&halfway, Targets { from_cloud: from_cloud("ISO/Zelda (Europe).iso"), ..to(&halfway) }).unwrap();

    // From this device and the cloud together. A copy chosen for a file that
    // is in its place already isn't looked at.
    let both = tmp.path().join("both");
    let t = Targets {
        provided: BTreeMap::from([(disc_at.clone(), downloads.join("my copy.bin"))]),
        from_cloud: BTreeMap::from([(movie_at.clone(), "Films/intro (EU).bik".into())]),
        ..to(&both)
    };
    run(&both, t.clone()).unwrap();
    std::fs::remove_file(downloads.join("my copy.bin")).unwrap();
    assert_eq!(run(&both, t).unwrap().kept, 3);
    assert!(std::fs::read(drive.join("ISO/Zelda (Europe).iso")).unwrap() == disc, "the copies stay as they are");
}
