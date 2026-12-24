//! What a sync should do (docs/archive/plan-v2.md, section 5.2): one pure function
//! from "what this device has" and "what the save line looks like" to an
//! action. No clocks: only version vectors and content hashes. Of the times of
//! the files here it takes no more than whether one of them was written since
//! the last sync, and only to ask where it wouldn't ([`Local::may_be_others`]).
//!
//! [`decide`] takes a [`Local`] (the content hash of the saves on this
//! device, and its [`Base`]: the snapshot it synced last) and a
//! [`super::line::LineView`]. It reads nothing else and does nothing:
//! transferring, asking the user and remembering the new base are up to the
//! caller.
//!
//! The words of the table:
//! - The saves here *changed* when their hash differs from the base's.
//! - *The head* is the one newest version of the line. Several heads with
//!   the same content hash are one version under several names and count as
//!   one head; actions name the last of them in the view (which one makes no
//!   difference).
//! - The head *is the base* when it has the base's id, or its content hash:
//!   a copy that was made current since. Not such a copy when other saves are
//!   back here that didn't go on from the base ([`went_on_from`]).
//! - The head *has the base in it* when its saves went on from the base, or a
//!   user passed the base over for it ([`LineView::has`]). That its vector
//!   contains the base's doesn't say so: a version may take the place of
//!   others without having them ([`super::lineage`]).
//!
//! | saves here | the line | action |
//! |---|---|---|
//! | unchanged | the head is the base | nothing |
//! | unchanged | the head has the base in it | pull it |
//! | any | the base is gone from the line and has every head in it | push, built on the heads and the base |
//! | unchanged | the head doesn't have the base in it, or nobody can tell | conflict: the head, or the saves here |
//! | changed | the head is the base | push, built on the base |
//! | changed | a head that is not the base | conflict: the head, or the saves here |
//! | same as the head | whatever the vectors say | no transfer, no question: adopt the head as the base |
//! | any | several heads with different contents | conflict: the heads, and the saves here unless a candidate already stands for them |
//! | none | a head | pull it (heads with different contents: conflict among them) |
//! | any | empty | push (first upload); nothing without saves |
//! | any | the base is kept beside the history | as with no base |
//!
//! **Same content, no transfer.** Saves here that are byte-identical to the
//! head never cause a transfer or a question, whatever the vectors say: two
//! devices that made the same change, or uploaded the same saves while
//! offline, have nothing to settle. [`Action::Adopt`] tells the caller to
//! remember that head as the base.
//!
//! **The head doesn't have the base in it.** What this device synced last is
//! not part of the newest version: its upload is still waiting on this
//! device, or was removed from the cloud while it was one side of a fork, or
//! is kept on the side; or the newest version was put on top of it by a
//! device that never had it (#367). The saves here then hold progress the
//! head doesn't. Pulling would overwrite it, and pushing would put it in
//! front of what the other devices made without anyone choosing. So the user
//! is asked, with the saves here as a candidate, although they did not
//! change. The same goes when nobody can tell, because 1.1.1 or older made
//! that version: [`older_app`] says on which device.
//!
//! **The base has every head in it.** What this device synced last left the
//! line, and the heads are older versions of what the saves here grew from
//! (the base was let go because a pack of it was gone, section 3.4, or the
//! cloud lost it). Nothing of another device's is overwritten by pushing, so
//! the saves here are pushed on top of the heads and the base, without a
//! question.
//!
//! **Incomplete versions.** A snapshot marked as missing a pack
//! ([`super::v2::Mark`]) plays no part here: [`decide`] works on
//! [`LineView::usable`]. It is no head, nothing to pull and nothing to
//! adopt. A device whose saves grew from it (its base) pushes on top of it
//! as on top of any version that left the line (the row above), so its new
//! version contains it. A device that never had it pushes on what it had;
//! should the incomplete one be repaired later, the two are a fork like any
//! other and the user chooses once. One that is let go is in "recently
//! deleted" and counts for nothing. [`settle`] is not limited this way: a
//! version the user makes current is built on every head, the incomplete
//! ones included, and so ends them.
//!
//! **Several heads with different contents.** Somebody has to choose, on
//! whichever device syncs next. The saves here are one more candidate unless
//! a candidate already stands for them: they equal a head, or they are
//! unchanged from a base some head has in it.
//!
//! **The base's vector.** The base need not be in the line any more
//! (retention removed it, or this device's state is older than the cloud),
//! so what this device noted of it then is used: its vector, and what it had
//! in it. While it is still there, the line says both. That is the same for a
//! snapshot of the new layout, and all there is for one of the 0.6 layout,
//! which has no vector in the cloud: a device upgraded from 0.6 passes
//! [`Base::vv`] empty. Once such a base is gone nothing is known of it, and
//! it counts as in every head, "the cloud moved on from what I had", which is
//! how 0.6 decides.
//!
//! **No base.** A device that never synced this line, or lost its state.
//! Saves that equal a version in the line's history are taken to be that
//! version, unchanged: a head that has it in it is pulled instead of asking
//! (0.6 does the same for a known older version). Saves that equal nothing
//! are changed. Snapshots kept on the side do not count as history here: that
//! is where the saves of a conflict nobody answered yet are kept, and finding
//! them there must not answer it.
//!
//! **A base beside the history.** A version kept on the side has no place
//! among the line's versions: what its vector says can't be compared with
//! theirs. A device is at one only for a moment, or after something broke
//! off: its own version made with no base went there on its way up (it was
//! made offline before this device ever synced the line again,
//! `sync::queue`), or a version restored from there didn't become the
//! newest one yet. The saves here are compared with the line as with no
//! base: they are asked about unless they equal a version of the history.
//!
//! **A base that names no version.** A device that comes to the line with
//! saves another device already settled the question for
//! ([`crate::versions`]) passes a base without an id and without a vector:
//! unchanged, and in every head. It pulls.
//!
//! **After a question.** The side the user picked takes the place of the one
//! it was shown against, and of nothing else ([`over`]): any other newest
//! version stays one, and is asked about next. What the user does to the
//! whole line (a version made current again, an import, coming to another
//! line) goes on top of every head instead ([`settle`]) and is the only one
//! afterwards. [`next_vv`] turns the bases of a push into the new snapshot's
//! vector.
//!
//! **Nobody to ask.** A device doesn't ask about the saves of a game that
//! Steam Cloud keeps there. Where they don't show that they go on from the
//! newest version they become one more newest version beside it ([`beside`]),
//! and the devices Ludonimbus syncs ask.
//!
//! Manifests the view could not read play no part here; reporting them is
//! the caller's business.

