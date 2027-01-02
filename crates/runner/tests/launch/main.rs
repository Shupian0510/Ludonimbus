//! The launch wrapper as it is built, started as Steam starts a game, on
//! devices that share one cloud: what the user is asked before the game
//! starts, and what the wrapper saw of the session for a game whose saves
//! Steam Cloud keeps. Where nothing was played on the device that asks:
//! `nothing_new`; newer progress in another version of the game:
//! `another_version`. What a sync makes of it, whatever starts it, is in
//! crates/core/tests/steam_cloud.rs.
#![cfg(unix)]

mod another_version;
mod nothing_new;
mod pc;

use pc::{which, Cloud, Kept, Launch, BEGUN_ANEW, BOTH_CHANGED, CANT_TELL, NOTHING_NEW, NO_SAVE};
use std::fs;
use std::process::Command;

const ONE_MORE: &str = "The cloud has one more version that wasn't shown then";

/// Whose version the user was asked about, how it is said to have come to
/// differ, and whether they were told that it is one more.
fn asked(launch: &Launch) -> Vec<(&str, &str, bool)> {
    let two = launch.shown.iter().filter_map(|r| r.compare.as_ref().map(|c| (r, c)));
    two.map(|(r, c)| (c.there.device.as_str(), which(r), r.text.contains(ONE_MORE))).collect()
}

/// Steam Cloud keeps the saves on the desk. What is played there through the
/// wrapper goes on from what the wrapper saw as the game started, also where
/// it is only backed up by hand afterwards: the deck, which Ludonimbus syncs,
/// goes on from there and nobody is asked. What Steam brings after the game
/// is nothing the game left: the user is asked.
#[test]
fn played_where_steam_cloud_keeps_the_saves() {
    for by_hand in [false, true] {
        let cloud = Cloud::new();
        let (desk, deck) = (cloud.pc("desk", Kept::BySteam), cloud.pc("deck", Kept::ByUs));
        desk.sync();
        let back_up = || {
            if by_hand {
                desk.uploads();
            }
        };
        if by_hand {
            desk.no_auto_sync();
        }
        let mut before = "the first";
        for text in ["played once", "played twice"] {
            let run = desk.launch(&[], text);
            assert_eq!((run.started_with.as_deref(), asked(&run)), (Some(before), vec![]));
            back_up();
            let run = deck.launch(&[], text);
            assert_eq!((run.started_with.as_deref(), asked(&run)), (Some(text), vec![]), "by hand: {by_hand}");
            before = text;
        }

        desk.launch(&[], "played a third time");
        desk.save("brought by Steam");
        desk.uploads();
        // The deck has the saves of the desk, and nothing was played on it.
        let run = deck.launch(&["cancel"], "not played");
        assert_eq!((run.started_with.as_deref(), asked(&run)), (None, vec![("desk", NOTHING_NEW, false)]), "by hand: {by_hand}");
        assert_eq!(deck.saved(), "played twice");
    }

    // The desk and the laptop leave their saves to Steam, which takes them back and
    // forth, and the deck's are synced. Its user played there on their own once, and
    // chose the desk's over that. The laptop never heard of those, but what it began with
    // is just what the one newest version has. So what is played goes on from what the
    // user chose, and they aren't asked again.
    let cloud = Cloud::new();
    let (desk, laptop) = (cloud.pc("desk", Kept::BySteam), cloud.pc("laptop", Kept::BySteam));
    let deck = cloud.pc("deck", Kept::ByUs);
    desk.sync();
    laptop.sync();
    deck.launch(&[], "played on the deck");
    desk.launch(&[], "played on the desk");
    let run = deck.launch(&["cloud"], "played on the desk");
    assert_eq!((run.started_with.as_deref(), asked(&run)), (Some("played on the desk"), vec![("desk", BOTH_CHANGED, false)]));

    let mut last = "played on the desk";
    for (pc, text) in [(&laptop, "then on the laptop"), (&desk, "on the desk again"), (&laptop, "and on the laptop again")] {
        pc.save(last);
        pc.launch(&[], text);
        let run = deck.launch(&[], text);
        assert_eq!((run.started_with.as_deref(), asked(&run)), (Some(text), vec![]));
        last = text;
    }
}

