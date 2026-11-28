//! Artwork changed in Ludonimbus, in Steam too (`ludonimbus_core::steamart`):
//! the grid files each kind goes to, for a shortcut (its 32-bit shortcut id)
//! and a game Steam installed (its app id, in every account the library has
//! it in); Steam's own images kept before they are replaced and put back;
//! and through a Steam plugin that says it can (local API 7), spoken to over
//! TCP as the plugins' backends do, while an older plugin is never asked.
//! A temporary data folder and a fake Steam folder only; never real Steam
//! files. One test, because the data folder is chosen through an
//! environment variable.

use base64::Engine;
use ludonimbus_core::config::{self, AppConfig, GameEntry, SteamLink, StoreLink};
use ludonimbus_core::localapi::plugin::{self, Caps};
use ludonimbus_core::localapi::{self, Busy, Guard, Host};
use ludonimbus_core::steamart::{self, Outcome};
use ludonimbus_core::{artsync, games, steam};
use serde_json::Value;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

/// The account with the shortcut and the plugin.
const A: &str = "111111111";
/// Another account with the same game Steam installed.
const B: &str = "222222222";
/// An account whose plugin is older.
const C: &str = "333333333";
const HOLLOW: u32 = 367520;
const GATED: u32 = 1000;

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

    fn poll(&self, session: &str, account: &str, caps: &str) -> Value {
        let caps = caps.replace(',', "%2C");
        let (s, v) = self.request("GET", &format!("/v1/steam/plugin/poll?session={session}&kind=test&version=1.0.0&caps={caps}&account={account}"));
        assert_eq!(s, 200, "{v}");
        v
    }
}

/// A PNG-looking image.
fn png(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(format!("{name}.png"));
    std::fs::write(&p, [b"\x89PNG\r\n\x1a\n".as_slice(), name.as_bytes()].concat()).unwrap();
    p
}

