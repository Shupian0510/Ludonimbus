//! Progress of this device's own that nobody has chosen about yet.
//!
//! A session that began with one thing and left another made new progress of
//! this device's own, where a program saw both: whichever version the device
//! was at, and whatever that progress happens to equal. So did a user who began
//! the game anew. Two devices can play their way to the very same saves, and
//! that the line has a version with these contents says nothing of what its
//! devices were asked. What is here has to be asked about before anything takes
//! its place, until one of four things settles it ([`Settled`]).
//!
//! All of that is told here, and nowhere else:
//!
//! - how it comes to be: [`Came::begun`], and [`known`] for what was seen of a
//!   session ([`left_by`] once that is over);
//! - how it becomes a version of this device's ([`once_made`],
//!   [`Came::made_into`], [`Came::keep`]). While the device is at that one, its
//!   number is all that counts: what others make says whether they have it;
//! - how it is settled ([`Came::settled`]): whoever does that says why, and a
//!   device that comes to be at a version, or forgets which one it was at, can't
//!   be noted without saying what becomes of its own progress;
//! - whether it is open still: [`Local::is_open`]. What decides
//!   ([`crate::cloud::decide`]) and what is said to the user go by that;
//! - and, once more, before a sync that nobody chose for replaces what is here:
//!   [`unasked`], [`may_go`].
//!
//! Where nobody saw how the saves came to be, what they equal is all there is to
//! go by. They are that version then. But where several are newest, and the
//! device was at another one, nobody has said either that this one is to stay
//! ([`Own::Unseen`]).

use crate::cloud::decide::{self, Action, Local, Own};
use crate::cloud::line::LineView;
use crate::cloud::v2::Manifest;
use crate::snapshot;
use crate::state::{GameState, Watched};
use serde::{Deserialize, Serialize};

/// How the saves here came to be, as far as it is known, until nobody has to ask
/// about them any more ([`GameState::came`]). That the line has a version with the
/// same contents doesn't say it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Came {
    /// They are progress of this device's own ([`Local::own`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    own: Option<Own>,
    /// The versions this device made of that progress as it is now, by id.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    kept: Vec<String>,
    /// The contents a program saw a session leave that made them, where the device
    /// didn't sleep meanwhile. Only asked of saves that Steam Cloud keeps
    /// ([`once_taken_for`]): it may have brought others since.
    #[serde(skip_serializing_if = "Option::is_none")]
    left: Option<String>,
}

/// Why nobody has to be asked any more about progress of this device's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Settled {
    /// The user said on this device whose saves are to stay, or put others here: went
    /// back to a version, imported one.
    Chosen,
    /// What is here is a version of the line, and what takes its place has that in it:
    /// by its number, or by its contents where nobody saw how the saves came to be.
    Numbered,
    /// There is nothing else to choose: every newest version has just these saves.
    NothingElse,
    /// They are gone from here, and nothing would be replaced.
    Gone,
}

impl Settled {
    /// For the log.
    pub(super) fn why(self) -> &'static str {
        match self {
            Settled::Chosen => "the user chose it",
            Settled::Numbered => "it has what was here in it",
            Settled::NothingElse => "it is what is here",
            Settled::Gone => "there were no saves here",
        }
    }
}

impl Came {
    pub(crate) fn is_unknown(&self) -> bool {
        *self == Came::default()
    }

    pub(crate) fn own(&self) -> Option<Own> {
        self.own
    }

    pub(super) fn kept(&self) -> &[String] {
        &self.kept
    }

    /// Whether they were made here, for all that is known: played, or begun anew.
    pub(super) fn is_made_here(&self) -> bool {
        matches!(self.own, Some(Own::Begun | Own::Played))
    }

    /// The user began the game anew: these came after nothing.
    pub(super) fn begun() -> Came {
        Came { own: Some(Own::Begun), ..Came::default() }
    }

    /// Nobody saw how these came to be what one of several newest versions is.
    pub(crate) fn unseen() -> Came {
        Came { own: Some(Own::Unseen), ..Came::default() }
    }

    /// They were played here, and are others than before.
    fn played(&self) -> Came {
        let own = if self.own == Some(Own::Begun) { Own::Begun } else { Own::Played };
        Came { own: Some(own), ..Came::default() }
    }

    /// The same once this device made version `id` of them and is at that one, or was
    /// until it went beside the history.
    pub(super) fn made_into(&self, id: &str) -> Came {
        Came { kept: vec![id.to_string()], left: self.left.clone(), ..self.played() }
    }

