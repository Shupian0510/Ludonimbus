//! The file is damaged from outside: by a disk or a memory that has gone bad,
//! a copy that stopped halfway, or somebody who puts back an older one.
//!
//! Each record is as it was last written then. Or whoever knows its number, as
//! `state.json` does, is told: the database is broken, or the record is gone,
//! or its number is a smaller one. And what only can't be read isn't mended.

use super::*;
use files::Unreadable;
use ludonimbus_core::moment::{self, What};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use rusqlite::{ffi, Connection};
use std::ops::Range;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// What becomes of the database. The second one is as it was earlier.
type Damage = fn(&mut StdRng, &mut Vec<u8>, &[u8]);

fn page(rng: &mut StdRng, db: &[u8]) -> Range<usize> {
    let from = rng.gen_range(0..db.len() / 4096) * 4096;
    from..from + 4096
}

const BROKEN: [(&str, Damage); 13] = [
    ("one bit is wrong", |rng, db, _| {
        let at = rng.gen_range(0..db.len());
        db[at] ^= 1 << rng.gen_range(0..8);
    }),
    ("one is wrong where a page says what it has", |rng, db, _| {
        let at = page(rng, db).start + rng.gen_range(0..16);
        db[at] ^= 1 << rng.gen_range(0..8);
    }),
    ("512 bytes are empty", |rng, db, _| {
        let at = rng.gen_range(0..db.len() / 512) * 512;
        db[at..at + 512].fill(0);
    }),
    ("a page is empty", |rng, db, _| {
        let page = page(rng, db);
        db[page].fill(0);
    }),
    ("a page has something else in it", |rng, db, _| {
        let page = page(rng, db);
        rng.fill(&mut db[page]);
    }),
    ("ten pages have", |rng, db, _| {
        for _ in 0..10 {
            let page = page(rng, db);
            rng.fill(&mut db[page]);
        }
    }),
    ("two pages changed places", |rng, db, _| {
        let (one, other) = (page(rng, db), page(rng, db));
        let was = db[one.clone()].to_vec();
        db.copy_within(other.clone(), one.start);
        db[other].copy_from_slice(&was);
    }),
    ("a page has what another one has", |rng, db, _| {
        let (one, other) = (page(rng, db), page(rng, db));
        db.copy_within(other, one.start);
    }),
    ("the first page has something else in it", |rng, db, _| rng.fill(&mut db[..4096])),
    ("it is cut off", |rng, db, _| db.truncate(rng.gen_range(1..db.len()))),
    ("all of it is something else", |rng, db, _| rng.fill(&mut db[..])),
    ("it is a text", |_, db, _| *db = b"{ \"not\": \"a database\" }".repeat(200)),
    ("a page is as it was earlier", |rng, db, earlier| {
        let page = page(rng, &earlier[..earlier.len().min(db.len())]);
        db[page.clone()].copy_from_slice(&earlier[page]);
    }),
];

/// Whether only the number of a record tells that it isn't the last one.
#[derive(Clone, Copy, PartialEq)]
enum Lacks {
    /// Whoever asks is told that the database is broken.
    Nothing,
    /// Some may not be there.
    Some,
    /// And some may be older.
    New,
}

/// The records are these, as far as they are found.
fn is_right(what: &str, records: &Records, found: impl Fn(&str) -> Result<Option<Row>, Trouble>, lacks: Lacks) {
    for (key, row) in records {
        match found(key) {
            Ok(Some(found)) if found == *row => {}
            Ok(Some(found)) => {
                assert!(lacks == Lacks::New && found.rev < row.rev, "{what}: {key} is {found:?} and not {row:?}");
                number(key, &found);
            }
            Ok(None) => assert!(lacks != Lacks::Nothing, "{what}: {key} isn't there, and should be {row:?}"),
            Err(e) => assert!(matches!(e, Trouble::Broken(_)), "{what}: {key}: {e:?}"),
        }
    }
}

