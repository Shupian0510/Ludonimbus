//! Games installed through Steam itself (docs/archive/plan-v2.md, section 8).
//!
//! Such a game is in the library in one of these states ([`State`]):
//!
//! | state | what Ludonimbus does |
//! |---|---|
//! | Steam's (the default; `auto_sync` off) | nothing |
//! | backup only ([`StoreMode::Backup`]) | Steam Cloud stays on. After the game a version of its saves is stored, and nothing is ever written into them by itself (the rule for [`GameEntry::backup_only`] in [`crate::sync`]) |
//! | managed ([`StoreMode::Managed`]) | the user turned Steam Cloud off for the game, and it syncs like any other: before playing through its launch options `"<runner>" --game <key> -- %command%`, or in the background for a game that can't start through the wrapper ([`poll`]) |
//! | not synced (managed, `auto_sync` off) | nothing, and Steam Cloud is off for it: nobody syncs it. Left by older versions when syncing was turned off without giving the game back to Steam Cloud; the user chooses again. A game Steam Cloud doesn't keep is in it when Ludonimbus is to leave it alone. With Steam Cloud on for it (again), it is Steam's ([`poll`]) |
//!
//! Who syncs the game depends on Steam Cloud too: on, off, none, or it can't
//! be told. That is worked out in one place ([`known`]), and what follows
//! from the two in one place as well ([`Syncs`]). Everything goes by it: what
//! the window and the panels say, and what a sync does.
//!
//! What tells it may change at any moment, and may not be readable for one.
//! So what is done goes by one finding from beginning to end ([`Found`]):
//!
//! - It is made when it is the game's turn, of the entry as it is set then
//!   ([`recheck`]). What a caller read earlier only says which game.
//! - What follows from it for the entry is judged again in the same step as
//!   it is written down, by what is so then. Judged otherwise by then, nothing
//!   is written.
//! - What the user is told is what the finding says that was acted on. A sync
//!   that is only to run while Ludonimbus syncs the game gives back what it
//!   found instead ([`NotOurs`]).
//! - What can't be read isn't taken for "no": where it could change the
//!   answer, it can't be told ([`Cloud::Unsure`]). Then nothing is written into
//!   the saves by itself nor down in the entry, and the user can still do
//!   everything by hand.
//!
//! A game Steam Cloud doesn't keep at all (it has none, or that is off and
//! Steam never synced it on this device, [`Known::keeps`]) is managed from
//! the moment it is added: there is nothing to take over from. Should Steam
//! start syncing it later, it goes back to backup only like any other.
//!
//! Without a Steam plugin Ludonimbus never flips a Steam Cloud switch: it
//! takes a game over only once Steam's files show the switch off and
//! Steam's last sync of the game complete ([`take_over`]). With a plugin
//! that can ([`crate::localapi::plugin`]), the user confirms once and Steam
//! itself turns the switch off, and sets the launch options while it runs
//! ([`take_over_through`], [`hand_back_through`]). Either way the game goes
//! back to backup only by itself as soon as Steam Cloud is on again
//! ([`recheck`]: before every sync of a managed game, before each launch,
//! and in the background). While that can't be told, the game stays managed,
//! and nothing is written into its saves. A game Steam Cloud is off for, for
//! Ludonimbus's sake, has it turned on again when it leaves the library
//! ([`cloud_back`]): through a plugin, else the user is told beforehand.
//! Given back to Steam Cloud through a plugin, it is that only once the
//! switch reads on ([`hand_back_through`]).
//!
//! Steam's own cloud folder is `{steamuser}` in save paths
//! ([`crate::spec::steam_user_dir`]): each device finds it in its own Steam
//! folder.

use crate::appinfo::Silent;
use crate::config::{self, AppConfig, GameEntry, StoreLink, StoreMode};
use crate::games::{self, FoundChoice};
use crate::localapi::plugin::{self, AppReport, Caps, Heard};
use crate::snapshot::{self, Trigger};
use crate::steam::{self, AppCloud, CloudFiles, InstalledApp, WrapperHealth};
use crate::sync::{self, Ctx, Gate, Outcome, Resolution, Skip, Status};
use crate::{catchup, discover, logger, ludusavi, paths, played, state};
use anyhow::{anyhow, bail, Result};
use chrono::{DateTime, Utc};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use ts_rs::TS;

fn log(msg: impl AsRef<str>) {
    logger::log("steamcloud", msg);
}

/// Which state a game installed through Steam is in (the table above).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "SteamCloudState")]
pub enum State {
    /// Steam Cloud keeps the saves and Ludonimbus does nothing.
    Steam,
    /// Steam Cloud keeps the saves; Ludonimbus stores versions of them.
    Backup,
    /// Ludonimbus keeps the saves; Steam Cloud is off for the game.
    Managed,
    /// Managed, but Ludonimbus doesn't sync it (`auto_sync` off): nobody
    /// does. Steam Cloud keeps it only once the user gives it back.
    Unsynced,
}

pub fn state(game: &GameEntry) -> State {
    match &game.store {
        Some(s) if s.mode == StoreMode::Managed && game.auto_sync => State::Managed,
        Some(s) if s.mode == StoreMode::Managed => State::Unsynced,
        Some(_) if game.auto_sync => State::Backup,
        _ => State::Steam,
    }
}

fn store_link(game: &GameEntry) -> Result<&StoreLink> {
    game.store.as_ref().ok_or_else(|| anyhow!(crate::tr!("「{}」不是从 Steam 安装的游戏", "\"{}\" isn't a game installed through Steam", game.name)))
}

fn steam_root(cfg: &AppConfig) -> Result<PathBuf> {
    steam::root(cfg).ok_or_else(|| anyhow!(crate::tr!("没有找到 Steam", "Steam not found")))
}

/// Steam's folder and the account in use on this device.
pub fn steam_account(cfg: &AppConfig) -> Result<(PathBuf, String)> {
    let root = steam_root(cfg)?;
    let account = steam::default_account(cfg, &root).ok_or_else(|| anyhow!(crate::tr!("没有找到 Steam 账号", "No Steam account found")))?;
    Ok((root, account))
}

/// The library entry for the game `appid` of `account`.
fn entry_of<'a>(cfg: &'a AppConfig, account: &str, appid: u32) -> Option<&'a GameEntry> {
    cfg.games.iter().find(|g| g.store.as_ref().is_some_and(|s| s.appid == appid && s.account == account))
}

/// Why the game can't change hands now: it is being played or synced.
fn busy(game: &GameEntry) -> Option<String> {
    if catchup::runner_phase(&game.key).is_some() || played::now(game) {
        return Some(crate::tr!("游戏正在运行，退出游戏后再改", "The game is running; change this after you quit"));
    }
    if sync::sync_running(&game.key) {
        return Some(crate::tr!("正在同步，请稍候", "Syncing; please wait"));
    }
    None
}

// ----------------------------------------------- how Steam Cloud stands

/// Steam Cloud of a game Steam installed, as it stands now. Worked out in
/// one place ([`known`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "SteamCloudNow")]
pub enum Cloud {
    /// The game has none.
    None,
    /// On: Steam syncs the game's saves.
    On,
    /// Off, by the game's own switch or the account's for every game.
    Off,
    /// It can't be told just now ([`Unsure`]).
    Unsure,
}

/// Why it can't be told how Steam Cloud stands with a game. When more than
/// one applies, the first is said.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "SteamCloudUnsure")]
pub enum Unsure {
    /// Steam isn't found on this device: its folder is gone, or its drive
    /// isn't connected.
    NoSteam,
    /// What tells it can't be read whole just now: Steam's settings, as Steam
    /// may be writing them, or what a Steam plugin said of them.
    CantRead,
    /// Steam's settings say something else than Steam itself said after they
    /// were written, and nothing says how it is since. Steam writes them when
    /// it closes.
    NotWritten,
}

impl Unsure {
    /// In words, within a sentence.
    pub fn why(self) -> String {
        match self {
            Unsure::NoSteam => crate::tr!("这台设备上找不到 Steam", "Steam isn't found on this device"),
            Unsure::CantRead => crate::tr!("这会儿读不出 Steam 的设置", "Steam's settings can't be read just now"),
            Unsure::NotWritten => {
                crate::tr!("Steam 的设置文件还没更新，它退出时才会写", "Steam's settings files aren't up to date; Steam writes them when it closes")
            }
        }
    }
}

/// What is known now of Steam Cloud and one game ([`known`]).
#[derive(Debug, Clone, PartialEq)]
struct Known {
    cloud: Cloud,
    /// Why it can't be told, for [`Cloud::Unsure`].
    unsure: Option<Unsure>,
    /// Something that tells it is there and couldn't be read whole: it may be
    /// a moment later ([`settled`]).
    unread: bool,
    /// The game's own switch is on; `None`: it can't be told.
    own: Option<bool>,
    /// The account's switch for every game is on, likewise.
    account: Option<bool>,
    /// Steam synced the game with Steam Cloud on this device
    /// ([`AppCloud::synced_here`]).
    synced_here: Option<bool>,
    /// How Steam's last sync of the game went, as its files note it.
    sync_state: Option<String>,
    /// That left nothing behind on either side, as Steam says.
    synchronized: bool,
    /// The same, where taking the game over waits for it; `None`: it isn't
    /// waited for, Steam Cloud doesn't keep the game's saves.
    synced: Option<bool>,
}

impl Known {
    /// Steam Cloud keeps the game's saves on this device, or it may: such a
    /// game is added as backup only ([`mode_for`]), and taking it over waits
    /// for Steam's last sync of it. While it is off, that is a game Steam
    /// synced here before.
    fn keeps(&self) -> bool {
        match self.cloud {
            Cloud::None => false,
            Cloud::On | Cloud::Unsure => true,
            Cloud::Off => self.synced_here != Some(false),
        }
    }

    /// The same, while what a plugin said last can't be read: it goes before
    /// Steam's files, and may say something else than they do.
    fn unheard(self) -> Known {
        let why = self.unsure.map_or(Unsure::CantRead, |u| u.min(Unsure::CantRead));
        let synced = Some(self.synchronized);
        Known { cloud: Cloud::Unsure, unsure: Some(why), unread: true, own: None, account: None, synced, ..self }
    }
}

/// How Steam Cloud stands with a game. Everything that depends on it goes by
/// this: what the window and the panels show, what a sync does ([`recheck`]),
/// what taking over and giving back ask for, and what is turned on again when
/// the game leaves the library.
///
/// - A plugin that still polls says how it is now (`heard`, live). Not when it
///   said that Steam Cloud is on only before the switch was turned off
///   ([`StoreLink::cloud_turned_off_at`]): what it says of that is on its way.
/// - Otherwise Steam's files do (`files`; `None`: Steam isn't found). Steam
///   writes the switches when it closes, so what Steam itself said after they
///   were written goes before them: that the switch is off, as Ludonimbus
///   noted it, or what a plugin that is gone said last. When the two say
///   something else, nothing tells whether the switch was turned again since:
///   it can't be told.
/// - The game has Steam Cloud when anything shows it: Steam synced it here or
///   keeps room for its saves, its own switch is off (Steam offers one only
///   then), or Steam said so. It has none when what tells it was read and
///   nothing does. Also when some of that can't be read, for a game nothing
///   ever pointed to it ([`hinted`]).
/// - What can't be read may say something else than the rest: it can't be told
///   then, never that there is none.
///
/// Whether it is off for Ludonimbus's sake is another question ([`due`]).
fn known(files: Option<&AppCloud>, link: &StoreLink, heard: Option<&Heard>) -> Known {
    let live = heard.filter(|h| h.live).map(|h| &h.report).filter(|r| !r.on() || since_off(link, r));
    let (has, own, account) = match (live, files) {
        (Some(r), _) => (Ok(r.available), Ok(r.app_enabled), Ok(r.account_enabled)),
        (None, None) => (Err(Unsure::NoSteam), Err(Unsure::NoSteam), Err(Unsure::NoSteam)),
        (None, Some(files)) => by_files(files, link, heard.map(|h| &h.report)),
    };
    let (cloud, unsure) = match (has, own, account) {
        (Ok(false), _, _) => (Cloud::None, None),
        (_, Ok(false), _) | (_, _, Ok(false)) => (Cloud::Off, None),
        (Ok(true), Ok(true), Ok(true)) => (Cloud::On, None),
        _ => (Cloud::Unsure, [has.err(), own.err(), account.err()].into_iter().flatten().min()),
    };
    let says = live.filter(|r| r.available).and_then(AppReport::synced);
    let synchronized = says.unwrap_or_else(|| files.is_some_and(AppCloud::synchronized));
    let mut known = Known {
        cloud,
        unsure,
        unread: files.is_some_and(|f| f.switches == steam::Switches::Unknown || f.synced_here.is_none() || f.room == Err(Silent::Unread)),
        own: own.ok(),
        account: account.ok(),
        synced_here: files.and_then(|f| f.synced_here),
        sync_state: files.and_then(|f| f.sync_state.clone()),
        synchronized,
        synced: None,
    };
    known.synced = (says.is_some() || known.keeps()).then_some(synchronized);
    known
}

/// That Steam itself said how a switch stands, or its files did as the game
/// was taken over.
#[derive(Clone, Copy)]
struct Said {
    on: bool,
    /// When Steam said it; `None`: its files said it then.
    at: Option<DateTime<Utc>>,
}

/// Whether something is so, or why that can't be told.
type Told = Result<bool, Unsure>;

/// Steam said `r` after it last said that the game's switch is off
/// ([`StoreLink::cloud_turned_off_at`]). A time still to come says nothing of
/// that: the clock was set back since.
fn since_off(link: &StoreLink, r: &AppReport) -> bool {
    link.cloud_turned_off_at.is_none_or(|at| r.at > at || at > Utc::now())
}

/// Something in the library says that the game has Steam Cloud, whatever
/// Steam's files show now: Ludonimbus turned it off or found it turned off to
/// take the game over ([`StoreLink::cloud_turned_off`]), or the game is backup
/// only, as one is that Steam Cloud keeps ([`mode_for`]). That Steam's files
/// can't be read isn't taken for "it has none" then. Of any other game it is:
/// Ludonimbus syncs it because it has none, and a file that can't be read
/// doesn't keep it from that.
fn hinted(link: &StoreLink) -> bool {
    link.cloud_turned_off || link.mode == StoreMode::Backup
}

/// Whether Steam keeps room for the game in the cloud can't be seen, though
/// something says that it has Steam Cloud ([`hinted`]). That Steam's own list
/// of games doesn't say (it isn't there, or of a format not known here) counts
/// only of one that was taken over from Steam Cloud. It stays so, and one that
/// is only backed up may be so just because nothing could be read as it was
/// added.
fn room_unseen(files: &AppCloud, link: &StoreLink) -> bool {
    match files.room {
        Ok(_) => false,
        Err(Silent::Unread) => hinted(link),
        Err(Silent::Unsaid) => link.cloud_turned_off,
    }
}

/// A game that isn't in the library yet: nothing there says anything of it.
fn not_added(account: &str, appid: u32) -> StoreLink {
    StoreLink { account: account.to_string(), appid, mode: StoreMode::Managed, ..StoreLink::default() }
}

/// [`known`] by Steam's files: whether the game has Steam Cloud, its own
/// switch and the account's. `last`: what a plugin said last, which isn't how
/// it is now.
fn by_files(files: &AppCloud, link: &StoreLink, last: Option<&AppReport>) -> (Told, Told, Told) {
    // That a game has none is also said while Steam doesn't know it yet.
    let last = last.filter(|r| r.available);
    let noted = (link.cloud_turned_off || link.cloud_turned_off_at.is_some()).then_some(Said { on: false, at: link.cloud_turned_off_at });
    let shows = files.synced_here == Some(true) || files.room == Ok(true) || !files.enabled || last.is_some() || link.cloud_turned_off_at.is_some();
    // Something that may show it can't be read.
    let unseen = files.synced_here.is_none() || room_unseen(files, link) || (hinted(link) && files.switches == steam::Switches::Unknown);
    let has = match (shows, unseen) {
        (true, _) => Ok(true),
        (false, true) => Err(Unsure::CantRead),
        (false, false) => Ok(false),
    };
    let own = switch(files.enabled, files.switches, &[last.map(|r| Said { on: r.app_enabled, at: Some(r.at) }), noted]);
    let account = switch(files.global, files.switches, &[last.map(|r| Said { on: r.account_enabled, at: Some(r.at) })]);
    (has, own, account)
}

/// Whether a switch is on: by Steam's file, which has it `in_file` and was
/// read as `read`, and by what was said of it (`said`; of two things said at
/// the same moment, the one behind). That counts until the file was written
/// clearly after it (the same moment doesn't do: a file system's clock lags
/// behind by up to a tick). What Steam's files said as the game was taken over
/// counts only while there is no such file any more, or it can't be read.
fn switch(in_file: bool, read: steam::Switches, said: &[Option<Said>]) -> Told {
    let counts = |s: &Said| match (read, s.at) {
        (steam::Switches::Read(Some(written)), Some(at)) => DateTime::<Utc>::from(written) <= at,
        (steam::Switches::Read(_), None) => false,
        _ => true,
    };
    let last = said.iter().flatten().filter(|s| counts(s)).max_by_key(|s| (s.at.is_none(), s.at)).map(|s| s.on);
    match read {
        // A file written halfway can still have it written down as off.
        steam::Switches::Unknown if in_file || last == Some(true) => Err(Unsure::CantRead),
        _ if last.is_some_and(|on| on != in_file) => Err(Unsure::NotWritten),
        _ => Ok(in_file),
    }
}

/// [`known`] of a game, read now.
fn look(cfg: &AppConfig, link: &StoreLink) -> Known {
    Look::at(steam::root(cfg)).known(link)
}

/// [`look`], for what is done by it ([`Look::patient`]).
fn look_twice(cfg: &AppConfig, link: &StoreLink) -> Known {
    Look::at(steam::root(cfg)).patient().known(link)
}

/// How often what can't be read is read, and how long after each time.
const LOOKS: usize = 4;
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// A test program doesn't wait: nothing writes its files meanwhile.
fn before_looking_again() {
    if !paths::is_test_program() {
        std::thread::sleep(LOOK_AGAIN);
    }
}

/// What `look` finds once everything can be read, or the last time.
fn settled(mut look: impl FnMut() -> Known, mut wait: impl FnMut()) -> Known {
    let mut known = look();
    for _ in 1..LOOKS {
        if !known.unread {
            break;
        }
        wait();
        known = look();
    }
    known
}

/// How games stand with Steam, with one read of what tells it for any number
/// of them.
pub(crate) struct Look {
    root: Option<PathBuf>,
    reports: plugin::Reports,
    /// By account.
    files: HashMap<String, CloudFiles>,
    /// [`Look::by_the_files`].
    steam_closed: bool,
    /// [`Look::patient`].
    patient: bool,
}

impl Look {
    pub(crate) fn at(root: Option<PathBuf>) -> Look {
        Look { root, reports: plugin::Reports::load(), files: HashMap::new(), steam_closed: false, patient: false }
    }

