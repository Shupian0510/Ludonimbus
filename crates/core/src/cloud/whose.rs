//! Which version of a game is which, and which of two leaves a line they
//! share. Nothing here reads or writes anything: every rule the rest goes by
//! is one function with its table of cases below.

use super::v2::{self, GameRecord, Line, VersionAt, WasOn, Who};
use super::{upgrade, CloudGame};
use crate::bind;
use crate::config::GameEntry;
use crate::{snapshot, spec};
use std::collections::{BTreeMap, BTreeSet};

/// What two versions of one game are to each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kin {
    /// One and the same: they go by one history by themselves.
    Same,
    /// Another store's (or another emulator's) that keeps the same files:
    /// either can use the other's, once the user turns it on.
    Files,
    /// One of them was added by hand and nothing says what it is: the user
    /// tells.
    Unclear,
    /// Other files, or another format. A rule may convert between them.
    Other,
}

/// A kind of install that says which version it is. `pc` is any program a
/// user added by hand.
fn is_known(kind: &str) -> bool {
    !kind.is_empty() && kind != "pc"
}

fn is_beside(place: &str) -> bool {
    place == "install" || place.starts_with("install/")
}

/// The names of folders that mean the same on every PC.
const COMMON: [&str; 7] = ["install", "appdata", "localappdata", "documents", "xdgconfig", "xdgdata", "savedgames"];

/// Where the saves of `game` are, by every name other devices may know the
/// folder by: the save rule's own, and the common one of the folder it
/// really is (`{data}` of a rule may be `{localappdata}` here).
fn places(game: &GameEntry) -> Vec<String> {
    let bare = GameEntry { folders_here: Vec::new(), bind: Vec::new(), ..game.clone() };
    let mut out = snapshot::bases_here(&bare);
    let roots = spec::resolve_roots(&bare, &spec::effective(&bare)).unwrap_or_default();
    let common: BTreeMap<String, std::path::PathBuf> = roots.iter().filter(|(name, _)| COMMON.contains(&name.as_str())).map(|(n, p)| (n.clone(), p.clone())).collect();
    for base in out.clone() {
        let (root, rest) = base.split_once('/').unwrap_or((&base, ""));
        if COMMON.contains(&root) {
            continue;
        }
        let Some(dir) = spec::resolve_root_name(root, &roots) else { continue };
        let named = spec::tokenize(&dir.join(rest), &common);
        if !named.starts_with("abs/") && !named.starts_with("drive-") && !out.contains(&named) {
            out.push(named);
        }
    }
    out.sort();
    out
}

impl Who {
    pub fn of(game: &GameEntry) -> Who {
        let def = CloudGame::from(game);
        let format = upgrade::line_format(&def);
        let program = game.exe.as_deref().and_then(std::path::Path::file_name).map(|n| n.to_string_lossy().to_lowercase());
        Who {
            kind: upgrade::line_kind(game),
            def: upgrade::line_def(&def),
            program: program.filter(|_| format == "pc").unwrap_or_default(),
            places: if format == "nx" { Vec::new() } else { places(game) },
            had: Vec::new(),
            format,
        }
    }

    /// Whether `game` is what this was made of, but for where the folders are
    /// on this device.
    pub fn is_still(&self, game: &GameEntry) -> bool {
        let def = CloudGame::from(game);
        self.is_kind_of(game) && self.def == upgrade::line_def(&def)
    }

    /// `game` runs on the same kind of install and keeps the same format,
    /// whatever folder it uses.
    pub fn is_kind_of(&self, game: &GameEntry) -> bool {
        self.format == upgrade::line_format(&CloudGame::from(game)) && self.kind == upgrade::line_kind(game)
    }

    /// The version here now, which this device knew as `before`.
    pub fn after(mut self, before: &Who) -> Who {
        let known = |x: &String| self.places.contains(x);
        let mut had: Vec<String> = before.had.iter().chain(&before.places).filter(|p| !known(p)).cloned().collect();
        had.sort();
        had.dedup();
        self.had = had;
        self
    }

