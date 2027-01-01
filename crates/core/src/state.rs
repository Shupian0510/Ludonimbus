//! Per-device sync state (`%APPDATA%\Ludonimbus\state.json`).

use crate::cloud::decide::{Base, WhoChanged};
use crate::cloud::known::Known;
use crate::cloud::lineage::{LeftAt, There};
use crate::sync::Came;
use crate::vv::Vv;
use crate::{lockfile::FileLock, moment, paths, util};
use anyhow::Result;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::time::Duration;
use ts_rs::TS;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct State {
    pub games: BTreeMap<String, GameState>,
    /// Last time this device refreshed its entry in the cloud.
    pub device_seen_at: Option<DateTime<Utc>>,
    /// What this device knows about the cloud it is connected to. Forgotten
    /// when another cloud is connected.
    #[serde(skip_serializing_if = "CloudSeen::is_unknown")]
    pub cloud: CloudSeen,
    /// Games Steam had installed (app ids) when backing up new ones by
    /// themselves was turned on, and the ones seen since: only games
    /// installed after are added by themselves ([`crate::steamcloud::backup_new`]).
    #[serde(skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub steam_seen: std::collections::BTreeSet<u32>,
    /// What this device last wrote to its file of the games it has
    /// ([`crate::presence`]).
    #[serde(skip_serializing_if = "PresenceSeen::is_unknown")]
    pub presence: PresenceSeen,
    /// When artwork was last picked automatically for a game only the cloud
    /// has, by its key ([`crate::autoart::sweep_cloud`]).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub cloud_art: BTreeMap<String, AutoArt>,
}

/// This device's file of the games it has, as last written
/// ([`crate::presence::due`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PresenceSeen {
    /// What it said ([`crate::presence`] works it out), without the time.
    pub digest: String,
    /// The cloud it was written to, as a short hash of its settings.
    pub scope: String,
    pub at: Option<DateTime<Utc>>,
}

impl PresenceSeen {
    fn is_unknown(&self) -> bool {
        self.at.is_none()
    }
}

/// The layout of the connected cloud as this device last saw it, so that a
/// sync doesn't have to read `format.json` every time.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CloudSeen {
    /// 0 = never looked; 1 = the layout of 0.6, not upgraded yet; 2 = the
    /// current layout.
    pub layout: u32,
    /// A newer Ludonimbus wrote it: this build must not write.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub read_only: bool,
    /// When `format.json` was read last.
    pub checked_at: Option<DateTime<Utc>>,
}

impl CloudSeen {
    fn is_unknown(&self) -> bool {
        self.layout == 0 && self.checked_at.is_none()
    }
}

/// Where a game's save line is in the cloud, as worked out from its game
/// record: remembered so that a check before playing needs no look at the
/// library. The folders of a line never change once it exists; a line can
/// only gain folders to read, which the refresh after playing picks up.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LineRef {
    /// Id of the game record.
    pub game: String,
    pub line: String,
    /// The line the game on this device asked for when this was worked out
    /// (empty: the shared one). It can differ from `line`, which is the
    /// line's id on the card it is on now.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub asked: String,
    /// The game's folders under `games/`.
    pub folders: Vec<String>,
    /// The line's folders: the one written to first.
    pub dirs: Vec<String>,
    /// When the game record was looked at last.
    pub checked_at: Option<DateTime<Utc>>,
}

impl LineRef {
    /// The folder the line is written to. It never changes, so it is what
    /// names the line across devices whatever card it is on.
    pub fn dir(&self) -> &str {
        self.dirs.first().map(String::as_str).unwrap_or_default()
    }
}