use super::known::Known;
use super::line::LineView;
use super::lineage::STEAM;
use super::v2::IndexEntry;
use crate::vv::{self, Vv};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

/// The snapshot this device synced last on a line: uploaded, pulled or
/// adopted.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Base {
    /// Empty when the saves here are known to be an older version of the
    /// line without any sync on it ([`crate::state::GameState::behind`]).
    pub id: String,
    /// Empty when the device doesn't know it (state written by 0.6): the
    /// line is then asked, by `id`.
    pub vv: Vv,
    /// The content hash of the saves here right after that sync.
    pub content_hash: String,
    /// The device that made it, by id. Empty in a state written by 1.1.1 or
    /// older, which noted no more than the above.
    pub by: String,
    /// What was in it ([`LineView::known`]), and in the saves here that it
    /// replaced ([`in_these`]). Empty like `by`.
    pub knows: Known,
}

impl Base {
    /// The version `s` of `line`.
    pub fn of(s: &IndexEntry, line: &LineView) -> Base {
        Base { id: s.id.clone(), vv: s.vv.clone(), content_hash: s.content_hash.clone(), by: s.device_id.clone(), knows: line.known(&s.id) }
    }

    /// Whether version `s` was in this one, which left the line since. By its
    /// vector alone when 1.1.1 or older noted it, and then not for a game
    /// whose saves Steam Cloud may have kept ([`super::lineage`]).
    fn had(&self, s: &IndexEntry) -> bool {
        let (device, n) = s.own();
        let known = match self.by.is_empty() {
            true => s.platform != STEAM,
            false => self.knows.has(device, n),
        };
        known && self.vv.contains(&s.vv)
    }
}

/// What this device has of a line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Local {
    /// The content hash of the saves here; `None` = there are none.
    pub content_hash: Option<String>,
    /// `None` = this device never synced the line, or forgot.
    pub base: Option<Base>,
    /// When the saves here aren't the base's, others may have taken their
    /// place, instead of the game going on from them: no file was written
    /// since that sync, or a newer version was being put here and nobody noted
    /// what came of it.
    pub may_be_others: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Nothing,
    /// The saves here already are this head: remember it as the base,
    /// transfer nothing.
    Adopt {
        id: String,
    },
    /// Replace the saves here with this head.
    Pull {
        id: String,
    },
    /// Upload the saves here as a new snapshot.
    Push {
        /// The vectors the new snapshot's vector is built from
        /// ([`next_vv`]): the base normally, every head when that closes a
        /// fork, none on a first upload.
        bases: Vec<Vv>,
        /// The snapshot the saves here went on from; it may no longer be in
        /// the line. `None` when nobody can tell.
        parent: Option<String>,
        /// What the new snapshot has in it besides itself
        /// ([`super::v2::Info::knows`]). `bases` say what it takes the
        /// place of, which may be more.
        knows: Known,
    },
    /// The user has to choose.
    Conflict {
        /// Heads of the line, oldest first.
        candidates: Vec<String>,
        /// The saves here are one more choice. They are not when there are
        /// none, or when a candidate already stands for them.
        local_is_candidate: bool,
    },
}

