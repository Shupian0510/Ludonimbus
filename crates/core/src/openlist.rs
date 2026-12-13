//! [OpenList](https://github.com/OpenListTeam/OpenList) (AGPL-3.0), run by
//! Ludonimbus to reach Quark and Baidu Netdisk through WebDAV.
//!
//! - Quark has no API for third-party apps; OpenList's Quark driver talks to
//!   the Quark web API with the cookie of a signed-in browser.
//! - Baidu Netdisk has an open API, but only for apps Baidu reviewed:
//!   OpenList's BaiduNetdisk driver uses the app of OpenList's token service
//!   (api.oplist.org, "online API"), which also renews its tokens. The
//!   sign-in comes from that service's page ([`TOKEN_PAGE`],
//!   [`baidu_token_from`]).
//!
//! Ludonimbus downloads the official OpenList release once (version and
//! SHA-256 pinned here, for Windows x64 and Linux x64 / arm64), runs it
//! hidden on 127.0.0.1 with a random admin password, mounts the drive at
//! [`QUARK_MOUNT`] or [`BAIDU_MOUNT`] and adds a WebDAV-only user limited to
//! the Ludonimbus folder of the drive in use. OpenList is not modified or
//! bundled.
//!
//! Layout under `%APPDATA%\Ludonimbus\openlist` (`~/.config/Ludonimbus/openlist`):
//!
//! ```text
//! v4.2.10/openlist(.exe) the program
//! data/                  OpenList's config.json and database (holds the sign-ins)
//! start.txt              what it said at its last start, until it has its own log
//! ludonimbus.json        port and pid of the running server
//! ```
//!
//! OpenList starts in that folder and is told only paths relative to it
//! ([`DATA`]). DroidDeck 0.8 runs its Linux without proot and translates the
//! paths in the calls that programs make to the C library. A Go program makes
//! its calls itself: for OpenList there is no `/root`, only the folder it
//! was started in.
//!
//! Passwords (admin, WebDAV user) are kept in the Windows Credential Manager.
//! See docs/archive/plan-phase3.md section 1 for the measurements behind the
//! listing cache and the forced refreshes.

use crate::cloud::{secrets, Unavailable};
use crate::{lockfile::FileLock, paths, tr, util};
use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub const VERSION: &str = "v4.2.10";

/// The release file for this system, its SHA-256 and size in bytes (the
/// size is shown before downloading): GitHub's asset digests of
/// [`VERSION`].
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
mod asset {
    pub const ASSET: &str = "openlist-linux-arm64.tar.gz";
    pub const SHA256: &str = "7a66e2db1beb761cae38f7b7af4ca9c780adccef647d7919adcda9fc25bf45a0";
    pub const SIZE: u64 = 56_352_425;
}
#[cfg(all(target_os = "linux", not(target_arch = "aarch64")))]
mod asset {
    pub const ASSET: &str = "openlist-linux-amd64.tar.gz";
    pub const SHA256: &str = "060dee6fc8adfa79688a35760d218581a64b00cd10359edec097a8de82cef849";
    pub const SIZE: u64 = 59_576_582;
}
#[cfg(not(target_os = "linux"))]
mod asset {
    pub const ASSET: &str = "openlist-windows-amd64.zip";
    pub const SHA256: &str = "e5317fb186a541558421ffebd4b0b9579d0292f9e884025f0b85994bbf6c7c81";
    pub const SIZE: u64 = 59_999_218;
}
pub use asset::{ASSET, SHA256, SIZE};

/// The program's file name in the release.
const PROGRAM: &str = if cfg!(windows) { "openlist.exe" } else { "openlist" };
pub const PROJECT_URL: &str = "https://github.com/OpenListTeam/OpenList";
pub const LICENSE: &str = "AGPL-3.0";

/// Where Quark is mounted inside OpenList.
pub const QUARK_MOUNT: &str = "/quark";
/// Where Baidu Netdisk is mounted inside OpenList.
pub const BAIDU_MOUNT: &str = "/baidu";
/// OpenList's token service: its page signs in to Baidu with OpenList's own
/// app and gives back the tokens; the driver renews them there.
pub const TOKEN_PAGE: &str = "https://api.oplist.org/";
const TOKEN_RENEW: &str = "https://api.oplist.org/baiduyun/renewapi";
const WEBDAV_USER: &str = "ludonimbus";
/// Minutes OpenList keeps directory listings. Its own writes update the
/// cache; folders that other devices write to are refreshed before reading.
const CACHE_MINUTES: u32 = 30;
/// OpenList permission bits of the WebDAV user: mkdir/upload, rename, move,
/// remove, WebDAV read, WebDAV write.
const WEBDAV_PERMISSIONS: u32 = (1 << 3) | (1 << 4) | (1 << 5) | (1 << 7) | (1 << 8) | (1 << 9);

