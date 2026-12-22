//! What is said of a game's saves, held against what becomes of them: each
//! row of the table in the library, however Steam starts the game (`comes`
//! there), and with online auto-sync on for its save line or off. Another
//! device uploads a newer save while the game is closed here, and again while
//! it is open, where it may save as well before it is quit. The background
//! looks at it, and the game is started through Steam, as the launch wrapper
//! goes about it. Every sentence said on the way promises something
//! ([`promised`]), and just that has to happen; one that this test doesn't
//! know fails it.
//!
//! The launch wrapper itself, as a program, is in crates/runner/tests.

use super::*;
use ludonimbus_core::i18n;
use ludonimbus_core::localapi::Busy;
use ludonimbus_core::news::{self, Round, Told};
use ludonimbus_core::notices::{self, Facts, Watch};
use ludonimbus_core::standing::{Comes, Standing};
use ludonimbus_core::sync::auto::{self, Doorbell};
use std::cell::RefCell;
use std::collections::HashSet;

/// How Steam starts the game, by its launch options.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Starts {
    /// Through the launch wrapper.
    Wrapped,
    /// Past it, though it is meant to: they were changed since.
    Past,
    /// Past it: the game was taken over to be synced in the background.
    Unwrapped,
}

/// Whether the game saves here too while it is open and another device's
/// newer save waits. Most do when they are quit.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Saves {
    No,
    /// After the user was told of the other.
    Afterwards,
    /// The user is told that both are new.
    Before,
}

/// What a sentence promises of another device's newer save, or of the
/// choice between that and the one here.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Promise {
    /// It comes as the game is started through Steam.
    AtLaunch,
    /// It comes while the game is closed.
    InBackground,
    /// It doesn't come by itself: the user takes it, or chooses, in
    /// Ludonimbus.
    ByHand,
    /// The next start asks which to use.
    Asks,
    /// It doesn't come before this start, and the saves here are uploaded.
    BackedUp,
    /// The same from now on, as Steam Cloud syncs the game.
    Steams,
}

/// What tells the sentences apart, in both languages.
const PROMISES: [(&str, &str, Promise); 10] = [
    ("先退出游戏，再从 Steam 启动，就会取回", "Quit the game and start it from Steam again to get it", Promise::AtLaunch),
    ("过几分钟会在后台取回", "give it a few minutes to come in the background", Promise::InBackground),
    ("先退出游戏，在 Ludonimbus 里选用那一份", "Quit the game, choose that version in Ludonimbus", Promise::ByHand),
    ("退出游戏后，在 Ludonimbus 里选用哪一份", "After you quit, choose which to use in Ludonimbus", Promise::ByHand),
    ("在 Ludonimbus 里选择使用哪一份", "Choose which one to use in Ludonimbus", Promise::ByHand),
    ("没有自动写入。在 Ludonimbus 里选用哪一份", "Nothing was written by itself. Choose which to use in Ludonimbus", Promise::ByHand),
    ("两份都在。在 Ludonimbus 里选用哪一份", "both are kept. Choose which to use in Ludonimbus", Promise::ByHand),
    ("下次启动时会让你选择使用哪一份", "You'll be asked which one to use the next time you start the game", Promise::Asks),
    ("这次只备份存档，不从云端拉取", "This time its saves are only backed up and nothing is pulled from the cloud", Promise::BackedUp),
    ("Steam 云存档又打开了", "Steam Cloud is on again", Promise::Steams),
];

fn promised(text: &str) -> Promise {
    let known: Vec<Promise> = PROMISES.iter().filter(|(zh, en, _)| text.contains(zh) || text.contains(en)).map(|p| p.2).collect();
    match known[..] {
        [one] => one,
        _ => panic!("what does this promise? Add it to PROMISES, and see that it happens: {text}"),
    }
}

