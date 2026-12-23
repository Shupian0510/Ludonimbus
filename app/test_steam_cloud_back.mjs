// What the window does with a game Steam installed and what it says of it,
// by what the backend concluded (src/steamCloudBack.ts, src/syncRule.ts): the
// control's choices, what the game's page and its card say of who syncs it
// and of how another device's newer save gets here, the toast after a choice,
// the take-over dialog's steps, and what 「不再管理」 says of Steam Cloud. Every
// way such a game can stand is a row of
// crates/core/tests/fixtures/steam_choices.json; the core's test brings a
// game to each of them, checks that the backend says just that, starts the
// game, and carries out the choices. Here the words are held against who
// really syncs the game (`syncs` of the row) and what becomes of the save
// (`comes`), in both languages. Everything else the backend can say is gone
// through as well: nothing goes unsaid. So is what the panels in Steam say of
// such a game by what the local API tells them (`panels` of the table), and
// when they offer a sync (plugin-decky/src/status.ts and
// plugin-millennium/frontend/status.ts).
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

/** `<path>.ts` as `<name>.mjs` here, the modules it imports taken from here too. */
function put(path, name) {
  const source = readFileSync(new URL(`${path}.ts`, import.meta.url), "utf8");
  const js = ts.transpileModule(source, { compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2020 } });
  writeFileSync(join(tmp, `${name}.mjs`), js.outputText.replace(/from "\.\/([\w.-]+)"/g, 'from "./$1.mjs"'));
}
for (const name of ["steamCloudBack", "syncRule", "format"]) put(`src/${name}`, name);
for (const name of ["zh-CN", "en", "gameBackup.zh-CN", "gameBackup.en", "plural"]) put(`src/i18n/${name}`, name);
put("../plugin-millennium/frontend/status", "playBar");
put("../plugin-decky/src/status", "decky");
// What the window asks the backend, and the language it shows.
writeFileSync(join(tmp, "api.mjs"), "export const api = { steamCloudStatus: async () => { if (globalThis.status instanceof Error) throw globalThis.status; return globalThis.status; } };\n");
writeFileSync(join(tmp, "i18n.mjs"), 'import * as zh from "./zh-CN.mjs";\nimport * as en from "./en.mjs";\nexport const msg = () => (globalThis.lang === "en" ? en : zh);\n');
const { removalCloudNote, removalNote, removedToast, steamChosen, steamNotice, steamPlan, steamRule, steamUseChoices, steamUseName, takeOverSteps } = await import(pathToFileURL(join(tmp, "steamCloudBack.mjs")));
const { comesOf, gameStatus, steamMayAsk, syncRuleOf, takesOnline } = await import(pathToFileURL(join(tmp, "syncRule.mjs")));
// It asks for Steam's language as it loads; Node has none before version 21.
globalThis.navigator ??= { language: "en" };
const { describe: playBarItem, leavesNewer } = await import(pathToFileURL(join(tmp, "playBar.mjs")));
const { leftText, leftTo, rowText, stateText } = await import(pathToFileURL(join(tmp, "decky.mjs")));
const zh = await import(pathToFileURL(join(tmp, "zh-CN.mjs")));
const en = await import(pathToFileURL(join(tmp, "en.mjs")));

/** The Decky panel's texts in both languages. The file that has them can't be loaded without Steam. */
const deckyTexts = await (async () => {
  const path = "../plugin-decky/src/index.tsx";
  const file = ts.createSourceFile(path, readFileSync(new URL(path, import.meta.url), "utf8"), ts.ScriptTarget.ES2020, true, ts.ScriptKind.TSX);
  const texts = file.statements.filter(ts.isVariableStatement).flatMap((s) => [...s.declarationList.declarations]).find((d) => d.name.getText() === "TEXT");
  const js = ts.transpileModule(`export const TEXT = ${texts.initializer.getText()};`, { compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2020 } });
  writeFileSync(join(tmp, "deckyTexts.mjs"), js.outputText);
  return (await import(pathToFileURL(join(tmp, "deckyTexts.mjs")))).TEXT;
})();

