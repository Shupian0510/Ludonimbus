// Games Steam installed (docs/archive/plan-v2.md, section 8; docs/ui-design.md):
// two plain ideas, worded the same everywhere. 备份 — Ludonimbus keeps a
// history while Steam Cloud keeps syncing, and never writes into the game;
// 同步 — Ludonimbus syncs instead of Steam Cloud. One control per game:
// 不备份 | 备份 | 同步 (a game without Steam Cloud: 不管 | 同步, unless it
// is given back to Steam Cloud first: steamCloudBack.ts), on the Games
// page, in Settings → Steam and on the game's page.
import { useCallback, useEffect, useState } from "react";
import "../addGame.css";
import { api, errorText, GameView, Overview, SteamCloudApp, SteamCloudDone, SteamCloudStatus } from "../api";
import { currentLang, msg, useT } from "../i18n";
import { givesBackFirst, offersSteamCloud } from "../steamCloudBack";
import { Pill, Stat } from "./kit";
import { handBack, openSteamProperties, TakeOverAllDialog, TakeOverDialog } from "./SteamCloud";
import { withSteamClosed } from "./steamAction";
import { Alert, Button, Hint, Icon, Menu, Modal, Spinner, Toggle, useUi } from "./ui";

export type SteamUse = "none" | "backup" | "sync";

/**
 * What a game Steam installed is set to now. "unsynced": Steam Cloud is
 * off for it and Ludonimbus doesn't sync it either (an older version
 * stopped 「同步」 halfway), so nobody does until the user chooses again;
 * none of the choices is it.
 */
export type SteamUseNow = SteamUse | "unsynced";

/**
 * What a game Steam installed is set to, from its state and whether its
 * entry syncs by itself. `cloud`: Steam Cloud would keep it (a game without
 * Steam Cloud that Ludonimbus doesn't sync is left alone: 「不管」).
 */
export function useOf(state: SteamCloudApp["state"] | null | undefined, autoSync: boolean, inLibrary: boolean, cloud = true): SteamUseNow {
  if (!inLibrary || !state) return "none";
  if (state === "managed" && autoSync) return "sync";
  if (state === "managed" || state === "unsynced") return cloud ? "unsynced" : "none";
  return state === "backup" ? "backup" : "none";
}

/** The backend's errors about Steam come with a code in front ("STEAM_CLOUD_ON: …"). */
const plain = (e: unknown) => errorText(e).replace(/^[A-Z_]+:\s*/, "");

/** The segmented control: 不备份 | 备份 | 同步 (without Steam Cloud: 不管 | 同步). */
export function SteamUseControl({ value, cloud, disabled, onChange }: { value: SteamUseNow; cloud: boolean; disabled?: boolean; onChange: (to: SteamUse) => void }) {
  const t = useT();
  const u = t.steamUse;
  const options: Array<[SteamUse, string, string]> = cloud
    ? [
        ["none", u.none, u.noneTitle],
        ["backup", u.backup, u.backupTitle],
        ["sync", u.sync, u.syncTitle],
      ]
    : [
        ["none", u.leave, u.noneTitle],
        ["sync", u.sync, u.syncNoCloudTitle],
      ];
  return (
    <div className="seg seg-text steam-use" role="radiogroup">
      {options.map(([id, label, title]) => (
        <button
          type="button"
          key={id}
          role="radio"
          aria-checked={value === id}
          className={`seg-opt-${id}${value === id ? " on" : ""}`}
          disabled={disabled}
          title={title}
          onClick={() => value !== id && onChange(id)}
        >
          {label}
        </button>
      ))}
    </div>
  );
}

/** A game Steam installed, as the control changes it. */
export interface SteamTarget {
  appid: number;
  key: string | null;
  name: string;
  use: SteamUseNow;
  /** Steam Cloud syncs it on this device (not: it has none). */
  cloudUsed: boolean;
  /** Ludonimbus lets go of it only by giving it back to Steam Cloud first (the backend's word). */
  givesCloudBack: boolean;
}

/**
 * Changing what Ludonimbus does with a game Steam installed. 同步 goes
 * through the take-over dialog (with a Steam plugin, its one confirmation;
 * without, the steps in Steam); everything else is done at once. Leaving
 * 同步 gives the game back to Steam Cloud first: until that is done (asked,
 * and Steam did it), the game stays as it was, and nothing is left with
 * nobody syncing it (#327).
 */
