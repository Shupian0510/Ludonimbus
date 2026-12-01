//! Switches that reach the cloud themselves while this PC is away
//! (protocol 4; docs/archive/plan-switch-direct.md, approach B: an inbox and an
//! outbox in the cloud).
//!
//! ```text
//! consoles/nx-<Switch id>/inbox/<ULID>.zip   its backups (only the Switch writes here)
//! consoles/nx-<Switch id>/seen.json          which of them this PC took in, and how
//! consoles/nx-<Switch id>/outbox.json        the newest version of each of its games, per user,
//!                                            and of each other version of them it can take
//! consoles/outbox/<version id>.zip           those versions, as the zip a Switch writes from
//! consoles/outbox/<version id>-on-<base>.zip another platform's version, converted by the
//!                                            game's rule on top of a user's newest (`base`)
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
//!
//! The Switch can't know the version a backup in its inbox becomes until
//! this PC took it in, so it names it `inbox:<ULID>` meanwhile, also as the
//! `parent` or `from` of a later backup. Backups are taken in oldest first,
//! and such a name is replaced by the version that backup became (left out
//! when it was refused). What became of each stays in `seen.json` for a
//! month, for a Switch that comes back late; the inbox files themselves go
//! after a few days. Back on the network, a Switch asks this PC to take its
//! inbox in at once (`POST /nx/v1/inbox`, [`take_now`]).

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
/// What became of a backup stays in `seen.json` this long, for a Switch
/// that was away meanwhile and still names it `inbox:<ULID>`.
const KEEP_SEEN_DAYS: i64 = 30;
/// Exported zips no outbox names any more are deleted after this long (a
/// Switch may be downloading one).
const KEEP_OLD_EXPORTS_HOURS: i64 = 24;
/// What every outbox holds is worked out again at least this often, even
/// when no Switch backed up through this PC in between.
const EXPORT_EVERY_HOURS: i64 = 6;

