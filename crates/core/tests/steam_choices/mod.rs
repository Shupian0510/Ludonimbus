//! Every way a game Steam installed can stand, and where each choice of the
//! window leads (`fixtures/steam_choices.json`, which says what is what):
//! each row is brought about on a fake Steam, with a plugin connected and
//! without one. The game's page and the list of Steam's games are told the
//! same, and what is so: another device's newer save comes here only when
//! the window says 「同步」. The window's own half of the table is in
//! app/test_steam_cloud_back.mjs.

use super::*;
use serde_json::{json, Map, Value};
use std::sync::atomic::{AtomicUsize, Ordering};

/// A row of the table for one kind of game, with a plugin or without.
struct Row {
    at: String,
    game: String,
    plugin: bool,
    what: Value,
}

impl Row {
    fn name(&self) -> String {
        format!("{} ({}, {})", self.at, self.game, if self.plugin { "with a plugin" } else { "no plugin" })
    }

    /// The text of the row called `what`, if it has one.
    fn text(&self, what: &str) -> Option<&str> {
        self.what[what].as_str()
    }
}

/// The value of the table for this kind of game, with a plugin or without:
/// where that matters, it is an object with one for each.
fn picked(v: &Value, game: &str, plugin: bool) -> Value {
    let Value::Object(o) = v else { return v.clone() };
    match o.get(game).or_else(|| o.get(if plugin { "withPlugin" } else { "noPlugin" })) {
        Some(v) => picked(v, game, plugin),
        None => o.iter().map(|(k, v)| (k.clone(), picked(v, game, plugin))).collect::<Map<_, _>>().into(),
    }
}

fn rows() -> Vec<Row> {
    let table: Value = serde_json::from_str(include_str!("../fixtures/steam_choices.json")).unwrap();
    let mut rows = Vec::new();
    for row in table["rows"].as_array().unwrap() {
        for game in row["games"].as_array().unwrap().iter().map(|g| g.as_str().unwrap()) {
            for plugin in [true, false] {
                if row["only"].as_str().is_some_and(|only| (only == "withPlugin") != plugin) {
                    continue;
                }
                let mut what = picked(row, game, plugin);
                let mut status = picked(&table["defaults"], game, plugin);
                status.as_object_mut().unwrap().extend(what["status"].as_object().unwrap().clone());
                what["status"] = status;
                rows.push(Row { at: row["at"].as_str().unwrap().to_string(), game: game.to_string(), plugin, what });
            }
        }
    }
    rows
}

/// A game Steam installed, on a device of its own. `hands` is Steam as it
/// really is: its switches, and what a plugin does with them. With a
/// `plugin`, that says so at once, and Steam, which runs, hasn't written its
/// files since. Without one only the files say, which Steam writes as the
/// user turns a switch.
struct Stand<'a> {
    root: &'a Path,
    d: Device,
    game: &'a str,
    plugin: bool,
    hands: Arc<FakeHands>,
}

