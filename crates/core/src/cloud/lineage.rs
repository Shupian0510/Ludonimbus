//! What is really in a version of a save line, and so whether it may
//! replace the saves of another device without a question.
//!
//! A version says two different things:
//!
//! - which versions it *takes the place of* ([`IndexEntry::vv`]). Every
//!   Ludonimbus finds the newest versions of a line by it
//!   ([`super::line::heads_of`]). It can be more than these saves have in
//!   them: 1.1.1 and older put the saves of a game that Steam Cloud keeps on
//!   top of every newest version, whatever was in them (#367), and a side
//!   picked in a question on top of versions the question didn't show (#378).
//! - which versions it *has in it* ([`Info::knows`](super::v2::Info::knows)):
//!   itself, those its saves went on from, and those a user passed over for it
//!   after seeing both. 1.1.1 and older don't write that.
//!
//! Only what is in it counts here ([`LineView::has`]). Without a doubt left
//! a device takes the newest version by itself; else it asks. One question
//! too many costs a click, one too few an evening's progress.
//!
//! **Looking it up.** From a version back to the one it names (`parent`), and
//! on from there ([`LineView::inside`]). Each on the way is in it, and so is
//! what that one says it knows.
//!
//! | on the way | goes on at |
//! |---|---|
//! | a version | the one it names |
//! | one of 1.1.1 or older of a Steam game, the first its device made, or the first since that lost its record, naming another device's | nothing: it named whatever was newest then. But a restored one is a copy of the one it names |
//! | one of 1.1.1 or older, naming a version nobody has any more (cleaned up) | the version its device made before, if it takes the place of nothing new of other devices since that one: these saves only went on here, over all in between. Else nothing |
//! | a snapshot of 0.6 | nothing: it has every one before it in its folder, as 0.6 went by time alone |
//!
//! **Counting.** What is known is written as runs of each device's versions
//! ([`Known`]), "from its 5th to its 9th". That stays true when some of them
//! are cleaned up. A run goes on with the next version its device makes on
//! them. It ends where the next one isn't made on them: Steam Cloud put older
//! saves back on that device, or nobody can tell what these saves went on
//! from. A new run starts there, so that every version says at least itself:
//! were one left out, no later one could say it, and a device that is at it
//! would ask for good.
//!
//! **The same saves under two names.** That two versions look the same says neither
//! that they are one nor that one goes on from the other. Which one a device is at is
//! what it noted, and what another version has in it is told by what that one says
//! ([`LineView::has`]). A version made newest again says of which one it is a copy:
//! it names that one, and has the same saves ([`LineView::is_still`]).

use super::decide::Base;
use super::known::Known;
use super::line::{LineCache, LineView};
use super::v2::IndexEntry;
use crate::vv::Vv;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The platform of a game Steam installed ([`crate::sync::platform`]): the
/// only one whose saves Steam Cloud may keep.
pub(crate) const STEAM: &str = "pc:steam";

/// The version this device was at when the game left a line. What is here came after
/// it since, or in its place.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LeftAt {
    pub id: String,
}

impl LeftAt {
    /// Whether that version still is the newest one of `line`: nobody went on there.
    pub fn is_newest(&self, line: &LineView) -> bool {
        let usable = line.usable();
        let newest: Vec<&str> = usable.head_entries().map(|h| h.id.as_str()).collect();
        newest == [self.id.as_str()]
    }
}

/// What is in a version, as far as it can be looked up.
#[derive(Default)]
struct Inside<'a> {
    /// It and those it went on from, by id.
    ids: BTreeSet<&'a str>,
    /// These, what those say that say what they know, and what was cleaned up
    /// between two of one device.
    known: Known,
}

impl Inside<'_> {
    fn has(&self, s: &IndexEntry) -> bool {
        let (device, n) = s.own();
        self.ids.contains(s.id.as_str()) || self.known.has(device, n)
    }
}

impl LineView {
    /// Whether version `id` has the saves at `base` in it, or a user passed
    /// them over for it: only then may it replace them without a question. It has
    /// to say so of this very version. One that has another version with the same
    /// saves in it may have been made by somebody who didn't want these.
    pub fn has(&self, id: &str, base: &Base) -> bool {
        let inside = self.inside([id]);
        match self.entry(&base.id) {
            Some(s) => inside.has(s),
            None if inside.ids.contains(base.id.as_str()) => true,
            None if !base.by.is_empty() => inside.known.has(&base.by, base.vv.get(&base.by)),
            // Nothing is known of it but its vector: it is the last one it
            // counts of some device. That is empty in a state written by
            // 0.6: the cloud moved on then, as 0.6 decides.
            None => base.vv.iter().all(|(device, n)| inside.known.has(device, n)),
        }
    }

