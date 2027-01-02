//! The Epic Games account (the 1.0 backlog, item 4): sign in on Epic's own
//! login page, then read the play time Epic counted for each game of the
//! account.
//!
//! - **Sign-in.** Epic's login page opens in a private window (the app's
//!   `epic_login.rs`). Once signed in, it goes on to `id/api/redirect`,
//!   whose page holds an authorization code for the Epic Games Launcher's
//!   public client (the one Legendary, Heroic and Playnite use). The code is
//!   exchanged for `eg1` tokens at Epic's account service. Only the refresh
//!   token is kept, in the credential store.
//! - **Play time.** `library-service…/library/api/public/playtime/account/<id>/all`:
//!   seconds for each artifact, the Epic app name of an installed game
//!   (`AppName` in the launcher's manifests).
//! - **Achievements** aren't read: Epic has no public API for a player's
//!   achievements, only the store website's own GraphQL behind its bot
//!   protection.
//!
//! What was read is kept in `epic.json` and read again at most once an hour
//! ([`refresh_now_and_then`]). A game is matched to its app name through
//! the launcher's install records ([`app_name_of`]).

use crate::config::GameEntry;
use crate::{paths, util};
use anyhow::{anyhow, bail, Result};
use base64::Engine as _;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use ts_rs::TS;

/// The Epic Games Launcher's public client.
const CLIENT_ID: &str = "34a02cf8f4414e29b15921876da36f9a";
const CLIENT_SECRET: &str = "daafbccc737745039dffe53d94fc76cf";
const TOKEN_URL: &str = "https://account-public-service-prod03.ol.epicgames.com/account/api/oauth/token";
const KEYRING_SERVICE: &str = "Ludonimbus";
const KEYRING_USER: &str = "epic-refresh-token";
const REFRESH_HOURS: i64 = 1;

fn agent() -> ureq::Agent {
    crate::web::builder().timeout(std::time::Duration::from_secs(20)).user_agent(&format!("Ludonimbus/{}", crate::APP_VERSION)).build()
}

fn basic() -> String {
    format!("basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{CLIENT_ID}:{CLIENT_SECRET}")))
}

/// The page that, once signed in, holds the authorization code.
pub fn redirect_url() -> String {
    format!("https://www.epicgames.com/id/api/redirect?clientId={CLIENT_ID}&responseType=code")
}

/// Epic's login page, going on to [`redirect_url`] once signed in.
pub fn login_url() -> String {
    let next: String = url::form_urlencoded::byte_serialize(redirect_url().as_bytes()).collect();
    format!("https://www.epicgames.com/id/login?redirectUrl={next}")
}

/// What Epic's redirect page says.
#[derive(Debug, PartialEq)]
pub enum RedirectPage {
    Code(String),
    /// It has no code: nobody is signed in.
    NotSignedIn,
    /// Not the page we know.
    Unreadable,
}

/// Read the text of the redirect page, which is JSON. An older WebView2
/// (seen with 131) shows it in a viewer of its own, with line numbers above
/// it, so only what is between the outer braces counts.
pub fn read_redirect_page(text: &str) -> RedirectPage {
    let json = text.find('{').zip(text.rfind('}')).and_then(|(from, to)| text.get(from..=to));
    let page: Option<Value> = json.and_then(|j| serde_json::from_str(j).ok());
    match page.as_ref().and_then(|p| p.get("authorizationCode")) {
        Some(Value::String(code)) if !code.is_empty() => RedirectPage::Code(code.clone()),
        Some(Value::String(_) | Value::Null) => RedirectPage::NotSignedIn,
        _ => RedirectPage::Unreadable,
    }
}

/// The signed-in account.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "EpicAccount")]
pub struct Account {
    pub display_name: String,
    pub account_id: String,
}

/// What the token endpoint answered.
#[derive(Debug, PartialEq)]
struct Tokens {
    access: String,
    refresh: String,
    account: Account,
}

