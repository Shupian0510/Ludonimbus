import { Fragment, useEffect, useMemo, useRef, useState, type CSSProperties, type MouseEvent, type ReactNode } from "react";
import { api, errorText, type AccountInfo, type GameSource, type GameView, type HandheldInfo, type Overview, type StatusReport } from "../api";
import { bytes, duration, outcomeText, playtimeTip, relTime, statusInfo } from "../format";
import { currentLang, msg, useT } from "../i18n";
import { sceneIs } from "../scene";
import { groupBySource, type Grouped, type SourceGroup, tagText } from "../source";
import { notBackedUp, syncRuleOf, syncRuleText } from "../syncRule";
import { type Member, membersOf, variantLabel } from "./SaveLibrary";
import { DifferBanner, DifferDialog, differenceKey, needsChoice, uploadAll } from "./SyncPolicy";
import { DeviceChip, Pill, Stat, When } from "./kit";
import { Badge, Button, Empty, Hint, Icon, ProgressBar, Skeleton, Spinner, Toggle, useUi } from "./ui";

function stored(storage: () => Storage, key: string): string | null {
  try {
    return storage().getItem(key);
  } catch {
    return null;
  }
}

function store(storage: () => Storage, key: string, value: string | null) {
  try {
    if (value === null) storage().removeItem(key);
    else storage().setItem(key, value);
  } catch {
    /* ignore */
  }
}

const local = () => localStorage;
const session = () => sessionStorage;

type Tone = "ok" | "info" | "warn" | "bad" | "muted";

/** How a game on this PC stands with the cloud, in a word and a colour. */
export function statusOf(game: GameView, check?: StatusReport, checking?: boolean): { label: string; tone: Tone } {
  const t = msg().library;
  if (game.running) return { label: t.running, tone: "info" };
  // A Steam game set to 「不备份」: whatever its last check said, Ludonimbus keeps nothing of it now.
  if (notBackedUp(game)) return { label: t.idle, tone: "muted" };
  if (!check) return { label: checking ? t.checking : t.notChecked, tone: "muted" };
  return statusInfo(check.status);
}

/**
 * Where a card stands: the most urgent state of any of its versions. Those
 * that wait for the user (`actionable`) are said in words on the card and
 * put it under 「待处理」; the others are a dot, named on hover.
 */
export interface CardState {
  label: string;
  tone: Tone;
  actionable: boolean;
  /** Lower is more urgent. */
  rank: number;
  /** The hover text: which version, when the card has several. */
  title: string;
  /** The version the state is of. */
  member: Member;
}

function memberState(m: Member, check: StatusReport | undefined, checking: boolean | undefined): Omit<CardState, "title" | "member"> {
  const t = msg();
  const s = t.format.status;
  const g = m.game;
  if (!g) return { label: t.savelib.cloudOnly, tone: "muted", actionable: false, rank: 90 };
  // 「不备份」: nothing to settle, nothing synced; below every version Ludonimbus does keep.
  if (notBackedUp(g) && !g.running) return { label: t.library.idle, tone: "muted", actionable: false, rank: 85 };
  const st = check?.status;
  if (!g.running) {
    if (st === "conflict" || g.conflict) return { label: s.conflict, tone: "warn", actionable: true, rank: 1 };
    if (st === "savesMissing") return { label: s.savesMissing, tone: "warn", actionable: true, rank: 2 };
    if (st === "error") return { label: s.error, tone: "bad", actionable: true, rank: 3 };
    // Newer saves that don't come by themselves: 「取回」.
    if ((st === "cloudNewer" || st === "canRestore") && !g.autoPull) return { label: s[st], tone: "info", actionable: true, rank: 4 };
    // Saves here the cloud doesn't have yet: 「上传」.
    if (st === "localChanged" || st === "notUploaded") return { label: s[st], tone: "info", actionable: true, rank: 5 };
    if (g.pending > 0) return { label: s.localChanged, tone: "info", actionable: true, rank: 5 };
  }
  if (g.running) return { label: t.library.running, tone: "info", actionable: false, rank: 10 };
  if (st === "cloudNewer" || st === "canRestore") return { label: `${s[st]} · ${t.hub.autoPulled}`, tone: "info", actionable: false, rank: 11 };
  if (!check) return { label: checking ? t.library.checking : t.library.notChecked, tone: "muted", actionable: false, rank: 40 };
  const info = statusInfo(check.status);
  return { ...info, actionable: false, rank: info.tone === "ok" ? 20 : 30 };
}

export function cardState(c: Card, checks: Record<string, StatusReport>, checking: Record<string, boolean>): CardState {
  let best: { m: Member; s: Omit<CardState, "title" | "member"> } | null = null;
  // The current version first: it wins a tie.
  for (const m of [c.main, ...c.members.filter((x) => x !== c.main)]) {
    const s = memberState(m, checks[m.key], checking[m.key]);
    if (!best || s.rank < best.s.rank) best = { m, s };
  }
  const { m, s } = best!;
  const title = c.members.length > 1 ? msg().hub.version(variantLabel(m), s.label) : s.label;
  return { ...s, title, member: m };
}

/** A version whose Steam shortcut or program needs fixing (not one set to 「不备份」). */
const fixable = (m: Member) => !!m.game && !notBackedUp(m.game) && needsAttention(m.game);

/** The card waits for the user: something to settle or take, saves to upload, a shortcut or program to fix. */
const waitsForUser = (c: Card, state: CardState) => state.actionable || c.members.some(fixable);

/** The version's view, on this PC or only in the cloud. */
const viewOf = (m: Member) => (m.game ?? m.cloud)!;

/** One mark per version of the game: what it runs on, where it is, and whether it is the one played now. */
interface Mark {
  label: string;
  logo: string | null;
  here: boolean;
  cloud: boolean;
  current: boolean;
  played: string | null;
}

/**
 * The versions of a game, as equal marks: the current one (played last)
 * first and lit, the others after it by when they were played. Nothing for
 * a game with one version and no program logo of its own: nothing to tell
 * apart.
 */
