// Big screen mode (docs/archive/plan-phase5.md §1.1; the 1.0 backlog, item 5): full
// screen, large, run with a controller, on handhelds and TVs. Laid out as
// RecompLauncher's TV mode: the bar at the top with the sections LB / RB go
// through (the library, achievements & screenshots, adding games, settings),
// the hints at the bottom, the art of the game in view behind (Frame.tsx).
// The library leads with the game the highlight is on and the ones played
// last; a game's page has its actions beside its details, its saves below as
// the desktop's Saves tab arranges them (here first, then one group per other
// source), and X opens its options (Sheet.tsx). Handheld users start here, so
// it has its own first-run guide (Guide.tsx), connects every cloud
// (CloudSetup.tsx) and picks folders and programs with its own file browser
// (Browse.tsx). The save finder stays in the desktop view.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { achievementsApi } from "../achievementsApi";
import { api, errorText, GameDevices, HandheldInfo, HandheldMode, inTauri, Overview, PlatformMark as Mark, SaveSource, SaveSources, seenOf, Settings as SettingsData, SnapshotList, SnapshotSummary, StatusReport, TransferPlan } from "../api";
import { quickScan } from "../cloudImport";
import { cardsOf, type Card } from "../components/Library";
import { blockerText } from "../components/Migrate";
import { matchOf, takeable } from "../components/Onboarding";
import { familyOf, variantLabel } from "../components/SaveLibrary";
import { arrange, syncedOf } from "../components/Saves";
import { versionOf } from "../components/SaveSources";
import { steamable } from "../components/gameTags";
import { cmpOf, ConvertChip, Delta, DeviceChip, learnDeviceKinds, Pill, PlatformMark, PlayDelta, playedOf, SaveCard, SaveCompare, Side, Stat, When } from "../components/kit";
import { Badge, Icon, Spinner, useUi } from "../components/ui";
import { bytes, dateTime, duration, outcomeText, statusInfo } from "../format";
import { currentLang, msg, useT } from "../i18n";
import { sceneIs } from "../scene";
import { notBackedUp } from "../syncRule";
import { useTauriEvent } from "../useTauriEvent";
import { Accounts } from "./Accounts";
import { AddGames } from "./AddGames";
import { CloudSetup } from "./CloudSetup";
import { Dialog } from "./Dialog";
import { Backdrop, Bar, SECTIONS, type Section } from "./Frame";
import { cardOf, useGameActions, versionName } from "./gameActions";
import { GameFiles } from "./GameFiles";
import { GameMedia } from "./GameMedia";
import { GameSettings } from "./GameSettings";
import { Guide } from "./Guide";
import { Keyboard } from "./Keyboard";
import { Media } from "./Media";
import { type Button, chooseLayout, chosenLayout, focusFirst, Glyph, Hints, type Layout, NavRoot, useButtons, useLayout, useSounds } from "./nav";
import { ReportBig } from "./Report";
import { Sheet, type SheetItem, useAsk } from "./Sheet";

type Screen =
  | { name: Section }
  | { name: "game"; key: string; from: Section }
  | { name: "game-media"; key: string; from: Section }
  | { name: "game-settings"; key: string; from: Section }
  | { name: "guide" }
  | { name: "cloud" };

const isSection = (s: Screen): s is { name: Section } => (SECTIONS as string[]).includes(s.name);
const SECTION_ICON: Record<Section, string> = { library: "library", media: "trophy", add: "plus", settings: "settings" };

export function Handheld({ onDesktop }: { onDesktop: () => void }) {
  return (
    <NavRoot>
      <Shell onDesktop={onDesktop} />
    </NavRoot>
  );
}

function Shell({ onDesktop }: { onDesktop: () => void }) {
  const t = useT();
  const h = t.handheld;
  const [overview, setOverview] = useState<Overview | null>(null);
  const [error, setError] = useState<string | null>(null);
  // Browser preview: ?handheld&scene=handheld-game opens a game with saves from elsewhere,
  // handheld-cloud the cloud's options (docs screenshots); handheld-guide the guide (below).
  const [screen, setScreen] = useState<Screen>(() =>
    sceneIs("handheld-game") ? { name: "game", key: "celeste", from: "library" } : sceneIs("handheld-cloud") ? { name: "cloud" } : { name: "library" },
  );

  const reload = useCallback(async () => {
    try {
      const o = await api.overview();
      setOverview(o);
      learnDeviceKinds([{ name: o.deviceName, kind: o.deviceKind }]);
      setError(null);
    } catch (e) {
      setError(errorText(e));
    }
  }, []);

  useEffect(() => {
    reload().then(() => api.refreshCloudLibrary().then(reload, () => undefined));
  }, [reload]);
  // The first run on this device (no cloud, no games, the guide not done here or on the desktop): the guide.
  const guideChecked = useRef(false);
  useEffect(() => {
    if (!overview || guideChecked.current) return;
    guideChecked.current = true;
    api.onboarding().then(
      (o) => {
        const preview = !inTauri && sceneIs("handheld-guide");
        if (preview || (!o.doneAt && overview.cloud.kind === "none" && overview.games.length === 0)) setScreen({ name: "guide" });
      },
      () => undefined,
    );
  }, [overview]);
  // What the backend does by itself (a sync after playing, auto-sync, a game added) shows at once.
  useTauriEvent("sync-finished", () => void reload());
  useTauriEvent("library-changed", () => void reload());
  useTauriEvent("game-stopped", () => void reload());

  const go = (s: Section) => setScreen({ name: s });
  // LB / RB: the section before or after (RecompLauncher's sections).
  const step = (d: number) =>
    setScreen((s) => {
      if (!isSection(s)) return s;
      const i = SECTIONS.indexOf(s.name);
      return { name: SECTIONS[(i + d + SECTIONS.length) % SECTIONS.length] };
    });
  const open = (key: string) => setScreen((s) => ({ name: "game", key, from: isSection(s) ? s.name : "from" in s ? s.from : "library" }));
  // Start: the menu, on every page (one that uses Start itself takes it first).
  const [menu, setMenu] = useState(false);
  const exit = () => api.quitHandheld().then(onDesktop);
  useButtons({ start: () => setMenu(true) }, true);

  const nameOf = (key: string) => overview?.games.find((g) => g.key === key)?.name ?? overview?.cloudOnly.find((g) => g.key === key)?.name ?? "";
  const back = screen.name === "game" ? h.sections[screen.from] : screen.name === "game-media" || screen.name === "game-settings" ? nameOf(screen.key) : undefined;
  const title = screen.name === "guide" ? h.guide.title : screen.name === "cloud" ? h.cloudSetup.title : undefined;

  return (
    <div className="hh">
      <Bar section={isSection(screen) ? screen.name : undefined} back={back} title={title} overview={overview} />
      {error && <div className="hh-error">{error}</div>}
      {!overview && !error && (
        <div className="hh-center">
          <Spinner />
        </div>
      )}
      {overview && screen.name === "library" && <Library overview={overview} onOpen={open} onRefresh={reload} onExit={exit} onCloud={() => setScreen({ name: "cloud" })} onSection={step} />}
      {overview && screen.name === "guide" && <Guide overview={overview} onChanged={reload} onFinish={() => go("library")} />}
      {overview && screen.name === "cloud" && (
        <CloudScreen
          onDone={async () => {
            await reload();
            api.refreshCloudLibrary().then(reload, () => undefined);
            go("library");
          }}
          onBack={() => go(overview.cloud.kind === "none" ? "library" : "settings")}
        />
      )}
      {overview && screen.name === "game" && (
        <Game
          key={screen.key}
          overview={overview}
          gameKey={screen.key}
          onOpen={open}
          onBack={() => go(screen.from)}
          onChanged={reload}
          onMedia={() => setScreen({ name: "game-media", key: screen.key, from: screen.from })}
          onSettings={() => setScreen({ name: "game-settings", key: screen.key, from: screen.from })}
          onRemoved={async () => {
            await reload();
            go(screen.from);
          }}
        />
      )}
      {overview && screen.name === "game-media" && <GameMedia key={screen.key} overview={overview} gameKey={screen.key} onBack={() => setScreen({ name: "game", key: screen.key, from: screen.from })} />}
      {overview && screen.name === "game-settings" && (
        <GameSettings
          key={screen.key}
          overview={overview}
          gameKey={screen.key}
          onBack={() => setScreen({ name: "game", key: screen.key, from: screen.from })}
          onChanged={reload}
          onRemoved={async () => {
            await reload();
            go(screen.from);
          }}
        />
      )}
      {overview && screen.name === "settings" && (
        <Settings overview={overview} onSection={step} onLibrary={() => go("library")} onDesktop={onDesktop} onChanged={reload} onCloud={() => setScreen({ name: "cloud" })} onGuide={() => setScreen({ name: "guide" })} />
      )}
      {overview && screen.name === "media" && <Media overview={overview} onOpen={open} onBack={() => go("library")} onSection={step} />}
      {overview && screen.name === "add" && (
        <AddGames
          onDone={async () => {
            await reload();
            go("library");
          }}
          onBack={() => go("library")}
          onSection={step}
        />
      )}
      {menu && (
        <Sheet
          title={h.menu}
          onClose={() => setMenu(false)}
          items={[
            ...SECTIONS.map((s) => ({ label: h.sections[s], icon: SECTION_ICON[s], on: screen.name === s, onPress: () => (setMenu(false), go(s)) })),
            { label: h.toDesktop, icon: "devices", gap: true, onPress: () => (setMenu(false), onDesktop()) },
            { label: h.quit, icon: "x", onPress: () => (setMenu(false), void exit()) },
          ]}
        >
          <p className="muted">{overview?.cloud.kind === "none" ? h.noCloud : overview?.cloud.label}</p>
        </Sheet>
      )}
    </div>
  );
}

