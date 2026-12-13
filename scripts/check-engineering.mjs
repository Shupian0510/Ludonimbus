// Run at the repository root. The Markdown table is the only list of surfaces.
import { execFileSync } from "node:child_process";
import { appendFileSync, existsSync, readFileSync } from "node:fs";
import { posix, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const matrix = "docs/feature-matrix.md";
const read = (file) => readFileSync(file, "utf8");
const git = (args, cwd) => execFileSync("git", args, { cwd, encoding: "utf8", maxBuffer: 16 * 1024 * 1024 });
const links = (text) => [...text.matchAll(/\]\(([^)\n]+)\)/g)].map((m) => m[1]).filter((url) => !/^[a-z]+:/i.test(url));
const relative = (file, path) => path ? posix.join(posix.dirname(file), decodeURIComponent(path)) : file;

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

export function checkMain(branch, diff, files) {
  if (branch === "dev" || /^(hotfix|docs)\/.+/.test(branch)) return;
  if (!/^rules\/.+/.test(branch) || !diff.length) {
    throw new Error("Target dev. Only dev, hotfix/*, docs/* and rules-only rules/* PRs may target main.");
  }
  const removed = new Set(diff.filter((d) => d.after === "000000").map((d) => d.path));
  for (const { path, before, after } of diff) {
    const id = fixture.exec(path)?.[1];
    const owner = "rules/games/" + id + ".yaml";
    const sample = id && sampleName.test(path)
      && (files.has(owner) || (after === "000000" && removed.has(owner)));
    if (!ordinary(before) || !ordinary(after) || /[\x00-\x1f\\]/.test(path) || !(rule.test(path) || sample)) {
      throw new Error("rules/* only accepts regular packaged rules and matching fixtures: " + JSON.stringify(path));
    }
  }
  for (const path of files) {
    const id = fixture.exec(path)?.[1];
    if (id && removed.has("rules/games/" + id + ".yaml")) throw new Error("Orphaned sample: " + path);
  }
}

function run() {
  const files = new Set(git(["ls-files", "-z"]).split("\0").filter((p) => p && existsSync(p)));
  const docs = ["AGENTS.md", "CONTRIBUTING.md", "docs/architecture.md", matrix, "docs/testing.md"];
  for (const file of [...files]) {
    if (file.startsWith("docs/") && file.endsWith(".md") && !docs.includes(file)) docs.push(file);
    for (let dir = posix.dirname(file); dir !== "."; dir = posix.dirname(dir)) files.add(dir + "/");
  }
  for (const file of docs) checkLinks(file, read(file), files);
  const rows = capabilities(read(matrix));
  console.log("Checked %d guides and %d capabilities", docs.length, rows.size);
  const pr = process.env.GITHUB_EVENT_NAME === "pull_request";
  const base = pr ? process.env.PR_BASE_SHA : process.argv[2];
  if (pr && !base) throw new Error("PR base SHA required");
  if (!base) return;
  const diff = changes(base, pr ? "HEAD" : undefined);
  if (pr && process.env.GITHUB_BASE_REF === "main") checkMain(process.env.GITHUB_HEAD_REF, diff, files);
  const hits = affected(rows, diff.map((d) => d.path));
  const summary = ["### Review affected surfaces / 影响提示", ...hits.map(([key, row]) => "- " + key + " — " + row.surface),
    "Check callers and indirect effects too. Shared implementations can cover several clients. No per-directory edits required."].join("\n");
  console.log(summary);
  if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, summary + "\n");
}

if (resolve(process.argv[1]) === fileURLToPath(import.meta.url)) run();