/// The last time saves of the cloud replaced the ones on this device, so
/// it can be taken back ([`crate::sync::undo`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Replaced {
    /// The version that holds what was here.
    pub back: String,
    /// The version the device is at since. Once it is at another one
    /// (it saved on top), there is nothing to take back any more.
    pub now: String,
    /// Whose saves they were replaced with.
    pub device: String,
    pub at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameState {
    /// Snapshot this device last synced to (uploaded or pulled).
    pub last_synced_id: Option<String>,
    /// It was at a version of this line, and counts as at none now: nobody has chosen
    /// yet. The file says so as [`NOT_CHOSEN`]. Not the same as never having synced here
    /// ([`GameState::has_synced`]).
    #[serde(skip)]
    pub was_at_one: bool,
    /// Content hash of the local saves at that moment.
    pub last_synced_hash: Option<String>,
    pub last_sync_at: Option<DateTime<Utc>>,
    pub last_synced_device: Option<String>,
    /// Version vector of that snapshot. Empty in a state written by 0.6: the
    /// save line is then asked, by id.
    #[serde(skip_serializing_if = "Vv::is_empty")]
    pub last_synced_vv: Vv,
    /// Whose count that snapshot has, and what was in it and in the saves it
    /// replaced here ([`Base`]): once it has left the line nobody else says so.
    /// Empty in a state written by 1.1.1 or older.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub last_synced_by: String,
    #[serde(skip_serializing_if = "Known::is_empty")]
    pub last_synced_knows: Known,
    /// What there was in the line when the saves here were last what this device
    /// synced last. None of that can be what is played here from then on, brought
    /// to another device without Ludonimbus (`cloud::lineage`).
    #[serde(skip_serializing_if = "There::is_unknown")]
    pub there: There,
    /// What there had been before the last progress this device made a version of,
    /// and that version, where the game is from Steam. Steam Cloud doesn't bring
    /// any of that here by itself any more: what was played here is newer to it
    /// ([`LineView::is_over_news`](crate::cloud::line::LineView::is_over_news)).
    /// Empty once other saves took the place of that progress (the user went
    /// back, or took the cloud's): those may be what Steam had here before, and
    /// it brings the newer ones again.
    #[serde(skip_serializing_if = "There::is_unknown")]
    pub past: There,
    /// What was seen of the last session.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub watched: Option<Watched>,
    /// What is known of how the saves here came to be, until nobody has to be asked
    /// any more whose are to stay, these or the line's (`sync::own`).
    #[serde(skip_serializing_if = "Came::is_unknown")]
    pub came: Came,
    /// Steam Cloud kept the saves until Ludonimbus took them over, they
    /// weren't what was synced last then, and nothing was synced since: what
    /// was synced last says nothing about them, only what was seen
    /// ([`GameState::watched`]).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub was_steams: bool,
    /// The highest count this device used for itself on the game's save
    /// lines ([`GameState::use_count`]). Lost counts are found again in the
    /// line's snapshots.
    #[serde(skip_serializing_if = "is_zero")]
    pub counter: u64,
    /// The highest one whose version went up ([`GameState::went_up`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub published: Option<u64>,
    /// The game's save line in the cloud.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<LineRef>,
    /// Its save line has online auto-sync on, as its card said when this
    /// device last read it ([`crate::sync::auto`]).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub auto: bool,
    /// When old versions and unused packs of this game were last cleaned up.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cleaned_at: Option<DateTime<Utc>>,
    /// Versions were uploaded while it was played since then: the ones a
    /// later version followed are let go at the end of the session.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub made_playing: bool,
    pub conflict: Option<ConflictInfo>,
    pub last_error: Option<String>,
    /// Snapshots waiting in `pending/` for the cloud to come back.
    pub pending: Vec<String>,
    pub cloud_def_uploaded: bool,
    pub last_check: Option<serde_json::Value>,
    /// Artwork kind → the image and decision last sent or fetched by
    /// [`crate::artsync`] (`<hash>@<time>`; only the hash before 1.0).
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub art_pushed: std::collections::BTreeMap<String, String>,
    /// Artwork kind → hash of the image downloaded before 1.0.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub art_pulled: std::collections::BTreeMap<String, String>,
    /// When a sync last asked the cloud for the other devices' artwork.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub art_checked_at: Option<DateTime<Utc>>,
    /// When artwork was last picked automatically ([`crate::autoart`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub art_auto: Option<AutoArt>,
    /// A newer save version of another version of the game the user chose
    /// not to apply (see [`crate::savelib::newer_version`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub newer_dismissed: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replaced: Option<Replaced>,
    /// Versions made here that couldn't be uploaded complete
    /// ([`crate::sync`]'s set-aside), until the user dismisses them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unsent: Vec<Unsent>,
    /// A version from the cloud whose saves have no folder on this device:
    /// the game page asks where they go ([`crate::placement`]). Cleared
    /// once saves of the cloud were written here, or the user answered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unplaced: Option<Unplaced>,
    /// Files of the version this device is at that are not among the game's
    /// saves here ([`GameState::left_out_now`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left_out: Option<LeftOut>,
    /// The game went over to another save line with the others of its version
    /// ([`crate::versions`]), and has not synced there yet: while the saves
    /// here still have this content (the files this device holds), that line
    /// already goes on from them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub behind: Option<String>,
    /// Where the game was on the line of its own when it went from there to another
    /// version's ([`crate::versions`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left_at: Option<LeftAt>,
    /// When the choice of which versions sync was made that this device went
    /// by last ([`crate::cloud::v2::SyncChoice::at`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub choice_at: Option<DateTime<Utc>>,
    /// A choice made on another device since, when it was made: the game goes
    /// to the line it names with the next sync that can
    /// ([`crate::versions`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_follow: Option<DateTime<Utc>>,
    /// The platforms ([`crate::savelib::save_scope`]) the user has converted
    /// its saves from or to by hand, as this device knows
    /// ([`crate::converted::by_hand`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub by_hand: Vec<String>,
}

