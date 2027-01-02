//! The small world: a few devices with one game, each with a data folder and
//! a save folder of its own in one temporary folder, a cloud in memory, and
//! what Steam's own cloud has. Real saves, a real Steam or a real cloud drive
//! are never touched.
//!
//! A device does what the programs do around a sync: the launch wrapper
//! before and after a game, the app's buttons and pages, the background
//! ([`Device::act`]).

use super::moments::{Happens, Link, Moments, ENDED};
use super::story::{Act, Group, Kind, Side, Story, When, Who};
use anyhow::Result;
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use ludonimbus_core::cloud::memory::Memory;
use ludonimbus_core::cloud::store::Store;
use ludonimbus_core::cloud::{self, Cloud, CloudGame};
use ludonimbus_core::cloudimport;
use ludonimbus_core::config::{self, AppConfig, CloudConfig, GameEntry};
use ludonimbus_core::discover::Found;
use ludonimbus_core::games::{self, FoundChoice};
use ludonimbus_core::played::Sitting;
use ludonimbus_core::snapshot::{SnapshotSummary, Trigger};
use ludonimbus_core::switch::{self, SaveKind};
use ludonimbus_core::sync::{self, Ctx, Gate, Outcome, Resolution, Seen, Status, StatusReport, Terms, WhoChanged};
use ludonimbus_core::{moment, paths, pause, saveplaces, state, steam, steamcloud, versions};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{read_to_string, Cursor};
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// The game on the Switch, and on Steam.
const TITLE: u64 = 0x0100_0000_00CD_E000;
const APPID: u32 = 1000;
const ACCOUNT: &str = "111111111";
const GAME: &str = "Sky Islands";
/// The Eden profile's UUID.
const EDEN_USER: [u8; 16] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];

// ------------------------------------------------------------------ the saves

/// The save that has the very files of this one: itself, unless it came out just
/// like another (`c5=a3`).
pub fn looks(save: &str) -> &str {
    save.split_once('=').map_or(save, |(_, other)| other)
}

/// The files a save consists of. Every third save has one more, so going from
/// one save to another also adds and removes files.
pub fn files_of(save: &str) -> &'static [&'static str] {
    let number: usize = looks(save).trim_start_matches(|c: char| !c.is_ascii_digit()).parse().unwrap_or_default();
    if number.is_multiple_of(3) {
        &["a.sav", "b.sav", "c.sav"]
    } else {
        &["a.sav", "b.sav"]
    }
}

/// What is in such a file.
pub fn text_of(save: &str, file: &str) -> String {
    format!("{}\n{file}\n", looks(save))
}

/// What is in a save folder.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Here {
    #[default]
    Nothing,
    /// A save, whole.
    One(String),
    /// Files of these saves, of none of them all or not only.
    Mix(BTreeSet<String>),
}

impl Here {
    /// What the files `of` a folder or a version are together, each with the
    /// save it belongs to.
    pub fn of(files: impl IntoIterator<Item = (String, String)>) -> Here {
        let mut saves: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for (save, file) in files {
            saves.entry(save).or_default().insert(file);
        }
        match saves.iter().next() {
            None => Here::Nothing,
            Some((save, files)) if saves.len() == 1 && files.iter().map(String::as_str).eq(files_of(save).iter().copied()) => Here::One(save.clone()),
            Some(_) => Here::Mix(saves.into_keys().collect()),
        }
    }

    pub fn saves(&self) -> Vec<String> {
        match self {
            Here::Nothing => vec![],
            Here::One(save) => vec![save.clone()],
            Here::Mix(saves) => saves.iter().cloned().collect(),
        }
    }
}

impl std::fmt::Display for Here {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Here::Nothing => f.write_str("nothing"),
            Here::One(save) => f.write_str(save),
            Here::Mix(saves) if saves.len() == 1 => write!(f, "only some files of {}", saves.first().unwrap()),
            Here::Mix(saves) => write!(f, "a mix of {}", saves.iter().cloned().collect::<Vec<_>>().join(" and ")),
        }
    }
}

fn write(path: &Path, bytes: impl AsRef<[u8]>) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

/// The game writes its saves into this folder.
fn save(folder: &Path, save: &str) {
    for old in fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "sav")) {
        fs::remove_file(old).unwrap();
    }
    for file in files_of(save) {
        write(&folder.join(file), text_of(save, file));
    }
}

/// Moves a folder, if it is there, to where nothing is.
fn put(from: &Path, to: &Path) {
    let _ = fs::remove_dir_all(to);
    if from.exists() {
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::rename(from, to).unwrap();
    }
}

// ------------------------------------------------------ what games are kept in

/// A portable Eden with one profile.
fn eden(dir: &Path) -> PathBuf {
    let exe = dir.join("eden.exe");
    write(&exe, b"exe");
    let user = dir.join("user");
    let mut profiles = vec![0u8; 0x650];
    profiles[0x10..0x20].copy_from_slice(&EDEN_USER);
    profiles[0x20..0x30].copy_from_slice(&EDEN_USER);
    write(&user.join("nand/system/save/8000000000000010/su/avators/profiles.dat"), &profiles);
    write(&user.join("config/qt-config.ini"), b"[System]\ncurrent_user=0\n");
    exe
}

