// Big screen: Settings, as RecompLauncher's TV mode lays them out: one list
// in groups (each row its name, its value, and a switch, a choice or an arrow),
// with the highlighted one large on the right: what it does and what it is
// set to. Everything a device needs is here (the cloud, the device, accounts,
// language, notifications, recently deleted, the big screen, Steam, the
// Switch, updates, a report); the desktop view keeps the finer settings.
import { Fragment, useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  api,
  errorText,
  type HandheldInfo,
  type HandheldMode,
  type Overview,
  type Settings as SettingsData,
  type TrashedSnapshot,
} from "../api";
import type { DeviceInfo } from "../bindings/DeviceInfo";
import type { NxStatus } from "../bindings/NxStatus";
import { useCollections } from "../components/Collections";
import { deckyCanInstall, deckyPutIn } from "../components/decky";
import { DeviceChip, When } from "../components/kit";
import { cardsOf, collectionCounts } from "../components/Library";
import { Icon, Spinner, useUi } from "../components/ui";
import { type Looked, type Newer, pluginStep } from "../components/updates";
import { bytes } from "../format";
import { LANGS, type LangPref, msg, useI18n } from "../i18n";
import { DISCORD_URL } from "../links";
import { Accounts } from "./Accounts";
import { CollectionSheets } from "./CollectionSheets";
import { Dialog } from "./Dialog";
import { Keyboard } from "./Keyboard";
import { chooseLayout, chosenLayout, focusFirst, Hints, type Layout, useButtons, useHighlight, useLayout, useSounds } from "./nav";
import { ReportBig } from "./Report";
import { Sheet, useAsk } from "./Sheet";

type Row = {
  key: string;
  label: string;
  /** What it does: said large on the right while it is highlighted. */
  help?: string;
  /** What it is set to, under its name and on the right. */
  value?: string;
  icon?: string;
  /** A switch: on or off. */
  toggle?: boolean;
  on?: boolean;
  /** A choice of a few, the one now lit (A goes to the next). */
  seg?: string[];
  segAt?: number;
  /** Opens a page of its own. */
  go?: boolean;
  danger?: boolean;
  disabled?: boolean;
  onPress: () => void;
};
type Group = { title: string; rows: Row[] };
type Page = null | "accounts" | "devices" | "trash";

const MODES: HandheldMode[] = ["auto", "on", "off"];
const LAYOUTS: Array<Layout | null> = [null, "xbox", "playstation", "nintendo", "deck"];

