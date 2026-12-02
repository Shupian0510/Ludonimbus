//! Artwork picked automatically for a game that has none, so a game added
//! to the library isn't blank (docs/archive/plan-v2.md §3.6, "自动配图"):
//!
//! - a game Steam installed: Steam's own images of it, as this PC's Steam
//!   keeps them ([`steamlibcache`]); a kind the cache lacks from Steam's
//!   public CDN (cover, background, logo);
//! - otherwise, and for what Steam has none of, with a SteamGridDB API key:
//!   the game on SteamGridDB (by its Steam app id when it is known, else by
//!   name) and its most popular image of each kind (the highest score).
//!
//! They are stored as automatic choices ([`localart::By::Auto`]): never over an image
//! the user chose (here, in Steam, or on another device), and never sent
//! over a choice of the user's in the cloud ([`crate::artsync`]). The app
//! runs [`sweep`] in the background after games are added; failures are
//! logged, never shown.

use crate::cloud::gamedata::Folders;
use crate::cloud::{Cloud, CloudGame};
use crate::config::{AppConfig, GameEntry};
use crate::localart::{self, Choice};
use crate::state::{self, AutoArt};
use crate::steamart::{self, ArtHands};
use crate::steamgriddb::{self as sgdb, SgdbImage};
use crate::{artsync, games, logger, paths, savefind, savelib, spec, steam, steamlibcache};
use anyhow::{anyhow, bail, Result};
use chrono::{Duration, Utc};
use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;

/// The kinds picked for a game.
pub const AUTO_KINDS: [&str; 4] = ["cover", "hero", "logo", "icon"];
/// A game whose artwork couldn't all be found is tried again this often.
const RETRY_DAYS: i64 = 3;

fn log(msg: impl AsRef<str>) {
    logger::log("art", msg);
}

/// Where automatic artwork comes from: Steam and SteamGridDB ([`Live`]);
/// tests have a fake.
pub trait Sources {
    /// Steam's own image of `kind` of the game `appid`, in this PC's library cache.
    fn steam_cache(&self, appid: u32, kind: &str) -> Option<PathBuf>;
    /// Steam's image of `kind` of the game `appid` from its CDN, in a
    /// temporary file (`None`: Steam has none of that kind there).
    fn steam_cdn(&self, appid: u32, kind: &str) -> Result<Option<PathBuf>>;
    /// SteamGridDB can be asked (the user has an API key).
    fn has_sgdb(&self) -> bool;
    /// The game's id on SteamGridDB: by its Steam app id, else by name.
    fn sgdb_game(&self, appid: Option<u32>, name: &str) -> Result<Option<u64>>;
    fn sgdb_images(&self, game: u64, kind: &str) -> Result<Vec<SgdbImage>>;
    /// Download a SteamGridDB image into a temporary file.
    fn download(&self, url: &str) -> Result<PathBuf>;
}

/// Steam on this PC, its CDN, and SteamGridDB with the user's key.
pub struct Live {
    root: Option<PathBuf>,
    key: Option<String>,
}

impl Live {
    pub fn new(cfg: &AppConfig) -> Live {
        Live { root: steam::root(cfg), key: sgdb::load_key().ok().flatten() }
    }
}

impl Sources for Live {
    fn steam_cache(&self, appid: u32, kind: &str) -> Option<PathBuf> {
        steamlibcache::file(self.root.as_deref()?, appid, steamlibcache::Kind::of_art(kind)?)
    }

    fn steam_cdn(&self, appid: u32, kind: &str) -> Result<Option<PathBuf>> {
        match steamlibcache::Kind::of_art(kind).and_then(|k| k.cdn_url(appid)) {
            Some(url) => download_cdn(&url),
            None => Ok(None),
        }
    }

    fn has_sgdb(&self) -> bool {
        self.key.is_some()
    }

    fn sgdb_game(&self, appid: Option<u32>, name: &str) -> Result<Option<u64>> {
        let key = self.key.as_deref().ok_or_else(|| anyhow!("no SteamGridDB key"))?;
        if let Some(appid) = appid {
            if let Some(g) = sgdb::game_by_steam(key, appid)? {
                return Ok(Some(g.id));
            }
        }
        Ok(sgdb::search_loose(key, name)?.first().map(|g| g.id))
    }

