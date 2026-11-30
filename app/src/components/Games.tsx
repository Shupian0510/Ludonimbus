// 「游戏」 (docs/ui-design.md, section 3): the games you chose for Ludonimbus
// to manage, and quick switches for each: whether its saves sync by
// themselves (a Steam game: Don't back up / Back up / Sync), its cover,
// Steam. By category, in three kinds: the game platform that installed it
// (Steam, Xbox, Epic…), the emulator it runs in, else where it comes from
// (recomps, PC games of no platform).
// Games are chosen in 「添加游戏」 (AddGame.tsx): nothing here is a game that
// wasn't added. The saves themselves (what the cloud has, syncing,
// restoring) are the save library's (Library.tsx); both share the save
// actions (saveActions.tsx).
import { useCallback, useEffect, useMemo, useState } from "react";
import "../addGame.css";
import "../games.css";
import { api, errorText, type GameView, type Overview, type StatusReport } from "../api";
import { bytes } from "../format";
import { currentLang, useT } from "../i18n";
import { detectedGroup, groupBySource, type SourceGroup, sourceRank } from "../source";
import { AddToSteam } from "./AddToSteam";
import { ArtPicker } from "./ArtPicker";
import { Pill, Stat } from "./kit";
import { Cover, needsAttention, RuleTag, SourceTag } from "./Library";
import { PlatformLogo, usePlatforms } from "./Platforms";
import { useSaveActions } from "./saveActions";
import { CloudMark, SteamUseControl, useOf, useSteamApps, useSteamUse } from "./SteamGames";
import { Badge, Button, ContextMenu, Drawer, Empty, Hint, Icon, Menu, type MenuAt, menuAt, type MenuItem, Modal, Spinner, Toggle, useUi } from "./ui";

/** The three kinds of games, as 「添加游戏」 has them: a game platform's, an emulator's, the others. */
type Kind = "platform" | "emulator" | "other";
const KINDS: Kind[] = ["platform", "emulator", "other"];

/** A category of games: a game platform (`p:epic`), else where games come from (`s:dolphin`, `s:pc games`). */
interface Category {
  id: string;
  label: string;
  logo: string | null;
  /** Platforms first in their order, then emulators, consoles, recomps, PC games. */
  order: number;
  kind: Kind;
}

/** The kind of a source group: an emulator's (or a console's), else another. */
const kindOfSource = (s: SourceGroup): Kind => (s.kind === "emulator" || s.kind === "console" ? "emulator" : s.kind === "xbox" ? "platform" : "other");

/**
 * Where a game comes from, as a small tag under its name: the game platform
 * that installed it (its logo and name: Epic Games, Xbox…), else its source
 * (the emulator, recomps, PC game).
 */
export function GameTag({ game, group }: { game: GameView; group?: SourceGroup }) {
  const platforms = usePlatforms();
  const p = game.installedBy ? platforms?.find((x) => x.key === game.installedBy) : undefined;
  if (p) {
    return (
      <span className="src-tag">
        <PlatformLogo logo={p.logo} size={13} />
        {p.name}
      </span>
    );
  }
  return <SourceTag group={group ?? detectedGroup(game)} source={game.source} />;
}

/** The category picked, kept while the app runs: back from a game's page, the same list is shown. */
let categoryKept: string | null = null;

/** Show these games on the Games page: a category (`p:steam`), and a new `n` each time it is asked for. */
export interface GamesFocus {
  category: string;
  n: number;
}

/** The last `GamesFocus.n` shown: a page opened later doesn't jump to it again. */
let focusDone = 0;

/** Its Steam shortcut has to be looked at (the game's settings say what and fix it). */
const shortcutBad = (g: GameView) => g.health.state === "changed" || g.health.state === "runnerMoved" || g.health.state === "shortcutMissing";

/** Where its saves are is known: a built-in rule, Ludusavi's database, or places chosen. */
export const savesKnown = (g: GameView) => !!g.store || g.saves.length > 0 || !!g.ludusaviTitle || !!g.adapter;

