//! Files of the user's own Google Drive that they picked for a game backup,
//! against a small fake Drive: what was picked is told by content, a backup
//! points at it instead of uploading it, a restore downloads it by its id
//! (renamed since, going on where the connection broke off), and one that
//! changed or went away is uploaded or asked for.

use ludonimbus_core::cloud::gdrive::{GoogleDrive, Picked, PickedFiles};
use ludonimbus_core::cloud::local::LocalFolder;
use ludonimbus_core::cloud::oauth::GoogleClient;
use ludonimbus_core::cloud::store::Store;
use ludonimbus_core::config::{DeviceConfig, GameEntry};
use ludonimbus_core::gamebackup::backup::{self, BackupOptions, Outcome};
use ludonimbus_core::gamebackup::chunker::Params;
use ludonimbus_core::gamebackup::restore::{self, Targets};
use ludonimbus_core::gamebackup::{components, copies, is_cancelled, sources, ExternalSetting};
use md5::{Digest, Md5};
use rand::{RngCore, SeedableRng};
use serde_json::json;
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

struct File {
    name: String,
    mime: &'static str,
    data: Vec<u8>,
    trashed: bool,
}

#[derive(Default)]
struct Drive {
    files: HashMap<String, File>,
    /// The next download is cut off after so many bytes.
    cut: Option<usize>,
    /// "path Range" of every download.
    downloads: Vec<String>,
}

