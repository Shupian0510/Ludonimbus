// Game platforms — Steam, the Xbox app, Epic, GOG, the EA app, Ubisoft
// Connect, Rockstar, Amazon Games and Battle.net — and where each one is on
// this PC (crates/core/src/stores; docs/ui-design.md §3). "Add game → Game
// platforms" shows every platform: the ones found, with the games they
// installed to add (one by one, ticked, or all at once) and where they are;
// the ones not found, with finding them again and choosing their folder by
// hand. The games added are what the Games page (Games.tsx) lists.
// A platform's logo is its program's own icon (crates/core/src/logos.rs);
// without the program, its name alone.
import { useEffect, useMemo, useReducer, useState } from "react";
import { api, errorText, type Found, type Overview, type PlatformView, type Settings, type SteamCloudApp, type SteamCloudDone } from "../api";
import { bytes } from "../format";
import { currentLang, msg, useT } from "../i18n";
import { offersSteamCloud } from "../steamCloudBack";
import { onPlatform, savesKnown, type Scan, steamable, SteamOffer } from "./addScan";
import { Stat } from "./kit";
import { TakeOverAllDialog } from "./SteamCloud";
import { CloudMark, RowIcon, SteamBulkBar, useOf, useSteamApps } from "./SteamGames";
import { Badge, Button, Hint, Icon, type PathChoice, PathField, samePath, Spinner, useUi } from "./ui";

/** The platforms, in their order, read once until something about them changes. */
let platformsCache: Promise<PlatformView[]> | null = null;
const listeners = new Set<() => void>();

/** Read the platforms again (a folder was chosen, one was found again): every list showing them follows. */
export function reloadPlatforms() {
  platformsCache = null;
  for (const l of listeners) l();
}

export function usePlatforms(): PlatformView[] | null {
  const [list, setList] = useState<PlatformView[] | null>(null);
  const [round, bump] = useReducer((n: number) => n + 1, 0);
  useEffect(() => {
    listeners.add(bump);
    return () => void listeners.delete(bump);
  }, []);
  useEffect(() => {
    let live = true;
    platformsCache ??= api.platforms().catch(() => []);
    platformsCache.then((l) => live && setList(l));
    return () => void (live = false);
  }, [round]);
  return list;
}

/** A platform's logo (its program's icon), or nothing when the program isn't here. */
export function PlatformLogo({ logo, size = 18 }: { logo: string | null | undefined; size?: number }) {
  const [failed, setFailed] = useState(false);
  if (!logo || failed) return null;
  return <img className="src-logo" src={logo} alt="" width={size} height={size} onError={() => setFailed(true)} />;
}

/** The platform a game belongs to, as a small tag (its logo and name), with "not installed" for saves an uninstalled game left. */
export function PlatformTag({ platform, notInstalled }: { platform: string | null; notInstalled?: boolean }) {
  const t = useT();
  const list = usePlatforms();
  const p = platform ? list?.find((x) => x.key === platform) : null;
  if (!p && !notInstalled) return null;
  return (
    <span className="ag-tag">
      {p && (
        <span className="ag-tag-main">
          <PlatformLogo logo={p.logo} size={14} />
          {p.name}
        </span>
      )}
      {notInstalled && <span className="ag-tag-state">{t.addGame.notInstalled}</span>}
    </span>
  );
}

/** The folder a platform's program is installed in (the Epic Games Launcher keeps its program a few folders down). */
const installOf = (file: string) => file.replace(/[\\/][^\\/]*$/, "").replace(/[\\/]Portal[\\/]Binaries[\\/]Win(32|64)$/i, "");

