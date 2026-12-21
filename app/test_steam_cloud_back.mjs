// What the window does with a game Steam installed, by what the backend says
// of it (src/steamCloudBack.ts): what each choice of the Steam control does,
// what the game's page says when nobody syncs the game, the take-over
// dialog's steps, and what 「不再管理」 says of Steam Cloud. Every way such a
// game can stand is a row of crates/core/tests/fixtures/steam_choices.json,
// which says what is what; the core's test brings a game to each of them,
// checks that the backend says just that, and carries out the choices.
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
const { givenBack, removalCloudNote, removalNote, removedToast, steamNotice, steamPlan, takeOverSteps } = await import(pathToFileURL(join(tmp, "steamCloudBack.mjs")));
const zh = await import(pathToFileURL(join(tmp, "zh-CN.mjs")));
const en = await import(pathToFileURL(join(tmp, "en.mjs")));

const game = { key: "g", store: { appid: 1000 } };
/** Steam Cloud status as the backend says it (the parts the note reads). */
const status = (off, unsure, plugin, cloud = "off") => ({ shown: { now: "sync", cloudChoices: true, cloud }, cloudOffForLudonimbus: off, cloudBackUnsure: unsure, plugin: plugin ? { cloud: true } : null });

/** The confirmation's note while the backend says `s`. */
async function note(s, of = game) {
  globalThis.status = s;
  return removalCloudNote(of);
}

