//! Game artwork in the cloud, so the user's choices follow them to every
//! device, including games a device only knows from the cloud (docs/archive/plan-v2.md
//! §3.6, "封面跟着你走"): `games/<folder>/art/<kind>.<ext>` plus
//! `games/<folder>/art/art.json`, per kind the image's file name and hash and
//! who chose it ([`Item`]).
//!
//! **Who wins.** Each image is the user's choice ([`By::User`]: picked in
//! Ludonimbus, or set in Steam itself, [`adopt_from_steam`]) or picked
//! automatically ([`crate::autoart`]); going back to automatic is a choice
//! of the user's too. Per kind, the newest choice of the user's wins on
//! every device: a device takes a newer one from the cloud (and puts it
//! into Steam, [`to_steam`]), and sends its own when it is newer than the
//! cloud's. An automatic image never replaces a choice: it only fills a
//! kind the cloud, or a device, has nothing of. An item without `by` was
//! written before 1.0 and counts as automatic, which is exactly how it was
//! used then.
//!
//! **Old versions.** They read `file` and `hash` and ignore the rest; when
//! one uploads an image it writes the index again without the other kinds'
//! `by` and `at`, which then count as automatic (a device that has them
//! keeps showing them). An image going back to automatic with nothing to
//! show is an item with an empty `file`, which they skip.
//!
//! **Where.** A game has one set of artwork, wherever its folders are
//! ([`crate::cloud::gamedata`]): each kind is the newest choice in any of
//! the game's folders, else the first folder's image. A device writes into
//! the folder it writes to.
//!
//! **Cost.** Sending reads the game's indexes and writes one, and uploads
//! only the images that changed; nothing at all when nothing changed here.
//! Fetching reads the indexes and downloads only images that change here.
//! A sync fetches every few hours, or when a kind is missing.

use crate::cloud::gamedata::Folders;
use crate::cloud::store::{join, Store};
use crate::config::{AppConfig, GameEntry};
use crate::localart::{self, By, Choice};
use crate::steamart::{self, ArtHands};
use crate::{logger, paths, state, steam, steamlibcache};
use anyhow::{anyhow, Result};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The kinds the library, the game page and Steam show.
pub const KINDS: [&str; 5] = ["cover", "wide", "hero", "logo", "icon"];
const INDEX: &str = "art.json";
/// The folder of a game's artwork.
const KIND: &str = "art";
/// How often a sync asks the cloud for the other devices' choices.
pub const CHECK_HOURS: i64 = 6;
/// The kinds a custom image set in Steam itself can be (a shortcut's icon
/// is a path in its entry, not an image of its own).
const FROM_STEAM: [&str; 4] = ["cover", "wide", "hero", "logo"];
/// A file Steam writes this long after Ludonimbus gave it an image is that
/// image (a plugin has Steam write it, in Steam's own format).
const SETTLE_SECS: i64 = 120;

fn log(msg: impl AsRef<str>) {
    logger::log("art", msg);
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct Index {
    #[serde(default)]
    files: BTreeMap<String, Item>,
}

/// One kind's image in the cloud.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Item {
    /// Its file name; empty: none (the user went back to automatic and
    /// nothing was found).
    file: String,
    hash: String,
    /// Who chose it; absent: written before 1.0, counts as automatic.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    by: Option<By>,
    /// When the user chose it (or went back to automatic); for an automatic
    /// image, when it was picked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    at: Option<DateTime<Utc>>,
    /// The name of the device it was chosen on.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    device: String,
    /// The user went back to automatic at `at`.
    #[serde(default, skip_serializing_if = "is_false")]
    reset: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

impl Item {
    fn of(c: &Choice, file: String, hash: String) -> Item {
        Item { file, hash, by: Some(c.by), at: Some(c.at), device: c.device.clone(), reset: c.reset }
    }

    /// When the user decided this ([`Choice::decided`]).
    fn decided(&self) -> Option<DateTime<Utc>> {
        match self.by {
            Some(By::User) => self.at,
            Some(By::Auto) if self.reset => self.at,
            _ => None,
        }
    }

    fn has_image(&self) -> bool {
        valid_name(&self.file) && !self.hash.is_empty()
    }
}

/// What this device does with the cloud's image of a kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Take {
    /// Keeps what it has.
    No,
    /// Takes the image where it has none; what it decided stays.
    Image,
    /// Takes the user's newer decision: its image, or none.
    Decision,
}