    fn sgdb_images(&self, game: u64, kind: &str) -> Result<Vec<SgdbImage>> {
        sgdb::images(self.key.as_deref().ok_or_else(|| anyhow!("no SteamGridDB key"))?, game, kind)
    }

    fn download(&self, url: &str) -> Result<PathBuf> {
        sgdb::download(url)
    }
}

/// Download one of Steam's images from its CDN into a temporary file.
/// `None`: Steam has none there.
fn download_cdn(url: &str) -> Result<Option<PathBuf>> {
    let parsed = url::Url::parse(url)?;
    let host = parsed.host_str().unwrap_or("");
    if parsed.scheme() != "https" || !host.ends_with(".steamstatic.com") {
        bail!("not Steam's CDN: {url}");
    }
    let agent = ureq::AgentBuilder::new().timeout_connect(std::time::Duration::from_secs(10)).timeout_read(std::time::Duration::from_secs(30)).build();
    let resp = match agent.get(url).call() {
        Ok(r) => r,
        Err(ureq::Error::Status(403 | 404, _)) => return Ok(None),
        Err(e) => bail!("{e}"),
    };
    let ext = match resp.content_type() {
        "image/png" => "png",
        "image/webp" => "webp",
        "image/jpeg" => "jpg",
        _ => return Ok(None),
    };
    let mut buf = Vec::new();
    resp.into_reader().take(10 * 1024 * 1024).read_to_end(&mut buf)?;
    let dest = paths::staging_dir().join(format!("steam-{}.{ext}", ulid::Ulid::new()));
    std::fs::create_dir_all(paths::staging_dir())?;
    std::fs::write(&dest, &buf)?;
    Ok(Some(dest))
}

/// An image picked for a kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picked {
    pub kind: String,
    pub file: PathBuf,
    /// `steam`, or the SteamGridDB image's address.
    pub source: String,
    /// A downloaded file, removed once stored.
    pub temp: bool,
}

/// Pick an image for each of `kinds`: for a game Steam installed (`steam`,
/// its app id) Steam's own, from the library cache, else from its CDN; then
/// SteamGridDB's most popular, of the game there the user took artwork from
/// (`chosen`, [`GameEntry::art_game`]), else of the game found by its Steam
/// app id (`appid`) when known, else by `name`. A kind nothing is found for
/// is left out.
pub fn pick(src: &dyn Sources, steam: Option<u32>, appid: Option<u32>, chosen: Option<u64>, name: &str, kinds: &[&str]) -> Vec<Picked> {
    pick_named(src, steam, appid, chosen, &[name], kinds)
}

/// [`pick`], with the names the game is searched for on SteamGridDB, in
/// turn until one is found: its own, then the title Ludusavi's database
/// knows it by ("AlanWake2" → "Alan Wake II").
pub fn pick_named(src: &dyn Sources, steam: Option<u32>, appid: Option<u32>, chosen: Option<u64>, names: &[&str], kinds: &[&str]) -> Vec<Picked> {
    let name = names.first().copied().unwrap_or_default();
    let mut out = Vec::new();
    let mut game: Option<Option<u64>> = None;
    for kind in kinds {
        if let Some(id) = steam {
            if let Some(file) = src.steam_cache(id, kind) {
                out.push(Picked { kind: kind.to_string(), file, source: "steam".into(), temp: false });
                continue;
            }
            match src.steam_cdn(id, kind) {
                Ok(Some(file)) => {
                    out.push(Picked { kind: kind.to_string(), file, source: "steam".into(), temp: true });
                    continue;
                }
                Ok(None) => {}
                Err(e) => log(format!("{name}: Steam's {kind} wasn't downloaded: {e:#}")),
            }
        }
        if !src.has_sgdb() {
            continue;
        }
        let found = *game.get_or_insert_with(|| {
            if chosen.is_some() {
                return chosen;
            }
            let mut tried = names.iter().filter(|n| !n.trim().is_empty());
            let first = tried.next().copied().unwrap_or(name);
            let look = |n: &str, id: Option<u32>| {
                src.sgdb_game(id, n).unwrap_or_else(|e| {
                    log(format!("{n}: not found on SteamGridDB: {e:#}"));
                    None
                })
            };
            look(first, steam.or(appid)).or_else(|| tried.find_map(|n| look(n, None)))
        });
        let Some(found) = found else { continue };
        let best = match src.sgdb_images(found, kind) {
            Ok(list) => sgdb::most_popular(&list).cloned(),
            Err(e) => {
                log(format!("{name}: SteamGridDB's {kind} images weren't listed: {e:#}"));
                None
            }
        };
        let Some(best) = best else { continue };
        match src.download(&best.url) {
            Ok(file) => out.push(Picked { kind: kind.to_string(), file, source: best.url, temp: true }),
            Err(e) => log(format!("{name}: SteamGridDB's {kind} wasn't downloaded: {e:#}")),
        }
    }
    out
}

