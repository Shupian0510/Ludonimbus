//! Asking right before every write, for work that the user's settings may
//! call off while it is under way: one game of 「全部同步」
//! ([`crate::sync::Withheld`]).
//!
//! Such work asks the cloud a good many things before it writes anything,
//! waits for other programs in between, and writes in many places. What the
//! user changes meanwhile counts, up to the moment a write is sent. So asking
//! isn't left to the code that writes: there are three ways to change
//! anything syncs go by, and each asks here itself, at the last moment.
//!
//! - **The cloud.** Every request of a [`crate::cloud::Cloud`] that changes
//!   something there goes through [`crate::cloud::asked::Asked`], which asks
//!   right before it is sent: after whatever was read for it.
//! - **The settings.** [`crate::config::update`] asks under their lock, by
//!   what it just read, which nobody can change until it has written.
//! - **What this device remembers of its syncs.** [`crate::state::update`]
//!   asks under the lock of that file, which it may have waited for.
//!
//! The answer is up to the rule the work was started with ([`during`]). Other
//! work has none: nothing is asked, and nothing costs more than before.
//!
//! Some of it is one piece, which stopping halfway would leave to be put right
//! by somebody: a version with its files in the cloud and no manifest, an
//! upgrade of the whole cloud. It asks before the first thing it writes, and
//! then it is finished ([`one_piece`]). So is what was begun on this device
//! before anything of it was sent ([`finishing`]).
//!
//! All of this goes by thread. A sync does its work on the thread that asks
//! for it, the requests of the cloud included; one that handed writes to
//! another thread would have to take its rule there.

use crate::config::{self, AppConfig};
use anyhow::Result;
use std::cell::RefCell;
use std::rc::Rc;

/// Whether the work it was started for may still write.
pub(crate) trait Rule {
    /// The settings are `now` (or why they can't be read). An error is why the
    /// work ends here, and is what the write fails with.
    fn may(&mut self, now: Result<&AppConfig, &anyhow::Error>) -> Result<()>;

    /// The work changed the settings itself, and they are `now` since. Only
    /// said of a change [`Rule::may`] was asked about.
    fn changed(&mut self, now: &AppConfig);
}

/// A rule that whoever started the work looks at once it is over.
impl<R: Rule> Rule for Rc<RefCell<R>> {
    fn may(&mut self, now: Result<&AppConfig, &anyhow::Error>) -> Result<()> {
        self.borrow_mut().may(now)
    }

    fn changed(&mut self, now: &AppConfig) {
        self.borrow_mut().changed(now);
    }
}

/// How far the work is with what is done whole or not at all.
#[derive(Clone, Copy, PartialEq)]
enum Piece {
    /// It isn't at such a piece: every write asks.
    None,
    /// Nothing of it is written yet: the first write asks.
    Ahead,
    /// It was begun, and is finished whatever the settings say.
    Begun,
}

struct Work {
    rule: Box<dyn Rule>,
    piece: Piece,
}

thread_local! {
    /// The work under way on this thread that has a rule.
    static WORK: RefCell<Option<Work>> = const { RefCell::new(None) };
}

/// Puts back what was in force around something, also when that panics.
struct Around(Option<Work>);

impl Drop for Around {
    fn drop(&mut self) {
        let around = self.0.take();
        let _ = WORK.try_with(|w| *w.borrow_mut() = around);
    }
}

/// Do `f`, asking `rule` before everything it writes.
pub(crate) fn during<T>(rule: impl Rule + 'static, f: impl FnOnce() -> T) -> T {
    let work = Work { rule: Box::new(rule), piece: Piece::None };
    let _around = Around(WORK.with(|w| w.replace(Some(work))));
    f()
}

/// Do `f`, which isn't part of the work under way: what happens while a
/// request is with the cloud. A backend may note something of its own (a new
/// sign-in), and in tests the user, or another device, does something in that
/// moment. Nothing of it is asked about, or taken for the work's own.
pub(crate) fn elsewhere<T>(f: impl FnOnce() -> T) -> T {
    let _around = Around(WORK.with(|w| w.take()));
    f()
}

/// The piece the work is at becomes `piece` while `f` runs.
fn at<T>(piece: Piece, f: impl FnOnce() -> T) -> T {
    struct Back(Option<Piece>);
    impl Drop for Back {
        fn drop(&mut self) {
            if let Some(before) = self.0 {
                let _ = WORK.try_with(|w| w.borrow_mut().iter_mut().for_each(|w| w.piece = before));
            }
        }
    }
    let _back = Back(WORK.with(|w| w.borrow_mut().as_mut().map(|w| std::mem::replace(&mut w.piece, piece))));
    f()
}

