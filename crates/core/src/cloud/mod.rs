//! Cloud storage.
//!
//! Layout 2 (docs/archive/plan-v2.md, section 3; same for every kind of cloud):
//! ```text
//! <root>/format.json
//! <root>/library/<game id>.json                    game records
//! <root>/devices/<device-id>.json
//! <root>/games/<folder>/saves/<line>/<ULID>.json   manifests (+ pins, index.json, trash/)
//! <root>/games/<folder>/packs/<pack>.zip           their content
//! <root>/games/<folder>/game.json                  the save rules, as 0.6 wrote them
//! <root>/games/<folder>/snapshots/<ULID>.zip       (+ .json) what 0.6 wrote, left where it is
//! <root>/games/<folder>/playtime/<device-id>.json
//! <root>/games/<folder>/achievements/<device-id>.json (+ schema.json)
//! <root>/games/<folder>/screenshots/<device-id>/<name>.jpg (+ thumbnails/)
//! <root>/games/<folder>/art/art.json               (+ the images)
//! ```
//!
//! Every backend, Google Drive included, only implements the small
//! path-based [`store::Store`] trait. [`Cloud`] is what the program talks
//! to: the store, the layout on top of it ([`saves`], [`library`],
//! [`upgrade`]) and what this device remembers of it. Data that is not a
//! save snapshot (playtime, screenshots, ...) goes through [`Cloud::files`],
//! in the folders [`gamedata`] says: all of the game's to read, one to write.
//!
//! [`repo::Repo`] and [`CloudProvider`] are the layout of 0.6, kept as it
//! was: tests use them to act as a device that has not been updated.

pub mod baidu;
pub mod cached;
pub mod client;
pub mod decide;
pub mod gamedata;
pub mod gdrive;
pub mod library;
pub mod line;
pub mod local;
pub mod memory;
pub mod migrate;
pub mod oauth;
pub mod packs;
pub mod part;
pub mod quark;
pub mod repo;
pub mod retention;
pub mod retry;
pub mod s3;
pub mod saves;
pub mod secrets;
pub mod store;
pub mod upgrade;
pub mod v2;
pub mod webdav;
pub mod flaky;
pub mod whose;

use crate::config::{self, AppConfig, CloudConfig, GameEntry};
use crate::snapshot::{SnapshotMeta, SnapshotSummary};
use crate::state;
use anyhow::{anyhow, bail, Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;
use store::Store;
use ts_rs::TS;

pub use client::{is_device_line, own_line_id, wanted_line, CardVersion, Cloud, LineSpot, OpenLine};

/// The cloud cannot be reached right now (offline, timeout, folder missing).
#[derive(Debug)]
pub struct Unavailable(pub String);

impl std::fmt::Display for Unavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", crate::tr!("云端暂时无法访问：{}", "The cloud can't be reached right now: {}", self.0))
    }
}
impl std::error::Error for Unavailable {}

/// No cloud provider configured.
#[derive(Debug)]
pub struct NotConfigured;

impl std::fmt::Display for NotConfigured {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", crate::tr!("还没有连接云盘", "No cloud connected yet"))
    }
}
impl std::error::Error for NotConfigured {}

pub fn is_unavailable(e: &anyhow::Error) -> bool {
    e.chain().any(|c| c.downcast_ref::<Unavailable>().is_some())
}

