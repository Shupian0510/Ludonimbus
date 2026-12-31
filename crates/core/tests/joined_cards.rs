//! Two entries of one game that the user links ("Link another version…"):
//! their cards become one, and each version keeps its save line. A device
//! that knows such a line only from before still gets every new save of it,
//! and never takes a complete version for one that misses a pack (#413).
//!
//! Every device has its data folder and its game in a temporary folder; the
//! cloud is in memory. The data directory is chosen through an environment
//! variable, so the tests take turns.

use anyhow::Result;
use chrono::{Duration, Utc};
use ludonimbus_core::cloud::memory::Memory;
use ludonimbus_core::cloud::store::{Entry, Store};
use ludonimbus_core::cloud::v2::{GameRecord, Manifest};
use ludonimbus_core::cloud::{self, Cloud, Unavailable};
use ludonimbus_core::config::{self, AppConfig, CloudConfig, GameEntry};
use ludonimbus_core::snapshot::Trigger;
use ludonimbus_core::sync::{self, Ctx, LineChoice, Outcome, Resolution, Status};
use ludonimbus_core::{savelib, state};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use tempfile::TempDir;

static ENV: Mutex<()> = Mutex::new(());

/// The line of the second version, and where a device that knows it from
/// before looks for its packs.
const LINE: &str = "games/duo-gog/saves/main";
const PACKS: &str = "games/duo-gog/packs";
/// Where every new pack of the card went up to 1.1.1.
const FIRST: &str = "games/duo/packs";

/// One cloud in memory for every device, which writes down the requests.
#[derive(Clone, Default)]
struct Shared {
    inner: Arc<Memory>,
    log: Arc<Mutex<Vec<String>>>,
    /// The next request with this in it gets no answer.
    loses: Arc<Mutex<Option<String>>>,
    /// The file with this path is there, but listings leave it out.
    hides: Arc<Mutex<Option<String>>>,
    /// Once a request with this in it comes, another device has made this of
    /// the cloud.
    becomes: Arc<Mutex<Option<(String, Files)>>>,
}

type Files = BTreeMap<String, Vec<u8>>;

impl Shared {
    fn reach(&self, what: &str, path: &str) -> Result<()> {
        let request = format!("{what} {path}");
        if let Some((_, files)) = self.becomes.lock().unwrap().take_if(|(at, _)| request.contains(at.as_str())) {
            self.turn_into(&files);
        }
        let lost = self.loses.lock().unwrap().take_if(|at| request.contains(at.as_str())).is_some();
        self.log.lock().unwrap().push(request);
        match lost {
            true => Err(Unavailable("the test lost the answer".into()).into()),
            false => Ok(()),
        }
    }

    /// The requests since the last call.
    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut *self.log.lock().unwrap())
    }

    fn has(&self, path: &str) -> bool {
        self.inner.peek(path).is_some()
    }

    fn json<T: serde::de::DeserializeOwned>(&self, path: &str) -> T {
        serde_json::from_slice(&self.inner.peek(path).unwrap_or_else(|| panic!("no {path}"))).unwrap()
    }

    fn lose(&self, request: &str) {
        *self.loses.lock().unwrap() = Some(request.to_string());
    }

    fn hide(&self, path: Option<&str>) {
        *self.hides.lock().unwrap() = path.map(str::to_string);
    }

    fn everything(&self) -> Files {
        self.inner.paths().into_iter().map(|p| (p.clone(), self.inner.peek(&p).unwrap())).collect()
    }

    fn turn_into(&self, files: &Files) {
        for path in self.inner.paths().into_iter().filter(|p| !files.contains_key(p)) {
            self.inner.remove(&path).unwrap();
        }
        for (path, data) in files {
            self.inner.put(path, data);
        }
    }

    /// What was done since the cloud was `before` is done only once the next
    /// request with `at` in it comes.
    fn only_then(&self, before: &Files, at: &str) {
        let after = self.everything();
        self.turn_into(before);
        *self.becomes.lock().unwrap() = Some((at.to_string(), after));
    }

    fn marks(&self) -> Vec<String> {
        self.inner.paths().into_iter().filter(|p| p.ends_with(".incomplete.json")).collect()
    }

    /// `version` (of [`LINE`]) is marked as missing its pack, as a device does
    /// that knows only the line's own folder and never looks for another.
    fn mark(&self, version: &str) {
        let mark = format!(r#"{{"missing":["{version}"],"since":"{}","deviceId":"deck"}}"#, Utc::now().to_rfc3339());
        self.inner.put(&format!("{LINE}/{version}.incomplete.json"), mark.as_bytes());
    }

    fn packs(&self) -> Vec<String> {
        self.inner.paths().into_iter().filter(|p| p.contains("/packs/")).collect()
    }

    /// The packs of `version` (of [`LINE`]) are where Ludonimbus up to 1.1.1
    /// puts them: in the first folder of the card it knows, which its version
    /// names.
    fn as_before(&self, version: &str) {
        let made = format!("{LINE}/{version}.json");
        let made_on = Manifest { game: "duo".into(), ..self.json(&made) };
        self.inner.put(&made, &serde_json::to_vec(&made_on).unwrap());
        let own = self.inner.paths().into_iter().filter(|p| p.starts_with(&format!("{PACKS}/{version}")));
        for path in own.collect::<Vec<_>>() {
            self.inner.put(&path.replace(PACKS, FIRST), &self.inner.peek(&path).unwrap());
            self.inner.remove(&path).unwrap();
        }
        assert!(self.has(&format!("{FIRST}/{version}.zip")));
    }

    /// `version` (of [`LINE`]) as one made `days` ago, which waited on its
    /// device for that long: its id. A clean-up tells the age of a pack from
    /// that.
    fn waited(&self, version: &str, days: i64) -> String {
        let made = Utc::now() - Duration::days(days);
        let id = ulid::Ulid::from_datetime(made.into()).to_string();
        for path in self.inner.paths().into_iter().filter(|p| p.contains(version)) {
            let mut data = self.inner.peek(&path).unwrap();
            if path.ends_with(".json") {
                let m = Manifest { id: id.clone(), created_at: made, ..serde_json::from_slice(&data).unwrap() };
                data = serde_json::to_vec(&m).unwrap();
            }
            self.inner.put(&path.replace(version, &id), &data);
            self.inner.remove(&path).unwrap();
        }
        id
    }

    /// The card of the second version doesn't say that it became part of the
    /// first one: who joined them was cut off after the first of two writes.
    fn half_joined(&self) {
        let card = GameRecord { merged_into: None, ..self.json("library/duo-gog.json") };
        self.inner.put("library/duo-gog.json", &serde_json::to_vec(&card).unwrap());
    }
}

