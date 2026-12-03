//! Google OAuth for desktop apps: loopback redirect + PKCE (S256), and the
//! device flow (a code shown on screen, entered on a phone) for the big
//! screen, where a browser doesn't come up.
//!
//! The project publisher registers one "Desktop app" OAuth client and ships
//! its id with releases (`LUDONIMBUS_GOOGLE_CLIENT_ID` /
//! `LUDONIMBUS_GOOGLE_CLIENT_SECRET` at build time). Users only sign in.
//! Desktop client secrets are not confidential by design. For the device
//! flow it also registers a "TVs and Limited Input devices" client in the
//! same Google Cloud project (`LUDONIMBUS_GOOGLE_TV_CLIENT_ID` / `…_SECRET`;
//! the same project, so it sees the same Ludonimbus folder); a build without
//! one signs in with the browser everywhere.

use anyhow::{anyhow, bail, Context, Result};
use base64::Engine;
use rand::distributions::{Alphanumeric, DistString};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use ts_rs::TS;

const DRIVE_SCOPE: &str = "https://www.googleapis.com/auth/drive.file";
pub const SCOPES: &str = "openid email https://www.googleapis.com/auth/drive.file";
const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const DEVICE_URL: &str = "https://oauth2.googleapis.com/device/code";
const KEYRING_SERVICE: &str = "Ludonimbus";
const KEYRING_USER: &str = "google-drive-refresh-token";

#[derive(Debug, Clone)]
pub struct GoogleClient {
    pub id: String,
    pub secret: String,
}

impl GoogleClient {
    /// Configured values win; otherwise fall back to the ids baked in at build time.
    pub fn resolve(id: &str, secret: &str) -> Option<Self> {
        let id = if id.trim().is_empty() { option_env!("LUDONIMBUS_GOOGLE_CLIENT_ID").unwrap_or("").to_string() } else { id.trim().to_string() };
        let secret =
            if secret.trim().is_empty() { option_env!("LUDONIMBUS_GOOGLE_CLIENT_SECRET").unwrap_or("").to_string() } else { secret.trim().to_string() };
        (!id.is_empty()).then_some(GoogleClient { id, secret })
    }

    pub fn has_builtin() -> bool {
        option_env!("LUDONIMBUS_GOOGLE_CLIENT_ID").is_some_and(|s| !s.is_empty())
    }

    /// The "TVs and Limited Input devices" client baked in at build time, for
    /// [`authorize_device`].
    pub fn tv() -> Option<Self> {
        let id = option_env!("LUDONIMBUS_GOOGLE_TV_CLIENT_ID").unwrap_or("").trim();
        (!id.is_empty())
            .then(|| GoogleClient { id: id.to_string(), secret: option_env!("LUDONIMBUS_GOOGLE_TV_CLIENT_SECRET").unwrap_or("").trim().to_string() })
    }

    /// `id` is that client: the cloud was connected with a code. It can't
    /// sign in with the browser ([`authorize`]).
    pub fn is_tv(id: &str) -> bool {
        Self::tv().is_some_and(|c| c.id == id.trim())
    }
}

/// What the user enters on Google's page, on a phone or another computer.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "GoogleDeviceCode")]
pub struct DeviceCode {
    pub user_code: String,
    /// Where to enter it (google.com/device).
    pub verification_url: String,
    /// Seconds the code is good for.
    pub expires_in: u64,
    #[serde(skip)]
    #[ts(skip)]
    pub device_code: String,
    #[serde(skip)]
    #[ts(skip)]
    pub interval: u64,
}

fn parse_device_code(v: &serde_json::Value) -> Result<DeviceCode> {
    let s = |k: &str| v[k].as_str().map(str::to_string);
    Ok(DeviceCode {
        user_code: s("user_code").ok_or_else(|| anyhow!("device code: no user_code"))?,
        device_code: s("device_code").ok_or_else(|| anyhow!("device code: no device_code"))?,
        // Google says `verification_url`; the standard (RFC 8628) `verification_uri`.
        verification_url: s("verification_url").or_else(|| s("verification_uri")).unwrap_or_else(|| "https://www.google.com/device".into()),
        expires_in: v["expires_in"].as_u64().unwrap_or(1800),
        interval: v["interval"].as_u64().unwrap_or(5).max(1),
    })
}

