//! The Steam plugins as Steam's hands (local API 5,
//! `ludonimbus_core::localapi::plugin`): a plugin polls, takes what the app
//! asks of Steam and answers with what Steam says; what it reports counts
//! for the Steam Cloud recheck while it keeps polling, and Steam's files
//! count otherwise. Spoken to over TCP the way the plugins' backends do, with
//! a temporary data folder and a fake Steam folder. Never real Steam files.
//! One test, because the data folder is chosen through an environment
//! variable.

mod unreadable;

use ludonimbus_core::config::{self, AppConfig, GameEntry, StoreLink, StoreMode};
use ludonimbus_core::localapi::plugin::{self, Caps, Want};
use ludonimbus_core::localapi::{self, Busy, Guard, Host};
use ludonimbus_core::steamcloud::{self, Cloud, Leaving, Recheck, Syncs, Unsure};
use ludonimbus_core::{paths, played, steam};
use serde_json::Value;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use unreadable::Unreadable;

const ACCOUNT: &str = "111111111";
const APPID: u32 = 1000;
const KEY: &str = "fake-game";
/// Backup only, for the take-over refusals.
const BACKED: u32 = 2000;
const BACKED_KEY: &str = "backed-game";

/// The game's own Steam Cloud switch, off, in `sharedconfig.vdf`.
const SHARED_GAME_OFF: &str = "\"UserRoamingConfigStore\"\n{\n\t\"Software\"\n\t{\n\t\t\"Valve\"\n\t\t{\n\t\t\t\"Steam\"\n\t\t\t{\n\t\t\t\t\"apps\"\n\t\t\t\t{\n\t\t\t\t\t\"1000\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"CloudEnabled\"\t\t\"0\"\n\t\t\t\t\t}\n\t\t\t\t}\n\t\t\t}\n\t\t}\n\t}\n}\n";

struct Headless(Busy);

impl Host for Headless {
    fn begin(&self, key: &str) -> Option<Guard> {
        self.0.begin(key)
    }
    fn is_busy(&self, key: &str) -> bool {
        self.0.is_busy(key)
    }
}

/// A client like the plugins' backends: one request per connection.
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

    fn poll(&self, session: &str, account: &str) -> Value {
        let (s, v) =
            self.request("GET", &format!("/v1/steam/plugin/poll?session={session}&kind=test&version=1.0.0&caps=cloud%2ClaunchOptions&account={account}"));
        assert_eq!(s, 200, "{v}");
        v
    }
}

/// Percent-encoding of everything but the unreserved characters, as the
/// plugins send query values.
fn enc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// A plugin that keeps polling as `session` until it gets a request, then
/// answers it with what `answer` makes of it (the answer's query). Returns
/// the request.
fn plugin_answers(api: &Api, session: &'static str, answer: impl Fn(&Value) -> String + Send + 'static) -> JoinHandle<Value> {
    plugin_answers_as(api, session, ACCOUNT, answer)
}

/// [`plugin_answers`] for a plugin that says it is signed in to `account`.
fn plugin_answers_as(api: &Api, session: &'static str, account: &'static str, answer: impl Fn(&Value) -> String + Send + 'static) -> JoinHandle<Value> {
    let api = api.clone();
    std::thread::spawn(move || {
        let start = Instant::now();
        loop {
            let v = api.poll(session, account);
            if let Some(req) = v["requests"].as_array().and_then(|a| a.first()).cloned() {
                let (s, _) = api.request("POST", &format!("/v1/steam/plugin/done/{}?session={session}&{}", req["id"], answer(&req)));
                assert_eq!(s, 200);
                return req;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "no request came");
            std::thread::sleep(Duration::from_millis(100));
        }
    })
}