pub fn is_not_configured(e: &anyhow::Error) -> bool {
    e.chain().any(|c| c.downcast_ref::<NotConfigured>().is_some())
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub os: String,
    pub app_version: String,
    pub last_seen: DateTime<Utc>,
    /// The newest cloud layout this device's Ludonimbus knows; 0 in a record
    /// written by 0.6.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub layout: u32,
    /// The save lines this device syncs, and where it is on each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub installs: Vec<DeviceInstall>,
    /// What kind of device it is, from its hardware ([`crate::handheld::device_kind`]):
    /// "desktop", "laptop", "handheld", "deck" or "switch". Records of older
    /// versions don't say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub kind: Option<String>,
    /// Fields a newer version wrote that this one doesn't know: kept as they
    /// are when this version rewrites the record (renaming another device).
    #[serde(flatten)]
    #[ts(skip)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// One game on a device, as other devices need to know it: retention keeps
/// the snapshot each device synced last ([`retention::DeviceBase`]).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
pub struct DeviceInstall {
    /// Id of the game record.
    pub game: String,
    pub line: String,
    /// The folder the line is written to: what names the line for good.
    pub dir: String,
    /// The snapshot this device synced last, and when.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub synced: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub synced_at: Option<DateTime<Utc>>,
    /// What the game runs on there ([`crate::sync::platform`]), so other
    /// devices can show who is on a line with what.
    #[serde(skip_serializing_if = "String::is_empty")]
    #[ts(as = "Option<_>", optional)]
    pub platform: String,
    /// Which version of the game it is ([`v2::Line::def`],
    /// [`v2::Line::kind`]). Records of versions before 1.2 don't say.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub def: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub kind: Option<String>,
    /// The history it goes by there ([`v2::VersionAt::history`]). A device
    /// that doesn't say it has a Ludonimbus that can't leave a line two
    /// versions share.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub history: Option<String>,
    /// Its program, where only that tells its version from another
    /// ([`v2::Who::mark`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub program: Option<String>,
    /// Steam Cloud keeps its saves there, and Ludonimbus only stores
    /// versions of them ([`GameEntry::backup_only`]).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<_>", optional)]
    pub backup_only: bool,
    /// The snapshots versions waiting on that device take files from: kept
    /// for it like `synced`, until those versions are uploaded.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<_>", optional)]
    pub borrows: Vec<String>,
}

/// Game definition stored in the cloud so other devices can recognise it.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CloudGame {
    pub key: String,
    pub name: String,
    /// The name its sources know it by, when the user renamed it
    /// ([`GameEntry::title`]): other devices match its versions by it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default)]
    pub adapter: Option<String>,
    #[serde(default)]
    pub saves: Vec<String>,
    #[serde(default)]
    pub exclude: Vec<String>,
    #[serde(default)]
    pub wait_for: Vec<String>,
    #[serde(default)]
    pub roots: BTreeMap<String, String>,
    #[serde(default)]
    pub ludusavi_title: Option<String>,
    /// The library group the user chose, so other devices show the game
    /// in the same group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// What identifies the game on any platform (`nx:…`, `ludusavi:…`,
    /// `xbox:…`, `name:…`), so other devices can tell versions of the same
    /// game apart from other games (see [`crate::savelib`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ids: Vec<String>,
    /// The user's "same game as" link ([`GameEntry::game`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game: Option<String>,
    /// The user's corrections to its playtime ([`GameEntry::playtime_fix`]).
    #[serde(default, skip_serializing_if = "crate::config::PlaytimeFix::is_empty")]
    pub playtime_fix: crate::config::PlaytimeFix,
}

impl From<&GameEntry> for CloudGame {
    fn from(g: &GameEntry) -> Self {
        CloudGame {
            key: g.key.clone(),
            name: g.name.clone(),
            title: g.title.clone(),
            adapter: g.adapter.clone(),
            saves: g.saves.clone(),
            exclude: g.exclude.clone(),
            wait_for: g.wait_for.clone(),
            roots: g.roots.clone(),
            ludusavi_title: g.ludusavi_title.clone(),
            source: g.source.clone(),
            ids: crate::savelib::ids(g),
            game: g.game.clone(),
            playtime_fix: g.playtime_fix.clone(),
        }
    }
}

/// How long a deleted version stays in 「最近删除」 before it is purged.
pub const TRASH_DAYS: i64 = 30;

/// A version the user deleted: hidden from the history on every device and
/// restorable until it is purged [`TRASH_DAYS`] after `deleted_at`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
pub struct TrashedSnapshot {
    pub snapshot: SnapshotSummary,
    pub deleted_at: DateTime<Utc>,
    /// Name of the device it was deleted on.
    #[serde(default)]
    pub deleted_by: String,
    /// Why, when the user didn't delete it: `incomplete` for a version that
    /// missed a content pack nobody could put back
    /// ([`saves::retire`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct AccountInfo {
    pub label: String,
    pub used: Option<u64>,
    pub total: Option<u64>,
}

