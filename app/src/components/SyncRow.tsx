// 「同步」 on a game's page (docs/ui-design.md): which devices and which
// versions of the game sync with each other. Marks joined by a line sync one
// progress; a switch on a mark turns it on or off. The same version on your
// devices and versions with the same saves on other platforms are on by
// themselves (crates/core/src/versions.rs says when, and does it). A version
// whose saves are in another format is off until it is turned on: that takes
// one conversion by hand first (「存档转换」, where its mark then leads), and
// every sync converts from then on.
//
// `useGameSync` has the marks and does the switching, for the game page
// (`SyncRow`) and the big screen's settings of a game.
import { useCallback, useEffect, useRef, useState } from "react";
import { api, errorText, type GameDevices, type GameSync, type Outcome, type Overview, type PlatformMark as Mark, type SyncBlock, type SyncDevice, type SyncRow as Row, type SyncVersion } from "../api";
import { outcomeText } from "../format";
import { msg, useT } from "../i18n";
import { onlyBackedUp } from "../syncRule";
import { useFlip } from "../useFlip";
import { DeviceChip, learnDeviceKinds, PlatformMark } from "./kit";
import { familyOf, variantLabel } from "./SaveLibrary";
import { Hint, Icon, type MenuItem, Spinner, useUi } from "./ui";

/** What names the mark of another version (`SyncVersion.id`) among the marks. */
export const versionMark = (version: string) => `ver:${version}`;

/** One mark of the row: this device, another device with the same version, or another version. */
export interface SyncNode {
  id: string;
  kind: "here" | "device" | "version";
  /** The program another version runs in, with the player's name for saves on a Switch. */
  program?: { mark: Mark | null; label: string };
  device?: { name: string; kind?: string; here?: boolean };
  /** It is on several devices: how many. */
  count?: number;
  /** Joined with this device, with each other only (this device's sync is off), with nobody. */
  joined: "mine" | "others" | null;
  /** Its switch; without one there is nothing to turn on or off here. */
  checked?: boolean;
  /** Why the switch can't be used now. */
  locked?: string;
  busy?: boolean;
  /** Its saves are in another format: syncing with it converts them. */
  converts?: boolean;
  /** Why this version can't be turned on. */
  block?: SyncBlock;
  /** Its state in a word, where no switch says it. */
  tag?: string;
  /** What that means, on hover. */
  title: string;
  /** What a click does: the switch, or saying why there is none. */
  act?: () => void;
}

interface Props {
  overview: Overview;
  current: string;
  /** The game is running: nothing can be switched now. */
  disabled?: boolean;
  onChanged: () => Promise<void>;
  /** Open another version's page. */
  onOpen: (key: string) => void;
  /** Open 「存档转换」, to bring the progress of another version (its `SyncVersion.id`) into this one. */
  onConvert: (other: string) => void;
  /** For a game Steam installed: let Ludonimbus sync it instead of Steam Cloud. */
  onTakeOver?: () => void;
}

/** Whether the game `key` can now sync with a version whose saves are in another format: asked after a conversion by hand, which that takes first. */
export const canSyncNow = (key: string) =>
  api.gameSync(key).then(
    (s) => s.row.versions.some((v) => v.converts && !v.on && !v.block),
    () => false,
  );

/** What each game's row said last: shown at once when its page opens again, and while the cloud can't be reached. */
const seen = new Map<string, GameSync>();

/** Nothing to tell about: the row shows how it stands now. */
const PLAIN: Outcome["kind"][] = ["upToDate", "uploaded", "nothingToSave"];

/** The row as it will be once the switch just turned is through. */
function ahead(row: Row, turning: { id: string; on: boolean } | null): Row {
  if (!turning) return row;
  if (turning.id === "here") return { ...row, with: turning.on ? "everyone" : "nobody", followed: false };
  return { ...row, versions: row.versions.map((v) => (v.id === turning.id ? { ...v, on: turning.on } : v)) };
}

/**
 * Who a game syncs with, for its page and the big screen: the marks, their
 * switches, and the rows for a menu that only some games have (syncing with
 * a few devices that keep a progress of their own).
 */
