// Finds a sentence that tells the user who syncs a game, when another
// device's newer save gets here, or that Steam may ask which save to keep,
// without asking the core (crates/core/src/standing.rs, steamcloud.rs).
//
// How a game is set doesn't tell any of it. One set to 「同步」 only uploads
// while it can't be told whether Steam Cloud is still off for it, and nobody
// syncs one set to 「备份」 while Steam Cloud is off. Sentences that went by the
// setting promised what then never happened (#344).
//
// So every such sentence is on one of two lists here: `PICKED`, with the code
// that picks it by the core's answer, or `HOLDS`, with why it is true whatever
// that answer is. One that is on neither fails, as does one of `PICKED` that is
// used anywhere else. And the setting itself is read only by the rules listed
// in `READS`; the window isn't told it.
//
// This finds the sentences and what picks them. That they come true is tested
// where each is said: test_steam_cloud_back.mjs (the window),
// crates/core/tests/steam_cloud.rs (`steam_choices/said.rs`: notifications and
// the panels) and crates/runner/tests/steam_cloud.rs (the launch wrapper).
// `npm test`.
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import ts from "typescript";

// ---------------------------------------------------------------------------
// What a sentence is about. It is looked for in Chinese: every text has both
// languages, side by side in the code or under the same name in src/i18n.

/** When another device's newer save gets here. */
const WHEN = /(启动|开始|打开)(游戏)?(之?前|时|的?时候|就|才|会|，|以后|不再)[^。\n]{0,16}(同步|取|下载|拉取|让你选|问你)|(自动|后台|自己)[^。，；\n]{0,8}(取回|取|下载|拉取)|会(自动|自己)?同步|自动同步(存档|过来)|在后台同步|(一直|保持)同步|就会取回|下次启动/;
/** Who syncs a game. */
const WHO = /Steam 云[^。；\n]{0,8}同步|同步[^。；\n]{0,4}(交给|给) ?Steam 云|没有?谁(在)?同步|没有?在同步|不再?同步|只(备份|上传)|由(它| Ludonimbus) ?同步/;
/** That Steam may ask. */
const ASKS = /选本机的/;
const about = (text) => WHEN.test(text) || WHO.test(text) || ASKS.test(text);

// ---------------------------------------------------------------------------
// The lists. The window's texts go by their names in src/i18n, a panel's and
// the core's by the file and the text's or the function's name. A name stands
// for everything under it too.

/** Where sentences are picked by the core's answer: the file, and the code there (without: the file has nothing else to do with them). */
const at = (file, ...code) => ({ file, code });

const GAME_PAGE = "app/src/components/GameDetail.tsx";
const STEAM_CARD = "app/src/components/SteamGames.tsx";
const NOTICES = "crates/core/src/notices.rs";
const STEAM_CLOUD = "crates/core/src/steamcloud.rs";
const DECKY = "plugin-decky/src/index.tsx";
const MILLENNIUM = "plugin-millennium/frontend/status.ts";

