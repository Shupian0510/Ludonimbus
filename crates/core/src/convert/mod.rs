//! Converting saves between formats (the 1.0 backlog, items 10 and 12;
//! `rules/README.md`, "Formats"). A game's versions may keep the same
//! progress in different files: an N64 game's cartridge memory as a
//! recompilation's file, an emulator's `.eep`, RetroArch's `.srm`; one save
//! under another name on another platform; Stardew Valley's farms,
//! compressed on the Switch ([`stardew`]). Its rule then gives each
//! platform's `format` (and `file`, the name of a save that is one file)
//! and the line's `canon`: the form every one of those formats decodes to
//! and encodes from.
//!
//! A [`Codec`] is pure: files in, files out, no I/O; codecs are found by id
//! ([`codec`]). Converting decodes with the source platform's codec and
//! encodes with the target's ([`convert`]); what the target's format can't
//! hold is named ([`Encoded::dropped`]) and stays behind.
//!
//! Saves are converted when the user moves them to another version
//! ([`crate::transfer`]), and at every sync for a version the user let sync
//! with one of another format ([`crate::converted`]).

use anyhow::{anyhow, bail, Result};
use std::collections::BTreeMap;

/// A save as files: path relative to the rule's folder → bytes. Canonical
/// forms use the same shape, with a codec's own part names as paths.
pub type Files = BTreeMap<String, Vec<u8>>;

/// A save encoded in a format, and what the format couldn't hold.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Encoded {
    pub files: Files,
    /// Canonical parts the format has no place for.
    pub dropped: Vec<String>,
}

/// One save format: how its files become the line's canonical form, and
/// back.
pub trait Codec: Sync {
    /// Its id in rules (`format:`).
    fn id(&self) -> &'static str;
    /// What it is called in the interface.
    fn name(&self) -> &'static str;
    /// The canonical form it decodes to and encodes from (`canon:`).
    fn canon(&self) -> &'static str;
    /// The canonical parts of a save in this format.
    fn decode(&self, files: &Files) -> Result<Files>;
    /// A save in this format from canonical parts; `file` is the name the
    /// rule gives this platform's save, for formats of one file.
    fn encode(&self, canon: &Files, file: Option<&str>) -> Result<Encoded>;
    /// The parts among `canon` this format has no place for
    /// ([`Encoded::dropped`]).
    fn leaves_out(&self, canon: &Files) -> Vec<String>;
    /// Whether a file by this name is none of the save's: `decode` passes
    /// over it.
    fn skips(&self, _path: &str) -> bool {
        false
    }
    /// Whether its save is named by the rule's `file` (one file, or the
    /// name its files share); without one, the target's own save file names it.
    fn needs_file(&self) -> bool;
}

/// One file as it is: the canonical part `data`. For a save that is the same
/// bytes everywhere under another name.
struct Bytes;

impl Codec for Bytes {
    fn id(&self) -> &'static str {
        "bytes"
    }
    fn name(&self) -> &'static str {
        "file"
    }
    fn canon(&self) -> &'static str {
        "bytes"
    }
    fn decode(&self, files: &Files) -> Result<Files> {
        let mut all = files.values();
        match (all.next(), all.next()) {
            (Some(data), None) => Ok(Files::from([("data".to_string(), data.clone())])),
            (None, _) => bail!(crate::tr!("没有存档文件可以转换", "No save file to convert")),
            _ => bail!(crate::tr!("这种格式只有一个文件，这里有 {} 个", "This format is one file; there are {}", files.len())),
        }
    }
    fn encode(&self, canon: &Files, file: Option<&str>) -> Result<Encoded> {
        let data = canon.get("data").ok_or_else(|| anyhow!("no data to write"))?;
        let file = file.filter(|f| !f.trim().is_empty()).ok_or_else(|| anyhow!("the rule gives this platform no file name"))?;
        Ok(Encoded { files: Files::from([(file.to_string(), data.clone())]), dropped: self.leaves_out(canon) })
    }
    fn leaves_out(&self, canon: &Files) -> Vec<String> {
        canon.keys().filter(|k| *k != "data").cloned().collect()
    }
    fn needs_file(&self) -> bool {
        true
    }
}

pub mod n64;
pub mod stardew;

/// Every codec Ludonimbus knows.
static CODECS: &[&dyn Codec] = &[&Bytes, &n64::Recomp, &n64::Emulator, &n64::RetroArch, &stardew::Pc, &stardew::Switch];

/// The codec with this id.
pub fn codec(id: &str) -> Option<&'static dyn Codec> {
    CODECS.iter().copied().find(|c| c.id() == id)
}

/// Convert a save from format `from` to format `to` through their canonical
/// form; `file`: the target platform's file name.
pub fn convert(files: &Files, from: &str, to: &str, file: Option<&str>) -> Result<Encoded> {
    let a = codec(from).ok_or_else(|| anyhow!("unknown save format {from}"))?;
    let b = codec(to).ok_or_else(|| anyhow!("unknown save format {to}"))?;
    if a.canon() != b.canon() {
        bail!("save formats {from} and {to} don't share a canonical form ({} and {})", a.canon(), b.canon());
    }
    b.encode(&a.decode(files)?, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_file_under_another_name() {
        let files = Files::from([("SAVE.BIN".to_string(), b"progress".to_vec())]);
        let out = convert(&files, "bytes", "bytes", Some("game.sav")).unwrap();
        assert_eq!(out, Encoded { files: Files::from([("game.sav".to_string(), b"progress".to_vec())]), dropped: vec![] });
        assert!(convert(&Files::new(), "bytes", "bytes", Some("game.sav")).is_err(), "nothing to convert");
        let two = Files::from([("a".to_string(), vec![1]), ("b".to_string(), vec![2])]);
        assert!(convert(&two, "bytes", "bytes", Some("x")).is_err(), "one file only");
        assert!(convert(&files, "bytes", "bytes", None).is_err(), "the target needs a name");
        assert!(convert(&files, "bytes", "nope", Some("x")).is_err(), "unknown format");
        assert!(codec("bytes").is_some_and(|c| c.needs_file()));
    }
}
