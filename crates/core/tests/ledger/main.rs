//! The sync records (`sync.db`) as other modules will use them. Whatever goes
//! wrong, a record is there as it was last written; or whoever asks is told
//! that it can't be had now, or is gone. An old or a wrong one never passes
//! for the right one.
//!
//! - [`faults`]: a program is ended before each of its changes to a file, the
//!   disk is full from there on, or that one change fails.
//! - [`power`]: the power goes while it writes.
//! - [`damage`]: the file is damaged, in many ways.
//! - [`programs`]: several programs write, read and mend at the same time, and
//!   are ended at any moment. Some find that the system has no locks.
//!
//! How often is a compromise: `LEDGER_TIMES=20` does everything twenty times
//! as often. Files are slow on Windows, so there it is a fourth of it when
//! nobody asks for more. How programs queue for the database is tested where
//! that is written, in `src/ledger/queue.rs`.

mod damage;
mod faults;
mod files;
mod power;
mod programs;

use ludonimbus_core::ledger::{self, Row, Trouble};
use ludonimbus_core::paths::with_data_dir;
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

/// The records of all games.
type Records = BTreeMap<String, Row>;
/// Which one of each game's is there ([`record`]).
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
fn number(key: &str, row: &Row) -> u64 {
    let said: serde_json::Value = serde_json::from_str(&row.record).unwrap();
    let n = said["n"].as_u64().unwrap();
    assert_eq!(row.record, record(key, n));
    n
}

/// Writes the next record of this game.
fn play(key: &str) -> Result<Row, Trouble> {
    let was = ledger::read(key)?;
    let record = record(key, was.as_ref().map_or(1, |row| number(key, row) + 1));
    let rev = ledger::write(key, was.map(|row| row.rev), 0, &record)?;
    Ok(Row { rev, record })
}

fn numbers(records: &Records) -> Numbers {
    records.iter().map(|(key, row)| (key.clone(), number(key, row))).collect()
}

fn revs(records: &Records) -> BTreeMap<String, u64> {
    records.iter().map(|(key, row)| (key.clone(), row.rev)).collect()
}

/// Mends it, and says what is there then.
fn mended(known: &BTreeMap<String, u64>) -> Result<Numbers, Trouble> {
    let mended = ledger::mend(known)?;
    assert!(mended.is_none_or(|mended| mended.copy.is_file()));
    ledger::read_all().map(|all| numbers(&all))
}

/// Twelve games, some with short records and some with long ones.
fn some_games() -> (Files, Records) {
    let tmp = tempfile::tempdir().unwrap();
    with_data_dir(tmp.path(), || {
        for n in 0..12 {
            (0..=n % 4).for_each(|_| drop(play(&key(n)).unwrap()));
        }
        (files_in(tmp.path()), ledger::read_all().unwrap())
    })
}

/// The same with an empty page in the middle, and what the old files know.
fn broken_one() -> (Files, BTreeMap<String, u64>) {
    let (mut files, records) = some_games();
    files.get_mut("sync.db").unwrap()[5 * 4096..6 * 4096].fill(0);
    (files, revs(&records))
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
        assert_eq!((ledger::read("a"), ledger::read_all(), ledger::revs()), (Ok(None), Ok(Records::new()), Ok(BTreeMap::new())));
        assert!(!dir.join("sync.db").exists());
        assert_eq!(ledger::mend(&BTreeMap::new()), Ok(None));

        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
        let first = ledger::write("a", None, 0, "one").unwrap();
        assert!((now..now + 60_000).contains(&first));
        let row = |rev, record: &str| Row { rev, record: record.into() };
        assert_eq!(ledger::read("a"), Ok(Some(row(first, "one"))));
        assert_eq!(ledger::read("A"), Ok(None));
        // Whatever is in a name.
        let odd = "'; 游戏 \u{0} \"%_";
        let other = ledger::write(odd, None, 0, "").unwrap();
        let all = Records::from([("a".into(), row(first, "one")), (odd.into(), row(other, ""))]);
        assert_eq!((ledger::read_all(), ledger::revs()), (Ok(all.clone()), Ok(revs(&all))));

        // The same again isn't written again.
        let before = std::fs::read(dir.join("sync.db")).unwrap();
        assert_eq!(ledger::write("a", Some(first), first, "one"), Ok(first));
        assert!(std::fs::read(dir.join("sync.db")).unwrap() == before);
        // The number grows with every write, also when the clock was put back since, and over the one in the old files.
        let ahead = now + 86_400_000;
        assert_eq!(ledger::write("a", Some(first), ahead, "one"), Ok(ahead + 1));
        assert_eq!(ledger::write("a", Some(ahead + 1), 0, "two"), Ok(ahead + 2));

        // It was made from one that isn't there any more.
        for was in [None, Some(first), Some(ahead + 1), Some(ahead + 3)] {
            assert_eq!(ledger::write("a", was, 0, "three"), Err(Trouble::Changed));
        }
        assert_eq!(ledger::write("b", Some(1), 0, "three"), Err(Trouble::Changed));
        assert_eq!((ledger::read("a"), ledger::read("b")), (Ok(Some(row(ahead + 2, "two"))), Ok(None)));
        // There is room for any number.
        assert_eq!(ledger::write("b", None, u64::MAX - 1, "one"), Ok(u64::MAX));
        assert_eq!(ledger::read("b"), Ok(Some(row(u64::MAX, "one"))));
        assert_eq!(ledger::mend(&BTreeMap::new()), Ok(None));
        // Only these stay, and `sync.lock.wait` once there were two turns within 20 ms.
        let stays = |name: &&String| *name != "sync.lock.wait";
        assert_eq!(files_in(dir).keys().filter(stays).collect::<Vec<_>>(), ["sync.db", "sync.db-journal", "sync.lock.guard"]);
    });
}

/// A database as the first version leaves it. This has to pass for good:
/// what is in the databases that users have can't be read any more when it
/// doesn't. For a new format, another one like it goes beside it.
#[test]
fn what_is_there_already_can_be_read() {
    let tmp = tempfile::tempdir().unwrap();
    let db = rusqlite::Connection::open(tmp.path().join("sync.db")).unwrap();
    db.execute_batch(
        r#"CREATE TABLE game(id INTEGER PRIMARY KEY, key TEXT NOT NULL UNIQUE, rev INTEGER NOT NULL, record TEXT NOT NULL, sum BLOB NOT NULL) STRICT;
           INSERT INTO game VALUES(1, 'Hades', 1798000000000, '{"of":1}', x'6d4f1f59026f260b3e34402e043da50d');
           INSERT INTO game VALUES(2, '游戏', 1798000000001, '', x'2eafb5cddaca3c72f570d477e0b00d3d');
           PRAGMA application_id=1279544898;
           PRAGMA user_version=65537;"#,
    )
    .unwrap();
    drop(db);
    with_data_dir(tmp.path(), || {
        let row = |rev, record: &str| Row { rev, record: record.into() };
        let all = Records::from([("Hades".into(), row(1_798_000_000_000, r#"{"of":1}"#)), ("游戏".into(), row(1_798_000_000_001, ""))]);
        assert_eq!((ledger::read_all(), ledger::mend(&revs(&all))), (Ok(all.clone()), Ok(None)));
        ledger::write("Hades", Some(1_798_000_000_000), 0, "").unwrap();
    });
}