/// What to do about one save line on this device: the table at the top of
/// this file. Snapshots marked as missing a pack are left out
/// ([`LineView::usable`]).
pub fn decide(local: &Local, line: &LineView) -> Action {
    decide_on(&compared(local, line), &line.usable())
}

/// `local` as it is compared with `line`: a base beside the history counts
/// as none.
fn compared<'a>(local: &'a Local, line: &LineView) -> Cow<'a, Local> {
    match local.base.as_ref().is_some_and(|b| line.get(&b.id).is_some_and(IndexEntry::is_side)) {
        true => Cow::Owned(Local { base: None, ..local.clone() }),
        false => Cow::Borrowed(local),
    }
}

fn decide_on(local: &Local, line: &LineView) -> Action {
    let heads: Vec<&IndexEntry> = line.head_entries().collect();
    let Some(&head) = heads.last() else {
        return match local.content_hash {
            Some(_) => settle(local, line),
            None => Action::Nothing,
        };
    };
    let candidates = || heads.iter().map(|h| h.id.clone()).collect();
    let forked = heads.iter().any(|h| h.content_hash != head.content_hash);

    let Some(mine) = local.content_hash.as_deref() else {
        // Nothing here that a pull could overwrite.
        if forked {
            return Action::Conflict { candidates: candidates(), local_is_candidate: false };
        }
        return Action::Pull { id: head.id.clone() };
    };
    if !forked && head.content_hash == mine {
        if local.base.as_ref().is_some_and(|b| heads.iter().any(|h| h.id == b.id)) {
            return Action::Nothing;
        }
        return Action::Adopt { id: head.id.clone() };
    }
    let base_is_head = went_on_from(local, line).is_some();

    // `in_a_head`: some head has what the saves here went on from in it.
    let has = |base: &Base| heads.iter().any(|h| line.has(&h.id, base));
    let (changed, in_a_head) = match &local.base {
        Some(base) => (base.content_hash != mine, has(base)),
        // No memory of a sync: saves that equal a version of the line are
        // that version.
        None => {
            let same: Vec<&IndexEntry> = same_saves(mine, line).collect();
            (same.is_empty(), same.iter().any(|s| has(&Base::of(s, line))))
        }
    };

    // The base left the line, and had every head in it.
    if let Some(base) = local.base.as_ref().filter(|b| !in_a_head && line.get(&b.id).is_none()) {
        if !base.vv.is_empty() && heads.iter().all(|h| base.had(h)) {
            return settle(local, line);
        }
    }

    if forked {
        let stands_for_local = heads.iter().any(|h| h.content_hash == mine) || (!changed && in_a_head);
        return Action::Conflict { candidates: candidates(), local_is_candidate: !stands_for_local };
    }
    match (changed, base_is_head) {
        // Reached when the head's hash is not the one this device computes
        // for the same saves; the base says they are the same.
        (false, true) => Action::Nothing,
        (true, true) => settle(local, line),
        (false, false) if in_a_head => Action::Pull { id: head.id.clone() },
        _ => Action::Conflict { candidates: vec![head.id.clone()], local_is_candidate: true },
    }
}

/// The versions of the line's history that hold exactly the saves `hash`,
/// oldest first.
fn same_saves<'a>(hash: &'a str, line: &'a LineView) -> impl DoubleEndedIterator<Item = &'a IndexEntry> {
    line.snapshots.iter().filter(move |s| !s.is_side() && s.content_hash == hash)
}

/// The device to update so that a question like this one isn't asked again,
/// by name: the saves here didn't change and one version is newest, and only
/// because 1.1.1 or older made that version, or one before it, nobody can tell
/// whether what is here is in it ([`LineView::unsaid`]). `None` for any other
/// question, when there is none, and when that device has uploaded with a newer
/// Ludonimbus since. A Switch doesn't upload by itself, and its versions don't
/// say which PC did it.
pub fn older_app(local: &Local, line: &LineView) -> Option<String> {
    let local = compared(local, line);
    let line = &line.usable();
    let Action::Conflict { candidates, local_is_candidate: true } = decide_on(&local, line) else { return None };
    let [newest] = &candidates[..] else { return None };
    let base = went_from(&local, line).filter(|b| local.content_hash.as_ref() == Some(&b.content_hash))?;
    let by = line.unsaid(newest, &base)?;
    let theirs = line.snapshots.iter().filter(|s| !s.is_side() && s.device_id == by.device_id);
    let updated = theirs.max_by_key(|s| s.own().1).is_some_and(|last| last.knows().is_some());
    (!updated && !by.device_id.starts_with("nx-")).then(|| by.device_name.clone())
}

