//! Games in folders: which folders of one the user picked hold a game, what
//! starts it, and what it may be called.
//!
//! The folder picked may be the game's own (its program beside the rest, or
//! down in `bin/x64` or Unreal's `Binaries/Win64`), or one with many games
//! in it, a level or two down. Its name is often not the game's: a version
//! at the end, dots for spaces, another language. [`names`] lists what else
//! names it: GOG's and Unity's notes, the program's own product name.

use crate::discover::{is_junk_dir, is_junk_exe, is_own_program, match_key};
use crate::savefind::hints;
use crate::stores;
use crate::util;
use std::path::{Path, PathBuf};

/// Levels of folders looked through for games below the one picked.
const LEVELS: usize = 2;
/// Folders looked at in one scan, at most.
const MAX_DIRS: usize = 5000;

/// Folders inside a game that hold its program: the game is the folder above.
const INNER: [&str; 24] = [
    "bin", "bin32", "bin64", "binaries", "win", "win32", "win64", "wingdk", "x64", "x86", "game", "client", "system", "release", "program", "app", "exe",
    "build", "dist", "publish", "linux", "linux64", "x86_64", "shipping",
];

/// Folder names that say nothing about the game in them.
const NAMELESS: [&str; 10] = ["files", "gamefiles", "data", "content", "main", "pc", "windows", "new folder", "新建文件夹", "游戏"];

/// Folders never holding games: the system's, Steam's Proton prefixes and
/// shader caches, what an uninstaller leaves.
const SKIP: [&str; 12] =
    ["$recycle.bin", "system volume information", "compatdata", "shadercache", "lost+found", "node_modules", "proc", "sys", "dev", "run", "etc", "boot"];

fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn inner(p: &Path) -> bool {
    INNER.contains(&name_of(p).to_lowercase().as_str())
}

fn nameless(p: &Path) -> bool {
    NAMELESS.contains(&name_of(p).to_lowercase().as_str()) || inner(p) || match_key(&name_of(p)).is_empty()
}

/// A Windows program.
pub fn is_exe(p: &Path) -> bool {
    p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe"))
}

/// A game's own Linux program (Linux only): `Game.x86_64`, GOG's
/// `start.sh`, or a file without an extension that is one.
fn is_native(p: &Path) -> bool {
    if !cfg!(target_os = "linux") {
        return false;
    }
    let name = util::file_name_lower(p);
    match p.extension() {
        Some(x) => x == "x86_64" || x == "x86" || name == "start.sh",
        None => !name.starts_with('.') && !name.starts_with("lib") && is_elf(p),
    }
}

fn is_elf(p: &Path) -> bool {
    use std::io::Read;
    let mut b = [0u8; 4];
    std::fs::File::open(p).and_then(|mut f| f.read_exact(&mut b)).is_ok() && &b == b"\x7fELF"
}

/// A file that may start a game (not an uninstaller, a crash reporter or
/// Ludonimbus itself): a Windows program, on Linux a native one too.
pub fn is_program(p: &Path) -> bool {
    (is_exe(p) || is_native(p)) && p.is_file() && !is_junk_exe(p) && !is_own_program(p)
}

fn subdirs(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let n = name_of(p).to_lowercase();
            !n.starts_with('.') && !SKIP.contains(&n.as_str()) && !is_junk_dir(&n) && p.is_dir() && !(n == "windows" && p.join("System32").is_dir())
        })
        .collect();
    out.sort();
    out
}

fn program_in(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|rd| rd.flatten().any(|e| is_program(&e.path())))
}

/// A game's own folder: its program is in it or in one of the folders games
/// keep it in, or a store's or engine's mark says so.
fn is_game(dir: &Path) -> bool {
    program_in(dir)
        || subdirs(dir).iter().filter(|s| inner(s)).any(|s| program_in(s) || subdirs(s).iter().any(|x| inner(x) && program_in(x)))
        || dir.join("steam_appid.txt").is_file()
        || stores::gog_info(dir).is_some()
        || !hints::unreal_projects(&[dir.to_path_buf()], None).is_empty()
}

/// The folders of games in `dir`: itself when it is one, else those below it.
pub fn game_dirs(dir: &Path) -> Vec<PathBuf> {
    if is_game(dir) {
        return vec![dir.to_path_buf()];
    }
    let mut out = Vec::new();
    let mut left = MAX_DIRS;
    below(dir, LEVELS, &mut left, &mut out);
    out
}

