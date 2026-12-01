// The save library (docs/archive/plan-phase5.md §5): versions of one game (a Steam,
// Xbox, emulator version… on this PC or only in the cloud), linking them by
// hand. Moving saves from one version to another is the save migration
// screen (Migrate.tsx).
import { useEffect, useMemo, useState } from "react";
import { api, CloudOnlyView, errorText, GameDevices, GameSource, GameView, JoinSuggestion, LineMember, OtherInstall, Outcome, Overview, PlatformMarks, SaveLine, ShareOffer } from "../api";
import { outcomeText } from "../format";
import { currentLang, msg, useT } from "../i18n";
import { DeviceChip, learnDeviceKinds, PlatformMark, When } from "./kit";
import { Button, Hint, Icon, Menu, MenuItem, Modal, useUi } from "./ui";

/** One version of a game in the library. */
export interface Member {
  key: string;
  name: string;
  /** On this PC (`game`) or only in the cloud (`cloud`). */
  game?: GameView;
  cloud?: CloudOnlyView;
  playable: boolean;
  source: GameSource;
  family: string;
}

export function membersOf(overview: Overview): Member[] {
  return [
    ...overview.games.map((g) => ({ key: g.key, name: g.name, game: g, playable: g.playable, source: g.source, family: g.family })),
    ...(overview.cloudOnly ?? []).map((c) => ({ key: c.key, name: c.name, cloud: c, playable: false, source: c.source, family: c.family })),
  ];
}

/** The versions of the game `key` belongs to (itself included). */
export function familyOf(overview: Overview, key: string): Member[] {
  const all = membersOf(overview);
  const fam = all.find((m) => m.key === key)?.family ?? key;
  return all.filter((m) => m.family === fam);
}

/** The store of a version installed here that isn't in the library. */
/** The platform an install comes from, by name (`Epic Games`). */
export const storeName = (i: OtherInstall) => i.storeName || (i.store === "steam" ? "Steam" : "Xbox");

/**
 * Versions installed on this PC that aren't in the library (a game Steam
 * installed is left to Steam Cloud until it is added): with `key`, which of
 * them are versions of that game. Read again when `stamp` changes.
 */
export function useOtherInstalls(key: string | null, stamp: unknown, skip = false): [OtherInstall[], (f: (l: OtherInstall[]) => OtherInstall[]) => void] {
  const [list, setList] = useState<OtherInstall[]>([]);
  useEffect(() => {
    if (skip) return setList([]);
    let live = true;
    api.otherInstalls(key).then(
      (l) => live && setList(l),
      () => live && setList([]),
    );
    return () => void (live = false);
  }, [key, stamp, skip]);
  return [list, setList];
}

/** Add a version installed here to the library; its key. The toast takes it back. */
export async function addInstall(i: OtherInstall, ui: ReturnType<typeof useUi>, onChanged: () => Promise<void>): Promise<string | null> {
  try {
    const key = await api.addInstall(i.id);
    const m = msg().savelib;
    ui.toast(m.installAdded(storeName(i)), "ok", { label: m.undo, run: () => api.removeGame(key).then(onChanged, (e) => ui.toast(errorText(e), "bad")) });
    return key;
  } catch (e) {
    ui.toast(errorText(e), "bad");
    return null;
  }
}

/** What a version runs on: its emulator, Steam, Xbox… */
export function variantLabel(m: Member): string {
  const s = m.source;
  if (s.label) return s.label;
  // An emulator's name; the console's own saves say which console (Switch).
  if ((s.kind === "emulator" || s.kind === "console") && s.name) return s.name;
  if (m.game?.store && s.kind !== "emulator" && s.kind !== "recomp") return "Steam";
  // The platform that installed it: a game put in Steam (a shortcut Ludonimbus
  // made for an Epic game, say) is still that platform's, not a Steam game.
  const by = m.game?.installedBy;
  if (by && by !== "steam") return (msg().addGame.store as Record<string, string>)[by] ?? by;
  // A PC game put in Steam stays a PC game: "Steam" is the store's version only (the version switch tags it 「已加入 Steam」).
  if (s.kind === "recomp") return m.game?.platform ?? m.cloud?.platform ?? msg().source.kinds.recomp;
  return msg().source.kinds[s.kind];
}

