// Run at the repository root. The Markdown table is the only list of surfaces.
import { execFileSync } from "node:child_process";
import { appendFileSync, existsSync, readFileSync } from "node:fs";
import { posix, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const matrix = "docs/feature-matrix.md";
// Always read, next to everything else in docs/.
const entries = ["AGENTS.md", "CLAUDE.md", "CONTRIBUTING.md", "README.md", "README.zh-CN.md", "rules/README.md", "docs/architecture.md", matrix, "docs/testing.md"];
const read = (file) => readFileSync(file, "utf8");
const git = (args, cwd) => execFileSync("git", args, { cwd, encoding: "utf8", maxBuffer: 16 * 1024 * 1024 });
// Inline Markdown links, and the HTML ones the README files are laid out with.
const links = (text) => [...text.matchAll(/\]\(([^)\n]+)\)|\b(?:href|src)="([^"\n]+)"/g)].map((m) => m[1] ?? m[2]).filter((url) => !/^[a-z]+:/i.test(url));
const relative = (file, path) => path ? posix.join(posix.dirname(file), decodeURIComponent(path)) : file;

// Tracked files on disk, and their folders with a trailing slash.
export function tracked() {
  const files = new Set(git(["ls-files", "-z"]).split("\0").filter((path) => path && existsSync(path)));
  for (const file of [...files]) {
    for (let dir = posix.dirname(file); dir !== "."; dir = posix.dirname(dir)) files.add(dir + "/");
  }
  return files;
}

