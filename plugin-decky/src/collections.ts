// The library's collections and Steam's (local API 8, docs/steam-plugin.md,
// 「收藏夹」). The Millennium plugin has the same file
// (frontend/collections.ts): change both.
//
//   - ★ Favorites with Steam's favourites, each collection of the user's
//     with Steam's collection of the same name, and one collection in Steam
//     (named in Ludonimbus, 「Ludonimbus」 at first) that holds every game of
//     the library. Only the library's games are touched: Steam's other
//     games, its own collections and its dynamic ones are left alone.
//   - Every few seconds: send what changed in Steam since the last sync (the
//     first time, everything Steam has, so a first sync only ever adds), hear
//     how Steam should be, then change in Steam only what differs. A change
//     made on both sides at once goes Steam's way. What both sides agreed on
//     is kept per account in this page's localStorage: a game leaves a
//     collection on one side only when both had it there before.
//   - Steam loads its collections a while after it starts, and until then it
//     says every game is a favourite: nothing is read before they are there
//     and have stayed the same for one look more.
//   - Saving a new collection makes Steam delete any other of the same name
//     (as Steam compares names): one that exists is used instead, never a
//     second one made.
//   - Steam not answering in time, or the app not taking a change, ends the
//     sync; the next one waits longer (up to 10 minutes) and the app logs why.

/** POST /v1/steam/plugin/collections with this query: the answer, or null without one. */
export type Send = (query: string) => Promise<Record<string, unknown> | null>;

/** How Steam should be, from the app. */
interface Want {
  enabled: boolean;
  /** The library's collection's name. */
  name: string;
  /** Every game of the library in this account's Steam: the library's collection holds these. */
  apps: number[];
  /** The ones with a card in the cloud: only they can be on ★ Favorites or in a collection. */
  cards: number[];
  favorite: number[];
  collections: Map<string, number[]>;
}

/** What both sides agreed on at the last sync. */
interface Base {
  v: 1;
  /** The library's collection in Steam: its id, its name then, the library's games in it. */
  ludoId: string | null;
  ludoName: string | null;
  ludoApps: number[];
  /** Taken out of the library's collection in Steam: not put back. */
  excluded: number[];
  favorite: number[];
  /** Each collection of the user's, by Steam's id: its name then, the games both had in it. */
  cols: Record<string, { name: string; apps: number[] }>;
}

interface Diff {
  add: [string, number][];
  remove: [string, number][];
  rename: [string, string][];
  name?: string;
  deleted?: boolean;
}

/** One of Steam's collections, as far as this needs it (Steam's CCollection). */
interface Collection {
  id: string;
  displayName: string;
  bIsDynamic?: boolean;
  bIsEditable?: boolean;
  apps?: { size: number; keys(): Iterable<number> };
  allApps?: Array<{ appid: number }>;
  AsDragDropCollection?: () => Collection | null;
  AddApps?: (apps: unknown[]) => void;
  RemoveApps?: (apps: unknown[]) => void;
  Save?: () => Promise<unknown>;
  Delete?: () => Promise<unknown>;
}

const EVERY_MS = 5000;
/** Looks at Steam's collections before syncing anyway, when they keep changing (a dynamic one). */
const SETTLE_LOOKS = 6;
const WAIT_MIN_MS = 30_000;
const WAIT_MAX_MS = 600_000;
/** How long Steam has to save a collection. */
const STEAM_MS = 5000;
/** Most characters of one diff in a query (the Millennium backend takes 6000 in all). */
const PART = 3600;
/** A collection's name as the app takes it (shelf::valid), and the library's. */
const NAME_MAX = 40;
const LUDO_MAX = 64;

const store = (): any => (window as any).collectionStore;
const appStore = (): any => (window as any).appStore;

/** Steam's collection API is there (its collections may still be loading). */
export function canCollections(): boolean {
  const s = store();
  return !!s && typeof s.NewUnsavedCollection === "function" && typeof s.GetCollection === "function" && typeof appStore()?.GetAppOverviewByAppID === "function";
}

