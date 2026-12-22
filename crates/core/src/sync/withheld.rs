//! What 「全部同步」 leaves alone ([`super::upload`], [`super::batch`]). It
//! goes through many games and can take a while, and what the user changes
//! meanwhile counts for the games it hasn't come to: the list it started with
//! only says which ones to look at. Whether a game may be uploaded is asked of
//! the settings as they are now when it is the game's turn ([`turn`]). From
//! the moment nothing else syncs it any more until its sync is over
//! ([`during`]), it is asked again right before everything that is written:
//! in the cloud, in the settings, and in what this device remembers of its
//! syncs ([`crate::permit`]). Settings that can't be read allow nothing, and
//! what was started for one cloud never goes to another.
//!
//! The settings also have to say what the sync goes by ([`Said`]): where the
//! game's saves are, which game it is, the line this device puts it on,
//! whether a version new here may share another's. The cloud is asked a few
//! things before the saves are scanned, and a few more before most writes, and
//! the user may change any of it meanwhile. A scan of the folder they left, or
//! an upload to the line they left or never wanted, would make a version of
//! what they no longer want. It stops there ([`Withheld::Changed`]), and goes
//! again from the start as the settings are then ([`AGAIN`]). So does a game
//! new here: where it belongs, which its first sync settles on the way, is
//! taken back when that is stopped before it synced anything ([`FirstSync`]).
//! With settings that change each time it is left, and the user is told which
//! game that was. What says neither which files the saves are nor where they
//! go stops nothing.
//!
//! What was begun by then is finished: the saves here once they are being
//! packed, one version that waited in the queue once anything of it was sent,
//! an upgrade of the cloud, records of one game that become one card. What
//! comes after it is asked about again. A sync that was stopped writes nothing
//! more, whatever the settings say later: some of it may have been left out.
//! One whose saves are up already ended as it did, and only what it does
//! besides ([`super::housekeeping`]) is left for the next.
//!
//! Nobody else asks this. What the user does with one game, the sync after
//! playing and the entries a conversion makes for a game outside the library
//! go by their own rules.

use super::{anything_waits, Ctx, Outcome};
use crate::config::{self, AppConfig, CloudConfig, GameEntry, PlaytimeFix, Retention, SteamConfig};
use crate::state::{self, GameState};
use crate::{cloud, games, permit};
use anyhow::Result;
use std::cell::RefCell;
use std::rc::Rc;

/// How many times a game goes again from the start when what it goes by
/// changed while it was being synced ([`Withheld::Changed`]). Settings that
/// keep changing leave it as it was.
pub(super) const AGAIN: usize = 2;

/// Why 「全部同步」 did nothing with a game, or nothing more.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Withheld {
    /// Its backup is off ([`GameEntry::not_backed_up`]).
    NotBackedUp,
    /// It isn't in the library any more.
    Gone,
    /// Another cloud is connected than the one it was started for, or none.
    OtherCloud,
    /// The settings can't be read (why): nobody knows what may be uploaded.
    Unreadable(String),
    /// A setting its sync goes by changed while it was being synced: where its
    /// saves are, the line this device puts it on, whether a version new here
    /// may share another's, or any other the game has.
    Changed,
}

impl Withheld {
    /// What held a game back, when that is why [`super::upload`] failed.
    pub fn of(e: &anyhow::Error) -> Option<&Withheld> {
        e.chain().find_map(|c| c.downcast_ref())
    }

    /// It holds back the games after this one as well.
    pub fn ends_it(&self) -> bool {
        matches!(self, Withheld::OtherCloud | Withheld::Unreadable(_))
    }
}

impl std::fmt::Display for Withheld {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&match self {
            Withheld::NotBackedUp => crate::tr!("这个游戏选了「不备份」", "This game is set to \"Don't back up\""),
            Withheld::Gone => crate::tr!("这个游戏已经不在游戏库里", "This game is no longer in the library"),
            Withheld::OtherCloud => crate::tr!("中途换了云盘", "another cloud was connected meanwhile"),
            Withheld::Unreadable(why) => crate::tr!("读不出设置：{why}", "the settings can't be read: {why}"),
            Withheld::Changed => crate::tr!("同步时改了它用到的设置", "settings it goes by changed while it synced"),
        })
    }
}

