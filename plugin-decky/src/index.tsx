// Ludonimbus in Steam Deck Game Mode (Decky Loader, docs/archive/plan-platforms.md
// §2.2, docs/steam-plugin.md). The quick access menu shows:
//   - the game that's running (or was last started), with its cover: its
//     cloud save status, sync now, the conflict choice, taking saves back
//     when they're missing here, keeping the saves as they are now
//     (「保留这一份」), newer saves from another version of the game, the
//     saves in the cloud with "make current", and handing a game Steam
//     installed (backup only) to Ludonimbus (hands.ts);
//   - every game of the library with its status: sync now or take back per
//     game, the conflict choice for any game, and sync everything;
//   - a game that isn't in the library: adding it (API 11), synced or
//     backed up;
//   - syncing a game before launch from now on, with Steam open (API 12): a
//     shortcut at once, a game Steam installed once it has ended;
//   - backing up a game while it runs (API 12), also before the device sleeps
//     (sleep.ts);
//   - what came of something pressed here, and what there is to do (API 12),
//     in a dialog, or in a notification while a game is played (say.tsx);
//   - pausing syncing on this device, and going on;
//   - when Ludonimbus doesn't answer: starting its background service;
//   - where Ludonimbus isn't installed, downloading and installing it; and
//     opening it while no cloud is connected (setup.tsx).
// What it shows is read again when the app says something changed (a
// long poll, `GET /v1/changes`, API 6); an older app is asked every few
// seconds instead. Everything works with the controller.
import { callable, definePlugin, useQuickAccessVisible as apiQuickAccessVisible } from "@decky/api";
import { ButtonItem, ConfirmModal, PanelSection, PanelSectionRow, Router, staticClasses, useQuickAccessVisible as uiQuickAccessVisible } from "@decky/ui";
import { useCallback, useEffect, useRef, useState } from "react";
import { FaCloud } from "react-icons/fa";
import { type Notice, SteamHands } from "./hands";
import { ask, lines, type Message, openPanel, runningApps, say, usePanelOpen } from "./say";
import { NoCloud, Setup, installing, useInstall, watchInstall, whyNot } from "./setup";
import { beforeSleep } from "./sleep";

type Reply<T> = { ok: boolean; status: number; body: T & { error?: string } };
const request = callable<[method: string, path: string], Reply<any>>("request");
type Started = { ok: boolean; already?: boolean; error?: "notInstalled" | "failed" | "noAnswer"; detail?: string };
const startService = callable<[], Started>("start_service");
/** What main.py knows while nothing answers. `installed`: the app is on this device; `installs`: it can be installed from here. */
export interface About {
  version: string;
  installed: boolean;
  droiddeck: boolean;
  installs: boolean;
}
const about = callable<[], About>("about");

/** Tell the user something, in a dialog or a notification (say.tsx). */
const tell = (m: Message) => say(m, text);

/** A notice of the app's. With two saves to choose from, the choice is one press away. */
const notify = (n: Notice) => tell({ title: n.title, text: n.text, act: n.kind === "conflict" ? { label: text().choose, run: () => void chooseFor(n.key) } : undefined });

/** Steam's Steam Cloud switches and launch options, for Ludonimbus (API 5), what Steam runs and what to tell in Steam (API 12). */
const hands = new SteamHands(request, runningApps, notify);

/** Whether the quick access menu is open (older loaders: @decky/ui's copy). */
const useQuickAccessVisible: () => boolean = apiQuickAccessVisible ?? uiQuickAccessVisible ?? (() => true);

/** An app older than API 6 has no change feed: it is asked this often. */
const POLL_MS = 5000;
/** Ludonimbus doesn't answer: looked at again this often. */
const RETRY_MS = 3000;

type Phase = "idle" | "syncing" | "preLaunch" | "playing" | "uploading";

interface Backlog {
  state: "uploading" | "waiting";
  versions: number;
  bytes: number;
}

/** API 7: the cloud's version a game's comparison is about: what 「取回」 or "use the cloud's" takes. */
interface CloudHead {
  id?: string;
  deviceName: string;
  createdAt: string;
  totalSize?: number;
  playtime?: number;
}

/** API 7: the saves here as the last check found them. */
interface LocalSaves {
  hash: string;
  files: number;
  size: number;
  at: string | null;
}

/** What a side picked from is: the cloud's version shown and the saves here then (API 7). */
interface Shown {
  key: string;
  name: string;
  cloudHead?: CloudHead | null;
  local?: LocalSaves | null;
  /** What matters for writing the cloud's saves here, said before it is done (API 7). */
  writeNotes?: string[];
  /** Of a conflict, who changed the saves (API 13): `cloud`: only the cloud's newest ones differ; `anew`: the saves here were gone, or left in the cloud, and the game was begun anew. */
  whoChanged?: "both" | "cloud" | "anew" | "unknown" | null;
  /** A conflict asked only because an older Ludonimbus on this device made its saves and didn't say what they went on from (API 13). It may have been updated since. */
  olderApp?: string | null;
}

interface Status extends Shown {
  managed: boolean;
  /** API 11, for a game that isn't in the library: it can be added from here. */
  addable?: boolean;
  /** API 12, for such a game: Steam installed it or it is a shortcut; Steam Cloud keeps its saves. */
  kind?: "store" | "shortcut";
  steamCloud?: boolean;
  /** It starts through Ludonimbus: synced before launch. */
  steamEnabled?: boolean;
  /** API 12: 「同步」 was chosen for it; it waits until the game has ended. */
  wantsSync?: boolean;
  key: string;
  name: string;
  phase: Phase;
  status: string | null;
  lastSyncAt: string | null;
  lastSyncedDevice: string | null;
  conflict: boolean;
  lastError: string | null;
  lang: string;
  /** API 4: a game Steam itself installed: "steam", "backup" or "managed". */
  store?: string | null;
  /** API 4: what is left to do in the background after playing. */
  backlog?: Backlog | null;
  /** API 6: syncing is paused on this device. */
  paused?: boolean;
  apiVersion?: number;
}

/** A game in `GET /v1/games` (API 6; `cloudHead`, `local`: API 7). */
interface Listed extends Shown {
  key: string;
  name: string;
  appid: number | null;
  phase: Phase;
  status: string | null;
  conflict: boolean;
  lastError: string | null;
  lastSyncAt: string | null;
  store: string | null;
  backlog: Backlog | null;
  cover: number | null;
  wide: number | null;
}

interface Library {
  games: Listed[];
  paused: boolean;
  /** API 13: a cloud is connected. */
  cloud?: boolean;
  lang: string;
  apiVersion: number;
}

interface Snapshot {
  id: string;
  createdAt: string;
  deviceName: string;
  trigger: string;
  fileCount: number;
  comment: string;
}