    /// With `closed`, Steam is known to be closed: a plugin that said
    /// something a moment ago is gone too, and Steam's files, which it wrote
    /// as it closed, count.
    fn by_the_files(self, closed: bool) -> Look {
        Look { steam_closed: closed, ..self }
    }

    /// For what is done, or told once, by what is found: Steam may be writing
    /// its files just then, as it does when a game starts, so what can't be
    /// read is read again for a moment ([`settled`]). Not while the settings
    /// are locked: every other program would wait for it.
    pub(crate) fn patient(self) -> Look {
        Look { patient: true, ..self }
    }

    /// [`known`] of a game.
    fn known(&mut self, link: &StoreLink) -> Known {
        if !self.patient {
            return self.known_now(link);
        }
        let mut again = false;
        settled(
            || {
                if std::mem::replace(&mut again, true) {
                    self.files.remove(&link.account);
                    if self.reports.unread() {
                        self.reports = plugin::Reports::load();
                    }
                }
                self.known_now(link)
            },
            before_looking_again,
        )
    }

    fn known_now(&mut self, link: &StoreLink) -> Known {
        let heard = self.heard(link);
        let known = known(self.files_of(link).map(|f| f.app(link.appid)).as_ref(), link, heard.as_ref());
        match self.reports.unread() {
            true => known.unheard(),
            false => known,
        }
    }

    /// Steam is found on this device.
    pub(crate) fn has_steam(&self) -> bool {
        self.root.is_some()
    }

    /// Steam's settings files of the game's account.
    fn files_of(&mut self, link: &StoreLink) -> Option<&CloudFiles> {
        let root = self.root.as_deref()?;
        Some(self.files.entry(link.account.clone()).or_insert_with(|| CloudFiles::read(root, &link.account)))
    }

    /// What a plugin said last about the game.
    fn heard(&self, link: &StoreLink) -> Option<Heard> {
        let heard = self.reports.heard(&link.account, link.appid)?;
        Some(Heard { live: heard.live && !self.steam_closed, ..heard })
    }

    /// Steam itself, through a plugin, last said that Steam Cloud is on, and
    /// said so after it last said that the switch is off
    /// ([`StoreLink::cloud_turned_off_at`]).
    fn said_on(&self, link: &StoreLink) -> bool {
        self.heard(link).is_some_and(|h| h.report.on() && since_off(link, &h.report))
    }

    /// What is shown of a game in the library ([`shown`]); `None` for one
    /// Steam didn't install.
    pub(crate) fn shown(&mut self, game: &GameEntry) -> Option<Shown> {
        let known = self.known(game.store.as_ref()?);
        Some(shown(Some(game), &known))
    }

    /// Whether the launch options of a game Steam installed still go through
    /// the wrapper: as a plugin that still polls read them, else by Steam's
    /// file. `None` when they aren't meant to, and when that can't be told:
    /// what can't be read isn't said to be changed.
    pub(crate) fn wrapper(&mut self, game: &GameEntry) -> Option<WrapperHealth> {
        let link = game.store.as_ref().filter(|l| l.wrapper)?;
        if self.reports.unread() {
            return None;
        }
        let said = self.heard(link).filter(|h| h.live).and_then(|h| h.report.launch_options);
        let options = match said {
            Some(options) => Some(options),
            None => self.files_of(link)?.launch_options(link.appid).ok()?,
        };
        Some(steam::wrapper_health(options.as_deref(), &game.key, &paths::runner_exe()))
    }
}

/// The game's launch options as Steam itself just said (`report`), else from
/// its file. Fails when neither can be read ([`options_in_file`]): they may be
/// the user's own then.
fn options_now(root: Option<&Path>, link: &StoreLink, report: &AppReport) -> Result<Option<String>> {
    match (&report.launch_options, root) {
        (Some(o), _) => Ok(Some(o.clone()).filter(|o| !o.trim().is_empty())),
        (None, Some(root)) => options_in_file(root, link),
        (None, None) => Ok(None),
    }
}

/// The game's launch options in Steam's file, read again for a moment while
/// they can't be read ([`steam::OptionsUnread`]), as with [`Look::patient`].
fn options_in_file(root: &Path, link: &StoreLink) -> Result<Option<String>> {
    let mut read = steam::launch_options(root, &link.account, link.appid);
    for _ in 1..LOOKS {
        if read.is_ok() {
            break;
        }
        before_looking_again();
        read = steam::launch_options(root, &link.account, link.appid);
    }
    read
}

/// Steam itself, live: what a Steam plugin can read and change in it while
/// it runs ([`plugin::Plugin`]; tests have a fake). Every change answers
/// with what Steam says afterwards.
pub trait SteamHands {
    /// The launch options can be set through it (otherwise in Steam's file,
    /// with Steam closed).
    fn sets_launch_options(&self) -> bool;
    fn read(&self, account: &str, appid: u32) -> Result<AppReport>;
    /// Turn the game's own Steam Cloud switch on or off.
    fn set_cloud(&self, account: &str, appid: u32, on: bool) -> Result<AppReport>;
    /// Set the game's launch options (`""`: none).
    fn set_launch_options(&self, account: &str, appid: u32, options: &str) -> Result<AppReport>;
}

// ------------------------------------------------------------- what's here

/// A game Steam installed on this device.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "SteamCloudApp")]
pub struct StoreApp {
    pub appid: u32,
    pub name: String,
    /// Its library entry, once it was added.
    pub key: Option<String>,
    /// How it is set, for the command line. The window goes by `shown`.
    #[ts(skip)]
    pub state: State,
    /// What is shown of it, as on its page ([`StoreStatus::shown`]).
    pub shown: Shown,
    /// How Steam's last cloud sync of it went (`synchronized`, …), for the
    /// command line.
    #[ts(skip)]
    pub sync_state: Option<String>,
    /// Its icon as Steam keeps it ([`crate::steamlibcache`]), filled in by
    /// the app.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub icon: Option<String>,
}

/// The games Steam installed, without its own tools (Proton, runtimes…).
fn games_in(root: &Path) -> Vec<InstalledApp> {
    let mut apps = steam::installed_apps(root);
    apps.retain(|a| !a.is_tool());
    apps
}

/// The games Steam installed, for the account in use, by name.
pub fn apps(cfg: &AppConfig) -> Vec<StoreApp> {
    let Ok((root, account)) = steam_account(cfg) else { return Vec::new() };
    let installed = games_in(&root);
    let mut look = Look::at(Some(root));
    let mut out: Vec<StoreApp> = installed
        .into_iter()
        .map(|a| {
            let entry = entry_of(cfg, &account, a.appid);
            let new = not_added(&account, a.appid);
            let known = look.known(entry.and_then(|g| g.store.as_ref()).unwrap_or(&new));
            StoreApp {
                appid: a.appid,
                name: a.name,
                key: entry.map(|g| g.key.clone()),
                state: entry.map_or(State::Steam, state),
                shown: shown(entry, &known),
                sync_state: known.sync_state,
                icon: None,
            }
        })
        .collect();
    out.sort_by_key(|a| a.name.to_lowercase());
    out
}

/// Who syncs a game Steam installed now, and when nobody does, why. Worked
/// out in one place ([`syncs`]): the window and the panels say this and
/// nothing else, and a sync does the same ([`recheck`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "SteamGameSyncs")]
pub enum Syncs {
    /// Ludonimbus.
    Ludonimbus,
    /// Ludonimbus, but only uploads: whether Steam Cloud is still off can't
    /// be told, so nothing is written into the saves ([`Recheck::CantTell`]).
    UploadsOnly,
    /// Steam Cloud.
    SteamCloud,
    /// Steam Cloud, on again for a game Ludonimbus synced until now: the next
    /// look at it, before anything syncs, makes the game backup only
    /// ([`Recheck::On`]).
    SteamCloudAgain,
    /// Steam Cloud if it is on, else nobody: that can't be told.
    Unsure,
    /// Nobody: a hand-over to Ludonimbus turned Steam Cloud off for the game
    /// and went no further. It is still off, or may be ([`Shown::cloud`]).
    Halfway,
    /// Nobody: Ludonimbus took the game over and doesn't sync it now, and it
    /// wasn't given back to Steam Cloud. Older versions left games like this.
    Stopped,
    /// Nobody: Steam Cloud is off, and Ludonimbus isn't to sync the game.
    Off,
    /// Nobody: the game has no Steam Cloud, and Ludonimbus isn't to sync it.
    NoCloud,
}

/// [`Syncs`] of a game with the library entry `entry` (`None`: not added).
fn syncs(entry: Option<&GameEntry>, known: &Known) -> Syncs {
    let link = entry.and_then(|g| g.store.as_ref());
    let stopped = link.is_some_and(|l| due(l, known) != Some(false));
    let halfway = link.is_some_and(|l| l.cloud_turned_off);
    match (entry.map_or(State::Steam, state), known.cloud) {
        (State::Managed, Cloud::None | Cloud::Off) => Syncs::Ludonimbus,
        (State::Managed, Cloud::Unsure) => Syncs::UploadsOnly,
        (State::Managed, Cloud::On) => Syncs::SteamCloudAgain,
        (_, Cloud::On) => Syncs::SteamCloud,
        (State::Unsynced, Cloud::None | Cloud::Off) if stopped => Syncs::Stopped,
        (State::Steam | State::Backup, Cloud::Off | Cloud::Unsure) if halfway => Syncs::Halfway,
        (_, Cloud::Unsure) => Syncs::Unsure,
        (_, Cloud::Off) => Syncs::Off,
        (_, Cloud::None) => Syncs::NoCloud,
    }
}

/// Which choice of the window's control a game Steam installed is set to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "SteamCloudUse")]
pub enum Use {
    /// 「不备份」 (without Steam Cloud's choices: 「不管」): Ludonimbus does
    /// nothing with it, or it isn't in the library.
    None,
    /// 「备份」.
    Backup,
    /// 「同步」.
    Sync,
    /// None of them: Ludonimbus took it over and doesn't sync it now, and
    /// Steam Cloud is off ([`State::Unsynced`]). Nobody syncs it until the
    /// user chooses.
    Unsynced,
}

/// What is shown of a game Steam installed: worked out in one place
/// ([`shown`]), so that its page ([`StoreStatus`]) and the lists of Steam's
/// games ([`StoreApp`]) show the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "SteamCloudShown")]
pub struct Shown {
    pub now: Use,
    /// Steam Cloud's choices are offered (「不备份」「备份」「同步」), else
    /// 「不管」 and 「同步」. They are for a game that is Steam Cloud's in
    /// Ludonimbus (backup only, whatever its switches say now: 「同步」 takes
    /// it over), for one Ludonimbus lets go of only by giving it back
    /// ([`due`]), and for one whose Steam Cloud is on. Not in the library
    /// yet: when adding it makes it backup only.
    pub cloud_choices: bool,
    pub cloud: Cloud,
    /// [`Cloud::Off`] by the account's switch for every game (the game's own
    /// may be off too): that one is elsewhere in Steam.
    pub all_off: bool,
    /// Why it can't be told, for [`Cloud::Unsure`].
    pub unsure: Option<Unsure>,
    pub syncs: Syncs,
    /// Saves written here from elsewhere may have Steam ask at its next sync
    /// which to keep, and the user is told beforehand: Steam Cloud is on, or
    /// may be. So it may of any game that is Steam Cloud's in Ludonimbus: when
    /// the user turned it on again, Steam's files don't say so yet.
    pub may_ask: bool,
}

/// [`Shown`] of a game with the library entry `entry` (`None`: not added
/// yet). By its state in Ludonimbus first: a switch the user turned, or that
/// it can't be told how one is, changes who syncs the game and what is said
/// of it, never which of the two keeps it.
fn shown(entry: Option<&GameEntry>, known: &Known) -> Shown {
    let link = entry.and_then(|g| g.store.as_ref());
    let gives_back = link.is_some_and(|l| due(l, known) != Some(false));
    let syncs = syncs(entry, known);
    let ours = link.is_some_and(|l| l.mode == StoreMode::Managed);
    Shown {
        now: match entry.map_or(State::Steam, state) {
            State::Steam => Use::None,
            State::Backup => Use::Backup,
            State::Managed => Use::Sync,
            // Steam Cloud on again: it keeps the game, and Ludonimbus does
            // nothing with it. Or the game is left alone (不管).
            State::Unsynced if syncs == Syncs::SteamCloud || !gives_back => Use::None,
            State::Unsynced => Use::Unsynced,
        },
        cloud_choices: match link {
            None => known.keeps(),
            Some(l) => l.mode == StoreMode::Backup || gives_back || known.cloud == Cloud::On,
        },
        cloud: known.cloud,
        all_off: known.cloud == Cloud::Off && known.account == Some(false),
        unsure: known.unsure,
        syncs,
        may_ask: !ours || matches!(known.cloud, Cloud::On | Cloud::Unsure),
    }
}

impl Shown {
    /// Who keeps the saves of `game`, in the words the panels in Steam know
    /// since API 4 (`store` of the local API). A game Ludonimbus took over and
    /// doesn't sync now is `managed` with `autoSync` off, as ever: a panel would
    /// take a word it doesn't know for a game that is synced. What there is to
    /// say of it is its note ([`Shown::note`]). Steam Cloud's once that is on
    /// again: a panel sees that it isn't synced by Ludonimbus, not who does.
    pub fn store(&self, game: &GameEntry) -> &'static str {
        match state(game) {
            State::Steam => "steam",
            State::Backup => "backup",
            State::Unsynced if self.syncs == Syncs::SteamCloud => "steam",
            State::Managed | State::Unsynced => "managed",
        }
    }

    /// What the panels in Steam say of a game Steam installed when it isn't
    /// synced as they would have it: nobody syncs it, or that can't be told, in
    /// one sentence. `None`: nothing to say.
    pub fn note(&self) -> Option<String> {
        let why = self.unsure.map(Unsure::why).unwrap_or_default();
        Some(match self.syncs {
            Syncs::Ludonimbus | Syncs::SteamCloud => return None,
            Syncs::UploadsOnly => crate::tr!(
                "没能确认这个游戏的 Steam 云是否还关着（{why}）。能确认之前只上传，不下载别的设备的新存档",
                "It can't be told whether Steam Cloud is still off for this game ({why}). Until it can, saves are only uploaded; newer ones from other devices aren't downloaded"
            ),
            Syncs::SteamCloudAgain => crate::tr!(
                "这个游戏的 Steam 云又打开了：下次同步时会改成「备份」，由 Steam 云同步",
                "Steam Cloud is on again for this game: at its next sync it goes back to Back up, and Steam Cloud syncs it"
            ),
            Syncs::Unsure => crate::tr!(
                "没能确认这个游戏的 Steam 云是否开着（{why}）。如果关着，现在就没有谁同步它",
                "It can't be told whether Steam Cloud is on for this game ({why}). If it is off, nothing syncs the game now"
            ),
            Syncs::Halfway if self.unsure.is_some() => crate::tr!(
                "可能没有谁同步这个游戏：改成「同步」时停在了一半，没能确认它的 Steam 云是否还关着（{why}）。在 Ludonimbus 的游戏页重新选",
                "Nothing may sync this game: switching it to Sync stopped halfway, and it can't be told whether Steam Cloud is still off for it ({why}). Choose again on its page in Ludonimbus"
            ),
            Syncs::Halfway => crate::tr!(
                "现在没有谁同步这个游戏：改成「同步」时停在了一半，它的 Steam 云已经关掉。在 Ludonimbus 的游戏页重新选",
                "Nothing syncs this game now: switching it to Sync stopped halfway, and Steam Cloud is off for it. Choose again on its page in Ludonimbus"
            ),
            Syncs::Stopped => crate::tr!(
                "现在没有谁同步这个游戏：Ludonimbus 没在同步，Steam 云也没有。在 Ludonimbus 的游戏页重新选",
                "Nothing syncs this game now: neither Ludonimbus nor Steam Cloud. Choose again on its page in Ludonimbus"
            ),
            Syncs::Off if self.all_off => crate::tr!(
                "现在没有谁同步这个游戏：Steam 云对所有游戏都关着，Ludonimbus 也没在同步它",
                "Nothing syncs this game now: Steam Cloud is off for all games, and Ludonimbus doesn't sync this one"
            ),
            Syncs::Off => crate::tr!(
                "现在没有谁同步这个游戏：它的 Steam 云关着，Ludonimbus 也没在同步它",
                "Nothing syncs this game now: Steam Cloud is off for it, and Ludonimbus doesn't sync it"
            ),
            Syncs::NoCloud => crate::tr!(
                "现在没有谁同步这个游戏：它没有 Steam 云，Ludonimbus 也没在同步它",
                "Nothing syncs this game now: it has no Steam Cloud, and Ludonimbus doesn't sync it"
            ),
        })
    }
}

/// What has to be done first for a choice of the window's control to be what
/// happens to the game from then on ([`firsts`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "SteamUseFirst")]
pub enum First {
    /// Ludonimbus takes it over from Steam Cloud ([`take_over`]).
    TakeOver,
    /// It is given back to Steam Cloud ([`hand_back`]).
    GiveBack,
}

/// [`First`] for each of the choices. `None`: only whether its entry backs up
/// or syncs by itself is set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "SteamUseFirsts")]
pub struct Firsts {
    pub none: Option<First>,
    pub backup: Option<First>,
    pub sync: Option<First>,
}

/// - 「同步」 of a game that is Steam Cloud's in Ludonimbus takes it over: only
///   turning its auto-sync on would leave it backup only, with nobody syncing
///   it. So does one of Ludonimbus's whose Steam Cloud is on. Any other is
///   Ludonimbus's already.
/// - 「备份」 and 「不备份」 of a game Ludonimbus keeps, or whose Steam Cloud is
///   off for its sake, or may be ([`due`]), give it back to Steam Cloud first,
///   so that nobody syncing it isn't what is left (#327, #344). A game
///   without Steam Cloud's choices is left as it is (不管).
fn firsts(link: &StoreLink, shown: &Shown, due: Option<bool>) -> Firsts {
    let ours = link.mode == StoreMode::Managed;
    let gives_back = due != Some(false);
    Firsts {
        none: (gives_back || (ours && shown.cloud_choices)).then_some(First::GiveBack),
        backup: (gives_back || ours).then_some(First::GiveBack),
        sync: (!ours || shown.cloud == Cloud::On).then_some(First::TakeOver),
    }
}

/// What becomes of Steam Cloud when a game leaves the library
/// ([`cloud_back`]), as the user is asked to confirm that.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "SteamCloudLeaving")]
pub enum Leaving {
    /// Nothing to say: it is on, or the game has none.
    AsItIs,
    /// It is off for Ludonimbus's sake, or may still be: the Steam plugin
    /// turns it on again.
    TurnsOn,
    /// The same without a plugin: the user turns it on in Steam, or nobody
    /// syncs the game.
    TurnOn,
    /// It is off, or may be, and whether for Ludonimbus's sake can't be told
    /// just now: that is looked at again as the game leaves, and then the
    /// plugin turns it on.
    LooksAgain,
    /// The same without a plugin: the user knows whose sake it is off for.
    MaybeOurs,
    /// The user turned it off: it stays off, and nobody syncs the game.
    StaysOff,
    /// It is off for every game, by the account's switch: only the user turns
    /// that on.
    AllOff,
    /// Whether it is on can't be told, and no plugin looks: the user does.
    Look,
}

