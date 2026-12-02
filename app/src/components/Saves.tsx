// The "Saves" tab of a game (docs/archive/plan-v2.md, 10.2), grouped by where the
// saves come from (docs/archive/plan-positioning.md §7, S1). First "here": the save
// this device is at, the newest one of each platform and the ones the user
// keeps, everything else folded away under "automatic saves". Then one group
// per other source on the game's card (another version, the Switch, an
// emulator, a device that keeps its own), each save compared with the one
// here. One action per row: make it the current one, or take it here.
// The game's own saves are drawn as a branch tree (SaveTree.tsx): every row
// has the same columns (platform, when, device, play time, how it compares
// with the save here, size), the newest dozen first and the earlier ones
// folded away. The star keeps a save as a named backup. Several can be chosen
// at once to keep or delete them together.
import { useCallback, useEffect, useMemo, useState } from "react";
import {
  api,
  BatchResult,
  errorText,
  GameView,
  LineKind,
  Overview,
  PlatformMark as Mark,
  SaveSource,
  SaveSources,
  SnapshotList,
  SnapshotMeta,
  SnapshotSummary,
  TrashedSnapshot,
  UnsentSave,
} from "../api";
import { bytes, dateTime, duration, outcomeText, triggerLabel } from "../format";
import { msg, useT } from "../i18n";
import { cmpOf, Delta, DeviceChip, PlayDelta, playedOf, SourceHead, When } from "./kit";
import { MigrateDialog } from "./Migrate";
import { membersOf } from "./SaveLibrary";
import { sourceWhat, useTakeHere, versionOf } from "./SaveSources";
import { layoutTree, TreeCell } from "./SaveTree";
import { Alert, Badge, BulkBar, Button, Empty, Hint, Icon, Menu, MenuItem, Skeleton, Tick, useUi } from "./ui";

/**
 * What "设为当前" does, in the words every place that does it uses: the saves
 * here are replaced by `s` (who saved it, when), what that does beyond this
 * device (`line`: it becomes the newest of the line the game follows here),
 * the warnings that matter for this write, and that the saves here are kept
 * first.
 */
export function MakeCurrentText({
  game,
  s,
  line,
  tooNew,
}: {
  game: { name: string; store?: GameView["store"]; xboxContainers?: boolean };
  s: SnapshotSummary;
  line: LineKind;
  /** Saved on another platform by a newer game than the one here. */
  tooNew: boolean;
}) {
  const t = useT();
  const v = t.saves;
  // Steam Cloud keeps this game's saves too, and will notice they changed.
  const steamToo = !!game.store && game.store.mode !== "managed";
  const warnings = [tooNew ? v.tooNew(s.gameVersion ?? "?") : null, game.xboxContainers ? v.xboxNote : null, steamToo ? t.steamCloud.restoreNote : null].filter(
    (w): w is string => !!w,
  );
  return (
    <>
      <p>
        {v.makeCurrentText(game.name, s.deviceName, dateTime(s.createdAt))}
        {v.makeCurrentReach[line]}
      </p>
      {warnings.map((w) => (
        <p key={w} className="caption warn">
          <Icon name="warn" size={14} />
          {w}
        </p>
      ))}
      <p className="caption">
        <Icon name="shield" size={14} />
        {t.kit.keptFirst}
      </p>
    </>
  );
}

/** Days a deleted save stays in 「最近删除」 (cloud::TRASH_DAYS). */
const TRASH_DAYS = 30;

/** The tree's newest rows shown at first; the earlier ones open with a click. */
const TREE_FIRST = 12;

/** Where a save comes from, as its platform's logo (its name on hover): the same narrow column in every row, empty for saves from before platforms were recorded. */
function SavePlat({ mark }: { mark?: Mark | null }) {
  const [failed, setFailed] = useState(false);
  return (
    <span className="save-plat" title={mark?.label}>
      {mark?.logo && !failed ? <img src={mark.logo} alt="" width={18} height={18} onError={() => setFailed(true)} /> : mark ? <Icon name="gamepad" size={16} /> : null}
    </span>
  );
}

