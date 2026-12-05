//! The WebDAV and S3 stores against stand-in servers: a real WebDAV server
//! (`dav-server`, in memory) and a small S3 that keeps objects in memory.
//! In front of both, answers can be swapped for "busy" ones, to see which
//! requests are sent again, after how long, and which never are.

use chrono::{DateTime, Utc};
use http_body_util::{BodyExt, Full};
use hyper::body::{Bytes, Incoming};
use ludonimbus_core::cloud;
use ludonimbus_core::cloud::part;
use ludonimbus_core::cloud::s3::S3;
use ludonimbus_core::cloud::store::{Entry, Store};
use ludonimbus_core::cloud::webdav::WebDav;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, VecDeque};
use std::convert::Infallible;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Tries again are logged: into a folder of the test's own.
fn home() {
    static HOME: OnceLock<tempfile::TempDir> = OnceLock::new();
    HOME.get_or_init(|| {
        let tmp = tempfile::tempdir().unwrap();
        std::env::set_var("LUDONIMBUS_HOME", tmp.path());
        tmp
    });
}

/// An answer given instead of the real one, to the next request whose
/// "METHOD path?query" starts with `matches`.
struct Trouble {
    matches: &'static str,
    status: u16,
    retry_after: Option<&'static str>,
    body: &'static str,
}

#[derive(Default)]
struct Server {
    trouble: VecDeque<Trouble>,
    /// "METHOD path?query" of every request.
    log: Vec<String>,
}

type State = Arc<Mutex<Server>>;

impl Server {
    fn busy(&mut self, matches: &'static str, status: u16, retry_after: Option<&'static str>) {
        self.trouble.push_back(Trouble { matches, status, retry_after, body: "" });
    }

    fn count(&self, prefix: &str) -> usize {
        self.log.iter().filter(|l| l.starts_with(prefix)).count()
    }
}

type Reply = hyper::Response<Full<Bytes>>;
type Answer = Pin<Box<dyn Future<Output = Reply> + Send>>;
type Handle = Arc<dyn Fn(hyper::Request<Incoming>) -> Answer + Send + Sync>;

/// Serve `handle` on a free port, answering what `state` has queued
/// instead (after reading the whole request, as a server does).
fn serve(state: State, handle: Handle) -> u16 {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async move {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            tx.send(listener.local_addr().unwrap().port()).unwrap();
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                let (state, handle) = (state.clone(), handle.clone());
                tokio::spawn(async move {
                    let service = hyper::service::service_fn(move |req: hyper::Request<Incoming>| {
                        let (state, handle) = (state.clone(), handle.clone());
                        async move {
                            let line = format!("{} {}", req.method(), req.uri().path_and_query().map(|p| p.as_str()).unwrap_or("/"));
                            let trouble = {
                                let mut s = state.lock().unwrap();
                                s.log.push(line.clone());
                                let i = s.trouble.iter().position(|t| line.starts_with(t.matches));
                                i.and_then(|i| s.trouble.remove(i))
                            };
                            let reply = match trouble {
                                Some(t) => {
                                    let _ = req.into_body().collect().await;
                                    let mut r = hyper::Response::builder().status(t.status);
                                    if let Some(v) = t.retry_after {
                                        r = r.header("Retry-After", v);
                                    }
                                    r.body(Full::new(Bytes::from(t.body))).unwrap()
                                }
                                None => handle(req).await,
                            };
                            Ok::<_, Infallible>(reply)
                        }
                    });
                    let _ = hyper::server::conn::http1::Builder::new().serve_connection(hyper_util::rt::TokioIo::new(stream), service).await;
                });
            }
        });
    });
    rx.recv().unwrap()
}

fn entry<'a>(list: &'a [Entry], name: &str) -> &'a Entry {
    list.iter().find(|e| e.name == name).unwrap_or_else(|| panic!("{name} not listed"))
}

/// A listing time from the server's clock, which is this computer's.
fn just_now(t: Option<DateTime<Utc>>) -> bool {
    let now = Utc::now();
    t.is_some_and(|t| t > now - chrono::Duration::minutes(1) && t <= now + chrono::Duration::seconds(5))
}

fn timed<T>(f: impl FnOnce() -> T) -> (T, Duration) {
    let t = Instant::now();
    let out = f();
    (out, t.elapsed())
}

fn big_file(dir: &std::path::Path) -> (std::path::PathBuf, Vec<u8>) {
    let data: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
    let path = dir.join("big.zip");
    std::fs::write(&path, &data).unwrap();
    (path, data)
}

// ---------------------------------------------------------------------------
// WebDAV