impl std::error::Error for Withheld {}

/// The game `key` as `now` has it, when 「全部同步」 may upload it.
fn listed<'a>(now: &'a AppConfig, key: &str) -> Result<&'a GameEntry, Withheld> {
    match now.game(key) {
        None => Err(Withheld::Gone),
        Some(g) if g.not_backed_up() => Err(Withheld::NotBackedUp),
        Some(g) => Ok(g),
    }
}

/// [`listed`], for one that was started for `cloud`.
fn allowed<'a>(now: &'a AppConfig, cloud: &CloudConfig, key: &str) -> Result<&'a GameEntry, Withheld> {
    if now.cloud != *cloud {
        return Err(Withheld::OtherCloud);
    }
    listed(now, key)
}

fn unreadable(e: &anyhow::Error) -> Withheld {
    Withheld::Unreadable(format!("{e:#}"))
}

fn settings() -> Result<AppConfig, Withheld> {
    config::load().map_err(|e| unreadable(&e))
}

/// The game `key` when it is its turn in 「全部同步」 ([`super::batch`]): as
/// the settings are now, if they still allow uploading it to the cloud `ctx`
/// was opened with. `ctx` goes by those settings from then on.
pub(super) fn turn(ctx: &mut Ctx, key: &str) -> Result<GameEntry, Withheld> {
    let now = settings()?;
    let game = allowed(&now, &ctx.cfg.cloud, key)?.clone();
    ctx.cfg = now;
    Ok(game)
}

/// The next game of a 「全部同步」 that asks for its games one by one
/// ([`upload_next`]): the game and the settings as they are now. `to` is the
/// cloud it was started for ([`cloud::fingerprint`]), so that it doesn't go on
/// in another one; `None` when it doesn't matter which is connected.
pub fn next_of(key: &str, to: Option<&str>) -> Result<(Ctx, GameEntry), Withheld> {
    let now = settings()?;
    if to.is_some_and(|to| to != cloud::fingerprint(&now.cloud)) {
        return Err(Withheld::OtherCloud);
    }
    let game = listed(&now, key)?.clone();
    Ok((Ctx::from_config(now), game))
}

/// The next game of such a 「全部同步」, as the desktop app does today: upload it
/// ([`super::upload`]), and from the start again, as the settings are then,
/// when what it goes by changed meanwhile ([`AGAIN`]). `hold` makes sure each
/// time that the game isn't being played or synced by this program, and keeps
/// it so until what it gives is dropped; when it can't, that is the error.
pub fn upload_next<G>(key: &str, to: Option<&str>, hold: impl Fn(&GameEntry) -> Result<G>) -> Result<Outcome> {
    let mut again = 0;
    loop {
        let (ctx, game) = next_of(key, to)?;
        let _held = hold(&game)?;
        match super::upload(&ctx, &game) {
            Err(e) if once_more(key, &e, again) => again += 1,
            result => return result,
        }
    }
}

/// Whether the game `key`, which went again `again` times, does so once more
/// after `e`: what it goes by changed while it was being synced.
pub(super) fn once_more(key: &str, e: &anyhow::Error, again: usize) -> bool {
    let changed = Withheld::of(e) == Some(&Withheld::Changed) && again < AGAIN;
    if changed {
        super::log(format!("{key}: {e:#}; once more, as the settings are now"));
    }
    changed
}

/// Do `f`, what 「全部同步」 does with `game`, while the settings allow it:
/// asked now, and again before everything it writes ([`crate::permit`]).
/// `game` and `ctx` are what it goes by ([`turn`], [`next_of`]). For whoever
/// has the game's lock.
pub(super) fn during<T>(ctx: &Ctx, game: &GameEntry, f: impl FnOnce() -> Result<T>) -> Result<T> {
    let turn = Rc::new(RefCell::new(Turn::of(ctx, game)?));
    let first = FirstSync::of(&turn.borrow().said.game);
    let done = permit::during(turn.clone(), f);
    let turn = turn.borrow();
    if let (Some(first), Some(Withheld::Changed | Withheld::NotBackedUp)) = (first, &turn.stopped) {
        first.take_back(&turn.said.game);
    }
    done
}

