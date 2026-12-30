//! A system notification while the app sits in the tray
//! (docs/archive/plan-positioning.md, section 6): a game that isn't brought up to
//! date by itself (it doesn't start through Steam, `overview::auto_pull`)
//! got newer saves on its own line in the cloud. One per game and cloud
//! version; clicking it opens the app on the game's page, where 「取回」
//! takes them. Turned off in Settings (`cloud_newer_notifications`).
//!
//! Nothing is asked of the cloud for this: it goes by the checks that
//! happen anyway (the library's checks after a game ends and every ten
//! minutes, `commands::saves::check_game`), within docs/archive/plan-v2.md,
//! section 5.6. Checks close together (the library checks every game) are
//! told as one: a few games one by one, more as one notification that opens
//! the library. The watcher's round of online auto-sync (`sync::auto`) checks
//! the games another device just uploaded, so this works with the window
//! hidden too; it also says when auto-sync brought saves here
//! ([`auto_pulled`]) and when another device moved on a game that is open
//! here ([`while_open`]). Whether a check or a sync in the background finds
//! that the saves here and the cloud's differ, the user is told that they
//! have to choose ([`conflict`]).

use crate::commands::overview::auto_pull;
use chrono::{DateTime, Utc};
use ludonimbus_core::config::GameEntry;
use ludonimbus_core::sync::{Outcome, Status, StatusReport, WhoChanged};
use ludonimbus_core::{logger, notices, tr};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

/// A newer version of a game's line, to tell the user about.
#[derive(Clone)]
struct Newer {
    key: String,
    name: String,
    id: String,
    device: String,
    at: DateTime<Utc>,
}

/// What waits to be told, and whether a pass to tell it is on its way.
struct Queue {
    items: Vec<Newer>,
    flushing: bool,
}

static QUEUE: Mutex<Queue> = Mutex::new(Queue { items: Vec::new(), flushing: false });

/// How long checks are gathered before they are told.
const GATHER: Duration = Duration::from_secs(3);
/// More games than this at once are one notification.
const ONE_BY_ONE: usize = 3;

/// Whether the user is looking at the app: its window is shown and not
/// minimized. The game's status says it there.
fn looking(app: &AppHandle) -> bool {
    app.get_webview_window("main").is_some_and(|w| w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false))
}

/// After a check of game `g`: tell the user when its own line has a newer
/// version that won't come by itself, or one they have to choose about, once
/// per version.
pub fn after_check(app: &AppHandle, enabled: bool, g: &GameEntry, report: &StatusReport) {
    let Some(head) = report.head.as_ref().filter(|_| !auto_pull(g)) else { return };
    match report.status {
        Status::CloudNewer => {}
        Status::Conflict => return conflict(app, enabled, g, &head.id, report.who_changed.unwrap_or_default()),
        _ => return,
    }
    let newer = Newer { key: g.key.clone(), name: g.name.clone(), id: head.id.clone(), device: head.device_name.clone(), at: head.created_at };
    if !enabled || looking(app) {
        // Shown in the app (or not wanted): not told again later.
        notices::note_told(&[(newer.key, newer.id)]);
        return;
    }
    if notices::told().get(&newer.key) == Some(&newer.id) {
        return;
    }
    let mut q = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    q.items.retain(|n| n.key != newer.key);
    q.items.push(newer);
    if q.flushing {
        return;
    }
    q.flushing = true;
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(GATHER);
        let items = {
            let mut q = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
            q.flushing = false;
            std::mem::take(&mut q.items)
        };
        tell(&app, items);
    });
}

fn tell(app: &AppHandle, items: Vec<Newer>) {
    let fresh = notices::note_told(&items.iter().map(|n| (n.key.clone(), n.id.clone())).collect::<Vec<_>>());
    let items: Vec<Newer> = items.into_iter().zip(fresh).filter_map(|(n, f)| f.then_some(n)).collect();
    if items.is_empty() {
        return;
    }
    let shown = if items.len() <= ONE_BY_ONE {
        items
            .iter()
            .map(|n| {
                show(
                    app,
                    &tr!("《{}》云端有更新", "Newer saves of {} in the cloud", n.name),
                    &format!("{} · {}", n.device, notices::ago(n.at)),
                    Some(n.key.clone()),
                )
            })
            .collect()
    } else {
        let names: Vec<&str> = items.iter().take(ONE_BY_ONE).map(|n| n.name.as_str()).collect();
        vec![show(app, &tr!("{} 个游戏云端有更新", "{} games have newer saves in the cloud", items.len()), &format!("{}…", names.join("、")), None)]
    };
    for r in shown {
        if let Err(e) = r {
            logger::log("notify", format!("the notification wasn't shown: {e:#}"));
        }
    }
}

/// After a sync of game `g` in the background: tell the user when they have
/// to choose.
pub fn after_sync(app: &AppHandle, enabled: bool, g: &GameEntry, out: &Outcome) {
    if let Outcome::Conflict { cloud, who_changed, .. } = out {
        conflict(app, enabled, g, &cloud.id, *who_changed);
    }
}