/// Nutstore's answer for what it refuses.
fn nutstore_error(code: &str, message: &str) -> Reply {
    let body = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?><d:error xmlns:d=\"DAV:\" xmlns:s=\"http://ns.jianguoyun.com\"><s:exception>{code}</s:exception><s:message>{message}</s:message></d:error>"
    );
    hyper::Response::builder().status(409).body(Full::new(Bytes::from(body))).unwrap()
}

/// A WebDAV server with the two ways of Nutstore's that others don't have:
/// `MOVE` never replaces a file, and a path whose folder's folder is missing
/// is a 409 (404 only when the folder above it is there).
fn start_nutstore() -> (u16, State) {
    let dav = dav_server::DavHandler::builder().filesystem(dav_server::memfs::MemFs::new()).locksystem(dav_server::fakels::FakeLs::new()).build_handler();
    let state = State::default();
    let handle: Handle = Arc::new(move |req: hyper::Request<Incoming>| -> Answer {
        let dav = dav.clone();
        Box::pin(async move {
            let there = |path: String| {
                let dav = dav.clone();
                async move {
                    let req = hyper::Request::builder().method("PROPFIND").uri(path).header("Depth", "0").body(Full::new(Bytes::new())).unwrap();
                    dav.handle(req).await.status().is_success()
                }
            };
            if req.method().as_str() == "MOVE" {
                let to = req.headers().get("destination").unwrap().to_str().unwrap();
                let to = url::Url::parse(to).unwrap().path().to_string();
                if there(to.clone()).await {
                    return nutstore_error("DuplicateName", &format!("The object on path {to} existed"));
                }
            }
            if matches!(req.method().as_str(), "PROPFIND" | "GET" | "DELETE") {
                let path = req.uri().path().trim_end_matches('/').to_string();
                let parent = path.rsplit_once('/').map_or("", |(p, _)| p).to_string();
                if !parent.is_empty() && !there(format!("{parent}/")).await {
                    return nutstore_error("AncestorsNotFound", "The ancestors of this operation does not exist");
                }
            }
            let (parts, body) = dav.handle(req).await.into_parts();
            let body = body.collect().await.map(|b| b.to_bytes()).unwrap_or_default();
            hyper::Response::from_parts(parts, Full::new(body))
        })
    });
    (serve(state.clone(), handle), state)
}

/// Nutstore: a version whose pack is in the cloud already (an upload that
/// broke off after it) goes up again, records are written over, and a folder
/// nobody made yet is an empty one.
#[test]
fn webdav_on_a_server_whose_move_replaces_nothing() {
    home();
    let tmp = tempfile::tempdir().unwrap();
    let (src, data) = big_file(tmp.path());
    let (port, server) = start_nutstore();
    let open = || WebDav::new(&format!("http://127.0.0.1:{port}/"), "u", "p", "Ludonimbus", Duration::from_secs(10)).unwrap();
    let count = |prefix: &str| server.lock().unwrap().count(prefix);
    for dav in [open(), open().direct_uploads()] {
        let home = if count("PUT") == 0 { "games/a" } else { "games/b" };
        let path = |name: &str| format!("{home}/{name}");
        dav.check().unwrap();

        // Nothing there yet, on any level.
        assert!(dav.list(&path("lines/main/snapshots")).unwrap().is_empty());
        assert_eq!(dav.read(&path("lines/main/index.json")).unwrap(), None);
        dav.remove(&path("lines/main/index.json")).unwrap();
        assert!(dav.download(&path("packs/01A.zip"), &tmp.path().join("x.zip")).is_err());

        dav.upload(&path("packs/01A.zip"), &src).unwrap();
        dav.upload(&path("packs/01A.zip"), &src).unwrap();
        assert_eq!(dav.read(&path("packs/01A.zip")).unwrap(), Some(data.clone()));
        for text in ["one", "two", "three"] {
            dav.write(&path("index.json"), text.as_bytes()).unwrap();
            assert_eq!(dav.read(&path("index.json")).unwrap().as_deref(), Some(text.as_bytes()));
        }
        let names: Vec<String> = dav.list(&path("packs")).unwrap().into_iter().chain(dav.list(home).unwrap()).map(|e| e.name).collect();
        assert!(!names.iter().any(|n| n.ends_with(".lntmp")), "no temporary files are left behind: {names:?}");
    }
    // Once it is known that `MOVE` doesn't work, it isn't tried any more:
    // the first pack went in by it, the second upload was refused.
    assert_eq!(count("MOVE"), 2);
}

/// How a server of [`start_paged`] goes wrong.
#[derive(Clone, Copy, PartialEq)]
enum Paging {
    Right,
    /// Every page is the first.
    Same,
    /// The last page leads to the first again.
    Round,
    /// The link has no position in it.
    NoQuery,
    /// Always one more page with one more file.
    Endless,
}