/// A portable Ryujinx whose default profile has the game as save 1.
fn ryujinx(dir: &Path) -> PathBuf {
    let exe = dir.join("Ryujinx.exe");
    write(&exe, b"exe");
    let emu = dir.join("portable");
    let mut index = b"IMKV\0\0\0\0\x01\0\0\0IMEN\x40\0\0\0\x40\0\0\0".to_vec();
    let (mut key, mut value) = ([0u8; 0x40], [0u8; 0x40]);
    key[0..8].copy_from_slice(&TITLE.to_le_bytes());
    key[8..16].copy_from_slice(&1u64.to_le_bytes());
    key[0x20] = 1;
    value[0..8].copy_from_slice(&1u64.to_le_bytes());
    value[0x18] = 1;
    index.extend_from_slice(&key);
    index.extend_from_slice(&value);
    for n in ["0", "1"] {
        write(&emu.join(format!("bis/system/save/8000000000000000/{n}/imkvdb.arc")), &index);
        write(&emu.join(format!("bis/system/save/8000000000000000/{n}/lastPublishedId")), 1u64.to_le_bytes());
    }
    write(&emu.join("bis/user/save/0000000000000001/ExtraData0"), [0u8; 0x200]);
    write(&emu.join("system/Profiles.json"), br#"{"profiles":[],"last_opened":"00000000000000010000000000000000"}"#);
    exe
}

/// Blocks of a Steam settings file, one in the other, with `lines` in the
/// innermost.
fn vdf(blocks: &[&str], lines: &str) -> String {
    match blocks.split_first() {
        None => lines.to_string(),
        Some((first, rest)) => format!("\"{first}\"\n{{\n{}}}\n", vdf(rest, lines)),
    }
}

/// A Steam folder with the game installed, whose last sync with Steam's own
/// cloud is complete.
fn steam_folder(root: &Path) {
    let app = format!("\"appid\"\t\"{APPID}\"\n\"name\"\t\"{GAME}\"\n\"installdir\"\t\"{GAME}\"\n");
    write(&root.join(format!("steamapps/appmanifest_{APPID}.acf")), vdf(&["AppState"], &app));
    write(&root.join("steamapps/common").join(GAME).join("game.exe"), b"exe");
    let id = APPID.to_string();
    let apps = ["UserLocalConfigStore", "Software", "Valve", "Steam", "apps", &id];
    let game = format!("\"LastPlayed\"\t\"1700000000\"\n{}", vdf(&["cloud"], "\"last_sync_state\"\t\"synchronized\"\n"));
    write(&steam::localconfig_path(root, ACCOUNT), vdf(&apps, &game));
    fs::create_dir_all(root.join("config")).unwrap();
}

/// The game's own Steam Cloud switch, as Steam writes it down.
fn steam_switch(root: &Path, on: bool) {
    let id = APPID.to_string();
    let apps = ["UserRoamingConfigStore", "Software", "Valve", "Steam", "apps", &id];
    write(&steam::sharedconfig_path(root, ACCOUNT), vdf(&apps, &format!("\"CloudEnabled\"\t\"{}\"\n", on as u8)));
}

// ----------------------------------------------------------------- the devices

/// The question which saves to go on from, and what came of it.
#[derive(Debug, Clone)]
pub struct Asked {
    /// The saves here then, and the version shown as the cloud's.
    pub mine: Here,
    pub shown: String,
    /// What the user took: `None` when they left it at that.
    pub took: Option<Side>,
    /// What they are told of how the two came to differ.
    pub says: Option<WhoChanged>,
    /// What was done then; `None` when it came to no end.
    pub done: Option<Outcome>,
    /// The page showed that in an earlier step.
    pub before: bool,
}

/// What Steam did before a game started whose saves it keeps.
#[derive(Debug, Clone)]
pub enum Steam {
    /// It brought these saves.
    Brought(String),
    /// It had these, asked, and the user stayed with their own.
    Asked(String),
}

/// What came of an act.
#[derive(Debug, Clone, Default)]
pub struct Said {
    pub outcome: Option<Outcome>,
    pub asked: Vec<Asked>,
    pub page: Option<StatusReport>,
    /// What the user chose on the page was turned back, and the page still
    /// shows the same.
    pub for_nothing: bool,
    /// The saves the game wrote, and what was there before.
    pub played: Option<(String, Here)>,
    /// What was here once the user had done something by hand: deleted the
    /// saves, taken the card out or put it back, stopped a sync, or left them
    /// to Steam.
    pub by_hand: Option<Here>,
    pub stopped: Option<Stop>,
    pub steam: Option<Steam>,
    /// The launch wrapper started the game, and watches it from here on.
    pub starts: bool,
    /// It did so with none of its saves: the user leaves the cloud's where they
    /// are, and begins anew.
    pub begins_anew: bool,
    /// What the game left wasn't noted: something came right then.
    pub unnoted: bool,
    /// The saves restored ([`looks`]), and the id of the version they were in.
    pub restored: Option<String>,
    pub restored_id: Option<String>,
    pub error: Option<String>,
    /// The program ended before it was done.
    pub ended: bool,
    pub panicked: Option<String>,
    /// Nothing happened: there was nothing to do it to.
    pub idle: bool,
    /// Every moment there was, and the one where something happened.
    pub seen: Vec<(Group, When)>,
    pub came: Option<When>,
}

/// What the user wants of a sync that is under way.
#[derive(Debug, Clone)]
pub enum Stop {
    /// It leaves the saves here as they are: the game starts, or Steam keeps
    /// them from now on.
    Waiting,
    /// It does nothing more at all. These files were in the cloud by then.
    Syncing(BTreeSet<String>),
    /// It sends nothing more of what is in the folder the saves were in.
    There(BTreeSet<String>),
}

/// Where a device has the saves: the folder, and how the settings say it.
#[derive(Debug, Clone)]
struct Place {
    folder: PathBuf,
    patterns: Vec<String>,
}

/// What Steam's own cloud has of the game.
#[derive(Default)]
struct SteamCloud(Mutex<Option<String>>);

#[derive(Clone)]
pub struct Device {
    pub who: Who,
    /// Ludonimbus's data folder, and the one with the games, emulators and
    /// Steam.
    home: PathBuf,
    dir: PathBuf,
    /// What the game is here: its program, and where that keeps its saves.
    game: GameEntry,
    /// Where they are now.
    place: Arc<Mutex<Place>>,
    cloud: Arc<Memory>,
    scope: String,
    steam: Arc<SteamCloud>,
    /// What this device's Steam and Steam's cloud agreed on last.
    steam_base: Arc<Mutex<Option<String>>>,
    offline: Arc<AtomicBool>,
    /// The game that the launch wrapper started and watches, as long as it runs.
    sitting: Arc<Mutex<Option<Sitting>>>,
    /// The program ended during the sync after playing: the background sees
    /// that and does it.
    cut_short: Arc<AtomicBool>,
    /// Adding the game was cut short.
    half_added: Arc<AtomicBool>,
    /// The page that is open, and the saves here when it was made.
    page: Arc<Mutex<Option<(Here, StatusReport)>>>,
    /// To stop waiting for the sync that is under way.
    gate: Arc<Mutex<Option<Gate>>>,
    now: Arc<Mutex<Option<Arc<Now>>>>,
}

/// What a device was left with by the last act.
pub struct Now {
    pub saves: Here,
    /// What replacing the saves left beside them.
    pub beside: Vec<String>,
    pub state: state::GameState,
    /// The versions that wait here for the cloud: their ids and their files'
    /// hashes.
    pub waiting: Vec<(String, Vec<String>)>,
    pub config: AppConfig,
    /// The game in the library.
    pub entry: Option<GameEntry>,
}

impl Device {
    fn new(root: &Path, who: &Who, cloud: &Arc<Memory>, scope: &str, steam: &Arc<SteamCloud>, tidy: bool) -> Device {
        let (home, dir) = (root.join(format!("{}-home", who.name)), root.join(format!("{}-games", who.name)));
        fs::create_dir_all(&home).unwrap();
        let at = |dir: PathBuf| dir.to_string_lossy().into_owned();
        let on_switch = vec![format!("{{nxsave-{TITLE:016x}}}/**"), format!("{{nxdevice-{TITLE:016x}}}/**")];
        let (saves, game) = match who.kind {
            Kind::Switch => {
                let saves = dir.join("save");
                let roots = BTreeMap::from([(format!("nxsave-{TITLE:016x}"), at(saves.clone()))]);
                let own = GameEntry { key: who.key.clone(), name: GAME.into(), auto_sync: true, line: Some("switch-ann".into()), ..Default::default() };
                (saves, GameEntry { saves: vec![on_switch[0].clone()], roots, ..own })
            }
            Kind::Eden => {
                let exe = eden(&dir);
                let saves = switch::yuzu_save(&dir.join("user"), SaveKind::Account, TITLE).unwrap();
                (saves, GameEntry { adapter: Some("eden".into()), exe: Some(exe), saves: on_switch, ..Default::default() })
            }
            Kind::Ryujinx => {
                let exe = ryujinx(&dir);
                let saves = dir.join("portable/bis/user/save/0000000000000001/0");
                (saves, GameEntry { adapter: Some("ryujinx".into()), exe: Some(exe), saves: on_switch, ..Default::default() })
            }
            Kind::Pc => {
                let roots = BTreeMap::from([("data".to_string(), at(dir.join("Roaming")))]);
                (dir.join("Roaming").join(GAME), GameEntry { saves: vec![format!("{{data}}/{GAME}/**")], roots, ..Default::default() })
            }
            Kind::Snes9x => {
                let exe = dir.join("Snes9x/snes9x-x64.exe");
                write(&exe, b"exe");
                (dir.join("Snes9x/Saves"), GameEntry { exe: Some(exe), saves: vec!["{install}/Saves/**".into()], ..Default::default() })
            }
            Kind::Steam => {
                let user = dir.join("Steam/userdata").join(ACCOUNT);
                let game = GameEntry { saves: vec![format!("{{steamuser}}/{APPID}/remote/**")], ..Default::default() };
                (user.join(APPID.to_string()).join("remote"), game)
            }
            Kind::Epic => {
                let roots = BTreeMap::from([("steamuser".to_string(), at(dir.join("Epic")))]);
                let game = GameEntry { saves: vec![format!("{{steamuser}}/{APPID}/remote/**")], roots, ..Default::default() };
                (dir.join("Epic").join(APPID.to_string()).join("remote"), game)
            }
        };
        fs::create_dir_all(&saves).unwrap();
        let mut cfg = AppConfig::default();
        cfg.device.name = who.name.clone();
        // Which device's file is read first goes by the ids: not by one made
        // at random.
        cfg.device.id = format!("d-{:0>26}", who.name.to_lowercase());
        cfg.language = "en".into();
        // It has a cloud, which the one in memory stands for.
        cfg.cloud = CloudConfig::LocalFolder { path: root.join("cloud") };
        if tidy {
            cfg.retention.keep_recent = 1;
            cfg.retention.keep_daily_days = 0;
        }
        if who.kind == Kind::Steam {
            steam_folder(&dir.join("Steam"));
            cfg.steam.root = Some(dir.join("Steam"));
            cfg.steam.account = Some(ACCOUNT.into());
        }
        let device = Device {
            who: who.clone(),
            home,
            dir,
            place: Arc::new(Mutex::new(Place { folder: saves, patterns: game.saves.clone() })),
            game,
            cloud: cloud.clone(),
            scope: scope.to_string(),
            steam: steam.clone(),
            steam_base: Arc::default(),
            offline: Arc::default(),
            sitting: Arc::default(),
            cut_short: Arc::default(),
            half_added: Arc::default(),
            page: Arc::default(),
            gate: Arc::default(),
            now: Arc::default(),
        };
        device.here(|| {
            let settings = config::update(|c| {
                *c = cfg;
                Ok(())
            });
            settings.and_then(|_| device.add(None)).unwrap();
        });
        device
    }

    /// Adds the game to the library the way the app does: found here, or
    /// picked from the list of what the cloud has (`card`). The user says
    /// where the saves are; the id is the one the story gives it here, and of
    /// a game on a PC the title is known that it has in the database of games
    /// ([`GameEntry::ludusavi_title`]). That is what tells two devices that
    /// they have the same game, whatever its id is on each.
    fn add(&self, card: Option<&CloudGame>) -> Result<()> {
        let GameEntry { exe, adapter, .. } = self.game.clone();
        let saves = self.place.lock().unwrap().patterns.clone();
        let added = match (self.who.kind, card) {
            // The console's own program writes down itself what it has.
            (Kind::Switch, _) => config::update(|c| {
                c.games.push(self.game.clone());
                Ok(self.game.clone())
            })?,
            // Whether Steam's own cloud keeps its saves is asked of Steam.
            (Kind::Steam, _) => {
                let choice = FoundChoice { saves: saves.clone(), ..Default::default() };
                steamcloud::add_as(&config::load()?, ACCOUNT, APPID, choice, false, Some(&self.who.key))?
            }
            (_, Some(card)) => games::add_from_cloud(card, None, None, exe)?,
            (Kind::Eden | Kind::Ryujinx, None) => {
                let exe = exe.map(|e| e.to_string_lossy().into_owned());
                let found = Found { name: GAME.into(), source: "emulator".into(), exe, adapter, saves: saves.clone(), ..Default::default() };
                games::add_found(&found, FoundChoice::default())?
            }
            (Kind::Pc | Kind::Snes9x | Kind::Epic, None) => games::add_custom(GAME, exe, saves, None, None)?,
        };
        self.tells_of(&added.key)
    }

    /// What the user says of the game once it is added ([`Device::add`]).
    fn tells_of(&self, key: &str) -> Result<()> {
        let (saves, roots) = (self.place.lock().unwrap().patterns.clone(), self.game.roots.clone());
        games::update_game(key, |game| {
            (game.key, game.saves, game.roots) = (self.who.key.clone(), saves, roots);
            if matches!(self.who.kind, Kind::Pc | Kind::Steam | Kind::Epic) {
                game.ludusavi_title = Some(GAME.into());
            }
            Ok(())
        })?;
        Ok(())
    }

    /// Takes the game out of the library and adds it again ([`Device::add`]).
    fn add_again(&self, card: Option<&CloudGame>) -> Result<()> {
        // It has another id when adding it was cut short.
        for game in config::load()?.games {
            games::remove(&game.key)?;
        }
        self.add(card)
    }

    /// Runs `f` with this device's data folder.
    pub fn here<T>(&self, f: impl FnOnce() -> T) -> T {
        paths::with_data_dir(&self.home, f)
    }

    pub fn is_offline(&self) -> bool {
        self.offline.load(Ordering::SeqCst)
    }

    pub fn is_paused(&self) -> bool {
        self.here(pause::is_paused)
    }

    /// Its save folder.
    fn saves(&self) -> PathBuf {
        self.place.lock().unwrap().folder.clone()
    }

    /// The game that runs here was started so much earlier, and the launch wrapper
    /// that watches it since then goes on doing so.
    fn began_earlier(&self, time: Duration) {
        let mut sitting = self.sitting.lock().unwrap();
        let Some(sitting) = sitting.as_mut() else { return };
        sitting.since -= time;
        let key = &self.who.key;
        self.here(|| {
            let watched = state::game(key).watched.filter(|watched| watched.after.is_none());
            let Some(before) = watched.and_then(|watched| watched.before) else { return };
            sync::note_start_as(&self.now().entry.clone().unwrap(), sitting.since, &before);
            sync::note_looked(std::iter::once((key.as_str(), *sitting)));
        });
    }

    /// What is in its save folder. What a restore that was cut short left
    /// there under other names doesn't count: no game reads it.
    pub fn read(&self) -> Here {
        let folder = self.saves();
        let entries = fs::read_dir(&folder).into_iter().flatten().flatten();
        let saves = entries.filter(|e| e.file_name().to_string_lossy().ends_with(".sav"));
        Here::of(saves.map(|e| {
            let text = fs::read_to_string(e.path()).unwrap();
            let (save, file) = text.trim_end().split_once('\n').unwrap_or_else(|| panic!("what is this: {text:?}"));
            assert_eq!(e.file_name().to_string_lossy(), file, "in {}", folder.display());
            (save.to_string(), file.to_string())
        }))
    }

    /// What it is left with. Looked up once after an act: there are thousands
    /// of them, and on Windows that takes most of the time.
    pub fn now(&self) -> Arc<Now> {
        let look = || {
            let names = fs::read_dir(self.saves()).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned());
            let beside = names.filter(|name| !name.ends_with(".sav")).collect();
            let key = &self.who.key;
            let (state, waiting, config) = self.here(|| (state::game(key), sync::pending_metas(key), config::load().unwrap()));
            let waiting = waiting.into_iter().map(|m| (m.id, m.files.into_iter().map(|f| f.hash).collect())).collect();
            Arc::new(Now { saves: self.read(), beside, state, waiting, entry: config.game(key).cloned(), config })
        };
        self.now.lock().unwrap().get_or_insert_with(look).clone()
    }

    /// The files in the cloud now.
    fn in_cloud(&self) -> BTreeSet<String> {
        self.cloud.paths().into_iter().collect()
    }

    /// The card with the saves is out.
    pub fn is_out(&self) -> bool {
        self.dir.join("card").exists()
    }

    /// Does `act`; `plan`: what happens at one of its moments. Everything is
    /// looked at anew, as by a program that was just started.
    pub fn act(&self, act: &Act, plan: Option<(When, Happens)>) -> Said {
        // Adding the game was cut short: the user sees that it is gone and
        // does it over, or says the rest of it.
        if self.half_added.swap(false, Ordering::SeqCst) {
            let is_there = self.now().entry.is_some();
            self.here(|| if is_there { self.tells_of(&self.who.key) } else { self.add_again(None) }).unwrap();
        }
        self.now.lock().unwrap().take();
        let moments = Moments::new([&self.home, &self.dir, &self.saves()], &self.who.key, self.is_offline(), plan);
        let said = RefCell::new(Said::default());
        let watch = moments.clone();
        let done = panic::catch_unwind(AssertUnwindSafe(|| {
            self.here(|| moment::watch(move |what, file| watch.at_file(what, file), || self.does(act, &moments, &said)))
        }));
        let mut said = said.into_inner();
        match done {
            Ok(Ok(())) => {}
            Ok(Err(e)) => said.error = Some(format!("{e:#}")),
            Err(p) => match (p.downcast_ref::<&str>(), p.downcast_ref::<String>()) {
                (Some(&ENDED), _) => said.ended = true,
                (text, string) => said.panicked = Some(string.cloned().or(text.map(|t| t.to_string())).unwrap_or_default()),
            },
        }
        match act {
            Act::Exit => self.cut_short.store(said.ended, Ordering::SeqCst),
            Act::AddAgain | Act::Import => self.half_added.store(said.ended || said.error.is_some(), Ordering::SeqCst),
            _ => {}
        }
        // The launch wrapper is gone, and with it what only it saw.
        if *act == Act::Exit || said.ended {
            self.sitting.lock().unwrap().take();
            self.here(|| sync::note_looked(std::iter::empty()));
        }
        (said.seen, said.came) = (moments.seen(), moments.came());
        said
    }

    fn does(&self, act: &Act, moments: &Arc<Moments>, said: &RefCell<Said>) -> Result<()> {
        let key = &self.who.key;
        let open = || {
            let cfg = config::load()?;
            let link = Link { cloud: self.cloud.clone(), scope: self.scope.clone(), moments: moments.clone() };
            let cloud = Cloud::new(Box::new(link), &cfg.device.id, &cfg.device.name);
            let ctx = Ctx::with_cloud(cfg, cloud);
            let game = ctx.game(key)?;
            anyhow::Ok((ctx, game))
        };
        let idle = || {
            said.borrow_mut().idle = true;
            Ok(())
        };
        let came = |out: Outcome| {
            // What it says of a question that waits for the user now.
            if let Outcome::Conflict { cloud, who_changed, .. } = &out {
                let asked = Asked { mine: self.read(), shown: cloud.id.clone(), took: None, says: Some(*who_changed), done: None, before: false };
                said.borrow_mut().asked.push(asked);
            }
            said.borrow_mut().outcome = Some(out);
        };
        match act {
            Act::Play(name) => {
                said.borrow_mut().played = Some((name.clone(), self.read()));
                save(&self.saves(), name);
            }
            Act::Pick(name) => {
                // An emulator's saves are where that says, and a Steam game's
                // where Steam's own cloud looks for them.
                if self.who.kind != Kind::Pc {
                    return idle();
                }
                let (was, at) = (self.saves(), self.read());
                let folder = was.with_file_name(format!("{GAME} with {name}"));
                save(&folder, name);
                saveplaces::change(key, Some(&was), &folder)?;
                let patterns = config::load()?.require_game(key)?.saves.clone();
                *self.place.lock().unwrap() = Place { folder, patterns };
                // A card that is out comes back to where nobody looks.
                put(&self.dir.join("card"), &self.dir.join("a card from before"));
                let mut said = said.borrow_mut();
                said.played = Some((name.clone(), at));
                said.stopped = Some(Stop::There(self.in_cloud()));
            }
            Act::Bring(name) => {
                if self.is_out() || self.read() == Here::One(looks(name).to_string()) {
                    return idle();
                }
                save(&self.saves(), name);
                said.borrow_mut().by_hand = Some(self.read());
            }
            Act::Launch(side) => {
                let (ctx, game) = open()?;
                let starts = match () {
                    // Steam brings the saves of a game it keeps; no sync before
                    // it.
                    _ if game.backup_only() => {
                        said.borrow_mut().steam = self.steam_syncs();
                        true
                    }
                    _ if !game.auto_sync => {
                        said.borrow_mut().idle = true;
                        true
                    }
                    _ => self.sync(&ctx, &game, *side, Trigger::PreLaunch, said)?,
                };
                if starts {
                    let since = Utc::now();
                    *self.sitting.lock().unwrap() = Some(Sitting::new(since));
                    let read = said.borrow().outcome.as_ref().and_then(|out| out.saves_here(key));
                    match read {
                        Some(saves) => sync::note_start_as(&game, since, &saves),
                        None => sync::note_start(&game, since),
                    }
                    said.borrow_mut().starts = true;
                }
            }
            Act::Exit => {
                let (ctx, game) = open()?;
                let sitting = *self.sitting.lock().unwrap();
                sitting.iter().for_each(|sitting| moments.while_noting(|| sync::note_end(&game, sitting)));
                said.borrow_mut().unnoted = moments.came().is_some();
                if game.backup_only() {
                    self.steam_at_exit();
                }
                if !game.auto_sync {
                    return idle();
                }
                came(sync::sync(&ctx, &game, Resolution::Auto, Trigger::AutoExit)?);
            }
            Act::Sleep => {
                let (_, game) = open()?;
                let Some(sitting) = &mut *self.sitting.lock().unwrap() else { return idle() };
                sitting.slept(std::time::Duration::from_secs(3600));
                sync::note_looked(std::iter::once((key.as_str(), *sitting)));
                if game.backup_only() {
                    said.borrow_mut().steam = self.steam_syncs();
                }
            }
            Act::Sync(side) => {
                let (ctx, game) = open()?;
                self.sync(&ctx, &game, *side, Trigger::SyncNow, said)?;
            }
            Act::SyncAll => {
                let (ctx, game) = open()?;
                if !game.auto_sync {
                    return idle();
                }
                came(sync::upload(&ctx, &game)?);
                // What the app lists the game with then.
                let (ctx, game) = open()?;
                self.look(&ctx, &game, said);
            }
            Act::Background => {
                let (ctx, _) = open()?;
                if self.cut_short.swap(false, Ordering::SeqCst) {
                    sync::owe_passive(key)?;
                }
                if sync::is_owed(key) {
                    if let Some(out) = sync::finish_owed(&ctx, key)? {
                        came(out);
                    }
                }
                let cloud = ctx.cloud()?;
                if !sync::pending_metas(key).is_empty() && sync::flush_pending(cloud, key)? > 0 {
                    cloud.put_device(&cloud::device_info(&ctx.cfg))?;
                }
            }
            Act::Learn => {
                let (ctx, _) = open()?;
                versions::learn(&ctx.cfg, ctx.cloud()?)?;
            }
            Act::Look => {
                let (ctx, game) = open()?;
                self.look(&ctx, &game, said);
            }
            Act::Answer(side) => {
                let (ctx, game) = open()?;
                let Some((mine, page)) = self.page.lock().unwrap().take() else { return idle() };
                let asks = page.status == Status::Conflict;
                let older = matches!(page.status, Status::CloudNewer | Status::CanRestore | Status::SavesMissing);
                let Some(head) = page.head.filter(|_| asks || (older && *side == Side::Cloud)) else { return idle() };
                let seen = page.local_hash.map(|local| Seen { cloud: head.id.clone(), local });
                let shown = (page.status, head.id.clone(), seen.clone().map(|s| s.local));
                if asks {
                    said.borrow_mut().asked.push(Asked { mine, shown: head.id, took: Some(*side), says: page.who_changed, done: None, before: true });
                }
                let choice = match side {
                    Side::Cloud => Resolution::UseCloud(seen),
                    Side::Own => Resolution::UseLocal(seen),
                };
                let done = sync::sync(&ctx, &game, choice, Trigger::SyncNow)?;
                if matches!(done, Outcome::Changed { .. }) {
                    let now = sync::check(&ctx, &game);
                    said.borrow_mut().for_nothing = now.head.map(|h| (now.status, h.id, now.local_hash)) == Some(shown);
                }
                if let Some(asked) = said.borrow_mut().asked.last_mut() {
                    asked.done = Some(done.clone());
                }
                said.borrow_mut().outcome = Some(done);
            }
            Act::Keep => {
                let (ctx, game) = open()?;
                came(sync::backup_now(&ctx, &game, "kept")?);
            }
            Act::Checkpoint => {
                let (ctx, game) = open()?;
                if !game.auto_sync {
                    return idle();
                }
                sync::checkpoint(&ctx, &game, Terms { quiet: std::time::Duration::ZERO, largest: 1 << 30 }, None)?;
            }
            Act::Restore(save) => {
                let (ctx, game) = open()?;
                let Some(id) = version_of(ctx.cloud()?, key, save)? else { return idle() };
                said.borrow_mut().restored = Some(looks(save).to_string());
                said.borrow_mut().restored_id = Some(id.clone());
                came(sync::restore(&ctx, &game, &id)?);
            }
            Act::Delete | Act::CardOut | Act::CardIn => {
                let [card, under] = ["card", "under the card"].map(|name| self.dir.join(name));
                let saves = self.saves();
                match (act, self.is_out()) {
                    (Act::CardIn, true) => {
                        put(&saves, &under);
                        put(&card, &saves);
                    }
                    (Act::CardOut, false) => {
                        // An hour after it was written to.
                        let then = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
                        for file in fs::read_dir(&saves).into_iter().flatten().flatten().filter(|e| e.path().is_file()) {
                            fs::File::options().write(true).open(file.path())?.set_modified(then)?;
                        }
                        put(&saves, &card);
                        put(&under, &saves);
                    }
                    (Act::Delete, false) if saves.exists() => fs::remove_dir_all(&saves)?,
                    _ => return idle(),
                }
                said.borrow_mut().by_hand = Some(self.read());
            }
            Act::ByItself(on) => {
                games::update_game(key, |game| {
                    game.auto_sync = *on;
                    Ok(())
                })?;
                if !on {
                    let mut said = said.borrow_mut();
                    said.by_hand = Some(self.read());
                    said.stopped = Some(Stop::Syncing(self.in_cloud()));
                }
            }
            Act::Pause(on) => {
                if pause::is_paused() == *on {
                    return idle();
                }
                match on {
                    true => pause::pause().map(drop)?,
                    false => pause::resume().map(drop)?,
                }
            }
            // It can't be stopped while it replaces the saves: that is quick.
            Act::StopWaiting => {
                if !self.gate.lock().unwrap().as_ref().is_some_and(Gate::give_up) {
                    return idle();
                }
                let mut said = said.borrow_mut();
                said.by_hand = Some(self.read());
                said.stopped = Some(Stop::Waiting);
            }
            // A launch wrapper that watches the game would write it as well.
            Act::OldRelease => {
                let record = paths::state_file();
                if !record.exists() || self.sitting.lock().unwrap().is_some() {
                    return idle();
                }
                fs::write(&record, as_1_1_1_writes_it(&fs::read(&record)?)?)?;
            }
            Act::Offline => self.offline.store(true, Ordering::SeqCst),
            Act::Online => self.offline.store(false, Ordering::SeqCst),
            Act::AddAgain => {
                self.page.lock().unwrap().take();
                self.add_again(None)?;
            }
            Act::Import => {
                let (ctx, _) = open()?;
                let card = ctx.cloud()?.list_games()?.into_iter().find(|g| g.name == GAME);
                // Added so, a game has the id it has in the cloud, and here
                // every device keeps the one it has. Only the console's game
                // gets another in an emulator.
                let of_console = |c: &CloudGame| c.adapter.is_none() && games::switch_console(&c.saves);
                let fits = |c: &CloudGame| match self.who.kind {
                    Kind::Switch => false,
                    Kind::Eden | Kind::Ryujinx => c.key == *key || of_console(c),
                    _ => c.key == *key && !of_console(c),
                };
                let Some(card) = card.filter(fits) else { return idle() };
                self.add_again(Some(&card))?;
                // As `cloudimport` does: a look, and the cloud's saves where
                // nothing is in the way.
                let (ctx, game) = open()?;
                if game.backup_only() {
                    return Ok(());
                }
                let page = sync::check(&ctx, &game);
                sync::note_check(key, &page);
                if let Some(head) = page.head.as_ref().filter(|_| cloudimport::takeable(&page)) {
                    let seen = Seen { cloud: head.id.clone(), local: page.local_hash.clone().unwrap_or_default() };
                    came(sync::sync(&ctx, &game, Resolution::UseCloud(Some(seen)), Trigger::SyncNow)?);
                }
            }
            Act::ToSync => {
                let (ctx, game) = open()?;
                if self.who.kind != Kind::Steam || !game.backup_only() {
                    return idle();
                }
                steam_switch(&self.dir.join("Steam"), false);
                steamcloud::take_over(&ctx, key, true)?;
            }
            Act::ToBackup => {
                let (ctx, game) = open()?;
                if self.who.kind != Kind::Steam || game.backup_only() {
                    return idle();
                }
                steamcloud::hand_back(&ctx, key)?;
                steam_switch(&self.dir.join("Steam"), true);
                let mut said = said.borrow_mut();
                said.by_hand = Some(self.read());
                said.stopped = Some(Stop::Waiting);
            }
            Act::KeepApart(on) => config::update(|c| {
                c.independent_saves = *on;
                Ok(())
            })?,
            Act::Turn(kind, on) => {
                let (ctx, game) = open()?;
                let platform = match kind {
                    Kind::Eden => "emu:eden",
                    Kind::Ryujinx => "emu:ryujinx",
                    _ => "console:switch",
                };
                let row = versions::row(&ctx, &game)?;
                let Some(version) = row.versions.iter().find(|v| v.platform == platform && v.on != *on) else { return idle() };
                came(versions::turn(&ctx, &game, &version.id, *on)?);
            }
        }
        Ok(())
    }

    /// The game's page is made, or its line in the list, and stays open.
    fn look(&self, ctx: &Ctx, game: &GameEntry, said: &RefCell<Said>) {
        let here = self.read();
        let page = sync::check(ctx, game);
        sync::note_check(&self.who.key, &page);
        *self.page.lock().unwrap() = Some((here, page.clone()));
        said.borrow_mut().page = Some(page);
    }

    /// A sync that can ask which saves to go on from. The user answers for
    /// what they are shown; when that changed meanwhile, they are asked again.
    /// One they don't wait for asks nothing: the game has started. Before it
    /// starts they are asked until nothing is left to ask. Whether it starts:
    /// not when they left a question open.
    fn sync(&self, ctx: &Ctx, game: &GameEntry, side: Option<Side>, trigger: Trigger, said: &RefCell<Said>) -> Result<bool> {
        let plays = trigger == Trigger::PreLaunch;
        // Before a launch, once they chose, the game stays on its line.
        let sync = |choice: Resolution, asked: bool| {
            let gate = Gate::new();
            *self.gate.lock().unwrap() = Some(gate.clone());
            let done = match choice == Resolution::Auto && asked && plays {
                true => sync::sync_again(ctx, game, &gate),
                false => sync::sync_with(ctx, game, choice, trigger, &gate),
            };
            self.gate.lock().unwrap().take();
            anyhow::Ok((done?, !gate.given_up()))
        };
        let (mut out, mut waits) = sync(Resolution::Auto, false)?;
        for nth in 0..8 {
            // What the user chose was done right before.
            if nth == 0 || !matches!(out, Outcome::UpToDate) {
                said.borrow_mut().outcome = Some(out.clone());
            }
            let Outcome::Conflict { cloud, local_files, local_hash, who_changed, .. } = &out else { return Ok(true) };
            if !waits {
                return Ok(true);
            }
            // With none here there is nothing of their own to go on with: the
            // game starts anew, and a page only has the cloud's.
            let without = *local_files == 0 && side == Some(Side::Own);
            let took = side.filter(|_| !without);
            said.borrow_mut().asked.push(Asked { mine: self.read(), shown: cloud.id.clone(), took, says: Some(*who_changed), done: None, before: false });
            let seen = Some(Seen { cloud: cloud.id.clone(), local: local_hash.clone() });
            let choice = match took {
                None if without && plays => {
                    sync::play_without(&self.who.key)?;
                    said.borrow_mut().begins_anew = true;
                    return Ok(true);
                }
                None => return Ok(false),
                Some(Side::Cloud) => Resolution::UseCloud(seen),
                Some(Side::Own) => Resolution::UseLocal(seen),
            };
            let (done, waited) = sync(choice, true)?;
            if let Some(asked) = said.borrow_mut().asked.last_mut() {
                asked.done = Some(done.clone());
            }
            said.borrow_mut().outcome = Some(done.clone());
            let changed = matches!(done, Outcome::Changed { .. });
            let is_done = !changed && !matches!(done, Outcome::Offline { .. } | Outcome::Queued { .. });
            if !waited || !(changed || (is_done && plays)) {
                return Ok(true);
            }
            (out, waits) = sync(Resolution::Auto, true)?;
        }
        Ok(true)
    }

    /// Steam syncs before the game starts, and when the device slept in the middle
    /// of it. What another device played comes; what was played here since goes up.
    /// When there is both, Steam asks, and here the user stays with their own.
    fn steam_syncs(&self) -> Option<Steam> {
        if self.is_offline() {
            return None;
        }
        let (mut cloud, mut base) = (self.steam.0.lock().unwrap(), self.steam_base.lock().unwrap());
        let did = match (self.read(), cloud.clone()) {
            (Here::One(here), Some(has)) if here == has => None,
            (Here::One(here), Some(has)) if base.as_ref() != Some(&here) => {
                let asked = base.as_ref() != Some(&has);
                *cloud = Some(here);
                asked.then_some(Steam::Asked(has))
            }
            (Here::One(here), None) => {
                *cloud = Some(here);
                None
            }
            (Here::Nothing | Here::One(_), Some(has)) => {
                save(&self.saves(), &has);
                Some(Steam::Brought(has))
            }
            _ => return None,
        };
        *base = cloud.clone();
        did
    }

    /// Steam uploads what the game wrote, unless its cloud has something else
    /// by now: it asks before the next start.
    fn steam_at_exit(&self) {
        if self.is_offline() {
            return;
        }
        let (mut cloud, mut base) = (self.steam.0.lock().unwrap(), self.steam_base.lock().unwrap());
        if let Here::One(here) = self.read() {
            if *cloud == *base || cloud.as_ref() == Some(&here) {
                *cloud = Some(here);
                *base = cloud.clone();
            }
        }
    }
}

