//! The launch wrapper as it is built, started as Steam starts a game, on
//! devices that share one cloud: what the user is asked before the game
//! starts, and what the wrapper saw of the session for a game whose saves
//! Steam Cloud keeps. What a sync makes of it, whatever starts it, is in
//! crates/core/tests/steam_cloud.rs.
#![cfg(unix)]

mod pc;

use pc::{Cloud, Kept, Launch};

/// What tells the texts apart that the user is shown.
const BOTH_CHANGED: &str = "Both this PC and the cloud have new changes to the saves of \"Fake Game\"";
const ONE_MORE: &str = "The cloud has one more version that wasn't shown then";

/// Whose version the user was asked about, and whether they were told that it
/// is one more.
fn asked(launch: &Launch) -> Vec<(&str, bool)> {
    let two = launch.shown.iter().filter_map(|r| r.compare.as_ref().map(|c| (r, c)));
    two.map(|(r, c)| {
        assert!(r.text.contains(BOTH_CHANGED), "{}: {}", r.title, r.text);
        (c.there.device.as_str(), r.text.contains(ONE_MORE))
    })
    .collect()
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
        let run = deck.launch(&["cancel"], "not played");
        assert_eq!((run.started_with, run.shown.len(), deck.saved().as_str()), (None, 1, "played twice"), "by hand: {by_hand}");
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

        if in_one_go {
            let run = deck.launch(&["cloud", "local"], "played on the deck");
            assert_eq!((run.started_with.as_deref(), run.before), (Some("the laptop's"), 2));
            assert_eq!(asked(&run), [("laptop", false), ("desk", true)]);
        } else {
            // The first choice is done all the same.
            let run = deck.launch(&["cloud", "cancel"], "not played");
            assert_eq!((run.started_with.as_deref(), asked(&run)), (None, vec![("laptop", false), ("desk", true)]));
            assert_eq!(deck.saved(), "the laptop's");
            let run = deck.launch(&["local"], "played on the deck");
            assert_eq!((run.started_with.as_deref(), asked(&run)), (Some("the laptop's"), vec![("desk", false)]));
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
    assert_eq!((run.started_with.as_deref(), run.before, asked(&run)), (Some("the deck's"), 1, vec![("desk", false)]));
    let run = deck.launch(&["cloud"], "played");
    assert_eq!((run.started_with.as_deref(), asked(&run)), (Some("the desk's"), vec![("desk", false)]));
}
