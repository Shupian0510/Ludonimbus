//! What a sync should do (docs/archive/plan-v2.md, section 5.2): one pure function
//! from "what this device has" and "what the save line looks like" to an
//! action. No clocks: only version vectors, content hashes, and whether a
//! session was watched.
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
//! - The head *is the base* when it has the base's id. So is a copy of the
//!   base that was made current since, for the base's own saves and for what
//!   went on from them (below).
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
//! | any | the base is kept beside the history | as with no base, for progress of this device's own |
//! | progress of this device's own, made at no version | a head that is something else | conflict: the head, or the saves here |
//! | Steam may have changed them since the last sync | a head that is something else | conflict: the head, or the saves here |
//!
//! **Same content, no transfer.** Saves here that are byte-identical to the
//! head never cause a transfer or a question, whatever the vectors say: two
//! devices that made the same change, or uploaded the same saves while
//! offline, have nothing to settle. [`Action::Adopt`] tells the caller to
//! remember that head as the base.
//!
//! **A copy of the base.** The user of another device went back to the very
//! saves this one synced last, or chose them in a question. What was played on
//! from those here belongs on top of the copy. Anything else would take its
//! place without anyone choosing, so two things have to be known, or the user is
//! asked ([`went_on_from`]):
//!
//! - The saves here do go on from the base's: a program watched the session
//!   ([`Local::watched`]). They may have been gone and the game begun anew, or a
//!   memory card may have brought others.
//! - They aren't what the user gave up for that copy. Progress gets to other
//!   devices without Ludonimbus, too. Where anything but the base's saves came up
//!   in the line since, it may have been that ([`LineView::may_be_passed_over`]).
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
//! **Progress of its own.** Saves that equal a version are in the cloud, and
//! can't be lost. That doesn't make them that version. By their contents goes
//! only who knows nothing else of them: nobody saw how they came to be. When
//! they are known to have been made here while this device was at no version
//! ([`Local::own`]), they are none of the line's, as whatever hasn't been
//! uploaded yet has a number of its own. The user began the game anew, or a
//! program saw it played. A game that saves little until it is won looks the
//! same each time it is begun. So the user is asked, whatever they equal and
//! whatever they become, until this device is at a version again. Only when the
//! version this device made of them itself is in the head, by its id
//! ([`Local::kept`]), somebody has answered elsewhere, and it is pulled.
//!
//! **Steam may have changed them.** Ludonimbus syncs the saves, Steam Cloud
//! kept them before, and nobody saw what the ones here now went on from
//! ([`Local::maybe_steams`]). A version of the line may be exactly these.
//! Steam may have brought that one here. As well it may be the other way
//! round: these were played here and never uploaded, and got to the device
//! that did upload them by Steam, or by hand. Whoever gave them up there gave
//! up nothing here. So the user is asked, once, whatever the history has.
//!
//! **A base beside the history.** A version kept on the side has no place
//! among the line's versions: what its vector says can't be compared with
//! theirs. A device is at one only for a moment, or after something broke
//! off: its own version made with no base went there on its way up (it was
//! made offline before this device ever synced the line again,
//! `sync::queue`), or a version restored from there didn't become the
//! newest one yet. The saves here are compared with the line as with no
//! base, and are asked about whatever they equal: they are that version, or
//! came after it, and it is none of the history's.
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
use super::lineage::{There, STEAM};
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
    /// Steam Cloud keeps them, and the device slept in the middle of that
    /// session: Steam may have brought another device's then, for the running
    /// game to go on with (Dynamic Cloud Sync).
    pub slept: bool,
    /// Ludonimbus syncs these saves, and Steam may have changed them since it
    /// did last. Nobody saw what they went on from, so there is no base. They
    /// may be progress from here that was never uploaded, also where a version
    /// of the line is exactly these.
    pub maybe_steams: bool,
    /// What there was when the saves here were last what this device synced
    /// last ([`crate::state::GameState::there`]).
    pub there: There,
    /// These are the saves of a version made here that waited for the cloud, not what
    /// is here now ([`went_on_from`]).
    pub waited: bool,
    /// The contents of the versions made here since that the line doesn't have
    /// yet, where they aren't in the view of it either.
    pub made: Vec<String>,
    /// The versions with the very saves here that this device put beside the history
    /// itself ([`LineView::kept_by`]). Of progress of its `own`: all it made of that,
    /// also the one it is at.
    pub kept: Vec<String>,
    /// They are progress of this device's own, and nobody has settled yet whose are to
    /// stay ([`Local::is_open`]) or it is at the version it made of them. Any other
    /// version that has the very same saves is another one. `None`, and no base:
    /// nobody saw how they came to be, and what they equal is all there is to go by.
    pub own: Option<Own>,
}

