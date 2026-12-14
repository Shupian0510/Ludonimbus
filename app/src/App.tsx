import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { withActivity } from "./activity";
import { api, errorText, GameView, type ImportProgress, inTauri, Overview, StatusReport, SyncEvent, UpdateInfo } from "./api";
import { ActivityBar, ActivityLine } from "./components/Activity";
import { ReportDialog } from "./components/ReportDialog";
import { Wordmark } from "./components/Wordmark";
import { AddGame } from "./components/AddGame";
import { Onboarding } from "./components/Onboarding";
import { scene, SCENE_ADD, SCENE_GAME, SCENE_SETTINGS } from "./scene";
import { MediaHub } from "./components/MediaHub";
import { CloudGameDetail } from "./components/CloudGameDetail";
import { Convert } from "./components/Convert";
import { GameDetail } from "./components/GameDetail";
import { Library, type LibraryFocus, LibrarySkeleton } from "./components/Library";
import { SettingsPage, type SettingsSection } from "./components/Settings";
import { DeviceChip, learnDeviceKinds } from "./components/kit";
import { TitleBar } from "./components/TitleBar";
import { Alert, Icon, Spinner, useUi } from "./components/ui";
import { UpdateDialog } from "./components/Update";
import { pluginStep, useUpdates } from "./components/updates";
import { deckyPutIn } from "./components/decky";
import { outcomeText } from "./format";
import { notBackedUp } from "./syncRule";
import { msg, useT } from "./i18n";
import { importProgress } from "./importRun";
import { useTauriEvent } from "./useTauriEvent";
import { useWindowVisible } from "./useWindowVisible";

export type Page =
  | { name: "library" }
  | { name: "convert"; into?: string; other?: string }
  | { name: "media" }
  | { name: "game"; key: string; from?: GameFrom; setup?: boolean }
  | { name: "settings"; section?: SettingsSection; at?: string };

