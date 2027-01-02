//! The file is damaged from outside: by a disk or a memory that has gone bad,
//! or a copy that stopped halfway.
//!
//! What is read is as it was last written then, or one is told that it is
//! broken. And what only can't be read isn't made anew.

use super::*;
use files::Unreadable;
use ludonimbus_core::moment::{self, What};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use rusqlite::ffi;
use std::ops::Range;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// What becomes of the database. The others: as it was thirty writes earlier,
/// and before the last one.
type Damage = fn(&mut StdRng, &mut Vec<u8>, [&[u8]; 2]);

fn page(rng: &mut StdRng, db: &[u8]) -> Range<usize> {
    let from = rng.gen_range(0..db.len() / 4096) * 4096;
    from..from + 4096
}

const BROKEN: [(&str, Damage); 14] = [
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
    // The disk said that it had written and hadn't. All that is in the page is whole.
    ("a page is as it was earlier", |rng, db, [earlier, _]| goes_back(rng, db, earlier)),
    ("a page of the last write isn't there", |rng, db, [_, before]| goes_back(rng, db, before)),
];

fn goes_back(rng: &mut StdRng, db: &mut [u8], earlier: &[u8]) {
    let written = written(earlier, db);
    let page = written[rng.gen_range(0..written.len())].clone();
    db[page.clone()].copy_from_slice(&earlier[page]);
}

/// The pages that aren't as they were earlier.
fn written(earlier: &[u8], now: &[u8]) -> Vec<Range<usize>> {
    let pages = (0..earlier.len().min(now.len())).step_by(4096).map(|from| from..from + 4096);
    pages.filter(|page| earlier[page.clone()] != now[page.clone()]).collect()
}

/// Reads and writes in this damaged database, makes it anew when it is broken,
/// and says whether it was. What is read must be as it is `now`.
fn goes_through(what: &str, dir: &Path, rng: &mut StdRng, mut now: Book) -> bool {
    let mut told = false;
    let mut reads = |now: &Book| {
        match ledger::book() {
            Ok(Some(all)) => assert!(all == *now, "{what}: there is {all:?}"),
            said => {
                assert!(matches!(said, Err(Trouble::Broken(_))), "{what}: {said:?}");
                told = true;
            }
        }
        for key in now.games.keys().map(String::as_str).chain(["none"]) {
            match ledger::one(key) {
                Ok(Some((last, found))) => assert!(last == now.last && found.as_ref() == now.games.get(key), "{what}: {key} is {found:?} in {last}"),
                said => {
                    assert!(matches!(said, Err(Trouble::Broken(_))), "{what}, {key}: {said:?}");
                    told = true;
                }
            }
        }
    };
    reads(&now);

    // Somebody writes before anybody has noticed.
    if rng.gen_bool(0.5) {
        let damaged = std::fs::read(dir.join("sync.db")).unwrap();
        let (key, text) = now.games.iter().nth(rng.gen_range(0..now.games.len())).map(|(key, text)| (key.clone(), text)).unwrap();
        let text = record(&key, number(&key, text) + 1);
        match ledger::change(now.last, "another", &BTreeMap::from([(key.clone(), Some(text.clone()))])) {
            Ok(last) => {
                (now.last, now.device) = (last, "another".into());
                now.games.insert(key, text);
                reads(&now);
            }
            Err(e) => {
                assert!(matches!(e, Trouble::Broken(_)) && files_in(dir)["sync.db"] == damaged, "{what}: {e:?}");
                told = true;
            }
        }
    }

    let damaged = std::fs::read(dir.join("sync.db")).unwrap();
    let anew = |now: &Book| ledger::start_over(now.last, &now.device, &now.games).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    let Some(last) = anew(&now) else {
        assert!(!told, "{what}: somebody was told that it is broken, and nobody makes it anew");
        return false;
    };
    assert!(last > now.last && std::fs::read(dir.join("sync.db.broken")).unwrap() == damaged, "{what}");
    now.last = last;
    assert_eq!((ledger::book(), anew(&now)), (Ok(Some(now)), None), "{what}");
    true
}

/// Some games as they were thirty writes earlier, before the last one, and as
/// they are now. `more`: what comes after their names. When it is long, the
/// index takes up many pages, as with hundreds of games.
fn earlier_and_now(games: usize, more: &str) -> [(Files, Book); 3] {
    let tmp = tempfile::tempdir().unwrap();
    with_data_dir(tmp.path(), || {
        let is = || (files_in(tmp.path()), ledger::book().unwrap().unwrap());
        (0..2 * games).for_each(|n| drop(play(&format!("{}{more}", key(n * 7 % games))).unwrap()));
        let earlier = is();
        let writes = |n: usize| drop(play(&format!("{}{more}", key(n * 7 % (games + 2)))).unwrap());
        (0..29).for_each(writes);
        let before = is();
        writes(29);
        [earlier, before, is()]
    })
}

#[test]
fn a_record_is_right_or_one_is_told() {
    let both = [earlier_and_now(12, ""), earlier_and_now(40, &" and more".repeat(70))];
    for (what, damage) in BROKEN {
        let times = times(20 / every(1));
        let (next, noticed) = (AtomicUsize::new(0), AtomicUsize::new(0));
        std::thread::scope(|threads| {
            for _ in 0..4 {
                threads.spawn(|| {
                    let tmp = tempfile::tempdir().unwrap();
                    while let Some(n) = Some(next.fetch_add(1, Relaxed)).filter(|n| *n < times) {
                        let mut rng = StdRng::seed_from_u64(n as u64);
                        let [(earlier, _), (before, _), (files, now)] = &both[n % 2];
                        let mut files = files.clone();
                        damage(&mut rng, files.get_mut("sync.db").unwrap(), [&earlier["sync.db"], &before["sync.db"]]);
                        put_files(tmp.path(), &files);
                        let broken = with_data_dir(tmp.path(), || goes_through(&format!("{what}, {n}"), tmp.path(), &mut rng, now.clone()));
                        noticed.fetch_add(usize::from(broken), Relaxed);
                    }
                });
            }
        });
        let noticed = noticed.into_inner();
        println!("{what}: {times} times, noticed {noticed} times");
        assert!(noticed > times / 4, "{what}: {noticed}");
    }
}

