//! The local HTTP API the Steam plugins call (`ludonimbus_core::localapi`),
//! spoken to over TCP the way the plugins' backends do: on an ephemeral
//! port, with fake hosts (one with a window like the desktop app, one
//! without like `ludonimbus-agent`), a temporary data folder and a local
//! folder as the cloud. Never real saves, Steam files or cloud accounts.

use ludonimbus_core::achievements::{self as ach, Achievement, NewUnlock, Schema, SourceKind};
use ludonimbus_core::config::{self, AppConfig, CloudConfig, GameEntry, SteamLink, StoreMode};
use ludonimbus_core::localapi::{self, events, Busy, Guard, Host, Options};
use ludonimbus_core::sync::Outcome;
use ludonimbus_core::{state, steam};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const APPID: u32 = 3_000_000_001;
const KEY: &str = "test-game";

/// One data folder for every test of this file: they run on threads of one
/// process and share its environment. Only `endpoints` changes the library.
fn root() -> &'static Path {
    static ROOT: OnceLock<tempfile::TempDir> = OnceLock::new();
    ROOT.get_or_init(|| {
        let t = tempfile::tempdir().unwrap();
        std::env::set_var("LUDONIMBUS_HOME", t.path().join("home"));
        // A file that can't run: the real Ludusavi (beside the app once it
        // was built) knows games these tests' names happen to be.
        let ludusavi = t.path().join("no-ludusavi");
        std::fs::write(&ludusavi, b"x").unwrap();
        std::env::set_var("LUDONIMBUS_LUDUSAVI", ludusavi);
        t
    })
    .path()
}

/// What the fake hosts were told and what they say.
#[derive(Default)]
struct Fake {
    busy: Busy,
    window: bool,
    running: Mutex<HashSet<String>>,
    finished: Mutex<Vec<(String, Result<(), String>)>>,
    opened: Mutex<Vec<String>>,
}

struct FakeHost(Arc<Fake>);

impl Host for FakeHost {
    fn headless(&self) -> bool {
        !self.0.window
    }
    fn begin(&self, key: &str) -> Option<Guard> {
        self.0.busy.begin(key)
    }
    fn is_busy(&self, key: &str) -> bool {
        self.0.busy.is_busy(key)
    }
    fn game_running(&self, g: &GameEntry) -> bool {
        self.0.running.lock().unwrap().contains(&g.key)
    }
    fn finished(&self, g: &GameEntry, result: &anyhow::Result<Outcome>) {
        let r = result.as_ref().map(|_| ()).map_err(|e| format!("{e:#}"));
        self.0.finished.lock().unwrap().push((g.key.clone(), r));
    }
    fn open_game(&self, key: &str) -> bool {
        if self.0.window {
            self.0.opened.lock().unwrap().push(key.to_string());
        }
        self.0.window
    }
    fn game_backup_status(&self, key: &str) -> Option<anyhow::Result<Value>> {
        self.0.window.then(|| Ok(json!({ "exeMissing": false, "checked": true, "latest": null, "job": null, "key": key })))
    }
    fn game_backup_install(&self, _key: &str) -> Option<anyhow::Result<Value>> {
        self.0.window.then(|| Ok(json!({ "ok": true })))
    }
}

fn serve(window: bool, options: Options) -> (localapi::Server, Arc<Fake>, Api) {
    root();
    let fake = Arc::new(Fake { window, ..Default::default() });
    let server = localapi::start_with(FakeHost(fake.clone()), options).unwrap();
    let api = Api { port: server.port(), token: server.info().token };
    (server, fake, api)
}

/// A client like the plugins' backends: one request per connection.
struct Api {
    port: u16,
    token: String,
}

impl Api {
    /// Send `raw` as it is and read the answer to the end: (status, JSON body).
    fn raw(&self, raw: &[u8]) -> std::io::Result<(u16, Value)> {
        let mut tcp = TcpStream::connect(("127.0.0.1", self.port))?;
        tcp.set_read_timeout(Some(Duration::from_secs(30)))?;
        tcp.write_all(raw)?;
        let mut answer = Vec::new();
        if let Err(e) = tcp.read_to_end(&mut answer) {
            if answer.is_empty() {
                return Err(e);
            }
        }
        let end = answer.windows(4).position(|w| w == b"\r\n\r\n").ok_or_else(|| std::io::Error::other("no answer"))?;
        let head = String::from_utf8_lossy(&answer[..end]).to_string();
        let status = head.split(' ').nth(1).and_then(|s| s.parse().ok()).ok_or_else(|| std::io::Error::other(head.clone()))?;
        assert!(head.to_ascii_lowercase().contains("content-type: application/json"), "{head}");
        Ok((status, serde_json::from_slice(&answer[end + 4..]).unwrap_or(Value::Null)))
    }

    fn request(&self, method: &str, path: &str, extra: &str) -> (u16, Value) {
        let body = if method == "POST" { "Content-Length: 0\r\n" } else { "" };
        let raw = format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {}\r\nConnection: close\r\n{body}{extra}\r\n",
            self.port, self.token
        );
        self.raw(raw.as_bytes()).unwrap()
    }

    fn get(&self, path: &str) -> (u16, Value) {
        self.request("GET", path, "")
    }

    fn post(&self, path: &str) -> (u16, Value) {
        self.request("POST", path, "")
    }
}

