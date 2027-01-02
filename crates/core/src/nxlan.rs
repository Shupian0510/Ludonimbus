//! The Switch client's connection to this PC over the local network
//! (docs/archive/plan-platforms.md §4.3, S1; protocol in docs/nx-protocol.md).
//!
//! The Switch homebrew (`Ludonimbus-NX`) only reads and writes its saves;
//! this PC does the rest with the cloud it already uses: version history,
//! conflicts, the save library. Each paired Switch is one more device.
//!
//! Protocol 3 (docs/archive/plan-positioning.md, P4 and S5): the Switch backs up
//! with one press and never has anything written onto it unless its user
//! picks a save. Each Switch user's saves of a game are a save line of the
//! game's card, one per player: users of the same nickname on several
//! Switches share theirs, a user the owner separates keeps its own
//! ([`user_line`]). Those lines are apart from the line the PC's emulators
//! follow (same title, same files, `nxsave-<title id>` / `nxdevice-<title
//! id>`); the Switch can take that one's saves, and another platform's
//! through the game's cross-platform rule. A Switch of protocol 2 still
//! syncs the line this PC's game of the title follows.
//!
//! - Off unless the user turns it on (`AppConfig::nx_lan`).
//! - HTTPS with a self-signed certificate; the Switch keeps its
//!   fingerprint from pairing and trusts nothing else.
//! - Pairing: this PC shows a 6-digit code for 5 minutes (5 tries), the
//!   Switch sends it and gets a device token (only its hash is kept here).
//! - Discovery: a UDP broadcast `LUDONIMBUS_DISCOVER` on port 47717 is
//!   answered with this PC's name, port and fingerprint.

use crate::cloud::client::line_key;
use crate::cloud::{retention, Cloud, CloudGame, DeviceInfo};
use crate::config::AppConfig;
use crate::lockfile::FileLock;
use crate::snapshot::{self, SnapshotMeta, SnapshotSummary, Trigger};
use crate::{config, paths, savelib, switch, sync, util};
use anyhow::{anyhow, bail, Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

pub const PORT: u16 = 47716;
pub const DISCOVERY_PORT: u16 = 47717;
/// Version of docs/nx-protocol.md this PC speaks.
pub const PROTOCOL: u32 = 4;
const DISCOVER: &[u8] = b"LUDONIMBUS_DISCOVER";
/// Largest upload accepted (a zip of one game's saves).
const MAX_UPLOAD: usize = 512 * 1024 * 1024;
/// Largest body of the Switch's other requests (a status report of a few
/// hundred games is tens of kilobytes).
const MAX_BODY: usize = 1024 * 1024;
/// Largest body sent without a token: anyone on the network can send one.
const MAX_OPEN_BODY: usize = 16 * 1024;
/// Largest request line and headers.
const MAX_HEAD: usize = 16 * 1024;
/// Connections served at once. The Switch makes one request at a time, so
/// this only stops other hosts from tying up threads and memory.
const MAX_CONNECTIONS: usize = 16;
/// Connections served at once from one address.
const MAX_PER_HOST: usize = 4;

fn dir() -> std::path::PathBuf {
    paths::data_dir().join("nx")
}

// ---------------------------------------------------------------------------
// Paired Switches

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Paired {
    /// The Switch's own device id (kept on its SD card).
    pub id: String,
    /// What it is called: the name it sent when pairing, until the owner
    /// renames it on the PC. Its versions and its device in the cloud say it.
    pub name: String,
    /// SHA-256 of its token.
    pub token_hash: String,
    pub paired_at: DateTime<Utc>,
    #[serde(default)]
    pub last_seen: Option<DateTime<Utc>>,
    /// Its user accounts as it last reported them (protocol 3), with what
    /// the owner chose for each on the PC.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub users: Vec<SwitchUser>,
    /// It reaches the cloud itself while this PC isn't on the network
    /// (protocol 4, docs/archive/plan-switch-direct.md): the owner turned it on here.
    #[serde(default)]
    pub direct: bool,
    /// The titles of the saves it last reported: what [`crate::consoles`]
    /// exports for it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub titles: Vec<String>,
}

/// A user account on a paired Switch, and how its saves are kept.
///
/// Users with the same nickname on several Switches are one player: their
/// saves of a game are one save line, so each Switch sees the other's newer
/// progress (docs/archive/plan-v2.md, section 7: the same version on several
/// devices). A user the owner separates keeps a line of its own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwitchUser {
    /// The account's id on the Switch (32 hex digits).
    pub uid: String,
    pub nickname: String,
    /// Its saves are backed up (the owner can leave a user out).
    #[serde(default = "yes")]
    pub sync: bool,
    /// Kept apart from users of the same nickname on other Switches.
    #[serde(default)]
    pub separate: bool,
    /// When this PC first heard of it. The first user to sync is the one
    /// whose saves are compared with the PC's version of each game.
    pub first_seen: DateTime<Utc>,
}

fn yes() -> bool {
    true
}

/// Four to six characters of a hash, for line ids that follow from what
/// they are for (as [`crate::cloud::own_line_id`]).
fn short_hash(what: &str, len: usize) -> String {
    const LETTERS: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";
    let hash = blake3::hash(what.as_bytes());
    let b = hash.as_bytes();
    let n = u64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
    (0..len).map(|i| LETTERS[((n >> (i * 5)) & 31) as usize] as char).collect()
}

/// Which player a nickname is: the same letters, whatever the case and
/// the spaces around them.
fn player_of(nickname: &str) -> String {
    nickname.trim().to_lowercase()
}

/// The save line a Switch user's saves are on, in every game's card: its id
/// (`switch-` and six characters that follow from the player, or from the
/// Switch and the user when separated) and the name it gets.
pub fn user_line(d: &Paired, u: &SwitchUser) -> (String, String) {
    let player = player_of(&u.nickname);
    if u.separate || player.is_empty() {
        (format!("switch-{}", short_hash(&format!("{}\0{}", d.id, u.uid), 6)), format!("Switch · {} · {}", u.nickname.trim(), d.name))
    } else {
        (format!("switch-{}", short_hash(&player, 6)), format!("Switch · {}", u.nickname.trim()))
    }
}

/// The player whose saves are compared with the PC's version of each game:
/// the user that first synced through this PC, of those that sync and
/// aren't separated.
fn main_player(list: &[Paired]) -> Option<String> {
    list.iter()
        .flat_map(|d| d.users.iter())
        .filter(|u| u.sync && !u.separate && !player_of(&u.nickname).is_empty())
        .min_by_key(|u| u.first_seen)
        .map(|u| player_of(&u.nickname))
}

/// Rename a paired Switch (Settings → Switch).
pub fn rename_device(id: &str, name: &str) -> Result<()> {
    let name: String = name.trim().chars().take(40).collect();
    if name.is_empty() {
        bail!("empty name");
    }
    let found = update_devices(|list| list.iter_mut().find(|d| d.id == id).map(|d| d.name = name).is_some())?;
    if !found {
        bail!("no such Switch");
    }
    // Its device in the cloud gets the new name with its next request.
    HUB.lock().unwrap_or_else(|e| e.into_inner()).device_put.remove(id);
    Ok(())
}

/// What the owner chose on the PC for one user of a paired Switch: whether
/// its saves are backed up, and whether it keeps them apart from users of
/// the same nickname on other Switches.
pub fn set_user(id: &str, uid: &str, sync: bool, separate: bool) -> Result<()> {
    let found = update_devices(|list| {
        list.iter_mut().find(|d| d.id == id).and_then(|d| d.users.iter_mut().find(|u| u.uid == uid)).map(|u| (u.sync, u.separate) = (sync, separate)).is_some()
    })?;
    if !found {
        bail!("no such user");
    }
    Ok(())
}

/// The users a Switch reports: new ones are added (backed up, not
/// separated), nicknames follow the Switch, users it no longer has go.
/// Written only when something changed.
fn note_users(d: &Paired, reported: &[(String, String)]) -> Result<Paired> {
    let now = Utc::now();
    let merged = |old: &[SwitchUser]| -> Vec<SwitchUser> {
        reported
            .iter()
            .map(|(uid, nickname)| match old.iter().find(|u| &u.uid == uid) {
                Some(u) => SwitchUser { nickname: nickname.clone(), ..u.clone() },
                None => SwitchUser { uid: uid.clone(), nickname: nickname.clone(), sync: true, separate: false, first_seen: now },
            })
            .collect()
    };
    if merged(&d.users) == d.users {
        return Ok(d.clone());
    }
    update_devices(|list| {
        let d = list.iter_mut().find(|x| x.id == d.id)?;
        d.users = merged(&d.users);
        Some(d.clone())
    })?
    .ok_or_else(|| anyhow!("unknown device"))
}

fn devices_file() -> std::path::PathBuf {
    dir().join("devices.json")
}