pub fn download_url() -> String {
    format!("{PROJECT_URL}/releases/download/{VERSION}/{ASSET}")
}

pub fn home() -> PathBuf {
    paths::data_dir().join("openlist")
}

pub fn exe() -> PathBuf {
    home().join(VERSION).join(PROGRAM)
}

/// Credential Manager entry for one of OpenList's passwords (tied to the
/// data folder, so tests with their own `LUDONIMBUS_HOME` don't touch the real ones).
fn key(which: &str) -> String {
    format!("openlist:{which}@{}", home().display())
}

/// OpenList's data folder as OpenList is told it: relative to [`home`].
const DATA: &str = "data";

fn data_dir() -> PathBuf {
    home().join(DATA)
}

fn state_path() -> PathBuf {
    home().join("ludonimbus.json")
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct State {
    port: u16,
    pid: Option<u32>,
    /// OpenList creates its admin user on the first start only.
    admin_created: bool,
}

fn load_state() -> State {
    std::fs::read(state_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save_state(s: &State) -> Result<()> {
    util::atomic_write(&state_path(), &serde_json::to_vec_pretty(s)?)
}

pub fn installed() -> bool {
    exe().is_file()
}

// ---------------------------------------------------------------------------
// Install

fn sha256_file(p: &Path) -> Result<String> {
    let mut f = std::fs::File::open(p).with_context(|| tr!("无法读取 {}", "Can't read {}", p.display()))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Install OpenList from the official release on GitHub, or from `zip` when
/// the user downloaded it already (GitHub can be slow or blocked). Both are
/// checked against the pinned SHA-256. `progress(done, total)` reports the download.
pub fn install(zip: Option<&Path>, progress: &dyn Fn(u64, u64)) -> Result<()> {
    std::fs::create_dir_all(home())?;
    let archive = match zip {
        Some(z) => {
            if sha256_file(z)? != SHA256 {
                bail!(tr!(
                    "这个文件不是 OpenList {VERSION} 的官方安装包 {ASSET}（SHA-256 不一致）",
                    "This file isn't the official OpenList {VERSION} package {ASSET} (SHA-256 mismatch)"
                ));
            }
            z.to_path_buf()
        }
        None => download(progress)?,
    };
    extract(&archive)?;
    if zip.is_none() {
        let _ = std::fs::remove_file(&archive);
    }
    Ok(())
}

fn download(progress: &dyn Fn(u64, u64)) -> Result<PathBuf> {
    let url = download_url();
    let fail = |e: String| {
        anyhow!(tr!(
            "无法从 GitHub 下载 OpenList：{e}。也可以在浏览器里下载 {url}，再选择下载好的文件",
            "Couldn't download OpenList from GitHub: {e}. You can also download {url} in a browser and choose the file"
        ))
    };
    let resp = crate::web::builder()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(60))
        .build()
        .get(&url)
        .call()
        .map_err(|e| fail(crate::web::reason(&e)))?;
    let total = resp.header("Content-Length").and_then(|s| s.parse().ok()).unwrap_or(SIZE);
    let part = home().join(format!("{ASSET}.part"));
    let mut file = std::fs::File::create(&part).with_context(|| tr!("无法写入 {}", "Can't write {}", part.display()))?;
    let mut reader = resp.into_reader().take(SIZE * 2);
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut done = 0u64;
    loop {
        let n = reader.read(&mut buf).map_err(|e| fail(e.to_string()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        file.write_all(&buf[..n])?;
        done += n as u64;
        progress(done, total);
    }
    file.flush()?;
    drop(file);
    let actual: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if actual != SHA256 {
        let _ = std::fs::remove_file(&part);
        bail!(tr!("下载的 OpenList 校验失败（SHA-256 不一致），请稍后重试", "The downloaded OpenList failed its check (SHA-256 mismatch). Try again later"));
    }
    let dest = home().join(ASSET);
    std::fs::rename(&part, &dest)?;
    Ok(dest)
}

/// Take the program out of the release: a zip on Windows, a tar.gz on
/// Linux (unpacked with the system's `tar`).
fn extract(archive: &Path) -> Result<()> {
    if ASSET.ends_with(".zip") {
        return extract_zip(archive);
    }
    let tmp = home().join("unpack");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp)?;
    let status = paths::host_command("tar").arg("-xzf").arg(archive).arg("-C").arg(&tmp).stdin(Stdio::null()).status();
    let program = walk_files(&tmp).into_iter().find(|p| p.file_name().is_some_and(|n| n == PROGRAM));
    let result = match (status, program) {
        (Ok(s), Some(p)) if s.success() => {
            let bytes = std::fs::read(&p)?;
            util::atomic_write(&exe(), &bytes).and_then(|()| make_executable(&exe()))
        }
        _ => Err(anyhow!(tr!("OpenList 安装包已损坏", "The OpenList package is damaged"))),
    };
    let _ = std::fs::remove_dir_all(&tmp);
    result
}

/// Every file below `dir`.
fn walk_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(walk_files(&p));
        } else {
            out.push(p);
        }
    }
    out
}

fn make_executable(p: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755))?;
    }
    let _ = p;
    Ok(())
}

