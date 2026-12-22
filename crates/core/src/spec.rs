//! Effective save specification of a game and per-device root resolution.
//!
//! Save locations are written as `{root}/relative/glob`. Roots are resolved
//! on each device separately, so the same snapshot restores correctly even if
//! the game lives in a different folder on another PC (or after an update).

use crate::adapters;
use crate::config::GameEntry;
use anyhow::{anyhow, bail, Result};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default)]
pub struct SaveSpec {
    pub roots: BTreeMap<String, String>,
    /// The save locations as patterns: the user's own when they wrote any,
    /// otherwise the rule's. Never [`LUDUSAVI`].
    pub saves: Vec<String>,
    pub exclude: Vec<String>,
    pub wait_for: Vec<String>,
    pub quiesce_absent: Vec<String>,
    /// The title whose saves Ludusavi's database says where to find, when
    /// they are among the game's save locations: the game has no locations
    /// of its own, or keeps Ludusavi's with the [`LUDUSAVI`] line. `None`
    /// once the user's own locations replace them, whatever the game's
    /// [`GameEntry::ludusavi_title`] (which still says what the game is).
    pub ludusavi_title: Option<String>,
    pub upload_on_game_exit: bool,
}

/// The line among a game's own save locations that stands for where
/// Ludusavi's database says the saves of its title are
/// ([`GameEntry::ludusavi_title`]). The user's own locations replace
/// Ludusavi's, as they replace a rule's; with this line the game keeps
/// Ludusavi's as well.
pub const LUDUSAVI: &str = "{ludusavi}";

/// Whether `line`, one of a game's save locations, is [`LUDUSAVI`].
pub fn is_ludusavi(line: &str) -> bool {
    split_pattern(line).is_ok_and(|(root, rest)| root.eq_ignore_ascii_case("ludusavi") && rest.is_empty())
}

/// Check the save locations and exclusions the user wrote for `game`: each
/// starts with a root, and [`LUDUSAVI`] is only for a game whose title is in
/// Ludusavi's database, on a line of its own, and never an exclusion.
pub fn check_patterns(game: &GameEntry, saves: &[String], exclude: &[String]) -> Result<()> {
    for p in saves {
        let (root, rest) = split_pattern(p)?;
        if !root.eq_ignore_ascii_case("ludusavi") {
            continue;
        }
        if !rest.is_empty() {
            bail!(crate::tr!("{{ludusavi}} 要单独写一行：{p}", "{{ludusavi}} goes on a line of its own: {p}"));
        }
        if game.ludusavi_title.is_none() {
            bail!(crate::tr!(
                "「{}」不是按 Ludusavi 的数据库找存档的游戏，不能写 {{ludusavi}}",
                "\"{}\" doesn't find its saves through Ludusavi's database, so {{ludusavi}} can't be used",
                game.name
            ));
        }
    }
    for p in exclude {
        if split_pattern(p)?.0.eq_ignore_ascii_case("ludusavi") {
            bail!(crate::tr!("排除里不能写 {{ludusavi}}：{p}", "{{ludusavi}} can't be excluded: {p}"));
        }
    }
    Ok(())
}

/// The save locations as a game keeps them: [`LUDUSAVI`] once, and none
/// at all when it is the only line (that is what an empty list means).
pub fn tidy_saves(saves: Vec<String>) -> Vec<String> {
    if saves.iter().all(|s| is_ludusavi(s)) {
        return Vec::new();
    }
    let mut seen = false;
    saves.into_iter().filter(|s| !is_ludusavi(s) || !std::mem::replace(&mut seen, true)).collect()
}