/// [`Take`] for the cloud's `item` of a kind, with `local` what this device has.
fn take(local: Option<&Choice>, item: &Item) -> Take {
    let mine = local.and_then(Choice::decided);
    let gap = local.is_none_or(|l| l.hash.is_empty()) && item.has_image();
    match (item.decided(), mine) {
        (Some(theirs), m) if m.is_none_or(|m| theirs > m) => Take::Decision,
        (Some(theirs), Some(m)) if theirs < m => Take::No,
        _ if gap => Take::Image,
        _ => Take::No,
    }
}

/// Whether this device's choice of a kind goes to the cloud, over the
/// cloud's `item` of it.
fn send(local: &Choice, item: Option<&Item>) -> bool {
    let image_missing = !local.hash.is_empty() && !item.is_some_and(Item::has_image);
    match (local.decided(), item.and_then(Item::decided)) {
        (Some(mine), Some(theirs)) => mine > theirs || (mine == theirs && image_missing),
        (Some(_), None) => true,
        (None, Some(_)) => false,
        (None, None) => image_missing,
    }
}

/// What was last sent or fetched of a kind: its image and its decision.
fn stamp(c: &Choice) -> String {
    format!("{}@{}", c.hash, c.decided().map(|t| t.to_rfc3339()).unwrap_or_default())
}

fn modified(p: &Path) -> Option<DateTime<Utc>> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok().map(DateTime::from)
}

// ---------------------------------------------------------------------------
// What a device shows

/// Where the image of one kind a game shows comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shown {
    /// Steam's custom image of the game (in `userdata/<account>/config/grid`).
    Steam { account: String, appid: u32, file: PathBuf },
    /// Ludonimbus's ([`localart`]).
    Local(PathBuf),
    /// Steam's own image of a game it installed (its library cache).
    Library { appid: u32, file: PathBuf },
}

impl Shown {
    pub fn file(&self) -> &Path {
        match self {
            Shown::Steam { file, .. } | Shown::Local(file) | Shown::Library { file, .. } => file,
        }
    }
}

/// The image of one kind this device shows for a game ([`shown`]), with
/// `root` the Steam folder.
pub fn shown_in(root: Option<&Path>, g: &GameEntry, kind: &str) -> Option<Shown> {
    let custom = root.and_then(|r| {
        let (account, appid) = g.steam.as_ref().map(|l| (&l.account, l.appid)).or_else(|| g.store.as_ref().map(|s| (&s.account, s.appid)))?;
        steam::art_file(r, account, appid, kind).map(|file| Shown::Steam { account: account.clone(), appid, file })
    });
    let local = localart::file(&g.key, kind);
    let (by, decided) = local.as_ref().and_then(|_| localart::decision(&g.key, kind)).unwrap_or((By::Auto, None));
    let user = local.clone().filter(|_| by == By::User);
    match custom {
        // The newer of the user's choice here and the image in Steam.
        Some(s) if decided.is_some_and(|d| Some(d) > modified(s.file())) => {
            if let Some(l) = user {
                return Some(Shown::Local(l));
            }
        }
        Some(s) => return Some(s),
        None => {
            if let Some(l) = user {
                return Some(Shown::Local(l));
            }
        }
    }
    // Automatic: Steam's own image of a game it installed, as Steam has it
    // now, else the one picked.
    let library = root.zip(g.store.as_ref()).and_then(|(r, s)| {
        let file = steamlibcache::file(r, s.appid, steamlibcache::Kind::of_art(kind)?)?;
        Some(Shown::Library { appid: s.appid, file })
    });
    library.or_else(|| local.map(Shown::Local))
}

/// The image of one kind this device shows for a game: the newest choice of
/// the user's, Ludonimbus's or Steam's custom image (Steam's when they are
/// as new: Ludonimbus writes Steam's after its own, [`crate::steamart`]);
/// else, for a game Steam installed, Steam's own image; else the one picked
/// automatically.
pub fn shown(cfg: &AppConfig, g: &GameEntry, kind: &str) -> Option<PathBuf> {
    shown_in(steam::root(cfg).as_deref(), g, kind).map(|s| s.file().to_path_buf())
}