/// Reads and writes in this damaged database, mends it, and makes anew what
/// couldn't be kept. Says how many records couldn't, `None` when nothing was
/// found to be wrong.
fn goes_through(what: &str, dir: &Path, rng: &mut StdRng, mut records: Records, lacks: Lacks) -> Option<usize> {
    is_right(what, &records, ledger::read, lacks);
    let all = ledger::read_all();
    is_right(what, &records, |key| all.clone().map(|all| all.get(key).cloned()), lacks);
    // Its numbers aren't checked, but all of them are there.
    let numbers = ledger::revs();
    if let Ok(all) = &numbers {
        let none = records.keys().find(|key| !all.contains_key(*key));
        assert!(none.is_none() || lacks != Lacks::Nothing, "{what}: no number for {none:?}");
    }
    let mut told = all.is_err() || numbers.is_err() || records.keys().any(|key| ledger::read(key).is_err());

    // Somebody writes before anybody has noticed.
    if rng.gen_bool(0.5) {
        let (key, row) = records.iter().nth(rng.gen_range(0..records.len())).map(|(key, row)| (key.clone(), row.clone())).unwrap();
        let record = record(&key, number(&key, &row) + 1);
        match ledger::write(&key, Some(row.rev), row.rev, &record) {
            Ok(rev) => drop(records.insert(key, Row { rev, record })),
            Err(Trouble::Changed) => assert!(lacks != Lacks::Nothing, "{what}"),
            Err(e) => {
                assert!(matches!(e, Trouble::Broken(_)), "{what}: {e:?}");
                told = true;
            }
        }
    }

    let good: Vec<&String> = records.iter().filter(|(key, row)| ledger::read(key).is_ok_and(|found| found.as_ref() == Some(row))).map(|(key, _)| key).collect();
    let (known, damaged) = (revs(&records), std::fs::read(dir.join("sync.db")).ok());
    let mended = ledger::mend(&known).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    let all = ledger::read_all().unwrap_or_else(|e| panic!("{what}, mended: {e:?}"));
    let lost = match &mended {
        None => {
            assert!(!told, "{what}: somebody was told that it is broken, and nobody mends it");
            is_right(what, &records, |key| Ok(all.get(key).cloned()), lacks);
            return None;
        }
        Some(mended) => &mended.lost,
    };
    assert_eq!(lost.iter().find(|key| good.contains(key)), None, "{what}: it could be read before");
    assert!(std::fs::read(&mended.as_ref().unwrap().copy).ok() == damaged, "{what}");
    for (key, row) in &records {
        assert_eq!(all.get(key), (!lost.contains(key)).then_some(row), "{what}: {key}");
    }
    assert_eq!(ledger::mend(&known), Ok(None), "{what}");
    for key in lost {
        let row = records.get_mut(key).unwrap();
        row.rev = ledger::write(key, None, row.rev, &row.record).unwrap();
        assert!(row.rev > known[key]);
    }
    assert_eq!(ledger::read_all().unwrap(), records, "{what}");
    Some(lost.len())
}

/// Twelve games as they were earlier, and as they are now.
fn earlier_and_now() -> (Files, Files, Records) {
    let (earlier, _) = some_games();
    let tmp = tempfile::tempdir().unwrap();
    put_files(tmp.path(), &earlier);
    with_data_dir(tmp.path(), || {
        (0..30).for_each(|n| drop(play(&key(n * 7 % 12)).unwrap()));
        (earlier, files_in(tmp.path()), ledger::read_all().unwrap())
    })
}

/// The same for more games. Their names are so long that the index takes up
/// many pages, as with hundreds of games.
fn long_names() -> (Files, Files, Records) {
    let tmp = tempfile::tempdir().unwrap();
    with_data_dir(tmp.path(), || {
        let name = |n: usize| format!("{}{}", key(n), " and more".repeat(70));
        (0..40).for_each(|n| drop(play(&name(n)).unwrap()));
        let earlier = files_in(tmp.path());
        (0..30).for_each(|n| drop(play(&name(n * 7 % 45)).unwrap()));
        (earlier, files_in(tmp.path()), ledger::read_all().unwrap())
    })
}

