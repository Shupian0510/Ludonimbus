//! What tells whether Steam Cloud is still off for a game can't be read, and
//! that stays so. Ludonimbus does less by itself then, and says why; what the
//! user asks for is done all the same.

use super::*;
use ludonimbus_core::sync::Seen;

/// The plugin the game was taken over with.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Plugin {
    /// It still polls.
    There,
    /// It is gone since, with Steam, which wrote its files.
    Gone,
    Never,
}

/// A game Ludonimbus syncs, Steam Cloud being off for it, whose newest save
/// is another device's. Then files can't be read any more.
struct Case {
    game: &'static str,
    plugin: Plugin,
    /// Without it an older version took the game over, which noted nothing.
    noted: bool,
    unread: &'static [&'static str],
}

impl Case {
    fn all() -> Vec<Case> {
        // `sharedconfig.vdf`, `localconfig.vdf`, `appinfo.vdf` and what the
        // plugin said.
        let sets: [&[&str]; 9] = [
            &["switches"],
            &["settings"],
            &["games"],
            &["said"],
            &["switches", "settings"],
            &["switches", "games"],
            &["settings", "games"],
            &["settings", "said"],
            &["switches", "settings", "games", "said"],
        ];
        let mut all = Vec::new();
        for game in ["syncedHere", "notSyncedHere"] {
            for plugin in [Plugin::There, Plugin::Gone, Plugin::Never] {
                for noted in [true, false] {
                    all.extend(sets.map(|unread| Case { game, plugin, noted, unread }));
                }
            }
        }
        all
    }

    fn name(&self) -> String {
        format!("{}, plugin {:?}, noted {}, {:?} can't be read", self.game, self.plugin, self.noted, self.unread)
    }

    fn cant_read(&self, what: &str) -> bool {
        self.unread.contains(&what)
    }

    /// The rest still says that Steam Cloud is off.
    fn still_told(&self) -> bool {
        match self.plugin {
            // It says how it is now.
            Plugin::There => !self.cant_read("said"),
            Plugin::Gone => !self.cant_read("said") && !self.cant_read("switches"),
            // One that nothing which can be read ever said has Steam Cloud is
            // synced as one without it, as always.
            Plugin::Never if self.game == "notSyncedHere" && !self.noted && self.unread == ["switches", "games"] => true,
            Plugin::Never => !self.cant_read("switches"),
        }
    }

    fn stand<'a>(&'a self, root: &'a Path) -> (Stand<'a>, Vec<Unreadable>) {
        let mut s = Stand::installed(root, &Logged::default(), self.game, self.plugin != Plugin::Never);
        s.bring("sync");
        if !self.noted {
            s.without_a_note();
        }
        s.newer_elsewhere();
        if self.plugin == Plugin::Gone {
            s.plugin = false;
            s.report_of(&s.hands.now(), chrono::Utc::now() - chrono::Duration::hours(1));
            s.steam_writes();
        }
        s.said();
        let steam = &s.d.steam.root;
        let files = [
            ("switches", steam::sharedconfig_path(steam, ACCOUNT)),
            ("settings", steam::localconfig_path(steam, ACCOUNT)),
            ("games", appinfo(&s.d)),
            ("said", s.report()),
        ];
        let held = files.into_iter().filter(|(what, file)| self.cant_read(what) && file.exists()).map(|(_, file)| Unreadable::now(file)).collect();
        (s, held)
    }
}

impl Stand<'_> {
    /// What the user chose on the game's page, from what it showed.
    fn chosen(&self, choice: impl Fn(Option<Seen>) -> Resolution) -> Outcome {
        let ctx = self.d.ctx();
        let game = ctx.game(self.key()).unwrap();
        let shows = sync::check(&ctx, &game);
        let seen = Seen { cloud: shows.head.unwrap().id, local: shows.local_hash.unwrap() };
        sync::sync(&ctx, &game, choice(Some(seen)), Trigger::SyncNow).unwrap()
    }
}