/// What the artwork picker says about the image of one kind a game shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "ArtChoice")]
pub struct ChoiceView {
    pub kind: String,
    /// `None`: the game shows nothing of this kind.
    pub by: Option<By>,
    /// When the user chose it.
    pub at: Option<DateTime<Utc>>,
    /// The device it was chosen on (empty: this one, or not known).
    pub device: String,
    /// Where it came from: a SteamGridDB image's address, `steam`, `file`, `cloud`.
    pub source: Option<String>,
}

pub fn choice_view(cfg: &AppConfig, g: &GameEntry, kind: &str) -> ChoiceView {
    let none = ChoiceView { kind: kind.to_string(), by: None, at: None, device: String::new(), source: None };
    match shown_in(steam::root(cfg).as_deref(), g, kind) {
        None => none,
        Some(Shown::Library { .. }) => ChoiceView { by: Some(By::Auto), source: Some("steam".into()), ..none },
        Some(Shown::Steam { file, .. }) if steamart::chosen_in_steam(cfg, g, kind).is_some_and(|(f, _)| f == file) => {
            ChoiceView { by: Some(By::User), at: modified(&file), source: Some("steam".into()), ..none }
        }
        Some(_) => match localart::choice(&g.key, kind) {
            Some(c) => ChoiceView { by: Some(c.by), at: c.decided(), device: c.device, source: c.source, ..none },
            None => ChoiceView { by: Some(By::User), ..none },
        },
    }
}

// ---------------------------------------------------------------------------
// The cloud

fn read_index(store: &dyn Store, dir: &str) -> Result<Option<Index>> {
    Ok(store.read(&join(&[dir, INDEX]))?.and_then(|b| serde_json::from_slice(&b).ok()))
}

/// Every folder's index of the game's artwork, with the folder: one read each.
fn load(store: &dyn Store, at: &Folders) -> Result<Vec<(String, Index)>> {
    let mut out = Vec::new();
    for (_, dir) in at.read_dirs(KIND) {
        if let Some(idx) = read_index(store, &dir)? {
            out.push((dir, idx));
        }
    }
    Ok(out)
}

/// The game's artwork in the cloud, each kind with the folder it is in: the
/// newest decision of the user's in any folder, else the first folder's
/// image.
fn merged(indexes: &[(String, Index)]) -> BTreeMap<String, (String, Item)> {
    let mut found: BTreeMap<String, (String, Item)> = BTreeMap::new();
    for (dir, idx) in indexes {
        for (kind, item) in &idx.files {
            if !KINDS.contains(&kind.as_str()) || !(item.has_image() || item.decided().is_some()) {
                continue;
            }
            let newer = found.get(kind).is_none_or(|(_, have)| item.decided() > have.decided());
            if newer {
                found.insert(kind.clone(), (dir.clone(), item.clone()));
            }
        }
    }
    found
}

/// Upload this device's choices that changed since it last sent or fetched
/// them, where they win over the cloud's ([`send`]), into the folder of the
/// game `at` this device writes to. No request when nothing changed here.
/// Returns whether anything was written.
pub fn push(store: &dyn Store, at: &Folders) -> Result<bool> {
    let key = at.key();
    let st = state::game(key);
    let mine: Vec<(&str, Choice)> =
        KINDS.iter().filter_map(|k| Some((*k, localart::choice(key, k)?))).filter(|(k, c)| st.art_pushed.get(*k) != Some(&stamp(c))).collect();
    if mine.is_empty() {
        return Ok(false);
    }
    let indexes = load(store, at)?;
    let found = merged(&indexes);
    let dir = at.write_dir(KIND);
    let mut idx = indexes.iter().find(|(d, _)| *d == dir).map(|(_, i)| i.clone()).unwrap_or_default();
    let mut sent = false;
    let mut done = Vec::new();
    for (kind, c) in &mine {
        done.push((kind.to_string(), stamp(c)));
        if !send(c, found.get(*kind).map(|(_, i)| i)) {
            continue;
        }
        let old = idx.files.get(*kind).cloned();
        let remove_old = |keep: &str| {
            if let Some(o) = old.as_ref().filter(|o| valid_name(&o.file) && o.file != keep) {
                let _ = store.remove(&join(&[&dir, &o.file]));
            }
        };
        let item = if c.hash.is_empty() {
            // Back to automatic with nothing here: an automatic image the
            // folder has stays as the automatic one.
            match old.as_ref().filter(|o| o.has_image() && o.by != Some(By::User)) {
                Some(o) => Item::of(c, o.file.clone(), o.hash.clone()),
                None => {
                    remove_old("");
                    Item::of(c, String::new(), String::new())
                }
            }
        } else {
            let file = localart::file(key, kind).ok_or_else(|| anyhow!("{key}: the {kind} is gone"))?;
            let name = match old.as_ref().filter(|o| o.has_image() && o.hash == c.hash) {
                Some(o) => o.file.clone(),
                None => {
                    let name = format!("{kind}.{}", steam::image_ext(&file));
                    store.upload(&join(&[&dir, &name]), &file)?;
                    remove_old(&name);
                    name
                }
            };
            Item::of(c, name, c.hash.clone())
        };
        idx.files.insert(kind.to_string(), item);
        sent = true;
    }
    if sent {
        store.write(&join(&[&dir, INDEX]), &serde_json::to_vec_pretty(&idx)?)?;
    }
    state::update_game(key, |s| {
        for (k, h) in done {
            s.art_pushed.insert(k, h);
        }
    })?;
    Ok(sent)
}

