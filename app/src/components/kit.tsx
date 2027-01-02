// Shared domain vocabulary (docs/ui-design.md):
// Single source of truth for sync states, devices, timestamps, deltas, and save
// comparison cards across all desktop pages and the handheld interface.
import type { ReactNode } from "react";
import { useState, useSyncExternalStore } from "react";
import type { PlatformMark as Mark, SnapshotSummary, Status } from "../api";
import { bytes, dateTime, duration, relTime, statusInfo } from "../format";
import { msg, useT } from "../i18n";
import { Hint, Icon } from "./ui";

export type Tone = "ok" | "info" | "warn" | "bad" | "muted";

/** A sync status's tone, icon, and label (format.ts `statusInfo` keeps the one map). */
export function statusVisual(status: Status): { tone: Tone; icon: string; label: string } {
  return statusInfo(status);
}

/** A state: a coloured indicator dot (and optional icon) paired with its label. */
export function Pill({ tone, icon, children, title }: { tone: Tone; icon?: string; children: ReactNode; title?: string }) {
  return (
    <span className={`pill pill-${tone}`} title={title}>
      {icon ? <Icon name={icon} size={12} /> : <i />}
      {children}
    </span>
  );
}

/** Canonical sync-status pill derived directly from a Status value. */
export function StatusPill({ status, title }: { status: Status; title?: string }) {
  useT();
  const v = statusVisual(status);
  return (
    <Pill tone={v.tone} icon={v.icon} title={title ?? v.label}>
      {v.label}
    </Pill>
  );
}