/// Take `openlist.exe` out of the release zip.
fn extract_zip(zip_path: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(zip_path)?).context(tr!("OpenList 安装包已损坏", "The OpenList package is damaged"))?;
    let index = (0..zip.len())
        .find(|&i| {
            zip.by_index(i)
                .ok()
                .and_then(|e| e.enclosed_name())
                .and_then(|p| p.file_name().map(|n| n.to_string_lossy().eq_ignore_ascii_case("openlist.exe")))
                .unwrap_or(false)
        })
        .ok_or_else(|| anyhow!(tr!("OpenList 安装包里没有 openlist.exe", "The OpenList package has no openlist.exe")))?;
    let mut entry = zip.by_index(index)?;
    let mut bytes = Vec::with_capacity(entry.size() as usize);
    entry.read_to_end(&mut bytes)?;
    util::atomic_write(&exe(), &bytes)
}

// ---------------------------------------------------------------------------
// Run

/// Set when this process started OpenList (see [`release_if_started_here`]).
static STARTED_HERE: AtomicBool = AtomicBool::new(false);

fn ping(port: u16) -> bool {
    crate::web::builder()
        .timeout(Duration::from_millis(1500))
        .build()
        .get(&format!("http://127.0.0.1:{port}/ping"))
        .call()
        .ok()
        .and_then(|r| r.into_string().ok())
        .is_some_and(|s| s.contains("pong"))
}

fn free_port(preferred: u16) -> Result<u16> {
    if preferred != 0 && std::net::TcpListener::bind(("127.0.0.1", preferred)).is_ok() {
        return Ok(preferred);
    }
    Ok(std::net::TcpListener::bind(("127.0.0.1", 0))?.local_addr()?.port())
}

fn hidden(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW | DETACHED_PROCESS
        cmd.creation_flags(0x0800_0000 | 0x0000_0008);
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
}

/// An OpenList command, in the folder its paths are relative to. What it
/// says before it has its own log goes to [`said_at_start`].
fn openlist(command: &str) -> Command {
    let mut cmd = paths::host_command(exe());
    paths::start_in(cmd.args([command, "--data", DATA]), &home());
    hidden(&mut cmd);
    cmd.env("CLICOLOR", "0");
    if let Ok(f) = std::fs::File::create(said_at_start()) {
        cmd.stderr(f);
    }
    cmd
}

fn said_at_start() -> PathBuf {
    home().join("start.txt")
}

/// For Ludonimbus's log, why OpenList didn't start: the last lines of
/// [`said_at_start`] and the last fatal one of OpenList's own log, which it
/// has once it read its settings. No more of that log: it can hold sign-ins.
fn last_words() -> String {
    let read = |p: PathBuf| String::from_utf8_lossy(&std::fs::read(p).unwrap_or_default()).into_owned();
    let (start, own) = (read(said_at_start()), read(data_dir().join("log").join("log.log")));
    let mut lines: Vec<&str> = start.lines().rev().filter(|l| !l.trim().is_empty()).take(3).collect();
    lines.reverse();
    lines.extend(own.lines().rev().find(|l| l.contains("level=fatal")));
    if lines.is_empty() {
        return "it said nothing".into();
    }
    lines.join(" | ").chars().take(1000).collect()
}

/// Write OpenList's config.json.
fn configure(port: u16) -> Result<()> {
    let path = data_dir().join("config.json");
    if !path.exists() {
        std::fs::create_dir_all(data_dir())?;
        // Any command creates the default config.json and database.
        let ended = openlist("admin").status();
        if !path.exists() {
            crate::logger::log("openlist", format!("no configuration file ({ended:?}): {}", last_words()));
            bail!(tr!("OpenList 没有生成配置文件", "OpenList didn't create its configuration file"));
        }
    }
    let mut cfg: Value = serde_json::from_slice(&std::fs::read(&path)?)?;
    settings(&mut cfg, port);
    util::atomic_write(&path, &serde_json::to_vec_pretty(&cfg)?)
}

/// What Ludonimbus decides in OpenList's settings: it is only reachable from
/// this PC, on `port`, and keeps everything in [`DATA`]. Up to 1.1.1 the
/// paths there were whole ones, wrong for OpenList once DroidDeck was updated
/// to 0.8, or once the folder moved.
fn settings(cfg: &mut Value, port: u16) {
    // Without "force", environment variables would override the file.
    cfg["force"] = json!(true);
    cfg["scheme"]["address"] = json!("127.0.0.1");
    cfg["scheme"]["http_port"] = json!(port);
    cfg["scheme"]["https_port"] = json!(-1);
    cfg["temp_dir"] = json!(format!("{DATA}/temp"));
    cfg["bleve_dir"] = json!(format!("{DATA}/bleve"));
    cfg["database"]["db_file"] = json!(format!("{DATA}/data.db"));
    cfg["log"]["name"] = json!(format!("{DATA}/log/log.log"));
}

