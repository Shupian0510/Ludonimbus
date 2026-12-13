// 「存档转换」 (docs/ui-design.md, section 3): saves from one version of a game
// into another — most often another store's or the Switch's into the Steam
// version — without adding either to the library. The games with two or
// more versions whose saves can go from one to the other (in the library, in
// the cloud, a Switch player's, installed here and not added) are listed;
// open one, pick where the saves come from and where they go, and the
// migration screen (Migrate.tsx) shows each file's way and writes. Versions
// whose saves are the very same files (the Switch's own and Ryujinx's or
// Eden's) need no converting: the game page takes them as they are. A pair
// in two formats can sync by itself once it was converted here
// (SyncRow.tsx). 「自选两个版本」 above them takes any two versions, also
// games the scan finds that aren't in the library (as 「添加游戏」 finds
// them), for a game the list doesn't have. What
// the target had is kept first: in the cloud for a game in the library, on
// this PC for one outside it. Below: the conversions into games outside the
// library, each of which can be taken back.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import "../convert.css";
import { api, errorText, type Found, type KeptConversion, type OtherInstall, type Overview, type PlayerSaves, type SaveFormat, type SnapshotSummary } from "../api";
import { quickScan } from "../cloudImport";
import { currentLang, msg, useT } from "../i18n";
import { mergeFound, scanLudusaviOnce } from "./addScan";
import { cardsOf, Cover } from "./Library";
import { MigrateDialog, type MigrateFrom } from "./Migrate";
import { type Member, membersOf, storeName, variantLabel } from "./SaveLibrary";
import { CONSOLE_LOGO, DeviceChip, When } from "./kit";
import { Button, Empty, focusAnchor, Hint, Icon, Skeleton, Spinner, useDropdown, useUi } from "./ui";

/** One version of a game on this page: in the library (here or only in the cloud), a player's of a Switch, installed here and not added, or found here by the scan. */
export interface Version {
  id: string;
  /** The game's name: 「自选两个版本」 lists the versions of every game. */
  name: string;
  label: string;
  logo: string | null;
  /** On this PC: its saves now can be read, and it can be written into. */
  here: boolean;
  /** Its saves (`scope` empty: not known, a game the scan found). */
  format: SaveFormat;
  member?: Member;
  player?: PlayerSaves;
  install?: OtherInstall;
  found?: Found;
}

export interface Group {
  key: string;
  name: string;
  cover: string | null;
  versions: Version[];
}

const memberVersion = (m: Member): Version => ({
  id: `m:${m.key}`,
  name: m.name,
  label: variantLabel(m),
  logo: m.source.logo,
  here: !!m.game,
  format: (m.game ?? m.cloud)!.format,
  member: m,
});
/** The saves of a Switch's player: in the cloud, on a line no game in the library follows. */
const playerVersion = (p: PlayerSaves): Version => ({ id: `p:${p.key}`, name: p.name, label: p.player, logo: CONSOLE_LOGO, here: false, format: p.format, player: p });
const installVersion = (i: OtherInstall): Version => ({ id: `i:${i.id}`, name: i.name, label: storeName(i), logo: i.logo, here: true, format: i.format, install: i });
const UNKNOWN: SaveFormat = { kind: null, scope: "", rule: null, files: null };
const foundVersion = (f: Found): Version => ({
  id: `s:${f.id}`,
  name: f.name,
  // Its emulator, its rule (a port's rule is named after the game: said as a port), Steam for a shortcut.
  label: f.emulator ?? (f.adapterName && f.adapterName !== f.name ? f.adapterName : f.adapter ? msg().source.kinds.recomp : f.source === "steam" ? "Steam" : msg().source.kinds.pc),
  logo: f.logo ?? null,
  here: true,
  format: UNKNOWN,
  found: f,
});

/** A game the scan found, for the migration screen: an install outside the library whose request sends what the scan found (`found`). */
const FOUND = "found:";
const asInstall = (v: Version): OtherInstall | null =>
  v.install ?? (v.found ? { id: `${FOUND}${v.found.id}`, name: v.name, store: "", storeName: v.label, logo: v.logo, same: false, family: null, group: v.id, format: v.format } : null);

