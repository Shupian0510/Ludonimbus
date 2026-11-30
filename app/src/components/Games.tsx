// 「游戏」 (docs/ui-design.md, section 3): the games on this PC, and what
// Ludonimbus does for each of them.
//   在管理: the games handed to Ludonimbus, one row each with what is set per
//   game: whether its saves sync by themselves, its cover, Steam.
//   没在管理: the games the scans found that aren't handed over yet, each with
//   the one thing to do (管理, 找存档位置…, or a Steam game's control).
// Both lists by category: a game platform (Steam, Xbox, Epic…), else where
// the game comes from (an emulator, recomps, PC games). With Steam picked,
// what is done to all of Steam's games; with another category, managing all
// of it at once.
// The saves themselves (what the cloud has, syncing, restoring) are the save
// library's (Library.tsx). Both share the save actions (saveActions.tsx);
// 「添加游戏」 (AddGame.tsx) runs the same scans (addScan.tsx).
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import "../addGame.css";
import "../games.css";
import { api, errorText, type Found, type GameView, type Overview, type SourceKind, type StatusReport, type SteamCloudApp } from "../api";
import { bytes } from "../format";
import { currentLang, useT } from "../i18n";
import { groupBySource, type SourceGroup, sourceRank } from "../source";
import { AddToSteam } from "./AddToSteam";
import { ArtPicker } from "./ArtPicker";
import { groupOf, savesKnown, ScanAside, useScan } from "./addScan";
import { Pill, Stat } from "./kit";
import { Cover, needsAttention, RuleTag, SourceTag } from "./Library";
import { PlatformLogo, usePlatforms } from "./Platforms";
import { useSaveActions } from "./saveActions";
import { CloudMark, RowIcon, SteamBulkBar, SteamUseControl, useOf, useSteamApps, useSteamUse } from "./SteamGames";
import { Badge, Button, ContextMenu, Drawer, Empty, Hint, Icon, Menu, type MenuAt, menuAt, type MenuItem, Modal, Spinner, Toggle, useUi } from "./ui";

type Tab = "managed" | "found";

/** The tab in front, kept while the app runs: back from a game's page, the same list is shown. */
let tabKept: Tab | null = null;

/** A category of games: a game platform (`p:epic`), else where games come from (`s:dolphin`, `s:pc games`). */
interface Category {
  id: string;
  label: string;
  logo: string | null;
  /** Platforms first in their order, then emulators, consoles, recomps, PC games. */
  order: number;
}

/** The category picked, kept while the app runs like the tab. */
let categoryKept: string | null = null;

/** Show these games on the Games page: a category (`p:steam`), and a new `n` each time it is asked for. */
export interface GamesFocus {
  category: string;
  n: number;
}

/** The last `GamesFocus.n` shown: a page opened later doesn't jump to it again. */
let focusDone = 0;

/** A game the scans found on this PC that isn't handed to Ludonimbus. */
interface FoundRow {
  id: string;
  name: string;
  icon: string | null;
  /** Where it comes from, in a word (Steam, Xbox, an emulator…). */
  from: string;
  /** Steam installed it. */
  app?: SteamCloudApp;
  /** The scan found it. */
  found?: Found;
}

/** Its Steam shortcut has to be looked at (the game's settings say what and fix it). */
const shortcutBad = (g: GameView) => g.health.state === "changed" || g.health.state === "runnerMoved" || g.health.state === "shortcutMissing";

/** It can get a Steam shortcut: not in Steam yet, and its program is known and there. */
const steamable = (g: GameView) => !g.store && !g.steam && g.health.state !== "noSteam" && !!g.exe && g.exeExists;

