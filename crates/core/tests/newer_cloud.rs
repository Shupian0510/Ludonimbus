//! A cloud a newer Ludonimbus has written to, and what this build does with
//! it (docs/architecture.md): a version that needs a feature this build
//! doesn't know is never restored, a cloud that needs one is never written
//! to, and fields a newer build only adds (extensions) are kept when this
//! build writes their files again. All of it is made by hand here, because
//! no released Ludonimbus writes any of it yet: synthetic counterexamples,
//! `requires` naming a feature no build knows.
//!
//! Each entry that restores or uploads is tried on a cloud that needs such
//! a feature, and what the device and the cloud hold is compared before and
//! after: the saves here, every file in the cloud, the queue of versions
//! waiting for the cloud and the version the game counts as synced. None
//! may report success.
//!
//! The tests marked `#[ignore]` say what still goes wrong: they fail today,
//! and each says why. The fixes are for later changes.

use anyhow::Result;
use ludonimbus_core::config::{self, AppConfig, CloudConfig, GameEntry, SteamLink};
use ludonimbus_core::snapshot::Trigger;
use ludonimbus_core::state;
use ludonimbus_core::sync::{self, Ctx, Outcome, Resolution, Status};
use std::collections::BTreeMap;
use std::fmt::Debug;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

const KEY: &str = "test-game";
const LINE: &str = "games/test-game/saves/main";
/// What the newer Ludonimbus needs. Made up: no build knows it.
const FEATURE: &str = "made-up-feature";

/// One test at a time: the data folder is the whole process's.
fn one_at_a_time() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}

struct Device {
    home: PathBuf,
    game: PathBuf,
}

impl Device {
    /// A device with one game, started through Steam: it takes newer saves
    /// from the cloud by itself before it is played.
    fn new(root: &Path, name: &str, cloud: &Path) -> Device {
        let dev = Device { home: root.join(format!("home-{name}")), game: root.join(format!("game-{name}")) };
        fs::create_dir_all(&dev.home).unwrap();
        fs::create_dir_all(&dev.game).unwrap();
        fs::write(dev.game.join("game.exe"), b"exe").unwrap();
        dev.activate();
        let mut cfg = AppConfig::default();
        cfg.device.name = name.to_string();
        cfg.cloud = CloudConfig::LocalFolder { path: cloud.to_path_buf() };
        cfg.games.push(GameEntry {
            key: KEY.into(),
            name: "Test Game".into(),
            exe: Some(dev.game.join("game.exe")),
            saves: vec!["{install}/save/**".into()],
            auto_sync: true,
            steam: Some(SteamLink { account: "1".into(), appid: 7, enabled: true, ..Default::default() }),
            ..Default::default()
        });
        config::update(|c| {
            *c = cfg.clone();
            Ok(())
        })
        .unwrap();
        dev
    }

    fn activate(&self) {
        std::env::set_var("LUDONIMBUS_HOME", &self.home);
    }

    fn save(&self) -> PathBuf {
        self.game.join("save").join("slot1.sav")
    }

    fn write(&self, content: &str) {
        fs::create_dir_all(self.save().parent().unwrap()).unwrap();
        fs::write(self.save(), content).unwrap();
    }

    fn read(&self) -> String {
        fs::read_to_string(self.save()).unwrap_or_default()
    }
}

/// Every file under `dir` with its content, by its path relative to `dir`.
fn tree(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    for e in walkdir::WalkDir::new(dir).into_iter().flatten().filter(|e| e.file_type().is_file()) {
        out.insert(e.path().strip_prefix(dir).unwrap().to_string_lossy().replace('\\', "/"), fs::read(e.path()).unwrap());
    }
    out
}

/// The files `before` and `after` don't hold alike: added, removed or changed.
fn changed_files(before: &BTreeMap<String, Vec<u8>>, after: &BTreeMap<String, Vec<u8>>) -> Vec<String> {
    let names: std::collections::BTreeSet<&String> = before.keys().chain(after.keys()).collect();
    names.into_iter().filter(|n| before.get(*n) != after.get(*n)).cloned().collect()
}

