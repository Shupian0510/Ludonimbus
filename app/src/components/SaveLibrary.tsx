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
 * The mark of a version on its tab: its program's own icon; where this
 * device has none, a plain icon for the kind of thing it runs on (never a
 * drawn store logo; Steam's mark is the app's own).
 */
function VersionLogo({ logo, label, kind }: { logo?: string | null; label: string; kind: GameSource["kind"] }) {
  const [failed, setFailed] = useState(false);
  if (logo && !failed) return <img className="src-logo" src={logo} alt="" width={18} height={18} onError={() => setFailed(true)} />;
  return <Icon name={label === "Steam" ? "steam" : kind === "console" ? "dev-switch" : kind === "emulator" || kind === "recomp" ? "gamepad" : "devices"} size={16} />;
}

/**
 * The versions of a game, one tab each, at the top of its page: the lit one
 * is the version the page is about; a click on another opens that version's
 * page. A version installed here and not added is a dashed tab that adds it.
 * Nothing when the game has one version. Saves are taken from one version
 * to another in 「存档转换」, not here.
 */
export function VersionSwitch({
  overview,
  current,
  onOpen,
  fresh = [],
  adding = false,
  onAdd,
}: {
  overview: Overview;
  current: string;
  onOpen: (key: string) => void;
  /** Versions installed here and not added. */
  fresh?: OtherInstall[];
  adding?: boolean;
  onAdd?: (i: OtherInstall) => void;
}) {
  const s = useT().savelib;
  const members = familyOf(overview, current);
  if (members.length < 2 && fresh.length === 0) return null;
  return (
    <nav className="vswitch" aria-label={s.switchTitle}>
      <span className="vswitch-label">
        {s.switchTitle} <Hint text={s.switchHint} />
      </span>
      <div className="vswitch-list">
        {members.map((m) => {
          const label = variantLabel(m);
          const on = m.key === current;
          const where = m.cloud ? s.cloudOnly : m.playable ? s.here : s.notInstalled;
          const played = (m.game ?? m.cloud)?.current && members.length > 1;
          return (
            <button
              key={m.key}
              type="button"
              className={`vtab${on ? " on" : ""}${m.cloud || !m.playable ? " away" : ""}`}
              aria-current={on ? "page" : undefined}
              onClick={on ? undefined : () => onOpen(m.key)}
              title={[on ? s.thisVersion : s.openVersion, played ? s.current : "", where].filter(Boolean).join("\n")}
            >
              <VersionLogo logo={m.source.logo} label={label} kind={m.source.kind} />
              <span className="vtab-name">{label}</span>
              {m.cloud && <Icon name="cloud" size={13} />}
            </button>
          );
        })}
        {onAdd &&
          fresh.map((i) => (
            <button key={i.id} type="button" className="vtab add" disabled={adding} onClick={() => onAdd(i)} title={`${s.freshCard}\n${s.addInstallTitle(i.store)}`}>
              <Icon name="plus" size={14} />
              <VersionLogo logo={i.logo} label={storeName(i)} kind="pc" />
              <span className="vtab-name">{storeName(i)}</span>
            </button>
          ))}
      </div>
    </nav>
  );
}

type LineProps = {
  overview: Overview;
  current: string;
  /** The game is running: its save line can't be changed now. */
  disabled?: boolean;
  onChanged: () => Promise<void>;
  /** Show where the game's save folders are set. */
  onEditSaves?: () => void;
  /** For a game Steam installed: taking it over from Steam Cloud, giving it back. */
  store?: { onTakeOver: () => void; onHandBack: () => void | Promise<unknown> };
};

/**
 * Who has a game's saves and what can be changed about this device's (the
 * version bar's data): the save lines with the devices on them, the devices
 * whose lists have the game but that are on no line, the menu of this
 * device's mark, versions installed here and not added, and linking another
 * version. `crowd`: another device is on a line or has the game, so the bar
 * says something the page doesn't; the game page shows it only then, and
 * puts `gameItems` in its 「更多」 otherwise.
 */
