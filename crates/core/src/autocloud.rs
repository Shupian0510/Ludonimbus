//! Where Steam Cloud keeps a game's files, as Steam itself wrote them down:
//! the files it synced on this device, and the folders its developer told
//! it to sync.
//!
//! Steam lists every file it syncs for a game in
//! `<Steam>/userdata/<account>/<appid>/remotecache.vdf`: its path below one
//! of the folders Steam Cloud knows, and that folder by number. A game that
//! stores its files through Steam keeps them in `<appid>/remote`; one set
//! up with Auto-Cloud keeps them where the game writes them: its own folder,
//! Documents, AppData, Saved Games… So these records name a Steam game's
//! save folders when no rule knows the game (or Ludusavi's database isn't on
//! this device), and when a rule knows another edition of it that saves
//! somewhere else.
//!
//! Steam's numbers for the folders, as its files on one PC show them
//! (2026-12-02, about 90 games): 0 Steam's own folder (`<appid>/remote`),
//! 1 the game's folder, 2 Documents, 3 `AppData\Local`, 4 `AppData\Roaming`,
//! 9 Saved Games, 12 `AppData\LocalLow`, 14 the Linux home folder. 15 and
//! 16 are `~/.local/share` and `~/.config` in Steamworks' list of Auto-Cloud
//! roots; the rest are macOS and Android folders, which have no place here.
//! A game may have Steam send one of these folders elsewhere on one system
//! (root overrides): only files found where their folder's number says are
//! taken at their word ([`placed`]).
//!
//! A game Steam never synced on this device (just installed, played with
//! Steam Cloud off) has no such records. What its developer set up in
//! Steamworks is on the device all the same ([`crate::appinfo`]), root
//! overrides included: [`declared`] says where those folders are here.

use crate::appinfo::Cloud;
use crate::savefind::hints::Places;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Steam's number for its own folder, `<appid>/remote`.
pub const STEAM_FOLDER: u32 = 0;
/// Steam's number for the game's folder.
const GAME_FOLDER: u32 = 1;
/// The user's folder on Windows. Steam has a number for it too, which none
/// of the files looked at has.
const WINDOWS_HOME: u32 = u32::MAX;

/// A file Steam Cloud keeps for a game: the folder it is below (Steam's
/// number) and its path there, `/`-separated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub root: u32,
    pub path: String,
}

/// The files Steam noted for the game whose folder in `userdata` is
/// `app_dir` (`userdata/<account>/<appid>`). None when Steam never synced
/// it on this device. A path that could lead out of its folder is left out.
pub fn records(app_dir: &Path) -> Vec<Record> {
    let Ok(text) = std::fs::read_to_string(app_dir.join("remotecache.vdf")) else { return Vec::new() };
    parse(&text)
}

/// [`records`] from the text of `remotecache.vdf`.
pub fn parse(text: &str) -> Vec<Record> {
    let Ok(doc) = crate::vdf::parse_text(text) else { return Vec::new() };
    // One block, named after the app id; its other entries ("ChangeNumber")
    // are plain values.
    let Some((_, app)) = doc.entries().first() else { return Vec::new() };
    app.entries()
        .iter()
        .filter_map(|(path, info)| {
            let root = info.get("root")?.as_str()?.trim().parse().ok()?;
            let path = path.replace('\\', "/");
            let safe = !path.contains(':') && path.split('/').all(|c| !c.is_empty() && c != "." && c != "..");
            safe.then_some(Record { root, path })
        })
        .collect()
}

/// The folder Steam's number `root` stands for, for a game whose user
/// folders are `places` (this device's, or those of the Wine prefix it runs
/// in) and whose folder is `install`. `None` for a folder of another system.
pub fn root_dir(root: u32, app_dir: &Path, places: &Places, install: Option<&Path>) -> Option<PathBuf> {
    match (root, places.linux) {
        (STEAM_FOLDER, _) => Some(app_dir.join("remote")),
        (GAME_FOLDER, _) => install.map(Path::to_path_buf),
        (2, false) => Some(places.documents.clone()),
        (3, false) => Some(places.local.clone()),
        (4, false) => Some(places.roaming.clone()),
        (9, false) => places.saved_games.clone(),
        (12, false) => places.locallow.clone(),
        (WINDOWS_HOME, false) => Some(places.home.clone()),
        (14, true) => Some(places.home.clone()),
        (15, true) => Some(places.local.clone()),
        (16, true) => Some(places.roaming.clone()),
        _ => None,
    }
}

