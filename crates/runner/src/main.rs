//! `ludonimbus-run`: what a Steam shortcut launches once auto-sync is on.
//!
//! ```text
//! ludonimbus-run --game <key>                 # exe/args come from Ludonimbus config
//! ludonimbus-run --game <key> -- <cmd...>     # explicit command (e.g. Steam %command%)
//! ludonimbus-run --finish <key>               # finish a sync after playing (no window)
//! ```
//! 1. sync before launch (pull newer cloud saves; on conflict ask, until
//!    nothing is left to ask about), and ask when another version of the
//!    game has newer progress (`core::elsewhere`; only within the time the
//!    wrapper waits before launch). Not for a game Steam installed whose
//!    saves Steam Cloud keeps (backup only; also a managed one found with
//!    Steam Cloud on again, see `core::steamcloud`): of that one only what
//!    its saves are is noted, so that the version after playing can say what
//!    it went on from
//! 2. start the game and wait for the whole process tree to exit
//! 3. sync after exit (upload new saves); without the tray app, also finish
//!    the sessions of terminated wrappers and upload screenshots
//!
//! Playing doesn't wait long for the cloud (docs/archive/plan-v2.md, section 5.5):
//! before launch the sync has a time limit, and only a newer version that
//! is being downloaded is waited for, with a way to stop waiting. After
//! exit the upload is waited for a few seconds; the rest goes on in the
//! tray app or in a process of its own (`--finish`) and the wrapper exits.
//!
//! Asked to stop (Steam's "Stop"; Linux: SIGTERM) before the game starts,
//! the wrapper doesn't start it. Once the game runs, the game ends by itself
//! and the saves are uploaded as usual.
//!
//! Questions are system dialogs on the desktop (a question about two saves
//! shows in a window of its own there too) and a full-screen window on
//! handhelds (`ludonimbus-app --prompt`, see `core::prompt`).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use anyhow::{anyhow, bail, Result};
use ludonimbus_core::config::{self, GameEntry};
use ludonimbus_core::played::Sitting;
use ludonimbus_core::prompt::Request;
use ludonimbus_core::snapshot::{SnapshotSummary, Trigger};
use ludonimbus_core::sync::{self, Ctx, Gate, Outcome, Phase, Resolution, WhoChanged};
use ludonimbus_core::{catchup, elsewhere, games, handheld, join, logger, playtime, process, prompt, relocate, spec, steamcloud, tr, util};
use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

/// `ludonimbus-run --finish <key>`.
const FINISH_ARG: &str = "--finish";

/// After a hand-over, the finishing process tries again after these pauses
/// (seconds, about 10 minutes in all); then the tray app or the game's next
/// sync takes it from there.
const FINISH_PAUSES: [u64; 8] = [5, 10, 20, 40, 60, 120, 150, 180];

fn log(msg: impl AsRef<str>) {
    logger::log("runner", msg);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    log(format!("args: {args:?}"));
    // Linux: Steam's "Exit game" signals the whole tree; finish uploading first.
    process::defer_termination();
    let code = match finishing(&args) {
        // Nobody looks at this process: no windows, only the log.
        Some(key) => finish(key),
        None => match run(&args) {
            Ok(c) => c,
            Err(e) => {
                log(format!("fatal: {e:#}"));
                // Asked to stop: nobody waits for a message.
                if !process::termination_requested() {
                    tell("Ludonimbus", &format!("{e:#}"), "error");
                }
                1
            }
        },
    };
    // OpenList (Quark) started for this launch stops again unless the app runs.
    ludonimbus_core::openlist::release_if_started_here();
    std::process::exit(code);
}

/// The game of `--finish <key>`. Only the wrapper's own arguments count,
/// the ones before `--`: what follows is the game's command, which may have
/// a `--finish` of its own.
fn finishing(args: &[String]) -> Option<&str> {
    let own = &args[..args.iter().position(|a| a == "--").unwrap_or(args.len())];
    own.iter().position(|a| a == FINISH_ARG).and_then(|i| own.get(i + 1)).map(String::as_str)
}

struct Launch {
    exe: PathBuf,
    args: Vec<String>,
    /// Set for the game: `NAME=value` words in front of the command.
    envs: Vec<(String, String)>,
    work_dir: PathBuf,
}

/// Split `NAME=value` words off the front of a command: the environment
/// a shell would give the program. Launch options written by older versions
/// put the wrapper in front of them (`<wrapper> -- MANGOHUD=1 %command%`),
/// so they reach the wrapper as part of the command.
fn split_envs(cmd: Vec<String>) -> (Vec<(String, String)>, Vec<String>) {
    let is_name = |n: &str| n.chars().next().is_some_and(|c| c == '_' || c.is_ascii_alphabetic()) && n.chars().all(|c| c == '_' || c.is_ascii_alphanumeric());
    let n = cmd.iter().take_while(|w| w.split_once('=').is_some_and(|(name, _)| is_name(name))).count();
    let envs = cmd[..n].iter().filter_map(|w| w.split_once('=')).map(|(k, v)| (k.to_string(), v.to_string())).collect();
    (envs, cmd[n..].to_vec())
}

fn parse_args(args: &[String]) -> Result<(String, Option<Vec<String>>)> {
    let mut key = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--game" => key = it.next().cloned(),
            "--" => return Ok((key.ok_or_else(|| anyhow!(ludonimbus_core::tr!("缺少 --game", "Missing --game")))?, Some(it.cloned().collect()))),
            _ => {}
        }
    }
    Ok((key.ok_or_else(|| anyhow!(ludonimbus_core::tr!("用法：ludonimbus-run --game <游戏 id>", "Usage: ludonimbus-run --game <game id>")))?, None))
}

/// Whether questions go to a full-screen window (handhelds) instead of
/// system dialogs.
fn windowed() -> bool {
    match config::load() {
        Ok(cfg) => handheld::wants_prompt_window(&cfg),
        Err(_) => handheld::controller_shell(),
    }
}

/// How long a question's window on the desktop may take to show before a
/// system dialog asks instead: the app starting cold, never the user.
const DIALOG_OPENS_WITHIN: Duration = Duration::from_secs(4);

/// Where a question is asked.
#[derive(Debug, PartialEq, Eq)]
enum Asker {
    /// Full screen, run with a controller (handhelds, Big Picture).
    FullScreen,
    /// A window of its own on the desktop: a question about two saves,
    /// which a system dialog can only list as text.
    Window,
    System,
}

fn asker(windowed: bool, req: &Request) -> Asker {
    match (windowed, req.compare.is_some()) {
        (true, _) => Asker::FullScreen,
        (false, true) => Asker::Window,
        (false, false) => Asker::System,
    }
}

/// Ask a question; returns the chosen button's id (`None`: closed).
fn ask(req: &Request) -> Option<String> {
    match asker(windowed(), req) {
        Asker::FullScreen => match prompt::ask_window(req) {
            Ok(choice) => return choice,
            Err(e) => log(format!("prompt window failed ({e:#}); using a system dialog")),
        },
        Asker::Window => match prompt::ask_dialog(req, DIALOG_OPENS_WITHIN) {
            Ok(choice) => return choice,
            Err(e) => log(format!("question window failed ({e:#}); using a system dialog")),
        },
        Asker::System => {}
    }
    system_dialog(req)
}

fn system_dialog(req: &Request) -> Option<String> {
    let level = match req.level.as_str() {
        "warn" => MessageLevel::Warning,
        "error" => MessageLevel::Error,
        _ => MessageLevel::Info,
    };
    let dialog = MessageDialog::new().set_title(&req.title).set_description(req.text_with_details()).set_level(level);
    let b = &req.buttons;
    let by_label = |l: &str| b.iter().find(|x| x.label == l).map(|x| x.id.clone());
    match b.len() {
        0 | 1 => {
            dialog.set_buttons(MessageButtons::Ok).show();
            b.first().map(|x| x.id.clone())
        }
        2 => match dialog.set_buttons(MessageButtons::OkCancelCustom(b[0].label.clone(), b[1].label.clone())).show() {
            MessageDialogResult::Custom(l) => by_label(&l),
            MessageDialogResult::Ok | MessageDialogResult::Yes => Some(b[0].id.clone()),
            _ => Some(b[1].id.clone()),
        },
        _ => match dialog.set_buttons(MessageButtons::YesNoCancelCustom(b[0].label.clone(), b[1].label.clone(), b[2].label.clone())).show() {
            MessageDialogResult::Custom(l) => by_label(&l),
            MessageDialogResult::Yes => Some(b[0].id.clone()),
            MessageDialogResult::No => Some(b[1].id.clone()),
            _ => Some(b[2].id.clone()),
        },
    }
}

/// Show a message with an OK button.
fn tell(title: &str, text: &str, level: &str) {
    ask(&Request::new(title, text, level).button("ok", tr!("确定", "OK"), "a"));
}

/// Ask a yes/no question.
fn confirm(title: &str, text: &str, yes: &str, no: &str) -> bool {
    ask(&Request::new(title, text, "info").button("yes", yes, "a").button("no", no, "b")).as_deref() == Some("yes")
}

/// Make sure the game exe exists; offer the new location after an update.
fn ensure_exe(game: &mut GameEntry) -> Result<()> {
    if game.exe.as_ref().is_some_and(|e| e.is_file()) {
        return Ok(());
    }
    let old = game.exe.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| ludonimbus_core::tr!("（未设置）", "(not set)"));
    log(format!("{}: exe missing at {old}", game.key));

    if let Some(candidate) = relocate::find_candidate(game) {
        let text = ludonimbus_core::tr!(
            "找不到「{}」原来的位置：\n{old}\n\n在附近找到了：\n{}\n\n是否改用这个位置？（如果新文件夹里没有存档，会自动从云端恢复）",
            "The old location of \"{}\" is gone:\n{old}\n\nFound nearby:\n{}\n\nUse this location? (If the new folder has no saves, they are restored from the cloud.)",
            game.name,
            candidate.display()
        );
        let title = tr!("Ludonimbus · 游戏位置变了", "Ludonimbus · The game has moved");
        if confirm(&title, &text, &tr!("改用这个位置", "Use this location"), &tr!("不用", "No")) {
            *game = games::set_exe(&game.key, &candidate)?;
            log(format!("{}: relocated to {}", game.key, candidate.display()));
            return Ok(());
        }
    }

    // No file picker in a controller-only screen.
    if windowed() {
        bail!(tr!(
            "找不到「{}」的游戏程序：{old}\n\n请在桌面模式里打开 Ludonimbus，在游戏页设置游戏位置。",
            "The program of \"{}\" wasn't found: {old}\n\nOpen Ludonimbus in desktop mode and set the game's location on its page.",
            game.name
        ));
    }
    let start_dir = game.exe.as_ref().and_then(|e| e.parent()).and_then(|p| p.ancestors().find(|a| a.is_dir())).map(Path::to_path_buf);
    let mut dialog = rfd::FileDialog::new()
        .set_title(ludonimbus_core::tr!("找不到「{}」，请选择新的游戏程序", "Can't find \"{}\". Choose its program again", game.name))
        .add_filter(ludonimbus_core::tr!("程序", "Programs"), &["exe", "bat", "cmd", "lnk"]);
    if let Some(d) = start_dir {
        dialog = dialog.set_directory(d);
    }
    match dialog.pick_file() {
        Some(p) => {
            *game = games::set_exe(&game.key, &p)?;
            log(format!("{}: user picked {}", game.key, p.display()));
            Ok(())
        }
        None => bail!(ludonimbus_core::tr!("已取消：找不到「{}」的游戏程序", "Cancelled: the program of \"{}\" wasn't found", game.name)),
    }
}

