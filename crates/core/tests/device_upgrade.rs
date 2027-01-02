//! A device that ran an older Ludonimbus, upgraded to this one: what the
//! released 0.6.2 and 1.1.1 left on a device (`tests/fixtures/device-0.6`,
//! `tests/fixtures/device-1.1`) and what this version makes of it. Every
//! setting the user had is still there, and where each game stood; the
//! first write keeps the older version's configuration beside the new one;
//! the versions that waited for the cloud are uploaded once, under the ids
//! they had, with the files they held; a conflict that was open still is.
//! One test, because the data directory is chosen through an environment
//! variable.

use chrono::{DateTime, Utc};
use ludonimbus_core::config::{self, AppConfig, GameEntry};
use ludonimbus_core::snapshot::{SnapshotSummary, Trigger};
use ludonimbus_core::sync::{self, Ctx, Outcome, Resolution, Status};
use ludonimbus_core::{paths, state};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

/// A device as an older release left it, in a folder of its own.
struct Device {
    root: PathBuf,
    /// What the older release said about it when the sample was made.
    expected: Value,
    /// `config.json` as the older release wrote it (in this folder).
    config: Vec<u8>,
    /// `state.json` as the older release wrote it.
    state: Value,
    _tmp: tempfile::TempDir,
}

impl Device {
    /// The sample, put in a folder of its own: the folder it was made in
    /// is replaced in the configuration, the rest is as it was.
    fn set_up(sample: &str) -> Device {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().to_path_buf();
        let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(sample);
        for dir in ["home", "cloud", "pc-a"] {
            copy_dir(&from.join(dir), &root.join(dir));
        }
        let expected: Value = serde_json::from_slice(&fs::read(from.join("expected.json")).unwrap()).unwrap();
        let made_in = expected["root"].as_str().unwrap();
        // As a JSON string, without its quotes: Windows paths have backslashes.
        let here = serde_json::to_string(&root.to_string_lossy()).unwrap();
        let here = &here[1..here.len() - 1];
        for file in ["config.json", "config.last.json"] {
            let path = root.join("home").join(file);
            if let Ok(text) = fs::read_to_string(&path) {
                fs::write(&path, text.replace(made_in, here)).unwrap();
            }
        }
        std::env::set_var("LUDONIMBUS_HOME", root.join("home"));
        let config = fs::read(root.join("home").join("config.json")).unwrap();
        let state = serde_json::from_slice(&fs::read(root.join("home").join("state.json")).unwrap()).unwrap();
        Device { root, expected, config, state, _tmp: tmp }
    }

    fn old_config(&self) -> Value {
        serde_json::from_slice(&self.config).unwrap()
    }

    fn home(&self) -> PathBuf {
        self.root.join("home")
    }

    fn saves(&self, key: &str) -> PathBuf {
        self.root.join("pc-a").join(key).join("save")
    }
}

fn copy_dir(from: &Path, to: &Path) {
    for entry in walkdir::WalkDir::new(from) {
        let entry = entry.unwrap();
        let dest = to.join(entry.path().strip_prefix(from).unwrap());
        if entry.file_type().is_dir() {
            fs::create_dir_all(&dest).unwrap();
        } else {
            fs::copy(entry.path(), &dest).unwrap();
        }
    }
}

/// Every file under `dir` with its content, by its path relative to `dir`.
fn tree(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    for entry in walkdir::WalkDir::new(dir).into_iter().flatten().filter(|e| e.file_type().is_file()) {
        let rel = entry.path().strip_prefix(dir).unwrap().to_string_lossy().replace('\\', "/");
        out.insert(rel, fs::read(entry.path()).unwrap());
    }
    out
}

/// The files `before` and `after` don't hold alike: added, removed or changed.
fn changed_files(before: &BTreeMap<String, Vec<u8>>, after: &BTreeMap<String, Vec<u8>>) -> Vec<String> {
    let names: std::collections::BTreeSet<&String> = before.keys().chain(after.keys()).collect();
    names.into_iter().filter(|n| before.get(*n) != after.get(*n)).cloned().collect()
}

/// Every file under `dir` with its text.
fn texts(dir: &Path) -> Value {
    tree(dir).into_iter().map(|(path, bytes)| (path, Value::String(String::from_utf8(bytes).unwrap()))).collect::<serde_json::Map<_, _>>().into()
}

/// The text of every file under `files/` in the zips that hold a version.
fn zip_files(zips: &[PathBuf]) -> Value {
    let mut files = serde_json::Map::new();
    for zip in zips {
        let mut archive = zip::ZipArchive::new(fs::File::open(zip).unwrap()).unwrap();
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).unwrap();
            let Some(path) = entry.name().strip_prefix("files/").map(str::to_string) else { continue };
            let mut text = String::new();
            entry.read_to_string(&mut text).unwrap();
            files.insert(path, Value::String(text));
        }
    }
    files.into()
}