/// The files Steam noted that are on this device where their folder's
/// number says, with where that is. Steam can send one of its folders
/// elsewhere on one system (root overrides, in its app info, which isn't
/// read here): Spiritfarer's files are noted in the game's folder (1) and
/// kept in `AppData\LocalLow` on Windows. A file that isn't where its
/// number says is left out, so such a folder is never taken for the saves'.
fn placed(app_dir: &Path, places: &Places, install: Option<&Path>) -> Vec<(Record, PathBuf)> {
    records(app_dir)
        .into_iter()
        .filter_map(|r| {
            let at = r.path.split('/').fold(root_dir(r.root, app_dir, places, install)?, |p, c| p.join(c));
            at.is_file().then_some((r, at))
        })
        .collect()
}

/// Where the files Steam noted are on this device (see [`placed`]), with
/// Steam's number for the folder each is in.
pub fn files(app_dir: &Path, places: &Places, install: Option<&Path>) -> Vec<(u32, PathBuf)> {
    placed(app_dir, places, install).into_iter().map(|(r, at)| (r.root, at)).collect()
}

/// A folder the game's files Steam Cloud keeps are in, and which of the
/// files below it are the game's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    /// Steam's number for the folder it is in.
    pub root: u32,
    pub dir: PathBuf,
    /// A wildcard for the game's files below `dir`, when it holds other
    /// things too: files of the types Steam syncs there (`**/*.{dat,sav}`),
    /// or files right in it by name. `None`: all of it.
    pub files: Option<String>,
}

/// The folders the game's files Steam Cloud keeps are in (see [`Folder`];
/// only files on this device count, see [`placed`]): for each of Steam's
/// folders, the deepest folder holding all of the game's files there. That
/// folder stops short of one named after the Steam account, so the saves of
/// every account on the device are in it. When the files spread over
/// several folders right below one of Steam's that holds other programs'
/// files too (Documents, AppData…), the deepest folder of each of those, and
/// files right in it by their names. Steam's own folder is the game's alone
/// and taken whole; elsewhere only files of the types Steam syncs there
/// (a game's logs are often beside its saves), unless one of them has no
/// type of its name.
pub fn folders(app_dir: &Path, places: &Places, install: Option<&Path>) -> Vec<Folder> {
    let account = app_dir.parent().and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut by_root: BTreeMap<u32, Vec<Vec<String>>> = BTreeMap::new();
    for (r, _) in placed(app_dir, places, install) {
        by_root.entry(r.root).or_default().push(r.path.split('/').map(str::to_string).collect());
    }
    let mut out = Vec::new();
    for (root, paths) in by_root {
        let Some(base) = root_dir(root, app_dir, places, install) else { continue };
        if root == STEAM_FOLDER {
            out.push(Folder { root, dir: base, files: None });
            continue;
        }
        let at = |names: &[String]| names.iter().fold(base.clone(), |p, c| p.join(c));
        let dirs: Vec<&[String]> = paths.iter().map(|p| &p[..p.len() - 1]).collect();
        let common = account_free(common_start(&dirs), &account);
        // Never a folder of Steam's itself (the game's folder included).
        if !common.is_empty() {
            out.push(Folder { root, dir: at(common), files: kinds(paths.iter().map(|p| p[p.len() - 1].as_str())) });
            continue;
        }
        let mut groups: BTreeMap<String, Vec<&Vec<String>>> = BTreeMap::new();
        for p in paths.iter().filter(|p| p.len() > 1) {
            groups.entry(p[0].to_lowercase()).or_default().push(p);
        }
        for g in groups.values() {
            let dirs: Vec<&[String]> = g.iter().map(|p| &p[..p.len() - 1]).collect();
            out.push(Folder { root, dir: at(account_free(common_start(&dirs), &account)), files: kinds(g.iter().map(|p| p[p.len() - 1].as_str())) });
        }
        let mut loose: Vec<String> = paths.iter().filter(|p| p.len() == 1).map(|p| escape(&p[0])).collect();
        loose.sort();
        loose.dedup();
        let files = match loose.len() {
            0 => None,
            1 => loose.pop(),
            _ => Some(format!("{{{}}}", loose.join(","))),
        };
        if let Some(files) = files {
            out.push(Folder { root, dir: base, files: Some(files) });
        }
    }
    out
}

