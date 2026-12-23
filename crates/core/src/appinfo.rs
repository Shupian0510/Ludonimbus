//! What Steam knows about each app (`<Steam>/appcache/appinfo.vdf`), of
//! which Ludonimbus reads one part: the app's Steam Cloud settings (`ufs`).
//!
//! The developer sets these in Steamworks, and Steam keeps them on every
//! device for the games of its accounts: whether the game has Steam Cloud,
//! and, for one set up with Auto-Cloud, the folders and files to sync. So
//! they name a game's saves before Steam ever synced it here (a game just
//! installed, one played with Steam Cloud off), for every edition of a game
//! under its own app id. [`crate::autocloud`] says where those folders are.
//!
//! The file is binary: a header, one block per app (its length in front, so
//! the others are skipped over), and since 2024 the names of all keys once
//! at the end. Read only. Any doubt about it reads as "nothing known", never
//! as "none": that the file can't be read says nothing of a game ([`Silent`]).

use crate::vdf::{self, Value};
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

/// The formats read, by the number the file starts with: the length of what
/// is before an app's own data in its block.
const FORMATS: [(u32, usize); 3] = [(0x0756_4427, 40), (0x0756_4428, 60), (0x0756_4429, 60)];
/// From this format on, the names of the keys are at the end of the file.
const KEYS_APART: u32 = 0x0756_4429;
/// The largest block of one app that is read (they are a few KB to a few
/// hundred).
const LARGEST: u32 = 64 << 20;

/// The Steam Cloud settings of a game.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Cloud {
    /// The bytes and files an account may keep; 0: the game has no Steam
    /// Cloud.
    pub quota: u64,
    pub max_files: u64,
    /// Auto-Cloud: the files Steam syncs. None for a game that stores its
    /// files through Steam itself.
    pub saves: Vec<SaveFiles>,
    /// Auto-Cloud's folders that are others on some systems.
    pub overrides: Vec<Override>,
}

impl Cloud {
    /// Steam Cloud keeps the game's files (its developer gave it room).
    pub fn has_room(&self) -> bool {
        self.quota > 0 && self.max_files > 0
    }
}

/// A folder of Auto-Cloud's, and which files in it are synced.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SaveFiles {
    /// The folder `path` is below, by Steamworks' name (`WinSavedGames`).
    pub root: String,
    pub path: String,
    /// `*` and `?` as in file names.
    pub pattern: String,
    /// Those in the folders below, too.
    pub recursive: bool,
    /// The systems it is for (`Windows`, `Linux`, `MacOS`); all, if none.
    pub platforms: Vec<String>,
}

/// On the system `os`, what is below `root` is below `instead` (an
/// override of a root, as Steamworks calls it).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Override {
    pub root: String,
    pub os: String,
    pub instead: String,
    /// A folder the path is in there.
    pub add_path: String,
    /// What to replace in the path, and with what.
    pub replace: Vec<(String, String)>,
}

/// Why the file says nothing about an app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Silent {
    /// There is no such file, it doesn't know the app, or it is of a format
    /// not known here.
    Unsaid,
    /// It is there, but can't be read just now: another program has it open,
    /// or Steam is writing it.
    Unread,
}

/// Why the file, or an app's block in it, couldn't be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fail {
    /// Of a format not known here.
    Format,
    /// Not as Steam leaves it: cut off, or not what its header says.
    Broken,
    /// It couldn't be opened or read.
    Io,
}

impl From<std::io::Error> for Fail {
    fn from(e: std::io::Error) -> Fail {
        match e.kind() {
            std::io::ErrorKind::UnexpectedEof => Fail::Broken,
            _ => Fail::Io,
        }
    }
}

impl From<Fail> for Silent {
    fn from(f: Fail) -> Silent {
        match f {
            Fail::Format => Silent::Unsaid,
            Fail::Broken | Fail::Io => Silent::Unread,
        }
    }
}

/// The Steam Cloud settings of the app `appid`, as the Steam in `root`
/// knows them. `None` when it has none, or that isn't known ([`said`]).
pub fn cloud(root: &Path, appid: u32) -> Option<Cloud> {
    said(root, appid).ok().flatten()
}

/// [`cloud`]: `Ok(None)` only when Steam knows the app, and that it has none.
pub fn said(root: &Path, appid: u32) -> Result<Option<Cloud>, Silent> {
    let index = index(&root.join("appcache").join("appinfo.vdf"))?;
    match index.app(appid)? {
        Some(app) => Ok(cloud_of(&app)),
        None => Err(Silent::Unsaid),
    }
}