/** The list a game's page was opened from, other than the game library: where its "back" goes. */
type GameFrom = "media";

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
  /** A category the library is asked to show (「添加游戏」 → 「在游戏库查看」). */
  const [libraryFocus, setLibraryFocus] = useState<LibraryFocus | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [showUpdate, setShowUpdate] = useState<UpdateInfo | null>(null);
  const [guide, setGuide] = useState(false);
  const [statusesReady, setStatusesReady] = useState(false);
  // The sidebar's 「反馈」: report a missing rule, a misdetected game… from anywhere.
  const [feedback, setFeedback] = useState(false);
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
  // How far the cloud's games being brought here are (importRun.ts).
  useTauriEvent<ImportProgress>("import-progress", importProgress);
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
      // Another device's saves came by themselves (online auto-sync): where from, and taking it back.
      else if (outcome?.kind === "pulled")
        ui.toast(msg().savelib.pulledFrom(name, outcome.device), "ok", {
          label: msg().savelib.undo,
          run: () => api.undoReplace(key).then(() => scheduleRefresh(key), (e) => ui.toast(errorText(e), "bad")),
        });
      else if (outcome && outcome.kind !== "upToDate" && outcome.kind !== "skipped")
        ui.toast(outcomeText(outcome, name), outcome.kind === "conflict" || outcome.kind === "changed" ? "warn" : outcome.kind === "queued" || outcome.kind === "offline" ? "info" : "ok");
    }
    scheduleRefresh(key);
  });
  // Back in front: the other devices' news is looked for now, not at the background's next round.
  useEffect(() => {
    if (visible) api.wakeBackground().catch(() => undefined);
  }, [visible]);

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
    else if (s === "collection" || s === "media") setPage({ name: "media" });
    else if (s === "convert") setPage({ name: "convert" });
    else if (SCENE_ADD[s]) addGame();
  }, [overview]);

  /** 「添加游戏」: the add dialog, over the game library (where the games it adds show up). */
  const addGame = () => {
    setPage({ name: "library" });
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

  // A newer Ludonimbus, or a newer Decky plugin in this one (Linux): a line in the sidebar, while the window shows.
  const { newer } = useUpdates(visible);
  const update = newer.app;
  const plugin = update ? null : pluginStep(newer, true);
  const [puttingIn, setPuttingIn] = useState(false);
  const updatePlugin = async () => {
    setPuttingIn(true);
    try {
      if (newer.decky) await deckyPutIn(newer.decky, ui);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    } finally {
      setPuttingIn(false);
    }
  };

  // Saves here the cloud doesn't have go up by themselves while the window is
  // open (docs/archive/plan-positioning.md: uploading is always automatic): nothing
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
              const result = await api.uploadGame(g.key);
              if (result.kind === "done") setChecks((c) => ({ ...c, [g.key]: result.check }));
              if (result.kind === "stopped") {
                // Another cloud meanwhile: tried again there.
                delete uploadTried.current[g.key];
                break;
              }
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
        <div className="brand" title="Ludonimbus" data-tauri-drag-region>
          <img src="/app-icon-small.svg" alt="" width={28} height={28} />
          <div className="brand-text">
            <Wordmark cell={2} className="brand-name" />
          </div>
        </div>
        <nav className="nav-primary">
          <NavItem
            icon="library"
            label={t.app.nav.library}
            badge={attentionCount > 0 ? attentionCount : undefined}
            active={page.name === "library" || (page.name === "game" && !page.from)}
            mini={sideMini}
            onClick={() => setPage({ name: "library" })}
          />
          <NavItem icon="transfer" label={t.app.nav.convert} active={page.name === "convert"} mini={sideMini} onClick={() => setPage({ name: "convert" })} />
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
              onClick={() => setShowUpdate(update)}
            >
              <Icon name="download" size={15} />
              <span className="nav-label">{t.app.updateAvailable(update.version)}</span>
            </button>
          )}
          {plugin && (
            <button type="button" className="update-chip" title={t.app.updatePlugin} aria-label={t.app.updatePlugin} aria-busy={puttingIn} disabled={puttingIn} onClick={() => void updatePlugin()}>
              {puttingIn ? <Spinner /> : <Icon name="download" size={15} />}
              <span className="nav-label">{t.app.updatePlugin}</span>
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
                          : overview.cloud.kind === "quark" || overview.cloud.kind === "baiduOpenList"
                            ? t.cloudNames[overview.cloud.kind]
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
            <NavItem icon="flag" label={t.app.nav.feedback} active={feedback} mini={sideMini} onClick={() => setFeedback(true)} />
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

      {feedback && <ReportDialog kind="missingRule" choose onClose={() => setFeedback(false)} />}
      <div className="main-col">
      <TitleBar />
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
            onRecheck={refresh}
            onChanged={async (keys) => {
              await reload();
              for (const k of keys) check(k);
            }}
            onSettings={(section = "cloud", at) => setPage({ name: "settings", section, at })}
            statusesReady={statusesReady}
            onChecks={async (reports) => {
              setChecks((c) => ({ ...c, ...reports }));
              await reload();
            }}
            focus={libraryFocus}
          />
        )}
        {overview && page.name === "convert" && (
          <Convert
            overview={overview}
            into={page.into}
            other={page.other}
            onChanged={async (keys) => {
              await reload();
              for (const k of keys) check(k);
            }}
            onOpen={openGame}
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
            setup={!!page.setup}
            onBack={() => setPage(backPage)}
            onOpen={openGame}
            onConvert={(other) => setPage({ name: "convert", into: game.key, other })}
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
        {page.name === "settings" && (
          <SettingsPage
            initialSection={page.section}
            at={page.at}
            overview={overview}
            onChanged={refresh}
            onGamesChanged={async (keys) => {
              await reload();
              for (const k of keys) check(k);
            }}
            onGuide={() => setGuide(true)}
            onHandheld={onHandheld}
          />
        )}
      </main>
      </div>

      {showUpdate && <UpdateDialog info={showUpdate} onClose={() => setShowUpdate(null)} />}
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
          checks={checks}
          onClose={() => setAdding(false)}
          onAdded={async (key) => {
            setAdding(false);
            const o = await reload();
            if (o) {
              await check(key);
              setPage({ name: "game", key, setup: true });
            }
          }}
          onChanged={async (keys) => {
            await reload();
            for (const k of keys) check(k);
          }}
          onShowGames={(platform) => {
            setAdding(false);
            setLibraryFocus({ category: `p:${platform}`, n: Date.now() });
            setPage({ name: "library" });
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
