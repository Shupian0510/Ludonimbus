//! Artwork chosen in Ludonimbus (`%APPDATA%\Ludonimbus\art\<game>\<kind>.<ext>`),
//! and what is known about each image (`choices.json` beside them, [`Choice`]):
//! whether the user chose it or it was picked automatically
//! ([`crate::autoart`]), when, and on which device.
//!
//! The library shows it ([`crate::artsync::shown`]); "Add to Steam" copies it
//! into Steam's grid folder, and so does choosing it for a game in Steam
//! ([`crate::steamart`]). The user's choices follow them to their other
//! devices ([`crate::artsync`]).
//!
//! An image without a record is from before 1.0: a choice of the user's,
//! made when the file was written (one that came from the cloud then counts
//! as automatic), already as it should be in Steam.

use crate::{paths, steam, util};
use anyhow::{anyhow, Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use ts_rs::TS;

const EXTS: [&str; 4] = ["png", "jpg", "jpeg", "webp"];
const CHOICES: &str = "choices.json";

/// `choices.json` is read, changed and written under this lock, so two
/// threads of the app never lose each other's change.
static LOCK: Mutex<()> = Mutex::new(());

/// Who chose an image.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "ArtBy")]
pub enum By {
    /// The user, in Ludonimbus or in Steam.
    User,
    /// Ludonimbus, because the game had none ([`crate::autoart`]).
    Auto,
}

/// What is known about a game's image of one kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    /// The image's hash (blake3). Empty: there is no image (the user went
    /// back to automatic and nothing was found yet).
    #[serde(default)]
    pub hash: String,
    pub by: By,
    /// When the user chose it, or went back to automatic; for an automatic
    /// image, when it was picked.
    pub at: DateTime<Utc>,
    /// The name of the device it was chosen on.
    #[serde(default)]
    pub device: String,
    /// The user went back to automatic at `at` (`by` is [`By::Auto`]).
    #[serde(default, skip_serializing_if = "is_false")]
    pub reset: bool,
    /// Where it came from: a SteamGridDB image's address, `steam` (Steam's
    /// own image of the game, or one chosen in Steam), `file`, `cloud`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// When this device put it into Steam, or the user chose not to there.
    /// `None`: not yet ([`crate::artsync::to_steam`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steam: Option<DateTime<Utc>>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

impl Choice {
    /// A choice of the user's, made now on this device.
    pub fn user(device: &str, source: Option<String>) -> Choice {
        Choice { hash: String::new(), by: By::User, at: Utc::now(), device: device.to_string(), reset: false, source, steam: None }
    }

    /// An image picked automatically, now on this device.
    pub fn auto(device: &str, source: Option<String>) -> Choice {
        Choice { by: By::Auto, ..Choice::user(device, source) }
    }

    /// When the user decided this: chose the image, or went back to
    /// automatic. `None` for an image picked automatically.
    pub fn decided(&self) -> Option<DateTime<Utc>> {
        (self.by == By::User || self.reset).then_some(self.at)
    }
}

pub fn dir(key: &str) -> PathBuf {
    paths::data_dir().join("art").join(key)
}

/// The game's image of one kind. `None` for a kind that isn't one of
/// [`steam::ART_KINDS`], so a name from a URL can't point at another file.
pub fn file(key: &str, kind: &str) -> Option<PathBuf> {
    if !steam::ART_KINDS.contains(&kind) {
        return None;
    }
    let d = dir(key);
    EXTS.iter().map(|e| d.join(format!("{kind}.{e}"))).find(|p| p.is_file())
}

/// `(kind, file)` for every kind that has an image.
pub fn all(key: &str) -> Vec<(String, PathBuf)> {
    steam::ART_KINDS.iter().filter_map(|k| file(key, k).map(|f| (k.to_string(), f))).collect()
}

pub fn hash(p: &Path) -> Option<String> {
    std::fs::read(p).ok().map(|b| blake3::hash(&b).to_hex().to_string())
}

fn read_choices(key: &str) -> BTreeMap<String, Choice> {
    std::fs::read(dir(key).join(CHOICES)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn write_choices(key: &str, all: &BTreeMap<String, Choice>) -> Result<()> {
    let path = dir(key).join(CHOICES);
    if all.is_empty() {
        let _ = std::fs::remove_file(path);
        return Ok(());
    }
    util::atomic_write(&path, &serde_json::to_vec_pretty(all)?)
}

/// What is known about the game's image of one kind: its record, or for an
/// image from before 1.0, a choice of the user's made when the file was
/// written. `None`: no image and no record.
pub fn choice(key: &str, kind: &str) -> Option<Choice> {
    let image = file(key, kind);
    if let Some(c) = read_choices(key).remove(kind) {
        // A record whose image is gone says nothing any more, unless it
        // stands for no image.
        if c.hash.is_empty() || image.is_some() {
            return Some(c);
        }
    }
    let image = image?;
    let hash = hash(&image)?;
    let at: DateTime<Utc> = std::fs::metadata(&image).and_then(|m| m.modified()).map(DateTime::from).unwrap_or_else(|_| Utc::now());
    // Downloaded from the cloud by an earlier version: someone's image the
    // game had none of here, not a choice made here.
    let pulled = crate::state::game(key).art_pulled.get(kind) == Some(&hash);
    Some(Choice { hash, by: if pulled { By::Auto } else { By::User }, at, device: String::new(), reset: false, source: None, steam: Some(at) })
}

/// Who chose the game's image of one kind, and when the user decided it
/// ([`Choice::decided`]), without reading the image: one from before 1.0 is
/// the user's, decided when it was written. `None`: no image, no record.
pub fn decision(key: &str, kind: &str) -> Option<(By, Option<DateTime<Utc>>)> {
    if let Some(c) = read_choices(key).remove(kind) {
        return Some((c.by, c.decided()));
    }
    let image = file(key, kind)?;
    let at = std::fs::metadata(&image).and_then(|m| m.modified()).map(DateTime::from).ok();
    Some((By::User, at))
}

/// Store an image as the game's artwork of one kind (replacing the old one)
/// with what is known about it (`choice`; its hash is the image's).
pub fn set_choice(key: &str, kind: &str, src: &Path, choice: &Choice) -> Result<PathBuf> {
    let dest = store(key, kind, src)?;
    let hash = hash(&dest).ok_or_else(|| anyhow!("can't read {}", dest.display()))?;
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = read_choices(key);
    all.insert(kind.to_string(), Choice { hash, ..choice.clone() });
    write_choices(key, &all)?;
    Ok(dest)
}

/// Record that the game has no image of one kind on purpose (`choice`, its
/// hash empty): the user went back to automatic and nothing was found.
pub fn set_none(key: &str, kind: &str, choice: &Choice) -> Result<()> {
    if !steam::ART_KINDS.contains(&kind) {
        return Err(anyhow!(crate::tr!("未知的图片类型 {kind}", "Unknown image type {kind}")));
    }
    remove_images(key, kind);
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = read_choices(key);
    all.insert(kind.to_string(), Choice { hash: String::new(), ..choice.clone() });
    std::fs::create_dir_all(dir(key))?;
    write_choices(key, &all)
}

/// Change the record of one kind, when there is one (an image from before
/// 1.0 gets its record first).
pub fn update_choice(key: &str, kind: &str, f: impl FnOnce(&mut Choice)) -> Result<()> {
    let Some(mut c) = choice(key, kind) else { return Ok(()) };
    f(&mut c);
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = read_choices(key);
    all.insert(kind.to_string(), c);
    write_choices(key, &all)
}

/// Store an image as the game's artwork of one kind (replacing the old
/// one), without a record: as an image from before 1.0, a choice of the
/// user's made now.
pub fn set(key: &str, kind: &str, src: &Path) -> Result<PathBuf> {
    let dest = store(key, kind, src)?;
    forget(key, kind);
    Ok(dest)
}

fn store(key: &str, kind: &str, src: &Path) -> Result<PathBuf> {
    if !steam::ART_KINDS.contains(&kind) {
        return Err(anyhow!(crate::tr!("未知的图片类型 {kind}", "Unknown image type {kind}")));
    }
    let d = dir(key);
    std::fs::create_dir_all(&d)?;
    let dest = d.join(format!("{kind}.{}", steam::image_ext(src)));
    // Copied next to the old one first: `src` may be the old one itself.
    let tmp = d.join(format!(".{kind}.new"));
    util::copy_now(src, &tmp).with_context(|| crate::tr!("无法保存图片 {}", "Couldn't save the image {}", dest.display()))?;
    remove_images(key, kind);
    std::fs::rename(&tmp, &dest).with_context(|| crate::tr!("无法保存图片 {}", "Couldn't save the image {}", dest.display()))?;
    Ok(dest)
}

fn remove_images(key: &str, kind: &str) {
    let d = dir(key);
    for e in EXTS {
        let _ = std::fs::remove_file(d.join(format!("{kind}.{e}")));
    }
}

fn forget(key: &str, kind: &str) {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = read_choices(key);
    if all.remove(kind).is_some() {
        let _ = write_choices(key, &all);
    }
}

/// Remove the game's image of one kind and its record.
pub fn clear(key: &str, kind: &str) {
    remove_images(key, kind);
    forget(key, kind);
}

pub fn remove_all(key: &str) {
    // A key is one folder's name: never the art folder itself or one beside it.
    if key.is_empty() || key.contains(['/', '\\']) || key.contains("..") {
        return;
    }
    let _ = std::fs::remove_dir_all(dir(key));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_go_with_their_images() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", tmp.path().join("home"));
        let img = |name: &str, bytes: &[u8]| {
            let f = tmp.path().join(name);
            std::fs::write(&f, bytes).unwrap();
            f
        };
        assert_eq!(choice("g", "cover"), None);
        // An image from before 1.0: the user's, already in Steam.
        set("g", "cover", &img("a.png", b"a")).unwrap();
        let old = choice("g", "cover").unwrap();
        assert_eq!((old.by, old.decided().is_some(), old.steam.is_some()), (By::User, true, true));
        assert_eq!(old.hash, blake3::hash(b"a").to_hex().to_string());
        // An automatic image, as recorded; replacing the file's format leaves one file.
        let auto = Choice::auto("PC", Some("steam".into()));
        set_choice("g", "cover", &img("b.jpg", b"b"), &auto).unwrap();
        let c = choice("g", "cover").unwrap();
        assert_eq!((c.by, c.decided(), c.source.as_deref()), (By::Auto, None, Some("steam")));
        assert!(file("g", "cover").unwrap().ends_with("cover.jpg"));
        assert_eq!(std::fs::read_dir(dir("g")).unwrap().count(), 2);
        // Storing a file over itself keeps it.
        let same = file("g", "cover").unwrap();
        set_choice("g", "cover", &same, &Choice::user("PC", None)).unwrap();
        assert_eq!(std::fs::read(file("g", "cover").unwrap()).unwrap(), b"b");
        // No image on purpose: the record stays, the file goes.
        set_none("g", "cover", &Choice { reset: true, ..Choice::auto("PC", None) }).unwrap();
        assert!(file("g", "cover").is_none());
        let none = choice("g", "cover").unwrap();
        assert!(none.hash.is_empty() && none.decided().is_some());
        clear("g", "cover");
        assert_eq!(choice("g", "cover"), None);
    }
}