fn below(dir: &Path, levels: usize, left: &mut usize, out: &mut Vec<PathBuf>) {
    for s in subdirs(dir) {
        if *left == 0 {
            return;
        }
        *left -= 1;
        if is_game(&s) {
            out.push(s);
            continue;
        }
        if levels == 0 {
            // Deeper down there is at most one game more.
            if crate::discover::pick_exe(&s).is_some() {
                out.push(s);
            }
            continue;
        }
        let mut found = Vec::new();
        below(&s, levels - 1, left, &mut found);
        // Several programs in one game's folders, one named like it: the game.
        let own = match_key(&name_of(&s));
        let named = |d: &PathBuf| crate::discover::pick_exe(d).and_then(|e| e.file_stem().map(|n| match_key(&n.to_string_lossy()) == own)).unwrap_or(false);
        if found.len() > 1 && !own.is_empty() && found.iter().any(named) {
            out.push(s);
        } else {
            out.extend(found);
        }
    }
}

/// The folder of the game `exe` starts: the closest one above it that isn't
/// one games keep their program in.
pub fn game_dir_of(exe: &Path) -> PathBuf {
    let parent = exe.parent().unwrap_or(exe);
    parent.ancestors().find(|a| !inner(a) && a.parent().is_some()).unwrap_or(parent).to_path_buf()
}

/// What to call the game in `dir`: the folder's name, or the closest one
/// above it that says something.
pub fn folder_name(dir: &Path) -> String {
    let named = dir.ancestors().take(3).find(|a| !nameless(a) && a.parent().is_some());
    name_of(named.unwrap_or(dir))
}

/// A folder's name without what isn't the game's: what is in brackets, a
/// version or build at the end, dots and underscores for spaces.
pub fn clean_name(folder: &str) -> String {
    let mut plain = String::new();
    let mut depth = 0usize;
    for c in folder.chars() {
        match c {
            '[' | '(' | '【' | '（' => depth += 1,
            ']' | ')' | '】' | '）' => depth = depth.saturating_sub(1),
            c if depth == 0 => plain.push(c),
            _ => {}
        }
    }
    let spaced = plain.replace('_', " ");
    // "Hollow.Knight.v1.5": dots for spaces.
    let words: Vec<&str> =
        if spaced.trim().contains(' ') { spaced.split_whitespace().collect() } else { spaced.split(['.', ' ']).filter(|w| !w.is_empty()).collect() };
    let version = |w: &str| {
        let digits = w.trim_start_matches(['v', 'V']);
        let v = digits.len() < w.len();
        let number = digits.chars().next().is_some_and(|c| c.is_ascii_digit()) && digits.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
        number && (v || digits.contains('.'))
    };
    let end = words.iter().enumerate().skip(1).find(|(_, w)| version(w) || w.eq_ignore_ascii_case("build")).map_or(words.len(), |(i, _)| i);
    words[..end].join(" ").trim_matches([' ', '-', '_']).trim().to_string()
}

/// A program's name without what says how it was built
/// (`Game-Win64-Shipping`, `Game_x64`).
fn clean_stem(exe: &Path) -> String {
    let stem = exe.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut s = stem.as_str();
    loop {
        let lower = s.to_lowercase();
        let cut = [
            "-shipping",
            "-win64",
            "-win32",
            "-wingdk",
            "_win64",
            "_win32",
            "-windows",
            "_windows",
            "_x64",
            "-x64",
            "_x86",
            "_dx11",
            "_dx12",
            "_vk",
            "_launcher",
        ]
        .iter()
        .find(|x| lower.ends_with(**x) && lower.len() > x.len());
        let Some(x) = cut else { break };
        s = &s[..s.len() - x.len()];
    }
    s.to_string()
}

/// Names the game in `dir` (started by `exe`) may have, the surest first,
/// for looking it up in Ludusavi's database.
pub fn names(dir: &Path, exe: &Path) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |s: String, least: usize| {
        let s = s.replace(['™', '®', '©'], "").trim().to_string();
        let k = match_key(&s);
        let long = if k.is_ascii() { k.len() >= least } else { k.chars().count() >= 2 };
        if long && !out.iter().any(|o| match_key(o) == k) {
            out.push(s);
        }
    };
    if let Some((_, name, _)) = stores::gog_info(dir) {
        push(name, 2);
    }
    let folder = folder_name(dir);
    push(folder.clone(), 2);
    push(clean_name(&folder), 2);
    // Unpacked into a folder of its own ("Hollow Knight v1.5/hk").
    if let Some(p) = dir.parent().filter(|p| p.parent().is_some() && !nameless(p) && subdirs(p).len() == 1) {
        push(name_of(p), 2);
        push(clean_name(&name_of(p)), 2);
    }
    if let Some((_, product)) = hints::unity_app_info(&[dir.to_path_buf()], Some(exe)) {
        push(product, 4);
    }
    if let Some(p) = product_name(exe).filter(|p| !is_engine(p)) {
        push(p, 4);
    }
    // A program's name is often short for the game's, or another's.
    push(clean_stem(exe), 8);
    out
}

