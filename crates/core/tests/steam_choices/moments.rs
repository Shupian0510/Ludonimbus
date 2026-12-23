//! What tells who syncs a game changes, or can't be read for a moment, while
//! something goes by it.

use super::*;
use ludonimbus_core::moment;
use ludonimbus_core::standing::Comes;
use std::cell::RefCell;

fn json_of(entry: &GameEntry) -> Value {
    serde_json::to_value(entry).unwrap()
}

/// The background goes through the games as they were when it began. Until it
/// is a game's turn the user may have taken it over again: what was so of the
/// entry from before says nothing of the one there is now.
#[test]
fn a_game_taken_over_again_since_the_background_began_stays_that() {
    let (_one, tmp, _runner) = bench();
    for report in ["gone", "unreadable"] {
        let s = Stand::installed(tmp.path(), &Logged::default(), "syncedHere", true);
        s.bring("unsyncedOn");
        let (ctx, before) = (s.d.ctx(), s.entry());
        assert!(steamcloud::polls(&before));
        steamcloud::take_over_through(&s.d.ctx(), s.key(), true, &*s.hands).unwrap();
        s.said();
        // Steam runs on: its file is from before.
        s.d.steam.shared_written(Duration::from_secs(60));
        let taken = json_of(&s.entry());
        let held = match report {
            "gone" => {
                fs::remove_file(s.report()).unwrap();
                None
            }
            _ => Some(Unreadable::now(s.report())),
        };
        let polled = steamcloud::poll(&ctx, &before).unwrap();
        drop(held);
        assert!(matches!(polled, Polled::Nothing), "the report is {report}: {polled:?}");
        assert_eq!(json_of(&s.entry()), taken, "the report is {report}");

        // Saves that went two ways since are the user's to choose from.
        let _ = fs::remove_file(s.report());
        s.steam_writes();
        s.newer_elsewhere();
        write(&s.save_file(), "played on here");
        let synced = s.sync(Trigger::Passive);
        assert!(matches!(synced, Outcome::Conflict { .. }), "the report is {report}: {synced:?}");
        assert_eq!((s.removed(), s.hands.now().app_enabled), (CloudBack::On, true), "the report is {report}");
    }
}

/// Who asks may know the game from some time ago, as the launcher does. The
/// answer is about the entry there is now, and comes with it.
#[test]
fn the_answer_is_about_the_entry_there_is_now() {
    let (_one, tmp, _runner) = bench();
    let s = Stand::installed(tmp.path(), &Logged::default(), "syncedHere", true);
    s.bring("sync");
    let synced = s.entry();
    steamcloud::hand_back_through(&s.d.ctx(), s.key(), &*s.hands).unwrap();
    s.said();
    let found = steamcloud::recheck(&synced);
    assert_eq!((json_of(&found.game), found.ours()), (json_of(&s.entry()), false));

    let backed_up = s.entry();
    steamcloud::take_over_through(&s.d.ctx(), s.key(), false, &*s.hands).unwrap();
    s.said();
    let found = steamcloud::recheck(&backed_up);
    assert_eq!((json_of(&found.game), found.ours()), (json_of(&s.entry()), true));
}

/// Only a game that syncs by itself is synced before it starts, whether Steam
/// installed it or not.
#[test]
fn with_auto_sync_off_nothing_is_synced_before_a_start() {
    let (_one, tmp, _runner) = bench();
    let s = Stand::installed(tmp.path(), &Logged::default(), "syncedHere", true);
    s.bring("sync");
    let link = s.entry().store;
    for store in [link, None] {
        for auto_sync in [true, false] {
            let set = |g: &mut GameEntry| {
                (g.auto_sync, g.store) = (auto_sync, store.clone());
                Ok(())
            };
            games::update_game(s.key(), set).unwrap();
            assert_eq!(steamcloud::recheck(&s.entry()).syncs_first(), auto_sync, "{store:?}");
        }
    }
}