fn random_secret() -> String {
    format!("{}{}", ulid::Ulid::new(), ulid::Ulid::new()).to_lowercase()
}

pub(crate) fn admin_password() -> Result<String> {
    if let Some(p) = secrets::load(&key("admin"))? {
        return Ok(p);
    }
    let p = random_secret();
    secrets::store(&key("admin"), &p)?;
    Ok(p)
}

pub struct Running {
    pub port: u16,
    /// This call started the server.
    pub started: bool,
}

/// Start OpenList unless it is already running. Errors are "unavailable"
/// (the cloud counts as offline, so a game still starts).
pub fn ensure_running() -> Result<Running> {
    if !installed() {
        bail!(tr!("网盘需要的 OpenList 组件不见了，请在设置里重新连接", "The OpenList component this cloud needs is missing. Reconnect it in Settings"));
    }
    let st = load_state();
    if st.port != 0 && ping(st.port) {
        return Ok(Running { port: st.port, started: false });
    }
    let _lock = FileLock::acquire(&home().join("start.lock"), Duration::from_secs(40))?;
    let mut st = load_state();
    if st.port != 0 && ping(st.port) {
        return Ok(Running { port: st.port, started: false });
    }
    let port = free_port(st.port)?;
    configure(port)?;
    let mut cmd = openlist("server");
    // Since 4.2 the admin user is only created on the first start, and only
    // with this variable set (otherwise OpenList waits for its web setup page).
    if !st.admin_created {
        cmd.env("OPENLIST_ADMIN_PASSWORD", admin_password()?);
    }
    let mut child = cmd.spawn().map_err(|e| anyhow!(Unavailable(tr!("无法启动 OpenList：{e}", "Couldn't start OpenList: {e}"))))?;
    let pid = child.id();
    crate::process::not_the_games(pid);
    // Noted before it answers: when this program ends meanwhile (the big
    // screen opened and closed at once), OpenList doesn't stay behind.
    (st.port, st.pid) = (port, Some(pid));
    save_state(&st).inspect_err(|_| drop(child.kill()))?;
    STARTED_HERE.store(true, Ordering::SeqCst);
    let started = Instant::now();
    while !ping(port) {
        let ended = child.try_wait().ok().flatten();
        if ended.is_some() || started.elapsed() > Duration::from_secs(25) {
            if ended.is_none() {
                kill(pid);
            }
            crate::logger::log("openlist", format!("didn't start ({ended:?}): {}", last_words()));
            return Err(anyhow!(Unavailable(if cfg!(windows) {
                tr!("OpenList 没有启动成功（可能被杀毒软件拦截了）", "OpenList didn't start (antivirus software may have blocked it)")
            } else {
                tr!("OpenList 没有启动成功", "OpenList didn't start")
            })));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    st.admin_created = true;
    save_state(&st)?;
    crate::logger::log("openlist", format!("started on port {port} (pid {pid})"));
    Ok(Running { port, started: true })
}

/// End OpenList. `pid` can be another program's by now: it is still noted
/// when OpenList was ended from outside (the PC was turned off, DroidDeck
/// ended its session).
fn kill(pid: u32) {
    let mut cmd = if cfg!(windows) {
        let mut c = Command::new("taskkill");
        c.args(["/F", "/FI", &format!("PID eq {pid}"), "/FI", "IMAGENAME eq openlist.exe"]);
        c
    } else {
        // `…/openlist/v4.2.10/openlist`: ours, not one the user runs.
        let ours = std::fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|c| String::from_utf8_lossy(&c).contains("/openlist/v"));
        if !ours {
            return;
        }
        let mut c = Command::new("kill");
        c.arg(pid.to_string());
        c
    };
    hidden(&mut cmd);
    let _ = cmd.status();
}

/// Stop the OpenList server Ludonimbus started (if it is still running).
pub fn stop() {
    let mut st = load_state();
    if let Some(pid) = st.pid.take() {
        kill(pid);
        let _ = save_state(&st);
    }
}

/// For what Steam starts (the launch wrapper, the big screen) when it ends:
/// stop OpenList if this process started it. On Windows not while the
/// desktop app runs, which stops it when it exits. On Linux always: Steam
/// shows a game as running until everything it started has ended, and whoever
/// else uses OpenList starts it again.
pub fn release_if_started_here() {
    if !STARTED_HERE.load(Ordering::SeqCst) {
        return;
    }
    if cfg!(windows) && crate::localapi::live_owner().is_some_and(|app| app != std::process::id()) {
        return;
    }
    stop();
}

/// Stop OpenList and delete its data (with the Quark sign-in) and passwords.
/// The program stays, so connecting again doesn't download it again.
pub fn forget() {
    stop();
    // Give the killed process a moment to release its database.
    std::thread::sleep(Duration::from_millis(500));
    let _ = std::fs::remove_dir_all(data_dir());
    let _ = std::fs::remove_file(said_at_start());
    let _ = std::fs::remove_file(state_path());
    let _ = secrets::clear(&key("admin"));
    let _ = secrets::clear(&key("webdav"));
}

// ---------------------------------------------------------------------------
// API

/// OpenList's HTTP API, signed in as admin.
pub struct Api {
    base: String,
    agent: ureq::Agent,
    token: String,
}

/// An answer from OpenList that is not a success. It reads as before; the
/// code is kept for [`is_session_expired`].
#[derive(Debug)]
struct Refused {
    code: i64,
    text: String,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.text)
    }
}
impl std::error::Error for Refused {}

