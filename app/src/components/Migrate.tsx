// The save migration screen (docs/archive/plan-migration.md): moving saves between
// versions of one game — another store's, the Xbox app's, another
// platform's. The one screen wherever saves move between versions: taking
// another version's progress here (the game page's cards, the Saves tab)
// and sending a save to another version (the Saves tab's "send to…").
//
// A source card and a target card, each switchable; where each file goes
// and why (rows with a "matched by" badge, a slot to pick where the names
// and save classes leave a choice); what stops it as one row with what to
// do (checked again while the screen is open); what is kept first as one
// line; then what moved, what didn't and why, with undo or retry.
//
// A version installed here that isn't in the library (「存档转换」: most often
// the Steam version, which Steam Cloud keeps) can be the source or the target
// as it is: nothing adds it to the library; writing into it keeps what it had
// on this PC (`plan.keep` "here"), and its undo puts that back.
import { ReportDialog } from "./ReportDialog";
import type { ReportKind } from "../api";
import { useEffect, useMemo, useState } from "react";
import { api, errorText, Found, MigrationBlocker, MigrationReport, MigrationRequest, OtherInstall, Overview, type PlatformMark, SaveSources, SnapshotSummary, TransferPlan } from "../api";
import { dateTime } from "../format";
import { msg, useT } from "../i18n";
import { SaveCompare, Side } from "./kit";
import { familyOf, LinkDialog, Member, membersOf, storeName, useOtherInstalls, variantLabel } from "./SaveLibrary";
import { canSyncNow } from "./SyncRow";
import { Badge, Button, Hint, Icon, Menu, MenuItem, Modal, Spinner, useUi } from "./ui";
import "../migrate.css";

/**
 * Where the saves come from: a version's save in the cloud, or (`snapshot`
 * null) its saves on this PC now; `install`: a version installed here that
 * isn't in the library (`key` unused), its saves now.
 */
export interface MigrateFrom {
  key: string;
  snapshot: SnapshotSummary | null;
  install?: string;
  /** The mark of a source that is no version in the library: a Switch's player. */
  mark?: PlatformMark;
}

const LIVE = new Set(["running", "xboxApp", "syncing"]);
const isLive = (b: MigrationBlocker) => LIVE.has(b.kind);
/** Rows shown before "n more". */
const ROWS = 30;
const SKIP = "\u0000skip";

/** What a blocker says, in the interface language. */
export function blockerText(b: MigrationBlocker): string {
  const m = msg().migration.blocker;
  switch (b.kind) {
    case "running":
      return m.running(b.name, b.process);
    case "xboxApp":
      return m.xboxApp(b.process);
    case "syncing":
      return m.syncing(b.name);
    case "needsFolder":
      return m.needsFolder(b.name);
    case "noSlots":
      return m.noSlots(b.name);
    case "needsSave":
      return m.needsSave(b.name);
    case "pick":
      return m.pick(b.count);
    case "noRule":
      return m.noRule(b.from, b.to);
    case "unconvertible":
      return m.unconvertible(b.reason);
    case "nothing":
      return m.nothing;
  }
}

/** What a report about a missing or failed conversion says of it, for the developer (ReportDialog). */
function reportNote(blockers: MigrationBlocker[]): string {
  return blockers
    .map((b) => (b.kind === "noRule" ? `- from: ${b.from}\n- to: ${b.to}` : b.kind === "unconvertible" ? `- reason: ${b.reason}` : ""))
    .filter(Boolean)
    .join("\n");
}

const markOf = (v: Member | undefined) => (v?.source.logo ? { label: variantLabel(v), logo: v.source.logo } : null);
const STORES = new Set(["Steam", "Xbox", "GOG", "Epic", "PC"]);
/** What a version is called on its card, as the plan names it: "Steam 版", "Xbox 版", an emulator's name, the group the user gave it. */
function nameOf(v: Member): string {
  const s = v.source;
  const version = msg().migration.versionOf;
  if (s.label) return STORES.has(s.label) ? version(s.label) : s.label;
  if (s.kind === "emulator" || s.kind === "recomp" || s.kind === "console") return variantLabel(v);
  if (v.game?.store || v.game?.steam) return version("Steam");
  return version(s.kind === "xbox" ? "Xbox" : "PC");
}