/** What names a version that is only in the cloud: its newest save there is what is taken from it. */
export const cloudKey = (v: Version | undefined) => v?.player?.key ?? (v?.member && !v.member.game ? v.member.key : undefined);

/** Where a version's saves are, in a word. */
export const whereOf = (v: Version, c: ReturnType<typeof useT>["convert"]) => (v.install || v.found ? c.notAdded : v.here ? c.here : c.inCloud);

/** One reads the other's saves: they have one format, or follow a rule both follow (`SaveFormat`). A game's Wii U and Switch versions, say, don't. */
const shareFormat = (a: Version, b: Version) => !!a.format.scope && (a.format.scope === b.format.scope || (!!a.format.rule && a.format.rule === b.format.rule));

/** The saves of one are the very files the other uses (the Switch's own and Ryujinx's or Eden's): nothing to convert, the game page takes them as they are. */
const sameFiles = (a: Version, b: Version) => !!a.format.files && a.format.files === b.format.files;

/** Converting one's saves into the other is a thing to do here: they read each other's saves, and aren't the same files. */
export const fits = (a: Version, b: Version) => a.id !== b.id && shareFormat(a, b) && !sameFiles(a, b);

/** The versions that can give their saves to a version on this PC, or take another's: the others are no way to convert. */
const convertible = (all: Version[]) => all.filter((v) => all.some((w) => fits(v, w) && (v.here || w.here)));

/** Where saves go by default (one that takes `from`'s, when given): a version installed here and not added (most often Steam's), else one in the library on this PC. */
export function defaultTarget(g: Group, from?: Version): Version | undefined {
  const ok = g.versions.filter((v) => v.here && (!from || fits(from, v)));
  const outside = ok.filter((v) => v.install);
  return outside.find((v) => v.install?.store === "steam") ?? outside[0] ?? ok.find((v) => v.member?.game?.store) ?? ok[0];
}

/** Where they come from by default: of the versions whose saves the target takes, the one played last (the cloud's count by their time there). */
export function defaultSource(g: Group, target: Version | undefined): Version | undefined {
  const played = (v: Version) => {
    const at = v.member ? (v.member.game ?? v.member.cloud)?.lastPlayed?.at : null;
    return at ? Date.parse(at) : 0;
  };
  return g.versions.filter((v) => !target || fits(v, target)).sort((a, b) => played(b) - played(a))[0];
}

/** The game and the version of it with this key. */
export function findVersion(groups: Group[] | null, key: string | undefined): [Group?, Version?] {
  for (const g of key ? (groups ?? []) : []) {
    const v = g.versions.find((x) => x.member?.key === key);
    if (v) return [g, v];
  }
  return [];
}

/** The version of `g` a mark of the 「同步」 row stands for (`SyncVersion.id`: a player's line on the Switch, else the kind of install and its files). */
export function versionOfMark(g: Group, id: string | undefined): Version | undefined {
  if (!id) return undefined;
  const kind = id.split("/")[0];
  return g.versions.find((v) => v.player?.version === id) ?? g.versions.find((v) => !v.player && v.format.kind === kind);
}

/**
 * The games whose saves can go from one version to another: each card's
 * versions, its players' on a Switch, and the installs here outside the
 * library of the same game, then games not in the library at all with two
 * installs that share an id.
 */
