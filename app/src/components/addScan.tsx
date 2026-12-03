// The scans of this device behind "Add game": the quick scan (Steam
// shortcuts, the game platforms' games, emulator games…), Ludusavi's (slow,
// once while the app runs) and folders the user scans, merged into one list
// and grouped. Shared by the "Game platforms" and "Scan folders" tabs and
// the first-run guide (Onboarding.tsx).
import { useCallback, useMemo, useRef, useState } from "react";
import { api, errorText, Found, Overview } from "../api";
import { msg, useT } from "../i18n";
import { sceneIs } from "../scene";
import { AddToSteam, SteamCandidate } from "./AddToSteam";
import { FinderGame, SaveFinder } from "./SaveFinder";
import { Button, Icon, useUi } from "./ui";

/** Ludusavi's full scan is slow; keep its result while the app runs. */
let ludusaviCache: Found[] | null = null;

/** Ludusavi's scan, once while the app runs (the first-run guide and this tab share it). */
export async function scanLudusaviOnce(): Promise<Found[]> {
  ludusaviCache ??= await api.scanLudusavi();
  return ludusaviCache;
}

const normExe = (p: string | null) => (p ? p.replace(/\//g, "\\").toLowerCase() : null);

/**
 * One list from all scans: a game started the same way (exe and launch
 * options) once, one emulator game (same rule and saves) once, and a
 * Ludusavi hit folded into the platform / folder entry of the same game (it
 * knows the saves, the other knows the exe).
 */
export function mergeFound(lists: Found[][], ludusavi: Found[]): Found[] {
  const out: Found[] = [];
  const runs = new Map<string, Found>();
  const rules = new Map<string, Found>();
  for (const list of lists) {
    for (const f of list) {
      const exe = normExe(f.exe);
      const run = exe ? `${exe}|${f.args.trim()}` : null;
      const rule = f.adapter && f.saves?.length ? `${f.adapter}|${f.saves.join("|")}` : null;
      const prev = (run && runs.get(run)) || (rule && rules.get(rule));
      if (prev) {
        // Found by its folder too, which told its title.
        if (!prev.adapter && !prev.saves?.length) prev.ludusaviTitle = prev.ludusaviTitle ?? f.ludusaviTitle;
        // Found in an emulator's data folder, then again with the emulator's exe: keep how to start it.
        if (!prev.exe && f.exe) {
          Object.assign(prev, { exe: f.exe, install: f.install, args: f.args });
          runs.set(run!, prev);
        }
        continue;
      }
      const copy = { ...f };
      out.push(copy);
      if (run) runs.set(run, copy);
      if (rule) rules.set(rule, copy);
    }
  }
  for (const l of ludusavi) {
    const title = l.ludusaviTitle?.toLowerCase();
    const exe = normExe(l.exe);
    const m = out.find(
      (f) => f.source !== "ludusavi" && ((exe && normExe(f.exe) === exe) || (title && f.ludusaviTitle?.toLowerCase() === title) || f.matchKey === l.matchKey),
    );
    if (!m) {
      out.push({ ...l });
      continue;
    }
    if (!m.adapter) m.ludusaviTitle = m.ludusaviTitle ?? l.ludusaviTitle;
    m.saveFiles = l.saveFiles;
    m.saveBytes = l.saveBytes;
    m.saveSample = l.saveSample;
    m.addedKey = m.addedKey ?? l.addedKey;
    // Found installed by a platform through its saves (a shortcut to it, a game in a folder).
    if (!m.platform && l.platform && !l.notInstalled) m.platform = l.platform;
  }
  return out;
}

export type Group = "ready" | "needs" | "cloud" | "registry" | "added" | "steam" | "leftover";

export function groupOf(f: Found, library: Set<string>): Group {
  if (f.addedKey && library.has(f.addedKey)) return "added";
  // Games Steam installed: the Steam list.
  if (f.storeGame || f.storeAppid != null) return "steam";
  // Saves a game that isn't installed left behind: never among the games to add directly.
  if (f.notInstalled) return "leftover";
  if (f.registryOnly && !f.adapter) return "registry";
  if (f.steamCloud) return "cloud";
  if (f.adapter || f.ludusaviTitle || f.saves?.length) return "ready";
  return "needs";
}

/** A game a game platform installed: listed under "Game platforms", not among the scan's. */
export const onPlatform = (f: Found) => (!!f.platform && !f.notInstalled) || f.storeGame || f.storeAppid != null;

/** Saves are known for it: a built-in rule, Ludusavi's database, or save places the scan found. */
export const savesKnown = (f: Found) => !!(f.adapter || f.ludusaviTitle || f.saves?.length);

/** Xbox app games start through their launch helper; their own exe is protected. */
const xboxProtected = (f: Found) => (f.source === "xbox" || f.installStore === "xbox") && !/gamelaunchhelper\.exe$/i.test(f.exe ?? "");

/** Games that can get a Steam shortcut made by Ludonimbus. */
export const steamable = (f: Found) => f.source !== "steam" && !f.storeGame && !!f.exe && !xboxProtected(f);

interface Recent {
  key: string;
  name: string;
  steamable: boolean;
}

/** A game the scan found, added: its key in the library and its name. */
export interface Added {
  f: Found;
  key: string;
  name: string;
}

/**
 * The scans of this device, shared by "Game platforms" and "Scan folders":
 * the quick scan, Ludusavi's (slow, once while the app runs), folders the
 * user scanned, what was added from them, and the two pages either tab can
 * open (finding a game's saves, adding games to Steam).
 */
export function useScan(onChanged: (keys: string[]) => void | Promise<void>, overview: Overview) {
  const ui = useUi();
  const [quick, setQuick] = useState<Found[] | null>(null);
  const [folders, setFolders] = useState<Found[]>([]);
  const [ludusavi, setLudusavi] = useState<Found[] | null>(ludusaviCache);
  const [error, setError] = useState<string | null>(null);
  const [scanning, setScanning] = useState(false);
  const [added, setAdded] = useState<Record<string, string>>({});
  const [recent, setRecent] = useState<Recent[]>([]);
  const [finder, setFinder] = useState<Found | null>(null);
  /** Steam's games that couldn't be added: where their saves are isn't known, the user looks for them. */
  const [steamUnknown, setSteamUnknown] = useState<Set<number>>(new Set());
  const [toSteam, setToSteam] = useState<SteamCandidate[] | null>(null);
  const started = useRef(false);

  const rescan = useCallback(async () => {
    setScanning(true);
    setError(null);
    try {
      const list = await api.scanLudusavi();
      ludusaviCache = list;
      setLudusavi(list);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setScanning(false);
    }
  }, []);

  const start = useCallback(() => {
    if (started.current) return;
    started.current = true;
    api.scanQuick().then(setQuick, (e) => {
      ui.toast(errorText(e), "bad");
      setQuick([]);
    });
    if (!ludusaviCache) void rescan();
    // Browser preview (docs screenshot): a scanned games folder.
    if (sceneIs("add-game-scan-folder")) api.scanFolder("D:\\Games").then(setFolders, () => undefined);
  }, [rescan, ui]);

  /** The quick scan again, quietly: games were added or let go somewhere else, a platform's folder was chosen. */
  const [refreshing, setRefreshing] = useState(false);
  const refresh = useCallback(async () => {
    if (!started.current) return;
    setRefreshing(true);
    try {
      setQuick(await api.scanQuick());
    } catch {
      // The list stays as it was.
    } finally {
      setRefreshing(false);
    }
  }, []);

  const scanFolder = async () => {
    const dir = await api.pickFolder(msg().addGame.pickGamesFolder);
    if (!dir) return;
    try {
      const list = await api.scanFolder(dir);
      setFolders((prev) => {
        const known = new Set(prev.map((f) => f.id));
        return [...prev, ...list.filter((f) => !known.has(f.id))];
      });
      ui.toast(list.length ? msg().addGame.foundIn(dir, list.length) : msg().addGame.noneIn, list.length ? "ok" : "warn");
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const library = useMemo(() => new Set([...overview.games.map((g) => g.key), ...Object.values(added)]), [overview.games, added]);
  const all = useMemo(() => {
    const merged = mergeFound([quick ?? [], folders], ludusavi ?? []);
    for (const f of merged) if (added[f.id]) f.addedKey = added[f.id];
    return merged;
  }, [quick, folders, ludusavi, added]);

  const remember = (pairs: Added[]) => {
    if (!pairs.length) return;
    setAdded((a) => ({ ...a, ...Object.fromEntries(pairs.map((p) => [p.f.id, p.key])) }));
    for (const p of pairs) {
      const c = ludusaviCache?.find((l) => l.id === p.f.id);
      if (c) c.addedKey = p.key;
    }
    setRecent((r) => [...r, ...pairs.map((p) => ({ key: p.key, name: p.name, steamable: steamable(p.f) }))]);
    void onChanged(pairs.map((p) => p.key));
  };

  /** Add games as the scan found them; what was added and what was not, as messages. Returns what was added. */
  const add = async (list: Found[]): Promise<Added[]> => {
    const done: Added[] = [];
    const failed: string[] = [];
    for (const f of list) {
      try {
        done.push({ f, key: await api.addFound(f), name: f.name });
      } catch (e) {
        failed.push(`${f.name}: ${errorText(e)}`);
      }
    }
    remember(done);
    if (done.length === 1) ui.toast(msg().addGame.added(done[0].name));
    else if (done.length) ui.toast(msg().addGame.addedMany(done.length));
    if (failed.length) ui.toast(failed.join("\n"), "bad");
    return done;
  };

  return {
    quick,
    ludusavi,
    scanning,
    error,
    all,
    library,
    start,
    refresh,
    refreshing,
    rescan,
    scanFolder,
    add,
    remember,
    recent,
    setRecent,
    finder,
    setFinder,
    steamUnknown,
    addSteamUnknown: (appids: number[]) => setSteamUnknown((s) => new Set([...s, ...appids])),
    toSteam,
    setToSteam,
    onChanged,
    /** A page over the list is open (finding saves, adding to Steam). */
    aside: !!(finder || toSteam),
  };
}

export type Scan = ReturnType<typeof useScan>;

/** The page a tab opened over its list: finding a game's saves, or adding games to Steam. `onAdded`: the game the save finder added. */
export function ScanAside({ scan, onAdded }: { scan: Scan; onAdded?: (key: string) => void }) {
  const ui = useUi();
  const t = useT();
  const { finder, toSteam } = scan;
  if (toSteam) {
    return (
      <div className="add-list">
        <button className="link" onClick={() => scan.setToSteam(null)}>
          {t.saveFinder.backToList}
        </button>
        <h3>{t.addToSteam.add}</h3>
        <AddToSteam
          games={toSteam}
          onCancel={() => scan.setToSteam(null)}
          onDone={(keys) => {
            scan.setRecent((r) => r.map((x) => (keys.includes(x.key) ? { ...x, steamable: false } : x)));
            scan.setToSteam(null);
            void scan.onChanged(keys);
          }}
        />
      </div>
    );
  }
  if (!finder) return null;
  const game: FinderGame = { name: finder.name, exe: finder.exe, install: finder.install, args: finder.args };
  return (
    <SaveFinder
      game={game}
      onBack={() => scan.setFinder(null)}
      onDone={async (c) => {
        const key = await api.addFound(finder, { name: c.name, saves: c.saves, ludusaviTitle: c.ludusaviTitle });
        ui.toast(msg().addGame.added(c.name));
        scan.remember([{ f: finder, key, name: c.name }]);
        scan.setFinder(null);
        onAdded?.(key);
      }}
    />
  );
}

/** Games just added that aren't in Steam yet: adding them to Steam, one click away. */
export function SteamOffer({ scan }: { scan: Scan }) {
  const t = useT();
  const a = t.addGame;
  const pending = scan.recent.filter((r) => r.steamable);
  if (pending.length === 0) return null;
  return (
    <div className="banner banner-info">
      <Icon name="steam" />
      <span>
        {pending.length === 1 ? a.notInSteamOne(pending[0].name) : a.notInSteamMany(pending.length)}
        {a.notInSteamHint}
      </span>
      <Button small kind="primary" onClick={() => scan.setToSteam(pending.map((r) => ({ key: r.key, name: r.name })))}>
        {t.game.addSteam}
      </Button>
      <button className="icon-btn" title={t.cloud.migrate.no} onClick={() => scan.setRecent([])}>
        <Icon name="x" size={14} />
      </button>
    </div>
  );
}

/** The selected games of a list, and ticking them one by one or all at once. */
export function useSelection() {
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const toggle = (id: string) =>
    setSelected((s) => {
      const next = new Set(s);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  const allOf = (list: Found[]) => list.length > 0 && list.every((f) => selected.has(f.id));
  const selectAll = (list: Found[]) =>
    setSelected((s) => {
      const next = new Set(s);
      const all = list.every((f) => next.has(f.id));
      for (const f of list) {
        if (all) next.delete(f.id);
        else next.add(f.id);
      }
      return next;
    });
  return { selected, setSelected, toggle, allOf, selectAll };
}