/** One place of a platform: its program's folder, or a folder its games are read from. */
export function Place({ icon, path, title, onRemove }: { icon: string; path: string; title: string; onRemove?: () => Promise<void> }) {
  const t = useT();
  const ui = useUi();
  return (
    <div className="pf-place">
      <span className="pf-place-icon" title={title}>
        <Icon name={icon} size={15} />
      </span>
      <code className="path" title={path}>
        {path}
      </code>
      <button type="button" className="icon-btn icon-btn-sm" title={t.addGame.openFolder} aria-label={t.addGame.openFolder} onClick={() => api.openPath(path).catch((e) => ui.toast(errorText(e), "bad"))}>
        <Icon name="folder" size={14} />
      </button>
      {onRemove && (
        <button type="button" className="icon-btn icon-btn-sm" title={t.addGame.removeDir} aria-label={t.addGame.removeDir} onClick={() => void onRemove()}>
          <Icon name="x" size={14} />
        </button>
      )}
    </div>
  );
}

/**
 * Where a platform other than Steam is: its program, the folders its games
 * are read from besides its own records; finding it again on every drive,
 * and choosing a folder by hand. `primary`: finding it again is the one
 * thing to do (the platform wasn't found).
 */
export function PlatformPlaces({ platform: p, onChanged, primary }: { platform: PlatformView; onChanged: () => void | Promise<void>; primary?: boolean }) {
  const t = useT();
  const a = t.addGame;
  const ui = useUi();
  const after = async () => {
    reloadPlatforms();
    await onChanged();
  };
  const find = async () => {
    try {
      const r = await api.platformFind(p.key);
      const m = msg().addGame;
      if (r.added.length > 0) ui.toast(r.added.map((d) => m.foundIn(d.path, d.games)).join("\n"));
      else if (r.games > 0 || r.client) ui.toast(m.foundNothingNew, "info");
      else ui.toast(m.foundNothing(p.name), "warn");
      await after();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };
  const pick = async () => {
    const dir = await api.pickFolder(msg().addGame.pickDirTitle(p.name));
    if (!dir) return;
    try {
      const n = await api.platformAddDir(p.key, dir);
      ui.toast(n > 0 ? msg().addGame.foundIn(dir, n) : msg().addGame.programOnly(p.name));
      await after();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };
  const remove = async (dir: string) => {
    try {
      await api.platformRemoveDir(p.key, dir);
      ui.toast(msg().addGame.dirRemoved(dir), "ok", { label: msg().savelib.undo, run: () => api.platformAddDir(p.key, dir).then(after, (e) => ui.toast(errorText(e), "bad")) });
      await after();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };
  const known = !!p.client || p.dirs.length > 0 || p.libraries.length > 0;
  return (
    <div className="pf-places">
      {!known && !primary && <span className="muted small">{a.notFound}</span>}
      {p.client && <Place icon="drive" path={installOf(p.client)} title={a.program} />}
      {p.libraries.map((d) => (
        <Place key={d} icon="library" path={d} title={a.libraryDir} />
      ))}
      {p.dirs.map((d) => (
        <Place key={d} icon="folder" path={d} title={a.chosenDir} onRemove={() => remove(d)} />
      ))}
      <div className="row">
        <Button small={!primary} kind={primary ? "primary" : undefined} icon="search" onClick={find} busyText={a.finding}>
          {a.findAgain}
        </Button>
        <Button small={!primary} icon="folder" onClick={pick}>
          {known ? a.addDir : a.pickDir}
        </Button>
      </div>
    </div>
  );
}

/** Where Steam is installed: auto-detected, found by a scan, or picked by hand (Settings → Steam, and "Add game"). */
export function SteamRootField({ settings: s, done }: { settings: Settings; done: (msg: string) => Promise<void> }) {
  const ui = useUi();
  const t = useT();
  const st = t.settings;
  const [choices, setChoices] = useState<PathChoice[] | null>(null);

  const use = async (path: string | null) => {
    try {
      const now = await api.steamSetRoot(path);
      setChoices(null);
      await done(path === null ? msg().settings.steamBackedAuto : msg().settings.steamSet(now ?? path));
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const scan = async () => {
    try {
      const found = await api.steamFindRoots();
      if (found.length === 0) {
        setChoices(null);
        ui.toast(msg().settings.steamNoneFound, "warn");
      } else if (found.length === 1 && samePath(found[0], s.steamRoot)) {
        setChoices(null);
        ui.toast(msg().settings.steamOnlyCurrent, "info");
      } else if (found.length === 1) {
        await use(found[0]);
      } else {
        setChoices(found.map((path) => ({ path })));
      }
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const pick = async () => {
    const dir = await api.pickFolder(msg().settings.steamPickTitle, s.steamRoot);
    if (dir) await use(dir);
  };

  return (
    <div className="field">
      <span>{st.steamRoot}</span>
      <PathField
        path={s.steamRoot}
        empty={t.steamPlugin.noSteam}
        badge={s.steamRoot && <Badge tone={s.steamRootCustom ? "info" : "muted"}>{s.steamRootCustom ? st.steamCustom : st.steamAuto}</Badge>}
        onScan={scan}
        onPick={pick}
        choices={choices}
        onChoose={(c) => use(c.path)}
      >
        {s.steamRoot && (
          <Button small kind="ghost" onClick={() => api.openPath(s.steamRoot!).catch((e) => ui.toast(errorText(e), "bad"))}>
            {st.open}
          </Button>
        )}
        {s.steamRootCustom && (
          <Button small kind="ghost" onClick={() => use(null)}>
            {st.steamBackAuto}
          </Button>
        )}
      </PathField>
    </div>
  );
}

/** Steam's folder in "Add game": the same field as in Settings. */
function SteamPlace({ onChanged }: { onChanged: () => void | Promise<void> }) {
  const ui = useUi();
  const [s, setS] = useState<Settings | null>(null);
  useEffect(() => {
    api.settings().then(setS, () => setS(null));
  }, []);
  if (!s) return <Spinner />;
  return (
    <SteamRootField
      settings={s}
      done={async (m) => {
        ui.toast(m);
        setS(await api.settings());
        reloadPlatforms();
        await onChanged();
      }}
    />
  );
}

/**
 * Settings → Steam: where the other game platforms are, next to Steam's
 * folder. One row each: its logo and name, its places, finding it again and
 * choosing a folder.
 */
export function OtherPlatformsPanel() {
  const t = useT();
  const st = t.settings;
  const platforms = usePlatforms();
  const others = (platforms ?? []).filter((p) => p.key !== "steam");
  return (
    <section className="panel form" id="settings-platforms">
      <div className="panel-head">
        <Icon name="library" />
        <h3>{st.platformsTitle}</h3>
        <Hint text={st.platformsHint} />
      </div>
      {!platforms && <Spinner />}
      {others.map((p) => (
        <div className="field pf-field" key={p.key}>
          <span className="pf-field-name">
            <PlatformLogo logo={p.logo} size={16} />
            {p.name}
          </span>
          <PlatformPlaces platform={p} onChanged={() => undefined} />
        </div>
      ))}
    </section>
  );
}

/** A game a platform installed, as "Add game" lists it. */
interface PlatformGame {
  id: string;
  name: string;
  icon: string | null;
  /** Its key in the library, once added. */
  key: string | null;
  /** One of Steam's own games. */
  app?: SteamCloudApp;
  /** Where its saves are isn't known, as adding it said (one of Steam's own games). */
  unknown?: boolean;
  /** Found by the scan (every other platform's games). */
  found?: Found;
}

/** It can be added as it is: not added yet, and its saves are known (Steam's own games: unless adding it said otherwise). */
const addable = (g: PlatformGame) => !g.key && ((!!g.app && !g.unknown) || (!!g.found && savesKnown(g.found)));

/** How a platform game's saves stand here: the files found, still looking, or not known yet. */
function SavesState({ f, scanning }: { f: Found; scanning: boolean }) {
  const t = useT();
  const a = t.addGame;
  if (f.saveFiles > 0) {
    return (
      <Stat icon="file" title={a.localSaves(f.saveFiles)}>
        {bytes(f.saveBytes)}
      </Stat>
    );
  }
  if (scanning) return <Spinner />;
  return <span className="muted small">{savesKnown(f) ? a.savesNone : a.savesUnknown}</span>;
}

/** Back up or Sync: what a Steam game is set to once added. */
function SteamAs({ value, onChange }: { value: "backup" | "sync"; onChange: (v: "backup" | "sync") => void }) {
  const u = useT().steamUse;
  return (
    <div className="seg seg-text steam-use" role="radiogroup">
      {(
        [
          ["backup", u.backup, u.backupTitle],
          ["sync", u.sync, u.syncTitle],
        ] as const
      ).map(([id, label, title]) => (
        <button type="button" key={id} role="radio" aria-checked={value === id} className={`seg-opt-${id}${value === id ? " on" : ""}`} title={title} onClick={() => onChange(id)}>
          {label}
        </button>
      ))}
    </div>
  );
}

/**
 * "Add game → Game platforms": every platform, picked by its logo. A
 * platform found: its games, each added one click or ticked and added
 * together, all of them at once, with what to set as they are added (a
 * Steam game: Back up or Sync; any other: add it to Steam too). Where the
 * platform is, folded under its games. A platform not found: finding it
 * again, or choosing its folder. Games added here are what the Games page
 * lists (`onShow` opens it on the platform; `onOpen` opens one game).
 */
export function PlatformsTab({
  scan,
  overview,
  onShow,
  onOpen,
  onAddedOne,
}: {
  scan: Scan;
  overview: Overview;
  onShow: (platform: string) => void;
  onOpen: (key: string) => void;
  /** One game added by its row's button: what's left to set for it. */
  onAddedOne?: (key: string) => void;
}) {
  const t = useT();
  const a = t.addGame;
  const u = t.steamUse;
  const ui = useUi();
  const platforms = usePlatforms();
  const steam = useSteamApps(overview.steamFound);
  const { load: loadSteam } = steam;
  const [picked, setPicked] = useState<string | null>(null);
  const [filter, setFilter] = useState("");
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [steamAs, setSteamAs] = useState<"backup" | "sync">("backup");
  const [alsoSteam, setAlsoSteam] = useState(false);
  const [takeOver, setTakeOver] = useState<SteamCloudApp[] | null>(null);

  // Each platform's games but Steam's own (those are what Steam itself lists).
  const byPlatform = useMemo(() => {
    const m = new Map<string, PlatformGame[]>();
    for (const f of scan.all) {
      if (!onPlatform(f) || f.storeGame || f.storeAppid != null || !f.platform || f.platform === "steam") continue;
      const key = f.addedKey && scan.library.has(f.addedKey) ? f.addedKey : null;
      m.set(f.platform, [...(m.get(f.platform) ?? []), { id: f.id, name: f.name, icon: f.icon ?? null, key, found: f }]);
    }
    return m;
  }, [scan.all, scan.library]);
  const steamGames = useMemo(
    () =>
      (steam.apps ?? []).map((x) => ({
        id: `steam:${x.appid}`,
        name: x.name,
        // The icon chosen in Ludonimbus, else the one Steam keeps.
        icon: overview.games.find((g) => g.key === x.key)?.art.icon ?? x.icon ?? null,
        key: x.key,
        app: x,
        unknown: scan.steamUnknown.has(x.appid),
      })),
    [steam.apps, overview.games, scan.steamUnknown],
  );

  const gamesOf = (key: string): PlatformGame[] => (key === "steam" ? steamGames : (byPlatform.get(key) ?? []));
  const found = (p: PlatformView) => (p.key === "steam" ? overview.steamFound : !!p.client || p.dirs.length > 0 || p.libraries.length > 0 || gamesOf(p.key).length > 0);
  const list = platforms ?? [];
  const current = list.find((p) => p.key === picked) ?? list.find(found) ?? list[0] ?? null;
  const counting = (key: string) => (key === "steam" ? overview.steamFound && !steam.apps : !scan.quick);

  const pick = (key: string) => {
    setPicked(key);
    setSelected(new Set());
    setFilter("");
  };
  const toggle = (id: string) =>
    setSelected((s) => {
      const next = new Set(s);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });

  /** After a platform's place changed: the library, the quick scan and Steam's games again. */
  const changed = async () => {
    await scan.onChanged([]);
    await Promise.all([scan.refresh(), overview.steamFound ? loadSteam() : null]);
  };

  /** Looking for a game's saves: one the scan found, or one of Steam's own. */
  const findSaves = async (g: PlatformGame) => {
    try {
      const f = g.found ?? (g.app ? await api.steamCloudFound(g.app.appid) : null);
      if (f) scan.setFinder(f);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  /** Games whose saves nothing knows: their rows offer to look for them; one added alone is looked for at once. */
  const savesToFind = async (done: SteamCloudDone[], one: PlatformGame | null) => {
    const unknown = done.filter((d) => d.savesUnknown).map((d) => d.appid);
    if (unknown.length === 0) return;
    scan.addSteamUnknown(unknown);
    if (one) await findSaves(one);
    else ui.toast(msg().addGame.steamUnknown(unknown.length), "warn");
  };

  /** Add Steam's own games, as Back up; to Sync, the ones Steam Cloud keeps go through taking them over. */
  const addSteam = async (apps: SteamCloudApp[], as: "backup" | "sync", one: PlatformGame | null) => {
    try {
      const done = await api.steamCloudAdd(apps.map((x) => x.appid));
      const ok = done.filter((d) => d.key && !d.error);
      await savesToFind(done, one);
      const failed = done.filter((d) => d.error && !d.savesUnknown).map((d) => `${apps.find((x) => x.appid === d.appid)?.name ?? d.appid}：${d.error}`);
      if (ok.length === 1) ui.toast(msg().addGame.added(apps.find((x) => x.appid === ok[0].appid)?.name ?? ""));
      else if (ok.length > 1) ui.toast(msg().addGame.addedMany(ok.length));
      if (failed.length) ui.toast(failed.join("\n"), "bad");
      await loadSteam();
      await scan.onChanged(ok.map((d) => d.key!));
      if (as === "sync" && ok.length > 0) {
        const fresh = await api.steamCloudApps();
        const toTake = fresh.filter((x) => x.key && x.state === "backup" && ok.some((d) => d.appid === x.appid));
        if (toTake.length > 0) setTakeOver(toTake);
      }
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };
  /** Add the scan's games; then, when asked, add the ones that can be to Steam. */
  const addFound = async (games: Found[], toSteam: boolean) => {
    const done = await scan.add(games);
    const candidates = done.filter((d) => steamable(d.f)).map((d) => ({ key: d.key, name: d.name }));
    if (toSteam && candidates.length > 0) scan.setToSteam(candidates);
    return done;
  };
  const add = async (games: PlatformGame[], opts: { steamAs: "backup" | "sync"; toSteam: boolean }) => {
    const apps = games.flatMap((g) => (g.app ? [g.app] : []));
    const scanned = games.flatMap((g) => (g.found ? [g.found] : []));
    if (apps.length) await addSteam(apps, opts.steamAs, games.length === 1 ? games[0] : null);
    if (scanned.length) {
      const done = await addFound(scanned, opts.toSteam);
      // One game, by its own button: what's left to set for it (its saves, Steam, its cover).
      if (games.length === 1 && done.length === 1 && !opts.toSteam) onAddedOne?.(done[0].key);
    }
    setSelected((s) => new Set([...s].filter((id) => !games.some((g) => g.id === id))));
  };

  if (!platforms) {
    return (
      <div className="center pad">
        <Spinner />
      </div>
    );
  }

  const pane = (p: PlatformView) => {
    const isSteam = p.key === "steam";
    if (!found(p)) {
      return (
        <div className="pf-missing">
          <h3>
            {a.platformMissing(p.name)} <Hint text={isSteam ? a.steamMissingHint : a.platformMissingHint} />
          </h3>
          {isSteam ? <SteamPlace onChanged={changed} /> : <PlatformPlaces platform={p} onChanged={changed} primary />}
        </div>
      );
    }
    const games = gamesOf(p.key);
    const lang = currentLang();
    const q = filter.trim().toLowerCase();
    // The ones still to add first, then the ones added; by name.
    const shown = games
      .filter((g) => !q || g.name.toLowerCase().includes(q))
      .sort((x, y) => Number(!!x.key) - Number(!!y.key) || x.name.localeCompare(y.name, lang));
    const added = games.filter((g) => g.key).length;
    const toAdd = games.filter(addable);
    const chosen = games.filter((g) => selected.has(g.id) && addable(g));
    const shownToAdd = shown.filter(addable);
    const allTicked = shownToAdd.length > 0 && shownToAdd.every((g) => selected.has(g.id));
    // Where its games are first (the folder it installs to), else its program.
    const where = isSteam ? null : (p.libraries[0] ?? p.dirs[0] ?? (p.client ? installOf(p.client) : null));
    return (
      <>
        <div className="pf-head">
          <PlatformLogo logo={p.logo} size={26} />
          <h3>{p.name}</h3>
          {counting(p.key) || scan.refreshing ? (
            <Spinner />
          ) : (
            <span className="pf-stats">
              <Stat icon="gamepad" title={a.platformGames(games.length)}>
                {a.platformGames(games.length)}
              </Stat>
              {games.length > 0 && (
                <Stat icon="shield" title={a.platformAdded(added)}>
                  {a.platformAdded(added)}
                </Stat>
              )}
            </span>
          )}
          <span className="grow" />
          {added > 0 && (
            <button type="button" className="link small" onClick={() => onShow(p.key)}>
              {a.showInGames}
            </button>
          )}
          {!isSteam && toAdd.length > 1 && (
            <Button small icon="plus" title={a.addAllTitle} onClick={() => add(toAdd, { steamAs, toSteam: alsoSteam })} busyText={a.adding}>
              {a.addAll(toAdd.length)}
            </Button>
          )}
        </div>
        {isSteam && steam.apps && steam.apps.length > 0 && <SteamBulkBar apps={steam.apps} onChanged={changed} onUnknown={(done) => savesToFind(done, null)} />}
        <details className="pf-where" open={games.length === 0}>
          <summary>
            <span>{a.where}</span>
            {where && <code className="path">{where}</code>}
          </summary>
          {isSteam ? <SteamPlace onChanged={changed} /> : <PlatformPlaces platform={p} onChanged={changed} />}
        </details>
        {games.length === 0 ? (
          !counting(p.key) && <p className="muted small pf-none">{a.platformNoGames}</p>
        ) : (
          <>
            <div className="pf-list-head">
              {games.length > 8 && <input className="input pf-filter" placeholder={a.filter} value={filter} onChange={(e) => setFilter(e.target.value)} />}
              <span className="grow" />
              {shownToAdd.length > 1 && (
                <button
                  type="button"
                  className="link small"
                  onClick={() => setSelected((s) => (allTicked ? new Set([...s].filter((id) => !shownToAdd.some((g) => g.id === id))) : new Set([...s, ...shownToAdd.map((g) => g.id)])))}
                >
                  {allTicked ? a.selectNone : a.selectAll}
                </button>
              )}
            </div>
            <div className="ag-list">
              {shown.map((g) => {
                const can = addable(g);
                const on = selected.has(g.id);
                return (
                  <div key={g.id} className={`ag-row ag-row-game${on ? " picked" : ""}${g.key ? " added" : ""}`} onClick={() => can && toggle(g.id)}>
                    <span className="ag-check">{can && <input type="checkbox" checked={on} onChange={() => toggle(g.id)} onClick={(e) => e.stopPropagation()} aria-label={g.name} />}</span>
                    <RowIcon src={g.icon} name={g.name} />
                    <span className="ag-name" title={g.found?.exe ?? g.name}>
                      {g.name}
                    </span>
                    <span className="ag-cell">{g.unknown && !g.key ? <span className="muted small">{a.savesUnknown}</span> : g.app ? <CloudMark app={g.app} /> : g.found && <SavesState f={g.found} scanning={scan.scanning} />}</span>
                    <span className="ag-action" onClick={(e) => e.stopPropagation()}>
                      {g.key ? (
                        <>
                          <span className="muted small">{g.app ? { none: u.none, backup: u.backup, sync: u.sync, unsynced: u.unsynced }[useOf(g.app.state, g.app.autoSync, true, offersSteamCloud(g.app))] : a.groupAddedShort}</span>
                          <Button small kind="ghost" onClick={() => onOpen(g.key!)}>
                            {a.view}
                          </Button>
                        </>
                      ) : can ? (
                        <Button small icon="plus" onClick={() => add([g], { steamAs: "backup", toSteam: false })} busyText={a.adding}>
                          {a.addOne}
                        </Button>
                      ) : (
                        <Button small icon="search" onClick={() => findSaves(g)}>
                          {a.pickSaves}
                        </Button>
                      )}
                    </span>
                  </div>
                );
              })}
              {shown.length === 0 && <p className="muted small ag-none">{a.noMatch}</p>}
            </div>
          </>
        )}
        {chosen.length > 0 && (
          <div className="scan-foot">
            <span>{a.selected(chosen.length)}</span>
            {isSteam ? (
              <span className="pf-as">
                {a.addAs}
                <SteamAs value={steamAs} onChange={setSteamAs} />
              </span>
            ) : (
              chosen.some((g) => g.found && steamable(g.found)) && (
                <label className="check-line pf-also">
                  <input type="checkbox" checked={alsoSteam} onChange={(e) => setAlsoSteam(e.target.checked)} />
                  {a.alsoSteam}
                  <Hint text={a.alsoSteamHint} />
                </label>
              )
            )}
            <Button kind="primary" icon="plus" onClick={() => add(chosen, { steamAs, toSteam: alsoSteam })} busyText={a.adding}>
              {a.addN(chosen.length)}
            </Button>
          </div>
        )}
      </>
    );
  };

  return (
    <div className="ag-platforms">
      <div className="ag-chips" role="tablist">
        {list.map((p) => {
          const on = current?.key === p.key;
          const here = found(p);
          return (
            <button
              key={p.key}
              type="button"
              role="tab"
              aria-selected={on}
              className={`ag-chip${on ? " on" : ""}${here ? "" : " missing"}`}
              onClick={() => pick(p.key)}
              title={here ? p.name : a.platformMissing(p.name)}
            >
              <PlatformLogo logo={p.logo} />
              <span className="ag-chip-name">{p.name}</span>
              {here && <span className="ag-chip-count">{counting(p.key) ? "…" : gamesOf(p.key).length}</span>}
            </button>
          );
        })}
      </div>
      <SteamOffer scan={scan} />
      {current && (
        <div className="ag-pane pf-pane" key={current.key}>
          {pane(current)}
        </div>
      )}
      {takeOver && (
        <TakeOverAllDialog
          games={takeOver}
          onClose={() => setTakeOver(null)}
          onDone={async (done) => {
            setTakeOver(null);
            const ok = done.filter((d) => !d.error).length;
            ui.toast(msg().steamUse.allSynced(ok), ok > 0 ? "ok" : "warn");
            const left = done.filter((d) => d.error).map((d) => `${takeOver.find((x) => x.appid === d.appid)?.name ?? d.appid}：${d.error}`);
            if (left.length) ui.toast(left.join("\n"), "warn");
            await loadSteam();
            await scan.onChanged([]);
          }}
        />
      )}
    </div>
  );
}