/// The user of the tv went back to the version that the deck is at, while the deck
/// couldn't reach the cloud or was playing already: its saves are the newest again.
/// What is played on the deck takes their place where the wrapper saw it go on from
/// them. The user is asked, after the game and before the next, where they went back
/// to another version with the same saves: nothing in the cloud leads from that one to
/// the deck's. So they are where the deck's were gone when the game started, or were
/// others.
#[test]
fn played_while_somebody_went_back_to_the_saves_from_before() {
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum As {
        TheyWere,
        OfAnother,
        Gone,
        Others,
    }
    for (here, reached) in [(As::TheyWere, true), (As::TheyWere, false), (As::OfAnother, true), (As::OfAnother, false), (As::Gone, false), (As::Others, false)]
    {
        let cloud = Cloud::new();
        let (deck, tv) = (cloud.pc("deck", Kept::ByUs), cloud.pc("tv", Kept::ByUs));
        deck.sync();
        if here == As::OfAnother {
            // The tv's user changed their mind once before, and the deck is at what came
            // of that.
            tv.plays("played on the tv");
            deck.sync();
            tv.goes_back_to("the first");
            deck.sync();
        }
        let [folder, before, away] = ["", "before", "away"].map(|name| cloud.folder().with_extension(name));
        assert!(Command::new("cp").arg("-R").args([&folder, &before]).status().unwrap().success());
        if here == As::OfAnother {
            tv.goes_back_to_the_oldest("the first");
        } else {
            tv.plays("played on the tv");
            tv.goes_back_to("the first");
        }
        assert_eq!((tv.newest(), deck.is_at_the_newest()), (vec!["tv".to_string()], false));
        let starts_with = match here {
            As::TheyWere | As::OfAnother => "the first",
            As::Gone => {
                deck.has_no_saves();
                NO_SAVE
            }
            As::Others => {
                deck.save("nobody saw this");
                "nobody saw this"
            }
        };

        // The deck hears of it only while its game runs.
        fs::rename(&folder, &away).unwrap();
        if reached {
            fs::rename(&before, &folder).unwrap();
        } else {
            deck.waits_a_second();
        }
        deck.while_it_plays(&format!("rm -rf '{0}'; mv '{1}' '{0}'", folder.display(), away.display()));
        let run = deck.launch(&[], "played on the deck");
        assert_eq!((run.started_with.as_deref(), run.before), (Some(starts_with), 0));
        assert!(deck.kept("played on the deck"));
        if here == As::TheyWere {
            assert_eq!((run.shown.len(), deck.newest()), (0, vec!["deck".to_string()]), "reached {reached}");
            let run = tv.launch(&[], "played on the tv again");
            assert_eq!((run.started_with.as_deref(), asked(&run)), (Some("played on the deck"), vec![]));
        } else {
            assert_eq!((run.shown.len(), deck.newest()), (1, vec!["tv".to_string()]), "{here:?}");
            // Where there were none as the game started, the wrapper saw that.
            let (after, before) = if here == As::Gone { ("different progress", BEGUN_ANEW) } else { ("nobody can tell", CANT_TELL) };
            assert!(run.shown[0].text.contains(after), "{}", run.shown[0].text);
            let run = deck.launch(&["cloud"], "played on");
            assert_eq!((run.started_with.as_deref(), asked(&run)), (Some("the first"), vec![("tv", before, false)]), "{here:?}");
        }
    }
}

