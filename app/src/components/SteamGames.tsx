// Games Steam installed (docs/archive/plan-v2.md, section 8; docs/ui-design.md):
// two plain ideas, worded the same everywhere. 备份 — Ludonimbus keeps a
// history while Steam Cloud keeps syncing, and never writes into the game;
// 同步 — Ludonimbus syncs instead of Steam Cloud. One control per game:
// 不备份 | 备份 | 同步 (a game that isn't Steam Cloud's: 不管 | 同步), on the
// Games page, in Settings → Steam and on the game's page. What it offers and
// shows is the backend's word (`shown`), the same everywhere; what a choice
// does is in steamCloudBack.ts.
import { useCallback, useEffect, useState } from "react";
import "../addGame.css";
import { api, errorText, GameView, Overview, SteamCloudApp, SteamCloudDone, SteamCloudShown, SteamCloudStatus, SteamCloudUse } from "../api";
import { currentLang, msg, useT } from "../i18n";
import { givenBack, steamNotice, steamPlan, type SteamNotice, type SteamUse } from "../steamCloudBack";
import { useWindowVisible } from "../useWindowVisible";
import { Pill, Stat } from "./kit";
import { handBack, openSteamProperties, TakeOverAllDialog, TakeOverDialog } from "./SteamCloud";
import { withSteamClosed } from "./steamAction";
import { Alert, Button, Hint, Icon, Menu, Modal, Spinner, Toggle, useUi } from "./ui";

/** The backend's errors about Steam come with a code in front ("STEAM_CLOUD_ON: …"). */
const plain = (e: unknown) => errorText(e).replace(/^[A-Z_]+:\s*/, "");

/** The segmented control: 不备份 | 备份 | 同步 (without Steam Cloud's choices: 不管 | 同步). */
export function SteamUseControl({ shown, disabled, onChange }: { shown: SteamCloudShown; disabled?: boolean; onChange: (to: SteamUse) => void }) {
  const t = useT();
  const u = t.steamUse;
  const value = shown.now;
  const options: Array<[SteamUse, string, string]> = shown.cloudChoices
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
  /** The choice the control shows for it. */
  use: SteamCloudUse;
}

