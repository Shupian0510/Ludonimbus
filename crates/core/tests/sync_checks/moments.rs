//! The moments of what a device does: every request to the cloud, and every
//! file of the game's and of Ludonimbus's own that is about to change
//! ([`ludonimbus_core::moment`]). Each has a name that stays the same from
//! run to run, and at one of them something can happen.

use super::story::{Group, When};
use anyhow::{anyhow, Result};
use ludonimbus_core::cloud::memory::Memory;
use ludonimbus_core::cloud::store::{Entry, Store};
use ludonimbus_core::cloud::{v2, Unavailable};
use ludonimbus_core::lockfile::FileLock;
use ludonimbus_core::moment::What;
use std::collections::HashMap;
use std::io;
use std::panic;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

/// What the program is said to have ended with: nothing catches it but
/// [`super::world::Device::act`].
pub const ENDED: &str = "the program ended";
/// What a request says that doesn't get to the cloud.
pub const AWAY: &str = "out of reach";

/// What happens at the moment chosen for it.
pub enum Happens {
    Offline,
    Fails,
    /// Only at the moment of a file.
    Held,
    Refused,
    Ends,
    /// Somebody else does something first; `waits`: they need the lock of the
    /// game on this device.
    First {
        waits: bool,
        act: Box<dyn FnOnce() + Send>,
    },
}

/// Why something isn't done.
enum No {
    Away,
    Failed,
    Refused,
}

#[derive(Default)]
struct Course {
    offline: bool,
    /// The program has ended: what is left to do on the way out isn't done.
    ended: bool,
    /// The file that another program has, or the folder.
    held: Option<PathBuf>,
    plan: Option<(When, Happens)>,
    /// The moment of `plan` was one where nothing else can happen: the next
    /// that allows it.
    due: bool,
    /// Which moment it was.
    came: Option<(String, usize)>,
    /// How many of each name there were, and of each group.
    names: HashMap<String, usize>,
    groups: HashMap<Group, usize>,
    seen: Vec<(Group, String, usize)>,
}

/// The moments of one act of a device.
pub struct Moments {
    /// The device's data folder, the one with its games and the game's saves,
    /// to call files by names that are the same everywhere.
    home: PathBuf,
    games: PathBuf,
    saves: PathBuf,
    key: String,
    /// Something is to happen at one of them, so they get their names. That
    /// takes a tenth of the time of a story.
    named: bool,
    course: Mutex<Course>,
}

impl Moments {
    pub fn new([home, games, saves]: [&Path; 3], key: &str, offline: bool, plan: Option<(When, Happens)>) -> Arc<Moments> {
        let named = plan.is_some();
        let course = Mutex::new(Course { offline, plan, ..Course::default() });
        let [home, games, saves] = [home, games, saves].map(Path::to_path_buf);
        Arc::new(Moments { home, games, saves, key: key.to_string(), named, course })
    }

    fn course(&self) -> MutexGuard<'_, Course> {
        self.course.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The moment something happened at.
    pub fn came(&self) -> Option<When> {
        self.course().came.clone().map(|(name, nth)| When::Named(name, nth))
    }

    /// Every moment there was, where they have names.
    pub fn seen(&self) -> Vec<(Group, When)> {
        self.course().seen.iter().map(|(group, name, nth)| (*group, When::Named(name.clone(), *nth))).collect()
    }

    /// Somebody else can do something now: no lock is held that they may wait
    /// for, and nothing is being read that others read under a lock of the
    /// whole program (the settings, for where Steam is).
    fn free(&self, name: &str, waits: bool) -> bool {
        let of_game = waits.then(|| format!("locks/sync-{}.lock", self.key));
        let locks = ["config.lock", "state.lock"].into_iter().chain(of_game.as_deref());
        name != "read config.json" && !locks.into_iter().any(|lock| FileLock::is_held(&self.home.join(lock)))
    }