impl<'a> Stand<'a> {
    /// The game as the row says, brought there as it comes about.
    fn new(root: &'a Path, row: &'a Row) -> Stand<'a> {
        let s = Stand::installed(root, &Logged::default(), &row.game, row.plugin);
        s.bring(&row.at);
        s
    }

    /// The game just installed through Steam.
    fn installed(root: &'a Path, store: &Logged, game: &'a str, plugin: bool) -> Stand<'a> {
        static DEVICES: AtomicUsize = AtomicUsize::new(0);
        let d = Device::new(root, store, &format!("w{}", DEVICES.fetch_add(1, Ordering::Relaxed)));
        d.steam.set_sync_state("synchronized");
        if game == "notSyncedHere" {
            let app = r#""appinfo" { "ufs" { "quota" "1000" "maxnumfiles" "10" } }"#;
            let dir = d.steam.root.join("appcache");
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("appinfo.vdf"), ludonimbus_core::appinfo::write_for_tests(&[(OTHER, app)])).unwrap();
        }
        let hands = Arc::new(FakeHands::new(true));
        hands.now.lock().unwrap().available = game != "noSteamCloud";
        let s = Stand { root, d, game, plugin, hands };
        s.steam_writes();
        s.said();
        s
    }

    fn bring(&self, at: &str) {
        match at {
            "new" | "newWithout" => {}
            "newOff" => self.turn(false),
            "backup" => self.add(),
            "backupOff" => {
                self.bring("backup");
                self.turn(false);
            }
            "none" => {
                self.bring("backup");
                self.auto_sync(false);
            }
            "noneOff" => {
                self.bring("none");
                self.turn(false);
            }
            "sync" => {
                self.bring("backup");
                self.take_over();
            }
            "halfway" => {
                self.bring("backup");
                self.stop_halfway();
                self.turned();
            }
            "unsynced" => {
                self.bring("sync");
                self.left_by_an_older_version();
            }
            "unsyncedOn" => {
                self.bring("unsynced");
                self.turn(true);
            }
            "syncOn" => {
                self.bring("sync");
                self.turn(true);
            }
            "own" => {
                if self.game == "notSyncedHere" {
                    self.turn(false);
                }
                self.add();
            }
            "left" => {
                self.bring("own");
                self.auto_sync(false);
            }
            "ownOn" => {
                self.bring("own");
                self.turn(true);
            }
            "leftOn" => {
                self.bring("left");
                self.turn(true);
            }
            // Steam's settings aren't there to read, and no plugin says yet.
            "assumed" => {
                let (local, aside) = (steam::localconfig_path(&self.d.steam.root, ACCOUNT), self.d.home.join("localconfig.vdf"));
                fs::rename(&local, &aside).unwrap();
                let _ = fs::remove_file(self.report());
                self.add();
                fs::rename(&aside, &local).unwrap();
                self.said();
            }
            "assumedNone" => {
                self.bring("assumed");
                self.auto_sync(false);
            }
            "assumedSync" => {
                self.bring("assumed");
                self.take_over();
            }
            "syncStale" => {
                self.bring("backup");
                self.d.steam.shared_written(Duration::from_secs(3600));
                steamcloud::take_over_through(&self.d.ctx(), self.key(), false, &*self.hands).unwrap();
            }
            "backupStale" => {
                self.bring("syncStale");
                self.choose(Some("giveBack"), "backup");
            }
            "noneStale" => {
                self.bring("syncStale");
                self.choose(Some("giveBack"), "none");
            }
            "halfwayStale" => {
                self.bring("backup");
                self.d.steam.shared_written(Duration::from_secs(3600));
                self.stop_halfway();
            }
            "syncAllOff" => {
                self.bring("backupAllOff");
                self.take_over();
            }
            "backupAllOff" => {
                self.bring("backup");
                self.turn_all_off();
            }
            "noneAllOff" => {
                self.bring("none");
                self.turn_all_off();
            }
            other => panic!("no way to {other} yet"),
        }
    }

    fn appid(&self) -> u32 {
        if self.game == "syncedHere" {
            APPID
        } else {
            OTHER
        }
    }

    fn key(&self) -> &'static str {
        if self.game == "syncedHere" {
            KEY
        } else {
            "other-game"
        }
    }

    fn entry(&self) -> GameEntry {
        self.d.cfg().game(self.key()).unwrap().clone()
    }

    fn save_file(&self) -> PathBuf {
        let folder = if self.game == "syncedHere" { "Fake Game" } else { "Other Game" };
        self.d.steam.root.join("steamapps").join("common").join(folder).join("save").join("slot1.sav")
    }

    /// Where a plugin's reports are.
    fn report(&self) -> PathBuf {
        self.d.home.join("steam-plugin.json")
    }

    /// The plugin reports how Steam is now, and still polls.
    fn said(&self) {
        if self.plugin {
            let now = chrono::Utc::now();
            let plugin = json!({ "kind": "decky", "version": "1.0.0", "caps": {}, "account": ACCOUNT, "seenAt": now });
            let seen = json!({ "plugins": { "fake": plugin }, "apps": { format!("{ACCOUNT}/{}", self.appid()): self.hands.now() } });
            write(&self.report(), &seen.to_string());
        }
    }

    /// Steam writes its settings files, as it does when it quits.
    fn steam_writes(&self) {
        let now = self.hands.now();
        let all = if now.account_enabled { "" } else { ALL_OFF };
        let game = if now.app_enabled { String::new() } else { GAME_OFF.replace(&format!("\"{APPID}\""), &format!("\"{}\"", self.appid())) };
        self.d.steam.set_shared(&format!("{all}{game}"));
    }

    /// The user turns the game's Steam Cloud on or off in Steam.
    fn turn(&self, on: bool) {
        self.hands.now.lock().unwrap().app_enabled = on;
        self.turned();
    }

    fn turn_all_off(&self) {
        self.hands.now.lock().unwrap().account_enabled = false;
        self.turned();
    }

    fn turned(&self) {
        if self.plugin {
            self.said()
        } else {
            self.steam_writes()
        }
    }

    /// Into the library, as the window adds it.
    fn add(&self) {
        let choice = FoundChoice { saves: vec!["{install}/save/**".to_string()], ..Default::default() };
        let entry = steamcloud::add(&self.d.cfg(), ACCOUNT, self.appid(), choice, false).unwrap();
        assert_eq!(entry.key, self.key());
    }

    /// Whether it backs up or syncs by itself, as the window sets it.
    fn auto_sync(&self, on: bool) {
        let cfg = self.d.cfg();
        games::update_game(self.key(), |g| {
            if !on {
                steamcloud::may_stop_syncing(&cfg, g)?;
            }
            g.auto_sync = on;
            Ok(())
        })
        .unwrap();
    }

    /// An older version turned its syncing off without giving it back to
    /// Steam Cloud, and knew nothing of the note.
    fn left_by_an_older_version(&self) {
        self.d.activate();
        games::update_game(self.key(), |g| {
            let link = g.store.as_mut().unwrap();
            (link.cloud_turned_off, link.cloud_turned_off_at) = (false, None);
            g.auto_sync = false;
            Ok(())
        })
        .unwrap();
    }

    /// The take-over dialog: without a plugin, it waits until the user
    /// turned Steam Cloud off in Steam, and Steam's files say so.
    fn take_over(&self) {
        if self.plugin {
            steamcloud::take_over_through(&self.d.ctx(), self.key(), false, &*self.hands).unwrap();
            self.said();
        } else {
            if steam::app_cloud(&self.d.steam.root, ACCOUNT, self.appid()).on() {
                self.turn(false);
            }
            steamcloud::take_over(&self.d.ctx(), self.key(), false).unwrap();
        }
    }

    /// A plugin turns Steam Cloud off to take the game over, then fails and
    /// is gone.
    fn stop_halfway(&self) {
        let failing = FakeHands { options_fail: true, then_gone: true, meanwhile: Mutex::new(Some(("options", || ()))), ..FakeHands::new(true) };
        steamcloud::take_over_through(&self.d.ctx(), self.key(), true, &failing).unwrap_err();
        assert!(!failing.now().app_enabled);
        self.hands.now.lock().unwrap().app_enabled = false;
    }

    fn give_back(&self) {
        if self.plugin {
            steamcloud::hand_back_through(&self.d.ctx(), self.key(), &*self.hands).unwrap();
            self.said();
        } else {
            steamcloud::hand_back(&self.d.ctx(), self.key()).unwrap();
        }
    }

    /// A choice of the control, as the window goes about it (`steamPlan`).
    fn choose(&self, first: Option<&str>, to: &str) {
        match first {
            Some("takeOver") => return self.take_over(),
            Some("giveBack") => self.give_back(),
            Some(other) => panic!("{other}?"),
            None => {}
        }
        self.auto_sync(to != "none");
    }

    /// Where the game isn't as the row says: what its page and the list of
    /// Steam's games are told, and who syncs it, tried out.
    fn wrong(&self, row: &Row) -> Vec<String> {
        let cfg = self.d.cfg();
        let said = row.what["status"].as_object().unwrap();
        let mut wrong = Vec::new();
        let mut look = |place: &str, told: &Value, what: &[&str]| {
            for what in what {
                if told[*what] != said[*what] {
                    wrong.push(format!("{place}: {what} is {}, not {}", told[*what], said[*what]));
                }
            }
        };
        let app = steamcloud::apps(&cfg).into_iter().find(|a| a.appid == self.appid()).unwrap();
        let mut list = serde_json::to_value(app).unwrap();
        list["mode"] = list["state"].take();
        look("the list", &list, &["mode", "shown", "cloudUsed", "cloudEnabled", "givesCloudBack"]);
        if let Some(game) = cfg.game(self.key()) {
            let page = serde_json::to_value(steamcloud::status(&cfg, game).unwrap()).unwrap();
            look("the page", &page, &said.keys().map(String::as_str).collect::<Vec<_>>());
            let stops = steamcloud::may_stop_syncing(&cfg, game).is_ok();
            if stops != !(said["mode"] == "managed" && said["givesCloudBack"] == true) {
                wrong.push(format!("stopping its sync is {}", if stops { "allowed" } else { "refused" }));
            }
        }
        if let Some(said) = row.text("syncs") {
            let syncs = self.syncs();
            if syncs != said {
                wrong.push(format!("synced by {syncs}, not {said}"));
            }
        }
        wrong
    }

    fn sync(&self, trigger: Trigger) -> Outcome {
        let ctx = self.d.ctx();
        sync::sync(&ctx, &ctx.game(self.key()).unwrap(), Resolution::Auto, trigger).unwrap()
    }

    fn save(&self) -> String {
        fs::read_to_string(self.save_file()).unwrap()
    }

    /// The game was played here ("here"), and on another device since. What
    /// isn't synced by itself here isn't before that either.
    fn newer_elsewhere(&self) {
        write(&self.save_file(), "here");
        if self.entry().auto_sync {
            self.sync(Trigger::Passive);
        }
        let other = Stand::installed(self.root, &self.d.store, self.game, false);
        other.add();
        other.sync(Trigger::Passive);
        write(&other.save_file(), "from the other device");
        uploaded(other.sync(Trigger::Passive));
    }

    /// Who keeps the saves the same between devices, tried out: another
    /// device uploads a newer save, and the game is about to start here.
    /// What isn't synced by itself isn't then either.
    fn syncs(&self) -> &'static str {
        self.newer_elsewhere();
        if self.entry().auto_sync {
            self.sync(Trigger::PreLaunch);
        }
        let here = self.save() != "here";
        match (here, self.hands.now().on()) {
            (true, true) => "both",
            (true, false) => "ludonimbus",
            (false, true) => "steam",
            (false, false) if steamcloud::state(&self.entry()) == State::Managed => "uploadsOnly",
            (false, false) => "nobody",
        }
    }
}