/// Wait for the `n`th background job the API started to end.
fn finished(fake: &Fake, n: usize) -> (String, Result<(), String>) {
    let started = Instant::now();
    loop {
        if let Some(f) = fake.finished.lock().unwrap().get(n - 1).cloned() {
            // The game is no longer busy once the job's thread has ended.
            while fake.busy.is_busy(&f.0) {
                std::thread::sleep(Duration::from_millis(20));
            }
            return f;
        }
        assert!(started.elapsed() < Duration::from_secs(60), "the job didn't end");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A one-pixel PNG's first bytes: enough for a `data:image/png` URL.
fn png(path: &Path) -> PathBuf {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, b"\x89PNG\r\n\x1a\n0000").unwrap();
    path.to_path_buf()
}

fn library(root: &Path) -> PathBuf {
    let game_dir = root.join("game");
    std::fs::create_dir_all(game_dir.join("save")).unwrap();
    std::fs::write(game_dir.join("game.exe"), b"exe").unwrap();
    std::fs::write(game_dir.join("save").join("slot1.sav"), b"v1").unwrap();
    std::fs::create_dir_all(root.join("cloud")).unwrap();
    std::fs::create_dir_all(root.join("steam")).unwrap();
    let mut cfg = AppConfig::default();
    cfg.device.name = "PC-A".into();
    cfg.cloud = CloudConfig::LocalFolder { path: root.join("cloud") };
    // An empty Steam folder: the real one is never read.
    cfg.steam.root = Some(root.join("steam"));
    cfg.games.push(GameEntry {
        key: KEY.into(),
        name: "Test Game".into(),
        exe: Some(game_dir.join("game.exe")),
        saves: vec!["{install}/save/**".into()],
        auto_sync: true,
        steam: Some(SteamLink { account: "123".into(), appid: APPID, enabled: true, ..Default::default() }),
        ..Default::default()
    });
    config::update(|c| {
        *c = cfg.clone();
        Ok(())
    })
    .unwrap();
    game_dir
}

#[test]
fn endpoints() {
    let game_dir = library(root());
    let (_server, fake, api) = serve(true, Options::default());
    let unknown = "/v1/games/no-such-game";

    // Ping.
    let (s, v) = api.get("/v1/ping");
    assert_eq!((s, v["app"].as_str(), v["apiVersion"].as_u64(), v["headless"].as_bool()), (200, Some("ludonimbus"), Some(13), Some(false)));

    // Status of the shortcut: cached until asked to refresh.
    let (s, v) = api.get(&format!("/v1/steam/apps/{APPID}"));
    assert_eq!((s, v["managed"].as_bool(), v["key"].as_str(), v["phase"].as_str()), (200, Some(true), Some(KEY), Some("idle")));
    assert_eq!((v["status"].clone(), v["apiVersion"].as_u64(), v["steamEnabled"].as_bool()), (Value::Null, Some(13), Some(true)));
    assert_eq!((v["paused"].as_bool(), v["appid"].as_u64()), (Some(false), Some(APPID as u64)));
    let (s, v) = api.get(&format!("/v1/steam/apps/{APPID}?account=123&refresh=1"));
    assert_eq!((s, v["status"].as_str()), (200, Some("notUploaded")));
    assert!(v["checkedAt"].is_string());
    assert_eq!(
        api.get("/v1/steam/apps/42").1,
        json!({ "managed": false, "addable": false, "name": null, "kind": "shortcut", "steamCloud": false, "apiVersion": 13 })
    );
    assert_eq!(api.get("/v1/steam/apps/abc").0, 400);
    // What the game is doing.
    fake.running.lock().unwrap().insert(KEY.into());
    assert_eq!(api.get(&format!("/v1/steam/apps/{APPID}")).1["phase"], "playing");
    fake.running.lock().unwrap().clear();
    let held = fake.busy.begin(KEY).unwrap();
    assert_eq!(api.get(&format!("/v1/steam/apps/{APPID}")).1["phase"], "syncing");

    // Sync now: not while the app syncs it or it runs; the resolution is checked.
    assert_eq!(api.post(&format!("/v1/games/{KEY}/sync")).0, 409);
    drop(held);
    fake.running.lock().unwrap().insert(KEY.into());
    assert_eq!(api.post(&format!("/v1/games/{KEY}/sync")).0, 409);
    fake.running.lock().unwrap().clear();
    assert_eq!(api.post(&format!("/v1/games/{KEY}/sync?resolution=sideways")).0, 400);
    assert_eq!(api.post(&format!("{unknown}/sync")).0, 404);
    assert_eq!(api.get(&format!("/v1/games/{KEY}/sync")).0, 404, "only POST");
    let (s, v) = api.post(&format!("/v1/games/{KEY}/sync"));
    assert_eq!((s, v), (200, json!({ "started": true })));
    assert_eq!(finished(&fake, 1), (KEY.to_string(), Ok(())));

    // The version history.
    let (s, v) = api.get(&format!("/v1/games/{KEY}/snapshots"));
    assert_eq!(s, 200, "{v}");
    let list = v["snapshots"].as_array().unwrap();
    assert_eq!(list.len(), 1);
    let id = list[0]["id"].as_str().unwrap().to_string();
    assert_eq!((v["headId"].as_str(), v["lastSyncedId"].as_str(), v["busy"].clone()), (Some(id.as_str()), Some(id.as_str()), Value::Null));
    fake.running.lock().unwrap().insert(KEY.into());
    assert!(api.get(&format!("/v1/games/{KEY}/snapshots")).1["busy"].is_string());
    fake.running.lock().unwrap().clear();
    assert_eq!(api.get(&format!("{unknown}/snapshots")).0, 404);
    assert_eq!(api.get(&format!("/v1/steam/apps/{APPID}?refresh=1")).1["status"], "synced");

    // What a choice is made from (API 7): the cloud's side and the saves
    // here, and which version is this device's by content.
    let v = api.get(&format!("/v1/steam/apps/{APPID}")).1;
    assert_eq!(v["cloudHead"]["id"].as_str(), Some(id.as_str()), "{v}");
    let hash = v["local"]["hash"].as_str().unwrap().to_string();
    let v = api.get(&format!("/v1/games/{KEY}/snapshots")).1;
    assert_eq!((v["currentId"].as_str(), v["line"].as_str(), v["localHash"].as_str()), (Some(id.as_str()), Some("shared"), Some(hash.as_str())));
    assert_eq!(api.get("/v1/games").1["games"][0]["cloudHead"]["id"].as_str(), Some(id.as_str()));
    // A side picked sends both, or neither.
    assert_eq!(api.post(&format!("/v1/games/{KEY}/sync?resolution=cloud&cloud={id}")).0, 400);
    assert_eq!(api.post(&format!("/v1/games/{KEY}/sync?resolution=cloud&cloud={id}&local=not-a-hash")).0, 400);
    // Picked from saves that aren't the ones here any more: turned back,
    // nothing written, and said where the panels show what went wrong.
    assert_eq!(api.post(&format!("/v1/games/{KEY}/sync?resolution=local&cloud={id}&local=0123abcd")).0, 200);
    assert_eq!(finished(&fake, 2), (KEY.to_string(), Ok(())));
    assert!(state::game(KEY).last_error.is_some());
    // Picked from what is so: done (here, nothing to write), and that clears it.
    assert_eq!(api.post(&format!("/v1/games/{KEY}/sync?resolution=cloud&cloud={id}&local={hash}")).0, 200);
    assert_eq!(finished(&fake, 3), (KEY.to_string(), Ok(())));
    assert_eq!(state::game(KEY).last_error, None);

    // Restore: the id is checked; a failure is the game's lastError until
    // something works again.
    assert_eq!(api.post(&format!("/v1/games/{KEY}/restore/not-an-id")).0, 400);
    assert_eq!(api.post(&format!("{unknown}/restore/{id}")).0, 404);
    fake.running.lock().unwrap().insert(KEY.into());
    assert_eq!(api.post(&format!("/v1/games/{KEY}/restore/{id}")).0, 409);
    fake.running.lock().unwrap().clear();
    assert_eq!(api.post(&format!("/v1/games/{KEY}/restore/01NOSUCHVERSION")).0, 200);
    assert!(finished(&fake, 4).1.is_err());
    assert!(state::game(KEY).last_error.is_some());
    assert!(api.get(&format!("/v1/steam/apps/{APPID}")).1["lastError"].is_string());
    std::fs::write(game_dir.join("save").join("slot1.sav"), b"v2").unwrap();
    assert_eq!(api.post(&format!("/v1/games/{KEY}/restore/{id}")).0, 200);
    assert_eq!(finished(&fake, 5).1, Ok(()));
    assert_eq!(std::fs::read(game_dir.join("save").join("slot1.sav")).unwrap(), b"v1");
    assert_eq!(api.get(&format!("/v1/steam/apps/{APPID}")).1["lastError"], Value::Null);

    // How a result is noted: a queued version or an unreachable cloud keeps
    // what the sync noted, a result with nothing left to do clears it.
    state::update_game(KEY, |s| s.last_error = Some("offline".into())).unwrap();
    localapi::note_result(KEY, &Ok(Outcome::Offline { message: "offline".into() }));
    assert_eq!(state::game(KEY).last_error.as_deref(), Some("offline"));
    localapi::note_result(KEY, &Ok(Outcome::UpToDate));
    assert_eq!(state::game(KEY).last_error, None);
    localapi::note_result(KEY, &Err(anyhow::anyhow!("broken")));
    assert_eq!(state::game(KEY).last_error.as_deref(), Some("broken"));
    localapi::note_result(KEY, &Ok(Outcome::UpToDate));

    // Playtime.
    let (s, v) = api.get(&format!("/v1/games/{KEY}/playtime"));
    assert_eq!((s, v["totalSecs"].as_u64()), (200, Some(0)));
    assert_eq!(api.get(&format!("{unknown}/playtime")).0, 404);
    assert_eq!(api.get("/v1/steam/playtime?account=123"), (200, json!({ "apps": [] })));

    // Newer saves in another version: there is none.
    assert_eq!(api.get(&format!("/v1/games/{KEY}/newer")), (200, Value::Null));
    assert_eq!(api.get(&format!("{unknown}/newer")).0, 404);
    assert_eq!(api.post(&format!("/v1/games/{KEY}/newer/a.b/apply")).0, 400);
    assert_eq!(api.post(&format!("/v1/games/{KEY}/newer/{id}/apply")).0, 404);
    assert_eq!(api.post(&format!("{unknown}/newer/{id}/apply")).0, 404);
    assert_eq!(api.post(&format!("/v1/games/{KEY}/newer/a%2Fb/dismiss")).0, 400);
    assert_eq!(api.post(&format!("{unknown}/newer/{id}/dismiss")).0, 404);
    assert!(!state::load().games.contains_key("no-such-game"), "nothing noted for a game that isn't there");
    assert_eq!(api.post(&format!("/v1/games/{KEY}/newer/{id}/dismiss")), (200, json!({ "ok": true })));
    assert_eq!(state::game(KEY).newer_dismissed.as_deref(), Some(id.as_str()));

    // The window and game backups (the desktop app).
    assert_eq!(api.post(&format!("/v1/games/{KEY}/open")), (200, json!({ "ok": true })));
    assert_eq!(*fake.opened.lock().unwrap(), vec![KEY.to_string()]);
    assert_eq!(api.post(&format!("{unknown}/open")).0, 404);
    let (s, v) = api.get(&format!("/v1/games/{KEY}/gamebackup"));
    assert_eq!((s, v["exeMissing"].as_bool(), v["key"].as_str()), (200, Some(false), Some(KEY)));
    assert_eq!(api.get(&format!("{unknown}/gamebackup")).0, 404);
    assert_eq!(api.post(&format!("/v1/games/{KEY}/gamebackup/install")), (200, json!({ "ok": true })));

    // Adding a game from inside Steam (API 11): one Steam installed, and a shortcut.
    let write = |p: std::path::PathBuf, text: &str| {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    };
    let manifest = ludonimbus_core::paths::data_dir().join("ludusavi").join("manifest.yaml");
    write(manifest, "Known Game:\n  files:\n    <base>/save: {}\n  steam:\n    id: 4000\n");
    let apps = root().join("steam").join("steamapps");
    for (id, name) in [(4000, "Known Game"), (4001, "Nobody Knows It"), (4002, "Proton 9.0")] {
        let acf = format!("\"AppState\"\n{{\n\t\"appid\"\t\t\"{id}\"\n\t\"name\"\t\t\"{name}\"\n\t\"installdir\"\t\t\"{name}\"\n}}\n");
        write(apps.join(format!("appmanifest_{id}.acf")), &acf);
        write(apps.join("common").join(name).join("Game.exe"), "exe");
    }
    let status = |id: u32| api.get(&format!("/v1/steam/apps/{id}?account=123")).1;
    assert_eq!(
        (status(4000)["addable"].as_bool(), status(4000)["name"].as_str(), status(4000)["kind"].as_str()),
        (Some(true), Some("Known Game"), Some("store"))
    );
    assert_eq!(status(4002)["addable"].as_bool(), Some(false), "one of Steam's tools");
    let add = |id: u32| api.post(&format!("/v1/steam/apps/{id}/add?account=123"));
    let (s, v) = add(4000);
    assert_eq!((s, v["key"].as_str(), v["name"].as_str(), v["store"].as_str()), (200, Some("known-game"), Some("Known Game"), Some("backup")), "{v}");
    assert_eq!((status(4000)["managed"].as_bool(), status(4000)["key"].as_str()), (Some(true), Some("known-game")));
    assert_eq!(add(4000).1["key"].as_str(), Some("known-game"), "there already");
    who_syncs(&api, &fake);
    let (s, v) = add(4001);
    assert_eq!((s, v["error"].as_str().is_some_and(|e| e.contains("Nobody Knows It"))), (409, true), "{v}");
    assert_eq!((add(4002).0, add(9).0, add(0).0), (404, 404, 404));
    assert_eq!(api.get("/v1/steam/apps/4000/add").0, 404, "only POST");
    let steam = root().join("steam");
    std::fs::create_dir_all(steam.join("userdata").join("123").join("config")).unwrap();
    let shortcut = |name: &str, exe: &str| {
        let new = ludonimbus_core::steam::NewShortcut {
            name: name.into(),
            exe: exe.into(),
            start_dir: String::new(),
            launch_options: String::new(),
            icon: String::new(),
        };
        ludonimbus_core::steam::add_shortcut(&steam, "123", &new).unwrap()
    };
    let unknown_game = root().join("unknown").join("Unknown.exe");
    write(unknown_game.clone(), "exe");
    let id = shortcut("Unknown", &unknown_game.to_string_lossy());
    assert_eq!((status(id)["addable"].as_bool(), status(id)["name"].as_str()), (Some(true), Some("Unknown")));
    assert_eq!(add(id).0, 409, "where it saves isn't known");
    let client = shortcut("Epic Games Launcher", "/usr/local/bin/droiddeck-epic-steam");
    assert_eq!(status(client)["addable"].as_bool(), Some(false), "a store's client is no game");
    config::update(|c| {
        c.games.retain(|g| g.key != "known-game");
        Ok(())
    })
    .unwrap();

    // Achievements of the game page, and icons.
    let (s, v) = api.get(&format!("/v1/steam/apps/{APPID}/achievements?account=123"));
    assert_eq!((s, v["managed"].as_bool(), v["name"].as_str()), (200, Some(true), Some("Test Game")));
    assert_eq!(api.get("/v1/steam/apps/42/achievements").1, json!({ "managed": false }));
    assert_eq!(api.get(&format!("/v1/games/{KEY}/achievements/a1/icon")).0, 404, "no icon yet");
    assert_eq!(api.get(&format!("/v1/games/{KEY}/icon")).0, 404, "no icon yet");
    let icon = png(&root().join("icons").join("a1.png"));
    ach::update_db(KEY, |db| {
        let mut a = ach::placeholder("a1");
        a.icon = Some(icon.to_string_lossy().to_string());
        db.schema = Some(Schema { source: SourceKind::Rules, source_id: KEY.into(), title: None, achievements: vec![a] });
    })
    .unwrap();
    png(&ludonimbus_core::paths::data_dir().join("art").join(KEY).join("icon.png"));
    let (s, v) = api.get(&format!("/v1/games/{KEY}/achievements/a1/icon"));
    assert_eq!(s, 200, "{v}");
    assert!(v["dataUrl"].as_str().unwrap().starts_with("data:image/png;base64,"));
    assert!(api.get(&format!("/v1/games/{KEY}/icon")).1["dataUrl"].as_str().unwrap().starts_with("data:image/png"));
    assert_eq!(api.get(&format!("{unknown}/achievements/a1/icon")).0, 404);
    assert_eq!(api.get(&format!("{unknown}/icon")).0, 404);
    assert_eq!(api.get(&format!("/v1/games/{KEY}/achievements/{}/icon", "x".repeat(300))).0, 400);

    // New unlocks for the plugin's popup: a plugin that (re)loads starts
    // from the current number; what it shows is told back.
    let (s, v) = api.get("/v1/achievements/events?after=0");
    assert_eq!((s, v["events"].as_array().map(Vec::len)), (200, Some(0)));
    let seq = v["seq"].as_u64().unwrap();
    assert!(seq > 1_000_000_000_000, "numbers continue across restarts");
    let g = config::load().unwrap().game(KEY).cloned().unwrap();
    let a: Achievement = ach::placeholder("a1");
    let ev = events::push(&g, &NewUnlock { key: KEY.into(), achievement: a, unlocked_at: chrono::Utc::now(), hardcore: false }, false);
    let (s, v) = api.get(&format!("/v1/achievements/events?after={seq}"));
    assert_eq!((s, v["events"][0]["id"].as_str(), v["events"][0]["appid"].as_u64()), (200, Some("a1"), Some(APPID as u64)));
    assert!(v["events"][0]["icon"].as_str().unwrap().starts_with("data:image/png"));
    assert!(events::plugin_alive());
    assert_eq!(api.get("/v1/achievements/events?after=soon").0, 400);
    assert_eq!(api.post(&format!("/v1/achievements/events/{}/ack?shown=steam&reason=overlay%20open", ev.seq)), (200, json!({ "ok": true })));
    assert_eq!(events::shown(ev.seq).as_deref(), Some("steam"));
    assert_eq!(api.post("/v1/achievements/events/x/ack").0, 400);
    assert_eq!(api.post(&format!("/v1/achievements/events/{}/ack?shown=maybe", ev.seq)).0, 400);

    panel(&api, &fake, &game_dir);
    while_played(&api, &fake, &game_dir);
    told_in_steam(&api);

    // Nothing else.
    assert_eq!(api.get("/v1/nothing").0, 404);
    assert_eq!(api.request("DELETE", &format!("/v1/games/{KEY}/snapshots"), "").0, 404);

    // Without a window (ludonimbus-agent): the same, minus what needs it.
    let (_headless, _, bare) = serve(false, Options::default());
    assert_eq!(bare.get("/v1/ping").1["headless"], true);
    assert_eq!(bare.get(&format!("/v1/steam/apps/{APPID}")).1["managed"], true);
    assert_eq!(bare.get(&format!("/v1/steam/apps/{APPID}/achievements")).1["managed"], true);
    assert_eq!(bare.get("/v1/achievements/events").0, 200);
    for (method, path) in [("POST", "open"), ("GET", "gamebackup"), ("POST", "gamebackup/install")] {
        let (s, v) = bare.request(method, &format!("/v1/games/{KEY}/{path}"), "");
        assert_eq!(s, 404, "{path}");
        assert!(v["error"].is_string());
    }
}

#[test]
fn refusals() {
    let (_server, _, api) = serve(false, Options { max_connections: 4, io_timeout: Duration::from_secs(2) });
    let port = api.port;
    let ping = |headers: &str| api.raw(format!("GET /v1/ping HTTP/1.1\r\n{headers}\r\n").as_bytes()).unwrap().0;
    let auth = format!("Authorization: Bearer {}\r\n", api.token);
    let host = format!("Host: 127.0.0.1:{port}\r\n");

    assert_eq!(ping(&format!("{host}{auth}")), 200);
    assert_eq!(ping(&format!("Host: localhost:{port}\r\n{auth}")), 200);
    // The token.
    assert_eq!(ping(&host), 401);
    assert_eq!(ping(&format!("{host}Authorization: Bearer nope\r\n")), 401);
    assert_eq!(ping(&format!("{host}Authorization: bearer {}\r\n", api.token)), 401);
    assert_eq!(ping(&format!("{host}Authorization: Bearer {}0\r\n", api.token)), 401);
    // Web pages and DNS rebinding.
    assert_eq!(ping(&format!("{host}{auth}Origin: https://example.com\r\n")), 403);
    assert_eq!(ping(&format!("{host}{auth}Origin: null\r\n")), 403);
    assert_eq!(ping(&format!("Host: evil.example:{port}\r\n{auth}")), 403);
    assert_eq!(ping(&format!("Host: 127.0.0.1\r\n{auth}")), 403);
    assert_eq!(ping(&auth), 403, "no Host");

    // Malformed and oversized requests.
    let send = |raw: &str| api.raw(raw.as_bytes()).map(|(s, _)| s);
    assert_eq!(send("GARBAGE\r\n\r\n").unwrap(), 400);
    assert_eq!(send(&format!("GET /v1/ping HTTP/1.1\r\n{host}{auth}Content-Length: {}\r\n\r\n", 1 << 20)).unwrap(), 413);
    // A body in chunks (Millennium's HTTP client sends a POST without data
    // this way): read through the last chunk and ignored.
    let ack = "POST /v1/achievements/events/1/ack HTTP/1.1";
    assert_eq!(send(&format!("{ack}\r\n{host}{auth}Transfer-Encoding: chunked\r\n\r\n0\r\n\r\n")).unwrap(), 200);
    assert_eq!(send(&format!("{ack}\r\n{host}{auth}Transfer-Encoding: chunked\r\n\r\n2;x=y\r\n{{}}\r\n1\r\n \r\n0\r\nX-Trailer: 1\r\n\r\n")).unwrap(), 200);
    assert_eq!(send(&format!("{ack}\r\n{host}{auth}Transfer-Encoding: chunked\r\n\r\nzz\r\n\r\n")).unwrap(), 400);
    assert_eq!(send(&format!("{ack}\r\n{host}{auth}Transfer-Encoding: chunked\r\n\r\n2\r\n{{}}xx0\r\n\r\n")).unwrap(), 400);
    assert_eq!(send(&format!("{ack}\r\n{host}{auth}Transfer-Encoding: chunked\r\n\r\n{:x}\r\n", 1 << 20)).unwrap(), 413);
    assert_eq!(send(&format!("{ack}\r\n{host}{auth}Transfer-Encoding: gzip\r\n\r\n")).unwrap(), 501);
    let endless = format!("GET /v1/ping HTTP/1.1\r\n{host}X-Long: {}\r\n\r\n", "a".repeat(64 * 1024));
    assert!(send(&endless).map_or(true, |s| s == 431));
    // A small body is read and ignored.
    assert_eq!(send(&format!("POST /v1/achievements/events/1/ack HTTP/1.1\r\n{host}{auth}Content-Length: 2\r\n\r\n{{}}")).unwrap(), 200);

    // A client that sends nothing (or too slowly) is let go.
    let mut idle = TcpStream::connect(("127.0.0.1", port)).unwrap();
    idle.write_all(b"GET /v1/ping HTTP/1.1\r\n").unwrap();
    assert!(closed_within(&mut idle, Duration::from_secs(6)), "a slow client is closed");
}

/// Whether the server closes this connection before `within` passes.
fn closed_within(tcp: &mut TcpStream, within: Duration) -> bool {
    tcp.set_read_timeout(Some(within)).unwrap();
    let mut buf = [0u8; 256];
    loop {
        match tcp.read(&mut buf) {
            Ok(0) => return true,
            Ok(_) => continue,
            Err(e) => return !matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut),
        }
    }
}