/// A WebDAV server that lists a folder of `files` files `size` at a time, as
/// Nutstore does: each page has the folder itself, and the link to the next
/// one its path encoded twice and a position that must stay as it is. Its
/// host is one nothing may be sent to.
fn start_paged(files: usize, size: usize, paging: Paging) -> (u16, State) {
    let state = State::default();
    let handle: Handle = Arc::new(move |req: hyper::Request<Incoming>| -> Answer {
        Box::pin(async move {
            let path = req.uri().path().to_string();
            let query = req.uri().query().unwrap_or("").to_string();
            assert_eq!((req.method().as_str(), req.headers()["depth"].to_str().unwrap()), ("PROPFIND", "1"));
            assert!(req.headers()["authorization"].to_str().unwrap().starts_with("Basic "));
            let body = req.into_body().collect().await.unwrap().to_bytes();
            assert!(body.starts_with(b"<?xml"), "every page is asked for the same");
            let from: usize = match query.as_str() {
                "" => 0,
                q => q.strip_prefix("mk=%2Fp%3D").expect(q).parse().unwrap(),
            };
            let from = if paging == Paging::Same { 0 } else { from };
            let last = if paging == Paging::Endless { usize::MAX } else { files };
            let to = (from + size).min(last);
            let file = |n: usize| {
                format!("<d:response><d:href>{path}{n}.zip</d:href><d:propstat><d:prop><d:resourcetype/><d:getcontentlength>{n}</d:getcontentlength></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>")
            };
            let me = format!("<d:response><d:href>{path}</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>");
            let xml = format!("<d:multistatus xmlns:d=\"DAV:\">{me}{}</d:multistatus>", (from..to).map(file).collect::<String>());
            let next = match to < last {
                true => Some(to),
                false => (paging == Paging::Round).then_some(0),
            };
            let mut r = hyper::Response::builder().status(207);
            if let Some(next) = next {
                let twice = path.replace('%', "%25");
                let query = if paging == Paging::NoQuery { String::new() } else { format!("?mk=%2Fp%3D{next}") };
                r = r.header("Link", format!("<https://elsewhere.invalid{twice}{query}>; rel=\"next\""));
            }
            r.body(Full::new(Bytes::from(xml))).unwrap()
        })
    });
    (serve(state.clone(), handle), state)
}

/// Nutstore lists 750 entries at a time: a folder is listed in full, or the
/// listing fails.
#[test]
fn webdav_listing_in_pages() {
    home();
    let list = |files: usize, size: usize, paging: Paging, trouble: Option<Trouble>| {
        let (port, server) = start_paged(files, size, paging);
        server.lock().unwrap().trouble.extend(trouble);
        let dav = WebDav::new(&format!("http://127.0.0.1:{port}/dav/"), "u", "p", "我的 存档", Duration::from_secs(10)).unwrap();
        let listed = dav.list("packs");
        let log = server.lock().unwrap().log.clone();
        (listed, log)
    };
    let page = |query: &str| format!("PROPFIND /dav/%E6%88%91%E7%9A%84%20%E5%AD%98%E6%A1%A3/packs/{query}");
    let at = |n: usize| page(&format!("?mk=%2Fp%3D{n}"));
    let trouble = |matches: &'static str, status: u16, body: &'static str| Some(Trouble { matches, status, retry_after: Some("0"), body });
    const SECOND: &str = "PROPFIND /dav/%E6%88%91%E7%9A%84%20%E5%AD%98%E6%A1%A3/packs/?mk=%2Fp%3D2";

    // One page, with and without room left on it; none at all.
    for files in [0, 2] {
        let (listed, log) = list(files, 2, Paging::Right, None);
        assert_eq!((listed.unwrap().len(), log), (files, vec![page("")]));
    }
    // Several, asked of this server only.
    let (listed, log) = list(5, 2, Paging::Right, None);
    let names: Vec<(String, u64)> = listed.unwrap().into_iter().map(|e| (e.name, e.size)).collect();
    assert_eq!(names, (0..5).map(|n| (format!("{n}.zip"), n)).collect::<Vec<_>>());
    assert_eq!(log, [page(""), at(2), at(4)]);
    let (listed, log) = list(2000, 750, Paging::Right, None);
    assert_eq!((listed.unwrap().len(), log.len()), (2000, 3));

    // A page that is turned away for the moment is asked for again, and no
    // page is left out.
    let (listed, log) = list(5, 2, Paging::Right, trouble(SECOND, 503, ""));
    assert_eq!((listed.unwrap().len(), log.len()), (5, 4));
    let (listed, _) = list(5, 2, Paging::Right, trouble(SECOND, 403, ""));
    assert!(!cloud::is_unavailable(&listed.unwrap_err()));
    // Not an empty folder either, nor only the first page of one.
    for (status, body) in [(404, ""), (409, "<e><exception>AncestorsNotFound</exception></e>")] {
        let (listed, _) = list(5, 2, Paging::Right, trouble(SECOND, status, body));
        assert!(cloud::is_unavailable(&listed.unwrap_err()), "{status}");
    }
    let (listed, _) = list(5, 2, Paging::Right, trouble(SECOND, 207, "<d:multistatus"));
    assert!(listed.is_err());

    // Pages that lead nowhere.
    for (paging, most) in [(Paging::Same, 2), (Paging::Round, 4), (Paging::NoQuery, 1), (Paging::Endless, 1000)] {
        let (listed, log) = list(5, 2, paging, None);
        let err = format!("{:#}", listed.unwrap_err());
        assert!(err.contains("没有列全") || err.contains("in full"), "{err}");
        assert_eq!(log.len(), most);
    }
}

