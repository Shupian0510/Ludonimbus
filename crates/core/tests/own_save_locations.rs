//! A game in Ludusavi's database whose save locations the user wrote
//! (issue 253): their own locations replace Ludusavi's, as they replace a
//! rule's, unless they keep the `{ludusavi}` line, and what the game leaves
//! out is left out of Ludusavi's files too. A scan and a restore go by the
//! same locations. A configuration an older version wrote keeps both for
//! such a game.
//!
//! Everything is in a temporary folder: the data directory, the game's
//! roots and a stand-in for Ludusavi that reports one file where its
//! database says the saves are.

use ludonimbus_core::config::{self, GameEntry};
use ludonimbus_core::games;
use ludonimbus_core::snapshot::{self, FileEntry, Scanned};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

/// The tests change the process's environment: one at a time.
static ENV: Mutex<()> = Mutex::new(());

const TITLE: &str = "Fake Game";

struct Setup {
    _tmp: tempfile::TempDir,
    base: PathBuf,
    /// Where every root of the game is: nothing lands elsewhere.
    roots: PathBuf,
    install: PathBuf,
    _guard: std::sync::MutexGuard<'static, ()>,
}

impl Setup {
    fn new() -> Setup {
        let guard = ENV.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().to_path_buf();
        std::env::set_var("LUDONIMBUS_HOME", base.join("data"));
        fs::create_dir_all(base.join("data")).unwrap();
        let roots = base.join("roots");
        let install = base.join("game");
        fs::create_dir_all(&install).unwrap();
        fs::write(install.join("game.exe"), b"exe").unwrap();
        let s = Setup { _tmp: tmp, base, roots, install, _guard: guard };
        // Where Ludusavi's database says the saves are: an old settings file.
        s.file("home/OldPlace/settings.ini", "old");
        s.ludusavi_finds(&[s.roots.join("home").join("OldPlace").join("settings.ini")]);
        // Where the game really keeps them.
        s.file("documents/Real/save1.sav", "progress");
        s
    }

    /// A stand-in for Ludusavi that reports `files` for any title.
    fn ludusavi_finds(&self, files: &[PathBuf]) {
        let listed: Vec<String> = files.iter().map(|f| format!("\"{}\":{{}}", f.display().to_string().replace('\\', "/"))).collect();
        let json = format!("{{\"games\":{{\"{TITLE}\":{{\"files\":{{{}}}}}}}}}", listed.join(","));
        #[cfg(windows)]
        let program = {
            let p = self.base.join("ludusavi.cmd");
            fs::write(&p, format!("@echo {json}\r\n")).unwrap();
            p
        };
        #[cfg(unix)]
        let program = {
            use std::os::unix::fs::PermissionsExt;
            let p = self.base.join("ludusavi");
            fs::write(&p, format!("#!/bin/sh\ncat <<'EOF'\n{json}\nEOF\n")).unwrap();
            fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
            p
        };
        std::env::set_var("LUDONIMBUS_LUDUSAVI", program);
    }

    /// `content` at `root/path` below [`Setup::roots`].
    fn file(&self, logical: &str, content: &str) -> PathBuf {
        let p = logical.split('/').fold(self.roots.clone(), |p, c| p.join(c));
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, content).unwrap();
        p
    }

    fn game(&self, saves: &[&str], exclude: &[&str]) -> GameEntry {
        let roots: BTreeMap<String, String> = ["home", "appdata", "localappdata", "documents", "xdgconfig", "xdgdata", "drive-c", "abs"]
            .iter()
            .map(|r| (r.to_string(), self.roots.join(r).display().to_string()))
            .collect();
        GameEntry {
            key: "fake".into(),
            name: TITLE.into(),
            exe: Some(self.install.join("game.exe")),
            ludusavi_title: Some(TITLE.into()),
            saves: strings(saves),
            exclude: strings(exclude),
            roots,
            auto_sync: true,
            ..Default::default()
        }
    }
}

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

