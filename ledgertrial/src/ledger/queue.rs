//! Whose turn it is with the database: one program at a time, for reading
//! too.
//!
//! A program first takes the lock of the system on `sync.lock.guard`, as in
//! [`crate::lockfile`]. That lock alone won't do: some places have none, and a
//! program may fail to get it where the others don't (it may not open the
//! file, or has too many open). It would go its own way then, and the
//! database would be broken within seconds. So everybody also puts down a
//! file that says who it is, whether it has the lock or not, and that file
//! alone keeps the others away.
//!
//! A program that is ended leaves its file behind. Whoever took it away to
//! put its own there could take away the next one's instead, as another has
//! just done the same. So nobody does. The files stand in a row (`sync.lock`,
//! `sync.lock.2`, `sync.lock.3`), and one gets its turn like this:
//!
//! 1. It looks at them from the first on and goes past those that nobody
//!    wants any more. At one that is somebody's it waits, and starts again.
//! 2. After the last one it puts down its own and writes into it who it is.
//!    That can fail, on a full disk say, and the file stays there all the same.
//!    So as long as there are any it first tries whether it can write at all,
//!    into another file: else there would be one more every time.
//! 3. It looks at them again. Nobody may stand behind its own: whoever does
//!    came past because writing took so long, and goes first. Then, those in
//!    front must be as they were, and its own must still be there. If not, it
//!    writes into its own that nobody wants it, and starts again.
//! 4. When it is done it removes them: those behind its own, then the first,
//!    the second and so on, its own last.
//!
//! Nobody else ever removes any, not even its own.
//!
//! On Windows nobody can remove a file that another program keeps open for
//! itself. So there it doesn't look whether its own is still there: it would
//! have to wait until the virus scanner has read what was just written, 4 ms
//! every time.
//!
//! Nobody wants a file any more when
//! - its program is gone, and the system says so. One that can't be seen from
//!   here (in a container, on another computer) counts as there,
//! - it says so itself: it begins with an `x`,
//! - it was put down by a program that had the lock of the system, and now
//!   this one has it,
//! - it doesn't say whose it is, and hasn't changed for two seconds in which
//!   this program looked at it all the time. It is either just being written,
//!   or the program was ended or the power went before it was. The date of the
//!   file and the clock don't count: after a power cut the clock may be wrong.
//!
//! All orders in which two and three programs can take these steps were
//! walked, with any step taking so long that the others count its file as left
//! behind, and with programs ended before any of them: never do two have a
//! turn at once. Leave out a part of 3, change the order in 3 or 4, or let
//! somebody else remove a file, and two do. The tests below play the orders in
//! which that happened, and many more by chance.
//!
//! Whoever has just had its turn would mostly have the next one as well: it is
//! back before any of those that wait looks again. While it writes one record
//! after the other on a slow disk, they would wait until they give up. So all
//! that wait have a lock on `sync.lock.wait` together. Whoever is back that
//! soon looks whether anybody has one, and lets them go first; where there are
//! no locks to tell, it does so every time. (One that can't have this lock
//! where the others can isn't seen, and may wait for long.) And who has waited
//! longer looks more often. This is only about who is quicker: whose turn it
//! is, the row alone says.
//!
//! Another version must stand in the same row: the names of the files stay as
//! they are, and so does what is in them ([`Holder`]).

use crate::moment::{self, What};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, ErrorKind, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant, SystemTime};

/// The first file of the row.
const FIRST: &str = "sync.lock";

/// How a file begins that its program doesn't want any more.
const LEFT: u8 = b'x';

/// How long is waited for what.
#[derive(Clone, Copy)]
pub(super) struct Patience {
    /// For a turn. After that the others are busy, and nothing is broken.
    pub turn: Duration,
    /// Until one looks again, at first ([`Patience::until_next_look`]). With the
    /// 40 ms of [`crate::lockfile`], programs that write all the time wait five
    /// to eight times as long.
    pub look: Duration,
    /// Until a file that doesn't say whose it is counts as left behind.
    pub unsaid: Duration,
    /// Not looked at for so long: counted from the start again. The device may
    /// have been asleep, and the program that is writing the file with it.
    pub gap: Duration,
    /// Until a turn isn't one that this program has just had any more. By then
    /// those that wait have looked anyway.
    pub just: Duration,
    /// For those that wait, when it has just had its turn: each of them looks two
    /// or three times meanwhile.
    pub others: Duration,
}

pub(super) const PATIENCE: Patience = Patience {
    turn: Duration::from_secs(10),
    look: Duration::from_millis(1),
    unsaid: Duration::from_secs(2),
    gap: Duration::from_millis(500),
    just: Duration::from_millis(20),
    others: Duration::from_millis(3),
};

impl Patience {
    /// Who has waited longer looks more often, and so comes before the others.
    /// If all look as often, one of many may be passed by a hundred times: on
    /// Windows they all wake at the same moment, one after the other.
    fn until_next_look(&self, waited: Duration) -> Duration {
        self.look / (1 + waited.as_millis() as u32 / 250).min(4)
    }
}

/// Why this program doesn't get a turn.
#[derive(Debug)]
pub(super) enum No {
    /// Others had it all the time.
    Busy,
    /// This file is of a program that can't be seen from here. It may be long
    /// gone, and then only the user can tell.
    Unseen { file: PathBuf, computer: String, pid: u32, since: Option<SystemTime> },
    /// This file can't be read or made.
    Trouble(PathBuf, io::Error),
}

/// This program's turn, until it is dropped.
pub(super) struct Turn {
    row: Row,
    /// Those in front of its own, as they were.
    front: Vec<Seen>,
    /// Those behind its own that nobody wants, but for those that don't say
    /// whose they are.
    behind: Vec<(usize, Seen)>,
    /// `None`: there is no room on the disk for it, and it has the lock of the
    /// system. That will do for reading: whoever writes without that lock is
    /// kept away by SQLite's own, and shows in the checksums if not.
    own: Option<Own>,
    _guard: Option<Locked>,
    /// The system says that it has no locks here of the kind SQLite uses.
    pub no_locks: bool,
    /// Until when it would have waited.
    pub until: Instant,
}

impl Turn {
    pub fn take(dir: &Path, patience: Patience) -> Result<Turn, No> {
        let first = dir.join(FIRST);
        // What is wrong with the folder shows when its own file is made.
        let _ = std::fs::create_dir_all(dir);
        let mut wait = Wait::new(dir, patience);
        wait.lets_others_go_first();
        let (guard, no_locks) = lock_guard(&dir.join(format!("{FIRST}.guard")), &mut wait)?;
        let me = Me::known().map_err(|e| No::Trouble(first.clone(), e))?;
        let row = Row { first, me, guarded: guard.is_some() };

        let mut looks = false;
        loop {
            // 1. Past all that nobody wants any more. The first time it doesn't look: mostly there is none, and one that is there keeps it from
            // making its own.
            let first = !std::mem::replace(&mut looks, true);
            let front = match first {
                true => Vec::new(),
                false => match row.past(&mut wait) {
                    Ok(front) => front,
                    Err(no) => {
                        wait.again(no)?;
                        continue;
                    }
                },
            };

            // 2. Its own after them.
            let place = front.len();
            let own = match Own::put_down(&row, place) {
                Ok(own) => Some(own),
                Err(_) if first => continue,
                Err(e) if is_full(&e) && row.guarded => None,
                Err(e) => {
                    let quicker = e.kind() == ErrorKind::AlreadyExists;
                    wait.again(if quicker { No::Busy } else { No::Trouble(row.at(place), e) })?;
                    continue;
                }
            };

            // 3. Nobody behind it, those in front as they were, its own there. On every other way out of here its own is dropped, and says that
            // nobody wants it.
            let mut behind = Vec::new();
            if let Some(own) = &own {
                behind = loop {
                    match row.behind(place) {
                        Ok(behind) => break behind,
                        Err(no) => wait.again(no)?,
                    }
                };
                if !(front.iter().enumerate().all(|(place, seen)| row.has(place, seen)) && own.is_there()) {
                    wait.again(No::Busy)?;
                    continue;
                }
            }
            return Ok(Turn { row, front, behind, own, _guard: guard, no_locks, until: wait.until });
        }
    }

    /// Whether it can be written. Not when there wasn't even room for its own
    /// file.
    pub fn can_write(&self) -> bool {
        self.own.is_some()
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        // 4.
        if let Some(own) = self.own.take() {
            for (place, seen) in self.behind.iter().rev().map(|(place, seen)| (*place, seen)).chain(self.front.iter().enumerate()) {
                if self.row.has(place, seen) {
                    let _ = moment::remove_file(self.row.at(place));
                }
            }
            own.remove();
        }
        ours().last = Some(Instant::now());
    }
}

/// Opens a file that is only there to be locked. Nobody ever removes it.
fn open_to_lock(at: &Path) -> io::Result<File> {
    // To be read as well: on some network drives a lock can't be shared else.
    system::stays(OpenOptions::new().read(true).write(true).create(true).truncate(false)).open(at)
}

/// The lock of the system on such a file, until it is dropped.
struct Locked(File);

impl Drop for Locked {
    fn drop(&mut self) {
        // Before the handle closes: Windows may let go of a lock some time after that.
        let _ = self.0.unlock();
    }
}

/// The lock of the system on this file; `None` when there is none here, or it
/// can't be had this time. And whether the system says that it has none of the
/// kind SQLite uses.
///
/// That is tried on this file and never on the database: letting go of it there
/// would let go of SQLite's own (howtocorrupt.html, 2.2).
fn lock_guard(at: &Path, wait: &mut Wait) -> Result<(Option<Locked>, bool), No> {
    let Ok(guard) = moment::before(What::Write, at).and_then(|()| open_to_lock(at)) else { return Ok((None, false)) };
    let no_locks = moment::before(What::Lock, at).and_then(|()| system::try_sqlites_lock(&guard)).is_err_and(|e| unsupported(&e));
    loop {
        match moment::before(What::Lock, at).map_err(TryLockError::Error).and_then(|()| guard.try_lock()) {
            Ok(()) => return Ok((Some(Locked(guard)), no_locks)),
            Err(TryLockError::WouldBlock) => wait.again(No::Busy)?,
            Err(TryLockError::Error(_)) => return Ok((None, no_locks)),
        }
    }
}

/// The files of a folder that stand in a row, and who looks at them.
struct Row {
    first: PathBuf,
    me: &'static Me,
    /// It has the lock of the system.
    guarded: bool,
}

impl Row {
    fn at(&self, place: usize) -> PathBuf {
        match place {
            0 => self.first.clone(),
            n => self.first.with_file_name(format!("{FIRST}.{}", n + 1)),
        }
    }

