//! Built-in save rules for games that no database knows about
//! (emulators, recompilations, fan ports). Three files, read in this order
//! (the first rule that matches best wins):
//!
//! - `adapters/builtin.yaml`: hand-written rules for recomps and ports
//! - `adapters/emulators.yaml`: emulators; per-game saves when the game a
//!   shortcut starts can be identified (see [`crate::emulators`])
//! - `adapters/recomplauncher.yaml`: generated from RecompLauncher's catalog
//!   by `scripts/import-recomplauncher.py`
//!
//! Newer ones that came since the release go first ([`crate::rulepack`]).

use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// One game.
    #[default]
    Game,
    /// An emulator: many games share it.
    Emulator,
}

/// One rule in `adapters/*.yaml`. Unknown fields are refused, here and in
/// the parts below, so a misspelt one fails the tests instead of being
/// ignored. A program that gets an entry with a field it doesn't know
/// (one for newer programs, [`crate::rulepack`]) goes without that entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Adapter {
    pub key: String,
    pub name: String,
    #[serde(default)]
    pub platform: Option<String>,
    #[serde(default)]
    pub kind: Kind,
    #[serde(rename = "match", default)]
    pub matcher: Option<Matcher>,
    /// RecompLauncher catalog ids: its Steam shortcuts start
    /// `recomplauncher.exe --play <id>`.
    #[serde(default)]
    pub recomplauncher: Vec<String>,
    #[serde(default)]
    pub roots: BTreeMap<String, String>,
    /// Linux: roots that differ there (XDG folders, Flatpak), replacing the
    /// ones in `roots` (docs/archive/plan-platforms.md §1.4).
    #[serde(default, skip_serializing)]
    pub roots_linux: BTreeMap<String, String>,
    #[serde(default)]
    pub saves: Vec<String>,
    #[serde(default)]
    pub exclude: Vec<String>,
    #[serde(default)]
    pub wait_for: Vec<String>,
    #[serde(default)]
    pub quiesce: Quiesce,
    #[serde(default)]
    pub relocate: Option<Relocate>,
    /// Upload as soon as the game process (`waitFor`) exits, without waiting
    /// for a launcher that stays open.
    #[serde(default)]
    pub upload_on_game_exit: bool,
    /// Emulators: how to tell which game a shortcut starts (see
    /// [`crate::emulators`]).
    #[serde(default)]
    pub game_id: Option<String>,
    /// Emulators: the saves of one game, by kind of game (`default`, or e.g.
    /// `gc` / `wii`). `<name>` placeholders are filled from the game id.
    #[serde(default)]
    pub game_saves: BTreeMap<String, Vec<String>>,
    /// Also leave out files that are never saves (programs, disc images,
    /// caches, logs). Set on generated rules, whose save folders are not
    /// checked by hand.
    #[serde(default)]
    pub skip_junk: bool,
    /// Game backups, emulators: a game's own files besides the disc image /
    /// game folder the shortcut names (updates, DLC), by kind of game like
    /// `game_saves`, with the same `<placeholders>`.
    #[serde(default)]
    pub game_files: BTreeMap<String, Vec<String>>,
    /// Game backups: a game's own settings and mods (emulators: by kind of
    /// game with `<placeholders>`; games: under `default`).
    #[serde(default)]
    pub game_config: BTreeMap<String, Vec<String>>,
    /// Game backups: keys, firmware and BIOS files, backed up only when the
    /// user ticks them.
    #[serde(default)]
    pub firmware: Vec<String>,
    /// Game backups, emulators: left out of the program because it is data
    /// of all games (installed titles, the console's storage, caches).
    #[serde(default)]
    pub program_exclude: Vec<String>,
    /// Game backups, games: files the player provides (the original ROM or
    /// disc image a recompilation reads).
    #[serde(default)]
    pub user_files: Vec<String>,
    /// Game backups: game files and settings whose places a settings file
    /// names (a game folder set in a launcher).
    #[serde(default)]
    pub user_files_from: Vec<PathsFrom>,
    #[serde(default)]
    pub config_from: Vec<PathsFrom>,
    /// Game backups, recompilations: the launcher builds the game from the
    /// player's game files on this PC, so what it builds is not backed up.
    #[serde(default)]
    pub build: Option<Build>,
    /// Game backups, emulators: folders of add-ons (Cemu's graphic packs)
    /// that belong to the game whose id their description file lists.
    #[serde(default)]
    pub game_packs: Option<Packs>,
}

