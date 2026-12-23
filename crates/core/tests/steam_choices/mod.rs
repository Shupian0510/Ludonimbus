//! Every way a game Steam installed can stand, and where each choice of the
//! window leads (`fixtures/steam_choices.json`, which says what is what):
//! each row is brought about on a fake Steam, with a plugin connected and
//! without one. The game's page and the list of Steam's games are told the
//! same, and what is so: another device's newer save comes here only when
//! the window says that Ludonimbus syncs it. The window's own half of the
//! table is in app/test_steam_cloud_back.mjs. Every other combination of what
//! Ludonimbus and Steam know is gone through as well
//! ([`whatever_is_known_page_list_and_sync_agree`], and the rules alone in
//! `steamcloud::tests`).

mod between;
mod moments;
mod said;
mod unread;

use super::*;
use ludonimbus_core::localapi::plugin::Caps;
use ludonimbus_core::standing::Standing;
use serde_json::{json, Map, Value};
use std::sync::atomic::{AtomicUsize, Ordering};

/// A test that goes through a whole table, as four with a share of its cases
/// each: one alone takes minutes on Windows, and tests run side by side.
macro_rules! in_parts {
    ($what:ident) => {
        mod $what {
            #[test]
            fn part_1() {
                super::$what(0);
            }

            #[test]
            fn part_2() {
                super::$what(1);
            }

            #[test]
            fn part_3() {
                super::$what(2);
            }

            #[test]
            fn part_4() {
                super::$what(3);
            }
        }
    };
}
use in_parts;

/// The cases of one of the parts.
fn share<T>(part: usize, cases: impl IntoIterator<Item = T>) -> impl Iterator<Item = T> {
    cases.into_iter().skip(part).step_by(4)
}

/// A row of the table for one kind of game, with a plugin or without.
#[derive(Clone)]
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

