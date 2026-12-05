//! WebDAV (RFC 4918): NAS (Synology, QNAP…), Nextcloud / ownCloud,
//! Jianguoyun, OpenList / AList (which bridge many Chinese netdisks) and
//! `rclone serve webdav`.
//!
//! Only plain HTTP verbs are used: `PROPFIND` (depth 0/1), `MKCOL`, `PUT`,
//! `GET`, `MOVE` and `DELETE`, with Basic authentication. Uploads go to a
//! temporary name and are moved into place, so a half-uploaded file is never
//! visible under its real name. Servers whose `MOVE` doesn't work get a
//! direct `PUT` ([`move_failed`]), for the rest of the store's life:
//! - Nutstore never replaces a file with `MOVE` (409 `DuplicateName`). Its
//!   `PUT` shows the new content only once all of it has arrived, so it gets
//!   direct `PUT`s from the start (and half the requests of its quota).
//! - OpenList since 4.2.8 copies the file around inside a transaction of its
//!   SQLite database for every `MOVE`, and answers 500 when anything else
//!   writes to the database meanwhile (4.2.10: 41 of 48 `MOVE`s made beside
//!   other requests) or when the netdisk doesn't list the copy at once.
//!
//! Nutstore lists at most 750 entries at a time, and says in a `Link` header
//! where the next ones are ([`WebDav::propfind_all`]).
//!
//! InfiniCloud (TeraCLOUD) refuses a file in a folder that isn't there with
//! 403, where others answer 404 or 409. Whether the folder is there tells
//! that from an account that may not write in it ([`WebDav::put`]).
//!
//! A server that answers busy, locked or failing (423, 429, 5xx) is asked
//! again after a short wait ([`retry::send`]) for `PROPFIND`, `GET`, `PUT` (a
//! whole file: a second one stores the same) and `DELETE` (a missing file is
//! no error). Never for `MOVE`: when the answer to one that went through is
//! lost, the second one fails, or moves away what is there by then. `MKCOL`
//! only when it was locked, which did nothing.

use super::part::{self, Opened, Part};
use super::retry;
use super::store::{check_path, is_safe_name, temp_name, Entry, Store};
use super::Unavailable;
use anyhow::{anyhow, bail, Context, Result};
use base64::Engine;
use chrono::{DateTime, Utc};
use std::collections::HashSet;
use std::io::{Read, Seek};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use url::Url;

/// `LUDONIMBUS_DAV_TRACE=1` prints every request with its status and
/// duration to stderr, to see where a slow server spends its time.
fn trace<T>(method: &str, url: &Url, started: Instant, res: &Result<T, ureq::Error>) {
    if std::env::var_os("LUDONIMBUS_DAV_TRACE").is_none() {
        return;
    }
    let status = match res {
        Ok(_) => "ok".to_string(),
        Err(ureq::Error::Status(c, _)) => c.to_string(),
        Err(_) => "err".to_string(),
    };
    eprintln!("DAV {method} {status} {}ms {}", started.elapsed().as_millis(), url.path());
}

const PROPFIND_LIST: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:"><d:prop><d:resourcetype/><d:getcontentlength/><d:getetag/><d:getlastmodified/></d:prop></d:propfind>"#;
const PROPFIND_QUOTA: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:"><d:prop><d:quota-used-bytes/><d:quota-available-bytes/></d:prop></d:propfind>"#;

pub struct WebDav {
    /// Server URL as entered by the user (always ends with `/`).
    server: Url,
    /// Folder below `server` holding the Ludonimbus data.
    folder: Vec<String>,
    username: String,
    auth: String,
    agent: ureq::Agent,
    bulk: ureq::Agent,
    /// Folders known to exist (relative paths, `""` = root folder).
    known_dirs: Mutex<HashSet<String>>,
    /// Upload to a temporary name and rename it (see [`WebDav::direct_uploads`]).
    /// Off from the first `MOVE` that didn't work.
    atomic: AtomicBool,
    /// Ask a busy server again (see [`WebDav::without_retries`]).
    retries: bool,
}

/// One `<response>` of a multistatus document.
#[derive(Debug, Clone, PartialEq)]
pub struct DavItem {
    /// Decoded URL path, e.g. `/dav/Ludonimbus/games/`.
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub etag: String,
    /// `getlastmodified` as the server wrote it ([`http_time`] reads it).
    pub modified: String,
    pub quota_used: Option<u64>,
    pub quota_available: Option<u64>,
}

/// Most pages of one listing that are followed (750 entries each on
/// Nutstore): a server that always has one more doesn't hold us forever.
const MAX_PAGES: usize = 1000;

