import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import test from "node:test";
import { affected, capabilities, changes, checkLinks, checkMain, checkRecords, needsBuild, review, tracked } from "./check-engineering.mjs";

const row = "| sync-all | Desktop and Decky | [run](../core/run.rs) | [test](../core/tests/upload.rs) |";
const fixture = "rules/games/a/switch/slot 1/存档.sav";
const yaml = "rules/games/a.yaml";
const add = (path) => ({ path, before: "000000", after: "100644" });
const del = (path) => ({ path, before: "100644", after: "000000" });
const edit = (path) => ({ path, before: "100644", after: "100644" });
const main = (diff, files = [yaml]) => checkMain("rules/game", diff, new Set(files));
const docs = (diff) => checkMain("docs/fix", diff, new Set());

// A CI run or a Git hook around these tests must not reach the repositories and runs made here.
const env = Object.fromEntries(Object.entries(process.env).filter(([name]) => !/^(GIT|GITHUB)_/.test(name)));
const script = resolve("scripts/check-engineering.mjs");

// A throwaway repository. It also commits names and modes this disk cannot hold, and runs the script as ci.yml does.
function repo(t, files) {
  const cwd = mkdtempSync(join(tmpdir(), "ludonimbus-policy-"));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const config = ["core.autocrlf=false", "core.protectNTFS=false", "user.name=Test", "user.email=test@example.invalid", "commit.gpgsign=false"];
  const git = (...args) => execFileSync("git", [...config.flatMap((c) => ["-c", c]), ...args], { cwd, env, encoding: "utf8", stdio: "pipe" }).trim();
  const write = (path, content) => {
    mkdirSync(dirname(join(cwd, path)), { recursive: true });
    writeFileSync(join(cwd, path), content);
  };
  const put = (path, content) => {
    write(path, content);
    git("add", "--", path);
  };
  const entry = (path, mode = "100644") => git("update-index", "--add", "--cacheinfo", [mode, git("rev-parse", "HEAD:docs/a.md"), path].join());
  const commit = () => {
    git("commit", "-q", "--allow-empty", "-m", "step");
    return git("rev-parse", "HEAD");
  };
  const run = (variables, ...args) => {
    const { status, stdout, stderr } = spawnSync(process.execPath, [script, ...args], { cwd, env: { ...env, ...variables }, encoding: "utf8" });
    return { status, said: stdout + stderr };
  };
  git("init", "-q");
  for (const [path, content] of Object.entries(files)) write(path, content);
  git("add", "-A");
  const base = commit();
  // GitHub tries a pull request out as a merge onto the newest commit of its target, and CI checks that out.
  const pull = (branch, target, onto = base, ...args) => {
    const head = git("rev-parse", "HEAD");
    git("checkout", "-q", "--detach", onto);
    git("merge", "-q", "--no-ff", "-m", "merge", head);
    const result = run({ GITHUB_EVENT_NAME: "pull_request", GITHUB_BASE_REF: target, GITHUB_HEAD_REF: branch }, ...args);
    git("checkout", "-q", "--detach", head);
    return result;
  };
  return { cwd, git, put, entry, commit, run, base, pull };
}
// The least the whole script needs: every guide it always reads, and one capability.
const entries = ["README.md", "README.zh-CN.md", "rules/README.md", "CLAUDE.md"];
const guides = ["AGENTS.md", "CONTRIBUTING.md", "docs/architecture.md", "docs/testing.md", "docs/a.md", ...entries];
const project = { ...Object.fromEntries(guides.map((path) => [path, "# Title\n"])), "docs/feature-matrix.md": row + "\n", "core/run.rs": "", "core/tests/upload.rs": "" };

test("relative links and local heading anchors must resolve", () => {
  const files = new Set(["docs/guide.md"]);
  const check = (link) => checkLinks("docs/index.md", "[x](" + link + ")", files, () => "## 3. 示例");
  check("guide.md#3-示例");
  assert.throws(() => check("missing.md"), /unresolved/);
  assert.throws(() => check("guide.md#gone"), /heading/);
  assert.throws(() => checkLinks("docs/feature-matrix.md", row, new Set(["core/run.rs"])), /upload.rs/);
});

