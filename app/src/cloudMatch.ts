// Which of the cloud's games are installed on this PC, and as what
// (docs/ui-design.md, section 3). Only the version itself counts: the saves
// the cloud has fit it as they are. That includes a recompilation that keeps
// the very files of the console's version (`SaveFormat.alike`, by the game's
// rule). A port of the same name, another emulator's game, the Xbox app's
// version of a game saved on Steam are other versions (「存档转换」), and each
// game found here stands for one of the cloud's games at most.
import type { CloudOnlyView, Found, OtherInstall } from "./api";

/** Names compared the way the scan matches them (`Found.matchKey`). */
const norm = (s: string | null | undefined) => (s ?? "").toLowerCase().replace(/[^\p{L}\p{N}]/gu, "");
const same = (a: string | null | undefined, b: string | null | undefined) => norm(a) !== "" && norm(a) === norm(b);

/**
 * Whether `scope` (`SaveFormat.scope`; a recompilation's is its program's
 * rule) is that of another version of the cloud's game that keeps the very
 * same files: a Switch game's recompilation, and the other way round.
 */
export const keepsAlike = (game: CloudOnlyView, scope: string | null | undefined) => !!scope && !!game.format.alike?.includes(scope);

/** A game Steam installed, as a result of the scan: adding it adds it as Steam's. */
export function steamGame(appid: number, name: string): Found {
  return {
    id: `steam:${appid}`,
    name,
    source: "steam",
    platform: "steam",
    notInstalled: false,
    exe: null,
    install: null,
    args: "",
    steamAccount: null,
    steamAppid: null,
    adapter: null,
    adapterName: null,
    saves: [],
    ludusaviTitle: null,
    saveFiles: 0,
    saveBytes: 0,
    saveSample: [],
    steamCloud: false,
    storeGame: true,
    storeAppid: appid,
    addedKey: null,
    registryOnly: false,
    installStore: "steam",
    matchKey: norm(name),
    wholeEmulator: false,
  };
}

/**
 * A game Steam installed here and the library doesn't have (an install
 * `steam:<app id>`), as a scan result: the quick scan doesn't list Steam's
 * games, the installs outside the library do.
 */
export function steamFound(i: OtherInstall): Found | null {
  const appid = i.id.startsWith("steam:") ? Number(i.id.slice("steam:".length)) : NaN;
  return Number.isInteger(appid) ? { ...steamGame(appid, i.name), logo: i.logo ?? undefined } : null;
}

/** The game platform a PC game found here is of; null when it is of none, or it isn't known. */
const storeOf = (f: Found): string | null => (f.storeAppid != null ? "steam" : (f.platform ?? (f.source === "xbox" || f.installStore === "xbox" ? "xbox" : null)));

/** The platforms a cloud game's saves are of: what its own save line says, else the devices that have it. */
function storesOf(game: CloudOnlyView): Set<string> {
  const out = new Set<string>();
  if (game.installedBy) return out.add(game.installedBy);
  if (game.source.kind === "xbox") out.add("xbox");
  for (const d of game.devices) {
    if (d.added && d.platform.startsWith("pc:")) out.add(d.platform.slice("pc:".length));
  }
  return out;
}

/** A PC game of any store: the kind of which one game can have several versions with saves of their own. */
const isPc = (g: CloudOnlyView) => !["emulator", "console", "recomp"].includes(g.source.kind);

/** The cloud's other PC versions of the same game. */
const versionsBeside = (game: CloudOnlyView, games: CloudOnlyView[]) =>
  isPc(game) ? games.filter((o) => o !== game && isPc(o) && (o.family === game.family || same(o.ludusaviTitle, game.ludusaviTitle) || same(o.name, game.name))) : [];

/**
 * How well the game `f` found here is the cloud's `game`: the smaller the
 * better, null when it is another game or another version of it. `family`:
 * the game `f` is a version of, when that is known. `beside`: the cloud's
 * other versions of the same game.
 */
function fit(game: CloudOnlyView, f: Found, family: string | null, beside: CloudOnlyView[]): number | null {
  if (f.registryOnly || f.addedKey) return null;
  // Managed here before, under this very key or on this card.
  if (f.wrappedKey === game.key || f.record === game.key) return 0;
  // One that can be started here first; saves of a game that is gone last.
  const later = (f.exe || f.storeAppid != null ? 0 : 1) + (f.notInstalled ? 4 : 0);
  const saves = f.saves.join("|") === game.saves.join("|");
  // After the version itself.
  if (keepsAlike(game, f.adapter)) return 2 + later;
  switch (game.source.kind) {
    case "emulator":
      return game.adapter === f.adapter && saves ? 1 + later : null;
    case "console":
      // A Switch's own card: an emulator's game, when a device of the user plays it there on that card.
      return saves && f.saves.length > 0 && game.devices.some((d) => d.added && d.platform === `emu:${f.adapter}`) ? 1 + later : null;
    case "recomp":
      return game.adapter === f.adapter ? 1 + later : null;
    default: {
      if (f.adapter || f.emulator) return null;
      const title = same(game.ludusaviTitle, f.ludusaviTitle) || (!!family && family === game.family);
      if (!title && !same(game.name, f.name)) return null;
      const stores = storesOf(game);
      const store = storeOf(f);
      // The Xbox app keeps saves in containers of its own.
      const xbox = stores.has("xbox");
      if (stores.size > 0 && (store === "xbox" ? !xbox : xbox && stores.size === 1)) return null;
      // Another version of it could be this one just as well: not guessed, the user says which.
      const alike = beside.some((o) => {
        const theirs = storesOf(o);
        return stores.size === 0 || theirs.size === 0 || theirs.has("xbox") === xbox;
      });
      if (alike && !(store && stores.has(store))) return null;
      return (store && stores.has(store) ? 1 : stores.size === 0 ? 2 : 3) + (title ? 0 : 0.5) + later;
    }
  }
}

/**
 * The cloud's games that are on this PC, by their key: each with the game
 * found here it is. `installs`: the versions installed outside the library
 * (Steam's games aren't the scan's).
 */
export function matchCloud(games: CloudOnlyView[], found: Found[], installs: OtherInstall[] = []): Map<string, Found> {
  const all = [...found];
  const families = new Map<Found, string | null>();
  for (const i of installs) {
    if (i.store !== "steam") continue;
    const s = steamFound(i);
    if (!s) continue;
    const at = all.find((f) => f.storeAppid === s.storeAppid);
    if (!at) all.push(s);
    families.set(at ?? s, i.family);
  }
  const pairs: { rank: number; game: CloudOnlyView; found: Found }[] = [];
  for (const game of games) {
    const beside = versionsBeside(game, games);
    for (const f of all) {
      const rank = fit(game, f, families.get(f) ?? null, beside);
      if (rank !== null) pairs.push({ rank, game, found: f });
    }
  }
  // The best pairs first (equal ones in the order given).
  pairs.sort((a, b) => a.rank - b.rank);
  const out = new Map<string, Found>();
  const taken = new Set<string>();
  const programOf = (f: Found) => (f.exe ? `${f.exe.replace(/\//g, "\\").toLowerCase()}|${f.args.trim()}` : f.id);
  for (const p of pairs) {
    const program = programOf(p.found);
    if (out.has(p.game.key) || taken.has(program)) continue;
    out.set(p.game.key, p.found);
    taken.add(program);
  }
  return out;
}
