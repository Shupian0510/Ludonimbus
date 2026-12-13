//! N64 cartridge saves (the 1.0 backlog, item 10): a game's EEPROM (4 or 16
//! Kbit), SRAM (256 Kbit), FlashRAM (1 Mbit) and Controller Paks, as three
//! families of programs keep them. Canonical form `n64`: the parts `eeprom`,
//! `sram`, `flash` and `mpk1`…`mpk4`, each in the N64's own byte order.
//!
//! - N64Recomp games (librecomp, `pi.cpp`): one `<game id>.bin` holding the
//!   game's one save type, sized by it, written byte by byte from the
//!   N64's memory (its own order).
//! - Project64 (`SaveType/*.cpp`) and mupen64plus (`device/cart/*.c`):
//!   `<name>.eep`, `.sra`, `.fla`, `.mpk`. EEPROM and Paks are byte arrays
//!   in the N64's order; SRAM and FlashRAM are copied from the emulated
//!   RAM as the host holds it, so each 32-bit word is reversed.
//! - RetroArch's N64 cores (mupen64plus-next, whose devices are
//!   mupen64plus's): one `.srm` of 0x48800 bytes with fixed places:
//!   EEPROM at 0, four Paks at 0x800, SRAM at 0x20800, FlashRAM at 0x28800;
//!   SRAM and FlashRAM reversed by word as in mupen64plus.
//!
//! A part that is all 0x00 or all 0xFF (nothing saved: erased memory) is
//! left out when decoding, so a RetroArch file's empty places don't travel.

use super::{Codec, Encoded, Files};
use anyhow::{anyhow, bail, Result};

const EEP4K: usize = 0x200;
const EEP16K: usize = 0x800;
const SRAM: usize = 0x8000;
const FLASH: usize = 0x20000;
const MPK: usize = 0x8000;

/// RetroArch's `.srm`: where each part is.
const SRM_EEPROM: usize = 0;
const SRM_MPK: usize = 0x800;
const SRM_SRAM: usize = SRM_MPK + 4 * MPK;
const SRM_FLASH: usize = SRM_SRAM + SRAM;
const SRM_SIZE: usize = SRM_FLASH + FLASH;

/// Each 32-bit word reversed (the emulators' SRAM and FlashRAM files).
pub(crate) fn swap32(data: &[u8]) -> Vec<u8> {
    let mut out = data.to_vec();
    for w in out.as_chunks_mut::<4>().0 {
        w.reverse();
    }
    out
}

/// Nothing saved there: all 0x00 or all 0xFF.
fn blank(data: &[u8]) -> bool {
    data.iter().all(|&b| b == 0) || data.iter().all(|&b| b == 0xFF)
}

/// The part a file of this size is, in the N64's order.
fn part_by_size(len: usize) -> Option<&'static str> {
    match len {
        EEP4K | EEP16K => Some("eeprom"),
        SRAM => Some("sram"),
        FLASH => Some("flash"),
        _ => None,
    }
}

/// The game's save memory among the canonical parts: FlashRAM, SRAM or
/// EEPROM (a game has one); `None` when there is none.
fn main_part(canon: &Files) -> Option<(&'static str, &Vec<u8>)> {
    ["flash", "sram", "eeprom"].into_iter().find_map(|p| canon.get(p).map(|d| (p, d)))
}

/// Which Controller Pak the part `mpk1`…`mpk4` is.
fn pak(part: &str) -> Option<usize> {
    part.strip_prefix("mpk").and_then(|n| n.parse::<usize>().ok()).filter(|n| (1..=4).contains(n))
}

/// What follows the last dot of a file's name, in lower case.
fn ending(path: &str) -> String {
    path.rsplit('.').next().unwrap_or_default().to_lowercase()
}

fn stem_of(file: Option<&str>) -> Result<&str> {
    file.map(str::trim).filter(|f| !f.is_empty()).ok_or_else(|| anyhow!("the rule gives this platform no file name"))
}