export function Games({
  overview,
  checks,
  onOpen,
  onAdd,
  onChanged,
  focus,
}: {
  overview: Overview;
  checks: Record<string, StatusReport>;
  /** Open a game's page. */
  onOpen: (key: string) => void;
  /** 「添加游戏」: the add dialog. */
  onAdd: () => void;
  /** After a change: load the library again and look at these games. */
  onChanged: (keys: string[]) => Promise<void>;
  /** A category to show, asked for from elsewhere ("Add game → Game platforms"). */
  focus?: GamesFocus | null;
}) {
  const t = useT();
  const ui = useUi();
  const g = t.games;
  const a = t.addGame;
  const steam = useSteamApps(overview.steamFound);
  const { load: loadSteam } = steam;

  /** After anything changed: the library again, and what Steam installed (a game's entry may be new or gone). */
  const changed = useCallback(
    async (keys: string[]) => {
      await Promise.all([onChanged(keys), overview.steamFound ? loadSteam() : null]);
    },
    [onChanged, loadSteam, overview.steamFound],
  );

  // The scan tells that games were added without waiting for the library; a
  // row's button stays busy until the library has the game (see `manage`).
  const reload = useRef<Promise<void> | null>(null);
  const scan = useScan((keys) => (reload.current = changed(keys)), overview);
  const { start, refresh } = scan;
  useEffect(() => start(), [start]);

  // Games come and go from elsewhere too (「添加游戏」, a game's own page): what
  // the scan and Steam say about them is read again.
  const libraryId = overview.games.map((x) => x.key).join("\n");
  const seen = useRef(libraryId);
  useEffect(() => {
    if (seen.current === libraryId) return;
    seen.current = libraryId;
    refresh();
    if (overview.steamFound) void loadSteam();
  }, [libraryId, refresh, loadSteam, overview.steamFound]);

  const actions = useSaveActions({ onOpen, onChanged: changed });
  const steamUse = useSteamUse(() => changed([]));
  const [tab, setTabState] = useState<Tab>(() => tabKept ?? (overview.games.length > 0 ? "managed" : "found"));
  const setTab = (to: Tab) => {
    tabKept = to;
    setTabState(to);
  };
  const [query, setQuery] = useState("");
  const [menu, setMenu] = useState<{ at: MenuAt; items: MenuItem[] } | null>(null);
  const [toSteam, setToSteam] = useState<GameView | null>(null);
  /** The game whose cover is being picked (by key: the drawer shows the artwork as it changes). */
  const [artKey, setArtKey] = useState<string | null>(null);
  const [switching, setSwitching] = useState<Set<string>>(new Set());

  const lang = currentLang();
  const sources = useMemo(() => groupBySource(overview.games), [overview.games]);
  const appOf = useMemo(() => new Map((steam.apps ?? []).map((x) => [x.appid, x])), [steam.apps]);
  const managed = useMemo(() => [...overview.games].sort((x, y) => x.name.localeCompare(y.name, lang)), [overview.games, lang]);

  // What Steam installed and the scan found that the library doesn't have:
  // games that can be managed as they are, and games whose saves have to be
  // found first. Saves an uninstalled game left behind aren't games on this PC.
  const found = useMemo(() => {
    const keys = new Set(overview.games.map((x) => x.key));
    const out: FoundRow[] = [];
    for (const app of steam.apps ?? []) {
      if (app.key && keys.has(app.key)) continue;
      out.push({ id: `steam:${app.appid}`, name: app.name, icon: app.icon ?? null, from: "Steam", app });
    }
    for (const f of scan.all) {
      const group = groupOf(f, keys);
      if (group !== "ready" && group !== "needs") continue;
      out.push({ id: `found:${f.id}`, name: f.name, icon: f.icon ?? null, from: f.emulator ?? a.source[f.source], found: f });
    }
    return out.sort((x, y) => x.name.localeCompare(y.name, lang));
  }, [overview.games, steam.apps, scan.all, a, lang]);

  // Categories: the platform a game was installed by, else its source.
  const platforms = usePlatforms();
  const kinds = t.source.kinds;
  const categoryOf = useMemo(() => {
    const at = new Map((platforms ?? []).map((p, i) => [p.key, { p, i }]));
    const ofPlatform = (key: string | null | undefined): Category | null => {
      const e = key ? at.get(key) : undefined;
      return e ? { id: `p:${e.p.key}`, label: e.p.name, logo: e.p.logo, order: e.i } : null;
    };
    const ofSource = (g: SourceGroup): Category => ({ id: `s:${g.id}`, label: g.label, logo: g.logo, order: 100 + sourceRank(g) });
    // Named like the source groups of the managed games, so a found game joins its group (`Dolphin`, `PC 游戏`).
    const ofLabel = (kind: SourceKind, label: string, logo: string | null) => ofSource({ id: label.trim().toLocaleLowerCase(), label, kind, named: false, detail: null, logo });
    // The platform the scan found a managed game installed by (an Epic game, a GOG game…).
    const installedBy = new Map<string, string>();
    for (const f of scan.all) if (f.addedKey && f.platform && !f.notInstalled) installedBy.set(f.addedKey, f.platform);
    const games = new Map<string, Category>();
    for (const game of managed) {
      const platform = game.store ? "steam" : (installedBy.get(game.key) ?? (game.source.kind === "xbox" ? "xbox" : null));
      games.set(game.key, ofPlatform(platform) ?? ofSource(sources.of.get(game.key)!));
    }
    const rows = new Map<string, Category>();
    for (const r of found) {
      const f = r.found;
      const recomp = f?.source === "recomplauncher";
      rows.set(
        r.id,
        (r.app ? ofPlatform("steam") : ofPlatform(f && !f.notInstalled ? f.platform : null)) ??
          (f?.emulator ? ofLabel("emulator", f.emulator, f.logo ?? null) : ofLabel(recomp ? "recomp" : "pc", kinds[recomp ? "recomp" : "pc"], null)),
      );
    }
    return { games, rows };
  }, [platforms, scan.all, managed, found, sources, kinds]);

  const [category, setCategoryState] = useState<string | null>(categoryKept);
  const setCategory = (to: string | null) => {
    categoryKept = to;
    setCategoryState(to);
  };
  /** The categories of a tab's games, with how many each has; the picked one stays even with none. */
  const categoriesOf = (list: Category[]) => {
    const by = new Map<string, Category & { n: number }>();
    for (const c of list) {
      const e = by.get(c.id);
      if (e) e.n++;
      else by.set(c.id, { ...c, n: 1 });
    }
    if (category && !by.has(category)) {
      const c = [...categoryOf.games.values(), ...categoryOf.rows.values()].find((x) => x.id === category);
      if (c) by.set(c.id, { ...c, n: 0 });
    }
    return [...by.values()].sort((x, y) => x.order - y.order || x.label.localeCompare(y.label, lang));
  };
  const tabCategories = categoriesOf(tab === "managed" ? managed.map((x) => categoryOf.games.get(x.key)!) : found.map((r) => categoryOf.rows.get(r.id)!));

  const loading = !scan.quick || (overview.steamFound && !steam.apps);

  // Asked from elsewhere: that category at once; once the lists are read,
  // the tab that has games of it to manage, if there are any.
  const pendingFocus = useRef<GamesFocus | null>(null);
  useEffect(() => {
    if (focus && focus.n > focusDone) {
      focusDone = focus.n;
      pendingFocus.current = focus;
      setCategory(focus.category);
    }
    const asked = pendingFocus.current;
    if (!asked || loading || !platforms) return;
    pendingFocus.current = null;
    setTab(found.some((r) => categoryOf.rows.get(r.id)?.id === asked.category) ? "found" : "managed");
    // Only when asked, and when the lists are read: `found` changes as the scans come in.
  }, [focus, loading, platforms]);

  const q = query.trim().toLowerCase();
  const has = (name: string) => !q || name.toLowerCase().includes(q);
  const inCategory = (c: Category | undefined) => !category || c?.id === category;
  const managedShown = managed.filter((x) => has(x.name) && inCategory(categoryOf.games.get(x.key)));
  const foundShown = found.filter((x) => has(x.name) && inCategory(categoryOf.rows.get(x.id)));
  const artGame = artKey ? overview.games.find((x) => x.key === artKey) : undefined;
  // A category other than Steam's: its found games whose saves are known, managed at once.
  const manageable = tab === "found" && category && category !== "p:steam" ? foundShown.flatMap((r) => (r.found && savesKnown(r.found) ? [r.found] : [])) : [];

  /** 「管理」: the game goes into the save library as the scan found it. */
  const manage = async (f: Found) => {
    await scan.add([f]);
    await reload.current;
  };
  /** 「全部管理」: every game of the category whose saves are known. */
  const manageAll = async (list: Found[]) => {
    await scan.add(list);
    await reload.current;
  };

  /** The switch of a game's auto-sync. */
  const setAuto = async (game: GameView, on: boolean) => {
    setSwitching((s) => new Set(s).add(game.key));
    try {
      await api.updateGame(game.key, { autoSync: on });
      await onChanged([game.key]);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    } finally {
      setSwitching((s) => {
        const next = new Set(s);
        next.delete(game.key);
        return next;
      });
    }
  };

  /** A managed game's menu: the save library's, with what this page sets per game before 「不再管理」. */
  const menuOf = (game: GameView): MenuItem[] => {
    const items = actions.menu(game, checks[game.key]);
    const own: MenuItem[] = [{ label: `${t.game.changeArt}…`, icon: "image", divider: true, onClick: () => setArtKey(game.key) }];
    if (steamable(game)) own.push({ label: t.game.addSteam, icon: "steam", onClick: () => setToSteam(game) });
    items.splice(items.length - 1, 0, ...own);
    return items;
  };

  /** A found game's menu: the row's one action. */
  const foundMenu = (r: FoundRow): MenuItem[] => {
    const f = r.found;
    if (!f) return [];
    return savesKnown(f) ? [{ label: g.manage, icon: "plus", primary: true, title: g.manageTitle, onClick: () => manage(f) }] : [{ label: a.pickSaves, icon: "search", primary: true, onClick: () => scan.setFinder(f) }];
  };

  const openMenu = (e: React.MouseEvent<HTMLElement>, items: MenuItem[]) => {
    if (items.length === 0) return;
    e.preventDefault();
    setMenu({ at: menuAt(e), items });
  };

  /** Enter and Space open a row that isn't a button itself (it holds buttons). */
  const openOnKey = (e: React.KeyboardEvent<HTMLElement>, key: string) => {
    if (e.target !== e.currentTarget || (e.key !== "Enter" && e.key !== " ")) return;
    e.preventDefault();
    onOpen(key);
  };

  /** The saves a managed game has on this PC. */
  const savesHere = (game: GameView) => {
    const c = checks[game.key];
    if (!c) return <span className="muted">—</span>;
    if (c.localFiles === 0) return <span className="muted small">{a.savesNone}</span>;
    return (
      <Stat icon="file" title={t.kit.localSaves(c.localFiles, bytes(c.localSize))}>
        {bytes(c.localSize)}
      </Stat>
    );
  };

  /** Whether a managed game's saves sync by themselves: a switch, or, for a game Steam installed, who keeps its saves. */
  const syncOf = (game: GameView) => {
    if (game.store) {
      const { appid, mode } = game.store;
      const use = useOf(mode, game.autoSync, true);
      const cloudUsed = appOf.get(appid)?.cloudUsed ?? true;
      return (
        <>
          <SteamUseControl
            value={use}
            cloud={cloudUsed}
            disabled={steamUse.busy !== null || game.running}
            onChange={(to) => steamUse.change({ appid, key: game.key, name: game.name, use, cloudUsed }, to)}
          />
          {steamUse.busy === appid && <Spinner />}
        </>
      );
    }
    return (
      <>
        <Toggle checked={game.autoSync} disabled={game.running || switching.has(game.key)} onChange={(v) => setAuto(game, v)} />
        <RuleTag game={game} paused={overview.paused} />
      </>
    );
  };

  /** A managed game and Steam: in it, to be added, or, for a game Steam installed, its Steam Cloud. */
  const steamOf = (game: GameView) => {
    if (game.store) {
      const app = appOf.get(game.store.appid);
      return app ? <CloudMark app={app} /> : null;
    }
    if (!game.steam) {
      if (!steamable(game)) return null;
      return (
        <Button small kind="ghost" icon="steam" title={t.game.addSteamHint} onClick={() => setToSteam(game)}>
          {t.game.addSteam}
        </Button>
      );
    }
    if (shortcutBad(game)) {
      return (
        <Pill tone="warn" icon="warn" title={g.steamFixTitle}>
          {g.steamFix}
        </Pill>
      );
    }
    if (game.health.state === "disabled") {
      return (
        <span className="stat gm-dim" title={g.steamOffTitle}>
          <Icon name="steam" size={14} />
          {g.steamOff}
        </span>
      );
    }
    return (
      <Stat icon="steam" title={g.inSteamTitle}>
        {g.inSteam}
      </Stat>
    );
  };

  /** How a found game's saves stand here: Steam Cloud for a game Steam installed, else the files on this PC. */
  const foundSaves = (r: FoundRow) => {
    if (r.app) return <CloudMark app={r.app} />;
    const f = r.found;
    if (!f) return null;
    if (f.saveFiles > 0) {
      return (
        <Stat icon="file" title={a.localSaves(f.saveFiles)}>
          {bytes(f.saveBytes)}
        </Stat>
      );
    }
    if (scan.scanning) return <Spinner />;
    return <span className="muted small">{savesKnown(f) ? a.savesNone : a.savesUnknown}</span>;
  };

  /** The one thing to do with a found game. */
  const foundAction = (r: FoundRow) => {
    if (r.app) {
      const app = r.app;
      const use = useOf(app.state, app.autoSync, !!app.key);
      return (
        <>
          {steamUse.busy === app.appid && <Spinner />}
          <SteamUseControl
            value={use}
            cloud={app.cloudUsed}
            disabled={steamUse.busy !== null}
            onChange={(to) => steamUse.change({ appid: app.appid, key: app.key, name: app.name, use, cloudUsed: app.cloudUsed }, to)}
          />
        </>
      );
    }
    const f = r.found;
    if (!f) return null;
    return savesKnown(f) ? (
      <Button small icon="plus" title={g.manageTitle} onClick={() => manage(f)}>
        {g.manage}
      </Button>
    ) : (
      <Button small icon="search" onClick={() => scan.setFinder(f)}>
        {a.pickSaves}
      </Button>
    );
  };

  const managedList =
    managed.length === 0 ? (
      <Empty icon="gamepad" title={g.emptyTitle}>
        <p className="muted">{g.emptyText}</p>
        {found.length > 0 && (
          <Button icon="search" onClick={() => setTab("found")}>
            {g.seeFound(found.length)}
          </Button>
        )}
      </Empty>
    ) : (
      <div className="gm-table" role="table">
        <div className="gm-row gm-head" role="row">
          <span role="columnheader">{g.col.game}</span>
          <span role="columnheader" className="gm-saves">
            {g.col.saves}
          </span>
          <span role="columnheader" className="gm-cell">
            {g.col.sync}
            <Hint text={g.autoSyncTitle} />
          </span>
          <span role="columnheader">{g.col.steam}</span>
          <span />
        </div>
        {managedShown.map((game) => (
          <div
            key={game.key}
            className="gm-row gm-open"
            role="button"
            tabIndex={0}
            onClick={() => onOpen(game.key)}
            onKeyDown={(e) => openOnKey(e, game.key)}
            onContextMenu={(e) => openMenu(e, menuOf(game))}
          >
            <span className="gm-game">
              <span className="sync-thumb gm-thumb">
                <Cover name={game.name} cover={game.art.cover} />
              </span>
              <span className="gm-text">
                <b title={game.name}>{game.name}</b>
                <span className="gm-sub">
                  <SourceTag group={sources.of.get(game.key)!} source={game.source} />
                  {needsAttention(game) && !shortcutBad(game) && <Badge tone="warn">{t.library.needsAttention}</Badge>}
                </span>
              </span>
            </span>
            <span className="gm-cell gm-saves">{savesHere(game)}</span>
            <span className="gm-cell gm-sync" onClick={(e) => e.stopPropagation()}>
              {syncOf(game)}
            </span>
            <span className="gm-cell" onClick={(e) => e.stopPropagation()}>
              {steamOf(game)}
            </span>
            <span className="gm-acts" onClick={(e) => e.stopPropagation()}>
              <button type="button" className="icon-btn icon-btn-sm" title={t.game.changeArt} aria-label={t.game.changeArt} onClick={() => setArtKey(game.key)}>
                <Icon name="image" size={15} />
              </button>
              <Menu title={t.hub.actions.more} items={menuOf(game)} className="icon-btn icon-btn-sm" />
            </span>
          </div>
        ))}
        {managedShown.length === 0 && <p className="muted small ag-none">{a.noMatch}</p>}
      </div>
    );

  const foundList =
    found.length === 0 && loading ? (
      <div className="center pad">
        <Spinner />
      </div>
    ) : found.length === 0 ? (
      <Empty icon="search" title={managed.length > 0 ? g.allManagedTitle : g.noneFoundTitle}>
        <p className="muted">{g.noneFoundText}</p>
        <Button icon="folder" onClick={scan.scanFolder}>
          {a.scanFolder}
        </Button>
      </Empty>
    ) : (
      <div className="gm-table" role="table">
        <div className="gm-row gm-found gm-head" role="row">
          <span role="columnheader">{g.col.game}</span>
          <span role="columnheader" className="gm-saves">
            {g.col.saves}
          </span>
          <span role="columnheader" className="gm-cell gm-end">
            {(loading || scan.scanning) && (
              <span className="muted small ag-scanning">
                <Spinner /> {scan.scanning && a.findingSaves}
              </span>
            )}
            {manageable.length > 1 && (
              <Button small icon="plus" title={g.manageAllTitle} onClick={() => manageAll(manageable)} busyText={a.adding}>
                {g.manageAll(manageable.length)}
              </Button>
            )}
            <Button small kind="ghost" icon="folder" onClick={scan.scanFolder}>
              {a.scanFolder}
            </Button>
          </span>
        </div>
        {foundShown.map((r) => (
          <div key={r.id} className="gm-row gm-found" role="row" onContextMenu={(e) => openMenu(e, foundMenu(r))}>
            <span className="gm-game">
              <RowIcon src={r.icon} name={r.name} />
              <span className="gm-text">
                <b title={r.found?.exe ?? r.name}>{r.name}</b>
                <span className="gm-sub">{r.from}</span>
              </span>
            </span>
            <span className="gm-cell gm-saves">{foundSaves(r)}</span>
            <span className="gm-cell gm-end">{foundAction(r)}</span>
          </div>
        ))}
        {foundShown.length === 0 && <p className="muted small ag-none">{a.noMatch}</p>}
      </div>
    );

  return (
    <div className="page gm">
      <header className="page-head">
        <div>
          <h1>{g.title}</h1>
          <div className="page-sub-row">
            <span className="muted">{g.subtitle}</span>
          </div>
        </div>
        <div className="head-actions">
          <div className="search">
            <Icon name="search" size={16} />
            <input placeholder={g.search} value={query} onChange={(e) => setQuery(e.target.value)} />
          </div>
          <Button kind="primary" icon="plus" onClick={onAdd}>
            {g.add}
          </Button>
        </div>
      </header>

      <div className="tabs" role="tablist">
        <button type="button" role="tab" aria-selected={tab === "managed"} className={tab === "managed" ? "on" : ""} onClick={() => setTab("managed")}>
          <Icon name="shield" size={15} />
          {g.managed}
          <span className="tab-count">{managed.length}</span>
        </button>
        <button type="button" role="tab" aria-selected={tab === "found"} className={tab === "found" ? "on" : ""} onClick={() => setTab("found")}>
          <Icon name="search" size={15} />
          {g.unmanaged}
          {loading ? <Spinner /> : <span className="tab-count">{found.length}</span>}
        </button>
        <Hint text={g.hint} />
      </div>

      {(tabCategories.length > 1 || category) && (
        <div className="chips source-chips gm-cats" role="toolbar" aria-label={g.categories}>
          <button type="button" className={`chip${!category ? " on" : ""}`} aria-pressed={!category} onClick={() => setCategory(null)}>
            {t.source.all}
            <span className="chip-count">{tab === "managed" ? managed.length : found.length}</span>
          </button>
          {tabCategories.map((c) => (
            <button
              key={c.id}
              type="button"
              className={`chip${category === c.id ? " on" : ""}`}
              aria-pressed={category === c.id}
              onClick={() => setCategory(category === c.id ? null : c.id)}
            >
              <PlatformLogo logo={c.logo} size={15} />
              {c.label}
              <span className="chip-count">{c.n}</span>
            </button>
          ))}
        </div>
      )}
      {category === "p:steam" && steam.apps && steam.apps.length > 0 && (
        <div className="gm-bulk">
          <SteamBulkBar apps={steam.apps} onChanged={() => changed([])} />
        </div>
      )}

      {scan.error && tab === "found" && (
        <div className="banner banner-bad">
          {a.scanFailed(scan.error)}
          <Button small onClick={scan.rescan}>
            {t.common.retry}
          </Button>
        </div>
      )}

      {tab === "managed" ? managedList : foundList}

      {scan.finder && (
        <Modal title={t.saveFinder.title} wide onClose={() => scan.setFinder(null)}>
          <ScanAside scan={scan} />
        </Modal>
      )}
      {toSteam && (
        <Modal title={t.game.addSteamTitle(toSteam.name)} onClose={() => setToSteam(null)}>
          <AddToSteam
            games={[{ key: toSteam.key, name: toSteam.name }]}
            onCancel={() => setToSteam(null)}
            onDone={async (keys) => {
              setToSteam(null);
              await changed(keys);
            }}
          />
        </Modal>
      )}
      {artGame && (
        // A Drawer: each pick applies at once, and the row beside it shows the new cover.
        <Drawer title={t.game.artTitle(artGame.name)} onClose={() => setArtKey(null)} width={640}>
          <ArtPicker gameKey={artGame.key} name={artGame.name} current={artGame.art} deviceName={overview.deviceName} sgdb={artGame.artGame} onApplied={() => void onChanged([])} />
        </Drawer>
      )}
      {steamUse.dialog}
      {menu && <ContextMenu at={menu.at} items={menu.items} onClose={() => setMenu(null)} />}
    </div>
  );
}
