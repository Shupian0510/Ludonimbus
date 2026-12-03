//! Manifests and summaries of game backup versions (formats 2 and 3).
//!
//! A version is two files: `<id>.manifest` (zstd-compressed JSON listing
//! every component with its files and chunks) and `<id>.json` (a small
//! summary, written last as the commit marker, holding the manifest's
//! BLAKE3 hash).
//!
//! Format 3 adds files kept outside the chunks ([`External`]): one already
//! in the user's cloud, or one whose hash alone is kept, with perhaps a
//! small attachment that helps get it again. A version is written as
//! format 3 only when it has such files, so versions without them stay
//! readable by builds that know format 2 alone; those builds refuse a
//! format 3 version instead of restoring it wrongly.
//!
//! A component is one part of a game that is versioned and placed on its
//! own: the program (emulator, recompilation), the game's files (ROM, disc
//! image, updates), its settings and mods, firmware, or a whole folder.
//! File paths start with a base, e.g. `{program}/Cemu.exe`,
//! `{content}/Game.wua`, `{appdata}/Cemu/mlc01/…`; restoring maps the bases
//! to folders on this PC (see [`super::components::Bases`]).

use super::chunker::Params;
use anyhow::{anyhow, bail, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ts_rs::TS;

/// The newest format this build reads and writes.
pub const FORMAT: u32 = 3;
/// Versions without files kept outside the chunks are written in this one.
pub const PLAIN_FORMAT: u32 = 2;

/// One file, in stream order. Short field names keep manifests of games with
/// tens of thousands of files small.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    /// `{base}/relative/path`, `/`-separated.
    pub p: String,
    /// Size in bytes.
    pub s: u64,
    /// BLAKE3 of the content.
    pub h: String,
    /// Modification time, Unix seconds.
    pub m: i64,
    /// Nanoseconds of the modification time.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub n: u32,
    /// Kept outside the chunks (format 3): not part of the stream.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<External>,
}

impl FileEntry {
    /// Its bytes in the component's stream: none for a file kept outside.
    pub fn stream_size(&self) -> u64 {
        if self.x.is_some() {
            0
        } else {
            self.s
        }
    }
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// Where a file that is not in the chunks comes from when restoring. Its
/// hash and size are in the [`FileEntry`] all the same: whatever restores
/// it is checked against them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct External {
    /// Its place in the user's cloud, outside Ludonimbus's folder, from the
    /// top of the drive (`/`-separated; of a file in Google Drive, its id and
    /// its name); none when only its hash is kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cloud: Option<String>,
    /// A small file the user added that helps get it again, opened with the
    /// system's program when restoring.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachment: Option<Attachment>,
    /// A few pieces of its content, to tell a copy by.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pieces: Vec<Piece>,
}

/// A piece of a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Piece {
    /// Where it starts in the file.
    #[serde(rename = "o")]
    pub from: u64,
    #[serde(rename = "s")]
    pub len: u64,
    /// BLAKE3 of it.
    #[serde(rename = "h")]
    pub hash: String,
}

/// An attachment, stored like a chunk (`gamebackup/chunks/<id>`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "BackupAttachment")]
pub struct Attachment {
    /// BLAKE3 of its content: the chunk's name.
    pub id: String,
    /// Its file name, as the user had it.
    pub name: String,
    pub size: u64,
}

/// One chunk of a component's stream, in order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChunkRef {
    /// BLAKE3 of the raw content = object name.
    pub h: String,
    /// Raw size.
    pub s: u64,
    /// Stored (object) size.
    pub z: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, PartialOrd, Ord, Hash, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "PartKind")]