pub trait CloudProvider: Send + Sync {
    fn kind(&self) -> &'static str;
    fn account(&self) -> Result<AccountInfo>;
    fn list_snapshots(&self, game: &str) -> Result<Vec<SnapshotSummary>>;
    fn get_meta(&self, game: &str, id: &str) -> Result<SnapshotMeta>;
    fn upload(&self, meta: &SnapshotMeta, zip: &Path) -> Result<()>;
    fn download(&self, game: &str, id: &str, dest: &Path) -> Result<()>;
    /// Delete a snapshot for good (retention of automatic snapshots).
    fn delete(&self, game: &str, id: &str) -> Result<()>;
    /// Move a snapshot to 「最近删除」: it disappears from the history on
    /// every device (older Ludonimbus versions included) but its files stay
    /// in the Ludonimbus folder until [`CloudProvider::purge`]. `by` is the
    /// device name shown next to it.
    fn trash(&self, game: &str, id: &str, by: &str) -> Result<()>;
    /// Snapshots in 「最近删除」, newest deletion first.
    fn list_trash(&self, game: &str) -> Result<Vec<TrashedSnapshot>>;
    /// Put a snapshot from 「最近删除」 back into the history.
    fn untrash(&self, game: &str, id: &str) -> Result<()>;
    /// Delete a snapshot in 「最近删除」 for good.
    fn purge(&self, game: &str, id: &str) -> Result<()>;
    /// Update comment / lock flag.
    fn update_meta(&self, meta: &SnapshotMeta) -> Result<()>;
    fn put_device(&self, device: &DeviceInfo) -> Result<()>;
    fn list_devices(&self) -> Result<Vec<DeviceInfo>>;
    fn put_game(&self, game: &CloudGame) -> Result<()>;
    fn list_games(&self) -> Result<Vec<CloudGame>>;
    /// The same cloud folder as path-based storage, for data that is not a
    /// save snapshot (playtime, screenshots, ...). Paths are relative to the
    /// Ludonimbus folder, e.g. `games/<key>/playtime/<device>.json`.
    fn files(&self) -> &dyn Store;
}

pub fn timeout(cfg: &AppConfig) -> Duration {
    Duration::from_secs(cfg.network_timeout_secs.max(3))
}

/// Open the configured cloud. `Ok(None)` when no cloud is configured.
pub fn open(cfg: &AppConfig) -> Result<Option<Cloud>> {
    match &cfg.cloud {
        CloudConfig::None => Ok(None),
        other => Ok(Some(Cloud::new(build_store(other, None, timeout(cfg))?, &cfg.device.id, &cfg.device.name).for_config(cfg))),
    }
}

/// Bring the connected cloud to the current layout if 0.6 wrote it, without
/// waiting for the first sync to do it. Does nothing when there is no cloud
/// or it is up to date; the app calls this in the background when it starts.
pub fn upgrade_if_needed(cfg: &AppConfig) -> Result<()> {
    match open(cfg)? {
        Some(cloud) => cloud.writable(),
        None => Ok(()),
    }
}

impl<T: Store + ?Sized> Store for Box<T> {
    fn kind(&self) -> &'static str {
        (**self).kind()
    }
    fn label(&self) -> String {
        (**self).label()
    }
    fn quota(&self) -> Result<(Option<u64>, Option<u64>)> {
        (**self).quota()
    }
    fn check(&self) -> Result<()> {
        (**self).check()
    }
    fn list(&self, dir: &str) -> Result<Vec<store::Entry>> {
        (**self).list(dir)
    }
    fn read(&self, path: &str) -> Result<Option<Vec<u8>>> {
        (**self).read(path)
    }
    fn download(&self, path: &str, dest: &Path) -> Result<()> {
        (**self).download(path, dest)
    }
    fn download_while(&self, path: &str, dest: &Path, go: &dyn Fn(u64) -> Result<()>) -> Result<()> {
        (**self).download_while(path, dest, go)
    }
    fn open_part(&self, path: &str, from: u64, len: Option<u64>) -> part::Opened {
        (**self).open_part(path, from, len)
    }
    fn stat(&self, path: &str) -> Option<Result<Option<store::Entry>>> {
        (**self).stat(path)
    }
    fn write(&self, path: &str, data: &[u8]) -> Result<()> {
        (**self).write(path, data)
    }
    fn upload(&self, path: &str, src: &Path) -> Result<()> {
        (**self).upload(path, src)
    }
    fn remove(&self, path: &str) -> Result<()> {
        (**self).remove(path)
    }
    fn cache_scope(&self) -> Option<String> {
        (**self).cache_scope()
    }
}