/// The game shows nothing of `kind` it could keep: no image in Ludonimbus,
/// and no custom image in Steam.
fn needs(cfg: &AppConfig, g: &GameEntry, kind: &str) -> bool {
    localart::file(&g.key, kind).is_none() && !steamart::has_custom(cfg, g, kind)
}

/// The game's Steam app id: Steam's own when Steam installed it, else
/// `steam_appid.txt` or the Steam library it is in.
fn appids(g: &GameEntry) -> (Option<u32>, Option<u32>) {
    let steam = g.store.as_ref().map(|s| s.appid).filter(|a| *a != 0);
    let appid = steam.or_else(|| savefind::hints::steam_appid(g.exe.as_deref(), spec::install_dir(g).as_deref()));
    (steam, appid)
}

/// The names a game is searched for on SteamGridDB: the one its sources
/// know it by ([`games::match_name`]: a name the user gave it says nothing
/// to SteamGridDB), then the title Ludusavi's database knows it by, then
/// the name shown.
fn names(g: &GameEntry) -> Vec<&str> {
    let mut out = vec![games::match_name(g)];
    out.extend(g.ludusavi_title.as_deref());
    out.push(g.name.as_str());
    let mut seen = std::collections::HashSet::new();
    out.retain(|n| !n.trim().is_empty() && seen.insert(n.to_lowercase()));
    out
}

/// The game on SteamGridDB the user took artwork from, when there is one.
fn chosen(g: &GameEntry) -> Option<u64> {
    g.art_game.as_ref().map(|a| a.id)
}

/// Store what was picked, where the game still has nothing of that kind
/// (the user may have chosen meanwhile). A decision to go back to automatic
/// stays with the image that fills it. Returns the kinds stored.
fn store(cfg: &AppConfig, key: &str, picked: Vec<Picked>) -> Vec<String> {
    let mut out = Vec::new();
    for p in picked {
        if localart::file(key, &p.kind).is_none() {
            let c = match localart::choice(key, &p.kind).filter(|c| c.decided().is_some()) {
                Some(d) => Choice { source: Some(p.source.clone()), ..d },
                None => Choice::auto(&cfg.device.name, Some(p.source.clone())),
            };
            match localart::set_choice(key, &p.kind, &p.file, &c) {
                Ok(_) => out.push(p.kind.clone()),
                Err(e) => log(format!("{key}: the {} picked wasn't stored: {e:#}", p.kind)),
            }
        }
        if p.temp {
            let _ = std::fs::remove_file(&p.file);
        }
    }
    out
}

/// Give the game automatic artwork of every kind of `kinds` ([`AUTO_KINDS`]
/// in the background; adding a game to Steam takes the wide cover too) it
/// shows nothing of ([`needs`]). Returns the kinds filled.
pub fn fill(cfg: &AppConfig, g: &GameEntry, src: &dyn Sources, kinds: &[&str]) -> Vec<String> {
    let kinds: Vec<&str> = kinds.iter().copied().filter(|k| needs(cfg, g, k)).collect();
    if kinds.is_empty() {
        return Vec::new();
    }
    let (steam, appid) = appids(g);
    let picked = pick_named(src, steam, appid, chosen(g), &names(g), &kinds);
    store(cfg, &g.key, picked)
}

/// Go back to automatic for one kind of a game's artwork, a choice of the
/// user's like any other: the user's image goes and an automatic one takes
/// its place (none, when nothing is found), Steam's own image goes back in
/// Steam where Ludonimbus replaced it, and the other devices follow
/// ([`crate::artsync`]).
pub fn reset(cfg: &AppConfig, g: &GameEntry, kind: &str, src: &dyn Sources, hands: &dyn ArtHands) -> Result<steamart::Outcome> {
    if !steam::ART_KINDS.contains(&kind) {
        bail!(crate::tr!("未知的图片类型 {kind}", "Unknown image type {kind}"));
    }
    let outcome = steamart::restore(cfg, g, kind, hands)?;
    let decision = Choice { reset: true, steam: (!outcome.icon_waits).then(Utc::now), ..Choice::auto(&cfg.device.name, None) };
    let (steam, appid) = appids(g);
    let picked = pick_named(src, steam, appid, chosen(g), &names(g), &[kind]).into_iter().next();
    let res = match &picked {
        Some(p) => localart::set_choice(&g.key, kind, &p.file, &Choice { source: Some(p.source.clone()), ..decision }).map(|_| ()),
        None => localart::set_none(&g.key, kind, &decision),
    };
    if let Some(p) = picked.filter(|p| p.temp) {
        let _ = std::fs::remove_file(&p.file);
    }
    res?;
    Ok(outcome)
}