/** Picked by the core's answer (`Comes`, `Syncs`, `Shown.may_ask`): the texts, and every place that uses them. */
const PICKED = [
  // How a game syncs, on its page and in the library's list.
  [["syncRule.text", "syncRule.short", "syncRule.hint", "syncRule.onExitMore"], at("app/src/syncRule.ts")],
  // What is said of a game Steam installed, under its control and after a choice, and of Steam Cloud when it leaves the library.
  [["steamUse.notice", "steamUse.rule", "steamUse.then", "steamUse.unsynced"], at("app/src/steamCloudBack.ts")],
  [["game.config.removeCloud", "game.config.removedCloud"], at("app/src/steamCloudBack.ts")],
  // A card of the library.
  [["hub.comes"], at("app/src/components/Library.tsx", 'if (comes !== "byHand") return { label: `${s[st]} · ${t.hub.comes[comes]}`')],
  [["savelib.autoTagTitle"], at("app/src/components/Library.tsx", "const auto = c.members.some((m) => m.game && takesOnline(m.game));", '{auto && ( <span className="flag-auto" title={t.savelib.autoTagTitle}>')],
  // The game's page, here and in big screen mode, and the setup of one just added.
  [["game.steamStateOn"], at(GAME_PAGE, 'game.comes === "atLaunch" ? g.steamStateOn : g.steamStateThrough')],
  [["game.startFromSteamTitle"], at(GAME_PAGE, 'game.comes === "atLaunch" ? g.startFromSteamTitle : undefined')],
  [["handheld.steamSyncOn"], at("app/src/handheld/Handheld.tsx", 'game.comes === "atLaunch" ? h.steamSyncOn : game.comes === "paused" ? syncRuleOf(game, overview.paused).text : h.off')],
  [["addGame.setup.inSteam"], at("app/src/components/NewGameSetup.tsx", 'g.comes === "atLaunch" ? s.inSteam : s.inSteamOnly')],
  [["savelib.syncRowSteam", "savelib.syncRowNotOurs"], at("app/src/components/SyncRow.tsx", 'game.store!.shown.syncs === "steamCloud" ? s.syncRowSteam : s.syncRowNotOurs')],
  [["steamUse.background"], at(STEAM_CARD, '{shown.now === "sync" && !shown.cloudChoices && !store.wrapper && !notice && ( <div className="row"> <span className="muted small">{u.background}</span>')],
  // After Ludonimbus took a game over: only when it syncs it now.
  [
    ["steamCloud.taken", "steamCloud.takenBackground"],
    at(
      "app/src/components/SteamCloud.tsx",
      'const said = steamChosen("sync", s.shown, game.name, false); const { taken, takenBackground } = msg().steamCloud; if (said.tone === "ok") ui.toast(noWrapper ? takenBackground : s.wrapper === "ok" ? taken : said.text);',
    ),
  ],
  // Before saves are written into a game.
  [
    ["steamCloud.restoreNote"],
    at(GAME_PAGE, "steamMayAsk(game) ? t.steamCloud.restoreNote"),
    at("app/src/components/saveActions.tsx", "steamMayAsk(game) ? t.steamCloud.restoreNote"),
    at("app/src/components/Saves.tsx", "const steamToo = steamMayAsk(game);", "steamToo ? t.steamCloud.restoreNote"),
    at("app/src/components/Migrate.tsx", "plan.steamCloud && <p className=\"caption\">{t.steamCloud.restoreNote}</p>"),
    at("app/src/handheld/Handheld.tsx", "steamMayAsk(game) ? t.steamCloud.restoreNote", "steamMayAsk(game) && <p className=\"muted\">{t.steamCloud.restoreNote}</p>"),
  ],
  // Notifications, the launch wrapper's dialogs, and the note the panels in Steam show.
  [["newer_elsewhere"], at(NOTICES, "Status::CloudNewer if comes == Comes::AtLaunch =>", "Status::CloudNewer if comes == Comes::InBackground =>")],
  [["both_changed"], at(NOTICES, "if Standing::patient(cfg).syncs_first(g) {")],
  [["note"], at(STEAM_CLOUD, "match self.syncs {")],
  [["news_before_launch"], at(STEAM_CLOUD, "if let Some(why) = unsure.map(Unsure::why) {", "on_again.then(|| {")],
  [["may_stop_syncing"], at(STEAM_CLOUD, "match due(link, &known) {")],
  [["write_notes"], at("crates/core/src/localapi/routes.rs", "if shown.is_some_and(|s| s.may_ask) {")],
  // The Decky panel: what the core said it did, its note, or without one that a game isn't Ludonimbus's to sync.
  [["addedBefore"], at(DECKY, 'r.body?.sync === "on" ? t.addedBefore')],
  [["beforeOn"], at(DECKY, 'else if (on && r.body?.sync !== "waiting") tell({ title: status?.name, text: t.beforeOn });')],
  [["before", "beforeNote"], at(DECKY, '(status.store ? status.store === "managed" : status.autoSync) && ( <PanelSectionRow> <ButtonItem layout="below" description={t.beforeNote} disabled={paused || switching} onClick={() => void steamSync(key, true)}> {t.before}')],
  [["steamKeeps"], at(DECKY, "{status.syncNote ?? t.steamKeeps}")],
  [["unsyncedKeeps"], at(DECKY, "{status.syncNote ?? t.unsyncedKeeps}")],
  [["unsynced"], at(DECKY, 'return s.syncNote ? "" : t.unsynced;')],
  // The one in Steam's library on the desktop.
  [["notSynced"], at(MILLENNIUM, "const notSynced = g.store === 'steam' || (g.store === 'managed' && !g.autoSync && !!g.syncNote);", "if (notSynced) { return { ...base, text: m.notSynced")],
  [["backupOnly"], at(MILLENNIUM, "g.syncNote ? m.backupOnly(when) : m.backedUp(when)")],
];

