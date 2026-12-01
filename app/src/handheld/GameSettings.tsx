// Big screen: a game's settings (the desktop game page's Steam and location
// cards, and 「不再管理」): where its program is (found automatically, or
// picked with the big screen's file browser), Steam for this version, and
// taking it out of the library. Its save folders are set in the desktop view.
import { useEffect, useState } from "react";
import { api, errorText, type Overview } from "../api";
import { steamable } from "../components/gameTags";
import { Badge, Icon, useUi } from "../components/ui";
import { healthText } from "../format";
import { msg, useT } from "../i18n";
import { Browse } from "./Browse";
import { Backdrop } from "./Frame";
import { useGameActions, versionName } from "./gameActions";
import { focusFirst, Hints, useButtons } from "./nav";
import { useAsk, withSteamClosedAsk } from "./Sheet";

const XBOX_HELPER = /gamelaunchhelper\.exe$/i;
const XBOX_DIR = /[\\/](XboxGames|WindowsApps|ModifiableWindowsApps)[\\/]/i;

export function GameSettings({
  overview,
  gameKey,
  onBack,
  onChanged,
  onRemoved,
}: {
  overview: Overview;
  gameKey: string;
  onBack: () => void;
  onChanged: () => Promise<void>;
  onRemoved: () => Promise<void>;
}) {
  const t = useT();
  const h = t.handheld;
  const g = t.game;
  const ui = useUi();
  const { ask, dialog } = useAsk();
  const actions = useGameActions({ overview, gameKey, ask, onChanged, onRemoved });
  const game = actions.game;
  const [browsing, setBrowsing] = useState(false);
  useEffect(() => {
    const id = requestAnimationFrame(focusFirst);
    return () => cancelAnimationFrame(id);
  }, []);
  useButtons({ b: onBack });
  if (!game) return null;
  const version = versionName(overview, gameKey);
  const health = healthText(game.health);
  const xboxProtected = !!game.exe && XBOX_DIR.test(game.exe) && !XBOX_HELPER.test(game.exe);

  const setExe = async (exe: string) => {
    try {
      await api.setGameExe(game.key, exe);
      ui.toast(msg().game.locationUpdated, "ok");
      await onChanged();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };
  /** Near the old location, or in the stores when there is none yet; used once the user says so. */
  const findExe = async () => {
    try {
      const found = await api.relocateAuto(game.key);
      const m = msg().game;
      if (!found) return ui.toast(game.exe ? m.notFoundMoved : m.notFoundAnywhere, "info");
      if (game.exe && found.toLowerCase() === game.exe.toLowerCase()) return ui.toast(m.alreadyHere, "info");
      if (await ask({ title: game.exe ? m.foundNewTitle : m.foundTitle, text: found, confirm: m.useLocation })) await setExe(found);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };
  /** The Xbox app's games start through its launch helper beside the Content folder. */
  const useHelper = async () => {
    const content = game.exe?.match(/^(.*?[\\/]Content)[\\/]/i)?.[1];
    if (!content) return ui.toast(msg().game.noContent, "bad");
    await setExe(`${content}\\gamelaunchhelper.exe`);
  };
  const repair = async () => {
    try {
      if ((await withSteamClosedAsk(ask, (close) => api.steamRepair(game.key, close).then(() => true))) === null) return;
      ui.toast(msg().game.repaired, "ok");
      await onChanged();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  return (
    <>
      <Backdrop art={game.art} />
      <main className="hh-main hh-settings">
        <section>
          <h2>
            {g.location} {game.exe && (game.exeExists ? <Badge tone="ok">{g.ok}</Badge> : <Badge tone="warn">{g.missing}</Badge>)}
          </h2>
          <p className="hh-path">{game.exe ?? g.noExe}</p>
          {game.exe && !game.exeExists && <p className="hh-warn">{g.moved}</p>}
          <div className="hh-list">
            <button data-nav data-autofocus className="hh-list-row" onClick={() => void findExe()}>
              <Icon name="locate" size={22} /> {g.findAuto}
            </button>
            <button data-nav className="hh-list-row" onClick={() => setBrowsing(true)}>
              <Icon name="folder" size={22} /> {g.pickExe}
            </button>
            {xboxProtected && game.exeExists && (
              <button data-nav className="hh-list-row" onClick={() => void useHelper()}>
                <Icon name="check" size={22} /> {g.useHelper}
                <span className="muted"> · {g.xboxProtectedShort}</span>
              </button>
            )}
          </div>
        </section>
        <section>
          <h2>
            Steam
            {version && <span className="muted"> · {version}</span>}
          </h2>
          {game.store ? (
            <p className="muted">{h.steamStoreNote}</p>
          ) : game.steam ? (
            <div className="hh-list">
              <button data-nav className={`hh-list-row${game.steam.enabled ? " on" : ""}`} onClick={() => void actions.toggleSteam()}>
                {game.steam.enabled ? "● " : "○ "}
                {g.steamTitle}
              </button>
              {game.health.state !== "ok" && game.health.state !== "disabled" && <p className={health.tone === "ok" || health.tone === "muted" ? "muted" : "hh-warn"}>{health.text}</p>}
              {health.fixable && (
                <button data-nav className="hh-list-row" onClick={() => void repair()}>
                  <Icon name="check" size={22} /> {g.repair}
                </button>
              )}
              {game.steam.created && (
                <button data-nav className="hh-list-row" onClick={() => void actions.removeSteam()}>
                  <Icon name="trash" size={22} /> {g.removeSteam}
                </button>
              )}
            </div>
          ) : steamable(game) ? (
            <div className="hh-list">
              <button data-nav className="hh-list-row" onClick={() => void actions.addSteam()}>
                <Icon name="steam" size={22} /> {h.addSteam(version)}
              </button>
              <p className="muted">{g.addSteamHint}</p>
            </div>
          ) : (
            <p className="muted">{game.health.state === "noSteam" ? health.text : g.addSteamNeedsExe}</p>
          )}
        </section>
        <section>
          <h2>{h.savesWhere}</h2>
          <p className="muted">{h.savesWhereDesktop}</p>
        </section>
        <section>
          <div className="hh-list">
            <button data-nav className="hh-list-row danger" onClick={() => void actions.stopManaging()}>
              <Icon name="unlink" size={22} /> {t.hub.actions.stop}
            </button>
          </div>
          <p className="muted">{msg().game.config.removeText}</p>
        </section>
      </main>
      <Hints
        items={[
          ["a", h.select],
          ["b", h.back],
        ]}
      />
      {browsing && (
        <Browse
          title={g.pickExe}
          mode="file"
          exts={["exe", "appimage", ""]}
          start={game.exe ?? game.install}
          onCancel={() => setBrowsing(false)}
          onPick={(p) => {
            setBrowsing(false);
            void setExe(p);
          }}
        />
      )}
      {dialog}
    </>
  );
}