// Repository guidance uses inline relative links and ATX headings.
export function checkLinks(file, text, files, load = read) {
  for (const link of links(text.replace(/^\x60\x60\x60[^]*?^\x60\x60\x60/gm, ""))) {
    const [path, anchor] = link.split("#");
    const target = relative(file, path);
    if (!files.has(target) && !files.has(target + "/")) throw new Error(file + ": unresolved link " + link);
    if (anchor && target.endsWith(".md")) {
      const headings = [...load(target).matchAll(/^#{1,6} (.+)$/gm)];
      const slug = (s) => s.trim().toLowerCase().replace(/[^\p{L}\p{M}\p{N}_ -]/gu, "").replaceAll(" ", "-");
      if (!headings.some((m) => slug(m[1]) === decodeURIComponent(anchor))) {
        throw new Error(file + ": unknown heading " + link);
      }
    }
  }
}

export function capabilities(text) {
  const rows = new Map();
  for (const line of text.split(/\r?\n/)) {
    if (!line.startsWith("|") || /^\|\s*(标识\s*\||[-:])/.test(line)) continue;
    const cells = line.split("|").map((part) => part.trim());
    const [, key, surface, code, tests, end] = cells;
    if (cells.length !== 6 || end !== "" || !/^[a-z][a-z0-9-]*$/.test(key) || !surface || !links(code).length) {
      throw new Error(matrix + ": invalid row " + line);
    }
    if (rows.has(key)) throw new Error(matrix + ": duplicate " + key);
    const testPaths = links(tests).map((p) => relative(matrix, p));
    if (!testPaths.length || testPaths.some((p) => !/(\/tests\/.+\.rs|\/test_[^/]+\.(mjs|py)|\.test\.mjs)$/.test(p))) {
      throw new Error(matrix + ": missing or invalid test for " + key);
    }
    const paths = links(code).map((p) => relative(matrix, p));
    rows.set(key, { surface, paths: [...paths, ...testPaths] });
  }
  if (!rows.size) throw new Error(matrix + ": empty capability table");
  return rows;
}

export function affected(rows, paths) {
  return [...rows].filter(([, row]) => row.paths.some((entry) =>
    paths.some((path) => entry.endsWith("/") ? path.startsWith(entry) : entry === path)));
}

// File names are data. They are shown in a code span, with everything that could end it, start a
// workflow command or hide text written as an escape. Long names lose their middle, long lists their end.
const shown = (path) => {
  const chars = [...path];
  if (chars.length > 160) chars.splice(60, chars.length - 159, "…");
  return "`" + chars.join("").replace(/[^\p{L}\p{M}\p{N} ._/()[\]@+',&!…-]/gu, (c) => "\\u{" + c.codePointAt(0).toString(16) + "}") + "`";
};
const names = (paths, most) => [...paths.slice(0, most).map(shown), ...(paths.length > most ? ["and " + (paths.length - most) + " more"] : [])];

const generated = "app/src/bindings/";
// Handwritten code of the core, the desktop app, its window and the plugins. Tests and the interface texts
// in both languages are left out, they have no callers to look up.
const product = /^(?:crates|app|plugin-[^/]+)\/.+\.(?:rs|tsx?|css|m?js|py|lua)$/s;
const aside = /\/(?:tests\/|test_[^/]+$|[^/]+\.test\.[^/]+$|i18n\/(?:[^/]+\.)?(?:en|zh-CN)\.ts$)/;

// Only the module of the sync records opens their file (crates/core/src/ledger/mod.rs says why): whoever else does,
// if only to copy it, can break the database. Documentation may name it.
const ledger = /^crates\/core\/(?:(?:src|tests)\/ledger\/|Cargo\.toml$)/;
const source = /^(?:crates|app|plugin-[^/]+|scripts|packaging|services)\/.+\.(?:rs|toml|tsx?|m?js|py|lua|sh|ps1)$/s;
export function checkRecords(files, load = read) {
  for (const file of files) {
    if (!source.test(file) || ledger.test(file) || /(?:^|\/)check-engineering\.(?:test\.)?mjs$/.test(file)) continue;
    const name = /\bsync\.db\b|\brusqlite\b|\blibsqlite3/.exec(load(file))?.[0];
    if (name) throw new Error(file + ": " + name + " belongs to crates/core/src/ledger alone, call that");
  }
}

// The note for a pull request: the rows it hits, and the code no row knows.
export function review(rows, paths) {
  const hits = affected(rows, paths).map(([key, row]) => "- " + key + " — " + row.surface);
  const bindings = paths.filter((path) => path.startsWith(generated));
  const unmatched = paths.filter((path) => product.test(path) && !aside.test(path) && !path.startsWith(generated) && !affected(rows, [path]).length);
  const lines = ["### Review affected surfaces / 影响提示", "", ...(hits.length ? hits : ["- No row matched / 没有命中"]), "",
    "Check callers and indirect effects too. Shared implementations can cover several clients. No per-directory edits required."];
  if (unmatched.length) {
    lines.push("", "### Not in the matrix / 未归类", "", ...names(unmatched, 20).map((name) => "- " + name), "",
      "No row lists this code, so look for its callers and tests yourself. Add a row only for a new entry point or shared behavior. Styles follow their own guide.");
  }
  if (bindings.length) lines.push("", "Generated types / 生成绑定: " + bindings.length + ". Review the Rust types they come from.");
  return lines.join("\n");
}

// --no-renames is intentional. Check the deleted source AND the added destination.
// NUL delimiters keep spaces, non-ASCII names and literal newlines unambiguous.
export function changes(base, head, cwd = process.cwd()) {
  const args = ["diff", "--raw", "--no-renames", "-z", base];
  if (head) args.push(head);
  const parts = git([...args, "--"], cwd).split("\0");
  const result = [];
  for (let i = 0; i < parts.length - 1; i += 2) {
    const [before, after] = parts[i].slice(1).split(" ");
    result.push({ before, after, path: parts[i + 1] });
  }
  return result;
}

const rule = /^(?:adapters\/[^/]+\.yaml|adapters\/achievements\/[^/]+\.json|rules\/games\/[^/]+\.yaml)$/;
const fixture = /^rules\/games\/([^/]+)\/[^/]+\/.+$/;
// Fixture data formats already used by the game rules, including extensionless saves.
const sampleName = /\/(?:[^/.]+|[^/]+\.(?:bin|dat|fla|jpg|meta|sav|save|screenshot|tmb|xml))$/i;
const ordinary = (mode) => mode === "000000" || mode === "100644";
const unsafe = /[\x00-\x1f\\]/;
// What docs/* may bring to main: the guides people read on GitHub, the pages of the site and the pictures in
// them. The rest of website/ is code (configuration, theme, scripts, packages) and ships with dev or a hotfix.
// Paths, types and modes are checked, not what a page says.
const page = /^(?:README(?:\.zh-CN)?|CHANGELOG|CONTRIBUTING|rules\/README|(?:docs|website)\/.+)\.md$/;
const picture = /^website\/public\/(?:screenshots|showcase)\/.+\.(?:png|webp)$/;
const hidden = /(?:^|\/)\./;

// A release branch names the minor version it freezes, release/1.2 for 1.2.0 (docs/release-process.md). dev still
// releases the way it did before release branches.
const release = /^release\/\d+\.\d+$/;

export function checkMain(branch, diff, files) {
  if (branch === "dev" || release.test(branch) || /^hotfix\/.+/.test(branch)) return;
  const kind = /^(docs|rules)\/.+/.exec(branch)?.[1];
  if (!kind || !diff.length) {
    throw new Error("Target dev. Only release/x.y, hotfix/*, dev, documentation-only docs/* and rules-only rules/* PRs may target main.");
  }
  if (kind === "docs") {
    const other = diff.filter(({ path, before, after }) => !ordinary(before) || !ordinary(after) || unsafe.test(path) || hidden.test(path)
      || !(page.test(path) || picture.test(path)));
    if (!other.length) return;
    throw new Error("docs/* only brings published guides, pages and pictures to main (docs/release-process.md). Use dev or hotfix/* for "
      + names(other.map((d) => d.path), 5).join(", "));
  }
  const removed = new Set(diff.filter((d) => d.after === "000000").map((d) => d.path));
  for (const { path, before, after } of diff) {
    const id = fixture.exec(path)?.[1];
    const owner = "rules/games/" + id + ".yaml";
    const sample = id && sampleName.test(path)
      && (files.has(owner) || (after === "000000" && removed.has(owner)));
    if (!ordinary(before) || !ordinary(after) || unsafe.test(path) || !(rule.test(path) || sample)) {
      throw new Error("rules/* only accepts regular packaged rules and matching fixtures: " + JSON.stringify(path));
    }
  }
  for (const path of files) {
    const id = fixture.exec(path)?.[1];
    if (id && removed.has("rules/games/" + id + ".yaml")) throw new Error("Orphaned sample: " + path);
  }
}

// What no app, plugin or package is built from. meta builds website/ on every run. LICENSE is not
// among them, the Decky package carries it.
const unbuilt = /^(?:[^/]+\.md|(?:docs|\.github)\/.+\.md|website\/.+|rules\/README\.md)$/;

export const needsBuild = (diff) => diff.some(({ path }) => !unbuilt.test(path));

function exists(commit) {
  try {
    git(["rev-parse", "--verify", "--quiet", commit + "^{commit}"]);
    return true;
  } catch (e) {
    if (e.status === 1) return false;
    throw e;
  }
}

const pull = process.env.GITHUB_EVENT_NAME === "pull_request";

// CI checks out the merge GitHub tries a pull request out with. Its first parent is the branch the request goes
// into. The base in the event can be older, and what others changed since would count as this request's.
function target() {
  if (exists("HEAD^2")) return "HEAD^1";
  throw new Error("Pull requests are checked on their merge commit");
}

// For the changes job of ci.yml. A new branch or a manual run has no commit before it: everything is built.
// When Git fails, so does the job, and the builds run as they only skip on a plain "false".
function buildScope(before) {
  const base = pull ? target() : before;
  const known = Boolean(base) && exists(base);
  const code = !known || needsBuild(changes(base, "HEAD"));
  console.log("code changed: %s%s", code, known ? "" : " (no base to compare with)");
  if (process.env.GITHUB_OUTPUT) appendFileSync(process.env.GITHUB_OUTPUT, "code=" + code + "\n");
}

function run() {
  if (process.argv[2] === "--build-scope") return buildScope(process.argv[3]);
  const files = tracked();
  const docs = new Set([...entries, ...[...files].filter((file) => file.startsWith("docs/") && file.endsWith(".md"))]);
  for (const file of docs) checkLinks(file, read(file), files);
  checkRecords(files);
  const rows = capabilities(read(matrix));
  console.log("Checked %d guides and %d capabilities", docs.size, rows.size);
  const base = pull ? target() : process.argv[2];
  if (!base) return;
  const diff = changes(base, pull ? "HEAD" : undefined);
  if (pull && process.env.GITHUB_BASE_REF === "main") checkMain(process.env.GITHUB_HEAD_REF, diff, files);
  const summary = review(rows, diff.map((d) => d.path));
  console.log(summary);
  if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, summary + "\n");
}

if (resolve(process.argv[1]) === fileURLToPath(import.meta.url)) run();
