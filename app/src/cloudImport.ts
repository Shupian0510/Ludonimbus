// Bringing a game the cloud has onto this PC (docs/ui-design.md, section 3):
// the game joins the library, and the cloud's saves are written where it
// keeps them when they can simply replace what is here (none yet, or an
// older version). A game that already has other progress here is added and
// left for its page to compare, nothing written. Shared by the grey card's
// 「导入」, the library's list of games found here and the cloud game's page.
import { useEffect, useMemo, useState } from "react";
import { withActivity } from "./activity";
import { api, type CloudOnlyView, type Found, type OtherInstall, type Overview, seenOf } from "./api";
import { matchOf, takeable } from "./components/Onboarding";
import { msg } from "./i18n";

/**
 * The cloud's saves of `game` fit the game `found` as they are: both PC
 * games (any store, a recomp), or the same emulator. The Switch's own saves
 * and another emulator's need 「存档转换」 instead.
 */
export function sameFormat(game: CloudOnlyView, found: Found): boolean {
  const kind = game.source.kind;
  if (kind === "console") return false;
  if (kind === "emulator") return found.source === "emulator" && !!game.adapter && found.adapter === game.adapter;
  return found.source !== "emulator";
}

/**
 * A game Steam installed here and the library doesn't have (an install
 * `steam:<app id>`), as the scan result `addMatch` adds as Steam's own game:
 * the quick scan doesn't list Steam's games, the installs outside the library do.
 */
export function steamFound(i: OtherInstall): Found | null {
  const appid = i.id.startsWith("steam:") ? Number(i.id.slice("steam:".length)) : NaN;
  return Number.isInteger(appid) ? { ...steamGame(appid, i.name), logo: i.logo ?? undefined } : null;
}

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
    matchKey: name.toLowerCase().replace(/[^\p{L}\p{N}]/gu, ""),
    wholeEmulator: false,
  };
}

/** Add the cloud's `game` as the game found here: Steam's own game as Steam's, a Steam shortcut keeping its shortcut, else with its program. */
export function addMatch(game: CloudOnlyView, match: Found | null, exe: string | null = null): Promise<string> {
  if (match) {
    // A game Steam installed is added as Steam's (its saves stay Steam Cloud's).
    if (match.storeAppid != null) return api.addFound(match);
    if (match.steamAccount && match.steamAppid != null) return api.addFromCloud(game.key, match.steamAccount, match.steamAppid, null);
    return api.addFromCloud(game.key, null, null, match.exe ?? null);
  }
  return api.addFromCloud(game.key, null, null, exe);
}

/**
 * Add the cloud's `game` (`add`), then take the cloud's saves if they can
 * simply replace the ones here. `restored`: they were written.
 */
export async function restoreFromCloud(game: CloudOnlyView, add: () => Promise<string>): Promise<{ key: string; restored: boolean }> {
  let restored = false;
  const key = await withActivity(msg().hub.activity.restoring, { detail: game.name, keys: [game.key] }, async (a) => {
    const k = await add();
    a.step(0, game.name, [game.key, k]);
    const check = await api.check(k).catch(() => undefined);
    if (takeable(check)) {
      const o = await api.sync(k, "cloud", seenOf(check));
      restored = o.kind === "pulled" || o.kind === "upToDate";
    }
    return k;
  });
  forgetScan();
  return { key, restored };
}

// ---------------------------------------------------------------- found here

/** The last quick scan while the app runs: the library asks again after a minute, or when told the games changed. */
let scanned: { at: number; found: Found[] } | null = null;
let scanning: Promise<Found[]> | null = null;

/** The quick scan of this PC (the platforms' own records: fast), shared while one runs. */
export function quickScan(): Promise<Found[]> {
  if (scanned && Date.now() - scanned.at < 60_000) return Promise.resolve(scanned.found);
  scanning ??= api.scanQuick().then(
    (found) => {
      scanned = { at: Date.now(), found };
      scanning = null;
      return found;
    },
    (e) => {
      scanning = null;
      throw e;
    },
  );
  return scanning;
}

/** Games were added or removed: the next look scans again. */
export function forgetScan() {
  scanned = null;
}

/** A game the cloud has that is installed here: the game found, and whether the cloud's saves fit it as they are. */
export interface CloudMatch {
  game: CloudOnlyView;
  found: Found;
  same: boolean;
}

/**
 * The cloud's games that are installed on this PC, by their key (quick scan,
 * matched as the first-run guide does; a game Steam installed, by the
 * installs outside the library that are a version of it, the Steam one
 * first when the cloud's saves are Steam's).
 */
export function useCloudMatches(overview: Overview): Map<string, CloudMatch> {
  const sig = overview.cloudOnly.map((g) => g.key).join("\n");
  const [found, setFound] = useState<Found[] | null>(() => scanned?.found ?? null);
  const [installs, setInstalls] = useState<OtherInstall[]>([]);
  useEffect(() => {
    if (!sig) return;
    let live = true;
    quickScan().then(
      (f) => live && setFound(f),
      () => undefined,
    );
    api.otherInstalls(null).then(
      (l) => live && setInstalls(l),
      () => undefined,
    );
    return () => void (live = false);
  }, [sig, overview.games.length]);
  return useMemo(() => {
    const out = new Map<string, CloudMatch>();
    if (!found) return out;
    const free = found.filter((f) => !f.addedKey && !f.notInstalled);
    for (const game of overview.cloudOnly) {
      const i = installs.find((x) => x.store === "steam" && x.family === game.family);
      const steam = i ? steamFound(i) : null;
      const f = (game.installedBy === "steam" ? steam : null) ?? matchOf(game, free) ?? steam;
      if (f) out.set(game.key, { game, found: f, same: sameFormat(game, f) });
    }
    return out;
  }, [found, installs, overview.cloudOnly]);
}

const OFFERED = "ln.cloudOffered";

/** The cloud games whose being installed here was already said (the library's line names each once). */
export function offeredKeys(): Set<string> {
  try {
    const v = JSON.parse(localStorage.getItem(OFFERED) ?? "[]");
    return new Set(Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : []);
  } catch {
    return new Set();
  }
}

export function markOffered(keys: string[]) {
  try {
    const all = offeredKeys();
    for (const k of keys) all.add(k);
    localStorage.setItem(OFFERED, JSON.stringify([...all]));
  } catch {
    /* ignore */
  }
}
