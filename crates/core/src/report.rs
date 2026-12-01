//! One-click reports (the 1.0 backlog, item 16): what Ludonimbus knows
//! about a problem the user hit (a game recognised wrongly, a missing
//! conversion rule, a save it can't find…) as the text of an issue, which
//! the user reads and edits before anything leaves the device.
//!
//! Everything in it goes through [`redact`] first: the user's name in paths,
//! e-mail addresses, passwords in addresses, tokens and keys are taken out.
//! Saves are listed by name and size only; their content goes along only
//! when the user ticks it, and then only to the developer's relay
//! ([`send`]), which keeps it private: the issue on GitHub is public, the
//! files are not. Builds without a relay open GitHub's issue page instead
//! ([`issue_page`]).

use crate::config::{AppConfig, GameEntry};
use crate::{crosssaves, logger, paths, savelib, snapshot};
use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The relay that turns reports into issues (on the developer's own
/// server), from the build (`LUDONIMBUS_REPORT_URL`); none in builds without it.
pub fn relay_url() -> Option<&'static str> {
    option_env!("LUDONIMBUS_REPORT_URL").map(str::trim).filter(|u| u.starts_with("https://"))
}

/// The issue page reports go to without a relay.
const ISSUES: &str = "https://github.com/Shupian0510/Ludonimbus/issues/new";

/// The most a report sends (text and attached saves together).
pub const MAX_BYTES: usize = 8 << 20;

/// The most characters of text a report sends: GitHub takes 65536, the
/// relay 60000 (it adds a line of its own).
const MAX_TEXT: usize = 59_000;

/// `text` cut to `max` characters, marked where it was cut.
fn clip(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((at, _)) => format!("{}\n…", &text[..at]),
        None => text.to_string(),
    }
}

/// What a report is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "ReportKind")]
pub enum Kind {
    /// The game, its platform or its saves were recognised wrongly.
    Misdetected,
    /// No rule says how to convert between two versions.
    MissingRule,
    /// A conversion a rule describes didn't work.
    Unconvertible,
    /// The save finder found nothing.
    SaveNotFound,
    /// Anything else (Settings › About).
    Feedback,
}

impl Kind {
    /// The issue template on GitHub, and the relay's label.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Misdetected => "misdetected",
            Kind::MissingRule => "missing-rule",
            Kind::Unconvertible => "conversion",
            Kind::SaveNotFound => "save-not-found",
            Kind::Feedback => "feedback",
        }
    }

    fn template(self) -> &'static str {
        match self {
            Kind::Misdetected => "misdetected.yml",
            Kind::MissingRule | Kind::Unconvertible => "missing-rule.yml",
            Kind::SaveNotFound => "save-not-found.yml",
            Kind::Feedback => "bug.yml",
        }
    }

    fn what(self) -> &'static str {
        match self {
            Kind::Misdetected => "Recognised wrongly / 识别有误",
            Kind::MissingRule => "No conversion rule / 缺少转换规则",
            Kind::Unconvertible => "Conversion didn't work / 转换不能用",
            Kind::SaveNotFound => "Saves not found / 存档找不到",
            Kind::Feedback => "Feedback / 反馈",
        }
    }
}

/// A save the user may attach: its name in the game's save folders and size.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "ReportSave")]
pub struct SaveFile {
    pub name: String,
    pub size: u64,
}

/// A report before it is sent: the user edits the title and body.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename = "ReportDraft")]
pub struct Draft {
    pub kind: Kind,
    pub title: String,
    pub body: String,
    /// The game's saves (a report about a game), to attach if the user wants.
    pub saves: Vec<SaveFile>,
    /// A relay is built in: "send to the developer" works.
    pub can_send: bool,
}