/// Files of a version that are not among the game's saves on this device:
/// a restore of it left them out (no save location here holds them), and so
/// they were never written here. The device is at that version all the
/// same: its saves are compared with them along, and a version it makes
/// takes them over as they are (`sync`'s carry). A file that is not here
/// says nothing about whether it was deleted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LeftOut {
    /// The version they are files of. They count while the device is at it.
    pub of: String,
    /// Their paths in the save line.
    pub paths: Vec<String>,
}

/// Saves of a version from the cloud that have no folder on this device
/// ([`GameState::unplaced`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Unplaced {
    /// The folder that holds them, as the version names it (`root/path`).
    pub folder: String,
    /// That folder on the device that made the version, as a path there,
    /// when the version says (`D:\Games\X\saves`).
    pub there: Option<String>,
    /// The name of that device.
    pub device: String,
    /// How many of the version's files are in it.
    pub files: usize,
}

/// What was seen of a session of a game (`sync::watched`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Watched {
    /// When it began: which session this is about.
    pub since: DateTime<Utc>,
    /// The content of the saves as it began, or what this device uploaded
    /// or downloaded since. `None`: there were none, or they couldn't be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    /// The content of the last version of its progress that this device put beside
    /// the history since (`sync::own`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept: Option<String>,
    /// The content it left. `None` while it goes on, and for good when nobody
    /// saw it end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    /// The device slept in the middle of it, by the time its end was seen.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub slept: bool,
}

/// When artwork was last picked automatically for a game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoArt {
    pub at: DateTime<Utc>,
    /// SteamGridDB could be asked then (the user had an API key).
    #[serde(default)]
    pub sgdb: bool,
}

/// A version made on this device that couldn't be uploaded complete: a pack
/// it took files from was gone from the cloud, and their content was nowhere
/// any more. What it brought itself is kept in local-backups; the game's
/// saves tab shows it once, until the user dismisses it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "UnsentSave")]
pub struct Unsent {
    pub id: String,
    pub created_at: DateTime<Utc>,
    pub total_size: u64,
    #[serde(default)]
    pub file_count: usize,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub platform: String,
    /// When it was taken off the queue.
    pub at: DateTime<Utc>,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// What the file says this device synced last once it counts as at no version any more
/// ([`GameState::was_at_one`]), and nobody has chosen yet whose saves are to stay.
/// Ludonimbus 1.1.1 reads only that, and writes it back as it was. A device that never
/// synced looks up what its saves equal there, and older ones are replaced unasked. To
/// one that was at a version the line no longer has, they are changed, and it asks.
pub(crate) const NOT_CHOSEN: &str = "00000000000000000000000000";

impl GameState {
    fn as_1_1_1_reads_it(&mut self) {
        if self.last_synced_id.is_none() && self.was_at_one {
            self.last_synced_id = Some(NOT_CHOSEN.to_string());
        }
    }