    /// The moment `name` is there, for this file if it is that of one.
    fn at(&self, group: Group, name: String, file: Option<&Path>) -> Result<(), No> {
        let mut c = self.course();
        if c.ended {
            return Err(No::Failed);
        }
        let nth = c.names.entry(name.clone()).or_default();
        let this = (name, *nth);
        *nth += 1;
        let of_group = c.groups.entry(group).or_default();
        let in_group = *of_group;
        *of_group += 1;
        c.seen.push((group, this.0.clone(), this.1));
        let now = c.due
            || c.plan.as_ref().is_some_and(|(when, _)| match when {
                When::Named(name, nth) => (name, nth) == (&this.0, &this.1),
                When::Nth(of, nth) => (*of, *nth) == (group, in_group),
                When::One(_) => false,
            });
        if now && matches!(c.plan, Some((_, Happens::First { waits, .. })) if !self.free(&this.0, waits)) {
            c.due = true;
            return Ok(());
        }
        let happens = now.then(|| c.plan.take()).flatten().map(|(_, happens)| happens);
        if let Some(happens) = happens {
            c.due = false;
            c.came = Some(this);
            match happens {
                Happens::Offline => c.offline = true,
                Happens::Fails if group == Group::Requests => return Err(No::Away),
                Happens::Fails => return Err(No::Failed),
                Happens::Held => c.held = file.map(Path::to_path_buf),
                Happens::Refused => return Err(No::Refused),
                Happens::Ends => {
                    c.ended = true;
                    drop(c);
                    panic::resume_unwind(Box::new(ENDED));
                }
                Happens::First { act, .. } => {
                    drop(c);
                    act();
                    return Ok(());
                }
            }
        }
        match (c.offline && group == Group::Requests, &c.held, file) {
            (true, ..) => Err(No::Away),
            (_, Some(held), Some(file)) if file.starts_with(held) => Err(No::Failed),
            _ => Ok(()),
        }
    }

    /// What a file is called: from its place among the saves or in the data
    /// folder, without what differs from run to run.
    fn file(&self, path: &Path) -> (Group, String) {
        if let Ok(save) = path.strip_prefix(&self.saves) {
            let name = save.to_string_lossy().replace('\\', "/");
            return (Group::Saves, if name.is_empty() { "the saves".into() } else { name });
        }
        // Beside the saves: a second copy of them, or Steam's files.
        let (group, place) = match path.strip_prefix(&self.games) {
            Ok(file) => (Group::Saves, file),
            Err(_) => (Group::Files, path.strip_prefix(&self.home).unwrap_or(path)),
        };
        let parts: Vec<String> = place.iter().map(|p| p.to_string_lossy()).filter(|p| *p != self.key).map(|p| plain(&self.of_the_game(&p))).collect();
        (group, parts.join("/"))
    }

    /// The name of a file with the game's id in it, without that.
    fn of_the_game(&self, name: &str) -> String {
        let id = name.split_once('.').map_or(name, |(stem, _)| stem);
        match id == self.key || id.strip_suffix(&self.key).is_some_and(|before| before.ends_with('-')) {
            true => name.replacen(&self.key, "<game>", 1),
            false => name.to_string(),
        }
    }

    /// For [`ludonimbus_core::moment::watch`].
    pub fn at_file(&self, what: What, path: &Path) -> io::Result<()> {
        if !self.named {
            return Ok(());
        }
        let (group, file) = self.file(path);
        let verb = match what {
            What::Lock => "lock",
            What::Read => "read",
            What::Write => "write",
            What::Swap => "swap",
            What::Remove => "remove",
        };
        self.at(group, format!("{verb} {file}"), Some(path)).map_err(|_| io::Error::other("it isn't to be"))
    }

    fn at_request(&self, name: impl FnOnce() -> String) -> Result<()> {
        let went = match self.named {
            true => self.at(Group::Requests, name(), None),
            false if self.course().offline => Err(No::Away),
            false => Ok(()),
        };
        went.map_err(|no| match no {
            No::Away => Unavailable(AWAY.into()).into(),
            No::Failed | No::Refused => anyhow!("the cloud refuses it"),
        })
    }
}

/// A file's name without an id or a number in it.
fn plain(name: &str) -> String {
    let (stem, rest) = name.split_once('.').map_or((name, String::new()), |(stem, rest)| (stem, format!(".{rest}")));
    match stem {
        s if v2::is_snapshot_id(s) => format!("<id>{rest}"),
        s if s.len() > 12 && s.chars().any(|c| c.is_ascii_digit()) => format!("<name>{rest}"),
        _ => name.to_string(),
    }
}

/// The cloud as one device reaches it, for one act.
#[derive(Clone)]
pub struct Link {
    pub cloud: Arc<Memory>,
    /// Tells the clouds of two worlds apart, where a device keeps what it
    /// read from one.
    pub scope: String,
    pub moments: Arc<Moments>,
}

