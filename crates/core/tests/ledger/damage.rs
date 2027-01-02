//! The file is damaged from outside: by a disk or a memory that has gone bad,
//! or a copy that stopped halfway.
//!
//! What is read is as it was last written then, or one is told that it is
//! broken. And what only can't be read isn't made anew.

use super::*;
use files::Unreadable;
use kept::Kept;
use ludonimbus_core::moment::{self, What};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use rusqlite::ffi;
use std::ops::Range;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;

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
        let written = written(earlier, db);
        lose(db, earlier, &written[rng.gen_range(0..written.len())]);
    }),
];

/// The pages that aren't as they were earlier.
fn written(earlier: &[u8], now: &[u8]) -> Vec<Range<usize>> {
    (0..now.len()).step_by(4096).map(|from| from..from + 4096).filter(|page| earlier.get(page.clone()) != Some(&now[page.clone()])).collect()
}

/// The disk said that it had written this page, and hadn't. All that is in it
/// is whole.
fn lose(db: &mut [u8], earlier: &[u8], page: &Range<usize>) {
    match earlier.get(page.clone()) {
        Some(was) => db[page.clone()].copy_from_slice(was),
        None => db[page.clone()].fill(0),
    }
}

/// For each of these numbers, several at a time: `f` has a folder to itself.
fn at_once(numbers: impl Iterator<Item = usize> + Send, f: impl Fn(usize, &Path) + Sync) {
    let numbers = Mutex::new(numbers);
    let next = || numbers.lock().unwrap().next();
    std::thread::scope(|threads| {
        for _ in 0..4 {
            threads.spawn(|| {
                let tmp = tempfile::tempdir().unwrap();
                while let Some(n) = next() {
                    with_data_dir(tmp.path(), || f(n, tmp.path()));
                }
            });
        }
    });
}

/// Writes this record, and puts it into `now` as well.
fn writes(now: &mut Book, key: &str, text: String) -> Result<(), Trouble> {
    now.last = ledger::change(now.last, "another", &BTreeMap::from([(key.to_string(), Some(text.clone()))]))?;
    now.device = "another".into();
    now.games.insert(key.into(), text);
    Ok(())
}

/// Asks for all of it, and for every `step`-th game alone. It is as it is `now`,
/// or one is told that it is broken: whether one is.
fn is_broken(what: &str, now: &Book, step: usize) -> bool {
    let all = ledger::book().map(|all| assert!(all.as_ref() == Some(now), "{what}: there is {all:?}"));
    let one = |key: &str| {
        let said = ledger::one(key)?;
        assert!(said == Some((now.last, now.games.get(key).cloned())), "{what}: {key} is {said:?}");
        Ok(())
    };
    let ones = now.games.keys().map(String::as_str).step_by(step).chain(["none"]).map(one);
    let told: Vec<Trouble> = ones.chain([all]).filter_map(Result::err).collect();
    assert!(told.iter().all(|said| matches!(said, Trouble::Broken(_))), "{what}: {told:?}");
    !told.is_empty()
}

/// Reads and writes in this damaged database, makes it anew when anybody says
/// that it is broken, writes again, and says whether it was. What is read must
/// be as it is `now`.
fn goes_through(what: &str, dir: &Path, rng: &mut StdRng, mut now: Book) -> bool {
    let mut told = is_broken(what, &now, 1);
    let (key, text) = now.games.iter().nth(rng.gen_range(0..now.games.len())).unwrap();
    let (key, n) = (key.clone(), number(key, text));
    // Somebody writes before anybody has noticed.
    if rng.gen_bool(0.5) {
        let damaged = std::fs::read(dir.join("sync.db")).unwrap();
        match writes(&mut now, &key, record(&key, n + 1)) {
            Ok(()) => told |= is_broken(what, &now, 1),
            Err(e) => {
                assert!(matches!(e, Trouble::Broken(_)) && files_in(dir)["sync.db"] == damaged, "{what}: {e:?}");
                told = true;
            }
        }
    }

    let damaged = std::fs::read(dir.join("sync.db")).unwrap();
    let anew = |now: &Book| ledger::start_over(now.last, &now.device, &now.games).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    let made = anew(&now);
    assert!(made.is_some() || !told, "{what}: somebody was told that it is broken, and nobody makes it anew");
    if let Some(last) = made {
        assert!(last > now.last && std::fs::read(dir.join("sync.db.broken")).unwrap() == damaged, "{what}");
        now.last = last;
        assert_eq!((ledger::book().as_ref(), anew(&now)), (Ok(&Some(now.clone())), None), "{what}");
    }
    writes(&mut now, &key, record(&key, n + 2)).unwrap_or_else(|e| panic!("{what}: nobody can write any more: {e:?}"));
    assert!(!is_broken(what, &now, 1), "{what}");
    made.is_some()
}

/// Some games as they were earlier, and as they are now. `more`: what comes
/// after their names. When it is long, the index takes up many pages, as with
/// hundreds of games.
fn earlier_and_now(games: usize, more: &str) -> [(Files, Book); 2] {
    let tmp = tempfile::tempdir().unwrap();
    with_data_dir(tmp.path(), || {
        let is = || (files_in(tmp.path()), ledger::book().unwrap().unwrap());
        (0..2 * games).for_each(|n| drop(play(&format!("{}{more}", key(n * 7 % games))).unwrap()));
        let earlier = is();
        (0..30).for_each(|n| drop(play(&format!("{}{more}", key(n * 7 % (games + 2)))).unwrap()));
        [earlier, is()]
    })
}

