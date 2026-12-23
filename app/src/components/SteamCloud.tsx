// Taking a game Steam installed over from Steam Cloud ("同步") and giving
// it back ("备份" again), one game or all backed-up ones (docs/archive/plan-v2.md,
// section 8). The control that leads here is in SteamGames.tsx.
import { useEffect, useState } from "react";
import { api, errorText, SteamCloudApp, SteamCloudDone, SteamCloudStatus } from "../api";
import { msg, useT } from "../i18n";
import { useWindowVisible } from "../useWindowVisible";
import { withSteamClosed } from "./steamAction";
import { Button, focusAnchor, Hint, Icon, Modal, useUi } from "./ui";

type Ui = ReturnType<typeof useUi>;

/** The backend's errors about Steam come with a code in front ("STEAM_CLOUD_ON: …"). */
const plain = (e: unknown) => errorText(e).replace(/^[A-Z_]+:\s*/, "");

/** Steam's own properties window of the game: its Steam Cloud switch is there. */
export const openSteamProperties = (ui: Ui, key: string) => api.steamCloudOpenProperties(key).catch((e) => ui.toast(plain(e), "bad"));

/**
 * Give the game back to Steam Cloud. Nothing of the saves changes, so
 * without a Steam plugin it is done at once and turning Steam Cloud on is
 * the user's to do in Steam. With a plugin that can, Steam turns it on
 * itself, once the user confirmed.
 */
export async function handBack(ui: Ui, game: { key: string; name: string; autoSync: boolean }, onChanged: () => Promise<void>) {
  const m = msg().steamCloud;
  // The control that asked, taken now (before anything waits): saves stay as
  // they are and taking over again is one click, so the question is a
  // Popconfirm at it, not a dialog.
  const anchor = focusAnchor();
  try {
    const before = await api.steamCloudStatus(game.key).catch(() => null);
    const viaPlugin = !!before?.plugin?.cloud;
    const turnsOn = viaPlugin && !!before && before.cloud !== "none" && !before.cloudEnabled;
    if (turnsOn && !(await ui.confirm({ title: m.handBackTitle(game.name), text: m.handBackText, confirm: m.handBack, anchor }))) return;
    const s = await withSteamClosed(ui, (close) => api.steamCloudHandBack(game.key, close, viaPlugin));
    if (!s) return;
    // "Backup only" means versions are stored again by themselves.
    if (!game.autoSync) await api.updateGame(game.key, { autoSync: true });
    if (viaPlugin && s.cloudEnabled && s.globalEnabled && !s.unsure) ui.toast(m.handedBackOn);
    else ui.toast(m.handedBack, "ok", { label: m.openProperties, run: () => openSteamProperties(ui, game.key) });
    await onChanged();
  } catch (e) {
    ui.toast(plain(e), "bad");
  }
}

/**
 * Taking a game over from Steam Cloud. With a Steam plugin that can, this
 * is the one confirmation that Steam Cloud gets turned off for the game:
 * Steam does it, and sets the launch options, while it runs. Without one,
 * the two things Steam's files have to show are the user's to bring about
 * in Steam, so they are listed as they read now; the check that counts is
 * the backend's when "take over" is pressed (with Steam closed its files
 * are as it left them).
 */