/// The user's own files in the connected cloud, outside Ludonimbus's
/// folder: game files already there, which a game backup points at instead
/// of uploading them again (docs/archive/plan-game-backup.md, section 10). Paths
/// start at the top of the drive: the folder above a local or synced folder,
/// the WebDAV address entered (Nutstore's too), the whole S3 bucket, the
/// whole Quark or Baidu drive. Of a Google Drive, only the files the user
/// picked ([`pick_google_files`]). All of it is only read.
pub fn outside_store(cfg: &AppConfig) -> Result<Box<dyn Store>> {
    use store::ReadOnly;
    let timeout = timeout(cfg);
    let secret = |missing: &str| -> Result<String> {
        secrets::load_for(&cfg.cloud)?.ok_or_else(|| anyhow!(crate::tr!("{missing}，请在设置里重新连接", "{missing}. Reconnect in Settings")))
    };
    Ok(match &cfg.cloud {
        CloudConfig::LocalFolder { path } => Box::new(ReadOnly(local::LocalFolder::new(path.parent().map(Path::to_path_buf).unwrap_or_else(|| path.clone())))),
        CloudConfig::WebDav { url, username, .. } => Box::new(ReadOnly(webdav::WebDav::new(
            url,
            username,
            &secret(&crate::tr!("找不到保存的 WebDAV 密码", "The saved WebDAV password is missing"))?,
            "",
            timeout,
        )?)),
        CloudConfig::S3 { endpoint, region, bucket, access_key_id, path_style, .. } => Box::new(ReadOnly(s3::S3::new(
            endpoint,
            region,
            bucket,
            "",
            access_key_id,
            &secret(&crate::tr!("找不到保存的 S3 Secret Key", "The saved S3 Secret Key is missing"))?,
            *path_style,
            timeout,
        )?)),
        CloudConfig::Quark { .. } => Box::new(ReadOnly(quark::Quark::whole_drive(crate::openlist::QUARK_MOUNT, timeout)?)),
        CloudConfig::BaiduOpenList { .. } => Box::new(ReadOnly(quark::Quark::whole_drive(crate::openlist::BAIDU_MOUNT, timeout)?)),
        CloudConfig::BaiduPan { app_key, secret_key, app_name, .. } => Box::new(ReadOnly(baidu_pan(app_key, secret_key, app_name, timeout)?.whole_drive())),
        CloudConfig::GoogleDrive { client_id, client_secret, folder, .. } => {
            Box::new(gdrive::PickedFiles::new(google_drive(client_id, client_secret, folder, timeout)?))
        }
        CloudConfig::None => return Err(anyhow!(NotConfigured)),
    })
}

/// Baidu Netdisk with the saved sign-in of a Baidu app.
fn baidu_pan(app_key: &str, secret_key: &str, app_name: &str, timeout: Duration) -> Result<baidu::BaiduPan> {
    let secret_key = baidu::saved_app_secret(app_key, secret_key)?;
    let client = baidu::BaiduClient::resolve(app_key, &secret_key, app_name).ok_or_else(|| {
        anyhow!(crate::tr!(
            "百度网盘缺少应用的 AppKey / SecretKey，请在设置里填写",
            "Baidu Netdisk is missing the app's AppKey / SecretKey. Enter them in Settings"
        ))
    })?;
    let token = baidu::load_token()?
        .ok_or_else(|| anyhow!(crate::tr!("百度网盘登录已失效，请在设置里重新连接", "The Baidu Netdisk sign-in has expired. Reconnect in Settings")))?;
    Ok(baidu::BaiduPan::new(client, baidu::Endpoints::default(), token, baidu::TokenSink::Keyring, timeout))
}

fn google_client(client_id: &str, client_secret: &str) -> Result<oauth::GoogleClient> {
    oauth::GoogleClient::resolve(client_id, client_secret)
        .ok_or_else(|| anyhow!(crate::tr!("Google Drive 缺少 OAuth Client ID，请在设置里填写", "Google Drive has no OAuth Client ID. Enter one in Settings")))
}

fn google_drive(client_id: &str, client_secret: &str, folder: &str, timeout: Duration) -> Result<gdrive::GoogleDrive> {
    let client = google_client(client_id, client_secret)?;
    let token = oauth::load_refresh_token()?
        .ok_or_else(|| anyhow!(crate::tr!("Google Drive 登录已失效，请在设置里重新连接", "The Google Drive sign-in has expired. Reconnect in Settings")))?;
    Ok(gdrive::GoogleDrive::new(client, token, folder.to_string(), timeout))
}

/// Let the user pick files of the connected Google Drive in the browser
/// ([`oauth::pick_files`]), for [`outside_store`] to read. Waits for them;
/// `cancel` stops.
pub fn pick_google_files(cfg: &AppConfig, wait: Duration, cancel: &AtomicBool) -> Result<Vec<gdrive::Picked>> {
    let CloudConfig::GoogleDrive { client_id, client_secret, folder, account } = &cfg.cloud else {
        bail!(crate::tr!("连接的不是 Google Drive", "The cloud connected isn't Google Drive"));
    };
    // The big screen's client can't open a browser; the desktop app's is in
    // the same Cloud project, so what is picked with it counts for both.
    let client = if oauth::GoogleClient::is_tv(client_id) { google_client("", "")? } else { google_client(client_id, client_secret)? };
    let drive = gdrive::PickedFiles::new(google_drive(client_id, client_secret, folder, timeout(cfg))?);
    let ids = oauth::pick_files(&client, account.as_deref(), wait, cancel)?;
    drive.picked(&ids)
}