interface Newer {
  key: string;
  name: string;
  label: string;
  snapshot: Snapshot;
}

const TEXT = {
  "zh-CN": {
    gotIt: "知道了",
    openPanel: "打开面板",
    notRunning: "Ludonimbus 没有运行。",
    start: "启动 Ludonimbus",
    starting: "正在启动…",
    plugin: (version: string) => `插件 ${version}`,
    startFailed: {
      notInstalled: "先打开一次 Ludonimbus，再回到这里。",
      failed: (detail: string) => `启动失败：${detail}`,
      noAnswer: (detail: string) => `后台服务启动了，但没有回应（${detail}）。`,
    },
    setup: {
      missing: "这里只是面板，同步存档要靠 Ludonimbus 应用，这台设备上没有安装。",
      get: "下载并安装",
      from: "从 GitHub 下载，约 110 MB",
      download: "正在下载…",
      check: "正在检查签名…",
      install: "正在安装…",
      background: "可以先关掉菜单，装好后会通知你。",
      done: (version: string) => `已安装 Ludonimbus ${version}`,
      failed: {
        offline: (detail) => `连不上 GitHub：${detail}`,
        github: (detail) => `GitHub 上没有拿到：${detail}`,
        noBuild: (detail) => `最新版本还不能从这里安装（${detail}）。`,
        old: (detail) => `最新的正式版（${detail}）比这个插件旧，等新版发布后再安装。`,
        space: (mb) => `空间不够，需要 ${mb} MB。`,
        signature: () => "下载的文件没有通过签名检查，已经删除。",
        droiddeck: () => "DroidDeck 没有回应。也可以在它的「添加应用 → GitHub」里填 Shupian0510/Ludonimbus。",
        start: (detail) => `已经安装，但后台服务没有回应（${detail}）。`,
        failed: (detail) => `没有装上：${detail}`,
      } as Record<string, (detail: string) => string>,
      again: "重试",
      byHand: "怎样自己安装",
      droiddeck: "在 DroidDeck 的「添加应用 → GitHub」里填 Shupian0510/Ludonimbus，装好再回到这里。",
      noCloud: "还没有连接云盘。",
      open: "打开 Ludonimbus",
      opening: "正在打开…",
    },
    noGame: "先启动一个游戏，这里会显示它的云存档。",
    notManaged: "这个游戏不在 Ludonimbus 里。",
    notManagedOld: "这个游戏不在 Ludonimbus 里（在桌面模式里添加）。",
    add: "加入 Ludonimbus",
    adding: "正在加入…",
    added: (name: string) => `已加入「${name}」，退出游戏后自动备份`,
    addedSync: (name: string) => `已加入「${name}」，退出游戏后自动上传`,
    addedBefore: (name: string) => `已加入「${name}」，下次启动前先取回最新的存档`,
    addedWaiting: (name: string) => `已加入「${name}」，退出游戏后改成同步`,
    addTitle: (name: string) => `加入「${name}」`,
    addCloud: "同步：退出游戏后关掉它的 Steam 云存档，之后由 Ludonimbus 在启动前取回最新的存档、退出后上传。\n只备份：Steam 云照常同步，Ludonimbus 另存一份历史。",
    addStore: "启动前取回最新的存档，退出后上传。会改这个游戏在 Steam 里的启动选项。",
    addShortcut: "同步：启动前取回最新的存档，退出后上传。会改这个快捷方式的启动选项。\n只备份：退出后上传，不往游戏里写。",
    addSync: "同步",
    addBackup: "只备份",
    syncError: (why: string) => `没能打开启动前同步：${why}`,
    before: "启动前也同步",
    beforeNote: "启动前先取回最新的存档。会改它在 Steam 里的启动选项。",
    beforeOn: "下次启动前先取回最新的存档",
    waiting: "退出游戏后改成同步。",
    waitingOff: "不改了",
    addElsewhere: "可以在 Ludonimbus 的「添加游戏」里指定存档位置。",
    steamKeeps: "这个游戏的存档由 Steam 云管。",
    backlogUploading: (size: string) => `正在后台上传${size ? `（${size}）` : ""}`,
    backlogWaiting: "没连上，稍后再传",
    backlogQueued: (size: string) => `等待上传${size ? `（${size}）` : ""}`,
    backedUp: "已备份",
    backUpNow: "立即备份",
    backUpNote: "游戏不用退出。",
    backingUp: "正在备份…",
    backUpDone: {
      uploaded: "已上传现在的存档",
      unchanged: "存档没有新的改动",
      writing: "游戏正在写存档，过一会儿再试",
      held: "云端有更新的存档，退出游戏后再选",
      later: "退出游戏后上传",
      offline: "没连上云盘，过一会儿再试",
    } as Record<string, string>,
    syncNow: "立即同步",
    syncAll: "全部同步",
    takeBack: "取回",
    choose: "选一份…",
    syncing: "正在同步…",
    playing: "正在玩",
    conflict: "本机和云端都有新的改动，选一份使用：",
    // Only the cloud's differ, and none are here.
    apart: "云端有几份不同的进度，这台设备没有新的进度。选一份使用：",
    apartNone: "云端有几份不同的进度，这台设备没有存档。取回这一份使用：",
    anew: "本机和云端的存档不一样：这台的存档没了以后，又从头玩过。选一份使用：",
    cantTell: "本机和云端的存档不一样，看不出一份是不是接着另一份玩的。选一份使用：",
    unsure: (device: string) =>
      `本机和云端的存档不一样，选一份使用。「${device}」用旧版本的 Ludonimbus 存过存档，看不出云端这份是不是接着这台设备的进度玩的。「${device}」还没更新的话，请更新。`,
    useCloud: "使用云端存档",
    useLocal: "使用本机存档",
    // The same words as the app's conflict cards.
    cloudSide: (device: string, at: string) => `云端：${device} · ${at}`,
    localSide: (at: string | null, size: string) => `本机：${at ? `${at} · ` : ""}${size}`,
    localNone: "本机：没有存档",
    useCloudNote: "本机现在的存档会先保留，可以撤销",
    useCloudNoneNote: "云端这份会写到本机",
    useLocalNote: "云端那份留在「存档」里，可以再设为当前",
    cancel: "取消",
    keep: "保留这一份",
    newer: (label: string, device: string, when: string) => `另一个版本（${label}）有更新的存档：${device} · ${when}`,
    apply: "发到这个版本",
    dismiss: "不用",
    versions: "存档",
    games: "全部游戏",
    restore: "设为当前",
    restoreTitle: "设为当前？",
    // The app's words: what it replaces here, what it does beyond this device, and that the saves here are kept first.
    restoreText: (device: string, at: string, line?: string) =>
      `这台设备上的存档会换成 ${device} 在 ${at} 存的这一份。${
        line === "own"
          ? "这台设备没有和其他设备同步，它们不受影响。"
          : line === "follow"
            ? "和这台设备同步的那台设备，之后拿到的也是它。"
            : "和这台设备同步的其他设备，之后拿到的也是它。"
      }这里现在的存档会先保留，可以撤销。`,
    lastSync: (when: string, device: string) => `上次同步 ${when}${device ? ` · ${device}` : ""}`,
    never: "从未同步",
    status: {
      synced: "已同步",
      localChanged: "待上传",
      notUploaded: "待上传",
      cloudNewer: "云端更新",
      canRestore: "可以取回",
      savesMissing: "本机存档不见了",
      conflict: "存档冲突",
      offline: "离线",
      error: "出错",
      empty: "没有存档",
      noCloud: "没有连接云盘",
    } as Record<string, string>,
    someMissing: "本机少了部分存档",
    notChecked: "还没检查",
    paused: "同步已暂停",
    pause: "暂停同步",
    resume: "继续同步",
    steamCloud: "Steam 云",
    takeOver: "改成同步",
    takeOverTitle: "改由 Ludonimbus 同步？",
    takeOverText: "会关掉这个游戏的 Steam 云存档。之后由 Ludonimbus 在启动前取回最新的存档、退出后上传，现在的存档会先在云端保留一份。在 Ludonimbus 里可以改回备份。",
    takingOver: "正在改成同步…",
    takenOver: "已改成同步",
    cantTakeOver: (reason: string) => `没有交过去：${reason}`,
  },
  en: {
    gotIt: "Got it",
    openPanel: "Open the panel",
    notRunning: "Ludonimbus isn't running.",
    start: "Start Ludonimbus",
    starting: "Starting…",
    plugin: (version: string) => `Plugin ${version}`,
    startFailed: {
      notInstalled: "Open Ludonimbus once, then come back here.",
      failed: (detail: string) => `Couldn't start it: ${detail}`,
      noAnswer: (detail: string) => `The background service started but doesn't answer (${detail}).`,
    },
    setup: {
      missing: "This is only the panel. The Ludonimbus app syncs the saves, and it isn't installed on this device.",
      get: "Download and install",
      from: "From GitHub, about 110 MB",
      download: "Downloading…",
      check: "Checking the signature…",
      install: "Installing…",
      background: "You can close the menu; you're told when it's done.",
      done: (version: string) => `Ludonimbus ${version} is installed`,
      failed: {
        offline: (detail) => `Couldn't reach GitHub: ${detail}`,
        github: (detail) => `GitHub didn't have it: ${detail}`,
        noBuild: (detail) => `The newest version can't be installed from here yet (${detail}).`,
        old: (detail) => `The newest release (${detail}) is older than this plugin. Install it once the next one is out.`,
        space: (mb) => `Not enough space: it needs ${mb} MB.`,
        signature: () => "The download didn't pass the signature check and was deleted.",
        droiddeck: () => "DroidDeck didn't answer. You can also enter Shupian0510/Ludonimbus in its Add an app → GitHub.",
        start: (detail) => `It's installed, but the background service doesn't answer (${detail}).`,
        failed: (detail) => `Couldn't install it: ${detail}`,
      } as Record<string, (detail: string) => string>,
      again: "Try again",
      byHand: "How to install it yourself",
      droiddeck: "In DroidDeck, open Add an app → GitHub, enter Shupian0510/Ludonimbus, then come back here.",
      noCloud: "No cloud is connected yet.",
      open: "Open Ludonimbus",
      opening: "Opening…",
    },
    noGame: "Start a game and its cloud saves show here.",
    notManaged: "This game isn't in Ludonimbus.",
    notManagedOld: "This game isn't in Ludonimbus (add it in desktop mode).",
    add: "Add to Ludonimbus",
    adding: "Adding…",
    added: (name: string) => `Added ${name}; it's backed up after you quit it`,
    addedSync: (name: string) => `Added ${name}; its saves are uploaded after you quit it`,
    addedBefore: (name: string) => `Added ${name}; the newest saves are taken before it starts next time`,
    addedWaiting: (name: string) => `Added ${name}; it's switched to sync once you quit it`,
    addTitle: (name: string) => `Add ${name}`,
    addCloud: "Sync: once you quit the game, its Steam Cloud saves are turned off; from then on Ludonimbus takes the newest saves before it starts and uploads them after you quit.\nBack up only: Steam Cloud goes on as it is, and Ludonimbus keeps a history.",
    addStore: "Takes the newest saves before it starts and uploads them after you quit. This changes the game's launch options in Steam.",
    addShortcut: "Sync: takes the newest saves before it starts and uploads them after you quit. This changes the shortcut's launch options.\nBack up only: uploads them after you quit and writes nothing into the game.",
    addSync: "Sync",
    addBackup: "Back up only",
    syncError: (why: string) => `Couldn't turn on syncing before launch: ${why}`,
    before: "Sync before launch too",
    beforeNote: "Takes the newest saves before it starts. This changes its launch options in Steam.",
    beforeOn: "The newest saves are taken before it starts next time",
    waiting: "Switched to sync once you quit the game.",
    waitingOff: "Don't switch",
    addElsewhere: "You can choose the save location in Ludonimbus, under Add games.",
    steamKeeps: "Steam Cloud keeps this game's saves.",
    backlogUploading: (size: string) => `Uploading in the background${size ? ` (${size})` : ""}`,
    backlogWaiting: "Couldn't reach the cloud; trying again later",
    backlogQueued: (size: string) => `Waiting to upload${size ? ` (${size})` : ""}`,
    backedUp: "Backed up",
    backUpNow: "Back up now",
    backUpNote: "Without quitting the game.",
    backingUp: "Backing up…",
    backUpDone: {
      uploaded: "Uploaded the saves as they are now",
      unchanged: "The saves haven't changed",
      writing: "The game is saving; try again in a moment",
      held: "The cloud has newer saves; choose after you quit",
      later: "Uploaded after you quit",
      offline: "Couldn't reach the cloud; try again in a while",
    } as Record<string, string>,
    syncNow: "Sync now",
    syncAll: "Sync all",
    takeBack: "Get from cloud",
    choose: "Choose…",
    syncing: "Syncing…",
    playing: "Playing",
    conflict: "Both this device and the cloud have new changes. Choose one:",
    apart: "The cloud has several saves that differ, and this device has no new progress. Choose one:",
    apartNone: "The cloud has several saves that differ, and this device has no saves. Bring this one here:",
    anew: "The saves on this device and in the cloud differ: those here were gone, and the game has been played from the beginning since. Choose one:",
    cantTell: "The saves on this device and in the cloud differ, and nobody can tell whether one went on from the other. Choose one:",
    unsure: (device: string) =>
      `The saves on this device and in the cloud differ. Choose one. ${device} made saves with an older Ludonimbus, so nobody can tell whether the cloud's went on from this device's progress. Update Ludonimbus on ${device} if you haven't yet.`,
    useCloud: "Use cloud saves",
    useLocal: "Use this PC's saves",
    cloudSide: (device: string, at: string) => `Cloud: ${device} · ${at}`,
    localSide: (at: string | null, size: string) => `This device: ${at ? `${at} · ` : ""}${size}`,
    localNone: "This device: no saves",
    useCloudNote: "This PC's saves are kept first; you can undo it",
    useCloudNoneNote: "The cloud's saves are written to this PC",
    useLocalNote: "The cloud's stays under Saves; you can make it current again",
    cancel: "Cancel",
    keep: "Keep this one",
    newer: (label: string, device: string, when: string) => `Another version (${label}) has newer saves: ${device} · ${when}`,
    apply: "Send to this version",
    dismiss: "No thanks",
    versions: "Saves",
    games: "All games",
    restore: "Make current",
    restoreTitle: "Make this the current save?",
    restoreText: (device: string, at: string, line?: string) =>
      `The saves on this device are replaced by the ones ${device} saved at ${at}. ${
        line === "own"
          ? "This device doesn't sync with the others, so they aren't affected."
          : line === "follow"
            ? "The device that syncs with this one gets them next."
            : "The other devices that sync with this one get them next."
      } The saves here are kept first; you can undo it.`,
    lastSync: (when: string, device: string) => `Last sync ${when}${device ? ` · ${device}` : ""}`,
    never: "Never synced",
    status: {
      synced: "Synced",
      localChanged: "To upload",
      notUploaded: "To upload",
      cloudNewer: "Newer in cloud",
      canRestore: "Can get back",
      savesMissing: "Saves missing here",
      conflict: "Conflict",
      offline: "Offline",
      error: "Error",
      empty: "No saves",
      noCloud: "No cloud",
    } as Record<string, string>,
    someMissing: "Some saves missing here",
    notChecked: "Not checked yet",
    paused: "Syncing is paused",
    pause: "Pause syncing",
    resume: "Resume syncing",
    steamCloud: "Steam Cloud",
    takeOver: "Switch to sync",
    takeOverTitle: "Let Ludonimbus sync this game?",
    takeOverText:
      "This turns Steam Cloud off for this game. Ludonimbus then takes the newest saves before it starts and uploads them after you quit; the saves as they are now are kept in the cloud first. You can switch it back to backup in Ludonimbus.",
    takingOver: "Switching to sync…",
    takenOver: "Ludonimbus syncs it now",
    cantTakeOver: (reason: string) => `Not handed over: ${reason}`,
  },
};
export type Text = (typeof TEXT)["en"];