function Cover({ card }: { card: Card }) {
  const [failed, setFailed] = useState(false);
  const art = (card.main.game ?? card.main.cloud)!.art;
  if (art.cover && !failed) return <img src={art.cover} alt="" onError={() => setFailed(true)} />;
  return <div className="cover-fallback">{card.name}</div>;
}

/** A wide picture of a card's game (its Steam capsule, else its background, else its cover). */
function WideArt({ card }: { card: Card }) {
  const art = (card.main.game ?? card.main.cloud)!.art;
  const src = art.wide ?? art.hero ?? art.cover;
  const [failed, setFailed] = useState(false);
  if (src && !failed) return <img src={src} alt="" decoding="async" onError={() => setFailed(true)} />;
  // The caption under it says the name.
  return <div className="cover-fallback" />;
}

/** How a card's game stands, in a word: running, not backed up, its last check, or only in the cloud. */
function cardStatus(c: Card): { tone: "ok" | "warn" | "bad" | "info" | "muted"; label: string } {
  const t = msg();
  const g = c.main.game;
  return g?.running
    ? { tone: "info", label: t.library.running }
    : g && notBackedUp(g)
      ? { tone: "muted", label: t.library.idle }
      : g?.lastCheck
        ? statusInfo(g.lastCheck.status)
        : g
          ? { tone: "muted", label: t.library.notChecked }
          : { tone: "muted", label: t.savelib.cloudOnly };
}

const iso = (ms: number) => new Date(ms).toISOString();

/** The game the highlight is on, large over the library (RecompLauncher's Home): what it is and how it stands. */
function Hero({ card, deviceName }: { card: Card; deviceName: string }) {
  const t = useT();
  const h = t.handheld;
  const v = (card.main.game ?? card.main.cloud)!;
  const g = card.main.game;
  const [logoFailed, setLogoFailed] = useState(false);
  useEffect(() => setLogoFailed(false), [v.art.logo]);
  const status = cardStatus(card);
  return (
    <section className="hh-hero" key={card.key}>
      <span className="hh-kick">
        {g?.running ? (
          h.kick.playing
        ) : !card.here ? (
          h.kick.cloud
        ) : card.played ? (
          <>
            {h.kick.played} <When at={iso(card.played)} />
          </>
        ) : (
          h.kick.never
        )}
      </span>
      {v.art.logo && !logoFailed ? <img className="hh-hero-logo" src={v.art.logo} alt={card.name} onError={() => setLogoFailed(true)} /> : <h1 className="hh-hero-name">{card.name}</h1>}
      <p className="hh-hero-meta">
        <Pill tone={status.tone}>{status.label}</Pill>
        {g?.lastSyncAt && (
          <span className="hh-fact" title={t.kit.lastSync}>
            <Icon name="cloud" size={20} />
            <When at={g.lastSyncAt} />
            {g.lastSyncedDevice && <DeviceChip name={g.lastSyncedDevice} here={g.lastSyncedDevice === deviceName} />}
          </span>
        )}
        {card.secs > 0 && <Stat icon="clock">{duration(card.secs)}</Stat>}
        {card.members.length > 1 && <span className="hh-fact">{t.savelib.versions(card.members.length)}</span>}
      </p>
    </section>
  );
}

/** What the library shows: everything, the favourites, one collection, or one kind of platform. */
type LibTab = { id: string; label: string; keep: (c: Card) => boolean };
type LibSort = "recent" | "name" | "time";
const SORTS: LibSort[] = ["recent", "name", "time"];

/** Names compared the way the scan matches them: letters and digits only. */
const norm = (s: string) => s.toLowerCase().replace(/[^\p{L}\p{N}]/gu, "");