/// What Ludonimbus 1.1.1 knows of a game's record (`state.json`), and of an open
/// question in it. What else is there, it doesn't write back.
const KNOWN_TO_1_1_1: [&str; 22] = [
    "lastSyncedId",
    "lastSyncedHash",
    "lastSyncAt",
    "lastSyncedDevice",
    "lastSyncedVv",
    "counter",
    "line",
    "auto",
    "cleanedAt",
    "madePlaying",
    "conflict",
    "lastError",
    "pending",
    "cloudDefUploaded",
    "lastCheck",
    "artPushed",
    "artPulled",
    "artCheckedAt",
    "artAuto",
    "newerDismissed",
    "replaced",
    "unsent",
];
const KNOWN_OF_A_QUESTION: [&str; 7] = ["cloudId", "cloudDevice", "cloudCreatedAt", "localHash", "detectedAt", "candidates", "localIsCandidate"];

fn as_1_1_1_writes_it(record: &[u8]) -> Result<Vec<u8>> {
    let mut record: Value = serde_json::from_slice(record)?;
    for game in record["games"].as_object_mut().into_iter().flat_map(|games| games.values_mut()).filter_map(Value::as_object_mut) {
        game.retain(|name, _| KNOWN_TO_1_1_1.contains(&name.as_str()));
        if let Some(question) = game.get_mut("conflict").and_then(Value::as_object_mut) {
            question.retain(|name, _| KNOWN_OF_A_QUESTION.contains(&name.as_str()));
        }
    }
    Ok(serde_json::to_vec_pretty(&record)?)
}

