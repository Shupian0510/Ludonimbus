//! What each way into a sync does, for everything a device can be at
//! (table.md): how it stands with the cloud, whether a version still waits,
//! what became of its saves, and who starts it. A cell isn't what was meant,
//! it is a story that is told. A change that makes one of them different
//! shows which.

use super::known::{self, Row};
use super::moments::AWAY;
use super::run::{run, Did, Ran};
use super::story::{self, Story};
use super::world::Here;
use ludonimbus_core::sync::{Outcome, Skip, Status, StatusReport};
use std::collections::BTreeSet;
use std::fmt::Write;

/// How Bob stands with the cloud: who there is, what happened, and what
/// happens after a version of his came to wait.
struct Stand {
    title: &'static str,
    devices: [&'static str; 2],
    before: &'static [&'static str],
    after: &'static [&'static str],
}

/// Something that can be so, and the steps it takes.
type Part = (&'static str, &'static [&'static str]);

const PCS: [&str; 2] = ["Ann: Pc sky", "Bob: Pc sky"];
const STEAM: [&str; 2] = ["Ann: Steam sky", "Bob: Steam sky"];
const FIRST: &[&str] = &["Ann plays a1", "Ann exits"];
const SYNCED: &[&str] = &["Ann plays a1", "Ann exits", "Bob launches"];
const NEWER: &[&str] = &["Ann launches", "Ann plays a4", "Ann exits"];

const STANDS: [Stand; 11] = [
    Stand { title: "第一次同步，云端还没有这款游戏", devices: PCS, before: &[], after: &[] },
    Stand { title: "第一次同步，云端有另一台的存档", devices: PCS, before: FIRST, after: &[] },
    Stand { title: "模拟器第一次同步，云端有 Switch 的存档", devices: ["Ann: Switch sky", "Bob: Eden sky-9"], before: FIRST, after: &[] },
    Stand { title: "同步过，云端没有更新的", devices: PCS, before: SYNCED, after: &[] },
    Stand { title: "同步过，云端有另一台更新的", devices: PCS, before: SYNCED, after: NEWER },
    Stand {
        title: "同步过，两边都有新进度，问过用哪一份，还没有选",
        devices: PCS,
        before: &["Ann plays a1", "Ann exits", "Bob launches", "Ann plays a4", "Ann exits", "Bob plays b5", "Bob launches"],
        after: &[],
    },
    Stand { title: "同步过，移除以后又加回来", devices: PCS, before: SYNCED, after: &["Bob adds the game again"] },
    Stand { title: "同步过，现在连不上云盘", devices: PCS, before: SYNCED, after: &["Bob goes offline"] },
    Stand {
        title: "Steam 游戏选了「备份」，云端没有更新的", devices: STEAM, before: &["Ann plays a1", "Ann exits", "Bob launches", "Bob exits"], after: &[]
    },
    Stand {
        title: "Steam 游戏选了「备份」，另一台也是，它有更新的",
        devices: STEAM,
        before: &["Ann plays a1", "Ann exits", "Bob launches", "Bob exits"],
        after: NEWER,
    },
    Stand {
        title: "Steam 游戏选了「备份」，另一台选了「同步」，它有更新的",
        devices: ["Ann: Steam sky, synced", "Bob: Steam sky"],
        before: &["Bob plays b1", "Bob exits", "Ann launches"],
        after: NEWER,
    },
];

/// Whether a version of Bob's waits for the cloud.
const WAITS: [Part; 2] = [("没有", &[]), ("有一份", &["Bob goes offline", "Bob plays b2", "Bob exits", "Bob comes online"])];

/// What became of the saves here since.
const SAVES: [Part; 5] = [
    ("没有变", &[]),
    ("又玩过", &["Bob plays b7"]),
    ("不见了", &["Bob deletes its saves"]),
    ("不见了，从头玩过", &["Bob deletes its saves", "Bob plays b7"]),
    ("存储卡拔了", &["Bob takes the card out"]),
];

/// The same where he never had any.
const NONE_YET: [Part; 2] = [("还没有", &[]), ("玩过", &["Bob plays b7"])];

/// Who starts it.
const ENTRIES: [(&str, &str); 8] = [
    ("启动前", "Bob launches"),
    ("玩完", "Bob exits"),
    ("立即同步", "Bob syncs"),
    ("全部同步", "Bob syncs all"),
    ("后台", "Bob works in the background"),
    ("玩的时候", "Bob uploads while playing"),
    ("手动备份", "Bob keeps its saves"),
    ("看页面", "Bob looks"),
];

/// The columns of what is told: one for each entry, and the known problems
/// that it comes to with all of them.
const COLUMNS: usize = ENTRIES.len() + 1;

/// A line of the table, and the steps up to there.
struct Line {
    stand: &'static Stand,
    waits: &'static str,
    saves: &'static str,
    steps: Vec<&'static str>,
}

fn lines() -> Vec<Line> {
    let mut lines = Vec::new();
    for stand in &STANDS {
        for (waits, waiting) in WAITS {
            let before = || stand.before.iter().chain(waiting).chain(stand.after);
            let parts: &[Part] = if before().any(|step| step.starts_with("Bob")) { &SAVES } else { &NONE_YET };
            lines.extend(parts.iter().map(|(saves, since)| Line { stand, waits, saves, steps: before().chain(*since).copied().collect() }));
        }
    }
    lines
}

/// The story of every cell, line by line. Its last step is the one it is
/// about.
pub fn stories() -> Vec<Story> {
    let story = |line: &Line, act: &'static str| {
        let story = story::read(line.stand.devices.iter().chain(&line.steps).copied().chain([act]));
        story.unwrap_or_else(|e| panic!("{}: {e:#}", line.stand.title))
    };
    lines().iter().flat_map(|line| ENTRIES.map(|(_, act)| story(line, act))).collect()
}

/// How a cell went.
pub struct Went {
    says: String,
    /// The known problems it comes to, in that step or later.
    tickets: BTreeSet<String>,
    /// The story, when it goes wrong in a way no row of known.txt explains.
    pub wrong: Option<Ran>,
}

/// Tells the story of a cell.
pub fn went(rows: &[Row], story: &Story) -> Went {
    let ran = run(story);
    let says = ran.did.get(story.steps.len() - 1).map_or("还没走到".to_string(), words);
    let past = known::past(rows, ran);
    let tickets = past.rows().iter().map(|&n| rows[n].ticket.clone()).collect();
    Went { says, tickets, wrong: past.ran.wrong.is_some().then_some(past.ran) }
}

/// What a page says, or the game's line in the list: the words on the screen
/// (`format.status` in app/src/i18n/zh-CN.ts).
fn seen(page: &StatusReport) -> String {
    let status = match page.status {
        Status::NoCloud => "未连接云盘",
        Status::Empty => "暂无存档",
        Status::NotUploaded => "尚未上传",
        Status::Synced => "已同步",
        Status::LocalChanged => "待上传",
        Status::CloudNewer => "云端有更新",
        Status::CanRestore => "可从云端恢复",
        Status::SavesMissing => "本机存档不见了",
        Status::Conflict => "存档冲突",
        Status::Offline => "云端离线",
        Status::Error => "出错",
    };
    match page.pending {
        0 => status.to_string(),
        n => format!("{status}，{n} 个等待上传"),
    }
}

/// What came of a step, in a few words: what is seen in the cloud and on the
/// device, what the user is told, and what they see then. `HEAD` explains
/// them.
fn words(did: &Did) -> String {
    let page = did.page.as_ref().map(seen);
    let mut words = Vec::new();
    if did.sent > 0 {
        words.push("补传");
    }
    if did.uploaded > 0 {
        words.push("上传");
    }
    if did.beside > 0 {
        words.push("另存");
    }
    if did.queued > 0 {
        words.push("留着等传");
    }
    match (&did.was, &did.is) {
        (was, is) if was == is => {}
        (_, Here::Nothing) => words.push("存档没了"),
        _ if did.steam => words.push("Steam 带来"),
        _ => words.push("取回"),
    }
    if did.asked {
        words.push("问");
    }
    match (&did.error, &did.outcome) {
        (Some(e), _) if e.contains(AWAY) => words.push("连不上云盘"),
        (Some(e), _) if e.contains("No save files") => words.push("没有找到存档"),
        (Some(_), _) => words.push("报错"),
        (_, Some(Outcome::Skipped { why, .. })) => words.push(match why {
            Skip::SavesMissing => "说存档不在本机",
            Skip::SteamCloud => "说由 Steam 云管",
            _ => "说云端有更新的",
        }),
        (_, Some(Outcome::Offline { .. })) => words.push("连不上云盘"),
        (_, Some(Outcome::NothingToSave)) => words.push("没有找到存档"),
        // Somebody only looked.
        (None, None) if page.is_some() => {}
        _ if words.is_empty() => words.push("不动"),
        _ => {}
    }
    match (page, words.join("，")) {
        (Some(page), done) if done.is_empty() => page,
        (Some(page), done) => format!("{done}（{page}）"),
        (None, done) => done,
    }
}

/// What stands in the table, line by line: a known problem that every cell of
/// a line comes to stands at its end.
pub fn told(went: &[Went]) -> Vec<String> {
    let mut told = Vec::new();
    for line in went.chunks(ENTRIES.len()) {
        let all = line.iter().skip(1).fold(line[0].tickets.clone(), |all, cell| &all & &cell.tickets);
        told.extend(line.iter().map(|cell| cell.tickets.difference(&all).fold(cell.says.clone(), |says, ticket| format!("{says} ✗{ticket}"))));
        told.push(all.into_iter().collect::<Vec<_>>().join(" "));
    }
    told
}

/// Where the `n`th of them stands.
pub fn place(n: usize) -> String {
    let line = &lines()[n / COLUMNS];
    let column = ENTRIES.get(n % COLUMNS).map_or("已知问题", |(entry, _)| entry);
    format!("{}，等着上传的：{}，本机存档：{}，{column}", line.stand.title, line.waits, line.saves)
}

/// table.md with this in it.
pub fn written(told: &[String]) -> String {
    let mut text = String::from(HEAD);
    let mut last = "";
    for (line, told) in lines().iter().zip(told.chunks(COLUMNS)) {
        if line.stand.title != last {
            last = line.stand.title;
            let entries: String = ENTRIES.iter().map(|(entry, _)| format!(" {entry} |")).collect();
            let _ = write!(text, "\n## {last}\n\n| 等着上传的 | 本机存档 |{entries} 已知问题 |\n|---|---|{}\n", "---|".repeat(COLUMNS));
        }
        let cells: String = told.iter().map(|cell| if cell.is_empty() { " |".to_string() } else { format!(" {cell} |") }).collect();
        let _ = writeln!(text, "| {} | {} |{cells}", line.waits, line.saves);
    }
    text
}

const HEAD: &str = "\
# 每个入口在每种情形下做什么

这张表由[几台设备一起走的同步检查](../../../../docs/testing.md#几台设备一起走的同步检查)走出来，不要手改。写的是现在的程序会怎么做，不是应该怎么做：`✗` 后面是还没修好的工单，每一格都有的放在最后一列。

- **上传**：本机的存档成为云端最新的一份。**另存**：也传上去，但不算最新的。**补传**：等着上传的那份传上去了。**留着等传**：先留在本机，连上以后再传。
- **取回**：本机的存档换成云端的。**Steam 带来**：同样换了，是 Steam 自己换的。
- **问**：两边都有新进度，问用户用哪一份。**说……**：不动存档，只告诉用户。**不动**：没有什么要做，也没有什么要说。
- 「看页面」一列是游戏页面上写的。「全部同步」一列的括号里，是做完以后列表上写的。
";

/// What stands in table.md as it is, in the same order.
pub fn read(text: &str) -> Vec<String> {
    let lines = text.lines().filter(|line| line.starts_with("| ") && !line.starts_with("| 等着上传的 "));
    lines.flat_map(|line| line.trim_matches('|').split('|').skip(2).map(|cell| cell.trim().to_string()).collect::<Vec<_>>()).collect()
}