/// The report about `game` (or about Ludonimbus), with `note` (what the
/// screen it came from knows, like the program a save finder looked for).
/// The user's own words go above it (ReportDialog).
pub fn draft(cfg: &AppConfig, kind: Kind, game: Option<&GameEntry>, note: &str) -> Draft {
    let mut body = format!("### What / 什么问题\n\n{}\n", kind.what());
    if !note.trim().is_empty() {
        body += &format!("\n{}\n", note.trim());
    }
    let mut saves = Vec::new();
    let mut title = kind.what().to_string();
    if let Some(g) = game {
        title = format!("{}: {}", kind.what(), g.name);
        body += "\n### Game / 游戏\n\n";
        body += &format!("- name: {}\n", g.name);
        body += &format!("- kind: {}\n", crate::cloud::upgrade::line_kind(g));
        if let Some(a) = &g.adapter {
            body += &format!("- rule: {a}\n");
        }
        if let Some(s) = &g.store {
            body += &format!("- steam appid: {}\n", s.appid);
        }
        if let Some(p) = g.exe.as_deref().and_then(crate::xbox::package_name) {
            body += &format!("- xbox package: {p}\n");
        }
        body += &format!("- ids: {}\n", savelib::ids(g).join(", "));
        if let Some(r) = crosssaves::rule_for(g) {
            body += &format!("- cross-platform rule: {}\n", r.id);
        }
        body += &format!("- save patterns: {}\n", g.saves.join(", "));
        if let Ok((files, _)) = snapshot::scan_own(g) {
            saves = files.iter().map(|f| SaveFile { name: f.logical.clone(), size: f.size }).collect();
            body += &format!("- saves found: {}\n", saves.len());
            for f in saves.iter().take(40) {
                body += &format!("  - {} ({} B)\n", f.name, f.size);
            }
        }
    }
    body += "\n### Environment / 环境\n\n";
    body += &format!("- Ludonimbus {}\n", crate::APP_VERSION);
    body += &format!("- {} {}\n", std::env::consts::OS, std::env::consts::ARCH);
    body += &format!("- cloud: {}\n", crate::cloud::kind_id(&cfg.cloud));
    let log = recent_log(game.map(|g| g.key.as_str()));
    if !log.is_empty() {
        body += &format!("\n### Log / 日志\n\n```text\n{log}\n```\n");
    }
    Draft { kind, title: redact(&title), body: redact(&body), saves, can_send: relay_url().is_some() }
}

/// The last lines of the logs that say most about sync problems (about
/// `key` when given): syncing, launches, the background watcher, the cloud, the app.
fn recent_log(key: Option<&str>) -> String {
    let mut out = Vec::new();
    for name in ["sync.log", "runner.log", "watcher.log", "cloud.log", "app.log"] {
        let Ok(text) = std::fs::read_to_string(paths::logs_dir().join(name)) else { continue };
        let lines: Vec<&str> = text.lines().filter(|l| key.is_none_or(|k| l.contains(k))).collect();
        let from = lines.len().saturating_sub(if key.is_some() { 30 } else { 15 });
        out.extend(lines[from..].iter().map(|l| format!("{name}: {l}")));
    }
    out.join("\n")
}

/// `text` with what identifies the user taken out: their home folder and
/// name in paths, e-mail addresses, passwords in addresses, tokens and keys
/// (in query strings, `Bearer …`, long random-looking strings).
pub fn redact(text: &str) -> String {
    let mut s = text.to_string();
    if let Some(home) = dirs::home_dir().map(|h| h.to_string_lossy().into_owned()).filter(|h| h.len() > 3) {
        for form in [home.clone(), home.replace('\\', "/")] {
            s = replace_ci(&s, &form, "~");
        }
    }
    for var in ["USERNAME", "USER"] {
        if let Some(name) = std::env::var(var).ok().filter(|n| n.chars().count() >= 3) {
            for sep in ['\\', '/'] {
                s = replace_ci(&s, &format!("{sep}{name}{sep}"), &format!("{sep}<user>{sep}"));
            }
        }
    }
    let s = credentials(&s);
    let s = emails(&s);
    let s = query_secrets(&s);
    tokens(&s)
}