/** Ludonimbus's language when it answered, else Steam's. */
let lang = navigator.language?.toLowerCase().startsWith("zh") ? "zh-CN" : "en";
const text = (l?: string): Text => {
  if (l) lang = l;
  return TEXT[lang === "zh-CN" ? "zh-CN" : "en"];
};

const when = (iso: string) => new Date(iso).toLocaleString();

const mb = (n: number) => (n > 0 ? `${(n / 1024 / 1024).toFixed(1)} MB` : "");

const sleep = (ms: number) => new Promise((done) => setTimeout(done, ms));

/** What was pressed here and isn't done yet: it goes on while the panel is closed, and the panel opened again still shows it. */
const going = new Set<string>();
const goingViews = new Set<() => void>();
function useGoing(what: string): [boolean, <T>(work: Promise<T>) => Promise<T>] {
  const [, draw] = useState(0);
  useEffect(() => {
    const view = () => draw((n) => n + 1);
    goingViews.add(view);
    return () => void goingViews.delete(view);
  }, []);
  const follow = async <T,>(work: Promise<T>) => {
    going.add(what);
    goingViews.forEach((view) => view());
    try {
      return await work;
    } finally {
      going.delete(what);
      goingViews.forEach((view) => view());
    }
  };
  return [going.has(what), follow];
}