/**
 * Who has this game's saves, on its page (docs/archive/plan-v2.md, 10.2): one mark
 * for each platform on each device. The ones joined together share one
 * progress; a device that keeps its saves to itself stands apart. This
 * device's mark opens what can be changed about it. Other versions of the
 * game (other keys) follow; click one to open its page.
 */
export function VersionBar({
  overview,
  current,
  disabled,
  onOpen,
  onChanged,
  onEditSaves,
  store,
  chips = true,
}: {
  overview: Overview;
  current: string;
  /** The game is running: its save line can't be changed now. */
  disabled?: boolean;
  onOpen: (key: string) => void;
  onChanged: () => Promise<void>;
  /** Show where the game's save folders are set. */
  onEditSaves?: () => void;
  /** For a game Steam installed: taking it over from Steam Cloud, giving it back. */
  store?: { onTakeOver: () => void; onHandBack: () => void | Promise<unknown> };
  /** The other versions' chips (the game page has them in its `VersionSwitch` instead). */
  chips?: boolean;
}) {
  const t = useT();
  const s = t.savelib;
  const ui = useUi();
  const [linking, setLinking] = useState(false);
  const [lines, setLines] = useState<{ lines: SaveLine[]; platforms: PlatformMarks } | null>(null);
  const members = familyOf(overview, current);
  const me = members.find((m) => m.key === current);
  const game = me?.game;
  const hasCloud = overview.cloud.kind !== "none";
  // Read again when a sync changed where the game is, and after a change made here.
  const stamp = game?.lastSyncAt ?? "";
  const [tick, setTick] = useState(0);
  // The same game installed here but not in the library (a Steam version left to Steam Cloud): one click adds it.
  const [installs] = useOtherInstalls(current, `${tick}/${members.length}`);
  const fresh = installs.filter((i) => i.same);
  const [adding, setAdding] = useState(false);
  const add = async (i: OtherInstall) => {
    setAdding(true);
    if (await addInstall(i, ui, onChanged)) {
      setTick((n) => n + 1);
      await onChanged();
    }
    setAdding(false);
  };

  // The other devices that have the game, as their lists of games say: the ones on no line yet get a mark of their own.
  const [devs, setDevs] = useState<GameDevices | null>(null);
  useEffect(() => {
    if (!hasCloud) return setDevs(null);
    let live = true;
    api.gameDevices(current).then(
      (d) => {
        learnDeviceKinds(d.devices.map((x) => ({ name: x.device, kind: x.kind })));
        if (live) setDevs(d);
      },
      () => live && setDevs(null),
    );
    return () => void (live = false);
  }, [current, hasCloud, tick]);

  useEffect(() => {
    if (!game || !hasCloud) return setLines(null);
    let live = true;
    api.lineMembers(current).then(
      (l) => {
        learnDeviceKinds(l.lines.flatMap((x) => x.members.map((m) => ({ name: m.device, kind: m.kind }))));
        if (live) setLines(l);
      },
      () => live && setLines(null),
    );
    return () => void (live = false);
  }, [current, hasCloud, !game, stamp, tick]);

  // 「共用进度」 with another version, an advanced choice: only where the two versions' saves are compatible.
  const [offer, setOffer] = useState<ShareOffer | null>(null);
  const joined = !!game?.joined;
  useEffect(() => {
    if (!game || !hasCloud || joined) return setOffer(null);
    let live = true;
    api.shareOffer(current).then(
      (o) => live && setOffer(o),
      () => live && setOffer(null),
    );
    return () => void (live = false);
  }, [current, hasCloud, !game, joined, tick]);
  const share = async (o: ShareOffer) => {
    const p = msg().policy;
    if (!(await ui.confirm({ title: p.shareTitle(o.label), text: p.shareText, confirm: p.shareConfirm }))) return;
    await done(() => api.joinAnswer(current, "accept", o.suggestion), p.shared(o.label));
  };

  const done = async (f: () => Promise<Outcome | null | void>, ok: string) => {
    try {
      const o = await f();
      const plain = !o || o.kind === "upToDate" || o.kind === "uploaded";
      ui.toast(plain ? ok : outcomeText(o, me?.name), !o || plain ? "ok" : o.kind === "conflict" ? "warn" : "info");
      setTick((n) => n + 1);
      await onChanged();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  /** Not destructive, so no question: it is done, and can be taken back. */
  const split = async () => {
    const other = members.find((m) => m.key !== current);
    try {
      await api.unlinkGame(current);
      const m = msg().savelib;
      ui.toast(m.unlinked, "ok", other && { label: m.undo, run: () => api.linkGames([current, other.key]).then(onChanged, (e) => ui.toast(errorText(e), "bad")) });
      await onChanged();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const mine = lines?.lines.find((l) => l.current);
  // Named like the other devices' marks, by what the saves are made on.
  const hereLabel = (me && lines?.platforms[mine?.members.find((m) => m.here)?.platform ?? ""]?.label) || (me ? variantLabel(me) : "");
  const menu: MenuItem[] = [];
  if (game) {
    const why = disabled ? s.running : undefined;
    if (lines && mine) {
      menu.push({ label: s.lineShared, checked: mine.shared, disabled, title: why, onClick: () => (mine.shared ? undefined : done(() => api.useLine(current, { kind: "shared" }), msg().savelib.lineChanged)) });
      // On a line with other devices that isn't the shared one: this device follows theirs (or they follow its own).
      const alone = !mine.shared && !mine.members.some((m) => !m.here);
      menu.push({ label: s.lineOwn, checked: alone, disabled, title: why, onClick: () => (alone ? undefined : done(() => api.useLine(current, { kind: "independent" }), msg().savelib.lineChanged)) });
      if (!mine.shared && !alone) menu.push({ label: s.lineFollow(mine.name || mine.devices.join(", ")), checked: true, onClick: () => undefined });
      for (const l of lines.lines.filter((l) => !l.shared && !l.current)) {
        menu.push({ label: s.lineFollow(l.name || l.devices.join(", ")), disabled, title: why, onClick: () => done(() => api.useLine(current, { kind: "follow", line: l.id }), msg().savelib.lineChanged) });
      }
    }
    const auto = (on: boolean, ok: string) => done(() => api.updateGame(current, { autoSync: on }), ok);
    const mode = game.store?.mode;
    if (mode && store) {
      // A game Steam installed: synced by Ludonimbus, backed up beside Steam Cloud, or left alone (the same words as everywhere).
      menu.push({
        label: t.steamUse.sync,
        checked: mode === "managed" && game.autoSync,
        divider: menu.length > 0,
        disabled: disabled && mode !== "managed",
        title: disabled && mode !== "managed" ? why : undefined,
        onClick: () => (mode !== "managed" ? store.onTakeOver() : game.autoSync ? undefined : auto(true, msg().savelib.autoOn)),
      });
      menu.push({
        label: t.steamUse.backup,
        checked: mode === "backup",
        disabled: disabled && mode === "managed",
        title: disabled && mode === "managed" ? why : undefined,
        onClick: () => (mode === "managed" ? store.onHandBack() : mode === "steam" ? auto(true, msg().savelib.backupOn) : undefined),
      });
      menu.push({ label: t.steamUse.none, checked: !game.autoSync, onClick: () => (game.autoSync ? auto(false, msg().savelib.autoOff) : undefined) });
    } else {
      menu.push({
        label: s.autoSync,
        checked: game.autoSync,
        divider: menu.length > 0,
        onClick: () => auto(!game.autoSync, game.autoSync ? msg().savelib.autoOff : msg().savelib.autoOn),
      });
    }
    // Online auto-sync of the line (sync/auto.rs): for every device on it. Turned off even where it couldn't be turned on now.
    if (hasCloud) {
      const why = game.auto.blocked;
      menu.push({
        label: s.autoPull,
        checked: game.auto.on,
        hint: why && !game.auto.on ? s.autoBlocked[why] : s.autoPullHint,
        disabled: !!why && !game.auto.on,
        title: why && !game.auto.on ? s.autoBlocked[why] : undefined,
        onClick: () => done(() => api.setAutoSync(current, !game.auto.on), game.auto.on ? msg().savelib.autoPullOff : msg().savelib.autoPullOn),
      });
    }
    if (onEditSaves) menu.push({ label: s.editSaves, onClick: onEditSaves });
    if (game.joined) menu.push({ label: s.leaveJoin, disabled, title: why, onClick: () => done(() => api.joinAnswer(current, "leave"), msg().savelib.left) });
    else if (offer) menu.push({ label: t.policy.share(offer.label), hint: t.policy.shareHint(offer.label), divider: true, disabled, title: why, onClick: () => share(offer) });
    if (members.length > 1) menu.push({ label: s.split, onClick: split });
  }

  // Each mark: what the saves are made on (the program's own icon), and on which device.
  const hereMark = me && (
    <>
      <PlatformMark mark={me.source.logo ? { label: hereLabel, logo: me.source.logo } : null} label={hereLabel} size={15} />
      <DeviceChip name={overview.deviceName} label={s.here} here />
      {!game?.autoSync && game && <span className="member-tag">{game.store ? t.library.idle : s.manual}</span>}
      {game?.autoSync && game.auto.on && (
        <span className="member-tag" title={s.autoTagTitle}>
          {s.autoTag}
        </span>
      )}
      {game?.autoSync && game.store?.mode === "backup" && <span className="member-tag">{t.steamUse.backup}</span>}
      <Icon name="down" size={12} />
    </>
  );
  const mark = (m: LineMember, i: number) =>
    m.here && game ? (
      <Menu key="here" className="member here" title={s.changeHere} items={menu}>
        {hereMark}
      </Menu>
    ) : (
      <span key={`${m.device}/${m.platform}/${i}`} className="member">
        <PlatformMark mark={lines?.platforms[m.platform]} size={15} />
        <DeviceChip name={m.device} kind={m.kind} />
      </span>
    );
  // Lines somebody is on; before the cloud answers, just this device.
  const groups = (lines?.lines.filter((l) => l.members.length > 0) ?? []).sort((a, b) => Number(b.current) - Number(a.current));
  const others = members.filter((m) => m.key !== current);
  // Devices whose lists have the game but that are on no line here (none yet, or their record is older).
  const onLines = new Set(groups.flatMap((l) => l.members.map((m) => m.device)));
  const elsewhere = devs?.devices.filter((d) => !onLines.has(d.device)) ?? [];

  return (
    <div className="version-bar">
      {game && groups.length === 0 && (
        <span className="line-group">
          <Menu className="member here" title={s.changeHere} items={menu}>
            {hereMark}
          </Menu>
        </span>
      )}
      {groups.map((l) => (
        <span key={l.id} className={`line-group${l.shared ? "" : " own"}`} title={l.shared ? s.lineSharedTitle : s.lineOwnTitle(l.name)}>
          {[...l.members].sort((a, b) => Number(b.here) - Number(a.here)).map(mark)}
          {!l.shared && <span className="line-name">{s.independent}</span>}
        </span>
      ))}
      {elsewhere.length > 0 && (
        <span className="line-group elsewhere" title={s.elsewhereTitle}>
          {elsewhere.map((d) => (
            <span key={d.device} className="member">
              <PlatformMark mark={devs?.platforms[d.platform]} size={15} />
              <DeviceChip name={d.device} kind={d.kind} title={d.added ? s.deviceAdded(d.device) : s.deviceInstalled(d.device)} />
              {!d.added && <span className="member-tag">{s.notAdded}</span>}
            </span>
          ))}
        </span>
      )}
      {(game || groups.length > 0 || elsewhere.length > 0) && <Hint text={s.linesHint} />}
      {chips && (others.length > 0 || fresh.length > 0) && (
        <div className="chips">
          {others.length > 0 &&
            (game ? others : members).map((m) => (
              <button
                key={m.key}
                className={`chip${m.key === current ? " on" : ""}${m.playable ? "" : " chip-missing"}${(m.game ?? m.cloud)?.current ? " chip-current" : ""}`}
                onClick={() => onOpen(m.key)}
                title={`${s.openVersion}\n${(m.game ?? m.cloud)?.current ? `${s.current}\n` : ""}${m.cloud ? s.cloudOnly : m.playable ? s.here : s.notInstalled}`}
              >
                <PlatformMark mark={m.source.logo ? { label: variantLabel(m), logo: m.source.logo } : null} label={variantLabel(m)} size={15} />
                {m.cloud && <Icon name="cloud" size={13} />}
              </button>
            ))}
          {fresh.map((i) => (
            <button key={i.id} className="chip chip-add" disabled={adding} onClick={() => add(i)} title={`${s.notAdded}\n${s.addInstallTitle(i.store)}`}>
              <Icon name="plus" size={12} />
              <PlatformMark mark={i.logo ? { label: storeName(i), logo: i.logo } : null} label={storeName(i)} size={15} />
            </button>
          ))}
        </div>
      )}
      <div className="version-bar-actions">
        <button className="link" onClick={() => setLinking(true)}>
          <Icon name="link" size={14} /> {s.link}
        </button>
        {!game && members.length > 1 && (
          <button className="link" onClick={split}>
            {s.split}
          </button>
        )}
      </div>
      {linking && me && (
        <LinkDialog
          overview={overview}
          current={me}
          onClose={() => setLinking(false)}
          onLinked={async () => {
            setLinking(false);
            await onChanged();
          }}
        />
      )}
    </div>
  );
}

/**
 * The versions of a game, by name, right under its page's header: the one
 * the page is about (its actions, Steam and location are this version's),
 * the one played last, which are in Steam, which are only in the cloud or
 * not installed here, and versions installed here but not added yet (+).
 * Click one to open it. Hidden while the game has one version.
 */
export function VersionSwitch({ overview, current, onOpen, onChanged }: { overview: Overview; current: string; onOpen: (key: string) => void; onChanged: () => Promise<void> }) {
  const t = useT();
  const s = t.savelib;
  const ui = useUi();
  const members = familyOf(overview, current);
  const [tick, setTick] = useState(0);
  const [installs] = useOtherInstalls(current, `${tick}/${members.length}`);
  const fresh = installs.filter((i) => i.same);
  const [adding, setAdding] = useState(false);
  if (members.length <= 1 && fresh.length === 0) return null;
  const add = async (i: OtherInstall) => {
    setAdding(true);
    const key = await addInstall(i, ui, onChanged);
    setAdding(false);
    if (key) {
      setTick((n) => n + 1);
      await onChanged();
      onOpen(key);
    }
  };
  return (
    <div className="version-switch" role="tablist" aria-label={s.switchTitle}>
      <span className="version-switch-label">
        {s.switchTitle} <Hint text={s.switchHint} />
      </span>
      {members.map((m) => {
        const v = m.game ?? m.cloud;
        const label = variantLabel(m);
        return (
          <button
            key={m.key}
            type="button"
            role="tab"
            aria-selected={m.key === current}
            className={`vs-item${m.key === current ? " on" : ""}${m.playable ? "" : " missing"}`}
            onClick={() => m.key !== current && onOpen(m.key)}
            title={m.key === current ? s.switchShown : s.openVersion}
          >
            <PlatformMark mark={m.source.logo ? { label, logo: m.source.logo } : null} label={label} size={16} />
            {v?.current && <span className="vs-tag on">{s.switchLast}</span>}
            {m.game?.steam && !m.game.store && <span className="vs-tag">{s.switchInSteam}</span>}
            {m.cloud ? <span className="vs-tag">{s.cloudOnly}</span> : !m.playable && <span className="vs-tag">{s.notInstalled}</span>}
          </button>
        );
      })}
      {fresh.map((i) => (
        <button key={i.id} type="button" className="vs-item add" disabled={adding} onClick={() => add(i)} title={`${s.notAdded}\n${s.addInstallTitle(i.store)}`}>
          <Icon name="plus" size={13} />
          <PlatformMark mark={i.logo ? { label: storeName(i), logo: i.logo } : null} label={storeName(i)} size={16} />
        </button>
      ))}
    </div>
  );
}

/**
 * One line under the strip for a day after saves of the cloud replaced the
 * ones here (a sync that brought another device's progress, "make
 * current"): what happened, and taking it back.
 */
export function UndoRow({ game, onChanged }: { game: GameView; onChanged: () => Promise<void> }) {
  const t = useT();
  const ui = useUi();
  const [busy, setBusy] = useState(false);
  const r = game.replaced;
  if (!r || Date.now() - Date.parse(r.at) > 24 * 3600 * 1000) return null;
  const undo = async () => {
    setBusy(true);
    try {
      const o = await api.undoReplace(game.key);
      const done = o.kind === "pulled" || o.kind === "uploaded" || o.kind === "queued";
      ui.toast(done ? msg().saves.undone : outcomeText(o, game.name), done ? "ok" : "info");
      await onChanged();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="banner banner-info join-row">
      <Icon name="restore" />
      <span className="banner-line">
        <b>{t.saves.replacedWith}</b>
        <DeviceChip name={r.device} />
        <When at={r.at} />
        <Hint text={t.saves.replacedHint} />
      </span>
      <Button small kind="ghost" onClick={undo} disabled={busy || game.running} title={game.running ? t.savelib.running : undefined}>
        {t.saves.undo}
      </Button>
    </div>
  );
}

/**
 * One line under the strip when the cloud has a save line this version
 * could share although it keeps its saves in other folders ("asked once",
 * docs/archive/plan-v2.md section 6). The details are behind the "?".
 */
export function JoinRow({ gameKey, name, disabled, onChanged }: { gameKey: string; name: string; disabled?: boolean; onChanged: () => Promise<void> }) {
  const t = useT();
  const j = t.join;
  const ui = useUi();
  const [s, setS] = useState<JoinSuggestion | null>(null);
  useEffect(() => {
    let live = true;
    api.joinSuggestion(gameKey).then(
      (v) => live && setS(v),
      () => live && setS(null),
    );
    return () => void (live = false);
  }, [gameKey]);
  if (!s || s.fit !== "ready") return null;

  const answer = async (a: "accept" | "decline") => {
    try {
      const o = await api.joinAnswer(gameKey, a, s);
      setS(null);
      const m = msg().join;
      if (!o) ui.toast(m.declined, "info");
      else ui.toast(o.kind === "upToDate" || o.kind === "uploaded" ? m.shared : outcomeText(o, name), o.kind === "conflict" ? "warn" : "ok");
      await onChanged();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };
  const detail = [
    ...(s.rule ? [j.byRule(s.rule)] : []),
    ...s.binds.map((b) => b.local),
    j.matched(s.matched),
    ...(s.rule && s.others ? [j.others(s.others, s.from ?? "")] : []),
    ...(s.outside.length > 0 ? [j.outside(s.outside.length), ...s.outside.slice(0, 5)] : []),
    ...(s.confirmed ? [j.confirmed] : []),
  ].join("\n");

  return (
    <div className="banner banner-info join-row">
      <Icon name="link" />
      <span>
        {s.rule && s.from ? j.textRule(s.from) : j.text(s.device)} <Hint text={detail} />
      </span>
      <Button small kind="primary" onClick={() => answer("accept")} disabled={disabled} title={disabled ? t.savelib.running : undefined}>
        {j.share}
      </Button>
      <Button small kind="ghost" onClick={() => answer("decline")}>
        {j.no}
      </Button>
    </div>
  );
}

/** Where a version is: its program, and a tag when it isn't on this PC. */
function VersionWhere({ m }: { m: Member }) {
  const s = useT().savelib;
  return (
    <span className="pick-where">
      <PlatformMark mark={m.source.logo ? { label: variantLabel(m), logo: m.source.logo } : null} label={variantLabel(m)} />
      {m.cloud ? (
        <span className="member-tag">
          <Icon name="cloud" size={11} /> {s.cloudOnly}
        </span>
      ) : (
        !m.playable && <span className="member-tag">{s.notInstalled}</span>
      )}
    </span>
  );
}

/** Pick another library entry that is the same game. */
export function LinkDialog({ overview, current, onClose, onLinked }: { overview: Overview; current: Member; onClose: () => void; onLinked: (key: string) => Promise<void> }) {
  const t = useT();
  const s = t.savelib;
  const ui = useUi();
  const [query, setQuery] = useState("");
  const [installs] = useOtherInstalls(current.key, null);
  const [busy, setBusy] = useState(false);
  const others = useMemo(() => {
    const q = query.trim().toLowerCase();
    return membersOf(overview)
      .filter((m) => m.family !== current.family && m.name.toLowerCase().includes(q))
      .sort((a, b) => a.name.localeCompare(b.name, currentLang()));
  }, [overview, current, query]);
  // Installed here but not in the library: the same game first.
  const fresh = useMemo(() => {
    const q = query.trim().toLowerCase();
    return installs.filter((i) => i.name.toLowerCase().includes(q)).sort((a, b) => Number(b.same) - Number(a.same));
  }, [installs, query]);

  const link = async (key: string) => {
    try {
      await api.linkGames([current.key, key]);
      ui.toast(msg().savelib.linked);
      await onLinked(key);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };
  /** Added first, then linked. */
  const addAndLink = async (i: OtherInstall) => {
    setBusy(true);
    const key = await addInstall(i, ui, () => onLinked(""));
    if (key) await link(key);
    setBusy(false);
  };

  return (
    <Modal title={s.linkTitle} onClose={onClose}>
      <p className="muted">
        {s.linkShort(current.name)} <Hint text={s.linkText(current.name)} />
      </p>
      <div className="search">
        <Icon name="search" size={16} />
        <input autoFocus placeholder={s.linkSearch} value={query} onChange={(e) => setQuery(e.target.value)} />
      </div>
      <div className="pick-list">
        {others.map((m) => (
          <button key={m.key} className="pick-row" disabled={busy} onClick={() => link(m.key)}>
            <b>{m.name}</b>
            <VersionWhere m={m} />
          </button>
        ))}
      </div>
      {fresh.length > 0 && (
        <>
          <p className="muted small">{s.notAddedSection}</p>
          <div className="pick-list">
            {fresh.map((i) => (
              <button key={i.id} className="pick-row" disabled={busy} onClick={() => addAndLink(i)}>
                <b>{i.name}</b>
                <span className="pick-where">
                  <PlatformMark mark={i.logo ? { label: storeName(i), logo: i.logo } : null} label={storeName(i)} />
                  <span className="member-tag">{s.notAdded}</span>
                </span>
              </button>
            ))}
          </div>
        </>
      )}
    </Modal>
  );
}