/// The launch wrapper, which a game is only handed over to when it is there.
/// Every world has the same: a variable of the whole program says where it is.
fn runner() {
    static THERE: OnceLock<()> = OnceLock::new();
    THERE.get_or_init(|| {
        let exe = Path::new(env!("CARGO_TARGET_TMPDIR")).join("sync_checks/ludonimbus-run.exe");
        write(&exe, b"exe");
        std::env::set_var("LUDONIMBUS_RUNNER", exe);
    });
}

/// The newest version on the game's line with this save.
fn version_of(cloud: &Cloud, key: &str, save: &str) -> Result<Option<String>> {
    let mut hashes: Vec<String> = files_of(save).iter().map(|f| hash(&text_of(save, f))).collect();
    hashes.sort();
    let mut all: Vec<SnapshotSummary> = cloud.list_snapshots(key)?;
    all.sort_by_key(|version| std::cmp::Reverse(version.created_at));
    for version in all {
        let mut files: Vec<String> = cloud.get_meta(key, &version.id)?.files.into_iter().map(|f| f.hash).collect();
        files.sort();
        if files == hashes {
            return Ok(Some(version.id));
        }
    }
    Ok(None)
}

pub fn hash(text: &str) -> String {
    blake3::hash(text.as_bytes()).to_hex().to_string()
}

