//! Versions that miss a content pack (docs/archive/plan-v2.md, section 3.4, "引用的包
//! 被删了怎么办"): the mark, finding them in the clean-up without extra
//! requests, putting a pack back from the saves on a device, from zips kept
//! on it and from another pack in the cloud, making a waiting version whole
//! before it goes up, and letting go of what nobody can repair.

use chrono::{DateTime, Duration, Utc};
use ludonimbus_core::cloud::decide::{decide, Action, Base, Local};
use ludonimbus_core::cloud::line::{self, LineCache, LineView};
use ludonimbus_core::cloud::memory::{Counts, Memory};
use ludonimbus_core::cloud::packs::{self, LocalFile, Policy};
use ludonimbus_core::cloud::retention;
use ludonimbus_core::cloud::saves::{self, Draft, Open, Place, Repair, Repairs, Sources};
use ludonimbus_core::cloud::store::Store;
use ludonimbus_core::cloud::v2::{self, GameRecord, Line, Manifest, Mark};
use ludonimbus_core::cloud::whereabouts::{Cards, Game, Search};
use ludonimbus_core::moment::{self, What};
use ludonimbus_core::vv::Vv;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::OnceLock;
use tempfile::TempDir;

const GAME: &str = "stardew-7k3f";

/// Kilobytes where the real policy has megabytes: the rules are the same.
const POLICY: Policy = Policy { full_below: 4 * 1024, split_above: 64 * 1024 };

fn start() -> DateTime<Utc> {
    static START: OnceLock<DateTime<Utc>> = OnceLock::new();
    *START.get_or_init(|| Utc::now() - Duration::hours(2))
}

/// A moment later than every one handed out before.
fn tick() -> DateTime<Utc> {
    static TICKS: AtomicI64 = AtomicI64::new(0);
    start() + Duration::seconds(TICKS.fetch_add(1, Ordering::SeqCst))
}

fn place() -> Place {
    let r = GameRecord {
        id: GAME.into(),
        name: "Stardew Valley".into(),
        folders: vec![GAME.into()],
        lines: vec![Line { id: "main".into(), format: "pc".into(), scope: v2::SCOPE_SHARED.into(), path: v2::line_dir(GAME, "main"), ..Default::default() }],
        ..Default::default()
    };
    Place::of(&r, &r.lines[0])
}

fn bytes(seed: usize, len: usize) -> Vec<u8> {
    (0..len).map(|i| ((i * 31 + seed * 17) % 251) as u8).collect()
}

fn tree(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(base, &p, out);
            } else {
                let rel: Vec<String> = p.strip_prefix(base).unwrap().components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
                out.insert(rel.join("/"), std::fs::read(&p).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

fn counts(list: u32, read: u32, download: u32, write: u32, upload: u32, remove: u32) -> Counts {
    Counts { list, read, download, write, upload, remove }
}

/// One device: its saves, the line as it read it last, a folder for what
/// waits for the cloud.
struct Device {
    tmp: TempDir,
    id: &'static str,
    cache: LineCache,
    counter: u64,
}

impl Device {
    fn new(id: &'static str) -> Self {
        Device { tmp: tempfile::tempdir().unwrap(), id, cache: LineCache::default(), counter: 0 }
    }

    fn root(&self) -> PathBuf {
        self.tmp.path().join("local")
    }

    fn queue(&self) -> PathBuf {
        self.tmp.path().join("queue")
    }

    fn staging(&self) -> PathBuf {
        self.tmp.path().join("staging")
    }

    fn save(&self, path: &str, data: &[u8]) {
        let p = self.root().join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, data).unwrap();
    }

    /// Six files of 1 KiB: larger than `POLICY.full_below`, so a version
    /// built on another takes the unchanged files from its packs.
    fn large_save(&self, version: usize) {
        for n in 0..6 {
            self.save(&format!("saves/world/region{n}"), &bytes(n + 10 * version, 1024));
        }
    }

    fn files(&self) -> Vec<LocalFile> {
        let root = self.root();
        tree(&root).keys().map(|p| LocalFile::from_disk(p.clone(), root.join(p)).unwrap()).collect()
    }

    fn open(&mut self, store: &dyn Store, place: &Place) -> LineView {
        saves::open(store, place, &mut self.cache).unwrap()
    }

    /// A new version of the saves here, built on `base` (taking its unchanged
    /// files from its packs) or complete without one; staged, not uploaded.
    fn make(&mut self, store: &dyn Store, place: &Place, base: Option<&Manifest>) -> Manifest {
        let view = self.open(store, place);
        let bases: Vec<Vv> = view.head_entries().map(|h| h.vv.clone()).collect();
        let vv = ludonimbus_core::cloud::decide::next_vv(&bases, &view, self.id, self.counter);
        self.counter = vv.get(self.id);
        let d = Draft {
            vv,
            parent: base.map(|b| b.id.clone()),
            trigger: "auto-exit".into(),
            platform: "steam".into(),
            device_id: self.id.into(),
            device_name: self.id.into(),
            created_at: tick(),
            ..Default::default()
        };
        let m = saves::draft(place, &d, &self.files(), base, &POLICY);
        saves::stage(&m, &self.files(), &self.queue()).unwrap();
        m
    }

    /// [`Device::make`], then uploaded.
    fn push(&mut self, store: &dyn Store, place: &Place, base: Option<&Manifest>) -> Manifest {
        let m = self.make(store, place, base);
        self.open(store, place);
        let (queue, files) = (self.queue(), self.files());
        saves::publish(store, place, &mut self.cache, &m, &queue, &files, self.id).unwrap();
        saves::unstage(&queue, &m).unwrap();
        m
    }

    fn fetch(&self, store: &dyn Store, place: &Place, m: &Manifest, name: &str) -> anyhow::Result<BTreeMap<String, Vec<u8>>> {
        let view = saves::open(store, place, &mut LineCache::default())?;
        let dest = self.tmp.path().join(name);
        saves::fetch(store, place, &view, m, None, &dest, &self.staging())?;
        Ok(tree(&dest))
    }
}

/// Nothing refers to a pack that isn't there.
fn assert_complete(store: &Memory, place: &Place) {
    let paths: BTreeSet<String> = store.paths().into_iter().collect();
    for p in paths.iter().filter(|p| p.starts_with(&format!("{}/", place.dir()))) {
        let Some(id) = p[place.dir().len() + 1..].strip_suffix(".json") else { continue };
        if !v2::is_snapshot_id(id) {
            continue;
        }
        let m: Manifest = serde_json::from_slice(&store.peek(p).unwrap()).unwrap();
        for pack in m.packs() {
            assert!(paths.contains(&v2::pack_path(GAME, &pack)), "{p} refers to {pack}, which is gone");
        }
    }
}

/// Every pack `m` names is there.
fn assert_whole(store: &Memory, m: &Manifest) {
    for pack in m.packs() {
        assert!(store.peek(&v2::pack_path(GAME, &pack)).is_some(), "{} refers to {pack}, which is gone", m.id);
    }
}

fn marks(store: &Memory) -> BTreeSet<String> {
    store.paths().iter().filter_map(|p| p.rsplit('/').next()?.strip_suffix(v2::MARK_SUFFIX).map(str::to_string)).collect()
}

/// A large save uploaded complete (`v1`), then a version built on it
/// (`v2`): `v2` takes all but one file from `v1`'s pack.
fn two_versions(store: &Memory, a: &mut Device, place: &Place) -> (Manifest, Manifest) {
    a.large_save(1);
    let v1 = a.push(store, place, None);
    a.save("saves/world/region0", &bytes(99, 1024));
    let v2 = a.push(store, place, Some(&v1));
    assert!(v2.packs().contains(&v1.id), "the second takes files from the first one's pack");
    (v1, v2)
}

fn clean(store: &Memory, place: &Place, cache: &mut LineCache, device: &str, repairs: Option<Repairs<'_>>) -> saves::Cleaned {
    clean_by(&Cards::at_hand(), store, place, cache, device, repairs)
}

/// The daily clean-up of a game of which `cards` say what they say.
fn clean_by(cards: &Cards<'_>, store: &Memory, place: &Place, cache: &mut LineCache, device: &str, repairs: Option<Repairs<'_>>) -> saves::Cleaned {
    let mut lines = [Open { place, cache, bases: vec![] }];
    let (policy, grace) = (retention::Policy::default(), Duration::days(7));
    saves::clean_with(store, &mut lines, &policy, grace, Utc::now(), device, cards, repairs).unwrap()
}

/// One of the cards can't be understood: nobody can tell what else there is of
/// the game.
fn riddle() -> Cards<'static> {
    Cards::new(|_| Ok(Game { unsure: Some(RIDDLE.into()), ..Default::default() }))
}