/// [`Leaving`], with a Steam plugin that can turn the switch (`hands`) or
/// without. The same as [`cloud_back`] does.
fn leaving(due: Option<bool>, known: &Known, hands: bool) -> Leaving {
    match (known.cloud, due) {
        (Cloud::None | Cloud::On, _) => Leaving::AsItIs,
        (Cloud::Off, _) if known.account == Some(false) => Leaving::AllOff,
        (_, Some(true)) if hands => Leaving::TurnsOn,
        (_, None) if hands => Leaving::LooksAgain,
        (Cloud::Unsure, _) => Leaving::Look,
        (Cloud::Off, Some(true)) => Leaving::TurnOn,
        (Cloud::Off, None) => Leaving::MaybeOurs,
        (Cloud::Off, Some(false)) => Leaving::StaysOff,
    }
}

/// How a game Steam installed stands with Steam and Ludonimbus.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "SteamCloudStatus")]
pub struct StoreStatus {
    /// How it is set, for the command line. The window goes by `shown`.
    #[ts(skip)]
    pub mode: State,
    pub shown: Shown,
    pub first: Firsts,
    /// Steam is done with its last sync of the game with Steam Cloud, which
    /// taking it over waits for ([`take_over`]). `None`: it isn't waited for,
    /// Steam Cloud doesn't keep the game's saves.
    pub synced: Option<bool>,
    /// The account's Steam Cloud switch for every game: on, off or
    /// [`Cloud::Unsure`].
    pub account: Cloud,
    /// Giving the game back to Steam Cloud has the Steam plugin turn its
    /// switch on: the user is asked first.
    pub turns_on: bool,
    pub leaving: Leaving,
    pub steam_running: bool,
    /// Whether its launch options still go through the wrapper; `None` when
    /// they aren't meant to.
    pub wrapper: Option<WrapperHealth>,
    /// A Steam plugin connected to this program can change Steam's settings
    /// of the game: what it can do. `None` without one (or an older plugin).
    pub plugin: Option<Caps>,
    /// What Steam's settings say, for the command line. The window goes by
    /// what follows from it.
    #[serde(flatten)]
    #[ts(skip)]
    pub settings: Settings,
}

/// Steam's settings of Steam Cloud and a game, in [`StoreStatus`]: a switch
/// that can't be told counts as on.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub sync_state: Option<String>,
    /// Steam's last cloud sync of the game left nothing behind.
    pub synchronized: bool,
    pub cloud_enabled: bool,
    /// Steam Cloud keeps its saves.
    pub cloud_used: bool,
    /// The account's switch for every game.
    pub global_enabled: bool,
}

pub fn status(cfg: &AppConfig, game: &GameEntry) -> Result<StoreStatus> {
    let link = store_link(game)?;
    let mut look = Look::at(steam::root(cfg));
    let known = look.known(link);
    let wrapper = look.wrapper(game);
    let plugin = plugin::connected(&link.account);
    let hands = plugin.is_some_and(|p| p.cloud);
    let shown = shown(Some(game), &known);
    let due = due(link, &known);
    Ok(StoreStatus {
        mode: state(game),
        shown,
        first: firsts(link, &shown, due),
        synced: known.synced,
        account: match known.account {
            Some(true) => Cloud::On,
            Some(false) => Cloud::Off,
            None => Cloud::Unsure,
        },
        turns_on: hands && known.cloud != Cloud::None && known.own != Some(true),
        leaving: leaving(due, &known, hands),
        steam_running: steam::is_running(),
        wrapper,
        plugin,
        settings: Settings {
            synchronized: known.synchronized,
            cloud_enabled: known.own != Some(false),
            cloud_used: known.keeps(),
            global_enabled: known.account != Some(false),
            sync_state: known.sync_state,
        },
    })
}

/// Whether Steam Cloud, when it is off for a game, is off for Ludonimbus's
/// sake, and goes on again when Ludonimbus lets go of the game
/// ([`cloud_back`]): noted when it was taken over or a hand-over turned the
/// switch off ([`StoreLink::cloud_turned_off`]). A managed game an older
/// version took over has no note: that Steam synced it with Steam Cloud on
/// this device counts for that ([`steam::AppCloud::synced_here`]). Not a game
/// managed from the start because Steam never synced it here, though the user
/// may have turned its switch off.
///
/// `None` when that can't be told: a managed game with no note while Steam's
/// files that would say can't be read (Steam may be writing them) or aren't
/// found. Not guessed then: turning Steam Cloud on against the user's own
/// switch could have Steam put older saves from its cloud in place of the
/// ones here.
fn due(link: &StoreLink, known: &Known) -> Option<bool> {
    if link.cloud_turned_off {
        return Some(true);
    }
    if link.mode != StoreMode::Managed {
        return Some(false);
    }
    known.synced_here
}

/// Steam Cloud is, or may be, off for the game for Ludonimbus's sake
/// ([`due`]): Ludonimbus doesn't just stop syncing it ([`may_stop_syncing`]),
/// it is given back first ([`Firsts`]).
pub fn gives_cloud_back(cfg: &AppConfig, game: &GameEntry) -> bool {
    game.store.as_ref().is_some_and(|link| due(link, &look(cfg, link)) != Some(false))
}

/// Whether Ludonimbus may stop syncing a game by turning its `auto_sync`
/// off. Not a game it syncs whose Steam Cloud is off for its sake, or may be
/// ([`due`]): nobody would sync it (#327). That one is given back to Steam
/// Cloud first ([`hand_back`]), as the window does; a game without Steam
/// Cloud may be left alone. When whose sake it is off for can't be told just
/// now, the refusal says so, not that it is for Ludonimbus's.
pub fn may_stop_syncing(cfg: &AppConfig, game: &GameEntry) -> Result<()> {
    let Some(link) = game.store.as_ref().filter(|_| state(game) == State::Managed) else { return Ok(()) };
    let known = look(cfg, link);
    match due(link, &known) {
        Some(false) => Ok(()),
        Some(true) => bail!(crate::tr!(
            "「{}」的 Steam 云存档是为 Ludonimbus 关掉的：先把它交还给 Steam 云（选「备份」或「不备份」），不然没有谁同步它",
            "Steam Cloud is off for \"{}\" for Ludonimbus's sake: give it back to Steam Cloud first (Back up or Don't back up), or nothing syncs it",
            game.name
        )),
        None => {
            let why = not_seen(&known).why();
            bail!(crate::tr!(
                "「{}」的 Steam 云存档可能是为 Ludonimbus 关掉的，暂时无法确认（{why}）：先把它交还给 Steam 云（选「备份」或「不备份」），不然可能没有谁同步它",
                "Steam Cloud may be off for \"{}\" for Ludonimbus's sake, which can't be told just now ({why}): give it back to Steam Cloud first (Back up or Don't back up), or nothing may sync it",
                game.name
            ))
        }
    }
}

/// Why Steam's files don't show whether Steam synced a game here
/// ([`Known::synced_here`]).
fn not_seen(known: &Known) -> Unsure {
    match known.unsure {
        Some(Unsure::NoSteam) => Unsure::NoSteam,
        _ => Unsure::CantRead,
    }
}

/// What became of Steam Cloud for a game Steam installed as Ludonimbus let
/// go of it ([`cloud_back`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "SteamCloudBack")]
pub enum CloudBack {
    /// Nothing to turn: it is on, the game has none, or it isn't off for
    /// Ludonimbus's sake.
    AsItWas,
    /// Steam turned it on again. Should Steam ask which saves to keep, the
    /// ones on this device are the newest.
    On,
    /// Still off, or not known to be on: no Steam plugin turned it on, or
    /// Steam didn't. The user looks in Steam and turns it on, or nothing
    /// keeps the saves.
    Off,
    /// Off, or not known to be on, and whether for Ludonimbus's sake can't be
    /// told just now ([`due`]): nothing is turned, the user may have turned it
    /// off. They look in Steam, and turn it on if it was turned off for
    /// Ludonimbus.
    Unsure,
    /// It is off for every game, by the account's switch, which only the user
    /// turns: until then nothing keeps the saves.
    AllOff,
}

/// Steam Cloud on again for a game that leaves the library while it is off
/// for Ludonimbus's sake ([`due`]): through the Steam plugin of its account
/// (`hands`), which reads the switch first (it is a toggle). Only the game's
/// own switch, as a hand-back turns it. Without a plugin nothing is turned:
/// the user was told so before ([`Leaving`]). Nor when it can't be told
/// whether it is off for Ludonimbus's sake: the plugin only reads the switch
/// then ([`CloudBack::Unsure`]).
pub fn cloud_back(cfg: &AppConfig, game: &GameEntry, hands: HandsFor) -> CloudBack {
    let Some(link) = game.store.as_ref() else { return CloudBack::AsItWas };
    let mut now = look_twice(cfg, link);
    let due = due(link, &now);
    if due == Some(false) {
        return CloudBack::AsItWas;
    }
    // Steam itself, when it can be asked, knows better than its files.
    let hands = hands(&link.account).and_then(|h| match h.read(&link.account, link.appid) {
        Ok(report) => {
            let files = steam::root(cfg).map(|r| steam::app_cloud(&r, &link.account, link.appid));
            now = known(files.as_ref(), link, Some(&Heard { report, live: true }));
            Some(h)
        }
        Err(e) => {
            log(format!("{}: Steam Cloud can't be turned on again: {e:#}", game.key));
            None
        }
    });
    if matches!(now.cloud, Cloud::None | Cloud::On) {
        return CloudBack::AsItWas;
    }
    let all_off = now.account == Some(false);
    if now.own == Some(true) && all_off {
        return CloudBack::AllOff;
    }
    if due.is_none() {
        log(format!("{}: Steam Cloud is off, or may be, and whether for Ludonimbus's sake can't be told (Steam's files can't be read just now): not turned on as the game leaves the library; the user is asked to look", game.key));
        return CloudBack::Unsure;
    }
    match hands {
        Some(hands) if cloud_on_again(hands.as_ref(), &game.key, link) => {
            log(format!("{}: Steam turned Steam Cloud on again for the game, as it leaves the library", game.key));
            if all_off {
                CloudBack::AllOff
            } else {
                CloudBack::On
            }
        }
        None if all_off => CloudBack::AllOff,
        _ => CloudBack::Off,
    }
}

/// For the local API, in [`steam::Health`]'s words: whether the launch
/// options of a game Steam installed still go through the wrapper ("ok",
/// "missing", "changed", "runnerMoved"). "ok" when they aren't meant to.
pub fn wrapper_word(cfg: &AppConfig, game: &GameEntry) -> &'static str {
    match Look::at(steam::root(cfg)).wrapper(game) {
        None | Some(WrapperHealth::Ok) => "ok",
        Some(WrapperHealth::Missing) => "missing",
        Some(WrapperHealth::Changed) => "changed",
        Some(WrapperHealth::RunnerMoved) => "runnerMoved",
    }
}

// ------------------------------------------------------------------ adding

/// What a batch did for one game.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "SteamCloudDone")]
pub struct Done {
    pub appid: u32,
    /// Its library entry, when there is one.
    pub key: Option<String>,
    pub error: Option<String>,
    /// It wasn't added because nothing knows where its saves are: the user
    /// can say where ([`found`]).
    pub saves_unknown: bool,
}

impl Done {
    fn of(appid: u32, key: Option<String>, result: Result<GameEntry>) -> Done {
        match result {
            Ok(g) => Done { appid, key: Some(g.key), error: None, saves_unknown: false },
            Err(e) => Done { appid, key, error: Some(format!("{e:#}")), saves_unknown: e.is::<SavesUnknown>() },
        }
    }
}

/// Nothing knows where a game keeps its saves.
#[derive(Debug)]
struct SavesUnknown(String);

impl std::fmt::Display for SavesUnknown {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SavesUnknown {}

/// The Ludusavi titles of games Steam installed, by app id: by the ids in
/// Ludusavi's manifest first, then by name (one run of Ludusavi for all).
fn titles(apps: &[&InstalledApp]) -> HashMap<u32, String> {
    let ids: HashSet<u32> = apps.iter().map(|a| a.appid).collect();
    let mut out = ludusavi::titles_by_steam_id(&ids);
    let rest: Vec<&&InstalledApp> = apps.iter().filter(|a| !out.contains_key(&a.appid)).collect();
    let names: Vec<String> = rest.iter().map(|a| a.name.clone()).collect();
    if let Ok(found) = ludusavi::find_titles(&names) {
        for (a, t) in rest.iter().zip(found) {
            if let Some(t) = t {
                out.insert(a.appid, t);
            }
        }
    }
    out
}

fn not_installed(appid: u32) -> anyhow::Error {
    anyhow!(crate::tr!("Steam 里没有装这个游戏（{appid}）", "This game ({appid}) isn't installed in Steam"))
}

fn installed(root: &std::path::Path, appid: u32) -> Result<InstalledApp> {
    steam::installed_apps(root).into_iter().find(|a| a.appid == appid).ok_or_else(|| not_installed(appid))
}

/// Add the game `appid` that Steam installed for `account` to the library:
/// backup only when Steam Cloud keeps it (Steam's files say so, or the
/// caller knows, `kept_by_steam`: a scan found its saves in Steam's cloud
/// folder), managed otherwise. Where its saves are: what the user chose
/// (`choice.saves`), else a built-in rule that knows its program or its
/// app id ([`crate::steamrules`]), else Ludusavi's database (`choice.ludusavi_title`, else by its app id, then
/// by its name), else the folders Steam syncs for the game, as it notes
/// them or as its developer set them up ([`steam_saves`]). Those go before
/// Ludusavi's database when its rules name none of them (another edition of
/// the game, saving elsewhere). Fails when none of them knows.
pub fn add(cfg: &AppConfig, account: &str, appid: u32, choice: FoundChoice, kept_by_steam: bool) -> Result<GameEntry> {
    add_as(cfg, account, appid, choice, kept_by_steam, None).map(games::added)
}

/// [`add`] under the key its saves have in the cloud (`key`). Save locations
/// from Ludusavi's database aren't worked out yet ([`games::added`]).
pub fn add_as(cfg: &AppConfig, account: &str, appid: u32, choice: FoundChoice, kept_by_steam: bool, key: Option<&str>) -> Result<GameEntry> {
    let root = steam_root(cfg)?;
    let app = installed(&root, appid)?;
    let title = match &choice.ludusavi_title {
        Some(t) => Some(t.clone()),
        None if choice.saves.is_empty() => titles(&[&app]).remove(&appid),
        None => None,
    };
    let known = ludusavi::game_files(&title.iter().cloned().collect());
    insert(&root, account, &app, title, choice, mode_for(&root, account, appid, kept_by_steam), &known, key)
}

/// The game `appid`, when Steam installed it here. `None` for Steam's own tools.
pub fn installed_game(cfg: &AppConfig, appid: u32) -> Option<InstalledApp> {
    installed(&steam_root(cfg).ok()?, appid).ok().filter(|a| !a.is_tool())
}

/// The game `appid` Steam installed ([`installed_game`]) as a result to add
/// like a scanned one, with its program and folder: to look for saves
/// nothing knows.
pub fn found(cfg: &AppConfig, appid: u32) -> Option<discover::Found> {
    let app = installed_game(cfg, appid)?;
    Some(discover::Found {
        id: format!("steam:{appid}"),
        match_key: discover::match_key(&app.name),
        source: "steam".into(),
        platform: Some("steam".into()),
        install_store: Some("steam".into()),
        exe: discover::pick_exe(&app.install_dir).map(|e| e.to_string_lossy().into_owned()),
        install: Some(app.install_dir.to_string_lossy().into_owned()),
        name: app.name,
        store_game: true,
        store_appid: Some(appid),
        ..Default::default()
    })
}

/// Where Steam Cloud keeps a game's files on this device, as Steam noted
/// them and as its developer set them up ([`crate::autocloud`]).
#[derive(Debug, Default)]
struct SteamSaves {
    /// Steam's own folder, when it noted files there, as a save pattern.
    own: Vec<String>,
    /// The folders of the files noted that Auto-Cloud syncs, as save
    /// patterns.
    noted: Vec<String>,
    /// Those files, as a scan names them (`home/Saved Games/…`).
    noted_files: Vec<String>,
    /// The folders set up for Auto-Cloud, as save patterns.
    declared: Vec<String>,
    /// A file each of those would hold, as a scan names it.
    declared_files: Vec<String>,
}

impl SteamSaves {
    /// Where the game saves, by what Steam says: Steam's own folder, and
    /// what is set up for Auto-Cloud (the same on every device). A file
    /// noted elsewhere counts too.
    fn patterns(&self) -> Vec<String> {
        let mut all = self.own.clone();
        all.extend(self.declared.iter().cloned());
        if !self.noted_files.iter().all(|f| snapshot::covers(&self.declared, f)) {
            all.extend(self.noted.iter().cloned());
        }
        ludusavi::tidy(all)
    }

