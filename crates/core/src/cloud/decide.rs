//! What a sync should do (docs/archive/plan-v2.md, section 5.2): one pure function
//! from "what this device has" and "what the save line looks like" to an
//! action. No clocks: only version vectors, content hashes, and whether a
//! session was watched.
//!
//! What is certain is done, and about anything else the user is asked. That two
//! saves look the same says that nothing is lost, and not that one goes on from the
//! other: a game that saves little looks the same each time it is begun, two devices
//! can play their way to the very same save, and somebody can copy one by hand.
//!
//! [`decide`] takes a [`Local`] (the content hash of the saves on this
//! device, its [`Base`]: the snapshot it synced last, and whether the saves
//! were seen to go on from that) and a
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
//! - The head *is the base* when it has the base's id.
//! - The head *has the base in it* when its saves went on from the base, or a
//!   user passed the base over for it ([`LineView::has`]). That its vector
//!   contains the base's doesn't say so: a version may take the place of
//!   others without having them ([`super::lineage`]).
//!
//! | saves here | the line | action |
//! |---|---|---|
//! | none | a head | pull it (heads with different contents: conflict among them) |
//! | any | empty | push (first upload); nothing without saves |
//! | same as the head | whatever the vectors say | no transfer, no question: adopt the head as the base |
//! | with no base, or one that is kept beside the history | a head that is something else | conflict: every head, and the saves here unless they are one of them |
//! | any | the base is gone from the line and has every head in it | push, built on the heads and the base |
//! | any | several heads with different contents | conflict: the heads, and the saves here unless a candidate already stands for them |
//! | unchanged | the head is the base | nothing |
//! | changed | the head is the base, and nothing else is newest | push, built on the base |
//! | changed | the head is the base, and others with the same saves are newest as well; these were played on from it | push, built on all of them |
//! | unchanged | the head has the base in it | pull it |
//! | changed | the head is the base made newest again, and these were played on from it | push, built on the head |
//! | any | any other head | conflict: the head, or the saves here |
//!
//! **Same content, no transfer.** Saves here that are byte-identical to the
//! head never cause a transfer or a question, whatever the vectors say: two
//! devices that made the same change, or uploaded the same saves while
//! offline, have nothing to settle. [`Action::Adopt`] tells the caller to
//! remember that head as the base.
//!
//! **The base made newest again.** The user of another device went back to the
//! very version this one synced last, or chose it in a question. What was played on
//! from it here belongs on top of that. Anything else would take its place without
//! anyone choosing, so three things have to be known ([`goes_on_from_a_copy`]):
//!
//! - It is that version: from the head back over the versions each names, every
//!   one has these very saves, down to the base itself ([`LineView::is_still`]).
//!   Where a folder was exchanged on the way, it isn't.
//! - The saves here do go on from it: a program watched the session
//!   ([`Local::watched`]). They may have been gone and the game begun anew, or a
//!   memory card may have brought others.
//! - Nobody gave them up: the cloud never had them ([`LineView::ever_had`]).
//!   Progress gets to other devices without Ludonimbus, too.
//!
//! **The base next to others with its saves.** Two devices uploaded the same, or the
//! user of one went back to it after this device had made its own. They are one
//! version to look at, and nobody asks about that. But what is here may be just what
//! was given up for those, and nothing in the cloud says that this device was at the
//! very same. So the last two of these have to be known as well: a program watched the
//! session, from the base on, and the cloud never had what came of it. One that began
//! with anything else is no better, also when the cloud never had that: it may go on
//! from what was given up.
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
//! **No base.** A device that never synced this line, or lost its state; one
//! whose user began the game anew ([`Local::anew`]); one where Steam Cloud kept
//! the saves and nobody saw what they went on from ([`Local::maybe_steams`]).
//! Nobody can tell how its saves stand to the line's, also when an older version
//! has the same contents.
//!
//! **A base beside the history.** A version kept on the side has no place
//! among the line's versions: what its vector says can't be compared with
//! theirs. A device is at one only for a moment, or after something broke
//! off: its own version made with no base went there on its way up (it was
//! made offline before this device ever synced the line again,
//! `sync::queue`), or a version restored from there didn't become the
//! newest one yet. The saves here are compared with the line as with no base.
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
use crate::snapshot::Trigger;
use crate::vv::{self, Vv};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use ts_rs::TS;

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
    /// Whose count it has in `vv`: the device that made it, or the folder of
    /// one made by 0.6 ([`IndexEntry::own`]). Empty in a state written by 1.1.1
    /// or older, which noted no more than the above.
    pub by: String,
    /// What was in it ([`LineView::known`]), and in the saves here that it
    /// replaced ([`in_these`]). Empty like `by`.
    pub knows: Known,
}

