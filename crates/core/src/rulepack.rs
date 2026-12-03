//! Rules that come between releases.
//!
//! The rules (`adapters/`, `rules/games/`) are built into the program. They
//! are data, and a game's entry shouldn't have to wait for a release: what
//! `main` holds is published as one signed file (`.github/workflows/rules.yml`),
//! the pack, which an installed program downloads once a day and reads in
//! front of its own rules.
//!
//! - **Signed** with the key of the app's own updates, or it isn't read: a
//!   rule says which files are uploaded and where a restore writes.
//! - **Newer** than the rules built in ([`BUILT_IN`]) and than the last one,
//!   or it isn't taken. A program updated since has newer rules of its own.
//! - **Entry by entry**: a pack's entry replaces the built-in one of the same
//!   key. One this program can't read (it needs a newer program) is left out
//!   and the built-in one stays, as do built-in ones the pack doesn't have.
//!
//! What needs code stays with releases: a save format to convert, a new kind
//! of field.

use crate::config::AppConfig;
use anyhow::{bail, Context, Result};
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock, RwLock};
use std::time::Duration;
use ts_rs::TS;

/// The key the app's updates are signed with (`tauri.conf.json`).
pub const PUBLIC_KEY: &str =
    "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDk5NUY4Qjk5OUJGNkZDQjgKUldTNC9QYWJtWXRmbVRpWjlFOU9OcTNNUy9YWEVLK2UrOWxvT2RoUEVabmlQVHhISmRTa0ZxMS8K";

/// Where the pack is: the repository's `rules` branch, and a mirror of it
/// for where GitHub can't be reached. The signature says whether it is ours,
/// wherever it comes from.
const SOURCES: [&str; 2] =
    ["https://raw.githubusercontent.com/Shupian0510/Ludonimbus/rules/rules.json", "https://cdn.jsdelivr.net/gh/Shupian0510/Ludonimbus@rules/rules.json"];

/// How often to look.
const EVERY: Duration = Duration::from_secs(24 * 3600);
/// The largest pack taken (the rules are about 100 KB).
const LARGEST: u64 = 8 << 20;
/// The form of the published file.
const FORMAT: u32 = 1;

/// When the rules built into this program were last changed (seconds since
/// 1970, the commit's time); 0 when the build couldn't tell.
pub fn built_in() -> u64 {
    option_env!("LUDONIMBUS_RULES_VERSION").and_then(|v| v.trim().parse().ok()).unwrap_or(0)
}

/// The published file: the pack's text with its signature.
#[derive(Debug, Serialize, Deserialize)]
struct Sealed {
    format: u32,
    pack: String,
    /// What `tauri signer sign` writes for the bytes of `pack`.
    signature: String,
}

/// The rules of a pack.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Pack {
    /// When they were last changed, as [`built_in`].
    pub version: u64,
    /// The rule files: their path in the repository, and their text.
    #[serde(default)]
    pub files: BTreeMap<String, String>,
}

fn verify(key: &str, data: &[u8], signature: &str) -> Result<()> {
    let text = |b64: &str| -> Result<String> { Ok(String::from_utf8(base64::engine::general_purpose::STANDARD.decode(b64.trim())?)?) };
    let key = minisign_verify::PublicKey::decode(&text(key)?).map_err(|e| anyhow::anyhow!("the key: {e}"))?;
    let signature = minisign_verify::Signature::decode(&text(signature)?).map_err(|e| anyhow::anyhow!("the signature: {e}"))?;
    key.verify(data, &signature, true).map_err(|e| anyhow::anyhow!("{e}"))
}

/// The pack in a published file, if `key` signed it.
fn open(bytes: &[u8], key: &str) -> Result<Pack> {
    let sealed: Sealed = serde_json::from_slice(bytes).context("not a rule pack")?;
    if sealed.format != FORMAT {
        bail!("a rule pack of a newer form ({})", sealed.format);
    }
    verify(key, sealed.pack.as_bytes(), &sealed.signature).context("the rule pack's signature")?;
    serde_json::from_str(&sealed.pack).context("the rule pack's text")
}

// ------------------------------------------------------------ the one in use

fn dir() -> PathBuf {
    crate::paths::data_dir().join("rules")
}

fn file() -> PathBuf {
    dir().join("rules.json")
}