const RIDDLE: &str = "the card is a riddle";

/// [`saves::put_back`] by a device that knows every folder of the game.
fn put_back(store: &Memory, place: &Place, view: &LineView, m: &Manifest, sources: Sources<'_>, by: &Device) -> Repair {
    put_back_by(&Cards::at_hand(), store, place, view, m, sources, by)
}

fn put_back_by(cards: &Cards<'_>, store: &Memory, place: &Place, view: &LineView, m: &Manifest, sources: Sources<'_>, by: &Device) -> Repair {
    let mut search = Search::new(store, place, cards);
    saves::put_back(&mut search, &[(place, view)], place, m, sources, &by.staging(), by.id, Utc::now()).unwrap()
}

/// [`saves::repair_queued`], the same way.
fn repair_queued(store: &Memory, place: &Place, view: &LineView, waiting: &Manifest, sources: Sources<'_>, by: &Device) -> anyhow::Result<Option<Manifest>> {
    repair_queued_by(&Cards::at_hand(), store, place, view, waiting, sources, by)
}

fn repair_queued_by(
    cards: &Cards<'_>,
    store: &Memory,
    place: &Place,
    view: &LineView,
    waiting: &Manifest,
    sources: Sources<'_>,
    by: &Device,
) -> anyhow::Result<Option<Manifest>> {
    let mut search = Search::new(store, place, cards);
    saves::repair_queued(&mut search, &[(place, view)], waiting, sources, &by.queue(), &by.staging())
}

#[test]
fn a_mark_holds_a_version_back_and_costs_one_read_to_learn() {
    let store = Memory::new();
    let place = place();
    let mut a = Device::new("d-a");
    let (v1, v2) = two_versions(&store, &mut a, &place);
    let mut b = Device::new("d-b");
    b.open(&store, &place);

    let view = a.open(&store, &place);
    saves::mark(&store, &place, &mut a.cache, &v2.id, std::slice::from_ref(&v1.id), "d-a", Utc::now()).unwrap();
    assert!(a.cache.snapshots[&v2.id].is_incomplete());
    assert_eq!(view.head().unwrap().id, v2.id);

    // Another device learns of it from the listing it makes anyway, and
    // reads the mark once.
    store.take();
    let seen = b.open(&store, &place);
    assert_eq!(store.take(), counts(1, 1, 0, 0, 0, 0));
    let marked = seen.get(&v2.id).unwrap();
    assert_eq!(marked.incomplete.as_ref().unwrap().missing, std::slice::from_ref(&v1.id));
    assert!(seen.newest_is_incomplete());
    b.open(&store, &place);
    assert_eq!(store.take(), counts(1, 0, 0, 0, 0, 0), "and then it is quiet again");

    // It is no newest version for any decision: a device at the first one
    // stays there, one with nothing gets the first one.
    assert_eq!(seen.usable().head().unwrap().id, v1.id);
    let at_v1 =
        Local { content_hash: Some(v1.content_hash.clone()), base: Some(Base { id: v1.id.clone(), vv: v1.vv.clone(), content_hash: v1.content_hash.clone() }) };
    assert_eq!(decide(&at_v1, &seen), Action::Nothing);
    assert_eq!(decide(&Local::default(), &seen), Action::Pull { id: v1.id.clone() });
    // The device whose saves grew from it builds on it: its new version
    // contains it, and nothing is asked.
    let grew = Local { content_hash: Some("newer".into()), base: Some(Base { id: v2.id.clone(), vv: v2.vv.clone(), content_hash: v2.content_hash.clone() }) };
    match decide(&grew, &seen) {
        Action::Push { bases, .. } => assert!(bases.contains(&v2.vv)),
        other => panic!("expected a push, got {other:?}"),
    }

    // Taken away, the version counts again.
    saves::unmark(&store, &place, &mut b.cache, &v2.id).unwrap();
    let seen = b.open(&store, &place);
    assert!(!seen.get(&v2.id).unwrap().is_incomplete());
    assert_eq!(seen.usable().head().unwrap().id, v2.id);
}