    /// This device put version `id` of them beside the history.
    pub(super) fn keep(&mut self, id: &str) {
        if self.is_made_here() {
            self.kept.push(id.to_string());
        }
    }

    /// Nobody has to be asked about them any more. Nothing is done with the reason:
    /// who has none to give has to leave them as they are.
    pub(super) fn settled(&self, _why: Settled) -> Came {
        Came::default()
    }
}

/// What the session `w` made, for all that has been told of it: saves that it didn't
/// find so were played, whatever it found: other ones, none, or some that couldn't be
/// read. Those that are what was synced last (`as_synced`) may have been here then.
fn made_by(w: &Watched, here: &str, as_synced: bool) -> bool {
    here != snapshot::EMPTY_HASH && w.after.is_none() && w.kept.as_ref().or(w.before.as_ref()).map_or(!as_synced, |told| told != here)
}

/// What is known of the saves `here`, after what was `seen` of a session. Also while it
/// goes on, and when nobody saw how it ended: the launch wrapper was killed, or the
/// power went. Once it is noted what it left ([`left_by`]) that has been told, as it
/// has of what is beside the history by now ([`Watched::kept`]).
///
/// Progress that is a version of this device's by now goes by that one's number. When
/// other saves are here since, and nobody saw them come, that number says nothing of
/// them.
pub(super) fn known(g: &GameState, seen: Option<&Watched>, here: &str) -> Came {
    let as_synced = g.last_synced_hash.as_deref() == Some(here);
    if seen.is_some_and(|w| made_by(w, here, as_synced)) {
        return g.came.played();
    }
    let is_told = g.last_synced_id.as_ref().is_some_and(|id| g.came.kept.contains(id));
    if is_told && !as_synced && here != snapshot::EMPTY_HASH {
        return Came::default();
    }
    g.came.clone()
}

/// The same as it is noted what the session [`GameState::watched`] left (`here`). The
/// device `slept` in the middle of it, or didn't.
pub(super) fn left_by(g: &GameState, here: &str, slept: bool) -> Came {
    let mut came = known(g, g.watched.as_ref(), here);
    let is_new = g.watched.as_ref().is_some_and(|w| w.before.as_deref() != Some(here));
    if came.own.is_some() && is_new && !slept {
        came.left = Some(here.to_string());
    }
    came
}

/// The same before this device forgets which version it is at, and what it saw. `here`:
/// what the saves are now, where nobody noted what the last session left; an error
/// when they can't be read. They count as its own then: asked about once too often at
/// worst.
pub(super) fn once_forgotten(g: &GameState, here: Option<&anyhow::Result<String>>) -> Came {
    let came = match here {
        Some(Ok(here)) => known(g, g.watched.as_ref(), here),
        Some(Err(_)) => g.came.played(),
        // What was here since the last sync no version has.
        None => match g.watched.as_ref().and_then(|w| w.after.as_ref()) {
            Some(left) if left != snapshot::EMPTY_HASH && g.last_synced_id.is_some() && g.last_synced_hash.as_ref() != Some(left) => g.came.played(),
            _ => g.came.clone(),
        },
    };
    // The user was asked whose are to stay, and hasn't said.
    let is_asked = g.conflict.as_ref().is_some_and(|c| g.last_synced_hash.as_ref().is_some_and(|at| *at != c.local_hash));
    if came.is_unknown() && is_asked {
        Came::unseen()
    } else {
        came
    }
}

/// What becomes of it as this device makes version `m` of the saves here, and is at
/// that one. `no_base`: that was made at no version, and whether the line has a place
/// for it is told as it goes up. `over_others`: it takes the place of what others made
/// since. `brought`: the user went back to these saves, or took them from elsewhere.
pub(super) fn once_made(g: &GameState, m: &Manifest, no_base: bool, over_others: bool, brought: bool) -> Came {
    let came = &g.came;
    match g.last_synced_id {
        _ if no_base => came.made_into(&m.id),
        _ if over_others || brought => came.settled(Settled::Chosen),
        // The first of its line.
        None => came.settled(Settled::NothingElse),
        // Nobody saw it being made: it goes on from the one before, and is that one's.
        Some(_) if came.own.is_none() => came.clone(),
        Some(_) => came.made_into(&m.id),
    }
}

/// Whether every newest version of `line` has just the saves `here`.
fn is_nothing_else(line: &LineView, here: Option<&str>) -> bool {
    line.head_entries().all(|h| here == Some(h.content_hash.as_str()))
}