pub enum Kind {
    /// Emulator, recompilation, port.
    Program,
    /// ROM, disc image, game folder, updates, DLC.
    Content,
    /// The game's settings and mods.
    Config,
    /// Keys, firmware, BIOS.
    Firmware,
    /// A whole folder (PC games, and games whose parts aren't known).
    Folder,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Component {
    pub kind: Kind,
    /// "Cemu", "Zelda 64: Recompiled", or the game's name.
    pub name: String,
    #[serde(default)]
    pub version: Option<String>,
    /// Folders the `{program}`, `{content}` and `{extraN}` bases stood for
    /// when backing up.
    #[serde(default)]
    pub bases: BTreeMap<String, String>,
    /// Program: its exe (`{program}/…`).
    #[serde(default)]
    pub exe: Option<String>,
    /// Content: the file or folder the launch options name.
    #[serde(default)]
    pub source: Option<String>,
    /// Program: the launcher that builds the game from its files on each PC
    /// (what it builds is not backed up).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<String>,
    pub files: Vec<FileEntry>,
    /// Folders no file creates (empty, or only excluded content).
    #[serde(default)]
    pub dirs: Vec<String>,
    pub chunks: Vec<ChunkRef>,
    pub total_size: u64,
}

impl Component {
    /// Offset of every file in the stream (same order as `files`); a file
    /// kept outside the chunks takes no room there.
    pub fn file_offsets(&self) -> Vec<u64> {
        let mut out = Vec::with_capacity(self.files.len());
        let mut at = 0;
        for f in &self.files {
            out.push(at);
            at += f.stream_size();
        }
        out
    }

    /// Files kept outside the chunks.
    pub fn externals(&self) -> impl Iterator<Item = (usize, &FileEntry, &External)> {
        self.files.iter().enumerate().filter_map(|(i, f)| f.x.as_ref().map(|x| (i, f, x)))
    }

    pub fn summary(&self) -> ComponentSummary {
        ComponentSummary { kind: self.kind, name: self.name.clone(), version: self.version.clone(), total_size: self.total_size, file_count: self.files.len() }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub format: u32,
    pub id: String,
    pub game: String,
    pub name: String,
    pub created_at: DateTime<Utc>,
    pub device_id: String,
    pub device_name: String,
    pub app_version: String,
    /// The game's rule (`adapters/*.yaml`) when backing up.
    #[serde(default)]
    pub adapter: Option<String>,
    /// The game's launch options when backing up (rewritten after a restore
    /// when the game's files moved).
    #[serde(default)]
    pub args: String,
    pub chunking: Params,
    /// The user's own exclude patterns, reused by the next backup.
    #[serde(default)]
    pub user_exclude: Vec<String>,
    pub components: Vec<Component>,
    pub total_size: u64,
    /// Sum of the stored chunk sizes (shared chunks counted once).
    pub stored_size: u64,
    /// Bytes uploaded for this version.
    pub new_bytes: u64,
    #[serde(default)]
    pub comment: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "PartSummary")]
pub struct ComponentSummary {
    pub kind: Kind,
    pub name: String,
    #[serde(default)]
    pub version: Option<String>,
    pub total_size: u64,
    pub file_count: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "VersionSummary")]
pub struct Summary {
    pub format: u32,
    pub id: String,
    pub game: String,
    pub name: String,
    pub created_at: DateTime<Utc>,
    pub device_id: String,
    pub device_name: String,
    pub app_version: String,
    pub components: Vec<ComponentSummary>,
    pub total_size: u64,
    pub stored_size: u64,
    pub new_bytes: u64,
    pub file_count: usize,
    /// BLAKE3 of the `.manifest` file as stored.
    pub manifest_hash: String,
    pub manifest_size: u64,
    #[serde(default)]
    pub comment: String,
}

impl Manifest {
    pub fn component(&self, kind: Kind) -> Option<&Component> {
        self.components.iter().find(|c| c.kind == kind)
    }

    /// The stored `.manifest` bytes and the summary that commits them.
    pub fn encode(&self) -> Result<(Vec<u8>, Summary)> {
        let json = serde_json::to_vec(self)?;
        let bytes = zstd::bulk::compress(&json, 9)?;
        let summary = Summary {
            format: self.format,
            id: self.id.clone(),
            game: self.game.clone(),
            name: self.name.clone(),
            created_at: self.created_at,
            device_id: self.device_id.clone(),
            device_name: self.device_name.clone(),
            app_version: self.app_version.clone(),
            components: self.components.iter().map(Component::summary).collect(),
            total_size: self.total_size,
            stored_size: self.stored_size,
            new_bytes: self.new_bytes,
            file_count: self.components.iter().map(|c| c.files.len()).sum(),
            manifest_hash: blake3::hash(&bytes).to_hex().to_string(),
            manifest_size: bytes.len() as u64,
            comment: self.comment.clone(),
        };
        Ok((bytes, summary))
    }

