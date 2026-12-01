//! The report relay: turns the reports Ludonimbus sends ("Send to the
//! developer", crates/core/src/report.rs) into GitHub issues, so the people
//! who report need no GitHub account. The issue (title and text) is public;
//! saves attached to a report stay on this server only, and are deleted
//! after 90 days. Nothing else is kept: no addresses, no logs of who sent what.
//!
//! It runs behind Caddy (docker-compose.yml), which provides HTTPS and caps
//! the request size. Deployment: docs/development.md, "Report relay".
//!
//! Settings (environment):
//!   GITHUB_TOKEN   a fine-grained token: this repository only, Issues read and write (required)
//!   GITHUB_REPO    owner/name (default Shupian0510/Ludonimbus)
//!   LISTEN         where to listen (default 0.0.0.0:8080)
//!   DATA_DIR       where attached saves are kept (default /data)
//!   RATE_PER_HOUR  reports per address per hour (default 5)
//!   DAILY_LIMIT    reports per day from everyone together (default 200)
//!   TRUST_PROXY    0: use the connection's address, not X-Forwarded-For (default 1, as behind Caddy)

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine;
use serde::{Deserialize, Serialize};

/// The most a request may carry: the app's 8 MiB of saves in base64, and the text.
const MAX_REQUEST: usize = 12 << 20;
/// The most attached saves may add up to, decoded (the app's `report::MAX_BYTES`).
const MAX_FILES_BYTES: usize = 8 << 20;
const MAX_FILES: usize = 64;
const MAX_TITLE: usize = 200;
/// GitHub takes 65536 characters; this leaves room for the relay's line.
const MAX_BODY: usize = 60_000;
/// How long attached saves are kept.
const KEEP: Duration = Duration::from_secs(90 * 24 * 3600);
const HOUR: Duration = Duration::from_secs(3600);
const DAY: Duration = Duration::from_secs(24 * 3600);

/// The kinds the app sends (`report::Kind::label`); each is also the issue's label.
const KINDS: [&str; 5] = ["misdetected", "missing-rule", "conversion", "save-not-found", "feedback"];

/// A report as the app sends it.
#[derive(Deserialize)]
struct Incoming {
    kind: String,
    title: String,
    body: String,
    version: String,
    /// Attached saves: name and content (base64).
    #[serde(default)]
    files: Vec<(String, String)>,
}

/// What the app gets back: the new issue's address.
#[derive(Debug, Serialize)]
struct Answer {
    url: String,
}