/// What [`pull`] changed here.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Pulled {
    /// Each kind whose image changed, with whether by a decision of the
    /// user's (made on another device).
    pub kinds: Vec<(String, bool)>,
}

impl Pulled {
    pub fn any(&self) -> bool {
        !self.kinds.is_empty()
    }
}

/// Take the cloud's artwork of the game `at` where it wins over this
/// device's ([`take`]): the user's newer choices, and images of kinds this
/// device has none of. Works for a game only the cloud has too.
pub fn pull(store: &dyn Store, at: &Folders) -> Result<Pulled> {
    let key = at.key();
    let found = merged(&load(store, at)?);
    let mut out = Pulled::default();
    let mut stamps = Vec::new();
    for (kind, (dir, item)) in &found {
        let local = localart::choice(key, kind);
        let how = take(local.as_ref(), item);
        if how == Take::No {
            continue;
        }
        let cloud = Some("cloud".to_string());
        let decision = how == Take::Decision;
        let c = match (decision, local.as_ref().filter(|l| l.decided().is_some())) {
            // Fills a gap; this device's decision (back to automatic) stays.
            (false, Some(l)) => Choice { source: cloud, ..l.clone() },
            _ => Choice {
                hash: String::new(),
                by: if decision { item.by.unwrap_or(By::Auto) } else { By::Auto },
                at: item.at.unwrap_or_else(Utc::now),
                device: item.device.clone(),
                reset: decision && item.reset,
                source: cloud,
                steam: None,
            },
        };
        if !item.has_image() {
            localart::set_none(key, kind, &c)?;
        } else if local.as_ref().is_some_and(|l| l.hash == item.hash) {
            // Already this image: only what is known about it changes.
            localart::update_choice(key, kind, |x| *x = Choice { hash: item.hash.clone(), ..c.clone() })?;
        } else {
            let tmp = paths::staging_dir().join(format!("art-{key}-{}", item.file));
            store.download(&join(&[dir, &item.file]), &tmp)?;
            let res = localart::set_choice(key, kind, &tmp, &c);
            let _ = std::fs::remove_file(&tmp);
            res?;
        }
        out.kinds.push((kind.clone(), decision));
        if let Some(now) = localart::choice(key, kind) {
            stamps.push((kind.clone(), stamp(&now)));
        }
    }
    if !stamps.is_empty() {
        // What came from the cloud isn't sent back.
        state::update_game(key, |s| {
            for (k, h) in stamps {
                s.art_pushed.insert(k, h);
            }
        })?;
    }
    Ok(out)
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_') && !name.starts_with('.')
}

// ---------------------------------------------------------------------------
// Steam