/** Steam's collections as it keeps them, once loaded (its favourites and hidden ones are there). */
function stored(): Map<string, Collection> | null {
  const m = store()?.collectionsFromStorage;
  return m && typeof m.get === "function" && typeof m.values === "function" && m.has?.("favorite") && m.has?.("hidden") ? m : null;
}

const enc = (v: string) => encodeURIComponent(v).replace(/[!'()*]/g, (c) => `%${c.charCodeAt(0).toString(16).toUpperCase()}`);
const uniq = (xs: Iterable<unknown>): number[] =>
  [...new Set([...xs].map(Number))].filter((n) => Number.isFinite(n) && n > 0).sort((a, b) => a - b);
const own = <T>(o: Record<string, T>, k: string): T | undefined => (Object.prototype.hasOwnProperty.call(o, k) ? o[k] : undefined);
const why = (e: unknown) => String(e instanceof Error ? e.message : e).slice(0, 200);

/** A name as the app takes it: no control characters, trimmed, at most `max` characters. */
function norm(name: unknown, max = NAME_MAX): string {
  const s = String(name ?? "")
    .replace(/[\u0000-\u001f\u007f-\u009f]/g, "")
    .trim();
  return [...s].slice(0, max).join("").trim();
}

function within<T>(p: Promise<T> | T, ms: number, what: string): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const timer = window.setTimeout(() => reject(new Error(`${what}: no answer in ${ms / 1000} s`)), ms);
    Promise.resolve(p).then(
      (v) => {
        window.clearTimeout(timer);
        resolve(v);
      },
      (e) => {
        window.clearTimeout(timer);
        reject(e);
      },
    );
  });
}

/** The games in a collection, by app id. */
function ids(c: Collection): number[] {
  const a = c.apps;
  if (a && typeof a.keys === "function") return uniq(a.keys());
  return uniq((c.allApps ?? []).map((o) => o.appid));
}

const size = (c: Collection) => (typeof c.apps?.size === "number" ? c.apps.size : (c.allApps ?? []).length);

/** The user's own collections: not Steam's, not dynamic, editable, with a name. */
function userCollections(): Collection[] {
  const s = store();
  const m = stored();
  if (!m) return [];
  return [...m.values()].filter(
    (c) =>
      !!c &&
      typeof c.id === "string" &&
      !s.BIsSystemCollectionId?.(c.id) &&
      !s.BIsPartnerCollectionId?.(c.id) &&
      !c.bIsDynamic &&
      c.bIsEditable !== false &&
      !!c.AsDragDropCollection?.() &&
      norm(c.displayName, LUDO_MAX) !== "",
  );
}

/** Steam's collections that Steam takes to have this name (it compares names its own way). */
function sameName(name: string): Collection[] {
  try {
    const found = store()?.GetUserCollectionsByName?.(name);
    if (Array.isArray(found)) return found;
  } catch {
    /* compared here instead */
  }
  const lower = name.toLocaleLowerCase();
  return [...(stored()?.values() ?? [])].filter((c) => String(c.displayName ?? "").toLocaleLowerCase() === lower);
}

/** Put games into a collection: the ones Steam knows. Says whether it changed anything. */
function put(c: Collection, appids: number[]): boolean {
  const list = appids.map((a) => appStore()?.GetAppOverviewByAppID(a)).filter(Boolean);
  if (!list.length) return false;
  (c.AsDragDropCollection?.() ?? c).AddApps?.(list);
  return true;
}

/** Take games out of a collection, with Steam's own objects of them where it has them. */
function take(c: Collection, appids: number[]): boolean {
  if (!appids.length) return false;
  const wanted = new Set(appids);
  const held = (c.allApps ?? []).filter((o) => wanted.has(Number(o.appid)));
  const seen = new Set(held.map((o) => Number(o.appid)));
  (c.AsDragDropCollection?.() ?? c).RemoveApps?.([...held, ...appids.filter((a) => !seen.has(a)).map((appid) => ({ appid }))]);
  return true;
}

