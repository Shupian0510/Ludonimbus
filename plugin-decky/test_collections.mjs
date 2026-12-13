// The library's collections and Steam's (collections.ts), tried with a Steam
// and an app made up here: `npm test`. Every test runs with this plugin's
// file and with the Millennium plugin's (the same code).
//
// Games 1 to 9 are the library's, the others are not.
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, beforeEach, test } from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";
import ts from "typescript";

const here = fileURLToPath(new URL(".", import.meta.url));
const tmp = mkdtempSync(join(tmpdir(), "ludonimbus-collections-"));
after(() => rmSync(tmp, { recursive: true, force: true }));

async function load(name, file) {
  const js = ts.transpileModule(readFileSync(join(here, file), "utf8"), { compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2020 } });
  writeFileSync(join(tmp, `${name}.mjs`), js.outputText);
  return (await import(pathToFileURL(join(tmp, `${name}.mjs`)))).CollectionSync;
}
const PLUGINS = {
  decky: await load("decky", "src/collections.ts"),
  millennium: await load("millennium", "../plugin-millennium/frontend/collections.ts"),
};

const ACCOUNT = "111111111";
const sorted = (xs) => [...xs].sort((a, b) => a - b);
let clock = 0;
const realNow = Date.now;
Date.now = () => realNow() + clock;
let made = 0;
beforeEach(() => {
  clock = 0;
  made = 0;
});

/** One of Steam's collections, with what collections.ts uses of it. */
class Collection {
  constructor(steam, id, name, apps) {
    Object.assign(this, { steam, id, displayName: name, bIsDynamic: false, bIsEditable: true, apps: new Map(apps.map((a) => [a, { appid: a }])) });
  }
  get allApps() {
    return [...this.apps.values()];
  }
  AsDragDropCollection() {
    return this;
  }
  AddApps(list) {
    for (const o of list) this.apps.set(o.appid, o);
  }
  RemoveApps(list) {
    for (const o of list) this.apps.delete(o.appid);
  }
  async Save() {
    this.steam.writes++;
    // Steam keeps one of each name.
    for (const c of this.steam.named(this.displayName)) if (c !== this) this.steam.all.delete(c.id);
    this.steam.all.set(this.id, this);
  }
  async Delete() {
    this.steam.writes++;
    this.steam.all.delete(this.id);
  }
}

/** A device's Steam, its page's storage and the plugin's sync in it. */
class Steam {
  constructor(Sync, collections = {}) {
    this.all = new Map([["favorite", new Collection(this, "favorite", "Favorites", [])], ["hidden", new Collection(this, "hidden", "Hidden", [])]]);
    this.storage = new Map();
    this.sync = new Sync();
    this.writes = 0;
    this.set(collections);
  }
  named(name) {
    return [...this.all.values()].filter((c) => c.displayName.toLowerCase() === name.toLowerCase());
  }
  /** As the user, or another device, makes them. */
  set(collections) {
    for (const [name, apps] of Object.entries(collections)) {
      const c = name === "★" ? this.all.get("favorite") : (this.named(name)[0] ?? new Collection(this, `uc-${++made}`, name, []));
      c.apps = new Map(apps.map((a) => [a, { appid: a }]));
      this.all.set(c.id, c);
    }
  }
  rename(from, to) {
    this.named(from)[0].displayName = to;
  }
  delete(name) {
    this.all.delete(this.named(name)[0].id);
  }
  /** Steam brings the collections of another device here: what isn't there goes. */
  from(other) {
    for (const id of [...this.all.keys()]) if (!other.all.has(id)) this.all.delete(id);
    for (const c of other.all.values()) this.all.set(c.id, new Collection(this, c.id, c.displayName, [...c.apps.keys()]));
  }
  get window() {
    const steam = this;
    return {
      setTimeout: (f, ms) => setTimeout(f, ms),
      clearTimeout: (t) => clearTimeout(t),
      localStorage: { getItem: (k) => steam.storage.get(k) ?? null, setItem: (k, v) => void steam.storage.set(k, v) },
      appStore: { GetAppOverviewByAppID: (appid) => ({ appid }) },
      collectionStore: {
        collectionsFromStorage: this.all,
        GetCollection: (id) => this.all.get(id) ?? null,
        GetUserCollectionsByName: (name) => this.named(name),
        BIsSystemCollectionId: (id) => id === "favorite" || id === "hidden",
        BIsPartnerCollectionId: () => false,
        BIsSystemCollectionName: (name) => ["favorites", "hidden"].includes(name.toLowerCase()),
        NewUnsavedCollection: (name, _filter, apps) => new Collection(this, `uc-${++made}`, name, apps.map((o) => o.appid)),
      },
    };
  }
  /** What is in Steam, by name. */
  get now() {
    const out = {};
    for (const c of this.all.values()) {
      const name = c.id === "favorite" ? "★" : c.displayName;
      if (c.id !== "hidden" && (c.id !== "favorite" || c.apps.size)) out[name] = sorted(c.apps.keys());
    }
    return out;
  }
  /** One sync with the app; what it said changed in Steam. */
  async run(app) {
    const before = app.heard.length;
    globalThis.window = this.window;
    assert.equal(await this.sync.sync(ACCOUNT, "s1", (q) => app.answer(q)), true);
    return app.heard.slice(before);
  }
  /** Syncs until nothing changes any more, and once again: what it left in Steam is said with the next one. */
  async settle(app) {
    for (let i = 0, quiet = 0; i < 8; i++) {
      const writes = this.writes;
      quiet = !(await this.run(app)).length && this.writes === writes ? quiet + 1 : 0;
      if (quiet === 2) return;
    }
    assert.fail("Steam and the app never agree");
  }
}