#[test]
fn connection_limit() {
    let timeout = Duration::from_secs(1);
    let (server, _, api) = serve(false, Options { max_connections: 2, io_timeout: timeout });
    assert_eq!(api.get("/v1/ping").0, 200);

    // Two connections that send nothing take both places: the next request
    // waits until they are let go, then is answered.
    let mut held: Vec<TcpStream> = (0..2).map(|_| TcpStream::connect(("127.0.0.1", api.port)).unwrap()).collect();
    std::thread::sleep(Duration::from_millis(200));
    let started = Instant::now();
    assert_eq!(api.get("/v1/ping").0, 200);
    assert!(started.elapsed() >= timeout / 2, "answered while both places were taken ({:?})", started.elapsed());
    for tcp in &mut held {
        assert!(closed_within(tcp, timeout * 5), "an idle connection is closed");
    }

    // Many at once are all answered, a few at a time.
    let answers: Vec<u16> = std::thread::scope(|s| {
        let all: Vec<_> = (0..12).map(|_| s.spawn(|| api.get("/v1/ping").0)).collect();
        all.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert!(answers.iter().all(|&s| s == 200), "{answers:?}");

    // Stopped: the port is let go.
    let port = api.port;
    server.stop();
    let started = Instant::now();
    while TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(500)).is_ok() {
        assert!(started.elapsed() < Duration::from_secs(10), "still listening after stop");
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn agent_file() {
    let (server, _, _) = serve(false, Options::default());
    let path = localapi::agent_file();
    assert!(path.starts_with(root()));
    server.publish().unwrap();
    let info = localapi::read_agent_file().unwrap();
    assert_eq!((info.port, info.token.len(), info.pid, info.api_version, info.headless), (server.port(), 64, std::process::id(), 13, true));
    let raw: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert!(raw["apiVersion"].is_u64() && raw["token"].is_string(), "the plugins read camelCase: {raw}");
    assert_eq!(localapi::live_owner(), Some(std::process::id()));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600, "only this user reads the token");
    }
    // Another server's token differs.
    let (other, _, _) = serve(false, Options::default());
    assert_ne!(other.info().token, info.token);

    // Ours: removed on exit.
    localapi::remove_agent_file();
    assert!(!path.exists());
    // Someone else's (an app from before `headless`, long gone): left alone,
    // and nobody owns it.
    let old = json!({ "port": 1, "token": "t", "pid": u32::MAX - 7, "version": "0.7.0", "apiVersion": 3 });
    std::fs::write(&path, old.to_string()).unwrap();
    assert!(!localapi::read_agent_file().unwrap().headless);
    assert_eq!(localapi::live_owner(), None);
    localapi::remove_agent_file();
    assert!(path.exists());
    std::fs::remove_file(&path).unwrap();
}

/// API 12: uploading a game's saves while it runs, when the user asks or the
/// device goes to sleep.
fn while_played(api: &Api, fake: &Fake, game_dir: &Path) {
    let path = format!("/v1/games/{KEY}/checkpoint");
    let versions = || api.get(&format!("/v1/games/{KEY}/snapshots")).1["snapshots"].as_array().unwrap().len();
    let before = versions();
    fake.running.lock().unwrap().insert(KEY.into());
    assert_eq!(api.post("/v1/games/no-such-game/checkpoint").0, 404);
    assert_eq!(api.get(&path).0, 404, "only POST");
    // Not beside another sync of it, its wrapper's before and after it, or
    // while syncing is paused.
    let held = fake.busy.begin(KEY).unwrap();
    assert_eq!(api.post(&path).0, 409);
    drop(held);
    let marker = ludonimbus_core::catchup::marker_file(KEY);
    ludonimbus_core::catchup::write_marker(&marker, "uploading", None).unwrap();
    assert_eq!(api.post(&path).0, 409);
    std::fs::remove_file(&marker).unwrap();
    ludonimbus_core::pause::pause().unwrap();
    assert_eq!(api.post(&path).0, 409);
    ludonimbus_core::pause::resume().unwrap();
    // Saved a moment ago: as soon as the game is done writing.
    assert_eq!(api.post(&path), (200, json!({ "kept": "unchanged" })));
    std::fs::write(game_dir.join("save").join("slot1.sav"), b"while it runs").unwrap();
    assert_eq!(api.post(&path), (200, json!({ "kept": "uploaded" })));
    assert_eq!(versions(), before + 1);
    assert!(!fake.busy.is_busy(KEY));
    assert_eq!(api.get(&format!("/v1/games/{KEY}/snapshots")).1["snapshots"][0]["trigger"], "playing");
    // Before sleep: in the background, the answer comes at once. Nothing runs.
    let t = Instant::now();
    assert_eq!(api.post("/v1/sleep"), (200, json!({ "started": true })));
    assert!(t.elapsed() < Duration::from_secs(5));
    assert_eq!(api.get("/v1/sleep").0, 404, "only POST");
    assert_eq!(versions(), before + 1);
    fake.running.lock().unwrap().clear();
}

/// API 12: what the user is told in Steam comes with the plugin's poll, until
/// the plugin says it showed it.
fn told_in_steam(api: &Api) {
    use ludonimbus_core::notices::{self, Kind};
    let poll = |notice: &str| {
        let (s, v) = api.get(&format!("/v1/steam/plugin/poll?session=told-1&kind=decky&version=1.0.2&caps=cloud&account=123{notice}"));
        assert_eq!(s, 200, "{v}");
        v["notices"].clone()
    };
    let g = config::load().unwrap().game(KEY).cloned().unwrap();
    notices::push(Kind::Newer, &g, "newer elsewhere");
    assert_eq!(poll(""), Value::Null, "a plugin that shows none");
    let told = poll("&notice=0");
    let n = &told[0];
    assert_eq!(
        (n["kind"].as_str(), n["key"].as_str(), n["title"].as_str(), n["text"].as_str()),
        (Some("newer"), Some(KEY), Some("Test Game"), Some("newer elsewhere"))
    );
    assert_eq!(poll("&notice=0"), told, "until it was shown");
    assert_eq!(poll(&format!("&notice={}", n["seq"])), json!([]));
    assert!(notices::plugin_here());
}

/// API 13, of a game Steam installed (`known-game`): that nobody syncs it, or
/// that it can't be told, is said in its status and in the list, also to
/// panels that only know `lastError`; and so is that Steam may ask which
/// saves to keep once some are written. Which game has such a note is gone
/// through in `steam_choices`.
fn who_syncs(api: &Api, fake: &Fake) {
    const GAME: &str = "known-game";
    let steam_folder = root().join("steam");
    let write = |path: PathBuf, text: String| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    let vdf = |root: &str, inner: &str| format!("\"{root}\"\n{{\n\"Software\"\n{{\n\"Valve\"\n{{\n\"Steam\"\n{{\n{inner}\n}}\n}}\n}}\n}}\n");
    let synced = r#""apps" { "4000" { "cloud" { "last_sync_state" "synchronized" } } }"#;
    write(steam::localconfig_path(&steam_folder, "123"), vdf("UserLocalConfigStore", synced));
    let steam_cloud = |on: bool| {
        let game = if on { "" } else { r#""apps" { "4000" { "CloudEnabled" "0" } }"# };
        write(steam::sharedconfig_path(&steam_folder, "123"), vdf("UserRoamingConfigStore", game));
    };
    let game = |mode: StoreMode, auto_sync: bool| {
        config::update(|c| {
            let g = c.game_mut(GAME).unwrap();
            g.auto_sync = auto_sync;
            g.store.as_mut().unwrap().mode = mode;
            Ok(())
        })
        .unwrap()
    };
    // Its status, and the game in the list.
    let both = || {
        let one = api.get("/v1/steam/apps/4000?account=123").1;
        let list = api.get("/v1/games").1;
        let listed = list["games"].as_array().unwrap().iter().find(|g| g["key"] == GAME).unwrap().clone();
        [one, listed]
    };
    // (`store`, `lastError`, `syncNote`), the same in both.
    let said = || {
        let [one, listed] = both();
        let of = |v: &Value| ["store", "lastError", "syncNote"].map(|what| v.get(what).unwrap_or_else(|| panic!("no {what}: {v}")).clone());
        assert_eq!(of(&one), of(&listed));
        assert_eq!(one["autoSync"], listed["autoSync"]);
        of(&one)
    };
    // Whether the user hears, before saves from elsewhere or an earlier
    // version are written, that Steam may ask which to keep; the same in all.
    let steam_may_ask = || {
        let note = |n: &Value| n.as_str().is_some_and(|n| n.contains("选本机的") || n.contains("pick this PC's"));
        let [one, listed] = both();
        let versions = api.get(&format!("/v1/games/{GAME}/snapshots")).1;
        let [one, listed, versions] = [one, listed, versions].map(|v| v["writeNotes"].as_array().unwrap_or_else(|| panic!("{v}")).iter().any(note));
        assert!(one == listed && one == versions, "{one} {listed} {versions}");
        one
    };
    let nothing = |store: &str| [json!(store), Value::Null, Value::Null];
    let noted = |store: &str| {
        let [of, error, note] = said();
        assert!(of == store && note.as_str().is_some_and(|n| !n.is_empty()) && error == note, "{of} {error} {note}");
        note
    };

    // Kept by Steam Cloud, backed up or not; then it is turned off in Steam.
    steam_cloud(true);
    game(StoreMode::Backup, true);
    assert_eq!(said(), nothing("backup"));
    assert!(steam_may_ask());
    game(StoreMode::Backup, false);
    assert_eq!(said(), nothing("steam"));
    steam_cloud(false);
    let off = noted("steam");
    game(StoreMode::Backup, true);
    assert_eq!(noted("backup"), off);
    // The user may have turned it on since: Steam's files don't say so yet.
    assert!(steam_may_ask());

    // An error goes first, and leaves the note where it is. While something
    // works on the game there is none: that may be changing who syncs it.
    state::update_game(GAME, |s| s.last_error = Some("broken".into())).unwrap();
    assert_eq!(said(), [json!("backup"), json!("broken"), off.clone()]);
    let held = fake.busy.begin(GAME).unwrap();
    assert_eq!(said(), [json!("backup"), json!("broken"), Value::Null]);
    drop(held);
    state::update_game(GAME, |s| s.last_error = None).unwrap();

    // Taken over: nothing to say while Ludonimbus syncs it. Turned off by an
    // older version, it is still "managed": the panels know no other word.
    game(StoreMode::Managed, true);
    assert_eq!(said(), nothing("managed"));
    assert!(!steam_may_ask());
    game(StoreMode::Managed, false);
    let stopped = noted("managed");
    assert_ne!(stopped, off);
    assert!(!steam_may_ask());
    assert_eq!(api.get("/v1/steam/apps/4000?account=123").1["autoSync"], false);
    // Turned on again in Steam since, it is Steam Cloud's: they aren't to say
    // that nobody syncs it.
    steam_cloud(true);
    assert_eq!(said(), nothing("steam"));
    steam_cloud(false);
    assert_eq!(noted("managed"), stopped);
    // It can't be told whether Steam Cloud is still off.
    game(StoreMode::Managed, true);
    write(steam::sharedconfig_path(&steam_folder, "123"), "\"UserRoamingConfigStore\"\n{\n\"Softw".into());
    let unsure = noted("managed");
    assert!(unsure != off && unsure != stopped, "{unsure}");
    assert!(steam_may_ask());

    // What a plugin in Steam says goes before Steam's files. A panel that is
    // open is told to look again.
    let news = |after: u64, wait: u32| api.get(&format!("/v1/changes?after={after}&wait={wait}")).1["seq"].as_u64().unwrap();
    let says = |on: u8| {
        // Nothing else changes any more.
        let mut seen = news(0, 0);
        while news(seen, 1) != seen {
            seen = news(seen, 0);
        }
        let report = format!("session=who&account=123&available=1&accountEnabled=1&appEnabled={on}&status=3");
        assert_eq!(api.post(&format!("/v1/steam/apps/4000/report?{report}")).0, 200);
        assert_ne!(news(seen, 5), seen);
    };
    says(0);
    assert_eq!(said(), nothing("managed"));
    assert!(!steam_may_ask());
    says(1);
    let again = noted("managed");
    assert!(again != off && again != stopped && again != unsure, "{again}");
    assert!(steam_may_ask());

    std::fs::remove_dir_all(steam_folder.join("userdata")).unwrap();
    game(StoreMode::Backup, true);
}

/// API 6, the Steam Deck's panel: every game, a game by its key, keeping a
/// save, syncing everything, pausing, waiting for changes, artwork.
fn panel(api: &Api, fake: &Fake, game_dir: &Path) {
    let unknown = "/v1/games/no-such-game";
    let jobs = fake.finished.lock().unwrap().len();

    // Every game of the library, from what this device has.
    let (s, v) = api.get("/v1/games?refresh=1");
    assert_eq!((s, v["paused"].as_bool(), v["apiVersion"].as_u64()), (200, Some(false), Some(13)), "{v}");
    assert_eq!(v["cloud"].as_bool(), Some(true), "{v}");
    let games = v["games"].as_array().unwrap();
    assert_eq!(games.len(), 1);
    let g = &games[0];
    assert_eq!(
        (g["key"].as_str(), g["appid"].as_u64(), g["phase"].as_str(), g["status"].as_str()),
        (Some(KEY), Some(APPID as u64), Some("idle"), Some("synced"))
    );
    assert_eq!((g["cover"].clone(), g["conflict"].as_bool()), (Value::Null, Some(false)));
    let held = fake.busy.begin(KEY).unwrap();
    assert_eq!(api.get("/v1/games").1["games"][0]["phase"], "syncing");
    drop(held);

    // A game by its key, as for a Steam shortcut.
    let (s, v) = api.get(&format!("/v1/games/{KEY}/status?refresh=1"));
    assert_eq!((s, v["managed"].as_bool(), v["key"].as_str(), v["status"].as_str()), (200, Some(true), Some(KEY), Some("synced")));
    assert_eq!(api.get(&format!("{unknown}/status")).0, 404);

    // Artwork: none yet, then the one chosen in Ludonimbus.
    assert_eq!(api.get(&format!("/v1/games/{KEY}/art/cover")).0, 404);
    assert_eq!(api.get(&format!("/v1/games/{KEY}/art/poster")).0, 400);
    assert_eq!(api.get(&format!("{unknown}/art/cover")).0, 404);
    png(&ludonimbus_core::paths::data_dir().join("art").join(KEY).join("cover.png"));
    let (s, v) = api.get(&format!("/v1/games/{KEY}/art/cover"));
    assert_eq!(s, 200, "{v}");
    assert!(v["dataUrl"].as_str().unwrap().starts_with("data:image/png;base64,"));
    assert!(api.get("/v1/games").1["games"][0]["cover"].as_u64().is_some());

    // Keep this one: a manual version, kept for good.
    std::fs::write(game_dir.join("save").join("slot1.sav"), b"kept").unwrap();
    assert_eq!(api.post(&format!("{unknown}/keep")).0, 404);
    fake.running.lock().unwrap().insert(KEY.into());
    assert_eq!(api.post(&format!("/v1/games/{KEY}/keep")).0, 409);
    fake.running.lock().unwrap().clear();
    assert_eq!(api.post(&format!("/v1/games/{KEY}/keep?comment=before%20the%20boss")), (200, json!({ "started": true })));
    assert_eq!(finished(fake, jobs + 1), (KEY.to_string(), Ok(())));
    let list = api.get(&format!("/v1/games/{KEY}/snapshots")).1;
    let kept = list["snapshots"].as_array().unwrap().iter().find(|x| x["trigger"] == "manual").cloned().expect("a kept version");
    assert_eq!(kept["comment"], "before the boss");

    // Sync everything: one job per game, writing nothing into saves.
    std::fs::write(game_dir.join("save").join("slot1.sav"), b"after").unwrap();
    let (s, v) = api.post("/v1/sync-all");
    assert_eq!((s, v["started"].as_bool(), v["games"].as_u64()), (200, Some(true), Some(1)));
    assert_eq!(finished(fake, jobs + 2), (KEY.to_string(), Ok(())));
    assert_eq!(api.get(&format!("/v1/games/{KEY}/status")).1["status"], "synced");

    // Changes: the current number at once, then a wait that ends when
    // something changes (pausing here), or after `wait` seconds.
    let (s, v) = api.get("/v1/changes?after=0");
    assert_eq!((s, v["paused"].as_bool()), (200, Some(false)));
    let seq = v["seq"].as_u64().unwrap();
    assert!(seq > 1_000_000_000_000, "numbers continue across restarts");
    let t = Instant::now();
    let v = api.get(&format!("/v1/changes?after={seq}&wait=1")).1;
    assert!(t.elapsed() >= Duration::from_millis(900) && t.elapsed() < Duration::from_secs(8), "{:?}", t.elapsed());
    assert_eq!(v["seq"].as_u64(), Some(seq), "nothing changed");
    assert_eq!(api.get("/v1/changes?after=soon").0, 400);
    let (port, token) = (api.port, api.token.clone());
    let pauser = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(400));
        Api { port, token }.post("/v1/sync/pause")
    });
    let t = Instant::now();
    let v = api.get(&format!("/v1/changes?after={seq}&wait=20")).1;
    assert!(t.elapsed() < Duration::from_secs(10), "the wait ended with the change: {:?}", t.elapsed());
    assert_ne!(v["seq"].as_u64(), Some(seq));
    let (s, p) = pauser.join().unwrap();
    assert_eq!((s, p["paused"].as_bool()), (200, Some(true)));
    assert!(p["since"].is_string());

    // Paused: nothing that needs the cloud starts; keeping a save waits in
    // the queue; the panel and statuses say so.
    assert!(ludonimbus_core::pause::is_paused());
    assert_eq!(api.get("/v1/sync/pause").1["paused"], true);
    assert_eq!(api.get("/v1/games").1["paused"], true);
    assert_eq!(api.get(&format!("/v1/steam/apps/{APPID}")).1["paused"], true);
    for path in [format!("/v1/games/{KEY}/sync"), "/v1/sync-all".to_string(), format!("/v1/games/{KEY}/restore/{}", kept["id"].as_str().unwrap())] {
        let (s, v) = api.post(&path);
        assert_eq!(s, 409, "{path}");
        assert!(v["error"].is_string());
    }
    std::fs::write(game_dir.join("save").join("slot1.sav"), b"while paused").unwrap();
    assert_eq!(api.post(&format!("/v1/games/{KEY}/keep")).0, 200);
    assert_eq!(finished(fake, jobs + 3), (KEY.to_string(), Ok(())));
    assert_eq!(state::game(KEY).pending.len(), 1, "kept in the queue");

    // Going on.
    let (s, p) = api.post("/v1/sync/resume");
    assert_eq!((s, p["paused"].as_bool(), p["since"].clone()), (200, Some(false), Value::Null));
    assert!(!ludonimbus_core::pause::is_paused());
    assert_eq!(api.post(&format!("/v1/games/{KEY}/sync")).0, 200);
    assert_eq!(finished(fake, jobs + 4), (KEY.to_string(), Ok(())));
    assert_eq!(state::game(KEY).pending.len(), 0, "what waited went up");
}