    /// What a line of the card says about the version that began it.
    pub fn of_line(line: &Line) -> Who {
        Who { format: line.format.clone(), kind: line.kind.clone().unwrap_or_default(), def: line.def.clone().unwrap_or_default(), ..Who::default() }
    }

    /// All its saves are in the program's own folder: a name every program
    /// may use, which says nothing without the program.
    pub fn beside(&self) -> bool {
        !self.places.is_empty() && self.places.iter().all(|p| is_beside(p))
    }

    /// Its program, where only that tells it from another version.
    pub fn mark(&self) -> &str {
        if self.beside() { &self.program } else { "" }
    }

    /// The name of the history it begins. Installs of one version arrive at
    /// the same one without asking each other.
    pub fn id(&self) -> String {
        format!("{}|{}|{}", self.kind, self.def, self.mark())
    }

    /// The very same version, whatever a user calls its folders.
    pub fn is(&self, other: &Who) -> bool {
        self.format == other.format && self.id() == other.id()
    }

    /// The id of the record of a line of its own, beside the record `key`
    /// that another version has.
    pub fn record(&self, key: &str) -> String {
        let hash = blake3::hash(format!("{}\0{}", self.format, self.id()).as_bytes()).to_hex();
        format!("{key}--{}-{}", self.kind.rsplit(':').next().filter(|k| !k.is_empty()).unwrap_or("pc"), &hash[..6])
    }
}

/// Whether the two keep saves in the same place. None: one doesn't say.
fn meet(a: &Who, b: &Who) -> Option<bool> {
    let all = |w: &Who| -> Vec<String> { w.places.iter().chain(&w.had).cloned().collect() };
    let (at_a, at_b) = (all(a), all(b));
    if at_a.is_empty() || at_b.is_empty() {
        // The same rule is the same place; the program's own folder is only
        // that with the same program, and here nobody says which.
        let rule = !a.def.is_empty() && a.def == b.def;
        return (rule && !a.beside() && !b.beside()).then_some(true);
    }
    let one_program = !a.program.is_empty() && a.program == b.program;
    let same = |x: &String, y: &String| (bind::is_within(x, y) || bind::is_within(y, x)) && (one_program || !is_beside(x) && !is_beside(y));
    Some(at_a.iter().any(|x| at_b.iter().any(|y| same(x, y))))
}

pub fn kin(a: &Who, b: &Who) -> Kin {
    let known = is_known(&a.kind) && is_known(&b.kind);
    // A Switch game's saves have one name wherever it runs.
    if a.format == "nx" && b.format == "nx" {
        return match a.def == b.def {
            false => Kin::Other,
            true if known && a.kind != b.kind => Kin::Files,
            true => Kin::Same,
        };
    }
    if a.format == b.format && known && a.kind == b.kind {
        return Kin::Same;
    }
    match meet(a, b) {
        Some(true) if known => Kin::Files,
        Some(true) => Kin::Same,
        // An emulator or a recompilation has a format of its own: the files
        // are in no place both use, so they are other files.
        _ if known || a.format != b.format => Kin::Other,
        _ => Kin::Unclear,
    }
}

/// What a card says of the version `me`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Listed<'a> {
    One(&'a VersionAt),
    /// Versions of several histories could be it.
    Several,
    No,
}

impl Listed<'_> {
    /// The same, when that is on the line in `dir` for good.
    pub fn on(self, dir: &str) -> Self {
        match self {
            Listed::One(v) if v.line == dir => self,
            _ => Listed::No,
        }
    }
}

/// The entry of `me` among the versions of a card: its own, else the one of
/// a version that is the same by what the two say.
pub fn listed<'a>(versions: &'a [VersionAt], me: &Who) -> Listed<'a> {
    if let Some(own) = versions.iter().find(|v| v.who.is(me)) {
        return Listed::One(own);
    }
    let same: Vec<&VersionAt> = versions.iter().filter(|v| kin(&v.who, me) == Kin::Same).collect();
    match same.first() {
        None => Listed::No,
        Some(first) if same.iter().all(|v| v.history == first.history) => Listed::One(first),
        Some(_) => Listed::Several,
    }
}