/// `consoles/nx-<id>`; a Switch's own ids start with `nx-` already.
pub fn device_dir(id: &str) -> String {
    join(&[DIR, &format!("nx-{}", id.strip_prefix("nx-").unwrap_or(id))])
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
/// An exported zip: `<version>.zip`, or `<version>-on-<base>.zip` for
/// another version converted on top of a user's newest one.
fn export_path(name: &str) -> String {
    join(&[DIR, "outbox", name])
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
    /// For each user, the newest version of each of the game's other
    /// versions the Switch can take ([`nxlan::others_of`]: an emulator's,
    /// another platform's through the game's rule, converted here), so they
    /// can be taken while this PC is away too. Apart from `entries`, which
    /// a Switch reads one per game and user.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub others: Vec<Exported>,
}

/// The newest version of one user's saves of one game (or, in
/// [`Outbox::others`], of another version of the game).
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
    /// The device that made it: its name, and its id (a Switch's starts
    /// with `nx-`; the Switch tells its own versions by it).
    pub device: String,
    #[serde(default)]
    pub device_id: String,
    pub size: u64,
    /// Where its zip is, from the top of Ludonimbus's folder.
    pub zip: String,
    /// Another version's: the line of the card it is on, what the Switch
    /// calls it, and whether the game's rule converted it (on top of the
    /// user's newest version).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub convert: bool,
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

/// The backups in the inbox of each Switch that reaches the cloud itself
/// that this PC hasn't taken in yet: its id, its name and how many. One
/// listing and one small read a Switch.
pub fn waiting(cfg: &AppConfig) -> Result<Vec<(String, String, usize)>> {
    let devices: Vec<Paired> = nxlan::devices().into_iter().filter(|d| d.direct).collect();
    if devices.is_empty() {
        return Ok(Vec::new());
    }
    let cloud = nxlan::cloud_of(cfg)?;
    devices.iter().map(|d| Ok((d.id.clone(), d.name.clone(), waiting_in(cloud.files(), d)?))).collect()
}

fn waiting_in(store: &dyn Store, d: &Paired) -> Result<usize> {
    let seen: Seen = read_json(store, &seen_path(&d.id))?.unwrap_or_default();
    Ok(store.list(&inbox_dir(&d.id))?.iter().filter(|e| !e.is_dir && e.name.ends_with(".zip") && !seen.files.contains_key(&e.name)).count())
}

/// Take in the inbox of every Switch that reaches the cloud itself, then
/// export what each needs (when something changed, or every few hours).
/// Nothing to do without such a Switch.
pub fn run(cfg: &AppConfig) -> Result<Report> {
    let direct = || -> Vec<Paired> { nxlan::devices().into_iter().filter(|d| d.direct).collect() };
    let devices = direct();
    let mut total = Report::default();
    if devices.is_empty() {
        return Ok(total);
    }
    let cloud = nxlan::cloud_of(cfg)?;
    let store = cloud.files();
    let _lock = lock()?;
    let mut state = load_state();
    let now = Utc::now();
    let mut each: BTreeMap<String, Report> = BTreeMap::new();
    for d in &devices {
        let (taken, refused, _) = take_inbox(store, d)?;
        if taken > 0 {
            mark_changed();
        }
        total.taken += taken;
        total.refused += refused;
        each.insert(d.id.clone(), Report { taken, refused, exported: 0 });
    }
    let due = state.last_export.is_none_or(|t| now - t > Duration::hours(EXPORT_EVERY_HOURS));
    if CHANGED.swap(false, Ordering::SeqCst) || due {
        // The game records as they are now: another version may just have
        // got a line on a card (what the outbox offers besides its own).
        cloud.forget_records();
        let present: HashSet<String> = store.list(&exports_dir())?.into_iter().filter(|e| !e.is_dir).map(|e| e.name).collect();
        let mut named = HashSet::new();
        // Read again: games backed up through an inbox were added to its
        // Switch's titles.
        for d in &direct() {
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

/// Take in one Switch's inbox now: back on the network, it has backups
/// there it hasn't seen taken in. Says what became of each, as its
/// `seen.json` does. Its outbox is worked out again on the next run.
pub fn take_now(cfg: &AppConfig, d: &Paired) -> Result<Seen> {
    let cloud = nxlan::cloud_of(cfg)?;
    let _lock = lock()?;
    let (taken, _, seen) = take_inbox(cloud.files(), d)?;
    if taken > 0 {
        mark_changed();
    }
    Ok(seen)
}

/// Only one process goes through the inboxes at a time: the app's runs and
/// a Switch asking the network server (maybe the background service) would
/// otherwise take the same backup in twice.
fn lock() -> Result<crate::lockfile::FileLock> {
    let path = crate::paths::data_dir().join("nx").join("inbox.lock");
    let start = std::time::Instant::now();
    crate::lockfile::FileLock::hold(&path, &mut || start.elapsed() < std::time::Duration::from_secs(120))?
        .ok_or_else(|| anyhow::anyhow!("another run is taking the Switch inboxes in"))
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

/// What a reference to another backup of the inbox (`inbox:<ULID>`) stands
/// for when one is taken in.
#[derive(Debug, PartialEq)]
enum Ref {
    /// The version that backup became.
    Version(String),
    /// It was refused, or is long gone: the reference is left out.
    Dropped,
    /// It is still waiting in the inbox: the one naming it waits too.
    Waiting,
}

/// What `value` stands for, when it names a backup of the inbox. `earlier`:
/// the backups before this one still waiting (a name only counts as
/// waiting for one of those, so nothing waits on itself or in a circle).
fn reference(value: &str, seen: &Seen, earlier: &[&str]) -> Option<Ref> {
    let file = format!("{}.zip", value.strip_prefix("inbox:")?);
    Some(match seen.files.get(&file) {
        Some(f) if f.ok => f.id.clone().map_or(Ref::Dropped, Ref::Version),
        Some(_) => Ref::Dropped,
        None if earlier.contains(&file.as_str()) => Ref::Waiting,
        None => Ref::Dropped,
    })
}

/// A backup's query with its `parent` and `from` naming backups of the
/// inbox replaced by their versions; a dropped `from` takes `fromLine` and
/// `how` along. `None` while a backup it names is still waiting.
fn resolve_query(query: &str, seen: &Seen, earlier: &[&str]) -> Option<String> {
    let decode = |v: &str| percent_encoding::percent_decode_str(v).decode_utf8_lossy().into_owned();
    let mut kept: Vec<(String, String)> = Vec::new();
    let mut dropped_from = false;
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let named = if k == "parent" || k == "from" { reference(&decode(v), seen, earlier) } else { None };
        match named {
            None => kept.push((k.to_string(), v.to_string())),
            Some(Ref::Version(id)) => kept.push((k.to_string(), id)),
            Some(Ref::Waiting) => return None,
            Some(Ref::Dropped) => dropped_from |= k == "from",
        }
    }
    if dropped_from {
        kept.retain(|(k, _)| k != "fromLine" && k != "how");
    }
    Some(kept.into_iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("&"))
}

/// Take in the backups of a Switch's inbox this PC hasn't seen yet; delete
/// those taken a while ago. One that can't be taken now (the cloud is
/// away) is tried again next time, and so is one naming it; one refused is
/// said in `seen.json`. Returns how many were taken in and refused, and
/// what `seen.json` says now.
fn take_inbox(store: &dyn Store, d: &Paired) -> Result<(usize, usize, Seen)> {
    let dir = inbox_dir(&d.id);
    let entries = store.list(&dir)?;
    let mut seen: Seen = read_json(store, &seen_path(&d.id))?.unwrap_or_default();
    let (mut taken, mut refused, mut changed) = (0, 0, false);
    let now = Utc::now();
    let mut names: Vec<&str> = entries.iter().filter(|e| !e.is_dir && e.name.ends_with(".zip")).map(|e| e.name.as_str()).collect();
    // ULIDs: oldest first, so a version built on an earlier one comes after it.
    names.sort_unstable();
    let mut titles = Vec::new();
    for name in &names {
        if seen.files.contains_key(*name) {
            continue;
        }
        let earlier: Vec<&str> = names.iter().copied().filter(|n| n < name && !seen.files.contains_key(*n)).collect();
        let Some(body) = store.read(&join(&[&dir, name]))? else { continue };
        let (status, answer) = match request_of(&body) {
            Ok((title, query)) => {
                let Some(query) = resolve_query(&query, &seen, &earlier) else { continue };
                let r = nxlan::ingest(d, &title, &query, &body);
                if r.status == 200 {
                    titles.push(title);
                }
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
    // Taken a few days ago: gone from the inbox. What became of it stays
    // listed a month.
    for (name, f) in &seen.files {
        if now - f.at > Duration::days(KEEP_TAKEN_DAYS) && names.contains(&name.as_str()) {
            store.remove(&join(&[&dir, name]))?;
        }
    }
    let before = seen.files.len();
    seen.files.retain(|_, f| now - f.at <= Duration::days(KEEP_SEEN_DAYS));
    changed |= seen.files.len() != before;
    if changed {
        write_json(store, &seen_path(&d.id), &seen)?;
    }
    if !titles.is_empty() {
        nxlan::add_titles(&d.id, &titles)?;
    }
    Ok((taken, refused, seen))
}

/// The exported zip `name`: made by `build` unless the outbox named it
/// before and the cloud still has it. Its path and size.
fn exported_zip(
    store: &dyn Store,
    old: &Outbox,
    present: &HashSet<String>,
    name: &str,
    made: &mut usize,
    build: impl FnOnce() -> Result<Vec<u8>>,
) -> Result<(String, u64)> {
    let path = export_path(name);
    if present.contains(name) {
        if let Some(x) = old.entries.iter().chain(&old.others).find(|x| x.zip == path) {
            return Ok((path, x.size));
        }
    }
    let bytes = build()?;
    store.write(&path, &bytes)?;
    *made += 1;
    Ok((path, bytes.len() as u64))
}

/// Export the newest version of each of a Switch's games, per user it
/// syncs, and of each of the game's other versions it can take, and write
/// its outbox. Returns how many zips were made, and the zips its outbox
/// names.
fn export(cfg: &AppConfig, store: &dyn Store, d: &Paired, present: &HashSet<String>) -> Result<(usize, Vec<String>)> {
    let old: Outbox = read_json(store, &outbox_index(&d.id))?.unwrap_or_default();
    let (mut entries, mut others) = (Vec::new(), Vec::new());
    let mut made = 0;
    for t in &d.titles {
        let Ok(title) = u64::from_str_radix(t, 16) else { continue };
        let Some(card) = nxlan::card_of(cfg, title)? else { continue };
        // The game's other versions (an emulator's, another platform's
        // through the game's rule): what can't be read now is left out.
        let theirs = nxlan::others_of(cfg, title, &card).unwrap_or_else(|e| {
            log(format!("{t}: the game's other versions couldn't be read for the outbox: {e:#}"));
            Vec::new()
        });
        for u in d.users.iter().filter(|u| u.sync) {
            let key = nxlan::line_for(d, &card, u);
            let head = nxlan::head_of(cfg, &key)?;
            if let Some(head) = &head {
                let (zip, size) =
                    exported_zip(store, &old, present, &format!("{}.zip", head.id), &mut made, || nxlan::zip_for_switch(cfg, &key, &head.id, title))?;
                entries.push(Exported {
                    title: t.clone(),
                    user: u.uid.clone(),
                    id: head.id.clone(),
                    created_at: head.created_at,
                    device: head.device_name.clone(),
                    device_id: head.device_id.clone(),
                    size,
                    zip,
                    line: None,
                    label: None,
                    convert: false,
                });
            }
            for o in &theirs {
                // Converted on top of the user's newest version: one zip for
                // each pair. As it is: one zip for all, by its version.
                let base = o.rule.and(head.as_ref()).map(|h| h.id.clone());
                let name = match o.rule {
                    None => format!("{}.zip", o.head.id),
                    Some(_) => format!("{}-on-{}.zip", o.head.id, base.as_deref().unwrap_or("none")),
                };
                let built = exported_zip(store, &old, present, &name, &mut made, || nxlan::other_zip_for_switch(cfg, &card, &key, o, base.as_deref(), title));
                let (zip, size) = match built {
                    Ok(z) => z,
                    Err(e) => {
                        log(format!("{t}: {} of {} not exported: {e:#}", o.head.id, o.label));
                        continue;
                    }
                };
                others.push(Exported {
                    title: t.clone(),
                    user: u.uid.clone(),
                    id: o.head.id.clone(),
                    created_at: o.head.created_at,
                    device: o.head.device_name.clone(),
                    device_id: o.head.device_id.clone(),
                    size,
                    zip,
                    line: Some(o.line.clone()),
                    label: Some(o.label.clone()),
                    convert: o.rule.is_some(),
                });
            }
        }
    }
    let zips = entries.iter().chain(&others).map(|e| e.zip.rsplit('/').next().unwrap_or_default().to_string()).collect();
    if entries != old.entries || others != old.others {
        write_json(store, &outbox_index(&d.id), &Outbox { updated: Some(Utc::now()), entries, others })?;
    }
    Ok((made, zips))
}

fn log(msg: String) {
    crate::logger::log("nx", msg);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(entries: &[(&str, bool, Option<&str>)]) -> Seen {
        let files = entries.iter().map(|(n, ok, id)| (n.to_string(), SeenFile { at: Utc::now(), ok: *ok, id: id.map(str::to_string), error: None })).collect();
        Seen { files }
    }

    /// What waits in a Switch's inbox: its zips that `seen.json` doesn't
    /// name (taken in or refused), nothing else in the folder.
    #[test]
    fn backups_waiting_are_the_ones_not_seen() {
        let store = crate::cloud::memory::Memory::new();
        let d: Paired =
            serde_json::from_value(serde_json::json!({ "id": "nx-sw1", "name": "Switch", "tokenHash": "", "pairedAt": "2026-12-01T00:00:00Z" })).unwrap();
        assert_eq!(waiting_in(&store, &d).unwrap(), 0, "no inbox yet");
        for name in ["01A.zip", "01B.zip", "01C.zip", "notes.txt"] {
            store.write(&join(&[&inbox_dir(&d.id), name]), b"x").unwrap();
        }
        assert_eq!(waiting_in(&store, &d).unwrap(), 3);
        write_json(&store, &seen_path(&d.id), &seen(&[("01A.zip", true, Some("v1")), ("01B.zip", false, None)])).unwrap();
        assert_eq!(waiting_in(&store, &d).unwrap(), 1);
    }

    #[test]
    fn inbox_names_become_versions_or_wait_or_go() {
        let s = seen(&[("01A.zip", true, Some("01VERSIONA")), ("01B.zip", false, None)]);
        // Taken in: its version.
        assert_eq!(resolve_query("fork=1&parent=inbox%3A01A&user=u", &s, &[]).as_deref(), Some("fork=1&parent=01VERSIONA&user=u"));
        // Refused: left out, `from` with what goes with it.
        assert_eq!(resolve_query("force=1&from=inbox:01B&fromLine=l&how=restore&user=u", &s, &[]).as_deref(), Some("force=1&user=u"));
        assert_eq!(resolve_query("fork=1&parent=inbox:01B", &s, &[]).as_deref(), Some("fork=1"));
        // Still waiting before it: this one waits too.
        assert_eq!(resolve_query("fork=1&parent=inbox:01C", &s, &["01C.zip"]), None);
        // Gone, or not an earlier one: left out rather than waited for.
        assert_eq!(resolve_query("fork=1&parent=inbox:01Z", &s, &[]).as_deref(), Some("fork=1"));
        // Versions and anything else stay as they are.
        assert_eq!(resolve_query("fork=1&parent=01REAL&name=A%20B", &s, &[]).as_deref(), Some("fork=1&parent=01REAL&name=A%20B"));
    }
}