/// Places read from a settings file.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PathsFrom {
    /// The settings file, `{root}/…`.
    pub file: String,
    /// INI keys (in any section) whose values are paths.
    #[serde(default)]
    pub ini: Vec<String>,
    /// JSON keys, `/`-separated; `*` stands for every element.
    #[serde(default)]
    pub json: Vec<String>,
    /// Places next to each one found (`../exefs` beside a `romfs` folder).
    #[serde(default)]
    pub also: Vec<String>,
}

/// A launcher that builds the game on this PC.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Build {
    /// The program to open to build it, `{root}/…`.
    #[serde(default)]
    pub launcher: Option<String>,
    /// What it builds, `{root}/…` patterns.
    #[serde(default)]
    pub output: Vec<String>,
}

/// Add-on folders, each with a description file listing the games it is for.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Packs {
    /// `{root}/…` holding the add-ons.
    pub dir: String,
    /// The description file in each add-on folder.
    pub file: String,
    /// The key listing game ids, comma-separated.
    pub key: String,
    /// The game id with `<placeholders>`.
    pub id: String,
}

impl Adapter {
    /// `platform` in the interface language. The rule files are written in
    /// Chinese; the few words they use are translated here.
    pub fn platform_label(&self) -> Option<String> {
        let p = self.platform.as_deref()?;
        if !crate::i18n::is_en() {
            return Some(p.to_string());
        }
        let mut s = p.to_string();
        for (zh, en) in [
            ("含 torzu 等分支", "incl. forks such as torzu"),
            ("多平台模拟器", "Multi-platform emulator"),
            ("模拟器", "emulator"),
            ("原生重制", "native remake"),
            ("同人重制", "fan remake"),
            ("移植", "port"),
            ("（", " ("),
            ("）", ")"),
        ] {
            s = s.replace(zh, en);
        }
        Some(s)
    }

    pub fn is_emulator(&self) -> bool {
        self.kind == Kind::Emulator
    }