test("only one module opens the sync records", (t) => {
  const check = (path, text) => checkRecords(new Set(["crates/", path]), () => text);
  for (const path of ["crates/core/src/ledger/db.rs", "crates/core/tests/ledger/main.rs", "crates/core/Cargo.toml", "docs/development.md"]) {
    check(path, 'dir.join("sync.db"); use rusqlite::Connection;');
  }
  for (const path of ["crates/core/src/sync/mod.rs", "crates/core/src/ledger.rs", "crates/core/tests/sync_v2.rs", "app/src-tauri/src/main.rs", "plugin-decky/main.py",
    "scripts/install-linux.sh"]) {
    assert.throws(() => check(path, 'copy("sync.db")'), new RegExp("^Error: " + path + ": sync.db"));
  }
  assert.throws(() => check("crates/cli/Cargo.toml", 'rusqlite = "0.44"'), /rusqlite/);
  assert.throws(() => check("app/src-tauri/Cargo.toml", 'libsqlite3-sys = "0.41"'), /libsqlite3/);
  // Other databases, and words that only look like it.
  check("crates/core/src/openlist.rs", '"type": "sqlite3", "data.db", "resync.dbx", "my_sync.db"');
  // As CI runs it.
  const { put, run } = repo(t, project);
  put("crates/core/src/ledger/db.rs", '"sync.db"');
  assert.equal(run({}).status, 0);
  put("crates/core/src/state.rs", '"sync.db"');
  const { status, said } = run({});
  assert.notEqual(status, 0);
  assert.ok(said.includes("crates/core/src/state.rs: sync.db belongs to crates/core/src/ledger alone"), said);
});

test("each capability needs a distinct key and a test", () => {
  assert.equal(capabilities(row).size, 1);
  assert.throws(() => capabilities(row + "\n" + row), /duplicate/);
  assert.throws(() => capabilities(row.replace("/tests/", "/src/")), /invalid test/);
  assert.throws(() => capabilities(""), /empty/);
});

test("shared code points to multiple clients without requiring edits to each", () => {
  const rows = capabilities(readFileSync("docs/feature-matrix.md", "utf8"));
  const hits = (file) => affected(rows, [file]).map(([key]) => key);
  assert.ok(hits("crates/core/src/sync/run.rs").includes("sync-all"));
  assert.ok(hits("crates/core/src/sync/run.rs").includes("pending"));
  assert.ok(hits("rules/games/new.yaml").includes("rule-pack"));
  assert.deepEqual(hits("app/src/theme.css"), []);
});

test("release routes into main stay valid, unrelated branches fail", () => {
  for (const branch of ["release/1.2", "release/10.0", "hotfix/1.2.1", "hotfix/one", "dev", "docs/fix"]) {
    checkMain(branch, [add("README.md")], new Set());
  }
  for (const branch of ["feat/one", "claude/one", "rules", "rules/", "rules-typo/x", "release", "release/", "release/next", "release/1",
    "release/1.2.0", "release/1.2-rc", "releases/1.2", "release/1.2/fix"]) {
    assert.throws(() => checkMain(branch, [add(yaml)], new Set()), /Target dev/);
  }
  assert.throws(() => main([]), /Target dev/);
});

test("all currently shipped rule files and fixtures fit the policy", () => {
  const files = execFileSync("git", ["ls-files", "-z", "adapters", "rules/games"], { encoding: "utf8" })
    .split("\0").filter(Boolean);
  assert.ok(files.length);
  main(files.map(add), files);
});

test("allow packaged rules, matching samples, modifications and deletions", () => {
  main([add("adapters/a.yaml"), add("adapters/achievements/game.json"), add(yaml), add(fixture)]);
  main([{ ...add(yaml), before: "100644" }, del(fixture)]);
  main([del(fixture), del(yaml)], []);
  main([del(fixture), add("rules/games/a/switch/slot2/main")]);
});

