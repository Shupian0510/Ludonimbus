//! Another version of the game has newer progress than the saves here: the
//! user may go on from that, and is asked before the game starts.

use crate::pc::{which, write, Cloud, Kept, Launch, Pc, BOTH_CHANGED};
use ludonimbus_core::config::{self, GameEntry};
use ludonimbus_core::savelib;
use ludonimbus_core::snapshot::Trigger;
use ludonimbus_core::sync::{self, Ctx, Outcome, Resolution};
use std::collections::BTreeMap;

/// What tells that question apart.
const NEWER_THERE: &str = "has newer progress in";
const ANOTHER: &str = "fake-game-of-another-store";

fn asked(launch: &Launch) -> Vec<&str> {
    launch.shown.iter().map(|r| if r.title.contains(NEWER_THERE) { NEWER_THERE } else { which(r) }).collect()
}

/// The user plays another version on `pc`, which saves `text` and uploads it, and
/// `here` hears that the cloud has that version too.
fn plays_another_version(pc: &Pc, text: &str, here: &Pc) {
    pc.activate();
    let folder = pc.folder().join("another version");
    write(&folder.join("slot1.sav"), text);
    config::update(|c| {
        if c.game(ANOTHER).is_none() {
            let roots = BTreeMap::from([("data".to_string(), folder.to_string_lossy().into_owned())]);
            c.games.push(GameEntry {
                key: ANOTHER.into(),
                name: "Fake Game".into(),
                saves: vec!["{data}/**".into()],
                roots,
                auto_sync: true,
                ..GameEntry::default()
            });
        }
        Ok(())
    })
    .unwrap();
    let ctx = Ctx::load().unwrap();
    let out = sync::sync(&ctx, &ctx.game(ANOTHER).unwrap(), Resolution::Auto, Trigger::SyncNow).unwrap();
    assert!(matches!(out, Outcome::Uploaded { .. }), "{out:?}");
    here.activate();
    let ctx = Ctx::load().unwrap();
    savelib::refresh(&ctx.cfg, ctx.cloud().unwrap()).unwrap();
}

/// Choosing between two saves that went apart is enough for one start. The next one
/// offers what the other version has, once. What the user takes from there is what the
/// game starts with, and what is played was seen to go on from.
#[test]
fn asked_about_the_progress_of_another_version() {
    let cloud = Cloud::new();
    let (here, there) = (cloud.pc("here", Kept::ByUs), cloud.pc("there", Kept::ByUs));
    there.plays("newer, on the other one");
    here.save("changed here");
    plays_another_version(&there, "newer still, in another version", &here);
    let run = here.launch(&["cloud"], "played here");
    assert_eq!((run.started_with.as_deref(), asked(&run)), (Some("newer, on the other one"), vec![BOTH_CHANGED]));
    for (answer, there_now, starts_with, played) in
        [("keep", "and newer again", "played here", "played on"), ("take", "the newest", "the newest", "played on from there")]
    {
        plays_another_version(&there, there_now, &here);
        let run = here.launch(&[answer], played);
        assert_eq!((run.started_with.as_deref(), asked(&run)), (Some(starts_with), vec![NEWER_THERE]));
        assert_eq!((here.newest(), here.says_it_was_played(&cloud)), (vec!["here".to_string()], true));
        assert_eq!(asked(&here.launch(&[], played)), [""; 0]);
    }
}
