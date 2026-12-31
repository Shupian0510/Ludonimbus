//! Where a sync compares what is in saves (contents.txt).
//!
//! Two devices can play their way to the very same saves, and a user can go back to
//! older ones or copy some by hand. So that two are the same says little of what
//! somebody chose, or which of them goes on from the other. More than once new
//! progress was replaced unasked because one more place took the one for the other
//! (#378). Each of them has to be in the list, with the reason why that is right there.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const LIST: &str = include_str!("contents.txt");

/// Besides all of sync/.
const MODULES: [&str; 3] = ["cloud/decide.rs", "cloud/line.rs", "cloud/lineage.rs"];

/// What looks for versions with the same contents.
const LOOKS: [&str; 7] = ["same_saves(", "version_of(", "has_these(", "kept_by(", "newest_with_these(", "others_with(", "is_nothing_else("];

/// What stands for the contents of saves next to `==` or `!=`.
const CONTENTS: [&str; 5] = ["hash", " told ", ".before.as_", ".before ==", ".left.as_"];

fn compares(code: &str) -> bool {
    let looks = |name: &str| code.contains(name) && !code.contains(&format!("fn {name}"));
    let is_compared = code.contains("==") || code.contains("!=");
    LOOKS.iter().any(|name| looks(name)) || (is_compared && CONTENTS.iter().any(|what| code.contains(what)))
}

/// The lines that do, by file and function.
fn found() -> BTreeMap<(String, String), Vec<String>> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let sync = std::fs::read_dir(src.join("sync")).unwrap().map(|entry| format!("sync/{}", entry.unwrap().file_name().to_string_lossy()));
    let mut all: BTreeMap<_, Vec<String>> = BTreeMap::new();
    for file in MODULES.iter().map(|name| name.to_string()).chain(sync) {
        let path: PathBuf = src.join(&file);
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let mut function = String::new();
        for line in text.lines().take_while(|line| !line.ends_with("mod tests {")) {
            let code = line.split("//").next().unwrap_or_default();
            if let Some((_, name)) = code.split_once("fn ") {
                function = name.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            }
            if compares(code) {
                all.entry((file.clone(), function.clone())).or_default().push(line.trim().to_string());
            }
        }
    }
    all
}

/// The list: a file, and under it each function with how many lines of it do, and why.
fn listed() -> BTreeMap<(String, String), usize> {
    let (mut all, mut file) = (BTreeMap::new(), "");
    for line in LIST.lines().filter(|line| !line.is_empty() && !line.starts_with("//")) {
        let Some(row) = line.strip_prefix("  ") else {
            file = line;
            continue;
        };
        let what = row.split_once(": ").filter(|(_, why)| !why.is_empty()).map(|(what, _)| what);
        let (function, lines) = what.and_then(|what| what.split_once(' ')).unwrap_or_else(|| panic!("contents.txt: no reason, or no number: {line}"));
        all.insert((file.to_string(), function.to_string()), lines.parse().unwrap_or_else(|_| panic!("contents.txt: no number: {line}")));
    }
    all
}

#[test]
fn contents_are_compared_only_where_somebody_said_why() {
    let (found, mut listed) = (found(), listed());
    let mut wrong = Vec::new();
    for ((file, function), lines) in found {
        let said = listed.remove(&(file.clone(), function.clone())).unwrap_or_default();
        if said != lines.len() {
            wrong.push(format!("{file} {function}: {} in the code, {said} in the list\n    {}", lines.len(), lines.join("\n    ")));
        }
    }
    wrong.extend(listed.into_keys().map(|(file, function)| format!("{file} {function}: only in the list")));
    let why = "That two saves are the same doesn't say that one goes on from the other, nor that somebody chose. Write into contents.txt why it is right here (docs/testing.md)";
    assert!(wrong.is_empty(), "{why}:\n{}", wrong.join("\n"));
}