/// Build a path-based store. `secret` overrides the saved password / key
/// (used to test new settings before saving them); clouds signed in to in
/// the browser (Google Drive, Baidu Netdisk) always use their saved sign-in.
pub fn build_store(cloud: &CloudConfig, secret: Option<&str>, timeout: Duration) -> Result<Box<dyn Store>> {
    let secret = |missing: &str| -> Result<String> {
        match secret {
            Some(s) => Ok(s.to_string()),
            None => secrets::load_for(cloud)?.ok_or_else(|| anyhow!(crate::tr!("{missing}，请在设置里重新连接", "{missing}. Reconnect in Settings"))),
        }
    };
    Ok(match cloud {
        CloudConfig::LocalFolder { path } => Box::new(flaky::Flaky(Box::new(local::LocalFolder::new(path.clone())))),
        CloudConfig::WebDav { url, username, folder } => Box::new(webdav::WebDav::new(
            url,
            username,
            &secret(&crate::tr!("找不到保存的 WebDAV 密码", "The saved WebDAV password is missing"))?,
            folder,
            timeout,
        )?),
        CloudConfig::S3 { endpoint, region, bucket, prefix, access_key_id, path_style } => Box::new(s3::S3::new(
            endpoint,
            region,
            bucket,
            prefix,
            access_key_id,
            &secret(&crate::tr!("找不到保存的 S3 Secret Key", "The saved S3 Secret Key is missing"))?,
            *path_style,
            timeout,
        )?),
        CloudConfig::BaiduPan { app_key, secret_key, app_name, .. } => Box::new(baidu_pan(app_key, secret_key, app_name, timeout)?),
        CloudConfig::Quark { folder } => Box::new(quark::Quark::open(folder, timeout)?),
        CloudConfig::BaiduOpenList { folder } => Box::new(quark::Quark::open_at(crate::openlist::BAIDU_MOUNT, folder, timeout)?),
        CloudConfig::GoogleDrive { client_id, client_secret, folder, .. } => Box::new(google_drive(client_id, client_secret, folder, timeout)?),
        CloudConfig::None => return Err(anyhow!(NotConfigured)),
    })
}

/// Test new store settings end to end: reach the folder, write a file, see it
/// in the listing, read it back and delete it.
pub fn probe(cloud: &CloudConfig, secret: Option<&str>, timeout: Duration) -> Result<AccountInfo> {
    probe_store(build_store(cloud, secret, timeout)?.as_ref())
}

/// The end-to-end write / list / read / delete test of [`probe`] on any store.
pub fn probe_store(store: &dyn Store) -> Result<AccountInfo> {
    store.check()?;
    let name = format!(".ludonimbus-test-{}", ulid::Ulid::new().to_string().to_lowercase());
    let data = format!("Ludonimbus connection test {}", Utc::now().to_rfc3339());
    store.write(&name, data.as_bytes()).context(crate::tr!("写入测试文件失败", "Couldn't write the test file"))?;
    let result = (|| -> Result<()> {
        let listed = store.list("").context(crate::tr!("列出文件夹失败", "Couldn't list the folder"))?;
        if !listed.iter().any(|e| e.name == name) {
            bail!(crate::tr!(
                "写入的测试文件没有出现在文件列表里，这个服务器可能不完全兼容",
                "The test file didn't show up in the folder listing; this server may not be fully compatible"
            ));
        }
        let back = store.read(&name).context(crate::tr!("读取测试文件失败", "Couldn't read the test file back"))?;
        if back.as_deref() != Some(data.as_bytes()) {
            bail!(crate::tr!(
                "读回来的测试文件内容不一致，这个服务器可能不完全兼容",
                "The test file read back differently; this server may not be fully compatible"
            ));
        }
        Ok(())
    })();
    let removed = store.remove(&name);
    result?;
    removed.context(crate::tr!("删除测试文件失败", "Couldn't delete the test file"))?;
    let (used, total) = store.quota().unwrap_or((None, None));
    Ok(AccountInfo { label: store.label(), used, total })
}

