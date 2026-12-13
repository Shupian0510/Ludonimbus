import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { affected, capabilities, changes, checkLinks, checkMain } from "./check-engineering.mjs";

const row = "| sync-all | Desktop and Decky | [run](../core/run.rs) | [test](../core/tests/upload.rs) |";
const fixture = "rules/games/a/switch/slot 1/存档.sav";
const yaml = "rules/games/a.yaml";
const add = (path) => ({ path, before: "000000", after: "100644" });
const del = (path) => ({ path, before: "100644", after: "000000" });
const main = (diff, files = [yaml]) => checkMain("rules/game", diff, new Set(files));

test("relative links and local heading anchors must resolve", () => {
  const files = new Set(["docs/guide.md"]);
  const check = (link) => checkLinks("docs/index.md", "[x](" + link + ")", files, () => "## 3. 示例");
  check("guide.md#3-示例");
  assert.throws(() => check("missing.md"), /unresolved/);
  assert.throws(() => check("guide.md#gone"), /heading/);
  assert.throws(() => checkLinks("docs/feature-matrix.md", row, new Set(["core/run.rs"])), /upload.rs/);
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

test("existing release routes stay valid, unrelated branches fail", () => {
  for (const branch of ["dev", "hotfix/one", "docs/fix"]) checkMain(branch, [add("README.md")], new Set());
  for (const branch of ["feat/one", "rules", "rules/", "rules-typo/x"]) {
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