/// What `say` promises, the same in both languages. What is told once is
/// told anew in the second. The language is chosen in the settings: whatever
/// reads them applies the one that is.
fn says(say: impl Fn() -> Option<String>) -> Option<Promise> {
    let choose = |lang: &str| {
        let chosen = |c: &mut AppConfig| Ok(std::mem::replace(&mut c.language, lang.into()));
        let was = config::update(chosen).unwrap();
        i18n::set(lang);
        was
    };
    let was = config::load().unwrap().language;
    let told = paths::data_dir().join("notified.json");
    let before = fs::read(&told).ok();
    let [zh, en] = ["zh-CN", "en"].map(|lang| {
        match &before {
            Some(b) => fs::write(&told, b).unwrap(),
            None => drop(fs::remove_file(&told)),
        }
        choose(lang);
        let promise = say().map(|text| promised(&text));
        assert_eq!(i18n::current().code(), lang);
        promise
    });
    choose(&was);
    assert_eq!(zh, en);
    en
}

/// What the user is to be told of a newer save while the game is open here.
fn to_tell(comes: Comes) -> Option<Promise> {
    match comes {
        Comes::AtLaunch => Some(Promise::AtLaunch),
        Comes::InBackground => Some(Promise::InBackground),
        Comes::ByHand => Some(Promise::ByHand),
        Comes::BySteam => None,
        Comes::Paused => panic!("syncing isn't paused here"),
    }
}

/// What the agent says in Game Mode of a choice that waits since.
fn agent_says(cfg: &AppConfig) -> Option<String> {
    let nobody = HashSet::new();
    let facts = Facts { up: &nobody, wrapper: &|_| false, waits: &|_| false, syncing: &|_| false, network: &|| true };
    let mut before = Watch::new(&state::State::default(), [], Instant::now());
    before.look(cfg, &state::load(), Instant::now(), &facts).pop().map(|(_, _, text)| text)
}

impl Stand<'_> {
    /// Its launch options as `how` has them, in Steam and in Ludonimbus.
    fn starts(&self, how: Starts) {
        let options = match how {
            Starts::Wrapped => steam::wrapper_options(&paths::runner_exe(), self.key(), USER_OPTIONS),
            Starts::Past | Starts::Unwrapped => USER_OPTIONS.to_string(),
        };
        self.d.activate();
        steam::set_launch_options(&self.d.steam.root, ACCOUNT, self.appid(), Some(&options)).unwrap();
        self.hands.now.lock().unwrap().launch_options = Some(options);
        self.said();
        games::update_game(self.key(), |g| {
            g.store.as_mut().unwrap().wrapper = how != Starts::Unwrapped;
            Ok(())
        })
        .unwrap();
    }

    /// Online auto-sync is on for its save line, whichever device turned it on.
    fn takes_online(&self) {
        self.d.activate();
        state::update_game(self.key(), |g| g.auto = true).unwrap();
        assert!(auto::on(&self.entry()));
    }

    /// One look of the background at the other devices' news, with the game
    /// open here or closed for a while: what it tells of it.
    fn news(&self, bell: &Mutex<Doorbell>, open: bool) -> Option<Promise> {
        let key = || [self.key().to_string()].into();
        let round = Round {
            up: if open { key() } else { Default::default() },
            quiet: if open { Default::default() } else { key() },
            regular: true,
            ..Default::default()
        };
        let (busy, told) = (Busy::default(), RefCell::new(None));
        news::round(&self.d.ctx(), bell, &round, &|k| busy.begin(k), &|t| match t {
            Told::Checked { game, report, up, comes } => {
                assert_eq!(up, open);
                *told.borrow_mut() = match up {
                    true => says(|| notices::newer_elsewhere(report, comes).map(|(_, text)| text)).or_else(|| panic!("nothing to say of {report:?}")),
                    // The app notifies, and the window counts it.
                    false => notices::waits_for_you(game, report, || comes).map(|_| Promise::ByHand),
                };
            }
            Told::Synced(game, result) => assert!(auto::on(game), "synced without online auto-sync: {result:?}"),
            Told::Choices => panic!("the cards weren't read"),
        });
        told.into_inner()
    }

    /// The user takes the cloud's save in Ludonimbus, or chooses it there.
    fn takes_the_clouds(&self) {
        let ctx = self.d.ctx();
        sync::sync(&ctx, &ctx.game(self.key()).unwrap(), Resolution::UseCloud(None), Trigger::SyncNow).unwrap();
    }

    /// The game is started through Steam, up to where it runs: what the user
    /// is told first, and whether they are asked which saves to use.
    fn launch(&self) -> (Option<Promise>, bool) {
        let ctx = self.d.ctx();
        let game = ctx.game(self.key()).unwrap();
        // Each language is told of what there is, which the first look changes.
        let found = steamcloud::recheck(&game);
        let news = found.news().map(|(title, text)| promised(&format!("{title}: {text}")));
        let asks = found.syncs_first() && matches!(self.d.before_launch(self.key()).unwrap(), Outcome::Conflict { .. });
        (news, asks)
    }
}