impl Store for Shared {
    fn kind(&self) -> &'static str {
        "memory"
    }
    fn label(&self) -> String {
        "memory".to_string()
    }
    fn check(&self) -> Result<()> {
        Ok(())
    }
    fn list(&self, dir: &str) -> Result<Vec<Entry>> {
        self.reach("list", dir)?;
        let mut entries = self.inner.list(dir)?;
        if let Some(hidden) = &*self.hides.lock().unwrap() {
            entries.retain(|e| format!("{dir}/{}", e.name) != *hidden);
        }
        Ok(entries)
    }
    fn read(&self, path: &str) -> Result<Option<Vec<u8>>> {
        self.reach("read", path)?;
        self.inner.read(path)
    }
    fn download(&self, path: &str, dest: &Path) -> Result<()> {
        self.reach("download", path)?;
        self.inner.download(path, dest)
    }
    fn write(&self, path: &str, data: &[u8]) -> Result<()> {
        self.reach("write", path)?;
        self.inner.write(path, data)
    }
    fn upload(&self, path: &str, src: &Path) -> Result<()> {
        self.reach("upload", path)?;
        self.inner.upload(path, src)
    }
    fn remove(&self, path: &str) -> Result<()> {
        self.reach("remove", path)?;
        self.inner.remove(path)
    }
    /// Small files it has served are kept on the device, as with a cloud
    /// that is far away; each test has its own.
    fn cache_scope(&self) -> Option<String> {
        Some(format!("{:p}", self.inner))
    }
}

/// One version of the game on one device.
struct Copy {
    home: PathBuf,
    saves: PathBuf,
    key: &'static str,
    store: Shared,
}

impl Copy {
    fn new(root: &Path, store: &Shared, device: &str, key: &'static str, name: &str, saves: &str) -> Copy {
        let (home, game) = (root.join(format!("home-{device}")), root.join(format!("{device}-{key}")));
        let copy = Copy { saves: game.join(saves), home, key, store: store.clone() };
        fs::create_dir_all(&copy.saves).unwrap();
        fs::write(game.join("game.exe"), b"exe").unwrap();
        let entry = GameEntry {
            key: key.into(),
            name: name.into(),
            exe: Some(game.join("game.exe")),
            saves: vec![format!("{{install}}/{saves}/**")],
            auto_sync: true,
            ..Default::default()
        };
        let known = copy.home.exists();
        fs::create_dir_all(&copy.home).unwrap();
        copy.here();
        config::update(|c| {
            if !known {
                *c = AppConfig::default();
                c.device.name = device.to_string();
                c.cloud = CloudConfig::None;
            }
            c.games.push(entry);
            Ok(())
        })
        .unwrap();
        copy
    }

    fn here(&self) {
        std::env::set_var("LUDONIMBUS_HOME", &self.home);
    }

    /// The device, looking at the cloud anew.
    fn ctx(&self) -> Ctx {
        self.here();
        let cfg = config::load().unwrap();
        let cloud = Cloud::new(Box::new(self.store.clone()), &cfg.device.id, &cfg.device.name);
        Ctx::with_cloud(cfg, cloud)
    }

    /// A program that has read the cards, and keeps what it read for a while.
    fn running(&self) -> Ctx {
        let ctx = self.ctx();
        ctx.cloud().unwrap().library().unwrap();
        ctx
    }

    fn sync(&self, trigger: Trigger) -> Result<Outcome> {
        self.sync_in(&self.ctx(), trigger)
    }

    fn sync_in(&self, ctx: &Ctx, trigger: Trigger) -> Result<Outcome> {
        self.here();
        sync::sync(ctx, &ctx.game(self.key).unwrap(), Resolution::Auto, trigger)
    }

    /// The game starts; what the sync before it did.
    fn starts(&self) -> Result<Outcome> {
        self.sync(Trigger::PreLaunch)
    }

    /// The game starts with the version `id` and the saves `content`.
    fn gets(&self, id: &str, content: &str) {
        match self.starts().unwrap() {
            Outcome::Pulled { id: got, .. } if got == id => assert_eq!(self.read(), content),
            other => panic!("{content}: expected {id}, got {other:?}"),
        }
    }

    /// It is played until its saves are `content`, a day after the device last
    /// looked at the game's card. The version that goes up.
    fn plays(&self, content: &str) -> String {
        self.on(|line| line.checked_at = Some(Utc::now() - Duration::days(2)));
        self.plays_in(&self.ctx(), content)
    }

    /// [`Copy::plays`], synced by the program `ctx` belongs to. The card is
    /// looked at no sooner than otherwise.
    fn plays_in(&self, ctx: &Ctx, content: &str) -> String {
        fs::write(self.saves.join("slot1.sav"), content).unwrap();
        match self.sync_in(ctx, Trigger::AutoExit).unwrap() {
            Outcome::Uploaded { id } => id,
            other => panic!("{content}: expected an upload, got {other:?}"),
        }
    }

    /// [`Copy::plays_in`] on the day the old versions are cleaned up.
    fn plays_and_cleans(&self, ctx: &Ctx, content: &str) -> String {
        self.here();
        state::update_game(self.key, |g| g.cleaned_at = Some(Utc::now() - Duration::days(2))).unwrap();
        let id = self.plays_in(ctx, content);
        let cleaned = state::game(self.key).cleaned_at.unwrap();
        assert!(Utc::now() - cleaned < Duration::hours(1), "it was cleaned up");
        id
    }

    /// What this device remembers of the line is from before the cards became
    /// one.
    fn forgets_the_card(&self) {
        self.on(|line| (line.game, line.folders) = ("duo-gog".into(), vec!["duo-gog".into()]));
    }

    /// It starts with the saves `from` of another device first.
    fn starts_and_plays(&self, from: &str, content: &str) -> String {
        self.starts().unwrap();
        assert_eq!(self.read(), from);
        self.plays(content)
    }

    fn read(&self) -> String {
        fs::read_to_string(self.saves.join("slot1.sav")).unwrap_or_default()
    }

    fn on(&self, change: impl Fn(&mut state::LineRef)) {
        self.here();
        state::update_game(self.key, |g| {
            if let Some(line) = g.line.as_mut() {
                change(line);
            }
        })
        .unwrap();
    }

    /// The folders this device looks for packs in.
    fn folders(&self) -> Vec<String> {
        self.here();
        state::game(self.key).line.unwrap().folders
    }
}

/// A PC that has the game twice, and a Deck that has the second version.
struct Duo {
    store: Shared,
    steam: Copy,
    gog: Copy,
    deck: Copy,
    tmp: TempDir,
    _turn: MutexGuard<'static, ()>,
}