/// The next write is to another game, and nobody has looked before. It mustn't
/// make what is old look right.
#[test]
fn a_write_does_not_hide_that_a_page_went_back() {
    let (mut times, mut noticed) = (0, 0);
    for [_, (before, then), (files, now)] in [earlier_and_now(12, ""), earlier_and_now(40, &" and more".repeat(70))] {
        let tmp = tempfile::tempdir().unwrap();
        let others = || now.games.iter().filter(|(key, text)| then.games.get(*key) == Some(*text)).map(|(key, _)| key);
        assert_eq!(others().count(), now.games.len() - 1);
        // (The row of the last one isn't in the same page as the device's own. Else all would be as before, as below.)
        for page in written(&before["sync.db"], &files["sync.db"]) {
            let mut files = files.clone();
            files.get_mut("sync.db").unwrap()[page.clone()].copy_from_slice(&before["sync.db"][page.clone()]);
            for key in others().step_by(every(1)) {
                put_files(tmp.path(), &files);
                let text = record(key, number(key, &now.games[key]) + 1);
                with_data_dir(tmp.path(), || match ledger::change(now.last, "another", &BTreeMap::from([(key.clone(), Some(text.clone()))])) {
                    Ok(last) => {
                        let mut now = Book { last, device: "another".into(), games: now.games.clone() };
                        now.games.insert(key.clone(), text);
                        assert_eq!(ledger::book(), Ok(Some(now)), "{page:?}, {key}");
                    }
                    Err(e) => {
                        assert!(matches!(e, Trouble::Broken(_)), "{page:?}, {key}: {e:?}");
                        is_as_before(tmp.path(), &files);
                        noticed += 1;
                    }
                });
                times += 1;
            }
        }
        // When all of it went back it is right as it is, but for the number.
        put_files(tmp.path(), &before);
        assert!(with_data_dir(tmp.path(), ledger::book) == Ok(Some(then.clone())) && then.last < now.last);
    }
    println!("a page went back, then another game was written: {times} times, noticed {noticed} times");
    assert!(noticed > times / 4);
}

/// Everything that can be asked for, in this folder.
fn all_say(dir: &Path, with: &Book) -> [Result<(), Trouble>; 4] {
    with_data_dir(dir, || {
        let changed = ledger::change(0, "new", &BTreeMap::from([("game-1".into(), Some("new".into()))]));
        [ledger::book().map(drop), ledger::one("game-1").map(drop), changed.map(drop), starts_over(with).map(drop)]
    })
}

#[test]
fn what_only_cannot_be_read_is_not_mended() {
    let (files, book) = some_games();
    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join("sync.db");
    put_files(tmp.path(), &files);
    // Not even whether it is there can be told.
    let fails = |what, path: &Path| match what != What::Lock && path.ends_with("sync.db") {
        true => Err(files::No::Fails.into()),
        false => Ok(()),
    };
    let said = moment::watch(fails, || all_say(tmp.path(), &book));
    assert!(said.iter().all(|said| matches!(said, Err(Trouble::Unreadable { file, .. }) if *file == db)), "{said:?}");
    is_as_before(tmp.path(), &files);

    // The disk doesn't answer. On Linux SQLite then says the same as about content that is broken, but for the first page.
    let anew = || ledger::start_over(book.last, &book.device, &book.games);
    for (from, code, as_broken) in [
        (0, ffi::SQLITE_IOERR_READ, false),
        (4096, ffi::SQLITE_IOERR_READ, false),
        (0, ffi::SQLITE_IOERR_CORRUPTFS, false),
        (4096, ffi::SQLITE_IOERR_CORRUPTFS, true),
    ] {
        for (times, whole) in [(usize::MAX, false), (1, false), (usize::MAX, !as_broken)] {
            let what = Unreadable { from, code, times, whole };
            with_data_dir(tmp.path(), || {
                let read = files::unreadable(what, ledger::book);
                assert!(if as_broken { matches!(read, Err(Trouble::Broken(_))) } else { matches!(read, Err(Trouble::Unreadable { .. })) }, "{read:?}");
                // It may answer again by the time the whole file is read.
                let said = files::unreadable(what, anew);
                assert!(matches!(said, Err(Trouble::Unreadable { .. })) || times == 1 && said == Ok(None), "{said:?}");
                is_as_before(tmp.path(), &files);
                assert_eq!((anew(), ledger::book().as_ref()), (Ok(None), Ok(&Some(book.clone()))));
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
        let said = all_say(tmp.path(), &book);
        assert!(matches!(&said, [Ok(()), Ok(()), Err(Trouble::Unreadable { .. }), Ok(())]), "{said:?}");
        is_as_before(tmp.path(), &files);
    }
    std::fs::set_permissions(&db, may).unwrap();

    // Something else has its name.
    std::fs::remove_file(&db).unwrap();
    std::fs::create_dir(&db).unwrap();
    let said = all_say(tmp.path(), &book);
    assert!(said.iter().all(|said| matches!(said, Err(Trouble::Unreadable { file, .. }) if *file == db)), "{said:?}");
}