    fn as_it_is(&mut self) {
        if self.last_synced_id.as_deref() == Some(NOT_CHOSEN) {
            self.last_synced_id = None;
            self.was_at_one = true;
            // 1.1.1 wrote the file since, and dropped how they came to be.
            if self.came.own().is_none() {
                self.came = Came::unseen();
            }
        }
    }

    /// What stays of a game that leaves the library, for when it is added again: how
    /// far this device counted its own versions of it, and what is known of the saves
    /// that stay where they are.
    pub fn once_removed(self) -> Option<GameState> {
        let (counter, came) = (self.counter, self.came);
        (counter > 0 || !came.is_unknown()).then(|| GameState { counter, came, ..GameState::default() })
    }

    /// Whether it has synced on this line, also when it counts as at none of its
    /// versions now.
    pub fn has_synced(&self) -> bool {
        self.last_synced_id.is_some() || self.was_at_one
    }

    /// What this device synced last, for [`crate::cloud::decide`].
    pub fn base(&self) -> Option<Base> {
        Some(Base {
            id: self.last_synced_id.clone()?,
            vv: self.last_synced_vv.clone(),
            content_hash: self.last_synced_hash.clone().unwrap_or_default(),
            by: self.last_synced_by.clone(),
            knows: self.last_synced_knows.clone(),
        })
    }

    /// `n` is one of this device's counts from now on: no other version gets
    /// it.
    pub fn use_count(&mut self, n: u64) {
        self.published.get_or_insert(self.counter);
        self.counter = self.counter.max(n);
    }

    /// The highest count of this device whose version went up, or that stands
    /// for saves given up here ([`GameState::count_given_up`]). The others may
    /// be nobody's: a version can be put aside before it goes up. 1.1.1 and
    /// older didn't tell the two apart; from a state of theirs every one used
    /// so far counts as gone up, so that a new version doesn't claim to have
    /// more of this device's in it than it does.
    pub fn went_up(&self) -> u64 {
        self.published.unwrap_or(self.counter)
    }

    /// The version with the count `n` went up.
    pub fn note_went_up(&mut self, n: u64) {
        self.published = Some(self.went_up().max(n));
    }

    /// The user gives up saves here that no version has, and nobody can tell
    /// whose they were: they take this device's next count, after `last`, the
    /// highest in the line. The versions made here from now on take the place of
    /// that one, too, so that whoever played those saves and hasn't uploaded them
    /// is asked (`cloud::lineage`). Returns it.
    pub fn count_given_up(&mut self, last: u64) -> u64 {
        let n = self.counter.max(last) + 1;
        self.use_count(n);
        self.note_went_up(n);
        n
    }