/// A report turned down: the status code and why.
#[derive(Debug, PartialEq)]
struct Refusal(u16, &'static str);

/// A report that passed every check.
#[derive(Debug)]
struct Checked {
    kind: &'static str,
    title: String,
    body: String,
    version: String,
    files: Vec<(String, Vec<u8>)>,
}

fn check(r: Incoming) -> Result<Checked, Refusal> {
    let kind = KINDS.iter().copied().find(|k| *k == r.kind).ok_or(Refusal(400, "unknown kind"))?;
    let title = r.title.trim().to_string();
    if title.is_empty() || title.chars().count() > MAX_TITLE {
        return Err(Refusal(400, "the title is empty or too long"));
    }
    if r.body.chars().count() > MAX_BODY {
        return Err(Refusal(413, "the text is too long"));
    }
    let version = r.version.trim().to_string();
    if version.is_empty() || version.len() > 40 || !version.chars().all(|c| c.is_ascii_alphanumeric() || ".+-".contains(c)) {
        return Err(Refusal(400, "unknown version"));
    }
    if r.files.len() > MAX_FILES {
        return Err(Refusal(413, "too many files"));
    }
    let mut files = Vec::new();
    let mut total = 0;
    for (name, data) in r.files {
        let bytes = base64::engine::general_purpose::STANDARD.decode(data.as_bytes()).map_err(|_| Refusal(400, "a file isn't base64"))?;
        total += bytes.len();
        if total > MAX_FILES_BYTES {
            return Err(Refusal(413, "the files are too big"));
        }
        files.push((name, bytes));
    }
    Ok(Checked { kind, title, body: r.body, version, files })
}

/// The name a file is kept under: its place in the report, then the last
/// part of its name in plain characters (no folders, nothing hidden).
fn stored_name(i: usize, name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let clean: String = last.chars().map(|c| if c.is_alphanumeric() || "._- ()".contains(c) { c } else { '_' }).take(80).collect();
    let clean = clean.trim_start_matches('.').trim();
    format!("{:02}-{}", i + 1, if clean.is_empty() { "file" } else { clean })
}

/// A report's id: when it came (seconds since 1970, what the cleanup goes by) and a counter.
fn new_id(now: SystemTime) -> String {
    static N: AtomicU32 = AtomicU32::new(0);
    let t = now.duration_since(UNIX_EPOCH).unwrap_or_default();
    format!("{}-{:06}-{}", t.as_secs(), t.subsec_micros(), N.fetch_add(1, Ordering::Relaxed) % 1000)
}

/// When the report `id` came, from its id.
fn id_time(id: &str) -> Option<SystemTime> {
    let secs: u64 = id.split('-').next()?.parse().ok()?;
    Some(UNIX_EPOCH + Duration::from_secs(secs))
}

/// Reports per address in the last hour, and from everyone in the last day.
#[derive(Default)]
struct Limits {
    by_addr: HashMap<String, Vec<Instant>>,
    all: Vec<Instant>,
}

impl Limits {
    /// Counts a report from `addr` at `now`, unless a limit is reached.
    fn allow(&mut self, addr: &str, now: Instant, per_hour: usize, per_day: usize) -> Result<(), Refusal> {
        self.all.retain(|t| now.duration_since(*t) < DAY);
        self.by_addr.retain(|_, v| {
            v.retain(|t| now.duration_since(*t) < HOUR);
            !v.is_empty()
        });
        if self.all.len() >= per_day {
            return Err(Refusal(429, "too many reports today"));
        }
        let mine = self.by_addr.entry(addr.to_string()).or_default();
        if mine.len() >= per_hour {
            return Err(Refusal(429, "too many reports from here"));
        }
        mine.push(now);
        self.all.push(now);
        Ok(())
    }
}

struct Config {
    token: String,
    repo: String,
    listen: String,
    data: PathBuf,
    per_hour: usize,
    per_day: usize,
    trust_proxy: bool,
}

impl Config {
    fn from_env() -> Result<Self, String> {
        let var = |k: &str| std::env::var(k).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        let num = |k: &str, default: usize| var(k).map_or(Ok(default), |v| v.parse().map_err(|_| format!("{k}={v:?} isn't a number")));
        let token = var("GITHUB_TOKEN").ok_or("GITHUB_TOKEN isn't set: a fine-grained token with Issues read and write on the repository")?;
        let repo = var("GITHUB_REPO").unwrap_or_else(|| "Shupian0510/Ludonimbus".into());
        if repo.split('/').filter(|p| !p.is_empty()).count() != 2 {
            return Err(format!("GITHUB_REPO={repo:?} isn't owner/name"));
        }
        Ok(Config {
            token,
            repo,
            listen: var("LISTEN").unwrap_or_else(|| "0.0.0.0:8080".into()),
            data: var("DATA_DIR").map_or_else(|| PathBuf::from("/data"), PathBuf::from),
            per_hour: num("RATE_PER_HOUR", 5)?,
            per_day: num("DAILY_LIMIT", 200)?,
            trust_proxy: var("TRUST_PROXY").is_none_or(|v| v != "0"),
        })
    }
}

struct State {
    cfg: Config,
    limits: Mutex<Limits>,
}

/// What is kept of a report with saves, next to them (report.json).
#[derive(Serialize)]
struct Kept<'a> {
    id: &'a str,
    kind: &'a str,
    title: &'a str,
    issue: &'a str,
    version: &'a str,
    files: Vec<KeptFile<'a>>,
}

#[derive(Serialize)]
struct KeptFile<'a> {
    /// The name in the game's save folders (as the app sent it).
    name: &'a str,
    stored: String,
    size: usize,
}