/// OpenList answers HTTP 200 with `{ code, message, data }`.
fn unwrap_reply(v: Value, what: &str) -> Result<Value> {
    if v["code"].as_i64() == Some(200) {
        return Ok(v["data"].clone());
    }
    Err(anyhow!(Refused { code: v["code"].as_i64().unwrap_or(0), text: format!("OpenList {what}: {}", v["message"].as_str().unwrap_or("?")) }))
}

/// Whether OpenList turned a call down because its own sign-in (the admin
/// token, which lasts 48 hours) is no longer valid. Code 401 is only ever
/// OpenList's own session; a Quark sign-in that stopped working comes back
/// with another code (see [`is_login_error`]).
pub fn is_session_expired(e: &anyhow::Error) -> bool {
    e.chain().any(|c| c.downcast_ref::<Refused>().is_some_and(|r| r.code == 401))
}

impl Api {
    pub fn login(port: u16) -> Result<Api> {
        Api::login_as(port, &admin_password()?)
    }

    /// Sign in with a known admin password (see [`crate::cloud::quark`]).
    pub fn login_as(port: u16, password: &str) -> Result<Api> {
        let agent = crate::web::builder().timeout_connect(Duration::from_secs(5)).timeout_read(Duration::from_secs(60)).build();
        let base = format!("http://127.0.0.1:{port}");
        let v: Value = agent
            .post(&format!("{base}/api/auth/login"))
            .send_json(json!({ "username": "admin", "password": password }))
            .map_err(|e| anyhow!(Unavailable(format!("OpenList: {e}"))))?
            .into_json()?;
        let token = unwrap_reply(v, "login")?["token"].as_str().ok_or_else(|| anyhow!("OpenList login: no token"))?.to_string();
        Ok(Api { base, agent, token })
    }