/** Ludonimbus: what the cards say and what is chosen, as steamcollections.rs answers. */
class App {
  constructor(state = {}) {
    Object.assign(this, { enabled: true, name: "Ludonimbus", apps: [1, 2, 3], favorite: [], collections: {}, off: [], gone: [], renamed: {}, favoriteOff: false, old: false, ...state });
    this.heard = [];
    this.left = [];
    /** What another device chose that this one only learns when it looks. */
    this.news = null;
  }
  get want() {
    const { enabled, name, apps, favorite, favoriteOff, gone, renamed } = this;
    const pick = (on) => Object.fromEntries(Object.entries(this.collections).filter(([n]) => (this.old || !this.off.includes(n)) === on));
    const want = { enabled, name, apps, cards: apps, favorite, collections: pick(true) };
    return this.old ? want : { ...want, own: ["Ludonimbus", name], favoriteOff, off: pick(false), gone, renamed };
  }
  answer(query) {
    const q = new URLSearchParams(query);
    const d = q.get("d") && JSON.parse(q.get("d"));
    if (!d) this.left = JSON.parse(q.get("left") ?? "[]");
    else {
      this.heard.push(d);
      if (this.news === "offline") return { error: "offline" };
      if (this.news) Object.assign(this, this.news, { news: null });
      this.apply(d);
    }
    return { want: JSON.parse(JSON.stringify(this.want)), more: false, account: ACCOUNT };
  }
  apply(d) {
    const synced = (tag) => (tag === "favorite" ? !this.favoriteOff : !this.off.includes(tag.slice(4)) && !["ludonimbus", this.name.toLowerCase()].includes(tag.slice(4).toLowerCase()));
    for (const [from, to] of d.rename) {
      if (!synced(from) || !synced(to)) continue;
      this.collections[to.slice(4)] = sorted(new Set([...(this.collections[to.slice(4)] ?? []), ...(this.collections[from.slice(4)] ?? [])]));
      delete this.collections[from.slice(4)];
    }
    const change = (list, f) => {
      for (const [tag, a] of list) {
        if (!synced(tag)) continue;
        const name = tag.slice(4);
        if (tag === "favorite") this.favorite = f(this.favorite, a);
        else {
          this.gone = this.gone.filter((n) => n !== name);
          this.collections[name] = f(this.collections[name] ?? [], a);
        }
      }
    };
    change(d.add, (l, a) => sorted(new Set([...l, a])));
    change(d.remove, (l, a) => l.filter((x) => x !== a));
    for (const n of d.gone ?? []) if (!this.collections[n]?.length) delete this.collections[n];
    if (d.name) this.name = d.name;
    if (d.deleted) this.enabled = false;
  }
}

/** The test, with each plugin's file. */
function both(name, run) {
  for (const [plugin, Sync] of Object.entries(PLUGINS)) test(`${name} (${plugin})`, () => run((c) => new Steam(Sync, c)));
}