/// What a path in the cloud is, in a word.
fn thing(path: &str) -> String {
    let parts: Vec<&str> = path.split('/').collect();
    let word = match parts[..] {
        [""] => "everything",
        ["format.json"] => "format",
        ["devices"] => "devices",
        ["devices", _] => "device",
        ["library"] => "cards",
        ["library", _] => "card",
        ["games"] => "games",
        ["games", _] => "game folder",
        ["games", _, "game.json"] => "game",
        ["games", _, "packs"] => "packs",
        ["games", _, "packs", _] => "pack",
        ["games", _, "saves"] => "lines",
        ["games", _, "saves", _] => "versions",
        ["games", _, "saves", _, "index.json"] => "index",
        ["games", _, "saves", _, "trash", ..] => "trash",
        ["games", _, "saves", _, file] if file.strip_suffix(".json").is_some_and(v2::is_snapshot_id) => "version",
        ["games", _, "snapshots", ..] => "old version",
        _ => return plain(parts.last().unwrap_or(&"")),
    };
    word.to_string()
}

impl Link {
    fn ask<T>(&self, what: &str, path: &str, f: impl FnOnce() -> Result<T>) -> Result<T> {
        self.moments.at_request(|| format!("{what} {}", thing(path)))?;
        f()
    }

    /// The same for what changes something: it can also be done and the
    /// answer lost.
    fn change<T>(&self, what: &str, path: &str, f: impl FnOnce() -> Result<T>) -> Result<T> {
        self.moments.at_request(|| format!("{what} {}", thing(path)))?;
        let done = f()?;
        self.moments.at_request(|| format!("after {what} {}", thing(path)))?;
        Ok(done)
    }
}

impl Store for Link {
    fn kind(&self) -> &'static str {
        "memory"
    }
    fn label(&self) -> String {
        "memory".to_string()
    }
    fn check(&self) -> Result<()> {
        self.ask("check", "", || Ok(()))
    }
    fn list(&self, dir: &str) -> Result<Vec<Entry>> {
        self.ask("list", dir, || self.cloud.list(dir))
    }
    fn read(&self, path: &str) -> Result<Option<Vec<u8>>> {
        self.ask("read", path, || self.cloud.read(path))
    }
    fn download(&self, path: &str, dest: &Path) -> Result<()> {
        self.ask("get", path, || self.cloud.download(path, dest))
    }
    fn write(&self, path: &str, data: &[u8]) -> Result<()> {
        self.change("put", path, || self.cloud.write(path, data))
    }
    fn upload(&self, path: &str, src: &Path) -> Result<()> {
        self.change("put", path, || self.cloud.upload(path, src))
    }
    fn remove(&self, path: &str) -> Result<()> {
        self.change("remove", path, || self.cloud.remove(path))
    }
    fn cache_scope(&self) -> Option<String> {
        Some(self.scope.clone())
    }
}

/// Whatever the modules of a sync do with a file has a moment: what goes past
/// moment.rs can't be tried here. (Asking whether a file is there and making a
/// folder have none. util.rs and lockfile.rs, which others write and lock
/// with, have theirs inside.)
#[test]
fn nothing_goes_past_the_moments() {
    const MODULES: [&str; 17] = [
        "cloud/cached.rs",
        "cloud/client.rs",
        "cloud/library.rs",
        "cloud/line.rs",
        "cloud/packs.rs",
        "cloud/retention.rs",
        "cloud/saves.rs",
        "bind.rs",
        "config.rs",
        "games.rs",
        "join.rs",
        "pause.rs",
        "placement.rs",
        "snapshot.rs",
        "state.rs",
        "switch.rs",
        "versions.rs",
    ];
    const PAST: [&str; 12] = [
        "fs::read(",
        "fs::read_to_string(",
        "fs::read_dir(",
        "fs::write(",
        "fs::copy(",
        "fs::rename(",
        "fs::remove_file(",
        "fs::remove_dir(",
        "fs::remove_dir_all(",
        "File::open(",
        "File::create(",
        "OpenOptions",
    ];
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let sync = std::fs::read_dir(src.join("sync")).unwrap().map(|entry| entry.unwrap().path());
    let mut past = Vec::new();
    for file in MODULES.iter().map(|name| src.join(name)).chain(sync) {
        let text = std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        for (n, line) in text.lines().enumerate().take_while(|(_, line)| *line != "mod tests {") {
            let code = line.split("//").next().unwrap_or_default();
            // The computer's name isn't one of the files a sync goes by.
            if PAST.iter().any(|past| code.contains(past)) && !code.contains("/etc/hostname") {
                past.push(format!("{}:{}: {}", file.display(), n + 1, line.trim()));
            }
        }
    }
    assert!(past.is_empty(), "moment.rs has a function of the same name for these:\n{}", past.join("\n"));
}