/** Ludonimbus's own screen in Steam, which the panel opens: not a game. */
const ownScreen = (appid: number) => (window as any).appStore?.GetAppOverviewByAppID?.(appid)?.display_name === "Ludonimbus";

/** The game running now, else the one whose page is open in Steam. */
function currentAppId(): number | null {
  const app = (Router as any).MainRunningApp;
  if (app?.appid && !ownScreen(Number(app.appid))) return Number(app.appid);
  try {
    const path: unknown = (Router as any).WindowStore?.GamepadUIMainWindowInstance?.m_history?.location?.pathname;
    const id = typeof path === "string" ? Number(/[/]library[/]app[/]([0-9]+)/.exec(path)?.[1]) : NaN;
    return id > 0 && !ownScreen(id) ? id : null;
  } catch {
    return null;
  }
}

let lastAppId: number | null = null;

// ---------------------------------------------------------------------------
// Changes: one long poll for every part of the panel that is shown.

const listeners = new Set<() => void>();
let feedRunning = false;

/** Call `fn` whenever Ludonimbus says something changed, until unsubscribed. */
function subscribe(fn: () => void): () => void {
  listeners.add(fn);
  void runFeed();
  return () => void listeners.delete(fn);
}

async function runFeed() {
  if (feedRunning) return;
  feedRunning = true;
  let seq = 0;
  try {
    while (listeners.size > 0) {
      const r = await request("GET", `/v1/changes?after=${seq}&wait=25`).catch(() => null);
      if (r?.ok && typeof r.body?.seq === "number") {
        if (r.body.seq !== seq) {
          const first = seq === 0;
          seq = r.body.seq;
          if (!first) listeners.forEach((fn) => fn());
        }
        continue;
      }
      // An older app (no change feed), or Ludonimbus doesn't answer: ask again in a while.
      seq = 0;
      await sleep(r?.status === 404 ? POLL_MS : RETRY_MS);
      listeners.forEach((fn) => fn());
    }
  } finally {
    feedRunning = false;
  }
}

/** `load` now and on every change while `on`. */
function useLive(on: boolean, load: () => Promise<void>) {
  useEffect(() => {
    if (!on) return;
    let running = false;
    let again = false;
    // One at a time; a change during a load loads once more after it.
    const tick = () => {
      if (running) {
        again = true;
        return;
      }
      running = true;
      load()
        .catch(() => undefined)
        .finally(() => {
          running = false;
          if (again) {
            again = false;
            tick();
          }
        });
    };
    tick();
    return subscribe(tick);
  }, [on, load]);
}

// ---------------------------------------------------------------------------
// Artwork: data URLs from the local API, kept while the plugin is loaded.