fn library(root: &Path) {
    let steam_root = root.join("steam");
    std::fs::create_dir_all(steam_root.join("userdata").join(ACCOUNT)).unwrap();
    let mut cfg = AppConfig::default();
    cfg.device.name = "PC".into();
    cfg.language = "en".into();
    cfg.steam.root = Some(steam_root);
    cfg.steam.account = Some(ACCOUNT.into());
    let game = |key: &str, appid: u32, mode: StoreMode| GameEntry {
        key: key.into(),
        name: key.into(),
        saves: vec!["{steamuser}/x/**".into()],
        auto_sync: true,
        store: Some(StoreLink { account: ACCOUNT.into(), appid, mode, ..Default::default() }),
        ..Default::default()
    };
    cfg.games.push(game(KEY, APPID, StoreMode::Managed));
    cfg.games.push(game(BACKED_KEY, BACKED, StoreMode::Backup));
    config::update(|c| {
        *c = cfg.clone();
        Ok(())
    })
    .unwrap();
}

fn mode(key: &str) -> StoreMode {
    config::load().unwrap().game(key).unwrap().store.as_ref().unwrap().mode
}

/// The entry [`steamcloud::recheck`] gave back to Steam Cloud, backup only;
/// `None` while Steam Cloud is still off.
fn demoted(game: &GameEntry) -> Option<GameEntry> {
    let found = steamcloud::recheck(game);
    match found.stands {
        Recheck::Off => None,
        Recheck::On { noted: true } => Some(found.game),
        other => panic!("{}: {other:?}", game.key),
    }
}

fn set_mode(key: &str, mode: StoreMode) {
    config::update(|c| {
        c.game_mut(key).unwrap().store.as_mut().unwrap().mode = mode;
        Ok(())
    })
    .unwrap();
}

#[test]
fn steam_through_the_plugin() {
    let tmp = tempfile::tempdir().unwrap();
    std::env::set_var("LUDONIMBUS_HOME", tmp.path().join("home"));
    library(tmp.path());
    let server = localapi::start(Headless(Busy::default())).unwrap();
    let api = Api { port: server.port(), token: server.info().token };

    // Steam says nobody is signed in, unless a step says otherwise (never
    // the registry of the computer running the tests).
    plugin::pretend_signed_in("");
    exchange(&api);
    said_while_it_cant_be_written_down(&api);
    collections(&api);
    running(&api);
    account_zero(&api);
    recheck_precedence(&api, tmp.path());
}

/// What Steam runs (API 12) goes along with a poll: such a game is being
/// played, whatever its program is called, here and (written down) for other
/// programs; a plugin that stops saying so leaves it to the programs again.
fn running(api: &Api) {
    let poll = |run: &str| {
        let (s, v) = api.request("GET", &format!("/v1/steam/plugin/poll?session=s1&kind=test&version=1.0.0&caps=cloud%2ClaunchOptions&account={ACCOUNT}{run}"));
        assert_eq!(s, 200, "{v}");
    };
    let game = |key: &str| config::load().unwrap().game(key).cloned().unwrap();
    let phase = |appid: u32| api.request("GET", &format!("/v1/steam/apps/{appid}?account={ACCOUNT}")).1["phase"].as_str().map(str::to_string);
    let file = || -> Value { serde_json::from_slice(&std::fs::read(localapi::agent_file().with_file_name("steam-plugin.json")).unwrap()).unwrap() };
    // An older plugin says nothing.
    poll("");
    assert!(!plugin::Running::load().says_something());
    assert_eq!((phase(APPID).as_deref(), played::now(&game(KEY))), (Some("idle"), false));
    // Steam runs one of the two.
    poll(&format!("&run={APPID}%2C769"));
    let says = plugin::Running::load();
    assert_eq!((says.says(&game(KEY)), says.says(&game(BACKED_KEY))), (Some(true), Some(false)));
    assert_eq!((phase(APPID).as_deref(), phase(BACKED).as_deref()), (Some("playing"), Some("idle")));
    assert!(played::now(&game(KEY)) && !played::now(&game(BACKED_KEY)));
    assert_eq!(file()["plugins"]["s1"]["running"], serde_json::json!([APPID, 769]));
    // While it runs, its saves aren't touched from inside Steam.
    assert_eq!(api.request("POST", &format!("/v1/games/{KEY}/sync")).0, 409);
    // Steam runs nothing: that is said too.
    poll("&run=");
    assert_eq!(plugin::Running::load().says(&game(KEY)), Some(false));
    assert_eq!((phase(APPID).as_deref(), file()["plugins"]["s1"]["running"].clone()), (Some("idle"), serde_json::json!([])));
    // The plugin of another account says nothing about this one's games.
    poll("");
    let (s, _) = api.request("GET", &format!("/v1/steam/plugin/poll?session=s-other&kind=test&caps=cloud&account=222222222&run={APPID}"));
    assert_eq!(s, 200);
    assert_eq!(plugin::Running::load().says(&game(KEY)), None);
}

