//! One act of a device that still has Ludonimbus 1.1.1, on the data folder in
//! `LUDONIMBUS_HOME`. The core is the one that was released; what the launch
//! wrapper, the app and the background of that version do with it around a
//! sync is written here as it was then, and stays so. It is much of what
//! `../../world.rs` has for today's.
//!
//! The checks start it anew for every act, tell it what to do in its first
//! line, and stand in for the cloud, for Steam and for the user ([`talk`]).
//! 1.1.1 asks Ludusavi for the saves of a game it has the title of: that is
//! this program again ([`ludusavi`]).

#[path = "../../talk.rs"]
mod talk;

use anyhow::{anyhow, bail, Result};
use chrono::DateTime;
use ludonimbus_core::cloud::store::{Entry, Store};
use ludonimbus_core::cloud::{self, Cloud, CloudGame, Unavailable};
use ludonimbus_core::cloudimport;
use ludonimbus_core::config::{self, GameEntry};
use ludonimbus_core::discover::Found;
use ludonimbus_core::games::{self, FoundChoice};
use ludonimbus_core::join::{self, Fit};
use ludonimbus_core::pause;
use ludonimbus_core::snapshot::{SnapshotSummary, Trigger};
use ludonimbus_core::steamcloud;
use ludonimbus_core::sync::{self, Ctx, LineChoice, Outcome, Resolution, Seen, Status, StatusReport, Terms};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{stdin, stdout, Write};
use std::path::Path;
use talk::{Do, Game, Hears, Order, Says, Settings, Takes};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let [_, config, dir, .., title] = &args[..] {
        assert_eq!(config, "--config");
        return ludusavi(Path::new(dir), title);
    }
    let order: Order = serde_json::from_str(&heard()).expect("an order");
    if let Err(e) = does(&order) {
        say(Says::Failed(format!("{e:#}")));
    }
}

/// Ludusavi, which has a folder of its own in the data folder: the files in the
/// save folder, which the checks wrote down there.
fn ludusavi(dir: &Path, title: &str) {
    let folder = std::fs::read_to_string(dir.join(talk::SAVES)).unwrap_or_default();
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path().to_string_lossy().into_owned());
    let files: BTreeMap<String, Value> = files.map(|file| (file, json!({}))).collect();
    println!("{}", json!({ "games": { title: { "files": files } } }));
}

/// The next line. When the checks are gone there is nothing left to do.
fn heard() -> String {
    let mut line = String::new();
    if stdin().read_line(&mut line).unwrap_or(0) == 0 {
        std::process::exit(1);
    }
    line
}

fn say(what: Says) -> Hears {
    let mut out = stdout();
    writeln!(out, "{}", serde_json::to_string(&what).unwrap()).and_then(|()| out.flush()).unwrap_or_else(|_| std::process::exit(1));
    serde_json::from_str(&heard()).expect("an answer")
}

fn value(of: &impl Serialize) -> Value {
    serde_json::to_value(of).unwrap()
}

/// The cloud: every request is the checks' to answer.
struct Line {
    scope: String,
}

/// Asks the cloud.
fn ask(what: Says) -> Result<Hears> {
    match say(what) {
        Hears::Away => Err(Unavailable("out of reach".into()).into()),
        Hears::Refused => Err(anyhow!("the cloud refuses it")),
        heard => Ok(heard),
    }
}