/// The push that makes the saves here the newest version of the line, built
/// on every head. [`decide`] returns it when nothing stands against it. The
/// caller asks for it when these saves are to be everybody's (a version made
/// current again, an import, coming to another line), once they are here. A
/// question is ended by [`over`].
///
/// The base is built on too when no head contains it, so that an upload of
/// this device that reaches the cloud later doesn't open a question again.
/// `Nothing` when there are no saves here.
pub fn settle(local: &Local, line: &LineView) -> Action {
    if local.content_hash.is_none() {
        return Action::Nothing;
    }
    let base = went_from(local, line);
    let mut bases: Vec<Vv> = line.head_entries().map(|h| h.vv.clone()).collect();
    if let Some(base) = &base {
        let vv = base_vv(base, line);
        if !vv.is_empty() && !bases.iter().any(|b| b.contains(&vv)) {
            bases.push(vv);
        }
    }
    // An incomplete one goes with the others, but nobody could look at it.
    let seen = line.head_entries().filter(|h| !h.is_incomplete()).map(|h| h.id.as_str());
    let knows = line.known_from(base.as_deref(), seen);
    Action::Push { bases, parent: parent(base.as_deref()), knows }
}

/// The push that ends a question in favour of the saves here: on top of
/// version `shown`, which the user saw next to them, and of what they went on
/// from, each under all its names. Any other newest version stays one: the
/// user didn't see it, and is asked about it next. An incomplete one is gone
/// over as well, as nobody can take it; that isn't said to be known, so a
/// device that is at it still asks. `Nothing` when there are no saves here.
pub fn over(local: &Local, line: &LineView, shown: &str) -> Action {
    if local.content_hash.is_none() {
        return Action::Nothing;
    }
    let base = went_from(local, line);
    let (mut bases, knows) = built_on(local, base.as_deref(), line, Some(shown));
    bases.extend(line.head_entries().filter(|h| h.is_incomplete()).map(|h| h.vv.clone()));
    Action::Push { bases, parent: parent(base.as_deref()), knows }
}

/// What is known to be in the saves here. When a version of the line takes
/// their place ([`Base::knows`]) it has that in it, or the user gave it up
/// for that one, and so for what this device makes on it next. The line may
/// not say so: these saves may be no newest version any more. Nothing when
/// there are none here: nobody gave up what they couldn't see.
pub fn in_these(local: &Local, line: &LineView) -> Known {
    if local.content_hash.is_none() {
        return Known::default();
    }
    line.known_from(went_from(local, line).as_deref(), None)
}

/// What to do with the saves here when they don't show that they go on from
/// the newest version, and nobody is asked on this device (Steam Cloud keeps
/// them): they become one more newest version beside it, built on what they
/// did go on from and on nothing else. The other devices see two and ask.
/// Saves the line has already are no new version, whichever has them: this
/// device is at that one. `Nothing` without saves here, and when they are
/// what was synced last.
pub fn beside(local: &Local, line: &LineView) -> Action {
    let Some(mine) = local.content_hash.as_deref() else { return Action::Nothing };
    if local.base.as_ref().is_some_and(|b| b.content_hash == mine) {
        return Action::Nothing;
    }
    if let Some(s) = version_of(mine, line) {
        return Action::Adopt { id: s.id.clone() };
    }
    let base = local.base.as_ref();
    let (bases, knows) = built_on(local, base, line, None);
    Action::Push { bases, parent: parent(base), knows }
}

/// The version of the line that holds exactly the saves `hash`: a newest one
/// when one of them does.
pub fn version_of<'a>(hash: &'a str, line: &'a LineView) -> Option<&'a IndexEntry> {
    line.head_entries().find(|h| h.content_hash == hash).or_else(|| same_saves(hash, line).next_back())
}

/// The newest version the saves here went on from: the base, or one with the
/// very same saves. A copy of the base that was made current (the user chose
/// it on another device) is the base under a newer name.
///
/// Not a copy when other saves are back here: a memory card has them on it, or
/// somebody put them there. The line has them as well, as another version, or
/// their files are older than the last sync. They didn't go on from the base,
/// and the user did choose that. Nor when they may be others for another reason
/// ([`Local::may_be_others`]).
pub fn went_on_from<'a>(local: &Local, line: &'a LineView) -> Option<&'a IndexEntry> {
    let base = local.base.as_ref()?;
    let back = |mine: &str| mine != base.content_hash && (local.may_be_others || same_saves(mine, line).next().is_some());
    let copies = !base.content_hash.is_empty() && !local.content_hash.as_deref().is_some_and(back);
    let copy = |h: &&IndexEntry| copies && h.content_hash == base.content_hash;
    line.head_entries().find(|h| h.id == base.id).or_else(|| line.head_entries().filter(copy).last())
}

