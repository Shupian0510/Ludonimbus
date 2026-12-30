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
//! **The same saves under two names.** A version made current again is a copy of
//! an older one, and may stand for more: a user gave up others for it. Which one a
//! device is at is what it noted. What another version has in it is told by what
//! that one says, never by saves that look the same ([`LineView::has`]). A device
//! that noted none, as it hasn't synced yet or its user is being asked, may be at any
//! that has its saves: each of them has to be in the other one, and what the device
//! itself put beside the history has to be, too ([`LineView::has_these`]).
//!
//! **Under no name yet.** Saves get to other devices without Ludonimbus, too:
//! Steam Cloud brings them, a memory card moves over, somebody copies the
//! files. A user sees them there, doesn't want them and goes back to the saves
//! they were played on from. Where they were played nobody hears of that, and
//! uploading them there would bring them back. So they go on top of a copy of
//! those saves only while nothing else came up since this device was at them
//! ([`LineView::may_be_passed_over`]). Whoever gave them up took something else
//! for them:
//!
//! - other saves: the copy takes the place of those;
//! - these very ones: then what was given up is kept beside the history, or
//!   takes a count of that device ([`crate::state::GameState::count_given_up`]),
//!   which no version has;
//! - these ones by hand, or in a question of Steam's: the files went back by
//!   themselves then, on a device that was at another version. A copy made of
//!   them names that one, and this version of Ludonimbus takes a count for it.
//!
//! What no program ever saw nobody can tell, nor what was given up for the very
//! version that is still the newest.
//!
//! What there was while these saves were still here is noted each time the line
//! is read and no progress is here that it lacks ([`There`]): none of it can be
//! what is played from then on. A version says of its own saves what there was
//! as they came to be ([`Info::before`](super::v2::Info::before)), and whether a
//! program saw them played ([`Info::played`](super::v2::Info::played)). A program
//! sees a session's start and its end. Files can be copied while the game is
//! open, so what the line had before wasn't played ([`LineView::were_played`]).
//!
//! **While the device sleeps.** Steam Cloud can put another device's saves there
//! in the middle of a session, and the game goes on with those. Nobody sees it,
//! and those were in the line before. So which ones they may be is noted as well
//! ([`There::near`]), and they count as new after such a session. When a user
//! chose what the device is at over such saves ([`There::over_news`]), nobody can
//! tell what the session went on from at all.

use super::decide::{Base, Local};
use super::known::Known;
use super::line::{LineCache, LineView};
use super::v2::IndexEntry;
use crate::vv::Vv;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The platform of a game Steam installed ([`crate::sync::platform`]): the
/// only one whose saves Steam Cloud may keep.
pub(crate) const STEAM: &str = "pc:steam";

/// What there was in the line when the saves on a device were last what it
/// synced last. What is played there from then on is none of that, however it
/// gets to other devices. Only Steam Cloud may put some of it here, while the
/// device sleeps.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct There {
    /// Of each device up to which version.
    #[serde(skip_serializing_if = "Vv::is_empty")]
    pub line: Vv,
    /// Those beside the history, by id, also where a user deleted them since.
    /// `None`: nobody noted them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub beside: Option<BTreeSet<String>>,
    #[serde(skip_serializing_if = "Near::is_empty")]
    pub near: Near,
    /// Whether the version it is at was chosen over saves that Steam Cloud may
    /// have ([`LineView::is_over_news`]). `None`: nobody has looked since it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub over_news: Option<bool>,
}

/// What of a line Steam Cloud may have for a device that is at one of its
/// versions ([`LineView::near`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Near {
    #[serde(skip_serializing_if = "Known::is_empty")]
    pub line: Known,
    /// Those beside the history, by id.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub beside: BTreeSet<String>,
}

impl Near {
    pub fn is_empty(&self) -> bool {
        self.line.is_empty() && self.beside.is_empty()
    }
}

/// How many versions that left their place beside the history stay noted as
/// having been there, the latest ones by id. Of an older one that is still in
/// "recently deleted" a device may ask once more.
const NOTED: usize = 200;

impl There {
    /// Nothing was noted.
    pub fn is_unknown(&self) -> bool {
        *self == There::default()
    }

    /// Whether version `s` of the history was there.
    pub fn has(&self, s: &IndexEntry) -> bool {
        let (device, n) = s.own();
        self.line.get(device) >= n
    }

    /// Whether `id` was there beside the history.
    pub fn was_beside(&self, id: &str) -> bool {
        self.beside.as_ref().is_some_and(|ids| ids.contains(id))
    }

    /// Whether all that is there `now` was.
    pub fn has_all(&self, now: &There) -> bool {
        self.line.contains(&now.line) && now.beside.iter().flatten().all(|id| self.was_beside(id))
    }

    /// What was noted `before` this counts, too. Of what lay beside the history
    /// that is what isn't there any more, for as long as "recently deleted" has it
    /// (`deleted`; `None`: nobody looked): a device that finds it there would take
    /// it for new otherwise.
    pub fn and_before(&mut self, before: &There, deleted: Option<&BTreeSet<String>>) {
        self.line.join(&before.line);
        let beside = self.beside.get_or_insert_default();
        let is_left = |id: &&String| !beside.contains(*id) && deleted.is_none_or(|ids| ids.contains(*id));
        let mut left: BTreeSet<String> = before.beside.iter().flatten().filter(is_left).cloned().collect();
        while left.len() > NOTED {
            left.pop_first();
        }
        self.near.beside.extend(before.near.beside.intersection(&left).cloned());
        beside.append(&mut left);
    }
}

/// The version this device was at when the game left a line. What is here came after
/// it since, or in its place.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LeftAt {
    pub id: String,
    /// What there was in that line then.
    pub there: There,
}