/** Deterministic archival sleeve tone (0..5) for games without cover artwork. */
export function posterTone(seed: string): number {
  let h = 2166136261;
  for (let i = 0; i < seed.length; i++) {
    h ^= seed.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return Math.abs(h) % 6;
}

/** The mark of a Switch's own saves: they come through Ludonimbus for Switch (overview.rs, `CONSOLE_LOGO`). */
export const CONSOLE_LOGO = "/app-icon-small.svg";

/**
 * What saves were made on: the program's own icon, read from its
 * executable on this device (crates/core/src/logos.rs), and its short name.
 * The name alone when the program isn't here; never a drawn icon.
 */
export function PlatformMark({ mark, label, size = 16, strong }: { mark?: Mark | null; label?: string | null; size?: number; strong?: boolean }) {
  const [failed, setFailed] = useState(false);
  const name = label || mark?.label;
  if (!name) return null;
  return (
    <span className={`pmark${strong ? " strong" : ""}`} title={name}>
      {mark?.logo && !failed && <img className="src-logo" src={mark.logo} alt="" width={size} height={size} onError={() => setFailed(true)} />}
      <span className="pmark-name">{name}</span>
    </span>
  );
}

export type DeviceKind = "desktop" | "laptop" | "handheld" | "deck" | "switch";

const KINDS: DeviceKind[] = ["desktop", "laptop", "handheld", "deck", "switch"];

const known = new Map<string, DeviceKind>(
  (() => {
    try {
      return Object.entries(JSON.parse(localStorage.getItem("ln.deviceKinds") ?? "{}") as Record<string, DeviceKind>);
    } catch {
      return [];
    }
  })(),
);
let knownVersion = 0;
const knownListeners = new Set<() => void>();

export function learnDeviceKinds(list: Array<{ name: string; kind?: string | null }>) {
  let changed = false;
  for (const d of list) {
    const kind = d.kind as DeviceKind;
    if (d.name && KINDS.includes(kind) && known.get(d.name) !== kind) {
      known.set(d.name, kind);
      changed = true;
    }
  }
  if (!changed) return;
  knownVersion++;
  try {
    localStorage.setItem("ln.deviceKinds", JSON.stringify(Object.fromEntries(known)));
  } catch {
    /* only a convenience */
  }
  knownListeners.forEach((l) => l());
}

function useKnownKinds() {
  return useSyncExternalStore(
    (l) => {
      knownListeners.add(l);
      return () => void knownListeners.delete(l);
    },
    () => knownVersion,
  );
}

/** A device's kind: what its record says, else what its name suggests. */
export function kindOf(name: string, os?: string | null, kind?: string | null): DeviceKind {
  if (kind && KINDS.includes(kind as DeviceKind)) return kind as DeviceKind;
  return known.get(name) ?? deviceKind(name, os);
}

export function deviceKind(name: string, os?: string | null): DeviceKind {
  const n = name.toLowerCase();
  const o = (os ?? "").toLowerCase();
  if (o.startsWith("switch") || /(^|[^a-z])(switch|nintendo)([^a-z]|$)/.test(n)) return "switch";
  if (/steam ?deck|steamdeck|(^|[^a-z])deck([^a-z]|$)/.test(n)) return "deck";
  if (/(^|[^a-z])(rog|ally|gpd|legion[ _-]?go|claw|ayaneo|onexplayer|aokzoe|zotac|loki|win ?mini|win ?max|win ?4|handheld|掌机)/.test(n)) return "handheld";
  if (/laptop|notebook|book|笔记本/.test(n)) return "laptop";
  return "desktop";
}

/** A device: its kind and its name. `here`: this device. */
export function DeviceChip({
  name,
  os,
  kind,
  here,
  label,
  title,
}: {
  name: string;
  os?: string | null;
  kind?: string | null;
  here?: boolean;
  label?: string;
  /** What hovering it says, instead of the device's name. */
  title?: string;
}) {
  useT();
  useKnownKinds();
  if (!name) return null;
  return (
    <span className={`dev${here ? " here" : ""}`} title={title ?? (here ? msg().kit.thisDevice(name) : name)}>
      <Icon name={`dev-${kindOf(name, os, kind)}`} size={14} />
      <span className="dev-name">{label ?? name}</span>
    </span>
  );
}

/** A moment: how long ago, the date and time on hover. */
export function When({ at, strong }: { at: string | null | undefined; strong?: boolean }) {
  useT();
  if (!at) return <span className="when muted">—</span>;
  return (
    <time className={`when${strong ? " strong" : ""}`} dateTime={at} title={dateTime(at)}>
      {relTime(at)}
    </time>
  );
}

/** A span of time: "30 分钟", "5 小时", "2 天". */
export function span(ms: number): string {
  const f = msg().format;
  const min = Math.max(1, Math.round(ms / 60000));
  if (min < 60) return f.minutes(min);
  if (min < 60 * 48) return f.hours(String(Math.round(min / 60)));
  return msg().kit.days(Math.round(min / (60 * 24)));
}

/** Hours and minutes: "1 小时 20 分". */
export function hm(secs: number): string {
  const h = Math.floor(secs / 3600);
  const m = Math.round((secs % 3600) / 60);
  return msg().kit.hm(h, h === 0 ? Math.max(1, m) : m);
}

/** How a save compares with the one here. */
export interface Cmp {
  kind: "newer" | "older" | "same";
  ms: number;
}

export function cmpOf(s: SnapshotSummary, here?: SnapshotSummary | null): Cmp | null {
  if (!here) return null;
  if (s.contentHash === here.contentHash) return { kind: "same", ms: 0 };
  const ms = Date.parse(s.createdAt) - Date.parse(here.createdAt);
  return { kind: ms > 0 ? "newer" : "older", ms: Math.abs(ms) };
}

/** How much more the game had been played when `s` was made than `here`, where both say. */
export function playedOf(s: { playtime?: number | null }, here?: { playtime?: number | null } | null): number | null {
  if (s.playtime == null || here?.playtime == null) return null;
  return s.playtime - here.playtime;
}

export function Delta({ cmp, quiet }: { cmp: Cmp | null; quiet?: boolean }) {
  useT();
  const k = msg().kit;
  if (!cmp) return null;
  if (cmp.kind === "same")
    return (
      <span className="delta same" title={k.same}>
        <Icon name="check" size={12} />
        {k.sameShort}
      </span>
    );
  if (cmp.kind === "older" && quiet) return null;
  const s = span(cmp.ms);
  return (
    <span className={`delta ${cmp.kind}`} title={cmp.kind === "newer" ? k.newerBy(s) : k.olderBy(s)}>
      <Icon name={cmp.kind === "newer" ? "arrow-up" : "arrow-down"} size={12} />
      {s}
    </span>
  );
}

export function PlayDelta({ secs, quiet }: { secs: number | null; quiet?: boolean }) {
  useT();
  if (secs == null || Math.abs(secs) < 60 || (quiet && secs < 0)) return null;
  const d = hm(Math.abs(secs));
  return (
    <span className={`playdelta${secs < 0 ? " less" : ""}`} title={secs > 0 ? msg().kit.playedMore(d) : msg().kit.playedLess(d)}>
      <Icon name="clock" size={12} />
      {secs > 0 ? "+" : "−"}
      {d}
    </span>
  );
}

/** An icon and a value; what it is, on hover. */
export function Stat({ icon, title, children }: { icon: string; title?: string; children: ReactNode }) {
  return (
    <span className="stat" title={title}>
      <Icon name={icon} size={14} />
      {children}
    </span>
  );
}

/** Amounts as bars against the largest (playtime per device, storage used). */
export function Bars({ rows, format }: { rows: Array<{ key: string; label: ReactNode; value: number }>; format: (v: number) => string }) {
  const max = Math.max(1, ...rows.map((r) => r.value));
  return (
    <div className="bars">
      {rows.map((r) => (
        <div key={r.key} className="bars-row">
          <span className="bars-label">{r.label}</span>
          <span className="bars-track">
            <i style={{ width: `${Math.max(2, (r.value / max) * 100)}%` }} />
          </span>
          <span className="bars-value">{format(r.value)}</span>
        </div>
      ))}
    </div>
  );
}

/** How full something is: a bar and "used / total". */
export function Meter({ used, total, title }: { used: number; total: number; title?: string }) {
  const share = total > 0 ? Math.min(1, used / total) : 0;
  return (
    <span className={`meter${share > 0.9 ? " full" : ""}`} title={title}>
      <span className="meter-track">
        <i style={{ width: `${Math.max(2, share * 100)}%` }} />
      </span>
      <span className="meter-text">
        {bytes(used)} / {bytes(total)}
      </span>
    </span>
  );
}

/** "Needs converting", with how in the "?". */
export function ConvertChip({ hint }: { hint: string }) {
  const t = useT();
  return (
    <span className="convert-chip">
      <Icon name="transfer" size={13} />
      {t.sources.convert}
      <Hint text={hint} />
    </span>
  );
}

/** One save of a comparison. */
export interface Side {
  /** What it is called: "GOG 版", "云端", "本机". */
  name: string;
  /** Named by where it is ("云端", "本机"), not by its version: beside a save of another version it says which one made it. */
  byPlace?: boolean;
  /** Optional subtle origin cue ("cloud" or "local") shown in the card header. */
  role?: "cloud" | "local";
  mark?: Mark | null;
  device?: string;
  /** The device is this one. */
  mine?: boolean;
  at?: string | null;
  playtime?: number | null;
  /** More played than the other side (seconds). */
  played?: number | null;
  size?: number | null;
  files?: number | null;
  /** The newer one: stressed. */
  newer?: boolean;
  /** Both sides weigh the same (a conflict): the newer one shows only by its badge, the card isn't stressed. */
  plain?: boolean;
  /** A small tag at the top right ("这里"). */
  tag?: ReactNode;
  /** The tag in a state colour ("当前" in green, "未上传" in blue). */
  tagTone?: "ok" | "info";
  /** Shown when there is no save ("还没有存档"). */
  empty?: boolean;
  /** What to say when there is no save, when not "还没有存档". */
  emptyText?: string;
  /** Its action (a button under the facts). */
  action?: ReactNode;
  /** What its action does besides its name: one line with a shield, under the action. */
  note?: ReactNode;
  /** The version the page is about: lit. */
  here?: boolean;
  /** Another version: its name opens that version's page (`openTitle` on hover). */
  onOpen?: () => void;
  openTitle?: string;
  /** A version installed here but not added yet: a dashed card. */
  dashed?: boolean;
}

/** A save as a card: where, when (large), which device (`made`: and the version that made it), how far played, how big. */
export function SaveCard({ side, made }: { side: Side; made?: boolean }) {
  const t = useT();
  const k = t.kit;
  const roleIcon = side.role === "cloud" ? "cloud" : side.role === "local" ? "drive" : null;
  return (
    <div
      className={`savecard${side.newer && !side.plain ? " newer" : ""}${side.empty ? " empty" : ""}${side.role ? ` role-${side.role}` : ""}${side.here ? " here" : ""}${side.dashed ? " dashed" : ""}`}
    >
      <div className="savecard-head">
        {side.onOpen ? (
          <button type="button" className="savecard-title savecard-open" onClick={side.onOpen} title={side.openTitle}>
            <PlatformMark mark={side.mark} label={side.name} size={18} strong />
            <Icon name="chevron" size={14} />
          </button>
        ) : (
          <span className="savecard-title">
            {roleIcon && (
              <span className={`savecard-role ${side.role}`} aria-hidden>
                <Icon name={roleIcon} size={13} />
              </span>
            )}
            <PlatformMark mark={made ? undefined : side.mark} label={side.name} size={18} strong />
          </span>
        )}
        {side.newer ? (
          <span className="savecard-tag newer">
            <Icon name="arrow-up" size={12} />
            {k.newer}
          </span>
        ) : (
          side.tag && <span className={`savecard-tag${side.tagTone ? ` ${side.tagTone}` : ""}`}>{side.tag}</span>
        )}
      </div>
      {side.empty ? (
        <div className="savecard-when muted">{side.emptyText ?? k.noSaves}</div>
      ) : (
        <>
          {side.at && (
            <div className="savecard-when">
              <When at={side.at} />
              <span className="savecard-date">{dateTime(side.at)}</span>
            </div>
          )}
          <div className="savecard-facts">
            {made && <PlatformMark mark={side.mark} size={15} />}
            {side.device && <DeviceChip name={side.device} here={side.mine} />}
            {side.playtime != null && side.playtime > 0 && (
              <Stat icon="clock" title={k.playtime}>
                {duration(side.playtime)}
              </Stat>
            )}
            <PlayDelta secs={side.played ?? null} quiet />
            {side.size != null && (
              <Stat icon="file" title={side.files != null ? k.size(side.files, bytes(side.size)) : undefined}>
                {bytes(side.size)}
              </Stat>
            )}
          </div>
        </>
      )}
      {side.action && <div className="savecard-action">{side.action}</div>}
      {side.note && (
        <p className="savecard-note">
          <Icon name="shield" size={13} />
          <span>{side.note}</span>
        </p>
      )}
    </div>
  );
}

/**
 * Two saves side by side: the one offered on the left, the one here on the
 * right, an arrow between when one goes to the other, or a neutral diverge
 * emblem when the user has two to weigh (conflict). Versions that sync with each
 * other share one history, so the two can be of different ones, on one
 * device even: a side named by its place says which then.
 */
export function SaveCompare({ there, here, arrow = true }: { there: Side; here: Side; arrow?: boolean }) {
  const two = !!there.mark && !!here.mark && there.mark.label !== here.mark.label;
  return (
    <div className={`compare${arrow ? "" : " is-conflict"}`}>
      <SaveCard side={there} made={two && there.byPlace} />
      <span className={`compare-arrow${arrow ? " flow" : " diverge"}`} aria-hidden>
        <Icon name={arrow ? "arrow" : "transfer"} size={18} />
      </span>
      <SaveCard side={here} made={two && here.byPlace} />
    </div>
  );
}

/**
 * The head of a group of saves: the program's icon and the group's name,
 * the devices, its newest save, whether its saves need converting.
 */
export function SourceHead({
  mark,
  name,
  device,
  devices = [],
  mine,
  latest,
  convert,
  tag,
  hint,
}: {
  mark?: Mark | null;
  name: string;
  device?: boolean;
  devices?: string[];
  mine?: string;
  latest?: string | null;
  convert?: string | null;
  tag?: string | null;
  hint: string;
}) {
  return (
    <div className="save-group">
      {device ? <DeviceChip name={name} /> : <PlatformMark mark={mark} label={name} size={18} strong />}
      {tag && <span className="line-tag">{tag}</span>}
      {devices
        .filter((d) => !device || d !== name)
        .map((d) => (
          <DeviceChip key={d} name={d} here={d === mine} />
        ))}
      {latest && <When at={latest} />}
      {convert && <ConvertChip hint={convert} />}
      <Hint text={hint} />
    </div>
  );
}