/// Steam's number for a folder by its name in Steamworks.
fn root_number(name: &str) -> Option<u32> {
    const NAMES: [(&str, u32); 10] = [
        ("gameinstall", GAME_FOLDER),
        ("WinMyDocuments", 2),
        ("WinAppDataLocal", 3),
        ("WinAppDataRoaming", 4),
        ("WinSavedGames", 9),
        ("WinAppDataLocalLow", 12),
        ("WindowsHome", WINDOWS_HOME),
        ("LinuxHome", 14),
        ("LinuxXdgDataHome", 15),
        ("LinuxXdgConfigHome", 16),
    ];
    NAMES.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, number)| *number)
}

/// The folders a game's developer told Steam to sync (Auto-Cloud,
/// [`crate::appinfo`]), for the system the game runs on, whether or not they
/// are there yet. `account` is the Steam account's id. A folder named after
/// the account matches every account's, like [`folders`]. Left out: what
/// would take in a folder other programs use too (files right in
/// Documents, AppData… by a wildcard alone, or everything in the game's
/// folder), and what can't be read for certain.
///
/// With each folder a file it would hold, made up: to see whether other
/// rules name the same place.
pub fn declared(cloud: &Cloud, account: &str, places: &Places, install: Option<&Path>) -> Vec<(Folder, PathBuf)> {
    let os = if places.linux { "Linux" } else { "Windows" };
    // By folder and the wildcards that follow it: the files in it, and
    // those anywhere below.
    type Globs = std::collections::BTreeSet<String>;
    let mut groups: BTreeMap<(u32, PathBuf, String, bool), (Globs, PathBuf)> = BTreeMap::new();
    for s in &cloud.saves {
        if !s.platforms.is_empty() && !s.platforms.iter().any(|p| p.eq_ignore_ascii_case(os) || p.eq_ignore_ascii_case("all")) {
            continue;
        }
        let (root, path) = redirected(cloud, &s.root, &s.path, os);
        let Some(base) = root_number(&root).and_then(|n| Some((n, root_dir(n, Path::new(""), places, install)?))) else { continue };
        let (number, base) = base;
        let Some(names) = names_of(&path) else { continue };
        let Some(file) = name_glob(if s.pattern.trim().is_empty() { "*" } else { s.pattern.trim() }, account, false) else { continue };
        let Some(parts) = names.iter().enumerate().map(|(i, n)| name_glob(n, account, i == 0)).collect::<Option<Vec<_>>>() else { continue };
        let fixed = parts.iter().position(Glob::is_wild).unwrap_or(parts.len());
        let dir = parts[..fixed].iter().fold(base.clone(), |p, g| below(&p, &g.sample));
        let whole = file.glob.chars().all(|c| matches!(c, '*' | '.'));
        if fixed == 0 || places.never_offered(&dir) {
            let game = number == GAME_FOLDER && fixed == 0;
            let named = file.glob.split('.').next().unwrap_or_default().chars().any(char::is_alphanumeric);
            // Every file of a type in a folder other programs use too.
            if whole || fixed < parts.len() || !(game || named && !s.recursive) {
                continue;
            }
        }
        let wild: String = parts[fixed..].iter().map(|g| format!("{}/", g.glob)).collect();
        let sample = parts[fixed..].iter().fold(dir.clone(), |p, g| p.join(&g.sample)).join(&file.sample);
        let glob = if whole { "*".to_string() } else { file.glob };
        groups.entry((number, dir, wild, s.recursive)).or_insert_with(|| (Globs::new(), sample)).0.insert(glob);
    }
    groups
        .into_iter()
        .map(|((root, dir, wild, recursive), (globs, sample))| {
            let files = match globs.contains("*") {
                // A pattern takes in what is below the folders it names.
                true if wild.is_empty() => None,
                true => Some(format!("{wild}**")),
                false => Some(format!("{wild}{}{}", if recursive { "**/" } else { "" }, any_of(&globs))),
            };
            (Folder { root, dir, files }, sample)
        })
        .collect()
}

/// Where what is below `root`/`path` is on the system `os` (root
/// overrides).
fn redirected(cloud: &Cloud, root: &str, path: &str, os: &str) -> (String, String) {
    let Some(o) = cloud.overrides.iter().find(|o| o.root.eq_ignore_ascii_case(root) && o.os.eq_ignore_ascii_case(os)) else {
        return (root.to_string(), path.to_string());
    };
    let slashes = |s: &str| s.replace('\\', "/");
    let mut path = slashes(path);
    for (find, with) in &o.replace {
        let (find, with) = (slashes(find), slashes(with));
        path = match find.is_empty() {
            true => format!("{with}/{path}"),
            false => path.replace(&find, &with),
        };
    }
    if !o.add_path.is_empty() {
        path = format!("{}/{path}", slashes(&o.add_path));
    }
    (o.instead.clone(), path)
}