/// Every occurrence of `from` (any letter case) replaced.
fn replace_ci(s: &str, from: &str, to: &str) -> String {
    if from.is_empty() {
        return s.to_string();
    }
    let (lower, needle) = (s.to_lowercase(), from.to_lowercase());
    // Lowercasing can change lengths outside ASCII: then only exact matches.
    if lower.len() != s.len() || needle.len() != from.len() {
        return s.replace(from, to);
    }
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while let Some(at) = lower[i..].find(&needle) {
        out.push_str(&s[i..i + at]);
        out.push_str(to);
        i += at + needle.len();
    }
    out.push_str(&s[i..]);
    out
}

/// `scheme://user:password@host` → `scheme://<redacted>@host`.
fn credentials(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(at) = rest.find("://") {
        out.push_str(&rest[..at + 3]);
        rest = &rest[at + 3..];
        let end = rest.find(|c: char| c.is_whitespace() || c == '/').unwrap_or(rest.len());
        if let Some(sign) = rest[..end].rfind('@') {
            out.push_str("<redacted>");
            rest = &rest[sign..];
        }
    }
    out.push_str(rest);
    out
}

fn is_mail_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || "._%+-".contains(c)
}

/// E-mail addresses → `<email>`.
fn emails(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '@' {
            let mut start = out.len();
            for (n, c) in out.char_indices().rev() {
                if !is_mail_char(c) {
                    break;
                }
                start = n;
            }
            let mut end = i + 1;
            while end < chars.len() && (chars[end].is_ascii_alphanumeric() || chars[end] == '.' || chars[end] == '-') {
                end += 1;
            }
            let domain: String = chars[i + 1..end].iter().collect();
            let domain = domain.trim_end_matches('.');
            if start < out.len()
                && domain.contains('.')
                && domain.rsplit('.').next().is_some_and(|tld| tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphabetic()))
            {
                out.truncate(start);
                out.push_str("<email>");
                i += 1 + domain.chars().count();
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// `token=…`, `key=…`, `Bearer …` and the like → `<redacted>`.
fn query_secrets(s: &str) -> String {
    const NAMES: [&str; 10] = ["access_token=", "refresh_token=", "token=", "key=", "secret=", "password=", "passwd=", "sig=", "signature=", "bearer "];
    let mut out = s.to_string();
    for name in NAMES {
        let mut result = String::new();
        let lower = out.to_lowercase();
        if lower.len() != out.len() {
            continue;
        }
        let mut i = 0;
        while let Some(at) = lower[i..].find(name) {
            let start = i + at + name.len();
            result.push_str(&out[i..start]);
            // Taken out already (`access_token=` before `token=`): as it is.
            if out[start..].starts_with("<redacted>") {
                i = start;
                continue;
            }
            let end = out[start..].find(|c: char| c.is_whitespace() || "&\"',;)>".contains(c)).map_or(out.len(), |n| start + n);
            if end > start {
                result.push_str("<redacted>");
            }
            i = end;
        }
        result.push_str(&out[i..]);
        out = result;
    }
    out
}

/// Long random-looking strings (32+ letters and digits with both kinds and
/// no spaces) → `<token>`: keys, tokens, hashes.
fn tokens(s: &str) -> String {
    let mut out = String::new();
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        let long = word.len() >= 32;
        let digits = word.chars().filter(|c| c.is_ascii_digit()).count();
        let letters = word.chars().filter(|c| c.is_ascii_alphabetic()).count();
        if long && digits >= 4 && letters >= 4 {
            out.push_str("<token>");
        } else {
            out.push_str(word);
        }
        word.clear();
    };
    for c in s.chars() {
        if c.is_ascii_alphanumeric() || "-_+=".contains(c) {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

/// What the relay is sent.
#[derive(Serialize)]
struct Outgoing<'a> {
    kind: &'a str,
    title: &'a str,
    body: &'a str,
    version: &'a str,
    /// Attached saves: name and content (base64); kept on the relay only.
    files: Vec<(String, String)>,
}

#[derive(Deserialize)]
struct Answer {
    url: String,
}

/// Send the report (as the user edited it) through the developer's relay,
/// with the game's saves when `with_saves`: the new issue's address.
pub fn send(kind: Kind, title: &str, body: &str, game: Option<&GameEntry>, with_saves: bool) -> Result<String> {
    use base64::Engine;
    let url = relay_url().ok_or_else(|| anyhow!("this build has no report relay"))?;
    let mut files = Vec::new();
    let mut total = title.len() + body.len();
    if let (true, Some(g)) = (with_saves, game) {
        let (found, _) = snapshot::scan_own(g)?;
        for f in found {
            total += f.size as usize;
            if total > MAX_BYTES {
                bail!(crate::tr!("存档太大，超过 {} MB，不能附上", "The saves are too big (over {} MB) to attach", MAX_BYTES >> 20));
            }
            let data = std::fs::read(&f.abs).with_context(|| f.abs.display().to_string())?;
            files.push((redact(&f.logical), base64::engine::general_purpose::STANDARD.encode(data)));
        }
    }
    let body = clip(body, MAX_TEXT);
    let out = Outgoing { kind: kind.label(), title, body: &body, version: crate::APP_VERSION, files };
    let answer: Answer = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .post(url)
        .send_json(&out)
        .map_err(|e| match e {
            ureq::Error::Status(429, _) => anyhow!(crate::tr!("这会儿报告太多了，过一会儿再发", "Too many reports just now: try again later")),
            e => anyhow!(crate::tr!("报告没有发出去：{}", "The report wasn't sent: {}", e)),
        })?
        .into_json()?;
    logger::log("report", format!("sent a {} report: {}", kind.label(), answer.url));
    Ok(answer.url)
}

/// GitHub's page for a new issue of this kind with the title filled in
/// (the body goes on the clipboard: a long one doesn't fit an address).
pub fn issue_page(kind: Kind, title: &str) -> String {
    let enc = |s: &str| {
        s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect::<String>()
    };
    format!("{ISSUES}?template={}&title={}", kind.template(), enc(title))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_identifies_the_user_is_taken_out() {
        let t = redact("mail me at someone.name+x@example.co.uk or a@b");
        assert_eq!(t, "mail me at <email> or a@b");
        assert_eq!(redact("https://me:hunter2@dav.example.com/dav/"), "https://<redacted>@dav.example.com/dav/");
        assert_eq!(redact("GET /x?access_token=abc.def&y=1"), "GET /x?access_token=<redacted>&y=1");
        assert_eq!(redact("Authorization: Bearer eyJhbGciOi"), "Authorization: Bearer <redacted>");
        assert_eq!(redact("key 4f9a8b7c6d5e4f3a2b1c0d9e8f7a6b5c4d3e2f1a done"), "key <token> done");
        assert_eq!(redact("ZELDA MAJORA'S MASK.fla 131072"), "ZELDA MAJORA'S MASK.fla 131072", "ordinary text stays");
        if let Some(home) = dirs::home_dir() {
            let path = home.join("Saves").join("slot1.sav").to_string_lossy().into_owned();
            assert!(!redact(&path).contains(&home.to_string_lossy().into_owned()), "{}", redact(&path));
        }
    }

    #[test]
    fn long_text_is_cut_where_the_relay_takes_it() {
        assert_eq!(clip("abc", 5), "abc");
        assert_eq!(clip("日志日志日志", 2), "日志\n…");
        assert!(clip(&"x".repeat(70_000), MAX_TEXT).chars().count() <= MAX_TEXT + 2);
    }

    #[test]
    fn a_report_names_its_template() {
        assert!(issue_page(Kind::Misdetected, "A: B").ends_with("template=misdetected.yml&title=A%3A%20B"));
        assert_eq!(Kind::SaveNotFound.label(), "save-not-found");
    }
}