    /// Read a `.manifest` checked against its summary.
    pub fn decode(bytes: &[u8], summary: &Summary) -> Result<Manifest> {
        if blake3::hash(bytes).to_hex().as_str() != summary.manifest_hash {
            bail!(crate::tr!("版本 {} 的清单已损坏（哈希不一致）", "The manifest of version {} is damaged (hash mismatch)", summary.id));
        }
        let json = zstd::stream::decode_all(bytes).map_err(|e| anyhow!(e))?;
        let v: serde_json::Value = serde_json::from_slice(&json)?;
        let format = v["format"].as_u64().unwrap_or(0) as u32;
        if format > FORMAT {
            bail!(crate::tr!(
                "版本 {} 是更新的 Ludonimbus 做的（格式 {format}），请先更新 Ludonimbus",
                "Version {} was made by a newer Ludonimbus (format {format}). Update Ludonimbus first",
                summary.id
            ));
        }
        if format < PLAIN_FORMAT {
            bail!(crate::tr!("版本 {} 是测试版做的旧格式，请删掉它重新备份", "Version {} uses an old test format. Delete it and back up again", summary.id));
        }
        Ok(serde_json::from_value(v)?)
    }

    /// The format a manifest with these components is written in: format 3
    /// only when a file is kept outside the chunks.
    pub fn format_for(components: &[Component]) -> u32 {
        if components.iter().any(|c| c.externals().next().is_some()) {
            FORMAT
        } else {
            PLAIN_FORMAT
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn sample() -> Manifest {
        Manifest {
            format: FORMAT,
            id: "01J0000000000000000000000A".into(),
            game: "g".into(),
            name: "Game".into(),
            created_at: Utc::now(),
            device_id: "d-1".into(),
            device_name: "PC".into(),
            app_version: "test".into(),
            adapter: Some("cemu".into()),
            args: "-g \"D:\\ROMs\\g.wua\"".into(),
            chunking: Params::default(),
            user_exclude: Vec::new(),
            components: vec![Component {
                kind: Kind::Content,
                name: "Game".into(),
                version: Some("v1".into()),
                bases: BTreeMap::from([("content".into(), "D:\\ROMs".into())]),
                exe: None,
                source: Some("{content}/g.wua".into()),
                build: None,
                files: vec![
                    FileEntry { p: "{content}/a".into(), s: 3, h: "x".into(), m: 1, n: 0, x: None },
                    FileEntry { p: "{content}/b/c".into(), s: 5, h: "y".into(), m: 2, n: 7, x: None },
                ],
                dirs: vec!["{content}/empty".into()],
                chunks: vec![ChunkRef { h: "z".into(), s: 8, z: 14 }],
                total_size: 8,
            }],
            total_size: 8,
            stored_size: 14,
            new_bytes: 14,
            comment: String::new(),
        }
    }

    #[test]
    fn round_trip_and_damage() {
        let m = sample();
        let (bytes, summary) = m.encode().unwrap();
        assert_eq!(summary.file_count, 2);
        assert_eq!(summary.components[0].kind, Kind::Content);
        let back = Manifest::decode(&bytes, &summary).unwrap();
        assert_eq!(back.components[0].files, m.components[0].files);
        assert_eq!(back.components[0].file_offsets(), vec![0, 3]);
        let mut bad = bytes.clone();
        bad[0] ^= 1;
        assert!(Manifest::decode(&bad, &summary).is_err());
    }

    #[test]
    fn files_kept_outside_take_no_room_in_the_stream_and_need_format_3() {
        let mut m = sample();
        assert_eq!(Manifest::format_for(&m.components), PLAIN_FORMAT);
        let c = &mut m.components[0];
        c.files.insert(1, FileEntry { p: "{content}/big.iso".into(), s: 1 << 30, h: "w".into(), m: 3, n: 0, x: Some(External::default()) });
        assert_eq!(c.file_offsets(), vec![0, 3, 3], "the file after it starts where it would without it");
        assert_eq!(c.externals().map(|(i, ..)| i).collect::<Vec<_>>(), vec![1]);
        assert_eq!(Manifest::format_for(&m.components), FORMAT);
        // Written and read back with what it says.
        m.format = FORMAT;
        let (bytes, summary) = m.encode().unwrap();
        let back = Manifest::decode(&bytes, &summary).unwrap();
        assert_eq!(back.components[0].files[1].x, Some(External::default()));
        // A plain file doesn't write the field at all (format 2 builds read it).
        assert!(!serde_json::to_string(&back.components[0].files[0]).unwrap().contains("\"x\":"));
    }
}