/// The files a scan of `game` finds, `root/path`, sorted.
fn scanned(game: &GameEntry) -> Vec<String> {
    let (files, _) = snapshot::scan_own(game).unwrap();
    let mut out: Vec<String> = files.into_iter().map(|f| f.logical).collect();
    out.sort();
    out
}

fn entry(path: &str, content: &str) -> FileEntry {
    FileEntry { path: path.into(), size: content.len() as u64, hash: blake3::hash(content.as_bytes()).to_hex().to_string(), mtime: 0 }
}

#[test]
fn own_save_locations_replace_ludusavis() {
    let s = Setup::new();
    // None of its own: what Ludusavi finds.
    assert_eq!(scanned(&s.game(&[], &[])), ["home/OldPlace/settings.ini"]);
    // The folder the user chose: only that (the issue: before, only what Ludusavi found).
    assert_eq!(scanned(&s.game(&["{documents}/Real/**"], &[])), ["documents/Real/save1.sav"]);
    // With Ludusavi's line: both.
    assert_eq!(scanned(&s.game(&["{ludusavi}", "{documents}/Real/**"], &[])), ["documents/Real/save1.sav", "home/OldPlace/settings.ini"]);
}

#[test]
fn what_the_game_leaves_out_is_left_out_of_ludusavis_files() {
    let s = Setup::new();
    s.file("home/OldPlace/cache/shader.bin", "cache");
    s.ludusavi_finds(&[s.roots.join("home/OldPlace/settings.ini"), s.roots.join("home/OldPlace/cache/shader.bin")]);
    assert_eq!(scanned(&s.game(&[], &[])), ["home/OldPlace/cache/shader.bin", "home/OldPlace/settings.ini"]);
    assert_eq!(scanned(&s.game(&[], &["{home}/OldPlace/cache"])), ["home/OldPlace/settings.ini"]);
    assert_eq!(
        scanned(&s.game(&["{ludusavi}", "{documents}/Real/**"], &["{HOME}/oldplace/*.ini", "{documents}/Real/save1.sav"])),
        ["home/OldPlace/cache/shader.bin"]
    );
}

#[test]
fn a_version_says_what_ludusavi_looks_for() {
    let s = Setup::new();
    let looked_for = |game: &GameEntry| {
        let Scanned { saves, exclude } = snapshot::scanned(game, &snapshot::local_state(game).unwrap());
        (saves, exclude)
    };
    // Its database doesn't say where: the folder of the file it found.
    let mut game = s.game(&[], &["{home}/OldPlace/cache"]);
    assert_eq!(looked_for(&game), (strings(&["home/OldPlace"]), strings(&["home/OldPlace/cache"])));
    // It does: what it names, and no more of the folder.
    game.ludusavi_saves = strings(&["{home}/OldPlace/*.ini", "{appdata}/Fake/**"]);
    assert_eq!(looked_for(&game).0, ["appdata/Fake", "home/OldPlace/*.ini"]);
    // With the user's own beside them, and without.
    game.saves = strings(&["{ludusavi}", "{documents}/Real/**"]);
    assert_eq!(looked_for(&game).0, ["appdata/Fake", "documents/Real", "home/OldPlace/*.ini"]);
    game.saves = strings(&["{documents}/Real/**"]);
    assert_eq!(looked_for(&game).0, ["documents/Real"]);
}