function Library({
  overview,
  onOpen,
  onRefresh,
  onExit,
  onCloud,
  onSection,
}: {
  overview: Overview;
  onOpen: (key: string) => void;
  onRefresh: () => Promise<void>;
  onExit: () => void;
  /** No cloud yet: connect one (the row over the games). */
  onCloud: () => void;
  onSection: (d: number) => void;
}) {
  const t = useT();
  const h = t.handheld;
  const all = useMemo(() => cardsOf(overview), [overview]);
  // What 「显示」 offers: only the ones that have games.
  const tabs = useMemo<LibTab[]>(() => {
    const out: LibTab[] = [{ id: "all", label: h.tabs.all, keep: () => true }];
    if (all.some((c) => c.favorite)) out.push({ id: "fav", label: h.tabs.favorites, keep: (c) => c.favorite });
    for (const name of [...new Set(all.flatMap((c) => c.collections))].sort()) out.push({ id: `col:${name}`, label: name, keep: (c) => c.collections.includes(name) });
    const kinds = [...new Set(all.map((c) => c.source.kind))];
    if (kinds.length > 1) for (const k of kinds) out.push({ id: `kind:${k}`, label: t.source.kinds[k], keep: (c) => c.source.kind === k });
    return out;
  }, [all, h, t]);
  const [tabId, setTabId] = useState("all");
  const tab = tabs.find((x) => x.id === tabId) ?? tabs[0];
  const [sort, setSort] = useState<LibSort>("recent");
  const [query, setQuery] = useState("");
  const [typing, setTyping] = useState(false);
  const [sheet, setSheet] = useState<null | "main" | "show" | "sort">(null);
  const cards = useMemo(() => {
    const lang = currentLang();
    const q = norm(query);
    const shown = all.filter(tab.keep).filter((c) => !q || norm(c.name).includes(q));
    const by =
      sort === "name"
        ? (a: Card, b: Card) => a.name.localeCompare(b.name, lang)
        : sort === "time"
          ? (a: Card, b: Card) => b.secs - a.secs || a.name.localeCompare(b.name, lang)
          : (a: Card, b: Card) => b.played - a.played || a.name.localeCompare(b.name, lang);
    // This device's games first, the cloud's after.
    return shown.sort((a, b) => Number(b.here) - Number(a.here) || by(a, b));
  }, [all, tab, sort, query]);
  // 「最近玩的」: the games played here last, in one row under the hero (everything shown, no search).
  const dock = useMemo(() => (tab.id === "all" && !query ? all.filter((c) => c.here && c.played > 0).sort((a, b) => b.played - a.played).slice(0, 8) : []), [all, tab, query]);
  // The hero follows the highlight.
  const [heroKey, setHeroKey] = useState<string | null>(null);
  useEffect(() => {
    const on = (e: FocusEvent) => {
      const k = (e.target as HTMLElement | null)?.closest?.("[data-card]")?.getAttribute("data-card");
      if (k) setHeroKey(k);
    };
    document.addEventListener("focusin", on);
    return () => document.removeEventListener("focusin", on);
  }, []);
  const hero = all.find((c) => c.key === heroKey) ?? dock[0] ?? cards[0] ?? null;
  useEffect(() => {
    const id = requestAnimationFrame(focusFirst);
    return () => cancelAnimationFrame(id);
  }, [tabId, sort]);
  useButtons({
    lb: () => onSection(-1),
    rb: () => onSection(1),
    x: () => setSheet("main"),
    y: () => setTyping(true),
    select: onRefresh,
    b: () => (query ? setQuery("") : onExit()),
  });
  const at = cards.findIndex((c) => !c.here);
  const filtered = tab.id !== "all" || !!query || sort !== "recent";

  const card = (c: Card, i: number) => {
    const status = cardStatus(c);
    return (
      <button key={c.key} data-nav data-card={c.key} data-autofocus={(dock.length === 0 && i === 0) || undefined} className={`hh-card${c.here ? "" : " missing"}`} onClick={() => onOpen(c.key)}>
        <div className="cover">
          <Cover card={c} />
        </div>
        <div className="hh-card-name">{c.name}</div>
        <div className="hh-card-sub">
          <Pill tone={status.tone}>{status.label}</Pill>
          {c.secs > 0 && <span className="muted">{duration(c.secs)}</span>}
        </div>
      </button>
    );
  };

  return (
    <>
      <Backdrop art={hero ? (hero.main.game ?? hero.main.cloud)!.art : null} />
      <main className="hh-main hh-lib">
        {overview.cloud.kind === "none" && (
          <div className="hh-banner hh-banner-row">
            <p>
              <b>{h.noCloud}</b> <span className="muted">{h.noCloudText}</span>
            </p>
            <button data-nav data-autofocus className="primary" onClick={onCloud}>
              <Icon name="cloud" size={20} /> {h.connectCloud}
            </button>
          </div>
        )}
        {hero && <Hero card={hero} deviceName={overview.deviceName} />}
        {dock.length > 0 && (
          <section className="hh-dock">
            <h3>{h.continuePlaying}</h3>
            <div className="hh-dockrow">
              {dock.map((c, i) => (
                <button key={c.key} data-nav data-card={c.key} data-autofocus={i === 0 || undefined} className="hh-wide" onClick={() => onOpen(c.key)}>
                  <WideArt card={c} />
                  <span className="cap">
                    <b>{c.name}</b>
                    <small>
                      <When at={iso(c.played)} />
                      {c.secs > 0 && <> · {duration(c.secs)}</>}
                    </small>
                  </span>
                </button>
              ))}
            </div>
          </section>
        )}
        <h3 className="hh-grid-head">
          {tab.label}
          <span className="chip-count">{cards.length}</span>
          <span className="muted">
            {query ? `${h.searching(query)} · ` : ""}
            {h.sorts[sort]}
          </span>
        </h3>
        {cards.length === 0 && <p className="hh-center muted">{query ? h.noMatch : h.noGames}</p>}
        <div className="hh-grid">{(at < 0 ? cards : cards.slice(0, at)).map(card)}</div>
        {at >= 0 && (
          <>
            <div className="lib-divider">
              {t.library.missingTitle}
              <span className="chip-count">{cards.length - at}</span>
            </div>
            <div className="hh-grid">{cards.slice(at).map((c, i) => card(c, at + i))}</div>
          </>
        )}
      </main>
      <Hints
        items={[
          ["a", h.open],
          ["x", h.filterSort],
          ["y", h.search],
          ["b", query ? h.clearSearch : h.exit],
        ]}
      />
      {sheet === "main" && (
        <Sheet
          title={h.filterSort}
          onClose={() => setSheet(null)}
          items={[
            { label: h.search, sub: query ? h.searching(query) : h.searchTitle, icon: "search", onPress: () => (setSheet(null), setTyping(true)) },
            { label: h.show, sub: tab.label, icon: "library", onPress: () => setSheet("show") },
            { label: h.sort, sub: h.sorts[sort], icon: "sort", onPress: () => setSheet("sort") },
            ...(filtered
              ? [
                  {
                    label: h.clearFilter,
                    icon: "x",
                    gap: true,
                    onPress: () => {
                      setTabId("all");
                      setQuery("");
                      setSort("recent");
                      setSheet(null);
                    },
                  },
                ]
              : []),
          ]}
        />
      )}
      {sheet === "show" && (
        <Sheet
          title={h.show}
          onClose={() => setSheet("main")}
          items={tabs.map((x) => ({
            label: x.label,
            sub: h.countGames(all.filter(x.keep).length),
            on: x.id === tab.id,
            onPress: () => {
              setTabId(x.id);
              setSheet(null);
            },
          }))}
        />
      )}
      {sheet === "sort" && (
        <Sheet
          title={h.sort}
          onClose={() => setSheet("main")}
          items={SORTS.map((s) => ({
            label: h.sorts[s],
            on: s === sort,
            onPress: () => {
              setSort(s);
              setSheet(null);
            },
          }))}
        />
      )}
      {typing && (
        <Keyboard
          title={h.searchTitle}
          value={query}
          onChange={setQuery}
          onDone={(v) => {
            setQuery(v);
            setTyping(false);
          }}
          onCancel={() => setTyping(false)}
        />
      )}
    </>
  );
}

