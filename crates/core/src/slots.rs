//! Which save slot of another platform a save file goes to, when the file
//! names don't say ([`crate::transfer`]). Unreal Engine games keep one file
//! per slot on Steam, Epic and GOG and one container per slot in the Xbox
//! app, often under other names; the save game class in each file's header
//! ([`crate::gvas`]) is the same on both. A file goes to the slot of the
//! same class; among several of one class the names decide (the same
//! numbers, then the most alike), and what they can't decide is left to the
//! user ([`Found::Ambiguous`]).

use serde::Serialize;
use ts_rs::TS;

/// How a source file found where it goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "MatchBy")]
pub enum By {
    /// The same save layout: copied as it is.
    Same,
    /// The game's cross-platform rule (`rules/games/`, `xbox-saves.yaml`).
    Rule,
    /// The same file name.
    Name,
    /// The same Unreal save game class ([`crate::gvas`]).
    Class,
    /// The user chose it.
    Picked,
    /// The target has no such file: added beside its saves.
    New,
}

/// A save file or slot as the matching sees it.
#[derive(Debug, Clone, Copy)]
pub struct Item<'a> {
    /// Its path or name; only the last part counts.
    pub name: &'a str,
    /// Its save game class, when it is a GVAS file.
    pub class: Option<&'a str>,
}

/// Where [`by_class`] puts a source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    Paired(usize),
    /// Several slots fit equally well: the user picks one of these.
    Ambiguous(Vec<usize>),
    /// No slot of its class (or none left).
    None,
}

/// Files the stores keep beside the saves, never a save themselves.
pub fn store_file(name: &str) -> bool {
    let last = name.rsplit(['/', '\\']).next().unwrap_or(name).to_ascii_lowercase();
    matches!(last.as_str(), "steam_autocloud.vdf" | "desktop.ini" | "thumbs.db" | ".ds_store")
}

/// The last part of a path without its extension, lowercase.
pub fn stem(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let s = match last.rsplit_once('.') {
        Some((s, _)) if !s.is_empty() => s,
        _ => last,
    };
    s.to_lowercase()
}

fn numbers(s: &str) -> Vec<u64> {
    s.split(|c: char| !c.is_ascii_digit()).filter(|p| !p.is_empty()).filter_map(|p| p.parse().ok()).collect()
}

fn lcs(a: &[char], b: &[char]) -> usize {
    let mut prev = vec![0usize; b.len() + 1];
    for x in a {
        let mut cur = vec![0usize; b.len() + 1];
        for (j, y) in b.iter().enumerate() {
            cur[j + 1] = if x == y { prev[j] + 1 } else { prev[j + 1].max(cur[j]) };
        }
        prev = cur;
    }
    prev[b.len()]
}

/// How alike two names are: the same numbers count most (`Slot1` and
/// `Save_1`), different ones against; then the share of letters in common.
pub fn score(a: &str, b: &str) -> i64 {
    let (a, b) = (stem(a), stem(b));
    let (na, nb) = (numbers(&a), numbers(&b));
    let digits = match (na.is_empty(), nb.is_empty()) {
        (false, false) if na == nb => 100,
        (false, false) => -100,
        _ => 0,
    };
    let (ca, cb): (Vec<char>, Vec<char>) = (a.chars().filter(|c| c.is_alphabetic()).collect(), b.chars().filter(|c| c.is_alphabetic()).collect());
    let total = ca.len() + cb.len();
    let alike = (lcs(&ca, &cb) * 100).checked_div(total).unwrap_or(0) as i64;
    digits + alike
}