// ------------------------------------------------------------------- the world

pub struct World {
    pub cloud: Arc<Memory>,
    pub devices: Vec<Device>,
    /// Old versions are let go soon.
    pub tidy: bool,
    _dir: tempfile::TempDir,
}

/// Where the worlds are: in memory where the system has a folder there. They
/// are thousands of small files, each written with a flush.
fn folder() -> tempfile::TempDir {
    let shm = Path::new("/dev/shm");
    if shm.is_dir() {
        if let Ok(dir) = tempfile::Builder::new().prefix("sync-checks").tempdir_in(shm) {
            return dir;
        }
    }
    tempfile::tempdir().unwrap()
}

/// What the cloud has in it once another game was synced with it.
fn used_cloud() -> &'static Vec<(String, Vec<u8>)> {
    static FILES: OnceLock<Vec<(String, Vec<u8>)>> = OnceLock::new();
    FILES.get_or_init(|| {
        let who = Who { name: "Other".into(), kind: Kind::Pc, key: "other".into(), synced: false };
        let world = World::new(&Story { devices: vec![who], new_cloud: true, ..Story::default() });
        let other = &world.devices[0];
        let another = other.here(|| {
            games::update_game("other", |game| {
                (game.name, game.ludusavi_title) = ("Another Game".into(), Some("Another Game".into()));
                Ok(())
            })
        });
        another.unwrap();
        other.act(&Act::Play("o1".into()), None);
        let said = other.act(&Act::Exit, None);
        assert!(matches!(said.outcome, Some(Outcome::Uploaded { .. })), "{said:?}");
        world.cloud.paths().into_iter().map(|path| (path.clone(), world.cloud.peek(&path).unwrap())).collect()
    })
}