/// What the active device and the cloud hold.
#[derive(PartialEq)]
struct Held {
    saves: BTreeMap<String, Vec<u8>>,
    cloud: BTreeMap<String, Vec<u8>>,
    queue: BTreeMap<String, Vec<u8>>,
    pending: Vec<String>,
    last_synced: Option<String>,
}

impl Debug for Held {
    /// The files by name and size, the saves with their text.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let sizes = |t: &BTreeMap<String, Vec<u8>>| t.iter().map(|(k, v)| format!("{k} ({} bytes)", v.len())).collect::<Vec<_>>();
        let saves: BTreeMap<&String, std::borrow::Cow<str>> = self.saves.iter().map(|(k, v)| (k, String::from_utf8_lossy(v))).collect();
        f.debug_struct("Held")
            .field("saves", &saves)
            .field("cloud", &sizes(&self.cloud))
            .field("queue", &sizes(&self.queue))
            .field("pending", &self.pending)
            .field("last_synced", &self.last_synced)
            .finish()
    }
}

fn held(dev: &Device, cloud: &Path) -> Held {
    let g = state::game(KEY);
    Held { saves: tree(&dev.game.join("save")), cloud: tree(cloud), queue: tree(&dev.home.join("pending")), pending: g.pending, last_synced: g.last_synced_id }
}

/// The error, which must say why.
fn refused<T: Debug>(r: Result<T>, why: &str) -> String {
    match r {
        Ok(v) => panic!("expected a refusal, got {v:?}"),
        Err(e) => {
            let e = format!("{e:#}");
            assert!(e.contains(why), "{e}");
            e
        }
    }
}

fn sync_with(resolution: Resolution, trigger: Trigger) -> Result<Outcome> {
    let ctx = Ctx::load().unwrap();
    let game = ctx.game(KEY).unwrap();
    sync::sync(&ctx, &game, resolution, trigger)
}

fn uploaded(r: Result<Outcome>) -> String {
    match r.unwrap() {
        Outcome::Uploaded { id } => id,
        other => panic!("expected an upload, got {other:?}"),
    }
}

fn status() -> Status {
    let ctx = Ctx::load().unwrap();
    sync::check(&ctx, &ctx.game(KEY).unwrap()).status
}

fn read_json(path: &Path) -> serde_json::Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn write_json(path: &Path, v: &serde_json::Value) {
    fs::write(path, serde_json::to_vec(v).unwrap()).unwrap();
}

/// What a newer Ludonimbus writes for a version that needs [`FEATURE`]:
/// its manifest and its entry in the line's index say so.
fn version_needs_feature(cloud: &Path, id: &str) {
    let manifest = cloud.join(LINE).join(format!("{id}.json"));
    let mut m = read_json(&manifest);
    m["requires"] = serde_json::json!([FEATURE]);
    write_json(&manifest, &m);
    let index = cloud.join(LINE).join("index.json");
    let mut i = read_json(&index);
    for entry in i["snapshots"].as_array_mut().unwrap().iter_mut().filter(|e| e["id"] == id) {
        entry["requires"] = serde_json::json!([FEATURE]);
    }
    write_json(&index, &i);
}

/// What a newer Ludonimbus writes into `format.json` once the whole cloud
/// needs [`FEATURE`].
fn cloud_needs_feature(cloud: &Path) {
    let format = cloud.join("format.json");
    let mut f = read_json(&format);
    f["requires"] = serde_json::json!([FEATURE]);
    f["minApp"] = serde_json::json!("9.0.0");
    write_json(&format, &f);
}

/// Some time after the active device last looked at the cloud's layout: it
/// looks again before it writes (see the last test for the time before).
fn layout_seen_long_ago() {
    state::update(|s| s.cloud.checked_at = Some(chrono::Utc::now() - chrono::Duration::hours(13))).unwrap();
}

const NEWER_VERSION: &str = "saved by a newer Ludonimbus";
const NEWER_CLOUD: &str = "written by a newer Ludonimbus (9.0.0 or later is needed)";