pub fn devices() -> Vec<Paired> {
    std::fs::read(devices_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Requests are served several at a time, and the app forgets a Switch
/// while the background service may be the one serving it: the list is
/// read and written again under both locks, so no change is lost and no
/// two writes meet.
static DEVICES: Mutex<()> = Mutex::new(());

fn update_devices<T>(f: impl FnOnce(&mut Vec<Paired>) -> T) -> Result<T> {
    let _here = DEVICES.lock().unwrap_or_else(|e| e.into_inner());
    let _everywhere = FileLock::acquire(&dir().join("devices.lock"), Duration::from_secs(10))?;
    let mut list = devices();
    let out = f(&mut list);
    util::atomic_write(&devices_file(), &serde_json::to_vec_pretty(&list)?)?;
    Ok(out)
}

/// Forget a paired Switch: its token stops working, and the Switch deletes
/// the cloud's sign-in it was given when it next asks this PC (401).
pub fn remove_device(id: &str) -> Result<()> {
    google_forget(id);
    update_devices(|list| list.retain(|d| d.id != id))
}

/// Let a paired Switch reach the cloud itself, or stop it (protocol 4).
/// Turned off, the Switch deletes what it was given when it next asks this
/// PC (403). Until then a Google Drive sign-in stays valid ([`google_forget`]),
/// as does a WebDAV password or S3 key until the owner changes it.
pub fn set_direct(id: &str, on: bool) -> Result<()> {
    if !on {
        google_forget(id);
    }
    update_devices(|list| list.iter_mut().find(|d| d.id == id).map(|d| d.direct = on))?.ok_or_else(|| anyhow!("unknown device"))
}

/// The titles a Switch reported (16 hex digits each), kept for the export
/// of its outbox; written only when they changed.
fn note_titles(d: &Paired, titles: &[String]) -> Result<()> {
    let mut sorted: Vec<String> = titles.iter().filter(|t| title_of(t).is_ok()).map(|t| t.to_uppercase()).collect();
    sorted.sort();
    sorted.dedup();
    sorted.truncate(1000);
    if sorted == d.titles {
        return Ok(());
    }
    update_devices(|list| {
        if let Some(x) = list.iter_mut().find(|x| x.id == d.id) {
            x.titles = sorted;
        }
    })
}

/// Add titles a Switch backed up through its inbox to the ones it reported,
/// so its outbox has them before it next reports over the network.
pub(crate) fn add_titles(id: &str, more: &[String]) -> Result<()> {
    let Some(d) = devices().into_iter().find(|d| d.id == id) else { return Ok(()) };
    let mut all = d.titles.clone();
    all.extend(more.iter().cloned());
    note_titles(&d, &all)
}

fn google_key(id: &str) -> String {
    format!("nx-google-{id}")
}

/// Sign in to Google Drive for this Switch: the same app as this PC's, its
/// own refresh token (`drive.file`: only Ludonimbus's files), which the
/// Switch gets with the cloud's settings.
pub fn google_authorize(id: &str) -> Result<()> {
    let cfg = config::load()?;
    let config::CloudConfig::GoogleDrive { client_id, client_secret, .. } = &cfg.cloud else {
        bail!(crate::tr!("现在的云盘不是 Google Drive", "The cloud isn't Google Drive"))
    };
    // A cloud connected with a code on the big screen has no browser sign-in to give a Switch.
    if crate::cloud::oauth::GoogleClient::is_tv(client_id) {
        bail!(crate::tr!(
            "这台设备是用登录码连接 Google Drive 的：先在设置里用浏览器重新连接 Google Drive，再给 Switch 登录",
            "This device connected Google Drive with a code: connect Google Drive again with the browser in Settings, then sign the Switch in"
        ));
    }
    let client = crate::cloud::oauth::GoogleClient::resolve(client_id, client_secret)
        .ok_or_else(|| anyhow!(crate::tr!("Google Drive 缺少 OAuth Client ID", "Google Drive has no OAuth Client ID")))?;
    let got = crate::cloud::oauth::authorize(&client, Duration::from_secs(300))?;
    crate::cloud::secrets::store(&google_key(id), &got.refresh_token)
}

/// Forget the Google Drive sign-in made for this Switch, if any. It is not
/// revoked with Google: revoking one sign-in takes back what the account
/// granted the whole Google Cloud project, which signs out every device of
/// the account (the PCs, and the handhelds connected with a code).
/// <https://developers.google.com/identity/protocols/oauth2/native-app#tokenrevoke>
fn google_forget(id: &str) {
    let _ = crate::cloud::secrets::clear(&google_key(id));
}

/// Why a Switch can't reach this cloud itself, if it can't: only WebDAV
/// (Nutstore too), S3 and Google Drive are reachable from a Switch.
pub fn direct_unsupported(cloud: &config::CloudConfig) -> Option<String> {
    use config::CloudConfig as C;
    match cloud {
        C::WebDav { .. } | C::S3 { .. } | C::GoogleDrive { .. } => None,
        C::LocalFolder { .. } => Some(crate::tr!(
            "云盘是这台电脑上的文件夹，Switch 够不着：继续经局域网",
            "The cloud is a folder on this PC, out of the Switch's reach: it keeps using the PC on the network"
        )),
        C::Quark { .. } | C::BaiduOpenList { .. } => Some(crate::tr!(
            "夸克和百度网盘经这台电脑上的 OpenList 连接，Switch 直连不了：继续经局域网",
            "Quark and Baidu Netdisk go through OpenList on this PC, so the Switch can't reach them: it keeps using the PC on the network"
        )),
        C::BaiduPan { .. } => Some(crate::tr!(
            "百度网盘的应用凭据只在这台电脑上，Switch 直连不了：继续经局域网",
            "Baidu Netdisk's app credentials stay on this PC, so the Switch can't reach it: it keeps using the PC on the network"
        )),
        C::None => Some(crate::tr!("还没有连接云盘", "No cloud is connected yet")),
    }
}

/// Whether this Switch has a Google Drive sign-in of its own.
pub fn has_google(id: &str) -> bool {
    crate::cloud::secrets::load(&google_key(id)).is_ok_and(|t| t.is_some())
}

/// What a Switch needs to reach the cloud itself (`GET /nx/v1/cloud`): the
/// cloud's kind and how to sign in, and its folders in it. Only for a
/// Switch the owner let; never for a cloud the Switch can't reach (the PC's
/// OpenList drives, Baidu's own app, a folder on this PC).
fn cloud_settings(cfg: &AppConfig, d: &Paired) -> Result<Resp> {
    if !d.direct {
        return Ok(err(403, "direct cloud access is off for this Switch: turn it on on the PC"));
    }
    let secret = || crate::cloud::secrets::load_for(&cfg.cloud).ok().flatten().unwrap_or_default();
    let mut v = match &cfg.cloud {
        config::CloudConfig::WebDav { url, username, folder } => {
            json!({ "kind": "webdav", "url": url, "username": username, "password": secret(), "folder": folder })
        }
        config::CloudConfig::S3 { endpoint, region, bucket, prefix, access_key_id, path_style } => json!({
            "kind": "s3", "endpoint": endpoint, "region": region, "bucket": bucket, "prefix": prefix,
            "accessKeyId": access_key_id, "secretKey": secret(), "pathStyle": path_style,
        }),
        config::CloudConfig::GoogleDrive { client_id, client_secret, folder, .. } => {
            let Some(token) = crate::cloud::secrets::load(&google_key(&d.id))? else {
                return Ok(err(409, "Google Drive isn't signed in for this Switch yet: do it on the PC"));
            };
            let client = crate::cloud::oauth::GoogleClient::resolve(client_id, client_secret).ok_or_else(|| anyhow!("Google Drive has no OAuth Client ID"))?;
            json!({ "kind": "googleDrive", "clientId": client.id, "clientSecret": client.secret, "refreshToken": token, "folder": folder })
        }
        _ => return Ok(err(409, "this cloud can't be reached from the Switch: it keeps using the PC on the network")),
    };
    v["inbox"] = json!(crate::consoles::inbox_dir(&d.id));
    v["outbox"] = json!(crate::consoles::outbox_index(&d.id));
    v["seen"] = json!(crate::consoles::seen_path(&d.id));
    Ok(ok_json(v))
}

/// A Switch's upload that came through the cloud ([`crate::consoles`]): the
/// same as one over the network (`POST /nx/v1/games/<title>/snapshots`),
/// with the query it was made with.
pub(crate) fn ingest(device: &Paired, title: &str, query: &str, body: &[u8]) -> Resp {
    let path = format!("/nx/v1/games/{title}/snapshots");
    let req = Req { method: "POST", path: &path, query, auth: None, body };
    if body.len() > MAX_UPLOAD {
        return err(413, "too large");
    }
    match route(&req, &["games", title, "snapshots"], device) {
        Ok(r) => r,
        Err(e) => err(500, format!("{e:#}")),
    }
}

/// A Switch user's save line of a game's card.
pub(crate) fn line_for(d: &Paired, card: &str, u: &SwitchUser) -> String {
    key_for(d, card, Some(u))
}

/// One version of a line as the zip a Switch writes from.
pub(crate) fn zip_for_switch(cfg: &AppConfig, key: &str, id: &str, title: u64) -> Result<Vec<u8>> {
    version_for_switch(cfg, key, id, title, "outbox")
}

/// The cloud this PC's Switch connection uses (reused for a while).
pub(crate) fn cloud_of(cfg: &AppConfig) -> Result<Arc<Cloud>> {
    cloud(cfg)
}

/// The card of a Switch title in the cloud, if there is one.
pub(crate) fn card_of(cfg: &AppConfig, title: u64) -> Result<Option<String>> {
    Ok(game_key(cfg, title)?.map(|(k, _)| k))
}

/// The newest version of a line, counting versions this PC hasn't
/// uploaded yet (as an upload over the network sees it).
pub(crate) fn head_of(cfg: &AppConfig, key: &str) -> Result<Option<SnapshotSummary>> {
    let waiting = pending(key);
    let line = cloud(cfg)?.open(key)?;
    let mut all = crate::cloud::client::summaries(&line.view);
    for p in waiting {
        if !all.iter().any(|s| s.id == p.id) {
            all.push(p);
        }
    }
    Ok(sync::mainline_head(&all))
}

fn hash_token(token: &str) -> String {
    hex(&Sha256::digest(token.as_bytes()))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

struct Pairing {
    code: String,
    until: Instant,
    tries: u32,
}

static PAIRING: Mutex<Option<Pairing>> = Mutex::new(None);

/// Start pairing: a 6-digit code the Switch must send within 5 minutes.
pub fn start_pairing() -> (String, DateTime<Utc>) {
    let code = format!("{:06}", rand::random::<u32>() % 1_000_000);
    *PAIRING.lock().unwrap() = Some(Pairing { code: code.clone(), until: Instant::now() + Duration::from_secs(300), tries: 0 });
    (code, Utc::now() + chrono::Duration::seconds(300))
}

pub fn cancel_pairing() {
    *PAIRING.lock().unwrap() = None;
}

/// The code being shown, while pairing.
pub fn pairing_code() -> Option<String> {
    let p = PAIRING.lock().unwrap();
    p.as_ref().filter(|p| Instant::now() < p.until).map(|p| p.code.clone())
}

/// Check a code from a Switch and give it a token.
fn pair(code: &str, id: &str, name: &str) -> Result<String, (u16, String)> {
    let mut slot = PAIRING.lock().unwrap();
    let Some(p) = slot.as_mut().filter(|p| Instant::now() < p.until) else {
        return Err((403, "not pairing: start pairing on the PC".into()));
    };
    if p.code != code.trim() {
        p.tries += 1;
        if p.tries >= 5 {
            *slot = None;
        }
        return Err((403, "wrong code".into()));
    }
    *slot = None;
    drop(slot);
    if id.trim().is_empty() || id.len() > 64 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err((400, "bad device id".into()));
    }
    let mut raw = [0u8; 32];
    rand::RngCore::fill_bytes(&mut rand::thread_rng(), &mut raw);
    let token = hex(&raw);
    let mut paired = Paired {
        id: id.into(),
        name: name.trim().chars().take(40).collect(),
        token_hash: hash_token(&token),
        paired_at: Utc::now(),
        last_seen: None,
        users: Vec::new(),
        direct: false,
        titles: Vec::new(),
    };
    update_devices(|list| {
        // Paired again: the name, users and direct access the owner set stay.
        if let Some(old) = list.iter().find(|d| d.id == id) {
            paired.name = old.name.clone();
            paired.users = old.users.clone();
            paired.direct = old.direct;
            paired.titles = old.titles.clone();
        }
        list.retain(|d| d.id != id);
        list.push(paired);
    })
    .map_err(|e| (500, format!("{e:#}")))?;
    Ok(token)
}

/// When a Switch was last seen is written down at most this often (seconds):
/// the settings show it, and the Switch asks every second or two.
const SEEN_EVERY: i64 = 60;

fn authorize(header: Option<&str>) -> Result<Paired, (u16, String)> {
    let token = header.and_then(|h| h.strip_prefix("Bearer ")).ok_or((401, "missing token".to_string()))?;
    let hash = hash_token(token.trim());
    let mut found = devices().into_iter().find(|d| d.token_hash == hash).ok_or((401, "unknown device".to_string()))?;
    let now = Utc::now();
    if found.last_seen.is_none_or(|t| (now - t).num_seconds() >= SEEN_EVERY) {
        found.last_seen = Some(now);
        let _ = update_devices(|list| {
            if let Some(d) = list.iter_mut().find(|d| d.token_hash == hash) {
                d.last_seen = Some(now);
            }
        });
    }
    Ok(found)
}

// ---------------------------------------------------------------------------
// TLS identity

/// This PC's certificate and key (PEM) and the certificate's SHA-256
/// fingerprint, made once.
pub fn identity() -> Result<(Vec<u8>, Vec<u8>, String)> {
    let (cert_path, key_path) = (dir().join("cert.pem"), dir().join("key.pem"));
    if !cert_path.is_file() || !key_path.is_file() {
        let ck = rcgen::generate_simple_self_signed(vec!["ludonimbus.local".to_string()])?;
        std::fs::create_dir_all(dir())?;
        util::atomic_write(&cert_path, ck.cert.pem().as_bytes())?;
        write_private(&key_path, ck.key_pair.serialize_pem().as_bytes())?;
    }
    let cert = std::fs::read(&cert_path)?;
    let key = std::fs::read(&key_path)?;
    Ok((cert.clone(), key, fingerprint(&cert)?))
}

/// The private key: on Unix the file is made readable by this user only
/// from the start, never readable by others for a moment before a chmod.
#[cfg(unix)]
fn write_private(path: &std::path::Path, bytes: &[u8]) -> Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let tmp = path.with_extension("pem.new");
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(not(unix))]
fn write_private(path: &std::path::Path, bytes: &[u8]) -> Result<()> {
    util::atomic_write(path, bytes)
}

/// SHA-256 of the certificate (DER), as the Switch shows and pins it.
pub fn fingerprint(cert_pem: &[u8]) -> Result<String> {
    let text = std::str::from_utf8(cert_pem)?;
    let b64: String = text.lines().filter(|l| !l.starts_with("-----")).collect();
    use base64::Engine;
    let der = base64::engine::general_purpose::STANDARD.decode(b64)?;
    Ok(hex(&Sha256::digest(der)))
}

// ---------------------------------------------------------------------------
// Requests

/// One request, independent of the transport (tested without TLS).
pub struct Req<'a> {
    pub method: &'a str,
    pub path: &'a str,
    pub query: &'a str,
    pub auth: Option<&'a str>,
    pub body: &'a [u8],
}

pub struct Resp {
    pub status: u16,
    pub content_type: &'static str,
    pub body: Vec<u8>,
}

fn ok_json(v: Value) -> Resp {
    Resp { status: 200, content_type: "application/json", body: v.to_string().into_bytes() }
}

fn err(status: u16, message: impl Into<String>) -> Resp {
    Resp { status, content_type: "application/json", body: json!({ "error": message.into() }).to_string().into_bytes() }
}

fn query_param(query: &str, name: &str) -> Option<String> {
    query
        .split('&')
        .filter_map(|kv| kv.split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| percent_encoding::percent_decode_str(&v.replace('+', " ")).decode_utf8_lossy().into_owned())
}

/// Who may send a request, and how large its body may be, decided from its
/// first line and headers alone, before any of the body is read: `hello`
/// and `pair` are open to anyone on the network and small; everything else
/// needs a paired Switch's token, and only its upload is large.
fn gate(method: &str, path: &str, auth: Option<&str>) -> Result<(Option<Paired>, usize), Resp> {
    let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
    if parts.first() != Some(&"nx") || parts.get(1) != Some(&"v1") {
        return Err(err(404, "not found"));
    }
    match (method, &parts[2..]) {
        ("GET", ["hello"]) | ("POST", ["pair"]) => Ok((None, MAX_OPEN_BODY)),
        (_, rest) => {
            let device = authorize(auth).map_err(|(s, m)| err(s, m))?;
            let upload = method == "POST" && matches!(rest, ["games", _, "snapshots"]);
            Ok((Some(device), if upload { MAX_UPLOAD } else { MAX_BODY }))
        }
    }
}