fn human(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / 1048576.0)
    } else {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    }
}

enum Choice {
    Cloud,
    Local,
    Cancel,
}

/// Two saves to choose between before playing, as the sync before launch
/// found them ([`Outcome::Conflict`]).
struct TwoSaves {
    local_files: usize,
    local_size: u64,
    local_hash: String,
    local_at: Option<chrono::DateTime<chrono::Utc>>,
    cloud: SnapshotSummary,
    /// The device whose older Ludonimbus this is asked for.
    older_app: Option<String>,
    who_changed: WhoChanged,
}

impl TwoSaves {
    fn of(out: Outcome) -> Result<TwoSaves, Outcome> {
        match out {
            Outcome::Conflict { local_files, local_size, local_hash, local_at, cloud, older_app, who_changed } => {
                Ok(TwoSaves { local_files, local_size, local_hash, local_at, cloud, older_app, who_changed })
            }
            other => Err(other),
        }
    }

    /// There are no saves here at all: the game starts anew without the
    /// cloud's.
    fn none_here(&self) -> bool {
        self.local_files == 0
    }

    /// The side chosen, with what the user was shown ([`sync::Seen`]): the
    /// sync does it only while that still holds. `None`: nothing is synced.
    /// The game isn't started, or it is without any saves: there are none here
    /// to upload ([`sync::play_without`]).
    fn resolution(&self, choice: &Choice) -> Option<Resolution> {
        let seen = Some(sync::Seen { cloud: self.cloud.id.clone(), local: self.local_hash.clone() });
        match choice {
            Choice::Cloud => Some(Resolution::UseCloud(seen)),
            Choice::Local if !self.none_here() => Some(Resolution::UseLocal(seen)),
            Choice::Local | Choice::Cancel => None,
        }
    }
}

/// Why the user is asked which of the two saves to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Why {
    /// The first question before this launch.
    First,
    /// The saves changed while the user chose: nothing was written, and this
    /// is how they are now.
    ChangedMeanwhile,
    /// What the user chose is done. The cloud has one more newest version,
    /// which that question didn't show.
    OneMore,
}

/// What the syncs before launch came to, once nothing is left to ask about
/// the two saves.
struct Compared {
    /// How the last one ended. `None`: it wasn't waited for, or what the user
    /// said left nothing to sync.
    last: Option<Result<Outcome>>,
    /// The cloud's version the user was asked about last.
    asked: Option<String>,
    /// What the saves here are now, where one of them has just read them
    /// ([`Outcome::saves_here`]).
    saves: Option<String>,
}

impl Compared {
    fn ended(key: &str, last: Option<Result<Outcome>>, asked: Option<String>) -> Compared {
        let saves = last.as_ref().and_then(|l| l.as_ref().ok()).and_then(|out| out.saves_here(key));
        Compared { last, asked, saves }
    }
}

/// There are two saves: the user chooses, before the game starts, until
/// nothing is left to choose. `first`: how the first sync ended (`None`: not
/// waited for), `sync`: another one. `None`: the game isn't to be started.
///
/// - A choice is done only while the two saves are still the ones shown. When
///   either changed meanwhile, nothing is written.
/// - It settles these two only. The cloud may have another newest version,
///   which the user hasn't seen; put off until after the game, this session
///   would go another way than that one.
///
/// So the saves are compared again after every answer to one ([`Sync::Again`]),
/// unless the cloud can't be reached any more: the game starts then, as with
/// any sync before launch. Only when it was the cloud's that the user picked,
/// they hear that it didn't come.
fn ask_until_settled(
    key: &str,
    first: Option<Result<Outcome>>,
    ask: &mut dyn FnMut(&TwoSaves, Why) -> Choice,
    sync: &mut dyn FnMut(Sync) -> Option<Result<Outcome>>,
) -> Option<Compared> {
    let (mut last, mut why, mut asked) = (first, Why::First, None);
    loop {
        let two = match last {
            Some(Ok(out)) => match TwoSaves::of(out) {
                Ok(two) => two,
                Err(out) => return Some(Compared::ended(key, Some(Ok(out)), asked)),
            },
            last => return Some(Compared::ended(key, last, asked)),
        };
        let choice = ask(&two, why);
        asked = Some(two.cloud.id.clone());
        let Some(res) = two.resolution(&choice) else {
            if matches!(choice, Choice::Cancel) {
                return None;
            }
            log(format!("{key}: {} of {} stays in the cloud, as the user chose", two.cloud.id, two.cloud.device_name));
            return Some(Compared::ended(key, sync::play_without(key).err().map(Err), asked));
        };
        why = match sync(Sync::Once(res)) {
            Some(Ok(Outcome::Changed { cloud, local })) => {
                log(format!(
                    "{key}: the saves changed while the user chose (cloud now {:?}, saves here changed: {local}); comparing again",
                    cloud.map(|c| c.id)
                ));
                Why::ChangedMeanwhile
            }
            Some(Ok(Outcome::Offline { message })) if matches!(choice, Choice::Cloud) => {
                return Some(Compared::ended(key, Some(Err(anyhow!(message))), asked));
            }
            Some(Ok(out)) if !matches!(out, Outcome::Offline { .. } | Outcome::Queued { .. }) => {
                log(format!("{key}: conflict resolved: {out:?}"));
                Why::OneMore
            }
            last => return Some(Compared::ended(key, last, asked)),
        };
        last = sync(Sync::Again);
    }
}

/// When a time is shown in the system dialog's text.
fn local_time(at: chrono::DateTime<chrono::Utc>) -> String {
    at.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string()
}

/// What the user is told besides the two saves: why they are asked again, and
/// that they chose to play without the cloud's, or that nobody can tell how the
/// two came to differ, or which device's older Ludonimbus is why. That device may
/// be up to date by now.
fn why_asked(why: Why, who_changed: WhoChanged, older_app: Option<&str>) -> Vec<String> {
    let again = match why {
        Why::First => None,
        Why::ChangedMeanwhile => Some(tr!(
            "刚才选的时候存档变了（另一台设备刚上传，或者这里的存档变了），什么都没写入。这是现在的两份，请重新选。",
            "The saves changed while you chose (another device just uploaded, or the saves here changed); nothing was written. These are the two as they are now; choose again."
        )),
        Why::OneMore => Some(tr!(
            "刚才选的已经生效。云端还有一份刚才没列出来的，也要选一次。",
            "Your last choice is done. The cloud has one more version that wasn't shown then, so choose once more."
        )),
    };
    let older = older_app.map(|device| {
        tr!(
            "「{device}」用旧版本的 Ludonimbus 存过存档，看不出云端这份是不是接着这台设备的进度玩的。「{device}」还没更新的话，请更新。",
            "{device} made saves with an older Ludonimbus, so nobody can tell whether the cloud's went on from this device's progress. Update Ludonimbus on {device} if you haven't yet."
        )
    });
    let how = match who_changed {
        WhoChanged::Anew => Some(tr!("之前启动时你选了「不用存档，直接玩」。", "You chose \"Play without saves\" at an earlier launch.")),
        WhoChanged::Unknown if older.is_none() => Some(tr!("看不出一份是不是接着另一份玩的。", "Nobody can tell whether one of these went on from the other.")),
        _ => None,
    };
    again.into_iter().chain(older).chain(how).collect()
}

/// What a window about saves here that differ from the cloud's is called.
fn title_of(who_changed: WhoChanged) -> String {
    match who_changed {
        WhoChanged::Both => tr!("Ludonimbus · 存档冲突", "Ludonimbus · Save conflict"),
        WhoChanged::Cloud => tr!("Ludonimbus · 云端有几份不同的进度", "Ludonimbus · Different saves in the cloud"),
        WhoChanged::Anew | WhoChanged::Unknown => tr!("Ludonimbus · 两边的存档不一样", "Ludonimbus · The saves differ"),
    }
}

/// [`WhoChanged::Cloud`] in one sentence.
fn only_theirs(game: &GameEntry) -> String {
    tr!(
        "「{}」在云端有几份不同的进度，本机没有新的进度。",
        "The cloud has several saves of \"{}\" that differ, and there is no new progress on this PC.",
        game.name
    )
}

/// Ask which of the two saves to use. Both are shown with the same facts
/// (when, which device, how far played, how big) and neither answer is
/// stressed; the newer one only carries its badge. With none here there is one
/// save, not two: the game starts with the cloud's, which is the one offered,
/// or anew.
fn ask_which(game: &GameEntry, two: &TwoSaves, why: Why) -> Choice {
    let TwoSaves { local_files, local_size, local_at, cloud, older_app, who_changed, .. } = two;
    let none = two.none_here();
    let cfg = ludonimbus_core::config::load().ok();
    // How far the game is played here now (this device's record of every device).
    let played_here = cfg.as_ref().map(|c| playtime::summary(c, &game.key).total_secs).filter(|s| *s > 0);
    let unknown = || tr!("不知道", "unknown");
    let there = tr!(
        "云端：{} 于 {} 保存（{} 个文件，{}）",
        "Cloud: saved by {} at {} ({} files, {})",
        cloud.device_name,
        local_time(cloud.created_at),
        cloud.file_count,
        human(cloud.total_size)
    );
    let mut text = if none {
        tr!(
            "本机没有「{}」的存档，云端有。\n\n{there}\n本机：没有存档\n\n请选择这次怎样开始。",
            "This PC has no saves of \"{}\"; the cloud does.\n\n{there}\nThis PC: no saves\n\nChoose how to start this time.",
            game.name
        )
    } else {
        let differ = match who_changed {
            WhoChanged::Both => {
                tr!("「{}」的存档在本机和云端都有新的改动。", "Both this PC and the cloud have new changes to the saves of \"{}\".", game.name)
            }
            WhoChanged::Cloud => only_theirs(game),
            WhoChanged::Anew | WhoChanged::Unknown => {
                tr!("「{}」的存档在本机和云端不一样。", "The saves of \"{}\" on this PC and in the cloud differ.", game.name)
            }
        };
        tr!(
            "{differ}\n\n{there}\n本机：最后写入 {}（{} 个文件，{}）\n\n请选择这次要使用哪一份。没选的那份也会留在「存档」里，随时可以设回去。",
            "{differ}\n\n{there}\nThis PC: last written {} ({} files, {})\n\nChoose which one to use this time. The other one stays under Saves and can be made current again at any time.",
            local_at.map(local_time).unwrap_or_else(unknown),
            local_files,
            human(*local_size)
        )
    };
    let mut notes = why_asked(why, *who_changed, older_app.as_deref());
    if none {
        notes.push(tr!(
            "云端有几份不同的进度，这是其中一份，选了以后会接着问其他的。",
            "The cloud has several saves that differ. This is one of them; once you pick it, you are asked about the others."
        ));
    }
    // The cloud's go into the Xbox app's containers: experimental, so said
    // before the user chooses. The sync before may have just bound the game.
    let containers = cfg.as_ref().and_then(|c| c.game(&game.key).map(|g| ludonimbus_core::bind::has_wgs(&g.bind)));
    if containers.unwrap_or_else(|| ludonimbus_core::bind::has_wgs(&game.bind)) {
        notes.push(match none {
            true => tr!(
                "使用云端存档会写入 Xbox 版，这是实验性的（Xbox 应用的云同步可能把存档换回去）。",
                "Using the cloud saves writes into the Xbox version, which is experimental (the Xbox app's own cloud sync may put its saves back)."
            ),
            false => tr!(
                "使用云端存档会写入 Xbox 版，这是实验性的（Xbox 应用的云同步可能把存档换回去），本机现在的存档会先保留一份。",
                "Using the cloud saves writes into the Xbox version, which is experimental (the Xbox app's own cloud sync may put its saves back); the saves on this PC are kept first."
            ),
        });
    }
    // Saved on another platform by a newer game than the one here: said
    // before the user chooses it.
    let here = ludonimbus_core::sync::saves_version(game);
    if ludonimbus_core::sync::too_new(game, here.as_deref(), &cloud.platform, cloud.game_version.as_deref()) {
        let v = cloud.game_version.as_deref().unwrap_or_default();
        notes.push(tr!(
            "云端这份是游戏 {} 存的，比这里的新。旧版本的游戏读不了新版本的存档：用它之前先把这里的游戏更新到 {}。",
            "The cloud's saves were made by version {} of the game, newer than here. An older game can't read a newer save: update the game here to {} before using them.",
            v,
            v
        ));
    }
    for note in &notes {
        text.push_str("\n\n");
        text.push_str(note);
    }
    // Neither is offered. The one written later carries the badge, nothing
    // more. With none here there is nothing it is newer than.
    let cloud_newer = local_at.filter(|_| !none).map(|at| cloud.created_at > at);
    let compare = prompt::Compare {
        there: prompt::Side {
            name: tr!("云端", "Cloud"),
            platform: cloud.platform.clone(),
            device: cloud.device_name.clone(),
            at: Some(cloud.created_at),
            playtime: cloud.playtime,
            size: Some(cloud.total_size),
            files: Some(cloud.file_count as u64),
            newer: cloud_newer == Some(true),
        },
        here: (!none).then(|| prompt::Side {
            name: tr!("本机", "This PC"),
            platform: ludonimbus_core::sync::platform(game),
            device: cfg.as_ref().map(|c| c.device.name.clone()).unwrap_or_default(),
            at: *local_at,
            playtime: played_here,
            size: Some(*local_size),
            files: Some(*local_files as u64),
            newer: cloud_newer == Some(false),
        }),
        convert: String::new(),
        notes,
        by_place: true,
        conflict: !none,
    };
    let (title, level) = match none {
        true => (tr!("Ludonimbus · 本机没有存档", "Ludonimbus · No saves on this PC"), "info"),
        false => (title_of(*who_changed), "warn"),
    };
    // What each answer does besides its name, the same words as the app's
    // conflict cards.
    let (cloud_note, local) = match none {
        true => (tr!("云端这份会写到本机", "The cloud's saves are written to this PC"), tr!("不用存档，直接玩", "Play without saves")),
        false => (tr!("本机现在的存档会先保留，可以撤销", "This PC's saves are kept first; you can undo it"), tr!("使用本机存档", "Use this PC's saves")),
    };
    let req = Request::new(title, text, level)
        .button("cloud", tr!("使用云端存档", "Use cloud saves"), "a")
        .detail(cloud_note)
        .button("local", local, "x")
        .detail(tr!("云端那份留在「存档」里，可以再设为当前", "The cloud's stays under Saves; you can make it current again"))
        .button("cancel", tr!("暂不启动", "Don't start"), "b")
        .compare(compare);
    match ask(&req).as_deref() {
        Some("cloud") => Choice::Cloud,
        Some("local") => Choice::Local,
        _ => Choice::Cancel,
    }
}

