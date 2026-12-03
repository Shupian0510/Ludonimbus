//! Quark through the OpenList server Ludonimbus runs (see [`crate::openlist`]),
//! and Baidu Netdisk the same way ([`Quark::open_at`] with
//! [`openlist::BAIDU_MOUNT`]): both are OpenList drives behind one WebDAV
//! user, with the same listing cache.
//!
//! Plain WebDAV underneath, with three changes. The first two were measured
//! on a real account (docs/archive/plan-phase3.md section 1.4):
//! - uploads go straight to the final name: Quark uploads are atomic, and the
//!   temporary-file rename costs about 5 s per file;
//! - OpenList caches listings, so folders other devices write to are listed
//!   fresh (about 0.3 s) before reading them. Quark's driver finds a folder
//!   through its parent's (cached) listing, so a folder another device created
//!   is only found after refreshing its parent: see [`refresh_walk`];
//! - an upload that OpenList's WebDAV fails is tried again through OpenList's
//!   own API ([`Quark::put`]).

use super::baidu;
use super::part::Opened;
use super::store::{check_path, join, Entry, Store};
use super::webdav::WebDav;
use super::Unavailable;
use crate::openlist::{self, Api};
use crate::tr;
use anyhow::{anyhow, Context, Result};
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A folder refreshed this recently is not refreshed again (reading many
/// files of one folder in a row).
const FRESH_FOR: Duration = Duration::from_secs(10);

/// Refresh `dir`; when OpenList doesn't know it (`try_one` returns
/// `Ok(false)`: a folder created elsewhere after its parent was cached),
/// refresh the parents first and try once more. A folder that is still not
/// found really doesn't exist, which is fine: its listing is empty.
fn refresh_walk(dir: &str, try_one: &mut dyn FnMut(&str) -> Result<bool>) -> Result<()> {
    if try_one(dir)? || dir.is_empty() {
        return Ok(());
    }
    refresh_walk(Quark::parent(dir), try_one)?;
    try_one(dir)?;
    Ok(())
}

pub struct Quark {
    dav: WebDav,
    /// Where the drive is mounted in OpenList.
    mount: &'static str,
    port: u16,
    /// OpenList's admin password, read once when opening.
    admin: String,
    folder: String,
    /// Signed in to OpenList's API on first use. Taken out of the lock for
    /// each call, so one slow listing doesn't hold up the other threads.
    api: Mutex<Option<Arc<Api>>>,
    refreshed: Mutex<HashMap<String, Instant>>,
}

impl Quark {
    /// Start OpenList if needed and open the Ludonimbus folder in Quark.
    pub fn open(folder: &str, timeout: Duration) -> Result<Quark> {
        Self::open_at(openlist::QUARK_MOUNT, folder, timeout)
    }

    /// The same for the drive mounted at `mount` (Baidu Netdisk:
    /// [`openlist::BAIDU_MOUNT`]).
    pub fn open_at(mount: &'static str, folder: &str, timeout: Duration) -> Result<Quark> {
        let run = openlist::ensure_running()?;
        let password = openlist::webdav_password()?;
        let admin = openlist::admin_password()?;
        // The WebDAV user's base path is the Ludonimbus folder itself. When
        // to try again is decided here ([`Quark::retry`]): OpenList answers
        // 5xx at once when Quark can't be reached, and waiting on that would
        // hold up a game.
        let dav =
            WebDav::new(&format!("http://127.0.0.1:{}/dav/", run.port), openlist::webdav_user(), &password, "", timeout)?.direct_uploads().without_retries();
        Ok(Quark {
            dav,
            mount,
            port: run.port,
            admin,
            folder: folder.trim_matches('/').to_string(),
            api: Mutex::new(None),
            refreshed: Mutex::new(HashMap::new()),
        })
    }

    /// The whole drive mounted at `mount`, for game files already in it
    /// ([`super::outside_store`]): OpenList's WebDAV as its admin (on this
    /// PC only), since the Ludonimbus user sees only the Ludonimbus folder.
    /// Listed fresh like the Ludonimbus folder is: the files there come from
    /// other apps, which OpenList's cache hears nothing of.
    pub fn whole_drive(mount: &'static str, timeout: Duration) -> Result<Quark> {
        let run = openlist::ensure_running()?;
        let admin = openlist::admin_password()?;
        let dav = WebDav::new(&format!("http://127.0.0.1:{}/dav/", run.port), "admin", &admin, mount.trim_matches('/'), timeout)?.without_retries();
        Ok(Quark { dav, mount, port: run.port, admin, folder: String::new(), api: Mutex::new(None), refreshed: Mutex::new(HashMap::new()) })
    }

    /// List `dir` (relative to the Ludonimbus folder) straight from Quark,
    /// so OpenList's cache has what other devices wrote.
    fn refresh(&self, dir: &str) -> Result<()> {
        let dir = dir.trim_matches('/');
        if self.refreshed.lock().unwrap_or_else(|e| e.into_inner()).get(dir).is_some_and(|t| t.elapsed() < FRESH_FOR) {
            return Ok(());
        }
        refresh_walk(dir, &mut |d| self.refresh_one(d))?;
        self.refreshed.lock().unwrap_or_else(|e| e.into_inner()).insert(dir.to_string(), Instant::now());
        Ok(())
    }

    /// OpenList's API, signing in when this store hasn't yet.
    fn api(&self) -> Result<Arc<Api>> {
        if let Some(api) = self.api.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            return Ok(api);
        }
        let api = Arc::new(Api::login_as(self.port, &self.admin)?);
        *self.api.lock().unwrap_or_else(|e| e.into_inner()) = Some(api.clone());
        Ok(api)
    }

    /// A call to OpenList's API, after signing in to OpenList again, once,
    /// when its own sign-in ran out while this store was open (it lasts 48
    /// hours). The drive's sign-in behind it may be fine.
    fn call<T>(&self, f: impl Fn(&Api) -> Result<T>) -> Result<T> {
        let done = f(self.api()?.as_ref());
        if !done.as_ref().is_err_and(openlist::is_session_expired) {
            return done;
        }
        *self.api.lock().unwrap_or_else(|e| e.into_inner()) = None;
        f(self.api()?.as_ref())
    }

    /// Where `path` (relative to the Ludonimbus folder, or to the whole
    /// drive's top) is in OpenList.
    fn full(&self, path: &str) -> String {
        format!("/{}", join(&[self.mount, &self.folder, path]))
    }

    /// One forced listing; `Ok(false)` when OpenList doesn't find the folder.
    fn refresh_one(&self, dir: &str) -> Result<bool> {
        match self.call(|api| api.refresh(&self.full(dir))) {
            Ok(()) => Ok(true),
            Err(e) if format!("{e:#}").to_lowercase().contains("not found") => Ok(false),
            Err(e) => Err(self.refused(dir, e)),
        }
    }

    /// What an error of OpenList's API about `path` means: the drive's sign-in
    /// ran out, a full Baidu Netdisk, or something that may pass.
    fn refused(&self, path: &str, e: anyhow::Error) -> anyhow::Error {
        if e.downcast_ref::<Unavailable>().is_some() {
            return e;
        }
        let text = format!("{e:#}");
        let on_baidu = self.mount == openlist::BAIDU_MOUNT;
        // Not by the path it may name: "games/cookie-clicker".
        let said = path.split('/').filter(|part| !part.is_empty()).fold(text.clone(), |said, part| said.replace(part, ""));
        if openlist::is_login_error(&said) {
            return match on_baidu {
                true => anyhow!(tr!("百度网盘登录已失效，请在设置里重新登录", "The Baidu Netdisk sign-in has expired. Sign in again in Settings")),
                false => anyhow!(tr!("夸克网盘登录已失效，请在设置里重新扫码登录", "The Quark sign-in has expired. Scan the QR code again in Settings")),
            };
        }
        on_baidu.then(|| openlist::baidu_errno(&text)).flatten().and_then(baidu::told_apart).unwrap_or_else(|| anyhow!(Unavailable(text)))
    }

    /// Upload through OpenList's own API, for an upload its WebDAV failed:
    /// - WebDAV looks for the file in the drive's listing once it is up, and
    ///   answers 500 when Quark doesn't show it yet;
    /// - WebDAV answers 423 while another request is at the same path;
    /// - WebDAV only ever says "Internal Server Error". The API says what
    ///   Quark or Baidu Netdisk answered.
    fn put<R: Read>(&self, path: &str, len: u64, open: impl Fn() -> Result<R>) -> Result<()> {
        check_path(path)?;
        let to = self.full(path);
        self.call(|api| api.put(&to, len, open()?)).map_err(|e| self.refused(path, e))
    }

    /// Writes are retried twice (after 2 s and 4 s) when Quark or OpenList
    /// fails for the moment, refreshing the parent folder in between: a
    /// folder Quark has just created may not show up in its listing yet.
    /// Reads are not retried, so a missing network doesn't hold up a game.
    /// `f` is told whether this is another try.
    fn retry<T>(&self, path: &str, what: &str, mut f: impl FnMut(bool) -> Result<T>) -> Result<T> {
        let mut wait = Duration::from_secs(2);
        let mut attempt = 0;
        loop {
            match f(attempt > 0) {
                Ok(v) => return Ok(v),
                Err(e) if attempt < 2 && e.downcast_ref::<Unavailable>().is_some() => {
                    attempt += 1;
                    crate::logger::log("quark", format!("{what} {path} failed ({e:#}); retry {attempt} in {}s", wait.as_secs()));
                    std::thread::sleep(wait);
                    wait *= 2;
                    let dir = Self::parent(path);
                    self.refreshed.lock().unwrap_or_else(|e| e.into_inner()).remove(dir);
                    let _ = self.refresh(dir);
                }
                Err(e) => return Err(e),
            }
        }
    }

    fn parent(path: &str) -> &str {
        path.trim_matches('/').rsplit_once('/').map(|(d, _)| d).unwrap_or("")
    }
}

