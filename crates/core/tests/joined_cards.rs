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
use ludonimbus_core::sync::{self, Ctx, Outcome, Resolution};
use ludonimbus_core::{savelib, state};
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
}

impl Shared {
    fn reach(&self, what: &str, path: &str) -> Result<()> {
        let request = format!("{what} {path}");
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

    fn marks(&self) -> Vec<String> {
        self.inner.paths().into_iter().filter(|p| p.ends_with(".incomplete.json")).collect()
    }

    fn packs(&self) -> Vec<String> {
        self.inner.paths().into_iter().filter(|p| p.contains("/packs/")).collect()
    }

    /// The packs of `version` (of [`LINE`]) are where Ludonimbus up to 1.1.1
    /// puts them: in the card's first folder.
    fn as_before(&self, version: &str) {
        let own = self.inner.paths().into_iter().filter(|p| p.starts_with(&format!("{PACKS}/{version}")));
        for path in own.collect::<Vec<_>>() {
            self.inner.put(&path.replace(PACKS, FIRST), &self.inner.peek(&path).unwrap());
            self.inner.remove(&path).unwrap();
        }
        assert!(self.has(&format!("{FIRST}/{version}.zip")));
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
        self.inner.list(dir)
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

    fn sync(&self, trigger: Trigger) -> Result<Outcome> {
        let ctx = self.ctx();
        sync::sync(&ctx, &ctx.game(self.key).unwrap(), Resolution::Auto, trigger)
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
        fs::write(self.saves.join("slot1.sav"), content).unwrap();
        match self.sync(Trigger::AutoExit).unwrap() {
            Outcome::Uploaded { id } => id,
            other => panic!("{content}: expected an upload, got {other:?}"),
        }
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
    // A file nobody understands: of the card, or of the one that became part
    // of it.
    for card in ["library/duo.json", "library/duo-gog.json"] {
        let was = duo.store.inner.peek(card).unwrap();
        duo.store.inner.put(card, b"{");
        let error = duo.deck.starts().unwrap_err();
        assert!(error.to_string().contains(card.trim_start_matches("library/").trim_end_matches(".json")), "{card}: {error:#}");
        stays(card);
        duo.store.inner.put(card, &was);
    }
    // One of another game says nothing about this one.
    duo.store.inner.put("library/other.json", b"{");
    duo.deck.gets(&id, "g3");
    nothing_is_marked(&duo);
}

/// The daily clean-up goes over both folders: it takes nothing away, and a
/// mark that a device set for want of the other folder goes and stays away.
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
    after.push(format!("{PACKS}/{id}.zip"));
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