impl World {
    pub fn new(story: &Story) -> World {
        if !cfg!(debug_assertions) {
            panic!("only a debug build has moments and a data folder for each device");
        }
        runner();
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let scope = format!("small-world-{}", COUNT.fetch_add(1, Ordering::SeqCst));
        let (dir, cloud, steam) = (folder(), Arc::new(Memory::new()), Arc::default());
        if !story.new_cloud {
            used_cloud().iter().for_each(|(path, data)| cloud.put(path, data));
        }
        let devices: Vec<Device> = story.devices.iter().map(|who| Device::new(dir.path(), who, &cloud, &scope, &steam, story.tidy)).collect();
        for device in devices.iter().filter(|d| d.who.synced) {
            let said = device.act(&Act::ToSync, None);
            assert!(said.error.is_none() && !said.idle, "{said:?}");
        }
        World { cloud, devices, tidy: story.tidy, _dir: dir }
    }

    /// So many days go by, and the copies of lists that the cloud and the
    /// devices keep are made anew.
    pub fn days(&self, days: i64) {
        self.pass(Duration::days(days));
        for path in self.cloud.paths().into_iter().filter(|p| p.ends_with("/index.json")) {
            self.cloud.remove(&path).unwrap();
        }
        for device in &self.devices {
            // The version it is at is no copy of a list.
            let lists = fs::read_dir(device.home.join("lines")).into_iter().flatten().flatten().map(|e| e.path());
            lists.filter(|p| !p.to_string_lossy().ends_with(".base.json")).for_each(|p| fs::remove_file(p).unwrap());
        }
    }