fn parse_tokens(v: &Value) -> Result<Tokens> {
    let s = |k: &str| v[k].as_str().map(str::to_string);
    Ok(Tokens {
        access: s("access_token").ok_or_else(|| anyhow!("Epic token: no access_token"))?,
        refresh: s("refresh_token").ok_or_else(|| anyhow!("Epic token: no refresh_token"))?,
        account: Account { display_name: s("displayName").unwrap_or_default(), account_id: s("account_id").unwrap_or_default() },
    })
}

fn token(form: &[(&str, &str)]) -> Result<Tokens> {
    let resp = agent().post(TOKEN_URL).set("Authorization", &basic()).send_form(form);
    let v: Value = match resp {
        Ok(r) => r.into_json()?,
        Err(ureq::Error::Status(400 | 401, r)) => {
            let v: Value = r.into_json().unwrap_or(Value::Null);
            bail!(
                "{}{}",
                crate::tr!("Epic 登录失败或过期了，请重新登录", "The Epic sign-in failed or expired; sign in again"),
                v["errorMessage"].as_str().map(|m| format!(" ({m})")).unwrap_or_default()
            );
        }
        Err(e) => return Err(e.into()),
    };
    let t = parse_tokens(&v)?;
    crate::credstore::set(KEYRING_SERVICE, KEYRING_USER, &t.refresh)?;
    Ok(t)
}

/// Exchange the authorization code from the login window, keep the
/// sign-in, and read the play time once.
pub fn sign_in_with_code(code: &str) -> Result<Account> {
    let t = token(&[("grant_type", "authorization_code"), ("code", code), ("token_type", "eg1")])?;
    let mut c = cache();
    c.account = Some(t.account.clone());
    c.fetched_at = None;
    save_cache(&c)?;
    Ok(t.account)
}

/// Forget the sign-in and what was read with it.
pub fn sign_out() -> Result<()> {
    crate::credstore::delete(KEYRING_SERVICE, KEYRING_USER)?;
    let _ = std::fs::remove_file(cache_file());
    Ok(())
}

fn access() -> Result<Tokens> {
    let refresh = crate::credstore::get(KEYRING_SERVICE, KEYRING_USER)?.ok_or_else(|| anyhow!(crate::tr!("还没有登录 Epic", "Not signed in to Epic")))?;
    token(&[("grant_type", "refresh_token"), ("refresh_token", refresh.as_str()), ("token_type", "eg1")])
}

/// Seconds per Epic app name.
fn parse_playtime(v: &Value) -> BTreeMap<String, u64> {
    v.as_array()
        .map(|list| {
            list.iter()
                .filter_map(|x| Some((x["artifactId"].as_str()?.to_string(), x["totalTime"].as_u64().or_else(|| x["totalTime"].as_f64().map(|f| f as u64))?)))
                .collect()
        })
        .unwrap_or_default()
}

/// What was read, kept on this device.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Cache {
    pub account: Option<Account>,
    pub fetched_at: Option<DateTime<Utc>>,
    /// Seconds Epic counted, by app name.
    pub playtime: BTreeMap<String, u64>,
}

fn cache_file() -> std::path::PathBuf {
    paths::data_dir().join("epic.json")
}