enum Body<'a> {
    Bytes(&'a [u8]),
    File(&'a Path),
}

/// What one `PUT` sends: the bytes, or the opened file and its length.
enum Payload<'a> {
    Bytes(&'a [u8]),
    File(std::fs::File, u64),
}

fn decode(s: &str) -> String {
    percent_encoding::percent_decode_str(s).decode_utf8_lossy().into_owned()
}

fn segments(path: &str) -> impl Iterator<Item = &str> {
    path.split('/').filter(|s| !s.is_empty())
}

/// A `getlastmodified` value: an HTTP date (`Fri, 27 Nov 2026 10:00:00
/// GMT`), or the ISO 8601 a few servers write instead. `None` when it is
/// missing or neither.
pub fn http_time(s: &str) -> Option<DateTime<Utc>> {
    let s = s.trim();
    DateTime::parse_from_rfc2822(s).or_else(|_| DateTime::parse_from_rfc3339(s)).ok().map(|t| t.with_timezone(&Utc))
}

/// Parse a `207 Multi-Status` body.
pub fn parse_multistatus(xml: &str) -> Result<Vec<DavItem>> {
    let doc = roxmltree::Document::parse(xml).context(crate::tr!("WebDAV 服务器返回的不是有效的 XML", "The WebDAV server returned invalid XML"))?;
    let dav = |n: &roxmltree::Node, name: &str| n.is_element() && n.tag_name().name() == name && n.tag_name().namespace() == Some("DAV:");
    let mut out = Vec::new();
    for resp in doc.descendants().filter(|n| dav(n, "response")) {
        let Some(href) = resp.children().find(|n| dav(n, "href")).and_then(|n| n.text()) else {
            continue;
        };
        let href = href.trim();
        let raw_path = match Url::parse(href) {
            Ok(u) => u.path().to_string(),
            Err(_) => href.to_string(),
        };
        let mut item = DavItem {
            path: decode(&raw_path),
            is_dir: raw_path.ends_with('/'),
            size: 0,
            etag: String::new(),
            modified: String::new(),
            quota_used: None,
            quota_available: None,
        };
        for ps in resp.children().filter(|n| dav(n, "propstat")) {
            let ok = ps.children().find(|n| dav(n, "status")).and_then(|n| n.text()).is_none_or(|s| s.contains(" 200"));
            if !ok {
                continue;
            }
            let Some(prop) = ps.children().find(|n| dav(n, "prop")) else { continue };
            for p in prop.children().filter(|n| n.is_element()) {
                let text = p.text().unwrap_or("").trim();
                match p.tag_name().name() {
                    "resourcetype" => item.is_dir = p.children().any(|c| dav(&c, "collection")),
                    "getcontentlength" => item.size = text.parse().unwrap_or(0),
                    "getetag" => item.etag = text.to_string(),
                    "getlastmodified" => item.modified = text.to_string(),
                    "quota-used-bytes" => item.quota_used = text.parse().ok(),
                    "quota-available-bytes" => item.quota_available = text.parse().ok(),
                    _ => {}
                }
            }
        }
        out.push(item);
    }
    Ok(out)
}

/// Whether a `MOVE` answered with `code` means that this server can't put
/// the file in its place, and a direct `PUT` should. Not when it is busy
/// (429, 503, 504), full (507) or doesn't know us (401): a `PUT` fares no
/// better.
fn move_failed(code: u16) -> bool {
    matches!(code, 403 | 405 | 409 | 412 | 423 | 500 | 501 | 502)
}

/// What a failed answer says, in a form to show: the message of the XML that
/// Nutstore and SabreDAV (Nextcloud) answer, else the text as it is.
fn reason(body: &str) -> String {
    let message = roxmltree::Document::parse(body)
        .ok()
        .and_then(|d| d.descendants().find(|n| n.is_element() && n.tag_name().name() == "message").and_then(|n| n.text()).map(str::to_string));
    message.as_deref().unwrap_or(body).trim().chars().take(300).collect()
}

/// Whether the answer says there is nothing at that path: 404, or Nutstore's
/// 409 when the folder above the file's folder is missing too. Any other 409
/// is not a missing file: taking it for one would have a file written anew
/// over what is there.
fn is_missing(code: u16, body: &str) -> bool {
    code == 404 || (code == 409 && body.contains("AncestorsNotFound"))
}

/// The target of `rel="next"` among `Link` headers (RFC 8288), where a
/// listing that comes in pages goes on:
/// `<https://dav.jianguoyun.com/dav/…?…>; rel="next"`.
fn next_link<'a>(headers: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    for header in headers {
        let mut rest = header;
        while let Some((target, after)) = rest.split_once('<').and_then(|(_, r)| r.split_once('>')) {
            let params = after.split('<').next().unwrap_or("");
            let next = params
                .split([';', ','])
                .filter_map(|p| p.split_once('='))
                .any(|(k, v)| k.trim().eq_ignore_ascii_case("rel") && v.trim().trim_matches('"').split_whitespace().any(|r| r.eq_ignore_ascii_case("next")));
            if next {
                return Some(target);
            }
            rest = after;
        }
    }
    None
}

