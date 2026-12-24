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
//! **The same saves under two names.** A version made current again is a
//! copy of an older one. Having one of the copies is having the others
//! ([`LineView::has_a_copy`]).
//!
//! **Under no name yet.** Saves get to other devices without Ludonimbus, too:
//! Steam Cloud brings them, a memory card moves over, somebody copies the
//! files. One of those devices uploads them as its own, a user sees that,
//! doesn't want it and goes back to the saves before it. Where they were
//! played nobody hears of that, and uploading them there would bring them back.
//! So they are looked for among all that the newest version takes the place of
//! ([`LineView::may_be_passed_over`]). Two kinds of versions can't be them:
//!
//! - one that a program watched being played
//!   ([`Info::watched`](super::v2::Info::watched));
//! - one that was there before they were. For that a version says what there was
//!   when its own saves came to be, where it also takes the place of others,
//!   which its user gave up for it ([`Info::before`](super::v2::Info::before)).

use super::decide::{Base, Local};
use super::known::Known;
use super::line::{LineCache, LineView};
use super::v2::IndexEntry;
use crate::vv::Vv;
use std::collections::BTreeSet;

/// The platform of a game Steam installed ([`crate::sync::platform`]): the
/// only one whose saves Steam Cloud may keep.
pub(super) const STEAM: &str = "pc:steam";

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
    /// them over for it: only then may it replace them without a question.
    pub fn has(&self, id: &str, base: &Base) -> bool {
        let inside = self.inside([id]);
        let itself = match self.entry(&base.id) {
            Some(s) => inside.has(s),
            None if inside.ids.contains(base.id.as_str()) => true,
            None if !base.by.is_empty() => inside.known.has(&base.by, base.vv.get(&base.by)),
            // Nothing is known of it but its vector: it is the last one it
            // counts of some device. That is empty in a state written by
            // 0.6: the cloud moved on then, as 0.6 decides.
            None => base.vv.iter().all(|(device, n)| inside.known.has(device, n)),
        };
        itself || self.has_a_copy(&inside, base)
    }

    /// Whether another version with the very saves of `base` is `inside`. Not
    /// when something came in there after that copy which `base` takes the
    /// place of: the user went back to these saves on purpose, and would get
    /// what they gave up again. `vv` says what that was, as what a version
    /// is known to have passed over may be less.
    fn has_a_copy(&self, inside: &Inside, base: &Base) -> bool {
        let given_up = self.entry(&base.id).map_or(&base.vv, |s| &s.vv);
        let same = |s: &&IndexEntry| !s.is_side() && s.id != base.id && s.content_hash == base.content_hash;
        self.snapshots.iter().filter(same).filter(|copy| inside.has(copy)).any(|copy| {
            let before = self.inside([copy.id.as_str()]);
            let came = inside.ids.difference(&before.ids).filter_map(|id| self.entry(id));
            let by_name = came.map(IndexEntry::own).any(|(device, n)| given_up.get(device) >= n);
            let by_count = given_up.iter().any(|(device, n)| inside.known.has_more_than(&before.known, device, n));
            !by_name && !by_count
        })
    }

    /// Whether a user may have seen the progress that is `here`, played on from
    /// `base`, under another name, and have passed it over for `newest`, which
    /// has the saves of `base`: when `newest` takes the place of a version of
    /// which nobody can tell that it isn't that.
    ///
    /// It can't be one that was there before anything was played here
    /// ([`Local::before`]) or before `base`'s saves were ([`LineView::there_before`]),
    /// nor one with the saves of such a one or of `base`. Neither can one that was
    /// watched as it was played: the version it went on from is one that `newest`
    /// takes the place of as well, and so is looked at like it. Unless another
    /// device's progress may be in what is here ([`Local::slept`]): the user may
    /// have passed over that. One that nobody has any more counts by what a later
    /// one of its device says.
    pub fn may_be_passed_over(&self, newest: &IndexEntry, base: &Base, here: &Local) -> bool {
        // `base` wasn't there itself where it was found by its saves.
        let mut there = self.entry(&base.id).map(|s| self.there_before(s)).unwrap_or_default();
        there.join(&here.before);
        let all = || self.snapshots.iter().chain(self.gone.values()).filter(|s| !s.is_side());
        let is_new = |s: &IndexEntry| there.get(s.own().0) < s.own().1;
        // The very saves that are here.
        if all().any(|s| is_new(s) && newest.vv.contains(&s.vv) && Some(&s.content_hash) == here.content_hash.as_ref()) {
            return true;
        }
        let was_there = all().filter(|s| !is_new(s)).map(|s| s.content_hash.as_str());
        let saves: BTreeSet<&str> = was_there.chain([base.content_hash.as_str()]).collect();
        // Of each device the versions that can be told, as runs.
        let told: Vec<(&str, u64, u64)> = all()
            .filter_map(|s| {
                let (device, n) = s.own();
                let is_told = !s.content_hash.is_empty() && saves.contains(s.content_hash.as_str());
                s.watched().filter(|_| !here.slept).or(is_told.then_some(n)).map(|first| (device, first, n))
            })
            .collect();
        newest.vv.iter().any(|(device, last)| {
            let mut n = there.get(device);
            while n < last {
                match told.iter().filter(|run| run.0 == device && run.1 <= n + 1 && n < run.2).map(|run| run.2).max() {
                    Some(to) => n = to,
                    None => return true,
                }
            }
            false
        })
    }

    /// What there was already when the saves of `s` came to be: all it takes the
    /// place of, but for what its user gave up for it ([`Info::before`]). Of saves
    /// that nobody knows what they went on from, nothing.
    ///
    /// 1.1.1 doesn't say what was given up. There it is what the version it names
    /// takes the place of, or the last one before it of its device where that one
    /// is cleaned up. All its device had made was there as well, unless it went
    /// back to older saves. The first one of a device names what was newest then,
    /// also when its user kept what they had over that.
    ///
    /// Whoever made `s` on another one looked, in the same way, whether that was
    /// chosen over what went on from it. So only what was given up for these very
    /// saves may be what went on from them.
    ///
    /// [`Info::before`]: super::v2::Info::before
    pub(crate) fn there_before(&self, s: &IndexEntry) -> Vv {
        let Some(on) = &s.parent else { return Vv::new() };
        if s.knows().is_some() {
            return s.info.as_ref().and_then(|info| info.before.clone()).unwrap_or_else(|| s.vv.clone());
        }
        let (named, restored) = (self.entry(on), s.trigger == "restore");
        if !restored && !names_its_own_way(s, named) {
            return Vv::new();
        }
        let all = || self.snapshots.iter().chain(self.gone.values());
        let there = named.or_else(|| made_before(s, all())).map(|on| on.vv.clone()).unwrap_or_default();
        let (device, n) = s.own();
        there.and(device, if restored { 0 } else { n - 1 })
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
    fn entry(&self, id: &str) -> Option<&IndexEntry> {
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
    /// - `watched`: a program saw them go on from those ([`Info::watched`]);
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
            let before = line.snapshots.iter().find(|s| !s.is_side() && s.own() == (device, last));
            let since = before.and_then(IndexEntry::watched).unwrap_or(n);
            let there = parent.and_then(|id| line.get(id)).map(|on| on.vv.clone().and(device, if is("restored") { 0 } else { n - 1 }));
            let info = Info::that_knows(None, says.then(|| line.known_from(None, named).go_on(device, n, last)));
            line.snapshots.push(IndexEntry {
                id: name.into(),
                vv: match (is("0.6"), is("beside")) {
                    (true, _) => Vv::legacy(device, n),
                    (_, true) => beside,
                    _ => Vv::next(bases, device, n - 1),
                },
                info: info.map(|info| Info { watched: is("watched").then_some(since), before: there.filter(|_| is("over")), ..info }),
                parent: parent.map(Into::into),
                device_id: device.into(),
                device_name: format!("the PC of {device}"),
                content_hash: after("like").unwrap_or(name).into(),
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

    #[test]
    fn what_the_saves_went_on_from_is_in_it_and_what_the_user_passed_over() {
        let l = line(&["a1", "b1 on a1", "c1 on a1", "b2 on b1 over c1", "a2 on a1"]);
        assert_eq!(l.in_it("b1", &l), "a1 b1");
        assert_eq!(l.in_it("b2", &l), "a1 b1 c1 b2");
        assert_eq!(l.in_it("a2", &l), "a1 a2");
        // 1.1.1 doesn't say what it put a version on top of: the question may
        // not have shown it (#378).
        let l = line(&["old a1", "old b1 on a1", "old c1 on a1", "old b2 on b1 over c1"]);
        assert_eq!((l.in_it("b2", &l).as_str(), l.heads.len()), ("a1 b1 b2", 1));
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

    #[test]
    fn once_unclear_and_clear_from_then_on() {
        let l = line(&["steam a1", "steam a2 on a1", "old steam b1 on a2", "steam a3 on b1", "steam b2 on a3", "steam a4 on b2"]);
        assert_eq!(l.in_it("a4", &l), "b1 a3 b2 a4");
        // It is said by counts, also when they are cleaned up. A device that
        // comes back with a version from before is asked.
        let later = l.forget(&["a1", "a2", "b1", "a3", "b2"]);
        assert_eq!(later.in_it("a4", &l), "b1 a3 b2 a4");
    }

    #[test]
    fn older_saves_that_came_back_end_what_goes_on() {
        // Steam put a2 back on a, which made a3 before, and it was played on.
        let l = line(&["steam a1", "steam a2 on a1", "steam a3 on a2", "steam a4 on a2", "steam b1 on a4", "steam a5 on b1"]);
        assert_eq!(l.in_it("a4", &l), "a1 a2 a4");
        assert_eq!(l.in_it("a5", &l), "a1 a2 a4 b1 a5");
        let later = l.forget(&["a1", "a2", "a3", "a4", "b1"]);
        assert_eq!(later.in_it("a5", &l), "a1 a2 a4 b1 a5");
    }

    #[test]
    fn a_way_over_versions_that_were_cleaned_up() {
        let l = line(&["old a1", "old a2 on a1", "old a3 on a2", "old a4 on a3", "old a5 on a4"]);
        // As long as somebody knows of them, and after that by the counts: a5
        // went on from a4 by name, from a2 because nobody else made any since,
        // and so from a3.
        for now in [l.let_go(&["a3", "a4"]), l.forget(&["a3", "a4"])] {
            assert_eq!(now.in_it("a5", &l), "a1 a2 a3 a4 a5");
            assert!(now.has("a5", &l.at_with_1_1_1("a3")) && now.has("a5", &l.at_with_1_1_1("a4")));
        }
        // b's came in between: a4 may have been made of either.
        let l = line(&["old a1", "old a2 on a1", "old b1 on a1", "old a3 on a2", "old a4 on a3 over b1"]);
        assert_eq!(l.let_go(&["a3"]).in_it("a4", &l), "a1 a2 a3 a4");
        assert_eq!(l.forget(&["a3"]).in_it("a4", &l), "a3 a4");
        assert!(!l.forget(&["a3"]).has("a4", &l.at_with_1_1_1("b1")));
        // Nothing to go on at: a4 is the first that is left.
        assert_eq!(l.forget(&["a1", "a2", "a3"]).in_it("a4", &l), "a3 a4");
        // a2 said that it doesn't go on from a1, and an older Ludonimbus came
        // back to a after it.
        let l = line(&["a1", "a2", "old a3 on a2"]);
        assert_eq!(l.in_it("a3", &l), "a2 a3");
        assert_eq!(l.forget(&["a2"]).in_it("a3", &l), "a2 a3");
    }

    #[test]
    fn a_line_of_0_6() {
        let l = line(&["a1 0.6", "a2 0.6", "b1 0.6", "a3 0.6", "a4 on a3", "b2 on a4"]);
        assert_eq!(l.in_it("a4", &l), "a1 a2 a3 a4");
        assert_eq!(l.in_it("b2", &l), "a1 a2 a3 a4 b2");
        // 0.6 noted no counts: the cloud moved on, as it decides.
        let forgot = Base { id: "x".into(), content_hash: "x".into(), ..Base::default() };
        assert!(l.has("b2", &forgot));
        // What is kept beside has the count of its time, and one from before
        // that can still come to the cloud.
        assert_eq!(line(&["a1 0.6", "a2 0.6 beside"]).has_of_each(), Vv::legacy("a", 1));
    }

    #[test]
    fn the_same_saves_under_two_names() {
        // b went back to a1 over a2, and c went on from a1 without ever having
        // a2. What b has is what c went on from.
        let l = line(&["a1", "a2 on a1", "b1 on a2 like a1 restored", "c1 on a1", "c2 on a2", "d1 beside like a1"]);
        assert_eq!(l.in_it("c1", &l), "a1 b1 c1 d1");
        // Who has a2 as well would bring back what b gave up.
        assert_eq!(l.in_it("c2", &l), "a1 a2 c2 d1");
        for gone in [vec!["a2"], vec!["a1", "a2"]] {
            assert!(!l.forget(&gone).has("c2", &l.at("b1")), "{gone:?}");
        }
        // One kept beside is no copy to go by.
        let l = line(&["a1", "b1 on a1", "a2 beside like b9", "b9 on a1", "c1 on b1"]);
        assert!(!l.has("c1", &l.at("b9")));
    }

    #[test]
    fn what_may_have_been_passed_over() {
        // The saves "x" went on from those of a1 when the line had `there`, and
        // the user of z made a1's the newest again since.
        let here = |l: &LineView, there: &str| Local { content_hash: Some("x".into()), before: l.get(there).unwrap().vv.clone(), ..Local::default() };
        let passed = |versions: &[&str], there: &str| {
            let l = line(&[versions, &["z1 on a1 over b1 like a1 restored"]].concat());
            l.may_be_passed_over(l.get("z1").unwrap(), &l.at("a1"), &here(&l, there))
        };
        // Somebody saw it being played there, or the line had it before.
        assert!(!passed(&["a1", "b1 on a1 watched"], "a1"));
        assert!(passed(&["a1", "b1 on a1"], "a1"));
        assert!(!passed(&["a1", "b1 on a1"], "b1"));
        assert!(passed(&["a1", "old b1 on a1"], "a1"), "1.1.1 doesn't say");
        // It went on from one of which nobody can tell, or that was there.
        assert!(passed(&["a1", "c1 on a1", "b1 on c1 watched"], "a1"));
        assert!(!passed(&["a1", "c1 on a1", "b1 on c1 watched"], "c1"));
        // It is what was there before once more, or a1's.
        assert!(!passed(&["a1", "c1 on a1", "b1 on a1 like c1"], "c1"));
        assert!(!passed(&["a1", "b1 on a1 like a1"], "a1"));
        // But not what is only kept beside: nobody knows since when. Nor when
        // it can't be read of either what it is.
        assert!(passed(&["a1", "c1 on a1 beside", "b1 on a1 like c1"], "a1"));
        assert!(passed(&["a1", "c1 on a1 like ", "b1 on a1 like "], "c1"));
        // Also once a1 itself is cleaned up: z1 has its saves.
        let l = line(&["a1", "b1 on a1 watched", "z1 on a1 over b1 like a1 restored"]);
        assert!(!l.forget(&["a1"]).may_be_passed_over(l.get("z1").unwrap(), &l.at("a1"), &here(&l, "a1")));
        // It is what is here, whoever saw it. Beside the history it is none that
        // z1 took the place of.
        assert!(passed(&["a1", "b1 on a1 like x watched"], "a1"));
        assert!(!passed(&["a1", "b1 on a1 like x watched"], "b1"), "played to the same saves since");
        assert!(!passed(&["a1", "c1 beside like x", "b1 on a1 watched"], "a1"));
        // Nor is one that is still newest next to z1.
        let l = line(&["a1", "b1 on a1 like x", "z1 on a1 like a1 restored"]);
        assert!(!l.may_be_passed_over(l.get("z1").unwrap(), &l.at("a1"), &here(&l, "a1")));

        // What is cleaned up counts by what a later one of its device says, and
        // else may be anything.
        let l = line(&["a1", "b1 on a1", "b2 on b1 watched", "b3 on b2 watched", "b4 on b3 watched", "z1 on a1 over b4 like a1 restored"]);
        let passed = |l: &LineView, there: &str| l.may_be_passed_over(l.get("z1").unwrap(), &l.at("a1"), &here(l, there));
        assert_eq!(l.get("b4").unwrap().watched(), Some(2));
        assert!(!passed(&l, "b1") && passed(&l, "a1"));
        let there = here(&l, "b1");
        for (gone, asked) in [(&["b2", "b3"][..], false), (&["b4"], true), (&["b1"], false)] {
            let asks = |l: LineView| l.may_be_passed_over(l.get("z1").unwrap(), &l.at("a1"), &there);
            assert_eq!(asks(l.forget(gone)), asked, "{gone:?}");
            // As long as this device knows of them they count like any other.
            assert!(!asks(l.let_go(gone)), "{gone:?}");
        }

        // Steam may have brought b2 while this device slept, whoever saw it
        // there. a1's own saves are no progress all the same.
        let slept = Local { slept: true, ..there };
        assert!(l.may_be_passed_over(l.get("z1").unwrap(), &l.at("a1"), &slept));
        let l = line(&["a1", "b1 on a1 like a1", "z1 on a1 over b1 like a1 restored"]);
        assert!(!l.may_be_passed_over(l.get("z1").unwrap(), &l.at("a1"), &Local { slept: true, ..here(&l, "a1") }));
    }

    /// This device was at none with the saves of `base`: Steam brought them, and
    /// that is how it is known. What they went on from was there before them,
    /// and before anything was played on them. Not so what the user gave up for
    /// them.
    #[test]
    fn what_steam_brought_was_there_before() {
        let steams = Local { content_hash: Some("x".into()), ..Local::default() };
        // b2 itself, or the copy z1 of it, is newest.
        let passed = |l: &LineView, newest: &str| l.may_be_passed_over(l.get(newest).unwrap(), &l.at("b2"), &steams);
        let went_on = line(&["a1", "b1 on a1", "b2 on b1", "z1 on b2 like b2 restored"]);
        assert!(!passed(&went_on, "b2") && !passed(&went_on, "z1"));
        assert!(!passed(&went_on.forget(&["b1"]), "b2"));
        for (d1, may) in [("d1 on b2 watched", false), ("d1 on b2", true)] {
            let l = line(&["b1", "b2 on b1", d1, "z1 on b2 over d1 like b2 restored"]);
            assert_eq!((passed(&l, "b2"), passed(&l, "z1")), (false, may), "{d1}");
        }
        // Chosen over d1, which may be what somebody played on from those saves.
        for (d1, may) in [("d1 on b1 watched", false), ("d1 on b1", true)] {
            let l = line(&["b1", d1, "b2 on b1 over d1"]);
            assert_eq!(passed(&l, "b2"), may, "{d1}");
            // This device had that before Steam brought any.
            let here = Local { before: l.get("d1").unwrap().vv.clone(), ..steams.clone() };
            assert!(!l.may_be_passed_over(l.get("b2").unwrap(), &l.at("b2"), &here));
            // Whoever played on from b2 made sure of it, or asked.
            let l = line(&["b1", d1, "b2 on b1 over d1", "b3 on b2"]);
            assert!(!l.may_be_passed_over(l.get("b3").unwrap(), &l.at("b3"), &steams), "{d1}");
        }
        // It names none: nobody knows what it went on from. Those of 0.6 never do.
        assert!(!passed(&line(&["b1", "b2 on b1"]), "b2") && passed(&line(&["b1", "b2"]), "b2"));
        assert!(passed(&line(&["b1 0.6", "b2 0.6"]), "b2"));

        // 1.1.1 says only which one it names and what it takes the place of.
        let of_1_1_1 = |versions: &str, forgotten: &[&str]| {
            let l = line(&versions.split(", ").collect::<Vec<_>>()).forget(forgotten);
            l.may_be_passed_over(l.get("b3").unwrap(), &l.at("b3"), &steams)
        };
        let went_on = "old b1, old b2 on b1, old d1 on b2, old b3 on d1";
        assert!(!of_1_1_1(went_on, &[]) && of_1_1_1(went_on, &["d1"]), "nobody can tell once d1 is forgotten");
        let chosen = "old b1, old d1 on b1, old b2 on b1, old b3 on b2 over d1";
        assert!([&[][..], &["b2"], &["b1", "b2"]].iter().all(|forgotten| of_1_1_1(chosen, forgotten)));
        // What it names is cleaned up: the one its device made before that says
        // what was there.
        assert!(!of_1_1_1("old a1, old b1 on a1, old b2 on b1, old b3 on b2", &["b2"]));
        // Its device had made b2 before what it played then, not before b1.
        assert!(!of_1_1_1("old b1, old b2 on b1, old b3 on b1", &[]));
        assert!(of_1_1_1("old b1, old b2 on b1, old b3 on b1 like b1 restored", &[]));
        // The first one of its device may have been chosen over the one it names.
        assert!(of_1_1_1("old d1, old b3 on d1", &[]));
    }

    #[test]
    fn who_leaves_it_open() {
        let open = |versions: &[&str], id: &str, at: &str| {
            let l = line(versions);
            assert!(!l.has(id, &l.at(at)));
            l.unsaid(id, &l.at(at)).map(|s| s.id.clone()).unwrap_or_default()
        };
        assert_eq!(open(&["steam a1", "old steam b1 on a1"], "b1", "a1"), "b1");
        // Those after it say all they can.
        assert_eq!(open(&["steam a1", "old steam b1 on a1", "steam c1 on b1", "steam c2 on c1"], "c2", "a1"), "b1");
        // a2 has it, as the next of its device. b1 is the first to lose it.
        assert_eq!(open(&["old steam a1", "old steam a2 on a1", "old steam b1 on a2", "old steam c1 on b1"], "c1", "a1"), "b1");
        // Also when it is cleaned up: updating c alone wouldn't help.
        let l = line(&["old steam a1", "old steam b1 on a1", "old steam c1 on b1"]).let_go(&["b1"]);
        assert_eq!(l.unsaid("c1", &l.at("a1")).unwrap().id, "b1");
        // Nobody of 1.1.1 is to blame.
        assert_eq!(open(&["a1", "b1", "b2 on b1"], "b2", "a1"), "");
        assert_eq!(open(&["a1", "a2 on a1", "old c1", "b1 on a1 over c1"], "b1", "a2"), "", "c1 has nothing to do with it");
        assert_eq!(open(&["steam a1", "steam a2 on a1", "old steam c1 beside", "steam a3 on a1"], "a3", "a2"), "");
    }

    #[test]
    fn only_what_a_way_goes_over_is_kept() {
        let kept = |versions: &[&str], left: &[&str]| {
            let mut cache = LineCache::default();
            for s in line(versions).snapshots {
                let of = if left.contains(&s.id.as_str()) { &mut cache.gone } else { &mut cache.snapshots };
                of.insert(s.id.clone(), s);
            }
            keep_the_way(&mut cache);
            cache.gone.into_keys().collect::<Vec<_>>().join(" ")
        };
        let old = ["old a1", "old a2 on a1", "old b1 on a1", "old a3 on a2", "old a4 on a3"];
        assert_eq!(kept(&old, &["a3"]), "a3");
        assert_eq!(kept(&old, &["a1", "a2", "a3"]), "a1 a2 a3", "one after the other");
        assert_eq!(kept(&old, &["b1"]), "", "nobody went on from it");
        // What says what it knows needs no way.
        assert_eq!(kept(&["old a1", "old a2 on a1", "a3 on a2"], &["a1", "a2"]), "");
        assert_eq!(kept(&["old a1", "old a2 on a1", "a3 on a2", "old b1 on a2"], &["a1", "a2"]), "a1 a2", "b1 needs it");
        // Nobody knows a3 any more: a4 goes on at the one before it.
        let l = line(&old).forget(&["a3"]);
        let mut cache = LineCache::default();
        l.snapshots.iter().for_each(|s| drop(if s.id == "a4" { &mut cache.snapshots } else { &mut cache.gone }.insert(s.id.clone(), s.clone())));
        keep_the_way(&mut cache);
        assert_eq!(cache.gone.into_keys().collect::<Vec<_>>(), ["a1", "a2"]);
    }

    #[test]
    fn a_long_way_is_kept_only_so_far_back() {
        // 1.1.1 on a uploaded again and again, and only the newest is left.
        let id = |n: usize| format!("a{n:05}");
        let after = |n: usize| format!("old {} on {}", id(n), id(n - 1));
        let versions: Vec<String> = [format!("old {}", id(1))].into_iter().chain((2..=REMEMBERED + 3).map(after)).collect();
        let l = line(&versions.iter().map(String::as_str).collect::<Vec<_>>());
        let newest = id(REMEMBERED + 3);
        let mut cache = LineCache::default();
        l.snapshots.iter().for_each(|s| drop(if s.id == newest { &mut cache.snapshots } else { &mut cache.gone }.insert(s.id.clone(), s.clone())));
        keep_the_way(&mut cache);
        assert_eq!((cache.gone.len(), cache.gone.keys().next()), (REMEMBERED, Some(&id(3))));
        let now = LineView { snapshots: cache.snapshots.into_values().collect(), gone: cache.gone, ..LineView::default() };
        // The oldest that is kept still names the one before it. A device at
        // one from before that is asked.
        assert!(now.has(&newest, &l.at(&id(3))) && now.has(&newest, &l.at(&id(2))));
        assert!(!now.has(&newest, &l.at(&id(1))));
    }
}
