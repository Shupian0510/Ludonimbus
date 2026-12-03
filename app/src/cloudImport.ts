// The cloud's games that are installed on this PC (docs/ui-design.md,
// section 3): found by the quick scan, matched (cloudMatch.ts), offered once
// in the library and then on their grey cards. Bringing them here is
// importRun.ts.
import { useEffect, useMemo, useState } from "react";
import { api, type CloudOnlyView, type Found, type OtherInstall, type Overview } from "./api";
import { matchCloud } from "./cloudMatch";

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

/** The cloud's games that are installed on this PC, by their key: looked up now, once (the library keeps its own up to date, [`useCloudMatches`]). */
export async function findHere(games: CloudOnlyView[]): Promise<Map<string, Found>> {
  // The games Steam installed aren't the scan's.
  const [found, installs] = await Promise.all([quickScan().catch(() => []), api.otherInstalls(null).catch(() => [])]);
  return matchCloud(
    games,
    found.filter((f) => !f.notInstalled),
    installs,
  );
}

/** A game the cloud has that is installed here, and the game found here it is. */
export interface CloudMatch {
  game: CloudOnlyView;
  found: Found;
}

/**
 * The cloud's games that are installed on this PC, by their key: from the
 * quick scan, and the games Steam installed that the library doesn't have.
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
    const matched = matchCloud(
      overview.cloudOnly,
      found.filter((f) => !f.notInstalled),
      installs,
    );
    for (const game of overview.cloudOnly) {
      const f = matched.get(game.key);
      if (f) out.set(game.key, { game, found: f });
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
