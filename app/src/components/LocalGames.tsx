// 设备 → 本机 → 「本机的游戏」 (docs/ui-design.md, section 3): where a game
// is taken in. Every game on this PC in one list: the ones whose saves
// Ludonimbus manages (in colour) and the ones it found and doesn't (grey),
// each with the one thing to do on its row — 管理, 找存档位置…, 加入 Steam…,
// or, for a game Steam installed, its 不备份 | 备份 | 同步 control.
// 「添加存档」 (AddGame.tsx) stays the quick way in: both run the same scans
// (addScan.tsx) and the same save actions (saveActions.tsx).
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import "../addGame.css";
import type { Found, GameView, Overview, StatusReport, SteamCloudApp } from "../api";
import { bytes } from "../format";
import { currentLang, useT } from "../i18n";
import { detectedGroup, tagText } from "../source";
import { AddToSteam } from "./AddToSteam";
import { groupOf, savesKnown, ScanAside, useScan } from "./addScan";
import { Stat } from "./kit";
import { useSaveActions } from "./saveActions";
import { CloudMark, RowIcon, SteamUseControl, useOf, useSteamApps, useSteamUse } from "./SteamGames";
import { Button, ContextMenu, Hint, Menu, type MenuAt, menuAt, type MenuItem, Modal, Spinner } from "./ui";

/** One game on this PC. */
interface Row {
  id: string;
  name: string;
  icon: string | null;
  /** Where it comes from, in a word (Steam, Xbox, an emulator…). */
  from: string | null;
  /** Ludonimbus manages its saves on this PC. */
  managed: boolean;
  /** Its entry in the save library, when it has one. */
  game?: GameView;
  /** Steam installed it. */
  app?: SteamCloudApp;
  /** The scan found it and it isn't in the save library. */
  found?: Found;
}

type Filter = "all" | "managed" | "unmanaged";

/** A game of the library that can get a Steam shortcut: not in Steam yet, and its program is known and there. */
const steamable = (g: GameView) => !g.store && !g.steam && g.health.state !== "noSteam" && !!g.exe && g.exeExists;