/// Two devices on one cloud: A, this build, uploaded "v1", and B, the
/// newer Ludonimbus, took it. A is the active one.
struct World {
    cloud: PathBuf,
    a: Device,
    b: Device,
    v1: String,
    _tmp: tempfile::TempDir,
}

impl World {
    fn new() -> World {
        let tmp = tempfile::tempdir().unwrap();
        let cloud = tmp.path().join("cloud");
        fs::create_dir_all(&cloud).unwrap();
        let a = Device::new(tmp.path(), "PC-A", &cloud);
        let b = Device::new(tmp.path(), "PC-NEW", &cloud);
        a.activate();
        a.write("v1");
        let v1 = uploaded(sync_with(Resolution::Auto, Trigger::AutoExit));
        b.activate();
        assert!(matches!(sync_with(Resolution::Auto, Trigger::PreLaunch).unwrap(), Outcome::Pulled { .. }));
        a.activate();
        World { cloud, a, b, v1, _tmp: tmp }
    }

    /// B uploads a version, and the cloud is A's again.
    fn newer_uploads(&self, content: &str) -> String {
        self.b.activate();
        self.b.write(content);
        let id = uploaded(sync_with(Resolution::Auto, Trigger::AutoExit));
        self.a.activate();
        id
    }

    /// B has marked the cloud as needing [`FEATURE`], some time after A last
    /// looked at it.
    fn marked() -> World {
        let w = World::new();
        cloud_needs_feature(&w.cloud);
        layout_seen_long_ago();
        w
    }

    /// B uploaded "v2" and A took it before playing, the saves here being
    /// replaced by B's; then B marked the cloud, some time after A last
    /// looked at it.
    fn took_newer_then_marked() -> World {
        let w = World::new();
        w.newer_uploads("v2");
        assert!(matches!(sync_with(Resolution::Auto, Trigger::PreLaunch).unwrap(), Outcome::Pulled { .. }));
        cloud_needs_feature(&w.cloud);
        layout_seen_long_ago();
        w
    }

    fn held(&self) -> Held {
        held(&self.a, &self.cloud)
    }
}

/// A version that needs a feature this build doesn't know is never
/// restored, whichever way: the saves here, the cloud and the queue stay
/// as they were, and each way says why. The other versions of the line are
/// restored as before.
#[test]
fn a_version_this_build_cannot_read_is_never_restored() {
    let _one = one_at_a_time();
    let w = World::new();
    let v2 = w.newer_uploads("v2");
    version_needs_feature(&w.cloud, &v2);
    let before = w.held();

    // The cloud has newer saves, and the game takes them by itself before
    // it is played.
    assert_eq!(status(), Status::CloudNewer);
    refused(sync_with(Resolution::Auto, Trigger::PreLaunch), NEWER_VERSION);
    assert_eq!(w.held(), before);
    // The user takes the cloud's.
    refused(sync_with(Resolution::UseCloud(None), Trigger::Manual), NEWER_VERSION);
    assert_eq!(w.held(), before);
    // The user restores it from the game's versions.
    let ctx = Ctx::load().unwrap();
    let game = ctx.game(KEY).unwrap();
    refused(sync::restore(&ctx, &game, &v2), NEWER_VERSION);
    assert_eq!(w.held(), before);
    // The user saves it to a file.
    let file = w.a.home.join("v2.zip");
    refused(sync::export_snapshot(&ctx, &game, &v2, &file), "needs a newer Ludonimbus");
    assert!(!file.exists());
    assert_eq!(w.held(), before);
    assert_eq!(w.a.read(), "v1");

    // The version before it is restored as any other.
    w.a.write("played");
    assert!(matches!(sync::restore(&ctx, &game, &w.v1).unwrap(), Outcome::Uploaded { .. }));
    assert_eq!(w.a.read(), "v1");
    assert!(w.held().pending.is_empty());
}