    /// [`SteamSaves::patterns`], when they go before `title` (Ludusavi's
    /// title for the game `probe`, with its entry in the database), or there
    /// is none.
    ///
    /// Files that are here and that Auto-Cloud syncs prove where the game
    /// saves: a title whose rules name none of them is another edition's.
    /// Without any file yet, only a title the database has for another app
    /// id gives way, and not one the user chose (`chosen`).
    fn instead_of(&self, probe: &GameEntry, title: Option<(&str, Option<&ludusavi::GameFiles>)>, chosen: bool) -> Option<Vec<String>> {
        let patterns = self.patterns();
        if patterns.is_empty() {
            return None;
        }
        let Some((title, known)) = title else { return Some(patterns) };
        let mut here = self.noted_files.clone();
        if here.is_empty() && !self.declared.is_empty() {
            let probe = GameEntry { saves: self.declared.clone(), exclude: without_marker(&self.declared), ..probe.clone() };
            here = snapshot::scan_own(&probe).map(|(files, _)| files.into_iter().map(|f| f.logical).collect()).unwrap_or_default();
        }
        let names_any = |files: &[String]| ludusavi_names_any(probe, title, known, files);
        let another = match here.is_empty() {
            false => !names_any(&here),
            true => !chosen && known.is_none_or(|k| k.steam_id != probe.store.as_ref().map(|s| s.appid)) && !names_any(&self.declared_files),
        };
        another.then_some(patterns)
    }
}

/// The folders Steam Cloud syncs for the game `probe` (Steam installed it,
/// Steam's folder is `root`): Auto-Cloud's (Saved Games, Documents,
/// AppData, the game folder…) and Steam's own. Empty when Steam knows of
/// none.
fn steam_saves(root: &Path, probe: &GameEntry) -> SteamSaves {
    let Some(link) = &probe.store else { return SteamSaves::default() };
    let app_dir = root.join("userdata").join(&link.account).join(link.appid.to_string());
    // A Windows game under Proton writes into its prefix's user folders.
    let places = match crate::spec::proton_prefix(probe) {
        Some(pfx) => crate::savefind::hints::Places::windows(&pfx.join("drive_c").join("users").join("steamuser")),
        None => crate::savefind::hints::Places::here(),
    };
    let install = crate::spec::install_dir(probe);
    let Ok(roots) = crate::spec::resolve_roots(probe, &crate::spec::effective(probe)) else { return SteamSaves::default() };
    let (own, noted): (Vec<_>, Vec<_>) =
        crate::autocloud::folders(&app_dir, &places, install.as_deref()).into_iter().partition(|f| f.root == crate::autocloud::STEAM_FOLDER);
    let declared = crate::appinfo::cloud(root, link.appid).map(|c| crate::autocloud::declared(&c, &link.account, &places, install.as_deref()));
    let (declared, samples): (Vec<_>, Vec<_>) = declared.unwrap_or_default().into_iter().unzip();
    let patterns = |folders: &[crate::autocloud::Folder]| ludusavi::tidy(folders.iter().map(|f| crate::autocloud::pattern(f, &roots)).collect());
    SteamSaves {
        own: patterns(&own),
        noted: patterns(&noted),
        noted_files: crate::autocloud::files(&app_dir, &places, install.as_deref())
            .iter()
            .filter(|(root, _)| *root != crate::autocloud::STEAM_FOLDER)
            .map(|(_, f)| crate::spec::tokenize(f, &roots))
            .collect(),
        declared: patterns(&declared),
        declared_files: samples.iter().map(|f| crate::spec::tokenize(f, &roots)).collect(),
    }
}

/// What to leave out of `patterns` that take in all of a folder Auto-Cloud
/// syncs: the file Steam marks it with. It is there before the game ever
/// saved, and a device with nothing else has no saves.
fn without_marker(patterns: &[String]) -> Vec<String> {
    patterns.iter().filter(|p| p.ends_with("/**") && !p.starts_with("{steamuser}")).map(|p| format!("{p}/steam_autocloud.vdf")).collect()
}

/// Whether Ludusavi's rules for `title` (`files`: its entry in the
/// database) are for this edition of the game `probe`: they name the
/// folder of one of the files Auto-Cloud syncs for it (`steam`), or it
/// syncs none (a scan of Ludusavi's looks in Steam's own folder of every
/// Steam game, whatever its rules say).
fn ludusavi_names_any(probe: &GameEntry, title: &str, files: Option<&ludusavi::GameFiles>, steam: &[String]) -> bool {
    if steam.is_empty() {
        return true;
    }
    let Some(files) = files else { return false };
    let Ok(roots) = crate::spec::resolve_roots(probe, &crate::spec::effective(probe)) else { return true };
    let patterns = ludusavi::save_patterns(files, title, &ludusavi::Places::of(probe, roots, ludusavi::stores()));
    steam.iter().any(|f| snapshot::covers(&patterns, f))
}

/// The state a game Steam installed is added in: backup only when Steam
/// Cloud keeps its saves, or may ([`Known::keeps`]), or something else says
/// so (`kept_by_steam`). Otherwise there is nothing to take over from, and it
/// syncs like any game that isn't Steam's. What the window offers before it
/// is added goes by the same ([`shown`]).
fn mode_for(root: &std::path::Path, account: &str, appid: u32, kept_by_steam: bool) -> StoreMode {
    if kept_by_steam || steam_keeps(Some(root), account, appid) {
        StoreMode::Backup
    } else {
        StoreMode::Managed
    }
}

/// [`Known::keeps`] of the game `appid`, not in the library yet.
fn steam_keeps(root: Option<&Path>, account: &str, appid: u32) -> bool {
    Look::at(root.map(Path::to_path_buf)).patient().known(&not_added(account, appid)).keeps()
}

/// Make the library entry for a game Steam installed and put it in the
/// configuration (where its saves are: see [`add`]; `known` holds the
/// entries of Ludusavi's database for the titles). Its program is the one in
/// its folder that looks most like the game: the background knows it is
/// running by its name. `key`: the one its saves have in the cloud.
fn insert(
    root: &Path,
    account: &str,
    app: &InstalledApp,
    title: Option<String>,
    choice: FoundChoice,
    mode: StoreMode,
    known: &HashMap<String, ludusavi::GameFiles>,
    key: Option<&str>,
) -> Result<GameEntry> {
    let name = Some(choice.name.trim()).filter(|n| !n.is_empty()).map(str::to_string).unwrap_or_else(|| app.name.clone());
    let exe = choice.exe.clone().or_else(|| discover::pick_exe(&app.install_dir));
    let rec = exe.as_deref().filter(|_| choice.saves.is_empty()).and_then(|e| games::recognize(e, "", None));
    let mut saves = if choice.saves.is_empty() { rec.as_ref().map(games::Recognized::saves).unwrap_or_default() } else { choice.saves.clone() };
    let mut title = title.filter(|_| rec.is_none() && saves.is_empty());
    let mut exclude = Vec::new();
    // A rule for this very app, unless the user chose.
    let rule = crate::steamrules::of(app.appid).filter(|_| rec.is_none() && saves.is_empty() && choice.ludusavi_title.is_none());
    if let Some(r) = rule {
        (saves, exclude) = (r.saves.clone(), r.exclude.clone());
        title = r.ludusavi.clone().filter(|_| r.saves.is_empty());
    }
    if rule.is_none() && rec.is_none() && saves.is_empty() {
        let link = StoreLink { account: account.to_string(), appid: app.appid, mode, ..StoreLink::default() };
        let probe = GameEntry { exe: exe.clone(), install: Some(app.install_dir.clone()), store: Some(link), ..Default::default() };
        let by_steam = steam_saves(root, &probe).instead_of(&probe, title.as_deref().map(|t| (t, known.get(t))), choice.ludusavi_title.is_some());
        if let Some(patterns) = by_steam {
            if let Some(t) = title.take() {
                log(format!("{} ({}): Ludusavi's database names none of the folders Steam Cloud syncs for \"{t}\"; going by Steam's", app.appid, app.name));
            }
            log(format!("{} ({}): where Steam Cloud keeps its files: {}", app.appid, app.name, patterns.join(", ")));
            exclude = without_marker(&patterns);
            saves = patterns;
        }
    }
    if rec.is_none() && saves.is_empty() && title.is_none() {
        return Err(anyhow::Error::new(SavesUnknown(crate::tr!(
            "还不知道「{name}」的存档在哪里，请先指定存档位置",
            "It's not known yet where \"{name}\" keeps its saves. Choose the save location first"
        ))));
    }
    let adapter = rec.as_ref().map(|r| r.adapter);
    config::update(|cfg| {
        if let Some(g) = entry_of(cfg, account, app.appid) {
            bail!(crate::tr!("「{}」已经添加过了", "\"{}\" is already added", g.name));
        }
        if let Some(a) = adapter {
            games::check_emulator_overlap(cfg, a, &saves)?;
        }
        let mut entry = GameEntry {
            name: name.clone(),
            adapter: adapter.map(|a| a.key.clone()),
            exe: exe.clone(),
            // A rule says what `{install}` is; otherwise the game's folder.
            install: match &rec {
                Some(r) => r.install.clone(),
                None => Some(app.install_dir.clone()),
            },
            saves: saves.clone(),
            exclude: exclude.clone(),
            ludusavi_title: title.clone(),
            store: Some(StoreLink { account: account.to_string(), appid: app.appid, mode, ..StoreLink::default() }),
            auto_sync: true,
            ..Default::default()
        };
        let base = adapter.filter(|a| !a.is_emulator()).map(|a| a.key.clone()).unwrap_or_else(|| games::slugify(&name));
        entry.key = match key {
            Some(k) if cfg.game(k).is_none() => k.to_string(),
            Some(k) => bail!(crate::tr!("本机已经有一个 id 为 {k} 的游戏", "This PC already has a game with id {k}")),
            None => games::free_key(cfg, &base, &entry),
        };
        cfg.games.push(entry.clone());
        let how = if mode == StoreMode::Managed { "managed (Steam Cloud doesn't keep it)" } else { "backup only" };
        log(format!("{}: added the Steam game {} ({}), {how}", entry.key, app.appid, entry.name));
        Ok(entry)
    })
}

/// Add several games Steam installed for the account in use (as [`add`]
/// does), with one look at Ludusavi's database for all of them.
pub fn add_many(cfg: &AppConfig, appids: &[u32]) -> Vec<Done> {
    let (root, account) = match steam_account(cfg) {
        Ok(x) => x,
        Err(e) => return appids.iter().map(|&appid| Done { appid, key: None, error: Some(format!("{e:#}")), saves_unknown: false }).collect(),
    };
    let all = steam::installed_apps(&root);
    let wanted: Vec<&InstalledApp> = all.iter().filter(|a| appids.contains(&a.appid)).collect();
    let mut titles = titles(&wanted);
    let known = ludusavi::game_files(&titles.values().cloned().collect());
    let done = appids
        .iter()
        .map(|&appid| {
            let result = match all.iter().find(|a| a.appid == appid) {
                Some(app) => insert(&root, &account, app, titles.remove(&appid), FoundChoice::default(), mode_for(&root, &account, appid, false), &known, None),
                None => Err(not_installed(appid)),
            };
            Done::of(appid, None, result)
        })
        .collect();
    // The save locations of all of them, with one read of Ludusavi's database.
    if let Err(e) = games::refresh_ludusavi_saves(None) {
        log(format!("no save locations from Ludusavi's database yet: {e:#}"));
    }
    done
}

/// Every game Steam installed that isn't in the library yet ("all backup
/// only": nothing can go wrong with it; the ones Steam Cloud doesn't keep
/// are managed, as in [`add`]). The ones whose save location isn't known
/// are reported.
pub fn backup_all(cfg: &AppConfig) -> Vec<Done> {
    let Ok((root, account)) = steam_account(cfg) else { return Vec::new() };
    let new: Vec<u32> = games_in(&root).iter().filter(|a| entry_of(cfg, &account, a.appid).is_none()).map(|a| a.appid).collect();
    add_many(cfg, &new)
}

/// Remember the games Steam has installed now as seen: turning on backing
/// up new ones by themselves ([`backup_new`]) leaves these to the user.
pub fn mark_installed_seen(cfg: &AppConfig) -> Result<()> {
    let (root, _) = steam_account(cfg)?;
    let ids: Vec<u32> = steam::installed_apps(&root).iter().map(|a| a.appid).collect();
    state::update(|s| s.steam_seen.extend(ids))
}

/// The games to back up by themselves: installed, never seen before, and
/// not in the library.
fn fresh(installed: &[u32], seen: &std::collections::BTreeSet<u32>, added: impl Fn(u32) -> bool) -> Vec<u32> {
    installed.iter().copied().filter(|id| !seen.contains(id) && !added(*id)).collect()
}

/// With "back up games Steam installs from now on" on
/// ([`AppConfig::steam_auto_backup`]): add the games Steam installed since
/// the last look, backup only (as [`add_many`]), and remember them as seen,
/// added or not (one whose save location isn't known is left to the user).
/// Reads Steam's app manifests only; nothing when the setting is off.
pub fn backup_new(cfg: &AppConfig) -> Vec<Done> {
    if !cfg.steam_auto_backup {
        return Vec::new();
    }
    let Ok((root, account)) = steam_account(cfg) else { return Vec::new() };
    let installed: Vec<u32> = games_in(&root).iter().map(|a| a.appid).collect();
    let seen = state::load().steam_seen;
    let new = fresh(&installed, &seen, |id| entry_of(cfg, &account, id).is_some());
    if let Err(e) = state::update(|s| s.steam_seen.extend(installed.iter().copied())) {
        log(format!("can't remember the Steam games seen: {e:#}"));
    }
    if new.is_empty() {
        return Vec::new();
    }
    let done = add_many(cfg, &new);
    for d in &done {
        match &d.error {
            None => log(format!("{}: newly installed in Steam, backed up by itself", d.appid)),
            Some(e) => log(format!("{}: newly installed in Steam, not backed up: {e}", d.appid)),
        }
    }
    done
}

// ---------------------------------------------------------- taking over

/// What the kept version of the saves before a take-over is called.
fn before_take_over() -> String {
    crate::tr!("接管前", "Before taking over from Steam Cloud")
}

/// Step 4 of [`take_over`]: the saves as they are now are a kept version in
/// the cloud. One with the same content is kept instead of uploading again.
/// Fails unless the cloud has it; as a rule no version of them waits for the
/// cloud then ([`sync::backup_while`]). Once the user changed the game
/// ([`look_again`]) nothing more goes there: what was sent can't be taken
/// back. That is what this fails with then, also when something else went
/// wrong.
fn keep_before(ctx: &Ctx, game: &GameEntry) -> Result<()> {
    let kept = keep_now(ctx, game);
    look_again(game)?;
    kept
}

fn keep_now(ctx: &Ctx, game: &GameEntry) -> Result<()> {
    let local = snapshot::local_state(game)?;
    if local.is_empty() {
        log(format!("{}: no saves yet, nothing to keep before taking over", game.key));
        return Ok(());
    }
    // Reached, or nothing is changed.
    ctx.cloud()?.list_snapshots(&game.key)?;
    match sync::backup_while(ctx, game, &before_take_over(), &|| look_again(game)) {
        Ok(Outcome::Uploaded { id }) => {
            log(format!("{}: kept {id} before taking over", game.key));
            Ok(())
        }
        Ok(other) => bail!("{other:?}"),
        Err(e) if sync::must_wait(&e) || crate::pause::is_paused_error(&e) => bail!(crate::tr!(
            "接管前要先把现在的存档保存到云端，但现在连不上云盘：{e:#}",
            "Before taking over, the saves as they are now have to be in the cloud, and it can't be reached: {e:#}"
        )),
        Err(e) => Err(e),
    }
}

/// The user changed the game while it was being handed over: its backup was
/// turned off, 「同步」 was taken back, or it was removed. What they set
/// counts, and Steam is put back as it was before.
#[derive(Debug)]
pub struct ChangedMeanwhile {
    pub game: String,
    /// Steam Cloud had been turned off by then, and couldn't be turned on
    /// again: the user has to, or nothing keeps the saves.
    pub cloud_off: bool,
}

impl std::fmt::Display for ChangedMeanwhile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self.cloud_off {
            false => crate::tr!(
                "「{}」的设置在这期间改过，没有改成同步",
                "The settings of \"{}\" were changed meanwhile, so it wasn't switched to sync",
                self.game
            ),
            true => crate::tr!(
                "「{}」的设置在这期间改过，但 Steam 云存档没能重新打开。请在 Steam 里右键这个游戏 → 属性 → 通用，打开「在 Steam 云中保留游戏存档」",
                "The settings of \"{}\" were changed meanwhile, but Steam Cloud couldn't be turned on again. In Steam, right-click the game → Properties → General and turn on \"Keep game saves in the Steam Cloud\"",
                self.game
            ),
        };
        f.write_str(&text)
    }
}

impl std::error::Error for ChangedMeanwhile {}

impl ChangedMeanwhile {
    fn of(game: &GameEntry) -> anyhow::Error {
        ChangedMeanwhile { game: game.name.clone(), cloud_off: false }.into()
    }
}

/// Whether the user still wants a game handed over that is set up like this
/// `now`, and was like `then` when that began.
fn still_wanted(then: &GameEntry, now: &GameEntry) -> bool {
    let waits = |g: &GameEntry| g.store.as_ref().is_some_and(|s| s.wants_sync);
    // Another program that was faster handing it over took it off the list too.
    let managed = now.store.as_ref().is_some_and(|s| s.mode == StoreMode::Managed);
    (now.auto_sync || !then.auto_sync) && (waits(now) || !waits(then) || managed)
}

/// [`still_wanted`], by the settings as they are on disk: the hand-over
/// works with a copy of them, and keeping large saves takes minutes in which
/// nothing stops the user from changing the game.
fn look_again(then: &GameEntry) -> Result<()> {
    match config::load()?.game(&then.key) {
        Some(now) if still_wanted(then, now) => Ok(()),
        _ => Err(ChangedMeanwhile::of(then)),
    }
}

/// The game, for the steps of a hand-over in Steam and its entry, which
/// come once the saves are kept (and for the switch a plugin that can't set
/// launch options turns off before [`take_over`]); looked at again then. A
/// removal ([`games::remove`]) waits for them, and gives back what they set
/// in Steam, or it went first and is seen here. Not held across keeping the
/// saves: that takes the game for itself ([`sync::backup_while`]), and a
/// game being synced isn't handed over ([`busy`]).
fn steps_in_steam(then: &GameEntry) -> Result<sync::GameLock> {
    let held = sync::lock_game(&then.key, &sync::Gate::default())?;
    look_again(then)?;
    Ok(held)
}

/// The last step of a hand-over: the entry is managed and syncs by itself,
/// unless the user changed it meanwhile. With `wrapper` the launch options
/// go through it now; `original` are the user's own. Taken over from Steam
/// Cloud (backup only until now), Steam Cloud is off for Ludonimbus's sake
/// from now on ([`StoreLink::cloud_turned_off`]); `said_off`: when Steam
/// itself (a plugin) last said that the switch is off, which Steam's files may
/// not yet.
fn set_managed(then: &GameEntry, wrapper: bool, original: &Option<String>, said_off: Option<DateTime<Utc>>) -> Result<GameEntry> {
    let from_steam_cloud = then.store.as_ref().is_some_and(|s| s.mode == StoreMode::Backup);
    config::update(|cfg| {
        let Some(g) = cfg.game_mut(&then.key).filter(|g| still_wanted(then, g)) else { return Err(ChangedMeanwhile::of(then)) };
        if let Some(s) = g.store.as_mut() {
            s.mode = StoreMode::Managed;
            s.wants_sync = false;
            s.cloud_turned_off |= from_steam_cloud;
            if said_off.is_some() && s.cloud_turned_off {
                s.cloud_turned_off_at = said_off;
            }
            if wrapper {
                s.wrapper = true;
                s.original_options = original.clone();
            }
        }
        g.auto_sync = true;
        Ok(g.clone())
    })
}

/// The launch options couldn't be put back after a hand-over that wasn't
/// finished: the entry says that they go through the wrapper, so that they
/// are given back with the game ([`give_back_options`]).
fn wrapper_stays(key: &str, original: &Option<String>, why: &anyhow::Error) {
    log(format!("{key}: the launch options still go through the wrapper: {why:#}"));
    let noted = games::update_game(key, |g| {
        if let Some(s) = g.store.as_mut() {
            s.wrapper = true;
            s.original_options = original.clone();
        }
        Ok(())
    });
    if let Err(e) = noted {
        log(format!("{key}: that couldn't be noted: {e:#}"));
    }
}