#[test]
fn a_restore_writes_where_a_scan_looks() {
    let s = Setup::new();
    let game = s.game(&["{documents}/Real/**"], &[]);
    let from = s.base.join("version");
    let files: Vec<FileEntry> = [("documents/Real/save2.sav", "later"), ("home/OldPlace/settings.ini", "from another PC")]
        .iter()
        .map(|(path, content)| {
            let p = path.split('/').fold(from.clone(), |p, c| p.join(c));
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, content).unwrap();
            entry(path, content)
        })
        .collect();
    snapshot::apply_dir(&from, &files, &Default::default(), &game).unwrap();
    assert_eq!(fs::read_to_string(s.roots.join("documents/Real/save2.sav")).unwrap(), "later");
    // Ludusavi's location is no longer the game's: left as it is.
    assert_eq!(fs::read_to_string(s.roots.join("home/OldPlace/settings.ini")).unwrap(), "old");
    let out = snapshot::outside_saves(&game, files.iter().map(|f| f.path.as_str())).unwrap();
    assert_eq!(out, ["home/OldPlace/settings.ini"]);
}

/// `config.json` as an older version would have written it: `games`, version 2.
fn older_config(s: &Setup, games: Vec<GameEntry>) -> PathBuf {
    config::update(|c| {
        c.games = games;
        Ok(())
    })
    .unwrap();
    let file = s.base.join("data").join("config.json");
    let mut v: serde_json::Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    v["version"] = 2.into();
    fs::write(&file, serde_json::to_string_pretty(&v).unwrap()).unwrap();
    file
}

#[test]
fn an_older_configuration_keeps_ludusavis_locations_beside_the_users() {
    let s = Setup::new();
    let with_own = s.game(&["{documents}/Real/**"], &[]);
    let file = older_config(
        &s,
        vec![
            with_own.clone(),
            GameEntry { key: "only-ludusavi".into(), ..s.game(&[], &[]) },
            GameEntry { key: "custom".into(), ludusavi_title: None, ..with_own.clone() },
            GameEntry { key: "both".into(), ..s.game(&["{documents}/Real/**", "{ludusavi}"], &[]) },
        ],
    );
    let before = fs::read_to_string(&file).unwrap();

    let cfg = config::load().unwrap();
    let saves = |key: &str| cfg.game(key).unwrap().saves.clone();
    assert_eq!(saves("fake"), ["{ludusavi}", "{documents}/Real/**"]);
    assert!(saves("only-ludusavi").is_empty());
    assert_eq!(saves("custom"), ["{documents}/Real/**"]);
    assert_eq!(saves("both"), ["{documents}/Real/**", "{ludusavi}"]);
    assert_eq!(fs::read_to_string(&file).unwrap(), before, "reading it changes nothing");
    // So the game syncs what it did, and the user's folder as well.
    assert_eq!(scanned(cfg.game("fake").unwrap()), ["documents/Real/save1.sav", "home/OldPlace/settings.ini"]);

    // Written by this version: once.
    games::update_game("only-ludusavi", |_| Ok(())).unwrap();
    let now: serde_json::Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(now["version"], config::VERSION);
    assert_eq!(config::load().unwrap().game("fake").unwrap().saves, ["{ludusavi}", "{documents}/Real/**"]);

    // The user takes Ludusavi's out: it stays out.
    games::update_game("fake", |g| {
        g.saves = strings(&["{documents}/Real/**"]);
        Ok(())
    })
    .unwrap();
    let g = config::load().unwrap().game("fake").unwrap().clone();
    assert_eq!(g.saves, ["{documents}/Real/**"]);
    assert_eq!(scanned(&g), ["documents/Real/save1.sav"]);
}

#[test]
fn a_game_whose_title_ludusavi_has_keeps_it_with_its_own_locations() {
    // What the game is doesn't change with where its saves are: other
    // versions and artwork are still matched by its title.
    let s = Setup::new();
    let game = s.game(&["{documents}/Real/**"], &[]);
    assert_eq!(game.ludusavi_title.as_deref(), Some(TITLE));
    assert!(ludonimbus_core::savelib::ids(&game).iter().any(|i| i.starts_with("ludusavi:")), "{:?}", ludonimbus_core::savelib::ids(&game));
    assert_eq!(games::source(&game).kind, games::source(&s.game(&[], &[])).kind);
}
