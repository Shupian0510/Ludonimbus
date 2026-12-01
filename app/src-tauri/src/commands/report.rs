//! One-click reports ([`ludonimbus_core::report`]): the draft the user reads
//! and edits, sending it through the developer's relay, or GitHub's issue
//! page for builds without one.

use super::{blocking, CmdResult};
use ludonimbus_core::config;
use ludonimbus_core::report::{self, Draft, Kind};

/// The report of `kind` about the game `key` (or about Ludonimbus).
#[tauri::command]
pub async fn report_draft(kind: Kind, key: Option<String>, note: Option<String>) -> CmdResult<Draft> {
    blocking(move || {
        let cfg = config::load()?;
        let game = key.as_deref().and_then(|k| cfg.game(k)).cloned();
        Ok(report::draft(&cfg, kind, game.as_ref(), note.as_deref().unwrap_or_default()))
    })
    .await
}

/// Send the report as the user left it, with the game's saves when
/// `with_saves`: the new issue's address.
#[tauri::command]
pub async fn report_send(kind: Kind, title: String, body: String, key: Option<String>, with_saves: bool) -> CmdResult<String> {
    blocking(move || {
        let cfg = config::load()?;
        let game = key.as_deref().and_then(|k| cfg.game(k)).cloned();
        // What the user typed or pasted goes through the same filter again.
        report::send(kind, &report::redact(&title), &report::redact(&body), game.as_ref(), with_saves)
    })
    .await
}

/// GitHub's new-issue page for this kind, title filled in.
#[tauri::command]
pub async fn report_issue_page(kind: Kind, title: String) -> CmdResult<String> {
    Ok(report::issue_page(kind, &title))
}