function convertGroups(overview: Overview, installs: OtherInstall[], players: PlayerSaves[]): Group[] {
  const out: Group[] = [];
  for (const card of cardsOf(overview)) {
    const fam = card.main.family;
    const outside = installs.filter((i) => i.family === fam);
    const playing = players.filter((p) => p.family === fam);
    // The game that stands for the Switch has no saves of its own beside its players'.
    const stands = new Set(playing.map((p) => p.insteadOf));
    // Saves only in the cloud from a kind of install this PC has (Steam's,
    // Cemu's…) are that version's own: they come back with 「导入」 or
    // 「从云端恢复」, nothing to convert.
    const kindsHere = new Set([...outside.map((i) => i.format.kind), ...card.members.map((m) => m.game?.format.kind)].filter((k): k is string => !!k));
    const members = card.members.filter((m) => m.game || (!stands.has(m.key) && !(m.cloud?.format.kind && kindsHere.has(m.cloud.format.kind))));
    const versions = convertible([...members.map(memberVersion), ...playing.map(playerVersion), ...outside.map(installVersion)]);
    if (versions.length >= 2) out.push({ key: `f:${fam}`, name: card.name, cover: (card.main.game ?? card.main.cloud)?.art.cover ?? null, versions });
  }
  // Versions of a game that isn't in the library at all: installs that share an id.
  const loose = new Map<string, OtherInstall[]>();
  for (const i of installs.filter((x) => !x.family)) loose.set(i.group, [...(loose.get(i.group) ?? []), i]);
  for (const [group, list] of loose) {
    const versions = convertible(list.map(installVersion));
    if (versions.length >= 2) out.push({ key: `g:${group}`, name: list[0].name, cover: null, versions });
  }
  const lang = currentLang();
  return out.sort((a, b) => a.name.localeCompare(b.name, lang));
}

/** The players' saves are asked of the cloud: the games are listed without them when it takes longer than this. */
const PLAYERS_WAIT = 4000;

/**
 * The games 「存档转换」 lists, here and on the big screen, with the installs
 * and the players they are made of; null while they are looked for. `load`
 * looks for the installs again. `other`: the mark that led here
 * ({@link versionOfMark}). When that is a player, the games wait for the
 * players however long it takes: another version picked as the source in
 * their place would be converted by mistake.
 */
export function useConvertible(overview: Overview, other?: string) {
  const [installs, setInstalls] = useState<OtherInstall[] | null>(null);
  const [players, setPlayers] = useState<PlayerSaves[] | null>(null);
  const [late, setLate] = useState(false);
  const load = useCallback(() => {
    api.otherInstalls(null).then(setInstalls, () => setInstalls([]));
  }, []);
  useEffect(load, [load, overview.games.length]);
  useEffect(() => {
    let live = true;
    const timer = window.setTimeout(() => setLate(true), PLAYERS_WAIT);
    api.playerSaves().then(
      (p) => live && setPlayers(p),
      () => live && setPlayers((p) => p ?? []),
    );
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
  }, [overview.games.length]);
  const groups = useMemo(() => {
    if (!installs || !(players || late)) return null;
    const all = convertGroups(overview, installs, players ?? []);
    return players || !other || all.some((g) => versionOfMark(g, other)) ? all : null;
  }, [installs, players, late, overview, other]);
  return { groups, installs, players, load };
}

/** A version as a choice: its logo or name, where its saves are. */
function Choice({ v, on, onPick, snap, disabled }: { v: Version; on: boolean; onPick: () => void; snap?: SnapshotSummary | null; disabled?: boolean }) {
  const t = useT();
  const c = t.convert;
  return (
    <button type="button" role="radio" aria-checked={on} className={`chip cv-choice${on ? " on" : ""}`} onClick={onPick} disabled={disabled}>
      {v.logo && <img className="src-logo" src={v.logo} alt="" width={15} height={15} />}
      <b>{v.label}</b>
      <span className="cv-where">
        {whereOf(v, c)}
        {snap && (
          <>
            {" · "}
            <When at={snap.createdAt} />
          </>
        )}
      </span>
    </button>
  );
}

/** A version on one line: its platform's logo, the game's name, which version it is. */
function VersionLine({ v }: { v: Version }) {
  return (
    <span className="cv-line">
      {v.logo ? <img className="src-logo" src={v.logo} alt="" width={15} height={15} /> : <Icon name="gamepad" size={15} />}
      <span className="cv-line-name">{v.name}</span>
      <span className="cv-where">{v.label}</span>
    </span>
  );
}