    /// The file at this place, `None` when there is none. An error is neither:
    /// there may be one.
    fn look(&self, place: usize) -> io::Result<Option<Seen>> {
        let file = match moment::open(self.at(place)) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            file => file?,
        };
        let changed = file.metadata()?.modified().ok();
        let mut text = Vec::new();
        // No program writes more than that.
        Read::take(&file, 1024).read_to_end(&mut text)?;
        Ok(Some(Seen { text, changed }))
    }

    fn has(&self, place: usize, seen: &Seen) -> bool {
        self.look(place).is_ok_and(|now| now.as_ref() == Some(seen))
    }

    /// The files from this place on, up to the first place with none.
    fn from(&self, place: usize) -> Result<Vec<(usize, Seen, Whose)>, No> {
        let mut found = Vec::new();
        for place in place.. {
            match self.look(place).map_err(|e| No::Trouble(self.at(place), e))? {
                None => break,
                Some(seen) => {
                    let whose = self.whose(place, &seen);
                    found.push((place, seen, whose));
                }
            }
        }
        Ok(found)
    }

    /// All of them, when nobody wants any.
    fn past(&self, wait: &mut Wait) -> Result<Vec<Seen>, No> {
        let mut front = Vec::new();
        let mut no = None;
        // Looks at all, also after one that is somebody's: the two seconds go by for all together that don't say whose they are.
        for (place, seen, whose) in self.from(0)? {
            match whose {
                Whose::Nobodys => {}
                Whose::Unsaid if wait.long_enough(self.at(place), &seen) => {}
                Whose::Unsaid => no = no.or(Some(No::Busy)),
                Whose::Somebodys(why) => no = Some(why),
            }
            front.push(seen);
        }
        no.map_or(Ok(front), Err)
    }

    /// Those behind this place that nobody wants. One that doesn't say whose
    /// it is isn't waited for, nor removed later: when its program has written
    /// it, it sees the one here, and goes back.
    fn behind(&self, place: usize) -> Result<Vec<(usize, Seen)>, No> {
        let mut behind = Vec::new();
        for (place, seen, whose) in self.from(place + 1)? {
            match whose {
                Whose::Nobodys => behind.push((place, seen)),
                Whose::Unsaid => {}
                Whose::Somebodys(no) => return Err(no),
            }
        }
        Ok(behind)
    }

    fn whose(&self, place: usize, seen: &Seen) -> Whose {
        if seen.text.first() == Some(&LEFT) {
            return Whose::Nobodys;
        }
        let holder = match serde_json::from_slice::<Holder>(&seen.text) {
            Ok(holder) if holder.pid != 0 => holder,
            _ => return Whose::Unsaid,
        };
        if holder.guarded && self.guarded {
            return Whose::Nobodys;
        }
        let there = match holder.me.place.compare(&self.me.place) {
            // One that this process could neither remove nor write into when it was done with it isn't among those it has now.
            Some(true) if holder.pid == std::process::id() => ours().turns.contains(&holder.turn),
            Some(true) => !system::gone(holder.pid, holder.me.started),
            Some(false) => false,
            None => {
                let (computer, pid) = (holder.me.computer.unwrap_or_default(), holder.pid);
                return Whose::Somebodys(No::Unseen { file: self.at(place), computer, pid, since: seen.changed });
            }
        };
        match there {
            true => Whose::Somebodys(No::Busy),
            false => Whose::Nobodys,
        }
    }
}

/// What is written in a file, and when that was, as the file says. Two that
/// say nothing are told apart by that: the second is at least two seconds
/// younger. It is never compared with the clock. (Nor will it do alone:
/// Windows may not write it down before the file is closed.)
#[derive(Clone, PartialEq)]
struct Seen {
    text: Vec<u8>,
    changed: Option<SystemTime>,
}

enum Whose {
    Nobodys,
    /// And why nobody else has a turn as long as it is there.
    Somebodys(No),
    Unsaid,
}

/// What a file says about its program. More can be added, but nothing here can
/// be changed: to another version it would say nothing, and count as left
/// behind.
#[derive(Serialize, Deserialize)]
struct Holder {
    pid: u32,
    /// Tells the turns of one process apart.
    turn: String,
    /// It has the lock of the system.
    guarded: bool,
    #[serde(flatten)]
    me: Me,
}

/// What stays the same for as long as a program runs.
#[derive(Clone, Serialize, Deserialize)]
struct Me {
    /// When the process started: its number is used again once it is gone.
    started: Option<u64>,
    #[serde(flatten)]
    place: Place,
    /// The computer's name, only for people: every Steam Deck is "steamdeck".
    computer: Option<String>,
}

/// Where a process number means something.
#[derive(Clone, Serialize, Deserialize)]
struct Place {
    /// Which computer.
    machine: Option<String>,
    /// Linux: which start of it, the numbers begin anew then. (On Windows the
    /// start time of a process is a date, and tells as much.)
    boot: Option<String>,
    /// Linux: whose numbers. A Flatpak has its own, and those outside mean
    /// nothing in it.
    numbers: Option<String>,
}

impl Me {
    fn known() -> io::Result<&'static Me> {
        static ME: OnceLock<Me> = OnceLock::new();
        match ME.get() {
            Some(me) => Ok(me),
            None => Me::read().map(|me| ME.get_or_init(|| me)),
        }
    }

    fn read() -> io::Result<Me> {
        let place = Place { machine: text(system::machine())?.and_then(hidden), boot: text(system::boot())?, numbers: text(system::numbers())? };
        Ok(Me { started: known(system::started(std::process::id()))?, place, computer: text(system::computer())? })
    }
}

/// `None`: this system doesn't have it, or doesn't let us see it. Any other
/// error is one, too many open files above all: a file put down without it
/// would be in everybody's way for good, as nobody could tell whether its
/// program is still there.
fn known<T>(read: io::Result<T>) -> io::Result<Option<T>> {
    match read {
        Ok(it) => Ok(Some(it)),
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::PermissionDenied | ErrorKind::Unsupported) => Ok(None),
        Err(e) => Err(e),
    }
}

fn text(read: io::Result<String>) -> io::Result<Option<String>> {
    Ok(known(read)?.map(|text| text.trim().to_string()).filter(|text| !text.is_empty()))
}

/// The number of a computer isn't to be shown to others as it is, says its
/// description. It has 32 digits: images of a system come with a word instead,
/// the same on all computers.
fn hidden(id: String) -> Option<String> {
    let hash = || blake3::Hash::from(blake3::derive_key("Ludonimbus sync.lock machine", id.as_bytes()));
    (id.len() >= 32).then(|| hash().to_hex()[..32].to_string())
}

impl Place {
    /// `Some(true)`: a process number from there is one of `here`.
    /// `Some(false)`: nothing runs there any more. `None`: can't be told.
    fn compare(&self, here: &Place) -> Option<bool> {
        let same = |a: &Option<String>, b: &Option<String>| Some(a.as_ref()? == b.as_ref()?);
        let (machine, boot, numbers) = (same(&self.machine, &here.machine), same(&self.boot, &here.boot), same(&self.numbers, &here.numbers));
        match cfg!(target_os = "linux") {
            // The same start is on the same computer.
            true if boot == Some(true) && numbers == Some(true) => Some(true),
            true if boot == Some(false) && machine == Some(true) => Some(false),
            false if machine == Some(true) => Some(true),
            _ => None,
        }
    }
}

/// What the threads of this process know together.
struct Ours {
    /// The turns they have or wait for.
    turns: BTreeSet<String>,
    /// Files that don't say whose they are, and that were watched for long
    /// enough: they aren't once more.
    left: BTreeMap<PathBuf, Seen>,
    /// When the last turn was over.
    last: Option<Instant>,
}

fn ours() -> MutexGuard<'static, Ours> {
    static OURS: Mutex<Ours> = Mutex::new(Ours { turns: BTreeSet::new(), left: BTreeMap::new(), last: None });
    OURS.lock().unwrap_or_else(|e| e.into_inner())
}

/// What tells this turn from all others. Known to the other threads before
/// there is a file that says so, and until that is gone or says `x`.
struct Name(String);

impl Name {
    fn new() -> Name {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
        let name = format!("{:x}-{:x}", now.as_nanos(), NEXT.fetch_add(1, Ordering::Relaxed));
        ours().turns.insert(name.clone());
        Name(name)
    }
}

impl Drop for Name {
    fn drop(&mut self) {
        ours().turns.remove(&self.0);
    }
}

/// This program's own file in the row. Dropped before its turn was over, it
/// stays, and says that nobody wants it any more: whoever stands behind it may
/// just be about to remove it, and would remove the next one's.
struct Own {
    path: PathBuf,
    /// It stays open: what is written into it later goes into this one,
    /// whatever has become of its name.
    file: File,
    text: Vec<u8>,
    removed: bool,
    /// After the file: that is closed first.
    _name: Name,
}

impl Own {
    fn put_down(row: &Row, place: usize) -> io::Result<Own> {
        let name = Name::new();
        let text = serde_json::to_vec(&Holder { pid: std::process::id(), turn: name.0.clone(), guarded: row.guarded, me: row.me.clone() })?;
        if place > 0 {
            // One name for all: whoever is ended before it has removed it leaves one behind, and never more.
            let trial = row.first.with_file_name(format!("{FIRST}.try"));
            let written = moment::write(&trial, &text);
            let _ = moment::remove_file(&trial);
            written?;
        }
        let path = row.at(place);
        moment::before(What::Write, &path)?;
        let file = system::removable(system::stays(OpenOptions::new().write(true).create_new(true))).open(&path)?;
        let mut own = Own { path, file, text, removed: false, _name: name };
        moment::before(What::Write, &own.path)?;
        own.file.write_all(&own.text)?;
        Ok(own)
    }

    /// Nobody else removes it. But somebody may have who thought that its
    /// program had been ended before it could write.
    fn is_there(&self) -> bool {
        system::STAYS_WHILE_OPEN || moment::read(&self.path).is_ok_and(|text| text == self.text)
    }

    /// Its turn is over.
    fn remove(mut self) {
        self.removed = self.is_there() && moment::before(What::Remove, &self.path).and_then(|()| system::remove(&self.file, &self.path)).is_ok();
    }
}

impl Drop for Own {
    fn drop(&mut self) {
        if !self.removed {
            // One byte in place: that needs no room, and it doesn't look like one that says nothing yet. (When that fails too, it says that this
            // program is there for as long as it runs. To the others it is busy then.)
            let _ = moment::before(What::Write, &self.path).and_then(|()| self.file.rewind()).and_then(|()| self.file.write_all(&[LEFT]));
        }
    }
}

/// Somebody else is there: how long that has been going on.
struct Wait {
    patience: Patience,
    until: Instant,
    /// It has seen that somebody is there.
    met: bool,
    /// The files that don't say whose they are: since when each has been the
    /// same, and when it was looked at last.
    unsaid: HashMap<PathBuf, (Seen, Instant, Instant)>,
    /// All that wait have a lock on this file, together.
    waiting: PathBuf,
    lock: Option<Locked>,
}

impl Wait {
    fn new(dir: &Path, patience: Patience) -> Wait {
        let waiting = dir.join(format!("{FIRST}.wait"));
        Wait { patience, until: Instant::now() + patience.turn, met: false, unsaid: HashMap::new(), waiting, lock: None }
    }

    /// When this program has just had its turn, and somebody waits or nobody
    /// can tell.
    fn lets_others_go_first(&self) {
        let last = ours().last;
        if last.is_some_and(|over| over.elapsed() < self.patience.just) && self.lock_waiting(File::try_lock).is_none() {
            // Not until nobody waits any more: one that is frozen waits for good.
            std::thread::sleep(self.patience.others);
        }
    }

    /// The lock that all have who wait, to share it. Or alone: nobody can have it
    /// like that while anybody waits.
    fn lock_waiting(&self, how: fn(&File) -> Result<(), TryLockError>) -> Option<Locked> {
        let file = moment::before(What::Lock, &self.waiting).and_then(|()| open_to_lock(&self.waiting)).ok()?;
        how(&file).is_ok().then(|| Locked(file))
    }