export function MigrateDialog({
  overview,
  from: initialFrom,
  target: preset,
  home,
  outside,
  targetInstall,
  found,
  onClose,
  onDone,
  onChanged,
  onConverted,
}: {
  overview: Overview;
  from: MigrateFrom;
  /** The version to write to; otherwise the first other version. */
  target?: string;
  /** The versions installed here that aren't in the library to offer (else the ones of this game the backend finds). */
  outside?: OtherInstall[];
  /** Write into this one of them (its id) instead of a version in the library. */
  targetInstall?: string;
  /** The games among `outside` that the scan found (an emulator's game, a Steam shortcut…), by their id there: the request sends them as found. */
  found?: Record<string, Found>;
  /** Written into, or taken back from, a version outside the library. */
  onConverted?: () => Promise<void>;
  /** The game whose page it was opened on: saves going to it are "taken here", to another version "sent". */
  home: string;
  onClose: () => void;
  /** It ran (or was undone): the page shows `target` again. */
  onDone: (target: string) => Promise<void>;
  /** A version was added to the library or linked here: told when the screen is done (telling it at once reloads the page under it). */
  onChanged?: () => Promise<void>;
}) {
  const t = useT();
  const m = t.migration;
  const s = t.savelib;
  const ui = useUi();
  const [from, setFrom] = useState<MigrateFrom>(initialFrom);
  // Versions added to the library or linked in this screen: the overview hears of them when it's done.
  const [added, setAdded] = useState<Member[]>([]);
  const [installs] = useOtherInstalls(initialFrom.key, null, !!outside);
  // Versions installed here that aren't in the library: written into (or read) as they are.
  const fresh = outside ?? installs.filter((i) => i.same);
  const [targetInst, setTargetInst] = useState<string | null>(targetInstall ?? null);
  const outsideTarget = targetInst ? fresh.find((i) => i.id === targetInst) ?? null : null;
  const outsideSource = from.install ? fresh.find((i) => i.id === from.install) ?? null : null;
  const [linking, setLinking] = useState(false);

  // Of the game: a player's saves on a Switch are no version in the library, the target is.
  const ofGame = initialFrom.mark ? (preset ?? initialFrom.key) : initialFrom.key;
  const versions = useMemo(() => {
    const fam = familyOf(overview, ofGame);
    return [...fam, ...added.filter((a) => !fam.some((f) => f.key === a.key))];
  }, [overview, ofGame, added]);
  // Where saves can be written: versions on this PC, and the Switch itself (only in the cloud) for games a rule covers.
  const targets = versions.filter((v) => v.key !== from.key && (!!v.game || (!!v.cloud && v.source.kind === "console") || added.some((a) => a.key === v.key)));
  const [targetKey, setTarget] = useState<string | null>(() => {
    if (preset) return preset;
    if (targetInstall) return null;
    const list = familyOf(overview, initialFrom.key).filter((v) => v.key !== initialFrom.key && (v.game || (v.cloud && v.source.kind === "console")));
    return (list.find((v) => v.key !== home && v.game) ?? list.find((v) => v.key !== home) ?? list[0])?.key ?? null;
  });
  const target = targets.find((v) => v.key === targetKey) ?? (targetKey ? membersOf(overview).find((v) => v.key === targetKey) : undefined);
  const hasTarget = !!target || !!outsideTarget;
  const source = versions.find((v) => v.key === from.key) ?? membersOf(overview).find((v) => v.key === from.key);
  const toHome = targetKey === home;

  const [picks, setPicks] = useState<Record<string, string | null>>({});
  const [base, setBase] = useState<string | null>(null);
  const [reporting, setReporting] = useState<ReportKind | null>(null);
  // Into an Xbox version: files without a save slot go into new ones (experimental, only when asked).
  const [newSlots, setNewSlots] = useState(false);
  const pair = `${from.install ?? from.key}/${from.snapshot?.id ?? "local"}/${targetInst ?? targetKey}`;
  // Another source or target: the picks and the folder were for the one before.
  const chooseFrom = (f: MigrateFrom) => {
    setFrom(f);
    setPicks({});
    setBase(null);
    setNewSlots(false);
  };
  const setTargetKey = (key: string | null) => {
    setTarget(key);
    setTargetInst(null);
    setPicks({});
    setBase(null);
    setNewSlots(false);
  };
  const chooseOutside = (id: string) => {
    setTarget(null);
    setTargetInst(id);
    setPicks({});
    setBase(null);
    setNewSlots(false);
  };
  const fromFound = from.install ? found?.[from.install] : undefined;
  const targetFound = targetInst ? found?.[targetInst] : undefined;
  const fromReq = fromFound
    ? { key: "", snapshot: null, found: fromFound }
    : from.install
      ? { key: "", snapshot: null, install: from.install }
      : { key: from.key, snapshot: from.snapshot?.id ?? null };
  const pickList = Object.entries(picks).map(([f, to]) => ({ from: f, to }));
  const more = newSlots ? { newSlots: true } : {};
  const request: MigrationRequest | null = targetFound
    ? { from: fromReq, target: "", targetFound, base, picks: pickList, ...more }
    : targetInst
    ? { from: fromReq, target: "", targetInstall: targetInst, base, picks: pickList, ...more }
    : targetKey
      ? { from: fromReq, target: targetKey, base, picks: pickList, ...more }
      : null;
  const requestKey = JSON.stringify(request);

  const [planned, setPlanned] = useState<{ pair: string; plan: TransferPlan } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [tick, setTick] = useState(0);
  const [liveBlockers, setLiveBlockers] = useState<MigrationBlocker[] | null>(null);
  const [phase, setPhase] = useState<"plan" | "running" | "done">("plan");
  const [report, setReport] = useState<MigrationReport | null>(null);
  // Converted from one format to the other: from now on the two versions can be synced.
  const [canSync, setCanSync] = useState(false);
  // The plan for what is chosen now; while picks change, the one before stays on screen.
  const plan = planned?.pair === pair ? planned.plan : null;

  useEffect(() => {
    if (!request) return;
    let live = true;
    setError(null);
    api.migrationPlan(request).then(
      (p) => {
        if (!live) return;
        setPlanned({ pair, plan: p });
        setLiveBlockers(null);
      },
      (e) => live && (setPlanned(null), setError(errorText(e))),
    );
    return () => void (live = false);
  }, [requestKey, tick]);

  // A game or the Xbox app running, a sync: checked again every few seconds and when the window comes back.
  const live = liveBlockers ?? plan?.blockers.filter(isLive) ?? [];
  const blockers = [...live, ...(plan?.blockers.filter((b) => !isLive(b)) ?? [])];
  const checkNow = () => {
    if (!request) return Promise.resolve();
    return api.migrationBlockers(request).then(setLiveBlockers, () => undefined);
  };
  useEffect(() => {
    if (!request || !plan || phase !== "plan") return;
    let on = true;
    const check = () => on && void api.migrationBlockers(request).then((b) => on && setLiveBlockers(b), () => undefined);
    window.addEventListener("focus", check);
    const id = live.length > 0 ? window.setInterval(check, 2500) : undefined;
    return () => {
      on = false;
      window.removeEventListener("focus", check);
      if (id) window.clearInterval(id);
    };
  }, [requestKey, !!plan, phase, live.length > 0]);

  // Other versions' saves to take from, as this target's page lists them.
  const [saves, setSaves] = useState<SaveSources | null>(null);
  const targetHere = !!target?.game;
  useEffect(() => {
    if (!targetKey || !targetHere) return setSaves(null);
    let on = true;
    api.saveSources(targetKey).then(
      (v) => on && setSaves(v),
      () => on && setSaves(null),
    );
    return () => void (on = false);
  }, [targetKey, targetHere]);

  const close = async () => {
    onClose();
    if (added.length) await onChanged?.();
  };
  const finish = async () => {
    // Writing: the screen stays until it says how it went.
    if (phase === "running") return;
    // Written into a version outside the library: there is no page of it to open.
    if (report && !report.failed && report.kept) {
      onClose();
      return onConverted?.();
    }
    if (report && !report.failed && targetKey) {
      if (added.length) await onChanged?.();
      return onDone(targetKey);
    }
    return close();
  };

  const run = async () => {
    if (!request) return;
    setPhase("running");
    try {
      const r = await api.migrationRun(request);
      setReport(r);
      if (!r.failed && plan?.conversion && target?.game) void canSyncNow(target.key).then(setCanSync);
    } catch (e) {
      setReport({ outcome: null, moved: [], left: [], failed: { reason: errorText(e), file: null, unchanged: true }, undo: false, kept: null });
    }
    setPhase("done");
  };
  const retry = () => {
    setReport(null);
    setPhase("plan");
    setTick((n) => n + 1);
  };
  const undo = async () => {
    // Outside the library: what it had comes back from this PC.
    if (report?.kept) {
      try {
        await api.undoConversion(report.kept);
        ui.toast(msg().migration.undone);
        onClose();
        await onConverted?.();
      } catch (e) {
        ui.toast(errorText(e), "bad");
      }
      return;
    }
    if (!targetKey) return;
    try {
      await api.undoReplace(targetKey);
      ui.toast(msg().migration.undone);
      if (added.length) await onChanged?.();
      await onDone(targetKey);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };
  const pickFolder = async () => {
    const f = await api.pickFolder(msg().savelib.pickFolder, plan?.base ?? null);
    if (f) setBase(f);
  };
  const setPick = (file: string, to: string | null | undefined) =>
    setPicks((p) => {
      const next = { ...p };
      if (to === undefined) delete next[file];
      else next[file] = to;
      return next;
    });

  // ------------------------------------------------------------ the cards

  const sourceItems: MenuItem[] = [];
  const seen = new Set<string>();
  const addSource = (key: string, name: string, snap: SnapshotSummary | null, mark?: PlatformMark) => {
    const id = `${key}/${snap?.id ?? "local"}`;
    if (seen.has(id) || key === targetKey) return;
    seen.add(id);
    const when = snap ? `${dateTime(snap.createdAt)} · ${snap.deviceName}` : m.localNow;
    sourceItems.push({
      label: `${name} · ${when}`,
      checked: !from.install && from.key === key && (from.snapshot?.id ?? null) === (snap?.id ?? null),
      onClick: () => chooseFrom({ key, snapshot: snap, mark }),
    });
  };
  if (!from.install) addSource(from.key, plan?.source.name ?? (source ? nameOf(source) : (from.mark?.label ?? from.key)), from.snapshot, from.mark);
  for (const src of saves?.sources ?? []) {
    if (src.kind !== "version" || !src.key) continue;
    for (const snap of src.snapshots.filter((x) => !x.incomplete)) addSource(src.key, src.name, snap);
  }
  for (const v of versions.filter((x) => x.game)) addSource(v.key, nameOf(v), null);
  // A version outside the library: its saves on this PC now.
  for (const i of fresh.filter((x) => x.id !== targetInst)) {
    sourceItems.push({ label: `${m.versionOf(storeName(i))} · ${m.localNow} · ${m.notAdded}`, checked: from.install === i.id, onClick: () => chooseFrom({ key: "", snapshot: null, install: i.id }) });
  }

  const targetItems: MenuItem[] = targets.map((v) => ({
    label: v.cloud ? `${nameOf(v)} · ${m.inCloud}` : nameOf(v),
    checked: v.key === targetKey,
    onClick: () => setTargetKey(v.key),
  }));
  // Written into as it is: it stays out of the library.
  for (const i of fresh.filter((x) => x.id !== from.install)) {
    targetItems.push({ label: `${m.versionOf(storeName(i))} · ${m.notAdded}`, checked: targetInst === i.id, title: m.outsideHint, onClick: () => chooseOutside(i.id) });
  }
  const homeMember = membersOf(overview).find((v) => v.key === home) ?? source;
  if (homeMember) targetItems.push({ label: m.linkOther, icon: "link", divider: targetItems.length > 0, onClick: () => setLinking(true) });

  const switcher = (items: MenuItem[], title: string) =>
    items.length > 1 && phase === "plan" ? (
      <Menu items={items} title={title} className="link mig-switch">
        {m.change} <Icon name="down" size={12} />
      </Menu>
    ) : undefined;

  const snap = from.snapshot;
  const outsideMark = (i: OtherInstall | null) => (i?.logo ? { label: storeName(i), logo: i.logo } : null);
  const sourceSide: Side = {
    name: plan?.source.name ?? (outsideSource ? m.versionOf(storeName(outsideSource)) : source ? nameOf(source) : (from.mark?.label ?? from.key)),
    mark: outsideSource ? outsideMark(outsideSource) : (from.mark ?? markOf(source)),
    device: snap?.deviceName ?? plan?.source.device ?? overview.deviceName,
    mine: snap ? snap.deviceId === overview.deviceId : true,
    at: snap?.createdAt ?? plan?.source.at ?? null,
    playtime: snap?.playtime ?? null,
    size: snap?.totalSize ?? plan?.source.size ?? null,
    files: snap?.fileCount ?? plan?.source.files ?? null,
    tag: snap ? undefined : m.localNow,
    action: switcher(sourceItems, m.changeSource),
  };
  const targetName = plan?.target.name ?? (outsideTarget ? m.versionOf(storeName(outsideTarget)) : target ? nameOf(target) : "");
  const targetSide: Side = outsideTarget
    ? plan && plan.target.files === 0
      ? { name: targetName, mark: outsideMark(outsideTarget), empty: true, tag: m.notAdded, action: switcher(targetItems, m.changeTarget) }
      : {
          name: targetName,
          mark: outsideMark(outsideTarget),
          device: overview.deviceName,
          mine: true,
          at: plan?.target.at ?? null,
          size: plan?.target.size ?? null,
          files: plan?.target.files ?? null,
          tag: m.notAdded,
          action: switcher(targetItems, m.changeTarget),
        }
    : !target
    ? {
        name: m.noTarget,
        empty: true,
        emptyText: m.noTarget,
        action: homeMember && (
          <Button small icon="link" onClick={() => setLinking(true)}>
            {m.linkOther}
          </Button>
        ),
      }
    : plan && plan.target.files === 0 && !plan.cloudTarget
      ? { name: targetName, mark: markOf(target), empty: true, tag: toHome ? m.here : undefined, action: switcher(targetItems, m.changeTarget) }
      : {
          name: targetName,
          mark: markOf(target),
          device: plan?.target.device || (target.cloud ? undefined : overview.deviceName),
          mine: !plan?.cloudTarget,
          at: plan?.target.at ?? null,
          size: plan?.target.size ?? null,
          files: plan?.target.files ?? null,
          tag: toHome ? m.here : target.cloud ? m.inCloud : undefined,
          action: switcher(targetItems, m.changeTarget),
        };

  // ------------------------------------------------------------ the rows

  const [allRows, setAllRows] = useState(false);
  const [leftOpen, setLeftOpen] = useState(false);
  const [sameOpen, setSameOpen] = useState(false);
  const relTo = (to: string) => {
    const b = plan?.base;
    if (!b || plan?.toXbox) return to;
    const low = to.replace(/\\/g, "/").toLowerCase();
    const lb = b.replace(/\\/g, "/").toLowerCase().replace(/\/$/, "");
    return low.startsWith(`${lb}/`) ? to.slice(lb.length + 1) : to;
  };
  const slotName = (id: string) => relTo(plan?.slots.find((x) => x.id === id)?.name ?? id);
  const canPick = !!plan && !plan.same && !plan.formatRule && plan.slots.length > 0;
  const slotSelect = (file: string, value: string | null, choices: string[], placeholder?: string) => (
    <select
      className={`mig-select${value ? "" : " unset"}`}
      value={value ?? ""}
      aria-label={m.pickSlot}
      onChange={(e) => setPick(file, e.target.value === SKIP ? null : e.target.value || undefined)}
    >
      {placeholder && (
        <option value="" disabled={!value}>
          {placeholder}
        </option>
      )}
      {choices.map((id) => (
        <option key={id} value={id}>
          {slotName(id)}
        </option>
      ))}
      <option value={SKIP}>{m.dontMove}</option>
    </select>
  );
  const byHint = (by: string, cls: string | null) => {
    const h = m.byHint;
    if (by === "class") return h.class(cls ?? "?");
    if (by === "rule") return h.rule(plan?.formatRule ?? "");
    if (by === "new" && plan?.toXbox) return m.newSlotHint;
    return (h as Record<string, unknown>)[by] as string;
  };
  /** What an item's tag says: a new Xbox save slot says so. */
  const byLabel = (by: string) => (by === "new" && plan?.toXbox ? m.newSlotTag : m.by[by]);
  const byTone = (by: string): "ok" | "info" | "muted" => (by === "class" || by === "rule" ? "info" : by === "picked" ? "ok" : "muted");
  const allSlots = plan?.slots.map((x) => x.id) ?? [];

  const rows = () => {
    if (!plan) return null;
    if (plan.same) {
      return (
        <div className="mig-rows">
          <div className="mig-summary">
            <span>{m.sameAll(plan.items.length)}</span>
            <Hint text={m.byHint.same} />
            <button className="link" onClick={() => setSameOpen(!sameOpen)} aria-expanded={sameOpen}>
              <Icon name={sameOpen ? "down" : "chevron"} size={13} /> {m.showFiles}
            </button>
          </div>
          {sameOpen &&
            plan.items.slice(0, allRows ? undefined : ROWS).map((i) => (
              <div key={i.from} className="mig-row plain">
                <code className="mig-from" title={i.from}>
                  {i.from}
                </code>
              </div>
            ))}
          {sameOpen && !allRows && plan.items.length > ROWS && (
            <button className="link mig-more" onClick={() => setAllRows(true)}>
              {m.more(plan.items.length - ROWS)}
            </button>
          )}
        </div>
      );
    }
    const shown = allRows ? plan.items : plan.items.slice(0, ROWS);
    return (
      <div className="mig-rows">
        {plan.open.map((o) => (
          <div key={o.from} className="mig-row open">
            <code className="mig-from" title={o.from}>
              {o.from}
            </code>
            <Icon name="arrow" size={14} />
            {slotSelect(o.from, null, o.choices, m.pickSlot)}
            <span className="mig-by" title={o.class ? m.byHint.class(o.class) : undefined}>
              <Badge tone="warn">{m.choose}</Badge>
            </span>
          </div>
        ))}
        {shown.map((i) => (
          <div key={i.from} className="mig-row">
            <code className="mig-from" title={i.from}>
              {i.from}
            </code>
            <Icon name="arrow" size={14} />
            {/* Where the names didn't decide (the same save class, or picked), the slot can be changed. */}
            {canPick && i.slot && (i.by === "class" || i.by === "picked") ? (
              slotSelect(i.from, i.slot, allSlots)
            ) : (
              <code className="mig-to" title={i.to}>
                {relTo(i.to)}
              </code>
            )}
            <span className="mig-by" title={byHint(i.by, i.class)}>
              <Badge tone={byTone(i.by)}>{byLabel(i.by)}</Badge>
            </span>
          </div>
        ))}
        {!allRows && plan.items.length > ROWS && (
          <button className="link mig-more" onClick={() => setAllRows(true)}>
            {m.more(plan.items.length - ROWS)}
          </button>
        )}
        {plan.toXbox && plan.newSlots.length > 0 && !newSlots && (
          // Files the Xbox version has no slot for: new slots, only when asked (experimental).
          <div className="mig-row mig-newslots">
            <span>
              <Badge tone="warn">{m.experimental}</Badge> {m.newSlotsOffer(plan.newSlots.length)} <Hint text={m.newSlotHint} />
            </span>
            <Button small onClick={() => setNewSlots(true)}>
              {m.newSlotsMake}
            </Button>
          </div>
        )}
        {plan.toXbox && newSlots && plan.items.some((i) => i.by === "new") && (
          <button className="link mig-more" onClick={() => setNewSlots(false)}>
            {m.newSlotsUndo}
          </button>
        )}
        {plan.left.length > 0 && (
          <button className="link mig-more" onClick={() => setLeftOpen(!leftOpen)} aria-expanded={leftOpen}>
            <Icon name={leftOpen ? "down" : "chevron"} size={13} /> {m.leftToggle(plan.left.length)}
          </button>
        )}
        {leftOpen &&
          plan.left.map((l) => {
            const movable = canPick && (l.why === "noSlot" || l.why === "taken" || l.why === "mismatch" || l.why === "skipped");
            return (
              <div key={l.file} className="mig-row left">
                <code className="mig-from" title={l.file}>
                  {l.file}
                </code>
                <span className="mig-why">{whyText(l.why, plan.toXbox)}</span>
                {movable ? slotSelect(l.file, null, allSlots, m.sendInstead) : <span />}
              </div>
            );
          })}
      </div>
    );
  };

  // ------------------------------------------------------------ what stops it, notes, what is kept

  const blockerRow = blockers.length > 0 && (
    <div className="mig-block" role="status">
      <Icon name="warn" size={16} />
      <div className="mig-block-text">
        {blockers.map((b) => (
          <span key={JSON.stringify(b)}>{blockerText(b)}</span>
        ))}
        {live.length > 0 && <span className="mig-live">{m.liveHint}</span>}
      </div>
      {blockers.some((b) => b.kind === "needsFolder") ? (
        <span className="mig-block-act">
          <Button small icon="folder" onClick={pickFolder}>
            {m.pickFolder}
          </Button>
          <Hint text={m.needsFolderHint} />
        </span>
      ) : live.length > 0 ? (
        <Button small kind="ghost" onClick={checkNow}>
          {m.recheck}
        </Button>
      ) : blockers.some((b) => b.kind === "noSlots" || b.kind === "needsSave") ? (
        <Button small kind="ghost" onClick={() => setTick((n) => n + 1)}>
          {m.recheck}
        </Button>
      ) : null}
    </div>
  );

  const notes = plan && (
    <div className="mig-notes">
      {plan.toXbox && (
        <p className="caption">
          <Icon name="warn" size={14} />
          {m.xbox}
          <Hint text={s.xboxSteps} />
        </p>
      )}
      {plan.conversion && (
        <p className={`caption${plan.conversion.dropped.length ? " warn" : ""}`}>
          <Icon name={plan.conversion.dropped.length ? "warn" : "transfer"} size={14} />
          {plan.conversion.dropped.length ? s.convertedDropped(plan.conversion.from, plan.conversion.to, plan.conversion.dropped.join("、")) : s.converted(plan.conversion.from, plan.conversion.to)}
        </p>
      )}
      {plan.tooNew && (
        <p className="caption warn">
          <Icon name="warn" size={14} />
          {s.tooNew(plan.sourceVersion ?? "", plan.targetVersion ?? "")}
        </p>
      )}
      {blockers.some((b) => b.kind === "noRule" || b.kind === "unconvertible") && (
        <p className="caption">
          <button className="link small" onClick={() => setReporting(blockers.some((b) => b.kind === "unconvertible") ? "unconvertible" : "missingRule")}>
            {blockers.some((b) => b.kind === "unconvertible") ? t.report.unconvertible : t.report.missingRule}
          </button>
        </p>
      )}
      {reporting && <ReportDialog kind={reporting} gameKey={targetKey ?? undefined} note={reportNote(blockers)} onClose={() => setReporting(null)} />}
      {plan.crossPlatform && !blockers.some((b) => b.kind === "noRule") && (
        <p className="caption warn">
          <Icon name="warn" size={14} />
          {s.crossShort}
          <Hint text={s.crossPlatform} />
        </p>
      )}
      {plan.steamCloud && <p className="caption">{t.steamCloud.restoreNote}</p>}
      {plan.cloudTarget && (
        <p className="caption">
          <Icon name="cloud" size={14} />
          {s.cloudTargetShort}
          <Hint text={s.cloudTarget} />
        </p>
      )}
      {plan.base && !plan.same && !plan.toXbox && !plan.cloudTarget && !plan.needsFolder && !plan.needsSave && (
        <p className="caption mig-base">
          <Icon name="folder" size={14} />
          <code title={plan.base}>{plan.base}</code>
          <button className="link" onClick={pickFolder}>
            {s.changeFolder}
          </button>
        </p>
      )}
    </div>
  );

  const keepLine = plan && hasTarget && !plan.needsSave && (
    <p className="mig-keep">
      <Icon name="shield" size={14} />
      {plan.keep === "cloud"
        ? m.keep.cloud(targetName)
        : plan.keep === "history"
          ? m.keep.history(targetName)
          : plan.keep === "here"
            ? m.keep.here(targetName)
            : m.keep.nothing(targetName)}
    </p>
  );

  // ------------------------------------------------------------ the result

  const ok = !!report && !report.failed;
  const result = report && (
    <div className={`mig-result ${ok ? "ok" : "bad"}`}>
      <div className="mig-result-head">
        <span className="mig-result-icon">
          <Icon name={ok ? "check" : "warn"} size={20} />
        </span>
        <b>{ok ? (toHome ? m.doneTake : m.doneSend(targetName)) : m.failed}</b>
      </div>
      {report.failed && (
        <>
          <p className="mig-reason">{report.failed.reason}</p>
          {report.failed.file && <p className="caption">{m.failedAt(report.failed.file)}</p>}
          <p className="mig-keep">
            <Icon name="shield" size={14} />
            {report.failed.unchanged ? m.unchanged : m.written}
          </p>
        </>
      )}
      {ok && (
        <div className="mig-rows">
          {report.moved.slice(0, allRows ? undefined : ROWS).map((i) => (
            <div key={i.from} className="mig-row done">
              <code className="mig-from" title={i.from}>
                {i.from}
              </code>
              <Icon name="arrow" size={14} />
              <code className="mig-to" title={i.to}>
                {relTo(i.to)}
              </code>
              <span className="mig-ok">
                <Icon name="check" size={14} />
              </span>
            </div>
          ))}
          {!allRows && report.moved.length > ROWS && (
            <button className="link mig-more" onClick={() => setAllRows(true)}>
              {m.more(report.moved.length - ROWS)}
            </button>
          )}
          {report.left.map((l) => (
            <div key={l.file} className="mig-row left">
              <code className="mig-from" title={l.file}>
                {l.file}
              </code>
              <span className="mig-why">{whyText(l.why, !!plan?.toXbox)}</span>
              <span />
            </div>
          ))}
        </div>
      )}
      {ok && canSync && (
        <p className="caption next">
          <Icon name="link" size={14} />
          {m.canSync}
        </p>
      )}
      {ok && plan?.toXbox && (
        <p className="caption">
          <Icon name="warn" size={14} />
          {m.xboxAfter}
          <Hint text={s.xboxSteps} />
        </p>
      )}
    </div>
  );

  const footer =
    phase === "done" ? (
      ok ? (
        <>
          {(report?.undo || !!report?.kept) && (
            <Button kind="ghost" icon="restore" onClick={undo}>
              {m.undo}
            </Button>
          )}
          <Button kind="primary" onClick={finish}>
            {m.done}
          </Button>
        </>
      ) : (
        <Button kind="primary" onClick={retry}>
          {m.retry}
        </Button>
      )
    ) : hasTarget ? (
      <Button
        kind="primary"
        icon={toHome ? "download" : "transfer"}
        onClick={run}
        disabled={!plan || blockers.length > 0 || phase === "running"}
        title={blockers[0] ? blockerText(blockers[0]) : undefined}
      >
        {toHome ? m.takeHere : m.sendTo(targetName)}
      </Button>
    ) : undefined;

  return (
    <Modal title={plan?.same ? (toHome ? m.titleTakeSame : m.titleSendSame) : toHome ? m.titleTake : m.titleSend} onClose={finish} wide footer={footer}>
      <div className="migrate">
        <SaveCompare there={sourceSide} here={targetSide} />
        {phase === "done" ? (
          result
        ) : (
          <>
            {error && <div className="banner banner-bad">{error}</div>}
            {hasTarget && !plan && !error && (
              <div className="mig-loading">
                <Spinner /> <span className="muted">{m.reading}</span>
              </div>
            )}
            {plan && rows()}
            {blockerRow}
            {notes}
            {keepLine}
          </>
        )}
      </div>
      {linking && homeMember && (
        <LinkDialog
          overview={overview}
          current={homeMember}
          onClose={() => setLinking(false)}
          onLinked={async (key) => {
            setLinking(false);
            const v = key ? membersOf(overview).find((x) => x.key === key) : undefined;
            if (v) {
              setAdded((l) => [...l, v]);
              if (v.game) setTargetKey(v.key);
            }
          }}
        />
      )}
    </Modal>
  );
}

function whyText(why: string, xbox: boolean): string {
  const w = msg().migration.why;
  switch (why) {
    case "noSlot":
      return w.noSlot(xbox);
    case "taken":
      return w.taken;
    case "mismatch":
      return w.mismatch;
    case "notSave":
      return w.notSave;
    case "storeFile":
      return w.storeFile;
    case "unsafe":
      return w.unsafe;
    case "unkept":
      return w.unkept;
    default:
      return w.skipped;
  }
}