/// Both versions have saves in the cloud, and the Deck has those of its own.
fn apart() -> Duo {
    let turn = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = tempfile::tempdir().unwrap();
    let store = Shared::default();
    let steam = Copy::new(tmp.path(), &store, "PC", "duo", "Duo", "save");
    let gog = Copy::new(tmp.path(), &store, "PC", "duo-gog", "Duo GOG", "profile");
    let deck = Copy::new(tmp.path(), &store, "Deck", "duo-gog", "Duo GOG", "profile");
    steam.plays("s1");
    deck.gets(&gog.plays("g1"), "g1");
    Duo { store, steam, gog, deck, tmp, _turn: turn }
}

impl Duo {
    /// The user links the two versions on the PC and plays them: one card from
    /// here on, which took over the second version's line. The Deck knows
    /// nothing of that.
    fn join(&self) {
        let ctx = self.steam.ctx();
        savelib::link(Some(ctx.cloud().unwrap()), &["duo".into(), "duo-gog".into()]).unwrap();
        self.steam.plays("s2");
        self.deck.gets(&self.gog.plays("g2"), "g2");
        self.steam.plays("s3");

        let card: GameRecord = self.store.json("library/duo.json");
        assert_eq!(card.folders, ["duo", "duo-gog"]);
        assert!(card.lines.iter().any(|l| l.path == LINE));
        assert_eq!(self.store.json::<GameRecord>("library/duo-gog.json").merged_into.as_deref(), Some("duo"));
        assert_eq!(self.deck.folders(), ["duo-gog"]);
        self.store.asked();
    }
}

fn joined() -> Duo {
    let duo = apart();
    duo.join();
    duo
}

/// The requests a start of the game takes that gets the version `id`, up to
/// where its pack is downloaded.
fn a_new_version(id: &str) -> Vec<String> {
    vec![format!("list {LINE}"), format!("read {LINE}/index.json"), format!("read {LINE}/{id}.json")]
}

/// The requests of the last start of the game, with `more` after those of
/// every start that gets a new version.
fn asks_for(duo: &Duo, id: &str, more: &[String]) {
    assert_eq!(duo.store.asked(), [a_new_version(id), more.to_vec()].concat());
}

/// Nothing says of any version that it misses a pack.
fn nothing_is_marked(duo: &Duo) {
    assert_eq!(duo.store.marks(), Vec::<String>::new());
}

/// The versions and packs the cloud has.
fn versions(duo: &Duo) -> Vec<String> {
    duo.store.inner.paths().into_iter().filter(|p| p.starts_with("games/") && (p.contains("/saves/") || p.contains("/packs/"))).collect()
}

/// Everything of `before` is still in the cloud, nothing is marked, and
/// nothing is in "Recently deleted".
fn nothing_is_lost(duo: &Duo, before: &[String]) {
    let now = duo.store.inner.paths();
    assert_eq!(before.iter().filter(|p| !now.contains(p)).collect::<Vec<_>>(), Vec::<&String>::new(), "gone");
    assert_eq!(now.iter().filter(|p| p.contains("/trash/")).collect::<Vec<_>>(), Vec::<&String>::new(), "let go");
    nothing_is_marked(duo);
}

#[test]
fn a_device_that_knows_the_line_from_before_gets_the_new_saves() {
    let duo = joined();
    let id = duo.gog.plays("g3");
    // Where a device looks that knows of no other folder: also one whose
    // Ludonimbus never looks a second time.
    assert!(duo.store.has(&format!("{PACKS}/{id}.zip")));
    assert!(!duo.store.has(&format!("{FIRST}/{id}.zip")));

    duo.store.asked();
    duo.deck.gets(&id, "g3");
    asks_for(&duo, &id, &[format!("download {PACKS}/{id}.zip")]);
    nothing_is_marked(&duo);

    // Once it knows the card as it is now, that costs no request more.
    duo.deck.plays("g4");
    assert_eq!(duo.deck.folders(), ["duo", "duo-gog"]);
    let id = duo.gog.starts_and_plays("g4", "g5");
    assert!(duo.store.has(&format!("{PACKS}/{id}.zip")));
    duo.store.asked();
    duo.deck.gets(&id, "g5");
    asks_for(&duo, &id, &[format!("download {PACKS}/{id}.zip")]);

    // The version that had the card all along is where it was.
    let id = duo.steam.plays("s4");
    assert!(duo.store.has(&format!("{FIRST}/{id}.zip")));
    nothing_is_marked(&duo);
}

/// A device with Ludonimbus 1.1.1 or older puts the packs of every line into
/// the card's first folder. The card says which that is.
#[test]
fn a_pack_in_the_cards_first_folder_is_found() {
    let duo = joined();
    let id = duo.gog.plays("g3");
    duo.store.as_before(&id);
    let missed = format!("download {PACKS}/{id}.zip");
    let found = format!("download {FIRST}/{id}.zip");

    duo.store.asked();
    duo.deck.gets(&id, "g3");
    let look = ["list library", "read library/duo-gog.json", "read library/duo.json"].map(String::from);
    asks_for(&duo, &id, &[vec![missed, format!("list {PACKS}")], look.to_vec(), vec![found]].concat());
    nothing_is_marked(&duo);

    // It is remembered: the next time the card isn't looked at.
    assert_eq!(duo.deck.folders(), ["duo-gog", "duo"]);
    let id = duo.gog.plays("g4");
    duo.store.as_before(&id);
    duo.store.asked();
    duo.deck.gets(&id, "g4");
    asks_for(&duo, &id, &[format!("download {PACKS}/{id}.zip"), format!("download {FIRST}/{id}.zip")]);
    nothing_is_marked(&duo);

    // A version of the history, as the game page saves it to a file. What is
    // learnt of this line says nothing about the line of another game.
    let other = Copy::new(duo.tmp.path(), &duo.store, "Deck", "other", "Other", "save");
    other.plays("o1");
    duo.deck.on(|line| line.folders = vec!["duo-gog".into()]);
    let zip = duo.tmp.path().join("g4.zip");
    duo.deck.ctx().cloud().unwrap().download("duo-gog", &id, &zip).unwrap();
    assert!(zip.is_file());
    assert_eq!(duo.deck.folders(), ["duo-gog", "duo"]);
    assert_eq!(other.folders(), ["other"]);
}

/// A program that syncs several games in one go may have read the cards just
/// before they became one. It reads them again before it says that a pack is
/// gone.
#[test]
fn cards_read_a_moment_ago_are_read_again() {
    let duo = apart();
    let ctx = duo.deck.ctx();
    ctx.cloud().unwrap().library().unwrap();
    duo.join();
    let id = duo.gog.plays("g3");
    duo.store.as_before(&id);

    duo.deck.here();
    let outcome = sync::sync(&ctx, &ctx.game("duo-gog").unwrap(), Resolution::Auto, Trigger::SyncNow).unwrap();
    assert!(matches!(&outcome, Outcome::Pulled { id: got, .. } if *got == id), "{outcome:?}");
    nothing_is_marked(&duo);
}