/// At its turn the settings can't be read, or Steam Cloud turns out to be on
/// again and that can't be written down. Nobody knows then who syncs the game,
/// or it is still set as Ludonimbus's: newer saves aren't written by
/// themselves, and what was played here doesn't go on top of them.
#[test]
fn settings_that_cant_be_read_or_changed_hold_newer_saves_back() {
    let (_one, tmp, _runner) = bench();
    for (at, stands, why) in [("sync", Recheck::CantTell(Unsure::CantRead), Skip::SteamCloudUnsure), ("syncOn", Recheck::On { noted: false }, Skip::SteamCloud)]
    {
        let s = Stand::installed(tmp.path(), &Logged::default(), "syncedHere", true);
        s.bring(at);
        s.newer_elsewhere();
        let entry = json_of(&s.entry());
        let (settings, lock) = (paths::config_file(), paths::config_file().with_file_name("config.lock"));
        // Until the cloud is asked something.
        let held = |does: &dyn Fn() -> Result<Outcome>| {
            let (settings, lock, unreadable) = (settings.clone(), lock.clone(), RefCell::new(None));
            let mut over = false;
            let each = move |file: &Path| {
                over |= !file.is_absolute();
                let now = if at == "sync" { sync::sync_running(KEY) } else { FileLock::is_held(&lock) || file == lock };
                let mut unreadable = unreadable.borrow_mut();
                match (now && !over, unreadable.is_some()) {
                    (true, false) => *unreadable = Some(Unreadable::now(settings.clone())),
                    (false, true) => *unreadable = None,
                    _ => {}
                }
            };
            moment::before_each(each, does)
        };
        let ctx = s.d.ctx();
        let game = s.entry();
        let sync = |trigger| held(&|| sync::sync(&ctx, &game, Resolution::Auto, trigger));

        let before = sync(Trigger::PreLaunch).unwrap_err();
        assert_eq!(NotOurs::of(&before).expect("done all the same").stands, stands, "{at}");
        let passive = sync(Trigger::Passive).unwrap();
        assert!(matches!(&passive, Outcome::Skipped { why: w, .. } if *w == why), "{at}: {passive:?}");
        assert_eq!(s.save(), "here", "{at}");

        write(&s.save_file(), "played on here");
        let played = sync(Trigger::AutoExit).unwrap();
        assert!(matches!(played, Outcome::Conflict { .. }), "{at}: {played:?}");
        assert_eq!((s.save(), json_of(&s.entry())), ("played on here".into(), entry), "{at}");
    }
}

/// Another program has a file open for a moment: it is looked at again before
/// anything is concluded from that.
#[test]
fn what_cant_be_read_for_a_moment_is_looked_at_again() {
    let (_one, tmp, _runner) = bench();
    // The switches while Steam Cloud is off, and Steam's list of games, which
    // alone tells that the game has it, once it is on again.
    for on in [false, true] {
        let s = Stand::installed(tmp.path(), &Logged::default(), "notSyncedHere", false);
        s.bring("sync");
        s.turn(on);
        let unread = match on {
            true => s.d.steam.root.join("appcache").join("appinfo.vdf"),
            false => steam::sharedconfig_path(&s.d.steam.root, ACCOUNT),
        };
        let mut held = Some(Unreadable::now(unread.clone()));
        let mut switches = 0;
        let shared = steam::sharedconfig_path(&s.d.steam.root, ACCOUNT);
        let each = move |file: &Path| {
            switches += usize::from(file == shared);
            if switches == 2 {
                held.take();
            }
        };
        let found = moment::before_each(each, || steamcloud::recheck(&s.entry()));
        assert_eq!((found.syncs_first(), found.on_again()), (!on, on), "{:?}", found.stands);
    }
}

/// A notification or a dialog comes after a sync or a look at the cloud: it
/// goes by how the game is set by then.
#[test]
fn what_is_told_goes_by_the_settings_there_are_then() {
    let (_one, tmp, _runner) = bench();
    let s = Stand::installed(tmp.path(), &Logged::default(), "syncedHere", false);
    s.bring("sync");
    let (cfg, game) = (s.d.cfg(), s.entry());
    let told = || (Standing::comes_now(&cfg, &game), Standing::syncs_first_now(&cfg, &game));
    assert_eq!(told(), (Comes::InBackground, true));
    steamcloud::hand_back(&s.d.ctx(), s.key()).unwrap();
    assert_eq!(told(), (Comes::ByHand, false));
    s.turn(true);
    assert_eq!(told(), (Comes::BySteam, false));
}