for (const [lang, words, pickHere, yourself, again, nobody] of [
  ["zh-CN", zh, "选本机的", "是你自己关的", "会再查一次", "没有谁同步它"],
  ["en", en, "pick this PC's", "turned it off yourself", "looks again", "nothing will sync its saves"],
]) {
  test(`the confirmation says what the removal may do (${lang})`, async () => {
    globalThis.lang = lang === "en" ? "en" : "zh";
    const c = words.game.config;
    assert.equal(await note(status(false, false, true, "on")), "");
    assert.equal(await note(status(false, false, true, "none")), "");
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
    assert.ok(c.removeCloudUnsureOn.includes(again), c.removeCloudUnsureOn);
    assert.equal(await note(status(true, true, false)), c.removeCloudUnsureOff);
    assert.notEqual(c.removeCloudUnsureOn, c.removeCloudUnsureOff);
    // Off, and not for Ludonimbus's sake: it stays off, also with a plugin,
    // and nobody is left to sync the game.
    for (const plugin of [true, false]) assert.equal(await note(status(false, false, plugin)), c.removeCloudStaysOff);
    assert.ok(c.removeCloudStaysOff.includes(nobody) && c.removeCloudOff.includes(nobody), c.removeCloudStaysOff);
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

const table = JSON.parse(readFileSync(new URL("../crates/core/tests/fixtures/steam_choices.json", import.meta.url), "utf8"));

/** The value of the table for this kind of game, with a plugin or without: where that matters, it is an object with one for each. */
function picked(v, game, plugin) {
  if (v === null || typeof v !== "object") return v;
  const by = [game, plugin ? "withPlugin" : "noPlugin"].find((k) => k in v);
  return by ? picked(v[by], game, plugin) : Object.fromEntries(Object.entries(v).map(([k, x]) => [k, picked(x, game, plugin)]));
}

/** The table's rows, one for each kind of game with a plugin and without: `s` is the status the backend says. */
const rows = table.rows.flatMap(({ games, ...row }) =>
  games.flatMap((game) =>
    [true, false]
      .filter((plugin) => !row.only || (row.only === "withPlugin") === plugin)
      .map((plugin) => {
        const r = picked(row, game, plugin);
        return { ...r, name: `${r.at} (${game}, ${plugin ? "with a plugin" : "no plugin"})`, s: { ...picked(table.defaults, game, plugin), ...r.status, plugin: plugin ? { cloud: true } : null } };
      }),
  ),
);
/** The ones that are in the library. */
const added = rows.filter((r) => !r.adds);
/** The row `at` for the kind of game that the row called `name` is about, and with a plugin or without as there. */
const led = (at, name) => added.find((r) => r.at === at && r.name.endsWith(name.slice(name.indexOf(" ("))));
/** What the control offers (`SteamUseControl`). */
const offered = ({ shown }) => (shown.cloudChoices ? ["none", "backup", "sync"] : ["none", "sync"]);

test("each choice does what the table says, and there is one for all that is offered", () => {
  assert.ok(added.length > 50, `${added.length} rows`);
  for (const { name, s, choices } of added) {
    assert.deepEqual(Object.keys(choices).sort(), offered(s).filter((c) => c !== s.shown.now).sort(), name);
    for (const [to, does] of Object.entries(choices)) assert.deepEqual(steamPlan(s, to), { first: does.first, autoSync: to !== "none" }, `${name}: ${to}`);
  }
});

test("a game is added as what the control offers before", () => {
  for (const { name, s, adds } of rows.filter((r) => r.adds)) {
    assert.equal(led(adds, name).s.shown.now, s.shown.cloudChoices ? "backup" : "sync", name);
  }
});

test("the page says so when nobody syncs the game, and only then", () => {
  for (const { name, s, syncs, notice, background } of added) {
    assert.equal(steamNotice(s), notice, name);
    const { now, cloudChoices } = s.shown;
    assert.ok(now === "unsynced" || offered(s).includes(now), `${name}: lit is ${now}`);
    if (syncs === "ludonimbus") assert.deepEqual([now, notice], ["sync", null], name);
    else if (syncs === "uploadsOnly") assert.deepEqual([now, notice], ["sync", "unsure"], name);
    // Still 同步 only until the next look at Steam Cloud, and it says so.
    else if (syncs === "steam") assert.deepEqual([notice, background === "backup"], now === "sync" ? ["onAgain", true] : [null, false], name);
    // Left alone (不管) is what the user chose, and what it says.
    else assert.ok(now !== "sync" && (notice !== null || (now === "none" && !cloudChoices)), `${name}: nobody syncs it`);
  }
});

test("what Steam's files can't tell is said as that, whoever turned Steam Cloud off", () => {
  const { s: own } = added.find((r) => r.name === "own (notSyncedHere, no plugin)");
  assert.equal(steamNotice(own), null);
  // Off by the user's own hand, and the switch can't be read just now: it reads on, and is still marked as off.
  assert.equal(steamNotice({ ...own, cloudUsed: true, cloudEnabled: true }), "unsure");
  // Nor is a game waited for of which nothing shows that Steam Cloud keeps it.
  const { s: without } = added.find((r) => r.at === "assumedSync");
  assert.equal(steamNotice({ ...without, shown: { ...without.shown, cloud: "off" } }), null);
  // The account's switch reads off: whatever the game's own is, Steam Cloud is.
  for (const [at, notice] of [["syncStale", null], ["halfwayStale", "halfway"]]) {
    assert.equal(steamNotice({ ...added.find((r) => r.at === at).s, globalEnabled: false }), notice, at);
  }
});

for (const [lang, steamSyncs, turnItOn, backedUp, notBackedUp] of [
  ["zh", /Steam 云接着同步它/, /请在 Steam 里重新打开它的云存档/, /改回备份|改为备份/, /不备份|不再备份/],
  ["en", /Steam Cloud syncs it/, /Turn Steam Cloud back on for it in Steam/, /^(Backed up again|".*" is backed up)/, /isn't backed up any more|Not backed up any more/],
]) {
  test(`giving a game back says who syncs it then, and what was chosen (${lang})`, () => {
    globalThis.lang = lang;
    let seen = 0;
    for (const { name, choices } of added) {
      for (const [to, does] of Object.entries(choices)) {
        if (does.first !== "giveBack") continue;
        seen++;
        const then = led(does.to, name);
        const { text, turnOn } = givenBack(to, then.s.shown.cloud, "X");
        assert.equal(steamSyncs.test(text), then.syncs === "steam", `${name}: ${to}: ${text}`);
        assert.equal(turnItOn.test(text), then.s.shown.cloud === "off", `${name}: ${to}: ${text}`);
        assert.equal(turnOn, then.s.shown.cloud === "off", `${name}: ${to}`);
        assert.deepEqual([backedUp.test(text), notBackedUp.test(text)], [to === "backup", to === "none"], `${name}: ${to}: ${text}`);
      }
    }
    assert.ok(seen > 40, `${seen} choices`);
  });
}

test("the take-over dialog shows the steps the backend asks for", () => {
  for (const { name, s, choices, takingOver } of added) {
    assert.equal(!!takingOver, choices.sync?.first === "takeOver", name);
    if (takingOver) assert.deepEqual(takeOverSteps(s), takingOver, name);
  }
  assert.deepEqual(takeOverSteps(null), { ask: false, synced: false, off: false }, "not read yet: nothing is done");
});

test("the confirmation says what becomes of Steam Cloud", () => {
  for (const { name, s, removal, syncs } of added) {
    assert.equal(removalNote(s), removal.says, name);
    // It is turned on again, or stays off with nobody syncing the game: said either way.
    if (removal.back !== "asItWas") assert.ok(removal.says, name);
    if (syncs !== "steam" && s.shown.cloud === "off") assert.ok(removal.says, name);
  }
});
