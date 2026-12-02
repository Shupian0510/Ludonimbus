// Settings → Handheld (docs/archive/plan-phase5.md §2): full-screen questions when a
// game starts, Ludonimbus in the Steam library (where there is no tray),
// and the handheld view itself.
import { useEffect, useState } from "react";
import { api, errorText, HandheldInfo, HandheldMode } from "../api";
import { msg, useT } from "../i18n";
import { deckyCanInstall, deckyDone } from "./decky";
import { withSteamClosed } from "./steamAction";
import { Badge, Button, Hint, Icon, useUi } from "./ui";

export function HandheldPanel({ onHandheld }: { onHandheld?: () => void }) {
  const t = useT();
  const h = t.handheld;
  const ui = useUi();
  const [info, setInfo] = useState<HandheldInfo | null>(null);
  const [saved, setSaved] = useState<string | null>(null);
  const load = () => api.handheldInfo().then(setInfo, () => undefined);
  useEffect(() => {
    load();
    // Back from the terminal that installs the Decky plugin.
    const again = () => load();
    window.addEventListener("focus", again);
    return () => window.removeEventListener("focus", again);
  }, []);

  const setMode = async (m: HandheldMode) => {
    try {
      await api.setHandheldMode(m);
      await load();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const addToSteam = async () => {
    try {
      const a = await api.steamAccounts();
      if (!a.selected) {
        ui.toast(msg().handheld.steamNone, "bad");
        return;
      }
      const done = await withSteamClosed(ui, (close) => api.steamAddLudonimbus(a.selected!, close));
      if (done !== null) {
        ui.toast(msg().handheld.steamAdded);
        await load();
      }
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const deckyInstall = async () => {
    try {
      // Decky Loader or DroidDeck's Decky takes it straight in; else a terminal asks for the password.
      deckyDone(await api.deckyInstall(), ui);
      await load();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const deckySave = async () => {
    try {
      setSaved(await api.deckySaveZip());
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const serviceOn = async () => {
    try {
      const lingering = await api.serviceInstall();
      ui.toast(lingering ? msg().handheld.serviceStarted : msg().handheld.serviceLinger);
      await load();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const d = info?.decky;
  const sv = info?.service;
  const deckyCurrent = d?.installed != null && d.installed === d.bundled;

  return (
    <section className="panel form" id="settings-handheld">
      <div className="panel-head">
        <Icon name="devices" />
        <h3>{h.panelTitle}</h3>
        <Hint text={info?.device ? h.detected(info.device) : h.panelText} />
        {info?.device && <Badge tone="info">{info.device}</Badge>}
      </div>
      <label>
        <span>{h.promptsTitle}</span>
        <select className="input select" value={info?.mode ?? "auto"} onChange={(e) => setMode(e.target.value as HandheldMode)}>
          {(["auto", "on", "off"] as HandheldMode[]).map((m) => (
            <option key={m} value={m}>
              {h.modes[m]}
            </option>
          ))}
        </select>
      </label>
      <label>
        <span>
          {h.steamTitle} <Hint text={h.xboxHow} />
        </span>
        <div className="row">
          {info?.inSteam?.stale ? (
            <>
              <Badge tone="warn">{h.steamStale}</Badge>
              <Hint text={h.steamStaleHint} />
            </>
          ) : info?.inSteam ? (
            <Badge tone="ok">{h.steamIn}</Badge>
          ) : (
            <Badge tone="muted">{h.steamNot}</Badge>
          )}
          <Button small icon="steam" onClick={addToSteam}>
            {info?.inSteam ? h.steamUpdate : h.steamAdd}
          </Button>
        </div>
      </label>
      {d && (
        <label>
          <span>
            {h.deckyTitle} <Hint text={d.droiddeck ? h.deckyHintDroid : h.deckyHint} />
          </span>
          <div className="row">
            {d.installed != null ? (
              <Badge tone={deckyCurrent ? "ok" : "warn"}>{deckyCurrent ? h.deckyIn : h.deckyOld}</Badge>
            ) : (
              <Badge tone="muted">{d.loader ? h.deckyNot : h.deckyNoLoader}</Badge>
            )}
            {deckyCanInstall(d) && !deckyCurrent && (
              <Button small icon="download" onClick={deckyInstall}>
                {d.installed == null ? h.deckyInstall : h.deckyUpdate}
              </Button>
            )}
            <Button small onClick={deckySave}>
              {h.deckySave}
            </Button>
          </div>
        </label>
      )}
      {d?.droiddeck && !d.loader && <p className="muted small">{h.deckyDroidLoader}</p>}
      {saved && <p className="muted small">{d?.droiddeck ? h.deckySavedDroid(saved) : h.deckySaved(saved)}</p>}
      {sv?.systemd && (
        <label>
          <span>
            {h.serviceTitle} <Hint text={h.serviceHint} />
          </span>
          <div className="row">
            {sv.running ? (
              <Badge tone="ok">{h.serviceRunning}</Badge>
            ) : (
              <Badge tone={sv.installed ? "warn" : "muted"}>{sv.installed ? h.serviceStopped : h.serviceOff}</Badge>
            )}
            {!sv.running && (
              <Button small onClick={serviceOn}>
                {sv.installed ? h.serviceStart : h.serviceOn}
              </Button>
            )}
          </div>
        </label>
      )}
      {onHandheld && (
        <div className="row">
          <Button small kind="primary" icon="play" onClick={onHandheld}>
            {h.enter}
          </Button>
        </div>
      )}
    </section>
  );
}