export function useSteamUse(onChanged: () => void | Promise<void>) {
  const ui = useUi();
  const [taking, setTaking] = useState<{ key: string; name: string } | null>(null);
  const [busy, setBusy] = useState<number | null>(null);

  const add = async (g: SteamTarget): Promise<string | null> => {
    const [d] = await api.steamCloudAdd([g.appid]);
    if (!d?.key || d.error) {
      ui.toast(`${g.name}：${plain(d?.error ?? "")}`, "bad");
      return null;
    }
    return d.key;
  };

  const change = async (g: SteamTarget, to: SteamUse) => {
    const m = msg().steamUse;
    if (to === g.use) return;
    setBusy(g.appid);
    try {
      if (to === "backup") {
        if (!g.key) {
          if (!(await add(g))) return;
          ui.toast(m.backupOn(g.name));
        } else if (g.use === "sync" || g.use === "unsynced") {
          // Back to Steam Cloud (with a plugin, Steam turns it on again once
          // confirmed); its own message says what is left to do in Steam.
          await handBack(ui, { key: g.key, name: g.name, autoSync: false }, async () => undefined);
        } else {
          await api.updateGame(g.key, { autoSync: true });
          ui.toast(m.backupOn(g.name));
        }
      } else if (to === "sync") {
        const key = g.key ?? (await add(g));
        if (!key) return;
        if (!offersSteamCloud(g) || g.use === "unsynced") {
          // No Steam Cloud to take over from, or it is off already for a
          // game taken over before: Ludonimbus syncs it.
          await api.updateGame(key, { autoSync: true });
          ui.toast(m.syncOn(g.name));
        } else {
          setTaking({ key, name: g.name });
        }
      } else if (g.key) {
        // The entry and its history in the cloud stay; the library shows it as 「不备份」 (docs/ui-design.md §4).
        const key = g.key;
        // Given back to Steam Cloud first; not done (not asked for, or it failed): nothing changes.
        const back = givesBackFirst(g);
        if (back && !(await handBack(ui, { key, name: g.name, autoSync: true }, async () => undefined))) return;
        await api.updateGame(key, { autoSync: false });
        // From backup, one click takes it back.
        const undo = g.use === "backup" ? { label: msg().savelib.undo, run: () => api.updateGame(key, { autoSync: true }).then(onChanged, (e) => ui.toast(plain(e), "bad")) } : undefined;
        ui.toast(m.noneOn(g.name), "ok", undo);
      }
      await onChanged();
    } catch (e) {
      ui.toast(plain(e), "bad");
    } finally {
      setBusy(null);
    }
  };

  const dialog = taking && (
    <TakeOverDialog
      game={taking}
      onClose={() => setTaking(null)}
      onDone={async () => {
        setTaking(null);
        await onChanged();
      }}
    />
  );
  return { change, dialog, busy };
}

/** Whether Steam Cloud keeps a game's saves on this device, as a small mark. */
export function CloudMark({ app }: { app: SteamCloudApp }) {
  const u = useT().steamUse;
  if (!offersSteamCloud(app)) return <span className="muted small">{u.noCloud}</span>;
  return app.cloudEnabled ? <Pill tone="ok">{u.cloud}</Pill> : <Pill tone="muted">{u.cloudOff}</Pill>;
}

/** The games Steam installed (`enabled`: read them), and reading them again. */
export function useSteamApps(enabled = true) {
  const [apps, setApps] = useState<SteamCloudApp[] | null>(null);
  const load = useCallback(
    () =>
      api.steamCloudApps().then(
        (a) => setApps(a),
        () => setApps([]),
      ),
    [],
  );
  useEffect(() => {
    if (enabled) void load();
  }, [enabled, load]);
  return { apps, load };
}

/** Games with Steam Cloud first, the ones without at the bottom, then by name. */
export function steamOrder(list: SteamCloudApp[], lang: string): SteamCloudApp[] {
  return [...list].sort((x, y) => Number(offersSteamCloud(y)) - Number(offersSteamCloud(x)) || x.name.localeCompare(y.name, lang));
}

