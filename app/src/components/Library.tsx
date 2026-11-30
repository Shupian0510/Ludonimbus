import { Fragment, useEffect, useMemo, useRef, useState } from "react";
import { busyKeys, useActivities } from "../activity";
import { api, errorText, type GameSource, type GameView, type HandheldInfo, type Overview, type Shelf, type StatusReport } from "../api";
import { bytes, duration, playtimeTip, relTime, statusInfo } from "../format";
import { currentLang, msg, useT } from "../i18n";
import { sceneIs } from "../scene";
import { groupBySource, type Grouped, type SourceGroup, tagText } from "../source";
import { notBackedUp, syncRuleOf, syncRuleText } from "../syncRule";
import { type Member, membersOf, variantLabel } from "./SaveLibrary";
import { cardAction, useSaveActions, waitsToUpload } from "./saveActions";
import { DifferBanner, DifferDialog, differenceKey, needsChoice, uploadAll } from "./SyncPolicy";
import { DeviceChip, Pill, posterTone, Stat, When } from "./kit";
import { Badge, BulkBar, Button, ContextMenu, Empty, Hint, Icon, Menu, type MenuAt, menuAt, type MenuItem, Skeleton, Tick, Toggle, useUi } from "./ui";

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
 * The status on a card: a dot in the status's colour, named on hover. In
 * words when something waits for the user, or when nothing of the game is
 * kept (「不备份」).
 */
function StatusDot({ state }: { state: CardState }) {
  return (
    <span className={`status-dot status-${state.tone}`} title={state.title}>
      <i />
      {(state.actionable || state.said) && <span className="status-text">{state.label}</span>}
    </span>
  );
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
  /** Said in words on the card though nothing waits: a Steam game set to 「不备份」. */
  said?: boolean;
  /** Lower is more urgent. */
  rank: number;
  /** The hover text: which version, when the card has several. */
  title: string;
}

function memberState(m: Member, check: StatusReport | undefined, checking: boolean | undefined): Omit<CardState, "title"> {
  const t = msg();
  const s = t.format.status;
  const g = m.game;
  if (!g) return { label: t.savelib.cloudOnly, tone: "muted", actionable: false, rank: 90 };
  // 「不备份」: nothing to settle, nothing synced; below every version Ludonimbus does keep.
  if (notBackedUp(g) && !g.running) return { label: t.library.idle, tone: "muted", actionable: false, said: true, rank: 85 };
  const st = check?.status;
  if (!g.running) {
    if (st === "conflict" || g.conflict) return { label: s.conflict, tone: "warn", actionable: true, rank: 1 };
    if (st === "savesMissing") return { label: s.savesMissing, tone: "warn", actionable: true, rank: 2 };
    if (st === "error") return { label: s.error, tone: "bad", actionable: true, rank: 3 };
    // Another device has newer saves that don't come by themselves: 「同步」, said with whose they are.
    if (st === "cloudNewer" && !g.autoPull) return { label: check?.head ? t.hub.updatedOn(check.head.deviceName) : s.cloudNewer, tone: "info", actionable: true, rank: 4 };
    if (st === "canRestore" && !g.autoPull) return { label: s.canRestore, tone: "info", actionable: true, rank: 4 };
  }
  if (g.running) return { label: t.library.running, tone: "info", actionable: false, rank: 10 };
  if (st === "cloudNewer" || st === "canRestore") return { label: `${s[st]} · ${t.hub.autoPulled}`, tone: "info", actionable: false, rank: 11 };
  // Saves here the cloud doesn't have yet go up by themselves: said, never asked.
  if (waitsToUpload(g, check)) return { label: st === "notUploaded" ? s.notUploaded : s.localChanged, tone: "info", actionable: false, rank: 12 };
  if (!check) return { label: checking ? t.library.checking : t.library.notChecked, tone: "muted", actionable: false, rank: 40 };
  const info = statusInfo(check.status);
  return { ...info, actionable: false, rank: info.tone === "ok" ? 20 : 30 };
}

export function cardState(c: Card, checks: Record<string, StatusReport>, checking: Record<string, boolean>): CardState {
  let best: { m: Member; s: Omit<CardState, "title"> } | null = null;
  // The current version first: it wins a tie.
  for (const m of [c.main, ...c.members.filter((x) => x !== c.main)]) {
    const s = memberState(m, checks[m.key], checking[m.key]);
    if (!best || s.rank < best.s.rank) best = { m, s };
  }
  const { m, s } = best!;
  const title = c.members.length > 1 ? msg().hub.version(variantLabel(m), s.label) : s.label;
  return { ...s, title };
}

/** A version whose Steam shortcut or program needs fixing (not one set to 「不备份」: nothing of it runs through Ludonimbus). */
const fixable = (g: GameView) => !notBackedUp(g) && needsAttention(g);

/** The card waits for a decision: something to settle or sync, a shortcut or program to fix. Uploads never wait: they go by themselves. */
const waitsForUser = (c: Card, state: CardState) => state.actionable || c.members.some((m) => !!m.game && fixable(m.game));