impl Store for Line {
    fn kind(&self) -> &'static str {
        "memory"
    }
    fn label(&self) -> String {
        "memory".to_string()
    }
    fn check(&self) -> Result<()> {
        ask(Says::Check).map(drop)
    }
    fn list(&self, dir: &str) -> Result<Vec<Entry>> {
        let Hears::Files(files) = ask(Says::List(dir.into()))? else { bail!("a list of files") };
        let modified = |at: Option<String>| at.and_then(|at| DateTime::parse_from_rfc3339(&at).ok()).map(|at| at.to_utc());
        Ok(files.into_iter().map(|f| Entry { name: f.name, is_dir: f.is_dir, size: f.size, tag: f.tag, modified: modified(f.modified) }).collect())
    }
    fn read(&self, path: &str) -> Result<Option<Vec<u8>>> {
        let Hears::Text(text) = ask(Says::Read(path.into()))? else { bail!("what is in the file") };
        Ok(text.map(String::into_bytes))
    }
    fn download(&self, path: &str, dest: &Path) -> Result<()> {
        ask(Says::Get(path.into(), dest.into())).map(drop)
    }
    fn write(&self, path: &str, data: &[u8]) -> Result<()> {
        ask(Says::Write(path.into(), String::from_utf8(data.to_vec())?)).map(drop)
    }
    fn upload(&self, path: &str, src: &Path) -> Result<()> {
        ask(Says::Put(path.into(), src.into())).map(drop)
    }
    fn remove(&self, path: &str) -> Result<()> {
        ask(Says::Remove(path.into())).map(drop)
    }
    fn cache_scope(&self) -> Option<String> {
        Some(self.scope.clone())
    }
}

/// What a sync that asks nobody came to.
fn came(out: Outcome) {
    if let Outcome::Conflict { cloud, .. } = &out {
        say(Says::Asks(cloud.id.clone(), None, false));
    }
    say(Says::Came(value(&out)));
}

fn idle() -> Result<()> {
    say(Says::Idle);
    Ok(())
}

fn choice(takes: Takes, seen: Option<Seen>) -> Resolution {
    match takes {
        Takes::Cloud => Resolution::UseCloud(seen),
        Takes::Own => Resolution::UseLocal(seen),
    }
}