function daysLeft(d: TrashedSnapshot): number {
  return Math.max(0, TRASH_DAYS - Math.floor((Date.now() - Date.parse(d.deletedAt)) / 86_400_000));
}

/** Kept beside the history: the saves a restore replaced, the losing side of a conflict. */
export const isSide = (s: SnapshotSummary) => s.side ?? (s.trigger === "pre-restore" || s.trigger === "conflict-keep");
/** A save someone else exported, taken in here: beside the history as well, but nothing it replaced. Its device column says so. */
const isShared = (s: SnapshotSummary) => s.trigger === "shared";

interface Row {
  s: SnapshotSummary;
}

/**
 * The rows of the saves here shown first, and the ones folded away.
 * `current`: the save the saves here are ({@link currentOf}); the one this
 * device synced last comes first either way.
 */
export function arrange(data: SnapshotList, cloudOnly: boolean, localHash?: string | null): { top: Row[]; auto: Row[]; current: string | null } {
  const list = data.snapshots;
  const current = cloudOnly ? null : (currentOf(data, localHash)?.id ?? null);
  const top: Row[] = [];
  const shown = new Set<string>();
  const add = (s: SnapshotSummary) => {
    if (shown.has(s.id)) return;
    shown.add(s.id);
    top.push({ s });
  };
  const at = list.find((s) => s.id === current) ?? (cloudOnly ? undefined : syncedOf(data));
  if (at) add(at);
  // The newest of each platform; the line's newest save is one of them.
  const platforms = new Set<string>();
  for (const s of list) {
    const p = s.platform ?? "";
    if (isSide(s) || platforms.has(p)) continue;
    platforms.add(p);
    add(s);
  }
  for (const s of list) if (s.locked) add(s);
  return { top, auto: list.filter((s) => !shown.has(s.id)).map((s) => ({ s })), current };
}

/** A game's list of saves, read when `key` or `stamp` changes (not at all while `skip`). */
export interface SnapshotsState {
  data: SnapshotList | null;
  error: string | null;
  reload: () => Promise<void>;
}

export function useSnapshotList(key: string, stamp: unknown = 0, skip = false): SnapshotsState {
  const [data, setData] = useState<SnapshotList | null>(null);
  const [error, setError] = useState<string | null>(null);
  const reload = useCallback(async () => {
    try {
      setData(await api.snapshots(key));
      setError(null);
    } catch (e) {
      setError(errorText(e));
    }
  }, [key]);
  useEffect(() => {
    if (!skip) reload();
  }, [reload, stamp, skip]);
  return { data, error, reload };
}

/**
 * The save that is this device's saves as they are now: one whose content is
 * what the latest scan found here (`localHash`, `StatusReport.localHash`) —
 * the one this device synced last when that is it, else the newest such.
 * `null` when the saves here are none of them (progress not uploaded yet, no
 * saves here) or weren't looked at: then no save is "current" (as
 * `sync::current_of`).
 */
export function currentOf(data: SnapshotList | null, localHash?: string | null): SnapshotSummary | null {
  if (!data || !localHash) return null;
  const same = data.snapshots.filter((s) => s.contentHash === localHash);
  return same.find((s) => s.id === data.lastSyncedId) ?? [...same].sort((a, b) => Date.parse(b.createdAt) - Date.parse(a.createdAt))[0] ?? null;
}

/** The save this device synced last, as far as the list has it: what it was at then, not necessarily now. */
export function syncedOf(data: SnapshotList | null): SnapshotSummary | null {
  return data?.snapshots.find((s) => s.id === data.lastSyncedId) ?? null;
}

/**
 * A game's saves in the cloud. `cloudOnly`: a game this PC doesn't have
 * (only exporting and sending to another version work).
 */
