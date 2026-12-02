import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, CloudOnlyView, errorText, Found, HandheldInfo, Overview, seenOf, Settings, SnapshotSummary, StatusReport } from "../api";
import type { LocalFiles } from "../bindings";
import { bytes, outcomeText, statusInfo } from "../format";
import { LANGS, msg, useI18n } from "../i18n";
import { DISCORD_URL, GITHUB_URL } from "../links";
import { syncRuleOf, syncRuleText } from "../syncRule";
import { EpicAccount, XboxAccount } from "./AccountsPanel";
import { groupOf, mergeFound, scanLudusaviOnce } from "./addScan";
import { CloudOptions } from "./CloudForms";
import { deckyCanInstall, deckyDone } from "./decky";
import { GameIcon } from "./SyncPolicy";
import { DeviceChip, Pill, SaveCard, Stat, When } from "./kit";
import { withSteamClosed } from "./steamAction";
import { Badge, Button, Hint, Icon, Spinner, useLayer, useUi } from "./ui";

/** The welcome step's three points: your cloud, Steam, other versions. */
const WELCOME_ICONS = ["cloud", "steam", "transfer"];

const ALL_STEPS = ["welcome", "cloud", "pick", "saves", "games", "take", "accounts", "device", "done"] as const;
type Step = (typeof ALL_STEPS)[number];

/** A game added by the guide on a device joining the cloud, and how it stands. */
interface Joined {
  key: string;
  name: string;
  check?: StatusReport;
  taken?: boolean;
}

/** What the guide sets out to do once a cloud is connected. */
type Path = "first" | "second";

/** Names compared the way the scan matches them (`Found.matchKey`). */
const norm = (s: string) => s.toLowerCase().replace(/[^\p{L}\p{N}]/gu, "");
const same = (a: string | null | undefined, b: string | null | undefined) => !!a && !!b && norm(a) === norm(b);

/** A game the scan found here that is a game the cloud has: the same Ludusavi title, rule and saves, or name. */
export function matchOf(c: CloudOnlyView, found: Found[]): Found | undefined {
  const fits = found.filter(
    (f) =>
      !f.registryOnly &&
      (same(c.ludusaviTitle, f.ludusaviTitle) ||
        (!!c.adapter && c.adapter === f.adapter && (c.source.kind !== "emulator" || c.saves.join("|") === f.saves.join("|"))) ||
        same(c.name, f.name)),
  );
  // One that can be started here first.
  return fits.find((f) => f.exe) ?? fits[0];
}

/** Saves the cloud's newer saves can simply replace (as 「全部取回」 does): none here, or an older version of the line. */
export const takeable = (c?: StatusReport) => !!c && (c.status === "canRestore" || c.status === "cloudNewer" || c.status === "savesMissing") && !c.tooNew;

/**
 * First-run guide (docs/archive/plan-v2.md §10, the 2026-11-28 review): it ends with
 * saves in the cloud. A first device connects a cloud, picks a game from the
 * scan, sees its saves were found and backs them up; a device joining a cloud
 * that has games picks those it plays here and takes their progress. Then
 * this device: Ludonimbus in the Steam library (to open it from Big Picture
 * and Game Mode; adding it is the step's main button), and on Linux the Decky
 * plugin and the background service, as the big screen's guide does. Artwork
 * and the Steam plugin come where they matter (the game page, Settings).
 * Every step can be skipped; closing it anywhere counts as done (it can be
 * reopened from Settings → About).
 */