/// What becomes of it once this device is at what is here, and has seen what is newest
/// in `line` ([`LineView::usable`]).
pub(super) fn once_in_step(g: &GameState, line: &LineView) -> Came {
    match is_nothing_else(line, g.last_synced_hash.as_deref()) {
        true => g.came.settled(Settled::NothingElse),
        false => g.came.clone(),
    }
}

/// What becomes of it as this device takes the saves here (`local`) for the newest
/// version of `line` ([`LineView::usable`]) that has the same contents. The next
/// progress goes on from that one. That is not to say that it is to stay, where
/// another one is newest as well: whoever was to be asked still is.
///
/// Steam Cloud may have carried them here where it `keeps` the saves, and nobody is
/// asked. What a program saw a session leave is this device's own all the same, for
/// when Ludonimbus syncs it.
pub(super) fn once_taken_for(g: &GameState, local: &Local, line: &LineView, keeps: bool) -> Came {
    let here = local.content_hash.as_deref();
    if is_nothing_else(line, here) {
        return g.came.settled(Settled::NothingElse);
    }
    match local.own {
        Some(_) if keeps && (here.is_none() || g.came.left.as_deref() != here) => Came::default(),
        Some(Own::Unseen) => Came::unseen(),
        Some(_) => g.came.clone(),
        None => Came::default(),
    }
}

impl Local {
    /// Whether the saves here are progress of this device's own that nobody has chosen
    /// about: other than any version there is, whatever they equal. Not while it is at
    /// a version that it made of them.
    pub(crate) fn is_open(&self) -> bool {
        self.own.is_some() && self.base.as_ref().is_none_or(|b| !self.kept.contains(&b.id))
    }
}

/// Why version `id` of `line` may take the place of the saves here (`local`) without a
/// question. `None`: they are to be asked about.
pub(super) fn may_go(local: &Local, id: &str, line: &LineView) -> Option<Settled> {
    if local.content_hash.is_none() {
        return Some(Settled::Gone);
    }
    let local = decide::compared(local, line);
    (!local.is_open() || line.has_kept(id, &local.kept)).then_some(Settled::Numbered)
}

/// `action`, as a sync that nobody chose for does it. The one step that replaces all
/// that is here without asking is not to do that with progress nobody has chosen
/// about: that is asked about instead. [`decide::decide`] goes by the same, and never
/// says so. Should it ever be mistaken, the user is asked once too often, and loses
/// nothing.
pub(super) fn unasked(action: Action, local: &Local, line: &LineView) -> Action {
    match action {
        Action::Pull { id } if may_go(local, &id, line).is_none() => Action::Conflict { candidates: vec![id], local_is_candidate: true },
        action => action,
    }
}

#[cfg(test)]
mod tests {
    use super::super::{local_of, watched};
    use super::*;
    use crate::cloud::lineage::tests::line;
    use crate::config::{GameEntry, StoreLink};
    use crate::snapshot::{LocalFile, LocalState};
    use chrono::Utc;

    fn saves(hash: &str) -> LocalState {
        let file = LocalFile { logical: "data/slot1.sav".into(), abs: Default::default(), size: 1, mtime: 0 };
        LocalState { hash: hash.into(), files: vec![file], ..LocalState::default() }
    }

    /// A device that is at version `id`, and knows this of its saves.
    fn at(id: &str, came: Came) -> GameState {
        GameState { last_synced_id: Some(id.into()), last_synced_hash: Some(id.into()), came, ..GameState::default() }
    }

    fn at_none(came: Came) -> GameState {
        GameState { came, ..GameState::default() }
    }

    fn played() -> Came {
        Came::default().played()
    }

    /// What a session found, and left where that is noted.
    fn session(before: Option<&str>, after: Option<&str>) -> Watched {
        Watched { since: Utc::now(), before: before.map(Into::into), kept: None, after: after.map(Into::into), slept: false }
    }

    /// Whether the saves `here` have to be asked about once this device knows `came` of
    /// them.
    fn open(g: &GameState, came: Came, here: &str) -> Option<Own> {
        let g = GameState { came, ..g.clone() };
        let local = local_of(&saves(here), &g);
        local.is_open().then_some(local.own?)
    }

