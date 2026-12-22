import { useEffect, useMemo, useRef, useState } from "react";
import { achievementsApi } from "../achievementsApi";
import { api, errorText, GameView, LocalFile, Outcome, Overview, SaveCandidate, SaveSources, seenOf, StatusReport, SteamCloudShown, SteamPlaytimeGap } from "../api";
import { bytes, dateTime, duration, healthText, outcomeText, playtimeTip } from "../format";
import { msg, useT } from "../i18n";
import { pcgwSaves } from "../links";
import { sceneIs } from "../scene";
import { detectedGroup, groupBySource } from "../source";
import { steamRule } from "../steamCloudBack";
import { notBackedUp, steamCloudKeeps, syncRuleOf, syncRuleText } from "../syncRule";
import { AddToSteam } from "./AddToSteam";
import { ArtPicker } from "./ArtPicker";
import { GameBackupPanel } from "./GameBackup";
import { PlatformFolders } from "./PlatformFolders";
import { statusOf } from "./Library";
import { DeviceChip, Pill, PlatformMark, Stat, When } from "./kit";
import { PlaytimePanel } from "./PlaytimePanel";
import { SaveCandidates } from "./SaveFinder";
import { Alert, Badge, Button, Drawer, IconButton, focusAnchor, Hint, Icon, Menu, type MenuItem, Modal, PathLink, samePath, Skeleton, Spinner, Toggle, useUi } from "./ui";
import { ReportDialog } from "./ReportDialog";
import { Screenshots } from "./Screenshots";
import { Saves, useSnapshotList } from "./Saves";
import { familyOf, UndoRow, useVersions, VersionSwitch, variantLabel } from "./SaveLibrary";
import { Progress } from "./Progress";
import { SavePlaces } from "./SavePlaces";
import { TakeOverDialog } from "./SteamCloud";
import { withSteamClosed } from "./steamAction";
import { SteamGamePanel, useSteamUse } from "./SteamGames";
import { SyncRow, useGameSync } from "./SyncRow";
import { GameAchievements } from "./Achievements";
import { useSaveActions } from "./saveActions";
import { withActivity } from "../activity";

type Tab = "versions" | "files" | "config" | "screenshots" | "achievements";

/** Xbox app games start through this; their own programs are protected. */
const XBOX_HELPER = /gamelaunchhelper\.exe$/i;
const XBOX_DIR = /[\\/](XboxGames|WindowsApps|ModifiableWindowsApps)[\\/]/i;

/**
 * Steam changes need Steam closed unless the Steam plugin makes them live:
 * tried as they are, then, when the backend says Steam runs (by its code,
 * {@link withSteamClosed}), asked once and done with Steam closed (the
 * backend closes and reopens it). `okText` is said when it worked.
 */