/// A pack that is in none of the card's folders is gone: the version is
/// marked, and the saves here stay as they are. Who made it puts the pack
/// back, where the line's packs belong.
#[test]
fn a_pack_that_is_nowhere_is_marked() {
    let duo = joined();
    let id = duo.gog.plays("g3");
    duo.store.inner.remove(&format!("{PACKS}/{id}.zip")).unwrap();

    duo.deck.starts().unwrap();
    assert_eq!(duo.deck.read(), "g2");
    assert_eq!(duo.store.marks(), [format!("{LINE}/{id}.incomplete.json")]);
    // And not looked for again.
    duo.store.asked();
    duo.deck.starts().unwrap();
    assert_eq!(duo.store.asked(), [format!("list {LINE}"), format!("read {LINE}/{id}.incomplete.json")]);
    assert_eq!(duo.deck.read(), "g2");

    duo.gog.sync(Trigger::AutoExit).unwrap();
    nothing_is_marked(&duo);
    assert!(duo.store.has(&format!("{PACKS}/{id}.zip")));
    duo.store.asked();
    duo.deck.gets(&id, "g3");
    assert_eq!(duo.store.asked().last(), Some(&format!("download {PACKS}/{id}.zip")));
}

/// While the card can't be read nobody knows where the pack is: the version
/// isn't marked, nothing is written here, and the next start gets it.
#[test]
fn nothing_is_marked_while_the_card_cannot_be_read() {
    let duo = joined();
    let id = duo.gog.plays("g3");
    duo.store.as_before(&id);
    let stays = |what: &str| {
        assert_eq!(duo.deck.read(), "g2", "{what}");
        assert_eq!(duo.deck.folders(), ["duo-gog"], "{what}");
        nothing_is_marked(&duo);
    };

    // No answer. (What was read once is kept: they are asked for in turn.)
    for lost in ["list library", "read library/duo-gog.json", "read library/duo.json"] {
        duo.store.lose(lost);
        let error = duo.deck.starts().unwrap_err();
        assert!(cloud::is_unavailable(&error), "{lost}: {error:#}");
        stays(lost);
    }
    // A file nobody understands where the card was. The game starts with what
    // is here; who asks for the newest saves hears why they don't come.
    let card = duo.store.inner.peek("library/duo.json").unwrap();
    duo.store.inner.put("library/duo.json", b"{");
    assert!(matches!(duo.deck.starts().unwrap(), Outcome::UpToDate));
    stays("not understood");
    let error = duo.deck.sync(Trigger::SyncNow).unwrap_err();
    assert!(error.to_string().contains("duo") && error.to_string().contains(&id), "{error:#}");
    stays("asked for by hand");
    duo.store.inner.put("library/duo.json", &card);

    // Of the card that became part of it, or of another game: the pack is
    // found all the same.
    duo.store.inner.put("library/duo-gog.json", b"{");
    duo.store.inner.put("library/other.json", b"{");
    duo.deck.gets(&id, "g3");
    nothing_is_marked(&duo);
}

