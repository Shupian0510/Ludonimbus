// What a window makes of a command that failed (src/errors.ts): its words,
// and asking to close Steam only for the backend's STEAM_RUNNING code, never
// for those words in a message (a game or a folder can be called so):
// `npm test`.
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";
import { pathToFileURL } from "node:url";
import ts from "typescript";

const tmp = mkdtempSync(join(tmpdir(), "ludonimbus-errors-"));
after(() => rmSync(tmp, { recursive: true, force: true }));
const source = readFileSync(new URL("src/errors.ts", import.meta.url), "utf8");
const js = ts.transpileModule(source, { compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2020 } });
writeFileSync(join(tmp, "errors.mjs"), js.outputText);
const { closingSteamIfAsked, errorCode, errorText } = await import(pathToFileURL(join(tmp, "errors.mjs")));

/** As the desktop app sends them (CommandError). */
const running = { message: "STEAM_RUNNING", code: "STEAM_RUNNING" };
const runningInside = { message: "Not switched to sync: STEAM_RUNNING: Steam needs to be closed", code: "STEAM_RUNNING" };
const namedLikeACode = { message: "The settings of \"STEAM_RUNNING\" were changed meanwhile, so it wasn't switched to sync" };
const cloudOn = { message: "STEAM_CLOUD_ON: Steam Cloud is still on", code: "STEAM_CLOUD_ON" };

/** A change that fails with `errors` in turn, then works; with what it was asked each time. */
function change(...errors) {
  const asked = [];
  const f = async (closeSteam) => {
    asked.push(closeSteam);
    const e = errors.shift();
    if (e) throw e;
    return "done";
  };
  return { f, asked };
}

/** The user's answer to "close Steam?", and how often it was asked. */
function user(answer) {
  const u = { times: 0, ask: async () => (u.times++, answer) };
  return u;
}

test("an error in words, whoever made it", () => {
  assert.equal(errorText("plain words"), "plain words");
  assert.equal(errorText(new Error("thrown")), "thrown");
  assert.equal(errorText(runningInside), runningInside.message);
  assert.equal(errorText(namedLikeACode), namedLikeACode.message);
  assert.equal(errorText({ other: 1 }), '{"other":1}');
});

test("a code only where the backend sent one", () => {
  assert.equal(errorCode(running), "STEAM_RUNNING");
  assert.equal(errorCode(cloudOn), "STEAM_CLOUD_ON");
  assert.equal(errorCode(namedLikeACode), null);
  assert.equal(errorCode({ message: "STEAM_RUNNING" }), null);
  assert.equal(errorCode("STEAM_RUNNING"), null);
  assert.equal(errorCode(new Error("STEAM_RUNNING: …")), null);
  assert.equal(errorCode(null), null);
});

test("done at once: nothing asked", async () => {
  const c = change();
  const u = user(true);
  assert.equal(await closingSteamIfAsked(u.ask, c.f), "done");
  assert.deepEqual(c.asked, [false]);
  assert.equal(u.times, 0);
});

test("Steam runs: asked once, then done with Steam closed", async () => {
  for (const e of [running, runningInside]) {
    const c = change(e);
    const u = user(true);
    assert.equal(await closingSteamIfAsked(u.ask, c.f), "done");
    assert.deepEqual(c.asked, [false, true]);
    assert.equal(u.times, 1);
  }
});

test("Steam runs and the user says no: nothing more is done", async () => {
  const c = change(running);
  const u = user(false);
  assert.equal(await closingSteamIfAsked(u.ask, c.f), null);
  assert.deepEqual(c.asked, [false]);
});

test("a game called like the code isn't a reason to close Steam", async () => {
  for (const e of [namedLikeACode, cloudOn, "STEAM_RUNNING", new Error("STEAM_RUNNING")]) {
    const c = change(e);
    const u = user(true);
    await assert.rejects(closingSteamIfAsked(u.ask, c.f), (thrown) => thrown === e);
    assert.deepEqual(c.asked, [false]);
    assert.equal(u.times, 0);
  }
});

test("what fails with Steam closed is thrown, and not asked again", async () => {
  const c = change(running, cloudOn);
  const u = user(true);
  await assert.rejects(closingSteamIfAsked(u.ask, c.f), (thrown) => thrown === cloudOn);
  assert.deepEqual(c.asked, [false, true]);
  assert.equal(u.times, 1);
});