/// The library's collections and Steam's (API 8): the plugin hears how Steam
/// should be for the library's games in its account; the library's
/// collection renamed in Steam is renamed here, deleted there it stops.
fn collections(api: &Api) {
    let path = |q: &str| format!("/v1/steam/plugin/collections?session=s1&account={ACCOUNT}{q}");
    let (s, v) = api.request("POST", &path(""));
    assert_eq!(s, 200, "{v}");
    let want = &v["want"];
    assert_eq!((want["enabled"].as_bool(), want["name"].as_str()), (Some(true), Some("Ludonimbus")), "{v}");
    let mut apps: Vec<u64> = want["apps"].as_array().unwrap().iter().map(|x| x.as_u64().unwrap()).collect();
    apps.sort();
    assert_eq!(apps, [APPID as u64, BACKED as u64]);
    // No cloud: no cards, so nothing can be on a collection but the library's.
    assert_eq!(want["cards"].as_array().map(Vec::len), Some(0), "{v}");
    // API 13: what isn't in Steam, or is called otherwise now.
    assert_eq!((want["own"][0].as_str(), want["favoriteOff"].as_bool()), (Some("Ludonimbus"), Some(false)), "{v}");
    assert!(want["off"].is_object() && want["gone"].is_array() && want["renamed"].is_object(), "{v}");
    assert_eq!((v["applied"].as_u64(), v["more"].as_bool()), (Some(0), Some(false)));
    // What went wrong in Steam is only logged.
    assert_eq!(api.request("POST", &path(&format!("&error={}", enc("Save: no answer in 5 s")))).0, 200);
    // A plugin that can't read Steam's account: the one its run polls with,
    // said back for it to keep what it synced under.
    let (s, v) = api.request("POST", "/v1/steam/plugin/collections?session=s1");
    assert_eq!((s, v["account"].as_str()), (200, Some(ACCOUNT)), "{v}");
    assert_eq!(api.request("POST", "/v1/steam/plugin/collections?session=never-polled").0, 400, "nobody knows the account");
    // How its sync stands goes along with a poll (and into the log).
    let poll = |cs: &str| {
        api.request(
            "GET",
            &format!("/v1/steam/plugin/poll?session=s1&kind=test&version=1.0.0&caps=cloud%2ClaunchOptions%2Ccollections&account={ACCOUNT}&cs={cs}"),
        )
    };
    assert_eq!(poll("wait").0, 200);
    assert_eq!(poll(&enc("err:Save: no answer in 5 s")).0, 200);
    // Not JSON: refused.
    assert_eq!(api.request("POST", &path(&format!("&d={}", enc("{oops")))).0, 400);
    // The ones it left in Steam though they are off (API 13), until it says otherwise.
    assert_eq!(api.request("POST", &path(&format!("&left={}", enc(r#"["RPG","Ludonimbus"]"#)))).0, 200);
    assert_eq!(poll("ok").0, 200);
    assert_eq!(plugin::left(ACCOUNT), ["Ludonimbus", "RPG"]);
    assert!(plugin::left("222222222").is_empty());
    assert_eq!(api.request("POST", &path("")).0, 200);
    assert!(plugin::left(ACCOUNT).is_empty());
    // Renamed in Steam, then deleted there.
    let (s, v) = api.request("POST", &path(&format!("&d={}", enc(r#"{"name":"Ludonimbus 库"}"#))));
    assert_eq!((s, v["want"]["name"].as_str()), (200, Some("Ludonimbus 库")), "{v}");
    let (_, v) = api.request("POST", &path(&format!("&d={}", enc(r#"{"deleted":true}"#))));
    assert_eq!(v["want"]["enabled"].as_bool(), Some(false), "{v}");
    assert!(!config::load().unwrap().steam_collections.enabled);
    // One in Steam that this plugin doesn't know: still off, so it goes.
    let (s, v) = api.request("POST", &path(&format!("&d={}", enc(r#"{"stray":true,"gone":["RPG"]}"#))));
    assert_eq!((s, v["applied"].as_u64(), v["want"]["enabled"].as_bool()), (200, Some(0), Some(false)), "{v}");
    config::update(|c| {
        c.steam_collections = Default::default();
        Ok(())
    })
    .unwrap();
}

/// Requests wait for a plugin's poll, go only to a plugin of their account,
/// and come back with what Steam says; the plugin's answers and reports are
/// written down for other programs.
fn exchange(api: &Api) {
    // No plugin yet (an older plugin never polls): nothing can be asked, and
    // a game can't be handed over from Steam.
    assert_eq!(plugin::connected(ACCOUNT), None);
    let (s, v) = api.request("POST", &format!("/v1/games/{BACKED_KEY}/steam-cloud/take-over"));
    assert!(s == 409 && v["error"].as_str().unwrap().contains("plugin"), "{v}");

    // A plugin polls: it is connected, learns the games to report, and is
    // told to send its reports (this program hasn't heard from it before).
    let v = api.poll("s1", ACCOUNT);
    assert_eq!(v["resend"].as_bool(), Some(true));
    assert_eq!(v["apiVersion"].as_u64(), Some(13));
    let mut watch: Vec<u64> = v["watch"].as_array().unwrap().iter().map(|x| x.as_u64().unwrap()).collect();
    watch.sort();
    assert_eq!(watch, [APPID as u64, BACKED as u64]);
    assert_eq!(v["requests"].as_array().map(Vec::len), Some(0));
    assert_eq!(api.poll("s1", ACCOUNT)["resend"].as_bool(), Some(false));
    assert_eq!(plugin::connected(ACCOUNT), Some(Caps { cloud: true, launch_options: true, ..Caps::default() }));
    // Signed in to another account, it can't do anything for this one.
    assert_eq!(plugin::connected("222222222"), None);
    // Bad polls.
    assert_eq!(api.request("GET", "/v1/steam/plugin/poll?session=a%2Fb").0, 400);
    assert_eq!(api.request("GET", "/v1/steam/plugin/poll").0, 400);

    // A game that isn't backup only isn't handed over.
    let (s, v) = api.request("POST", &format!("/v1/games/{KEY}/steam-cloud/take-over"));
    assert!(s == 409 && v["error"].as_str().unwrap().contains("backup only"), "{v}");

    // A report on its own.
    let (s, _) = api.request(
        "POST",
        &format!("/v1/steam/apps/{APPID}/report?session=s1&account={ACCOUNT}&available=1&accountEnabled=1&appEnabled=1&status=3&launchOptions=-novid"),
    );
    assert_eq!(s, 200);
    let r = plugin::fresh(ACCOUNT, APPID).expect("a fresh report");
    assert!(r.on());
    assert_eq!((r.synced(), r.launch_options.as_deref()), (Some(true), Some("-novid")));
    assert_eq!(api.request("POST", &format!("/v1/steam/apps/{APPID}/report?session=s1&account={ACCOUNT}&available=1")).0, 400);
    // Without an account, from a plugin run that never polled (one that polls
    // reports for the account it works for: account_zero).
    assert_eq!(api.request("POST", &format!("/v1/steam/apps/{APPID}/report?session=s-new&available=1&accountEnabled=1&appEnabled=1")).0, 400);

    // Another program here asks through the API (API 12): what the plugins
    // can do, and something of Steam, with the plugin's answer.
    let (s, v) = api.request("GET", &format!("/v1/steam/plugin/caps?account={ACCOUNT}"));
    assert_eq!((s, v["connected"]["launchOptions"].as_bool(), v["signedIn"]["cloud"].as_bool()), (200, Some(true), Some(true)), "{v}");
    let (s, v) = api.request("GET", "/v1/steam/plugin/caps?account=222222222");
    assert_eq!((s, v["connected"].clone(), v["signedIn"].clone()), (200, Value::Null, Value::Null), "{v}");
    let want = enc(&serde_json::to_string(&Want::LaunchOptions("-x \"y z\"".into())).unwrap());
    let asker = api.clone();
    let asking = std::thread::spawn(move || asker.request("POST", &format!("/v1/steam/plugin/ask?account={ACCOUNT}&appid={APPID}&wait=10&want={want}")));
    let plugin = plugin_answers(api, "s1", |_| format!("ok=1&available=1&accountEnabled=1&appEnabled=1&status=3&launchOptions={}", enc("-x \"y z\"")));
    let req = plugin.join().unwrap();
    assert_eq!((req["kind"].as_str(), req["value"].as_str()), (Some("launchOptions"), Some("-x \"y z\"")));
    let (s, v) = asking.join().unwrap();
    assert_eq!((s, v["report"]["launchOptions"].as_str()), (200, Some("-x \"y z\"")), "{v}");
    // The plugin couldn't: said so, in its words. And what isn't a request.
    let want = enc("\"read\"");
    let asker = api.clone();
    let asking = std::thread::spawn(move || asker.request("POST", &format!("/v1/steam/plugin/ask?account={ACCOUNT}&appid={APPID}&want={want}")));
    plugin_answers(api, "s1", |_| "ok=0&error=nope".into()).join().unwrap();
    let (s, v) = asking.join().unwrap();
    assert!(s == 409 && v["error"].as_str().unwrap().contains("nope"), "{s} {v}");
    for bad in ["want=%22fly%22", "want=read", ""] {
        assert_eq!(api.request("POST", &format!("/v1/steam/plugin/ask?account={ACCOUNT}&appid={APPID}&{bad}")).0, 400, "{bad}");
    }
    assert_eq!(api.request("POST", "/v1/steam/plugin/ask?appid=1&want=%22read%22").0, 400, "no account");
    // What it said last is what counts for the rest.
    api.request(
        "POST",
        &format!("/v1/steam/apps/{APPID}/report?session=s1&account={ACCOUNT}&available=1&accountEnabled=1&appEnabled=1&status=3&launchOptions=-novid"),
    );

    // Synced before launch (API 12): a game Steam installed waits for it; a
    // key nobody has, and a bad word.
    let (s, v) = api.request("POST", &format!("/v1/games/{BACKED_KEY}/steam-sync?on=1"));
    assert_eq!((s, v["sync"].as_str()), (200, Some("waiting")), "{v}");
    assert_eq!(api.request("GET", &format!("/v1/steam/apps/{BACKED}?account={ACCOUNT}")).1["wantsSync"].as_bool(), Some(true));
    let (s, v) = api.request("POST", &format!("/v1/games/{BACKED_KEY}/steam-sync?on=0"));
    assert_eq!((s, v["sync"].as_str()), (200, Some("off")), "{v}");
    assert_eq!(api.request("POST", "/v1/games/no-such-game/steam-sync?on=1").0, 404);
    assert_eq!(api.request("POST", &format!("/v1/games/{BACKED_KEY}/steam-sync?on=maybe")).0, 400);

    // Turning Steam Cloud off: a plugin of another account doesn't get the
    // request; this account's plugin does, and answers with Steam's new state.
    let asking = std::thread::spawn(|| plugin::ask(ACCOUNT, APPID, Want::Cloud(false)));
    std::thread::sleep(Duration::from_millis(100));
    for _ in 0..5 {
        let v = api.poll("s-other", "222222222");
        assert_eq!(v["requests"].as_array().map(Vec::len), Some(0), "{v}");
        std::thread::sleep(Duration::from_millis(50));
    }
    let plugin = plugin_answers(api, "s1", |_| "ok=1&available=1&accountEnabled=1&appEnabled=0&status=3&launchOptions=-novid".into());
    let after = asking.join().unwrap().unwrap();
    let req = plugin.join().unwrap();
    assert_eq!((req["kind"].as_str(), req["on"].as_bool(), req["appid"].as_u64()), (Some("cloud"), Some(false), Some(APPID as u64)));
    assert!(!after.on() && after.available && !after.app_enabled);
    // Written down: other programs (the launch wrapper) see Steam Cloud off.
    assert!(!plugin::fresh(ACCOUNT, APPID).unwrap().on());

    // Launch options travel both ways intact: quotes, spaces, backslashes,
    // `%`, letters beyond ASCII.
    let options = r#""C:\Program Files\Ludonimbus\ludonimbus-run.exe" --game fake-game -- %command% -lang=日本語 +x"#;
    let plugin =
        plugin_answers(api, "s1", |req| format!("ok=1&available=1&accountEnabled=1&appEnabled=0&launchOptions={}", enc(req["value"].as_str().unwrap())));
    let after = plugin::ask(ACCOUNT, APPID, Want::LaunchOptions(options.into())).unwrap();
    let req = plugin.join().unwrap();
    assert_eq!((req["kind"].as_str(), req["value"].as_str()), (Some("launchOptions"), Some(options)));
    assert_eq!(after.launch_options.as_deref(), Some(options));
    assert_eq!(plugin::fresh(ACCOUNT, APPID).unwrap().launch_options.as_deref(), Some(options));

    // A plugin that couldn't do it says why.
    let plugin = plugin_answers(api, "s1", |_| "ok=0&error=Steam%20said%20no&available=1&accountEnabled=1&appEnabled=1".into());
    let err = format!("{:#}", plugin::ask(ACCOUNT, APPID, Want::Cloud(false)).unwrap_err());
    plugin.join().unwrap();
    assert!(err.contains("Steam said no"), "{err}");
    // An answer to a request nobody waits for any more is ignored.
    assert_eq!(api.request("POST", "/v1/steam/plugin/done/999999?session=s1&ok=1").0, 200);
    assert_eq!(api.request("POST", "/v1/steam/plugin/done/abc?session=s1&ok=1").0, 400);
}

/// What the plugins say is written down for the other programs. While that
/// file can't be read, nothing is written over what it says of other games,
/// and what the app asks of Steam is still done and answered; what was said
/// meanwhile is written down once the file can be read again.
fn said_while_it_cant_be_written_down(api: &Api) {
    let report = |appid: u32, on: u8| {
        let q = format!("session=s1&account={ACCOUNT}&available=1&accountEnabled=1&appEnabled={on}");
        assert_eq!(api.request("POST", &format!("/v1/steam/apps/{appid}/report?{q}")).0, 200);
    };
    let on = |appid: u32| plugin::fresh(ACCOUNT, appid).map(|r| r.on());
    report(APPID, 1);
    report(BACKED, 1);
    let held = Unreadable::now(paths::data_dir().join("steam-plugin.json"));
    let plugin = plugin_answers(api, "s1", |_| "ok=1&available=1&accountEnabled=1&appEnabled=0".into());
    assert!(!plugin::ask(ACCOUNT, APPID, Want::Cloud(false)).unwrap().on());
    plugin.join().unwrap();
    api.poll("s1", ACCOUNT);
    assert!(plugin::Reports::load().unread());
    assert_eq!((on(APPID), on(BACKED)), (None, None));
    drop(held);
    api.poll("s1", ACCOUNT);
    assert_eq!((on(APPID), on(BACKED)), (Some(false), Some(true)));
}

/// A plugin that says its account is 0 (one did while Steam's page wasn't
/// ready) works for the account Steam itself says is signed in; signed in
/// to another one, a request for this account isn't taken, and the error
/// says why.
fn account_zero(api: &Api) {
    plugin::pretend_signed_in(ACCOUNT);
    let v = api.poll("s-zero", "0");
    assert_eq!(v["watch"].as_array().map(Vec::len), Some(2), "{v}");
    // Its reports count for that account too.
    let (s, _) = api.request("POST", &format!("/v1/steam/apps/{APPID}/report?session=s-zero&account=0&available=1&accountEnabled=1&appEnabled=1&status=4"));
    assert_eq!(s, 200);
    assert_eq!(plugin::fresh(ACCOUNT, APPID).unwrap().status, Some(4));
    assert!(plugin::fresh("0", APPID).is_none());
    let plugin = plugin_answers_as(api, "s-zero", "0", |_| "ok=1&available=1&accountEnabled=1&appEnabled=1&status=3".into());
    let after = plugin::ask(ACCOUNT, APPID, Want::Read).unwrap();
    assert_eq!(plugin.join().unwrap()["kind"].as_str(), Some("read"));
    assert_eq!(after.status, Some(3));

    // Steam is signed in to another account: the plugin keeps polling and
    // never gets this account's request, and the error says why.
    plugin::pretend_signed_in("222222222");
    let polling = {
        let api = api.clone();
        std::thread::spawn(move || {
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(12) {
                let v = api.poll("s-zero", "0");
                assert_eq!(v["requests"].as_array().map(Vec::len), Some(0), "{v}");
                std::thread::sleep(Duration::from_millis(200));
            }
        })
    };
    let err = format!("{:#}", plugin::ask(ACCOUNT, APPID, Want::Read).unwrap_err());
    assert!(err.contains("another account"), "{err}");
    polling.join().unwrap();
    plugin::pretend_signed_in("");
}

/// The recheck before a sync: a fresh report from a plugin that still polls
/// counts first (it sees Steam's switch live); otherwise Steam's files, once
/// they are newer than what a plugin said last. A game found with Steam Cloud
/// on again goes back to backup only.
fn recheck_precedence(api: &Api, root: &Path) {
    let shared = steam::sharedconfig_path(&root.join("steam"), ACCOUNT);
    let report = |app_enabled: bool| {
        let q = format!("session=s1&account={ACCOUNT}&available=1&accountEnabled=1&appEnabled={}", if app_enabled { 1 } else { 0 });
        assert_eq!(api.request("POST", &format!("/v1/steam/apps/{APPID}/report?{q}")).0, 200);
    };
    let entry = || config::load().unwrap().game(KEY).unwrap().clone();
    let recheck = || demoted(&entry());
    let cant_tell = |why: Unsure| assert_eq!(steamcloud::recheck(&entry()).stands, Recheck::CantTell(why));
    let steam_writes = || {
        std::fs::create_dir_all(shared.parent().unwrap()).unwrap();
        std::fs::write(&shared, SHARED_GAME_OFF).unwrap();
        std::fs::File::options().write(true).open(&shared).unwrap().set_modified(std::time::SystemTime::now()).unwrap();
    };
    // The account's plugin polls (again, after the steps before).
    api.poll("s1", ACCOUNT);

    // Steam's files say the switch is on (no file says it's off), and Steam
    // itself says off, live: the plugin counts. Managed stays managed.
    set_mode(KEY, StoreMode::Managed);
    report(false);
    assert!(recheck().is_none());
    assert_eq!(mode(KEY), StoreMode::Managed);
    let status = steamcloud::status(&config::load().unwrap(), config::load().unwrap().game(KEY).unwrap()).unwrap();
    assert_eq!((status.shown.cloud, status.shown.syncs, status.plugin.map(|p| p.cloud)), (Cloud::Off, Syncs::Ludonimbus, Some(true)));

    // Steam's files say off, and Steam says it is on again (the switch
    // turned itself back on): back to backup only.
    steam_writes();
    report(true);
    let demoted = recheck().expect("Steam Cloud is on again");
    assert_eq!(demoted.store.unwrap().mode, StoreMode::Backup);
    assert_eq!(mode(KEY), StoreMode::Backup);

    // The plugin is gone. Steam's files are from before it said that the
    // switch is on, and say off: nothing tells how it is now, and nothing is
    // decided. Once Steam has written them (it closed), they count: off,
    // managed stays managed.
    set_mode(KEY, StoreMode::Managed);
    let file = localapi::agent_file().with_file_name("steam-plugin.json");
    let edit = |change: &dyn Fn(&mut Value)| {
        let mut seen: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        change(&mut seen);
        std::fs::write(&file, serde_json::to_vec(&seen).unwrap()).unwrap();
    };
    edit(&|seen| seen["plugins"].as_object_mut().unwrap().values_mut().for_each(|p| p["seenAt"] = "2020-01-01T00:00:00Z".into()));
    assert!(plugin::fresh(ACCOUNT, APPID).is_none());
    cant_tell(Unsure::NotWritten);
    assert_eq!(mode(KEY), StoreMode::Managed);
    steam_writes();
    assert!(recheck().is_none());
    assert_eq!(mode(KEY), StoreMode::Managed);
    // Without that file the switch reads on, as the plugin said: back to
    // backup only.
    std::fs::remove_file(&shared).unwrap();
    assert!(recheck().is_some());
    assert_eq!(mode(KEY), StoreMode::Backup);
    // No plugin ever said that the game has Steam Cloud, and there are no
    // settings of Steam's here to say so: that can't be told. Steam's list of
    // the game's files in its cloud does.
    set_mode(KEY, StoreMode::Managed);
    edit(&|seen| seen["apps"] = serde_json::json!({}));
    cant_tell(Unsure::CantRead);
    assert_eq!(mode(KEY), StoreMode::Managed);
    let cache = root.join("steam").join("userdata").join(ACCOUNT).join(APPID.to_string()).join("remotecache.vdf");
    std::fs::create_dir_all(cache.parent().unwrap()).unwrap();
    std::fs::write(&cache, format!("\"{APPID}\"\n{{\n}}\n")).unwrap();
    assert!(recheck().is_some());
    assert_eq!(mode(KEY), StoreMode::Backup);

    // Taken over through the plugin: Steam itself said the switch is off
    // since Steam's files were written (here there are none). They can't
    // tell how it is now, and nothing is decided by them: managed, and Steam
    // Cloud off for Ludonimbus's sake, stay as they are.
    config::update(|c| {
        let s = c.game_mut(KEY).unwrap().store.as_mut().unwrap();
        s.mode = StoreMode::Managed;
        s.cloud_turned_off = true;
        s.cloud_turned_off_at = Some(chrono::Utc::now());
        Ok(())
    })
    .unwrap();
    let link = || config::load().unwrap().game(KEY).unwrap().store.clone().unwrap();
    cant_tell(Unsure::NotWritten);
    assert_eq!((link().mode, link().cloud_turned_off), (StoreMode::Managed, true));
    // A plugin that polls again says how it is, whatever the files: off,
    // managed stays managed; on, backup only, and Steam Cloud is no longer
    // off for Ludonimbus.
    api.poll("s1", ACCOUNT);
    report(false);
    assert!(recheck().is_none());
    assert_eq!((link().mode, link().cloud_turned_off), (StoreMode::Managed, true));
    report(true);
    assert!(recheck().is_some());
    let back = link();
    assert_eq!((back.mode, back.cloud_turned_off, back.cloud_turned_off_at), (StoreMode::Backup, false, None));

    // The window's word on who syncs the game, and the confirmation's as it
    // leaves the library, go by the plugin too: Steam Cloud goes on again
    // only where it is off for Ludonimbus's sake, and Steam says that the
    // game has it. Whether the game is given back to Steam Cloud before
    // Ludonimbus lets go of it doesn't: that is the rule that refuses to
    // stop syncing it, which goes by the note.
    let said = |available: bool, app_enabled: bool| {
        let q = format!("session=s1&account={ACCOUNT}&available={}&accountEnabled=1&appEnabled={}", u8::from(available), u8::from(app_enabled));
        assert_eq!(api.request("POST", &format!("/v1/steam/apps/{APPID}/report?{q}")).0, 200);
        let cfg = config::load().unwrap();
        let game = cfg.game(KEY).unwrap();
        let status = steamcloud::status(&cfg, game).unwrap();
        assert_eq!(status.first.none.is_some(), steamcloud::may_stop_syncing(&cfg, game).is_err());
        (status.shown.syncs, status.leaving, status.first.none.is_some())
    };
    assert_eq!(said(true, false), (Syncs::Off, Leaving::StaysOff, false), "backup only, never turned off for Ludonimbus");
    config::update(|c| {
        let s = c.game_mut(KEY).unwrap().store.as_mut().unwrap();
        s.mode = StoreMode::Managed;
        s.cloud_turned_off = true;
        Ok(())
    })
    .unwrap();
    assert_eq!(said(true, false), (Syncs::Ludonimbus, Leaving::TurnsOn, true));
    assert_eq!(said(false, false), (Syncs::Ludonimbus, Leaving::AsItIs, true), "no Steam Cloud for the game, as the plugin says");
    assert_eq!(said(true, true), (Syncs::SteamCloudAgain, Leaving::AsItIs, true));
}