    /// Waits a moment before the next look. Or it has waited long enough, and
    /// this is why it has no turn.
    fn again(&mut self, no: No) -> Result<(), No> {
        let trouble = match &no {
            No::Trouble(_, e) if !passes(e) => return Err(no),
            No::Trouble(..) => true,
            No::Busy | No::Unseen { .. } => false,
        };
        self.met |= !trouble;
        let left = self.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            // That somebody's file was just going away. Only when there was nothing else all the time something is wrong with the folder.
            return Err(if trouble && self.met { No::Busy } else { no });
        }
        // It can't be had while somebody looks whether anybody has it. Then the next time.
        self.lock = self.lock.take().or_else(|| self.lock_waiting(File::try_lock_shared));
        std::thread::sleep(self.patience.until_next_look(self.patience.turn - left));
        Ok(())
    }

    /// Whether this file, that doesn't say whose it is, counts as left behind.
    fn long_enough(&mut self, path: PathBuf, seen: &Seen) -> bool {
        if ours().left.get(&path) == Some(seen) {
            return true;
        }
        let now = Instant::now();
        let (file, since, last) = self.unsaid.entry(path.clone()).or_insert_with(|| (seen.clone(), now, now));
        if file != seen || now - *last > self.patience.gap {
            (*file, *since) = (seen.clone(), now);
        }
        *last = now;
        let long = now - *since >= self.patience.unsaid;
        if long {
            ours().left.insert(path, seen.clone());
        }
        long
    }
}

/// Windows says "denied" about a file that is just going away, and one that a
/// virus scanner has open can't always be opened or emptied. Nothing else gets
/// better by waiting. (Not even this always: it says the same about a folder
/// where nobody may make any.)
fn passes(e: &io::Error) -> bool {
    cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32 | 33 | 303 | 1224))
}

pub(super) fn is_full(e: &io::Error) -> bool {
    matches!(e.kind(), ErrorKind::StorageFull | ErrorKind::QuotaExceeded)
}

/// What a system says that has no locks (here). Anything else, "no
/// permission" and "too many open files" above all, says nothing about that.
fn unsupported(e: &io::Error) -> bool {
    e.raw_os_error().is_some_and(|code| system::NO_SUCH_LOCKS.contains(&code))
}

#[cfg(unix)]
mod system {
    use std::fs::{File, OpenOptions};
    use std::io;
    use std::path::Path;

    pub const NO_SUCH_LOCKS: [i32; 4] = [libc::ENOLCK, libc::ENOSYS, libc::EOPNOTSUPP, libc::EINVAL];

    /// Takes a lock of the kind that SQLite uses, and lets go of it again. It
    /// is another kind than `File::try_lock` has (`fcntl`, not `flock`), and a
    /// place can have one without the other.
    pub fn try_sqlites_lock(file: &File) -> io::Result<()> {
        use std::os::fd::AsRawFd;
        let set = |kind| {
            // SAFETY: plain numbers, zero is a valid value of each.
            let mut lock: libc::flock = unsafe { std::mem::zeroed() };
            lock.l_type = kind;
            lock.l_len = 1;
            // SAFETY: the file is open, and `lock` lives as long as the call.
            match unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETLK, &lock) } {
                0 => Ok(()),
                _ => Err(io::Error::last_os_error()),
            }
        };
        set(libc::F_WRLCK as _)?;
        set(libc::F_UNLCK as _)
    }

    /// Whether [`stays`] keeps all others from removing a file for as long as
    /// this program has it open.
    pub const STAYS_WHILE_OPEN: bool = false;
    pub fn stays(options: &mut OpenOptions) -> &mut OpenOptions {
        options
    }

    /// Whoever opens a file like this can [`remove`] it.
    pub fn removable(options: &mut OpenOptions) -> &mut OpenOptions {
        options
    }
    pub fn remove(_: &File, path: &Path) -> io::Result<()> {
        std::fs::remove_file(path)
    }

    /// Whether the system says that there is no such process. Not when it can't
    /// say: with too many files open `/proc` can't be read, and all others would
    /// look as if they were gone.
    pub fn gone(pid: u32, started: Option<u64>) -> bool {
        let Ok(id) = libc::pid_t::try_from(pid) else { return true };
        // SAFETY: no signal is sent, only asked whether one could be.
        let none = unsafe { libc::kill(id, 0) } != 0 && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH);
        // It has ended, and nobody has asked yet how; or it is another one with its number.
        none || stat(pid).is_ok_and(|(ended, at)| ended || started.is_some_and(|started| started != at))
    }

    pub fn started(pid: u32) -> io::Result<u64> {
        stat(pid).map(|(_, at)| at)
    }

    pub fn machine() -> io::Result<String> {
        std::fs::read_to_string("/etc/machine-id")
    }

    pub fn boot() -> io::Result<String> {
        std::fs::read_to_string("/proc/sys/kernel/random/boot_id")
    }

    pub fn numbers() -> io::Result<String> {
        std::fs::read_link("/proc/self/ns/pid").map(|of| of.to_string_lossy().into_owned())
    }

    pub fn computer() -> io::Result<String> {
        std::fs::read_to_string("/proc/sys/kernel/hostname")
    }

    /// Whether a process has ended, and when it started, in ticks since the
    /// computer did.
    fn stat(pid: u32) -> io::Result<(bool, u64)> {
        // In a container it may be the one from outside, with other numbers.
        if std::fs::read_link("/proc/self")? != Path::new(&std::process::id().to_string()) {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat"))?;
        let read = |fields: &str| {
            let fields: Vec<&str> = fields.split_whitespace().collect();
            // The 3rd is its state, the 20th how many threads it has, the 22nd when it started. The state is that of its first thread: when somebody
            // ends it, that one can be gone while another is still in the middle of a write.
            Some((*fields.first()? == "Z" && fields.get(17)?.parse::<u32>().ok()? <= 1, fields.get(19)?.parse().ok()?))
        };
        // The 2nd is its name, and can have anything in it.
        stat.rsplit_once(')').and_then(|(_, fields)| read(fields)).ok_or(io::ErrorKind::Unsupported.into())
    }
}