export function Saves({
  game,
  overview,
  disabled,
  cloudOnly,
  sources,
  onChanged,
  onApplied,
  list,
  localHash,
}: {
  /** `xboxContainers`: its saves are written into the Xbox app's containers, which is experimental. */
  game: { key: string; name: string; store?: GameView["store"]; xboxContainers?: boolean };
  overview: Overview;
  /** The game is running: nothing that changes its saves. */
  disabled: boolean;
  cloudOnly?: boolean;
  /** The other sources of the game's saves (read by the game page, which shows the hint row from them too). An extra: the tab works without. */
  sources?: SaveSources | null;
  onChanged: () => Promise<void>;
  /** After saves were sent to `target` (another version of the game). */
  onApplied?: (target: string) => Promise<void>;
  /** The list, when the page reads it already (the game page shows the current save at its top). */
  list?: SnapshotsState;
  /** The content of the saves here as the last check found them (`StatusReport.localHash`): which save is "current". */
  localHash?: string | null;
}) {
  const ui = useUi();
  const t = useT();
  const v = t.saves;
  const own = useSnapshotList(game.key, 0, !!list);
  const { data, error, reload: load } = list ?? own;
  const [open, setOpen] = useState<string | null>(null);
  const [meta, setMeta] = useState<Record<string, SnapshotMeta>>({});
  const [sending, setSending] = useState<{ key: string; name: string; snapshot: SnapshotSummary } | null>(null);
  // The tree's earlier rows, folded away at first.
  const [allRows, setAllRows] = useState(false);
  const [trashOpen, setTrashOpen] = useState(false);
  const [trash, setTrash] = useState<TrashedSnapshot[] | null>(null);
  // Choosing several of the game's own saves (「选择」): which, by id.
  const [selecting, setSelecting] = useState(false);
  const [picked, setPicked] = useState<ReadonlySet<string>>(() => new Set());
  // A version whose saves this one can't use (another console's, linked as
  // one game by hand) isn't offered here: the version bar still shows it.
  const groups = cloudOnly ? [] : (sources?.sources ?? []).filter((s) => s.take.kind !== "never");
  const tooNew = useMemo(() => [...(data?.tooNew ?? []), ...(sources?.tooNew ?? [])], [data, sources]);
  const takeHere = useTakeHere(game, overview, onChanged, tooNew);

  const loadTrash = useCallback(async () => {
    try {
      setTrash(await api.deletedSnapshots(game.key));
    } catch (e) {
      setTrash([]);
      ui.toast(errorText(e), "bad");
    }
  }, [game.key, ui]);

  const { current } = useMemo(() => (data ? arrange(data, !!cloudOnly, localHash) : { current: null }), [data, cloudOnly, localHash]);
  // The branch tree, when there is more than one save to draw.
  const tree = useMemo(() => (data && data.snapshots.length > 1 ? layoutTree(data.snapshots) : null), [data]);
  const marks: Record<string, Mark> = useMemo(() => ({ ...(sources?.platforms ?? {}), ...(data?.platforms ?? {}) }), [data, sources]);
  // Also with one game in the library: the dialog offers the game's versions installed here that aren't added yet.
  const canSend = membersOf(overview).length > 1 || !cloudOnly;

  const pick = (id: string) =>
    setPicked((p) => {
      const n = new Set(p);
      if (n.has(id)) n.delete(id);
      else n.add(id);
      return n;
    });
  const stopSelecting = () => {
    setSelecting(false);
    setPicked(new Set());
  };

  /** What a batch did, in one Toast: how many, and why the others weren't. */
  const batchToast = (done: string, r: BatchResult) => {
    const v2 = msg().saves;
    const rest = r.refused > 0 ? `\n${v2.refused(r.refused, r.reason ?? "")}` : "";
    ui.toast(done + rest, r.refused > 0 ? (r.done > 0 ? "warn" : "bad") : "ok");
  };

  /** 「转为备份」 / 「取消备份」 for the chosen saves. */
  const keepChosen = async (ids: string[], kept: boolean) => {
    try {
      const r = await api.keepSnapshots(game.key, ids, kept);
      batchToast(kept ? msg().saves.keptMany(r.done) : msg().saves.unkeptMany(r.done), r);
      await load();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  /** 「删除」 the chosen saves: asked first, into 「最近删除」; the newest and the backups stay. */
  const deleteChosen = async (ids: string[]) => {
    const v2 = msg().saves;
    const ok = await ui.confirm({ title: v2.deleteManyTitle(ids.length), text: v2.deleteManyText, confirm: v2.delete, danger: true });
    if (!ok) return;
    try {
      const r = await api.deleteSnapshots(game.key, ids);
      batchToast(v2.deletedMany(r.done), r);
      setPicked(new Set());
      await load();
      if (trashOpen) await loadTrash();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const toggle = async (id: string) => {
    if (open === id) return setOpen(null);
    setOpen(id);
    if (!meta[id]) {
      try {
        const m = await api.snapshot(game.key, id);
        setMeta((x) => ({ ...x, [id]: m }));
      } catch (e) {
        ui.toast(errorText(e), "bad");
      }
    }
  };

  const act = async (f: () => Promise<unknown>, ok?: string) => {
    try {
      await f();
      if (ok) ui.toast(ok);
      await load();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const undo = async () => {
    try {
      await api.undoReplace(game.key);
      ui.toast(msg().saves.undone);
      await onChanged();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  /**
   * The one action that replaces the saves on this PC, so the one that asks
   * first: what it replaces them with, and what it does beyond this device
   * (the save becomes the newest of the line the game follows here, so the
   * devices on that line get it next; a line of this device's own reaches
   * nobody else). Warnings that matter for the write are in the question.
   */
  const makeCurrent = async ({ s }: Row) => {
    const line = data?.line ?? "shared";
    const ok = await ui.confirm({
      title: v.makeCurrentTitle,
      text: <MakeCurrentText game={game} s={s} line={line} tooNew={tooNew.includes(s.id)} />,
      confirm: v.makeCurrent,
    });
    if (!ok) return;
    try {
      const o = await api.restore(game.key, s.id);
      const m = msg().saves;
      // Written here; the version that makes it the line's newest may still wait for the cloud.
      if (o.kind === "queued") ui.toast(m.madeCurrentQueued(line !== "own"), "info", { label: m.undo, run: undo });
      else if (o.kind === "pulled" || o.kind === "uploaded") ui.toast(m.madeCurrent, "ok", { label: m.undo, run: undo });
      else ui.toast(outcomeText(o, game.name), "info");
      await onChanged();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const keep = async (s: SnapshotSummary) => {
    if (s.locked) return act(() => api.setSnapshot(game.key, s.id, { locked: false }), msg().saves.unkept);
    const fallback = msg().game.backupDefault((data?.snapshots.filter((x) => x.locked).length ?? 0) + 1);
    const name = await ui.prompt({ title: v.keepTitle, text: v.keepText, value: fallback, placeholder: v.renamePlaceholder, confirm: v.keep });
    if (name === null) return;
    await act(() => api.setSnapshot(game.key, s.id, { comment: name.trim() || fallback, locked: true }), msg().saves.kept);
  };

  const rename = async (s: SnapshotSummary) => {
    const name = await ui.prompt({ title: v.renameTitle, text: v.renameText, value: s.locked ? s.comment : "", placeholder: v.renamePlaceholder });
    if (name === null) return;
    await act(() => api.setSnapshot(game.key, s.id, { comment: name, locked: true }), msg().saves.kept);
  };

  const remove = async (s: SnapshotSummary) => {
    const ok = await ui.confirm({ title: v.deleteTitle, text: v.deleteText(s.deviceName, dateTime(s.createdAt)), confirm: v.delete, danger: true });
    if (!ok) return;
    await act(() => api.deleteSnapshot(game.key, s.id), msg().saves.deleted);
    if (trashOpen) await loadTrash();
  };

  const exportZip = async (s: SnapshotSummary) => {
    try {
      const p = await api.exportSnapshot(game.key, s.id);
      if (p) ui.toast(msg().saves.exported(p));
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  /** A version this PC couldn't upload complete: what it has of it, as a zip. */
  const exportUnsent = async (u: UnsentSave) => {
    try {
      const p = await api.exportUnsent(game.key, u.id);
      if (p) ui.toast(msg().saves.exported(p));
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const dismissUnsent = (u: UnsentSave) => act(() => api.dismissUnsent(game.key, u.id));

  /** Take in a save someone exported: it shows among the kept ones, and nothing else changes. */
  const importShared = async () => {
    try {
      if ((await api.importSharedSave(game.key)) === null) return;
      ui.toast(msg().saves.imported);
      await load();
      await onChanged();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const toggleTrash = async () => {
    setTrashOpen(!trashOpen);
    if (!trashOpen) await loadTrash();
  };

  const restoreDeleted = async (d: TrashedSnapshot) => {
    try {
      await api.restoreDeletedSnapshot(game.key, d.snapshot.id);
      ui.toast(msg().saves.putBack);
      await Promise.all([load(), loadTrash()]);
      await onChanged();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const purge = async (d: TrashedSnapshot) => {
    const ok = await ui.confirm({ title: v.purgeTitle, text: v.purgeText(d.snapshot.deviceName, dateTime(d.snapshot.createdAt)), confirm: v.purge, danger: true });
    if (!ok) return;
    try {
      await api.purgeDeletedSnapshot(game.key, d.snapshot.id);
      ui.toast(msg().saves.purged);
      await loadTrash();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  if (overview.cloud.kind === "none") return <Empty icon="cloud" title={v.noCloud} />;
  if (error) return <Alert tone="bad">{error}</Alert>;
  if (!data) return <Skeleton count={4} />;
  const unsent = cloudOnly ? [] : (data.unsent ?? []);
  if (data.snapshots.length === 0 && groups.length === 0 && unsent.length === 0) return <Empty icon="cloud" title={v.empty} />;

  const more = (s: SnapshotSummary, isHead: boolean): MenuItem[] => {
    const items: MenuItem[] = [];
    // Nothing can be taken from a version that misses a pack.
    const missing = s.incomplete ? v.incompleteNoUse : undefined;
    if (!cloudOnly) items.push({ label: v.rename, icon: "edit", onClick: () => rename(s) });
    items.push({ label: open === s.id ? v.hideFiles : v.showFiles, icon: "folder", onClick: () => toggle(s.id) });
    items.push({ label: v.export, icon: "download", disabled: !!missing, title: missing, onClick: () => exportZip(s) });
    if (canSend) items.push({ label: v.sendTo, icon: "transfer", disabled: !!missing, title: missing, onClick: () => setSending({ key: game.key, name: game.name, snapshot: s }) });
    if (!cloudOnly) {
      // An incomplete newest version is nobody's current progress, and may go.
      const why = s.locked ? v.deleteKept : isHead && !s.incomplete ? v.deleteNewest : undefined;
      items.push({ label: v.delete, icon: "trash", danger: true, divider: true, disabled: !!why, title: why, onClick: () => remove(s) });
    }
    return items;
  };

  /** A version this PC made and couldn't upload complete: listed as this PC's, once, until dismissed. */
  const unsentRow = (u: UnsentSave) => (
    <div key={`unsent/${u.id}`} className="save side">
      <div className="save-row">
        <div className="save-main" title={dateTime(u.createdAt)}>
          <SavePlat mark={marks[u.platform ?? ""]} />
          <span className="save-when">
            <When at={u.createdAt} strong />
            <Badge tone="warn">{v.unsent}</Badge>
            <Hint text={v.unsentHint} />
          </span>
          <DeviceChip name={overview.deviceName} here />
          <span />
          <span />
          <span className="muted save-size">{bytes(u.totalSize)}</span>
        </div>
        <div className="save-actions">
          <Button small onClick={() => exportUnsent(u)}>
            {v.export}
          </Button>
          <button className="icon-btn" title={v.dismiss} onClick={() => dismissUnsent(u)}>
            <Icon name="x" size={16} />
          </button>
        </div>
      </div>
    </div>
  );

  // A save with the same content as the saves here is that save. Deltas are
  // measured from it, else from the save this device synced last.
  const here = data.snapshots.find((s) => s.id === current) ?? (cloudOnly ? undefined : (syncedOf(data) ?? undefined));
  const currentHash = current ? here?.contentHash : undefined;
  const isCurrentSave = (s: SnapshotSummary) => s.id === current || (!!currentHash && s.contentHash === currentHash);
  const row = ({ s }: Row) => {
    const isCurrent = isCurrentSave(s);
    const isHead = s.head ?? s.id === data.headId;
    const mine = s.deviceId === overview.deviceId;
    const named = s.locked && !!s.comment;
    const id = s.id;
    const incomplete = !!s.incomplete;
    const main = (
      <>
        <SavePlat mark={marks[s.platform ?? ""]} />
        <span className="save-when">
          {named ? <b>{s.comment}</b> : <When at={s.createdAt} strong />}
          {named ? <When at={s.createdAt} /> : s.comment && <span className="muted">{s.comment}</span>}
          {isSide(s) && !isShared(s) && <Badge tone="muted">{v.replaced}</Badge>}
          {incomplete && (
            <>
              <Badge tone="warn">{v.incomplete}</Badge>
              <Hint text={v.incompleteHint} />
            </>
          )}
        </span>
        <DeviceChip name={s.deviceName} here={mine} />
        <span className="save-play" title={v.playTitle}>
          {s.playtime != null && s.playtime > 0 && duration(s.playtime)}
          {!isCurrent && !cloudOnly && s.id !== here?.id && <PlayDelta secs={playedOf(s, here)} />}
        </span>
        <span className="save-delta">
          {/* Newer than where this device is (another device played on): how much. */}
          {!isCurrent && !cloudOnly && !isSide(s) && s.id !== here?.id && <Delta cmp={cmpOf(s, here)} quiet />}
        </span>
        <span className="muted save-size">{bytes(s.totalSize)}</span>
      </>
    );
    const title = `${dateTime(s.createdAt)} · ${triggerLabel(s.trigger)}`;
    const on = selecting && picked.has(id);
    return (
      <div key={id} className={`save${(isSide(s) && !isShared(s)) || incomplete ? " side" : ""}${open === s.id ? " open" : ""}${on ? " picked" : ""}`}>
        <div className="save-row">
          {selecting ? (
            // While choosing, the row chooses (its files and actions stay where they are). Not a
            // <button>: an incomplete save's "?" is inside it.
            <div
              className="save-main save-pick"
              role="button"
              tabIndex={0}
              onClick={() => pick(id)}
              onKeyDown={(e) => {
                if (e.target === e.currentTarget && (e.key === "Enter" || e.key === " ")) {
                  e.preventDefault();
                  pick(id);
                }
              }}
              title={title}
              aria-pressed={on}
            >
              <Tick on={on} />
              {main}
            </div>
          ) : incomplete ? (
            // Its "?" can't be inside a button; its files are in "More".
            <div className="save-main" title={title}>
              {main}
            </div>
          ) : (
            <button className="save-main" onClick={() => toggle(s.id)} title={title}>
              {main}
            </button>
          )}
          <div className="save-actions">
            {isCurrent ? (
              <Badge tone="ok">{v.current}</Badge>
            ) : (
              !cloudOnly && (
                <Button
                  small
                  onClick={() => makeCurrent({ s })}
                  disabled={disabled || incomplete}
                  title={incomplete ? v.incompleteNoUse : disabled ? v.running : undefined}
                >
                  {v.makeCurrent}
                </Button>
              )
            )}
            {!cloudOnly && (
              <button className={`icon-btn star${s.locked ? " on" : ""}`} title={s.locked ? v.unkeep : v.keepNamed} aria-pressed={s.locked} onClick={() => keep(s)}>
                <Icon name="star" size={16} />
              </button>
            )}
            <Menu title={v.more} items={more(s, isHead)} />
          </div>
        </div>
        {open === s.id && (
          <div className="save-files">
            {!meta[s.id] ? (
              <span className="muted">{v.reading}</span>
            ) : (
              <table className="files">
                <tbody>
                  {meta[s.id].files.map((f) => (
                    <tr key={f.path}>
                      <td>
                        <code>{f.path}</code>
                      </td>
                      <td>{bytes(f.size)}</td>
                      <td>{f.mtime ? dateTime(f.mtime) : ""}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </div>
        )}
      </div>
    );
  };

  /** A save of another source: how it compares with the one here, and taking it here. */
  const sourceRow = (src: SaveSource, s: SnapshotSummary) => {
    const same = !!currentHash && s.contentHash === currentHash;
    const named = s.locked && !!s.comment;
    const version = versionOf(s);
    const never = src.take.kind === "never" ? src.take.reason : null;
    const incomplete = !!s.incomplete;
    return (
      <div key={`${src.id}/${s.id}`} className={`save${incomplete ? " side" : ""}`}>
        <div className="save-row">
          <div className="save-main" title={`${dateTime(s.createdAt)}\n${triggerLabel(s.trigger)}`}>
            <SavePlat mark={marks[s.platform ?? ""]} />
            <span className="save-when">
              {named ? <b>{s.comment}</b> : <When at={s.createdAt} strong />}
              {named && <When at={s.createdAt} />}
              {version && <span className="version-tag">{version}</span>}
              {incomplete && (
                <>
                  <Badge tone="warn">{v.incomplete}</Badge>
                  <Hint text={v.incompleteHint} />
                </>
              )}
            </span>
            <DeviceChip name={s.deviceName} here={s.deviceId === overview.deviceId} />
            <span className="save-play" title={v.playTitle}>
              {s.playtime != null && s.playtime > 0 && duration(s.playtime)}
              {!same && <PlayDelta secs={playedOf(s, here)} />}
            </span>
            <span className="save-delta">{!same && <Delta cmp={cmpOf(s, here)} />}</span>
            <span className="muted save-size">{bytes(s.totalSize)}</span>
          </div>
          <div className="save-actions">
            {same ? (
              <Badge tone="ok">{v.current}</Badge>
            ) : (
              <Button
                small
                onClick={() => takeHere.take(src, s)}
                disabled={disabled || incomplete || !!never}
                title={incomplete ? v.incompleteNoUse : disabled ? v.running : undefined}
              >
                {t.sources.takeHere}
              </Button>
            )}
            {never && <Hint text={never} />}
            {src.key && (
              <Menu
                title={v.more}
                items={[
                  {
                    label: v.sendTo,
                    icon: "transfer",
                    disabled: incomplete,
                    title: incomplete ? v.incompleteNoUse : undefined,
                    onClick: () => setSending({ key: src.key!, name: src.name, snapshot: s }),
                  },
                ]}
              />
            )}
          </div>
        </div>
      </div>
    );
  };

  const cut = tree ? Math.max(TREE_FIRST, tree.rows.findIndex((r) => isCurrentSave(r.s)) + 1) : 0;
  // "Here" only needs saying when there are other groups.
  const newestHere = data.snapshots.find((s) => !isSide(s))?.createdAt;
  return (
    <div className="saves">
      {groups.length > 0 && sources && (
        <SourceHead
          mark={marks[sources.herePlatform]}
          name={t.sources.hereName(sources.hereName)}
          devices={[overview.deviceName]}
          mine={overview.deviceName}
          latest={newestHere}
          hint={t.sources.hereHint}
        />
      )}
      {unsent.map(unsentRow)}
      {data.snapshots.length > 1 && (
        <div className="saves-bar">
          <div className="saves-bar-end">
            {tree && <Hint text={v.treeHint} />}
            {!cloudOnly && (
              <div className="seg">
                <button className={selecting ? "on" : ""} onClick={() => (selecting ? stopSelecting() : setSelecting(true))} title={v.selectTitle} aria-pressed={selecting}>
                  <Icon name="select" size={16} />
                </button>
              </div>
            )}
          </div>
        </div>
      )}
      {tree ? (
        <div className="save-tree">
          {(allRows ? tree.rows : tree.rows.slice(0, cut)).map((r) => (
            <div key={r.s.id} className="tree-row">
              <TreeCell
                row={r}
                lanes={tree.lanes}
                kind={isCurrentSave(r.s) ? "current" : r.s.locked ? "kept" : isSide(r.s) ? "side" : "plain"}
                forks={r.joins.length + (r.above ? 1 : 0)}
              />
              {row({ s: r.s })}
            </div>
          ))}
        </div>
      ) : (
        data.snapshots.map((s) => row({ s }))
      )}
      <div className="saves-foot">
        {tree && tree.rows.length > cut && (
          <button className="link" onClick={() => setAllRows(!allRows)} aria-expanded={allRows}>
            <Icon name={allRows ? "down" : "chevron"} size={14} /> {allRows ? v.earlierHide : v.earlier(tree.rows.length - cut)}
          </button>
        )}
        {!cloudOnly && (
          <span className="saves-more">
            <button className="link" onClick={importShared}>
              <Icon name="upload" size={14} /> {v.import}
            </button>
            <Hint text={v.importHint} />
            <button className="link" onClick={toggleTrash} aria-expanded={trashOpen}>
              <Icon name="trash" size={14} /> {trashOpen && trash ? v.trashCount(trash.length) : v.trash}
            </button>
          </span>
        )}
      </div>
      {trashOpen &&
        (!trash ? (
          <span className="muted small">{v.reading}</span>
        ) : trash.length === 0 ? (
          <span className="muted small">{v.trashEmpty}</span>
        ) : (
          trash.map((d) => (
            <div key={d.snapshot.id} className="save side">
              <div className="save-row">
                <div className="save-main" title={v.deletedInfo(dateTime(d.deletedAt), d.deletedBy || "?")}>
                  <SavePlat mark={marks[d.snapshot.platform ?? ""]} />
                  <span className="save-when">
                    <When at={d.snapshot.createdAt} strong />
                    {d.reason === "incomplete" ? (
                      // Why it is here comes first; how long it stays is in the "?".
                      <>
                        <Badge tone="warn">{v.retired}</Badge>
                        <Hint text={v.retiredHint(daysLeft(d))} />
                      </>
                    ) : (
                      <Badge tone="muted">{v.daysLeft(daysLeft(d))}</Badge>
                    )}
                  </span>
                  <DeviceChip name={d.snapshot.deviceName} here={d.snapshot.deviceId === overview.deviceId} />
                  <span />
                  <span />
                  <span className="muted save-size">{bytes(d.snapshot.totalSize)}</span>
                </div>
                <div className="save-actions">
                  <Button small onClick={() => restoreDeleted(d)}>
                    {v.putBackAction}
                  </Button>
                  <button className="icon-btn danger" title={v.purge} onClick={() => purge(d)}>
                    <Icon name="trash" size={16} />
                  </button>
                </div>
              </div>
            </div>
          ))
        ))}
      {groups.map((src) => (
        <div key={src.id} className="save-source">
          <SourceHead
            mark={marks[src.platform]}
            name={src.name}
            device={src.kind === "device"}
            devices={src.devices}
            latest={src.snapshots[0]?.createdAt}
            convert={src.take.kind === "convert" ? t.sources.convertHint(src.take.how) : null}
            tag={src.kind === "device" ? t.sources.ownTag : src.kind === "shared" ? t.sources.sharedTag : null}
            hint={sourceWhat(src)}
          />
          {src.snapshots.map((s) => sourceRow(src, s))}
        </div>
      ))}
      {sending && (
        <MigrateDialog
          overview={overview}
          from={{ key: sending.key, snapshot: sending.snapshot }}
          home={game.key}
          onClose={() => setSending(null)}
          onChanged={onChanged}
          onDone={async (target) => {
            setSending(null);
            if (target === game.key) await onChanged();
            else await onApplied?.(target);
          }}
        />
      )}
      {takeHere.dialog}
      {selecting &&
        (() => {
          // The saves that can be chosen: the ones shown.
          const choosable = (tree ? (allRows ? tree.rows : tree.rows.slice(0, cut)).map((r) => r.s) : data.snapshots).map((x) => x.id);
          const ids = choosable.filter((id) => picked.has(id));
          const allKept = ids.length > 0 && ids.every((id) => data.snapshots.find((x) => x.id === id)?.locked);
          return (
            <BulkBar count={ids.length} total={choosable.length} onAll={() => setPicked(new Set(choosable))} onNone={() => setPicked(new Set())} onClose={stopSelecting}>
              <Button small icon="star" disabled={ids.length === 0} onClick={() => keepChosen(ids, !allKept)}>
                {allKept ? v.unkeep : v.keep}
              </Button>
              <Button small kind="danger" icon="trash" disabled={ids.length === 0} onClick={() => deleteChosen(ids)}>
                {v.delete}
              </Button>
            </BulkBar>
          );
        })()}
    </div>
  );
}