/// Once Steam itself says that Steam Cloud is on, nothing is noted of it being
/// off. By its files alone, that Steam said so once stays: it shows that the
/// game has Steam Cloud.
#[test]
fn what_is_noted_once_steam_cloud_is_on_again() {
    let (_one, tmp, _runner) = bench();
    for says in [true, false] {
        let mut s = Stand::installed(tmp.path(), &Logged::default(), "syncedHere", true);
        s.bring("sync");
        let noted = |s: &Stand| {
            let link = s.entry().store.unwrap();
            (link.mode, link.cloud_turned_off, link.cloud_turned_off_at.is_some())
        };
        assert_eq!(noted(&s), (StoreMode::Managed, true, true));
        s.plugin = says;
        s.said();
        if !says {
            fs::remove_file(s.report()).unwrap();
        }
        s.turn(true);
        assert!(steamcloud::recheck(&s.entry()).on_again());
        assert_eq!(noted(&s), (StoreMode::Backup, false, !says), "says {says}");
    }
}

/// Steam Cloud was turned off to take the game over, by Steam's files: that it
/// has Steam Cloud is known since, also while neither its room there nor its
/// switch can be read.
#[test]
fn a_game_taken_over_from_steam_cloud_isnt_said_to_have_none() {
    let (_one, tmp, _runner) = bench();
    for gone in [false, true] {
        let s = Stand::installed(tmp.path(), &Logged::default(), "notSyncedHere", false);
        s.bring("sync");
        let link = s.entry().store.unwrap();
        assert_eq!((link.cloud_turned_off, link.cloud_turned_off_at), (true, None));
        let appinfo = s.d.steam.root.join("appcache").join("appinfo.vdf");
        let _held = match gone {
            true => {
                fs::remove_file(appinfo).unwrap();
                None
            }
            false => Some(Unreadable::now(appinfo)),
        };
        let _switches = Unreadable::now(steam::sharedconfig_path(&s.d.steam.root, ACCOUNT));
        let now = steamcloud::status(&s.d.cfg(), &s.entry()).unwrap();
        assert_eq!((now.shown.syncs, now.leaving), (Syncs::UploadsOnly, Leaving::Look), "gone: {gone}");
        assert_eq!(s.removed(), CloudBack::Off, "gone: {gone}");
    }
}

/// What a plugin says of Steam can't be read for a moment: Steam's file from
/// before says that Steam Cloud is on, and a game an older version took over
/// has no note of it.
#[test]
fn what_a_plugin_says_cant_be_read_for_a_moment() {
    let (_one, tmp, _runner) = bench();
    let s = Stand::installed(tmp.path(), &Logged::default(), "syncedHere", true);
    s.bring("sync");
    s.without_a_note();
    s.d.steam.shared_written(Duration::from_secs(60));
    let as_it_was = json_of(&s.entry());
    s.newer_elsewhere();
    let held = Unreadable::now(s.report());
    assert!(!steamcloud::recheck(&s.entry()).syncs_first());
    let synced = s.sync(Trigger::Passive);
    assert!(matches!(synced, Outcome::Skipped { why: Skip::SteamCloudUnsure, .. }), "{synced:?}");
    assert_eq!((json_of(&s.entry()), s.save().as_str()), (as_it_was, "here"));
    drop(held);
    s.sync(Trigger::Passive);
    assert_eq!(s.save(), ELSEWHERE);
}

/// The launch options can't be read for a moment: that the game doesn't start
/// through the wrapper any more isn't known, and isn't said.
#[test]
fn launch_options_that_cant_be_read_arent_said_to_be_changed() {
    let (_one, tmp, runner) = bench();
    let s = Stand::installed(tmp.path(), &Logged::default(), "syncedHere", false);
    s.bring("backup");
    s.turn(false);
    steamcloud::take_over(&s.d.ctx(), s.key(), true).unwrap();
    assert_eq!(s.d.steam.launch_options(), Some(steam::wrapper_options(&runner, KEY, USER_OPTIONS)));
    let how = || {
        let (cfg, game) = (s.d.cfg(), s.entry());
        let comes = Standing::load(&cfg).comes(&game);
        (steamcloud::wrapper_word(&cfg, &game), comes)
    };
    let known = how();
    assert_eq!(known, ("ok", Comes::AtLaunch));
    let _held = Unreadable::now(steam::localconfig_path(&s.d.steam.root, ACCOUNT));
    assert_eq!(how(), known);
}