/// Merge adapter rules with the user's overrides. The user's own save
/// locations replace the rule's, and the ones of Ludusavi's database unless
/// they keep the [`LUDUSAVI`] line.
pub fn effective(game: &GameEntry) -> SaveSpec {
    let adapter = game.adapter.as_deref().and_then(adapters::find);
    let mut spec = SaveSpec::default();
    if let Some(a) = adapter {
        spec.roots = a.roots.clone();
        spec.saves = a.saves.clone();
        spec.exclude = a.exclude.clone();
        spec.wait_for = a.wait_for.clone();
        spec.quiesce_absent = a.quiesce.absent.clone();
        spec.upload_on_game_exit = a.upload_on_game_exit;
    }
    for (k, v) in &game.roots {
        spec.roots.insert(k.clone(), v.clone());
    }
    let own: Vec<String> = game.saves.iter().filter(|s| !is_ludusavi(s)).cloned().collect();
    let keeps_ludusavi = own.len() < game.saves.len();
    if !own.is_empty() {
        spec.saves = own;
    }
    spec.exclude.extend(game.exclude.iter().cloned());
    for w in &game.wait_for {
        if !spec.wait_for.iter().any(|x| x.eq_ignore_ascii_case(w)) {
            spec.wait_for.push(w.clone());
        }
    }
    // An Xbox app game started through its launch helper: the game itself
    // runs as other processes.
    if spec.wait_for.is_empty() {
        if let Some(content) = game.exe.as_deref().filter(|e| crate::xbox::is_launch_helper(e)).and_then(Path::parent) {
            spec.wait_for = crate::xbox::game_processes(content);
        }
    }
    spec.ludusavi_title = game.ludusavi_title.clone().filter(|_| game.saves.is_empty() || keeps_ludusavi);
    if let Some(v) = game.upload_on_game_exit {
        spec.upload_on_game_exit = v;
    }
    if adapter.is_some_and(|a| a.skip_junk) {
        spec.exclude.extend(junk_excludes(&spec.saves));
    }
    // A Switch game's save moves between Ryujinx and the yuzu family: leave
    // out the size file yuzu keeps in each save folder (it isn't the game's).
    if adapter.is_some_and(|a| a.game_id.as_deref() == Some("switch")) {
        for s in &spec.saves {
            let Ok((root, _)) = split_pattern(s) else { continue };
            let e = format!("{{{root}}}/{}", crate::switch::YUZU_SIZE_FILE);
            if crate::switch::parse_root(&root).is_some() && !spec.exclude.contains(&e) {
                spec.exclude.push(e);
            }
        }
    }
    spec
}

/// Files and folders that are never saves, for each root the saves use:
/// programs, disc images and archives, logs, caches and screenshots.
pub fn junk_excludes(saves: &[String]) -> Vec<String> {
    const FILES: &str =
        "**/*.{exe,dll,pdb,msi,iso,cue,chd,cso,rvz,wbfs,wad,nsp,xci,xex,xbe,z64,n64,v64,sfc,smc,gba,nds,3ds,cia,zip,7z,rar,log,tmp,dmp,mp4,mkv}";
    const DIRS: [&str; 9] = ["cache", "caches", "shadercache", "shader_cache", "shaders", "logs", "crashdumps", "dumps", "screenshots"];
    let mut roots: Vec<String> = Vec::new();
    for s in saves {
        if let Ok((root, _)) = split_pattern(s) {
            if !roots.contains(&root) {
                roots.push(root);
            }
        }
    }
    let mut out = Vec::new();
    for r in roots {
        out.push(format!("{{{r}}}/{FILES}"));
        out.extend(DIRS.iter().map(|d| format!("{{{r}}}/**/{d}/**")));
    }
    out
}

/// The game folder used for `{install}`.
pub fn install_dir(game: &GameEntry) -> Option<PathBuf> {
    game.install.clone().or_else(|| game.exe.as_ref().and_then(|e| e.parent().map(Path::to_path_buf)))
}