/// A sync the wrapper waits for.
#[derive(Clone)]
enum Sync {
    Once(Resolution),
    /// After the user chose before this launch ([`sync::sync_again`]).
    Again,
}

impl Sync {
    fn run(&self, ctx: &Ctx, game: &GameEntry, trigger: Trigger, gate: &Gate) -> Result<Outcome> {
        match self {
            Sync::Once(res) => sync::sync_with(ctx, game, res.clone(), trigger, gate),
            Sync::Again => sync::sync_again(ctx, game, gate),
        }
    }
}

/// Sync, trying again a couple of times while the cloud is unreachable: a
/// handheld just woken from sleep needs a few seconds to get its network
/// back. The tries are part of the time the wrapper waits.
fn sync_retrying(ctx: &Ctx, game: &GameEntry, sync: Sync, trigger: Trigger, gate: &Gate) -> Result<Outcome> {
    let waits: &[u64] = if matches!(trigger, Trigger::PreLaunch) { &[2, 4] } else { &[3, 6] };
    let waits: Vec<Duration> = waits.iter().map(|&s| Duration::from_secs(s)).collect();
    retrying(&waits, trigger == Trigger::PreLaunch, gate, || sync.run(ctx, game, trigger, gate), &|w| {
        log(format!("{}: cloud unreachable, trying again in {} s", game.key, w.as_secs()))
    })
}

/// Run `attempt` again after each of `waits` while the cloud wasn't
/// reached, until the waiting is given up. Before playing (`launching`) a
/// version kept for after the game ([`Outcome::Queued`]) is no reason to try
/// again: it is a cloud that needs upgrading, or a sync nobody waits for.
fn retrying(waits: &[Duration], launching: bool, gate: &Gate, mut attempt: impl FnMut() -> Result<Outcome>, note: &dyn Fn(Duration)) -> Result<Outcome> {
    let again = |out: &Outcome| match out {
        Outcome::Offline { .. } => true,
        Outcome::Queued { .. } => !launching,
        _ => false,
    };
    let mut out = attempt()?;
    for &w in waits {
        if !again(&out) || gate.given_up() {
            break;
        }
        note(w);
        // Still checking: the wrapper may stop waiting during the pause.
        gate.set_phase(Phase::Checking);
        if !pause(w, gate) {
            break;
        }
        out = attempt()?;
    }
    Ok(out)
}

/// Sleep for `d`, unless this process is asked to stop meanwhile (Linux:
/// SIGTERM): `false` then.
fn sleep_unless_stopped(d: Duration) -> bool {
    let end = Instant::now() + d;
    while !process::termination_requested() {
        let now = Instant::now();
        if now >= end {
            return true;
        }
        std::thread::sleep((end - now).min(Duration::from_millis(100)));
    }
    false
}

/// Sleep for `d`, unless the waiting is given up meanwhile: `false` then.
fn pause(d: Duration, gate: &Gate) -> bool {
    let end = Instant::now() + d;
    loop {
        if gate.given_up() {
            return false;
        }
        let now = Instant::now();
        if now >= end {
            return true;
        }
        std::thread::sleep((end - now).min(Duration::from_millis(50)));
    }
}

// --------------------------------------------------------------- waiting

/// How often the wrapper looks at a sync it waits for past its time.
const POLL: Duration = Duration::from_millis(50);

/// Work on a thread of its own, and the gate to stop waiting for it.
struct Worker<T> {
    gate: Gate,
    rx: mpsc::Receiver<T>,
    thread: Option<std::thread::JoinHandle<()>>,
}

enum Poll<T> {
    Ready(T),
    Pending,
    /// It ended without a result (it panicked).
    Lost,
}

impl<T: Send + 'static> Worker<T> {
    fn start(f: impl FnOnce(&Gate) -> T + Send + 'static) -> Worker<T> {
        let gate = Gate::new();
        let (tx, rx) = mpsc::channel();
        let g = gate.clone();
        let thread = std::thread::spawn(move || {
            let _ = tx.send(f(&g));
        });
        Worker { gate, rx, thread: Some(thread) }
    }

    fn wait(&self, max: Duration) -> Poll<T> {
        match self.rx.recv_timeout(max) {
            Ok(v) => Poll::Ready(v),
            Err(mpsc::RecvTimeoutError::Timeout) => Poll::Pending,
            Err(mpsc::RecvTimeoutError::Disconnected) => Poll::Lost,
        }
    }

    /// Wait until it has ended, and its result.
    fn join(mut self) -> Option<T> {
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        self.rx.try_recv().ok()
    }
}

/// How waiting for the sync before launch ended.
enum Waited<T> {
    /// It ended: in time, or the user waited for it.
    Finished(T),
    Lost,
    /// The wrapper stopped waiting. The sync stops at its next step without
    /// touching the saves; join it before the game's next sync.
    GaveUp(Worker<T>),
}

/// What the user did with the window shown while a newer version is being
/// downloaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    Open,
    /// "Play with this PC's saves".
    PlayLocal,
    /// The window is gone without an answer (it couldn't show).
    Gone,
}

/// That window. Dropping it closes it.
trait Notice {
    fn answer(&mut self) -> Answer;
}

/// The button of the download window.
const PLAY_LOCAL: &str = "local";

impl Notice for prompt::Window {
    fn answer(&mut self) -> Answer {
        match self.poll() {
            Ok(None) => Answer::Open,
            Ok(Some(choice)) if choice.as_deref() == Some(PLAY_LOCAL) => Answer::PlayLocal,
            Ok(Some(_)) => Answer::Gone,
            Err(e) => {
                log(format!("the download window didn't show ({e:#})"));
                Answer::Gone
            }
        }
    }
}

/// Wait for the sync before launch up to `budget`. Past it, a sync that
/// checks or uploads is given up, and one that downloads a newer version
/// is waited for while `notice` (when it shows one) offers to stop waiting.
/// A wrapper asked to stop gives it up too. Replacing the saves is always
/// waited for; it is quick.
fn wait_before_launch<T: Send + 'static>(worker: Worker<T>, budget: Duration, notice: &mut dyn FnMut(Phase) -> Option<Box<dyn Notice>>) -> Waited<T> {
    match worker.wait(budget) {
        Poll::Ready(v) => return Waited::Finished(v),
        Poll::Lost => return Waited::Lost,
        Poll::Pending => {}
    }
    let mut shown: Option<Box<dyn Notice>> = None;
    let mut asked = false;
    loop {
        // Asked to stop (Steam's "Stop"): no game to wait for.
        if process::termination_requested() {
            break;
        }
        match worker.gate.phase() {
            phase @ Phase::Downloading { .. } => {
                if !asked {
                    asked = true;
                    shown = notice(phase);
                }
            }
            // The saves are being replaced, or the sync is about to end.
            Phase::Applying | Phase::Done => {}
            Phase::Checking | Phase::Uploading => break,
        }
        if let Some(n) = shown.as_mut() {
            match n.answer() {
                Answer::Open => {}
                Answer::PlayLocal => break,
                Answer::Gone => shown = None,
            }
        }
        match worker.wait(POLL) {
            Poll::Ready(v) => return Waited::Finished(v),
            Poll::Lost => return Waited::Lost,
            Poll::Pending => {}
        }
    }
    drop(shown);
    loop {
        match worker.gate.phase() {
            // Replacing the saves takes a moment and can't be given up; the
            // sync may end right after.
            Phase::Applying | Phase::Done => {}
            // Not past an upload that may follow.
            _ => {
                if worker.gate.give_up() {
                    return Waited::GaveUp(worker);
                }
            }
        }
        match worker.wait(POLL) {
            Poll::Ready(v) => return Waited::Finished(v),
            Poll::Lost => return Waited::Lost,
            Poll::Pending => {}
        }
    }
}

/// How waiting for the sync after exit ended.
enum AfterExit<T> {
    Finished(T),
    Lost,
    /// Still running when the time was up.
    Running(Worker<T>),
}

/// Wait for the sync after exit up to `budget`; `None`: until it ends.
fn wait_after_exit<T: Send + 'static>(worker: Worker<T>, budget: Option<Duration>) -> AfterExit<T> {
    let Some(budget) = budget else {
        return match worker.join() {
            Some(v) => AfterExit::Finished(v),
            None => AfterExit::Lost,
        };
    };
    match worker.wait(budget) {
        Poll::Ready(v) => AfterExit::Finished(v),
        Poll::Lost => AfterExit::Lost,
        Poll::Pending => AfterExit::Running(worker),
    }
}

