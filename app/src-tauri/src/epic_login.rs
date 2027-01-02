//! Epic sign-in: Epic's own login page in a private window
//! ([`epicaccount::login_url`]). Once the user is signed in, the page goes on
//! to Epic's redirect page, whose text holds an authorization code. A line of
//! script hands that text over by starting a navigation to a made-up address,
//! which the window's navigation hook catches and stops. Then the window
//! closes.
//!
//! The window shows a web page, so it gets nothing of the app: it is in no
//! capability (`capabilities/`), Tauri refuses the app's commands to remote
//! pages, and `ludoart://` answers only the app's windows (`art.rs`).

use anyhow::{anyhow, Result};
use ludonimbus_core::epicaccount::{self, RedirectPage};
use ludonimbus_core::{logger, tr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Manager};

const LABEL: &str = "epic-login";
/// Where the redirect page's text is handed over: never loaded.
const HAND_OVER: &str = "ludonimbus.invalid";
/// How often a page that can't be read is read, a second apart: it may not
/// be all there yet.
const READS: u32 = 5;
/// This many pages without a code within [`NO_CODE_WITHIN`]: Epic sends the
/// window straight back from its login page, and would go on doing so.
const NO_CODE_TIMES: usize = 3;
const NO_CODE_WITHIN: Duration = Duration::from_secs(10);

fn log(msg: impl AsRef<str>) {
    logger::log("epic", msg);
}

fn is_redirect_page(url: &tauri::Url) -> bool {
    url.path() == "/id/api/redirect"
}

/// The script that hands the page's text over.
fn hand_over() -> String {
    format!("location.href = 'https://{HAND_OVER}/epic?t=' + encodeURIComponent(document.body.innerText);")
}

/// The sign-in stops at a page that gives no code: note what it was like
/// (never its text, which may hold a code) and say what to do.
fn stopped(what: &str, times: usize, length: usize) -> anyhow::Error {
    let webview = tauri::webview_version().unwrap_or_else(|_| "unknown".into());
    log(format!("sign-in stopped: {what}, read {times} times, {length} characters, webview {webview}"));
    // Linux has no WebView2 to update.
    if cfg!(target_os = "linux") {
        anyhow!(tr!(
            "登录 Epic 以后的页面读不出来，这次没有登录成。请重试；还是不行，请反馈给我们。",
            "Couldn't read the page Epic shows after signing in, so the sign-in didn't finish. Try again; if it still fails, please let us know."
        ))
    } else {
        anyhow!(tr!(
            "登录 Epic 以后的页面读不出来，这次没有登录成。把 Windows 和 WebView2 更新到最新后再试；还是不行，请反馈给我们。",
            "Couldn't read the page Epic shows after signing in, so the sign-in didn't finish. Update Windows and WebView2 and try again; if it still fails, please let us know."
        ))
    }
}

/// The authorization code of a signed-in Epic page. Errors when the window
/// is closed, the sign-in is cancelled or takes longer than 10 minutes, or
/// Epic's page can't be read.
pub async fn sign_in(app: &AppHandle, cancel: &AtomicBool) -> Result<String> {
    if let Some(old) = app.get_webview_window(LABEL) {
        let _ = old.destroy();
    }
    let got: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let caught = got.clone();
    let url: tauri::Url = epicaccount::login_url().parse()?;
    let window = crate::sign_in_window::open(app, LABEL, url, |w| {
        w.title(tr!("登录 Epic Games · Ludonimbus", "Sign in to Epic Games · Ludonimbus"))
            .inner_size(1000.0, 780.0)
            .on_navigation(move |url| {
                if url.host_str() != Some(HAND_OVER) {
                    return true;
                }
                let text = url.query_pairs().find(|(k, _)| k == "t").map(|(_, v)| v.to_string()).unwrap_or_default();
                *caught.lock().unwrap_or_else(|e| e.into_inner()) = Some(text);
                false
            })
            .on_page_load(|window, payload| {
                // Stopping the hand-over counts as another finished load of
                // the same page (WebView2 131): each page does it once.
                if payload.event() == PageLoadEvent::Finished && is_redirect_page(payload.url()) {
                    let _ = window.eval(format!("if (!window.__ludonimbusRead) {{ window.__ludonimbusRead = true; {} }}", hand_over()));
                }
            })
    })?;
    let started = Instant::now();
    // A page that can't be read: how often it was read, when last, and how
    // long its text was.
    let mut unreadable: Option<(u32, Instant, usize)> = None;
    // When the last pages without a code came.
    let mut no_code: Vec<Instant> = Vec::new();
    let result = loop {
        tokio::time::sleep(Duration::from_millis(500)).await;
        if cancel.load(Ordering::SeqCst) {
            break Err(anyhow!(tr!("已取消 Epic 登录", "Epic sign-in cancelled")));
        }
        if app.get_webview_window(LABEL).is_none() {
            break Err(anyhow!(tr!("登录窗口已关闭，已取消 Epic 登录", "The sign-in window was closed; Epic sign-in cancelled")));
        }
        if started.elapsed() > Duration::from_secs(600) {
            break Err(anyhow!(tr!("等待 Epic 登录超时，请重试", "Timed out waiting for the Epic sign-in. Please try again")));
        }
        let text = got.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(text) = text {
            let length = text.chars().count();
            match epicaccount::read_redirect_page(&text) {
                RedirectPage::Code(code) => break Ok(code),
                // Not signed in yet: Epic shows its login page again.
                RedirectPage::NotSignedIn => {
                    unreadable = None;
                    no_code.retain(|at| at.elapsed() < NO_CODE_WITHIN);
                    no_code.push(Instant::now());
                    if no_code.len() >= NO_CODE_TIMES {
                        break Err(stopped("no code on the page", no_code.len(), length));
                    }
                    let _ = window.navigate(epicaccount::login_url().parse()?);
                }
                RedirectPage::Unreadable => {
                    let (reads, at, _) = unreadable.unwrap_or((1, Instant::now(), 0));
                    unreadable = Some((reads, at, length));
                }
            }
        }
        if let Some((reads, _, length)) = unreadable.filter(|(_, at, _)| at.elapsed() >= Duration::from_secs(1)) {
            if !window.url().is_ok_and(|url| is_redirect_page(&url)) {
                // The window went on to another page.
                unreadable = None;
            } else if reads >= READS {
                break Err(stopped("unreadable page", reads as usize, length));
            } else {
                let _ = window.eval(hand_over());
                unreadable = Some((reads + 1, Instant::now(), length));
            }
        }
    };
    let _ = window.destroy();
    result
}