/// The Proton prefix a Windows game runs in on this device (Linux): the
/// game's program is an `.exe` and it starts from a Steam shortcut, whose
/// Proton prefix is `steamapps/compatdata/<shortcut id>/pfx` in Steam's
/// folder (docs/archive/plan-platforms.md §1.3). The prefix may not exist yet.
pub fn proton_prefix(game: &GameEntry) -> Option<PathBuf> {
    if !cfg!(unix) {
        return None;
    }
    let exe = game.exe.as_ref()?;
    if !exe.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
        return None;
    }
    // A game Steam installed: in the library it is installed in, under its
    // own app id.
    if let Some(store) = &game.store {
        let apps = install_dir(game)?.ancestors().find(|a| a.file_name().is_some_and(|n| n.eq_ignore_ascii_case("steamapps")))?.to_path_buf();
        return Some(apps.join("compatdata").join(store.appid.to_string()).join("pfx"));
    }
    let link = game.steam.as_ref()?;
    static ROOT: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    let root = ROOT.get_or_init(|| crate::config::load().ok().and_then(|c| crate::steam::root(&c))).clone()?;
    Some(root.join("steamapps").join("compatdata").join(link.appid.to_string()).join("pfx"))
}

/// Where the file `logical` of a Windows game goes on this device isn't
/// known yet (Linux): it is in one of Windows' own folders, which for this
/// game are in the Proton prefix Steam makes, and the game isn't in Steam
/// (nor inside another launcher's prefix). Linux's folders of those names
/// aren't where the game looks.
pub fn unplaced(game: &GameEntry, logical: &str) -> bool {
    let Some(exe) = game.exe.as_deref().filter(|e| cfg!(unix) && crate::gamefolder::is_exe(e)) else { return false };
    let Some((root, rest)) = logical.split_once('/') else { return false };
    let windows = match root {
        "appdata" | "localappdata" | "documents" => true,
        "home" => ["AppData/", "Documents/", "My Documents/", "Saved Games/"].iter().any(|d| rest.starts_with(d)),
        _ => false,
    };
    windows
        && !game.roots.contains_key(root)
        && !rest.contains("/drive_c/")
        && proton_prefix(game).is_none()
        && crate::savefind::hints::wine_prefix_of(exe).is_none()
}

/// `{steamuser}` for a game installed through Steam: the Steam account's
/// folder on this device, `<Steam>/userdata/<account>`. Steam Cloud saves
/// are below it (`{steamuser}/<appid>/remote/…`), and resolve on each device
/// against its own Steam folder (docs/archive/plan-v2.md, section 8.3).
pub fn steam_user_dir(game: &GameEntry) -> Option<PathBuf> {
    let store = game.store.as_ref()?;
    Some(steam_root()?.join("userdata").join(&store.account))
}

/// Steam's folder on this device, as the configuration says. Roots are
/// resolved for every scan, so it is read again only when the configuration
/// file changed (or another one is used: tests switch data folders).
pub(crate) fn steam_root() -> Option<PathBuf> {
    type Seen = (PathBuf, Option<(std::time::SystemTime, u64)>, Option<PathBuf>);
    static SEEN: std::sync::Mutex<Option<Seen>> = std::sync::Mutex::new(None);
    let file = crate::paths::config_file();
    let stamp = std::fs::metadata(&file).ok().and_then(|m| Some((m.modified().ok()?, m.len())));
    let seen = || SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((f, s, root)) = seen().as_ref() {
        if *f == file && *s == stamp {
            return root.clone();
        }
    }
    // Nobody waits for this meanwhile: reading it may take the settings'
    // lock, and whoever has that may ask for the folder.
    let root = crate::config::load().ok().and_then(|c| crate::steam::root(&c));
    *seen() = Some((file, stamp, root.clone()));
    root
}

