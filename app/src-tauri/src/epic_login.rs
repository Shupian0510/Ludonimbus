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
use ludonimbus_core::{epicaccount, tr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

const LABEL: &str = "epic-login";
/// Where the redirect page's text is handed over: never loaded.
const HAND_OVER: &str = "ludonimbus.invalid";

/// The authorization code of a signed-in Epic page. Errors when the window
/// is closed, the sign-in is cancelled or takes longer than 10 minutes.
pub async fn sign_in(app: &AppHandle, cancel: &AtomicBool) -> Result<String> {
    if let Some(old) = app.get_webview_window(LABEL) {
        let _ = old.destroy();
    }
    let got: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let caught = got.clone();
    let url: tauri::Url = epicaccount::login_url().parse()?;
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::External(url))
        .title(tr!("登录 Epic Games · Ludonimbus", "Sign in to Epic Games · Ludonimbus"))
        .inner_size(1000.0, 780.0)
        .incognito(true)
        .on_navigation(move |url| {
            if url.host_str() != Some(HAND_OVER) {
                return true;
            }
            let text = url.query_pairs().find(|(k, _)| k == "t").map(|(_, v)| v.to_string()).unwrap_or_default();
            *caught.lock().unwrap_or_else(|e| e.into_inner()) = Some(text);
            false
        })
        .on_page_load(|window, payload| {
            if payload.event() == PageLoadEvent::Finished && payload.url().path() == "/id/api/redirect" {
                let _ = window.eval(format!("location.href = 'https://{HAND_OVER}/epic?t=' + encodeURIComponent(document.body.innerText)"));
            }
        })
        .build()?;
    let started = Instant::now();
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
            match epicaccount::code_from_page(&text) {
                Some(code) => break Ok(code),
                // Not signed in yet: Epic shows its login page again.
                None => {
                    let _ = window.navigate(epicaccount::login_url().parse()?);
                }
            }
        }
    };
    let _ = window.destroy();
    result
}