/** Every value of one of the backend's enums (its generated type). */
function values(type) {
  const source = readFileSync(new URL(`src/bindings/${type}.ts`, import.meta.url), "utf8").replace(/\/\*[\s\S]*?\*\/|\/\/.*/g, "");
  const all = [...source.matchAll(/"(\w+)"/g)].map((m) => m[1]);
  assert.ok(all.length > 1, type);
  return all;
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
        const s = { ...table.defaults, ...r.status, shown: { ...table.defaults.shown, ...r.status.shown }, plugin: plugin ? { cloud: true } : null };
        return { ...r, s, plugin, of: `${game}, ${plugin ? "with a plugin" : "no plugin"}`, name: `${r.at} (${game}, ${plugin ? "with a plugin" : "no plugin"})` };
      }),
  ),
);
/** The ones that are in the library. */
const added = rows.filter((r) => !r.adds);
/** The row `at` for the kind of game `from` is about, and with a plugin or without as there. */
function led(at, from) {
  const row = added.find((r) => r.at === at && r.of === from.of);
  assert.ok(row, `${from.name}: ${at}`);
  return row;
}

/** How Steam may start a game that stands as `s` says (`comes` of the table): one that isn't Ludonimbus's to sync does nothing by its launch options. */
const starts = (s) => (s.mode === "managed" ? ["wrapped", "past", "unwrapped"] : ["wrapped"]);
/** How another device's newer save gets here then. */
function comes(s, start) {
  const by = table.comes[s.shown.syncs] ?? table.comes.others;
  return typeof by === "string" ? by : by[start];
}
/** The game as the backend tells the window of it (`GameView`). */
const view = (s, start = "wrapped") => ({
  autoSync: s.mode === "backup" || s.mode === "managed",
  comes: comes(s, start),
  store: { shown: s.shown, wrapper: start !== "unwrapped" },
  steam: null,
  auto: { on: false },
  hasGameProcess: true,
  xboxContainers: false,
});
/** The game as the local API tells the panels in Steam of it (API 13), in the list and in its status. */
function toldPanels(s, more = {}) {
  const by = table.panels[s.mode];
  const store = typeof by === "string" ? by : (by[s.shown.syncs] ?? by.others);
  const syncNote = ["ludonimbus", "steamCloud"].includes(s.shown.syncs) ? null : "who syncs it";
  const { autoSync } = view(s);
  return { managed: true, key: "x", name: "X", apiVersion: 13, store, autoSync, health: "ok", phase: "idle", status: "synced", pending: 0, conflict: false, lastError: syncNote, syncNote, ...more };
}
/** What is said of how it syncs, on its page and in the library's list. */
const ruleOf = (s, start) => syncRuleOf(view(s, start), null);

