//! Baidu Netdisk sign-in through OpenList's token page ([`openlist::TOKEN_PAGE`],
//! "use the parameters OpenList provides"): Baidu's own login page, for the
//! app of OpenList's token service, in a private window. Ludonimbus needs no
//! Baidu app of its own this way (Baidu only opens its API to reviewed apps).
//!
//! The window opens the token page and asks it, as its own button does, for
//! Baidu's sign-in address with OpenList's parameters, then goes there. Once
//! the user signed in and agreed, Baidu sends the window back to the token
//! page, which ends on an address holding the tokens
//! ([`openlist::baidu_token_from`]); the window catches that address, keeps
//! the refresh token and closes. Ludonimbus doesn't store the token itself:
//! OpenList keeps it in its data folder and renews it through the token
//! service.
//!
//! The window shows a web page, so it gets nothing of the app: it is in no
//! capability (`capabilities/`), Tauri refuses the app's commands to remote
//! pages, and `ludoart://` answers only the app's windows (`art.rs`).

use anyhow::{anyhow, Result};
use ludonimbus_core::{openlist, tr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

const LABEL: &str = "baidu-login";

/// What the token page's own button asks for: Baidu's sign-in address for
/// OpenList's app ("baiduyun_go", the server's parameters).
const START: &str = "fetch('/baiduyun/requests?client_uid=&client_key=&driver_txt=baiduyun_go&server_use=true&secret_key=')\
    .then(function (r) { return r.json(); })\
    .then(function (j) { if (typeof j.text === 'string' && j.text.indexOf('https://openapi.baidu.com/') === 0) location.href = j.text; });";

/// The refresh token of a Baidu sign-in. Errors when the window is closed,
/// the sign-in is cancelled or takes longer than 10 minutes.
pub async fn sign_in(app: &AppHandle, cancel: &AtomicBool) -> Result<String> {
    if let Some(old) = app.get_webview_window(LABEL) {
        let _ = old.destroy();
    }
    let got: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let (by_nav, by_load) = (got.clone(), got.clone());
    let url: tauri::Url = openlist::TOKEN_PAGE.parse()?;
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::External(url))
        .title(tr!("登录百度网盘 · Ludonimbus", "Sign in to Baidu Netdisk · Ludonimbus"))
        .inner_size(1000.0, 780.0)
        .incognito(true)
        .on_navigation(move |url| match openlist::baidu_token_from(url.as_str()) {
            Some(token) => {
                *by_nav.lock().unwrap_or_else(|e| e.into_inner()) = Some(token);
                false
            }
            None => true,
        })
        .on_page_load(move |window, payload| {
            if payload.event() != PageLoadEvent::Finished {
                return;
            }
            let url = payload.url();
            if let Some(token) = openlist::baidu_token_from(url.as_str()) {
                *by_load.lock().unwrap_or_else(|e| e.into_inner()) = Some(token);
            } else if url.as_str() == openlist::TOKEN_PAGE {
                let _ = window.eval(START);
            }
        })
        .build()?;
    let started = Instant::now();
    let result = loop {
        tokio::time::sleep(Duration::from_millis(500)).await;
        if let Some(token) = got.lock().unwrap_or_else(|e| e.into_inner()).take() {
            break Ok(token);
        }
        if cancel.load(Ordering::SeqCst) {
            break Err(anyhow!(tr!("已取消百度网盘登录", "Baidu Netdisk sign-in cancelled")));
        }
        if app.get_webview_window(LABEL).is_none() {
            break Err(anyhow!(tr!("登录窗口已关闭，已取消百度网盘登录", "The sign-in window was closed; Baidu Netdisk sign-in cancelled")));
        }
        if started.elapsed() > Duration::from_secs(600) {
            break Err(anyhow!(tr!("等待百度网盘登录超时，请重试", "Timed out waiting for the Baidu Netdisk sign-in. Please try again")));
        }
    };
    let _ = window.destroy();
    result
}
