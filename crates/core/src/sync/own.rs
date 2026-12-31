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

    pub(super) fn own(&self) -> Option<Own> {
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
    pub(super) fn unseen() -> Came {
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
    match here {
        Some(Ok(here)) => known(g, g.watched.as_ref(), here),
        Some(Err(_)) => g.came.played(),
        // What was here since the last sync no version has.
        None => match g.watched.as_ref().and_then(|w| w.after.as_ref()) {
            Some(left) if left != snapshot::EMPTY_HASH && g.last_synced_id.is_some() && g.last_synced_hash.as_ref() != Some(left) => g.came.played(),
            _ => g.came.clone(),
        },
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
    use super::super::local_of;
    use super::*;
    use crate::cloud::lineage::tests::line;
    use crate::config::StoreLink;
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

    /// Whatever was seen of a session, on a device wherever it is.
    #[test]
    fn what_a_session_made_is_progress_of_this_devices_own() {
        let was = |g: GameState, before: Option<&str>, here: &str| open(&g, known(&g, Some(&session(before, None)), here), here);
        let nobody = Came::default;
        for g in [at_none(nobody()), at("a1", nobody()), at("a1", played().made_into("a1"))] {
            assert_eq!(was(g.clone(), Some("x"), "y"), Some(Own::Played), "{g:?}");
            assert_eq!(was(g.clone(), Some("a1"), "b1"), Some(Own::Played), "whatever it equals: {g:?}");
            assert_eq!(was(g.clone(), None, "y"), Some(Own::Played), "it found none, or nobody could read them: {g:?}");
            assert_eq!(was(g.clone(), Some("a1"), "a1"), None, "it was only looked at: {g:?}");
            assert_eq!(was(g, Some("x"), snapshot::EMPTY_HASH), None);
        }
        // Played back to what it was at. Not when they may have been that all along.
        assert_eq!((was(at("a1", nobody()), Some("x"), "a1"), was(at("a1", nobody()), None, "a1")), (Some(Own::Played), None));
        assert_eq!(was(at("a1", Came::begun()), Some("x"), "y"), Some(Own::Begun), "begun anew, and played on");
        assert_eq!(was(at("a1", Came::unseen()), Some("a1"), "y"), Some(Own::Played));
        // What it left has been told, and so has what is beside the history by now.
        let g = at("a1", nobody());
        let told = [session(Some("x"), Some("y")), Watched { kept: Some("y".into()), ..session(Some("x"), None) }];
        assert_eq!(told.map(|w| open(&g, known(&g, Some(&w), "y"), "y")), [None, None]);
        assert_eq!(open(&g, known(&g, None, "y"), "y"), None, "nobody saw anything");
    }

    /// Until somebody chose, nothing settles it but that this device made a version of
    /// it. That one's number counts then, and only for the very same saves.
    #[test]
    fn it_stays_open_until_one_of_four_things_settles_it() {
        for own in [played(), Came::begun(), Came::unseen()] {
            let how = own.own();
            let g = at("a1", own.clone());
            assert_eq!((open(&g, known(&g, None, "y"), "y"), open(&g, known(&g, None, "z"), "z")), (how, how), "also when others came since");
            assert_eq!(open(&at_none(own.clone()), own.clone(), "y"), how);
            let numbered = at("a2", own.made_into("a2"));
            assert_eq!(open(&numbered, numbered.came.clone(), "a2"), None);
            assert_eq!(open(&numbered, known(&numbered, None, "z"), "z"), None, "that number isn't these saves'");
            assert_eq!(known(&numbered, None, snapshot::EMPTY_HASH), numbered.came, "they may come back");
            // It went beside the history, or this device is at another version.
            assert!(open(&at_none(numbered.came.clone()), numbered.came.clone(), "a2").is_some());
            assert!(open(&at("b1", numbered.came.clone()), numbered.came, "a2").is_some());
            for why in [Settled::Chosen, Settled::Numbered, Settled::NothingElse, Settled::Gone] {
                assert_eq!(open(&g, own.settled(why), "y"), None);
            }
        }
    }

    /// Which versions are of the saves as they are now. Whose progress they are stays:
    /// a game that was begun anew stays that while it is played on.
    #[test]
    fn versions_of_progress_of_its_own() {
        let kept = |came: &Came| (came.own, came.kept.join(" "));
        let mut came = Came::default();
        came.keep("a1");
        assert_eq!(kept(&came), (None, String::new()), "nobody knows how these came to be");
        let mut came = Came::unseen();
        came.keep("a1");
        assert_eq!(kept(&came), (Some(Own::Unseen), String::new()), "nor these");
        let mut came = came.played();
        came.keep("a1");
        came.keep("a2");
        assert_eq!(kept(&came), (Some(Own::Played), "a1 a2".into()));
        assert_eq!(kept(&came.made_into("a3")), (Some(Own::Played), "a3".into()));
        assert_eq!(kept(&came.played()), (Some(Own::Played), String::new()));
        let begun = Came::begun().made_into("a4");
        assert_eq!(kept(&begun), (Some(Own::Begun), "a4".into()));
        assert_eq!(kept(&begun.played()), (Some(Own::Begun), String::new()));
        assert_eq!(kept(&Came::default().made_into("a5")), (Some(Own::Played), "a5".into()));
        let read: Came = serde_json::from_value(serde_json::to_value(&begun).unwrap()).unwrap();
        assert_eq!(read, begun);
        assert!(!serde_json::to_string(&GameState::default()).unwrap().contains("came"));
    }

    /// Every way to make a version of the saves here.
    #[test]
    fn what_becomes_of_it_with_a_version_made_here() {
        let m = Manifest { id: "a2".into(), ..Manifest::default() };
        // Whether its number is what counts from then on, or nothing has to be known.
        let made = |g: GameState, no_base: bool, over_others: bool, brought: bool| {
            let came = once_made(&g, &m, no_base, over_others, brought);
            assert_eq!(open(&at("a2", Came::default()), came.clone(), "a2"), None);
            assert!(came.is_unknown() || came.kept() == ["a2"], "{came:?}");
            !came.is_unknown()
        };
        for own in [played(), Came::begun(), Came::unseen()] {
            let at_one = || at("a1", own.clone());
            assert!(made(at_one(), false, false, false));
            assert!(!made(at_one(), false, true, false) && !made(at_one(), false, false, true), "the user chose");
            assert!(!made(at_none(own.clone()), false, false, false), "the first of its line");
            assert!(made(at_none(own.clone()), true, false, false), "nobody can tell yet whether it is");
        }
        assert!(!made(at("a1", Came::default()), false, false, false), "nobody saw it being made");
        assert!(made(at_none(Came::default()), true, false, false));
    }

    #[test]
    fn nothing_is_left_to_choose_when_all_that_is_newest_is_what_is_here() {
        let left = |versions: &[&str], id: &str| {
            let g = at(id, played());
            open(&g, once_in_step(&g, &line(versions)), id).is_some()
        };
        assert!(!left(&["a1", "a2 on a1"], "a2") && !left(&["b1", "a2", "c1 on b1 like a2"], "a2"));
        assert!(left(&["b1", "a2"], "a2") && left(&["a1", "a2 on a1"], "a1"));
    }

    /// What is here has the contents of a newest version, and this device takes it for
    /// that one. Only where that is all there is has somebody chosen.
    #[test]
    fn what_becomes_of_it_with_a_version_that_looks_the_same() {
        let (one, two) = (line(&["a1", "b1 on a1"]), line(&["a1", "b1 on a1", "c1 on a1"]));
        let taken = |came: Came, own: Option<Own>, l: &LineView, keeps: bool| {
            let g = at("a1", came);
            let local = Local { content_hash: Some("b1".into()), own, ..Local::default() };
            open(&at("b1", Came::default()), once_taken_for(&g, &local, l, keeps), "b1")
        };
        let left = |here: &str| Came { left: Some(here.into()), ..played() };
        for keeps in [false, true] {
            assert_eq!(taken(left("b1"), Some(Own::Played), &one, keeps), None);
            assert_eq!(taken(Came::default(), None, &two, keeps), None, "it was never at another one");
            assert_eq!(taken(left("b1"), Some(Own::Played), &two, keeps), Some(Own::Played));
        }
        assert_eq!(taken(Came::default(), Some(Own::Unseen), &two, false), Some(Own::Unseen));
        // It had progress of its own, and has others now that nobody saw come.
        for keeps in [false, true] {
            assert_eq!(taken(played().made_into("a1"), None, &two, keeps), None);
        }
        // Steam may have brought these: no program saw a session leave them.
        for came in [left("x"), played(), Came::begun(), Came::unseen()] {
            assert_eq!(taken(came.clone(), came.own(), &two, true), None, "{came:?}");
        }
    }

    /// What a session left counts for a game that Steam keeps only while nothing else
    /// can have come in between.
    #[test]
    fn what_a_session_left_is_noted_as_it_ends() {
        let left = |came: Came, before: Option<&str>, here: &str, slept: bool| {
            left_by(&GameState { watched: Some(session(before, None)), ..at("a1", came) }, here, slept).left
        };
        assert_eq!(left(Came::default(), Some("a1"), "x", false).as_deref(), Some("x"));
        assert_eq!(left(Came::default(), Some("a1"), "x", true), None);
        assert_eq!(left(Came::default(), None, "x", false).as_deref(), Some("x"));
        assert_eq!(left(Came::default(), Some("x"), "x", false), None);
        assert_eq!(left(Came::default(), None, "a1", false), None, "they may have been here all along");
        // An empty session after it changes nothing about that. Playing on does.
        let before = Came { left: Some("x".into()), ..played() };
        assert_eq!(left(before.clone(), Some("x"), "x", false).as_deref(), Some("x"));
        assert_eq!(left(before.clone(), Some("x"), "x", true).as_deref(), Some("x"));
        assert_eq!(left(before.clone(), Some("x"), "y", true), None);
        assert_eq!(left(before.clone(), Some("z"), "z", false).as_deref(), Some("x"), "others came since, and not from the game");
        assert_eq!(before.made_into("a2").left.as_deref(), Some("x"));
    }

    /// A game leaves the library, or goes to another folder or line. Its saves are where
    /// they were, and so is what is known of them.
    #[test]
    fn what_is_known_before_a_device_forgets() {
        let read = |here: &str| Some(anyhow::Ok(here.to_string()));
        let forgets = |came: Came, watched: Option<Watched>, here: Option<anyhow::Result<String>>| {
            let g = GameState { watched, ..at("a1", came) };
            open(&at_none(Came::default()), once_forgotten(&g, here.as_ref()), "y")
        };
        assert_eq!(forgets(Came::default(), None, None), None);
        assert_eq!(forgets(Came::begun(), None, None), Some(Own::Begun));
        // Nobody noted what the last session left.
        let on = |before| Some(session(before, None));
        assert_eq!(forgets(Came::default(), on(Some("a1")), read("y")), Some(Own::Played));
        assert_eq!(forgets(Came::default(), on(None), read("y")), Some(Own::Played));
        assert_eq!(forgets(Came::default(), on(Some("a1")), read("a1")), None);
        assert_eq!(forgets(Came::default(), on(Some("a1")), Some(Err(anyhow::anyhow!("can't be read")))), Some(Own::Played));
        // It was noted: what this device was at, or others.
        let over = |after| Some(session(Some("y"), Some(after)));
        assert_eq!(forgets(Came::default(), over("a1"), None), None);
        assert_eq!(forgets(Came::default(), over("y"), None), Some(Own::Played), "no version has them");
        assert_eq!(forgets(Came::default(), over(snapshot::EMPTY_HASH), None), None);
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

    /// A game that Steam Cloud keeps goes by none of what nobody saw.
    #[test]
    fn one_of_several_that_nobody_saw_come_stays_a_question() {
        let l = line(&["a1", "b1 on a1", "c1 on a1"]);
        let steams = crate::config::GameEntry { store: Some(StoreLink::default()), ..Default::default() };
        let own =
            |game: &crate::config::GameEntry, st: &GameState, here: &str, l: &LineView| super::super::watched::local_in("d", game, &saves(here), st, l).own;
        let ours = crate::config::GameEntry::default();
        let at_a1 = at("a1", Came::default());
        assert_eq!(own(&ours, &at_a1, "b1", &l), Some(Own::Unseen));
        assert_eq!(own(&ours, &at("b1", Came::unseen()), "c1", &l), Some(Own::Unseen), "the other one was put here since");
        assert_eq!(own(&ours, &at("a1", played()), "b1", &l), Some(Own::Played), "somebody saw");
        assert_eq!(own(&ours, &at_a1, "b1", &line(&["a1", "b1 on a1"])), None, "there is only one");
        assert_eq!(own(&ours, &at_none(Came::default()), "b1", &l), None, "it was at none");
        assert_eq!((own(&ours, &at_a1, "x", &l), own(&steams, &at_a1, "b1", &l)), (None, None));
        // Also after a session that was noted without saying what it made.
        let noted = GameState { watched: Some(session(Some("a1"), Some("b1"))), ..at_a1 };
        assert_eq!((own(&ours, &noted, "b1", &l), own(&steams, &noted, "b1", &l)), (Some(Own::Unseen), None));
    }

    /// The version this device made of its own progress is that also once the line has
    /// let go of it.
    #[test]
    fn its_own_version_counts_when_the_line_has_let_go_of_it() {
        let l = line(&["a1", "b1 on a1"]);
        let is_open = |id: &str| {
            let g = at("a9", played().made_into(id));
            super::super::watched::local_in("a", &crate::config::GameEntry::default(), &saves("a9"), &g, &l).is_open()
        };
        assert_eq!((is_open("a9"), is_open("a8")), (false, true));
    }
}