/// The newest version the saves here stand for in a question: the one they
/// went on from ([`went_on_from`]), else the one that is exactly these saves.
/// A device that lost its record has only that to tell by.
pub fn mine<'a>(local: &Local, line: &'a LineView) -> Option<&'a IndexEntry> {
    let same = |h: &&IndexEntry| local.content_hash.as_deref() == Some(h.content_hash.as_str());
    went_on_from(local, line).or_else(|| line.head_entries().filter(same).last())
}

/// The newest version to show for a game whose saves Steam Cloud keeps, of
/// several: the one that is what is here, else the last one that has that in
/// it. Nothing is asked about such a game here, so another device's saves
/// beside those aren't "the newer ones" ([`Status::of_steams`]). `None` when
/// no newest version has these saves, and when they changed.
pub fn newest_with_these<'a>(local: &Local, line: &'a LineView) -> Option<&'a IndexEntry> {
    let here = local.content_hash.as_deref()?;
    let is_here = line.head_entries().find(|h| h.content_hash == here);
    let base = went_from(local, line).filter(|b| b.content_hash == here);
    is_here.or_else(|| line.head_entries().filter(|h| base.as_ref().is_some_and(|b| line.has(&h.id, b))).last())
}

/// What the saves here went on from: what this device synced last, or, with
/// no memory of a sync, the version of the line that is exactly these saves.
fn went_from<'a>(local: &'a Local, line: &LineView) -> Option<Cow<'a, Base>> {
    let same = || version_of(local.content_hash.as_deref()?, line).map(|s| Cow::Owned(Base::of(s, line)));
    local.base.as_ref().map(Cow::Borrowed).or_else(same)
}

/// The version a new one with the base `base` names as what it went on from.
/// A base may name none ([`Base::id`]).
fn parent(base: Option<&Base>) -> Option<String> {
    base.filter(|b| !b.id.is_empty()).map(|b| b.id.clone())
}

/// The newest versions with the saves of version `id`: the one it is, and any
/// other with the same content. They count as one, under several names.
pub fn one_head<'a>(id: &str, line: &'a LineView) -> Vec<&'a IndexEntry> {
    let hash = line.get(id).map_or("", |s| s.content_hash.as_str());
    line.head_entries().filter(|h| h.id == id || (!hash.is_empty() && h.content_hash == hash)).collect()
}

/// What a version of the saves here is built on when it goes on from `base`
/// ([`mine`]) and from nothing else, and what is known of it. `over`: a
/// version the user passed over for them.
fn built_on(local: &Local, base: Option<&Base>, line: &LineView, over: Option<&str>) -> (Vec<Vv>, Known) {
    let ids = mine(local, line).map(|h| h.id.as_str()).into_iter().chain(over);
    let heads: Vec<&IndexEntry> = ids.flat_map(|id| one_head(id, line)).filter(|h| base.is_none_or(|b| b.id != h.id)).collect();
    let bases = base.map(|b| base_vv(b, line)).into_iter().chain(heads.iter().map(|h| h.vv.clone())).filter(|vv| !vv.is_empty()).collect();
    (bases, line.known_from(base, heads.iter().map(|h| h.id.as_str()).chain(over)))
}

/// The vector of the snapshot a push writes on `device`. `counter` is the
/// highest count the device remembers using on this line (0 when it
/// remembers none); the line is searched as well, so a count is not handed
/// out twice after the device lost its state.
pub fn next_vv(bases: &[Vv], line: &LineView, device: &str, counter: u64) -> Vv {
    let floor = vv::max_count(line.snapshots.iter().map(|s| &s.vv), device).max(counter);
    Vv::next(bases, device, floor)
}

/// The base's vector, as far as it can be known.
fn base_vv(base: &Base, line: &LineView) -> Vv {
    // Still in the line: what the line says. A snapshot of the 0.6 layout
    // has no vector in the cloud, only the one the view gives it, and a
    // device upgraded from 0.6 remembers none.
    if let Some(found) = line.get(&base.id).filter(|s| !s.vv.is_empty()) {
        return found.vv.clone();
    }
    base.vv.clone()
}

/// What to show for a game, for the cases that follow from [`decide`]. The
/// names are those of `sync::Status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    /// No saves here or in the cloud.
    Empty,
    /// Saves here, nothing in the cloud yet.
    NotUploaded,
    Synced,
    LocalChanged,
    CloudNewer,
    /// No saves here, the cloud has some (a reinstalled game).
    CanRestore,
    Conflict,
}

