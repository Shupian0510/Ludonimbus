// How far the cloud's games are while several come here together
// (src/importShare.ts): how many ended and how much of the way is behind,
// tried with steps made up here as the backend tells them: `npm test`.
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";
import { pathToFileURL } from "node:url";
import ts from "typescript";

const tmp = mkdtempSync(join(tmpdir(), "ludonimbus-import-share-"));
after(() => rmSync(tmp, { recursive: true, force: true }));
const source = readFileSync(new URL("src/importShare.ts", import.meta.url), "utf8");
const js = ts.transpileModule(source, { compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2020 } });
writeFileSync(join(tmp, "importShare.mjs"), js.outputText);
const { importShare, isEnd } = await import(pathToFileURL(join(tmp, "importShare.mjs")));

/** The steps of a game on its way, one of each. */
const underWay = {
  waiting: { kind: "waiting" },
  checking: { kind: "checking" },
  downloading: { kind: "downloading", done: 300, total: 1000 },
  applying: { kind: "applying" },
};

/** How a game can end. */
const ends = {
  taken: { kind: "taken" },
  same: { kind: "same" },
  ahead: { kind: "ahead" },
  compare: { kind: "compare" },
  added: { kind: "added" },
  failed: { kind: "failed", message: "The cloud can't be reached" },
};

/** The rows of games imported together, at these steps. */
const games = (...steps) => steps.map((step, i) => ({ key: `cloud ${i}`, name: `Game ${i}`, cover: null, step, added: null }));

/** How far one game at `step` is. */
const shareOf = (step) => importShare(games(step)).share;

/** The kinds of step the backend tells: the union in src/bindings/ImportStep.ts, generated from the Rust type. */
function toldKinds() {
  const file = ts.createSourceFile("ImportStep.ts", readFileSync(new URL("src/bindings/ImportStep.ts", import.meta.url), "utf8"), ts.ScriptTarget.Latest);
  const alias = file.statements.find((s) => ts.isTypeAliasDeclaration(s) && s.name.text === "ImportStep");
  assert.ok(alias && ts.isUnionTypeNode(alias.type), "ImportStep is a union of steps");
  return alias.type.types.map((t) => {
    const kind = ts.isTypeLiteralNode(t) && t.members.find((m) => m.name?.text === "kind");
    assert.ok(kind && ts.isLiteralTypeNode(kind.type), "each step has its kind");
    return kind.type.literal.text;
  });
}

test("every step the backend tells is either on the way or an end", () => {
  assert.deepEqual(
    toldKinds().sort(),
    [...Object.keys(underWay), ...Object.keys(ends)].sort(),
    "a step was added or removed: put it in underWay or ends here, as Step::is_end has it (crates/core/src/cloudimport.rs)",
  );
  for (const [kind, step] of Object.entries(underWay)) assert.equal(isEnd(step), false, kind);
  for (const [kind, step] of Object.entries(ends)) assert.equal(isEnd(step), true, kind);
});

test("nothing to import: none ended, none of the way", () => {
  assert.deepEqual(importShare([]), { done: 0, share: 0 });
});

test("one ended, one still waiting: one done and half of the way, however the first ended", () => {
  for (const [kind, end] of Object.entries(ends)) {
    const rows = games(end, underWay.waiting);
    const before = structuredClone(rows);
    assert.deepEqual(importShare(rows), { done: 1, share: 0.5 }, kind);
    assert.deepEqual(rows, before, `${kind}: each keeps its own step`);
  }
});

test("one ended, one downloading: one done and past half of the way", () => {
  for (const [kind, end] of Object.entries(ends)) {
    const { done, share } = importShare(games(end, { kind: "downloading", done: 500, total: 1000 }));
    assert.equal(done, 1, kind);
    assert.ok(share > 0.5 && share < 1, `${kind}: ${share}`);
  }
});

test("a failed one and one to compare are done too, and stay failed and to compare: done isn't how many were taken", () => {
  const rows = games(ends.taken, ends.failed, ends.compare, underWay.downloading);
  const before = structuredClone(rows);
  assert.equal(importShare(rows).done, 3);
  assert.deepEqual(rows, before, "the failed one keeps its message, the one to compare stays to compare");
  // The bar doesn't tell how one ended, its row does.
  assert.equal(importShare(games(ends.failed, underWay.waiting)).share, importShare(games(ends.taken, underWay.waiting)).share);
});

test("a game's share grows with each step and is whole only once it ended", () => {
  const way = [
    underWay.waiting,
    underWay.checking,
    { kind: "downloading", done: 0, total: 1000 },
    { kind: "downloading", done: 500, total: 1000 },
    { kind: "downloading", done: 1000, total: 1000 },
    underWay.applying,
  ].map(shareOf);
  assert.equal(way[0], 0, "waiting");
  for (let i = 1; i < way.length; i++) assert.ok(way[i] > way[i - 1], `step ${i}: ${way[i - 1]} then ${way[i]}`);
  assert.ok(way.at(-1) < 1, "applying hasn't ended");
  for (const [kind, end] of Object.entries(ends)) assert.equal(shareOf(end), 1, kind);
});

test("a download of no known size counts as just begun, more bytes than told as all of them", () => {
  const begun = shareOf({ kind: "downloading", done: 0, total: 1000 });
  const all = shareOf({ kind: "downloading", done: 1000, total: 1000 });
  assert.equal(shareOf({ kind: "downloading", done: 0, total: 0 }), begun);
  assert.equal(shareOf({ kind: "downloading", done: 4096, total: 0 }), begun);
  assert.equal(shareOf({ kind: "downloading", done: 1500, total: 1000 }), all);
  const { done, share } = importShare(games({ kind: "downloading", done: 4096, total: 0 }, underWay.waiting));
  assert.equal(done, 0);
  assert.ok(Number.isFinite(share) && share > 0 && share < 0.5, `${share}`);
});

test("together, done counts the ones that ended and the share is the average of each game's", () => {
  const steps = [...Object.values(underWay), ...Object.values(ends)];
  const { done, share } = importShare(games(...steps));
  assert.equal(done, Object.keys(ends).length);
  const average = steps.map(shareOf).reduce((a, b) => a + b) / steps.length;
  assert.ok(Math.abs(share - average) < 1e-9, `${share}, ${average}`);
  assert.ok(share > 0 && share < 1, `${share}`);
});