/// The row the table calls `at`, for the same game.
fn row_at<'a>(rows: &'a [Row], at: &str, like: &Row) -> &'a Row {
    rows.iter().find(|r| r.at == at && r.game == like.game && r.plugin == like.plugin).unwrap_or_else(|| panic!("{}: there is no {at}", like.name()))
}

fn none_wrong(wrong: Vec<String>) {
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// The page and the list say how the game stands, and who syncs it.
#[test]
fn the_window_is_told_who_syncs_a_steam_game() {
    let (_one, tmp, _runner) = bench();
    let mut wrong = Vec::new();
    for row in rows() {
        let s = Stand::new(tmp.path(), &row);
        wrong.extend(s.wrong(&row).into_iter().map(|w| format!("{}: {w}", row.name())));
    }
    none_wrong(wrong);
}

/// Each choice the window offers leads to the row the table says; so do
/// adding the game, the background's look at it, and Steam writing its files.
#[test]
fn every_choice_leads_where_the_window_says() {
    let (_one, tmp, _runner) = bench();
    let rows = rows();
    let mut wrong = Vec::new();
    for row in &rows {
        let mut leads = |how: &str, to: &str, go: &dyn Fn(&Stand)| {
            let s = Stand::new(tmp.path(), row);
            go(&s);
            wrong.extend(s.wrong(row_at(&rows, to, row)).into_iter().map(|w| format!("{}, {how}: not {to}: {w}", row.name())));
        };
        if let Some(to) = row.text("adds") {
            leads("added", to, &|s| s.add());
        }
        let nothing = Map::new();
        for (choice, does) in row.what["choices"].as_object().unwrap_or(&nothing) {
            let first = does["first"].as_str();
            leads(choice, does["to"].as_str().unwrap(), &|s| s.choose(first, choice));
        }
        if let Some(to) = row.text("written") {
            leads("Steam wrote its files", to, &|s| s.steam_writes());
        }
        if row.text("adds").is_none() {
            leads("the background looked", row.text("background").unwrap_or(&row.at), &|s| {
                if steamcloud::polls(&s.entry()) {
                    steamcloud::poll(&s.d.ctx(), &s.entry()).unwrap();
                }
            });
        }
    }
    none_wrong(wrong);
}

/// Steam says nothing yet of how its Steam Cloud stands with a game it never
/// synced here. With the switch on, taking the game over through a plugin
/// waits for that first sync, which may bring newer saves. With the switch
/// off Steam never would: it isn't waited for, as without a plugin.
#[test]
fn a_first_sync_that_steam_wont_do_isnt_waited_for() {
    let (_one, tmp, _runner) = bench();
    for on in [true, false] {
        let s = Stand::installed(tmp.path(), &Logged::default(), "notSyncedHere", true);
        s.add();
        s.hands.now.lock().unwrap().status = None;
        s.turn(on);
        let taken = steamcloud::take_over_through(&s.d.ctx(), s.key(), false, &*s.hands);
        let calls = s.hands.calls();
        assert!(!calls.contains(&"cloud true".to_string()), "{calls:?}");
        if on {
            assert_eq!(Code::of(&taken.unwrap_err()), Some(Code::SteamNotSynced));
            assert_eq!(calls, ["read"]);
        } else {
            let link = taken.unwrap().store.unwrap();
            assert_eq!((link.mode, link.cloud_turned_off), (StoreMode::Managed, true));
        }
    }
}

/// The background looks at the games Ludonimbus manages that nothing looks
/// at before they are played: without the wrapper, or not synced now.
#[test]
fn the_background_looks_at_what_nothing_else_does() {
    let (_one, tmp, _runner) = bench();
    let s = Stand::installed(tmp.path(), &Logged::default(), "syncedHere", false);
    s.add();
    for (mode, wrapper, auto_sync, looks) in [
        (StoreMode::Managed, false, true, true),
        (StoreMode::Managed, true, true, false),
        (StoreMode::Managed, true, false, true),
        (StoreMode::Managed, false, false, true),
        (StoreMode::Backup, false, true, false),
        (StoreMode::Backup, true, false, false),
    ] {
        let mut g = s.entry();
        let link = g.store.as_mut().unwrap();
        (link.mode, link.wrapper) = (mode, wrapper);
        g.auto_sync = auto_sync;
        assert_eq!(steamcloud::polls(&g), looks, "{mode:?}, wrapper {wrapper}, auto-sync {auto_sync}");
        g.store = None;
        assert!(!steamcloud::polls(&g));
    }
}

/// Of a game that isn't synced now, the background looks at Steam Cloud
/// alone: a newer save in the cloud stays there until it is synced again.
#[test]
fn the_background_leaves_the_saves_of_a_game_that_isnt_synced() {
    let (_one, tmp, _runner) = bench();
    let s = Stand::installed(tmp.path(), &Logged::default(), "syncedHere", false);
    s.bring("sync");
    s.newer_elsewhere();
    s.left_by_an_older_version();
    let look = || {
        assert!(steamcloud::polls(&s.entry()));
        steamcloud::poll(&s.d.ctx(), &s.entry()).unwrap()
    };
    let polled = look();
    assert!(matches!(polled, Polled::Nothing), "{polled:?}");
    assert_eq!(s.save(), "here");
    s.auto_sync(true);
    let polled = look();
    assert!(matches!(polled, Polled::Synced(_)), "{polled:?}");
    assert_eq!(s.save(), "from the other device");
}

/// Steam's file with the switches can't be read just now, and no plugin
/// says how they are. What is shown of a game stays as it was: off, when
/// Ludonimbus keeps the game, or Steam Cloud is off for its sake, or was when
/// Steam itself last said; on, when Steam Cloud keeps it; none, when it has
/// none. Only a switch the user turned off there isn't known then, and one
/// they turned on again for a game Ludonimbus keeps
/// ([`the_window_is_told_what_the_next_sync_will_find`]). Nor that a game
/// has no Steam Cloud after it was noted as off for Ludonimbus's sake: it
/// may have, with a switch that is off.
#[test]
fn what_is_shown_stays_while_steams_settings_cant_be_read() {
    let (_one, tmp, _runner) = bench();
    let rows = rows();
    let mut wrong = Vec::new();
    let mut seen = Vec::new();
    for row in rows.iter().filter(|r| !r.plugin && r.text("adds").is_none()) {
        let s = Stand::new(tmp.path(), row);
        let (link, status) = (s.entry().store.unwrap(), &row.what["status"]);
        let (ours, cloud) = (link.mode == StoreMode::Managed, status["shown"]["cloud"].as_str().unwrap());
        let stays = match cloud {
            "off" => ours || status["cloudOffForLudonimbus"] == true || link.cloud_turned_off_at.is_some(),
            "on" => !ours,
            _ => !link.cloud_turned_off,
        };
        if !stays {
            continue;
        }
        seen.push((cloud, row.at.as_str()));
        fs::write(steam::sharedconfig_path(&s.d.steam.root, ACCOUNT), "\"UserRoamingConfigStore\"\n{\n").unwrap();
        let cfg = s.d.cfg();
        let page = steamcloud::status(&cfg, &s.entry()).unwrap().shown;
        let list = steamcloud::apps(&cfg).into_iter().find(|a| a.appid == s.appid()).unwrap().shown;
        for (place, shown) in [("the page", page), ("the list", list)] {
            let shown = serde_json::to_value(shown).unwrap();
            if shown != status["shown"] {
                wrong.push(format!("{}: {place}: {shown}", row.name()));
            }
        }
    }
    none_wrong(wrong);
    let marked: [(&str, &[&str]); 3] = [
        ("off", &["sync", "halfway", "unsynced", "own", "left", "syncStale", "backupStale", "noneStale", "halfwayStale", "syncAllOff"]),
        ("on", &["backup", "none"]),
        ("none", &["own", "left", "assumed", "assumedNone"]),
    ];
    for (cloud, rows) in marked {
        for at in rows {
            assert!(seen.contains(&(cloud, *at)), "{at} ({cloud}) wasn't looked at: {seen:?}");
        }
    }
}

/// Given back through a plugin, Steam Cloud is on, as Steam itself said:
/// once the plugin is gone, Steam's files from before aren't taken to be
/// from when it was off.
#[test]
fn given_back_through_a_plugin_that_is_gone_since() {
    let (_one, tmp, _runner) = bench();
    for wrapper in [false, true] {
        let s = Stand::installed(tmp.path(), &Logged::default(), "syncedHere", true);
        s.add();
        steamcloud::take_over_through(&s.d.ctx(), s.key(), wrapper, &*s.hands).unwrap();
        assert!(s.entry().store.unwrap().cloud_turned_off_at.is_some());
        s.give_back();
        fs::remove_file(s.report()).unwrap();
        let shown = steamcloud::status(&s.d.cfg(), &s.entry()).unwrap().shown;
        assert_eq!(shown, Shown { now: Use::Backup, cloud_choices: true, cloud: Mark::On }, "wrapper {wrapper}");
    }
}

/// Taken out of the library, Steam Cloud ends up as the confirmation says.
#[test]
fn leaving_the_library_does_what_is_said_of_steam_cloud() {
    let (_one, tmp, _runner) = bench();
    let mut wrong = Vec::new();
    for row in rows().iter().filter(|r| r.text("adds").is_none()) {
        let s = Stand::new(tmp.path(), row);
        let before = s.hands.now().app_enabled;
        s.d.activate();
        let back = games::remove_with(s.key(), &removal_hands(s.plugin.then_some(&s.hands))).unwrap();
        let (back, on) = (serde_json::to_value(back).unwrap(), s.hands.now().app_enabled);
        if back != row.what["removal"]["back"] || on != (before || back == "on") {
            wrong.push(format!("{}: {back}, its switch {on}", row.name()));
        }
    }
    none_wrong(wrong);
}

/// The page and the list say how Steam Cloud stands with a game Ludonimbus
/// keeps as its next sync will find it (`steamcloud::recheck`), also while
/// Steam's files can't be read or aren't there, each in turn. Marked as on,
/// that sync makes the game backup only; marked as off though the switches
/// read on, it can't tell, and only uploads.
#[test]
fn the_window_is_told_what_the_next_sync_will_find() {
    let (_one, tmp, _runner) = bench();
    let switches = |s: &Stand| steam::sharedconfig_path(&s.d.steam.root, ACCOUNT);
    let settings = |s: &Stand| steam::localconfig_path(&s.d.steam.root, ACCOUNT);
    let put = |file: PathBuf, content: &[u8]| fs::write(file, content).unwrap();
    let no_text = b"\xff";
    let files: [(&str, &dyn Fn(&Stand)); 10] = [
        ("as they are", &|_| {}),
        ("the switches written halfway", &|s| put(switches(s), b"\"UserRoamingConfigStore\"\n{\n")),
        ("the switches unreadable", &|s| put(switches(s), no_text)),
        ("no switches", &|s| drop(fs::remove_file(switches(s)))),
        ("the account's switch off, from before", &|s| {
            s.d.steam.set_shared(ALL_OFF);
            s.d.steam.shared_written(Duration::from_secs(3600));
        }),
        ("the settings written halfway", &|s| put(settings(s), b"\"UserLocalConfigStore\"\n{\n")),
        ("the settings unreadable", &|s| put(settings(s), no_text)),
        ("no settings", &|s| fs::remove_file(settings(s)).unwrap()),
        ("both unreadable", &|s| [switches(s), settings(s)].into_iter().for_each(|f| put(f, no_text))),
        ("the switches unreadable, and nothing of what games have Steam Cloud", &|s| {
            put(switches(s), no_text);
            let _ = fs::remove_file(s.d.steam.root.join("appcache").join("appinfo.vdf"));
        }),
    ];
    let mut wrong = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for row in rows().iter().filter(|r| ["managed", "unsynced"].iter().any(|mode| r.what["status"]["mode"] == *mode)) {
        for (which, change) in &files {
            let s = Stand::new(tmp.path(), row);
            change(&s);
            let (cfg, game) = (s.d.cfg(), s.entry());
            let page = steamcloud::status(&cfg, &game).unwrap();
            let list = steamcloud::apps(&cfg).into_iter().find(|a| a.appid == s.appid()).unwrap().shown;
            let says = match page.shown.cloud {
                Mark::On => "on",
                Mark::Off if page.cloud_used && page.cloud_enabled && page.global_enabled => "it can't tell",
                Mark::Off | Mark::None => "not on",
            };
            let finds = match steamcloud::recheck(&cfg, &game).unwrap() {
                steamcloud::Recheck::On(_) => "on",
                steamcloud::Recheck::CantTell => "it can't tell",
                steamcloud::Recheck::Off => "not on",
            };
            seen.insert(finds);
            if (says, list) != (finds, page.shown) {
                wrong.push(format!("{}, {which}: the next sync finds {finds}, the page says {says} ({:?}, the list {list:?})", row.name(), page.shown));
            }
        }
    }
    none_wrong(wrong);
    assert_eq!(seen.len(), 3, "{seen:?}");
}