    /// So much time goes by: every time in the cloud, in what the devices
    /// remember and of their files is that much longer ago. So is the start of a
    /// game that runs.
    pub fn pass(&self, time: Duration) {
        for path in self.cloud.paths().into_iter().filter(|p| p.ends_with(".json")) {
            if let Some(older) = earlier(&self.cloud.peek(&path).unwrap(), time) {
                self.cloud.put(&path, &older);
            }
        }
        let files = |dir: &Path| walkdir::WalkDir::new(dir).into_iter().flatten().filter(|e| e.file_type().is_file()).map(|e| e.into_path());
        for device in &self.devices {
            for path in files(&device.home).filter(|p| p.extension().is_some_and(|ext| ext == "json")) {
                if let Some(older) = earlier(&fs::read(&path).unwrap(), time) {
                    fs::write(&path, older).unwrap();
                }
            }
            for path in files(&device.dir) {
                let file = fs::File::options().write(true).open(path).unwrap();
                let written = file.metadata().unwrap().modified().unwrap();
                file.set_modified(written - time.to_std().unwrap()).unwrap();
            }
            device.began_earlier(time);
        }
    }

    /// The files in a pack of the cloud, with the hash of what is in them.
    pub fn in_pack(&self, path: &str) -> BTreeMap<String, String> {
        let mut zip = zip::ZipArchive::new(Cursor::new(self.cloud.peek(path).unwrap())).unwrap();
        let mut files = BTreeMap::new();
        for n in 0..zip.len() {
            let file = zip.by_index(n).unwrap();
            let Some(name) = file.name().strip_prefix("files/").map(str::to_string) else { continue };
            files.insert(name, hash(&read_to_string(file).unwrap()));
        }
        files
    }
}

/// These JSON bytes with every time in them so much earlier; `None` for
/// others.
fn earlier(bytes: &[u8], time: Duration) -> Option<Vec<u8>> {
    let mut value: Value = serde_json::from_slice(bytes).ok()?;
    set_back(&mut value, time);
    serde_json::to_vec(&value).ok()
}

fn set_back(value: &mut Value, time: Duration) {
    match value {
        Value::String(text) => {
            if let Ok(at) = DateTime::parse_from_rfc3339(text) {
                *text = (at.with_timezone(&Utc) - time).to_rfc3339_opts(SecondsFormat::AutoSi, true);
            }
        }
        Value::Array(all) => all.iter_mut().for_each(|v| set_back(v, time)),
        Value::Object(all) => all.iter_mut().for_each(|(name, value)| match value.as_i64().filter(|_| name == "mtime") {
            Some(at) => *value = (at - time.num_seconds()).into(),
            None => set_back(value, time),
        }),
        _ => {}
    }
}