/// Turn a ureq error into a user-facing message; network problems and
/// server-side failures become [`Unavailable`].
fn fail(e: ureq::Error) -> anyhow::Error {
    match e {
        ureq::Error::Status(code, resp) => {
            let body = reason(&resp.into_string().unwrap_or_default());
            match code {
                401 => anyhow!(crate::tr!("WebDAV 用户名或密码不对（401）", "Wrong WebDAV username or password (401)")),
                403 => anyhow!(crate::tr!(
                    "WebDAV 服务器拒绝了操作（403），请检查账号是否有这个文件夹的读写权限",
                    "The WebDAV server refused (403). Check that the account can read and write this folder"
                )),
                404 => {
                    anyhow!(crate::tr!("WebDAV 地址不存在（404），请检查地址和文件夹", "The WebDAV address doesn't exist (404). Check the address and folder"))
                }
                405 => anyhow!(crate::tr!(
                    "WebDAV 服务器不支持这个操作（405），请确认地址指向的是 WebDAV 服务",
                    "The WebDAV server doesn't support this (405). Make sure the address points to a WebDAV service"
                )),
                507 => anyhow!(crate::tr!("WebDAV 空间不足（507）", "Not enough space on the WebDAV server (507)")),
                423 => anyhow!(Unavailable(crate::tr!(
                    "WebDAV 上的文件正被另一个操作占用（423）",
                    "Another operation is using the file on the WebDAV server (423)"
                ))),
                429 | 503 => {
                    anyhow!(Unavailable(crate::tr!("WebDAV 服务器繁忙或请求太频繁（{code}）", "The WebDAV server is busy or got too many requests ({code})")))
                }
                c if c >= 500 && body.is_empty() => anyhow!(Unavailable(crate::tr!("WebDAV 服务器错误 {c}", "WebDAV server error {c}"))),
                c if c >= 500 => anyhow!(Unavailable(crate::tr!("WebDAV 服务器错误 {c}：{}", "WebDAV server error {c}: {}", body))),
                c => anyhow!(crate::tr!("WebDAV 返回错误 {c}：{body}", "WebDAV returned error {c}: {body}")),
            }
        }
        ureq::Error::Transport(t) => {
            let msg = t.to_string();
            let lower = msg.to_lowercase();
            if lower.contains("certificate") || lower.contains("unknownissuer") {
                anyhow!(crate::tr!("无法验证 WebDAV 服务器的 HTTPS 证书（可能是自签名证书）。请给服务器配置受信任的证书（例如 Let's Encrypt），或在局域网内改用 http:// 地址。详细信息：{msg}", "Couldn't verify the WebDAV server's HTTPS certificate (it may be self-signed). Give the server a trusted certificate (for example Let's Encrypt), or use an http:// address on your local network. Details: {msg}"))
            } else {
                anyhow!(Unavailable(msg))
            }
        }
    }
}

impl WebDav {
    pub fn new(url: &str, username: &str, password: &str, folder: &str, timeout: Duration) -> Result<Self> {
        let mut server = Url::parse(url.trim()).map_err(|_| {
            anyhow!(crate::tr!(
                "WebDAV 地址格式不对，应类似 https://example.com/dav/",
                "The WebDAV address looks wrong; it should look like https://example.com/dav/"
            ))
        })?;
        if !matches!(server.scheme(), "http" | "https") {
            bail!(crate::tr!("WebDAV 地址需要以 http:// 或 https:// 开头", "The WebDAV address needs to start with http:// or https://"));
        }
        if server.host_str().is_none() {
            bail!(crate::tr!("WebDAV 地址缺少服务器名", "The WebDAV address has no server name"));
        }
        server.set_query(None);
        server.set_fragment(None);
        if !server.path().ends_with('/') {
            let p = format!("{}/", server.path());
            server.set_path(&p);
        }
        let auth = format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{username}:{password}")));
        let dav = WebDav {
            server,
            folder: segments(folder).map(str::to_string).collect(),
            username: username.to_string(),
            auth,
            agent: crate::web::builder()
                .timeout_connect(timeout)
                .timeout_read(timeout.max(Duration::from_secs(20)))
                .timeout_write(timeout.max(Duration::from_secs(20)))
                .build(),
            bulk: crate::web::builder().timeout_connect(timeout).timeout_read(Duration::from_secs(300)).timeout_write(Duration::from_secs(300)).build(),
            known_dirs: Mutex::new(HashSet::new()),
            atomic: AtomicBool::new(true),
            retries: true,
        };
        Ok(if dav.is_nutstore() { dav.direct_uploads() } else { dav })
    }

    /// Nutstore (Jianguoyun): its WebDAV takes app passwords only.
    fn is_nutstore(&self) -> bool {
        self.server.host_str().is_some_and(|h| h.contains("jianguoyun") || h.contains("nutstore"))
    }