const art = new Map<string, string | null>();
const artQueue: (() => Promise<void>)[] = [];
let artBusy = false;

async function nextArt() {
  if (artBusy) return;
  artBusy = true;
  while (artQueue.length > 0) await artQueue.shift()!().catch(() => undefined);
  artBusy = false;
}

/** The game's image of `kind` (cover, wide, icon), one request at a time. */
function useArt(key: string, kind: "cover" | "wide" | "icon", version: number | null | undefined, on = true): string | null {
  const id = `${key}|${kind}|${version ?? ""}`;
  const [url, setUrl] = useState<string | null>(art.get(id) ?? null);
  useEffect(() => {
    if (!on) return;
    if (art.has(id)) {
      setUrl(art.get(id) ?? null);
      return;
    }
    let alive = true;
    artQueue.push(async () => {
      if (art.has(id)) return;
      const path = kind === "icon" ? `/v1/games/${key}/icon` : `/v1/games/${key}/art/${kind}`;
      const r = await request("GET", path);
      art.set(id, r.ok ? (r.body?.dataUrl ?? null) : null);
      if (alive) setUrl(art.get(id) ?? null);
    });
    void nextArt();
    return () => void (alive = false);
  }, [id, on]);
  return url;
}

// ---------------------------------------------------------------------------
// What a game's status says

function stateText(t: Text, s: { status: string | null; store?: string | null; backlog?: Backlog | null; phase?: Phase; local?: LocalSaves | null }): string {
  // What is due after playing is said once it was played.
  const b = s.phase === "playing" ? null : s.backlog;
  // Played, and the cloud doesn't have it yet: said first.
  if (b) return b.state === "uploading" ? t.backlogUploading(mb(b.bytes)) : s.status === "offline" ? t.backlogWaiting : t.backlogQueued(mb(b.bytes));
  if (s.store === "steam") return t.steamCloud;
  if (s.store === "backup" && s.status === "synced") return t.backedUp;
  if (!s.status) return t.notChecked;
  // The folder of some saves is gone, the others are here.
  if (s.status === "savesMissing" && s.local?.files) return t.someMissing;
  return t.status[s.status] ?? "";
}

/** The newer saves in the cloud are taken back (a sync the user starts takes them). */
const takesBack = (status: string | null) => status === "savesMissing" || status === "cloudNewer" || status === "canRestore";

const inConflict = (s: { conflict: boolean; status: string | null }) => s.conflict || s.status === "conflict";

/** Run an action of the API. The panel shows what it does; why it didn't start is said. `title`: the game it is about. */
async function post(path: string, title?: string): Promise<void> {
  const r = await request("POST", path);
  if (!r.ok) tell({ title, text: r.body?.error ?? String(r.status) });
}

/**
 * `POST …/sync` for a side the user picked: with what they were shown (API
 * 7), so Ludonimbus does it only while the cloud's version and the saves
 * here are still those; when either changed, nothing is written and the
 * game's `lastError` says to choose again. An app older than API 7, or a
 * status without both, gets the plain choice as before.
 */
function choicePath(key: string, resolution: "cloud" | "local", s: Shown): string {
  const id = s.cloudHead?.id;
  const hash = s.local?.hash;
  const bound = id && hash ? `&cloud=${encodeURIComponent(id)}&local=${encodeURIComponent(hash)}` : "";
  return `/v1/games/${key}/sync?resolution=${resolution}${bound}`;
}

/** 「取回」: the cloud's version shown, when the status says which; else "sync now", which takes the newer saves of the game's own line. */
function takeBackPath(key: string, s: Shown): string {
  return s.cloudHead?.id && s.local?.hash ? choicePath(key, "cloud", s) : `/v1/games/${key}/sync`;
}

/** No saves here: only the cloud's can be picked. */
const noneHere = (s: Shown) => s.local?.files === 0;

/** What a conflict is about: who changed the saves, or that it can't be told, and which device's older Ludonimbus is why. */
function conflictLead(t: Text, s: Shown): string {
  if (noneHere(s)) return t.apartNone;
  if (s.olderApp) return t.unsure(s.olderApp);
  // An app older than API 13 doesn't say.
  return { both: t.conflict, cloud: t.apart, anew: t.anew, unknown: t.cantTell }[s.whoChanged ?? "both"];
}

/** The two saves of a conflict, one line each: the same facts for both. */
function sides(t: Text, s: Shown): string[] {
  const out: string[] = [];
  if (s.cloudHead) out.push(t.cloudSide(s.cloudHead.deviceName, when(s.cloudHead.createdAt)));
  if (noneHere(s)) out.push(t.localNone);
  else if (s.local) out.push(t.localSide(s.local.at ? when(s.local.at) : null, mb(s.local.size)));
  return out;
}

/** What using the cloud's saves does besides its name. */
const cloudNote = (t: Text, s: Shown) => (noneHere(s) ? t.useCloudNoneNote : t.useCloudNote);

/** The conflict choice in Steam's own dialog: the cloud's saves, or this device's when it has some, each as shown. */
function askConflict(t: Text, g: Shown, run: (path: string) => void) {
  const none = noneHere(g);
  const says = [conflictLead(t, g), ...sides(t, g), `${t.useCloud}: ${cloudNote(t, g)}`, ...(g.writeNotes ?? []), ...(none ? [] : [`${t.useLocal}: ${t.useLocalNote}`])];
  ask(
    <ConfirmModal
      strTitle={g.name}
      strDescription={lines(says.join("\n"))}
      strOKButtonText={t.useCloud}
      strCancelButtonText={t.cancel}
      onOK={() => run(choicePath(g.key, "cloud", g))}
      {...(none ? {} : { strMiddleButtonText: t.useLocal, onMiddleButton: () => run(choicePath(g.key, "local", g)) })}
    />,
  );
}

/** The conflict choice from a notice; the panel then shows what comes of it. */
async function chooseFor(key: string) {
  const r = await request("GET", "/v1/games");
  const g = ((r.body as Library | null)?.games ?? []).find((g) => g.key === key);
  if (!g || !inConflict(g)) return openPanel();
  askConflict(text(), g, (path) => {
    void post(path, g.name);
    openPanel();
  });
}

/** Writing the cloud's saves here: what matters for it is read first (the Xbox app's containers, a newer game, Steam Cloud). */
function writeCloud(t: Text, g: Shown, title: string, path: string, run: (path: string) => void) {
  const notes = g.writeNotes ?? [];
  if (notes.length === 0) return run(path);
  ask(
    <ConfirmModal
      strTitle={g.name}
      strDescription={lines([...notes, cloudNote(t, g)].join("\n"))}
      strOKButtonText={title}
      strCancelButtonText={t.cancel}
      onOK={() => run(path)}
    />,
  );
}