    /// Every way this device comes to have progress of its own, notes a version of it and
    /// forgets where it was, and whether its user is to be asked about it from then on.
    #[test]
    fn how_it_comes_to_be_and_what_settles_it() {
        let (nobody, unseen) = (Came::default, Came::unseen);
        let (is_played, is_begun, is_unseen) = (Some(Own::Played), Some(Own::Begun), Some(Own::Unseen));

        // A session: what it found (`None`: nobody could read it), and what is here since.
        for g in [at_none(nobody()), at("a1", nobody()), at("a1", played().made_into("a1"))] {
            for (before, here, own) in [
                (Some("x"), "y", is_played),
                (Some("a1"), "b1", is_played),
                (None, "y", is_played),
                (Some("a1"), "a1", None),
                (Some("x"), snapshot::EMPTY_HASH, None),
            ] {
                assert_eq!(open(&g, known(&g, Some(&session(before, None)), here), here), own, "from {before:?} to {here}: {g:?}");
            }
        }
        let kept = Watched { kept: Some("y".into()), ..session(Some("x"), None) };
        for (came, seen, here, own) in [
            (nobody(), Some(session(Some("x"), None)), "a1", is_played), // played back to what it was at
            (nobody(), Some(session(None, None)), "a1", None),           // that may have been here all along
            (Came::begun(), Some(session(Some("x"), None)), "y", is_begun),
            (unseen(), Some(session(Some("a1"), None)), "y", is_played),
            (nobody(), Some(session(Some("x"), Some("y"))), "y", None), // told when it ended
            (nobody(), Some(kept), "y", None),                          // told by what is beside the history
            (nobody(), None, "y", None),
        ] {
            let g = at("a1", came);
            assert_eq!(open(&g, known(&g, seen.as_ref(), here), here), own, "{seen:?}, {here}: {g:?}");
        }

        // While this device is at the version it made of it, that one's number counts, for
        // the very same saves.
        for own in [played(), Came::begun(), unseen()] {
            let (g, numbered) = (at("a1", own.clone()), at("a2", own.made_into("a2")));
            assert_eq!([open(&g, own.clone(), "y"), open(&at_none(own.clone()), own.clone(), "y")], [own.own(); 2]);
            assert_eq!([open(&numbered, numbered.came.clone(), "a2"), open(&numbered, known(&numbered, None, "z"), "z")], [None; 2]);
            // It went beside the history, or this device is at another one.
            assert!([at_none(nobody()), at("b1", nobody())].iter().all(|g| open(g, numbered.came.clone(), "a2").is_some()));

            // A version is made here: at no version, over what others made, or of saves that
            // the user brought here.
            for (g, no_base, over_others, brought, counts) in [
                (at("a1", own.clone()), false, false, false, true),
                (at("a1", own.clone()), false, true, false, false),
                (at("a1", own.clone()), false, false, true, false),
                (at_none(own.clone()), false, false, false, false), // the first of its line
                (at_none(own.clone()), true, false, false, true),
            ] {
                let m = Manifest { id: "a2".into(), ..Manifest::default() };
                let came = once_made(&g, &m, no_base, over_others, brought);
                assert_eq!(came.kept() == ["a2"], counts, "{no_base} {over_others} {brought}: {g:?}");
                assert_eq!(came.is_unknown(), !counts);
            }
        }

        // It is at what is here, or takes that for the newest version with these contents:
        // that settles it only where there is nothing else to choose.
        let in_step = |versions: &[&str], id: &str| open(&at(id, played()), once_in_step(&at(id, played()), &line(versions)), id);
        assert_eq!((in_step(&["b1", "a2", "c1 on b1 like a2"], "a2"), in_step(&["b1", "a2"], "a2")), (None, is_played));
        let (one, two) = (line(&["a1", "b1 on a1"]), line(&["a1", "b1 on a1", "c1 on a1"]));
        let left = |here: &str| Came { left: Some(here.into()), ..played() };
        for (came, own, l, steam_keeps, stays) in [
            (left("b1"), is_played, &one, false, None),
            (left("b1"), is_played, &two, false, is_played),
            (left("b1"), is_played, &two, true, is_played),
            (left("x"), is_played, &two, true, None), // Steam may have brought these
            (unseen(), is_unseen, &two, true, None),
            (nobody(), is_unseen, &two, false, is_unseen),
            (nobody(), None, &two, false, None),                 // it was never at another one
            (played().made_into("a1"), None, &two, false, None), // others are here now, and nobody saw them come
        ] {
            let local = Local { content_hash: Some("b1".into()), own, ..Local::default() };
            let taken = once_taken_for(&at("a1", came.clone()), &local, l, steam_keeps);
            assert_eq!(open(&at("b1", nobody()), taken, "b1"), stays, "Steam keeps them {steam_keeps}: {came:?}");
        }
        // What a session left counts there, unless the device slept in the middle of it.
        for (before, here, slept, counts) in [
            (Some("a1"), "x", false, true),
            (Some("a1"), "x", true, false),
            (None, "x", false, true),
            (Some("x"), "x", false, false),
            (None, "a1", false, false),
        ] {
            let g = GameState { watched: Some(session(before, None)), ..at("a1", nobody()) };
            assert_eq!(left_by(&g, here, slept).left.is_some(), counts, "from {before:?} to {here}, slept {slept}");
        }

        // The game leaves the library, or goes to another folder or line.
        let read = |here: &str| Some(anyhow::Ok(here.to_string()));
        for (came, watched, here, own) in [
            (nobody(), None, None, None),
            (Came::begun(), None, None, is_begun),
            (nobody(), Some(session(Some("a1"), None)), read("y"), is_played),
            (nobody(), Some(session(Some("a1"), None)), read("a1"), None),
            (nobody(), Some(session(Some("a1"), None)), Some(Err(anyhow::anyhow!("can't be read"))), is_played),
            (nobody(), Some(session(Some("x"), Some("y"))), None, is_played), // no version has them
            (nobody(), Some(session(Some("y"), Some("a1"))), None, None),
            (nobody(), Some(session(Some("y"), Some(snapshot::EMPTY_HASH))), None, None),
        ] {
            let g = GameState { watched, ..at("a1", came) };
            assert_eq!(open(&at_none(nobody()), once_forgotten(&g, here.as_ref()), "y"), own, "{here:?}: {g:?}");
        }

        // Nobody saw how these came to be what one of several newest versions is.
        let steams = GameEntry { store: Some(StoreLink::default()), ..Default::default() };
        for (game, g, here, l, own) in [
            (&GameEntry::default(), at("a1", nobody()), "b1", &two, is_unseen),
            (&GameEntry::default(), at("b1", unseen()), "c1", &two, is_unseen), // put here since
            (&GameEntry::default(), at("a1", played()), "b1", &two, is_played),
            (&GameEntry::default(), at("a1", nobody()), "b1", &one, None),
            (&GameEntry::default(), at_none(nobody()), "b1", &two, None),
            (&GameEntry::default(), at("a1", nobody()), "x", &two, None),
            (&steams, at("a1", nobody()), "b1", &two, None),
        ] {
            assert_eq!(watched::local_in("d", game, &saves(here), &g, l).own, own, "{here}: {g:?}");
        }
        // The version made of it is that also once the line has let go of it.
        let let_go = |id: &str| watched::local_in("a", &GameEntry::default(), &saves("a9"), &at("a9", played().made_into(id)), &one).is_open();
        assert_eq!((let_go("a9"), let_go("a8")), (false, true));
    }