/// Sign in to Baidu Netdisk with the device-code flow and test access to the
/// app folder. `on_code` shows the code / QR code to the user (and opens the
/// browser). Nothing is saved.
pub fn baidu_sign_in(
    client: &baidu::BaiduClient,
    ep: &baidu::Endpoints,
    on_code: impl FnOnce(&baidu::DeviceCode),
    cancel: &std::sync::atomic::AtomicBool,
    timeout: Duration,
) -> Result<(baidu::Token, String, AccountInfo)> {
    let code = baidu::start_device(client, ep)?;
    on_code(&code);
    let token = baidu::poll_device(client, ep, &code, cancel)?;
    let name = baidu::user_info(ep, &token).map(|(n, _)| n).unwrap_or_else(|_| crate::tr!("百度网盘", "Baidu Netdisk"));
    let store = baidu::BaiduPan::new(client.clone(), ep.clone(), token, baidu::TokenSink::Memory, timeout);
    let account = probe_store(&store)?;
    Ok((store.token(), name, account))
}

/// Mount Quark in OpenList with the cookie of a signed-in browser, check
/// the Ludonimbus folder and switch to it. OpenList must be installed.
pub fn connect_quark(cookie: &str) -> Result<String> {
    let folder = "Ludonimbus".to_string();
    crate::openlist::connect_quark(cookie, &folder)?;
    let cloud = CloudConfig::Quark { folder };
    let store = build_store(&cloud, None, Duration::from_secs(30))?;
    store.check()?;
    let label = store.label();
    switch_to(cloud, None)?;
    Ok(label)
}

/// Mount Baidu Netdisk in OpenList with the refresh token of OpenList's
/// token page, check the Ludonimbus folder and switch to it. OpenList must
/// be installed.
pub fn connect_baidu_openlist(refresh_token: &str) -> Result<String> {
    let folder = "Ludonimbus".to_string();
    crate::openlist::connect_baidu(refresh_token, &folder)?;
    let cloud = CloudConfig::BaiduOpenList { folder };
    let store = build_store(&cloud, None, Duration::from_secs(30))?;
    store.check()?;
    let label = store.label();
    switch_to(cloud, None)?;
    Ok(label)
}