function useSteamAction(onChanged: () => Promise<void>) {
  const ui = useUi();
  return async (f: (closeSteam: boolean) => Promise<void>, okText: string) => {
    try {
      if ((await withSteamClosed(ui, f)) === null) return;
      ui.toast(okText);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
    await onChanged();
  };
}

export function GameDetail({
  game,
  overview,
  check,
  checking,
  backLabel,
  setup,
  onBack,
  onOpen,
  onConvert,
  onChanged,
  onRemoved,
}: {
  game: GameView;
  overview: Overview;
  check?: StatusReport;
  checking: boolean;
  backLabel?: string;
  /** Opened from the 「游戏」 page: on how the game is set up (the 设置 tab), not on its saves. */
  setup?: boolean;
  onBack: () => void;
  /** Open another game's page (another version of this game). */
  onOpen: (key: string) => void;
  /** Open 「存档转换」 on this game, to bring the progress of another version (its `SyncVersion.id`) into it. */
  onConvert: (other: string) => void;
  onChanged: () => Promise<void>;
  onRemoved: () => Promise<void>;
}) {
  const ui = useUi();
  const t = useT();
  const g = t.game;
  const [tab, setTab] = useState<Tab>(
    setup || sceneIs("game-settings", "game-files") ? "config" : sceneIs("game-screenshots") ? "screenshots" : sceneIs("game-achievements") ? "achievements" : "versions",
  );
  // Docs screenshots: open on the game files card, the Steam and location cards, or the tabs.
  useEffect(() => {
    const target = sceneIs("game-files")
      ? () => document.getElementById("game-backup")
      : sceneIs("game-steam-settings")
        ? () => document.querySelector(".detail-body .cards2")
        : sceneIs("game-screenshots", "game-achievements", "versions", "save-sources")
        ? () => document.querySelector(".detail-body .tabs")
        : null;
    if (!target) return;
    setTimeout(() => {
      const el = target();
      if (!el) return;
      el.scrollIntoView({ block: "start" });
      // Leave room for the sticky action bar above the content.
      let p = el.parentElement;
      while (p && !(p.scrollHeight > p.clientHeight && getComputedStyle(p).overflowY !== "visible")) p = p.parentElement;
      (p ?? document.scrollingElement)?.scrollBy(0, -110);
    }, 600);
  }, []);
  const [versionsKey, setVersionsKey] = useState(0);
  const list = useSnapshotList(game.key, versionsKey, overview.cloud.kind === "none");
  // The other sources of this game's saves (another version, a device that keeps its own…):
  // the Saves tab's groups, and the hint row when one of them has newer progress. Read again
  // whenever the saves changed; the page works without.
  const [sources, setSources] = useState<SaveSources | null>(null);
  const [newerGone, setNewerGone] = useState(false);
  useEffect(() => {
    if (overview.cloud.kind === "none") return setSources(null);
    let live = true;
    api.saveSources(game.key).then(
      (s) => live && setSources(s),
      () => live && setSources(null),
    );
    setNewerGone(false);
    return () => void (live = false);
  }, [game.key, versionsKey, overview.cloud.kind]);
  // Steam zeroed or lost the shortcut's playtime: offered to put back. Read again after a session (versionsKey) or a restore.
  const [steamGap, setSteamGap] = useState<SteamPlaytimeGap | null>(null);
  const [gapTick, setGapTick] = useState(0);
  useEffect(() => {
    if (!game.steam) return setSteamGap(null);
    let live = true;
    api.steamPlaytimeGap(game.key).then(
      (gap) => live && setSteamGap(gap),
      () => live && setSteamGap(null),
    );
    return () => void (live = false);
  }, [game.key, game.steam?.appid, game.running, versionsKey, gapTick]);
  // Steam shows the shortcut's achievements through the plugin, from Ludonimbus's record: with a source linked, 「恢复成就」 reads them again.
  const [achLinked, setAchLinked] = useState(false);
  useEffect(() => {
    if (!game.steam) return setAchLinked(false);
    let live = true;
    achievementsApi.view(game.key).then(
      (v) => live && setAchLinked(!!v.source),
      () => live && setAchLinked(false),
    );
    return () => void (live = false);
  }, [game.key, game.steam?.appid]);
  const restoreAchievements = async () => {
    try {
      const v = await achievementsApi.refresh(game.key);
      ui.toast(msg().game.steamAchievements.restored(v.unlocked, v.total), "ok");
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };
  const [heroFailed, setHeroFailed] = useState(false);
  const [logoFailed, setLogoFailed] = useState(false);
  const [dialog, setDialog] = useState<"art" | "steam" | "takeover" | "playtime" | null>(sceneIs("art-picker") ? "art" : sceneIs("playtime-panel") ? "playtime" : null);
  useEffect(() => setHeroFailed(false), [game.art.hero]);
  useEffect(() => setLogoFailed(false), [game.art.logo]);

  const xboxProtected = !!game.exe && XBOX_DIR.test(game.exe) && !XBOX_HELPER.test(game.exe);
  const switchToXboxHelper = async () => {
    const content = game.exe?.match(/^(.*?[\\/]Content)[\\/]/i)?.[1];
    try {
      if (!content) throw new Error(msg().game.noContent);
      await api.setGameExe(game.key, `${content}\\gamelaunchhelper.exe`);
      ui.toast(msg().game.switchedHelper);
      await onChanged();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const after = async (o?: Outcome) => {
    // What actually happened: written, uploaded, waiting, left in the cloud (and why), or turned back because the saves changed.
    if (o) ui.toast(outcomeText(o, game.name), o.kind === "conflict" || o.kind === "changed" ? "warn" : o.kind === "offline" || o.kind === "queued" || o.kind === "skipped" ? "info" : "ok");
    setVersionsKey((k) => k + 1);
    // Looked at again: after "changed", the cards show what is so now.
    await onChanged();
  };

  const run = async <T,>(f: () => Promise<T>, done?: (v: T) => Promise<void> | void) => {
    try {
      const v = await f();
      await done?.(v);
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  /** While it runs, the bar at the top of the window and this game's card say so. */
  const working = <T,>(label: string, f: () => Promise<T>) => withActivity(label, { detail: game.name, keys: [game.key] }, f);
  const syncNow = () => run(() => working(t.hub.activity.syncing, () => api.sync(game.key)), after);
  /** The cloud's saves have no place on this device (`game.unplaced`): the folder picked becomes theirs here, for this device only, and they come down. */
  const placeSaves = async () => {
    const dir = await api.pickFolder(g.unplaced.pickTitle, game.install);
    if (!dir) return;
    await run(() => api.placeSavesHere(game.key, dir), syncNow);
  };
  /** A side picked from the cards: it carries what they showed, and is done only while that holds. */
  const choose = (side: "local" | "cloud") =>
    run(() => working(side === "cloud" ? t.hub.activity.syncing : t.hub.activity.uploading, () => api.sync(game.key, side, seenOf(check))), after);

  /** Warnings that matter for writing the cloud's saves here: said in the question before it is done. */
  const writeNotes = (tooNew?: string | null) =>
    [
      game.xboxContainers ? t.saves.xboxNote : "",
      tooNew ? t.saves.tooNew(tooNew) : "",
      steamCloudKeeps(game) ? t.steamCloud.restoreNote : "",
    ].filter(Boolean);
  const confirmWrite = async (title: string, notes: string[]) =>
    notes.length === 0 ||
    (await ui.confirm({
      title,
      text: (
        <>
          {notes.map((n) => (
            <p key={n} className="caption warn">
              <Icon name="warn" size={14} />
              {n}
            </p>
          ))}
          <p className="caption">
            <Icon name="shield" size={14} />
            {t.kit.keptFirst}
          </p>
        </>
      ),
      confirm: title,
    }));

  /** The cloud's saves (the version on the card) replace the ones here; what matters for that write is read first. */
  const takeCloud = async () => {
    if (!(await confirmWrite(g.useCloud, writeNotes(check?.tooNew)))) return;
    await choose("cloud");
  };

  /**
   * 「同步」: the cloud has newer saves of this game's own line, which a game
   * that doesn't start through Steam doesn't take by itself. The version
   * shown is taken, whatever the game would do by itself; into the Xbox
   * app's containers, from a newer game, or past Steam Cloud only once the
   * user has read what that means.
   */
  const takeNewer = async () => {
    if (!(await confirmWrite(t.policy.take, writeNotes(check?.tooNew)))) return;
    await choose("cloud");
  };
  // Saves missing here (deleted, or on a drive that isn't there): taking them back is the way too.
  const newerHere = check?.status === "cloudNewer" || check?.status === "canRestore" || check?.status === "savesMissing";
  // A game Steam installed isn't always synced as its choice says: how it stands with Steam Cloud too, read by its card below (`null` until then).
  const [steamShown, setSteamShown] = useState<SteamCloudShown | null>(null);
  const rule = syncRuleOf(game, overview.paused, steamShown);
  const steamSays = rule === "paused" || !steamShown ? null : steamRule(steamShown);
  const ruleText = steamSays ?? syncRuleText(rule);
  // A Steam game set to 「不备份」: Ludonimbus keeps nothing of it now; the main button backs it up again.
  const idle = notBackedUp(game);
  // Without Steam Cloud's choices there is nothing to back up beside: Ludonimbus syncs it again.
  const syncAgain = steamShown?.cloudChoices === false;
  const steamUse = useSteamUse(() => after());
  const backUpAgain = () => steamUse.change({ appid: game.store!.appid, key: game.key, name: game.name, use: "none" }, syncAgain ? "sync" : "backup");

  // 备份 / 打开存档文件夹 / 不再管理: the same actions as the card's menu in the save library.
  const actions = useSaveActions({
    onOpen,
    onChanged: async () => {
      setVersionsKey((k) => k + 1);
      await onChanged();
    },
  });
  // Who the game syncs with, each with a switch (the 「同步」 row). Its other settings (auto-sync, online
  // auto-sync, save folders, splitting it off, linking another version) are in 「更多」.
  const sync = useGameSync({
    overview,
    current: game.key,
    disabled: game.running,
    onChanged: () => after(),
    onOpen,
    onConvert,
    onTakeOver: () => setDialog("takeover"),
  });
  const versions = useVersions({
    overview,
    current: game.key,
    onChanged: () => after(),
    onEditSaves: () => {
      setTab("config");
      setTimeout(() => document.querySelector(".detail-body .tabs")?.scrollIntoView({ block: "start" }), 0);
    },
  });
  // A folder opened from here: the user may put other saves in it. Back in this window, the game is looked at again.
  const lookedIn = useRef(false);
  const changedRef = useRef(onChanged);
  changedRef.current = onChanged;
  useEffect(() => {
    const back = () => {
      if (!lookedIn.current) return;
      lookedIn.current = false;
      void changedRef.current();
    };
    window.addEventListener("focus", back);
    return () => window.removeEventListener("focus", back);
  }, []);
  const openFolder = (path: string) => {
    lookedIn.current = true;
    void run(() => api.openPath(path));
  };
  const openSaves = () => {
    lookedIn.current = true;
    actions.openSaves(game);
  };
  /** A backup gets a name; the one offered counts on from the backups there are. */
  const backupNow = () => actions.backup(game, list.data ? list.data.snapshots.filter((s) => s.locked).length : undefined);
  const [reporting, setReporting] = useState(false);
  const moreItems = actions
    .menu(game, check, { page: true })
    .map((it) => {
      if (it.label === t.hub.actions.backup) return { ...it, onClick: backupNow };
      if (it.label === t.hub.actions.openSaves) return { ...it, onClick: openSaves };
      if (it.label === t.hub.actions.stop) return { ...it, onClick: async () => void ((await actions.stopManaging(game)) && (await onRemoved())) };
      return it;
    });
  // 「识别有误…」 before 「不再管理」, as on the card's menu.
  moreItems.splice(moreItems.length - 1, 0, { label: t.report.misdetected, icon: "flag", onClick: () => setReporting(true) });
  // Before 「识别有误…」: how it syncs, then 「关联其他版本…」.
  const syncMore: MenuItem[] = [...sync.few, ...versions.items, { label: t.savelib.link, icon: "link", onClick: versions.openLink }];
  syncMore[0] = { ...syncMore[0], divider: true };
  moreItems.splice(moreItems.length - 2, 0, ...syncMore);

  const steamAction = useSteamAction(onChanged);
  /** A new name to show here and in Steam (the name it is matched by stays: GameEntry::title). */
  const renameInSteam = async () => {
    const r = msg().game.steamRename;
    const name = await ui.prompt({ title: r.title, text: r.text, value: game.name, confirm: r.confirm });
    if (!name?.trim() || name.trim() === game.name) return;
    try {
      await api.updateGame(game.key, { name: name.trim() });
    } catch (e) {
      ui.toast(errorText(e), "bad");
      return;
    }
    await steamAction((close) => api.steamRename(game.key, close).then(() => undefined), r.done);
  };

  const removeFromSteam = async () => {
    // Easy to add again: asked at the button, not in a dialog.
    const ok = await ui.confirm({
      title: g.removeSteamTitle,
      text: g.removeSteamText,
      confirm: t.steamPlugin.remove,
      danger: true,
      anchor: focusAnchor(),
    });
    if (!ok) return;
    await steamAction((close) => api.steamRemoveGame(game.key, close), msg().game.removedSteam);
  };

  /** The emulator it runs in. */
  const emulator = game.source.kind === "emulator" ? game.source.name : null;
  /** Quick scan: near the old location; in the stores, or with its emulator, when there is none yet. */
  const findExe = async () => {
    try {
      const found = await api.relocateAuto(game.key);
      if (!found) {
        ui.toast(emulator && !game.playable ? msg().game.notFoundEmulator(emulator) : game.exe ? msg().game.notFoundMoved : msg().game.notFoundAnywhere, "info");
        return;
      }
      // An emulator that is where it was, with the game file that was missing.
      const onlyFile = samePath(found.exe, game.exe);
      if (onlyFile && !found.file) {
        ui.toast(msg().game.alreadyHere, "info");
        return;
      }
      const ok = await ui.confirm({
        title: onlyFile ? g.foundFileTitle : game.exe ? g.foundNewTitle : g.foundTitle,
        text: onlyFile ? (
          <>
            <p>{g.foundFile(game.name)}</p>
            <code className="path">{found.file}</code>
          </>
        ) : emulator && (!game.exe || found.file) ? (
          <>
            <p>{g.foundIn(game.name, emulator)}</p>
            <code className="path">{found.exe}</code>
            {found.file && <code className="path">{found.file}</code>}
            <p className="muted">{found.file || game.args ? g.foundExeHint : g.foundNoFile(emulator)}</p>
          </>
        ) : game.exe ? (
          <>
            <p>{g.foundNear}</p>
            <code className="path">{found.exe}</code>
            <p className="muted">{g.foundNearHint}</p>
          </>
        ) : (
          <>
            <p>{g.foundExe(game.name)}</p>
            <code className="path">{found.exe}</code>
            <p className="muted">{g.foundExeHint}</p>
          </>
        ),
        confirm: g.useLocation,
      });
      if (!ok) return;
      await api.setGameExe(game.key, found.exe, found.file);
      ui.toast(msg().game.locationUpdated);
      await onChanged();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const pickExe = async () => {
    try {
      const picked = await api.pickExe(game.exe ?? game.install);
      if (!picked) return;
      await api.setGameExe(game.key, picked);
      ui.toast(msg().game.locationUpdated);
      await onChanged();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  const health = healthText(game.health);
  // Which version of the game this page is about: said on its Steam card and in what it adds to Steam.
  const family = familyOf(overview, game.key);
  const me = family.find((m) => m.key === game.key);
  const versionLabel = me ? variantLabel(me) : "";
  const several = family.length > 1;
  const steamTone = !game.steam ? "off" : game.health.state === "ok" ? "ok" : game.health.state === "disabled" ? "off" : health.tone === "bad" ? "bad" : "warn";
  /** Start it from Steam: its shortcut goes through Ludonimbus, which syncs before and after. */
  const startFromSteam = async () => {
    try {
      await api.launchGame(game.key);
      ui.toast(msg().handheld.starting(game.name), "info");
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };
  const repairShortcut = () => steamAction((close) => api.steamRepair(game.key, close), msg().game.repaired);
  const restoreSteamTime = async () => {
    if (!steamGap) return;
    await steamAction((close) => api.steamPlaytimeRestore(game.key, close).then(() => undefined), g.steamPlaytime.restored(duration(steamGap.expectedMinutes * 60)));
    setGapTick((n) => n + 1);
  };
  /** The Steam card's menu: what is needed now and then (what each does is behind its "?"). */
  const steamMore: MenuItem[] = [];
  if (game.steam) {
    // Broken: repairing it is the card's button.
    if (!health.fixable) steamMore.push({ label: g.repairShortcut, icon: "wrench", hint: g.repairShortcutTitle, onClick: repairShortcut });
    if (steamGap)
      steamMore.push({
        label: g.steamPlaytime.restoreButton,
        icon: "clock",
        hint: g.steamPlaytime.hint(duration(steamGap.steamMinutes * 60), duration(steamGap.expectedMinutes * 60)),
        disabled: game.running,
        onClick: restoreSteamTime,
      });
    if (achLinked) steamMore.push({ label: g.steamAchievements.button, icon: "trophy", hint: g.steamAchievements.title, onClick: restoreAchievements });
    if (game.steam.created) steamMore.push({ label: g.removeSteam, icon: "trash", danger: true, divider: steamMore.length > 0, onClick: removeFromSteam });
  }
  const status = statusOf(game, check, checking);
  const conflict = check?.status === "conflict" || !!game.conflict;
  const hero = game.art.hero && !heroFailed ? game.art.hero : null;

  return (
    <div className="detail">
      <div className={`hero${hero ? "" : game.art.cover ? " hero-plain" : " hero-none"}`} style={!hero && game.art.cover ? { backgroundImage: `url(${game.art.cover})` } : undefined}>
        {hero && <img className="hero-img" src={hero} alt="" onError={() => setHeroFailed(true)} />}
        <div className="hero-shade" />
        <button className="back" onClick={onBack}>
          <Icon name="back" /> {backLabel ?? t.library.title}
        </button>
        <button className="hero-edit" onClick={() => setDialog("art")}>
          <Icon name="edit" size={14} /> {g.changeArt}
        </button>
        <div className="hero-title">
          {game.art.logo && !logoFailed ? (
            <img className="logo" src={game.art.logo} alt={game.name} onError={() => setLogoFailed(true)} />
          ) : (
            <h1 title={game.name}>{game.name}</h1>
          )}
          <span className={`hero-rule rule-${rule}`} title={t.syncRule.title}>
            <Icon name={rule === "none" || steamSays?.nobody ? "cloud-off" : "sync"} size={14} />
            {ruleText.text}
            <Hint text={ruleText.hint} />
          </span>
        </div>
      </div>

      {/* The game's versions: the lit one is this page; another opens with a click. */}
      <VersionSwitch overview={overview} current={game.key} onOpen={onOpen} fresh={versions.fresh} adding={versions.adding} onAdd={versions.add} />

      <div className="actionbar">
        {/* One word for it everywhere: 同步. Another device's update is taken (its saves missing here: restored from the cloud); otherwise it looks both ways. Uploading needs no button: it happens by itself. A Steam game set to 「不备份」 has nothing to sync: its one button about backups turns backing up on again (no named backup beside it: Ludonimbus leaves the game alone until then). */}
        {idle ? (
          <Button kind="primary" icon={syncAgain ? "sync" : "upload"} onClick={backUpAgain} disabled={steamUse.busy !== null} title={syncAgain ? t.steamUse.syncNoCloudTitle : t.steamUse.backupTitle}>
            {syncAgain ? t.steamUse.sync : t.steamUse.backupAgain}
          </Button>
        ) : newerHere ? (
          <Button kind="primary" icon={check?.status === "cloudNewer" ? "sync" : "download"} onClick={takeNewer} disabled={game.running || conflict} busyText={g.syncing} title={t.policy.takeTitle}>
            {check?.status === "cloudNewer" ? t.policy.take : t.savelib.addTitle}
          </Button>
        ) : (
          <Button kind={conflict ? "secondary" : "primary"} icon="sync" onClick={() => syncNow()} disabled={game.running || conflict} busyText={g.syncing} title={t.hub.actions.syncTitle}>
            {g.syncNow}
          </Button>
        )}
        {!idle && (
          <Button icon="bookmark" onClick={backupNow} disabled={game.running || check?.localFiles === 0} title={g.backupTitle}>
            {g.backup}
          </Button>
        )}
        <button className="icon-btn icon-btn-lg" onClick={openSaves} title={g.openSaves} aria-label={g.openSaves}>
          <Icon name="folder" />
        </button>
        <Menu title={t.saves.more} items={moreItems} className="icon-btn icon-btn-lg" />
        {reporting && <ReportDialog kind="misdetected" gameKey={game.key} onClose={() => setReporting(false)} />}
        <div className="actionbar-status">
          {checking ? <Spinner /> : <Pill tone={status.tone}>{status.label}</Pill>}
          {check?.incomplete && (
            <span className="status-note">
              <Pill tone="warn">{g.incomplete}</Pill>
              <Hint text={g.incompleteHint} />
            </span>
          )}
          {newerHere && check?.head ? (
            // What is newer in the cloud: which device, when.
            <span className="facts">
              <DeviceChip name={check.head.deviceName} />
              <When at={check.head.createdAt} />
            </span>
          ) : (
            <span className="facts" title={t.kit.lastSync}>
              <Icon name="cloud" size={14} />
              <When at={game.lastSyncAt} />
              {game.lastSyncedDevice && <DeviceChip name={game.lastSyncedDevice} here={game.lastSyncedDevice === overview.deviceName} />}
            </span>
          )}
          {check && (
            <Stat icon="file" title={t.kit.localSaves(check.localFiles, bytes(check.localSize))}>
              {bytes(check.localSize)}
            </Stat>
          )}
          {/* Where the time comes from, and the fixes when it's counted wrongly or missed: the playtime panel. */}
          <button type="button" className="stat stat-btn" title={game.playtime.totalSecs > 0 ? playtimeTip(game.playtime) : g.playtimeOpen} onClick={() => setDialog("playtime")}>
            <Icon name="clock" size={14} />
            {game.playtime.totalSecs > 0 ? duration(game.playtime.totalSecs) : g.playtimeNone}
          </button>
        </div>
      </div>

      <div className="detail-body">
        {check?.tooNew && check.status === "cloudNewer" && (
          <Alert tone="info" icon="warn" hint={g.tooNewHint}>
            {g.tooNew(check.tooNew)}
          </Alert>
        )}
        {check?.message && check.status !== "conflict" && <Alert tone={check.status === "offline" ? "info" : "bad"}>{check.message}</Alert>}
        {game.unplaced && (
          <Alert
            tone="warn"
            icon="folder"
            hint={g.unplaced.hint(game.unplaced.device, game.unplaced.there ?? game.unplaced.folder)}
            action={
              <Button small kind="primary" icon="folder" onClick={placeSaves} disabled={game.running}>
                {g.unplaced.choose}
              </Button>
            }
          >
            {g.unplaced.short(game.unplaced.files)}
          </Alert>
        )}
        {game.lastError && !game.unplaced && check?.status !== "offline" && <Alert tone="bad">{g.lastError(game.lastError)}</Alert>}
        {game.pending > 0 && (
          <Alert tone="info" icon="cloud">
            {g.pending(game.pending)}
          </Alert>
        )}
        {game.steam && (health.tone === "warn" || health.tone === "bad") && (
          <Alert
            tone="warn"
            icon="steam"
            action={
              health.fixable ? (
                <Button small kind="primary" icon="check" onClick={repairShortcut}>
                  {g.repair}
                </Button>
              ) : undefined
            }
          >
            {health.text}
          </Alert>
        )}
        {steamGap && (
          <Alert
            tone="warn"
            icon="clock"
            hint={g.steamPlaytime.hint(duration(steamGap.steamMinutes * 60), duration(steamGap.expectedMinutes * 60))}
            action={
              <Button
                small
                kind="primary"
                icon="restore"
                disabled={game.running}
                onClick={restoreSteamTime}
              >
                {g.steamPlaytime.restore}
              </Button>
            }
          >
            {g.steamPlaytime.short(duration((steamGap.expectedMinutes - steamGap.steamMinutes) * 60))}
          </Alert>
        )}
        {!game.playable && (
          <Alert
            tone="info"
            icon="locate"
            hint={g.notHere.hint}
            action={
              <Button small onClick={findExe}>
                {g.findAuto}
              </Button>
            }
          >
            <b>{!game.exe ? g.notHere.noExe : !game.exeExists ? g.notHere.moved : g.notHere.noFile}</b>
          </Alert>
        )}

        <Progress
          game={game}
          overview={overview}
          check={check}
          data={list.data}
          sources={sources}
          newerGone={newerGone}
          onDismissNewer={() => setNewerGone(true)}
          onTakeCloud={takeCloud}
          onUseLocal={() => choose("local")}
          onTakeNewer={takeNewer}
          onDone={() => after()}
        />

        <SyncRow sync={sync} />
        {versions.dialog}
        <UndoRow game={game} onChanged={() => after()} />

        {/* What is used most, right under the bar: where its saves are and where it is itself (one row), then starting it from Steam (which syncs it). Said for the version this page is about. */}
        <div className="cards2">
          {/* Where its saves are and where it is itself: a click on a path opens it. */}
          <SavePlaces game={game} stamp={`${check?.localHash ?? ""}|${game.ownSaves.join("|")}|${game.exe ?? ""}`} onOpen={openFolder} onChanged={onChanged} />
          <section className="panel">
            <div className="panel-head">
              <Icon name="locate" />
              <h3>{g.location}</h3>
              {game.exe && game.exeExists && XBOX_HELPER.test(game.exe) && <Hint text={g.xboxHelper} />}
            </div>
            {/* As a save folder is shown: the path (a click opens it), then how it is and what can be done. */}
            <div className="place">
              {!game.exe ? (
                <p className="muted">{g.noExe}</p>
              ) : game.exeExists ? (
                <PathLink path={game.exe} onOpen={() => run(() => api.openPath(game.exe!))} />
              ) : (
                <code className="path">{game.exe}</code>
              )}
              <div className="place-foot">
                {game.exe &&
                  (game.exeExists ? (
                    <span className="place-note ok">
                      <Icon name="check" size={14} />
                      {g.ok}
                    </span>
                  ) : (
                    <>
                      <Badge tone="warn">{g.missing}</Badge>
                      <Hint text={g.movedHint} />
                    </>
                  ))}
                <span className="grow" />
                <IconButton icon="search" title={g.findAuto} onClick={findExe} />
                <Button small icon={game.exe ? "edit" : "folder"} onClick={pickExe}>
                  {game.exe ? g.savePlaces.change : g.pickExe}
                </Button>
              </div>
            </div>
            {xboxProtected && game.exeExists && (
              <div className="row">
                <span className="health health-warn">{g.xboxProtectedShort}</span>
                <Hint text={g.xboxProtected} />
                <Button small kind="primary" icon="check" onClick={switchToXboxHelper}>
                  {g.useHelper}
                </Button>
              </div>
            )}
            {!emulator && (!game.exe || !game.exeExists) && (
              <PlatformFolders
                onPick={async (exe) => {
                  try {
                    await api.setGameExe(game.key, exe);
                    ui.toast(msg().game.locationSet);
                    await onChanged();
                  } catch (e) {
                    ui.toast(errorText(e), "bad");
                  }
                }}
              />
            )}
          </section>
          {game.store ? (
            <SteamGamePanel game={game} changes={versionsKey} onChanged={() => after()} onShown={setSteamShown} />
          ) : (
            <section className={`panel steam-card${game.steam?.enabled ? " on" : ""}`}>
              <div className="panel-head">
                <Icon name="steam" />
                <h3>{g.steamTitle}</h3>
                {game.steam && <Hint text={g.steamHint} />}
                <span className="grow" />
                {game.steam && (
                  <Toggle
                    checked={game.steam.enabled}
                    onChange={(v) =>
                      steamAction(
                        (close) => api.steamSetEnabled(game.key, v, close),
                        v ? msg().game.steamOn : msg().game.steamOff,
                      )
                    }
                  />
                )}
              </div>
              {/* What starting it from Steam does now, in one line with its mark; then what can be done about it. */}
              {game.steam ? (
                <>
                  <p className={`steam-state ${steamTone}`}>
                    <Icon name={steamTone === "ok" ? "check" : steamTone === "off" ? "info" : "warn"} size={15} />
                    {game.health.state === "ok" ? g.steamStateOn : game.health.state === "disabled" ? g.steamStateOff : health.text}
                  </p>
                  {!overview.steamRunning && game.steam.name != null && game.steam.name !== game.steam.wanted && (
                    <p className="steam-state warn">
                      <Icon name="warn" size={15} />
                      {g.steamNameStale(game.steam.name)}
                      <Button small onClick={() => steamAction((close) => api.steamRename(game.key, close).then(() => undefined), g.steamRename.done)}>
                        {g.steamRename.update}
                      </Button>
                    </p>
                  )}
                  {/* What Steam has (which version, under what name, one fact a row), and beside it one button with words: start it, or repair it when it is broken. The rest is in the menu. */}
                  <div className="card-foot">
                    <dl className="card-rows">
                      {several && me && (
                        <div className="card-row">
                          <dt>{g.steamIsVersion}</dt>
                          <dd>
                            <PlatformMark mark={{ label: versionLabel, logo: me.source.logo }} />
                          </dd>
                        </div>
                      )}
                      <div className="card-row">
                        <dt>{g.steamNamedLabel}</dt>
                        <dd>
                          <span className="steam-name" title={game.steam.wanted}>
                            {game.steam.wanted}
                          </span>
                        </dd>
                        <button type="button" className="icon-btn" title={g.steamRename.button} aria-label={g.steamRename.button} onClick={() => void renameInSteam()}>
                          <Icon name="edit" size={15} />
                        </button>
                      </div>
                    </dl>
                    <span className="grow" />
                    {game.health.state === "ok" ? (
                      <Button small icon="play" onClick={startFromSteam} disabled={game.running} title={g.startFromSteamTitle}>
                        {g.startFromSteam}
                      </Button>
                    ) : (
                      health.fixable && (
                        <Button kind="primary" small icon="wrench" title={g.repairShortcutTitle} onClick={repairShortcut}>
                          {g.repairShortcut}
                        </Button>
                      )
                    )}
                    <Menu title={g.steamMore} items={steamMore} />
                  </div>
                </>
              ) : game.health.state === "noSteam" ? (
                <p className="steam-state off">
                  <Icon name="info" size={15} />
                  {health.text}
                </p>
              ) : (
                <>
                  {/* Another version of the game is in Steam: said with its mark, a click away. */}
                  {family
                    .filter((m) => m.key !== game.key && (m.game?.steam || m.game?.store))
                    .map((m) => (
                      <p key={m.key} className="steam-state other">
                        <Icon name="steam" size={15} />
                        <span className="muted">{g.steamOtherVersion}</span>
                        <PlatformMark mark={{ label: variantLabel(m), logo: m.source.logo }} strong />
                        <Button small kind="ghost" onClick={() => onOpen(m.key)}>
                          {g.openThatVersion}
                        </Button>
                      </p>
                    ))}
                  <p className="steam-state off">
                    <Icon name="info" size={15} />
                    {game.exe && game.exeExists ? g.addSteamHint : g.addSteamNeedsExe}
                  </p>
                  <div className="card-foot">
                    <Button small kind="primary" icon="steam" onClick={() => setDialog("steam")} disabled={!game.exe || !game.exeExists}>
                      {several ? g.addSteamVersion(versionLabel) : g.addSteam}
                    </Button>
                  </div>
                </>
              )}
            </section>
          )}

        </div>

        <div className="tabs" role="tablist">
          <button type="button" role="tab" aria-selected={tab === "versions"} className={tab === "versions" ? "on" : ""} onClick={() => setTab("versions")}>
            <Icon name="cloud" size={15} />
            {g.tabVersions}
            {list.data && list.data.snapshots.length > 0 && <span className="tab-count">{list.data.snapshots.length}</span>}
          </button>
          <button type="button" role="tab" aria-selected={tab === "screenshots"} className={tab === "screenshots" ? "on" : ""} onClick={() => setTab("screenshots")}>
            <Icon name="image" size={15} />
            {g.tabScreenshots}
          </button>
          <button type="button" role="tab" aria-selected={tab === "achievements"} className={tab === "achievements" ? "on" : ""} onClick={() => setTab("achievements")}>
            <Icon name="trophy" size={15} />
            {t.achievements.tab}
          </button>
          <button type="button" role="tab" aria-selected={tab === "files"} className={tab === "files" ? "on" : ""} onClick={() => setTab("files")}>
            <Icon name="folder" size={15} />
            {g.tabFiles}
          </button>
          <button type="button" role="tab" aria-selected={tab === "config"} className={tab === "config" ? "on" : ""} onClick={() => setTab("config")}>
            <Icon name="settings" size={15} />
            {g.tabConfig}
          </button>
        </div>

        {tab === "versions" && (
          <Saves
            key={versionsKey}
            game={game}
            overview={overview}
            disabled={game.running}
            sources={sources}
            list={list}
            localHash={check?.localHash}
            onChanged={() => after()}
            onApplied={async (k) => onOpen(k)}
          />
        )}
        {tab === "files" && <Files game={game} />}
        {tab === "screenshots" && <Screenshots game={game} deviceId={overview.deviceId} />}
        {tab === "config" && (
          <>
            <GameBackupPanel game={game} onChanged={onChanged} />

            <Config game={game} allGames={overview.games} onChanged={onChanged} onRemoved={onRemoved} />
          </>
        )}
        {tab === "achievements" && <GameAchievements gameKey={game.key} />}
      </div>

      {dialog === "playtime" && <PlaytimePanel gameKey={game.key} onClose={() => setDialog(null)} onChanged={() => void onChanged()} />}
      {dialog === "art" && (
        // A Drawer: each pick applies at once, and the page beside it shows the new artwork.
        <Drawer title={g.artTitle(game.name)} onClose={() => setDialog(null)} width={640}>
          <ArtPicker gameKey={game.key} name={game.name} current={game.art} deviceName={overview.deviceName} sgdb={game.artGame} onApplied={onChanged} />
        </Drawer>
      )}
      {steamUse.dialog}
      {dialog === "takeover" && (
        <TakeOverDialog
          game={game}
          onClose={() => {
            // It may have stopped halfway: Steam Cloud off, the game not synced yet.
            setDialog(null);
            void after();
          }}
          onDone={async () => {
            setDialog(null);
            await after();
          }}
        />
      )}
      {dialog === "steam" && (
        <Modal title={g.addSteamTitle(several ? g.withVersion(game.name, versionLabel) : game.name)} onClose={() => setDialog(null)}>
          <AddToSteam
            games={[{ key: game.key, name: several ? g.withVersion(game.name, versionLabel) : game.name }]}
            onCancel={() => setDialog(null)}
            onDone={async () => {
              setDialog(null);
              await onChanged();
            }}
          />
        </Modal>
      )}
    </div>
  );
}

function Files({ game }: { game: GameView }) {
  const ui = useUi();
  const t = useT();
  const [data, setData] = useState<{ files: LocalFile[]; roots: Record<string, string>; gameFile: string | null } | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    api.localFiles(game.key).then(setData, (e) => setError(errorText(e)));
  }, [game.key]);
  if (error) return <Alert tone="bad">{error}</Alert>;
  if (!data) return <Skeleton kind="line" count={5} />;
  const gameFile = data.gameFile;
  return (
    <div className="panel">
      <div className="roots">
        {gameFile && (
          <div className="root-row">
            <code>{t.game.gameFile}</code>
            <button className="link" onClick={() => api.openPath(gameFile).catch((e) => ui.toast(errorText(e), "bad"))}>
              {gameFile}
            </button>
          </div>
        )}
        {Object.entries(data.roots).map(([k, v]) => (
          <div key={k} className="root-row">
            <code>{`{${k}}`}</code>
            <button className="link" onClick={() => api.openPath(v).catch((e) => ui.toast(errorText(e), "bad"))}>
              {v}
            </button>
          </div>
        ))}
      </div>
      {data.files.length === 0 ? (
        <p className="muted">{t.game.noFiles}</p>
      ) : (
        <table className="files">
          <thead>
            <tr>
              <th>{t.game.colFile}</th>
              <th>{t.game.colSize}</th>
              <th>{t.game.colModified}</th>
            </tr>
          </thead>
          <tbody>
            {data.files.map((f) => (
              <tr key={f.logical}>
                <td>
                  <code>{f.logical}</code>
                </td>
                <td>{bytes(f.size)}</td>
                <td>{f.mtime ? dateTime(f.mtime) : "—"}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </div>
  );
}

/** The save-location line that keeps Ludusavi's locations beside the user's own (`spec::LUDUSAVI`). */
const LUDUSAVI_LINE = "{ludusavi}";

function Config({
  game,
  allGames,
  onChanged,
  onRemoved,
}: {
  game: GameView;
  allGames: GameView[];
  onChanged: () => Promise<void>;
  onRemoved: () => Promise<void>;
}) {
  const ui = useUi();
  const t = useT();
  const c = t.game.config;
  const [name, setName] = useState(game.name);
  const [source, setSource] = useState(game.source.label ?? "");
  // Suggestions: the groups already in the library (emulators, the user's own…).
  const sourceNames = useMemo(() => groupBySource(allGames).groups.map((e) => e.group.label), [allGames]);
  // The game's own list ({ludusavi} included), which replaces the rule's or Ludusavi's locations.
  const [saves, setSaves] = useState(game.customSaves ? game.ownSaves.join("\n") : "");
  // Empty means the locations in Ludusavi's database (not a rule's).
  const fromLudusavi = !game.adapter && !!game.ludusaviTitle;
  const [exclude, setExclude] = useState(game.exclude.join("\n"));
  const [waitFor, setWaitFor] = useState(game.waitFor.join("\n"));
  const [args, setArgs] = useState(game.args);

  const lines = (s: string) => s.split("\n").map((l) => l.trim()).filter(Boolean);

  const steamAction = useSteamAction(onChanged);
  const save = async () => {
    try {
      await api.updateGame(game.key, { name, saves: lines(saves), exclude: lines(exclude), waitFor: lines(waitFor), args, source });
      ui.toast(msg().game.config.saved);
      await onChanged();
    } catch (e) {
      ui.toast(errorText(e), "bad");
      return;
    }
    // Renamed: Steam's shortcut follows (asked first when Steam must close for it).
    if (game.steam && name.trim() && name.trim() !== game.name) {
      await steamAction((close) => api.steamRename(game.key, close).then(() => undefined), msg().game.steamRename.done);
    }
  };

  const [scanning, setScanning] = useState(false);
  /** Adds `items` to a list; an empty one starts as what it means (`empty`). */
  const append = (set: (f: (s: string) => string) => void, items: string[], empty: string[] = []) =>
    set((s) => {
      const have = lines(s).length ? lines(s) : empty;
      const add = items.filter((i) => !have.some((h) => h.toLowerCase() === i.toLowerCase()));
      return [...have, ...add].join("\n");
    });
  // Adding a folder keeps what the list stood for: Ludusavi's locations stay, as {ludusavi}.
  const appendSaves = (items: string[]) => append(setSaves, items, fromLudusavi ? [LUDUSAVI_LINE] : []);

  const addFolder = async () => {
    const dir = await api.pickFolder(msg().saveFinder.pickTitle, game.install);
    if (!dir) return;
    appendSaves([await api.folderToPattern(dir, game.exe)]);
  };

  const excludeFolder = async () => {
    const dir = await api.pickFolder(msg().game.config.excludePickTitle, game.install);
    if (!dir) return;
    append(setExclude, [await api.folderToPattern(dir, game.exe)]);
  };

  const pickProcess = async () => {
    const exe = await api.pickExe(game.exe ?? game.install);
    const name = exe?.split(/[\\/]/).pop();
    if (name) append(setWaitFor, [name]);
  };

  // 「不再管理」: no save file is deleted, the cloud keeps everything (saveActions.tsx asks first, at the button).
  const { stopManaging } = useSaveActions({ onOpen: () => undefined, onChanged: async () => undefined });
  const remove = async () => {
    if (await stopManaging(game)) await onRemoved();
  };

  return (
    <>
      <div className="panel form">
        <label>
          <span>
            {t.saveFinder.name} <Hint text={game.title && game.title !== game.name ? c.nameMatched(game.title) : c.nameHint} />
          </span>
          <input className="input" value={name} onChange={(e) => setName(e.target.value)} />
        </label>
        <label>
          <span>{t.source.field}</span>
          <div className="field-stack">
            <input
              className="input"
              list="source-names"
              value={source}
              placeholder={t.source.auto(detectedGroup(game).label)}
              onChange={(e) => setSource(e.target.value)}
            />
            <datalist id="source-names">
              {sourceNames.map((n) => (
                <option key={n} value={n} />
              ))}
            </datalist>
            <Hint text={t.source.fieldHint} />
          </div>
        </label>
        {/* A game Steam installed: its panel's choice says who syncs it (turned off here, nobody would, #327). */}
        {!game.store && (
          <label>
            <span>
              {c.autoSync} <Hint text={c.autoSyncHint} />
            </span>
            <div className="row">
              <Toggle
                checked={game.autoSync}
                onChange={(v) =>
                  api.updateGame(game.key, { autoSync: v }).then(onChanged, (e) => ui.toast(errorText(e), "bad"))
                }
              />
            </div>
          </label>
        )}
        <label>
          <span>{c.uploadWhen}</span>
          <div className="row">
            <Toggle
              checked={game.uploadOnGameExit}
              disabled={!game.hasGameProcess}
              onChange={(v) =>
                api.updateGame(game.key, { uploadOnGameExit: v }).then(onChanged, (e) => ui.toast(errorText(e), "bad"))
              }
            />
            <span>{c.uploadOnExit}</span>
            <Hint text={game.hasGameProcess ? c.uploadOnExitHint(game.waitFor.length ? game.waitFor : game.defaultWaitFor) : c.uploadNeedsProcess} />
          </div>
        </label>
        <label>
          <span>
            {c.saves} <Hint text={fromLudusavi ? c.savesHintLudusavi : c.savesHint} />
          </span>
          <div className="field-stack">
            <textarea
              className="input mono"
              rows={3}
              value={saves}
              placeholder={
                fromLudusavi
                  ? c.ludusaviSaves(game.defaultSaves)
                  : game.defaultSaves.length
                    ? c.builtinSaves(game.defaultSaves)
                    : "{install}/save/**"
              }
              onChange={(e) => setSaves(e.target.value)}
            />
            <div className="row">
              <Button small icon="search" onClick={() => setScanning(true)}>
                {c.scanSaves}
              </Button>
              <Button small icon="folder" onClick={addFolder}>
                {c.addFolder}
              </Button>
              <button className="link small" onClick={() => api.openPath(pcgwSaves(game.ludusaviTitle ?? game.name)).catch(() => undefined)}>
                {t.saveFinder.pcgw}
              </button>
            </div>
          </div>
        </label>
        <label>
          <span>
            {c.exclude} <Hint text={c.excludeHint} />
          </span>
          <div className="field-stack">
            <textarea className="input mono" rows={2} value={exclude} placeholder="{install}/save/cache/**" onChange={(e) => setExclude(e.target.value)} />
            <div className="row">
              <Button small icon="folder" onClick={excludeFolder}>
                {c.excludeFolder}
              </Button>
            </div>
          </div>
        </label>
        <label>
          <span>{c.process}</span>
          <div className="field-stack">
            <textarea
              className="input mono"
              rows={2}
              value={waitFor}
              placeholder={game.defaultWaitFor.length ? c.builtinProcess(game.defaultWaitFor) : c.processPlaceholder}
              onChange={(e) => setWaitFor(e.target.value)}
            />
            <div className="row">
              <Button small icon="folder" onClick={pickProcess}>
                {c.pickProcess}
              </Button>
            </div>
          </div>
        </label>
        <label>
          <span>{c.args}</span>
          <input className="input mono" value={args} onChange={(e) => setArgs(e.target.value)} />
        </label>
        <div className="row space">
          <Button kind="primary" onClick={save}>
            {c.save}
          </Button>
          <Button icon="unlink" onClick={remove}>
            {c.remove}
          </Button>
        </div>
        <p className="muted small">{c.gameId(game.key)}</p>
      </div>
      {/* Outside the form: its label grid would squash the candidate rows. */}
      {scanning && <SaveScan game={game} onAdd={appendSaves} onClose={() => setScanning(false)} />}
    </>
  );
}

/** Quick scan for the save folder: likely folders to tick and add. */
function SaveScan({ game, onAdd, onClose }: { game: GameView; onAdd: (patterns: string[]) => void; onClose: () => void }) {
  const ui = useUi();
  const t = useT();
  const c = t.game.config;
  const [list, setList] = useState<SaveCandidate[] | null>(null);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  useEffect(() => {
    api.saveSuggest(game.name, game.exe, game.install).then(setList, (e) => {
      ui.toast(errorText(e), "bad");
      setList([]);
    });
  }, [game.key]);

  const toggle = (s: SaveCandidate) => {
    const next = new Set(picked);
    if (!next.delete(s.path)) next.add(s.path);
    setPicked(next);
  };

  const add = async () => {
    try {
      onAdd(await Promise.all([...picked].map((p) => list?.find((c) => c.path === p)?.pattern ?? api.folderToPattern(p, game.exe))));
      onClose();
    } catch (e) {
      ui.toast(errorText(e), "bad");
    }
  };

  return (
    <Modal
      title={c.scanTitle}
      onClose={onClose}
      wide
      footer={
        <>
          <Button kind="ghost" onClick={onClose}>
            {t.common.cancel}
          </Button>
          <Button kind="primary" icon="plus" onClick={add} disabled={picked.size === 0}>
            {c.scanAdd(picked.size)}
          </Button>
        </>
      }
    >
      <div className="finder">
        <p className="muted small">{c.scanText}</p>
        {!list ? <Spinner /> : list.length === 0 ? <p className="muted">{c.scanNone}</p> : <SaveCandidates list={list} isPicked={(p) => picked.has(p)} onToggle={toggle} />}
      </div>
    </Modal>
  );
}
