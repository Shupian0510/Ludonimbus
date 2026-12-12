//! Opening Ludonimbus from the Decky panel (local API 13,
//! `POST /v1/steam/ludonimbus`): the appid of its own shortcut in Steam,
//! which the plugin adds when there is none, once however often it is asked.
//! Spoken to over TCP as the plugin's backend does, with a temporary data
//! folder and a made-up Steam folder; no Steam at all.

use ludonimbus_core::localapi::plugin;
use ludonimbus_core::localapi::{self, Busy, Guard, Host};
use ludonimbus_core::{config, handheld};
use serde_json::Value;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const A: &str = "111111111";
const B: &str = "222222222";
const ADDED: u64 = 3_000_000_001;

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

    fn open(&self, account: &str) -> (u16, Value) {
        self.request("POST", &format!("/v1/steam/ludonimbus?account={account}"))
    }
}

#[test]
fn the_panel_opens_ludonimbus_through_its_own_shortcut() {
    let tmp = tempfile::tempdir().unwrap();
    std::env::set_var("LUDONIMBUS_HOME", tmp.path().join("home"));
    let image = tmp.path().join("ludonimbus").join("Ludonimbus.AppImage");
    std::env::set_var("APPIMAGE", &image);
    let root = tmp.path().join("Steam");
    for account in [A, B] {
        std::fs::create_dir_all(root.join("userdata").join(account).join("config")).unwrap();
    }
    config::update(|c| {
        c.steam.root = Some(root.clone());
        Ok(())
    })
    .unwrap();
    let server = localapi::start(Headless(Busy::default())).unwrap();
    let api = Api { port: server.port(), token: server.info().token };

    // No plugin has come to add one yet: said so, nothing waits.
    let (s, v) = api.open(A);
    assert_eq!((s, v["error"].is_string()), (409, true), "{v}");

    let seen: Arc<Mutex<Vec<Value>>> = Arc::default();
    let stop = Arc::new(AtomicBool::new(false));
    let thread = {
        let (api, seen, stop) = (api.clone(), seen.clone(), stop.clone());
        std::thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                let (_, v) = api.request("GET", &format!("/v1/steam/plugin/poll?session=s&kind=decky&version=1.2.0&caps=addShortcut&account={A}"));
                for req in v["requests"].as_array().cloned().unwrap_or_default() {
                    let id = req["id"].as_u64().unwrap();
                    seen.lock().unwrap().push(req);
                    let (s, _) = api.request("POST", &format!("/v1/steam/plugin/done/{id}?session=s&ok=1&appid={ADDED}"));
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

    // Added, and asked again before Steam wrote it down: still that one.
    let (s, v) = api.open(A);
    assert_eq!((s, v["appid"].as_u64(), v["added"].as_bool()), (200, Some(ADDED), Some(true)), "{v}");
    let (s, v) = api.open(A);
    assert_eq!((s, v["appid"].as_u64(), v["added"].as_bool()), (200, Some(ADDED), Some(false)), "{v}");
    let asked = seen.lock().unwrap().clone();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!(
        (asked[0]["kind"].as_str(), asked[0]["name"].as_str(), asked[0]["launchOptions"].as_str()),
        (Some("addShortcut"), Some("Ludonimbus"), Some("--handheld"))
    );
    assert_eq!(asked[0]["exe"].as_str(), Some(image.to_string_lossy().as_ref()), "the installed AppImage, not a program in its mount");

    // Another account's library has one already: its own, and no plugin needed.
    let there = handheld::add_to_steam(&root, B, &image, &[]).unwrap();
    let (s, v) = api.open(B);
    assert_eq!((s, v["appid"].as_u64(), v["added"].as_bool()), (200, Some(u64::from(there)), Some(false)), "{v}");
    assert!(v["target"].is_null(), "{v}");
    assert_eq!(seen.lock().unwrap().len(), 1);

    // It starts the file Ludonimbus was before it was deleted and installed
    // again: the same shortcut, and what the plugin must have it start.
    let before = tmp.path().join("Apps").join("Ludonimbus-1.1.1-x86_64.AppImage");
    assert_eq!(handheld::add_to_steam(&root, B, &before, &[]).unwrap(), there);
    let (s, v) = api.open(B);
    assert_eq!((s, v["appid"].as_u64(), v["added"].as_bool()), (200, Some(u64::from(there)), Some(false)), "{v}");
    assert_eq!((v["target"]["exe"].as_str(), v["target"]["launchOptions"].as_str()), (Some(image.to_string_lossy().as_ref()), Some("--handheld")), "{v}");

    stop.store(true, Ordering::SeqCst);
    thread.join().unwrap();
}
