//! The header of an Unreal Engine save file (GVAS: `USaveGame` written by
//! `UGameplayStatics::SaveGameToSlot`), as far as the save game class name:
//! what kind of save a file is, whatever the platform named it. Steam, Epic
//! and GOG versions keep one `<slot>.sav` per slot, the Xbox app version one
//! container per slot, often under another name (Denshattack!:
//! `DA_Main_RELEASE.sav` on Steam is the container `DA_MS7`); the class
//! (`/Game/…/Densha_SaveGame.Densha_SaveGame_C`) is the same on both
//! ([`crate::slots`]).
//!
//! The layout follows `FSaveGameHeader` of the engine; the full format
//! (properties) is read by the MIT `gvas` and `uesave` crates, which this
//! doesn't need.

/// What a GVAS header says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    /// `FSaveGameFileVersion`: 1 (no custom versions), 2, 3 (UE5).
    pub save_game_version: i32,
    pub ue4_version: i32,
    pub ue5_version: Option<i32>,
    /// Major, minor, patch.
    pub engine: (u16, u16, u16),
    pub changelist: u32,
    pub branch: String,
    /// The `USaveGame` subclass the file holds, e.g.
    /// `/Game/Blueprints/SaveGame/Densha_SaveGame.Densha_SaveGame_C`.
    pub class: String,
}

impl Header {
    /// The class without its package path: `Densha_SaveGame_C`.
    pub fn short_class(&self) -> &str {
        short(&self.class)
    }
}

/// The part of a class path after its last `.` or `/`.
pub fn short(class: &str) -> &str {
    class.rsplit(['.', '/']).next().unwrap_or(class)
}

pub const MAGIC: &[u8; 4] = b"GVAS";

struct Reader<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(n).filter(|&e| e <= self.b.len())?;
        let s = &self.b[self.pos..end];
        self.pos = end;
        Some(s)
    }
    fn i32(&mut self) -> Option<i32> {
        Some(i32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }
    /// An `FString`: its length with the terminating zero first, negative
    /// for UTF-16.
    fn fstring(&mut self) -> Option<String> {
        let n = self.i32()?;
        if n == 0 {
            return Some(String::new());
        }
        if n.unsigned_abs() > 64 * 1024 {
            return None;
        }
        let s = if n > 0 {
            let raw = self.take(n as usize)?;
            String::from_utf8_lossy(raw).into_owned()
        } else {
            let raw = self.take(n.unsigned_abs() as usize * 2)?;
            let units: Vec<u16> = raw.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
            String::from_utf16_lossy(&units)
        };
        Some(s.trim_end_matches('\0').to_string())
    }
}

/// The header of a GVAS file; `None` for anything else (a compressed or
/// encrypted save, another engine's).
pub fn header(b: &[u8]) -> Option<Header> {
    if b.get(..4)? != MAGIC {
        return None;
    }
    let mut r = Reader { b, pos: 4 };
    let save_game_version = r.i32()?;
    if !(1..=16).contains(&save_game_version) {
        return None;
    }
    let ue4_version = r.i32()?;
    let ue5_version = if save_game_version >= 3 { Some(r.i32()?) } else { None };
    let engine = (r.u16()?, r.u16()?, r.u16()?);
    let changelist = r.u32()?;
    let branch = r.fstring()?;
    if save_game_version >= 2 {
        let format = r.i32()?;
        let count = r.i32()?;
        if !(0..=4096).contains(&count) {
            return None;
        }
        for _ in 0..count {
            match format {
                // Enums: a tag and a version.
                1 => {
                    r.take(8)?;
                }
                // Guids: a GUID, a version and a name.
                2 => {
                    r.take(20)?;
                    r.fstring()?;
                }
                // Optimized: a GUID and a version.
                _ => {
                    r.take(20)?;
                }
            }
        }
    }
    let class = r.fstring()?;
    if class.is_empty() {
        return None;
    }
    Some(Header { save_game_version, ue4_version, ue5_version, engine, changelist, branch, class })
}

/// The save game class of a GVAS file.
pub fn class_of(b: &[u8]) -> Option<String> {
    header(b).map(|h| h.class)
}

/// A GVAS header as the engine writes it (version 3, UE 5.3, optimized
/// custom versions) followed by `body`: test fixtures.
#[doc(hidden)]
pub fn sample(class: &str, body: &[u8]) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    let fstring = |out: &mut Vec<u8>, s: &str| {
        out.extend(((s.len() + 1) as i32).to_le_bytes());
        out.extend(s.as_bytes());
        out.push(0);
    };
    out.extend(3i32.to_le_bytes());
    out.extend(522i32.to_le_bytes());
    out.extend(1009i32.to_le_bytes());
    for v in [5u16, 3, 2] {
        out.extend(v.to_le_bytes());
    }
    out.extend(29_314_046u32.to_le_bytes());
    fstring(&mut out, "++UE5+Release-5.3");
    out.extend(3i32.to_le_bytes());
    out.extend(2i32.to_le_bytes());
    for i in 0..2u8 {
        out.extend([i; 16]);
        out.extend(7i32.to_le_bytes());
    }
    fstring(&mut out, class);
    out.extend(body);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_class_of_a_ue5_save() {
        let b = sample("/Game/Blueprints/SaveGame/Densha_SaveGame.Densha_SaveGame_C", b"\x05\x00\x00\x00None\x00");
        let h = header(&b).unwrap();
        assert_eq!(h.save_game_version, 3);
        assert_eq!(h.ue5_version, Some(1009));
        assert_eq!(h.engine, (5, 3, 2));
        assert_eq!(h.branch, "++UE5+Release-5.3");
        assert_eq!(h.short_class(), "Densha_SaveGame_C");
        assert_eq!(short("Foo"), "Foo");
    }

    #[test]
    fn reads_older_headers() {
        // UE4 version 2 with GUID custom versions (each with a name), a UTF-16 class.
        let mut b = MAGIC.to_vec();
        b.extend(2i32.to_le_bytes());
        b.extend(517i32.to_le_bytes());
        for v in [4u16, 27, 2] {
            b.extend(v.to_le_bytes());
        }
        b.extend(0u32.to_le_bytes());
        b.extend(0i32.to_le_bytes());
        b.extend(2i32.to_le_bytes());
        b.extend(1i32.to_le_bytes());
        b.extend([9u8; 16]);
        b.extend(3i32.to_le_bytes());
        b.extend(4i32.to_le_bytes());
        b.extend(b"Dev\0");
        let class: Vec<u16> = "/Script/Game.MySave\0".encode_utf16().collect();
        b.extend((-(class.len() as i32)).to_le_bytes());
        for u in class {
            b.extend(u.to_le_bytes());
        }
        let h = header(&b).unwrap();
        assert_eq!((h.ue4_version, h.ue5_version, h.branch.as_str()), (517, None, ""));
        assert_eq!(h.class, "/Script/Game.MySave");
        assert_eq!(h.short_class(), "MySave");
    }

    #[test]
    fn anything_else_is_not_a_header() {
        assert_eq!(header(b"PlZ\x31compressed"), None);
        assert_eq!(header(b"GVAS"), None);
        let b = sample("/Game/X.X_C", b"");
        assert_eq!(header(&b[..b.len() - 3]), None);
        assert_eq!(class_of(&b).as_deref(), Some("/Game/X.X_C"));
    }
}