async function save(c: Collection): Promise<void> {
  if (typeof c.Save === "function") await within(c.Save(), STEAM_MS, `saving collection "${c.displayName}"`);
}

/** Rename a collection in Steam (its name is a setter). Says whether it could. */
function rename(c: Collection, name: string): boolean {
  try {
    (c as { displayName: string }).displayName = name;
    return c.displayName === name;
  } catch {
    return false;
  }
}

/** A new collection with these games; none when Steam has one of that name already (saving would delete it) or keeps the name for its own. */
async function create(name: string, appids: number[]): Promise<Collection | null> {
  const s = store();
  if (s.BIsSystemCollectionName?.(name) || sameName(name).length) return null;
  const list = appids.map((a) => appStore()?.GetAppOverviewByAppID(a)).filter(Boolean);
  if (!list.length) return null;
  const made = s.NewUnsavedCollection(name, null, list) as Collection;
  await save(made);
  return (s.GetCollection(made.id) as Collection | null) ?? made;
}

function baseKey(account: string): string {
  return `ludonimbus.collections.${account}`;
}

function loadBase(account: string): Base | null {
  try {
    const v = JSON.parse(window.localStorage.getItem(baseKey(account)) ?? "null");
    return v && v.v === 1 && v.cols && typeof v.cols === "object" ? (v as Base) : null;
  } catch {
    return null;
  }
}

function saveBase(account: string, base: Base): void {
  try {
    const text = JSON.stringify(base);
    if (window.localStorage.getItem(baseKey(account)) !== text) window.localStorage.setItem(baseKey(account), text);
  } catch {
    /* not kept: the next sync is a first one, which only adds */
  }
}

function wanted(w: any): Want | null {
  if (!w || !Array.isArray(w.apps)) return null;
  const nums = (x: unknown) => (Array.isArray(x) ? uniq(x) : []);
  const collections = new Map<string, number[]>();
  for (const [k, v] of Object.entries(w.collections ?? {})) collections.set(k, nums(v));
  return { enabled: !!w.enabled, name: norm(w.name, LUDO_MAX), apps: nums(w.apps), cards: nums(w.cards), favorite: nums(w.favorite), collections };
}

/** The library's collection: the one synced before, else (while it's wanted) Steam's of that name. */
function findLudo(base: Base | null, want: Want, cols: Collection[]): Collection | null {
  if (base?.ludoId) return cols.find((c) => c.id === base.ludoId) ?? null;
  if (!want.enabled || !want.name) return null;
  const same = sameName(want.name);
  return cols.find((c) => norm(c.displayName, LUDO_MAX) === want.name) ?? cols.find((c) => same.includes(c)) ?? null;
}

/** Steam now, for the library's games with a card (`lib`). */
interface Now {
  ludo: Collection | null;
  favorite: number[];
  cols: Array<{ c: Collection; name: string; apps: number[] }>;
}

function readSteam(base: Base | null, want: Want, lib: Set<number>): Now {
  const all = userCollections();
  const ludo = findLudo(base, want, all);
  const fav = stored()?.get("favorite");
  return {
    ludo,
    favorite: fav ? ids(fav).filter((a) => lib.has(a)) : [],
    cols: all
      .filter((c) => c !== ludo && norm(c.displayName) !== "")
      .map((c) => ({ c, name: norm(c.displayName), apps: ids(c).filter((a) => lib.has(a)) })),
  };
}