/// The version whose history the line in the folder `dir` is: of all that
/// say they are on it for good the one that came first. Every device
/// arrives at the same answer from the same card.
pub fn owner_of<'a>(versions: &'a [VersionAt], dir: &str) -> Option<&'a VersionAt> {
    versions.iter().filter(|v| v.line == dir).min_by(|a, b| a.since.cmp(&b.since).then_with(|| a.history.cmp(&b.history)))
}

/// Who goes when versions whose saves don't fit each other are on one line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Go {
    Stay,
    Leave,
    /// Neither can: both read the line as themselves until one can.
    Wait,
}

/// `old_mine`, `old_theirs`: devices of this version, and of the others, are
/// on the line with a Ludonimbus that can't go anywhere. They stay with the
/// line, so the version without any leaves. `mine`: this version's saves
/// were there first.
pub fn who_goes(old_mine: bool, old_theirs: bool, mine: bool) -> Go {
    match (old_mine, old_theirs) {
        (true, true) => Go::Wait,
        (true, false) => Go::Stay,
        (false, true) => Go::Leave,
        (false, false) if mine => Go::Stay,
        (false, false) => Go::Leave,
    }
}

/// One save on a line against the one it was made on.
#[derive(Debug, Clone, Default)]
pub struct Step {
    pub device: String,
    /// It is the first that device put on the line.
    pub first: bool,
    /// The files that are new or have changed, and whether they are new.
    pub changed: Vec<(String, bool)>,
}

/// What two programs that keep their saves beside themselves have in common,
/// by the files each of them wrote itself. The names in the folder don't say
/// it: a sync may have put them there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wrote {
    /// One wrote a file that is the other's, too.
    TheSame,
    /// Only files with names that look alike.
    Alike,
    /// Each only its own, and those look different.
    Others,
    /// One of them hasn't written enough to tell.
    Unknown,
}

/// The names of `paths`, and what kinds of files they are.
pub fn names<'a>(paths: impl IntoIterator<Item = &'a String>) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for p in paths {
        let name = p.rsplit('/').next().unwrap_or(p).to_lowercase();
        if let Some((_, ext)) = name.rsplit_once('.') {
            out.insert(format!("*.{ext}"));
        }
        out.insert(name);
    }
    out
}

/// What the programs on the devices `a` and `b` have in common, by `steps` of
/// the line both are on.
pub fn wrote(steps: &[Step], a: &str, b: &str) -> Wrote {
    let of = |d: &str| -> BTreeMap<String, (usize, bool)> {
        let mut out: BTreeMap<String, (usize, bool)> = BTreeMap::new();
        for (path, is_new) in steps.iter().filter(|s| s.device == d).flat_map(|s| &s.changed) {
            let (times, made) = out.entry(path.to_lowercase()).or_default();
            *times += 1;
            *made |= is_new;
        }
        out
    };
    let (mine, theirs) = (of(a), of(b));
    let made_by_a_third = |path: &str| steps.iter().any(|s| s.device != a && s.device != b && s.changed.iter().any(|(p, is_new)| *is_new && p.eq_ignore_ascii_case(path)));
    // What was there before a device's first save is from the others.
    let over_theirs = steps.iter().filter(|s| s.first && (s.device == a || s.device == b)).flat_map(|s| &s.changed).any(|(p, is_new)| !is_new && !made_by_a_third(p));
    if over_theirs || mine.keys().any(|p| theirs.contains_key(p)) {
        return Wrote::TheSame;
    }
    if mine.is_empty() || theirs.is_empty() {
        return Wrote::Unknown;
    }
    if !names(mine.keys()).is_disjoint(&names(theirs.keys())) {
        return Wrote::Alike;
    }
    // Settings a program writes when it starts are no save yet: one time only
    // counts for a file the program made.
    let enough = |files: &BTreeMap<String, (usize, bool)>| files.values().any(|(times, made)| *made || *times > 1);
    if enough(&mine) && enough(&theirs) { Wrote::Others } else { Wrote::Unknown }
}