/// The daily clean-up goes over both folders: it takes nothing away, and a
/// mark that a device set for want of the other folder goes and stays away.
/// What that device needs to see for itself that the version is whole is
/// brought to where it looks.
#[test]
fn a_clean_up_leaves_both_folders_alone() {
    let duo = joined();
    let before = duo.gog.plays("g3");
    duo.store.as_before(&before);
    let mark = format!("{LINE}/{before}.incomplete.json");
    duo.store.inner.put(&mark, format!(r#"{{"missing":["{before}"],"since":"{}","deviceId":"deck"}}"#, Utc::now().to_rfc3339()).as_bytes());
    let packs = duo.store.packs();

    duo.gog.here();
    state::update_game("duo-gog", |g| g.cleaned_at = Some(Utc::now() - Duration::days(2))).unwrap();
    let id = duo.gog.plays("g4");
    let due = state::game("duo-gog").cleaned_at.unwrap();
    assert!(Utc::now() - due < Duration::hours(1), "it was cleaned up");
    nothing_is_marked(&duo);
    let mut after = packs;
    after.extend([format!("{PACKS}/{before}.zip"), format!("{PACKS}/{id}.zip")]);
    after.sort();
    assert_eq!(duo.store.packs(), after);
    assert_eq!(duo.store.inner.paths().into_iter().filter(|p| p.contains("/trash/")).count(), 0);

    duo.deck.gets(&id, "g4");
    nothing_is_marked(&duo);
}

/// A large save is uploaded as what changed, and takes the rest from an
/// earlier version: only from packs in the line's own folder, or a device
/// that knows no other couldn't put it together.
#[test]
fn a_large_save_takes_nothing_from_the_other_folder() {
    let duo = joined();
    let world: Vec<u8> = (0..17 * 1024 * 1024u32).map(|i| (i % 251) as u8).collect();
    fs::write(duo.gog.saves.join("world.bin"), &world).unwrap();
    let whole = duo.gog.plays("g3");
    duo.store.as_before(&whole);

    // Sent whole once more, into its own folder...
    duo.store.asked();
    let id = duo.gog.plays("g4");
    assert_eq!(duo.store.asked().iter().filter(|r| *r == &format!("list {PACKS}")).count(), 1);
    assert_eq!(duo.store.json::<Manifest>(&format!("{LINE}/{id}.json")).packs(), [id.clone()].into());
    duo.deck.gets(&id, "g4");
    assert_eq!(duo.deck.folders(), ["duo-gog"], "it had to look at the card");
    assert!(fs::read(duo.deck.saves.join("world.bin")).unwrap() == world);

    // ...and from there on only what changed.
    let next = duo.gog.plays("g5");
    assert_eq!(duo.store.json::<Manifest>(&format!("{LINE}/{next}.json")).packs(), [id.clone(), next.clone()].into());
    duo.deck.gets(&next, "g5");
    assert_eq!(duo.deck.folders(), ["duo-gog"], "it had to look at the card");
    assert!(fs::read(duo.deck.saves.join("world.bin")).unwrap() == world);
    nothing_is_marked(&duo);

    // Should the look at the packs fail, it is sent whole as well.
    duo.store.lose(&format!("list {PACKS}"));
    let id = duo.gog.plays("g6");
    assert_eq!(duo.store.json::<Manifest>(&format!("{LINE}/{id}.json")).packs(), [id.clone()].into());
}

// ------------------------------------------------------------- the clean-up
//
// It takes away what no version uses, and lets go of a version that misses a
// pack. Both are for everybody, so the cards have to be the ones there are
// now, and all of them.

/// A program that runs for a while may have read the cards just before they
/// became one.
#[test]
fn a_clean_up_that_read_the_cards_before_marks_nothing() {
    let duo = apart();
    let running = duo.deck.running();
    duo.join();
    let id = duo.gog.plays("g3");
    duo.store.as_before(&id);
    duo.deck.gets(&duo.gog.plays("g4"), "g4");
    let before = versions(&duo);

    duo.deck.plays_and_cleans(&running, "g5");
    nothing_is_lost(&duo, &before);
}

/// A version of this device's own would be let go at once: into "Recently
/// deleted", and from there it is deleted for good.
#[test]
fn a_clean_up_that_read_the_cards_before_lets_go_of_nothing() {
    let duo = apart();
    let running = duo.gog.running();
    duo.join();
    let id = duo.gog.plays("g3");
    duo.store.as_before(&id);
    duo.gog.forgets_the_card();
    let before = versions(&duo);

    duo.gog.plays_and_cleans(&running, "g4");
    nothing_is_lost(&duo, &before);
}

/// The folder of the first version has packs of the second one's line. Who
/// knows only the first card finds no version that uses them.
#[test]
fn a_clean_up_that_read_the_cards_before_deletes_no_pack() {
    let duo = apart();
    let steam = Copy::new(duo.tmp.path(), &duo.store, "Deck", "duo", "Duo", "save");
    steam.starts().unwrap();
    let running = steam.running();
    duo.join();
    let id = duo.gog.plays("g3");
    duo.store.as_before(&id);
    let id = duo.store.waited(&id, 10);
    steam.starts().unwrap();
    assert_eq!(steam.read(), "s3");
    let before = versions(&duo);

    steam.plays_and_cleans(&running, "s4");
    nothing_is_lost(&duo, &before);
    duo.deck.gets(&id, "g3");
}

/// Two cards become one in two writes, the one that stays first. Until the
/// other is written it is still a card of its own, which knows its own folder
/// only.
#[test]
fn a_clean_up_between_the_two_writes_of_a_link_takes_nothing_away() {
    let duo = joined();
    duo.store.half_joined();
    let id = duo.gog.plays_in(&duo.gog.ctx(), "g3");
    duo.store.as_before(&id);
    duo.deck.gets(&duo.gog.plays_in(&duo.gog.ctx(), "g4"), "g4");
    let before = versions(&duo);
    duo.deck.plays_and_cleans(&duo.deck.ctx(), "g5");
    nothing_is_lost(&duo, &before);

    // Nor while the listing leaves out the card that stays, or nobody
    // understands it.
    for hidden in [true, false] {
        let next = duo.gog.starts_and_plays("g5", "g6");
        duo.deck.gets(&next, "g6");
        duo.store.half_joined();
        duo.deck.forgets_the_card();
        let card = duo.store.inner.peek("library/duo.json").unwrap();
        match hidden {
            true => duo.store.hide(Some("library/duo.json")),
            false => duo.store.inner.put("library/duo.json", b"{"),
        }
        let before = versions(&duo);
        duo.deck.plays_and_cleans(&duo.deck.ctx(), "g5");
        nothing_is_lost(&duo, &before);
        duo.store.hide(None);
        duo.store.inner.put("library/duo.json", &card);
    }
}

/// A version this device wrote that misses its pack is let go after playing
/// once its content is nowhere here: its writer had its chance. Not while
/// nobody can tell whether the pack is gone.
#[test]
fn after_playing_only_what_is_gone_is_let_go() {
    let duo = joined();
    let id = duo.gog.plays("g3");
    duo.gog.plays("g4");
    duo.store.inner.remove(&format!("{PACKS}/{id}.zip")).unwrap();
    duo.store.mark(&id);
    duo.store.inner.put("library/other.json", b"{");
    duo.gog.plays("g5");
    assert!(duo.store.has(&format!("{LINE}/{id}.json")) && duo.store.has(&format!("{LINE}/{id}.incomplete.json")));
    assert!(!duo.store.has(&format!("{LINE}/trash/{id}.json")));

    duo.store.inner.remove("library/other.json").unwrap();
    duo.gog.plays("g6");
    assert!(!duo.store.has(&format!("{LINE}/{id}.json")) && duo.store.has(&format!("{LINE}/trash/{id}.json")));
}

/// Before it is let go, its content is looked for in every version of the
/// game. Here only the version itself still names the card of the other one:
/// two devices wrote the cards at the same moment, and the link was lost.
#[test]
fn what_the_card_a_marked_version_was_made_on_has_counts() {
    let duo = joined();
    duo.steam.plays("the same");
    let id = duo.gog.plays("the same");
    duo.gog.plays("g4");
    let mut card: GameRecord = duo.store.json("library/duo.json");
    card.folders.truncate(1);
    card.lines.retain(|l| l.path != LINE);
    duo.store.inner.put("library/duo.json", &serde_json::to_vec(&card).unwrap());
    duo.store.half_joined();
    duo.gog.forgets_the_card();
    let pack = format!("{PACKS}/{id}.zip");
    duo.store.inner.remove(&pack).unwrap();
    duo.store.mark(&id);
    duo.gog.plays_in(&duo.gog.ctx(), "g5");
    assert!(duo.store.has(&format!("{LINE}/{id}.json")), "it was let go");
    assert!(duo.store.has(&pack));
    nothing_is_marked(&duo);
}

/// Two devices wrote the card at the same moment, and it lost the folder of
/// the second version's line. The card that became part of it still names it:
/// a pack is found there. New ones go where the card in use says, or a device
/// that reads only that one wouldn't find them.
#[test]
fn new_packs_go_where_the_card_in_use_says() {
    let duo = joined();
    let id = duo.gog.plays("g3");
    let mut card: GameRecord = duo.store.json("library/duo.json");
    card.folders.truncate(1);
    duo.store.inner.put("library/duo.json", &serde_json::to_vec(&card).unwrap());
    duo.deck.on(|line| (line.game, line.folders) = ("duo".into(), vec!["duo".into()]));
    duo.deck.gets(&id, "g3");
    assert_eq!(duo.deck.folders(), ["duo"]);
    let id = duo.deck.plays_in(&duo.deck.ctx(), "g4");
    assert!(duo.store.has(&format!("{FIRST}/{id}.zip")));
    nothing_is_marked(&duo);
}

/// A pack no version uses goes after a week. Not while a card can't be
/// understood: it may have a line whose versions use the pack.
#[test]
fn a_clean_up_deletes_unused_packs_once_every_card_is_understood() {
    let duo = joined();
    let made = Utc::now() - Duration::days(30);
    let unused = format!("{PACKS}/{}.zip", ulid::Ulid::from_datetime(made.into()));
    duo.store.inner.put(&unused, b"nobody's");
    duo.store.inner.put("library/other.json", b"{");
    duo.gog.plays_and_cleans(&duo.gog.ctx(), "g3");
    assert!(duo.store.has(&unused));

    // What a sync program made of two devices writing at once is understood:
    // it is a card under another name.
    duo.store.inner.remove("library/other.json").unwrap();
    duo.store.inner.put("library/duo (conflicted copy).json", &duo.store.inner.peek("library/duo.json").unwrap());
    duo.gog.plays_and_cleans(&duo.gog.ctx(), "g4");
    assert!(!duo.store.has(&unused));
}

/// After playing, a device looks after its own versions that are marked: one
/// it can't make whole is let go. A mark may be there only because whoever
/// set it didn't know the folder.
#[test]
fn a_version_marked_for_want_of_a_folder_becomes_whole() {
    let duo = joined();
    let id = duo.gog.plays("g3");
    duo.store.as_before(&id);
    let before = versions(&duo);
    duo.store.mark(&id);
    duo.gog.forgets_the_card();
    duo.gog.plays_in(&duo.gog.ctx(), "g4");
    nothing_is_lost(&duo, &before);
    // Whoever set the mark finds the pack now, and doesn't set it again.
    assert!(duo.store.has(&format!("{PACKS}/{id}.zip")));
}

// -------------------------------------------- what can't be told, and copies

/// The listing of the cards may be a moment behind. A card that another names
/// is asked for all the same.
#[test]
fn a_card_the_listing_leaves_out_is_asked_for() {
    let duo = joined();
    let id = duo.gog.plays("g3");
    duo.store.as_before(&id);
    duo.store.hide(Some("library/duo.json"));
    duo.store.lose("read library/duo.json");
    assert!(cloud::is_unavailable(&duo.deck.starts().unwrap_err()));
    nothing_is_marked(&duo);
    duo.deck.gets(&id, "g3");

    // Where they aren't one card yet by what the listing has, the version
    // says which card it was made on.
    duo.store.half_joined();
    duo.deck.forgets_the_card();
    let id = duo.gog.plays_in(&duo.gog.ctx(), "g4");
    duo.store.as_before(&id);
    duo.deck.gets(&id, "g4");
    nothing_is_marked(&duo);
}

/// The newest version misses its pack, and a card can't be understood: nobody
/// can say that the pack is gone. The version isn't marked, and this device
/// goes on with the newest one it can have.
#[test]
fn an_older_version_is_taken_while_nobody_can_tell() {
    let duo = joined();
    let older = duo.gog.plays("g3");
    let newest = duo.gog.plays("g4");
    duo.store.inner.remove(&format!("{PACKS}/{newest}.zip")).unwrap();
    let card = duo.store.inner.peek("library/duo-gog.json").unwrap();
    duo.store.inner.put("library/duo-gog.json", b"{");
    duo.deck.gets(&older, "g3");
    nothing_is_marked(&duo);
    assert!(matches!(duo.deck.starts().unwrap(), Outcome::UpToDate));
    assert_eq!(duo.deck.read(), "g3");
    nothing_is_marked(&duo);

    // Once the card is back, it is certain.
    duo.store.inner.put("library/duo-gog.json", &card);
    duo.deck.starts().unwrap();
    assert_eq!(duo.store.marks(), [format!("{LINE}/{newest}.incomplete.json")]);
    assert_eq!(duo.deck.read(), "g3");
}

/// The same pack may be in both folders. A copy that isn't what the version
/// says is no reason to leave the other one.
#[test]
fn a_damaged_copy_is_not_the_only_one() {
    let duo = joined();
    for knows_both in [true, false] {
        let before = duo.gog.read();
        let content = format!("{before}+");
        let id = duo.gog.plays(&content);
        duo.store.as_before(&id);
        // Of the same name, but of another content.
        duo.store.inner.put(&format!("{PACKS}/{id}.zip"), &duo.store.inner.peek(&duo.store.packs()[0]).unwrap());
        if !knows_both {
            duo.deck.forgets_the_card();
        } else {
            duo.deck.on(|line| line.folders = vec!["duo-gog".into(), "duo".into()]);
        }
        duo.deck.gets(&id, &content);
        nothing_is_marked(&duo);

        // With no other the pack is damaged, not gone: nothing is written
        // here, and the version isn't marked.
        let id = duo.gog.plays("damaged");
        duo.store.inner.put(&format!("{PACKS}/{id}.zip"), b"no zip");
        let error = duo.deck.starts().unwrap_err();
        assert!(format!("{error:#}").contains(&id), "{error:#}");
        assert_eq!(duo.deck.read(), content);
        nothing_is_marked(&duo);
        // The next version doesn't need it.
        duo.deck.gets(&duo.gog.plays("fine"), "fine");
    }
}

// ------------------------------------- what a new version takes from others
//
// Whatever a version needs is in its line's own folder once the version is
// there: a device that knows no other gets all of it.

/// 17 MiB: a save that large is uploaded as what changed.
fn world() -> Vec<u8> {
    (0..17 * 1024 * 1024u32).map(|i| (i % 251) as u8).collect()
}

impl Copy {
    /// A zip in local-backups that has `content` for `path`, one of the files of
    /// `made`.
    fn keeps_a_copy(&self, made: &Manifest, path: &str, content: &[u8]) {
        use std::io::Write;
        self.here();
        let dir = ludonimbus_core::paths::local_backups_dir().join(self.key);
        fs::create_dir_all(&dir).unwrap();
        let mut zip = zip::ZipWriter::new(fs::File::create(dir.join(format!("{}.zip", made.id))).unwrap());
        for (name, data) in [(format!("files/{path}"), content), ("snapshot.json".into(), &serde_json::to_vec(made).unwrap())] {
            zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
    }

    /// A restore of `version` left the world out here.
    fn has_no_place_for_the_world(&self, version: &str) {
        let made: Manifest = self.store.json(&format!("{LINE}/{version}.json"));
        let path = made.files.iter().find(|f| f.path.ends_with("world.bin")).unwrap().path.clone();
        fs::remove_file(self.saves.join("world.bin")).unwrap();
        self.here();
        state::update_game(self.key, |g| g.left_out = Some(state::LeftOut { of: version.to_string(), paths: vec![path] })).unwrap();
    }
}

/// The Deck, which knows the line's own folder alone, gets the version `id`
/// with the world. The packs of the other folder are taken away before.
fn gets_the_world(duo: &Duo, id: &str, content: &str) {
    for path in duo.store.packs().into_iter().filter(|p| p.starts_with(FIRST)) {
        duo.store.inner.remove(&path).unwrap();
    }
    duo.deck.gets(id, content);
    assert!(fs::read(duo.deck.saves.join("world.bin")).unwrap() == world());
    assert_eq!(duo.deck.folders(), ["duo-gog"], "it had to look at the card");
    nothing_is_marked(duo);
}

/// A device new to the game gets the version `id` with the world, from the
/// line's own folder alone.
fn a_new_device_gets_the_world(duo: &Duo, id: &str, content: &str) {
    for path in duo.store.packs().into_iter().filter(|p| p.starts_with(FIRST)) {
        duo.store.inner.remove(&path).unwrap();
    }
    let new = Copy::new(duo.tmp.path(), &duo.store, "Laptop", "duo-gog", "Duo GOG", "profile");
    new.gets(id, content);
    assert!(fs::read(new.saves.join("world.bin")).unwrap() == world());
}

/// A file that has no place on this device goes along as the version before
/// has it: by the pack that holds it.
#[test]
fn a_file_that_is_not_here_is_brought_into_the_lines_folder() {
    let duo = joined();
    fs::write(duo.gog.saves.join("world.bin"), world()).unwrap();
    let whole = duo.gog.plays("g3");
    duo.store.as_before(&whole);
    duo.gog.has_no_place_for_the_world(&whole);

    let id = duo.gog.plays("g4");
    assert_eq!(duo.store.json::<Manifest>(&format!("{LINE}/{id}.json")).packs(), [whole, id.clone()].into());
    gets_the_world(&duo, &id, "g4");
}

/// A device with 1.1.1 marks a version whose pack is in the card's first
/// folder. Whoever plays on from it, on the device that made it or another,
/// a file that isn't here goes along all the same.
#[test]
fn a_mark_of_1_1_1_keeps_no_file_from_going_along() {
    for on_the_deck in [false, true] {
        for trigger in [Trigger::AutoExit, Trigger::PreLaunch] {
            let duo = joined();
            fs::write(duo.gog.saves.join("world.bin"), world()).unwrap();
            let whole = duo.gog.plays("g3");
            duo.store.as_before(&whole);
            duo.deck.gets(&whole, "g3");
            let plays = if on_the_deck { &duo.deck } else { &duo.gog };
            plays.has_no_place_for_the_world(&whole);
            duo.store.mark(&whole);

            fs::write(plays.saves.join("slot1.sav"), "4").unwrap();
            let Outcome::Uploaded { id } = plays.sync(trigger).unwrap() else { panic!("it was to go up") };
            a_new_device_gets_the_world(&duo, &id, "4");
        }
    }
}

/// Its pack is in no folder there is known of, and a card can't be
/// understood: what is played waits with the file, and goes up once somebody
/// can tell.
#[test]
fn a_file_that_is_not_here_is_not_given_up_while_nobody_can_tell() {
    let duo = joined();
    fs::write(duo.gog.saves.join("world.bin"), world()).unwrap();
    let whole = duo.gog.plays("g3");
    duo.store.as_before(&whole);
    duo.deck.gets(&whole, "g3");
    duo.deck.has_no_place_for_the_world(&whole);
    duo.deck.forgets_the_card();
    duo.store.mark(&whole);
    let card = duo.store.inner.peek("library/duo.json").unwrap();
    duo.store.inner.put("library/duo.json", b"{");

    fs::write(duo.deck.saves.join("slot1.sav"), "d4").unwrap();
    let Outcome::Queued { id, reason } = duo.deck.sync(Trigger::AutoExit).unwrap() else { panic!("it was to wait") };
    assert!(reason.contains("duo"), "{reason}");
    assert!(!duo.store.has(&format!("{LINE}/{id}.json")));

    duo.store.inner.put("library/duo.json", &card);
    duo.deck.sync(Trigger::AutoExit).unwrap();
    assert!(sync::unsent("duo-gog").is_empty());
    a_new_device_gets_the_world(&duo, &id, "d4");
}

/// While the user is asked which saves to keep, every sync looks at the same
/// version. What its mark says is looked into once, by a sync, and never to
/// show how the game stands.
#[test]
fn what_a_mark_says_is_looked_into_once() {
    let duo = joined();
    fs::write(duo.gog.saves.join("world.bin"), world()).unwrap();
    let whole = duo.gog.plays("g3");
    duo.deck.gets(&whole, "g3");
    duo.deck.has_no_place_for_the_world(&whole);
    duo.gog.plays("g4");
    fs::write(duo.deck.saves.join("slot1.sav"), "d4").unwrap();
    duo.store.mark(&whole);

    let downloads = || duo.store.asked().into_iter().filter(|r| r.starts_with("download")).collect::<Vec<_>>();
    let shows = || {
        let ctx = duo.deck.ctx();
        sync::check(&ctx, &ctx.game("duo-gog").unwrap()).status
    };
    downloads();
    assert_eq!(shows(), Status::Conflict);
    assert_eq!(downloads(), Vec::<String>::new());
    assert!(matches!(duo.deck.starts().unwrap(), Outcome::Conflict { .. }));
    assert_eq!(downloads(), [format!("download {PACKS}/{whole}.zip")]);
    assert!(matches!(duo.deck.starts().unwrap(), Outcome::Conflict { .. }));
    assert_eq!(shows(), Status::Conflict);
    assert_eq!(downloads(), Vec::<String>::new());
}

/// The answer to that look doesn't come: what was played goes up all the same,
/// whole.
#[test]
fn no_answer_about_a_marked_version_gives_nothing_up() {
    let duo = joined();
    fs::write(duo.gog.saves.join("world.bin"), world()).unwrap();
    let whole = duo.gog.plays("g3");
    duo.deck.gets(&whole, "g3");
    duo.deck.has_no_place_for_the_world(&whole);
    duo.store.mark(&whole);

    duo.store.lose(&format!("list {PACKS}"));
    fs::write(duo.deck.saves.join("slot1.sav"), "d4").unwrap();
    let Outcome::Uploaded { id } = duo.deck.sync(Trigger::AutoExit).unwrap() else { panic!("it was to go up") };
    a_new_device_gets_the_world(&duo, &id, "d4");
}

/// A version that waits on a device was built on what the cloud had then.
#[test]
fn what_a_waiting_version_builds_on_is_brought_into_the_lines_folder() {
    let duo = joined();
    fs::write(duo.gog.saves.join("world.bin"), world()).unwrap();
    let whole = duo.gog.plays("g3");
    duo.store.lose("upload");
    fs::write(duo.gog.saves.join("slot1.sav"), "g4").unwrap();
    let Outcome::Queued { id, .. } = duo.gog.sync(Trigger::AutoExit).unwrap() else { panic!("it was to wait") };
    duo.store.as_before(&whole);

    duo.gog.sync(Trigger::AutoExit).unwrap();
    assert_eq!(duo.store.json::<Manifest>(&format!("{LINE}/{id}.json")).packs(), [whole, id.clone()].into());
    gets_the_world(&duo, &id, "g4");
}

/// What a waiting version builds on is in no folder there is known of, and a
/// card can't be understood: it waits on. Only when it is certain that it
/// can never be complete it is set aside.
#[test]
fn a_waiting_version_waits_on_while_nobody_can_tell() {
    let duo = joined();
    fs::write(duo.gog.saves.join("world.bin"), world()).unwrap();
    let whole = duo.gog.plays("g3");
    duo.store.lose("upload");
    fs::write(duo.gog.saves.join("slot1.sav"), "g4").unwrap();
    let Outcome::Queued { id, .. } = duo.gog.sync(Trigger::AutoExit).unwrap() else { panic!("it was to wait") };
    // The content is nowhere else.
    duo.store.inner.remove(&format!("{PACKS}/{whole}.zip")).unwrap();
    fs::write(duo.gog.saves.join("world.bin"), b"another world").unwrap();
    let card = duo.store.inner.peek("library/duo-gog.json").unwrap();
    duo.store.inner.put("library/duo-gog.json", b"{");

    let outcome = duo.gog.sync(Trigger::AutoExit).unwrap();
    assert!(matches!(outcome, Outcome::Queued { .. } | Outcome::Offline { .. }), "{outcome:?}");
    assert!(sync::unsent("duo-gog").is_empty());
    assert!(state::game("duo-gog").pending.contains(&id));
    assert!(!duo.store.has(&format!("{LINE}/{id}.json")));
    nothing_is_marked(&duo);

    duo.store.inner.put("library/duo-gog.json", &card);
    duo.gog.sync(Trigger::AutoExit).unwrap();
    assert_eq!(sync::unsent("duo-gog").iter().map(|u| u.id.clone()).collect::<Vec<_>>(), [id]);
}

/// What it builds on is gone, with its version or without, and the saves here
/// went on. The game's other version has the same world; a copy on this device
/// may be all that has the map.
#[test]
fn a_waiting_version_takes_what_the_other_version_has() {
    for (with_its_version, map_is_here) in [(true, false), (false, false), (false, true)] {
        let duo = joined();
        fs::write(duo.steam.saves.join("world.bin"), world()).unwrap();
        duo.steam.plays("s4");
        fs::write(duo.gog.saves.join("world.bin"), world()).unwrap();
        if map_is_here {
            fs::write(duo.gog.saves.join("map.bin"), b"a map").unwrap();
        }
        let whole = duo.gog.plays("g3");
        duo.store.lose("upload");
        fs::write(duo.gog.saves.join("slot1.sav"), "g4").unwrap();
        let Outcome::Queued { id, .. } = duo.gog.sync(Trigger::AutoExit).unwrap() else { panic!("it was to wait") };
        if map_is_here {
            let made: Manifest = duo.store.json(&format!("{LINE}/{whole}.json"));
            let map = &made.files.iter().find(|f| f.path.ends_with("map.bin")).unwrap().path;
            duo.gog.keeps_a_copy(&made, map, b"a map");
            fs::write(duo.gog.saves.join("map.bin"), b"another map").unwrap();
        }
        duo.store.inner.remove(&format!("{PACKS}/{whole}.zip")).unwrap();
        if with_its_version {
            duo.store.inner.remove(&format!("{LINE}/{whole}.json")).unwrap();
        }
        fs::write(duo.gog.saves.join("world.bin"), b"another world").unwrap();

        duo.gog.sync(Trigger::AutoExit).unwrap();
        let case = format!("{with_its_version}, {map_is_here}");
        assert!(sync::unsent("duo-gog").is_empty(), "{case}: it was set aside");
        let m: Manifest = duo.store.json(&format!("{LINE}/{id}.json"));
        assert!(m.files.iter().any(|f| f.path.ends_with("world.bin")), "{case}");
        assert!(m.packs().iter().all(|p| duo.store.has(&format!("{PACKS}/{p}.zip"))), "{case}: {:?}", m.packs());
        assert_eq!(m.files.len(), 2 + usize::from(map_is_here), "{case}");
    }
}

/// An upload can take long. When it comes to what the version builds on, the
/// two cards may have become one, and the pack may be in the other folder.
#[test]
fn a_link_during_an_upload_is_heard_of() {
    let duo = joined();
    let joined: Files = ["library/duo.json", "library/duo-gog.json"].map(|p| (p.to_string(), duo.store.inner.peek(p).unwrap())).into();
    let mut card: GameRecord = duo.store.json("library/duo.json");
    card.folders.truncate(1);
    card.lines.retain(|l| l.path != LINE);
    duo.store.inner.put("library/duo.json", &serde_json::to_vec(&card).unwrap());
    duo.store.half_joined();
    duo.gog.forgets_the_card();
    fs::write(duo.gog.saves.join("world.bin"), world()).unwrap();
    let whole = duo.gog.plays("g3");
    duo.store.lose("upload");
    fs::write(duo.gog.saves.join("slot1.sav"), "g4").unwrap();
    let Outcome::Queued { id, .. } = duo.gog.sync(Trigger::AutoExit).unwrap() else { panic!("it was to wait") };
    // The content is nowhere else. What it builds on is marked: that is
    // looked at before anything goes up.
    fs::write(duo.gog.saves.join("world.bin"), b"another world").unwrap();
    duo.store.mark(&whole);

    let before = duo.store.everything();
    for (path, data) in &joined {
        duo.store.inner.put(path, data);
    }
    duo.store.as_before(&whole);
    duo.store.only_then(&before, &format!("upload {PACKS}/{id}"));
    duo.gog.sync(Trigger::AutoExit).unwrap();
    assert!(duo.store.becomes.lock().unwrap().is_none());
    assert!(duo.store.has(&format!("{LINE}/{id}.json")), "it was set aside");
    assert!(duo.store.has(&format!("{PACKS}/{whole}.zip")));
    nothing_is_marked(&duo);
}

/// The Deck keeps its saves to itself, and takes over a version of the line
/// the others share ("Set as current"). It read the cards before they became
/// one: the pack is found all the same, and while nobody can tell where it is
/// the version isn't marked for the others.
#[test]
fn a_version_of_another_line_is_found_where_the_cards_say_now() {
    let duo = apart();
    let ctx = duo.deck.ctx();
    sync::use_line(&ctx, &ctx.game("duo-gog").unwrap(), LineChoice::Independent { name: None }).unwrap();
    let ctx = duo.deck.running();
    let pc = duo.steam.ctx();
    savelib::link(Some(pc.cloud().unwrap()), &["duo".into(), "duo-gog".into()]).unwrap();
    duo.steam.plays("s2");
    let id = duo.gog.plays("g2");
    duo.store.as_before(&id);
    let take = |ctx: &Ctx| {
        duo.deck.here();
        sync::take_from(ctx, &ctx.game("duo-gog").unwrap(), "main", &id)
    };

    let card = duo.store.inner.peek("library/duo.json").unwrap();
    duo.store.inner.put("library/duo.json", b"{");
    let error = take(&ctx).unwrap_err();
    assert!(error.to_string().contains(&id), "{error:#}");
    assert_eq!(duo.deck.read(), "g1");
    nothing_is_marked(&duo);
    duo.store.inner.put("library/duo.json", &card);

    assert!(matches!(take(&ctx).unwrap(), Outcome::Uploaded { .. }));
    assert_eq!(duo.deck.read(), "g2");
    nothing_is_marked(&duo);
}