/// Product names of engines and launchers, not games.
fn is_engine(product: &str) -> bool {
    let p = product.to_lowercase();
    [
        "unity",
        "unreal",
        "bootstrappackagedgame",
        "electron",
        "nw.js",
        "nwjs",
        "rpg maker",
        "rpg_rt",
        "gamemaker",
        "godot",
        "ren'py",
        "microsoft",
        "windows",
        "steam",
        "launcher",
        "setup",
        "chromium",
    ]
    .iter()
    .any(|e| p.starts_with(e))
}

/// The product a Windows program says it is (`ProductName` in its version
/// resource), read from the file itself: the same on every system.
pub fn product_name(exe: &Path) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    const MAX: u64 = 32 * 1024 * 1024;
    if !is_exe(exe) {
        return None;
    }
    let mut f = std::fs::File::open(exe).ok()?;
    let mut head = vec![0u8; 4096];
    let n = f.read(&mut head).ok()?;
    head.truncate(n);
    let u16_at = |o: usize| Some(u16::from_le_bytes(head.get(o..o + 2)?.try_into().ok()?));
    let u32_at = |o: usize| Some(u32::from_le_bytes(head.get(o..o + 4)?.try_into().ok()?));
    if head.get(..2)? != b"MZ" {
        return None;
    }
    let pe = u32_at(0x3c)? as usize;
    if head.get(pe..pe + 4)? != b"PE\0\0" {
        return None;
    }
    let sections = u16_at(pe + 6)? as usize;
    let table = pe + 24 + u16_at(pe + 20)? as usize;
    let rsrc = (0..sections).map(|i| table + i * 40).find(|o| head.get(*o..*o + 6).is_some_and(|n| n == b".rsrc\0"))?;
    let (size, offset) = (u32_at(rsrc + 16)? as u64, u32_at(rsrc + 20)? as u64);
    f.seek(SeekFrom::Start(offset)).ok()?;
    let mut data = Vec::new();
    f.take(size.min(MAX)).read_to_end(&mut data).ok()?;
    let key: Vec<u8> = "ProductName\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let at = data.windows(key.len()).position(|w| w == key)? + key.len();
    // Padding to the next value, then the name up to its NUL.
    let units = data[at..].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).skip_while(|u| *u == 0).take(200).take_while(|u| *u != 0);
    let name = String::from_utf16_lossy(&units.collect::<Vec<u16>>()).trim().to_string();
    (!name.is_empty() && !name.contains('\u{FFFD}')).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(p: &Path, bytes: &[u8]) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, bytes).unwrap();
    }

    fn rel(list: &[PathBuf], base: &Path) -> Vec<String> {
        list.iter().map(|p| p.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/")).collect()
    }

    #[test]
    fn the_folder_picked_is_the_game() {
        let tmp = tempfile::tempdir().unwrap();
        let at = |r: &str| tmp.path().join(r);
        // Its program beside the rest, in bin/x64, or an Unreal project's.
        mk(&at("Hades/Hades.exe"), b"x");
        mk(&at("Witcher/bin/x64/witcher3.exe"), b"x");
        mk(&at("Witcher/redist/vcredist_x64.exe"), b"x");
        mk(&at("Fancy/FancyGame/Binaries/Win64/FancyGame-Win64-Shipping.exe"), b"x");
        mk(&at("Fancy/FancyGame/Content/Paks/a.pak"), b"x");
        mk(&at("Fancy/Engine/Binaries/Win64/CrashReportClient.exe"), b"x");
        for g in ["Hades", "Witcher", "Fancy"] {
            assert_eq!(game_dirs(&at(g)), vec![at(g)], "{g}");
        }
        // From the folder they are all in.
        assert_eq!(rel(&game_dirs(tmp.path()), tmp.path()), ["Fancy", "Hades", "Witcher"]);
    }

    #[test]
    fn games_a_level_or_two_down() {
        let tmp = tempfile::tempdir().unwrap();
        let at = |r: &str| tmp.path().join(r);
        mk(&at("PC/Celeste/Celeste.exe"), b"x");
        mk(&at("PC/Hades/Hades.exe"), b"x");
        // Unpacked into a folder of its own.
        mk(&at("Hollow Knight v1.5/Hollow Knight/hollow_knight.exe"), b"x");
        // Never games: hidden folders, Proton's prefixes, uninstallers alone.
        mk(&at(".cache/tool/tool.exe"), b"x");
        mk(&at("steamapps/compatdata/1/pfx/drive_c/windows/notepad.exe"), b"x");
        mk(&at("Old/unins000.exe"), b"x");
        assert_eq!(rel(&game_dirs(tmp.path()), tmp.path()), ["Hollow Knight v1.5/Hollow Knight", "PC/Celeste", "PC/Hades"]);
    }

    #[test]
    fn native_linux_games() {
        let tmp = tempfile::tempdir().unwrap();
        mk(&tmp.path().join("Tiny Isle").join("TinyIsle.x86_64"), b"\x7fELF");
        mk(&tmp.path().join("Stone").join("stone"), b"\x7fELFxx");
        mk(&tmp.path().join("Notes").join("README"), b"text");
        let found = rel(&game_dirs(tmp.path()), tmp.path());
        if cfg!(target_os = "linux") {
            assert_eq!(found, ["Stone", "Tiny Isle"]);
        } else {
            assert!(found.is_empty());
        }
    }

    #[test]
    fn folder_names_and_what_they_mean() {
        assert_eq!(clean_name("Hollow Knight v1.5.78"), "Hollow Knight");
        assert_eq!(clean_name("Hollow.Knight.v1.5.78.11833"), "Hollow Knight");
        assert_eq!(clean_name("Portal.2"), "Portal 2");
        assert_eq!(clean_name("[PC] Hades (2020)"), "Hades");
        assert_eq!(clean_name("Stardew_Valley_1.6.8"), "Stardew Valley");
        assert_eq!(clean_name("Rain World Build 12345"), "Rain World");
        assert_eq!(clean_name("空洞骑士 1.5.78"), "空洞骑士");
        assert_eq!(clean_name("1080 Snowboarding"), "1080 Snowboarding");
        assert_eq!(folder_name(Path::new("/games/Hades/files")), "Hades");
        assert_eq!(folder_name(Path::new("/games/Hades")), "Hades");
        assert_eq!(game_dir_of(Path::new("/games/Witcher/bin/x64/witcher3.exe")), PathBuf::from("/games/Witcher"));
        assert_eq!(game_dir_of(Path::new("/games/Hades/Hades.exe")), PathBuf::from("/games/Hades"));
    }

    /// A program with a `.rsrc` section that holds the version resource's strings.
    fn exe_with_product(name: &str) -> Vec<u8> {
        let mut b = vec![0u8; 0x400];
        b[..2].copy_from_slice(b"MZ");
        b[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        b[0x80..0x84].copy_from_slice(b"PE\0\0");
        b[0x86..0x88].copy_from_slice(&1u16.to_le_bytes());
        b[0x94..0x96].copy_from_slice(&0xf0u16.to_le_bytes());
        let s = 0x80 + 24 + 0xf0;
        b[s..s + 6].copy_from_slice(b".rsrc\0");
        let mut data = vec![7u8; 64];
        data.extend("ProductName\0\0".encode_utf16().flat_map(u16::to_le_bytes));
        data.extend(format!("{name}\0").encode_utf16().flat_map(u16::to_le_bytes));
        b[s + 16..s + 20].copy_from_slice(&(data.len() as u32).to_le_bytes());
        b[s + 20..s + 24].copy_from_slice(&0x400u32.to_le_bytes());
        b.extend(data);
        b
    }

    #[test]
    fn other_names_of_a_game() {
        let tmp = tempfile::tempdir().unwrap();
        // A folder named in Chinese: the program's product name.
        let dir = tmp.path().join("超级银河");
        let exe = dir.join("game.exe");
        mk(&exe, &exe_with_product("Star Quest™"));
        assert_eq!(product_name(&exe).as_deref(), Some("Star Quest™"));
        let n = names(&dir, &exe);
        assert_eq!(n[0], "超级银河");
        assert!(n.contains(&"Star Quest".to_string()), "{n:?}");
        // An engine's name is no game's; a short program name says too little.
        let dir = tmp.path().join("Other Thing v2");
        let exe = dir.join("game.exe");
        mk(&exe, &exe_with_product("RPG Maker MV"));
        assert_eq!(names(&dir, &exe)[..2], ["Other Thing v2".to_string(), "Other Thing".to_string()]);
        assert!(!names(&dir, &exe).iter().any(|x| x.contains("Maker") || x == "game"));
        // A long one may be the game's.
        let exe = dir.join("SuperLongGame-Win64-Shipping.exe");
        mk(&exe, b"x");
        assert!(names(&dir, &exe).contains(&"SuperLongGame".to_string()));
        // Not a program at all.
        assert_eq!(product_name(&dir.join("SuperLongGame-Win64-Shipping.exe")), None);
    }
}