both("the first sync only adds, on both sides", async (steam) => {
  const s = steam({ "★": [1, 90], RPG: [1, 2, 90], Other: [91] });
  const app = new App({ favorite: [3], collections: { N64: [3], Later: [] } });
  await s.run(app);
  assert.deepEqual(s.now, { "★": [1, 3, 90], RPG: [1, 2, 90], Other: [91], N64: [3], Ludonimbus: [1, 2, 3] });
  assert.deepEqual([app.favorite, app.collections], [[1, 3], { N64: [3], RPG: [1, 2], Later: [] }]);
  await s.settle(app);
  // A change on either side goes to the other one.
  s.set({ RPG: [1, 90] });
  app.collections.N64 = [1, 3];
  await s.settle(app);
  assert.deepEqual([app.collections.RPG, s.now.N64], [[1], [1, 3]]);
});

both("one taken out of Steam goes there, and comes back as it was", async (steam) => {
  const s = steam({ RPG: [1, 2] });
  const deck = steam();
  const app = new App();
  await s.settle(app);
  deck.from(s);
  await deck.settle(app);
  app.off = ["RPG"];
  await s.settle(app);
  assert.deepEqual([s.now, app.collections.RPG, app.left], [{ Ludonimbus: [1, 2, 3] }, [1, 2], []]);
  app.off = [];
  await s.settle(app);
  assert.deepEqual(s.now.RPG, [1, 2]);
  // Made anew: for the other device's Steam another one of that name, nothing deleted.
  deck.from(s);
  assert.deepEqual((await deck.run(app)).flatMap((d) => [...d.remove, ...(d.gone ?? [])]), []);
  await deck.settle(app);
  assert.deepEqual([deck.now.RPG, app.collections.RPG], [[1, 2], [1, 2]]);
});

both("one with other games in it stays as it is, and the app hears of it", async (steam) => {
  const s = steam({ RPG: [1, 2, 90] });
  const app = new App();
  await s.settle(app);
  app.off = ["RPG"];
  await s.settle(app);
  assert.deepEqual([s.now.RPG, app.left], [[1, 2, 90], ["RPG"]]);
  // Not synced: what is done to it in Steam stays there.
  s.set({ RPG: [1, 3, 90] });
  app.collections.RPG = [2];
  await s.settle(app);
  assert.deepEqual([s.now.RPG, app.collections.RPG], [[1, 3, 90], [2]]);
  // Only the library's games in it now: it was left once, so it is the user's to delete.
  s.set({ RPG: [1] });
  await s.settle(app);
  assert.deepEqual(s.now.RPG, [1]);
  // In Steam again: both together.
  app.off = [];
  await s.settle(app);
  assert.deepEqual([s.now.RPG, app.collections.RPG, app.left], [[1, 2], [1, 2], []]);
});

both("a device that never synced takes out only what Ludonimbus has whole", async (steam) => {
  const s = steam({ RPG: [1, 2], N64: [3, 90], Old: [1] });
  const app = new App({ collections: { RPG: [1, 2], N64: [3] }, off: ["RPG", "N64"], gone: ["Old"] });
  await s.settle(app);
  assert.deepEqual(s.now, { N64: [3, 90], Old: [1], Ludonimbus: [1, 2, 3] });
  assert.deepEqual(app.collections, { RPG: [1, 2], N64: [3] }, "nothing is taken for new");
  // Made by the user since: theirs.
  s.set({ RPG: [1] });
  await s.settle(app);
  assert.deepEqual(s.now.RPG, [1]);
});

both("the library's own goes when it is turned off; other games in it stay", async (steam) => {
  const s = steam();
  const app = new App();
  await s.settle(app);
  app.enabled = false;
  await s.settle(app);
  assert.deepEqual([s.now, app.left], [{}, []]);
  app.enabled = true;
  await s.settle(app);
  s.set({ Ludonimbus: [1, 2, 3, 90] });
  app.enabled = false;
  await s.settle(app);
  assert.deepEqual([s.now, app.left], [{ Ludonimbus: [90] }, ["Ludonimbus"]]);
  app.enabled = true;
  await s.settle(app);
  assert.deepEqual(s.now.Ludonimbus, [1, 2, 3, 90]);
  // Deleted in Steam: off, and not made again.
  s.delete("Ludonimbus");
  await s.settle(app);
  assert.deepEqual([app.enabled, s.now], [false, {}]);
});