/// What `{home}`, `{appdata}`, `{localappdata}` and `{documents}` are inside
/// a Proton / Wine prefix: the Windows user folder `steamuser`.
pub fn prefix_roots(pfx: &Path) -> BTreeMap<String, PathBuf> {
    let user = pfx.join("drive_c").join("users").join("steamuser");
    // Older prefixes call it "My Documents".
    let docs = ["Documents", "My Documents"].iter().map(|d| user.join(d)).find(|p| p.is_dir()).unwrap_or_else(|| user.join("Documents"));
    BTreeMap::from([
        ("home".to_string(), user.clone()),
        ("appdata".to_string(), user.join("AppData").join("Roaming")),
        ("localappdata".to_string(), user.join("AppData").join("Local")),
        ("documents".to_string(), docs),
    ])
}

/// Roots every game can use.
pub fn builtin_roots(install: Option<&Path>) -> BTreeMap<String, PathBuf> {
    let mut m = BTreeMap::new();
    if let Some(i) = install {
        m.insert("install".to_string(), i.to_path_buf());
    }
    if let Some(p) = dirs::home_dir() {
        m.insert("home".to_string(), p);
    }
    if let Some(p) = dirs::config_dir() {
        m.insert("appdata".to_string(), p);
    }
    if let Some(p) = dirs::data_local_dir() {
        m.insert("localappdata".to_string(), p);
    }
    if let Some(p) = dirs::document_dir() {
        m.insert("documents".to_string(), p);
    }
    // Linux: where programs keep settings and data (XDG); emulator rules
    // use these for their Linux folders (`rootsLinux`).
    if cfg!(unix) {
        if let Some(p) = dirs::config_dir() {
            m.insert("xdgconfig".to_string(), p);
        }
        if let Some(p) = dirs::data_dir() {
            m.insert("xdgdata".to_string(), p);
        }
    }
    m
}

/// Expand `{env:NAME}` and `{root}` tokens.
pub fn expand(template: &str, known: &BTreeMap<String, PathBuf>) -> Result<PathBuf> {
    let mut out = String::new();
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let end = rest[start..]
            .find('}')
            .map(|e| start + e)
            .ok_or_else(|| anyhow!(crate::tr!("路径模板缺少 }}：{template}", "The path template is missing }}: {template}")))?;
        let token = &rest[start + 1..end];
        if let Some(var) = token.strip_prefix("env:") {
            let v = std::env::var(var).map_err(|_| anyhow!(crate::tr!("环境变量 {var} 不存在", "The environment variable {var} doesn't exist")))?;
            out.push_str(&v);
        } else if let Some(p) = resolve_root_name(token, known) {
            out.push_str(&p.to_string_lossy());
        } else {
            bail!(crate::tr!("未知的根目录 {{{token}}}", "Unknown root {{{token}}}"));
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    Ok(normalize(&PathBuf::from(crate::util::native_sep(&out))))
}

/// Remove `.` and `..` components without touching the disk.
pub fn normalize(p: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    out.pop();
                } else {
                    out.push(c);
                }
            }
            c => out.push(c),
        }
    }
    out
}

/// Expand a root template. `a|b|c` lists candidates: the first that exists
/// is used, otherwise the last one that can be expanded (the portable
/// location goes first, the usual install location last).
pub fn expand_root(template: &str, known: &BTreeMap<String, PathBuf>) -> Result<PathBuf> {
    let alts: Vec<&str> = template.split('|').map(str::trim).filter(|s| !s.is_empty()).collect();
    if alts.len() <= 1 {
        return expand(template, known);
    }
    let (mut last, mut err) = (None, None);
    for a in alts {
        match expand(a, known) {
            Ok(p) if p.is_dir() => return Ok(p),
            Ok(p) => last = Some(p),
            Err(e) => err = Some(e),
        }
    }
    last.ok_or_else(|| err.unwrap_or_else(|| anyhow!(crate::tr!("根目录为空：{template}", "The root is empty: {template}"))))
}