/// Sync `game` on a thread of its own.
fn start_sync(ctx: &Arc<Ctx>, game: &GameEntry, sync: Sync, trigger: Trigger, retry: bool) -> Worker<Result<Outcome>> {
    let (ctx, game) = (Arc::clone(ctx), game.clone());
    Worker::start(move |gate| match retry {
        true => sync_retrying(&ctx, &game, sync, trigger, gate),
        false => sync.run(&ctx, &game, trigger, gate),
    })
}

/// The window shown while a newer version of the saves is downloaded past
/// the time the wrapper waits. `None` when it can't be shown: the download
/// is waited for then.
fn download_notice(game: &GameEntry, phase: Phase) -> Option<Box<dyn Notice>> {
    let text = match phase {
        Phase::Downloading { total, .. } if total > 0 => {
            tr!("正在下载「{}」更新的存档（{}）。", "Downloading newer saves of \"{}\" ({}).", game.name, human(total))
        }
        _ => tr!("正在下载「{}」更新的存档。", "Downloading newer saves of \"{}\".", game.name),
    };
    let text = text
        + &tr!(
            "\n\n也可以先玩本机的：两份都会留着，之后会问你用哪一份。",
            "\n\nYou can also play with this PC's saves now: both are kept, and you'll be asked which one to use."
        );
    // Closing the window means the same as the button.
    let req = Request::new(tr!("Ludonimbus · 正在下载存档", "Ludonimbus · Downloading saves"), text, "info").button(
        PLAY_LOCAL,
        tr!("先玩本机的", "Play with this PC's saves"),
        "b",
    );
    match prompt::open_window(&req) {
        Ok(w) => {
            log(format!("{}: still downloading; showing the window", game.key));
            Some(Box::new(w))
        }
        Err(e) => {
            log(format!("{}: still downloading, and no window can be shown ({e:#}); waiting", game.key));
            None
        }
    }
}

/// The wrapper didn't wait for the sync before launch.
fn not_waited(key: &str, budget: Duration) {
    // It was asked to stop: the game isn't started ([`stopped_before_launch`]).
    if process::termination_requested() {
        return;
    }
    log(format!("{key}: no answer from the cloud within {} s; starting the game", budget.as_secs()));
    let reason = tr!(
        "启动前 {} 秒内没等到云盘，这一局结束后再同步",
        "The cloud didn't answer within {} s before launch; the saves are synced after this game",
        budget.as_secs()
    );
    let _ = ludonimbus_core::state::update_game(key, |g| g.last_error = Some(reason));
}

/// Whether the wrapper was asked to stop before the game started (Steam's
/// "Stop" while it syncs or asks; Linux: SIGTERM). The game isn't started
/// then. A sync before launch that wasn't waited for was given up: it
/// changes no save file any more, and an upload it may still be at is never
/// half a version when it is cut off, so the process may exit.
fn stopped_before_launch(key: &str) -> bool {
    let stop = process::termination_requested();
    if stop {
        log(format!("{key}: asked to stop before the game started; not starting it"));
    }
    stop
}

// ------------------------------------------------------------ hand-over

/// Leave the rest of the sync after playing to someone else, so the wrapper
/// can exit (and Steam stops counting the game as running): the tray app
/// when it runs, else a process of its own (also beside the headless agent
/// of Deck Game Mode, which doesn't do it). `false` when neither can take
/// it; the wrapper waits for the upload then.
fn hand_over(key: &str) -> bool {
    if let Err(e) = sync::owe(key) {
        log(format!("{key}: can't note the upload for later ({e:#})"));
        return false;
    }
    if catchup::desktop_app_running() {
        log(format!("{key}: the tray app finishes the upload"));
        return true;
    }
    spawn_finisher(key)
}

/// How long a sync handed over gets to stop before the wrapper exits anyway.
const STOP_AFTER_HAND_OVER: Duration = Duration::from_secs(5);

/// Stop the sync after playing of this process once it is handed over, so
/// the process exits at a safe point. Given up, it doesn't start replacing
/// save files and takes no step after the one under way; replacing them is
/// waited for, however long (it is quick and on this device, and cut off it
/// would leave the saves half old, half new). Then it has up to `max` to
/// end. An upload still under way when the process exits is never half a
/// version: packs go up first and the manifest last, the version stays in
/// the queue (written there manifest last, in one step), and whoever took
/// over waits for this process's lock before going on. [`Poll::Pending`]
/// when it didn't end in time.
fn stop_after_hand_over<T: Send + 'static>(worker: Worker<T>, max: Duration) -> Poll<T> {
    let end = loop {
        if worker.gate.give_up() {
            break worker.wait(max);
        }
        match worker.wait(POLL) {
            Poll::Pending => {}
            ended => break ended,
        }
    };
    if !matches!(end, Poll::Pending) {
        worker.join();
    }
    end
}

/// Start `ludonimbus-run --finish <key>` as a process that outlives this
/// one and that Steam doesn't count as part of the game, where that can be
/// done. Whether Steam really lets go is for a real device to show.
fn spawn_finisher(key: &str) -> bool {
    let exe = match std::env::current_exe() {
        Ok(e) => e,
        Err(e) => {
            log(format!("{key}: can't start the background upload ({e})"));
            return false;
        }
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        let plain = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP;
        // Out of a job Steam may have put the wrapper in, when it allows that.
        for flags in [plain | CREATE_BREAKAWAY_FROM_JOB, plain] {
            let spawned =
                Command::new(&exe).arg(FINISH_ARG).arg(key).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(flags).spawn();
            match spawned {
                Ok(child) => {
                    let how = if flags == plain { " (it couldn't leave the wrapper's job)" } else { "" };
                    log(format!("{key}: process {} finishes the upload{how}", child.id()));
                    return true;
                }
                Err(e) => log(format!("{key}: starting the background upload failed ({e})")),
            }
        }
        false
    }
    #[cfg(target_os = "linux")]
    {
        use std::process::{Command, Stdio};
        // A unit of the user's systemd is no child of Steam's: its reaper
        // doesn't wait for it. Without one, Steam would keep the game
        // "running" anyway, so the wrapper waits itself.
        let mut cmd = Command::new("systemd-run");
        cmd.args(["--user", "--collect", "--quiet"]);
        for var in ["LUDONIMBUS_HOME", "LUDONIMBUS_APP", "XDG_CONFIG_HOME"] {
            if let Some(v) = std::env::var_os(var) {
                let mut arg = std::ffi::OsString::from(format!("--setenv={var}="));
                arg.push(v);
                cmd.arg(arg);
            }
        }
        cmd.arg(&exe).arg(FINISH_ARG).arg(key).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                log(format!("{key}: no systemd-run ({e}); waiting for the upload"));
                return false;
            }
        };
        let start = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(status)) if status.success() => {
                    log(format!("{key}: a systemd unit finishes the upload"));
                    return true;
                }
                Ok(Some(status)) => {
                    log(format!("{key}: systemd-run failed ({status}); waiting for the upload"));
                    return false;
                }
                Ok(None) if start.elapsed() < Duration::from_secs(5) => std::thread::sleep(Duration::from_millis(100)),
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    log(format!("{key}: systemd-run didn't answer; waiting for the upload"));
                    return false;
                }
            }
        }
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = exe;
        log(format!("{key}: no way to upload in the background here; waiting"));
        false
    }
}

/// `ludonimbus-run --finish <key>`: the sync after playing a wrapper handed
/// over, tried again for about 10 minutes, then what the wrapper would have
/// done after it. No windows: a conflict is only noted, and the game's next
/// launch asks. Asked to stop (Linux: SIGTERM, say when the session ends),
/// it stops after the try under way: what is still owed stays noted.
fn finish(key: &str) -> i32 {
    log(format!("{key}: finishing the sync after playing"));
    let mut pauses = FINISH_PAUSES.iter();
    loop {
        let done = match Ctx::load().and_then(|ctx| sync::finish_owed(&ctx, key)) {
            Ok(None) => {
                log(format!("{key}: nothing left to do"));
                true
            }
            Ok(Some(out)) => {
                log(format!("{key}: post-exit (finished later) {out:?}"));
                out.is_final()
            }
            Err(e) => {
                log(format!("{key}: finishing the sync failed: {e:#}"));
                false
            }
        };
        if done {
            break;
        }
        match pauses.next() {
            Some(&s) if sleep_unless_stopped(Duration::from_secs(s)) => {}
            Some(_) => {
                log(format!("{key}: asked to stop; the tray app or the game's next sync does the rest"));
                return 0;
            }
            None => {
                log(format!("{key}: not done yet; the tray app or the game's next sync does the rest"));
                break;
            }
        }
    }
    // The rest can wait for another time.
    if process::termination_requested() {
        return 0;
    }
    if let Ok(ctx) = Ctx::load() {
        if let Ok(game) = ctx.game(key) {
            ludonimbus_core::achievements::after_exit(&ctx, &game);
        }
        if !catchup::app_running() {
            catchup::stale_runners(&ctx.cfg, None, &|m| log(m));
            catchup::screenshots(&ctx.cfg, key, &|m| log(m));
        }
    }
    0
}

/// Less than this left of the time before launch: the cloud is slow today,
/// and nothing more is read before playing.
const TOO_LITTLE_LEFT: Duration = Duration::from_millis(300);

/// Wait up to `max` for reads on a thread of their own; `None` when they
/// didn't end in time (they go on by themselves and change nothing) or
/// ended without a result.
fn read_within<T: Send + 'static>(max: Duration, f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    if max < TOO_LITTLE_LEFT {
        return None;
    }
    match Worker::start(move |_| f()).wait(max) {
        Poll::Ready(v) => Some(v),
        Poll::Pending | Poll::Lost => None,
    }
}

/// What else the user needs to know before taking `n` into `game`.
fn take_notes(game: &GameEntry, n: &elsewhere::Newer) -> Vec<String> {
    let mut notes = Vec::new();
    // Into the Xbox app's containers: experimental, and always asked.
    if ludonimbus_core::sync::platform(game) == "pc:xbox" || ludonimbus_core::bind::has_wgs(&game.bind) {
        notes.push(tr!(
            "写入 Xbox 版是实验性的（Xbox 应用的云同步可能把存档换回去）。",
            "Writing into the Xbox version is experimental (the Xbox app's own cloud sync may put its saves back)."
        ));
    }
    // Saved by a newer game than the one here.
    let here = sync::saves_version(game);
    let there = &n.snapshot;
    if sync::too_new(game, here.as_deref(), &there.platform, there.game_version.as_deref()) {
        let v = there.game_version.as_deref().unwrap_or_default();
        notes.push(tr!(
            "那边是游戏 {} 存的，比这里的新：旧版本的游戏读不了，先把这里的游戏更新到 {}。",
            "It was saved by version {} of the game, newer than here: an older game can't read it, so update the game here to {} first.",
            v,
            v
        ));
    }
    notes
}