fn cloud_of(app: &Value) -> Option<Cloud> {
    let app = app.get("appinfo").unwrap_or(app);
    let ufs = app.get("ufs")?;
    let list = |v: &Value, key: &str| v.get(key).map(|l| l.entries().iter().map(|(_, e)| e.clone()).collect::<Vec<_>>()).unwrap_or_default();
    let saves = list(ufs, "savefiles")
        .iter()
        .map(|s| SaveFiles {
            root: text(s, "root"),
            path: text(s, "path"),
            pattern: text(s, "pattern"),
            recursive: number(s, "recursive") > 0,
            platforms: list(s, "platforms").iter().filter_map(Value::str_lossy).collect(),
        })
        .collect();
    let overrides = list(ufs, "rootoverrides")
        .iter()
        // Other comparisons are with versions of a system.
        .filter(|o| matches!(text(o, "oscompare").as_str(), "" | "="))
        .map(|o| Override {
            root: text(o, "root"),
            os: text(o, "os"),
            instead: text(o, "useinstead"),
            add_path: text(o, "addpath"),
            replace: list(o, "pathtransforms").iter().map(|t| (text(t, "find"), text(t, "replace"))).collect(),
        })
        .collect();
    Some(Cloud { quota: number(ufs, "quota"), max_files: number(ufs, "maxnumfiles"), saves, overrides })
}

fn text(v: &Value, key: &str) -> String {
    v.get_str(key)
}

/// A number, which Steam writes as one or as text.
fn number(v: &Value, key: &str) -> u64 {
    match v.get(key) {
        Some(Value::Int(i)) => (*i).try_into().unwrap_or(0),
        Some(Value::U64(u)) => *u,
        Some(Value::Str(s)) => String::from_utf8_lossy(s).trim().parse().unwrap_or(0),
        _ => 0,
    }
}

/// Where each app's block is in the file.
struct Index {
    file: PathBuf,
    /// Before an app's own data in its block.
    head: usize,
    keys: Option<Vec<Vec<u8>>>,
    /// Where an app's block starts, and its length (the app id and the
    /// length itself not counted).
    apps: HashMap<u32, (u64, u32)>,
}

impl Index {
    /// What the file says of an app; `None`: it doesn't know the app.
    fn app(&self, appid: u32) -> Result<Option<Value>, Fail> {
        let Some(&(at, len)) = self.apps.get(&appid) else { return Ok(None) };
        let mut f = File::open(&self.file)?;
        f.seek(SeekFrom::Start(at))?;
        // Steam may have written the file anew since: the block has to be
        // the same app's.
        if read_u32(&mut f)? != appid || read_u32(&mut f)? != len {
            return Err(Fail::Broken);
        }
        let mut data = vec![0; len as usize];
        f.read_exact(&mut data)?;
        let data = data.get(self.head..).ok_or(Fail::Broken)?;
        let app = match &self.keys {
            Some(keys) => vdf::parse_keyed(data, keys),
            None => vdf::parse(data),
        };
        app.map(Some).map_err(|_| Fail::Broken)
    }

    fn read(file: &Path) -> Result<Index, Fail> {
        let mut f = BufReader::new(File::open(file)?);
        let magic = read_u32(&mut f)?;
        let head = FORMATS.iter().find(|(m, _)| *m == magic).ok_or(Fail::Format)?.1;
        read_u32(&mut f)?;
        let mut pos: u64 = 8;
        let keys = match magic >= KEYS_APART {
            true => {
                let mut at = [0; 8];
                f.read_exact(&mut at)?;
                pos += 8;
                Some(read_keys(file, u64::from_le_bytes(at))?)
            }
            false => None,
        };
        let mut apps = HashMap::new();
        loop {
            let appid = read_u32(&mut f)?;
            if appid == 0 {
                break;
            }
            let len = read_u32(&mut f)?;
            if (len as usize) < head || len > LARGEST {
                return Err(Fail::Broken);
            }
            apps.insert(appid, (pos, len));
            f.seek_relative(len.into())?;
            pos += 8 + u64::from(len);
        }
        Ok(Index { file: file.to_path_buf(), head, keys, apps })
    }
}