/// A game nothing of which was synced on this device yet, as its turn began.
/// On its way its first sync settles where the game belongs: which record of
/// the cloud, whose line, through which folders. That comes from the settings
/// as they were until then. A sync that was called off before it synced
/// anything leaves nothing of it ([`FirstSync::take_back`]), so that the next
/// one is the first again and settles it by what they say then.
struct FirstSync {
    game: GameEntry,
    state: GameState,
}

impl FirstSync {
    fn of(game: &GameEntry) -> Option<FirstSync> {
        nothing_synced(&game.key).map(|state| FirstSync { game: game.clone(), state })
    }

    /// `noted`: the game as the sync noted it. What somebody else changed
    /// since stays.
    fn take_back(&self, noted: &GameEntry) {
        fn back<T: Clone + PartialEq>(now: &mut T, noted: &T, before: &T) {
            if now == noted {
                now.clone_from(before);
            }
        }
        let (key, before) = (self.game.key.as_str(), &self.game);
        let Some(st) = nothing_synced(key) else { return };
        let settled = |g: &GameEntry| (g.record.clone(), g.line.clone(), g.bind.clone(), g.folders_here.clone());
        let in_settings = settled(noted) != settled(before);
        // Where the cloud has the line the game goes by itself, a look at it
        // may have noted before: that stays.
        let line = self.state.line.is_none() && st.line.is_some();
        let choice = st.choice_at != self.state.choice_at;
        if !in_settings && !line && !choice {
            return;
        }
        let undo = || -> Result<()> {
            if line || choice {
                state::update_game(key, |g| {
                    if line {
                        g.line = None;
                    }
                    g.choice_at = self.state.choice_at;
                })?;
            }
            // The settings last: should that fail, the game is on the line it
            // had come to with all that belongs to it, like one yet to sync
            // there.
            if in_settings {
                config::update(|c| {
                    if let Some(g) = c.game_mut(key) {
                        back(&mut g.record, &noted.record, &before.record);
                        back(&mut g.line, &noted.line, &before.line);
                        back(&mut g.bind, &noted.bind, &before.bind);
                        back(&mut g.folders_here, &noted.folders_here, &before.folders_here);
                    }
                    Ok(())
                })?;
            }
            Ok(())
        };
        super::log(match undo() {
            Ok(()) => format!("{key}: nothing was synced; where it syncs is settled anew"),
            Err(e) => format!("{key}: could not take back where it was to sync: {e:#}"),
        });
    }
}

/// What this device remembers of the game `key`, while nothing of it was
/// synced here, waits for the cloud, or waits for the user to choose.
fn nothing_synced(key: &str) -> Option<GameState> {
    let st = state::game(key);
    let nothing = st.last_synced_id.is_none() && st.pending.is_empty() && st.conflict.is_none() && !anything_waits(key).unwrap_or(true);
    nothing.then_some(st)
}

/// Whether the sync under way may go on: yes, unless it is part of
/// 「全部同步」 ([`during`]) and the settings don't allow it any more. What it
/// writes asks by itself. This is for stopping before work that would come to
/// nothing, and for the moment the saves here begin to be packed.
pub(super) fn still() -> Result<()> {
    permit::still()
}

/// What the settings say that the sync of one game goes by.
#[derive(PartialEq)]
struct Said {
    /// Everything they say of the game itself, but for the few things
    /// [`Said::of`] leaves out: what a sync goes by and isn't compared would
    /// be missed, while the other way round a game only goes again.
    game: GameEntry,
    /// Whether a game new to this device goes on a line of the device's own.
    independent_saves: bool,
    /// Whether a version new here may share another version's line by itself
    /// ([`crate::join::auto`]).
    cross_sync: bool,
    /// Where Steam is and whose folder in it holds saves.
    steam: SteamConfig,
    /// Which old versions the cloud lets go of.
    retention: Retention,
}