/// Another version of the game (the Xbox version, played on the PC; the
/// Switch) has newer progress than the save here: ask before starting
/// (docs/archive/plan-positioning.md, section 7, S2). Taking it keeps the saves here
/// first and can be undone; keeping the save here doesn't ask about that
/// save again; where the two versions keep the same saves, the progress can
/// also be shared from now on.
///
/// Never holds the launch long: everything read for it runs within `left`,
/// what is left of the time the wrapper waits before launch, and when the
/// cloud doesn't answer in that time nothing is asked.
///
/// Whether that may have changed the saves here.
fn offer_newer_elsewhere(ctx: &Arc<Ctx>, game: &GameEntry, left: Duration) -> bool {
    let started = Instant::now();
    let (c, g) = (Arc::clone(ctx), game.clone());
    let newer = match read_within(left, move || elsewhere::newer(&c, &g)) {
        Some(Ok(Some(n))) => n,
        Some(Ok(None)) => return false,
        Some(Err(e)) => {
            log(format!("{}: checking other versions failed: {e:#}", game.key));
            return false;
        }
        None => {
            log(format!("{}: other versions not checked within {} ms; not asking", game.key, left.as_millis()));
            return false;
        }
    };
    // Sharing one progress from now on, where the two keep the same saves:
    // only when the cloud says so in time.
    let joinable = match newer.source.def {
        Some(_) => {
            let (c, g) = (Arc::clone(ctx), game.clone());
            match read_within(left.saturating_sub(started.elapsed()), move || join::suggestion(&c, &g)) {
                Some(Ok(Some(s))) if s.fit == join::Fit::Ready && elsewhere::offers(&newer.source, &s) => Some(s),
                Some(Err(e)) => {
                    log(format!("{}: can't tell whether the versions share saves: {e:#}", game.key));
                    None
                }
                _ => None,
            }
        }
        None => None,
    };
    let q = elsewhere::question(game, &newer, joinable.is_some(), &take_notes(game, &newer), chrono::Utc::now());
    let mut req = Request::new(format!("Ludonimbus · {}", q.title), q.text, "info").button("take", q.take, "a").detail(q.take_note).compare(q.compare);
    if joinable.is_some() {
        req = req.button("join", q.join, "x");
    }
    let req = req.button("keep", q.keep, "b");
    let id = newer.snapshot.id.clone();
    let result = match ask(&req).as_deref() {
        Some("take") => elsewhere::take(ctx, game, &newer.source, &id),
        Some("join") => match joinable {
            Some(s) => join_and_take(ctx, game, &s),
            None => return false,
        },
        // Keep playing with the save here; that save isn't offered again.
        _ => {
            log(format!("{}: keeps its saves; {id} of {} isn't offered again", game.key, newer.source.id));
            let _ = elsewhere::dismiss(&game.key, &id);
            return false;
        }
    };
    match result {
        Ok(out) => log(format!("{}: took {id} of {}: {out:?}", game.key, newer.source.id)),
        Err(e) => {
            log(format!("{}: taking {id} of {} failed: {e:#}", game.key, newer.source.id));
            tell(
                "Ludonimbus",
                &tr!(
                    "没能取回那边的进度：\n{e:#}\n\n游戏会用这里现在的存档启动。",
                    "The progress from there couldn't be taken:\n{e:#}\n\nThe game starts with the saves here."
                ),
                "warn",
            );
        }
    }
    true
}

/// Sync with the version of `s` from now on and continue from its
/// newest version: the user chose that progress, so where the saves here
/// differ, the line's newest one is used (the saves here stay in the cloud,
/// beside the history).
fn join_and_take(ctx: &Ctx, game: &GameEntry, s: &join::Suggestion) -> Result<Outcome> {
    match TwoSaves::of(join::accept(ctx, game, s)?) {
        // The line's newest version the conflict names, right away: still
        // only while it is (a choice carries what it was made from).
        Ok(two) => {
            let entry = config::load()?.game(&game.key).cloned().ok_or_else(|| anyhow!("{} is gone", game.key))?;
            let res = two.resolution(&Choice::Cloud).unwrap_or(Resolution::Auto);
            sync::sync(ctx, &entry, res, Trigger::PreLaunch)
        }
        Err(out) => Ok(out),
    }
}

/// `running/<key>.json`: tells the tray app (and through it the Steam plugin)
/// that this wrapper handles the game, what it is doing, and since when the
/// game runs (so the tray app can still count the playtime if this wrapper
/// is terminated). A thread writes it anew every minute while the game runs,
/// and notices when the device slept.
struct RunningLock(Arc<Mutex<Running>>);

struct Running {
    path: PathBuf,
    phase: &'static str,
    sitting: Option<Sitting>,
    /// The marker was taken away: nothing writes it again.
    gone: bool,
}

impl Running {
    fn write(&self) {
        if let Err(e) = catchup::write_marker(&self.path, self.phase, self.sitting.as_ref()) {
            log(format!("can't write {} ({e:#})", self.path.display()));
        }
    }
}

/// How often the thread looks whether the device slept.
const BEAT: Duration = Duration::from_secs(5);

impl RunningLock {
    fn create(key: &str) -> Self {
        let running = Running { path: catchup::marker_file(key), phase: "preLaunch", sitting: None, gone: false };
        running.write();
        let lock = RunningLock(Arc::new(Mutex::new(running)));
        let shared = lock.0.clone();
        // Without it the marker says when the game started, only.
        let _ = std::thread::Builder::new().name("marker".into()).spawn(move || beat(&shared));
        lock
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Running> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// "preLaunch", "playing" or "uploading". The first "playing" marks the
    /// start of the play session.
    fn phase(&self, phase: &'static str) {
        let mut r = self.lock();
        r.phase = phase;
        if phase == "playing" && r.sitting.is_none() {
            r.sitting = Some(Sitting::new(chrono::Utc::now()));
        }
        r.write();
    }

    /// The game being played, once it is, until it is recorded.
    fn sitting(&self) -> Option<Sitting> {
        self.lock().sitting
    }

    /// Mark the session as recorded so the tray app doesn't count it again.
    fn session_recorded(&self) {
        self.lock().sitting = None;
    }
}

/// Keeps the marker of a game being played up to date, until it is taken away.
fn beat(shared: &Mutex<Running>) {
    let mut written = Instant::now();
    loop {
        let slept = process::rest(BEAT);
        let mut r = shared.lock().unwrap_or_else(|e| e.into_inner());
        if r.gone {
            return;
        }
        if let Some(s) = r.sitting.as_mut() {
            s.slept(slept);
        }
        if !slept.is_zero() {
            log(format!("awake again after {}s", slept.as_secs()));
        }
        if r.sitting.is_some() && (!slept.is_zero() || written.elapsed() >= catchup::MARKER_EVERY) {
            written = Instant::now();
            r.write();
        }
    }
}

impl Drop for RunningLock {
    fn drop(&mut self) {
        let mut r = self.lock();
        r.gone = true;
        let _ = std::fs::remove_file(&r.path);
    }
}

/// A game Steam installed that Ludonimbus manages: is Steam Cloud still off
/// for it? When it reads on again the game is backup only from now on, and
/// the user is told (once: the next launch finds it backup only already).
/// When that couldn't be written down, it is backup only for this launch.
fn recheck_steam_cloud(ctx: &Ctx, game: &mut GameEntry) {
    if game.store.is_none() {
        return;
    }
    let demoted = match steamcloud::recheck(&ctx.cfg, game) {
        Ok(None) => return,
        Ok(Some(changed)) => changed,
        Err(e) => {
            log(format!("{}: Steam Cloud is on again, but that couldn't be noted: {e:#}", game.key));
            let mut g = game.clone();
            if let Some(s) = g.store.as_mut() {
                s.mode = config::StoreMode::Backup;
            }
            g
        }
    };
    *game = demoted;
    tell(
        &tr!("Ludonimbus · Steam 云存档又打开了", "Ludonimbus · Steam Cloud is on again"),
        &tr!(
            "「{}」的 Steam 云存档又打开了。在关掉它、在 Ludonimbus 里重新接管之前，Ludonimbus 只备份这个游戏的存档，不会写入。",
            "Steam Cloud is on again for \"{}\". Until it is turned off and the game is taken over again in Ludonimbus, Ludonimbus only keeps backups of its saves and writes nothing into them.",
            game.name
        ),
        "warn",
    );
}

/// How long a game waits at most for its saves to be read before it writes
/// any ([`sync::note_start`]).
const LOOK_AT_MOST: Duration = Duration::from_secs(3);

/// Note what the saves of `game` are, which starts at `since`, and then what the
/// cloud has if Steam Cloud keeps them ([`sync::note_there`]). Only the first is
/// waited for. The other goes on while the game runs, and once it is over the
/// sync after playing takes its turn, whether this one is given up or not.
fn look_as_it_starts(ctx: &Arc<Ctx>, game: &GameEntry, since: chrono::DateTime<chrono::Utc>) -> Worker<()> {
    let (ctx, game) = (ctx.clone(), game.clone());
    let (tx, read) = mpsc::channel();
    let looks = Worker::start(move |gate| {
        let at_start = sync::note_start(&game, since);
        let _ = tx.send(());
        if let Err(e) = sync::note_there(&ctx, &game, at_start, gate) {
            log(format!("{}: can't note what the cloud has as the game starts: {e:#}", game.key));
        }
    });
    let _ = read.recv_timeout(LOOK_AT_MOST);
    looks
}

fn run(args: &[String]) -> Result<i32> {
    let (key, explicit) = parse_args(args)?;
    let ctx = Ctx::load()?;
    let mut game = ctx.game(&key)?;
    recheck_steam_cloud(&ctx, &mut game);
    let lock = RunningLock::create(&key);

    let launch = match explicit.map(split_envs) {
        // Steam's %command% (Linux): Steam already changed to the shortcut's
        // start folder, and the command may begin with Proton or a tool
        // such as gamemoderun, not with the game.
        Some((envs, cmd)) if !cmd.is_empty() => {
            let exe = PathBuf::from(&cmd[0]);
            let work_dir = std::env::current_dir().unwrap_or_else(|_| exe.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from(".")));
            Launch { exe, args: cmd[1..].to_vec(), envs, work_dir }
        }
        _ => {
            ensure_exe(&mut game)?;
            let exe = game.exe.clone().expect("checked by ensure_exe");
            let work_dir = game.work_dir.clone().filter(|d| d.is_dir()).or_else(|| exe.parent().map(Path::to_path_buf)).unwrap_or_else(|| PathBuf::from("."));
            Launch { exe, args: util::split_args(&game.args), envs: Vec::new(), work_dir }
        }
    };

    // Reload the context in case ensure_exe changed the config.
    let ctx = Arc::new(Ctx::load()?);
    // What the platform counted before this session (Steam, the emulator).
    if let Err(e) = playtime::ensure(&ctx.cfg, &game) {
        log(format!("{key}: playtime: {e:#}"));
    }