// ---------------------------------------------------------------------------
// The game that's running, or was started last

function Current({ appid, listed, paused, full }: { appid: number; listed: Listed | null; paused: boolean; full: boolean }) {
  const [status, setStatus] = useState<Status | null>(null);
  const [newer, setNewer] = useState<Newer | null>(null);
  const [snapshots, setSnapshots] = useState<Snapshot[] | null>(null);
  // Whose line the game follows here (API 7): what "设为当前" reaches.
  const [line, setLine] = useState<string | null>(null);
  const t = text(status?.lang);
  const cover = useArt(listed?.key ?? "", listed?.wide ? "wide" : "cover", listed?.wide ?? listed?.cover, !!listed && !!(listed.wide || listed.cover));

  // The game shown now: answers about the one before are dropped.
  const shown = useRef(appid);
  useEffect(() => {
    shown.current = appid;
  }, [appid]);
  // When the version list and newer saves are read again: they always ask the
  // cloud, so only when the panel opens, after an action, and when a sync
  // has changed something.
  const wantDetails = useRef(true);
  const detailsFor = useRef("");
  const refreshed = useRef(false);

  const load = useCallback(async () => {
    // The first look asks the cloud when the cached status is old.
    const r = await request("GET", `/v1/steam/apps/${appid}${refreshed.current ? "" : "?refresh=1"}`);
    refreshed.current = true;
    if (shown.current !== appid || !r.ok) return;
    const s = r.body as Status;
    setStatus(s);
    // Not while a sync runs (it is read when it has finished), nor while paused.
    if (!s.managed || s.phase !== "idle" || s.paused) return;
    const mark = `${s.key}|${s.lastSyncAt}|${s.status}`;
    if (!wantDetails.current && mark === detailsFor.current) return;
    wantDetails.current = false;
    detailsFor.current = mark;
    const [n, v] = await Promise.all([request("GET", `/v1/games/${s.key}/newer`), request("GET", `/v1/games/${s.key}/snapshots`)]);
    if (shown.current !== appid) return;
    setNewer(n.ok ? n.body : null);
    setSnapshots(v.ok ? (v.body.snapshots as Snapshot[]).filter((x) => x.trigger !== "pre-restore" && x.trigger !== "conflict-keep").slice(0, 8) : null);
    setLine(v.ok && typeof v.body.line === "string" ? v.body.line : null);
  }, [appid]);
  useEffect(() => {
    refreshed.current = false;
    wantDetails.current = true;
    setStatus(null);
  }, [appid]);
  useLive(true, load);

  const act = async (path: string) => {
    await post(path, status?.name);
    wantDetails.current = true;
    void load();
  };

  /** Hand a backed-up game to Ludonimbus: it runs in the app, and this follows it to the end. */
  const takeOver = async (key: string) => {
    const r = await request("POST", `/v1/games/${key}/steam-cloud/take-over`);
    if (!r.ok) {
      tell({ title: status?.name, text: t.cantTakeOver(r.body?.error ?? String(r.status)) });
      return;
    }
    for (let i = 0; i < 80; i++) {
      await sleep(1500);
      const s = await request("GET", `/v1/steam/apps/${appid}`);
      if (!s.ok || s.body?.phase !== "idle") continue;
      tell({ title: status?.name, text: s.body.store === "managed" ? t.takenOver : t.cantTakeOver(s.body.lastError ?? "") });
      break;
    }
    wantDetails.current = true;
    void load();
  };

  /** Into the library, with the saves Ludonimbus knows for it (API 11). */
  const [adding, whileAdding] = useGoing(`add ${appid}`);
  const add = async (sync: boolean) => {
    const r = await whileAdding(request("POST", `/v1/steam/apps/${appid}/add${sync ? "?sync=1" : ""}`));
    if (r.ok) {
      const name = r.body?.name ?? "";
      const how = r.body?.sync === "on" ? t.addedBefore : r.body?.sync === "waiting" ? t.addedWaiting : r.body?.store === "backup" ? t.added : t.addedSync;
      tell({ text: [how(name), ...(r.body?.syncError ? [t.syncError(r.body.syncError)] : [])].join("\n") });
    } else tell({ title: status?.name, text: `${r.body?.error ?? r.status}\n${t.addElsewhere}` });
    wantDetails.current = true;
    void load();
  };
  /** Synced or only backed up: asked once, in Steam's own dialog (API 12, while Ludonimbus can change Steam's settings). */
  const askAdd = (s: Status) => {
    if ((s.apiVersion ?? 0) < 12 || !hands.connected) return void add(false);
    const choice = s.kind === "shortcut" ? t.addShortcut : s.steamCloud ? t.addCloud : t.addStore;
    const both = s.kind === "shortcut" || !!s.steamCloud;
    ask(
      <ConfirmModal
        strTitle={t.addTitle(s.name ?? "")}
        strDescription={lines(choice)}
        strOKButtonText={both ? t.addSync : t.add}
        {...(both ? { strMiddleButtonText: t.addBackup, onMiddleButton: () => void add(false) } : {})}
        strCancelButtonText={t.cancel}
        onOK={() => void add(true)}
      />,
    );
  };

  /** Synced before launch from now on, or no more (API 12). */
  const [switching, whileSwitching] = useGoing(`switch ${appid}`);
  const steamSync = async (key: string, on: boolean) => {
    const r = await whileSwitching(request("POST", `/v1/games/${key}/steam-sync?on=${on ? 1 : 0}`));
    // One that waits for the game to end has a line of its own here.
    if (!r.ok) tell({ title: status?.name, text: on ? t.syncError(r.body?.error ?? String(r.status)) : (r.body?.error ?? String(r.status)) });
    else if (on && r.body?.sync !== "waiting") tell({ title: status?.name, text: t.beforeOn });
    void load();
  };

  /** Upload the saves of the game that runs, as they are now (API 12). */
  const [backingUp, whileBackingUp] = useGoing(`back up ${appid}`);
  const backUp = async (key: string) => {
    const r = await whileBackingUp(request("POST", `/v1/games/${key}/checkpoint`));
    tell({ title: status?.name, text: r.ok ? (t.backUpDone[r.body?.kept] ?? "") : (r.body?.error ?? String(r.status)) });
    void load();
  };

  /** Steam's own confirmation: this turns a protection off. */
  const askTakeOver = (key: string) =>
    ask(
      <ConfirmModal
        strTitle={t.takeOverTitle}
        strDescription={lines(t.takeOverText)}
        strOKButtonText={t.takeOver}
        strCancelButtonText={t.cancel}
        onOK={() => void ((status?.apiVersion ?? 0) >= 12 ? steamSync(key, true) : takeOver(key))}
      />,
    );

  if (!status) return <PanelSection><PanelSectionRow>…</PanelSectionRow></PanelSection>;
  if (!status.managed) {
    const old = status.addable === undefined;
    return (
      <PanelSection title={status.name ?? undefined}>
        <PanelSectionRow>{old ? t.notManagedOld : t.notManaged}</PanelSectionRow>
        {status.addable && (
          <PanelSectionRow>
            <ButtonItem layout="below" disabled={adding} onClick={() => askAdd(status)}>
              {adding ? t.adding : t.add}
            </ButtonItem>
          </PanelSectionRow>
        )}
      </PanelSection>
    );
  }
  if (status.store === "steam") return <PanelSection title={status.name}><PanelSectionRow>{t.steamKeeps}</PanelSectionRow></PanelSection>;

  const busy = status.phase !== "idle";
  const stopped = busy || paused;
  const key = status.key;
  // The saves differ, and why: the two with the same facts, each choice carrying what was shown.
  const main = inConflict(status) ? (
    <>
      <PanelSectionRow>{conflictLead(t, status)}</PanelSectionRow>
      {sides(t, status).map((line) => (
        <PanelSectionRow key={line}>{line}</PanelSectionRow>
      ))}
      <PanelSectionRow>
        <ButtonItem
          layout="below"
          description={cloudNote(t, status)}
          disabled={stopped}
          onClick={() => writeCloud(t, status, t.useCloud, choicePath(key, "cloud", status), (p) => void act(p))}
        >
          {t.useCloud}
        </ButtonItem>
      </PanelSectionRow>
      {!noneHere(status) && (
        <PanelSectionRow>
          <ButtonItem layout="below" description={t.useLocalNote} disabled={stopped} onClick={() => act(choicePath(key, "local", status))}>
            {t.useLocal}
          </ButtonItem>
        </PanelSectionRow>
      )}
    </>
  ) : backingUp || (status.phase === "playing" && (status.apiVersion ?? 0) >= 12) ? (
    <PanelSectionRow>
      <ButtonItem layout="below" description={t.backUpNote} disabled={paused || backingUp} onClick={() => void backUp(key)}>
        {backingUp ? t.backingUp : t.backUpNow}
      </ButtonItem>
    </PanelSectionRow>
  ) : (
    <PanelSectionRow>
      <ButtonItem
        layout="below"
        disabled={stopped}
        onClick={() =>
          takesBack(status.status) ? writeCloud(t, status, t.takeBack, takeBackPath(key, status), (p) => void act(p)) : act(`/v1/games/${key}/sync`)
        }
      >
        {busy ? (status.phase === "playing" ? t.playing : t.syncing) : takesBack(status.status) ? t.takeBack : t.syncNow}
      </ButtonItem>
    </PanelSectionRow>
  );

  /** "设为当前" asks first, in the app's words (it replaces the saves here, and reaches the devices on the line). */
  const askRestore = (s: Snapshot) =>
    ask(
      <ConfirmModal
        strTitle={t.restoreTitle}
        strDescription={lines(t.restoreText(s.deviceName, when(s.createdAt), line ?? undefined))}
        strOKButtonText={t.restore}
        strCancelButtonText={t.cancel}
        onOK={() => void act(`/v1/games/${key}/restore/${s.id}`)}
      />,
    );
  return (
    <>
      <PanelSection title={status.name}>
        {cover && (
          <PanelSectionRow>
            <img src={cover} style={{ width: "100%", borderRadius: "4px", display: "block" }} />
          </PanelSectionRow>
        )}
        <PanelSectionRow>
          {stateText(t, status)} · {status.lastSyncAt ? t.lastSync(when(status.lastSyncAt), status.lastSyncedDevice ?? "") : t.never}
        </PanelSectionRow>
        {status.lastError && <PanelSectionRow>{status.lastError}</PanelSectionRow>}
        {main}
        {full && (
          <PanelSectionRow>
            <ButtonItem layout="below" disabled={busy || (status.status === "savesMissing" && !status.local?.files)} onClick={() => act(`/v1/games/${key}/keep`)}>
              {t.keep}
            </ButtonItem>
          </PanelSectionRow>
        )}
        {status.store === "backup" && (status.apiVersion ?? 0) >= 5 && hands.connected && !status.wantsSync && (
          <PanelSectionRow>
            <ButtonItem layout="below" disabled={paused || switching || (busy && (status.apiVersion ?? 0) < 12)} onClick={() => askTakeOver(key)}>
              {t.takeOver}
            </ButtonItem>
          </PanelSectionRow>
        )}
        {status.wantsSync && (
          <>
            <PanelSectionRow>{status.phase === "playing" ? t.waiting : t.takingOver}</PanelSectionRow>
            <PanelSectionRow>
              <ButtonItem layout="below" disabled={switching} onClick={() => void steamSync(key, false)}>
                {t.waitingOff}
              </ButtonItem>
            </PanelSectionRow>
          </>
        )}
        {(status.apiVersion ?? 0) >= 12 && hands.connected && !status.steamEnabled && !status.wantsSync && (!status.store || status.store === "managed") && (
          <PanelSectionRow>
            <ButtonItem layout="below" description={t.beforeNote} disabled={paused || switching} onClick={() => void steamSync(key, true)}>
              {t.before}
            </ButtonItem>
          </PanelSectionRow>
        )}
      </PanelSection>
      {newer && !paused && (
        <PanelSection>
          <PanelSectionRow>{t.newer(newer.label, newer.snapshot.deviceName, when(newer.snapshot.createdAt))}</PanelSectionRow>
          <PanelSectionRow>
            <ButtonItem layout="below" disabled={busy} onClick={() => act(`/v1/games/${key}/newer/${newer.snapshot.id}/apply`)}>
              {t.apply}
            </ButtonItem>
          </PanelSectionRow>
          <PanelSectionRow>
            <ButtonItem layout="below" onClick={() => act(`/v1/games/${key}/newer/${newer.snapshot.id}/dismiss`)}>
              {t.dismiss}
            </ButtonItem>
          </PanelSectionRow>
        </PanelSection>
      )}
      {snapshots && snapshots.length > 0 && !paused && (
        <PanelSection title={t.versions}>
          {snapshots.map((s) => (
            <PanelSectionRow key={s.id}>
              <ButtonItem layout="below" label={`${when(s.createdAt)} · ${s.deviceName}`} disabled={busy} onClick={() => askRestore(s)}>
                {t.restore}
              </ButtonItem>
            </PanelSectionRow>
          ))}
        </PanelSection>
      )}
    </>
  );
}