#[test]
fn a_record_is_right_or_one_is_told() {
    let both = [earlier_and_now(), long_names()];
    for (what, damage) in BROKEN {
        let times = times(20 / every(1));
        let (next, noticed, had, lost) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0));
        std::thread::scope(|threads| {
            for _ in 0..4 {
                threads.spawn(|| {
                    let tmp = tempfile::tempdir().unwrap();
                    while let Some(n) = Some(next.fetch_add(1, Relaxed)).filter(|n| *n < times) {
                        let mut rng = StdRng::seed_from_u64(n as u64);
                        let (earlier, now, records) = &both[n % 2];
                        let mut files = now.clone();
                        damage(&mut rng, files.get_mut("sync.db").unwrap(), &earlier["sync.db"]);
                        put_files(tmp.path(), &files);
                        let lacks = if what.contains("earlier") { Lacks::New } else { Lacks::Nothing };
                        let done = with_data_dir(tmp.path(), || goes_through(&format!("{what}, {n}"), tmp.path(), &mut rng, records.clone(), lacks));
                        if let Some(gone) = done {
                            noticed.fetch_add(1, Relaxed);
                            had.fetch_add(records.len(), Relaxed);
                            lost.fetch_add(gone, Relaxed);
                        }
                    }
                });
            }
        });
        let (noticed, had, lost) = (noticed.into_inner(), had.into_inner(), lost.into_inner());
        println!("{what}: {times} times, noticed {noticed} times, {:.1} of 100 records lost then", 100.0 * lost as f64 / had.max(1) as f64);
        assert!(noticed > times / 4, "{what}: {noticed}");
    }
}

#[test]
fn an_older_one_or_none_shows_in_the_numbers() {
    let (earlier, now, records) = earlier_and_now();
    let tmp = tempfile::tempdir().unwrap();
    let mut empty = now.clone();
    empty.get_mut("sync.db").unwrap().clear();
    let mut gone = now.clone();
    gone.remove("sync.db");
    for (what, files) in [("an older one", &earlier), ("an empty one", &empty), ("none", &gone)] {
        put_files(tmp.path(), files);
        with_data_dir(tmp.path(), || {
            assert_eq!(goes_through(what, tmp.path(), &mut StdRng::seed_from_u64(0), records.clone(), Lacks::New), None, "{what}");
            // Made anew, its number is greater than any it had.
            for (key, row) in &records {
                let was = ledger::read(key).unwrap().map(|row| row.rev);
                assert!(ledger::write(key, was, row.rev, &row.record).unwrap() > row.rev || was == Some(row.rev));
            }
        });
    }
}

#[test]
fn without_its_journal_a_half_written_one_is_broken() {
    alone("damage::without_its_journal_a_half_written_one_is_broken", || {
        // The program was ended while it wrote: some pages are new, and what the others were is in the journal.
        let (files, records) = some_games();
        let there = numbers(&records);
        let spoil: [(&str, fn(&mut StdRng, &mut Vec<u8>)); 3] = [
            ("is gone", |_, journal| journal.clear()),
            ("is wrong somewhere", |rng, journal| {
                let at = rng.gen_range(0..journal.len() - 32);
                rng.fill(&mut journal[at..at + 32]);
            }),
            ("is cut off", |rng, journal| journal.truncate(rng.gen_range(1..journal.len()))),
        ];
        let left = ["game-0", "game-1", "game-2", "new"].map(|writes| (writes, faults::cut_off(&faults::writes("", &files, &there, writes))));
        let tmp = tempfile::tempdir().unwrap();
        let mut rng = StdRng::seed_from_u64(11);
        let mut any = false;
        for (what, spoil) in spoil {
            let (mut times, mut noticed, mut lost) = (0, 0, 0);
            for (writes, left) in &left {
                for (n, files) in left.iter().enumerate().step_by(every(1)) {
                    let mut files = files.clone();
                    let Some(journal) = files.get_mut("sync.db-journal").filter(|journal| journal.len() > 32) else { continue };
                    spoil(&mut rng, journal);
                    put_files(tmp.path(), &files);
                    let what = format!("the journal {what}, {writes} was ended before {n}");
                    with_data_dir(tmp.path(), || {
                        // The one that was being written may be there already, or as it was.
                        let mut records = records.clone();
                        let new = |found: &Option<Row>| found.as_ref().is_some_and(|row| number(writes, row) == there.get(*writes).map_or(1, |n| n + 1));
                        if let Ok(found) = ledger::read(writes) {
                            if new(&found) {
                                records.insert(writes.to_string(), found.unwrap());
                            }
                        }
                        let done = goes_through(&what, tmp.path(), &mut rng, records, Lacks::Some);
                        times += 1;
                        noticed += usize::from(done.is_some());
                        lost += done.unwrap_or(0);
                    });
                }
            }
            println!("the journal {what}: {times} times, noticed {noticed} times, {lost} records lost then");
            any |= noticed > 0;
        }
        assert!(any);
    });
}