impl Said {
    /// Without what the program works out itself from the rest, and again
    /// whenever that changes (the locations from Ludusavi's database), and
    /// whether the game syncs by itself, which matters here only where it means
    /// 「不备份」 ([`listed`]). Without what says neither which files its saves
    /// are nor where they go: what it is called on screen (it is matched by
    /// [`games::match_name`]), its group in the library, how it is started and
    /// how its end is told, whose artwork it takes, corrections to its
    /// playtime. A setting that games get later counts unless it is added here.
    fn of(cfg: &AppConfig, game: &GameEntry) -> Said {
        let game = GameEntry {
            name: games::match_name(game).to_string(),
            title: None,
            source: None,
            args: String::new(),
            work_dir: None,
            wait_for: Vec::new(),
            upload_on_game_exit: None,
            art_game: None,
            playtime_fix: PlaytimeFix::default(),
            auto_sync: false,
            ludusavi_saves: Vec::new(),
            ludusavi_from: None,
            ..game.clone()
        };
        // The device's settings are all named: one that it gets later doesn't
        // build before it is said here whether a sync goes by it.
        let AppConfig {
            independent_saves,
            cross_sync,
            steam,
            retention,
            // Asked about by itself ([`allowed`]).
            cloud: _,
            // The other games have their own turn.
            games: _,
            // Its name: the next sync puts it right wherever this one said the
            // old one. Its id stays.
            device: _,
            // How the program looks, asks and waits, and what it does besides.
            version: _,
            network_timeout_secs: _,
            previous_cloud: _,
            language: _,
            onboarding: _,
            screenshots: _,
            handheld: _,
            nx_lan: _,
            launch_wait_secs: _,
            exit_wait_secs: _,
            wait_for_upload: _,
            cloud_newer_notifications: _,
            steam_auto_backup: _,
            rule_updates: _,
            backup_while_playing: _,
            autostart_applied: _,
            platform_dirs: _,
            steam_collections: _,
        } = cfg;
        Said { game, independent_saves: *independent_saves, cross_sync: *cross_sync, steam: steam.clone(), retention: retention.clone() }
    }
}

/// The turn of one game, for [`crate::permit`].
struct Turn {
    key: String,
    /// The cloud it was started for.
    cloud: CloudConfig,
    /// What it goes by: what the settings said as it began, with what the
    /// sync noted in them since.
    said: Said,
    /// Why it was stopped, for good.
    stopped: Option<Withheld>,
}

impl Turn {
    fn of(ctx: &Ctx, game: &GameEntry) -> Result<Turn, Withheld> {
        let now = settings()?;
        let here = allowed(&now, &ctx.cfg.cloud, &game.key)?;
        // What the sync reads again itself as it starts ([`super::fresh`]) it
        // doesn't go by as `game` has it.
        let game = GameEntry {
            record: here.record.clone(),
            line: here.line.clone(),
            bind: here.bind.clone(),
            folders_here: here.folders_here.clone(),
            declined: here.declined.clone(),
            store: here.store.clone(),
            ..game.clone()
        };
        let said = Said::of(&now, here);
        if said != Said::of(&ctx.cfg, &game) {
            return Err(Withheld::Changed);
        }
        Ok(Turn { key: game.key, cloud: now.cloud.clone(), said, stopped: None })
    }

    fn look(&self, now: Result<&AppConfig, &anyhow::Error>) -> Result<(), Withheld> {
        let now = now.map_err(unreadable)?;
        let here = allowed(now, &self.cloud, &self.key)?;
        match Said::of(now, here) == self.said {
            true => Ok(()),
            false => Err(Withheld::Changed),
        }
    }
}

impl permit::Rule for Turn {
    fn may(&mut self, now: Result<&AppConfig, &anyhow::Error>) -> Result<()> {
        if self.stopped.is_none() {
            self.stopped = self.look(now).err();
        }
        match &self.stopped {
            Some(why) => Err(why.clone().into()),
            None => Ok(()),
        }
    }