/// What the user can do that writes to the cloud, after playing: with saves
/// here the cloud doesn't have yet.
fn writes() -> Vec<(&'static str, Box<dyn Fn(&World) -> Result<Outcome>>)> {
    let with = |f: fn(&Ctx, &GameEntry, &World) -> Result<Outcome>| -> Box<dyn Fn(&World) -> Result<Outcome>> {
        Box::new(move |w| {
            let ctx = Ctx::load().unwrap();
            let game = ctx.game(KEY).unwrap();
            f(&ctx, &game, w)
        })
    };
    vec![
        ("after playing", with(|ctx, game, _| sync::sync(ctx, game, Resolution::Auto, Trigger::AutoExit))),
        ("sync now", with(|ctx, game, _| sync::sync(ctx, game, Resolution::Auto, Trigger::SyncNow))),
        ("sync all", with(|ctx, game, _| sync::upload(ctx, game))),
        ("back up by hand", with(|ctx, game, _| sync::backup_now(ctx, game, "before the boss"))),
        ("keep the saves here", with(|ctx, game, _| sync::sync(ctx, game, Resolution::UseLocal(None), Trigger::Manual))),
        ("take the cloud's", with(|ctx, game, _| sync::sync(ctx, game, Resolution::UseCloud(None), Trigger::Manual))),
        ("restore", with(|ctx, game, w| sync::restore(ctx, game, &w.v1))),
    ]
}

/// Nothing is written to a cloud that needs a feature this build doesn't
/// know: each entry that would upload, change or delete something says
/// why, and every file in the cloud stays as it was, and so do the saves
/// here. (What else stays is in the next test.) Taking a newer version
/// only reads, and still works.
#[test]
fn nothing_is_written_to_a_cloud_this_build_cannot_write() {
    let _one = one_at_a_time();

    // Versions made while the cloud was away stay in the queue, as they are.
    let w = World::marked();
    let away = w.cloud.with_extension("away");
    fs::rename(&w.cloud, &away).unwrap();
    w.a.write("offline");
    assert!(matches!(sync_with(Resolution::Auto, Trigger::AutoExit).unwrap(), Outcome::Queued { .. }));
    fs::rename(&away, &w.cloud).unwrap();
    layout_seen_long_ago();
    let before = w.held();
    assert_eq!(before.pending.len(), 1);
    refused(sync_with(Resolution::Auto, Trigger::AutoExit), NEWER_CLOUD);
    assert_eq!(w.held(), before);

    for (what, write) in writes() {
        let w = World::marked();
        w.a.write("played");
        let before = w.held();
        refused(write(&w), NEWER_CLOUD);
        let after = w.held();
        assert_eq!(changed_files(&before.cloud, &after.cloud), Vec::<String>::new(), "{what}: the cloud");
        assert_eq!(changed_files(&before.saves, &after.saves), Vec::<String>::new(), "{what}: the saves here");
    }

    // What the saves tab does with the versions: keeping one with a note or
    // several at once, deleting one or several, putting one in 「最近删除」
    // back or deleting it for good. Each is given a version it could do it
    // to in a cloud this build may write: v1 is neither the newest nor kept,
    // v2 and v3 were deleted before the cloud was marked. Nothing changes.
    let w = World::new();
    let v2 = w.newer_uploads("v2");
    let v3 = w.newer_uploads("v3");
    w.newer_uploads("v4");
    let ctx = Ctx::load().unwrap();
    let game = ctx.game(KEY).unwrap();
    sync::delete_snapshot(&ctx, &game, &v2).unwrap();
    sync::delete_snapshot(&ctx, &game, &v3).unwrap();
    cloud_needs_feature(&w.cloud);
    layout_seen_long_ago();
    w.a.write("played");
    let before = w.held();
    let ctx = Ctx::load().unwrap();
    let game = ctx.game(KEY).unwrap();
    let older = [w.v1.clone()];
    refused(sync::set_snapshot_flags(&ctx, &game, &w.v1, Some(true), Some("keep".into())), NEWER_CLOUD);
    refused(sync::keep_snapshots(&ctx, &game, &older, true), NEWER_CLOUD);
    refused(sync::delete_snapshot(&ctx, &game, &w.v1), NEWER_CLOUD);
    refused(sync::delete_snapshots(&ctx, &game, &older), NEWER_CLOUD);
    refused(sync::restore_deleted(&ctx, &game, &v2), NEWER_CLOUD);
    refused(sync::purge_deleted(&ctx, &game, &v3), NEWER_CLOUD);
    assert_eq!(w.held(), before);

    // Restoring the version before the newest one, which this device has,
    // taking back the saves the last sync brought (「撤销」), and applying
    // saves from elsewhere (the save library's "apply to"): the cloud
    // stays. (The saves here don't: see the next test.)
    let w = World::took_newer_then_marked();
    let before = w.held();
    let ctx = Ctx::load().unwrap();
    refused(sync::restore(&ctx, &ctx.game(KEY).unwrap(), &w.v1), NEWER_CLOUD);
    assert_eq!(changed_files(&before.cloud, &w.held().cloud), Vec::<String>::new());
    let w = World::took_newer_then_marked();
    assert!(sync::undoable(KEY).is_some());
    let before = w.held();
    let ctx = Ctx::load().unwrap();
    refused(sync::undo(&ctx, &ctx.game(KEY).unwrap()), NEWER_CLOUD);
    assert_eq!(changed_files(&before.cloud, &w.held().cloud), Vec::<String>::new());
    let w = World::marked();
    let before = w.held();
    let ctx = Ctx::load().unwrap();
    let file = w.a.save();
    refused(sync::apply_external(&ctx, &ctx.game(KEY).unwrap(), "applied", None, || Ok(fs::write(&file, "applied")?)), NEWER_CLOUD);
    assert_eq!(changed_files(&before.cloud, &w.held().cloud), Vec::<String>::new());

    // A newer version is taken before playing: only read, nothing written.
    let w = World::new();
    let v2 = w.newer_uploads("v2");
    cloud_needs_feature(&w.cloud);
    layout_seen_long_ago();
    let before = w.held();
    assert!(matches!(sync_with(Resolution::Auto, Trigger::PreLaunch).unwrap(), Outcome::Pulled { id, .. } if id == v2));
    assert_eq!(w.a.read(), "v2");
    assert_eq!(changed_files(&before.cloud, &w.held().cloud), Vec::<String>::new());
}