/// One answer of the token endpoint while the user signs in elsewhere.
#[derive(Debug, PartialEq)]
enum DevicePoll {
    Pending,
    SlowDown,
    Done(serde_json::Value),
}

fn parse_device_poll(status: u16, v: &serde_json::Value) -> Result<DevicePoll> {
    if status == 200 {
        return Ok(DevicePoll::Done(v.clone()));
    }
    match v["error"].as_str().unwrap_or("") {
        "authorization_pending" => Ok(DevicePoll::Pending),
        "slow_down" => Ok(DevicePoll::SlowDown),
        "expired_token" => bail!(crate::tr!("登录码过期了，再试一次", "The sign-in code expired; try again")),
        "access_denied" => bail!(crate::tr!("登录被取消了", "Sign-in was declined")),
        other => bail!(crate::tr!("Google 登录失败：{other}", "Google sign-in failed: {other}")),
    }
}

/// Sign in with a code shown on screen (Google's device flow for TVs and
/// limited input devices): `on_code` gets the code to show, then this waits
/// while the user enters it on another device, until it expires or `cancel`.
pub fn authorize_device(client: &GoogleClient, on_code: impl FnOnce(&DeviceCode), cancel: &AtomicBool) -> Result<Authorized> {
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(30)).build();
    let v: serde_json::Value = agent.post(DEVICE_URL).send_form(&[("client_id", client.id.as_str()), ("scope", SCOPES)]).map_err(describe)?.into_json()?;
    let code = parse_device_code(&v)?;
    on_code(&code);
    let until = Instant::now() + Duration::from_secs(code.expires_in);
    let mut interval = code.interval;
    loop {
        for _ in 0..interval * 10 {
            if cancel.load(Ordering::SeqCst) {
                bail!(crate::tr!("已取消", "Cancelled"));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if Instant::now() > until {
            bail!(crate::tr!("登录码过期了，再试一次", "The sign-in code expired; try again"));
        }
        let form = [
            ("client_id", client.id.as_str()),
            ("client_secret", client.secret.as_str()),
            ("device_code", code.device_code.as_str()),
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
        ];
        let (status, body) = match agent.post(TOKEN_URL).send_form(&form) {
            Ok(r) => (r.status(), r.into_json::<serde_json::Value>()?),
            Err(ureq::Error::Status(s, r)) => (s, r.into_json::<serde_json::Value>().unwrap_or(serde_json::Value::Null)),
            Err(e) => return Err(describe(e)),
        };
        match parse_device_poll(status, &body)? {
            DevicePoll::Pending => {}
            DevicePoll::SlowDown => interval += 5,
            DevicePoll::Done(resp) => {
                if !grants_drive(&resp) {
                    return Err(no_drive_scope());
                }
                let refresh_token = resp["refresh_token"]
                    .as_str()
                    .ok_or_else(|| anyhow!(crate::tr!("Google 没有返回 refresh token", "Google returned no refresh token")))?
                    .to_string();
                let email = resp["id_token"].as_str().and_then(email_from_id_token);
                return Ok(Authorized { refresh_token, email });
            }
        }
    }
}

pub struct Authorized {
    pub refresh_token: String,
    pub email: Option<String>,
}

fn b64url(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// Run the browser sign-in. Blocks until the user finishes or `timeout`.
pub fn authorize(client: &GoogleClient, timeout: Duration) -> Result<Authorized> {
    authorize_until(client, timeout, &AtomicBool::new(false))
}

/// [`authorize`] that also stops when `cancel` is set (the big screen's
/// Cancel, for a browser that never came up).
pub fn authorize_until(client: &GoogleClient, timeout: Duration, cancel: &AtomicBool) -> Result<Authorized> {
    let local = Loopback::open()?;
    let url = local.url(client, SCOPES, &[("access_type", "offline"), ("prompt", "consent")])?;
    let answer = local.ask(
        &url,
        timeout,
        cancel,
        &crate::tr!("Google Drive 已连接，可以关闭此页面并回到 Ludonimbus。", "Google Drive is connected. You can close this page and go back to Ludonimbus."),
    )?;
    let resp = local.exchange(client, &answer.code)?;
    if !grants_drive(&resp) {
        return Err(no_drive_scope());
    }
    let refresh_token =
        resp["refresh_token"].as_str().ok_or_else(|| anyhow!(crate::tr!("Google 没有返回 refresh token", "Google returned no refresh token")))?.to_string();
    let email = resp["id_token"].as_str().and_then(email_from_id_token);
    Ok(Authorized { refresh_token, email })
}

/// Let the user pick files of their Drive in Google's own picker, in the
/// browser: the ids of the files picked, which this app may read from then
/// on, on every device signed in to that account. Needs the Google Picker
/// API enabled in the client's Cloud project (docs/google-oauth-setup.md).
/// `account`: whose Drive to show.
///
/// The picker comes with a consent of its own for `drive.file` alone. The
/// sign-in kept on this device stays the one used: an `online` consent has
/// no refresh token that would count towards Google's limit of them, and the
/// access token that comes with it just runs out. (Never revoke it: that
/// signs out every device.)
pub fn pick_files(client: &GoogleClient, account: Option<&str>, timeout: Duration, cancel: &AtomicBool) -> Result<Vec<String>> {
    let local = Loopback::open()?;
    let url = local.url(client, DRIVE_SCOPE, &picker_params(account))?;
    let answer = local.ask(
        &url,
        timeout,
        cancel,
        &crate::tr!("文件已选好，可以关闭此页面并回到 Ludonimbus。", "The files are chosen. You can close this page and go back to Ludonimbus."),
    )?;
    // Google's steps for the picker include it.
    if !grants_drive(&local.exchange(client, &answer.code)?) {
        return Err(no_drive_scope());
    }
    Ok(answer.picked)
}

fn picker_params(account: Option<&str>) -> Vec<(&'static str, &str)> {
    let mut params = vec![("access_type", "online"), ("prompt", "consent"), ("trigger_onepick", "true"), ("allow_multiple", "true")];
    params.extend(account.map(|a| ("login_hint", a)));
    params
}

/// The local end of a browser sign-in: a port Google sends the browser back
/// to, and what makes the answer this sign-in's (`state`, PKCE).
struct Loopback {
    listener: TcpListener,
    redirect: String,
    verifier: String,
    state: String,
}

/// What Google sent back through the browser.
#[derive(Debug, PartialEq)]
struct Answer {
    code: String,
    /// The files picked ([`pick_files`]).
    picked: Vec<String>,
}

impl Loopback {
    fn open() -> Result<Loopback> {
        let listener = TcpListener::bind("127.0.0.1:0").context(crate::tr!("无法启动本地回调端口", "Couldn't open the local sign-in callback port"))?;
        let redirect = format!("http://127.0.0.1:{}", listener.local_addr()?.port());
        let mut rng = rand::thread_rng();
        Ok(Loopback { listener, redirect, verifier: Alphanumeric.sample_string(&mut rng, 64), state: Alphanumeric.sample_string(&mut rng, 24) })
    }

    fn url(&self, client: &GoogleClient, scope: &str, more: &[(&str, &str)]) -> Result<url::Url> {
        let challenge = b64url(&Sha256::digest(self.verifier.as_bytes()));
        let params = [
            ("client_id", client.id.as_str()),
            ("redirect_uri", self.redirect.as_str()),
            ("response_type", "code"),
            ("scope", scope),
            ("code_challenge", challenge.as_str()),
            ("code_challenge_method", "S256"),
            ("state", self.state.as_str()),
        ];
        Ok(url::Url::parse_with_params(AUTH_URL, params.iter().chain(more))?)
    }

    /// Open `url` in the browser and wait for the answer. `done`: what its
    /// page says then.
    fn ask(&self, url: &url::Url, timeout: Duration, cancel: &AtomicBool, done: &str) -> Result<Answer> {
        crate::hostopen::browser(url.as_str()).context(crate::tr!("无法打开浏览器", "Couldn't open the browser"))?;
        self.listener.set_nonblocking(true)?;
        let deadline = Instant::now() + timeout;
        loop {
            if Instant::now() > deadline {
                bail!(crate::tr!("等待 Google 的页面超时", "Timed out waiting for Google's page"));
            }
            if cancel.load(Ordering::SeqCst) {
                bail!(crate::tr!("已取消", "Cancelled"));
            }
            match self.listener.accept() {
                Ok((stream, _)) => {
                    // Whatever reaches the port and isn't this sign-in's answer is
                    // answered and otherwise ignored: any program or web page on
                    // this PC can connect, and must neither end the sign-in nor
                    // put anything of its own on the page.
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    let mut line = String::new();
                    // Room for the ids of a few hundred picked files.
                    let read = stream.try_clone().and_then(|s| BufReader::new(s).take(64 * 1024).read_line(&mut line));
                    let answer = if read.is_ok() { callback(&line, &self.state) } else { Callback::Other };
                    let mut s = stream;
                    match answer {
                        Callback::Other => {
                            // e.g. /favicon.ico
                            let _ = s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                        }
                        Callback::Mismatch => {
                            // An old sign-in's tab, say: this one goes on.
                            page(&mut s, false, &crate::tr!("回调校验失败，请重试", "The sign-in callback didn't match. Please try again"));
                        }
                        Callback::Denied(err) => {
                            let msg = crate::tr!("在 Google 的页面上被取消或失败：{err}", "Cancelled or failed on Google's page: {err}");
                            page(&mut s, false, &msg);
                            bail!(msg);
                        }
                        Callback::Done(answer) => {
                            page(&mut s, true, done);
                            return Ok(answer);
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(100));
                }
                Err(e) => return Err(e.into()),
            }
        }
    }

    /// Trade the answer's code for tokens.
    fn exchange(&self, client: &GoogleClient, code: &str) -> Result<serde_json::Value> {
        let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(30)).build();
        let form = [
            ("code", code),
            ("client_id", client.id.as_str()),
            ("client_secret", client.secret.as_str()),
            ("redirect_uri", self.redirect.as_str()),
            ("grant_type", "authorization_code"),
            ("code_verifier", self.verifier.as_str()),
        ];
        Ok(agent.post(TOKEN_URL).send_form(&form).map_err(describe)?.into_json()?)
    }
}

/// What a request to the loopback port is, for the sign-in with `state`.
#[derive(Debug, PartialEq)]
enum Callback {
    /// Not an answer to a sign-in (a favicon, a stray connection).
    Other,
    /// An answer, but not to this sign-in.
    Mismatch,
    /// Google says the user cancelled, or the sign-in failed.
    Denied(String),
    Done(Answer),
}

/// Read the request line of a request to the loopback port. Only the answer
/// that carries this sign-in's `state` counts, whatever else it says.
fn callback(request_line: &str, state: &str) -> Callback {
    let target = request_line.split_whitespace().nth(1).unwrap_or("/");
    let Ok(parsed) = url::Url::parse(&format!("http://127.0.0.1{target}")) else { return Callback::Other };
    let get = |k: &str| parsed.query_pairs().find(|(n, _)| n == k).map(|(_, v)| v.into_owned());
    match (get("state"), get("error"), get("code")) {
        (Some(s), Some(e), _) if s == state => Callback::Denied(e),
        (Some(s), None, Some(code)) if s == state && !code.is_empty() => {
            let picked = get("picked_file_ids").unwrap_or_default();
            let picked = picked.split(',').map(str::trim).filter(|id| super::gdrive::is_file_id(id)).map(str::to_string).collect();
            Callback::Done(Answer { code, picked })
        }
        (None, None, None) => Callback::Other,
        _ => Callback::Mismatch,
    }
}

/// Text for the page shown in the browser: never markup, whoever wrote it.
fn html_text(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

fn page(s: &mut impl Write, ok: bool, msg: &str) {
    let body = format!(
        "<!doctype html><meta charset=utf-8><title>Ludonimbus</title>\
         <body style=\"font-family:system-ui;background:#171a21;color:#c7d5e0;display:grid;place-items:center;height:100vh;margin:0\">\
         <div style=\"text-align:center\"><h2>{}</h2><p>{}</p></div>",
        if ok { crate::tr!("✅ 完成", "✅ Done") } else { crate::tr!("⚠️ 未完成", "⚠️ Not finished") },
        html_text(msg)
    );
    let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
}

fn email_from_id_token(token: &str) -> Option<String> {
    let payload = token.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')).ok()?;
    let v: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    v["email"].as_str().map(str::to_string)
}

/// Exchange the refresh token for a short-lived access token.
pub fn refresh(agent: &ureq::Agent, client: &GoogleClient, refresh_token: &str) -> Result<(String, u64)> {
    let resp: serde_json::Value = agent
        .post(TOKEN_URL)
        .send_form(&[
            ("client_id", client.id.as_str()),
            ("client_secret", client.secret.as_str()),
            ("refresh_token", refresh_token),
            ("grant_type", "refresh_token"),
        ])
        .map_err(describe)?
        .into_json()?;
    let token = resp["access_token"]
        .as_str()
        .ok_or_else(|| {
            anyhow!(crate::tr!("Google 登录已失效，请在设置里重新连接 Google Drive", "The Google sign-in has expired. Reconnect Google Drive in Settings"))
        })?
        .to_string();
    Ok((token, resp["expires_in"].as_u64().unwrap_or(3600)))
}

/// Map ureq errors: transport problems become [`super::Unavailable`].
pub fn describe(e: ureq::Error) -> anyhow::Error {
    match e {
        ureq::Error::Status(code, resp) => describe_status(code, &resp.into_string().unwrap_or_default()),
        ureq::Error::Transport(t) => anyhow!(super::Unavailable(t.to_string())),
    }
}

/// Map an HTTP error status and its body.
pub fn describe_status(code: u16, body: &str) -> anyhow::Error {
    if code == 400 && body.contains("invalid_grant") {
        anyhow!(crate::tr!(
            "Google 登录已失效（{code}），请在设置里重新连接 Google Drive",
            "The Google sign-in has expired ({code}). Reconnect Google Drive in Settings"
        ))
    } else if code >= 500 {
        anyhow!(super::Unavailable(crate::tr!("Google 服务器错误 {code}", "Google server error {code}")))
    } else {
        anyhow!(crate::tr!("Google 返回错误 {code}：{}", "Google returned error {code}: {}", body.chars().take(400).collect::<String>()))
    }
}

/// The Google Drive box on the consent page was left unticked.
pub fn no_drive_scope() -> anyhow::Error {
    anyhow!(crate::tr!(
        "Ludonimbus 没有拿到 Google Drive 的访问权限（Google 授权页上 Google Drive 那一项没有勾选）。请重新连接 Google Drive，并勾选这一项。",
        "Ludonimbus wasn't given access to Google Drive (the Google Drive box on Google's consent page was left unticked). Connect Google Drive again and tick that box."
    ))
}

/// Whether the token response grants Drive access. A response that doesn't
/// list its scopes is trusted.
fn grants_drive(token_response: &serde_json::Value) -> bool {
    token_response["scope"].as_str().is_none_or(|s| s.split_whitespace().any(|x| x == DRIVE_SCOPE))
}

pub fn store_refresh_token(token: &str) -> Result<()> {
    crate::credstore::set(KEYRING_SERVICE, KEYRING_USER, token)
}

pub fn load_refresh_token() -> Result<Option<String>> {
    crate::credstore::get(KEYRING_SERVICE, KEYRING_USER)
}

pub fn clear_refresh_token() -> Result<()> {
    crate::credstore::delete(KEYRING_SERVICE, KEYRING_USER)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn notices_unticked_drive_scope() {
        let granted = json!({ "scope": "openid https://www.googleapis.com/auth/userinfo.email https://www.googleapis.com/auth/drive.file" });
        assert!(grants_drive(&granted));
        let unticked = json!({ "scope": "openid https://www.googleapis.com/auth/userinfo.email" });
        assert!(!grants_drive(&unticked));
        assert!(grants_drive(&json!({ "access_token": "x" })));
    }

    #[test]
    fn only_this_sign_ins_answer_counts() {
        let st = "Zq3abcdefghijklmnopqrstu";
        let line = |q: &str| format!("GET /?{q} HTTP/1.1\r\n");
        let done = |picked: &[&str]| Callback::Done(Answer { code: "4/0Ab".into(), picked: picked.iter().map(|s| s.to_string()).collect() });
        assert_eq!(callback(&line(&format!("state={st}&code=4/0Ab&scope=x")), st), done(&[]));
        // The files picked: ids and nothing that isn't one.
        let picked = "picked_file_ids=1MuWds-_Vq%2C..%2F..%2Fx%2C,1YpCV";
        assert_eq!(callback(&line(&format!("{picked}&state={st}&code=4/0Ab")), st), done(&["1MuWds-_Vq", "1YpCV"]));
        assert_eq!(callback(&line(&format!("error=access_denied&state={st}")), st), Callback::Denied("access_denied".into()));
        // Another page on this PC can't end the sign-in: without the state,
        // or with another one, an error or a code is not this sign-in's.
        assert_eq!(callback(&line("error=%3Cscript%3Ealert(1)%3C/script%3E"), st), Callback::Mismatch);
        assert_eq!(callback(&line("state=guess&error=x"), st), Callback::Mismatch);
        assert_eq!(callback(&line("state=guess&code=y"), st), Callback::Mismatch);
        assert_eq!(callback(&line(&format!("state={st}&code=")), st), Callback::Mismatch);
        assert_eq!(callback("GET /favicon.ico HTTP/1.1\r\n", st), Callback::Other);
        assert_eq!(callback("", st), Callback::Other);
        assert_eq!(callback("GET http://[bad HTTP/1.1", st), Callback::Other);
    }

    #[test]
    fn the_picker_asks_for_files_alone() {
        let client = GoogleClient { id: "id.apps.googleusercontent.com".into(), secret: String::new() };
        let local = Loopback::open().unwrap();
        let url = local.url(&client, DRIVE_SCOPE, &picker_params(Some("me+x@example.com"))).unwrap();
        let all: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        for (k, v) in [("scope", DRIVE_SCOPE), ("trigger_onepick", "true"), ("prompt", "consent"), ("access_type", "online"), ("allow_multiple", "true")] {
            assert_eq!(all.get(k).map(String::as_str), Some(v), "{k}");
        }
        assert_eq!(all["login_hint"], "me+x@example.com");
        assert_eq!((all["redirect_uri"].as_str(), all["state"].as_str()), (local.redirect.as_str(), local.state.as_str()));
        assert!(!picker_params(None).iter().any(|(k, _)| *k == "login_hint"));
    }

    #[test]
    fn device_flow_answers() {
        // Google's own field names (`verification_url`), and the standard's.
        let c = parse_device_code(
            &json!({"device_code": "dc", "user_code": "ABCD-EFGH", "verification_url": "https://www.google.com/device", "expires_in": 1800, "interval": 5}),
        )
        .unwrap();
        assert_eq!((c.user_code.as_str(), c.verification_url.as_str(), c.expires_in, c.interval), ("ABCD-EFGH", "https://www.google.com/device", 1800, 5));
        let c = parse_device_code(&json!({"device_code": "dc", "user_code": "X", "verification_uri": "https://example.com/d", "interval": 0})).unwrap();
        assert_eq!((c.verification_url.as_str(), c.interval), ("https://example.com/d", 1));
        assert!(parse_device_code(&json!({"user_code": "X"})).is_err());
        // The code shown is all the UI gets.
        let shown = serde_json::to_value(&c).unwrap();
        assert!(shown.get("deviceCode").is_none() && shown.get("interval").is_none());

        assert_eq!(parse_device_poll(428, &json!({"error": "authorization_pending"})).unwrap(), DevicePoll::Pending);
        assert_eq!(parse_device_poll(403, &json!({"error": "slow_down"})).unwrap(), DevicePoll::SlowDown);
        assert!(parse_device_poll(400, &json!({"error": "expired_token"})).is_err());
        assert!(parse_device_poll(403, &json!({"error": "access_denied"})).is_err());
        let done = json!({"refresh_token": "r", "scope": "openid https://www.googleapis.com/auth/drive.file"});
        assert_eq!(parse_device_poll(200, &done).unwrap(), DevicePoll::Done(done.clone()));
    }

    #[test]
    fn pages_show_text_not_markup() {
        let mut out = Vec::new();
        page(&mut out, false, "Sign-in failed: <script>alert('x')</script> & \"more\"");
        let html = String::from_utf8(out).unwrap();
        assert!(!html.contains("<script>"));
        assert!(html.contains("&lt;script&gt;alert(&#39;x&#39;)&lt;/script&gt; &amp; &quot;more&quot;"));
    }
}