/** The version's view, on this PC or only in the cloud. */
const viewOf = (m: Member) => (m.game ?? m.cloud)!;

/** When a version was last played, as a number to sort by (0: never). */
const playedAt = (m: Member) => {
  const at = viewOf(m).lastPlayed?.at;
  return at ? Date.parse(at) : 0;
};

/** One mark per version of the game: what it runs on, whether its saves are on this PC, and whether it is the one played last. */
interface Mark {
  label: string;
  logo: string | null;
  here: boolean;
  current: boolean;
  played: string | null;
}

/**
 * The versions of a game as equal marks: the current one (played last)
 * first, then the ones with saves on this PC, each by when it was played.
 */
function marksOf(c: Card): Mark[] {
  const out: Mark[] = [];
  const others = c.members.filter((m) => m !== c.main).sort((a, b) => Number(!!b.game) - Number(!!a.game) || playedAt(b) - playedAt(a));
  for (const m of [c.main, ...others]) {
    const label = variantLabel(m);
    const played = viewOf(m).lastPlayed?.at ?? null;
    const seen = out.find((x) => x.label === label);
    if (seen) {
      seen.here ||= !!m.game;
      seen.logo ??= m.source.logo;
      if (played && (!seen.played || played > seen.played)) seen.played = played;
    } else {
      out.push({ label, logo: m.source.logo, here: !!m.game, current: m === c.main, played });
    }
  }
  // A game with one version and no program logo of its own has nothing to tell apart.
  return out.length > 1 || out.some((m) => m.logo) ? out : [];
}

function Marks({ card, compact }: { card: Card; compact?: boolean }) {
  const t = useT();
  const members = card.members;
  const marks = useMemo(() => marksOf(card), [card]);
  const [failed, setFailed] = useState<string[]>([]);
  if (marks.length === 0) return null;
  // Only among several is one "the current one": lit, and said on hover with when each was last played.
  const many = marks.length > 1;
  const tipOf = (m: Mark) =>
    [`${m.label} · ${m.here ? t.savelib.here : t.savelib.notHere}`, many && m.current ? t.savelib.current : "", m.played ? t.savelib.played(relTime(m.played)) : ""].filter(Boolean).join("\n");
  const hasLogos = marks.some((m) => m.logo && !failed.includes(m.label));
  // When an actionable status label shares this row and marks are text-only,
  // collapse into a clean version count instead of truncating 3 words into "PC St G".
  if (compact && !hasLogos) {
    if (members.length <= 1) return null;
    const tip = `${t.savelib.versions(members.length)}\n${marks.map((m) => `${m.label} · ${m.here ? t.savelib.here : t.savelib.notHere}`).join("\n")}`;
    return (
      <span className="card-marks">
        <span className="mark mark-count" title={tip}>
          ×{members.length}
        </span>
      </span>
    );
  }
  return (
    <span className="card-marks">
      {marks.map((m) => (
        <span key={m.label} className={`mark${many && m.current ? " current" : ""}${m.here ? "" : " off"}`} title={tipOf(m)}>
          {m.logo && !failed.includes(m.label) ? (
            <img className="src-logo" src={m.logo} alt="" width={14} height={14} onError={() => setFailed((f) => [...f, m.label])} />
          ) : (
            m.label
          )}
        </span>
      ))}
    </span>
  );
}

export function needsAttention(g: GameView): boolean {
  return ["changed", "runnerMoved", "shortcutMissing"].includes(g.health.state) || (!g.exeExists && !!g.exe);
}

/**
 * One card in the save library: a game's saves, of all its versions, on this
 * PC and only in the cloud (docs/plan-phase5.md §5). The versions are peers;
 * the card shows the current one: the one played last (`current`, from
 * lastplayed.rs in the backend), else one this PC can start, else one on
 * this PC, else one in the cloud.
 */
export interface Card {
  key: string;
  name: string;
  source: GameSource;
  main: Member;
  members: Member[];
  /**
   * Saves of some version are on this PC (Ludonimbus manages them here):
   * shown in colour. Grey: only in the cloud. Whether the game's program is
   * installed doesn't decide the colour.
   */
  here: boolean;
  secs: number;
  /** Every version of it on this PC is a Steam game set to 「不备份」: Ludonimbus keeps nothing of it now. */
  idle: boolean;
  /** When any of its versions was last played (0: never). */
  played: number;
  /** When a version on this PC last synced (0: never). */
  synced: number;
  /** On the user's shelves (any of its versions' cards in the cloud): 「收藏」, 「置顶」. */
  favorite: boolean;
  pinned: boolean;
}

/** One of the game's versions is on the shelf `tag` (its card in the cloud, ludonimbus_core::shelf). */
const onShelf = (members: Member[], tag: Shelf) => members.some((m) => viewOf(m).shelves?.includes(tag));

/** The library's sections: saves Ludonimbus keeps on this PC; Steam games set to 「不备份」; saves only in the cloud. */
const sectionOf = (c: Card) => (!c.here ? 2 : c.idle ? 1 : 0);

