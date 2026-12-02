//! The Xbox network (the 1.0 backlog, item 4): sign in with a Microsoft
//! account, then read the games that account played (on a PC or a console),
//! their play time and their achievements, for the Xbox app versions in the
//! library.
//!
//! - **Sign-in.** OAuth 2.0 device code flow against the `consumers` tenant
//!   with the app Ludonimbus is built with (`LUDONIMBUS_MSA_CLIENT_ID`; a
//!   build without one has no Xbox account), scopes `XboxLive.signin
//!   offline_access`. Only the refresh token is kept, in the system's
//!   credential store.
//! - **Tokens.** Microsoft access token → Xbox user token
//!   (`user.auth.xboxlive.com`) → XSTS token for `http://xboxlive.com`
//!   (`xsts.auth.xboxlive.com`), which carries the user hash and xuid.
//!   Requests carry `Authorization: XBL3.0 x=<uhs>;<xsts>`.
//! - **Titles.** `titlehub.xboxlive.com`, the title history with the
//!   achievement decoration: name, title id, package family name, when last
//!   played, achievements unlocked and gamerscore.
//! - **Play time.** `userstats.xboxlive.com/batch`, `MinutesPlayed` of each
//!   title.
//! - **Achievements** of one title: `achievements.xboxlive.com`, contract 2.
//!
//! What was read is kept on this device in `xbox.json` ([`Cache`]) and read
//! again at most once an hour ([`refresh_now_and_then`]). A game is matched
//! by its package name ([`crate::xbox::package_name`]), the part of the
//! package family name before `_`.

use crate::config::GameEntry;
use crate::{paths, util};
use anyhow::{anyhow, bail, Context, Result};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use ts_rs::TS;

const AUTHORITY: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0";
const SCOPE: &str = "XboxLive.signin offline_access";
const KEYRING_SERVICE: &str = "Ludonimbus";
const KEYRING_USER: &str = "xbox-refresh-token";
/// Titles and play time are read again after this long.
const REFRESH_HOURS: i64 = 1;
/// Titles asked about in one `userstats` batch.
const STATS_BATCH: usize = 20;

/// The Microsoft app this build signs in with, if it was built with one.
pub fn client_id() -> Option<&'static str> {
    option_env!("LUDONIMBUS_MSA_CLIENT_ID").map(str::trim).filter(|s| !s.is_empty())
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout(std::time::Duration::from_secs(20)).user_agent(&format!("Ludonimbus/{}", crate::APP_VERSION)).build()
}

fn need_client() -> Result<&'static str> {
    client_id().ok_or_else(|| anyhow!(crate::tr!("这个版本的 Ludonimbus 不能登录 Xbox", "This build of Ludonimbus can't sign in to Xbox")))
}

// ------------------------------------------------------------------ sign-in

/// What the user enters on Microsoft's page to sign in.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "XboxDeviceCode")]
pub struct DeviceCode {
    pub user_code: String,
    #[ts(skip)]
    #[serde(skip_serializing)]
    pub device_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    #[serde(skip_serializing)]
    #[ts(skip)]
    pub interval: u64,
}

/// The signed-in account.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "XboxAccount")]
pub struct Account {
    pub gamertag: String,
    pub xuid: String,
}

/// Start signing in: the code the user enters at `verification_uri`.
pub fn start_sign_in() -> Result<DeviceCode> {
    let client = need_client()?;
    let resp: Value = agent().post(&format!("{AUTHORITY}/devicecode")).send_form(&[("client_id", client), ("scope", SCOPE)])?.into_json()?;
    parse_device_code(&resp)
}

fn parse_device_code(v: &Value) -> Result<DeviceCode> {
    let s = |k: &str| v[k].as_str().map(str::to_string).ok_or_else(|| anyhow!("device code: no {k}"));
    Ok(DeviceCode {
        user_code: s("user_code")?,
        device_code: s("device_code")?,
        verification_uri: s("verification_uri")?,
        expires_in: v["expires_in"].as_u64().unwrap_or(900),
        interval: v["interval"].as_u64().unwrap_or(5).max(1),
    })
}

/// One answer of the token endpoint while the user signs in.
#[derive(Debug, PartialEq)]
enum Poll {
    Pending,
    SlowDown,
    Done { refresh: String, access: String },
}

