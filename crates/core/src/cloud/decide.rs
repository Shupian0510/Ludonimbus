//! What a sync should do (docs/archive/plan-v2.md, section 5.2): one pure function
//! from "what this device has" and "what the save line looks like" to an
//! action. No clocks: only version vectors and content hashes.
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
//! - The head *is the base* when it has the base's id. It *contains* the
//!   base when its vector has every change the base's vector has.
//!
//! | saves here | the line | action |
//! |---|---|---|
//! | unchanged | the head is the base | nothing |
//! | unchanged | the head contains the base | pull it |
//! | any | the base is gone from the line and contains every head | push, built on the heads and the base |
//! | unchanged | the head lacks changes the base has | conflict: the head, or the saves here |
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
//! **The head lacks changes the base has.** What this device synced last is
//! not part of the newest version: its upload is still waiting on this
//! device, or was removed from the cloud while it was one side of a fork, or
//! is kept on the side. The saves here then hold progress no head has.
//! Pulling would overwrite it, and pushing would put it in front of what the
//! other devices made without anyone choosing. So the user is asked, with
//! the saves here as a candidate, although they did not change.
//!
//! **The base is newer than every head.** What this device synced last left
//! the line, and its vector contains every head's: the heads are older
//! versions of what the saves here grew from (the base was let go because a
//! pack of it was gone, section 3.4, or the cloud lost it). Nothing of
//! another device's is overwritten by pushing, so the saves here are pushed
//! on top of the heads and the base, without a question.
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
//! unchanged from a base some head contains.
//!
//! **The base's vector.** The base need not be in the line any more
//! (retention removed it, or this device's state is older than the cloud),
//! so it is never looked up to find out what to do: vectors are compared.
//! While it is still there, the vector the line gives it is used. That is
//! the same vector for a snapshot of the new layout, and the only one for a
//! snapshot of the 0.6 layout, which has none in the cloud: a device
//! upgraded from 0.6 passes [`Base::vv`] empty. Once such a base is gone
//! its vector is unknown and counts as contained in every head, "the cloud
//! moved on from what I had", which is how 0.6 decides.
//!
//! **No base.** A device that never synced this line, or lost its state.
//! Saves that equal a version in the line's history are taken to be that
//! version, unchanged: every such version is contained in a head, so the
//! device pulls instead of asking (0.6 does the same for a known older
//! version). Saves that equal nothing are changed. Snapshots kept on the
//! side do not count as history here: that is where the saves of a conflict
//! nobody answered yet are kept, and finding them there must not answer it.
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
//! unchanged, and contained in every head. It pulls.
//!
//! **After a conflict.** [`settle`] gives the push that ends it: built on
//! every head, so the new snapshot contains them all and is the only head
//! afterwards (section 5.2, last paragraph). [`next_vv`] turns the bases of
//! a push into the new snapshot's vector.
//!
//! Manifests the view could not read play no part here; reporting them is
//! the caller's business.

use super::line::{LineView, STEAM};
use super::v2::IndexEntry;
use crate::vv::{self, Vv};
use serde::{Deserialize, Serialize};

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
    /// The device that made it, by id. Empty when it isn't known (a state
    /// written before 1.1.2).
    pub by: String,
    /// What was really in it ([`LineView::known`]). Empty like `by`.
    pub knows: Vv,
}

impl Base {
    /// The version `s` of `line`.
    pub fn of(s: &IndexEntry, line: &LineView) -> Base {
        Base { id: s.id.clone(), vv: s.vv.clone(), content_hash: s.content_hash.clone(), by: s.device_id.clone(), knows: line.known(&s.id) }
    }
}