export function useGameSync({ overview, current, disabled, onChanged, onOpen, onConvert, onTakeOver }: Props) {
  const t = useT();
  const s = t.savelib;
  const ui = useUi();
  const members = familyOf(overview, current);
  const game = overview.games.find((g) => g.key === current);
  const hasCloud = overview.cloud.kind !== "none";
  const reads = !!game && hasCloud;

  const [sync, setSync] = useState<GameSync | null>(() => seen.get(current) ?? null);
  const [loading, setLoading] = useState(false);
  const [devs, setDevs] = useState<GameDevices | null>(null);
  const [turning, setTurning] = useState<{ id: string; on: boolean } | null>(null);
  // Only the newest answer counts.
  const asked = useRef(0);
  const load = useCallback(async () => {
    if (!reads) return;
    const n = ++asked.current;
    setLoading(true);
    try {
      const v = await api.gameSync(current);
      learnDeviceKinds([...v.row.devices, ...v.row.versions.flatMap((x) => x.devices)]);
      seen.set(current, v);
      if (n === asked.current) setSync(v);
    } catch {
      // The cloud can't be reached: what it said last stays.
    } finally {
      if (n === asked.current) setLoading(false);
    }
  }, [current, reads]);
  // Read again when a sync changed where the game is, and when a version came or went.
  const family = members.map((m) => `${m.key}:${m.game?.lastSyncAt ?? ""}`).join("|");
  const mode = `${game?.store?.mode ?? ""}/${game?.autoSync ?? ""}`;
  useEffect(() => void load(), [load, family, mode]);
  useEffect(() => {
    if (!reads) return setDevs(null);
    let live = true;
    api.gameDevices(current).then(
      (d) => {
        learnDeviceKinds(d.devices.map((x) => ({ name: x.device, kind: x.kind })));
        if (live) setDevs(d);
      },
      () => live && setDevs(null),
    );
    return () => void (live = false);
  }, [current, reads, family]);

  /** Turn a switch: it moves at once, and back when that didn't work. What happened to the saves is said, plain success isn't: the row shows it. */
  const turn = async (id: string, on: boolean, f: () => Promise<Outcome>) => {
    if (turning) return;
    setTurning({ id, on });
    try {
      const o = await f();
      await load();
      setTurning(null);
      if (!PLAIN.includes(o.kind)) ui.toast(outcomeText(o, game?.name), o.kind === "conflict" ? "warn" : o.kind === "pulled" ? "ok" : "info");
      await onChanged();
    } catch (e) {
      setTurning(null);
      ui.toast(errorText(e), "bad");
    }
  };

  // Steam Cloud syncs this version between the devices, or nothing does: Ludonimbus only keeps versions of its saves.
  const bySteam = !!game?.store && game.store.mode !== "managed";
  const byNobody = !!game && onlyBackedUp(game);
  const [label, hint] = byNobody ? [s.syncRowBackup, s.syncHintBackup] : bySteam ? [s.syncRowSteam, s.syncHintSteam] : [s.syncRow, s.syncHint];
  const row = sync && ahead(sync.row, turning);
  const locked = disabled ? s.running : undefined;
  const busy = turning && (turning.id === "here" ? "here" : versionMark(turning.id));

  const nodes = game ? marks() : [];
  function marks(): SyncNode[] {
    const everyone = !row || row.with === "everyone";
    // No line to a device whose progress never comes here.
    const ours = byNobody ? null : "mine";
    const here: SyncNode = { id: "here", kind: "here", device: { name: overview.deviceName, here: true }, joined: row?.with === "nobody" ? null : ours, title: s.hereOnly(overview.deviceName) };
    if (!row) return [here];

    // This device's own switch: there once another device has this version, or while it is off.
    if (!everyone || (row.devices.length > 0 && !bySteam)) {
      const on = row.with !== "nobody";
      here.checked = on;
      here.title = row.with === "few" ? s.hereFew : on ? s.hereOn : s.hereOff;
      here.locked = locked;
      // They came to the progress this device kept to itself: they can leave, it can't.
      if (row.followed) here.title = here.locked = s.hereFollowed(row.devices.filter((d) => d.on).map((d) => d.name).join(s.comma));
      here.act = () => void turn("here", !on, () => api.useLine(current, { kind: on ? "independent" : "shared" }));
    }

    const devices = row.devices.map((d): SyncNode => {
      const shares = d.on && row.with !== "nobody" ? "mine" : (row.with === "nobody" ? d.on : !d.line && row.with === "few") ? "others" : null;
      return {
        id: `dev:${d.name}:${d.key ?? ""}`,
        kind: "device",
        device: { name: d.name, kind: d.kind },
        joined: shares === "mine" ? ours : shares,
        tag: shares ? undefined : s.offTag,
        title: shares === "mine" ? (bySteam ? d.name : s.deviceOn(d.name)) : shares ? s.deviceOthers(d.name) : s.deviceOff(d.name),
      };
    });

    const versions = row.versions.map((v): SyncNode => versionNode(v));
    const rank = (n: SyncNode) => (n.joined === "mine" ? 0 : n.joined ? 1 : !n.block ? 2 : n.block === "convert" ? 3 : 4);
    // Sorting keeps the order of those that stand alike.
    return [here, ...[...devices, ...versions].sort((a, b) => rank(a) - rank(b)), ...waiting()].map((n) => ({ ...n, busy: n.id === busy }));

    function versionNode(v: SyncVersion): SyncNode {
      const mark = sync!.platforms[v.platform] ?? null;
      const label = mark?.label ?? v.platform;
      const name = s.versionName(label, v.name ?? null);
      // Every device that has it keeps its own progress: nothing of it arrives here.
      const apart = v.on && v.devices.length > 0 && v.devices.every((d) => !d.on);
      const at = v.devices.map((d) => (d.key ? s.here : d.name) + (d.on ? "" : s.offAfter));
      const block = v.on ? undefined : v.block;
      const where = v.devices.length > 1 || apart ? at.join(s.comma) : "";
      const node: SyncNode = {
        id: versionMark(v.id),
        kind: "version",
        program: { mark, label: v.name ? `${label} · ${v.name}` : label },
        ...whereOf(v.devices, label),
        joined: v.on && !apart ? (everyone ? "mine" : "others") : null,
        converts: v.converts && (!block || block === "convert"),
        block,
        tag: block ? s.block[block].tag : apart ? s.offTag : undefined,
        title: [block ? s.block[block].title(name) : v.on ? s.versionOn(name) : s.versionOff(name), !block && v.converts ? s.versionConverts : "", where].filter(Boolean).join("\n"),
      };
      if (block) {
        // That is something to do, and where.
        node.act = block === "convert" ? () => onConvert(v.id) : () => why(block, v, node.title);
        return node;
      }
      node.checked = v.on;
      node.locked = everyone ? locked : s.hereFirst;
      node.act = () => void turn(v.id, !v.on, () => api.turnSync(current, v.id, !v.on));
      return node;
    }

    /** One device by name, several by how many. */
    function whereOf(list: SyncDevice[], label: string): Pick<SyncNode, "device" | "count"> {
      if (list.length > 1) return { count: list.length };
      const d = list[0];
      // A Switch called 「Switch」 says nothing beside its program's name.
      if (!d || d.name === label) return {};
      return { device: { name: d.key ? s.here : d.name, kind: d.kind } };
    }

    /** Devices and versions that have the game and never synced it: nothing to switch before that. */
    function waiting(): SyncNode[] {
      const names = new Set([...row!.devices, ...row!.versions.flatMap((v) => v.devices)].map((d) => d.name));
      const keys = new Set(row!.versions.flatMap((v) => v.devices.flatMap((d) => d.key ?? [])));
      const there = (devs?.devices ?? [])
        .filter((d) => !names.has(d.device))
        .map((d): SyncNode => {
          const mark = devs?.platforms[d.platform] ?? null;
          return {
            id: `new:${d.device}`,
            kind: "device",
            program: mark && d.platform !== sync!.platform ? { mark, label: mark.label } : undefined,
            device: { name: d.device, kind: d.kind },
            joined: null,
            tag: d.added ? s.waitTag : s.notAdded,
            title: d.added ? s.waitDevice(d.device) : s.deviceInstalled(d.device),
          };
        });
      const mine = members
        .filter((m) => m.game && m.key !== current && !keys.has(m.key))
        .map((m): SyncNode => {
          const label = variantLabel(m);
          return { id: `lib:${m.key}`, kind: "version", program: { mark: { label, logo: m.source.logo }, label }, device: { name: s.here }, joined: null, tag: s.waitTag, title: s.waitHere(s.versionName(label, null)) };
        });
      return [...mine, ...there];
    }

    /** A version that can't be turned on: why, and what there is instead. */
    function why(block: Exclude<SyncBlock, "convert">, v: SyncVersion, text: string) {
      const open = v.devices.find((d) => d.key)?.key;
      const b = msg().savelib.block[block];
      const run = block === "steamCloud" && bySteam ? onTakeOver : (block === "xbox" || block === "steamCloud") && open ? () => onOpen(open) : undefined;
      ui.toast(text.split("\n")[0], "info", run && b.action ? { label: b.action, run } : undefined);
    }
  }

  // Devices that keep a progress of their own: this one can sync with those alone (in the page's 「更多」).
  const few: MenuItem[] = [];
  if (row) {
    const lines = new Map<string, SyncDevice[]>();
    for (const d of row.devices) if (d.line) lines.set(d.line, [...(lines.get(d.line) ?? []), d]);
    for (const [line, list] of lines) {
      const on = row.with === "few" && list.some((d) => d.on);
      few.push({
        label: s.syncOnlyWith(list.map((d) => d.name).join(s.comma)),
        checked: on,
        disabled: !!locked || !!turning,
        title: locked,
        onClick: () => turn("here", true, () => api.useLine(current, on ? { kind: "shared" } : { kind: "follow", line })),
      });
    }
  }

  // Worth a row: somebody else has the game, or this device keeps apart. Before the cloud answered for the
  // first time, when the library says there is something to come.
  const others = nodes.length > 1 || (!!row && row.with !== "everyone");
  const expected = !sync && loading && (members.length > 1 || (devs?.devices.length ?? 0) > 0);
  return { nodes, few, label, hint, bySteam, loading: expected, shown: reads && (sync ? others : expected) };
}