export function SettingsPage({
  overview,
  onSection,
  onLibrary,
  onDesktop,
  onChanged,
  onCloud,
  onGuide,
  newer,
  look,
  onUpdate,
}: {
  overview: Overview;
  onSection: (d: number) => void;
  onLibrary: () => void;
  onDesktop: () => void;
  onChanged: () => Promise<void>;
  onCloud: () => void;
  onGuide: () => void;
  newer: Newer;
  look: () => Promise<Looked>;
  /** Ask about what is newer (Updates.tsx). */
  onUpdate: () => void;
}) {
  const { t, pref, setPref } = useI18n();
  const h = t.handheld;
  const ui = useUi();
  const { ask, dialog } = useAsk();
  const [info, setInfo] = useState<HandheldInfo | null>(null);
  const [settings, setSettings] = useState<SettingsData | null>(null);
  const [nx, setNx] = useState<NxStatus | null>(null);
  const [devices, setDevices] = useState<DeviceInfo[] | null>(null);
  const [page, setPage] = useState<Page>(null);
  const [naming, setNaming] = useState(false);
  const [langs, setLangs] = useState(false);
  const [reporting, setReporting] = useState(false);
  const [pairing, setPairing] = useState(false);
  // The collections' sheets, over the list.
  const [shelves, setShelves] = useState(false);
  const cols = useCollections(overview, onChanged);
  const counts = useMemo(() => collectionCounts(cardsOf(cols.overview)), [cols.overview]);
  const [sounds, setSounds] = useSounds();
  const shown = useLayout();
  const [layoutChoice, setLayoutChoice] = useState<Layout | null>(chosenLayout());
  const [looking, setLooking] = useState(false);
  // Something newer is known as the page opens: its row comes first, where the dot at 「设置」 leads. Found here, it stays where it is.
  const plugin = pluginStep(newer);
  const news = !!newer.app || !!plugin;
  const [newsFirst] = useState(news);
  // The Discord community: its QR code, to open on a phone.
  const [community, setCommunity] = useState<string | null>(null);

  const load = useCallback(() => {
    api.handheldInfo().then(setInfo, () => undefined);
    api.settings().then(setSettings, () => undefined);
    api.nxStatus().then(setNx, () => setNx(null));
    if (overview.cloud.kind !== "none") api.devices().then(setDevices, () => setDevices([]));
  }, [overview.cloud.kind]);
  useEffect(load, [load, newer.decky]);
  useEffect(() => {
    const id = requestAnimationFrame(focusFirst);
    return () => cancelAnimationFrame(id);
  }, [page]);
  // The highlighted row's name and help, large on the right.
  const focused = useHighlight("data-row");
  useButtons(page ? { b: () => setPage(null) } : { b: onLibrary, lb: () => onSection(-1), rb: () => onSection(1) });

  const run = async (f: () => Promise<void>) => {
    try {
      await f();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };
  const save = (patch: Parameters<typeof api.saveSettings>[0]) =>
    run(async () => {
      await api.saveSettings(patch);
      setSettings((s) => (s ? ({ ...s, ...patch } as SettingsData) : s));
    });
  const rename = (name: string) =>
    run(async () => {
      setNaming(false);
      if (!name.trim() || name.trim() === overview.deviceName) return;
      await api.renameDevice(overview.deviceId, name.trim());
      await onChanged();
    });
  const pause = () =>
    run(async () => {
      await api.setSyncPaused(!overview.paused);
      await onChanged();
    });
  const setMode = (m: HandheldMode) =>
    run(async () => {
      await api.setHandheldMode(m);
      load();
    });
  const pickLayout = (l: Layout | null) => {
    chooseLayout(l);
    setLayoutChoice(l);
  };
  const setLang = (p: LangPref) =>
    run(async () => {
      setLangs(false);
      await api.setLanguage(p);
      setPref(p);
    });
  const here = useRef(false);
  useEffect(() => {
    here.current = true;
    return () => void (here.current = false);
  }, []);
  const lookNow = async () => {
    if (looking) return;
    setLooking(true);
    const r = await look();
    // Gone on to another page: what there is is asked by itself (Updates.tsx).
    if (!here.current) return;
    setLooking(false);
    if (r.newer.app || pluginStep(r.newer)) onUpdate();
    else if (r.error) ui.toast(r.error, "bad");
    else if (r.current) ui.toast(msg().settings.upToDate(r.current));
  };
  const openCommunity = () =>
    run(async () => {
      setCommunity(await api.qrSvg(DISCORD_URL));
    });
  const addToSteam = () =>
    run(async () => {
      if (!(await ask({ title: h.steamAdd, text: h.steamAddConfirm, confirm: h.steamAdd }))) return;
      const accounts = await api.steamAccounts();
      if (!accounts.selected) return ui.toast(msg().handheld.steamNone, "bad");
      await api.steamAddLudonimbus(accounts.selected, true);
      ui.toast(msg().handheld.steamAdded, "ok");
      load();
    });
  // Linux: the Decky plugin (Decky Loader or DroidDeck's Decky takes it straight in, else a terminal asks for the password) and the background service.
  const deckyInstall = () =>
    run(async () => {
      if (info?.decky) await deckyPutIn(info.decky, ui);
      load();
    });
  const deckySave = () =>
    run(async () => {
      const p = await api.deckySaveZip();
      ui.note(info?.decky?.droiddeck ? msg().handheld.deckySavedDroid(p) : msg().handheld.deckySaved(p));
    });
  const serviceOn = () =>
    run(async () => {
      if (await api.serviceInstall()) ui.toast(msg().handheld.serviceStarted);
      else ui.note(msg().handheld.serviceLinger, "info");
      load();
    });
  // The Switch app (Atmosphère homebrew) over the local network: on, and a code to pair one.
  const nxToggle = () => run(async () => setNx(await api.nxSetEnabled(!nx?.enabled)));
  const nxPair = () =>
    run(async () => {
      setNx(await api.nxStartPairing());
      setPairing(true);
    });
  const nxStopPairing = () =>
    run(async () => {
      setPairing(false);
      setNx(await api.nxCancelPairing());
    });

  const { library, favorite, list } = cols.view;
  const inSteam = [library, ...(overview.cloud.kind !== "none" ? [favorite, ...list] : [])].filter((x) => x.steam).length;
  const langLabel = pref === "system" ? t.settings.languageSystem : (LANGS.find((l) => l.id === pref)?.label ?? pref);
  const mode = info?.mode ?? "auto";
  const others = (devices ?? []).filter((d) => d.id !== overview.deviceId);

  const updateRow: Row = news
    ? {
        key: "update",
        label: newer.app ? h.updateTo(newer.app.version ?? "") : t.app.updatePlugin,
        icon: "download",
        value: newer.app ? `Ludonimbus ${newer.app.current}` : `${plugin!.from} → ${plugin!.to}`,
        help: newer.app ? (newer.app.byHand ?? h.updateReady(newer.app.version ?? "")) : undefined,
        onPress: onUpdate,
      }
    : {
        key: "update",
        label: h.checkUpdate,
        icon: "download",
        value: looking ? h.looking : settings ? `Ludonimbus ${settings.version}` : undefined,
        help: h.updateHelp,
        onPress: () => void lookNow(),
      };
  const groups: Group[] = [
    ...(news && newsFirst ? [{ title: h.newer, rows: [updateRow] }] : []),
    {
      title: h.setGroups.cloud,
      rows: [
        {
          key: "cloud",
          label: h.cloud,
          icon: "cloud",
          value: overview.cloud.kind === "none" ? h.noCloud : (overview.cloud.label ?? undefined),
          help: overview.cloud.kind === "none" ? h.noCloudText : h.cloudHelp,
          go: true,
          onPress: onCloud,
        },
        { key: "name", label: h.deviceName, icon: "devices", value: overview.deviceName, help: t.devices.renameHint, onPress: () => setNaming(true) },
        { key: "pause", label: h.pause, icon: "sync", toggle: true, on: !!overview.paused, help: t.library.pausedHint, onPress: () => void pause() },
        ...(overview.cloud.kind !== "none"
          ? [{ key: "devices", label: t.settings.sections.devices, icon: "devices", value: devices ? h.deviceCount(devices.length) : undefined, help: t.settings.devicesHint, go: true, onPress: () => setPage("devices") }]
          : []),
      ],
    },
    {
      title: h.setGroups.accounts,
      rows: [{ key: "accounts", label: t.settings.sections.accounts, icon: "trophy", help: h.accountsHelp, go: true, onPress: () => setPage("accounts") }],
    },
    {
      title: h.setGroups.general,
      rows: [
        { key: "lang", label: t.settings.languageLabel, icon: "settings", value: langLabel, help: t.settings.language, onPress: () => setLangs(true) },
        ...(settings
          ? [
              { key: "syncnew", label: t.settings.syncNew, icon: "sync" as const, toggle: true, on: !settings.independentSaves, help: t.settings.syncNewHint, onPress: () => void save({ independentSaves: !settings.independentSaves }) },
              { key: "crosssync", label: t.settings.crossSync, icon: "link" as const, toggle: true, on: settings.crossSync, help: t.settings.crossSyncHint, onPress: () => void save({ crossSync: !settings.crossSync }) },
              {
                key: "notify",
                label: t.policy.notifySetting,
                icon: "info",
                toggle: true,
                on: settings.cloudNewerNotifications,
                help: t.policy.notifySettingHint,
                onPress: () => void save({ cloudNewerNotifications: !settings.cloudNewerNotifications }),
              },
            ]
          : []),
        // Linux: where a running game's saves can be read without getting in its way.
        ...(settings?.backupWhilePlaying != null
          ? [
              {
                key: "playing",
                label: t.policy.playingSetting,
                icon: "cloud" as const,
                toggle: true,
                on: settings.backupWhilePlaying,
                help: t.policy.playingSettingHint,
                onPress: () => void save({ backupWhilePlaying: !settings.backupWhilePlaying }),
              },
            ]
          : []),
        ...(settings?.autostart != null
          ? [{ key: "autostart", label: t.settings.autostart, icon: "play", toggle: true, on: settings.autostart, help: t.settings.autostartHint, onPress: () => void save({ autostart: !settings.autostart }) }]
          : []),
        ...(overview.cloud.kind !== "none" ? [{ key: "trash", label: t.trash.title, icon: "trash", help: t.trash.hint, go: true, onPress: () => setPage("trash") }] : []),
      ],
    },
    {
      title: h.setGroups.screen,
      rows: [
        {
          key: "mode",
          label: h.promptsTitle,
          icon: "devices",
          seg: MODES.map((m) => h.modesShort[m]),
          segAt: MODES.indexOf(mode),
          value: h.modes[mode],
          help: h.promptsText,
          onPress: () => void setMode(MODES[(MODES.indexOf(mode) + 1) % MODES.length]),
        },
        {
          key: "layout",
          label: h.layout,
          icon: "sliders",
          seg: LAYOUTS.map((l) => h.layoutsShort[l ?? "auto"]),
          segAt: LAYOUTS.indexOf(layoutChoice),
          value: layoutChoice ? h.layouts[layoutChoice] : `${h.layouts.auto} · ${h.layouts[shown]}`,
          help: h.layoutHelp,
          onPress: () => pickLayout(LAYOUTS[(LAYOUTS.indexOf(layoutChoice) + 1) % LAYOUTS.length]),
        },
        { key: "sounds", label: h.sounds, icon: "activity", toggle: true, on: sounds, help: h.soundsHelp, onPress: () => setSounds(!sounds) },
      ],
    },
    {
      title: "Steam",
      rows: [
        {
          key: "steam",
          label: h.steamTitle,
          icon: "steam",
          value: info ? (info.inSteam?.stale ? h.steamStale : info.inSteam ? h.steamIn : h.steamNot) : undefined,
          help: info?.inSteam?.stale ? h.steamStaleHint : h.steamHelp,
          disabled: !!info?.inSteam && !info.inSteam.stale,
          onPress: () => void addToSteam(),
        },
        ...(settings && overview.steamFound
          ? [
              {
                key: "steamauto",
                label: t.steamUse.autoNew,
                icon: "archive" as const,
                toggle: true,
                on: settings.steamAutoBackup,
                help: t.steamUse.autoNewHint,
                onPress: () => void save({ steamAutoBackup: !settings.steamAutoBackup }),
              },
            ]
          : []),
        ...(overview.steamFound || overview.cloud.kind !== "none"
          ? [
              {
                key: "collections",
                label: t.collections.menu,
                icon: "bookmark" as const,
                value: overview.steamFound ? h.collections.inSteam(inSteam) : undefined,
                help: h.collections.help,
                go: true,
                onPress: () => setShelves(true),
              },
            ]
          : []),
        ...(info?.decky
          ? [
              {
                key: "decky",
                label: h.deckyTitle,
                icon: "download",
                value: info.decky.installed != null ? (info.decky.current ? h.deckyIn : h.deckyOld) : info.decky.loader ? h.deckyNot : h.deckyNoLoader,
                help: info.decky.droiddeck && !info.decky.loader ? h.deckyDroidLoader : h.guide.deckyWhy,
                disabled: !deckyCanInstall(info.decky) || info.decky.current,
                onPress: () => void deckyInstall(),
              },
              { key: "deckyzip", label: h.deckySave, icon: "archive", help: info.decky.droiddeck ? h.deckyHintDroid : h.deckyHint, onPress: () => void deckySave() },
            ]
          : []),
        ...(info?.service.systemd
          ? [
              {
                key: "service",
                label: h.serviceTitle,
                icon: "activity",
                value: info.service.running ? h.serviceRunning : info.service.installed ? h.serviceStopped : h.serviceOff,
                help: h.serviceHint,
                disabled: info.service.running,
                onPress: () => void serviceOn(),
              },
            ]
          : []),
      ],
    },
    ...(nx
      ? [
          {
            title: t.nx.title,
            rows: [
              { key: "nx", label: t.nx.allow, icon: "devices", toggle: true, on: nx.enabled, value: nx.enabled ? (nx.running ? t.nx.on : t.nx.notRunning) : undefined, help: t.nx.intro, onPress: () => void nxToggle() },
              ...(nx.enabled ? [{ key: "nxpair", label: t.nx.pair, icon: "plus", value: h.switchCount(nx.devices.length), help: t.nx.firewall, onPress: () => void nxPair() }] : []),
            ],
          },
        ]
      : []),
    {
      title: h.setGroups.about,
      rows: [
        ...(news && newsFirst ? [] : [updateRow]),
        { key: "community", label: h.community, icon: "chat", value: DISCORD_URL.replace(/^https?:\/\//, ""), help: h.communityHelp, onPress: () => void openCommunity() },
        { key: "report", label: t.settings.feedback, icon: "flag", help: t.report.privacy, onPress: () => setReporting(true) },
        { key: "guide", label: h.guide.again, icon: "sparkles", help: h.guideHelp, onPress: onGuide },
        { key: "desktop", label: h.toDesktop, icon: "devices", help: h.desktopHelp, onPress: onDesktop },
        { key: "quit", label: h.quit, icon: "x", help: h.quitHelp, onPress: () => void api.quitHandheld().then(onDesktop) },
      ],
    },
  ];
  const all = groups.flatMap((g) => g.rows.map((r) => ({ group: g.title, row: r })));
  const hot = all.find((x) => x.row.key === focused) ?? all[0];

  if (page === "accounts")
    return (
      <Sub title={t.settings.sections.accounts}>
        <Accounts onChanged={() => void onChanged()} />
      </Sub>
    );
  if (page === "devices") return <Devices overview={overview} devices={devices} others={others} ask={ask} dialog={dialog} onChanged={async () => (load(), await onChanged())} />;
  if (page === "trash") return <Trash overview={overview} ask={ask} dialog={dialog} onChanged={onChanged} />;

  return (
    <>
      <main className="hh-main hh-set">
        <div className="hh-setwrap">
          <div className="hh-setlist">
            {groups.map((g) => (
              <Fragment key={g.title}>
                <h3 className="hh-lh">{g.title}</h3>
                {g.rows.map((r) => (
                  <button key={r.key} data-nav data-row={r.key} className={`hh-item${r.danger ? " danger" : ""}`} disabled={r.disabled} onClick={r.onPress}>
                    {r.icon && <Icon name={r.icon} size={22} />}
                    <span className="k">
                      {r.label}
                      {r.value && !r.seg && <small>{r.value}</small>}
                    </span>
                    {r.toggle ? (
                      <span className={`hh-switch${r.on ? " on" : ""}`} role="switch" aria-checked={!!r.on} />
                    ) : r.seg ? (
                      <span className="hh-seg">
                        {r.seg.map((s, i) => (
                          <span key={s} className={i === r.segAt ? "on" : ""}>
                            {s}
                          </span>
                        ))}
                      </span>
                    ) : r.go ? (
                      <Icon name="chevron" size={22} />
                    ) : null}
                  </button>
                ))}
              </Fragment>
            ))}
          </div>
          <aside className="hh-setpanel" aria-live="polite">
            {hot && (
              <>
                <span className="k">{hot.group}</span>
                <h3>{hot.row.label}</h3>
                {(hot.row.value || hot.row.toggle) && (
                  <div className="val">
                    <b>{hot.row.toggle ? (hot.row.on ? h.on : h.off) : hot.row.value}</b>
                  </div>
                )}
                {hot.row.help && <p>{hot.row.help}</p>}
              </>
            )}
          </aside>
        </div>
      </main>
      <Hints
        items={[
          ["a", h.change],
          ["b", h.back],
        ]}
      />
      {naming && <Keyboard title={h.deviceName} value={overview.deviceName} onChange={() => undefined} onDone={(v) => void rename(v)} onCancel={() => setNaming(false)} />}
      {langs && (
        <Sheet
          title={t.settings.languageLabel}
          onClose={() => setLangs(false)}
          items={[{ id: "system" as LangPref, label: t.settings.languageSystem }, ...LANGS.map((l) => ({ id: l.id as LangPref, label: l.label }))].map((l) => ({
            label: l.label,
            on: pref === l.id,
            onPress: () => void setLang(l.id),
          }))}
        />
      )}
      {shelves && <CollectionSheets cols={cols} counts={counts} onClose={() => setShelves(false)} />}
      {reporting && <ReportBig kind="feedback" gameKey={null} onClose={() => setReporting(false)} />}
      {community && (
        <Dialog
          title={h.community}
          onClose={() => setCommunity(null)}
          buttons={[
            { b: "a", label: h.communityOpen, onPress: () => void api.openPath(DISCORD_URL).catch((e) => ui.toast(errorText(e), "bad")) },
            { b: "b", label: h.back, onPress: () => setCommunity(null) },
          ]}
        >
          <img className="hh-qr" src={`data:image/svg+xml;charset=utf-8,${encodeURIComponent(community)}`} alt={DISCORD_URL} />
          <p className="muted">{DISCORD_URL.replace(/^https?:\/\//, "")}</p>
        </Dialog>
      )}
      {pairing && nx?.pairingCode && (
        <Dialog title={t.nx.codeTitle} onClose={() => void nxStopPairing()} buttons={[{ b: "b", label: h.cancel, onPress: () => void nxStopPairing() }]}>
          <p className="hh-code">{nx.pairingCode}</p>
          <p className="muted">{t.nx.codeText}</p>
          {nx.address && (
            <p className="muted">
              {t.nx.address}: {nx.address}:{nx.port}
            </p>
          )}
        </Dialog>
      )}
      {dialog}
    </>
  );
}

/** A page under Settings: its own title, B goes back to the list. */
function Sub({ title, children }: { title: string; children: React.ReactNode }) {
  const h = useI18n().t.handheld;
  return (
    <>
      <main className="hh-main hh-settings">
        <h2 className="hh-sub-title">{title}</h2>
        {children}
      </main>
      <Hints items={[["a", h.select], ["b", h.back]]} />
    </>
  );
}

/** The devices on this cloud (Settings → 设备): renaming this one, removing another's record. */
function Devices({
  overview,
  devices,
  others,
  ask,
  dialog,
  onChanged,
}: {
  overview: Overview;
  devices: DeviceInfo[] | null;
  others: DeviceInfo[];
  ask: ReturnType<typeof useAsk>["ask"];
  dialog: React.ReactNode;
  onChanged: () => Promise<void>;
}) {
  const t = useI18n().t;
  const d = t.devices;
  const ui = useUi();
  const remove = async (dev: DeviceInfo) => {
    if (!(await ask({ title: d.removeTitle(dev.name), text: d.removeText, confirm: d.remove }))) return;
    try {
      await api.deleteDevice(dev.id);
      ui.toast(d.removed(dev.name), "ok");
      await onChanged();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };
  return (
    <Sub title={t.settings.sections.devices}>
      {!devices && <Spinner />}
      <div className="hh-list">
        <div className="hh-list-row hh-static">
          <DeviceChip name={overview.deviceName} kind={overview.deviceKind} here />
          <span className="muted">{d.thisDevice}</span>
        </div>
        {others.map((dev) => (
          <button key={dev.id} data-nav className="hh-list-row" onClick={() => void remove(dev)}>
            <DeviceChip name={dev.name} kind={dev.kind} />
            <span className="hh-grow muted">
              {dev.os} · {dev.appVersion} · <When at={dev.lastSeen} />
            </span>
            <span className="muted">{d.remove}</span>
          </button>
        ))}
      </div>
      {dialog}
    </Sub>
  );
}

/** 最近删除 (the desktop's RecentlyDeleted): saves deleted in the last 30 days, and games deleted from the library. */
function Trash({ overview, ask, dialog, onChanged }: { overview: Overview; ask: ReturnType<typeof useAsk>["ask"]; dialog: React.ReactNode; onChanged: () => Promise<void> }) {
  const t = useI18n().t;
  const r = t.trash;
  const h = t.handheld;
  const ui = useUi();
  const [list, setList] = useState<Array<{ key: string; name: string; item: TrashedSnapshot }> | null>(null);
  const [picked, setPicked] = useState<{ key: string; name: string; item: TrashedSnapshot } | null>(null);
  const gone = useMemo(() => {
    const byFamily = new Map<string, { name: string; keys: string[] }>();
    for (const v of overview.deleted) {
      const g = byFamily.get(v.family);
      if (g) g.keys.push(v.key);
      else byFamily.set(v.family, { name: v.name, keys: [v.key] });
    }
    return [...byFamily.values()];
  }, [overview.deleted]);
  const load = useCallback(async () => {
    const all = await Promise.all(
      overview.games.map((g) =>
        api.deletedSnapshots(g.key).then(
          (items) => items.map((item) => ({ key: g.key, name: g.name, item })),
          () => [],
        ),
      ),
    );
    setList(all.flat().sort((a, b) => b.item.deletedAt.localeCompare(a.item.deletedAt)));
  }, [overview.games]);
  useEffect(() => {
    void load();
  }, [load]);
  const act = async (f: () => Promise<unknown>, said: string) => {
    try {
      await f();
      ui.toast(said, "ok");
      setPicked(null);
      await load();
      await onChanged();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };
  return (
    <Sub title={r.title}>
      <p className="muted">{r.hint}</p>
      {gone.length > 0 && (
        <>
          <h3>{r.games}</h3>
          <div className="hh-list">
            {gone.map((g) => (
              <button key={g.keys.join()} data-nav className="hh-list-row" onClick={() => void act(() => api.restoreCloudGames(g.keys), msg().trash.gameRestored(g.name))}>
                <Icon name="restore" size={22} />
                <span className="hh-grow">{g.name}</span>
                <span className="muted">{r.restoreGame}</span>
              </button>
            ))}
          </div>
        </>
      )}
      <h3>{r.savesHead}</h3>
      {!list && <Spinner />}
      {list?.length === 0 && <p className="muted">{r.empty}</p>}
      <div className="hh-list">
        {list?.map((e) => (
          <button key={`${e.key}/${e.item.snapshot.id}`} data-nav className="hh-list-row" onClick={() => setPicked(e)}>
            <span className="hh-grow">
              <b>{e.name}</b> · <When at={e.item.snapshot.createdAt} />
            </span>
            <span className="muted">
              {bytes(e.item.snapshot.totalSize)} · <When at={e.item.deletedAt} />
            </span>
          </button>
        ))}
      </div>
      {picked && (
        <Dialog
          title={picked.name}
          onClose={() => setPicked(null)}
          buttons={[
            { b: "a", label: r.restore, onPress: () => void act(() => api.restoreDeletedSnapshot(picked.key, picked.item.snapshot.id), msg().trash.restored) },
            {
              b: "x",
              label: r.purge,
              onPress: async () => {
                if (await ask({ title: r.purge, text: r.purgeConfirm, confirm: r.purge })) void act(() => api.purgeDeletedSnapshot(picked.key, picked.item.snapshot.id), msg().trash.purged);
              },
            },
            { b: "b", label: h.cancel, onPress: () => setPicked(null) },
          ]}
        >
          <p className="muted">
            <When at={picked.item.snapshot.createdAt} /> · {picked.item.snapshot.deviceName} · {bytes(picked.item.snapshot.totalSize)}
          </p>
        </Dialog>
      )}
      {dialog}
    </Sub>
  );
}