/**
 * A version of any game, picked from a list with a search (「自选两个版本」):
 * the ones on this PC in the library, the ones installed here or found by
 * the scan and not added, the ones only in the cloud. `scanning`: the scan
 * is still looking.
 */
function VersionSelect({ label, value, options, onPick, scanning }: { label: string; value: Version | undefined; options: Version[]; onPick: (v: Version) => void; scanning: boolean }) {
  const t = useT();
  const c = t.convert;
  const { open, setOpen, ref } = useDropdown();
  const [query, setQuery] = useState("");
  const button = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const q = query.trim().toLowerCase();
  const shown = options.filter((v) => !q || v.name.toLowerCase().includes(q) || v.label.toLowerCase().includes(q));
  const sections: Array<[string, Version[]]> = [
    [c.here, shown.filter((v) => v.here && v.member)],
    [c.notAdded, shown.filter((v) => v.install || v.found)],
    [c.inCloud, shown.filter((v) => !v.here)],
  ];
  // Closed by `Esc` or a click outside: the keyboard goes back to the button
  // when it was in the list (which is gone now).
  const wasOpen = useRef(false);
  useEffect(() => {
    if (wasOpen.current && !open && (!document.activeElement || document.activeElement === document.body)) button.current?.focus({ preventScroll: true });
    wasOpen.current = open;
    if (!open) setQuery("");
  }, [open]);
  const pick = (v: Version) => {
    onPick(v);
    setOpen(false);
  };
  // Arrow keys: from the search into the list, and through it.
  const arrows = (e: React.KeyboardEvent) => {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    const all = [...(list.current?.querySelectorAll<HTMLButtonElement>("button") ?? [])];
    const i = all.indexOf(document.activeElement as HTMLButtonElement);
    const next = i < 0 ? (e.key === "ArrowDown" ? 0 : all.length - 1) : Math.min(all.length - 1, Math.max(0, i + (e.key === "ArrowDown" ? 1 : -1)));
    all[next]?.focus();
  };
  return (
    <div className="view-menu cv-select" ref={ref}>
      <button
        ref={button}
        type="button"
        className={`cv-select-btn${open ? " open" : ""}`}
        onClick={() => setOpen(!open)}
        aria-expanded={open}
        aria-label={`${label}: ${value ? `${value.name} · ${value.label}` : c.pick}`}
      >
        {value ? <VersionLine v={value} /> : <span className="cv-select-none">{c.pick}</span>}
        <Icon name="down" size={14} />
      </button>
      {open && (
        <div className="popover cv-pop" onKeyDown={arrows}>
          <div className="search">
            <Icon name="search" size={15} />
            <input autoFocus placeholder={c.search} value={query} onChange={(e) => setQuery(e.target.value)} onKeyDown={(e) => e.key === "Enter" && shown.length === 1 && pick(shown[0])} />
          </div>
          <div className="cv-pop-list" ref={list} role="group" aria-label={label}>
            {sections.map(
              ([name, items]) =>
                items.length > 0 && (
                  <div key={name} className="plat-kind" role="group" aria-label={name}>
                    <span className="plat-kind-label">{name}</span>
                    {items.map((v) => (
                      <button key={v.id} type="button" aria-pressed={v.id === value?.id} className={`plat-item${v.id === value?.id ? " on" : ""}`} onClick={() => pick(v)}>
                        <VersionLine v={v} />
                      </button>
                    ))}
                  </div>
                ),
            )}
            {shown.length === 0 && !scanning && <p className="muted small cv-pop-none">{c.noMatch}</p>}
            {scanning && (
              <p className="muted small cv-pop-none">
                <Spinner /> {c.scanning}
              </p>
            )}
          </div>
        </div>
      )}
    </div>
  );
}

/**
 * `into`: opened from this version's page, where its 「同步」 row leads here
 * from the mark of another version (`other`, see {@link versionOfMark}), to
 * bring that one's progress into it. Done, the page opens again.
 */