/// What this device has of a line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Local {
    /// The content hash of the saves here; `None` = there are none.
    pub content_hash: Option<String>,
    /// `None` = this device never synced the line, or forgot.
    pub base: Option<Base>,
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
        /// The snapshot the saves here were made from. It may no longer be
        /// in the line. `None` when that isn't known.
        parent: Option<String>,
        /// What the new snapshot has in it or the user passed over for it,
        /// besides itself ([`super::v2::Manifest::knows`]): never more than
        /// is known, unlike `bases`.
        knows: Vv,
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
    let usable = line.usable();
    if local.base.as_ref().is_some_and(|b| line.get(&b.id).is_some_and(IndexEntry::is_side)) {
        return decide_on(&Local { base: None, ..local.clone() }, &usable);
    }
    decide_on(local, &usable)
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
    let base_is_head = local.base.as_ref().is_some_and(|b| newest_of(b, line).is_some());

    // `contained`: some head really has what the saves here were made from
    // in it ([`LineView::has`]); its vector alone doesn't say so.
    let has = |base: &Base| heads.iter().any(|h| line.has(&h.id, base));
    let (changed, contained) = match &local.base {
        Some(base) => (base.content_hash != mine, has(base)),
        None => {
            // No memory of a sync: saves that equal a version of the line
            // are that version.
            let mut same = line.snapshots.iter().filter(|s| !s.is_side() && s.content_hash == mine).peekable();
            (same.peek().is_none(), same.any(|s| has(&Base::of(s, line))))
        }
    };

    // The base left the line, and every head is older than it. What a version
    // before 1.1.2 noted of it is only its vector, which isn't believed of a
    // Steam game's ([`LineView::known`]).
    if let Some(base) = local.base.as_ref().filter(|b| !contained && line.get(&b.id).is_none()) {
        let known = |h: &IndexEntry| match base.by.is_empty() {
            true => h.platform != STEAM,
            false => base.knows.get(h.own().0) >= h.own().1,
        };
        let has = |h: &IndexEntry| base.vv.contains(&h.vv) && known(h);
        if !base.vv.is_empty() && heads.iter().all(|h| has(h)) {
            return settle(local, line);
        }
    }

    if forked {
        let stands_for_local = heads.iter().any(|h| h.content_hash == mine) || (!changed && contained);
        return Action::Conflict { candidates: candidates(), local_is_candidate: !stands_for_local };
    }
    match (changed, base_is_head) {
        // Reached when the head's hash is not the one this device computes
        // for the same saves; the base says they are the same.
        (false, true) => Action::Nothing,
        (true, true) => settle(local, line),
        (false, false) if contained => Action::Pull { id: head.id.clone() },
        _ => Action::Conflict { candidates: vec![head.id.clone()], local_is_candidate: true },
    }
}

/// The push that makes the saves here the newest version of the line, built
/// on every head. [`decide`] returns it when nothing stands against it; the
/// caller asks for it to end a conflict, once the user has chosen:
///
/// - the saves here: `settle`;
/// - one of several heads: pull it, then `settle` with the saves as they are
///   then, so the fork closes;
/// - the single head: pull it, nothing more. An upload of the saves that
///   lost which is still waiting on this device has to go to the side, or
///   it arrives as a second head later and the question comes back.
///
/// The base is built on too when no head contains it, so that an upload of
/// this device that reaches the cloud later doesn't open the question again.
/// `Nothing` when there are no saves here.
pub fn settle(local: &Local, line: &LineView) -> Action {
    if local.content_hash.is_none() {
        return Action::Nothing;
    }
    let mut bases: Vec<Vv> = line.head_entries().map(|h| h.vv.clone()).collect();
    if let Some(base) = &local.base {
        let vv = base_vv(base, line);
        if !vv.is_empty() && !bases.iter().any(|b| b.contains(&vv)) {
            bases.push(vv);
        }
    }
    // An incomplete one goes with the others, but nobody could look at it.
    let seen = line.head_entries().filter(|h| !h.is_unusable()).map(|h| h.id.as_str());
    let knows = known_with(local.base.as_ref(), seen, line);
    Action::Push { bases, parent: made_from(local), knows }
}

/// The push that ends a question between the saves here and version `shown`
/// in favour of the saves here: newer than that one and than what they went
/// on from. Any other newest version stays one, as the user didn't see it,
/// and is asked about next. An incomplete one goes along: nobody can take
/// it, and nobody was asked, so other devices still are.
pub fn over(local: &Local, line: &LineView, shown: &str) -> Action {
    if local.content_hash.is_none() {
        return Action::Nothing;
    }
    let (mut bases, knows) = built_on(local, line, Some(shown));
    bases.extend(line.head_entries().filter(|h| h.is_unusable() || h.id == shown).map(|h| h.vv.clone()));
    Action::Push { bases, parent: made_from(local), knows }
}