/** A game's small icon, or its first letter while there is none. */
export function RowIcon({ src, name, size = 32 }: { src: string | null | undefined; name: string; size?: number }) {
  const [failed, setFailed] = useState(false);
  return src && !failed ? (
    <img className="ag-icon" src={src} alt="" width={size} height={size} loading="lazy" onError={() => setFailed(true)} />
  ) : (
    <span className="ag-icon ag-icon-letter" style={{ width: size, height: size }}>
      {name.slice(0, 1)}
    </span>
  );
}

/**
 * What is done to all of Steam's games at once: back up the ones not added
 * yet, back up the ones Steam installs from now on by themselves, and sync
 * all backed-up ones instead. Over the Steam list in Settings and over the
 * Games page's Steam category. `onChanged`: after a change (read Steam's
 * games and the library again). `onUnknown`: says what backing up all of
 * them did where it can be gone on from (games whose saves nothing knows);
 * without it, the bar says so itself.
 */
export function SteamBulkBar({ apps, onChanged, onUnknown }: { apps: SteamCloudApp[]; onChanged: () => void | Promise<void>; onUnknown?: (done: SteamCloudDone[]) => void | Promise<void> }) {
  const t = useT();
  const u = t.steamUse;
  const ui = useUi();
  const [auto, setAuto] = useState<boolean | null>(null);
  const [syncAll, setSyncAll] = useState(false);
  useEffect(() => {
    api.settings().then(
      (s) => setAuto(s.steamAutoBackup),
      () => setAuto(false),
    );
  }, []);

  const fresh = apps.filter((a) => !a.key).length;
  const backedUp = apps.filter((a) => a.key && a.state === "backup");
  const nameOf = (appid: number) => apps.find((a) => a.appid === appid)?.name ?? appid;
  const backupAll = async () => {
    try {
      const done = await api.steamCloudBackupAll();
      const ok = done.filter((d) => !d.error).length;
      const left = done.filter((d) => d.error && !(onUnknown && d.savesUnknown)).map((d) => `${nameOf(d.appid)}：${plain(d.error)}`);
      ui.toast(msg().steamUse.allAdded(ok), ok > 0 || done.length === 0 ? "ok" : "warn", undefined);
      if (left.length) ui.toast(left.join("\n"), "warn");
      await onUnknown?.(done);
      await onChanged();
    } catch (e) {
      ui.toast(plain(e), "bad");
    }
  };
  const setAutoBackup = async (v: boolean) => {
    try {
      await api.saveSettings({ steamAutoBackup: v });
      setAuto(v);
    } catch (e) {
      ui.toast(plain(e), "bad");
    }
  };
  /** All backed-up games synced instead: what it did, what it left. */
  const reportSyncAll = async (done: SteamCloudDone[]) => {
    setSyncAll(false);
    const ok = done.filter((d) => !d.error).length;
    const left = done.filter((d) => d.error).map((d) => `${nameOf(d.appid)}：${plain(d.error)}`);
    ui.toast(msg().steamUse.allSynced(ok), ok > 0 ? "ok" : "warn");
    if (left.length) ui.toast(left.join("\n"), "warn");
    await onChanged();
  };

  return (
    <div className="steam-games-head">
      <Button small icon="upload" onClick={backupAll} disabled={fresh === 0} busyText={u.allAdding}>
        {u.backupAll}
      </Button>
      <label className="steam-auto">
        <Toggle checked={!!auto} disabled={auto === null} onChange={setAutoBackup} />
        {u.autoNew}
        <Hint text={u.autoNewHint} />
      </label>
      <span className="grow" />
      <Hint text={u.hint} />
      <Menu title={t.saves.more} items={[{ label: u.syncAll, icon: "sync", onClick: () => setSyncAll(true), disabled: backedUp.length === 0, title: backedUp.length === 0 ? u.syncAllNone : undefined }]} />
      {syncAll && <TakeOverAllDialog games={backedUp} onClose={() => setSyncAll(false)} onDone={reportSyncAll} />}
    </div>
  );
}

/**
 * Every game Steam installed, one row each: its icon (the one Steam keeps),
 * name, whether Steam Cloud keeps it, and the control; games with Steam
 * Cloud first. On top: what is done to all of them at once (`SteamBulkBar`).
 * Settings → Steam → "Choose…" opens it.
 */