/// Each row in the library, with every way Steam may start the game, and
/// online auto-sync on or off for one that is backed up or synced.
fn what_is_said_of_a_games_saves_happens(part: usize) {
    let (_one, tmp, _runner) = bench();
    let table: Value = serde_json::from_str(include_str!("../fixtures/steam_choices.json")).unwrap();
    let mut wrong = Vec::new();
    for row in share(part, rows().into_iter().filter(|r| r.text("adds").is_none())) {
        // One that isn't Ludonimbus's to sync does nothing by its launch options.
        let managed = row.what["status"]["mode"] == "managed";
        let kept = row.what["status"]["shown"]["now"] == "sync" || row.what["status"]["shown"]["now"] == "backup";
        for how in [Starts::Wrapped, Starts::Past, Starts::Unwrapped].into_iter().take(if managed { 3 } else { 1 }) {
            for online in [false, true].into_iter().take(if kept { 2 } else { 1 }) {
                let s = Stand::new(tmp.path(), &row);
                s.starts(how);
                if online {
                    s.takes_online();
                }
                let with = if online { ", online auto-sync" } else { "" };
                wrong.extend(misled(&s, &row, how, &table["comes"]).into_iter().map(|w| format!("{}, {how:?}{with}: {w}", row.name())));
            }
        }
    }
    none_wrong(wrong);
}

in_parts!(what_is_said_of_a_games_saves_happens);

/// While syncing is paused on this device nothing that Ludonimbus does brings
/// the newer save here, and nothing is said of it. Afterwards it comes as it
/// did before. What Steam Cloud does, and what waits for the user, stays so.
fn paused_nothing_comes_and_nothing_is_said(part: usize) {
    let (_one, tmp, _runner) = bench();
    let mut wrong = Vec::new();
    let of = |r: &Row| r.text("adds").is_none() && (r.what["status"]["mode"] == "managed" || r.what["status"]["mode"] == "backup");
    let ways = |r: Row| [Starts::Wrapped, Starts::Past, Starts::Unwrapped].map(|how| (r.clone(), how));
    for (row, how) in share(part, rows().into_iter().filter(of).flat_map(ways)) {
        let s = Stand::new(tmp.path(), &row);
        s.starts(how);
        s.newer_elsewhere();
        let (cfg, game) = (s.d.cfg(), s.entry());
        let comes = || Standing::load(&cfg).comes(&game);
        // While it runs: that its saves go up once it is closed.
        let goes_up = || ["自动上传", "are uploaded"].iter().any(|says| notices::still_running(&game).contains(says));
        let before = (comes(), goes_up());
        pause::pause().unwrap();
        let paused = (comes(), goes_up());
        let again = Standing::load(&cfg).shown(&game).unwrap().syncs == Syncs::SteamCloudAgain;
        let (news, asks) = s.launch();
        let save = s.save();
        pause::resume().unwrap();
        let stopped = if matches!(before.0, Comes::AtLaunch | Comes::InBackground) { Comes::Paused } else { before.0 };
        // Steam Cloud found on again changes who syncs the game, paused or not.
        let really = ((stopped, false), again.then_some(Promise::Steams), false, "here".to_string(), (before.0, true));
        let said = (paused, news, asks, save, (comes(), goes_up()));
        if said != really {
            wrong.push(format!("{}, {how:?}: {said:?}, and it is {really:?}", row.name()));
        }
    }
    none_wrong(wrong);
}

in_parts!(paused_nothing_comes_and_nothing_is_said);