fn md5hex(b: &[u8]) -> String {
    Md5::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

fn respond(mut s: TcpStream, status: &str, body: &[u8], send: usize) {
    let head = format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    let _ = s.write_all(head.as_bytes());
    let _ = s.write_all(&body[..send.min(body.len())]);
    let _ = s.flush();
}

fn serve(s: TcpStream, drive: &Mutex<Drive>) {
    let mut lines = BufReader::new(s.try_clone().unwrap()).lines().map_while(Result::ok);
    let Some(first) = lines.next() else { return };
    let head: Vec<String> = lines.take_while(|l| !l.is_empty()).collect();
    let range = head.iter().find_map(|l| l.to_lowercase().strip_prefix("range: bytes=").map(|r| r.trim_end_matches('-').parse::<usize>().unwrap()));
    let target = first.split(' ').nth(1).unwrap();
    let url = url::Url::parse(&format!("http://drive{target}")).unwrap();
    assert!(first.starts_with("GET "), "only reads: {first}");
    assert!(url.query().unwrap_or_default().contains("supportsAllDrives=true"), "{first}");
    let id = url.path().rsplit('/').next().unwrap().to_string();
    let mut d = drive.lock().unwrap();
    let Some(f) = d.files.get(&id) else { return respond(s, "404 Not Found", b"{}", 2) };
    if url.query().unwrap().contains("alt=media") {
        let from = range.unwrap_or(0);
        let body = f.data[from..].to_vec();
        d.downloads.push(format!("{id} {from}"));
        let send = d.cut.take().unwrap_or(body.len());
        drop(d);
        return respond(s, if range.is_some() { "206 Partial Content" } else { "200 OK" }, &body, send);
    }
    let mut v = json!({ "id": id, "name": f.name, "mimeType": f.mime, "trashed": f.trashed, "modifiedTime": "2026-12-01T00:00:00.000Z" });
    if f.mime == "application/octet-stream" {
        v["size"] = json!(f.data.len().to_string());
        v["md5Checksum"] = json!(md5hex(&f.data));
    }
    let body = v.to_string().into_bytes();
    drop(d);
    respond(s, "200 OK", &body, body.len());
}

fn start() -> (PickedFiles, Arc<Mutex<Drive>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let drive = Arc::new(Mutex::new(Drive::default()));
    let st = drive.clone();
    std::thread::spawn(move || {
        for s in listener.incoming().flatten() {
            let st = st.clone();
            std::thread::spawn(move || serve(s, &st));
        }
    });
    let client = GoogleClient { id: "client-id".into(), secret: String::new() };
    let google = GoogleDrive::new(client, "refresh-token".into(), "Ludonimbus".into(), Duration::from_secs(10))
        .with_servers(&base, &base, |_| Ok(("token".into(), 3600)));
    (PickedFiles::new(google), drive)
}

fn write(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

fn random(len: usize, seed: u64) -> Vec<u8> {
    let mut v = vec![0u8; len];
    rand::rngs::StdRng::seed_from_u64(seed).fill_bytes(&mut v);
    v
}

fn to(dir: &Path) -> Targets {
    Targets { program: dir.to_path_buf(), restore_program: true, ..Default::default() }
}

#[test]
fn picked_files_of_google_drive() {
    let tmp = tempfile::tempdir().unwrap();
    std::env::set_var("LUDONIMBUS_HOME", tmp.path().join("home"));
    let (picked, drive) = start();
    let put = |id: &str, name: &str, mime: &'static str, data: &[u8]| {
        drive.lock().unwrap().files.insert(id.into(), File { name: name.into(), mime, data: data.to_vec(), trashed: false });
    };
    const BYTES: &str = "application/octet-stream";

    let root = tmp.path().join("games/Zelda");
    let disc = random(900_000, 1);
    write(&root.join("game.exe"), &random(50_000, 3));
    write(&root.join("data/disc.iso"), &disc);
    put("1Disc-_", "Zelda: the disc.iso", BYTES, &disc);
    put("1Wrong", "disc.iso", BYTES, &random(900_000, 2));
    put("1Doc", "notes", "application/vnd.google-apps.document", b"");

    // What was picked: the files this sign-in sees.
    let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let got = picked.picked(&ids(&["1Wrong", "1Gone", "1Doc", "1Disc-_"])).unwrap();
    assert_eq!(got.iter().map(|p| (p.id.as_str(), p.md5.is_some())).collect::<Vec<_>>(), [("1Wrong", true), ("1Doc", false), ("1Disc-_", true)]);
    // None of them: chosen in another account.
    assert!(picked.picked(&ids(&["1Gone"])).is_err());
    assert!(picked.picked(&[]).unwrap().is_empty());

    // The game's file among them, by content.
    let g = GameEntry { key: "zelda".into(), name: "Zelda".into(), exe: Some(root.join("game.exe")), ..Default::default() };
    let files: Vec<copies::GameFile> =
        components::plan(&g, &components::Options::default()).unwrap().into_iter().flat_map(|c| c.files).map(Into::into).collect();
    let find = |p: &[Picked]| copies::find(&files, p, &AtomicBool::new(false)).unwrap();
    let found = find(&got);
    let at = files.iter().find(|f| f.path.ends_with("disc.iso")).unwrap().logical.clone();
    assert_eq!(found, BTreeMap::from([(at.clone(), "1Disc-_/Zelda_ the disc.iso".to_string())]));

    // Backed up without uploading it.
    std::fs::create_dir_all(tmp.path().join("cloud")).unwrap();
    let store = LocalFolder::new(tmp.path().join("cloud"));
    let external: BTreeMap<_, _> = found.into_iter().map(|(k, v)| (k, ExternalSetting { cloud: Some(v), attachment: None })).collect();
    let back_up = || {
        let opts = BackupOptions { threads: 2, params: Params::tiny(), external: external.clone(), ..Default::default() };
        backup::backup_with(&store, Some(&picked), &g, &DeviceConfig { id: "a".into(), name: "PC".into() }, &opts, &AtomicBool::new(false), &|_| {}).unwrap()
    };
    let Outcome::Created { version, kept_outside: 1, uploaded_instead, .. } = back_up() else { panic!("a new version with one file outside") };
    assert!(uploaded_instead.is_empty() && version.stored_size < 100_000);
    assert!(matches!(back_up(), Outcome::Unchanged { .. }));

    // Restored by its id, renamed since; the connection breaks off once.
    drive.lock().unwrap().files.get_mut("1Disc-_").unwrap().name = "Renamed.iso".into();
    drive.lock().unwrap().cut = Some(300_000);
    let there = tmp.path().join("restored");
    assert!(sources::needs(&store, Some(&picked), "zelda", &version, &to(&there)).unwrap().is_empty());
    restore::restore_with(&store, Some(&picked), "zelda", &version, &to(&there), 2, &AtomicBool::new(false), &|_| {}).unwrap();
    assert_eq!(std::fs::read(there.join("data/disc.iso")).unwrap(), disc);
    assert_eq!(drive.lock().unwrap().downloads, ["1Disc-_ 0", "1Disc-_ 300000"], "it went on where it was");

    // A download is stopped on the way, and how far it got is told.
    let dest = tmp.path().join("part");
    let seen = std::cell::RefCell::new(Vec::new());
    let stopped = picked.download_while("1Disc-_/x", &dest, &|n| {
        seen.borrow_mut().push(n);
        anyhow::ensure!(n < 500_000, "enough");
        Ok(())
    });
    assert!(stopped.unwrap_err().to_string().contains("enough"));
    assert!(seen.borrow()[0] == 0 && seen.borrow().windows(2).all(|w| w[0] < w[1]));
    let cancel = AtomicBool::new(true);
    let err = restore::restore_with(&store, Some(&picked), "zelda", &version, &to(&tmp.path().join("stopped")), 2, &cancel, &|_| {}).unwrap_err();
    assert!(is_cancelled(&err), "{err:#}");

    // Changed there, in the trash, gone: the next backup uploads it, and a
    // restore asks for it.
    let needed = || sources::needs(&store, Some(&picked), "zelda", &version, &to(&tmp.path().join("other"))).unwrap().len();
    drive.lock().unwrap().files.get_mut("1Disc-_").unwrap().data.push(0);
    assert_eq!(needed(), 1);
    drive.lock().unwrap().files.get_mut("1Disc-_").unwrap().data.pop();
    assert_eq!(needed(), 0);
    drive.lock().unwrap().files.get_mut("1Disc-_").unwrap().trashed = true;
    assert_eq!(needed(), 1);
    drive.lock().unwrap().files.remove("1Disc-_");
    assert_eq!(needed(), 1);
    let Outcome::Created { kept_outside: 0, uploaded_instead, .. } = back_up() else { panic!("uploaded this time") };
    assert_eq!(uploaded_instead, [at]);

    // Nothing is ever written to them.
    assert!(picked.write("1Wrong/x", b"").is_err() && picked.remove("1Wrong/x").is_err() && picked.upload("1Wrong/x", &dest).is_err());
}