pub fn handle(req: &Req) -> Resp {
    match gate(req.method, req.path, req.auth) {
        Err(r) => r,
        Ok((_, limit)) if req.body.len() > limit => err(413, "too large"),
        Ok((device, _)) => answer(req, device.as_ref()),
    }
}

/// A request [`gate`] let through, with its body.
fn answer(req: &Req, device: Option<&Paired>) -> Resp {
    let parts: Vec<&str> = req.path.trim_matches('/').split('/').collect();
    match (req.method, &parts[2..]) {
        ("GET", ["hello"]) => {
            let cfg = config::load().unwrap_or_default();
            ok_json(
                json!({ "app": "ludonimbus", "version": crate::APP_VERSION, "protocol": PROTOCOL, "name": cfg.device.name, "pairing": pairing_code().is_some() }),
            )
        }
        ("POST", ["pair"]) => {
            #[derive(Deserialize)]
            struct Body {
                code: String,
                id: String,
                name: String,
            }
            let Ok(b) = serde_json::from_slice::<Body>(req.body) else { return err(400, "bad request") };
            match pair(&b.code, &b.id, &b.name) {
                Ok(token) => {
                    let cfg = config::load().unwrap_or_default();
                    ok_json(json!({ "token": token, "name": cfg.device.name }))
                }
                Err((s, m)) => err(s, m),
            }
        }
        (_, rest) => match device {
            Some(device) => match route(req, rest, device) {
                Ok(r) => r,
                Err(e) => err(500, format!("{e:#}")),
            },
            None => err(401, "missing token"),
        },
    }
}

/// A Switch title id from the URL (16 hex digits).
fn title_of(s: &str) -> Result<u64> {
    if s.len() != 16 {
        bail!("bad title id");
    }
    u64::from_str_radix(s, 16).map_err(|_| anyhow!("bad title id"))
}

// ---------------------------------------------------------------------------
// What this PC knows of the cloud
//
// The Switch gets its answers from here at once: the cloud's game list as
// last fetched (the save library's copy) and each game's newest version as
// last listed, both refreshed in the background. A slow cloud (Quark through
// OpenList takes seconds per request) never holds up the Switch, except for
// the one check right before a version is written. The Switch's uploads go
// into this PC's queue of versions not yet in the cloud (`pending/<game>/`,
// like a PC's offline versions) and are uploaded in the background, retried
// until the cloud takes them.

/// A game's newest version counts as known for this long after listing it.
const HEAD_FRESH_FOR: Duration = Duration::from_secs(30);
/// What only makes a hint (another version's newer progress, the lines of
/// a card) is asked for again after this long.
const HINT_FRESH_FOR: Duration = Duration::from_secs(300);
/// The cloud's game list is fetched again in the background when older.
const LIST_MAX_AGE_MINUTES: i64 = 5;
/// One connection to the cloud serves requests for this long.
const CLOUD_REUSE_FOR: Duration = Duration::from_secs(600);
/// A Switch is registered as a device in the cloud at most this often.
const DEVICE_EVERY: Duration = Duration::from_secs(600);
/// A finished download is kept for the Switch this long.
const JOB_KEPT_FOR: Duration = Duration::from_secs(600);

struct OpenCloud {
    scope: String,
    opened: Instant,
    cloud: Arc<Cloud>,
}

struct Known {
    /// The newest version in the cloud as last listed.
    head: Option<SnapshotSummary>,
    /// Listed successfully at least once (else `head` means nothing).
    listed: bool,
    at: Instant,
}

#[derive(Default)]
struct Hub {
    /// The cloud this is about (all is forgotten when another is connected).
    scope: String,
    heads: HashMap<String, Known>,
    /// Games being listed right now.
    listing: HashSet<String>,
    /// The last failure talking to the cloud, shown on the Switch.
    error: Option<String>,
    device_put: HashMap<String, Instant>,
    /// The save lines of each card, by card key, as last read.
    cards: HashMap<String, Card>,
    /// Cards being read right now.
    carding: HashSet<String>,
}

/// A card as last read: its record (none when the cloud has none yet).
struct Card {
    record: Option<crate::cloud::v2::GameRecord>,
    at: Instant,
}

static CLOUD: Mutex<Option<OpenCloud>> = Mutex::new(None);
static HUB: LazyLock<Mutex<Hub>> = LazyLock::new(Default::default);
type Log = Arc<dyn Fn(String) + Send + Sync>;
static LOG: Mutex<Option<Log>> = Mutex::new(None);

fn note(msg: String) {
    let log = LOG.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(log) = log {
        log(msg);
    }
}

fn scope_of(cfg: &AppConfig) -> String {
    serde_json::to_string(&cfg.cloud).unwrap_or_default()
}

/// The cloud, opened once and shared (opening Quark checks or starts
/// OpenList and signs in to it).
fn cloud(cfg: &AppConfig) -> Result<Arc<Cloud>> {
    let scope = scope_of(cfg);
    let mut slot = CLOUD.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(c) = slot.as_ref().filter(|c| c.scope == scope && c.opened.elapsed() < CLOUD_REUSE_FOR) {
        // A game may have joined another version's line since the cloud
        // was opened ([`crate::join`]).
        for g in &cfg.games {
            c.cloud.know(g);
        }
        return Ok(c.cloud.clone());
    }
    let opened = crate::cloud::open(cfg)?.ok_or_else(|| anyhow!("no cloud is connected on the PC"))?;
    let cloud = Arc::new(opened);
    *slot = Some(OpenCloud { scope, opened: Instant::now(), cloud: cloud.clone() });
    Ok(cloud)
}

fn hub(cfg: &AppConfig) -> std::sync::MutexGuard<'static, Hub> {
    let mut h = HUB.lock().unwrap_or_else(|e| e.into_inner());
    let scope = scope_of(cfg);
    if h.scope != scope {
        *h = Hub { scope, ..Default::default() };
    }
    h
}

fn failed(cfg: &AppConfig, e: &anyhow::Error) {
    note(format!("cloud: {e:#}"));
    hub(cfg).error = Some(format!("{e:#}"));
}

/// A version in this PC's queue as it will be listed once it is uploaded:
/// the newest of its game, unless it is kept beside the history.
fn waiting_summary(m: &SnapshotMeta) -> SnapshotSummary {
    let mut s = SnapshotSummary::from(m);
    s.head = !s.side;
    s
}

/// Versions of `key` on this PC that the cloud doesn't have yet.
fn pending(key: &str) -> Vec<SnapshotSummary> {
    sync::pending_metas(key).iter().map(waiting_summary).collect()
}

fn remember_head(cfg: &AppConfig, key: &str, head: Option<SnapshotSummary>) {
    hub(cfg).heads.insert(key.to_string(), Known { head, listed: true, at: Instant::now() });
}

/// Switch title → (game key, name): this PC's games first, then the cloud's
/// game list as last fetched. Also whether that list was ever fetched; an
/// old or missing list is fetched in the background.
fn titles(cfg: &AppConfig) -> (HashMap<u64, (String, String)>, bool) {
    let cached = savelib::cached(cfg);
    if !cached.fetched_at.is_some_and(|t| Utc::now() - t <= chrono::Duration::minutes(LIST_MAX_AGE_MINUTES)) {
        fetch_list_in_background();
    }
    let mut map = HashMap::new();
    for cg in &cached.games {
        for id in savelib::cloud_ids(cg) {
            if let Some(t) = id.strip_prefix("nx:").and_then(|h| u64::from_str_radix(h, 16).ok()) {
                map.entry(t).or_insert_with(|| (cg.key.clone(), cg.name.clone()));
            }
        }
    }
    for g in &cfg.games {
        if let Some(t) = crate::games::switch_title(&g.saves) {
            map.insert(t, (g.key.clone(), g.name.clone()));
        }
    }
    (map, cached.fetched_at.is_some())
}

/// One title's game. When the copy of the cloud's list doesn't have it, the
/// list is fetched now (another device may just have added the game).
fn game_key(cfg: &AppConfig, title: u64) -> Result<Option<(String, String)>> {
    if let Some(k) = titles(cfg).0.remove(&title) {
        return Ok(Some(k));
    }
    savelib::refresh(cfg, &*cloud(cfg)?)?;
    Ok(titles(cfg).0.remove(&title))
}

fn fetch_list_in_background() {
    static RUNNING: AtomicBool = AtomicBool::new(false);
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        if let Ok(cfg) = config::load() {
            if let Err(e) = cloud(&cfg).and_then(|c| savelib::refresh(&cfg, &c)) {
                failed(&cfg, &e);
            }
        }
        RUNNING.store(false, Ordering::SeqCst);
    });
}

/// List these games' versions in the background, a few at a time (each is a
/// request to the cloud), unless they're being listed already.
fn list_in_background(cfg: &AppConfig, keys: Vec<String>) {
    let keys: Vec<String> = {
        let mut h = hub(cfg);
        keys.into_iter().filter(|k| h.listing.insert(k.clone())).collect()
    };
    if keys.is_empty() {
        return;
    }
    let cfg = cfg.clone();
    std::thread::spawn(move || {
        let heads: Vec<Result<Option<SnapshotSummary>>> = match cloud(&cfg) {
            Ok(cloud) => {
                let mut out = Vec::with_capacity(keys.len());
                for batch in keys.chunks(6) {
                    let cloud = &*cloud;
                    let got: Vec<Result<Option<SnapshotSummary>>> = std::thread::scope(|s| {
                        let jobs: Vec<_> = batch.iter().map(|k| s.spawn(move || cloud.list_snapshots(k).map(|l| sync::mainline_head(&l)))).collect();
                        jobs.into_iter().map(|j| j.join().unwrap_or_else(|_| Err(anyhow!("listing the versions failed")))).collect()
                    });
                    out.extend(got);
                }
                out
            }
            Err(e) => keys.iter().map(|_| Err(anyhow!("{e:#}"))).collect(),
        };
        let mut problem = None;
        {
            let mut h = hub(&cfg);
            for (k, r) in keys.iter().zip(heads) {
                h.listing.remove(k);
                match r {
                    Ok(head) => {
                        h.heads.insert(k.clone(), Known { head, listed: true, at: Instant::now() });
                    }
                    Err(e) => {
                        // Not asked again right away; what was known stays.
                        let old = h.heads.remove(k);
                        let (head, listed) = old.map(|o| (o.head, o.listed)).unwrap_or((None, false));
                        h.heads.insert(k.clone(), Known { head, listed, at: Instant::now() });
                        problem = Some(e);
                    }
                }
            }
            if problem.is_none() {
                h.error = None;
            }
        }
        if let Some(e) = problem {
            failed(&cfg, &e);
        }
    });
}

/// Read the save lines of these cards in the background (one look at the
/// game records, not again within a minute), unless they're being read.
fn cards_in_background(cfg: &AppConfig, keys: Vec<String>) {
    let keys: Vec<String> = {
        let mut h = hub(cfg);
        keys.into_iter().filter(|k| h.carding.insert(k.clone())).collect()
    };
    if keys.is_empty() {
        return;
    }
    let cfg = cfg.clone();
    std::thread::spawn(move || {
        let got: Vec<Result<Option<crate::cloud::v2::GameRecord>>> = match cloud(&cfg) {
            Ok(cloud) => keys.iter().map(|k| cloud.card(k)).collect(),
            Err(e) => keys.iter().map(|_| Err(anyhow!("{e:#}"))).collect(),
        };
        let mut problem = None;
        {
            let mut h = hub(&cfg);
            for (k, r) in keys.iter().zip(got) {
                h.carding.remove(k);
                match r {
                    Ok(record) => {
                        h.cards.insert(k.clone(), Card { record, at: Instant::now() });
                    }
                    Err(e) => {
                        // Not asked again right away; what was known stays.
                        let record = h.cards.remove(k).and_then(|c| c.record);
                        h.cards.insert(k.clone(), Card { record, at: Instant::now() });
                        problem = Some(e);
                    }
                }
            }
        }
        if let Some(e) = problem {
            failed(&cfg, &e);
        }
    });
}

/// The newest progress of the game's other versions (the lines of the card
/// `card` that aren't a Switch user's and that the Switch can take saves
/// from) when it is newer than `own`, this player's newest version: what it
/// is and whether it needs converting. Asked for in the background when not
/// known.
fn newer_elsewhere(
    h: &Hub,
    title: u64,
    card: &str,
    own: Option<&SnapshotSummary>,
    to_list: &mut Vec<String>,
    to_card: &mut Vec<String>,
    fresh: &mut bool,
) -> Option<Value> {
    let record = match h.cards.get(card) {
        Some(c) => {
            if c.at.elapsed() > HINT_FRESH_FOR && !h.carding.contains(card) {
                to_card.push(card.to_string());
            }
            c.record.as_ref()?
        }
        None => {
            if !h.carding.contains(card) {
                to_card.push(card.to_string());
            }
            *fresh = false;
            return None;
        }
    };
    let mut best: Option<(SnapshotSummary, bool)> = None;
    for line in record.lines.iter().filter(|l| !l.id.starts_with("switch")) {
        let Some(rule) = takes_from(title, &line.format) else { continue };
        let now = head_now(h, &line_key(&record.id, &line.id), HINT_FRESH_FOR, to_list, fresh);
        let Some(Some(head)) = now.listed else { continue };
        // A Switch's version on a line it shared before protocol 3 isn't another platform's.
        if head.device_id.starts_with("nx-") || head.incomplete {
            continue;
        }
        if best.as_ref().is_none_or(|(b, _)| head.created_at > b.created_at) {
            best = Some((head, rule.is_some()));
        }
    }
    let (head, convert) = best?;
    if own.is_some_and(|o| o.created_at >= head.created_at) {
        return None;
    }
    Some(json!({ "id": head.id, "label": platform_label(&head.platform), "deviceName": head.device_name, "createdAt": head.created_at, "convert": convert }))
}

