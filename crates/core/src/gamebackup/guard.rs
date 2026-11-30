//! What a game backup never takes, whatever the rules or the user's choices
//! say: console keys, firmware, BIOS and the console's own storage. They are
//! tied to one console, the user can always dump them again from it, and a
//! backup of a game is about the game, not the console.
//!
//! Applied to every part of every backup (program, game files, settings,
//! whole folder). For games an emulator runs it also leaves out folders that
//! hold keys and system files, and everything the rule lists as `firmware`.

use crate::adapters::Adapter;
use crate::spec;
use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Files that hold console keys or a console's BIOS, by name, anywhere.
const KEY_FILES: &[&str] = &[
    "**/prod.keys",
    "**/title.keys",
    "**/dev.keys",
    "**/console.keys",
    "**/aes_keys.txt",
    "**/seeddb.bin",
    "**/boot9.bin",
    "**/boot11.bin",
    "**/movable.sed",
    "**/otp.bin",
    "**/secret_sector.bin",
    "**/key_retail.bin",
    "**/scph*.bin",
];

/// Games an emulator runs: folders that hold keys, firmware, BIOS or the
/// console's system storage, at any depth.
const EMULATOR_DIRS: &[&str] = &["**/keys/**", "**/sysdata/**", "**/nand/system/**", "**/bis/system/**", "**/bios/**", "**/dev_flash/**", "**/sys_modules/**"];

/// Tells whether a file may go into a game backup.
pub struct Guard {
    set: GlobSet,
}

fn glob(pattern: &str) -> Option<globset::Glob> {
    GlobBuilder::new(pattern).case_insensitive(true).literal_separator(true).build().ok()
}

/// A path as the patterns see it: `/` between folders.
fn slashed(p: &Path) -> String {
    spec::normalize(p).to_string_lossy().replace('\\', "/")
}

impl Guard {
    /// The guard for a game: key files for every game; for an emulator's
    /// games also the folders above and the rule's `firmware` patterns,
    /// resolved against this PC's `roots`.
    pub fn new(adapter: Option<&Adapter>, roots: &BTreeMap<String, PathBuf>) -> Guard {
        let mut b = GlobSetBuilder::new();
        let mut patterns: Vec<String> = KEY_FILES.iter().map(|s| s.to_string()).collect();
        if let Some(a) = adapter.filter(|a| a.is_emulator()) {
            patterns.extend(EMULATOR_DIRS.iter().map(|s| s.to_string()));
            for t in &a.firmware {
                let Ok((name, rest)) = spec::split_pattern(t) else { continue };
                let Some(root) = spec::resolve_root_name(&name, roots) else { continue };
                let base = globset::escape(&slashed(&root));
                let rest = rest.trim_matches('/');
                if rest.is_empty() {
                    patterns.push(format!("{base}/**"));
                } else {
                    patterns.push(format!("{base}/{rest}"));
                    patterns.push(format!("{base}/{rest}/**"));
                }
            }
        }
        for p in &patterns {
            if let Some(g) = glob(p) {
                b.add(g);
            }
        }
        Guard { set: b.build().unwrap_or_else(|_| GlobSet::empty()) }
    }

    /// True when `path` must never be backed up.
    pub fn denies(&self, path: &Path) -> bool {
        self.set.is_match(slashed(path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_never_backed_up_for_any_game() {
        let g = Guard::new(None, &BTreeMap::new());
        let p = crate::util::test_path;
        assert!(g.denies(&p("D:\\Games\\Eden\\user\\keys\\prod.keys")));
        assert!(g.denies(&p("D:\\ROMs\\Switch\\title.keys")));
        assert!(g.denies(&p("D:\\Emu\\bios\\SCPH-70012.BIN")));
        assert!(g.denies(&p("D:\\Emu\\user\\sysdata\\aes_keys.txt")));
        assert!(!g.denies(&p("D:\\Games\\Game\\keys\\binds.cfg")), "folders only for emulators");
        assert!(!g.denies(&p("D:\\Games\\Game\\game.exe")));
    }

    #[test]
    fn emulators_also_leave_out_system_folders_and_their_firmware() {
        let a = crate::adapters::find("dolphin").unwrap();
        let p = crate::util::test_path;
        let roots = BTreeMap::from([("emu".to_string(), p("D:\\Dolphin\\User"))]);
        let g = Guard::new(Some(a), &roots);
        assert!(g.denies(&p("D:\\Dolphin\\User\\Wii\\title\\00000001\\00000002\\content\\title.tmd")));
        assert!(g.denies(&p("D:\\Dolphin\\User\\GC\\USA\\IPL.bin")));
        assert!(g.denies(&p("D:\\Eden\\user\\nand\\system\\Contents\\registered\\a.nca")));
        assert!(g.denies(&p("D:\\PCSX2\\bios\\ps2.bin")));
        assert!(!g.denies(&p("D:\\Dolphin\\User\\Wii\\title\\00010000\\52534245\\data\\banner.bin")));
        assert!(!g.denies(&p("D:\\ROMs\\Wii\\game.rvz")));
    }
}