test("reject mixed PRs, missing owners, non-regular files and either side of cross-directory moves", () => {
  for (const path of ["scripts/run.mjs", ".github/workflows/rules.yml", "adapters/scripts/a.yaml",
    "rules/games/a/pc/start.ps1", "rules/games/a/b.sav", "rules/games/a/pc/\nfoo", "adapters/other.json"]) {
    assert.throws(() => main([add(yaml), add(path)]), /regular/);
    assert.throws(() => main([del(path), add(yaml)]), /regular/);
  }
  assert.throws(() => main([add(fixture)], []), /regular/);
  assert.throws(() => main([del(yaml)], [fixture]), /Orphaned/);
  for (const mode of ["120000", "100755", "160000"]) {
    assert.throws(() => main([{ ...add(yaml), after: mode }]), /regular/);
    assert.throws(() => main([{ ...del(yaml), before: mode }]), /regular/);
  }
});

test("directory links work with and without a trailing slash", () => {
  const files = new Set([".github/ISSUE_TEMPLATE/"]);
  checkLinks("docs/index.md", "[a](../.github/ISSUE_TEMPLATE) [b](../.github/ISSUE_TEMPLATE/)", files);
});

test("an actual Git rename from outside the rules tree cannot pass as an addition", (t) => {
  const cwd = mkdtempSync(join(tmpdir(), "ludonimbus-policy-"));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const git = (...args) => execFileSync("git", args, { cwd });
  git("init", "-q");
  writeFileSync(join(cwd, "old name.md"), "example");
  git("add", ".");
  git("-c", "user.name=Test", "-c", "user.email=test@example.invalid", "-c", "commit.gpgsign=false", "commit", "-qm", "baseline");
  mkdirSync(join(cwd, "rules", "games"), { recursive: true });
  renameSync(join(cwd, "old name.md"), join(cwd, yaml));
  git("add", "-A");
  const diff = changes("HEAD", undefined, cwd);
  assert.deepEqual(diff, [del("old name.md"), add(yaml)]);
  assert.throws(() => main(diff), /regular/);
});

test("docs/* brings published guides, pages and pictures to main", () => {
  const published = ["README.md", "README.zh-CN.md", "CHANGELOG.md", "CONTRIBUTING.md", "rules/README.md", "docs/architecture.md", "docs/roadmap/README.md",
    "website/index.md", "website/en/guide/sync.md", "website/public/screenshots/zh-CN/library.png", "website/public/showcase/library.webp"];
  for (const change of [add, edit, del]) docs(published.map(change));
});

test("docs/* refuses anything else, alone or next to a page, at either end of a move", () => {
  const refused = ["crates/core/src/snapshot.rs", "app/src/App.tsx", "plugin-decky/main.py", "scripts/release.ps1", ".github/workflows/ci.yml",
    ".github/pull_request_template.md", "Cargo.lock", "app/package.json", "LICENSE", "AGENTS.md", "CLAUDE.md", yaml, "adapters/a.yaml", "crates/core/README.md",
    "website/package.json", "website/package-lock.json", "website/.vitepress/config.mts", "website/.vitepress/theme/index.ts",
    "website/.vitepress/theme/custom.css", "website/.vitepress/theme/notes.md", "website/scripts/indexnow.mjs", "website/guide/[game].paths.js",
    "website/public/robots.txt", "website/public/logo-light.svg", "website/public/app.js", "website/public/screenshots/en/a.svg",
    "website/public/screenshots/.hidden.png", "website/public/other/a.png", "docs/tool.mjs", "docs/a.md.ts", "docs/a.png", "docs/a\nb.md", "docs\\a.md"];
  for (const path of refused) {
    for (const change of [add, edit, del]) {
      assert.throws(() => docs([change(path)]), /docs\/\* only/, path);
      assert.throws(() => docs([edit("README.md"), change(path), add("docs/new.md")]), /docs\/\* only/, path);
    }
  }
  assert.throws(() => docs([]), /Target dev/);
  assert.throws(() => docs(Array.from({ length: 300 }, (_, i) => edit("crates/" + i + ".rs"))), ({ message }) => /295 more/.test(message) && message.length < 400);
});