    /// [`fail`], with Nutstore's own reason for a 401: people try their
    /// login password there.
    fn error(&self, e: ureq::Error) -> anyhow::Error {
        if self.is_nutstore() && matches!(e, ureq::Error::Status(401, _)) {
            return anyhow!(crate::tr!(
                "坚果云拒绝了这个账号或密码（401）：要用「安全选项 → 第三方应用管理」里生成的应用密码，不是登录密码",
                "Nutstore refused this account or password (401): it takes an app password from Security Options → Third-party App Management, not your login password"
            ));
        }
        fail(e)
    }

    /// Upload straight to the final name instead of a temporary file that
    /// is renamed afterwards. Only for servers whose uploads are atomic
    /// themselves (Nutstore; OpenList in front of Quark: a file only appears
    /// once its upload has finished), where the extra rename is slow or fails.
    pub fn direct_uploads(mut self) -> Self {
        self.atomic = AtomicBool::new(false);
        self
    }

    /// Send every request once, also when the server answers busy. For a
    /// store that decides itself when to try again: Quark through OpenList,
    /// which answers 5xx when Quark can't be reached.
    pub fn without_retries(mut self) -> Self {
        self.retries = false;
        self
    }

    /// URL of a path below the data folder (`dir` adds a trailing slash).
    /// Each segment is escaped (`/`, `\`, `%` too) and `.` or `..` is
    /// dropped, so no URL leads out of the folder; the [`Store`] methods
    /// refuse such paths before they get here ([`check_path`]), rather than
    /// act on another file than the one asked for.
    fn url(&self, path: &str, dir: bool) -> Url {
        let mut u = self.server.clone();
        {
            let mut segs = u.path_segments_mut().expect("http url");
            segs.pop_if_empty();
            for s in self.folder.iter().map(String::as_str).chain(segments(path)) {
                segs.push(s);
            }
            if dir {
                segs.push("");
            }
        }
        u
    }

    fn req(&self, agent: &ureq::Agent, method: &str, url: &Url) -> ureq::Request {
        agent.request_url(method, url).set("Authorization", &self.auth)
    }

    /// Send a request once. `send` builds and sends it.
    fn once(&self, method: &str, url: &Url, send: impl FnOnce() -> Result<ureq::Response, ureq::Error>) -> Result<ureq::Response, ureq::Error> {
        let t = Instant::now();
        let res = send();
        trace(method, url, t, &res);
        res
    }

    /// Send a request that does the same when it arrives twice, and again
    /// while the server answers busy ([`retry::send`]). `send` builds and
    /// sends the whole request each time.
    fn idempotent(&self, method: &str, url: &Url, mut send: impl FnMut() -> Result<ureq::Response, ureq::Error>) -> Result<ureq::Response, ureq::Error> {
        let mut try_once = || self.once(method, url, &mut send);
        if self.retries {
            retry::send(&format!("WebDAV {method} {}", url.path()), try_once)
        } else {
            try_once()
        }
    }

    fn propfind(&self, url: &Url, depth: &str, body: &str) -> Result<Option<Vec<DavItem>>> {
        Ok(self.propfind_page(url, depth, body)?.map(|(items, _)| items))
    }

    /// What is in the folder at `url`, all pages of it. Never only some of
    /// them: what a listing doesn't have is taken to be gone, uploaded again
    /// or cleaned up after.
    ///
    /// Of the link to the next page only the query is used, on the URL of the
    /// first. Nutstore's link has the folder's path in it encoded twice, and
    /// it is up to us, not to the server, where the password is sent.
    fn propfind_all(&self, url: &Url, body: &str) -> Result<Option<Vec<DavItem>>> {
        let Some((mut items, mut next)) = self.propfind_page(url, "1", body)? else { return Ok(None) };
        if next.is_none() {
            return Ok(Some(items));
        }
        let mut seen: HashSet<String> = items.iter().map(|i| i.path.clone()).collect();
        let mut pages = 1;
        while let Some(query) = next {
            let lost = || anyhow!(crate::tr!("WebDAV 文件夹没有列全（第 {pages} 页之后）", "The WebDAV folder wasn't listed in full (after page {pages})"));
            if query.is_empty() || pages >= MAX_PAGES {
                return Err(lost());
            }
            let mut at = url.clone();
            at.set_query(Some(&query));
            // Gone between two pages: the next listing tells.
            let Some((more, then)) = self.propfind_page(&at, "1", body)? else { return Err(anyhow!(Unavailable(lost().to_string()))) };
            let before = seen.len();
            items.extend(more.into_iter().filter(|i| seen.insert(i.path.clone())));
            // The same again, or nothing, with yet another page after it.
            if then.is_some() && seen.len() == before {
                return Err(lost());
            }
            next = then;
            pages += 1;
        }
        Ok(Some(items))
    }