#[test]
fn clean_up_finds_a_missing_pack_with_no_extra_request() {
    let store = Memory::new();
    let place = place();
    let mut a = Device::new("d-a");
    let (v1, v2) = two_versions(&store, &mut a, &place);
    a.open(&store, &place);

    // Nothing missing: the line, its "recently deleted", the game's packs.
    store.take();
    let cleaned = clean(&store, &place, &mut a.cache, "d-x", None);
    assert_eq!(cleaned, saves::Cleaned::default());
    assert_eq!(store.take(), counts(3, 0, 0, 0, 0, 0));

    // A pack gone (deleted by hand, by an older build): the same three
    // listings find it. Each of the two versions that use it is read, for the
    // card it was made on, before it is marked.
    store.remove(&v2::pack_path(GAME, &v1.id)).unwrap();
    store.take();
    let cleaned = clean(&store, &place, &mut a.cache, "d-x", None);
    assert_eq!(store.take(), counts(3, 2, 0, 2, 0, 0));
    assert_eq!(cleaned.marked.iter().collect::<BTreeSet<_>>(), BTreeSet::from([&v1.id, &v2.id]));
    assert_eq!(marks(&store), BTreeSet::from([v1.id.clone(), v2.id.clone()]));
    assert!(cleaned.retired.is_empty(), "marked today: nothing is let go yet");
}

#[test]
fn a_pack_is_put_back_from_the_saves_on_a_device() {
    let store = Memory::new();
    let place = place();
    let mut a = Device::new("d-a");
    let (v1, v2) = two_versions(&store, &mut a, &place);
    store.remove(&v2::pack_path(GAME, &v1.id)).unwrap();
    let mut b = Device::new("d-b");
    assert!(packs::missing_pack(&b.fetch(&store, &place, &v2, "early").unwrap_err()).is_some());

    // A device that still has the first version's files: its clean-up puts
    // the pack back, whole for both versions.
    let mut c = Device::new("d-c");
    c.large_save(1);
    c.open(&store, &place);
    let local = c.files();
    let staging = c.staging();
    let read = || local.clone();
    let repairs = Repairs { local: &read, zips: &[], staging: &staging, device_name: "C" };
    let cleaned = clean(&store, &place, &mut c.cache, "d-c", Some(repairs));
    assert_eq!(cleaned.repaired.iter().collect::<BTreeSet<_>>(), BTreeSet::from([&v1.id, &v2.id]));
    assert!(cleaned.marked.is_empty());
    assert_complete(&store, &place);
    assert_eq!(b.fetch(&store, &place, &v2, "after").unwrap(), tree(&a.root()));
    b.open(&store, &place);
}

#[test]
fn a_pack_is_put_back_from_a_zip_kept_on_a_device() {
    let store = Memory::new();
    let place = place();
    let mut a = Device::new("d-a");
    let (v1, v2) = two_versions(&store, &mut a, &place);
    // The first version's pack, as a copy kept on this device.
    let kept = a.tmp.path().join("local-backups");
    std::fs::create_dir_all(&kept).unwrap();
    let zip = kept.join(format!("{}.zip", v1.id));
    std::fs::write(&zip, store.peek(&v2::pack_path(GAME, &v1.id)).unwrap()).unwrap();
    store.remove(&v2::pack_path(GAME, &v1.id)).unwrap();
    // The saves here have moved on: they hold none of it.
    a.large_save(7);

    let view = a.open(&store, &place);
    let zips = [zip];
    let sources = Sources { local: &a.files(), zips: &zips };
    let repaired = put_back(&store, &place, &view, &v2, sources, &a);
    assert_eq!(repaired, Repair::Repaired(vec![v1.id.clone()]));
    assert_complete(&store, &place);
    let b = Device::new("d-b");
    b.fetch(&store, &place, &v1, "v1").unwrap();
    b.fetch(&store, &place, &v2, "v2").unwrap();
}

#[test]
fn a_pack_is_put_back_from_another_pack_in_the_cloud() {
    let store = Memory::new();
    let place = place();
    let mut a = Device::new("d-a");
    // The same saves uploaded complete twice (two devices that each started
    // from nothing), then a version built on the second.
    a.large_save(1);
    let v1 = a.push(&store, &place, None);
    let v2 = a.push(&store, &place, None);
    a.save("saves/world/region5", &bytes(55, 1024));
    let v3 = a.push(&store, &place, Some(&v2));
    assert!(v3.packs().contains(&v2.id));
    store.remove(&v2::pack_path(GAME, &v2.id)).unwrap();
    a.large_save(8);

    // Nothing on this device has it any more; the first version's pack
    // does. Downloaded, and the pack put back from it.
    let view = a.open(&store, &place);
    let sources = Sources { local: &a.files(), zips: &[] };
    store.take();
    let repaired = put_back(&store, &place, &view, &v3, sources, &a);
    assert_eq!(repaired, Repair::Repaired(vec![v2.id.clone()]));
    let c = store.take();
    assert_eq!((c.download, c.upload), (1, 1), "{c:?}");
    assert_complete(&store, &place);
    let b = Device::new("d-b");
    assert_eq!(b.fetch(&store, &place, &v2, "v2").unwrap(), b.fetch(&store, &place, &v1, "v1").unwrap());
    b.fetch(&store, &place, &v3, "v3").unwrap();
}

/// The line came along when its card became part of another: the packs are in
/// its own folder, which isn't the card's first one. They are looked for
/// there first, and what is put back goes there.
#[test]
fn a_pack_is_put_back_into_the_lines_own_folder() {
    let store = Memory::new();
    let place = Place { folders: vec!["stardew-old".into(), GAME.into()], ..place() };
    let mut a = Device::new("d-a");
    a.large_save(1);
    a.push(&store, &place, None);
    let v2 = a.push(&store, &place, None);
    let v3 = a.push(&store, &place, None);
    for gone in [&v2, &v3] {
        store.remove(&v2::pack_path(GAME, &gone.id)).unwrap();
        saves::mark(&store, &place, &mut a.cache, &gone.id, std::slice::from_ref(&gone.id), "d-b", Utc::now()).unwrap();
    }
    a.large_save(8);

    // From the first version's pack: two listings (one per folder), and no
    // request for a pack that isn't there.
    let view = a.open(&store, &place);
    let sources = Sources { local: &a.files(), zips: &[] };
    store.take();
    let repaired = put_back(&store, &place, &view, &v2, sources, &a);
    assert_eq!(repaired, Repair::Repaired(vec![v2.id.clone()]));
    let c = store.take();
    assert_eq!((c.list, c.download, c.upload), (2, 1, 1), "{c:?}");
    assert_whole(&store, &v2);

    // Another device put the other pack back meanwhile: looked at where it
    // is, and all there.
    store.put(&v2::pack_path(GAME, &v3.id), &store.peek(&v2::pack_path(GAME, &v2.id)).unwrap());
    store.take();
    let repaired = put_back(&store, &place, &view, &v3, sources, &a);
    assert_eq!(repaired, Repair::Complete);
    let c = store.take();
    assert_eq!((c.list, c.download, c.upload), (1, 1, 0), "{c:?}");
}

