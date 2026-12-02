//! A Switch that reaches the cloud itself can take the game's other
//! versions while the PC is away (protocol 4): its outbox offers, per user,
//! the newest version of each line of the game's card it could take over
//! the network, converted by the game's rule on top of the user's newest
//! version (Stardew Valley's Steam farm, compressed for the Switch, with the
//! Switch's own settings and device save).

use ludonimbus_core::cloud::CloudGame;
use ludonimbus_core::config::{self, AppConfig, CloudConfig};
use ludonimbus_core::consoles;
use ludonimbus_core::nxlan::{self, Req};
use ludonimbus_core::snapshot::Trigger;
use ludonimbus_core::sync::{self, Ctx};
use serde_json::{json, Value};
use std::io::{Read, Write};

const SDV: &str = "0100E65002BB8000";
const U: &str = "0123456789abcdef0123456789abcdef";

fn call(method: &str, path: &str, query: &str, auth: Option<&str>, body: &[u8]) -> (u16, Vec<u8>) {
    let r = nxlan::handle(&Req { method, path, query, auth, body });
    (r.status, r.body)
}

fn json_of(b: &[u8]) -> Value {
    serde_json::from_slice(b).unwrap_or(Value::Null)
}

fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, data) in files {
        z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(data).unwrap();
    }
    z.finish().unwrap().into_inner()
}

fn files_of(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut out = Vec::new();
    for i in 0..z.len() {
        let mut e = z.by_index(i).unwrap();
        let mut data = Vec::new();
        e.read_to_end(&mut data).unwrap();
        out.push((e.name().to_string(), data));
    }
    out.sort();
    out
}

fn inflate(data: &[u8]) -> Vec<u8> {
    assert_eq!(&data[..2], &[0x78, 0x9c], "compressed for the Switch");
    let mut out = Vec::new();
    flate2::read::ZlibDecoder::new(data).read_to_end(&mut out).unwrap();
    out
}

fn outbox(cloud: &std::path::Path) -> consoles::Outbox {
    serde_json::from_slice(&std::fs::read(cloud.join(consoles::outbox_index("sw-other"))).unwrap()).unwrap()
}