/** Each language: its texts, and how it says who syncs a game. */
const languages = [
  {
    lang: "zh",
    t: zh,
    nobody: /没有谁(在)?同步/,
    onlyUploads: /只上传/,
    steamDoes: /由 Steam 云同步|Steam 云接着同步它/,
    /** How another device's newer save gets here, by the answer it is said for: in the rule's text, and in its hint. */
    gets: {
      atLaunch: [/从 Steam 启动时同步/, /启动包装器先下载/],
      inBackground: [/不玩时同步/, /在后台下载/],
      bySteam: [/由 Steam 云同步/, /由它在设备之间同步/],
      byHand: [/由你点同步/, /按「同步」才换过来/],
    },
    turnItOn: /请在 Steam 里重新打开它的云存档|请在 Steam 的设置 → 云里打开|请到 Steam 里看一下，关着就没有谁同步它，要重新打开/,
    pickHere: /选本机的/,
    yourself: /是(如果)?你自己关的/,
    offForIt: /它的 Steam 云存档关着/,
    offForAll: /Steam 云对所有游戏都关着/,
    hasNone: /它没有 Steam 云/,
    backsUp: /Ludonimbus 只备份它/,
    keepsHistory: /Ludonimbus 存历史/,
    itsProperties: /属性 → 通用/,
    steamsSettings: /Steam 的设置 → 云/,
    choose: /选(?:一次|：)?「([^」]+)」/g,
  },
  {
    lang: "en",
    t: en,
    nobody: /[Nn]othing (will |may )?syncs? /,
    onlyUploads: /only upload/i,
    steamDoes: /Steam Cloud syncs it/,
    gets: {
      atLaunch: [/at Steam launch/, /the launch wrapper first downloads/],
      inBackground: [/while not playing/, /downloads newer saves of this version in the background/],
      bySteam: [/Steam Cloud syncs it/, /syncs its saves between devices/],
      byHand: [/you sync updates from other devices/, /nothing changes here until you click "Sync"/],
    },
    turnItOn: /Turn Steam Cloud back on for it in Steam|turn it on in Steam's settings → Cloud|look in Steam and turn it on if it is off/,
    pickHere: /pick this PC's/,
    yourself: /turned it off yourself/,
    offForIt: /Steam Cloud is off for it/,
    offForAll: /Steam Cloud is off for all games/,
    hasNone: /it has no Steam Cloud/,
    backsUp: /Ludonimbus only backs it up/,
    keepsHistory: /Ludonimbus keeps the history/,
    itsProperties: /Properties → General/,
    steamsSettings: /Steam's settings → Cloud/,
    choose: /[Cc]hoose (Sync|Back up|Don't back up)/g,
  },
];
/** Everything the backend can say of how a game stands (`shown`), also what no row of the table has. (`mayAsk` has words of its own: `steamMayAsk`.) */
const everyShown = (() => {
  const [allSyncs, uses, clouds] = ["SteamGameSyncs", "SteamCloudUse", "SteamCloudNow"].map(values);
  const unsures = [null, ...values("SteamCloudUnsure")];
  const both = [true, false];
  return allSyncs.flatMap((syncs) =>
    uses.flatMap((now) => clouds.flatMap((cloud) => both.flatMap((allOff) => unsures.flatMap((unsure) => both.map((cloudChoices) => ({ syncs, now, cloud, allOff, unsure, cloudChoices })))))),
  );
})();
/** `f` in each language. */
function each(f) {
  for (const words of languages) {
    globalThis.lang = words.lang;
    f(words);
  }
}

test("the control has a choice for each the table leads on from, and the lit one", () => {
  assert.ok(added.length > 80, `${added.length} rows`);
  each(({ lang, t }) => {
    const u = t.steamUse;
    // A game that is Steam Cloud's keeps 「备份」, whatever its switch says: without it there was no way back (#346).
    assert.deepEqual(steamUseChoices({ cloudChoices: true }).map((c) => c.name), [u.none, u.backup, u.sync]);
    assert.deepEqual(steamUseChoices({ cloudChoices: false }).map((c) => c.name), [u.leave, u.sync]);
    for (const { name, s, choices } of added) {
      const { now } = s.shown;
      const offered = steamUseChoices(s.shown).map((c) => c.to);
      assert.deepEqual(offered.filter((c) => c !== now).sort(), Object.keys(choices).sort(), `${name} (${lang})`);
      assert.ok(now === "unsynced" || offered.includes(now), `${name}: lit is ${now}`);
      assert.equal(steamUseName(s.shown), now === "unsynced" ? u.unsynced : steamUseChoices(s.shown).find((c) => c.to === now).name, name);
    }
    assert.ok(added.filter((r) => r.s.mode === "backup").every((r) => steamUseChoices(r.s.shown).length === 3));
  });
});

test("a choice does first what the backend says it takes", () => {
  const seen = new Set();
  for (const { name, s, choices } of added) {
    for (const to of Object.keys(choices)) {
      assert.deepEqual(steamPlan(s, to), { first: s.first[to], autoSync: to !== "none" }, `${name}: ${to}`);
      seen.add(`${to}: ${s.first[to]}`);
    }
  }
  assert.deepEqual([...seen].sort(), ["backup: giveBack", "backup: null", "none: giveBack", "none: null", "sync: null", "sync: takeOver"]);
});

test("the page says who syncs the game, as it really is", () => {
  each(({ lang, t, nobody, onlyUploads, steamDoes }) => {
    const { unsureWhy, unsureHow } = t.steamUse;
    for (const row of added) {
      const { s, syncs, background, plugin } = row;
      const name = `${row.name} (${lang})`;
      const notice = steamNotice(s.shown, plugin);
      const rule = steamRule(s.shown);
      assert.equal(!notice, !rule, name);
      // Its head names Steam Cloud where that syncs it and Ludonimbus isn't to, and only there.
      const head = ruleOf(s);
      assert.equal(steamDoes.test(head.text), syncs === "steam" && s.shown.now !== "sync", `${name}: ${head.text}`);
      assert.equal(head.nobody, syncs === "nobody", `${name}: ${head.text}`);
      // Why it can't be told, and what makes it known: said wherever it can't, and only there.
      for (const why of Object.keys(unsureWhy)) {
        assert.equal(!!notice?.text.includes(unsureWhy[why]), s.shown.unsure === why, `${name}: ${why}`);
        assert.equal(!!notice?.hint.includes(unsureHow[why]), s.shown.unsure === why, `${name}: ${why}`);
      }
      if (syncs === "ludonimbus") {
        assert.deepEqual([notice, s.shown.now], [null, "sync"], name);
      } else if (syncs === "steam" && s.shown.now !== "sync") {
        assert.equal(notice, null, name);
      } else if (syncs === "steam") {
        // Still 「同步」 until the next look at Steam Cloud: it says that, and what comes then.
        assert.equal(background, "backup", name);
        assert.match(notice.text, steamDoes, name);
      } else if (syncs === "uploadsOnly") {
        assert.match(notice.text, onlyUploads, name);
        assert.match(rule.text, onlyUploads, name);
        assert.deepEqual([notice.tone, rule.nobody], ["warn", false], name);
      } else {
        // Nobody does. Also when the user chose just that (不管), and when it can't be told.
        assert.equal(syncs, "nobody", name);
        assert.match(notice.text, nobody, name);
        assert.doesNotMatch(notice.text, steamDoes, name);
        assert.ok(rule.nobody, name);
        assert.equal(rule.text.startsWith(s.shown.unsure ? t.steamUse.rule.unsure : t.steamUse.rule.nobody), true, name);
      }
    }
  });
});

test("how another device's newer save gets here is said as it does", () => {
  each(({ lang, t, gets }) => {
    const seen = new Set();
    for (const { name: row, s } of added) {
      for (const start of starts(s)) {
        const name = `${row}, ${start} (${lang})`;
        const game = view(s, start);
        const rule = syncRuleOf(game, null);
        const said = Object.keys(gets).filter((how) => gets[how].some((words) => words.test(rule.text) || (!steamRule(s.shown) && words.test(rule.hint))));
        // Of one that isn't synced as its choice says, only that is said: nothing comes by itself.
        const isnt = !!steamRule(s.shown);
        assert.deepEqual(said, isnt ? [] : [game.comes], `${name}: ${rule.text} ${rule.hint}`);
        if (isnt) assert.ok(game.comes === "byHand" || s.shown.syncs === "steamCloudAgain", name);
        // The library's list says it shorter.
        const r = t.syncRule.short;
        const short = s.shown.now === "none" ? r.none : { atLaunch: r.steamLaunch, inBackground: r.background, bySteam: r.steamCloud, byHand: r.onExit }[game.comes];
        assert.equal(rule.short, isnt ? steamRule(s.shown).short : short, name);
        // Started past the wrapper though it is meant to go through it: where that is put right.
        if (rule.rule === "onExit") assert.equal(rule.hint, t.steamUse.sentences(t.syncRule.hint.onExit, t.syncRule.onExitMore.inSteam), name);
        seen.add(rule.rule);
        // Its card, by what a check found in the cloud.
        for (const { is, platform, tooNew, then } of table.versions) {
          assert.equal(comesOf(game, { head: { platform }, tooNew }), then?.[game.comes] ?? game.comes, `${name}, ${is}`);
        }
        assert.equal(comesOf(game), game.comes, name);
        // In step with the cloud, one that is only backed up isn't said to be synced. Of one that nothing is kept of, only that is said, whatever a check found.
        const { status } = t.format;
        const stands = { synced: s.shown.now === "backup" ? t.format.backedUp : status.synced, cloudNewer: status.cloudNewer, conflict: status.conflict };
        for (const [found, label] of Object.entries(stands)) assert.equal(gameStatus(game, { status: found, localFiles: 1 }).label, game.autoSync ? label : t.library.idle, `${name}: ${found}`);
        assert.equal(gameStatus(game, null).label, game.autoSync ? t.library.notChecked : t.library.idle, name);
        assert.equal(steamMayAsk(game), s.shown.mayAsk, name);
        // Its mark for online auto-sync: that stays on for one that only uploads now.
        assert.deepEqual([true, false].map((on) => takesOnline({ ...game, auto: { on } })), [game.comes === "atLaunch" || game.comes === "inBackground", false], name);
        // Paused, nothing goes on; one that nothing is kept of doesn't pause.
        const paused = { ...game, comes: ["atLaunch", "inBackground"].includes(game.comes) ? "paused" : game.comes };
        for (const since of [{ since: null }, null]) {
          const now = since || paused.comes === "paused";
          assert.equal(syncRuleOf(paused, since).rule, game.autoSync && now ? "paused" : rule.rule, name);
        }
        assert.equal(takesOnline({ ...paused, auto: { on: true } }), false, name);
      }
    }
    assert.deepEqual([...seen].sort(), ["background", "none", "onExit", "steamCloud", "steamLaunch", "unsynced"]);
    // Each of them has its words on the card, but the one that waits for the user.
    assert.deepEqual(Object.keys(t.hub.comes).sort(), values("Comes").filter((how) => how !== "byHand").sort());
  });
});

test("the play bar in Steam offers a sync only where that takes what is newer", () => {
  // What such a sync does with each of them: `a_sync_asked_for_takes_what_is_newer` (crates/core/tests/steam_choices/said.rs).
  let seen = 0;
  for (const { name, s, syncs } of added.filter((r) => ["backup", "managed"].includes(r.s.mode))) {
    const game = toldPanels(s);
    for (const status of ["cloudNewer", "canRestore", "savesMissing"]) {
      const takes = syncs === "ludonimbus";
      const item = playBarItem({ ...game, status }, "10");
      assert.deepEqual([item.canSync, leavesNewer({ ...game, status })], [takes, !takes], `${name}: ${status}`);
      // A click shows the versions, and there it is taken.
      assert.equal(item.action, "versions", `${name}: ${status}`);
      // An app from before the note didn't hold it back either.
      assert.equal(playBarItem({ ...game, status, syncNote: undefined }, "10").canSync, s.mode === "managed", `${name}: ${status}`);
      seen += takes ? 0 : 1;
    }
    // What is newer here goes up.
    const here = { ...game, status: "localChanged" };
    assert.deepEqual([playBarItem(here, "10").canSync, leavesNewer(here)], [s.mode === "managed", false], name);
  }
  assert.ok(seen > 60, `${seen} held back`);
});

test("the panels in Steam say who syncs a game, and nothing else of one that isn't Ludonimbus's", () => {
  const unsynced = /没在同步|没有谁|not synced|not syncing|nothing syncs/i;
  const seen = new Set();
  for (const lang of ["zh-CN", "en"]) {
    const t = deckyTexts[lang];
    for (const { name: row, s, syncs } of added) {
      for (const phase of ["idle", "playing"]) {
        for (const status of [null, "synced", "cloudNewer", "localChanged", "savesMissing", "conflict", "offline", "empty"]) {
          const name = `${row}, ${phase}, ${status} (${lang})`;
          const game = toldPanels(s, { phase, status, lang });
          const note = game.syncNote;
          // Steam Deck: under its name in the list, and on its page.
          const left = leftText(t, game);
          const texts = { list: rowText(t, game), page: left ?? [stateText(t, game), note].filter(Boolean).join(" · ") };
          for (const [where, text] of Object.entries(texts)) {
            assert.equal(text.split("who syncs it").length - 1, note ? 1 : 0, `${name}, ${where}: ${text}`);
            assert.doesNotMatch(text, unsynced, `${name}, ${where}`);
          }
          // Nothing is synced or chosen from there where Ludonimbus does nothing with the game: then it says who does, or the note that nobody does.
          const nothing = s.mode === "steam" || s.mode === "unsynced";
          assert.equal(leftTo(game), nothing ? (note ? "note" : "steam") : null, name);
          if (nothing) assert.deepEqual([left, texts.list], note ? [note, note] : [t.steamKeeps, t.steamCloud], name);
          if (nothing && !note) assert.equal(syncs, "steam", name);
          // The desktop's: nothing beside Steam's own "Cloud status" where that says it all.
          const item = playBarItem(game, "10");
          assert.equal(item === null, nothing && !note, name);
          if (item) {
            assert.equal(item.tip.split("who syncs it").length - 1, note ? 1 : 0, `${name}: ${item.tip}`);
            assert.ok(!note || item.tone !== "ok", name);
            if (nothing) assert.deepEqual([item.canSync, item.action], [false, "open"], name);
            if (nothing && phase === "idle") assert.match(item.text, unsynced, name);
            else assert.doesNotMatch(item.text, unsynced, name);
          }
          // Why the last sync failed is said as well.
          assert.equal(rowText(t, { ...game, lastError: "it failed" }).includes("it failed"), status !== "conflict", name);
          seen.add(`${s.mode}, ${s.shown.syncs}`);
        }
      }
      // An app before the note said nothing of a game Ludonimbus doesn't sync now, and still synced it when it was told to.
      if (s.mode === "unsynced") assert.equal(leftTo({ ...toldPanels(s), store: "managed", syncNote: undefined, lastError: null }), null, row);
    }
  }
  assert.ok(seen.size > 12, [...seen].join("; "));
  // While something works on the game that may be changing, and nothing is said of it.
  for (const phase of ["syncing", "preLaunch", "uploading"]) assert.equal(leftTo({ store: "managed", autoSync: false, syncNote: null, phase }), null);
});

test("so it is of a game that Steam didn't install", () => {
  each(({ lang, t }) => {
    const { text, hint, onExitMore: more } = t.syncRule;
    const inSteam = { shortcutAppid: 1 };
    for (const [is, game, rule, then] of [
      ["its shortcut goes through the wrapper", { comes: "atLaunch", steam: inSteam }, "steamLaunch"],
      ["and online auto-sync is on", { comes: "atLaunch", steam: inSteam, auto: { on: true } }, "online"],
      ["online auto-sync alone", { comes: "inBackground", auto: { on: true } }, "online"],
      ["neither", { comes: "byHand" }, "onExit", more.notInSteam],
      ["its shortcut was changed since", { comes: "byHand", steam: inSteam }, "onExit", more.inSteam],
      ["the Xbox app's", { comes: "byHand", steam: inSteam, xboxContainers: true }, "onExit", more.xbox],
      ["its program isn't known", { comes: "byHand", hasGameProcess: false }, "byHand"],
      ["started through the program every Xbox app game shares", { comes: "byHand", hasGameProcess: false, exe: "C:\\X\\gamelaunchhelper.exe" }, "byHand"],
      ["its auto-sync is off", { comes: "byHand", steam: inSteam, autoSync: false }, "off"],
    ]) {
      const full = { autoSync: true, auto: { on: false }, hasGameProcess: true, steam: null, xboxContainers: false, ...game };
      const said = syncRuleOf(full, null);
      assert.equal(takesOnline(full), rule === "online", `${is} (${lang})`);
      assert.deepEqual([said.rule, said.text, said.nobody], [rule, text[rule], false], `${is} (${lang})`);
      assert.equal(said.hint, then ? t.steamUse.sentences(hint[rule], then) : hint[rule], `${is} (${lang})`);
    }
    assert.equal(steamMayAsk({}), false);
    assert.equal(gameStatus({}, { status: "synced", localFiles: 1 }).label, t.format.status.synced);
  });
});

test("why nobody syncs it, what Ludonimbus does, and where Steam Cloud is turned on are said as they are", () => {
  // How Steam Cloud stands where it is known that nobody syncs it.
  const known = { halfway: ["off"], stopped: ["off", "none"], off: ["off"], noCloud: ["none"] };
  each(({ lang, offForIt, offForAll, hasNone, backsUp, keepsHistory, itsProperties, steamsSettings }) => {
    let seen = 0;
    for (const shown of everyShown) {
      const { syncs, now, cloud, allOff, unsure } = shown;
      if (unsure || !known[syncs]?.includes(cloud)) continue;
      seen++;
      const what = `${JSON.stringify(shown)} (${lang})`;
      const off = cloud === "off";
      for (const plugin of [true, false]) {
        const { text, hint, action } = steamNotice(shown, plugin);
        assert.deepEqual([hasNone, offForAll, offForIt].map((why) => why.test(text)), [!off, off && allOff, off && !allOff], `${what}: ${text}`);
        // A hand-over that stopped halfway says that instead.
        if (syncs !== "halfway") assert.equal(backsUp.test(text), now === "backup", `${what}: ${text}`);
        // Its own switch, unless a button turns it on, and the one for all games when that is off.
        if (off && syncs !== "stopped") assert.equal(itsProperties.test(hint), action !== "reopen", `${what}: ${hint}`);
        assert.equal(steamsSettings.test(hint), off && allOff, `${what}: ${hint}`);
      }
      assert.equal(keepsHistory.test(steamRule(shown).text), now === "backup", what);
      for (const to of off ? ["none", "backup"] : []) assert.equal(steamsSettings.test(steamChosen(to, shown, "X", true).text), allOff, `${what}: ${to}`);
    }
    assert.equal(seen, 5 * values("SteamCloudUse").length * 4, lang);
  });
});

test("what the page asks for is there to be done", () => {
  each(({ lang, t, choose }) => {
    let asked = 0;
    for (const row of added) {
      const { s, plugin } = row;
      const name = `${row.name} (${lang})`;
      const notice = steamNotice(s.shown, plugin);
      if (!notice) continue;
      assert.ok(notice.hint, name);
      // A choice it names is one of the control's, and not the one that is lit. (While 「同步」 is, and Steam Cloud on, it is what to choose again later.)
      const names = steamUseChoices(s.shown).filter((c) => c.to !== s.shown.now || s.shown.syncs === "steamCloudAgain");
      for (const [, choice] of notice.hint.matchAll(choose)) {
        asked++;
        assert.ok(names.some((c) => c.name === choice), `${name}: ${choice}`);
        // Said at the top of the page and in the library's list too, where the page's own 「同步」 button is nearer: the card is named, not pointed at.
        assert.ok(notice.hint.includes(t.steamUse.panelTitle), `${name}: where`);
      }
      assert.doesNotMatch(notice.hint, /[上下]面|\b(above|below)\b/i, name);
      // Steam's own switch: only where Steam is found and the game has one. The plugin turns it only when one is connected, for a game it was turned off for.
      const { cloud, unsure, allOff, syncs } = s.shown;
      if (cloud === "none" || unsure === "noSteam") assert.equal(notice.action, null, name);
      if (syncs === "off") assert.equal(notice.action, allOff ? null : "properties", name);
      assert.equal(notice.action === "reopen", plugin && syncs === "halfway", name);
    }
    assert.ok(asked > 40, `${asked} choices named`);
  });
});

test("the toast after a choice says what became of the game", () => {
  each(({ lang, t, nobody, onlyUploads, steamDoes, turnItOn, pickHere }) => {
    const u = t.steamUse;
    let seen = 0;
    for (const row of added) {
      for (const [to, at] of Object.entries(row.choices)) {
        // One that fails says why instead, and nothing changed.
        if (typeof at === "object") continue;
        seen++;
        const name = `${row.name}: ${to} → ${at} (${lang})`;
        const then = led(at, row);
        const gaveBack = row.s.first[to] === "giveBack";
        const { text, tone, properties } = steamChosen(to, then.s.shown, "X", gaveBack);
        const did = { sync: u.syncOn("X"), backup: gaveBack ? u.gaveBack.backup : u.backupOn("X"), none: gaveBack ? u.gaveBack.none : then.s.shown.cloudChoices ? u.noneOn("X") : u.leaveOn("X") }[to];
        assert.ok(text.startsWith(did), `${name}: ${text}`);
        assert.equal(tone, then.syncs === "ludonimbus" || then.syncs === "steam" ? "ok" : "warn", `${name}: ${text}`);
        assert.equal(onlyUploads.test(text), then.syncs === "uploadsOnly", `${name}: ${text}`);
        assert.equal(nobody.test(text), then.syncs === "nobody", `${name}: ${text}`);
        if (then.syncs !== "steam") assert.doesNotMatch(text, steamDoes, name);
        if (!gaveBack) continue;
        // Given back: Steam Cloud syncs it, or the user has to see to that.
        assert.equal(steamDoes.test(text), then.syncs === "steam", `${name}: ${text}`);
        const { cloud, unsure } = then.s.shown;
        assert.equal(turnItOn.test(text) && pickHere.test(text), cloud === "off" || (cloud === "unsure" && unsure !== "noSteam"), `${name}: ${text}`);
        if (cloud === "none" || unsure === "noSteam" || then.s.shown.allOff) assert.equal(properties, false, name);
        else assert.equal(properties, cloud !== "on", name);
      }
    }
    assert.ok(seen > 120, `${seen} choices`);
    // It couldn't be read again: only what was done is said.
    assert.deepEqual(steamChosen("backup", null, "X", true), { text: u.gaveBack.backup, tone: "ok", properties: false });
    assert.deepEqual(steamChosen("none", null, "X", false), { text: u.noneOn("X"), tone: "ok", properties: false });
  });
});

test("a game is added as the control offered it, and it is said when nobody syncs it", () => {
  each(({ t, nobody }) => {
    const fresh = rows.filter((r) => r.adds);
    assert.ok(fresh.length > 8, `${fresh.length} rows`);
    for (const row of fresh) {
      const { s, syncs } = led(row.adds, row);
      assert.equal(s.shown.now, row.s.shown.cloudChoices ? "backup" : "sync", row.name);
      const said = steamChosen(s.shown.now, s.shown, "X", false);
      assert.ok(said.text.startsWith(s.shown.now === "sync" ? t.steamUse.syncOn("X") : t.steamUse.backupOn("X")), row.name);
      assert.deepEqual([said.tone, nobody.test(said.text)], syncs === "nobody" ? ["warn", true] : ["ok", false], row.name);
    }
  });
});

test("the take-over dialog shows the steps the backend asks for", () => {
  each(({ t }) => {
    const { unsureWhy, unsureHow } = t.steamUse;
    let unsure = 0;
    for (const { name, s, plugin } of added.filter((r) => r.s.first.sync === "takeOver")) {
      const { cloud, unsure: why } = s.shown;
      const steps = takeOverSteps(s);
      assert.deepEqual(steps, {
        // The plugin turns Steam Cloud off, once the user said so: not when it is already, or the game has none.
        ask: plugin && cloud === "on",
        synced: s.synced,
        off: { on: false, off: true, unsure: false, none: null }[cloud],
        unsure: why && { why: unsureWhy[why], how: unsureHow[why] },
      }, name);
      if (why) unsure++;
    }
    assert.ok(unsure > 10, `${unsure} rows`);
    // Not told, with a plugin: it looks, and turns it off.
    assert.equal(takeOverSteps({ shown: { cloud: "unsure", unsure: "cantRead" }, synced: false, plugin: { cloud: true } }).ask, true);
    assert.deepEqual(takeOverSteps(null), { ask: false, synced: false, off: false, unsure: null }, "not read yet: nothing is done");
  });
});

/** What becomes of Steam Cloud as a game leaves (`leaves` of a row), where the confirmation said `leaving`. */
const BECOMES = {
  asItIs: ["asItWas"],
  turnsOn: ["on"],
  turnOn: ["off"],
  looksAgain: ["on", "unsure", "asItWas"],
  maybeOurs: ["unsure"],
  staysOff: ["asItWas"],
  allOff: ["allOff", "asItWas"],
  look: ["off", "unsure", "asItWas"],
};

test("the confirmation of 「不再管理」 says what becomes of Steam Cloud", async () => {
  const at = (leaving, unsure = "cantRead") => removalNote({ leaving, shown: { unsure } });
  each(({ lang, t, nobody, pickHere, yourself }) => {
    const c = t.game.config;
    const { cantRead } = t.steamUse.unsureWhy;
    // One text for each, and nothing only when there is nothing to say.
    const all = values("SteamCloudLeaving");
    assert.deepEqual(all.sort(), Object.keys(BECOMES).sort());
    assert.equal(new Set(all.map((l) => at(l))).size, all.length, lang);
    for (const leaving of all) {
      const says = at(leaving);
      const name = `${leaving} (${lang}): ${says}`;
      assert.equal(!says, leaving === "asItIs", name);
      // The plugin turns it on, or may: Steam asks which saves to keep then.
      assert.equal(pickHere.test(says), leaving === "turnsOn" || leaving === "looksAgain", name);
      // It stays off, or nobody knows: nobody is left to sync the game.
      assert.equal(nobody.test(says), !["asItIs", "turnsOn", "looksAgain"].includes(leaving), name);
      // Noted, though Steam may not have taken the turn, or it can't be told whose sake it is off for: the user may have turned it off.
      assert.equal(yourself.test(says), ["turnOn", "looksAgain", "maybeOurs"].includes(leaving), name);
      assert.equal(says.includes(cantRead), ["looksAgain", "maybeOurs", "look"].includes(leaving), name);
    }
    for (const { name, s, leaves } of added) {
      assert.ok(BECOMES[s.leaving].includes(leaves), `${name}: ${s.leaving}, then ${leaves}`);
      assert.equal(!removalNote(s), s.shown.cloud === "on" || s.shown.cloud === "none", name);
    }

    // The toast once it is done, for all that can come of it.
    const r = c.removedCloud;
    const toasts = { asItWas: [c.removed, "ok"], on: [r.on, "ok"], off: [r.off, "warn"], unsure: [r.unsure, "warn"], allOff: [r.allOff, "warn"] };
    assert.deepEqual(values("SteamCloudBack").sort(), Object.keys(toasts).sort());
    for (const [back, [text, tone]] of Object.entries(toasts)) assert.deepEqual(removedToast(back), { text, tone }, back);
    assert.match(r.on, pickHere);
    assert.match(r.off, yourself);
    assert.match(r.allOff, nobody);
  });

  // As it is asked for: of a game Steam installed, and not while its status can't be read.
  globalThis.lang = "zh";
  const { s } = added.find((x) => x.s.leaving === "turnOn");
  const game = { key: "g", store: { appid: 1000 } };
  globalThis.status = s;
  assert.equal(await removalCloudNote(game), zh.game.config.removeCloud.turnOn);
  assert.equal(await removalCloudNote({ key: "g" }), "", "not a game Steam installed");
  globalThis.status = new Error("can't be read");
  assert.equal(await removalCloudNote(game), "");
});

test("there are words for everything the backend can say", () => {
  each(({ lang, t }) => {
    let said = 0;
    for (const shown of everyShown) {
      const synced = shown.syncs === "ludonimbus" || shown.syncs === "steamCloud";
      const what = `${JSON.stringify(shown)} (${lang})`;
      const texts = [true, false].flatMap((plugin) => {
        const notice = steamNotice(shown, plugin);
        assert.equal(!notice, synced, what);
        return notice ? [notice.text, notice.hint] : [];
      });
      if (!synced) texts.push(steamRule(shown).text, steamRule(shown).hint);
      for (const to of ["none", "backup", "sync"]) for (const gaveBack of [true, false]) texts.push(steamChosen(to, shown, "X", gaveBack).text);
      texts.push(steamUseName(shown));
      for (const text of texts) {
        assert.ok(typeof text === "string" && text && !/undefined|=>|\[object|。。|\.\.|  /.test(text), `${what}: ${text}`);
        said++;
      }
    }
    assert.ok(said > 10000, `${said} texts`);
    assert.equal(Object.keys(t.steamUse.unsureWhy).length, values("SteamCloudUnsure").length);
  });
});