/// Take a custom image set in Steam itself as the user's choice of that
/// kind (at the file's time, on this device), when it is newer than what
/// this device decided and isn't one Ludonimbus gave Steam
/// ([`steamart::chosen_in_steam`]): it goes to the other devices like a
/// choice made in Ludonimbus. Returns the kinds taken.
pub fn adopt_from_steam(cfg: &AppConfig, g: &GameEntry) -> Vec<&'static str> {
    let mut out = Vec::new();
    for kind in FROM_STEAM {
        let Some((file, time)) = steamart::chosen_in_steam(cfg, g, kind) else { continue };
        let Some(hash) = localart::hash(&file) else { continue };
        let local = localart::choice(&g.key, kind);
        if local.as_ref().is_some_and(|l| l.hash == hash) {
            continue;
        }
        let time: DateTime<Utc> = time.into();
        let after = local.as_ref().and_then(|l| l.decided().max(l.steam.map(|t| t + Duration::seconds(SETTLE_SECS))));
        if after.is_some_and(|t| time <= t) {
            continue;
        }
        let c = Choice { at: time, steam: Some(Utc::now()), ..Choice::user(&cfg.device.name, Some("steam".into())) };
        match localart::set_choice(&g.key, kind, &file, &c) {
            Ok(_) => out.push(kind),
            Err(e) => log(format!("{}: the {kind} chosen in Steam wasn't taken: {e:#}", g.key)),
        }
    }
    out
}

