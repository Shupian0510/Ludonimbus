//! Stardew Valley's saves (`rules/games/stardew-valley.yaml`): the same
//! files on every platform, one folder per farm with the farm's save (named
//! like the folder) and `SaveGameInfo`, except that the Switch (and Ryujinx
//! and Eden with it) keeps each farm's save zlib-compressed at zlib's
//! default level (`78 9C`) where the PC keeps the XML as it is.
//! `SaveGameInfo` and the settings are plain XML everywhere.
//!
//! Seen on a real Switch (game 1.6.9, 2026-12-01). The open-source tools
//! that read or write console saves split them the same way: HTOS (PS4)
//! compresses every file but `SaveGameInfo` and `startup_preferences`, and
//! the save readers stardew-checkup and stardew-save-editor inflate a farm's
//! save that is compressed.
//!
//! The saves are converted on their way to the other platform: a save line
//! holds the files as the game of the version whose line it is writes them.
//! The canonical form (`stardew`) is the PC's.

use super::{Codec, Encoded, Files};
use anyhow::{anyhow, bail, Result};
use flate2::write::ZlibEncoder;
use flate2::{Compression, Decompress, FlushDecompress, Status};
use std::io::Write;

/// No farm's save inflates to more than this (the largest are tens of MB).
const MAX_SAVE: u64 = 512 << 20;

/// The PC's saves: the canonical form as it is.
pub struct Pc;

/// The Switch's saves: every farm's save compressed.
pub struct Switch;

/// What a file in a farm's folder is.
#[derive(Debug, PartialEq, Eq)]
enum Kind {
    /// The farm's save, named like its folder (`Farm_123/Farm_123`).
    Farm,
    /// The copies of the save before that the PC keeps (`Farm_123_old`,
    /// `SaveGameInfo_old`).
    Old,
    /// `SaveGameInfo`, or anything else.
    Other,
}

fn kind(path: &str) -> Kind {
    let mut parts = path.rsplit('/');
    let (Some(name), Some(folder)) = (parts.next(), parts.next()) else {
        return Kind::Other;
    };
    match name.strip_suffix("_old") {
        Some(base) if base.eq_ignore_ascii_case(folder) || base.eq_ignore_ascii_case("SaveGameInfo") => Kind::Old,
        _ if name.eq_ignore_ascii_case(folder) => Kind::Farm,
        _ => Kind::Other,
    }
}

/// Whether `data` starts like a zlib stream (RFC 1950: deflate with a window
/// of at most 32 KiB, no preset dictionary, the check bits right). XML never
/// does: it starts with `<` or a byte order mark.
fn is_zlib(data: &[u8]) -> bool {
    match data {
        [cmf, flg, ..] => cmf & 0x0f == 8 && cmf >> 4 <= 7 && flg & 0x20 == 0 && ((u16::from(*cmf) << 8) | u16::from(*flg)).is_multiple_of(31),
        _ => false,
    }
}

/// The whole stream unpacked: one that ends early (a file cut off) is an
/// error, not a shorter save.
fn inflate(path: &str, data: &[u8]) -> Result<Vec<u8>> {
    let broken = || {
        anyhow!(crate::tr!(
            "「{}」是压缩的存档，但解不开：文件可能不完整",
            "\"{}\" is a compressed save that can't be unpacked: the file may be incomplete",
            path
        ))
    };
    let mut z = Decompress::new(true);
    let mut out: Vec<u8> = Vec::with_capacity(data.len().saturating_mul(8).min(64 << 20));
    loop {
        if out.capacity() - out.len() < 32 << 10 {
            out.reserve(out.len().max(256 << 10));
        }
        let (read, wrote) = (z.total_in(), z.total_out());
        let status = z.decompress_vec(&data[read as usize..], &mut out, FlushDecompress::None).map_err(|_| broken())?;
        if status == Status::StreamEnd {
            return Ok(out);
        }
        if z.total_in() == read && z.total_out() == wrote {
            return Err(broken());
        }
        if out.len() as u64 > MAX_SAVE {
            bail!(crate::tr!("「{}」解开后太大了", "\"{}\" is too large once unpacked", path));
        }
    }
}