/// The game needs artwork picked now (`tried`: when it was last): it was
/// never tried, or not with SteamGridDB that can be asked now, or not for a
/// few days; and it shows nothing of a kind.
fn due(cfg: &AppConfig, g: &GameEntry, tried: Option<&AutoArt>, has_sgdb: bool) -> bool {
    let again = match tried {
        None => true,
        Some(t) => (has_sgdb && !t.sgdb) || Utc::now() - t.at > Duration::days(RETRY_DAYS),
    };
    again && !games::is_ludonimbus(g) && AUTO_KINDS.iter().any(|k| needs(cfg, g, k))
}

/// Pick automatic artwork for every game of the library that needs it
/// ([`due`]). The first time for a game, the cloud's artwork comes first
/// (`cloud`, opened only when a game needs it): a game the cloud has
/// shows what the user chose on another device. What was picked goes to
/// the cloud where it has nothing of that kind, and choices go into Steam
/// ([`artsync::to_steam`]). Returns the keys of the games whose artwork
/// changed.
pub fn sweep(cfg: &AppConfig, cloud: impl FnOnce() -> Option<Cloud>, src: &dyn Sources, hands: &dyn ArtHands) -> Vec<String> {
    let mut open = Some(cloud);
    let mut opened: Option<Cloud> = None;
    let mut changed = Vec::new();
    let tried = state::load().games;
    let tried = |key: &str| tried.get(key).and_then(|s| s.art_auto.clone());
    for g in cfg.games.iter().filter(|g| due(cfg, g, tried(&g.key).as_ref(), src.has_sgdb())) {
        if let Some(f) = open.take() {
            opened = f();
        }
        let at = opened.as_ref().and_then(|c| match Folders::of(c, &g.key) {
            Ok(at) => Some((c, at)),
            Err(e) => {
                log(format!("{}: the game's folders are unknown: {e:#}", g.key));
                None
            }
        });
        let mut any = false;
        if let Some((c, at)) = at.as_ref().filter(|_| tried(&g.key).is_none()) {
            match artsync::pull(c.files(), at) {
                Ok(p) => any |= p.any(),
                Err(e) => log(format!("{}: the cloud's artwork wasn't fetched: {e:#}", g.key)),
            }
        }
        let filled = fill(cfg, g, src, &AUTO_KINDS);
        if !filled.is_empty() {
            any = true;
            log(format!("{}: picked {} automatically", g.key, filled.join(", ")));
            if let Some((c, at)) = &at {
                if let Err(e) = artsync::push(c.files(), at) {
                    log(format!("{}: the artwork wasn't uploaded: {e:#}", g.key));
                }
            }
        }
        if !artsync::to_steam(cfg, g, hands).is_empty() {
            any = true;
        }
        let _ = state::update_game(&g.key, |s| s.art_auto = Some(AutoArt { at: Utc::now(), sgdb: src.has_sgdb() }));
        if any {
            changed.push(g.key.clone());
        }
    }
    changed
}

/// The names a game only the cloud has is searched for: its own (and its
/// title in Ludusavi's database), then its other versions' (`family`: the
/// key of each game, here and in the cloud, to its family), since a
/// Switch names it in the console's language and an emulator or a PC
/// version often in English.
fn cloud_names<'a>(cfg: &'a AppConfig, cg: &'a CloudGame, cards: &'a [CloudGame], family: &HashMap<String, String>) -> Vec<&'a str> {
    let mut out: Vec<&str> = cg.title.as_deref().into_iter().collect();
    out.push(cg.name.as_str());
    out.extend(cg.ludusavi_title.as_deref());
    if let Some(f) = family.get(&cg.key) {
        let same = |key: &str| key != cg.key && family.get(key) == Some(f);
        out.extend(cfg.games.iter().filter(|g| same(&g.key)).map(|g| g.name.as_str()));
        out.extend(cards.iter().filter(|c| same(&c.key)).map(|c| c.name.as_str()));
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|n| !n.trim().is_empty() && seen.insert(n.to_lowercase()));
    out
}