/// What to do with the saves here when nobody can say that they go on from
/// the newest version, and nobody is asked either (Steam Cloud keeps them):
/// one more newest version beside it, built on what they did go on from and
/// on nothing else. The other devices see two and ask. Saves the line has
/// already, under whatever name, are no new version: this device is at that
/// one.
pub fn beside(local: &Local, line: &LineView) -> Action {
    let Some(mine) = local.content_hash.as_deref() else { return Action::Nothing };
    if local.base.as_ref().is_some_and(|b| b.content_hash == mine) {
        return Action::Nothing;
    }
    let same = |s: &&IndexEntry| !s.is_side() && s.content_hash == mine;
    if let Some(s) = line.head_entries().find(same).or_else(|| line.snapshots.iter().rev().find(same)) {
        return Action::Adopt { id: s.id.clone() };
    }
    let (bases, knows) = built_on(local, line, None);
    Action::Push { bases, parent: made_from(local), knows }
}

/// The newest version the base is: itself, or the one that holds the very
/// same saves. A copy of the base that was made current (the user chose it
/// on another device) is the base under a newer name.
pub fn newest_of<'a>(base: &Base, line: &'a LineView) -> Option<&'a IndexEntry> {
    let heads: Vec<&IndexEntry> = line.head_entries().collect();
    let same = |h: &&&IndexEntry| !base.content_hash.is_empty() && h.content_hash == base.content_hash;
    heads.iter().find(|h| h.id == base.id).or_else(|| heads.iter().rev().find(same)).copied()
}

/// The newest version the saves here stand for in a question: the one they
/// went on from ([`newest_of`]), else the one that is exactly these saves. A
/// device that lost its record has only that to tell by.
pub fn mine<'a>(local: &Local, line: &'a LineView) -> Option<&'a IndexEntry> {
    let same = |h: &&IndexEntry| local.content_hash.as_deref() == Some(h.content_hash.as_str());
    local.base.as_ref().and_then(|b| newest_of(b, line)).or_else(|| line.head_entries().filter(same).last())
}

/// The version the saves here went on from, by id. A base may name none
/// ([`Base::id`]).
fn made_from(local: &Local) -> Option<String> {
    local.base.as_ref().filter(|b| !b.id.is_empty()).map(|b| b.id.clone())
}

/// What a version made from the saves here is built on when it goes on from
/// their base ([`mine`]) and from nothing else: the vectors, and what is
/// known of it. `over`: a version the user passed over for them.
fn built_on(local: &Local, line: &LineView, over: Option<&str>) -> (Vec<Vv>, Vv) {
    let base = local.base.as_ref();
    let at = mine(local, line).filter(|h| base.is_none_or(|b| b.id != h.id));
    let bases = base.map(|b| base_vv(b, line)).into_iter().chain(at.map(|h| h.vv.clone())).filter(|vv| !vv.is_empty()).collect();
    (bases, known_with(base, at.map(|h| h.id.as_str()).into_iter().chain(over), line))
}

/// What is known of saves that went on from `base` and have the versions
/// `ids` in them, or were picked over those ([`LineView::known_in`]).
fn known_with<'a>(base: Option<&'a Base>, ids: impl Iterator<Item = &'a str>, line: &'a LineView) -> Vv {
    let (here, gone): (Option<&Base>, Option<&Base>) = match base {
        Some(b) if line.get(&b.id).is_some() => (Some(b), None),
        other => (None, other),
    };
    let mut knows = line.known_in(ids.chain(here.map(|b| b.id.as_str())));
    if let Some(b) = gone {
        knows.join(&b.knows);
    }
    knows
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
    /// never a question on this device ([`beside`]). They are in the cloud,
    /// or they aren't yet; and the cloud may have something else that is
    /// newer. Without any here the cloud has some, however many newest ones.
    pub fn kept_elsewhere(action: &Action, local: &Local, line: &LineView) -> Status {
        if !matches!(action, Action::Conflict { .. }) {
            return Status::of(action, local, line);
        }
        if local.content_hash.is_none() {
            return Status::CanRestore;
        }
        let mine = |s: &IndexEntry| !s.is_side() && local.content_hash.as_deref() == Some(s.content_hash.as_str());
        if line.usable().head_entries().any(mine) {
            return Status::Synced;
        }
        match beside(local, &line.usable()) {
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