/// Why a version keeps a line of its own beside the line of `other`, for
/// the game page. `rule`: the game's rule converts between the two.
pub fn why(me: &Who, other: &Who, rule: bool) -> &'static str {
    match kin(me, other) {
        _ if rule => "converts",
        Kin::Files => "store",
        Kin::Same | Kin::Unclear => "unclear",
        Kin::Other => "other",
    }
}

/// Whether nothing that two versions say of themselves tells if they keep the
/// same files: both have them beside a program, and those have other names.
pub fn is_open(a: &Who, b: &Who) -> bool {
    a.format == b.format && a.beside() && b.beside() && !matches!(kin(a, b), Kin::Same | Kin::Files)
}

/// What an entry says counts for: found out, by default, not settled yet.
fn weight(v: &VersionAt) -> u8 {
    match (v.line.is_empty(), v.basis.as_str()) {
        (true, _) => 0,
        (false, v2::DEFAULT) => 1,
        (false, _) => 2,
    }
}

/// Add to `list` what `more` says. Two devices may have written an entry for
/// one version at the same time: the one that says more stays, then the one
/// changed more often, then the later one.
pub fn add_versions(list: &mut Vec<VersionAt>, more: &[VersionAt]) {
    let order = |v: &VersionAt| (weight(v), v.turn, v.since);
    for v in more {
        match list.iter_mut().find(|m| m.who.is(&v.who)) {
            Some(mine) if order(mine) < order(v) => *mine = v.clone(),
            Some(_) => {}
            None => list.push(v.clone()),
        }
    }
}

/// `next` for a version the card had at `before`: the lines it has been on stay
/// known, so its older saves can be shown.
pub fn goes_on(before: Option<&VersionAt>, mut next: VersionAt) -> VersionAt {
    let Some(before) = before else { return next };
    let left = Some(&before.line).filter(|l| !l.is_empty()).map(|l| WasOn { line: l.clone(), history: before.history.clone(), until: next.since });
    let mut was: Vec<WasOn> = Vec::new();
    for w in before.was.iter().cloned().chain(left).chain(next.was.drain(..)) {
        was.retain(|x| x.line != w.line);
        was.push(w);
    }
    was.retain(|w| w.line != next.line);
    next.was = was;
    next
}