    // The sync before launch when the wrapper stopped waiting for it: it
    // ends by itself, and is joined before the game's next sync.
    let before: std::cell::RefCell<Option<Worker<Result<Outcome>>>> = std::cell::RefCell::new(None);
    let join_before = || {
        if let Some(w) = before.borrow_mut().take() {
            match w.join() {
                Some(out) => log(format!("{key}: pre-launch (not waited for) {:?}", out.map_err(|e| format!("{e:#}")))),
                None => log(format!("{key}: pre-launch (not waited for) ended without a result")),
            }
        }
    };
    // Steam Cloud brings the saves of a game it keeps: nothing to do before
    // playing, and after it only a version is stored.
    if game.backup_only() {
        log(format!("{key}: Steam Cloud keeps this game's saves; no sync before launch"));
    }
    // The cloud's version the user was asked about last, now or before this launch.
    let mut asked_about = ludonimbus_core::state::game(&key).conflict.map(|c| c.cloud_id);
    // What the saves are as the game starts, once the sync before has read them.
    let mut read = None;
    if game.auto_sync && !game.backup_only() {
        let budget = Duration::from_secs(ctx.cfg.launch_wait_secs);
        let mut notice = |phase| download_notice(&game, phase);
        // One sync, as far as it is waited for.
        let mut sync = |sync: Sync| {
            let retry = matches!(sync, Sync::Once(Resolution::Auto) | Sync::Again);
            match wait_before_launch(start_sync(&ctx, &game, sync, Trigger::PreLaunch, retry), budget, &mut notice) {
                Waited::Finished(out) => Some(out),
                Waited::Lost => Some(Err(anyhow!(tr!("启动前的同步意外中止了", "The sync before launch stopped unexpectedly")))),
                Waited::GaveUp(w) => {
                    not_waited(&key, budget);
                    *before.borrow_mut() = Some(w);
                    None
                }
            }
        };
        let waiting = Instant::now();
        let first = sync(Sync::Once(Resolution::Auto));
        // Asked to stop meanwhile: no questions either.
        let mut ask = |two: &TwoSaves, why| match stopped_before_launch(&key) {
            true => Choice::Cancel,
            false => ask_which(&game, two, why),
        };
        let Some(Compared { last, asked, saves }) = ask_until_settled(&key, first, &mut ask, &mut sync) else { return Ok(0) };
        if stopped_before_launch(&key) {
            return Ok(0);
        }
        read = saves;
        let ask_more = asked.is_none();
        asked_about = asked.or(asked_about);
        match last {
            None => {}
            Some(Ok(out)) => {
                log(format!("{key}: pre-launch {out:?}"));
                let offer = ask_more && !matches!(out, Outcome::Offline { .. });
                if offer && offer_newer_elsewhere(&ctx, &game, budget.saturating_sub(waiting.elapsed())) {
                    read = None;
                }
            }
            Some(Err(e)) => {
                log(format!("{key}: pre-launch sync failed: {e:#}"));
                let text = tr!(
                    "启动前同步存档失败：\n{e:#}\n\n仍然启动游戏吗？退出游戏后会再尝试上传。",
                    "Syncing saves before launch failed:\n{e:#}\n\nStart the game anyway? Ludonimbus will try to upload again after you quit."
                );
                if !confirm("Ludonimbus", &text, &tr!("仍然启动", "Start anyway"), &tr!("不启动", "Don't start")) {
                    return Ok(0);
                }
            }
        }
    }

    let spec = spec::effective(&game);
    let quiesce: Vec<PathBuf> = spec::resolve_roots(&game, &spec)
        .map(|roots| {
            spec.quiesce_absent
                .iter()
                .filter_map(|p| spec::split_pattern(p).ok())
                .filter_map(|(root, rest)| spec::resolve_root_name(&root, &roots).map(|b| b.join(rest)))
                .collect()
        })
        .unwrap_or_default();
    // Wait until the game has finished writing (e.g. lock files released).
    let settle = || {
        if !quiesce.is_empty() {
            log(format!("{key}: waiting for save files to be released"));
            process::wait_quiesce(&quiesce, Duration::from_secs(20));
        }
    };

    // Optionally upload as soon as the game process exits, while a launcher
    // that stays open keeps the Steam session alive.
    let mut early_upload = || {
        settle();
        log(format!("{key}: game exited, uploading before the launcher closes"));
        lock.phase("uploading");
        join_before();
        match sync::sync(&ctx, &game, Resolution::Auto, Trigger::AutoExit) {
            Ok(out) => log(format!("{key}: early upload {out:?}")),
            Err(e) => log(format!("{key}: early upload failed: {e:#}")),
        }
        lock.phase("playing");
    };
    let on_game_exit: Option<&mut dyn FnMut()> = if game.auto_sync && spec.upload_on_game_exit { Some(&mut early_upload) } else { None };

    // Steam's "Stop" during the sync before launch, or the questions
    // (Linux: SIGTERM): the game isn't started.
    if stopped_before_launch(&key) {
        return Ok(0);
    }
    if launch.envs.is_empty() {
        log(format!("{key}: launching {} {:?}", launch.exe.display(), launch.args));
    } else {
        log(format!("{key}: launching {} {:?} with {:?}", launch.exe.display(), launch.args, launch.envs));
    }
    lock.phase("playing");
    let since = lock.sitting().map(|s| s.since);
    // What the saves are before the game writes: what it leaves went on from
    // those. The game doesn't wait long for that. What it writes while they
    // are still read is no version of anybody's, and then nobody can tell.
    // Whether they are kept by themselves or by hand is all the same.
    let looks = match (since, read) {
        (Some(since), Some(saves)) => {
            sync::note_start_as(&game, since, &saves);
            None
        }
        (Some(since), None) => Some(look_as_it_starts(&ctx, &game, since)),
        (None, _) => None,
    };
    let code =
        process::launch_and_wait(&launch.exe, &launch.args, &launch.envs, &launch.work_dir, &spec.wait_for, on_game_exit, &|m| log(format!("{key}: {m}")))?;
    if let Some(looks) = looks {
        looks.gate.give_up();
    }

    let sitting = lock.sitting();
    if let Some(sitting) = &sitting {
        match playtime::record_sitting(&ctx.cfg, &game, sitting, chrono::Utc::now(), playtime::Via::Steam) {
            Ok(_) => lock.session_recorded(),
            Err(e) => log(format!("{key}: playtime: {e:#}")),
        }
    }
    if game.auto_sync {
        lock.phase("uploading");
    }
    settle();
    if let Some(sitting) = &sitting {
        sync::note_end(&game, sitting);
    }
    // Without auto-sync there is no save sync to carry the playtime upload.
    if !game.auto_sync {
        playtime::upload_quietly(&ctx.cfg, &key, log);
    }