/// OpenList: a `MOVE` fails while anything else writes to its database, and
/// a path another request is using is locked.
#[test]
fn webdav_on_a_server_whose_move_fails() {
    home();
    let (port, server) = start_dav();
    let dav = WebDav::new(&format!("http://127.0.0.1:{port}/"), "u", "p", "Ludonimbus", Duration::from_secs(10)).unwrap();
    let count = |prefix: &str| server.lock().unwrap().count(prefix);
    dav.check().unwrap();
    dav.write("games/fe/a.json", b"one").unwrap();
    assert_eq!(count("MOVE"), 1);

    server.lock().unwrap().trouble.push_back(Trouble { matches: "MOVE", status: 500, retry_after: None, body: "Internal Server Error" });
    dav.write("games/fe/a.json", b"two").unwrap();
    assert_eq!(dav.read("games/fe/a.json").unwrap().as_deref(), Some(&b"two"[..]));
    assert_eq!(dav.list("games/fe").unwrap().len(), 1, "no temporary file is left behind");
    dav.write("games/fe/a.json", b"three").unwrap();
    assert_eq!(dav.read("games/fe/a.json").unwrap().as_deref(), Some(&b"three"[..]));
    assert_eq!(count("MOVE"), 2);

    // Locked for a moment: an upload, and the folder for another.
    server.lock().unwrap().busy("PUT", 423, Some("0"));
    let before = count("PUT");
    dav.write("games/fe/a.json", b"four").unwrap();
    assert_eq!(count("PUT") - before, 2);
    server.lock().unwrap().busy("MKCOL", 423, Some("0"));
    let before = count("MKCOL");
    dav.write("games/new/a.json", b"one").unwrap();
    assert_eq!(dav.read("games/new/a.json").unwrap().as_deref(), Some(&b"one"[..]));
    // `games` (there, 405), then `games/new` ... the locked one once more.
    assert!(count("MKCOL") - before >= 2);

    // Locked for longer: it waits in the queue like any other bad moment.
    for _ in 0..3 {
        server.lock().unwrap().busy("PUT", 423, Some("0"));
    }
    let err = dav.write("games/fe/a.json", b"five").unwrap_err();
    assert!(cloud::is_unavailable(&err), "{err:#}");

    // A 409 that doesn't say the folders are missing is an error, not a file
    // that isn't there.
    server.lock().unwrap().trouble.push_back(Trouble { matches: "GET", status: 409, retry_after: None, body: "<e><message>Something else</message></e>" });
    let err = format!("{:#}", dav.read("games/fe/a.json").unwrap_err());
    assert!(err.contains("409") && err.contains("Something else") && !err.contains('<'), "{err}");
}

/// A WebDAV server that refuses a file in a folder that isn't there with
/// 403, where others answer 404 or 409. InfiniCloud (TeraCLOUD) does
/// (issue 248); everything else it answers as the standard says.
fn start_infinicloud() -> (u16, State) {
    let dav = dav_server::DavHandler::builder().filesystem(dav_server::memfs::MemFs::new()).locksystem(dav_server::fakels::FakeLs::new()).build_handler();
    let state = State::default();
    let handle: Handle = Arc::new(move |req: hyper::Request<Incoming>| -> Answer {
        let dav = dav.clone();
        Box::pin(async move {
            if req.method() == hyper::Method::PUT {
                let folder = req.uri().path().rsplit_once('/').map_or("", |(p, _)| p).to_string();
                let look = hyper::Request::builder().method("PROPFIND").uri(format!("{folder}/")).header("Depth", "0").body(Full::new(Bytes::new())).unwrap();
                if !dav.handle(look).await.status().is_success() {
                    let _ = req.into_body().collect().await;
                    return hyper::Response::builder().status(403).body(Full::new(Bytes::from("Forbidden"))).unwrap();
                }
            }
            let (parts, body) = dav.handle(req).await.into_parts();
            let body = body.collect().await.map(|b| b.to_bytes()).unwrap_or_default();
            hyper::Response::from_parts(parts, Full::new(body))
        })
    });
    (serve(state.clone(), handle), state)
}