#[test]
fn a_record_is_right_or_one_is_told() {
    let both = [earlier_and_now(12, ""), earlier_and_now(40, &" and more".repeat(70))];
    let breaks = |what: &str, damage: Damage, n: usize, dir: &Path| {
        let mut rng = StdRng::seed_from_u64(n as u64);
        let [(earlier, _), (files, now)] = &both[n % 2];
        let mut files = files.clone();
        damage(&mut rng, files.get_mut("sync.db").unwrap(), &earlier["sync.db"]);
        put_files(dir, &files);
        goes_through(&format!("{what}, {n}"), dir, &mut rng, now.clone())
    };
    for (what, damage) in BROKEN {
        let (times, noticed) = (times(20 / every(1)), AtomicUsize::new(0));
        at_once(0..times, |n, dir| {
            noticed.fetch_add(usize::from(breaks(what, damage, n, dir)), Relaxed);
        });
        let noticed = noticed.into_inner();
        println!("{what}: {times} times, noticed {noticed} times");
        assert!(noticed > times / 4, "{what}: {noticed}");
    }
}

/// Every bit of the file's header, and one in each byte of what the first page
/// says about the tables. Some of it only matters to those who write.
#[test]
fn any_bit_of_the_first_page_is_wrong() {
    let [_, (files, now)] = earlier_and_now(12, "");
    let said = (100..4096).filter(|at| files["sync.db"][*at] != 0).map(|at| at * 8 + at % 8);
    at_once((0..800).chain(said).step_by(every(1)), |n, dir| {
        let mut files = files.clone();
        files.get_mut("sync.db").unwrap()[n / 8] ^= 1 << (n % 8);
        put_files(dir, &files);
        goes_through(&format!("byte {}, bit {}", n / 8, n % 8), dir, &mut StdRng::seed_from_u64(n as u64), now.clone());
    });
}

/// Whichever it is, one is told, or it is as it was last written. Also when
/// somebody writes another game before anybody has looked: that mustn't make
/// what is old look right.
#[test]
fn one_page_of_the_last_write_is_lost() {
    let (mut lost, mut noticed) = (0, 0);
    // A few games have one page among them, and of many the first few.
    for (games, long, more) in [(1, 700, ""), (5, 700, ""), (30, 700, ""), (8, 6000, " and a long name".repeat(40).as_str())] {
        let (tmp, image) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let key = |n: usize| format!("{}{more}", key(n));
        let text = |n: usize| format!("{n} {}", "x".repeat(long));
        let write = |n: usize, changed: Vec<(String, Option<String>)>| {
            with_data_dir(tmp.path(), || ledger::change(0, &format!("device {n}"), &changed.into_iter().collect()).unwrap());
            (files_in(tmp.path()), with_data_dir(tmp.path(), ledger::book).unwrap().unwrap())
        };
        let (mut before, _) = write(0, (0..games).map(|n| (key(n), Some(text(n)))).collect());
        // Each of them once, a new one, one less, and only what the device says of itself.
        for n in 0..games + 3 {
            let changed = match n.checked_sub(games) {
                None | Some(0) => vec![(key(n), Some(text(n + 1)))],
                Some(1) => vec![(key(n / 2), None)],
                _ => Vec::new(),
            };
            let (files, now) = write(n, changed);
            for page in written(&before["sync.db"], &files["sync.db"]) {
                let what = format!("{games} games, write {n}, {page:?}");
                let mut files = files.clone();
                lose(files.get_mut("sync.db").unwrap(), &before["sync.db"], &page);
                put_files(image.path(), &files);
                with_data_dir(image.path(), || {
                    let told = is_broken(&what, &now, 1 + games / 3);
                    let mut then = now.clone();
                    match writes(&mut then, &key((n + 1) % games), text(n + 2)) {
                        Ok(()) => assert!(is_broken(&what, &then, 1 + games / 3) || !told, "{what}"),
                        Err(e) => {
                            assert!(matches!(e, Trouble::Broken(_)), "{what}: {e:?}");
                            is_as_before(image.path(), &files);
                        }
                    }
                    (lost, noticed) = (lost + 1, noticed + usize::from(told));
                });
            }
            before = files;
        }

        // All of it goes back, and `state.json` with it: nothing here tells.
        let dir = tmp.path();
        let is = || (std::fs::read(dir.join("state.json")).ok(), with_data_dir(dir, ledger::book));
        let (was, kept) = (is(), Kept::of(dir));
        write(0, Vec::new());
        std::fs::write(dir.join("state.json"), "{}").unwrap();
        assert!(is() != was);
        kept.put_back();
        assert!(is() == was);
    }
    println!("a page of the last write was lost: {lost} times, noticed {noticed} times");
    assert!(noticed > lost / 2);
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
    let is_there = |dir: &Path| with_data_dir(dir, ledger::is_there).map(drop);
    let (said, there) = moment::watch(fails, || (all_say(tmp.path(), &book), is_there(tmp.path())));
    assert!(said.iter().chain([&there]).all(|said| matches!(said, Err(Trouble::Unreadable { file, .. }) if *file == db)), "{said:?}, {there:?}");
    // Nor when the folder isn't one, or is away.
    assert!(matches!(is_there(&db), Err(Trouble::Unreadable { .. })));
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