/// Everything that can be asked for, in this folder.
pub fn all_say(dir: &Path, known: &BTreeMap<String, u64>) -> [Result<(), Trouble>; 5] {
    with_data_dir(dir, || {
        let write = ledger::write("game-1", known.get("game-1").copied(), 0, "new");
        [ledger::read("game-1").map(drop), ledger::read_all().map(drop), ledger::revs().map(drop), write.map(drop), ledger::mend(known).map(drop)]
    })
}

#[test]
fn what_only_cannot_be_read_is_not_mended() {
    let (files, records) = some_games();
    let known = revs(&records);
    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join("sync.db");
    put_files(tmp.path(), &files);
    // Not even whether it is there can be told.
    let fails = |what, path: &Path| match what != What::Lock && path.ends_with("sync.db") {
        true => Err(files::No::Fails.into()),
        false => Ok(()),
    };
    let said = moment::watch(fails, || all_say(tmp.path(), &known));
    assert!(said.iter().all(|said| matches!(said, Err(Trouble::Unreadable { file, .. }) if *file == db)), "{said:?}");
    is_as_before(tmp.path(), &files);

    // The disk doesn't answer. On Linux SQLite then says the same as about content that is broken, but for the first page.
    for (from, code, as_broken) in [
        (0, ffi::SQLITE_IOERR_READ, false),
        (4096, ffi::SQLITE_IOERR_READ, false),
        (0, ffi::SQLITE_IOERR_CORRUPTFS, false),
        (4096, ffi::SQLITE_IOERR_CORRUPTFS, true),
    ] {
        for (times, whole) in [(usize::MAX, false), (1, false), (usize::MAX, !as_broken)] {
            let what = Unreadable { from, code, times, whole };
            with_data_dir(tmp.path(), || {
                let read = files::unreadable(what, ledger::read_all);
                assert!(if as_broken { matches!(read, Err(Trouble::Broken(_))) } else { matches!(read, Err(Trouble::Unreadable { .. })) }, "{read:?}");
                // It may answer again by the time the whole file is read.
                let mended = files::unreadable(what, || ledger::mend(&known));
                assert!(matches!(mended, Err(Trouble::Unreadable { .. })) || times == 1 && mended == Ok(None), "{mended:?}");
                is_as_before(tmp.path(), &files);
                assert_eq!((ledger::mend(&known), ledger::read_all().as_ref()), (Ok(None), Ok(&records)));
            });
        }
    }

    // It may not be written.
    let may = std::fs::metadata(&db).unwrap().permissions();
    let mut may_not = may.clone();
    may_not.set_readonly(true);
    std::fs::set_permissions(&db, may_not).unwrap();
    // Some users may, all the same.
    if std::fs::OpenOptions::new().write(true).open(&db).is_err() {
        let said = all_say(tmp.path(), &known);
        assert!(matches!(&said, [Ok(()), Ok(()), Ok(()), Err(Trouble::Unreadable { .. }), Ok(())]), "{said:?}");
        is_as_before(tmp.path(), &files);
    }
    std::fs::set_permissions(&db, may).unwrap();

    // Something else has its name.
    std::fs::remove_file(&db).unwrap();
    std::fs::create_dir(&db).unwrap();
    let said = all_say(tmp.path(), &known);
    assert!(said.iter().all(|said| matches!(said, Err(Trouble::Unreadable { file, .. }) if *file == db)), "{said:?}");
}