export function SteamGames({ overview, onChanged }: { overview: Overview | null; onChanged: () => void | Promise<void> }) {
  const t = useT();
  const u = t.steamUse;
  const { apps, load } = useSteamApps();
  const reload = async () => {
    await load();
    await onChanged();
  };
  const { change, dialog, busy } = useSteamUse(reload);

  if (!apps) {
    return (
      <div className="center pad">
        <Spinner />
      </div>
    );
  }
  if (apps.length === 0) return <p className="muted pad">{u.empty}</p>;

  // The icon chosen in Ludonimbus, else the one Steam keeps.
  const iconOf = (a: SteamCloudApp) => overview?.games.find((g) => g.key === a.key)?.art.icon ?? a.icon ?? null;
  const shown = steamOrder(apps, currentLang());

  return (
    <div className="steam-games">
      <SteamBulkBar apps={apps} onChanged={reload} />
      <div className="ag-list">
        {shown.map((a) => {
          const cloud = offersSteamCloud(a);
          const use = useOf(a.state, a.autoSync, !!a.key, cloud);
          return (
            <div key={a.appid} className="ag-row ag-row-steam">
              <RowIcon src={iconOf(a)} name={a.name} />
              <span className="ag-name" title={a.name}>
                {a.name}
              </span>
              <span className="ag-cell">
                <CloudMark app={a} />
              </span>
              <span className="ag-busy">{busy === a.appid && <Spinner />}</span>
              <SteamUseControl value={use} cloud={cloud} disabled={busy !== null} onChange={(to) => change({ appid: a.appid, key: a.key, name: a.name, use, cloudUsed: a.cloudUsed, givesCloudBack: a.givesCloudBack }, to)} />
            </div>
          );
        })}
      </div>
      {dialog}
    </div>
  );
}

/** Settings → Steam: how many are backed up and synced, and the list one click away. */
export function SteamGamesRow({ overview = null, onChanged }: { overview?: Overview | null; onChanged: () => void | Promise<void> }) {
  const t = useT();
  const u = t.steamUse;
  const [apps, setApps] = useState<SteamCloudApp[] | null>(null);
  const [open, setOpen] = useState(false);
  const load = () => api.steamCloudApps().then(setApps, () => setApps([]));
  useEffect(() => void load(), []);
  if (!apps || apps.length === 0) return null;
  const count = (k: SteamUse) => apps.filter((a) => useOf(a.state, a.autoSync, !!a.key, offersSteamCloud(a)) === k).length;
  return (
    <div className="field">
      <span>
        {u.title} <Hint text={u.hint} />
      </span>
      <div className="row">
        <Stat icon="upload" title={u.backup}>
          {u.countBackup(count("backup"))}
        </Stat>
        <Stat icon="sync" title={u.sync}>
          {u.countSync(count("sync"))}
        </Stat>
        <Button small onClick={() => setOpen(true)}>
          {u.manage}
        </Button>
      </div>
      {open && (
        <Modal
          title={u.title}
          wide
          onClose={() => {
            setOpen(false);
            void load();
          }}
        >
          <SteamGames overview={overview} onChanged={onChanged} />
        </Modal>
      )}
    </div>
  );
}

/**
 * On a game's page (its Settings tab): the same control for this game, and
 * the one thing to fix when there is one: the launch options Steam lost, or
 * Steam Cloud off with nobody syncing the game (#327, #344).
 */