fn parse_poll(status: u16, v: &Value) -> Result<Poll> {
    if status == 200 {
        let access = v["access_token"].as_str().ok_or_else(|| anyhow!("token: no access_token"))?;
        let refresh = v["refresh_token"].as_str().ok_or_else(|| anyhow!("token: no refresh_token"))?;
        return Ok(Poll::Done { refresh: refresh.into(), access: access.into() });
    }
    match v["error"].as_str().unwrap_or("") {
        "authorization_pending" => Ok(Poll::Pending),
        "slow_down" => Ok(Poll::SlowDown),
        "expired_token" => bail!(crate::tr!("登录码过期了，再试一次", "The sign-in code expired; try again")),
        "authorization_declined" | "access_denied" => bail!(crate::tr!("登录被取消了", "Sign-in was declined")),
        other => bail!("Microsoft sign-in failed: {other} {}", v["error_description"].as_str().unwrap_or("")),
    }
}

/// Wait while the user signs in with `code` (until `cancel`), then keep the
/// sign-in and read the account.
pub fn wait_sign_in(code: &DeviceCode, cancel: &AtomicBool) -> Result<Account> {
    let client = need_client()?;
    let until = std::time::Instant::now() + std::time::Duration::from_secs(code.expires_in);
    let mut interval = code.interval;
    loop {
        for _ in 0..interval * 10 {
            if cancel.load(Ordering::SeqCst) {
                bail!(crate::tr!("已取消", "Cancelled"));
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        if std::time::Instant::now() > until {
            bail!(crate::tr!("登录码过期了，再试一次", "The sign-in code expired; try again"));
        }
        let form = [("grant_type", "urn:ietf:params:oauth:grant-type:device_code"), ("client_id", client), ("device_code", code.device_code.as_str())];
        let (status, body) = match agent().post(&format!("{AUTHORITY}/token")).send_form(&form) {
            Ok(r) => (r.status(), r.into_json::<Value>()?),
            Err(ureq::Error::Status(s, r)) => (s, r.into_json::<Value>().unwrap_or(Value::Null)),
            Err(e) => return Err(e.into()),
        };
        match parse_poll(status, &body)? {
            Poll::Pending => {}
            Poll::SlowDown => interval += 5,
            Poll::Done { refresh, access } => {
                crate::credstore::set(KEYRING_SERVICE, KEYRING_USER, &refresh)?;
                let auth = xsts(&access)?;
                *AUTH.lock().unwrap_or_else(|e| e.into_inner()) = Some(auth.clone());
                let account = Account { gamertag: auth.gamertag.clone(), xuid: auth.xuid.clone() };
                let mut c = cache();
                c.account = Some(account.clone());
                c.fetched_at = None;
                save_cache(&c)?;
                return Ok(account);
            }
        }
    }
}

/// Forget the sign-in and everything read with it.
pub fn sign_out() -> Result<()> {
    crate::credstore::delete(KEYRING_SERVICE, KEYRING_USER)?;
    *AUTH.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let _ = std::fs::remove_file(cache_file());
    Ok(())
}

// ------------------------------------------------------------------- tokens

/// What requests to the Xbox network carry.
#[derive(Debug, Clone)]
struct Auth {
    uhs: String,
    token: String,
    xuid: String,
    gamertag: String,
    until: DateTime<Utc>,
}

impl Auth {
    fn header(&self) -> String {
        format!("XBL3.0 x={};{}", self.uhs, self.token)
    }
}

static AUTH: Mutex<Option<Auth>> = Mutex::new(None);

/// A Microsoft access token from the kept refresh token (a new refresh
/// token, when Microsoft gives one, is kept instead).
fn access_token() -> Result<String> {
    let client = need_client()?;
    let refresh = crate::credstore::get(KEYRING_SERVICE, KEYRING_USER)?.ok_or_else(|| anyhow!(crate::tr!("还没有登录 Xbox", "Not signed in to Xbox")))?;
    let form = [("grant_type", "refresh_token"), ("client_id", client), ("refresh_token", refresh.as_str()), ("scope", SCOPE)];
    let v: Value = match agent().post(&format!("{AUTHORITY}/token")).send_form(&form) {
        Ok(r) => r.into_json()?,
        Err(ureq::Error::Status(400 | 401, _)) => bail!(crate::tr!("Xbox 登录过期了，请重新登录", "The Xbox sign-in expired; sign in again")),
        Err(e) => return Err(e.into()),
    };
    if let Some(next) = v["refresh_token"].as_str().filter(|n| *n != refresh) {
        crate::credstore::set(KEYRING_SERVICE, KEYRING_USER, next)?;
    }
    v["access_token"].as_str().map(str::to_string).ok_or_else(|| anyhow!("token: no access_token"))
}

/// The Xbox user token, then the XSTS token, for the Microsoft access token
/// `access`.
fn xsts(access: &str) -> Result<Auth> {
    let user: Value = agent()
        .post("https://user.auth.xboxlive.com/user/authenticate")
        .set("x-xbl-contract-version", "1")
        .send_json(json!({
            "RelyingParty": "http://auth.xboxlive.com",
            "TokenType": "JWT",
            "Properties": {"AuthMethod": "RPS", "SiteName": "user.auth.xboxlive.com", "RpsTicket": format!("d={access}")}
        }))
        .context("Xbox user token")?
        .into_json()?;
    let user_token = user["Token"].as_str().ok_or_else(|| anyhow!("Xbox user token: no Token"))?;
    let resp = agent().post("https://xsts.auth.xboxlive.com/xsts/authorize").set("x-xbl-contract-version", "1").send_json(json!({
        "RelyingParty": "http://xboxlive.com",
        "TokenType": "JWT",
        "Properties": {"UserTokens": [user_token], "SandboxId": "RETAIL"}
    }));
    let v: Value = match resp {
        Ok(r) => r.into_json()?,
        Err(ureq::Error::Status(401, r)) => return Err(xsts_refused(&r.into_json::<Value>().unwrap_or(Value::Null))),
        Err(e) => return Err(e.into()),
    };
    parse_xsts(&v)
}

fn parse_xsts(v: &Value) -> Result<Auth> {
    let xui = &v["DisplayClaims"]["xui"][0];
    let s = |k: &str| xui[k].as_str().map(str::to_string).unwrap_or_default();
    let token = v["Token"].as_str().ok_or_else(|| anyhow!("XSTS: no Token"))?.to_string();
    let until = v["NotAfter"]
        .as_str()
        .and_then(|t| DateTime::parse_from_rfc3339(t).ok())
        .map(|t| t.with_timezone(&Utc))
        .unwrap_or_else(|| Utc::now() + Duration::hours(1));
    let auth = Auth { uhs: s("uhs"), token, xuid: s("xid"), gamertag: s("gtg"), until };
    if auth.uhs.is_empty() {
        bail!("XSTS: no user hash");
    }
    Ok(auth)
}

/// Why the Xbox network turned the account away (`XErr`).
fn xsts_refused(v: &Value) -> anyhow::Error {
    match v["XErr"].as_u64() {
        Some(2148916233) => anyhow!(crate::tr!(
            "这个 Microsoft 账号还没有 Xbox 档案，先在 xbox.com 登录一次",
            "This Microsoft account has no Xbox profile yet; sign in at xbox.com once first"
        )),
        Some(2148916235) => anyhow!(crate::tr!("Xbox 在这个国家或地区不可用", "Xbox isn't available in this country or region")),
        Some(2148916236..=2148916238) => anyhow!(crate::tr!("这个账号需要家长同意才能用 Xbox", "This account needs a parent's consent to use Xbox")),
        _ => anyhow!(crate::tr!("Xbox 拒绝了这个账号", "Xbox turned this account away")),
    }
}

/// What requests carry now: kept until shortly before it runs out.
fn auth() -> Result<Auth> {
    if let Some(a) = AUTH.lock().unwrap_or_else(|e| e.into_inner()).clone().filter(|a| a.until - Utc::now() > Duration::minutes(5)) {
        return Ok(a);
    }
    let a = xsts(&access_token()?)?;
    *AUTH.lock().unwrap_or_else(|e| e.into_inner()) = Some(a.clone());
    Ok(a)
}

fn get(auth: &Auth, url: &str) -> Result<Value> {
    Ok(agent()
        .get(url)
        .set("Authorization", &auth.header())
        .set("x-xbl-contract-version", "2")
        .set("Accept-Language", if crate::i18n::is_en() { "en-US" } else { "zh-CN" })
        .call()?
        .into_json()?)
}

// --------------------------------------------------------------- the titles

/// A game the account played, on any device.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "XboxTitle")]
pub struct Title {
    pub title_id: String,
    /// Package family name (`Name_publisherid`); empty for a title that has
    /// none (an Xbox 360 game).
    pub pfn: String,
    pub name: String,
    pub last_played: Option<DateTime<Utc>>,
    pub achieved: u32,
    pub total: u32,
    pub gamerscore: u32,
    pub gamerscore_total: u32,
    /// Minutes the Xbox network counted, when it says.
    pub minutes: Option<u64>,
}

fn parse_titles(v: &Value) -> Vec<Title> {
    let n = |x: &Value| x.as_u64().or_else(|| x.as_str().and_then(|s| s.parse().ok())).unwrap_or(0) as u32;
    v["titles"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter(|t| t["type"].as_str().is_none_or(|k| k.eq_ignore_ascii_case("Game")))
                .filter_map(|t| {
                    let title_id = t["titleId"].as_str().map(str::to_string).or_else(|| t["titleId"].as_u64().map(|x| x.to_string()))?;
                    let a = &t["achievement"];
                    Some(Title {
                        title_id,
                        pfn: t["pfn"].as_str().unwrap_or("").to_string(),
                        name: t["name"].as_str().unwrap_or("").to_string(),
                        last_played: t["titleHistory"]["lastTimePlayed"]
                            .as_str()
                            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                            .map(|d| d.with_timezone(&Utc)),
                        achieved: n(&a["currentAchievements"]),
                        total: n(&a["totalAchievements"]),
                        gamerscore: n(&a["currentGamerscore"]),
                        gamerscore_total: n(&a["totalGamerscore"]),
                        minutes: None,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn parse_minutes(v: &Value) -> BTreeMap<String, u64> {
    let mut out = BTreeMap::new();
    for list in v["statlistscollection"].as_array().into_iter().flatten() {
        for s in list["stats"].as_array().into_iter().flatten() {
            if !s["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case("MinutesPlayed")) {
                continue;
            }
            let title = s["titleid"].as_str().map(str::to_string).or_else(|| s["titleid"].as_u64().map(|x| x.to_string()));
            let value = s["value"].as_str().and_then(|x| x.parse::<u64>().ok()).or_else(|| s["value"].as_u64());
            if let (Some(t), Some(m)) = (title, value) {
                out.insert(t, m);
            }
        }
    }
    out
}

/// What was read, kept on this device.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Cache {
    pub account: Option<Account>,
    pub fetched_at: Option<DateTime<Utc>>,
    pub titles: Vec<Title>,
}

fn cache_file() -> std::path::PathBuf {
    paths::data_dir().join("xbox.json")
}

/// What was read last (empty when not signed in).
pub fn cache() -> Cache {
    std::fs::read(cache_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save_cache(c: &Cache) -> Result<()> {
    util::atomic_write(&cache_file(), &serde_json::to_vec(c)?)
}

/// The signed-in account, if any.
pub fn account() -> Option<Account> {
    client_id()?;
    cache().account
}

/// Read the account's titles and their play time again.
pub fn refresh() -> Result<Cache> {
    let auth = auth()?;
    let mut titles = parse_titles(&get(&auth, &format!("https://titlehub.xboxlive.com/users/xuid({})/titles/titlehistory/decoration/achievement", auth.xuid))?);
    let ids: Vec<String> = titles.iter().map(|t| t.title_id.clone()).collect();
    let mut minutes = BTreeMap::new();
    for chunk in ids.chunks(STATS_BATCH) {
        let stats: Vec<Value> = chunk.iter().map(|id| json!({"name": "MinutesPlayed", "titleid": id})).collect();
        let resp = agent()
            .post("https://userstats.xboxlive.com/batch")
            .set("Authorization", &auth.header())
            .set("x-xbl-contract-version", "2")
            .send_json(json!({"arrangebyfield": "xuid", "xuids": [auth.xuid], "stats": stats}));
        match resp {
            Ok(r) => minutes.extend(parse_minutes(&r.into_json()?)),
            // Play time is an extra: the titles stand without it.
            Err(e) => crate::logger::log("xbox", format!("reading play time failed: {e}")),
        }
    }
    for t in &mut titles {
        t.minutes = minutes.get(&t.title_id).copied();
    }
    let c = Cache { account: Some(Account { gamertag: auth.gamertag.clone(), xuid: auth.xuid.clone() }), fetched_at: Some(Utc::now()), titles };
    save_cache(&c)?;
    Ok(c)
}

/// [`refresh`] when signed in and the last reading is an hour old. Whether
/// it read again.
pub fn refresh_now_and_then() -> Result<bool> {
    let c = cache();
    if account().is_none() || c.fetched_at.is_some_and(|t| Utc::now() - t < Duration::hours(REFRESH_HOURS)) {
        return Ok(false);
    }
    refresh().map(|_| true)
}

/// The title of the Xbox app game `game` in the account's titles: by its
/// package name.
pub fn title_of<'a>(c: &'a Cache, game: &GameEntry) -> Option<&'a Title> {
    title_by_package(c, &game.exe.as_deref().and_then(crate::xbox::package_name)?)
}

/// The title of the package `name` (`Name` of `Name_publisherid`). One
/// package can be several titles (a game and its multiplayer mode, DOOM
/// Eternal's BATTLEMODE): the one played most, else the latest.
fn title_by_package<'a>(c: &'a Cache, name: &str) -> Option<&'a Title> {
    let name = name.to_lowercase();
    c.titles
        .iter()
        .filter(|t| !t.pfn.is_empty() && t.pfn.split('_').next().is_some_and(|p| p.to_lowercase() == name))
        .max_by_key(|t| (t.minutes.unwrap_or(0), t.achieved, t.last_played))
}

// ------------------------------------------------------------ achievements

/// One achievement of a title.
#[derive(Debug, Clone, PartialEq)]
pub struct XAchievement {
    pub id: String,
    pub name: String,
    pub description: String,
    pub icon: Option<String>,
    pub hidden: bool,
    pub gamerscore: Option<u32>,
    pub unlocked: Option<DateTime<Utc>>,
}

fn parse_achievements(v: &Value) -> Vec<XAchievement> {
    v["achievements"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|a| {
                    let id = a["id"].as_str().map(str::to_string).or_else(|| a["id"].as_u64().map(|x| x.to_string()))?;
                    let achieved = a["progressState"].as_str() == Some("Achieved");
                    let unlocked = achieved.then(|| {
                        a["progression"]["timeUnlocked"]
                            .as_str()
                            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                            .map(|d| d.with_timezone(&Utc))
                            .unwrap_or_else(Utc::now)
                    });
                    let description =
                        a["description"].as_str().filter(|d| !d.is_empty() || !achieved).or(a["lockedDescription"].as_str()).unwrap_or("").to_string();
                    Some(XAchievement {
                        id,
                        name: a["name"].as_str().unwrap_or("").to_string(),
                        description,
                        icon: a["mediaAssets"]
                            .as_array()
                            .and_then(|m| m.iter().find(|x| x["type"].as_str() == Some("Icon")).or(m.first()))
                            .and_then(|x| x["url"].as_str())
                            .map(str::to_string),
                        hidden: a["isSecret"].as_bool().unwrap_or(false),
                        gamerscore: a["rewards"]
                            .as_array()
                            .and_then(|r| r.iter().find(|x| x["type"].as_str() == Some("Gamerscore")))
                            .and_then(|x| x["value"].as_str())
                            .and_then(|s| s.parse().ok()),
                        unlocked,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Every achievement of the title `title_id`, unlocked or not.
pub fn achievements(title_id: &str) -> Result<Vec<XAchievement>> {
    let auth = auth()?;
    let mut out = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut url = format!("https://achievements.xboxlive.com/users/xuid({})/achievements?titleId={title_id}&maxItems=1000", auth.xuid);
        if let Some(t) = &token {
            url.push_str(&format!("&continuationToken={t}"));
        }
        let v = get(&auth, &url)?;
        out.extend(parse_achievements(&v));
        token = v["pagingInfo"]["continuationToken"].as_str().filter(|t| !t.is_empty()).map(str::to_string);
        if token.is_none() || out.len() > 5000 {
            break;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_package_of_several_titles_is_the_one_played() {
        let t = |id: &str, minutes: Option<u64>, achieved: u32| Title {
            title_id: id.into(),
            pfn: "BethesdaSoftworks.DOOMEternal-PC_3275kfvn8vcwc".into(),
            minutes,
            achieved,
            ..Default::default()
        };
        // DOOM Eternal: BATTLEMODE (no time, nothing earned) and the campaign.
        let c = Cache { titles: vec![t("battlemode", None, 0), t("campaign", Some(600), 12)], ..Default::default() };
        assert_eq!(title_by_package(&c, "bethesdasoftworks.doometernal-pc").map(|x| x.title_id.as_str()), Some("campaign"));
        // Only BATTLEMODE: that one, whatever it has.
        let c = Cache { titles: vec![t("battlemode", None, 0)], ..Default::default() };
        assert_eq!(title_by_package(&c, "BethesdaSoftworks.DOOMEternal-PC").map(|x| x.title_id.as_str()), Some("battlemode"));
        assert!(title_by_package(&c, "Other.Game").is_none());
    }

    #[test]
    fn signing_in_with_a_device_code() {
        let code = parse_device_code(
            &json!({"user_code": "ABCD-EFGH", "device_code": "dc", "verification_uri": "https://microsoft.com/link", "expires_in": 900, "interval": 5}),
        )
        .unwrap();
        assert_eq!((code.user_code.as_str(), code.interval), ("ABCD-EFGH", 5));
        assert_eq!(parse_poll(400, &json!({"error": "authorization_pending"})).unwrap(), Poll::Pending);
        assert_eq!(parse_poll(400, &json!({"error": "slow_down"})).unwrap(), Poll::SlowDown);
        assert!(parse_poll(400, &json!({"error": "expired_token"})).is_err());
        assert_eq!(parse_poll(200, &json!({"access_token": "a", "refresh_token": "r"})).unwrap(), Poll::Done { refresh: "r".into(), access: "a".into() });
        // The code itself never goes to the page.
        assert!(!serde_json::to_string(&code).unwrap().contains("dc"));
    }

    #[test]
    fn the_xsts_token_carries_the_user() {
        let a = parse_xsts(
            &json!({"Token": "t", "NotAfter": "2030-01-01T00:00:00.0000000Z", "DisplayClaims": {"xui": [{"uhs": "123", "xid": "2535", "gtg": "Player"}]}}),
        )
        .unwrap();
        assert_eq!(a.header(), "XBL3.0 x=123;t");
        assert_eq!((a.xuid.as_str(), a.gamertag.as_str()), ("2535", "Player"));
        assert!(parse_xsts(&json!({"Token": "t", "DisplayClaims": {"xui": [{}]}})).is_err());
        assert!(xsts_refused(&json!({"XErr": 2148916233u64})).to_string().contains("Xbox"));
    }

    #[test]
    fn titles_play_time_and_achievements() {
        let titles = parse_titles(&json!({"titles": [
            {"titleId": "1234", "pfn": "BethesdaSoftworks.ProjectGold_3275kfvn8vcwc", "name": "Starfield", "type": "Game",
             "achievement": {"currentAchievements": 12, "totalAchievements": 50, "currentGamerscore": 150, "totalGamerscore": 1000},
             "titleHistory": {"lastTimePlayed": "2026-11-20T10:00:00.000Z"}},
            {"titleId": "99", "name": "Xbox App", "type": "App"}
        ]}));
        assert_eq!(titles.len(), 1, "apps aren't games");
        assert_eq!((titles[0].achieved, titles[0].total, titles[0].gamerscore), (12, 50, 150));
        assert!(titles[0].last_played.is_some());
        let minutes = parse_minutes(&json!({"statlistscollection": [{"stats": [{"name": "MinutesPlayed", "titleid": "1234", "value": "754"}]}]}));
        assert_eq!(minutes.get("1234"), Some(&754));
        let a = parse_achievements(&json!({"achievements": [
            {"id": "1", "name": "First", "description": "Did it", "progressState": "Achieved", "progression": {"timeUnlocked": "2026-11-21T08:00:00Z"},
             "mediaAssets": [{"type": "Icon", "url": "https://images/1.png"}], "rewards": [{"type": "Gamerscore", "value": "10"}], "isSecret": false},
            {"id": "2", "name": "Secret", "description": "", "lockedDescription": "Keep playing", "progressState": "NotStarted", "isSecret": true}
        ]}));
        assert_eq!(a[0].unlocked.map(|t| t.to_rfc3339()), Some("2026-11-21T08:00:00+00:00".into()));
        assert_eq!((a[0].gamerscore, a[0].icon.as_deref()), (Some(10), Some("https://images/1.png")));
        assert!(a[1].unlocked.is_none() && a[1].hidden);
        assert_eq!(a[1].description, "");
    }
}