/// Sign in to Baidu Netdisk, save the token and switch to it. Empty app
/// fields use the app built into the release; an empty SecretKey with an
/// AppKey reuses the saved one. The SecretKey of an own app goes to the
/// credential store, never into `config.json`. Returns the account name.
pub fn connect_baidu(
    app_key: &str,
    secret_key: &str,
    app_name: &str,
    on_code: impl FnOnce(&baidu::DeviceCode),
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<String> {
    let cfg = config::load()?;
    let secret_key = if secret_key.trim().is_empty() {
        let legacy = match &cfg.cloud {
            CloudConfig::BaiduPan { app_key: k, secret_key, .. } if k.trim() == app_key.trim() => secret_key.as_str(),
            _ => "",
        };
        baidu::saved_app_secret(app_key, legacy)?
    } else {
        secret_key.trim().to_string()
    };
    let client = baidu::BaiduClient::resolve(app_key, &secret_key, app_name)
        .ok_or_else(|| anyhow!(crate::tr!("请先填写百度网盘应用的 AppKey 和 SecretKey", "Enter the Baidu Netdisk app's AppKey and SecretKey first")))?;
    let timeout = timeout(&cfg).max(Duration::from_secs(15));
    let (token, name, _) = baidu_sign_in(&client, &baidu::Endpoints::default(), on_code, cancel, timeout)?;
    baidu::store_token(&token)?;
    let app_key = app_key.trim().to_string();
    if !app_key.is_empty() {
        secrets::store(&baidu::app_secret_user(&app_key), &secret_key)?;
    }
    // Signing in with another app replaces the old one's SecretKey.
    if let CloudConfig::BaiduPan { app_key: old, .. } = &cfg.cloud {
        if !old.trim().is_empty() && old.trim() != app_key {
            let _ = secrets::clear(&baidu::app_secret_user(old));
        }
    }
    switch_to(CloudConfig::BaiduPan { app_key, secret_key: String::new(), app_name: app_name.trim().to_string(), account: Some(name.clone()) }, None)?;
    Ok(name)
}

/// Move the SecretKey of an own Baidu app out of a `config.json` written
/// before 0.6.3 into the credential store. Runs at start-up.
pub fn move_secrets_out_of_config() -> Result<()> {
    let cfg = config::load()?;
    let legacy = |c: &CloudConfig| matches!(c, CloudConfig::BaiduPan { app_key, secret_key, .. } if !app_key.trim().is_empty() && !secret_key.is_empty());
    if !legacy(&cfg.cloud) && !cfg.previous_cloud.as_ref().is_some_and(legacy) {
        return Ok(());
    }
    config::update(|c| {
        for cloud in std::iter::once(&mut c.cloud).chain(c.previous_cloud.as_mut()) {
            if let CloudConfig::BaiduPan { app_key, secret_key, .. } = cloud {
                if !app_key.trim().is_empty() && !secret_key.is_empty() {
                    secrets::store(&baidu::app_secret_user(app_key), secret_key.trim())?;
                    secret_key.clear();
                }
            }
        }
        Ok(())
    })
}

/// Forget what this device knows of the cloud it was connected to.
///
/// What each game synced last (`last_synced_*`, `counter`) stays, and so do
/// `replaced` and the queue (`pending`): they name versions by id, and
/// copying the old cloud over ([`migrate_previous`]) keeps the ids, so they
/// are as true in the new cloud once it has the history. Until it has, the
/// version they name is simply not in the line: a sync compares vectors and
/// asks before anything is overwritten, an undo says the version isn't
/// there, and what waits in the queue is this device's saves, uploaded to
/// the new cloud. What goes is what was about the old cloud itself: what
/// was cached of its lines (with the manifest a large save's next upload
/// would build on, so the first upload to the new cloud is complete), the
/// question of a conflict among its newest versions (the next sync asks
/// again if the new cloud has one), the last error, and which artwork was
/// uploaded there (the new cloud has none of it).
fn reset_markers() -> Result<()> {
    crate::savelib::forget();
    client::forget();
    state::update(|s| {
        for g in s.games.values_mut() {
            g.cloud_def_uploaded = false;
            g.last_check = None;
            g.conflict = None;
            g.last_error = None;
            g.art_pushed.clear();
        }
    })
}

/// Which cloud is connected, as a short hash of its settings: tells whether
/// it is still the same one, and nothing about it.
pub fn fingerprint(cloud: &CloudConfig) -> String {
    let what = serde_json::to_vec(cloud).unwrap_or_default();
    blake3::hash(&what).to_hex()[..16].to_string()
}

/// Make `new` the active cloud. `secret` (a WebDAV password / S3 key) is
/// saved first. The old cloud is remembered as `previous_cloud` so its data
/// can be copied over with [`migrate_previous`].
pub fn switch_to(new: CloudConfig, secret: Option<&str>) -> Result<()> {
    if let (Some(s), Some(user)) = (secret, secrets::user_for(&new)) {
        secrets::store(&user, s)?;
    }
    let dropped = config::update(|c| {
        let old = std::mem::replace(&mut c.cloud, new.clone());
        // Which record a game belongs to is about the cloud that was left.
        if old != new {
            c.games.iter_mut().for_each(GameEntry::forget_cloud);
        }
        // Google Drive and Baidu keep one sign-in each: switching accounts
        // replaces it, so there is nothing to copy from.
        let same_sign_in = matches!(
            (&old, &new),
            (CloudConfig::GoogleDrive { .. }, CloudConfig::GoogleDrive { .. })
                | (CloudConfig::BaiduPan { .. }, CloudConfig::BaiduPan { .. })
                | (CloudConfig::Quark { .. }, CloudConfig::Quark { .. })
                | (CloudConfig::BaiduOpenList { .. }, CloudConfig::BaiduOpenList { .. })
        );
        if old == CloudConfig::None || old == new || same_sign_in {
            return Ok(None);
        }
        let replaced = c.previous_cloud.replace(old);
        // Switching back to the cloud we came from: nothing left to copy.
        if c.previous_cloud.as_ref() == Some(&new) {
            c.previous_cloud = None;
        }
        Ok(replaced)
    })?;
    if let Some(d) = dropped {
        let cfg = config::load()?;
        let mut keep = vec![&cfg.cloud];
        keep.extend(cfg.previous_cloud.as_ref());
        secrets::release(&d, &keep);
    }
    reset_markers()
}

/// Stop syncing with any cloud. Saved credentials are removed; the data in
/// the cloud is kept.
pub fn disconnect() -> Result<()> {
    let cfg = config::load()?;
    secrets::release(&cfg.cloud, &[]);
    if let Some(p) = &cfg.previous_cloud {
        secrets::release(p, &[]);
    }
    config::update(|c| {
        c.cloud = CloudConfig::None;
        c.previous_cloud = None;
        c.games.iter_mut().for_each(GameEntry::forget_cloud);
        Ok(())
    })?;
    reset_markers()
}

/// Forget the previous cloud (after copying, or when the user declines).
pub fn dismiss_previous() -> Result<()> {
    let cfg = config::load()?;
    let Some(prev) = cfg.previous_cloud.clone() else { return Ok(()) };
    secrets::release(&prev, &[&cfg.cloud]);
    config::update(|c| {
        c.previous_cloud = None;
        Ok(())
    })
}

/// Copy everything from the previous cloud to the current one, then forget
/// the previous cloud.
pub fn migrate_previous(progress: impl FnMut(&migrate::Progress)) -> Result<migrate::Report> {
    let cfg = config::load()?;
    let prev = cfg.previous_cloud.clone().ok_or_else(|| anyhow!(crate::tr!("没有需要复制的旧云盘", "There's no old cloud to copy from")))?;
    if prev == CloudConfig::None || cfg.cloud == CloudConfig::None {
        bail!(crate::tr!("没有需要复制的旧云盘", "There's no old cloud to copy from"));
    }
    let from = build_store(&prev, None, timeout(&cfg))?;
    let to = build_store(&cfg.cloud, None, timeout(&cfg))?;
    let report = migrate::copy_all(from.as_ref(), to.as_ref(), (&cfg.device.id, &cfg.device.name), progress)?;
    dismiss_previous()?;
    reset_markers()?;
    Ok(report)
}

/// Machine name of a cloud kind (matches the `kind` tag in the config).
pub fn kind_id(cloud: &CloudConfig) -> &'static str {
    match cloud {
        CloudConfig::None => "none",
        CloudConfig::LocalFolder { .. } => "localFolder",
        CloudConfig::GoogleDrive { .. } => "googleDrive",
        CloudConfig::WebDav { .. } => "webDav",
        CloudConfig::S3 { .. } => "s3",
        CloudConfig::BaiduPan { .. } => "baiduPan",
        CloudConfig::Quark { .. } => "quark",
        CloudConfig::BaiduOpenList { .. } => "baiduOpenList",
    }
}