/// Register the Switch as a device in the cloud (in the background, now and
/// then).
fn register_device(cfg: &AppConfig, d: &Paired, client: String) {
    {
        let mut h = hub(cfg);
        if h.device_put.get(&d.id).is_some_and(|t| t.elapsed() < DEVICE_EVERY) {
            return;
        }
        h.device_put.insert(d.id.clone(), Instant::now());
    }
    let (cfg, d) = (cfg.clone(), d.clone());
    std::thread::spawn(move || {
        let (id, name) = device_tuple(&d);
        // It reaches the cloud through this PC, so it knows the layout this PC knows.
        let info = DeviceInfo {
            id,
            name,
            os: "switch".into(),
            app_version: client,
            last_seen: Utc::now(),
            layout: crate::cloud::v2::LAYOUT,
            installs: Vec::new(),
            kind: Some("switch".into()),
            extra: Default::default(),
        };
        if let Err(e) = cloud(&cfg).and_then(|c| c.put_device(&info)) {
            failed(&cfg, &e);
        }
    });
}

static UPLOADING: Mutex<()> = Mutex::new(());

/// The Switch's versions waiting in this PC's queue (all games), oldest first.
fn switch_waiting() -> Vec<SnapshotMeta> {
    let mut out: Vec<SnapshotMeta> = sync::pending_keys().iter().flat_map(|k| sync::pending_metas(k)).filter(|m| m.device_id.starts_with("nx-")).collect();
    out.sort_by_key(|m| m.created_at);
    out
}

/// How many of the Switch's versions are waiting to be uploaded.
pub fn waiting_uploads() -> usize {
    switch_waiting().len()
}

/// Upload the Switch's versions waiting now; how many were uploaded.
pub fn upload_waiting() -> Result<usize> {
    let _one = UPLOADING.lock().unwrap_or_else(|e| e.into_inner());
    let waiting = switch_waiting();
    if waiting.is_empty() {
        return Ok(0);
    }
    let cfg = config::load()?;
    let cloud = cloud(&cfg)?;
    for meta in &waiting {
        sync::upload_pending(&cloud, meta)?;
        note(format!("{}: uploaded the Switch's version {}", meta.game, meta.id));
        // Known as the cloud's before it leaves the queue, so an answer
        // never misses it in between.
        let mut h = hub(&cfg);
        h.error = None;
        if let Some(k) = h.heads.get_mut(&meta.game) {
            let mut all: Vec<SnapshotSummary> = k.head.take().into_iter().collect();
            all.push(waiting_summary(meta));
            k.head = sync::mainline_head(&all);
        }
        sync::drop_pending(meta)?;
    }
    Ok(waiting.len())
}

static HOLD_UPLOADS: AtomicBool = AtomicBool::new(false);

/// Tests: keep the Switch's versions in the queue until [`upload_waiting`].
#[doc(hidden)]
pub fn hold_uploads(hold: bool) {
    HOLD_UPLOADS.store(hold, Ordering::SeqCst);
}

/// Keep uploading in the background until the queue is empty, pausing
/// longer after each failure (the cloud may be away for a while).
fn upload_in_background() {
    static RUNNING: AtomicBool = AtomicBool::new(false);
    if HOLD_UPLOADS.load(Ordering::SeqCst) || RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        let mut pause = 5;
        loop {
            match upload_waiting() {
                Ok(0) => break,
                Ok(_) => pause = 5,
                Err(e) => {
                    if let Ok(cfg) = config::load() {
                        failed(&cfg, &e);
                    }
                    note(format!("uploading the Switch's saves failed, trying again in {pause} s"));
                    std::thread::sleep(Duration::from_secs(pause));
                    pause = (pause * 2).min(300);
                }
            }
        }
        RUNNING.store(false, Ordering::SeqCst);
        // Queued while this was finishing.
        if !switch_waiting().is_empty() {
            upload_in_background();
        }
    });
}

// Downloads for the Switch: fetched from the cloud in the background while
// the Switch asks how it's going, then handed over in one piece.

enum JobState {
    Working,
    Done(std::path::PathBuf),
    Failed(String),
}

struct Job {
    state: JobState,
    started: Instant,
    ended: Option<Instant>,
}

static JOBS: LazyLock<Mutex<HashMap<String, Job>>> = LazyLock::new(Default::default);

fn jobs() -> std::sync::MutexGuard<'static, HashMap<String, Job>> {
    let mut jobs = JOBS.lock().unwrap_or_else(|e| e.into_inner());
    jobs.retain(|_, j| {
        let keep = j.ended.is_none_or(|t| t.elapsed() < JOB_KEPT_FOR);
        if let (false, JobState::Done(p)) = (keep, &j.state) {
            let _ = std::fs::remove_file(p);
        }
        keep
    });
    jobs
}

/// The bindings of this PC's game `key` (an emulator's version of the
/// title): through them the line it shares holds the Switch's files under
/// that line's paths ([`crate::join`]). Empty when the game's files are the
/// line's as they are, or the game is only in the cloud.
fn binds_of(cfg: &AppConfig, key: &str) -> Vec<crate::bind::Bind> {
    cfg.game(key).map(|g| g.bind.clone()).unwrap_or_default()
}

/// One version a Switch asked for.
struct Fetch {
    /// The game's card.
    card: String,
    /// The line of the card it is on, when it isn't the user's own
    /// (protocol 3: another version of the game).
    line: Option<String>,
    /// The key of the user's own line (protocol 2: the card's).
    own: String,
    id: String,
    /// The user's version whose other files go along with a converted one.
    base: Option<String>,
}

/// The version a Switch asked for, as a zip for it, kept for the job.
fn fetch_for_switch(cfg: &AppConfig, f: &Fetch, title: u64, job: &str) -> Result<std::path::PathBuf> {
    let body = match &f.line {
        None => version_for_switch(cfg, &f.own, &f.id, title, job)?,
        Some(line) => {
            // A line of the card as it is now (`sources` named it so).
            let record = cloud(cfg)?.card(&f.card)?.ok_or_else(|| anyhow!("the cloud has no record of this game"))?;
            let format = record.lines.iter().find(|l| l.id == *line).map(|l| l.format.clone()).ok_or_else(|| anyhow!("the game has no such save line"))?;
            let from = line_key(&record.id, line);
            match takes_from(title, &format) {
                Some(None) => version_for_switch(cfg, &from, &f.id, title, job)?,
                Some(Some(rule)) => converted_for_switch(cfg, &from, &format, rule, f, title, job)?,
                None => bail!("the Switch can't use the saves of this version"),
            }
        }
    };
    let out = dir().join("jobs").join(format!("{job}.zip"));
    std::fs::create_dir_all(dir().join("jobs"))?;
    std::fs::write(&out, body)?;
    Ok(out)
}

/// A Switch of protocol 2 asks for the line this PC's game of the title
/// follows, and that one holds another platform's files that are converted
/// here ([`crate::converted`]): they are none a Switch can read, and its own
/// don't go there. One of protocol 3 has a line of its own.
const CONVERTED_HERE: &str = "on the PC this game syncs with a version that keeps its saves in another format: update Ludonimbus on the Switch";

/// One version's files of the Switch game, as a zip for the Switch: from
/// this PC's queue when it's still there, else from the cloud.
fn version_for_switch(cfg: &AppConfig, key: &str, id: &str, title: u64, job: &str) -> Result<Vec<u8>> {
    let binds = binds_of(cfg, key);
    if crate::bind::converts(&binds) {
        bail!(CONVERTED_HERE);
    }
    let queued = sync::pending_zips(key, id);
    if let Some(b) = (!queued.is_empty()).then(|| repack_for_switch(&queued, title, &binds).ok()).flatten() {
        return Ok(b);
    }
    let tmp = paths::staging_dir().join(format!("nx-{job}-{id}.zip"));
    let got = cloud(cfg).and_then(|c| c.download(key, id, &tmp)).and_then(|_| repack_for_switch(std::slice::from_ref(&tmp), title, &binds));
    let _ = std::fs::remove_file(&tmp);
    got
}

/// A version of another platform's line, converted for the Switch by the
/// game's cross-platform rule (docs/archive/plan-v2.md, section 6, "Switch ↔ PC"):
/// the rule's save files go to the rule's Switch folder; the Switch's other
/// files (its settings, its device save) are those of the user's version
/// `base`, the copy the Switch kept before taking this one.
fn converted_for_switch(cfg: &AppConfig, from: &str, format: &str, rule: &crate::crosssaves::Rule, f: &Fetch, title: u64, job: &str) -> Result<Vec<u8>> {
    let scope = crate::cloud::upgrade::scope_of_format(format).ok_or_else(|| anyhow!("unknown save format {format}"))?;
    let tmp = paths::staging_dir().join(format!("nx-{job}-from.zip"));
    let got = cloud(cfg).and_then(|c| c.download(from, &f.id, &tmp)).and_then(|_| {
        let meta = snapshot::read_meta(&tmp)?;
        let files = files_of_zip(&tmp)?;
        Ok(crate::crosssaves::saves_of(rule, scope, files.iter().map(|(p, d)| (p.as_str(), d)), &meta.roots)
            .into_iter()
            .map(|(rel, d)| (rel, d.clone()))
            .collect::<Vec<(String, Vec<u8>)>>())
    });
    let _ = std::fs::remove_file(&tmp);
    let saves = got?;
    if saves.is_empty() {
        bail!("this version has no saves the game's rule knows");
    }
    let root = switch::root_name(switch::SaveKind::Account, title);
    let folder = rule.folders.get("switch").map(String::as_str).unwrap_or(crate::crosssaves::NXSAVE);
    let at = |rel: &str| match folder == crate::crosssaves::NXSAVE {
        true => format!("{root}/{rel}"),
        false => format!("{root}/{}/{rel}", folder.trim_matches('/')),
    };
    let mut out: Vec<(String, Vec<u8>)> = Vec::new();
    let mut own = None;
    if let Some(base) = &f.base {
        let mine = unpack_from_switch(&version_for_switch(cfg, &f.own, base, title, job)?, title)?;
        own = mine.iter().filter_map(|(p, _)| crate::crosssaves::relative(rule, "switch", p, None)).min();
        out.extend(mine.into_iter().filter(|(p, _)| crate::crosssaves::relative(rule, "switch", p, None).is_none()));
    }
    // The Switch keeps them in another format (Stardew Valley's farms are
    // compressed there): converted here, on the way; the version in the
    // cloud stays as it is.
    let saves: Vec<(String, Vec<u8>)> = match crate::crosssaves::conversion(rule, scope, "switch") {
        None => saves,
        Some((from_fmt, to_fmt)) => {
            let file = rule.file_names.get("switch").cloned().or(own);
            let converted = crate::convert::convert(&saves.into_iter().collect(), &from_fmt, &to_fmt, file.as_deref())?;
            if !converted.dropped.is_empty() {
                crate::logger::log("nx", format!("{title:016X}: not on the Switch after converting: {}", converted.dropped.join(", ")));
            }
            converted.files.into_iter().collect()
        }
    };
    out.extend(saves.iter().map(|(rel, d)| (at(rel), d.clone())));
    zip_files(&out)
}

/// The files of a snapshot zip (`files/<path>`), no more in all than an
/// upload may hold.
fn files_of_zip(zip: &std::path::Path) -> Result<Vec<(String, Vec<u8>)>> {
    let mut src = zip::ZipArchive::new(std::fs::File::open(zip)?)?;
    let mut out = Vec::new();
    let mut total = 0usize;
    for i in 0..src.len() {
        let mut e = src.by_index(i)?;
        let Some(path) = e.name().strip_prefix("files/").map(str::to_string) else { continue };
        if e.is_dir() {
            continue;
        }
        let data = read_entry(&mut e, MAX_UPLOAD - total)?;
        total += data.len();
        out.push((path, data));
    }
    Ok(out)
}

fn zip_files(files: &[(String, Vec<u8>)]) -> Result<Vec<u8>> {
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (path, data) in files {
        out.start_file(path.as_str(), opts)?;
        out.write_all(data)?;
    }
    Ok(out.finish()?.into_inner())
}

/// A version id (a ULID).
fn is_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_alphanumeric())
}