/// `more` put into `into`, also in the objects in it.
fn put_in(into: &mut Value, more: &Value) {
    match (into, more) {
        (Value::Object(into), Value::Object(more)) => more.iter().for_each(|(k, v)| put_in(into.entry(k).or_insert(Value::Null), v)),
        (into, more) => *into = more.clone(),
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
                put_in(&mut status, &what["status"]);
                let syncs = status["shown"]["syncs"].as_str().unwrap();
                let panel = &table["panels"][status["mode"].as_str().unwrap()];
                what["panel"] = if panel.is_object() { panel.get(syncs).unwrap_or(&panel["others"]) } else { panel }.clone();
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
        // What Steam knows of every game: whether it keeps room for its saves.
        let room = r#""appinfo" { "ufs" { "quota" "1000" "maxnumfiles" "10" } }"#;
        let none = r#""appinfo" { "common" { "name" "Other Game" } }"#;
        let other = if game == "notSyncedHere" { room } else { none };
        fs::create_dir_all(d.steam.root.join("appcache")).unwrap();
        fs::write(appinfo(&d), ludonimbus_core::appinfo::write_for_tests(&[(APPID, room), (OTHER, other)])).unwrap();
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
                self.take_over().unwrap();
            }
            "halfway" => {
                self.bring("backup");
                self.stop_halfway();
                self.turned();
            }
            "halfwayOn" => {
                self.bring("halfway");
                self.turn(true);
            }
            "halfwayNone" => {
                self.bring("none");
                self.stop_halfway();
                self.turned();
            }
            "halfwayNoneOn" => {
                self.bring("halfwayNone");
                self.turn(true);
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
                self.take_over().unwrap();
            }
            "syncStale" => {
                self.bring("backup");
                self.d.steam.shared_written(Duration::from_secs(3600));
                steamcloud::take_over_through(&self.d.ctx(), self.key(), false, &*self.hands).unwrap();
            }
            "backupStale" => {
                self.bring("syncStale");
                self.choose(Some("giveBack"), "backup").unwrap();
            }
            "noneStale" => {
                self.bring("syncStale");
                self.choose(Some("giveBack"), "none").unwrap();
            }
            "halfwayStale" => {
                self.bring("backup");
                self.d.steam.shared_written(Duration::from_secs(3600));
                self.stop_halfway();
            }
            "halfwayNoneStale" => {
                self.bring("none");
                self.d.steam.shared_written(Duration::from_secs(3600));
                self.stop_halfway();
            }
            // Steam's folder isn't there: its drive isn't connected.
            "syncGone" => {
                self.bring("sync");
                self.steam_at("gone");
            }
            "backupGone" => {
                self.bring("syncGone");
                self.choose(Some("giveBack"), "backup").unwrap();
            }
            "noneGone" => {
                self.bring("syncGone");
                self.choose(Some("giveBack"), "none").unwrap();
            }
            "unsyncedGone" => {
                self.bring("unsynced");
                self.steam_at("gone");
            }
            "syncAllOff" => {
                self.bring("backupAllOff");
                self.take_over().unwrap();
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

    /// The plugin reports how Steam is now, and still polls; without one,
    /// none is connected.
    fn said(&self) {
        let caps = Caps { cloud: true, ..Caps::default() };
        plugin::pretend_connected(ACCOUNT, self.plugin.then_some(caps));
        if self.plugin {
            self.report_of(&self.hands.now(), chrono::Utc::now());
        }
    }

    /// A plugin's `report`, and that it was `seen` polling last.
    fn report_of(&self, report: &AppReport, seen: chrono::DateTime<chrono::Utc>) {
        let plugin = json!({ "kind": "decky", "version": "1.0.0", "caps": {}, "account": ACCOUNT, "seenAt": seen });
        let seen = json!({ "plugins": { "fake": plugin }, "apps": { format!("{ACCOUNT}/{}", self.appid()): report } });
        write(&self.report(), &seen.to_string());
    }

    /// Steam's folder is the one called `name`, beside the one made for the
    /// device ("Steam"), where the game stays.
    fn steam_at(&self, name: &str) {
        self.d.activate();
        config::update(|c| {
            c.steam.root = Some(self.d.steam.root.with_file_name(name));
            Ok(())
        })
        .unwrap();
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
        self.hands.turned(|now| now.app_enabled = on);
        self.turned();
    }

    fn turn_all_off(&self) {
        self.hands.turned(|now| now.account_enabled = false);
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

    /// As an older version took it over: nothing noted of Steam Cloud.
    fn without_a_note(&self) {
        self.d.activate();
        games::update_game(self.key(), |g| {
            g.store.as_mut().unwrap().cloud_not_off();
            Ok(())
        })
        .unwrap();
    }

    /// Out of the library, as the window takes it.
    fn removed(&self) -> CloudBack {
        self.d.activate();
        games::remove_with(self.key(), &removal_hands(self.plugin.then_some(&self.hands))).unwrap()
    }

    /// What the list of Steam's games is told of it.
    fn listed(&self) -> steamcloud::StoreApp {
        steamcloud::apps(&self.d.cfg()).into_iter().find(|a| a.appid == self.appid()).unwrap()
    }

    /// The take-over dialog: without a plugin, it waits until the user
    /// turned Steam Cloud off in Steam, and Steam's files say so.
    fn take_over(&self) -> Result<()> {
        if self.plugin {
            steamcloud::take_over_through(&self.d.ctx(), self.key(), false, &*self.hands)?;
            self.said();
            return Ok(());
        }
        let cloud = steamcloud::status(&self.d.cfg(), &self.entry())?.shown.cloud;
        if matches!(cloud, steamcloud::Cloud::On | steamcloud::Cloud::Unsure) {
            self.turn(false);
        }
        steamcloud::take_over(&self.d.ctx(), self.key(), false)?;
        Ok(())
    }

    /// A plugin turns Steam Cloud off to take the game over, then fails and
    /// is gone.
    fn stop_halfway(&self) {
        let failing = FakeHands { options_fail: true, then_gone: true, meanwhile: Mutex::new(Some(("options", || ()))), ..FakeHands::new(true) };
        steamcloud::take_over_through(&self.d.ctx(), self.key(), true, &failing).unwrap_err();
        assert!(!failing.now().app_enabled);
        self.hands.turned(|now| now.app_enabled = false);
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
    fn choose(&self, first: Option<&str>, to: &str) -> Result<()> {
        match first {
            Some("takeOver") => return self.take_over(),
            Some("giveBack") => self.give_back(),
            Some(other) => panic!("{other}?"),
            None => {}
        }
        self.auto_sync(to != "none");
        Ok(())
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
        // Without Steam's folder there is no list.
        if steam::root(&cfg).is_some() {
            let mut list = serde_json::to_value(self.listed()).unwrap();
            list["mode"] = list["state"].take();
            look("the list", &list, &["mode", "shown"]);
        }
        if let Some(game) = cfg.game(self.key()) {
            let page = serde_json::to_value(steamcloud::status(&cfg, game).unwrap()).unwrap();
            look("the page", &page, &said.keys().map(String::as_str).collect::<Vec<_>>());
            let store = Standing::load(&cfg).shown(game).unwrap().store(game);
            if store != row.what["panel"] {
                wrong.push(format!("the panels are told it is {store}, not {}", row.what["panel"]));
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

    /// The versions in the cloud, the newest last.
    fn versions(&self) -> Vec<SnapshotSummary> {
        let mut all = self.d.ctx().cloud().unwrap().list_snapshots(self.key()).unwrap();
        all.sort_by(|a, b| a.id.cmp(&b.id));
        all
    }

    /// The game was played here ("here"), and on another device since.
    fn newer_elsewhere(&self) {
        self.played_here();
        self.played_elsewhere();
    }

    /// Played here. What isn't synced by itself isn't after that either.
    fn played_here(&self) {
        write(&self.save_file(), "here");
        if self.entry().auto_sync {
            self.not_found_out(|| drop(self.sync(Trigger::Passive)));
        }
    }

    /// `then` is done before the game was as its row says: what a sync there
    /// finds out of Steam Cloud isn't known afterwards.
    fn not_found_out(&self, then: impl FnOnce()) {
        let before = self.entry().store;
        then();
        games::update_game(self.key(), |g| {
            g.store = before;
            Ok(())
        })
        .unwrap();
    }

    /// Played on another device, which uploads it.
    fn played_elsewhere(&self) -> Stand<'a> {
        self.played_to(ELSEWHERE)
    }

    /// Another device plays on until its save is `save`, and uploads it.
    fn played_to(&self, save: &str) -> Stand<'a> {
        let other = Stand::installed(self.root, &self.d.store, self.game, false);
        other.add();
        other.sync(Trigger::Passive);
        write(&other.save_file(), save);
        uploaded(other.sync(Trigger::Passive));
        other
    }

    /// Who keeps the saves the same between devices, tried out: another
    /// device uploads a newer save, and the game is about to start here.
    /// What isn't synced by itself isn't then either.
    fn syncs(&self) -> &'static str {
        self.newer_elsewhere();
        if self.entry().auto_sync {
            let _ = self.d.before_launch(self.key());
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

/// The save another device uploads ([`Stand::played_elsewhere`]).
const ELSEWHERE: &str = "from the other device";

/// What Steam knows of every game.
fn appinfo(d: &Device) -> PathBuf {
    d.steam.root.join("appcache").join("appinfo.vdf")
}

/// The row the table calls `at`, for the same game.
fn row_at<'a>(rows: &'a [Row], at: &str, like: &Row) -> &'a Row {
    rows.iter().find(|r| r.at == at && r.game == like.game && r.plugin == like.plugin).unwrap_or_else(|| panic!("{}: there is no {at}", like.name()))
}

fn none_wrong(wrong: Vec<String>) {
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// The page and the list say how the game stands, and who syncs it: what is
/// said of that is so, as far as it can be told. The table has every choice
/// that is offered then.
fn the_window_is_told_who_syncs_a_steam_game(part: usize) {
    let (_one, tmp, _runner) = bench();
    let mut wrong = Vec::new();
    for row in share(part, rows()) {
        let s = Stand::new(tmp.path(), &row);
        let mut also = s.wrong(&row);
        let shown = &row.what["status"]["shown"];
        let really: &[&str] = match shown["syncs"].as_str().unwrap() {
            "ludonimbus" => &["ludonimbus"],
            "uploadsOnly" => &["uploadsOnly"],
            "steamCloud" | "steamCloudAgain" => &["steam"],
            "unsure" => &["steam", "nobody"],
            "halfway" if shown["cloud"] == "unsure" => &["steam", "nobody"],
            "halfway" | "stopped" | "off" | "noCloud" => &["nobody"],
            other => panic!("{other}?"),
        };
        if row.text("syncs").is_some_and(|syncs| !really.contains(&syncs)) {
            also.push(format!("it is said to be {}, and is synced by {}", shown["syncs"], row.what["syncs"]));
        }
        if let Some(choices) = row.what["choices"].as_object() {
            let offered = if shown["cloudChoices"] == true { &["none", "backup", "sync"][..] } else { &["none", "sync"] };
            let offered: Vec<&str> = offered.iter().copied().filter(|c| shown["now"] != *c).collect();
            let mut listed: Vec<&str> = choices.keys().map(String::as_str).collect();
            listed.sort_by_key(|c| offered.iter().position(|o| o == c));
            if listed != offered {
                also.push(format!("{offered:?} are offered, and the table has {listed:?}"));
            }
        }
        wrong.extend(also.into_iter().map(|w| format!("{}: {w}", row.name())));
    }
    none_wrong(wrong);
}

in_parts!(the_window_is_told_who_syncs_a_steam_game);

/// Each choice the window offers leads to the row the table says; so do
/// adding the game, the background's look at it, and Steam writing its files.
fn every_choice_leads_where_the_window_says(part: usize) {
    let (_one, tmp, _runner) = bench();
    let rows = rows();
    let mut wrong = Vec::new();
    for row in share(part, &rows) {
        let mut leads = |how: &str, to: &str, go: &dyn Fn(&Stand)| {
            let s = Stand::new(tmp.path(), row);
            go(&s);
            wrong.extend(s.wrong(row_at(&rows, to, row)).into_iter().map(|w| format!("{}, {how}: not {to}: {w}", row.name())));
        };
        if let Some(to) = row.text("adds") {
            leads("added", to, &|s| s.add());
        }
        let nothing = Map::new();
        for (choice, to) in row.what["choices"].as_object().unwrap_or(&nothing) {
            let first = row.what["status"]["first"][choice].as_str();
            match to["fails"].as_str() {
                Some(stays) => leads(choice, stays, &|s| drop(s.choose(first, choice).unwrap_err())),
                None => leads(choice, to.as_str().unwrap(), &|s| s.choose(first, choice).unwrap()),
            }
        }
        if let Some(to) = row.text("written") {
            leads("Steam wrote its files", to, &|s| s.steam_writes());
        }
        if let Some(to) = row.text("found") {
            leads("Steam's folder is there again", to, &|s| s.steam_at("Steam"));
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

in_parts!(every_choice_leads_where_the_window_says);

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
/// at before they are played: without the wrapper, or not synced now. And at
/// one whose hand-over stopped halfway.
#[test]
fn the_background_looks_at_what_nothing_else_does() {
    let (_one, tmp, _runner) = bench();
    let s = Stand::installed(tmp.path(), &Logged::default(), "syncedHere", false);
    s.add();
    for (mode, wrapper, auto_sync, noted, looks) in [
        (StoreMode::Managed, false, true, true, true),
        (StoreMode::Managed, true, true, true, false),
        (StoreMode::Managed, true, false, true, true),
        (StoreMode::Managed, false, false, false, true),
        (StoreMode::Backup, false, true, false, false),
        (StoreMode::Backup, true, false, false, false),
        (StoreMode::Backup, false, true, true, true),
        (StoreMode::Backup, false, false, true, true),
    ] {
        let mut g = s.entry();
        let link = g.store.as_mut().unwrap();
        (link.mode, link.wrapper, link.cloud_turned_off) = (mode, wrapper, noted);
        g.auto_sync = auto_sync;
        assert_eq!(steamcloud::polls(&g), looks, "{mode:?}, wrapper {wrapper}, auto-sync {auto_sync}, noted {noted}");
        g.store = None;
        assert!(!steamcloud::polls(&g));
    }
}

/// The user turned Steam Cloud on again themselves after a hand-over that
/// stopped halfway. Once that was looked at, turning it off later is theirs:
/// it stays off as the game leaves the library.
#[test]
fn on_again_after_a_hand_over_stopped_halfway_its_switch_is_the_users() {
    let (_one, tmp, _runner) = bench();
    for plugin in [true, false] {
        let s = Stand::installed(tmp.path(), &Logged::default(), "syncedHere", plugin);
        s.bring("halfwayOn");
        let then = s.entry();
        let is = |mode, at| {
            config::update(|c| {
                let link = c.game_mut(KEY).unwrap().store.as_mut().unwrap();
                (link.mode, link.cloud_turned_off_at) = (mode, at);
                Ok(())
            })
            .unwrap();
        };
        let at = then.store.as_ref().unwrap().cloud_turned_off_at;
        // Taken over, or another hand-over began, since it was looked at.
        for mode in [StoreMode::Managed, StoreMode::Backup] {
            is(mode, Some(chrono::Utc::now()));
            steamcloud::recheck(&then);
            assert!(s.entry().store.unwrap().cloud_turned_off, "plugin {plugin}, {mode:?}");
        }
        is(StoreMode::Backup, at);
        let polled = steamcloud::poll(&s.d.ctx(), &s.entry()).unwrap();
        assert!(matches!(polled, Polled::Nothing), "{polled:?}");
        s.turn(false);
        let now = steamcloud::status(&s.d.cfg(), &s.entry()).unwrap();
        assert_eq!((now.shown.syncs, now.leaving), (Syncs::Off, Leaving::StaysOff), "plugin {plugin}");
        s.d.activate();
        let back = games::remove_with(KEY, &removal_hands(plugin.then_some(&s.hands))).unwrap();
        assert_eq!((back, s.hands.now().app_enabled), (CloudBack::AsItWas, false), "plugin {plugin}");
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
    assert_eq!(s.save(), ELSEWHERE);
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
        assert_eq!((shown.now, shown.cloud_choices, shown.syncs), (Use::Backup, true, Syncs::SteamCloud), "wrapper {wrapper}");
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
        if back != row.what["leaves"] || on != (before || back == "on") {
            wrong.push(format!("{}: {back}, its switch {on}", row.name()));
        }
    }
    none_wrong(wrong);
}

/// The switch for every game is the user's: while it is off, the game's own
/// is turned on again where it is off for Ludonimbus's sake, and not touched
/// where it is on (also when whose sake it was off for can't be told). The
/// user is told of the one for every game each time.
#[test]
fn leaving_the_library_while_steam_cloud_is_off_for_every_game() {
    let (_one, tmp, _runner) = bench();
    for (own_on, noted) in [(false, true), (true, true), (true, false)] {
        let what = format!("its own on: {own_on}, noted: {noted}");
        let s = Stand::installed(tmp.path(), &Logged::default(), "syncedHere", true);
        s.bring("sync");
        s.hands.turned(|now| (now.app_enabled, now.account_enabled) = (own_on, false));
        s.said();
        if !noted {
            // As an older version took it over, and what Steam synced here can't be read.
            config::update(|c| {
                c.game_mut(KEY).unwrap().store.as_mut().unwrap().cloud_not_off();
                Ok(())
            })
            .unwrap();
            fs::write(steam::localconfig_path(&s.d.steam.root, ACCOUNT), b"\xff").unwrap();
        }
        assert_eq!(steamcloud::status(&s.d.cfg(), &s.entry()).unwrap().leaving, Leaving::AllOff, "{what}");
        s.d.activate();
        s.hands.calls();
        assert_eq!(games::remove_with(KEY, &removal_hands(Some(&s.hands))).unwrap(), CloudBack::AllOff, "{what}");
        let turned = s.hands.calls().iter().any(|c| c == "cloud true");
        assert_eq!((turned, s.hands.now().app_enabled), (!own_on, true), "{what}");
    }
}

/// While it can't be told whether Steam Cloud is off, no game is taken over,
/// alone or with all the others: both would sync it if it is on. Nothing
/// changes then.
#[test]
fn not_taken_over_while_it_cant_be_told_whether_steam_cloud_is_off() {
    let (_one, tmp, _runner) = bench();
    for game in ["syncedHere", "notSyncedHere"] {
        for at in ["backup", "none", "backupStale", "noneStale", "halfwayStale"] {
            let s = Stand::installed(tmp.path(), &Logged::default(), game, false);
            s.bring(at);
            if !at.ends_with("Stale") {
                fs::write(steam::sharedconfig_path(&s.d.steam.root, ACCOUNT), b"\xff").unwrap();
            }
            let now = || (serde_json::to_value(s.entry()).unwrap(), s.d.store.inner.paths());
            let before = now();
            for wrapper in [false, true] {
                let what = format!("{game}, {at}, wrapper {wrapper}");
                let e = steamcloud::take_over(&s.d.ctx(), s.key(), wrapper).unwrap_err();
                assert_eq!(Code::of(&e), Some(Code::SteamCloudOn), "{what}: {e:#}");
                // Every game that is backed up at once: none, for the same reason.
                match steamcloud::take_over_all(&s.d.ctx(), wrapper) {
                    Err(e) => assert_eq!(Code::of(&e), Some(Code::SteamCloudOn), "{what}, all: {e:#}"),
                    Ok(done) => assert!(done.is_empty() && !s.entry().auto_sync, "{what}: {done:?}"),
                }
                assert_eq!(now(), before, "{what}");
            }
        }
    }
}

/// Steam is closed before its launch options are changed (`wrapper`). A
/// plugin that said something a moment ago is gone with it then, and what
/// Steam wrote as it closed counts. Without the wrapper Steam may run on: what
/// its plugin says now counts, and Steam's files are from before.
#[test]
fn whether_a_plugin_or_steams_files_count_goes_by_steam_being_closed() {
    let (_one, tmp, _runner) = bench();
    for wrapper in [true, false] {
        for on in [false, true] {
            let s = Stand::installed(tmp.path(), &Logged::default(), "syncedHere", true);
            s.add();
            s.hands.turned(|now| now.app_enabled = wrapper != on);
            s.said();
            s.hands.turned(|now| now.app_enabled = wrapper == on);
            s.steam_writes();
            if !wrapper {
                s.d.steam.shared_written(Duration::from_secs(3600));
            }
            let taken = steamcloud::take_over(&s.d.ctx(), KEY, wrapper);
            let what = format!("wrapper {wrapper}, on: {on}");
            match on {
                true => assert_eq!(Code::of(&taken.unwrap_err()), Some(Code::SteamCloudOn), "{what}"),
                false => assert_eq!(taken.unwrap().store.unwrap().mode, StoreMode::Managed, "{what}"),
            }
        }
    }
}

/// A plugin that is there turns Steam Cloud on as the game is given back:
/// that is asked first, also while the plugin hasn't said yet how the game
/// stands.
#[test]
fn giving_back_through_a_plugin_that_hasnt_said_anything_is_asked_first() {
    let (_one, tmp, _runner) = bench();
    let s = Stand::installed(tmp.path(), &Logged::default(), "syncedHere", false);
    s.bring("syncStale");
    let turns_on = || {
        let now = steamcloud::status(&s.d.cfg(), &s.entry()).unwrap();
        assert_eq!(now.shown.syncs, Syncs::UploadsOnly);
        now.turns_on
    };
    assert!(!turns_on());
    plugin::pretend_connected(ACCOUNT, Some(Caps { cloud: true, ..Caps::default() }));
    assert!(turns_on());
}

/// What the game's page and the list of Steam's games say, what the next
/// sync does, whether its sync may be stopped, and what becomes of Steam
/// Cloud as it leaves the library are the same whatever Ludonimbus noted (an
/// older version noted nothing, or no time), a plugin says or said last, and
/// Steam's files say or can't. Nobody syncing a game never goes unsaid, in
/// the panels in Steam either; and while it can't be told who does, nothing
/// changes who keeps it.
fn whatever_is_known_page_list_and_sync_agree(part: usize) {
    let (_one, tmp, _runner) = bench();
    let switches = |s: &Stand| steam::sharedconfig_path(&s.d.steam.root, ACCOUNT);
    let settings = |s: &Stand| steam::localconfig_path(&s.d.steam.root, ACCOUNT);
    let off = |s: &Stand| GAME_OFF.replace(&format!("\"{APPID}\""), &format!("\"{}\"", s.appid()));
    let ago = Duration::from_secs(3600);
    let no_text = b"\xff";
    // Steam's files as they can be: written since anything was said, or
    // before.
    let files: [(&str, &dyn Fn(&Stand)); 14] = [
        ("on", &|_| ()),
        ("on, from before", &|s| s.d.steam.shared_written(ago)),
        ("off", &|s| s.d.steam.set_shared(&off(s))),
        ("off, from before", &|s| {
            s.d.steam.set_shared(&off(s));
            s.d.steam.shared_written(ago);
        }),
        ("off for every game", &|s| s.d.steam.set_shared(ALL_OFF)),
        ("no switches", &|s| fs::remove_file(switches(s)).unwrap()),
        ("the switches written halfway", &|s| fs::write(switches(s), "\"UserRoamingConfigStore\"\n{\n").unwrap()),
        ("off, the settings written halfway", &|s| {
            s.d.steam.set_shared(&off(s));
            fs::write(settings(s), "\"UserLocalConfigStore\"\n{\n").unwrap();
        }),
        ("on, the settings unreadable", &|s| fs::write(settings(s), no_text).unwrap()),
        ("no settings", &|s| fs::remove_file(settings(s)).unwrap()),
        ("on, what Steam knows of games is gone", &|s| fs::remove_file(appinfo(&s.d)).unwrap()),
        ("on, what Steam knows of games is cut off", &|s| fs::write(appinfo(&s.d), &fs::read(appinfo(&s.d)).unwrap()[..40]).unwrap()),
        ("both unreadable", &|s| [switches(s), settings(s)].into_iter().for_each(|f| fs::write(f, no_text).unwrap())),
        ("no Steam", &|s| s.steam_at("gone")),
    ];
    // What Ludonimbus noted: that Steam Cloud is off for its sake, and when
    // Steam last said so.
    let notes = [(false, false), (true, false), (true, true), (false, true)];
    let states = [(StoreMode::Backup, true), (StoreMode::Backup, false), (StoreMode::Managed, true), (StoreMode::Managed, false)];
    // No plugin ever, one that is gone and said this last, or one that polls.
    let heard = [None, Some((false, true)), Some((false, false)), Some((true, true)), Some((true, false))];
    let mut wrong = Vec::new();
    let mut given_back = 0;
    let mut seen = std::collections::BTreeSet::new();
    let cases: Vec<_> = files.iter().flat_map(|file| heard.map(|said| (file, said))).collect();
    for game in ["syncedHere", "notSyncedHere", "noSteamCloud"] {
        let s = Stand::installed(tmp.path(), &Logged::default(), game, false);
        s.add();
        let now = chrono::Utc::now();
        let kept = [switches(&s), settings(&s), appinfo(&s.d)].map(|f| (fs::read(&f).unwrap(), f));
        for ((file, change), said) in share(part, cases.iter().copied()) {
            if said.is_some() && game == "noSteamCloud" && file.starts_with("off") {
                // Steam offers no switch of its own for it.
                continue;
            }
            for (content, path) in &kept {
                fs::write(path, content).unwrap();
            }
            s.steam_at("Steam");
            s.d.steam.shared_written(Duration::ZERO);
            change(&s);
            let live = said.is_some_and(|(live, _)| live);
            plugin::pretend_connected(ACCOUNT, live.then_some(Caps { cloud: true, ..Caps::default() }));
            match said {
                None => drop(fs::remove_file(s.report())),
                Some((live, on)) => {
                    let at = now - chrono::Duration::seconds(60);
                    let report = AppReport { available: game != "noSteamCloud", app_enabled: on, at, ..s.hands.now() };
                    s.report_of(&report, if live { chrono::Utc::now() } else { at - chrono::Duration::days(1) });
                }
            }
            for (mode, auto_sync) in states {
                for (noted, time) in notes {
                    config::update(|c| {
                        let g = c.game_mut(s.key()).unwrap();
                        g.auto_sync = auto_sync;
                        let link = g.store.as_mut().unwrap();
                        (link.mode, link.cloud_turned_off) = (mode, noted);
                        link.cloud_turned_off_at = time.then(|| now - chrono::Duration::seconds(30));
                        Ok(())
                    })
                    .unwrap();
                    let name = format!("{game}, {file}, {said:?}, {mode:?} {auto_sync}, noted {noted} {time}");
                    let (cfg, as_it_was) = (s.d.cfg(), s.entry());
                    for w in disagree(&s, &mut seen) {
                        wrong.push(format!("{name}: {w}"));
                    }
                    if live || steamcloud::status(&cfg, &as_it_was).unwrap().first.none != Some(First::GiveBack) {
                        continue;
                    }
                    // Given back without a plugin, Steam's switch isn't touched: what is known of it stays.
                    s.d.activate();
                    games::update_game(s.key(), |g| {
                        *g = as_it_was.clone();
                        Ok(())
                    })
                    .unwrap();
                    let how = || {
                        let shown = steamcloud::status(&s.d.cfg(), &s.entry()).unwrap().shown;
                        (shown.cloud, shown.all_off, shown.unsure)
                    };
                    let before = how();
                    steamcloud::hand_back(&s.d.no_cloud(), s.key()).unwrap();
                    // Whether it has any can't be read: that isn't asked any
                    // more once it is known when it was off.
                    let not_asked = before.2 == Some(Unsure::CantRead) && how() == (before.0, before.1, Some(Unsure::NotWritten));
                    if how() != before && !not_asked {
                        wrong.push(format!("{name}: given back, Steam Cloud is said to be {:?}, not {before:?}", how()));
                    }
                    given_back += 1;
                }
            }
        }
    }
    none_wrong(wrong);
    assert_eq!(seen.len(), 9, "who syncs it: {seen:?}");
    assert!(given_back > 50, "{given_back} given back");
}

in_parts!(whatever_is_known_page_list_and_sync_agree);

/// What becomes of Steam Cloud as the game leaves the library, by what is
/// said of it before.
fn ends(leaving: Leaving) -> &'static [CloudBack] {
    match leaving {
        Leaving::AsItIs | Leaving::StaysOff => &[CloudBack::AsItWas],
        Leaving::TurnsOn => &[CloudBack::On],
        Leaving::TurnOn => &[CloudBack::Off],
        Leaving::LooksAgain | Leaving::MaybeOurs => &[CloudBack::Unsure],
        Leaving::AllOff => &[CloudBack::AllOff, CloudBack::AsItWas],
        Leaving::Look => &[CloudBack::Off, CloudBack::Unsure, CloudBack::AsItWas],
    }
}

/// Where the page, the list, the panels' note, the next sync, stopping its
/// sync, and taking it out of the library don't agree on a game as it is.
fn disagree(s: &Stand, seen: &mut std::collections::BTreeSet<String>) -> Vec<String> {
    let (cfg, game) = (s.d.cfg(), s.entry());
    let page = steamcloud::status(&cfg, &game).unwrap();
    let (shown, syncs) = (page.shown, page.shown.syncs);
    let mut wrong = Vec::new();
    let mut check = |what: &str, right: bool| {
        if !right {
            wrong.push(format!("{what}: {shown:?}, {:?}, {:?}", page.first, page.leaving));
        }
    };
    seen.insert(format!("{syncs:?}"));
    if steam::root(&cfg).is_some() {
        check("the list says something else", s.listed().shown == shown);
    }
    let managed = steamcloud::state(&game) == State::Managed;
    let somebody = matches!(syncs, Syncs::Ludonimbus | Syncs::SteamCloud);
    check("the panels", shown.note().is_none() == somebody);
    // Without a note they go by these two alone.
    let told = (shown.store(&game), game.auto_sync);
    check("the panels are told somebody else syncs it", !somebody || (told == ("managed", true)) == (syncs == Syncs::Ludonimbus) && told != ("managed", false));
    check("what else goes by it", Standing::load(&cfg).shown(&game) == Some(shown));
    let stops = steamcloud::may_stop_syncing(&cfg, &game).is_ok();
    check("stopping its sync is refused, and it isn't given back first", stops || page.first.none == Some(First::GiveBack));
    check("the core gives it back first, and the window doesn't", !steamcloud::gives_cloud_back(&cfg, &game) || page.first.none == Some(First::GiveBack));

    // As it leaves the library, a plugin that is there reads the switches as
    // it said they are. What it said before the game's was turned off isn't
    // so any more: they are as Steam's files say since, that one off if they
    // don't.
    let hands = page.plugin.is_some().then(|| {
        let hands = FakeHands::new(true);
        let mut now = plugin::fresh(ACCOUNT, s.appid()).unwrap();
        if now.on() && game.store.as_ref().unwrap().cloud_turned_off_at.is_some_and(|at| now.at < at) {
            (now.app_enabled, now.account_enabled) = (shown.cloud == steamcloud::Cloud::On, !shown.all_off);
        }
        *hands.now.lock().unwrap() = now;
        Arc::new(hands)
    });
    let back = steamcloud::cloud_back(&cfg, &game, &removal_hands(hands.as_ref()));
    let _ = config::update(|c| {
        *c.game_mut(s.key()).unwrap() = game.clone();
        Ok(())
    });
    check(&format!("Steam Cloud becomes {back:?}"), ends(page.leaving).contains(&back));

    // Nothing changes but by Steam Cloud being on: then also a hand-over that
    // stopped halfway is forgotten.
    let mut stays = game.clone();
    let link = stays.store.as_mut().unwrap();
    if link.mode == StoreMode::Backup && shown.cloud == steamcloud::Cloud::On {
        link.cloud_turned_off = false;
    }
    let found = steamcloud::recheck(&game).stands;
    let [stays, after] = [stays, s.entry()].map(|g| serde_json::to_value(g).unwrap());
    let finds = match found {
        Recheck::Off => !managed || syncs == Syncs::Ludonimbus,
        Recheck::On { noted } => noted && shown.cloud == steamcloud::Cloud::On,
        Recheck::CantTell(why) => shown.unsure == Some(why),
        Recheck::Gone => false,
    };
    check(&format!("the next sync finds {found:?}"), finds);
    let on_again = matches!(found, Recheck::On { .. });
    check("the next sync changes something else", on_again || stays == after);
    if on_again {
        let now = steamcloud::status(&s.d.cfg(), &s.entry()).unwrap();
        check("given back to Steam Cloud, which isn't said to sync it", now.shown.syncs == Syncs::SteamCloud);
    }
    wrong
}