/// Put this device's choices into Steam where they aren't yet
/// ([`Choice::steam`]): a choice made on another device, going back to
/// automatic (Steam's own image goes back), or one Steam couldn't take
/// before (a shortcut's icon while Steam ran), through a Steam plugin when
/// one can, else Steam's files. An automatic image goes only to a shortcut
/// Ludonimbus created, where Steam shows nothing of that kind. Nothing for
/// a game not in Steam here. Returns the kinds Steam took.
pub fn to_steam(cfg: &AppConfig, g: &GameEntry, hands: &dyn ArtHands) -> Vec<String> {
    let kinds = steamart::kinds(cfg, g);
    let mut out = Vec::new();
    for kind in &kinds {
        let Some(c) = localart::choice(&g.key, kind).filter(|c| c.steam.is_none()) else { continue };
        let file = localart::file(&g.key, kind);
        let done = match (c.by, &file) {
            (By::User, Some(f)) => steamart::apply(cfg, g, kind, f, hands).map(Some),
            (By::Auto, _) if c.reset => steamart::restore(cfg, g, kind, hands).map(Some),
            (By::Auto, Some(f)) if steamart::created_without(cfg, g, kind) => steamart::apply(cfg, g, kind, f, hands).map(Some),
            // Not Steam's: done with it.
            _ => Ok(None),
        };
        match done {
            Ok(Some(o)) if o.icon_waits => continue,
            Ok(o) => {
                if o.is_some() {
                    out.push(kind.clone());
                }
                if let Err(e) = localart::update_choice(&g.key, kind, |c| c.steam = Some(Utc::now())) {
                    log(format!("{}: {e:#}", g.key));
                }
            }
            Err(e) => log(format!("{}: the {kind} wasn't put into Steam: {e:#}", g.key)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud::memory::Memory;

    fn index(kinds: &[&str]) -> Vec<u8> {
        let files = kinds.iter().map(|k| (k.to_string(), Item { file: format!("{k}.png"), hash: format!("h-{k}"), ..Item::default() })).collect();
        serde_json::to_vec(&Index { files }).unwrap()
    }

    fn at(minutes: i64) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-11-28T12:00:00Z").unwrap().with_timezone(&Utc) + Duration::minutes(minutes)
    }

    fn user(hash: &str, minutes: i64) -> Choice {
        Choice { hash: hash.into(), at: at(minutes), ..Choice::user("PC", None) }
    }

    fn auto(hash: &str) -> Choice {
        Choice { hash: hash.into(), at: at(0), ..Choice::auto("PC", None) }
    }

    fn item(c: &Choice) -> Item {
        Item::of(c, if c.hash.is_empty() { String::new() } else { "cover.png".into() }, c.hash.clone())
    }

    #[test]
    fn each_kind_comes_from_the_folder_with_the_newest_choice() {
        let store = Memory::new();
        store.put("games/b/art/art.json", &index(&["cover", "hero"]));
        store.put("games/c/art/art.json", &index(&["cover", "logo", "icon"]));
        let at = Folders::new("b", &["a".to_string(), "b".to_string(), "c".to_string()]);
        let found = merged(&load(&store, &at).unwrap());
        let from: Vec<(&str, &str)> = found.iter().map(|(k, (dir, _))| (k.as_str(), dir.as_str())).collect();
        assert_eq!(from, [("cover", "games/b/art"), ("hero", "games/b/art"), ("icon", "games/c/art"), ("logo", "games/c/art")]);
        // One read per folder.
        assert_eq!(store.take().read, 3);
        // A choice of the user's in a later folder wins over an image from before.
        let chosen = Index { files: [("cover".to_string(), item(&user("mine", 5)))].into() };
        store.put("games/c/art/art.json", &serde_json::to_vec(&chosen).unwrap());
        assert_eq!(merged(&load(&store, &at).unwrap())["cover"].0, "games/c/art");
    }

    /// The newest choice of the user's wins; an automatic image never beats
    /// one, and fills only a kind that has nothing.
    #[test]
    fn who_wins() {
        // Nothing here: anything with an image.
        assert_eq!(take(None, &item(&auto("a"))), Take::Image);
        assert_eq!(take(None, &item(&user("u", 1))), Take::Decision);
        // An image of this device's own (automatic) stays against another automatic one.
        assert_eq!(take(Some(&auto("mine")), &item(&auto("theirs"))), Take::No);
        // A choice of the user's beats an automatic image, both ways.
        assert_eq!(take(Some(&auto("mine")), &item(&user("u", 1))), Take::Decision);
        assert_eq!(take(Some(&user("u", 1)), &item(&auto("a"))), Take::No);
        assert!(send(&user("u", 1), Some(&item(&auto("a")))));
        assert!(!send(&auto("a"), Some(&item(&user("u", 1)))));
        // The newer of two choices wins.
        assert_eq!(take(Some(&user("old", 1)), &item(&user("new", 2))), Take::Decision);
        assert_eq!(take(Some(&user("new", 2)), &item(&user("old", 1))), Take::No);
        assert!(send(&user("new", 2), Some(&item(&user("old", 1)))));
        assert!(!send(&user("old", 1), Some(&item(&user("new", 2)))));
        assert!(!send(&user("same", 1), Some(&item(&user("same", 1)))));
        // An automatic image goes only where the cloud has none.
        assert!(send(&auto("a"), None));
        assert!(!send(&auto("a"), Some(&item(&auto("b")))));
        // Back to automatic is a choice: newer than the old one, it wins;
        // with no image, an automatic one fills it without undoing it.
        let reset = Choice { reset: true, at: at(3), ..auto("") };
        assert_eq!(take(Some(&user("u", 1)), &item(&reset)), Take::Decision);
        assert_eq!(take(Some(&reset), &item(&user("u", 1))), Take::No);
        assert_eq!(take(Some(&reset), &item(&auto("a"))), Take::Image);
        assert!(send(&reset, Some(&item(&user("u", 1)))));
        // Its automatic image found later fills the cloud's empty one.
        assert!(send(&Choice { hash: "a".into(), ..reset.clone() }, Some(&item(&reset))));
        // An image from before 1.0 counts as automatic.
        let old = Item { file: "cover.png".into(), hash: "h".into(), ..Item::default() };
        assert_eq!(take(Some(&auto("mine")), &old), Take::No);
        assert_eq!(take(None, &old), Take::Image);
        assert!(send(&user("u", 1), Some(&old)));
    }

    /// An index from before 1.0 reads as automatic images; one written now
    /// still reads in a version from before (which knows `file` and `hash`).
    #[test]
    fn old_indexes_keep_working() {
        let old = br#"{"files":{"cover":{"file":"cover.png","hash":"abc"},"hero":{"file":"hero.jpg","hash":"def"}}}"#;
        let idx: Index = serde_json::from_slice(old).unwrap();
        assert!(idx.files.values().all(|i| i.has_image() && i.decided().is_none()));
        #[derive(Deserialize)]
        struct OldItem {
            file: String,
            #[allow(dead_code)]
            hash: String,
        }
        #[derive(Deserialize)]
        struct OldIndex {
            files: BTreeMap<String, OldItem>,
        }
        let now = Index { files: [("cover".to_string(), item(&user("u", 1))), ("hero".to_string(), item(&Choice { reset: true, ..auto("") }))].into() };
        let read: OldIndex = serde_json::from_slice(&serde_json::to_vec(&now).unwrap()).unwrap();
        assert_eq!(read.files["cover"].file, "cover.png");
        // None to show: a name an old version skips.
        assert!(!valid_name(&read.files["hero"].file));
    }
}