/// Let Ludonimbus keep the saves of a game Steam installed, once the user
/// turned Steam Cloud off for it. In this order, stopping at the first step
/// that fails, with nothing changed by then:
///
/// 1. With `wrapper`, Steam is closed (`STEAM_RUNNING:`); the game isn't
///    running and isn't being synced.
/// 2. Steam's last cloud sync of the game is complete
///    (`STEAM_NOT_SYNCED:`): otherwise this device may not have the
///    newest saves yet. Not asked of a game Steam Cloud doesn't keep.
/// 3. Steam Cloud is off for the game, by its own switch or the account's
///    (`STEAM_CLOUD_ON:`, also while that can't be told; said first then).
///    Ludonimbus never flips it.
/// 4. The saves as they are now are a kept version in the cloud ("before
///    taking over"). No cloud, no take-over.
/// 5. With `wrapper`, the launch options go through the wrapper, with the
///    user's own behind `%command%`; theirs are remembered for the
///    hand-back. Without, the game is synced in the background ([`poll`]).
/// 6. The entry is managed and syncs by itself.
///
/// What the user changes of the game meanwhile counts
/// ([`ChangedMeanwhile`]): looked at first, again before anything of step 4
/// goes to the cloud and once the saves are kept, once more with the game
/// held for steps 5 and 6, and as the entry is written, which puts the
/// launch options back. A removal ([`games::remove`]) waits for steps 5 and 6.
pub fn take_over(ctx: &Ctx, key: &str, wrapper: bool) -> Result<GameEntry> {
    let game = ctx.game(key)?;
    look_again(&game)?;
    let link = store_link(&game)?.clone();
    let root = steam_root(&ctx.cfg)?;
    if wrapper {
        steam::ensure_closed_for_options(&root)?;
    }
    if let Some(reason) = busy(&game) {
        bail!(reason);
    }
    let known = Look::at(Some(root.clone())).by_the_files(wrapper).patient().known(&link);
    if let Some(unsure) = known.unsure {
        bail!(not_known_off(&game.name, unsure));
    }
    if known.synced == Some(false) {
        bail!(crate::tr!(
            "STEAM_NOT_SYNCED: Steam 上次没有和云端同步完「{}」。请打开 Steam 等它同步完成（必要时启动一次游戏再退出），然后再接管",
            "STEAM_NOT_SYNCED: Steam didn't finish syncing \"{}\" with Steam Cloud last time. Start Steam and let it finish (start the game once and quit if needed), then take it over",
            game.name
        ));
    }
    if known.cloud == Cloud::On {
        bail!(crate::tr!(
            "STEAM_CLOUD_ON: 「{}」的 Steam 云存档还开着。请在 Steam 里右键这个游戏 → 属性 → 通用，关掉「在 Steam 云中保留游戏存档」，然后再接管",
            "STEAM_CLOUD_ON: Steam Cloud is still on for \"{}\". In Steam, right-click the game → Properties → General and turn off \"Keep game saves in the Steam Cloud\", then take it over",
            game.name
        ));
    }
    let runner = paths::runner_exe();
    let mut original = link.original_options.clone();
    let mut now = None;
    if wrapper {
        if !runner.is_file() {
            bail!(crate::tr!("找不到启动包装器 {}，请重新安装 Ludonimbus", "The launch wrapper {} is missing. Please reinstall Ludonimbus", runner.display()));
        }
        steam::can_set_launch_options(&root, &link.account, link.appid)?;
        now = options_in_file(&root, &link)?;
        // Through the wrapper already (taken over before): the user's own
        // options are behind it.
        original = match now.as_deref().and_then(steam::parse_wrapped) {
            Some(w) => original.or_else(|| Some(w.original).filter(|o| !o.is_empty())),
            None => now.clone(),
        };
    }
    keep_before(ctx, &game)?;
    let held = steps_in_steam(&game)?;
    if wrapper {
        let options = steam::wrapper_options(&runner, key, original.as_deref().unwrap_or_default());
        steam::set_launch_options(&root, &link.account, link.appid, Some(&options))?;
    }
    let entry = match set_managed(&game, wrapper, &original, None) {
        Ok(entry) => entry,
        Err(e) => {
            if wrapper {
                if let Err(why) = steam::set_launch_options(&root, &link.account, link.appid, now.as_deref()) {
                    wrapper_stays(key, &original, &why);
                }
            }
            return Err(e);
        }
    };
    drop(held);
    log(format!("{key}: taken over from Steam Cloud ({})", if wrapper { "through the wrapper" } else { "without the wrapper" }));
    tell(ctx, &entry);
    Ok(entry)
}

/// Taking a game over waits until Steam Cloud is known to be off for it.
fn not_known_off(name: &str, unsure: Unsure) -> String {
    let why = unsure.why();
    match unsure {
        Unsure::NotWritten => crate::tr!(
            "STEAM_CLOUD_ON: 没能确认「{name}」的 Steam 云存档已经关掉：Steam 的设置文件还没更新，它退出时才会写。请完全退出 Steam，再接管",
            "STEAM_CLOUD_ON: It can't be told whether Steam Cloud is off for \"{name}\": Steam's settings files aren't up to date, and Steam writes them when it closes. Quit Steam completely, then take it over"
        ),
        Unsure::NoSteam | Unsure::CantRead => crate::tr!(
            "STEAM_CLOUD_ON: 没能确认「{name}」的 Steam 云存档已经关掉（{why}）。请稍等一下，再接管",
            "STEAM_CLOUD_ON: It can't be told whether Steam Cloud is off for \"{name}\" ({why}). Wait a moment, then take it over"
        ),
    }
}

/// The other devices are told now that Ludonimbus syncs the game here:
/// other versions of it can sync with this one from here on
/// ([`crate::versions`]).
fn tell(ctx: &Ctx, entry: &GameEntry) {
    let mut cfg = ctx.cfg.clone();
    if let Some(g) = cfg.game_mut(&entry.key) {
        *g = entry.clone();
    }
    if let Err(e) = ctx.cloud().and_then(|cloud| cloud.put_device(&crate::cloud::device_info(&cfg))) {
        log(format!("{}: the other devices are told later: {e:#}", entry.key));
    }
}

/// Why a change in Steam didn't read back.
fn not_changed(what: &str) -> anyhow::Error {
    anyhow!(crate::tr!(
        "Steam 没有改过来（{what}）。请在 Steam 里看一下这个游戏的属性，再试一次",
        "Steam didn't take the change ({what}). Look at the game's properties in Steam and try again"
    ))
}

/// Set the launch options through Steam itself and check that they read
/// back as set.
fn set_options_through(hands: &dyn SteamHands, link: &StoreLink, options: &str) -> Result<()> {
    let after = hands.set_launch_options(&link.account, link.appid, options)?;
    if after.launch_options.as_deref().map(str::trim) != Some(options.trim()) {
        return Err(not_changed("LaunchOptions"));
    }
    Ok(())
}

/// Steam Cloud on again for a game that stays with it after all. `false`
/// when Steam didn't take that.
fn cloud_on_again(hands: &dyn SteamHands, key: &str, link: &StoreLink) -> bool {
    let on = hands.set_cloud(&link.account, link.appid, true).and_then(|r| match r.app_enabled || !r.available {
        true => Ok(()),
        false => Err(not_changed("Steam Cloud")),
    });
    match &on {
        Ok(()) => note_cloud_off(key, None),
        Err(e) => log(format!("{key}: Steam Cloud couldn't be turned on again: {e:#}")),
    }
    on.is_ok()
}

/// Note whether Steam Cloud is off for the game for Ludonimbus's sake
/// ([`StoreLink::cloud_turned_off`]), `said_off` being when Steam itself said
/// so; only that, whatever else changed meanwhile. Turning it on again goes on
/// when that can't be noted (the note stays, and it is read with the switch).
fn note_cloud_off(key: &str, said_off: Option<DateTime<Utc>>) {
    let noted = games::update_game(key, |g| {
        if let Some(s) = g.store.as_mut() {
            s.cloud_turned_off = said_off.is_some();
            s.cloud_turned_off_at = said_off;
        }
        Ok(())
    });
    if let Err(e) = noted {
        log(format!("{key}: whether Ludonimbus has Steam Cloud off couldn't be noted: {e:#}"));
    }
}

/// `e`, why a hand-over went no further after Steam Cloud was turned off
/// for it, which tells the user when it stayed off: it couldn't be turned
/// on again, and nothing keeps the saves until they do.
fn with_cloud_off(e: anyhow::Error, cloud_off: bool) -> anyhow::Error {
    match e.downcast::<ChangedMeanwhile>() {
        Ok(c) => ChangedMeanwhile { cloud_off, ..c }.into(),
        Err(e) if cloud_off => e.context(crate::tr!(
            "没有改成同步，Steam 云存档也没能重新打开（请在 Steam 里右键这个游戏 → 属性 → 通用，打开「在 Steam 云中保留游戏存档」）",
            "It wasn't switched to sync, and Steam Cloud couldn't be turned on again (in Steam, right-click the game → Properties → General and turn on \"Keep game saves in the Steam Cloud\")"
        )),
        Err(e) => e,
    }
}

/// Taking over goes on once Steam is closed: it runs (`STEAM_RUNNING:`;
/// whoever asked closes it and goes on from there), or its file doesn't say
/// yet that Steam Cloud is off (`STEAM_CLOUD_ON:`), which Steam writes then.
/// Steam Cloud, turned off through a plugin for that, stays off meanwhile.
/// Only by the code ([`has_code`]): a game called so goes no further for
/// something else, and Steam Cloud goes on again.
fn once_steam_is_closed(e: &anyhow::Error) -> bool {
    has_code(e, "STEAM_RUNNING") || has_code(e, "STEAM_CLOUD_ON")
}

/// [`take_over`] with Steam's own hands ([`SteamHands`], a Steam plugin),
/// once the user confirmed that Steam Cloud is turned off for the game:
///
/// 1. The game isn't running and isn't being synced.
/// 2. What Steam says now is read. Steam is done syncing the game with
///    Steam Cloud (`STEAM_NOT_SYNCED:`; Steam's status when it says so,
///    else its files). Not waited for when Steam Cloud is off for the game
///    and never synced it here, as in [`take_over`]: with the switch off,
///    Steam never would.
/// 3. With `wrapper`, the wrapper program is there; the user's launch
///    options are the ones Steam has now.
/// 4. The saves as they are now are a kept version in the cloud.
/// 5. Steam turns Steam Cloud off for the game (read first: the switch is a
///    toggle), and it reads back off.
/// 6. With `wrapper`, Steam sets the launch options while it runs and they
///    read back as set; otherwise the switch is turned on again and this
///    fails.
/// 7. The entry is managed; otherwise both go back to how they were and
///    this fails.
///
/// Nothing in Steam changes before step 5. What the user changes of the game
/// meanwhile counts ([`ChangedMeanwhile`]): looked at before step 1, before
/// anything of step 4 goes to the cloud, before step 5 with the game held
/// from then on (a removal, [`games::remove`], waits), and in step 7. When
/// the plugin can't set launch options, the switch is turned off, with the
/// game held just for that, and the rest is [`take_over`]'s, in Steam's
/// file with Steam closed (`STEAM_RUNNING:` while it runs, and
/// `STEAM_CLOUD_ON:` until Steam's file says the switch is off: it stays off
/// for that). When that goes no further for anything else, the switch is
/// turned on again, or the error says that it is still off.
pub fn take_over_through(ctx: &Ctx, key: &str, wrapper: bool, hands: &dyn SteamHands) -> Result<GameEntry> {
    let game = ctx.game(key)?;
    look_again(&game)?;
    let link = store_link(&game)?.clone();
    if let Some(reason) = busy(&game) {
        bail!(reason);
    }
    let root = steam::root(&ctx.cfg);
    let now = hands.read(&link.account, link.appid)?;
    let files = root.as_deref().map(|r| steam::app_cloud(r, &link.account, link.appid));
    if known(files.as_ref(), &link, Some(&Heard { report: now.clone(), live: true })).synced == Some(false) {
        bail!(crate::tr!(
            "STEAM_NOT_SYNCED: Steam 还没有和云端同步完「{}」。等 Steam 同步完成（必要时启动一次游戏再退出），然后再接管",
            "STEAM_NOT_SYNCED: Steam hasn't finished syncing \"{}\" with Steam Cloud. Let it finish (start the game once and quit if needed), then take it over",
            game.name
        ));
    }
    // Off already (the game's switch, or the account's): nothing to turn.
    // Noted first: should the hand-over go no further, Steam Cloud is known
    // to be off for it ([`cloud_back`]). Taken back when the switch reads on
    // after all: Steam didn't take it, or the plugin failed before Steam
    // did. Should the user turn it off themselves later, that is theirs.
    // When it can't be read once the plugin failed, the note stays: Steam
    // may have turned it off. Noted again once it reads off, with the time
    // Steam said so: its files older than that are from before, and that it
    // is on is so again when it says that later ([`known`]).
    let turn_off = || -> Result<Option<DateTime<Utc>>> {
        if !now.on() {
            return Ok(None);
        }
        games::update_game(key, |g| {
            if let Some(s) = g.store.as_mut() {
                s.cloud_turned_off = true;
                s.cloud_turned_off_at = Some(Utc::now());
            }
            Ok(())
        })?;
        let still_on = |r: &AppReport| r.available && r.app_enabled;
        let after = match hands.set_cloud(&link.account, link.appid, false) {
            Ok(after) => after,
            Err(e) => {
                if hands.read(&link.account, link.appid).is_ok_and(|r| still_on(&r)) {
                    note_cloud_off(key, None);
                }
                return Err(e);
            }
        };
        if still_on(&after) {
            note_cloud_off(key, None);
            return Err(not_changed("Steam Cloud"));
        }
        log(format!("{key}: Steam turned Steam Cloud off for the game"));
        note_cloud_off(key, Some(after.at));
        Ok(Some(after.at))
    };
    if wrapper && !hands.sets_launch_options() {
        // The launch options go into Steam's file, with Steam closed: Steam
        // Cloud stays off until then ([`once_steam_is_closed`]). When taking
        // over goes no further for anything else, it goes on again. Turned
        // off with the game held, as in the steps below: a removal isn't in
        // the middle of it, and one that went first is seen.
        let turned = {
            let _held = steps_in_steam(&game)?;
            turn_off()?
        };
        return take_over(ctx, key, true).map_err(|e| match turned.is_some() && !once_steam_is_closed(&e) {
            true => with_cloud_off(e, !cloud_on_again(hands, key, &link)),
            false => e,
        });
    }
    let runner = paths::runner_exe();
    let mut original = link.original_options.clone();
    let mut current = None;
    if wrapper {
        if !runner.is_file() {
            bail!(crate::tr!("找不到启动包装器 {}，请重新安装 Ludonimbus", "The launch wrapper {} is missing. Please reinstall Ludonimbus", runner.display()));
        }
        current = options_now(root.as_deref(), &link, &now)?;
        // Through the wrapper already (taken over before): the user's own
        // options are behind it.
        original = match current.as_deref().and_then(steam::parse_wrapped) {
            Some(w) => original.or_else(|| Some(w.original).filter(|o| !o.is_empty())),
            None => current.clone(),
        };
    }
    keep_before(ctx, &game)?;
    let held = steps_in_steam(&game)?;
    let turned = turn_off()?;
    if wrapper {
        let options = steam::wrapper_options(&runner, key, original.as_deref().unwrap_or_default());
        if let Err(e) = set_options_through(hands, &link, &options) {
            return Err(with_cloud_off(e, turned.is_some() && !cloud_on_again(hands, key, &link)));
        }
    }
    let said_off = turned.or(now.available.then_some(now.at));
    let entry = match set_managed(&game, wrapper, &original, said_off) {
        Ok(entry) => entry,
        Err(e) => {
            let cloud_off = turned.is_some() && !cloud_on_again(hands, key, &link);
            if wrapper {
                if let Err(why) = set_options_through(hands, &link, current.as_deref().unwrap_or_default()) {
                    wrapper_stays(key, &original, &why);
                }
            }
            return Err(with_cloud_off(e, cloud_off));
        }
    };
    drop(held);
    log(format!("{key}: taken over from Steam Cloud through Steam ({})", if wrapper { "through the wrapper" } else { "without the wrapper" }));
    tell(ctx, &entry);
    Ok(entry)
}

// ------------------------------------------------- 「同步」 from inside Steam

/// 「同步」 was chosen for a game Steam installed, inside Steam: it is handed
/// over ([`finish_wanted`]) once it has ended and Steam Cloud is done with
/// it. `false` takes that back.
pub fn want_sync(key: &str, on: bool) -> Result<GameEntry> {
    let game = config::load()?.require_game(key)?.clone();
    let link = store_link(&game)?;
    let already = link.mode == StoreMode::Managed && link.wrapper && game.auto_sync;
    let want = on && !already;
    let entry = games::update_game(key, |g| {
        if let Some(s) = g.store.as_mut() {
            s.wants_sync = want;
        }
        if want {
            g.auto_sync = true;
        }
        Ok(())
    })?;
    log(format!("{key}: to be synced by Ludonimbus {}", if want { "once it has ended" } else { "no more (or it is already)" }));
    Ok(entry)
}

/// How long a game that waits is left alone after a try.
const WANTED_AGAIN: Duration = Duration::from_secs(30);
/// Tries that failed for something else than Steam Cloud not being done,
/// until it is given up.
const WANTED_TRIES: u32 = 5;

/// The tries of [`finish_wanted`], from one call to the next.
#[derive(Default)]
pub struct Wanted {
    next: HashMap<String, Instant>,
    failed: HashMap<String, u32>,
}

impl Wanted {
    /// Games that wait and may be tried now.
    pub fn due<'a>(&self, cfg: &'a AppConfig) -> Vec<&'a GameEntry> {
        let now = Instant::now();
        let waits = |g: &&GameEntry| g.auto_sync && g.store.as_ref().is_some_and(|s| s.wants_sync);
        cfg.games.iter().filter(waits).filter(|g| self.next.get(&g.key).is_none_or(|t| now >= *t)).collect()
    }

    /// Settled: nothing is left of its tries.
    fn forget(&mut self, key: &str) {
        self.next.remove(key);
        self.failed.remove(key);
    }

    /// Tests: every game may be tried again now.
    #[doc(hidden)]
    pub fn at_once(&mut self) {
        self.next.clear();
    }

    /// A try failed: whether it is given up now.
    fn note(&mut self, key: &str, e: &anyhow::Error) -> bool {
        self.next.insert(key.to_string(), Instant::now() + WANTED_AGAIN);
        // Steam takes a moment to finish with Steam Cloud after a game.
        if has_code(e, "STEAM_NOT_SYNCED") {
            return false;
        }
        let n = self.failed.entry(key.to_string()).or_default();
        *n += 1;
        *n >= WANTED_TRIES
    }
}

/// Steam's own hands for the games of an account, when a plugin is connected.
pub type HandsFor<'a> = &'a dyn Fn(&str) -> Option<Box<dyn SteamHands>>;

/// The plugin connected for `account` ([`HandsFor`]).
pub fn plugin_hands(account: &str) -> Option<Box<dyn SteamHands>> {
    plugin::Plugin::for_account(account).map(|p| Box::new(p) as Box<dyn SteamHands>)
}