impl Base {
    /// The version `s` of `line`.
    pub fn of(s: &IndexEntry, line: &LineView) -> Base {
        Base { id: s.id.clone(), vv: s.vv.clone(), content_hash: s.content_hash.clone(), by: s.own().0.to_string(), knows: line.known(&s.id) }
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
    /// The saves here were seen to go on from the base's: a program watched
    /// the session that made them, from those on. Without it that is only
    /// likely. The base's may have vanished and the game begun anew, or other
    /// ones may have come (a memory card, copied files).
    pub watched: bool,
    /// Steam Cloud keeps them, here and on another device, and this one slept in the
    /// middle of that session: Steam may have brought the other's then, for the
    /// running game to go on with (Dynamic Cloud Sync). It counts as not watched. So it
    /// does without the other device, where another version of the game made the newest
    /// one (`sync::watched`).
    pub slept: bool,
    /// Ludonimbus syncs these saves, and Steam may have changed them since it
    /// did last. Nobody saw what they went on from, so there is no base.
    pub maybe_steams: bool,
    /// The saves here begin anew, and go on from nothing
    /// ([`crate::state::GameState::anew`]), or from a version that began so and still
    /// waits. That is for the words of a question ([`who_changed`]) and decides nothing.
    pub anew: bool,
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
pub(crate) fn compared<'a>(local: &'a Local, line: &LineView) -> Cow<'a, Local> {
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
    let forked = heads.iter().any(|h| h.content_hash != head.content_hash);
    // The same saves under several names are one choice.
    let candidates = || heads.iter().filter(|h| forked || h.id == head.id).map(|h| h.id.clone()).collect();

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
    let is_one = heads.iter().any(|h| h.content_hash == mine);
    let Some(base) = &local.base else {
        return Action::Conflict { candidates: candidates(), local_is_candidate: !is_one };
    };
    let base_is_head = heads.iter().any(|h| h.id == base.id);
    // `in_a_head`: some head has what the saves here went on from in it.
    let (changed, in_a_head) = (base.content_hash != mine, heads.iter().any(|h| line.has(&h.id, base)));

    // The base left the line, and had every head in it.
    if !in_a_head && line.get(&base.id).is_none() && !base.vv.is_empty() && heads.iter().all(|h| base.had(h)) {
        return settle(local, line);
    }
    if forked {
        return Action::Conflict { candidates: candidates(), local_is_candidate: !is_one && (changed || !in_a_head) };
    }
    match (changed, base_is_head) {
        // Reached when the head's hash is not the one this device computes
        // for the same saves; the base says they are the same.
        (false, true) => Action::Nothing,
        // One of several newest with the same saves: as where a copy is the newest one.
        (true, true) if heads.len() == 1 || was_played_since(local, line) => settle(local, line),
        (false, false) if in_a_head => Action::Pull { id: head.id.clone() },
        (true, false) if goes_on_from_a_copy(local, line) => settle(local, line),
        _ => Action::Conflict { candidates: candidates(), local_is_candidate: true },
    }
}

/// Whether the newest version is what this device synced last, made newest again,
/// and the saves here were played on from it: the user wants them on top of it,
/// whatever its number is now. All three of the things that takes
/// (at the top of this file) have to be known.
pub fn goes_on_from_a_copy(local: &Local, line: &LineView) -> bool {
    let Some(base) = &local.base else { return false };
    let mut heads = line.head_entries().peekable();
    was_played_since(local, line) && heads.peek().is_some() && heads.all(|h| line.is_still(h, base))
}

/// Whether the saves here are known to have been played on from the base's, and nobody
/// can have given them up: a program watched that, and the cloud never had them.
fn was_played_since(local: &Local, line: &LineView) -> bool {
    local.watched && !local.slept && local.content_hash.as_ref().is_some_and(|here| !line.ever_had(here))
}

/// The versions of the line's history that hold exactly the saves `hash`,
/// oldest first.
fn same_saves<'a>(hash: &'a str, line: &'a LineView) -> impl DoubleEndedIterator<Item = &'a IndexEntry> {
    line.snapshots.iter().filter(move |s| !s.is_side() && s.content_hash == hash)
}

/// The device whose older Ludonimbus is why a question like this one is asked,
/// by name: the saves here didn't change and one version is newest, and only
/// because 1.1.1 or older made that version, or one before it, nobody can tell
/// whether what is here is in it ([`LineView::unsaid`]). `None` for any other
/// question, when there is none, when that device has uploaded with a newer
/// Ludonimbus since, and when that version is cleaned up and not remembered
/// here either ([`LineView::gone`]): which device made it nobody can tell then.
/// Never the one that asks, `device` (id and name): it has this Ludonimbus,
/// whatever it made its versions with. A device that was set up anew has
/// another id, so the name counts as well, for either. A Switch doesn't upload
/// by itself, and its versions don't say which PC did it. Nor when the question
/// would come all the same, as this device has no base.
///
/// It may be up to date by now without the line showing it, the cloud may not
/// have that version any more, and what it made before its update is asked about
/// all the same, on every device that can't tell. So the user is told that it
/// made saves with one, and to update it if they haven't yet: nothing about how
/// that device or the cloud is now, nor about questions to come.
pub fn older_app(local: &Local, line: &LineView, device: (&str, &str)) -> Option<String> {
    let local = compared(local, line);
    let line = &line.usable();
    let Action::Conflict { candidates, local_is_candidate: true } = decide_on(&local, line) else { return None };
    let [newest] = &candidates[..] else { return None };
    let base = local.base.as_ref().filter(|b| local.content_hash.as_ref() == Some(&b.content_hash))?;
    let asks = |s: &IndexEntry| s.device_id == device.0 || s.device_name == device.1;
    let by = line.unsaid(newest, base).filter(|s| !asks(s) && !line.has(&s.id, base))?;
    let (mut made, id) = (line.snapshots.iter().filter(|s| !s.is_side()), &by.device_id);
    let last = made.clone().filter(|s| s.device_id == *id).max_by_key(|s| s.own().1);
    let updated = last.is_some_and(|s| s.knows().is_some()) || made.any(|s| s.device_id != *id && s.device_name == by.device_name && s.knows().is_some());
    (!updated && !by.device_id.starts_with("nx-")).then(|| by.device_name.clone())
}

/// Who changed the saves a question is about since they were the same: what
/// its user is told besides the two that are shown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum WhoChanged {
    /// Both sides did.
    Both,
    /// Only the cloud's: several newest versions differ, and this device added
    /// nothing to that. It has no saves, or older ones, or one of those
    /// versions from another device.
    Cloud,
    /// They never were the same: the game was begun here with no saves, as these were
    /// gone, or as the user left the cloud's where they are ([`Local::anew`]).
    Anew,
    /// Nobody can tell: one of the two may go on from the other.
    #[default]
    Unknown,
}