#[test]
fn one_of_a_newer_version_stays_as_it_is() {
    // Away from the other tests: where files are watched, SQLite can't have the last kind of journal.
    alone("damage::one_of_a_newer_version_stays_as_it_is", || {
        let (files, records) = some_games();
        let known = revs(&records);
        let tmp = tempfile::tempdir().unwrap();
        let db = tmp.path().join("sync.db");
        let version = |of: i32| format!("PRAGMA user_version={}", of << 16 | of);
        let newer = [
            version(2),
            format!("ALTER TABLE game ADD COLUMN more TEXT; CREATE TABLE another(id INTEGER); {}", version(3)),
            format!("DROP TABLE game; {}", version(2)),
            // With a description that this version of SQLite doesn't understand.
            format!("PRAGMA writable_schema=ON; INSERT INTO sqlite_schema VALUES('table', 'x', 'x', 0, 'CREATE something new'); {}", version(2)),
            format!("PRAGMA journal_mode=WAL; {}", version(2)),
        ];
        for makes in newer {
            put_files(tmp.path(), &files);
            Connection::open(&db).unwrap().execute_batch(&makes).unwrap();
            let before = files_in(tmp.path());
            assert_eq!(before["sync.db"][18] == 2, makes.contains("WAL"));
            let said = all_say(tmp.path(), &known);
            assert!(said.iter().all(|said| *said == Err(Trouble::Newer)), "{makes}: {said:?}");
            is_as_before(tmp.path(), &before);
        }
        // Wrong bits aren't a newer version, and not one with nothing in it either.
        let nothing = "PRAGMA application_id=0; PRAGMA user_version=0";
        for (makes, left) in [
            (format!("PRAGMA user_version={}", 1 << 16 | 3), &records),
            (format!("PRAGMA user_version={}", 3 << 16 | 1), &records),
            ("PRAGMA user_version=0".into(), &records),
            ("PRAGMA application_id=0".into(), &records),
            (nothing.into(), &records),
            (format!("{nothing}; PRAGMA schema_version=0"), &records),
            (format!("{nothing}; DROP TABLE game; VACUUM"), &Records::new()),
        ] {
            put_files(tmp.path(), &files);
            Connection::open(&db).unwrap().execute_batch(&makes).unwrap();
            let said = all_say(tmp.path(), &known);
            assert!(said[..4].iter().all(|said| matches!(said, Err(Trouble::Broken(_)))) && said[4].is_ok(), "{makes}: {said:?}");
            assert_eq!(with_data_dir(tmp.path(), ledger::read_all).as_ref(), Ok(left), "{makes}");
        }
    });
}

#[test]
fn a_journal_of_another_kind_does_not_stay() {
    // Away from the other tests, as above.
    alone("damage::a_journal_of_another_kind_does_not_stay", || {
        // A tool can ask for it, and the file keeps that.
        let other = |dir: &Path, files: &Files| {
            put_files(dir, files);
            let db = Connection::open(dir.join("sync.db")).unwrap();
            assert_eq!(db.pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get::<_, String>(0)).unwrap(), "wal");
        };
        let as_usual = |files: Files| {
            assert_eq!(files["sync.db"][18..20], [1, 1]);
            assert!(!files.contains_key("sync.db-wal") && !files.contains_key("sync.db-shm"));
        };
        let tmp = tempfile::tempdir().unwrap();
        with_data_dir(tmp.path(), || {
            let (files, records) = some_games();
            other(tmp.path(), &files);
            assert_eq!((ledger::read_all().as_ref(), ledger::mend(&BTreeMap::new())), (Ok(&records), Ok(None)));
            play("game-1").unwrap();
            as_usual(files_in(tmp.path()));

            let (broken, known) = broken_one();
            other(tmp.path(), &broken);
            assert!(ledger::mend(&known).unwrap().is_some());
            as_usual(files_in(tmp.path()));
        });
    });
}