/// The names of a path. `None` when it could lead elsewhere.
fn names_of(path: &str) -> Option<Vec<String>> {
    let path = path.replace('\\', "/");
    let names: Vec<String> = path.split('/').map(str::trim).filter(|n| !n.is_empty() && *n != ".").map(str::to_string).collect();
    names.iter().all(|n| n != ".." && !n.contains(':')).then_some(names)
}

/// A name of Steamworks' as a wildcard, with a name it matches.
struct Glob {
    glob: String,
    sample: String,
}

impl Glob {
    fn is_wild(&self) -> bool {
        self.glob.contains('*') || self.glob.contains('?')
    }
}

/// A file or folder name set in Steamworks: `*` and `?` are wildcards, and
/// the account's id ([`{64BitSteamID}`, `{Steam3AccountID}`]) matches every
/// account's (`own`: is the account's own, where a wildcard would match any
/// folder there is). `None` with a placeholder not known.
fn name_glob(name: &str, account: &str, own: bool) -> Option<Glob> {
    let id64 = account.parse::<u64>().ok().map(|id| (id + 76_561_197_960_265_728).to_string());
    let (mut glob, mut sample) = (String::new(), String::new());
    let mut rest = name;
    while let Some(c) = rest.chars().next() {
        rest = &rest[c.len_utf8()..];
        match c {
            '{' => {
                let (token, after) = rest.split_once('}')?;
                let id = match token.to_ascii_lowercase().as_str() {
                    "64bitsteamid" => id64.clone()?,
                    "steam3accountid" => account.to_string(),
                    _ => return None,
                };
                glob.push_str(if own { &id } else { "*" });
                sample.push_str(&id);
                rest = after;
            }
            '*' | '?' => {
                glob.push(c);
                sample.push('x');
            }
            '[' | ']' | '}' | ',' => {
                glob.push_str(&escape(&c.to_string()));
                sample.push(c);
            }
            c => {
                glob.push(c);
                sample.push(c);
            }
        }
    }
    Some(Glob { glob, sample })
}

/// `dir`/`name`, as the folder there is spelled: Steam's settings are
/// written for Windows, where any letter case is the same folder.
fn below(dir: &Path, name: &str) -> PathBuf {
    let exact = dir.join(name);
    if exact.exists() && !cfg!(windows) {
        return exact;
    }
    let same = |e: &std::fs::DirEntry| e.file_name().to_string_lossy().to_lowercase() == name.to_lowercase();
    std::fs::read_dir(dir).into_iter().flatten().flatten().find(same).map(|e| e.path()).unwrap_or(exact)
}

/// One wildcard for several (`*.{bmp,dat}`).
fn any_of(globs: &std::collections::BTreeSet<String>) -> String {
    let list: Vec<&str> = globs.iter().map(String::as_str).collect();
    let types: Option<Vec<&str>> = list.iter().map(|g| g.strip_prefix("*.").filter(|t| !t.contains('*'))).collect();
    match (list.as_slice(), types) {
        ([one], _) => one.to_string(),
        (_, Some(types)) => format!("*.{{{}}}", types.join(",")),
        _ => format!("{{{}}}", list.join(",")),
    }
}

/// The files of the types of `names` anywhere below a folder
/// (`**/*.{dat,sav}`). `None` (any file) when one of the names has no type:
/// none, a number (`agssave.999`) or something longer than a type.
fn kinds<'a>(names: impl IntoIterator<Item = &'a str>) -> Option<String> {
    let mut exts: Vec<String> = Vec::new();
    for n in names {
        let (stem, ext) = n.rsplit_once('.')?;
        let typed =
            !stem.is_empty() && (1..=8).contains(&ext.len()) && ext.bytes().any(|b| b.is_ascii_alphabetic()) && ext.bytes().all(|b| b.is_ascii_alphanumeric());
        if !typed {
            return None;
        }
        exts.push(ext.to_lowercase());
    }
    exts.sort();
    exts.dedup();
    match exts.len() {
        0 => None,
        1 => Some(format!("**/*.{}", exts[0])),
        _ => Some(format!("**/*.{{{}}}", exts.join(","))),
    }
}