/// A version that misses one pack still has what is in its others, and that
/// makes another version whole. One that waits here is packed anew from it and
/// not pointed at it: a pack put back in part is listed like any other.
#[test]
fn what_a_marked_version_still_has_is_of_use_to_others() {
    let store = Memory::new();
    let place = place();
    let mut a = Device::new("d-a");
    let (v1, v2) = two_versions(&store, &mut a, &place);
    let v3 = a.push(&store, &place, None);
    let saved = tree(&a.root());
    a.save("saves/world/region1", &bytes(44, 1024));
    let waiting = a.make(&store, &place, Some(&v3));
    assert_eq!(waiting.packs(), BTreeSet::from([v3.id.clone(), waiting.id.clone()]));
    let waits = tree(&a.root());
    for m in [&v1, &v2] {
        saves::mark(&store, &place, &mut a.cache, &m.id, std::slice::from_ref(&v1.id), "d-b", Utc::now()).unwrap();
    }
    for gone in [&v1, &v3] {
        store.remove(&v2::pack_path(GAME, &gone.id)).unwrap();
    }
    // The file the second version brought is another one here by now.
    a.save("saves/world/region0", &bytes(55, 1024));
    let view = a.open(&store, &place);
    let files = a.files();
    let sources = Sources { local: &files, zips: &[] };
    let whole = repair_queued(&store, &place, &view, &waiting, sources, &a).unwrap().unwrap();
    assert_eq!(whole.packs(), BTreeSet::from([waiting.id.clone(), format!("{}-2", waiting.id)]));
    let (queue, id) = (a.queue(), a.id);
    saves::publish(&store, &place, &mut a.cache, &whole, &queue, &files, id).unwrap();
    assert_eq!(Device::new("d-b").fetch(&store, &place, &whole, "w").unwrap(), waits);

    a.save("saves/world/region1", &bytes(11, 1024));
    let files = a.files();
    let sources = Sources { local: &files, zips: &[] };
    assert_eq!(put_back(&store, &place, &view, &v3, sources, &a), Repair::Repaired(vec![v3.id.clone()]));
    assert_eq!(Device::new("d-b").fetch(&store, &place, &v3, "w").unwrap(), saved);
}

/// The pack of `m` was put back without `file`, by a device that found it
/// nowhere: `m` is marked, and no listing says why.
fn put_back_without(store: &Memory, place: &Place, m: &Manifest, file: &str) {
    let path = v2::pack_path(GAME, &m.id);
    store.put(&path, &without(&store.peek(&path).unwrap(), file));
    marked_since(store, place, &m.id, &m.id, 0);
}

/// `pack` without `file`.
fn without(pack: &[u8], file: &str) -> Vec<u8> {
    let mut had = zip::ZipArchive::new(Cursor::new(pack)).unwrap();
    let mut has = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..had.len() {
        let entry = had.by_index_raw(i).unwrap();
        if entry.name() != format!("files/{file}") {
            has.raw_copy_file(entry).unwrap();
        }
    }
    has.finish().unwrap().into_inner()
}

/// What a version waiting here builds on was put back without a file it takes
/// from there. The file is here: it is packed anew, and nothing else is.
#[test]
fn a_waiting_version_doesnt_build_on_what_a_pack_lacks() {
    let store = Memory::new();
    let place = place();
    let mut a = Device::new("d-a");
    a.large_save(1);
    let v1 = a.push(&store, &place, None);
    a.save("saves/world/region0", &bytes(99, 1024));
    let waiting = a.make(&store, &place, Some(&v1));
    let waits = tree(&a.root());
    let here = a.files();
    let view = a.open(&store, &place);
    store.take();
    assert_eq!(repair_queued(&store, &place, &view, &waiting, Sources { local: &here, zips: &[] }, &a).unwrap(), None);
    assert_eq!(store.take(), counts(1, 0, 0, 0, 0, 0));

    put_back_without(&store, &place, &v1, "saves/world/region1");
    let mended = |a: &mut Device| {
        let view = a.open(&store, &place);
        repair_queued(&store, &place, &view, &waiting, Sources { local: &here, zips: &[] }, a).unwrap().unwrap()
    };
    let whole = mended(&mut a);
    assert_eq!(whole.packs(), BTreeSet::from([v1.id.clone(), waiting.id.clone(), format!("{}-2", waiting.id)]));
    // The mark may not say which packs: all of that version's are looked into.
    let mark = Mark { missing: vec![], since: Some(Utc::now()), device_id: "d-x".into(), ..Default::default() };
    line::write_mark(&store, place.dir(), &v1.id, &mark).unwrap();
    assert_eq!(mended(&mut a).packs(), whole.packs());
    let (queue, id) = (a.queue(), a.id);
    saves::publish(&store, &place, &mut a.cache, &whole, &queue, &here, id).unwrap();
    assert_eq!(Device::new("d-b").fetch(&store, &place, &whole, "w").unwrap(), waits);

    // Nobody has the file: it isn't uploaded as if it were whole.
    a.save("saves/world/region1", &bytes(88, 1024));
    let view = a.open(&store, &place);
    let err = repair_queued(&store, &place, &view, &waiting, Sources { local: &a.files(), zips: &[] }, &a).unwrap_err();
    assert_eq!(packs::gone_pack(&err).unwrap().pack, v1.id);
}

/// A pack put back in part has the rest: with the file it lacks from
/// elsewhere it is whole again, and another version's is with it.
#[test]
fn what_a_pack_put_back_in_part_has_is_of_use() {
    let store = Memory::new();
    let place = place();
    let mut a = Device::new("d-a");
    a.large_save(1);
    a.push(&store, &place, None);
    a.large_save(2);
    a.save("saves/world/region1", &bytes(11, 1024));
    let v2 = a.push(&store, &place, None);
    let v3 = a.push(&store, &place, None);
    let saved = tree(&a.root());
    put_back_without(&store, &place, &v2, "saves/world/region1");
    store.remove(&v2::pack_path(GAME, &v3.id)).unwrap();

    // One file is in the first version's pack, the others are in the second's.
    a.large_save(8);
    let view = a.open(&store, &place);
    let files = a.files();
    assert_eq!(put_back(&store, &place, &view, &v3, Sources { local: &files, zips: &[] }, &a), Repair::Repaired(vec![v3.id.clone()]));
    assert_eq!(Device::new("d-b").fetch(&store, &place, &v3, "w").unwrap(), saved);
    store.remove(&v2::pack_path(GAME, &v3.id)).unwrap();
    store.remove(&v2::manifest_path(place.dir(), &v3.id)).unwrap();
    let view = a.open(&store, &place);
    assert_eq!(put_back(&store, &place, &view, &v2, Sources { local: &files, zips: &[] }, &a), Repair::Repaired(vec![v2.id.clone()]));
    assert_eq!(Device::new("d-b").fetch(&store, &place, &v2, "w").unwrap(), saved);
}