/// Pick automatic artwork for the games only the cloud has that show none
/// (`cards`, the cloud's list): a game a Switch backed up by itself, which
/// no device chose images for. The cloud's images come first, as for a
/// library game the first time; then what is still missing is picked like
/// a library game's ([`fill`]), by its name and its other versions' names
/// ([`cloud_names`]), stored on this PC and put in the cloud where it has
/// nothing of that kind, so the other devices show it too. A card is tried
/// again after a few days ([`RETRY_DAYS`]), or once SteamGridDB can be
/// asked. Returns the keys of the games whose artwork changed.
pub fn sweep_cloud(cfg: &AppConfig, cloud: &Cloud, cards: &[CloudGame], family: &HashMap<String, String>, src: &dyn Sources) -> Vec<String> {
    let tried = state::load().cloud_art;
    let mut changed = Vec::new();
    for cg in cards.iter().filter(|c| cfg.game(&c.key).is_none()) {
        let g = savelib::entry_of(cg);
        let again = match tried.get(&cg.key) {
            None => true,
            Some(t) => (src.has_sgdb() && !t.sgdb) || Utc::now() - t.at > Duration::days(RETRY_DAYS),
        };
        if !again || !AUTO_KINDS.iter().any(|k| needs(cfg, &g, k)) {
            continue;
        }
        let at = match Folders::of(cloud, &cg.key) {
            Ok(at) => at,
            Err(e) => {
                log(format!("{}: the game's folders are unknown: {e:#}", cg.key));
                continue;
            }
        };
        let mut any = match artsync::pull(cloud.files(), &at) {
            Ok(p) => p.any(),
            Err(e) => {
                log(format!("{}: the cloud's artwork wasn't fetched: {e:#}", cg.key));
                false
            }
        };
        let kinds: Vec<&str> = AUTO_KINDS.iter().copied().filter(|k| needs(cfg, &g, k)).collect();
        if !kinds.is_empty() {
            let (steam, appid) = appids(&g);
            let picked = pick_named(src, steam, appid, chosen(&g), &cloud_names(cfg, cg, cards, family), &kinds);
            let filled = store(cfg, &cg.key, picked);
            if !filled.is_empty() {
                any = true;
                log(format!("{}: picked {} automatically (a game only the cloud has)", cg.key, filled.join(", ")));
                if let Err(e) = artsync::push(cloud.files(), &at) {
                    log(format!("{}: the artwork wasn't uploaded: {e:#}", cg.key));
                }
            }
        }
        let _ = state::update(|s| s.cloud_art.insert(cg.key.clone(), AutoArt { at: Utc::now(), sgdb: src.has_sgdb() }));
        if any {
            changed.push(cg.key.clone());
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::localart::By;
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    /// Steam's cache and CDN and SteamGridDB, each with the images of some
    /// kinds, writing down what was asked.
    #[derive(Default)]
    struct Fake {
        dir: PathBuf,
        cache: Vec<&'static str>,
        cdn: Vec<&'static str>,
        sgdb: Option<BTreeMap<&'static str, Vec<(u64, i64)>>>,
        asked: RefCell<Vec<String>>,
        /// The only names SteamGridDB knows (empty: any).
        known: Vec<&'static str>,
    }

    impl Fake {
        fn file(&self, name: &str) -> PathBuf {
            let f = self.dir.join(name);
            std::fs::write(&f, name).unwrap();
            f
        }
        fn note(&self, what: String) {
            self.asked.borrow_mut().push(what);
        }
    }

    impl Sources for Fake {
        fn steam_cache(&self, appid: u32, kind: &str) -> Option<PathBuf> {
            self.note(format!("cache {appid} {kind}"));
            self.cache.contains(&kind).then(|| self.file(&format!("cache-{kind}.jpg")))
        }
        fn steam_cdn(&self, appid: u32, kind: &str) -> Result<Option<PathBuf>> {
            self.note(format!("cdn {appid} {kind}"));
            Ok(self.cdn.contains(&kind).then(|| self.file(&format!("cdn-{kind}.jpg"))))
        }
        fn has_sgdb(&self) -> bool {
            self.sgdb.is_some()
        }
        fn sgdb_game(&self, appid: Option<u32>, name: &str) -> Result<Option<u64>> {
            self.note(format!("sgdb game {appid:?} {name}"));
            Ok((self.known.is_empty() || self.known.contains(&name)).then_some(7))
        }
        fn sgdb_images(&self, game: u64, kind: &str) -> Result<Vec<SgdbImage>> {
            self.note(format!("sgdb images {game} {kind}"));
            let list = self.sgdb.as_ref().and_then(|s| s.get(kind)).cloned().unwrap_or_default();
            Ok(list
                .into_iter()
                .map(|(id, score)| SgdbImage {
                    id,
                    url: format!("https://cdn2.steamgriddb.com/{kind}/{id}.png"),
                    thumb: String::new(),
                    width: 600,
                    height: 900,
                    score,
                    style: String::new(),
                    author: String::new(),
                })
                .collect())
        }
        fn download(&self, url: &str) -> Result<PathBuf> {
            self.note(format!("download {url}"));
            Ok(self.file(&format!("sgdb-{}", url.rsplit('/').next().unwrap())))
        }
    }

    fn picked(p: &[Picked]) -> Vec<(String, String)> {
        p.iter().map(|p| (p.kind.clone(), p.source.clone())).collect()
    }

    #[test]
    fn steam_art_first_then_the_cdn_then_steamgriddb() {
        let tmp = tempfile::tempdir().unwrap();
        let sgdb = BTreeMap::from([("logo", vec![(1, 0)]), ("icon", vec![(2, 3)])]);
        let src = Fake { dir: tmp.path().into(), cache: vec!["cover"], cdn: vec!["hero"], sgdb: Some(sgdb), ..Fake::default() };
        let p = pick(&src, Some(620), Some(620), None, "Portal 2", &AUTO_KINDS);
        assert_eq!(
            picked(&p),
            [
                ("cover".into(), "steam".into()),
                ("hero".into(), "steam".into()),
                ("logo".into(), "https://cdn2.steamgriddb.com/logo/1.png".into()),
                ("icon".into(), "https://cdn2.steamgriddb.com/icon/2.png".into()),
            ]
        );
        assert_eq!((p[0].temp, p[1].temp), (false, true), "the cache's file stays where Steam keeps it");
        let asked = src.asked.borrow().clone();
        assert_eq!(
            asked,
            [
                "cache 620 cover",
                "cache 620 hero",
                "cdn 620 hero",
                "cache 620 logo",
                "cdn 620 logo",
                // Found once, by its Steam app id.
                "sgdb game Some(620) Portal 2",
                "sgdb images 7 logo",
                "download https://cdn2.steamgriddb.com/logo/1.png",
                "cache 620 icon",
                "cdn 620 icon",
                "sgdb images 7 icon",
                "download https://cdn2.steamgriddb.com/icon/2.png",
            ]
        );
    }

    #[test]
    fn the_most_popular_image_by_name_without_steam() {
        let tmp = tempfile::tempdir().unwrap();
        // Out of order, with a tie: the highest score, the first of equals.
        let sgdb = BTreeMap::from([("cover", vec![(10, 2), (11, 9), (12, 9), (13, -1)]), ("hero", vec![])]);
        let src = Fake { dir: tmp.path().into(), sgdb: Some(sgdb), ..Fake::default() };
        let p = pick(&src, None, None, None, "Celeste", &["cover", "hero"]);
        assert_eq!(picked(&p), [("cover".into(), "https://cdn2.steamgriddb.com/cover/11.png".into())]);
        assert!(src.asked.borrow().iter().all(|a| !a.starts_with("cache") && !a.starts_with("cdn")), "not a Steam game");
        assert!(src.asked.borrow().contains(&"sgdb game None Celeste".to_string()));
        // Without a key nothing is asked.
        let none = Fake { dir: tmp.path().into(), ..Fake::default() };
        assert!(pick(&none, None, Some(504230), None, "Celeste", &AUTO_KINDS).is_empty());
        assert!(none.asked.borrow().is_empty());
    }

    /// A game named after its folder isn't found by that name: the title
    /// Ludusavi's database knows it by is asked next.
    #[test]
    fn the_ludusavi_title_when_the_name_finds_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let sgdb = BTreeMap::from([("cover", vec![(3, 1)])]);
        let src = Fake { dir: tmp.path().into(), sgdb: Some(sgdb), known: vec!["Alan Wake II"], ..Fake::default() };
        let p = pick_named(&src, None, None, None, &["AlanWake2", "Alan Wake II"], &["cover"]);
        assert_eq!(picked(&p), [("cover".into(), "https://cdn2.steamgriddb.com/cover/3.png".into())]);
        let asked: Vec<String> = src.asked.borrow().iter().filter(|a| a.starts_with("sgdb game")).cloned().collect();
        assert_eq!(asked, ["sgdb game None AlanWake2", "sgdb game None Alan Wake II"]);
    }

    /// The game on SteamGridDB the user took artwork from is the one asked,
    /// whatever the game is called here (a Chinese name SteamGridDB doesn't
    /// know) and whatever its Steam app id says.
    #[test]
    fn the_game_the_user_took_artwork_from_comes_first() {
        let tmp = tempfile::tempdir().unwrap();
        let sgdb = BTreeMap::from([("hero", vec![(5, 1)])]);
        let src = Fake { dir: tmp.path().into(), sgdb: Some(sgdb), ..Fake::default() };
        let p = pick(&src, None, Some(367520), Some(42), "空洞骑士", &["hero"]);
        assert_eq!(picked(&p), [("hero".into(), "https://cdn2.steamgriddb.com/hero/5.png".into())]);
        let asked = src.asked.borrow().clone();
        assert!(asked.iter().all(|a| !a.starts_with("sgdb game")), "not looked up: {asked:?}");
        assert!(asked.contains(&"sgdb images 42 hero".to_string()), "{asked:?}");
    }

    /// Automatic images fill only kinds with nothing, never one the user
    /// chose; going back to automatic is the user's decision and stays.
    #[test]
    fn automatic_images_fill_gaps_only() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", tmp.path().join("home"));
        let mut cfg = AppConfig::default();
        cfg.device.name = "PC".into();
        // An empty Steam folder of its own: never the real one.
        std::fs::create_dir_all(tmp.path().join("Steam")).unwrap();
        cfg.steam.root = Some(tmp.path().join("Steam"));
        let g = GameEntry { key: "celeste".into(), name: "Celeste".into(), ..Default::default() };
        let mine = tmp.path().join("mine.png");
        std::fs::write(&mine, b"mine").unwrap();
        localart::set_choice("celeste", "cover", &mine, &Choice::user("PC", Some("file".into()))).unwrap();
        let sgdb = BTreeMap::from([("cover", vec![(1, 5)]), ("hero", vec![(2, 5)]), ("logo", vec![(3, 5)]), ("icon", vec![(4, 5)])]);
        let src = Fake { dir: tmp.path().into(), sgdb: Some(sgdb), ..Fake::default() };
        assert!(due(&cfg, &g, None, true));
        assert_eq!(fill(&cfg, &g, &src, &AUTO_KINDS), ["hero", "logo", "icon"]);
        assert_eq!(std::fs::read(localart::file("celeste", "cover").unwrap()).unwrap(), b"mine");
        let hero = localart::choice("celeste", "hero").unwrap();
        assert_eq!((hero.by, hero.decided(), hero.source.as_deref()), (By::Auto, None, Some("https://cdn2.steamgriddb.com/hero/2.png")));
        // Nothing left to fill.
        assert!(!due(&cfg, &g, None, true));
        assert!(fill(&cfg, &g, &src, &AUTO_KINDS).is_empty());

        // Back to automatic: the user's cover goes, SteamGridDB's comes, as a decision.
        reset(&cfg, &g, "cover", &src, &steamart::Live).unwrap();
        let cover = localart::choice("celeste", "cover").unwrap();
        assert_eq!((cover.by, cover.reset, cover.decided().is_some()), (By::Auto, true, true));
        // (The fake's downloads hold their own names.)
        assert_eq!(std::fs::read(localart::file("celeste", "cover").unwrap()).unwrap(), b"sgdb-1.png");
        assert!(!tmp.path().join("sgdb-1.png").exists(), "the download is gone once stored");
        // Nothing found: none, on purpose; an image found later keeps the decision.
        let empty = Fake { dir: tmp.path().into(), ..Fake::default() };
        reset(&cfg, &g, "logo", &empty, &steamart::Live).unwrap();
        assert!(localart::file("celeste", "logo").is_none());
        let at = localart::choice("celeste", "logo").unwrap().at;
        assert_eq!(fill(&cfg, &g, &src, &AUTO_KINDS), ["logo"]);
        let logo = localart::choice("celeste", "logo").unwrap();
        assert_eq!((logo.reset, logo.at), (true, at));
    }

    fn card(key: &str, name: &str) -> CloudGame {
        CloudGame::from(&GameEntry { key: key.into(), name: name.into(), ..Default::default() })
    }

    /// A game only the cloud has is searched for by its own name, then by
    /// its other versions' (here and in the cloud), each name once.
    #[test]
    fn a_cloud_games_names_include_its_other_versions() {
        let mut cfg = AppConfig::default();
        cfg.games.push(GameEntry { key: "steam-botw".into(), name: "The Legend of Zelda: Breath of the Wild".into(), ..Default::default() });
        let cards = vec![card("nx-botw", "塞尔达传说 旷野之息"), card("cemu-botw", "the legend of zelda: breath of the wild"), card("other", "Celeste")];
        let family: HashMap<String, String> =
            [("nx-botw", "botw"), ("cemu-botw", "botw"), ("steam-botw", "botw"), ("other", "other")].map(|(k, f)| (k.to_string(), f.to_string())).into();
        assert_eq!(cloud_names(&cfg, &cards[0], &cards, &family), ["塞尔达传说 旷野之息", "The Legend of Zelda: Breath of the Wild"]);
        assert_eq!(cloud_names(&cfg, &cards[2], &cards, &family), ["Celeste"]);
    }

    /// A game a Switch backed up by itself, which only the cloud has and no
    /// device chose images for: found by its other version's English name,
    /// stored here and put in the cloud, and not asked again for days.
    #[test]
    fn games_only_the_cloud_has_get_artwork_too() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", tmp.path().join("home"));
        let mut cfg = AppConfig::default();
        cfg.device.name = "PC".into();
        std::fs::create_dir_all(tmp.path().join("Steam")).unwrap();
        cfg.steam.root = Some(tmp.path().join("Steam"));
        std::fs::create_dir_all(tmp.path().join("cloud")).unwrap();
        cfg.cloud = crate::config::CloudConfig::LocalFolder { path: tmp.path().join("cloud") };
        let cloud = crate::cloud::open(&cfg).unwrap().unwrap();
        let cards = vec![card("nx-botw", "塞尔达传说 旷野之息"), card("cemu-botw", "The Legend of Zelda: Breath of the Wild")];
        for c in &cards {
            cloud.put_game(c).unwrap();
        }
        let family: HashMap<String, String> = [("nx-botw", "botw"), ("cemu-botw", "botw")].map(|(k, f)| (k.to_string(), f.to_string())).into();
        let sgdb = BTreeMap::from([("cover", vec![(1, 5)]), ("hero", vec![(2, 5)]), ("logo", vec![(3, 5)]), ("icon", vec![(4, 5)])]);
        let src = Fake { dir: tmp.path().into(), sgdb: Some(sgdb), known: vec!["The Legend of Zelda: Breath of the Wild"], ..Fake::default() };
        let changed = sweep_cloud(&cfg, &cloud, &cards, &family, &src);
        assert_eq!(changed, ["nx-botw", "cemu-botw"]);
        assert_eq!(std::fs::read(localart::file("nx-botw", "cover").unwrap()).unwrap(), b"sgdb-1.png");
        assert_eq!(localart::choice("nx-botw", "cover").unwrap().by, By::Auto);
        let asked = src.asked.borrow().clone();
        assert!(
            asked.contains(&"sgdb game None 塞尔达传说 旷野之息".to_string())
                && asked.contains(&"sgdb game None The Legend of Zelda: Breath of the Wild".to_string()),
            "{asked:?}"
        );
        // Put in the cloud: a device without images of its own takes them from there.
        assert!(std::fs::read_dir(tmp.path().join("cloud")).unwrap().count() > 0);
        // Tried: not again for days, and a game in the library is the library's.
        src.asked.borrow_mut().clear();
        assert!(sweep_cloud(&cfg, &cloud, &cards, &family, &src).is_empty());
        assert!(src.asked.borrow().is_empty());
        cfg.games.push(GameEntry { key: "nx-new".into(), name: "New".into(), ..Default::default() });
        assert!(sweep_cloud(&cfg, &cloud, &[card("nx-new", "New")], &family, &src).is_empty());
    }
}