/// InfiniCloud: the connection test writes into the folder it has just
/// made, but sync's first files go into folders nobody made yet. Those are
/// made then, and the file is written; an account that may really not
/// write there is still told so.
#[test]
fn webdav_on_a_server_that_refuses_files_in_missing_folders() {
    home();
    let tmp = tempfile::tempdir().unwrap();
    let (src, data) = big_file(tmp.path());
    let (port, server) = start_infinicloud();
    let open = || WebDav::new(&format!("http://127.0.0.1:{port}/"), "u", "p", "Ludonimbus", Duration::from_secs(10)).unwrap();
    let mark = || server.lock().unwrap().log.len();
    let since = |from: usize| server.lock().unwrap().log[from..].to_vec();
    let refuse = |matches: &'static str, status: u16| server.lock().unwrap().trouble.push_back(Trouble { matches, status, retry_after: None, body: "" });

    let dav = open();
    cloud::probe_store(&dav).unwrap();

    // Refused, the folder looked at and made, the file written.
    let from = mark();
    dav.write("library/a.json", b"one").unwrap();
    let (put, moved) = ("PUT /Ludonimbus/library/a.json.lntmp", "MOVE /Ludonimbus/library/a.json.lntmp");
    assert_eq!(since(from), [put, "PROPFIND /Ludonimbus/library/", "MKCOL /Ludonimbus/library/", put, moved]);
    // Folders in folders; uploads without a rename; a big file, whose
    // folder is looked at before it is sent.
    dav.write("games/a/saves/main/01A.json", b"two").unwrap();
    open().direct_uploads().write("games/b/saves/main/01B.json", b"three").unwrap();
    dav.upload("games/a/packs/01A.zip", &src).unwrap();
    let written: [(&str, &[u8]); 4] =
        [("library/a.json", b"one"), ("games/a/saves/main/01A.json", b"two"), ("games/b/saves/main/01B.json", b"three"), ("games/a/packs/01A.zip", &data)];
    for (path, content) in written {
        assert_eq!(dav.read(path).unwrap().as_deref(), Some(content), "{path}");
    }
    // A folder made once is written to straight away.
    let from = mark();
    dav.write("library/a.json", b"four").unwrap();
    assert_eq!(since(from), [put, moved]);

    // An account that may not write there is told so, after one look at the
    // folder when it isn't known to be there.
    for (store, asked) in [(&dav, 1), (&open(), 2)] {
        refuse("PUT /Ludonimbus/library/", 403);
        let from = mark();
        let err = format!("{:#}", store.write("library/a.json", b"five").unwrap_err());
        assert!(err.contains("403"), "{err}");
        assert_eq!(since(from).len(), asked, "{:?}", since(from));
    }
    assert_eq!(dav.read("library/a.json").unwrap().as_deref(), Some(&b"four"[..]));

    // A server that refuses to make a folder that is there already, where
    // others answer 405: it is there, which is all that was asked.
    for status in [403, 409] {
        refuse("MKCOL /Ludonimbus/games/", status);
        open().write(&format!("games/c{status}/a.json"), b"six").unwrap();
    }
    // One that isn't there stays refused.
    refuse("MKCOL /Ludonimbus/games/d/", 403);
    let err = format!("{:#}", open().write("games/d/a.json", b"seven").unwrap_err());
    assert!(err.contains("403"), "{err}");
    assert!(server.lock().unwrap().trouble.is_empty());
}

fn start_dav() -> (u16, State) {
    let dav = dav_server::DavHandler::builder().filesystem(dav_server::memfs::MemFs::new()).locksystem(dav_server::fakels::FakeLs::new()).build_handler();
    let state = State::default();
    let handle: Handle = Arc::new(move |req: hyper::Request<Incoming>| -> Answer {
        let dav = dav.clone();
        Box::pin(async move {
            let (parts, body) = dav.handle(req).await.into_parts();
            let body = body.collect().await.map(|b| b.to_bytes()).unwrap_or_default();
            hyper::Response::from_parts(parts, Full::new(body))
        })
    });
    (serve(state.clone(), handle), state)
}

