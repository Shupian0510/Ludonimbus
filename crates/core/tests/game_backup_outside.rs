//! Game files kept outside the chunks (format 3), against a local "drive":
//! a disc image already in the user's drive and a movie kept by its hash
//! alone, with a small attachment. Backing up uploads neither; a copy in the
//! drive that differs is uploaded instead. Restoring downloads the one in
//! the drive, asks for the other and checks what it is given; the attachment
//! comes back as it was; cleaning up keeps it while a version uses it.

use ludonimbus_core::cloud::local::LocalFolder;
use ludonimbus_core::cloud::store::Store;
use ludonimbus_core::config::{DeviceConfig, GameEntry};
use ludonimbus_core::gamebackup::backup::{self, BackupOptions, Outcome};
use ludonimbus_core::gamebackup::chunker::Params;
use ludonimbus_core::gamebackup::format::{Summary, FORMAT, PLAIN_FORMAT};
use ludonimbus_core::gamebackup::restore::{self, Targets};
use ludonimbus_core::gamebackup::{components, remote, sources, ExternalSetting};
use rand::{RngCore, SeedableRng};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime};

fn write(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

fn random(len: usize, seed: u64) -> Vec<u8> {
    let mut v = vec![0u8; len];
    rand::rngs::StdRng::seed_from_u64(seed).fill_bytes(&mut v);
    v
}

fn device() -> DeviceConfig {
    DeviceConfig { id: "a".into(), name: "PC-a".into() }
}

fn back_up(store: &dyn Store, outside: &dyn Store, g: &GameEntry, external: &BTreeMap<String, ExternalSetting>) -> Outcome {
    let opts = BackupOptions { threads: 2, params: Params::tiny(), keep: None, external: external.clone(), ..Default::default() };
    backup::backup_with(store, Some(outside), g, &device(), &opts, &AtomicBool::new(false), &|_| {}).unwrap()
}

fn to(dir: &Path, provided: &[(&str, &Path)]) -> Targets {
    Targets {
        program: dir.to_path_buf(),
        restore_program: true,
        content: None,
        provided: provided.iter().map(|(k, v)| (k.to_string(), v.to_path_buf())).collect(),
        ..Default::default()
    }
}

fn restore_to(store: &dyn Store, outside: &dyn Store, s: &Summary, t: &Targets) -> anyhow::Result<restore::Report> {
    restore::restore_with(store, Some(outside), "zelda", s, t, 2, &AtomicBool::new(false), &|_| {}).map(|(_, r)| r)
}

/// Make every chunk look written two days ago: cleaning up leaves the
/// chunks of the last day alone.
fn age_chunks(cloud: &Path) {
    for e in std::fs::read_dir(cloud.join(remote::chunks_dir())).unwrap().flatten() {
        let f = std::fs::File::options().write(true).open(e.path()).unwrap();
        f.set_modified(SystemTime::now() - Duration::from_secs(48 * 3600)).unwrap();
    }
}

#[test]
fn game_files_kept_outside_the_chunks() {
    let tmp = tempfile::tempdir().unwrap();
    std::env::set_var("LUDONIMBUS_HOME", tmp.path().join("home"));
    // The user's drive: Ludonimbus's folder in it, and the game's disc image elsewhere in it.
    let drive = tmp.path().join("drive");
    std::fs::create_dir_all(drive.join("Ludonimbus")).unwrap();
    let store = LocalFolder::new(drive.join("Ludonimbus"));
    let outside = LocalFolder::new(drive.clone());

    let root = tmp.path().join("games/Zelda");
    let disc = random(300_000, 1);
    let movie = random(200_000, 2);
    write(&root.join("game.exe"), &random(50_000, 3));
    write(&root.join("data/disc.iso"), &disc);
    write(&root.join("data/movie.bik"), &movie);
    write(&drive.join("Games/Zelda/disc.iso"), &disc);
    let link = tmp.path().join("movie.torrent");
    write(&link, b"d8:announce14:udp://example4:infod4:name9:movie.bikee");
    let g = GameEntry { key: "zelda".into(), name: "Zelda".into(), exe: Some(root.join("game.exe")), ..Default::default() };

    // The files' places in the backup.
    let planned = components::plan(&g, &components::Options::default()).unwrap();
    let logical = |name: &str| planned.iter().flat_map(|c| &c.files).find(|f| f.abs.ends_with(name)).unwrap().logical.clone();
    let (disc_at, movie_at) = (logical("disc.iso"), logical("movie.bik"));
    let mut external = BTreeMap::new();
    external.insert(disc_at.clone(), ExternalSetting { cloud: Some("Games/Zelda/disc.iso".into()), attachment: None });
    external.insert(movie_at.clone(), ExternalSetting { cloud: None, attachment: Some(link.clone()) });

    // Neither big file is uploaded; the version needs format 3.
    let v1 = match back_up(&store, &outside, &g, &external) {
        Outcome::Created { version, kept_outside, uploaded_instead, .. } => {
            assert_eq!((kept_outside, uploaded_instead.len()), (2, 0));
            version
        }
        Outcome::Unchanged { .. } => panic!("expected a new version"),
    };
    assert_eq!(v1.format, FORMAT);
    assert!(v1.stored_size < 100_000, "only the program and the attachment are stored: {}", v1.stored_size);
    let m = remote::read_manifest(&store, "zelda", &v1).unwrap();
    let file = |at: &str| m.components.iter().flat_map(|c| &c.files).find(|f| f.p == at).unwrap().clone();
    assert_eq!(file(&disc_at).x.unwrap().cloud.as_deref(), Some("Games/Zelda/disc.iso"));
    let attached = file(&movie_at).x.unwrap().attachment.unwrap();
    assert_eq!((attached.name.as_str(), attached.size), ("movie.torrent", std::fs::metadata(&link).unwrap().len()));
    assert_eq!(file(&movie_at).h, restore::hash_file(&root.join("data/movie.bik")).unwrap());
    assert!(matches!(back_up(&store, &outside, &g, &external), Outcome::Unchanged { .. }), "nothing changed");

    // Restoring: the disc comes from the drive, the movie only from the user.
    let r1 = tmp.path().join("restored1");
    let needed = sources::needs(&store, Some(&outside), "zelda", &v1, &to(&r1, &[])).unwrap();
    assert_eq!(needed.iter().map(|n| n.logical.as_str()).collect::<Vec<_>>(), vec![movie_at.as_str()]);
    assert_eq!(needed[0].attachment.as_ref(), Some(&attached));
    let without_drive = sources::needs(&store, None, "zelda", &v1, &to(&r1, &[])).unwrap();
    assert_eq!(without_drive.len(), 2, "without the drive, the disc is needed too");
    let err = restore_to(&store, &outside, &v1, &to(&r1, &[])).unwrap_err();
    assert!(format!("{err:#}").contains("movie.bik"), "{err:#}");
    // The attachment comes back as it was.
    let got = restore::fetch_attachment(&store, &attached, &tmp.path().join("attachments")).unwrap();
    assert_eq!(std::fs::read(&got).unwrap(), std::fs::read(&link).unwrap());
    // A wrong file is refused before it takes the movie's place.
    let wrong = tmp.path().join("other.bik");
    write(&wrong, &random(200_000, 9));
    let err = restore_to(&store, &outside, &v1, &to(&r1, &[(&movie_at, &wrong)])).unwrap_err();
    assert!(format!("{err:#}").contains("other.bik"), "{err:#}");
    assert!(!r1.join("data/movie.bik").exists());
    // The right one.
    let picked = tmp.path().join("Downloads/movie.bik");
    write(&picked, &movie);
    let rep = restore_to(&store, &outside, &v1, &to(&r1, &[(&movie_at, &picked)])).unwrap();
    assert_eq!((rep.files, rep.kept), (1, 2), "what the refused try wrote (the program, the disc) stays");
    for f in ["game.exe", "data/disc.iso", "data/movie.bik"] {
        assert_eq!(std::fs::read(r1.join(f)).unwrap(), std::fs::read(root.join(f)).unwrap(), "{f}");
    }
    assert!(sources::needs(&store, Some(&outside), "zelda", &v1, &to(&r1, &[])).unwrap().is_empty(), "in place now");

    // The copy in the drive changed: the disc is uploaded this time.
    write(&drive.join("Games/Zelda/disc.iso"), &random(310_000, 4));
    let v2 = match back_up(&store, &outside, &g, &external) {
        Outcome::Created { version, kept_outside, uploaded_instead, .. } => {
            assert_eq!(kept_outside, 1);
            assert_eq!(uploaded_instead, vec![disc_at.clone()]);
            version
        }
        Outcome::Unchanged { .. } => panic!("expected a new version"),
    };
    let r2 = tmp.path().join("restored2");
    restore_to(&store, &outside, &v2, &to(&r2, &[(&movie_at, &picked)])).unwrap();
    assert_eq!(std::fs::read(r2.join("data/disc.iso")).unwrap(), disc);

    // Cleaning up keeps the attachment while a version uses it, and lets it go after.
    let cloud_dir: PathBuf = drive.join("Ludonimbus");
    remote::delete_version(&store, "zelda", &v1.id).unwrap();
    age_chunks(&cloud_dir);
    remote::collect_garbage(&store, ("a", "PC-a"), None, &|_, _| {}).unwrap();
    assert!(remote::list_chunks(&store).unwrap().contains_key(&attached.id), "v2 still uses the attachment");
    let v3 = match back_up(&store, &outside, &g, &BTreeMap::new()) {
        Outcome::Created { version, kept_outside, .. } => {
            assert_eq!(kept_outside, 0);
            version
        }
        Outcome::Unchanged { .. } => panic!("expected a new version"),
    };
    assert_eq!(v3.format, PLAIN_FORMAT, "nothing outside: the format older builds read");
    remote::delete_version(&store, "zelda", &v2.id).unwrap();
    age_chunks(&cloud_dir);
    remote::collect_garbage(&store, ("a", "PC-a"), None, &|_, _| {}).unwrap();
    assert!(!remote::list_chunks(&store).unwrap().contains_key(&attached.id), "no version uses it any more");
    let r3 = tmp.path().join("restored3");
    restore_to(&store, &outside, &v3, &to(&r3, &[])).unwrap();
    assert_eq!(std::fs::read(r3.join("data/movie.bik")).unwrap(), movie);
}