/// A write the cloud refuses leaves this device as it was too, and the game
/// doesn't look synced afterwards. Fails today: the version is put in the
/// queue, and a restore, an undo or "apply to" changes the saves here,
/// before the cloud is asked whether it may be written; the game then shows
/// as synced, with versions waiting until "the cloud can be reached again",
/// which it can be.
#[test]
#[ignore = "fails today: sync/ changes this device before the cloud refuses"]
fn a_refused_write_changes_nothing_here() {
    let _one = one_at_a_time();
    let mut wrong = Vec::new();
    let mut check = |what: &str, w: &World, before: &Held, r: Result<Outcome>| {
        refused(r, NEWER_CLOUD);
        let after = w.held();
        let changed: Vec<&str> = [
            ("the saves here", after.saves != before.saves),
            ("the cloud", after.cloud != before.cloud),
            ("the queue", after.queue != before.queue || after.pending != before.pending),
            ("the version counted as synced", after.last_synced != before.last_synced),
        ]
        .into_iter()
        .filter(|(_, changed)| *changed)
        .map(|(name, _)| name)
        .collect();
        if !changed.is_empty() {
            wrong.push(format!("{what}: changed {changed:?}"));
        }
        if status() == Status::Synced {
            wrong.push(format!("{what}: shows as synced"));
        }
    };

    for (what, write) in writes() {
        let w = World::marked();
        w.a.write("played");
        let before = w.held();
        check(what, &w, &before, write(&w));
    }
    let w = World::took_newer_then_marked();
    let before = w.held();
    let ctx = Ctx::load().unwrap();
    check("restore the version before the newest", &w, &before, sync::restore(&ctx, &ctx.game(KEY).unwrap(), &w.v1));
    let w = World::took_newer_then_marked();
    let before = w.held();
    let ctx = Ctx::load().unwrap();
    check("undo", &w, &before, sync::undo(&ctx, &ctx.game(KEY).unwrap()));
    let w = World::marked();
    let before = w.held();
    let ctx = Ctx::load().unwrap();
    let file = w.a.save();
    check("apply to", &w, &before, sync::apply_external(&ctx, &ctx.game(KEY).unwrap(), "applied", None, || Ok(fs::write(&file, "applied")?)));

    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A device notices that the cloud needs a newer Ludonimbus before it
/// writes to it again. Fails today: the layout a device saw is taken for
/// granted for 12 hours (`LAYOUT_FRESH_HOURS` in `cloud/client.rs`, to
/// spare a request on each sync), and until then it goes on uploading.
/// Whether that request is worth it is the maintainer's to decide.
#[test]
#[ignore = "fails today: the layout seen is trusted for 12 hours"]
fn a_device_that_looked_recently_notices_the_mark() {
    let _one = one_at_a_time();
    let w = World::new();
    cloud_needs_feature(&w.cloud);
    w.a.write("played");
    let before = w.held();
    let out = sync_with(Resolution::Auto, Trigger::AutoExit);
    assert_eq!(changed_files(&before.cloud, &w.held().cloud), Vec::<String>::new(), "uploaded to a cloud marked newer: {out:?}");
    refused(out, NEWER_CLOUD);
}

/// The game's record in the cloud.
const RECORD: &str = "library/test-game.json";

/// What a newer Ludonimbus writes into the files it shares with this build
/// beyond what this build knows: a field `newer` at each of `places` (a
/// file in the cloud, and a JSON pointer in it). A record it changes is
/// written as any device writes one, as the next revision of it.
fn newer_fields(cloud: &Path, places: &[(&str, &str)]) {
    let mut by_file: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (file, at) in places {
        by_file.entry(file).or_default().push(at);
    }
    for (file, pointers) in by_file {
        let path = cloud.join(file);
        let mut v = read_json(&path);
        for at in pointers {
            let (parent, field) = at.rsplit_once('/').unwrap();
            v.pointer_mut(parent).unwrap_or_else(|| panic!("{file}: no {parent}"))[field] = serde_json::json!(format!("from a newer Ludonimbus: {at}"));
        }
        if file == RECORD {
            v["rev"] = serde_json::json!(v["rev"].as_u64().unwrap() + 1);
            v["updatedAt"] = serde_json::json!(chrono::Utc::now());
            v["updatedBy"] = serde_json::json!("d-newer");
        }
        write_json(&path, &v);
    }
}

/// The places of `places` whose field `newer` isn't there any more.
fn lost(cloud: &Path, places: &[(&str, &str)]) -> Vec<String> {
    places
        .iter()
        .filter(|(file, at)| read_json(&cloud.join(file)).pointer(at) != Some(&serde_json::json!(format!("from a newer Ludonimbus: {at}"))))
        .map(|(file, at)| format!("{file}: {at}"))
        .collect()
}

/// A record whose line has a binding and which has a sync choice and a
/// conversion, as a newer Ludonimbus could have written them, for versions
/// of the game this device doesn't have: they change nothing here.
fn with_choices(cloud: &Path, v1: &str) {
    let path = cloud.join(RECORD);
    let mut r = read_json(&path);
    let at = "2026-12-01T00:00:00Z";
    r["lines"][0]["binds"] = serde_json::json!([{ "def": "0000000000000000", "kind": "pc", "map": [{ "canon": "install/save", "local": "data/save" }] }]);
    r["lines"][0]["auto"] = serde_json::json!({ "on": false, "by": "PC-NEW", "at": at });
    r["sync"] = serde_json::json!([{ "def": "0000000000000000", "kind": "pc", "line": LINE, "from": { "path": LINE, "id": v1 }, "by": "PC-NEW", "at": at }]);
    r["converted"] = serde_json::json!([{ "from": "pc", "to": "nx", "by": "PC-NEW", "at": at }]);
    write_json(&path, &r);
}

/// What a newer Ludonimbus adds to the files this build reads and writes
/// back stays there, whatever this build writes: renaming a version the
/// user keeps rewrites its pin, marking the game a favourite and turning on
/// online auto-sync rewrite its record, an upload adds to the line. And
/// such fields are extensions: a version that has them is restored as any
/// other, and the cloud is written as before. (Only `requires` says what a
/// build must know: the tests above.)
#[test]
fn fields_a_newer_ludonimbus_added_stay() {
    let _one = one_at_a_time();
    let w = World::new();
    let ctx = Ctx::load().unwrap();
    sync::set_snapshot_flags(&ctx, &ctx.game(KEY).unwrap(), &w.v1, Some(true), Some("kept".into())).unwrap();
    with_choices(&w.cloud, &w.v1);
    let manifest = format!("{LINE}/{}.json", w.v1);
    let pin = format!("{LINE}/{}.pin.json", w.v1);
    let places = [
        ("format.json", "/newer"),
        (RECORD, "/newer"),
        (RECORD, "/lines/0/newer"),
        (RECORD, "/lines/0/binds/0/newer"),
        (RECORD, "/sync/0/newer"),
        (RECORD, "/converted/0/newer"),
        (&manifest, "/newer"),
        (&manifest, "/files/0/newer"),
        (&pin, "/newer"),
    ];
    newer_fields(&w.cloud, &places);

    let ctx = Ctx::load().unwrap();
    let game = ctx.game(KEY).unwrap();
    sync::set_snapshot_flags(&ctx, &game, &w.v1, Some(true), Some("renamed".into())).unwrap();
    ludonimbus_core::shelf::set(&ctx, &[KEY.to_string()], ludonimbus_core::shelf::FAVORITE, true).unwrap();
    w.a.write("v2");
    let v2 = uploaded(sync_with(Resolution::Auto, Trigger::AutoExit));
    let ctx = Ctx::load().unwrap();
    sync::auto::set(&ctx, &game, true).unwrap();
    let record = read_json(&w.cloud.join(RECORD));
    assert_eq!((&record["tags"], &record["lines"][0]["auto"]["on"]), (&serde_json::json!(["favorite"]), &serde_json::json!(true)), "written again");
    assert_eq!(lost(&w.cloud, &places), Vec::<String>::new());

    // The version with them is restored as any other.
    let ctx = Ctx::load().unwrap();
    assert!(matches!(sync::restore(&ctx, &game, &w.v1).unwrap(), Outcome::Uploaded { .. }));
    assert_eq!(w.a.read(), "v1");
    let versions = ctx.cloud().unwrap().list_snapshots(KEY).unwrap();
    let kept = versions.iter().find(|s| s.id == w.v1).unwrap();
    assert_eq!((kept.locked, kept.comment.as_str()), (true, "renamed"));
    assert!(versions.iter().any(|s| s.id == v2));
    assert_eq!(lost(&w.cloud, &places), Vec::<String>::new());
}

/// Also inside a line's choice of online auto-sync, a sync choice's place
/// on the line it leaves and a binding's folders, what a newer Ludonimbus
/// adds stays when this build writes the record. Fails today: these three
/// types keep only the fields this build knows (`LineAuto`, `LineAt` in
/// `cloud/v2.rs`, `Bind` in `bind.rs`), so marking a game a favourite drops
/// the rest. No released Ludonimbus writes such fields yet.
#[test]
#[ignore = "fails today: LineAuto, LineAt and Bind don't keep unknown fields"]
fn fields_inside_auto_from_and_map_stay_too() {
    let _one = one_at_a_time();
    let w = World::new();
    with_choices(&w.cloud, &w.v1);
    let places = [(RECORD, "/lines/0/auto/newer"), (RECORD, "/sync/0/from/newer"), (RECORD, "/lines/0/binds/0/map/0/newer")];
    newer_fields(&w.cloud, &places);
    let ctx = Ctx::load().unwrap();
    ludonimbus_core::shelf::set(&ctx, &[KEY.to_string()], ludonimbus_core::shelf::FAVORITE, true).unwrap();
    assert_eq!(lost(&w.cloud, &places), Vec::<String>::new());
}