/// The names of the keys, at `at` in the file.
fn read_keys(file: &Path, at: u64) -> Result<Vec<Vec<u8>>, Fail> {
    let mut f = File::open(file)?;
    f.seek(SeekFrom::Start(at))?;
    let n = read_u32(&mut f)? as usize;
    let mut data = Vec::new();
    f.take(LARGEST.into()).read_to_end(&mut data)?;
    let keys: Vec<Vec<u8>> = data.split(|b| *b == 0).take(n).map(<[u8]>::to_vec).collect();
    match keys.len() == n {
        true => Ok(keys),
        false => Err(Fail::Broken),
    }
}

fn read_u32(f: &mut impl Read) -> Result<u32, Fail> {
    let mut b = [0; 4];
    f.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}

/// The index of `file`, made again when the file changed, or when it
/// couldn't be read the last time.
fn index(file: &Path) -> Result<Arc<Index>, Silent> {
    type Seen = (PathBuf, (SystemTime, u64), Result<Arc<Index>, Fail>);
    static SEEN: Mutex<Option<Seen>> = Mutex::new(None);
    crate::moment::before(file);
    let stamp = std::fs::metadata(file).and_then(|m| Ok((m.modified()?, m.len()))).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => Silent::Unsaid,
        _ => Silent::Unread,
    })?;
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((f, s, index)) = seen.as_ref() {
        if f == file && *s == stamp {
            return Ok(index.clone()?);
        }
    }
    crate::moment::before(file);
    let made = Index::read(file).map(Arc::new);
    // What another program that has it open says nothing of the file itself.
    if !matches!(made, Err(Fail::Io)) {
        *seen = Some((file.to_path_buf(), stamp, made.clone()));
    }
    Ok(made?)
}