fn read(p: &Path) -> Vec<u8> {
    std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn game(key: &str) -> GameEntry {
    config::load().unwrap().game(key).unwrap().clone()
}

fn restorable(key: &str) -> Vec<String> {
    let cfg = config::load().unwrap();
    steamart::state(&cfg, cfg.game(key).unwrap()).restorable
}

fn restore(key: &str, kind: &str) -> Outcome {
    steamart::restore(&config::load().unwrap(), &game(key), kind, &steamart::Live).unwrap()
}

/// Put a file's time back, so the next image chosen is newer.
fn age(p: &Path) {
    let then = SystemTime::now() - Duration::from_secs(60);
    std::fs::File::options().write(true).open(p).unwrap().set_modified(then).unwrap();
}

#[test]
fn artwork_in_steam() {
    let tmp = tempfile::tempdir().unwrap();
    std::env::set_var("LUDONIMBUS_HOME", tmp.path().join("home"));
    let root = tmp.path().join("Steam");
    for a in [A, B, C] {
        std::fs::create_dir_all(root.join("userdata").join(a).join("config")).unwrap();
    }
    let exe = tmp.path().join("Games").join("Celeste").join("Celeste.exe");
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    std::fs::write(&exe, b"exe").unwrap();
    let exe_s = exe.to_string_lossy().into_owned();
    let sc = steam::add_shortcut(
        &root,
        A,
        &steam::NewShortcut { name: "Celeste".into(), exe: exe_s.clone(), start_dir: String::new(), launch_options: String::new(), icon: exe_s.clone() },
    )
    .unwrap();
    assert!(sc & 0x8000_0000 != 0, "a shortcut's id has the top bit");

    let mut cfg = AppConfig::default();
    cfg.steam.root = Some(root.clone());
    let store = |key: &str, account: &str, appid: u32| GameEntry {
        key: key.into(),
        name: key.into(),
        store: Some(StoreLink { account: account.into(), appid, ..Default::default() }),
        ..Default::default()
    };
    cfg.games = vec![
        GameEntry {
            key: "celeste".into(),
            name: "Celeste".into(),
            exe: Some(exe.clone()),
            steam: Some(SteamLink { account: A.into(), appid: sc, ..Default::default() }),
            ..Default::default()
        },
        store("hollow", A, HOLLOW),
        store("hollow-b", B, HOLLOW),
        store("gated", C, GATED),
        GameEntry { key: "elsewhere".into(), name: "Elsewhere".into(), ..Default::default() },
    ];
    config::update(|c| {
        *c = cfg.clone();
        Ok(())
    })
    .unwrap();
    let images = tmp.path().join("images");
    std::fs::create_dir_all(&images).unwrap();

    files_without_a_plugin(&root, sc, &exe_s, &images);
    keeping_and_putting_back(&root, &images);

    let server = localapi::start(Headless(Busy::default())).unwrap();
    let api = Api { port: server.port(), token: server.info().token };
    an_older_plugin_is_never_asked(&api, &root, &images);
    through_the_plugin(&api, &root, sc, &images);
}

/// No plugin: each kind goes to its grid file, named after the shortcut's
/// id; the icon into the grid folder too, and the shortcut's icon field
/// points at it (Steam is closed).
fn files_without_a_plugin(root: &Path, sc: u32, exe: &str, images: &Path) {
    let grid = steam::grid_dir(root, A);
    for (kind, file) in [("cover", format!("{sc}p.png")), ("wide", format!("{sc}.png")), ("hero", format!("{sc}_hero.png")), ("logo", format!("{sc}_logo.png"))]
    {
        let img = png(images, &format!("celeste-{kind}"));
        let o = games::set_art_with("celeste", kind, &img, true, &steamart::Live).unwrap();
        assert_eq!(o, Outcome::default(), "Steam is closed: it reads the file when it starts");
        assert_eq!(read(&grid.join(&file)), read(&img), "{kind} → {file}");
    }
    let icon = png(images, "celeste-icon");
    games::set_art_with("celeste", "icon", &icon, true, &steamart::Live).unwrap();
    let icon_file = grid.join(format!("{sc}_icon.png"));
    assert_eq!(read(&icon_file), read(&icon));
    let shortcut = steam::find_shortcut(root, A, sc).unwrap().unwrap();
    assert_eq!(shortcut.icon, icon_file.to_string_lossy());

    let cfg = config::load().unwrap();
    let state = steamart::state(&cfg, cfg.game("celeste").unwrap());
    assert_eq!(state.kinds, ["cover", "wide", "hero", "logo", "icon"]);
    // Steam had nothing of its own: putting back clears Ludonimbus's.
    assert_eq!(state.restorable, ["cover", "wide", "hero", "logo", "icon"]);
    // A game Steam installed has no icon in Steam; a game not in Steam nothing.
    assert_eq!(steamart::state(&cfg, cfg.game("hollow").unwrap()).kinds, ["cover", "wide", "hero", "logo"]);
    assert_eq!(steamart::state(&cfg, cfg.game("elsewhere").unwrap()), steamart::State::default());
    assert_eq!(games::set_art_with("elsewhere", "cover", &icon, true, &steamart::Live).unwrap(), Outcome::default());

    // Only in Ludonimbus: Steam keeps its image, and the library shows the
    // newer one, Ludonimbus's.
    age(&grid.join(format!("{sc}_hero.png")));
    let mine = png(images, "celeste-hero-mine");
    games::set_art_with("celeste", "hero", &mine, false, &steamart::Live).unwrap();
    assert_eq!(read(&grid.join(format!("{sc}_hero.png"))), read(&images.join("celeste-hero.png")));
    let shown = artsync::shown(&config::load().unwrap(), &game("celeste"), "hero").unwrap();
    assert_eq!(read(&shown), read(&mine));
    // Chosen in Steam since: Steam's.
    std::fs::write(grid.join(format!("{sc}_hero.png")), b"chosen in Steam").unwrap();
    age(&ludonimbus_core::localart::file("celeste", "hero").unwrap());
    assert_eq!(read(&artsync::shown(&config::load().unwrap(), &game("celeste"), "hero").unwrap()), b"chosen in Steam");

    // Putting the icon back: the field as it was, Ludonimbus's file gone.
    assert_eq!(restore("celeste", "icon"), Outcome::default());
    assert_eq!(steam::find_shortcut(root, A, sc).unwrap().unwrap().icon, exe);
    assert!(!icon_file.exists());
    // The cover: Steam had none, so none again.
    restore("celeste", "cover");
    assert!(!grid.join(format!("{sc}p.png")).exists());
    // The hero was chosen in Steam since: not Ludonimbus's to put back.
    assert!(!restorable("celeste").contains(&"hero".to_string()));
    restore("celeste", "hero");
    assert_eq!(read(&grid.join(format!("{sc}_hero.png"))), b"chosen in Steam");
    assert_eq!(restorable("celeste"), ["wide", "logo"]);
}

/// A game Steam installed, in two accounts: each gets the image, named
/// after the app id. Steam's own image is kept before it is replaced,
/// stays the one kept while Ludonimbus changes it again, and comes back.
fn keeping_and_putting_back(root: &Path, images: &Path) {
    let (grid_a, grid_b) = (steam::grid_dir(root, A), steam::grid_dir(root, B));
    std::fs::create_dir_all(&grid_a).unwrap();
    let steams = grid_a.join(format!("{HOLLOW}p.jpg"));
    std::fs::write(&steams, b"\xFF\xD8 Steam's own cover").unwrap();
    let kept = PathBuf::from(std::env::var("LUDONIMBUS_HOME").unwrap()).join("steam-art").join(A).join(HOLLOW.to_string());

    let first = png(images, "hollow-cover-1");
    games::set_art_with("hollow", "cover", &first, true, &steamart::Live).unwrap();
    assert_eq!(read(&kept.join("cover.jpg")), b"\xFF\xD8 Steam's own cover");
    assert!(!steams.exists(), "only one cover in the grid folder");
    assert_eq!(read(&grid_a.join(format!("{HOLLOW}p.png"))), read(&first));
    assert_eq!(read(&grid_b.join(format!("{HOLLOW}p.png"))), read(&first), "the other account has the game too");
    let second = png(images, "hollow-cover-2");
    games::set_art_with("hollow", "cover", &second, true, &steamart::Live).unwrap();
    assert_eq!(read(&kept.join("cover.jpg")), b"\xFF\xD8 Steam's own cover", "Ludonimbus's own image is never kept");
    assert_eq!(read(&grid_a.join(format!("{HOLLOW}p.png"))), read(&second));
    assert_eq!(restorable("hollow"), ["cover"]);
    assert_eq!(restorable("hollow-b"), ["cover"]);

    restore("hollow", "cover");
    assert_eq!(read(&steams), b"\xFF\xD8 Steam's own cover");
    assert!(!grid_a.join(format!("{HOLLOW}p.png")).exists());
    assert!(!grid_b.join(format!("{HOLLOW}p.png")).exists(), "B had none of its own");
    assert!(!kept.exists());
    assert!(restorable("hollow").is_empty());
    // Ludonimbus's own image of the game stays.
    assert_eq!(read(&ludonimbus_core::localart::file("hollow", "cover").unwrap()), read(&second));

    // Chosen in Steam after Ludonimbus's: that is the one kept next time.
    games::set_art_with("hollow", "logo", &png(images, "hollow-logo"), true, &steamart::Live).unwrap();
    std::fs::write(grid_a.join(format!("{HOLLOW}_logo.png")), b"\x89PNG chosen in Steam").unwrap();
    assert_eq!(restorable("hollow"), ["logo"], "B still shows Ludonimbus's");
    assert!(!restorable("hollow-b").is_empty());
    games::set_art_with("hollow", "logo", &png(images, "hollow-logo-2"), true, &steamart::Live).unwrap();
    assert_eq!(read(&kept.join("logo.png")), b"\x89PNG chosen in Steam");
    restore("hollow", "logo");
    assert_eq!(read(&grid_a.join(format!("{HOLLOW}_logo.png"))), b"\x89PNG chosen in Steam");
    assert!(!grid_b.join(format!("{HOLLOW}_logo.png")).exists());
}

/// A plugin from before API 7 can't set artwork: images go into Steam's
/// files at once, and it is never handed a request it doesn't know.
fn an_older_plugin_is_never_asked(api: &Api, root: &Path, images: &Path) {
    api.poll("s-old", C, "cloud,launchOptions");
    assert_eq!(plugin::connected_caps(C), Some(Caps { cloud: true, launch_options: true, ..Caps::default() }));
    let start = Instant::now();
    let img = png(images, "gated-hero");
    let o = games::set_art_with("gated", "hero", &img, true, &steamart::Live).unwrap();
    assert!(start.elapsed() < Duration::from_secs(5), "nobody was waited for");
    assert_eq!(o, Outcome::default());
    assert_eq!(read(&steam::grid_dir(root, C).join(format!("{GATED}_hero.png"))), read(&img));
    assert_eq!(api.poll("s-old", C, "cloud,launchOptions")["requests"].as_array().map(Vec::len), Some(0));
}

/// What the fake Steam behind the plugin was asked.
type Asked = Arc<Mutex<Vec<Value>>>;

/// A plugin of account A that can set artwork, with a fake Steam behind
/// it: it fetches each image, writes it where Steam would (or removes it,
/// or points the shortcut's icon at a file) and answers; or, with `fail`,
/// says it couldn't.
fn plugin(api: &Api, root: &Path, asked: Asked, fail: Arc<AtomicBool>, stop: Arc<AtomicBool>) -> JoinHandle<()> {
    let (api, root) = (api.clone(), root.to_path_buf());
    std::thread::spawn(move || {
        while !stop.load(Ordering::SeqCst) {
            let v = api.poll("s1", A, "cloud,launchOptions,artwork,shortcutIcon");
            for req in v["requests"].as_array().cloned().unwrap_or_default() {
                let (id, appid) = (req["id"].as_u64().unwrap(), req["appid"].as_u64().unwrap() as u32);
                let mut answer = "ok=1".to_string();
                if fail.load(Ordering::SeqCst) {
                    answer = "ok=0&error=Steam%20said%20no".into();
                } else {
                    let suffix = |asset: u64| ["p", "_hero", "_logo", ""][asset as usize];
                    let grid = steam::grid_dir(&root, A);
                    match req["kind"].as_str().unwrap() {
                        "artwork" => {
                            // Only the plugin run that took it gets the image.
                            assert_eq!(api.request("GET", &format!("/v1/steam/plugin/art/{id}?session=other")).0, 404);
                            let (s, img) = api.request("GET", &format!("/v1/steam/plugin/art/{id}?session=s1"));
                            assert_eq!((s, img["mime"].as_str()), (200, Some("image/png")), "{img}");
                            let bytes = base64::engine::general_purpose::STANDARD.decode(img["data"].as_str().unwrap()).unwrap();
                            std::fs::write(grid.join(format!("{appid}{}.png", suffix(req["asset"].as_u64().unwrap()))), bytes).unwrap();
                        }
                        "clearArtwork" => {
                            let _ = std::fs::remove_file(grid.join(format!("{appid}{}.png", suffix(req["asset"].as_u64().unwrap()))));
                        }
                        "shortcutIcon" => steam::set_shortcut_icon_field(&root, A, appid, req["path"].as_str().unwrap()).unwrap(),
                        other => panic!("unknown request {other}"),
                    }
                }
                asked.lock().unwrap().push(req.clone());
                let (s, _) = api.request("POST", &format!("/v1/steam/plugin/done/{id}?session=s1&{answer}"));
                assert_eq!(s, 200);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    })
}

/// With a plugin that can, Steam sets the image itself, right away; the
/// account without one gets the files; a plugin that fails leaves it to the
/// files too.
fn through_the_plugin(api: &Api, root: &Path, sc: u32, images: &Path) {
    let asked: Asked = Arc::default();
    let (fail, stop) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let thread = plugin(api, root, asked.clone(), fail.clone(), stop.clone());
    let start = Instant::now();
    while plugin::connected_caps(A).is_none_or(|c| !c.artwork) {
        assert!(start.elapsed() < Duration::from_secs(10), "the plugin didn't connect");
        std::thread::sleep(Duration::from_millis(20));
    }
    let last = || asked.lock().unwrap().last().cloned().unwrap();
    let grid = steam::grid_dir(root, A);

    let cover = png(images, "celeste-cover-live");
    let o = games::set_art_with("celeste", "cover", &cover, true, &steamart::Live).unwrap();
    assert_eq!(o, Outcome { live: true, ..Outcome::default() });
    let req = last();
    assert_eq!((req["kind"].as_str(), req["asset"].as_u64(), req["appid"].as_u64()), (Some("artwork"), Some(0), Some(sc as u64)));
    assert_eq!(read(&grid.join(format!("{sc}p.png"))), read(&cover));
    assert_eq!(restorable("celeste"), ["cover", "wide", "logo"]);

    let icon = png(images, "celeste-icon-live");
    assert!(games::set_art_with("celeste", "icon", &icon, true, &steamart::Live).unwrap().live);
    let icon_file = grid.join(format!("{sc}_icon.png"));
    assert_eq!((last()["kind"].as_str(), last()["path"].as_str()), (Some("shortcutIcon"), Some(&*icon_file.to_string_lossy())));
    assert_eq!(read(&icon_file), read(&icon));
    assert_eq!(steam::find_shortcut(root, A, sc).unwrap().unwrap().icon, icon_file.to_string_lossy());

    // The game in two accounts: A's plugin sets it, B gets the file.
    let wide = png(images, "hollow-wide-live");
    let o = games::set_art_with("hollow", "wide", &wide, true, &steamart::Live).unwrap();
    assert!(o.live);
    assert_eq!((last()["asset"].as_u64(), last()["appid"].as_u64()), (Some(3), Some(HOLLOW as u64)));
    assert_eq!(read(&grid.join(format!("{HOLLOW}.png"))), read(&wide));
    assert_eq!(read(&steam::grid_dir(root, B).join(format!("{HOLLOW}.png"))), read(&wide));
    // Steam had none: putting back clears it, through the plugin for A.
    assert!(restore("hollow", "wide").live);
    assert_eq!((last()["kind"].as_str(), last()["asset"].as_u64()), (Some("clearArtwork"), Some(3)));
    assert!(!grid.join(format!("{HOLLOW}.png")).exists());
    assert!(!steam::grid_dir(root, B).join(format!("{HOLLOW}.png")).exists());

    // The plugin couldn't: Steam's files instead.
    fail.store(true, Ordering::SeqCst);
    let hero = png(images, "celeste-hero-live");
    let o = games::set_art_with("celeste", "hero", &hero, true, &steamart::Live).unwrap();
    assert!(!o.live);
    assert_eq!(read(&grid.join(format!("{sc}_hero.png"))), read(&hero));
    // The icon too: Steam is closed, so its files change.
    let icon2 = png(images, "celeste-icon-2");
    assert!(!games::set_art_with("celeste", "icon", &icon2, true, &steamart::Live).unwrap().live);
    assert_eq!(steam::find_shortcut(root, A, sc).unwrap().unwrap().icon, icon_file.to_string_lossy());
    assert_eq!(read(&icon_file), read(&icon2));

    stop.store(true, Ordering::SeqCst);
    thread.join().unwrap();
}
