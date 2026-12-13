// Big screen: a game's settings (the desktop game page's 「同步」 row, its
// Steam and location cards, and 「不再管理」): which devices and versions it
// syncs with, where its program is (found automatically, or picked with the
// big screen's file browser), where its saves are (and another folder in their
// place), Steam for this version, and taking it out of the library.
import { useEffect, useState } from "react";
import { achievementsApi } from "../achievementsApi";
import { api, errorText, type Overview, type SteamPlaytimeGap } from "../api";
import { folderNote, useSavePlaces } from "../components/SavePlaces";
import { SyncMark, useGameSync } from "../components/SyncRow";
import { steamable } from "../components/gameTags";
import { Badge, Icon, Spinner, useUi } from "../components/ui";
import { duration, healthText } from "../format";
import { msg, useT } from "../i18n";
import { Browse } from "./Browse";
import { Backdrop } from "./Frame";
import { useGameActions, versionName } from "./gameActions";
import { focusFirst, Hints, useButtons, useHighlight } from "./nav";
import { useAsk, withSteamClosedAsk } from "./Sheet";

const XBOX_HELPER = /gamelaunchhelper\.exe$/i;
const XBOX_DIR = /[\\/](XboxGames|WindowsApps|ModifiableWindowsApps)[\\/]/i;