function marksOf(c: Card): Mark[] {
  const out: Mark[] = [];
  const order = [c.main, ...c.members.filter((m) => m !== c.main).sort((a, b) => playedAt(viewOf(b)) - playedAt(viewOf(a)))];
  for (const m of order) {
    const label = variantLabel(m);
    const played = viewOf(m).lastPlayed?.at ?? null;
    const seen = out.find((x) => x.label === label);
    if (seen) {
      seen.here ||= m.playable;
      seen.cloud &&= !!m.cloud;
      seen.logo ??= m.source.logo;
      if (played && (!seen.played || played > seen.played)) seen.played = played;
    } else {
      out.push({ label, logo: m.source.logo, here: m.playable, cloud: !!m.cloud, current: m === c.main, played });
    }
  }
  return out.length > 1 || out.some((m) => m.logo) ? out : [];
}

function Marks({ card }: { card: Card }) {
  const t = useT();
  const s = t.savelib;
  const marks = useMemo(() => marksOf(card), [card]);
  const [failed, setFailed] = useState<string[]>([]);
  if (marks.length === 0) return null;
  const many = marks.length > 1;
  return (
    <span className="card-marks">
      {marks.map((m) => {
        const where = m.cloud ? s.cloudOnly : m.here ? s.here : s.notHere;
        const title = [m.label, many && m.current ? s.current : where, m.played ? s.played(relTime(m.played)) : ""].filter(Boolean).join("\n");
        return (
          <span key={m.label} className={`mark${many && m.current ? " current" : ""}${m.here ? "" : " off"}`} title={title}>
            {m.logo && !failed.includes(m.label) ? (
              <img className="src-logo" src={m.logo} alt="" width={14} height={14} onError={() => setFailed((f) => [...f, m.label])} />
            ) : (
              m.label
            )}
          </span>
        );
      })}
    </span>
  );
}

function needsAttention(g: GameView): boolean {
  return ["changed", "runnerMoved", "shortcutMissing"].includes(g.health.state) || (!g.exeExists && !!g.exe);
}

/**
 * How Ludonimbus keeps a game's saves on this PC: syncs them, backs them up
 * beside Steam Cloud, keeps nothing (a Steam game set to 「不备份」), or the
 * game is only in the cloud.
 */
export type Keep = "sync" | "backup" | "none" | "cloud";

const keepOf = (g: GameView): Keep => (notBackedUp(g) ? "none" : g.store && g.store.mode !== "managed" ? "backup" : "sync");
const KEEP_RANK: Record<Keep, number> = { sync: 0, backup: 1, none: 2, cloud: 3 };

/** When a version was last played, as a number to sort by (0: never). */
const playedAt = (v: GameView | NonNullable<Member["cloud"]>) => (v.lastPlayed ? Date.parse(v.lastPlayed.at) : 0);

/**
 * One card in the library: a game with all its versions, on this PC and
 * only in the cloud (docs/plan-phase5.md §5). The versions are peers; the
 * card shows the current one, the one played last ([`lastplayed::current`]
 * in the backend: of those this PC can start, the one played last).
 */
export interface Card {
  key: string;
  name: string;
  source: GameSource;
  /** The current version. */
  main: Member;
  members: Member[];
  /** Some version of the game is on this PC: shown in colour. */
  playable: boolean;
  secs: number;
  /** The collection's shelves the game is on (any of its versions' cards). */
  shelves: string[];
  /** When any of its versions was last played (0: never). */
  played: number;
  /** How the most kept of its versions on this PC is kept. */
  keep: Keep;
}

export function cardsOf(overview: Overview): Card[] {
  const byFamily = new Map<string, Member[]>();
  for (const m of membersOf(overview)) {
    const list = byFamily.get(m.family);
    if (list) list.push(m);
    else byFamily.set(m.family, [m]);
  }
  const rank = (m: Member) => (m.playable ? 0 : m.game ? 1 : 2);
  return [...byFamily.values()].map((members) => {
    // The backend marks the current version; one that can be played here otherwise.
    const main = members.find((m) => viewOf(m).current) ?? [...members].sort((a, b) => rank(a) - rank(b))[0];
    // Every version carries the whole game's total (each hour counted once): not added up again.
    const secs = Math.max(0, ...members.map((m) => (m.game ?? m.cloud)?.playtime.totalSecs ?? 0));
    const shelves = [...new Set(members.flatMap((m) => (m.game ?? m.cloud)?.shelves ?? []))];
    const played = Math.max(0, ...members.map((m) => playedAt(viewOf(m))));
    const keep = members.flatMap((m) => (m.game ? [keepOf(m.game)] : [])).sort((a, b) => KEEP_RANK[a] - KEEP_RANK[b])[0] ?? "cloud";
    return { key: main.key, name: main.name, source: main.source, main, members, playable: members.some((m) => m.playable), secs, shelves, played, keep };
  });
}

const artOf = (m: Member) => viewOf(m).art;

export function Cover({ name, cover }: { name: string; cover: string | null }) {
  const [failed, setFailed] = useState(false);
  if (cover && !failed) {
    return <img src={cover} alt="" loading="lazy" onError={() => setFailed(true)} />;
  }
  return (
    <div className="cover-fallback">
      <span>{name}</span>
    </div>
  );
}

/**
 * The logo of an emulator, recomp or the Xbox app: the icon of the program
 * itself (see crates/core/src/logos.rs). Nothing when there is none.
 */
function Logo({ src, size }: { src: string | null; size: number }) {
  const [failed, setFailed] = useState(false);
  if (!src || failed) return null;
  return <img className="src-logo" src={src} alt="" width={size} height={size} onError={() => setFailed(true)} />;
}

/** A game's source in the list: its program's logo and the group's name. */
function SourceTag({ group, source }: { group: SourceGroup; source: GameSource }) {
  const text = tagText(group);
  if (!text) return null;
  const detail = source.detail ?? group.detail;
  return (
    <span className="src-tag" title={detail ?? undefined}>
      <Logo src={source.logo ?? group.logo} size={13} />
      {text}
    </span>
  );
}

/** How big the covers in the grid are. */
type CardSize = "s" | "m" | "l";
const CARD_MIN: Record<CardSize, number> = { s: 130, m: 170, l: 220 };

/** The order within each section: by name, or the game played last first. */
type Sort = "name" | "recent";