/// Look up a root by name, including dynamic `drive-x` roots used for
/// absolute paths outside any known folder.
pub fn resolve_root_name(name: &str, known: &BTreeMap<String, PathBuf>) -> Option<PathBuf> {
    if let Some(p) = known.get(name) {
        return Some(p.clone());
    }
    // Linux and macOS: `abs/…` is a path from the root folder.
    if cfg!(unix) && name == "abs" {
        return Some(PathBuf::from("/"));
    }
    let letter = name.strip_prefix("drive-")?;
    if letter.len() == 1 && letter.chars().all(|c| c.is_ascii_alphabetic()) {
        return Some(PathBuf::from(format!("{}:\\", letter.to_uppercase())));
    }
    None
}

/// Resolve all roots for a game on this device.
pub fn resolve_roots(game: &GameEntry, spec: &SaveSpec) -> Result<BTreeMap<String, PathBuf>> {
    let mut roots = builtin_roots(install_dir(game).as_deref());
    // A Windows game under Proton keeps its saves in the prefix.
    if let Some(pfx) = proton_prefix(game) {
        roots.extend(prefix_roots(&pfx));
    }
    if let Some(dir) = steam_user_dir(game) {
        roots.insert("steamuser".to_string(), dir);
    }
    for (name, tpl) in &spec.roots {
        let p = expand_root(tpl, &roots)?;
        roots.insert(name.clone(), p);
    }
    // What the emulator's own settings and data say on this PC, unless the user set the root.
    if let Some(a) = game.adapter.as_deref().and_then(adapters::find) {
        for (name, p) in crate::emulators::config_roots(a, &roots, &spec.saves) {
            if !game.roots.contains_key(&name) {
                roots.insert(name, p);
            }
        }
    }
    Ok(roots)
}

/// Split `{root}/rest` into `("root", "rest")` with forward slashes.
pub fn split_pattern(pattern: &str) -> Result<(String, String)> {
    let p = pattern.trim().replace('\\', "/");
    if !p.starts_with('{') {
        bail!(crate::tr!(
            "存档路径必须以 {{根目录}} 开头，例如 {{install}}/save/**：{pattern}",
            "Save paths must start with a {{root}}, e.g. {{install}}/save/**: {pattern}"
        ));
    }
    let end = p.find('}').ok_or_else(|| anyhow!(crate::tr!("存档路径缺少 }}：{pattern}", "The save path is missing }}: {pattern}")))?;
    let root = p[1..end].to_string();
    let rest = p[end + 1..].trim_start_matches('/').to_string();
    Ok((root, rest))
}