/** It can get a Steam shortcut: not in Steam yet, and its program is known and there. */
export const steamable = (g: GameView) => !g.store && !g.steam && g.health.state !== "noSteam" && !!g.exe && g.exeExists;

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

  // Games come and go from elsewhere too (「添加游戏」, a game's own page): Steam's list is read again.
  const libraryId = overview.games.map((x) => x.key).join("\n");
  const [seen, setSeen] = useState(libraryId);
  useEffect(() => {
    if (seen === libraryId) return;
    setSeen(libraryId);
    if (overview.steamFound) void loadSteam();
  }, [libraryId, seen, loadSteam, overview.steamFound]);

  const actions = useSaveActions({ onOpen, onChanged: changed });
  const steamUse = useSteamUse(() => changed([]));
  const [query, setQuery] = useState("");
  const [menu, setMenu] = useState<{ at: MenuAt; items: MenuItem[] } | null>(null);
  const [toSteam, setToSteam] = useState<GameView | null>(null);
  /** The game whose cover is being picked (by key: the drawer shows the artwork as it changes). */
  const [artKey, setArtKey] = useState<string | null>(null);
  const [switching, setSwitching] = useState<Set<string>>(new Set());

  const lang = currentLang();
  const sources = useMemo(() => groupBySource(overview.games), [overview.games]);
  const appOf = useMemo(() => new Map((steam.apps ?? []).map((x) => [x.appid, x])), [steam.apps]);
  const games = useMemo(() => [...overview.games].sort((x, y) => x.name.localeCompare(y.name, lang)), [overview.games, lang]);

  // Categories: the platform that installed a game, else its source group. A source group
  // with a platform's name (the Xbox app's games added before `installedBy` was kept, a
  // group the user named "Steam") is that platform: never two chips with the same name.
  const platforms = usePlatforms();
  const categoryOf = useMemo(() => {
    const at = new Map((platforms ?? []).map((p, i) => [p.key, { p, i }]));
    const named = new Map((platforms ?? []).map((p, i) => [p.name.trim().toLocaleLowerCase(), { p, i }]));
    const ofSource = (s: SourceGroup): Category => ({ id: `s:${s.id}`, label: s.label, logo: s.logo, order: 100 + sourceRank(s), kind: kindOfSource(s) });
    const out = new Map<string, Category>();
    for (const game of games) {
      const group = sources.of.get(game.key)!;
      const e = (game.installedBy ? at.get(game.installedBy) : undefined) ?? named.get(group.id);
      out.set(game.key, e ? { id: `p:${e.p.key}`, label: e.p.name, logo: e.p.logo, order: e.i, kind: "platform" } : ofSource(group));
    }
    return out;
  }, [platforms, games, sources]);

  const [category, setCategoryState] = useState<string | null>(categoryKept);
  const setCategory = (to: string | null) => {
    categoryKept = to;
    setCategoryState(to);
  };
  // Asked from elsewhere: that category.
  useEffect(() => {
    if (!focus || focus.n <= focusDone) return;
    focusDone = focus.n;
    categoryKept = focus.category;
    setCategoryState(focus.category);
  }, [focus]);

  /** The categories, with how many games each has; the picked one stays even with none. */
  const categories = useMemo(() => {
    const by = new Map<string, Category & { n: number }>();
    for (const c of categoryOf.values()) {
      const e = by.get(c.id);
      if (e) e.n++;
      else by.set(c.id, { ...c, n: 1 });
    }
    if (category && !by.has(category)) {
      const p = platforms?.find((x) => `p:${x.key}` === category);
      if (p) by.set(category, { id: category, label: p.name, logo: p.logo, order: platforms!.indexOf(p), n: 0, kind: "platform" });
    }
    return [...by.values()].sort((x, y) => x.order - y.order || x.label.localeCompare(y.label, lang));
  }, [categoryOf, category, platforms, lang]);

  const q = query.trim().toLowerCase();
  const shown = games.filter((x) => (!q || x.name.toLowerCase().includes(q)) && (!category || categoryOf.get(x.key)?.id === category));
  const artGame = artKey ? overview.games.find((x) => x.key === artKey) : undefined;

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

  /** A game's menu: the save library's, with what this page sets per game before 「不再管理」. */
  const menuOf = (game: GameView): MenuItem[] => {
    const items = actions.menu(game, checks[game.key]);
    const own: MenuItem[] = [{ label: `${t.game.changeArt}…`, icon: "image", divider: true, onClick: () => setArtKey(game.key) }];
    if (steamable(game)) own.push({ label: t.game.addSteam, icon: "steam", onClick: () => setToSteam(game) });
    items.splice(items.length - 1, 0, ...own);
    return items;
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

  /** The saves a game has on this PC; where they are not known yet, that (its settings find them). */
  const savesHere = (game: GameView) => {
    if (!savesKnown(game)) {
      return (
        <Pill tone="warn" icon="warn" title={g.savesUnknownTitle}>
          {g.savesUnknown}
        </Pill>
      );
    }
    const c = checks[game.key];
    if (!c) return <span className="muted">—</span>;
    if (c.localFiles === 0) return <span className="muted small">{a.savesNone}</span>;
    return (
      <Stat icon="file" title={t.kit.localSaves(c.localFiles, bytes(c.localSize))}>
        {bytes(c.localSize)}
      </Stat>
    );
  };

  /** Whether a game's saves sync by themselves: a switch, or, for a game Steam installed, who keeps its saves. */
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

  /** A game and Steam: in it, to be added, or, for a game Steam installed, its Steam Cloud. */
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

  return (
    <div className="page gm">
      <header className="page-head">
        <div>
          <h1>
            {g.title} <Hint text={g.hint} />
          </h1>
          <div className="page-sub-row">
            <span className="muted">{g.subtitle}</span>
          </div>
        </div>
        <div className="head-actions">
          {games.length > 0 && (
            <div className="search">
              <Icon name="search" size={16} />
              <input placeholder={g.search} value={query} onChange={(e) => setQuery(e.target.value)} />
            </div>
          )}
          <Button kind="primary" icon="plus" onClick={onAdd}>
            {g.add}
          </Button>
        </div>
      </header>

      {(categories.length > 1 || category) && (
        <div className="chips source-chips gm-cats" role="toolbar" aria-label={g.categories}>
          <button type="button" className={`chip${!category ? " on" : ""}`} aria-pressed={!category} onClick={() => setCategory(null)}>
            {t.source.all}
            <span className="chip-count">{games.length}</span>
          </button>
          {KINDS.map((k) => {
            const list = categories.filter((c) => c.kind === k);
            if (list.length === 0) return null;
            // A label before each kind, when there are games of more than one.
            const labelled = new Set(categories.map((c) => c.kind)).size > 1;
            return (
              <span key={k} className="gm-kind" role="group" aria-label={g.kinds[k]}>
                {labelled && <span className="gm-kind-label">{g.kinds[k]}</span>}
                {list.map((c) => (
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
              </span>
            );
          })}
        </div>
      )}

      {games.length === 0 ? (
        <Empty icon="gamepad" title={g.emptyTitle}>
          <p className="muted">{g.emptyText}</p>
          <Button kind="primary" icon="plus" onClick={onAdd}>
            {g.add}
          </Button>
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
          {shown.map((game) => (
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
                    <GameTag game={game} group={sources.of.get(game.key)!} />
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
          {shown.length === 0 && <p className="muted small ag-none">{a.noMatch}</p>}
        </div>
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