both("one of the library's that this device doesn't know", async (steam) => {
  // Off here for good: the app looks, and it goes.
  const s = steam({ Ludonimbus: [1, 2, 3] });
  const app = new App({ enabled: false });
  const heard = await s.run(app);
  assert.deepEqual(heard.map((d) => !!d.stray), [true]);
  assert.deepEqual([s.now, app.collections], [{}, {}], "gone, and never one of the user's");
  // Turned on a moment ago on the device that made it: the app learns that now, and it stays.
  s.set({ Ludonimbus: [1, 2] });
  clock += 700_000;
  app.news = { enabled: true };
  await s.settle(app);
  assert.deepEqual([s.now, app.enabled], [{ Ludonimbus: [1, 2, 3] }, true]);
  // The app can't look: it stays, and is asked about again later, not at every sync.
  const t = steam({ Ludonimbus: [1], RPG: [2] });
  const away = new App({ enabled: false, collections: { RPG: [2] }, news: "offline" });
  away.news = "offline";
  await t.run(away).catch(() => undefined);
  const before = away.heard.filter((d) => d.stray).length;
  await t.run(away).catch(() => undefined);
  assert.deepEqual([t.now.Ludonimbus, away.heard.filter((d) => d.stray).length], [[1], before]);
  away.news = null;
  clock += 700_000;
  await t.settle(away);
  assert.deepEqual(t.now, { RPG: [2] });
});

both("two devices had each made one of the library's: one stays", async (steam) => {
  const s = steam({ "My Games": [1, 2, 3], Ludonimbus: [1, 2] });
  const app = new App({ name: "My Games" });
  await s.settle(app);
  assert.deepEqual([s.now, app.collections], [{ "My Games": [1, 2, 3] }, {}]);
  // On the device that had made the other one, which can't be renamed.
  const deck = steam();
  const alone = new App();
  await deck.settle(alone);
  deck.set({ "My Games": [1, 2, 3] });
  alone.name = "My Games";
  await deck.settle(alone);
  assert.deepEqual([deck.now, alone.name, alone.enabled], [{ "My Games": [1, 2, 3] }, "My Games", true]);
  // With other games in it, it stays.
  clock += 700_000;
  s.set({ Ludonimbus: [1, 90] });
  await s.settle(app);
  assert.deepEqual(s.now, { "My Games": [1, 2, 3], Ludonimbus: [1, 90] });
});

both("renamed in Ludonimbus it is the same one in Steam", async (steam) => {
  const s = steam({ RPG: [1, 2, 90] });
  const app = new App();
  await s.settle(app);
  const id = s.named("RPG")[0].id;
  app.collections = { 角色扮演: [2] };
  app.renamed = { RPG: "角色扮演" };
  // Put in at the same moment, in Steam.
  s.set({ RPG: [1, 2, 3, 90] });
  await s.settle(app);
  assert.deepEqual([s.named("角色扮演")[0].id, s.now.角色扮演, app.collections], [id, [2, 3, 90], { 角色扮演: [2, 3] }]);
  // Only the case is another.
  app.collections = { Role: [2, 3] };
  app.renamed = { RPG: "Role", 角色扮演: "Role" };
  await s.settle(app);
  app.collections = { ROLE: [2, 3] };
  app.renamed = { RPG: "ROLE", 角色扮演: "ROLE", Role: "ROLE" };
  await s.settle(app);
  assert.deepEqual([s.named("ROLE")[0].id, Object.keys(s.now)], [id, ["ROLE", "Ludonimbus"]]);
  // A new one the user then calls by an old name is another one.
  s.set({ RPG: [1] });
  await s.settle(app);
  assert.deepEqual(app.collections, { ROLE: [2, 3], RPG: [1] });
  // Renamed in Steam, and at once here: Steam's name counts.
  delete app.collections.RPG;
  app.collections.N64 = [1];
  app.renamed = { RPG: "N64" };
  s.rename("RPG", "Retro");
  await s.settle(app);
  assert.deepEqual([app.collections, s.now.Retro], [{ ROLE: [2, 3], Retro: [1] }, [1]]);
});

both("renamed while it isn't synced: still the same one", async (steam) => {
  const s = steam({ RPG: [1, 2, 90] });
  const app = new App();
  await s.settle(app);
  const id = s.named("RPG")[0].id;
  app.off = ["RPG"];
  await s.settle(app);
  Object.assign(app, { collections: { Roles: [1, 2] }, off: ["Roles"], renamed: { RPG: "Roles" } });
  await s.settle(app);
  assert.deepEqual([s.now.RPG, app.collections, app.left], [[1, 2, 90], { Roles: [1, 2] }, ["Roles"]], "no new one, and known by its name here");
  app.off = [];
  await s.settle(app);
  assert.deepEqual([s.named("Roles")[0].id, s.now, app.collections], [id, { Roles: [1, 2, 90], Ludonimbus: [1, 2, 3] }, { Roles: [1, 2] }]);
});