/// Nothing is written into the saves by itself, what changes here is still
/// backed up, and every choice about the saves is carried out.
fn the_saves_are_the_users_to_choose(part: usize) {
    let (_one, tmp, _runner) = bench();
    let mut unsure = 0;
    for case in share(part, Case::all()) {
        let (s, _held) = case.stand(tmp.path());
        let name = case.name();
        let page = steamcloud::status(&s.d.cfg(), &s.entry()).unwrap();
        if case.still_told() {
            assert_eq!((page.shown.syncs, page.shown.unsure), (Syncs::Ludonimbus, None), "{name}");
            assert!(matches!(s.d.before_launch(s.key()), Ok(Outcome::Pulled { .. })), "{name}");
            assert_eq!(s.save(), ELSEWHERE, "{name}");
            continue;
        }
        unsure += 1;
        assert_eq!((page.shown.syncs, page.shown.unsure), (Syncs::UploadsOnly, Some(Unsure::CantRead)), "{name}");
        assert_eq!(s.listed().shown, page.shown, "{name}");
        let note = page.shown.note().unwrap();
        assert!(note.contains(&Unsure::CantRead.why()), "{name}: {note}");

        // By itself.
        assert_eq!(s.d.before_launch(s.key()).unwrap_err(), Recheck::CantTell(Unsure::CantRead), "{name}");
        for trigger in [Trigger::Passive, Trigger::SyncNow] {
            let synced = s.sync(trigger);
            assert!(matches!(synced, Outcome::Skipped { why: Skip::SteamCloudUnsure, .. }), "{name}, {trigger:?}: {synced:?}");
            assert_eq!(s.save(), "here", "{name}, {trigger:?}");
        }

        if case.unread.len() == 2 || case.game != "syncedHere" {
            continue;
        }
        // The user takes the cloud's, and takes that back.
        let chosen = s.chosen(Resolution::UseCloud);
        assert!(matches!(chosen, Outcome::Pulled { .. }), "{name}: {chosen:?}");
        assert_eq!(s.save(), ELSEWHERE, "{name}");
        sync::undo(&s.d.ctx(), &s.entry()).unwrap();
        assert_eq!(s.save(), "here", "{name}");

        // Played on here: backed up by itself, and as the user says.
        write(&s.save_file(), "played on here");
        uploaded(s.sync(Trigger::Passive));
        write(&s.save_file(), "and on");
        let ctx = s.d.ctx();
        let by_hand = uploaded(sync::backup_now(&ctx, &s.entry(), "mine").unwrap());
        write(&s.save_file(), "and on again");
        uploaded(sync::upload(&ctx, &s.entry()).unwrap());
        assert_eq!(s.save(), "and on again", "{name}");

        // Played on both: asked, and the user keeps the ones here.
        s.played_to("on the other device again");
        write(&s.save_file(), "kept here");
        let synced = s.sync(Trigger::Passive);
        assert!(matches!(synced, Outcome::Conflict { .. }), "{name}: {synced:?}");
        let kept = uploaded(s.chosen(Resolution::UseLocal));
        assert_eq!((s.save().as_str(), &s.versions().last().unwrap().id), ("kept here", &kept), "{name}");

        // An older version is made the newest.
        sync::restore(&ctx, &s.entry(), &by_hand).unwrap();
        assert_eq!(s.save(), "and on", "{name}");
        assert_eq!(steamcloud::state(&s.entry()), State::Managed, "{name}");
    }
    assert!(unsure > 5, "{unsure}");
}

in_parts!(the_saves_are_the_users_to_choose);

/// It isn't synced any more, or leaves the library, as the user says: that
/// Steam Cloud is off for its sake is told then, or it is turned on again.
fn it_can_always_be_let_go(part: usize) {
    let (_one, tmp, _runner) = bench();
    for case in share(part, Case::all().into_iter().filter(|c| c.unread.len() != 2 && !c.still_told())) {
        for to in ["backup", "none", "removed"] {
            let (s, _held) = case.stand(tmp.path());
            let name = format!("{}: {to}", case.name());
            let page = steamcloud::status(&s.d.cfg(), &s.entry()).unwrap();
            if to == "removed" {
                let (back, on) = (s.removed(), s.hands.now().app_enabled);
                assert!(ends(page.leaving).contains(&back), "{name}: {:?}, {back:?}", page.leaving);
                assert_eq!(on, back == CloudBack::On, "{name}");
                // What an older version left is only known by what can be read.
                assert!(!case.noted || on == (case.plugin == Plugin::There) && back != CloudBack::AsItWas, "{name}: {back:?}");
                assert!(s.d.cfg().game(s.key()).is_none(), "{name}");
                continue;
            }
            let first = if to == "backup" { page.first.backup } else { page.first.none };
            if first == Some(First::GiveBack) {
                match case.plugin {
                    Plugin::There => steamcloud::hand_back_through(&s.d.ctx(), s.key(), &*s.hands).unwrap(),
                    _ => steamcloud::hand_back(&s.d.ctx(), s.key()).unwrap(),
                };
            }
            s.auto_sync(to != "none");
            let (game, now) = (s.entry(), steamcloud::status(&s.d.cfg(), &s.entry()).unwrap().shown);
            assert_eq!((game.auto_sync, now.now), (to == "backup", if to == "backup" { Use::Backup } else { Use::None }), "{name}: {now:?}");
            assert_ne!(now.syncs, Syncs::Ludonimbus, "{name}");
        }
    }
}

in_parts!(it_can_always_be_let_go);
