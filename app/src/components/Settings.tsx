import { useCallback, useEffect, useRef, useState } from "react";
import { AccountInfo, api, CloudKind, errorText, type Overview, ScreenshotMode, Settings, SteamAccount, UpdateInfo } from "../api";
import { bytes } from "../format";
import { SgdbKeyForm } from "./ArtPicker";
import { BaiduRevokeHelp, CloudOptions, MigrateBanner } from "./CloudForms";
import { DevicesPanel } from "./DevicesPanel";
import { RecentlyDeleted } from "./RecentlyDeleted";
import { SteamGamesRow } from "./SteamGames";
import { OtherPlatformsPanel, SteamRootField } from "./Platforms";
import { SteamPluginPanel } from "./SteamPlugin";
import { HandheldPanel } from "./HandheldPanel";
import { NxPanel } from "./NxPanel";
import { SpeedTestPanel } from "./SpeedTest";
import { AccountsPanel } from "./AccountsPanel";
import { AchievementSettingsPanel } from "./Achievements";
import { Meter } from "./kit";
import { Badge, Button, Drawer, Hint, Icon, Spinner, Toggle, useUi } from "./ui";
import { UpdateDialog } from "./Update";
import { ReportDialog } from "./ReportDialog";
import { LANGS, LangPref, msg, useI18n, useT } from "../i18n";
import { DISCORD_URL, docsUrl, GITHUB_URL } from "../links";
import { scene, sceneIs, SCENE_SETTINGS } from "../scene";

export function cloudName(kind: CloudKind): string {
  return msg().cloudNames[kind];
}

function currentLabel(s: Settings): string {
  const c = s.cloud;
  switch (c.kind) {
    case "localFolder":
      return c.path;
    case "googleDrive":
      return c.account ?? "";
    case "webDav":
      return `${c.url.replace(/\/+$/, "")}/${c.folder}`;
    case "s3":
      return `${c.endpoint} / ${c.bucket}${c.prefix ? ` / ${c.prefix}` : ""}`;
    case "baiduPan":
      return c.account ?? "";
    case "quark":
    case "baiduOpenList":
      return c.folder;
    default:
      return "";
  }
}

export type SettingsSection = "cloud" | "general" | "devices" | "steam" | "handheld" | "media" | "accounts" | "about";

function sectionForScene(s: string | null): SettingsSection | null {
  if (!s || !(s in SCENE_SETTINGS)) return null;
  const target = SCENE_SETTINGS[s];
  if (!target) return "cloud";
  if (target.startsWith("settings-cloud") || target.startsWith("cloud-") || target === "settings-speed") return "cloud";
  if (target === "settings-language" || target === "settings-general") return "general";
  if (target === "settings-devices") return "devices";
  if (target.startsWith("settings-steam")) return "steam";
  if (target === "settings-sgdb" || target === "settings-achievements") return "media";
  if (target === "settings-xbox") return "accounts";
  if (target === "settings-handheld" || target === "settings-switch") return "handheld";
  if (target === "settings-about") return "about";
  return "cloud";
}

