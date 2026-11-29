//! Artwork choices follow the user across devices (`artsync`, `autoart`):
//! an automatic image fills a gap, a choice of the user's beats it and is
//! put into Steam on the other device, the newest choice wins back, an
//! image set in Steam itself counts as a choice, an automatic image never
//! replaces a choice, and going back to automatic follows too. Two devices
//! (and a third that only picks automatically) with their own data folders
//! and fake Steam folders, a cloud in memory, no network. One test, because
//! the data folder is chosen through an environment variable.

use anyhow::{bail, Result};
use ludonimbus_core::cloud::gamedata::Folders;
use ludonimbus_core::cloud::memory::Memory;
use ludonimbus_core::config::{self, AppConfig, GameEntry, StoreLink};
use ludonimbus_core::localart::{self, By};
use ludonimbus_core::steamgriddb::SgdbImage;
use ludonimbus_core::{artsync, autoart, games, steam, steamart, steamlibcache};
use std::path::{Path, PathBuf};

const KEY: &str = "hollow";
const APPID: u32 = 367520;
const ACCOUNT: &str = "111111111";

/// Steam's library cache of this device, and nothing else: no network.
struct SteamOnly(PathBuf);

impl autoart::Sources for SteamOnly {
    fn steam_cache(&self, appid: u32, kind: &str) -> Option<PathBuf> {
        steamlibcache::file(&self.0, appid, steamlibcache::Kind::of_art(kind)?)
    }
    fn steam_cdn(&self, _: u32, _: &str) -> Result<Option<PathBuf>> {
        Ok(None)
    }
    fn has_sgdb(&self) -> bool {
        false
    }
    fn sgdb_game(&self, _: Option<u32>, _: &str) -> Result<Option<u64>> {
        Ok(None)
    }
    fn sgdb_images(&self, _: u64, _: &str) -> Result<Vec<SgdbImage>> {
        Ok(Vec::new())
    }
    fn download(&self, _: &str) -> Result<PathBuf> {
        bail!("no network in tests")
    }
}

struct Device {
    home: PathBuf,
    steam: PathBuf,
}