fn deflate(data: &[u8]) -> Result<Vec<u8>> {
    let mut z = ZlibEncoder::new(Vec::with_capacity(data.len() / 8), Compression::default());
    z.write_all(data)?;
    Ok(z.finish()?)
}

/// The canonical saves: a farm's save (and the copy of the one before) that
/// is compressed inflated (from the Switch, or copied by hand into a PC's
/// folder), the rest as it is, whatever it holds.
fn decode(files: &Files) -> Result<Files> {
    if files.is_empty() {
        bail!(crate::tr!("没有存档文件可以转换", "No save file to convert"));
    }
    let packed = |path: &str, data: &[u8]| kind(path) != Kind::Other && is_zlib(data);
    files.iter().map(|(path, data)| Ok((path.clone(), if packed(path, data) { inflate(path, data)? } else { data.clone() }))).collect()
}

impl Codec for Pc {
    fn id(&self) -> &'static str {
        "stardew-pc"
    }
    fn name(&self) -> &'static str {
        "PC"
    }
    fn canon(&self) -> &'static str {
        "stardew"
    }
    fn decode(&self, files: &Files) -> Result<Files> {
        decode(files)
    }
    fn encode(&self, canon: &Files, _file: Option<&str>) -> Result<Encoded> {
        Ok(Encoded { files: canon.clone(), dropped: Vec::new() })
    }
    fn leaves_out(&self, _canon: &Files) -> Vec<String> {
        Vec::new()
    }
    fn needs_file(&self) -> bool {
        false
    }
}