export function useSaveLine({ overview, current, disabled, onChanged, onEditSaves, store }: LineProps) {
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
  // Which line this device is on (only worth a choice with other devices), how it syncs (a Steam game's
  // three choices are also on its page's Steam card), then the game's other settings.
  const lineItems: MenuItem[] = [];
  const modeItems: MenuItem[] = [];
  const restItems: MenuItem[] = [];
  if (game) {
    const why = disabled ? s.running : undefined;
    if (lines && mine) {
      lineItems.push({ label: s.lineShared, checked: mine.shared, disabled, title: why, onClick: () => (mine.shared ? undefined : done(() => api.useLine(current, { kind: "shared" }), msg().savelib.lineChanged)) });
      // On a line with other devices that isn't the shared one: this device follows theirs (or they follow its own).
      const alone = !mine.shared && !mine.members.some((m) => !m.here);
      lineItems.push({ label: s.lineOwn, checked: alone, disabled, title: why, onClick: () => (alone ? undefined : done(() => api.useLine(current, { kind: "independent" }), msg().savelib.lineChanged)) });
      if (!mine.shared && !alone) lineItems.push({ label: s.lineFollow(mine.name || mine.devices.join(", ")), checked: true, onClick: () => undefined });
      for (const l of lines.lines.filter((l) => !l.shared && !l.current)) {
        lineItems.push({ label: s.lineFollow(l.name || l.devices.join(", ")), disabled, title: why, onClick: () => done(() => api.useLine(current, { kind: "follow", line: l.id }), msg().savelib.lineChanged) });
      }
    }
    const auto = (on: boolean, ok: string) => done(() => api.updateGame(current, { autoSync: on }), ok);
    const mode = game.store?.mode;
    if (mode && store) {
      // A game Steam installed: synced by Ludonimbus, backed up beside Steam Cloud, or left alone (the same words as everywhere).
      modeItems.push({
        label: t.steamUse.sync,
        checked: mode === "managed" && game.autoSync,
        disabled: disabled && mode !== "managed",
        title: disabled && mode !== "managed" ? why : undefined,
        onClick: () => (mode !== "managed" ? store.onTakeOver() : game.autoSync ? undefined : auto(true, msg().savelib.autoOn)),
      });
      modeItems.push({
        label: t.steamUse.backup,
        checked: mode === "backup",
        disabled: disabled && mode === "managed",
        title: disabled && mode === "managed" ? why : undefined,
        onClick: () => (mode === "managed" ? store.onHandBack() : mode === "steam" ? auto(true, msg().savelib.backupOn) : undefined),
      });
      modeItems.push({ label: t.steamUse.none, checked: !game.autoSync, onClick: () => (game.autoSync ? auto(false, msg().savelib.autoOff) : undefined) });
    } else {
      modeItems.push({ label: s.autoSync, checked: game.autoSync, onClick: () => auto(!game.autoSync, game.autoSync ? msg().savelib.autoOff : msg().savelib.autoOn) });
    }
    // Online auto-sync of the line (sync/auto.rs): for every device on it. Turned off even where it couldn't be turned on now.
    if (hasCloud) {
      const blocked = game.auto.blocked;
      restItems.push({
        label: s.autoPull,
        checked: game.auto.on,
        hint: blocked && !game.auto.on ? s.autoBlocked[blocked] : s.autoPullHint,
        disabled: !!blocked && !game.auto.on,
        title: blocked && !game.auto.on ? s.autoBlocked[blocked] : undefined,
        onClick: () => done(() => api.setAutoSync(current, !game.auto.on), game.auto.on ? msg().savelib.autoPullOff : msg().savelib.autoPullOn),
      });
    }
    if (onEditSaves) restItems.push({ label: s.editSaves, onClick: onEditSaves });
    if (game.joined) restItems.push({ label: s.leaveJoin, disabled, title: why, onClick: () => done(() => api.joinAnswer(current, "leave"), msg().savelib.left) });
    else if (offer) restItems.push({ label: t.policy.share(offer.label), hint: t.policy.shareHint(offer.label), divider: true, disabled, title: why, onClick: () => share(offer) });
    if (members.length > 1) restItems.push({ label: s.split, onClick: split });
  }
  const gameItems = [...modeItems, ...restItems];
  if (lineItems.length > 0 && gameItems.length > 0) gameItems[0] = { ...gameItems[0], divider: true };
  const menu = [...lineItems, ...gameItems];

  // Lines somebody is on; before the cloud answers, just this device.
  const groups = (lines?.lines.filter((l) => l.members.length > 0) ?? []).sort((a, b) => Number(b.current) - Number(a.current));
  // Devices whose lists have the game but that are on no line here (none yet, or their record is older).
  const onLines = new Set(groups.flatMap((l) => l.members.map((m) => m.device)));
  const elsewhere = devs?.devices.filter((d) => !onLines.has(d.device)) ?? [];
  const crowd = groups.some((l) => l.members.some((m) => !m.here)) || elsewhere.length > 0;

  const dialog =
    linking && me ? (
      <LinkDialog
        overview={overview}
        current={me}
        onClose={() => setLinking(false)}
        onLinked={async () => {
          setLinking(false);
          await onChanged();
        }}
      />
    ) : null;

  return { me, game, members, lines, devs, groups, elsewhere, crowd, hereLabel, menu, gameItems, restItems, fresh, adding, add, split, openLink: () => setLinking(true), dialog };
}