/// An `appinfo.vdf` with the apps `apps` (id, its data as text KeyValues),
/// in the format Steam writes since 2024. For tests.
#[doc(hidden)]
pub fn write_for_tests(apps: &[(u32, &str)]) -> Vec<u8> {
    fn put(t: &vdf::Text, keys: &mut Vec<Vec<u8>>, out: &mut Vec<u8>) {
        for (k, v) in t.entries() {
            let key = match keys.iter().position(|x| x == k.as_bytes()) {
                Some(i) => i,
                None => {
                    keys.push(k.as_bytes().to_vec());
                    keys.len() - 1
                }
            };
            out.push(if v.as_str().is_some() { 1 } else { 0 });
            out.extend((key as u32).to_le_bytes());
            match v.as_str() {
                Some(s) => {
                    out.extend(s.as_bytes());
                    out.push(0);
                }
                None => put(v, keys, out),
            }
        }
        out.push(8);
    }
    let mut keys = Vec::new();
    let mut blocks = Vec::new();
    for (appid, text) in apps {
        let mut data = vec![0; 60];
        put(&vdf::parse_text(text).expect("test data"), &mut keys, &mut data);
        blocks.extend(appid.to_le_bytes());
        blocks.extend((data.len() as u32).to_le_bytes());
        blocks.extend(data);
    }
    blocks.extend(0u32.to_le_bytes());
    let mut out = Vec::new();
    out.extend(KEYS_APART.to_le_bytes());
    out.extend(1u32.to_le_bytes());
    out.extend((16 + blocks.len() as u64).to_le_bytes());
    out.extend(blocks);
    out.extend((keys.len() as u32).to_le_bytes());
    for k in &keys {
        out.extend(k);
        out.push(0);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const SEN3: &str = r#""appinfo" { "appid" "1450080" "common" { "name" "The Legend of Heroes: Sen no Kiseki III" } "ufs" {
        "quota" "1073741824" "maxnumfiles" "1024"
        "savefiles" {
            "0" { "root" "WinSavedGames" "path" "Falcom/Sen_no_Kiseki_III" "pattern" "*.dat" }
            "1" { "root" "WinSavedGames" "path" "Falcom/Sen_no_Kiseki_III" "pattern" "*.bmp" "recursive" "1" "platforms" { "1" "Windows" } }
        }
        "rootoverrides" {
            "0" { "root" "WinSavedGames" "os" "Linux" "oscompare" "=" "useinstead" "LinuxHome" "addpath" "x" "pathtransforms" { "0" { "find" "a" "replace" "b" } } }
            "1" { "root" "WinSavedGames" "os" "WinXP" "oscompare" ">" "useinstead" "gameinstall" }
        }
    } }"#;
    const NONE: &str = r#""appinfo" { "appid" "2" "ufs" { "quota" "0" "maxnumfiles" "0" } }"#;
    const NO_UFS: &str = r#""appinfo" { "appid" "3" "common" { "name" "x" } }"#;

    fn steam(bytes: &[u8]) -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir_all(tmp.path().join("appcache")).unwrap();
        fs::write(tmp.path().join("appcache").join("appinfo.vdf"), bytes).unwrap();
        tmp
    }

    #[test]
    fn reads_a_games_cloud_settings() {
        let tmp = steam(&write_for_tests(&[(2, NONE), (3, NO_UFS), (1450080, SEN3)]));
        let c = cloud(tmp.path(), 1450080).unwrap();
        assert!(c.has_room());
        assert_eq!((c.quota, c.max_files, c.saves.len()), (1 << 30, 1024, 2));
        assert_eq!(
            c.saves[1],
            SaveFiles {
                root: "WinSavedGames".into(),
                path: "Falcom/Sen_no_Kiseki_III".into(),
                pattern: "*.bmp".into(),
                recursive: true,
                platforms: vec!["Windows".into()]
            }
        );
        assert!(!c.saves[0].recursive && c.saves[0].platforms.is_empty());
        // The comparison with a version of a system is left out.
        assert_eq!(c.overrides.len(), 1);
        assert_eq!((c.overrides[0].instead.as_str(), c.overrides[0].replace.clone()), ("LinuxHome", vec![("a".to_string(), "b".to_string())]));
        assert!(!cloud(tmp.path(), 2).unwrap().has_room());
        assert_eq!(cloud(tmp.path(), 3), None);
        assert_eq!(cloud(tmp.path(), 4), None);
    }

    #[test]
    fn the_older_formats_have_their_keys_in_place() {
        for (magic, head) in &FORMATS[..2] {
            let data = Value::Map(vec![(
                b"appinfo".to_vec(),
                Value::Map(vec![(b"ufs".to_vec(), Value::Map(vec![(b"quota".to_vec(), Value::Int(5)), (b"maxnumfiles".to_vec(), Value::Int(1))]))]),
            )]);
            let mut block = vec![0; *head];
            block.extend(vdf::write(&data));
            let mut out = magic.to_le_bytes().to_vec();
            out.extend(1u32.to_le_bytes());
            out.extend(7u32.to_le_bytes());
            out.extend((block.len() as u32).to_le_bytes());
            out.extend(block);
            out.extend(0u32.to_le_bytes());
            let tmp = steam(&out);
            assert_eq!(cloud(tmp.path(), 7), Some(Cloud { quota: 5, max_files: 1, ..Default::default() }));
        }
    }

    #[test]
    fn damaged_or_unknown_files_say_nothing() {
        let good = write_for_tests(&[(1450080, SEN3)]);
        // Cut off anywhere, or of a format not known: never a panic.
        for n in (0..good.len()).step_by(7) {
            let _ = cloud(steam(&good[..n]).path(), 1450080);
        }
        let mut other = good.clone();
        other[0] = 0x30;
        assert_eq!(cloud(steam(&other).path(), 1450080), None);
        // A block longer than the file.
        let mut long = good.clone();
        long[20..24].copy_from_slice(&0x00ff_ffffu32.to_le_bytes());
        assert_eq!(cloud(steam(&long).path(), 1450080), None);
        assert_eq!(cloud(tempfile::tempdir().unwrap().path(), 1450080), None);
        // Written anew by Steam: read again.
        let tmp = steam(&write_for_tests(&[(2, NONE)]));
        assert_eq!(cloud(tmp.path(), 1450080), None);
        fs::write(tmp.path().join("appcache").join("appinfo.vdf"), &good).unwrap();
        assert!(cloud(tmp.path(), 1450080).is_some());
    }

    /// That another program had it open says nothing of the file: the same one
    /// is read again.
    #[test]
    fn a_file_that_couldnt_be_opened_is_read_again() {
        let tmp = steam(&write_for_tests(&[(1450080, SEN3)]));
        let (file, aside) = (tmp.path().join("appcache").join("appinfo.vdf"), tmp.path().join("aside"));
        let mut looks = 0;
        let each = {
            let aside = aside.clone();
            move |file: &Path| {
                looks += 1;
                if looks == 2 {
                    fs::rename(file, &aside).unwrap();
                    fs::create_dir(file).unwrap();
                }
            }
        };
        assert_eq!(crate::moment::before_each(each, || said(tmp.path(), 1450080)), Err(Silent::Unread));
        fs::remove_dir(&file).unwrap();
        fs::rename(&aside, &file).unwrap();
        assert!(cloud(tmp.path(), 1450080).is_some());
    }
}
