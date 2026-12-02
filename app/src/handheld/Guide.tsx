// Big screen: the first-run guide. Handheld users start in big screen mode,
// so this is their first run: what the desktop guide does (components/
// Onboarding.tsx), with the controller. Connect a cloud; then back up a first
// game (a first device) or take the cloud's games here (a device joining a
// cloud that has games); then set this device up: Ludonimbus in Steam's
// library (to open it from Game Mode), the Decky plugin and the background
// service on Linux, the device's name. Every step can be skipped (Y), B goes
// back, and finishing it counts as done for the desktop guide too (Settings
// opens it again).
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, type CloudOnlyView, errorText, type Found, type HandheldInfo, type Overview, seenOf, type Settings, type StatusReport, type SteamCloudApp } from "../api";
import type { LocalFiles } from "../bindings";
import { groupOf, mergeFound, scanLudusaviOnce } from "../components/addScan";
import { deckyCanInstall, deckyDone } from "../components/decky";
import { matchOf, takeable } from "../components/Onboarding";
import { steamGame } from "../cloudImport";
import { Badge, Icon, Spinner, useUi } from "../components/ui";
import { bytes, outcomeText } from "../format";
import { LANGS, msg, useI18n } from "../i18n";
import { Accounts } from "./Accounts";
import { CloudSetup } from "./CloudSetup";
import { Dialog } from "./Dialog";
import { Keyboard } from "./Keyboard";
import { focusFirst, Hints, useButtons } from "./nav";

type Step = "welcome" | "cloud" | "pick" | "saves" | "games" | "take" | "accounts" | "device" | "done";

/** A cloud game added here by the guide, and how it stands. */
interface Joined {
  key: string;
  name: string;
  check?: StatusReport;
  taken?: boolean;
}

const WELCOME_ICONS = ["cloud", "steam", "transfer"];