/// The pack is in four folders of the game: two copies were put back for other
/// versions and lack a file each, one has other contents, one is cut off.
/// Together the first two have all of it. A version that waits builds on what
/// its own folder's copy has, and the one that was marked is whole again.
#[test]
fn what_each_copy_of_a_pack_has_counts() {
    let store = Memory::new();
    let place = Place { folders: vec![GAME.into(), "old".into(), "older".into(), "oldest".into()], ..place() };
    let own = Place { folders: vec![GAME.into()], ..place.clone() };
    let mut a = Device::new("d-a");
    a.large_save(1);
    let v1 = a.push(&store, &place, None);
    let saved = tree(&a.root());
    a.save("saves/world/region0", &bytes(99, 1024));
    let waiting = a.make(&store, &place, Some(&v1));
    let waits = tree(&a.root());
    let whole = store.peek(&v2::pack_path(GAME, &v1.id)).unwrap();
    store.put(&v2::pack_path("old", &v1.id), &without(&whole, "saves/world/region2"));
    let (elsewhere, mut other) = (Memory::new(), Device::new("d-c"));
    other.large_save(3);
    let wrong = other.push(&elsewhere, &place, None);
    store.put(&v2::pack_path("older", &v1.id), &elsewhere.peek(&v2::pack_path(GAME, &wrong.id)).unwrap());
    store.put(&v2::pack_path("oldest", &v1.id), &whole[..whole.len() / 2]);
    put_back_without(&store, &place, &v1, "saves/world/region1");
    assert_eq!(Device::new("d-b").fetch(&store, &place, &v1, "w").unwrap(), saved);
    a.large_save(8);
    let here = a.files();
    let sources = Sources { local: &here, zips: &[] };

    let view = a.open(&store, &place);
    let mended = repair_queued(&store, &place, &view, &waiting, sources, &a).unwrap().unwrap();
    let packs: Vec<&str> = mended.files.iter().filter(|f| f.path != "saves/world/region0").map(|f| f.pack.as_deref().unwrap_or(&mended.id)).collect();
    assert_eq!(packs.iter().filter(|p| **p != v1.id).count(), 1, "{packs:?}");
    let (queue, id) = (a.queue(), a.id);
    saves::publish(&store, &place, &mut a.cache, &mended, &queue, &here, id).unwrap();
    assert_eq!(Device::new("d-b").fetch(&store, &own, &mended, "w").unwrap(), waits);

    let view = a.open(&store, &place);
    assert_eq!(put_back(&store, &place, &view, &v1, sources, &a), Repair::Repaired(vec![v1.id.clone()]));
    assert_eq!(Device::new("d-b").fetch(&store, &own, &v1, "w").unwrap(), saved);
}

/// The version it builds on has left the line, and no other has the file: what
/// a copy of the pack has is taken from there all the same.
#[test]
fn what_another_copy_has_is_taken_though_no_version_names_it() {
    let store = Memory::new();
    let place = Place { folders: vec![GAME.into(), "old".into()], ..place() };
    let own = Place { folders: vec![GAME.into()], ..place.clone() };
    let mut a = Device::new("d-a");
    a.large_save(1);
    let v1 = a.push(&store, &place, None);
    a.save("saves/world/region0", &bytes(99, 1024));
    let waiting = a.make(&store, &place, Some(&v1));
    let waits = tree(&a.root());
    a.save("saves/world/region1", &bytes(77, 1024));
    let v2 = a.push(&store, &place, Some(&v1));

    let whole = store.peek(&v2::pack_path(GAME, &v1.id)).unwrap();
    store.put(&v2::pack_path(GAME, &v1.id), &without(&whole, "saves/world/region1"));
    store.put(&v2::pack_path("old", &v1.id), &without(&whole, "saves/world/region2"));
    marked_since(&store, &place, &v2.id, &v1.id, 0);
    store.remove(&v2::manifest_path(place.dir(), &v1.id)).unwrap();
    a.large_save(8);
    let here = a.files();
    let view = a.open(&store, &place);
    let mended = repair_queued(&store, &place, &view, &waiting, Sources { local: &here, zips: &[] }, &a).unwrap().unwrap();
    let (queue, id) = (a.queue(), a.id);
    saves::publish(&store, &place, &mut a.cache, &mended, &queue, &here, id).unwrap();
    assert_eq!(Device::new("d-b").fetch(&store, &own, &mended, "w").unwrap(), waits);
}

#[test]
fn a_waiting_version_takes_what_it_misses_from_elsewhere_before_it_goes_up() {
    let store = Memory::new();
    let place = place();
    let mut a = Device::new("d-a");
    a.large_save(1);
    let v1 = a.push(&store, &place, None);
    let v2 = a.push(&store, &place, None);
    a.save("saves/world/region5", &bytes(55, 1024));
    let waiting = a.make(&store, &place, Some(&v2));
    assert!(waiting.packs().contains(&v2.id));
    store.remove(&v2::pack_path(GAME, &v2.id)).unwrap();

    // Files found with the same path in a pack that is there are taken from
    // it: nothing is uploaded for them.
    let view = a.open(&store, &place);
    let files = a.files();
    let sources = Sources { local: &files, zips: &[] };
    let whole = repair_queued(&store, &place, &view, &waiting, sources, &a).unwrap().unwrap();
    assert!(!whole.packs().contains(&v2.id));
    assert!(whole.packs().contains(&v1.id));
    assert_eq!(whole.id, waiting.id);
    assert_eq!(whole.content_hash, waiting.content_hash);
    let (queue, id) = (a.queue(), a.id);
    store.take();
    saves::publish(&store, &place, &mut a.cache, &whole, &queue, &files, id).unwrap();
    // Its own pack, a look at the packs, manifest and index: what it took
    // from the gone pack went nowhere.
    assert_eq!(store.take(), counts(1, 0, 0, 2, 1, 0));
    assert_whole(&store, &whole);
    let b = Device::new("d-b");
    assert_eq!(b.fetch(&store, &place, &whole, "w").unwrap(), tree(&a.root()));

    // Nothing in the cloud has them: from the saves here, into a pack of its
    // own built beside the others.
    let mut a = Device::new("d-a2");
    let store = Memory::new();
    a.large_save(2);
    let base = a.push(&store, &place, None);
    a.save("saves/world/region5", &bytes(66, 1024));
    let waiting = a.make(&store, &place, Some(&base));
    store.remove(&v2::pack_path(GAME, &base.id)).unwrap();
    let view = a.open(&store, &place);
    let files = a.files();
    let sources = Sources { local: &files, zips: &[] };
    let whole = repair_queued(&store, &place, &view, &waiting, sources, &a).unwrap().unwrap();
    assert_eq!(whole.packs(), BTreeSet::from([waiting.id.clone(), format!("{}-2", waiting.id)]));
    assert!(a.queue().join(format!("{}-2.zip", waiting.id)).is_file());
    let (queue, id) = (a.queue(), a.id);
    saves::publish(&store, &place, &mut a.cache, &whole, &queue, &files, id).unwrap();
    assert_whole(&store, &whole);
    assert_eq!(Device::new("d-b").fetch(&store, &place, &whole, "w").unwrap(), tree(&a.root()));

    // Found nowhere: a missing pack, and nothing changes.
    let mut a = Device::new("d-a3");
    let store = Memory::new();
    a.large_save(3);
    let base = a.push(&store, &place, None);
    a.save("saves/world/region5", &bytes(77, 1024));
    let waiting = a.make(&store, &place, Some(&base));
    store.remove(&v2::pack_path(GAME, &base.id)).unwrap();
    a.large_save(4);
    let view = a.open(&store, &place);
    let files = a.files();
    let err = repair_queued(&store, &place, &view, &waiting, Sources { local: &files, zips: &[] }, &a).unwrap_err();
    assert_eq!(packs::gone_pack(&err).unwrap().pack, base.id);
}