/// The folder names all of `dirs` start with.
fn common_start<'a>(dirs: &[&'a [String]]) -> &'a [String] {
    let Some(first) = dirs.first() else { return &[] };
    let mut n = first.len();
    for d in &dirs[1..] {
        n = n.min(first.iter().zip(d.iter()).take_while(|(a, b)| a.eq_ignore_ascii_case(b)).count());
    }
    &first[..n]
}

/// `names` up to the first folder named after the Steam account `account`
/// (its account id or SteamID64), unless nothing would be left.
fn account_free<'a>(names: &'a [String], account: &str) -> &'a [String] {
    let id64 = account.parse::<u64>().ok().map(|id| (id + 76_561_197_960_265_728).to_string());
    let is_account = |n: &String| n == account || id64.as_deref() == Some(n.as_str()) || is_steam_id(n);
    match names.iter().position(is_account) {
        Some(i) if i > 0 => &names[..i],
        _ => names,
    }
}

/// A Steam account's id as a folder name (SteamID64: 17 digits, `7656119…`).
fn is_steam_id(name: &str) -> bool {
    name.len() == 17 && name.starts_with("7656119") && name.bytes().all(|b| b.is_ascii_digit())
}

/// A file name in a list of a wildcard (`{a,b}`), matching itself only.
fn escape(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        match c {
            '[' | ']' | '{' | '}' | '*' | '?' | ',' => {
                out.push('[');
                out.push(c);
                out.push(']');
            }
            c => out.push(c),
        }
    }
    out
}

