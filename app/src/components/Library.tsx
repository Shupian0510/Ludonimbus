import { useNxInbox } from "../nxInbox";
import { Fragment, useEffect, useMemo, useRef, useState } from "react";
import { busyKeys, useActivities } from "../activity";
import { api, type CollectionId, type CollectionsView, type CollectionView, type EmulatorView, errorText, type GameSource, type GameView, type HandheldInfo, type Overview, type Shelf, type StatusReport } from "../api";
import { type Category, categorize, categoryList, KINDS } from "../category";
import { type CloudMatch, forgetScan, markOffered, offeredKeys, useCloudMatches } from "../cloudImport";
import { dropBatch, importBatch, startImport, useImportBatch } from "../importRun";
import { between, spread } from "../order";
import { bytes, duration, playtimeTip, relTime, statusInfo } from "../format";
import { currentLang, msg, useT } from "../i18n";
import { sceneIs } from "../scene";
import { type SourceGroup, tagText } from "../source";
import { notBackedUp, onlyBackedUp, syncRuleOf, syncRuleText } from "../syncRule";
import { useFlip } from "../useFlip";
import { AddToSteam } from "./AddToSteam";
import { EmulatorPanel } from "./EmulatorPanel";
import { ArtPicker } from "./ArtPicker";
import { ReportDialog } from "./ReportDialog";
import { CloudFoundLine, CloudImportDialog, ImportLine, importOutcome, importSummary } from "./CloudFound";
import { askDelete, byName, colName, colNamed, type Collections, CollectionsDialog, CollectionsMenu, colTag, nameProblem, useCollections } from "./Collections";
import { CategoryTag, savesKnown, steamable } from "./gameTags";
import { PlatformLogo, usePlatforms } from "./Platforms";
import { type Member, membersOf, variantLabel } from "./SaveLibrary";
import { cardAction, useSaveActions, waitsToUpload } from "./saveActions";
import { DifferBanner, DifferDialog, differenceKey, needsChoice, uploadAll } from "./SyncPolicy";
import { DeviceChip, Pill, posterTone, Stat, When } from "./kit";
import type { SettingsSection } from "./Settings";
import { Badge, BulkBar, Button, ContextMenu, Drawer, Empty, Hint, Icon, Menu, type MenuAt, menuAt, type MenuItem, Modal, Skeleton, Tick, Toggle, useDropdown, useUi } from "./ui";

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
  return statusInfo(check.status, check.localFiles);
}

/**
 * The status on a card: an icon in the status's colour and its word
 * (`✓ 已同步`), cut short on a narrow card and whole on hover (with the
 * version, when the card has several).
 */
function StatusDot({ state }: { state: CardState }) {
  return (
    <span className={`status-dot status-${state.tone}`} title={state.title}>
      <Icon name={state.icon} size={12} />
      <span className="status-text">{state.label}</span>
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
  /** The icon beside the word. */
  icon: string;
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
  if (!g) return { label: t.savelib.cloudOnly, tone: "muted", icon: "cloud", actionable: false, rank: 90 };
  // 「不备份」: nothing to settle, nothing synced; below every version Ludonimbus does keep.
  if (notBackedUp(g) && !g.running) return { label: t.library.idle, tone: "muted", icon: "eye", actionable: false, said: true, rank: 85 };
  const st = check?.status;
  if (!g.running) {
    if (st === "conflict" || g.conflict) return { label: s.conflict, tone: "warn", icon: "warn", actionable: true, rank: 1 };
    if (st === "savesMissing") return { ...statusInfo(st, check?.localFiles), actionable: true, rank: 2 };
    if (st === "error") return { label: s.error, tone: "bad", icon: "warn", actionable: true, rank: 3 };
    // Another device has newer saves that don't come by themselves: 「同步」, said with whose they are.
    if (st === "cloudNewer" && !g.autoPull)
      return { label: check?.head ? t.hub.updatedOn(check.head.deviceName) : s.cloudNewer, tone: "info", icon: "download", actionable: true, rank: 4 };
    if (st === "canRestore" && !g.autoPull) return { label: s.canRestore, tone: "info", icon: "download", actionable: true, rank: 4 };
  }
  if (g.running) return { label: t.library.running, tone: "info", icon: "play", actionable: false, rank: 10 };
  if (st === "cloudNewer" || st === "canRestore")
    return { label: onlyBackedUp(g) ? s[st] : `${s[st]} · ${t.hub.autoPulled}`, tone: "info", icon: "download", actionable: false, rank: 11 };
  // Saves here the cloud doesn't have yet go up by themselves: said, never asked.
  if (waitsToUpload(g, check)) return { label: st === "notUploaded" ? s.notUploaded : s.localChanged, tone: "info", icon: "upload", actionable: false, rank: 12 };
  if (!check) return { label: checking ? t.library.checking : t.library.notChecked, tone: "muted", icon: checking ? "sync" : "clock", actionable: false, rank: 40 };
  const info = statusInfo(check.status, check.localFiles);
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
 * One card in the game library: a game, with the saves of all its versions,
 * on this PC and only in the cloud (docs/archive/plan-phase5.md §5). The versions are
 * peers; the card shows the current one: the one played last (`current`,
 * from lastplayed.rs in the backend), else one this PC can start, else one on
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
  /** On the user's shelf 「收藏」 (any of its versions' cards in the cloud). */
  favorite: boolean;
  /** The user's collections it is in (「收藏夹」, by name). */
  collections: string[];
  /** Its place in the user's own order (「自定义」), when it has one. */
  order: string | null;
}

/** One of the game's versions is on the shelf `tag` (its card in the cloud, ludonimbus_core::shelf). */
const onShelf = (members: Member[], tag: Shelf) => members.some((m) => viewOf(m).shelves?.includes(tag));

/** The tags of a card's versions that start with `prefix`, without it. */
const tagged = (members: Member[], prefix: string) => [...new Set(members.flatMap((m) => (viewOf(m).shelves ?? []).filter((t) => t.startsWith(prefix)).map((t) => t.slice(prefix.length))))];

/** The library's sections: games Ludonimbus manages on this PC; Steam games set to 「不备份」; games whose saves are only in the cloud. */
const sectionOf = (c: Card) => (!c.here ? 2 : c.idle ? 1 : 0);

export function cardsOf(overview: Overview): Card[] {
  // Tags of collections that are none (the library's own in Steam, read as the user's before 1.2.0) don't count.
  const known = new Set(overview.collections.list.map((c) => c.name));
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
      collections: tagged(members, "col:").filter((n) => known.has(n)),
      // The current version's place first: a card has one.
      order: tagged([main], "ord:")[0] ?? tagged(members, "ord:")[0] ?? null,
    };
  });
}

/** How many of these cards are in each collection, by its id (`favorite`, `col:<name>`). */
export function collectionCounts(cards: Card[]): Map<string, number> {
  const n = new Map<string, number>();
  const add = (id: string) => n.set(id, (n.get(id) ?? 0) + 1);
  for (const c of cards) {
    if (c.favorite) add("favorite");
    for (const name of c.collections) add(colTag(name));
  }
  return n;
}

/**
 * A card being dragged: where the pointer is, and where it would go (a
 * collection's chip, 「收藏」, a new collection, or beside another card).
 */
interface Drag {
  key: string;
  x: number;
  y: number;
  over: { kind: "col"; name: string } | { kind: "new" } | { kind: "card"; key: string; after: boolean } | null;
}

/** Where cards stand on a shelf: all on it, some, none. */
const onOf = (flags: boolean[]): "all" | "some" | "none" => (flags.every(Boolean) ? "all" : flags.some(Boolean) ? "some" : "none");

/** A card with shelves just set here (tag → on) that the cloud's cards don't say yet. */
function applyShelved(c: Card, tags: Record<string, boolean>): Card {
  let { favorite, collections, order } = c;
  for (const [tag, on] of Object.entries(tags)) {
    if (tag === "favorite") favorite = on;
    else if (tag.startsWith("col:")) {
      const name = tag.slice(4);
      collections = on ? [...new Set([...collections, name])] : collections.filter((n) => n !== name);
    } else if (tag.startsWith("ord:") && on) order = tag.slice(4);
  }
  return { ...c, favorite, collections, order };
}