    /// The files of the version this device is at that are not among the
    /// game's saves here ([`LeftOut`]), by their paths in the save line.
    pub fn left_out_now(&self) -> &[String] {
        match &self.left_out {
            Some(l) if self.last_synced_id.as_ref().map_or(self.was_at_one, |at| *at == l.of) => &l.paths,
            _ => &[],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ConflictInfo {
    /// The newest of the versions to choose from.
    pub cloud_id: String,
    pub cloud_device: String,
    pub cloud_created_at: DateTime<Utc>,
    pub local_hash: String,
    pub detected_at: DateTime<Utc>,
    /// Every version to choose from, oldest first: one normally, several
    /// when the line itself has forked.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<String>,
    /// The saves on this device are one more choice.
    #[serde(default = "yes")]
    pub local_is_candidate: bool,
    /// See [`crate::sync::Outcome::Conflict`].
    #[serde(default)]
    pub who_changed: WhoChanged,
}

fn yes() -> bool {
    true
}

/// The lock of the state file `path`.
fn lock(path: &std::path::Path) -> Result<FileLock> {
    FileLock::acquire(&path.with_file_name("state.lock"), Duration::from_secs(10))
}

/// The state as the file has it. No file is an empty state. A file that
/// can't be read (another program kept it open longer than
/// [`util::read_retrying`] waits) is an error: an empty state written back
/// over it would forget every game's sync. One that isn't valid JSON is kept
/// beside it as `state.json.broken`, and the state starts empty.
fn try_read(path: &std::path::Path) -> Result<State> {
    match util::read_retrying(path) {
        Ok(bytes) => {
            let mut s: State = serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                let _ = moment::copy(path, path.with_extension("json.broken"));
                crate::logger::log("sync", format!("{} isn't valid ({e}); kept as state.json.broken, starting empty", path.display()));
                State::default()
            });
            s.games.values_mut().for_each(GameState::as_it_is);
            Ok(s)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(State::default()),
        Err(e) => Err(anyhow::Error::new(e).context(crate::tr!("无法读取 {}", "Can't read {}", path.display()))),
    }
}

/// [`try_read`] for looking only: an unreadable file looks empty.
fn read() -> State {
    try_read(&paths::state_file()).unwrap_or_default()
}

pub fn load() -> State {
    read()
}

pub fn game(key: &str) -> GameState {
    read().games.get(key).cloned().unwrap_or_default()
}

pub fn update<T>(f: impl FnOnce(&mut State) -> T) -> Result<T> {
    // Named once: what is read and what is written are the same file.
    let path = paths::state_file();
    let _guard = lock(&path)?;
    let mut s = try_read(&path)?;
    let out = f(&mut s);
    s.games.values_mut().for_each(GameState::as_1_1_1_reads_it);
    util::atomic_write(&path, &serde_json::to_vec_pretty(&s)?)?;
    Ok(out)
}

pub fn update_game<T>(key: &str, f: impl FnOnce(&mut GameState) -> T) -> Result<T> {
    update(|s| f(s.games.entry(key.to_string()).or_default()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A program that keeps the state file open (a virus scanner, the
    /// indexer) makes an update fail; it never writes an empty state over
    /// every game's sync.
    #[cfg(windows)]
    #[test]
    fn an_update_never_writes_over_a_state_it_could_not_read() {
        use std::os::windows::fs::OpenOptionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let mut env = crate::paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", tmp.path());
        update_game("a", |g| g.last_synced_id = Some("01JA".into())).unwrap();
        let before = std::fs::read(paths::state_file()).unwrap();

        // Opened without sharing: nobody else can open it while it is held.
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(paths::state_file()).unwrap();
        assert!(update_game("b", |g| g.last_synced_id = Some("01JB".into())).is_err());
        drop(held);

        assert_eq!(std::fs::read(paths::state_file()).unwrap(), before);
        assert_eq!(game("a").last_synced_id.as_deref(), Some("01JA"));
        update_game("b", |g| g.last_synced_id = Some("01JB".into())).unwrap();
        assert_eq!(game("a").last_synced_id.as_deref(), Some("01JA"));
    }

    /// Which of this device's counts went up. From a state of 1.1.1 or older
    /// every one it used may have, and an empty note isn't "none".
    #[test]
    fn which_counts_went_up() {
        let mut g: GameState = serde_json::from_str(r#"{ "counter": 5 }"#).unwrap();
        assert_eq!((g.published, g.went_up()), (None, 5));
        g.use_count(6);
        assert_eq!((g.counter, g.went_up()), (6, 5), "the 6th is only made");
        g.use_count(4);
        g.note_went_up(3);
        assert_eq!((g.counter, g.went_up()), (6, 5));
        g.note_went_up(6);
        assert_eq!((g.counter, g.went_up()), (6, 6));

        let mut new = GameState::default();
        new.use_count(1);
        assert_eq!((new.published, new.went_up()), (Some(0), 0));
        let read: GameState = serde_json::from_value(serde_json::to_value(&new).unwrap()).unwrap();
        assert_eq!((read.counter, read.published), (1, Some(0)));

        // Saves that are given up here and in no version take the next count after this
        // device's own and after what the line has of it. It never goes up again for
        // anything else.
        let mut g = GameState { counter: 3, published: Some(2), ..GameState::default() };
        assert_eq!((g.count_given_up(1), g.counter, g.went_up()), (4, 4, 4));
        assert_eq!((g.count_given_up(9), g.counter, g.went_up()), (10, 10, 10));
    }

    /// A device that was at a version, counts as at none now and hasn't chosen yet says so
    /// where 1.1.1 reads it, and knows it again once that one wrote the file. One that
    /// never synced, or that added the game again, says nothing.
    #[test]
    fn what_the_file_says_of_a_device_at_no_version() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = crate::paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", tmp.path());
        let own = |said: serde_json::Value| -> Came { serde_json::from_value(said).unwrap() };
        let begun = own(serde_json::json!({ "own": "begun", "kept": ["a2"] }));
        let in_file = || -> serde_json::Value { serde_json::from_slice(&std::fs::read(paths::state_file()).unwrap()).unwrap() };
        let left = GameState { was_at_one: true, came: begun.clone(), ..GameState::default() };
        for (st, says) in [(left, Some("00000000000000000000000000")), (GameState { came: begun.clone(), ..GameState::default() }, None)] {
            update_game("g", |g| *g = st.clone()).unwrap();
            let mut file = in_file();
            assert_eq!(file["games"]["g"]["lastSyncedId"].as_str(), says);
            let read = |came: Came| {
                let g = game("g");
                assert_eq!((g.last_synced_id, g.was_at_one, g.came), (None, says.is_some(), came));
            };
            read(begun.clone());
            // 1.1.1 drops what it doesn't know.
            file["games"]["g"].as_object_mut().unwrap().remove("came");
            std::fs::write(paths::state_file(), file.to_string()).unwrap();
            read(if says.is_some() { Came::unseen() } else { Came::default() });
        }

        // A game is taken out of the library while nobody has settled whose saves are to
        // stay, and added again. Its saves are where they were.
        let at_one = GameState { last_synced_id: Some("a1".into()), last_synced_hash: Some("a1".into()), ..GameState::default() };
        assert!(at_one.clone().once_removed().is_none());
        let counted = GameState { counter: 3, ..at_one }.once_removed().unwrap();
        assert_eq!((counted.counter, counted.last_synced_id, counted.came), (3, None, Came::default()));

        let begun: Came = serde_json::from_value(serde_json::json!({ "own": "begun", "kept": ["a2"] })).unwrap();
        let own = GameState { came: begun.clone(), last_synced_id: Some("a2".into()), ..GameState::default() };
        let left = own.once_removed().unwrap();
        assert_eq!((left.last_synced_id, left.came), (None, begun));
        assert!(!GameState { was_at_one: true, counter: 1, ..GameState::default() }.once_removed().unwrap().was_at_one);
    }

    #[test]
    fn a_broken_state_file_is_kept_aside() {
        let tmp = tempfile::tempdir().unwrap();
        let mut env = crate::paths::TestEnv::new();
        env.set("LUDONIMBUS_HOME", tmp.path());
        std::fs::create_dir_all(paths::data_dir()).unwrap();
        std::fs::write(paths::state_file(), b"{ not json").unwrap();
        update_game("a", |g| g.last_synced_id = Some("01JA".into())).unwrap();
        assert_eq!(std::fs::read(paths::state_file().with_extension("json.broken")).unwrap(), b"{ not json");
        assert_eq!(game("a").last_synced_id.as_deref(), Some("01JA"));
    }
}