pub fn cache() -> Cache {
    std::fs::read(cache_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save_cache(c: &Cache) -> Result<()> {
    util::atomic_write(&cache_file(), &serde_json::to_vec(c)?)
}

/// The signed-in account, if any.
pub fn account() -> Option<Account> {
    cache().account
}

/// Read the account's play time again.
pub fn refresh() -> Result<Cache> {
    let t = access()?;
    let url = format!("https://library-service.live.use1a.on.epicgames.com/library/api/public/playtime/account/{}/all", t.account.account_id);
    let v: Value = agent().get(&url).set("Authorization", &format!("bearer {}", t.access)).call()?.into_json()?;
    let c = Cache { account: Some(t.account), fetched_at: Some(Utc::now()), playtime: parse_playtime(&v) };
    save_cache(&c)?;
    Ok(c)
}

/// [`refresh`] when signed in and the last reading is an hour old.
pub fn refresh_now_and_then() -> Result<bool> {
    let c = cache();
    if c.account.is_none() || c.fetched_at.is_some_and(|t| Utc::now() - t < Duration::hours(REFRESH_HOURS)) {
        return Ok(false);
    }
    refresh().map(|_| true)
}

/// The Epic app name of the game `game`, from the launcher's install
/// records (`installed`, [`crate::discover::epic_installed`]): the record
/// whose program is the game's.
pub fn app_name_in(game: &GameEntry, installed: &[crate::discover::Found]) -> Option<String> {
    if game.installed_by.as_deref() != Some("epic") {
        return None;
    }
    let exe = game.exe.as_deref()?.to_string_lossy().to_string();
    installed.iter().find(|f| f.exe.as_deref().is_some_and(|e| util::same_path(e, &exe))).and_then(|f| f.platform_id.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn signing_in_through_the_redirect_page() {
        assert!(login_url().starts_with("https://www.epicgames.com/id/login?redirectUrl=https%3A%2F%2Fwww.epicgames.com%2Fid%2Fapi%2Fredirect"));
        let page = r#"{
    "warning": "Do not share this code with any 3rd party service.",
    "redirectUrl": "https://localhost/launcher/authorized?code=FAKE351",
    "authorizationCode": "FAKE351",
    "exchangeCode": null,
    "sid": null
}"#;
        assert_eq!(read_redirect_page(page), RedirectPage::Code("FAKE351".into()));
        let numbered = format!("1\n2\n3\n4\n5\n6\n7\n{page}");
        assert_eq!(read_redirect_page(&numbered), RedirectPage::Code("FAKE351".into()), "an older WebView2's viewer");
        for none in [r#"{"authorizationCode":null}"#, r#"{"authorizationCode":""}"#] {
            assert_eq!(read_redirect_page(none), RedirectPage::NotSignedIn, "{none}");
        }
        for other in ["<html>", "", r#"{"error":1}"#, "} {"] {
            assert_eq!(read_redirect_page(other), RedirectPage::Unreadable, "{other}");
        }
        let t = parse_tokens(&json!({"access_token": "a", "refresh_token": "r", "account_id": "id1", "displayName": "Player"})).unwrap();
        assert_eq!(t.account, Account { display_name: "Player".into(), account_id: "id1".into() });
        assert!(basic().starts_with("basic MzRhMDJjZjhmNDQxNGUy"));
    }

    #[test]
    fn a_game_is_its_launcher_record() {
        let found = crate::discover::Found { exe: Some("D:/Epic Games/Sugar/Sugar.exe".into()), platform_id: Some("Sugar".into()), ..Default::default() };
        let game =
            GameEntry { key: "sugar".into(), installed_by: Some("epic".into()), exe: Some(r"D:\Epic Games\Sugar\Sugar.exe".into()), ..Default::default() };
        assert_eq!(app_name_in(&game, std::slice::from_ref(&found)).as_deref(), Some("Sugar"));
        let gog = GameEntry { installed_by: Some("gog".into()), ..game.clone() };
        assert_eq!(app_name_in(&gog, &[found]), None, "not Epic's");
    }

    #[test]
    fn play_time_by_app_name() {
        let p = parse_playtime(
            &json!([{"accountId": "id1", "artifactId": "Fortnite", "totalTime": 3600}, {"artifactId": "Sugar", "totalTime": 125.0}, {"totalTime": 9}]),
        );
        assert_eq!(p.get("Fortnite"), Some(&3600));
        assert_eq!(p.get("Sugar"), Some(&125));
        assert_eq!(p.len(), 2);
    }
}
