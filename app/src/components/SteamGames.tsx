// Games Steam installed (docs/archive/plan-v2.md, section 8; docs/ui-design.md):
// two plain ideas, worded the same everywhere. 备份 — Ludonimbus keeps a
// history while Steam Cloud keeps syncing, and never writes into the game;
// 同步 — Ludonimbus syncs instead of Steam Cloud. One control per game:
// 不备份 | 备份 | 同步 (a game without Steam Cloud: 不管 | 同步), on the
// Games page, in Settings → Steam and on the game's page.
import { useCallback, useEffect, useState } from "react";
import "../addGame.css";
import { api, errorText, GameView, Overview, SteamCloudApp, SteamCloudDone, SteamCloudNow, SteamCloudStatus } from "../api";
import { currentLang, msg, useT } from "../i18n";
import { onlyBackedUp } from "../syncRule";
import { Pill, Stat } from "./kit";
import { handBack, TakeOverAllDialog, TakeOverDialog } from "./SteamCloud";
import { withSteamClosed } from "./steamAction";
import { Alert, Button, Hint, Icon, Menu, Modal, Spinner, Toggle, useUi } from "./ui";

export type SteamUse = "none" | "backup" | "sync";

/** What a game Steam installed is set to, from its state and whether its entry syncs by itself. */
export function useOf(state: SteamCloudApp["state"] | null | undefined, autoSync: boolean, inLibrary: boolean): SteamUse {
  if (!inLibrary || !state) return "none";
  if (state === "managed") return autoSync ? "sync" : "none";
  return state === "backup" ? "backup" : "none";
}

/** The backend's errors about Steam come with a code in front ("STEAM_CLOUD_ON: …"). */
const plain = (e: unknown) => errorText(e).replace(/^[A-Z_]+:\s*/, "");

/**
 * The segmented control: 不备份 | 备份 | 同步. Without Steam Cloud (`cloud`
 * false) 不管 | 同步, unless the game is backed up all the same: it was added
 * while that couldn't be told.
 */
export function SteamUseControl({ value, cloud, disabled, onChange }: { value: SteamUse; cloud: boolean; disabled?: boolean; onChange: (to: SteamUse) => void }) {
  const t = useT();
  const u = t.steamUse;
  const options: Array<[SteamUse, string, string]> = cloud || value === "backup"
    ? [
        ["none", u.none, u.noneTitle],
        ["backup", u.backup, cloud ? u.backupTitle : u.backupNoCloudTitle],
        ["sync", u.sync, cloud ? u.syncTitle : u.syncNoCloudTitle],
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
  use: SteamUse;
  /** How Steam Cloud stands with it. */
  cloud: SteamCloudNow;
}

/**
 * 「同步」 for a game in the library, done at once when Ludonimbus has its
 * saves already: it was added so, as Steam Cloud doesn't keep it. `false`: it
 * has to be taken over, which is the dialog's to do. Goes by how the game is
 * now: one without Steam Cloud can be backed up all the same, when it was
 * added while that couldn't be told.
 */
export async function syncAtOnce(key: string): Promise<boolean> {
  const s = await api.steamCloudStatus(key);
  if (s.mode !== "managed" || s.cloud === "on" || s.cloud === "unsure") return false;
  await api.updateGame(key, { autoSync: true });
  return true;
}

/**
 * Changing what Ludonimbus does with a game Steam installed. 同步 goes
 * through the take-over dialog (with a Steam plugin, its one confirmation;
 * without, the steps in Steam); everything else is done at once.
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
        } else if (g.use === "sync") {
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
        if (await syncAtOnce(key)) ui.toast(m.syncOn(g.name));
        else setTaking({ key, name: g.name });
      } else if (g.key) {
        // The entry and its history in the cloud stay; the library shows it as 「不备份」 (docs/ui-design.md §4).
        const key = g.key;
        if (g.use === "sync" && g.cloud !== "none") await handBack(ui, { key, name: g.name, autoSync: true }, async () => undefined);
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

/** How Steam Cloud stands with a game, as a small mark; why, when it can't be told. */
export function CloudMark({ app }: { app: SteamCloudApp }) {
  const u = useT().steamUse;
  switch (app.cloud) {
    case "on":
      return <Pill tone="ok">{u.cloud}</Pill>;
    case "off":
      return <Pill tone="muted">{u.cloudOff}</Pill>;
    case "none":
      return <span className="muted small">{u.noCloud}</span>;
    case "unsure":
      return (
        <Pill tone="muted" title={app.unsure && u.unsureWhy[app.unsure]}>
          {u.cloudUnsure}
        </Pill>
      );
  }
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
  const has = (a: SteamCloudApp) => Number(a.cloud !== "none");
  return [...list].sort((x, y) => has(y) - has(x) || x.name.localeCompare(y.name, lang));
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
          const use = useOf(a.state, a.autoSync, !!a.key);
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
              <SteamUseControl
                value={use}
                // One that isn't added yet is backed up or synced by whether Steam Cloud keeps it here.
                cloud={a.key ? a.cloud !== "none" : a.cloudUsed}
                disabled={busy !== null}
                onChange={(to) => change({ appid: a.appid, key: a.key, name: a.name, use, cloud: a.cloud }, to)}
              />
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
  const count = (k: SteamUse) => apps.filter((a) => useOf(a.state, a.autoSync, !!a.key) === k).length;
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
 * On a game's page (its Settings tab): the same control for this game, the
 * one thing to fix when there is one (the launch options Steam lost), why a
 * game Ludonimbus syncs only uploads just now, and that nothing syncs one
 * that is only backed up while Steam Cloud doesn't either. `paused`: syncing
 * is paused on this device.
 */
export function SteamGamePanel({ game, paused, onChanged }: { game: GameView; paused: boolean; onChanged: () => Promise<void> }) {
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
  }, [game.key, store.mode, store.wrapper, store.cloud, store.unsure, game.lastSyncAt]);
  const use = useOf(store.mode, game.autoSync, true);
  const { change, dialog, busy } = useSteamUse(onChanged);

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
          cloud={store.cloud !== "none"}
          disabled={game.running || busy !== null}
          onChange={(to) => change({ appid: store.appid, key: game.key, name: game.name, use, cloud: store.cloud }, to)}
        />
      </div>
      {onlyBackedUp(game) && <Alert>{store.cloud === "none" ? u.backupNoCloud : u.backupCloudOff}</Alert>}
      {use === "sync" && store.unsure && !paused && (
        <Alert tone="warn" hint={`${u.unsureHow[store.unsure]}\n${u.uploadsOnlyHint}`}>
          {u.uploadsOnly(u.unsureWhy[store.unsure])}
        </Alert>
      )}
      {broken && (
        <div className="row">
          <span className="health health-warn">{c.wrapper[broken]}</span>
          <Button small kind="primary" icon="check" onClick={() => wrap(msg().steamCloud.repaired)} disabled={game.running} title={why}>
            {c.repair}
          </Button>
        </div>
      )}
      {use === "sync" && status?.cloudUsed === false && !store.wrapper && (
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
