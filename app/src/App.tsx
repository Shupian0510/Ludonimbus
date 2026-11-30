import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { withActivity } from "./activity";
import { api, errorText, GameView, inTauri, Overview, StatusReport, SyncEvent, UpdateInfo } from "./api";
import { ActivityBar, ActivityLine } from "./components/Activity";
import { AddGame } from "./components/AddGame";
import { Onboarding } from "./components/Onboarding";
import { scene, SCENE_ADD, SCENE_GAME, SCENE_SETTINGS } from "./scene";
import { MediaHub } from "./components/MediaHub";
import { Devices } from "./components/Devices";
import { CloudGameDetail } from "./components/CloudGameDetail";
import { GameDetail } from "./components/GameDetail";
import { Games, type GamesFocus } from "./components/Games";
import { Library, LibrarySkeleton } from "./components/Library";
import { SyncCenter } from "./components/SyncCenter";
import { SettingsPage, type SettingsSection } from "./components/Settings";
import { DeviceChip, learnDeviceKinds } from "./components/kit";
import { Alert, Icon, Spinner, useUi } from "./components/ui";
import { UpdateDialog } from "./components/Update";
import { outcomeText } from "./format";
import { notBackedUp } from "./syncRule";
import { msg, useT } from "./i18n";
import { useTauriEvent } from "./useTauriEvent";
import { useWindowVisible } from "./useWindowVisible";

export type Page =
  | { name: "library" }
  | { name: "games" }
  | { name: "sync" }
  | { name: "media" }
  | { name: "game"; key: string; from?: GameFrom }
  | { name: "devices" }
  | { name: "settings"; section?: SettingsSection };

/** The list a game's page was opened from, other than the save library: where its "back" goes. */
type GameFrom = "games" | "sync" | "media" | "devices";