    fn call(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value> {
        let req = self.agent.request(method, &format!("{}{path}", self.base)).set("Authorization", &self.token);
        let res = match body {
            Some(b) => req.send_json(b),
            None => req.call(),
        };
        let v: Value = res.map_err(|e| anyhow!(Unavailable(format!("OpenList {path}: {e}"))))?.into_json()?;
        unwrap_reply(v, path)
    }

    /// Any `/api/fs/…` call (`list`, `get`, `copy`, `remove`…) on the whole
    /// mounted drive, for checks and game backups that use files already in
    /// the drive (docs/archive/plan-game-backup.md, section 10).
    pub fn fs(&self, op: &str, body: Value) -> Result<Value> {
        self.call("POST", &format!("/api/fs/{op}"), Some(body))
    }

    /// Upload a small file to `path` through OpenList's own API.
    pub fn put_file(&self, path: &str, data: &[u8]) -> Result<()> {
        self.put(path, data.len() as u64, data)
    }

    /// Upload `len` bytes to `path` through OpenList's own API, replacing
    /// what is there and making the folders above it. OpenList answers once
    /// the drive has it all, hence the long wait.
    pub fn put(&self, path: &str, len: u64, data: impl Read) -> Result<()> {
        let encoded = percent_encoding::utf8_percent_encode(path, percent_encoding::NON_ALPHANUMERIC).to_string();
        let wait = Duration::from_secs(300);
        let v: Value = crate::web::builder()
            .timeout_connect(Duration::from_secs(5))
            .timeout_read(wait)
            .timeout_write(wait)
            .build()
            .put(&format!("{}/api/fs/put", self.base))
            .set("Authorization", &self.token)
            .set("File-Path", &encoded)
            .set("Content-Type", "application/octet-stream")
            .set("Content-Length", &len.to_string())
            .send(data)
            .map_err(|e| anyhow!(Unavailable(format!("OpenList /api/fs/put: {e}"))))?
            .into_json()?;
        unwrap_reply(v, "/api/fs/put").map(|_| ())
    }

    /// The storage mounted at `mount`, if any.
    pub fn storage(&self, mount: &str) -> Result<Option<Value>> {
        let list = self.call("GET", "/api/admin/storage/list", None)?;
        Ok(list["content"].as_array().and_then(|a| a.iter().find(|s| s["mount_path"].as_str() == Some(mount)).cloned()))
    }

    /// Create or update the storage at `mount` and wait until it works.
    /// Returns OpenList's status text when it doesn't.
    pub fn put_storage(&self, mount: &str, driver: &str, addition: Value) -> Result<()> {
        let mut body = self.storage(mount)?.unwrap_or_else(|| {
            json!({
                "mount_path": mount, "order": 0, "remark": "Ludonimbus",
                "web_proxy": true, "webdav_policy": "native_proxy", "down_proxy_url": "",
            })
        });
        let update = body.get("id").is_some();
        body["driver"] = json!(driver);
        body["addition"] = json!(addition.to_string());
        body["cache_expiration"] = json!(CACHE_MINUTES);
        body["disabled"] = json!(false);
        let path = if update { "/api/admin/storage/update" } else { "/api/admin/storage/create" };
        self.call("POST", path, Some(body))?;
        let status = self.storage(mount)?.and_then(|s| s["status"].as_str().map(str::to_string)).unwrap_or_default();
        if status != "work" {
            bail!("{status}");
        }
        Ok(())
    }

    pub fn mkdir(&self, path: &str) -> Result<()> {
        match self.call("POST", "/api/fs/mkdir", Some(json!({ "path": path }))) {
            Err(e) if format!("{e}").to_lowercase().contains("exist") => Ok(()),
            other => other.map(|_| ()),
        }
    }

    /// Delete a file or folder (by its full OpenList path).
    pub fn remove_path(&self, path: &str) -> Result<()> {
        let (dir, name) = path.trim_end_matches('/').rsplit_once('/').unwrap_or(("/", path));
        let dir = if dir.is_empty() { "/" } else { dir };
        self.call("POST", "/api/fs/remove", Some(json!({ "dir": dir, "names": [name] }))).map(|_| ())
    }

    /// List `path` straight from the drive (and refresh OpenList's cache).
    pub fn refresh(&self, path: &str) -> Result<()> {
        self.call("POST", "/api/fs/list", Some(json!({ "path": path, "password": "", "page": 1, "per_page": 1, "refresh": true }))).map(|_| ())
    }

    /// Create (or reset) the WebDAV-only user limited to `base_path`, with a
    /// new random password kept in the Credential Manager.
    pub fn ensure_webdav_user(&self, base_path: &str) -> Result<()> {
        let password = random_secret();
        let users = self.call("GET", "/api/admin/user/list", None)?;
        let existing = users["content"].as_array().and_then(|a| a.iter().find(|u| u["username"].as_str() == Some(WEBDAV_USER)).cloned());
        let mut body = existing.clone().unwrap_or_else(|| json!({ "username": WEBDAV_USER, "role": 0 }));
        body["password"] = json!(password);
        body["base_path"] = json!(base_path);
        body["permission"] = json!(WEBDAV_PERMISSIONS);
        body["disabled"] = json!(false);
        let path = if existing.is_some() { "/api/admin/user/update" } else { "/api/admin/user/create" };
        self.call("POST", path, Some(body))?;
        secrets::store(&key("webdav"), &password)
    }
}

/// The WebDAV user's password.
pub fn webdav_password() -> Result<String> {
    secrets::load(&key("webdav"))?
        .ok_or_else(|| anyhow!(tr!("找不到网盘的连接信息，请在设置里重新连接", "The cloud's connection details are missing. Reconnect it in Settings")))
}

pub const fn webdav_user() -> &'static str {
    WEBDAV_USER
}

/// True for OpenList errors that mean the drive's sign-in no longer works
/// (Quark's cookie, Baidu's tokens).
pub fn is_login_error(e: &str) -> bool {
    let e = e.to_lowercase();
    // A number of its own: the errors of uploads name the file, and the ids
    // in file names hold any digits.
    e.split(|c: char| !c.is_ascii_alphanumeric()).any(|word| word == "401")
        || ["require login", "not login", "login first", "guest", "cookie", "refresh token", "refresh_token", "invalid_grant", "expired token"]
            .iter()
            .any(|k| e.contains(k))
}

/// Baidu's error number in an error of OpenList's BaiduNetdisk driver:
/// `req: [https://pan.baidu.com/…] ,errno: 31034, refer to …`.
pub fn baidu_errno(e: &str) -> Option<i64> {
    let rest = e.split_once("errno:")?.1.trim_start();
    let end = rest.char_indices().find(|&(i, c)| !(c.is_ascii_digit() || (i == 0 && c == '-'))).map_or(rest.len(), |(i, _)| i);
    rest[..end].parse().ok()
}