/// The saves here and the cloud's version `cloud_id` differ, or only the
/// cloud's versions do: nothing was written, and the game waits for the user's
/// choice. Told while the app sits in the tray, once per cloud version.
fn conflict(app: &AppHandle, enabled: bool, g: &GameEntry, cloud_id: &str, who_changed: WhoChanged) {
    // Shown in the app (or not wanted): not told again later.
    if !notices::once(format!("conflict:{}", g.key), cloud_id) || !enabled || looking(app) {
        return;
    }
    let title = match who_changed {
        WhoChanged::Cloud => tr!("《{}》云端有几份不同的进度", "{}: the cloud has several saves that differ", g.name),
        WhoChanged::Both | WhoChanged::Anew | WhoChanged::Unknown => tr!("《{}》本机和云端的存档不一样", "{}: the saves here and in the cloud differ", g.name),
    };
    let body = tr!("没有自动写入。在 Ludonimbus 里选用哪一份", "Nothing was written by itself. Choose which to use in Ludonimbus");
    if let Err(e) = show(app, &title, &body, Some(g.key.clone())) {
        logger::log("notify", format!("the notification wasn't shown: {e:#}"));
    }
}

/// Online auto-sync brought another device's saves while the app sits in
/// the tray: said once, with where they came from (「撤销」 is on the
/// game's page for a day).
pub fn auto_pulled(app: &AppHandle, enabled: bool, g: &GameEntry, device: &str) {
    if !enabled || looking(app) {
        return;
    }
    let title = tr!("《{}》已取回 {} 的存档", "{}: saves from {} brought here", g.name, device);
    let body = tr!("联网自动同步。游戏页可以撤销", "Online auto-sync. It can be undone on the game's page");
    if let Err(e) = show(app, &title, &body, Some(g.key.clone())) {
        logger::log("notify", format!("the notification wasn't shown: {e:#}"));
    }
}

/// Another device moved on while the game is open here: what it goes on from
/// is the old progress. Told once per version, also while the window is shown
/// (the game is in front of it).
pub fn while_open(app: &AppHandle, enabled: bool, g: &GameEntry, report: &StatusReport) {
    let Some((id, text)) = notices::newer_elsewhere(g, report) else { return };
    if !enabled || !notices::once(format!("open:{}", g.key), &id) {
        return;
    }
    if let Err(e) = show(app, &tr!("《{}》", "{}", g.name), &text, Some(g.key.clone())) {
        logger::log("notify", format!("the notification wasn't shown: {e:#}"));
    }
}

/// Clicked: the app, on the game's page (or the library).
fn open(app: &AppHandle, key: Option<&str>) {
    crate::show_main(app);
    if let Some(key) = key {
        let _ = app.emit("open-game", key.to_string());
    }
}

/// A toast in the Action Center, under the app's name: the installer's
/// Start menu shortcut carries the app's id (Tauri's NSIS installer sets
/// it to the bundle identifier). A development build has no shortcut and
/// borrows PowerShell's, as Tauri's notification plugin does.
#[cfg(windows)]
fn show(app: &AppHandle, title: &str, body: &str, key: Option<String>) -> anyhow::Result<()> {
    use windows::core::HSTRING;
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::Foundation::TypedEventHandler;
    use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
    const POWERSHELL: &str = "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\WindowsPowerShell\\v1.0\\powershell.exe";
    let escape = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let xml = format!(
        r#"<toast launch="ludonimbus"><visual><binding template="ToastGeneric"><text>{}</text><text>{}</text></binding></visual></toast>"#,
        escape(title),
        escape(body)
    );
    let doc = XmlDocument::new()?;
    doc.LoadXml(&HSTRING::from(xml))?;
    let toast = ToastNotification::CreateToastNotification(&doc)?;
    let clicked = app.clone();
    toast.Activated(&TypedEventHandler::new(move |_, _| {
        open(&clicked, key.as_deref());
        Ok(())
    }))?;
    let id = if tauri::is_dev() { POWERSHELL.to_string() } else { app.config().identifier.clone() };
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(id))?.Show(&toast)?;
    Ok(())
}

/// Through `notify-send` (libnotify), which waits for a click on the
/// notification and says so. One that can't take an action shows the
/// notification without it. In Game Mode, where nothing shows those, through
/// the Decky plugin when it is there ([`notices`]).
#[cfg(target_os = "linux")]
fn show(app: &AppHandle, title: &str, body: &str, key: Option<String>) -> anyhow::Result<()> {
    use ludonimbus_core::paths::host_command;
    if notices::plugin_here() {
        notices::push_as(notices::Kind::Other, key.as_deref().unwrap_or_default(), title, body);
        return Ok(());
    }
    let (app, title, body) = (app.clone(), title.to_string(), body.to_string());
    let action = format!("--action=default={}", tr!("打开", "Open"));
    std::thread::spawn(move || {
        let out = host_command("notify-send").args(["--app-name=Ludonimbus", action.as_str(), "--wait", "--", title.as_str(), body.as_str()]).output();
        match out {
            Ok(o) if o.status.success() => {
                if String::from_utf8_lossy(&o.stdout).trim() == "default" {
                    open(&app, key.as_deref());
                }
            }
            _ => {
                let _ = host_command("notify-send").args(["--app-name=Ludonimbus", "--", title.as_str(), body.as_str()]).status();
            }
        }
    });
    Ok(())
}

#[cfg(not(any(windows, target_os = "linux")))]
fn show(_app: &AppHandle, _title: &str, _body: &str, _key: Option<String>) -> anyhow::Result<()> {
    Ok(())
}
