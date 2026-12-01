//! Switches that reach the cloud themselves while this PC is away
//! (protocol 4; docs/plan-switch-direct.md, approach B: an inbox and an
//! outbox in the cloud).
//!
//! ```text
//! consoles/nx-<Switch id>/inbox/<ULID>.zip   its backups (only the Switch writes here)
//! consoles/nx-<Switch id>/seen.json          which of them this PC took in, and how
//! consoles/nx-<Switch id>/outbox.json        the newest version of each of its games, per user
//! consoles/outbox/<version id>.zip           those versions, as the zip a Switch writes from
//! ```
//!
//! A backup in the inbox is the zip the Switch would upload over the
//! network, with that upload's query in the zip's comment
//! (`{"title":"0100…","query":"fork=1&parent=…&user=…"}`). This PC takes it
//! in exactly as that upload ([`nxlan::ingest`]): into the player's save
//! line, through the queue of versions not yet in the cloud. The save
//! lines, their history and conflicts stay with the PC; the Switch only
//! reads what the PC exported for it. Every file has one writer: the inbox
//! the Switch, the rest this PC.

use crate::cloud::store::{join, Store};
use crate::config::AppConfig;
use crate::nxlan::{self, Paired};
use anyhow::{bail, Result};
use chrono::{DateTime, Duration, Utc};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};

pub const DIR: &str = "consoles";
/// Backups this PC took in are deleted from the inbox after this long: the
/// Switch has seen in `seen.json` what became of them.
const KEEP_TAKEN_DAYS: i64 = 3;
/// Exported zips no outbox names any more are deleted after this long (a
/// Switch may be downloading one).
const KEEP_OLD_EXPORTS_HOURS: i64 = 24;
/// What every outbox holds is worked out again at least this often, even
/// when no Switch backed up through this PC in between.
const EXPORT_EVERY_HOURS: i64 = 6;

pub fn device_dir(id: &str) -> String {
    join(&[DIR, &format!("nx-{id}")])
}
pub fn inbox_dir(id: &str) -> String {
    join(&[&device_dir(id), "inbox"])
}
pub fn seen_path(id: &str) -> String {
    join(&[&device_dir(id), "seen.json"])
}
pub fn outbox_index(id: &str) -> String {
    join(&[&device_dir(id), "outbox.json"])
}
fn exports_dir() -> String {
    join(&[DIR, "outbox"])
}
fn export_path(version: &str) -> String {
    join(&[DIR, "outbox", &format!("{version}.zip")])
}

/// What became of the backups in a Switch's inbox, by file name.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Seen {
    #[serde(default)]
    pub files: BTreeMap<String, SeenFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeenFile {
    pub at: DateTime<Utc>,
    /// Taken into the player's save line.
    pub ok: bool,
    /// The version it became.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Why it was refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// What a Switch finds in its outbox.
#[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Outbox {
    pub updated: Option<DateTime<Utc>>,
    #[serde(default)]
    pub entries: Vec<Exported>,
}

/// The newest version of one user's saves of one game.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Exported {
    /// The game's title id (16 hex digits).
    pub title: String,
    /// The Switch user's id.
    pub user: String,
    /// The version.
    pub id: String,
    pub created_at: DateTime<Utc>,
    /// The device that made it.
    pub device: String,
    pub size: u64,
    /// Where its zip is, from the top of Ludonimbus's folder.
    pub zip: String,
}

/// What a run did.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    /// Backups taken into save lines.
    pub taken: usize,
    /// Backups refused (said in `seen.json`).
    pub refused: usize,
    /// Versions exported.
    pub exported: usize,
}

/// A Switch backed up through this PC (over the network or its inbox): the
/// outboxes are worked out again on the next run.
static CHANGED: AtomicBool = AtomicBool::new(true);

pub fn mark_changed() {
    CHANGED.store(true, Ordering::SeqCst);
}