/// For each source, the slot of the same save class (see the module's
/// notes). Sources and slots without a class aren't matched.
pub fn by_class(srcs: &[Item], slots: &[Item]) -> Vec<Found> {
    let mut out = vec![Found::None; srcs.len()];
    let mut classes: Vec<&str> = srcs.iter().filter_map(|s| s.class).collect();
    classes.sort_unstable();
    classes.dedup();
    for class in classes {
        let mut s: Vec<usize> = (0..srcs.len()).filter(|&i| srcs[i].class == Some(class)).collect();
        let mut t: Vec<usize> = (0..slots.len()).filter(|&j| slots[j].class == Some(class)).collect();
        // Pairs each the other's one best, until none is left.
        loop {
            if s.is_empty() || t.is_empty() {
                break;
            }
            if s.len() == 1 && t.len() == 1 {
                out[s[0]] = Found::Paired(t[0]);
                s.clear();
                t.clear();
                break;
            }
            let best_of = |i: usize, among: &[usize], f: &dyn Fn(usize, usize) -> i64| -> Option<usize> {
                let scores: Vec<(usize, i64)> = among.iter().map(|&j| (j, f(i, j))).collect();
                let top = scores.iter().map(|(_, v)| *v).max()?;
                let mut at = scores.iter().filter(|(_, v)| *v == top);
                let first = at.next()?.0;
                at.next().is_none().then_some(first)
            };
            let sc = |i: usize, j: usize| score(srcs[i].name, slots[j].name);
            let rev = |j: usize, i: usize| score(srcs[i].name, slots[j].name);
            let pairs: Vec<(usize, usize)> =
                s.iter().filter_map(|&i| best_of(i, &t, &sc).filter(|&j| best_of(j, &s, &rev) == Some(i)).map(|j| (i, j))).collect();
            if pairs.is_empty() {
                break;
            }
            for (i, j) in pairs {
                out[i] = Found::Paired(j);
                s.retain(|&x| x != i);
                t.retain(|&x| x != j);
            }
        }
        for i in s {
            out[i] = if t.is_empty() { Found::None } else { Found::Ambiguous(t.clone()) };
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn it<'a>(name: &'a str, class: &'a str) -> Item<'a> {
        Item { name, class: Some(class) }
    }

    #[test]
    fn pairs_one_of_each_class() {
        // Denshattack!: Steam's files and the Xbox version's containers.
        let srcs =
            [it("DA_Main_RELEASE.sav", "Densha_SaveGame_C"), it("DA_Settings_RELEASE.sav", "Densha_SaveSettings_C"), Item { name: "notes.txt", class: None }];
        let slots = [it("DA_Settings_PD_1", "Densha_SaveSettings_C"), it("DA_MS7", "Densha_SaveGame_C"), it("DA_Screenshots", "Densha_SaveScreenshots_C")];
        assert_eq!(by_class(&srcs, &slots), vec![Found::Paired(1), Found::Paired(0), Found::None]);
    }

    #[test]
    fn numbers_and_names_decide_among_several() {
        let srcs = [it("Slot2.sav", "S"), it("Slot1.sav", "S")];
        let slots = [it("SaveSlot_1", "S"), it("SaveSlot_2", "S")];
        assert_eq!(by_class(&srcs, &slots), vec![Found::Paired(1), Found::Paired(0)]);
        // One left over: the slot the other didn't take.
        let srcs = [it("Profile.sav", "S"), it("Slot1.sav", "S")];
        assert_eq!(by_class(&srcs, &slots[..1]), vec![Found::None, Found::Paired(0)]);
        // Nothing tells two slots apart: the user picks.
        let srcs = [it("DA_Main_RELEASE.sav", "S")];
        let slots = [it("DA_MS7", "S"), it("DA_MS8", "S")];
        assert_eq!(by_class(&srcs, &slots), vec![Found::Ambiguous(vec![0, 1])]);
        let srcs = [it("A.sav", "S"), it("B.sav", "S")];
        let slots = [it("X", "S"), it("Y", "S")];
        assert_eq!(by_class(&srcs, &slots), vec![Found::Ambiguous(vec![0, 1]), Found::Ambiguous(vec![0, 1])]);
    }

    #[test]
    fn names() {
        assert_eq!(stem("Saves/DA_Main.sav"), "da_main");
        assert_eq!(stem(".hidden"), ".hidden");
        assert!(score("Slot1", "save_1") > score("Slot1", "save_2"));
        assert!(store_file("x/steam_autocloud.vdf"));
        assert!(!store_file("save.vdf"));
    }
}