/// Mark `id` as found missing `days` ago.
fn marked_since(store: &Memory, place: &Place, id: &str, pack: &str, days: i64) {
    let mark = Mark { missing: vec![pack.to_string()], since: Some(Utc::now() - Duration::days(days)), device_id: "d-x".into(), ..Default::default() };
    line::write_mark(store, place.dir(), id, &mark).unwrap();
}

#[test]
fn what_nobody_can_repair_is_let_go_after_fourteen_days() {
    let store = Memory::new();
    let place = place();
    let mut a = Device::new("d-a");
    a.large_save(1);
    let v1 = a.push(&store, &place, None);
    a.save("saves/world/region0", &bytes(99, 1024));
    let v2 = a.push(&store, &place, Some(&v1));
    // Its own pack is gone; the first version is whole.
    store.remove(&v2::pack_path(GAME, &v2.id)).unwrap();
    let mut b = Device::new("d-b");
    let staging = b.staging();
    let nothing = Vec::new;
    let repairs = Repairs { local: &nothing, zips: &[], staging: &staging, device_name: "B" };

    marked_since(&store, &place, &v2.id, &v2.id, 3);
    b.open(&store, &place);
    let cleaned = clean(&store, &place, &mut b.cache, "d-b", Some(repairs));
    assert!(cleaned.retired.is_empty() && cleaned.repaired.is_empty(), "{cleaned:?}");

    marked_since(&store, &place, &v2.id, &v2.id, 15);
    let cleaned = clean(&store, &place, &mut b.cache, "d-b", Some(repairs));
    assert_eq!(cleaned.retired, std::slice::from_ref(&v2.id));
    // In "recently deleted", saying why; the line moves on.
    let trashed = saves::trashed(&store, &place).unwrap();
    assert_eq!(trashed.len(), 1);
    assert_eq!(trashed[0].snapshot.id, v2.id);
    assert_eq!(trashed[0].reason.as_deref(), Some(saves::RETIRED));
    assert!(marks(&store).is_empty());
    let view = b.open(&store, &place);
    assert_eq!(view.head().unwrap().id, v1.id);
}

#[test]
fn the_only_version_stays_marked_and_its_writer_lets_go_at_once() {
    // The only version of the line: kept, marked, however long.
    let store = Memory::new();
    let place = place();
    let mut a = Device::new("d-a");
    a.large_save(1);
    let only = a.push(&store, &place, None);
    store.remove(&v2::pack_path(GAME, &only.id)).unwrap();
    marked_since(&store, &place, &only.id, &only.id, 40);
    let staging = a.staging();
    let nothing = Vec::new;
    let repairs = Repairs { local: &nothing, zips: &[], staging: &staging, device_name: "A" };
    a.open(&store, &place);
    let cleaned = clean(&store, &place, &mut a.cache, "d-a", Some(repairs));
    assert!(cleaned.retired.is_empty());
    assert_eq!(marks(&store), BTreeSet::from([only.id.clone()]));

    // Its writer, finding one of its own it can't repair, lets it go the
    // first time: it had its chance.
    let store = Memory::new();
    let mut a = Device::new("d-a");
    a.large_save(1);
    let v1 = a.push(&store, &place, None);
    a.save("saves/world/region0", &bytes(99, 1024));
    let v2 = a.push(&store, &place, Some(&v1));
    store.remove(&v2::pack_path(GAME, &v2.id)).unwrap();
    a.large_save(5);
    let files = a.files();
    let read = || files.clone();
    let staging = a.staging();
    let repairs = Repairs { local: &read, zips: &[], staging: &staging, device_name: "A" };
    a.open(&store, &place);
    let cleaned = clean(&store, &place, &mut a.cache, "d-a", Some(repairs));
    assert_eq!(cleaned.marked, std::slice::from_ref(&v2.id));
    assert_eq!(cleaned.retired, std::slice::from_ref(&v2.id));
    assert_complete(&store, &place);
}

// ------------------------------------------------- while nobody can tell

/// A pack isn't found while one of the game's cards is a riddle: it may be in
/// a folder only that card names. No version is marked for it and none is let
/// go, neither after its fourteen days nor by who wrote it. Once the card is
/// understood it is as always.
#[test]
fn a_clean_up_takes_nothing_for_gone_while_nobody_can_tell() {
    let store = Memory::new();
    let place = place();
    let mut a = Device::new("d-a");
    let (v1, v2) = two_versions(&store, &mut a, &place);
    let own = v2::pack_path(GAME, &v2.id);
    store.remove(&own).unwrap();
    a.large_save(5);
    let (files, staging) = (a.files(), a.staging());
    let read = || files.clone();
    let repairs = Repairs { local: &read, zips: &[], staging: &staging, device_name: "A" };
    for (marked, with) in [(false, None), (false, Some(repairs)), (true, None), (true, Some(repairs))] {
        if marked {
            marked_since(&store, &place, &v2.id, &v2.id, 20);
        }
        let before = store.paths();
        let mut cache = LineCache::default();
        let cleaned = clean_by(&riddle(), &store, &place, &mut cache, "d-a", with);
        assert_eq!(cleaned, saves::Cleaned { held: cleaned.held.clone(), ..Default::default() }, "marked {marked}");
        assert_eq!(store.paths(), before, "marked {marked}");
        assert_eq!(cleaned.held.as_deref(), Some(RIDDLE), "marked {marked}");
    }

    let cleaned = clean(&store, &place, &mut LineCache::default(), "d-a", Some(repairs));
    assert_eq!((cleaned.retired, cleaned.held), (vec![v2.id.clone()], None));
    assert_eq!(a.open(&store, &place).head().unwrap().id, v1.id);
}