export function Convert({ overview, into, other, onChanged, onOpen }: { overview: Overview; into?: string; other?: string; onChanged: (keys: string[]) => Promise<void>; onOpen: (key: string) => void }) {
  const t = useT();
  const c = t.convert;
  const ui = useUi();
  const { groups, installs, players, load: loadInstalls } = useConvertible(overview, other);
  const [kept, setKept] = useState<KeptConversion[]>([]);
  const [query, setQuery] = useState("");
  const [open, setOpen] = useState<string | null>(null);
  const [fromId, setFromId] = useState<string | null>(null);
  const [toId, setToId] = useState<string | null>(null);
  // 「自选两个版本」: open, and the two versions picked.
  const [freeOpen, setFreeOpen] = useState(false);
  const [freeFromId, setFreeFromId] = useState<string | null>(null);
  const [freeToId, setFreeToId] = useState<string | null>(null);
  // What the scan finds on this PC, as 「添加游戏」 does: looked for once
  // 「自选两个版本」 opens (the quick scan, then Ludusavi's).
  const [scanned, setScanned] = useState<{ found: Found[]; done: boolean } | null>(null);
  // The newest save in the cloud of each version only there (what is read from it).
  const [latest, setLatest] = useState<Record<string, SnapshotSummary | null>>({});
  const [dialog, setDialog] = useState<{ from: MigrateFrom; target?: string; targetInstall?: string; outside: OtherInstall[]; found: Record<string, Found> } | null>(null);

  const loadKept = useCallback(() => {
    api.keptConversions().then(setKept, () => setKept([]));
  }, []);
  useEffect(loadKept, [loadKept, overview.games.length]);
  useEffect(() => {
    if (!freeOpen || scanned) return;
    let live = true;
    setScanned({ found: [], done: false });
    quickScan().then(
      async (quick) => {
        if (!live) return;
        setScanned({ found: mergeFound([quick], []), done: false });
        const ludusavi = await scanLudusaviOnce().catch(() => [] as Found[]);
        if (live) setScanned({ found: mergeFound([quick], ludusavi), done: true });
      },
      () => live && setScanned({ found: [], done: true }),
    );
    return () => void (live = false);
  }, [freeOpen]);

  // Every version there is, of any game, for 「自选两个版本」: the library's,
  // a Switch's players', the installs outside it, and what else the scan
  // finds whose saves are known (an emulator's games, Steam shortcuts, games
  // Ludusavi's database knows), as 「添加游戏」 lists them.
  const everything = useMemo(() => {
    const lang = currentLang();
    const library = new Set(overview.games.map((g) => g.key));
    const outside = new Set((installs ?? []).map((i) => i.id));
    const found = (scanned?.found ?? []).filter(
      (f) =>
        !f.notInstalled &&
        !f.registryOnly &&
        !f.storeGame &&
        f.storeAppid == null &&
        !(f.addedKey && library.has(f.addedKey)) &&
        !outside.has(f.id) &&
        // An emulator itself (all its games' saves at once) is no version of a game.
        !f.wholeEmulator &&
        !!(f.adapter || f.ludusaviTitle || f.saves?.length),
    );
    const stands = new Set((players ?? []).map((p) => p.insteadOf));
    const members = membersOf(overview).filter((m) => m.game || !stands.has(m.key));
    const all = [...members.map(memberVersion), ...(players ?? []).map(playerVersion), ...(installs ?? []).map(installVersion), ...found.map(foundVersion)];
    return all.sort((a, b) => a.name.localeCompare(b.name, lang) || a.label.localeCompare(b.label, lang));
  }, [installs, players, overview, scanned]);

  const q = query.trim().toLowerCase();
  const shown = (groups ?? []).filter((g) => !q || g.name.toLowerCase().includes(q));
  const group = shown.find((g) => g.key === open) ?? null;
  const from = group?.versions.find((v) => v.id === fromId);
  const to = group?.versions.find((v) => v.id === toId);
  const freeFrom = everything.find((v) => v.id === freeFromId);
  const freeTo = everything.find((v) => v.id === freeToId);

  /** A version only in the cloud: its newest save read, to take from. */
  const need = (v: Version) => {
    const key = cloudKey(v);
    if (!key || key in latest) return;
    api.newestToConvert(key).then(
      (s) => setLatest((o) => ({ ...o, [key]: s })),
      () => setLatest((o) => ({ ...o, [key]: null })),
    );
  };

  /** Open a game: another version's saves (`source`'s, when they can go there) into `target` (by default the one here, Steam's first), and the cloud's newest saves read. */
  const openGroup = (g: Group, target = defaultTarget(g), source?: Version) => {
    if (open === g.key) return setOpen(null);
    setOpen(g.key);
    setToId(target?.id ?? null);
    setFromId((source && target && fits(source, target) ? source : defaultSource(g, target))?.id ?? null);
    g.versions.forEach(need);
  };

  // Opened from a version's page: on its game, once the list is read.
  const wanted = useRef(into);
  useEffect(() => {
    // Versions that were listed later than the game was opened.
    groups?.find((x) => x.key === open)?.versions.forEach(need);
    const [g, v] = findVersion(groups, wanted.current);
    if (!g) return;
    wanted.current = undefined;
    openGroup(g, v, versionOfMark(g, other));
    requestAnimationFrame(() => document.getElementById(`cv-${g.key}`)?.scrollIntoView({ block: "center" }));
  }, [groups]);

  const fromSnap = (v: Version | undefined) => latest[cloudKey(v) ?? ""];
  /** A version only in the cloud can be read once its newest save is known. */
  const readable = (v: Version) => v.here || !!fromSnap(v);

  /**
   * Both rows list every version (「到」: the ones on this PC). Picking in one
   * row the version the other has turns the way round, so a game with two
   * versions here goes either way (Xbox → Steam, Steam → Xbox). A version
   * the one picked can't give saves to (or take them from) gives way to one
   * that can.
   */
  const pickFrom = (g: Group, id: string) => {
    const v = g.versions.find((x) => x.id === id);
    if (!v) return;
    let target = id === toId ? g.versions.find((x) => x.id === fromId && x.here) : g.versions.find((x) => x.id === toId);
    if (!target || !fits(v, target)) target = defaultTarget(g, v);
    setFromId(id);
    setToId(target?.id ?? null);
  };
  const pickTo = (g: Group, id: string) => {
    const v = g.versions.find((x) => x.id === id);
    if (!v) return;
    let source = id === fromId ? g.versions.find((x) => x.id === toId) : g.versions.find((x) => x.id === fromId);
    if (!source || !fits(source, v)) source = defaultSource(g, v);
    setToId(id);
    setFromId(source?.id ?? null);
  };
  /** 「对调」: from becomes to, when the one it came from is on this PC and the other can be read. */
  const canSwap = !!from && !!to && from.here && readable(to);
  const swap = () => {
    if (!canSwap) return;
    setFromId(to!.id);
    setToId(from!.id);
  };

  /** 「自选两个版本」: the picked version leaves the other side. */
  const pickFreeFrom = (v: Version) => {
    setFreeFromId(v.id);
    if (v.id === freeToId) setFreeToId(null);
    need(v);
  };
  const pickFreeTo = (v: Version) => {
    setFreeToId(v.id);
    if (v.id === freeFromId) setFreeFromId(null);
  };
  const canFreeSwap = !!freeFrom && !!freeTo && freeFrom.here && readable(freeTo);
  const freeSwap = () => {
    if (!canFreeSwap) return;
    setFreeFromId(freeTo!.id);
    setFreeToId(freeFrom!.id);
  };
  // What the two are, when both are known: the same files (simply
  // replaced), or two formats and no rule (the migration screen says what
  // can't go).
  const known = !!freeFrom?.format.scope && !!freeTo?.format.scope;
  const freeNote = !freeFrom || !freeTo || !known ? "keep" : sameFiles(freeFrom, freeTo) ? "same" : shareFormat(freeFrom, freeTo) ? "keep" : "other";

  /** The migration screen from `source` to `target`; `others`: the versions outside the library it may offer instead. */
  const begin = (source: Version, target: Version, others: Version[]) => {
    const snap = fromSnap(source);
    const outside = others.flatMap((v) => asInstall(v) ?? []);
    const found = Object.fromEntries(others.flatMap((v) => (v.found ? [[`${FOUND}${v.found.id}`, v.found] as const] : [])));
    const from = asInstall(source);
    const f: MigrateFrom = from
      ? { key: "", snapshot: null, install: from.id }
      : { key: source.player?.key ?? source.member!.key, snapshot: snap ?? null, mark: source.player && { label: source.label, logo: source.logo } };
    setDialog({ from: f, target: target.member?.key, targetInstall: asInstall(target)?.id, outside, found });
  };
  const start = () => {
    if (group && from && to) begin(from, to, group.versions);
  };
  const startFree = () => {
    if (freeFrom && freeTo) begin(freeFrom, freeTo, [freeFrom, freeTo]);
  };

  const undo = async (k: KeptConversion) => {
    const ok = await ui.confirm({ title: c.undoTitle(k.name), text: c.undoText, confirm: c.undo, danger: true, anchor: focusAnchor() });
    if (!ok) return;
    try {
      const name = await api.undoConversion(k.id);
      ui.toast(msg().convert.undoDone(name), "ok");
      loadKept();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  return (
    <div className="page cv">
      <header className="page-head">
        <div>
          <h1>
            {c.title} <Hint text={c.hint} />
          </h1>
          <div className="page-sub-row">
            <span className="muted">{groups ? c.subtitle(groups.length) : t.common.loading}</span>
          </div>
        </div>
        {groups && groups.length > 0 && (
          <div className="head-actions">
            <div className="search">
              <Icon name="search" size={16} />
              <input placeholder={c.search} value={query} onChange={(e) => setQuery(e.target.value)} />
            </div>
          </div>
        )}
      </header>

      {!groups ? (
        <Skeleton count={4} />
      ) : (
        <div className="cv-list">
          <section className={`panel cv-game cv-free${freeOpen ? " open" : ""}`}>
            <button type="button" className="cv-head" onClick={() => setFreeOpen(!freeOpen)} aria-expanded={freeOpen}>
              <span className="sync-thumb cv-free-mark">
                <Icon name="sliders" size={18} />
              </span>
              <span className="cv-name">
                <b>{c.free}</b>
                <span className="muted small">{c.freeSub}</span>
              </span>
              <Icon name={freeOpen ? "down" : "chevron"} size={16} />
            </button>
            {freeOpen && (
              <div className="cv-body">
                <div className="cv-step">
                  <span className="cv-label">{c.from}</span>
                  <VersionSelect label={c.from} value={freeFrom} options={everything} onPick={pickFreeFrom} scanning={!!scanned && !scanned.done} />
                  <button type="button" className="icon-btn cv-swap" onClick={freeSwap} disabled={!canFreeSwap} title={c.swap} aria-label={c.swap}>
                    <Icon name="swap" size={16} />
                  </button>
                </div>
                <div className="cv-step">
                  <span className="cv-label">{c.to}</span>
                  <VersionSelect label={c.to} value={freeTo} options={everything.filter((v) => v.here)} onPick={pickFreeTo} scanning={!!scanned && !scanned.done} />
                </div>
                <div className="cv-foot">
                  <span className={`caption${freeNote === "other" ? " warn" : ""}`}>
                    <Icon name={freeNote === "other" ? "warn" : freeNote === "same" ? "info" : "shield"} size={14} />
                    {freeNote === "other" ? c.otherFormat : freeNote === "same" ? c.sameFiles : c.keepNote}
                  </span>
                  <Button kind="primary" icon="transfer" disabled={!freeFrom || !freeTo || !readable(freeFrom)} onClick={startFree}>
                    {c.go}
                  </Button>
                </div>
              </div>
            )}
          </section>

          {groups.length === 0 && (
            <Empty icon="transfer" title={c.emptyTitle}>
              <p className="muted">{c.emptyText}</p>
            </Empty>
          )}
          {shown.map((g) => {
            const isOpen = g.key === open;
            return (
              <section key={g.key} id={`cv-${g.key}`} className={`panel cv-game${isOpen ? " open" : ""}`}>
                <button type="button" className="cv-head" onClick={() => openGroup(g)} aria-expanded={isOpen}>
                  <span className="sync-thumb">
                    <Cover name={g.name} cover={g.cover} />
                  </span>
                  <span className="cv-name">
                    <b title={g.name}>{g.name}</b>
                    <span className="cv-marks">
                      {g.versions.map((v) => (
                        <span key={v.id} className={`mark${v.here ? "" : " off"}`} title={`${v.label} · ${whereOf(v, c)}`}>
                          {v.logo ? <img className="src-logo" src={v.logo} alt="" width={14} height={14} /> : v.label}
                        </span>
                      ))}
                    </span>
                  </span>
                  <span className="cv-count muted small">{c.versions(g.versions.length)}</span>
                  <Icon name={isOpen ? "down" : "chevron"} size={16} />
                </button>
                {isOpen && (
                  <div className="cv-body">
                    <div className="cv-step">
                      <span className="cv-label">{c.from}</span>
                      <div className="cv-choices" role="radiogroup" aria-label={c.from}>
                        {g.versions.map((v) => (
                          <Choice key={v.id} v={v} on={v.id === fromId} snap={fromSnap(v)} disabled={!readable(v)} onPick={() => pickFrom(g, v.id)} />
                        ))}
                      </div>
                      <button type="button" className="icon-btn cv-swap" onClick={swap} disabled={!canSwap} title={c.swap} aria-label={c.swap}>
                        <Icon name="swap" size={16} />
                      </button>
                    </div>
                    <div className="cv-step">
                      <span className="cv-label">{c.to}</span>
                      <div className="cv-choices" role="radiogroup" aria-label={c.to}>
                        {g.versions
                          .filter((v) => v.here)
                          .map((v) => (
                            <Choice key={v.id} v={v} on={v.id === toId} onPick={() => pickTo(g, v.id)} />
                          ))}
                      </div>
                    </div>
                    <div className="cv-foot">
                      <span className="caption">
                        <Icon name="shield" size={14} />
                        {c.keepNote}
                      </span>
                      <Button kind="primary" icon="transfer" disabled={!from || !to || !readable(from)} onClick={start}>
                        {c.go}
                      </Button>
                    </div>
                  </div>
                )}
              </section>
            );
          })}
          {groups.length > 0 && shown.length === 0 && <p className="muted small">{c.noMatch}</p>}
        </div>
      )}

      {kept.length > 0 && (
        <section className="cv-recent">
          <h2>
            {c.recent} <Hint text={c.recentHint} />
          </h2>
          {kept.map((k) => (
            <div key={k.id} className={`cv-kept${k.undone ? " undone" : ""}`}>
              <Icon name="transfer" size={15} />
              <span className="cv-kept-name">
                <b>{k.name}</b>
                <span className="muted small">{c.keptFrom(k.from)}</span>
              </span>
              <DeviceChip name={overview.deviceName} here />
              <When at={k.at} />
              {k.undone ? (
                <span className="muted small">{c.undone}</span>
              ) : (
                <Button small icon="restore" onClick={() => undo(k)}>
                  {c.undo}
                </Button>
              )}
            </div>
          ))}
        </section>
      )}

      {dialog && (
        <MigrateDialog
          overview={overview}
          from={dialog.from}
          target={dialog.target}
          targetInstall={dialog.targetInstall}
          outside={dialog.outside}
          found={dialog.found}
          home=""
          onClose={() => setDialog(null)}
          onDone={async (key) => {
            setDialog(null);
            await onChanged([key]);
            // Back to the page it was asked for on, where the two can be synced now.
            if (key === into) onOpen(key);
          }}
          onChanged={async () => {
            await onChanged([]);
          }}
          onConverted={async () => {
            setDialog(null);
            loadKept();
            loadInstalls();
          }}
        />
      )}
    </div>
  );
}