/// Hand over the games 「同步」 was chosen for inside Steam ([`want_sync`]),
/// through the plugin there (`hands`): the ones that aren't being played nor
/// synced (`begin` claims one). Tried again until it works; one that keeps
/// failing stays as it is, with the reason where the panel shows it. One the
/// user changed their mind about meanwhile is as they want it: nothing is
/// said, unless Steam Cloud stayed off ([`ChangedMeanwhile`]). Returns what
/// became of each that is settled.
pub fn finish_wanted(
    ctx: &Ctx,
    tries: &std::sync::Mutex<Wanted>,
    hands: HandsFor,
    begin: &dyn Fn(&str) -> Option<crate::localapi::Guard>,
) -> Vec<(String, Result<GameEntry>)> {
    let lock = || tries.lock().unwrap_or_else(|e| e.into_inner());
    let mut out = Vec::new();
    let due: Vec<GameEntry> = lock().due(&ctx.cfg).into_iter().cloned().collect();
    for g in due {
        let Some(link) = g.store.as_ref() else { continue };
        if busy(&g).is_some() {
            continue;
        }
        let Some(hands) = hands(&link.account) else { continue };
        let Some(_guard) = begin(&g.key) else { continue };
        match take_over_through(ctx, &g.key, hands.sets_launch_options(), &*hands) {
            Ok(entry) => {
                lock().forget(&g.key);
                out.push((g.key.clone(), Ok(entry)));
            }
            Err(e) => {
                let changed = e.downcast_ref::<ChangedMeanwhile>().map(|c| c.cloud_off);
                log(format!("{}: not handed over{}: {e:#}", g.key, if changed.is_some() { "" } else { " yet" }));
                if changed.is_none() && !lock().note(&g.key, &e) {
                    continue;
                }
                lock().forget(&g.key);
                match changed {
                    Some(false) => continue,
                    Some(true) => {}
                    None => drop(want_sync(&g.key, false)),
                }
                let why = crate::tr!("没有改成同步：{}", "Not switched to sync: {}", plain(&e));
                let _ = state::update_game(&g.key, |s| s.last_error = Some(why.clone()));
                out.push((g.key.clone(), Err(e)));
            }
        }
    }
    out
}

/// Whether `e` says `code`: one of the messages it is made of starts with
/// it, followed by `:` or nothing more (`STEAM_RUNNING: …`). Not where the
/// code is only in the words, which may name a game or a path.
pub fn has_code(e: &anyhow::Error, code: &str) -> bool {
    e.chain().any(|m| m.to_string().strip_prefix(code).is_some_and(|rest| rest.is_empty() || rest.starts_with(':')))
}

/// The codes in front of the errors about Steam that a window acts on
/// (`STEAM_RUNNING: …`). The desktop app sends the one an error carries
/// along with its words ([`Code::of`]), so that no window has to look for it
/// in them: they may name a game or a folder called like a code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[ts(rename = "ErrorCode")]
pub enum Code {
    /// Steam has to be closed first: asked once, then done again with
    /// Ludonimbus closing and reopening Steam.
    SteamRunning,
    /// The game's Steam Cloud switch is on.
    SteamCloudOn,
    /// Steam hasn't finished its last sync of the game.
    SteamNotSynced,
}

impl Code {
    const ALL: [Code; 3] = [Code::SteamRunning, Code::SteamCloudOn, Code::SteamNotSynced];

    pub fn as_str(self) -> &'static str {
        match self {
            Code::SteamRunning => "STEAM_RUNNING",
            Code::SteamCloudOn => "STEAM_CLOUD_ON",
            Code::SteamNotSynced => "STEAM_NOT_SYNCED",
        }
    }

    /// The code `e` carries, read as [`has_code`] reads it. With more than
    /// one, closing Steam goes first: what is still wrong once it is closed
    /// is said then.
    pub fn of(e: &anyhow::Error) -> Option<Code> {
        Self::ALL.into_iter().find(|c| has_code(e, c.as_str()))
    }
}

/// An error in words, without the code in front of it (`STEAM_RUNNING: …`).
pub fn plain(e: &anyhow::Error) -> String {
    let text = format!("{e:#}");
    match text.split_once(": ") {
        Some((code, rest)) if !code.is_empty() && code.chars().all(|c| c.is_ascii_uppercase() || c == '_') => rest.to_string(),
        _ => text,
    }
}

/// Steam Cloud keeps the game's saves on this device, or may: what a game
/// that isn't in the library is added as ([`add`]).
pub fn kept_by_steam(cfg: &AppConfig, account: &str, appid: u32) -> bool {
    steam_keeps(steam::root(cfg).as_deref(), account, appid)
}

/// What became of a game's launch options as Ludonimbus let go of it
/// ([`give_back_options`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Options {
    /// They don't go through the wrapper (any more).
    GivenBack,
    /// They may still go through it: nothing says so just now. That does no
    /// harm while Ludonimbus is installed. The entry keeps what they were, and
    /// they are given back when the game leaves the library or Ludonimbus
    /// does.
    Kept,
}

/// Put back the launch options a game Steam installed had before the
/// wrapper went in, while they still go through it for this game (changed
/// in Steam since, they are the user's and stay): through the Steam plugin
/// while Steam runs when it can, else in Steam's file, which needs Steam
/// closed (`STEAM_RUNNING:`). Without Steam on this device there is nothing
/// to put back: it may only be away. Fails when they can't be read
/// ([`steam::OptionsUnread`]).
pub(crate) fn give_back_options(cfg: &AppConfig, game: &GameEntry) -> Result<Options> {
    let Some(link) = game.store.as_ref().filter(|s| s.wrapper) else { return Ok(Options::GivenBack) };
    let Some(root) = steam::root(cfg) else { return Ok(Options::Kept) };
    if let Some(hands) = plugin::Plugin::for_account(&link.account).filter(|h| h.caps.launch_options) {
        let now = hands.read(&link.account, link.appid)?;
        if let Some(w) = now.launch_options.as_deref().and_then(steam::parse_wrapped).filter(|w| w.key == game.key) {
            let before = link.original_options.clone().or_else(|| Some(w.original).filter(|o| !o.is_empty()));
            set_options_through(&hands, link, before.as_deref().unwrap_or_default())?;
            log(format!("{}: launch options given back through Steam", game.key));
        }
        return Ok(Options::GivenBack);
    }
    let now = options_in_file(&root, link)?;
    let Some(w) = now.as_deref().and_then(steam::parse_wrapped).filter(|w| w.key == game.key) else { return Ok(Options::GivenBack) };
    let before = link.original_options.clone().or_else(|| Some(w.original).filter(|o| !o.is_empty()));
    steam::set_launch_options(&root, &link.account, link.appid, before.as_deref())?;
    log(format!("{}: launch options given back", game.key));
    Ok(Options::GivenBack)
}

/// Ludonimbus lets go of the game for good, and its launch options can't be
/// put back as `e` says that they can't be read: why it doesn't. They may
/// still go through the wrapper, which only starts a game in the library.
pub(crate) fn options_first(name: &str, e: anyhow::Error) -> anyhow::Error {
    if !e.is::<steam::OptionsUnread>() {
        return e;
    }
    e.context(crate::tr!(
        "「{name}」的启动选项要先恢复原样，不然以后从 Steam 打不开它",
        "The launch options of \"{name}\" have to be put back first, or it won't start from Steam any more"
    ))
}

/// Give a game back to Steam Cloud: the launch options it had before the
/// wrapper (Steam closed), and backup only again. The user turns Steam
/// Cloud on in Steam; should Steam then ask which saves to keep, the ones on
/// this device are the current ones. While the launch options can't be read
/// they stay ([`Options::Kept`]): the user can stop Ludonimbus syncing a game
/// all the same.
pub fn hand_back(ctx: &Ctx, key: &str) -> Result<GameEntry> {
    give_back(ctx, key, false, false)
}

/// [`hand_back`]; `cloud_on`: Steam itself says that Steam Cloud is on for
/// the game ([`hand_back_through`]). `options_too`: fail while the launch
/// options can't be read, with nothing changed.
fn give_back(ctx: &Ctx, key: &str, cloud_on: bool, options_too: bool) -> Result<GameEntry> {
    let game = ctx.game(key)?;
    store_link(&game)?;
    if let Some(reason) = busy(&game) {
        bail!(reason);
    }
    let options = match give_back_options(&ctx.cfg, &game) {
        Err(e) if !options_too => unread_stay(key, e)?,
        done => done.map_err(|e| options_first(&game.name, e))?,
    };
    let entry = note_given_back(&ctx.cfg, key, options, cloud_on)?;
    log(format!("{key}: handed back to Steam Cloud"));
    Ok(entry)
}

/// The launch options of a game given back stay as they are when `e` says
/// that they can't be read; anything else is why the game isn't given back.
fn unread_stay(key: &str, e: anyhow::Error) -> Result<Options> {
    if !e.is::<steam::OptionsUnread>() {
        return Err(e);
    }
    log(format!("{key}: the launch options stay as they are, and are given back later: {e:#}"));
    Ok(Options::Kept)
}

/// The entry of a game given back to Steam Cloud: backup only, launch
/// options its own, Steam Cloud not off for Ludonimbus's sake. Unless Steam
/// Cloud is on (`cloud_on`), what is known of its switch stays: when Steam
/// last said that it is off, which Steam's files from before don't know.
/// Without such a time, and where only the note had it (Steam's file isn't
/// there any more, and would read as on), that is from now on. All of it of
/// the entry as it is when this is written. The wrapper stays noted while the
/// launch options may still go through it ([`Options::Kept`]).
fn note_given_back(cfg: &AppConfig, key: &str, options: Options, cloud_on: bool) -> Result<GameEntry> {
    let root = steam::root(cfg);
    games::update_game(key, |g| {
        if let Some(s) = g.store.as_mut() {
            let mut look = Look::at(root.clone());
            let mut known_with = |note: bool| look.known(&StoreLink { cloud_turned_off: note, ..s.clone() }).cloud;
            let off_until_written = !cloud_on && s.cloud_turned_off && known_with(true) != known_with(false);
            s.mode = StoreMode::Backup;
            s.wants_sync = false;
            if options == Options::GivenBack {
                s.wrapper = false;
                s.original_options = None;
            }
            s.cloud_turned_off = false;
            if cloud_on {
                s.cloud_not_off();
            } else if off_until_written && s.cloud_turned_off_at.is_none() {
                s.cloud_turned_off_at = Some(Utc::now());
            }
        }
        Ok(())
    })
}

/// [`hand_back`] with Steam's own hands, once the user confirmed it: Steam
/// turns Steam Cloud on for the game again first, then the launch options go
/// back to what they were before the wrapper: through Steam while it runs,
/// or in Steam's file with Steam closed when the plugin can't set them
/// (`STEAM_RUNNING:` while it runs). Backup only again. When Steam Cloud
/// isn't seen on after the first step ([`cloud_on_for_hand_back`]), this
/// fails with nothing changed: the game, its launch options and the note
/// that Steam Cloud is off for Ludonimbus stay as they were. Otherwise a
/// game whose syncing the user stops (the window's next step) would be
/// synced by nobody.
pub fn hand_back_through(ctx: &Ctx, key: &str, hands: &dyn SteamHands) -> Result<GameEntry> {
    let game = ctx.game(key)?;
    let link = store_link(&game)?.clone();
    if let Some(reason) = busy(&game) {
        bail!(reason);
    }
    cloud_on_for_hand_back(hands, &game, &link)?;
    if !link.wrapper || !hands.sets_launch_options() {
        return give_back(ctx, key, true, false);
    }
    let now = hands.read(&link.account, link.appid)?;
    let options = match options_now(steam::root(&ctx.cfg).as_deref(), &link, &now) {
        Err(e) => unread_stay(key, e)?,
        Ok(current) => {
            if let Some(w) = current.as_deref().and_then(steam::parse_wrapped).filter(|w| w.key == game.key) {
                let before = link.original_options.clone().or_else(|| Some(w.original).filter(|o| !o.is_empty()));
                set_options_through(hands, &link, before.as_deref().unwrap_or_default())?;
                log(format!("{key}: launch options given back through Steam"));
            }
            Options::GivenBack
        }
    };
    let entry = note_given_back(&ctx.cfg, key, options, true)?;
    log(format!("{key}: handed back to Steam Cloud through Steam"));
    Ok(entry)
}

/// Steam Cloud on again through Steam's hands, for a game given back to it
/// ([`hand_back_through`]): it reads on after (or the game has no Steam
/// Cloud). When the plugin fails, the switch is read once more: Steam may
/// have turned it on all the same, and only the answer was lost. Fails when
/// it isn't seen on, and says where the user turns it on.
fn cloud_on_for_hand_back(hands: &dyn SteamHands, game: &GameEntry, link: &StoreLink) -> Result<()> {
    let on = |r: &AppReport| r.app_enabled || !r.available;
    let why = match hands.set_cloud(&link.account, link.appid, true) {
        Ok(r) if on(&r) => {
            log(format!("{}: Steam turned Steam Cloud on for the game again", game.key));
            return Ok(());
        }
        Ok(_) => None,
        Err(e) => match hands.read(&link.account, link.appid) {
            Ok(r) if on(&r) => {
                log(format!("{}: the Steam plugin failed, but Steam Cloud reads on: {e:#}", game.key));
                return Ok(());
            }
            _ => Some(e),
        },
    };
    let why_text = why.as_ref().map(|e| format!(": {e:#}")).unwrap_or_default();
    log(format!("{}: Steam Cloud isn't on again, nothing changed{why_text}", game.key));
    let not_on = crate::tr!(
        "Steam 没有打开「{}」的 Steam 云存档，所以什么都没改。请在 Steam 里右键这个游戏 → 属性 → 通用，打开「在 Steam 云中保留游戏存档」，然后再试一次",
        "Steam didn't turn Steam Cloud on for \"{}\", so nothing was changed. In Steam, right-click the game → Properties → General and turn on \"Keep game saves in the Steam Cloud\", then try again",
        game.name
    );
    Err(match why {
        Some(e) => e.context(not_on),
        None => anyhow!(not_on),
    })
}

/// How Steam Cloud stands with a game, for what is done with it ([`Found`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recheck {
    /// Nothing changes who keeps it: Steam Cloud is still off for a game
    /// Ludonimbus manages, or it has none; or the game isn't managed.
    Off,
    /// Steam Cloud is on again for a game Ludonimbus managed: it is backup
    /// only from now on, and its entry says so. Not `noted`: that couldn't be
    /// written down, and the entry is as it was.
    On { noted: bool },
    /// It can't be told ([`Cloud::Unsure`]). Nothing is written down: the
    /// game, and that Steam Cloud is off for Ludonimbus's sake, stay as they
    /// are.
    CantTell(Unsure),
    /// The game isn't in the library any more.
    Gone,
}

/// A game and how Steam Cloud stands with it, found together ([`recheck`]).
/// What is done with the game, what is written down of it and what the user is
/// told go by this one finding: looked at once more in between, any of what
/// tells it may be another by then.
#[derive(Debug, Clone)]
pub struct Found {
    /// The game as it was set then, with what was written down.
    pub game: GameEntry,
    pub stands: Recheck,
}

impl Found {
    /// Nothing but Ludonimbus syncs the game: it may write newer saves into it
    /// by itself. Of a game Steam didn't install that is always so.
    pub fn ours(&self) -> bool {
        self.stands == Recheck::Off && (self.game.store.is_none() || state(&self.game) == State::Managed)
    }

    /// Steam Cloud is on again for a game Ludonimbus managed until now.
    pub fn on_again(&self) -> bool {
        matches!(self.stands, Recheck::On { .. })
    }

    /// Why nothing is written into the game's saves by itself, whatever its
    /// entry says: a newer version stays in the cloud, and saves that went
    /// another way than the cloud's are the user's to settle. As backup only,
    /// Steam Cloud would be taken to have decided for the saves here: that a
    /// game is only once its entry says so.
    pub(crate) fn held(&self) -> Option<Skip> {
        match self.stands {
            Recheck::Off | Recheck::On { noted: true } => None,
            Recheck::On { noted: false } => Some(Skip::SteamCloud),
            Recheck::CantTell(_) | Recheck::Gone => Some(Skip::SteamCloudUnsure),
        }
    }

    /// The launch wrapper syncs the game before it starts. If not, nothing is
    /// written into its saves and nothing is asked about them; they are
    /// uploaded after it. [`crate::standing::Standing::syncs_first`] says so in
    /// advance.
    ///
    /// The sync comes to the game's turn later, and finds anew who syncs it.
    /// Should Ludonimbus not by then, it does nothing and gives that back
    /// ([`NotOurs`]): the wrapper goes by it as if it had been so before.
    pub fn syncs_first(&self) -> bool {
        self.game.auto_sync && self.ours()
    }

    /// What the wrapper tells the user: the title and the text. That Steam
    /// Cloud is on again they are told once, whether the wrapper found it or
    /// one of its syncs: the next launch finds the game backup only already.
    /// That it can't be told, before each start that syncs nothing for it.
    /// Nothing of a game that isn't synced now: it isn't backed up either. Nor
    /// that it can't be told while syncing is paused: nothing is synced then
    /// anyway.
    pub fn news(&self) -> Option<(String, String)> {
        let name = &self.game.name;
        match self.stands {
            _ if !self.game.auto_sync => None,
            Recheck::CantTell(why) if !crate::pause::is_paused() => {
                let why = why.why();
                Some((
                    crate::tr!("Ludonimbus · 这次只备份", "Ludonimbus · Only backed up this time"),
                    crate::tr!(
                        "没能确认「{name}」的 Steam 云存档是否还关着（{why}）。这次只备份存档，不从云端拉取；能确认它关着了，就照常同步。",
                        "It can't be told whether Steam Cloud is still off for \"{name}\" ({why}). This time its saves are only backed up and nothing is pulled from the cloud; syncing goes on once it can be told that it is off."
                    ),
                ))
            }
            Recheck::On { .. } => Some((
                crate::tr!("Ludonimbus · Steam 云存档又打开了", "Ludonimbus · Steam Cloud is on again"),
                crate::tr!(
                    "「{name}」的 Steam 云存档又打开了。在关掉它、在 Ludonimbus 里重新接管之前，Ludonimbus 只备份这个游戏的存档，不会写入。",
                    "Steam Cloud is on again for \"{name}\". Until it is turned off and the game is taken over again in Ludonimbus, Ludonimbus only keeps backups of its saves and writes nothing into them."
                ),
            )),
            Recheck::Off | Recheck::CantTell(_) | Recheck::Gone => None,
        }
    }
}

/// A sync that was only to run while Ludonimbus syncs the game ([`Found::ours`])
/// found that it doesn't: nothing was done, and what was found goes back to
/// whoever wanted it.
#[derive(Debug)]
pub struct NotOurs(pub Found);

impl NotOurs {
    /// What was found, when that is why a sync did nothing.
    pub fn of(e: &anyhow::Error) -> Option<&Found> {
        e.chain().find_map(|c| c.downcast_ref::<NotOurs>()).map(|n| &n.0)
    }
}

impl std::fmt::Display for NotOurs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = &self.0.game.name;
        f.write_str(&match self.0.stands {
            Recheck::CantTell(why) => {
                let why = why.why();
                crate::tr!("没能确认「{name}」的 Steam 云存档是否还关着（{why}）", "It can't be told whether Steam Cloud is still off for \"{name}\" ({why})")
            }
            _ => crate::tr!("「{name}」现在不由 Ludonimbus 同步", "\"{name}\" isn't synced by Ludonimbus now"),
        })
    }
}

impl std::error::Error for NotOurs {}

