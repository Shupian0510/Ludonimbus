//! The cloud's newest versions went apart, and nobody played on the device that
//! starts the game: it has no saves at all, or older ones. The user is asked all
//! the same, and hears just that.

use crate::pc::{Cloud, Kept, Pc, BEGUN_ANEW, CANT_TELL, FAILED, NONE_HERE, NOTHING_NEW, NO_SAVE};
use ludonimbus_core::prompt::Request;

/// The user hears that there are none here, and no answer promises what it
/// can't do.
fn is_about_none_here(asked: &Request) {
    let answers = asked.buttons.iter().flat_map(|b| [&b.label, &b.detail]);
    let all: Vec<_> = answers.chain([&asked.title, &asked.text]).collect();
    for wrong in ["new changes", "conflict", "Use this PC's saves", "kept first", "undo"] {
        assert!(!all.iter().any(|text| text.contains(wrong)), "{wrong}: {asked:?}");
    }
    assert!(asked.text.contains("This PC: no saves") && asked.text.contains("you are asked about the others"), "{}", asked.text);
    let two = asked.compare.as_ref().unwrap();
    assert!(two.here.is_none() && !two.there.newer && !two.conflict && two.by_place, "{two:?}");
    let answers: Vec<_> = asked.buttons.iter().map(|b| (b.id.as_str(), b.label.as_str())).collect();
    assert_eq!(answers, [("cloud", "Use cloud saves"), ("local", "Play without saves"), ("cancel", "Don't start")]);
}

/// The desk is synced and the laptop, whose clock is an hour ahead, only backed
/// up. Each has saves of its own, and nobody chose yet: the cloud has two newest
/// versions.
struct Apart {
    cloud: Cloud,
    desk: Pc,
    /// Synced too, and there are no saves on it.
    deck: Pc,
}

impl Apart {
    fn new() -> Apart {
        let cloud = Cloud::new();
        let (desk, laptop, deck) = (cloud.pc("desk", Kept::ByUs), cloud.pc("laptop", Kept::BySteam), cloud.pc("deck", Kept::ByUs));
        deck.has_no_saves();
        desk.save("the desk's");
        desk.uploads();
        laptop.save("the laptop's");
        laptop.uploads();
        laptop.clock_is_ahead(&cloud);
        assert_eq!(desk.newest(), ["desk", "laptop"]);
        Apart { cloud, desk, deck }
    }

    /// A device without saves, the version it is asked about first, with what is
    /// in it, and what comes next once that is here. The desk `lost` its own:
    /// those are offered first, and are progress of this PC again then. How that
    /// and the laptop's came to differ is in no version.
    fn without_saves(&self, lost: bool) -> (&Pc, &str, &str, (&str, &str)) {
        match lost {
            true => {
                self.desk.has_no_saves();
                (&self.desk, "desk", "the desk's", (CANT_TELL, "laptop"))
            }
            false => (&self.deck, "laptop", "the laptop's", (NOTHING_NEW, "desk")),
        }
    }
}

/// The user leaves them in the cloud, and the game begins anew. What it saves
/// replaces neither: the user hears that before this launch there was another
/// one, and is asked which to use at the next, with what they chose. So it is
/// when that looks just like what the desk had once: many a game saves the same
/// each time it is begun.
#[test]
fn starts_without_saves() {
    // The desk begins with just what it had once.
    for (lost, saves_anew) in [(false, "played anew"), (true, "the first")] {
        // They look at the game only, and it saves nothing. So nothing of this PC is in
        // the cloud, and the user doesn't hear that it is. The next launch asks what this
        // one did. They take the version offered, are asked about the other one, and
        // then the game starts.
        let apart = Apart::new();
        let (here, first, saves, then) = apart.without_saves(lost);
        here.while_it_plays("exit 0");
        let run = here.launch(&["local"], "not saved");
        assert_eq!((run.started_with.as_deref(), run.before, run.told()), (Some(NO_SAVE), 1, vec![(NONE_HERE, first), (NOTHING_NEW, "")]));
        assert!(!run.shown[1].text.contains("kept"), "{}", run.shown[1].text);
        assert_eq!(here.newest(), ["desk", "laptop"]);

        let run = here.launch(&["cloud", "local"], "played on");
        is_about_none_here(&run.shown[0]);
        assert_eq!((run.started_with.as_deref(), run.told()), (Some(saves), vec![(NONE_HERE, first), then]));
        assert_eq!((here.newest(), here.kept("played on")), (vec![if lost { "desk" } else { "deck" }.to_string()], true));
        drop(apart); // two clouds at a time wait for each other

        let apart = Apart::new();
        let (here, first, saves, then) = apart.without_saves(lost);
        let after = format!("The saves of \"Fake Game\" here and the ones {first} made before this launch are different progress. Both are kept in the cloud.");
        let run = here.launch(&["local"], saves_anew);
        is_about_none_here(&run.shown[0]);
        assert_eq!((run.started_with.as_deref(), run.before, run.shown.len()), (Some(NO_SAVE), 1, 2));
        assert!(run.shown[1].text.contains(&after), "{}", run.shown[1].text);
        assert_eq!((here.newest(), here.saved()), (vec!["desk".into(), "laptop".into()], saves_anew.into()));

        // Without the cloud nobody asks before the game, which saves nothing now.
        here.while_it_plays(&format!("{}; exit 0", apart.cloud.goes_away()));
        let run = here.launch(&[], "not saved");
        assert_eq!((run.started_with.as_deref(), run.before, run.shown.len()), (Some(saves_anew), 0, 1));
        assert!(run.shown[0].text.contains(&after), "{}", run.shown[0].text);

        let run = here.launch(&["cloud", "local"], "played on");
        assert_eq!((run.started_with.as_deref(), run.told()), (Some(saves), vec![(BEGUN_ANEW, first), then]));
        assert_eq!(run.shown[0].title, "Ludonimbus · The saves differ");
        assert!(here.has_version_with(saves_anew));
    }

    // That the game begins anew can't be written down, and what it saves would go on top
    // of the cloud's: they hear that, and it doesn't start.
    let apart = Apart::new();
    apart.deck.while_they_choose(r#"mv "$HERE/data/state.json" "$HERE/aside" && mkdir "$HERE/data/state.json""#);
    let run = apart.deck.launch(&["local"], "not played");
    assert_eq!((run.started_with.as_deref(), run.told()), (None, vec![(NONE_HERE, "laptop"), (FAILED, "")]));
}