/// What is found is there, whatever nobody can tell: a mark that was wrong goes.
#[test]
fn a_mark_that_was_wrong_goes_while_nobody_can_tell() {
    let store = Memory::new();
    let place = Place { folders: vec!["stardew-old".into(), GAME.into()], ..place() };
    let mut a = Device::new("d-a");
    a.large_save(1);
    let v1 = a.push(&store, &place, None);
    let (home, old) = (v2::pack_path(GAME, &v1.id), v2::pack_path("stardew-old", &v1.id));
    let pack = store.peek(&home).unwrap();
    let nothing = Vec::new;
    let staging = a.staging();
    let repairs = Repairs { local: &nothing, zips: &[], staging: &staging, device_name: "A" };
    for there in [&home, &old] {
        for path in [&home, &old] {
            let _ = store.remove(path);
        }
        store.put(there, &pack);
        marked_since(&store, &place, &v1.id, &v1.id, 20);
        a.open(&store, &place);
        let cleaned = clean_by(&riddle(), &store, &place, &mut a.cache, "d-a", Some(repairs));
        assert_eq!((&cleaned.repaired, &cleaned.held), (&vec![v1.id.clone()], &None), "{there}");
        assert!(marks(&store).is_empty(), "{there}");
        assert_eq!(store.peek(&home).as_ref(), Some(&pack), "{there}: where the line's packs are");
    }
}

/// A pack no version of the lines at hand uses goes after a week, unless a
/// line of a card that isn't known yet uses it, or nobody can tell whether
/// there is such a line.
#[test]
fn a_clean_up_asks_the_cards_before_it_deletes_a_pack() {
    let store = Memory::new();
    let (place, mut a) = (place(), Device::new("d-a"));
    a.large_save(1);
    a.push(&store, &place, None);
    // What another line of the game has, its pack in this folder.
    let other = Place {
        game: "stardew-gog".into(),
        folders: vec!["stardew-gog".into(), GAME.into()],
        dirs: vec![v2::line_dir("stardew-gog", "main")],
        ..place.clone()
    };
    let mut b = Device::new("d-b");
    b.large_save(2);
    let theirs = b.push(&store, &other, None);
    let old = ulid::Ulid::from_datetime((Utc::now() - Duration::days(30)).into()).to_string();
    let m = Manifest { id: old.clone(), ..theirs.clone() };
    line::write_manifest(&store, other.dir(), &m).unwrap();
    let pack = v2::pack_path(GAME, &old);
    store.put(&pack, &store.peek(&v2::pack_path("stardew-gog", &theirs.id)).unwrap());

    let says = |lines: Vec<Place>, unsure: Option<&str>| {
        let game = Game { lines, unsure: unsure.map(str::to_string), ..Default::default() };
        Cards::new(move |_| Ok(game.clone()))
    };
    let mut cleaned = |cards: &Cards<'_>| clean_by(cards, &store, &place, &mut a.cache, "d-a", None);
    let known = vec![place.clone(), other.clone()];
    let c = cleaned(&says(vec![place.clone()], Some(RIDDLE)));
    assert_eq!((c.packs, c.held.as_deref()), (vec![], Some(RIDDLE)));
    let c = cleaned(&says(known.clone(), None));
    assert_eq!((c.packs, c.held), (vec![], None));
    // In "recently deleted" it can come back, and needs its pack.
    let view = saves::open(&store, &other, &mut LineCache::default()).unwrap();
    saves::trash(&store, &other, &view, &old, "B", Utc::now()).unwrap();
    assert!(cleaned(&says(known.clone(), None)).packs.is_empty());
    assert!(store.peek(&pack).is_some());
    // Gone for good over there: nothing uses it any more.
    saves::purge(&store, &other, &old).unwrap();
    // A version of theirs nobody can read here may, deleted or not.
    let odd = ulid::Ulid::new().to_string();
    for path in [v2::manifest_path(other.dir(), &odd), v2::trash_path(other.dir(), &odd)] {
        store.put(&path, b"{");
        assert!(cleaned(&says(known.clone(), None)).packs.is_empty(), "{path}");
        store.remove(&path).unwrap();
    }
    assert_eq!(cleaned(&says(known, None)).packs, [old]);
    assert!(store.peek(&pack).is_none());
}

/// This device can't unpack anything (its disk is full): that says nothing
/// about the versions. They are left for another day, and the clean-up goes on.
#[test]
fn a_full_disk_here_makes_no_version_incomplete() {
    let store = Memory::new();
    let place = place();
    let mut a = Device::new("d-a");
    let (v1, v2) = two_versions(&store, &mut a, &place);
    store.remove(&v2::pack_path(GAME, &v1.id)).unwrap();
    let full = a.tmp.path().join("full");
    std::fs::write(&full, b"").unwrap();
    let nothing = Vec::new;
    let repairs = Repairs { local: &nothing, zips: &[], staging: &full, device_name: "A" };
    let cleaned = clean(&store, &place, &mut a.cache, "d-a", Some(repairs));
    assert!(cleaned.held.is_some(), "{cleaned:?}");
    assert!(cleaned.marked.is_empty() && cleaned.retired.is_empty(), "{cleaned:?}");
    assert!(marks(&store).is_empty());

    // A zip kept here that can't be unpacked for that reason is no zip that
    // holds nothing.
    let zip = a.tmp.path().join(format!("{}.zip", v1.id));
    a.large_save(1);
    let made = saves::draft(&place, &Draft { created_at: tick(), device_id: "d-a".into(), ..Default::default() }, &a.files(), None, &POLICY);
    std::fs::copy(packs::build(&made, &made.id, &a.files(), &a.staging()).unwrap(), &zip).unwrap();
    a.large_save(8);
    let held = packs::zip_contents(&zip);
    assert_eq!(held.len(), 6);
    let wanted: Vec<_> = held.iter().collect();
    assert!(packs::unzip(&zip, &wanted, &full).is_err());
    std::fs::write(&zip, b"half a zip").unwrap();
    assert!(packs::unzip(&zip, &wanted, &a.staging().join("out")).unwrap().is_err());
    let view = a.open(&store, &place);
    assert_eq!(view.head().unwrap().id, v2.id);

    // Nor is anything lost for it: the zip is whole, and there is no room to
    // unpack it.
    if cfg!(debug_assertions) {
        a.large_save(1);
        std::fs::copy(packs::build(&made, &made.id, &a.files(), &a.staging()).unwrap(), &zip).unwrap();
        a.large_save(8);
        let (cards, staging) = (Cards::at_hand(), a.staging());
        let mut search = Search::new(&store, &place, &cards);
        let sources = Sources { local: &a.files(), zips: &[zip] };
        let no_room = |what: What, file: &Path| match what == What::Write && file.ends_with("region0") {
            true => Err(std::io::Error::from(std::io::ErrorKind::StorageFull)),
            false => Ok(()),
        };
        let outcome = moment::watch(no_room, || saves::put_back(&mut search, &[(&place, &view)], &place, &v1, sources, &staging, a.id, Utc::now()));
        assert!(outcome.is_err(), "{outcome:?}");
        assert_eq!(put_back(&store, &place, &view, &v1, sources, &a), Repair::Repaired(vec![v1.id.clone()]));
    }
}