/// Mount Quark with the cookie of a signed-in browser, create `folder` and
/// the WebDAV user limited to it.
pub fn connect_quark(cookie: &str, folder: &str) -> Result<()> {
    let run = ensure_running()?;
    let api = Api::login(run.port)?;
    let addition = json!({
        "cookie": cookie, "root_folder_id": "0", "order_by": "none", "order_direction": "asc",
        "use_transcoding_address": false, "only_list_video_file": false,
    });
    api.put_storage(QUARK_MOUNT, "Quark", addition)
        .map_err(|e| anyhow!(tr!("OpenList 无法用这个登录信息访问夸克网盘：{e}", "OpenList couldn't open Quark with this sign-in: {e}")))?;
    let base = format!("{QUARK_MOUNT}/{}", folder.trim_matches('/'));
    api.mkdir(&base)?;
    api.ensure_webdav_user(&base)
}

/// What OpenList's BaiduNetdisk driver gets: the refresh token, renewed
/// through OpenList's token service ("online API"), official downloads.
/// Every field is given: OpenList fills in its defaults only in its own
/// web page, not for storages made through its API.
pub fn baidu_addition(refresh_token: &str) -> Value {
    json!({
        "root_folder_path": "/", "order_by": "name", "order_direction": "asc", "download_api": "official",
        "use_online_api": true, "api_url_address": TOKEN_RENEW, "client_id": "", "client_secret": "",
        "custom_crack_ua": "netdisk", "refresh_token": refresh_token, "upload_thread": "3", "upload_timeout": 60,
        "upload_api": "https://d.pcs.baidu.com", "use_dynamic_upload_api": true, "custom_upload_part_size": 0,
        "low_bandwith_upload_mode": false, "only_list_video_file": false,
    })
}

/// The refresh token in the address the token page ends on after signing
/// in to Baidu: `https://api.oplist.org/#<base64 of JSON>` with
/// `refresh_token` in it. `None` for any other address.
pub fn baidu_token_from(url: &str) -> Option<String> {
    use base64::Engine;
    let rest = url.strip_prefix(TOKEN_PAGE)?;
    let fragment = rest.strip_prefix('#')?;
    let fragment = urlencoding_decode(fragment);
    let bytes = base64::engine::general_purpose::STANDARD.decode(fragment.trim()).ok()?;
    let v: Value = serde_json::from_slice(&bytes).ok()?;
    v["refresh_token"].as_str().map(str::trim).filter(|t| !t.is_empty()).map(str::to_string)
}