export function GameSettings({
  overview,
  gameKey,
  row,
  onBack,
  onOpen,
  onConvert,
  onChanged,
  onRemoved,
}: {
  overview: Overview;
  gameKey: string;
  /** The mark of 「同步」 to begin on (`SyncNode.id`): back from the conversion it led to. */
  row?: string;
  onBack: () => void;
  /** Another version's page. */
  onOpen: (key: string) => void;
  /** 「存档转换」, to bring the progress of another version (its `SyncVersion.id`) into this one. */
  onConvert: (other: string) => void;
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
  const sync = useGameSync({ overview, current: gameKey, disabled: !!game?.running, onChanged, onOpen, onConvert });
  // What the highlighted one of those means is said under them.
  const at = useHighlight("data-sync");
  const [browsing, setBrowsing] = useState(false);
  const places = useSavePlaces(game, game?.ownSaves.join("|") ?? "", onChanged);
  // Picking another save folder in the place of this one (null: the first).
  const [placing, setPlacing] = useState<{ from: string | null } | null>(null);
  // In Steam: playtime Steam lost (offered to put back), and whether the
  // achievements the plugin shows can be read again (a source linked).
  const [steamGap, setSteamGap] = useState<SteamPlaytimeGap | null>(null);
  const [achLinked, setAchLinked] = useState(false);
  const [restored, setRestored] = useState(0);
  const inSteam = game?.steam ? `${game.key}:${game.steam.appid}` : null;
  useEffect(() => {
    setSteamGap(null);
    setAchLinked(false);
    if (!inSteam || !game) return;
    let live = true;
    api.steamPlaytimeGap(game.key).then(
      (gap) => live && setSteamGap(gap),
      () => undefined,
    );
    achievementsApi.view(game.key).then(
      (v) => live && setAchLinked(!!v.source),
      () => undefined,
    );
    return () => void (live = false);
  }, [inSteam, game?.running, restored]);
  useEffect(() => {
    const id = requestAnimationFrame(focusFirst);
    return () => cancelAnimationFrame(id);
  }, []);
  useButtons({ b: onBack });
  if (!game) return null;
  const version = versionName(overview, gameKey);
  const health = healthText(game.health);
  const xboxProtected = !!game.exe && XBOX_DIR.test(game.exe) && !XBOX_HELPER.test(game.exe);

  const setExe = async (exe: string, file: string | null = null) => {
    try {
      await api.setGameExe(game.key, exe, file);
      ui.toast(msg().game.locationUpdated, "ok");
      await onChanged();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };
  /** Near the old location; in the stores, or with its emulator, when there is none yet. Used once the user says so. */
  const findExe = async () => {
    try {
      const found = await api.relocateAuto(game.key);
      const m = msg().game;
      const emulator = game.source.kind === "emulator" ? game.source.name : null;
      if (!found) return ui.toast(emulator && !game.playable ? m.notFoundEmulator(emulator) : game.exe ? m.notFoundMoved : m.notFoundAnywhere, "info");
      const onlyFile = !!game.exe && found.exe.toLowerCase() === game.exe.toLowerCase();
      if (onlyFile && !found.file) return ui.toast(m.alreadyHere, "info");
      const title = onlyFile ? m.foundFileTitle : game.exe ? m.foundNewTitle : m.foundTitle;
      const text = [onlyFile ? null : found.exe, found.file].filter(Boolean).join("\n");
      if (await ask({ title, text, confirm: m.useLocation })) await setExe(found.exe, found.file);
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
  const restorePlaytime = async () => {
    if (!steamGap) return;
    try {
      if ((await withSteamClosedAsk(ask, (close) => api.steamPlaytimeRestore(game.key, close).then(() => true))) === null) return;
      ui.toast(msg().game.steamPlaytime.restored(duration(steamGap.expectedMinutes * 60)), "ok");
      setRestored((n) => n + 1);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };
  const restoreAchievements = async () => {
    try {
      const v = await achievementsApi.refresh(game.key);
      ui.toast(msg().game.steamAchievements.restored(v.unlocked, v.total), "ok");
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  return (
    <>
      <Backdrop art={game.art} />
      <main className="hh-main hh-settings">
        {sync.shown && (
          <section>
            <h2>{sync.bySteam ? t.savelib.syncRowSteam : t.savelib.syncRow}</h2>
            <div className={`hh-list hh-syncs${sync.bySteam ? " by-steam" : ""}`}>
              {sync.nodes.map((n, i) => (
                <button
                  key={n.id}
                  data-nav
                  data-autofocus={(sync.nodes.some((x) => x.id === row) ? n.id === row : i === 0) || undefined}
                  data-sync={n.id}
                  className={`hh-list-row hh-sync ${n.joined ?? ""}`}
                  role={n.checked === undefined ? undefined : "switch"}
                  aria-checked={n.checked}
                  aria-disabled={n.locked || !n.act ? true : undefined}
                  onClick={() => (n.locked ? ui.toast(n.locked, "info") : n.act?.())}
                >
                  <i className="hh-sync-dot" aria-hidden />
                  <SyncMark node={n} size={22} />
                  <span className="hh-sync-state">{n.busy ? <Spinner /> : n.checked === undefined ? null : n.checked ? h.on : h.off}</span>
                </button>
              ))}
              {sync.few.map((f) => (
                <button key={f.label} data-nav className={`hh-list-row${f.checked ? " on" : ""}`} disabled={f.disabled} onClick={f.onClick}>
                  {f.checked ? "● " : "○ "}
                  {f.label}
                </button>
              ))}
            </div>
            <p className="muted hh-sync-note">{sync.nodes.find((n) => n.id === at)?.title ?? h.syncNote}</p>
          </section>
        )}
        <section>
          <h2>
            {g.location} {game.exe && (game.exeExists ? <Badge tone="ok">{g.ok}</Badge> : <Badge tone="warn">{g.missing}</Badge>)}
          </h2>
          <p className="hh-path">{game.exe ?? g.noExe}</p>
          {game.exe && !game.exeExists && <p className="hh-warn">{g.moved}</p>}
          <div className="hh-list">
            <button data-nav data-autofocus={!sync.shown || undefined} className="hh-list-row" onClick={() => void findExe()}>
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
              {steamGap && (
                <>
                  <p className="hh-warn">{g.steamPlaytime.short(duration((steamGap.expectedMinutes - steamGap.steamMinutes) * 60))}</p>
                  <button data-nav className="hh-list-row" disabled={game.running} onClick={() => void restorePlaytime()}>
                    <Icon name="clock" size={22} /> {g.steamPlaytime.restoreButton}
                  </button>
                </>
              )}
              {achLinked && (
                <button data-nav className="hh-list-row" onClick={() => void restoreAchievements()}>
                  <Icon name="trophy" size={22} /> {g.steamAchievements.button}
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
          <h2>{g.savePlaces.title}</h2>
          {places.data?.fixedBy && <p className="muted">{g.savePlaces.fixed[places.data.fixedBy]}</p>}
          {places.data?.folders.length === 0 && <p className="muted">{g.savePlaces.none}</p>}
          <div className="hh-list">
            {places.data?.folders.map((f) =>
              places.data!.fixedBy ? (
                <p key={f.path} className="hh-path">
                  {f.path}
                </p>
              ) : (
                <button key={f.path} data-nav className="hh-list-row hh-place" disabled={game.running} aria-label={g.savePlaces.changeOf(f.path)} onClick={() => setPlacing({ from: f.path })}>
                  <Icon name="folder" size={22} />
                  <span className="hh-place-path">{f.path}</span>
                  <span className={f.exists ? "muted" : "hh-warn"}>{f.exists ? folderNote(f) : g.savePlaces.gone}</span>
                  <span className="hh-place-do">{g.savePlaces.change}</span>
                </button>
              ),
            )}
            {places.data && !places.data.fixedBy && places.data.folders.length === 0 && (
              <button data-nav className="hh-list-row" disabled={game.running} onClick={() => setPlacing({ from: null })}>
                <Icon name="folder" size={22} /> {g.savePlaces.choose}
              </button>
            )}
            {places.data?.canReset && !places.data.fixedBy && (
              <button data-nav className="hh-list-row" disabled={game.running} onClick={() => void places.reset()}>
                <Icon name="restore" size={22} /> {g.savePlaces.reset}
              </button>
            )}
          </div>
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
      {placing && (
        <Browse
          title={g.savePlaces.pickTitle}
          mode="folder"
          start={placing.from ?? game.install}
          onCancel={() => setPlacing(null)}
          onPick={(p) => {
            setPlacing(null);
            void places.change(placing.from, p);
          }}
        />
      )}
      {dialog}
    </>
  );
}