/// The copy in the line's own folder isn't whole, one elsewhere is. It is put
/// right from that, unless a version nobody here knows of may need what only
/// the bad copy has.
#[test]
fn a_damaged_copy_is_put_right_from_the_other_folder() {
    let store = Memory::new();
    let place = Place { folders: vec!["stardew-old".into(), GAME.into()], ..place() };
    let mut a = Device::new("d-a");
    a.large_save(1);
    let v1 = a.push(&store, &place, None);
    let (home, old) = (v2::pack_path(GAME, &v1.id), v2::pack_path("stardew-old", &v1.id));
    let whole = store.peek(&home).unwrap();
    let half = whole[..whole.len() / 2].to_vec();
    store.put(&old, &whole);
    store.put(&home, &half);
    a.large_save(8);
    marked_since(&store, &place, &v1.id, &v1.id, 1);
    let view = a.open(&store, &place);
    let sources = Sources { local: &a.files(), zips: &[] };
    assert_eq!(put_back_by(&riddle(), &store, &place, &view, &v1, sources, &a), Repair::Unsure(RIDDLE.into()));
    assert_eq!(store.peek(&home), Some(half.clone()));

    assert_eq!(put_back(&store, &place, &view, &v1, sources, &a), Repair::Repaired(vec![v1.id.clone()]));
    assert_eq!(store.peek(&old), Some(whole));
    let alone = Place { folders: vec![GAME.into()], ..place.clone() };
    saves::unmark(&store, &place, &mut a.cache, &v1.id).unwrap();
    let got = Device::new("d-b").fetch(&store, &alone, &v1, "own folder").unwrap();
    assert_eq!(got.len(), 6);
    // Neither is: nothing is left of it, which is certain.
    store.put(&home, &half);
    store.put(&old, &half);
    marked_since(&store, &place, &v1.id, &v1.id, 1);
    let view = a.open(&store, &place);
    assert_eq!(put_back(&store, &place, &view, &v1, sources, &a), Repair::Lost(vec![v1.id.clone()]));
    assert_eq!(put_back_by(&riddle(), &store, &place, &view, &v1, sources, &a), Repair::Unsure(RIDDLE.into()));
}

/// A pack that is nowhere is put back from what is here also while nobody can
/// tell, when it comes out whole for every version that is known to use it.
/// With less, it isn't: the version that lacks something would be marked.
#[test]
fn a_pack_is_put_back_in_part_only_when_all_is_known() {
    let store = Memory::new();
    let place = place();
    let mut a = Device::new("d-a");
    let (v1, v2) = two_versions(&store, &mut a, &place);
    let pack = v2::pack_path(GAME, &v1.id);
    store.remove(&pack).unwrap();
    let view = a.open(&store, &place);
    // The saves here are the second version's: one file of the first is
    // nowhere.
    let files = a.files();
    let sources = Sources { local: &files, zips: &[] };
    assert_eq!(put_back_by(&riddle(), &store, &place, &view, &v2, sources, &a), Repair::Unsure(RIDDLE.into()));
    assert!(store.peek(&pack).is_none() && marks(&store).is_empty());
    assert_eq!(put_back(&store, &place, &view, &v2, sources, &a), Repair::Repaired(vec![v1.id.clone()]));
    assert_eq!(marks(&store), BTreeSet::from([v1.id.clone()]));

    // All of it here.
    store.remove(&pack).unwrap();
    saves::unmark(&store, &place, &mut a.cache, &v1.id).unwrap();
    a.large_save(1);
    let view = a.open(&store, &place);
    let sources = Sources { local: &a.files(), zips: &[] };
    assert_eq!(put_back_by(&riddle(), &store, &place, &view, &v2, sources, &a), Repair::Repaired(vec![v1.id.clone()]));
    assert!(marks(&store).is_empty());
    assert_complete(&store, &place);
    let b = Device::new("d-b");
    b.fetch(&store, &place, &v1, "v1").unwrap();
    b.fetch(&store, &place, &v2, "v2").unwrap();
}

/// A version that waited takes files from a pack that isn't found. While
/// nobody can tell whether it is gone the version isn't given up for it; what
/// is found elsewhere is taken all the same.
#[test]
fn a_waiting_version_is_not_given_up_while_nobody_can_tell() {
    let store = Memory::new();
    let place = place();
    let mut a = Device::new("d-a");
    a.large_save(3);
    let base = a.push(&store, &place, None);
    a.save("saves/world/region5", &bytes(77, 1024));
    let waiting = a.make(&store, &place, Some(&base));
    store.remove(&v2::pack_path(GAME, &base.id)).unwrap();
    let view = a.open(&store, &place);
    let here = a.files();
    a.large_save(4);
    let changed = a.files();
    let err = repair_queued_by(&riddle(), &store, &place, &view, &waiting, Sources { local: &changed, zips: &[] }, &a).unwrap_err();
    assert_eq!(packs::missing_pack(&err).unwrap().pack, base.id);
    assert!(packs::gone_pack(&err).is_none(), "{err:#}");

    // Its files are here again.
    a.large_save(3);
    let whole = repair_queued_by(&riddle(), &store, &place, &view, &waiting, Sources { local: &here, zips: &[] }, &a).unwrap().unwrap();
    assert!(!whole.packs().contains(&base.id));
    assert_eq!(whole.content_hash, waiting.content_hash);
}