/// The save pattern of a [`Folder`], written against `roots` the way a scan
/// names files: `{home}/Saved Games/FALCOM/ed8_psv3/**/*.{bmp,dat}`.
pub fn pattern(folder: &Folder, roots: &BTreeMap<String, PathBuf>) -> String {
    let named = crate::spec::tokenize(&folder.dir.join("x"), roots);
    let named = named.strip_suffix("/x").unwrap_or(&named);
    let (root, rel) = named.split_once('/').unwrap_or((named, ""));
    let mut parts: Vec<String> = rel.split('/').filter(|n| !n.is_empty()).map(crate::ludusavi::escape_name).collect();
    parts.push(folder.files.clone().unwrap_or_else(|| "**".to_string()));
    format!("{{{root}}}/{}", parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const CACHE: &str = r#""991270"
{
	"ChangeNumber"		"12"
	"OSType"		"0"
	"FALCOM/ed8_psv3/save000.dat"
	{
		"root"		"9"
		"size"		"1024"
		"syncstate"		"1"
	}
	"FALCOM/ed8_psv3/save000.bmp"
	{
		"root"		"9"
		"size"		"2048"
	}
	"FALCOM/ed8_psv3/system.dat"
	{
		"root"		"9"
	}
	".config/Falcom/x.sav"
	{
		"root"		"14"
	}
	"../escape.dat"
	{
		"root"		"9"
	}
}
"#;

    #[test]
    fn reads_the_files_steam_noted() {
        let r = parse(CACHE);
        assert_eq!(r.len(), 4, "{r:?}");
        assert_eq!(r[0], Record { root: 9, path: "FALCOM/ed8_psv3/save000.dat".into() });
        assert_eq!(r[3].root, 14);
        assert!(parse("not vdf {").is_empty());
    }

    /// A file at `base/path` (`/`-separated).
    fn put(base: &Path, path: &str) {
        let p = path.split('/').fold(base.to_path_buf(), |p, c| p.join(c));
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, b"x").unwrap();
    }

    #[test]
    fn saved_games_files_give_their_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("me");
        let app = tmp.path().join("Steam").join("userdata").join("1436336854").join("991270");
        fs::create_dir_all(&app).unwrap();
        fs::write(app.join("remotecache.vdf"), CACHE).unwrap();
        let places = Places::windows(&home);
        // Steam noted them, but they aren't on this device: nothing.
        assert!(folders(&app, &places, None).is_empty());
        for f in ["save000.dat", "save000.bmp", "system.dat"] {
            put(&home, &format!("Saved Games/FALCOM/ed8_psv3/{f}"));
        }
        put(&home, ".config/Falcom/x.sav");
        let got = folders(&app, &places, None);
        // The Linux file has no place on Windows; the folder holding the
        // three saves, for their types.
        let dir = home.join("Saved Games").join("FALCOM").join("ed8_psv3");
        assert_eq!(got, vec![Folder { root: 9, dir, files: Some("**/*.{bmp,dat}".into()) }]);
        let roots = BTreeMap::from([("home".to_string(), home.clone())]);
        assert_eq!(pattern(&got[0], &roots), "{home}/Saved Games/FALCOM/ed8_psv3/**/*.{bmp,dat}");
        assert_eq!(files(&app, &places, None).len(), 3);
        assert_eq!(files(&app, &places, None)[0], (9, home.join("Saved Games").join("FALCOM").join("ed8_psv3").join("save000.dat")));
    }

    #[test]
    fn a_folder_steam_sends_elsewhere_is_left_out() {
        // Spiritfarer: noted in the game's folder, kept in LocalLow.
        let tmp = tempfile::tempdir().unwrap();
        let (home, install) = (tmp.path().join("me"), tmp.path().join("Spiritfarer"));
        let app = tmp.path().join("userdata").join("1").join("972660");
        fs::create_dir_all(&app).unwrap();
        fs::write(app.join("remotecache.vdf"), "\"972660\"\n{\n\t\"SF_SAVE_GAME0.sav\"\n\t{\n\t\t\"root\"\t\t\"1\"\n\t}\n}\n").unwrap();
        fs::create_dir_all(&install).unwrap();
        put(&home, "AppData/LocalLow/Thunder Lotus Games/Spiritfarer/SF_SAVE_GAME0.sav");
        assert!(folders(&app, &Places::windows(&home), Some(&install)).is_empty());
        assert!(files(&app, &Places::windows(&home), Some(&install)).is_empty());
    }

    #[test]
    fn folders_stop_short_of_the_account_and_never_take_a_shared_folder_whole() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("me");
        let install = tmp.path().join("Games").join("Spirit");
        let app = tmp.path().join("userdata").join("1436336854").join("4242");
        fs::create_dir_all(&app).unwrap();
        let docs = home.join("Documents");
        let local = home.join("AppData").join("Local");
        let noted = [
            // AppData\Local: below the SteamID64 folder.
            ("Game/Saved/SaveGames/76561199396602582/slot1.sav", 3, &local),
            ("Game/Saved/SaveGames/76561199396602582/slot2.sav", 3, &local),
            // Documents: two folders right in it, and a file.
            ("My Games/Game/a.sav", 2, &docs),
            ("Game Settings/b.cfg", 2, &docs),
            ("loose,{1}.sav", 2, &docs),
            // Files right in the game's folder: by name, never the folder.
            ("SF_SAVE_GAME10.sav", 1, &install),
            ("SF_SAVE_GAME11.sav", 1, &install),
            // Steam's own folder: whole.
            ("profile.bin", 0, &app.join("remote")),
        ];
        let mut body = String::new();
        for (path, root, base) in noted {
            body.push_str(&format!("\t\"{path}\"\n\t{{\n\t\t\"root\"\t\t\"{root}\"\n\t}}\n"));
            put(base, path);
        }
        fs::write(app.join("remotecache.vdf"), format!("\"4242\"\n{{\n\t\"ChangeNumber\"\t\t\"1\"\n{body}}}\n")).unwrap();
        let got = folders(&app, &Places::windows(&home), Some(&install));
        assert_eq!(
            got,
            vec![
                Folder { root: 0, dir: app.join("remote"), files: None },
                Folder { root: 1, dir: install.clone(), files: Some("{SF_SAVE_GAME10.sav,SF_SAVE_GAME11.sav}".into()) },
                Folder { root: 2, dir: docs.join("Game Settings"), files: Some("**/*.cfg".into()) },
                Folder { root: 2, dir: docs.join("My Games").join("Game"), files: Some("**/*.sav".into()) },
                Folder { root: 2, dir: docs.clone(), files: Some("loose[,][{]1[}].sav".into()) },
                Folder { root: 3, dir: local.join("Game").join("Saved").join("SaveGames"), files: Some("**/*.sav".into()) },
            ]
        );
        let roots = BTreeMap::from([("home".to_string(), home.clone()), ("documents".to_string(), docs.clone()), ("install".to_string(), install.clone())]);
        assert_eq!(pattern(&got[1], &roots), "{install}/{SF_SAVE_GAME10.sav,SF_SAVE_GAME11.sav}");
        assert_eq!(pattern(&got[4], &roots), "{documents}/loose[,][{]1[}].sav");
        // The account id itself names a folder too (Yakuza: Like a Dragon).
        assert_eq!(account_free(&["Sega".into(), "Yakuza".into(), "1436336854".into(), "save001".into()], "1436336854"), ["Sega", "Yakuza"]);
    }

    #[test]
    fn linux_folders_on_linux_only() {
        let tmp = tempfile::tempdir().unwrap();
        let app = tmp.path().join("userdata").join("1").join("2");
        fs::create_dir_all(&app).unwrap();
        fs::write(app.join("remotecache.vdf"), CACHE).unwrap();
        let home = tmp.path().join("deck");
        put(&home, ".config/Falcom/x.sav");
        put(&home, "Saved Games/FALCOM/ed8_psv3/save000.dat");
        let got = folders(&app, &Places::linux(&home), None);
        assert_eq!(got, vec![Folder { root: 14, dir: home.join(".config").join("Falcom"), files: Some("**/*.sav".into()) }]);
    }

    /// What a developer set up: folder, files, anywhere below.
    fn set_up(root: &str, path: &str, pattern: &str, recursive: bool) -> crate::appinfo::SaveFiles {
        crate::appinfo::SaveFiles { root: root.into(), path: path.into(), pattern: pattern.into(), recursive, platforms: Vec::new() }
    }

    /// What [`declared`] says of `saves` on Windows: folder below the home
    /// folder `home` (`install` for the game's) and files.
    fn said(saves: Vec<crate::appinfo::SaveFiles>, home: &Path) -> Vec<(String, Option<String>)> {
        let cloud = Cloud { quota: 1, max_files: 1, saves, overrides: Vec::new() };
        let install = home.join("install");
        declared(&cloud, "1436336854", &Places::windows(home), Some(&install))
            .into_iter()
            .map(|(f, _)| (f.dir.strip_prefix(home).unwrap().to_string_lossy().replace('\\', "/"), f.files))
            .collect()
    }

    #[test]
    fn folders_set_up_for_a_game_never_synced_here() {
        // The Asian edition of Trails of Cold Steel III: another app, with a
        // folder of its own.
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("me");
        let dir = "Falcom/Sen_no_Kiseki_III";
        let sen3 = vec![set_up("WinSavedGames", dir, "*.dat", false), set_up("WinSavedGames", dir, "*.bmp", false)];
        assert_eq!(said(sen3.clone(), &home), [("Saved Games/Falcom/Sen_no_Kiseki_III".into(), Some("*.{bmp,dat}".into()))]);
        // A file it would hold, to compare other rules with.
        let cloud = Cloud { quota: 1, max_files: 1, saves: sen3, overrides: Vec::new() };
        let got = declared(&cloud, "1436336854", &Places::windows(&home), None);
        assert_eq!(got[0].1, home.join("Saved Games").join("Falcom").join("Sen_no_Kiseki_III").join("x.dat"));
        let roots = BTreeMap::from([("home".to_string(), home.clone())]);
        assert_eq!(pattern(&got[0].0, &roots), "{home}/Saved Games/Falcom/Sen_no_Kiseki_III/*.{bmp,dat}");
        // Not for Linux itself; a Windows game under Proton has Windows' folders.
        assert!(declared(&cloud, "1436336854", &Places::linux(&home), None).is_empty());

        // Slashes either way, files anywhere below, one system only.
        let mut mac = set_up("WinAppDataLocal", "Mac", "*", true);
        mac.platforms = vec!["MacOS".into()];
        let more = vec![
            set_up("WinAppDataLocalLow", "CherryPicker\\D1AL-ogue\\", "*.dat", true),
            set_up("gameinstall", "/www/save", "*.*", true),
            set_up("WinMyDocuments", "Saved Games/Hades", "Profile*.sav", false),
            set_up("windowshome", "Documents/[StellarBlade]", "a,b.sav", false),
            mac,
        ];
        assert_eq!(
            said(more, &home),
            [
                ("install/www/save".into(), None),
                ("Documents/Saved Games/Hades".into(), Some("Profile*.sav".into())),
                ("AppData/LocalLow/CherryPicker/D1AL-ogue".into(), Some("**/*.dat".into())),
                ("Documents/[StellarBlade]".into(), Some("a[,]b.sav".into())),
            ]
        );
    }

    #[test]
    fn folders_set_up_by_account_and_shared_ones() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("me");
        // Every account's saves; the account's own where any folder would match.
        let accounts = vec![
            set_up("WinAppDataRoaming", "SEGA/P5R/Steam/{64BitSteamID}/savedata", "*", true),
            set_up("WinAppDataRoaming", "Sega/Yakuza/{Steam3AccountID}", "*.sav", true),
            set_up("WinMyDocuments", "{Steam3AccountID}/x", "*.sav", false),
            set_up("WinAppDataLocal", "Game", "slot_{64BitSteamID}.sav", false),
            set_up("WinAppDataLocal", "Other/{UnknownThing}", "*", true),
        ];
        assert_eq!(
            said(accounts, &home),
            [
                ("Documents/1436336854/x".into(), Some("*.sav".into())),
                ("AppData/Local/Game".into(), Some("slot_*.sav".into())),
                ("AppData/Roaming/SEGA/P5R/Steam".into(), Some("*/savedata/**".into())),
                ("AppData/Roaming/Sega/Yakuza".into(), Some("*/**/*.sav".into())),
            ]
        );
        // Files right in a folder other programs use: by name only. In the
        // game's: never all of them.
        let shared = vec![
            set_up("WinMyDocuments", "", "*", false),
            set_up("WinMyDocuments", "/", "*.json", false),
            set_up("WinMyDocuments", "My Games", "*.sav", true),
            set_up("WinMyDocuments", ".", "mygame.sav", false),
            set_up("gameinstall", "", "*.*", true),
            set_up("gameinstall", ".", "*.sav", false),
            set_up("WinAppDataLocal", "../elsewhere", "*", true),
            set_up("MacHome", "x", "*", true),
        ];
        assert_eq!(said(shared, &home), [("install".into(), Some("*.sav".into())), ("Documents".into(), Some("mygame.sav".into()))]);
    }

    #[test]
    fn folders_set_up_elsewhere_on_a_system() {
        let tmp = tempfile::tempdir().unwrap();
        let (home, install) = (tmp.path().join("me"), tmp.path().join("game"));
        let to = |root: &str, os: &str, instead: &str, add: &str, replace: &[(&str, &str)]| crate::appinfo::Override {
            root: root.into(),
            os: os.into(),
            instead: instead.into(),
            add_path: add.into(),
            replace: replace.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
        };
        let dirs = |saves, overrides, places: &Places| -> Vec<PathBuf> {
            declared(&Cloud { quota: 1, max_files: 1, saves, overrides }, "1", places, Some(&install)).into_iter().map(|(f, _)| f.dir).collect()
        };
        // Spiritfarer: in the game's folder, but LocalLow on Windows and
        // ~/.config on Linux.
        let spirit = || {
            vec![
                to("gameinstall", "Windows", "WinAppDataLocalLow", "Thunder Lotus Games/Spiritfarer", &[]),
                to("gameinstall", "Linux", "LinuxHome", ".config/unity3d/Thunder Lotus Games/Spiritfarer", &[]),
            ]
        };
        let saves = || vec![set_up("gameinstall", ".", "*.sav", false)];
        let low = home.join("AppData").join("LocalLow").join("Thunder Lotus Games").join("Spiritfarer");
        assert_eq!(dirs(saves(), spirit(), &Places::windows(&home)), [low]);
        let unity = home.join(".config").join("unity3d").join("Thunder Lotus Games").join("Spiritfarer");
        assert_eq!(dirs(saves(), spirit(), &Places::linux(&home)), [unity]);
        // Hollow Knight on Linux: the path is replaced; with nothing to
        // find, the new one goes in front.
        let knight = || vec![set_up("WinAppDataLocalLow", "Team Cherry/Hollow Knight", "*.dat", false)];
        let replace = [("Team Cherry/Hollow Knight", ".config/unity3d/Team Cherry/Hollow Knight")];
        let want = home.join(".config").join("unity3d").join("Team Cherry").join("Hollow Knight");
        assert_eq!(dirs(knight(), vec![to("WinAppDataLocalLow", "Linux", "LinuxHome", "", &replace)], &Places::linux(&home)), std::slice::from_ref(&want));
        let front = [("", ".config/unity3d")];
        assert_eq!(dirs(knight(), vec![to("WinAppDataLocalLow", "Linux", "LinuxHome", "", &front)], &Places::linux(&home)), [want]);
    }

    #[test]
    fn types_only_when_every_file_has_one() {
        assert_eq!(kinds(["slot1.SAV", "profile.dat", "slot2.sav"]).as_deref(), Some("**/*.{dat,sav}"));
        // Stardew Valley's farms, AGS slots, a dot file: the whole folder.
        assert_eq!(kinds(["Farm_123/Farm_123", "x.sav"]), None);
        assert_eq!(kinds(["agssave.999"]), None);
        assert_eq!(kinds([".profile"]), None);
        assert_eq!(kinds(["save.backupcopy1"]), None);
    }
}