export function LocalGames({
  overview,
  checks,
  onOpen,
  onChanged,
}: {
  overview: Overview;
  checks: Record<string, StatusReport>;
  onOpen: (key: string) => void;
  onChanged: (keys: string[]) => Promise<void>;
}) {
  const t = useT();
  const l = t.devices.local;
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
  const { start } = scan;
  useEffect(() => start(), [start]);

  const actions = useSaveActions({ onOpen, onChanged: changed });
  const steamUse = useSteamUse(() => changed([]));
  const [filter, setFilter] = useState<Filter>("all");
  const [query, setQuery] = useState("");
  const [menu, setMenu] = useState<{ at: MenuAt; items: MenuItem[] } | null>(null);
  const [toSteam, setToSteam] = useState<GameView | null>(null);

  const rows = useMemo(() => {
    const out: Row[] = [];
    const byKey = new Map(overview.games.map((g) => [g.key, g]));
    const keys = new Set(byKey.keys());
    const viaSteam = new Set<string>();
    for (const app of steam.apps ?? []) {
      const game = app.key ? byKey.get(app.key) : undefined;
      if (game) viaSteam.add(game.key);
      out.push({
        id: game ? `game:${game.key}` : `steam:${app.appid}`,
        name: app.name,
        icon: game?.art.icon ?? app.icon ?? null,
        from: "Steam",
        managed: useOf(app.state, app.autoSync, !!app.key) !== "none",
        game,
        app,
      });
    }
    for (const g of overview.games) {
      if (viaSteam.has(g.key)) continue;
      out.push({ id: `game:${g.key}`, name: g.name, icon: g.art.icon, from: g.source.label?.trim() || tagText(detectedGroup(g)), managed: true, game: g });
    }
    // What the scan found and the library doesn't have: games that can be
    // managed as they are, and games whose saves have to be found first.
    // Steam's own games are the rows above; saves an uninstalled game left
    // behind aren't games on this PC.
    for (const f of scan.all) {
      const group = groupOf(f, keys);
      if (group !== "ready" && group !== "needs") continue;
      out.push({ id: `found:${f.id}`, name: f.name, icon: f.icon ?? null, from: f.emulator ?? a.source[f.source], managed: false, found: f });
    }
    const lang = currentLang();
    return out.sort((x, y) => x.name.localeCompare(y.name, lang));
  }, [overview.games, steam.apps, scan.all, a]);

  const count: Record<Filter, number> = { all: rows.length, managed: rows.filter((r) => r.managed).length, unmanaged: rows.filter((r) => !r.managed).length };
  const q = query.trim().toLowerCase();
  const shown = rows.filter((r) => (filter === "all" || (filter === "managed") === r.managed) && (!q || r.name.toLowerCase().includes(q)));
  const loading = !scan.quick || (overview.steamFound && !steam.apps);

  /** 「管理」: the game goes into the save library as the scan found it. */
  const manage = async (f: Found) => {
    await scan.add([f]);
    await reload.current;
  };

  /** The rows of a game's menu: the save library's for a game it has, the row's one action for a game it doesn't. */
  const menuOf = (r: Row): MenuItem[] => {
    if (r.game) return actions.menu(r.game, checks[r.game.key]);
    const f = r.found;
    if (!f) return [];
    return savesKnown(f) ? [{ label: l.manage, icon: "plus", primary: true, title: l.manageTitle, onClick: () => manage(f) }] : [{ label: a.pickSaves, icon: "search", primary: true, onClick: () => scan.setFinder(f) }];
  };

  const openMenu = (e: React.MouseEvent<HTMLElement>, r: Row) => {
    const items = menuOf(r);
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

  /** How a game's saves stand here: Steam Cloud for a game Steam installed, else the files on this PC. */
  const saves = (r: Row) => {
    if (r.app) return <CloudMark app={r.app} />;
    if (r.found) {
      const f = r.found;
      if (f.saveFiles > 0) {
        return (
          <Stat icon="file" title={a.localSaves(f.saveFiles)}>
            {bytes(f.saveBytes)}
          </Stat>
        );
      }
      if (scan.scanning) return <Spinner />;
      return <span className="muted small">{savesKnown(f) ? a.savesNone : a.savesUnknown}</span>;
    }
    const c = r.game && checks[r.game.key];
    if (!c) return null;
    if (c.localFiles === 0) return <span className="muted small">{a.savesNone}</span>;
    return (
      <Stat icon="file" title={t.kit.localSaves(c.localFiles, bytes(c.localSize))}>
        {bytes(c.localSize)}
      </Stat>
    );
  };

  /** The one thing to do on a row. */
  const action = (r: Row) => {
    if (r.app) {
      const app = r.app;
      const use = useOf(app.state, app.autoSync, !!app.key);
      return (
        <>
          {steamUse.busy === app.appid && <Spinner />}
          <SteamUseControl
            value={use}
            cloud={app.cloudUsed}
            disabled={steamUse.busy !== null || !!r.game?.running}
            onChange={(to) => steamUse.change({ appid: app.appid, key: app.key, name: app.name, use, cloudUsed: app.cloudUsed }, to)}
          />
        </>
      );
    }
    if (r.found) {
      const f = r.found;
      return savesKnown(f) ? (
        <Button small icon="plus" title={l.manageTitle} onClick={() => manage(f)}>
          {l.manage}
        </Button>
      ) : (
        <Button small icon="search" onClick={() => scan.setFinder(f)}>
          {a.pickSaves}
        </Button>
      );
    }
    const g = r.game;
    if (!g || !steamable(g)) return null;
    return (
      <Button small kind="ghost" icon="steam" onClick={() => setToSteam(g)}>
        {t.game.addSteam}
      </Button>
    );
  };

  const none =
    rows.length === 0 ? (
      <>
        {l.empty}
        <br />
        {l.emptyHint}
      </>
    ) : q ? (
      a.noMatch
    ) : filter === "managed" ? (
      l.noneManaged
    ) : filter === "unmanaged" ? (
      l.noneUnmanaged
    ) : (
      a.noMatch
    );
  const filters: Array<[Filter, string]> = [
    ["all", l.all],
    ["managed", l.managed],
    ["unmanaged", l.unmanaged],
  ];

  return (
    <div className="lg">
      <div className="panel-head">
        <h3>{l.title}</h3>
        <Hint text={l.hint} />
        {(loading || scan.scanning) && (
          <span className="muted small ag-scanning">
            <Spinner /> {scan.scanning && a.findingSaves}
          </span>
        )}
        <span className="grow" />
        <Button small icon="folder" onClick={scan.scanFolder}>
          {a.scanFolder}
        </Button>
      </div>

      <div className="ag-bar">
        <div className="ag-chips" role="tablist">
          {filters.map(([id, label]) => (
            <button key={id} role="tab" aria-selected={filter === id} className={`ag-chip lg-chip${filter === id ? " on" : ""}`} onClick={() => setFilter(id)}>
              {label}
              <span className="ag-chip-count">{count[id]}</span>
            </button>
          ))}
        </div>
        {rows.length > 8 && <input className="input ag-filter" placeholder={a.filter} value={query} onChange={(e) => setQuery(e.target.value)} />}
      </div>

      {scan.error && (
        <div className="banner banner-bad">
          {a.scanFailed(scan.error)}
          <Button small onClick={scan.rescan}>
            {t.common.retry}
          </Button>
        </div>
      )}

      <div className="ag-list lg-list">
        {shown.map((r) => {
          const g = r.game;
          const items = g ? menuOf(r) : [];
          return (
            <div
              key={r.id}
              className={`ag-row lg-row${r.managed ? "" : " off"}${g ? " lg-open" : ""}`}
              role={g ? "button" : undefined}
              tabIndex={g ? 0 : undefined}
              onClick={g ? () => onOpen(g.key) : undefined}
              onKeyDown={g ? (e) => openOnKey(e, g.key) : undefined}
              onContextMenu={(e) => openMenu(e, r)}
            >
              <RowIcon src={r.icon} name={r.name} />
              <span className="lg-text">
                <b title={r.found?.exe ?? r.name}>{r.name}</b>
                {r.from && <span className="lg-sub">{r.from}</span>}
              </span>
              <span className="ag-cell">{saves(r)}</span>
              <span className="ag-action" onClick={(e) => e.stopPropagation()}>
                {action(r)}
              </span>
              <span className="lg-more" onClick={(e) => e.stopPropagation()}>
                {items.length > 0 && <Menu title={t.hub.actions.more} items={items} className="icon-btn icon-btn-sm" />}
              </span>
            </div>
          );
        })}
        {shown.length === 0 &&
          (loading ? (
            <div className="center pad">
              <Spinner />
            </div>
          ) : (
            <p className="muted small ag-none">{none}</p>
          ))}
      </div>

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
      {steamUse.dialog}
      {menu && <ContextMenu at={menu.at} items={menu.items} onClose={() => setMenu(null)} />}
    </div>
  );
}