/// The pack in use: the one downloaded last, when it is newer than the rules
/// built in. Read once, then replaced by what [`take`] installs.
fn slot() -> &'static RwLock<Option<Arc<Pack>>> {
    static SLOT: OnceLock<RwLock<Option<Arc<Pack>>>> = OnceLock::new();
    SLOT.get_or_init(|| RwLock::new(read().map(Arc::new)))
}

fn read() -> Option<Pack> {
    let bytes = std::fs::read(file()).ok()?;
    match open(&bytes, PUBLIC_KEY) {
        Ok(p) if p.version > built_in() => Some(p),
        Ok(_) => None,
        Err(e) => {
            log(format!("the downloaded rules aren't used: {e:#}"));
            None
        }
    }
}

fn active() -> Option<Arc<Pack>> {
    slot().read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The version of the pack in use, 0 without one.
fn active_version() -> u64 {
    slot().read().unwrap_or_else(|e| e.into_inner()).as_ref().map_or(0, |p| p.version)
}

/// The version of the rules in use.
pub fn version() -> u64 {
    active_version().max(built_in())
}

/// The text of the rule file at `path` in the repository, from the pack.
pub fn text(path: &str) -> Option<String> {
    active()?.files.get(path).cloned()
}

/// The pack's rule files in the folder `dir` of the repository: name and text.
pub fn files_in(dir: &str) -> Vec<(String, String)> {
    let Some(pack) = active() else { return Vec::new() };
    let below = |p: &str| p.strip_prefix(dir)?.strip_prefix('/').filter(|n| !n.contains('/')).map(str::to_string);
    pack.files.iter().filter_map(|(p, t)| Some((below(p)?, t.clone()))).collect()
}

/// The entries of a YAML list in the pack this program can read: `sound`
/// looks at each once it is. The others are left out.
pub fn entries<T: serde::de::DeserializeOwned>(path: &str, sound: impl Fn(&T) -> bool) -> Vec<T> {
    let Some(text) = text(path) else { return Vec::new() };
    let list: Vec<serde_yaml::Value> = match serde_yaml::from_str(&text) {
        Ok(l) => l,
        Err(e) => {
            log(format!("{path}: {e}"));
            return Vec::new();
        }
    };
    let entry = |v| match serde_yaml::from_value::<T>(v) {
        Ok(e) if sound(&e) => Some(e),
        Ok(_) => {
            log(format!("{path}: an entry isn't used: it names a place it may not"));
            None
        }
        Err(e) => {
            log(format!("{path}: an entry isn't used: {e}"));
            None
        }
    };
    list.into_iter().filter_map(entry).collect()
}

/// Whether a save pattern of a pack starts at a root by name and stays below
/// it.
pub fn stays_below(pattern: &str) -> bool {
    !pattern.contains('\\') && crate::spec::split_pattern(pattern).is_ok_and(|(_, rest)| !rest.contains(':') && rest.split('/').all(|c| c != ".."))
}

/// Something made from the rules, made again when a new pack is in use. What
/// was made before stays where it is: rules are handed out for as long as the
/// program runs, and a new pack is rare.
pub struct Cached<T: 'static>(RwLock<Option<(u64, &'static T)>>);

impl<T> Cached<T> {
    #[allow(clippy::new_without_default)]
    pub const fn new() -> Cached<T> {
        Cached(RwLock::new(None))
    }

    pub fn get(&self, make: impl FnOnce() -> T) -> &'static T {
        let version = active_version();
        if let Some((v, made)) = *self.0.read().unwrap_or_else(|e| e.into_inner()) {
            if v == version {
                return made;
            }
        }
        let made: &'static T = Box::leak(Box::new(make()));
        *self.0.write().unwrap_or_else(|e| e.into_inner()) = Some((version, made));
        made
    }
}

// --------------------------------------------------------------- new ones

/// Use the pack in a published file, if `key` signed it and it is newer than
/// the rules in use. Whether it was. (Public for tests, which have a key of
/// their own.)
#[doc(hidden)]
pub fn take(bytes: &[u8], key: &str) -> Result<bool> {
    let pack = open(bytes, key)?;
    if pack.version <= version() {
        return Ok(false);
    }
    std::fs::create_dir_all(dir())?;
    crate::util::atomic_write(&file(), bytes)?;
    log(format!("rules of {} in use ({} files)", pack.version, pack.files.len()));
    *slot().write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(pack));
    Ok(true)
}

/// Use `pack`, whatever its signature and version. For tests.
#[doc(hidden)]
pub fn use_for_tests(pack: Pack) {
    *slot().write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(pack));
}