// ---------------------------------------------------------------------------
// Every game of the library (API 6)

/** Attention first: conflicts, missing saves, errors; then by name. */
function rank(g: Listed): number {
  if (inConflict(g)) return 0;
  if (g.status === "savesMissing") return 1;
  if (g.lastError || g.status === "error") return 2;
  return 3;
}

function GameRow({ g, t, paused }: { g: Listed; t: Text; paused: boolean }) {
  const icon = useArt(g.key, "icon", null);
  const busy = g.phase !== "idle";
  const conflict = inConflict(g);
  const action = busy ? (g.phase === "playing" ? t.playing : t.syncing) : conflict ? t.choose : takesBack(g.status) ? t.takeBack : t.syncNow;
  const run = (path: string) => void post(path, g.name);
  const onClick = () =>
    conflict ? askConflict(t, g, run) : takesBack(g.status) ? writeCloud(t, g, t.takeBack, takeBackPath(g.key, g), run) : run(`/v1/games/${g.key}/sync`);
  return (
    <PanelSectionRow>
      <ButtonItem
        layout="below"
        label={g.name}
        description={g.lastError && !conflict ? `${stateText(t, g)} · ${g.lastError}` : stateText(t, g)}
        icon={icon ? <img src={icon} style={{ width: "20px", height: "20px", objectFit: "contain" }} /> : undefined}
        disabled={busy || paused || g.store === "steam"}
        onClick={onClick}
      >
        {action}
      </ButtonItem>
    </PanelSectionRow>
  );
}

