// What 「不再管理」 says of Steam Cloud for a game Steam installed
// (src/steamCloudBack.ts): in the confirmation, by what the window was told
// then, and in the toast, by what Steam did. While it can't be told whether
// Steam Cloud is off for Ludonimbus's sake, the removal looks again and may
// still turn it on through the plugin: the confirmation can't say it won't.
// And the Steam control's choices on the game page and in the list of
// Steam's games: a game given back to Steam Cloud first gets 「备份」 and
// 「不备份」, whatever Steam's files show of Steam Cloud's use.
// `npm test`.
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";
import { pathToFileURL } from "node:url";
import ts from "typescript";

const tmp = mkdtempSync(join(tmpdir(), "ludonimbus-steam-cloud-back-"));
after(() => rmSync(tmp, { recursive: true, force: true }));

/** `src/<path>.ts` as `<name>.mjs` here, the modules it imports taken from here too. */
function put(path, name) {
  const source = readFileSync(new URL(`src/${path}.ts`, import.meta.url), "utf8");
  const js = ts.transpileModule(source, { compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2020 } });
  writeFileSync(join(tmp, `${name}.mjs`), js.outputText.replace(/from "\.\/([\w.-]+)"/g, 'from "./$1.mjs"'));
}
put("steamCloudBack", "steamCloudBack");
for (const name of ["zh-CN", "en", "gameBackup.zh-CN", "gameBackup.en", "plural"]) put(`i18n/${name}`, name);
// What the window asks the backend, and the language it shows.
writeFileSync(join(tmp, "api.mjs"), "export const api = { steamCloudStatus: async () => { if (globalThis.status instanceof Error) throw globalThis.status; return globalThis.status; } };\n");
writeFileSync(join(tmp, "i18n.mjs"), 'import * as zh from "./zh-CN.mjs";\nimport * as en from "./en.mjs";\nexport const msg = () => (globalThis.lang === "en" ? en : zh);\n');
const { removalCloudNote, removedToast, offersSteamCloud, givesBackFirst } = await import(pathToFileURL(join(tmp, "steamCloudBack.mjs")));
const zh = await import(pathToFileURL(join(tmp, "zh-CN.mjs")));
const en = await import(pathToFileURL(join(tmp, "en.mjs")));

const game = { key: "g", store: { appid: 1000 } };
/** Steam Cloud status as the backend says it (the parts the note reads). */
const status = (off, unsure, plugin) => ({ cloudOffForLudonimbus: off, cloudBackUnsure: unsure, plugin: plugin ? { cloud: true } : null });

/** The confirmation's note while the backend says `s`. */
async function note(s, of = game) {
  globalThis.status = s;
  return removalCloudNote(of);
}

for (const [lang, words, pickHere, yourself] of [["zh-CN", zh, "选本机的", "是你自己关的"], ["en", en, "pick this PC's", "turned it off yourself"]]) {
  test(`the confirmation says what the removal may do (${lang})`, async () => {
    globalThis.lang = lang === "en" ? "en" : "zh";
    const c = words.game.config;
    assert.equal(await note(status(false, false, true)), "");
    assert.equal(await note(new Error("can't be read")), "");
    assert.equal(await note(status(true, false, true), { key: "g" }), "", "not a game Steam installed");
    assert.equal(await note(status(true, false, true)), c.removeCloudOn);
    assert.equal(await note(status(true, false, false)), c.removeCloudOff);
    // Noted, though Steam may not have taken the turn (the plugin's answer
    // and the read after both lost): the user may have turned it off.
    assert.ok(c.removeCloudOff.includes(yourself) && c.removedCloudOff.includes(yourself), c.removeCloudOff);
    // Can't be told now; with the plugin it may be turned on as the game
    // leaves, which has Steam ask which saves to keep.
    assert.equal(await note(status(true, true, true)), c.removeCloudUnsureOn);
    assert.ok(c.removeCloudOn.includes(pickHere) && c.removeCloudUnsureOn.includes(pickHere), c.removeCloudUnsureOn);
    assert.equal(await note(status(true, true, false)), c.removeCloudUnsureOff);
    assert.notEqual(c.removeCloudUnsureOn, c.removeCloudUnsureOff);
  });

  test(`the toast says what Steam did (${lang})`, () => {
    globalThis.lang = lang === "en" ? "en" : "zh";
    const c = words.game.config;
    assert.deepEqual(removedToast("on"), { text: c.removedCloudOn, tone: "ok" });
    assert.deepEqual(removedToast("off"), { text: c.removedCloudOff, tone: "warn" });
    assert.deepEqual(removedToast("unsure"), { text: c.removedCloudUnsure, tone: "warn" });
    assert.deepEqual(removedToast("asItWas"), { text: c.removed, tone: "ok" });
  });
}

test("the Steam control offers giving back whenever the backend gives it back first", () => {
  const game = (cloudUsed, givesCloudBack, use = "sync") => ({ use, cloudUsed, givesCloudBack });
  // Taken over before Steam synced it here: Steam's files show no use of
  // Steam Cloud, and stopping is refused unless it is given back.
  assert.equal(offersSteamCloud(game(false, true)), true);
  assert.equal(givesBackFirst(game(false, true)), true);
  // A game Steam Cloud keeps, taken over: given back as it leaves 同步.
  assert.equal(offersSteamCloud(game(true, true)), true);
  assert.equal(givesBackFirst(game(true, true)), true);
  assert.equal(givesBackFirst(game(true, false, "unsynced")), true, "stopped halfway by an older version");
  // Without Steam Cloud, synced from the start: 不管 stops it as it is.
  assert.equal(offersSteamCloud(game(false, false)), false);
  assert.equal(givesBackFirst(game(false, false)), false);
  // Backup only: 不备份 is a plain step, unless a hand-over went halfway
  // (Steam Cloud off for Ludonimbus's sake): then it goes back on first.
  assert.equal(givesBackFirst(game(true, false, "backup")), false);
  assert.equal(givesBackFirst(game(false, true, "backup")), true);
  assert.equal(offersSteamCloud(game(false, true, "backup")), true);
});