    // Handed over: the rest of the sync after playing, and what follows it
    // here, is done by the tray app or the process started for it.
    let mut handed_over = false;
    if game.auto_sync {
        // Never two syncs of one game at once.
        join_before();
        log(format!("{key}: uploading saves"));
        let budget = (!ctx.cfg.wait_for_upload).then(|| Duration::from_secs(ctx.cfg.exit_wait_secs));
        let result = match wait_after_exit(start_sync(&ctx, &game, Sync::Once(Resolution::Auto), Trigger::AutoExit, true), budget) {
            AfterExit::Finished(out) => Some(out),
            AfterExit::Lost => Some(Err(anyhow!(tr!("退出后的同步意外中止了", "The sync after playing stopped unexpectedly")))),
            AfterExit::Running(w) if hand_over(&key) => {
                handed_over = true;
                match stop_after_hand_over(w, STOP_AFTER_HAND_OVER) {
                    Poll::Ready(out) => log(format!("{key}: stopped after the hand-over: {:?}", out.map_err(|e| format!("{e:#}")))),
                    Poll::Lost => log(format!("{key}: the sync after playing ended without a result")),
                    Poll::Pending => log(format!("{key}: still uploading; whoever took over goes on from what got through")),
                }
                None
            }
            AfterExit::Running(w) => {
                log(format!("{key}: waiting for the upload to finish"));
                Some(w.join().unwrap_or_else(|| Err(anyhow!(tr!("退出后的同步意外中止了", "The sync after playing stopped unexpectedly")))))
            }
        };
        match result {
            None => {}
            Some(Ok(Outcome::Conflict { cloud, who_changed, .. })) => {
                log(format!("{key}: post-exit conflict"));
                let (name, device) = (&game.name, &cloud.device_name);
                // The user started without it, or didn't hear of it: the cloud
                // couldn't be reached then, or has several newest ones. The clock of
                // that device may be ahead.
                let from_before = asked_about.as_ref() == Some(&cloud.id) || since.is_some_and(|since| cloud.created_at < since);
                let happened = match who_changed {
                    // Nothing was saved while playing.
                    WhoChanged::Cloud => only_theirs(&game),
                    WhoChanged::Unknown => tr!(
                        "「{name}」这里的存档和云端来自 {device} 的那份不一样，看不出一份是不是接着另一份玩的。\n\n两份存档都已保存到云端。",
                        "The saves of \"{name}\" here and the ones from {device} in the cloud differ, and nobody can tell whether one went on from the other.\n\nBoth are kept in the cloud."
                    ),
                    WhoChanged::Both | WhoChanged::Anew if from_before => tr!(
                        "「{name}」这里的存档，和 {device} 在这次启动前存的那份，是两份不同的进度，都已保存到云端。",
                        "The saves of \"{name}\" here and the ones {device} made before this launch are different progress. Both are kept in the cloud."
                    ),
                    WhoChanged::Both | WhoChanged::Anew => tr!(
                        "玩游戏期间，{device} 也上传了「{name}」的新存档。\n\n两份存档都已保存到云端。",
                        "While you were playing, {device} also uploaded new saves of \"{name}\".\n\nBoth are kept in the cloud."
                    ),
                };
                let what_now = tr!(
                    "下次启动时会让你选择使用哪一份，也可以在 Ludonimbus 里处理。",
                    "You'll be asked which one to use the next time you start the game, or you can sort it out in Ludonimbus."
                );
                tell(&title_of(who_changed), &tr!("{happened}{what_now}", "{happened} {what_now}"), "warn");
            }
            Some(Ok(out)) => log(format!("{key}: post-exit {out:?}")),
            Some(Err(e)) => {
                log(format!("{key}: post-exit sync failed: {e:#}"));
                let _ = ludonimbus_core::state::update_game(&key, |g| g.last_error = Some(format!("{e:#}")));
            }
        }
    }
    if handed_over {
        return Ok(code);
    }
    // Achievements earned in this session are recorded and uploaded even
    // when the tray app isn't running (popups are the tray app's job).
    ludonimbus_core::achievements::after_exit(&ctx, &game);
    // No tray app (Xbox full screen experience, Deck Game Mode): do its work.
    if !catchup::app_running() {
        drop(lock);
        catchup::stale_runners(&ctx.cfg, Some(&key), &|m| log(m));
        catchup::screenshots(&ctx.cfg, &key, &|m| log(m));
    }
    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ludonimbus_core::cloud::store::{Entry, Store};
    use ludonimbus_core::cloud::{Cloud, Unavailable};
    use ludonimbus_core::state;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    #[test]
    fn questions_about_two_saves_get_a_window_on_the_desktop() {
        let plain = Request::new("Ludonimbus", "Can't find the game", "warn").button("ok", "OK", "a");
        let two = plain.clone().compare(prompt::Compare::default());
        assert_eq!(asker(true, &plain), Asker::FullScreen);
        assert_eq!(asker(true, &two), Asker::FullScreen);
        assert_eq!(asker(false, &two), Asker::Window);
        assert_eq!(asker(false, &plain), Asker::System);
        // Never long before a system dialog takes over.
        assert!(DIALOG_OPENS_WITHIN <= Duration::from_secs(5));
    }

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// A stand-in for a sync: goes through `phases`, each for so many
    /// milliseconds, and ends with "done"; once the waiting is given up it
    /// stops ("stopped").
    fn fake(phases: &[(Phase, u64)]) -> Worker<&'static str> {
        let phases = phases.to_vec();
        Worker::start(move |gate: &Gate| {
            for (phase, length) in phases {
                if phase == Phase::Applying {
                    if !gate.start_applying() {
                        return "stopped";
                    }
                } else {
                    gate.set_phase(phase);
                }
                let end = Instant::now() + ms(length);
                while Instant::now() < end {
                    if gate.given_up() {
                        return "stopped";
                    }
                    std::thread::sleep(ms(5));
                }
            }
            gate.set_phase(Phase::Done);
            "done"
        })
    }

    fn downloading() -> Phase {
        Phase::Downloading { done: 0, total: 10 }
    }

    /// The window shown while downloading, as far as the waiting sees it.
    struct FakeNotice {
        gate: Gate,
        /// What the user does, given what the sync does.
        user: fn(Phase) -> Answer,
        closed: Arc<AtomicBool>,
    }

    impl Notice for FakeNotice {
        fn answer(&mut self) -> Answer {
            (self.user)(self.gate.phase())
        }
    }

    impl Drop for FakeNotice {
        fn drop(&mut self) {
            self.closed.store(true, Ordering::SeqCst);
        }
    }

    /// Wait like the wrapper before launch, with a window that does what
    /// `user` says (none: it can't be shown). Returns how it ended, how
    /// often a window was asked for, and whether it was closed again.
    fn before_launch(worker: Worker<&'static str>, budget: Duration, user: Option<fn(Phase) -> Answer>) -> (Waited<&'static str>, usize, bool) {
        let gate = worker.gate.clone();
        let asked = Arc::new(AtomicUsize::new(0));
        let closed = Arc::new(AtomicBool::new(false));
        let (a, c) = (asked.clone(), closed.clone());
        let waited = wait_before_launch(worker, budget, &mut |phase| {
            assert!(matches!(phase, Phase::Downloading { .. }), "a window only for a download, not {phase:?}");
            a.fetch_add(1, Ordering::SeqCst);
            user.map(|user| Box::new(FakeNotice { gate: gate.clone(), user, closed: c.clone() }) as Box<dyn Notice>)
        });
        (waited, asked.load(Ordering::SeqCst), closed.load(Ordering::SeqCst))
    }

    fn finished(w: Waited<&'static str>) -> &'static str {
        match w {
            Waited::Finished(v) => v,
            Waited::GaveUp(_) => panic!("expected it to be waited for, it was given up"),
            Waited::Lost => panic!("expected a result, it was lost"),
        }
    }

    fn gave_up(w: Waited<&'static str>) -> Worker<&'static str> {
        match w {
            Waited::GaveUp(worker) => worker,
            Waited::Finished(v) => panic!("expected it to be given up, it ended with {v}"),
            Waited::Lost => panic!("expected it to be given up, it was lost"),
        }
    }

    #[test]
    fn a_sync_that_ends_in_time_is_waited_for() {
        let (w, asked, _) = before_launch(fake(&[(Phase::Checking, 20), (downloading(), 20), (Phase::Applying, 20)]), ms(2000), None);
        assert_eq!(finished(w), "done");
        assert_eq!(asked, 0);
    }

    #[test]
    fn checking_or_uploading_past_the_time_is_given_up() {
        for phase in [Phase::Checking, Phase::Uploading] {
            let start = Instant::now();
            let (w, asked, _) = before_launch(fake(&[(phase, 5000)]), ms(100), None);
            let worker = gave_up(w);
            assert!(start.elapsed() < ms(1000));
            assert_eq!(asked, 0);
            assert!(worker.gate.given_up());
            // It stops by itself, and is joined before the next sync.
            assert_eq!(worker.join(), Some("stopped"));
        }
    }

    #[test]
    fn the_pause_before_trying_again_is_part_of_the_time() {
        let worker = Worker::start(|gate: &Gate| {
            let attempt = || {
                // As a sync that ends without reaching the cloud.
                gate.set_phase(Phase::Done);
                Ok(Outcome::Offline { message: "no".into() })
            };
            retrying(&[Duration::from_secs(5)], true, gate, attempt, &|_| {}).is_ok()
        });
        let start = Instant::now();
        match wait_before_launch(worker, ms(100), &mut |_| panic!("no window while checking")) {
            Waited::GaveUp(w) => assert_eq!(w.join(), Some(true)),
            _ => panic!("expected it to be given up"),
        }
        assert!(start.elapsed() < ms(1000));
    }

    #[test]
    fn a_download_past_the_time_is_waited_for_without_a_window() {
        let (w, asked, _) = before_launch(fake(&[(downloading(), 250), (Phase::Applying, 20)]), ms(50), None);
        assert_eq!(finished(w), "done");
        assert_eq!(asked, 1);
    }

    #[test]
    fn the_user_can_stop_waiting_for_a_download() {
        let (w, asked, closed) = before_launch(fake(&[(downloading(), 5000)]), ms(50), Some(|_| Answer::PlayLocal));
        let worker = gave_up(w);
        assert_eq!(asked, 1);
        assert!(closed, "the window is closed");
        assert_eq!(worker.join(), Some("stopped"));
    }

    #[test]
    fn a_download_that_ends_first_closes_the_window() {
        let (w, asked, closed) = before_launch(fake(&[(downloading(), 200), (Phase::Applying, 20)]), ms(50), Some(|_| Answer::Open));
        assert_eq!(finished(w), "done");
        assert_eq!(asked, 1);
        assert!(closed);
    }

    #[test]
    fn replacing_the_saves_is_waited_for_even_when_the_user_stops_waiting() {
        let user: fn(Phase) -> Answer = |p| if p == Phase::Applying { Answer::PlayLocal } else { Answer::Open };
        let worker = fake(&[(downloading(), 150), (Phase::Applying, 150)]);
        let gate = worker.gate.clone();
        let (w, _, closed) = before_launch(worker, ms(50), Some(user));
        assert_eq!(finished(w), "done");
        assert!(!gate.given_up());
        assert!(closed);
        // An upload after it (the version that settles a conflict) isn't
        // waited for.
        let worker = fake(&[(downloading(), 150), (Phase::Applying, 150), (Phase::Uploading, 5000)]);
        let start = Instant::now();
        let (w, _, _) = before_launch(worker, ms(50), Some(user));
        let worker = gave_up(w);
        assert!(start.elapsed() < ms(1000));
        assert_eq!(worker.join(), Some("stopped"));
    }

    #[test]
    fn a_window_that_doesnt_show_means_waiting_for_the_download() {
        let (w, asked, _) = before_launch(fake(&[(downloading(), 200), (Phase::Applying, 20)]), ms(50), Some(|_| Answer::Gone));
        assert_eq!(finished(w), "done");
        assert_eq!(asked, 1);
    }

    #[test]
    fn after_exit_the_upload_is_waited_for_a_while() {
        match wait_after_exit(fake(&[(Phase::Uploading, 20)]), Some(ms(2000))) {
            AfterExit::Finished(v) => assert_eq!(v, "done"),
            _ => panic!("expected it to end in time"),
        }
        // Past the time it goes on: it is handed over, not given up.
        match wait_after_exit(fake(&[(Phase::Uploading, 300)]), Some(ms(50))) {
            AfterExit::Running(w) => {
                assert!(!w.gate.given_up());
                assert_eq!(w.join(), Some("done"));
            }
            _ => panic!("expected it to be still running"),
        }
        // "Always wait for the upload".
        match wait_after_exit(fake(&[(Phase::Uploading, 200)]), None) {
            AfterExit::Finished(v) => assert_eq!(v, "done"),
            _ => panic!("expected it to be waited for"),
        }
    }

    #[test]
    fn newer_progress_elsewhere_is_only_looked_for_within_the_time_left() {
        // Answered in time.
        assert_eq!(read_within(ms(2000), || 7), Some(7));
        // The cloud is slow today: nothing is asked, and the launch goes on.
        let started = Instant::now();
        assert_eq!(
            read_within(ms(400), || {
                std::thread::sleep(ms(1500));
                7
            }),
            None
        );
        assert!(started.elapsed() < ms(1200), "waited {:?}", started.elapsed());
        // Almost nothing left of the time before launch: not even started.
        let ran = Arc::new(AtomicBool::new(false));
        let r = Arc::clone(&ran);
        assert_eq!(read_within(ms(100), move || r.store(true, Ordering::SeqCst)), None);
        std::thread::sleep(ms(50));
        assert!(!ran.load(Ordering::SeqCst));
    }

    fn words(s: &str) -> Vec<String> {
        s.split_whitespace().map(str::to_string).collect()
    }

    #[test]
    fn only_the_wrappers_own_finish_counts() {
        assert_eq!(finishing(&words("--finish celeste")), Some("celeste"));
        assert_eq!(finishing(&words("--game celeste")), None);
        // The game's own `--finish`, after `--`.
        assert_eq!(finishing(&words("--game celeste -- /games/celeste --finish now")), None);
        assert_eq!(finishing(&words("--game celeste -- --finish")), None);
        assert_eq!(finishing(&words("--finish")), None);
    }

    #[test]
    fn variables_in_front_of_the_command_are_the_games_environment() {
        let (envs, cmd) = split_envs(words("MANGOHUD=1 DXVK_HUD=fps,frametimes gamemoderun /proton run game.exe A=B"));
        assert_eq!(envs, vec![("MANGOHUD".to_string(), "1".to_string()), ("DXVK_HUD".to_string(), "fps,frametimes".to_string())]);
        assert_eq!(cmd, words("gamemoderun /proton run game.exe A=B"));
        // A program is never taken for a variable.
        for cmd in ["/opt/a=b/game", r"C:\Games\a=b\game.exe", "=x game", "1X=2 game"] {
            assert_eq!(split_envs(words(cmd)), (Vec::new(), words(cmd)), "{cmd}");
        }
        assert_eq!(split_envs(words("FOO=")), (vec![("FOO".to_string(), String::new())], Vec::new()));
    }

    #[test]
    fn a_sync_handed_over_stops_at_a_safe_point() {
        // Uploading: it stops at its next step.
        let start = Instant::now();
        assert!(matches!(stop_after_hand_over(fake(&[(Phase::Uploading, 5000)]), ms(2000)), Poll::Ready("stopped")));
        assert!(start.elapsed() < ms(1000));
        // Replacing the saves is waited for, then it stops before the next step.
        let worker = fake(&[(downloading(), 20), (Phase::Applying, 600), (Phase::Uploading, 5000)]);
        let gate = worker.gate.clone();
        let start = Instant::now();
        while gate.phase() != Phase::Applying {
            assert!(start.elapsed() < ms(5000), "it never got to replacing the saves");
            std::thread::sleep(ms(2));
        }
        let start = Instant::now();
        assert!(matches!(stop_after_hand_over(worker, ms(2000)), Poll::Ready("stopped")));
        assert!(start.elapsed() >= ms(300), "the saves were being replaced");
        assert!(gate.given_up());
        // Work that doesn't stop (an upload under way) gets `max`, no more.
        let busy = Worker::start(|_: &Gate| {
            std::thread::sleep(ms(3000));
            "done"
        });
        let start = Instant::now();
        assert!(matches!(stop_after_hand_over(busy, ms(100)), Poll::Pending));
        assert!(start.elapsed() < ms(1000));
    }

    #[test]
    fn tries_again_only_while_the_cloud_isnt_reached() {
        let waits = [ms(10), ms(10)];
        let offline = || Outcome::Offline { message: "no".into() };
        let queued = || Outcome::Queued { id: "q".into(), reason: "later".into() };
        let tries = |launching: bool, gate: &Gate, out: &dyn Fn() -> Outcome| {
            let mut n = 0;
            let attempt = || {
                n += 1;
                Ok(out())
            };
            retrying(&waits, launching, gate, attempt, &|_| {}).unwrap();
            n
        };
        assert_eq!(tries(true, &Gate::new(), &offline), 3);
        // Before launch a version kept for after the game is no reason.
        assert_eq!(tries(true, &Gate::new(), &queued), 1);
        assert_eq!(tries(false, &Gate::new(), &queued), 3);
        assert_eq!(tries(true, &Gate::new(), &|| Outcome::UpToDate), 1);
        // Nobody waits any more: no more tries.
        let gate = Gate::new();
        gate.give_up();
        assert_eq!(tries(true, &gate, &offline), 1);
        // Given up during a pause: it ends right away.
        let gate = Gate::new();
        let other = gate.clone();
        let stop = std::thread::spawn(move || {
            std::thread::sleep(ms(50));
            other.give_up();
        });
        let start = Instant::now();
        let mut n = 0;
        let attempt = || {
            n += 1;
            Ok(offline())
        };
        retrying(&[Duration::from_secs(5), Duration::from_secs(5)], true, &gate, attempt, &|_| {}).unwrap();
        stop.join().unwrap();
        assert_eq!(n, 1);
        assert!(start.elapsed() < ms(1000));
    }

    /// The question about the saves here ("here") and version `id`.
    fn conflict(id: &str) -> Outcome {
        let cloud = serde_json::from_value(serde_json::json!({
            "id": id, "parent": null, "deviceId": "d", "deviceName": "LAPTOP", "createdAt": "2026-11-28T10:00:00Z",
            "trigger": "auto-exit", "contentHash": "c", "totalSize": 1, "fileCount": 1
        }))
        .unwrap();
        Outcome::Conflict { local_files: 1, local_size: 1, local_hash: "here".into(), local_at: None, cloud, older_app: None, who_changed: WhoChanged::Both }
    }

    #[test]
    fn a_launch_choice_carries_the_two_saves_it_showed() {
        let seen = Some(sync::Seen { cloud: "01CLOUD".into(), local: "here".into() });
        let Ok(mut two) = TwoSaves::of(conflict("01CLOUD")) else { panic!("a conflict") };
        assert_eq!(two.resolution(&Choice::Cloud), Some(Resolution::UseCloud(seen.clone())));
        assert_eq!(two.resolution(&Choice::Local), Some(Resolution::UseLocal(seen.clone())));
        assert_eq!(two.resolution(&Choice::Cancel), None);
        // Nothing here that could be used.
        two.local_files = 0;
        assert_eq!(two.resolution(&Choice::Cloud), Some(Resolution::UseCloud(seen)));
        assert_eq!((two.resolution(&Choice::Local), two.resolution(&Choice::Cancel)), (None, None));
        assert!(TwoSaves::of(Outcome::UpToDate).is_err());
    }

    /// What was asked and synced before launch, one word each, and how it
    /// ended: `first` is what the first sync says, `then` what the ones after
    /// it do (`None`: not waited for), `answers` what the user picks.
    fn asked_until_settled<const N: usize>(first: Outcome, answers: [Choice; N], then: Vec<Option<Result<Outcome>>>) -> (Vec<String>, String) {
        let story = std::cell::RefCell::new(Vec::new());
        let (mut answers, mut then) = (answers.into_iter(), then.into_iter());
        let mut ask = |two: &TwoSaves, why| {
            story.borrow_mut().push(format!("ask about {} ({why:?})", two.cloud.id));
            answers.next().expect("one question too many")
        };
        let mut sync = |sync: Sync| {
            story.borrow_mut().push(match sync {
                Sync::Once(Resolution::UseCloud(seen)) => format!("take {}", seen.unwrap().cloud),
                Sync::Once(Resolution::UseLocal(seen)) => format!("keep these over {}", seen.unwrap().cloud),
                Sync::Once(Resolution::Auto) => "sync".to_string(),
                Sync::Again => "compare".to_string(),
            });
            then.next().expect("one sync too many")
        };
        let end = match ask_until_settled("g", Some(Ok(first)), &mut ask, &mut sync) {
            None => "not started".to_string(),
            Some(Compared { last: None, .. }) => "started, not waited for".to_string(),
            Some(Compared { last: Some(Ok(out)), asked, .. }) => format!("started, asked about {asked:?}, {out:?}"),
            Some(Compared { last: Some(Err(e)), .. }) => format!("says {e}"),
        };
        assert!(answers.next().is_none() && then.next().is_none(), "{end}");
        (story.into_inner(), end)
    }

    fn pulled(id: &str) -> Outcome {
        Outcome::Pulled { id: id.into(), device: "LAPTOP".into(), created_at: chrono::Utc::now() }
    }

    #[test]
    fn every_newest_version_is_asked_about_before_the_game_starts() {
        let done = |out| Some(Ok(out));
        // Nothing to ask.
        assert_eq!(asked_until_settled(Outcome::UpToDate, [], vec![]), (vec![], "started, asked about None, UpToDate".into()));
        // The one picked was one of two: the other one is asked about too.
        let (story, end) = asked_until_settled(
            conflict("A"),
            [Choice::Cloud, Choice::Local],
            vec![done(pulled("A")), done(conflict("B")), done(Outcome::Uploaded { id: "C".into() }), done(Outcome::UpToDate)],
        );
        assert_eq!(story, ["ask about A (First)", "take A", "compare", "ask about B (OneMore)", "keep these over B", "compare"]);
        assert_eq!(end, "started, asked about Some(\"B\"), UpToDate");
        // Not started once the user says so, with what they picked before done.
        let (story, end) = asked_until_settled(conflict("A"), [Choice::Cloud, Choice::Cancel], vec![done(pulled("A")), done(conflict("B"))]);
        assert_eq!((story.len(), end.as_str()), (4, "not started"));
        // Another device uploaded while the user chose: nothing was done.
        let changed = Outcome::Changed { cloud: None, local: false };
        let (story, _) = asked_until_settled(
            conflict("A"),
            [Choice::Cloud, Choice::Cloud],
            vec![done(changed), done(conflict("B")), done(pulled("B")), done(Outcome::UpToDate)],
        );
        assert_eq!(story[2..4], ["compare", "ask about B (ChangedMeanwhile)"]);
    }

    #[test]
    fn a_cloud_that_goes_away_between_two_questions_keeps_no_game_from_starting() {
        let done = |out| Some(Ok(out));
        // It can't be reached any more: there is nothing to compare with.
        for out in [Outcome::Offline { message: "gone".into() }, Outcome::Queued { id: "A2".into(), reason: "gone".into() }] {
            let (story, end) = asked_until_settled(conflict("A"), [Choice::Local], vec![done(out)]);
            assert_eq!((story.len(), end.starts_with("started")), (2, true), "{end}");
        }
        let gone = || Outcome::Offline { message: "gone".into() };
        let (story, end) = asked_until_settled(conflict("A"), [Choice::Cloud], vec![done(pulled("A")), done(gone())]);
        assert_eq!((story.len(), end.starts_with("started")), (3, true), "{end}");
        // The cloud's were picked and didn't come: the game doesn't start with
        // the others, or with none, without a word.
        let (story, end) = asked_until_settled(conflict("A"), [Choice::Cloud], vec![done(gone())]);
        assert_eq!((story.len(), end.as_str()), (2, "says gone"));
        // Too slow, for what was picked or for the comparison after it.
        let (story, end) = asked_until_settled(conflict("A"), [Choice::Local], vec![None]);
        assert_eq!((story.len(), end.as_str()), (2, "started, not waited for"));
        let (story, end) = asked_until_settled(conflict("A"), [Choice::Cloud], vec![done(pulled("A")), None]);
        assert_eq!((story.len(), end.as_str()), (3, "started, not waited for"));
        // An error is told, as that of the first sync is.
        let broken = || Some(Err(anyhow!("broken")));
        let (_, end) = asked_until_settled(conflict("A"), [Choice::Cloud], vec![done(pulled("A")), broken()]);
        assert_eq!(end, "says broken");
        let (_, end) = asked_until_settled(conflict("A"), [Choice::Cloud], vec![broken()]);
        assert_eq!(end, "says broken");
    }

    /// A cloud that takes its time: it answers once the other end is gone.
    struct Slow(std::sync::Mutex<mpsc::Receiver<()>>);

    impl Slow {
        fn answer<T>(&self) -> Result<T> {
            let _ = self.0.lock().unwrap().recv();
            Err(Unavailable("out of reach".into()).into())
        }
    }

    impl Store for Slow {
        fn kind(&self) -> &'static str {
            "slow"
        }
        fn label(&self) -> String {
            "slow".into()
        }
        fn check(&self) -> Result<()> {
            self.answer()
        }
        fn list(&self, _: &str) -> Result<Vec<Entry>> {
            self.answer()
        }
        fn read(&self, _: &str) -> Result<Option<Vec<u8>>> {
            self.answer()
        }
        fn download(&self, _: &str, _: &Path) -> Result<()> {
            self.answer()
        }
        fn write(&self, _: &str, _: &[u8]) -> Result<()> {
            self.answer()
        }
        fn upload(&self, _: &str, _: &Path) -> Result<()> {
            self.answer()
        }
        fn remove(&self, _: &str) -> Result<()> {
            self.answer()
        }
    }

    /// What the game writes isn't what it began with: it waits until its saves were
    /// read. It doesn't wait for the cloud, which is looked at while it runs.
    #[test]
    fn a_game_waits_for_its_saves_to_be_read_but_not_for_the_cloud() {
        let tmp = tempfile::tempdir().unwrap();
        std::env::set_var("LUDONIMBUS_HOME", tmp.path().join("home"));
        std::fs::write(tmp.path().join("slot1.sav"), "level 1").unwrap();
        let game = GameEntry {
            key: "tale".into(),
            saves: vec!["{data}/*.sav".into()],
            roots: [("data".to_string(), tmp.path().to_string_lossy().into_owned())].into(),
            auto_sync: true,
            store: Some(config::StoreLink { account: "1".into(), appid: 7, ..Default::default() }),
            ..Default::default()
        };
        // Synced before: otherwise nobody looks.
        state::update_game("tale", |g| g.last_synced_id = Some("1".into())).unwrap();
        let (open, closed) = mpsc::channel();
        let cloud = Cloud::new(Box::new(Slow(std::sync::Mutex::new(closed))), "a", "A");
        let ctx = Arc::new(Ctx::with_cloud(config::AppConfig::default(), cloud));

        let (since, called) = (chrono::Utc::now(), Instant::now());
        let looks = look_as_it_starts(&ctx, &game, since);
        let waited = called.elapsed();
        let seen = state::game("tale").watched.unwrap();
        assert_eq!((seen.since, seen.before.is_some()), (since, true));
        assert!(matches!(looks.wait(ms(100)), Poll::Pending), "nobody looks at the cloud");
        assert!(waited < LOOK_AT_MOST, "waited for the cloud: {waited:?}");
        drop(open);
        assert!(looks.join().is_some());
    }

    #[test]
    fn a_question_says_why_it_is_asked() {
        use WhoChanged::{Anew, Both, Cloud, Unknown};
        for who in [Both, Cloud] {
            assert!(why_asked(Why::First, who, None).is_empty());
            for why in [Why::ChangedMeanwhile, Why::OneMore] {
                assert_eq!(why_asked(why, who, None).len(), 1);
            }
        }
        assert_ne!(why_asked(Why::ChangedMeanwhile, Both, None), why_asked(Why::OneMore, Both, None));
        // Whose saves it is about, by the name the user gave that device.
        let notes = why_asked(Why::OneMore, Unknown, Some("Deck"));
        assert_eq!(notes.len(), 2);
        assert_eq!(notes[1].matches("Deck").count(), 2, "{notes:?}");
        // No device can help it: that nobody can tell is said, and no more.
        assert_eq!((why_asked(Why::First, Unknown, None).len(), why_asked(Why::OneMore, Unknown, None).len()), (1, 2));
        // The user knows, and is reminded of what they chose.
        let anew = why_asked(Why::First, Anew, None);
        assert!(anew.len() == 1 && anew != why_asked(Why::First, Unknown, None), "{anew:?}");
        assert_eq!((why_asked(Why::OneMore, Anew, None).len(), title_of(Anew)), (2, title_of(Unknown)));
    }
}