/// How a game stands by its entry `game` and one look at Steam, and what of
/// the entry isn't so any more: its link as it is to be written down.
///
/// - Steam Cloud on again for a game Ludonimbus manages: it is backup only
///   from then on. The wrapper stays in the launch options; it does no harm
///   there. Not while that can't be told: Steam Cloud may still be off, and
///   the game would be given back to it with nothing to turn it on again when
///   it leaves the library ([`cloud_back`]).
/// - A game whose hand-over stopped halfway ([`Syncs::Halfway`]) isn't
///   managed. Once Steam Cloud is on again (the user turned it on themselves),
///   nothing is left of that: Steam Cloud keeps it, and should they turn it off
///   later, that is theirs, not for Ludonimbus's sake.
fn judge(look: &mut Look, game: &GameEntry) -> (Recheck, Option<StoreLink>) {
    let Some(link) = game.store.as_ref().filter(|s| s.mode == StoreMode::Managed || s.cloud_turned_off) else { return (Recheck::Off, None) };
    let managed = link.mode == StoreMode::Managed;
    let known = look.known(link);
    match (known.cloud, known.unsure) {
        (Cloud::Unsure, why) if managed => return (Recheck::CantTell(why.unwrap_or(Unsure::CantRead)), None),
        (Cloud::On, _) => {}
        _ => return (Recheck::Off, None),
    }
    let mut now = StoreLink { mode: StoreMode::Backup, ..link.clone() };
    // It isn't off for Ludonimbus's sake any more. Unless Steam itself said
    // so, its files do, written since it said that the switch was off. Then
    // that it said so stays: it shows that the game has Steam Cloud, which
    // nothing else may until Steam syncs it.
    match look.said_on(link) {
        true => now.cloud_not_off(),
        false => now.cloud_turned_off = false,
    }
    (if managed { Recheck::On { noted: true } } else { Recheck::Off }, Some(now))
}

/// Who keeps a game Steam installed, before something is done with it: is
/// Steam Cloud still off for one Ludonimbus manages ([`known`])? Asked of the
/// entry as it is set now; `game` only says which one, and as it is set only
/// while the settings can't be read. Then nobody knows who is to sync it.
///
/// What of the entry isn't so any more is written down ([`judge`]), and only
/// what is so as it is written: while the settings are locked it is judged
/// again, by the entry there and by what tells how Steam Cloud stands by then.
/// The game may have been taken over anew since it was looked at, or what told
/// that Steam Cloud is on may have changed. That judgement is the last one,
/// whatever it says. Nothing is waited for meanwhile: what can't be read then
/// can't be told ([`Look::patient`]).
pub fn recheck(game: &GameEntry) -> Found {
    let key = &game.key;
    if game.store.is_none() {
        return Found { game: game.clone(), stands: Recheck::Off };
    }
    let (now, root) = match config::load() {
        Ok(c) => match c.game(key) {
            Some(g) => (g.clone(), steam::root(&c)),
            None => return Found { game: game.clone(), stands: Recheck::Gone },
        },
        Err(e) => {
            log(format!("{key}: who syncs it can't be told, as the settings can't be read: {e:#}"));
            return Found { game: game.clone(), stands: Recheck::CantTell(Unsure::CantRead) };
        }
    };
    let (stands, change) = judge(&mut Look::at(root).patient(), &now);
    if change.is_none() {
        return logged(Found { game: now, stands });
    }
    let mut last = None;
    let noted = config::update(|c| {
        let mut look = Look::at(steam::root(c));
        let Some(g) = c.game_mut(key) else {
            last = Some(Found { game: now.clone(), stands: Recheck::Gone });
            bail!("it isn't in the library any more");
        };
        let (stands, change) = judge(&mut look, g);
        last = Some(Found { game: g.clone(), stands });
        let Some(link) = change else { bail!("it isn't so any more") };
        g.store = Some(link);
        Ok(g.clone())
    });
    let halfway = |g: &GameEntry| g.store.as_ref().is_some_and(|s| s.mode != StoreMode::Managed);
    let last = last.unwrap_or(Found { game: now, stands });
    match (noted, last.stands) {
        (Ok(game), stands) => {
            let what = if halfway(&last.game) { "after a hand-over that stopped halfway" } else { "for this game; backup only from now on" };
            log(format!("{key}: Steam Cloud is on again {what}"));
            Found { game, stands }
        }
        (Err(e), Recheck::On { .. }) => {
            log(format!("{key}: Steam Cloud is on again for this game, but that couldn't be noted: {e:#}"));
            Found { stands: Recheck::On { noted: false }, ..last }
        }
        // Not so any more by then, or a note that couldn't be taken away: it
        // is looked at again.
        (Err(e), _) => {
            log(format!("{key}: nothing noted of how Steam Cloud stands: {e:#}"));
            logged(last)
        }
    }
}

/// That it can't be told goes to the log, whoever asked.
fn logged(found: Found) -> Found {
    if let Recheck::CantTell(why) = found.stands {
        log(format!(
            "{}: whether Steam Cloud is still off can't be told ({why:?}): still managed, nothing written into its saves by itself until it can",
            found.game.key
        ));
    }
    found
}

/// [`recheck`] for a sync about to run, and the entry it goes by: `game`, kept
/// by whom that says. [`Found::held`] says what the sync doesn't do by itself.
pub(crate) fn rechecked(game: GameEntry) -> (GameEntry, Found) {
    let found = recheck(&game);
    (GameEntry { store: found.game.store.clone(), ..game }, found)
}

/// Take over every game in backup only mode at once. Refused unless Steam
/// Cloud is known to be off for the whole account (its switch for every
/// game); each game then goes through [`take_over`], and the ones whose last
/// Steam sync wasn't complete or whose saves couldn't be kept in the cloud
/// are reported and stay as they are.
pub fn take_over_all(ctx: &Ctx, wrapper: bool) -> Result<Vec<Done>> {
    let (root, account) = steam_account(&ctx.cfg)?;
    let backed_up = backed_up(&ctx.cfg, &account);
    let mut look = Look::at(Some(root)).by_the_files(wrapper);
    for known in backed_up.iter().filter_map(|g| g.store.as_ref()).map(|l| look.known(l)) {
        match known.account {
            Some(false) => {}
            Some(true) => bail!(crate::tr!(
                "STEAM_CLOUD_ON: 要全部接管，请先在 Steam 的设置 → 云里关掉 Steam 云（对所有游戏）",
                "STEAM_CLOUD_ON: To take over every game, first turn Steam Cloud off for all games in Steam's Settings → Cloud"
            )),
            None => {
                let why = known.unsure.unwrap_or(Unsure::CantRead).why();
                bail!(crate::tr!(
                    "STEAM_CLOUD_ON: 没能确认 Steam 云已经对所有游戏关掉（{why}）。请完全退出 Steam，再全部接管",
                    "STEAM_CLOUD_ON: It can't be told whether Steam Cloud is off for all games ({why}). Quit Steam completely, then take over every game"
                ))
            }
        }
    }
    Ok(backed_up.iter().map(|g| Done::of(g.store.as_ref().map_or(0, |s| s.appid), Some(g.key.clone()), take_over(ctx, &g.key, wrapper))).collect())
}

/// The games of `account` that are backup only.
fn backed_up<'a>(cfg: &'a AppConfig, account: &str) -> Vec<&'a GameEntry> {
    cfg.games.iter().filter(|g| state(g) == State::Backup && g.store.as_ref().is_some_and(|s| s.account == account)).collect()
}

/// [`take_over_all`] with Steam's own hands, once the user confirmed that
/// Steam Cloud is turned off for these games: the account's switch can stay
/// on, and each game goes through [`take_over_through`]. Steam stays open
/// when the launch options can be set through it.
pub fn take_over_all_through(ctx: &Ctx, wrapper: bool, hands: &dyn SteamHands) -> Result<Vec<Done>> {
    let (_, account) = steam_account(&ctx.cfg)?;
    let taken = |g: &GameEntry| take_over_through(ctx, &g.key, wrapper, hands);
    Ok(backed_up(&ctx.cfg, &account).into_iter().map(|g| Done::of(g.store.as_ref().map_or(0, |s| s.appid), Some(g.key.clone()), taken(g))).collect())
}

/// Give every game back to Steam Cloud, and every wrapper out of the
/// launch options (an uninstall does this). A game whose launch options can't
/// be read is reported, and stays as it is: once the wrapper is gone, Steam
/// couldn't start it any more.
pub fn hand_back_all(ctx: &Ctx) -> Vec<Done> {
    let ours: Vec<(u32, String)> =
        ctx.cfg.games.iter().filter_map(|g| g.store.as_ref().filter(|s| s.mode == StoreMode::Managed || s.wrapper).map(|s| (s.appid, g.key.clone()))).collect();
    ours.into_iter().map(|(appid, key)| Done::of(appid, Some(key.clone()), give_back(ctx, &key, false, true))).collect()
}

// -------------------------------------------------------------- background

/// What the background found looking at a game taken over without the
/// wrapper ([`poll`]).
#[derive(Debug)]
pub enum Polled {
    /// Steam Cloud reads on again: backup only from now on.
    Demoted(GameEntry),
    Nothing,
    /// The cloud couldn't be reached.
    Offline,
    Synced(Outcome),
}

/// The background looks at the game every few minutes ([`poll`]): one
/// Ludonimbus manages that nothing looks at before it is played, as it
/// doesn't start through the wrapper or isn't synced now
/// ([`State::Unsynced`]), or one whose hand-over stopped halfway
/// ([`Syncs::Halfway`]).
pub fn polls(game: &GameEntry) -> bool {
    game.store.as_ref().is_some_and(|s| match s.mode {
        StoreMode::Managed => !s.wrapper || !game.auto_sync,
        StoreMode::Backup => s.cloud_turned_off,
    })
}