impl Status {
    /// [`Status::of`] for a game whose saves Steam Cloud keeps: they are
    /// never a question on this device ([`beside`]). They are a newest
    /// version, or an older one, or not in the cloud yet.
    pub fn of_steams(action: &Action, local: &Local, line: &LineView) -> Status {
        if !matches!(action, Action::Conflict { .. }) {
            return Status::of(action, local, line);
        }
        let Some(mine) = local.content_hash.as_deref() else { return Status::CanRestore };
        let line = line.usable();
        if line.head_entries().any(|h| h.content_hash == mine) {
            return Status::Synced;
        }
        match beside(local, &line) {
            Action::Push { .. } => Status::LocalChanged,
            _ => Status::CloudNewer,
        }
    }

    /// `action` is what [`decide`] returned for `local` and `line`.
    pub fn of(action: &Action, local: &Local, line: &LineView) -> Status {
        let saves_here = local.content_hash.is_some();
        match action {
            Action::Nothing if saves_here => Status::Synced,
            Action::Nothing => Status::Empty,
            Action::Adopt { .. } => Status::Synced,
            Action::Pull { .. } if saves_here => Status::CloudNewer,
            Action::Pull { .. } => Status::CanRestore,
            Action::Push { .. } if line.usable().heads.is_empty() => Status::NotUploaded,
            Action::Push { .. } => Status::LocalChanged,
            Action::Conflict { .. } => Status::Conflict,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::lineage::tests::line;
    use super::*;

    /// A device at version `id`, with the saves `here`.
    fn at(line: &LineView, id: &str, here: &str) -> Local {
        Local { content_hash: Some(here.into()), base: Some(line.at(id)), may_be_others: false }
    }

    /// One without a record that has the saves `here`.
    fn forgot(here: &str) -> Local {
        Local { content_hash: Some(here.into()), ..Local::default() }
    }

    /// What is newest after `device` pushed the saves `x` as `action` says,
    /// and what those have in them.
    fn pushed(line: &LineView, device: &str, action: Action) -> (Vec<String>, Vec<String>) {
        let Action::Push { bases, parent, knows } = action else { panic!("{action:?}") };
        let vv = next_vv(&bases, line, device, 0);
        let (n, last) = (vv.get(device), vv::max_count(line.snapshots.iter().map(|s| &s.vv), device));
        let info = super::super::v2::Info { knows: Some(knows.go_on(device, n, last)), ..Default::default() };
        let mut line = line.clone();
        line.snapshots.push(IndexEntry {
            id: "x".into(),
            vv,
            parent,
            device_id: device.into(),
            content_hash: "x".into(),
            info: Some(info),
            ..Default::default()
        });
        line.heads = super::super::line::heads_of(&line.snapshots);
        let inside = line.snapshots.iter().filter(|s| s.id != "x" && line.has("x", &line.at(&s.id)));
        (line.head_entries().map(|h| h.id.clone()).collect(), inside.map(|s| s.id.clone()).collect())
    }

    #[test]
    fn a_question_ends_between_the_two_it_showed() {
        let l = line(&["a1", "b1 on a1", "c1 on a1", "d1 on a1"]);
        let here = at(&l, "a1", "x");
        // Who has c1 or d1 is asked about it, and so is this device next.
        assert_eq!(pushed(&l, "a", over(&here, &l, "b1")), (vec!["c1".into(), "d1".into(), "x".into()], vec!["a1".into(), "b1".into()]));
        assert_eq!(pushed(&l, "a", settle(&here, &l)).0, ["x"], "what is done to the whole line ends them all");
        // The one these saves went on from ends as well, unshown.
        let here = at(&l, "c1", "x");
        assert_eq!(pushed(&l, "c", over(&here, &l, "b1")), (vec!["d1".into(), "x".into()], vec!["a1".into(), "b1".into(), "c1".into()]));
        // So does the one that is what is here, for one that lost its record.
        let copy = line(&["a1", "b1 on a1", "c1 on a1"]);
        assert_eq!(pushed(&copy, "e", over(&forgot("c1"), &copy, "b1")).0, ["x"]);
        assert_eq!(over(&Local::default(), &l, "b1"), Action::Nothing);
    }

    #[test]
    fn saves_the_line_has_are_that_version_to_one_that_lost_its_record() {
        let l = line(&["a1", "a2 on a1", "b1"]);
        let parent = |action: Action| match action {
            Action::Push { parent, .. } => parent.unwrap_or_default(),
            other => panic!("{other:?}"),
        };
        for here in [forgot("a1"), at(&l, "a1", "a1")] {
            let (kept, made) = (over(&here, &l, "b1"), settle(&here, &l));
            assert_eq!((parent(kept.clone()), parent(made)), ("a1".into(), "a1".into()));
            assert_eq!(pushed(&l, "c", kept), (vec!["a2".into(), "x".into()], vec!["a1".into(), "b1".into()]));
        }
        assert_eq!(parent(over(&forgot("x"), &l, "b1")), "", "nobody can tell");
        assert_eq!(pushed(&l, "c", over(&forgot("x"), &l, "b1")).1, ["b1"]);
    }

    #[test]
    fn one_version_under_two_names_is_one_side_of_a_question() {
        let of = |l: &LineView, here: Local, shown: &str| pushed(l, "c", over(&here, l, shown));
        // Steam brought b1 to d, and that uploaded it before b did.
        let l = line(&["a1", "b1 on a1", "c1 on a1", "d1 on a1 like b1"]);
        let all = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect::<Vec<_>>();
        for shown in ["b1", "d1"] {
            assert_eq!(of(&l, at(&l, "c1", "x"), shown), (all(&["x"]), all(&["a1", "b1", "c1", "d1"])), "{shown}");
        }
        // What is here went on from it, so neither of them is asked about.
        let l = line(&["a1", "b1 on a1", "e1 on a1", "d1 on a1 like b1"]);
        assert_eq!(of(&l, at(&l, "b1", "x"), "e1"), (all(&["x"]), all(&["a1", "b1", "e1", "d1"])));
        assert_eq!(pushed(&l, "c", beside(&at(&l, "b1", "x"), &l)), (all(&["e1", "x"]), all(&["a1", "b1", "d1"])));
    }

    #[test]
    fn older_saves_that_are_back_didnt_go_on_from_a_copy() {
        // b was at b2 when the user chose it on c, over a2.
        let l = line(&["a1", "b1 on a1", "b2 on b1", "a2 on a1", "c1 on b2 over a2 like b2"]);
        let ask = Action::Conflict { candidates: vec!["c1".into()], local_is_candidate: true };
        assert_eq!(pushed(&l, "b", decide(&at(&l, "b2", "x"), &l)).0, ["x"], "played on since");
        for back in ["b1", "a1"] {
            let here = at(&l, "b2", back);
            assert_eq!((decide(&here, &l), mine(&here, &l)), (ask.clone(), None), "a memory card with {back} is back");
        }
        // They were cleaned up, or never went up: their files are older than
        // what b synced last.
        let left = l.forget(&["b1"]);
        for back in ["b1", "z"] {
            let here = Local { may_be_others: true, ..at(&l, "b2", back) };
            assert_eq!((decide(&here, &left), mine(&here, &left)), (ask.clone(), None), "a memory card with {back} is back");
        }
        let here = Local { may_be_others: true, ..at(&l, "b2", "b2") };
        assert_eq!(decide(&here, &left), Action::Adopt { id: "c1".into() }, "nothing changed here");
        // They are what is newest beside it.
        let l = line(&["a1", "b1 on a1", "a2 on a1", "c1 on b1 like b1"]);
        assert_eq!(mine(&at(&l, "b1", "a2"), &l).unwrap().id, "a2");
    }

    #[test]
    fn a_base_that_left_the_line_goes_over_what_it_had() {
        // b1 took the place of a1, and was cleaned up or lost since.
        let after = |versions: &[&str], noted: fn(&LineView, &str) -> Base| {
            let l = line(versions);
            let here = Local { base: Some(noted(&l, "b1")), ..at(&l, "b1", "b1") };
            matches!(decide(&here, &l.forget(&["b1"])), Action::Push { .. })
        };
        assert!(after(&["a1", "b1 on a1"], LineView::at));
        assert!(!after(&["a1", "b1 on a1", "c1 on a1"], LineView::at), "c1 is newer to it");
        // It never had a1: Steam's saves, which 1.1.1 put on top (#367). It
        // noted no more than that it took its place, and for no other game is
        // that in doubt.
        for noted in [LineView::at, LineView::at_with_1_1_1] {
            assert!(!after(&["steam a1", "old steam b1 on a1"], noted));
            assert!(after(&["a1", "old b1 on a1"], noted));
        }
    }

    #[test]
    fn what_nobody_could_look_at_is_gone_over_and_not_said_to_be_known() {
        let mut l = line(&["a1", "b1 on a1", "c1 on a1"]);
        l.snapshots[2].incomplete = Some(Default::default());
        let here = at(&l, "a1", "x");
        for action in [over(&here, &l, "b1"), settle(&here, &l)] {
            assert_eq!(pushed(&l, "a", action), (vec!["x".into()], vec!["a1".into(), "b1".into()]));
        }
    }

    #[test]
    fn a_way_goes_over_a_version_that_misses_a_pack() {
        // Nobody can take a3. That a4 went on from it, and it from a1, is as
        // true as ever.
        let mut l = line(&["old a1", "old a2 on a1", "old b1 on a1", "old a3 on a2", "old a4 on a3 over b1"]);
        l.snapshots[3].incomplete = Some(Default::default());
        assert_eq!(decide(&at(&l, "a1", "a1"), &l), Action::Pull { id: "a4".into() });
        assert!(matches!(decide(&at(&l, "b1", "b1"), &l), Action::Conflict { .. }));
    }

    #[test]
    fn what_was_here_goes_along_when_it_is_replaced() {
        let l = line(&["a1", "b1 on a1", "c1 on a1"]);
        let has = |known: Known| ["a1", "b1", "c1"].into_iter().filter(|id| known.has(&id[..1], 1)).collect::<Vec<_>>().join(" ");
        assert_eq!(has(in_these(&at(&l, "b1", "b1"), &l)), "a1 b1");
        assert_eq!(has(in_these(&at(&l, "b1", "b1"), &l.forget(&["a1", "b1"]))), "a1 b1", "as this device noted it");
        // What was played on it since is in no version, and kept on the side.
        assert_eq!(has(in_these(&at(&l, "b1", "x"), &l)), "a1 b1");
        assert_eq!(has(in_these(&forgot("c1"), &l)), "a1 c1");
        assert_eq!(has(in_these(&forgot("x"), &l)), "");
        // They were deleted: nobody gave them up for another one.
        assert_eq!(has(in_these(&Local { content_hash: None, ..at(&l, "b1", "") }, &l)), "");
    }

    #[test]
    fn which_device_to_update_so_that_it_isnt_asked_again() {
        let who = |versions: &[&str], here: fn(&LineView) -> Local| {
            let l = line(versions);
            let here = here(&l);
            assert!(matches!(decide(&here, &l), Action::Conflict { local_is_candidate: true, .. }), "{versions:?}");
            older_app(&here, &l).unwrap_or_default()
        };
        let old = ["steam a1", "old steam b1 on a1"];
        assert_eq!(who(&old, |l| at(l, "a1", "a1")), "the PC of b");
        assert_eq!(who(&old, |_| forgot("a1")), "the PC of b");
        assert_eq!(who(&["steam a1", "old steam b1 on a1", "steam c1 on b1"], |l| at(l, "a1", "a1")), "the PC of b", "c only went on from it");
        // It is asked for another reason, or for one more.
        assert_eq!(who(&old, |l| at(l, "a1", "x")), "", "played here");
        assert_eq!(who(&["steam a1", "old steam b1 on a1", "c1"], |l| at(l, "a1", "a1")), "", "two newest ones");
        // It has a newer Ludonimbus by now.
        assert_eq!(who(&["steam a1", "old steam b1 on a1", "steam c1 on b1", "steam b2 on c1"], |l| at(l, "a1", "a1")), "");
        // Nothing to ask, nobody to update.
        let l = line(&["steam a1", "old steam a2 on a1"]);
        assert_eq!((decide(&at(&l, "a1", "a1"), &l), older_app(&at(&l, "a1", "a1"), &l)), (Action::Pull { id: "a2".into() }, None));
        // A Switch, whichever PC sent its saves.
        let mut l = line(&old);
        l.snapshots = serde_json::from_str(&serde_json::to_string(&l.snapshots).unwrap().replace("\"b\"", "\"nx-b\"")).unwrap();
        let here = at(&l, "a1", "a1");
        assert!(matches!(decide(&here, &l), Action::Conflict { .. }) && l.unsaid("b1", &l.at("a1")).is_some());
        assert_eq!(older_app(&here, &l), None);
    }

    #[test]
    fn what_a_game_that_steam_keeps_is_shown_against() {
        let shown = |l: &LineView, here: Local| newest_with_these(&here, l).map(|h| h.id.clone()).unwrap_or_default();
        // b1 went up last, and has nothing to do with what is here.
        let l = line(&["steam c1", "steam c2 on c1", "steam a1 on c2", "steam b1"]);
        assert_eq!(shown(&l, at(&l, "c2", "c2")), "a1");
        assert_eq!(shown(&l, forgot("c1")), "a1");
        assert_eq!(shown(&l, at(&l, "c2", "b1")), "b1", "Steam brought it");
        assert_eq!(shown(&l, at(&l, "c2", "x")), "", "played here since");
        assert_eq!(shown(&l, Local { content_hash: None, ..at(&l, "c2", "") }), "");
        let l = line(&["steam c1", "steam b1"]);
        assert_eq!(shown(&l, at(&l, "c1", "c1")), "c1");
        let l = line(&["steam c1", "old steam b1 on c1"]);
        assert_eq!(shown(&l, at(&l, "c1", "c1")), "", "b1 may not have it");
    }
}