/// [`WhoChanged`] for the question that [`decide`] says there is, on `device`,
/// which shows version `shown` against the saves here.
pub fn who_changed(local: &Local, line: &LineView, device: &str, shown: &str) -> WhoChanged {
    let local = compared(local, line);
    let line = &line.usable();
    let only_the_clouds = matches!(decide_on(&local, line), Action::Conflict { local_is_candidate: false, .. });
    // That is known, whatever these look like by now.
    if local.anew && local.content_hash.is_some() {
        return WhoChanged::Anew;
    }
    // They may have come to just what one of the newest versions is.
    let changed = local.content_hash.as_ref().zip(local.base.as_ref()).is_some_and(|(here, b)| *here != b.content_hash);
    if only_the_clouds && !changed && played_here(&local, line, device).is_empty() {
        return WhoChanged::Cloud;
    }
    match changed_here(&local, line, device, shown) {
        Some(true) => WhoChanged::Both,
        Some(false) if only_the_clouds => WhoChanged::Cloud,
        _ => WhoChanged::Unknown,
    }
}

/// The versions of `device` with which the newest one that the saves here stand for
/// came to be ([`came_to_be`]).
fn played_here<'a>(local: &Local, line: &'a LineView, device: &str) -> Vec<&'a IndexEntry> {
    let names = mine(local, line).map(|at| one_head(&at.id, line)).unwrap_or_default();
    names.into_iter().map(|h| came_to_be(h, line)).filter(|s| s.device_id == device).collect()
}

/// The version with which the saves of `s` came to be. That is `s`, also when an older
/// one looks just the same: they were played to that once more. But who keeps what they
/// have over another device's changes nothing about it, and who goes back to an older
/// version brings back what that has.
fn came_to_be<'a>(s: &'a IndexEntry, line: &'a LineView) -> &'a IndexEntry {
    let same = |s: &&'a IndexEntry| line.get(s.parent.as_deref()?).filter(|on| on.content_hash == s.content_hash && !s.content_hash.is_empty());
    let s = std::iter::successors(Some(s), same).take(line.snapshots.len()).last().unwrap_or(s);
    let restored = Trigger::parse(&s.trigger) == Trigger::Restore && !s.content_hash.is_empty();
    same_saves(&s.content_hash, line).next().filter(|_| restored).unwrap_or(s)
}

/// Whether the saves here changed on `device` since they were the same as
/// version `shown`, which did change. `None` when nobody can tell.
///
/// They were the same at a version both went on from: from the one this device
/// is at back over those it went on from, the first that `shown` is known to
/// have in it. Where the line doesn't say which one it was, saves that aren't
/// uploaded yet count from what was synced here last. When they are an older
/// version of the line (a memory card came back), somebody put them here, unless
/// they were seen to be played here.
///
/// When one of the two was played on from saves just like the other, somebody
/// may have copied those over by hand before they were uploaded. When what is here
/// was played since and looks as it did then, it isn't what it was all the same, and
/// nothing shows that.
fn changed_here(local: &Local, line: &LineView, device: &str, shown: &str) -> Option<bool> {
    let (here, base, other) = (local.content_hash.as_ref()?, local.base.as_ref()?, line.get(shown)?);
    let not_uploaded = *here != base.content_hash;
    // `shown` may have that in it, too.
    if !not_uploaded && line.unsaid(shown, base).is_some() {
        return None;
    }
    if not_uploaded && !local.watched && same_saves(here, line).next().is_some() {
        return None;
    }
    let played = played_here(local, line, device);
    let mut made_here = not_uploaded || !played.is_empty();
    // Each version once at most, whatever they name.
    let back_from = |id: &str| std::iter::successors(line.get(id), |s| line.get(s.parent.as_deref()?)).take(line.snapshots.len());
    let is_on_these = |until: &str| back_from(shown).take_while(|v| v.id != until).any(|v| v.content_hash == *here);
    for s in back_from(&base.id) {
        if s.content_hash == other.content_hash {
            return None;
        }
        if line.has(shown, &Base::of(s, line)) {
            let changed = *here != s.content_hash;
            // They only look as they did then.
            if !changed && played.iter().any(|s| !line.has(shown, &Base::of(s, line))) {
                return None;
            }
            // These may be another device's.
            return (!(changed && is_on_these(&s.id)) && (made_here || !changed)).then_some(changed);
        }
        made_here |= s.device_id == device;
    }
    (not_uploaded && other.content_hash != base.content_hash && !is_on_these("")).then_some(true)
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
    let base = local.base.as_ref();
    let mut bases: Vec<Vv> = line.head_entries().map(|h| h.vv.clone()).collect();
    if let Some(base) = base {
        let vv = base_vv(base, line);
        if !vv.is_empty() && !bases.iter().any(|b| b.contains(&vv)) {
            bases.push(vv);
        }
    }
    // An incomplete one goes with the others, but nobody could look at it.
    let seen = line.head_entries().filter(|h| !h.is_incomplete()).map(|h| h.id.as_str());
    let knows = line.known_from(base, seen);
    Action::Push { bases, parent: parent(base), knows }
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
    let base = local.base.as_ref();
    let (mut bases, knows) = built_on(local, base, line, Some(shown));
    bases.extend(line.head_entries().filter(|h| h.is_incomplete()).map(|h| h.vv.clone()));
    Action::Push { bases, parent: parent(base), knows }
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
    line.known_from(local.base.as_ref(), None)
}