fn download(url: &str) -> Result<Vec<u8>> {
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(20)).user_agent(&format!("Ludonimbus/{}", crate::APP_VERSION)).build();
    let mut body = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(agent.get(url).call()?.into_reader(), LARGEST + 1), &mut body)?;
    if body.len() as u64 > LARGEST {
        bail!("larger than a rule pack");
    }
    Ok(body)
}

/// How the rules stand.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "RulesStatus")]
pub struct Status {
    /// When the rules in use were last changed (seconds since 1970); 0 when
    /// not known.
    pub version: u64,
    /// New ones were taken just now.
    pub updated: bool,
}

/// Look for newer rules now.
pub fn update() -> Result<Status> {
    let mut failed = Vec::new();
    for url in SOURCES {
        match download(url).and_then(|b| take(&b, PUBLIC_KEY)) {
            Ok(updated) => {
                looked();
                return Ok(Status { version: version(), updated });
            }
            // Not published yet: nothing newer.
            Err(e) if matches!(e.downcast_ref::<ureq::Error>(), Some(ureq::Error::Status(404, _))) => {
                looked();
                return Ok(Status { version: version(), updated: false });
            }
            Err(e) => failed.push(format!("{url}: {e:#}")),
        }
    }
    log(format!("no look for new rules: {}", failed.join("; ")));
    bail!(crate::tr!("连不上规则的下载地址，稍后再试", "The rules can't be reached for now. Try again later"))
}

/// When the last look was, kept as a file's time.
fn look_file() -> PathBuf {
    dir().join("looked")
}

fn looked() {
    let _ = std::fs::create_dir_all(dir()).and_then(|_| std::fs::write(look_file(), b""));
}

/// [`update`], once a day, unless the user turned it off
/// ([`AppConfig::rule_updates`]). Whether new rules were taken.
pub fn update_now_and_then(cfg: &AppConfig) -> bool {
    let age = || std::fs::metadata(look_file()).ok()?.modified().ok()?.elapsed().ok();
    if !cfg.rule_updates || age().is_some_and(|a| a < EVERY) {
        return false;
    }
    // Also when it fails: no hammering while offline.
    looked();
    update().is_ok_and(|s| s.updated)
}

fn log(m: impl AsRef<str>) {
    crate::logger::log("rules", m.as_ref());
}

#[cfg(test)]
mod tests {
    use super::*;

    // Made once with `tauri signer generate` and `tauri signer sign`; the
    // private key was thrown away.
    const KEY: &str = include_str!("../tests/fixtures/rulepack/test.key.pub");
    const SEALED: &str = include_str!("../tests/fixtures/rulepack/rules.json");

    #[test]
    fn only_what_the_key_signed_is_opened() {
        let pack = open(SEALED.as_bytes(), KEY).unwrap();
        assert_eq!((pack.version, pack.files.len()), (4_000_000_000, 1));
        // Another key, other text, no signature, another form.
        assert!(open(SEALED.as_bytes(), PUBLIC_KEY).is_err());
        let mut sealed: Sealed = serde_json::from_str(SEALED).unwrap();
        let good = sealed.pack.clone();
        sealed.pack = good.replace("4000000000", "4000000001");
        assert!(open(serde_json::to_string(&sealed).unwrap().as_bytes(), KEY).is_err());
        sealed.pack = good;
        sealed.signature = String::new();
        assert!(open(serde_json::to_string(&sealed).unwrap().as_bytes(), KEY).is_err());
        let mut newer: serde_json::Value = serde_json::from_str(SEALED).unwrap();
        newer["format"] = 2.into();
        assert!(open(newer.to_string().as_bytes(), KEY).is_err());
        assert!(open(b"<html>", KEY).is_err());
    }

    #[test]
    fn the_key_is_the_apps() {
        let conf: serde_json::Value = serde_json::from_str(include_str!("../../../app/src-tauri/tauri.conf.json")).unwrap();
        assert_eq!(conf["plugins"]["updater"]["pubkey"], PUBLIC_KEY);
    }

    #[test]
    fn patterns_stay_below_their_root() {
        for good in ["{home}/Saved Games/Falcom/*.dat", "{install}/**", "{documents}/My Games/X"] {
            assert!(stays_below(good), "{good}");
        }
        for bad in ["C:/Windows/*", "/etc/passwd", "{home}/../x", "{home}/a/../../b", "{home}/C:/x", "{home}\\x"] {
            assert!(!stays_below(bad), "{bad}");
        }
    }
}