/// A save line's id.
fn is_line(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// The versions of `key` (a game key or a line key), newest first, with
/// those this PC holds for the cloud (marked). The line is read now.
fn versions_of(cfg: &AppConfig, key: &str) -> Result<Vec<(SnapshotSummary, bool)>> {
    // The queue first: a version uploaded meanwhile is then in both.
    let waiting = pending(key);
    let listed = cloud(cfg)?.list_snapshots(key)?;
    remember_head(cfg, key, sync::mainline_head(&listed));
    let mut all: Vec<(SnapshotSummary, bool)> = listed.into_iter().map(|s| (s, false)).collect();
    for p in waiting {
        if !all.iter().any(|(s, _)| s.id == p.id) {
            all.push((p, true));
        }
    }
    all.sort_by_key(|(s, _)| std::cmp::Reverse(s.created_at));
    Ok(all)
}

/// The most versions of the player's own line listed one by one (the rest
/// of the history is on the PC).
const SOURCES_MAX: usize = 60;

/// What the Switch can take for a player's saves of a game (`sources`).
fn sources(cfg: &AppConfig, d: &Paired, title: u64, card: &str, own_line: &str) -> Result<Value> {
    let own_id = device_tuple(d).0;
    let mine = versions_of(cfg, &line_key(card, own_line))?;
    // The newest versions: those no other version (a waiting one too) goes on from.
    let heads: Vec<&SnapshotSummary> =
        mine.iter().map(|(s, _)| s).filter(|s| s.head && !s.side && !mine.iter().any(|(t, _)| !t.side && t.parent.as_deref() == Some(s.id.as_str()))).collect();
    let head = sync::mainline_head(&mine.iter().map(|(s, _)| s.clone()).collect::<Vec<_>>());
    let item = |s: &SnapshotSummary, line: &str, group: &str, label: String, convert: bool| {
        json!({
            "id": s.id, "line": line, "group": group, "label": label,
            "deviceName": s.device_name, "createdAt": s.created_at, "trigger": s.trigger,
            "fileCount": s.file_count, "totalSize": s.total_size, "convert": convert,
            "head": head.as_ref().is_some_and(|h| h.id == s.id), "side": s.side,
        })
    };
    let usable: Vec<&SnapshotSummary> = mine.iter().map(|(s, _)| s).filter(|s| !s.incomplete).collect();
    let mut items = Vec::new();
    let mut shown: HashSet<String> = HashSet::new();
    // This Switch's newest.
    if let Some(s) = usable.iter().find(|s| s.device_id == own_id && !s.side) {
        items.push(item(s, own_line, "this", device_tuple(d).1, false));
        shown.insert(s.id.clone());
    }
    // The kept ones.
    for s in usable.iter().filter(|s| s.locked) {
        if shown.insert(s.id.clone()) {
            let label = if s.comment.is_empty() { s.device_name.clone() } else { s.comment.clone() };
            items.push(item(s, own_line, "kept", label, false));
        }
    }
    // Each other Switch's newest.
    let mut seen_devices: HashSet<&str> = HashSet::new();
    for s in usable.iter().filter(|s| s.device_id.starts_with("nx-") && s.device_id != own_id && !s.side) {
        if seen_devices.insert(s.device_id.as_str()) && !shown.contains(&s.id) {
            items.push(item(s, own_line, "switch", s.device_name.clone(), false));
            shown.insert(s.id.clone());
        }
    }
    // Each other version's newest that the Switch can take: the card's
    // lines that aren't a Switch user's.
    for o in others_of(cfg, title, card)? {
        items.push(item(&o.head, &o.line, "platform", o.label.clone(), o.rule.is_some()));
    }
    // The rest of the player's versions.
    for s in usable.iter().filter(|s| !shown.contains(&s.id)).take(SOURCES_MAX) {
        items.push(item(s, own_line, "auto", s.device_name.clone(), false));
    }
    Ok(json!({ "key": card, "line": own_line, "headId": head.map(|h| h.id), "forked": heads.len() > 1, "items": items }))
}

/// Another version of a Switch title that its Switch can take saves from
/// ([`sources`]'s "platform" group, and what the outbox of a Switch that
/// reaches the cloud itself offers, [`crate::consoles`]): a line of the
/// title's card that isn't a Switch user's.
pub(crate) struct Other {
    /// The line's id on the card, and its line key.
    pub line: String,
    pub key: String,
    /// What the Switch calls it (`Ryujinx`, `Steam - Bedroom`…).
    pub label: String,
    /// The line's format, and its newest complete version.
    pub format: String,
    pub head: SnapshotSummary,
    /// The game's rule when the saves go through it (another platform's
    /// files); none when they are the Switch's own (an emulator's).
    pub rule: Option<&'static crate::crosssaves::Rule>,
}

/// The other versions of the title's card (`card`: its game key) the
/// Switch can take, each with its newest version. One look at the game
/// records, and one listing per such line.
pub(crate) fn others_of(cfg: &AppConfig, title: u64, card: &str) -> Result<Vec<Other>> {
    let cloud = cloud(cfg)?;
    let Some(record) = cloud.card(card)? else { return Ok(Vec::new()) };
    let mut out = Vec::new();
    for line in record.lines.iter().filter(|l| !l.id.starts_with("switch")) {
        let Some(rule) = takes_from(title, &line.format) else { continue };
        let key = line_key(&record.id, &line.id);
        let listed = cloud.list_snapshots(&key)?;
        let Some(head) = sync::mainline_head(&listed.into_iter().filter(|s| !s.incomplete).collect::<Vec<_>>()) else { continue };
        let label = match &line.name {
            Some(n) if !n.is_empty() => format!("{} - {n}", platform_label(&head.platform)),
            _ => platform_label(&head.platform),
        };
        out.push(Other { line: line.id.clone(), key, label, format: line.format.clone(), head, rule });
    }
    Ok(out)
}

/// An other version ([`others_of`]) as the zip a Switch writes from: as it
/// is when its files are the Switch's own, else converted by the game's
/// rule on top of the user's newest version `base` (the Switch's settings
/// and device save come from there), as a download over the network is.
/// `own`: the key of the user's line.
pub(crate) fn other_zip_for_switch(cfg: &AppConfig, card: &str, own: &str, o: &Other, base: Option<&str>, title: u64) -> Result<Vec<u8>> {
    match o.rule {
        None => version_for_switch(cfg, &o.key, &o.head.id, title, "outbox"),
        Some(rule) => {
            let f = Fetch { card: card.to_string(), line: Some(o.line.clone()), own: own.to_string(), id: o.head.id.clone(), base: base.map(str::to_string) };
            converted_for_switch(cfg, &o.key, &o.format, rule, &f, title, "outbox")
        }
    }
}

fn device_tuple(d: &Paired) -> (String, String) {
    (format!("nx-{}", d.id), if d.name.is_empty() { "Switch".into() } else { d.name.clone() })
}

/// What this PC knows now of the newest version of `key` (a game key or a
/// line key), counting its own queue. Asks for it in the background when
/// what is known is older than `fresh_for`.
struct HeadNow {
    /// `None` until it has been listed (see `checking`); then the newest
    /// version, if the line has any.
    listed: Option<Option<SnapshotSummary>>,
    /// Being checked with the cloud.
    checking: bool,
    /// This PC holds versions of it for the cloud.
    waiting: bool,
}

fn head_now(h: &Hub, key: &str, fresh_for: Duration, to_list: &mut Vec<String>, fresh: &mut bool) -> HeadNow {
    let pend = pending(key);
    let entry = h.heads.get(key);
    let busy = h.listing.contains(key);
    let stale = entry.is_none_or(|e| e.at.elapsed() > fresh_for);
    if stale && !busy && !to_list.iter().any(|k| k == key) {
        to_list.push(key.to_string());
    }
    if stale || busy {
        *fresh = false;
    }
    let listed = entry.filter(|e| e.listed).map(|e| {
        let mut all = pend.clone();
        all.extend(e.head.clone());
        sync::mainline_head(&all)
    });
    HeadNow { listed, checking: stale || busy, waiting: !pend.is_empty() }
}

/// Who made a version, as the Switch `own` tells its user: itself, another
/// Switch, or anything else.
fn made_by(head: &SnapshotSummary, own: &str) -> &'static str {
    if head.device_id == own {
        "this"
    } else if head.device_id.starts_with("nx-") {
        "switch"
    } else {
        "other"
    }
}

/// A version's platform as a word the Switch can show (its font has only
/// ASCII): `emu:ryujinx` → `Ryujinx`, `pc:steam` → `Steam`.
fn platform_label(platform: &str) -> String {
    let word = match platform.split_once(':') {
        Some(("console", "switch")) => return "Switch".into(),
        Some((_, tail)) => tail,
        None if platform.is_empty() || platform == "pc" => return "PC".into(),
        None => platform,
    };
    let mut c = word.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_else(|| "PC".into())
}

/// Whether the Switch can take saves from a line of format `format` of the
/// title's card: as they are (`nx`), or through the game's cross-platform
/// rule (`Some(rule)`: it needs converting). `None`: it can't.
fn takes_from(title: u64, format: &str) -> Option<Option<&'static crate::crosssaves::Rule>> {
    if format == "nx" {
        return Some(None);
    }
    let scope = crate::cloud::upgrade::scope_of_format(format)?;
    let rule = crate::crosssaves::rule_for_ids(&[format!("nx:{title:016X}")], "switch")?;
    rule.folders.contains_key(scope).then_some(Some(rule))
}

/// The cloud's definition of a game only a Switch has (key `nx-<title>`):
/// emulators on any device find it by its title id.
pub(crate) fn switch_def(title: u64, name: String) -> CloudGame {
    CloudGame {
        key: format!("nx-{title:016x}"),
        name,
        title: None,
        adapter: None,
        saves: vec![
            format!("{{{}}}/**", switch::root_name(switch::SaveKind::Account, title)),
            format!("{{{}}}/**", switch::root_name(switch::SaveKind::Device, title)),
        ],
        exclude: vec![],
        wait_for: vec![],
        roots: Default::default(),
        ludusavi_title: None,
        source: None,
        ids: vec![format!("nx:{title:016X}")],
        game: None,
        playtime_fix: Default::default(),
    }
}

/// A Switch user id: 32 hex digits.
fn is_uid(s: &str) -> bool {
    s.len() == 32 && s.chars().all(|c| c.is_ascii_hexdigit())
}

/// The user a request is about (`user=<uid>`, protocol 3), when the owner
/// lets it sync. `Ok(None)`: a request of protocol 2, about the line this
/// PC's game of the title follows.
fn user_of<'a>(d: &'a Paired, uid: Option<&str>) -> Result<Option<&'a SwitchUser>, Resp> {
    match uid {
        None => Ok(None),
        Some(uid) => match d.users.iter().find(|u| u.uid.eq_ignore_ascii_case(uid)) {
            Some(u) if u.sync => Ok(Some(u)),
            Some(_) => Err(err(403, "this user isn't synced: the owner turned it off on the PC")),
            None => Err(err(404, "unknown user: refresh the list")),
        },
    }
}

/// The key a request works on: the user's line of the card (a line key),
/// or for protocol 2 the card key itself.
fn key_for(d: &Paired, card: &str, user: Option<&SwitchUser>) -> String {
    match user {
        Some(u) => line_key(card, &user_line(d, u).0),
        None => card.to_string(),
    }
}

fn status_of(head: &Option<SnapshotSummary>, last: &Option<String>, changed: bool) -> &'static str {
    match (head, last) {
        (None, _) => "upload",
        (Some(h), Some(last)) if &h.id == last => {
            if changed {
                "localNewer"
            } else {
                "synced"
            }
        }
        (Some(_), _) if changed || last.is_none() => "conflict",
        (Some(_), _) => "cloudNewer",
    }
}

fn flag(query: &str, name: &str) -> bool {
    query_param(query, name).is_some_and(|v| v == "1" || v == "true")
}

