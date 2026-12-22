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
//! again from the start as the settings are then ([`AGAIN`]).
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

use super::{Ctx, Outcome};
use crate::config::{self, AppConfig, CloudConfig, GameEntry, Retention, SteamConfig};
use crate::{cloud, permit};
use anyhow::Result;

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
    permit::during(Turn::of(ctx, game)?, f)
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
    /// 「不备份」 ([`listed`]). Of the device's settings only those a sync
    /// reads; not its name, which the next sync puts right wherever this one
    /// said the old one.
    fn of(cfg: &AppConfig, game: &GameEntry) -> Said {
        Said {
            game: GameEntry { auto_sync: false, ludusavi_saves: Vec::new(), ludusavi_from: None, ..game.clone() },
            independent_saves: cfg.independent_saves,
            cross_sync: cfg.cross_sync,
            steam: cfg.steam.clone(),
            retention: cfg.retention.clone(),
        }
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
    /// it is on, the folders of that here), and nothing of the device.
    fn changed(&mut self, now: &AppConfig) {
        if let Some(game) = now.game(&self.key) {
            self.said.game = Said::of(now, game).game;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{paths, state};

    /// What two writes of a sync of a game give, with something changed in the
    /// settings right before each of them.
    fn synced(before: [&dyn Fn(&mut AppConfig); 2]) -> [Result<(), Withheld>; 2] {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", tmp.path().join("home"));
        // The user's or another program's: no part of the sync.
        let change = |f: &dyn Fn(&mut AppConfig)| {
            let changed = permit::elsewhere(|| {
                config::update(|c| {
                    f(c);
                    Ok(())
                })
            });
            changed.unwrap();
        };
        change(&|c| c.games.push(GameEntry { key: "tale".into(), name: "Tale".into(), auto_sync: true, ..Default::default() }));
        let ctx = Ctx::from_config(config::load().unwrap());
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
    /// another game, whether a game of no store syncs by itself, and what the
    /// program finds out about the game itself.
    #[test]
    fn what_a_sync_does_not_go_by_changes_nothing() {
        let other = |c: &mut AppConfig| {
            c.language = "en".into();
            c.device.name = "Deck".into();
            c.games.push(GameEntry { key: "tail".into(), ..Default::default() });
            c.games[0].auto_sync = false;
        };
        let found = |c: &mut AppConfig| {
            c.games[0].ludusavi_saves = vec!["{home}/tale/**".into()];
            c.games[0].ludusavi_from = Some("2026".into());
        };
        assert_eq!(synced([&other, &found]), [Ok(()), Ok(())]);
    }
}