/** True whatever the core's answer is: why, and the texts. */
const HOLDS = [
  ["Of a game being added: its auto-sync is on, and Steam didn't install it", ["addGame.alsoSteamHint", "addGame.emulatorsIntro", "addGame.emuAlsoSteamHint", "addGame.notInSteamHint", "addGame.setup.steamWhy"]],
  ["Says that it is so with auto-sync on, of a game that Steam didn't install (that the Xbox app's saves are never written by themselves, its page says)", ["addToSteam", "game.steamHint", "game.addSteamHint", "handheld.startHint"]],
  ["Says that nothing is synced at launch, of a game that isn't started through the launch wrapper", ["game.steamStateOff", "format.health.disabled", "steamCloud.wrapper", `${MILLENNIUM} notEnabled`]],
  [
    "What a choice does, said beside it or before it is made",
    [
      "steamUse.hint",
      "steamUse.backupTitle",
      "steamUse.syncTitle",
      "steamUse.syncNoCloudTitle",
      "steamCloud.takeOverTitle",
      "steamCloud.takeOverAllTitle",
      "steamCloud.pluginOffHint",
      "steamCloud.noWrapperHint",
      "steamCloud.beforeLaunch",
      "steamCloud.handBackText",
      "steamCloud.handBackAllOff",
      "steamCloud.handBackNoneText",
      "savelib.addInstallTitle",
      `${DECKY} addCloud`,
      `${DECKY} addStore`,
      `${DECKY} addShortcut`,
      `${DECKY} addBackup`,
      `${DECKY} syncError`,
      `${DECKY} takeOverTitle`,
      `${DECKY} takeOverText`,
      `${MILLENNIUM} takeOverTitle`,
      `${MILLENNIUM} takeOverText`,
      // Its progress joined with another version's, asked at the start.
      "crates/core/src/elsewhere.rs question",
    ],
  ],
  ["What was just done: Steam Cloud was seen to be off, or on again, or the game was left alone", ["steamUse.reopened", "steamUse.leaveOn", "crates/cli/src/main.rs steam_cloud", `${NOTICES} steam_cloud_again`]],
  ["Why the core didn't do it, as it said (`Skip`, `Block`, `AutoBlock`): Ludonimbus doesn't sync the game now", ["format.skip", "savelib.block.steamCloud", "savelib.autoBlocked.steamCloud", "crates/core/src/versions.rs turn_on", "crates/core/src/versions.rs text", "crates/core/src/localapi/routes.rs take_over"]],
  ["Leaves who syncs it to the game's page, which says it", ["savelib.syncHintSteam", "library.idleHint"]],
  ["What a setting is for, whatever game it comes to apply to", ["game.config.autoSyncHint", "savelib.autoPullHint", "savelib.syncHint", "settings.autostartHint", "settings.launchWaitHint", "policy.notifySettingHint"]],
  ["What Ludonimbus is for, before there is a game", ["onboarding.welcome", "handheld.xboxHow"]],
  ["Of a sync that was under way", ["crates/runner/src/main.rs run"]],
  ["Not shown: both that ask for it only count that it failed (App.tsx, SyncPolicy.tsx)", ["app/src-tauri/src/commands/saves.rs upload_one"]],
  ["Of an app before API 13, which doesn't say it itself, and only where Steam Cloud is on", [`${MILLENNIUM} restoreSteam`]],
  [
    "About something else: files, screenshots, collections, devices, emulators, a game's backup, a download",
    [
      "cloud.switchText",
      "collections",
      "convert.hint",
      "devices.renameHint",
      "emulators",
      "addGame.emuFolderHint",
      "game.config.excludeHint",
      "gameBackup",
      "nx.userOff",
      "saves.incompleteHint",
      "screenshots",
      "settings.devicesHint",
      "settings.disconnectText",
      "settings.rulesHint",
      "steamPlugin.mMissing",
      "crates/core/src/gamebackup/mod.rs not_eligible",
      "crates/core/src/savefind/hints.rs steam_auto_cloud",
      "crates/core/src/sync/queue.rs unreadable",
      "crates/core/src/transfer.rs write_work",
    ],
  ],
];