fn route(req: &Req, parts: &[&str], device: &Paired) -> Result<Resp> {
    let cfg = config::load()?;
    match (req.method, parts) {
        // Protocol 4: how this Switch reaches the cloud itself while the PC
        // is away, if the owner let it.
        ("GET", ["cloud"]) => cloud_settings(&cfg, device),
        // Protocol 4: back on the network, the Switch has backups in its
        // inbox it hasn't seen taken in: take them in now and say what
        // became of each (as `seen.json` does).
        ("POST", ["inbox"]) => Ok(ok_json(json!({ "files": crate::consoles::take_now(&cfg, device)?.files }))),
        // The Switch reports its saves; each gets its status at once, from
        // what this PC knows. `fresh: false`: some of it is being checked
        // with the cloud, ask again in a moment.
        ("POST", ["status"]) => {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct Item {
                title: String,
                /// Whose saves (protocol 3); none: the line this PC's game
                /// of the title follows (protocol 2).
                #[serde(default)]
                user: Option<String>,
                #[serde(default)]
                last_synced_id: Option<String>,
                /// Changed on the Switch since that sync.
                #[serde(default)]
                changed: bool,
            }
            #[derive(Deserialize)]
            struct User {
                uid: String,
                #[serde(default)]
                nickname: String,
            }
            #[derive(Deserialize)]
            struct Body {
                games: Vec<Item>,
                /// The Switch's user accounts (protocol 3).
                #[serde(default)]
                users: Option<Vec<User>>,
            }
            let body: Body = serde_json::from_slice(req.body).context("bad request")?;
            let device = match &body.users {
                Some(users) => {
                    let reported: Vec<(String, String)> = users
                        .iter()
                        .filter(|u| is_uid(&u.uid))
                        .take(16)
                        .map(|u| (u.uid.to_lowercase(), u.nickname.trim().chars().take(40).collect()))
                        .collect();
                    note_users(device, &reported)?
                }
                None => device.clone(),
            };
            note_titles(&device, &body.games.iter().map(|g| g.title.clone()).collect::<Vec<_>>())?;
            let main = main_player(&devices());
            let own = device_tuple(&device).0;
            let (known, list_fetched) = titles(&cfg);
            let mut fresh = list_fetched;
            let mut to_list = Vec::new();
            let mut to_card = Vec::new();
            let mut out = Vec::new();
            {
                let h = hub(&cfg);
                for it in body.games.iter().take(1000) {
                    let Ok(title) = title_of(&it.title) else { continue };
                    let user = match user_of(&device, it.user.as_deref()) {
                        Ok(u) => u,
                        // Not synced (any more): the Switch learns so from `users`.
                        Err(_) => continue,
                    };
                    let card = known.get(&title);
                    let (status, head, waiting) = match card {
                        None if !list_fetched => ("checking", None, false),
                        None => ("upload", None, false),
                        Some((k, _)) => {
                            let now = head_now(&h, &key_for(&device, k, user), HEAD_FRESH_FOR, &mut to_list, &mut fresh);
                            match now.listed {
                                None if now.checking => ("checking", None, now.waiting),
                                // Couldn't be listed (see `error`).
                                None => ("unknown", None, now.waiting),
                                Some(head) => (status_of(&head, &it.last_synced_id, it.changed), head, now.waiting),
                            }
                        }
                    };
                    // Another version of the game (the PC's, another
                    // platform's through a rule) has newer progress: told to
                    // the player whose saves the PC's are, as a hint.
                    let newer = match (user, card) {
                        (Some(u), Some((k, _))) if !u.separate && main.as_deref() == Some(player_of(&u.nickname).as_str()) => {
                            newer_elsewhere(&h, title, k, head.as_ref(), &mut to_list, &mut to_card, &mut fresh)
                        }
                        _ => None,
                    };
                    out.push(json!({
                        "title": it.title,
                        "user": it.user,
                        "key": card.map(|k| &k.0),
                        "name": card.map(|k| &k.1),
                        "status": status,
                        "head": head,
                        "from": head.as_ref().map(|h| made_by(h, &own)),
                        "newer": newer,
                        "pending": waiting,
                    }));
                }
            }
            list_in_background(&cfg, to_list);
            cards_in_background(&cfg, to_card);
            register_device(&cfg, &device, query_param(req.query, "client").unwrap_or_default());
            if waiting_uploads() > 0 {
                upload_in_background();
            }
            let error = hub(&cfg).error.clone();
            let users: Vec<Value> = device
                .users
                .iter()
                .map(|u| json!({ "uid": u.uid, "nickname": u.nickname, "sync": u.sync, "separate": u.separate, "line": user_line(&device, u).1 }))
                .collect();
            Ok(ok_json(json!({ "games": out, "fresh": fresh, "error": error, "device": { "name": device_tuple(&device).1 }, "users": users })))
        }
        ("GET", ["games", title, "snapshots"]) => {
            let title = title_of(title)?;
            let user = match user_of(device, query_param(req.query, "user").as_deref()) {
                Ok(u) => u,
                Err(r) => return Ok(r),
            };
            let Some((card, _)) = game_key(&cfg, title)? else { return Ok(ok_json(json!({ "snapshots": [] }))) };
            let key = key_for(device, &card, user);
            let all = versions_of(&cfg, &key)?;
            let head = sync::mainline_head(&all.iter().map(|(s, _)| s.clone()).collect::<Vec<_>>()).map(|h| h.id);
            let list: Vec<Value> = all
                .into_iter()
                .map(|(s, waiting)| {
                    let mut v = serde_json::to_value(&s).unwrap_or_default();
                    v["pending"] = json!(waiting);
                    v
                })
                .collect();
            Ok(ok_json(json!({ "key": card, "headId": head, "snapshots": list })))
        }
        // What the Switch can take for one user's saves of a game, by where
        // it comes from (protocol 3): this Switch's newest, the kept ones,
        // each other Switch's newest, each other version's newest that the
        // Switch can take (as it is, or converted by the game's rule), and
        // the rest of the player's versions.
        ("GET", ["games", title, "sources"]) => {
            let title = title_of(title)?;
            let user = match user_of(device, query_param(req.query, "user").as_deref()) {
                Ok(Some(u)) => u,
                Ok(None) => return Ok(err(400, "which user")),
                Err(r) => return Ok(r),
            };
            let (line_id, _) = user_line(device, user);
            let Some((card, _)) = game_key(&cfg, title)? else {
                return Ok(ok_json(json!({ "line": line_id, "headId": null, "forked": false, "items": [] })));
            };
            Ok(ok_json(sources(&cfg, device, title, &card, &line_id)?))
        }
        // Start fetching one version's save files for the Switch.
        ("POST", ["downloads"]) => {
            #[derive(Deserialize)]
            struct Body {
                title: String,
                id: String,
                /// Whose saves (protocol 3).
                #[serde(default)]
                user: Option<String>,
                /// Another line of the game's card the version is on
                /// (protocol 3; from `sources`).
                #[serde(default)]
                line: Option<String>,
                /// The user's version whose other files go along with a
                /// converted one (the Switch's own settings, its device save).
                #[serde(default)]
                base: Option<String>,
            }
            let b: Body = serde_json::from_slice(req.body).context("bad request")?;
            let title = title_of(&b.title)?;
            if !is_id(&b.id) || b.base.as_deref().is_some_and(|x| !is_id(x)) || b.line.as_deref().is_some_and(|l| !is_line(l)) {
                return Ok(err(400, "bad id"));
            }
            let user = match user_of(device, b.user.as_deref()) {
                Ok(u) => u,
                Err(r) => return Ok(r),
            };
            if b.line.is_some() && user.is_none() {
                return Ok(err(400, "which user"));
            }
            let Some((card, _)) = game_key(&cfg, title)? else { return Ok(err(404, "no such game")) };
            let own = key_for(device, &card, user);
            let from = Fetch { card: card.clone(), line: b.line.clone(), own, id: b.id.clone(), base: b.base.clone() };
            let key = card;
            let mut raw = [0u8; 8];
            rand::RngCore::fill_bytes(&mut rand::thread_rng(), &mut raw);
            let job = hex(&raw);
            jobs().insert(job.clone(), Job { state: JobState::Working, started: Instant::now(), ended: None });
            let job2 = job.clone();
            std::thread::spawn(move || {
                let state = match fetch_for_switch(&cfg, &from, title, &job2) {
                    Ok(p) => JobState::Done(p),
                    Err(e) => {
                        note(format!("{key}: fetching {} for the Switch failed: {e:#}", b.id));
                        JobState::Failed(format!("{e:#}"))
                    }
                };
                if let Some(j) = jobs().get_mut(&job2) {
                    j.state = state;
                    j.ended = Some(Instant::now());
                }
            });
            Ok(ok_json(json!({ "job": job })))
        }
        ("GET", ["jobs", job]) => {
            let jobs = jobs();
            let Some(j) = jobs.get(*job) else { return Ok(err(404, "no such job")) };
            let seconds = j.ended.unwrap_or_else(Instant::now).duration_since(j.started).as_secs();
            Ok(ok_json(match &j.state {
                JobState::Working => json!({ "state": "working", "seconds": seconds }),
                JobState::Done(_) => json!({ "state": "done", "seconds": seconds }),
                JobState::Failed(e) => json!({ "state": "failed", "seconds": seconds, "error": e }),
            }))
        }
        // The files of a finished download: `nxsave-<title>/…` and
        // `nxdevice-<title>/…` (other files of the game are left out).
        ("GET", ["jobs", job, "file"]) => {
            let path = match jobs().get(*job).map(|j| &j.state) {
                Some(JobState::Done(p)) => p.clone(),
                Some(_) => return Ok(err(409, "not ready")),
                None => return Ok(err(404, "no such job")),
            };
            Ok(Resp { status: 200, content_type: "application/zip", body: std::fs::read(path)? })
        }
        // The Switch's saves become a new version of the game: checked
        // against the cloud now, then queued here and uploaded in the
        // background.
        ("POST", ["games", title, "snapshots"]) => {
            let title = title_of(title)?;
            // The Switches that reach the cloud themselves get the new version in their outbox.
            crate::consoles::mark_changed();
            let files = unpack_from_switch(req.body, title)?;
            if files.is_empty() {
                return Ok(err(400, "no save files"));
            }
            // `backup`: the Switch's saves are about to be overwritten by a
            // download (the user chose the cloud's in a conflict). Kept as a
            // side version, like a PC's "pre-restore" copy: in the history,
            // never the newest version, never a conflict.
            let backup = flag(req.query, "backup");
            // `force`: on top of the newest version, whatever it is (the user
            // chose to keep the Switch's, or took a version onto the Switch).
            let force = flag(req.query, "force");
            // `fork` (protocol 3, the Switch's "back up"): on top of `parent`
            // even when the cloud moved on; the line then has two newest
            // versions instead of the upload being refused.
            let fork = flag(req.query, "fork");
            let user = match user_of(device, query_param(req.query, "user").as_deref()) {
                Ok(u) => u,
                Err(r) => return Ok(r),
            };
            // What the saves were taken from (protocol 3, after the Switch
            // took a version): that version, its line, and how.
            let taken = match query_param(req.query, "from").filter(|f| !f.is_empty()) {
                Some(id) if is_id(&id) => Some(id),
                Some(_) => return Ok(err(400, "bad id")),
                None => None,
            };
            let taken_line = query_param(req.query, "fromLine").filter(|l| !l.is_empty());
            if taken_line.as_deref().is_some_and(|l| !is_line(l)) {
                return Ok(err(400, "bad line"));
            }
            let cloud = cloud(&cfg)?;
            let name = query_param(req.query, "name").filter(|n| !n.trim().is_empty()).unwrap_or_else(|| format!("{title:016X}"));
            // A game only the Switch has: defined in the cloud, so emulators
            // on other devices find it by title id.
            let (card, new_game) = match game_key(&cfg, title)? {
                Some((k, _)) => (k, None),
                None => {
                    let cg = switch_def(title, name.clone());
                    (cg.key.clone(), Some(cg))
                }
            };
            let key = key_for(device, &card, user);
            if let Some(u) = user {
                // The player's line on the game's card, named for the
                // player, of the Switch's kind (only Switches continue it
                // by themselves); made (with the card, for a game only the
                // Switch has) when this is the first version. Before the
                // game's definition is written, so that the card is the
                // Switch's whether or not the cloud is upgraded on the way.
                cloud.describe_new_line(&key, &user_line(device, u).1, "switch");
                cloud.place_to_write(&key, Some(&switch_def(title, name.clone())), false)?;
            }
            if let Some(cg) = &new_game {
                cloud.put_game(cg)?;
                savelib::remember(&cfg, cg);
            }
            // The newest version as it is now (the Switch's list may be
            // older), counting versions this PC hasn't uploaded yet (read
            // first: one uploaded meanwhile is then in both).
            let waiting = pending(&key);
            let line = cloud.open(&key)?;
            let listed = crate::cloud::client::summaries(&line.view);
            remember_head(&cfg, &key, sync::mainline_head(&listed));
            let mut all = listed;
            for p in waiting {
                if !all.iter().any(|s| s.id == p.id) {
                    all.push(p);
                }
            }
            let head = sync::mainline_head(&all);
            let asked = query_param(req.query, "parent").filter(|p| !p.is_empty());
            let forked = fork && head.as_ref().is_some_and(|h| asked.as_deref() != Some(h.id.as_str()));
            let parent = if backup || fork {
                asked
            } else if force {
                head.as_ref().map(|h| h.id.clone())
            } else {
                match &head {
                    Some(h) if asked.as_deref() != Some(h.id.as_str()) => {
                        return Ok(Resp {
                            status: 409,
                            content_type: "application/json",
                            body: json!({ "error": "the cloud has a newer version", "head": h }).to_string().into_bytes(),
                        });
                    }
                    _ => asked,
                }
            };
            let trigger = match (backup, &taken) {
                (true, _) => Trigger::PreRestore,
                (false, Some(_)) => Trigger::Restore,
                (false, None) => Trigger::SyncNow,
            };
            let origin = taken.as_ref().map(|id| {
                let from_line = taken_line.clone().unwrap_or_else(|| line.place.line.clone());
                let how = match query_param(req.query, "how").as_deref() {
                    Some("convert") => {
                        crate::crosssaves::rule_for_ids(&[format!("nx:{title:016X}")], "switch").map_or("convert".to_string(), |r| format!("convert:{}", r.id))
                    }
                    _ if from_line != line.place.line => "copy".to_string(),
                    _ => "restore".to_string(),
                };
                crate::cloud::v2::Origin { game: line.place.game.clone(), line: from_line, snapshot: id.clone(), how, extra: Default::default() }
            });
            let (id, name) = device_tuple(device);
            // The game version that wrote the saves, for games whose rule says how.
            let version = crate::crosssaves::files_version(&[format!("nx:{title:016X}")], "switch", &files, &Default::default());
            // The title is a game of this PC that shares another version's
            // line through bindings: the Switch's files go there under that
            // line's paths, the ones the bindings don't name stay out, and
            // that line's other platform's files go along from the version
            // these files were made from (crate::join).
            let (files, carried) = match cfg.game(&key).filter(|g| !g.bind.is_empty()) {
                None => (files, Vec::new()),
                Some(g) if crate::bind::converts(&g.bind) => return Ok(err(403, CONVERTED_HERE)),
                Some(g) => {
                    let mut mapped: Vec<(String, Vec<u8>)> =
                        files.into_iter().filter_map(|(p, d)| crate::bind::to_canon(&g.bind, &p).map(|c| (c, d))).collect();
                    if mapped.is_empty() {
                        return Ok(err(400, "no save files"));
                    }
                    let (refs, content) = sync::carried_for(&cloud, g, &line, parent.as_deref())?;
                    mapped.extend(content);
                    (mapped, refs)
                }
            };
            // A backup the cloud already holds isn't stored twice. One that
            // misses a pack holds nothing, and one put aside a while ago
            // doesn't stay long enough any more: the new one says which that
            // is, as on a PC ([`retention::put_aside_before`]).
            let hash = match carried.is_empty() {
                true => snapshot::files_hash(&files),
                false => {
                    let mut entries: Vec<snapshot::FileEntry> = files
                        .iter()
                        .map(|(path, data)| snapshot::FileEntry {
                            path: path.clone(),
                            size: data.len() as u64,
                            hash: blake3::hash(data).to_hex().to_string(),
                            mtime: 0,
                        })
                        .collect();
                    entries.extend(carried.iter().map(|f| snapshot::FileEntry { path: f.path.clone(), size: f.size, hash: f.hash.clone(), mtime: f.mtime }));
                    snapshot::content_hash(&entries)
                }
            };
            let used = |s: &SnapshotSummary| retention::put_aside_before(s.side, s.created_at, Utc::now());
            let same = || all.iter().filter(|s| backup && !s.incomplete && s.content_hash == hash);
            if let Some(same) = same().find(|s| !used(s)) {
                return Ok(ok_json(json!({ "id": same.id, "key": card, "existing": true })));
            }
            let origin = same().next().map(|s| crate::cloud::v2::Origin::again(&line.place.game, &line.place.line, &s.id)).or(origin);
            let meta = sync::queue_files_carrying(
                &line,
                &sync::Foreign {
                    key: &key,
                    files: &files,
                    trigger,
                    parent,
                    over_all: force,
                    device: (&id, &name),
                    platform: "console:switch",
                    comment: "",
                    game_version: version,
                    origin,
                },
                &carried,
            )?;
            if user.is_some() {
                // The card may have a new line now.
                hub(&cfg).cards.remove(&card);
            }
            upload_in_background();
            Ok(ok_json(json!({ "id": meta.id, "key": card, "pending": true, "forked": forked })))
        }
        _ => Ok(err(404, "not found")),
    }
}