impl Device {
    /// A device with Hollow Knight installed through Steam, and Steam's own
    /// cover and hero of it in the library cache.
    fn new(root: &Path, name: &str) -> Device {
        let dev = Device { home: root.join(name).join("home"), steam: root.join(name).join("Steam") };
        std::fs::create_dir_all(dev.steam.join("userdata").join(ACCOUNT).join("config")).unwrap();
        let cache = steamlibcache::dir(&dev.steam).join(APPID.to_string());
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(cache.join("library_600x900.jpg"), format!("Steam's cover on {name}")).unwrap();
        std::fs::write(cache.join("library_hero.jpg"), format!("Steam's hero on {name}")).unwrap();
        dev.activate();
        let mut cfg = AppConfig::default();
        cfg.device.id = format!("d-{name}");
        cfg.device.name = name.to_uppercase();
        cfg.steam.root = Some(dev.steam.clone());
        cfg.games = vec![GameEntry {
            key: KEY.into(),
            name: "Hollow Knight".into(),
            store: Some(StoreLink { account: ACCOUNT.into(), appid: APPID, ..Default::default() }),
            ..Default::default()
        }];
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

    fn cfg(&self) -> AppConfig {
        self.activate();
        config::load().unwrap()
    }

    fn game(&self) -> GameEntry {
        self.cfg().game(KEY).unwrap().clone()
    }

    /// What a sync does with the game's artwork (`sync::housekeeping`).
    fn sync(&self, store: &Memory) -> artsync::Pulled {
        let (cfg, g) = (self.cfg(), self.game());
        let at = Folders::of_key(KEY);
        artsync::adopt_from_steam(&cfg, &g);
        artsync::push(store, &at).unwrap();
        let pulled = artsync::pull(store, &at).unwrap();
        artsync::to_steam(&cfg, &g, &steamart::Live);
        pulled
    }

    /// The image this device shows of a kind.
    fn shows(&self, kind: &str) -> Vec<u8> {
        std::fs::read(artsync::shown(&self.cfg(), &self.game(), kind).unwrap()).unwrap()
    }

    fn by(&self, kind: &str) -> (Option<By>, String) {
        let v = artsync::choice_view(&self.cfg(), &self.game(), kind);
        (v.by, v.device)
    }

    /// Steam's custom image of a kind here.
    fn in_steam(&self, kind: &str) -> Option<Vec<u8>> {
        steam::art_file(&self.steam, ACCOUNT, APPID, kind).map(|f| std::fs::read(f).unwrap())
    }
}

fn image(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(format!("{name}.png"));
    std::fs::write(&p, [b"\x89PNG\r\n\x1a\n".as_slice(), name.as_bytes()].concat()).unwrap();
    p
}

fn read(p: &Path) -> Vec<u8> {
    std::fs::read(p).unwrap()
}

/// The cloud's index of the game's artwork: per kind, who chose it.
fn cloud_by(store: &Memory, kind: &str) -> Option<String> {
    let idx: serde_json::Value = serde_json::from_slice(&store.peek(&format!("games/{KEY}/art/art.json"))?).ok()?;
    idx["files"][kind]["by"].as_str().map(str::to_string)
}

#[test]
fn artwork_choices_follow_the_user() {
    let tmp = tempfile::tempdir().unwrap();
    let images = tmp.path().join("images");
    std::fs::create_dir_all(&images).unwrap();
    let store = Memory::new();
    let a = Device::new(tmp.path(), "a");
    let b = Device::new(tmp.path(), "b");

    // Nothing chosen: a Steam game shows Steam's own images.
    assert_eq!(a.shows("cover"), b"Steam's cover on a");
    assert_eq!(a.by("cover").0, Some(By::Auto));

    // A picks automatically (Steam's images) and sends them: the cloud had nothing.
    assert_eq!(autoart::fill(&a.cfg(), &a.game(), &SteamOnly(a.steam.clone()), &autoart::AUTO_KINDS), ["cover", "hero"]);
    a.sync(&store);
    assert_eq!(cloud_by(&store, "cover").as_deref(), Some("auto"));
    // B has its own automatic images: the cloud's don't replace them, and
    // nothing goes into Steam.
    autoart::fill(&b.cfg(), &b.game(), &SteamOnly(b.steam.clone()), &autoart::AUTO_KINDS);
    assert!(!b.sync(&store).any());
    assert_eq!(b.shows("cover"), b"Steam's cover on b");
    assert_eq!(b.in_steam("cover"), None);

    // B chooses a cover: B's Steam shows it, the cloud has B's choice.
    let b_cover = image(&images, "b-cover");
    games::choose_art(KEY, "cover", &b_cover, Some("file".into()), true, &steamart::Live).unwrap();
    assert_eq!(b.in_steam("cover"), Some(read(&b_cover)));
    b.sync(&store);
    assert_eq!(cloud_by(&store, "cover").as_deref(), Some("user"));

    // A takes it over its automatic one, shows it and puts it into its Steam
    // (no plugin here: Steam's files).
    let pulled = a.sync(&store);
    assert_eq!(pulled.kinds, [("cover".to_string(), true)]);
    assert_eq!(a.shows("cover"), read(&b_cover));
    assert_eq!(a.by("cover"), (Some(By::User), "B".to_string()));
    assert_eq!(a.in_steam("cover"), Some(read(&b_cover)));
    // Nothing goes back and forth any more.
    assert!(!a.sync(&store).any() && !b.sync(&store).any());

    // An automatic image never replaces a choice: a third device that only
    // picks automatically leaves the cloud as it is, and takes B's.
    let c = Device::new(tmp.path(), "c");
    autoart::fill(&c.cfg(), &c.game(), &SteamOnly(c.steam.clone()), &autoart::AUTO_KINDS);
    let before = store.peek(&format!("games/{KEY}/art/art.json"));
    c.sync(&store);
    assert_eq!(store.peek(&format!("games/{KEY}/art/art.json")), before);
    assert_eq!(c.shows("cover"), read(&b_cover));
    // And a choice is never filled over.
    assert!(autoart::fill(&a.cfg(), &a.game(), &SteamOnly(a.steam.clone()), &autoart::AUTO_KINDS).is_empty());

    // A chooses later: the newest choice wins back on B, and in B's Steam.
    a.activate();
    let a_cover = image(&images, "a-cover");
    games::choose_art(KEY, "cover", &a_cover, None, true, &steamart::Live).unwrap();
    a.sync(&store);
    b.sync(&store);
    assert_eq!(b.shows("cover"), read(&a_cover));
    assert_eq!(b.in_steam("cover"), Some(read(&a_cover)));
    assert_eq!(b.by("cover"), (Some(By::User), "A".to_string()));

    // A logo set in Steam itself on B is B's choice: it goes to A, and into A's Steam.
    let grid = steam::grid_dir(&b.steam, ACCOUNT);
    std::fs::write(grid.join(format!("{APPID}_logo.png")), b"\x89PNG logo chosen in Steam").unwrap();
    assert_eq!(b.by("logo").0, Some(By::User));
    b.sync(&store);
    assert_eq!(cloud_by(&store, "logo").as_deref(), Some("user"));
    a.sync(&store);
    assert_eq!(a.shows("logo"), b"\x89PNG logo chosen in Steam");
    assert_eq!(a.in_steam("logo").as_deref(), Some(b"\x89PNG logo chosen in Steam".as_slice()));
    // A's own Steam file of it isn't taken as a new choice of A's.
    assert!(artsync::adopt_from_steam(&a.cfg(), &a.game()).is_empty());

    // B goes back to automatic for the cover: B shows Steam's own again,
    // with nothing of Ludonimbus's in its Steam; A follows.
    b.activate();
    autoart::reset(&b.cfg(), &b.game(), "cover", &SteamOnly(b.steam.clone()), &steamart::Live).unwrap();
    assert_eq!(b.in_steam("cover"), None);
    assert_eq!(b.shows("cover"), b"Steam's cover on b");
    b.sync(&store);
    assert_eq!(cloud_by(&store, "cover").as_deref(), Some("auto"));
    a.sync(&store);
    assert_eq!(a.in_steam("cover"), None, "Steam had none of its own: none again");
    assert_eq!(a.shows("cover"), b"Steam's cover on a");
    assert_eq!(a.by("cover").0, Some(By::Auto));
    // A's own automatic image is no older choice: it stays automatic.
    assert!(!a.sync(&store).any());
    let rec = localart::choice(KEY, "cover").unwrap();
    assert!(rec.reset && rec.decided().is_some());
}