/// One report: keeps its saves, opens the issue (`open`: title, text,
/// labels → its address) and answers that address.
fn handle(state: &State, addr: &str, raw: &[u8], now: SystemTime, open: impl Fn(&str, &str, &[&str]) -> Result<String, String>) -> Result<Answer, Refusal> {
    let r = check(serde_json::from_slice(raw).map_err(|_| Refusal(400, "not a report"))?)?;
    state.limits.lock().unwrap_or_else(|e| e.into_inner()).allow(addr, Instant::now(), state.cfg.per_hour, state.cfg.per_day)?;
    let id = new_id(now);
    let dir = state.cfg.data.join(&id);
    let mut body = format!("{}\n\n---\n<sub>Sent from Ludonimbus {} through the report relay.", r.body.trim_end(), r.version);
    if !r.files.is_empty() {
        let size: usize = r.files.iter().map(|(_, b)| b.len()).sum();
        let kept = std::fs::create_dir_all(&dir)
            .and_then(|_| r.files.iter().enumerate().try_for_each(|(i, (name, data))| std::fs::write(dir.join(stored_name(i, name)), data)));
        if let Err(e) = kept {
            eprintln!("report {id}: couldn't keep its files: {e}");
            let _ = std::fs::remove_dir_all(&dir);
            return Err(Refusal(500, "the files couldn't be kept"));
        }
        body += &format!(" {} save file(s), {} KB, kept privately on the relay for 90 days: `{id}`.", r.files.len(), size.div_ceil(1024));
    }
    body += "</sub>\n";
    match open(&r.title, &body, &["report", r.kind]) {
        Ok(url) => {
            if !r.files.is_empty() {
                let files = r.files.iter().enumerate().map(|(i, (name, data))| KeptFile { name, stored: stored_name(i, name), size: data.len() }).collect();
                let kept = Kept { id: &id, kind: r.kind, title: &r.title, issue: &url, version: &r.version, files };
                if let Err(e) = serde_json::to_vec_pretty(&kept).map_err(std::io::Error::other).and_then(|j| std::fs::write(dir.join("report.json"), j)) {
                    eprintln!("report {id}: couldn't write report.json: {e}");
                }
            }
            eprintln!("report {id} ({}, {} file(s)) → {url}", r.kind, r.files.len());
            Ok(Answer { url })
        }
        Err(e) => {
            eprintln!("report {id}: GitHub didn't take it: {e}");
            let _ = std::fs::remove_dir_all(&dir);
            Err(Refusal(502, "GitHub didn't take the report"))
        }
    }
}

/// Opens the issue on GitHub: its address.
fn open_issue(cfg: &Config, title: &str, body: &str, labels: &[&str]) -> Result<String, String> {
    #[derive(Deserialize)]
    struct Created {
        html_url: String,
    }
    let res = ureq::post(&format!("https://api.github.com/repos/{}/issues", cfg.repo))
        .set("Authorization", &format!("Bearer {}", cfg.token))
        .set("Accept", "application/vnd.github+json")
        .set("X-GitHub-Api-Version", "2022-11-28")
        .set("User-Agent", "ludonimbus-report-relay")
        .timeout(Duration::from_secs(30))
        .send_json(serde_json::json!({ "title": title, "body": body, "labels": labels }));
    match res {
        Ok(r) => r.into_json::<Created>().map(|c| c.html_url).map_err(|e| e.to_string()),
        Err(ureq::Error::Status(code, r)) => Err(format!("{code}: {}", r.into_string().unwrap_or_default().chars().take(300).collect::<String>())),
        Err(e) => Err(e.to_string()),
    }
}

/// Deletes the saves of reports older than `keep`: how many reports' saves went.
/// Only folders named like a report id are touched.
fn clean(data: &Path, keep: Duration, now: SystemTime) -> usize {
    let Ok(entries) = std::fs::read_dir(data) else { return 0 };
    let mut gone = 0;
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let old = id_time(&name).and_then(|t| now.duration_since(t).ok()).is_some_and(|age| age > keep);
        if old && e.path().is_dir() && std::fs::remove_dir_all(e.path()).is_ok() {
            gone += 1;
        }
    }
    gone
}

/// The sender's address: behind Caddy the first X-Forwarded-For entry
/// (Caddy replaces what a client sends there itself), else the connection's.
fn client_addr(req: &tiny_http::Request, trust_proxy: bool) -> String {
    let forwarded =
        req.headers().iter().find(|h| h.field.equiv("X-Forwarded-For")).and_then(|h| h.value.as_str().split(',').next().map(|a| a.trim().to_string()));
    match forwarded.filter(|a| trust_proxy && !a.is_empty()) {
        Some(a) => a,
        None => req.remote_addr().map(|a| a.ip().to_string()).unwrap_or_default(),
    }
}

fn reply(code: u16, json: String) -> tiny_http::Response<std::io::Cursor<Vec<u8>>> {
    let kind = tiny_http::Header::from_bytes("Content-Type", "application/json; charset=utf-8").expect("a valid header");
    tiny_http::Response::from_string(json).with_status_code(code).with_header(kind)
}

fn refuse(r: Refusal) -> tiny_http::Response<std::io::Cursor<Vec<u8>>> {
    reply(r.0, serde_json::json!({ "error": r.1 }).to_string())
}