    /// Whether version `s` is the one at `base`, made newest again by somebody who went
    /// back to it or chose it: from `s` back over the version each names, every one is
    /// known, is in the history and has the very saves of `base`, down to that itself.
    pub fn is_still(&self, s: &IndexEntry, base: &Base) -> bool {
        let same = |s: &&IndexEntry| !s.is_side() && !base.content_hash.is_empty() && s.content_hash == base.content_hash;
        let back = std::iter::successors(Some(s).filter(same), |s| self.entry(s.parent.as_deref()?).filter(same));
        // Each version once at most, whatever they name.
        back.take(self.snapshots.len() + self.gone.len()).any(|s| s.id == base.id)
    }

    /// Whether version `s`, the newest one, was just played on from the one it names, as
    /// far as anybody knows, so that nobody gave up another for it: no other version has
    /// its saves, it takes the place of that one alone, and none came after it, to be put
    /// beside the history or deleted. Not when nothing is known any more of the one it names.
    pub fn is_just_next(&self, s: &IndexEntry) -> bool {
        let on = s.parent.as_deref().map_or_else(|| Some(Vv::new()), |on| Some(self.entry(on)?.vv.clone()));
        let is_next = on.is_some_and(|on| s.vv == Vv::next([&on], s.own().0, 0));
        let came_after = |other: &IndexEntry| other.created_at >= s.created_at && (other.is_side() || !s.vv.contains(&other.vv));
        is_next && !self.ever_had_besides(&s.content_hash, &[&s.id]) && !self.everywhere().any(came_after)
    }

    /// Whether any version has, or had, these saves, as far as anybody knows: one of the
    /// history, one beside it, one that left the line, or one in "recently deleted".
    pub fn ever_had(&self, content_hash: &str) -> bool {
        self.ever_had_besides(content_hash, &[])
    }

    /// The same, but for the versions `ids`.
    pub fn ever_had_besides(&self, content_hash: &str, ids: &[&str]) -> bool {
        self.everywhere().any(|s| s.content_hash == content_hash && !ids.contains(&s.id.as_str()))
    }

    /// Every version that anybody knows of, wherever it is by now.
    fn everywhere(&self) -> impl Iterator<Item = &IndexEntry> {
        self.history().chain(self.beside()).chain(&self.trashed)
    }

    /// The versions in the history, and those that left it ([`LineView::gone`]).
    fn history(&self) -> impl Iterator<Item = &IndexEntry> {
        self.snapshots.iter().chain(self.gone.values()).filter(|s| !s.is_side())
    }

    /// Those beside the history, also where they are known to be deleted
    /// ([`LineView::gone`]).
    fn beside(&self) -> impl Iterator<Item = &IndexEntry> {
        self.snapshots.iter().chain(self.gone.values()).filter(|s| s.is_side())
    }

    /// What is known to be in version `id`, also for one that doesn't say it.
    pub fn known(&self, id: &str) -> Known {
        self.inside([id]).known
    }