    /// The sync notes in the settings what it settled for the game (the line
    /// it is on, the folders of that here), and nothing of the device. What it
    /// finishes once it was stopped stands beside what stopped it.
    fn changed(&mut self, now: &AppConfig) {
        if let Some(game) = now.game(&self.key).filter(|_| self.stopped.is_none()) {
            self.said.game = Said::of(now, game).game;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::start_over_at;
    use super::*;
    use crate::bind::Bind;
    use crate::{paths, state};

    /// The settings of a device with one game.
    fn device() -> (tempfile::TempDir, paths::TestEnv, Ctx) {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", tmp.path().join("home"));
        change(|c| c.games.push(GameEntry { key: "tale".into(), name: "Tale".into(), auto_sync: true, ..Default::default() }));
        let ctx = Ctx::from_config(config::load().unwrap());
        (tmp, env, ctx)
    }

    /// The user's or another program's: no part of the sync.
    fn change(f: impl FnOnce(&mut AppConfig)) {
        let changed = permit::elsewhere(|| {
            config::update(|c| {
                f(c);
                Ok(())
            })
        });
        changed.unwrap();
    }

    /// What two writes of a sync of a game give, with something changed in the
    /// settings right before each of them.
    fn synced(before: [&dyn Fn(&mut AppConfig); 2]) -> [Result<(), Withheld>; 2] {
        let (_tmp, _env, ctx) = device();
        let mut went = Vec::new();
        during(&ctx, &ctx.cfg.games[0], || {
            for f in before {
                change(f);
                let wrote = state::update(|s| s.device_seen_at = Some(chrono::Utc::now()));
                went.push(wrote.map_err(|e| Withheld::of(&e).expect("held back").clone()));
            }
            Ok(())
        })
        .unwrap();
        went.try_into().unwrap()
    }

    /// Changed back before its next write, it still writes nothing more: what
    /// it left out would be missing from the rest.
    #[test]
    fn a_sync_that_was_called_off_stays_so() {
        let on = AppConfig::default().cross_sync;
        let changes: [(Withheld, [&dyn Fn(&mut AppConfig); 2]); 3] = [
            (Withheld::Changed, [&|c| c.cross_sync = !on, &|c| c.cross_sync = on]),
            (Withheld::Changed, [&|c| c.games[0].name = "Tail".into(), &|c| c.games[0].name = "Tale".into()]),
            (Withheld::Gone, [&|c| c.games[0].key = "tail".into(), &|c| c.games[0].key = "tale".into()]),
        ];
        for (why, there_and_back) in changes {
            assert_eq!(synced(there_and_back), [Err(why.clone()), Err(why)]);
        }
    }

    /// What a sync doesn't go by calls nothing off: settings of the program,
    /// another game, whether a game of no store syncs by itself, the name it is
    /// shown by, and what the program finds out about the game itself.
    #[test]
    fn what_a_sync_does_not_go_by_changes_nothing() {
        let other = |c: &mut AppConfig| {
            c.language = "en".into();
            c.device.name = "Deck".into();
            c.games.push(GameEntry { key: "tail".into(), ..Default::default() });
            c.games[0].auto_sync = false;
            // As a rename does ([`games::rename`]).
            c.games[0].title = Some("Tale".into());
            c.games[0].name = "My tale".into();
        };
        let found = |c: &mut AppConfig| {
            c.games[0].ludusavi_saves = vec!["{home}/tale/**".into()];
            c.games[0].ludusavi_from = Some("2026".into());
        };
        assert_eq!(synced([&other, &found]), [Ok(()), Ok(())]);
    }

    /// Where a game new here belongs, which its first sync has settled by the
    /// time it is called off, is taken back: the next one is the first again.
    /// What somebody else set of it meanwhile stays. All of it stays once
    /// something was synced, and when it was the cloud that changed: whose
    /// line it is there has nothing to do with the settings of the game.
    #[test]
    fn what_a_first_sync_settled_is_taken_back() {
        let binds = |local: &str| vec![Bind { canon: "there".into(), local: local.into(), ..Default::default() }];
        let place = |g: &GameEntry| (g.record.clone(), g.line.clone(), g.bind.clone(), g.folders_here.clone());
        let (nowhere, settled) = (place(&GameEntry::default()), (Some("card".into()), Some("line".into()), binds("bound"), binds("here")));
        type Set = fn(&mut AppConfig);
        let other_way: Set = |c| c.cross_sync = !c.cross_sync;
        let cases: [(&str, Set, bool, _); 5] = [
            ("a setting", other_way, false, nowhere.clone()),
            ("its backup", |c| (c.games[0].store, c.games[0].auto_sync) = (Some(Default::default()), false), false, nowhere.clone()),
            ("its card", |c| c.games[0].record = Some("theirs".into()), false, (Some("theirs".into()), nowhere.1, nowhere.2, nowhere.3)),
            ("a setting, after it had synced", other_way, true, settled.clone()),
            ("the cloud", |c| c.cloud = CloudConfig::LocalFolder { path: "elsewhere".into() }, false, settled.clone()),
        ];
        for (what, set, had_synced, then) in cases {
            let (_tmp, _env, ctx) = device();
            let stopped = during(&ctx, &ctx.cfg.games[0], || {
                config::update(|c| {
                    let g = &mut c.games[0];
                    (g.record, g.line, g.bind, g.folders_here) = settled.clone();
                    Ok(())
                })?;
                state::update_game("tale", |g| {
                    g.line = Some(state::LineRef::default());
                    g.choice_at = Some(chrono::Utc::now());
                    g.last_synced_id = had_synced.then(|| "version".into());
                })?;
                change(set);
                still()
            });
            assert!(stopped.is_err(), "{what}");
            let st = state::game("tale");
            assert_eq!(place(&config::load().unwrap().games[0]), then, "{what}");
            assert_eq!([st.line.is_some(), st.choice_at.is_some()], [then == settled; 2], "{what}");
        }
    }

    /// So does what somebody else set while the sync had to finish a piece of
    /// work, which notes something in the settings as well.
    #[test]
    fn what_was_set_while_a_piece_was_finished_is_not_taken_back() {
        let (_tmp, _env, ctx) = device();
        let stopped = during(&ctx, &ctx.cfg.games[0], || {
            permit::one_piece(|| {
                state::update(|s| s.device_seen_at = Some(chrono::Utc::now()))?;
                change(|c| c.games[0].record = Some("theirs".into()));
                config::update(|c| {
                    c.games[0].line = Some("line".into());
                    Ok(())
                })
            })?;
            still()
        });
        assert_eq!(Withheld::of(&stopped.unwrap_err()), Some(&Withheld::Changed));
        let game = config::load().unwrap().games[0].clone();
        assert_eq!((game.record.as_deref(), game.line.as_deref()), (Some("theirs"), Some("line")));
    }

    /// A game goes to another line with both of its notes or with none, also
    /// when a setting changes in between them: the line, and that nothing of
    /// it was synced there. Only a cloud that was connected in between never
    /// has a line of the one before noted for it.
    #[test]
    fn a_game_goes_to_another_line_whole() {
        let other_cloud = || CloudConfig::LocalFolder { path: "elsewhere".into() };
        for (at, another) in [(0, false), (1, false), (1, true)] {
            let (_tmp, _env, ctx) = device();
            state::update_game("tale", |g| g.last_synced_id = Some("version".into())).unwrap();
            let mut asked = 0;
            let each = move |begun| {
                assert_eq!(begun, asked == 1);
                if asked == at {
                    change(|c| match another {
                        true => c.cloud = other_cloud(),
                        false => c.cross_sync = !c.cross_sync,
                    });
                }
                asked += 1;
            };
            let went = during(&ctx, &ctx.cfg.games[0], || permit::before_asking(each, || start_over_at("tale", |g| g.line = Some("line".into()))));
            let has = (config::load().unwrap().games[0].line.is_some(), state::game("tale").last_synced_id.is_some());
            match (at, another) {
                (0, _) => assert_eq!((went.is_ok(), has), (false, (false, true))),
                (_, false) => assert_eq!((went.is_ok(), has), (true, (true, false))),
                _ => {
                    assert_eq!(Withheld::of(&went.unwrap_err()), Some(&Withheld::OtherCloud));
                    assert_eq!(has, (false, false));
                }
            }
        }
    }
}