fn read_json(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

/// Nothing written down: a null, an empty list or an empty object is what
/// a field that is left out reads as.
fn is_nothing(v: &Value) -> bool {
    v.is_null() || v.as_array().is_some_and(|a| a.is_empty()) || v.as_object().is_some_and(|o| o.is_empty())
}

/// Where `now` says something else than `old` said, by JSON pointer: the
/// path, what it was, what it is.
fn changed(old: &Value, now: &Value) -> Vec<(String, Value, Value)> {
    fn walk(old: &Value, now: &Value, at: &str, out: &mut Vec<(String, Value, Value)>) {
        match (old, now) {
            (Value::Object(o), Value::Object(n)) => {
                for (k, v) in o {
                    let path = format!("{at}/{k}");
                    match n.get(k) {
                        Some(w) => walk(v, w, &path, out),
                        None if is_nothing(v) => {}
                        None => out.push((path, v.clone(), Value::Null)),
                    }
                }
            }
            (Value::Array(o), Value::Array(n)) if o.len() == n.len() => {
                for (i, (v, w)) in o.iter().zip(n).enumerate() {
                    walk(v, w, &format!("{at}/{i}"), out);
                }
            }
            _ if old != now => out.push((at.to_string(), old.clone(), now.clone())),
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(old, now, "", &mut out);
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// What `now` says that `old` didn't, by JSON pointer.
fn added(old: &Value, now: &Value) -> Vec<(String, Value)> {
    fn walk(old: &Value, now: &Value, at: &str, out: &mut Vec<(String, Value)>) {
        match (old, now) {
            (Value::Object(o), Value::Object(n)) => {
                for (k, w) in n {
                    let path = format!("{at}/{k}");
                    match o.get(k) {
                        Some(v) => walk(v, w, &path, out),
                        None => out.push((path, w.clone())),
                    }
                }
            }
            (Value::Array(o), Value::Array(n)) if o.len() == n.len() => {
                for (i, (v, w)) in o.iter().zip(n).enumerate() {
                    walk(v, w, &format!("{at}/{i}"), out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(old, now, "", &mut out);
    out
}

/// What this version has for everything `old` doesn't say: a new device's
/// settings, and for each game what a game added now starts with.
fn defaults(old: &Value) -> Value {
    let mut d = serde_json::to_value(serde_json::from_value::<AppConfig>(json!({})).unwrap()).unwrap();
    d["games"] = old["games"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| serde_json::to_value(serde_json::from_value::<GameEntry>(json!({ "key": g["key"], "name": g["name"] })).unwrap()).unwrap())
        .collect();
    d
}

/// Everything new in `now` is what a new device has.
fn new_ones_are_defaults(old: &Value, now: &Value) {
    let defaults = defaults(old);
    for (at, value) in added(old, now) {
        assert_eq!(defaults.pointer(&at), Some(&value), "{at} is new, and not as a new device has it");
    }
}

fn versions(key: &str) -> Vec<SnapshotSummary> {
    Ctx::load().unwrap().cloud().unwrap().list_snapshots(key).unwrap()
}

fn ids(list: &[SnapshotSummary]) -> Vec<String> {
    list.iter().map(|s| s.id.clone()).collect()
}

/// The files of a version in the cloud, by their path in it.
fn files_of(key: &str, id: &str, scratch: &Path) -> Value {
    let ctx = Ctx::load().unwrap();
    let game = ctx.game(key).unwrap();
    let zip = scratch.join(format!("{id}.zip"));
    sync::export_snapshot(&ctx, &game, id, &zip).unwrap();
    zip_files(&[zip])
}

#[test]
fn a_device_from_an_older_release() {
    // A conflict 0.6 noted was between the saves here and one version in
    // the cloud: the saves here are one of its sides. Neither said who had
    // changed their saves.
    let of_the_conflict = |what: &str, is: Value| (format!("/games/duel-game/conflict/{what}"), is);
    let from_1_1 = vec![of_the_conflict("whoChanged", json!("unknown"))];
    let from_0_6 = vec![of_the_conflict("localIsCandidate", json!(true)), from_1_1[0].clone()];
    for (sample, version, new_in_state) in [("device-0.6", 1, from_0_6), ("device-1.1", 2, from_1_1)] {
        let dev = Device::set_up(sample);
        settings_are_kept(&dev, version);
        state_is_kept(&dev, new_in_state);
        waiting_versions_are_uploaded_once(&dev);
        the_conflict_is_still_open(&dev);
    }
}

/// Every setting is read as the user left it, and stays so when the file
/// is written again. What changes is only what the configuration's version
/// says has to: a game with a title in Ludusavi's database and save
/// locations of the user's own keeps Ludusavi's too.
fn settings_are_kept(dev: &Device, version: u64) {
    let home = dev.home();
    let old = dev.old_config();
    let lud = old["games"].as_array().unwrap().iter().position(|g| g["key"] == "ludusavi-game").unwrap();
    let saves = old["games"][lud]["saves"].as_array().unwrap().clone();
    let with_ludusavi: Value = std::iter::once(json!("{ludusavi}")).chain(saves.iter().cloned()).collect();
    let migrated = (format!("/games/{lud}/saves"), Value::Array(saves), with_ludusavi);

    // Read as it is, the file stays as the older version wrote it.
    let now = serde_json::to_value(config::load().unwrap()).unwrap();
    assert_eq!(changed(&old, &now), vec![migrated.clone()]);
    new_ones_are_defaults(&old, &now);
    assert_eq!(fs::read(home.join("config.json")).unwrap(), dev.config);
    assert!(!home.join("config.v1.json").exists());

    // Written the first time: the older version's file is kept beside it,
    // and the new one has every setting it had.
    config::update(|_| Ok(())).unwrap();
    assert_eq!(fs::read(home.join("config.v1.json")).unwrap(), dev.config);
    let file = read_json(&home.join("config.json"));
    let mut expected = vec![migrated, ("/version".to_string(), json!(version), json!(config::VERSION))];
    expected.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(changed(&old, &file), expected);
    new_ones_are_defaults(&old, &file);
    assert_eq!(fs::read(home.join("config.last.json")).unwrap(), fs::read(home.join("config.json")).unwrap());

    // Written again: the copy stays the older version's.
    config::update(|c| {
        c.network_timeout_secs += 1;
        Ok(())
    })
    .unwrap();
    assert_eq!(fs::read(home.join("config.v1.json")).unwrap(), dev.config);
    config::update(|c| {
        c.network_timeout_secs -= 1;
        Ok(())
    })
    .unwrap();
}

/// Where each game stood is read as the older version left it, and stays
/// so when the state is written again. `new`: what this version adds.
fn state_is_kept(dev: &Device, new: Vec<(String, Value)>) {
    let old = &dev.state;
    let now = serde_json::to_value(state::load()).unwrap();
    assert_eq!(changed(old, &now), vec![]);
    assert_eq!(added(old, &now), new);
    state::update(|_| ()).unwrap();
    let file = read_json(&paths::state_file());
    assert_eq!(changed(old, &file), vec![]);
    assert_eq!(added(old, &file), new);
    for (key, game) in dev.expected["state"].as_object().unwrap() {
        let st = state::game(key);
        assert_eq!(json!(st.last_synced_id), game["lastSyncedId"], "{key}");
        assert_eq!(json!(st.pending), game["pending"], "{key}");
        assert_eq!(json!(st.conflict.as_ref().map(|c| &c.cloud_id)), game["conflict"], "{key}");
    }
}

/// The versions that waited for the cloud are still waiting, as they were
/// made; the next sync uploads them under the ids they had, in the order
/// they were made, with the files they held and the time they were made
/// (the versions list shows it, and the versions kept by age count from
/// it), and the one backed up by hand keeps its note. The saves on the
/// device stay as they are, and the next sync uploads nothing.
fn waiting_versions_are_uploaded_once(dev: &Device) {
    let key = "test-game";
    let waiting = dev.expected["pending"][key].as_array().unwrap();
    let waiting_ids: Vec<String> = waiting.iter().map(|w| w["id"].as_str().unwrap().to_string()).collect();
    // When each was made, as the older release wrote it beside the version.
    let made: BTreeMap<&str, DateTime<Utc>> = waiting_ids
        .iter()
        .map(|id| {
            let meta: Value = serde_json::from_slice(&fs::read(dev.home().join("pending").join(key).join(format!("{id}.json"))).unwrap()).unwrap();
            (id.as_str(), serde_json::from_value(meta["createdAt"].clone()).unwrap())
        })
        .collect();
    let metas = sync::pending_metas(key);
    assert_eq!(metas.iter().map(|m| m.id.clone()).collect::<Vec<_>>(), waiting_ids);
    for (m, w) in metas.iter().zip(waiting) {
        assert_eq!(json!(m.parent), w["parent"], "{}", m.id);
        assert_eq!(m.created_at, made[m.id.as_str()], "{}", m.id);
        assert_eq!(json!(m.trigger), w["trigger"], "{}", m.id);
        assert_eq!(json!(m.comment), w["comment"], "{}", m.id);
        assert_eq!(json!(m.content_hash), w["contentHash"], "{}", m.id);
        assert_eq!(zip_files(&sync::pending_zips(key, &m.id)), w["files"], "{}", m.id);
    }
    let in_cloud = ids(&versions(key));
    let was_in_cloud: Vec<String> = dev.expected["cloud"][key].as_array().unwrap().iter().map(|v| v["id"].as_str().unwrap().to_string()).collect();
    assert_eq!(in_cloud, was_in_cloud);

    let ctx = Ctx::load().unwrap();
    let game = ctx.game(key).unwrap();
    assert_eq!(sync::check(&ctx, &game).status, Status::Synced);
    let saves = tree(&dev.saves(key));
    let out = sync::sync(&ctx, &game, Resolution::Auto, Trigger::AutoExit).unwrap();
    assert!(matches!(out, Outcome::UpToDate), "{out:?}");

    assert!(state::game(key).pending.is_empty());
    assert!(sync::pending_metas(key).is_empty());
    assert_eq!(tree(&paths::pending_dir().join(key)).into_keys().collect::<Vec<_>>(), Vec::<String>::new());
    assert_eq!(state::game(key).last_synced_id.as_deref(), waiting_ids.last().map(String::as_str));
    assert_eq!(tree(&dev.saves(key)), saves);
    assert_eq!(json!(texts(&dev.saves(key))), dev.expected["saves"][key]);

    let list = versions(key);
    assert_eq!(ids(&list), was_in_cloud.iter().chain(&waiting_ids).cloned().collect::<Vec<_>>());
    assert_eq!(list.iter().filter(|s| s.head).map(|s| s.id.clone()).collect::<Vec<_>>(), vec![waiting_ids.last().unwrap().clone()]);
    let scratch = dev.root.join("exported");
    fs::create_dir_all(&scratch).unwrap();
    for w in waiting {
        let id = w["id"].as_str().unwrap();
        let s = list.iter().find(|s| s.id == id).unwrap();
        assert_eq!((json!(s.trigger), json!(s.comment), json!(s.content_hash)), (w["trigger"].clone(), w["comment"].clone(), w["contentHash"].clone()), "{id}");
        assert_eq!((json!(s.parent), s.created_at), (w["parent"].clone(), made[id]), "{id}");
        assert_eq!((s.device_id.as_str(), s.device_name.as_str()), (dev.expected["device"]["id"].as_str().unwrap(), "PC-A"), "{id}");
        assert_eq!(files_of(key, id, &scratch), w["files"], "{id}");
        // Backed up by hand: kept, as every version backed up by hand is.
        assert_eq!(s.locked, w["trigger"] == "manual", "{id}");
    }
    for v in dev.expected["cloud"][key].as_array().unwrap() {
        let s = list.iter().find(|s| s.id == v["id"]).unwrap();
        if v.get("locked").is_some() {
            assert_eq!((json!(s.locked), json!(s.comment)), (v["locked"].clone(), v["comment"].clone()), "{}", s.id);
        }
    }

    // Uploaded once: the next sync has nothing to do.
    let cloud = tree(&dev.root.join("cloud"));
    let out = sync::sync(&Ctx::load().unwrap(), &game, Resolution::Auto, Trigger::AutoExit).unwrap();
    assert!(matches!(out, Outcome::UpToDate), "{out:?}");
    assert_eq!(changed_files(&cloud, &tree(&dev.root.join("cloud"))), Vec::<String>::new());
    assert_eq!(ids(&versions(key)), ids(&list));
}

/// The conflict the older version left open: shown as one, and settled as
/// the user chooses. Taking the other device's version keeps this device's
/// side in the cloud.
fn the_conflict_is_still_open(dev: &Device) {
    let key = "duel-game";
    let theirs = dev.expected["state"][key]["conflict"].as_str().unwrap();
    let ctx = Ctx::load().unwrap();
    let game = ctx.game(key).unwrap();
    assert_eq!(sync::check(&ctx, &game).status, Status::Conflict);
    let mine = versions(key).into_iter().find(|s| s.trigger == Trigger::ConflictKeep).unwrap();

    let out = sync::sync(&ctx, &game, Resolution::UseCloud(None), Trigger::Manual).unwrap();
    assert!(matches!(&out, Outcome::Pulled { id, .. } if id == theirs), "{out:?}");
    assert_eq!(fs::read_to_string(dev.saves(key).join("slot.sav")).unwrap(), "d2-b");
    assert_eq!(sync::check(&Ctx::load().unwrap(), &game).status, Status::Synced);
    assert!(state::game(key).conflict.is_none());
    let scratch = dev.root.join("exported");
    fs::create_dir_all(&scratch).unwrap();
    assert!(versions(key).iter().any(|s| s.id == mine.id));
    assert_eq!(files_of(key, &mine.id, &scratch), json!({ "install/save/slot.sav": "d2-a" }));
}