    /// One answer to `PROPFIND`, and the query of the next page's URL when it
    /// says there is one (empty when it has none).
    fn propfind_page(&self, url: &Url, depth: &str, body: &str) -> Result<Option<(Vec<DavItem>, Option<String>)>> {
        let res = self.idempotent("PROPFIND", url, || {
            self.req(&self.agent, "PROPFIND", url).set("Depth", depth).set("Content-Type", "application/xml; charset=utf-8").send_string(body)
        });
        match res {
            Ok(r) => {
                let next = next_link(r.all("link")).map(|to| url.join(to).ok().and_then(|u| u.query().map(str::to_string)).unwrap_or_default());
                Ok(Some((parse_multistatus(&r.into_string()?)?, next)))
            }
            Err(e) => self.missing(e).map(|()| None),
        }
    }

    /// `Ok` when the error only says that there is nothing at the path
    /// ([`is_missing`]).
    fn missing(&self, e: ureq::Error) -> Result<()> {
        match e {
            ureq::Error::Status(404, _) => Ok(()),
            ureq::Error::Status(409, r) => {
                let body = r.into_string().unwrap_or_default();
                if is_missing(409, &body) {
                    return Ok(());
                }
                Err(match ureq::Response::new(409, "Conflict", &body) {
                    Ok(r) => self.error(ureq::Error::Status(409, r)),
                    Err(e) => self.error(e),
                })
            }
            e => Err(self.error(e)),
        }
    }

    fn mkcol(&self, url: &Url) -> Result<()> {
        let mut attempt = 0;
        loop {
            // Once: a second MKCOL after a lost answer finds the folder there,
            // which not every server answers with a status taken as fine here.
            match self.once("MKCOL", url, || self.req(&self.agent, "MKCOL", url).call()) {
                Ok(_) => return Ok(()),
                // 405: already exists. Some servers answer 301 (redirect to the
                // existing folder) when it exists as well.
                Err(ureq::Error::Status(301 | 405, _)) => return Ok(()),
                // Others 403 or 409, which otherwise say that the account may
                // not make it or that a folder above it is missing: whether it
                // is there tells.
                Err(ureq::Error::Status(code @ (403 | 409), r)) => {
                    let refused = self.error(ureq::Error::Status(code, r));
                    return match self.propfind(url, "0", PROPFIND_LIST)? {
                        Some(_) => Ok(()),
                        None => Err(refused),
                    };
                }
                // Locked: nothing was done. OpenList answers it while another
                // request makes the same folder or uploads into it.
                Err(ureq::Error::Status(423, r)) if self.retries => match retry::retry_wait(attempt, r.header("Retry-After"), Utc::now()) {
                    Some(wait) => {
                        attempt += 1;
                        std::thread::sleep(wait);
                    }
                    None => return Err(self.error(ureq::Error::Status(423, r))),
                },
                Err(e) => return Err(self.error(e)),
            }
        }
    }

    /// Create the data folder (and the folders above it inside the server
    /// URL) when missing.
    fn ensure_root(&self) -> Result<()> {
        if self.known_dirs.lock().unwrap().contains("") {
            return Ok(());
        }
        let root = self.url("", true);
        if self.propfind(&root, "0", PROPFIND_LIST)?.is_none() {
            let mut u = self.server.clone();
            for seg in &self.folder {
                u.path_segments_mut().expect("http url").pop_if_empty().push(seg).push("");
                self.mkcol(&u)?;
            }
            if self.propfind(&root, "0", PROPFIND_LIST)?.is_none() {
                bail!(crate::tr!("无法在 WebDAV 服务器上创建文件夹 {}", "Couldn't create the folder {} on the WebDAV server", self.folder.join("/")));
            }
        }
        self.known_dirs.lock().unwrap().insert(String::new());
        Ok(())
    }

    /// Create every folder above `path`.
    fn ensure_parents(&self, path: &str) -> Result<()> {
        self.ensure_root()?;
        let segs: Vec<&str> = segments(path).collect();
        for i in 1..segs.len() {
            let dir = segs[..i].join("/");
            if self.known_dirs.lock().unwrap().contains(&dir) {
                continue;
            }
            self.mkcol(&self.url(&dir, true))?;
            self.known_dirs.lock().unwrap().insert(dir);
        }
        Ok(())
    }

    /// Make sure the folder holding `path` exists: one `PROPFIND` the first
    /// time, `MKCOL`s only when it is missing. `true` when it was missing.
    fn ensure_parent_exists(&self, path: &str) -> Result<bool> {
        let segs: Vec<&str> = segments(path).collect();
        let parent = segs[..segs.len().saturating_sub(1)].join("/");
        if self.known_dirs.lock().unwrap().contains(&parent) {
            return Ok(false);
        }
        if self.propfind(&self.url(&parent, true), "0", PROPFIND_LIST)?.is_some() {
            let mut known = self.known_dirs.lock().unwrap();
            for i in 0..segs.len() {
                known.insert(segs[..i].join("/"));
            }
            return Ok(false);
        }
        self.ensure_parents(path)?;
        Ok(true)
    }