/// Which files of a snapshot belong to the Switch game `title`: below one of
/// its two roots, by a path that stays there (no `..`, no drive, no empty
/// part), whichever side made the zip.
fn is_switch_path(path: &str, title: u64) -> bool {
    let mut parts = path.split('/');
    let root = parts.next().unwrap_or("");
    let rest: Vec<&str> = parts.collect();
    switch::parse_root(root).is_some_and(|(_, t)| t == title)
        && !rest.is_empty()
        && rest.iter().all(|c| !c.is_empty() && *c != "." && *c != ".." && !c.contains([':', '\\']))
}

/// One zip entry, but no more than `room` bytes of it: what an entry says of
/// its own size is not trusted, and a few bytes may inflate to gigabytes.
fn read_entry(e: &mut impl Read, room: usize) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    e.take(room as u64 + 1).read_to_end(&mut data)?;
    if data.len() > room {
        bail!("too large");
    }
    Ok(data)
}

/// The Switch game's files out of the zips of a version (each file as
/// `files/<path>` in one of them), as one zip for the Switch. `binds`: the
/// bindings of the game the title is on this PC; the line's files are then
/// under its paths, and go to the Switch under the Switch's.
fn repack_for_switch(zips: &[std::path::PathBuf], title: u64, binds: &[crate::bind::Bind]) -> Result<Vec<u8>> {
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut total = 0usize;
    for zip in zips {
        let mut src = zip::ZipArchive::new(std::fs::File::open(zip)?)?;
        for i in 0..src.len() {
            let mut e = src.by_index(i)?;
            let Some(path) = e.name().strip_prefix("files/").map(str::to_string) else { continue };
            let path = match binds.is_empty() {
                true => path,
                false => match crate::bind::to_local(binds, &path) {
                    Some(own) => own,
                    None => continue,
                },
            };
            if e.is_dir() || !is_switch_path(&path, title) {
                continue;
            }
            // As much as the Switch may upload.
            let data = read_entry(&mut e, MAX_UPLOAD - total)?;
            total += data.len();
            out.start_file(path, opts)?;
            out.write_all(&data)?;
        }
    }
    Ok(out.finish()?.into_inner())
}

fn unpack_from_switch(body: &[u8], title: u64) -> Result<Vec<(String, Vec<u8>)>> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(body)).context("not a zip")?;
    let mut files = Vec::new();
    let mut total = 0usize;
    for i in 0..z.len() {
        let mut e = z.by_index(i)?;
        if e.is_dir() {
            continue;
        }
        let name = e.name().replace('\\', "/");
        if !is_switch_path(&name, title) {
            bail!("unexpected file in the upload: {name}");
        }
        let data = read_entry(&mut e, MAX_UPLOAD - total)?;
        total += data.len();
        files.push((name, data));
    }
    Ok(files)
}

// ---------------------------------------------------------------------------
// Server
//
// Anyone on the local network can reach the port, paired or not, so the
// server is small and strict: the Switch sends one request per connection
// (`Connection: close`, a body with `Content-Length`) and reads the answer
// to the end. Only so many connections are served at once, and from one
// address; one that stalls is closed; the token is checked from the headers
// before any of the body is read; and a body is read only up to what its
// request may send.

/// A connection that sends or takes nothing for this long is closed (the
/// Switch waits 60 s for an answer).
static IO_TIMEOUT_MS: AtomicU64 = AtomicU64::new(30_000);

fn io_timeout() -> Duration {
    Duration::from_millis(IO_TIMEOUT_MS.load(Ordering::SeqCst))
}

/// Tests: close idle connections sooner.
#[doc(hidden)]
pub fn set_io_timeout(t: Duration) {
    IO_TIMEOUT_MS.store(t.as_millis() as u64, Ordering::SeqCst);
}

pub struct Server {
    stop: Arc<AtomicBool>,
    pub port: u16,
    pub fingerprint: String,
}