export function SteamGamePanel({ game, onChanged }: { game: GameView; onChanged: () => Promise<void> }) {
  const t = useT();
  const u = t.steamUse;
  const c = t.steamCloud;
  const ui = useUi();
  const store = game.store!;
  const [status, setStatus] = useState<SteamCloudStatus | null>(null);
  useEffect(() => {
    let live = true;
    api.steamCloudStatus(game.key).then(
      (s) => live && setStatus(s),
      () => live && setStatus(null),
    );
    return () => void (live = false);
  }, [game.key, store.mode, store.wrapper, game.lastSyncAt]);
  // Steam Cloud's choices unless the backend says the game has none and isn't given back first.
  const cloud = !status || offersSteamCloud(status);
  const use = useOf(store.mode, game.autoSync, true, cloud);
  const { change, dialog, busy } = useSteamUse(onChanged);
  // Steam Cloud off with Ludonimbus only backing up: off for Ludonimbus's
  // sake (a hand-over that went no further: it can go on, or Steam Cloud
  // on again), or the user's own doing (only said: theirs to change).
  const halfway = use === "backup" && !!status?.cloudOffForLudonimbus;
  // Off for Ludonimbus's sake, though what Steam says reads on: only Steam's
  // files that can't tell (from before it was turned off, or not readable
  // just now), with no plugin to say how it is.
  const unsure = !!status?.cloudOffForLudonimbus && !!status.cloudEnabled;
  const offInSteam = use === "backup" && !halfway && !!status?.cloudUsed && (!status.cloudEnabled || !status.globalEnabled);
  const viaPlugin = !!status?.plugin?.cloud;
  const reopen = async () => {
    try {
      const s = await withSteamClosed(ui, (close) => api.steamCloudHandBack(game.key, close, true));
      if (!s) return;
      if (s.cloudEnabled && s.globalEnabled) ui.toast(c.handedBackOn);
      else ui.toast(u.notReopened, "warn", { label: c.openProperties, run: () => openSteamProperties(ui, game.key) });
      await onChanged();
    } catch (e) {
      ui.toast(plain(e), "bad");
    }
  };
  const properties = (
    <Button small onClick={() => openSteamProperties(ui, game.key)}>
      {c.openProperties}
    </Button>
  );

  /** Put the wrapper (back) into the launch options of a game Ludonimbus syncs. */
  const wrap = async (ok: string) => {
    try {
      if ((await withSteamClosed(ui, (close) => api.steamCloudTakeOver(game.key, true, close))) === null) return;
      ui.toast(ok);
      await onChanged();
    } catch (e) {
      ui.toast(plain(e), "bad");
    }
  };
  const broken = store.wrapper && status?.wrapper && status.wrapper !== "ok" ? status.wrapper : null;
  const why = game.running ? t.savelib.running : undefined;

  return (
    <section className="panel">
      <div className="panel-head">
        <Icon name="steam" />
        <h3>{u.panelTitle}</h3>
        <Hint text={u.hint} />
        <span className="grow" />
        {busy !== null && <Spinner />}
        <SteamUseControl
          value={use}
          cloud={cloud}
          disabled={game.running || busy !== null}
          onChange={(to) => change({ appid: store.appid, key: game.key, name: game.name, use, cloudUsed: status?.cloudUsed !== false, givesCloudBack: !!status?.givesCloudBack }, to)}
        />
      </div>
      {broken && (
        <div className="row">
          <span className="health health-warn">{c.wrapper[broken]}</span>
          <Button small kind="primary" icon="check" onClick={() => wrap(msg().steamCloud.repaired)} disabled={game.running} title={why}>
            {c.repair}
          </Button>
        </div>
      )}
      {use === "unsynced" && (
        <Alert tone="warn" hint={u.unsyncedHint}>
          {u.unsyncedText}
        </Alert>
      )}
      {halfway && (
        <Alert
          tone="warn"
          hint={unsure ? u.halfwayUnsureHint : viaPlugin ? u.halfwayHint : u.halfwayHintNoPlugin}
          action={
            viaPlugin ? (
              <Button small onClick={reopen} disabled={game.running} title={why}>
                {u.reopen}
              </Button>
            ) : (
              properties
            )
          }
        >
          {unsure ? u.unsureText : u.halfwayText}
        </Alert>
      )}
      {use === "sync" && unsure && (
        <Alert tone="warn" hint={u.unsureHint} action={properties}>
          {u.unsureText}
        </Alert>
      )}
      {offInSteam && (
        <Alert tone="info" hint={u.offInSteamHint} action={properties}>
          {u.offInSteamText}
        </Alert>
      )}
      {use === "sync" && !cloud && !store.wrapper && (
        <div className="row">
          <span className="muted small">{u.background}</span>
          <Button small onClick={() => wrap(msg().steamUse.syncOn(game.name))} disabled={game.running} title={why}>
            {c.beforeLaunch}
          </Button>
        </div>
      )}
      {dialog}
    </section>
  );
}