#[test]
fn webdav_listing_times_and_busy_answers() {
    home();
    let tmp = tempfile::tempdir().unwrap();
    let (port, server) = start_dav();
    let dav = WebDav::new(&format!("http://127.0.0.1:{port}/"), "u", "p", "Ludonimbus", Duration::from_secs(10)).unwrap();
    let count = |prefix: &str| server.lock().unwrap().count(prefix);
    dav.check().unwrap();
    dav.write("games/fe/a.json", b"one").unwrap();

    // Listings say when each file was written.
    let listed = dav.list("games/fe").unwrap();
    assert!(just_now(entry(&listed, "a.json").modified), "{listed:?}");

    // Busy for a moment: each request that does the same twice is sent again.
    server.lock().unwrap().busy("PROPFIND", 503, Some("0"));
    let before = count("PROPFIND");
    assert_eq!(dav.list("games/fe").unwrap().len(), 1);
    assert_eq!(count("PROPFIND") - before, 2);

    server.lock().unwrap().busy("GET", 429, Some("0"));
    let before = count("GET");
    assert_eq!(dav.read("games/fe/a.json").unwrap().as_deref(), Some(&b"one"[..]));
    assert_eq!(count("GET") - before, 2);

    server.lock().unwrap().busy("PUT", 502, Some("0"));
    let (puts, moves) = (count("PUT"), count("MOVE"));
    dav.write("games/fe/a.json", b"two").unwrap();
    assert_eq!((count("PUT") - puts, count("MOVE") - moves), (2, 1));
    assert_eq!(dav.read("games/fe/a.json").unwrap().as_deref(), Some(&b"two"[..]));

    // A file is sent from its start again.
    let (src, data) = big_file(tmp.path());
    server.lock().unwrap().busy("PUT", 503, Some("0"));
    let puts = count("PUT");
    dav.upload("games/fe/big.zip", &src).unwrap();
    assert_eq!(count("PUT") - puts, 2);
    assert_eq!(dav.read("games/fe/big.zip").unwrap(), Some(data));

    server.lock().unwrap().busy("DELETE", 503, Some("0"));
    let before = count("DELETE");
    dav.remove("games/fe/big.zip").unwrap();
    assert_eq!(count("DELETE") - before, 2);
    assert!(dav.read("games/fe/big.zip").unwrap().is_none());

    // The wait the server asks for...
    server.lock().unwrap().busy("GET", 503, Some("1"));
    let (read, took) = timed(|| dav.read("games/fe/a.json"));
    assert!(read.unwrap().is_some());
    assert!(took >= Duration::from_secs(1) && took < Duration::from_secs(5), "{took:?}");
    // ...unless it is longer than is worth waiting for here: sent once.
    server.lock().unwrap().busy("GET", 503, Some("60"));
    let before = count("GET");
    let (read, took) = timed(|| dav.read("games/fe/a.json"));
    assert!(cloud::is_unavailable(&read.unwrap_err()));
    assert!(took < Duration::from_secs(3), "{took:?}");
    assert_eq!(count("GET") - before, 1);
    // Twice more at most.
    for status in [503, 500, 504] {
        server.lock().unwrap().busy("GET", status, Some("0"));
    }
    let before = count("GET");
    assert!(cloud::is_unavailable(&dav.read("games/fe/a.json").unwrap_err()));
    assert_eq!(count("GET") - before, 3);
    server.lock().unwrap().trouble.clear();

    // Never sent again: MOVE (the second one would move away what is in
    // its place by then) and MKCOL.
    server.lock().unwrap().busy("MOVE", 503, Some("0"));
    let moves = count("MOVE");
    assert!(dav.write("games/fe/a.json", b"three").is_err());
    assert_eq!(count("MOVE") - moves, 1);
    assert_eq!(dav.read("games/fe/a.json").unwrap().as_deref(), Some(&b"two"[..]));

    server.lock().unwrap().busy("MKCOL", 503, Some("0"));
    let made = count("MKCOL");
    assert!(dav.write("games/zelda/a.json", b"one").is_err());
    assert_eq!(count("MKCOL") - made, 1);
    dav.write("games/zelda/a.json", b"one").unwrap();

    // Quark's store decides itself when to try again.
    let once = WebDav::new(&format!("http://127.0.0.1:{port}/"), "u", "p", "Ludonimbus", Duration::from_secs(10)).unwrap().without_retries();
    server.lock().unwrap().busy("GET", 503, Some("0"));
    let before = count("GET");
    assert!(once.read("games/fe/a.json").is_err());
    assert_eq!(count("GET") - before, 1);
}

// ---------------------------------------------------------------------------
// S3

/// Objects by key: content and when it was written.
type Objects = Arc<Mutex<BTreeMap<String, (Vec<u8>, DateTime<Utc>)>>>;

