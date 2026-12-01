//! A Switch that reaches the cloud itself (protocol 4, approach B): the
//! settings it is given only once the owner lets it, its backups taken in
//! from its inbox as uploads over the network would be, the refused ones
//! said, the newest versions exported to its outbox as zips it writes from,
//! and old inbox files cleaned up.

use chrono::{Duration, Utc};
use ludonimbus_core::cloud::client::line_key;
use ludonimbus_core::config::{self, AppConfig, CloudConfig};
use ludonimbus_core::consoles;
use ludonimbus_core::nxlan::{self, Req};
use ludonimbus_core::sync::Ctx;
use serde_json::{json, Value};
use std::io::{Read, Write};

fn call(method: &str, path: &str, query: &str, auth: Option<&str>, body: &[u8]) -> (u16, Vec<u8>) {
    let r = nxlan::handle(&Req { method, path, query, auth, body });
    (r.status, r.body)
}

fn json_of(b: &[u8]) -> Value {
    serde_json::from_slice(b).unwrap_or(Value::Null)
}

/// A Switch's backup as its inbox holds it: the upload's zip, its query in the comment.
fn inbox_zip(files: &[(&str, &[u8])], comment: Option<Value>) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, data) in files {
        z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(data).unwrap();
    }
    if let Some(c) = comment {
        z.set_comment(c.to_string());
    }
    z.finish().unwrap().into_inner()
}

fn read_zip(bytes: &[u8], name: &str) -> String {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut s = String::new();
    z.by_name(name).unwrap().read_to_string(&mut s).unwrap();
    s
}