    /// Whether one game's saves mean the same thing in both rules, so a
    /// game can move between them: the Switch emulators (their per-game
    /// saves are `{nxsave-…}` / `{nxdevice-…}`, found by each on its own PC).
    pub fn shares_game_saves(&self, other: &Adapter) -> bool {
        self.key == other.key || (self.game_id.as_deref() == Some("switch") && other.game_id.as_deref() == Some("switch"))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Matcher {
    /// Exe file names, or paths relative to the folder `{install}` stands for
    /// (`game/xc2.exe`). `*` matches any characters within one name.
    #[serde(deserialize_with = "one_or_many")]
    pub exe: Vec<String>,
    /// A file or folder that must be next to the exe.
    #[serde(default)]
    pub sibling: Option<String>,
    /// Only when the launch options contain this (case-insensitive).
    #[serde(default)]
    pub args: Option<String>,
    /// Linux: program names (`dolphin-emu`, `ryujinx*.appimage`) and Flatpak
    /// app ids (`org.DolphinEmu.dolphin-emu`). `*` as in `exe`.
    #[serde(default, deserialize_with = "one_or_many")]
    pub linux: Vec<String>,
}

/// Names a Linux program goes by for `linux` patterns: its file name, an
/// AppImage's name without version (`Ryujinx-1.2.3-x64.AppImage` →
/// `ryujinx`), an EmuDeck launcher's (`launchers/ryujinx.sh` → `ryujinx`),
/// and the app id of `flatpak run <id>`.
fn linux_names(exe: &Path, args: &str) -> Vec<String> {
    let file = exe.file_name().map(|f| f.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut out = vec![file.clone()];
    if let Some(stem) = file.strip_suffix(".appimage") {
        out.push(stem.split(['-', '_', '.']).next().unwrap_or(stem).to_string());
    }
    // EmuDeck's launchers (`~/Emulation/tools/launchers/ryujinx.sh`), which
    // Steam ROM Manager's shortcuts start: by the program they launch.
    if let Some(stem) = file.strip_suffix(".sh") {
        if exe.parent().and_then(|p| p.file_name()).is_some_and(|n| n.eq_ignore_ascii_case("launchers")) {
            out.push(stem.to_string());
        }
    }
    if file == "flatpak" {
        let a = crate::util::split_args(args);
        if let Some(i) = a.iter().position(|x| x == "run") {
            if let Some(id) = a[i + 1..].iter().find(|x| !x.starts_with('-')) {
                out.push(id.to_lowercase());
            }
        }
    }
    out
}

fn one_or_many<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany {
        One(String),
        Many(Vec<String>),
    }
    Ok(match OneOrMany::deserialize(d)? {
        OneOrMany::One(s) => vec![s],
        OneOrMany::Many(v) => v,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Quiesce {
    #[serde(default)]
    pub absent: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Relocate {
    pub exe: String,
    #[serde(default)]
    pub dir_pattern: Option<String>,
    #[serde(default)]
    pub sibling: Option<String>,
}

const FILES: [(&str, &str); 3] = [
    ("builtin.yaml", include_str!("../../../adapters/builtin.yaml")),
    ("emulators.yaml", include_str!("../../../adapters/emulators.yaml")),
    ("recomplauncher.yaml", include_str!("../../../adapters/recomplauncher.yaml")),
];

/// Whether a rule that came between releases stays where a rule may: below
/// a root by name.
fn sound(a: &Adapter) -> bool {
    let patterns = a.saves.iter().chain(&a.exclude).chain(a.game_saves.values().flatten());
    !a.key.is_empty() && patterns.clone().all(|p| crate::rulepack::stays_below(p))
}

pub fn builtin() -> &'static [Adapter] {
    static CELL: crate::rulepack::Cached<Vec<Adapter>> = crate::rulepack::Cached::new();
    CELL.get(|| {
        let mut all: Vec<Adapter> = Vec::new();
        for (file, text) in FILES {
            let list: Vec<Adapter> = serde_yaml::from_str(text).unwrap_or_else(|e| panic!("adapters/{file} must be valid: {e}"));
            for mut a in crate::rulepack::entries(&format!("adapters/{file}"), sound).into_iter().chain(list) {
                if cfg!(unix) {
                    let linux = std::mem::take(&mut a.roots_linux);
                    a.roots.extend(linux);
                }
                // A generated rule never replaces a hand-written one.
                if !all.iter().any(|x| x.key == a.key) {
                    all.push(a);
                }
            }
        }
        all
    })
}

pub fn find(key: &str) -> Option<&'static Adapter> {
    builtin().iter().find(|a| a.key == key)
}

/// The rule for a RecompLauncher catalog id (`recomp--game` ids fall back
/// to the recomp).
pub fn find_recomplauncher(id: &str) -> Option<&'static Adapter> {
    let id = id.trim().to_lowercase();
    let base = id.split("--").next().unwrap_or(&id).to_string();
    for want in [&id, &base] {
        if let Some(a) = builtin().iter().find(|a| a.recomplauncher.iter().any(|r| r.eq_ignore_ascii_case(want))) {
            return Some(a);
        }
    }
    None
}

/// A rule matched to a game executable.
#[derive(Debug, Clone)]
pub struct Detected {
    pub adapter: &'static Adapter,
    /// The folder `{install}` stands for, when it is not the exe's own folder
    /// (the exe sits deeper in the release, or a launcher starts the game).
    pub install: Option<PathBuf>,
    /// Started through RecompLauncher (`recomplauncher.exe --play <id>`).
    pub via_recomplauncher: bool,
}

/// Whether the file or folder `name` (any letter case) is next to `exe`.
fn beside(exe: &Path, name: &str) -> bool {
    let Some(list) = exe.parent().and_then(|d| std::fs::read_dir(d).ok()) else { return false };
    list.flatten().any(|e| e.file_name().to_string_lossy().to_lowercase() == name.to_lowercase())
}

/// Whether `exe` is certainly not the program `a` describes, though it has
/// its name: the name is one several games' programs share
/// (`lasrecomp.exe`), and the file that tells them apart is not there. False
/// when the program itself is gone, so nothing can be said.
pub fn mistaken(a: &Adapter, exe: &Path) -> bool {
    let Some(m) = &a.matcher else { return false };
    let Some(sib) = &m.sibling else { return false };
    let name = crate::util::file_name_lower(exe);
    m.exe.iter().any(|p| p.rsplit(['\\', '/']).next().is_some_and(|p| wildcard(&p.to_lowercase(), &name)))
        && exe.is_file()
        && (!beside(exe, sib) || detect(exe).is_some_and(|d| d.key != a.key))
}

/// Guess the rule for a game executable.
pub fn detect(exe: &Path) -> Option<&'static Adapter> {
    detect_with(exe, "").map(|d| d.adapter)
}

/// Guess the rule for a game executable started with `args`.
pub fn detect_with(exe: &Path, args: &str) -> Option<Detected> {
    if let Some(d) = crate::recomplauncher::detect(exe, args) {
        return Some(d);
    }
    let comps: Vec<String> = exe.to_string_lossy().split(['\\', '/']).filter(|c| !c.is_empty()).map(str::to_lowercase).collect();
    let args_l = args.to_lowercase();
    let mut best: Option<(usize, &'static Adapter, usize)> = None;
    for a in builtin() {
        let Some(m) = &a.matcher else { continue };
        if m.args.as_ref().is_some_and(|need| !args_l.contains(&need.to_lowercase())) {
            continue;
        }
        for pat in &m.exe {
            let parts: Vec<String> = pat.split(['\\', '/']).filter(|c| !c.is_empty()).map(str::to_lowercase).collect();
            if parts.is_empty() || parts.len() > comps.len() {
                continue;
            }
            let tail = &comps[comps.len() - parts.len()..];
            if !parts.iter().zip(tail).all(|(p, c)| wildcard(p, c)) {
                continue;
            }
            if let Some(sib) = &m.sibling {
                if !beside(exe, sib) {
                    continue;
                }
            }
            // Deeper paths, exact names, and extra conditions are more specific.
            let literal: usize = parts.iter().map(|p| p.chars().filter(|&c| c != '*').count()).sum();
            let score = parts.len() * 10_000 + literal + if m.sibling.is_some() { 5_000 } else { 0 } + if m.args.is_some() { 5_000 } else { 0 };
            if best.as_ref().is_none_or(|(s, _, _)| score > *s) {
                best = Some((score, a, parts.len()));
            }
        }
    }
    if best.is_none() && cfg!(unix) {
        let names = linux_names(exe, args);
        for a in builtin() {
            let Some(m) = &a.matcher else { continue };
            if m.linux.iter().any(|p| names.iter().any(|n| wildcard(&p.to_lowercase(), n))) {
                best = Some((1, a, 1));
                break;
            }
        }
    }
    best.map(|(_, adapter, depth)| Detected {
        adapter,
        install: (depth > 1).then(|| exe.ancestors().nth(depth).map(Path::to_path_buf)).flatten(),
        via_recomplauncher: false,
    })
}

/// Which of a rule's program names `exe` has: the first one listed is the
/// one to use when an install has several (PPSSPP's 64-bit program beside
/// the 32-bit one).
pub fn program_rank(a: &Adapter, exe: &Path) -> usize {
    let name = crate::util::file_name_lower(exe);
    let list = a.matcher.as_ref().map(|m| m.exe.as_slice()).unwrap_or_default();
    list.iter().position(|pat| pat.rsplit(['\\', '/']).next().is_some_and(|p| wildcard(&p.to_lowercase(), &name))).unwrap_or(list.len())
}

/// `*` matches any run of characters; everything else literally.
fn wildcard(pattern: &str, text: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == text;
    }
    let (first, last) = (parts[0], parts[parts.len() - 1]);
    if !text.starts_with(first) || !text[first.len()..].ends_with(last) || text.len() < first.len() + last.len() {
        return false;
    }
    let mut rest = &text[first.len()..text.len() - last.len()];
    for mid in &parts[1..parts.len() - 1] {
        match rest.find(mid) {
            Some(i) => rest = &rest[i + mid.len()..],
            None => return false,
        }
    }
    true
}

/// What to show for a detected rule: the name, and for emulators which game
/// (or that the whole emulator's saves go together).
pub fn label(adapter: &Adapter, game: Option<&crate::emulators::EmuGame>) -> String {
    if !adapter.is_emulator() {
        return adapter.name.clone();
    }
    match game {
        Some(g) => crate::tr!("{}（{}）", "{} ({})", adapter.name, g.id),
        None => crate::tr!("{}（整个模拟器的存档）", "{} (whole emulator)", adapter.name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_parse() {
        let all = builtin();
        assert!(all.len() >= 100, "{}", all.len());
        assert!(find("fe-fortunes-weave").is_some());
        assert!(find("dolphin").is_some_and(Adapter::is_emulator));
        let mut keys = std::collections::HashSet::new();
        for a in all {
            assert!(keys.insert(a.key.as_str()), "duplicate key {}", a.key);
            assert!(!a.saves.is_empty() || !a.game_saves.is_empty(), "{} has no saves", a.key);
            for p in a.saves.iter().chain(a.game_saves.values().flatten()).chain(&a.exclude) {
                let (root, _) = crate::spec::split_pattern(p).unwrap_or_else(|e| panic!("{}: {e}", a.key));
                let known = ["install", "home", "appdata", "localappdata", "documents"].contains(&root.as_str())
                    || a.roots.contains_key(&root)
                    || (a.game_id.as_deref() == Some("switch") && crate::switch::is_root_template(&root));
                assert!(known, "{}: unknown root {{{root}}} in {p}", a.key);
            }
            if a.is_emulator() {
                assert!(a.matcher.is_some(), "{}", a.key);
            }
        }
    }

    #[test]
    fn linux_program_names() {
        assert_eq!(linux_names(Path::new("/opt/Ryujinx-1.2.3-x64.AppImage"), ""), vec!["ryujinx-1.2.3-x64.appimage".to_string(), "ryujinx".into()]);
        assert_eq!(linux_names(Path::new("/home/deck/Emulation/tools/launchers/ryujinx.sh"), ""), vec!["ryujinx.sh".to_string(), "ryujinx".into()]);
        assert_eq!(linux_names(Path::new("/home/deck/scripts/ryujinx.sh"), ""), vec!["ryujinx.sh".to_string()]);
        assert_eq!(
            linux_names(Path::new("/usr/bin/flatpak"), "run --branch=stable org.DolphinEmu.dolphin-emu -e /roms/x.iso")[1],
            "org.dolphinemu.dolphin-emu"
        );
        assert!(builtin().iter().any(|a| a.matcher.as_ref().is_some_and(|m| !m.linux.is_empty())));
    }

    #[test]
    fn wildcards() {
        assert!(wildcard("duckstation*.exe", "duckstation-qt-x64-releaseltcg.exe"));
        assert!(wildcard("*.exe", "a.exe"));
        assert!(wildcard("a*b*c", "aXXbYYc"));
        assert!(!wildcard("a*b*c", "aXXcYYb"));
        assert!(!wildcard("ab*ba", "aba"));
        assert!(wildcard("dolphin.exe", "dolphin.exe"));
    }

    /// Several recompilations of different games name their program
    /// `lasrecomp.exe`: the file beside it says which game it is.
    #[test]
    fn programs_of_one_name_are_told_apart() {
        let tmp = tempfile::tempdir().unwrap();
        let install = |name: &str, beside: &[&str]| {
            let dir = tmp.path().join(name);
            std::fs::create_dir_all(&dir).unwrap();
            for b in beside {
                match b.strip_suffix('/') {
                    Some(d) => std::fs::create_dir_all(dir.join(d)).unwrap(),
                    None => std::fs::write(dir.join(b), "x").unwrap(),
                }
            }
            std::fs::write(dir.join("lasrecomp.exe"), "MZ").unwrap();
            dir.join("lasrecomp.exe")
        };
        let key = |exe: &Path| detect(exe).map(|a| a.key.as_str());
        let za = install("ZA Recomp", &["za-default.ini", "lasgen/"]);
        let las = install("LAS Recomp", &["rando-gen/", "lasgen/"]);
        let arceus = install("Arceuszada", &["za-default.ini", "recompilar_arceus.bat"]);
        let kirby = install("DreamstarRecomp", &["zig/"]);
        assert_eq!(key(&za), Some("pokez-arecomp"));
        assert_eq!(key(&las), Some("lasrecomp"));
        assert_eq!(key(&arceus), Some("arceuszada"));
        assert_eq!(key(&kirby), None, "a game no rule is for");

        // Added as Z-A by an earlier version, which went by the name alone.
        let z = find("pokez-arecomp").unwrap();
        assert!(!mistaken(z, &za));
        assert!(mistaken(z, &las) && mistaken(z, &arceus) && mistaken(z, &kirby));
        assert!(!mistaken(z, &tmp.path().join("gone").join("lasrecomp.exe")), "nothing to go by");
        assert!(!mistaken(z, Path::new("recomplauncher.exe")));
        assert!(!mistaken(find("mhgurecomp").unwrap(), &las));

        // So is `totk.exe`: Tera Recomp (Pokémon Scarlet and Violet) comes
        // from the Tears of the Kingdom one and kept its program's name.
        let totk = |name: &str, beside: &[&str]| {
            let dir = tmp.path().join(name).join("game");
            for b in beside {
                std::fs::create_dir_all(dir.join(b)).unwrap();
            }
            std::fs::write(dir.join("totk.exe"), "MZ").unwrap();
            dir.join("totk.exe")
        };
        let zelda = totk("TotK Recomp", &["profile", "build-kit"]);
        let pokemon = totk("Tera Recomp", &["profile"]);
        assert_eq!(key(&zelda), Some("totk-pc-recomp"));
        assert_eq!(key(&pokemon), Some("tera-recomp"));
        assert!(mistaken(find("totk-pc-recomp").unwrap(), &pokemon));
    }

    #[test]
    fn detects_by_exe_name_and_path() {
        let a = detect(Path::new(r"D:\Games\fefw-recomp-1.2\fefw.exe")).unwrap();
        assert_eq!(a.key, "fe-fortunes-weave");
        let d = detect_with(Path::new(r"D:\Emu\Dolphin-x64\Dolphin.exe"), "-e \"D:\\ROMs\\x.iso\"").unwrap();
        assert_eq!(d.adapter.key, "dolphin");
        assert!(d.install.is_none());
        assert!(detect(Path::new(r"C:\Games\Unknown\game.exe")).is_none());
        // A nested exe: `{install}` is the release folder, not the exe's.
        let nested = builtin()
            .iter()
            .find_map(|a| {
                let m = a.matcher.as_ref()?;
                m.exe.iter().find(|e| e.contains('/') && !e.contains('*')).map(|e| (a, e.clone()))
            })
            .expect("some generated rule has a nested exe");
        let release = PathBuf::from(if cfg!(windows) { r"E:\Recomps\Release" } else { "/mnt/e/Recomps/Release" });
        let exe = release.join(crate::util::native_sep(&nested.1));
        let d = detect_with(&exe, "").unwrap();
        assert_eq!(d.install.as_deref(), Some(release.as_path()), "{}", nested.0.key);
    }

    #[test]
    fn launch_options_pick_the_rule() {
        let jak2 = detect_with(Path::new(r"C:\OpenGOAL\versions\official\v0.2\gk.exe"), "--game jak2 -boot").unwrap();
        assert_eq!(jak2.adapter.key, "opengoal-jak2");
        let jak1 = detect_with(Path::new(r"C:\OpenGOAL\versions\official\v0.2\gk.exe"), "-boot").unwrap();
        assert_eq!(jak1.adapter.key, "opengoal-jak1");
    }
}