    fn put(&self, path: &str, body: &Body) -> Result<()> {
        let url = self.url(path, false);
        // Servers may reject a PUT into a missing folder before reading the
        // body and drop the connection mid-upload, so large uploads check the
        // folder first. Small writes just retry after creating it.
        if matches!(body, Body::File(_)) {
            self.ensure_parent_exists(path)?;
        }
        let mut created = false;
        loop {
            let payload = match body {
                Body::Bytes(b) => Payload::Bytes(b),
                Body::File(p) => {
                    let f = std::fs::File::open(p).with_context(|| crate::tr!("无法读取 {}", "Can't read {}", p.display()))?;
                    let len = f.metadata()?.len();
                    Payload::File(f, len)
                }
            };
            let res = self.idempotent("PUT", &url, || {
                let req = self.req(&self.bulk, "PUT", &url).set("Content-Type", "application/octet-stream");
                match &payload {
                    Payload::Bytes(b) => req.send_bytes(b),
                    Payload::File(f, len) => {
                        // Each try sends the file from its start. One that
                        // can't be wound back would arrive short, and the
                        // length makes the server turn it down.
                        let mut f = f;
                        let _ = f.rewind();
                        // An explicit length avoids chunked uploads, which
                        // some WebDAV servers reject.
                        req.set("Content-Length", &len.to_string()).send(f)
                    }
                }
            });
            match res {
                Ok(_) => return Ok(()),
                Err(ureq::Error::Status(404 | 409, _)) if !created => {
                    self.ensure_parents(path)?;
                    created = true;
                }
                // InfiniCloud's answer for a missing folder, and any server's
                // for an account that may not write there: the folder tells.
                Err(ureq::Error::Status(403, r)) if !created => {
                    let refused = self.error(ureq::Error::Status(403, r));
                    if !self.ensure_parent_exists(path)? {
                        return Err(refused);
                    }
                    created = true;
                }
                Err(e) => return Err(self.error(e)),
            }
        }
    }

    /// `Ok(false)` when the server can't move the file there ([`move_failed`]).
    fn rename(&self, from: &str, to: &str) -> Result<bool> {
        let url = self.url(from, false);
        // Once: after a lost answer the file is already moved, and a second
        // MOVE fails or moves away what is in its place by then.
        let res = self.once("MOVE", &url, || self.req(&self.agent, "MOVE", &url).set("Destination", self.url(to, false).as_str()).set("Overwrite", "T").call());
        match res {
            Ok(_) => Ok(true),
            Err(ureq::Error::Status(code, _)) if move_failed(code) => {
                crate::logger::log("cloud", format!("WebDAV MOVE of {}: HTTP {code}; uploading without it", url.path()));
                Ok(false)
            }
            Err(e) => Err(self.error(e)),
        }
    }

    fn put_atomic(&self, path: &str, body: Body) -> Result<()> {
        if !self.atomic.load(Ordering::Relaxed) {
            return self.put(path, &body);
        }
        let tmp = temp_name(path);
        self.put(&tmp, &body)?;
        match self.rename(&tmp, path) {
            Ok(true) => Ok(()),
            Ok(false) => {
                // The file first: what is cleaned up can wait, and whatever
                // the failed MOVE left in its place is replaced.
                let put = self.put(path, &body);
                if put.is_ok() {
                    self.atomic.store(false, Ordering::Relaxed);
                }
                let _ = self.remove(&tmp);
                put
            }
            Err(e) => {
                let _ = self.remove(&tmp);
                Err(e)
            }
        }
    }

    fn get(&self, agent: &ureq::Agent, path: &str) -> Result<Option<ureq::Response>> {
        self.get_with(agent, path, |req| req)
    }

    fn get_with(&self, agent: &ureq::Agent, path: &str, with: impl Fn(ureq::Request) -> ureq::Request) -> Result<Option<ureq::Response>> {
        let url = self.url(path, false);
        match self.idempotent("GET", &url, || with(self.req(agent, "GET", &url)).call()) {
            Ok(r) => Ok(Some(r)),
            Err(e) => self.missing(e).map(|()| None),
        }
    }
}