impl Server {
    pub fn stop(&self) {
        if !self.stop.swap(true, Ordering::SeqCst) {
            // Wake the accept loop, so it lets go of the port.
            let _ = TcpStream::connect_timeout(&(std::net::Ipv4Addr::LOCALHOST, self.port).into(), Duration::from_secs(1));
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Start listening on the local network (HTTPS on [`PORT`], discovery on
/// [`DISCOVERY_PORT`]).
pub fn start(log: impl Fn(String) + Send + Sync + 'static) -> Result<Server> {
    let server = listen("0.0.0.0", PORT, log)?;
    {
        let (stop, fp2) = (server.stop.clone(), server.fingerprint.clone());
        std::thread::spawn(move || {
            let Ok(sock) = std::net::UdpSocket::bind(("0.0.0.0", DISCOVERY_PORT)) else { return };
            let _ = sock.set_read_timeout(Some(Duration::from_secs(1)));
            let mut buf = [0u8; 64];
            while !stop.load(Ordering::SeqCst) {
                if let Ok((n, from)) = sock.recv_from(&mut buf) {
                    if &buf[..n] == DISCOVER {
                        let name = config::load().map(|c| c.device.name).unwrap_or_default();
                        let reply = json!({ "app": "ludonimbus", "name": name, "port": PORT, "fingerprint": fp2 }).to_string();
                        let _ = sock.send_to(reply.as_bytes(), from);
                    }
                }
            }
        });
    }
    Ok(server)
}

/// The HTTPS side of [`start`], on any address (tests: a free port on
/// 127.0.0.1).
#[doc(hidden)]
pub fn listen(host: &str, port: u16, log: impl Fn(String) + Send + Sync + 'static) -> Result<Server> {
    let (cert, key, fp) = identity()?;
    let tls = tls_config(&cert, &key)?;
    let listener = TcpListener::bind((host, port)).map_err(|e| anyhow!("could not listen on port {port}: {e}"))?;
    let port = listener.local_addr()?.port();
    let stop = Arc::new(AtomicBool::new(false));
    let log: Log = Arc::new(log);
    *LOG.lock().unwrap_or_else(|e| e.into_inner()) = Some(log.clone());
    // Versions a Switch left here before the PC was closed.
    upload_in_background();
    let stopping = stop.clone();
    std::thread::spawn(move || {
        let slots = Arc::new(Mutex::new(Slots::default()));
        for conn in listener.incoming() {
            if stopping.load(Ordering::SeqCst) {
                break;
            }
            let Ok(tcp) = conn else {
                // Out of sockets or the like: don't spin.
                std::thread::sleep(Duration::from_millis(100));
                continue;
            };
            // Over the limit: closed at once, nothing read.
            let Some(slot) = tcp.peer_addr().ok().and_then(|a| Slot::take(&slots, a.ip())) else { continue };
            let (tls, log) = (tls.clone(), log.clone());
            let _ = std::thread::Builder::new().name("nx-connection".into()).spawn(move || {
                let _slot = slot;
                serve(tcp, tls, &log);
            });
        }
    });
    Ok(Server { stop, port, fingerprint: fp })
}

fn tls_config(cert_pem: &[u8], key_pem: &[u8]) -> Result<Arc<rustls::ServerConfig>> {
    use rustls::pki_types::pem::PemObject;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer};
    let cert = CertificateDer::from_pem_slice(cert_pem).map_err(|e| anyhow!("the certificate can't be read: {e:?}"))?;
    let key = PrivateKeyDer::from_pem_slice(key_pem).map_err(|e| anyhow!("the private key can't be read: {e:?}"))?;
    let mut config = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()?
        .with_no_client_auth()
        .with_single_cert(vec![cert], key)?;
    // The Switch opens a new connection for every request and never resumes one.
    config.send_tls13_tickets = 0;
    Ok(Arc::new(config))
}

/// Connections being served: in all, and from each address.
#[derive(Default)]
struct Slots {
    all: usize,
    by_host: HashMap<IpAddr, usize>,
}

/// One connection's place among the [`Slots`], given back when it ends.
struct Slot {
    slots: Arc<Mutex<Slots>>,
    host: IpAddr,
}

impl Slot {
    fn take(slots: &Arc<Mutex<Slots>>, host: IpAddr) -> Option<Slot> {
        let mut s = slots.lock().unwrap_or_else(|e| e.into_inner());
        let from_host = s.by_host.get(&host).copied().unwrap_or(0);
        if s.all >= MAX_CONNECTIONS || from_host >= MAX_PER_HOST {
            return None;
        }
        s.all += 1;
        s.by_host.insert(host, from_host + 1);
        Some(Slot { slots: slots.clone(), host })
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut s = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        s.all -= 1;
        match s.by_host.get(&self.host).copied() {
            Some(n) if n > 1 => {
                s.by_host.insert(self.host, n - 1);
            }
            _ => {
                s.by_host.remove(&self.host);
            }
        }
    }
}

/// One connection: the TLS handshake, one request, its answer.
fn serve(tcp: TcpStream, tls: Arc<rustls::ServerConfig>, log: &Log) {
    let _ = tcp.set_read_timeout(Some(io_timeout()));
    let _ = tcp.set_write_timeout(Some(io_timeout()));
    let _ = tcp.set_nodelay(true);
    let Ok(conn) = rustls::ServerConnection::new(tls) else { return };
    let mut s = rustls::StreamOwned::new(conn, tcp);
    let Ok(unread) = exchange(&mut s, log) else { return };
    s.conn.send_close_notify();
    let _ = s.flush();
    if unread {
        linger(&mut s.sock);
    }
}

/// After an answer sent before the body was read (a refusal): take what the
/// client still sends for a moment, so that closing doesn't reset the
/// connection before it has read the answer.
fn linger(tcp: &mut TcpStream) {
    let _ = tcp.shutdown(std::net::Shutdown::Write);
    let _ = tcp.set_read_timeout(Some(Duration::from_secs(1)));
    let until = Instant::now() + Duration::from_secs(2);
    let mut left = 4 * 1024 * 1024usize;
    let mut buf = [0u8; 16 * 1024];
    while left > 0 && Instant::now() < until {
        match tcp.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => left = left.saturating_sub(n),
        }
    }
}

/// The parts of a request's head that matter here.
struct Head {
    method: String,
    target: String,
    auth: Option<String>,
    length: usize,
    /// `Expect: 100-continue`: the client waits for a go-ahead before the body.
    wants_continue: bool,
}

/// Read one request and answer it. `Ok(true)` when the answer went out
/// before the body was read.
fn exchange<S: Read + Write>(s: &mut S, log: &Log) -> std::io::Result<bool> {
    // The handshake and the headers come within the time one idle read may take.
    let deadline = Instant::now() + io_timeout();
    let (raw, mut body) = read_head(s, deadline)?;
    let head = match parse_head(&raw) {
        Ok(h) => h,
        Err(resp) => {
            write_resp(s, &resp)?;
            return Ok(true);
        }
    };
    let (path, query) = head.target.split_once('?').unwrap_or((&head.target, ""));
    let (resp, unread) = match gate(&head.method, path, head.auth.as_deref()) {
        Err(r) => (r, head.length > body.len()),
        Ok((_, limit)) if head.length > limit => (err(413, "too large"), true),
        Ok((device, _)) => {
            if head.wants_continue && body.len() < head.length {
                s.write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
                s.flush()?;
            }
            // Without a token, the small body comes as quickly as the headers.
            read_body(s, &mut body, head.length, device.is_none().then_some(deadline))?;
            let req = Req { method: &head.method, path, query, auth: head.auth.as_deref(), body: &body };
            (answer(&req, device.as_ref()), false)
        }
    };
    let why = if resp.status >= 400 && resp.status != 409 {
        let text = serde_json::from_slice::<Value>(&resp.body).ok().and_then(|v| v["error"].as_str().map(str::to_string));
        text.map(|t| format!(": {}", t.chars().take(300).collect::<String>())).unwrap_or_default()
    } else {
        String::new()
    };
    log(format!("{} {path} → {}{why}", head.method, resp.status));
    write_resp(s, &resp)?;
    Ok(unread)
}

/// Read up to the blank line that ends the headers. What came after it is
/// the start of the body.
fn read_head<S: Read>(s: &mut S, deadline: Instant) -> std::io::Result<(Vec<u8>, Vec<u8>)> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let n = s.read(&mut chunk)?;
        if n == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        let from = buf.len().saturating_sub(3);
        buf.extend_from_slice(&chunk[..n]);
        if let Some(i) = buf[from..].windows(4).position(|w| w == b"\r\n\r\n") {
            let end = from + i;
            if end > MAX_HEAD {
                return Err(std::io::ErrorKind::InvalidData.into());
            }
            let rest = buf.split_off(end + 4);
            buf.truncate(end);
            return Ok((buf, rest));
        }
        if buf.len() > MAX_HEAD {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        if Instant::now() > deadline {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
    }
}

fn parse_head(raw: &[u8]) -> Result<Head, Resp> {
    let bad = || err(400, "bad request");
    let text = std::str::from_utf8(raw).map_err(|_| bad())?;
    let mut lines = text.split("\r\n");
    let first: Vec<&str> = lines.next().unwrap_or("").split(' ').collect();
    let &[method, target, version] = first.as_slice() else { return Err(bad()) };
    if method.is_empty() || !target.starts_with('/') || !version.starts_with("HTTP/1.") {
        return Err(bad());
    }
    let mut head = Head { method: method.to_string(), target: target.to_string(), auth: None, length: 0, wants_continue: false };
    let mut length = None;
    for line in lines {
        let (name, value) = line.split_once(':').ok_or_else(bad)?;
        let value = value.trim();
        if name.eq_ignore_ascii_case("content-length") {
            let n = value.parse::<usize>().map_err(|_| bad())?;
            if length.is_some_and(|l| l != n) {
                return Err(bad());
            }
            length = Some(n);
        } else if name.eq_ignore_ascii_case("transfer-encoding") {
            return Err(err(411, "send the body with a Content-Length"));
        } else if name.eq_ignore_ascii_case("authorization") {
            head.auth = Some(value.to_string());
        } else if name.eq_ignore_ascii_case("expect") {
            head.wants_continue = value.eq_ignore_ascii_case("100-continue");
        }
    }
    head.length = length.unwrap_or(0);
    Ok(head)
}

/// The rest of a body of `length` bytes, the start of which may have come
/// with the headers. `deadline`: when all of it must be there.
fn read_body<S: Read>(s: &mut S, body: &mut Vec<u8>, length: usize, deadline: Option<Instant>) -> std::io::Result<()> {
    body.truncate(length);
    body.reserve_exact(length - body.len());
    let mut chunk = vec![0u8; 64 * 1024];
    while body.len() < length {
        if deadline.is_some_and(|d| Instant::now() > d) {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        let want = (length - body.len()).min(chunk.len());
        let n = s.read(&mut chunk[..want])?;
        if n == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        body.extend_from_slice(&chunk[..n]);
    }
    Ok(())
}

fn write_resp<S: Write>(s: &mut S, r: &Resp) -> std::io::Result<()> {
    let reason = match r.status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        409 => "Conflict",
        411 => "Length Required",
        413 => "Payload Too Large",
        _ => "Internal Server Error",
    };
    let head = format!("HTTP/1.1 {} {reason}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", r.status, r.content_type, r.body.len());
    s.write_all(head.as_bytes())?;
    s.write_all(&r.body)?;
    s.flush()
}

/// This PC's address on the local network (for typing it on the Switch).
pub fn local_address() -> Option<String> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    // No packet is sent: this only picks the interface of the default route.
    s.connect("192.0.2.1:9").ok()?;
    Some(s.local_addr().ok()?.ip().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprints_and_paths() {
        let ck = rcgen::generate_simple_self_signed(vec!["x".to_string()]).unwrap();
        let fp = fingerprint(ck.cert.pem().as_bytes()).unwrap();
        assert_eq!(fp, hex(&Sha256::digest(ck.cert.der())));
        let t = 0x0100_7700_08DD_8000;
        assert!(is_switch_path("nxsave-0100770008dd8000/save.bin", t));
        assert!(is_switch_path("nxdevice-0100770008dd8000/x", t));
        assert!(!is_switch_path("nxsave-0100000000010000/x", t));
        assert!(!is_switch_path("appdata/x", t));
        assert!(title_of("0100770008dd8000").is_ok() && title_of("nope").is_err());
        // Paths that would leave the game's folder, or name none.
        for bad in [
            "nxsave-0100770008dd8000/../../evil.dll",
            "nxsave-0100770008dd8000/a/../../x",
            "nxsave-0100770008dd8000/./x",
            "nxsave-0100770008dd8000//x",
            "nxsave-0100770008dd8000/C:/x",
            "nxsave-0100770008dd8000/a\\..\\x",
            "nxsave-0100770008dd8000",
            "nxsave-0100770008dd8000/",
        ] {
            assert!(!is_switch_path(bad, t), "{bad}");
        }
    }

    fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, data) in files {
            z.start_file(*name, opts).unwrap();
            z.write_all(data).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    #[test]
    fn uploads_are_bounded_by_what_they_inflate_to() {
        let t = 0x0100_7700_08DD_8000;
        let ok = zip_of(&[("nxsave-0100770008dd8000/save.bin", b"rank 50")]);
        assert_eq!(unpack_from_switch(&ok, t).unwrap()[0].1, b"rank 50");
        // Eight megabytes of zeros are a few kilobytes in the zip: reading
        // stops at the room left, whatever the entry says.
        let bomb = zip_of(&[("nxsave-0100770008dd8000/a", &vec![0u8; 8 << 20])]);
        assert!(bomb.len() < 64 * 1024);
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(bomb)).unwrap();
        let e = read_entry(&mut z.by_index(0).unwrap(), 1 << 20).unwrap_err();
        assert!(format!("{e:#}").contains("too large"), "{e:#}");
        assert_eq!(read_entry(&mut z.by_index(0).unwrap(), 8 << 20).unwrap().len(), 8 << 20);
        let sneaky = zip_of(&[("nxsave-0100770008dd8000/../../evil.dll", b"x")]);
        assert!(unpack_from_switch(&sneaky, t).is_err());
    }

    fn head_of(text: &str) -> Result<Head, u16> {
        parse_head(text.as_bytes()).map_err(|r| r.status)
    }

    #[test]
    fn request_heads() {
        let h = head_of("POST /nx/v1/games/0100770008dd8000/snapshots?parent=01J HTTP/1.1\r\nHost: pc:47716\r\nConnection: close\r\nContent-Type: application/zip\r\nContent-Length: 1234\r\nAuthorization: Bearer abc").ok().unwrap();
        assert_eq!(
            (h.method.as_str(), h.target.as_str(), h.length, h.auth.as_deref()),
            ("POST", "/nx/v1/games/0100770008dd8000/snapshots?parent=01J", 1234, Some("Bearer abc"))
        );
        assert_eq!(head_of("GET /nx/v1/hello HTTP/1.1").ok().unwrap().length, 0);
        assert_eq!(head_of("GET /nx/v1/hello HTTP/1.1\r\nTransfer-Encoding: chunked").err(), Some(411));
        assert_eq!(head_of("GET /nx/v1/hello HTTP/1.1\r\nContent-Length: 1\r\nContent-Length: 2").err(), Some(400));
        assert_eq!(head_of("GET /nx/v1/hello HTTP/1.1\r\nContent-Length: -1").err(), Some(400));
        assert_eq!(head_of("GET nx/v1/hello HTTP/1.1").err(), Some(400));
        assert_eq!(head_of("GET /nx/v1/hello").err(), Some(400));
        assert_eq!(head_of("GET /nx/v1/hello HTTP/1.1\r\nno colon").err(), Some(400));
    }

    #[test]
    fn heads_and_bodies_are_read_within_bounds() {
        let far = Instant::now() + Duration::from_secs(60);
        let (head, rest) = read_head(&mut &b"GET / HTTP/1.1\r\nA: b\r\n\r\nbody"[..], far).unwrap();
        assert_eq!((head.as_slice(), rest.as_slice()), (&b"GET / HTTP/1.1\r\nA: b"[..], &b"body"[..]));
        // Endless headers are cut off, not collected.
        let endless = vec![b'a'; MAX_HEAD * 4];
        assert!(read_head(&mut endless.as_slice(), far).is_err());
        assert!(read_head(&mut &b"GET / HTTP/1.1\r\n"[..], far).is_err(), "closed early");
        let mut body = b"bo".to_vec();
        read_body(&mut &b"dy and more"[..], &mut body, 4, None).unwrap();
        assert_eq!(body, b"body");
        let mut body = Vec::new();
        assert!(read_body(&mut &b"sho"[..], &mut body, 4, None).is_err(), "shorter than it said");
    }

    /// Turning direct access off and removing a Switch drop this PC's copy of
    /// the Google Drive sign-in made for it, and only that one.
    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn a_switchs_google_sign_in_is_forgotten_here() {
        use crate::cloud::secrets;
        let mut env = crate::paths::TestEnv::new();
        let tmp = tempfile::tempdir().unwrap();
        env.set("LUDONIMBUS_HOME", tmp.path());
        // In the system's credential store: ids nobody else uses, cleared below.
        let ids: Vec<String> = ["a", "b"].iter().map(|n| format!("test-{n}-{}", ulid::Ulid::new())).collect();
        struct Clear<'a>(&'a [String]);
        impl Drop for Clear<'_> {
            fn drop(&mut self) {
                for id in self.0 {
                    let _ = secrets::clear(&google_key(id));
                }
            }
        }
        let _clear = Clear(&ids);
        let (a, b) = (ids[0].as_str(), ids[1].as_str());
        let sign_in = |id: &str| {
            let paired = json!({ "id": id, "name": "Switch", "tokenHash": "", "pairedAt": Utc::now(), "lastSeen": null, "users": [], "direct": true });
            update_devices(|list| list.push(serde_json::from_value(paired).unwrap())).unwrap();
            secrets::store(&google_key(id), "refresh-token").unwrap();
        };
        sign_in(a);
        sign_in(b);

        set_direct(a, false).unwrap();
        assert!(!has_google(a) && has_google(b));
        set_direct(b, true).unwrap();
        assert!(has_google(b), "kept while direct access is on");
        remove_device(b).unwrap();
        assert!(!has_google(b));
        assert_eq!(devices().iter().map(|d| d.id.as_str()).collect::<Vec<_>>(), [a]);
    }
}