fn does(order: &Order) -> Result<()> {
    let here = &order.game;
    let key = &here.key;
    let open = || {
        let cfg = config::load()?;
        let cloud = Cloud::new(Box::new(Line { scope: order.scope.clone() }), &cfg.device.id, &cfg.device.name);
        let ctx = Ctx::with_cloud(cfg, cloud);
        let game = ctx.game(key)?;
        anyhow::Ok((ctx, game))
    };
    match &order.act {
        Do::SetUp(settings) => set_up(here, settings)?,
        Do::Launch(takes) => {
            let (ctx, game) = open()?;
            // Steam brings the saves of a game it keeps; no sync before it.
            if game.backup_only() {
                say(Says::SteamBefore);
                return Ok(());
            }
            if !game.auto_sync {
                return idle();
            }
            sync_asking(&ctx, &game, *takes, Trigger::PreLaunch)?;
        }
        Do::Exit => {
            let (ctx, game) = open()?;
            if game.backup_only() {
                say(Says::SteamAfter);
            }
            if !game.auto_sync {
                return idle();
            }
            came(sync::sync(&ctx, &game, Resolution::Auto, Trigger::AutoExit)?);
        }
        Do::Sync(takes) => {
            let (ctx, game) = open()?;
            sync_asking(&ctx, &game, *takes, Trigger::SyncNow)?;
        }
        Do::SyncAll => {
            let (ctx, game) = open()?;
            if !game.auto_sync {
                return idle();
            }
            came(sync::upload(&ctx, &game)?);
            let (ctx, game) = open()?;
            look(&ctx, &game);
        }
        Do::Background(cut_short) => {
            let (ctx, _) = open()?;
            if *cut_short {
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
        Do::Look => {
            let (ctx, game) = open()?;
            look(&ctx, &game);
        }
        Do::Answer(takes, page) => {
            let (ctx, game) = open()?;
            let page: StatusReport = serde_json::from_value(page.clone())?;
            let asks = page.status == Status::Conflict;
            let older = matches!(page.status, Status::CloudNewer | Status::CanRestore | Status::SavesMissing);
            let Some(head) = page.head.filter(|_| asks || (older && *takes == Takes::Cloud)) else { return idle() };
            let seen = page.local_hash.map(|local| Seen { cloud: head.id.clone(), local });
            if asks {
                say(Says::Asks(head.id, Some(*takes), true));
            }
            let done = sync::sync(&ctx, &game, choice(*takes, seen), Trigger::SyncNow)?;
            if asks {
                say(Says::Did(value(&done)));
            }
            say(Says::Came(value(&done)));
        }
        Do::Keep => {
            let (ctx, game) = open()?;
            came(sync::backup_now(&ctx, &game, "kept")?);
        }
        Do::Checkpoint => {
            let (ctx, game) = open()?;
            if !game.auto_sync {
                return idle();
            }
            sync::checkpoint(&ctx, &game, Terms { quiet: std::time::Duration::ZERO, largest: 1 << 30 }, None)?;
        }
        Do::Restore(save, files) => {
            let (ctx, game) = open()?;
            let Some(id) = version_with(ctx.cloud()?, key, files)? else { return idle() };
            say(Says::Restores(save.clone()));
            came(sync::restore(&ctx, &game, &id)?);
        }
        Do::AddAgain => add_again(here, None)?,
        Do::Import => {
            let (ctx, _) = open()?;
            let card = ctx.cloud()?.list_games()?.into_iter().find(|g| g.name == here.name);
            let of_console = |c: &CloudGame| c.adapter.is_none() && games::switch_console(&c.saves);
            let fits = |c: &CloudGame| match here.kind.as_str() {
                "Switch" => false,
                "Eden" | "Ryujinx" => c.key == *key || of_console(c),
                _ => c.key == *key && !of_console(c),
            };
            let Some(card) = card.filter(fits) else { return idle() };
            add_again(here, Some(&card))?;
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
        Do::ToSync => {
            let (ctx, game) = open()?;
            if here.kind != "Steam" || !game.backup_only() {
                return idle();
            }
            say(Says::SteamCloud(false));
            steamcloud::take_over(&ctx, key, true)?;
        }
        Do::ToBackup => {
            let (ctx, game) = open()?;
            if here.kind != "Steam" || game.backup_only() {
                return idle();
            }
            steamcloud::hand_back(&ctx, key)?;
            say(Says::SteamCloud(true));
        }
        Do::KeepApart(on) => config::update(|c| {
            c.independent_saves = *on;
            Ok(())
        })?,
        Do::ByItself(on) => {
            games::update_game(key, |game| {
                game.auto_sync = *on;
                Ok(())
            })?;
        }
        Do::Pause(on) => match (*on, pause::is_paused()) {
            (true, false) => pause::pause().map(drop)?,
            (false, true) => pause::resume().map(drop)?,
            _ => return idle(),
        },
        Do::Share(kind, on) => {
            let (ctx, game) = open()?;
            // Nothing is shared with another version before the user says so:
            // the game follows the line of the console, or its own shares the
            // one of the other emulator.
            let out = match (kind.as_str(), *on) {
                ("Switch", on) => {
                    let line = sync::lines(&ctx, &game)?.into_iter().find(|line| line.id.starts_with("switch-") && line.current != on);
                    let Some(line) = line else { return idle() };
                    sync::use_line(&ctx, &game, if on { LineChoice::Follow { line: line.id } } else { LineChoice::Shared })?
                }
                (_, true) => {
                    let platform = format!("emu:{}", kind.to_lowercase());
                    let offer = join::suggestion(&ctx, &game)?.filter(|offer| offer.fit == Fit::Ready && offer.platform == platform);
                    let Some(offer) = offer else { return idle() };
                    join::accept(&ctx, &game, &offer)?
                }
                (_, false) if game.bind.is_empty() => return idle(),
                (_, false) => join::leave(&ctx, &game)?,
            };
            came(out);
        }
    }
    Ok(())
}

fn set_up(here: &Game, settings: &Settings) -> Result<()> {
    config::update(|c| {
        c.device.id = settings.id.clone();
        c.device.name = settings.name.clone();
        c.language = "en".into();
        if settings.tidy {
            c.retention.keep_recent = 1;
            c.retention.keep_daily_days = 0;
        }
        if let Some(steam) = &settings.steam {
            c.steam.root = Some(steam.clone());
            c.steam.account = Some(here.account.clone());
        }
        Ok(())
    })?;
    add(here, None)
}

/// Adds the game to the library the way the app does.
fn add(here: &Game, card: Option<&CloudGame>) -> Result<()> {
    let exe = here.exe.clone();
    // Of a game with a title there Ludusavi knows where the saves are.
    let title = matches!(here.kind.as_str(), "Pc" | "Steam").then(|| here.name.clone());
    let (saves, known) = if title.is_some() { (vec![], here.saves.clone()) } else { (here.saves.clone(), vec![]) };
    let added = match (here.kind.as_str(), card) {
        ("Switch", _) => config::update(|c| {
            let (key, name, line) = (here.key.clone(), here.name.clone(), Some("switch-ann".into()));
            c.games.push(GameEntry { key, name, auto_sync: true, line, ..Default::default() });
            Ok(c.games[c.games.len() - 1].clone())
        })?,
        ("Steam", _) => {
            let choice = FoundChoice { ludusavi_title: title.clone(), ..Default::default() };
            steamcloud::add_as(&config::load()?, &here.account, here.appid, choice, false, Some(&here.key))?
        }
        (_, Some(card)) => games::add_from_cloud(card, None, None, exe)?,
        ("Eden" | "Ryujinx", None) => {
            let exe = exe.map(|e| e.to_string_lossy().into_owned());
            let found =
                Found { name: here.name.clone(), source: "emulator".into(), exe, adapter: here.adapter.clone(), saves: saves.clone(), ..Default::default() };
            games::add_found(&found, FoundChoice::default())?
        }
        _ => games::add_custom(&here.name, exe, saves.clone(), title.clone(), None)?,
    };
    games::update_game(&added.key, |game| {
        (game.key, game.roots) = (here.key.clone(), here.roots.clone());
        (game.saves, game.ludusavi_title, game.ludusavi_saves) = (saves, title, known);
        Ok(())
    })?;
    Ok(())
}

fn add_again(here: &Game, card: Option<&CloudGame>) -> Result<()> {
    for game in config::load()?.games {
        games::remove(&game.key)?;
    }
    add(here, card)
}

fn look(ctx: &Ctx, game: &GameEntry) {
    say(Says::Looks);
    let page = sync::check(ctx, game);
    sync::note_check(&game.key, &page);
    say(Says::Page(value(&page)));
}

/// A sync that can ask which saves to go on from. When what they were shown
/// changed meanwhile, they are asked again.
fn sync_asking(ctx: &Ctx, game: &GameEntry, takes: Option<Takes>, trigger: Trigger) -> Result<()> {
    let mut out = sync::sync(ctx, game, Resolution::Auto, trigger)?;
    for _ in 0..3 {
        let Outcome::Conflict { cloud, local_hash, .. } = &out else { break };
        say(Says::Asks(cloud.id.clone(), takes, false));
        let Some(takes) = takes else { break };
        let seen = Some(Seen { cloud: cloud.id.clone(), local: local_hash.clone() });
        let done = sync::sync(ctx, game, choice(takes, seen), trigger)?;
        say(Says::Did(value(&done)));
        out = match done {
            Outcome::Changed { .. } => sync::sync(ctx, game, Resolution::Auto, trigger)?,
            done => {
                out = done;
                break;
            }
        };
    }
    say(Says::Came(value(&out)));
    Ok(())
}

/// The newest version on the game's line with files of these contents.
fn version_with(cloud: &Cloud, key: &str, hashes: &[String]) -> Result<Option<String>> {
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