/** What changed in Steam since `base`; without one, everything Steam has. */
function diffOf(now: Now, base: Base | null, want: Want, lib: Set<number>): Diff {
  const d: Diff = { add: [], remove: [], rename: [] };
  const col = (name: string) => `col:${name}`;
  if (!base) {
    for (const a of now.favorite) d.add.push(["favorite", a]);
    for (const { name, apps } of now.cols) for (const a of apps) d.add.push([col(name), a]);
    return d;
  }
  const favWas = new Set(base.favorite);
  const favNow = new Set(now.favorite);
  for (const a of now.favorite) if (!favWas.has(a)) d.add.push(["favorite", a]);
  for (const a of base.favorite) if (lib.has(a) && !favNow.has(a)) d.remove.push(["favorite", a]);
  for (const { c, name, apps } of now.cols) {
    const was = own(base.cols, c.id);
    if (!was) {
      for (const a of apps) d.add.push([col(name), a]);
      continue;
    }
    const had = was.apps.filter((a) => lib.has(a));
    if (was.name !== name && had.length) d.rename.push([col(was.name), col(name)]);
    for (const a of apps) if (!had.includes(a)) d.add.push([col(name), a]);
    for (const a of had) if (!apps.includes(a)) d.remove.push([col(name), a]);
  }
  // Deleted in Steam: its games leave the collection here too.
  const here = new Set(now.cols.map((x) => x.c.id));
  for (const [id, was] of Object.entries(base.cols)) {
    if (here.has(id) || id === now.ludo?.id) continue;
    for (const a of was.apps) if (lib.has(a)) d.remove.push([col(was.name), a]);
  }
  if (want.enabled && base.ludoId && !now.ludo) d.deleted = true;
  else if (now.ludo && base.ludoName) {
    const n = norm(now.ludo.displayName, LUDO_MAX);
    if (n && n !== base.ludoName) d.name = n;
  }
  return d;
}

/** A diff in parts that each fit in a query; renames first. */
function parts(d: Diff): Diff[] {
  if (!d.add.length && !d.remove.length && !d.rename.length && d.name === undefined && !d.deleted) return [];
  const fresh = (): Diff => ({ add: [], remove: [], rename: [] });
  const out: Diff[] = [];
  let cur: Diff = { ...fresh(), name: d.name, deleted: d.deleted || undefined };
  const count = (x: Diff) => x.add.length + x.remove.length + x.rename.length;
  const push = (list: (x: Diff) => unknown[], item: unknown) => {
    list(cur).push(item);
    if (enc(JSON.stringify(cur)).length > PART && count(cur) > 1) {
      list(cur).pop();
      out.push(cur);
      cur = fresh();
      list(cur).push(item);
    }
  };
  for (const r of d.rename) push((x) => x.rename, r);
  for (const p of d.add) push((x) => x.add, p);
  for (const p of d.remove) push((x) => x.remove, p);
  out.push(cur);
  return out;
}

export class CollectionSync {
  private busy = false;
  private next = 0;
  private wait = 0;
  /** The account synced last: the one the app said (the plugin may not read Steam's). */
  private account = "";
  /** Steam's collections are loaded and stayed the same for one look more. */
  private settled = false;
  private looks = 0;
  private seen = "";
  /** What went wrong last time, for the app's log (sent once). */
  private error = "";
  /**
   * How the sync stands, sent with every poll (`cs`) and logged by the app
   * when it changes: `noapi` (Steam has no collection API), `wait` (its
   * collections aren't loaded or keep changing), `more` (the app writes the
   * rest next time), `ok`, `err:<why>`.
   */
  state = "";