export function cardsOf(overview: Overview): Card[] {
  const byFamily = new Map<string, Member[]>();
  for (const m of membersOf(overview)) {
    const list = byFamily.get(m.family);
    if (list) list.push(m);
    else byFamily.set(m.family, [m]);
  }
  const rank = (m: Member) => (m.playable ? 0 : m.game ? 1 : 2);
  return [...byFamily.values()].map((members) => {
    // The backend marks the current version (the one played last).
    const main = members.find((m) => viewOf(m).current) ?? [...members].sort((a, b) => rank(a) - rank(b))[0];
    // Every version carries the whole game's total (each hour counted once): not added up again.
    const secs = Math.max(0, ...members.map((m) => (m.game ?? m.cloud)?.playtime.totalSecs ?? 0));
    const local = members.flatMap((m) => (m.game ? [m.game] : []));
    const idle = local.length > 0 && local.every(notBackedUp);
    const synced = Math.max(0, ...local.map((g) => (g.lastSyncAt ? Date.parse(g.lastSyncAt) : 0)));
    return {
      key: main.key,
      name: main.name,
      source: main.source,
      main,
      members,
      here: local.length > 0,
      secs,
      idle,
      played: Math.max(0, ...members.map(playedAt)),
      synced,
      favorite: onShelf(members, "favorite"),
      pinned: onShelf(members, "pinned"),
    };
  });
}

const artOf = (m: Member) => viewOf(m).art;