/** `onHandheld`: switch this window to the handheld view. */
export default function App({ onHandheld }: { onHandheld?: () => void }) {
  const ui = useUi();
  const t = useT();
  const visible = useWindowVisible();
  const visibleRef = useRef(visible);
  visibleRef.current = visible;
  const dirtyReload = useRef(false);
  const dirtyChecks = useRef<Set<string>>(new Set());
  const lastCheckAllAt = useRef(0);

  const [overview, setOverview] = useState<Overview | null>(null);
  const [checks, setChecks] = useState<Record<string, StatusReport>>({});
  const [checking, setChecking] = useState<Record<string, boolean>>({});
  const [page, setPage] = useState<Page>({ name: "library" });
  const [adding, setAdding] = useState(false);
  /** A category the Games page is asked to show ("Add game → Game platforms"). */
  const [gamesFocus, setGamesFocus] = useState<GamesFocus | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [update, setUpdate] = useState<UpdateInfo | null>(null);
  const [showUpdate, setShowUpdate] = useState(false);
  const [guide, setGuide] = useState(false);
  const [statusesReady, setStatusesReady] = useState(false);
  const [sideMini, setSideMini] = useState(() => {
    try {
      return localStorage.getItem("ln.sidebarCollapsed") === "1";
    } catch {
      return false;
    }
  });
  const toggleSide = () => {
    setSideMini((v) => {
      const next = !v;
      try {
        localStorage.setItem("ln.sidebarCollapsed", next ? "1" : "0");
      } catch {
        /* ignore */
      }
      return next;
    });
  };
  const checkingRef = useRef<Record<string, boolean>>({});

  const reload = useCallback(async () => {
    try {
      const o = await api.overview();
      setOverview(o);
      setLoadError(null);
      learnDeviceKinds([{ name: o.deviceName, kind: o.deviceKind }]);
      setChecks((prev) => {
        const next = { ...prev };
        for (const g of o.games) if (!next[g.key] && g.lastCheck) next[g.key] = g.lastCheck;
        return next;
      });
      return o;
    } catch (e) {
      setLoadError(errorText(e));
      return null;
    }
  }, []);

  const check = useCallback(async (key: string) => {
    if (checkingRef.current[key]) return;
    checkingRef.current[key] = true;
    setChecking((c) => ({ ...c, [key]: true }));
    try {
      const r = await api.check(key);
      setChecks((c) => ({ ...c, [key]: r }));
    } catch {
      /* shown on the card via lastError */
    } finally {
      checkingRef.current[key] = false;
      setChecking((c) => ({ ...c, [key]: false }));
    }
  }, []);

  const checkAll = useCallback(
    async (games: GameView[]) => {
      lastCheckAllAt.current = Date.now();
      if (games.length === 0) return;
      const queue = [...games];
      // Quiet: the bar at the top fills as the checks come back, without a word in the sidebar.
      await withActivity(msg().hub.activity.checking, { total: games.length, quiet: true }, async (a) => {
        let done = 0;
        const workers = Array.from({ length: 3 }, async () => {
          while (queue.length) {
            const g = queue.shift()!;
            await check(g.key);
            a.step(++done);
          }
        });
        await Promise.all(workers);
      });
    },
    [check],
  );

  /** Fetch the cloud's game list (games this PC doesn't have, links made elsewhere). */
  const refreshCloud = useCallback(async () => {
    try {
      await api.refreshCloudLibrary();
      await reload();
    } catch {
      /* offline: the library keeps the last list */
    }
  }, [reload]);

  const refresh = useCallback(async () => {
    const o = await reload();
    refreshCloud();
    if (o) await checkAll(o.games);
  }, [reload, refreshCloud, checkAll]);

  // While hidden in the tray, defer UI-only refreshes until the window reopens.
  const scheduleRefresh = useCallback(
    (key?: string) => {
      if (!visibleRef.current) {
        dirtyReload.current = true;
        if (key) dirtyChecks.current.add(key);
        return;
      }
      void reload();
      if (key) void check(key);
    },
    [reload, check],
  );

  useTauriEvent("library-changed", () => scheduleRefresh());
  // Clicked in Steam (Millennium plugin): show that game immediately.
  useTauriEvent<string>("open-game", (key) => {
    setAdding(false);
    setPage({ name: "game", key });
    void reload();
    void check(key);
  });
  useTauriEvent<string>("game-stopped", (key) => scheduleRefresh(key));
  useTauriEvent<SyncEvent>("sync-finished", ({ key, name, outcome, error }) => {
    if (visibleRef.current) {
      if (error) ui.toast(msg().app.backgroundSyncFailed(name, error), "bad");
      else if (outcome && outcome.kind !== "upToDate" && outcome.kind !== "skipped")
        ui.toast(outcomeText(outcome, name), outcome.kind === "conflict" || outcome.kind === "changed" ? "warn" : outcome.kind === "queued" || outcome.kind === "offline" ? "info" : "ok");
    }
    scheduleRefresh(key);
  });

  // Initial load (runs once when the window first becomes visible).
  const initialLoaded = useRef(false);
  useEffect(() => {
    if (!visible) return;
    if (!initialLoaded.current) {
      initialLoaded.current = true;
      refresh().finally(() => setStatusesReady(true));
    } else if (dirtyReload.current || dirtyChecks.current.size > 0 || Date.now() - lastCheckAllAt.current > 10 * 60 * 1000) {
      const fullRecheck = Date.now() - lastCheckAllAt.current > 10 * 60 * 1000;
      const keys = [...dirtyChecks.current];
      dirtyReload.current = false;
      dirtyChecks.current.clear();
      if (fullRecheck) {
        void refresh();
      } else {
        void reload();
        for (const k of keys) void check(k);
      }
    }

    // Periodic UI refreshes run ONLY while the desktop window is visible.
    const timer = setInterval(() => reload(), 30000);
    const recheck = setInterval(() => {
      refreshCloud();
      reload().then((o) => o && checkAll(o.games));
    }, 10 * 60 * 1000);
    return () => {
      clearInterval(timer);
      clearInterval(recheck);
    };
  }, [visible, refresh, refreshCloud, reload, check, checkAll]);

  // First-run guide: only for someone who has not used Ludonimbus yet.
  const guideChecked = useRef(false);
  useEffect(() => {
    if (!overview || guideChecked.current) return;
    guideChecked.current = true;
    api.onboarding().then(
      (o) => {
        const preview = !inTauri && (new URLSearchParams(location.search).has("guide") || (scene() ?? "").startsWith("guide-"));
        if (!o.doneAt && (preview || (overview.cloud.kind === "none" && overview.games.length === 0))) setGuide(true);
      },
      () => undefined,
    );
  }, [overview]);

  // Browser preview: ?scene=… opens a screen directly (docs screenshots).
  const sceneApplied = useRef(false);
  useEffect(() => {
    if (!overview || sceneApplied.current) return;
    sceneApplied.current = true;
    const s = scene();
    if (!s) return;
    if (SCENE_GAME[s]) setPage({ name: "game", key: SCENE_GAME[s] });
    else if (s in SCENE_SETTINGS) setPage({ name: "settings" });
    else if (s === "sync-center") setPage({ name: "sync" });
    else if (s === "collection" || s === "media") setPage({ name: "media" });
    else if (s === "devices") setPage({ name: "devices" });
    else if (s === "games") setPage({ name: "games" });
    else if (s === "games-steam") {
      // The Games page on Steam's games, as "Add game → Game platforms" opens it.
      setGamesFocus({ category: "p:steam", n: 1 });
      setPage({ name: "games" });
    }
    else if (SCENE_ADD[s]) addGame();
  }, [overview]);

  /** 「添加游戏」: the add dialog, over the page that lists this PC's games. */
  const addGame = () => {
    setPage({ name: "games" });
    setAdding(true);
  };

  const finishGuide = async (usage: string[], next: "library" | "scan" | "settings") => {
    setGuide(false);
    await api.finishOnboarding(usage).catch(() => undefined);
    if (next === "scan") {
      addGame();
    } else if (next === "settings") {
      setPage({ name: "settings" });
    }
  };

  // Check for app updates only while visible, shortly after first open and every 6 hours.
  const lastUpdateCheck = useRef(0);
  useEffect(() => {
    if (!visible) return;
    const run = () => {
      lastUpdateCheck.current = Date.now();
      api.checkUpdate().then(
        (u) => setUpdate(u.available ? u : null),
        () => undefined,
      );
    };
    const elapsed = Date.now() - lastUpdateCheck.current;
    const first = lastUpdateCheck.current === 0 ? setTimeout(run, 4000) : elapsed >= 6 * 3600 * 1000 ? setTimeout(run, 1000) : null;
    const timer = setInterval(run, 6 * 3600 * 1000);
    return () => {
      if (first) clearTimeout(first);
      clearInterval(timer);
    };
  }, [visible]);

  // Saves here the cloud doesn't have go up by themselves while the window is
  // open (docs/plan-positioning.md: uploading is always automatic): nothing
  // for the user to press, so it isn't "待处理". One game at a time; each is
  // tried once per state of its saves, so one that can't go up (offline, a
  // conflict) isn't tried in a loop. Games that are running, paused or with
  // auto-sync off are left alone. Never writes into a game's saves.
  const uploadTried = useRef<Record<string, string>>({});
  const uploading = useRef(false);
  useEffect(() => {
    if (!overview || !visible || uploading.current || scene()) return;
    if (overview.cloud.kind === "none" || overview.cloud.error || overview.paused) return;
    const stamp = (g: GameView) => `${checks[g.key]?.status}:${checks[g.key]?.localHash ?? ""}`;
    const todo = overview.games.filter((g) => {
      const c = checks[g.key];
      if (!c || g.running || !g.autoSync || checking[g.key]) return false;
      if (c.status !== "localChanged" && c.status !== "notUploaded") return false;
      return uploadTried.current[g.key] !== stamp(g);
    });
    if (todo.length === 0) return;
    uploading.current = true;
    void (async () => {
      try {
        await withActivity(msg().hub.activity.uploading, { total: todo.length }, async (a) => {
          for (const [i, g] of todo.entries()) {
            a.step(i, g.name, [g.key]);
            uploadTried.current[g.key] = stamp(g);
            try {
              const { check: report } = await api.uploadGame(g.key);
              setChecks((c) => ({ ...c, [g.key]: report }));
            } catch {
              /* stays as it is: the game's page says why */
            }
          }
          a.step(todo.length);
        });
      } finally {
        uploading.current = false;
        await reload();
      }
    })();
  }, [overview, checks, checking, visible, reload]);

  // Games that wait for a decision (the sidebar badge): never the ones that only have to upload.
  const attentionCount = useMemo(() => {
    if (!overview) return 0;
    let n = 0;
    for (const g of overview.games) {
      if (g.running || notBackedUp(g)) continue;
      const st = checks[g.key]?.status;
      const badHealth = ["changed", "runnerMoved", "shortcutMissing"].includes(g.health.state) || (!g.exeExists && !!g.exe);
      const actionable = st === "conflict" || !!g.conflict || st === "savesMissing" || st === "error" || ((st === "cloudNewer" || st === "canRestore") && !g.autoPull) || badHealth;
      if (actionable) n++;
    }
    return n;
  }, [overview, checks]);

  const game = page.name === "game" ? overview?.games.find((g) => g.key === page.key) : undefined;
  const cloudGame = page.name === "game" && !game ? overview?.cloudOnly.find((g) => g.key === page.key) : undefined;
  const openGame = (key: string) => setPage({ name: "game", key });
  /** Where the game page in front goes back to. */
  const gameFrom = page.name === "game" ? page.from : undefined;
  const backPage: Page = gameFrom ? { name: gameFrom } : { name: "library" };

  // A page opens at its top; going back to a list lands where it was left (a card at the bottom of the library, its page, back).
  const mainRef = useRef<HTMLElement>(null);
  const scrolls = useRef<Record<string, number>>({});
  const pageId = page.name === "game" ? `game:${page.key}` : page.name;
  /** Where a page that is still loading will go back to, once it is tall enough. */
  const landing = useRef<number | null>(null);
  useLayoutEffect(() => {
    const el = mainRef.current;
    if (!el) return;
    const want = pageId.startsWith("game:") ? 0 : (scrolls.current[pageId] ?? 0);
    el.scrollTop = want;
    if (el.scrollTop >= want - 1) return;
    // The page reads its content first (the devices, the games of this PC): go
    // there as it comes in, unless the user scrolls meanwhile.
    landing.current = want;
    const stop = () => {
      landing.current = null;
      seen.disconnect();
      clearTimeout(timer);
      for (const e of ["wheel", "pointerdown", "keydown"]) el.removeEventListener(e, stop);
    };
    const seen = new MutationObserver(() => {
      el.scrollTop = want;
      if (el.scrollTop >= want - 1) stop();
    });
    seen.observe(el, { childList: true, subtree: true });
    const timer = setTimeout(stop, 5000);
    for (const e of ["wheel", "pointerdown", "keydown"]) el.addEventListener(e, stop, { passive: true });
    return stop;
  }, [pageId]);

  return (
    <div className={`app${sideMini ? " side-mini" : ""}`}>
      <ActivityBar />
      <aside className={`sidebar${sideMini ? " mini" : ""}`} aria-label="Primary navigation">
        <div className="brand" title="Ludonimbus">
          <img src="/app-icon-small.svg" alt="" width={28} height={28} />
          <div className="brand-text">
            <span className="brand-name">Ludonimbus</span>
          </div>
        </div>
        <nav className="nav-primary">
          <NavItem
            icon="library"
            label={t.app.nav.library}
            active={page.name === "library" || (page.name === "game" && !page.from)}
            mini={sideMini}
            onClick={() => setPage({ name: "library" })}
          />
          <NavItem
            icon="gamepad"
            label={t.app.nav.games}
            active={page.name === "games" || (page.name === "game" && page.from === "games")}
            mini={sideMini}
            onClick={() => setPage({ name: "games" })}
          />
          <NavItem
            icon="activity"
            label={t.app.nav.sync}
            badge={attentionCount > 0 ? attentionCount : undefined}
            active={page.name === "sync" || (page.name === "game" && page.from === "sync")}
            mini={sideMini}
            onClick={() => setPage({ name: "sync" })}
          />
          <NavItem
            icon="git-branch"
            label={t.app.nav.devices}
            active={page.name === "devices" || (page.name === "game" && page.from === "devices")}
            mini={sideMini}
            onClick={() => setPage({ name: "devices" })}
          />
          <NavItem
            icon="trophy"
            label={t.app.nav.media}
            active={page.name === "media" || (page.name === "game" && page.from === "media")}
            mini={sideMini}
            onClick={() => setPage({ name: "media" })}
          />
        </nav>
        <div className="sidebar-foot">
          {update && (
            <button
              type="button"
              className="update-chip"
              title={t.app.updateAvailable(update.version)}
              aria-label={t.app.updateAvailable(update.version)}
              onClick={() => setShowUpdate(true)}
            >
              <Icon name="download" size={15} />
              <span className="nav-label">{t.app.updateAvailable(update.version)}</span>
            </button>
          )}
          {overview && (
            <div className="vault-card">
              <button
                type="button"
                className={`cloud-chip ${overview.cloud.kind === "none" || overview.cloud.error ? "off" : "on"}`}
                title={
                  overview.cloud.kind === "none"
                    ? t.app.cloud.none
                    : overview.cloud.error
                      ? t.app.cloud.reconnect
                      : overview.cloud.label ?? t.cloudNames[overview.cloud.kind]
                }
                onClick={() => setPage({ name: "settings", section: "cloud" })}
              >
                <span className="cloud-dot" aria-hidden />
                <Icon name="cloud" size={15} />
                <span className="nav-label">
                  {overview.cloud.kind === "none"
                    ? t.app.cloud.none
                    : overview.cloud.error
                      ? t.app.cloud.reconnect
                      : overview.cloud.kind === "googleDrive"
                        ? overview.cloud.label ?? "Google Drive"
                        : overview.cloud.kind === "baiduPan"
                          ? overview.cloud.label ?? t.cloudNames.baiduPan
                          : overview.cloud.kind === "quark"
                            ? t.cloudNames.quark
                            : overview.cloud.kind === "webDav"
                              ? "WebDAV"
                              : overview.cloud.kind === "s3"
                                ? t.app.cloud.s3
                                : t.app.cloud.folder}
                </span>
              </button>
              {!sideMini && (
                <div className="device-row">
                  <DeviceChip name={overview.deviceName} kind={overview.deviceKind} here />
                </div>
              )}
              <ActivityLine mini={sideMini} />
            </div>
          )}
          <div className="sidebar-sep" aria-hidden />
          <div className="sidebar-util">
            {onHandheld && <NavItem icon="dev-handheld" label={t.app.nav.handheld} active={false} mini={sideMini} onClick={onHandheld} />}
            <NavItem icon="settings" label={t.app.nav.settings} active={page.name === "settings"} mini={sideMini} onClick={() => setPage({ name: "settings" })} />
            <NavItem
              icon={sideMini ? "sidebar-open" : "sidebar-close"}
              label={sideMini ? t.app.nav.expand : t.app.nav.collapse}
              active={false}
              mini={sideMini}
              onClick={toggleSide}
            />
          </div>
        </div>
      </aside>

      <main className="main" ref={mainRef} onScroll={(e) => landing.current == null && (scrolls.current[pageId] = e.currentTarget.scrollTop)}>
        {loadError && (
          <Alert tone="bad" className="app-error">
            {t.app.loadFailed(loadError)}
          </Alert>
        )}
        {!overview && !loadError && page.name === "library" && <LibrarySkeleton />}
        {!overview && !loadError && page.name !== "library" && (
          <div className="center">
            <Spinner />
          </div>
        )}
        {overview && page.name === "library" && (
          <Library
            overview={overview}
            checks={checks}
            checking={checking}
            onOpen={(key) => setPage({ name: "game", key })}
            onAdd={addGame}
            onRefresh={refreshCloud}
            onChanged={async (keys) => {
              await reload();
              for (const k of keys) check(k);
            }}
            onSettings={() => setPage({ name: "settings", section: "cloud" })}
            statusesReady={statusesReady}
            onChecks={async (reports) => {
              setChecks((c) => ({ ...c, ...reports }));
              await reload();
            }}
          />
        )}
        {overview && page.name === "games" && (
          <Games
            overview={overview}
            checks={checks}
            onOpen={(key) => setPage({ name: "game", key, from: "games" })}
            onAdd={() => setAdding(true)}
            onChanged={async (keys) => {
              await reload();
              for (const k of keys) check(k);
            }}
            focus={gamesFocus}
          />
        )}
        {overview && page.name === "sync" && (
          <SyncCenter
            overview={overview}
            checks={checks}
            checking={checking}
            onOpen={(key) => setPage({ name: "game", key, from: "sync" })}
            onRefresh={refresh}
            onChanged={async (keys) => {
              await reload();
              for (const k of keys) check(k);
            }}
            onChecks={async (reports) => {
              setChecks((c) => ({ ...c, ...reports }));
              await reload();
            }}
            onSettings={() => setPage({ name: "settings", section: "cloud" })}
          />
        )}
        {overview && page.name === "media" && <MediaHub overview={overview} onOpen={(key) => setPage({ name: "game", key, from: "media" })} />}
        {overview && page.name === "game" && game && (
          <GameDetail
            key={game.key}
            game={game}
            overview={overview}
            check={checks[game.key]}
            checking={!!checking[game.key]}
            backLabel={gameFrom ? t.app.nav[gameFrom] : t.library.title}
            setup={gameFrom === "games"}
            onBack={() => setPage(backPage)}
            onOpen={openGame}
            onChanged={async () => {
              await reload();
              await check(game.key);
            }}
            onRemoved={async () => {
              setPage(backPage);
              await reload();
            }}
          />
        )}
        {overview && page.name === "game" && cloudGame && (
          <CloudGameDetail
            key={cloudGame.key}
            game={cloudGame}
            overview={overview}
            onBack={() => setPage(backPage)}
            onOpen={openGame}
            onChanged={async () => {
              await reload();
            }}
            onAdded={async (key) => {
              const o = await reload();
              if (o) {
                setPage({ name: "game", key });
                await check(key);
              }
            }}
          />
        )}
        {overview && page.name === "game" && !game && !cloudGame && (
          <div className="center muted">{t.app.gameGone}</div>
        )}
        {page.name === "devices" && (
          <Devices
            overview={overview}
            checks={checks}
            onOpen={(key) => setPage({ name: "game", key, from: "devices" })}
            onChanged={async (keys) => {
              await reload();
              for (const k of keys) check(k);
            }}
            onOpenSwitchSettings={() => setPage({ name: "settings", section: "handheld" })}
          />
        )}
        {page.name === "settings" && <SettingsPage initialSection={page.section} onChanged={refresh} onGuide={() => setGuide(true)} onHandheld={onHandheld} />}
      </main>

      {showUpdate && update && <UpdateDialog info={update} onClose={() => setShowUpdate(false)} />}
      {guide && overview && (
        <Onboarding
          overview={overview}
          initialStep={(scene() ?? "").startsWith("guide-") ? scene()!.slice("guide-".length) : undefined}
          onFinish={finishGuide}
          onChanged={refresh}
        />
      )}

      {adding && overview && (
        <AddGame
          overview={overview}
          onClose={() => setAdding(false)}
          onAdded={async (key) => {
            setAdding(false);
            const o = await reload();
            if (o) {
              await check(key);
              setPage({ name: "game", key, from: "games" });
            }
          }}
          onChanged={async (keys) => {
            await reload();
            for (const k of keys) check(k);
          }}
          onShowGames={(platform) => {
            setAdding(false);
            setGamesFocus({ category: `p:${platform}`, n: Date.now() });
            setPage({ name: "games" });
          }}
        />
      )}
    </div>
  );
}

function NavItem({ icon, label, badge, active, mini, onClick }: { icon: string; label: string; badge?: number; active: boolean; mini?: boolean; onClick: () => void }) {
  return (
    <button
      type="button"
      className={`nav-item${active ? " active" : ""}`}
      aria-current={active ? "page" : undefined}
      title={mini ? label : undefined}
      aria-label={mini ? label : undefined}
      onClick={onClick}
    >
      <Icon name={icon} size={17} />
      <span className="nav-label">{label}</span>
      {badge != null && <span className="nav-badge">{badge}</span>}
    </button>
  );
}