/// How saves came to be that nobody has chosen about yet ([`Local::own`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Own {
    /// The user began the game anew, and left the cloud's saves where they are.
    Begun,
    /// They were played here.
    Played,
    /// Nobody saw. They are just what one of several newest versions is, and this
    /// device was at another one: it is at that one now, for what is played next. But
    /// that it is to stay nobody has said.
    Unseen,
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
/// as none, and what is here as progress of this device's own. Also where the
/// newest version has that base in it: a user may just have gone back to it.
pub(crate) fn compared<'a>(local: &'a Local, line: &LineView) -> Cow<'a, Local> {
    match local.base.as_ref().is_some_and(|b| line.get(&b.id).is_some_and(IndexEntry::is_side)) {
        true => Cow::Owned(Local { base: None, own: local.own.or(Some(Own::Played)), kept: Vec::new(), ..local.clone() }),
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
    let (changed, in_a_head) = match &local.base {
        // Progress nobody has chosen about is new here, whatever it equals.
        Some(base) => (local.is_open() || base.content_hash != mine, heads.iter().any(|h| line.has(&h.id, base))),
        // No memory of a sync: saves that equal a version of the line are
        // that version, unchanged, but not when Steam may have changed them, nor
        // when they are this device's own progress. No other row asks where no
        // head has it.
        None => {
            let has_them = |h: &&IndexEntry| match local.own {
                None => line.has_these(&h.id, mine, &local.kept),
                Some(_) => line.has_kept(&h.id, &local.kept),
            };
            (false, !local.maybe_steams && heads.iter().any(has_them))
        }
    };

    // The base left the line, and had every head in it.
    if let Some(base) = local.base.as_ref().filter(|b| !in_a_head && line.get(&b.id).is_none()) {
        if !base.vv.is_empty() && heads.iter().all(|h| base.had(h)) {
            return settle(local, line);
        }
    }

    if forked {
        let is_one = !local.is_open() && heads.iter().any(|h| h.content_hash == mine);
        let stands_for_local = is_one || (!changed && in_a_head);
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
/// would come all the same, as Steam may have changed the saves here
/// ([`Local::maybe_steams`]) or they are progress of this device's own that nobody
/// has chosen about ([`Local::is_open`]).
///
/// It may be up to date by now without the line showing it, the cloud may not
/// have that version any more, and what it made before its update is asked about
/// all the same, on every device that can't tell. So the user is told that it
/// made saves with one, and to update it if they haven't yet: nothing about how
/// that device or the cloud is now, nor about questions to come.
pub fn older_app(local: &Local, line: &LineView, device: (&str, &str)) -> Option<String> {
    if local.maybe_steams {
        return None;
    }
    let local = compared(local, line);
    if local.is_open() {
        return None;
    }
    let line = &line.usable();
    let Action::Conflict { candidates, local_is_candidate: true } = decide_on(&local, line) else { return None };
    let [newest] = &candidates[..] else { return None };
    let base = went_from(&local, line).filter(|b| local.content_hash.as_ref() == Some(&b.content_hash))?;
    let asks = |s: &IndexEntry| s.device_id == device.0 || s.device_name == device.1;
    let by = line.unsaid(newest, &base).filter(|s| !asks(s) && !line.has(&s.id, &base))?;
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
    /// They never were the same: the user started the game here without the cloud's
    /// saves, and left those where they are ([`Own::Begun`]).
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
    if only_the_clouds && played_here(&local, line, device).is_empty() {
        return WhoChanged::Cloud;
    }
    // What these equal says nothing of what they went on from.
    match local.own {
        Some(Own::Begun) => return WhoChanged::Anew,
        Some(Own::Unseen) => return WhoChanged::Unknown,
        Some(Own::Played) if local.base.is_none() && !only_the_clouds => return WhoChanged::Unknown,
        _ => {}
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
    let (here, base, other) = (local.content_hash.as_ref()?, went_from(local, line)?, line.get(shown)?);
    let not_uploaded = *here != base.content_hash;
    // `shown` may have that in it, too.
    if !not_uploaded && line.unsaid(shown, &base).is_some() {
        return None;
    }
    let was_seen = matches!(local.own, Some(Own::Begun | Own::Played));
    if not_uploaded && !was_seen && same_saves(here, line).next().is_some() {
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
/// `Nothing` without saves here, and when they are what was synced last.
///
/// Saves the line has already are no new version. This device is at that one
/// when it is a newest one. With an older one nothing is noted: once Ludonimbus
/// syncs these saves, newer ones may take the place of what this device is at
/// unasked, and that these are the same doesn't say that they are from there
/// ([`Local::maybe_steams`]).
pub fn beside(local: &Local, line: &LineView) -> Action {
    let Some(mine) = local.content_hash.as_deref() else { return Action::Nothing };
    if local.base.as_ref().is_some_and(|b| b.content_hash == mine) {
        return Action::Nothing;
    }
    if let Some(newest) = line.head_entries().find(|h| h.content_hash == mine) {
        return Action::Adopt { id: newest.id.clone() };
    }
    if same_saves(mine, line).next().is_some() {
        return Action::Nothing;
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

/// The version that saves went on from which were seen to go on from `hash`,
/// for a device that is at none with that ([`Local::there`] is `local`'s): the
/// one that had them first, not a copy made after it. Who played on from those
/// saves may not know why somebody went back to them ([`went_on_from`]).
///
/// `None` too when nobody can tell:
///
/// - two have them, and neither was made after the other: one of them may be a
///   copy made by hand, over what is here;
/// - that one is newest itself, and a user may have passed over for it what is
///   here;
/// - the device slept, and it was chosen over what Steam Cloud may have put in
///   then ([`LineView::is_over_news`], `past`). Of the version a device is at
///   that is noted before the game is started ([`There::over_news`]).
pub fn seen_as<'a>(hash: &'a str, local: &Local, past: &There, line: &'a LineView) -> Option<&'a IndexEntry> {
    let copy = |s: &IndexEntry| same_saves(hash, line).any(|o| vv::Order::Newer == s.vv.compare(&o.vv));
    let mut first = same_saves(hash, line).filter(|s| !copy(s));
    let (Some(s), None) = (first.next(), first.next()) else { return None };
    let at = Base::of(s, line);
    let passed_over = || line.head_entries().any(|h| h.id == s.id) && line.may_be_passed_over(s, &at, local);
    let came_asleep = || local.slept && line.is_over_news(&at, past) != Some(false);
    (!passed_over() && !came_asleep()).then_some(s)
}

/// The newest version the saves here went on from: the base, or a copy of it.
/// The user of another device made that one current: went back to it, or chose
/// it between two. For who played on from the base it is the same version
/// under a newer name.
///
/// That these did has to be known ([`LineView::were_played`]), or they are the
/// base's still. The user wants the saves of that copy everywhere, and what is here
/// would go over it unasked. That it has what was synced here last says nothing
/// about what is here now, nor does it that the copy was there already when that
/// was: the saves may be gone since, and the game begun anew.
///
/// While the base is newest itself that isn't looked at yet (#375, #398), nor is it of
/// a copy next to it that was there already. But a version that waited goes over no
/// such copy without it: only the base is what it was made on.
///
/// Nor may the user have gone back to it from the very progress that is here:
/// that can have got to them under another name, without Ludonimbus
/// ([`LineView::may_be_passed_over`]). Where several with these saves are
/// newest, each has to be one that these went on from: whatever is made on one
/// goes over them all.
pub fn went_on_from<'a>(local: &Local, line: &'a LineView) -> Option<&'a IndexEntry> {
    let base = local.base.as_ref()?;
    let same = |h: &&IndexEntry| h.id == base.id || (!base.content_hash.is_empty() && h.content_hash == base.content_hash);
    let newest: Vec<&IndexEntry> = line.head_entries().filter(same).collect();
    let itself = newest.iter().copied().find(|h| h.id == base.id);
    let as_synced = local.content_hash.as_deref() == Some(base.content_hash.as_str());
    let seen = line.were_played(local, base);
    let not_looked_at = |h: &IndexEntry| h.id == base.id || (itself.is_some() && !local.waited && local.there.has(h));
    let went_on = |h: &&IndexEntry| not_looked_at(h) || (seen && !line.may_be_passed_over(h, base, local));
    let all = as_synced || newest.iter().all(went_on);
    itself.or(newest.last().copied()).filter(|_| all)
}

/// Whether another device may have the saves here as well, and the line
/// doesn't: no version has them, and nobody saw them being played here from
/// one on (somebody brought them, without Ludonimbus), or Steam Cloud keeps
/// them (`steams`) and brings them everywhere. Given up here, they may still
/// come from there.
pub fn are_unheard_of(local: &Local, steams: bool, line: &LineView) -> bool {
    let Some(here) = local.content_hash.as_deref() else { return false };
    let as_synced = local.base.as_ref().is_some_and(|b| b.content_hash == here);
    let only_here = local.watched && !steams;
    !as_synced && !only_here && same_saves(here, line).next().is_none()
}

/// Whether version `id` was made of saves that the line had before: a user
/// went back to an older version, or kept it in a question. A device that is
/// at the first of them takes it for the same ([`went_on_from`]).
pub fn is_a_copy(id: &str, line: &LineView) -> bool {
    let Some(s) = line.get(id) else { return false };
    let restored = s.origin.as_ref().is_some_and(|o| o.how == "restore");
    restored || same_saves(&s.content_hash, line).any(|o| o.id != s.id && !o.content_hash.is_empty())
}

/// The newest version the saves here stand for in a question: the one they
/// went on from ([`went_on_from`]), else the one that is exactly these saves.
/// A device that lost its record has only that to tell by. `None` when there
/// are none here, whatever was synced last: they stand for nothing, and the
/// user is offered that version like any other.
pub fn mine<'a>(local: &Local, line: &'a LineView) -> Option<&'a IndexEntry> {
    let here = local.content_hash.as_deref()?;
    went_on_from(local, line).or_else(|| line.head_entries().filter(|h| h.content_hash == here).last())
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
        let there = There { line: line.at(id).vv, ..There::default() };
        Local { content_hash: Some(here.into()), base: Some(line.at(id)), there, ..Local::default() }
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

    /// The same saves went up twice, or somebody went back to them.
    #[test]
    fn one_version_under_several_numbers() {
        let all = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect::<Vec<_>>();
        // The one that is what is here is what a device without a record goes on from.
        let l = line(&["a1", "a2 on a1", "b1"]);
        for here in [forgot("a1"), at(&l, "a1", "a1")] {
            assert_eq!(pushed(&l, "c", over(&here, &l, "b1")), (all(&["a2", "x"]), all(&["a1", "b1"])));
        }
        assert_eq!(pushed(&l, "c", over(&forgot("x"), &l, "b1")).1, ["b1"], "nobody can tell");
        // Steam brought b1 to d, and that uploaded it before b did: whichever of them the
        // user is shown, both are gone over.
        let l = line(&["a1", "b1 on a1", "c1 on a1", "d1 on a1 like b1"]);
        for shown in ["b1", "d1"] {
            assert_eq!(pushed(&l, "c", over(&at(&l, "c1", "x"), &l, shown)), (all(&["x"]), all(&["a1", "b1", "c1", "d1"])), "{shown}");
        }
        // What is here went on from it, so neither of them is asked about. That is only
        // known where both were there before it, and not of a version that waited.
        let l = line(&["a1", "b1 on a1", "e1 on a1", "d1 on a1 like b1"]);
        let here = Local { there: l.there(), ..at(&l, "b1", "x") };
        assert_eq!(pushed(&l, "c", beside(&here, &l)), (all(&["e1", "x"]), all(&["a1", "b1", "d1"])));
        for here in [at(&l, "b1", "x"), Local { waited: true, ..here }] {
            assert_eq!(pushed(&l, "c", over(&here, &l, "e1")).0, ["d1", "x"]);
        }

        // A device is at the one it noted, whoever has another number for it.
        let l = line(&["b1", "old a1 on b1 like b1", "old b2 on b1 over a1"]);
        let ask = Action::Conflict { candidates: vec!["b2".into()], local_is_candidate: true };
        assert_eq!([at(&l, "b1", "b1"), at(&l, "a1", "b1"), forgot("b1")].map(|here| decide(&here, &l)), [Action::Pull { id: "b2".into() }, ask.clone(), ask]);
        // Of two that differ one has it in it: that one stands for what is here.
        let l = line(&["b1", "b2 on b1", "c1"]);
        let of_others = Action::Conflict { candidates: vec!["b2".into(), "c1".into()], local_is_candidate: false };
        assert_eq!([at(&l, "b1", "b1"), forgot("b1")].map(|here| decide(&here, &l)), [of_others.clone(), of_others]);

        // Without a content nobody can say that two are the same.
        let mut l = line(&["a1", "b1 on a1", "b2 on b1 like a1", "c1 beside like b1"]);
        assert_eq!(["a1", "b1", "b2", "not there"].map(|id| is_a_copy(id, &l)), [true, false, true, false]);
        l.snapshots.iter_mut().for_each(|s| s.content_hash.clear());
        assert_eq!((is_a_copy("a1", &l), went_on_from(&watched(&l, "a1", "x"), &l)), (false, None));
    }

    #[test]
    fn what_wasnt_seen_to_go_on_from_a_copy_doesnt_replace_it() {
        // b was at b2, and knew of a2, when the user chose b2 on c over that.
        let l = line(&["a1", "b1 on a1", "b2 on b1", "a2 on a1", "c1 on b2 over a2 like b2"]);
        let there = l.there_at("a2");
        let ask = Action::Conflict { candidates: vec!["c1".into()], local_is_candidate: true };
        let played_on = Local { there: there.clone(), ..watched(&l, "b2", "x") };
        assert_eq!(pushed(&l, "b", decide(&played_on, &l)).0, ["x"]);
        // A new game after the saves were gone, or a memory card with older
        // ones, which the line has or not: they look the same. Also where b looked
        // at the line since, before its saves were gone, and knows of c1.
        for (here, there) in ["x", "b1", "a1"].into_iter().flat_map(|here| [(here, there.clone()), (here, l.there())]) {
            let here = Local { there, ..at(&l, "b2", here) };
            assert_eq!((decide(&here, &l), mine(&here, &l)), (ask.clone(), None), "{here:?}");
            // The user keeps them: that ends it.
            assert_eq!(pushed(&l, "b", over(&here, &l, "c1")).0, ["x"]);
        }
        // A program saw b2 at the start of the session and one of those at its end:
        // somebody copied them in while the game was open. So with a2, which the
        // user has just given up. Also where they are cleaned up since.
        for here in ["b1", "a1", "a2"] {
            for l in [l.clone(), l.let_go(&["b1", "a1", "a2"])] {
                let here = Local { there: there.clone(), ..watched(&l, "b2", here) };
                assert_eq!(decide(&here, &l), ask, "{here:?}");
            }
        }
        // a2 came up after this device had been at b2 with nothing new. Somebody saw
        // it played there, so what is here is a copy of that. One that doesn't say
        // so may as well be a copy of what is here.
        let had = |l: &LineView, last: &str| l.had_before(&Local { there: l.there_at(last), ..watched(l, "b2", "a2") }, &l.at("b2"));
        let brought = line(&["a1", "b1 on a1", "b2 on b1", "a2 on a1 unseen", "c1 on b2 over a2 like b2"]);
        assert_eq!((had(&l, "b2"), had(&brought, "b2"), had(&brought, "a2")), (true, false, true));
        assert_eq!(decide(&at(&l, "b2", "b2"), &l), Action::Adopt { id: "c1".into() }, "nothing changed here");
        // What the one it is at takes the place of was there, whatever else this
        // device noted. That one may be cleaned up, or be one of 0.6, of which only
        // the line says that.
        for l in [&l, &l.forget(&["b2"])] {
            let here = Local { there: There::default(), ..watched(&brought, "b2", "b1") };
            assert!(l.had_before(&here, &brought.at("b2")));
        }
        let of_0_6 = line(&["b1 0.6", "b2 0.6"]);
        let here = Local { content_hash: Some("b1".into()), ..Local::default() };
        assert!(of_0_6.had_before(&here, &Base { vv: Vv::new(), ..of_0_6.at("b2") }));
        // It is the very version that was synced last: nobody made it current
        // again since.
        assert_eq!(pushed(&l, "c", decide(&at(&l, "c1", "x"), &l)).0, ["x"]);
        // They are what is newest beside it.
        let l = line(&["a1", "b1 on a1", "a2 on a1", "c1 on b1 like b1"]);
        assert_eq!(mine(&at(&l, "b1", "a2"), &l).unwrap().id, "a2");
    }

    /// Saves that somebody uploaded after b had been at b2 with nothing new, and
    /// that a program saw played on from there on b: whether they may have been
    /// brought to b before that version was in the cloud.
    #[test]
    fn whether_saves_that_came_later_are_from_elsewhere() {
        let had = |since: &[&str], made: &[&str]| {
            let l = line(&[&["a1", "b1 on a1", "a2 on a1", "b2 on b1"], since].concat());
            let made = made.iter().map(|saves| saves.to_string()).collect();
            l.had_before(&Local { there: l.there_at("b2"), made, ..watched(&l, "b2", "x") }, &l.at("b2"))
        };
        // They may be a copy of what is here: Steam Cloud took it there.
        for since in ["c1 on b2 like x unseen", "c1 like x", "old c1 on b2 like x"] {
            assert!(!had(&[since], &[]), "{since}");
        }
        // Somebody saw them played there.
        assert!(had(&["c1 on b2 like x"], &[]));
        // Something is in them that b hadn't, or was given up for them.
        assert!(had(&["c1 on b2", "c2 on c1 like x unseen"], &[]) && had(&["c1 on b2", "c2 on b2 over c1 like x unseen"], &[]));
        // Not when that is b2's saves, or what was made of them here since.
        assert!(!had(&["c1 on b2 like b2", "c2 on c1 like x unseen"], &[]));
        assert!(!had(&["c1 on b2", "c2 on c1 like x unseen"], &["c1"]));
        // b knew a2, but b2 isn't from there. Nor is it where a2 was given up for it,
        // and then c1 says the same of a2 when it goes on from b2: nobody can tell.
        assert!(had(&["c1 on a2 like x unseen"], &[]));
        for on in ["a2", "b2"] {
            let l = line(&["a1", "b1 on a1", "a2 on a1", "b2 on b1 over a2", &format!("c1 on {on} like x unseen")]);
            assert!(l.had_before(&Local { there: l.there_at("b2"), ..watched(&l, "b2", "x") }, &l.at("b2")), "{on}");
        }
        // b2 may be cleaned up: what it was played on from is no news then, either.
        let l = line(&["a1", "b1 on a1", "b2 on b1", "c1 on b2 like x unseen"]);
        assert!(!l.forget(&["b2"]).had_before(&Local { there: l.there_at("b2"), ..watched(&l, "b2", "x") }, &l.at("b2")));
        // The first one that 1.1.1 made of a Steam game doesn't say what is in it.
        assert!(had(&["old steam c1 on b2 like x"], &[]) && !had(&["old steam c1 like x"], &[]));

        // What b made since is in what it is at now.
        let l = line(&["b1", "b2 on b1", "b3 on b2", "c1 on b1 like b2", "c2 on c1 like x unseen"]);
        let had = |last: &str| l.had_before(&Local { there: l.there_at(last), ..watched(&l, "b3", "x") }, &l.at("b3"));
        assert_eq!((had("b1"), had("b2")), (false, true));
    }

    /// A session was watched, and the device is at no version with the saves it began
    /// with: the version that had them first is the one it went on from.
    #[test]
    fn which_version_saves_were_seen_to_go_on_from() {
        let seen = |versions: &[&str], hash: &str, there: &str, past: &str, slept: bool| {
            let l = line(versions);
            let up_to = |id: &str| if id.is_empty() { There::default() } else { l.there_at(id) };
            let here = Local { content_hash: Some("x".into()), slept, there: up_to(there), ..Local::default() };
            seen_as(hash, &here, &up_to(past), &l).map(|s| s.id.clone()).unwrap_or_default()
        };
        for (versions, hash, there, is) in [
            (&["a1", "b1 on a1"][..], "a1", "", "a1"),
            (&["a1", "b1 on a1"], "nobody has them", "", ""),
            (&["a1", "b1 on a1", "b2 on b1 like a1"], "a1", "", "a1"), // somebody went back to them
            // Two uploaded the same. Which of them it was nobody can tell.
            (&["a1", "c1", "b1 on a1 like c1", "d1 on a1"], "c1", "", ""),
            (&["a1", "c1", "b1 on a1 like c1", "d1 on b1 over c1"], "c1", "", ""),
            // The newest was put in the place of one that may be what is here.
            (&["c1", "b1 over c1"], "b1", "", ""),
            (&["c1", "b1 over c1"], "b1", "c1", "b1"),  // that was there before
            (&["a1", "b1 beside on a1"], "b1", "", ""), // it is only kept beside the history
        ] {
            assert_eq!(seen(versions, hash, there, "", false), is, "{hash} in {versions:?}, there was {there}");
        }
        // The device slept since, and Steam Cloud keeps the saves. Where somebody chose what
        // it began with over what was played after this device was, that may be here.
        assert_eq!(seen(&["a1", "b1 on a1", "b2 on b1"], "b2", "b2", "", true), "b2");
        for (versions, first) in
            [(["a1", "b1 on a1", "b2 on b1", "b3 on b1 over b2 like b1 restored"], "b1"), (["a1", "b1 on a1", "b2 on b1", "c1 on a1 over b2"], "c1")]
        {
            let newest = &versions[3][..2];
            let of = [("", false), ("b2", true), ("b1", true), ("", true)].map(|(past, slept)| seen(&versions, first, newest, past, slept));
            assert_eq!(of, [first, first, "", ""]);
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
            (&["steam a1", "old steam b1 on a1"], "", "a1", b),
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
        let ask = |newest: &[&str], local_is_candidate| {
            let candidates = newest.iter().map(|id| id.to_string()).collect();
            Action::Conflict { candidates, local_is_candidate }
        };
        for newest in ["b3 on b2", "b3 on a1 over b2"] {
            let l = line(&["a1", "b2 on a1", newest]);
            for here in ["a1", "b2", "x"] {
                assert_eq!((decide(&maybe(here), &l), told(&maybe(here), &l, "a")), (ask(&["b3"], true), vec![WhoChanged::Unknown]), "{here} and {newest}");
            }
            assert_eq!(decide(&maybe("b3"), &l), Action::Adopt { id: "b3".into() });
            assert_eq!(decide(&forgot("b2"), &l), Action::Pull { id: "b3".into() }, "one that never synced takes it for that one");
        }
        // Next to several they are one more, but for one of those.
        let l = line(&["a1", "b2 on a1", "b3 on b2", "c1 on b2"]);
        let of = |here: Local| (decide(&here, &l), told(&here, &l, "a"));
        assert_eq!(of(maybe("b2")), (ask(&["b3", "c1"], true), vec![WhoChanged::Unknown; 2]));
        assert_eq!(of(maybe("c1")), (ask(&["b3", "c1"], false), vec![WhoChanged::Cloud]));
        assert_eq!(of(forgot("b2")), (ask(&["b3", "c1"], false), vec![WhoChanged::Cloud; 2]));
    }

    /// Made here, and nobody has chosen about them yet. Whichever has the very same
    /// saves is another one, so the user is asked until somebody chose. When these
    /// were taken elsewhere, the newest version names what this device made of them.
    #[test]
    fn progress_of_this_devices_own_is_none_of_the_lines() {
        let own = |how, here: &str, kept: &[&str]| Local { own: Some(how), kept: kept.iter().map(|id| id.to_string()).collect(), ..forgot(here) };
        let ask = |newest: &[&str], local_is_candidate| {
            let candidates = newest.iter().map(|id| id.to_string()).collect();
            Action::Conflict { candidates, local_is_candidate }
        };
        let l = line(&["a1", "b2 on a1", "c1 beside on a1 like a1", "b3 on b2"]);
        let taken = line(&["a1", "b2 on a1", "c1 beside on a1 like a1", "b3 on c1 over b2 like a1 restored", "b4 on b3"]);
        let pull = |id: &str| Action::Pull { id: id.into() };
        for (how, who) in [(Own::Begun, WhoChanged::Anew), (Own::Played, WhoChanged::Unknown)] {
            for here in ["a1", "b2", "x"] {
                for (l, newest) in [(&l, "b3"), (&taken, "b4")] {
                    let here = own(how, here, &[]);
                    assert_eq!((decide(&here, l), told(&here, l, "c")), (ask(&[newest], true), vec![who]), "{here:?}");
                }
            }
            assert_eq!(decide(&own(how, "a1", &["c1"]), &l), ask(&["b3"], true));
            assert_eq!(decide(&own(how, "a1", &["c1"]), &taken), pull("b4"));
            assert_eq!(decide(&own(how, "b3", &[]), &l), Action::Adopt { id: "b3".into() });
        }
        assert_eq!(decide(&forgot("b2"), &l), pull("b3"), "nobody saw how these came to be");
        // Next to several they are one more, also when one of those looks the same.
        let several = line(&["a1", "b2 on a1", "b3 on b2", "d1 on b2"]);
        let of = |here: Local| (decide(&here, &several), told(&here, &several, "c"));
        assert_eq!(of(own(Own::Begun, "b2", &[])), (ask(&["b3", "d1"], true), vec![WhoChanged::Anew; 2]));
        assert_eq!(of(own(Own::Begun, "d1", &[])), (ask(&["b3", "d1"], true), vec![WhoChanged::Anew]));
        assert_eq!(of(own(Own::Played, "d1", &[])), (ask(&["b3", "d1"], true), vec![WhoChanged::Unknown]));
        assert_eq!(of(own(Own::Unseen, "d1", &[])), (ask(&["b3", "d1"], true), vec![WhoChanged::Unknown]));
        // So they are on a device that is at a version of the line, whichever.
        let at_one = |how, id: &str, here: &str| Local { own: Some(how), ..at(&several, id, here) };
        for id in ["a1", "b2", "b3", "d1"] {
            for here in ["a1", "b2", "b3", "d1", "x"] {
                let (played, begun) = (of(at_one(Own::Played, id, here)), of(at_one(Own::Begun, id, here)));
                let others = if ["b3", "d1"].contains(&here) { 1 } else { 2 };
                assert_eq!((&played.0, played.1.len()), (&ask(&["b3", "d1"], true), others), "{here} at {id}");
                assert!(played.1.iter().all(|who| [WhoChanged::Both, WhoChanged::Unknown].contains(who)), "{here} at {id}: {played:?}");
                assert_eq!(begun, (ask(&["b3", "d1"], true), vec![WhoChanged::Anew; others]));
                assert_eq!(of(at_one(Own::Unseen, id, here)).1, vec![WhoChanged::Unknown; others]);
            }
        }
        assert_eq!(of(at_one(Own::Played, "a1", "d1")).1, vec![WhoChanged::Both]);
        assert_eq!(of(at(&several, "d1", "d1")), (ask(&["b3", "d1"], false), vec![WhoChanged::Cloud]), "nobody has to be asked about these");
        // Played back to what it was at, and the cloud went on.
        for (id, here) in [("a1", "a1"), ("b2", "b2"), ("b2", "a1")] {
            assert_eq!(decide(&Local { own: Some(Own::Played), ..at(&l, id, here) }, &l), ask(&["b3"], true), "{here} at {id}");
        }
        assert_eq!(decide(&at(&l, "b2", "b2"), &l), pull("b3"));
        assert_eq!(decide(&Local { own: Some(Own::Played), kept: vec!["b2".into()], ..at(&l, "b2", "b2") }, &l), pull("b3"), "that is its own");
        // A version of this device with the same saves tells nothing of what they came
        // after. One that it made of them does.
        let apart = line(&["a1", "c1 on a1", "c2 on c1", "b1 on a1"]);
        assert_eq!(told(&own(Own::Played, "c1", &[]), &apart, "c"), vec![WhoChanged::Unknown; 2]);
        let made = Local { own: Some(Own::Played), ..at(&apart, "c2", "x") };
        assert_eq!(told(&made, &apart, "c"), vec![WhoChanged::Unknown, WhoChanged::Both]);
        // Nor is an older Ludonimbus why, but for the one it made.
        let old = line(&["steam a1", "old steam b1 on a1"]);
        let open = Local { own: Some(Own::Played), ..at(&old, "a1", "a1") };
        let made = Local { kept: vec!["a1".into()], ..open.clone() };
        let of = [forgot("a1"), own(Own::Played, "a1", &[]), open, made];
        assert_eq!(of.map(|here| older_app(&here, &old, ("c", "")).is_some()), [true, false, false, true]);
        // At a version of its own beside the history. The user may just have gone
        // back to it, whatever the newest one says of it.
        for (l, newest) in [(&l, "b3"), (&taken, "b4")] {
            for here in ["a1", "b2", "x"] {
                let here = Local { kept: vec!["c1".into()], ..at(l, "c1", here) };
                assert_eq!((decide(&here, l), told(&here, l, "c")), (ask(&[newest], true), vec![WhoChanged::Unknown]), "{here:?}");
            }
        }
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
            (&["a1", "b1 on a1", "c1 on a1"], "", "b1", "b", "c1", Both),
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
        // Played here, and exactly what a7 was played on from. Steam may have carried it
        // there: a device that leaves its saves to Steam doesn't say what else it had.
        // Just so where nothing shows that they ever were the same.
        for versions in [&["a1", "steam a2 on a1", "steam c4 on a2", "steam a7 on c4"][..], &["a1", "steam c4", "steam a7 on c4"]] {
            let l = line(versions);
            let played = |text: &str| Local { own: Some(Own::Played), ..at(&l, "a1", text) };
            assert_eq!(["c4", "x"].map(|text| who_changed(&played(text), &l, "b", "a7")), [Unknown, Both], "{versions:?}");
        }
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
        for of in [|l: &LineView, here: &str| at(l, "a1", here), |_: &LineView, here: &str| forgot(here)] {
            assert_eq!(["b2", "c1"].map(|here| beside(&of(&l, here), &l)), [Action::Nothing, Action::Adopt { id: "c1".into() }]);
            assert!(matches!(beside(&of(&l, "x"), &l), Action::Push { .. }));
        }
    }
}