  /**
   * On every poll of the app: syncs in the background when it's time, one at
   * a time. `account` is the one the plugin read from Steam, `""` when it
   * couldn't: the app then goes by the account it knows this plugin run by.
   */
  tick(account: string, session: string, send: Send): void {
    if (!canCollections()) {
      this.state = "noapi";
      return;
    }
    if (this.busy || Date.now() < this.next) return;
    if (account && this.account && account !== this.account) {
      // Another account signed in: its collections, looked at anew.
      this.account = "";
      this.settled = false;
      this.looks = 0;
      this.seen = "";
      this.wait = 0;
    }
    if (!this.settled) {
      this.next = Date.now() + EVERY_MS;
      const m = stored();
      const sig = m
        ? [...m.values()]
            .map((c) => `${c.id}:${size(c)}`)
            .sort()
            .join(",")
        : "";
      this.looks = sig ? this.looks + 1 : 0;
      if (!sig || (sig !== this.seen && this.looks < SETTLE_LOOKS)) {
        this.seen = sig;
        this.state = "wait";
        return;
      }
      this.settled = true;
    }
    this.busy = true;
    this.sync(account, session, send)
      .then((done) => {
        this.wait = 0;
        this.state = done ? "ok" : "more";
      })
      .catch((e) => {
        this.error = why(e);
        this.state = `err:${this.error}`;
        this.wait = Math.min(Math.max(this.wait * 2, WAIT_MIN_MS), WAIT_MAX_MS);
        console.warn("[Ludonimbus] collections:", e);
      })
      .finally(() => {
        this.next = Date.now() + Math.max(EVERY_MS, this.wait);
        this.busy = false;
      });
  }

  private async ask(account: string, session: string, send: Send, d: Diff | null): Promise<{ want: Want; more: boolean; account: string }> {
    let q = `session=${enc(session)}`;
    if (account) q += `&account=${enc(account)}`;
    if (d) q += `&d=${enc(JSON.stringify(d))}`;
    if (this.error) q += `&error=${enc(this.error)}`;
    const reply = await send(q);
    const want = wanted(reply?.want);
    if (!want) throw new Error(`no answer from Ludonimbus (${String(reply?.detail ?? reply?.error ?? "none")})`);
    this.error = "";
    return { want, more: reply?.more === true, account: typeof reply?.account === "string" ? reply.account : "" };
  }

  /** One sync. `false`: the app is slow to write Steam's changes, the rest goes next time and Steam waits. */
  private async sync(read: string, session: string, send: Send): Promise<boolean> {
    const first = await this.ask(read, session, send, null);
    let want = first.want;
    const account = first.account || read;
    if (!account) throw new Error("no Steam account known");
    this.account = account;
    const base = loadBase(account);
    const lib = new Set(want.cards);
    // Steam's changes first: they win a change made on both sides at once.
    for (const part of parts(diffOf(readSteam(base, want, lib), base, want, lib))) {
      const r = await this.ask(account, session, send, part);
      want = r.want;
      if (r.more) return false;
    }
    await this.write(want, base, account);
    return true;
  }