fn state_file() -> std::path::PathBuf {
    crate::paths::data_dir().join("nx").join("consoles.json")
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct State {
    last_export: Option<DateTime<Utc>>,
    #[serde(default)]
    last: BTreeMap<String, (DateTime<Utc>, Report)>,
}

fn load_state() -> State {
    std::fs::read(state_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// When this PC last went through a Switch's inbox, and what it did.
pub fn last_run(id: &str) -> Option<(DateTime<Utc>, Report)> {
    load_state().last.remove(id)
}

/// Take in the inbox of every Switch that reaches the cloud itself, then
/// export what each needs (when something changed, or every few hours).
/// Nothing to do without such a Switch.
pub fn run(cfg: &AppConfig) -> Result<Report> {
    let devices: Vec<Paired> = nxlan::devices().into_iter().filter(|d| d.direct).collect();
    let mut total = Report::default();
    if devices.is_empty() {
        return Ok(total);
    }
    let cloud = nxlan::cloud_of(cfg)?;
    let store = cloud.files();
    let mut state = load_state();
    let now = Utc::now();
    let mut each: BTreeMap<String, Report> = BTreeMap::new();
    for d in &devices {
        let (taken, refused) = take_inbox(store, d)?;
        if taken > 0 {
            mark_changed();
        }
        total.taken += taken;
        total.refused += refused;
        each.insert(d.id.clone(), Report { taken, refused, exported: 0 });
    }
    let due = state.last_export.is_none_or(|t| now - t > Duration::hours(EXPORT_EVERY_HOURS));
    if CHANGED.swap(false, Ordering::SeqCst) || due {
        let present: HashSet<String> = store.list(&exports_dir())?.into_iter().filter(|e| !e.is_dir).map(|e| e.name).collect();
        let mut named = HashSet::new();
        for d in &devices {
            let (made, zips) = export(cfg, store, d, &present)?;
            total.exported += made;
            named.extend(zips);
            if let Some(r) = each.get_mut(&d.id) {
                r.exported = made;
            }
        }
        clean_exports(store, &named, now)?;
        state.last_export = Some(now);
    }
    for (id, r) in each {
        state.last.insert(id, (now, r));
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(&state) {
        let _ = crate::util::atomic_write(&state_file(), &bytes);
    }
    Ok(total)
}

fn read_json<T: DeserializeOwned>(store: &dyn Store, path: &str) -> Result<Option<T>> {
    Ok(store.read(path)?.and_then(|b| serde_json::from_slice(&b).ok()))
}

fn write_json<T: Serialize>(store: &dyn Store, path: &str, value: &T) -> Result<()> {
    store.write(path, &serde_json::to_vec_pretty(value)?)
}

/// The title and query a backup in an inbox was made with: its zip's comment.
pub fn request_of(zip: &[u8]) -> Result<(String, String)> {
    #[derive(Deserialize)]
    struct Request {
        title: String,
        #[serde(default)]
        query: String,
    }
    let archive = zip::ZipArchive::new(std::io::Cursor::new(zip))?;
    let r: Request = serde_json::from_slice(archive.comment())?;
    if r.title.len() != 16 || !r.title.chars().all(|c| c.is_ascii_hexdigit()) {
        bail!("bad title id");
    }
    if r.query.len() > 4096 || r.query.chars().any(|c| c.is_control()) {
        bail!("bad query");
    }
    Ok((r.title.to_uppercase(), r.query))
}

/// Take in the backups of a Switch's inbox this PC hasn't seen yet; delete
/// those taken a while ago. One that can't be taken now (the cloud is
/// away) is tried again next time; one refused is said in `seen.json`.
fn take_inbox(store: &dyn Store, d: &Paired) -> Result<(usize, usize)> {
    let dir = inbox_dir(&d.id);
    let entries = store.list(&dir)?;
    let mut seen: Seen = read_json(store, &seen_path(&d.id))?.unwrap_or_default();
    let (mut taken, mut refused, mut changed) = (0, 0, false);
    let now = Utc::now();
    let mut names: Vec<&str> = entries.iter().filter(|e| !e.is_dir && e.name.ends_with(".zip")).map(|e| e.name.as_str()).collect();
    // ULIDs: oldest first, so a version built on an earlier one comes after it.
    names.sort_unstable();
    for name in &names {
        if seen.files.contains_key(*name) {
            continue;
        }
        let Some(body) = store.read(&join(&[&dir, name]))? else { continue };
        let (status, answer) = match request_of(&body) {
            Ok((title, query)) => {
                let r = nxlan::ingest(d, &title, &query, &body);
                (r.status, String::from_utf8_lossy(&r.body).into_owned())
            }
            Err(e) => (400, format!("{{\"error\":{}}}", serde_json::json!(format!("{e:#}")))),
        };
        let v: serde_json::Value = serde_json::from_str(&answer).unwrap_or_default();
        match status {
            200 => {
                taken += 1;
                seen.files.insert(name.to_string(), SeenFile { at: now, ok: true, id: v["id"].as_str().map(str::to_string), error: None });
            }
            s if s >= 500 => continue,
            _ => {
                refused += 1;
                let error = v["error"].as_str().map(str::to_string).or(Some(format!("HTTP {status}")));
                seen.files.insert(name.to_string(), SeenFile { at: now, ok: false, id: None, error });
            }
        }
        changed = true;
    }
    // Taken a few days ago: gone from the inbox, and from the list once gone.
    let old: Vec<String> = seen.files.iter().filter(|(_, f)| now - f.at > Duration::days(KEEP_TAKEN_DAYS)).map(|(n, _)| n.clone()).collect();
    for name in old {
        if names.contains(&name.as_str()) {
            store.remove(&join(&[&dir, &name]))?;
        }
        seen.files.remove(&name);
        changed = true;
    }
    if changed {
        write_json(store, &seen_path(&d.id), &seen)?;
    }
    Ok((taken, refused))
}

/// Export the newest version of each of a Switch's games, per user it
/// syncs, and write its outbox. Returns how many zips were made, and the
/// zips its outbox names.
fn export(cfg: &AppConfig, store: &dyn Store, d: &Paired, present: &HashSet<String>) -> Result<(usize, Vec<String>)> {
    let old: Outbox = read_json(store, &outbox_index(&d.id))?.unwrap_or_default();
    let mut entries = Vec::new();
    let mut made = 0;
    for t in &d.titles {
        let Ok(title) = u64::from_str_radix(t, 16) else { continue };
        let Some(card) = nxlan::card_of(cfg, title)? else { continue };
        for u in d.users.iter().filter(|u| u.sync) {
            let key = nxlan::line_for(d, &card, u);
            let Some(head) = nxlan::head_of(cfg, &key)? else { continue };
            let zip = export_path(&head.id);
            let file = format!("{}.zip", head.id);
            let size = match old.entries.iter().find(|x| x.id == head.id).filter(|_| present.contains(&file)) {
                Some(x) => x.size,
                None => {
                    let bytes = nxlan::zip_for_switch(cfg, &key, &head.id, title)?;
                    store.write(&zip, &bytes)?;
                    made += 1;
                    bytes.len() as u64
                }
            };
            entries.push(Exported {
                title: t.clone(),
                user: u.uid.clone(),
                id: head.id.clone(),
                created_at: head.created_at,
                device: head.device_name.clone(),
                size,
                zip,
            });
        }
    }
    let zips = entries.iter().map(|e| format!("{}.zip", e.id)).collect();
    if entries != old.entries {
        write_json(store, &outbox_index(&d.id), &Outbox { updated: Some(Utc::now()), entries })?;
    }
    Ok((made, zips))
}

/// Delete exported zips no outbox names, once they are a day old.
fn clean_exports(store: &dyn Store, named: &HashSet<String>, now: DateTime<Utc>) -> Result<()> {
    for e in store.list(&exports_dir())?.into_iter().filter(|e| !e.is_dir && e.name.ends_with(".zip")) {
        if !named.contains(&e.name) && !e.written_within(Duration::hours(KEEP_OLD_EXPORTS_HOURS), now) {
            store.remove(&join(&[&exports_dir(), &e.name]))?;
        }
    }
    Ok(())
}