#[test]
fn a_direct_switch_is_offered_the_games_other_versions() {
    let tmp = tempfile::tempdir().unwrap();
    std::env::set_var("LUDONIMBUS_HOME", tmp.path().join("home"));
    let cloud_dir = tmp.path().join("cloud");
    std::fs::create_dir_all(&cloud_dir).unwrap();
    config::update(|c| {
        *c = AppConfig::default();
        c.cloud = CloudConfig::LocalFolder { path: cloud_dir.clone() };
        c.nx_lan = true;
        Ok(())
    })
    .unwrap();
    nxlan::hold_uploads(true);

    // A Switch, paired and allowed to reach the cloud itself, backs up its farm.
    let (code, _) = nxlan::start_pairing();
    let (s, b) = call("POST", "/nx/v1/pair", "", None, json!({ "code": code, "id": "sw-other", "name": "Switch" }).to_string().as_bytes());
    assert_eq!(s, 200);
    let auth = format!("Bearer {}", json_of(&b)["token"].as_str().unwrap());
    let status = json!({ "users": [{ "uid": U, "nickname": "Farmer" }], "games": [{ "title": SDV, "user": U, "changed": true }] });
    assert_eq!(call("POST", "/nx/v1/status", "", Some(&auth), status.to_string().as_bytes()).0, 200);
    nxlan::set_direct("sw-other", true).unwrap();
    let mine = zip_of(&[
        ("nxsave-0100e65002bb8000/Farm_1/Farm_1", b"farm from the switch"),
        ("nxsave-0100e65002bb8000/Farm_1/SaveGameInfo", b"<switch/>"),
        ("nxsave-0100e65002bb8000/startup_preferences", b"switch settings"),
        ("nxdevice-0100e65002bb8000/d.bin", b"device"),
    ]);
    let (s, r) = call("POST", &format!("/nx/v1/games/{SDV}/snapshots"), &format!("user={U}&fork=1&name=Stardew"), Some(&auth), &mine);
    assert_eq!(s, 200, "{}", String::from_utf8_lossy(&r));
    let own = json_of(&r)["id"].as_str().unwrap().to_string();
    let _ = nxlan::upload_waiting().unwrap();

    // Nothing else of the game yet: only its own saves.
    let cfg = config::load().unwrap();
    consoles::run(&cfg).unwrap();
    let o = outbox(&cloud_dir);
    assert_eq!((o.entries.len(), o.others.len()), (1, 0), "{o:?}");

    // A PC plays the Steam version: on the same card through the rule.
    let ctx = Ctx::load().unwrap();
    let cloud = ctx.cloud().unwrap();
    cloud
        .put_game(&CloudGame {
            key: "stardew-valley".into(),
            name: "Stardew Valley".into(),
            title: None,
            adapter: None,
            saves: vec!["{appdata}/StardewValley/Saves/**".into()],
            exclude: vec![],
            wait_for: vec![],
            roots: Default::default(),
            ludusavi_title: Some("Stardew Valley".into()),
            source: None,
            ids: vec![],
            game: None,
            playtime_fix: Default::default(),
        })
        .unwrap();
    let steam = sync::queue_files(
        &cloud.open("stardew-valley").unwrap(),
        &sync::Foreign {
            key: "stardew-valley",
            files: &[
                ("appdata/StardewValley/Saves/Farm_1/Farm_1".to_string(), b"farm from the pc".to_vec()),
                ("appdata/StardewValley/Saves/Farm_1/SaveGameInfo".to_string(), b"<pc/>".to_vec()),
                ("appdata/StardewValley/startup_preferences".to_string(), b"pc settings".to_vec()),
            ],
            trigger: Trigger::AutoExit,
            parent: None,
            over_all: false,
            device: ("d-pc", "DESKTOP"),
            platform: "pc:steam",
            comment: "",
            game_version: None,
            origin: None,
        },
    )
    .unwrap();
    sync::upload_pending(cloud, &steam).unwrap();
    sync::drop_pending(&steam).unwrap();

    // The next run offers it, converted on top of the Switch's own newest
    // version: the farm compressed, the Switch's settings and device save
    // kept, not the PC's settings.
    let r = consoles::run(&cfg).unwrap();
    assert!(r.exported >= 1, "{r:?}");
    let o = outbox(&cloud_dir);
    assert_eq!(o.entries.len(), 1, "its own newest is still apart: {o:?}");
    assert_eq!(o.others.len(), 1, "{o:?}");
    let e = &o.others[0];
    assert_eq!((e.title.as_str(), e.user.as_str(), e.id.as_str()), (SDV, U, steam.id.as_str()));
    assert_eq!((e.label.as_deref(), e.convert, e.device.as_str()), (Some("Steam"), true, "DESKTOP"));
    assert!(e.line.as_deref().is_some_and(|l| !l.starts_with("switch")), "{e:?}");
    assert!(e.zip.ends_with(&format!("{}-on-{own}.zip", steam.id)), "{}", e.zip);
    let zip = std::fs::read(cloud_dir.join(&e.zip)).unwrap();
    assert_eq!(e.size, zip.len() as u64);
    let files = files_of(&zip);
    let names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "nxdevice-0100e65002bb8000/d.bin",
            "nxsave-0100e65002bb8000/Farm_1/Farm_1",
            "nxsave-0100e65002bb8000/Farm_1/SaveGameInfo",
            "nxsave-0100e65002bb8000/startup_preferences"
        ]
    );
    let file = |n: &str| files.iter().find(|(x, _)| x == n).unwrap().1.clone();
    assert_eq!(inflate(&file("nxsave-0100e65002bb8000/Farm_1/Farm_1")), b"farm from the pc");
    assert_eq!(file("nxsave-0100e65002bb8000/Farm_1/SaveGameInfo"), b"<pc/>");
    assert_eq!(file("nxsave-0100e65002bb8000/startup_preferences"), b"switch settings");
    assert_eq!(file("nxdevice-0100e65002bb8000/d.bin"), b"device");

    // Nothing new: nothing made again.
    let r = consoles::run(&cfg).unwrap();
    assert_eq!(r.exported, 0, "{r:?}");

    // The Switch backs up again: the Steam farm is made anew on top of that.
    let (s, r) = call("POST", &format!("/nx/v1/games/{SDV}/snapshots"), &format!("user={U}&parent={own}&name=Stardew"), Some(&auth), &mine);
    assert_eq!(s, 200, "{}", String::from_utf8_lossy(&r));
    let again = json_of(&r)["id"].as_str().unwrap().to_string();
    let _ = nxlan::upload_waiting().unwrap();
    consoles::run(&cfg).unwrap();
    let o = outbox(&cloud_dir);
    assert_eq!(o.others.len(), 1);
    assert!(o.others[0].zip.ends_with(&format!("{}-on-{again}.zip", steam.id)), "{}", o.others[0].zip);
}
