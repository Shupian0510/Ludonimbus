// Game platforms — Steam, the Xbox app, Epic, GOG, the EA app, Ubisoft
// Connect, Rockstar, Amazon Games and Battle.net — and where each one is on
// this PC (crates/core/src/stores; docs/ui-design.md §3). "Add game → Game
// platforms" shows every platform: the ones found, with where they are and
// what they installed, and the ones not found, with finding them again and
// choosing their folder by hand. The games themselves are listed on the
// Games page (Games.tsx), by platform: adding is pointing Ludonimbus to them.
// A platform's logo is its program's own icon (crates/core/src/logos.rs);
// without the program, its name alone.
import { useEffect, useMemo, useReducer, useState } from "react";
import { api, errorText, type Found, type Overview, type PlatformView, type Settings } from "../api";
import { currentLang, msg, useT } from "../i18n";
import { onPlatform, type Scan } from "./addScan";
import { Stat } from "./kit";
import { RowIcon, useOf, useSteamApps } from "./SteamGames";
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
function Place({ icon, path, title, onRemove }: { icon: string; path: string; title: string; onRemove?: () => Promise<void> }) {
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
  const known = !!p.client || p.dirs.length > 0;
  return (
    <div className="pf-places">
      {!known && !primary && <span className="muted small">{a.notFound}</span>}
      {p.client && <Place icon="drive" path={installOf(p.client)} title={a.program} />}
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

/** A game a platform installed, as "Add game" shows it. */
interface PlatformGame {
  id: string;
  name: string;
  icon: string | null;
  /** Handed to Ludonimbus (a Steam game: backed up or synced). */
  managed: boolean;
}

/** A platform's games at a glance: icon, name, and whether Ludonimbus manages it. */
function GamesGlance({ games }: { games: PlatformGame[] }) {
  const t = useT();
  const shown = games.slice(0, 30);
  return (
    <div className="pf-games">
      {shown.map((g) => (
        <span key={g.id} className={`pf-game${g.managed ? " managed" : ""}`} title={g.managed ? `${g.name}\n${t.games.managed}` : g.name}>
          <RowIcon src={g.icon} name={g.name} size={20} />
          <span className="pf-game-name">{g.name}</span>
          {g.managed && <Icon name="shield" size={13} />}
        </span>
      ))}
      {games.length > shown.length && <span className="pf-more muted small">{t.addGame.moreGames(games.length - shown.length)}</span>}
    </div>
  );
}

/**
 * "Add game → Game platforms": every platform, picked by its logo. A
 * platform found: where it is, how many games it installed and how many
 * are managed, and the Games page one click away (`onShow`). A platform not
 * found: finding it again, or choosing its folder.
 */
export function PlatformsTab({ scan, overview, onShow }: { scan: Scan; overview: Overview; onShow: (platform: string) => void }) {
  const t = useT();
  const a = t.addGame;
  const platforms = usePlatforms();
  const steam = useSteamApps(overview.steamFound);
  const { load: loadSteam } = steam;
  const [picked, setPicked] = useState<string | null>(null);

  // Each platform's games but Steam's (those are what Steam itself lists).
  const byPlatform = useMemo(() => {
    const m = new Map<string, PlatformGame[]>();
    const lang = currentLang();
    for (const f of scan.all as Found[]) {
      if (!onPlatform(f) || f.storeGame || f.storeAppid != null || !f.platform || f.platform === "steam") continue;
      const g = { id: f.id, name: f.name, icon: f.icon ?? null, managed: !!f.addedKey && scan.library.has(f.addedKey) };
      m.set(f.platform, [...(m.get(f.platform) ?? []), g]);
    }
    for (const list of m.values()) list.sort((x, y) => x.name.localeCompare(y.name, lang));
    return m;
  }, [scan.all, scan.library]);
  const steamGames = useMemo(() => {
    const lang = currentLang();
    return (steam.apps ?? [])
      .map((x) => ({ id: `steam:${x.appid}`, name: x.name, icon: x.icon ?? null, managed: useOf(x.state, x.autoSync, !!x.key) !== "none" }))
      .sort((x, y) => x.name.localeCompare(y.name, lang));
  }, [steam.apps]);

  const gamesOf = (key: string) => (key === "steam" ? steamGames : (byPlatform.get(key) ?? []));
  const found = (p: PlatformView) => (p.key === "steam" ? overview.steamFound : !!p.client || p.dirs.length > 0 || gamesOf(p.key).length > 0);
  const list = platforms ?? [];
  const current = list.find((p) => p.key === picked) ?? list.find(found) ?? list[0] ?? null;
  const counting = (key: string) => (key === "steam" ? overview.steamFound && !steam.apps : !scan.quick);

  /** After a platform's place changed: the library, the quick scan and Steam's games again. */
  const changed = async () => {
    await scan.onChanged([]);
    scan.refresh();
    if (overview.steamFound) await loadSteam();
  };

  if (!platforms) {
    return (
      <div className="center pad">
        <Spinner />
      </div>
    );
  }

  const pane = (p: PlatformView) => {
    const games = gamesOf(p.key);
    if (!found(p)) {
      return (
        <div className="pf-missing">
          <h3>
            {a.platformMissing(p.name)} <Hint text={p.key === "steam" ? a.steamMissingHint : a.platformMissingHint} />
          </h3>
          {p.key === "steam" ? <SteamPlace onChanged={changed} /> : <PlatformPlaces platform={p} onChanged={changed} primary />}
        </div>
      );
    }
    const managed = games.filter((g) => g.managed).length;
    return (
      <>
        <div className="pf-head">
          <PlatformLogo logo={p.logo} size={26} />
          <h3>{p.name}</h3>
          {counting(p.key) ? (
            <Spinner />
          ) : (
            <span className="pf-stats">
              <Stat icon="gamepad" title={a.platformGames(games.length)}>
                {a.platformGames(games.length)}
              </Stat>
              {games.length > 0 && (
                <Stat icon="shield" title={a.platformManaged(managed)}>
                  {a.platformManaged(managed)}
                </Stat>
              )}
            </span>
          )}
          <span className="grow" />
          {games.length > 0 && (
            <Button kind="primary" icon="arrow" onClick={() => onShow(p.key)}>
              {a.showInGames}
            </Button>
          )}
        </div>
        {p.key === "steam" ? <SteamPlace onChanged={changed} /> : <PlatformPlaces platform={p} onChanged={changed} />}
        {games.length > 0 ? <GamesGlance games={games} /> : !counting(p.key) && <p className="muted small pf-none">{a.platformNoGames}</p>}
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
              onClick={() => setPicked(p.key)}
              title={here ? p.name : a.platformMissing(p.name)}
            >
              <PlatformLogo logo={p.logo} />
              <span className="ag-chip-name">{p.name}</span>
              {here && <span className="ag-chip-count">{counting(p.key) ? "…" : gamesOf(p.key).length}</span>}
            </button>
          );
        })}
      </div>
      {current && (
        <div className="ag-pane pf-pane" key={current.key}>
          {pane(current)}
        </div>
      )}
    </div>
  );
}