/// Parts of the file at `path`, whose content is `data`, and all of it.
fn parts_of(store: &dyn Store, path: &str, data: &[u8], tmp: &std::path::Path) {
    let bytes = |from: u64, len: usize| part::bytes(store.open_part(path, from, Some(len as u64)).unwrap().unwrap().unwrap(), from, len).unwrap().unwrap();
    assert_eq!(bytes(0, 10), &data[..10]);
    assert_eq!(bytes(100_000, 1000), &data[100_000..101_000]);
    let rest = store.open_part(path, 250_000, None).unwrap().unwrap().unwrap();
    assert_eq!((rest.from, rest.len), (250_000, Some(data.len() as u64 - 250_000)));
    assert!(store.open_part("games/fe/none.zip", 5, None).unwrap().unwrap().is_none());
    let dest = tmp.join("whole");
    store.download_while(path, &dest, &|_| Ok(())).unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), data);
}

fn s3_error(status: u16, code: &str) -> Reply {
    let body = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><Error><Code>{code}</Code><Message>{code}</Message></Error>");
    hyper::Response::builder().status(status).body(Full::new(Bytes::from(body))).unwrap()
}

/// What the S3 stand-in answers: ListObjectsV2 with `delimiter=/`, and
/// GET, PUT (checking the content against its signed hash) and DELETE of
/// objects, path style, in bucket `b`.
fn s3_answer(objects: &Objects, method: &str, uri: &hyper::Uri, sha: Option<&str>, range: Option<&str>, body: &[u8]) -> Reply {
    let ok = |status: u16, body: Vec<u8>| hyper::Response::builder().status(status).body(Full::new(Bytes::from(body))).unwrap();
    let path = percent_encoding::percent_decode_str(uri.path()).decode_utf8_lossy().into_owned();
    let mut objects = objects.lock().unwrap();
    if path == "/b" && method == "GET" {
        let url = url::Url::parse(&format!("http://s3{uri}")).unwrap();
        let q: BTreeMap<String, String> = url.query_pairs().into_owned().collect();
        let prefix = q.get("prefix").cloned().unwrap_or_default();
        let mut contents = String::new();
        let mut prefixes = std::collections::BTreeSet::new();
        for (key, (data, at)) in objects.range(prefix.clone()..).take_while(|(k, _)| k.starts_with(&prefix)) {
            match key[prefix.len()..].split_once('/') {
                Some((dir, _)) => {
                    prefixes.insert(format!("{prefix}{dir}/"));
                }
                None => {
                    let etag: String = Sha256::digest(data).iter().take(16).map(|b| format!("{b:02x}")).collect();
                    contents += &format!(
                        "<Contents><Key>{key}</Key><LastModified>{}</LastModified><ETag>\"{etag}\"</ETag><Size>{}</Size></Contents>",
                        at.format("%Y-%m-%dT%H:%M:%S%.3fZ"),
                        data.len()
                    );
                }
            }
        }
        let prefixes: String = prefixes.iter().map(|p| format!("<CommonPrefixes><Prefix>{p}</Prefix></CommonPrefixes>")).collect();
        let xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><ListBucketResult xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\"><Name>b</Name><Prefix>{prefix}</Prefix><IsTruncated>false</IsTruncated>{contents}{prefixes}</ListBucketResult>"
        );
        return ok(200, xml.into_bytes());
    }
    let Some(key) = path.strip_prefix("/b/") else { return s3_error(404, "NoSuchBucket") };
    match method {
        "GET" => match objects.get(key) {
            Some((data, _)) => match range.and_then(|r| r.strip_prefix("bytes=")).and_then(|r| r.split_once('-')) {
                Some((from, to)) => {
                    let end = to.parse::<usize>().map_or(data.len(), |to| data.len().min(to + 1));
                    ok(206, data[from.parse::<usize>().unwrap()..end].to_vec())
                }
                None => ok(200, data.clone()),
            },
            None => s3_error(404, "NoSuchKey"),
        },
        "PUT" => {
            let hash: String = Sha256::digest(body).iter().map(|b| format!("{b:02x}")).collect();
            if sha != Some(hash.as_str()) {
                return s3_error(400, "XAmzContentSHA256Mismatch");
            }
            objects.insert(key.to_string(), (body.to_vec(), Utc::now()));
            ok(200, Vec::new())
        }
        "DELETE" => {
            objects.remove(key);
            ok(204, Vec::new())
        }
        _ => s3_error(405, "MethodNotAllowed"),
    }
}