export function Cover({ name, cover }: { name: string; cover: string | null }) {
  const [failed, setFailed] = useState(false);
  if (cover && !failed) {
    return <img src={cover} alt="" loading="lazy" decoding="async" onError={() => setFailed(true)} />;
  }
  const initial = name.trim().slice(0, 1).toUpperCase();
  return (
    <div className={`cover-fallback tone-${posterTone(name)}`}>
      <span className="cover-monogram" aria-hidden>
        {initial}
      </span>
      <span className="cover-title">{name}</span>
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
export function SourceTag({ group, source }: { group: SourceGroup; source: GameSource }) {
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

/** Display options: group by source, show the source filter, show saves that are only in the cloud, cover size. */
function ViewMenu({
  grouped,
  setGrouped,
  showChips,
  setShowChips,
  showMissing,
  setShowMissing,
  size,
  setSize,
}: {
  grouped: boolean;
  setGrouped: (v: boolean) => void;
  showChips: boolean;
  setShowChips: (v: boolean) => void;
  showMissing: boolean;
  setShowMissing: (v: boolean) => void;
  size: CardSize;
  setSize: (v: CardSize) => void;
}) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const away = (e: MouseEvent) => {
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
        <button className={open || grouped || !showMissing ? "on" : ""} onClick={() => setOpen(!open)} title={t.source.view} aria-expanded={open}>
          <Icon name="sliders" />
        </button>
      </div>
      {open && (
        <div className="popover" role="menu">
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

/** How a game syncs by itself, in a word or two; in full on hover (docs/plan-positioning.md §2). */
export function RuleTag({ game, paused }: { game: GameView; paused: Overview["paused"] }) {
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

/** The save library while the overview loads: its head and covers, in their shapes. */
export function LibrarySkeleton() {
  const t = useT();
  return (
    <div className="page">
      <header className="page-head">
        <div>
          <h1>{t.library.title}</h1>
          <div className="page-sub-row">
            <span className="muted">{t.common.loading}</span>
          </div>
        </div>
      </header>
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
  statusesReady,
  onChecks,
}: {
  overview: Overview;
  checks: Record<string, StatusReport>;
  checking: Record<string, boolean>;
  onOpen: (key: string) => void;
  /** 「添加游戏」 (the empty library's one button): games are added on the 「游戏」 page. */
  onAdd: () => void;
  /** Read the cloud's list of saves again (other devices' games, links made elsewhere). */
  onRefresh: () => Promise<void>;
  /** After a group action: reload and check these games again. */
  onChanged: (keys: string[]) => Promise<void>;
  onSettings: () => void;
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
  const [size, setSize] = useState<CardSize>(() => (["s", "m", "l"].includes(stored(local, "ln.cardSize") ?? "") ? (stored(local, "ln.cardSize") as CardSize) : "m"));
  type SortBy = "name" | "playtime" | "recent" | "synced" | "status";
  const [sortBy, setSortBy] = useState<SortBy>(() => {
    const v = stored(local, "ln.sort");
    return v === "playtime" || v === "recent" || v === "synced" || v === "status" ? v : "name";
  });
  const setSortSaved = (v: SortBy) => {
    setSortBy(v);
    store(local, "ln.sort", v);
  };
  const setSizeSaved = (v: CardSize) => {
    setSize(v);
    store(local, "ln.cardSize", v);
  };
  // Kept while moving between the library and a game, not across restarts.
  const [filter, setFilter] = useState<string | null>(() => stored(session, "ln.source"));
  // Only the games that wait for a decision (「待处理」).
  const [pendingOnly, setPendingOnly] = useState(() => stored(session, "ln.pending") === "1" || sceneIs("library-pending"));
  // Only the user's favourites (「收藏」).
  const [favOnly, setFavOnly] = useState(() => stored(session, "ln.fav") === "1");
  // Choosing several cards (「选择」): which, by card key.
  const [selecting, setSelecting] = useState(false);
  const [picked, setPicked] = useState<ReadonlySet<string>>(() => new Set());
  // Shelves just set here, shown until the cloud's cards say the same (a write takes a request or two).
  const [shelved, setShelved] = useState<Record<string, Partial<Record<Shelf, boolean>>>>({});
  const [busy, setBusy] = useState<GroupAction | null>(null);
  // The games that differ from the cloud, listed for the user to settle.
  const [settling, setSettling] = useState<GameView[] | null>(null);
  // 「全部同步」 over the whole library is running.
  const [syncingAll, setSyncingAll] = useState(false);
  // The menu of a right click (or Shift+F10) on a card or row.
  const [menu, setMenu] = useState<{ at: MenuAt; items: MenuItem[] } | null>(null);
  const actions = useSaveActions({ onOpen, onChanged });
  // The games something is being done to right now: a line under their cover.
  const working = busyKeys(useActivities());
  const differing = overview.games.filter((g) => needsChoice(g, checks[g.key]));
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
  const setPendingSaved = (v: boolean) => {
    setPendingOnly(v);
    store(session, "ln.pending", v ? "1" : null);
  };
  const setFavSaved = (v: boolean) => {
    setFavOnly(v);
    store(session, "ln.fav", v ? "1" : null);
  };
  const setMissingSaved = (v: boolean) => {
    setShowMissing(v);
    store(local, "ln.showMissing", v ? "1" : "0");
  };

  const fromCloud = useMemo(() => cardsOf(overview), [overview]);
  // What was set here and the cloud's cards don't say yet.
  const allCards = useMemo(
    () => fromCloud.map((c) => (shelved[c.key] ? { ...c, favorite: shelved[c.key].favorite ?? c.favorite, pinned: shelved[c.key].pinned ?? c.pinned } : c)),
    [fromCloud, shelved],
  );
  // Once the cards say what was set here, they speak for themselves again.
  useEffect(() => {
    setShelved((o) => {
      const left = Object.entries(o).filter(([key, v]) => {
        const c = fromCloud.find((x) => x.key === key);
        return c && ((v.favorite !== undefined && v.favorite !== c.favorite) || (v.pinned !== undefined && v.pinned !== c.pinned));
      });
      return left.length === Object.keys(o).length ? o : Object.fromEntries(left);
    });
  }, [fromCloud]);
  // Where each card stands, over all of its versions.
  const baseCards = useMemo(() => allCards.filter((c) => showMissing || c.here), [allCards, showMissing]);
  const states = useMemo(() => new Map(baseCards.map((c) => [c.key, cardState(c, checks, checking)])), [baseCards, checks, checking]);
  // Saves Ludonimbus keeps on this PC first, then the Steam games set to
  // 「不备份」, then the grey ones (only in the cloud); ordered by the user's
  // sort preference within each.
  const sorted = useMemo(() => {
    const lang = currentLang();
    return [...baseCards].sort((a, b) => {
      if (sortBy === "status") {
        const ra = states.get(a.key)?.rank ?? 99;
        const rb = states.get(b.key)?.rank ?? 99;
        if (ra !== rb) return ra - rb;
      }
      if (sectionOf(a) !== sectionOf(b)) return sectionOf(a) - sectionOf(b);
      // 「置顶」: first in its section, whatever the order.
      if (a.pinned !== b.pinned) return a.pinned ? -1 : 1;
      if (sortBy === "playtime" && b.secs !== a.secs) return b.secs - a.secs;
      if (sortBy === "recent" && b.played !== a.played) return b.played - a.played;
      if (sortBy === "synced" && b.synced !== a.synced) return b.synced - a.synced;
      return a.name.localeCompare(b.name, lang);
    });
  }, [baseCards, sortBy, states]);
  // Groups of the whole library (for the filter), and of the games shown.
  const all = useMemo(() => groupBySource(sorted), [sorted]);
  const waiting = useMemo(() => new Set(sorted.filter((c) => waitsForUser(c, states.get(c.key)!)).map((c) => c.key)), [sorted, states]);
  // A hidden filter bar shows the whole library; so does 「待处理」 once nothing waits.
  const active = showChips && filter && all.groups.some((g) => g.group.id === filter) ? filter : null;
  const pendingOn = pendingOnly && waiting.size > 0;
  const favCount = useMemo(() => sorted.filter((c) => c.favorite).length, [sorted]);
  const favOn = favOnly && favCount > 0;
  const cards = useMemo(() => {
    const q = query.trim().toLowerCase();
    return sorted.filter(
      (c) =>
        c.members.some((m) => m.name.toLowerCase().includes(q)) &&
        (!active || all.of.get(c.key)?.id === active) &&
        (!pendingOn || waiting.has(c.key)) &&
        (!favOn || c.favorite),
    );
  }, [sorted, query, active, all, pendingOn, waiting, favOn]);
  // The chosen cards among those shown.
  const chosen = useMemo(() => cards.filter((c) => picked.has(c.key)), [cards, picked]);
  const sourceChips = showChips && all.groups.length > 1;
  // The games that differ from the cloud: a line once every game was checked; waved off,
  // their count stays on 「全部同步」 while they differ.
  const differBanner = !!statusesReady && differing.length > 0 && dismissed !== differKey;
  const sections = useMemo(() => {
    const shown = new Set(cards.map((c) => c.key));
    return all.groups.map((e) => ({ group: e.group, games: e.games.filter((c) => shown.has(c.key)) })).filter((e) => e.games.length);
  }, [cards, all]);

  const runGroup = (entry: Grouped<Card>, mode: "sync" | "backup") => runCards(entry.group, entry.games, mode);

  /** 「全部同步」 or 「全部备份」 over some cards (a source group, the cards chosen): their versions on this PC that Ludonimbus keeps. */
  const runCards = async (group: { id: string; label: string }, games: Card[], mode: "sync" | "backup") => {
    const s = msg().source;
    const list = localGames(games);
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

  /**
   * 「全部同步」 from the header: the cloud's list is read again (saves other
   * devices added), every game uploads what changed here, and the games
   * another device updated are listed for one confirmation. Nothing is
   * written into a game's saves before that.
   */
  const syncEverything = async () => {
    if (overview.cloud.kind === "none") {
      ui.toast(msg().library.noCloud, "warn");
      return;
    }
    setSyncingAll(true);
    try {
      void onRefresh();
      if (overview.games.length > 0) await syncThen(msg().policy.everything, overview.games, () => undefined);
    } finally {
      setSyncingAll(false);
    }
  };

  /**
   * Put cards on the shelf `tag` (「收藏」, 「置顶」) or take them off: all of
   * their versions, on every device. Shown at once; the Toast takes it back.
   */
  const shelve = async (list: Card[], tag: Shelf, on: boolean) => {
    if (list.length === 0) return;
    const mark = (value: boolean | undefined) =>
      setShelved((o) => {
        const n = { ...o };
        for (const c of list) {
          const v = { ...n[c.key] };
          if (value === undefined) delete v[tag];
          else v[tag] = value;
          n[c.key] = v;
        }
        return n;
      });
    mark(on);
    try {
      await api.setShelf(
        list.flatMap((c) => c.members.map((m) => m.key)),
        tag,
        on,
      );
      const l = msg().library;
      ui.toast(tag === "favorite" ? l.favDone(list.length, on) : l.pinDone(list.length, on), "ok", { label: msg().saves.undo, run: () => shelve(list, tag, !on) });
      await onChanged([]);
      // The cards as read again say what is so (a game the cloud has no card of yet stays off the shelf).
      mark(undefined);
    } catch (e) {
      mark(undefined);
      ui.toast(errorText(e), "bad");
    }
  };

  const pick = (key: string) =>
    setPicked((p) => {
      const n = new Set(p);
      if (n.has(key)) n.delete(key);
      else n.add(key);
      return n;
    });
  const startSelecting = (key?: string) => {
    setSelecting(true);
    if (key) pick(key);
  };
  const stopSelecting = () => {
    setSelecting(false);
    setPicked(new Set());
  };

  /** A click on a card or row: opens it; while choosing (or with Ctrl / ⌘), chooses it. */
  const clickCard = (e: React.MouseEvent<HTMLElement>, c: Card) => {
    if (selecting || e.ctrlKey || e.metaKey) {
      e.preventDefault();
      startSelecting(c.key);
      return;
    }
    onOpen(c.key);
  };

  /** Where a section starts, under a divider: the Steam games set to 「不备份」, the grey saves (only in the cloud). */
  const divider = (section: number, n: number) => (
    <div className="lib-divider" title={section === 1 ? t.library.idleHint : t.library.missingHint}>
      <Icon name={section === 1 ? "cloud-off" : "cloud"} size={14} />
      {section === 1 ? t.library.idle : t.library.missingTitle}
      <span className="chip-count">{n}</span>
    </div>
  );

  const hint = (c: Card) => (!c.here ? t.savelib.cloudOnlyHint : c.idle ? t.library.idleHint : undefined);

  /** Where the card stands, as a dot (in words when it waits for the user). */
  const dot = (c: Card) => <StatusDot state={states.get(c.key)!} />;

  /** The version of the card an action runs on: the one on this PC whose state the card shows. */
  const acting = (c: Card): GameView | undefined => {
    const local = c.members.flatMap((m) => (m.game ? [m.game] : []));
    return local.find((g) => !!cardAction(g, checks[g.key])) ?? c.main.game ?? local[0];
  };

  /** Where the card sits in the library: 收藏, 置顶, and choosing several. */
  const organize = (c: Card): MenuItem[] => [
    { label: c.favorite ? t.library.unfavorite : t.library.favorite, icon: "star", divider: true, onClick: () => shelve([c], "favorite", !c.favorite) },
    { label: c.pinned ? t.library.unpin : t.library.pin, icon: "pin", onClick: () => shelve([c], "pinned", !c.pinned) },
    { label: t.library.select, icon: "select", onClick: () => startSelecting(c.key) },
  ];

  /** The rows of a card's menu: the same on a right click, on Shift+F10 and behind its "⋯". */
  const menuOf = (c: Card): MenuItem[] => {
    const g = acting(c);
    if (!g) return [{ label: t.savelib.addHere, icon: "download", primary: true, onClick: () => onOpen(c.key) }, ...organize(c)];
    return actions.menu(g, checks[g.key], { cross: c.members.length > 1 ? () => onOpen(g.key) : undefined, organize: organize(c) });
  };

  const openMenu = (e: React.MouseEvent<HTMLElement>, c: Card) => {
    e.preventDefault();
    e.stopPropagation();
    setMenu({ at: menuAt(e), items: menuOf(c) });
  };

  /** Enter and Space open a card that isn't a button itself (it holds buttons); while choosing, they choose it. */
  const openOnKey = (e: React.KeyboardEvent<HTMLElement>, key: string) => {
    if (e.target !== e.currentTarget || (e.key !== "Enter" && e.key !== " ")) return;
    e.preventDefault();
    if (selecting) pick(key);
    else onOpen(key);
  };

  /** 「收藏」 and 「置顶」 beside a card's name: small marks, never on the cover. */
  const flags = (c: Card) =>
    (c.favorite || c.pinned) && (
      <span className="card-flags">
        {c.pinned && (
          <span className="flag-pin" title={t.library.pinnedTag}>
            <Icon name="pin" size={12} />
          </span>
        )}
        {c.favorite && (
          <span className="flag-fav" title={t.library.favorited}>
            <Icon name="star" size={12} />
          </span>
        )}
      </span>
    );

  /** The one thing a card can do with one click, as a small button in its bottom row (never on the cover). */
  const quick = (c: Card) => {
    const g = acting(c);
    const one = g && cardAction(g, checks[g.key]);
    if (!g || !one || one.kind === "compare") return null;
    return (
      <span className="card-act" onClick={(e) => e.stopPropagation()}>
        <Button small kind="primary" onClick={() => actions.sync(g, checks[g.key])} title={t.policy.takeTitle}>
          {one.label}
        </Button>
      </span>
    );
  };

  /** "⋯" beside a card's name: there on hover and with the keyboard, the same rows as the right click. */
  const more = (c: Card) => (
    <span className="card-more" onClick={(e) => e.stopPropagation()}>
      <Menu title={t.hub.actions.more} items={menuOf(c)} className="icon-btn icon-btn-sm" />
    </span>
  );

  /** The same in the list: the most urgent state of its versions, or "only in the cloud". */
  const status = (c: Card) => {
    const s = states.get(c.key)!;
    return c.members.some((m) => m.game) ? (
      <Pill tone={s.tone} title={s.title}>
        {s.label}
      </Pill>
    ) : (
      <Badge tone="muted">{t.savelib.cloudOnly}</Badge>
    );
  };

  /** The grid, cut into its sections under their dividers when `divide`. */
  const renderGrid = (list: Card[], divide: boolean) => {
    if (!divide) return renderCards(list);
    const runs: Array<{ section: number; cards: Card[] }> = [];
    for (const c of list) {
      const s = sectionOf(c);
      const last = runs[runs.length - 1];
      if (last?.section === s) last.cards.push(c);
      else runs.push({ section: s, cards: [c] });
    }
    return runs.map((r, i) => (
      <Fragment key={`${r.section}-${i}`}>
        {r.section > 0 && divider(r.section, r.cards.length)}
        {renderCards(r.cards)}
      </Fragment>
    ));
  };

  const renderCards = (list: Card[]) => (
    <div className="grid" style={{ gridTemplateColumns: `repeat(auto-fill, minmax(${CARD_MIN[size]}px, 1fr))` }}>
      {list.map((c) => {
        const g = c.main.game;
        // While choosing, a click chooses: no one-click action, no "⋯".
        const act = selecting ? null : quick(c);
        const active = c.members.some((m) => checking[m.key] || working.has(m.key));
        const on = selecting && picked.has(c.key);
        return (
          // Not a <button>: it holds buttons (its one-click action, "⋯"). Enter and Space open it all the same.
          <div
            key={c.key}
            role="button"
            tabIndex={0}
            className={`card${c.here ? "" : " missing"}${c.idle ? " idle" : ""}${active ? " working" : ""}${selecting ? " selecting" : ""}${on ? " picked" : ""}`}
            onClick={(e) => clickCard(e, c)}
            onKeyDown={(e) => openOnKey(e, c.key)}
            onContextMenu={(e) => openMenu(e, c)}
            title={hint(c)}
            aria-pressed={selecting ? on : undefined}
          >
            <div className="cover">
              <Cover name={c.name} cover={artOf(c.main).cover} />
            </div>
            {/* Under the cover, never on it: colours flow here while this game is checked, uploaded or synced. */}
            <span className="card-flow" aria-hidden />
            <div className="card-meta">
              <div className="card-title">
                {selecting && <Tick on={on} />}
                <div className="card-name">{c.name}</div>
                {flags(c)}
                {!selecting && more(c)}
              </div>
              <div className="card-sub">
                {dot(c)}
                {g && fixable(g) && (
                  <span className="card-attention" title={t.library.needsAttention}>
                    <Icon name="warn" size={14} />
                  </span>
                )}
                {!act && <Marks card={c} compact={states.get(c.key)?.actionable || states.get(c.key)?.said} />}
                {act ?? (
                  <span className="card-time muted" title={c.secs > 0 ? playtimeTip((c.main.game ?? c.main.cloud)!.playtime) : undefined}>
                    {c.secs > 0 && duration(c.secs)}
                  </span>
                )}
              </div>
            </div>
          </div>
        );
      })}
    </div>
  );

  /** What a game runs on, in the list (the emulator's platform, the recomp, "Ludusavi 数据库"…). */
  const detailOf = (c: Card) => {
    const g = c.main.game;
    return g
      ? (g.platform ?? g.adapterName ?? (g.ludusaviTitle ? t.library.ludusavi : t.library.custom))
      : (c.main.cloud?.platform ?? c.main.cloud?.adapterName ?? t.savelib.cloudOnly);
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
      </div>
      {list.map((c, i) => {
        const g = c.main.game;
        const chk = checks[c.key];
        const sec = sectionOf(c);
        const first = divide && sec > 0 && (i === 0 || sectionOf(list[i - 1]) !== sec);
        const icon = artOf(c.main).icon;
        return (
          <Fragment key={c.key}>
            {first && (
              <div className="tr th tr-divider" title={sec === 1 ? t.library.idleHint : t.library.missingHint}>
                {sec === 1 ? t.library.idle : t.library.missingTitle}
                <span className="chip-count">{list.filter((x) => sectionOf(x) === sec).length}</span>
              </div>
            )}
            <button
              className={`tr${c.here ? "" : " missing"}${c.idle ? " idle" : ""}${selecting && picked.has(c.key) ? " picked" : ""}`}
              onClick={(e) => clickCard(e, c)}
              onContextMenu={(e) => openMenu(e, c)}
              title={hint(c)}
              aria-pressed={selecting ? picked.has(c.key) : undefined}
            >
              <span className="cell-game">
                {selecting && <Tick on={picked.has(c.key)} />}
                {icon ? <img className="cell-icon" src={icon} alt="" /> : <span className="cell-icon icon-fallback">{c.name.slice(0, 1)}</span>}
                <span className="cell-text">
                  <span className="cell-title">
                    <b title={c.name}>{c.name}</b>
                    {flags(c)}
                  </span>
                  {/* One line: the group, what the game runs on, how many versions; each its own piece, cut off with the whole on hover. */}
                  <span className="cell-sub">
                    <SourceTag group={all.of.get(c.key)!} source={c.source} />
                    <span className="cell-detail" title={detailOf(c)}>
                      {detailOf(c)}
                    </span>
                    {c.members.length > 1 && <span className="member-tag">{t.savelib.versions(c.members.length)}</span>}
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
              {/* 「不备份」: nothing is synced now, so no sync facts. */}
              <span className="cell-facts">
                {g && !c.idle ? <When at={g.lastSyncAt} /> : "—"}
                {!c.idle && g?.lastSyncedDevice && <DeviceChip name={g.lastSyncedDevice} here={g.lastSyncedDevice === overview.deviceName} />}
              </span>
              <span className="muted col-time" title={c.secs > 0 ? playtimeTip((c.main.game ?? c.main.cloud)!.playtime) : undefined}>
                {c.secs > 0 ? duration(c.secs) : "—"}
              </span>
              <span>{!g ? <span className="muted">—</span> : fixable(g) ? <Badge tone="warn">{t.library.needsAttention}</Badge> : <RuleTag game={g} paused={overview.paused} />}</span>
            </button>
          </Fragment>
        );
      })}
    </div>
  );

  /** `divide`: put a divider before the grey games. */
  const renderList = (list: Card[], divide = false) => (view === "grid" ? renderGrid(list, divide) : renderTable(list, divide));

  return (
    <div className="page">
      <header className="page-head">
        <div>
          <h1>{t.library.title}</h1>
          <div className="page-sub-row">
            <span className="muted">{t.library.subtitle(allCards.length)}</span>
            {statusesReady && overview.cloud.kind !== "none" && !overview.paused && !overview.cloud.error && allCards.length > 0 && waiting.size === 0 && differing.length === 0 && (
              <span className="vault-safe">
                <Icon name="shield" size={13} />
                {t.library.allSafe}
              </span>
            )}
          </div>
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
          {allCards.length > 1 && (
            <div className="seg">
              <button className={selecting ? "on" : ""} onClick={() => (selecting ? stopSelecting() : startSelecting())} title={t.library.selectTitle} aria-pressed={selecting}>
                <Icon name="select" />
              </button>
            </div>
          )}
          <ViewMenu
            grouped={grouped}
            setGrouped={setGroupedSaved}
            showChips={showChips}
            setShowChips={setChipsSaved}
            showMissing={showMissing}
            setShowMissing={setMissingSaved}
            size={size}
            setSize={setSizeSaved}
          />
          {allCards.length > 0 && (
            <Button icon="sync" onClick={syncEverything} disabled={!!busy || syncingAll} title={t.policy.syncAllTitle}>
              {t.policy.syncAll}
              {statusesReady && differing.length > 0 && !differBanner && <span className="btn-count">{differing.length}</span>}
            </Button>
          )}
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
      {settling && (
        <DifferDialog
          games={settling}
          checks={checks}
          onClose={() => setSettling(null)}
          onOpen={(key) => {
            setSettling(null);
            onOpen(key);
          }}
          onChanged={onChanged}
        />
      )}

      {(sourceChips || waiting.size > 0 || favCount > 0 || sorted.length > 1) && (
        <div className="lib-bar">
          <div className="chips source-chips">
            {waiting.size > 0 && (
              <button className={`chip chip-pending${pendingOn ? " on" : ""}`} onClick={() => setPendingSaved(!pendingOn)} title={t.hub.pendingTitle} aria-pressed={pendingOn}>
                <i className="chip-dot" />
                {t.hub.pending}
                <span className="chip-count">{waiting.size}</span>
              </button>
            )}
            {favCount > 0 && (
              <button className={`chip chip-fav${favOn ? " on" : ""}`} onClick={() => setFavSaved(!favOn)} title={t.library.favoritesTitle} aria-pressed={favOn}>
                <Icon name="star" size={13} />
                {t.library.favorites}
                <span className="chip-count">{favCount}</span>
              </button>
            )}
            {(waiting.size > 0 || favCount > 0) && sourceChips && <span className="chip-sep" />}
            {sourceChips && (
              <button className={`chip${!active ? " on" : ""}`} onClick={() => setFilterSaved(null)}>
                {t.source.all}
                <span className="chip-count">{sorted.length}</span>
              </button>
            )}
            {sourceChips &&
              all.groups.map(({ group, games: list }) => (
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
          {sorted.length > 1 && (
            <label className="sort-pill">
              <Icon name="sort" size={14} />
              <span className="sr-only">{t.library.sort.label}</span>
              <select className="sort-select" value={sortBy} onChange={(e) => setSortSaved(e.target.value as SortBy)} aria-label={t.library.sort.label}>
                <option value="name">{t.library.sort.name}</option>
                <option value="playtime">{t.library.sort.playtime}</option>
                <option value="recent">{t.library.sort.recent}</option>
                <option value="synced">{t.library.sort.synced}</option>
                <option value="status">{t.library.sort.status}</option>
              </select>
            </label>
          )}
        </div>
      )}

      {allCards.length === 0 ? (
        <Empty icon="library" title={t.library.emptyTitle}>
          <p className="muted">{t.library.emptyText}</p>
          <Button kind="primary" icon="plus" onClick={onAdd}>
            {t.games.add}
          </Button>
        </Empty>
      ) : sorted.length === 0 ? (
        <Empty icon="library" title={t.library.allMissingTitle}>
          <p className="muted">{t.library.allMissingText}</p>
          <Button onClick={() => setMissingSaved(true)}>{t.source.showMissing}</Button>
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
      {selecting && (
        <BulkBar
          count={chosen.length}
          total={cards.length}
          onAll={() => setPicked(new Set(cards.map((c) => c.key)))}
          onNone={() => setPicked(new Set())}
          onClose={stopSelecting}
          busy={!!busy || syncingAll}
        >
          <SelectionActions chosen={chosen} busy={!!busy} onRun={(mode) => runCards({ id: "selection", label: t.library.selection }, chosen, mode)} onShelve={(tag, on) => shelve(chosen, tag, on)} />
        </BulkBar>
      )}
      {menu && <ContextMenu at={menu.at} items={menu.items} onClose={() => setMenu(null)} />}
    </div>
  );
}

/** What can be done to the cards chosen in the library: sync and back up their versions here, put them on a shelf or take them off. */
function SelectionActions({
  chosen,
  busy,
  onRun,
  onShelve,
}: {
  chosen: Card[];
  busy: boolean;
  onRun: (mode: "sync" | "backup") => Promise<void>;
  onShelve: (tag: Shelf, on: boolean) => Promise<void>;
}) {
  const t = useT();
  const none = chosen.length === 0;
  // Syncing and backing up are for saves on this PC.
  const away = !none && localGames(chosen).length === 0;
  const fav = !none && chosen.every((c) => c.favorite);
  const pin = !none && chosen.every((c) => c.pinned);
  return (
    <>
      <Button small icon="sync" disabled={none || away || busy} title={away ? t.library.noneHere : t.policy.syncAllTitle} onClick={() => onRun("sync")}>
        {t.hub.actions.sync}
      </Button>
      <Button small icon="bookmark" disabled={none || away || busy} title={away ? t.library.noneHere : undefined} onClick={() => onRun("backup")}>
        {t.hub.actions.backup}
      </Button>
      <Button small icon="star" disabled={none} onClick={() => onShelve("favorite", !fav)}>
        {fav ? t.library.unfavorite : t.library.favorite}
      </Button>
      <Button small icon="pin" disabled={none} onClick={() => onShelve("pinned", !pin)}>
        {pin ? t.library.unpin : t.library.pin}
      </Button>
    </>
  );
}
