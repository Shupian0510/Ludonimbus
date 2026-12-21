//! What 「全部同步」 leaves alone ([`super::upload`], [`super::batch`]). It
//! goes through many games and can take a while, and what the user changes
//! meanwhile counts for the games it hasn't come to: the list it started with
//! only says which ones to look at. Whether a game may be uploaded is asked of
//! the settings as they are now when it is the game's turn ([`turn`]), once
//! nothing else syncs it any more, and again before its saves are sent or put
//! in the queue ([`allowed`]). Settings that can't be read allow nothing, and
//! what was started for one cloud never goes to another.
//!
//! Asked again, the settings also have to say what the sync goes by: where
//! the game's saves are, and the line this device puts it on, which for a
//! version new here may be another version's ([`crate::join::auto`], asked
//! before it notes that anywhere). The cloud is asked a few things before
//! the saves are scanned, and the user may change any of it meanwhile; a scan
//! of the folder they left, or an upload to the line they left or never
//! wanted, would make a version of what they no longer want. It stops there
//! ([`Withheld::Changed`]): the batch goes again from the start as the
//! settings are then, and the desktop app's own round leaves the game for
//! this time.
//!
//! Nobody else asks this. What the user does with one game, the sync after
//! playing and the entries a conversion makes for a game outside the library
//! go by their own rules.

use super::Ctx;
use crate::cloud;
use crate::config::{self, AppConfig, GameEntry};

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
    /// Where the game's saves are, or the line this device puts it on (or
    /// whether a version new here may share another's), changed while it was
    /// being synced ([`allowed`]).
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
            Withheld::Changed => crate::tr!("同步时改了存档位置或存档线", "where its saves are or which save line it goes on changed while it synced"),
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

fn settings() -> Result<AppConfig, Withheld> {
    config::load().map_err(|e| Withheld::Unreadable(format!("{e:#}")))
}

/// The game `key` when it is its turn in 「全部同步」 ([`super::batch`]): as
/// the settings are now, if they still allow uploading it to the cloud `ctx`
/// was opened with. `ctx` goes by those settings from then on.
pub(super) fn turn(ctx: &mut Ctx, key: &str) -> Result<GameEntry, Withheld> {
    let now = settings()?;
    if now.cloud != ctx.cfg.cloud {
        return Err(Withheld::OtherCloud);
    }
    let game = listed(&now, key)?.clone();
    ctx.cfg = now;
    Ok(game)
}

/// Whether the settings still allow uploading `game` to the cloud `ctx` was
/// opened with, as the sync goes by them: `game` and `ctx` are what it took
/// ([`turn`], [`next_of`]), and its saves are still where they were, the
/// line this device puts it on still the one it was. So is whether a version
/// new here may share another version's line by itself
/// ([`AppConfig::cross_sync`]): only such a version goes by that, and any
/// other game it catches goes again for nothing, which does no harm.
pub(super) fn allowed(ctx: &Ctx, game: &GameEntry) -> Result<(), Withheld> {
    let now = settings()?;
    if now.cloud != ctx.cfg.cloud {
        return Err(Withheld::OtherCloud);
    }
    let listed = listed(&now, &game.key)?;
    if place(listed) != place(game) || line(&now, listed) != line(&ctx.cfg, listed) || now.cross_sync != ctx.cfg.cross_sync {
        return Err(Withheld::Changed);
    }
    Ok(())
}

/// Where the saves of `game` are on this device as its settings say: what a
/// scan goes by ([`crate::spec::effective`], [`crate::spec::resolve_roots`]).
/// Not what is worked out from these (the locations from Ludusavi's
/// database), nor what syncing the game keeps up to date itself
/// ([`super::fresh`]).
fn place(game: &GameEntry) -> impl PartialEq + '_ {
    (
        (&game.adapter, &game.exe, &game.install, &game.saves, &game.exclude, &game.roots, &game.ludusavi_title),
        game.store.as_ref().map(|s| (&s.account, s.appid)),
        game.steam.as_ref().map(|s| s.appid),
    )
}

/// The line this device puts `game` on as the device's settings `cfg` say
/// ([`AppConfig::independent_saves`]). The line chosen for the game itself
/// is the one it has now on both sides: each sync reads that at its start
/// ([`super::fresh`]), and syncing the game may choose one itself.
fn line(cfg: &AppConfig, game: &GameEntry) -> String {
    cloud::wanted_line(cfg, game, Some(&crate::state::game(&game.key)))
}

/// The next game of a 「全部同步」 that asks for its games one by one, as the
/// desktop app does: the game and the settings as they are now. `to` is the
/// cloud it was started for ([`cloud::fingerprint`]), so that it doesn't go on
/// in another one; `None` when it doesn't matter which is connected. Should
/// where its saves are or its line change while [`super::upload`] goes, that
/// stops ([`Withheld::Changed`]), and the game is left for this time.
pub fn next_of(key: &str, to: Option<&str>) -> Result<(Ctx, GameEntry), Withheld> {
    let now = settings()?;
    if to.is_some_and(|to| to != cloud::fingerprint(&now.cloud)) {
        return Err(Withheld::OtherCloud);
    }
    let game = listed(&now, key)?.clone();
    Ok((Ctx::from_config(now), game))
}