/** The rules that read how a game is set (`GameEntry::backup_only`, `StoreMode`, `steamcloud::State`): the function, and what for. */
const READS = {
  "crates/core/src/cloud/mod.rs install_of": "the other devices are told how it is set here",
  "crates/core/src/cloudimport.rs saves_of": "an import writes nothing into saves that aren't Ludonimbus's",
  "crates/core/src/join.rs target": "it syncs on its own line then",
  "crates/core/src/localapi/routes.rs store_of": "the panels' word for the choice; what is so is the note beside it",
  "crates/core/src/localapi/routes.rs take_over": "only a game that is backed up can be taken over",
  "crates/core/src/sync/auto.rs blocked": "online auto-sync can't be turned on for it",
  "crates/core/src/sync/playing.rs keep": "how a sync decides",
  "crates/core/src/sync/run.rs sync_locked": "how a sync decides",
  "crates/core/src/sync/run.rs stay_missing": "how a sync decides",
  "crates/core/src/sync/run.rs only_uploads": "how a sync decides",
  "crates/core/src/versions.rs turn_on": "it isn't joined to another version",
  "crates/core/src/versions.rs notice": "it isn't joined to another version",
  "crates/core/src/versions.rs follow": "it isn't joined to another version",
  "crates/core/src/versions.rs row": "it isn't joined to another version",
};

// ---------------------------------------------------------------------------
// What there is.

const root = fileURLToPath(new URL("..", import.meta.url));
const read = (file) => readFileSync(`${root}/${file}`, "utf8");