export function TakeOverDialog({ game, onClose, onDone }: { game: { key: string; name: string }; onClose: () => void; onDone: () => Promise<void> }) {
  const t = useT();
  const c = t.steamCloud;
  const ui = useUi();
  const visible = useWindowVisible();
  const [status, setStatus] = useState<SteamCloudStatus | null>(null);
  const [noWrapper, setNoWrapper] = useState(false);
  useEffect(() => {
    if (!visible) return;
    let live = true;
    const read = () =>
      api.steamCloudStatus(game.key).then(
        (s) => live && setStatus(s),
        () => undefined,
      );
    read();
    const timer = setInterval(read, 2000);
    return () => {
      live = false;
      clearInterval(timer);
    };
  }, [game.key, visible]);

  const off = !!status && (!status.cloudEnabled || !status.globalEnabled);
  const unsure = status?.unsure;
  // A Steam plugin reads and changes Steam's settings live; when the switch
  // is on, this dialog asks to let it turn it off.
  const viaPlugin = !!status?.plugin?.cloud;
  const ask = viaPlugin && !!status?.cloudUsed && !off;

  const take = async () => {
    try {
      const s = await withSteamClosed(ui, (close) => api.steamCloudTakeOver(game.key, !noWrapper, close, viaPlugin));
      if (!s) return;
      ui.toast(noWrapper ? msg().steamCloud.takenBackground : msg().steamCloud.taken);
      await onDone();
    } catch (e) {
      ui.toast(plain(e), "bad");
    }
  };

  const step = (done: boolean, text: string, hint: string, extra?: JSX.Element) => (
    <li className={done ? "done" : ""}>
      <Icon name={done ? "check" : "clock"} size={16} />
      <span>
        {text} <Hint text={hint} />
      </span>
      {extra}
    </li>
  );

  return (
    // A decision that changes Steam's settings: a click beside it never
    // closes it, and while "take over" works nothing does.
    <Modal
      title={c.takeOverTitle(game.name)}
      onClose={onClose}
      dismiss="normal"
      footer={
        <>
          <Button kind="ghost" onClick={onClose}>
            {t.common.cancel}
          </Button>
          <Button kind="primary" onClick={take} disabled={!status}>
            {c.takeOverDo}
          </Button>
        </>
      }
    >
      {ask ? (
        <>
          <p>
            {c.pluginOff} <Hint text={c.pluginOffHint} />
          </p>
          {!status?.synchronized && <ul className="steps-list">{step(false, c.stepSyncedTodo, c.stepSyncedHint)}</ul>}
        </>
      ) : status?.cloudUsed === false ? (
        // Steam Cloud doesn't keep the saves here: nothing is asked for in Steam.
        <p>{status.cloud === "off" ? c.stepOff : t.steamUse.syncNoCloudTitle}</p>
      ) : (
        <ul className="steps-list">
          {step(!!status?.synchronized, status?.synchronized ? c.stepSynced : c.stepSyncedTodo, c.stepSyncedHint)}
          {step(
            off,
            off ? c.stepOff : unsure ? c.stepOffUnsure(t.steamUse.unsureWhy[unsure]) : c.stepOffTodo,
            unsure ? `${t.steamUse.unsureHow[unsure]}\n${c.stepOffHint}` : c.stepOffHint,
            <Button small kind="ghost" onClick={() => openSteamProperties(ui, game.key)}>
              {c.openProperties}
            </Button>,
          )}
        </ul>
      )}
      <div className="check-line">
        <label>
          <input type="checkbox" checked={noWrapper} onChange={(e) => setNoWrapper(e.target.checked)} />
          {c.noWrapper}
        </label>
        <Hint text={c.noWrapperHint} />
      </div>
    </Modal>
  );
}

/**
 * Taking over every backed-up game. With a Steam plugin that can, this is
 * the one confirmation that Steam Cloud gets turned off for these games,
 * and Steam does it. Without one, Steam Cloud has to be off for all games
 * (the account's switch), which is the user's to do in Steam.
 */
export function TakeOverAllDialog({ games, onClose, onDone }: { games: SteamCloudApp[]; onClose: () => void; onDone: (done: SteamCloudDone[]) => Promise<void> }) {
  const t = useT();
  const c = t.steamCloud;
  const ui = useUi();
  const visible = useWindowVisible();
  const [status, setStatus] = useState<SteamCloudStatus | null>(null);
  const [noWrapper, setNoWrapper] = useState(false);
  // The account's switch as Steam has it now, read through any of the games.
  const probe = games[0]?.key;
  useEffect(() => {
    if (!probe || !visible) return;
    let live = true;
    const read = () =>
      api.steamCloudStatus(probe).then(
        (s) => live && setStatus(s),
        () => undefined,
      );
    read();
    const timer = setInterval(read, 2000);
    return () => {
      live = false;
      clearInterval(timer);
    };
  }, [probe, visible]);
  const off = status ? !status.globalEnabled : null;
  const unsure = status?.globalUnsure;
  // The launch options of all of them go through Steam too (or aren't changed).
  const viaPlugin = !!status?.plugin?.cloud && (noWrapper || status.plugin.launchOptions);

  const take = async () => {
    try {
      const done = await withSteamClosed(ui, (close) => api.steamCloudTakeOverAll(!noWrapper, close, viaPlugin));
      if (done) await onDone(done);
    } catch (e) {
      // Refused as a whole (Steam Cloud still on): the dialog stays.
      ui.toast(plain(e), "bad");
    }
  };

  return (
    <Modal
      title={c.takeOverAllTitle(games.length)}
      onClose={onClose}
      dismiss="normal"
      footer={
        <>
          <Button kind="ghost" onClick={onClose}>
            {t.common.cancel}
          </Button>
          <Button kind="primary" onClick={take} disabled={off === null} busyText={c.allTaking}>
            {c.takeOverDo}
          </Button>
        </>
      }
    >
      {viaPlugin && !off ? (
        <p>
          {c.pluginAllOff(games.length)} <Hint text={c.pluginAllOffHint} />
        </p>
      ) : (
        <ul className="steps-list">
          <li className={off ? "done" : ""}>
            <Icon name={off ? "check" : "clock"} size={16} />
            <span>
              {off ? c.stepAllOff : unsure ? c.stepAllOffUnsure(t.steamUse.unsureWhy[unsure]) : c.stepAllOffTodo}{" "}
              <Hint text={unsure ? `${t.steamUse.unsureHow[unsure]}\n${c.stepAllOffHint}` : c.stepAllOffHint} />
            </span>
          </li>
        </ul>
      )}
      <div className="check-line">
        <label>
          <input type="checkbox" checked={noWrapper} onChange={(e) => setNoWrapper(e.target.checked)} />
          {c.noWrapper}
        </label>
        <Hint text={c.noWrapperHint} />
      </div>
    </Modal>
  );
}
