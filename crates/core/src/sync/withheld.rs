//! What 「全部同步」 leaves alone ([`super::upload`], [`super::batch`]). It
//! goes through many games and can take a while, and what the user changes
//! meanwhile counts for the games it hasn't come to: the list it started with
//! only says which ones to look at. Whether a game may be uploaded is asked of
//! the settings as they are now when it is the game's turn ([`turn`]), once
//! nothing else syncs it any more, and again before its saves are sent or put
//! in the queue ([`allowed`]). Settings that can't be read allow nothing, and
//! what was started for one cloud never goes to another.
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

/// Whether the settings still allow uploading the game `key` to the cloud
/// `ctx` was opened with.
pub(super) fn allowed(ctx: &Ctx, key: &str) -> Result<(), Withheld> {
    let now = settings()?;
    if now.cloud != ctx.cfg.cloud {
        return Err(Withheld::OtherCloud);
    }
    listed(&now, key).map(|_| ())
}

/// The next game of a 「全部同步」 that asks for its games one by one, as the
/// desktop app does: the game and the settings as they are now. `to` is the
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