#[cfg(windows)]
mod system {
    use std::fs::{File, OpenOptions, TryLockError};
    use std::io;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use std::path::Path;
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED, GENERIC_WRITE, WAIT_OBJECT_0,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FileDispositionInfo, FileDispositionInfoEx, SetFileInformationByHandle, DELETE, FILE_DISPOSITION_FLAG_DELETE, FILE_DISPOSITION_FLAG_POSIX_SEMANTICS,
        FILE_DISPOSITION_INFO, FILE_DISPOSITION_INFO_EX, FILE_INFO_BY_HANDLE_CLASS, FILE_SHARE_READ, FILE_SHARE_WRITE,
    };
    use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};

    pub const NO_SUCH_LOCKS: [i32; 2] = [ERROR_INVALID_FUNCTION as i32, ERROR_NOT_SUPPORTED as i32];

    /// Whether there are locks here of the kind that SQLite uses. It is the one
    /// that `File::try_lock` has, too.
    pub fn try_sqlites_lock(file: &File) -> io::Result<()> {
        match file.try_lock_shared() {
            Ok(()) => file.unlock(),
            Err(TryLockError::WouldBlock) => Ok(()),
            Err(TryLockError::Error(e)) => Err(e),
        }
    }

    /// Whether [`stays`] keeps all others from removing a file for as long as
    /// this program has it open. (It alone: std opens files so that a game
    /// started meanwhile doesn't get them.)
    pub const STAYS_WHILE_OPEN: bool = true;
    pub fn stays(options: &mut OpenOptions) -> &mut OpenOptions {
        options.share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
    }

    /// Whoever opens a file like this can [`remove`] it. Only its own: two
    /// programs can't have a file open that [`stays`] and that both of them
    /// could remove.
    pub fn removable(options: &mut OpenOptions) -> &mut OpenOptions {
        options.access_mode(GENERIC_WRITE | DELETE)
    }

    /// It goes when it is closed. By its name it would have to be opened once
    /// more, and wait for the virus scanner that looks at it then.
    pub fn remove(file: &File, _: &Path) -> io::Result<()> {
        fn set<T>(file: &File, class: FILE_INFO_BY_HANDLE_CLASS, to: T) -> io::Result<()> {
            // SAFETY: the file is open, and `to` is what goes with this class and lives as long as the call.
            match unsafe { SetFileInformationByHandle(file.as_raw_handle(), class, (&raw const to).cast(), size_of::<T>() as u32) } {
                0 => Err(io::Error::last_os_error()),
                _ => Ok(()),
            }
        }
        // Then its name is free, though others may still have it open. Old versions of Windows and some drives don't know this: there it is once
        // the last of them has closed it, and until then nobody can open or make one with that name.
        let at_once = FILE_DISPOSITION_INFO_EX { Flags: FILE_DISPOSITION_FLAG_DELETE | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS };
        set(file, FileDispositionInfoEx, at_once).or_else(|_| set(file, FileDispositionInfo, FILE_DISPOSITION_INFO { DeleteFile: 1 }))
    }

    /// Whether the system says that there is no such process. Not when it only
    /// won't say.
    pub fn gone(pid: u32, started: Option<u64>) -> bool {
        // SAFETY: the handle is asked for, used and closed here.
        let ended = unsafe {
            let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
            if process.is_null() {
                return GetLastError() == ERROR_INVALID_PARAMETER;
            }
            // Its exit code doesn't tell: it has one as soon as somebody ends it, and can still be in the middle of a write then.
            let ended = WaitForSingleObject(process, 0) == WAIT_OBJECT_0;
            CloseHandle(process);
            ended
        };
        // Or it is another one with its number.
        ended || matches!((started, crate::process::started(pid)), (Some(a), Some(b)) if a != b)
    }

    pub fn started(pid: u32) -> io::Result<u64> {
        crate::process::started(pid).ok_or(io::ErrorKind::Unsupported.into())
    }

    pub fn machine() -> io::Result<String> {
        use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY};
        let key = winreg::RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(r"SOFTWARE\Microsoft\Cryptography", KEY_READ | KEY_WOW64_64KEY);
        key?.get_value("MachineGuid")
    }

    /// Only Linux has these two.
    pub fn boot() -> io::Result<String> {
        Ok(String::new())
    }
    pub fn numbers() -> io::Result<String> {
        Ok(String::new())
    }

    pub fn computer() -> io::Result<String> {
        Ok(std::env::var("COMPUTERNAME").unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::rngs::StdRng;
    use rand::{Rng, SeedableRng};
    use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
    use std::sync::{Arc, Condvar};

    /// Whoever sees a file that doesn't say whose it is counts it as left behind at once: as if its program were that slow.
    const AT_ONCE: Patience = Patience { unsaid: Duration::ZERO, look: Duration::ZERO, others: Duration::ZERO, turn: Duration::from_secs(600), ..PATIENCE };
    /// As in the program, but quicker.
    const QUICK: Patience = Patience { unsaid: Duration::from_millis(20), ..PATIENCE };

    fn here() -> Place {
        Me::known().unwrap().place.clone()
    }
    fn nowhere() -> Place {
        Place { machine: None, boot: None, numbers: None }
    }
    fn holder(pid: u32) -> Holder {
        Holder { pid, turn: "0".into(), guarded: false, me: Me { started: Some(1), place: here(), computer: None } }
    }
    fn says(holder: &Holder) -> Vec<u8> {
        serde_json::to_vec(holder).unwrap()
    }
    /// So many seconds after a day in 2001: a USB stick (FAT) has none before
    /// 1980, and only every other second.
    fn date(seconds: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000 + seconds)
    }
    /// No process has this number.
    const NONE: u32 = 2_147_483_646;
    /// Left by a program that is gone.
    fn gone() -> Vec<u8> {
        says(&holder(NONE))
    }

    /// A row with these files in it.
    fn row(dir: &Path, files: &[Option<Vec<u8>>]) -> Row {
        let row = Row { first: dir.join(FIRST), me: Me::known().unwrap(), guarded: false };
        for (place, text) in files.iter().enumerate() {
            text.iter().for_each(|text| std::fs::write(row.at(place), text).unwrap());
        }
        row
    }

    /// `LEDGER_TIMES=20` does it twenty times as often, as in `tests/ledger`.
    fn times(usual: u64) -> u64 {
        usual * std::env::var("LEDGER_TIMES").map_or(1, |n| n.parse().unwrap())
    }

    /// A program that goes for a turn one step at a time, a thread here.
    struct Program {
        rounds: u32,
        /// Gives up as soon as it has to wait.
        hasty: bool,
        /// How many steps it has its turn for.
        stays: u32,
        /// What becomes of its steps, by number and name.
        fate: Box<dyn FnMut(u32, &str) -> Fate + Send>,
    }

    enum Fate {
        Goes,
        Fails(io::Error),
        /// The program is ended before it.
        Ends,
    }

    /// One that can't get the lock of the system.
    fn program() -> Program {
        let fate = |_, step: &str| if step == "guard" { Fate::Fails(ErrorKind::PermissionDenied.into()) } else { Fate::Goes };
        Program { rounds: 1, hasty: false, stays: 40, fate: Box::new(fate) }
    }

    #[derive(Clone, Copy, PartialEq, Default)]
    enum Does {
        #[default]
        Looks,
        /// It has made its own, at this place.
        Made(usize),
        Said(usize),
        In(usize),
        Done(usize),
        Over,
    }

    struct Stage {
        state: Mutex<State>,
        moved: Condvar,
    }

    struct State {
        now: Option<usize>,
        programs: Vec<(Does, Option<String>)>,
        told: String,
        files: u64,
    }

    impl Stage {
        /// This one has come to its next step, and waits until it may take it. Says how that is called: it will "look" at one, "make" its own,
        /// "say" who it is, look "behind" its own, at those in "front", and at its "own". It is "in". It looks at one "again" and will "take" it
        /// away. "off": it doesn't want its own any more. "try": whether it can write at all.
        fn step(&self, me: usize, what: What, path: &Path) -> String {
            let name = path.file_name().unwrap().to_string_lossy();
            let place = name.strip_prefix(FIRST).map(|n| n.strip_prefix('.').map_or(Ok(1), str::parse::<usize>));
            let mut state = self.state.lock().unwrap();
            let does = state.programs[me].0;
            let step = match (what, place, does) {
                (_, None, _) => "in".into(),
                (_, Some(Err(_)), _) if name.ends_with("guard") => "guard".into(),
                (_, Some(Err(_)), _) => "try".into(),
                (What::Write, Some(Ok(n)), Does::Made(own)) if n == own => format!("say {n}"),
                (What::Write, Some(Ok(n)), Does::Said(own) | Does::Done(own)) if n == own => format!("off {n}"),
                (What::Write, Some(Ok(n)), _) => format!("make {n}"),
                (What::Remove, Some(Ok(n)), _) => format!("take {n}"),
                (_, Some(Ok(n)), Does::Looks | Does::Over) => format!("look {n}"),
                (_, Some(Ok(n)), Does::Done(_)) => format!("again {n}"),
                (_, Some(Ok(n)), Does::Made(own) | Does::Said(own) | Does::In(own)) => match n.cmp(&own) {
                    std::cmp::Ordering::Greater => format!("behind {n}"),
                    std::cmp::Ordering::Less => format!("front {n}"),
                    std::cmp::Ordering::Equal => format!("own {n}"),
                },
            };
            if step.starts_with("say") {
                // Nobody has seen it yet. Each gets a date of its own: here they follow each other quicker than the clock ticks.
                state.files += 1;
                OpenOptions::new().write(true).open(path).unwrap().set_modified(date(2 * state.files)).unwrap();
            }
            state.programs[me].1 = Some(step.clone());
            self.moved.notify_all();
            let mut state = self.moved.wait_while(state, |s| s.now != Some(me)).unwrap();
            state.now = None;
            state.programs[me].1 = None;
            step
        }

        fn does(&self, me: usize, does: Does) {
            self.state.lock().unwrap().programs[me].0 = does;
            self.moved.notify_all();
        }

        fn tell(&self, me: usize, what: &str) {
            self.state.lock().unwrap().told += &format!("{} {what}\n", (b'A' + me as u8) as char);
        }
    }

    impl Program {
        fn run(self, me: usize, dir: &Path, stage: &Arc<Stage>) {
            let patience = Patience { turn: if self.hasty { Duration::ZERO } else { AT_ONCE.turn }, ..AT_ONCE };
            let (on, mut fate, mut n) = (stage.clone(), self.fate, 0);
            let each = move |what, path: &Path| {
                // It has been ended: what is left to do on the way out isn't done.
                if n == u32::MAX {
                    return Err(io::Error::other("ended"));
                }
                // That is only about who is quicker.
                if path.extension().is_some_and(|e| e == "wait") {
                    return Ok(());
                }
                let step = on.step(me, what, path);
                n += 1;
                let done = match fate(n, &step) {
                    Fate::Goes => Ok(()),
                    Fate::Fails(e) => Err(e),
                    Fate::Ends => {
                        on.tell(me, &format!("is ended before {step}"));
                        n = u32::MAX;
                        resume_unwind(Box::new("ended"))
                    }
                };
                on.tell(me, &format!("{step}{}", if done.is_ok() { "" } else { ", and that fails" }));
                let (does, place) = step.split_once(' ').map_or((&*step, 0), |(does, place)| (does, place.parse().unwrap()));
                let own = match on.state.lock().unwrap().programs[me].0 {
                    Does::Made(own) | Does::Said(own) | Does::In(own) | Does::Done(own) => own,
                    Does::Looks | Does::Over => 0,
                };
                match does {
                    "make" if done.is_ok() && !path.exists() => on.does(me, Does::Made(place)),
                    "say" => on.does(me, Does::Said(place)),
                    "off" | "guard" => on.does(me, Does::Looks),
                    "take" if place == own && done.is_ok() => on.does(me, Does::Looks),
                    _ => {}
                }
                done
            };
            let _ = catch_unwind(AssertUnwindSafe(|| {
                moment::watch(each, || {
                    for _ in 0..self.rounds {
                        let Ok(turn) = Turn::take(dir, patience) else { continue };
                        let own = turn.front.len() + 1;
                        stage.does(me, Does::In(own));
                        for _ in 0..self.stays {
                            let _ = moment::before(What::Read, &dir.join("the database"));
                        }
                        stage.does(me, Does::Done(own));
                        drop(turn);
                    }
                })
            }));
            stage.does(me, Does::Over);
        }
    }

    /// Plays it in this folder. `next`: whose step it is; it sees what each is about to do, `None` when one is over. An error is what happened until
    /// two had a turn at once.
    fn play(dir: &Path, programs: Vec<Program>, mut next: impl FnMut(&[Option<String>]) -> usize) -> Result<(), String> {
        let state = State { now: None, programs: vec![Default::default(); programs.len()], told: String::new(), files: 0 };
        let stage = Arc::new(Stage { state: Mutex::new(state), moved: Condvar::new() });
        let threads: Vec<_> = programs
            .into_iter()
            .enumerate()
            .map(|(me, program)| {
                let (stage, dir) = (stage.clone(), dir.to_path_buf());
                std::thread::spawn(move || program.run(me, &dir, &stage))
            })
            .collect();
        let (mut wrong, mut steps) = (None, 0);
        loop {
            let moving = |s: &mut State| s.now.is_some() || s.programs.iter().any(|(does, about)| about.is_none() && *does != Does::Over);
            let state = stage.moved.wait_while(stage.state.lock().unwrap(), moving).unwrap();
            if wrong.is_none() && state.programs.iter().filter(|(does, _)| matches!(does, Does::In(_))).count() > 1 {
                wrong = Some(state.told.clone());
            }
            let about: Vec<Option<String>> = state.programs.iter().map(|(_, about)| about.clone()).collect();
            if about.iter().all(Option::is_none) {
                break;
            }
            // Let go of it first: when something is wrong here, the others would stumble over that in the middle of their way out.
            let told = if steps == 100_000 { state.told.clone() } else { String::new() };
            drop(state);
            assert!(steps < 100_000, "nobody gets on:\n{told}");
            steps += 1;
            let goes = next(&about);
            stage.state.lock().unwrap().now = Some(goes);
            stage.moved.notify_all();
        }
        threads.into_iter().for_each(|t| t.join().unwrap());
        wrong.map_or(Ok(()), Err)
    }

    /// Whatever they have left there, the next one gets its turn, and the row begins anew after it.
    fn goes_on(row: &Row, patience: Patience) -> Result<(), String> {
        let turn = Turn::take(row.first.parent().unwrap(), Patience { turn: PATIENCE.turn, ..patience }).map_err(|no| format!("{no:?}"))?;
        assert!(turn.can_write());
        drop(turn);
        match row.at(0).exists() {
            true => Err(format!("still there: {:?}", std::fs::read(row.at(0)))),
            false => Ok(()),
        }
    }

    /// A few programs that go for their turns in an order made by chance, or that this number makes: some get the lock of the system, or only
    /// sometimes, some give up as soon as they have to wait, some are ended, some steps fail, and something may have been left there before.
    fn by_chance(seed: u64) -> Result<(), String> {
        let mut rng = StdRng::seed_from_u64(seed);
        let tmp = tempfile::tempdir().unwrap();
        let files: Vec<_> = (0..rng.gen_range(0..4))
            .map(|_| match rng.gen_range(0..5) {
                0 | 1 => Some(gone()),
                2 => Some(Vec::new()),
                3 => Some(vec![LEFT]),
                _ => None,
            })
            .collect();
        let row = row(tmp.path(), &files);
        let programs: Vec<_> = (0..rng.gen_range(2..5))
            .map(|_| {
                let without = [0.0, 0.5, 1.0, 1.0][rng.gen_range(0..4)];
                let ends = if rng.gen_bool(0.3) { rng.gen_range(1..60) } else { u32::MAX };
                let fails = [0.0, 0.0, 0.05][rng.gen_range(0..3)];
                let mut chance = StdRng::seed_from_u64(rng.gen());
                let fate = move |n, step: &str| match step {
                    _ if n == ends => Fate::Ends,
                    "guard" if chance.gen_bool(without) => Fate::Fails(ErrorKind::PermissionDenied.into()),
                    _ if chance.gen_bool(fails) => Fate::Fails(io::Error::other("just so")),
                    _ => Fate::Goes,
                };
                Program { rounds: rng.gen_range(1..4), hasty: rng.gen_bool(0.3), stays: rng.gen_range(1..8), fate: Box::new(fate) }
            })
            .collect();
        let sticks = [0.0, 0.5, 0.8, 0.95][rng.gen_range(0..4)];
        let mut last = 0;
        let next = |about: &[Option<String>]| {
            if about[last].is_none() || !rng.gen_bool(sticks) {
                let there: Vec<usize> = (0..about.len()).filter(|who| about[*who].is_some()).collect();
                last = there[rng.gen_range(0..there.len())];
            }
            last
        };
        play(tmp.path(), programs, next).and_then(|()| goes_on(&row, AT_ONCE)).map_err(|wrong| format!("order {seed}:\n{wrong}"))
    }

    #[test]
    fn any_order() {
        // How many, unless this says so: far more when something about the queue changes.
        let orders = times(if cfg!(windows) { 200 } else { 1_000 });
        let next = Arc::new(AtomicU64::new(0));
        let threads: Vec<_> = (0..4)
            .map(|_| {
                let next = next.clone();
                std::thread::spawn(move || {
                    let seeds = std::iter::from_fn(|| Some(next.fetch_add(1, Ordering::Relaxed))).take_while(|seed| *seed < orders);
                    seeds.map(by_chance).find(Result::is_err).unwrap_or(Ok(()))
                })
            })
            .collect();
        for thread in threads {
            if let Err(wrong) = thread.join().unwrap() {
                panic!("{wrong}");
            }
        }
    }

    /// `script`: "A: say 2, B: +3": A goes on until it is about to do that, then B takes three steps. When it is over, each takes one in turn.
    fn staged(files: &[Option<Vec<u8>>], programs: Vec<Program>, script: &str) {
        let tmp = tempfile::tempdir().unwrap();
        let row = row(tmp.path(), files);
        let script: Vec<(usize, &str)> = script.split(", ").map(|line| (usize::from(line.as_bytes()[0] - b'A'), &line[3..])).collect();
        let (mut at, mut steps, mut last) = (0, 0, 0);
        let next = |about: &[Option<String>]| {
            while let Some(&(who, until)) = script.get(at) {
                let there = match until.strip_prefix('+') {
                    Some(n) => steps == n.parse::<u32>().unwrap(),
                    None => about[who].as_deref() == Some(until),
                };
                if about[who].is_some() && !there {
                    steps += 1;
                    assert!(steps < 200, "{who} never comes to {until}");
                    return who;
                }
                (at, steps) = (at + 1, 0);
            }
            last = (1..=about.len()).map(|n| (last + n) % about.len()).find(|who| about[*who].is_some()).unwrap();
            last
        };
        play(tmp.path(), programs, next).and_then(|()| goes_on(&row, AT_ONCE)).unwrap_or_else(|wrong| panic!("{script:?}\n{wrong}"));
    }

    fn hasty() -> Program {
        Program { hasty: true, ..program() }
    }
    fn twice(program: Program) -> Program {
        Program { rounds: 2, ..program }
    }
    /// The first time it comes to this step, it goes like this.
    fn once(program: Program, step: &'static str, how: fn() -> Fate) -> Program {
        let (mut fate, mut how) = (program.fate, Some(how));
        Program { fate: Box::new(move |n, about| how.take_if(|_| about == step).map_or_else(|| fate(n, about), |how| how())), ..program }
    }

    // In each of these orders two had a turn at once when one of the rules at the top was another. They were found by walking all orders.

    #[test]
    fn looks_again_at_those_in_front() {
        // B went past A's before that said whose it is.
        staged(&[], vec![program(), program()], "A: say 1, B: make 2, A: in");
    }

    #[test]
    fn looks_at_those_behind() {
        staged(&[], vec![program(), program()], "A: say 1, B: in");
    }

    #[test]
    fn looks_at_those_behind_before_those_in_front() {
        // C is ended while it removes them.
        let c = once(program(), "again 3", || Fate::Ends);
        staged(&[Some(gone())], vec![program(), program(), c], "A: say 2, B: say 3, C: in, B: +3, C: take 2, A: +6, C: +1");
    }

    #[test]
    fn looks_whether_its_own_is_still_there() {
        // B removed it, and C begins a new row.
        staged(&[], vec![program(), program(), program()], "A: say 1, B: take 1, A: behind 2, B: guard");
    }

    #[test]
    fn removes_its_own_last() {
        // Else nobody sees that B is about to remove A's.
        staged(&[], vec![program(), program(), program()], "A: say 1, B: take 1, A: +10, B: guard");
    }

    #[test]
    fn leaves_its_own_when_it_gives_up() {
        // Else A doesn't see C behind it any more.
        staged(&[], vec![program(), hasty(), program()], "A: say 1, B: say 2, C: in, A: behind 2, B: guard");
    }

    #[test]
    fn leaves_its_own_when_it_cannot_write() {
        // Meanwhile C went past it, and A doesn't see it either then.
        let b = once(program(), "say 2", || Fate::Fails(io::Error::other("just so")));
        staged(&[], vec![program(), b, program()], "A: say 1, B: say 2, B: +1, C: in, B: guard, A: +4");
    }

    #[test]
    fn removes_those_in_front_from_the_first_on() {
        // Else A doesn't see B behind it any more, and B is about to remove A's. Where nobody can do that, C waits for A.
        let script = if system::STAYS_WHILE_OPEN { "A: say 1, B: take 1, A: +3, B: guard, A: in" } else { "A: say 1, B: take 1, A: +3, B: guard, C: in" };
        staged(&[None, Some(gone())], vec![program(), program(), program()], script);
    }

    #[test]
    fn tells_two_that_say_nothing_apart() {
        // What C saw at the first two places were others than those that are there now.
        let script = "A: say 1, B: say 2, C: look 2, A: behind 2, C: look 3, B: look 1, A: guard, A: say 1, B: make 2, C: front 1, C: +1, A: in, \
                      B: say 2, C: +3";
        staged(&[], vec![twice(program()), program(), program()], script);
    }

    #[test]
    fn says_so_when_it_gives_up() {
        // An empty file looks like one that says nothing yet. A gives up as B stands behind it, and B can't remove its own.
        let b = once(twice(program()), "take 3", || Fate::Fails(io::Error::other("just so")));
        let script = "A: say 1, B: make 2, A: behind 2, B: front 1, A: off 1, B: look 1, A: guard, A: look 3, B: say 3, A: make 4, B: front 1, \
                      A: front 3, B: guard";
        staged(&[], vec![twice(hasty()), b], script);
    }

    #[test]
    fn says_so_at_the_beginning() {
        let tmp = tempfile::tempdir().unwrap();
        let row = row(tmp.path(), &[]);
        let own = Own::put_down(&row, 0).ok().unwrap();
        let said = own.text.clone();
        drop(own);
        assert_eq!(std::fs::read(row.at(0)).unwrap(), [b"x", &said[1..]].concat());
    }

    #[test]
    fn is_known_to_the_other_threads_as_long_as_its_file_is_there() {
        // Else they would take it for one that this program couldn't remove.
        for removed in [true, false] {
            let tmp = tempfile::tempdir().unwrap();
            let row = row(tmp.path(), &[]);
            let known = Arc::new(Mutex::new(Vec::new()));
            let each = {
                let known = known.clone();
                move |_, _: &Path| {
                    known.lock().unwrap().push(ours().turns.clone());
                    Ok(())
                }
            };
            let name = moment::watch(each, || {
                let own = Own::put_down(&row, 0).ok().unwrap();
                let name = own._name.0.clone();
                if removed {
                    own.remove()
                } else {
                    drop(own)
                };
                name
            });
            assert!(known.lock().unwrap().iter().all(|turns| turns.contains(&name)) && !ours().turns.contains(&name));
            assert_eq!(row.at(0).exists(), !removed);
        }
    }

    #[test]
    fn frees_its_place_while_others_read_it() {
        let tmp = tempfile::tempdir().unwrap();
        let row = row(tmp.path(), &[]);
        let own = Own::put_down(&row, 0).ok().unwrap();
        if system::STAYS_WHILE_OPEN {
            // It doesn't look whether somebody did.
            assert!(std::fs::remove_file(row.at(0)).is_err());
        }
        let (mut reads, said) = (moment::open(row.at(0)).unwrap(), own.text.clone());
        let mut game = another_program("whose_it_is", "");
        own.remove();
        // The next one needn't wait until it has been read, nor until the game is over.
        if frees_names_at_once(&reads) {
            Own::put_down(&row, 0).ok().unwrap().remove();
            assert!(!row.at(0).exists());
        } else {
            assert!(Own::put_down(&row, 0).is_err_and(|e| passes(&e) || e.kind() == ErrorKind::AlreadyExists));
        }
        assert!(game.try_wait().unwrap().is_none());
        let mut text = Vec::new();
        reads.read_to_end(&mut text).unwrap();
        assert_eq!(text, said);
        drop(reads);
        soon(|| Own::put_down(&row, 0).is_ok_and(|own| (own.remove(), !row.at(0).exists()).1));
        game.kill().unwrap();
        game.wait().unwrap();
    }

    /// Whether the name of a removed file is free at once, though others still
    /// have it open. On FAT32 and exFAT it isn't.
    #[cfg(windows)]
    fn frees_names_at_once(file: &File) -> bool {
        use std::os::windows::io::AsRawHandle;
        use std::ptr::null_mut;
        use windows_sys::Win32::Storage::FileSystem::GetVolumeInformationByHandleW;
        let mut can = 0;
        // SAFETY: the file is open, and only what its drive can do is asked for.
        let asked = unsafe { GetVolumeInformationByHandleW(file.as_raw_handle(), null_mut(), 0, null_mut(), null_mut(), &mut can, null_mut(), 0) };
        assert_ne!(asked, 0);
        // FILE_SUPPORTS_POSIX_UNLINK_RENAME
        can & 0x400 != 0
    }
    #[cfg(unix)]
    fn frees_names_at_once(_: &File) -> bool {
        true
    }

    #[test]
    fn looks_at_its_own_only_where_others_can_remove_it() {
        // Else each look into the database would wait for the virus scanner, twice.
        let tmp = tempfile::tempdir().unwrap();
        let (own, looks) = (tmp.path().join(FIRST), Arc::new(AtomicU64::new(0)));
        let count = looks.clone();
        let each = move |what, path: &Path| {
            count.fetch_add((what == What::Read && path == own).into(), Ordering::Relaxed);
            Ok(())
        };
        moment::watch(each, || Turn::take(tmp.path(), PATIENCE).map(drop)).unwrap();
        assert_eq!(looks.load(Ordering::Relaxed), if system::STAYS_WHILE_OPEN { 0 } else { 2 });
    }

    #[test]
    fn waits_for_the_lock_of_the_system() {
        // On Windows it can't even open the file when the one that has the lock did that in the wrong way. It would go on without it.
        let tmp = tempfile::tempdir().unwrap();
        let turn = Turn::take(tmp.path(), PATIENCE).unwrap();
        let guard = tmp.path().join("sync.lock.guard");
        let lock = || {
            let patience = Patience { turn: Duration::ZERO, ..PATIENCE };
            lock_guard(&guard, &mut Wait::new(tmp.path(), patience))
        };
        assert!(matches!(lock(), Err(No::Busy)));
        assert_eq!(std::fs::remove_file(&guard).is_err(), system::STAYS_WHILE_OPEN);
        drop(turn);
        assert!(matches!(lock(), Ok((Some(_), false))));
    }

    /// Somebody else in this folder that waits for a turn, or looks whether
    /// anybody does.
    fn somebody(dir: &Path, how: fn(&File) -> Result<(), TryLockError>) -> Option<Locked> {
        Wait::new(dir, PATIENCE).lock_waiting(how)
    }
    fn somebody_waits(dir: &Path) -> bool {
        somebody(dir, File::try_lock).is_none()
    }

    #[test]
    fn shows_that_it_waits_until_it_has_its_turn() {
        let tmp = tempfile::tempdir().unwrap();
        let turn = Turn::take(tmp.path(), PATIENCE).unwrap();
        assert!(!somebody_waits(tmp.path()));
        // Somebody looks just when it wants to show it, twice.
        let mut looks = somebody(tmp.path(), File::try_lock);
        std::thread::scope(|threads| {
            let (goes, gone) = std::sync::mpsc::channel();
            let other = threads.spawn(|| {
                let mut tries = 0;
                let each = move |_, path: &Path| {
                    tries += u32::from(path.ends_with("sync.lock.wait"));
                    if tries == 3 && looks.take().is_some() {
                        goes.send(()).unwrap();
                    }
                    Ok(())
                };
                let turn = moment::watch(each, || Turn::take(tmp.path(), PATIENCE)).unwrap();
                (somebody_waits(tmp.path()), drop(turn)).0
            });
            gone.recv().unwrap();
            soon(|| somebody_waits(tmp.path()));
            // Others that wait can show it too.
            assert!(somebody(tmp.path(), File::try_lock_shared).is_some());
            drop(turn);
            assert!(!other.join().unwrap());
        });
    }

    #[test]
    fn does_not_show_that_it_waits_when_it_has_given_up() {
        let tmp = tempfile::tempdir().unwrap();
        let shown = tmp.path().join("sync.lock.wait");
        let turn = without_lock(|| Turn::take(tmp.path(), PATIENCE)).unwrap();
        let no = Turn::take(tmp.path(), Patience { turn: Duration::from_secs(1), ..PATIENCE }).err().unwrap();
        assert!(matches!(no, No::Busy) && shown.exists() && !somebody_waits(tmp.path()));
        // Or because the disk doesn't answer any more.
        let first = tmp.path().join(FIRST);
        let fails = move |what, path: &Path| {
            if what == What::Read && path == first && somebody_waits(path.parent().unwrap()) {
                Err(io::Error::other("just so"))
            } else {
                Ok(())
            }
        };
        let no = moment::watch(fails, || Turn::take(tmp.path(), PATIENCE)).err().unwrap();
        assert!(matches!(no, No::Trouble(..)) && !somebody_waits(tmp.path()));
        drop(turn);
    }

    #[test]
    fn others_get_in_whatever_becomes_of_one_that_waits() {
        if let Some(dir) = std::env::var_os("LEDGER_ANOTHER") {
            return drop(Turn::take(Path::new(&dir), PATIENCE));
        }
        let tmp = tempfile::tempdir().unwrap();
        let shown = tmp.path().join("sync.lock.wait");
        let take = || Turn::take(tmp.path(), PATIENCE).unwrap();
        // It is ended.
        let turn = take();
        let mut other = another_program("others_get_in_whatever_becomes_of_one_that_waits", tmp.path());
        soon(|| somebody_waits(tmp.path()));
        other.kill().unwrap();
        other.wait().unwrap();
        soon(|| !somebody_waits(tmp.path()));
        drop(turn);
        drop(take());
        // Its file is removed, where anybody can do that.
        let turn = take();
        std::thread::scope(|threads| {
            let other = threads.spawn(take);
            soon(|| somebody_waits(tmp.path()));
            assert_eq!(std::fs::remove_file(&shown).is_err(), system::STAYS_WHILE_OPEN);
            assert!(!other.is_finished());
            drop(turn);
            drop(other.join().unwrap());
        });
        drop(take());
        // Nobody can open it.
        soon(|| {
            let _ = std::fs::remove_file(&shown);
            std::fs::create_dir(&shown).is_ok()
        });
        let turn = std::rc::Rc::new(std::cell::Cell::new(Some(take())));
        let (other, mut tries) = (turn.clone(), 0);
        let each = move |_, path: &Path| {
            tries += u32::from(path == shown);
            if tries == 3 {
                drop(other.take());
            }
            Ok(())
        };
        drop(moment::watch(each, take));
        drop(take());
    }

    #[test]
    fn has_nothing_while_it_lets_others_go_first() {
        let tmp = tempfile::tempdir().unwrap();
        let patience = Patience { others: Duration::from_secs(3), just: Duration::from_secs(60), ..PATIENCE };
        drop(Turn::take(tmp.path(), PATIENCE).unwrap());
        // Somebody waits all the time, but lets others remove the file, on Windows too.
        let shown = tmp.path().join("sync.lock.wait");
        let waits = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&shown).unwrap();
        waits.lock_shared().unwrap();
        std::thread::scope(|threads| {
            let (looks, looked) = std::sync::mpsc::channel();
            let other = threads.spawn(|| {
                let each = move |_, path: &Path| {
                    if path.ends_with("sync.lock.wait") {
                        looks.send(()).unwrap();
                    }
                    Ok(())
                };
                let start = Instant::now();
                drop(moment::watch(each, || Turn::take(tmp.path(), patience)).unwrap());
                start.elapsed()
            });
            looked.recv().unwrap();
            std::thread::sleep(Duration::from_millis(100));
            // Whoever comes needn't wait.
            drop(Turn::take(tmp.path(), Patience { turn: Duration::ZERO, just: Duration::ZERO, ..PATIENCE }).unwrap());
            // It has no file open there: only the one above is. (Windows wouldn't remove one that it had open.)
            #[cfg(target_os = "linux")]
            soon(|| {
                let open = std::fs::read_dir("/proc/self/fd").unwrap().filter_map(|file| std::fs::read_link(file.ok()?.path()).ok());
                open.filter(|file| file.starts_with(tmp.path())).count() == 1
            });
            for file in [&shown, &tmp.path().join("sync.lock.guard")] {
                soon(|| std::fs::remove_file(file).is_ok());
            }
            assert!(!other.is_finished());
            assert!(other.join().unwrap() >= patience.others);
        });
    }

    #[test]
    fn lets_those_go_first_that_wait() {
        // In a program of its own: all its threads know when one of them had its turn.
        let Some(dir) = std::env::var_os("LEDGER_ANOTHER").map(PathBuf::from) else {
            let tmp = tempfile::tempdir().unwrap();
            assert!(another_program("lets_those_go_first_that_wait", tmp.path()).wait().unwrap().success());
            return;
        };
        // Far longer than anything else takes here.
        let patience = Patience { others: Duration::from_secs(1), just: Duration::from_secs(60), ..PATIENCE };
        let stays_away = |patience: Patience| {
            let start = Instant::now();
            drop(Turn::take(&dir, patience).unwrap());
            start.elapsed() >= patience.others
        };
        let waits = somebody(&dir, File::try_lock_shared).unwrap();
        assert!(!stays_away(patience), "its first turn");
        assert!(stays_away(patience));
        assert!(!stays_away(Patience { just: Duration::ZERO, ..patience }), "the last one was long ago");
        // As in the program: long enough for each that waits to look.
        let mut over = Instant::now();
        for _ in 0..50 {
            drop(Turn::take(&dir, PATIENCE).unwrap());
            assert!(over.elapsed() >= PATIENCE.look * 2);
            over = Instant::now();
        }
        drop(waits);
        assert!(!stays_away(patience), "nobody waits");
        let none = |what, _: &Path| if what == What::Lock { Err(io::Error::from_raw_os_error(system::NO_SUCH_LOCKS[0])) } else { Ok(()) };
        assert!(moment::watch(none, || stays_away(patience)), "nobody can tell");
    }

    #[test]
    fn looks_more_often_the_longer_it_waits() {
        let after = |ms| PATIENCE.until_next_look(Duration::from_millis(ms)).as_micros();
        assert_eq!([0, 249, 250, 500, 750, 10_000].map(after), [1000, 1000, 500, 333, 250, 250]);
    }

    #[test]
    fn others_get_in_between_two_turns_of_the_same_one() {
        // It comes back at once, over and over, as when it writes one record after the other on a slow disk.
        let tmp = tempfile::tempdir().unwrap();
        let (turns, asks) = (AtomicU64::new(0), 20);
        let waited: u64 = std::thread::scope(|threads| {
            let (stop, stopped) = std::sync::mpsc::channel::<()>();
            let (tmp, turns) = (&tmp, &turns);
            threads.spawn(move || {
                while stopped.try_recv() == Err(std::sync::mpsc::TryRecvError::Empty) {
                    let turn = Turn::take(tmp.path(), PATIENCE).unwrap();
                    std::thread::sleep(Duration::from_millis(5));
                    turns.fetch_add(1, Ordering::Relaxed);
                    drop(turn);
                }
            });
            let waits = |_| {
                std::thread::sleep(Duration::from_millis(7));
                let before = turns.load(Ordering::Relaxed);
                drop(Turn::take(tmp.path(), PATIENCE).unwrap());
                turns.load(Ordering::Relaxed) - before
            };
            let waited = (0..asks).map(waits).sum();
            drop(stop);
            waited
        });
        println!("{waited} turns of the same one while another waited {asks} times");
        assert!(waited < 4 * asks, "{waited}");
    }

    #[test]
    fn removes_only_what_it_saw() {
        let tmp = tempfile::tempdir().unwrap();
        let row = row(tmp.path(), &[Some(gone()), None, Some(gone())]);
        let turn = Turn::take(tmp.path(), PATIENCE).unwrap();
        for place in [0, 2] {
            std::fs::write(row.at(place), b"another").unwrap();
        }
        // On Windows nobody can remove its own.
        if !system::STAYS_WHILE_OPEN {
            std::fs::remove_file(row.at(1)).unwrap();
            std::fs::write(row.at(1), b"another").unwrap();
        }
        drop(turn);
        assert_eq!([0, 1, 2].map(|place| row.at(place).exists()), [true, !system::STAYS_WHILE_OPEN, true]);
    }

    /// Runs `f` as a program that can't get the lock of the system.
    fn without_lock<T>(f: impl FnOnce() -> T) -> T {
        let guard = |path: &Path| path.extension().is_some_and(|e| e == "guard");
        moment::watch(move |_, path| if guard(path) { Err(ErrorKind::PermissionDenied.into()) } else { Ok(()) }, f)
    }

    #[test]
    fn wherever_one_stops_the_next_one_goes_on() {
        let starts = [vec![], vec![Some(gone())], vec![Some(Vec::new())], vec![Some(vec![LEFT]), Some(Vec::new()), Some(gone())]];
        // Only that step, or all from there on.
        let how: [(bool, fn() -> Fate); 6] = [
            (false, || Fate::Ends),
            (false, || Fate::Fails(ErrorKind::StorageFull.into())),
            (true, || Fate::Fails(ErrorKind::StorageFull.into())),
            (false, || Fate::Fails(ErrorKind::PermissionDenied.into())),
            (false, || Fate::Fails(io::Error::other("just so"))),
            (true, || Fate::Fails(io::Error::other("just so"))),
        ];
        for ((files, (on, how)), guarded) in starts.iter().flat_map(|files| how.map(|how| (files, how))).flat_map(|each| [(each, false), (each, true)]) {
            for stops in 1.. {
                let tmp = tempfile::tempdir().unwrap();
                let row = row(tmp.path(), files);
                let steps = Arc::new(AtomicU64::new(0));
                let (count, mut fate) = (steps.clone(), program().fate);
                let fate = move |n: u32, about: &str| {
                    count.store(n.into(), Ordering::Relaxed);
                    match n == stops || on && n > stops {
                        true => how(),
                        false if guarded => Fate::Goes,
                        false => fate(n, about),
                    }
                };
                play(tmp.path(), vec![Program { stays: 1, fate: Box::new(fate), ..hasty() }], |_| 0).unwrap();
                let next = || goes_on(&row, QUICK);
                if guarded { next() } else { without_lock(next) }.unwrap_or_else(|wrong| panic!("{files:?}, step {stops}: {wrong}"));
                if steps.load(Ordering::Relaxed) < stops.into() {
                    assert!(stops > 6, "{stops}");
                    break;
                }
            }
        }
    }

    /// Whose it is, says a program with the lock of the system, or without.
    fn whose(text: Vec<u8>, guarded: bool) -> &'static str {
        let row = Row { first: FIRST.into(), me: Me::known().unwrap(), guarded };
        match row.whose(0, &Seen { text, changed: None }) {
            Whose::Nobodys => "nobody's",
            Whose::Unsaid => "unsaid",
            Whose::Somebodys(No::Busy) => "somebody's",
            Whose::Somebodys(No::Unseen { .. }) => "unseen",
            Whose::Somebodys(No::Trouble(..)) => unreachable!(),
        }
    }

    /// Runs that test here as another program, which finds this in `LEDGER_ANOTHER`.
    fn another_program(test: &str, tells: impl AsRef<std::ffi::OsStr>) -> std::process::Child {
        std::process::Command::new(std::env::current_exe().unwrap())
            .arg(format!("{}::{test}", module_path!().split_once("::").unwrap().1))
            .args(["--exact", "--nocapture"])
            .env("LEDGER_ANOTHER", tells)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap()
    }

    #[test]
    fn whose_it_is() {
        if std::env::var_os("LEDGER_ANOTHER").is_some() {
            let _ = io::stdin().read(&mut [0]);
            // That is what Windows says about one that is still running.
            std::process::exit(259);
        }
        let mut other = another_program("whose_it_is", "");
        let (pid, started) = (other.id(), system::started(other.id()).ok());
        assert!(started.is_some());
        let there = |started, place| Holder { me: Me { started, place, computer: None }, ..holder(pid) };
        let of = |holder: Holder| whose(says(&holder), false);

        assert_eq!(of(there(started, here())), "somebody's");
        assert_eq!(of(there(None, here())), "somebody's");
        assert_eq!(of(there(Some(1), here())), "nobody's", "another one with its number");
        assert_eq!(whose(gone(), false), "nobody's");
        assert!(system::gone(u32::MAX, None));
        #[cfg(unix)]
        assert!(!system::gone(1, None), "the system's own, which others can't do much with");

        // Of this program itself: only the turns it has now.
        let me = |turn: &str| Holder { turn: turn.into(), ..holder(std::process::id()) };
        ours().turns.insert("mine".into());
        assert_eq!((of(me("mine")), of(me("before"))), ("somebody's", "nobody's"));
        ours().turns.remove("mine");

        // Somewhere else its number says nothing.
        let another = |place: Place| [of(there(started, place.clone())), of(Holder { me: Me { started, place, computer: None }, ..holder(NONE) })];
        let other_one = Some("another".to_string());
        assert_eq!(another(Place { machine: other_one.clone(), boot: other_one.clone(), ..here() }), ["unseen"; 2]);
        assert_eq!(another(nowhere()), ["unseen"; 2]);
        if cfg!(target_os = "linux") {
            assert_eq!(another(Place { boot: other_one.clone(), ..here() }), ["nobody's"; 2], "the computer was started anew");
            assert_eq!(another(Place { boot: other_one.clone(), machine: None, ..here() }), ["unseen"; 2]);
            assert_eq!(another(Place { boot: None, ..here() }), ["unseen"; 2]);
            assert_eq!(another(Place { numbers: other_one, ..here() }), ["unseen"; 2], "in a container");
            assert_eq!(another(Place { numbers: None, ..here() }), ["unseen"; 2]);
            assert_eq!(another(Place { machine: None, ..here() }), ["somebody's", "nobody's"], "the same start is the same computer");
        } else {
            assert_eq!(another(Place { machine: None, ..here() }), ["unseen"; 2]);
        }

        // The system has let go of its lock, so it is gone, wherever it was.
        let guarded = |place| says(&Holder { guarded: true, ..there(started, place) });
        assert_eq!((whose(guarded(here()), true), whose(guarded(nowhere()), true)), ("nobody's", "nobody's"));
        assert_eq!((whose(guarded(here()), false), whose(says(&there(started, here())), true)), ("somebody's", "somebody's"));

        let said = says(&there(started, here()));
        // More may be said some day.
        let mut more: serde_json::Value = serde_json::from_slice(&said).unwrap();
        more["more"] = "something".into();
        assert_eq!(whose(more.to_string().into(), false), "somebody's");
        // It doesn't want it any more.
        assert_eq!(whose([b"x", &said[1..]].concat(), false), "nobody's");
        for nothing in [Vec::new(), vec![0; 300], said[..20].to_vec(), b"{}".to_vec(), says(&holder(0)), vec![0xff; 5]] {
            assert_eq!(whose(nothing, true), "unsaid");
        }

        drop(other.stdin.take());
        soon(|| system::gone(pid, None));
        assert_eq!(of(there(started, here())), "nobody's", "ended, and nobody has asked how");
        other.wait().unwrap();
        assert_eq!(of(there(started, here())), "nobody's");
    }

    fn soon(is: impl Fn() -> bool) {
        let start = Instant::now();
        while !is() {
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[cfg(windows)]
    #[test]
    fn is_there_when_nobody_may_ask() {
        use std::os::windows::io::AsRawHandle;
        use std::ptr::{null, null_mut};
        use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED};
        use windows_sys::Win32::Security::*;
        use windows_sys::Win32::System::Threading::*;
        if std::env::var_os("LEDGER_ANOTHER").is_some() {
            return drop(io::stdin().read(&mut [0]));
        }
        let mut other = another_program("is_there_when_nobody_may_ask", "");
        assert!(!system::gone(other.id(), None));
        // SAFETY: plain structures that live as long as the calls. A list of who may do what, with nobody in it.
        let set = unsafe {
            let (mut list, mut rights): (ACL, SECURITY_DESCRIPTOR) = std::mem::zeroed();
            let made = InitializeAcl(&mut list, size_of::<ACL>() as u32, ACL_REVISION) != 0
                && InitializeSecurityDescriptor((&raw mut rights).cast(), 1) != 0
                && SetSecurityDescriptorDacl((&raw mut rights).cast(), 1, &list, 0) != 0;
            made && SetKernelObjectSecurity(other.as_raw_handle(), DACL_SECURITY_INFORMATION, (&raw mut rights).cast()) != 0
        };
        assert!(set, "{}", io::Error::last_os_error());
        // What an administrator starts from PowerShell may ask about any program all the same. This thread gives that up.
        // SAFETY: the token is this thread's own copy, asked for, used and closed here.
        let given_up = unsafe {
            let mut token = null_mut();
            ImpersonateSelf(SecurityImpersonation) != 0
                && OpenThreadToken(GetCurrentThread(), TOKEN_ADJUST_PRIVILEGES, 1, &mut token) != 0
                && AdjustTokenPrivileges(token, 1, null(), 0, null_mut(), null_mut()) != 0
                && CloseHandle(token) != 0
        };
        assert!(given_up, "{}", io::Error::last_os_error());
        // SAFETY: nothing comes back that would have to be closed.
        let refused = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, other.id()) }.is_null();
        assert_eq!((refused, io::Error::last_os_error().raw_os_error()), (true, Some(ERROR_ACCESS_DENIED as i32)));
        assert!(!system::gone(other.id(), None));
        // SAFETY: it only gives back what this thread has given up.
        assert_ne!(unsafe { RevertToSelf() }, 0);
        drop(other.stdin.take());
        other.wait().unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn is_there_until_its_last_thread_has_ended() {
        if std::env::var_os("LEDGER_ANOTHER").is_some() {
            extern "C" fn ends_this_thread(_: libc::c_int) {
                // SAFETY: nothing comes after it.
                unsafe { libc::syscall(libc::SYS_exit, 0) };
            }
            // SAFETY: the first thread only waits for this one, and is ended there.
            unsafe {
                libc::signal(libc::SIGUSR1, ends_this_thread as *const () as libc::sighandler_t);
                libc::syscall(libc::SYS_tgkill, libc::getpid(), libc::getpid(), libc::SIGUSR1);
            }
            let _ = io::stdin().read(&mut [0]);
            std::process::exit(0);
        }
        let mut other = another_program("is_there_until_its_last_thread_has_ended", "");
        let (pid, started) = (other.id(), system::started(other.id()).ok());
        soon(|| std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap().contains(") Z "));
        assert!(!system::gone(pid, started));
        drop(other.stdin.take());
        soon(|| system::gone(pid, started));
        other.wait().unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn too_many_open_files_say_nothing_about_others() {
        // In a program of its own: the limit is for all its threads.
        let Some(dir) = std::env::var_os("LEDGER_ANOTHER") else {
            let tmp = tempfile::tempdir().unwrap();
            assert!(another_program("too_many_open_files_say_nothing_about_others", tmp.path()).wait().unwrap().success());
            return;
        };
        let (dir, started) = (Path::new(&dir), system::started(std::process::id()).unwrap());
        let open = std::os::fd::AsRawFd::as_raw_fd(&File::open("/dev/null").unwrap());
        let allow = |files: i32| {
            // SAFETY: plain numbers.
            unsafe {
                let mut limit: libc::rlimit = std::mem::zeroed();
                assert_eq!(libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit), 0);
                limit.rlim_cur = files as _;
                assert_eq!(libc::setrlimit(libc::RLIMIT_NOFILE, &limit), 0);
            }
        };
        let too_many = |no: &No| matches!(no, No::Trouble(_, e) if e.raw_os_error() == Some(libc::EMFILE));
        // It may open none; only the one for the lock of the system; its own too; and one more to look at others. The first times it doesn't know yet
        // who it is.
        for more in [0, 1, 2, 3, 2, 1, 0] {
            allow(open + more);
            let turn = Turn::take(dir, PATIENCE);
            let gone = [system::gone(std::process::id(), Some(started)), system::gone(NONE, None)];
            allow(1024);
            assert!(if more == 3 { turn.is_ok() } else { turn.as_ref().is_err_and(too_many) }, "{more}: {:?}", turn.err());
            assert_eq!(gone, [false, true]);
            drop(turn);
            match std::fs::read(dir.join(FIRST)) {
                Ok(left) => assert_eq!(left[0], LEFT),
                Err(e) => assert_eq!(e.kind(), ErrorKind::NotFound),
            }
        }
    }

    #[test]
    fn one_that_says_nothing_is_watched_for_two_seconds() {
        let patience = Patience { unsaid: Duration::from_millis(60), gap: Duration::from_millis(30), ..PATIENCE };
        let file = |text: &[u8], changed| Seen { text: text.to_vec(), changed: Some(date(changed)) };
        let tmp = tempfile::tempdir().unwrap();
        let new = || Wait::new(tmp.path(), patience);
        let at = |place: &str| tmp.path().join(place);
        let watched = |wait: &mut Wait, seen: &Seen| {
            let start = Instant::now();
            while !wait.long_enough(at("1"), seen) {
                std::thread::sleep(Duration::from_millis(1));
            }
            start.elapsed() >= patience.unsaid
        };
        let mut wait = new();
        assert!(watched(&mut wait, &file(b"", 1)));
        // Once is enough for this program, however often it goes for a turn.
        assert!(wait.long_enough(at("1"), &file(b"", 1)) && new().long_enough(at("1"), &file(b"", 1)));
        // Another one, though it says nothing either; and one that is just being written.
        assert!(watched(&mut wait, &file(b"", 3)));
        assert!(watched(&mut wait, &file(b"{", 3)));
        assert!(!wait.long_enough(at("2"), &file(b"{", 3)), "at another place");
        // Nobody has looked for a while: counted from the start again.
        assert!(!wait.long_enough(at("1"), &file(b"{", 5)));
        std::thread::sleep(patience.unsaid);
        assert!(watched(&mut wait, &file(b"{", 5)));
    }

    #[test]
    fn watches_all_of_them_at_the_same_time() {
        // Also those after one that is somebody's, and after another one that says nothing.
        let tmp = tempfile::tempdir().unwrap();
        let somebodys = says(&Holder { turn: "for a while".into(), ..holder(std::process::id()) });
        let row = row(tmp.path(), &[Some(vec![]), Some(somebodys), Some(vec![]), Some(gone()), Some(vec![0; 9])]);
        ours().turns.insert("for a while".into());
        let mut wait = Wait::new(tmp.path(), PATIENCE);
        assert!(matches!(row.past(&mut wait), Err(No::Busy)));
        ours().turns.remove("for a while");
        let watched: BTreeSet<PathBuf> = wait.unsaid.into_keys().collect();
        assert_eq!(watched, [0, 2, 4].map(|place| row.at(place)).into());
    }

    #[test]
    fn removes_what_nobody_wants_behind_it() {
        let tmp = tempfile::tempdir().unwrap();
        let row = row(tmp.path(), &[None, Some(gone()), Some(vec![]), Some(vec![LEFT]), None, Some(gone())]);
        goes_on(&row, PATIENCE).unwrap();
        // Somebody may just be about to write into the empty one. And after the first free place there is nobody.
        assert_eq!([0, 1, 2, 3, 4, 5].map(|place| row.at(place).exists()), [false, false, true, false, false, true]);
    }

    #[test]
    fn goes_on_after_those_that_say_nothing() {
        // As a power cut leaves them. All together take as long as one, and what the clock says doesn't matter.
        let tmp = tempfile::tempdir().unwrap();
        let row = row(tmp.path(), &[Some(vec![]), Some(vec![0; 200]), Some(gone()), Some(says(&holder(1))[..30].to_vec()), Some(vec![0xff; 9]), Some(vec![])]);
        let hour = Duration::from_secs(3600);
        for (place, date) in [SystemTime::now() + hour, date(0), SystemTime::now() - hour].into_iter().enumerate() {
            OpenOptions::new().write(true).open(row.at(place)).unwrap().set_modified(date).unwrap();
        }
        let patience = Patience { unsaid: Duration::from_millis(700), ..PATIENCE };
        let start = Instant::now();
        goes_on(&row, patience).unwrap();
        assert!((patience.unsaid..patience.unsaid * 4).contains(&start.elapsed()), "{:?}", start.elapsed());
        assert!((0..6).all(|place| !row.at(place).exists()));
    }

    #[test]
    fn waits_until_it_has_been_long_enough() {
        let tmp = tempfile::tempdir().unwrap();
        let short = Patience { turn: Duration::from_millis(50), ..PATIENCE };
        // One in front has the lock of the system, or its file alone says that it is there.
        for alone in [false, true] {
            let turn = if alone { without_lock(|| Turn::take(tmp.path(), PATIENCE)) } else { Turn::take(tmp.path(), PATIENCE) }.unwrap();
            for without in [false, true] {
                let start = Instant::now();
                let no = if without { without_lock(|| Turn::take(tmp.path(), short)) } else { Turn::take(tmp.path(), short) }.err().unwrap();
                assert!(matches!(no, No::Busy) && start.elapsed() >= short.turn, "{no:?}");
            }
            drop(turn);
        }
        // Nobody knows whether this one is still there. Whoever has the lock of the system needn't ask when it had that too.
        for guarded in [false, true] {
            let left = Holder { guarded, me: Me { started: Some(1), place: nowhere(), computer: Some("deck".into()) }, ..holder(7) };
            let row = row(tmp.path(), &[Some(says(&left))]);
            OpenOptions::new().write(true).open(row.at(0)).unwrap().set_modified(date(0)).unwrap();
            let no = without_lock(|| Turn::take(tmp.path(), short)).err().unwrap();
            assert!(
                matches!(&no, No::Unseen { file, computer, pid: 7, since } if *file == row.at(0) && computer == "deck" && *since == Some(date(0))),
                "{no:?}"
            );
            assert_eq!(Turn::take(tmp.path(), short).is_ok(), guarded);
        }
    }

    #[test]
    fn reads_when_the_disk_is_full() {
        // Files can be made, but nothing can be written into them; or not even that.
        for made in [true, false] {
            for left in [vec![], vec![Some(gone())]] {
                let tmp = tempfile::tempdir().unwrap();
                let row = row(tmp.path(), &left);
                let full = move |what, path: &Path| match (what, path.extension().is_some_and(|e| e == "guard")) {
                    (What::Write, false) if made && !path.exists() && !path.to_string_lossy().contains("try") => Ok(()),
                    (What::Write, false) => Err(ErrorKind::StorageFull.into()),
                    _ => Ok(()),
                };
                let there = || (0..5).filter(|place| row.at(*place).exists()).count();
                // Only the first one leaves a file, and only where there is none.
                let after = usize::from(made || !left.is_empty());
                for _ in 0..3 {
                    let turn = moment::watch(full, || Turn::take(tmp.path(), QUICK)).unwrap();
                    assert!(!turn.can_write());
                    assert!(matches!(Turn::take(tmp.path(), Patience { turn: Duration::ZERO, ..PATIENCE }), Err(No::Busy)));
                    drop(turn);
                    // Without the lock of the system it has nothing then.
                    let without =
                        move |what, path: &Path| if path.ends_with("sync.lock.guard") { Err(ErrorKind::PermissionDenied.into()) } else { full(what, path) };
                    let no = moment::watch(without, || Turn::take(tmp.path(), QUICK)).err().unwrap();
                    assert!(matches!(&no, No::Trouble(_, e) if is_full(e)), "{no:?}");
                    assert_eq!(there(), after);
                }
                goes_on(&row, QUICK).unwrap();
                let mut there = std::fs::read_dir(tmp.path()).unwrap().map(|file| file.unwrap().file_name());
                assert!(there.all(|name| name == "sync.lock.guard" || name == "sync.lock.wait"), "only those for the locks of the system");
            }
        }
    }

    #[test]
    fn says_nothing_rather_than_half_of_who_it_is() {
        let says = |kind: ErrorKind| known::<()>(Err(kind.into()));
        assert!([ErrorKind::NotFound, ErrorKind::PermissionDenied, ErrorKind::Unsupported].map(says).iter().all(|read| matches!(read, Ok(None))));
        // Too many open files, above all.
        assert!(known::<()>(Err(io::Error::from_raw_os_error(if cfg!(windows) { 4 } else { 24 }))).is_err());
        assert_eq!(known(Ok(1)).unwrap(), Some(1));
        // Here it knows all of it. What a computer of another kind says is shown with `--nocapture`.
        let me = Me::read().unwrap();
        println!("{}", serde_json::to_string(&me).unwrap());
        assert!(me.started.is_some() && me.computer.is_some());
        assert_eq!((me.place.boot.is_some(), me.place.numbers.is_some()), (cfg!(target_os = "linux"), cfg!(target_os = "linux")));
        assert_eq!(text(Ok(" a\n".into())).unwrap().as_deref(), Some("a"));
        assert_eq!(text(Ok("\n".into())).unwrap(), None);
        let id = "0123456789abcdef0123456789abcdef";
        assert_eq!(["", "uninitialized", id].map(|id| hidden(id.into()).map(|it| it.len())), [None, None, Some(32)]);
        assert_ne!(hidden(id.into()).unwrap(), id);
    }

    #[test]
    fn only_some_answers_mean_that_there_are_no_locks() {
        let tmp = tempfile::tempdir().unwrap();
        let says = |code: i32| {
            let guard = move |what, path: &Path| match what == What::Lock && path.ends_with("sync.lock.guard") {
                true => Err(io::Error::from_raw_os_error(code)),
                false => Ok(()),
            };
            moment::watch(guard, || Turn::take(tmp.path(), PATIENCE)).unwrap().no_locks
        };
        assert!(!Turn::take(tmp.path(), PATIENCE).unwrap().no_locks);
        #[cfg(unix)]
        let (none, others) =
            ([libc::ENOLCK, libc::ENOSYS, libc::EOPNOTSUPP, libc::EINVAL], [libc::EACCES, libc::EPERM, libc::EMFILE, libc::ENOSPC, libc::EIO, libc::EAGAIN]);
        // "Invalid function" and "not supported"; "too many open files", "denied", "in use", "locked", "disk full".
        #[cfg(windows)]
        let (none, others) = ([1, 50], [4, 5, 32, 33, 112]);
        assert_eq!((none.map(says), others.map(says)), (none.map(|_| true), others.map(|_| false)));
        // It can't even be opened.
        assert!(!without_lock(|| Turn::take(tmp.path(), PATIENCE)).unwrap().no_locks);
    }

    #[test]
    fn says_what_is_wrong_with_the_folder() {
        let tmp = tempfile::tempdir().unwrap();
        // It is made when it isn't there.
        let dir = tmp.path().join("data/more");
        drop(Turn::take(&dir, PATIENCE).unwrap());
        // Something else has its name.
        let file = tmp.path().join("file");
        std::fs::write(&file, b"").unwrap();
        let no = Turn::take(&file, PATIENCE).err().unwrap();
        assert!(matches!(&no, No::Trouble(at, _) if *at == file.join(FIRST)), "{no:?}");
        // One that can't be read may be somebody's. (Windows says the same about one that is just going away: there it waits.)
        std::fs::create_dir(dir.join(FIRST)).unwrap();
        let no = Turn::take(&dir, Patience { turn: Duration::from_millis(50), ..PATIENCE }).err().unwrap();
        assert!(matches!(&no, No::Trouble(at, _) if *at == dir.join(FIRST)), "{no:?}");
    }

    #[test]
    fn waits_while_a_file_is_going_away() {
        let tmp = tempfile::tempdir().unwrap();
        let wait = || Wait::new(tmp.path(), PATIENCE);
        let says = |code: &i32| No::Trouble(FIRST.into(), io::Error::from_raw_os_error(*code));
        // "Denied", "in use", "locked", "being deleted", "mapped"; and what no waiting changes.
        #[cfg(windows)]
        let (passes, stays): (&[i32], &[i32]) = (&[5, 32, 33, 303, 1224], &[3, 4, 112, 1117]);
        #[cfg(unix)]
        let (passes, stays): (&[i32], &[i32]) = (&[], &[libc::EACCES, libc::EPERM, libc::EBUSY, libc::EMFILE, libc::ENOSPC, libc::EIO]);
        for code in passes {
            let mut wait = wait();
            assert!(wait.again(says(code)).is_ok());
            // Nothing else all the time: it is the folder. Else somebody was there.
            wait.until = Instant::now();
            assert!(matches!(wait.again(says(code)), Err(No::Trouble(..))), "{code}");
            assert!(matches!(wait.again(No::Busy), Err(No::Busy)) && matches!(wait.again(says(code)), Err(No::Busy)), "{code}");
        }
        for code in stays {
            assert!(matches!(wait().again(says(code)), Err(No::Trouble(..))), "{code}");
        }
    }

    #[test]
    fn programs_that_wait_together_go_one_by_one() {
        // For files that say nothing, and without the lock of the system: two seconds later all of them are sure at the same moment that nobody
        // wants those.
        let tell = |dir: &Path, what: &[u8]| OpenOptions::new().append(true).create(true).open(dir.join("told")).unwrap().write_all(what).unwrap();
        if let Some(dir) = std::env::var_os("LEDGER_ANOTHER").map(PathBuf::from) {
            let turn = without_lock(|| Turn::take(&dir, PATIENCE)).unwrap();
            tell(&dir, b"in ");
            std::thread::sleep(Duration::from_millis(3));
            tell(&dir, b"out ");
            return drop(turn);
        }
        for _ in 0..times(1) {
            let tmp = tempfile::tempdir().unwrap();
            row(tmp.path(), &[Some(vec![]), Some(vec![0; 300])]);
            let start = Instant::now();
            let all: Vec<_> = (0..6).map(|_| another_program("programs_that_wait_together_go_one_by_one", tmp.path())).collect();
            assert!(all.into_iter().all(|mut one| one.wait().unwrap().success()));
            let took = start.elapsed();
            assert_eq!(std::fs::read_to_string(tmp.path().join("told")).unwrap(), "in out ".repeat(6));
            assert!((2..6).contains(&took.as_secs()), "{took:?}");
        }
    }

    #[test]
    fn one_at_a_time() {
        let tmp = tempfile::tempdir().unwrap();
        let inside = AtomicU64::new(0);
        std::thread::scope(|threads| {
            for n in 0..6 {
                let (dir, inside) = (tmp.path(), &inside);
                threads.spawn(move || {
                    for round in 0..50 {
                        let take = || Turn::take(dir, QUICK).unwrap();
                        let turn = if (n + round) % 3 == 0 { take() } else { without_lock(take) };
                        assert_eq!(inside.fetch_add(1, Ordering::SeqCst), 0);
                        std::thread::sleep(Duration::from_micros(100));
                        inside.fetch_sub(1, Ordering::SeqCst);
                        drop(turn);
                    }
                });
            }
        });
        assert!(!tmp.path().join(FIRST).exists());
    }
}