export function Guide({ overview, onChanged, onFinish }: { overview: Overview; onChanged: () => Promise<void>; onFinish: () => void }) {
  const ui = useUi();
  const { t, lang, setPref } = useI18n();
  const o = t.onboarding;
  const g = t.handheld.guide;
  const h = t.handheld;
  const [step, setStep] = useState<Step>("welcome");
  const [settings, setSettings] = useState<Settings | null>(null);
  const [changing, setChanging] = useState(false);
  const connected = !!settings && settings.cloud.kind !== "none";
  const loadSettings = useCallback(() => api.settings().then(setSettings, (e) => ui.toast(errorText(e), "bad")), [ui]);
  useEffect(() => {
    loadSettings();
  }, [loadSettings]);

  // What the cloud has: a device joining it takes those games, a first one backs one up.
  const [cloudGames, setCloudGames] = useState<CloudOnlyView[] | null>(null);
  const cloudRead = useRef<Promise<CloudOnlyView[]> | null>(null);
  const readCloud = useCallback(() => {
    cloudRead.current ??= api.refreshCloudLibrary().then(
      (l) => l.cloudOnly,
      () => [],
    );
    return cloudRead.current.then((list) => {
      setCloudGames(list);
      return list;
    });
  }, []);
  useEffect(() => {
    if (connected) readCloud();
  }, [connected, readCloud]);
  const path = !connected ? null : cloudGames && cloudGames.length > 0 ? "second" : "first";
  const steps: Step[] =
    path === "second"
      ? ["welcome", "cloud", "games", "take", "accounts", "device", "done"]
      : path === "first"
        ? ["welcome", "cloud", "pick", "saves", "accounts", "device", "done"]
        : ["welcome", "cloud", "accounts", "device", "done"];
  const index = Math.max(0, steps.indexOf(step));
  const go = (d: number) => setStep(steps[Math.min(steps.length - 1, Math.max(0, index + d))]);

  // The games on this device: the quick scan, then Ludusavi's (slow) folded in.
  const [quick, setQuick] = useState<Found[] | null>(null);
  const [ludusavi, setLudusavi] = useState<Found[] | null>(null);
  const scanned = useRef(false);
  useEffect(() => {
    if (scanned.current || !path || !["pick", "games", "cloud"].includes(step)) return;
    scanned.current = true;
    api.scanQuick().then(setQuick, () => setQuick([]));
    scanLudusaviOnce().then(setLudusavi, () => setLudusavi([]));
    api.steamCloudApps().then(setApps, () => undefined);
  }, [path, step]);
  // With the games Steam installed that the scans didn't name.
  const [apps, setApps] = useState<SteamCloudApp[]>([]);
  const found = useMemo(() => {
    const list = mergeFound([quick ?? []], ludusavi ?? []);
    const seen = new Set(list.map((f) => f.storeAppid));
    const more = apps.filter((a) => !a.key && !seen.has(a.appid)).map((a) => steamGame(a.appid, a.name));
    return [...list, ...more];
  }, [quick, ludusavi, apps]);
  const library = useMemo(() => new Set(overview.games.map((x) => x.key)), [overview.games]);
  const scanning = quick === null || ludusavi === null;

  // A first device: the game picked, added, its saves, its first backup.
  const candidates = useMemo(
    () => found.filter((f) => groupOf(f, library) === "ready" || (f.storeAppid != null && !f.addedKey)).sort((a, b) => Number(b.saveFiles > 0) - Number(a.saveFiles > 0) || a.name.localeCompare(b.name, lang)),
    [found, library, lang],
  );
  const [added, setAdded] = useState<{ key: string; found: Found; check: StatusReport; files: LocalFiles | null } | null>(null);
  const [backedUp, setBackedUp] = useState(false);
  const [busy, setBusy] = useState(false);

  // A device joining: the cloud's games ticked (the ones found here, until the user ticks), added and taken.
  const matches = useMemo(() => new Map((cloudGames ?? []).map((c) => [c.key, matchOf(c, found)])), [cloudGames, found]);
  const [ticked, setTicked] = useState<Set<string> | null>(null);
  const chosen = useMemo(() => ticked ?? new Set((cloudGames ?? []).filter((c) => matches.get(c.key)).map((c) => c.key)), [ticked, cloudGames, matches]);
  const [joined, setJoined] = useState<Joined[]>([]);

  // This device: Ludonimbus in Steam, the Decky plugin and the background service (Linux), its name.
  const [info, setInfo] = useState<HandheldInfo | null>(null);
  const [asking, setAsking] = useState<"steam" | null>(null);
  const [naming, setNaming] = useState(false);
  const loadInfo = () => api.handheldInfo().then(setInfo, () => undefined);
  useEffect(() => {
    if (step === "device") loadInfo();
    const id = requestAnimationFrame(focusFirst);
    return () => cancelAnimationFrame(id);
  }, [step, scanning, cloudGames, changing]);

  const finish = async () => {
    await api.finishOnboarding([]).catch(() => undefined);
    onFinish();
  };

  const pickLang = async (l: (typeof LANGS)[number]["id"]) => {
    try {
      await api.setLanguage(l);
      setPref(l);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const cloudDone = async (text: string) => {
    ui.toast(text, "ok");
    setChanging(false);
    cloudRead.current = null;
    setCloudGames(null);
    await loadSettings();
    await onChanged();
    // On by itself to what the cloud calls for.
    const list = await readCloud();
    setStep(list.length > 0 ? "games" : "pick");
  };

  const afterCloud = async () => {
    if (!connected) return setStep("accounts");
    const list = await readCloud();
    setStep(list.length > 0 ? "games" : "pick");
  };

  const addPicked = async (f: Found) => {
    setBusy(true);
    try {
      const key = added?.found.id === f.id ? added.key : await api.addFound(f);
      const [check, files] = await Promise.all([api.check(key), api.localFiles(key).catch(() => null)]);
      setAdded({ key, found: f, check, files });
      setBackedUp(false);
      await onChanged();
      setStep("saves");
    } catch (e) {
      ui.toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };

  /** Another game: the one added for it goes again (nothing was backed up). */
  const unpick = async () => {
    if (added && !backedUp) {
      await api.removeGame(added.key).catch(() => undefined);
      setAdded(null);
      await onChanged();
    }
    setStep("pick");
  };

  const backUp = async () => {
    if (!added) return;
    setBusy(true);
    try {
      const out = await api.backup(added.key, msg().onboarding.saves.comment);
      if (out.kind === "offline" || out.kind === "noCloud" || out.kind === "nothingToSave") {
        ui.toast(outcomeText(out), "bad");
        return;
      }
      setBackedUp(true);
      await onChanged();
      setStep("accounts");
    } catch (e) {
      ui.toast(errorText(e), "bad");
    } finally {
      setBusy(false);
    }
  };

  const addChosen = async () => {
    setBusy(true);
    const out: Joined[] = [];
    const failed: string[] = [];
    for (const c of (cloudGames ?? []).filter((x) => chosen.has(x.key))) {
      const f = matches.get(c.key);
      try {
        // A game Steam installed is added as Steam's (its saves stay Steam Cloud's).
        const key =
          f?.storeAppid != null
            ? await api.addFound(f)
            : f?.steamAccount && f.steamAppid != null
              ? await api.addFromCloud(c.key, f.steamAccount, f.steamAppid, null)
              : await api.addFromCloud(c.key, null, null, f?.exe ?? null);
        out.push({ key, name: c.name });
      } catch (e) {
        failed.push(`${c.name}: ${errorText(e)}`);
      }
    }
    if (failed.length) ui.toast(failed.join("\n"), "bad");
    await onChanged();
    setJoined(await Promise.all(out.map(async (j) => ({ ...j, check: await api.check(j.key).catch(() => undefined) }))));
    setBusy(false);
    setStep("take");
  };

  const takeAll = async () => {
    setBusy(true);
    let failed = false;
    for (const j of joined.filter((x) => takeable(x.check) && !x.taken)) {
      try {
        // The cloud's save shown, bound to it: changed since, nothing is written.
        const res = await api.sync(j.key, "cloud", seenOf(j.check));
        const check = await api.check(j.key).catch(() => j.check);
        if (res.kind === "pulled" || res.kind === "upToDate") setJoined((all) => all.map((x) => (x.key === j.key ? { ...x, taken: true, check } : x)));
        else {
          if (res.kind !== "conflict") ui.toast(outcomeText(res, j.name), res.kind === "offline" ? "bad" : "warn");
          setJoined((all) => all.map((x) => (x.key === j.key ? { ...x, check } : x)));
          failed = true;
        }
      } catch (e) {
        ui.toast(`${j.name}: ${errorText(e)}`, "bad");
        failed = true;
      }
    }
    await onChanged();
    setBusy(false);
    if (!failed) setStep("accounts");
  };

  const addToSteam = async () => {
    setAsking(null);
    try {
      const a = await api.steamAccounts();
      if (!a.selected) return ui.toast(msg().handheld.steamNone, "bad");
      await api.steamAddLudonimbus(a.selected, true);
      ui.toast(msg().handheld.steamAdded, "ok");
      await loadInfo();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };
  const deckyInstall = async () => {
    try {
      // Decky Loader or DroidDeck's Decky takes it straight in; else a terminal asks for the password.
      deckyDone(await api.deckyInstall(), ui);
      await loadInfo();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };
  const deckySave = async () => {
    try {
      const p = await api.deckySaveZip();
      ui.toast(info?.decky?.droiddeck ? msg().handheld.deckySavedDroid(p) : msg().handheld.deckySaved(p));
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };
  const serviceOn = async () => {
    try {
      const lingering = await api.serviceInstall();
      ui.toast(lingering ? msg().handheld.serviceStarted : msg().handheld.serviceLinger);
      await loadInfo();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };
  const rename = async (name: string) => {
    setNaming(false);
    if (!name.trim() || name.trim() === overview.deviceName) return;
    try {
      await api.renameDevice(overview.deviceId, name.trim());
      ui.toast(msg().handheld.renamed, "ok");
      await onChanged();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  // The cloud step's list is CloudSetup's own (with its own B and Y); the other steps answer here.
  const inCloudList = step === "cloud" && (!connected || changing);
  const skippable = ["cloud", "pick", "saves", "games", "take", "accounts", "device"].includes(step);
  /** Y: on without this step (the games' steps all at once). */
  const skip = () => {
    if (step === "cloud") return connected ? void afterCloud() : setStep("accounts");
    if (step === "device") return setStep("done");
    if (step === "accounts") return setStep("device");
    setStep("accounts");
  };
  useButtons({
    b: () => (step === "welcome" ? void finish() : go(-1)),
    y: skippable ? skip : undefined,
  });

  const toTake = joined.filter((j) => takeable(j.check) && !j.taken);
  const conflicts = joined.filter((j) => j.check?.status === "conflict");
  const takenCount = joined.filter((j) => j.taken).length;
  const d = info?.decky;
  const sv = info?.service;
  const deckyCurrent = d?.installed != null && d.installed === d.bundled;
  // The device step starts on the first thing left to set up, else on Next.
  const steamTodo = overview.steamFound && !!info && (!info.inSteam || info.inSteam.stale);
  const deckyTodo = !!d && deckyCanInstall(d) && !deckyCurrent;
  const firstTodo = steamTodo ? "steam" : deckyTodo ? "decky" : sv?.systemd && !sv.running ? "service" : "next";

  return (
    <div className="hh-guide">
      <div className="hh-guide-steps" aria-label={o.progress(index + 1, steps.length)}>
        {steps.map((s, i) => (
          <span key={s} className={`dot${i === index ? " on" : i < index ? " done" : ""}`} />
        ))}
      </div>

      {step === "welcome" && (
        <main className="hh-main hh-guide-welcome">
          <img src="/app-icon.svg" alt="" className="hh-guide-logo" />
          <h1>{o.welcome.title}</h1>
          <p className="hh-lead">{o.welcome.lead}</p>
          <div className="hh-points">
            {o.welcome.points.map((p, i) => (
              <div key={p.title} className="hh-point">
                <Icon name={WELCOME_ICONS[i]} size={28} />
                <b>{p.title}</b>
                <span className="muted">{p.text}</span>
              </div>
            ))}
          </div>
          <div className="hh-row">
            {LANGS.map((l) => (
              <button key={l.id} data-nav className={`hh-chip${lang === l.id ? " on" : ""}`} onClick={() => void pickLang(l.id)}>
                {l.label}
              </button>
            ))}
          </div>
          <div className="hh-row">
            <button data-nav data-autofocus className="primary" onClick={() => setStep("cloud")}>
              {o.start}
            </button>
          </div>
        </main>
      )}

      {step === "cloud" &&
        settings &&
        (inCloudList ? (
          <CloudSetup
            settings={settings}
            onDone={cloudDone}
            onBack={() => (connected ? setChanging(false) : go(-1))}
            onSkip={connected ? undefined : () => setStep("accounts")}
            note={o.cloud.folderMultiDevice}
          />
        ) : (
          <main className="hh-main hh-form">
            <h2>{o.cloud.title}</h2>
            <p className="hh-ok">
              <Icon name="check" size={20} /> {o.cloud.connected(settings.cloud.kind === "none" ? "" : t.cloudNames[settings.cloud.kind])}
            </p>
            <p className="muted">{cloudGames === null ? o.cloud.reading : cloudGames.length > 0 ? o.cloud.hasGames(cloudGames.length) : g.cloudEmpty}</p>
            <div className="hh-row">
              <button data-nav data-autofocus className="primary" onClick={() => void afterCloud()} disabled={cloudGames === null}>
                {o.next}
              </button>
              <button data-nav onClick={() => setChanging(true)}>
                {o.cloud.other}
              </button>
            </div>
          </main>
        ))}

      {step === "pick" && (
        <main className="hh-main">
          <h2>{o.pick.title}</h2>
          <p className="muted">{g.pickLead}</p>
          {candidates.length === 0 && scanning && (
            <p className="muted">
              <Spinner /> {o.pick.scanning}
            </p>
          )}
          {candidates.length === 0 && !scanning && (
            <>
              <p>{o.pick.noneTitle}</p>
              <p className="muted">{g.pickNone}</p>
            </>
          )}
          <div className="hh-list">
            {candidates.map((f) => (
              <button key={f.id} data-nav className="hh-list-row" disabled={busy} onClick={() => void addPicked(f)}>
                <b>{f.name}</b>
                <span className="muted">{f.saveFiles > 0 ? `${f.saveFiles} · ${bytes(f.saveBytes)}` : o.pick.knownSaves}</span>
              </button>
            ))}
          </div>
          {candidates.length > 0 && scanning && <p className="muted small">{o.pick.stillScanning}…</p>}
        </main>
      )}

      {step === "saves" && added && (
        <main className="hh-main hh-form">
          <h2>{o.saves.title}</h2>
          <p>
            <b>{added.found.name}</b>
          </p>
          {added.files && added.files.files.length > 0 ? (
            <>
              {Object.values(added.files.roots)[0] && <p className="hh-path mono">{Object.values(added.files.roots)[0]}</p>}
              <div className="hh-list hh-files">
                {[...added.files.files]
                  .sort((a, b) => b.mtime - a.mtime)
                  .slice(0, 6)
                  .map((f) => (
                    <div key={f.logical} className="hh-file-row mono">
                      {/* The path under its folder: the first part names the folder. */}
                      <span>{f.logical.split("/").slice(1).join("/") || f.logical}</span>
                      <span className="muted">{bytes(f.size)}</span>
                    </div>
                  ))}
              </div>
              {added.files.files.length > 6 && <p className="muted small">{o.saves.more(added.files.files.length - 6)}</p>}
              <p className="muted small">{o.saves.readOnly}</p>
            </>
          ) : (
            <p className="hh-warn">{o.saves.none}</p>
          )}
          <div className="hh-row">
            <button data-nav data-autofocus className="primary" disabled={busy || !added.files || added.files.files.length === 0} onClick={() => void backUp()}>
              <Icon name="upload" size={20} /> {o.saves.backup}
            </button>
            <button data-nav onClick={() => void unpick()}>
              {o.saves.other}
            </button>
          </div>
        </main>
      )}

      {step === "games" && (
        <main className="hh-main">
          <h2>{o.games.title}</h2>
          <p className="muted">{o.games.lead}</p>
          {scanning && (
            <p className="muted small">
              <Spinner /> {o.games.scanning}
            </p>
          )}
          <div className="hh-list">
            {(cloudGames ?? []).map((c) => {
              const on = chosen.has(c.key);
              const here = !!matches.get(c.key);
              return (
                <button
                  key={c.key}
                  data-nav
                  className={`hh-list-row${on ? " on" : ""}`}
                  aria-pressed={on}
                  onClick={() =>
                    setTicked(() => {
                      const n = new Set(chosen);
                      if (n.has(c.key)) n.delete(c.key);
                      else n.add(c.key);
                      return n;
                    })
                  }
                >
                  {on ? "☑ " : "☐ "}
                  <b>{c.name}</b>
                  <span className="muted">{here ? o.games.here : o.games.notHere}</span>
                </button>
              );
            })}
          </div>
          <div className="hh-row">
            <button data-nav className="primary" disabled={busy || chosen.size === 0} onClick={() => void addChosen()}>
              {o.games.add(chosen.size)}
            </button>
          </div>
        </main>
      )}

      {step === "take" && (
        <main className="hh-main">
          <h2>{o.take.title}</h2>
          <p className="muted">{toTake.length > 0 ? o.take.lead : o.take.nothing}</p>
          <div className="hh-list">
            {joined.map((j) => (
              <div key={j.key} className="hh-take-row">
                <div className="hh-file-row">
                  <b>{j.name}</b>
                  {j.taken ? (
                    <Badge tone="ok">{o.take.taken}</Badge>
                  ) : j.check?.status === "conflict" ? (
                    <Badge tone="warn">{o.take.conflictHint}</Badge>
                  ) : j.check?.status === "error" ? (
                    <Badge tone="bad">{t.format.status.error}</Badge>
                  ) : takeable(j.check) ? (
                    <Badge tone="info">{g.toTake}</Badge>
                  ) : (
                    <Badge tone="muted">{g.upToDate}</Badge>
                  )}
                </div>
                {/* Why it can't be taken: said, not just flagged. */}
                {!j.taken && j.check?.message && <p className="muted small">{j.check.message}</p>}
              </div>
            ))}
          </div>
          <div className="hh-row">
            {toTake.length > 0 ? (
              <button data-nav data-autofocus className="primary" disabled={busy} onClick={() => void takeAll()}>
                <Icon name="download" size={20} /> {o.take.takeAll(toTake.length)}
              </button>
            ) : (
              <button data-nav data-autofocus className="primary" onClick={() => setStep("accounts")}>
                {o.next}
              </button>
            )}
          </div>
        </main>
      )}

      {step === "accounts" && (
        <main className="hh-main hh-form">
          <h2>{o.accounts.title}</h2>
          <p className="muted">{o.accounts.lead}</p>
          <Accounts onChanged={() => void onChanged()} />
          <div className="hh-row">
            <button data-nav data-autofocus className="primary" onClick={() => setStep("device")}>
              {o.next}
            </button>
          </div>
        </main>
      )}

      {step === "device" && (
        <main className="hh-main hh-form">
          <h2>{g.deviceTitle}</h2>
          <p className="muted">{info?.device ? g.deviceLeadNamed(info.device) : g.deviceLead}</p>
          <div className="hh-setup">
            <div className="hh-setup-row">
              <span>
                <b>{h.deviceName}</b>
                <span className="muted">{overview.deviceName}</span>
              </span>
              <button data-nav onClick={() => setNaming(true)}>
                {h.rename}
              </button>
            </div>
            {info && overview.steamFound && (
              <div className="hh-setup-row">
                <span>
                  <b>{h.steamTitle}</b>
                  <span className="muted">{info.inSteam?.stale ? h.steamStaleHint : g.steamWhy}</span>
                </span>
                {info.inSteam && !info.inSteam.stale ? (
                  <Badge tone="ok">{h.steamIn}</Badge>
                ) : (
                  <button data-nav data-autofocus={firstTodo === "steam" || undefined} onClick={() => setAsking("steam")}>
                    <Icon name="steam" size={20} /> {info.inSteam ? h.steamUpdate : h.steamAdd}
                  </button>
                )}
              </div>
            )}
            {d && (
              <div className="hh-setup-row">
                <span>
                  <b>{h.deckyTitle}</b>
                  <span className="muted">{d.droiddeck && !d.loader ? h.deckyDroidLoader : g.deckyWhy}</span>
                </span>
                <span className="hh-row tight">
                  {d.installed != null ? (
                    <Badge tone={deckyCurrent ? "ok" : "warn"}>{deckyCurrent ? h.deckyIn : h.deckyOld}</Badge>
                  ) : (
                    <Badge tone="muted">{d.loader ? h.deckyNot : h.deckyNoLoader}</Badge>
                  )}
                  {deckyTodo && (
                    <button data-nav data-autofocus={firstTodo === "decky" || undefined} onClick={() => void deckyInstall()}>
                      <Icon name="download" size={20} /> {d.installed == null ? h.deckyInstall : h.deckyUpdate}
                    </button>
                  )}
                  <button data-nav onClick={() => void deckySave()}>
                    {h.deckySave}
                  </button>
                </span>
              </div>
            )}
            {sv?.systemd && (
              <div className="hh-setup-row">
                <span>
                  <b>{h.serviceTitle}</b>
                  <span className="muted">{h.serviceHint}</span>
                </span>
                {sv.running ? (
                  <Badge tone="ok">{h.serviceRunning}</Badge>
                ) : (
                  <button data-nav data-autofocus={firstTodo === "service" || undefined} onClick={() => void serviceOn()}>
                    {sv.installed ? h.serviceStart : h.serviceOn}
                  </button>
                )}
              </div>
            )}
          </div>
          <div className="hh-row">
            <button data-nav data-autofocus={firstTodo === "next" || undefined} className="primary" onClick={() => setStep("done")}>
              {o.next}
            </button>
          </div>
        </main>
      )}

      {step === "done" && (
        <main className="hh-main hh-guide-welcome">
          <Icon name={connected ? "check" : "cloud"} size={48} />
          <h1>{!connected ? o.done.noCloudTitle : path === "second" ? o.done.joinedTitle : backedUp ? o.done.firstTitle : o.done.readyTitle}</h1>
          <p className="hh-lead">
            {!connected ? g.doneNoCloud : path === "second" ? o.done.joined(takenCount) : backedUp ? g.doneFirst : g.doneReady}
          </p>
          {conflicts.length > 0 && <p className="hh-warn">{o.done.conflicts(conflicts.length)}</p>}
          <div className="hh-row">
            <button data-nav data-autofocus className="primary" onClick={() => void finish()}>
              {o.done.enter}
            </button>
            {!connected && (
              <button data-nav onClick={() => setStep("cloud")}>
                {o.done.connect}
              </button>
            )}
          </div>
        </main>
      )}

      {!inCloudList && (
        <Hints
          items={[
            ["a", h.select],
            ...(skippable ? ([["y", o.skipStep]] as Array<["y", string]>) : []),
            ["b", step === "welcome" ? o.skipAll : o.back],
          ]}
        />
      )}
      {asking === "steam" && (
        <Dialog
          title={h.steamAdd}
          onClose={() => setAsking(null)}
          buttons={[
            { b: "a", label: h.steamAdd, onPress: () => void addToSteam() },
            { b: "b", label: h.cancel, onPress: () => setAsking(null) },
          ]}
        >
          <p>{h.steamAddConfirm}</p>
        </Dialog>
      )}
      {naming && <Keyboard title={h.deviceName} value={overview.deviceName} onChange={() => undefined} onDone={(v) => void rename(v)} onCancel={() => setNaming(false)} />}
    </div>
  );
}