both("many deleted at once go in several requests", async (steam) => {
  const name = (i) => `收藏夹的名字可以很长很长很长很长很长很长很长很长很长很长很长 ${i}`;
  const s = steam(Object.fromEntries(Array.from({ length: 30 }, (_, i) => [name(i), [1 + (i % 3)]])));
  const app = new App();
  await s.settle(app);
  for (let i = 0; i < 30; i++) s.delete(name(i));
  const said = await s.run(app);
  assert.ok(said.length > 1 && said.every((d) => encodeURIComponent(JSON.stringify(d)).length <= 3600), "each fits in a request");
  assert.deepEqual([app.collections, said.flatMap((d) => d.gone ?? []).length], [{}, 30]);
});

both("another one is called so in Steam: its games go into that one", async (steam) => {
  const s = steam({ RPG: [1, 2], Action: [90] });
  const app = new App();
  await s.settle(app);
  app.collections = { Action: [1, 2] };
  app.renamed = { RPG: "Action" };
  await s.settle(app);
  assert.deepEqual(s.now, { Action: [1, 2, 90], Ludonimbus: [1, 2, 3] });
});

both("deleted in Ludonimbus it goes; with other games in it, it is no new one", async (steam) => {
  const s = steam({ RPG: [1, 2], N64: [3, 90] });
  const app = new App();
  await s.settle(app);
  app.collections = {};
  app.gone = ["RPG", "N64"];
  await s.settle(app);
  assert.deepEqual([s.now, app.collections, app.left], [{ N64: [3, 90], Ludonimbus: [1, 2, 3] }, {}, []]);
  // So is one that wasn't synced when it was deleted.
  const t = steam({ RPG: [1, 90] });
  const other = new App();
  await t.settle(other);
  other.off = ["RPG"];
  await t.settle(other);
  Object.assign(other, { collections: {}, off: [], gone: ["RPG"] });
  await t.settle(other);
  assert.deepEqual([t.now.RPG, other.collections], [[1, 90], {}]);
  // Made in Steam after that: a new one.
  s.delete("N64");
  await s.settle(app);
  s.set({ N64: [1] });
  await s.settle(app);
  assert.deepEqual([app.collections, app.gone], [{ N64: [1] }, ["RPG"]]);
});

both("deleted in Steam it goes here too, also an empty one", async (steam) => {
  const s = steam({ RPG: [1, 2], N64: [3] });
  const app = new App();
  await s.settle(app);
  app.collections.N64 = [];
  await s.settle(app);
  assert.deepEqual(s.now.N64, [], "emptied, not deleted");
  s.delete("RPG");
  s.delete("N64");
  const said = await s.run(app);
  assert.deepEqual(said.map((d) => d.gone), [["RPG", "N64"]]);
  assert.deepEqual(app.collections, {});
  // One that isn't synced, or that this device hears of late: nothing to say.
  s.set({ RPG: [1], N64: [3] });
  await s.settle(app);
  s.delete("RPG");
  s.delete("N64");
  app.off = ["RPG"];
  app.gone = ["N64"];
  delete app.collections.N64;
  assert.deepEqual(await s.run(app), []);
  assert.deepEqual(app.collections, { RPG: [1] });
});

both("favourites that aren't synced stay as they are on both sides", async (steam) => {
  const s = steam({ "★": [1, 90] });
  const app = new App({ favorite: [2] });
  await s.settle(app);
  app.favoriteOff = true;
  await s.settle(app);
  s.set({ "★": [3, 90] });
  app.favorite = [1];
  await s.settle(app);
  assert.deepEqual([s.now["★"], app.favorite], [[3, 90], [1]]);
  app.favoriteOff = false;
  await s.settle(app);
  assert.deepEqual([s.now["★"], app.favorite], [[1, 3, 90], [1, 3]]);
});

both("with an older app it syncs as before", async (steam) => {
  const s = steam({ RPG: [1, 2], Ludonimbus: [1] });
  const app = new App({ old: true, enabled: false });
  assert.deepEqual((await s.run(app)).filter((d) => d.stray), []);
  assert.deepEqual([s.now, app.collections], [{ RPG: [1, 2], Ludonimbus: [1] }, { RPG: [1, 2] }]);
  // Renamed there: known by its games.
  const id = s.named("RPG")[0].id;
  app.collections = { Roles: [1, 2] };
  await s.settle(app);
  assert.deepEqual([s.named("Roles")[0].id, s.now.RPG], [id, undefined]);
  app.enabled = true;
  await s.settle(app);
  app.enabled = false;
  await s.settle(app);
  assert.deepEqual(s.now, { Roles: [1, 2] });
});