function Games({ lib, t }: { lib: Library; t: Text }) {
  const games = [...lib.games].sort((a, b) => rank(a) - rank(b) || a.name.localeCompare(b.name));
  if (games.length === 0) return null;
  return (
    <PanelSection title={t.games}>
      <PanelSectionRow>
        <ButtonItem layout="below" disabled={lib.paused} onClick={() => void post("/v1/sync-all")}>
          {t.syncAll}
        </ButtonItem>
      </PanelSectionRow>
      {games.map((g) => (
        <GameRow key={g.key} g={g} t={t} paused={lib.paused} />
      ))}
    </PanelSection>
  );
}

// ---------------------------------------------------------------------------
// The panel

function Panel() {
  const visible = useQuickAccessVisible();
  usePanelOpen(visible);
  // `undefined`: not asked yet; `null`: an app older than API 6 (no list).
  const [lib, setLib] = useState<Library | null | undefined>(undefined);
  const [down, setDown] = useState(false);
  const [starting, whileStarting] = useGoing("start");
  const [startError, setStartError] = useState<string | null>(null);
  const [here, setHere] = useState<About | null>(null);
  const appid = currentAppId() ?? lastAppId;
  if (appid) lastAppId = appid;
  const t = text(lib?.lang);
  const refreshed = useRef(false);

  const load = useCallback(async () => {
    const r = await request("GET", `/v1/games${refreshed.current ? "" : "?refresh=1"}`);
    if (r.ok) {
      refreshed.current = true;
      setDown(false);
      setLib(r.body as Library);
      return;
    }
    if (r.status === 404) {
      setDown(false);
      setLib(null);
      return;
    }
    // Ping tells "not running" from an error of the list.
    const ping = await request("GET", "/v1/ping");
    setDown(!ping.ok);
  }, []);
  useEffect(() => {
    if (visible) refreshed.current = false;
  }, [visible]);
  useLive(visible, load);
  const install = useInstall(load);
  useEffect(() => {
    if (down && visible) about().then(setHere, () => setHere({ version: "", installed: true, droiddeck: false, installs: false }));
  }, [down, visible, install.step]);

  const start = async () => {
    setStartError(null);
    const r = await whileStarting(startService().catch((e) => ({ ok: false, error: "failed" as const, detail: String(e) })));
    // It may have been deleted since the panel asked: then there is the button that installs it.
    const now = r.ok ? null : await whileStarting(about().catch(() => null));
    if (now) setHere(now);
    if (now && !now.installed) return;
    if (!r.ok) {
      const f = t.startFailed;
      const why = r.error === "notInstalled" ? f.notInstalled : r.error === "noAnswer" ? f.noAnswer(r.detail ?? "") : f.failed(r.detail ?? "");
      setStartError(why);
      // On-screen controls can cover the panel.
      tell({ text: why });
      return;
    }
    refreshed.current = false;
    void load();
  };

  if (down && here && (!here.installed || installing(install))) return <Setup t={t} lang={lang} p={install} here={here} />;
  if (down && here) {
    return (
      <PanelSection>
        <PanelSectionRow>{t.notRunning}</PanelSectionRow>
        {startError && <PanelSectionRow>{startError}</PanelSectionRow>}
        <PanelSectionRow>
          <ButtonItem layout="below" disabled={starting} onClick={start} description={here.version ? t.plugin(here.version) : undefined}>
            {starting ? t.starting : t.start}
          </ButtonItem>
        </PanelSectionRow>
      </PanelSection>
    );
  }
  if (down || lib === undefined) return <PanelSection><PanelSectionRow>…</PanelSectionRow></PanelSection>;

  const paused = !!lib?.paused;
  const noCloud = lib?.cloud === false;
  const listed = (appid && lib?.games.find((g) => g.appid === appid)) || null;
  return (
    <>
      {noCloud && <NoCloud t={t} call={request} tell={tell} />}
      {paused && (
        <PanelSection title={t.paused}>
          <PanelSectionRow>
            <ButtonItem layout="below" onClick={() => void post("/v1/sync/resume")}>
              {t.resume}
            </ButtonItem>
          </PanelSectionRow>
        </PanelSection>
      )}
      {appid ? <Current appid={appid} listed={listed} paused={paused} full={!!lib} /> : !noCloud && <PanelSection><PanelSectionRow>{t.noGame}</PanelSectionRow></PanelSection>}
      {lib && <Games lib={lib} t={t} />}
      {lib && !paused && !noCloud && (
        <PanelSection>
          <PanelSectionRow>
            <ButtonItem layout="below" onClick={() => void post("/v1/sync/pause")}>
              {t.pause}
            </ButtonItem>
          </PanelSectionRow>
        </PanelSection>
      )}
    </>
  );
}

export default definePlugin(() => {
  // Runs while the plugin is loaded, not only while the menu is open: the
  // app may ask for Steam's settings at any time.
  hands.start();
  const awake = beforeSleep(() => void request("POST", "/v1/sleep").catch(() => undefined));
  // How installing ended: the menu may be closed by then.
  const unwatch = watchInstall((p) => {
    const t = text();
    tell({ text: p.step === "done" ? t.setup.done(p.version) : whyNot(t, p) });
    if (p.step === "done") hands.wake();
  });
  return {
    name: "Ludonimbus",
    titleView: <div className={staticClasses.Title}>Ludonimbus</div>,
    content: <Panel />,
    icon: <FaCloud />,
    onDismount: () => {
      awake();
      unwatch();
      hands.stop();
    },
  };
});