/// Short name of a cloud kind for messages.
pub fn kind_name(cloud: &CloudConfig) -> &'static str {
    let en = crate::i18n::is_en();
    match cloud {
        CloudConfig::None => {
            if en {
                "Not connected"
            } else {
                "未连接"
            }
        }
        CloudConfig::LocalFolder { .. } => {
            if en {
                "Local / synced folder"
            } else {
                "本地 / 同步文件夹"
            }
        }
        CloudConfig::GoogleDrive { .. } => "Google Drive",
        CloudConfig::WebDav { .. } => "WebDAV",
        CloudConfig::S3 { .. } => {
            if en {
                "S3-compatible storage"
            } else {
                "S3 兼容存储"
            }
        }
        CloudConfig::BaiduPan { .. } => {
            if en {
                "Baidu Netdisk"
            } else {
                "百度网盘"
            }
        }
        CloudConfig::Quark { .. } => {
            if en {
                "Quark"
            } else {
                "夸克网盘"
            }
        }
        CloudConfig::BaiduOpenList { .. } => {
            if en {
                "Baidu Netdisk"
            } else {
                "百度网盘"
            }
        }
    }
}

/// What the other devices are told about the game `g` here, which is as
/// `st` says. None before it has synced.
pub(crate) fn install_of(g: &GameEntry, st: &state::GameState) -> Option<DeviceInstall> {
    let line = st.line.as_ref()?;
    Some(DeviceInstall {
        game: line.game.clone(),
        line: line.line.clone(),
        dir: line.dir().to_string(),
        synced: st.last_synced_id.clone(),
        synced_at: st.last_sync_at,
        platform: crate::sync::platform(g),
        def: Some(upgrade::line_def(&CloudGame::from(g))),
        kind: Some(upgrade::line_kind(g)),
        history: line.settled.as_ref().map(|s| s.history.clone()),
        program: Some(v2::Who::of(&GameEntry { bind: Vec::new(), ..g.clone() }).mark().to_string()).filter(|p| !p.is_empty()),
        backup_only: g.backup_only(),
        borrows: crate::sync::queued_bases(&g.key),
    })
}

pub fn device_info(cfg: &AppConfig) -> DeviceInfo {
    device_info_of(cfg, &state::load())
}

/// [`device_info`], where this device is as `state` says.
pub(crate) fn device_info_of(cfg: &AppConfig, state: &state::State) -> DeviceInfo {
    let installs = cfg.games.iter().filter_map(|g| install_of(g, state.games.get(&g.key)?)).collect();
    DeviceInfo {
        id: cfg.device.id.clone(),
        name: cfg.device.name.clone(),
        os: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        app_version: crate::APP_VERSION.to_string(),
        last_seen: Utc::now(),
        layout: v2::LAYOUT,
        installs,
        kind: Some(crate::handheld::device_kind().to_string()),
        extra: Default::default(),
    }
}
