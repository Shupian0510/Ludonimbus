// What the main window uploads by itself (src/autoUpload.ts), tried with a
// library and a cloud made up here: `npm test`.
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";
import { pathToFileURL } from "node:url";
import ts from "typescript";

const tmp = mkdtempSync(join(tmpdir(), "ludonimbus-auto-upload-"));
after(() => rmSync(tmp, { recursive: true, force: true }));
const source = readFileSync(new URL("src/autoUpload.ts", import.meta.url), "utf8");
const js = ts.transpileModule(source, { compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2020 } });
writeFileSync(join(tmp, "autoUpload.mjs"), js.outputText);
const { toUpload, uploadEach } = await import(pathToFileURL(join(tmp, "autoUpload.mjs")));

/** The window with `names` in the library, the saves of each changed here. */
class Window {
  tried = {};
  cloud = "first";
  /** By game: what happens while it is being uploaded, and what comes of that if not the usual. */
  during = {};

  constructor(...names) {
    this.games = names.map((key) => ({ key, running: false, autoSync: true }));
    this.checks = {};
    for (const key of names) this.played(key, 1);
  }

  /** The library is read again after a change: every game is a new object. */
  set(key, change) {
    this.games = this.games.map((g) => (g.key === key ? { ...g, ...change } : { ...g }));
  }

  played(key, times) {
    this.checks = { ...this.checks, [key]: { status: "localChanged", localHash: `${key} ${times}` } };
  }

  /** It looks for what to upload, as after every change. Returns the games it asks to be uploaded. */
  async round() {
    const { cloud, checks } = this;
    const asked = [];
    await uploadEach(toUpload(this.games, checks, {}, this.tried), checks, this.tried, async ({ key }, i) => {
      assert.equal(i, asked.length);
      asked.push(key);
      const result = this.during[key]?.();
      if (result) return result;
      if (this.cloud !== cloud) return { kind: "stopped", why: "another cloud" };
      if (!this.games.find((g) => g.key === key)?.autoSync) return { kind: "leftAlone" };
      this.checks = { ...this.checks, [key]: { ...checks[key], status: "upToDate" } };
      return { kind: "done" };
    });
    this.during = {};
    return asked;
  }
}

test("each goes up once, and again when its saves change", async () => {
  const w = new Window("a", "b");
  assert.deepEqual(await w.round(), ["a", "b"]);
  assert.deepEqual(await w.round(), []);
  w.played("b", 2);
  assert.deepEqual(await w.round(), ["b"]);
});

test("turned off while another one goes up, it goes up once it is on again", async () => {
  const w = new Window("a", "b", "c");
  w.during.a = () => w.set("b", { autoSync: false });
  assert.deepEqual(await w.round(), ["a", "b", "c"]);
  assert.equal(w.checks.b.status, "localChanged", "left alone");
  assert.deepEqual(await w.round(), [], "not asked for while it is off");
  w.set("b", { autoSync: true });
  assert.deepEqual(await w.round(), ["b"]);
  assert.equal(w.checks.b.status, "upToDate");
  assert.deepEqual(await w.round(), []);
});

test("one whose settings kept changing while it was uploaded is tried again", async () => {
  const w = new Window("a", "b");
  w.during.a = () => ({ kind: "keptChanging" });
  assert.deepEqual(await w.round(), ["a", "b"]);
  assert.equal(w.checks.a.status, "localChanged");
  assert.deepEqual(await w.round(), ["a"]);
  assert.deepEqual(await w.round(), []);
});

test("one that can't go up isn't tried again before its saves change", async () => {
  const w = new Window("fails", "waits");
  w.during.fails = () => {
    throw new Error("the cloud refuses it");
  };
  // Done, and its saves stand as they did: it waits for the cloud to be back.
  w.during.waits = () => ({ kind: "done" });
  assert.deepEqual(await w.round(), ["fails", "waits"]);
  assert.deepEqual(await w.round(), []);
  w.played("fails", 2);
  w.played("waits", 2);
  assert.deepEqual(await w.round(), ["fails", "waits"]);
});

test("with another cloud connected meanwhile it ends, and starts again there", async () => {
  const w = new Window("a", "b", "c");
  w.during.b = () => {
    w.cloud = "second";
  };
  assert.deepEqual(await w.round(), ["a", "b"]);
  assert.deepEqual(await w.round(), ["b", "c"]);
});

test("games that run, are off, are being looked at or have nothing new are left out", () => {
  const w = new Window("plain", "runs", "off", "looked-at", "same", "unknown", "new");
  w.set("runs", { running: true });
  w.set("off", { autoSync: false });
  w.checks = { ...w.checks, same: { status: "upToDate", localHash: "x" }, unknown: undefined, new: { status: "notUploaded" } };
  assert.deepEqual(
    toUpload(w.games, w.checks, { "looked-at": true }, {}).map((g) => g.key),
    ["plain", "new"],
  );
});