/** The cloud's card says what was set here. */
function agrees(c: Card, tag: string, on: boolean): boolean {
  if (tag === "favorite") return c.favorite === on;
  if (tag.startsWith("col:")) return c.collections.includes(tag.slice(4)) === on;
  if (tag.startsWith("ord:")) return !on || c.order === tag.slice(4);
  return true;
}

/** Where a card's saves were last played: the device and when, over its versions (from the playtime this PC has a copy of). */
function lastPlace(c: Card): { device: string | null; at: string | null } {
  let best: { device: string; at: string } | null = null;
  for (const m of c.members) {
    for (const d of viewOf(m).playtime.devices) {
      if (d.lastPlayed && (!best || d.lastPlayed > best.at)) best = { device: d.deviceName, at: d.lastPlayed };
    }
  }
  return best ?? { device: null, at: c.played ? new Date(c.played).toISOString() : null };
}

/** A grey card played on another device in the last 30 days: that device may still manage the game. */
function playedElsewhere(c: Card): boolean {
  const p = lastPlace(c);
  return !!p.device && !!p.at && Date.now() - Date.parse(p.at) < 30 * 86_400_000;
}

const artOf = (m: Member) => viewOf(m).art;

export function Cover({ name, cover }: { name: string; cover: string | null }) {
  const [failed, setFailed] = useState(false);
  if (cover && !failed) {
    // Not the browser's own image drag: dragging a card is the library's (pressCard).
    return <img src={cover} alt="" loading="lazy" decoding="async" draggable={false} onError={() => setFailed(true)} />;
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
  const { open, setOpen, ref } = useDropdown();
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

/** The cards of one category, under its head (grouped, or filtered to it). */
interface Section {
  group: Category;
  games: Card[];
}

/** A group's title, size and the actions that run on all of its games. */
function GroupHead({
  entry,
  busy,
  onRun,
  onManage,
}: {
  entry: Section;
  busy: GroupAction | null;
  onRun: (entry: Section, mode: "sync" | "backup") => void;
  /** An emulator's group: its program, folders and games (EmulatorPanel). */
  onManage?: () => void;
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
        {onManage && (
          <button className="btn btn-secondary btn-sm" onClick={onManage} title={t.emulators.manageTitle(group.label)}>
            <Icon name="settings" size={15} />
            {t.emulators.manage}
          </button>
        )}
        {action("sync", "sync", t.source.syncAll, t.source.syncAllTitle)}
        {action("backup", "upload", t.source.backupAll, t.source.backupAllTitle)}
      </div>
    </div>
  );
}

/** How a game syncs by itself, in a word or two; in full on hover (docs/archive/plan-positioning.md §2). */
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

type SortBy = "custom" | "name" | "playtime" | "recent" | "synced" | "status";
const SORTS: SortBy[] = ["custom", "name", "playtime", "recent", "synced", "status"];

/** 「排序 ▾」: the library's orders, the same kind of menu as 「平台 ▾」; closed, it says which is in effect. */
function SortMenu({ value, onPick }: { value: SortBy; onPick: (v: SortBy) => void }) {
  const t = useT();
  const { open, setOpen, ref } = useDropdown();
  return (
    <div className="view-menu plat-filter" ref={ref}>
      <button
        type="button"
        className="sort-pill plat-pill"
        onClick={() => setOpen(!open)}
        aria-expanded={open}
        aria-haspopup="menu"
        aria-label={`${t.library.sort.label}: ${t.library.sort[value]}`}
        title={value === "custom" ? t.library.sort.customHint : t.library.sort.label}
      >
        <Icon name="sort" size={14} />
        <span>{t.library.sort[value]}</span>
        <Icon name="down" size={13} />
      </button>
      {open && (
        <div className="popover plat-pop" role="menu" aria-label={t.library.sort.label}>
          {SORTS.map((s) => (
            <button
              key={s}
              type="button"
              role="menuitemradio"
              aria-checked={value === s}
              className={`plat-item${value === s ? " on" : ""}`}
              title={s === "custom" ? t.library.sort.customHint : undefined}
              onClick={() => {
                onPick(s);
                setOpen(false);
              }}
            >
              <span className="plat-name">{t.library.sort[s]}</span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

/**
 * 「平台 ▾」: the categories of the games shown, by kind (game platforms,
 * emulators, the others), each with its logo and how many; one of them, or
 * all. Closed, it says which is chosen.
 */
function PlatformFilter({ list, active, total, onPick }: { list: Array<Category & { n: number }>; active: string | null; total: number; onPick: (id: string | null) => void }) {
  const t = useT();
  const { open, setOpen, ref } = useDropdown();
  const on = list.find((c) => c.id === active);
  const pick = (id: string | null) => {
    onPick(id);
    setOpen(false);
  };
  const kinds = new Set(list.map((c) => c.kind));
  return (
    <div className="view-menu plat-filter" ref={ref}>
      <button type="button" className={`sort-pill plat-pill${on ? " on" : ""}`} onClick={() => setOpen(!open)} aria-expanded={open} aria-haspopup="menu" title={t.library.platformTitle}>
        {on ? <PlatformLogo logo={on.logo} size={14} /> : <Icon name="gamepad" size={14} />}
        <span>{on ? on.label : t.library.platform}</span>
        <Icon name="down" size={13} />
      </button>
      {open && (
        <div className="popover plat-pop" role="menu">
          <button type="button" role="menuitemradio" aria-checked={!on} className={`plat-item${!on ? " on" : ""}`} onClick={() => pick(null)}>
            <span className="plat-name">{t.library.allPlatforms}</span>
            <span className="chip-count">{total}</span>
          </button>
          {KINDS.map((k) => {
            const items = list.filter((c) => c.kind === k);
            if (items.length === 0) return null;
            return (
              <div key={k} className="plat-kind" role="group" aria-label={t.library.kinds[k]}>
                {kinds.size > 1 && <span className="plat-kind-label">{t.library.kinds[k]}</span>}
                {items.map((c) => (
                  <button
                    key={c.id}
                    type="button"
                    role="menuitemradio"
                    aria-checked={active === c.id}
                    className={`plat-item${active === c.id ? " on" : ""}`}
                    onClick={() => pick(c.id)}
                    title={c.detail ?? undefined}
                  >
                    <PlatformLogo logo={c.logo} size={15} />
                    <span className="plat-name">{c.label}</span>
                    <span className="chip-count">{c.n}</span>
                  </button>
                ))}
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}

/** Show these games in the library: a category (`p:steam`), and a new `n` each time it is asked for (「添加游戏」 → 「在游戏库查看」). */
export interface LibraryFocus {
  category: string;
  n: number;
}

/** The last `LibraryFocus.n` shown: a library opened later doesn't jump to it again. */
let focusDone = 0;

/** Backups a Switch put in the cloud by itself, waiting for this PC to take them in, or being taken in now (nxInbox.ts). */
function SwitchInboxLine() {
  const t = useT();
  const ui = useUi();
  const n = useNxInbox();
  if (!n || (n.waiting === 0 && !n.taking)) return null;
  return (
    <div className="banner banner-info">
      <Icon name="download" />
      <span>
        {n.taking ? t.nx.inboxTakingLine(n.waiting, n.device) : t.nx.inboxWaiting(n.waiting, n.device)} <Hint text={t.nx.inboxHint} />
      </span>
      <Button small kind="primary" disabled={n.taking} onClick={() => api.nxRunInbox().catch((e) => ui.toast(errorText(e), "bad"))}>
        {t.nx.inboxNow}
      </Button>
    </div>
  );
}

/** The game library while the overview loads: its head and covers, in their shapes. */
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
  overview: given,
  checks,
  checking,
  onOpen,
  onAdd,
  onRefresh,
  onRecheck,
  onChanged,
  onSettings,
  statusesReady,
  onChecks,
  focus,
}: {
  overview: Overview;
  checks: Record<string, StatusReport>;
  checking: Record<string, boolean>;
  onOpen: (key: string) => void;
  /** 「添加游戏」: the page's blue button (and the empty library's one). */
  onAdd: () => void;
  /** Read the cloud's list of saves again (other devices' games, links made elsewhere). */
  onRefresh: () => Promise<void>;
  /** 「重新检查」: read the cloud again and check every game. */
  onRecheck: () => Promise<void>;
  /** A category to show, asked for from elsewhere (「添加游戏」 → 「在游戏库查看」). */
  focus?: LibraryFocus | null;
  /** After a group action: reload and check these games again. */
  onChanged: (keys: string[]) => Promise<void>;
  /** Open the settings, at `at` (an element's id) when said. */
  onSettings: (section?: SettingsSection, at?: string) => void;
  /** Every game was checked since the app started: the line about games that differ from the cloud can show. */
  statusesReady?: boolean;
  /** Statuses that came back from 「全部同步」: take them as they are. */
  onChecks?: (reports: Record<string, StatusReport>) => Promise<void>;
}) {
  const t = useT();
  const ui = useUi();
  // The user's collections, and what is chosen for them; what was just changed here shows at once, in the games too.
  const chosenCols = useCollections(given, () => onChanged([]));
  const { overview } = chosenCols;
  // The emulators of this PC (their 「管理」 in their groups), read again with the library.
  const [emulators, setEmulators] = useState<EmulatorView[]>([]);
  const [managing, setManaging] = useState<EmulatorView[] | null>(null);
  useEffect(() => {
    let live = true;
    api.emulatorList().then(
      (l) => live && setEmulators(l),
      () => live && setEmulators([]),
    );
    return () => void (live = false);
  }, [given]);
  /** The emulators whose games are in a group (usually one). */
  const emulatorsOf = (entry: Section) => {
    const keys = new Set(entry.games.flatMap((c) => c.members.flatMap((m) => (m.game ? [m.game.key] : []))));
    return emulators.filter((v) => v.games.some((k) => keys.has(k)));
  };
  const [view, setView] = useState<"grid" | "list">(() => (sceneIs("library-list") || stored(local, "ln.view") === "list" ? "list" : "grid"));
  const [query, setQuery] = useState("");
  const [grouped, setGrouped] = useState(() => stored(local, "ln.group") === "1" || sceneIs("library-sources"));
  const [showChips, setShowChips] = useState(() => stored(local, "ln.sourceChips") !== "0");
  const [showMissing, setShowMissing] = useState(() => stored(local, "ln.showMissing") !== "0");
  const [size, setSize] = useState<CardSize>(() => (["s", "m", "l"].includes(stored(local, "ln.cardSize") ?? "") ? (stored(local, "ln.cardSize") as CardSize) : "m"));
  const [sortBy, setSortBy] = useState<SortBy>(() => {
    const v = stored(local, "ln.sort");
    return v === "playtime" || v === "recent" || v === "synced" || v === "status" || v === "custom" ? v : "name";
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
  const [filter, setFilter] = useState<string | null>(() => stored(session, "ln.category"));
  // Asked from elsewhere: that category.
  useEffect(() => {
    if (!focus || focus.n <= focusDone) return;
    focusDone = focus.n;
    setFilter(focus.category);
    store(session, "ln.category", focus.category);
  }, [focus]);
  // Only the games that wait for a decision (「待处理」).
  const [pendingOnly, setPendingOnly] = useState(() => stored(session, "ln.pending") === "1" || sceneIs("library-pending"));
  // Only the user's favourites (「收藏」).
  const [favOnly, setFavOnly] = useState(() => stored(session, "ln.fav") === "1");
  // Only the games in one of the user's collections (「收藏夹」).
  const [colOnly, setColOnly] = useState<string | null>(() => stored(session, "ln.col"));
  // The cards whose collections are being changed (「收藏夹…」), the collection a right click is on.
  const [collecting, setCollecting] = useState<string[] | null>(null);
  // A card being dragged: onto a collection (any order) or to another place (「自定义」).
  const [drag, setDrag] = useState<Drag | null>(null);
  const dragFrom = useRef<{ key: string; x: number; y: number; on: boolean } | null>(null);
  const dragged = useRef(false);
  const gridRef = useRef<HTMLDivElement>(null);
  // Cards slide to their new places when the order changes.
  useFlip(gridRef, ".card[data-key]");
  // Choosing several cards (「选择」): which, by card key.
  const [selecting, setSelecting] = useState(false);
  /** The collection games are being chosen for (an empty one's 「选择游戏…」). */
  const [filling, setFilling] = useState<string | null>(null);
  const [picked, setPicked] = useState<ReadonlySet<string>>(() => new Set());
  // Shelves just set here, shown until the cloud's cards say the same (a write takes a request or two).
  const [shelved, setShelved] = useState<Record<string, Record<string, boolean>>>({});
  const [busy, setBusy] = useState<GroupAction | null>(null);
  // The games that differ from the cloud, listed for the user to settle.
  const [settling, setSettling] = useState<GameView[] | null>(null);
  // 「全部同步」 over the whole library is running.
  const [syncingAll, setSyncingAll] = useState(false);
  // The menu of a right click (or Shift+F10) on a card or row.
  const [menu, setMenu] = useState<{ at: MenuAt; items: MenuItem[] } | null>(null);
  // The game whose cover is being picked (by key: the drawer shows the artwork as it changes), the one being added to Steam.
  const [artKey, setArtKey] = useState<string | null>(null);
  /** The version being added to Steam, and its name in the dialog (with the version when the game has several). */
  const [toSteam, setToSteam] = useState<{ key: string; name: string } | null>(null);
  /** The game a report is about (「识别有误…」). */
  const [reportKey, setReportKey] = useState<string | null>(null);
  const artGame = artKey ? overview.games.find((x) => x.key === artKey) : undefined;
  // The cloud's games installed here: the line naming the new ones, the list it opens.
  const matches = useCloudMatches(overview);
  const [offered, setOffered] = useState(offeredKeys);
  // The list of games found here, to tick; the ones of it that come now (they go on when it is closed), and whether they are shown.
  const [listing, setListing] = useState<CloudMatch[] | null>(null);
  const batch = useImportBatch();
  const [showBatch, setShowBatch] = useState(false);
  const batchShown = useRef(false);
  batchShown.current = showBatch;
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

  // Docs screenshots: the list of games found here, to tick or on their way.
  const importScene = useRef(sceneIs("library-import", "library-importing"));
  useEffect(() => {
    if (!importScene.current || matches.size < 3) return;
    importScene.current = false;
    const all = [...matches.values()];
    if (sceneIs("library-importing")) void importMany(all);
    else setListing(all);
  });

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
    store(session, "ln.category", id);
  };
  const setPendingSaved = (v: boolean) => {
    setPendingOnly(v);
    store(session, "ln.pending", v ? "1" : null);
  };
  const setColSaved = (v: string | null) => {
    setColOnly(v);
    store(session, "ln.col", v);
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
  const allCards = useMemo(() => fromCloud.map((c) => (shelved[c.key] ? applyShelved(c, shelved[c.key]) : c)), [fromCloud, shelved]);
  // Once the cards say what was set here, they speak for themselves again.
  useEffect(() => {
    setShelved((o) => {
      let changed = false;
      const next: Record<string, Record<string, boolean>> = {};
      for (const [key, tags] of Object.entries(o)) {
        const c = fromCloud.find((x) => x.key === key);
        if (!c) {
          changed = true;
          continue;
        }
        const left = Object.fromEntries(Object.entries(tags).filter(([tag, on]) => !agrees(c, tag, on)));
        if (Object.keys(left).length !== Object.keys(tags).length) changed = true;
        if (Object.keys(left).length) next[key] = left;
      }
      return changed ? next : o;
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
      // 「自定义」: the user's own order, cards without a place after the others by name.
      if (sortBy === "custom" && (a.order || b.order) && a.order !== b.order) return !a.order ? 1 : !b.order ? -1 : a.order < b.order ? -1 : 1;
      if (sortBy === "playtime" && b.secs !== a.secs) return b.secs - a.secs;
      if (sortBy === "recent" && b.played !== a.played) return b.played - a.played;
      if (sortBy === "synced" && b.synced !== a.synced) return b.synced - a.synced;
      return a.name.localeCompare(b.name, lang);
    });
  }, [baseCards, sortBy, states]);
  // Each card's category (the platform that installed its current version, else where it comes from), and the categories with their counts.
  const platforms = usePlatforms();
  const categoryOf = useMemo(
    () => categorize(sorted.map((c) => ({ key: c.key, source: c.source, installedBy: c.main.game?.installedBy ?? c.main.cloud?.installedBy ?? null })), platforms),
    [sorted, platforms],
  );
  const categories = useMemo(() => categoryList(categoryOf, currentLang()), [categoryOf]);
  const waiting = useMemo(() => new Set(sorted.filter((c) => waitsForUser(c, states.get(c.key)!)).map((c) => c.key)), [sorted, states]);
  // A hidden filter shows the whole library; so does 「待处理」 once nothing waits.
  const active = showChips && filter && categories.some((c) => c.id === filter) ? filter : null;
  const pendingOn = pendingOnly && waiting.size > 0;
  // A collection just made by putting a card in it is there too.
  const colView = useMemo<CollectionsView>(() => {
    const known = new Set(chosenCols.view.list.map((c) => c.name));
    const made = [...new Set(allCards.flatMap((c) => c.collections))].filter((n) => !known.has(n));
    return made.length ? { ...chosenCols.view, list: [...chosenCols.view.list, ...made.map((name) => ({ name, steam: true, hidden: false }))] } : chosenCols.view;
  }, [chosenCols.view, allCards]);
  // How many games each has: in the whole library, and of those shown here.
  const colCounts = useMemo(() => collectionCounts(allCards), [allCards]);
  const shownCounts = useMemo(() => collectionCounts(sorted), [sorted]);
  const favCount = shownCounts.get("favorite") ?? 0;
  const favOn = favOnly && favCount > 0;
  const favChip = favOn || (favCount > 0 && !colView.favorite.hidden);
  const colOn = colOnly && colView.list.some((x) => x.name === colOnly) ? colOnly : null;
  // The user's collections in the bar: not the hidden ones, unless the library shows one right now (picked in 「收藏夹 ▾」), nor
  // the ones whose games are all in the cloud only while those aren't shown.
  const colChips = useMemo(
    () =>
      byName(colView.list).flatMap((x) => {
        const n = shownCounts.get(colTag(x.name)) ?? 0;
        return x.name === colOn || (!x.hidden && (n > 0 || !colCounts.get(colTag(x.name)))) ? [{ ...x, n }] : [];
      }),
    [colView, colOn, shownCounts, colCounts],
  );
  const collectingCards = useMemo(() => (collecting ? allCards.filter((c) => collecting.includes(c.key)) : []), [collecting, allCards]);
  const cards = useMemo(() => {
    const q = query.trim().toLowerCase();
    return sorted.filter(
      (c) =>
        c.members.some((m) => m.name.toLowerCase().includes(q)) &&
        (!active || categoryOf.get(c.key)?.id === active) &&
        (!pendingOn || waiting.has(c.key)) &&
        (!favOn || c.favorite) &&
        (!colOn || c.collections.includes(colOn)),
    );
  }, [sorted, query, active, categoryOf, pendingOn, waiting, favOn, colOn]);
  // The chosen cards among those shown.
  const chosen = useMemo(() => cards.filter((c) => picked.has(c.key)), [cards, picked]);
  const platformFilter = showChips && categories.length > 1;
  // The games that differ from the cloud: a line once every game was checked; waved off,
  // their count stays on 「全部同步」 while they differ.
  const differBanner = !!statusesReady && differing.length > 0 && dismissed !== differKey;
  const sections = useMemo(() => {
    const by = new Map<string, Section>();
    for (const c of cards) {
      const cat = categoryOf.get(c.key)!;
      const s = by.get(cat.id);
      if (s) s.games.push(c);
      else by.set(cat.id, { group: cat, games: [c] });
    }
    return [...by.values()].sort((a, b) => a.group.order - b.group.order || a.group.label.localeCompare(b.group.label, currentLang()));
  }, [cards, categoryOf]);
  // The cloud's games installed here whose saves fit as they are: imported with one click. The new ones are named once.
  const fresh = useMemo(() => [...matches.values()].filter((m) => !offered.has(m.game.key)), [matches, offered]);
  const matchOf = (c: Card): CloudMatch | undefined => (c.here ? undefined : c.members.map((m) => matches.get(m.key)).find((m) => !!m));
  const dismissFresh = () => {
    markOffered(fresh.map((m) => m.game.key));
    setOffered(offeredKeys());
  };

  const runGroup = (entry: Section, mode: "sync" | "backup") => runCards(entry.group, entry.games, mode);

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
    const r = await uploadAll(games, overview.cloud.id, progress);
    // Ended by another cloud: what came back is about the one before, so everything is looked at again.
    if (onChecks && !r.stopped) await onChecks(r.reports);
    else await onChanged(games.map((g) => g.key));
    const choose = r.stopped ? [] : games.filter((g) => needsChoice(g, r.reports[g.key]));
    if (choose.length > 0) setSettling(choose);
    ui.toast(msg().source.summary(label, r), r.failed.length ? "bad" : choose.length || r.stopped ? "warn" : "ok");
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

  /** Show shelves as set before the cloud's cards say so (`undefined`: as the cards say again). */
  const markShelf = (list: Card[], tag: string, value: boolean | undefined) =>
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

  /**
   * Put cards on the shelf `tag` (「收藏」, a collection) or take them off:
   * all of their versions, on every device. Shown at once; the Toast takes
   * it back.
   */
  const shelve = async (list: Card[], tag: Shelf, on: boolean) => {
    if (list.length === 0) return;
    markShelf(list, tag, on);
    try {
      await api.setShelf(
        list.flatMap((c) => c.members.map((m) => m.key)),
        tag,
        on,
      );
      const said = tag === "favorite" ? msg().library.favDone(list.length, on) : msg().collections.done(tag.slice(4), list.length, on);
      ui.toast(said, "ok", { label: msg().saves.undo, run: () => shelve(list, tag, !on) });
      await onChanged([]);
      // The cards as read again say what is so (a game the cloud has no card of yet stays off the shelf).
      markShelf(list, tag, undefined);
    } catch (e) {
      markShelf(list, tag, undefined);
      ui.toast(errorText(e), "bad");
    }
  };

  /**
   * Delete grey cards (games only the cloud has) from the library, into
   * 「最近删除」 in Settings: put back from there, or with the Toast, for 30
   * days. Cards with a version on this PC are left alone (「不再管理」 first).
   */
  const removeCloud = async (list: Card[]) => {
    const grey = list.filter((c) => !c.here);
    if (grey.length === 0) return;
    const keys = grey.flatMap((c) => c.members.map((m) => m.key));
    const elsewhere = [...new Set(grey.flatMap((c) => (playedElsewhere(c) ? [c.name] : [])))];
    const ok = await ui.confirm({
      title: grey.length === 1 ? t.library.deleteTitleOne(grey[0].name) : t.library.deleteTitleMany(grey.length),
      text: (
        <>
          <p>{t.library.deleteText}</p>
          {elsewhere.length > 0 && <p className="muted">{t.library.deleteElsewhere(elsewhere)}</p>}
          {grey.length < list.length && <p className="muted">{t.library.deleteHere(list.length - grey.length)}</p>}
        </>
      ),
      confirm: t.library.delete,
      danger: true,
    });
    if (!ok) return;
    try {
      await api.deleteCloudGames(keys);
      ui.toast(msg().library.deleted(grey.length), "ok", {
        label: msg().saves.undo,
        run: async () => {
          await api.restoreCloudGames(keys);
          await onChanged([]);
        },
      });
      if (selecting) setPicked((p) => new Set([...p].filter((k) => !grey.some((c) => c.key === k))));
      await onChanged([]);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  /**
   * A collection renamed, or deleted (`to` null; the games stay): what the
   * library shows goes with it, and is as it was again when it fails.
   */
  const follow = async (id: CollectionId, to: string | null, run: () => Promise<boolean>): Promise<boolean> => {
    const from = id.startsWith("col:") ? id.slice(4) : null;
    const shown = !!from && colOnly === from;
    if (shown) setColSaved(to);
    if (from && filling === from) to ? setFilling(to) : stopSelecting();
    const ok = await run();
    if (shown && !ok) setColSaved(from);
    return ok;
  };
  const cols: Collections = {
    ...chosenCols,
    view: colView,
    rename: (id, name) => follow(id, name, () => chosenCols.rename(id, name)),
    remove: (id) => follow(id, null, () => chosenCols.remove(id)),
  };

  /** Show only this collection's games (its name in 「收藏夹 ▾」). */
  const pickCollection = (id: CollectionId) => {
    setPendingSaved(false);
    setFavSaved(id === "favorite");
    setColSaved(id.startsWith("col:") ? id.slice(4) : null);
  };

  /** From a chip's menu, where nothing else shows that it is done: in Steam or not, in the bar or not, with the way back. */
  const showIn = async (id: CollectionId, name: string, where: { steam: boolean } | { library: boolean }) => {
    if ("library" in where && !where.library) {
      if (id === "favorite") setFavSaved(false);
      else setColSaved(null);
    }
    if (!(await cols.show(id, where))) return;
    const c = msg().collections;
    const said = "steam" in where ? (where.steam ? c.steamOn(name) : c.steamOff(name)) : where.library ? null : c.hidden(name);
    const back = "steam" in where ? { steam: !where.steam } : { library: !where.library };
    if (said) ui.toast(said, "ok", { label: msg().saves.undo, run: () => cols.show(id, back) });
  };

  /** The menu of a collection's chip, also ★收藏's: what 「收藏夹 ▾」 does for it. */
  const collectionMenu = (id: CollectionId, name: string, one: CollectionView): MenuItem[] => {
    const c = t.collections;
    const rename: MenuItem = {
      label: c.rename,
      icon: "edit",
      onClick: async () => {
        const next = await ui.prompt({ title: c.renameTitle(name), text: null, value: name, confirm: t.common.save });
        if (next === null || next.trim() === name) return;
        const bad = nameProblem(cols.view, next, id);
        if (bad) ui.toast(bad, "warn");
        else await cols.rename(id, next.trim());
      },
    };
    const remove: MenuItem = {
      label: c.remove,
      icon: "trash",
      danger: true,
      divider: true,
      onClick: async () => {
        if ((await askDelete(ui, name, colCounts.get(id) ?? 0, overview.steamFound && one.steam)) && (await cols.remove(id))) ui.toast(msg().collections.removed(name), "ok");
      },
    };
    const places: MenuItem[] = [
      ...(overview.steamFound ? [{ label: c.steam, icon: "steam", checked: one.steam, onClick: () => showIn(id, name, { steam: !one.steam }) }] : []),
      { label: one.hidden ? c.unhide : c.hide, icon: one.hidden ? "eye" : "eye-off", onClick: () => showIn(id, name, { library: one.hidden }) },
    ];
    return id === "favorite" ? places : [rename, ...places, remove];
  };

  /**
   * Give cards places in the user's own order (「自定义」): shown at once,
   * then each card written (one write each), the library read again once.
   */
  const placeAll = async (writes: Array<[Card, string]>) => {
    if (writes.length === 0) return;
    for (const [c, k] of writes) markShelf([c], `ord:${k}`, true);
    let failed: string | null = null;
    for (const [c, k] of writes) {
      try {
        await api.setShelf(
          c.members.map((m) => m.key),
          `ord:${k}`,
          true,
        );
      } catch (e) {
        failed ??= errorText(e);
        markShelf([c], `ord:${k}`, undefined);
      }
    }
    if (failed) ui.toast(failed, "bad");
    await onChanged([]);
  };

  /**
   * Move a card in the user's own order to just before (or after) another of
   * its section. Its new place is between its neighbours (one write); the
   * first time, cards without a place get one in the order they have now.
   */
  const reorder = async (card: Card, nextTo: string, after: boolean) => {
    const sec = sectionOf(card);
    const list = sorted.filter((x) => sectionOf(x) === sec && x.key !== card.key);
    let at = list.findIndex((x) => x.key === nextTo);
    if (at < 0) return;
    if (after) at++;
    if (list.every((x) => x.order)) {
      const k = between(list[at - 1]?.order, list[at]?.order);
      return placeAll([[card, k]]);
    }
    const next = [...list];
    next.splice(at, 0, card);
    const keys = spread(next.length, null, null);
    return placeAll(next.map((c, i) => [c, keys[i]] as [Card, string]).filter(([c, k]) => c.order !== k));
  };

  /** Move a card one place earlier or later in its section (Alt+←/→), or (`first`) to the front. */
  const nudge = (card: Card, by: -1 | 1 | "first") => {
    const list = sorted.filter((x) => sectionOf(x) === sectionOf(card));
    const i = list.findIndex((x) => x.key === card.key);
    if (by === "first") return i > 0 ? reorder(card, list[0].key, false) : undefined;
    const j = i + by;
    if (j < 0 || j >= list.length) return;
    return reorder(card, list[j].key, by > 0);
  };

  /**
   * Where a dragged card would go: a collection's chip, 「收藏」 or a new
   * collection (any order), or beside another card of its section (in any
   * order: dropped there, the library goes to 「自定义」 in the order shown).
   */
  const dropAt = (x: number, y: number, card: Card): Drag["over"] => {
    const el = document.elementFromPoint(x, y) as HTMLElement | null;
    const chip = el?.closest<HTMLElement>("[data-col]");
    if (chip) return chip.dataset.col === "+" ? { kind: "new" } : { kind: "col", name: chip.dataset.col! };
    const over = el?.closest<HTMLElement>(".card[data-key]");
    const key = over?.dataset.key;
    if (!over || !key || key === card.key) return null;
    const target = sorted.find((c) => c.key === key);
    if (!target || sectionOf(target) !== sectionOf(card)) return null;
    const r = over.getBoundingClientRect();
    return { kind: "card", key, after: x > r.left + r.width / 2 };
  };

  /** A card dropped on 「＋ 新收藏夹」: named, then put in it. */
  const dropInNew = async (card: Card) => {
    const raw = await ui.prompt({ title: t.collections.newTitle, text: t.collections.hint, confirm: t.common.save });
    const name = raw === null ? null : colName(raw);
    // One of that name is there: into it.
    if (name) await shelve([card], colTag(colNamed(colView, name)?.name ?? name), true);
  };

  /**
   * A card pressed: dragged once it moves 6 px, else the press is a click.
   * The pointer is captured, so the drag goes on outside the window's
   * parts, and ends cleanly if the system takes the pointer away; near the
   * top or bottom of the page it scrolls.
   */
  const pressCard = (e: React.PointerEvent<HTMLElement>, card: Card) => {
    if (e.button !== 0 || selecting || (e.target as HTMLElement).closest("button, a, input, select, .card-more, .card-act")) return;
    const target = e.currentTarget;
    const pointer = e.pointerId;
    dragFrom.current = { key: card.key, x: e.clientX, y: e.clientY, on: false };
    const scroller = target.closest<HTMLElement>(".main");
    const move = (ev: PointerEvent) => {
      const f = dragFrom.current;
      if (!f || ev.pointerId !== pointer) return;
      if (!f.on && Math.hypot(ev.clientX - f.x, ev.clientY - f.y) < 6) return;
      if (!f.on) {
        f.on = true;
        try {
          target.setPointerCapture(pointer);
        } catch {
          /* the window's listeners still follow it */
        }
      }
      window.getSelection()?.removeAllRanges();
      if (scroller) {
        const r = scroller.getBoundingClientRect();
        if (ev.clientY < r.top + 48) scroller.scrollBy({ top: -18 });
        else if (ev.clientY > r.bottom - 48) scroller.scrollBy({ top: 18 });
      }
      setDrag({ key: card.key, x: ev.clientX, y: ev.clientY, over: dropAt(ev.clientX, ev.clientY, card) });
    };
    const end = (ev: PointerEvent | null, drop: boolean) => {
      if (ev && ev.pointerId !== pointer) return;
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", cancel);
      window.removeEventListener("keydown", escape, true);
      const f = dragFrom.current;
      dragFrom.current = null;
      if (!f?.on) return;
      // The click that ends a drag doesn't open the card (after Esc: the click of the release still to come).
      dragged.current = true;
      if (ev) setTimeout(() => (dragged.current = false), 0);
      else window.addEventListener("pointerup", () => setTimeout(() => (dragged.current = false), 0), { once: true, capture: true });
      const over = drop && ev ? dropAt(ev.clientX, ev.clientY, card) : null;
      setDrag(null);
      if (over?.kind === "col") void shelve([card], over.name === "★" ? "favorite" : colTag(over.name), true);
      else if (over?.kind === "new") void dropInNew(card);
      else if (over?.kind === "card") {
        // Beside another card in another order: 「自定义」 from now on, as the cards stood.
        if (sortBy !== "custom") setSortSaved("custom");
        void reorder(card, over.key, over.after);
      }
    };
    const up = (ev: PointerEvent) => end(ev, true);
    const cancel = (ev: PointerEvent) => end(ev, false);
    // Esc while dragging: nothing changes (and nothing else hears it).
    const escape = (ev: KeyboardEvent) => {
      if (ev.key !== "Escape" || !dragFrom.current?.on) return;
      ev.preventDefault();
      ev.stopPropagation();
      try {
        target.releasePointerCapture(pointer);
      } catch {
        /* not captured */
      }
      end(null, false);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", cancel);
    window.addEventListener("keydown", escape, true);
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
    setFilling(null);
  };

  /** 「选择游戏…」 of an empty collection: the whole library to choose from; the games chosen go into it and it shows them. */
  const startFilling = (name: string) => {
    setColSaved(null);
    setFilling(name);
    startSelecting();
  };
  const fill = (name: string) => {
    const list = chosen;
    stopSelecting();
    setColSaved(name);
    return shelve(list, colTag(name), true);
  };

  /** A click on a card or row: opens it; while choosing (or with Ctrl / ⌘), chooses it. */
  const clickCard = (e: React.MouseEvent<HTMLElement>, c: Card) => {
    // The end of a drag isn't a click.
    if (dragged.current) return;
    if (selecting || e.ctrlKey || e.metaKey) {
      e.preventDefault();
      startSelecting(c.key);
      return;
    }
    onOpen(c.key);
  };

  /**
   * 「导入」 on a grey card: the cloud's game joins the library as the game
   * found here, and its saves are taken when they can simply replace the
   * ones here; otherwise its page shows both to compare.
   */
  const importOne = async (m: CloudMatch) => {
    const [end] = await startImport([m]);
    forgetScan();
    const s = end.step;
    if (s.kind === "failed") ui.toast(`${m.game.name}: ${s.message}`, "bad");
    else ui.toast(s.kind === "taken" || s.kind === "same" ? msg().savelib.added(m.game.name) : msg().savelib.addedOnly(m.game.name), s.kind === "compare" ? "info" : "ok");
    markOffered([m.game.key]);
    setOffered(offeredKeys());
    await onChanged([]);
  };

  /** 〔导入 N 个〕 of the list: they come, and go on when it is closed; how it ended is a message then. */
  const importMany = async (chosen: CloudMatch[]) => {
    setListing(null);
    setShowBatch(true);
    dismissFresh();
    const ends = await importBatch(chosen);
    forgetScan();
    if (!batchShown.current) {
      const r = importSummary(ends);
      ui.toast(r.text, r.tone);
      dropBatch();
    }
    await onChanged([]);
  };

  /** Where a section starts, under a divider: the Steam games set to 「不备份」, the grey saves (only in the cloud). */
  const divider = (section: number, n: number) => (
    <div className="lib-divider" title={section === 1 ? t.library.idleHint : t.library.missingHint}>
      <Icon name={section === 1 ? "cloud-off" : "cloud"} size={14} />
      {section === 1 ? t.library.idle : t.library.missingTitle}
      <span className="chip-count">{n}</span>
    </div>
  );

  const hint = (c: Card) => (!c.here ? place(c) : c.idle ? t.library.idleHint : undefined);

  /** Where the card stands, as a dot (in words when it waits for the user). */
  const dot = (c: Card) => <StatusDot state={states.get(c.key)!} />;

  /** The version of the card an action runs on: the one on this PC whose state the card shows. */
  const acting = (c: Card): GameView | undefined => {
    const local = c.members.flatMap((m) => (m.game ? [m.game] : []));
    return local.find((g) => !!cardAction(g, checks[g.key])) ?? c.main.game ?? local[0];
  };

  /** Where the card sits in the library: 收藏, its collections, its place in the user's order, and choosing several. */
  const organize = (c: Card): MenuItem[] => [
    { label: c.favorite ? t.library.unfavorite : t.library.favorite, icon: "star", divider: true, onClick: () => shelve([c], "favorite", !c.favorite) },
    { label: `${t.collections.menu}…`, icon: "bookmark", onClick: () => setCollecting([c.key]) },
    ...(sortBy === "custom" ? [{ label: t.library.moveFirst, icon: "arrow-up", onClick: () => nudge(c, "first") }] : []),
    { label: t.library.select, icon: "select", onClick: () => startSelecting(c.key) },
  ];

  /** The rows of a card's menu: the same on a right click, on Shift+F10 and behind its "⋯". */
  const menuOf = (c: Card): MenuItem[] => {
    const g = acting(c);
    if (!g) {
      const m = matchOf(c);
      return [
        m
          ? { label: t.cloudFound.importOne, icon: "download", primary: true, title: importOutcome(m), onClick: () => importOne(m) }
          : { label: t.savelib.addHere, icon: "download", primary: true, onClick: () => onOpen(c.key) },
        ...organize(c),
        { label: `${t.library.delete}…`, icon: "trash", danger: true, divider: true, title: t.library.deleteHint, onClick: () => removeCloud([c]) },
      ];
    }
    const items = actions.menu(g, checks[g.key], { cross: c.members.length > 1 ? () => onOpen(g.key) : undefined, organize: organize(c) });
    // The game's own look and Steam, before 「不再管理」 (what the 「游戏」 page's rows had).
    const own: MenuItem[] = [{ label: `${t.game.changeArt}…`, icon: "image", divider: true, onClick: () => setArtKey(g.key) }];
    // 加入 Steam: a row for each version that can go there, by name when the game has several (the Steam store's own version is in Steam already).
    for (const m of c.members) {
      const v = m.game;
      if (!v || !steamable(v)) continue;
      const version = c.members.length > 1 ? variantLabel(m) : null;
      own.push({
        label: version ? t.game.addSteamVersion(version) : t.game.addSteam,
        icon: "steam",
        onClick: () => setToSteam({ key: v.key, name: version ? t.game.withVersion(v.name, version) : v.name }),
      });
    }
    own.push({ label: t.report.misdetected, icon: "flag", onClick: () => setReportKey(g.key) });
    items.splice(items.length - 1, 0, ...own);
    return items;
  };

  const openMenu = (e: React.MouseEvent<HTMLElement>, c: Card) => {
    e.preventDefault();
    e.stopPropagation();
    setMenu({ at: menuAt(e), items: menuOf(c) });
  };

  /** Enter and Space open a card that isn't a button itself (it holds buttons); while choosing, they choose it. */
  const openOnKey = (e: React.KeyboardEvent<HTMLElement>, key: string) => {
    // 「自定义」: Alt+←/→ moves the card one place.
    if (sortBy === "custom" && e.altKey && (e.key === "ArrowLeft" || e.key === "ArrowRight") && e.target === e.currentTarget) {
      e.preventDefault();
      const c = sorted.find((x) => x.key === key);
      if (c) void nudge(c, e.key === "ArrowLeft" ? -1 : 1);
      return;
    }
    if (e.target !== e.currentTarget || (e.key !== "Enter" && e.key !== " ")) return;
    e.preventDefault();
    if (selecting) pick(key);
    else onOpen(key);
  };

  /** 「收藏」 beside a card's name: a small mark, never on the cover. */
  /** Small marks beside a card's name: a favourite; online auto-sync on (sync/auto.rs). */
  const flags = (c: Card) => {
    // Not while nothing comes here by itself (`GameView.autoPull`).
    const auto = c.members.some((m) => m.game?.auto.on && m.game.autoPull);
    if (!c.favorite && !auto) return null;
    return (
      <span className="card-flags">
        {c.favorite && (
          <span className="flag-fav" title={t.library.favorited}>
            <Icon name="star" size={12} />
          </span>
        )}
        {auto && (
          <span className="flag-auto" title={t.savelib.autoTagTitle}>
            <Icon name="sync" size={12} />
          </span>
        )}
      </span>
    );
  };

  /** The one thing a card can do with one click, as a small button in its bottom row (never on the cover). */
  const quick = (c: Card) => {
    // A grey card whose game is installed here: 「导入」.
    const m = matchOf(c);
    if (m) {
      return (
        <span className="card-act" onClick={(e) => e.stopPropagation()}>
          <Button small icon="download" onClick={() => importOne(m)} title={importOutcome(m)} busyText={t.hub.activity.restoring}>
            {t.cloudFound.importOne}
          </Button>
        </span>
      );
    }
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

  /** The platform of a grey card's saves: its versions' marks, or the one version's logo or name. */
  const cloudMark = (c: Card) => {
    if (c.members.length > 1) return <Marks card={c} />;
    const label = variantLabel(c.main);
    return (
      <span className="card-marks">
        <span className="mark off" title={label}>
          {c.main.source.logo ? <img className="src-logo" src={c.main.source.logo} alt="" width={14} height={14} /> : label}
        </span>
      </span>
    );
  };

  /** The other devices that have a grey card's game (their lists of games), the ones that didn't add it marked. */
  const devicesOf = (c: Card) => {
    const by = new Map<string, boolean>();
    for (const d of c.members.flatMap((m) => m.cloud?.devices ?? [])) by.set(d.device, (by.get(d.device) ?? false) || d.added);
    return [...by].map(([name, added]) => (added ? name : t.library.notAddedOn(name)));
  };

  /** A grey card on hover: its saves are only in the cloud, last played where and when, which devices have it; installed here, what 「导入」 does. */
  const place = (c: Card) => {
    const p = lastPlace(c);
    const m = matchOf(c);
    const devices = devicesOf(c);
    return [
      t.savelib.cloudOnlyHint,
      p.device || p.at ? t.library.lastPlayed(p.device, p.at ? relTime(p.at) : null) : "",
      devices.length > 0 ? t.library.devicesWith(devices) : "",
      m ? `${t.cloudFound.here} · ${importOutcome(m)}` : "",
    ]
      .filter(Boolean)
      .join("\n");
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
        // While a card is dragged: it fades, and the card it would go beside says on which side.
        const dropSide = drag?.over?.kind === "card" && drag.over.key === c.key ? (drag.over.after ? " drop-after" : " drop-before") : "";
        return (
          // Not a <button>: it holds buttons (its one-click action, "⋯"). Enter and Space open it all the same.
          <div
            key={c.key}
            data-key={c.key}
            role="button"
            tabIndex={0}
            className={`card${c.here ? "" : " missing"}${c.idle ? " idle" : ""}${active ? " working" : ""}${selecting ? " selecting" : ""}${on ? " picked" : ""}${drag?.key === c.key ? " dragging" : ""}${dropSide}`}
            onClick={(e) => clickCard(e, c)}
            onKeyDown={(e) => openOnKey(e, c.key)}
            onContextMenu={(e) => openMenu(e, c)}
            onPointerDown={(e) => pressCard(e, c)}
            onDragStart={(e) => e.preventDefault()}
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
              {c.here ? (
                <div className="card-sub">
                  {dot(c)}
                  {g && (fixable(g) || !savesKnown(g)) && (
                    <span className="card-attention" title={fixable(g) ? t.library.needsAttention : t.library.savesUnknown}>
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
              ) : (
                // Only in the cloud: which platform's saves, where they were last played and when.
                <div className="card-sub card-cloud">
                  {cloudMark(c)}
                  {lastPlace(c).device && <DeviceChip name={lastPlace(c).device!} />}
                  {act ?? <span className="card-time muted">{lastPlace(c).at && <When at={lastPlace(c).at} />}</span>}
                </div>
              )}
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
      ? (g.platform ?? g.adapterName ?? (g.byLudusavi ? t.library.ludusavi : t.library.custom))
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
                  {/* One line: the category, what the game runs on, how many versions; each its own piece, cut off with the whole on hover. */}
                  <span className="cell-sub">
                    <CategoryTag category={categoryOf.get(c.key)!} />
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
              {/* Only in the cloud: where and when it was last played instead. */}
              <span className="cell-facts">
                {g ? (
                  <>
                    {!c.idle ? <When at={g.lastSyncAt} /> : "—"}
                    {!c.idle && g.lastSyncedDevice && <DeviceChip name={g.lastSyncedDevice} here={g.lastSyncedDevice === overview.deviceName} />}
                  </>
                ) : (
                  <>
                    <When at={lastPlace(c).at} />
                    {lastPlace(c).device && <DeviceChip name={lastPlace(c).device!} />}
                  </>
                )}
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
      <header className="page-head lib-head">
        <div className="head-title">
          <h1>{t.library.title}</h1>
          <div className="page-sub-row">
            <span className="muted">{t.library.subtitle(allCards.length)}</span>
            {statusesReady && overview.cloud.kind !== "none" && !overview.paused && !overview.cloud.error && allCards.length > 0 && waiting.size === 0 && differing.length === 0 && (
              <span className="vault-safe" title={`${t.library.allSafe} · ${t.library.allSafeReady}`}>
                <Icon name="shield" size={13} />
                <span className="vault-safe-text">
                  {t.library.allSafe}
                  <span className="vault-safe-more"> · {t.library.allSafeReady}</span>
                </span>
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
            // 「全部同步」, with 「重新检查」 and pausing behind its ▾.
            <span className="split-btn">
              <Button icon="sync" onClick={syncEverything} disabled={!!busy || syncingAll} title={t.policy.syncAllTitle}>
                {t.policy.syncAll}
                {statusesReady && differing.length > 0 && !differBanner && <span className="btn-count">{differing.length}</span>}
              </Button>
              <Menu
                title={t.library.syncMore}
                className="btn btn-secondary split-more"
                items={[
                  { label: t.library.recheck, icon: "sync", title: t.library.recheckTitle, onClick: onRecheck },
                  {
                    label: overview.paused ? t.library.resume : t.library.pause,
                    icon: overview.paused ? "play" : "clock",
                    title: t.library.pausedHint,
                    divider: true,
                    onClick: () => api.setSyncPaused(!overview.paused).then(() => onChanged([]), (e) => ui.toast(errorText(e), "bad")),
                  },
                ]}
              >
                <Icon name="down" size={15} />
              </Menu>
            </span>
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
          <Button small kind="primary" onClick={() => onSettings()}>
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
          <Button small onClick={() => onSettings()}>
            {t.library.openSettings}
          </Button>
        </div>
      )}

      <SwitchInboxLine />
      <HandheldLine />
      {batch?.running && !showBatch ? (
        <ImportLine keys={batch.list.map((x) => x.game.key)} onOpen={() => setShowBatch(true)} />
      ) : (
        fresh.length > 0 && !batch?.running && <CloudFoundLine count={fresh.length} onReview={() => setListing(fresh)} onDismiss={dismissFresh} />
      )}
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

      {allCards.length > 0 && (
        <div className="lib-bar">
          <div className="lib-tools">
            <CollectionsMenu
              overview={overview}
              cols={cols}
              counts={colCounts}
              onPick={pickCollection}
              onPlugin={(decky) => (decky ? onSettings("handheld") : onSettings("steam", "settings-steam-plugin"))}
            />
            {platformFilter && <PlatformFilter list={categories} active={active} total={sorted.length} onPick={setFilterSaved} />}
            {sorted.length > 1 && <SortMenu value={sortBy} onPick={setSortSaved} />}
          </div>
          <div className="chips source-chips">
            {(waiting.size > 0 || favChip || colChips.length > 0) && (
              <button
                className={`chip${!pendingOn && !favOn && !colOn ? " on" : ""}`}
                onClick={() => (setPendingSaved(false), setFavSaved(false), setColSaved(null))}
                aria-pressed={!pendingOn && !favOn && !colOn}
              >
                {t.source.all}
                <span className="chip-count">{sorted.length}</span>
              </button>
            )}
            {waiting.size > 0 && (
              <button className={`chip chip-pending${pendingOn ? " on" : ""}`} onClick={() => setPendingSaved(!pendingOn)} title={t.hub.pendingTitle} aria-pressed={pendingOn}>
                <i className="chip-dot" />
                {t.hub.pending}
                <span className="chip-count">{waiting.size}</span>
              </button>
            )}
            {/* 「收藏」 and the user's collections; a card dropped on one goes into it. */}
            {(favChip || (!!drag && !colView.favorite.hidden)) && (
              <button
                data-col="★"
                className={`chip chip-fav${favOn ? " on" : ""}${drag?.over?.kind === "col" && drag.over.name === "★" ? " drop-over" : ""}`}
                onClick={() => setFavSaved(!favOn)}
                onContextMenu={(e) => {
                  e.preventDefault();
                  setMenu({ at: menuAt(e), items: collectionMenu("favorite", t.library.favorites, colView.favorite) });
                }}
                title={t.collections.favoriteTitle}
                aria-pressed={favOn}
              >
                <Icon name="star" size={13} />
                {t.library.favorites}
                <span className="chip-count">{favCount}</span>
              </button>
            )}
            {colChips.map((x) => (
              <button
                key={x.name}
                data-col={x.name}
                className={`chip chip-col${colOn === x.name ? " on" : ""}${drag?.over?.kind === "col" && drag.over.name === x.name ? " drop-over" : ""}`}
                onClick={() => setColSaved(colOn === x.name ? null : x.name)}
                onContextMenu={(e) => {
                  e.preventDefault();
                  setMenu({ at: menuAt(e), items: collectionMenu(colTag(x.name), x.name, x) });
                }}
                title={t.collections.chipTitle}
                aria-pressed={colOn === x.name}
              >
                <Icon name="bookmark" size={13} />
                <span className="chip-name">{x.name}</span>
                <span className="chip-count">{x.n}</span>
              </button>
            ))}
            {/* While a card is dragged: drop it here for a new collection, named after the drop. */}
            {drag && (
              <span data-col="+" className={`chip chip-col chip-new${drag.over?.kind === "new" ? " drop-over" : ""}`}>
                <Icon name="plus" size={13} />
                {t.collections.newChip}
              </span>
            )}
          </div>
        </div>
      )}

      <div ref={gridRef} className="lib-cards">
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
      ) : colOn && !colCounts.get(colTag(colOn)) ? (
        <Empty icon="bookmark" title={t.collections.emptyTitle(colOn)}>
          <p className="muted">{t.collections.emptyText}</p>
          <Button icon="select" onClick={() => startFilling(colOn)}>
            {t.collections.choose}
          </Button>
        </Empty>
      ) : grouped || active ? (
        sections.map((entry) => {
          const emus = entry.group.kind === "emulator" ? emulatorsOf(entry) : [];
          return (
            <section key={entry.group.id} className="lib-group">
              <GroupHead entry={entry} busy={busy} onRun={runGroup} onManage={emus.length ? () => setManaging(emus) : undefined} />
              {renderList(entry.games)}
            </section>
          );
        })
      ) : (
        renderList(cards, true)
      )}
      </div>
      {managing && (
        <EmulatorPanel
          views={managing}
          onClose={() => setManaging(null)}
          onChanged={async (keys) => {
            const l = await api.emulatorList().catch(() => [] as EmulatorView[]);
            setEmulators(l);
            // The drawer shows its emulators as they are now; it closes when they are gone.
            setManaging((cur) => {
              const next = l.filter((v) => cur?.some((c) => c.entry.id === v.entry.id));
              return next.length ? next : null;
            });
            await onChanged(keys);
          }}
        />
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
          {filling ? (
            <Button small kind="primary" icon="bookmark" disabled={chosen.length === 0} onClick={() => void fill(filling)}>
              {t.collections.addTo(filling)}
            </Button>
          ) : (
            <SelectionActions
              chosen={chosen}
              busy={!!busy}
              onRun={(mode) => runCards({ id: "selection", label: t.library.selection }, chosen, mode)}
              onShelve={(tag, on) => shelve(chosen, tag, on)}
              onCollect={() => setCollecting(chosen.map((c) => c.key))}
              onDelete={() => removeCloud(chosen)}
            />
          )}
        </BulkBar>
      )}
      {menu && <ContextMenu at={menu.at} items={menu.items} onClose={() => setMenu(null)} />}
      {collecting && collectingCards.length > 0 && (
        <CollectionsDialog
          title={collectingCards.length === 1 ? t.collections.titleOne(collectingCards[0].name) : t.collections.titleMany(collectingCards.length)}
          favorite={onOf(collectingCards.map((c) => c.favorite))}
          view={colView}
          inside={(name) => onOf(collectingCards.map((c) => c.collections.includes(name)))}
          onSet={(tag, on) => shelve(collectingCards, tag, on)}
          onClose={() => setCollecting(null)}
        />
      )}
      {drag && <DragGhost card={allCards.find((c) => c.key === drag.key)} x={drag.x} y={drag.y} />}
      {(listing || (showBatch && batch)) && (
        <CloudImportDialog
          matches={listing ?? []}
          running={listing ? null : (batch?.list ?? [])}
          onImport={(chosen) => void importMany(chosen)}
          onOpen={(key) => {
            setShowBatch(false);
            if (!batch?.running) dropBatch();
            onOpen(key);
          }}
          onClose={() => {
            dismissFresh();
            if (listing) return setListing(null);
            // Coming still: they go on, and a line in the library says how far.
            setShowBatch(false);
            if (!batch?.running) dropBatch();
          }}
        />
      )}
      {reportKey && <ReportDialog kind="misdetected" gameKey={reportKey} onClose={() => setReportKey(null)} />}
      {toSteam && (
        <Modal title={t.game.addSteamTitle(toSteam.name)} onClose={() => setToSteam(null)}>
          <AddToSteam
            games={[{ key: toSteam.key, name: toSteam.name }]}
            onCancel={() => setToSteam(null)}
            onDone={async (keys) => {
              setToSteam(null);
              await onChanged(keys);
            }}
          />
        </Modal>
      )}
      {artGame && (
        // A Drawer: each pick applies at once, and the card beside it shows the new cover.
        <Drawer title={t.game.artTitle(artGame.name)} onClose={() => setArtKey(null)} width={640}>
          <ArtPicker gameKey={artGame.key} name={artGame.name} current={artGame.art} deviceName={overview.deviceName} sgdb={artGame.artGame} onApplied={() => void onChanged([])} />
        </Drawer>
      )}
    </div>
  );
}

/** What can be done to the cards chosen in the library: sync and back up their versions here, put them on a shelf or take them off. */
function SelectionActions({
  chosen,
  busy,
  onRun,
  onShelve,
  onCollect,
  onDelete,
}: {
  chosen: Card[];
  busy: boolean;
  onRun: (mode: "sync" | "backup") => Promise<void>;
  onShelve: (tag: Shelf, on: boolean) => Promise<void>;
  /** 「收藏夹…」 for the cards chosen. */
  onCollect: () => void;
  /** 「删除…」: the grey ones chosen, into 「最近删除」. */
  onDelete: () => Promise<void>;
}) {
  const t = useT();
  const none = chosen.length === 0;
  // Syncing and backing up are for saves on this PC.
  const away = !none && localGames(chosen).length === 0;
  const fav = !none && chosen.every((c) => c.favorite);
  // Deleting is for games only the cloud has.
  const grey = chosen.filter((c) => !c.here).length;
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
      <Button small icon="bookmark" disabled={none} onClick={onCollect}>
        {t.collections.menu}…
      </Button>
      <Button small kind="danger" icon="trash" disabled={grey === 0 || busy} title={grey === 0 ? t.library.deleteNone : t.library.deleteHint} onClick={onDelete}>
        {t.library.delete}…
      </Button>
    </>
  );
}

/** What follows the pointer while a card is dragged: its cover and name, small. */
function DragGhost({ card, x, y }: { card: Card | undefined; x: number; y: number }) {
  if (!card) return null;
  return (
    <div className="drag-ghost" style={{ transform: `translate(${x + 12}px, ${y + 12}px)` }} aria-hidden>
      <span className="sync-thumb">
        <Cover name={card.name} cover={artOf(card.main).cover} />
      </span>
      <span className="drag-ghost-name">{card.name}</span>
    </div>
  );
}