    /// What is known of saves that went on from `base` and have the versions
    /// `ids` in them as well, or were picked over those.
    pub fn known_from<'a>(&'a self, base: Option<&'a Base>, ids: impl IntoIterator<Item = &'a str>) -> Known {
        let here = base.map(|b| b.id.as_str()).filter(|id| self.get(id).is_some());
        let mut known = self.inside(ids.into_iter().chain(here)).known;
        // What this device noted of it: all there is once it left the line,
        // and what it replaced here ([`Base::knows`]).
        if let Some(b) = base {
            known.join(&b.knows);
        }
        known
    }

    /// What is in saves that have all of `ids` in them: from each back over
    /// those it went on from, by the table at the top of this file.
    fn inside<'a>(&'a self, ids: impl IntoIterator<Item = &'a str>) -> Inside<'a> {
        let mut out = Inside::default();
        for id in ids {
            let mut at = self.entry(id);
            while let Some(s) = at.filter(|s| out.ids.insert(s.id.as_str())) {
                let (device, n) = s.own();
                out.known.add(device, if s.is_legacy() { 1 } else { n }, n);
                s.knows().iter().for_each(|knows| out.known.join(knows));
                let Some(parent) = s.parent.as_deref().filter(|_| !s.is_legacy()) else { break };
                at = self.entry(parent);
                if !went_on_from(s, at) {
                    break;
                }
                if at.is_none() {
                    out.ids.insert(parent);
                    at = self.over_the_gap(s);
                    at.iter().for_each(|before| out.known.add(device, before.own().1, n));
                }
            }
        }
        out
    }

    /// The version that leaves it open whether `id` has the saves at `base` in
    /// it: it took the place of those, `id` took its (or is that one), and it
    /// doesn't say what is in it, as 1.1.1 and older don't. Of several the
    /// first that nobody can show to have them either.
    pub fn unsaid(&self, id: &str, base: &Base) -> Option<&IndexEntry> {
        let vv = |id: &str| self.entry(id).map(|s| &s.vv);
        let (from, to) = (vv(&base.id).unwrap_or(&base.vv), vv(id)?);
        let unsaid = |s: &&IndexEntry| s.knows().is_none() && !s.is_legacy() && !s.is_side() && s.vv.contains(from) && to.contains(&s.vv);
        let mut all: Vec<&IndexEntry> = self.snapshots.iter().chain(self.gone.values()).filter(unsaid).collect();
        all.sort_by_key(|s| &s.id);
        all.iter().find(|s| !self.has(&s.id, base)).or(all.first()).copied()
    }

    /// Where the way goes on from `s` when nobody has the version it names
    /// any more.
    fn over_the_gap(&self, s: &IndexEntry) -> Option<&IndexEntry> {
        let before = made_before(s, self.snapshots.iter().chain(self.gone.values()))?;
        let new_from_others = s.vv.iter().any(|(device, n)| device != s.own().0 && n > before.vv.get(device));
        (!new_from_others).then_some(before)
    }

    /// Version `id`, in the line or gone from it.
    pub(super) fn entry(&self, id: &str) -> Option<&IndexEntry> {
        self.get(id).or_else(|| self.gone.get(id))
    }
}

/// Whether the saves of `s` really went on from the version it names,
/// `named` (`None` when nobody has that one any more).
fn went_on_from(s: &IndexEntry, named: Option<&IndexEntry>) -> bool {
    s.knows().is_some() || s.platform != STEAM || s.trigger == "restore" || names_its_own_way(s, named)
}

/// Whether the device of `s`, which 1.1.1 made, was at the version that names.
/// The first its device made (or the first since that lost its record: it had
/// made some since the named one) names what was newest then. 1.1.1 did that
/// for a game Steam Cloud keeps, whatever the saves were, and for any when its
/// user kept what they had.
fn names_its_own_way(s: &IndexEntry, named: Option<&IndexEntry>) -> bool {
    let (device, n) = s.own();
    match named {
        Some(named) => named.device_id == s.device_id || (named.vv.get(device) > 0 && named.vv.get(device) + 1 >= n),
        None => n > 1,
    }
}

/// The version its device made before `s`, of those in `all`, when neither
/// says what it knows. `s` needs no more of a way where it does. And where
/// only the one before does, an older Ludonimbus was put back on that
/// device: one in between, cleaned up since, may have said that it doesn't
/// go on from that one.
fn made_before<'a>(s: &IndexEntry, all: impl Iterator<Item = &'a IndexEntry>) -> Option<&'a IndexEntry> {
    let (device, n) = s.own();
    let before = all.filter(|e| !e.is_side() && e.own().0 == device && e.own().1 < n).max_by_key(|e| e.own().1)?;
    (s.knows().is_none() && before.knows().is_none()).then_some(before)
}

/// How many versions that left the line are remembered at most, the latest
/// ones by id: what 1.1.1 makes in some weeks of playing a lot, as it uploads
/// every few minutes. From the oldest of them the way goes on by the counts,
/// or ends there, and a device that is at one from before is asked once.
const REMEMBERED: usize = 1000;