/// What to do with the saves here when they don't show that they go on from
/// the newest version, and nobody is asked on this device (Steam Cloud keeps
/// them): they become one more newest version beside it, built on what they
/// did go on from and on nothing else. The other devices see two and ask.
/// `Nothing` without saves here, and when they are what was synced last.
///
/// Saves the line has already are no new version. This device is at that one
/// when it is the newest. With an older one, or one of several, nothing is
/// noted: that these are the same doesn't say that they are from there.
pub fn beside(local: &Local, line: &LineView) -> Action {
    let Some(mine) = local.content_hash.as_deref() else { return Action::Nothing };
    if local.base.as_ref().is_some_and(|b| b.content_hash == mine) {
        return Action::Nothing;
    }
    if let Some(newest) = newest_with(mine, line) {
        return Action::Adopt { id: newest.id.clone() };
    }
    if same_saves(mine, line).next().is_some() {
        return Action::Nothing;
    }
    let base = local.base.as_ref();
    let (bases, knows) = built_on(local, base, line, None);
    Action::Push { bases, parent: parent(base), knows }
}

/// The newest version, where that is one and has exactly the saves `hash`.
fn newest_with<'a>(hash: &str, line: &'a LineView) -> Option<&'a IndexEntry> {
    let newest = line.head_entries().last()?;
    (!hash.is_empty() && line.head_entries().all(|h| h.content_hash == hash)).then_some(newest)
}

/// The version of the line that holds exactly the saves `hash`: a newest one
/// when one of them does.
pub fn version_of<'a>(hash: &'a str, line: &'a LineView) -> Option<&'a IndexEntry> {
    line.head_entries().find(|h| h.content_hash == hash).or_else(|| same_saves(hash, line).next_back())
}

/// The version that the saves `here` went on from, which were seen to go on from
/// `hash`, for a device that noted none with that: the newest one, where it is the
/// only one and has exactly these saves. And only while the cloud never had what is
/// `here`: that may have been given up for this very version.
pub fn seen_as<'a>(hash: &str, here: &str, line: &'a LineView) -> Option<&'a IndexEntry> {
    newest_with(hash, line).filter(|_| !line.ever_had(here))
}

/// The newest version the saves here stand for in a question: the one that is
/// exactly these saves, else what this device synced last. `None` when there are
/// none here, whatever was synced last: they stand for nothing, and the user is
/// offered that version like any other.
pub fn mine<'a>(local: &Local, line: &'a LineView) -> Option<&'a IndexEntry> {
    let here = local.content_hash.as_deref()?;
    let same = line.head_entries().filter(|h| h.content_hash == here).last();
    same.or_else(|| line.head_entries().find(|h| local.base.as_ref().is_some_and(|b| b.id == h.id)))
}