/// Do `f`, which is done whole or not at all: its first write asks, and once
/// that may go, the rest of it isn't asked about. In a larger piece it is
/// part of that one.
pub(crate) fn one_piece<T>(f: impl FnOnce() -> T) -> T {
    match WORK.with(|w| w.borrow().as_ref().is_some_and(|w| w.piece == Piece::None)) {
        true => at(Piece::Ahead, f),
        false => f(),
    }
}

/// Do `f`, which finishes what was begun: nothing of it is asked about.
pub(crate) fn finishing<T>(f: impl FnOnce() -> T) -> T {
    at(Piece::Begun, f)
}

/// How far the work under way is, when it has a rule.
fn piece() -> Option<Piece> {
    WORK.with(|w| w.borrow().as_ref().map(|w| w.piece))
}

/// Whether the work under way may go on, by the settings as they are now: for
/// work that would rather stop before it does more that leads to a write. Yes
/// when there is no rule for it, and while something begun is finished.
pub(crate) fn still() -> Result<()> {
    let Some(piece) = piece() else { return Ok(()) };
    about_to_ask(piece);
    if piece == Piece::Begun {
        return Ok(());
    }
    // Read before the rule is borrowed: a lost file is put back on the way.
    let now = config::load();
    answer(now.as_ref())
}

/// [`still`], for what is written right after this.
pub(crate) fn ask() -> Result<()> {
    still()?;
    begun();
    Ok(())
}

/// [`ask`], by settings just read under their lock and about to be changed.
/// Also while something begun is finished: the change is made then, but what
/// the user changed before it isn't taken for a part of it, and ends the work
/// after that piece.
pub(crate) fn ask_by(now: &AppConfig) -> Result<()> {
    let asked = answer(Ok(now));
    if piece() == Some(Piece::Begun) {
        return Ok(());
    }
    asked?;
    begun();
    Ok(())
}

fn answer(now: Result<&AppConfig, &anyhow::Error>) -> Result<()> {
    WORK.with(|w| w.borrow_mut().as_mut().map_or(Ok(()), |w| w.rule.may(now)))
}

/// The first write of a piece that is ahead goes now.
fn begun() {
    WORK.with(|w| {
        if let Some(work) = w.borrow_mut().as_mut().filter(|w| w.piece == Piece::Ahead) {
            work.piece = Piece::Begun;
        }
    })
}

/// The work under way changed the settings, as [`ask_by`] let it: they are
/// `now` since.
pub(crate) fn changed(now: &AppConfig) {
    WORK.with(|w| {
        if let Some(work) = w.borrow_mut().as_mut() {
            work.rule.changed(now);
        }
    })
}

thread_local! {
    /// What [`before_asking`] does each time.
    static EACH: RefCell<Option<Box<dyn FnMut(bool)>>> = const { RefCell::new(None) };
}

/// Do `f`, and `each` right before every time the settings are asked about in
/// it: the last moment for the user to change one. Where the work changes them
/// itself that is before it has their lock ([`about_to_change`]). Times when
/// they aren't asked about, as what was begun is being finished, count too, and
/// `each` is told so. For tests.
#[doc(hidden)]
pub fn before_asking<T>(each: impl FnMut(bool) + 'static, f: impl FnOnce() -> T) -> T {
    EACH.set(Some(Box::new(each)));
    let done = f();
    EACH.take();
    done
}

/// The work under way is about to change the settings itself, and doesn't have
/// their lock yet.
pub(crate) fn about_to_change() {
    if let Some(piece) = piece() {
        about_to_ask(piece);
    }
}