#[test]
fn a_switch_through_its_inbox_and_outbox() {
    let tmp = tempfile::tempdir().unwrap();
    std::env::set_var("LUDONIMBUS_HOME", tmp.path().join("home"));
    let cloud = tmp.path().join("cloud");
    std::fs::create_dir_all(&cloud).unwrap();
    config::update(|c| {
        *c = AppConfig::default();
        c.cloud = CloudConfig::LocalFolder { path: cloud.clone() };
        c.nx_lan = true;
        Ok(())
    })
    .unwrap();
    nxlan::hold_uploads(true);
    let title = "0100770008DD8000";
    let uid = "0123456789abcdef0123456789abcdef";

    // Paired, with its user and game reported over the network.
    let (code, _) = nxlan::start_pairing();
    let (s, b) = call("POST", "/nx/v1/pair", "", None, json!({ "code": code, "id": "sw-direct", "name": "Switch" }).to_string().as_bytes());
    assert_eq!(s, 200);
    let auth = format!("Bearer {}", json_of(&b)["token"].as_str().unwrap());
    let status = json!({ "users": [{ "uid": uid, "nickname": "Hunter" }], "games": [{ "title": title, "user": uid, "changed": true }] });
    assert_eq!(call("POST", "/nx/v1/status", "", Some(&auth), status.to_string().as_bytes()).0, 200);
    let d = nxlan::devices().into_iter().next().unwrap();
    assert_eq!(d.titles, vec![title.to_string()]);
    assert_eq!(json_of(&call("GET", "/nx/v1/hello", "", None, b"").1)["protocol"], 4);

    // The cloud's settings only once the owner lets it, and never for a folder on this PC.
    assert_eq!(call("GET", "/nx/v1/cloud", "", Some(&auth), b"").0, 403);
    nxlan::set_direct("sw-direct", true).unwrap();
    let (s, b) = call("GET", "/nx/v1/cloud", "", Some(&auth), b"");
    assert_eq!(s, 409, "{}", String::from_utf8_lossy(&b));

    // A backup in its inbox, and one that isn't a backup.
    let inbox = cloud.join(consoles::inbox_dir("sw-direct"));
    std::fs::create_dir_all(&inbox).unwrap();
    let save = inbox_zip(
        &[("nxsave-0100770008dd8000/system", b"hunter rank 99")],
        Some(json!({ "title": title, "query": format!("fork=1&user={uid}&name=MONSTER%20HUNTER%20GU") })),
    );
    std::fs::write(inbox.join("01JDIRECT0000000000000000A.zip"), &save).unwrap();
    std::fs::write(inbox.join("01JDIRECT0000000000000000B.zip"), inbox_zip(&[("nxsave-0100770008dd8000/system", b"x")], None)).unwrap();

    let cfg = config::load().unwrap();
    let r = consoles::run(&cfg).unwrap();
    assert_eq!((r.taken, r.refused), (1, 1));
    let seen: Value = serde_json::from_slice(&std::fs::read(cloud.join(consoles::seen_path("sw-direct"))).unwrap()).unwrap();
    let taken = &seen["files"]["01JDIRECT0000000000000000A.zip"];
    assert_eq!(taken["ok"], true);
    let id = taken["id"].as_str().unwrap().to_string();
    assert_eq!(seen["files"]["01JDIRECT0000000000000000B.zip"]["ok"], false);
    assert!(seen["files"]["01JDIRECT0000000000000000B.zip"]["error"].as_str().is_some());

    // Taken in as an upload over the network: into the player's line, through the PC's queue.
    assert_eq!(nxlan::waiting_uploads(), 1);
    let _ = nxlan::upload_waiting().unwrap();
    let ctx = Ctx::load().unwrap();
    let card = ctx.cloud().unwrap().list_games().unwrap().into_iter().find(|g| g.ids.contains(&format!("nx:{title}"))).unwrap().key;
    let d = nxlan::devices().into_iter().next().unwrap();
    let line = line_key(&card, &nxlan::user_line(&d, &d.users[0]).0);
    let versions = ctx.cloud().unwrap().list_snapshots(&line).unwrap();
    assert_eq!(versions.iter().map(|v| v.id.clone()).collect::<Vec<_>>(), vec![id.clone()]);

    // Its outbox names the newest version, as a zip it writes from, and
    // which device made it (versions of a Switch: `nx-<its id>`).
    let outbox: consoles::Outbox = serde_json::from_slice(&std::fs::read(cloud.join(consoles::outbox_index("sw-direct"))).unwrap()).unwrap();
    assert_eq!(outbox.entries.len(), 1);
    let e = &outbox.entries[0];
    assert_eq!((e.title.as_str(), e.user.as_str(), e.id.as_str(), e.device_id.as_str()), (title, uid, id.as_str(), "nx-sw-direct"));
    let zip = std::fs::read(cloud.join(&e.zip)).unwrap();
    assert_eq!(e.size, zip.len() as u64);
    assert_eq!(read_zip(&zip, "nxsave-0100770008dd8000/system"), "hunter rank 99");

    // Nothing new: nothing taken, nothing exported again.
    let r = consoles::run(&cfg).unwrap();
    assert_eq!((r.taken, r.refused, r.exported), (0, 0, 0));

    // Backups naming earlier ones of the inbox, as the Switch has to before
    // it knows their versions: on top of the first one, and one taken from
    // the refused one (whose `from` is left out). A game it never reported
    // over the network gets into its outbox all the same.
    let other = "0100F43008C44000";
    std::fs::write(
        inbox.join("01JDIRECT0000000000000000C.zip"),
        inbox_zip(
            &[("nxsave-0100770008dd8000/system", b"hunter rank 100")],
            Some(json!({ "title": title, "query": format!("fork=1&user={uid}&parent=inbox%3A01JDIRECT0000000000000000A&name=MHGU") })),
        ),
    )
    .unwrap();
    std::fs::write(
        inbox.join("01JDIRECT0000000000000000D.zip"),
        inbox_zip(
            &[("nxsave-0100f43008c44000/main", b"za")],
            Some(json!({ "title": other, "query": format!("force=1&user={uid}&from=inbox%3A01JDIRECT0000000000000000B&fromLine=x&how=restore&name=ZA") })),
        ),
    )
    .unwrap();
    // Back on the network, the Switch asks for its inbox to be taken in now.
    let (s, b) = call("POST", "/nx/v1/inbox", "", Some(&auth), b"");
    assert_eq!(s, 200, "{}", String::from_utf8_lossy(&b));
    let files = &json_of(&b)["files"];
    let c_id = files["01JDIRECT0000000000000000C.zip"]["id"].as_str().unwrap().to_string();
    assert_eq!(files["01JDIRECT0000000000000000D.zip"]["ok"], true, "{files}");
    let _ = nxlan::upload_waiting().unwrap();
    let versions = ctx.cloud().unwrap().list_snapshots(&line).unwrap();
    let c = versions.iter().find(|v| v.id == c_id).unwrap();
    assert_eq!(c.parent.as_deref(), Some(id.as_str()), "the inbox name became the version it was taken in as");
    assert!(nxlan::devices()[0].titles.contains(&other.to_string()));
    consoles::run(&cfg).unwrap();
    let outbox: consoles::Outbox = serde_json::from_slice(&std::fs::read(cloud.join(consoles::outbox_index("sw-direct"))).unwrap()).unwrap();
    assert!(outbox.entries.iter().any(|e| e.title == other), "{outbox:?}");
    assert!(outbox.entries.iter().any(|e| e.title == title && e.id == c_id));

    // Taken days ago: gone from the inbox, still listed for a Switch that
    // comes back late; a month later not even that.
    let path = cloud.join(consoles::seen_path("sw-direct"));
    let age = |days: i64| {
        let mut seen: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        for f in seen["files"].as_object_mut().unwrap().values_mut() {
            f["at"] = json!((Utc::now() - Duration::days(days)).to_rfc3339());
        }
        std::fs::write(&path, serde_json::to_vec(&seen).unwrap()).unwrap();
    };
    age(4);
    consoles::run(&cfg).unwrap();
    assert_eq!(std::fs::read_dir(&inbox).unwrap().count(), 0);
    let seen: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(seen["files"].as_object().unwrap().len(), 4);
    age(31);
    consoles::run(&cfg).unwrap();
    let seen: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert!(seen["files"].as_object().unwrap().is_empty());
    assert!(consoles::last_run("sw-direct").is_some());
    assert_eq!(consoles::device_dir("nx-0123abcd"), "consoles/nx-0123abcd", "a Switch's own id isn't prefixed twice");

    // Turned off: no settings any more.
    nxlan::set_direct("sw-direct", false).unwrap();
    assert_eq!(call("GET", "/nx/v1/cloud", "", Some(&auth), b"").0, 403);
}