impl Codec for Switch {
    fn id(&self) -> &'static str {
        "stardew-switch"
    }
    fn name(&self) -> &'static str {
        "Switch"
    }
    fn canon(&self) -> &'static str {
        "stardew"
    }
    fn decode(&self, files: &Files) -> Result<Files> {
        decode(files)
    }
    /// The farms' saves compressed; the PC's copies of the saves before stay
    /// behind (the Switch game keeps none, and its save data has little room).
    fn encode(&self, canon: &Files, _file: Option<&str>) -> Result<Encoded> {
        let mut out = Encoded { files: Files::new(), dropped: self.leaves_out(canon) };
        for (path, data) in canon {
            match kind(path) {
                Kind::Farm if !is_zlib(data) => {
                    out.files.insert(path.clone(), deflate(data)?);
                }
                Kind::Old => {}
                _ => {
                    out.files.insert(path.clone(), data.clone());
                }
            }
        }
        Ok(out)
    }
    fn leaves_out(&self, canon: &Files) -> Vec<String> {
        canon.keys().filter(|path| kind(path) == Kind::Old).cloned().collect()
    }
    fn needs_file(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::super::convert;
    use super::*;

    fn files(items: &[(&str, &[u8])]) -> Files {
        items.iter().map(|(p, d)| (p.to_string(), d.to_vec())).collect()
    }

    const FARM: &[u8] = "\u{feff}<?xml version=\"1.0\" encoding=\"utf-8\"?><SaveGame><player><name>Sample</name></player></SaveGame>".as_bytes();
    const INFO: &[u8] = b"<?xml version=\"1.0\" encoding=\"utf-8\"?><Farmer><gameVersion>1.6.9</gameVersion></Farmer>";

    #[test]
    fn a_switch_farm_is_unpacked_for_the_pc() {
        let packed = deflate(FARM).unwrap();
        assert_eq!(&packed[..2], &[0x78, 0x9c], "zlib at its default level, as the game writes it");
        let from_switch = files(&[("Farm_1/Farm_1", &packed), ("Farm_1/SaveGameInfo", INFO), ("Farm_2/Farm_2", &deflate(b"<SaveGame/>").unwrap())]);
        let out = convert(&from_switch, "stardew-switch", "stardew-pc", None).unwrap();
        assert_eq!(out.files, files(&[("Farm_1/Farm_1", FARM), ("Farm_1/SaveGameInfo", INFO), ("Farm_2/Farm_2", b"<SaveGame/>")]));
        assert!(out.dropped.is_empty());
    }

    #[test]
    fn a_pc_farm_is_packed_for_the_switch() {
        let from_pc = files(&[
            ("Farm_1/Farm_1", FARM),
            ("Farm_1/SaveGameInfo", INFO),
            ("Farm_1/Farm_1_old", b"<SaveGame>the day before</SaveGame>"),
            ("Farm_1/SaveGameInfo_old", INFO),
        ]);
        let out = convert(&from_pc, "stardew-pc", "stardew-switch", None).unwrap();
        let farm = &out.files["Farm_1/Farm_1"];
        assert_eq!(&farm[..2], &[0x78, 0x9c]);
        assert_eq!(inflate("Farm_1/Farm_1", farm).unwrap(), FARM, "the same save, compressed");
        assert_eq!(out.files["Farm_1/SaveGameInfo"], INFO, "plain on the Switch too");
        assert_eq!(out.files.len(), 2);
        assert_eq!(out.dropped, vec!["Farm_1/Farm_1_old".to_string(), "Farm_1/SaveGameInfo_old".to_string()]);
        // And back: what the Switch has is the PC's farm again.
        let back = convert(&out.files, "stardew-switch", "stardew-pc", None).unwrap();
        assert_eq!(back.files, files(&[("Farm_1/Farm_1", FARM), ("Farm_1/SaveGameInfo", INFO)]));
    }

    #[test]
    fn saves_already_in_the_form_are_kept() {
        // A Switch save that isn't compressed (older game versions) is read
        // as it is; a PC farm copied over compressed is unpacked.
        let plain = files(&[("Farm_1/Farm_1", FARM), ("Farm_1/SaveGameInfo", INFO)]);
        assert_eq!(convert(&plain, "stardew-switch", "stardew-pc", None).unwrap().files, plain);
        let packed = files(&[("Farm_1/Farm_1", &deflate(FARM).unwrap()), ("Farm_1/SaveGameInfo", INFO)]);
        assert_eq!(convert(&packed, "stardew-pc", "stardew-pc", None).unwrap().files, plain);
        assert_eq!(convert(&packed, "stardew-switch", "stardew-switch", None).unwrap().files, packed);
        // Anything else in a farm's folder (a mod's data) is nobody's save to
        // unpack: the same bytes both ways.
        let data = deflate(b"a mod's own").unwrap();
        let with = files(&[("Farm_1/Farm_1", FARM), ("Farm_1/data.bin", &data)]);
        let there = convert(&with, "stardew-pc", "stardew-switch", None).unwrap().files;
        assert_eq!(there["Farm_1/data.bin"], data);
        assert_eq!(convert(&there, "stardew-switch", "stardew-pc", None).unwrap().files, with);
    }

    #[test]
    fn what_is_what() {
        assert_eq!(kind("Farm_1/Farm_1"), Kind::Farm);
        assert_eq!(kind("farm_1/FARM_1"), Kind::Farm);
        assert_eq!(kind("Farm_1/Farm_1_old"), Kind::Old);
        assert_eq!(kind("Farm_1/SaveGameInfo_old"), Kind::Old);
        assert_eq!(kind("Farm_1/SaveGameInfo"), Kind::Other);
        assert_eq!(kind("Farm_1/Farm_2"), Kind::Other);
        assert_eq!(kind("Farm_1"), Kind::Other);
        assert!(is_zlib(&deflate(b"x").unwrap()) && !is_zlib(FARM) && !is_zlib(INFO) && !is_zlib(b"x") && !is_zlib(b""));
    }

    #[test]
    fn a_broken_save_stops_the_conversion() {
        let mut packed = deflate(FARM).unwrap();
        packed.truncate(packed.len() / 2);
        let broken = files(&[("Farm_1/Farm_1", &packed), ("Farm_1/SaveGameInfo", INFO)]);
        assert!(convert(&broken, "stardew-switch", "stardew-pc", None).is_err());
        assert!(convert(&Files::new(), "stardew-switch", "stardew-pc", None).is_err(), "nothing to convert");
    }
}