export type SaveLineState = ReturnType<typeof useSaveLine>;

/**
 * Who has this game's saves, on its page (docs/archive/plan-v2.md, 10.2): one mark
 * for each platform on each device. The ones joined together share one
 * progress; a device that keeps its saves to itself stands apart. This
 * device's mark opens what can be changed about it. Other versions of the
 * game (other keys) follow; click one to open its page.
 */
export function VersionBar(props: LineProps) {
  const line = useSaveLine(props);
  return <VersionBarView {...props} line={line} />;
}

/** The version bar drawn from its data (`useSaveLine`); the game page reads the data itself to put the menu in 「更多」 when the bar has nothing to say. */
export function VersionBarView({
  overview,
  line,
  links = true,
}: {
  overview: Overview;
  line: SaveLineState;
  /** 「关联其他版本…」 at the end (the game page has it in 「更多」 instead). */
  links?: boolean;
}) {
  const t = useT();
  const s = t.savelib;
  const { me, game, members, lines, devs, groups, elsewhere, hereLabel, menu, split, openLink, dialog } = line;

  // Each mark is a device. What its saves are made on (the program's own icon and name) is said only
  // where it isn't what this page's version runs on: the same name on every mark says nothing.
  const platformOf = (id: string, marks: PlatformMarks | undefined) => {
    const mark = marks?.[id];
    return mark && mark.label !== hereLabel ? <PlatformMark mark={mark} size={15} /> : null;
  };
  const hereMark = me && (
    <>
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
        {platformOf(m.platform, lines?.platforms)}
        <DeviceChip name={m.device} kind={m.kind} />
      </span>
    );
  /** What a group of marks is, in a word before them. */
  const cap = (icon: string, text: string) => (
    <span className="line-cap">
      <Icon name={icon} size={12} />
      {text}
    </span>
  );
  const shown = !!game || groups.length > 0 || elsewhere.length > 0;

  return (
    <div className="version-bar">
      {shown && (
        <span className="version-bar-label">
          {s.devices} <Hint text={s.linesHint} />
        </span>
      )}
      {game && groups.length === 0 && (
        <span className="line-group">
          <Menu className="member here" title={s.changeHere} items={menu}>
            {hereMark}
          </Menu>
        </span>
      )}
      {groups.map((l) => (
        <span key={l.id} className={`line-group${l.shared ? "" : " own"}`} title={l.shared ? s.lineSharedTitle : s.lineOwnTitle(l.name)}>
          {l.shared ? l.members.some((m) => !m.here) && cap("link", s.capShared) : cap("unlink", s.capOwn)}
          {[...l.members].sort((a, b) => Number(b.here) - Number(a.here)).map(mark)}
        </span>
      ))}
      {elsewhere.length > 0 && (
        <span className="line-group elsewhere" title={s.elsewhereTitle}>
          {cap("library", s.capElsewhere)}
          {elsewhere.map((d) => (
            <span key={d.device} className="member">
              {platformOf(d.platform, devs?.platforms)}
              <DeviceChip name={d.device} kind={d.kind} title={d.added ? s.deviceAdded(d.device) : s.deviceInstalled(d.device)} />
              {!d.added && <span className="member-tag">{s.notAdded}</span>}
            </span>
          ))}
        </span>
      )}
      {links && (
        <div className="version-bar-actions">
          <button className="link" onClick={openLink}>
            <Icon name="link" size={14} /> {s.link}
          </button>
          {!game && members.length > 1 && (
            <button className="link" onClick={split}>
              {s.split}
            </button>
          )}
        </div>
      )}
      {dialog}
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