/** Display options: group by source, show the source filter, show games that aren't installed, order, cover size. */
function ViewMenu({
  grouped,
  setGrouped,
  showChips,
  setShowChips,
  showMissing,
  setShowMissing,
  sort,
  setSort,
  size,
  setSize,
}: {
  grouped: boolean;
  setGrouped: (v: boolean) => void;
  showChips: boolean;
  setShowChips: (v: boolean) => void;
  showMissing: boolean;
  setShowMissing: (v: boolean) => void;
  sort: Sort;
  setSort: (v: Sort) => void;
  size: CardSize;
  setSize: (v: CardSize) => void;
}) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const away = (e: globalThis.MouseEvent) => {
      if (!ref.current?.contains(e.target as Node)) setOpen(false);
    };
    const esc = (e: KeyboardEvent) => e.key === "Escape" && setOpen(false);
    document.addEventListener("mousedown", away);
    document.addEventListener("keydown", esc);
    return () => {
      document.removeEventListener("mousedown", away);
      document.removeEventListener("keydown", esc);
    };
  }, [open]);
  return (
    <div className="view-menu" ref={ref}>
      <div className="seg">
        <button className={open || grouped || !showMissing || sort !== "name" ? "on" : ""} onClick={() => setOpen(!open)} title={t.source.view} aria-expanded={open}>
          <Icon name="sliders" />
        </button>
      </div>
      {open && (
        <div className="popover" role="menu">
          <div className="popover-row">
            <span>{t.library.sort}</span>
            <div className="seg seg-text">
              {(["name", "recent"] as const).map((k) => (
                <button key={k} className={sort === k ? "on" : ""} onClick={() => setSort(k)}>
                  {t.library.sorts[k]}
                </button>
              ))}
            </div>
          </div>
          <label className="popover-row">
            <span>{t.source.groupBy}</span>
            <Toggle checked={grouped} onChange={setGrouped} />
          </label>
          <label className="popover-row">
            <span>{t.source.showChips}</span>
            <Toggle checked={showChips} onChange={setShowChips} />
          </label>
          <label className="popover-row">
            <span>{t.source.showMissing}</span>
            <Toggle checked={showMissing} onChange={setShowMissing} />
          </label>
          <div className="popover-row">
            <span>{t.source.cardSize}</span>
            <div className="seg seg-text">
              {(["s", "m", "l"] as const).map((k) => (
                <button key={k} className={size === k ? "on" : ""} onClick={() => setSize(k)}>
                  {t.source.sizes[k]}
                </button>
              ))}
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

type GroupAction = { id: string; mode: "sync" | "backup"; progress: string };

/** The versions on this PC of the games in a group that Ludonimbus keeps (what group actions run on). */
const localGames = (cards: Card[]) => cards.flatMap((c) => c.members.flatMap((m) => (m.game && !notBackedUp(m.game) ? [m.game] : [])));

/** A group's title, size and the actions that run on all of its games. */
function GroupHead({
  entry,
  busy,
  onRun,
}: {
  entry: Grouped<Card>;
  busy: GroupAction | null;
  onRun: (entry: Grouped<Card>, mode: "sync" | "backup") => void;
}) {
  const t = useT();
  const { group, games } = entry;
  const secs = games.reduce((n, g) => n + g.secs, 0);
  const mine = busy?.id === group.id ? busy : null;
  const action = (mode: "sync" | "backup", icon: string, label: string, title: string) => (
    <button className="btn btn-secondary btn-sm" disabled={!!busy || localGames(games).length === 0} onClick={() => onRun(entry, mode)} title={title}>
      {mine?.mode === mode ? <span className="spinner" /> : <Icon name={icon} size={15} />}
      {mine?.mode === mode ? `${label} ${mine.progress}` : label}
    </button>
  );
  return (
    <div className="lib-group-head">
      {group.logo && (
        <span className="src-tile">
          <Logo src={group.logo} size={22} />
        </span>
      )}
      <h2>{group.label}</h2>
      <span className="lib-group-meta">
        {group.detail && <span className="muted">{group.detail}</span>}
        <Stat icon="library">{t.source.games(games.length)}</Stat>
        {secs > 0 && <Stat icon="clock">{duration(secs)}</Stat>}
      </span>
      <div className="lib-group-actions">
        {action("sync", "sync", t.source.syncAll, t.source.syncAllTitle)}
        {action("backup", "upload", t.source.backupAll, t.source.backupAllTitle)}
      </div>
    </div>
  );
}

/** Check every game again: an icon button that turns into a spinner while it runs. */
function RefreshButton({ onRefresh, title }: { onRefresh: () => Promise<void>; title: string }) {
  const [busy, setBusy] = useState(false);
  return (
    <button
      className="icon-btn icon-btn-lg"
      title={title}
      aria-label={title}
      disabled={busy}
      onClick={async () => {
        setBusy(true);
        try {
          await onRefresh();
        } finally {
          setBusy(false);
        }
      }}
    >
      {busy ? <Spinner /> : <Icon name="sync" />}
    </button>
  );
}

/** How a game syncs by itself, in a word or two; in full on hover (docs/plan-positioning.md §2). */
function RuleTag({ game, paused }: { game: GameView; paused: Overview["paused"] }) {
  const rule = syncRuleOf(game, paused);
  const r = syncRuleText(rule);
  return (
    <span className={`rule-tag rule-${rule}`} title={`${r.text}\n\n${r.hint}`}>
      {r.short}
    </span>
  );
}

/** What the handheld check found, once while the app runs. */
let handheldSeen: HandheldInfo | null | undefined;

/**
 * A handheld (by its firmware, or the Xbox full screen experience / Steam's
 * controller interface being up) that isn't set up as one: one line, until
 * set up or waved off. What the first-run guide asked before.
 */
function HandheldLine() {
  const t = useT();
  const ui = useUi();
  const [info, setInfo] = useState<HandheldInfo | null>(handheldSeen ?? null);
  const [gone, setGone] = useState(() => stored(local, "ln.handheldLine") === "1");
  useEffect(() => {
    if (gone || handheldSeen !== undefined) return;
    api.handheldInfo().then(
      (i) => setInfo((handheldSeen = i)),
      () => (handheldSeen = null),
    );
  }, [gone]);
  if (gone || !info || !(info.device || info.xboxFse || info.steamGamepadUi) || info.mode !== "auto") return null;
  const hide = () => {
    setGone(true);
    store(local, "ln.handheldLine", "1");
  };
  return (
    <div className="banner banner-info">
      <Icon name="dev-handheld" />
      <span>
        {info.device ? t.hub.handheld(info.device) : t.hub.handheldOther} <Hint text={t.hub.handheldHint} />
      </span>
      <Button
        small
        kind="primary"
        onClick={async () => {
          try {
            await api.setHandheldMode("on");
            if (handheldSeen) handheldSeen = { ...handheldSeen, mode: "on" };
            ui.toast(msg().hub.handheldDone);
            hide();
          } catch (e) {
            ui.toast(errorText(e), "bad");
          }
        }}
      >
        {t.hub.handheldYes}
      </Button>
      <button className="icon-btn" onClick={hide} title={t.policy.notNow} aria-label={t.policy.notNow}>
        <Icon name="x" size={14} />
      </button>
    </div>
  );
}

/** Which of the overview's figures filters the library (「待处理」 or one way the games are kept). */
type StateFilter = "pending" | Keep;

/** One figure of the overview, which is also a filter: an icon in its colour, the count, what it counts. */
function Tile({
  tone,
  icon,
  count,
  label,
  title,
  on,
  index,
  onClick,
  children,
}: {
  tone: Tone | "accent";
  icon: string;
  count: ReactNode;
  label: string;
  title?: string;
  on?: boolean;
  index: number;
  onClick?: () => void;
  children?: ReactNode;
}) {
  return (
    <button
      className={`lib-tile tile-${tone}${on ? " on" : ""}`}
      onClick={onClick}
      disabled={!onClick}
      aria-pressed={onClick ? !!on : undefined}
      title={title}
      style={{ "--i": index } as CSSProperties}
    >
      <span className="lib-tile-icon">
        <Icon name={icon} size={16} />
      </span>
      <span className="lib-tile-text">
        <b>{count}</b>
        <span>{label}</span>
        {children}
      </span>
    </button>
  );
}

/** How much of the cloud drive is used, once while the app runs (it asks the cloud). */
let usageSeen: AccountInfo | null | undefined;

/** The cloud drive's use, as the overview's last figure; opens Settings. Nothing when the cloud doesn't say. */
function UsageTile({ cloud, index, onSettings }: { cloud: Overview["cloud"]; index: number; onSettings: () => void }) {
  const t = useT();
  const [info, setInfo] = useState<AccountInfo | null>(usageSeen ?? null);
  const live = cloud.kind !== "none" && !cloud.error;
  useEffect(() => {
    if (!live || usageSeen !== undefined) return;
    // Just after the games' first checks start, which matter more.
    const id = setTimeout(() => {
      api.cloudAccount().then(
        (i) => setInfo((usageSeen = i)),
        () => (usageSeen = null),
      );
    }, 400);
    return () => clearTimeout(id);
  }, [live]);
  if (!live || info?.used == null) return null;
  const title = info.total ? t.library.usageTitle(bytes(info.used), bytes(info.total)) : bytes(info.used);
  return (
    <Tile tone="accent" icon="cloud" count={bytes(info.used)} label={t.library.tiles.usage} title={title} index={index} onClick={onSettings}>
      {info.total ? <ProgressBar value={info.used / info.total} /> : null}
    </Tile>
  );
}

/** What a card's quick button does: open the game to settle it, take the cloud's newer saves, upload the ones here. */
type Quick = { kind: "open" | "take" | "upload"; member: Member };

/** The library while the overview loads: its head, the overview's figures and the covers, in their shapes. */
export function LibrarySkeleton() {
  const t = useT();
  return (
    <div className="page library">
      <header className="page-head">
        <div>
          <h1>{t.library.title}</h1>
          <p className="muted">{t.common.loading}</p>
        </div>
      </header>
      <Skeleton kind="tile" count={4} />
      <Skeleton kind="cover" count={12} />
    </div>
  );
}

export function Library({
  overview,
  checks,
  checking,
  onOpen,
  onAdd,
  onRefresh,
  onChanged,
  onSettings,
  onCollection,
  statusesReady,
  onChecks,
}: {
  overview: Overview;
  checks: Record<string, StatusReport>;
  checking: Record<string, boolean>;
  onOpen: (key: string) => void;
  onAdd: () => void;
  onRefresh: () => Promise<void>;
  /** After a group action: reload and check these games again. */
  onChanged: (keys: string[]) => Promise<void>;
  onSettings: () => void;
  /** Open the collection, where the archived games are. */
  onCollection: () => void;
  /** Every game was checked since the app started: the line about games that differ from the cloud can show. */
  statusesReady?: boolean;
  /** Statuses that came back from 「全部同步」: take them as they are. */
  onChecks?: (reports: Record<string, StatusReport>) => Promise<void>;
}) {
  const t = useT();
  const ui = useUi();
  const [view, setView] = useState<"grid" | "list">(() => (sceneIs("library-list") || stored(local, "ln.view") === "list" ? "list" : "grid"));
  const [query, setQuery] = useState("");
  const [grouped, setGrouped] = useState(() => stored(local, "ln.group") === "1" || sceneIs("library-sources"));
  const [showChips, setShowChips] = useState(() => stored(local, "ln.sourceChips") !== "0");
  const [showMissing, setShowMissing] = useState(() => stored(local, "ln.showMissing") !== "0");
  const [sort, setSort] = useState<Sort>(() => (stored(local, "ln.sort") === "recent" ? "recent" : "name"));
  const [size, setSize] = useState<CardSize>(() => (["s", "m", "l"].includes(stored(local, "ln.cardSize") ?? "") ? (stored(local, "ln.cardSize") as CardSize) : "m"));
  const setSizeSaved = (v: CardSize) => {
    setSize(v);
    store(local, "ln.cardSize", v);
  };
  // Kept while moving between the library and a game, not across restarts.
  const [filter, setFilter] = useState<string | null>(() => stored(session, "ln.source"));
  // One figure of the overview picked: only the games that wait for the user (「待处理」), or that are kept one way.
  const [stateFilter, setStateFilter] = useState<StateFilter | null>(() => (sceneIs("library-pending") ? "pending" : (stored(session, "ln.state") as StateFilter | null)));
  const [busy, setBusy] = useState<GroupAction | null>(null);
  // The games that differ from the cloud, listed for the user to settle.
  const [settling, setSettling] = useState<GameView[] | null>(null);
  // 「全部同步」 over the whole library: how far it got.
  const [syncingAll, setSyncingAll] = useState<string | null>(null);
  // A card's 「上传」 while it runs.
  const [uploading, setUploading] = useState<string | null>(null);
  // Games set to 「不备份」 are left out: Ludonimbus keeps nothing of them now.
  const kept = useMemo(() => overview.games.filter((g) => !notBackedUp(g)), [overview.games]);
  const differing = kept.filter((g) => needsChoice(g, checks[g.key]));
  const differKey = differenceKey(differing.map((g) => ({ game: g, check: checks[g.key] })));
  const [dismissed, setDismissed] = useState(() => stored(session, "ln.differ"));
  // Docs screenshots: the dialog that settles them, once every game was checked.
  const differScene = useRef(sceneIs("library-differ"));
  useEffect(() => {
    if (differScene.current && statusesReady && differing.length > 0) {
      differScene.current = false;
      setSettling(differing);
    }
  }, [statusesReady, differing]);

  const setViewSaved = (v: "grid" | "list") => {
    setView(v);
    store(local, "ln.view", v);
  };
  const setGroupedSaved = (v: boolean) => {
    setGrouped(v);
    store(local, "ln.group", v ? "1" : "0");
  };
  const setChipsSaved = (v: boolean) => {
    setShowChips(v);
    store(local, "ln.sourceChips", v ? "1" : "0");
  };
  const setFilterSaved = (id: string | null) => {
    setFilter(id);
    store(session, "ln.source", id);
  };
  const setStateSaved = (v: StateFilter | null) => {
    setStateFilter(v);
    store(session, "ln.state", v);
  };
  const setMissingSaved = (v: boolean) => {
    setShowMissing(v);
    store(local, "ln.showMissing", v ? "1" : "0");
  };
  const setSortSaved = (v: Sort) => {
    setSort(v);
    store(local, "ln.sort", v);
  };

  // Archived games are on the collection's shelf, not in the library.
  const everything = useMemo(() => cardsOf(overview), [overview]);
  const allCards = useMemo(() => everything.filter((c) => !c.shelves.includes("archived")), [everything]);
  const archivedCount = everything.length - allCards.length;
  // Sections: the games Ludonimbus keeps on this PC; then the Steam games set to
  // 「不备份」; then the grey ones (only their saves here, or only in the cloud).
  // By name or by when they were played within each. Groups keep this order.
  const sectionOf = (c: Card) => (c.keep === "none" ? 1 : c.playable ? 0 : 2);
  const sorted = useMemo(() => {
    const lang = currentLang();
    return allCards
      .filter((c) => showMissing || c.playable)
      .sort((a, b) => sectionOf(a) - sectionOf(b) || (sort === "recent" ? b.played - a.played : 0) || a.name.localeCompare(b.name, lang));
  }, [allCards, showMissing, sort]);
  // Groups of the whole library (for the filter), and of the games shown.
  const all = useMemo(() => groupBySource(sorted), [sorted]);
  // Where each card stands, over all of its versions.
  const states = useMemo(() => new Map(sorted.map((c) => [c.key, cardState(c, checks, checking)])), [sorted, checks, checking]);
  const waiting = useMemo(() => new Set(sorted.filter((c) => waitsForUser(c, states.get(c.key)!)).map((c) => c.key)), [sorted, states]);
  // A hidden filter bar shows the whole library.
  const active = showChips && filter && all.groups.some((g) => g.group.id === filter) ? filter : null;
  // Search and source first: the overview counts what they leave.
  const base = useMemo(() => {
    const q = query.trim().toLowerCase();
    return sorted.filter((c) => c.members.some((m) => m.name.toLowerCase().includes(q)) && (!active || all.of.get(c.key)?.id === active));
  }, [sorted, query, active, all]);
  const counts = useMemo(() => {
    const n: Record<StateFilter, number> = { pending: 0, sync: 0, backup: 0, none: 0, cloud: 0 };
    for (const c of base) {
      n[c.keep]++;
      if (waiting.has(c.key)) n.pending++;
    }
    return n;
  }, [base, waiting]);
  // A figure that counts nothing (any more) filters nothing.
  const picked = stateFilter && counts[stateFilter] > 0 ? stateFilter : null;
  const cards = useMemo(() => base.filter((c) => !picked || (picked === "pending" ? waiting.has(c.key) : c.keep === picked)), [base, picked, waiting]);
  const sourceChips = showChips && all.groups.length > 1;
  // The games that differ from the cloud: a line once every game was checked; waved off, a
  // button in the header that stays while they differ.
  const differBanner = !!statusesReady && differing.length > 0 && dismissed !== differKey;
  const takeButton = !!statusesReady && differing.length > 0 && !differBanner;
  const sections = useMemo(() => {
    const shown = new Set(cards.map((c) => c.key));
    return all.groups.map((e) => ({ group: e.group, games: e.games.filter((c) => shown.has(c.key)) })).filter((e) => e.games.length);
  }, [cards, all]);

  const runGroup = async (entry: Grouped<Card>, mode: "sync" | "backup") => {
    const s = msg().source;
    const { group } = entry;
    const list = localGames(entry.games);
    if (overview.cloud.kind === "none") {
      ui.toast(msg().library.noCloud, "warn");
      return;
    }
    // Backups need saves: leave out games whose last check found none.
    const todo = list.filter((g) => !g.running && !(mode === "backup" && checks[g.key]?.localFiles === 0));
    if (!todo.length) {
      ui.toast(s.nothing, "info");
      return;
    }
    let comment = "";
    if (mode === "backup") {
      const c = await ui.prompt({
        title: s.backupPrompt(group.label, todo.length),
        text: s.backupText,
        placeholder: msg().game.backupPlaceholder,
        confirm: s.backupAll,
      });
      if (c === null) return;
      comment = c.trim();
    }
    if (mode === "sync") {
      setBusy({ id: group.id, mode, progress: "" });
      try {
        await syncThen(group.label, todo, (progress) => setBusy({ id: group.id, mode, progress }));
      } finally {
        setBusy(null);
      }
      return;
    }
    const r = { done: 0, conflicts: 0, failed: [] as string[], skipped: list.length - todo.length };
    try {
      for (const [i, g] of todo.entries()) {
        setBusy({ id: group.id, mode, progress: s.progress(i + 1, todo.length) });
        try {
          const o = await api.backup(g.key, comment);
          if (o.kind === "conflict") r.conflicts++;
          else if (o.kind === "offline" || o.kind === "noCloud") r.failed.push(g.name);
          else r.done++;
        } catch {
          r.failed.push(g.name);
        }
      }
    } finally {
      setBusy(null);
    }
    ui.toast(s.summary(group.label, r), r.failed.length ? "bad" : r.conflicts ? "warn" : "ok");
    await onChanged(todo.map((g) => g.key));
  };

  /**
   * 「全部同步」: upload what changed in `games`, writing nothing into their
   * saves, then list the ones that need a choice (newer saves in the cloud
   * that don't come by themselves, conflicts). Only those games' own lines:
   * never another platform's or version's.
   */
  const syncThen = async (label: string, games: GameView[], progress: (text: string) => void) => {
    const r = await uploadAll(games, progress);
    if (onChecks) await onChecks(r.reports);
    else await onChanged(games.map((g) => g.key));
    const choose = games.filter((g) => needsChoice(g, r.reports[g.key]));
    if (choose.length > 0) setSettling(choose);
    ui.toast(msg().source.summary(label, r), r.failed.length ? "bad" : choose.length ? "warn" : "ok");
  };

  const syncEverything = async () => {
    if (overview.cloud.kind === "none") {
      ui.toast(msg().library.noCloud, "warn");
      return;
    }
    setSyncingAll("");
    try {
      await syncThen(msg().policy.everything, kept, setSyncingAll);
    } finally {
      setSyncingAll(null);
    }
  };

  /** What a card's quick button does, if anything: from the version whose state the card shows. */
  const quickOf = (c: Card, s: CardState): Quick | null => {
    if (!s.actionable) {
      const fix = c.members.find(fixable);
      return fix ? { kind: "open", member: fix } : null;
    }
    if (!s.member.game) return null;
    if (s.rank <= 3) return { kind: "open", member: s.member };
    return { kind: s.rank === 4 ? "take" : "upload", member: s.member };
  };

  const runQuick = async (q: Quick) => {
    const g = q.member.game!;
    if (q.kind === "open") return onOpen(g.key);
    // The same dialog as 「查看待取回」, for this one game: it says what taking them means first.
    if (q.kind === "take") return setSettling([g]);
    setUploading(g.key);
    try {
      const { outcome, check } = await api.uploadGame(g.key);
      ui.toast(outcomeText(outcome, g.name), outcome.kind === "conflict" ? "warn" : outcome.kind === "offline" || outcome.kind === "queued" ? "info" : "ok");
      if (onChecks) await onChecks({ [g.key]: check });
      else await onChanged([g.key]);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    } finally {
      setUploading(null);
    }
  };

  /** The card's quick button: 处理 / 取回 / 上传, beside the state it acts on. */
  const quickButton = (c: Card) => {
    const q = quickOf(c, states.get(c.key)!);
    if (!q) return null;
    const label = q.kind === "open" ? t.policy.review : q.kind === "take" ? t.policy.take : t.syncRule.upload;
    const title = q.kind === "open" ? t.library.settleTitle : q.kind === "take" ? t.policy.takeTitle : t.syncRule.uploadTitle;
    const running = uploading === q.member.key;
    const off = !!q.member.game?.running || (q.kind === "upload" && uploading !== null);
    return (
      <button
        className={`quick quick-${q.kind}`}
        disabled={off}
        title={c.members.length > 1 ? `${variantLabel(q.member)}\n${title}` : title}
        onClick={(e) => {
          e.stopPropagation();
          void runQuick(q);
        }}
      >
        {running ? <Spinner /> : <Icon name={q.kind === "open" ? "chevron" : q.kind === "take" ? "download" : "upload"} size={13} />}
        {label}
      </button>
    );
  };

  /** A click on the card around its buttons opens it too. */
  const openFrom = (c: Card) => (e: MouseEvent) => {
    if (!(e.target as HTMLElement).closest("button")) onOpen(c.key);
  };

  const hint = (c: Card) => (c.keep === "none" ? t.library.idleHint : c.playable ? undefined : c.main.cloud ? t.savelib.cloudOnlyHint : t.library.missingHint);

  /**
   * Where the card stands: a dot in its colour and, beside it, the state in
   * words when it waits for the user or isn't synced; else when it was last
   * synced. In full on hover.
   */
  const stateLine = (c: Card) => {
    const s = states.get(c.key)!;
    if (checking[c.key]) return <Spinner />;
    const g = s.member.game;
    const words = s.actionable || s.rank >= 85 || s.rank === 10;
    const when = !words && g?.lastSyncAt ? g.lastSyncAt : null;
    const device = when && g?.lastSyncedDevice ? `\n${g.lastSyncedDevice}` : "";
    return (
      <span className={`status-dot status-${s.tone}`} title={`${s.title}${device}`}>
        {s.rank === 90 ? <Icon name="cloud" size={13} /> : <i />}
        {words ? <span className="status-text">{s.label}</span> : when && <span className="status-when">{relTime(when)}</span>}
      </span>
    );
  };

  const renderCards = (list: Card[]) => (
    <div className="grid" style={{ gridTemplateColumns: `repeat(auto-fill, minmax(${CARD_MIN[size]}px, 1fr))` }}>
      {list.map((c, i) => {
        const cls = `card${c.keep === "none" ? " idle" : c.playable ? "" : " missing"}`;
        return (
          <div key={c.key} className={cls} style={{ "--i": Math.min(i, 16) } as CSSProperties}>
            <button className="card-open" onClick={() => onOpen(c.key)} title={hint(c)}>
              <div className="cover">
                <Cover name={c.name} cover={artOf(c.main).cover} />
              </div>
              <div className="card-name">{c.name}</div>
            </button>
            <div className="card-sub" onClick={openFrom(c)}>
              {stateLine(c)}
              {c.members.some(fixable) && (
                <span className="card-attention" title={t.library.needsAttention}>
                  <Icon name="warn" size={14} />
                </span>
              )}
              <span className="grow" />
              {quickButton(c) ?? (
                <span className="card-time" title={c.secs > 0 ? playtimeTip(viewOf(c.main).playtime) : undefined}>
                  {c.secs > 0 && duration(c.secs)}
                </span>
              )}
            </div>
            <div className="card-foot" onClick={openFrom(c)}>
              <Marks card={c} />
            </div>
          </div>
        );
      })}
    </div>
  );

  /** A section's title: the Steam games set to 「不备份」, the games not on this PC. */
  const sectionHead = (section: number, n: number, row: boolean) => {
    const title = section === 1 ? t.library.idle : t.library.missingTitle;
    const tip = section === 1 ? t.library.idleHint : t.library.missingHint;
    return row ? (
      <div className="tr th tr-divider" title={tip}>
        {title}
        <span className="chip-count">{n}</span>
      </div>
    ) : (
      <div className="lib-divider">
        {title}
        <span className="chip-count">{n}</span>
        <Hint text={tip} />
      </div>
    );
  };

  /** The grid, cut into its sections under their titles when `divide`. */
  const renderGrid = (list: Card[], divide: boolean) => {
    if (!divide) return renderCards(list);
    const runs: Array<{ section: number; cards: Card[] }> = [];
    for (const c of list) {
      const s = sectionOf(c);
      const last = runs[runs.length - 1];
      if (last?.section === s) last.cards.push(c);
      else runs.push({ section: s, cards: [c] });
    }
    return runs.map((r) => (
      <Fragment key={r.section}>
        {r.section > 0 && sectionHead(r.section, r.cards.length, false)}
        {renderCards(r.cards)}
      </Fragment>
    ));
  };

  /** What a game runs on, in the list (the emulator's platform, the recomp, "Ludusavi 数据库"…). */
  const detailOf = (c: Card) => {
    const g = c.main.game;
    return g
      ? (g.platform ?? g.adapterName ?? (g.ludusaviTitle ? t.library.ludusavi : t.library.custom))
      : (c.main.cloud?.platform ?? c.main.cloud?.adapterName ?? t.savelib.cloudOnly);
  };

  /** The same state in the list: a Pill (the most urgent of its versions), "only in the cloud", or 「不备份」. */
  const status = (c: Card) => {
    const s = states.get(c.key)!;
    if (checking[c.key]) return <Spinner />;
    return c.members.some((m) => m.game) ? (
      <Pill tone={s.tone} title={s.title}>
        {s.label}
      </Pill>
    ) : (
      <Badge tone="muted">{t.savelib.cloudOnly}</Badge>
    );
  };

  const renderTable = (list: Card[], divide: boolean) => (
    <div className="table">
      <div className="tr th">
        <span>{t.library.col.game}</span>
        <span>{t.library.col.status}</span>
        <span className="col-local">{t.library.col.local}</span>
        <span>{t.library.col.lastSync}</span>
        <span className="col-time">{t.library.col.playtime}</span>
        <span>{t.syncRule.title}</span>
        <span />
      </div>
      {list.map((c, i) => {
        const g = c.main.game;
        const chk = checks[c.key];
        const sec = sectionOf(c);
        const first = divide && sec > 0 && (i === 0 || sectionOf(list[i - 1]) !== sec);
        const n = first ? list.slice(i).filter((x) => sectionOf(x) === sec).length : 0;
        const icon = artOf(c.main).icon;
        const idle = c.keep === "none";
        return (
          <Fragment key={c.key}>
            {first && sectionHead(sec, n, true)}
            <div
              className={`tr${idle ? " idle" : c.playable ? "" : " missing"}`}
              role="button"
              tabIndex={0}
              onClick={openFrom(c)}
              onKeyDown={(e) => (e.key === "Enter" || e.key === " ") && e.target === e.currentTarget && (e.preventDefault(), onOpen(c.key))}
              title={hint(c)}
              style={{ "--i": Math.min(i, 16) } as CSSProperties}
            >
              <span className="cell-game">
                {icon ? <img className="cell-icon" src={icon} alt="" /> : <span className="cell-icon icon-fallback">{c.name.slice(0, 1)}</span>}
                <span className="cell-text">
                  <b title={c.name}>{c.name}</b>
                  {/* One line: the group, what the game runs on, its versions; each its own piece, cut off with the whole on hover. */}
                  <span className="cell-sub">
                    <SourceTag group={all.of.get(c.key)!} source={c.source} />
                    {c.members.length > 1 && <Marks card={c} />}
                    <span className="cell-detail" title={detailOf(c)}>
                      {detailOf(c)}
                    </span>
                  </span>
                </span>
              </span>
              <span>{status(c)}</span>
              <span className="muted col-local">
                {chk ? (
                  <Stat icon="file" title={t.kit.localSaves(chk.localFiles, bytes(chk.localSize))}>
                    {bytes(chk.localSize)}
                  </Stat>
                ) : (
                  "—"
                )}
              </span>
              {/* 「不备份」: nothing is synced, so no sync facts. */}
              <span className="cell-facts">
                {g && !idle ? <When at={g.lastSyncAt} /> : <span className="muted">—</span>}
                {!idle && g?.lastSyncedDevice && <DeviceChip name={g.lastSyncedDevice} here={g.lastSyncedDevice === overview.deviceName} />}
              </span>
              <span className="muted col-time" title={c.secs > 0 ? playtimeTip(viewOf(c.main).playtime) : undefined}>
                {c.secs > 0 ? duration(c.secs) : "—"}
              </span>
              <span>{!g ? <span className="muted">—</span> : !idle && needsAttention(g) ? <Badge tone="warn">{t.library.needsAttention}</Badge> : <RuleTag game={g} paused={overview.paused} />}</span>
              <span className="cell-quick">{quickButton(c)}</span>
            </div>
          </Fragment>
        );
      })}
    </div>
  );

  /** `divide`: put the 「不备份」 and grey games under their titles. */
  const renderList = (list: Card[], divide = false) => (view === "grid" ? renderGrid(list, divide) : renderTable(list, divide));

  const clearFilters = () => {
    setQuery("");
    setStateSaved(null);
    setFilterSaved(null);
  };

  /** The overview's figures, which are also filters: click one to see only those games, again to see all. */
  const tile = (id: StateFilter, tone: Tone, icon: string, index: number, title: string) => (
    <Tile
      key={id}
      tone={tone}
      icon={icon}
      count={counts[id]}
      label={t.library.tiles[id]}
      title={title}
      on={picked === id}
      index={index}
      onClick={counts[id] > 0 ? () => setStateSaved(picked === id ? null : id) : undefined}
    />
  );
  const tiles = [
    counts.pending > 0
      ? tile("pending", "warn", "warn", 0, t.hub.pendingTitle)
      : <Tile key="pending" tone="ok" icon="check" count={0} label={t.library.tiles.pending} title={t.library.allGood} index={0} />,
    // Only the ways games are kept here: a figure of nothing is left out (「待处理」 says "all good" instead).
    ...(counts.sync > 0 ? [tile("sync", "ok", "sync", 1, t.library.tileTitles.sync)] : []),
    ...(counts.backup > 0 ? [tile("backup", "info", "shield", 2, t.library.tileTitles.backup)] : []),
    ...(counts.none > 0 ? [tile("none", "muted", "cloud-off", 3, t.library.idleHint)] : []),
    ...(counts.cloud > 0 ? [tile("cloud", "muted", "cloud", 4, t.savelib.cloudOnlyHint)] : []),
  ];

  return (
    <div className="page library">
      <header className="page-head">
        <div>
          <h1>{t.library.title}</h1>
          <p className="muted">{t.library.subtitle(allCards.length)}</p>
        </div>
        <div className="head-actions">
          <div className="search">
            <Icon name="search" size={16} />
            <input placeholder={t.library.search} value={query} onChange={(e) => setQuery(e.target.value)} />
          </div>
          <div className="seg">
            <button className={view === "grid" ? "on" : ""} onClick={() => setViewSaved("grid")} title={t.library.grid}>
              <Icon name="grid" />
            </button>
            <button className={view === "list" ? "on" : ""} onClick={() => setViewSaved("list")} title={t.library.list}>
              <Icon name="list" />
            </button>
          </div>
          <ViewMenu
            grouped={grouped}
            setGrouped={setGroupedSaved}
            showChips={showChips}
            setShowChips={setChipsSaved}
            showMissing={showMissing}
            setShowMissing={setMissingSaved}
            sort={sort}
            setSort={setSortSaved}
            size={size}
            setSize={setSizeSaved}
          />
          <RefreshButton onRefresh={onRefresh} title={t.library.refreshTitle} />
          {takeButton && (
            <Button icon="download" onClick={() => setSettling(differing)} title={t.hub.takeReviewTitle}>
              {t.hub.takeReview}
              <span className="btn-count">{differing.length}</span>
            </Button>
          )}
          {kept.length > 0 && (
            <Button icon="upload" onClick={syncEverything} disabled={!!busy || syncingAll !== null} title={t.policy.syncAllTitle}>
              {syncingAll !== null ? `${t.policy.syncAll} ${syncingAll}` : t.policy.syncAll}
            </Button>
          )}
          <Button kind="primary" icon="plus" onClick={onAdd}>
            {t.library.add}
          </Button>
        </div>
      </header>

      {overview.cloud.kind === "none" && (
        <div className="banner banner-info">
          <Icon name="cloud" />
          <span>{t.library.noCloud}</span>
          <Button small kind="primary" onClick={onSettings}>
            {t.library.connect}
          </Button>
        </div>
      )}
      {overview.paused && (
        <div className="banner banner-info">
          <Icon name="clock" />
          <span>{t.library.paused}</span>
          <Hint text={t.library.pausedHint} />
          <Button small kind="primary" onClick={() => api.setSyncPaused(false).then(() => onChanged([]))}>
            {t.library.resume}
          </Button>
        </div>
      )}
      {overview.cloud.error && overview.cloud.kind !== "none" && (
        <div className="banner banner-warn">
          <Icon name="warn" />
          <span>{overview.cloud.error}</span>
          <Button small onClick={onSettings}>
            {t.library.openSettings}
          </Button>
        </div>
      )}

      <HandheldLine />
      {differBanner && (
        <DifferBanner
          games={differing}
          onReview={() => setSettling(differing)}
          onDismiss={() => {
            setDismissed(differKey);
            store(session, "ln.differ", differKey);
          }}
        />
      )}
      {settling && <DifferDialog games={settling} checks={checks} onClose={() => setSettling(null)} onChanged={onChanged} />}

      {allCards.length > 0 && (
        <div className="lib-overview" role="group" aria-label={t.library.overview}>
          {tiles}
          <UsageTile cloud={overview.cloud} index={tiles.length} onSettings={onSettings} />
        </div>
      )}

      {sourceChips && (
        <div className="chips source-chips">
          <button className={`chip${active ? "" : " on"}`} onClick={() => setFilterSaved(null)}>
            {t.source.all}
            <span className="chip-count">{sorted.length}</span>
          </button>
          {all.groups.map(({ group, games: list }) => (
            <button
              key={group.id}
              className={`chip${active === group.id ? " on" : ""}`}
              onClick={() => setFilterSaved(active === group.id ? null : group.id)}
              title={group.detail ?? undefined}
            >
              <Logo src={group.logo} size={15} />
              {group.label}
              <span className="chip-count">{list.length}</span>
            </button>
          ))}
        </div>
      )}

      {allCards.length === 0 ? (
        <Empty icon="library" title={t.library.emptyTitle}>
          <p className="muted">{t.library.emptyText}</p>
          <Button kind="primary" icon="plus" onClick={onAdd}>
            {t.library.add}
          </Button>
        </Empty>
      ) : sorted.length === 0 ? (
        <Empty icon="library" title={t.library.allMissingTitle}>
          <p className="muted">{t.library.allMissingText}</p>
          <Button onClick={() => setMissingSaved(true)}>{t.source.showMissing}</Button>
        </Empty>
      ) : cards.length === 0 ? (
        <Empty icon="search" title={t.library.noMatch}>
          <Button onClick={clearFilters}>{t.library.showAll}</Button>
        </Empty>
      ) : grouped || active ? (
        sections.map((entry) => (
          <section key={entry.group.id} className="lib-group">
            <GroupHead entry={entry} busy={busy} onRun={runGroup} />
            {renderList(entry.games)}
          </section>
        ))
      ) : (
        renderList(cards, true)
      )}
      {archivedCount > 0 && (
        <button className="link lib-archived" onClick={onCollection}>
          <Icon name="star" size={14} /> {t.collection.inLibrary(archivedCount)}
        </button>
      )}
    </div>
  );
}