/// The name an emulator's files share: `file` without one of their
/// endings (the target's own save file can name it).
fn emulator_stem(file: Option<&str>) -> Result<&str> {
    let f = stem_of(file)?;
    Ok([".eep", ".sra", ".fla", ".mpk"]
        .iter()
        .find_map(|e| f.len().checked_sub(e.len()).filter(|&n| f[n..].eq_ignore_ascii_case(e)).map(|n| &f[..n]))
        .unwrap_or(f))
}

/// N64Recomp's `<game id>.bin`: the one save memory, in the N64's order.
pub struct Recomp;

impl Codec for Recomp {
    fn id(&self) -> &'static str {
        "n64-recomp"
    }
    fn name(&self) -> &'static str {
        "N64Recomp"
    }
    fn canon(&self) -> &'static str {
        "n64"
    }
    fn decode(&self, files: &Files) -> Result<Files> {
        let mut all = files.iter().filter(|(p, _)| !self.skips(p));
        let (Some((path, data)), None) = (all.next(), all.next()) else {
            bail!(crate::tr!("N64Recomp 的存档是一个 .bin 文件", "An N64Recomp save is one .bin file"));
        };
        let part = part_by_size(data.len()).ok_or_else(|| anyhow!(crate::tr!("{} 的大小不是 N64 的存档", "{} isn't the size of an N64 save", path)))?;
        Ok(Files::from([(part.to_string(), data.clone())]))
    }
    fn encode(&self, canon: &Files, file: Option<&str>) -> Result<Encoded> {
        let (_, data) = main_part(canon).ok_or_else(|| {
            anyhow!(crate::tr!("那份存档里只有手柄记忆卡（.mpk），没有卡带存档", "That save is only a Controller Pak (.mpk), with no cartridge save"))
        })?;
        Ok(Encoded { files: Files::from([(stem_of(file)?.to_string(), data.clone())]), dropped: self.leaves_out(canon) })
    }
    fn leaves_out(&self, canon: &Files) -> Vec<String> {
        let main = main_part(canon).map(|(part, _)| part);
        canon.keys().filter(|k| Some(k.as_str()) != main).cloned().collect()
    }
    fn skips(&self, path: &str) -> bool {
        ending(path) != "bin"
    }
    fn needs_file(&self) -> bool {
        true
    }
}

/// Project64's and mupen64plus's `<name>.eep / .sra / .fla / .mpk`.
pub struct Emulator;

impl Codec for Emulator {
    fn id(&self) -> &'static str {
        "n64-emulator"
    }
    fn name(&self) -> &'static str {
        "Project64 / mupen64plus"
    }
    fn canon(&self) -> &'static str {
        "n64"
    }
    fn decode(&self, files: &Files) -> Result<Files> {
        let mut out = Files::new();
        for (path, data) in files {
            let (part, value) = match ending(path).as_str() {
                "eep" => ("eeprom", data.clone()),
                "sra" => ("sram", swap32(data)),
                "fla" => ("flash", swap32(data)),
                "mpk" => ("mpk1", data.clone()),
                _ => continue,
            };
            if !blank(&value) {
                out.insert(part.to_string(), value);
            }
        }
        if out.is_empty() {
            bail!(crate::tr!("没有 .eep / .sra / .fla / .mpk 存档", "No .eep / .sra / .fla / .mpk save"));
        }
        Ok(out)
    }
    fn encode(&self, canon: &Files, file: Option<&str>) -> Result<Encoded> {
        let stem = emulator_stem(file)?;
        let mut out = Encoded { files: Files::new(), dropped: self.leaves_out(canon) };
        for (part, data) in canon {
            let (ext, value) = match part.as_str() {
                "eeprom" => ("eep", data.clone()),
                "sram" => ("sra", swap32(data)),
                "flash" => ("fla", swap32(data)),
                "mpk1" => ("mpk", data.clone()),
                _ => continue,
            };
            out.files.insert(format!("{stem}.{ext}"), value);
        }
        Ok(out)
    }
    fn leaves_out(&self, canon: &Files) -> Vec<String> {
        canon.keys().filter(|k| !matches!(k.as_str(), "eeprom" | "sram" | "flash" | "mpk1")).cloned().collect()
    }
    fn skips(&self, path: &str) -> bool {
        !matches!(ending(path).as_str(), "eep" | "sra" | "fla" | "mpk")
    }
    fn needs_file(&self) -> bool {
        true
    }
}