  /** Change in Steam only what differs from `want`, then keep what both agree on. */
  private async write(want: Want, base: Base | null, account: string): Promise<void> {
    const lib = new Set(want.cards);
    const all = new Set(want.apps);
    const favWant = new Set(want.favorite);

    // ★ Favorites.
    const fav = stored()?.get("favorite");
    if (fav) {
      const have = ids(fav).filter((a) => lib.has(a));
      const add = want.favorite.filter((a) => lib.has(a) && !have.includes(a));
      const drop = have.filter((a) => !favWant.has(a) && !!base?.favorite.includes(a));
      if ([put(fav, add), take(fav, drop)].some(Boolean)) await save(fav);
    }

    // The user's collections, by name.
    const found = userCollections();
    let ludo = findLudo(base, want, found);
    const cols = found.filter((c) => c !== ludo);
    const used = new Set<string>();
    const match = new Map<string, Collection>();
    const names = [...want.collections.keys()].sort();
    const games = (name: string) => (want.collections.get(name) ?? []).filter((a) => lib.has(a));
    const claim = (name: string, c: Collection | undefined) => {
      if (!c) return;
      match.set(name, c);
      used.add(c.id);
    };
    for (const name of names) claim(name, cols.find((c) => !used.has(c.id) && norm(c.displayName) === name));
    // Renamed in Ludonimbus: the collection both had with these games, whose old name is gone.
    if (base) {
      const before = base.cols;
      for (const name of names) {
        const key = games(name).join();
        if (match.has(name) || !key || sameName(name).length) continue;
        const c = cols.find((x) => {
          const was = own(before, x.id);
          return !used.has(x.id) && !!was && !want.collections.has(was.name) && was.apps.filter((a) => lib.has(a)).join() === key;
        });
        if (c && rename(c, name)) {
          await save(c);
          claim(name, c);
        }
      }
    }
    for (const name of names) if (!match.has(name)) claim(name, sameName(name).find((c) => cols.includes(c) && !used.has(c.id)));
    for (const name of names) {
      const list = games(name);
      const c = match.get(name);
      if (!c) {
        const made = list.length ? await create(name, list) : null;
        if (made) used.add(made.id);
        continue;
      }
      const have = ids(c).filter((a) => lib.has(a));
      const was = base ? own(base.cols, c.id) : undefined;
      const add = list.filter((a) => !have.includes(a));
      const drop = was && was.name === name ? have.filter((a) => !list.includes(a) && was.apps.includes(a)) : [];
      if ([put(c, add), take(c, drop)].some(Boolean)) await save(c);
    }
    // Gone from Ludonimbus: the library's games leave it in Steam, and it goes once empty.
    for (const c of cols) {
      const was = base ? own(base.cols, c.id) : undefined;
      if (used.has(c.id) || !was || want.collections.has(was.name)) continue;
      if (!take(c, ids(c).filter((a) => lib.has(a) && was.apps.includes(a)))) continue;
      if (size(c) === 0 && typeof c.Delete === "function") await within(c.Delete(), STEAM_MS, `deleting collection "${was.name}"`);
      else await save(c);
    }

    // The library's collection.
    const excluded = new Set(base?.excluded ?? []);
    if (want.enabled && want.name) {
      if (ludo) {
        const have = new Set(ids(ludo));
        // Taken out in Steam since: left out from now on; put back there: in again.
        for (const a of base?.ludoApps ?? []) if (all.has(a) && !have.has(a)) excluded.add(a);
        for (const a of have) excluded.delete(a);
      }
      const target = want.apps.filter((a) => !excluded.has(a));
      if (!ludo && target.length) ludo = await create(want.name, target);
      if (ludo) {
        const it = ludo;
        let changed = false;
        if (norm(it.displayName, LUDO_MAX) !== want.name && !sameName(want.name).some((c) => c !== it)) changed = rename(it, want.name);
        const have = new Set(ids(it));
        changed = put(it, target.filter((a) => !have.has(a))) || changed;
        // Games no longer in the library leave it.
        changed = take(it, [...have].filter((a) => !all.has(a) && !!base?.ludoApps.includes(a))) || changed;
        if (changed) await save(it);
      }
    } else {
      // Turned off in Ludonimbus: the library's collection goes from Steam (the games stay).
      if (ludo && base?.ludoId === ludo.id && typeof ludo.Delete === "function") await within(ludo.Delete(), STEAM_MS, "deleting the library collection");
      ludo = null;
      excluded.clear();
    }

    // What both agree on now.
    const favNow = stored()?.get("favorite");
    const next: Base = {
      v: 1,
      ludoId: ludo?.id ?? null,
      ludoName: ludo ? norm(ludo.displayName, LUDO_MAX) : null,
      ludoApps: ludo ? ids(ludo).filter((a) => all.has(a)) : [],
      excluded: uniq(excluded),
      favorite: favNow ? ids(favNow).filter((a) => lib.has(a) && favWant.has(a)) : [],
      cols: {},
    };
    for (const c of userCollections()) {
      const name = norm(c.displayName);
      if (c.id === next.ludoId || !name) continue;
      const w = new Set(want.collections.get(name) ?? []);
      next.cols[c.id] = { name, apps: ids(c).filter((a) => lib.has(a) && w.has(a)) };
    }
    saveBase(account, next);
  }
}