export type GameSyncState = ReturnType<typeof useGameSync>;

/** The inside of a mark: the program's icon and name, the device, its state in a word. */
export function SyncMark({ node, size = 15 }: { node: SyncNode; size?: number }) {
  const t = useT();
  const s = t.savelib;
  return (
    <>
      {node.program && <PlatformMark mark={node.program.mark} label={node.program.label} size={size} />}
      {node.device && <DeviceChip name={node.device.name} kind={node.device.kind} here={node.device.here} label={node.device.here ? s.here : undefined} />}
      {node.count && (
        <span className="dev">
          <Icon name="devices" size={size - 1} />
          <span className="dev-name">{s.deviceCount(node.count)}</span>
        </span>
      )}
      {node.converts && node.block !== "convert" && (
        <span className="gsync-converts">
          <Icon name="transfer" size={size - 1} />
        </span>
      )}
      {node.tag && (
        <span className={`gsync-tag${node.block === "convert" ? " next" : ""}`}>
          {node.block === "convert" && <Icon name="transfer" size={size - 2} />}
          {node.tag}
        </span>
      )}
    </>
  );
}

function SyncChip({ node }: { node: SyncNode }) {
  const ui = useUi();
  const switches = node.checked !== undefined;
  const cls = ["gsync-node", node.kind === "here" ? "here" : "", node.joined ?? "", node.busy ? "busy" : "", node.block && node.block !== "convert" ? "blocked" : ""].filter(Boolean).join(" ");
  const body = (
    <>
      <SyncMark node={node} />
      {switches && <i className="gsync-switch" aria-hidden />}
    </>
  );
  return (
    <span className={cls} data-key={node.id}>
      {node.act ? (
        <button
          type="button"
          className="gsync-chip"
          role={switches ? "switch" : undefined}
          aria-checked={switches ? node.checked : undefined}
          aria-disabled={node.locked ? true : undefined}
          aria-busy={node.busy || undefined}
          title={node.locked && node.locked !== node.title ? `${node.title}\n${node.locked}` : node.title}
          onClick={() => (node.locked ? ui.toast(node.locked, "info") : node.act!())}
        >
          {body}
        </button>
      ) : (
        <span className="gsync-chip" title={node.title}>
          {body}
        </span>
      )}
    </span>
  );
}

/** The row on a game's page. Nothing when no other device and no other version has the game. */
export function SyncRow({ sync }: { sync: GameSyncState }) {
  const s = useT().savelib;
  const list = useRef<HTMLDivElement>(null);
  useFlip(list, ".gsync-node[data-key]");
  if (!sync.shown) return null;
  return (
    <section className={`gsync${sync.bySteam ? " by-steam" : ""}`} aria-label={s.syncRow}>
      <span className="gsync-label">
        {sync.bySteam && <Icon name="steam" size={14} />}
        {sync.label} <Hint text={sync.hint} />
      </span>
      <div className="gsync-list" ref={list}>
        {sync.nodes.map((n) => (
          <SyncChip key={n.id} node={n} />
        ))}
        {sync.loading && <Spinner />}
      </div>
    </section>
  );
}