/// RetroArch's N64 `.srm`: every part at its fixed place.
pub struct RetroArch;

impl Codec for RetroArch {
    fn id(&self) -> &'static str {
        "n64-retroarch"
    }
    fn name(&self) -> &'static str {
        "RetroArch"
    }
    fn canon(&self) -> &'static str {
        "n64"
    }
    fn decode(&self, files: &Files) -> Result<Files> {
        let mut all = files.iter().filter(|(p, _)| !self.skips(p));
        let (Some((path, data)), None) = (all.next(), all.next()) else {
            bail!(crate::tr!("RetroArch 的 N64 存档是一个 .srm 文件", "A RetroArch N64 save is one .srm file"));
        };
        if data.len() != SRM_SIZE {
            bail!(crate::tr!("{} 不是 RetroArch 的 N64 存档（大小不对）", "{} isn't a RetroArch N64 save (wrong size)", path));
        }
        let mut out = Files::new();
        let mut put = |part: String, value: Vec<u8>| {
            if !blank(&value) {
                out.insert(part, value);
            }
        };
        put("eeprom".into(), data[SRM_EEPROM..SRM_EEPROM + EEP16K].to_vec());
        for i in 0..4 {
            put(format!("mpk{}", i + 1), data[SRM_MPK + i * MPK..SRM_MPK + (i + 1) * MPK].to_vec());
        }
        put("sram".into(), swap32(&data[SRM_SRAM..SRM_SRAM + SRAM]));
        put("flash".into(), swap32(&data[SRM_FLASH..SRM_FLASH + FLASH]));
        Ok(out)
    }
    fn encode(&self, canon: &Files, file: Option<&str>) -> Result<Encoded> {
        let name = stem_of(file)?;
        // Erased memory where nothing is saved: EEPROM and FlashRAM read as
        // 0xFF, SRAM and Paks as 0x00.
        let mut out = vec![0u8; SRM_SIZE];
        out[SRM_EEPROM..SRM_EEPROM + EEP16K].fill(0xFF);
        out[SRM_FLASH..].fill(0xFF);
        let mut place = |at: usize, max: usize, data: &[u8]| out[at..at + data.len().min(max)].copy_from_slice(&data[..data.len().min(max)]);
        for (part, data) in canon {
            match part.as_str() {
                "eeprom" => place(SRM_EEPROM, EEP16K, data),
                "sram" => place(SRM_SRAM, SRAM, &swap32(data)),
                "flash" => place(SRM_FLASH, FLASH, &swap32(data)),
                p => {
                    if let Some(n) = pak(p) {
                        place(SRM_MPK + (n - 1) * MPK, MPK, data);
                    }
                }
            }
        }
        let file = if name.to_lowercase().ends_with(".srm") { name.to_string() } else { format!("{name}.srm") };
        Ok(Encoded { files: Files::from([(file, out)]), dropped: self.leaves_out(canon) })
    }
    fn leaves_out(&self, canon: &Files) -> Vec<String> {
        canon.keys().filter(|k| !matches!(k.as_str(), "eeprom" | "sram" | "flash") && pak(k).is_none()).cloned().collect()
    }
    fn skips(&self, path: &str) -> bool {
        ending(path) != "srm"
    }
    fn needs_file(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::convert::convert;

    /// A save memory with something in every word.
    fn memory(len: usize, seed: u8) -> Vec<u8> {
        (0..len).map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed)).collect()
    }

    #[test]
    fn the_emulators_reverse_sram_and_flash_words_only() {
        assert_eq!(swap32(&[1, 2, 3, 4, 5, 6, 7, 8]), vec![4, 3, 2, 1, 8, 7, 6, 5]);
        let flash = memory(FLASH, 7);
        // N64Recomp's flash, as Project64 keeps it, and back.
        let bin = Files::from([("mm.n64.us.1.0.bin".to_string(), flash.clone())]);
        let pj = convert(&bin, "n64-recomp", "n64-emulator", Some("ZELDA MAJORA'S MASK")).unwrap();
        assert_eq!(pj.files.keys().collect::<Vec<_>>(), ["ZELDA MAJORA'S MASK.fla"]);
        assert_eq!(pj.files["ZELDA MAJORA'S MASK.fla"], swap32(&flash), "word-reversed");
        let back = convert(&pj.files, "n64-emulator", "n64-recomp", Some("mm.n64.us.1.0.bin")).unwrap();
        assert_eq!(back.files["mm.n64.us.1.0.bin"], flash);
        // EEPROM stays as it is.
        let eep = memory(EEP4K, 3);
        let pj = convert(&Files::from([("x.bin".to_string(), eep.clone())]), "n64-recomp", "n64-emulator", Some("STARFOX64")).unwrap();
        assert_eq!(pj.files["STARFOX64.eep"], eep);
        // Named by the target's own file: its ending goes.
        let pj = convert(&Files::from([("x.bin".to_string(), eep.clone())]), "n64-recomp", "n64-emulator", Some("STARFOX64.EEP")).unwrap();
        assert!(pj.files.contains_key("STARFOX64.eep"));
    }

    #[test]
    fn retroarch_keeps_every_part_at_its_place() {
        let (eep, sram, pak) = (memory(EEP16K, 1), memory(SRAM, 2), memory(MPK, 3));
        let canon = Files::from([("eeprom".to_string(), eep.clone()), ("sram".to_string(), sram.clone()), ("mpk2".to_string(), pak.clone())]);
        let srm = RetroArch.encode(&canon, Some("Game (USA)")).unwrap();
        let data = &srm.files["Game (USA).srm"];
        assert_eq!(data.len(), SRM_SIZE);
        assert_eq!(&data[..EEP16K], &eep[..]);
        assert_eq!(&data[SRM_MPK + MPK..SRM_MPK + 2 * MPK], &pak[..]);
        assert_eq!(data[SRM_SRAM..SRM_SRAM + SRAM], swap32(&sram)[..]);
        assert!(data[SRM_FLASH..].iter().all(|&b| b == 0xFF), "erased flash");
        // Read back: the empty places stay out.
        assert_eq!(RetroArch.decode(&srm.files).unwrap(), canon);
        // RetroArch to N64Recomp: the game's memory only, the Pak stays behind.
        let bin = convert(&srm.files, "n64-retroarch", "n64-recomp", Some("game.bin")).unwrap();
        assert_eq!((bin.files["game.bin"].clone(), bin.dropped), (sram, vec!["eeprom".to_string(), "mpk2".to_string()]));
    }

    #[test]
    fn sizes_and_files_that_are_not_saves() {
        assert!(Recomp.decode(&Files::from([("a.bin".to_string(), vec![0; 100])])).is_err(), "not an N64 save size");
        assert!(Recomp.decode(&Files::new()).is_err());
        assert!(RetroArch.decode(&Files::from([("a.srm".to_string(), vec![0; 10])])).is_err());
        assert!(Emulator.decode(&Files::from([("a.txt".to_string(), vec![1; 8])])).is_err(), "no save file");
        assert!(Emulator.decode(&Files::from([("a.sra".to_string(), vec![0xFF; SRAM])])).is_err(), "erased");
        assert!(Recomp.encode(&Files::new(), Some("x.bin")).is_err(), "nothing to write");
    }
}