/// Write the entry of one version, in place of what the card said of it.
pub fn put(card: &mut GameRecord, mut entry: VersionAt) {
    if let Some(old) = card.versions.iter().find(|v| v.who.is(&entry.who)) {
        entry.turn = old.turn + 1;
        if (&old.line, &old.at, &old.history) == (&entry.line, &entry.at, &entry.history) {
            entry.since = old.since;
        }
    }
    card.versions.retain(|v| !v.who.is(&entry.who));
    card.versions.push(entry);
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};

    #[test]
    fn what_two_programs_have_in_common_goes_by_the_files_each_wrote_itself() {
        // The device, whether it is its first save there, the files it made and the ones it changed.
        let step = |device: &str, first: bool, made: &[&str], changed: &[&str]| Step {
            device: device.into(),
            first,
            changed: made.iter().map(|p| (p.to_string(), true)).chain(changed.iter().map(|p| (p.to_string(), false))).collect(),
        };
        let (a1, a2) = (step("a", true, &["install/Saves/ct.dat"], &[]), step("a", false, &[], &["install/Saves/ct.dat"]));
        for (steps, is) in [
            // Another emulator went on with the same file.
            (vec![step("a", true, &["install/Saves/CT.srm"], &[]), step("b", true, &[], &["install/saves/ct.srm"])], Wrote::TheSame),
            // The ones that made it are long gone from the line.
            (vec![step("a", false, &[], &["install/Saves/1.dat"]), step("b", false, &[], &["install/Saves/1.dat", "install/Saves/2.dat"])], Wrote::TheSame),
            // It only started once: its settings are the ones the others had.
            (vec![a2.clone(), step("b", true, &[], &["install/Saves/set.ini"])], Wrote::TheSame),
            // It was sent the file and never touched it.
            (vec![a1.clone(), a2.clone()], Wrote::Unknown),
            (vec![a1.clone(), step("b", true, &["install/Saves/CT.srm"], &[])], Wrote::Others),
            (vec![a1.clone(), step("b", true, &["install/Saves/CT.srm"], &[]), a2.clone(), step("b", false, &[], &["install/Saves/CT.srm"])], Wrote::Others),
            // Once, and nobody knows who made it.
            (vec![a2.clone(), a2.clone(), step("b", false, &[], &["install/Saves/CT.srm"])], Wrote::Unknown),
            (vec![a2.clone(), a2.clone(), step("b", false, &[], &["install/Saves/CT.srm"]), step("b", false, &[], &["install/Saves/CT.srm"])], Wrote::Others),
            (vec![a1.clone(), step("b", true, &["install/Saves/other.dat"], &[])], Wrote::Alike),
            // It went on with a third one's file, not with this one's.
            (vec![a1.clone(), step("c", true, &["install/Saves/CT.srm"], &[]), step("b", true, &[], &["install/Saves/CT.srm"]), step("b", false, &[], &["install/Saves/CT.srm"])], Wrote::Others),
        ] {
            assert_eq!(wrote(&steps, "a", "b"), is, "{steps:?}");
            assert_eq!(wrote(&steps, "b", "a"), is, "{steps:?}");
        }
    }

    #[test]
    fn a_version_that_moves_keeps_every_line_it_has_been_on_once() {
        let at = |line: &str, history: &str, day: u32| VersionAt { who: who("gog", "b", "ct.exe", &[]), line: line.into(), history: history.into(), since: Utc.with_ymd_and_hms(2026, 1, day, 0, 0, 0).unwrap(), ..VersionAt::default() };
        let lines = |v: &VersionAt| v.was.iter().map(|w| format!("{}:{}", w.line, w.history)).collect::<Vec<_>>();
        // New to the card.
        assert!(goes_on(None, at("shared", "gog", 1)).was.is_empty());
        // By default on its own, then found on the shared one, then on its own again.
        let shared = goes_on(Some(&at("own", "gog", 1)), at("shared", "steam", 2));
        assert_eq!(lines(&shared), ["own:gog"]);
        let own = goes_on(Some(&shared), at("own", "gog", 3));
        assert_eq!(lines(&own), ["shared:steam"], "the line it is on isn't one it has been on");
        // One that waits is on no line for good: what it had is kept.
        let waits = goes_on(Some(&own), at("", "gog", 4));
        assert_eq!(lines(&waits), ["shared:steam", "own:gog"]);
        assert_eq!(lines(&goes_on(Some(&waits), at("third", "gog", 5))), ["shared:steam", "own:gog"]);
    }

    fn who(kind: &str, def: &str, program: &str, places: &[&str]) -> Who {
        let format = match kind.split(':').next() {
            Some("emu" | "recomp") => format!("adapter:{}", kind.split(':').nth(1).unwrap()),
            _ => "pc".to_string(),
        };
        Who { format, kind: kind.into(), def: def.into(), program: program.into(), places: places.iter().map(|p| p.to_string()).collect(), had: Vec::new() }
    }

    #[test]
    fn versions_are_told_apart_by_what_they_are_and_where_their_saves_are() {
        let steam = who("steam", "a", "ct.exe", &["appdata/CT"]);
        let gog = who("gog", "b", "ct.exe", &["appdata/CT"]);
        let hand = who("pc", "a", "ct.exe", &["appdata/CT"]);
        let elsewhere = who("pc", "c", "ct.exe", &["install/Saves"]);
        let snes = who("pc", "d", "snes9x-x64.exe", &["install/Saves"]);
        let snes2 = who("pc", "e", "snes9x-x64.exe", &["install/Saves/ct"]);
        let zsnes = who("pc", "d", "zsnes.exe", &["install/Saves"]);
        let emu = who("emu:duckstation", "f", "", &["install/memcards"]);
        for (a, b, is) in [
            (&steam, &steam, Kin::Same),
            // Its rule was written down in another way: the store still says it.
            (&steam, &who("steam", "z", "ct.exe", &["documents/CT"]), Kin::Same),
            (&steam, &gog, Kin::Files),
            (&steam, &hand, Kin::Same),
            (&gog, &hand, Kin::Same),
            (&steam, &elsewhere, Kin::Unclear),
            // The program's own folder says nothing without the program.
            (&elsewhere, &snes, Kin::Unclear),
            (&snes, &snes2, Kin::Same),
            (&snes, &zsnes, Kin::Unclear),
            (&steam, &emu, Kin::Other),
            (&hand, &emu, Kin::Other),
            (&steam, &who("gog", "b", "ct.exe", &["documents/CT"]), Kin::Other),
        ] {
            assert_eq!(kin(a, b), is, "{a:?} {b:?}");
            assert_eq!(kin(b, a), is, "{b:?} {a:?}");
        }
    }

    #[test]
    fn a_recompilation_added_by_hand_is_the_one_its_rule_finds() {
        let rule = who("recomp:zelda64", "a", "", &["localappdata/Zelda64Recompiled/saves"]);
        let hand = who("pc", "b", "zelda64recompiled.exe", &["data/Zelda64Recompiled/saves", "localappdata/Zelda64Recompiled/saves"]);
        assert_eq!(kin(&rule, &hand), Kin::Same);
        assert_eq!(kin(&rule, &who("pc", "b", "other.exe", &["install/saves"])), Kin::Other);
    }

    #[test]
    fn the_emulators_of_a_switch_keep_the_same_files_and_are_versions_of_their_own() {
        let on = |kind: &str, title: &str| Who { format: "nx".into(), kind: kind.into(), def: format!("nx:{title}"), ..Who::default() };
        assert_eq!(kin(&on("emu:ryujinx", "01"), &on("emu:ryujinx", "01")), Kin::Same);
        assert_eq!(kin(&on("emu:ryujinx", "01"), &on("emu:eden", "01")), Kin::Files);
        assert_eq!(kin(&on("emu:ryujinx", "01"), &on("emu:ryujinx", "02")), Kin::Other);
        assert_eq!(kin(&on("", "01"), &on("emu:eden", "01")), Kin::Same);
    }

    #[test]
    fn a_line_from_an_older_ludonimbus_says_less_and_is_told_by_its_rule() {
        let line = |kind: Option<&str>, def: &str| Who::of_line(&Line { format: "pc".into(), kind: kind.map(str::to_string), def: Some(def.into()), ..Line::default() });
        let steam = who("steam", "a", "ct.exe", &["appdata/CT"]);
        let snes = who("pc", "d", "snes9x-x64.exe", &["install/Saves"]);
        assert_eq!(kin(&line(None, "a"), &steam), Kin::Same);
        assert_eq!(kin(&line(Some("pc"), "a"), &steam), Kin::Same);
        assert_eq!(kin(&line(Some("gog"), "a"), &steam), Kin::Files);
        assert_eq!(kin(&line(None, "b"), &steam), Kin::Unclear);
        // The same rule, but which program's folder it was nobody knows.
        assert_eq!(kin(&line(Some("pc"), "d"), &snes), Kin::Unclear);
    }

    #[test]
    fn the_version_without_older_devices_leaves() {
        for (old_mine, old_theirs, mine, goes) in [
            (false, false, true, Go::Stay),
            (false, false, false, Go::Leave),
            (false, true, true, Go::Leave),
            (false, true, false, Go::Leave),
            (true, false, true, Go::Stay),
            (true, false, false, Go::Stay),
            (true, true, true, Go::Wait),
            (true, true, false, Go::Wait),
        ] {
            assert_eq!(who_goes(old_mine, old_theirs, mine), goes);
        }
        // Whoever comes first, never both stay, and never both leave but
        // where nothing is left behind that couldn't follow.
        for (a, b) in [(false, true), (true, false), (true, true)] {
            assert_ne!((who_goes(a, b, true), who_goes(b, a, false)), (Go::Stay, Go::Stay));
            assert_ne!((who_goes(a, b, true), who_goes(b, a, false)), (Go::Leave, Go::Leave));
        }
    }

    fn at(who: Who, line: &str, minute: i64) -> VersionAt {
        VersionAt { history: who.id(), who, line: line.into(), since: Utc.timestamp_opt(1_790_000_000 + minute * 60, 0).unwrap(), ..VersionAt::default() }
    }

    #[test]
    fn a_version_finds_its_own_entry_first_and_one_like_it_only_while_that_is_clear() {
        let steam = at(who("steam", "a", "ct.exe", &["appdata/CT"]), "one", 1);
        let hand = who("pc", "a", "ct.exe", &["appdata/CT"]);
        let mut gog = at(who("gog", "b", "ct.exe", &["appdata/CT"]), "two", 2);
        assert!(matches!(listed(&[steam.clone(), gog.clone()], &steam.who), Listed::One(v) if v == &steam));
        assert!(matches!(listed(&[steam.clone(), gog.clone()], &hand), Listed::Several));
        gog.history = steam.history.clone();
        assert!(matches!(listed(&[steam.clone(), gog.clone()], &hand), Listed::One(v) if v == &steam));
        assert!(matches!(listed(&[gog], &who("pc", "x", "other.exe", &["install"])), Listed::No));
    }

    #[test]
    fn of_two_histories_on_one_line_the_first_has_it() {
        let a = at(who("steam", "a", "", &["appdata/CT"]), "one", 1);
        let b = at(who("pc", "b", "snes9x.exe", &["install"]), "one", 2);
        assert_eq!(owner_of(&[b.clone(), a.clone()], "one"), Some(&a));
        assert_eq!(owner_of(&[b, a], "two"), None);
    }

    #[test]
    fn of_two_entries_written_at_once_what_was_found_goes_before_a_default() {
        let me = who("gog", "b", "ct.exe", &["appdata/CT"]);
        let say = |line: &str, basis: &str, turn: u64, minute: i64| VersionAt { basis: basis.into(), turn, ..at(me.clone(), line, minute) };
        let found = say("shared", v2::FOUND, 0, 1);
        for other in [say("own", v2::DEFAULT, 5, 9), VersionAt { at: Some("shared".into()), ..say("", v2::FOUND, 5, 9) }] {
            for (a, b) in [(&found, &other), (&other, &found)] {
                let mut list = vec![a.clone()];
                add_versions(&mut list, std::slice::from_ref(b));
                assert_eq!(list, [found.clone()]);
            }
        }
        // Of two that say as much, the one changed more often.
        let mut list = vec![say("one", v2::FOUND, 1, 9)];
        add_versions(&mut list, &[say("two", v2::FOUND, 2, 1)]);
        assert_eq!(list[0].line, "two");
    }

    #[test]
    fn an_entry_written_again_keeps_since_when_it_is_there() {
        let me = who("gog", "b", "ct.exe", &["appdata/CT"]);
        let mut card = GameRecord::default();
        put(&mut card, at(me.clone(), "one", 1));
        put(&mut card, at(me.clone(), "one", 5));
        assert_eq!((card.versions.len(), card.versions[0].turn, card.versions[0].since), (1, 1, at(me.clone(), "one", 1).since));
        put(&mut card, at(me.clone(), "two", 7));
        assert_eq!((card.versions[0].turn, card.versions[0].since), (2, at(me, "two", 7).since));
    }
}