test("of everything tracked, docs/* reaches the published guides, pages and pictures only", () => {
  const fits = (path) => {
    try {
      docs([edit(path)]);
      return true;
    } catch {
      return false;
    }
  };
  const files = [...tracked()].filter((path) => !path.endsWith("/"));
  const open = files.filter(fits);
  assert.deepEqual(open.filter((path) => !/^(docs|website)\//.test(path)).sort(),
    ["CHANGELOG.md", "CONTRIBUTING.md", "README.md", "README.zh-CN.md", "rules/README.md"]);
  assert.deepEqual(open.filter((path) => !/\.(md|png|webp)$/.test(path)), []);
  assert.deepEqual(files.filter((path) => /^(docs|website)\/.*\.(md|png|webp)$/.test(path) && !fits(path)), []);
  assert.ok(files.some((path) => path.startsWith("website/") && !fits(path)));
});

test("Git's own moves, modes and names meet the docs/* rules", (t) => {
  const { cwd, git, entry, base } = repo(t, { "docs/a.md": "# a\n", "core/old.rs": "fn old() {}\n" });
  const steps = [
    [true, () => git("mv", "docs/a.md", "docs/b.md"), [del("docs/a.md"), add("docs/b.md")]],
    [false, () => git("mv", "core/old.rs", "docs/old.md"), [del("core/old.rs"), add("docs/old.md")]],
    [false, () => git("mv", "docs/a.md", "core/a.md"), [add("core/a.md"), del("docs/a.md")]],
    [false, () => git("update-index", "--chmod=+x", "docs/a.md"), [{ ...edit("docs/a.md"), after: "100755" }]],
    [false, () => entry("docs/a.md", "120000"), [{ ...edit("docs/a.md"), after: "120000" }]],
    [false, () => entry("docs/module.md", "160000"), [{ ...add("docs/module.md"), after: "160000" }]],
    [true, () => entry("docs/存档 \"1\".md"), [add("docs/存档 \"1\".md")]],
    [false, () => entry("docs/a\nb.md"), [add("docs/a\nb.md")]],
    [false, () => entry("docs/a\\b.md"), [add("docs/a\\b.md")]],
    [false, () => {}, []],
  ];
  for (const [allowed, step, expected] of steps) {
    step();
    const diff = changes(base, git("write-tree"), cwd);
    assert.deepEqual(diff, expected);
    if (allowed) docs(diff);
    else assert.throws(() => docs(diff), expected.length ? /docs\/\* only/ : /Target dev/);
    git("reset", "-q", "--hard", base);
  }
});

test("a docs/* pull request into main is judged by its whole diff, into dev by none of this", (t) => {
  const { put, commit, pull } = repo(t, project);
  put("docs/architecture.md", "# Other title\n");
  put("website/public/screenshots/en/new.png", "picture");
  commit();
  assert.equal(pull("docs/fix", "main").status, 0);
  put("crates/core/src/snapshot.rs", "fn a() {}\n");
  commit();
  const { status, said } = pull("docs/fix", "main");
  assert.notEqual(status, 0);
  assert.match(said, /docs\/\* only.*`crates\/core\/src\/snapshot\.rs`/);
  assert.equal(pull("docs/fix", "dev").status, 0);
  assert.equal(pull("hotfix/one", "main").status, 0);
  assert.equal(pull("release/1.2", "main").status, 0);
  assert.match(pull("release/next", "main").said, /Target dev/);
});

test("a pull request answers for its own changes, also after its target moved on", (t) => {
  const { git, put, commit, run, base, pull } = repo(t, project);
  put("core/run.rs", "fn fixed() {}\n");
  const moved = commit();
  git("checkout", "-q", "--detach", base);
  put("docs/a.md", "# Other title\n");
  commit();
  assert.equal(pull("docs/fix", "main", moved).status, 0);
  // The base in GitHub's event can still be the old one.
  assert.match(pull("docs/fix", "main", moved, "--build-scope", base).said, /code changed: false/);
  // Putting back what the target had before is a change of code too.
  git("checkout", "-q", "--detach", moved);
  put("core/run.rs", "");
  put("docs/a.md", "# Other title\n");
  commit();
  assert.match(pull("docs/fix", "main", moved).said, /docs\/\* only.*`core\/run\.rs`/);
  assert.match(pull("docs/fix", "main", moved, "--build-scope", base).said, /code changed: true/);
  // Without the merge there is nothing to compare with. That is an error, not an empty diff.
  for (const args of [[], ["--build-scope", base]]) {
    const { status, said } = run({ GITHUB_EVENT_NAME: "pull_request", GITHUB_BASE_REF: "main", GITHUB_HEAD_REF: "hotfix/one" }, ...args);
    assert.notEqual(status, 0);
    assert.match(said, /merge commit/);
  }
});

test("builds are skipped only for changes known not to need them", () => {
  for (const path of ["README.md", "CHANGELOG.md", "AGENTS.md", "docs/roadmap/README.md", "rules/README.md", ".github/pull_request_template.md",
    ".github/ISSUE_TEMPLATE/engineering.md", "website/guide/sync.md", "website/package.json", "website/.vitepress/config.mts"]) {
    assert.equal(needsBuild([edit(path), add("docs/new.md")]), false, path);
  }
  for (const path of ["crates/core/src/snapshot.rs", "crates/core/tests/fixtures/cloud-0.6/README.md", "app/src/notes.md", "LICENSE", yaml, "adapters/a.yaml",
    ".github/workflows/ci.yml", ".github/ISSUE_TEMPLATE/config.yml", "scripts/check-engineering.mjs", "docs/tool.mjs", "docs/a\nb.md"]) {
    for (const change of [add, edit, del]) assert.equal(needsBuild([edit("docs/a.md"), change(path)]), true, path);
  }
  assert.equal(needsBuild([]), false);
});

test("an unknown range keeps the builds, a failing Git stops the job", (t) => {
  const { cwd, git, put, commit, run, base } = repo(t, { "docs/a.md": "# a\n", "core/old.rs": "fn old() {}\n" });
  const output = join(cwd, "output");
  const scope = (from) => {
    writeFileSync(output, "");
    const { status } = run({ GITHUB_OUTPUT: output }, "--build-scope", from);
    return [status === 0, readFileSync(output, "utf8")];
  };
  put("docs/a.md", "# b\n");
  commit();
  assert.deepEqual(scope(base), [true, "code=false\n"]);
  for (const unknown of ["", "0".repeat(40)]) assert.deepEqual(scope(unknown), [true, "code=true\n"]);
  git("mv", "core/old.rs", "docs/old.md");
  commit();
  assert.deepEqual(scope(base), [true, "code=true\n"]);
  git("checkout", "-q", "--orphan", "unborn");
  assert.deepEqual(scope(base), [false, ""]);
});

test("CI runs meta and ok for every change and skips builds on an explicit answer only", () => {
  const ci = readFileSync(".github/workflows/ci.yml", "utf8");
  const job = (name) => new RegExp("^  " + name + ":\\r?\\n(?:(?: {4}.*)?\\r?\\n)+", "m").exec(ci)[0];
  assert.match(job("changes"), /^ +BASE: \$\{\{ github\.event\.before \}\}\r?\n +run: node scripts\/check-engineering\.mjs --build-scope "\$BASE"$/m);
  // No condition, and no other commit than the one GitHub picks: for a pull request, its merge.
  for (const name of ["changes", "meta"]) assert.doesNotMatch(job(name), /^ {4}(if|needs):|^ +ref:/m);
  for (const name of ["test", "linux"]) assert.match(job(name), /^ {4}if: \$\{\{ !cancelled\(\) && needs\.changes\.outputs\.code != 'false' \}\}$/m);
  assert.match(job("ok"), /^ {4}if: always\(\)$/m);
  assert.match(job("ok"), /^ {4}needs: \[changes, meta, test, linux\]$/m);
});

test("the entry documents are read by default, with their HTML links and pictures", (t) => {
  const files = tracked();
  for (const path of entries) checkLinks(path, readFileSync(path, "utf8"), files);
  for (const gone of ["LICENSE", "README.zh-CN.md", "website/public/showcase/library.webp"]) {
    const rest = new Set([...files].filter((path) => path !== gone));
    assert.throws(() => checkLinks("README.md", readFileSync("README.md", "utf8"), rest), new RegExp("unresolved link " + gone));
  }
  for (const path of entries) {
    assert.throws(() => checkLinks(path, '<img src="gone.png">', files), /unresolved link gone\.png/);
    assert.throws(() => checkLinks(path, "[x](#gone)", files, () => "# Title"), /unknown heading #gone/);
  }
  const { put, run } = repo(t, project);
  assert.equal(run({}).status, 0);
  for (const path of entries) {
    put(path, "[x](gone.md)");
    const { status, said } = run({});
    assert.notEqual(status, 0);
    assert.ok(said.includes(path + ": unresolved link gone.md"), said);
    put(path, "# Title\n");
  }
});

test("the first batch of shared modules has rows in the matrix", () => {
  const rows = capabilities(readFileSync("docs/feature-matrix.md", "utf8"));
  for (const [path, key] of Object.entries({
    "crates/core/src/snapshot.rs": "scan-restore", "crates/core/src/cloud/library.rs": "game-card", "app/src/components/SaveLibrary.tsx": "game-card",
    "crates/core/src/gamebackup/new.rs": "game-backup", "crates/core/src/achievements/new.rs": "achievements",
    "crates/core/src/playtime.rs": "playtime", "app/src-tauri/src/commands/playtime.rs": "playtime", "crates/core/src/artsync.rs": "artwork",
  })) {
    assert.ok(affected(rows, [path]).some(([hit]) => hit === key), path);
  }
});

test("code outside the matrix is named file by file, next to the rows that were hit", () => {
  const rows = capabilities("| backup | Desktop | [a](../crates/core/src/run.rs) [b](../crates/core/src/backup/) | [test](../crates/core/tests/upload.rs) |");
  const unmatched = ["crates/core/src/snapshot.rs", "app/src-tauri/src/tray.rs", "app/src/theme.css", "plugin-decky/main.py", "plugin-millennium/backend/main.lua"];
  const listed = (text) => [...text.matchAll(/^- `(.+)`$/gm)].map((m) => m[1]);
  const mixed = review(rows, ["crates/core/src/run.rs", ...unmatched]);
  assert.match(mixed, /^- backup — Desktop$/m);
  assert.deepEqual(listed(mixed), unmatched);
  assert.match(mixed, /No per-directory edits required/);
  const none = review(rows, unmatched);
  assert.doesNotMatch(none, /^- backup/m);
  assert.deepEqual(listed(none), unmatched);
  // A folder covers new files too. Tests, interface texts, documents and scripts have no callers to look up.
  const quiet = review(rows, ["crates/core/src/backup/new.rs", "crates/core/tests/other.rs", "plugin-decky/test_main.py", "app/src/i18n/zh-CN.ts", "app/src/i18n/gameBackup.en.ts",
    "docs/a.md", "scripts/a.mjs", "app/package.json"]);
  assert.match(quiet, /^- backup/m);
  assert.deepEqual(listed(quiet), []);
  assert.doesNotMatch(quiet, /未归类/);
});

test("generated types are counted, long lists are cut and file names stay text", () => {
  const rows = capabilities(row);
  const bindings = review(rows, ["app/src/bindings/A.ts", "app/src/bindings/B.ts", "app/src/App.tsx"]);
  assert.match(bindings, /^- `app\/src\/App\.tsx`$/m);
  assert.match(bindings, /生成绑定.*2/);
  assert.doesNotMatch(bindings, /bindings\/A/);
  const many = review(rows, Array.from({ length: 5000 }, (_, i) => "crates/" + "x".repeat(4000) + i + ".rs"));
  assert.match(many, /4980/);
  assert.ok(many.length < 8000);
  const odd = review(rows, ["crates/a`\n::error::b.rs", "crates/##[error]c.rs", "crates/<img src=x>|d.rs", "crates/\u202esr.rs", "crates/存档 [1].rs"]);
  assert.deepEqual(odd.match(/^- `.*$/gm), ["- `crates/a\\u{60}\\u{a}\\u{3a}\\u{3a}error\\u{3a}\\u{3a}b.rs`", "- `crates/\\u{23}\\u{23}[error]c.rs`",
    "- `crates/\\u{3c}img src\\u{3d}x\\u{3e}\\u{7c}d.rs`", "- `crates/\\u{202e}sr.rs`", "- `crates/存档 [1].rs`"]);
});