/// The desk and the laptop only back up, and their saves went on from nothing
/// that anyone saw: the cloud has two versions the deck hasn't been asked
/// about. The game starts once it was asked about both, or not at all, and
/// what is played then is the newest for everybody.
#[test]
fn asked_about_every_newest_version_before_the_game_starts() {
    for in_one_go in [true, false] {
        let cloud = Cloud::new();
        let (desk, laptop) = (cloud.pc("desk", Kept::BySteam), cloud.pc("laptop", Kept::BySteam));
        let (deck, tv) = (cloud.pc("deck", Kept::ByUs), cloud.pc("tv", Kept::ByUs));
        deck.save("the deck's");
        deck.uploads();
        tv.save("the deck's");
        tv.sync();
        desk.save("the desk's");
        desk.uploads();
        laptop.save("the laptop's");
        laptop.uploads();
        // With the laptop's here nothing is the deck's own any more.
        let both = [("laptop", CANT_TELL, false), ("desk", NOTHING_NEW, true)];

        if in_one_go {
            let run = deck.launch(&["cloud", "local"], "played on the deck");
            assert_eq!((run.started_with.as_deref(), run.before), (Some("the laptop's"), 2));
            assert_eq!(asked(&run), both);
        } else {
            // The first choice is done all the same.
            let run = deck.launch(&["cloud", "cancel"], "not played");
            assert_eq!((run.started_with.as_deref(), asked(&run)), (None, both.to_vec()));
            assert_eq!(deck.saved(), "the laptop's");
            let run = deck.launch(&["local"], "played on the deck");
            assert_eq!((run.started_with.as_deref(), asked(&run)), (Some("the laptop's"), vec![("desk", NOTHING_NEW, false)]));
        }

        let run = tv.launch(&[], "played on the tv");
        assert_eq!((run.started_with.as_deref(), asked(&run)), (Some("played on the deck"), vec![]));
        let run = deck.launch(&[], "played on the deck again");
        assert_eq!((run.started_with.as_deref(), asked(&run)), (Some("played on the tv"), vec![]));
    }
}

/// That the cloud has saves which went another way is found only after the game.
/// The user hears whether the other device uploaded them while they played, or
/// had saved them before: the cloud couldn't be reached as the game started.
/// Where this device forgot what it had in common with that one, they hear that
/// nobody can tell.
#[test]
fn says_when_the_other_saves_were_made() {
    for (meanwhile, knows) in [(true, true), (false, true), (false, false)] {
        let cloud = Cloud::new();
        let (deck, tv) = (cloud.pc("deck", Kept::ByUs), cloud.pc("tv", Kept::ByUs));
        if !knows {
            deck.forgets();
            deck.waits_a_second();
        }
        if meanwhile {
            deck.while_it_plays_so_does(&tv, "played on the tv");
        } else {
            tv.plays("played on the tv");
            deck.while_it_plays(&cloud.goes_away());
        }
        let run = deck.launch(&[], "played on the deck");
        assert_eq!((run.started_with.as_deref(), run.before, run.shown.len()), (Some("the first"), 0, 1));
        let told = &run.shown[0];
        let says = ["While you were playing, tv also uploaded", "the ones tv made before this launch", "nobody can tell"].map(|t| told.text.contains(t));
        assert_eq!(says, [meanwhile, knows && !meanwhile, !knows], "{}", told.text);
        assert_eq!(told.title, if knows { "Ludonimbus · Save conflict" } else { "Ludonimbus · The saves differ" });

        // The same two before the next start.
        let run = deck.launch(&["local"], "played on");
        assert_eq!(asked(&run), [("tv", if knows { BOTH_CHANGED } else { CANT_TELL }, false)]);
    }

    // The tv has the saves that the desk went on from. Both answers can be done there,
    // and neither says that something new was played on it.
    for (answer, starts_with) in [("cloud", "the laptop's"), ("local", "the first")] {
        let cloud = Cloud::new();
        let (desk, laptop, tv) = (cloud.pc("desk", Kept::ByUs), cloud.pc("laptop", Kept::BySteam), cloud.pc("tv", Kept::ByUs));
        desk.sync();
        tv.sync();
        desk.plays("the desk's");
        laptop.save("the laptop's");
        laptop.uploads();

        let run = tv.launch(&[answer, "local"], "played on the tv");
        assert_eq!((run.started_with.as_deref(), run.told()), (Some(starts_with), vec![(NOTHING_NEW, "laptop"), (NOTHING_NEW, "desk")]));
        for asked in &run.shown {
            assert_eq!(asked.title, "Ludonimbus · Different saves in the cloud");
            let two = asked.compare.as_ref().unwrap();
            assert!(two.here.is_some() && two.conflict && two.by_place, "{two:?}");
            let answers: Vec<_> = asked.buttons.iter().map(|b| b.label.as_str()).collect();
            assert_eq!(answers, ["Use cloud saves", "Use this PC's saves", "Don't start"]);
        }
        assert_eq!(tv.newest(), ["tv"]);
    }
}