fn about_to_ask(piece: Piece) {
    if let Some(mut each) = EACH.take() {
        elsewhere(|| each(piece == Piece::Begun));
        EACH.set(Some(each));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud::asked::Asked;
    use crate::cloud::library;
    use crate::cloud::memory::Memory;
    use crate::cloud::store::{Entry, Store};
    use crate::lockfile::FileLock;
    use crate::{paths, state};
    use std::path::Path;
    use std::sync::{Arc, Mutex};

    /// What happened, in order: what the cloud was asked, and each time the
    /// rule was.
    type Log = Arc<Mutex<Vec<String>>>;

    /// Lets the work go on while this device is called "go".
    struct Named(Log);

    impl Rule for Named {
        fn may(&mut self, now: Result<&AppConfig, &anyhow::Error>) -> Result<()> {
            let held = |file: std::path::PathBuf, lock: &'static str| FileLock::is_held(&file.with_file_name(lock)).then_some(lock);
            let locks = [held(paths::config_file(), "config.lock"), held(paths::state_file(), "state.lock")];
            let locks: Vec<&str> = locks.into_iter().flatten().collect();
            self.0.lock().unwrap().push(["asked"].into_iter().chain(locks).collect::<Vec<_>>().join(" "));
            match now {
                Ok(c) if c.device.name == "go" => Ok(()),
                _ => anyhow::bail!("called off"),
            }
        }

        fn changed(&mut self, now: &AppConfig) {
            self.0.lock().unwrap().push(format!("changed to {:?}", now.language));
        }
    }

    /// A cloud in memory that writes down what it is asked.
    struct Noted(Memory, Log);

    impl Noted {
        fn note(&self, what: &str, path: &str) {
            self.1.lock().unwrap().push(format!("{what} {path}"));
        }
    }

    impl Store for Noted {
        fn kind(&self) -> &'static str {
            "memory"
        }
        fn label(&self) -> String {
            "memory".into()
        }
        fn check(&self) -> Result<()> {
            self.note("check", "");
            Ok(())
        }
        fn list(&self, dir: &str) -> Result<Vec<Entry>> {
            self.note("list", dir);
            self.0.list(dir)
        }
        fn read(&self, path: &str) -> Result<Option<Vec<u8>>> {
            self.note("read", path);
            self.0.read(path)
        }
        fn download(&self, path: &str, dest: &Path) -> Result<()> {
            self.note("download", path);
            self.0.download(path, dest)
        }
        fn write(&self, path: &str, data: &[u8]) -> Result<()> {
            self.note("write", path);
            self.0.write(path, data)
        }
        fn upload(&self, path: &str, src: &Path) -> Result<()> {
            self.note("upload", path);
            self.0.upload(path, src)
        }
        fn remove(&self, path: &str) -> Result<()> {
            self.note("remove", path);
            self.0.remove(path)
        }
    }

    /// A data folder of its own, a cloud, and what happened.
    struct Bench {
        cloud: Asked<Noted>,
        log: Log,
        tmp: tempfile::TempDir,
        _env: paths::TestEnv,
    }

    impl Bench {
        fn new() -> Bench {
            let tmp = tempfile::tempdir().unwrap();
            let mut env = paths::TestEnv::new();
            env.set("LUDONIMBUS_HOME", tmp.path().join("home"));
            call("go");
            let log = Log::default();
            Bench { cloud: Asked(Noted(Memory::new(), log.clone())), log, tmp, _env: env }
        }

        fn rule(&self) -> Named {
            Named(self.log.clone())
        }

        fn take(&self) -> Vec<String> {
            std::mem::take(&mut *self.log.lock().unwrap())
        }

        /// Everything that changes something syncs go by, tried once, and
        /// which of it went.
        fn write_everywhere(&self) -> Vec<&'static str> {
            let file = self.tmp.path().join("pack.zip");
            std::fs::write(&file, b"pack").unwrap();
            let went = [
                ("check", self.cloud.check().is_ok()),
                ("write", self.cloud.write("a", b"a").is_ok()),
                ("upload", self.cloud.upload("b", &file).is_ok()),
                ("remove", self.cloud.remove("c").is_ok()),
                ("settings", speak("en").is_ok()),
                ("state", state::update(|s| s.device_seen_at = None).is_ok()),
            ];
            went.into_iter().filter(|(_, went)| *went).map(|(what, _)| what).collect()
        }
    }

    const EVERYWHERE: [&str; 6] = ["check", "write", "upload", "remove", "settings", "state"];

    /// The user calls this device `name`.
    fn call(name: &str) {
        elsewhere(|| {
            config::update(|c| {
                c.device.name = name.into();
                Ok(())
            })
            .unwrap()
        })
    }

    /// The work sets a language itself.
    fn speak(language: &str) -> Result<()> {
        config::update(|c| {
            c.language = language.into();
            Ok(())
        })
    }

    #[test]
    fn everything_that_writes_asks_and_nothing_that_reads() {
        let b = Bench::new();
        // Work without a rule goes on whatever happens.
        call("stop");
        assert_eq!(b.write_everywhere(), EVERYWHERE);
        assert!(!b.take().iter().any(|l| l.starts_with("asked")));

        call("go");
        during(b.rule(), || {
            assert_eq!(b.write_everywhere(), EVERYWHERE);
            call("stop");
            b.take();
            b.cloud.list("").unwrap();
            assert_eq!(b.cloud.read("a").unwrap().as_deref(), Some(&b"a"[..]));
            b.cloud.download("b", &b.tmp.path().join("b")).unwrap();
            assert_eq!(b.take(), ["list ", "read a", "download b"]);

            let (settings, noted) = (std::fs::read(paths::config_file()).unwrap(), std::fs::read(paths::state_file()).unwrap());
            assert_eq!(b.write_everywhere(), [""; 0]);
            assert!(!b.take().iter().any(|l| !l.starts_with("asked")), "something was sent");
            assert_eq!((std::fs::read(paths::config_file()).unwrap(), std::fs::read(paths::state_file()).unwrap()), (settings, noted));
        });
        // It is over: what comes after it has no rule.
        assert_eq!(b.write_everywhere(), EVERYWHERE);
    }

    /// As late as can be: a card is read once more before it is written, and
    /// the settings and the state are asked about while nobody else can
    /// change them.
    #[test]
    fn it_is_asked_right_before_it_is_written() {
        let b = Bench::new();
        let card = library::new_record("Tale", &["steam:1".to_string()], "main", "d-here", chrono::Utc::now());
        during(b.rule(), || {
            library::save(&b.cloud, &card, "d-here", chrono::Utc::now()).unwrap();
            let path = format!("library/{}.json", card.id);
            assert_eq!(b.take(), [format!("read {path}"), "asked".into(), format!("write {path}")]);

            speak("en").unwrap();
            assert_eq!(b.take(), ["asked config.lock", "changed to \"en\""]);
            state::update(|s| s.device_seen_at = None).unwrap();
            assert_eq!(b.take(), ["asked state.lock"]);
        });
    }

    /// Once the first write of it went, the rest does too, and only the rest.
    /// Called off before that, nothing of it goes.
    #[test]
    fn what_is_one_piece_is_done_whole_or_not_at_all() {
        let b = Bench::new();
        let write = |path: &str| b.cloud.write(path, b"x").is_ok();
        during(b.rule(), || {
            let went = one_piece(|| {
                // Looking doesn't begin it.
                still().unwrap();
                let first = write("1");
                call("stop");
                // A piece in it is part of it.
                (first, one_piece(|| write("2")), b.write_everywhere(), still().is_ok())
            });
            assert_eq!(went, (true, true, EVERYWHERE.to_vec(), true));
            assert!(!write("3") && still().is_err());

            call("go");
            let went = one_piece(|| {
                still().unwrap();
                call("stop");
                (still().is_ok(), write("4"), b.write_everywhere().len())
            });
            assert_eq!(went, (false, false, 0));
            // Begun before it was handed over: finished.
            assert_eq!(finishing(|| b.write_everywhere()), EVERYWHERE);
            assert!(!write("5"));
        });
        assert_eq!(b.cloud.0 .0.paths(), ["1", "2", "a", "b"]);
    }

    /// Only what the work changed in the settings itself is said to be its
    /// own, also in a piece that is finished: not what the user changed while
    /// a request was under way.
    #[test]
    fn what_the_user_changes_meanwhile_is_not_its_own() {
        let b = Bench::new();
        let changed = || b.take().into_iter().filter(|l| l.starts_with("changed")).count();
        during(b.rule(), || {
            call("go");
            assert_eq!(changed(), 0);
            speak("en").unwrap();
            assert_eq!(changed(), 1);
            finishing(|| {
                call("stop");
                b.take();
                speak("zh-CN").unwrap();
                // The rule hears of it, so that the work ends after this.
                assert_eq!(b.take(), ["asked config.lock", "changed to \"zh-CN\""]);
            });
        });
    }

    /// Work that breaks off leaves no rule behind for what this thread does
    /// next, nor a piece it had begun.
    #[test]
    fn nothing_is_left_of_it_after_a_panic() {
        let b = Bench::new();
        let panics = |f: &dyn Fn()| assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).is_err());
        during(b.rule(), || {
            panics(&|| finishing(|| panic!("in a piece")));
            panics(&|| elsewhere(|| panic!("in a request")));
            call("stop");
            assert!(b.cloud.write("1", b"x").is_err());
        });
        panics(&|| during(b.rule(), || panic!("in the work")));
        assert_eq!(b.write_everywhere(), EVERYWHERE);
    }
}