/// A sync asked for in Steam's panels says of no version that it is the one to
/// use: it takes another device's newer save only of a game Ludonimbus syncs.
/// The panels offer it by that: by `store` and the note on who syncs the game
/// (`syncNote`), as app/test_steam_cloud_back.mjs checks.
fn a_sync_asked_for_takes_what_is_newer(part: usize) {
    let (_one, tmp, _runner) = bench();
    let mut wrong = Vec::new();
    for row in share(part, rows().into_iter().filter(|r| r.text("adds").is_none())) {
        let s = Stand::new(tmp.path(), &row);
        let game = s.entry();
        if !game.auto_sync {
            continue;
        }
        s.newer_elsewhere();
        let note = Standing::load(&s.d.cfg()).shown(&game).unwrap().note();
        let offered = game.store.as_ref().unwrap().mode == StoreMode::Managed && note.is_none();
        let outcome = s.sync(Trigger::SyncNow);
        if (s.save() == ELSEWHERE) != offered {
            wrong.push(format!("{}: {note:?}, and it did {outcome:?}", row.name()));
        }
    }
    none_wrong(wrong);
}

in_parts!(a_sync_asked_for_takes_what_is_newer);

/// Where what is said of the game isn't what happens, or nothing is said and
/// the user would have to know.
fn misled(s: &Stand, row: &Row, how: Starts, table: &Value) -> Vec<String> {
    let mut wrong = Vec::new();
    let mut is = |what: &str, says: &dyn std::fmt::Debug, really: &dyn std::fmt::Debug| {
        let (says, really) = (format!("{says:?}"), format!("{really:?}"));
        if says != really {
            wrong.push(format!("{what}: {says}, and it is {really}"));
        }
    };
    let (synced, online) = (s.entry().auto_sync, auto::on(&s.entry()));
    let [while_open, once_closed] = [(); 2].map(|()| Mutex::new(Doorbell::default()));
    s.played_here();
    s.not_found_out(|| {
        for bell in [&while_open, &once_closed] {
            s.news(bell, false);
        }
    });
    let other = s.played_elsewhere();

    let cfg = s.d.cfg();
    let game = s.entry();
    let mut standing = Standing::load(&cfg);
    let (comes, syncs) = (standing.comes(&game), standing.shown(&game).unwrap().syncs);
    let by = serde_json::to_value(syncs).unwrap();
    is("who syncs it, by the table", &by, &row.what["status"]["shown"]["syncs"]);
    let by = &table[by.as_str().unwrap()];
    // Past the wrapper, online auto-sync takes them as for one that is meant to start so.
    let start = if online && how == Starts::Past { Starts::Unwrapped } else { how };
    let by = [&by[format!("{start:?}").to_lowercase()], by, &table["others"]].into_iter().find_map(Value::as_str).unwrap();
    is("how it comes, by the table", &by, &serde_json::to_value(comes).unwrap().as_str().unwrap());

    // While the game is open here: only told.
    let told = s.news(&while_open, true);
    is("told while it is open", &told, &to_tell(comes).filter(|_| synced));
    is("written while it is open", &s.save(), &"here");

    // Closed again: told where nothing brings it, or it comes.
    let told = s.news(&once_closed, false);
    is("told once it is closed", &told, &(synced && comes == Comes::ByHand).then_some(Promise::ByHand));
    let game = s.entry();
    let polled = steamcloud::polls(&game).then(|| steamcloud::poll(&s.d.ctx(), &game).unwrap());
    if let Some(Polled::Demoted(_)) = polled {
        is("told that Steam Cloud is on again", &says(|| notices::steam_cloud_again(&game)), &synced.then_some(Promise::Steams));
    }
    let in_background = s.save() == ELSEWHERE;

    // The next start through Steam. Past the wrapper, it does nothing.
    let news = (how == Starts::Wrapped).then(|| s.launch());
    let at_launch = !in_background && s.save() == ELSEWHERE;
    let steams = s.hands.now().on();
    // With online auto-sync it doesn't wait for the launch.
    let before_that = comes == Comes::InBackground || comes == Comes::AtLaunch && online;
    is("it came in the background", &in_background, &before_that);
    is("it came as the game started", &at_launch, &(comes == Comes::AtLaunch && !before_that));
    if comes == Comes::BySteam {
        is("Steam Cloud brings it", &true, &steams);
    }
    if let Some((news, asked)) = news {
        is("asked, with nothing to choose from", &asked, &false);
        let first = match syncs {
            // Online auto-sync found it out before.
            Syncs::SteamCloudAgain if online => None,
            Syncs::SteamCloudAgain => Some(Promise::Steams),
            Syncs::UploadsOnly => Some(Promise::BackedUp),
            _ => None,
        };
        is("told before it starts", &news, &first.filter(|_| synced));
    }
    if synced {
        for saves in [Saves::No, Saves::Afterwards, Saves::Before] {
            let misled = misled_while_open(s, how, &other, &while_open, saves);
            wrong.extend(misled.into_iter().map(|w| format!("open here, saves here: {saves:?}: {w}")));
        }
    }
    wrong
}