impl Store for WebDav {
    fn kind(&self) -> &'static str {
        "webDav"
    }

    fn label(&self) -> String {
        let mut u = self.url("", false);
        let _ = u.set_username("");
        let _ = u.set_password(None);
        decode(u.as_str())
    }

    fn quota(&self) -> Result<(Option<u64>, Option<u64>)> {
        let items = self.propfind(&self.url("", true), "0", PROPFIND_QUOTA)?.unwrap_or_default();
        let Some(i) = items.first() else { return Ok((None, None)) };
        Ok((i.quota_used, i.quota_used.zip(i.quota_available).map(|(u, a)| u + a)))
    }

    fn check(&self) -> Result<()> {
        self.known_dirs.lock().unwrap().remove("");
        self.ensure_root()
    }

    fn list(&self, dir: &str) -> Result<Vec<Entry>> {
        check_path(dir)?;
        let url = self.url(dir, true);
        let Some(items) = self.propfind_all(&url, PROPFIND_LIST)? else {
            return Ok(Vec::new());
        };
        let me = decode(url.path());
        let me = me.trim_end_matches('/');
        Ok(items
            .into_iter()
            .filter(|i| i.path.trim_end_matches('/') != me)
            .filter_map(|i| {
                let name = i.path.trim_end_matches('/').rsplit('/').next()?.to_string();
                // The server says what the names are: one no path may have
                // (`..`, a `\`) is no file of ours.
                is_safe_name(&name).then(|| Entry {
                    tag: if i.etag.is_empty() { format!("{}|{}", i.modified, i.size) } else { i.etag.clone() },
                    modified: http_time(&i.modified),
                    name,
                    is_dir: i.is_dir,
                    size: i.size,
                })
            })
            .collect())
    }

    fn read(&self, path: &str) -> Result<Option<Vec<u8>>> {
        check_path(path)?;
        let Some(r) = self.get(&self.agent, path)? else { return Ok(None) };
        let mut buf = Vec::new();
        r.into_reader().read_to_end(&mut buf).map_err(|e| anyhow!(Unavailable(e.to_string())))?;
        Ok(Some(buf))
    }

    fn download(&self, path: &str, dest: &Path) -> Result<()> {
        check_path(path)?;
        let r = self.get(&self.bulk, path)?.ok_or_else(|| anyhow!(crate::tr!("云端找不到文件 {path}", "File not found in the cloud: {path}")))?;
        let tmp = dest.with_extension("download");
        let mut out = std::fs::File::create(&tmp).with_context(|| crate::tr!("无法写入 {}", "Can't write {}", tmp.display()))?;
        std::io::copy(&mut r.into_reader(), &mut out).map_err(|e| anyhow!(Unavailable(e.to_string())))?;
        drop(out);
        std::fs::rename(&tmp, dest)?;
        Ok(())
    }

    fn open_part(&self, path: &str, from: u64, len: Option<u64>) -> Opened {
        let open = || {
            check_path(path)?;
            Ok(self.get_with(&self.bulk, path, |req| part::ranged(req, from, len))?.map(|r| Part::of(r, from)))
        };
        Some(open())
    }

    fn write(&self, path: &str, data: &[u8]) -> Result<()> {
        check_path(path)?;
        self.put_atomic(path, Body::Bytes(data))
    }

    fn upload(&self, path: &str, src: &Path) -> Result<()> {
        check_path(path)?;
        self.put_atomic(path, Body::File(src))
    }

    fn remove(&self, path: &str) -> Result<()> {
        check_path(path)?;
        let url = self.url(path, false);
        match self.idempotent("DELETE", &url, || self.req(&self.agent, "DELETE", &url).call()) {
            Ok(_) => Ok(()),
            Err(e) => self.missing(e),
        }
    }

    fn cache_scope(&self) -> Option<String> {
        Some(format!("webdav|{}|{}", self.username, self.url("", true)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_multistatus_with_prefixes_and_encoding() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<D:multistatus xmlns:D="DAV:">
  <D:response>
    <D:href>/dav/Ludonimbus/games/</D:href>
    <D:propstat><D:prop><D:resourcetype><D:collection/></D:resourcetype></D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat>
  </D:response>
  <D:response>
    <D:href>https://nas.local:5006/dav/Ludonimbus/games/%E8%A1%80%E6%BA%90.json</D:href>
    <D:propstat>
      <D:prop><D:resourcetype/><D:getcontentlength>42</D:getcontentlength><D:getetag>"abc"</D:getetag></D:prop>
      <D:status>HTTP/1.1 200 OK</D:status>
    </D:propstat>
    <D:propstat><D:prop><D:quota-used-bytes/></D:prop><D:status>HTTP/1.1 404 Not Found</D:status></D:propstat>
  </D:response>
</D:multistatus>"#;
        let items = parse_multistatus(xml).unwrap();
        assert_eq!(items.len(), 2);
        assert!(items[0].is_dir);
        assert_eq!(items[1].path, "/dav/Ludonimbus/games/血源.json");
        assert_eq!(items[1].size, 42);
        assert_eq!(items[1].etag, "\"abc\"");
        assert!(!items[1].is_dir);
        assert_eq!(items[1].quota_used, None);
    }

    #[test]
    fn reads_the_time_a_listing_gives() {
        let at = DateTime::parse_from_rfc3339("2026-11-27T10:00:05Z").unwrap().with_timezone(&Utc);
        assert_eq!(http_time("Fri, 27 Nov 2026 10:00:05 GMT"), Some(at));
        assert_eq!(http_time(" Fri, 27 Nov 2026 11:00:05 +0100 "), Some(at));
        assert_eq!(http_time("2026-11-27T10:00:05Z"), Some(at));
        assert_eq!(http_time(""), None);
        assert_eq!(http_time("yesterday"), None);

        let xml = r#"<?xml version="1.0"?><d:multistatus xmlns:d="DAV:"><d:response><d:href>/dav/a.zip</d:href><d:propstat>
            <d:prop><d:getlastmodified>Fri, 27 Nov 2026 10:00:05 GMT</d:getlastmodified></d:prop><d:status>HTTP/1.1 200 OK</d:status>
            </d:propstat></d:response></d:multistatus>"#;
        assert_eq!(http_time(&parse_multistatus(xml).unwrap()[0].modified), Some(at));
    }

    #[test]
    fn nutstore_says_why_a_password_is_refused() {
        let jgy = WebDav::new("https://dav.jianguoyun.com/dav/", "me@example.com", "x", "Ludonimbus", Duration::from_secs(5)).unwrap();
        let other = WebDav::new("https://nas.local:5006/", "me", "x", "Ludonimbus", Duration::from_secs(5)).unwrap();
        let refused = || ureq::Error::Status(401, ureq::Response::new(401, "Unauthorized", "").unwrap());
        assert!(jgy.is_nutstore() && !other.is_nutstore());
        assert!(format!("{:#}", jgy.error(refused())).contains("401"));
        assert_ne!(format!("{:#}", jgy.error(refused())), format!("{:#}", other.error(refused())), "Nutstore names the app password");
    }

    #[test]
    fn nutstore_is_uploaded_to_directly() {
        let direct = |url: &str| !WebDav::new(url, "me", "x", "Ludonimbus", Duration::from_secs(5)).unwrap().atomic.into_inner();
        assert!(direct("https://dav.jianguoyun.com/dav/"));
        assert!(!direct("https://nas.local:5006/"));
    }

    #[test]
    fn a_failed_answer_is_told_by_its_message() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?><d:error xmlns:d="DAV:" xmlns:s="http://ns.jianguoyun.com"><s:exception>DuplicateName</s:exception><s:message>The object on path /games/a.zip existed</s:message></d:error>"#;
        assert_eq!(reason(xml), "The object on path /games/a.zip existed");
        assert_eq!(reason(" Internal Server Error "), "Internal Server Error");
        assert_eq!(reason("<d:error xmlns:d=\"DAV:\"/>"), "<d:error xmlns:d=\"DAV:\"/>");
        assert_eq!(reason(&"x".repeat(900)).len(), 300);
        assert_eq!(reason(""), "");

        assert!(is_missing(404, ""));
        assert!(is_missing(409, "<s:exception>AncestorsNotFound</s:exception>"));
        assert!(!is_missing(409, xml) && !is_missing(409, "") && !is_missing(500, "AncestorsNotFound"));
    }

    #[test]
    fn finds_the_next_page_of_a_listing() {
        let nutstore = r#"<https://dav.jianguoyun.com/dav/a%2520b/?marker=x%2Fy>; rel="next""#;
        assert_eq!(next_link([nutstore]), Some("https://dav.jianguoyun.com/dav/a%2520b/?marker=x%2Fy"));
        assert_eq!(next_link([r#"<?p=1>; rel="prev first", <?p=3,4>; title="a, b"; REL = "last Next""#]), Some("?p=3,4"));
        assert_eq!(next_link(["<?p=1>; rel=prev", "<?p=3>; rel=next"]), Some("?p=3"));
        assert_eq!(next_link([r#"<https://nas.local/style.css>; rel="preload", <?p=2>; rev="next""#]), None);
        assert_eq!(next_link(["", "next", "<?p=2", "<>"]), None);
        assert_eq!(next_link([]), None);
    }

    #[test]
    fn builds_urls_below_the_folder() {
        let d = WebDav::new("https://dav.example.com/dav", "u", "p", "Ludo nimbus/sub", Duration::from_secs(5)).unwrap();
        assert_eq!(d.url("", true).as_str(), "https://dav.example.com/dav/Ludo%20nimbus/sub/");
        assert_eq!(d.url("games/x/snapshots/1.zip", false).as_str(), "https://dav.example.com/dav/Ludo%20nimbus/sub/games/x/snapshots/1.zip");
        assert_eq!(d.label(), "https://dav.example.com/dav/Ludo nimbus/sub");
        // No segment leads out of the folder, however it is written.
        for (path, url) in [("games/../../x", "games/x"), (r"games\..\x", "games%5C..%5Cx"), ("games/%2e%2e/x", "games/%252e%252e/x")] {
            assert_eq!(d.url(path, false).as_str(), format!("https://dav.example.com/dav/Ludo%20nimbus/sub/{url}"), "{path}");
        }
    }
}
