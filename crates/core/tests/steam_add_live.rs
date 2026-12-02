//! A shortcut added while Steam runs, through a Steam plugin that says it
//! can (local API 9, `addShortcut`): the request carries the shortcut, the
//! plugin's answer the appid Steam gave it; an older plugin never gets it.
//! And renamed the same way (API 10, `shortcutName`).
//! Spoken to over TCP as the plugins' backends do, with a temporary data
//! folder; no Steam at all.

use ludonimbus_core::localapi::plugin;
use ludonimbus_core::localapi::{self, Busy, Guard, Host};
use serde_json::Value;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const A: &str = "111111111";

struct Headless(Busy);

impl Host for Headless {
    fn begin(&self, key: &str) -> Option<Guard> {
        self.0.begin(key)
    }
    fn is_busy(&self, key: &str) -> bool {
        self.0.is_busy(key)
    }
}

#[derive(Clone)]
struct Api {
    port: u16,
    token: String,
}

impl Api {
    fn request(&self, method: &str, path: &str) -> (u16, Value) {
        let mut tcp = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        tcp.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
        let body = if method == "POST" { "Content-Length: 0\r\n" } else { "" };
        let raw = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {}\r\n{body}\r\n", self.port, self.token);
        tcp.write_all(raw.as_bytes()).unwrap();
        let mut answer = Vec::new();
        let _ = tcp.read_to_end(&mut answer);
        let end = answer.windows(4).position(|w| w == b"\r\n\r\n").expect("an answer");
        let head = String::from_utf8_lossy(&answer[..end]).to_string();
        let status = head.split(' ').nth(1).and_then(|s| s.parse().ok()).unwrap();
        (status, serde_json::from_slice(&answer[end + 4..]).unwrap_or(Value::Null))
    }

    fn poll(&self, session: &str, caps: &str) -> Value {
        let caps = caps.replace(',', "%2C");
        let (s, v) = self.request("GET", &format!("/v1/steam/plugin/poll?session={session}&kind=test&version=1.0.0&caps={caps}&account={A}"));
        assert_eq!(s, 200, "{v}");
        v
    }
}

#[test]
fn a_plugin_adds_the_shortcut_and_says_its_appid() {
    let tmp = tempfile::tempdir().unwrap();
    std::env::set_var("LUDONIMBUS_HOME", tmp.path().join("home"));
    let server = localapi::start(Headless(Busy::default())).unwrap();
    let api = Api { port: server.port(), token: server.info().token };

    // An older plugin: connected, but it can't add shortcuts or rename them.
    api.poll("old", "cloud,launchOptions,artwork,shortcutIcon");
    assert!(!plugin::can_add_shortcut(A));
    assert!(!plugin::can_rename_shortcut(A));

    // One that can: it takes the request and answers with Steam's appid.
    let seen: Arc<Mutex<Vec<Value>>> = Arc::default();
    let stop = Arc::new(AtomicBool::new(false));
    let thread = {
        let (api, seen, stop) = (api.clone(), seen.clone(), stop.clone());
        std::thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                let v = api.poll("new", "cloud,launchOptions,artwork,shortcutIcon,addShortcut,shortcutName");
                for req in v["requests"].as_array().cloned().unwrap_or_default() {
                    let id = req["id"].as_u64().unwrap();
                    seen.lock().unwrap().push(req);
                    let (s, _) = api.request("POST", &format!("/v1/steam/plugin/done/{id}?session=new&ok=1&appid=3000000001"));
                    assert_eq!(s, 200);
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        })
    };
    let start = Instant::now();
    while !plugin::can_add_shortcut(A) {
        assert!(start.elapsed() < Duration::from_secs(10), "the plugin connects");
        std::thread::sleep(Duration::from_millis(20));
    }
    let appid = plugin::add_shortcut(A, "Celeste", "C:/Games/Celeste/Celeste.exe", "C:/Games/Celeste", "--game celeste").unwrap();
    assert_eq!(appid, 3_000_000_001);
    let req = seen.lock().unwrap()[0].clone();
    assert_eq!(req["kind"], "addShortcut");
    assert_eq!(
        (req["name"].as_str(), req["exe"].as_str(), req["startDir"].as_str(), req["launchOptions"].as_str()),
        (Some("Celeste"), Some("C:/Games/Celeste/Celeste.exe"), Some("C:/Games/Celeste"), Some("--game celeste"))
    );
    // Renamed in Ludonimbus: the same shortcut, by its appid, gets the new name.
    assert!(plugin::can_rename_shortcut(A));
    plugin::rename_shortcut(A, appid, "蔚蓝 (Epic Games)").unwrap();
    let req = seen.lock().unwrap()[1].clone();
    assert_eq!((req["kind"].as_str(), req["appid"].as_u64(), req["name"].as_str()), (Some("shortcutName"), Some(3_000_000_001), Some("蔚蓝 (Epic Games)")));
    stop.store(true, Ordering::SeqCst);
    thread.join().unwrap();
}