fn serve(state: &State, mut req: tiny_http::Request) {
    let method = req.method().clone();
    let path = req.url().split('?').next().unwrap_or_default().to_string();
    let res = match (&method, path.as_str()) {
        (tiny_http::Method::Get, "/health") => reply(200, "{\"ok\":true}".into()),
        (tiny_http::Method::Post, "/" | "/report") => {
            let addr = client_addr(&req, state.cfg.trust_proxy);
            let mut raw = Vec::new();
            if req.body_length().is_some_and(|n| n > MAX_REQUEST) {
                refuse(Refusal(413, "too big"))
            } else {
                match Read::take(req.as_reader(), MAX_REQUEST as u64 + 1).read_to_end(&mut raw) {
                    Err(_) => refuse(Refusal(400, "the report couldn't be read")),
                    Ok(_) if raw.len() > MAX_REQUEST => refuse(Refusal(413, "too big")),
                    Ok(_) => match handle(state, &addr, &raw, SystemTime::now(), |t, b, l| open_issue(&state.cfg, t, b, l)) {
                        Ok(a) => reply(200, serde_json::to_string(&a).unwrap_or_default()),
                        Err(r) => refuse(r),
                    },
                }
            }
        }
        _ => refuse(Refusal(404, "not here")),
    };
    let _ = req.respond(res);
}

