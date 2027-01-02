//! The sync records (`sync.db`) as other modules will use them. Whatever goes
//! wrong, the records are there as they were last written; or whoever asks is
//! told that they can't be had now, or are broken. Wrong ones never pass for
//! the right ones.
//!
//! - [`faults`]: a program is ended before each of its changes to a file, the
//!   disk is full from there on, or that one change fails.
//! - [`power`]: the power goes while it writes.
//! - [`damage`]: the file is damaged, in many ways, or a part of it goes back to
//!   what it was.
//! - [`programs`]: several programs write, read and make it anew at the same
//!   time, and are ended at any moment.
//!
//! How often is a compromise: `LEDGER_TIMES=20` does everything twenty times
//! as often. Files are slow on Windows, so there it is a fourth of it when
//! nobody asks for more. Where the system has no locks is tested beside that
//! code, in `src/ledger/db.rs`.

mod damage;
mod faults;
mod files;
mod kept;
mod power;
mod programs;

use ludonimbus_core::ledger::{self, Book, Trouble};
use ludonimbus_core::paths::with_data_dir;
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

/// Which one of each game's records is there ([`record`]), and with an empty
/// name which one of the device's own.
type Numbers = BTreeMap<String, u64>;
/// The files in a folder, by name.
type Files = BTreeMap<String, Vec<u8>>;

fn times(usual: usize) -> usize {
    match std::env::var("LEDGER_TIMES") {
        Ok(n) => usual * n.parse::<usize>().unwrap(),
        Err(_) => usual,
    }
}

/// Of what can be tried one by one, or by chance: every how many is.
fn every(usual: usize) -> usize {
    match std::env::var_os("LEDGER_TIMES") {
        Some(_) => 1,
        None if cfg!(windows) => 4 * usual,
        None => usual,
    }
}

/// Runs this test in a program of its own, where it may change what is the
/// whole program's: `f` runs there.
fn alone(test: &str, f: impl FnOnce()) {
    if std::env::var_os("LEDGER_ALONE").is_some() {
        return f();
    }
    let done = Command::new(std::env::current_exe().unwrap()).args([test, "--exact", "--nocapture"]).env("LEDGER_ALONE", "1").output().unwrap();
    let said = String::from_utf8_lossy(&done.stdout) + String::from_utf8_lossy(&done.stderr);
    assert!(done.status.success() && said.contains("1 passed"), "{said}");
    print!("{said}");
}

fn key(n: usize) -> String {
    format!("game-{n}")
}

/// What the `n`-th record of a game says. Some are longer than others: they
/// take up one page of the file, or many.
fn record(key: &str, n: u64) -> String {
    let more = format!("{} {n} ", &key[..key.len().min(8)]).repeat([0, 20, 200, 1500][(n % 4) as usize]);
    serde_json::json!({ "game": key, "n": n, "more": more }).to_string()
}

/// Which one this is, when it is one of this game's.
fn number(key: &str, text: &str) -> u64 {
    let said: serde_json::Value = serde_json::from_str(text).unwrap();
    let n = said["n"].as_u64().unwrap();
    assert_eq!(text, record(key, n));
    n
}

fn numbers(book: &Book) -> Numbers {
    let games = book.games.iter().map(|(key, text)| (key.clone(), number(key, text)));
    games.chain([(String::new(), number("", &book.device))]).collect()
}

/// What is there. Nothing at all when nobody has written yet.
fn there() -> Result<Numbers, Trouble> {
    Ok(ledger::book()?.as_ref().map(numbers).unwrap_or_default())
}

/// What is there once the next record of this game is written, and the next one
/// of the device's own with it.
fn with_next(there: &Numbers, key: &str) -> Numbers {
    let mut then = there.clone();
    for key in ["", key] {
        *then.entry(key.into()).or_default() += 1;
    }
    then
}

/// Writes these two, and says what is there then.
fn play(key: &str) -> Result<Numbers, Trouble> {
    let now = with_next(&there()?, key);
    ledger::change(0, &record("", now[""]), &BTreeMap::from([(key.to_string(), Some(record(key, now[key])))]))?;
    Ok(now)
}

/// Makes it anew with these, when it is broken. Says what is there then.
fn starts_over(with: &Book) -> Result<Numbers, Trouble> {
    ledger::start_over(with.last, &with.device, &with.games)?;
    there()
}

/// Twelve games, some with short records and some with long ones.
fn some_games() -> (Files, Book) {
    let tmp = tempfile::tempdir().unwrap();
    with_data_dir(tmp.path(), || {
        for n in 0..12 {
            (0..=n % 4).for_each(|_| drop(play(&key(n)).unwrap()));
        }
        (files_in(tmp.path()), ledger::book().unwrap().unwrap())
    })
}

/// The same with an empty page in the middle, and what was there.
fn broken_one() -> (Files, Book) {
    let (mut files, book) = some_games();
    files.get_mut("sync.db").unwrap()[5 * 4096..6 * 4096].fill(0);
    (files, book)
}

fn files_in(dir: &Path) -> Files {
    let files = std::fs::read_dir(dir).unwrap().map(|file| file.unwrap()).filter(|file| file.file_type().unwrap().is_file());
    files.map(|file| (file.file_name().into_string().unwrap(), std::fs::read(file.path()).unwrap())).collect()
}