/// Forget the versions that left the line ([`LineCache::gone`]), but for
/// those a way still goes over ([`LineView::inside`]): one that a version in
/// the line went on from, directly or over others that left, when that one
/// doesn't say what it knows. Once every device writes that there are none.
pub(super) fn keep_the_way(cache: &mut LineCache) {
    cache.gone.retain(|id, _| !cache.snapshots.contains_key(id));
    if cache.gone.is_empty() {
        return;
    }
    let mut wanted: BTreeSet<String> = BTreeSet::new();
    let mut next: Vec<&IndexEntry> = cache.snapshots.values().filter(|s| !s.is_side()).collect();
    while let Some(s) = next.pop() {
        let Some(parent) = s.parent.as_deref().filter(|_| s.knows().is_none()) else { continue };
        let from = match cache.gone.get(parent) {
            None if !cache.snapshots.contains_key(parent) => made_before(s, cache.snapshots.values().chain(cache.gone.values())),
            left => left,
        };
        next.extend(from.filter(|s| cache.gone.contains_key(&s.id) && wanted.insert(s.id.clone())));
    }
    while wanted.len() > REMEMBERED {
        wanted.pop_first();
    }
    cache.gone.retain(|id, _| wanted.contains(id));
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::v2::Info;
    use super::*;

    /// A save line in a few words for each version, oldest first. `b2` is
    /// the second version of device b. Before and after its name:
    ///
    /// - `on a1`: its saves went on from `a1`;
    /// - `over c1,d1`: the user picked it over those;
    /// - `old`: made by 1.1.1, which doesn't say what it knows. `over` is then
    ///   only what it takes the place of;
    /// - `steam`: of a game Steam installed;
    /// - `restored`: made by restoring an older one;
    /// - `like a1`: with the very saves of `a1`;
    /// - `beside`: kept beside the history, with the counts of the one it names;
    /// - `0.6`: a snapshot of that layout.
    pub(crate) fn line(versions: &[&str]) -> LineView {
        let mut line = LineView::default();
        for words in versions {
            let words: Vec<&str> = words.split(' ').collect();
            let after = |word: &str| words.iter().position(|w| *w == word).map(|at| words[at + 1]);
            let is = |word: &str| words.contains(&word);
            let (name, device, n) = words.iter().find_map(|w| Some((*w, &w[..1], w[1..].parse().ok()?))).unwrap();
            let (parent, over) = (after("on"), after("over").into_iter().flat_map(|all| all.split(',')));
            let named: Vec<&str> = parent.into_iter().chain(over).collect();
            let bases: Vec<&Vv> = named.iter().map(|id| &line.get(id).unwrap_or_else(|| panic!("no {id} yet")).vv).collect();
            let beside = bases.first().map(|vv| (*vv).clone()).unwrap_or_default();
            let last = line.snapshots.iter().map(|s| s.vv.get(device)).max().unwrap_or(0);
            let says = !is("old") && !is("0.6") && !is("beside");
            let saves = after("like").unwrap_or(name);
            let info = Info::that_knows(None, says.then(|| line.known_from(None, named).go_on(device, n, last)));
            let vv = match (is("0.6"), is("beside")) {
                (true, _) => Vv::legacy(device, n),
                (_, true) => beside,
                _ => Vv::next(bases, device, n - 1),
            };
            line.snapshots.push(IndexEntry {
                id: name.into(),
                vv,
                info,
                parent: parent.map(Into::into),
                device_id: device.into(),
                device_name: format!("the PC of {device}"),
                content_hash: saves.into(),
                platform: if is("steam") { STEAM } else { "pc" }.into(),
                trigger: if is("restored") { "restore" } else { "auto-exit" }.into(),
                side: is("beside"),
                ..IndexEntry::default()
            });
        }
        line.heads = super::super::line::heads_of(&line.snapshots);
        line
    }

    impl LineView {
        /// These left the line, and this device still knows of them.
        pub(crate) fn let_go(&self, ids: &[&str]) -> LineView {
            let at = |line: &LineView, id: &str| line.snapshots.iter().position(|s| s.id == id).unwrap();
            ids.iter().fold(self.clone(), |line, id| line.without(at(&line, id)))
        }

        /// These left the line, and nobody knows of them.
        pub(crate) fn forget(&self, ids: &[&str]) -> LineView {
            LineView { gone: self.gone.clone(), ..self.let_go(ids) }
        }

        /// A device at version `id`, as it noted it.
        pub(crate) fn at(&self, id: &str) -> Base {
            Base::of(self.entry(id).unwrap(), self)
        }

        /// The same as 1.1.1 noted it.
        pub(crate) fn at_with_1_1_1(&self, id: &str) -> Base {
            Base { by: String::new(), knows: Known::default(), ..self.at(id) }
        }

        /// The versions of `of` that a device can be at and take `id` without a
        /// question.
        fn in_it(&self, id: &str, of: &LineView) -> String {
            let all = of.snapshots.iter().filter(|s| self.has(id, &of.at(&s.id)));
            all.map(|s| s.id.as_str()).collect::<Vec<_>>().join(" ")
        }
    }

    /// What is in a version: what its saves went on from, and what the user passed over
    /// for it.
    #[test]
    fn what_is_in_a_version() {
        for (versions, gone, id, has) in [
            (&["a1", "b1 on a1", "c1 on a1", "b2 on b1 over c1", "a2 on a1"][..], &[][..], "b2", "a1 b1 c1 b2"),
            (&["a1", "b1 on a1", "c1 on a1", "b2 on b1 over c1", "a2 on a1"], &[], "a2", "a1 a2"),
            // 1.1.1 doesn't say what it put a version on top of: the question may not have
            // shown it (#378).
            (&["old a1", "old b1 on a1", "old c1 on a1", "old b2 on b1 over c1"], &[], "b2", "a1 b1 b2"),
            // Unclear once, and clear from then on: also when those are cleaned up.
            (&["steam a1", "steam a2 on a1", "old steam b1 on a2", "steam a3 on b1", "steam b2 on a3", "steam a4 on b2"], &[], "a4", "b1 a3 b2 a4"),
            (
                &["steam a1", "steam a2 on a1", "old steam b1 on a2", "steam a3 on b1", "steam b2 on a3", "steam a4 on b2"],
                &["a1", "a2", "b1", "a3", "b2"],
                "a4",
                "b1 a3 b2 a4",
            ),
            // Steam put a2 back on a, which made a3 before, and it was played on.
            (&["steam a1", "steam a2 on a1", "steam a3 on a2", "steam a4 on a2", "steam b1 on a4", "steam a5 on b1"], &[], "a5", "a1 a2 a4 b1 a5"),
            (
                &["steam a1", "steam a2 on a1", "steam a3 on a2", "steam a4 on a2", "steam b1 on a4", "steam a5 on b1"],
                &["a1", "a2", "a3", "a4", "b1"],
                "a5",
                "a1 a2 a4 b1 a5",
            ),
            // b went back to a1 over a2, and c went on from a1. Nothing says that c has what
            // b chose in it, nor what d put aside.
            (&["a1", "a2 on a1", "b1 on a2 like a1 restored", "c1 on a1", "c2 on a2", "d1 beside like a1"], &[], "c1", "a1 c1"),
            (&["a1", "a2 on a1", "b1 on a2 like a1 restored", "c1 on a1", "c2 on a2", "d1 beside like a1"], &["a1", "a2"], "c2", "a1 a2 c2"),
            // Of 0.6, which only the order tells.
            (&["a1 0.6", "a2 0.6", "b1 0.6", "a3 0.6", "a4 on a3", "b2 on a4"], &[], "b2", "a1 a2 a3 a4 b2"),
            // 1.1.1 names the one before, or it is the next of its device, and nobody else
            // made any since. b's came in between: a4 may have been made of either.
            (&["old a1", "old a2 on a1", "old a3 on a2", "old a4 on a3", "old a5 on a4"], &["a3", "a4"], "a5", "a1 a2 a3 a4 a5"),
            (&["old a1", "old a2 on a1", "old b1 on a1", "old a3 on a2", "old a4 on a3 over b1"], &["a3"], "a4", "a3 a4"),
            (&["old a1", "old a2 on a1", "old a3 on a2", "old a4 on a3"], &["a1", "a2", "a3"], "a4", "a3 a4"),
            (&["a1", "a2", "old a3 on a2"], &["a2"], "a3", "a2 a3"), // a2 said that it doesn't go on from a1
        ] {
            let l = line(versions);
            assert_eq!(l.forget(gone).in_it(id, &l), has, "{id} of {versions:?} without {gone:?}");
        }
        // As long as somebody knows of what was cleaned up, that says it.
        let l = line(&["old a1", "old a2 on a1", "old b1 on a1", "old a3 on a2", "old a4 on a3 over b1"]);
        assert_eq!(l.let_go(&["a3"]).in_it("a4", &l), "a1 a2 a3 a4");
        // So does one that misses a pack: nobody can take it, and a4 went on from it.
        let mut l = line(&["old a1", "old a2 on a1", "old b1 on a1", "old a3 on a2", "old a4 on a3 over b1"]);
        l.snapshots[3].incomplete = Some(Default::default());
        assert!(l.has("a4", &l.at("a1")) && !l.has("a4", &l.at("b1")));
        // 0.6 noted no counts: the cloud moved on, as it decides.
        let forgot = Base { id: "x".into(), content_hash: "x".into(), ..Base::default() };
        assert!(line(&["a1 0.6", "a2 on a1"]).has("a2", &forgot));
    }

    #[test]
    fn what_1_1_1_made_of_saves_that_steam_keeps_may_have_nothing_in_it() {
        // The first of its device names what was newest, whatever the saves
        // were (#367). The next ones go on from their own.
        let l = line(&["a1 steam", "old steam b1 on a1", "old steam b2 on b1", "steam a2 on b2"]);
        assert_eq!(l.in_it("b1", &l), "b1");
        assert_eq!(l.in_it("b2", &l), "b1 b2");
        assert_eq!(l.in_it("a2", &l), "b1 b2 a2");
        // Not so for any other game, for a copy of an older version, nor for
        // what this version made.
        for b1 in ["old b1 on a1", "old steam restored b1 on a1", "b1 steam on a1"] {
            let l = line(&["a1 steam", b1]);
            assert_eq!(l.in_it("b1", &l), "a1 b1", "{b1}");
        }
        // Nor does it have the one it names once that is cleaned up. The next
        // ones still go on from each other.
        let l = line(&["steam a1", "old steam b1 on a1", "old steam b2 on b1", "old steam b3 on b2"]);
        assert_eq!(l.forget(&["a1"]).in_it("b1", &l), "b1");
        assert_eq!(l.forget(&["a1", "b2"]).in_it("b3", &l), "b1 b2 b3");
        // It lost its record and made b3 beside the others: b4 names what was
        // newest again. Without one in between it went on from that.
        let before = ["old steam a1", "old steam b1 on a1", "old steam b2 on b1", "old steam a2 on b2"];
        let l = line(&[&before[..], &["old steam b3 on a1", "old steam b4 on a2"]].concat());
        assert_eq!(l.in_it("b4", &l), "b4");
        let l = line(&[&before[..], &["old steam b3 on a2"]].concat());
        assert_eq!(l.in_it("b3", &l), "b1 b2 a2 b3");
    }

    /// Of what left the line only what a way goes over is kept, and that only so far back.
    #[test]
    fn what_is_kept_of_what_left_the_line() {
        let kept = |l: &LineView, left: &dyn Fn(&str) -> bool| {
            let mut cache = LineCache::default();
            l.snapshots.iter().for_each(|s| drop(if left(&s.id) { &mut cache.gone } else { &mut cache.snapshots }.insert(s.id.clone(), s.clone())));
            keep_the_way(&mut cache);
            cache
        };
        let old = ["old a1", "old a2 on a1", "old b1 on a1", "old a3 on a2", "old a4 on a3"];
        for (versions, forgotten, left, is_kept) in [
            (&old[..], &[][..], &["a1", "a2", "a3"][..], "a1 a2 a3"),
            (&old, &[], &["b1"], ""),                      // nobody went on from it
            (&old, &["a3"], &["a1", "a2", "b1"], "a1 a2"), // a4 goes on at the one before it
            // What says what it knows needs no way.
            (&["old a1", "old a2 on a1", "a3 on a2"], &[], &["a1", "a2"], ""),
            (&["old a1", "old a2 on a1", "a3 on a2", "old b1 on a2"], &[], &["a1", "a2"], "a1 a2"), // b1 needs it
        ] {
            let cache = kept(&line(versions).forget(forgotten), &|id| left.contains(&id));
            assert_eq!(cache.gone.into_keys().collect::<Vec<_>>().join(" "), is_kept, "{versions:?} without {left:?}");
        }

        // 1.1.1 on a uploaded again and again, and only the newest is left. The oldest that
        // is kept still names the one before it.
        let id = |n: usize| format!("a{n:05}");
        let after = |n: usize| format!("old {} on {}", id(n), id(n - 1));
        let versions: Vec<String> = [format!("old {}", id(1))].into_iter().chain((2..=REMEMBERED + 3).map(after)).collect();
        let l = line(&versions.iter().map(String::as_str).collect::<Vec<_>>());
        let newest = id(REMEMBERED + 3);
        let cache = kept(&l, &|id| id != newest);
        assert_eq!((cache.gone.len(), cache.gone.keys().next()), (REMEMBERED, Some(&id(3))));
        let now = LineView { snapshots: cache.snapshots.into_values().collect(), gone: cache.gone, ..LineView::default() };
        assert_eq!([3, 2, 1].map(|n| now.has(&newest, &l.at(&id(n)))), [true, true, false]);
    }
}