/// Turn an absolute path into `{root}/rest` using the most specific root.
pub fn tokenize(abs: &Path, roots: &BTreeMap<String, PathBuf>) -> String {
    let sep = std::path::MAIN_SEPARATOR;
    // File names compare case-insensitively on Windows only.
    let fold = |s: &str| if cfg!(windows) { s.to_lowercase() } else { s.to_string() };
    let abs_s = crate::util::native_sep(&abs.to_string_lossy());
    let abs_l = fold(&abs_s);
    let mut best: Option<(&String, usize)> = None;
    for (name, p) in roots {
        let base = crate::util::native_sep(&p.to_string_lossy());
        let base_l = fold(base.trim_end_matches(sep));
        if base_l.is_empty() {
            continue;
        }
        if abs_l.starts_with(&format!("{base_l}{sep}")) && best.is_none_or(|(_, len)| base_l.len() > len) {
            best = Some((name, base_l.len()));
        }
    }
    if let Some((name, len)) = best {
        let rest = abs_s[len + 1..].replace('\\', "/");
        return format!("{name}/{rest}");
    }
    // Fall back to the drive letter.
    let mut chars = abs_s.chars();
    match (chars.next(), chars.next()) {
        (Some(d), Some(':')) if d.is_ascii_alphabetic() => {
            let rest = abs_s[2..].trim_start_matches('\\').replace('\\', "/");
            format!("drive-{}/{}", d.to_ascii_lowercase(), rest)
        }
        _ => format!("abs/{}", abs_s.replace('\\', "/").trim_start_matches('/')),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits() {
        assert_eq!(split_pattern("{install}/save/**").unwrap(), ("install".into(), "save/**".into()));
        assert!(split_pattern("C:/x").is_err());
    }

    fn ludusavi_game(saves: &[&str]) -> GameEntry {
        GameEntry {
            name: "Fake Game".into(),
            ludusavi_title: Some("Fake Game".into()),
            saves: saves.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn own_save_locations_replace_ludusavis_unless_its_line_stays() {
        // Nothing of its own: where Ludusavi's database says.
        let spec = effective(&ludusavi_game(&[]));
        assert_eq!(spec.ludusavi_title.as_deref(), Some("Fake Game"));
        assert!(spec.saves.is_empty());

        // The user's own folder: only that.
        let spec = effective(&ludusavi_game(&["{steamuser}/123/remote/**"]));
        assert_eq!(spec.ludusavi_title, None);
        assert_eq!(spec.saves, ["{steamuser}/123/remote/**"]);

        // With Ludusavi's line: both, and the line itself is no pattern.
        let spec = effective(&ludusavi_game(&["{ludusavi}", "{documents}/Extra/**"]));
        assert_eq!(spec.ludusavi_title.as_deref(), Some("Fake Game"));
        assert_eq!(spec.saves, ["{documents}/Extra/**"]);
        let spec = effective(&ludusavi_game(&["{Ludusavi}/"]));
        assert_eq!(spec.ludusavi_title.as_deref(), Some("Fake Game"));
        assert!(spec.saves.is_empty());

        // A game that isn't in Ludusavi's database: the line means nothing.
        let custom = GameEntry { ludusavi_title: None, ..ludusavi_game(&["{ludusavi}", "{install}/save"]) };
        let spec = effective(&custom);
        assert_eq!(spec.ludusavi_title, None);
        assert_eq!(spec.saves, ["{install}/save"]);
    }

    #[test]
    fn ludusavis_line_is_checked_and_kept_once() {
        let game = ludusavi_game(&[]);
        let s = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        check_patterns(&game, &s(&["{ludusavi}", "{install}/save/**"]), &s(&["{install}/save/cache"])).unwrap();
        // Not part of a path, not excluded, not for a game Ludusavi doesn't know.
        assert!(check_patterns(&game, &s(&["{ludusavi}/save"]), &[]).is_err());
        assert!(check_patterns(&game, &[], &s(&["{ludusavi}"])).is_err());
        let custom = GameEntry { ludusavi_title: None, ..game.clone() };
        assert!(check_patterns(&custom, &s(&["{ludusavi}"]), &[]).is_err());
        assert!(check_patterns(&game, &s(&["C:/Saves"]), &[]).is_err());

        assert!(tidy_saves(s(&["{ludusavi}"])).is_empty());
        assert!(tidy_saves(s(&["{ludusavi}", " {LUDUSAVI} "])).is_empty());
        assert_eq!(tidy_saves(s(&["{ludusavi}", "{install}/a", "{ludusavi}"])), ["{ludusavi}", "{install}/a"]);
        assert_eq!(tidy_saves(s(&["{install}/a"])), ["{install}/a"]);
    }

    #[test]
    fn tokenizes() {
        let mut roots = BTreeMap::new();
        if cfg!(windows) {
            roots.insert("home".to_string(), PathBuf::from(r"C:\Users\me"));
            roots.insert("appdata".to_string(), PathBuf::from(r"C:\Users\me\AppData\Roaming"));
            assert_eq!(tokenize(Path::new(r"C:\Users\me\AppData\Roaming\Game\a.sav"), &roots), "appdata/Game/a.sav");
            assert_eq!(tokenize(Path::new(r"c:\users\ME\appdata\roaming\Game\a.sav"), &roots), "appdata/Game/a.sav");
            assert_eq!(tokenize(Path::new(r"D:\Saves\x.sav"), &roots), "drive-d/Saves/x.sav");
        } else {
            roots.insert("home".to_string(), PathBuf::from("/home/me"));
            roots.insert("appdata".to_string(), PathBuf::from("/home/me/.config/"));
            assert_eq!(tokenize(Path::new("/home/me/.config/Game/a.sav"), &roots), "appdata/Game/a.sav");
            // Linux file names are case-sensitive.
            assert_eq!(tokenize(Path::new("/home/me/.Config/Game/a.sav"), &roots), "home/.Config/Game/a.sav");
            // Outside every root: from the root folder, and back.
            assert_eq!(tokenize(Path::new("/mnt/saves/x.sav"), &roots), "abs/mnt/saves/x.sav");
            assert_eq!(resolve_root_name("abs", &roots), Some(PathBuf::from("/")));
        }
    }

    #[test]
    fn root_candidates_and_dots() {
        let tmp = tempfile::tempdir().unwrap();
        let portable = tmp.path().join("Emu").join("User");
        let mut known = BTreeMap::new();
        known.insert("install".to_string(), tmp.path().join("Emu"));
        known.insert("appdata".to_string(), tmp.path().join("Roaming"));
        let tpl = "{install}/User|{appdata}/Dolphin Emulator";
        // Nothing exists yet: the last candidate (the usual place).
        assert_eq!(expand_root(tpl, &known).unwrap(), tmp.path().join("Roaming").join("Dolphin Emulator"));
        std::fs::create_dir_all(&portable).unwrap();
        assert_eq!(expand_root(tpl, &known).unwrap(), portable);
        // A candidate whose root is unknown is skipped.
        assert_eq!(expand_root("{nope}/x|{appdata}/y", &known).unwrap(), tmp.path().join("Roaming").join("y"));
        assert!(expand_root("{nope}/x", &known).is_err());
        assert_eq!(expand("{install}/../Saves", &known).unwrap(), tmp.path().join("Saves"));
    }

    #[test]
    fn windows_folders_of_a_game_not_in_steam_yet() {
        let windows = GameEntry { key: "x".into(), exe: Some(PathBuf::from("/home/deck/Games/X/X.exe")), ..Default::default() };
        for p in ["localappdata/X/a.sav", "home/AppData/LocalLow/Co/X/a.dat", "home/Saved Games/X/a.sav", "documents/My Games/X/a.sav"] {
            assert_eq!(unplaced(&windows, p), cfg!(unix), "{p}");
        }
        // Its own folder, another launcher's prefix, Linux's own places.
        for p in ["install/save/a.sav", "home/Games/Heroic/Prefixes/X/drive_c/users/deck/AppData/Local/X/a.sav", "xdgdata/X/a.sav", "home/.x/a.sav"] {
            assert!(!unplaced(&windows, p), "{p}");
        }
        // A Linux game; one in Steam; a root the user set.
        let native = GameEntry { exe: Some(PathBuf::from("/home/deck/Games/X/x.x86_64")), ..windows.clone() };
        assert!(!unplaced(&native, "localappdata/X/a.sav"));
        let own = GameEntry { roots: BTreeMap::from([("localappdata".to_string(), "/games/x".to_string())]), ..windows };
        assert!(!unplaced(&own, "localappdata/X/a.sav"));
    }

    #[test]
    fn junk_exclusions_follow_the_roots() {
        let ex = junk_excludes(&["{install}/save".into(), "{appdata}/X/saves".into(), "{install}/a.ini".into()]);
        assert!(ex.iter().any(|e| e.starts_with("{install}/**/*.{exe")));
        assert!(ex.contains(&"{appdata}/**/cache/**".to_string()));
        assert_eq!(ex.iter().filter(|e| e.starts_with("{install}/")).count(), ex.len() / 2);
    }
}