fn put_files(dir: &Path, files: &Files) {
    std::fs::create_dir_all(dir).unwrap();
    for name in files_in(dir).keys() {
        std::fs::remove_file(dir.join(name)).unwrap();
    }
    files.iter().for_each(|(name, bytes)| std::fs::write(dir.join(name), bytes).unwrap());
}

/// Nobody has changed a file.
#[track_caller]
fn is_as_before(dir: &Path, before: &Files) {
    let now = files_in(dir);
    let other: Vec<&String> = now.keys().chain(before.keys()).filter(|name| now.get(*name) != before.get(*name)).collect();
    assert!(other.is_empty(), "{other:?}");
}

#[test]
fn a_record_is_there_as_it_was_written() {
    let tmp = tempfile::tempdir().unwrap();
    // It isn't there yet. The user's name is a part of its path, and can be something like this.
    let dir = &tmp.path().join("用户 é %41#'&");
    with_data_dir(dir, || {
        // Nobody has written any yet. To ask doesn't make a database.
        assert_eq!((ledger::book(), ledger::one("a"), ledger::start_over(0, "", &BTreeMap::new())), (Ok(None), Ok(None), Ok(None)));
        assert!(!dir.join("sync.db").exists() && ledger::is_there() == Ok(false));

        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
        // Whatever is in a name.
        let odd = "'; 游戏 \u{0} \"%_";
        let writes = |above, device: &str, games: &[(&str, Option<&str>)]| {
            ledger::change(above, device, &games.iter().map(|(key, record)| (key.to_string(), record.map(String::from))).collect())
        };
        let is = |last, device: &str, games: &[(&str, &str)]| {
            let games: BTreeMap<String, String> = games.iter().map(|(key, record)| (key.to_string(), record.to_string())).collect();
            for key in ["a", "A", "b", odd] {
                assert_eq!(ledger::one(key), Ok(Some((last, games.get(key).cloned()))));
            }
            assert_eq!(ledger::book(), Ok(Some(Book { last, device: device.into(), games })));
        };
        let first = writes(0, "here", &[("a", Some("one")), (odd, Some("")), ("b", None)]).unwrap();
        assert!((now..now + 60_000).contains(&first));
        is(first, "here", &[("a", "one"), (odd, "")]);
        assert_eq!(ledger::is_there(), Ok(true));

        // The number grows with every write, also when the clock was put back since, and over the one in the old file.
        let ahead = now + 86_400_000;
        assert_eq!(writes(ahead, "here", &[]), Ok(ahead + 1));
        assert_eq!(writes(0, "there", &[("a", Some("two")), (odd, None), ("b", Some("one"))]), Ok(ahead + 2));
        is(ahead + 2, "there", &[("a", "two"), ("b", "one")]);

        // Up to the last one there is. No two writes ever have the same.
        let last = i64::MAX as u64;
        assert_eq!(writes(last - 1, "last", &[]), Ok(last));
        for above in [0, last, u64::MAX] {
            assert!(matches!(writes(above, "more", &[("a", None)]), Err(Trouble::Unreadable { .. })));
        }
        is(last, "last", &[("a", "two"), ("b", "one")]);
        assert_eq!(ledger::start_over(0, "", &BTreeMap::new()), Ok(None));
        assert_eq!(files_in(dir).into_keys().collect::<Vec<_>>(), ["sync.db", "sync.db-journal", "sync.locks"]);
    });
}

/// A database as the first version leaves it. This has to pass for good:
/// what is in the databases that users have can't be read any more when it
/// doesn't. Another format gets another file, and another one of these.
#[test]
fn what_is_there_already_can_be_read() {
    let tmp = tempfile::tempdir().unwrap();
    let db = rusqlite::Connection::open(tmp.path().join("sync.db")).unwrap();
    db.execute_batch(
        r#"CREATE TABLE game(id INTEGER PRIMARY KEY, key TEXT NOT NULL UNIQUE, rev INTEGER NOT NULL, record TEXT NOT NULL, sum BLOB NOT NULL) STRICT;
           CREATE TABLE own(id INTEGER PRIMARY KEY, rev INTEGER NOT NULL, record TEXT NOT NULL, sum BLOB NOT NULL) STRICT;
           INSERT INTO game VALUES(1, 'Hades', 1798000000000, '{"of":1}', x'6d4f1f59026f260b3e34402e043da50d');
           INSERT INTO game VALUES(2, '游戏', 1798000000001, '', x'2eafb5cddaca3c72f570d477e0b00d3d');
           INSERT INTO own VALUES(1, 1798000000001, '{"seen":1}', x'ae0f2732247ce7a719ca15c8889f3b46');
           PRAGMA application_id=1279544898;
           PRAGMA user_version=-1591297023;"#,
    )
    .unwrap();
    drop(db);
    with_data_dir(tmp.path(), || {
        let games = BTreeMap::from([("Hades".into(), r#"{"of":1}"#.into()), ("游戏".into(), String::new())]);
        let book = Book { last: 1_798_000_000_001, device: r#"{"seen":1}"#.into(), games };
        assert_eq!((ledger::book(), ledger::start_over(0, "", &BTreeMap::new())), (Ok(Some(book)), Ok(None)));
        ledger::change(0, "", &BTreeMap::from([("Hades".into(), None)])).unwrap();
    });
}