fn start_s3() -> (u16, State) {
    let objects = Objects::default();
    let state = State::default();
    let handle: Handle = Arc::new(move |req: hyper::Request<Incoming>| -> Answer {
        let objects = objects.clone();
        Box::pin(async move {
            let (method, uri) = (req.method().to_string(), req.uri().clone());
            let signed = req.headers().get("authorization").and_then(|v| v.to_str().ok()).is_some_and(|v| v.starts_with("AWS4-HMAC-SHA256 "));
            let sha = req.headers().get("x-amz-content-sha256").and_then(|v| v.to_str().ok()).map(str::to_string);
            let range = req.headers().get("range").and_then(|v| v.to_str().ok()).map(str::to_string);
            let body = req.into_body().collect().await.unwrap().to_bytes();
            if !signed {
                return s3_error(403, "AccessDenied");
            }
            s3_answer(&objects, &method, &uri, sha.as_deref(), range.as_deref(), &body)
        })
    });
    (serve(state.clone(), handle), state)
}

#[test]
fn s3_listing_times_and_busy_answers() {
    home();
    let tmp = tempfile::tempdir().unwrap();
    let (port, server) = start_s3();
    let s3 = S3::new(&format!("http://127.0.0.1:{port}"), "", "b", "Ludonimbus", "AKID", "secret", true, Duration::from_secs(10)).unwrap();
    let count = |prefix: &str| server.lock().unwrap().count(prefix);
    let list = "GET /b?";
    let object = "GET /b/";
    s3.check().unwrap();
    s3.write("games/fe/a.json", b"one").unwrap();

    // Objects say when they were written; prefixes ("folders") don't.
    let listed = s3.list("games/fe").unwrap();
    assert!(just_now(entry(&listed, "a.json").modified), "{listed:?}");
    assert_eq!(entry(&s3.list("games").unwrap(), "fe").modified, None);

    // Busy for a moment: every request is sent again.
    server.lock().unwrap().busy(list, 503, Some("0"));
    let before = count(list);
    assert_eq!(s3.list("games/fe").unwrap().len(), 1);
    assert_eq!(count(list) - before, 2);

    server.lock().unwrap().busy(object, 500, Some("0"));
    let before = count(object);
    assert_eq!(s3.read("games/fe/a.json").unwrap().as_deref(), Some(&b"one"[..]));
    assert_eq!(count(object) - before, 2);

    server.lock().unwrap().busy("PUT", 503, Some("0"));
    let before = count("PUT");
    s3.write("games/fe/a.json", b"two").unwrap();
    assert_eq!(count("PUT") - before, 2);
    assert_eq!(s3.read("games/fe/a.json").unwrap().as_deref(), Some(&b"two"[..]));

    // A file is sent from its start again (the stand-in checks its hash).
    let (src, data) = big_file(tmp.path());
    server.lock().unwrap().busy("PUT", 503, Some("0"));
    let before = count("PUT");
    s3.upload("games/fe/big.zip", &src).unwrap();
    parts_of(&s3, "games/fe/big.zip", &data, tmp.path());
    assert_eq!(count("PUT") - before, 2);
    assert_eq!(s3.read("games/fe/big.zip").unwrap(), Some(data));

    server.lock().unwrap().busy("DELETE", 503, Some("0"));
    let before = count("DELETE");
    s3.remove("games/fe/big.zip").unwrap();
    assert_eq!(count("DELETE") - before, 2);
    assert!(s3.read("games/fe/big.zip").unwrap().is_none());

    // The wait the service asks for, up to 10 s; twice more at most.
    server.lock().unwrap().busy(object, 503, Some("1"));
    let (read, took) = timed(|| s3.read("games/fe/a.json"));
    assert!(read.unwrap().is_some());
    assert!(took >= Duration::from_secs(1) && took < Duration::from_secs(5), "{took:?}");
    server.lock().unwrap().busy(object, 503, Some("3600"));
    let before = count(object);
    let (read, took) = timed(|| s3.read("games/fe/a.json"));
    assert!(cloud::is_unavailable(&read.unwrap_err()));
    assert!(took < Duration::from_secs(3), "{took:?}");
    assert_eq!(count(object) - before, 1);
    server.lock().unwrap().trouble.extend((0..3).map(|_| Trouble {
        matches: "PUT",
        status: 503,
        retry_after: Some("0"),
        body: "<Error><Code>SlowDown</Code></Error>",
    }));
    let before = count("PUT");
    let err = s3.write("games/fe/a.json", b"three").unwrap_err();
    assert!(cloud::is_unavailable(&err), "{err:#}");
    assert_eq!(count("PUT") - before, 3);
    assert_eq!(s3.read("games/fe/a.json").unwrap().as_deref(), Some(&b"two"[..]));

    // What is not for the moment is not sent again.
    let before = count(object);
    assert!(s3.read("games/fe/none.json").unwrap().is_none());
    assert_eq!(count(object) - before, 1);
}