export function SettingsPage({
  initialSection,
  overview,
  onChanged,
  onGamesChanged,
  onGuide,
  onHandheld,
}: {
  initialSection?: SettingsSection;
  /** The library (whether syncing is paused, the games of 「最近删除」); null while it loads. */
  overview: Overview | null;
  onChanged: () => Promise<void>;
  /** A deleted save was put back: load the library again and look at these games. */
  onGamesChanged: (keys: string[]) => Promise<void>;
  onGuide: () => void;
  onHandheld?: () => void;
}) {
  const ui = useUi();
  const { t, lang } = useI18n();
  const st = t.settings;
  const [section, setSection] = useState<SettingsSection>(() => sectionForScene(scene()) ?? initialSection ?? "cloud");
  const [s, setS] = useState<Settings | null>(null);
  const [trashOpen, setTrashOpen] = useState(false);
  const [reporting, setReporting] = useState(() => sceneIs("report"));
  const [account, setAccount] = useState<AccountInfo | null>(null);
  const [accountError, setAccountError] = useState<string | null>(null);
  const [steamAccounts, setSteamAccounts] = useState<SteamAccount[]>([]);
  const [keepRecent, setKeepRecent] = useState(20);
  const [keepDaily, setKeepDaily] = useState(30);
  const [timeout, setTimeoutSecs] = useState(8);
  const [launchWait, setLaunchWait] = useState(10);
  const [exitWait, setExitWait] = useState(10);
  const [collectionName, setCollectionName] = useState("");
  const [update, setUpdate] = useState<UpdateInfo | null>(null);

  useEffect(() => {
    if (initialSection) setSection(initialSection);
  }, [initialSection]);

  // Only the latest load shows: after switching clouds, a slow answer about
  // the previous one must not overwrite the new one.
  const loadSeq = useRef(0);
  const load = useCallback(async () => {
    const seq = ++loadSeq.current;
    const latest = () => seq === loadSeq.current;
    const v = await api.settings();
    if (!latest()) return;
    setS(v);
    setKeepRecent(v.retention.keepRecent);
    setKeepDaily(v.retention.keepDailyDays);
    setTimeoutSecs(v.networkTimeoutSecs);
    setLaunchWait(v.launchWaitSecs);
    setExitWait(v.exitWaitSecs);
    setCollectionName(v.steamCollections.name);
    setAccount(null);
    setAccountError(null);
    if (v.cloud.kind !== "none")
      api.cloudAccount().then(
        (a) => latest() && setAccount(a),
        (e) => latest() && setAccountError(errorText(e)),
      );
    api.steamAccounts().then((r) => latest() && setSteamAccounts(r.accounts), () => undefined);
  }, []);

  useEffect(() => {
    load().catch((e) => ui.toast(errorText(e), "bad"));
  }, [load, ui]);

  // Browser preview: ?scene=… scrolls to its section (docs screenshots).
  useEffect(() => {
    const target = SCENE_SETTINGS[scene() ?? ""];
    if (s && target) setTimeout(() => document.getElementById(target)?.scrollIntoView({ block: "start" }), 400);
  }, [s]);

  if (!s) {
    return (
      <div className="center">
        <Spinner />
      </div>
    );
  }

  const done = async (msg: string) => {
    ui.toast(msg);
    await load();
    await onChanged();
  };

  const disconnect = async () => {
    const ok = await ui.confirm({
      title: st.disconnectTitle,
      text:
        s.cloud.kind === "baiduPan" ? (
          <>
            <p>{st.disconnectText}</p>
            <p className="muted">{st.disconnectBaidu}</p>
          </>
        ) : (
          st.disconnectText
        ),
      confirm: st.disconnect,
      danger: true,
    });
    if (!ok) return;
    try {
      await api.cloudDisconnect();
      await done(msg().settings.disconnected);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const saveGeneral = async () => {
    try {
      // The device's name is set in 「设备」 (it renames the device's card in the cloud too).
      await api.saveSettings({ keepRecent, keepDailyDays: keepDaily, networkTimeoutSecs: timeout, launchWaitSecs: launchWait, exitWaitSecs: exitWait });
      await done(msg().settings.saved);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  /** The library's collection in Steam renamed here: the plugin renames it there. */
  const saveCollectionName = () => {
    const name = collectionName.trim();
    if (!name || name === s.steamCollections.name) {
      setCollectionName(s.steamCollections.name);
      return;
    }
    api.saveSettings({ steamCollectionsName: name }).then(
      () => done(msg().settings.saved),
      (e) => ui.toast(errorText(e), "bad"),
    );
  };

  const checkUpdate = async () => {
    try {
      const u = await api.checkUpdate();
      if (u.available) setUpdate(u);
      else ui.toast(msg().settings.upToDate(u.current));
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const rulesDate = (version: number) => new Date(version * 1000).toLocaleDateString(lang, { year: "numeric", month: "long", day: "numeric" });
  const updateRules = async () => {
    try {
      const r = await api.updateRules();
      done(r.updated ? msg().settings.rulesNew(rulesDate(r.version)) : msg().settings.rulesCurrent);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const sections: { id: SettingsSection; icon: string; label: string; dot?: "warn" | "ok" }[] = [
    {
      id: "cloud",
      icon: "cloud",
      label: st.sections.cloud,
      dot: s.cloud.kind === "none" || !!accountError ? "warn" : undefined,
    },
    // Right under the cloud: signing in to the game platforms is easy to miss further down.
    { id: "accounts", icon: "gamepad", label: st.sections.accounts },
    { id: "general", icon: "sliders", label: st.sections.general },
    { id: "devices", icon: "devices", label: st.sections.devices },
    { id: "steam", icon: "steam", label: st.sections.steam },
    { id: "handheld", icon: "dev-handheld", label: st.sections.handheld },
    { id: "media", icon: "trophy", label: st.sections.media },
    { id: "about", icon: "info", label: st.sections.about },
  ];

  return (
    <div className="page settings">
      <header className="page-head">
        <div>
          <h1>{st.title}</h1>
          <p className="muted">Ludonimbus {s.version}</p>
        </div>
      </header>

      <div className="set-wrap">
        <nav className="set-nav" aria-label={st.title}>
          {sections.map((item) => (
            <button
              key={item.id}
              type="button"
              className={`set-tab${section === item.id ? " on" : ""}`}
              aria-current={section === item.id ? "page" : undefined}
              onClick={() => setSection(item.id)}
            >
              <Icon name={item.icon} size={16} />
              <span className="set-tab-label">{item.label}</span>
              {item.dot && <i className={`set-dot set-dot-${item.dot}`} aria-hidden />}
            </button>
          ))}
        </nav>

        <div className="set-body" key={section}>
          {section === "cloud" && (
            <>
              <section className="panel" id="settings-cloud">
                <div className="panel-head">
                  <Icon name="cloud" />
                  <h3>{st.cloud}</h3>
                  {s.cloud.kind === "none" ? <Badge tone="muted">{t.cloudNames.none}</Badge> : accountError ? <Badge tone="warn">{t.library.needsAttention}</Badge> : <Badge tone="ok">{st.connected}</Badge>}
                </div>

                <MigrateBanner settings={s} done={done} />

                {s.cloud.kind !== "none" && (
                  <>
                    <div className="cloud-current">
                      <b>{t.cloudNames[s.cloud.kind]}</b>
                      <span className="muted small">{account ? account.label : currentLabel(s)}</span>
                      {account?.used != null && account.total != null && <Meter used={account.used} total={account.total} title={st.used(bytes(account.used), bytes(account.total))} />}
                      {s.cloud.kind === "googleDrive" && <Hint text={st.googleWhere(s.cloud.folder)} />}
                      {s.cloud.kind === "baiduPan" && <Hint text={st.baiduWhere(s.cloud.appName || s.baiduAppName)} />}
                      <span className="grow" />
                      <Button small kind="danger" onClick={disconnect}>
                        {st.disconnect}
                      </Button>
                    </div>
                    {accountError && <div className="health health-warn">{accountError}</div>}
                    {s.cloud.kind === "baiduPan" && <BaiduRevokeHelp folder={s.cloud.appName || s.baiduAppName} />}
                  </>
                )}

                <CloudOptions settings={s} done={done} />
              </section>

              <SpeedTestPanel hasCloud={s.cloud.kind !== "none"} />
            </>
          )}

          {section === "general" && (
            <>
              <LanguagePanel />

              <section className="panel form" id="settings-general">
                <div className="panel-head">
                  <Icon name="sliders" />
                  <h3>{st.general}</h3>
                </div>
                {overview && (
                  // What the Sync Center's switch did: no uploads, no downloads on this device until it goes on again.
                  <div className="field">
                    <span>
                      {st.syncPaused} <Hint text={t.library.pausedHint} />
                    </span>
                    <div className="row">
                      <Toggle
                        checked={!!overview.paused}
                        onChange={(v) => api.setSyncPaused(v).then(() => onChanged(), (e) => ui.toast(errorText(e), "bad"))}
                      />
                    </div>
                  </div>
                )}
                {overview && overview.cloud.kind !== "none" && (
                  <div className="field">
                    <span>
                      {t.trash.title} <Hint text={t.trash.hint} />
                    </span>
                    <div className="row">
                      <Button small icon="trash" onClick={() => setTrashOpen(true)}>
                        {t.trash.open}
                      </Button>
                    </div>
                  </div>
                )}
                <label>
                  <span>
                    {st.keepRecent} <Hint text={st.keepHint} />
                  </span>
                  <div className="row">
                    <input className="input num" type="number" min={1} max={500} value={keepRecent} onChange={(e) => setKeepRecent(Number(e.target.value))} />
                    <span className="muted small">{st.keepMid}</span>
                    <input className="input num" type="number" min={0} max={3650} value={keepDaily} onChange={(e) => setKeepDaily(Number(e.target.value))} />
                    <span className="muted small">{st.keepEnd}</span>
                  </div>
                </label>
                <label>
                  <span>
                    {st.timeout} <Hint text={st.timeoutHint} />
                  </span>
                  <div className="row">
                    <input className="input num" type="number" min={3} max={120} value={timeout} onChange={(e) => setTimeoutSecs(Number(e.target.value))} />
                    <span className="muted small">{st.seconds}</span>
                  </div>
                </label>
                <label>
                  <span>
                    {st.launchWait} <Hint text={st.launchWaitHint} />
                  </span>
                  <div className="row">
                    <input className="input num" type="number" min={0} max={600} value={launchWait} onChange={(e) => setLaunchWait(Number(e.target.value))} />
                    <span className="muted small">{st.seconds}</span>
                  </div>
                </label>
                <div className="field">
                  <span>
                    {st.exitWait} <Hint text={st.exitWaitHint} />
                  </span>
                  <div className="row">
                    <input className="input num" type="number" min={0} max={600} value={exitWait} onChange={(e) => setExitWait(Number(e.target.value))} disabled={s.waitForUpload} />
                    <span className="muted small">{st.seconds}</span>
                    <Toggle checked={s.waitForUpload} onChange={(v) => api.saveSettings({ waitForUpload: v }).then(() => done(msg().settings.saved), (e) => ui.toast(errorText(e), "bad"))} />
                    <span>{st.waitForUpload}</span>
                    <Hint text={st.waitForUploadHint} />
                  </div>
                </div>
                <div className="field">
                  <span>
                    {st.syncNew} <Hint text={st.syncNewHint} />
                  </span>
                  <div className="row">
                    <Toggle checked={!s.independentSaves} onChange={(v) => api.saveSettings({ independentSaves: !v }).then(() => done(msg().settings.saved), (e) => ui.toast(errorText(e), "bad"))} />
                  </div>
                </div>
                <div className="field">
                  <span>
                    {st.crossSync} <Hint text={st.crossSyncHint} />
                  </span>
                  <div className="row">
                    <Toggle checked={s.crossSync} onChange={(v) => api.saveSettings({ crossSync: v }).then(() => done(msg().settings.saved), (e) => ui.toast(errorText(e), "bad"))} />
                  </div>
                </div>
                {s.autostart != null && (
                  <div className="field">
                    <span>
                      {st.autostart} <Hint text={st.autostartHint} />
                    </span>
                    <div className="row">
                      <Toggle checked={s.autostart} onChange={(v) => api.saveSettings({ autostart: v }).then(() => done(msg().settings.saved), (e) => ui.toast(errorText(e), "bad"))} />
                    </div>
                  </div>
                )}
                {s.backupWhilePlaying != null && (
                  <div className="field">
                    <span>
                      {t.policy.playingSetting} <Hint text={t.policy.playingSettingHint} />
                    </span>
                    <div className="row">
                      <Toggle
                        checked={s.backupWhilePlaying}
                        onChange={(v) => api.saveSettings({ backupWhilePlaying: v }).then(() => done(msg().settings.saved), (e) => ui.toast(errorText(e), "bad"))}
                      />
                    </div>
                  </div>
                )}
                <div className="field">
                  <span>
                    {t.policy.notifySetting} <Hint text={t.policy.notifySettingHint} />
                  </span>
                  <div className="row">
                    <Toggle
                      checked={s.cloudNewerNotifications}
                      onChange={(v) => api.saveSettings({ cloudNewerNotifications: v }).then(() => done(msg().settings.saved), (e) => ui.toast(errorText(e), "bad"))}
                    />
                  </div>
                </div>
                <div className="row">
                  <Button kind="primary" onClick={saveGeneral}>
                    {t.common.save}
                  </Button>
                </div>
              </section>
            </>
          )}

          {section === "devices" && (
            <section className="panel" id="settings-devices">
              <div className="panel-head">
                <Icon name="devices" />
                <h3>{st.sections.devices}</h3>
                <Hint text={st.devicesHint} />
              </div>
              <DevicesPanel hasCloud={s.cloud.kind !== "none"} deviceId={s.deviceId} onChanged={onChanged} />
            </section>
          )}

          {section === "steam" && (
            <>
              <section className="panel form" id="settings-steam">
                <div className="panel-head">
                  <Icon name="steam" />
                  <h3>Steam</h3>
                </div>
                <SteamRootField settings={s} done={done} />
                <SteamGamesRow key={`${s.steamRoot ?? ""}/${s.steamAccount ?? ""}`} onChanged={onChanged} />
                {steamAccounts.length > 0 && (
                  <label>
                    <span>{t.addToSteam.account}</span>
                    <select
                      className="input select"
                      value={s.steamAccount ?? ""}
                      onChange={async (e) => {
                        await api.saveSettings({ steamAccount: e.target.value });
                        await done(msg().settings.steamSwitched);
                      }}
                    >
                      {steamAccounts.map((a) => (
                        <option key={a.id} value={a.id}>
                          {a.persona ?? a.accountName ?? a.id}{st.shortcutCount(a.shortcutCount)}
                        </option>
                      ))}
                    </select>
                  </label>
                )}
                <label>
                  <span>
                    {t.screenshots.mode} <Hint text={st.screenshotsHint} />
                  </span>
                  <select
                    className="input select"
                    value={s.screenshots}
                    onChange={async (e) => {
                      await api.saveSettings({ screenshots: e.target.value as ScreenshotMode });
                      await done(msg().settings.saved);
                    }}
                  >
                    {(["off", "upload", "sync"] as const).map((m) => (
                      <option key={m} value={m}>
                        {t.screenshots.modes[m]}
                      </option>
                    ))}
                  </select>
                </label>
                <div className="field" id="settings-steam-collection">
                  <span>
                    {st.steamCollection} <Hint text={st.steamCollectionHint} />
                  </span>
                  <div className="row">
                    <Toggle
                      checked={s.steamCollections.enabled}
                      onChange={(v) => api.saveSettings({ steamCollectionsEnabled: v }).then(() => done(msg().settings.saved), (e) => ui.toast(errorText(e), "bad"))}
                    />
                    <input
                      className="input"
                      value={collectionName}
                      maxLength={64}
                      disabled={!s.steamCollections.enabled}
                      aria-label={st.steamCollectionName}
                      onChange={(e) => setCollectionName(e.target.value)}
                      onBlur={saveCollectionName}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") e.currentTarget.blur();
                        if (e.key === "Escape") setCollectionName(s.steamCollections.name);
                      }}
                    />
                  </div>
                </div>
                <label>
                  <span>{st.runner}</span>
                  <div>
                    <code className="path">{s.runnerPath}</code>
                    {!s.runnerExists && <div className="health health-warn">{st.runnerMissing}</div>}
                  </div>
                </label>
              </section>

              <OtherPlatformsPanel />
              <SteamPluginPanel key={s.steamRoot ?? ""} />
            </>
          )}

          {section === "handheld" && (
            <>
              <HandheldPanel onHandheld={onHandheld} />
              <NxPanel />
            </>
          )}

          {section === "accounts" && <AccountsPanel />}
          {section === "media" && (
            <>
              <SgdbPanel />
              <AchievementSettingsPanel />
            </>
          )}

          {section === "about" && (
            <section className="panel form" id="settings-about">
              <div className="panel-head">
                <Icon name="info" />
                <h3>{st.about}</h3>
              </div>
              <label>
                <span>{st.version}</span>
                <div className="row">
                  <span>Ludonimbus {s.version}</span>
                  <Button small icon="download" onClick={checkUpdate}>
                    {st.checkUpdate}
                  </Button>
                </div>
              </label>
              <div className="field">
                <span>
                  {st.rules} <Hint text={st.rulesHint} />
                </span>
                <div className="row">
                  {s.rulesVersion > 0 && <span>{st.rulesOf(rulesDate(s.rulesVersion))}</span>}
                  <Button small icon="download" onClick={updateRules}>
                    {st.checkUpdate}
                  </Button>
                  <span className="row">
                    <Toggle checked={s.ruleUpdates} onChange={(v) => api.saveSettings({ ruleUpdates: v }).then(() => done(msg().settings.saved), (e) => ui.toast(errorText(e), "bad"))} />
                    {st.rulesAuto}
                  </span>
                </div>
              </div>
              <label>
                <span>{st.links}</span>
                <div className="row">
                  <button className="link" onClick={() => api.openPath(docsUrl(lang))}>
                    {st.docs}
                  </button>
                  <button className="link" onClick={() => api.openPath(GITHUB_URL)}>
                    GitHub
                  </button>
                  <button className="link" onClick={() => setReporting(true)}>
                    {st.feedback}
                  </button>
                  {DISCORD_URL && (
                    <button className="link" onClick={() => api.openPath(DISCORD_URL)}>
                      Discord
                    </button>
                  )}
                  <button className="link" onClick={onGuide}>
                    {st.reopenGuide}
                  </button>
                </div>
              </label>
              <label>
                <span>{st.dataDir}</span>
                <button className="link" onClick={() => api.openPath(s.dataDir)}>
                  {s.dataDir}
                </button>
              </label>
              <label>
                <span>Ludusavi</span>
                <span className="muted">{s.ludusavi ?? st.ludusaviMissing}</span>
              </label>
              <label>
                <span>{st.deviceId}</span>
                <code>{s.deviceId}</code>
              </label>
            </section>
          )}
        </div>
      </div>
      {update && <UpdateDialog info={update} onClose={() => setUpdate(null)} />}
      {reporting && <ReportDialog kind="feedback" onClose={() => setReporting(false)} />}
      {trashOpen && overview && (
        // Deleted saves of every game, beside the settings: putting one back is instant and shows in its game.
        <Drawer title={t.trash.title} onClose={() => setTrashOpen(false)} width={620}>
          <RecentlyDeleted overview={overview} onChanged={onGamesChanged} />
        </Drawer>
      )}
    </div>
  );
}

/** SteamGridDB API key for picking artwork. */
function SgdbPanel() {
  const ui = useUi();
  const t = useT();
  const st = t.settings;
  const [status, setStatus] = useState<{ hasKey: boolean; keyPage: string } | null>(null);
  const load = useCallback(() => api.sgdbStatus().then(setStatus, () => setStatus(null)), []);
  useEffect(() => {
    load();
  }, [load]);
  if (!status) return null;
  return (
    <section className="panel" id="settings-sgdb">
      <div className="panel-head">
        <Icon name="library" />
        <h3>{st.sgdbTitle}</h3>
        <Hint text={st.sgdbOn} />
        {status.hasKey && <Badge tone="ok">{st.sgdbSet}</Badge>}
      </div>
      {status.hasKey ? (
        <div className="row">
          <Button
            small
            kind="ghost"
            icon="trash"
            onClick={async () => {
              try {
                await api.sgdbClearKey();
                ui.toast(msg().settings.sgdbCleared);
                await load();
              } catch (e) {
                ui.toast(errorText(e), "bad");
              }
            }}
          >
            {st.sgdbClear}
          </Button>
        </div>
      ) : (
        <SgdbKeyForm keyPage={status.keyPage} onSaved={load} />
      )}
    </section>
  );
}

/** Interface language; applies right away and is shared with the tray, the Steam wrapper and the Steam plugin. */
function LanguagePanel() {
  const ui = useUi();
  const { t, pref, setPref } = useI18n();
  const change = async (p: LangPref) => {
    try {
      await api.setLanguage(p);
      setPref(p);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };
  return (
    <section className="panel form" id="settings-language">
      <div className="panel-head">
        <Icon name="settings" />
        <h3>{t.settings.language}</h3>
      </div>
      <label>
        <span>{t.settings.languageLabel}</span>
        <select className="input select" value={pref} onChange={(e) => change(e.target.value as LangPref)}>
          <option value="system">{t.settings.languageSystem}</option>
          {LANGS.map((l) => (
            <option key={l.id} value={l.id}>
              {l.label}
            </option>
          ))}
        </select>
      </label>
    </section>
  );
}