/// The background's look at a managed game that doesn't start through the
/// wrapper (anti-cheat, a launcher of its own): nothing syncs before it is
/// played, so a newer version in the cloud is pulled while it isn't
/// running, and saves changed meanwhile are uploaded. Steam Cloud is checked
/// again first, and nothing is done while it can't be told
/// ([`Recheck::CantTell`]): changed saves are kept after the game, as ever. One
/// listing of the save line when there is nothing to do; a conflict is left
/// for the user. Of a game that isn't synced ([`State::Unsynced`]), or that a
/// hand-over left halfway, only Steam Cloud is looked at, on this device
/// alone: on again, the game isn't one that nobody syncs.
///
/// `game` says which one it is. It may have waited for its turn, and what is
/// done goes by the game as it is set then ([`recheck`]).
pub fn poll(ctx: &Ctx, game: &GameEntry) -> Result<Polled> {
    let found = recheck(game);
    let not_ours = |found: Found| match found.stands {
        Recheck::On { noted: true } => Polled::Demoted(found.game),
        _ => Polled::Nothing,
    };
    let game = &found.game;
    let unwrapped = game.store.as_ref().is_some_and(|s| !s.wrapper);
    if !found.ours() || !unwrapped || busy(game).is_some() {
        return Ok(not_ours(found));
    }
    match sync::check(ctx, game).status {
        Status::Offline => Ok(Polled::Offline),
        Status::CloudNewer | Status::CanRestore | Status::LocalChanged | Status::NotUploaded => {
            match sync::sync_with(ctx, game, Resolution::Auto, Trigger::Passive, &Gate::only_ours()) {
                Err(e) => NotOurs::of(&e).cloned().map(not_ours).ok_or(e),
                Ok(out) => Ok(Polled::Synced(out)),
            }
        }
        _ => Ok(Polled::Nothing),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_is_read_only_in_front() {
        let running = || anyhow!("STEAM_RUNNING: Steam needs to be closed before changing a game's launch options");
        assert!(has_code(&running(), "STEAM_RUNNING"));
        assert!(has_code(&running().context("It wasn't switched to sync"), "STEAM_RUNNING"));
        // The app's own, while it may not close Steam.
        assert!(has_code(&anyhow!("STEAM_RUNNING"), "STEAM_RUNNING"));
        assert!(!has_code(&running(), "STEAM_CLOUD_ON"));
        assert!(!has_code(&anyhow!("STEAM_RUNNINGS: …"), "STEAM_RUNNING"));
        assert!(once_steam_is_closed(&running()));
        assert!(once_steam_is_closed(&anyhow!("STEAM_CLOUD_ON: Steam Cloud is still on for \"STEAM_RUNNING\"")));
        // A game or a folder called so.
        let named = ChangedMeanwhile { game: "STEAM_RUNNING: STEAM_CLOUD_ON".into(), cloud_off: false };
        assert!(!once_steam_is_closed(&named.into()));
        assert!(!once_steam_is_closed(&anyhow!("The launch wrapper /home/STEAM_CLOUD_ON:/STEAM_RUNNING/run is missing")));
    }

    /// The code a window gets with an error: only one in front, and closing
    /// Steam first when there are two.
    #[test]
    fn an_error_carries_the_code_in_front() {
        assert_eq!(Code::of(&anyhow!("STEAM_RUNNING")), Some(Code::SteamRunning));
        let cloud_on = anyhow!("STEAM_CLOUD_ON: Steam Cloud is still on");
        assert_eq!(Code::of(&cloud_on.context("It wasn't switched to sync")), Some(Code::SteamCloudOn));
        assert_eq!(Code::of(&anyhow!("STEAM_NOT_SYNCED: …")), Some(Code::SteamNotSynced));
        let both = anyhow!("STEAM_CLOUD_ON: …").context("STEAM_RUNNING: …");
        assert_eq!(Code::of(&both), Some(Code::SteamRunning));
        let named = ChangedMeanwhile { game: "STEAM_RUNNING".into(), cloud_off: true };
        assert_eq!(Code::of(&named.into()), None);
        assert_eq!(Code::of(&anyhow!("「STEAM_NOT_SYNCED」 was removed")), None);
        assert_eq!(serde_json::to_string(&Code::SteamNotSynced).unwrap(), "\"STEAM_NOT_SYNCED\"");
        for c in Code::ALL {
            assert_eq!(serde_json::to_value(c).unwrap(), c.as_str());
        }
    }

    /// How a switch is, by Steam's file and by what was said of it before or
    /// after the file was written.
    #[test]
    fn a_switch_goes_by_what_was_said_last() {
        let at = Utc::now();
        let second = chrono::Duration::seconds(1);
        let read = |t: DateTime<Utc>| steam::Switches::Read(Some(t.into()));
        let (unknown, no_file, no_time) = (steam::Switches::Unknown, steam::Switches::NoFile, steam::Switches::Read(None));
        let said = |on: bool| Some(Said { on, at: Some(at) });
        // Steam's files said so as the game was taken over.
        let by_files = Some(Said { on: false, at: None });
        let (cant_read, not_written) = (Err(Unsure::CantRead), Err(Unsure::NotWritten));
        for (in_file, file, last, is) in [
            // Nothing was said: as the file has it, unless it can't be read.
            (true, read(at), None, Ok(true)),
            (false, read(at), None, Ok(false)),
            (true, no_file, None, Ok(true)),
            (true, unknown, None, cant_read),
            (false, unknown, None, Ok(false)),
            // Said off: the file counts once it was written clearly after.
            (true, read(at - second), said(false), not_written),
            (true, read(at), said(false), not_written),
            (true, read(at + second), said(false), Ok(true)),
            (true, no_time, said(false), not_written),
            (true, no_file, said(false), not_written),
            (true, unknown, said(false), cant_read),
            (false, read(at - second), said(false), Ok(false)),
            (false, unknown, said(false), Ok(false)),
            // Said on, likewise.
            (true, read(at - second), said(true), Ok(true)),
            (true, no_file, said(true), Ok(true)),
            (true, unknown, said(true), cant_read),
            (false, read(at - second), said(true), not_written),
            (false, read(at + second), said(true), Ok(false)),
            (false, unknown, said(true), cant_read),
            // Off by Steam's files as they were then: a file that can be
            // read now is no older.
            (true, read(at - second), by_files, Ok(true)),
            (true, no_file, by_files, not_written),
            (true, unknown, by_files, cant_read),
            (false, unknown, by_files, Ok(false)),
        ] {
            assert_eq!(switch(in_file, file, &[last]), is, "{in_file} in {file:?}");
        }
        // Of two, the later one; one without a time isn't known to be older.
        let earlier = |on: bool| Some(Said { on, at: Some(at - second) });
        assert_eq!(switch(true, no_file, &[earlier(false), said(true)]), Ok(true));
        assert_eq!(switch(true, no_file, &[said(false), earlier(true)]), not_written);
        assert_eq!(switch(true, no_file, &[by_files, said(true)]), not_written);
        assert_eq!(switch(false, read(at), &[by_files, said(true)]), not_written);
    }

    /// How Steam Cloud stands with a game, and whether it keeps the game's
    /// saves: by what a plugin says now, else by Steam's files.
    #[test]
    fn how_steam_cloud_stands() {
        let at = Utc::now();
        let second = chrono::Duration::seconds(1);
        let read = |t: DateTime<Utc>| steam::Switches::Read(Some(t.into()));
        // Steam synced it here and is done; both switches on.
        let synced = AppCloud {
            sync_state: Some("synchronized".into()),
            enabled: true,
            global: true,
            switches: read(at - second),
            synced_here: Some(true),
            room: Ok(false),
        };
        let own_off = AppCloud { enabled: false, ..synced.clone() };
        let all_off = AppCloud { global: false, ..synced.clone() };
        // Nothing shows that Steam Cloud has it; nor could be read.
        let none = AppCloud { sync_state: None, synced_here: Some(false), ..synced.clone() };
        let no_local = AppCloud { synced_here: None, ..none.clone() };
        let room = AppCloud { room: Ok(true), ..none.clone() };
        let no_shared = |f: &AppCloud| AppCloud { switches: steam::Switches::Unknown, ..f.clone() };
        let no_room = |f: &AppCloud, why| AppCloud { room: Err(why), ..f.clone() };
        let plain = StoreLink::default();
        let noted = StoreLink { mode: StoreMode::Managed, cloud_turned_off: true, cloud_turned_off_at: Some(at), ..StoreLink::default() };
        // Given back without a plugin: when it was off stays.
        let given_back = StoreLink { mode: StoreMode::Backup, cloud_turned_off: false, ..noted.clone() };
        let by_files = StoreLink { cloud_turned_off_at: None, ..noted.clone() };
        let noted_before = StoreLink { cloud_turned_off_at: Some(at - second), ..noted.clone() };
        let noted_ahead = StoreLink { cloud_turned_off_at: Some(at + chrono::Duration::hours(8)), ..noted.clone() };
        // Ludonimbus syncs it from the start.
        let own = StoreLink { mode: StoreMode::Managed, ..StoreLink::default() };
        let says = |available: bool, app_enabled: bool, account_enabled: bool, live: bool| {
            let report = AppReport { available, account_enabled, app_enabled, status: None, launch_options: None, session: String::new(), at };
            Some(Heard { report, live })
        };
        use Cloud::{None as Without, Off, On, Unsure as CantTell};
        use Unsure::{CantRead, NoSteam, NotWritten};
        for (what, files, link, heard, cloud, unsure, keeps) in [
            ("on", Some(&synced), &plain, None, On, None, true),
            ("off by its own switch", Some(&own_off), &plain, None, Off, None, true),
            ("off for every game", Some(&all_off), &plain, None, Off, None, true),
            ("has none", Some(&none), &plain, None, Without, None, false),
            ("has it, never synced here", Some(&room), &plain, None, On, None, true),
            ("the same, off", Some(&AppCloud { enabled: false, ..room.clone() }), &plain, None, Off, None, false),
            ("its own switch shows that it has it", Some(&AppCloud { enabled: false, ..none.clone() }), &plain, None, Off, None, false),
            ("the account's says nothing of one game", Some(&AppCloud { global: false, ..none.clone() }), &plain, None, Without, None, false),
            ("the account's settings can't be read", Some(&no_local), &plain, None, CantTell, Some(CantRead), true),
            ("nor that it has it, but it is off", Some(&AppCloud { global: false, ..no_local.clone() }), &plain, None, Off, None, true),
            ("the switches can't be read", Some(&no_shared(&synced)), &plain, None, CantTell, Some(CantRead), true),
            ("what could be read says off", Some(&no_shared(&own_off)), &plain, None, Off, None, true),
            ("no Steam", None, &plain, None, CantTell, Some(NoSteam), true),
            ("off for Ludonimbus, the files are older", Some(&synced), &noted, None, CantTell, Some(NotWritten), true),
            ("they say it too", Some(&own_off), &noted, None, Off, None, true),
            ("they are newer", Some(&AppCloud { switches: read(at + second), ..synced.clone() }), &noted, None, On, None, true),
            ("off for every game all the same", Some(&all_off), &noted, None, Off, None, true),
            ("given back, the files are older", Some(&synced), &given_back, None, CantTell, Some(NotWritten), true),
            ("turned off here, so it has it", Some(&none), &noted, None, CantTell, Some(NotWritten), true),
            ("that only the files said is no proof", Some(&none), &by_files, None, Without, None, false),
            (
                "taken over by the files, there are none now",
                Some(&AppCloud { switches: steam::Switches::NoFile, ..synced.clone() }),
                &by_files,
                None,
                CantTell,
                Some(NotWritten),
                true,
            ),
            // Two reasons: that a file can't be read comes first.
            (
                "nor can the account's settings be read",
                Some(&AppCloud { switches: steam::Switches::NoFile, ..no_local.clone() }),
                &by_files,
                None,
                CantTell,
                Some(CantRead),
                true,
            ),
            // What can't be read, or says nothing of the game, may show that it
            // has Steam Cloud. Of one that nothing ever pointed to it that
            // isn't asked.
            ("whether it has it can't be read", Some(&no_room(&none, Silent::Unread)), &by_files, None, CantTell, Some(CantRead), true),
            ("Steam says nothing of that", Some(&no_room(&none, Silent::Unsaid)), &by_files, None, CantTell, Some(CantRead), true),
            ("the same, backup only", Some(&no_room(&none, Silent::Unread)), &plain, None, CantTell, Some(CantRead), true),
            ("Steam says nothing of one that is backup only", Some(&no_room(&none, Silent::Unsaid)), &plain, None, Without, None, false),
            ("nor its switch", Some(&no_shared(&no_room(&none, Silent::Unread))), &by_files, None, CantTell, Some(CantRead), true),
            ("its switch alone can't be read", Some(&no_shared(&none)), &by_files, None, CantTell, Some(CantRead), true),
            ("off is seen", Some(&no_room(&AppCloud { enabled: false, ..none.clone() }, Silent::Unread)), &by_files, None, Off, None, false),
            ("nothing pointed to it", Some(&no_shared(&no_room(&none, Silent::Unread))), &own, None, Without, None, false),
            ("nor does Steam know it", Some(&no_room(&none, Silent::Unsaid)), &own, None, Without, None, false),
            ("but what Steam synced here can't be read", Some(&no_local), &own, None, CantTell, Some(CantRead), true),
            // A plugin that still polls: whatever the files say.
            ("on, says Steam", Some(&own_off), &noted_before, says(true, true, true, true), On, None, true),
            // Only what it said before the switch was turned off isn't so any
            // more: what it says since is on its way.
            ("on, said before it was turned off", Some(&synced), &noted, says(true, true, true, true), CantTell, Some(NotWritten), true),
            ("the same, and the files say so", Some(&own_off), &noted, says(true, true, true, true), Off, None, true),
            ("off, said before", Some(&synced), &noted, says(true, false, true, true), Off, None, true),
            ("on, and the clock was set back since", Some(&own_off), &noted_ahead, says(true, true, true, true), On, None, true),
            ("off, says Steam", Some(&synced), &plain, says(true, false, true, true), Off, None, true),
            ("off for every game, says Steam", Some(&synced), &plain, says(true, true, false, true), Off, None, true),
            ("none, says Steam", Some(&own_off), &noted, says(false, true, true, true), Without, None, false),
            ("on, says Steam that isn't found", None, &plain, says(true, true, true, true), On, None, true),
            // One that is gone: what it said last, until the files are newer.
            ("Steam said off since", Some(&synced), &plain, says(true, false, true, false), CantTell, Some(NotWritten), true),
            ("Steam said off for every game since", Some(&synced), &plain, says(true, true, false, false), CantTell, Some(NotWritten), true),
            ("Steam said on since", Some(&own_off), &plain, says(true, true, true, false), CantTell, Some(NotWritten), true),
            ("Steam said the same", Some(&synced), &plain, says(true, true, true, false), On, None, true),
            ("Steam said that it has it", Some(&none), &plain, says(true, true, true, false), On, None, true),
            ("Steam didn't know it yet", Some(&synced), &plain, says(false, false, false, false), On, None, true),
            ("written since", Some(&AppCloud { switches: read(at + second), ..own_off.clone() }), &plain, says(true, true, true, false), Off, None, true),
        ] {
            let k = known(files, link, heard.as_ref());
            assert_eq!((k.cloud, k.unsure, k.keeps()), (cloud, unsure, keeps), "{what}: {k:?}");
            assert_eq!(k.unsure.is_some(), k.cloud == CantTell, "{what}");
        }
    }

    /// Every combination of what Ludonimbus noted of a game, what a plugin
    /// says or said last, and what Steam's files say or can't, records of
    /// older versions (no note, or one without a time) among them:
    /// [`agree`] with one another.
    #[test]
    fn whatever_is_known_the_rules_agree() {
        let at = Utc::now();
        let second = chrono::Duration::seconds(1);
        let written = |t: DateTime<Utc>| steam::Switches::Read(Some(t.into()));
        // Not in the library, and each state with every note.
        let mut games = vec![None];
        for (mode, auto_sync) in [(StoreMode::Backup, true), (StoreMode::Backup, false), (StoreMode::Managed, true), (StoreMode::Managed, false)] {
            for (cloud_turned_off, cloud_turned_off_at) in [(false, None), (true, None), (true, Some(at)), (false, Some(at))] {
                let link = StoreLink { mode, cloud_turned_off, cloud_turned_off_at, ..StoreLink::default() };
                games.push(Some(GameEntry { name: "Fake Game".into(), auto_sync, store: Some(link), ..Default::default() }));
            }
        }
        // A plugin that still polls and said something before or after the
        // switch was turned off, and one that is gone and said it before or
        // after Steam wrote its files.
        let mut heard = vec![None];
        for (available, account_enabled, app_enabled) in
            [(true, true, true), (true, true, false), (true, false, true), (true, false, false), (false, true, true)]
        {
            for (live, at) in [(true, at), (true, at + second), (false, at), (false, at - second - second)] {
                let report = AppReport { available, account_enabled, app_enabled, status: None, launch_options: None, session: String::new(), at };
                heard.push(Some(Heard { report, live }));
            }
        }
        // No Steam, and its files as they can be. A switch reads on when
        // there is no file, or it isn't seen in one that can't be read.
        let mut files = vec![None];
        for switches in [written(at - second), written(at + second), steam::Switches::Read(None), steam::Switches::NoFile, steam::Switches::Unknown] {
            for (global, enabled) in [(true, true), (true, false), (false, true), (false, false)] {
                for synced_here in [Some(true), Some(false), None] {
                    for room in [Ok(true), Ok(false), Err(Silent::Unsaid), Err(Silent::Unread)] {
                        if switches != steam::Switches::NoFile || (global && enabled) {
                            files.push(Some(AppCloud { sync_state: None, enabled, global, switches, synced_here, room }));
                        }
                    }
                }
            }
        }
        let mut seen = std::collections::BTreeSet::new();
        for game in &games {
            for heard in &heard {
                for files in &files {
                    agree(game.as_ref(), heard.as_ref(), files.as_ref(), &mut seen);
                }
            }
        }
        // Everything there is to say came up, and nothing else: who syncs it
        // with the choice that is lit, and what is said as it leaves.
        let all = [
            "Halfway (unsure), Backup",
            "Halfway (unsure), None",
            "Halfway, Backup",
            "Halfway, None",
            "Ludonimbus, Sync",
            "NoCloud, Backup",
            "NoCloud, None",
            "Off, Backup",
            "Off, None",
            "SteamCloud, Backup",
            "SteamCloud, None",
            "SteamCloudAgain, Sync",
            "Stopped, Unsynced",
            "Unsure (unsure), Backup",
            "Unsure (unsure), None",
            "Unsure (unsure), Unsynced",
            "UploadsOnly (unsure), Sync",
            "leaves: AllOff",
            "leaves: AllOff, with a plugin",
            "leaves: AsItIs",
            "leaves: AsItIs, with a plugin",
            "leaves: Look",
            "leaves: Look, with a plugin",
            "leaves: LooksAgain, with a plugin",
            "leaves: MaybeOurs",
            "leaves: StaysOff",
            "leaves: StaysOff, with a plugin",
            "leaves: TurnOn",
            "leaves: TurnsOn, with a plugin",
        ];
        assert_eq!(seen.iter().map(String::as_str).collect::<Vec<_>>(), all);
    }

    /// Who syncs a game, as the window and the panels say it, what the next
    /// sync does, what each choice does first, and what is said of Steam
    /// Cloud as the game leaves the library agree. That nobody syncs a game,
    /// or that it can't be told, never goes unsaid, and every way out of it
    /// is offered. `seen`: what was said.
    fn agree(game: Option<&GameEntry>, heard: Option<&Heard>, files: Option<&AppCloud>, seen: &mut std::collections::BTreeSet<String>) {
        let link = game.and_then(|g| g.store.clone()).unwrap_or_default();
        let known = known(files, &link, heard);
        let shown = shown(game, &known);
        let what = || format!("{game:?}\n{heard:?}\n{files:?}\n{known:?}\n{shown:?}");
        let state = game.map_or(State::Steam, state);
        let ours = link.mode == StoreMode::Managed;
        // What Steam says now. That Steam Cloud is on isn't, when it was
        // turned off after Steam said so.
        let since = |r: &AppReport| !r.on() || link.cloud_turned_off_at.is_none_or(|at| r.at > at);
        let live = heard.is_some_and(|h| h.live && since(&h.report));
        seen.insert(format!("{:?}{}, {:?}", shown.syncs, if shown.unsure.is_some() { " (unsure)" } else { "" }, shown.now));

        // Why it can't be told is said exactly when it can't. A plugin that
        // still polls always tells.
        assert_eq!(known.unsure.is_some(), known.cloud == Cloud::Unsure, "{}", what());
        assert!(!live || known.cloud != Cloud::Unsure, "{}", what());
        assert_eq!(known.unsure == Some(Unsure::NoSteam), files.is_none() && !live, "{}", what());

        // Ludonimbus writes into the saves only while Steam Cloud is known
        // not to ([`recheck`] goes by the same); who syncs a game Ludonimbus
        // doesn't is Steam Cloud when it is on, and nobody else.
        match state {
            State::Managed => {
                let next = match known.cloud {
                    Cloud::None | Cloud::Off => Syncs::Ludonimbus,
                    Cloud::Unsure => Syncs::UploadsOnly,
                    Cloud::On => Syncs::SteamCloudAgain,
                };
                assert_eq!(shown.syncs, next, "{}", what());
            }
            _ => {
                let nobody = matches!(shown.syncs, Syncs::Halfway | Syncs::Stopped | Syncs::Off | Syncs::NoCloud | Syncs::Unsure);
                assert_eq!(shown.syncs == Syncs::SteamCloud, known.cloud == Cloud::On, "{}", what());
                assert_eq!(nobody, known.cloud != Cloud::On, "{}", what());
            }
        }
        assert_eq!(shown.note().is_none(), matches!(shown.syncs, Syncs::Ludonimbus | Syncs::SteamCloud), "{}", what());
        // That Steam may ask which saves to keep is said wherever its Steam
        // Cloud may be on, and not said only of a game taken over from it.
        assert!(shown.may_ask || !matches!(known.cloud, Cloud::On | Cloud::Unsure), "{}", what());
        assert!(shown.may_ask || ours, "{}", what());
        // Nor is it said wrongly why.
        assert!(shown.syncs != Syncs::Unsure || known.cloud == Cloud::Unsure, "{}", what());
        assert_eq!(
            shown.syncs == Syncs::NoCloud,
            state != State::Managed && known.cloud == Cloud::None && !(ours && due(&link, &known) != Some(false)),
            "{}",
            what()
        );
        assert!(!shown.all_off || known.cloud == Cloud::Off, "{}", what());

        // The choice that is lit is what the game is set to. None is only
        // while nobody syncs one that is to be given back first, or may be.
        match state {
            State::Steam => assert_eq!(shown.now, Use::None, "{}", what()),
            State::Backup => assert_eq!(shown.now, Use::Backup, "{}", what()),
            State::Managed => assert_eq!(shown.now, Use::Sync, "{}", what()),
            State::Unsynced => assert_eq!(
                shown.now == Use::Unsynced,
                matches!(shown.syncs, Syncs::Stopped) || (shown.syncs == Syncs::Unsure && due(&link, &known) != Some(false)),
                "{}",
                what()
            ),
        }
        if game.is_none() {
            // What it is added as is what is offered for it before.
            assert_eq!(shown.cloud_choices, known.keeps(), "{}", what());
            return;
        }

        // A choice with nothing to do first is what the game is already, but
        // for its auto-sync. Every choice that isn't is offered with it.
        let due = due(&link, &known);
        let first = firsts(&link, &shown, due);
        assert_eq!(first.sync.is_none(), ours && known.cloud != Cloud::On, "{}", what());
        assert_eq!(first.backup.is_none(), !ours && !link.cloud_turned_off, "{}", what());
        assert!(first.none.is_none() || shown.cloud_choices, "{}", what());
        // 「不管」 alone, without 「备份」, only for a game of Ludonimbus's that
        // Steam Cloud doesn't sync and wasn't turned off for.
        assert_eq!(!shown.cloud_choices, ours && known.cloud != Cloud::On && due == Some(false), "{}", what());
        // Stopping its sync is refused only where the window gives the game
        // back first.
        assert!(state != State::Managed || due == Some(false) || first.none == Some(First::GiveBack), "{}", what());

        // What is said as it leaves the library: nothing only when Steam
        // Cloud is known to be on, or there is none. That the plugin turns it
        // on only where it is off for Ludonimbus's sake, that the user turned
        // it off only where that is known.
        for hands in [true, false] {
            let says = leaving(due, &known, hands);
            seen.insert(format!("leaves: {says:?}{}", if hands { ", with a plugin" } else { "" }));
            assert_eq!(says == Leaving::AsItIs, matches!(known.cloud, Cloud::None | Cloud::On), "{}", what());
            assert_eq!(says == Leaving::AllOff, shown.all_off, "{}", what());
            assert!(hands || !matches!(says, Leaving::TurnsOn | Leaving::LooksAgain), "{}", what());
            assert!(says != Leaving::TurnsOn || due == Some(true), "{}", what());
            assert!(says != Leaving::StaysOff || (due == Some(false) && known.cloud == Cloud::Off), "{}", what());
        }
    }

    /// Before a game starts, the user hears that it is only backed up. Not of
    /// one that isn't synced now: nothing is backed up of it either.
    #[test]
    fn only_a_synced_game_is_said_to_be_backed_up() {
        let news = |auto_sync, stands| Found { game: GameEntry { name: "Fake Game".into(), auto_sync, ..Default::default() }, stands }.news();
        let [on, unnoted] = [true, false].map(|noted| Recheck::On { noted });
        assert_eq!(news(true, on), news(true, unnoted), "on, whether it could be written down or not");
        let finds = [on, Recheck::CantTell(Unsure::NoSteam), Recheck::CantTell(Unsure::CantRead), Recheck::CantTell(Unsure::NotWritten)];
        let news_of = finds.map(|stands| {
            assert_eq!(news(false, stands), None);
            news(true, stands).unwrap()
        });
        // Each says something else: that it is on, or why it can't be told.
        let texts: std::collections::HashSet<&str> = news_of.iter().map(|(_, text)| text.as_str()).collect();
        assert_eq!(texts.len(), news_of.len(), "{news_of:?}");
        assert!(news_of.iter().all(|(_, text)| text.contains("Fake Game")), "{news_of:?}");
        assert_eq!([news(true, Recheck::Off), news(true, Recheck::Gone)], [None, None]);
    }

    /// Files that can't be read are read again for a moment: Steam writes
    /// them as a game starts, and the sync before that would only upload.
    /// Nothing else is waited for.
    #[test]
    fn steam_may_just_be_writing_its_files() {
        let link = StoreLink::default();
        let on = AppCloud { sync_state: None, enabled: true, global: true, switches: steam::Switches::NoFile, synced_here: Some(true), room: Ok(false) };
        let no_switches = AppCloud { switches: steam::Switches::Unknown, ..on.clone() };
        let no_settings = AppCloud { synced_here: None, ..on.clone() };
        for halfway in [no_switches, no_settings] {
            for (readable_at, looks, cloud) in [(1, 1, Cloud::On), (2, 2, Cloud::On), (LOOKS, LOOKS, Cloud::On), (LOOKS + 1, LOOKS, Cloud::Unsure)] {
                let (mut n, mut waits) = (0, 0);
                let found = settled(
                    || {
                        n += 1;
                        known(Some(if n >= readable_at { &on } else { &halfway }), &link, None)
                    },
                    || waits += 1,
                );
                assert_eq!((n, waits, found.cloud), (looks, looks - 1, cloud), "{readable_at}: {halfway:?}");
            }
        }
        let mut n = 0;
        let no_steam = settled(
            || {
                n += 1;
                known(None, &link, None)
            },
            || (),
        );
        assert_eq!((n, no_steam.unsure), (1, Some(Unsure::NoSteam)));
        assert!(LOOK_AGAIN * LOOKS as u32 <= Duration::from_millis(500), "a game's start waits for it");
    }

    #[test]
    fn only_new_games_are_backed_up_by_themselves() {
        let seen: std::collections::BTreeSet<u32> = [10, 20].into_iter().collect();
        assert_eq!(fresh(&[10, 20, 30, 40], &seen, |id| id == 40), vec![30]);
        assert!(fresh(&[10], &seen, |_| false).is_empty());
    }
}