impl LeftAt {
    /// Whether `line` is as it was left: that version is the newest one, and nobody
    /// did anything there since. A user may have chosen it over what this device has
    /// by now, and only the copy beside the history says so.
    pub fn is_newest(&self, line: &LineView) -> bool {
        let usable = line.usable();
        let newest: Vec<&str> = usable.head_entries().map(|h| h.id.as_str()).collect();
        newest == [self.id.as_str()] && self.there.has_all(&line.there())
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

/// What a device is at ([`LineView::at_it`]).
struct AtIt<'a> {
    /// What it has seen: what is in it, and what it was chosen over.
    knows: Known,
    /// What was there when its saves came to be ([`LineView::there_before`]).
    before: Vv,
    /// The contents of what is in it, and its own.
    saves: BTreeSet<&'a str>,
}

/// The counts in `all` that `old` hasn't.
fn beyond<'a>(all: &'a Vv, old: &'a Vv) -> impl Iterator<Item = (&'a str, u64)> {
    all.iter().flat_map(|(device, last)| (old.get(device) + 1..=last).map(move |n| (device, n)))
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

    /// The same of saves that a device has without a note of a version: the history
    /// has them, each one that is exactly these is in `id`, and so is each of those
    /// that it `kept` itself ([`LineView::kept_by`]).
    pub fn has_these(&self, id: &str, content_hash: &str, kept: &[String]) -> bool {
        let inside = self.inside([id]);
        let mut these = self.history().filter(|s| !content_hash.is_empty() && s.content_hash == content_hash).peekable();
        these.peek().is_some() && these.all(|s| inside.has(s)) && kept.iter().all(|id| inside.ids.contains(id.as_str()))
    }

    /// The same of saves that a device knows to be progress of its own, whatever else
    /// has the same contents: it `kept` versions of them itself, and those are in
    /// `id`. Somebody saw them next to another one then, and chose.
    pub fn has_kept(&self, id: &str, kept: &[String]) -> bool {
        let inside = self.inside([id]);
        let is_in = |id: &String| inside.ids.contains(id.as_str()) || self.history().any(|s| s.id == *id && inside.has(s));
        !kept.is_empty() && kept.iter().all(is_in)
    }

    /// Those with these saves that `device` put beside the history: its own progress,
    /// whoever has a version with the same in the history. Somebody may have copied
    /// them to another device by hand, not have wanted them there, and gone back to
    /// older ones.
    pub fn kept_by(&self, device: &str, content_hash: &str) -> Vec<String> {
        self.beside().filter(|s| s.device_id == device && s.content_hash == content_hash).map(|s| s.id.clone()).collect()
    }

    /// Whether a user may have seen the progress that is `here`, played on from
    /// `base`, under another name or none, and have given it up for `newest`,
    /// which has the saves of `base`. Nobody can have where nothing else came up
    /// since these were here. That is as far as this device noted it
    /// ([`Local::there`]), and since they came to be ([`LineView::there_before`]):
    ///
    /// - `newest` takes the place of no other saves since: each version of those
    ///   is known, and has these very ones;
    /// - no others were put beside the history since, nor the ones that are here;
    /// - each of those versions was made of these saves, by going back to them or
    ///   by keeping them, or says that they were played on from the one it names
    ///   ([`Info::played`](super::v2::Info::played)), and has `base` in it or is
    ///   next to it: Steam Cloud can bring saves to a device that uploads them
    ///   before the one they were played on. Any other may have been put there by
    ///   hand, over what nobody saw, also one that is beside `base` and names none.
    ///
    /// Where this device slept ([`Local::slept`]) what Steam Cloud may have put in
    /// ([`There::near`]) counts as new, too, although it was there.
    pub fn may_be_passed_over(&self, newest: &IndexEntry, base: &Base, here: &Local) -> bool {
        let is_these = |s: &IndexEntry| !base.content_hash.is_empty() && s.content_hash == base.content_hash;
        let before = self.entry(&base.id).map_or_else(|| base.vv.clone(), |s| self.there_before(s));
        let mut there = before.clone();
        there.join(&here.there.line);
        let Some(since) = self.all_these(beyond(&newest.vv, &there), is_these) else { return true };
        let on_these = |s: &IndexEntry| s.parent.as_deref().is_some_and(|on| on == base.id || self.entry(on).is_some_and(is_these));
        // It says that these are in it, or it is one next to them.
        let at = self.entry(&base.id).map_or(&base.vv, |s| &s.vv);
        let says_so = |s: &IndexEntry| !s.vv.contains(at) || self.has(&s.id, base);
        let came_by_itself = |s: &&IndexEntry| s.id != base.id && !on_these(s) && !(s.was_played() && says_so(s));
        if since.iter().any(came_by_itself) {
            return true;
        }
        let near = &here.there.near;
        if here.slept {
            let in_its_place = newest.vv.iter().flat_map(|(device, last)| near.line.between(device, before.get(device) + 1, last).map(move |n| (device, n)));
            let others = |id: &String| self.entry(id).is_none_or(|s| !is_these(s));
            if self.all_these(in_its_place, is_these).is_none() || near.beside.iter().any(others) {
                return true;
            }
        }
        let is_here = |s: &IndexEntry| here.content_hash.as_ref() == Some(&s.content_hash);
        self.beside().any(|s| !is_these(s) && (is_here(s) || !here.there.was_beside(&s.id)))
    }

    /// The versions of the history with these `counts`. `None` when one of them
    /// isn't one that `is_these`, or isn't known.
    fn all_these<'a>(&self, counts: impl Iterator<Item = (&'a str, u64)>, is_these: impl Fn(&IndexEntry) -> bool) -> Option<Vec<&IndexEntry>> {
        let named = |own| self.history().filter(move |s| s.own() == own);
        counts.map(|own| named(own).next().filter(|_| named(own).all(&is_these))).collect()
    }

    /// The versions in the history, and those that left it ([`LineView::gone`]).
    fn history(&self) -> impl Iterator<Item = &IndexEntry> {
        self.snapshots.iter().chain(self.gone.values()).filter(|s| !s.is_side())
    }

    /// Those of them with the same saves as version `id`, but for that one.
    pub(crate) fn others_with(&self, content_hash: &str, id: &str) -> Vec<&IndexEntry> {
        self.history().filter(|s| s.id != id && s.content_hash == content_hash).collect()
    }

    /// Whether the saves `here` were played on from `base`, the version this device
    /// was at: a program saw that from start to end ([`Local::watched`]), and nobody
    /// had what came of it before.
    pub(crate) fn were_played(&self, here: &Local, base: &Base) -> bool {
        here.watched && !self.had_before(here, base)
    }

    /// Whether the line had the saves `here` already when this device was last at
    /// `base`, or read what there was ([`Local::there`]), or somebody gave them up,
    /// and they lie beside the history. Then they were put back, also where a program
    /// watched the session: it sees what they are at the start and at the end, and
    /// the files may be copied while the game is open.
    ///
    /// Of a version with these saves that came later that is so where they aren't
    /// from here ([`LineView::is_from_elsewhere`]): somebody brought them here before
    /// that version was in the cloud.
    pub(crate) fn had_before(&self, here: &Local, base: &Base) -> bool {
        let Some(hash) = here.content_hash.as_deref().filter(|hash| !hash.is_empty()) else { return false };
        let vv = self.entry(&base.id).filter(|s| !s.vv.is_empty()).map_or(&base.vv, |s| &s.vv);
        let was_there = |s: &&IndexEntry| vv.get(s.own().0) >= s.own().1 || here.there.has(s) || self.is_from_elsewhere(s, here, base);
        self.beside().any(|s| s.content_hash == hash) || self.history().filter(|s| s.content_hash == hash).any(|s| was_there(&s))
    }

    /// Whether version `s`, which has the saves `here`, didn't get them from this
    /// device, where they are on top of `base`:
    ///
    /// - another device was seen to play them ([`IndexEntry::was_played`]), and that
    ///   happens once;
    /// - or something is in them that this device hadn't: neither what there was when
    ///   the saves of `base` came to be ([`LineView::there_before`]), nor those, nor
    ///   what was played here since. The first one that a device with 1.1.1 made of a
    ///   Steam game doesn't say what is in it.
    ///
    /// One that says neither may be a copy of these: Steam Cloud brought them there,
    /// and that device was faster.
    fn is_from_elsewhere(&self, s: &IndexEntry, here: &Local, base: &Base) -> bool {
        if s.was_played() || s.parent.as_deref().is_some_and(|on| !went_on_from(s, self.entry(on))) {
            return true;
        }
        let before = self.entry(&base.id).map_or_else(|| base.vv.clone(), |s| self.there_before(s));
        let way = self.inside([base.id.as_str()]).ids;
        let made_since = way.iter().filter_map(|id| self.entry(id)).filter(|s| !here.there.has(s)).map(|s| s.content_hash.as_str());
        let these: BTreeSet<&str> =
            made_since.chain(here.made.iter().map(String::as_str)).chain([base.content_hash.as_str(), s.content_hash.as_str()]).collect();
        let known = self.inside([s.id.as_str()]).known;
        let news = known.devices().flat_map(|device| known.between(device, before.get(device) + 1, u64::MAX).map(move |n| (device, n)));
        self.all_these(news, |s| these.contains(s.content_hash.as_str())).is_none()
    }

    /// Those beside the history, also where they are known to be deleted
    /// ([`LineView::gone`]).
    fn beside(&self) -> impl Iterator<Item = &IndexEntry> {
        self.snapshots.iter().chain(self.gone.values()).filter(|s| s.is_side())
    }

    /// What there is in the line, for a device that looks at it now.
    pub fn there(&self) -> There {
        There { line: self.has_of_each(), beside: Some(self.beside().map(|s| s.id.clone()).collect()), ..There::default() }
    }

    /// What Steam Cloud may put on a device that is at `base` while that sleeps, as
    /// far as the line tells: another device's saves, which are one of the newest
    /// versions next to `base` or went on from it. In this order:
    ///
    /// 1. those newest versions, but for copies of what `base` went on from: they
    ///    bring nobody's progress;
    /// 2. what those have seen and `base` hasn't, again but for such copies: a user
    ///    may have given up what one of them went on from without having seen that
    ///    one;
    /// 3. whatever has the same contents as any of these, also beside the history.
    ///
    /// What the copies left out first have seen isn't in it. Else a handheld that
    /// sleeps in every session would be asked about after each.
    pub fn near(&self, base: &Base) -> Near {
        let at = self.at_it(base);
        let is_new = |s: &&IndexEntry| !at.saves.contains(s.content_hash.as_str());
        let mut line = Known::default();
        for newest in self.head_entries().filter(is_new) {
            newest.vv.iter().for_each(|(device, last)| line.add(device, 1, last));
        }
        let mut copies = Known::default();
        self.history().filter(|s| !is_new(s)).for_each(|s| copies.add(s.own().0, s.own().1, s.own().1));
        let mut line = line.without(&at.knows).without(&copies);
        let saves = self.saves_in(&line);
        for s in self.history().filter(|s| saves.contains(s.content_hash.as_str())) {
            line.add(s.own().0, s.own().1, s.own().1);
        }
        Near { line, beside: self.beside().filter(|s| saves.contains(s.content_hash.as_str())).map(|s| s.id.clone()).collect() }
    }

    /// Whether a user chose the version a device is at (`base`) over saves that
    /// Steam Cloud may put there while it sleeps. What is played there then may go
    /// on from what was given up for `base`.
    ///
    /// Those are what others played after this device did. So nothing of what there
    /// had been before its last progress, nor that itself (`past`), nor what `base`
    /// went on from, nor other versions with the contents of any of these. What
    /// nobody can look up may be such saves.
    ///
    /// `None` when `base` left the line: nobody can tell what it was chosen over.
    pub fn is_over_news(&self, base: &Base, past: &There) -> Option<bool> {
        self.entry(&base.id)?;
        let at = self.at_it(base);
        let mut old = at.before.clone();
        old.join(&past.line);
        let was_there = self.history().filter(|s| old.get(s.own().0) >= s.own().1).chain(self.beside().filter(|s| past.was_beside(&s.id)));
        let mut saves: BTreeSet<&str> = was_there.map(|s| s.content_hash.as_str()).chain([base.content_hash.as_str()]).collect();
        saves.remove("");
        let since = at.knows.devices().flat_map(|device| at.knows.between(device, old.get(device) + 1, u64::MAX).map(move |n| (device, n)));
        Some(self.all_these(since, |s| saves.contains(s.content_hash.as_str())).is_none())
    }

    /// The contents of those versions in `known` that can be looked up.
    fn saves_in(&self, known: &Known) -> BTreeSet<&str> {
        let these = self.history().filter(|s| known.has(s.own().0, s.own().1));
        these.map(|s| s.content_hash.as_str()).filter(|hash| !hash.is_empty()).collect()
    }

    /// What a device that has the saves of `base` is at: that version, and each
    /// newest one with the same contents.
    fn at_it<'a>(&'a self, base: &'a Base) -> AtIt<'a> {
        let same = |s: &&IndexEntry| s.id != base.id && !base.content_hash.is_empty() && s.content_hash == base.content_hash;
        let these: Vec<&IndexEntry> = self.entry(&base.id).into_iter().chain(self.head_entries().filter(same)).collect();
        let mut knows = self.inside(these.iter().map(|s| s.id.as_str())).known;
        knows.join(&base.knows);
        let mut saves = self.saves_in(&knows);
        saves.extend(Some(base.content_hash.as_str()).filter(|hash| !hash.is_empty()));
        let mut before = Vv::new();
        for s in these {
            // 1.1.1 says only what it takes the place of.
            if s.knows().is_none() {
                s.vv.iter().for_each(|(device, last)| knows.add(device, 1, last));
            }
            // And 0.6 went by time alone: nothing was given up for its versions.
            before.join(&if s.is_legacy() { s.vv.clone() } else { self.there_before(s) });
        }
        AtIt { knows, before, saves }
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
    /// - `like a1`: with the very saves of `a1`. Where it went on from that one they
    ///   came back, and are as old as that;
    /// - `unseen`: nobody saw its saves being played on from the one it names;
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
            let (there, played) = match parent.and_then(|id| line.get(id)) {
                Some(on) => {
                    let same = line.others_with(saves, name);
                    let came_back = same.iter().any(|s| s.was_played() || on.vv.get(s.own().0) >= s.own().1);
                    let played = says && !came_back && !is("restored") && !is("unseen");
                    let as_old = || {
                        same.iter().fold(Vv::new(), |mut all, s| {
                            all.join(&line.there_before(s));
                            all
                        })
                    };
                    (Some(if played { on.vv.clone().and(device, n - 1) } else { as_old() }), played)
                }
                None => (None, false),
            };
            let info = Info::that_knows(None, says.then(|| line.known_from(None, named).go_on(device, n, last)));
            let vv = match (is("0.6"), is("beside")) {
                (true, _) => Vv::legacy(device, n),
                (_, true) => beside,
                _ => Vv::next(bases, device, n - 1),
            };
            let has_all = |there: &Vv| vv.iter().all(|(of, last)| there.get(of) >= if of == device { last - 1 } else { last });
            let more = there.filter(|there| !has_all(there));
            line.snapshots.push(IndexEntry {
                id: name.into(),
                vv,
                info: info.map(|info| Info { before: more, played, ..info }),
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

        /// As it was when `last` was the last version.
        fn until(&self, last: &str) -> LineView {
            let until = self.snapshots.iter().position(|s| s.id == last).unwrap();
            let snapshots = self.snapshots[..=until].to_vec();
            LineView { heads: super::super::line::heads_of(&snapshots), snapshots, ..LineView::default() }
        }

        /// What a device noted that was in step when `last` was the last version.
        pub(crate) fn there_at(&self, last: &str) -> There {
            self.until(last).there()
        }

        /// The same of one that was at version `id` then.
        pub(crate) fn there_with(&self, id: &str, last: &str) -> There {
            There { near: self.until(last).near(&self.at(id)), ..self.there_at(last) }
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
        // b went back to a1 over a2, and c went on from a1. Nothing says that c
        // has what b chose in it, nor what d put aside. Who is at a1 still has
        // decided nothing, and gets what c made.
        let l = line(&["a1", "a2 on a1", "b1 on a2 like a1 restored", "c1 on a1", "c2 on a2", "d1 beside like a1"]);
        assert_eq!(l.in_it("c1", &l), "a1 c1");
        assert_eq!(l.in_it("c2", &l), "a1 a2 c2");
        for gone in [vec!["a2"], vec!["a1", "a2"]] {
            assert!(!l.forget(&gone).has("c2", &l.at("b1")), "{gone:?}");
        }
    }

    /// Which version they are is told by what is in them, so it may be any of those.
    #[test]
    fn saves_of_a_device_that_noted_no_version() {
        let l = line(&["a1", "b1 like a1", "c1 on a1", "c2 on c1 over b1"]);
        let has = |id: &str, saves: &str| l.has_these(id, saves, &[]);
        assert_eq!((has("c1", "a1"), has("c2", "a1")), (false, true));
        assert_eq!((has("c1", "x"), has("c1", "c1")), (false, true));
        // One that is cleaned up counts for as long as anybody knows of it.
        let with = |l: &LineView| l.has_these("c1", "a1", &[]);
        assert_eq!((with(&l.let_go(&["b1"])), with(&l.forget(&["b1"]))), (false, true));
        // Nobody can say what the saves of either are.
        assert!(!line(&["a1 like ", "b1 on a1"]).has_these("b1", "", &[]));

        // d's own, which it put beside the history. c got a copy of them, and what e
        // made goes on from d's: its user took those from there.
        let l = line(&["a1", "d1 on a1 beside", "c1 on a1 like d1", "c2 on c1", "e1 on d1 over c2 like d1 restored", "e2 on e1"]);
        let kept = |l: &LineView, device: &str, saves: &str| l.kept_by(device, saves).concat();
        assert_eq!((kept(&l, "d", "d1"), kept(&l, "c", "d1"), kept(&l, "d", "a1")), ("d1".into(), String::new(), String::new()));
        let has = |id: &str, device: &str| l.until(id).has_these(id, "d1", &l.kept_by(device, "d1"));
        assert_eq!((has("c2", "d"), has("c2", "a"), has("e2", "d")), (false, true, true));
        // Also when the user deleted it from there.
        assert_eq!((kept(&l.let_go(&["d1"]), "d", "d1"), kept(&l.forget(&["d1"]), "d", "d1")), ("d1".into(), String::new()));
    }

    /// Of what a device knows to be its own, by what it made of that: each of those,
    /// also one that has a place in the history.
    #[test]
    fn saves_a_device_knows_to_be_its_own() {
        let l = line(&["a1", "d1 on a1 beside like a1", "d2", "a2 on a1 over d2", "e1 on d1 over a2 like a1 restored", "e2 on e1"]);
        let has = |id: &str, kept: &[&str]| l.has_kept(id, &kept.iter().map(|id| id.to_string()).collect::<Vec<_>>());
        assert_eq!((has("a2", &[]), has("a2", &["d1"]), has("a2", &["d2"])), (false, false, true));
        assert_eq!((has("e2", &["d1"]), has("e2", &["d1", "d2"]), has("a2", &["d1", "d2"])), (true, true, false));
        assert!(!has("e2", &["d9"]), "one nobody has any more");
    }

    /// A line is as a device left it while what that was at is the newest version, and
    /// nothing came since: nor beside the history, where a user may have put what they
    /// gave up for that one.
    #[test]
    fn a_line_that_is_as_it_was_left() {
        let is_newest = |id: &str, there: &str, versions: &[&str]| {
            let l = line(versions);
            LeftAt { id: id.into(), there: l.there_at(there) }.is_newest(&l)
        };
        assert!(is_newest("a2", "a2", &["a1", "a2 on a1"]) && is_newest("a2", "a2", &["a1", "b1 beside on a1", "a2 on a1"]));
        assert!(!is_newest("a1", "a2", &["a1", "a2 on a1"]), "it knew that there was a newer one");
        assert!(!is_newest("a1", "b1", &["a1", "b1"]), "or another one");
        assert!(!is_newest("a1", "a1", &["a1", "b1 on a1"]) && !is_newest("a1", "a1", &["a1", "b1 beside on a1"]));
        assert!(!is_newest("a1", "b1", &["a1", "b1 on a1 like a1 restored"]), "one with the very same saves is another one");
    }

    /// The saves "x" were played on a device that was in step when `there` was the
    /// line's last version. It is at a1, and the last of `versions` has its saves:
    /// whether its user may have passed those over.
    fn may_have_passed(versions: &[&str], there: &str) -> bool {
        let l = line(versions);
        l.may_be_passed_over(l.snapshots.last().unwrap(), &l.at("a1"), &played(&l, there))
    }

    fn played(l: &LineView, there: &str) -> Local {
        Local { content_hash: Some("x".into()), there: l.there_at(there), ..Local::default() }
    }

    #[test]
    fn other_saves_that_came_since_may_be_what_was_passed_over() {
        let back_from_b1 = ["a1", "b1 on a1", "z1 on a1 over b1 like a1 restored"];
        assert!(may_have_passed(&back_from_b1, "a1"));
        assert!(!may_have_passed(&back_from_b1, "b1"), "it was there before");
        assert!(may_have_passed(&["a1", "old b1 on a1", "old restored z1 on a1 over b1 like a1"], "a1"));
        // Only the very saves of a1 came since.
        assert!(!may_have_passed(&["a1", "b1 on a1 like a1", "z1 on b1 like a1"], "a1"));
        // Also when they were in one that was there, too.
        assert!(may_have_passed(&["a1", "c1 on a1", "b1 on a1 like c1", "z1 on a1 over b1 like a1 restored"], "c1"));
        // Nobody can say what the saves of either are.
        let l = line(&["a1 like ", "b1 on a1 like ", "z1 on b1 like "]);
        assert!(l.may_be_passed_over(l.get("z1").unwrap(), &l.at("a1"), &played(&l, "a1")));

        // One that left the line, as long as anybody knows of it, and then for
        // good: nobody has b1 any more, or z2 is the first of its device.
        let l = line(&back_from_b1);
        let passed =
            |l: &LineView, there: &str| l.may_be_passed_over(l.get("z1").unwrap(), &line(&back_from_b1).at("a1"), &played(&line(&back_from_b1), there));
        for gone in [&["b1"][..], &["a1", "b1"]] {
            assert!(passed(&l.let_go(gone), "a1") && passed(&l.forget(gone), "a1"), "{gone:?}");
            assert!(!passed(&l.let_go(gone), "b1") && !passed(&l.forget(gone), "b1"), "{gone:?}");
        }
        assert!(may_have_passed(&["a1", "z2 on a1 like a1"], "a1"), "z1 was given up");
        let l = line(&["a1", "b1 on a1 like a1", "z1 on b1 like a1"]);
        let passed = |l: &LineView| l.may_be_passed_over(l.get("z1").unwrap(), &l.at("a1"), &played(l, "a1"));
        assert!(!passed(&l) && !passed(&l.let_go(&["b1"])) && passed(&l.forget(&["b1"])));
        // Two devices count as the same one, and one of them had others (#389).
        let mut two = l.clone();
        two.snapshots.push(IndexEntry { id: "b1 of the other".into(), content_hash: "other".into(), ..l.get("b1").unwrap().clone() });
        assert!(passed(&two));
    }

    #[test]
    fn saves_put_there_by_hand_say_nothing_of_what_was_there() {
        // z was at c1 and has a1's saves again, as nobody saw how. There may have
        // been others in between.
        let by_hand = ["a1", "c1 on a1", "z1 on c1 like a1"];
        assert!(may_have_passed(&by_hand, "c1"));
        // Those that were made of them say no more.
        assert!(may_have_passed(&["a1", "c1 on a1", "b1 on c1 like a1", "z1 on b1 like a1"], "c1"));
        assert!(!may_have_passed(&["a1", "c1 on a1", "b1 on c1 like a1", "z1 on b1 like a1"], "b1"));
        // By going back to them, or by keeping them.
        for z1 in ["z1 on a1 over c1 like a1 restored", "z1 on a1 over c1 like a1"] {
            assert!(!may_have_passed(&["a1", "c1 on a1", z1], "c1"), "{z1}");
        }
        // d's were seen to be played, and are b1's. They take the place of b1 where
        // they take that of c1: c put its own over b1, and 1.1.1 doesn't say whether
        // anybody saw b1 then. Whoever put d's on top of b1 itself did.
        for (d1, may_have) in [("d1 on a1 over c1 like b1", true), ("d1 on a1 like b1", false), ("d1 on a1 over b1 like b1", false)] {
            let l = line(&["a1", "b1 on a1 unseen", "old c1 on a1 over b1", d1]);
            let newest = l.get("d1").unwrap();
            assert!(newest.was_played());
            assert_eq!(l.may_be_passed_over(newest, &l.at("b1"), &played(&l, "c1")), may_have, "{d1}");
        }
        // Also where it takes the place of nothing else: it is beside a1 then, and
        // doesn't say where its saves come from.
        for z1 in ["z1 on c1 like a1", "z1 like a1"] {
            let beside = ["c1", "a1 on c1", z1];
            assert!(may_have_passed(&beside, "a1") && !may_have_passed(&beside, "z1"), "{z1}");
        }
        // Whoever takes one of the two says that it goes on from it. The other one
        // still doesn't.
        let taken = ["a1", "z1 like a1", "d1 on a1 over z1 like a1"];
        assert!(may_have_passed(&taken, "a1") && !may_have_passed(&taken, "z1"));
        // What a1 was chosen over isn't what was there.
        assert!(may_have_passed(&["b1", "c1 on b1", "a1 on b1 over c1", "z1 on c1 like a1 unseen"], "a1"));
        // Steam brought them to a, which uploaded them before z had: that one says
        // that it saw them played on c1. 1.1.1 can't say it.
        assert!(!may_have_passed(&["c1", "a1", "z1 on c1 like a1"], "a1"));
        for z1 in ["z1 on c1 like a1 unseen", "old z1 on c1 like a1"] {
            assert!(may_have_passed(&["c1", "a1", z1], "a1"), "{z1}");
        }
        // Whoever has them by hand knows from z1 that c1 was there before, and
        // that is no word of having seen them played on it.
        let next_to_it = ["c1", "a1", "z1 on c1 like a1", "b1 on c1 like a1 unseen"];
        let l = line(&next_to_it);
        assert!(l.get("b1").unwrap().info.as_ref().unwrap().before.is_none());
        assert!(may_have_passed(&next_to_it, "a1") && may_have_passed(&next_to_it, "z1"));
        // It chose them over d1, whether anybody still has c1 or not.
        let l = line(&["c1", "d1", "a1", "z1 on c1 over d1 like a1"]);
        let (at, x) = (l.at("a1"), played(&l, "a1"));
        for l in [l.clone(), l.let_go(&["c1"]), l.forget(&["c1"])] {
            assert!(!l.may_be_passed_over(l.get("z1").unwrap(), &at, &x));
        }
        // Once a1 is cleaned up nobody knows that z1 was made of it. It counts as
        // one by hand then, and was made of what this device was at.
        let l = line(&["a1", "c1 on a1", "z1 on a1 over c1 like a1 restored"]);
        let (at, x) = (l.at("a1"), played(&l, "c1"));
        for l in [l.let_go(&["a1"]), l.forget(&["a1"])] {
            assert!(!l.may_be_passed_over(l.get("z1").unwrap(), &at, &x));
        }
    }

    #[test]
    fn what_was_put_beside_the_history_since_may_be_it() {
        let kept = ["a1", "b1 on a1 beside", "z1 on a1 like a1"];
        assert!(may_have_passed(&kept, "a1"));
        assert!(!may_have_passed(&kept, "b1"), "it was there before");
        assert!(!may_have_passed(&["a1", "b1 on a1 beside like a1", "z1 on a1 like a1"], "a1"));
        // The very saves that are here were given up, whenever that was.
        assert!(may_have_passed(&["a1", "b1 on a1 beside like x", "z1 on a1 like a1"], "b1"));
        // It counts as long as anybody knows of it. A device that never noted
        // what was beside the history can't say that it was there.
        let l = line(&kept);
        let passed = |l: &LineView, x: &Local| l.may_be_passed_over(l.get("z1").unwrap(), &l.at("a1"), x);
        let (before, unknown) = (played(&l, "a1"), There { beside: None, ..l.there_at("b1") });
        assert!(passed(&l.let_go(&["b1"]), &before) && !passed(&l.forget(&["b1"]), &before));
        let unknown = Local { there: unknown, ..played(&l, "b1") };
        assert!(passed(&l, &unknown) && !passed(&l.forget(&["b1"]), &unknown));
    }

    /// Steam may have brought what was newest while this device slept, whenever
    /// that came up: what is here went on from it, and was given up for a1's saves.
    #[test]
    fn what_was_newest_may_have_come_while_the_device_slept() {
        let l = line(&["a1", "b1 on a1", "c1 on a1 like a1", "z1 on a1 over b1,c1 like a1 restored"]);
        let there = l.there_with("a1", "c1");
        let passed =
            |l: &LineView, slept: bool| l.may_be_passed_over(l.get("z1").unwrap(), &l.at("a1"), &Local { slept, there: there.clone(), ..played(l, "c1") });
        assert!(passed(&l, true) && !passed(&l, false));
        assert!(passed(&l.let_go(&["b1"]), true) && passed(&l.forget(&["b1"]), true));
        // It is still newest itself: nobody gave it up for z1.
        let l = line(&["a1", "b1 on a1", "c1 on a1 like a1", "z1 on a1 over c1 like a1 restored"]);
        assert!(!passed(&l, true));
    }

    /// The same, for `versions` whose last one is a copy of what this device was
    /// at (`at`): it slept, and noted what there was as `last` was the last one.
    fn may_have_passed_asleep(versions: &[&str], at: &str, last: &str) -> bool {
        let l = line(versions);
        let here = Local { slept: true, there: l.there_with(at, last), ..played(&l, last) };
        l.may_be_passed_over(l.snapshots.last().unwrap(), &l.at(at), &here)
    }

    #[test]
    fn what_steam_may_bring_went_on_from_what_a_user_gave_up() {
        // e2 came to this device while it slept, and was played on. It went on
        // from e1, which the user gave up for a1 without having seen e2.
        let e2 = ["a1", "e1 on a1", "e2 on e1", "z1 on a1 over e1 like a1 restored"];
        assert!(may_have_passed_asleep(&e2, "a1", "e2"));
        // Not where e1 was given up for what this device is at, nor where that
        // went on from it.
        assert!(!may_have_passed_asleep(&["e1", "a1 on e1", "e2 on e1", "z1 on a1 like a1"], "a1", "e2"));
        // e1 has a second name, in the history or beside it.
        let named = ["a1", "e1 on a1", "f1 on a1 like e1", "b1 on a1 over f1 like a1 restored", "z1 on b1 like a1"];
        assert!(may_have_passed_asleep(&named, "a1", "f1"));
        let kept = ["a1", "e1 on a1", "f1 on a1 beside like e1", "z1 on a1 like a1"];
        assert!(may_have_passed_asleep(&kept, "a1", "f1") && !may_have_passed(&kept, "f1"));
        // Nobody can say what f1 was once it is cleaned up.
        let l = line(&kept);
        let here = Local { slept: true, there: l.there_with("a1", "f1"), ..played(&l, "f1") };
        assert!(l.forget(&["f1"]).may_be_passed_over(l.get("z1").unwrap(), &l.at("a1"), &here));
        // w1 was there before this device played a2: 1.1.1 had put a1 on top of it,
        // whatever was in that.
        assert!(!may_have_passed_asleep(&["old w1", "old steam a1 on w1", "a2 on a1", "c1 on w1", "z1 on a2 like a2 restored"], "a2", "c1"));
        // Steam had brought e1 before the game was started this time.
        let started_on = ["a1", "e1 on a1", "z1 on e1 like e1"];
        let l = line(&started_on);
        let here = Local { slept: true, there: l.there_with("a1", "e1"), ..played(&l, "e1") };
        assert!(!here.there.near.is_empty() && !l.may_be_passed_over(l.get("z1").unwrap(), &l.at("e1"), &here));
    }

    /// What is near a device at version `at`, by id. A version that nobody knows
    /// any more counts as a number of its device.
    fn near(l: &LineView, at: &str) -> String {
        near_to(l, &l.at(at))
    }

    fn near_to(l: &LineView, at: &Base) -> String {
        let near = l.near(at);
        let counts = near.line.devices().flat_map(|device| near.line.between(device, 0, 99).map(move |n| format!("{device}{n}")));
        counts.chain(near.beside.iter().cloned()).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn what_is_near_has_other_saves_than_a_device_ever_had() {
        // b makes a1 the newest again every day, and a goes on from it.
        let versions = ["a1", "a2 on a1", "b1 on a1 over a2 like a1 restored", "a3 on a2", "c1 on a1", "d1 beside", "d2 on a1 beside like c1"];
        let l = line(&versions);
        assert_eq!(near(&l, "a3"), "c1 d2");
        assert_eq!(near(&l, "c1"), "a2 a3");
        // a2 was given up for b1, which has the very same saves as a1.
        assert_eq!(near(&l, "a1"), "a3 c1 d2");
        assert_eq!(near(&l.forget(&["a2"]), "c1"), "a2 a3");
        // Only the newest ones bring anything: what b1 has seen besides is gone.
        let l = line(&versions[..3]);
        assert_eq!((near(&l, "a2").as_str(), near(&l, "a1").as_str()), ("", ""));
        let l = line(&["a1", "a2 on a1", "b1 on a1 over a2 like a1 restored", "c1 on a1"]);
        assert_eq!((near(&l, "c1").as_str(), near(&l, "a2").as_str()), ("", "c1"));
        // Nor does a copy of what this device went on from, or that itself, also once
        // it is cleaned up.
        assert_eq!(near(&line(&["a1", "b1 on a1 like a1 restored", "a2 on a1", "c1 on b1"]), "a2"), "c1");
        assert_eq!(near(&line(&["a1", "a2 on a1", "c1 on a1"]).forget(&["a1"]), "a2"), "c1");
        let l = line(&["a1", "b1 on a1 like a1 restored", "c1 on b1"]);
        assert_eq!(near_to(&l.forget(&["a1"]), &l.at("a1")), "c1");
        // Its user passed c1 over, and only this device still knows of that.
        assert_eq!(near_to(&l, &Base { knows: l.known("c1"), ..l.at("a1") }), "");
        // Of the same saves twice both are.
        let l = line(&["a1", "e1 on a1", "b1 on a1 over e1 like a1 restored", "f1 on a1 like e1", "c1 on a1"]);
        assert_eq!(near(&l, "c1"), "e1 f1");
    }

    #[test]
    fn what_a_device_notes_of_a_line() {
        let l = line(&["a1", "a2 on a1", "a3 on a2", "c1 on a1", "d1 beside"]);
        let there = l.there();
        assert!(there.was_beside("d1") && !there.was_beside("c1") && !There::default().was_beside("d1"));
        assert!(there.has(l.get("a3").unwrap()) && !l.there_at("a2").has(l.get("a3").unwrap()));
        // Deleted, and known to be.
        assert!(l.let_go(&["d1"]).there().was_beside("d1"));
    }

    /// A user who deletes what lies beside the history doesn't make it new: it is
    /// still there, in "recently deleted".
    #[test]
    fn what_was_beside_the_history_stays_noted() {
        let ids = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect::<BTreeSet<_>>();
        let there =
            |beside: &[&str], near: &[&str]| There { beside: Some(ids(beside)), near: Near { beside: ids(near), ..Near::default() }, ..There::default() };
        let before = There { line: Vv::next([], "a", 1), ..there(&["b1", "b2", "b3"], &["b1", "b3"]) };
        let now = There { line: Vv::next([], "b", 1), ..there(&["b3", "b4"], &[]) };
        let after = |deleted: Option<&[&str]>| {
            let mut now = now.clone();
            now.and_before(&before, deleted.map(ids).as_ref());
            assert_eq!((now.line.get("a"), now.line.get("b")), (2, 2));
            (now.beside.unwrap(), now.near.beside)
        };
        assert_eq!(after(None), (ids(&["b1", "b2", "b3", "b4"]), ids(&["b1"])), "nobody looked there");
        assert_eq!(after(Some(&["b1", "c1"])), (ids(&["b1", "b3", "b4"]), ids(&["b1"])));
        assert_eq!(after(Some(&[])), (ids(&["b3", "b4"]), ids(&[])));
        // Not for good.
        let many: BTreeSet<String> = (0..NOTED + 5).map(|n| format!("c{n:04}")).collect();
        let mut kept = now.clone();
        kept.and_before(&There { beside: Some(many.clone()), ..There::default() }, None);
        assert_eq!(kept.beside.unwrap(), many.into_iter().skip(5).chain(ids(&["b3", "b4"])).collect());
        // One that never noted any has none before.
        let mut first = there(&["b3"], &[]);
        first.and_before(&There::default(), None);
        assert_eq!(first, there(&["b3"], &[]));
    }

    /// The version a device is at was chosen over what somebody played after this
    /// device had progress of its own. Steam may still have that.
    #[test]
    fn what_was_chosen_over_later_progress() {
        let of = |versions: &[&str], at: &str, past: &str| {
            let l = line(versions);
            let past = if past.is_empty() { There::default() } else { l.there_at(past) };
            l.is_over_news(&l.at(at), &past)
        };
        let chosen = ["a1", "b1 on a1", "c1 on a1 over b1 like a1 restored"];
        assert_eq!(of(&chosen, "c1", "a1"), Some(true));
        assert_eq!(of(&chosen, "a1", "a1"), Some(true), "c1 is the newest, and has these very saves");
        assert_eq!(of(&chosen, "c1", "b1"), Some(false), "played here since");
        assert_eq!(of(&chosen, "c1", ""), Some(true), "this device never made any");
        // Another device heard of what was played here, and its user kept theirs.
        let kept = ["a1", "b1 on a1", "d1 on a1", "c1 on b1 over d1 like b1"];
        assert_eq!([of(&kept, "c1", "a1"), of(&kept, "c1", "d1")], [Some(true), Some(false)]);
        // Nothing was given up for what went on by itself.
        assert_eq!(of(&["a1", "b1 on a1", "c1 on b1"], "c1", ""), Some(false));
        assert_eq!(of(&["a1", "b1 on a1", "c1 on a1 over b1 like a1 restored", "d1 on c1"], "d1", "a1"), Some(false));
        // Other names for what was there already.
        assert_eq!(of(&["a1", "b1 on a1", "d1 on a1 like b1", "c1 on a1 over b1,d1 like a1 restored"], "c1", "b1"), Some(false));
        assert_eq!(of(&["a1", "b1 on a1 beside", "d1 on a1 like b1", "c1 on a1 over d1 like a1 restored"], "c1", "b1"), Some(false));
        assert_eq!(of(&["a1", "b1 on a1 like a1", "c1 on a1 over b1 like a1 restored"], "c1", "a1"), Some(false));
        let empty = ["a1 like ", "b1 on a1 like ", "c1 on a1 over b1 like a1 restored"];
        assert_eq!(of(&empty, "c1", "a1"), Some(true), "nobody can say what the saves of either are");
        // What nobody can look up any more may be news.
        let l = line(&chosen);
        let over = |l: &LineView, at: &Base| l.is_over_news(at, &line(&chosen).there_at("a1"));
        assert_eq!([l.let_go(&["b1"]), l.forget(&["b1"])].map(|l| over(&l, &l.at("c1"))), [Some(true); 2]);
        assert_eq!(over(&l.forget(&["c1"]), &l.at("c1")), None);
        // 1.1.1 says only what it takes the place of, and 0.6 went by time.
        assert_eq!(of(&["old a1", "old b1 on a1", "old c1 on a1", "old c2 on c1 over b1"], "c2", "a1"), Some(true));
        assert_eq!(of(&["old a1", "old b1 on a1", "old b2 on b1"], "b2", ""), Some(false));
        assert_eq!(of(&["a1 0.6", "b1 0.6"], "b1", ""), Some(false));
        assert_eq!(of(&["a1 0.6", "b1 0.6", "c1 on b1"], "c1", ""), Some(false));
        assert_eq!(of(&["b1 0.6", "b2 0.6"], "b2", ""), Some(false));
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
        let l = line(&["b1", "b2 on b1", "d1 on b2", "z1 on b2 over d1 like b2 restored"]);
        assert!(!passed(&l, "b2") && passed(&l, "z1"));
        // Once b2 is cleaned up what it takes the place of is what this device noted.
        let (at, gone) = (went_on.at("b2"), went_on.forget(&["b2"]));
        assert!(!gone.may_be_passed_over(gone.get("z1").unwrap(), &at, &steams));
        // Chosen over d1, which may be what somebody played on from those saves.
        let l = line(&["b1", "d1 on b1", "b2 on b1 over d1"]);
        assert!(passed(&l, "b2"));
        // This device had that before Steam brought any.
        let here = Local { there: l.there_at("d1"), ..steams.clone() };
        assert!(!l.may_be_passed_over(l.get("b2").unwrap(), &l.at("b2"), &here));
        // Whoever played on from b2 made sure of it, or asked.
        let l = line(&["b1", "d1 on b1", "b2 on b1 over d1", "b3 on b2"]);
        assert!(!l.may_be_passed_over(l.get("b3").unwrap(), &l.at("b3"), &steams));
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