fn main() {
    let cfg = Config::from_env().unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(2);
    });
    if let Err(e) = std::fs::create_dir_all(&cfg.data) {
        eprintln!("can't use {}: {e}", cfg.data.display());
        std::process::exit(2);
    }
    let server = Arc::new(tiny_http::Server::http(&cfg.listen).unwrap_or_else(|e| {
        eprintln!("can't listen on {}: {e}", cfg.listen);
        std::process::exit(2);
    }));
    eprintln!("report relay for {} on {}", cfg.repo, cfg.listen);
    let data = cfg.data.clone();
    std::thread::spawn(move || loop {
        let gone = clean(&data, KEEP, SystemTime::now());
        if gone > 0 {
            eprintln!("deleted the saves of {gone} report(s) older than 90 days");
        }
        std::thread::sleep(Duration::from_secs(6 * 3600));
    });
    let state = Arc::new(State { cfg, limits: Mutex::new(Limits::default()) });
    let workers: Vec<_> = (0..4)
        .map(|_| {
            let (server, state) = (server.clone(), state.clone());
            std::thread::spawn(move || {
                for req in server.incoming_requests() {
                    serve(&state, req);
                }
            })
        })
        .collect();
    for w in workers {
        let _ = w.join();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn report(kind: &str, files: Vec<(&str, &[u8])>) -> Vec<u8> {
        let files: Vec<(String, String)> = files.into_iter().map(|(n, d)| (n.to_string(), base64::engine::general_purpose::STANDARD.encode(d))).collect();
        serde_json::to_vec(
            &serde_json::json!({ "kind": kind, "title": "Recognised wrongly: Celeste", "body": "### What\n\nthe saves", "version": "1.0.0", "files": files }),
        )
        .unwrap()
    }

    fn state(dir: &Path) -> State {
        let cfg = Config { token: "t".into(), repo: "o/r".into(), listen: String::new(), data: dir.to_path_buf(), per_hour: 2, per_day: 3, trust_proxy: true };
        State { cfg, limits: Mutex::new(Limits::default()) }
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("report-relay-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn only_reports_that_fit_go_through() {
        let r = |kind: &str, title: &str, body: String, version: &str, files: Vec<(String, String)>| {
            check(Incoming { kind: kind.into(), title: title.into(), body, version: version.into(), files })
        };
        assert!(r("misdetected", "A", "b".into(), "1.0.0-dev.3", vec![]).is_ok());
        assert_eq!(r("spam", "A", "b".into(), "1.0.0", vec![]).unwrap_err().0, 400);
        assert_eq!(r("feedback", "  ", "b".into(), "1.0.0", vec![]).unwrap_err().0, 400);
        assert_eq!(r("feedback", "A", "x".repeat(MAX_BODY + 1), "1.0.0", vec![]).unwrap_err().0, 413);
        assert_eq!(r("feedback", "A", "b".into(), "1.0 <script>", vec![]).unwrap_err().0, 400);
        assert_eq!(r("feedback", "A", "b".into(), "1.0.0", vec![("a".into(), "not base64!".into())]).unwrap_err().0, 400);
        let big = base64::engine::general_purpose::STANDARD.encode(vec![0u8; MAX_FILES_BYTES / 2 + 1]);
        assert_eq!(r("feedback", "A", "b".into(), "1.0.0", vec![("a".into(), big.clone()), ("b".into(), big)]).unwrap_err().0, 413);
    }

    #[test]
    fn kept_files_have_plain_names() {
        assert_eq!(stored_name(0, "<winLocalAppData>/Celeste/Saves/0.celeste"), "01-0.celeste");
        assert_eq!(stored_name(1, "../../etc/passwd"), "02-passwd");
        assert_eq!(stored_name(2, "..\\.."), "03-file");
        assert_eq!(stored_name(3, ".hidden"), "04-hidden");
        assert_eq!(stored_name(4, "a:b*c?.sav"), "05-a_b_c_.sav");
    }

    #[test]
    fn each_address_and_the_day_have_a_limit() {
        let mut l = Limits::default();
        let t = Instant::now();
        assert!(l.allow("1.1.1.1", t, 2, 3).is_ok());
        assert!(l.allow("1.1.1.1", t, 2, 3).is_ok());
        assert_eq!(l.allow("1.1.1.1", t, 2, 3), Err(Refusal(429, "too many reports from here")));
        assert!(l.allow("2.2.2.2", t, 2, 3).is_ok());
        assert_eq!(l.allow("3.3.3.3", t, 2, 3), Err(Refusal(429, "too many reports today")));
        // An hour on, the address may send again; the day's count still holds.
        let later = t + HOUR + Duration::from_secs(1);
        assert_eq!(l.allow("1.1.1.1", later, 2, 3), Err(Refusal(429, "too many reports today")));
        assert!(l.allow("1.1.1.1", t + DAY + Duration::from_secs(1), 2, 3).is_ok());
    }

    #[test]
    fn a_report_opens_an_issue_and_keeps_its_saves() {
        let dir = temp("handle");
        let st = state(&dir);
        let seen = RefCell::new(None);
        let now = SystemTime::now();
        let open = |t: &str, b: &str, l: &[&str]| {
            *seen.borrow_mut() = Some((t.to_string(), b.to_string(), l.join(",")));
            Ok("https://github.com/o/r/issues/7".to_string())
        };
        let a = handle(&st, "1.1.1.1", &report("misdetected", vec![("<home>/Saves/slot 1.sav", &b"SAVE"[..])]), now, open).unwrap();
        assert_eq!(a.url, "https://github.com/o/r/issues/7");
        let (title, body, labels) = seen.borrow().clone().unwrap();
        assert_eq!(title, "Recognised wrongly: Celeste");
        assert_eq!(labels, "report,misdetected");
        assert!(body.starts_with("### What\n\nthe saves\n\n---\n<sub>Sent from Ludonimbus 1.0.0"), "{body}");
        assert!(body.contains("1 save file(s), 1 KB, kept privately"), "{body}");
        let kept: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().collect();
        assert_eq!(kept.len(), 1);
        let report_dir = kept[0].path();
        assert_eq!(std::fs::read(report_dir.join("01-slot 1.sav")).unwrap(), b"SAVE");
        let meta = std::fs::read_to_string(report_dir.join("report.json")).unwrap();
        assert!(meta.contains("issues/7") && meta.contains("<home>/Saves/slot 1.sav"), "{meta}");

        // Without saves, nothing is kept; when GitHub refuses, neither.
        assert!(handle(&st, "2.2.2.2", &report("feedback", vec![]), now, |_, b, _| Ok(b.to_string())).unwrap().url.ends_with("relay.</sub>\n"));
        assert_eq!(handle(&st, "3.3.3.3", &report("feedback", vec![("a", &b"x"[..])]), now, |_, _, _| Err("401".into())).unwrap_err().0, 502);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        assert_eq!(handle(&st, "1.1.1.1", b"{}", now, |_, _, _| Ok(String::new())).unwrap_err().0, 400);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saves_go_after_ninety_days() {
        let dir = temp("clean");
        let now = SystemTime::now();
        let old = new_id(now - KEEP - DAY);
        let new = new_id(now - DAY);
        for d in [&old, &new, &"notes".to_string()] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        assert_eq!(clean(&dir, KEEP, now), 1);
        assert!(!dir.join(&old).exists());
        assert!(dir.join(&new).exists() && dir.join("notes").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