    /// Before a sync that nobody chose for replaces what is here. What `decide` said
    /// doesn't count: it may be mistaken.
    #[test]
    fn nothing_open_is_replaced_unasked() {
        let l = line(&["a1", "c1 beside on a1", "c2 on a1", "b2 on a1 over c1", "b3 on b2"]);
        let base = |id: &str| Some(l.at(id));
        let of = |own: Option<Own>, base: Option<decide::Base>, kept: &[&str]| Local {
            content_hash: Some("x".into()),
            own,
            base,
            kept: kept.iter().map(|id| id.to_string()).collect(),
            ..Local::default()
        };
        let pull = || Action::Pull { id: "b3".into() };
        let ask = || Action::Conflict { candidates: vec!["b3".into()], local_is_candidate: true };
        for own in [Own::Begun, Own::Played, Own::Unseen] {
            for (base, kept) in [(None, vec![]), (base("a1"), vec![]), (base("a1"), vec!["c2"]), (None, vec!["c2"]), (base("c1"), vec!["c1"])] {
                let here = of(Some(own), base, &kept);
                assert_eq!((may_go(&here, "b3", &l), unasked(pull(), &here, &l)), (None, ask()), "{here:?}");
            }
            // At the version made of it, or that one is known to be in the other.
            for (base, kept) in [(base("c2"), vec!["c2"]), (None, vec!["a1"])] {
                let here = of(Some(own), base, &kept);
                assert_eq!((may_go(&here, "b3", &l), unasked(pull(), &here, &l)), (Some(Settled::Numbered), pull()), "{here:?}");
            }
            assert_eq!(may_go(&Local { content_hash: None, ..of(Some(own), base("a1"), &[]) }, "b3", &l), Some(Settled::Gone));
        }
        assert_eq!(unasked(pull(), &of(None, base("a1"), &[]), &l), pull());
        assert_eq!(unasked(Action::Nothing, &of(Some(Own::Played), base("a1"), &[]), &l), Action::Nothing);
    }
}