function Game({
  overview,
  gameKey,
  onOpen,
  onBack,
  onChanged,
  onMedia,
  onSettings,
  onRemoved,
}: {
  overview: Overview;
  gameKey: string;
  onOpen: (key: string) => void;
  onBack: () => void;
  onChanged: () => Promise<void>;
  /** Its achievements and screenshots. */
  onMedia: () => void;
  /** Its settings: where it is, Steam, no longer managed. */
  onSettings: () => void;
  onRemoved: () => Promise<void>;
}) {
  const t = useT();
  const h = t.handheld;
  const ui = useUi();
  const game = overview.games.find((g) => g.key === gameKey);
  const cloud = overview.cloudOnly.find((g) => g.key === gameKey);
  const name = game?.name ?? cloud?.name ?? "";
  const art = (game ?? cloud)?.art;
  const members = familyOf(overview, gameKey);
  const [data, setData] = useState<SnapshotList | null>(null);
  const [autoOpen, setAutoOpen] = useState(false);
  // The other sources of the game's saves, and the newer progress one of them has.
  const [sources, setSources] = useState<SaveSources | null>(null);
  const [newerGone, setNewerGone] = useState(false);
  const [busy, setBusy] = useState(false);
  const [picked, setPicked] = useState<SnapshotSummary | null>(null);
  const [pickedElsewhere, setPickedElsewhere] = useState<{ source: SaveSource; snapshot: SnapshotSummary } | null>(null);
  const [applying, setApplying] = useState<{ source: string; sourceName: string; snapshot: SnapshotSummary; target?: string } | null>(null);
  // How the game stands, looked at when the screen opens and after each action: what a choice is made from.
  const [check, setCheck] = useState<StatusReport | null>(game?.lastCheck ?? null);
  const conflict = !!game?.conflict || check?.status === "conflict";
  const newer = newerGone ? undefined : sources?.newer;
  // Its achievements and the other devices that have it.
  const [ach, setAch] = useState<{ unlocked: number; total: number } | null>(null);
  const [devs, setDevs] = useState<GameDevices | null>(null);
  useEffect(() => {
    achievementsApi.view(gameKey).then((v) => setAch(v.source && v.total > 0 ? { unlocked: v.unlocked, total: v.total } : null), () => setAch(null));
    if (overview.cloud.kind !== "none") api.gameDevices(gameKey).then(setDevs, () => setDevs(null));
  }, [gameKey, overview.cloud.kind]);
  // X: its options (Sheet.tsx), with the questions they ask and what they type.
  const { ask, dialog } = useAsk();
  const actions = useGameActions({ overview, gameKey, ask, onChanged, onRemoved });
  const { card, collections } = useMemo(() => cardOf(overview, gameKey), [overview, gameKey]);
  const [sheet, setSheet] = useState<null | "options" | "collections">(null);
  const [typing, setTyping] = useState<null | "backup" | "collection">(null);
  const [reporting, setReporting] = useState(false);
  const version = versionName(overview, gameKey);
  const [logoFailed, setLogoFailed] = useState(false);
  // Started through Steam (a game Steam installed, one added to Steam) or Ludonimbus's launcher (its program known).
  const launchable = !!game && (!!game.store || !!game.steam?.enabled || !!game.exe);
  const play = async () => {
    if (!game) return;
    try {
      await api.launchGame(game.key);
      ui.toast(msg().handheld.starting(game.name), "info");
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const load = useCallback(() => {
    api.snapshots(gameKey).then(setData, () => setData({ snapshots: [], headId: null, lastSyncedId: null, platforms: {}, line: null }));
    if (game && overview.cloud.kind !== "none") api.saveSources(gameKey).then(setSources, () => setSources(null));
    if (game) api.check(gameKey).then(setCheck, () => undefined);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [gameKey]);
  useEffect(() => {
    load();
    const id = requestAnimationFrame(focusFirst);
    return () => cancelAnimationFrame(id);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [gameKey]);

  /** Sync now, or the side picked from the cards (it carries what they showed, and is done only while that holds). */
  const sync = async (resolution?: "cloud" | "local") => {
    if (!game) return;
    setBusy(true);
    try {
      const o = await api.sync(game.key, resolution, resolution ? seenOf(check) : null);
      ui.toast(outcomeText(o, game.name), o.kind === "conflict" || o.kind === "changed" ? "warn" : o.kind === "skipped" || o.kind === "queued" || o.kind === "offline" ? "info" : "ok");
      await onChanged();
      load();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };

  const makeCurrent = async (s: SnapshotSummary) => {
    if (!game) return;
    setPicked(null);
    setBusy(true);
    try {
      const o = await api.restore(game.key, s.id);
      // Written here; the version that makes it the line's newest may still wait for the cloud.
      const m = msg().saves;
      ui.toast(o.kind === "queued" ? m.madeCurrentQueued(data?.line !== "own") : o.kind === "pulled" || o.kind === "uploaded" ? m.madeCurrent : outcomeText(o, game.name));
      await onChanged();
      load();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };

  const undo = async () => {
    if (!game) return;
    setBusy(true);
    try {
      await api.undoReplace(game.key);
      ui.toast(msg().saves.undone);
      await onChanged();
      load();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };

  /**
   * Take a save of another source here: one of a line that keeps the same
   * files as it is (the dialog it was picked in asked), another version's
   * through the dialog that shows where its files go.
   */
  const takeHere = async (src: SaveSource, s: SnapshotSummary) => {
    if (!game) return;
    setPickedElsewhere(null);
    if (src.key) return setApplying({ source: src.key, sourceName: src.name, snapshot: s, target: gameKey });
    if (!src.line) return;
    setBusy(true);
    try {
      const o = await api.takeSave(game.key, src.line, s.id);
      const done = o.kind === "pulled" || o.kind === "uploaded" || o.kind === "queued";
      ui.toast(done ? msg().sources.taken : outcomeText(o, game.name));
      await onChanged();
      load();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };

  // The same rows, in the same order, as the desktop's Saves tab: "current" only for the save the saves here are.
  const { top, auto, current } = useMemo(() => (data ? arrange(data, !game, check?.localHash) : { top: [], auto: [], current: null }), [data, game, check]);
  // What deltas are measured from: the save here, else the one this device synced last.
  const here = data?.snapshots.find((s) => s.id === current) ?? (game ? (syncedOf(data) ?? undefined) : undefined);
  const groups = sources?.sources ?? [];
  const currentHash = data?.snapshots.find((s) => s.id === current)?.contentHash;
  const isCurrent = (s: SnapshotSummary) => s.id === current || (!!currentHash && s.contentHash === currentHash);
  const isSide = (s: SnapshotSummary) => s.side ?? (s.trigger === "pre-restore" || s.trigger === "conflict-keep");
  // Steam Cloud keeps this game's saves too; writing into the Xbox app's containers is experimental.
  const note = game?.store && game.store.mode !== "managed" ? t.steamCloud.restoreNote : game?.xboxContainers ? t.saves.xboxNote : null;
  const marks = { ...(sources?.platforms ?? {}), ...(data?.platforms ?? {}) };
  const row = (s: SnapshotSummary) => {
    const named = s.locked && !!s.comment;
    const current = isCurrent(s);
    return (
      <button key={s.id} data-nav className={`hh-list-row hh-save${current ? " on" : ""}`} onClick={() => setPicked(s)}>
        <PlatformMark mark={marks[s.platform ?? ""]} size={22} />
        <span className="hh-save-when">
          {named ? <b>{s.comment}</b> : <When at={s.createdAt} strong />}
          {named && <When at={s.createdAt} />}
          {s.locked && <Icon name="star" size={16} />}
        </span>
        <DeviceChip name={s.deviceName} here={s.deviceId === overview.deviceId} />
        <span className="hh-save-mark">
          {current ? (
            <Pill tone="ok">{t.saves.current}</Pill>
          ) : s.incomplete ? (
            <Pill tone="warn">{t.saves.incomplete}</Pill>
          ) : isSide(s) && s.trigger !== "shared" ? (
            <Badge tone="muted">{t.saves.replaced}</Badge>
          ) : (
            game && s.id !== here?.id && <Delta cmp={cmpOf(s, here)} quiet />
          )}
        </span>
        <span className="muted hh-save-size">{bytes(s.totalSize)}</span>
      </button>
    );
  };

  /**
   * A game only in the cloud: added here (with its program when the scan
   * finds it, else as saves where its rule keeps them) and its progress taken,
   * as the first-run guide does for a device joining the cloud.
   */
  const restoreHere = async () => {
    if (!cloud) return;
    setBusy(true);
    try {
      const f = matchOf(cloud, await quickScan().catch(() => []));
      const key =
        f?.storeAppid != null
          ? await api.addFound(f)
          : f?.steamAccount && f.steamAppid != null
            ? await api.addFromCloud(cloud.key, f.steamAccount, f.steamAppid, null)
            : await api.addFromCloud(cloud.key, null, null, f?.exe ?? null);
      const now = await api.check(key);
      if (takeable(now)) {
        const res = await api.sync(key, "cloud", seenOf(now));
        ui.toast(outcomeText(res, cloud.name), res.kind === "pulled" || res.kind === "upToDate" ? "ok" : "warn");
      }
      await onChanged();
      onOpen(key);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };

  useButtons({ b: onBack, y: game ? () => sync() : undefined, x: () => setSheet("options") });

  // X's options: the card's (收藏, collections), then the game's own (a named backup, Steam, online auto-sync, its settings, a report, no longer managed).
  const options: SheetItem[] = [
    { label: card?.favorite ? t.library.unfavorite : t.library.favorite, icon: "star", on: !!card?.favorite, onPress: () => (setSheet(null), void actions.shelve("favorite", !card?.favorite)) },
    { label: h.toCollection, sub: card?.collections.join(" · ") || undefined, icon: "bookmark", onPress: () => setSheet("collections") },
  ];
  if (game) {
    options.push({ label: h.backupNamed, icon: "archive", disabled: game.running || check?.localFiles === 0, onPress: () => (setSheet(null), setTyping("backup")) });
    if (game.steam) {
      options.push({ label: h.steamSync, sub: game.steam.enabled ? h.on : h.off, icon: "steam", on: game.steam.enabled, onPress: () => (setSheet(null), void actions.toggleSteam()) });
      if (game.steam.created) options.push({ label: t.game.removeSteam, icon: "trash", onPress: () => (setSheet(null), void actions.removeSteam()) });
    } else if (steamable(game)) {
      options.push({ label: h.addSteam(version), icon: "steam", onPress: () => (setSheet(null), void actions.addSteam()) });
    }
    if (overview.cloud.kind !== "none")
      options.push({
        label: h.autoSync,
        sub: game.auto.blocked && !game.auto.on ? t.savelib.autoBlocked[game.auto.blocked] : game.auto.on ? h.on : h.off,
        icon: "sync",
        on: game.auto.on,
        disabled: !!game.auto.blocked && !game.auto.on,
        onPress: () => (setSheet(null), void actions.toggleAuto()),
      });
    options.push(
      { label: h.gameSettings, icon: "settings", onPress: () => (setSheet(null), onSettings()) },
      { label: t.report.misdetected, icon: "flag", onPress: () => (setSheet(null), setReporting(true)) },
      { label: t.hub.actions.stop, icon: "unlink", danger: true, gap: true, onPress: () => (setSheet(null), void actions.stopManaging()) },
    );
  }
  const backups = data ? data.snapshots.filter((s) => s.locked).length : 0;
  const status = game ? (check ? statusInfo(check.status) : { tone: "muted" as const, label: t.library.notChecked }) : { tone: "muted" as const, label: t.savelib.cloudOnly };
  const playtime = game?.playtime.totalSecs ?? cloud?.playtime?.totalSecs ?? 0;

  return (
    <>
      <Backdrop art={art} />
      <main className="hh-main hh-game">
        <div className="hh-game-top">
          <div className="hh-gcol">
            {members.length > 1 && (
              // Which version this page is about; A on another opens it (the desktop's version row).
              <div className="hh-gchips" aria-label={h.versions}>
                {members.map((m) => (
                  <button
                    key={m.key}
                    data-nav
                    className={`hh-chip${m.key === gameKey ? " on" : ""}${m.playable ? "" : " missing"}`}
                    onClick={() => m.key !== gameKey && onOpen(m.key)}
                    title={m.cloud ? t.savelib.cloudOnly : m.playable ? t.savelib.here : t.savelib.notInstalled}
                  >
                    <PlatformMark mark={m.source.logo ? { label: variantLabel(m), logo: m.source.logo } : null} label={variantLabel(m)} size={22} />
                    {m.cloud && <Icon name="cloud" size={18} />}
                  </button>
                ))}
              </div>
            )}
            {art?.logo && !logoFailed ? <img className="hh-hero-logo" src={art.logo} alt={name} onError={() => setLogoFailed(true)} /> : <h1 className="hh-hero-name">{name}</h1>}
            {game && !game.playable && <p className="muted">{h.notInstalled}</p>}
            {!game && cloud && <p className="muted">{h.cloudOnly}</p>}
            {newer && (
              <div className="hh-banner">
                <SaveCompare
                  there={snapSide(newer.source.name, newer.snapshot, newer.here, marks, overview.deviceId, true)}
                  here={newer.here ? { ...snapSide(newer.hereName, newer.here, null, marks, overview.deviceId), tag: t.sources.here } : { name: newer.hereName, empty: true }}
                />
                {newer.source.take.kind === "convert" && (
                  <div className="hh-row">
                    <ConvertChip hint={t.sources.convertHint(newer.source.take.how)} />
                  </div>
                )}
                <div className="hh-row">
                  <button
                    data-nav
                    onClick={() => (newer.source.key ? takeHere(newer.source, newer.snapshot) : setPickedElsewhere({ source: newer.source, snapshot: newer.snapshot }))}
                    disabled={busy || game?.running}
                  >
                    {t.sources.take}
                  </button>
                  <button
                    data-nav
                    onClick={() => {
                      api.dismissNewer(gameKey, newer.snapshot.id);
                      setNewerGone(true);
                    }}
                  >
                    {t.sources.notNow}
                  </button>
                </div>
              </div>
            )}
            {game && conflict && (
              // Both changed: the two saves with the same facts, as on the desktop; each choice carries them.
              <div className="hh-banner warn">
                <p>
                  <b>{t.game.conflictTitle}</b>
                </p>
                {check?.head && (
                  <SaveCompare
                    arrow={false}
                    there={{
                      ...snapSide(t.game.cloudSide, check.head, null, marks, overview.deviceId),
                      newer: !!check.localAt && Date.parse(check.head.createdAt) > Date.parse(check.localAt),
                      plain: true,
                    }}
                    here={{
                      name: t.game.localSide,
                      mark: marks[sources?.herePlatform ?? ""],
                      device: overview.deviceName,
                      mine: true,
                      at: check.localAt ?? null,
                      playtime: game.playtime.totalSecs || null,
                      size: check.localSize,
                      files: check.localFiles,
                      newer: !!check.localAt && Date.parse(check.head.createdAt) <= Date.parse(check.localAt),
                      plain: true,
                    }}
                  />
                )}
                {/* What matters for writing the cloud's saves here, said before the choice. */}
                {game.xboxContainers && <p className="muted">{t.saves.xboxNote}</p>}
                {check?.tooNew && <p className="muted">{t.saves.tooNew(check.tooNew)}</p>}
                {game.store && game.store.mode !== "managed" && <p className="muted">{t.steamCloud.restoreNote}</p>}
                <div className="hh-row">
                  <button data-nav data-autofocus onClick={() => sync("cloud")} disabled={busy || game.running || !check?.head}>
                    {h.useCloud}
                  </button>
                  <button data-nav onClick={() => sync("local")} disabled={busy || game.running || !check?.head}>
                    {h.useLocal}
                  </button>
                </div>
                <p className="hh-caption">
                  <Icon name="shield" size={20} />
                  {h.useCloud}: {t.game.useCloudNote}
                </p>
                <p className="hh-caption">
                  <Icon name="shield" size={20} />
                  {h.useLocal}: {t.game.useLocalNote}
                </p>
              </div>
            )}
            <div className="hh-acts">
              {!game && cloud && (
                <button data-nav data-autofocus className="primary" disabled={busy} onClick={() => void restoreHere()}>
                  <Icon name="download" size={22} /> {h.restoreHere}
                </button>
              )}
              {game && !conflict && launchable && (
                <button data-nav data-autofocus className="primary" onClick={play} disabled={busy || game.running} title={h.startHint}>
                  <Icon name="play" size={22} /> {h.start}
                </button>
              )}
              {game && !conflict && (
                <button data-nav data-autofocus={!launchable || undefined} className={launchable ? undefined : "primary"} onClick={() => sync()} disabled={busy || game.running}>
                  <Icon name="sync" size={22} /> {busy ? h.syncing : h.syncNow}
                </button>
              )}
              {game && (
                <button data-nav onClick={onMedia}>
                  <Icon name="trophy" size={22} /> {h.sections.media}
                </button>
              )}
              {game && (
                <button data-nav onClick={onSettings}>
                  <Icon name="settings" size={22} /> {h.gameSettings}
                </button>
              )}
              <button data-nav onClick={() => setSheet("options")}>
                <Glyph b="x" /> {h.options}
              </button>
            </div>
            {game?.replaced && (
              <div className="hh-row">
                <span className="hh-fact">
                  <Icon name="restore" size={19} />
                  <DeviceChip name={game.replaced.device} />
                  <When at={game.replaced.at} />
                </span>
                <button data-nav onClick={undo} disabled={busy || game.running}>
                  {t.saves.undo}
                </button>
              </div>
            )}
          </div>
          <aside className="hh-panel" aria-label={h.details}>
            <h2>
              <Pill tone={status.tone}>{status.label}</Pill>
            </h2>
            <dl>
              {game && (
                <div>
                  <dt>{t.kit.lastSync}</dt>
                  <dd>
                    <When at={game.lastSyncAt} />
                    {game.lastSyncedDevice && <DeviceChip name={game.lastSyncedDevice} here={game.lastSyncedDevice === overview.deviceName} />}
                  </dd>
                </div>
              )}
              {playtime > 0 && (
                <div>
                  <dt>{h.playtime}</dt>
                  <dd>{duration(playtime)}</dd>
                </div>
              )}
              {check && (
                <div>
                  <dt>{h.localSaves}</dt>
                  <dd>
                    {bytes(check.localSize)}
                    {backups > 0 && <span className="muted"> · {h.backups(backups)}</span>}
                  </dd>
                </div>
              )}
              {ach && (
                <div>
                  <dt>{t.achievements.tab}</dt>
                  <dd>
                    {ach.unlocked} / {ach.total}
                  </dd>
                </div>
              )}
              {devs && devs.devices.length > 0 && (
                <div>
                  <dt>{h.devicesTitle}</dt>
                  <dd className="hh-dd-chips">
                    {devs.devices.map((d) => (
                      <DeviceChip key={d.device} name={d.device} kind={d.kind} />
                    ))}
                  </dd>
                </div>
              )}
              {game && overview.cloud.kind !== "none" && (
                <div>
                  <dt>{h.autoSync}</dt>
                  <dd>{game.auto.on ? h.on : game.auto.blocked ? t.savelib.autoBlocked[game.auto.blocked] : h.off}</dd>
                </div>
              )}
              {game && (
                <div>
                  <dt>Steam</dt>
                  <dd>{game.store ? h.steamStore : game.steam ? (game.steam.enabled ? h.steamSyncOn : h.off) : h.steamNotAdded}</dd>
                </div>
              )}
            </dl>
          </aside>
        </div>

        {game && overview.cloud.kind !== "none" && <GameFiles gameKey={game.key} running={game.running} />}

        <section>
          <h2 className="hh-source-head">
            {groups.length > 0 ? (
              <>
                <PlatformMark mark={marks[sources?.herePlatform ?? ""]} label={t.sources.hereName(sources?.hereName ?? "")} size={24} strong />
                <DeviceChip name={overview.deviceName} here />
              </>
            ) : (
              h.history
            )}
          </h2>
          {data === null && <Spinner />}
          {data?.snapshots.length === 0 && <p className="muted">{t.saves.empty}</p>}
          <div className="hh-list">
            {top.map((r) => row(r.s))}
            {auto.length > 0 && (
              <button data-nav className="hh-list-row" onClick={() => setAutoOpen(!autoOpen)}>
                <span className="muted">
                  {autoOpen ? "▾" : "▸"} {t.saves.auto(auto.length)}
                </span>
              </button>
            )}
            {autoOpen && auto.map((r) => row(r.s))}
          </div>
        </section>

        {groups.map((src) => (
          <section key={src.id}>
            <h2 className="hh-source-head">
              {src.kind === "device" ? <DeviceChip name={src.name} /> : <PlatformMark mark={marks[src.platform]} label={src.name} size={24} strong />}
              {src.kind !== "version" && <span className="line-tag">{src.kind === "device" ? t.sources.ownTag : t.sources.sharedTag}</span>}
              {src.devices
                .filter((d) => src.kind !== "device" || d !== src.name)
                .map((d) => (
                  <DeviceChip key={d} name={d} />
                ))}
              {src.take.kind === "convert" && <ConvertChip hint={t.sources.convertHint(src.take.how)} />}
            </h2>
            <div className="hh-list">
              {src.snapshots.map((s) => {
                const named = s.locked && !!s.comment;
                const version = versionOf(s);
                return (
                  <button key={s.id} data-nav className="hh-list-row hh-save" onClick={() => setPickedElsewhere({ source: src, snapshot: s })}>
                    <PlatformMark mark={marks[s.platform ?? ""]} size={22} />
                    <span className="hh-save-when">
                      {named ? <b>{s.comment}</b> : <When at={s.createdAt} strong />}
                      {named && <When at={s.createdAt} />}
                      {version && <span className="version-tag">{version}</span>}
                    </span>
                    <DeviceChip name={s.deviceName} />
                    <span className="hh-save-mark">
                      {s.incomplete ? <Pill tone="warn">{t.saves.incomplete}</Pill> : <Delta cmp={cmpOf(s, here)} />}
                      <PlayDelta secs={playedOf(s, here)} quiet />
                    </span>
                    <span className="muted hh-save-size">{bytes(s.totalSize)}</span>
                  </button>
                );
              })}
            </div>
          </section>
        ))}
      </main>
      <Hints items={[["a", h.select], ...(game ? ([["y", h.syncNow]] as Array<[Button, string]>) : []), ["x", h.options], ["b", h.back]]} />

      {sheet === "options" && <Sheet title={name} items={options} onClose={() => setSheet(null)} />}
      {sheet === "collections" && (
        <Sheet
          title={h.toCollection}
          onClose={() => setSheet("options")}
          items={[
            ...collections.map((c) => ({
              label: c,
              icon: "bookmark",
              on: !!card?.collections.includes(c),
              onPress: () => (setSheet(null), void actions.shelve(`col:${c}`, !card?.collections.includes(c))),
            })),
            { label: h.newCollection, icon: "plus", gap: collections.length > 0, onPress: () => (setSheet(null), setTyping("collection")) },
          ]}
        />
      )}
      {typing === "backup" && (
        <Keyboard
          title={h.backupName}
          value={t.game.backupDefault(backups + 1)}
          onChange={() => undefined}
          onDone={(v) => {
            setTyping(null);
            void actions.backup(v.trim() || t.game.backupDefault(backups + 1)).then(load);
          }}
          onCancel={() => setTyping(null)}
        />
      )}
      {typing === "collection" && (
        <Keyboard
          title={h.newCollection}
          value=""
          onChange={() => undefined}
          onDone={(v) => {
            setTyping(null);
            if (v.trim()) void actions.shelve(`col:${v.trim()}`, true);
          }}
          onCancel={() => setTyping(null)}
        />
      )}
      {reporting && <ReportBig kind="misdetected" gameKey={gameKey} onClose={() => setReporting(false)} />}
      {dialog}

      {picked && (
        <Dialog
          title={h.versionActions(picked.deviceName, dateTime(picked.createdAt))}
          onClose={() => setPicked(null)}
          buttons={[
            ...(game && !isCurrent(picked)
              ? [{ b: "a" as Button, label: t.saves.makeCurrent, onPress: () => makeCurrent(picked), disabled: game.running || !!picked.incomplete }]
              : []),
            {
              b: "x",
              label: t.saves.sendTo,
              onPress: () => (setApplying({ source: gameKey, sourceName: name, snapshot: picked }), setPicked(null)),
              disabled: !!picked.incomplete,
            },
            { b: "b", label: h.cancel, onPress: () => setPicked(null) },
          ]}
        >
          <SaveCard side={snapSide(picked.locked && picked.comment ? picked.comment : variantLabel(members.find((m) => m.key === gameKey) ?? members[0]), picked, isCurrent(picked) ? null : here, marks, overview.deviceId)} />
          {picked.incomplete && <p className="muted">{t.saves.incompleteHint}</p>}
          {/* What "设为当前" does, in the desktop's words: here, and beyond this device. */}
          {game && !isCurrent(picked) && !picked.incomplete && <p>{t.saves.makeCurrentReach[data?.line ?? "shared"]}</p>}
          {game && !isCurrent(picked) && (data?.tooNew ?? []).includes(picked.id) && <p className="muted">{t.saves.tooNew(picked.gameVersion ?? "?")}</p>}
          {game && !isCurrent(picked) && note && <p className="muted">{note}</p>}
          {game && !isCurrent(picked) && !picked.incomplete && (
            <p className="hh-caption">
              <Icon name="shield" size={20} />
              {t.kit.keptFirst}
            </p>
          )}
        </Dialog>
      )}
      {pickedElsewhere && (
        <ElsewhereDialog
          picked={pickedElsewhere}
          here={here}
          hereName={sources?.hereName ?? name}
          marks={marks}
          deviceId={overview.deviceId}
          game={game}
          note={note}
          tooNew={(sources?.tooNew ?? []).includes(pickedElsewhere.snapshot.id)}
          busy={busy}
          onTake={() => takeHere(pickedElsewhere.source, pickedElsewhere.snapshot)}
          onSend={(src) => (setApplying({ source: src, sourceName: pickedElsewhere.source.name, snapshot: pickedElsewhere.snapshot }), setPickedElsewhere(null))}
          onClose={() => setPickedElsewhere(null)}
        />
      )}
      {applying && (
        <Apply
          overview={overview}
          {...applying}
          onClose={() => setApplying(null)}
          onDone={async (target) => {
            setApplying(null);
            await onChanged();
            if (target !== gameKey) onOpen(target);
            else load();
          }}
        />
      )}
    </>
  );
}

/** A save as one side of a comparison: `other` is what it is compared with. */
function snapSide(name: string, s: SnapshotSummary, other: SnapshotSummary | null | undefined, marks: Record<string, Mark>, deviceId: string, newer?: boolean): Side {
  return {
    name,
    mark: marks[s.platform ?? ""],
    device: s.deviceName,
    mine: s.deviceId === deviceId,
    at: s.createdAt,
    playtime: s.playtime,
    played: playedOf(s, other),
    size: s.totalSize,
    files: s.fileCount,
    newer,
  };
}

/**
 * A save of another source, picked on the game screen: A takes it here
 * (kept first, can be undone), X sends it to another version. What it is
 * compared with the save here, and why it can't be taken when it can't.
 */
function ElsewhereDialog({
  picked: { source, snapshot },
  here,
  hereName,
  marks,
  deviceId,
  game,
  note,
  tooNew,
  busy,
  onTake,
  onSend,
  onClose,
}: {
  picked: { source: SaveSource; snapshot: SnapshotSummary };
  here?: SnapshotSummary;
  hereName: string;
  marks: Record<string, Mark>;
  deviceId: string;
  game?: { name: string; running: boolean };
  note: string | null;
  tooNew: boolean;
  busy: boolean;
  onTake: () => void;
  onSend: (key: string) => void;
  onClose: () => void;
}) {
  const t = useT();
  const never = source.take.kind === "never" ? source.take.reason : null;
  const same = !!here && snapshot.contentHash === here.contentHash;
  return (
    <Dialog
      title={t.handheld.versionActions(snapshot.deviceName, dateTime(snapshot.createdAt))}
      onClose={onClose}
      buttons={[
        ...(game && !same
          ? [{ b: "a" as Button, label: t.sources.takeHere, onPress: onTake, disabled: busy || game.running || !!snapshot.incomplete || !!never }]
          : []),
        ...(source.key ? [{ b: "x" as Button, label: t.saves.sendTo, onPress: () => onSend(source.key!), disabled: !!snapshot.incomplete }] : []),
        { b: "b", label: t.handheld.cancel, onPress: onClose },
      ]}
    >
      <SaveCompare
        there={snapSide(source.name, snapshot, here, marks, deviceId, !!here && Date.parse(snapshot.createdAt) > Date.parse(here.createdAt))}
        here={here ? snapSide(hereName, here, null, marks, deviceId) : { name: hereName, empty: true }}
      />
      {source.take.kind === "convert" && (
        <div className="hh-row">
          <ConvertChip hint={t.sources.convertHint(source.take.how)} />
        </div>
      )}
      {never && <p className="hh-warn">{never}</p>}
      {snapshot.incomplete && <p className="muted">{t.saves.incompleteHint}</p>}
      {game && !same && !never && !snapshot.incomplete && (
        <p className="hh-caption">
          <Icon name="shield" size={20} />
          {t.kit.keptFirst}
        </p>
      )}
      {game && tooNew && <p className="muted">{t.saves.tooNew(snapshot.gameVersion ?? "?")}</p>}
      {game && !source.key && note && <p className="muted">{note}</p>}
    </Dialog>
  );
}

/** Apply a save version to a game on this device: pick it, look, confirm. */
function Apply({
  overview,
  source,
  sourceName,
  snapshot,
  target: preset,
  onClose,
  onDone,
}: {
  overview: Overview;
  source: string;
  sourceName: string;
  snapshot: SnapshotSummary;
  target?: string;
  onClose: () => void;
  onDone: (target: string) => Promise<void>;
}) {
  const t = useT();
  const h = t.handheld;
  const s = t.savelib;
  const ui = useUi();
  const [target, setTarget] = useState<string | null>(preset ?? null);
  const [plan, setPlan] = useState<TransferPlan | null>(null);
  const [error, setError] = useState<string | null>(null);
  const family = familyOf(overview, source).map((m) => m.key);
  const targets = overview.games.filter((g) => g.key !== source).sort((a, b) => Number(family.includes(b.key)) - Number(family.includes(a.key)));
  const tg = overview.games.find((g) => g.key === target);

  const request = (key: string) => ({ from: { key: source, snapshot: snapshot.id }, target: key, base: null, picks: [] });
  useEffect(() => {
    if (!target) return;
    setPlan(null);
    setError(null);
    api.migrationPlan(request(target)).then(setPlan, (e) => setError(errorText(e)));
  }, [source, snapshot.id, target]);

  const apply = async () => {
    if (!tg) return;
    try {
      const r = await api.migrationRun(request(tg.key));
      if (r.failed || !r.outcome) return ui.toast(r.failed?.reason ?? msg().migration.blocker.nothing, "bad");
      const o = r.outcome;
      ui.toast(o.kind === "uploaded" ? msg().handheld.applyDone(tg.name) : outcomeText(o, tg.name));
      await onDone(tg.key);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  if (!tg) {
    return (
      <Dialog title={h.applyPick} onClose={onClose} buttons={[{ b: "b", label: h.cancel, onPress: onClose }]}>
        <div className="hh-list hh-pick">
          {targets.map((g) => (
            <button key={g.key} data-nav className="hh-list-row" onClick={() => setTarget(g.key)}>
              <b>{g.name}</b>
              <span className="muted">{variantLabel({ key: g.key, name: g.name, game: g, playable: g.playable, source: g.source, family: g.family })}</span>
            </button>
          ))}
        </div>
      </Dialog>
    );
  }

  const blocked = !plan || plan.blockers.length > 0;
  return (
    <Dialog
      title={s.applyTitle(sourceName)}
      onClose={onClose}
      buttons={[
        { b: "a", label: plan ? h.applyConfirm(plan.items.length) : h.apply, onPress: apply, disabled: blocked },
        { b: "b", label: h.cancel, onPress: onClose },
      ]}
    >
      <p>
        → <b>{tg.name}</b>
      </p>
      {error && <p className="hh-error">{error}</p>}
      {!plan && !error && <p className="muted">{h.planning}</p>}
      {plan && (
        <>
          <p className="muted">{plan.same ? s.modeSame : plan.toXbox ? s.modeToXbox : plan.fromXbox ? s.modeFromXbox(plan.xboxRule) : s.modeFiles}</p>
          {plan.toXbox && <p className="hh-warn">{s.xboxSteps}</p>}
          {plan.blockers.map((b) => (
            <p key={b.kind} className="hh-warn">
              {blockerText(b)}
            </p>
          ))}
          {!plan.needsFolder && <p className="muted">{s.matched(plan.matched, plan.items.length)}</p>}
          {!plan.same && !plan.needsFolder && plan.matched === 0 && plan.items.length > 0 && <p className="hh-warn">{s.noneMatched}</p>}
          {plan.left.length > 0 && <p className="hh-warn">{t.migration.leftToggle(plan.left.length)}</p>}
          <p className="muted small">{s.safe}</p>
        </>
      )}
    </Dialog>
  );
}

/** Settings → Cloud, or the library's row while there is none: CloudSetup with the settings it reads. */
function CloudScreen({ onDone, onBack }: { onDone: () => Promise<void>; onBack: () => void }) {
  const ui = useUi();
  const [settings, setSettings] = useState<SettingsData | null>(null);
  useEffect(() => {
    api.settings().then(setSettings, (e) => ui.toast(errorText(e), "bad"));
  }, [ui]);
  if (!settings)
    return (
      <div className="hh-center">
        <Spinner />
      </div>
    );
  return (
    <CloudSetup
      settings={settings}
      onBack={onBack}
      onDone={async (text) => {
        ui.toast(text, "ok");
        await onDone();
      }}
    />
  );
}

function Settings({
  overview,
  onSection,
  onLibrary,
  onDesktop,
  onChanged,
  onCloud,
  onGuide,
}: {
  overview: Overview;
  onSection: (d: number) => void;
  onLibrary: () => void;
  onDesktop: () => void;
  onChanged: () => Promise<void>;
  onCloud: () => void;
  onGuide: () => void;
}) {
  const t = useT();
  const h = t.handheld;
  const ui = useUi();
  const [info, setInfo] = useState<HandheldInfo | null>(null);
  const [asking, setAsking] = useState(false);
  const load = () => api.handheldInfo().then(setInfo, () => undefined);
  useEffect(() => {
    load();
    const id = requestAnimationFrame(focusFirst);
    return () => cancelAnimationFrame(id);
  }, []);
  useButtons({ b: onLibrary, lb: () => onSection(-1), rb: () => onSection(1) });
  const [sounds, setSounds] = useSounds();
  const [naming, setNaming] = useState(false);
  const [version, setVersion] = useState<string | null>(null);
  useEffect(() => {
    api.settings().then((s) => setVersion(s.version), () => undefined);
  }, []);
  const rename = async (name: string) => {
    setNaming(false);
    if (!name.trim() || name.trim() === overview.deviceName) return;
    try {
      await api.renameDevice(overview.deviceId, name.trim());
      ui.toast(msg().handheld.renamed, "ok");
      await onChanged();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };
  const pause = async () => {
    try {
      const now = !overview.paused;
      await api.setSyncPaused(now);
      ui.toast(now ? msg().handheld.paused : msg().handheld.resumed, "ok");
      await onChanged();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };
  const update = async () => {
    try {
      const u = await api.checkUpdate();
      ui.toast(u.available ? `Ludonimbus ${u.version ?? ""}` : msg().settings.upToDate(u.current), u.available ? "info" : "ok");
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };
  const shown = useLayout();
  const [layoutChoice, setLayoutChoice] = useState<Layout | null>(chosenLayout());
  const pickLayout = (l: Layout | null) => {
    chooseLayout(l);
    setLayoutChoice(l);
  };

  const setMode = async (m: HandheldMode) => {
    await api.setHandheldMode(m);
    load();
  };

  const addToSteam = async () => {
    setAsking(false);
    try {
      const accounts = await api.steamAccounts();
      if (!accounts.selected) {
        ui.toast(msg().handheld.steamNone, "bad");
        return;
      }
      await api.steamAddLudonimbus(accounts.selected, true);
      ui.toast(msg().handheld.steamAdded);
      load();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  // Linux: the Decky plugin (a terminal asks for the password) and the background service.
  const deckyInstall = async () => {
    try {
      const lingering = await api.deckyInstall();
      ui.toast(lingering === false ? msg().handheld.serviceLinger : msg().handheld.deckyTerminal);
      load();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };
  const deckySave = async () => {
    try {
      const p = await api.deckySaveZip();
      ui.toast(info?.decky?.droiddeck ? msg().handheld.deckySavedDroid(p) : msg().handheld.deckySaved(p));
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };
  const serviceOn = async () => {
    try {
      const lingering = await api.serviceInstall();
      ui.toast(lingering ? msg().handheld.serviceStarted : msg().handheld.serviceLinger);
      load();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  return (
    <>
      <main className="hh-main hh-settings">
        <section>
          <h2>{h.cloud}</h2>
          <p>{overview.cloud.kind === "none" ? h.noCloud : overview.cloud.label}</p>
          <div className="hh-list">
            <button
              data-nav
              data-autofocus={overview.cloud.kind === "none" || undefined}
              className={`hh-list-row${overview.cloud.kind === "none" ? " primary" : ""}`}
              onClick={onCloud}
            >
              <Icon name="cloud" size={20} /> {overview.cloud.kind === "none" ? h.connectCloud : h.changeCloud}
            </button>
            <button data-nav className="hh-list-row" onClick={() => setNaming(true)}>
              {h.device(overview.deviceName)} · {h.rename}
            </button>
            <button data-nav className={`hh-list-row${overview.paused ? " on" : ""}`} onClick={pause}>
              {overview.paused ? "● " : "○ "}
              {h.pause}
            </button>
          </div>
        </section>
        <section>
          <h2>{t.settings.sections.accounts}</h2>
          <Accounts onChanged={() => void onChanged()} />
        </section>
        <section>
          <h2>{h.promptsTitle}</h2>
          <p className="muted">{h.promptsText}</p>
          <div className="hh-list">
            {(["auto", "on", "off"] as HandheldMode[]).map((m, i) => (
              <button key={m} data-nav data-autofocus={i === 0 || undefined} className={`hh-list-row${info?.mode === m ? " on" : ""}`} onClick={() => setMode(m)}>
                {info?.mode === m ? "● " : "○ "}
                {h.modes[m]}
              </button>
            ))}
          </div>
        </section>
        <section>
          <h2>{h.layout}</h2>
          <div className="hh-list">
            {([null, "xbox", "playstation", "nintendo", "deck"] as Array<Layout | null>).map((l) => (
              <button key={l ?? "auto"} data-nav className={`hh-list-row${layoutChoice === l ? " on" : ""}`} onClick={() => pickLayout(l)}>
                {layoutChoice === l ? "● " : "○ "}
                {h.layouts[l ?? "auto"]}
                {l === null && <span className="muted"> · {h.layouts[shown]}</span>}
              </button>
            ))}
          </div>
          <button data-nav className={`hh-list-row${sounds ? " on" : ""}`} onClick={() => setSounds(!sounds)}>
            {sounds ? "● " : "○ "}
            {h.sounds}
          </button>
        </section>
        <section>
          <h2>{h.steamTitle}</h2>
          <p className="muted">{info?.inSteam ? h.steamIn : h.steamNot}</p>
          {!info?.inSteam && (
            <button data-nav onClick={() => setAsking(true)}>
              {h.steamAdd}
            </button>
          )}
        </section>
        {info?.decky && (
          <section>
            <h2>{h.deckyTitle}</h2>
            <p className="muted">{h.guide.deckyWhy}</p>
            <div className="hh-row">
              {info.decky.installed != null ? (
                <Badge tone={info.decky.installed === info.decky.bundled ? "ok" : "warn"}>{info.decky.installed === info.decky.bundled ? h.deckyIn : h.deckyOld}</Badge>
              ) : (
                <Badge tone="muted">{info.decky.loader || info.decky.droiddeck ? h.deckyNot : h.deckyNoLoader}</Badge>
              )}
              {info.decky.terminal && info.decky.installed !== info.decky.bundled && (
                <button data-nav onClick={() => void deckyInstall()}>
                  <Icon name="download" size={20} /> {info.decky.installed == null ? h.deckyInstall : h.deckyUpdate}
                </button>
              )}
              <button data-nav onClick={() => void deckySave()}>
                {h.deckySave}
              </button>
            </div>
          </section>
        )}
        {info?.service.systemd && (
          <section>
            <h2>{h.serviceTitle}</h2>
            <p className="muted">{h.serviceHint}</p>
            <div className="hh-row">
              {info.service.running ? (
                <Badge tone="ok">{h.serviceRunning}</Badge>
              ) : (
                <button data-nav onClick={() => void serviceOn()}>
                  {info.service.installed ? h.serviceStart : h.serviceOn}
                </button>
              )}
            </div>
          </section>
        )}
        <section>
          <h2>{h.about}</h2>
          {version && <p className="muted">Ludonimbus {version}</p>}
          <div className="hh-row">
            <button data-nav onClick={update}>
              {h.checkUpdate}
            </button>
            <button data-nav onClick={onGuide}>
              {h.guide.again}
            </button>
          </div>
        </section>
        <section className="hh-row">
          <button data-nav onClick={onDesktop}>
            {h.toDesktop}
          </button>
          <button data-nav onClick={() => api.quitHandheld().then(onDesktop)}>
            {h.quit}
          </button>
        </section>
      </main>
      <Hints items={[["a", h.select], ["b", h.back]]} />
      {naming && <Keyboard title={h.deviceName} value={overview.deviceName} onChange={() => undefined} onDone={(v) => void rename(v)} onCancel={() => setNaming(false)} />}
      {asking && (
        <Dialog
          title={h.steamAdd}
          onClose={() => setAsking(false)}
          buttons={[
            { b: "a", label: h.steamAdd, onPress: addToSteam },
            { b: "b", label: h.cancel, onPress: () => setAsking(false) },
          ]}
        >
          <p>{h.steamAddConfirm}</p>
        </Dialog>
      )}
    </>
  );
}