/// The other device plays on while the game is open here, which the user is
/// told. Then it is quit, and what was said has to come true, whether or not
/// the game saved here too. With new saves on both sides nothing comes by
/// itself: the next start asks, or the user is told that it is up to them.
fn misled_while_open(s: &Stand, how: Starts, other: &Stand, bell: &Mutex<Doorbell>, saves: Saves) -> Vec<String> {
    let mut wrong = Vec::new();
    let mut is = |what: &str, says: &dyn std::fmt::Debug, really: &dyn std::fmt::Debug| {
        let (says, really) = (format!("{says:?}"), format!("{really:?}"));
        if says != really {
            wrong.push(format!("{what}: {says}, and it is {really}"));
        }
    };
    // From the newest there is, as the user takes it there.
    other.takes_the_clouds();
    let theirs = format!("the other device played on ({saves:?})");
    write(&other.save_file(), &theirs);
    let Outcome::Uploaded { id } = other.sync(Trigger::Passive) else { panic!("the other device didn't upload it") };
    let save_here = || write(&s.save_file(), &format!("played on here ({saves:?})"));
    if saves == Saves::Before {
        save_here();
    }
    let comes = Standing::load(&s.d.cfg()).comes(&s.entry());
    let told = s.news(bell, true);
    is("told", &told, &to_tell(comes).map(|by_itself| if saves == Saves::Before { Promise::ByHand } else { by_itself }));
    if saves == Saves::Afterwards {
        save_here();
    }
    let (ours, saved) = (s.save(), saves != Saves::No);

    // The launch wrapper syncs it after that, or else the app in the tray does.
    let wrapped = how == Starts::Wrapped;
    let quit = s.sync(if wrapped { Trigger::AutoExit } else { Trigger::Passive });
    let (cfg, game) = (s.d.cfg(), s.entry());
    let Outcome::Conflict { cloud, .. } = &quit else {
        // Of a game that is only backed up, what was saved here goes on top.
        is("asked to choose", &false, &(saved && game.store.as_ref().unwrap().mode == StoreMode::Managed));
        let came = matches!(told, Some(Promise::AtLaunch | Promise::InBackground));
        is("the saves here", &s.save(), if came { &theirs } else { &ours });
        if told == Some(Promise::ByHand) {
            // The other device's is one of the game's versions then.
            match saved {
                true => drop(sync::restore(&s.d.ctx(), &game, &id).unwrap()),
                false => s.takes_the_clouds(),
            }
            is("chosen in Ludonimbus", &s.save(), &theirs);
        }
        return wrong;
    };
    is("the version to choose", &(saved, &cloud.id), &(true, &id));
    let asks = wrapped && Standing::load(&cfg).syncs_first(&game);
    let promise = if asks { Promise::Asks } else { Promise::ByHand };
    let say = || match wrapped {
        true => notices::both_changed(&cfg, &game, cloud),
        false => notices::nothing_written(&game, &cloud.id).map(|(title, text)| format!("{title}: {text}")),
    };
    is("told that both changed", &says(say), &Some(promise));
    is("told so again, for each time the start asks", &say().is_some(), &asks);
    if !asks {
        is("told once more in the tray", &notices::nothing_written(&game, &cloud.id), &None::<()>);
    }
    is("told in Game Mode", &says(|| agent_says(&cfg)), &Some(Promise::ByHand));

    // Neither the background nor the next start takes one of the two.
    if steamcloud::polls(&game) {
        steamcloud::poll(&s.d.ctx(), &game).unwrap();
    }
    is("the start asks", &(wrapped && s.launch().1), &asks);
    is("the saves here before the user chose", &s.save(), &ours);
    s.takes_the_clouds();
    is("chosen in Ludonimbus", &s.save(), &theirs);
    wrong
}