/// `%2B`-style escapes undone (a browser may escape `+`, `/` or `=` in an
/// address's fragment).
fn urlencoding_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Some(v) = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Mount Baidu Netdisk with the refresh token of OpenList's token page,
/// create `folder` and the WebDAV user limited to it.
pub fn connect_baidu(refresh_token: &str, folder: &str) -> Result<()> {
    let run = ensure_running()?;
    let api = Api::login(run.port)?;
    api.put_storage(BAIDU_MOUNT, "BaiduNetdisk", baidu_addition(refresh_token))
        .map_err(|e| anyhow!(tr!("OpenList 无法用这个登录信息访问百度网盘：{e}", "OpenList couldn't open Baidu Netdisk with this sign-in: {e}")))?;
    let base = format!("{BAIDU_MOUNT}/{}", folder.trim_matches('/'));
    api.mkdir(&base)?;
    api.ensure_webdav_user(&base)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webdav_permissions_match_openlist_bits() {
        assert_eq!(WEBDAV_PERMISSIONS, 952);
    }

    /// DroidDeck: OpenList only finds what is below the folder it starts in.
    #[test]
    fn everything_openlist_keeps_is_below_the_folder_it_starts_in() {
        // As 1.1.1 had OpenList write it.
        let at = "/root/.config/Ludonimbus/openlist/data";
        let mut cfg = json!({
            "force": true, "jwt_secret": "keep me", "temp_dir": format!("{at}/temp"), "bleve_dir": format!("{at}/bleve"), "dist_dir": "",
            "database": { "type": "sqlite3", "table_prefix": "x_", "db_file": format!("{at}/data.db") },
            "log": { "enable": true, "name": format!("{at}/log/log.log"), "max_size": 50 },
            "scheme": { "address": "127.0.0.1", "http_port": 5244, "https_port": -1, "cert_file": "" },
        });
        settings(&mut cfg, 41234);
        assert!(!cfg.to_string().contains("/root"), "{cfg}");
        assert_eq!(cfg["database"]["db_file"], "data/data.db");
        assert_eq!(cfg["scheme"]["http_port"], 41234);
        assert_eq!((&cfg["jwt_secret"], &cfg["database"]["table_prefix"], &cfg["log"]["max_size"]), (&json!("keep me"), &json!("x_"), &json!(50)));
        let again = cfg.clone();
        settings(&mut cfg, 41234);
        assert_eq!(cfg, again);
    }

    #[cfg(unix)]
    #[test]
    fn only_openlist_is_ended() {
        let start = |named: &str| Command::new("sh").args(["-c", "sleep 30; :", named]).spawn().unwrap();
        let (mut other, mut ours) = (start("/usr/bin/openlist"), start("/home/u/.config/Ludonimbus/openlist/v4.2.10/openlist"));
        // Until the shell runs, the process still has the arguments of this one.
        std::thread::sleep(Duration::from_millis(300));
        kill(other.id());
        kill(ours.id());
        for _ in 0..50 {
            if ours.try_wait().unwrap().is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(ours.try_wait().unwrap().is_some());
        assert!(other.try_wait().unwrap().is_none(), "a program that has the number by now");
        other.kill().unwrap();
        other.wait().unwrap();
    }

    #[test]
    fn login_errors() {
        assert!(is_login_error("failed to list objs: require login [guest]"));
        assert!(!is_login_error("object not found"));
        assert!(is_login_error("request failed: 401 Unauthorized"));
        assert!(!is_login_error("failed to make dir [/Ludonimbus/games/01M84010ZK]: errno: 31034"));
    }

    #[test]
    fn baidu_error_numbers() {
        let told =
            |n: &str| format!("OpenList /api/fs/put: req: [https://pan.baidu.com/rest/2.0/xpan/file] ,errno: {n}, refer to https://pan.baidu.com/union/doc/");
        assert_eq!(baidu_errno(&told("31034")), Some(31034));
        assert_eq!(baidu_errno(&told("-10")), Some(-10));
        assert_eq!(baidu_errno("errno:2"), Some(2));
        assert_eq!(baidu_errno("errno: ?"), None);
        assert_eq!(baidu_errno("object not found"), None);
    }

    #[test]
    fn an_expired_openlist_session_is_told_apart() {
        let expired = unwrap_reply(json!({ "code": 401, "message": "token is expired", "data": null }), "/api/fs/list").unwrap_err();
        assert!(is_session_expired(&expired));
        assert!(is_session_expired(&expired.context("refresh")));
        // It reads as before, and not like a Quark sign-in that stopped working.
        let text = format!("{:#}", unwrap_reply(json!({ "code": 401, "message": "token is expired" }), "/api/fs/list").unwrap_err());
        assert_eq!(text, "OpenList /api/fs/list: token is expired");
        assert!(!is_login_error(&text));

        let quark = unwrap_reply(json!({ "code": 500, "message": "failed to list objs: require login [guest]" }), "/api/fs/list").unwrap_err();
        assert!(!is_session_expired(&quark));
        assert!(is_login_error(&format!("{quark:#}")));
        assert!(!is_session_expired(&anyhow!("token is expired")));
        assert_eq!(unwrap_reply(json!({ "code": 200, "data": { "a": 1 } }), "x").unwrap(), json!({ "a": 1 }));
    }
}

#[cfg(test)]
mod baidu_tests {
    use super::*;
    use base64::Engine;

    #[test]
    fn the_token_page_hands_back_the_refresh_token() {
        let json = r#"{"access_token":"a.b","refresh_token":"122.abc+/=","driver_txt":"baiduyun_go"}"#;
        let b64 = base64::engine::general_purpose::STANDARD.encode(json);
        assert_eq!(baidu_token_from(&format!("{TOKEN_PAGE}#{b64}")).as_deref(), Some("122.abc+/="));
        let escaped = b64.replace('+', "%2B").replace('/', "%2F").replace('=', "%3D");
        assert_eq!(baidu_token_from(&format!("{TOKEN_PAGE}#{escaped}")).as_deref(), Some("122.abc+/="), "escaped by the browser");
        assert_eq!(baidu_token_from(TOKEN_PAGE), None, "the start page");
        assert_eq!(baidu_token_from("https://openapi.baidu.com/oauth/2.0/authorize#x"), None);
        let failed = base64::engine::general_purpose::STANDARD.encode(r#"{"message_err":"denied"}"#);
        assert_eq!(baidu_token_from(&format!("{TOKEN_PAGE}#{failed}")), None);
    }

    #[test]
    fn the_baidu_storage_renews_through_the_online_api() {
        let a = baidu_addition("rt");
        assert_eq!(a["refresh_token"], "rt");
        assert_eq!(a["use_online_api"], true);
        assert_eq!(a["api_url_address"], TOKEN_RENEW);
        assert_eq!(a["download_api"], "official");
        assert!(is_login_error("failed to refresh token: invalid_grant"));
    }
}