impl Store for Quark {
    fn kind(&self) -> &'static str {
        "quark"
    }

    fn label(&self) -> String {
        tr!("夸克网盘 · {}", "Quark · {}", self.folder)
    }

    fn check(&self) -> Result<()> {
        self.refresh("")?;
        self.dav.check()
    }

    fn list(&self, dir: &str) -> Result<Vec<Entry>> {
        self.refresh(dir)?;
        self.dav.list(dir)
    }

    fn read(&self, path: &str) -> Result<Option<Vec<u8>>> {
        self.refresh(Self::parent(path))?;
        self.dav.read(path)
    }

    fn download(&self, path: &str, dest: &Path) -> Result<()> {
        self.refresh(Self::parent(path))?;
        self.dav.download(path, dest)
    }

    fn open_part(&self, path: &str, from: u64, len: Option<u64>) -> Opened {
        if let Err(e) = self.refresh(Self::parent(path)) {
            return Some(Err(e));
        }
        self.dav.open_part(path, from, len)
    }

    fn write(&self, path: &str, data: &[u8]) -> Result<()> {
        self.retry(path, "write", |again| match again {
            false => self.dav.write(path, data),
            true => self.put(path, data.len() as u64, || Ok(data)),
        })
    }

    fn upload(&self, path: &str, src: &Path) -> Result<()> {
        self.retry(path, "upload", |again| {
            if !again {
                return self.dav.upload(path, src);
            }
            let open = || std::fs::File::open(src).with_context(|| tr!("无法读取 {}", "Can't read {}", src.display()));
            self.put(path, open()?.metadata()?.len(), open)
        })
    }

    fn remove(&self, path: &str) -> Result<()> {
        self.retry(path, "remove", |_| self.dav.remove(path))
    }

    fn cache_scope(&self) -> Option<String> {
        Some(format!("quark|{}", self.folder))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// OpenList as Quark's driver behaves: a folder is found through its
    /// parent's cached listing; a forced listing refreshes only that folder.
    struct FakeOpenList {
        on_drive: Vec<&'static str>,
        cached: HashMap<String, Vec<String>>,
        calls: Vec<String>,
    }

    impl FakeOpenList {
        fn children(&self, dir: &str) -> Vec<String> {
            let prefix = if dir.is_empty() { String::new() } else { format!("{dir}/") };
            let mut out: Vec<String> = self
                .on_drive
                .iter()
                .filter_map(|p| p.strip_prefix(&prefix))
                .filter(|rest| !rest.is_empty())
                .map(|rest| rest.split('/').next().unwrap().to_string())
                .collect();
            out.sort();
            out.dedup();
            out
        }

        fn refresh(&mut self, dir: &str) -> Result<bool> {
            self.calls.push(dir.to_string());
            if !dir.is_empty() {
                let (parent, name) = dir.rsplit_once('/').unwrap_or(("", dir));
                let known = match self.cached.get(parent) {
                    Some(list) => list.contains(&name.to_string()),
                    None => false,
                };
                if !known {
                    return Ok(false);
                }
            }
            let list = self.children(dir);
            self.cached.insert(dir.to_string(), list);
            Ok(true)
        }
    }

    #[test]
    fn refresh_finds_folders_made_on_another_device() {
        // This device listed games/fe before; another device then added snapshots.
        let mut ol = FakeOpenList {
            on_drive: vec!["games/fe/game.json", "games/fe/snapshots/01A.json", "games/zelda/snapshots/01B.json"],
            cached: HashMap::from([
                (String::new(), vec!["games".to_string()]),
                ("games".to_string(), vec!["fe".to_string()]),
                ("games/fe".to_string(), vec!["game.json".to_string()]),
            ]),
            calls: Vec::new(),
        };
        refresh_walk("games/fe/snapshots", &mut |d| ol.refresh(d)).unwrap();
        assert_eq!(ol.cached["games/fe/snapshots"], ["01A.json"]);
        assert_eq!(ol.calls, ["games/fe/snapshots", "games/fe", "games/fe/snapshots"]);

        // Two new levels.
        ol.calls.clear();
        refresh_walk("games/zelda/snapshots", &mut |d| ol.refresh(d)).unwrap();
        assert_eq!(ol.cached["games/zelda/snapshots"], ["01B.json"]);

        // Really missing: fine, and it stops at the first folder that exists.
        ol.calls.clear();
        refresh_walk("games/none/snapshots", &mut |d| ol.refresh(d)).unwrap();
        assert!(!ol.cached.contains_key("games/none/snapshots"));
        assert_eq!(ol.calls, ["games/none/snapshots", "games/none", "games", "games/none", "games/none/snapshots"]);
    }

    #[test]
    fn parent_folder() {
        assert_eq!(Quark::parent("games/fe/snapshots/01A.json"), "games/fe/snapshots");
        assert_eq!(Quark::parent("devices.json"), "");
    }

    /// OpenList's API as far as a forced listing needs it. Signing in hands
    /// out a new token; a listing with any other token is turned down the
    /// way OpenList does when its token ran out (HTTP 200, code 401).
    /// `quark_signed_out` answers listings the way it does when the Quark
    /// cookie stopped working.
    #[derive(Default)]
    struct FakeApi {
        logins: u32,
        token: String,
        quark_signed_out: bool,
        listed: Vec<String>,
        /// What the API says to an upload, when it doesn't take it.
        put_fails: Option<&'static str>,
        /// Uploads through the API: where to, and what.
        put: Vec<(String, String)>,
        /// Uploads through WebDAV, which all fail.
        dav_puts: u32,
    }

    impl FakeApi {
        fn answer(&mut self, path: &str, auth: &str, file: &str, body: &str) -> serde_json::Value {
            match path {
                "/api/fs/put" if auth != self.token => serde_json::json!({ "code": 401, "message": "token is expired", "data": null }),
                "/api/fs/put" => match self.put_fails {
                    Some(why) => serde_json::json!({ "code": 500, "message": why, "data": null }),
                    None => {
                        self.put.push((decoded(file), body.to_string()));
                        serde_json::json!({ "code": 200, "message": "success", "data": null })
                    }
                },
                "/api/auth/login" => {
                    assert!(body.contains("\"admin-password\""), "{body}");
                    self.logins += 1;
                    self.token = format!("jwt-{}", self.logins);
                    serde_json::json!({ "code": 200, "message": "success", "data": { "token": self.token } })
                }
                "/api/fs/list" if auth != self.token => serde_json::json!({ "code": 401, "message": "token is expired", "data": null }),
                "/api/fs/list" if self.quark_signed_out => {
                    serde_json::json!({ "code": 500, "message": "failed get objs: failed to list objs: require login [guest]", "data": null })
                }
                "/api/fs/list" => {
                    let body: serde_json::Value = serde_json::from_str(body).unwrap();
                    self.listed.push(body["path"].as_str().unwrap().to_string());
                    serde_json::json!({ "code": 200, "message": "success", "data": { "content": [], "total": 0 } })
                }
                other => panic!("unexpected request {other}"),
            }
        }
    }

    fn decoded(s: &str) -> String {
        percent_encoding::percent_decode_str(s).decode_utf8_lossy().into_owned()
    }

    fn start_fake_api() -> (u16, Arc<Mutex<FakeApi>>) {
        use http_body_util::{BodyExt, Full};
        let state = Arc::new(Mutex::new(FakeApi::default()));
        let (tx, rx) = std::sync::mpsc::channel();
        let st = state.clone();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Runtime::new().unwrap();
            rt.block_on(async move {
                let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                tx.send(listener.local_addr().unwrap().port()).unwrap();
                loop {
                    let (stream, _) = listener.accept().await.unwrap();
                    let st = st.clone();
                    tokio::spawn(async move {
                        let service = hyper::service::service_fn(move |req: hyper::Request<hyper::body::Incoming>| {
                            let st = st.clone();
                            async move {
                                let path = req.uri().path().to_string();
                                let auth = req.headers().get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
                                let file = req.headers().get("file-path").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
                                let method = req.method().to_string();
                                let body = req.into_body().collect().await.unwrap().to_bytes();
                                let mut st = st.lock().unwrap();
                                let (status, reply) = match method.as_str() {
                                    // All OpenList's WebDAV ever says.
                                    "PUT" if path.starts_with("/dav/") => {
                                        st.dav_puts += 1;
                                        (500, "Internal Server Error".to_string())
                                    }
                                    // The folder for an upload is there.
                                    "PROPFIND" => (207, r#"<d:multistatus xmlns:d="DAV:"/>"#.to_string()),
                                    _ => (200, st.answer(&path, &auth, &file, &String::from_utf8_lossy(&body)).to_string()),
                                };
                                let reply = hyper::Response::builder().status(status).body(Full::new(hyper::body::Bytes::from(reply))).unwrap();
                                Ok::<_, std::convert::Infallible>(reply)
                            }
                        });
                        let _ = hyper::server::conn::http1::Builder::new().serve_connection(hyper_util::rt::TokioIo::new(stream), service).await;
                    });
                }
            });
        });
        (rx.recv().unwrap(), state)
    }

    fn quark_at(port: u16) -> Quark {
        mounted_at(port, openlist::QUARK_MOUNT)
    }

    fn mounted_at(port: u16, mount: &'static str) -> Quark {
        Quark {
            dav: WebDav::new(&format!("http://127.0.0.1:{port}/dav/"), "ludonimbus", "webdav-password", "", Duration::from_secs(5)).unwrap().without_retries(),
            mount,
            port,
            admin: "admin-password".into(),
            folder: "Ludonimbus".into(),
            api: Mutex::new(None),
            refreshed: Mutex::new(HashMap::new()),
        }
    }

    /// Each try again is logged, and waits.
    fn logs_to_a_folder_of_its_own() -> (tempfile::TempDir, crate::paths::TestEnv) {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = crate::paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", tmp.path());
        (tmp, env)
    }

    #[test]
    fn an_upload_webdav_fails_goes_through_the_api() {
        let (tmp, _env) = logs_to_a_folder_of_its_own();
        let (port, api) = start_fake_api();
        let baidu = mounted_at(port, openlist::BAIDU_MOUNT);
        baidu.write("games/火焰/index.json", b"{}").unwrap();
        let zip = tmp.path().join("a.zip");
        std::fs::write(&zip, b"content").unwrap();
        baidu.upload("games/fe/packs/01A.zip", &zip).unwrap();
        // OpenList's own sign-in ran out meanwhile.
        api.lock().unwrap().token = "a token issued since".into();
        baidu.write("devices/d.json", b"[]").unwrap();
        let api = api.lock().unwrap();
        let put: Vec<(&str, &str)> = api.put.iter().map(|(p, b)| (p.as_str(), b.as_str())).collect();
        assert_eq!(
            put,
            [
                ("/baidu/Ludonimbus/games/火焰/index.json", "{}"),
                ("/baidu/Ludonimbus/games/fe/packs/01A.zip", "content"),
                ("/baidu/Ludonimbus/devices/d.json", "[]")
            ]
        );
        assert_eq!((api.dav_puts, api.logins), (3, 2), "WebDAV first, every time");
    }

    #[test]
    fn an_upload_that_fails_says_why() {
        let (_tmp, _env) = logs_to_a_folder_of_its_own();
        let (port, api) = start_fake_api();
        let baidu = mounted_at(port, openlist::BAIDU_MOUNT);
        let fails = |why| {
            api.lock().unwrap().put_fails = Some(why);
            baidu.put("games/fe/index.json", 2, || Ok(&b"{}"[..])).unwrap_err()
        };
        let e = fails("req: [https://pan.baidu.com/rest/2.0/xpan/file] ,errno: 31034, refer to https://pan.baidu.com/union/doc/");
        assert!(super::super::is_unavailable(&e) && format!("{e:#}").contains("31034"), "{e:#}");
        let e = fails("req: [https://pan.baidu.com/rest/2.0/xpan/file] ,errno: -10, refer to https://pan.baidu.com/union/doc/");
        assert!(!super::super::is_unavailable(&e) && format!("{e:#}").contains("-10"), "{e:#}");
        // A number that isn't known: as OpenList says it.
        let e = fails("req: [https://pan.baidu.com/rest/2.0/xpan/file] ,errno: 10, refer to https://pan.baidu.com/union/doc/");
        assert!(super::super::is_unavailable(&e) && format!("{e:#}").contains("errno: 10,"), "{e:#}");
        let e = fails("failed to refresh token: expired");
        let text = format!("{e:#}");
        assert!(!super::super::is_unavailable(&e) && (text.contains("百度网盘登录已失效") || text.contains("Baidu Netdisk sign-in")), "{text}");
        // Nothing about signing in: the game is called that.
        let text = "failed to make dir [/baidu/Ludonimbus/games/cookie-clicker]: timeout";
        let e = baidu.refused("games/cookie-clicker/index.json", anyhow!(text));
        assert!(super::super::is_unavailable(&e), "{e:#}");
        // Out of the folder: the admin's token reaches the whole drive.
        assert!(baidu.put("../outside.json", 2, || Ok(&b"{}"[..])).is_err());
        assert!(api.lock().unwrap().put.is_empty());
    }

    #[test]
    fn the_whole_drive_is_listed_from_its_top() {
        let (port, api) = start_fake_api();
        let drive = Quark { folder: String::new(), ..quark_at(port) };
        drive.refresh_one("").unwrap();
        drive.refresh_one("Games/PSP").unwrap();
        quark_at(port).refresh_one("games").unwrap();
        assert_eq!(api.lock().unwrap().listed, ["/quark", "/quark/Games/PSP", "/quark/Ludonimbus/games"]);
    }

    #[test]
    fn an_openlist_session_that_ran_out_is_signed_in_again() {
        let (port, api) = start_fake_api();
        let quark = quark_at(port);
        assert!(quark.refresh_one("games").unwrap());
        assert!(quark.refresh_one("games/fe").unwrap());
        assert_eq!(api.lock().unwrap().logins, 1);

        // Two days later OpenList no longer takes the token: this store signs
        // in again and carries on, without calling it a Quark problem.
        api.lock().unwrap().token = "a token issued since".into();
        assert!(quark.refresh_one("games").unwrap());
        assert_eq!(api.lock().unwrap().logins, 2);
        assert!(quark.refresh_one("games/fe").unwrap());
        assert_eq!(api.lock().unwrap().logins, 2);

        // The Quark sign-in behind OpenList stopped working: that is what
        // the error says, and signing in to OpenList again doesn't help.
        api.lock().unwrap().quark_signed_out = true;
        let err = format!("{:#}", quark.refresh_one("games").unwrap_err());
        assert!(err.contains("夸克网盘登录已失效") || err.contains("The Quark sign-in has expired"), "{err}");
        assert_eq!(api.lock().unwrap().logins, 2);
    }
}