/// Changes something in the table, and the index doesn't get to know.
fn behind_the_index(db: &Path, sql: &str) {
    let run = |sql: &str| Connection::open(db).unwrap().execute_batch(sql).unwrap();
    run("PRAGMA writable_schema=ON;
         DELETE FROM sqlite_schema WHERE type='index';
         UPDATE sqlite_schema SET sql=replace(sql, 'NOT NULL UNIQUE', 'NOT NULL')");
    run(sql);
    run("PRAGMA writable_schema=ON;
         UPDATE sqlite_schema SET sql=replace(sql, 'key TEXT NOT NULL', 'key TEXT NOT NULL UNIQUE');
         INSERT INTO sqlite_schema VALUES('index', 'sqlite_autoindex_game_1', 'game', 3, NULL)");
}

/// The row of a game, to put it in anywhere.
pub fn puts(db: &Path, key: &str) -> String {
    let sql = "SELECT format('INSERT INTO game(key, rev, record, sum) VALUES(%Q, %d, %Q, %s)', key, rev, record, quote(sum)) FROM game WHERE key=?1";
    Connection::open(db).unwrap().query_row(sql, [key], |r| r.get(0)).unwrap()
}

#[test]
fn what_does_not_belong_together_is_broken() {
    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join("sync.db");
    put_files(tmp.path(), &some_games().0);
    let older = puts(&db, "game-1");
    // Their rows are the second one and the thirteenth.
    let records = with_data_dir(tmp.path(), || {
        play("game-1").unwrap();
        play("new").unwrap();
        ledger::read_all().unwrap()
    });
    let (files, known) = (files_in(tmp.path()), revs(&records));
    let (newer, new) = (puts(&db, "game-1"), puts(&db, "new"));
    let turned_round = format!("DELETE FROM game WHERE id=2; {older}; UPDATE game SET id=2 WHERE id=14; {newer}");
    // What is changed with the index and what without; which of these are told then: who reads it, all, or their numbers, and who writes it; what is lost.
    for (what, key, with, without, told, lost) in [
        ("nothing", "game-1", "", "", [false; 4], false),
        (
            "two have each other's place",
            "game-1",
            "",
            "UPDATE game SET id=99 WHERE id=2; UPDATE game SET id=2 WHERE id=3; UPDATE game SET id=3 WHERE id=99",
            [true, false, false, true],
            false,
        ),
        ("an older one is there too", "game-1", "", &older, [false, true, true, false], false),
        ("the index has the older one", "game-1", "", &turned_round, [false, true, true, false], false),
        ("it isn't there", "game-1", "", "DELETE FROM game WHERE id=2", [true; 4], true),
        ("the last one isn't there", "new", "", "DELETE FROM game WHERE id=13", [true; 4], true),
        ("the index lacks it", "new", "DELETE FROM game WHERE id=13", &new, [true; 4], false),
        ("its number is another one", "game-1", "UPDATE game SET rev=rev-1 WHERE id=2", "", [true, true, false, true], true),
        ("its record is another one", "game-1", "UPDATE game SET record=record||' ' WHERE id=2", "", [true, true, false, true], true),
        ("its checksum is another one", "game-1", "UPDATE game SET sum=zeroblob(16) WHERE id=2", "", [true, true, false, true], true),
    ] {
        put_files(tmp.path(), &files);
        Connection::open(&db).unwrap().execute_batch(with).unwrap();
        behind_the_index(&db, without);
        with_data_dir(tmp.path(), || {
            let (one, all, numbers) = (ledger::read(key), ledger::read_all(), ledger::revs());
            let wrote = ledger::write(key, Some(known[key]), 0, "another");
            let said = [one.clone().map(drop), all.clone().map(drop), numbers.map(drop), wrote.clone().map(drop)];
            assert_eq!(said.each_ref().map(|said| matches!(said, Err(Trouble::Broken(_)))), told, "{what}: {said:?}");
            // An older one shows in its number.
            assert!(
                one.is_err() || one.as_ref().is_ok_and(|one| one.as_ref().is_some_and(|row| *row == records[key] || row.rev < known[key])),
                "{what}: {one:?}"
            );
            assert!(all.is_err() || all.as_ref() == Ok(&records), "{what}: {all:?}");

            let mended = ledger::mend(&known).unwrap();
            assert_eq!(mended.map(|mended| mended.lost), told.contains(&true).then(|| Vec::from_iter(lost.then(|| key.to_string()))), "{what}");
            let mut left = records.clone();
            match wrote {
                Ok(rev) => drop(left.insert(key.into(), Row { rev, record: "another".into() })),
                Err(_) if lost => drop(left.remove(key)),
                Err(_) => {}
            }
            assert_eq!((ledger::read_all(), ledger::mend(&known)), (Ok(left), Ok(None)), "{what}");
        });
    }
}

#[test]
fn what_can_still_be_read_is_kept() {
    // A few on each page.
    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join("sync.db");
    let records = with_data_dir(tmp.path(), || {
        (0..40).for_each(|n| {
            ledger::write(&key(n), None, 0, &"x".repeat(700)).unwrap();
        });
        ledger::read_all().unwrap()
    });
    let files = files_in(tmp.path());
    let pages = files["sync.db"].len() / 4096;
    let (on, index) = {
        let db = Connection::open(&db).unwrap();
        let list = |sql: &str| -> Vec<(usize, String)> {
            let mut found = db.prepare(sql).unwrap();
            let rows = found.query_map([], |r| Ok((r.get::<_, i64>(0)? as usize, r.get(1)?))).unwrap();
            rows.map(Result::unwrap).collect()
        };
        let mut keys = list("SELECT id, key FROM game NOT INDEXED ORDER BY id").into_iter().map(|(_, key)| key);
        let on = list("SELECT pageno, CAST(ncell AS TEXT) FROM dbstat WHERE name='game' AND pagetype='leaf' ORDER BY path");
        let on: Vec<(usize, Vec<String>)> = on.into_iter().map(|(page, n)| (page, keys.by_ref().take(n.parse().unwrap()).collect())).collect();
        assert!(keys.next().is_none() && on.len() > 7, "{on:?}");
        (on, list("SELECT pageno, '' FROM dbstat WHERE name='sqlite_autoindex_game_1'").into_iter().map(|(page, _)| page))
    };
    for (what, empty, left) in [
        // The others are found from the first one on, and from the last one back.
        ("a page and the index are empty", Vec::from_iter(index.chain([on[2].0])), pages),
        // Those in between are only found by the index.
        ("two pages are empty", vec![on[2].0, on[5].0], pages),
        ("the end is cut off", vec![], pages - 3),
    ] {
        put_files(tmp.path(), &files);
        let mut bytes = files["sync.db"].clone();
        empty.iter().for_each(|page| bytes[(page - 1) * 4096..page * 4096].fill(0));
        bytes.truncate(left * 4096);
        std::fs::write(&db, bytes).unwrap();
        let good: Vec<&String> = on.iter().filter(|(page, _)| !empty.contains(page) && *page <= left).flat_map(|(_, keys)| keys).collect();
        // The old files don't know one of them.
        let mut known = revs(&records);
        known.remove(*good.last().unwrap());
        with_data_dir(tmp.path(), || {
            let mended = ledger::mend(&known).unwrap().unwrap();
            let kept = Records::from_iter(good.iter().map(|key| (key.to_string(), records[*key].clone())));
            assert_eq!(ledger::read_all(), Ok(kept), "{what}");
            println!("{what}: {} records of {}", good.len(), records.len());
            assert_eq!(mended.lost.len() + good.len(), records.len(), "{what}");
        });
    }
}

#[test]
fn one_that_is_broken_still_is_not_mended() {
    let (files, known) = broken_one();
    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join("sync.db");
    put_files(tmp.path(), &files);
    // The disk says that it has written, and hasn't.
    let was = files["sync.db"].clone();
    let hasnt = move |what, path: &Path| match what == What::Read && path == db {
        true => std::fs::write(path, &was),
        false => Ok(()),
    };
    let said = with_data_dir(tmp.path(), || moment::watch(hasnt, || ledger::mend(&known)));
    assert!(matches!(said, Err(Trouble::Broken(_))), "{said:?}");
}