export function Onboarding({
  overview,
  onFinish,
  onChanged,
  initialStep,
}: {
  overview: Overview;
  /** Browser preview (docs screenshots): start at this step. */
  initialStep?: string;
  /** `next`: what to open after the guide closes. */
  onFinish: (usage: string[], next: "library" | "scan" | "settings") => void;
  onChanged: () => Promise<void>;
}) {
  const ui = useUi();
  const { t, lang, setPref } = useI18n();
  const o = t.onboarding;
  // Preview scenes past a step start before it, and the preview goes through it (below).
  const before: Record<string, Step> = { saves: "pick", first: "pick", take: "games", joined: "games" };
  const start = before[initialStep ?? ""] ?? ALL_STEPS.find((s) => s === initialStep) ?? "welcome";
  const [step, setStep] = useState<Step>(start);
  const [settings, setSettings] = useState<Settings | null>(null);
  const [otherCloud, setOtherCloud] = useState(false);
  const connected = !!settings && settings.cloud.kind !== "none";
  // This device: Ludonimbus in Steam, the Decky plugin and the background service (Linux).
  const [device, setDevice] = useState<HandheldInfo | null>(null);
  const loadDevice = useCallback(() => api.handheldInfo().then(setDevice, () => undefined), []);
  useEffect(() => {
    loadDevice();
  }, [loadDevice]);
  // Something to set up: Ludonimbus not in Steam yet (or its shortcut opens an old download), or Linux's Decky plugin and service.
  const deviceStep = !!device && ((overview.steamFound && (!device.inSteam || device.inSteam.stale)) || !!device.decky || device.service.systemd);

  const loadSettings = useCallback(() => api.settings().then(setSettings, (e) => ui.toast(errorText(e), "bad")), [ui]);
  useEffect(() => {
    loadSettings();
  }, [loadSettings]);

  // What the cloud already has: a device joining it takes those games, a first one backs one up.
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
  const path: Path | null = !connected ? null : cloudGames && cloudGames.length > 0 ? "second" : "first";
  // The game platforms' accounts (play time, achievements) come last, before done, whatever the path.
  const STEPS: Step[] = (
    (path === "second"
      ? ["welcome", "cloud", "games", "take", "accounts", "device", "done"]
      : path === "first"
        ? ["welcome", "cloud", "pick", "saves", "accounts", "device", "done"]
        : ["welcome", "cloud", "accounts", "device", "done"]) as Step[]
  ).filter((x) => x !== "device" || deviceStep);
  const index = Math.max(0, STEPS.indexOf(step));

  // The games on this PC: the quick scan, then Ludusavi's (slow) folded in.
  const [quick, setQuick] = useState<Found[] | null>(null);
  const [ludusavi, setLudusavi] = useState<Found[] | null>(null);
  const scanned = useRef(false);
  useEffect(() => {
    if (scanned.current || !path || !["pick", "games", "cloud"].includes(step)) return;
    scanned.current = true;
    api.scanQuick().then(setQuick, () => setQuick([]));
    scanLudusaviOnce().then(setLudusavi, () => setLudusavi([]));
  }, [path, step]);
  const found = useMemo(() => mergeFound([quick ?? []], ludusavi ?? []), [quick, ludusavi]);
  const library = useMemo(() => new Set(overview.games.map((g) => g.key)), [overview.games]);

  // First device: the game picked, added, how its saves stand, its first backup.
  const candidates = useMemo(
    () =>
      found
        .filter((f) => groupOf(f, library) === "ready")
        .sort((a, b) => Number(b.saveFiles > 0) - Number(a.saveFiles > 0) || a.name.localeCompare(b.name, lang)),
    [found, library, lang],
  );
  const [picked, setPicked] = useState<string | null>(null);
  const [added, setAdded] = useState<{ key: string; found: Found; check: StatusReport; files: LocalFiles | null } | null>(null);
  const [backup, setBackup] = useState<SnapshotSummary | null>(null);
  // The Steam games' saves backed up too (beside Steam Cloud): only when ticked, Steam's games are added one by one or all at once in "Add game" otherwise.
  const [steamBackup, setSteamBackup] = useState(false);

  // Second device: the cloud's games ticked (the ones found here, until the user ticks), then added and taken.
  const matches = useMemo(() => new Map((cloudGames ?? []).map((c) => [c.key, matchOf(c, found)])), [cloudGames, found]);
  const [ticked, setTicked] = useState<Set<string> | null>(null);
  const chosen = useMemo(() => ticked ?? new Set((cloudGames ?? []).filter((c) => matches.get(c.key)).map((c) => c.key)), [ticked, cloudGames, matches]);
  const [joined, setJoined] = useState<Joined[]>([]);

  // Browser preview (docs screenshots): each step with what led to it.
  const preview = useRef(initialStep);
  useEffect(() => {
    const at = preview.current;
    if (!at || !connected || quick === null || ludusavi === null) return;
    if (at === "saves" || at === "first") {
      const f = candidates.find((c) => c.source === "ludusavi" && c.saveFiles > 0) ?? candidates[0];
      if (!f) return;
      preview.current = undefined;
      setPicked(f.id);
      addPicked(f).then((key) => {
        if (key && at === "first") return backUp(key);
      });
    } else if ((at === "take" || at === "joined") && cloudGames) {
      preview.current = undefined;
      addChosen().then((list) => {
        if (at === "joined") return takeAll(list);
      });
    }
  });

  const finish = (next: "library" | "scan" | "settings") => onFinish([], next);

  const pickLang = async (l: (typeof LANGS)[number]["id"]) => {
    try {
      await api.setLanguage(l);
      setPref(l);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const cloudDone = async (text: string) => {
    ui.toast(text);
    setOtherCloud(false);
    cloudRead.current = null;
    setCloudGames(null);
    await loadSettings();
    await onChanged();
  };

  /** Back up the saves of the games Steam installed, beside Steam Cloud (what the old Steam step offered). */
  const backUpSteamGames = async () => {
    try {
      const done = await api.steamCloudBackupAll();
      await api.saveSettings({ steamAutoBackup: true });
      const n = done.filter((d) => !d.error).length;
      if (n > 0) ui.toast(msg().steamUse.allAdded(n));
      await onChanged();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  /** Add the picked game and look at its saves; its key. */
  const addPicked = async (f: Found): Promise<string | null> => {
    try {
      const key = added?.found.id === f.id ? added.key : await api.addFound(f);
      const [check, files] = await Promise.all([api.check(key), api.localFiles(key).catch(() => null)]);
      setAdded({ key, found: f, check, files });
      setBackup(null);
      await onChanged();
      setStep("saves");
      return key;
    } catch (e) {
      ui.toast(errorText(e), "bad");
      return null;
    }
  };

  /** Pick another game: the one added for it goes again (nothing was backed up). */
  const unpick = async () => {
    if (added && !backup) {
      await api.removeGame(added.key).catch(() => undefined);
      setAdded(null);
      await onChanged();
    }
    setStep("pick");
  };

  /** The first backup: kept for good, read from the saves and nothing written into them. */
  const backUp = async (key = added?.key) => {
    if (!key) return;
    try {
      const out = await api.backup(key, msg().onboarding.saves.comment);
      if (out.kind === "offline" || out.kind === "noCloud" || out.kind === "nothingToSave") {
        ui.toast(outcomeText(out), "bad");
        return;
      }
      const list = await api.snapshots(key);
      setBackup(list.snapshots.find((s) => s.trigger === "manual") ?? list.snapshots[0] ?? null);
      await onChanged();
      setStep("accounts");
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };
  /** Add the ticked games of the cloud here: with the program found here, else as saves. */
  const addChosen = async (): Promise<Joined[]> => {
    const list = (cloudGames ?? []).filter((c) => chosen.has(c.key));
    const out: Joined[] = [];
    const failed: string[] = [];
    for (const c of list) {
      const f = matches.get(c.key);
      try {
        // A game Steam installed is added as Steam's (its saves stay Steam Cloud's), by the same name.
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
    if (steamBackup && overview.steamFound) void backUpSteamGames();
    await onChanged();
    const checked = await Promise.all(out.map(async (j) => ({ ...j, check: await api.check(j.key).catch(() => undefined) })));
    setJoined(checked);
    setStep("take");
    return checked;
  };

  /** Take the cloud's progress of every game whose saves here it can simply replace. */
  const takeAll = async (list = joined) => {
    let failed = false;
    for (const j of list.filter((x) => takeable(x.check) && !x.taken)) {
      try {
        // The cloud's save this step showed, bound to it: if another device
        // uploaded or the saves here changed since, nothing is written
        // ("changed") and the row shows what's there now.
        const res = await api.sync(j.key, "cloud", seenOf(j.check));
        if (res.kind === "pulled" || res.kind === "upToDate") {
          const check = await api.check(j.key).catch(() => j.check);
          setJoined((all) => all.map((x) => (x.key === j.key ? { ...x, taken: true, check } : x)));
        } else if (res.kind === "conflict") {
          setJoined((all) => all.map((x) => (x.key === j.key ? { ...x, check: x.check && { ...x.check, status: "conflict" } } : x)));
        } else {
          // Changed, held back by a rule, offline…: not taken; say why and show the game as it is now.
          ui.toast(outcomeText(res, j.name), res.kind === "offline" ? "bad" : "warn");
          const check = await api.check(j.key).catch(() => j.check);
          setJoined((all) => all.map((x) => (x.key === j.key ? { ...x, check } : x)));
          failed = true;
        }
      } catch (e) {
        ui.toast(`${j.name}: ${errorText(e)}`, "bad");
        failed = true;
      }
    }
    await onChanged();
    // What was taken and what is left is the last step's summary.
    if (!failed) setStep("accounts");
  };

  const go = (d: number) => setStep(STEPS[Math.min(STEPS.length - 1, Math.max(0, index + d))]);

  /** "Next" on the cloud step: where it goes depends on what the cloud has. */
  const afterCloud = async () => {
    if (!connected) return setStep("accounts");
    const list = await readCloud();
    setStep(list.length > 0 ? "games" : "pick");
  };

  /** "Next" on the pick step: the Steam games too when ticked, then the picked game. */
  const afterPick = async () => {
    const f = candidates.find((c) => c.id === picked);
    if (!f) return;
    if (steamBackup && overview.steamFound) void backUpSteamGames();
    await addPicked(f);
  };

  // The device step: Ludonimbus in Steam (its main button), the Decky plugin and the background service.
  const steamTodo = overview.steamFound && !!device && (!device.inSteam || device.inSteam.stale);
  const addToSteam = async () => {
    try {
      const a = await api.steamAccounts();
      if (!a.selected) return ui.toast(msg().handheld.steamNone, "bad");
      // Through the Steam plugin while Steam runs when it can, else Steam closes and reopens (asked first).
      const done = await withSteamClosed(ui, (close) => api.steamAddLudonimbus(a.selected!, close));
      if (done === null) return;
      ui.toast(msg().handheld.steamAdded, "ok");
      setStep("done");
      await loadDevice();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };
  const deckyInstall = async () => {
    try {
      deckyDone(await api.deckyInstall(), ui);
      await loadDevice();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };
  const serviceOn = async () => {
    try {
      const lingering = await api.serviceInstall();
      ui.toast(lingering ? msg().handheld.serviceStarted : msg().handheld.serviceLinger);
      await loadDevice();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  // Esc closes the guide like the close button, when nothing is open over it
  // (a question asked from a step gets Esc first).
  useLayer(true, () => void finish("library"));
  useEffect(() => {
    const prev = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    return () => {
      if (prev && prev.isConnected) {
        window.requestAnimationFrame(() => {
          if (prev.isConnected) prev.focus({ preventScroll: true });
        });
      }
    };
  }, []);

  const scanning = quick === null || ludusavi === null;
  const toTake = joined.filter((j) => takeable(j.check) && !j.taken);
  const conflicts = joined.filter((j) => j.check?.status === "conflict");
  const takenCount = joined.filter((j) => j.taken).length;
  const backedUpGame = added ? overview.games.find((g) => g.key === added.key) : undefined;

  const steamLine = overview.steamFound && (
    <label className="check-line ob-steam-backup">
      <input type="checkbox" checked={steamBackup} onChange={(e) => setSteamBackup(e.target.checked)} />
      {t.steamUse.onboarding}
      <Hint text={t.steamUse.onboardingHint} />
    </label>
  );

  return (
    <div className="modal-backdrop">
      <div className="modal onboarding">
        <div className="onboarding-head">
          <div className="steps" aria-label={o.progress(index + 1, STEPS.length)}>
            {STEPS.map((s, i) => (
              <span key={s} className={`dot${i === index ? " on" : i < index ? " done" : ""}`} />
            ))}
          </div>
          {step !== "done" && (
            <button className="link small" onClick={() => finish("library")}>
              {o.skipAll}
            </button>
          )}
          <button className="icon-btn" onClick={() => finish("library")} aria-label={t.common.close}>
            <Icon name="x" />
          </button>
        </div>

        <div className="onboarding-body">
          {step === "welcome" && (
            <div className="ob-welcome">
              <img src="/app-icon.svg" alt="" className="ob-logo" />
              <h2>{o.welcome.title}</h2>
              <p className="ob-lead">
                {o.welcome.lead} <Hint text={o.welcome.hint} />
              </p>
              <ul className="ob-points">
                {o.welcome.points.map((p, i) => (
                  <li key={p.title}>
                    <Icon name={WELCOME_ICONS[i] ?? "check"} size={18} />
                    <div>
                      <b>{p.title}</b>
                      <span className="muted small">{p.text}</span>
                    </div>
                  </li>
                ))}
              </ul>
              <div className="ob-lang">
                <span className="muted small">Language / 语言</span>
                {LANGS.map((l) => (
                  <button key={l.id} className={`chip${lang === l.id ? " on" : ""}`} onClick={() => pickLang(l.id)}>
                    {l.label}
                  </button>
                ))}
              </div>
            </div>
          )}

          {step === "cloud" && (
            <div>
              <h2>
                {o.cloud.title} <Hint text={o.cloud.privacy} />
              </h2>
              <p className="muted">{o.cloud.lead}</p>
              {!settings ? (
                <Spinner />
              ) : connected && !otherCloud ? (
                <div className="banner banner-ok">
                  <Icon name="check" />
                  <span>
                    {o.cloud.connected(t.cloudNames[settings.cloud.kind])}
                    {cloudGames && cloudGames.length > 0 && <span className="ob-has muted">{o.cloud.hasGames(cloudGames.length)}</span>}
                  </span>
                  <button className="link small" onClick={() => setOtherCloud(true)}>
                    {o.cloud.other}
                  </button>
                </div>
              ) : (
                <CloudOptions settings={settings} done={cloudDone} guide={{ multiDevice: true }} />
              )}
            </div>
          )}

          {step === "pick" && (
            <div>
              <h2>{o.pick.title}</h2>
              <p className="muted">{o.pick.lead}</p>
              {quick === null ? (
                <div className="ob-wait">
                  <Spinner /> {o.pick.scanning}
                </div>
              ) : candidates.length === 0 && !scanning ? (
                <div className="ob-empty">
                  <b>{o.pick.noneTitle}</b>
                  <span className="muted small">{o.pick.noneText}</span>
                  <Button icon="plus" onClick={() => finish("scan")}>
                    {o.pick.openAdd}
                  </Button>
                </div>
              ) : (
                <div className="ob-list" role="radiogroup">
                  {candidates.map((f) => (
                    <label key={f.id} className={`ob-row${picked === f.id ? " on" : ""}`}>
                      <input type="radio" name="ob-pick" checked={picked === f.id} onChange={() => setPicked(f.id)} />
                      <FoundIcon found={f} />
                      <span className="ob-row-text">
                        <b title={f.name}>{f.name}</b>
                        <span className="ob-row-sub">
                          <Badge tone="muted">{f.emulator ?? t.addGame.source[f.source]}</Badge>
                          {f.exe && (
                            <code className="ob-path" title={f.exe}>
                              {f.exe}
                            </code>
                          )}
                        </span>
                      </span>
                      <span className="ob-row-facts">
                        {f.saveFiles > 0 ? (
                          <Stat icon="file" title={t.addGame.localSaves(f.saveFiles)}>
                            {bytes(f.saveBytes)}
                          </Stat>
                        ) : (
                          <span className="muted small">{o.pick.knownSaves}</span>
                        )}
                      </span>
                    </label>
                  ))}
                  {scanning && (
                    <div className="ob-wait small">
                      <Spinner /> {o.pick.stillScanning}
                    </div>
                  )}
                </div>
              )}
              {steamLine}
            </div>
          )}

          {step === "saves" && added && (
            <div>
              <h2>{o.saves.title}</h2>
              <div className="ob-game">
                <FoundIcon found={added.found} size={44} />
                <div className="ob-game-text">
                  <b>{added.found.name}</b>
                  {added.check.localFiles > 0 ? (
                    <span className="ob-row-sub">
                      <Stat icon="file" title={t.kit.localSaves(added.check.localFiles, bytes(added.check.localSize))}>
                        {t.library.files(added.check.localFiles)}
                      </Stat>
                      <span className="stat">{bytes(added.check.localSize)}</span>
                    </span>
                  ) : (
                    <span className="health health-warn">{o.saves.none}</span>
                  )}
                </div>
                <button className="icon-btn icon-btn-lg" onClick={() => api.openSaveFolder(added.key).catch((e) => ui.toast(errorText(e), "bad"))} title={o.saves.folder} aria-label={o.saves.folder}>
                  <Icon name="folder" />
                </button>
              </div>
              {added.files && added.files.files.length > 0 && <SaveFiles files={added.files} />}
              <p className="caption">
                <Icon name="shield" size={15} />
                {o.saves.readOnly}
              </p>
            </div>
          )}

          {step === "games" && (
            <div>
              <h2>{o.games.title}</h2>
              <p className="muted">{o.games.lead}</p>
              {!cloudGames || quick === null ? (
                <div className="ob-wait">
                  <Spinner /> {o.games.scanning}
                </div>
              ) : (
                <div className="ob-list">
                  {cloudGames.map((c) => {
                    const f = matches.get(c.key);
                    const on = chosen.has(c.key);
                    return (
                      <label key={c.key} className={`ob-row${on ? " on" : ""}`}>
                        <input
                          type="checkbox"
                          checked={on}
                          onChange={() => {
                            const n = new Set(chosen);
                            if (!n.delete(c.key)) n.add(c.key);
                            setTicked(n);
                          }}
                        />
                        <CloudIcon game={c} />
                        <span className="ob-row-text">
                          <b title={c.name}>{c.name}</b>
                          <span className="ob-row-sub">
                            {(c.source.label ?? c.source.name ?? c.source.detail) && <Badge tone="muted">{c.source.label ?? c.source.name ?? c.source.detail}</Badge>}
                            {f?.exe && (
                              <code className="ob-path" title={f.exe}>
                                {f.exe}
                              </code>
                            )}
                          </span>
                        </span>
                        <span className="ob-row-facts">
                          {f ? (
                            <Pill tone="ok">{o.games.here}</Pill>
                          ) : (
                            <span className="muted small" title={o.games.notHereHint}>
                              {o.games.notHere}
                            </span>
                          )}
                        </span>
                      </label>
                    );
                  })}
                  {scanning && (
                    <div className="ob-wait small">
                      <Spinner /> {o.pick.stillScanning}
                    </div>
                  )}
                </div>
              )}
              {steamLine}
            </div>
          )}

          {step === "take" && (
            <div>
              <h2>{o.take.title}</h2>
              <p className="muted">{o.take.lead}</p>
              <div className="ob-list">
                {joined.map((j) => {
                  const s = j.check ? statusInfo(j.check.status) : null;
                  const g = overview.games.find((x) => x.key === j.key);
                  return (
                    <div key={j.key} className="ob-row static">
                      {g ? <GameIcon game={g} size={32} /> : <span className="ob-letter">{j.name.slice(0, 1)}</span>}
                      <span className="ob-row-text">
                        <b title={j.name}>{j.name}</b>
                        {j.check?.head && (
                          <span className="ob-row-sub">
                            <DeviceChip name={j.check.head.deviceName} />
                            <When at={j.check.head.createdAt} />
                          </span>
                        )}
                      </span>
                      <span className="ob-row-facts">
                        {j.taken ? (
                          <Pill tone="ok">{o.take.taken}</Pill>
                        ) : j.check?.status === "conflict" ? (
                          <span className="status-note">
                            <Pill tone="warn">{t.game.conflictTitle}</Pill>
                            <Hint text={o.take.conflictHint} />
                          </span>
                        ) : j.check?.message ? (
                          // Why it can't be taken (an error, a rule holding it back): said, not just flagged.
                          <span className="status-note">
                            {s && <Pill tone={s.tone}>{s.label}</Pill>}
                            <Hint text={j.check.message} />
                          </span>
                        ) : (
                          s && <Pill tone={s.tone}>{s.label}</Pill>
                        )}
                      </span>
                    </div>
                  );
                })}
              </div>
              {toTake.length > 0 ? (
                <p className="caption">
                  <Icon name="shield" size={15} />
                  {t.kit.keptFirst}
                </p>
              ) : (
                takenCount === 0 && <p className="muted small">{o.take.nothing}</p>
              )}
            </div>
          )}

          {step === "accounts" && (
            <div>
              <h2>{o.accounts.title}</h2>
              <p className="muted">{o.accounts.lead}</p>
              <div className="ob-accounts">
                <XboxAccount />
                <EpicAccount />
              </div>
              <p className="muted small">{o.accounts.later}</p>
            </div>
          )}

          {step === "device" && device && (
            <div>
              <h2>{t.handheld.guide.deviceTitle}</h2>
              <p className="muted">{device.device ? t.handheld.guide.deviceLeadNamed(device.device) : t.handheld.guide.deviceLead}</p>
              <div className="ob-device">
                {overview.steamFound && (
                  <div className="ob-device-row">
                    <Icon name="steam" size={20} />
                    <div>
                      <b>{t.handheld.steamTitle}</b>
                      <span className="muted small">{device.inSteam?.stale ? t.handheld.steamStaleHint : t.handheld.steamHelp}</span>
                    </div>
                    {device.inSteam?.stale ? (
                      <Badge tone="warn">{t.handheld.steamStale}</Badge>
                    ) : device.inSteam ? (
                      <Badge tone="ok">{t.handheld.steamIn}</Badge>
                    ) : (
                      <Badge tone="muted">{t.handheld.steamNot}</Badge>
                    )}
                  </div>
                )}
                {device.decky && (
                  <div className="ob-device-row">
                    <Icon name="download" size={20} />
                    <div>
                      <b>{t.handheld.deckyTitle}</b>
                      <span className="muted small">{device.decky.droiddeck && !device.decky.loader ? t.handheld.deckyDroidLoader : t.handheld.guide.deckyWhy}</span>
                    </div>
                    <div className="row">
                      {device.decky.installed != null ? (
                        <Badge tone={device.decky.installed === device.decky.bundled ? "ok" : "warn"}>
                          {device.decky.installed === device.decky.bundled ? t.handheld.deckyIn : t.handheld.deckyOld}
                        </Badge>
                      ) : (
                        <Badge tone="muted">{device.decky.loader ? t.handheld.deckyNot : t.handheld.deckyNoLoader}</Badge>
                      )}
                      {deckyCanInstall(device.decky) && device.decky.installed !== device.decky.bundled && (
                        <Button small icon="download" onClick={deckyInstall}>
                          {device.decky.installed == null ? t.handheld.deckyInstall : t.handheld.deckyUpdate}
                        </Button>
                      )}
                    </div>
                  </div>
                )}
                {device.service.systemd && (
                  <div className="ob-device-row">
                    <Icon name="activity" size={20} />
                    <div>
                      <b>{t.handheld.serviceTitle}</b>
                      <span className="muted small">{t.handheld.serviceHint}</span>
                    </div>
                    <div className="row">
                      {device.service.running ? (
                        <Badge tone="ok">{t.handheld.serviceRunning}</Badge>
                      ) : (
                        <Button small onClick={serviceOn}>
                          {device.service.installed ? t.handheld.serviceStart : t.handheld.serviceOn}
                        </Button>
                      )}
                    </div>
                  </div>
                )}
              </div>
            </div>
          )}

          {step === "done" && (
            <div>
              {path === null ? (
                <>
                  <h2>{o.done.noCloudTitle}</h2>
                  <p className="muted">{o.done.noCloud}</p>
                </>
              ) : backup && added ? (
                <>
                  <h2>{o.done.firstTitle}</h2>
                  <div className="ob-backup">
                    <SaveCard
                      side={{
                        name: added.found.name,
                        device: backup.deviceName,
                        mine: backup.deviceId === overview.deviceId,
                        at: backup.createdAt,
                        size: backup.totalSize,
                        files: backup.fileCount,
                        tag: (
                          <>
                            <Icon name="cloud" size={12} /> {settings ? t.cloudNames[settings.cloud.kind] : ""}
                          </>
                        ),
                        tagTone: "ok",
                      }}
                    />
                  </div>
                  {backedUpGame && <RuleLine label={o.done.from} game={backedUpGame} paused={overview.paused} />}
                </>
              ) : joined.length > 0 ? (
                <>
                  <h2>{o.done.joinedTitle}</h2>
                  <ul className="ob-summary">
                    {takenCount > 0 && (
                      <li className="ok">
                        <Icon name="check" size={16} />
                        {o.done.joined(takenCount)}
                      </li>
                    )}
                    {conflicts.length > 0 && (
                      <li>
                        <Icon name="warn" size={16} />
                        {o.done.conflicts(conflicts.length)}
                      </li>
                    )}
                  </ul>
                </>
              ) : (
                <>
                  <h2>{o.done.readyTitle}</h2>
                  <p className="muted">{o.done.ready}</p>
                </>
              )}
              <p className="muted small ob-later">
                <Icon name="star" size={14} /> {o.done.later}
              </p>
              <div className="ob-support">
                <div>
                  <b>{o.done.supportTitle}</b>
                  <span className="muted small">{o.done.supportText}</span>
                </div>
                <div className="row">
                  <Button small icon="star" onClick={() => api.openPath(GITHUB_URL)}>
                    {o.done.star}
                  </Button>
                  {DISCORD_URL && (
                    <Button small kind="ghost" onClick={() => api.openPath(DISCORD_URL)}>
                      {o.done.discord}
                    </Button>
                  )}
                </div>
              </div>
            </div>
          )}
        </div>

        <div className="modal-foot onboarding-foot">
          {index > 0 && step !== "done" && step !== "take" && step !== "saves" && (
            <Button kind="ghost" onClick={() => go(-1)}>
              {o.back}
            </Button>
          )}
          <span className="grow" />
          {step === "welcome" && (
            <Button kind="primary" onClick={() => go(1)}>
              {o.start}
            </Button>
          )}
          {step === "cloud" && (
            <>
              {!connected && (
                <Button kind="ghost" onClick={() => setStep("accounts")}>
                  {o.skipStep}
                </Button>
              )}
              <Button kind="primary" onClick={afterCloud} disabled={!connected} busyText={o.cloud.reading}>
                {o.next}
              </Button>
            </>
          )}
          {step === "pick" && (
            <>
              <Button kind="ghost" onClick={() => setStep("accounts")}>
                {o.skipStep}
              </Button>
              <Button kind="primary" onClick={afterPick} disabled={!picked}>
                {o.next}
              </Button>
            </>
          )}
          {step === "saves" && added && (
            <>
              <Button kind="ghost" onClick={unpick}>
                {o.saves.other}
              </Button>
              <Button kind="primary" icon="upload" onClick={backUp} disabled={added.check.localFiles === 0} title={o.saves.backupTitle}>
                {o.saves.backup}
              </Button>
            </>
          )}
          {step === "games" && (
            <>
              <Button kind="ghost" onClick={() => setStep("accounts")}>
                {o.skipStep}
              </Button>
              <Button kind="primary" icon="plus" onClick={addChosen} disabled={chosen.size === 0}>
                {o.games.add(chosen.size)}
              </Button>
            </>
          )}
          {step === "take" && (
            <>
              {toTake.length > 0 && (
                <Button kind="ghost" onClick={() => setStep("accounts")}>
                  {o.skipStep}
                </Button>
              )}
              {toTake.length > 0 ? (
                <Button kind="primary" icon="download" onClick={takeAll}>
                  {o.take.takeAll(toTake.length)}
                </Button>
              ) : (
                <Button kind="primary" onClick={() => setStep("accounts")}>
                  {o.next}
                </Button>
              )}
            </>
          )}
          {step === "accounts" && (
            <Button kind="primary" onClick={() => go(1)}>
              {o.next}
            </Button>
          )}
          {step === "device" && (
            <>
              {steamTodo && (
                <Button kind="ghost" onClick={() => setStep("done")}>
                  {o.skipStep}
                </Button>
              )}
              {steamTodo ? (
                <Button kind="primary" icon="steam" onClick={addToSteam}>
                  {o.device.addAndNext}
                </Button>
              ) : (
                <Button kind="primary" onClick={() => setStep("done")}>
                  {o.next}
                </Button>
              )}
            </>
          )}
          {step === "done" && (
            <>
              {path === null ? (
                <Button onClick={() => finish("settings")}>{o.done.connect}</Button>
              ) : (
                <Button icon="plus" onClick={() => finish("scan")}>
                  {o.done.addMore}
                </Button>
              )}
              <Button kind="primary" onClick={() => finish("library")}>
                {o.done.enter}
              </Button>
            </>
          )}
        </div>
      </div>
    </div>
  );
}

/** How the game backed up syncs from now on, in words. */
function RuleLine({ label, game, paused }: { label: string; game: Overview["games"][number]; paused: Overview["paused"] }) {
  const r = syncRuleText(syncRuleOf(game, paused));
  return (
    <p className="ob-rule">
      <span className="muted">{label}</span>
      <span className="hero-rule">
        <Icon name="sync" size={14} />
        {r.text}
        <Hint text={r.hint} />
      </span>
    </p>
  );
}

/** The save files found here: their folder, then the newest few with size and time. */
function SaveFiles({ files }: { files: LocalFiles }) {
  const t = useI18n().t;
  const roots = Object.values(files.roots);
  const list = [...files.files].sort((a, b) => (b.mtime ?? 0) - (a.mtime ?? 0));
  const shown = list.slice(0, 5);
  return (
    <div className="ob-files">
      {roots[0] && (
        <code className="ob-path" title={roots.join("\n")}>
          {roots[0]}
        </code>
      )}
      {shown.map((f) => (
        <div key={f.logical} className="ob-file">
          <Icon name="file" size={14} />
          {/* The path under its folder: the first part names the folder. */}
          <code title={f.logical}>{f.logical.split("/").slice(1).join("/") || f.logical}</code>
          <span className="stat">{bytes(f.size)}</span>
          {f.mtime ? <When at={new Date(f.mtime * 1000).toISOString()} /> : <span />}
        </div>
      ))}
      {list.length > shown.length && <span className="muted small">{t.onboarding.saves.more(list.length - shown.length)}</span>}
    </div>
  );
}

/** A found game's emulator logo, else its first letter. */
function FoundIcon({ found, size = 32 }: { found: Found; size?: number }) {
  const [failed, setFailed] = useState(false);
  return found.logo && !failed ? (
    <img className="ob-icon" src={found.logo} alt="" width={size} height={size} onError={() => setFailed(true)} />
  ) : (
    <span className="ob-letter" style={{ width: size, height: size }}>
      {found.name.slice(0, 1)}
    </span>
  );
}

/** A cloud game's icon (its artwork from the cloud), else its first letter. */
function CloudIcon({ game }: { game: CloudOnlyView }) {
  const [failed, setFailed] = useState(false);
  const src = game.art.icon ?? game.art.cover;
  return src && !failed ? (
    <img className="ob-icon" src={src} alt="" width={32} height={32} onError={() => setFailed(true)} />
  ) : (
    <span className="ob-letter">{game.name.slice(0, 1)}</span>
  );
}
