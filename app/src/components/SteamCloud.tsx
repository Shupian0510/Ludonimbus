// Taking a game Steam installed over from Steam Cloud ("同步") and giving
// it back ("备份" again), one game or all backed-up ones (docs/archive/plan-v2.md,
// section 8). The control that leads here is in SteamGames.tsx.
import { useEffect, useState } from "react";
import { api, errorText, SteamCloudApp, SteamCloudDone, SteamCloudStatus } from "../api";
import { msg, useT } from "../i18n";
import { steamChosen, takeOverSteps, type SteamUse } from "../steamCloudBack";
import { useWindowVisible } from "../useWindowVisible";
import { withSteamClosed } from "./steamAction";
import { Button, Hint, Icon, Modal, useUi } from "./ui";

type Ui = ReturnType<typeof useUi>;

/** The backend's errors about Steam come with a code in front ("STEAM_CLOUD_ON: …"). */
const plain = (e: unknown) => errorText(e).replace(/^[A-Z_]+:\s*/, "");

/** Steam's own properties window of the game: its Steam Cloud switch is there. */
export const openSteamProperties = (ui: Ui, key: string) => api.steamCloudOpenProperties(key).catch((e) => ui.toast(plain(e), "bad"));

/**
 * Give the game back to Steam Cloud. Nothing of the saves changes, so
 * without a Steam plugin it is done at once and turning Steam Cloud on is
 * the user's to do in Steam. With a plugin that can, Steam turns it on
 * itself, once the user confirmed. `false`: it wasn't given back, as the user
 * said no. `to` is the choice that led here and `before` how the game stood
 * as it was made: whether versions are stored by themselves from then on is
 * the caller's to set, and so is saying how the game stands then (`steamChosen`).
 * `anchor`: the control that asked. Saves stay as they are and taking over
 * again is one click, so the question is a Popconfirm at it, not a dialog.
 */
export async function handBack(ui: Ui, game: { key: string; name: string }, to: Exclude<SteamUse, "sync">, before: SteamCloudStatus, anchor: HTMLElement | null): Promise<boolean> {
  const m = msg().steamCloud;
  if (before.turnsOn) {
    const asked =
      to === "backup"
        ? { title: m.handBackTitle(game.name), text: m.handBackText, confirm: m.handBack }
        : { title: m.handBackNoneTitle(game.name), text: m.handBackNoneText, confirm: m.handBackNone };
    const text = before.account === "off" ? m.handBackAllOff : asked.text;
    if (!(await ui.confirm({ ...asked, text, anchor }))) return false;
  }
  return (await withSteamClosed(ui, (close) => api.steamCloudHandBack(game.key, close, !!before.plugin?.cloud))) !== null;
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

  // A Steam plugin reads and changes Steam's settings live; when the switch
  // is on, this dialog asks to let it turn it off.
  const viaPlugin = !!status?.plugin?.cloud;
  const { ask, synced, off, unsure } = takeOverSteps(status);

  const take = async () => {
    try {
      const s = await withSteamClosed(ui, (close) => api.steamCloudTakeOver(game.key, !noWrapper, close, viaPlugin));
      if (!s) return;
      // How it stands now, which isn't always synced both ways (Steam Cloud turned on again just then).
      const said = steamChosen("sync", s.shown, game.name, false);
      const { taken, takenBackground } = msg().steamCloud;
      if (said.tone === "ok") ui.toast(noWrapper ? takenBackground : s.wrapper === "ok" ? taken : said.text);
      else ui.note(said.text, said.tone);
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
          {synced === false && <ul className="steps-list">{step(false, c.stepSyncedTodo, c.stepSyncedHint)}</ul>}
        </>
      ) : (
        <ul className="steps-list">
          {synced !== null && step(synced, synced ? c.stepSynced : c.stepSyncedTodo, c.stepSyncedHint)}
          {off !== null &&
            step(
              off,
              off ? c.stepOff : unsure ? c.stepOffUnsure(unsure.why) : c.stepOffTodo,
              unsure ? t.steamUse.sentences(unsure.how, c.stepOffHint) : c.stepOffHint,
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
  const account = status?.account ?? null;
  const off = account === "off";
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
          <Button kind="primary" onClick={take} disabled={account === null} busyText={c.allTaking}>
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
              {off ? c.stepAllOff : account === "unsure" ? c.stepAllOffUnsure : c.stepAllOffTodo} <Hint text={c.stepAllOffHint} />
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