/// A version waited here for the cloud while another device went on. It goes up
/// by who syncs the game then, whoever did as it was made, also for a game an
/// older version of Ludonimbus took over: only with Steam Cloud on again it is
/// the newest one. Else, and while that can't be told, the user chooses.
#[test]
fn what_waited_for_the_cloud_goes_up_by_who_syncs_the_game_then() {
    let (_one, tmp, _runner) = bench();
    for noted in [true, false] {
        for then in [Syncs::Ludonimbus, Syncs::UploadsOnly, Syncs::SteamCloudAgain] {
            let name = format!("noted {noted}, then {then:?}");
            let store = Logged::default();
            let mut s = Stand::installed(tmp.path(), &store, "syncedHere", true);
            s.bring("sync");
            if !noted {
                s.without_a_note();
            }
            s.played_here();
            write(&s.save_file(), "played offline");
            store.fail(nth(1, |_| true), Failure::Away);
            let waits = s.sync(Trigger::AutoExit);
            assert!(matches!(waits, Outcome::Queued { .. }), "{name}: {waits:?}");
            s.played_elsewhere();
            match then {
                Syncs::SteamCloudAgain => s.turn(true),
                // The plugin is gone, and Steam's file is from before.
                Syncs::UploadsOnly => {
                    s.plugin = false;
                    s.said();
                    s.report_of(&s.hands.now(), chrono::Utc::now() - chrono::Duration::hours(1));
                    s.d.steam.shared_written(Duration::from_secs(2 * 3600));
                }
                _ => {}
            }
            assert_eq!(steamcloud::status(&s.d.cfg(), &s.entry()).unwrap().shown.syncs, then, "{name}");
            let synced = s.sync(Trigger::Passive);
            let on = then == Syncs::SteamCloudAgain;
            assert_eq!((matches!(synced, Outcome::Uploaded { .. }), matches!(synced, Outcome::Conflict { .. })), (on, !on), "{name}: {synced:?}");
            assert_eq!((s.save().as_str(), sync::pending_metas(s.key()).len()), ("played offline", 0), "{name}");
            let newest = s.versions().pop().unwrap();
            assert_eq!(newest.device_id == s.d.cfg().device.id, on, "{name}: {newest:?}");
        }
    }
}

/// Every other program waits while the settings are locked. Who syncs the game
/// is looked up once then, also when that can't be read any more, and the cloud
/// isn't asked anything.
#[test]
fn the_settings_are_locked_for_one_look() {
    let (_one, tmp, _runner) = bench();
    for unread in [false, true] {
        let s = Stand::installed(tmp.path(), &Logged::default(), "syncedHere", false);
        s.bring("syncOn");
        let (settings, lock) = (paths::config_file(), paths::config_file().with_file_name("config.lock"));
        let (options, switches) = (steam::localconfig_path(&s.d.steam.root, ACCOUNT), steam::sharedconfig_path(&s.d.steam.root, ACCOUNT));
        let mut once = [settings, options, switches.clone(), appinfo(&s.d), s.report()].map(|file| file.display().to_string());
        once.sort();
        let looks = Arc::new(Mutex::new(Vec::new()));
        let (seen, held) = (looks.clone(), RefCell::new(None));
        let before = move |file: &Path| {
            if FileLock::is_held(&lock) {
                seen.lock().unwrap().push(file.display().to_string());
            } else if unread && file == lock {
                *held.borrow_mut() = Some(Unreadable::now(switches.clone()));
            }
        };
        let found = moment::before_each(before, || steamcloud::recheck(&s.entry()));
        let then = if unread { Recheck::CantTell(Unsure::CantRead) } else { Recheck::On { noted: true } };
        assert_eq!(found.stands, then);
        let mut looks = looks.lock().unwrap().clone();
        looks.sort();
        assert_eq!(looks, once, "unread: {unread}");
    }
}
