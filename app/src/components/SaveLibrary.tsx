// The save library (docs/archive/plan-phase5.md §5): versions of one game (a Steam,
// Xbox, emulator version… on this PC or only in the cloud), linking them by
// hand. Which of them sync with each other is the page's 「同步」 row
// (SyncRow.tsx); moving saves from one version to another is the save
// migration screen (Migrate.tsx).
import { useEffect, useMemo, useState } from "react";
import { api, CloudOnlyView, errorText, GameDevices, GameSource, GameView, OtherInstall, Overview } from "../api";
import { outcomeText } from "../format";
import { currentLang, msg, useT } from "../i18n";
import { DeviceChip, learnDeviceKinds, PlatformMark, When } from "./kit";
import { Button, Hint, Icon, MenuItem, Modal, useUi } from "./ui";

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

/**
 * What the pages do with the versions of a game and how this one syncs:
 * versions installed here and not added, linking another version, splitting
 * this one off, and `items`, the settings of its syncing that aren't a
 * switch of the 「同步」 row (SyncRow.tsx), for the page's 「更多」. A game
 * Steam installed has its three choices on its Steam card.
 */
export function useVersions({
  overview,
  current,
  onChanged,
  onEditSaves,
}: {
  overview: Overview;
  current: string;
  onChanged: () => Promise<void>;
  /** Show where the game's save folders are set. */
  onEditSaves?: () => void;
}) {
  const t = useT();
  const s = t.savelib;
  const ui = useUi();
  const [linking, setLinking] = useState(false);
  const members = familyOf(overview, current);
  const me = members.find((m) => m.key === current);
  const game = me?.game;
  // The same game installed here but not in the library (a Steam version left to Steam Cloud): one click adds it.
  const [tick, setTick] = useState(0);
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

  const done = async (f: () => Promise<void>, ok: string) => {
    try {
      await f();
      ui.toast(ok);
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

  const items: MenuItem[] = [];
  if (game) {
    if (!game.store) items.push({ label: s.autoSync, checked: game.autoSync, onClick: () => done(() => api.updateGame(current, { autoSync: !game.autoSync }), game.autoSync ? msg().savelib.autoOff : msg().savelib.autoOn) });
    // Online auto-sync (sync/auto.rs): for every device it syncs with. Turned off even where it couldn't be turned on now.
    if (overview.cloud.kind !== "none") {
      const { on, blocked } = game.auto;
      const why = blocked && !on ? s.autoBlocked[blocked] : undefined;
      items.push({
        label: s.autoPull,
        checked: on,
        hint: why ?? s.autoPullHint,
        disabled: !!why,
        title: why,
        onClick: () => done(() => api.setAutoSync(current, !on), on ? msg().savelib.autoPullOff : msg().savelib.autoPullOn),
      });
    }
    if (onEditSaves) items.push({ label: s.editSaves, onClick: onEditSaves });
    if (members.length > 1) items.push({ label: s.split, onClick: split });
  }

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

  return { members, items, fresh, adding, add, split, openLink: () => setLinking(true), dialog };
}

/**
 * On the page of a game only the cloud has: the devices that have it, as
 * their lists of games say, then linking it with another version and
 * splitting it off. Who it syncs with is set once it is on this device.
 */
export function CloudDevices({ overview, current, onChanged }: { overview: Overview; current: string; onChanged: () => Promise<void> }) {
  const s = useT().savelib;
  const versions = useVersions({ overview, current, onChanged });
  const [devs, setDevs] = useState<GameDevices["devices"]>([]);
  useEffect(() => {
    let live = true;
    api.gameDevices(current).then(
      (d) => {
        learnDeviceKinds(d.devices.map((x) => ({ name: x.device, kind: x.kind })));
        if (live) setDevs(d.devices);
      },
      () => live && setDevs([]),
    );
    return () => void (live = false);
  }, [current]);
  return (
    <div className="gsync">
      {devs.length > 0 && (
        <>
          <span className="gsync-label">
            {s.devices} <Hint text={s.devicesHint} />
          </span>
          <div className="gsync-list">
            {devs.map((d) => (
              <span key={d.device} className="gsync-chip" title={d.added ? s.deviceAdded(d.device) : s.deviceInstalled(d.device)}>
                <DeviceChip name={d.device} kind={d.kind} />
                {!d.added && <span className="gsync-tag">{s.notAdded}</span>}
              </span>
            ))}
          </div>
        </>
      )}
      <div className="gsync-actions">
        <button className="link" onClick={versions.openLink}>
          <Icon name="link" size={14} /> {s.link}
        </button>
        {versions.members.length > 1 && (
          <button className="link" onClick={versions.split}>
            {s.split}
          </button>
        )}
      </div>
      {versions.dialog}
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