/// The newest version to show for a game whose saves Steam Cloud keeps, of
/// several: the one that is what is here, else the last one that has that in
/// it. Nothing is asked about such a game here, so another device's saves
/// beside those aren't "the newer ones" ([`Status::of_steams`]). `None` when
/// no newest version has these saves, and when they changed.
pub fn newest_with_these<'a>(local: &Local, line: &'a LineView) -> Option<&'a IndexEntry> {
    let here = local.content_hash.as_deref()?;
    let is_here = line.head_entries().find(|h| h.content_hash == here);
    let base = local.base.as_ref().filter(|b| b.content_hash == here);
    is_here.or_else(|| line.head_entries().filter(|h| base.is_some_and(|b| line.has(&h.id, b))).last())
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
        // What is only kept beside the history, or waits to be, still has to come there.
        match beside(&compared(local, &line), &line) {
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
        Local { content_hash: Some(here.into()), base: Some(line.at(id)), ..Local::default() }
    }

    /// The same, where they were seen to go on from that version.
    fn watched(line: &LineView, id: &str, here: &str) -> Local {
        Local { watched: true, ..at(line, id, here) }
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

    fn pull(id: &str) -> Action {
        Action::Pull { id: id.into() }
    }

    fn ask(newest: &[&str], local_is_candidate: bool) -> Action {
        Action::Conflict { candidates: newest.iter().map(|id| id.to_string()).collect(), local_is_candidate }
    }

    /// Each row of the table: what is certain is done, and about the rest the user is asked.
    #[test]
    fn what_is_certain_is_done_and_the_rest_is_asked() {
        enum Then {
            Nothing,
            Adopts(&'static str),
            Pulls(&'static str),
            /// It goes on top of everything.
            Goes,
            /// Which ones, and whether what is here is one more.
            Asks(&'static [&'static str], bool),
        }
        use Then::*;
        let apart = &["a1", "b1 on a1", "c1 on a1"][..];
        for (versions, is_at, here, then) in [
            (&[][..], "", "x", Goes),
            (&[], "", "", Nothing),
            // No saves here.
            (&["a1", "a2 on a1"], "", "", Pulls("a2")),
            (apart, "a1", "", Asks(&["b1", "c1"], false)),
            // Just what the newest is, whatever this device synced.
            (&["a1", "b1 on a1"], "b1", "b1", Nothing),
            (&["a1", "b1 on a1"], "", "b1", Adopts("b1")),
            (&["a1", "b1 on a1", "c1 on a1 like b1"], "a1", "b1", Adopts("c1")),
            // It synced none of them. That one looks the same says nothing.
            (&["a1", "b1 on a1"], "", "x", Asks(&["b1"], true)),
            (&["a1", "b1 on a1"], "", "a1", Asks(&["b1"], true)),
            (apart, "", "a1", Asks(&["b1", "c1"], true)),
            (apart, "", "c1", Asks(&["b1", "c1"], false)),
            (&["a1", "b1 beside on a1"], "b1", "x", Asks(&["a1"], true)),
            // Several that differ.
            (apart, "a1", "x", Asks(&["b1", "c1"], true)),
            (apart, "a1", "a1", Asks(&["b1", "c1"], false)),
            (apart, "b1", "b1", Asks(&["b1", "c1"], false)),
            (apart, "a1", "b1", Asks(&["b1", "c1"], false)),
            (&["a1", "b1", "c1"], "a1", "a1", Asks(&["a1", "b1", "c1"], false)),
            // One is newest.
            (&["a1"], "a1", "x", Goes),
            (&["a1", "b1 on a1"], "a1", "a1", Pulls("b1")),
            (&["a1", "b1 on a1"], "a1", "x", Asks(&["b1"], true)),
            (&["a1", "old steam b1 on a1"], "a1", "a1", Asks(&["b1"], true)),
        ] {
            let l = line(versions);
            let base = (!is_at.is_empty()).then(|| l.at(is_at));
            let local = Local { content_hash: (!here.is_empty()).then(|| here.into()), base, ..Local::default() };
            let is = decide(&local, &l);
            match then {
                Nothing => assert_eq!(is, Action::Nothing, "{versions:?}, at {is_at:?} with {here:?}"),
                Adopts(id) => assert_eq!(is, Action::Adopt { id: id.into() }, "{versions:?}, at {is_at:?} with {here:?}"),
                Pulls(id) => assert_eq!(is, pull(id), "{versions:?}, at {is_at:?} with {here:?}"),
                Asks(newest, too) => assert_eq!(is, ask(newest, too), "{versions:?}, at {is_at:?} with {here:?}"),
                Goes => assert_eq!(pushed(&l, "d", is).0, ["x"], "{versions:?}, at {is_at:?} with {here:?}"),
            }
        }
    }

    /// Somebody made the version this device is at the newest again. What was played on
    /// from it here goes on top of that only where all three things are known.
    #[test]
    fn what_was_played_on_from_a_version_that_is_newest_again() {
        let goes = |versions: &[&str], is_at: &str, here: fn(&LineView, Local) -> Local| {
            let l = line(versions);
            let played = here(&l, watched(&l, is_at, "x"));
            match decide(&played, &l) {
                action @ Action::Push { .. } => pushed(&l, "d", action).0 == ["x"],
                Action::Conflict { .. } => false,
                other => panic!("{versions:?}: {other:?}"),
            }
        };
        let as_it_is = |_: &LineView, here: Local| here;
        let again = ["a1", "b1 on a1", "c1 on a1 over b1 like a1"];
        for (versions, is) in [
            (&again[..], true),
            (&["a1", "b1 on a1", "c1 on b1 like a1 restored"], false), // it names another one
            (&["a1", "c1 on a1 like a1", "c2 on c1 like a1"], true),
            (&["a1", "c1 on a1", "c2 on c1 like a1"], false),        // others came in between
            (&["a1", "c1 on a1 like a1", "d1 on a1 like a1"], true), // twice
            (&["a1", "c1 on a1 like a1", "d1 like a1"], false),      // one of them by itself
            (&["a1", "c1 beside on a1 like a1", "d1 on c1 over a1 like a1"], false),
            (&["a1", "c1 on a1 like a1", "b1 on a1 like x"], false),
        ] {
            assert_eq!(goes(versions, "a1", as_it_is), is, "{versions:?}");
        }
        // A folder was exchanged on the way, or nobody can say what the saves are.
        assert!(!goes(&["a1", "c1 on a1 like a1+others"], "a1", as_it_is));
        assert!(!goes(&["a1 like ", "c1 on a1 like "], "a1", as_it_is));
        // Nobody saw it, or the device slept and Steam may have brought others.
        assert!(!goes(&again, "a1", |_, here| Local { watched: false, ..here }));
        assert!(!goes(&again, "a1", |_, here| Local { slept: true, ..here }));
        // So it is where the one it is at is newest itself, next to another device's.
        let next_to_it = ["a1", "b1 like a1"];
        assert!(goes(&next_to_it, "a1", as_it_is));
        assert!(!goes(&next_to_it, "a1", |_, here| Local { watched: false, ..here }));
        assert!(!goes(&next_to_it, "a1", |_, here| Local { slept: true, ..here }));
        assert!(!goes(&["a1", "b1 like x", "b2 on b1 like a1"], "a1", as_it_is), "given up for those");
        // The cloud had what is here: in the history, beside it, or deleted from either.
        for had in ["b2 on b1 like x", "b2 beside on b1 like x"] {
            let versions = ["a1", "b1 on a1", had, "c1 on a1 over b1,b2 like a1"];
            assert!(!goes(&versions, "a1", as_it_is), "{had}");
            let l = line(&versions);
            assert!(!goes_on_from_a_copy(&watched(&l, "a1", "x"), &l.let_go(&["b2"])), "{had}");
            let deleted = LineView { trashed: vec![l.get("b2").unwrap().clone()], ..l.forget(&["b2"]) };
            assert!(!goes_on_from_a_copy(&watched(&l, "a1", "x"), &deleted), "{had}");
            assert!(goes_on_from_a_copy(&watched(&l, "a1", "x"), &l.forget(&["b2"])), "nobody knows of it");
        }
        // The one in between, or the one this device is at, can't be looked up.
        for gone in ["c1", "a1"] {
            let l = line(&["a1", "c1 on a1 like a1", "c2 on c1 like a1"]);
            let here = watched(&l, "a1", "x");
            assert_eq!([l.let_go(&[gone]), l.forget(&[gone])].map(|l| goes_on_from_a_copy(&here, &l)), [true, false], "{gone}");
        }
    }

    /// The same saves went up twice, or somebody went back to them.
    #[test]
    fn one_version_under_several_numbers() {
        let all = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect::<Vec<_>>();
        // The one that is what is here stands for it.
        let l = line(&["a1", "a2 on a1", "b1"]);
        for here in [forgot("a2"), at(&l, "a2", "a2")] {
            assert_eq!(pushed(&l, "c", over(&here, &l, "b1")), (all(&["x"]), all(&["a1", "a2", "b1"])));
        }
        assert_eq!(pushed(&l, "c", over(&forgot("x"), &l, "b1")).1, ["b1"], "nobody can tell");
        // Steam brought b1 to d, and that uploaded it before b did: whichever of them the
        // user is shown, both are gone over.
        let l = line(&["a1", "b1 on a1", "c1 on a1", "d1 on a1 like b1"]);
        for shown in ["b1", "d1"] {
            assert_eq!(pushed(&l, "c", over(&at(&l, "c1", "x"), &l, shown)), (all(&["x"]), all(&["a1", "b1", "c1", "d1"])), "{shown}");
        }
        // A device is at the one it noted, whoever has another number for it.
        let l = line(&["b1", "old a1 on b1 like b1", "old b2 on b1 over a1"]);
        assert_eq!([at(&l, "b1", "b1"), at(&l, "a1", "b1"), forgot("b1")].map(|here| decide(&here, &l)), [pull("b2"), ask(&["b2"], true), ask(&["b2"], true)]);
        // What is here is what is newest beside the one it is at.
        let l = line(&["a1", "b1 on a1", "a2 on a1"]);
        assert_eq!(mine(&at(&l, "b1", "a2"), &l).unwrap().id, "a2");
        assert_eq!(mine(&at(&l, "b1", "x"), &l).unwrap().id, "b1");
    }

    /// A session was watched, and the device is at no version with the saves it began with.
    #[test]
    fn which_version_saves_were_seen_to_go_on_from() {
        for (versions, hash, is) in [
            (&["a1", "b1 on a1"][..], "b1", "b1"),
            (&["a1", "b1 on a1"], "a1", ""), // not the newest
            (&["a1", "b1 on a1", "c1 on a1"], "b1", ""),
            (&["a1", "b1 on a1", "c1 on a1 like b1"], "b1", "c1"),
            (&["a1", "b1 beside on a1"], "b1", ""),
            (&["a1", "c1 on a1 like x", "b1 on a1 over c1"], "b1", ""), // what is here was given up for it
        ] {
            let l = line(versions);
            assert_eq!(seen_as(hash, "x", &l).map_or("", |s| s.id.as_str()), is, "{hash} in {versions:?}");
        }
    }

    /// This device was at a version that isn't there any more. What that had taken the
    /// place of is known all the same, but for Steam's saves that 1.1.1 put on top of
    /// others without having them (#367), and what went on from it has it in it.
    #[test]
    fn a_version_that_was_cleaned_up() {
        let goes_over = Action::Push { bases: Vec::new(), parent: None, knows: Known::default() };
        let (pull, ask) = (|id: &str| Action::Pull { id: id.into() }, Action::Conflict { candidates: Vec::new(), local_is_candidate: true });
        for (versions, by_1_1_1, then) in [
            (&["a1", "b1 on a1"][..], false, &goes_over),
            (&["a1", "b1 on a1", "c1 on a1"], false, &ask), // c1 is newer to it
            (&["a1", "old b1 on a1"], false, &goes_over),
            (&["a1", "old b1 on a1"], true, &goes_over),
            (&["steam a1", "old steam b1 on a1"], false, &ask),
            (&["steam a1", "old steam b1 on a1"], true, &ask),
            (&["b1 0.6", "a1 on b1"], false, &pull("a1")),
            (&["b1 0.6", "a1 on b1"], true, &pull("a1")),
            (&["b1 0.6", "b2 0.6"], false, &pull("b2")),
            (&["b1 0.6", "b2 0.6"], true, &pull("b2")),
        ] {
            let l = line(versions);
            let noted = if by_1_1_1 { l.at_with_1_1_1("b1") } else { l.at("b1") };
            let is = decide(&Local { base: Some(noted), ..at(&l, "b1", "b1") }, &l.forget(&["b1"]));
            let alike = std::mem::discriminant(&is) == std::mem::discriminant(then);
            assert!(alike && (!matches!(is, Action::Pull { .. }) || is == *then), "{versions:?}, noted by 1.1.1 {by_1_1_1}: {is:?}");
        }
    }

    /// Whom the question tells to update: the device whose older Ludonimbus is why it is
    /// asked, as long as nothing shows that it did, and nobody else.
    #[test]
    fn whose_older_ludonimbus_it_is_asked_for() {
        const A: (&str, &str) = ("a", "the PC of a");
        let b = "the PC of b";
        let by = |l: &LineView, here: &Local| older_app(here, l, A).unwrap_or_default();
        for (versions, is_at, here, who) in [
            (&["steam a1", "old steam b1 on a1"][..], "a1", "a1", b),
            (&["steam a1", "old steam b1 on a1"], "", "a1", ""), // it is asked all the same
            (&["steam a1", "old steam b1 on a1", "steam c1 on b1"], "a1", "a1", b),
            (&["steam a1", "steam b1", "old steam b2 on a1"], "a1", "a1", b), // it went back to 1.1.1
            // It has a newer one by now, or it is asked for another reason, or for one more.
            (&["steam a1", "old steam b1 on a1", "steam c1 on b1", "steam b2 on c1"], "a1", "a1", ""),
            (&["steam a1", "old steam b1 on a1"], "a1", "x", ""),
            (&["steam a1", "old steam b1 on a1", "c1"], "a1", "a1", ""),
            // This device made it itself, before it was updated, or given another name.
            (&["b1", "old steam a1 on b1"], "", "b1", ""),
        ] {
            let l = line(versions);
            let here = if is_at.is_empty() { forgot(here) } else { at(&l, is_at, here) };
            assert!(matches!(decide(&here, &l), Action::Conflict { local_is_candidate: true, .. }), "{versions:?}");
            assert_eq!(by(&l, &here), who, "{versions:?}, at {is_at}, with {here:?}");
        }
        let l = line(&["steam a1", "old steam b1 on a1"]);
        assert_eq!(by(&l, &Local { maybe_steams: true, ..forgot("a1") }), "", "Steam may have brought it");
        // It is up to date under another id, as it was set up anew.
        let mut l = line(&["steam a1", "old steam b1 on a1", "steam c1 on b1"]);
        l.snapshots[2].device_name = b.into();
        assert_eq!(by(&l, &at(&l, "a1", "a1")), "");
        // What it made with 1.1.1 is cleaned up: nobody is named.
        let l = line(&["old steam a1", "old steam b1 on a1", "steam b2 on b1"]).forget(&["b1"]);
        assert_eq!(by(&l, &at(&l, "a1", "a1")), "");

        // Until the user chose, whichever they chose, and not after that.
        let why = |versions: &[&str], is_at: &str| {
            let l = line(versions);
            let (newest, base) = (&l.snapshots.last().unwrap().id, l.at(is_at));
            l.unsaid(newest, &base).filter(|s| !l.has(&s.id, &base)).map(|s| s.id.clone())
        };
        let (a1, b1, a2) = ("steam a1", "old steam b1 on a1", "steam a2 on a1 over b1");
        for next in ["old steam b2 on b1", "steam c1 on b1"] {
            let of = [why(&[a1, b1, next], "a1"), why(&[a1, b1, next], "b1"), why(&[a1, b1, a2, next], "a2")];
            assert_eq!(of, [Some("b1".to_string()), None, None], "{next}");
        }
        // One more from before its update puts itself on top of that choice.
        assert_eq!(why(&[a1, b1, a2, "old steam b2 on b1 over a2"], "a2").as_deref(), Some("b2"));
    }

    /// Steam Cloud kept the saves before, and nobody saw what the ones here went
    /// on from. That a version is exactly these doesn't say that they are from
    /// there, so the user is asked, whatever that version has become since.
    #[test]
    fn saves_that_steam_may_have_changed_are_asked_about() {
        let maybe = |here: &str| Local { maybe_steams: true, ..forgot(here) };
        for newest in ["b3 on b2", "b3 on a1 over b2"] {
            let l = line(&["a1", "b2 on a1", newest]);
            for here in ["a1", "b2", "x"] {
                assert_eq!((decide(&maybe(here), &l), told(&maybe(here), &l, "a")), (ask(&["b3"], true), vec![WhoChanged::Unknown]), "{here} and {newest}");
            }
            assert_eq!(decide(&maybe("b3"), &l), Action::Adopt { id: "b3".into() });
        }
        // Next to several they are one more, but for one of those.
        let l = line(&["a1", "b2 on a1", "b3 on b2", "c1 on b2"]);
        let of = |here: Local| (decide(&here, &l), told(&here, &l, "a"));
        assert_eq!(of(maybe("b2")), (ask(&["b3", "c1"], true), vec![WhoChanged::Unknown; 2]));
        assert_eq!(of(maybe("c1")), (ask(&["b3", "c1"], false), vec![WhoChanged::Cloud]));
    }

    /// The user started the game without its saves: what is here goes on from nothing,
    /// whatever it looks like, and is asked about until somebody chose.
    #[test]
    fn saves_that_begin_anew() {
        let anew = |here: &str| Local { anew: true, ..forgot(here) };
        let l = line(&["a1", "b2 on a1", "b3 on b2"]);
        for here in ["a1", "b2", "x"] {
            assert_eq!((decide(&anew(here), &l), told(&anew(here), &l, "c")), (ask(&["b3"], true), vec![WhoChanged::Anew]), "{here}");
        }
        assert_eq!(decide(&anew("b3"), &l), Action::Adopt { id: "b3".into() });
        let several = line(&["a1", "b3 on a1", "d1 on a1"]);
        assert_eq!((decide(&anew("x"), &several), told(&anew("x"), &several, "c")), (ask(&["b3", "d1"], true), vec![WhoChanged::Anew; 2]));
    }

    /// What the user of `device` is told, about each version that can be shown:
    /// those that aren't what is here.
    fn told(here: &Local, l: &LineView, device: &str) -> Vec<WhoChanged> {
        let Action::Conflict { candidates, .. } = decide(here, l) else { panic!("{here:?} isn't asked") };
        let others = candidates.iter().filter(|id| l.get(id).map(|s| &s.content_hash) != here.content_hash.as_ref());
        others.map(|shown| who_changed(here, l, device, shown)).collect()
    }

    /// Who is said to have changed the saves, by which version the device is at ("" for
    /// none), what is here ("" for no saves), and which one is shown.
    #[test]
    fn who_is_said_to_have_changed_them() {
        use WhoChanged::{Both, Cloud, Unknown};
        for (versions, is_at, here, device, shown, who) in [
            // Nothing was played here: no saves, an older version, one another device made.
            (&["a1", "b1 on a1", "c1 on a1"][..], "", "", "e", "c1", Cloud),
            (&["a1", "b1 on a1", "c1 on a1"], "b1", "", "b", "c1", Cloud),
            (&["a1", "b1 on a1", "c1 on a1"], "a1", "a1", "a", "c1", Cloud),
            (&["a1", "b1 on a1", "c1 on a1"], "", "b1", "e", "c1", Cloud),
            // It was made here, or played here since.
            (&["a1", "b1 on a1", "c1 on a1"], "b1", "b1", "b", "c1", Both),
            (&["a1", "b1 on a1", "c1 on a1"], "", "b1", "b", "c1", Unknown), // it lost its record
            (&["a1", "b1 on a1", "c1 on a1"], "a1", "x", "a", "c1", Both),
            (&["a1", "b1 on a1", "c1 on a1", "d1 on a1 like b1"], "d1", "b1", "d", "c1", Both), // on two devices
            // Its user went back to older saves, chose them over a newer one, or kept what
            // it had played over another's.
            (&["a1", "b1 on a1", "c1 on a1", "a2 on a1 over b1 like a1"], "a2", "a1", "a", "c1", Cloud),
            (&["a1", "b1 on a1", "c1 on b1 like a1 restored", "a2 on a1"], "c1", "a1", "c", "a2", Cloud),
            (&["a1", "b1 on a1", "c1 on a1", "d1 on a1", "b2 on b1 over c1 like b1"], "b2", "b1", "b", "d1", Both),
            (&["a1", "b1 on a1", "c1 on a1", "d1 on a1", "b2 on b1 over c1 like b1"], "b2", "b1", "e", "d1", Cloud),
            // It was played here to just the same once more: no older version, whoever made
            // the one it looks like.
            (&["a1", "d1 on a1", "a3 on a1", "a4 on a3 like a1"], "a4", "a1", "a", "d1", Unknown),
            (&["c2", "b1 on c2", "d1 on b1", "a3 on b1", "a4 on a3 like c2"], "a4", "c2", "a", "d1", Both),
            // They never were the same, as far as anybody can tell.
            (&["a1", "b1"], "a1", "a1", "a", "b1", Unknown),
            (&["a1", "b1 on a1", "c1 on b1 like a1"], "a1", "x", "a", "c1", Unknown),
            (&["a1", "b1 on a1", "c1 on b1 like a1", "a2 on a1"], "a2", "x", "a", "c1", Unknown),
            (&["a1", "a2 on a1", "b1 on a1 like a2", "b2 on b1"], "b2", "b2", "b", "a2", Unknown), // copied by hand
            (&["a1", "b1 on a1", "c1 on b1"], "b1", "a1", "b", "c1", Unknown),                     // saves from before
            // 1.1.1 can't say whether its version has what is here, or passed it over (#378).
            (&["steam a1", "old steam b1 on a1"], "a1", "a1", "a", "b1", Unknown),
            (&["steam a1", "old steam b1 on a1"], "a1", "x", "a", "b1", Both),
            (&["a1", "b1 on a1", "old c1 on a1", "old c2 on c1 over b1"], "b1", "b1", "b", "c2", Unknown),
        ] {
            let l = line(versions);
            let here = Local { content_hash: (!here.is_empty()).then(|| here.into()), base: (!is_at.is_empty()).then(|| l.at(is_at)), ..Local::default() };
            assert!(matches!(decide(&here, &l), Action::Conflict { .. }), "{versions:?}");
            assert_eq!(who_changed(&here, &l, device, shown), who, "{versions:?}, at {is_at:?} on {device}: {here:?}");
        }
        // A program saw it played here, to just what another device played. Where none did,
        // these may be that device's.
        let l = line(&["a1", "b1 on a1", "c1 on a1"]);
        assert_eq!([watched(&l, "a1", "b1"), at(&l, "a1", "b1")].map(|here| who_changed(&here, &l, "a", "c1")), [Both, Unknown]);
    }

    /// Where Steam Cloud keeps the saves nobody is asked: what its page says, which version
    /// that shows, and which one the device is taken to be at. That is one it is seen to
    /// have only while it is a newest one: once Ludonimbus syncs them, it counts as synced.
    #[test]
    fn a_game_that_steam_keeps() {
        let l = line(&["a1", "b2 on a1", "c1 beside on a1", "c2 beside on a1 like a1"]);
        let says = |here: Local| Status::of_steams(&decide(&here, &l), &here, &l);
        let none = Local { content_hash: None, ..at(&l, "a1", "") };
        assert_eq!([forgot("b2"), forgot("a1"), forgot("x"), none].map(says), [Status::Synced, Status::CloudNewer, Status::LocalChanged, Status::CanRestore]);
        // What only waits, or was put beside the history, isn't in it yet.
        assert_eq!([at(&l, "c1", "c1"), at(&l, "c1", "x"), at(&l, "c2", "a1")].map(says), [Status::LocalChanged, Status::LocalChanged, Status::CloudNewer]);

        for (versions, is_at, here, shown) in [
            // b1 went up last, and has nothing to do with what is here.
            (&["steam c1", "steam c2 on c1", "steam a1 on c2", "steam b1"][..], "c2", "c2", "a1"),
            (&["steam c1", "steam c2 on c1", "steam a1 on c2", "steam b1"], "c2", "b1", "b1"), // Steam brought it
            (&["steam c1", "steam c2 on c1", "steam a1 on c2", "steam b1"], "c2", "x", ""),
            (&["steam c1", "old steam b1 on c1"], "c1", "c1", ""), // b1 may not have it
        ] {
            let l = line(versions);
            assert_eq!(newest_with_these(&at(&l, is_at, here), &l).map_or("", |h| h.id.as_str()), shown, "{versions:?}, {here}");
        }

        let l = line(&["a1", "b2 on a1", "b3 on b2", "c1 on a1"]);
        // One of several is no more told by its looks than an older one is.
        for of in [|l: &LineView, here: &str| at(l, "a1", here), |_: &LineView, here: &str| forgot(here)] {
            assert_eq!(["b2", "c1"].map(|here| beside(&of(&l, here), &l)), [Action::Nothing, Action::Nothing]);
            assert!(matches!(beside(&of(&l, "x"), &l), Action::Push { .. }));
        }
    }
}
