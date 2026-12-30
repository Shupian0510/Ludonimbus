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

use pc::{which, Cloud, Kept, Launch, BOTH_CHANGED, CANT_TELL, NOTHING_NEW, NO_SAVE};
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
}

/// The desk slept in the middle of the game, for all the wrapper can tell. Steam
/// may have brought other saves meanwhile for the game to go on with: the version
/// still says what the session began with, but not that these were played there.
#[test]
#[ignore = "stops the wrapper for 40 seconds"]
fn slept_where_steam_cloud_keeps_the_saves() {
    let cloud = Cloud::new();
    let (desk, deck) = (cloud.pc("desk", Kept::BySteam), cloud.pc("deck", Kept::ByUs));
    desk.sync();
    for (slept, text) in [(false, "played once"), (true, "played twice")] {
        if slept {
            desk.while_it_plays("kill -STOP $PPID; sleep 40; kill -CONT $PPID");
        }
        desk.launch(&[], text);
        assert_eq!(desk.says_it_was_played(&cloud), !slept);
        let run = deck.launch(&[], text);
        assert_eq!((run.started_with.as_deref(), asked(&run)), (Some(text), vec![]), "slept: {slept}");
    }
}

/// The desk and the laptop leave their saves to Steam, which takes them back and
/// forth, and the deck's are synced. Its user played there on their own once, and
/// chose the desk's over that. The laptop never heard of those: it hears of them as
/// its next game starts, before anything is played. So what is played goes on from
/// what the user chose, and they aren't asked again. Each answer would be one more
/// version that the next device doesn't know.
#[test]
fn chosen_once_where_steam_takes_the_saves_back_and_forth() {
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
        pc.while_it_plays("sleep 1");
        pc.launch(&[], text);
        let run = deck.launch(&[], text);
        assert_eq!((run.started_with.as_deref(), asked(&run)), (Some(text), vec![]));
        last = text;
    }
}

/// The user of the tv went back to the saves that the deck is at, while the deck
/// couldn't reach the cloud or was playing already: they are the newest again.
/// What is played on the deck takes their place where the wrapper saw it go on
/// from them, and the deck had heard of all that they were chosen over. Where it
/// hadn't, nobody can tell whether that was the deck's own progress, copied there.
/// Nor can anybody where they were gone when the game started, or were others. The
/// user is asked then, after the game and before the next.
#[test]
fn played_while_somebody_went_back_to_the_saves_from_before() {
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum As {
        TheyWere,
        OverOthers,
        Gone,
        Others,
    }
    for (here, reached) in
        [(As::TheyWere, true), (As::TheyWere, false), (As::OverOthers, true), (As::OverOthers, false), (As::Gone, false), (As::Others, false)]
    {
        let cloud = Cloud::new();
        let (deck, tv) = (cloud.pc("deck", Kept::ByUs), cloud.pc("tv", Kept::ByUs));
        deck.sync();
        if here == As::TheyWere {
            // The tv's user changed their mind once before, and the deck heard of both.
            tv.plays("played on the tv");
            deck.sync();
            tv.goes_back_to("the first");
            deck.sync();
        }
        let [folder, before, away] = ["", "before", "away"].map(|name| cloud.folder().with_extension(name));
        assert!(Command::new("cp").arg("-R").args([&folder, &before]).status().unwrap().success());
        if here == As::TheyWere {
            tv.goes_back_to_the_oldest("the first");
        } else {
            tv.plays("played on the tv");
            tv.goes_back_to("the first");
        }
        assert_eq!((tv.newest(), deck.is_at_the_newest()), (vec!["tv".to_string()], false));
        let starts_with = match here {
            As::TheyWere | As::OverOthers => "the first",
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
            assert!(run.shown[0].text.contains("nobody can tell"), "{}", run.shown[0].text);
            let run = deck.launch(&["cloud"], "played on");
            assert_eq!((run.started_with.as_deref(), asked(&run)), (Some("the first"), vec![("tv", CANT_TELL, false)]), "{here:?}");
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

/// The cloud can't be reached any more once the user chose the saves here:
/// the game starts with them, as it does whenever there is no cloud. Whether
/// the two were still the ones shown couldn't be told, so the user is asked
/// again at the next start.
#[test]
fn a_cloud_that_goes_away_while_the_user_chooses() {
    let cloud = Cloud::new();
    let (desk, deck) = (cloud.pc("desk", Kept::BySteam), cloud.pc("deck", Kept::ByUs));
    deck.save("the deck's");
    deck.uploads();
    desk.save("the desk's");
    desk.uploads();

    let (folder, away) = (cloud.folder(), cloud.folder().with_extension("away"));
    deck.while_they_choose(&format!("mv '{}' '{}'", folder.display(), away.display()));
    deck.while_it_plays(&format!("mv '{}' '{}'", away.display(), folder.display()));
    let run = deck.launch(&["local"], "played without the cloud");
    assert_eq!((run.started_with.as_deref(), run.before), (Some("the deck's"), 1));
    assert_eq!(asked(&run), [("desk", CANT_TELL, false)]);
    // Played on since, and the cloud has what this device never had.
    let run = deck.launch(&["cloud"], "played");
    assert_eq!((run.started_with.as_deref(), asked(&run)), (Some("the desk's"), vec![("desk", BOTH_CHANGED, false)]));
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
            let (folder, away) = (cloud.folder(), cloud.folder().with_extension("away"));
            fs::rename(&folder, &away).unwrap();
            deck.while_it_plays(&format!("mv '{}' '{}'", away.display(), folder.display()));
        }
        let run = deck.launch(&[], "played on the deck");
        assert_eq!((run.started_with.as_deref(), run.before, run.shown.len()), (Some("the first"), 0, 1));
        let told = &run.shown[0];
        let says = ["While you were playing, tv also uploaded", "the saves tv made before this launch", "nobody can tell"].map(|t| told.text.contains(t));
        assert_eq!(says, [meanwhile, knows && !meanwhile, !knows], "{}", told.text);
        assert_eq!(told.title, if knows { "Ludonimbus · Save conflict" } else { "Ludonimbus · The saves differ" });

        // The same two before the next start.
        let run = deck.launch(&["local"], "played on");
        assert_eq!(asked(&run), [("tv", if knows { BOTH_CHANGED } else { CANT_TELL }, false)]);
    }
}