/**
 * Changing what Ludonimbus does with a game Steam installed. How it stands is
 * read as the choice is made (`steamPlan`: what that then takes), and the
 * library is read again whatever became of it. 同步 of a game that is Steam
 * Cloud's goes through the take-over dialog (with a Steam plugin, its one
 * confirmation; without, the steps in Steam); everything else is done at
 * once. Leaving 同步 gives the game back to Steam Cloud first: until that is
 * done (asked, and Steam did it), the game stays as it was, and nothing is
 * left with nobody syncing it unsaid (#327).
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

  const choose = async (g: SteamTarget, to: SteamUse) => {
    const m = msg().steamUse;
    const key = g.key ?? (await add(g));
    if (!key) return;
    const s = await api.steamCloudStatus(key);
    if (!g.key && to !== "sync") {
      // Added as Steam Cloud has it: backed up, or synced when Steam Cloud doesn't keep it after all.
      ui.toast(s.shown.now === "sync" ? m.syncOn(g.name) : m.backupOn(g.name));
      return;
    }
    const plan = steamPlan(s, to);
    if (plan.first === "takeOver") return setTaking({ key, name: g.name });
    if (plan.first === "giveBack" && to !== "sync") {
      // Back to Steam Cloud (with a plugin, Steam turns it on again once
      // confirmed). Not done (not asked for, or it failed): nothing changes.
      const cloud = await handBack(ui, { key, name: g.name }, to);
      if (!cloud) return;
      await api.updateGame(key, { autoSync: plan.autoSync });
      const { text, turnOn } = givenBack(to, cloud, g.name);
      ui.toast(text, "ok", turnOn ? { label: msg().steamCloud.openProperties, run: () => openSteamProperties(ui, key) } : undefined);
      return;
    }
    await api.updateGame(key, { autoSync: plan.autoSync });
    if (to === "none") {
      // The entry and its history in the cloud stay; the library shows it as 「不备份」 (docs/ui-design.md §4).
      // From backup, one click takes it back.
      const undo = s.shown.now === "backup" ? { label: msg().savelib.undo, run: () => api.updateGame(key, { autoSync: true }).then(onChanged, (e) => ui.toast(plain(e), "bad")) } : undefined;
      ui.toast(m.noneOn(g.name), "ok", undo);
    } else ui.toast(to === "sync" ? m.syncOn(g.name) : m.backupOn(g.name));
  };

  const change = async (g: SteamTarget, to: SteamUse) => {
    if (to === g.use) return;
    setBusy(g.appid);
    try {
      await choose(g, to).catch((e) => ui.toast(plain(e), "bad"));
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

/** How Steam Cloud stands with a game, as a small mark. */
export function CloudMark({ app }: { app: SteamCloudApp }) {
  const u = useT().steamUse;
  const cloud = app.shown.cloud;
  if (cloud === "none") return <span className="muted small">{u.noCloud}</span>;
  return cloud === "on" ? <Pill tone="ok">{u.cloud}</Pill> : <Pill tone="muted">{u.cloudOff}</Pill>;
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
  const has = (a: SteamCloudApp) => Number(a.shown.cloud !== "none");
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
        {shown.map((a) => (
          <div key={a.appid} className="ag-row ag-row-steam">
            <RowIcon src={iconOf(a)} name={a.name} />
            <span className="ag-name" title={a.name}>
              {a.name}
            </span>
            <span className="ag-cell">
              <CloudMark app={a} />
            </span>
            <span className="ag-busy">{busy === a.appid && <Spinner />}</span>
            <SteamUseControl shown={a.shown} disabled={busy !== null} onChange={(to) => change({ appid: a.appid, key: a.key, name: a.name, use: a.shown.now }, to)} />
          </div>
        ))}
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
  const count = (k: SteamUse) => apps.filter((a) => a.shown.now === k).length;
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

/** The choice a library entry is set to, until the backend said how the game stands. */
const NOW: Record<SteamCloudApp["state"], SteamCloudUse> = { steam: "none", backup: "backup", managed: "sync", unsynced: "unsynced" };

/**
 * On a game's page (the 「Steam 云存档」 card): the same control for this
 * game, and the one thing to fix when there is one: the launch options Steam
 * lost, or a choice that isn't what happens to the game now, mostly as Steam
 * Cloud is off and nobody syncs it (#327, #344; `steamNotice`).
 */
export function SteamGamePanel({ game, onChanged }: { game: GameView; onChanged: () => Promise<void> }) {
  const t = useT();
  const u = t.steamUse;
  const c = t.steamCloud;
  const ui = useUi();
  const store = game.store!;
  const visible = useWindowVisible();
  const [status, setStatus] = useState<SteamCloudStatus | null>(null);
  useEffect(() => {
    if (!visible) return;
    let live = true;
    const read = () =>
      void api.steamCloudStatus(game.key).then(
        (s) => live && setStatus(s),
        () => live && setStatus(null),
      );
    read();
    // Back from Steam, where the game's Steam Cloud may have been turned on or off.
    window.addEventListener("focus", read);
    return () => {
      live = false;
      window.removeEventListener("focus", read);
    };
  }, [game.key, store.mode, store.wrapper, game.lastSyncAt, visible]);
  const shown = status?.shown ?? { now: NOW[store.mode], cloudChoices: true, cloud: "on" };
  const { change, dialog, busy } = useSteamUse(onChanged);
  const viaPlugin = !!status?.plugin?.cloud;
  const reopen = async () => {
    try {
      const s = await withSteamClosed(ui, (close) => api.steamCloudHandBack(game.key, close, true));
      if (!s) return;
      if (s.shown.cloud === "on") ui.toast(c.handedBackOn);
      else ui.toast(u.notReopened, "warn", { label: c.openProperties, run: () => openSteamProperties(ui, game.key) });
      await onChanged();
    } catch (e) {
      ui.toast(plain(e), "bad");
    }
  };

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

  const properties = (
    <Button small onClick={() => openSteamProperties(ui, game.key)}>
      {c.openProperties}
    </Button>
  );
  // Off for Ludonimbus's sake: a plugin turns it on again.
  const turnOn = viaPlugin ? (
    <Button small onClick={reopen} disabled={game.running} title={why}>
      {u.reopen}
    </Button>
  ) : (
    properties
  );
  const notices: Record<SteamNotice, { tone: "warn" | "info"; text: string; hint: string; action?: JSX.Element }> = {
    unsynced: { tone: "warn", text: u.unsyncedText, hint: u.unsyncedHint },
    halfway: { tone: "warn", text: u.halfwayText, hint: viaPlugin ? u.halfwayHint : u.halfwayHintNoPlugin, action: turnOn },
    halfwayUnsure: { tone: "warn", text: u.unsureText, hint: u.halfwayUnsureHint, action: turnOn },
    unsure: { tone: "warn", text: u.unsureText, hint: u.unsureHint, action: properties },
    onAgain: { tone: "info", text: u.onAgainText, hint: u.onAgainHint, action: properties },
    off: { tone: "info", text: u.offInSteamText, hint: u.offInSteamHint, action: properties },
    offLeft: { tone: "info", text: u.offLeftText, hint: u.offLeftHint, action: properties },
    noCloud: { tone: "info", text: u.noCloudBackupText, hint: u.noCloudHint },
    noCloudLeft: { tone: "info", text: u.noCloudLeftText, hint: u.noCloudHint },
  };
  const said = status && steamNotice(status);
  const notice = said && notices[said];

  return (
    <section className="panel">
      <div className="panel-head">
        <Icon name="steam" />
        <h3>{u.panelTitle}</h3>
        <Hint text={u.hint} />
        <span className="grow" />
        {busy !== null && <Spinner />}
        <SteamUseControl shown={shown} disabled={game.running || busy !== null} onChange={(to) => change({ appid: store.appid, key: game.key, name: game.name, use: shown.now }, to)} />
      </div>
      {broken && (
        <div className="row">
          <span className="health health-warn">{c.wrapper[broken]}</span>
          <Button small kind="primary" icon="check" onClick={() => wrap(msg().steamCloud.repaired)} disabled={game.running} title={why}>
            {c.repair}
          </Button>
        </div>
      )}
      {notice && (
        <Alert tone={notice.tone} hint={notice.hint} action={notice.action}>
          {notice.text}
        </Alert>
      )}
      {shown.now === "sync" && !shown.cloudChoices && !store.wrapper && (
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