/** The source files under `dir` that end like `ends`: not tests, what was built, or the browser preview's stand-in for the backend. */
function files(dir, ends) {
  return readdirSync(`${root}/${dir}`, { recursive: true })
    .map((f) => `${dir}/${String(f).replaceAll("\\", "/")}`)
    .filter((f) => ends.test(f) && !/\/(node_modules|target|dist|tests|gen|\.millennium)\/|\/test_|[mM]ock\.tsx?$|\/bindings\//.test(f))
    .sort();
}

const CHINESE = /[\u4e00-\u9fff]/;

/** The sentences of a TypeScript file, by the name each has in its table of texts. */
function textsOf(file) {
  const source = ts.createSourceFile(file, read(file), ts.ScriptTarget.Latest, true, file.endsWith("x") ? ts.ScriptKind.TSX : ts.ScriptKind.TS);
  const out = [];
  const visit = (node, path) => {
    const named = (ts.isPropertyAssignment(node) || ts.isVariableDeclaration(node)) && node.initializer;
    const name = named ? [...path, node.name.text ?? node.name.getText()] : path;
    const value = named && ts.isParenthesizedExpression(node.initializer) ? node.initializer.expression : named && node.initializer;
    // A table, or a function that returns one.
    const table = named && (ts.isObjectLiteralExpression(value) || ts.isArrayLiteralExpression(value) || ts.isAsExpression(value));
    if (named && ts.isPropertyAssignment(node) && !table) {
      if (CHINESE.test(value.getText())) out.push({ name: name.join("."), text: value.getText() });
      return;
    }
    if (!named && (ts.isStringLiteralLike(node) || ts.isTemplateExpression(node) || ts.isJsxText(node)) && CHINESE.test(node.getText())) {
      out.push({ name: name.join(".") || "?", text: node.getText() });
      return;
    }
    ts.forEachChild(node, (n) => visit(n, name));
  };
  visit(source, []);
  return out;
}

/** The lines of a Rust file before its unit tests, each with the function it is in; comments left out. */
function linesOf(file) {
  const text = read(file);
  const tests = text.search(/#\[cfg\(test\)\]\s*(pub(\([a-z]+\))? )?mod \w+/);
  let name = "?";
  return (tests < 0 ? text : text.slice(0, tests)).split("\n").map((line) => {
    name = line.match(/^\s*(?:pub(?:\([^)]*\))?\s+)?(?:(?:async|const|unsafe|extern "C")\s+)*fn\s+(\w+)/)?.[1] ?? name;
    return { name, line: /^\s*\/\//.test(line) ? "" : line };
  });
}

const rust = [...files("crates", /\/src\/.*\.rs$/), ...files("app/src-tauri/src", /\.rs$/)];
const window = files("app/src", /\.tsx?$/);
const panels = [...files("plugin-decky", /\.tsx?$/), ...files("plugin-millennium", /\.tsx?$/)];
const i18n = (file) => file.includes("/i18n/");

/** Every text: the name it is listed by, the file it is in, and what it says. */
const texts = [
  ...window.filter((f) => i18n(f) && f.endsWith("zh-CN.ts")).flatMap(textsOf),
  // One written into a component has no name in the tables: it is found all the same.
  ...window.filter((f) => !i18n(f)).flatMap((file) => textsOf(file).map((t) => ({ ...t, name: `${file} ${t.name}` }))),
  ...panels.flatMap((file) => textsOf(file).map((t) => ({ ...t, name: `${file} ${t.name.replace(/^\w+\.zh-CN\./, "")}` }))),
  ...rust.flatMap((file) => linesOf(file).flatMap(({ name, line }) => [...line.matchAll(/"((?:[^"\\]|\\.)*)"/g)].filter((m) => CHINESE.test(m[1])).map((m) => ({ name: `${file} ${name}`, text: m[1] })))),
];
/** Those that are about any of it. */
const said = texts.filter((s) => about(s.text));

/** Whether the text `name` is what a list has as `listed`: that text, or one under it. */
const under = (name, listed) => name === listed || name.startsWith(`${listed}.`);

/** `PICKED`, by the names `texts` has: in the window's tables, or in the file that picks it. */
const picked = PICKED.flatMap(([names, ...places]) => names.map((t) => ({ name: places[0].file.startsWith("app/src/") ? t : `${places[0].file} ${t}`, places })));
const holds = HOLDS.flatMap(([, names]) => names);

// ---------------------------------------------------------------------------

test("a sentence on who syncs a game, or on when a save gets here, is picked by the core's answer or holds without it", () => {
  assert.ok(said.length > 100, `only ${said.length} sentences found: are they looked for in the right place?`);
  const listed = [...picked.map((p) => p.name), ...holds];
  const unknown = said.filter((s) => !listed.some((l) => under(s.name, l))).map((s) => `${s.name}: ${s.text}`);
  assert.deepEqual(
    unknown,
    [],
    "These say who syncs a game, when a newer save gets here, or that Steam may ask. Don't go by how the game is set: ask the core (standing.rs, " +
      "in the window `syncRule.ts` and `steamCloudBack.ts`), then list the sentence in PICKED with the code that picks it. One that is true whatever the answer is goes into HOLDS, with why",
  );
  // What is picked may be too short to be found by itself ("synced before launch").
  const gone = [...picked.filter((p) => !texts.some((s) => under(s.name, p.name))).map((p) => p.name), ...holds.filter((h) => !said.some((s) => under(s.name, h)))];
  assert.deepEqual(gone, [], "These are listed, and are gone or say nothing of it any more: take them off the list");
  const twice = said.filter((s) => picked.some((p) => under(s.name, p.name)) && holds.some((h) => under(s.name, h))).map((s) => s.name);
  assert.deepEqual(twice, [], "These are on both lists");
});

/** Where in `text` the code is, spaces and line breaks aside: from, to. */
function places(text, code) {
  const parts = code.split(/\s+/).map((p) => p.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
  return [...text.matchAll(new RegExp(parts.join("\\s+"), "g"))].map((m) => [m.index, m.index + m[0].length]);
}

/** Every use of the window's texts: by name, the file and the place in it. Found by TypeScript itself, whatever the table is called there. */
function usesInWindow() {
  const config = ts.getParsedCommandLineOfConfigFile(fileURLToPath(new URL("tsconfig.json", import.meta.url)), {}, { ...ts.sys, onUnRecoverableConfigFileDiagnostic: (d) => assert.fail(ts.flattenDiagnosticMessageText(d.messageText, "\n")) });
  const program = ts.createProgram(config.fileNames, config.options);
  const checker = program.getTypeChecker();
  const uses = [];
  const note = (symbol, node, file) => {
    const table = symbol?.declarations?.find((d) => /\/i18n\/(\w+\.)?zh-CN\.ts$/.test(d.getSourceFile().fileName));
    if (!table) return;
    const name = [];
    for (let n = table; n; n = n.parent) if ((ts.isPropertyAssignment(n) || ts.isVariableDeclaration(n)) && n.name) name.unshift(n.name.text ?? n.name.getText());
    uses.push({ name: name.join("."), file, at: node.getStart() });
  };
  for (const file of window.filter((f) => !i18n(f))) {
    const source = program.getSourceFile(`${root}/${file}`.replaceAll("\\", "/").replace("//", "/"));
    assert.ok(source, `${file} isn't part of the window's program`);
    const visit = (node) => {
      if (ts.isPropertyAccessExpression(node)) note(checker.getSymbolAtLocation(node.name), node, file);
      // `const { a, b: c } = msg().texts`
      if (ts.isBindingElement(node) && ts.isObjectBindingPattern(node.parent)) note(checker.getPropertyOfType(checker.getTypeAtLocation(node.parent), (node.propertyName ?? node.name).getText()), node, file);
      ts.forEachChild(node, visit);
    };
    visit(source);
  }
  return uses;
}

/** Every use of a panel's texts (`t.name`, `m.name`). */
function usesInPanels() {
  return panels.flatMap((file) => [...read(file).matchAll(/\b[tm]\.(\w+)/g)].map((m) => ({ name: m[1], file, at: m.index })));
}

test("and it is used nowhere but where the core's answer picks it", () => {
  const inWindow = usesInWindow();
  const inPanels = usesInPanels();
  assert.ok(inWindow.length > 2000, `only ${inWindow.length} uses of the window's texts found`);
  for (const { name, places: allowed } of picked) {
    const found = allowed.map(({ file, code }) => {
      const text = file.endsWith(".rs") ? linesOf(file).filter((l) => `${file} ${l.name}` === name).map((l) => l.line).join("\n") : read(file);
      const spans = code.flatMap((c) => {
        const there = places(text, c);
        assert.ok(there.length > 0, `${name}: the code that picks it is no longer in ${file}. See that the core's answer still does, and list the code as it is now:\n${c}`);
        return there;
      });
      return { file, spans: code.length ? spans : [[0, Infinity]] };
    });
    // A sentence of the core's is said by the function it is in.
    if (name.includes(".rs ")) continue;
    const [panel, key] = name.split(" ");
    const uses = key ? inPanels.filter((u) => u.name === key && u.file.split("/")[0] === panel.split("/")[0]) : inWindow.filter((u) => under(u.name, name));
    assert.ok(uses.length > 0, `${name} isn't used`);
    for (const use of uses) {
      const ok = found.some((f) => f.file === use.file && f.spans.some(([from, to]) => from <= use.at && use.at < to));
      const line = read(use.file).slice(0, use.at).split("\n").length;
      assert.ok(ok, `${use.file}:${line} says ${name} without the core's answer. Pick it by that answer, and list the code in PICKED`);
    }
  }
});

test("how a game is set is read by the core's rules alone", () => {
  const RAW = /\bbackup_only\(\)|\bStoreMode::|\bsteamcloud::(state\b|State::)/;
  // Where it is defined, and where the answer comes from.
  const theirs = ["crates/core/src/config.rs", STEAM_CLOUD];
  const reads = new Set(rust.filter((f) => !theirs.includes(f)).flatMap((file) => linesOf(file).filter((l) => RAW.test(l.line)).map((l) => `${file} ${l.name}`)));
  const listed = Object.keys(READS);
  assert.deepEqual(
    [...reads].filter((r) => !listed.includes(r)),
    [],
    "These read how a game is set. What is told to the user, or counted for them, asks `Standing` (crates/core/src/standing.rs). A rule of a sync that needs the setting itself is listed in READS",
  );
  assert.deepEqual(listed.filter((l) => !reads.has(l)), [], "These don't read it any more: take them off the list");
});

test("and the window isn't told it", () => {
  for (const type of ["GameView", "StoreView", "SteamCloudApp", "SteamCloudShown", "SteamCloudStatus", "TransferPlan"]) {
    const fields = [...read(`app/src/bindings/${type}.ts`).replace(/\/\*[\s\S]*?\*\/|\/\/.*/g, "").matchAll(/(\w+)\??:/g)].map((m) => m[1]);
    assert.ok(fields.length > 1, type);
    assert.deepEqual(fields.filter((f) => /^(mode|state|backupOnly)$/.test(f)), [], `${type} tells the window how a game is set: it goes by \`comes\` and \`shown\``);
  }
});
